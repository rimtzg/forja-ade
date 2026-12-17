use forja_core::{Locale, TextKey, t};

/// Modo de visualización del comparador de diferencias.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffViewMode {
    #[default]
    Off,
    Inline,
    Split,
}

#[allow(dead_code)]
impl DiffViewMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Inline,
            Self::Inline => Self::Split,
            Self::Split => Self::Off,
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Off => t(locale, TextKey::DiffOff),
            Self::Inline => t(locale, TextKey::DiffInline),
            Self::Split => t(locale, TextKey::DiffSplit),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDiffRow {
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
}

/// Calcula un diff línea por línea usando programación dinámica LCS.
pub fn compute_line_diff(old_text: &str, new_text: &str) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let n = old_lines.len();
    let m = new_lines.len();

    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old_lines[i] == new_lines[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            out.push(DiffLine {
                kind: DiffLineKind::Context,
                old_line: Some(i + 1),
                new_line: Some(j + 1),
                text: old_lines[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine {
                kind: DiffLineKind::Removed,
                old_line: Some(i + 1),
                new_line: None,
                text: old_lines[i].to_string(),
            });
            i += 1;
        } else {
            out.push(DiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some(j + 1),
                text: new_lines[j].to_string(),
            });
            j += 1;
        }
    }

    while i < n {
        out.push(DiffLine {
            kind: DiffLineKind::Removed,
            old_line: Some(i + 1),
            new_line: None,
            text: old_lines[i].to_string(),
        });
        i += 1;
    }
    while j < m {
        out.push(DiffLine {
            kind: DiffLineKind::Added,
            old_line: None,
            new_line: Some(j + 1),
            text: new_lines[j].to_string(),
        });
        j += 1;
    }

    out
}

/// Empareja líneas de diff para renderizado paralelo *side-by-side*.
pub fn to_split_rows(lines: &[DiffLine]) -> Vec<SplitDiffRow> {
    let mut rows = Vec::new();
    let mut idx = 0;

    while idx < lines.len() {
        match lines[idx].kind {
            DiffLineKind::Context => {
                rows.push(SplitDiffRow {
                    left: Some(lines[idx].clone()),
                    right: Some(lines[idx].clone()),
                });
                idx += 1;
            }
            DiffLineKind::Removed => {
                let mut removed = Vec::new();
                while idx < lines.len() && lines[idx].kind == DiffLineKind::Removed {
                    removed.push(lines[idx].clone());
                    idx += 1;
                }
                let mut added = Vec::new();
                while idx < lines.len() && lines[idx].kind == DiffLineKind::Added {
                    added.push(lines[idx].clone());
                    idx += 1;
                }
                let max_len = removed.len().max(added.len());
                for k in 0..max_len {
                    rows.push(SplitDiffRow {
                        left: removed.get(k).cloned(),
                        right: added.get(k).cloned(),
                    });
                }
            }
            DiffLineKind::Added => {
                rows.push(SplitDiffRow {
                    left: None,
                    right: Some(lines[idx].clone()),
                });
                idx += 1;
            }
        }
    }

    rows
}

/// Devuelve `(líneas_añadidas, líneas_eliminadas)`.
#[allow(dead_code)]
pub fn diff_stats(lines: &[DiffLine]) -> (usize, usize) {
    let added = lines
        .iter()
        .filter(|l| l.kind == DiffLineKind::Added)
        .count();
    let removed = lines
        .iter()
        .filter(|l| l.kind == DiffLineKind::Removed)
        .count();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn computes_inline_and_split_diff() {
        let old = "a\nb\nc";
        let new = "a\nb_mod\nc\nd";
        let diff = compute_line_diff(old, new);
        assert_eq!(diff_stats(&diff), (2, 1));

        let split = to_split_rows(&diff);
        assert_eq!(split.len(), 4);
        assert_eq!(split[1].left.as_ref().unwrap().text, "b");
        assert_eq!(split[1].right.as_ref().unwrap().text, "b_mod");
        assert!(split[3].left.is_none());
        assert_eq!(split[3].right.as_ref().unwrap().text, "d");
    }

    #[::core::prelude::v1::test]
    fn identical_texts_produce_zero_changes() {
        let diff = compute_line_diff("hello\nworld", "hello\nworld");
        assert_eq!(diff_stats(&diff), (0, 0));
        assert!(diff.iter().all(|l| l.kind == DiffLineKind::Context));
    }
}
