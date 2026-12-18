use gpui_kit::component::input::EditorState;
use gpui_kit::*;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Acciones de formato disponibles en la barra de herramientas del editor Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownFormatAction {
    Bold,
    Italic,
    Heading,
    Strikethrough,
    BulletedList,
    NumberedList,
    Checklist,
    Quote,
    Code,
    Table,
    Link,
    Image,
}

/// Edición calculada sobre el documento Markdown y la nueva selección resultante.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownEdit {
    pub replace_range: Range<usize>,
    pub replacement: String,
    pub new_selection: Range<usize>,
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn wrap_or_toggle_inline(
    content: &str,
    start: usize,
    end: usize,
    prefix: &str,
    suffix: &str,
    placeholder: &str,
) -> MarkdownEdit {
    if start < end {
        let selected = &content[start..end];
        if selected.len() >= prefix.len() + suffix.len()
            && selected.starts_with(prefix)
            && selected.ends_with(suffix)
        {
            let inner = &selected[prefix.len()..selected.len() - suffix.len()];
            return MarkdownEdit {
                replace_range: start..end,
                replacement: inner.to_string(),
                new_selection: start..start + inner.len(),
            };
        }
        if start >= prefix.len()
            && end + suffix.len() <= content.len()
            && content[start - prefix.len()..start] == *prefix
            && content[end..end + suffix.len()] == *suffix
        {
            let new_start = start - prefix.len();
            return MarkdownEdit {
                replace_range: new_start..end + suffix.len(),
                replacement: selected.to_string(),
                new_selection: new_start..new_start + selected.len(),
            };
        }
        let replacement = format!("{prefix}{selected}{suffix}");
        let sel_start = start + prefix.len();
        return MarkdownEdit {
            replace_range: start..end,
            replacement,
            new_selection: sel_start..sel_start + selected.len(),
        };
    }

    let replacement = format!("{prefix}{placeholder}{suffix}");
    let sel_start = start + prefix.len();
    MarkdownEdit {
        replace_range: start..start,
        replacement,
        new_selection: sel_start..sel_start + placeholder.len(),
    }
}

fn line_span_for_selection(content: &str, start: usize, end: usize) -> (usize, usize) {
    let line_start = content[..start].rfind('\n').map_or(0, |i| i + 1);
    let effective_end = if end > start && content[..end].ends_with('\n') {
        end - 1
    } else {
        end
    };
    let line_end = content[effective_end..]
        .find('\n')
        .map_or(content.len(), |i| effective_end + i);
    (line_start, line_end)
}

fn strip_numbered_prefix(line: &str) -> Option<&str> {
    let digits_len = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len > 0 && line[digits_len..].starts_with(". ") {
        Some(&line[digits_len + 2..])
    } else {
        None
    }
}

fn strip_checklist_prefix(line: &str) -> Option<&str> {
    ["- [ ] ", "- [x] ", "- [X] "]
        .into_iter()
        .find_map(|p| line.strip_prefix(p))
}

fn transform_lines(
    content: &str,
    start: usize,
    end: usize,
    action: MarkdownFormatAction,
) -> MarkdownEdit {
    let (line_start, line_end) = line_span_for_selection(content, start, end);
    let block = &content[line_start..line_end];
    let lines: Vec<&str> = block.split('\n').collect();
    let single_line = lines.len() == 1;

    let new_lines: Vec<String> = match action {
        MarkdownFormatAction::Heading => lines
            .iter()
            .map(|line| {
                let hashes = line.bytes().take_while(|&b| b == b'#').count();
                if hashes == 6 && line[6..].starts_with(' ') {
                    line[7..].to_string()
                } else if (1..=5).contains(&hashes) && line[hashes..].starts_with(' ') {
                    format!("#{line}")
                } else {
                    format!("# {line}")
                }
            })
            .collect(),
        MarkdownFormatAction::BulletedList => {
            let all_prefixed = if single_line {
                lines[0].starts_with("- ")
            } else {
                lines.iter().filter(|l| !l.is_empty()).all(|l| l.starts_with("- "))
            };
            lines
                .iter()
                .map(|line| {
                    if all_prefixed {
                        line.strip_prefix("- ").unwrap_or(line).to_string()
                    } else if !single_line && line.is_empty() {
                        String::new()
                    } else {
                        format!("- {line}")
                    }
                })
                .collect()
        }
        MarkdownFormatAction::NumberedList => {
            let all_prefixed = if single_line {
                strip_numbered_prefix(lines[0]).is_some()
            } else {
                lines
                    .iter()
                    .filter(|l| !l.is_empty())
                    .all(|l| strip_numbered_prefix(l).is_some())
            };
            let mut num = 1usize;
            lines
                .iter()
                .map(|line| {
                    if all_prefixed {
                        strip_numbered_prefix(line).unwrap_or(line).to_string()
                    } else if !single_line && line.is_empty() {
                        String::new()
                    } else {
                        let out = format!("{num}. {line}");
                        num += 1;
                        out
                    }
                })
                .collect()
        }
        MarkdownFormatAction::Checklist => {
            let all_prefixed = if single_line {
                strip_checklist_prefix(lines[0]).is_some()
            } else {
                lines
                    .iter()
                    .filter(|l| !l.is_empty())
                    .all(|l| strip_checklist_prefix(l).is_some())
            };
            lines
                .iter()
                .map(|line| {
                    if all_prefixed {
                        strip_checklist_prefix(line).unwrap_or(line).to_string()
                    } else if !single_line && line.is_empty() {
                        String::new()
                    } else {
                        format!("- [ ] {line}")
                    }
                })
                .collect()
        }
        MarkdownFormatAction::Quote => {
            let all_prefixed = if single_line {
                lines[0].starts_with("> ")
            } else {
                lines.iter().filter(|l| !l.is_empty()).all(|l| l.starts_with("> "))
            };
            lines
                .iter()
                .map(|line| {
                    if all_prefixed {
                        line.strip_prefix("> ").unwrap_or(line).to_string()
                    } else if !single_line && line.is_empty() {
                        String::new()
                    } else {
                        format!("> {line}")
                    }
                })
                .collect()
        }
        _ => unreachable!(),
    };

    let replacement = new_lines.join("\n");
    let new_selection = if start == end {
        let delta = replacement.len() as isize - block.len() as isize;
        let shifted = (start as isize + delta).max(line_start as isize) as usize;
        let clamped = shifted.min(line_start + replacement.len());
        clamped..clamped
    } else {
        line_start..line_start + replacement.len()
    };

    MarkdownEdit {
        replace_range: line_start..line_end,
        replacement,
        new_selection,
    }
}

/// Calcula el reemplazo y la nueva selección al aplicar `action` sobre `content` y `selection`.
pub fn compute_markdown_edit(
    content: &str,
    selection: Range<usize>,
    action: MarkdownFormatAction,
) -> MarkdownEdit {
    let start = clamp_char_boundary(content, selection.start.min(selection.end));
    let end = clamp_char_boundary(content, selection.start.max(selection.end));

    match action {
        MarkdownFormatAction::Bold => wrap_or_toggle_inline(content, start, end, "**", "**", "bold"),
        MarkdownFormatAction::Italic => wrap_or_toggle_inline(content, start, end, "*", "*", "italic"),
        MarkdownFormatAction::Strikethrough => {
            wrap_or_toggle_inline(content, start, end, "~~", "~~", "strikethrough")
        }
        MarkdownFormatAction::Heading
        | MarkdownFormatAction::BulletedList
        | MarkdownFormatAction::NumberedList
        | MarkdownFormatAction::Checklist
        | MarkdownFormatAction::Quote => transform_lines(content, start, end, action),
        MarkdownFormatAction::Code => {
            if start < end {
                let selected = &content[start..end];
                if selected.contains('\n') {
                    let replacement = format!("```\n{selected}\n```");
                    let sel_start = start + 4;
                    MarkdownEdit {
                        replace_range: start..end,
                        replacement,
                        new_selection: sel_start..sel_start + selected.len(),
                    }
                } else {
                    wrap_or_toggle_inline(content, start, end, "`", "`", "code")
                }
            } else {
                let (line_start, line_end) = line_span_for_selection(content, start, end);
                if content[line_start..line_end].trim().is_empty() {
                    let cursor = start + 4;
                    MarkdownEdit {
                        replace_range: start..start,
                        replacement: "```\n\n```".to_string(),
                        new_selection: cursor..cursor,
                    }
                } else {
                    wrap_or_toggle_inline(content, start, end, "`", "`", "code")
                }
            }
        }
        MarkdownFormatAction::Table => {
            const TABLE_TEMPLATE: &str =
                "| Column 1 | Column 2 |\n| --- | --- |\n| Cell 1 | Cell 2 |";
            if start < end {
                let col_start = start + 2;
                MarkdownEdit {
                    replace_range: start..end,
                    replacement: TABLE_TEMPLATE.to_string(),
                    new_selection: col_start..col_start + "Column 1".len(),
                }
            } else {
                let (line_start, _) = line_span_for_selection(content, start, end);
                let needs_newline = start > line_start;
                let replacement = if needs_newline {
                    format!("\n{TABLE_TEMPLATE}")
                } else {
                    TABLE_TEMPLATE.to_string()
                };
                let col_start = start + usize::from(needs_newline) + 2;
                MarkdownEdit {
                    replace_range: start..start,
                    replacement,
                    new_selection: col_start..col_start + "Column 1".len(),
                }
            }
        }
        MarkdownFormatAction::Link => {
            if start < end {
                let selected = &content[start..end];
                let replacement = format!("[{selected}](url)");
                let url_start = start + 1 + selected.len() + 2;
                MarkdownEdit {
                    replace_range: start..end,
                    replacement,
                    new_selection: url_start..url_start + "url".len(),
                }
            } else {
                let text_start = start + 1;
                MarkdownEdit {
                    replace_range: start..start,
                    replacement: "[text](url)".to_string(),
                    new_selection: text_start..text_start + "text".len(),
                }
            }
        }
        MarkdownFormatAction::Image => {
            if start < end {
                let selected = &content[start..end];
                let replacement = format!("![{selected}](image.png)");
                let url_start = start + 2 + selected.len() + 2;
                MarkdownEdit {
                    replace_range: start..end,
                    replacement,
                    new_selection: url_start..url_start + "image.png".len(),
                }
            } else {
                let alt_start = start + 2;
                MarkdownEdit {
                    replace_range: start..start,
                    replacement: "![alt](image.png)".to_string(),
                    new_selection: alt_start..alt_start + "alt".len(),
                }
            }
        }
    }
}

/// Bloque top-level de Markdown con su rango de líneas (`0-based`, inclusivo) en el código fuente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownPreviewBlock {
    pub start_line: usize,
    pub end_line: usize,
    pub markdown: String,
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    if trimmed.len() < 3 {
        return false;
    }
    let first = trimmed.as_bytes()[0];
    if !matches!(first, b'-' | b'*' | b'_') {
        return false;
    }
    let mut count = 0usize;
    for b in trimmed.bytes() {
        if b == first {
            count += 1;
        } else if b != b' ' && b != b'\t' {
            return false;
        }
    }
    count >= 3
}

fn is_atx_heading(trimmed: &str) -> bool {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes)
        && trimmed
            .as_bytes()
            .get(hashes)
            .is_none_or(|&b| b == b' ' || b == b'\t')
}

fn is_fence_start(trimmed: &str) -> Option<(u8, usize)> {
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}

fn is_fence_end(trimmed: &str, fence_char: u8, min_len: usize) -> bool {
    let count = trimmed.bytes().take_while(|&b| b == fence_char).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn is_table_separator(trimmed: &str) -> bool {
    let inner = trimmed.trim_matches('|').trim();
    if inner.is_empty() || !trimmed.contains('|') {
        return false;
    }
    inner.split('|').all(|cell| {
        let c = cell.trim();
        !c.is_empty()
            && c.bytes().any(|b| b == b'-')
            && c.bytes().all(|b| b == b'-' || b == b':')
    })
}

fn is_list_item_start(trimmed: &str) -> bool {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits > 0
        && trimmed
            .as_bytes()
            .get(digits)
            .is_some_and(|&b| b == b'.' || b == b')')
        && trimmed
            .as_bytes()
            .get(digits + 1)
            .is_some_and(|&b| b == b' ' || b == b'\t')
}

/// Divide un documento Markdown en bloques top-level conservando el rango de líneas fuente.
pub fn split_markdown_blocks(content: &str) -> Vec<MarkdownPreviewBlock> {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut blocks: Vec<MarkdownPreviewBlock> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        if let Some((fence_char, fence_len)) = is_fence_start(trimmed) {
            let start = i;
            i += 1;
            while i < lines.len() {
                let end_trimmed = lines[i].trim();
                i += 1;
                if is_fence_end(end_trimmed, fence_char, fence_len) {
                    break;
                }
            }
            let end = i - 1;
            blocks.push(MarkdownPreviewBlock {
                start_line: start,
                end_line: end,
                markdown: lines[start..=end].join("\n"),
            });
            continue;
        }

        if is_atx_heading(trimmed) {
            blocks.push(MarkdownPreviewBlock {
                start_line: i,
                end_line: i,
                markdown: lines[i].to_string(),
            });
            i += 1;
            continue;
        }

        let starts_table = trimmed.starts_with('|')
            || (i + 1 < lines.len() && is_table_separator(lines[i + 1].trim()));
        if starts_table {
            let start = i;
            i += 1;
            while i < lines.len() {
                let t = lines[i].trim();
                if t.is_empty() || !t.contains('|') {
                    break;
                }
                i += 1;
            }
            let end = i - 1;
            blocks.push(MarkdownPreviewBlock {
                start_line: start,
                end_line: end,
                markdown: lines[start..=end].join("\n"),
            });
            continue;
        }

        if is_horizontal_rule(trimmed) {
            blocks.push(MarkdownPreviewBlock {
                start_line: i,
                end_line: i,
                markdown: lines[i].to_string(),
            });
            i += 1;
            continue;
        }

        if trimmed.starts_with('>') {
            let start = i;
            i += 1;
            while i < lines.len() && lines[i].trim().starts_with('>') {
                i += 1;
            }
            let end = i - 1;
            blocks.push(MarkdownPreviewBlock {
                start_line: start,
                end_line: end,
                markdown: lines[start..=end].join("\n"),
            });
            continue;
        }

        if is_list_item_start(trimmed) {
            let start = i;
            i += 1;
            while i < lines.len() {
                let line = lines[i];
                let t = line.trim();
                if t.is_empty() {
                    break;
                }
                let indented = line.starts_with("  ") || line.starts_with('\t');
                if !is_list_item_start(t) && !indented {
                    break;
                }
                i += 1;
            }
            let end = i - 1;
            blocks.push(MarkdownPreviewBlock {
                start_line: start,
                end_line: end,
                markdown: lines[start..=end].join("\n"),
            });
            continue;
        }

        let start = i;
        i += 1;
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || is_fence_start(t).is_some()
                || is_atx_heading(t)
                || t.starts_with('|')
                || (i + 1 < lines.len() && is_table_separator(lines[i + 1].trim()))
                || is_horizontal_rule(t)
                || t.starts_with('>')
                || is_list_item_start(t)
            {
                break;
            }
            i += 1;
        }
        let end = i - 1;
        blocks.push(MarkdownPreviewBlock {
            start_line: start,
            end_line: end,
            markdown: lines[start..=end].join("\n"),
        });
    }

    if blocks.is_empty() {
        blocks.push(MarkdownPreviewBlock {
            start_line: 0,
            end_line: 0,
            markdown: String::new(),
        });
    }
    blocks
}

/// Devuelve `(block_idx, intra_ratio)` para posicionar la vista previa en la línea `line_zero_based`.
pub fn target_block_and_intra_ratio(
    blocks: &[MarkdownPreviewBlock],
    line_zero_based: usize,
) -> (usize, f32) {
    if blocks.is_empty() {
        return (0, 0.0);
    }
    let block_idx = blocks
        .iter()
        .rposition(|b| b.start_line <= line_zero_based)
        .unwrap_or(0);
    let block = &blocks[block_idx];
    let intra_ratio = if line_zero_based <= block.start_line || block.end_line <= block.start_line {
        0.0
    } else if line_zero_based >= block.end_line {
        1.0
    } else {
        ((line_zero_based - block.start_line) as f32
            / (block.end_line - block.start_line) as f32)
            .clamp(0.0, 1.0)
    };
    (block_idx, intra_ratio)
}

/// Buffer para el editor/lector Markdown estilo StackEdit con vista previa en vivo y scroll sync.
pub struct MarkdownBuffer {
    pub path: PathBuf,
    pub display_path: String,
    pub editor_state: Entity<EditorState>,
    pub saved_content: String,
    pub preview_scroll: ScrollHandle,
    pub is_untitled: bool,
    pub last_synced_line: Option<usize>,
    pub _cursor_sync_subscription: Option<Subscription>,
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
            last_synced_line: None,
            _cursor_sync_subscription: None,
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
            last_synced_line: None,
            _cursor_sync_subscription: None,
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

    pub fn apply_format_action(
        &self,
        action: MarkdownFormatAction,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.editor_state.update(cx, |st, cx| {
            let content = st.value().to_string();
            let selection = st.selected_range();
            let edit = compute_markdown_edit(&content, selection, action);
            st.set_selected_range(edit.replace_range, cx);
            st.replace(edit.replacement, window, cx);
            st.set_selected_range(edit.new_selection, cx);
        });
        let fh = self.editor_state.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
    }

    /// Sincroniza el scroll del panel de vista previa con el bloque correspondiente a la línea del cursor.
    /// Devuelve `true` si la línea cambió y se actualizó el desplazamiento.
    pub fn sync_preview_to_cursor_line(&mut self, cx: &App) -> bool {
        let st = self.editor_state.read(cx);
        let line = st.cursor_position().line as usize;
        if self.last_synced_line == Some(line) {
            return false;
        }
        let content = st.value();
        let blocks = split_markdown_blocks(&content);
        let (block_idx, intra_ratio) = target_block_and_intra_ratio(&blocks, line);

        if block_idx == 0 && intra_ratio == 0.0 {
            self.last_synced_line = Some(line);
            self.preview_scroll.set_offset(point(px(0.0), px(0.0)));
            return true;
        }

        if let Some(item_bounds) = self.preview_scroll.bounds_for_item(block_idx) {
            let viewport_top = self.preview_scroll.bounds().top();
            let max_y = self.preview_scroll.max_offset().y;
            let raw_y =
                (viewport_top - item_bounds.top()) + px(16.0) - item_bounds.size.height * intra_ratio;
            let clamped_y = raw_y.min(px(0.0)).max(-max_y);
            self.last_synced_line = Some(line);
            self.preview_scroll.set_offset(point(px(0.0), clamped_y));
            true
        } else {
            self.preview_scroll.scroll_to_top_of_item(block_idx);
            if line == 0 {
                self.last_synced_line = Some(line);
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_edit(content: &str, selection: Range<usize>, action: MarkdownFormatAction) -> (String, Range<usize>) {
        let edit = compute_markdown_edit(content, selection, action);
        let mut out = content.to_string();
        out.replace_range(edit.replace_range, &edit.replacement);
        (out, edit.new_selection)
    }

    #[::core::prelude::v1::test]
    fn inline_wrap_and_toggle_on_selection_and_cursor() {
        let (out, sel) = apply_edit("hello world", 6..11, MarkdownFormatAction::Bold);
        assert_eq!(out, "hello **world**");
        assert_eq!(sel, 8..13);

        // Toggle off when inner text is selected
        let (out2, sel2) = apply_edit(&out, sel, MarkdownFormatAction::Bold);
        assert_eq!(out2, "hello world");
        assert_eq!(sel2, 6..11);

        // Toggle off when markers are included in selection
        let (out3, sel3) = apply_edit("hello ~~world~~", 6..15, MarkdownFormatAction::Strikethrough);
        assert_eq!(out3, "hello world");
        assert_eq!(sel3, 6..11);

        // Empty selection inserts placeholder at cursor and selects placeholder
        let (out4, sel4) = apply_edit("hello  end", 6..6, MarkdownFormatAction::Italic);
        assert_eq!(out4, "hello *italic* end");
        assert_eq!(sel4, 7..13);
    }

    #[::core::prelude::v1::test]
    fn line_actions_act_on_current_line_and_multiline_selection() {
        // Heading cycles # -> ## -> ... -> ###### -> plain
        let (out, sel) = apply_edit("first\nsecond\nthird", 8..8, MarkdownFormatAction::Heading);
        assert_eq!(out, "first\n# second\nthird");
        assert_eq!(sel, 10..10);

        let (out2, _) = apply_edit("first\n###### second\nthird", 10..10, MarkdownFormatAction::Heading);
        assert_eq!(out2, "first\nsecond\nthird");

        // Multi-line bulleted list add & toggle off
        let (out3, sel3) = apply_edit("a\nb\nc", 0..3, MarkdownFormatAction::BulletedList);
        assert_eq!(out3, "- a\n- b\nc");
        assert_eq!(sel3, 0..7);

        let (out4, _) = apply_edit(&out3, sel3, MarkdownFormatAction::BulletedList);
        assert_eq!(out4, "a\nb\nc");

        // Numbered list & checklist
        let (out5, _) = apply_edit("one\ntwo", 0..7, MarkdownFormatAction::NumberedList);
        assert_eq!(out5, "1. one\n2. two");

        let (out6, _) = apply_edit("task", 2..2, MarkdownFormatAction::Checklist);
        assert_eq!(out6, "- [ ] task");

        let (out7, _) = apply_edit("quote me", 3..3, MarkdownFormatAction::Quote);
        assert_eq!(out7, "> quote me");
    }

    #[::core::prelude::v1::test]
    fn code_link_image_and_table_act_at_cursor_or_selection() {
        // Inline code on single-line selection, fenced code on empty line or multiline selection
        let (c1, _) = apply_edit("run foo()", 4..9, MarkdownFormatAction::Code);
        assert_eq!(c1, "run `foo()`");

        let (c2, c2_sel) = apply_edit("above\n\nbelow", 6..6, MarkdownFormatAction::Code);
        assert_eq!(c2, "above\n```\n\n```\nbelow");
        assert_eq!(c2_sel, 10..10);

        let (l1, l1_sel) = apply_edit("click here", 6..10, MarkdownFormatAction::Link);
        assert_eq!(l1, "click [here](url)");
        assert_eq!(&l1[l1_sel], "url");

        let (i1, i1_sel) = apply_edit("pic", 0..3, MarkdownFormatAction::Image);
        assert_eq!(i1, "![pic](image.png)");
        assert_eq!(&i1[i1_sel], "image.png");

        let (t1, t1_sel) = apply_edit("intro\n", 6..6, MarkdownFormatAction::Table);
        assert!(t1.starts_with("intro\n| Column 1 | Column 2 |"));
        assert_eq!(&t1[t1_sel], "Column 1");
    }

    #[::core::prelude::v1::test]
    fn split_markdown_blocks_and_target_block_handle_tall_tables_and_sections() {
        let doc = [
            "# Title",
            "",
            "Intro paragraph",
            "continues here.",
            "",
            "- Item 1",
            "- Item 2",
            "",
            "| Col A | Col B |",
            "| --- | --- |",
            "| r1 | d1 |",
            "| r2 | d2 |",
            "| r3 | d3 |",
            "",
            "## Development & Testing Guidelines",
            "",
            "```rust",
            "fn main() {}",
            "```",
        ]
        .join("\n");

        let blocks = split_markdown_blocks(&doc);
        assert_eq!(blocks.len(), 6);
        assert_eq!(blocks[0].start_line, 0);
        assert_eq!(blocks[1].start_line, 2);
        assert_eq!(blocks[1].end_line, 3);
        assert_eq!(blocks[2].start_line, 5);
        assert_eq!(blocks[2].end_line, 6);
        assert_eq!(blocks[3].start_line, 8);
        assert_eq!(blocks[3].end_line, 12);
        assert_eq!(blocks[4].start_line, 14);
        assert_eq!(blocks[4].markdown, "## Development & Testing Guidelines");
        assert_eq!(blocks[5].start_line, 16);
        assert_eq!(blocks[5].end_line, 18);

        assert_eq!(target_block_and_intra_ratio(&blocks, 0), (0, 0.0));
        assert_eq!(target_block_and_intra_ratio(&blocks, 10), (3, 0.5));
        assert_eq!(target_block_and_intra_ratio(&blocks, 14), (4, 0.0));
        assert_eq!(target_block_and_intra_ratio(&blocks, 17), (5, 0.5));
    }
}
