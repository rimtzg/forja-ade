use forja_core::{Locale, TextKey, t};
use gpui_kit::component::input::{EditorState, InputState, Position};
use gpui_kit::*;
use std::path::{Path, PathBuf};

/// Detecta el lenguaje de resaltado `tree-sitter` a partir de la extensión del archivo.
pub fn detect_language(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "rs" => "rust",
        "toml" => "toml",
        "json" => "json",
        "md" | "markdown" => "markdown",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "bash",
        "yml" | "yaml" => "yaml",
        "html" | "htm" => "html",
        "css" => "css",
        "diff" | "patch" => "diff",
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

/// Muestrea las líneas del archivo devolviendo `(línea_1_based, densidad_0_a_1)` para el minimapa.
pub fn build_minimap_bars(content: &str, max_samples: usize) -> Vec<(usize, f32)> {
    if max_samples == 0 {
        return Vec::new();
    }
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return vec![(1, 0.1)];
    }

    let step = (lines.len() as f32 / max_samples as f32).max(1.0);
    let sample_count = lines.len().min(max_samples);
    let mut bars = Vec::with_capacity(sample_count);

    for i in 0..sample_count {
        let idx = ((i as f32 * step) as usize).min(lines.len() - 1);
        let len = lines[idx].trim_end().chars().count();
        let density = if len == 0 {
            0.08
        } else {
            (len as f32 / 90.0).clamp(0.15, 1.0)
        };
        bars.push((idx + 1, density));
    }
    bars
}

/// Buffer de edición de código estilo Sublime Text con `EditorState`, búsqueda/reemplazo y *Go to Line*.
pub struct CodeEditorBuffer {
    pub path: PathBuf,
    pub display_path: String,
    pub language: &'static str,
    pub editor_state: Entity<EditorState>,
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

        Self {
            path: full_path,
            display_path: rel_path.to_string(),
            language,
            editor_state,
            saved_content: content,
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
        assert_eq!(detect_language(Path::new("app/page.tsx")), "typescript");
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
    fn build_minimap_samples_lines() {
        let content = (1..=200)
            .map(|i| format!("let x_{i} = {};", "a".repeat(i % 40)))
            .collect::<Vec<_>>()
            .join("\n");
        let bars = build_minimap_bars(&content, 50);
        assert_eq!(bars.len(), 50);
        assert_eq!(bars[0].0, 1);
        assert!(bars.iter().all(|(_, d)| *d >= 0.08 && *d <= 1.0));
    }
}
