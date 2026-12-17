use gpui_kit::component::input::EditorState;
use gpui_kit::*;
use std::path::{Path, PathBuf};

/// Aplica un fragmento de formato Markdown al final del contenido actual.
pub fn apply_markdown_snippet(content: &str, snippet: &str) -> String {
    if content.is_empty() {
        snippet.to_string()
    } else if content.ends_with('\n') {
        format!("{content}{snippet}")
    } else {
        format!("{content}\n{snippet}")
    }
}

/// Buffer para el editor/lector Markdown estilo StackEdit con vista previa en vivo y scroll sync.
pub struct MarkdownBuffer {
    pub path: PathBuf,
    pub display_path: String,
    pub editor_state: Entity<EditorState>,
    pub saved_content: String,
    pub preview_scroll: ScrollHandle,
    pub is_untitled: bool,
}

impl MarkdownBuffer {
    pub fn open(
        workspace_root: &Path,
        rel_path: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let raw_path = PathBuf::from(rel_path);
        let full_path = if raw_path.is_absolute() {
            raw_path
        } else {
            workspace_root.join(raw_path)
        };
        let content = std::fs::read_to_string(&full_path)
            .unwrap_or_else(|err| format!("# {}\n\nNo se pudo leer: {err}\n", rel_path));

        let initial = content.clone();
        let editor_state = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .language("markdown")
                .line_number(true);
            st.set_value(initial, window, cx);
            st
        });

        Self {
            path: full_path,
            display_path: rel_path.to_string(),
            editor_state,
            saved_content: content,
            preview_scroll: ScrollHandle::new(),
            is_untitled: false,
        }
    }

    pub fn open_untitled(display_name: &str, window: &mut Window, cx: &mut App) -> Self {
        let editor_state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(true)
        });

        Self {
            path: PathBuf::new(),
            display_path: display_name.to_string(),
            editor_state,
            saved_content: String::new(),
            preview_scroll: ScrollHandle::new(),
            is_untitled: true,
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

    pub fn insert_format_snippet(
        &self,
        snippet: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let current = self.current_content(cx);
        let next = apply_markdown_snippet(&current, snippet);
        self.editor_state.update(cx, |st, cx| {
            st.set_value(next, window, cx);
        });
        self.sync_preview_scroll(1.0);
    }

    /// Sincroniza el desplazamiento del panel de vista previa según un ratio `0.0..=1.0`.
    pub fn sync_preview_scroll(&self, ratio: f32) {
        let max = self.preview_scroll.max_offset();
        let target_y = -(max.y * ratio.clamp(0.0, 1.0));
        self.preview_scroll.set_offset(point(px(0.0), target_y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn appends_markdown_snippets_cleanly() {
        assert_eq!(apply_markdown_snippet("", "# Titulo"), "# Titulo");
        assert_eq!(
            apply_markdown_snippet("hola\n", "**bold**"),
            "hola\n**bold**"
        );
        assert_eq!(
            apply_markdown_snippet("hola", "- item"),
            "hola\n- item"
        );
    }
}
