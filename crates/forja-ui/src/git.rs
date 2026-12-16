use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext, Entity, ScrollHandle, Window};
use std::path::PathBuf;

/// Estado interactivo del cliente Git visual de 4 columnas (Repos/Ramas, Commits, Archivos, Diff).
pub struct GitPanelState {
    pub selected_repo_path: Option<PathBuf>,
    pub selected_commit_id: Option<String>,
    pub selected_file: Option<(String, bool)>,
    pub creating_branch_repo: Option<PathBuf>,
    pub branch_input: Entity<InputState>,
    pub commit_input: Entity<InputState>,
    pub last_error: Option<String>,
    pub board_scroll: ScrollHandle,
    pub repos_scroll: ScrollHandle,
    pub commits_scroll: ScrollHandle,
    pub files_scroll: ScrollHandle,
    pub diff_scroll: ScrollHandle,
}

impl GitPanelState {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let branch_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Nueva rama..."));
        let commit_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Mensaje de commit..."));
        Self {
            selected_repo_path: None,
            selected_commit_id: None,
            selected_file: None,
            creating_branch_repo: None,
            branch_input,
            commit_input,
            last_error: None,
            board_scroll: ScrollHandle::new(),
            repos_scroll: ScrollHandle::new(),
            commits_scroll: ScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
            diff_scroll: ScrollHandle::new(),
        }
    }
}

/// Tipo de línea dentro de un diff unificado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnifiedDiffLineKind {
    Header,
    Hunk,
    Context,
    Added,
    Removed,
}

/// Línea parseada de un diff unificado con números de línea original y nuevo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedDiffLine {
    pub kind: UnifiedDiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub content: String,
}

fn is_diff_metadata(line: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "diff --git ",
        "index ",
        "--- ",
        "+++ ",
        "new file mode",
        "deleted file mode",
        "old mode",
        "new mode",
        "similarity index",
        "rename from",
        "rename to",
        "Binary files",
        "\\ No newline",
    ];
    PREFIXES.iter().any(|p| line.starts_with(p))
}

fn parse_hunk_header(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ ")?;
    let end = rest.find(" @@")?;
    let range_part = &rest[..end];
    let mut old_start = None;
    let mut new_start = None;
    for token in range_part.split_whitespace() {
        if let Some(old_tok) = token.strip_prefix('-') {
            let num_str = old_tok.split(',').next().unwrap_or("");
            old_start = num_str.parse::<usize>().ok();
        } else if let Some(new_tok) = token.strip_prefix('+') {
            let num_str = new_tok.split(',').next().unwrap_or("");
            new_start = num_str.parse::<usize>().ok();
        }
    }
    Some((old_start?, new_start?))
}

/// Parsea un diff unificado calculando los números de línea originales y nuevos por hunk.
pub fn parse_unified_diff(diff_text: &str) -> Vec<UnifiedDiffLine> {
    let mut result = Vec::new();
    let mut old_num: Option<usize> = None;
    let mut new_num: Option<usize> = None;

    for line in diff_text.lines() {
        if line.starts_with("@@ ") {
            if let Some((old_start, new_start)) = parse_hunk_header(line) {
                old_num = Some(old_start);
                new_num = Some(new_start);
            }
            result.push(UnifiedDiffLine {
                kind: UnifiedDiffLineKind::Hunk,
                old_line: None,
                new_line: None,
                content: line.to_string(),
            });
            continue;
        }

        if is_diff_metadata(line) {
            result.push(UnifiedDiffLine {
                kind: UnifiedDiffLineKind::Header,
                old_line: None,
                new_line: None,
                content: line.to_string(),
            });
            continue;
        }

        if old_num.is_some() || new_num.is_some() {
            if line.starts_with('+') {
                let current_new = new_num;
                if let Some(n) = new_num.as_mut() {
                    *n += 1;
                }
                result.push(UnifiedDiffLine {
                    kind: UnifiedDiffLineKind::Added,
                    old_line: None,
                    new_line: current_new,
                    content: line.to_string(),
                });
            } else if line.starts_with('-') {
                let current_old = old_num;
                if let Some(o) = old_num.as_mut() {
                    *o += 1;
                }
                result.push(UnifiedDiffLine {
                    kind: UnifiedDiffLineKind::Removed,
                    old_line: current_old,
                    new_line: None,
                    content: line.to_string(),
                });
            } else {
                let current_old = old_num;
                let current_new = new_num;
                if let Some(o) = old_num.as_mut() {
                    *o += 1;
                }
                if let Some(n) = new_num.as_mut() {
                    *n += 1;
                }
                result.push(UnifiedDiffLine {
                    kind: UnifiedDiffLineKind::Context,
                    old_line: current_old,
                    new_line: current_new,
                    content: line.to_string(),
                });
            }
        } else {
            result.push(UnifiedDiffLine {
                kind: UnifiedDiffLineKind::Header,
                old_line: None,
                new_line: None,
                content: line.to_string(),
            });
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_unified_diff_tracks_old_and_new_line_numbers_across_hunks() {
        let diff = "\
diff --git a/src/main.rs b/src/main.rs
index 1234567..89abcdef 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -72,6 +72,7 @@ EmployeeData:
 Password
 Phone
 HasPayrollAdvances
+HasCredits
-OldField
 CashierID
@@ -120,2 +121,2 @@
 alpha
+beta";
        let lines = parse_unified_diff(diff);

        assert_eq!(lines[0].kind, UnifiedDiffLineKind::Header);
        assert_eq!(lines[0].old_line, None);
        assert_eq!(lines[0].new_line, None);

        assert_eq!(lines[4].kind, UnifiedDiffLineKind::Hunk);
        assert_eq!(lines[4].old_line, None);
        assert_eq!(lines[4].new_line, None);

        // Contexto 72 / 72
        assert_eq!(lines[5].kind, UnifiedDiffLineKind::Context);
        assert_eq!((lines[5].old_line, lines[5].new_line), (Some(72), Some(72)));
        // Contexto 73 / 73
        assert_eq!((lines[6].old_line, lines[6].new_line), (Some(73), Some(73)));
        // Contexto 74 / 74
        assert_eq!((lines[7].old_line, lines[7].new_line), (Some(74), Some(74)));
        // Added _ / 75
        assert_eq!(lines[8].kind, UnifiedDiffLineKind::Added);
        assert_eq!((lines[8].old_line, lines[8].new_line), (None, Some(75)));
        // Removed 75 / _
        assert_eq!(lines[9].kind, UnifiedDiffLineKind::Removed);
        assert_eq!((lines[9].old_line, lines[9].new_line), (Some(75), None));
        // Contexto 76 / 76
        assert_eq!(lines[10].kind, UnifiedDiffLineKind::Context);
        assert_eq!((lines[10].old_line, lines[10].new_line), (Some(76), Some(76)));

        // Segundo hunk
        assert_eq!(lines[11].kind, UnifiedDiffLineKind::Hunk);
        assert_eq!((lines[12].old_line, lines[12].new_line), (Some(120), Some(121)));
        assert_eq!((lines[13].old_line, lines[13].new_line), (None, Some(122)));
    }

    #[test]
    fn parse_unified_diff_handles_new_file_hunk() {
        let diff = "\
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,3 @@
+line one
+line two
+line three";
        let lines = parse_unified_diff(diff);
        assert_eq!(lines[2].kind, UnifiedDiffLineKind::Hunk);
        assert_eq!((lines[3].old_line, lines[3].new_line), (None, Some(1)));
        assert_eq!((lines[4].old_line, lines[4].new_line), (None, Some(2)));
        assert_eq!((lines[5].old_line, lines[5].new_line), (None, Some(3)));
    }

    #[test]
    fn parse_unified_diff_plain_text_without_hunks_stays_header() {
        let lines = parse_unified_diff("Selecciona un archivo para ver su diff.");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].kind, UnifiedDiffLineKind::Header);
        assert_eq!(lines[0].old_line, None);
        assert_eq!(lines[0].new_line, None);
    }
}
