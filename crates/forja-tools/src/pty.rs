use git2::{Repository, StatusOptions};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const MAX_PTY_LINES: usize = 2000;

/// Estilo visual ANSI SGR aplicado a un fragmento de texto en la terminal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnsiStyle {
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// Fragmento de texto con un estilo ANSI uniforme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledSpan {
    pub text: String,
    pub style: AnsiStyle,
}

/// Línea de terminal compuesta por uno o más fragmentos con estilo ANSI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyledLine {
    pub spans: Vec<StyledSpan>,
}

/// Instantánea de líneas estilizadas junto con la posición actual del cursor `(fila, columna)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyledTerminalView {
    pub lines: Vec<StyledLine>,
    pub cursor: (usize, usize),
}

impl StyledLine {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            out.push_str(&span.text);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.spans.iter().all(|s| s.text.is_empty())
    }

    pub fn clear(&mut self) {
        self.spans.clear();
    }

    pub fn push_char(&mut self, ch: char, style: AnsiStyle) {
        if let Some(last) = self.spans.last_mut()
            && last.style == style
        {
            last.text.push(ch);
            return;
        }
        let mut text = String::new();
        text.push(ch);
        self.spans.push(StyledSpan { text, style });
    }

    pub fn pop_char(&mut self) {
        while let Some(last) = self.spans.last_mut() {
            if last.text.pop().is_some() {
                if last.text.is_empty() {
                    self.spans.pop();
                }
                return;
            }
            self.spans.pop();
        }
    }
}

/// Información resumida de Git para la ruta actual de la terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalGitInfo {
    pub branch: String,
    pub dirty: bool,
}

/// Detecta la rama Git y si hay cambios sin confirmar en `dir`.
pub fn detect_git_info(dir: &Path) -> Option<TerminalGitInfo> {
    let repo = Repository::discover(dir).ok()?;
    let branch = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(str::to_string))
        .unwrap_or_else(|| "HEAD".to_string());
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(false);
    let dirty = repo
        .statuses(Some(&mut opts))
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    Some(TerminalGitInfo { branch, dirty })
}

/// Sesión interactiva de terminal PTY respaldada por `portable-pty`.
pub struct PtySession {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    buffer: Arc<Mutex<TerminalBuffer>>,
    current_cwd: Arc<Mutex<PathBuf>>,
    git_info: Arc<Mutex<Option<TerminalGitInfo>>>,
    revision: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
}

impl PtySession {
    /// Inicia un nuevo shell nativo dentro de `cwd` con variables de entorno opcionales.
    pub fn spawn(cwd: &Path, env: &[(String, String)]) -> anyhow::Result<Arc<Self>> {
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let shell = default_shell();
        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("CLICOLOR", "1");
        configure_shell_prompt(&mut cmd, &shell);
        for (k, v) in env {
            cmd.env(k, v);
        }

        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        let initial_cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
        let initial_git = detect_git_info(&initial_cwd);

        let buffer = Arc::new(Mutex::new(TerminalBuffer::new(24, 100)));
        let current_cwd = Arc::new(Mutex::new(initial_cwd));
        let git_info = Arc::new(Mutex::new(initial_git));
        let revision = Arc::new(AtomicU64::new(1));
        let alive = Arc::new(AtomicBool::new(true));

        let buffer_bg = Arc::clone(&buffer);
        let cwd_bg = Arc::clone(&current_cwd);
        let git_bg = Arc::clone(&git_info);
        let rev_bg = Arc::clone(&revision);
        let alive_bg = Arc::clone(&alive);

        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut ansi = AnsiParser::default();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let chunk = String::from_utf8_lossy(&buf[..n]);
                        let (events, cwd_updates) = ansi.feed(&chunk);
                        let mut updated = false;
                        if !events.is_empty() {
                            let mut guard = buffer_bg.lock().expect("mutex de líneas PTY envenenado");
                            guard.apply_events(&events);
                            updated = true;
                        }
                        if let Some(new_cwd) = cwd_updates.into_iter().last() {
                            let new_git = detect_git_info(&new_cwd);
                            if let Ok(mut cwd_guard) = cwd_bg.lock() {
                                *cwd_guard = new_cwd;
                            }
                            if let Ok(mut git_guard) = git_bg.lock() {
                                *git_guard = new_git;
                            }
                            updated = true;
                        }
                        if updated {
                            rev_bg.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Err(_) => break,
                }
            }
            alive_bg.store(false, Ordering::Relaxed);
            rev_bg.fetch_add(1, Ordering::Relaxed);
        });

        Ok(Arc::new(Self {
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            child: Mutex::new(child),
            buffer,
            current_cwd,
            git_info,
            revision,
            alive,
        }))
    }

    pub fn write_bytes(&self, bytes: &[u8]) -> anyhow::Result<()> {
        let mut writer = self.writer.lock().expect("mutex writer PTY envenenado");
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    pub fn write_line(&self, line: &str) -> anyhow::Result<()> {
        let mut payload = line.as_bytes().to_vec();
        payload.push(b'\n');
        self.write_bytes(&payload)
    }

    pub fn resize(&self, rows: u16, cols: u16) -> anyhow::Result<()> {
        let rows = rows.max(4);
        let cols = cols.max(20);
        let master = self.master.lock().expect("mutex master PTY envenenado");
        master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        if let Ok(mut guard) = self.buffer.lock() {
            guard.set_viewport(rows as usize, cols as usize);
        }
        Ok(())
    }

    pub fn snapshot_lines(&self, max_lines: usize) -> Vec<String> {
        self.snapshot_styled_lines(max_lines)
            .iter()
            .map(StyledLine::plain_text)
            .collect()
    }

    pub fn snapshot_styled_lines(&self, max_lines: usize) -> Vec<StyledLine> {
        self.snapshot_styled_view(max_lines).lines
    }

    pub fn snapshot_styled_view(&self, max_lines: usize) -> StyledTerminalView {
        let guard = self.buffer.lock().expect("mutex líneas PTY envenenado");
        guard.snapshot_view(max_lines)
    }

    pub fn current_cwd(&self) -> PathBuf {
        self.current_cwd
            .lock()
            .expect("mutex cwd PTY envenenado")
            .clone()
    }

    pub fn git_info(&self) -> Option<TerminalGitInfo> {
        self.git_info
            .lock()
            .expect("mutex git_info PTY envenenado")
            .clone()
    }

    pub fn clear(&self) {
        let mut guard = self.buffer.lock().expect("mutex líneas PTY envenenado");
        guard.clear();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
        self.alive.store(false, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
}

/// Registro compartido de sesiones PTY indexadas por `pty_id`.
#[derive(Default)]
pub struct PtyManager {
    sessions: Mutex<HashMap<Uuid, Arc<PtySession>>>,
}

impl PtyManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_spawn(&self, pty_id: Uuid, cwd: &Path) -> anyhow::Result<Arc<PtySession>> {
        let mut guard = self.sessions.lock().expect("mutex PtyManager envenenado");
        if let Some(existing) = guard.get(&pty_id) {
            return Ok(Arc::clone(existing));
        }
        let session = PtySession::spawn(cwd, &[])?;
        guard.insert(pty_id, Arc::clone(&session));
        Ok(session)
    }

    pub fn restart(&self, pty_id: Uuid, cwd: &Path) -> anyhow::Result<Arc<PtySession>> {
        let mut guard = self.sessions.lock().expect("mutex PtyManager envenenado");
        if let Some(old) = guard.remove(&pty_id) {
            old.kill();
        }
        let session = PtySession::spawn(cwd, &[])?;
        guard.insert(pty_id, Arc::clone(&session));
        Ok(session)
    }

    pub fn get(&self, pty_id: Uuid) -> Option<Arc<PtySession>> {
        let guard = self.sessions.lock().expect("mutex PtyManager envenenado");
        guard.get(&pty_id).cloned()
    }

    pub fn remove(&self, pty_id: Uuid) {
        let mut guard = self.sessions.lock().expect("mutex PtyManager envenenado");
        if let Some(session) = guard.remove(&pty_id) {
            session.kill();
        }
    }

    pub fn total_revision(&self) -> u64 {
        let guard = self.sessions.lock().expect("mutex PtyManager envenenado");
        guard.values().map(|s| s.revision()).sum()
    }
}

fn default_shell() -> String {
    #[cfg(windows)]
    {
        std::env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".to_string())
    }
    #[cfg(not(windows))]
    {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TermCell {
    ch: char,
    style: AnsiStyle,
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            style: AnsiStyle::default(),
        }
    }
}

struct TerminalBuffer {
    rows: VecDeque<Vec<TermCell>>,
    cursor_row: usize,
    cursor_col: usize,
    saved_cursor: Option<(usize, usize)>,
    viewport_rows: usize,
    viewport_cols: usize,
}

impl TerminalBuffer {
    fn new(viewport_rows: usize, viewport_cols: usize) -> Self {
        Self {
            rows: VecDeque::from([Vec::new()]),
            cursor_row: 0,
            cursor_col: 0,
            saved_cursor: None,
            viewport_rows: viewport_rows.max(4),
            viewport_cols: viewport_cols.max(20),
        }
    }

    fn set_viewport(&mut self, rows: usize, cols: usize) {
        self.viewport_rows = rows.max(4);
        self.viewport_cols = cols.max(20);
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.rows.push_back(Vec::new());
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.saved_cursor = None;
    }

    fn ensure_row(&mut self, row: usize) {
        while self.rows.len() <= row {
            self.rows.push_back(Vec::new());
        }
        while self.rows.len() > MAX_PTY_LINES {
            self.rows.pop_front();
            self.cursor_row = self.cursor_row.saturating_sub(1);
            if let Some((sr, sc)) = self.saved_cursor {
                self.saved_cursor = Some((sr.saturating_sub(1), sc));
            }
        }
    }

    fn write_char(&mut self, ch: char, style: AnsiStyle) {
        if self.cursor_col >= self.viewport_cols {
            self.cursor_row += 1;
            self.cursor_col = 0;
        }
        self.ensure_row(self.cursor_row);
        let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
        let row = &mut self.rows[row_idx];
        if row.len() <= self.cursor_col {
            row.resize(self.cursor_col + 1, TermCell::default());
        }
        row[self.cursor_col] = TermCell { ch, style };
        self.cursor_col += 1;
    }

    fn apply_events(&mut self, events: &[AnsiEvent]) {
        for ev in events {
            match ev {
                AnsiEvent::Char(ch, style) => match *ch {
                    '\r' => self.cursor_col = 0,
                    '\n' => {
                        self.cursor_row += 1;
                        self.ensure_row(self.cursor_row);
                    }
                    '\x08' => {
                        self.cursor_col = self.cursor_col.saturating_sub(1);
                    }
                    '\t' => {
                        let next_tab = ((self.cursor_col / 8) + 1) * 8;
                        self.cursor_col = next_tab.min(self.viewport_cols.saturating_sub(1));
                    }
                    c if c.is_control() => {}
                    c => self.write_char(c, *style),
                },
                AnsiEvent::SaveCursor => {
                    self.saved_cursor = Some((self.cursor_row, self.cursor_col));
                }
                AnsiEvent::RestoreCursor => {
                    if let Some((r, c)) = self.saved_cursor {
                        self.cursor_row = r.min(self.rows.len().saturating_sub(1));
                        self.cursor_col = c;
                    }
                }
                AnsiEvent::ReverseIndex => {
                    self.cursor_row = self.cursor_row.saturating_sub(1);
                }
                AnsiEvent::Csi { final_byte, params } => {
                    self.apply_csi(*final_byte, params);
                }
            }
        }
    }

    fn apply_csi(&mut self, final_byte: char, params: &str) {
        if params.starts_with('?') || params.starts_with('>') {
            return;
        }
        let p = |idx: usize, default: usize| -> usize {
            params
                .split(';')
                .nth(idx)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(default)
        };

        match final_byte {
            'A' => {
                let n = p(0, 1).max(1);
                self.cursor_row = self.cursor_row.saturating_sub(n);
            }
            'B' => {
                let n = p(0, 1).max(1);
                self.cursor_row += n;
                self.ensure_row(self.cursor_row);
            }
            'C' => {
                let n = p(0, 1).max(1);
                self.cursor_col = (self.cursor_col + n).min(self.viewport_cols);
            }
            'D' => {
                let n = p(0, 1).max(1);
                self.cursor_col = self.cursor_col.saturating_sub(n);
            }
            'E' => {
                let n = p(0, 1).max(1);
                self.cursor_row += n;
                self.cursor_col = 0;
                self.ensure_row(self.cursor_row);
            }
            'F' => {
                let n = p(0, 1).max(1);
                self.cursor_row = self.cursor_row.saturating_sub(n);
                self.cursor_col = 0;
            }
            'G' => {
                let col = p(0, 1).max(1) - 1;
                self.cursor_col = col.min(self.viewport_cols);
            }
            'H' | 'f' => {
                let origin = self.rows.len().saturating_sub(self.viewport_rows);
                let row = p(0, 1).max(1) - 1;
                let col = p(1, 1).max(1) - 1;
                self.cursor_row = origin + row;
                self.cursor_col = col.min(self.viewport_cols);
                self.ensure_row(self.cursor_row);
            }
            'K' => {
                let mode = p(0, 0);
                self.ensure_row(self.cursor_row);
                let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
                let row = &mut self.rows[row_idx];
                match mode {
                    0 => {
                        if self.cursor_col < row.len() {
                            row.truncate(self.cursor_col);
                        }
                    }
                    1 => {
                        let end = (self.cursor_col + 1).min(row.len());
                        for cell in &mut row[..end] {
                            *cell = TermCell::default();
                        }
                    }
                    2 => row.clear(),
                    _ => {}
                }
            }
            'J' => {
                let mode = p(0, 0);
                self.ensure_row(self.cursor_row);
                let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
                match mode {
                    0 => {
                        if self.cursor_col < self.rows[row_idx].len() {
                            self.rows[row_idx].truncate(self.cursor_col);
                        }
                        self.rows.truncate(row_idx + 1);
                    }
                    1 => {
                        let origin = self.rows.len().saturating_sub(self.viewport_rows);
                        for r in origin..row_idx {
                            self.rows[r].clear();
                        }
                        let end = (self.cursor_col + 1).min(self.rows[row_idx].len());
                        for cell in &mut self.rows[row_idx][..end] {
                            *cell = TermCell::default();
                        }
                    }
                    2 | 3 => self.clear(),
                    _ => {}
                }
            }
            'P' => {
                let n = p(0, 1).max(1);
                self.ensure_row(self.cursor_row);
                let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
                let row = &mut self.rows[row_idx];
                if self.cursor_col < row.len() {
                    let end = (self.cursor_col + n).min(row.len());
                    row.drain(self.cursor_col..end);
                }
            }
            '@' => {
                let n = p(0, 1).max(1);
                self.ensure_row(self.cursor_row);
                let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
                let row = &mut self.rows[row_idx];
                if row.len() < self.cursor_col {
                    row.resize(self.cursor_col, TermCell::default());
                }
                for _ in 0..n {
                    row.insert(self.cursor_col, TermCell::default());
                }
                if row.len() > self.viewport_cols {
                    row.truncate(self.viewport_cols);
                }
            }
            'X' => {
                let n = p(0, 1).max(1);
                self.ensure_row(self.cursor_row);
                let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
                let row = &mut self.rows[row_idx];
                let end = (self.cursor_col + n).min(row.len());
                for cell in &mut row[self.cursor_col..end] {
                    *cell = TermCell::default();
                }
            }
            's' => {
                self.saved_cursor = Some((self.cursor_row, self.cursor_col));
            }
            'u' => {
                if let Some((r, c)) = self.saved_cursor {
                    self.cursor_row = r.min(self.rows.len().saturating_sub(1));
                    self.cursor_col = c;
                }
            }
            _ => {}
        }
    }

    fn snapshot_view(&self, max_lines: usize) -> StyledTerminalView {
        if self.rows.is_empty() {
            return StyledTerminalView {
                lines: vec![StyledLine::default()],
                cursor: (0, 0),
            };
        }
        let last_non_empty = self
            .rows
            .iter()
            .rposition(|r| !r.is_empty())
            .unwrap_or(0)
            .max(self.cursor_row)
            .min(self.rows.len() - 1);
        let total = last_non_empty + 1;
        let start = total.saturating_sub(max_lines);
        let lines = self
            .rows
            .iter()
            .skip(start)
            .take(total - start)
            .map(|row| {
                let mut line = StyledLine::default();
                for cell in row {
                    line.push_char(cell.ch, cell.style);
                }
                line
            })
            .collect();
        StyledTerminalView {
            lines,
            cursor: (self.cursor_row.saturating_sub(start), self.cursor_col),
        }
    }
}

#[derive(Debug, Clone)]
enum AnsiEvent {
    Char(char, AnsiStyle),
    Csi { final_byte: char, params: String },
    SaveCursor,
    RestoreCursor,
    ReverseIndex,
}

#[derive(Default)]
struct AnsiParser {
    state: AnsiState,
    csi_buf: String,
    osc_buf: String,
    current_style: AnsiStyle,
}

#[derive(Default, Clone, Copy)]
enum AnsiState {
    #[default]
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl AnsiParser {
    fn feed(&mut self, input: &str) -> (Vec<AnsiEvent>, Vec<PathBuf>) {
        let mut out = Vec::with_capacity(input.len());
        let mut cwd_updates = Vec::new();
        for ch in input.chars() {
            match self.state {
                AnsiState::Normal => match ch {
                    '\x1b' => self.state = AnsiState::Esc,
                    _ => out.push(AnsiEvent::Char(ch, self.current_style)),
                },
                AnsiState::Esc => match ch {
                    '[' => {
                        self.csi_buf.clear();
                        self.state = AnsiState::Csi;
                    }
                    ']' => {
                        self.osc_buf.clear();
                        self.state = AnsiState::Osc;
                    }
                    '7' => {
                        out.push(AnsiEvent::SaveCursor);
                        self.state = AnsiState::Normal;
                    }
                    '8' => {
                        out.push(AnsiEvent::RestoreCursor);
                        self.state = AnsiState::Normal;
                    }
                    'M' => {
                        out.push(AnsiEvent::ReverseIndex);
                        self.state = AnsiState::Normal;
                    }
                    _ => self.state = AnsiState::Normal,
                },
                AnsiState::Csi => {
                    if ('@'..='~').contains(&ch) {
                        if ch == 'm' {
                            apply_sgr(&mut self.current_style, &self.csi_buf);
                        } else {
                            out.push(AnsiEvent::Csi {
                                final_byte: ch,
                                params: std::mem::take(&mut self.csi_buf),
                            });
                        }
                        self.csi_buf.clear();
                        self.state = AnsiState::Normal;
                    } else if self.csi_buf.len() < 128 {
                        self.csi_buf.push(ch);
                    }
                }
                AnsiState::Osc => match ch {
                    '\x07' => {
                        if let Some(path) = parse_osc7_path(&self.osc_buf) {
                            cwd_updates.push(path);
                        }
                        self.osc_buf.clear();
                        self.state = AnsiState::Normal;
                    }
                    '\x1b' => self.state = AnsiState::OscEsc,
                    _ => {
                        if self.osc_buf.len() < 2048 {
                            self.osc_buf.push(ch);
                        }
                    }
                },
                AnsiState::OscEsc => {
                    if ch == '\\' {
                        if let Some(path) = parse_osc7_path(&self.osc_buf) {
                            cwd_updates.push(path);
                        }
                        self.osc_buf.clear();
                        self.state = AnsiState::Normal;
                    } else {
                        self.state = AnsiState::Osc;
                    }
                }
            }
        }
        (out, cwd_updates)
    }
}

fn parse_osc7_path(osc: &str) -> Option<PathBuf> {
    let rest = osc.strip_prefix("7;")?;
    let uri = rest.strip_prefix("file://")?;
    let slash_idx = uri.find('/')?;
    let encoded_path = &uri[slash_idx..];
    let decoded = percent_decode(encoded_path);
    if decoded.is_empty() {
        return None;
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn configure_shell_prompt(cmd: &mut CommandBuilder, shell: &str) {
    let lower = shell.to_lowercase();
    if lower.ends_with("zsh") {
        let zdotdir = std::env::temp_dir().join("forja-pty-zsh");
        if std::fs::create_dir_all(&zdotdir).is_ok() {
            let zshenv = concat!(
                "_forja_orig_zdotdir=\"${FORJA_ORIG_ZDOTDIR:-$HOME}\"\n",
                "[ -f \"$_forja_orig_zdotdir/.zshenv\" ] && source \"$_forja_orig_zdotdir/.zshenv\"\n",
            );
            let zprofile = concat!(
                "_forja_orig_zdotdir=\"${FORJA_ORIG_ZDOTDIR:-$HOME}\"\n",
                "[ -f \"$_forja_orig_zdotdir/.zprofile\" ] && source \"$_forja_orig_zdotdir/.zprofile\"\n",
            );
            let zshrc = concat!(
                "_forja_orig_zdotdir=\"${FORJA_ORIG_ZDOTDIR:-$HOME}\"\n",
                "export ZDOTDIR=\"$_forja_orig_zdotdir\"\n",
                "[ -f \"$_forja_orig_zdotdir/.zshrc\" ] && source \"$_forja_orig_zdotdir/.zshrc\"\n",
                "(( ${+functions[p10k]} )) && p10k finalize 2>/dev/null\n",
                "precmd_functions=(${precmd_functions:#*p9k*})\n",
                "precmd_functions=(${precmd_functions:#*p10k*})\n",
                "preexec_functions=(${preexec_functions:#*p9k*})\n",
                "preexec_functions=(${preexec_functions:#*p10k*})\n",
                "chpwd_functions=(${chpwd_functions:#*p9k*})\n",
                "chpwd_functions=(${chpwd_functions:#*p10k*})\n",
                "_forja_precmd() {\n",
                "  printf '\\033]7;file://%s%s\\007' \"${HOST:-localhost}\" \"${PWD}\"\n",
                "}\n",
                "precmd_functions+=(_forja_precmd)\n",
                "PROMPT='%B%F{cyan}>%f%b '\n",
                "RPROMPT=''\n",
                "RPS1=''\n",
            );
            let _ = std::fs::write(zdotdir.join(".zshenv"), zshenv);
            let _ = std::fs::write(zdotdir.join(".zprofile"), zprofile);
            let _ = std::fs::write(zdotdir.join(".zshrc"), zshrc);

            if let Ok(orig) = std::env::var("ZDOTDIR") {
                cmd.env("FORJA_ORIG_ZDOTDIR", orig);
            } else if let Ok(home) = std::env::var("HOME") {
                cmd.env("FORJA_ORIG_ZDOTDIR", home);
            }
            cmd.env("ZDOTDIR", zdotdir.to_string_lossy().as_ref());
            cmd.env("POWERLEVEL9K_INSTANT_PROMPT", "off");
            cmd.env("POWERLEVEL9K_DISABLE_CONFIGURATION_WIZARD", "true");
        }
    } else if lower.ends_with("bash") {
        let rc_path = std::env::temp_dir().join("forja-pty-bashrc");
        let bashrc = concat!(
            "[ -f \"$HOME/.bashrc\" ] && source \"$HOME/.bashrc\"\n",
            "_forja_osc7() { printf '\\033]7;file://%s%s\\007' \"${HOSTNAME:-localhost}\" \"${PWD}\"; }\n",
            "PROMPT_COMMAND=\"_forja_osc7\"\n",
            "PS1='\\[\\e[1;36m\\]>\\[\\e[0m\\] '\n",
        );
        if std::fs::write(&rc_path, bashrc).is_ok() {
            cmd.arg("--rcfile");
            cmd.arg(rc_path.to_string_lossy().as_ref());
        }
    } else if lower.contains("powershell") || lower.contains("pwsh") {
        cmd.arg("-NoLogo");
        cmd.arg("-NoExit");
        cmd.arg("-Command");
        cmd.arg(
            "function prompt { $p = (Get-Location).Path -replace '\\\\','/'; Write-Host -NoNewline (\"$([char]27)]7;file://localhost/$p$([char]7)\"); \"> \" }",
        );
    }
}

fn apply_sgr(style: &mut AnsiStyle, params: &str) {
    if params.is_empty() {
        *style = AnsiStyle::default();
        return;
    }

    let tokens: Vec<&str> = params.split(';').collect();
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        if token.contains(':') {
            let sub: Vec<Option<u16>> = token
                .split(':')
                .map(|s| {
                    if s.is_empty() {
                        None
                    } else {
                        s.parse::<u16>().ok()
                    }
                })
                .collect();
            match sub.first().copied().flatten() {
                Some(38) => {
                    if let Some(color) = parse_extended_color_sub(&sub[1..]) {
                        style.fg = Some(color);
                    }
                }
                Some(48) => {
                    if let Some(color) = parse_extended_color_sub(&sub[1..]) {
                        style.bg = Some(color);
                    }
                }
                Some(code) => apply_simple_sgr(style, code),
                None => *style = AnsiStyle::default(),
            }
            i += 1;
            continue;
        }

        let code = if token.is_empty() {
            0
        } else if let Ok(v) = token.parse::<u16>() {
            v
        } else {
            i += 1;
            continue;
        };

        match code {
            38 | 48 => {
                let is_fg = code == 38;
                let mode = tokens.get(i + 1).and_then(|s| s.parse::<u16>().ok());
                match mode {
                    Some(5) => {
                        if let Some(n) = tokens.get(i + 2).and_then(|s| s.parse::<u8>().ok()) {
                            let color = ansi_256_color(n);
                            if is_fg {
                                style.fg = Some(color);
                            } else {
                                style.bg = Some(color);
                            }
                            i += 3;
                            continue;
                        }
                    }
                    Some(2) => {
                        if let (Some(r), Some(g), Some(b)) = (
                            tokens.get(i + 2).and_then(|s| s.parse::<u8>().ok()),
                            tokens.get(i + 3).and_then(|s| s.parse::<u8>().ok()),
                            tokens.get(i + 4).and_then(|s| s.parse::<u8>().ok()),
                        ) {
                            let color = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                            if is_fg {
                                style.fg = Some(color);
                            } else {
                                style.bg = Some(color);
                            }
                            i += 5;
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            other => apply_simple_sgr(style, other),
        }
        i += 1;
    }
}

fn parse_extended_color_sub(rest: &[Option<u16>]) -> Option<u32> {
    match rest.first().copied().flatten() {
        Some(5) => {
            let n = rest.get(1).copied().flatten()? as u8;
            Some(ansi_256_color(n))
        }
        Some(2) => {
            // Supports both 38:2:r:g:b and 38:2:colorspace:r:g:b
            let (r, g, b) = if rest.len() >= 5 {
                (
                    rest.get(2).copied().flatten()? as u8,
                    rest.get(3).copied().flatten()? as u8,
                    rest.get(4).copied().flatten()? as u8,
                )
            } else {
                (
                    rest.get(1).copied().flatten()? as u8,
                    rest.get(2).copied().flatten()? as u8,
                    rest.get(3).copied().flatten()? as u8,
                )
            };
            Some(((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
        }
        _ => None,
    }
}

fn apply_simple_sgr(style: &mut AnsiStyle, code: u16) {
    match code {
        0 => *style = AnsiStyle::default(),
        1 => style.bold = true,
        2 => style.dim = true,
        3 => style.italic = true,
        4 => style.underline = true,
        7 => style.inverse = true,
        22 => {
            style.bold = false;
            style.dim = false;
        }
        23 => style.italic = false,
        24 => style.underline = false,
        27 => style.inverse = false,
        30..=37 => style.fg = Some(ansi_16_color((code - 30) as u8)),
        39 => style.fg = None,
        40..=47 => style.bg = Some(ansi_16_color((code - 40) as u8)),
        49 => style.bg = None,
        90..=97 => style.fg = Some(ansi_16_color((code - 90 + 8) as u8)),
        100..=107 => style.bg = Some(ansi_16_color((code - 100 + 8) as u8)),
        _ => {}
    }
}

fn ansi_16_color(idx: u8) -> u32 {
    match idx {
        0 => 0x1e222a,  // black
        1 => 0xe06c75,  // red
        2 => 0x98c379,  // green
        3 => 0xe5c07b,  // yellow
        4 => 0x61afef,  // blue
        5 => 0xc678dd,  // magenta
        6 => 0x56b6c2,  // cyan
        7 => 0xdcdfe4,  // white
        8 => 0x5c6370,  // bright black
        9 => 0xf44747,  // bright red
        10 => 0xb5cea8, // bright green
        11 => 0xffd700, // bright yellow
        12 => 0x79c0ff, // bright blue
        13 => 0xd2a8ff, // bright magenta
        14 => 0x76e3ea, // bright cyan
        15 => 0xffffff, // bright white
        _ => 0xe5e7eb,
    }
}

fn ansi_256_color(idx: u8) -> u32 {
    match idx {
        0..=15 => ansi_16_color(idx),
        16..=231 => {
            let n = idx - 16;
            let r_i = n / 36;
            let g_i = (n % 36) / 6;
            let b_i = n % 6;
            let conv = |c: u8| if c == 0 { 0u32 } else { 55 + (c as u32) * 40 };
            (conv(r_i) << 16) | (conv(g_i) << 8) | conv(b_i)
        }
        232..=255 => {
            let v = 8 + (idx as u32 - 232) * 10;
            (v << 16) | (v << 8) | v
        }
    }
}

/// Convierte líneas de texto con secuencias ANSI SGR en `StyledLine` reutilizable por la UI.
pub fn parse_ansi_lines(lines: &[String]) -> Vec<StyledLine> {
    let mut current_style = AnsiStyle::default();
    let mut result = Vec::with_capacity(lines.len());

    for line in lines {
        let mut styled_line = StyledLine::default();
        let bytes = line.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            if bytes[i] == b'\x1b' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                    let mut j = i + 2;
                    while j < bytes.len() && !(0x40..=0x7E).contains(&bytes[j]) {
                        j += 1;
                    }
                    if j < bytes.len() {
                        if bytes[j] == b'm'
                            && let Ok(params) = std::str::from_utf8(&bytes[i + 2..j])
                        {
                            apply_sgr(&mut current_style, params);
                        }
                        i = j + 1;
                        continue;
                    }
                    i += 1;
                    continue;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b']' {
                    let mut j = i + 2;
                    while j < bytes.len() {
                        if bytes[j] == b'\x07' {
                            j += 1;
                            break;
                        }
                        if bytes[j] == b'\x1b' && j + 1 < bytes.len() && bytes[j + 1] == b'\\' {
                            j += 2;
                            break;
                        }
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                i += 1;
                continue;
            }

            if bytes[i] == b'\r' {
                i += 1;
                continue;
            }

            if let Ok(rest) = std::str::from_utf8(&bytes[i..])
                && let Some(ch) = rest.chars().next()
            {
                if ch == '\t' || !ch.is_control() {
                    styled_line.push_char(ch, current_style);
                }
                i += ch.len_utf8();
            } else {
                i += 1;
            }
        }

        result.push(styled_line);
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn pty_executes_command_and_captures_output() {
        let cwd = std::env::current_dir().unwrap();
        let session = PtySession::spawn(&cwd, &[]).unwrap();
        session.write_line("echo FORJA_PTY_OK").unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut found = false;
        while Instant::now() < deadline {
            let joined = session.snapshot_lines(100).join("\n");
            if joined.contains("FORJA_PTY_OK") {
                found = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        session.kill();
        assert!(found, "No se capturó FORJA_PTY_OK desde el PTY");
    }

    #[test]
    fn ansi_parser_tracks_colors_styles_and_resets() {
        let mut parser = AnsiParser::default();
        let mut term = TerminalBuffer::new(24, 100);

        let input = "\x1b[1;31mERR\x1b[0m \x1b[38;5;196m256\x1b[0m \x1b[38;2;10;20;30;48:2::40:50:60mRGB\x1b[7mINV\x1b[0m";
        let (events, cwds) = parser.feed(input);
        assert!(cwds.is_empty());
        term.apply_events(&events);
        let view = term.snapshot_view(100);

        assert_eq!(view.lines[0].plain_text(), "ERR 256 RGBINV");
        let spans = &view.lines[0].spans;
        assert_eq!(spans[0].text, "ERR");
        assert!(spans[0].style.bold);
        assert_eq!(spans[0].style.fg, Some(ansi_16_color(1)));

        assert_eq!(spans[1].text, " ");
        assert_eq!(spans[1].style, AnsiStyle::default());

        assert_eq!(spans[2].text, "256");
        assert_eq!(spans[2].style.fg, Some(ansi_256_color(196)));

        assert_eq!(spans[4].text, "RGB");
        assert_eq!(spans[4].style.fg, Some(0x0a141e));
        assert_eq!(spans[4].style.bg, Some(0x28323c));

        assert_eq!(spans[5].text, "INV");
        assert!(spans[5].style.inverse);
    }

    #[test]
    fn parses_osc7_paths_and_detects_git_info() {
        let mut parser = AnsiParser::default();
        let (_, cwds) = parser.feed("\x1b]7;file://MacBook.local/Users/rimtzg/My%20Project\x07");
        assert_eq!(
            cwds,
            vec![PathBuf::from("/Users/rimtzg/My Project")]
        );

        let (_, cwds_empty_host) = parser.feed("\x1b]7;file:///tmp/demo\x1b\\");
        assert_eq!(cwds_empty_host, vec![PathBuf::from("/tmp/demo")]);

        let (_, ignored) = parser.feed("\x1b]0;Window Title\x07");
        assert!(ignored.is_empty());

        let cwd = std::env::current_dir().unwrap();
        let git = detect_git_info(&cwd);
        assert!(git.is_some());
    }

    #[test]
    fn zsh_tab_completion_keeps_prompt_and_clears_on_enter() {
        let mut parser = AnsiParser::default();
        let mut term = TerminalBuffer::new(24, 100);

        // Prompt "> cd super", then zsh prints completion list below and moves cursor back up
        let (ev1, _) = parser.feed("> cd super\r\nsuper-a/  super-b/\r\n\x1b[2A\x1b[10C");
        term.apply_events(&ev1);
        let v1 = term.snapshot_view(100);
        assert_eq!(v1.cursor, (0, 10));
        assert_eq!(v1.lines.len(), 2);
        assert_eq!(v1.lines[0].plain_text(), "> cd super");
        assert_eq!(v1.lines[1].plain_text(), "super-a/  super-b/");

        // User completes "-a/" on the same prompt line, then presses Enter which emits CSI J
        let (ev2, _) = parser.feed("-a/\x1b[J\r\n");
        term.apply_events(&ev2);
        let v2 = term.snapshot_view(100);
        assert_eq!(v2.lines.len(), 2);
        assert_eq!(v2.lines[0].plain_text(), "> cd super-a/");
        assert_eq!(v2.lines[1].plain_text(), "");
        assert_eq!(v2.cursor, (1, 0));
    }

    #[test]
    fn parse_ansi_lines_extracts_sgr_colors_and_strips_escapes() {
        let lines = vec![
            "\x1b[32m[ESLint]\x1b[39m Found 0 error".to_string(),
            "\x1b[1;31mERR\x1b[0m plain".to_string(),
        ];
        let parsed = parse_ansi_lines(&lines);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].plain_text(), "[ESLint] Found 0 error");
        assert_eq!(parsed[0].spans[0].text, "[ESLint]");
        assert_eq!(parsed[0].spans[0].style.fg, Some(ansi_16_color(2)));
        assert_eq!(parsed[0].spans[1].style.fg, None);
        assert_eq!(parsed[1].spans[0].text, "ERR");
        assert!(parsed[1].spans[0].style.bold);
        assert_eq!(parsed[1].spans[0].style.fg, Some(ansi_16_color(1)));
        assert_eq!(parsed[1].spans[1].text, " plain");
        assert_eq!(parsed[1].spans[1].style, AnsiStyle::default());
    }
}
