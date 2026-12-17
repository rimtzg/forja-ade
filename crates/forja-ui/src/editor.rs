use forja_core::{Locale, TextKey, t};
use gpui_kit::component::highlighter::{HighlightTheme, SyntaxHighlighter};
use gpui_kit::component::input::{EditorState, InputState, Position};
use gpui_kit::component::{ActiveTheme, Rope};
use gpui_kit::*;
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Detecta el lenguaje de resaltado `tree-sitter` a partir de la extensión o nombre del archivo.
pub fn detect_language(path: &Path) -> &'static str {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    match file_name.as_str() {
        "makefile" | "gnumakefile" => return "make",
        "cmakelists.txt" => return "cmake",
        "gemfile" | "rakefile" => return "ruby",
        _ => {}
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "rs" => "rust",
        "toml" => "toml",
        "json" | "jsonc" => "json",
        "md" | "markdown" => "markdown",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyi" => "python",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "bash",
        "yml" | "yaml" => "yaml",
        "html" | "htm" => "html",
        "css" => "css",
        "diff" | "patch" => "diff",
        "astro" => "astro",
        "c" | "h" => "c",
        "cmake" => "cmake",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "ejs" => "ejs",
        "ex" | "exs" => "elixir",
        "erb" => "erb",
        "go" => "go",
        "graphql" | "gql" => "graphql",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "lua" => "lua",
        "mk" => "make",
        "php" => "php",
        "proto" => "proto",
        "rb" => "ruby",
        "scala" | "sc" => "scala",
        "svelte" => "svelte",
        "swift" => "swift",
        "zig" => "zig",
        _ => "plain",
    }
}

/// Reemplaza todas las ocurrencias de `needle` por `replacement` y devuelve `(nuevo_texto, reemplazos)`.
pub fn find_and_replace_all(content: &str, needle: &str, replacement: &str) -> (String, usize) {
    if needle.is_empty() {
        return (content.to_string(), 0);
    }
    let count = content.matches(needle).count();
    if count == 0 {
        return (content.to_string(), 0);
    }
    (content.replace(needle, replacement), count)
}

const MINIMAP_LINE_STRIDE: f32 = 3.0;
const MINIMAP_BAR_HEIGHT: f32 = 2.0;
const MINIMAP_CHAR_WIDTH: f32 = 0.85;
const MINIMAP_PAD_X: f32 = 5.0;
const MINIMAP_PAD_Y: f32 = 6.0;
const MINIMAP_MAX_COLS: usize = 100;

/// Segmento coloreado dentro de una línea del minimapa.
#[derive(Debug, Clone, PartialEq)]
pub struct MinimapSegment {
    pub start_col: usize,
    pub len: usize,
    pub color: Hsla,
}

/// Representación de una línea de código en el minimapa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MinimapLine {
    pub segments: Vec<MinimapSegment>,
}

/// Cálculo del viewport y recuadro visible del minimapa.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimapViewport {
    pub map_start_line: f32,
    pub visible_map_lines: f32,
    pub show_frame: bool,
    pub frame_top: f32,
    pub frame_height: f32,
}

/// Construye las líneas coloreadas del minimapa usando `SyntaxHighlighter` y el `HighlightTheme` activo.
pub fn build_minimap_lines(
    content: &str,
    highlighter: &mut SyntaxHighlighter,
    highlight_theme: &HighlightTheme,
    default_fg: Hsla,
) -> Vec<MinimapLine> {
    if content.is_empty() {
        return vec![MinimapLine::default()];
    }

    let rope = Rope::from(content);
    highlighter.update(None, &rope, None);
    let styles = highlighter.styles(&(0..content.len()), highlight_theme);

    let mut lines = Vec::new();
    let mut style_idx = 0usize;
    let mut byte_offset = 0usize;

    for raw_line in content.split('\n') {
        let line_len = raw_line.len();
        let line_start = byte_offset;
        let line_end = line_start + line_len;

        while style_idx < styles.len() && styles[style_idx].0.end <= line_start {
            style_idx += 1;
        }

        let mut segments: Vec<MinimapSegment> = Vec::new();
        let mut col = 0usize;
        let mut local_style_idx = style_idx;

        for (rel_byte, ch) in raw_line.char_indices() {
            if col >= MINIMAP_MAX_COLS {
                break;
            }
            if ch == '\r' {
                continue;
            }
            if ch == '\t' {
                col += 4;
                continue;
            }
            if ch.is_whitespace() {
                col += 1;
                continue;
            }

            let abs_byte = line_start + rel_byte;
            while local_style_idx < styles.len() && styles[local_style_idx].0.end <= abs_byte {
                local_style_idx += 1;
            }
            let color = if local_style_idx < styles.len()
                && styles[local_style_idx].0.start <= abs_byte
                && abs_byte < styles[local_style_idx].0.end
            {
                styles[local_style_idx].1.color.unwrap_or(default_fg)
            } else {
                default_fg
            }
            .opacity(0.85);

            if let Some(last) = segments.last_mut()
                && last.start_col + last.len == col
                && last.color == color
            {
                last.len += 1;
            } else {
                segments.push(MinimapSegment {
                    start_col: col,
                    len: 1,
                    color,
                });
            }
            col += 1;
        }

        lines.push(MinimapLine { segments });
        byte_offset = line_end + 1; // +1 por '\n'
    }

    if lines.is_empty() {
        lines.push(MinimapLine::default());
    }
    lines
}

/// Calcula la ventana visible del minimapa y la posición del recuadro de viewport.
pub fn compute_minimap_viewport(
    total_lines: usize,
    vis_start: f32,
    vis_end: f32,
    avail_height: f32,
    line_stride: f32,
) -> MinimapViewport {
    let safe_stride = line_stride.max(0.5);
    let safe_avail = avail_height.max(1.0);
    let total = total_lines.max(1) as f32;
    let visible_map_lines = (safe_avail / safe_stride).floor().max(1.0);
    let vis_span = (vis_end - vis_start).max(1.0).min(total);
    let show_frame = vis_span < (total - 0.5);

    let map_start_line = if total <= visible_map_lines {
        0.0
    } else {
        let max_scroll = (total - vis_span).max(1.0);
        let progress = (vis_start / max_scroll).clamp(0.0, 1.0);
        progress * (total - visible_map_lines)
    };

    let frame_height = (vis_span * safe_stride).max(18.0).min(safe_avail);
    let frame_top = if !show_frame {
        0.0
    } else {
        ((vis_start - map_start_line) * safe_stride).clamp(0.0, (safe_avail - frame_height).max(0.0))
    };

    MinimapViewport {
        map_start_line,
        visible_map_lines,
        show_frame,
        frame_top,
        frame_height,
    }
}

fn hash_text(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

/// Vista del minimapa con resaltado de sintaxis y recuadro de posición visible.
pub struct CodeEditorMinimap {
    editor_state: Entity<EditorState>,
    highlighter: SyntaxHighlighter,
    cached_text_len: usize,
    cached_text_hash: u64,
    cached_theme_ptr: usize,
    cached_lines: Vec<MinimapLine>,
    last_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    is_dragging: bool,
}

impl CodeEditorMinimap {
    pub fn new(
        editor_state: Entity<EditorState>,
        language: &'static str,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&editor_state, |_, _, cx| cx.notify()).detach();
        Self {
            editor_state,
            highlighter: SyntaxHighlighter::new(language),
            cached_text_len: usize::MAX,
            cached_text_hash: 0,
            cached_theme_ptr: 0,
            cached_lines: Vec::new(),
            last_bounds: Rc::new(Cell::new(None)),
            is_dragging: false,
        }
    }

    fn ensure_lines_cached(&mut self, cx: &App) {
        let content = self.editor_state.read(cx).value().to_string();
        let text_len = content.len();
        let text_hash = hash_text(&content);
        let theme = cx.theme();
        let theme_ptr = Arc::as_ptr(&theme.highlight_theme) as usize;

        if self.cached_text_len == text_len
            && self.cached_text_hash == text_hash
            && self.cached_theme_ptr == theme_ptr
        {
            return;
        }

        let default_fg = theme
            .highlight_theme
            .style
            .editor_foreground
            .unwrap_or(theme.foreground);
        self.cached_lines = build_minimap_lines(
            &content,
            &mut self.highlighter,
            &theme.highlight_theme,
            default_fg,
        );
        self.cached_text_len = text_len;
        self.cached_text_hash = text_hash;
        self.cached_theme_ptr = theme_ptr;
    }

    fn viewport_rows(&self, cx: &App) -> (f32, f32) {
        let st = self.editor_state.read(cx);
        let total_lines = self.cached_lines.len().max(1);
        if let Some(range) = st.visible_row_range() {
            return (range.start as f32, range.end.max(range.start + 1) as f32);
        }
        (0.0, total_lines as f32)
    }

    fn scroll_to_mouse_y(&self, mouse_y: Pixels, cx: &mut Context<Self>) {
        let Some(bounds) = self.last_bounds.get() else {
            return;
        };
        let total_lines = self.cached_lines.len().max(1);
        let avail_height = (f32::from(bounds.size.height) - MINIMAP_PAD_Y * 2.0).max(1.0);
        let local_y = (f32::from(mouse_y - bounds.origin.y) - MINIMAP_PAD_Y).clamp(0.0, avail_height);

        let (vis_start, vis_end) = self.viewport_rows(cx);
        let vis_span = (vis_end - vis_start).max(1.0);
        let vp = compute_minimap_viewport(
            total_lines,
            vis_start,
            vis_end,
            avail_height,
            MINIMAP_LINE_STRIDE,
        );

        let target_center_line = vp.map_start_line + (local_y / MINIMAP_LINE_STRIDE);
        let target_top_line = (target_center_line - vis_span * 0.5)
            .clamp(0.0, (total_lines as f32 - vis_span).max(0.0));

        self.editor_state.update(cx, |st, cx| {
            let line_h = st
                .line_height()
                .map(f32::from)
                .filter(|h| *h > 0.0)
                .unwrap_or(18.0);
            st.set_scroll_y_f64(-(target_top_line as f64 * line_h as f64), cx);
        });
    }
}

impl Render for CodeEditorMinimap {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_lines_cached(cx);
        let theme = cx.theme().clone();
        let total_lines = self.cached_lines.len().max(1);
        let (vis_start, vis_end) = self.viewport_rows(cx);
        let lines = self.cached_lines.clone();
        let last_bounds = Rc::clone(&self.last_bounds);

        let editor_bg = theme
            .highlight_theme
            .style
            .editor_background
            .unwrap_or(theme.background);
        let frame_fill = theme.primary.opacity(0.14);
        let frame_border = theme.primary.opacity(0.65);

        div()
            .id("code-editor-minimap")
            .w(px(96.0))
            .min_w(px(96.0))
            .flex_shrink_0()
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .bg(editor_bg)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.is_dragging = true;
                    this.scroll_to_mouse_y(event.position.y, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.is_dragging {
                    this.scroll_to_mouse_y(event.position.y, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.is_dragging = false;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.is_dragging = false;
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        last_bounds.set(Some(bounds));
                        bounds
                    },
                    move |bounds, _, window, _| {
                        let avail_height =
                            (f32::from(bounds.size.height) - MINIMAP_PAD_Y * 2.0).max(1.0);
                        let vp = compute_minimap_viewport(
                            total_lines,
                            vis_start,
                            vis_end,
                            avail_height,
                            MINIMAP_LINE_STRIDE,
                        );

                        let start_idx = (vp.map_start_line.floor() as usize).min(lines.len());
                        let end_idx = ((vp.map_start_line + vp.visible_map_lines).ceil() as usize
                            + 1)
                        .min(lines.len());
                        let max_seg_right = f32::from(bounds.size.width) - MINIMAP_PAD_X;

                        for (idx, line) in lines[start_idx..end_idx].iter().enumerate() {
                            let line_idx = (start_idx + idx) as f32;
                            let y_rel = MINIMAP_PAD_Y + (line_idx - vp.map_start_line) * MINIMAP_LINE_STRIDE;
                            if y_rel + MINIMAP_BAR_HEIGHT < 0.0
                                || y_rel > f32::from(bounds.size.height)
                            {
                                continue;
                            }
                            let y = bounds.origin.y + px(y_rel);
                            for seg in &line.segments {
                                let x_rel = MINIMAP_PAD_X + seg.start_col as f32 * MINIMAP_CHAR_WIDTH;
                                if x_rel >= max_seg_right {
                                    continue;
                                }
                                let w = (seg.len as f32 * MINIMAP_CHAR_WIDTH)
                                    .max(1.5)
                                    .min(max_seg_right - x_rel);
                                let seg_bounds = Bounds::new(
                                    point(bounds.origin.x + px(x_rel), y),
                                    size(px(w), px(MINIMAP_BAR_HEIGHT)),
                                );
                                window.paint_quad(fill(seg_bounds, seg.color));
                            }
                        }

                        if vp.show_frame {
                            let frame_bounds = Bounds::new(
                                point(
                                    bounds.origin.x + px(2.0),
                                    bounds.origin.y + px(MINIMAP_PAD_Y + vp.frame_top),
                                ),
                                size(
                                    (bounds.size.width - px(4.0)).max(px(4.0)),
                                    px(vp.frame_height),
                                ),
                            );
                            window.paint_quad(
                                fill(frame_bounds, frame_fill).corner_radii(px(3.0)),
                            );
                            window.paint_quad(
                                outline(frame_bounds, frame_border, BorderStyle::Solid)
                                    .corner_radii(px(3.0)),
                            );
                        }
                    },
                )
                .size_full(),
            )
    }
}

/// Indica si una ruta representa un archivo temporal sin título (`untitled:<n>`).
pub fn is_untitled_path(path: &str) -> bool {
    path.starts_with("untitled:")
}

/// Formatea el nombre corto de un archivo para pestañas y barras del editor.
pub fn format_editor_tab_name(path: &str, locale: Locale) -> String {
    if let Some(num) = path.strip_prefix("untitled:") {
        if locale == Locale::Es {
            return format!("Sin título-{num}");
        }
        return format!("Untitled-{num}");
    }
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_string()
}

/// Buffer de edición de código estilo Sublime Text con `EditorState`, búsqueda/reemplazo y *Go to Line*.
pub struct CodeEditorBuffer {
    pub path: PathBuf,
    pub display_path: String,
    pub is_untitled: bool,
    pub language: &'static str,
    pub editor_state: Entity<EditorState>,
    pub minimap: Entity<CodeEditorMinimap>,
    pub saved_content: String,
    pub goto_input: Entity<InputState>,
    pub find_input: Entity<InputState>,
    pub replace_input: Entity<InputState>,
    pub show_find_bar: bool,
    pub show_goto_bar: bool,
}

impl CodeEditorBuffer {
    pub fn open(
        workspace_root: &Path,
        rel_path: &str,
        initial_line: Option<usize>,
        locale: Locale,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let raw_path = PathBuf::from(rel_path);
        let full_path = if raw_path.is_absolute() {
            raw_path
        } else {
            workspace_root.join(raw_path)
        };
        let language = detect_language(&full_path);
        let content = std::fs::read_to_string(&full_path)
            .unwrap_or_else(|err| format!("// No se pudo leer {}: {err}\n", full_path.display()));

        let content_for_state = content.clone();
        let editor_state = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .language(language)
                .line_number(true);
            st.set_value(content_for_state, window, cx);
            if let Some(line) = initial_line {
                let zero_based = line.saturating_sub(1);
                st.set_cursor_position(
                    Position::new(u32::try_from(zero_based).unwrap_or(u32::MAX), 0),
                    window,
                    cx,
                );
            }
            st
        });

        let goto_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderGoToLine))
        });
        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderFind)));
        let replace_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderReplace))
        });

        let minimap = cx.new(|cx| CodeEditorMinimap::new(editor_state.clone(), language, cx));

        Self {
            path: full_path,
            display_path: rel_path.to_string(),
            is_untitled: false,
            language,
            editor_state,
            minimap,
            saved_content: content,
            goto_input,
            find_input,
            replace_input,
            show_find_bar: false,
            show_goto_bar: false,
        }
    }

    pub fn open_untitled(
        display_name: &str,
        locale: Locale,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let language = "plain";
        let editor_state = cx.new(|cx| EditorState::new(window, cx).language(language).line_number(true));
        let goto_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderGoToLine))
        });
        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderFind)));
        let replace_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderReplace))
        });
        let minimap = cx.new(|cx| CodeEditorMinimap::new(editor_state.clone(), language, cx));

        Self {
            path: PathBuf::new(),
            display_path: display_name.to_string(),
            is_untitled: true,
            language,
            editor_state,
            minimap,
            saved_content: String::new(),
            goto_input,
            find_input,
            replace_input,
            show_find_bar: false,
            show_goto_bar: false,
        }
    }

    pub fn current_content(&self, cx: &App) -> String {
        self.editor_state.read(cx).value().to_string()
    }

    pub fn is_dirty(&self, cx: &App) -> bool {
        self.current_content(cx) != self.saved_content
    }

    pub fn save(&mut self, cx: &App) -> anyhow::Result<()> {
        let content = self.current_content(cx);
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, &content)?;
        self.saved_content = content;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn reload(&mut self, window: &mut Window, cx: &mut App) -> anyhow::Result<()> {
        let content = std::fs::read_to_string(&self.path)?;
        let next = content.clone();
        self.editor_state.update(cx, |st, cx| {
            st.set_value(next, window, cx);
        });
        self.saved_content = content;
        Ok(())
    }

    pub fn jump_to_line(&self, line_1_based: usize, window: &mut Window, cx: &mut App) {
        let target = u32::try_from(line_1_based.saturating_sub(1)).unwrap_or(u32::MAX);
        self.editor_state.update(cx, |st, cx| {
            st.set_cursor_position(Position::new(target, 0), window, cx);
        });
    }

    pub fn replace_all(&mut self, window: &mut Window, cx: &mut App) -> usize {
        let needle = self.find_input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        let current = self.current_content(cx);
        let (updated, count) = find_and_replace_all(&current, &needle, &replacement);
        if count > 0 {
            self.editor_state.update(cx, |st, cx| {
                st.set_value(updated, window, cx);
            });
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn detects_languages_from_extensions() {
        assert_eq!(detect_language(Path::new("src/main.rs")), "rust");
        assert_eq!(detect_language(Path::new("Cargo.toml")), "toml");
        assert_eq!(detect_language(Path::new("docs/README.md")), "markdown");
        assert_eq!(detect_language(Path::new("app/page.tsx")), "tsx");
        assert_eq!(detect_language(Path::new("app/index.ts")), "typescript");
        assert_eq!(detect_language(Path::new("cmd/server.go")), "go");
        assert_eq!(detect_language(Path::new("src/engine.cpp")), "cpp");
        assert_eq!(detect_language(Path::new("Makefile")), "make");
        assert_eq!(detect_language(Path::new("CMakeLists.txt")), "cmake");
        assert_eq!(detect_language(Path::new("build.zig")), "zig");
        assert_eq!(detect_language(Path::new("App.swift")), "swift");
        assert_eq!(detect_language(Path::new("Card.svelte")), "svelte");
        assert_eq!(detect_language(Path::new("notes.unknown")), "plain");
    }

    #[::core::prelude::v1::test]
    fn find_and_replace_all_counts_matches() {
        let (out, count) = find_and_replace_all("foo bar foo", "foo", "baz");
        assert_eq!(count, 2);
        assert_eq!(out, "baz bar baz");

        let (unchanged, zero) = find_and_replace_all("hello", "", "x");
        assert_eq!(zero, 0);
        assert_eq!(unchanged, "hello");
    }

    #[::core::prelude::v1::test]
    fn build_minimap_lines_preserves_syntax_colors_and_indentation() {
        let code = "fn main() {\n    let count = 42;\n    // comentario\n}\n";
        let mut highlighter = SyntaxHighlighter::new("rust");
        let theme = HighlightTheme::default_dark();
        let default_fg = Hsla::from(rgb(0xffffff));

        let lines = build_minimap_lines(code, &mut highlighter, &theme, default_fg);
        assert!(lines.len() >= 4);
        assert!(!lines[0].segments.is_empty());
        // La segunda línea tiene 4 espacios de indentación
        assert_eq!(lines[1].segments[0].start_col, 4);

        let distinct_colors: std::collections::HashSet<u32> = lines
            .iter()
            .flat_map(|l| l.segments.iter())
            .map(|s| {
                s.color.h.to_bits()
                    ^ s.color.s.to_bits().rotate_left(10)
                    ^ s.color.l.to_bits().rotate_left(20)
            })
            .collect();
        assert!(distinct_colors.len() >= 2);
    }

    #[::core::prelude::v1::test]
    fn compute_minimap_viewport_handles_short_and_long_files() {
        // Archivo corto que cabe entero en el viewport del editor: no muestra recuadro
        let short_vp = compute_minimap_viewport(20, 0.0, 20.0, 300.0, 3.0);
        assert!(!short_vp.show_frame);
        assert_eq!(short_vp.map_start_line, 0.0);

        // Archivo largo: muestra recuadro y desplaza proporcionalmente el minimapa
        let top_vp = compute_minimap_viewport(500, 0.0, 40.0, 300.0, 3.0);
        assert!(top_vp.show_frame);
        assert_eq!(top_vp.map_start_line, 0.0);
        assert!(top_vp.frame_top <= 0.1);

        let mid_vp = compute_minimap_viewport(500, 230.0, 270.0, 300.0, 3.0);
        assert!(mid_vp.show_frame);
        assert!(mid_vp.map_start_line > 0.0);
        assert!(mid_vp.frame_top > 0.0);

        let bottom_vp = compute_minimap_viewport(500, 460.0, 500.0, 300.0, 3.0);
        assert!(bottom_vp.show_frame);
        assert!(bottom_vp.map_start_line >= 399.0);
        assert!((bottom_vp.frame_top + bottom_vp.frame_height - 300.0).abs() < 1.0);
    }
}
