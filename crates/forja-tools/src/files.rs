use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Entrada individual dentro de una columna estilo Miller Columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: Option<u64>,
}

/// Columna jerárquica de archivos/carpetas dentro del navegador Miller Columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MillerColumn {
    pub dir_path: PathBuf,
    pub entries: Vec<FileEntry>,
    pub selected_path: Option<PathBuf>,
}

/// Construye la cadena de columnas desde `root` hasta `active_path`.
pub fn build_miller_columns(root: &Path, active_path: &Path) -> Vec<MillerColumn> {
    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let resolved_active = if active_path.is_absolute() {
        active_path.to_path_buf()
    } else {
        canonical_root.join(active_path)
    };
    let canonical_active =
        std::fs::canonicalize(&resolved_active).unwrap_or_else(|_| canonical_root.clone());

    let relative = canonical_active
        .strip_prefix(&canonical_root)
        .unwrap_or_else(|_| Path::new(""));

    let mut columns = Vec::new();
    let mut current_dir = canonical_root.clone();
    let components: Vec<_> = relative.components().collect();

    for (idx, comp) in components.iter().enumerate() {
        let next_path = current_dir.join(comp.as_os_str());
        let entries = read_dir_sorted(&current_dir);
        columns.push(MillerColumn {
            dir_path: current_dir.clone(),
            entries,
            selected_path: Some(next_path.clone()),
        });

        let is_last = idx + 1 == components.len();
        if next_path.is_dir() {
            current_dir = next_path;
            if is_last {
                columns.push(MillerColumn {
                    dir_path: current_dir.clone(),
                    entries: read_dir_sorted(&current_dir),
                    selected_path: None,
                });
            }
        } else {
            break;
        }
    }

    if columns.is_empty() {
        columns.push(MillerColumn {
            dir_path: canonical_root.clone(),
            entries: read_dir_sorted(&canonical_root),
            selected_path: None,
        });
    }

    columns
}

/// Escapa una ruta de forma segura para inyectarla en una terminal shell.
pub fn quote_shell_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw.is_empty() {
        return "''".to_string();
    }
    if raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '~'))
    {
        return raw.into_owned();
    }
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn read_dir_sorted(dir: &Path) -> Vec<FileEntry> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut entries: Vec<FileEntry> = read_dir
        .filter_map(|res| res.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(name.as_str(), ".git" | "target" | ".DS_Store") {
                return None;
            }
            let path = entry.path();
            let meta = entry.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = (!is_dir).then(|| meta.map(|m| m.len())).flatten();
            Some(FileEntry {
                name,
                path,
                is_dir,
                size,
            })
        })
        .collect();

    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn builds_chained_miller_columns_dirs_first() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("src").join("nested")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(root.join("src").join("main.rs"), "fn main() {}").unwrap();

        let cols = build_miller_columns(root, Path::new("src/nested"));
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].entries[0].name, "src");
        assert!(cols[0].entries[0].is_dir);
        assert_eq!(cols[0].entries[1].name, "Cargo.toml");
        assert!(!cols[0].entries.iter().any(|e| e.name == ".git"));
        assert_eq!(cols[1].entries[0].name, "nested");
        assert!(cols[2].entries.is_empty());
    }

    #[test]
    fn quotes_shell_paths_safely() {
        assert_eq!(
            quote_shell_path(Path::new("src/main.rs")),
            "src/main.rs".to_string()
        );
        assert_eq!(
            quote_shell_path(Path::new("my folder/file's.txt")),
            "'my folder/file'\\''s.txt'".to_string()
        );
    }
}
