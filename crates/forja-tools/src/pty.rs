use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const MAX_PTY_LINES: usize = 2000;

/// Sesión interactiva de terminal PTY respaldada por `portable-pty`.
pub struct PtySession {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    lines: Arc<Mutex<VecDeque<String>>>,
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
        for (k, v) in env {
            cmd.env(k, v);
        }

        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        let lines = Arc::new(Mutex::new(VecDeque::from([String::new()])));
        let revision = Arc::new(AtomicU64::new(1));
        let alive = Arc::new(AtomicBool::new(true));

        let lines_bg = Arc::clone(&lines);
        let rev_bg = Arc::clone(&revision);
        let alive_bg = Arc::clone(&alive);

        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut ansi = AnsiStripper::default();
            let mut pending_cr = false;
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let chunk = String::from_utf8_lossy(&buf[..n]);
                        let clean = ansi.feed(&chunk);
                        if !clean.is_empty() {
                            let mut guard = lines_bg.lock().expect("mutex de líneas PTY envenenado");
                            apply_terminal_text(&mut guard, &clean, &mut pending_cr);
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
            lines,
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
        let master = self.master.lock().expect("mutex master PTY envenenado");
        master.resize(PtySize {
            rows: rows.max(4),
            cols: cols.max(20),
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    pub fn snapshot_lines(&self, max_lines: usize) -> Vec<String> {
        let guard = self.lines.lock().expect("mutex líneas PTY envenenado");
        let start = guard.len().saturating_sub(max_lines);
        guard.iter().skip(start).cloned().collect()
    }

    pub fn clear(&self) {
        let mut guard = self.lines.lock().expect("mutex líneas PTY envenenado");
        guard.clear();
        guard.push_back(String::new());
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

fn apply_terminal_text(lines: &mut VecDeque<String>, text: &str, pending_cr: &mut bool) {
    if lines.is_empty() {
        lines.push_back(String::new());
    }
    for ch in text.chars() {
        match ch {
            '\n' => {
                *pending_cr = false;
                lines.push_back(String::new());
                while lines.len() > MAX_PTY_LINES {
                    lines.pop_front();
                }
            }
            '\r' => {
                *pending_cr = true;
            }
            '\x08' => {
                *pending_cr = false;
                if let Some(last) = lines.back_mut() {
                    last.pop();
                }
            }
            c if c.is_control() && c != '\t' => {}
            c => {
                if let Some(last) = lines.back_mut() {
                    if *pending_cr {
                        last.clear();
                        *pending_cr = false;
                    }
                    last.push(c);
                }
            }
        }
    }
}

#[derive(Default)]
struct AnsiStripper {
    state: AnsiState,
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

impl AnsiStripper {
    fn feed(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for ch in input.chars() {
            match self.state {
                AnsiState::Normal => match ch {
                    '\x1b' => self.state = AnsiState::Esc,
                    _ => out.push(ch),
                },
                AnsiState::Esc => match ch {
                    '[' => self.state = AnsiState::Csi,
                    ']' => self.state = AnsiState::Osc,
                    _ => self.state = AnsiState::Normal,
                },
                AnsiState::Csi => {
                    if ('@'..='~').contains(&ch) {
                        self.state = AnsiState::Normal;
                    }
                }
                AnsiState::Osc => match ch {
                    '\x07' => self.state = AnsiState::Normal,
                    '\x1b' => self.state = AnsiState::OscEsc,
                    _ => {}
                },
                AnsiState::OscEsc => {
                    if ch == '\\' {
                        self.state = AnsiState::Normal;
                    } else {
                        self.state = AnsiState::Osc;
                    }
                }
            }
        }
        out
    }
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
}
