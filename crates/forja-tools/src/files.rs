use std::cmp::Ordering;
use std::collections::HashSet;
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

/// Nodo aplanado de la vista en árbol de archivos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTreeRow {
    pub entry: FileEntry,
    pub depth: usize,
    pub is_expanded: bool,
    pub parent_dir: PathBuf,
}

/// Construye la cadena de columnas desde `root` hasta `active_path`.
pub fn build_miller_columns(root: &Path, active_path: &Path) -> Vec<MillerColumn> {
    build_miller_columns_with_options(root, active_path, false)
}

/// Construye la cadena de columnas desde `root` hasta `active_path` controlando si se muestran archivos ocultos.
pub fn build_miller_columns_with_options(
    root: &Path,
    active_path: &Path,
    show_hidden: bool,
) -> Vec<MillerColumn> {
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
        let entries = read_dir_sorted(&current_dir, show_hidden);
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
                    entries: read_dir_sorted(&current_dir, show_hidden),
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
            entries: read_dir_sorted(&canonical_root, show_hidden),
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

fn read_dir_sorted(dir: &Path, show_hidden: bool) -> Vec<FileEntry> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut entries: Vec<FileEntry> = read_dir
        .filter_map(|res| res.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".DS_Store" || name == "target" {
                return None;
            }
            if !show_hidden && name.starts_with('.') {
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

/// Recorre `root` recopilando rutas relativas de archivos (excluyendo `.git`, `target`, `node_modules`, etc.).
pub fn collect_workspace_files(root: &Path, max_files: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if out.len() >= max_files {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(
                name.as_str(),
                ".git" | "target" | "node_modules" | ".next" | "dist" | "build" | ".idea" | ".vscode"
            ) {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                if !rel.is_empty() {
                    out.push(rel);
                }
            }
        }
        if out.len() >= max_files {
            break;
        }
    }
    out.sort();
    out
}

fn fuzzy_score(candidate: &str, query_lower: &str) -> Option<u8> {
    if query_lower.is_empty() {
        return Some(0);
    }
    let cand_lower = candidate.to_ascii_lowercase();
    let basename = cand_lower.rsplit('/').next().unwrap_or(&cand_lower);
    if basename.starts_with(query_lower) {
        return Some(3);
    }
    if cand_lower.contains(query_lower) {
        return Some(2);
    }
    let mut q_chars = query_lower.chars().peekable();
    for ch in cand_lower.chars() {
        if q_chars.peek() == Some(&ch) {
            q_chars.next();
            if q_chars.peek().is_none() {
                return Some(1);
            }
        }
    }
    None
}

/// Filtra y ordena `items` por relevancia frente a `query` (prefijo de nombre > subcadena > subsecuencia).
pub fn filter_ranked_matches<'a>(items: &'a [String], query: &str, limit: usize) -> Vec<&'a str> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return items.iter().take(limit).map(String::as_str).collect();
    }
    let mut scored: Vec<(u8, usize, &'a str)> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| fuzzy_score(item, &q).map(|score| (score, idx, item.as_str())))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, _, s)| s).collect()
}

fn split_virtual_components(virtual_path: &Path) -> Option<(String, PathBuf)> {
    let mut comps = virtual_path.components().filter_map(|c| match c {
        std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
        _ => None,
    });
    let first = comps.next()?;
    let mut rest = PathBuf::new();
    for c in comps {
        rest.push(c);
    }
    if rest.as_os_str().is_empty() {
        rest.push(".");
    }
    Some((first, rest))
}

/// Construye columnas estilo Miller soportando múltiples carpetas raíz mediante un directorio raíz virtual.
pub fn build_multi_root_miller_columns(
    roots: &[(String, PathBuf)],
    active_virtual_path: &Path,
) -> Vec<MillerColumn> {
    build_multi_root_miller_columns_with_options(roots, active_virtual_path, false)
}

/// Construye columnas estilo Miller soportando múltiples carpetas raíz y visibilidad de archivos ocultos.
pub fn build_multi_root_miller_columns_with_options(
    roots: &[(String, PathBuf)],
    active_virtual_path: &Path,
    show_hidden: bool,
) -> Vec<MillerColumn> {
    if roots.is_empty() {
        return Vec::new();
    }
    if roots.len() == 1 {
        return build_miller_columns_with_options(&roots[0].1, active_virtual_path, show_hidden);
    }

    let entries: Vec<FileEntry> = roots
        .iter()
        .map(|(label, path)| {
            let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
            FileEntry {
                name: label.clone(),
                path: canon,
                is_dir: true,
                size: None,
            }
        })
        .collect();

    let mut cols = vec![MillerColumn {
        dir_path: PathBuf::from("."),
        entries,
        selected_path: None,
    }];

    if let Some((first, sub_rel)) = split_virtual_components(active_virtual_path)
        && let Some((_, root_path)) = roots.iter().find(|(label, _)| *label == first)
    {
        let canon_root = std::fs::canonicalize(root_path).unwrap_or_else(|_| root_path.clone());
        cols[0].selected_path = Some(canon_root.clone());
        let sub_cols = build_miller_columns_with_options(&canon_root, &sub_rel, show_hidden);
        cols.extend(sub_cols);
    }

    cols
}

fn append_tree_children(
    dir: &Path,
    depth: usize,
    expanded_dirs: &HashSet<PathBuf>,
    show_hidden: bool,
    out: &mut Vec<FileTreeRow>,
) {
    let entries = read_dir_sorted(dir, show_hidden);
    for entry in entries {
        let is_dir = entry.is_dir;
        let entry_path = entry.path.clone();
        let is_expanded = is_dir && expanded_dirs.contains(&entry_path);
        out.push(FileTreeRow {
            entry,
            depth,
            is_expanded,
            parent_dir: dir.to_path_buf(),
        });
        if is_expanded {
            append_tree_children(&entry_path, depth + 1, expanded_dirs, show_hidden, out);
        }
    }
}

/// Construye la lista aplanada de filas para la vista en árbol soportando múltiples carpetas raíz.
pub fn build_multi_root_file_tree(
    roots: &[(String, PathBuf)],
    expanded_dirs: &HashSet<PathBuf>,
    show_hidden: bool,
) -> Vec<FileTreeRow> {
    if roots.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if roots.len() == 1 {
        let canon_root =
            std::fs::canonicalize(&roots[0].1).unwrap_or_else(|_| roots[0].1.clone());
        append_tree_children(&canon_root, 0, expanded_dirs, show_hidden, &mut out);
        return out;
    }

    for (label, path) in roots {
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let is_expanded = expanded_dirs.contains(&canon);
        out.push(FileTreeRow {
            entry: FileEntry {
                name: label.clone(),
                path: canon.clone(),
                is_dir: true,
                size: None,
            },
            depth: 0,
            is_expanded,
            parent_dir: PathBuf::from("."),
        });
        if is_expanded {
            append_tree_children(&canon, 1, expanded_dirs, show_hidden, &mut out);
        }
    }
    out
}

fn validate_entry_name(name: &str) -> anyhow::Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        anyhow::bail!("El nombre no puede estar vacío");
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains('/') || trimmed.contains('\\') {
        anyhow::bail!("Nombre inválido: {trimmed}");
    }
    Ok(trimmed)
}

/// Crea una subcarpeta dentro de `parent_dir` sin sobrescribir entradas existentes.
pub fn create_directory_in(parent_dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let trimmed = validate_entry_name(name)?;
    let target = parent_dir.join(trimmed);
    if target.exists() {
        anyhow::bail!("Ya existe '{trimmed}' en este directorio");
    }
    std::fs::create_dir(&target)?;
    Ok(target)
}

/// Crea un archivo vacío dentro de `parent_dir` sin sobrescribir entradas existentes.
pub fn create_file_in(parent_dir: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let trimmed = validate_entry_name(name)?;
    let target = parent_dir.join(trimmed);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?;
    Ok(target)
}

/// Elimina un archivo existente en disco (rechaza directorios).
pub fn delete_file(path: &Path) -> anyhow::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        anyhow::bail!("La ruta es un directorio, no un archivo");
    }
    std::fs::remove_file(path)?;
    Ok(())
}

/// Resuelve una ruta virtual (con prefijo de carpeta raíz cuando hay >1 carpeta) a una ruta real del sistema.
pub fn resolve_multi_root_path(
    roots: &[(String, PathBuf)],
    virtual_path: &Path,
) -> Option<PathBuf> {
    if roots.is_empty() {
        return None;
    }
    if roots.len() == 1 {
        return Some(roots[0].1.join(virtual_path));
    }
    let (first, sub_rel) = split_virtual_components(virtual_path)?;
    let (_, root_path) = roots.iter().find(|(label, _)| *label == first)?;
    if sub_rel == Path::new(".") {
        Some(root_path.clone())
    } else {
        Some(root_path.join(sub_rel))
    }
}

/// Convierte una ruta real del sistema a ruta virtual relativa para el navegador Miller Columns.
pub fn to_virtual_miller_path(roots: &[(String, PathBuf)], abs_path: &Path) -> String {
    if roots.len() <= 1 {
        let root = roots.first().map(|(_, p)| p.as_path()).unwrap_or(Path::new("."));
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let rel = abs_path
            .strip_prefix(&canon_root)
            .or_else(|_| abs_path.strip_prefix(root))
            .unwrap_or(abs_path)
            .to_string_lossy()
            .replace('\\', "/");
        return if rel.is_empty() { ".".into() } else { rel };
    }

    for (label, root_path) in roots {
        let canon_root = std::fs::canonicalize(root_path).unwrap_or_else(|_| root_path.clone());
        if abs_path == canon_root || abs_path == root_path {
            return label.clone();
        }
        if let Ok(rel) = abs_path
            .strip_prefix(&canon_root)
            .or_else(|_| abs_path.strip_prefix(root_path))
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if rel_str.is_empty() {
                return label.clone();
            }
            return format!("{label}/{rel_str}");
        }
    }
    abs_path.to_string_lossy().into_owned()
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

    #[test]
    fn collect_workspace_files_and_ranked_matching_work() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        std::fs::write(root.join("src/grid.rs"), "").unwrap();
        std::fs::write(root.join("src/main.rs"), "").unwrap();
        std::fs::write(root.join("target/ignored.rs"), "").unwrap();

        let files = collect_workspace_files(root, 100);
        assert_eq!(files, vec!["Cargo.toml", "src/grid.rs", "src/main.rs"]);

        let ranked = filter_ranked_matches(&files, "grid", 10);
        assert_eq!(ranked, vec!["src/grid.rs"]);

        let subseq = filter_ranked_matches(&files, "sgr", 10);
        assert_eq!(subseq, vec!["src/grid.rs"]);
    }

    #[test]
    fn builds_virtual_root_miller_columns_for_multi_folder_workspace() {
        let tmp = TempDir::new().unwrap();
        let backend = tmp.path().join("backend");
        let frontend = tmp.path().join("frontend");
        std::fs::create_dir_all(backend.join("src")).unwrap();
        std::fs::create_dir_all(&frontend).unwrap();
        std::fs::write(backend.join("src/lib.rs"), "// lib").unwrap();

        let roots = vec![
            ("backend".to_string(), backend.clone()),
            ("frontend".to_string(), frontend.clone()),
        ];

        let root_cols = build_multi_root_miller_columns(&roots, Path::new("."));
        assert_eq!(root_cols.len(), 1);
        assert_eq!(root_cols[0].entries.len(), 2);
        assert_eq!(root_cols[0].entries[0].name, "backend");
        assert_eq!(root_cols[0].entries[1].name, "frontend");
        assert!(root_cols[0].selected_path.is_none());

        let nested_cols = build_multi_root_miller_columns(&roots, Path::new("backend/src"));
        assert_eq!(nested_cols.len(), 3);
        assert!(nested_cols[0].selected_path.is_some());
        assert_eq!(nested_cols[2].entries[0].name, "lib.rs");

        let canonical_lib = std::fs::canonicalize(backend.join("src/lib.rs")).unwrap();
        let vpath = to_virtual_miller_path(&roots, &canonical_lib);
        assert_eq!(vpath, "backend/src/lib.rs");
        let resolved = resolve_multi_root_path(&roots, Path::new(&vpath)).unwrap();
        assert_eq!(std::fs::canonicalize(resolved).unwrap(), canonical_lib);
    }

    #[test]
    fn filters_hidden_entries_and_creates_dirs_and_files() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join(".env"), "SECRET=1").unwrap();
        std::fs::write(tmp.path().join("main.rs"), "fn main() {}").unwrap();

        let hidden_off = build_miller_columns_with_options(tmp.path(), Path::new("."), false);
        assert_eq!(hidden_off[0].entries.len(), 1);
        assert_eq!(hidden_off[0].entries[0].name, "main.rs");

        let hidden_on = build_miller_columns_with_options(tmp.path(), Path::new("."), true);
        assert_eq!(hidden_on[0].entries.len(), 2);
        assert!(hidden_on[0].entries.iter().any(|e| e.name == ".env"));

        let created_dir = create_directory_in(tmp.path(), "utils").unwrap();
        assert!(created_dir.is_dir());

        let created_file = create_file_in(&created_dir, "mod.rs").unwrap();
        assert!(created_file.is_file());

        assert!(create_directory_in(tmp.path(), "").is_err());
        assert!(create_file_in(tmp.path(), "../escape.txt").is_err());
        assert!(create_file_in(&created_dir, "mod.rs").is_err());

        assert!(delete_file(&created_dir).is_err());
        assert!(delete_file(&tmp.path().join("missing.txt")).is_err());
        delete_file(&created_file).unwrap();
        assert!(!created_file.exists());
    }

    #[test]
    fn builds_file_tree_with_expanded_dirs_and_hidden_filter() {
        let tmp = TempDir::new().unwrap();
        let backend = tmp.path().join("backend");
        let frontend = tmp.path().join("frontend");
        std::fs::create_dir_all(backend.join("src")).unwrap();
        std::fs::create_dir_all(&frontend).unwrap();
        std::fs::write(backend.join(".env"), "SECRET=1").unwrap();
        std::fs::write(backend.join("src/lib.rs"), "// lib").unwrap();
        std::fs::write(frontend.join("app.ts"), "// app").unwrap();

        let single_root = vec![("backend".to_string(), backend.clone())];
        let mut expanded = HashSet::new();
        let collapsed_rows = build_multi_root_file_tree(&single_root, &expanded, false);
        assert_eq!(collapsed_rows.len(), 1);
        assert_eq!(collapsed_rows[0].entry.name, "src");
        assert_eq!(collapsed_rows[0].depth, 0);
        assert!(!collapsed_rows[0].is_expanded);

        let canon_src = std::fs::canonicalize(backend.join("src")).unwrap();
        expanded.insert(canon_src);
        let expanded_rows = build_multi_root_file_tree(&single_root, &expanded, true);
        assert_eq!(expanded_rows.len(), 3);
        assert_eq!(expanded_rows[0].entry.name, "src");
        assert!(expanded_rows[0].is_expanded);
        assert_eq!(expanded_rows[1].entry.name, "lib.rs");
        assert_eq!(expanded_rows[1].depth, 1);
        assert_eq!(expanded_rows[2].entry.name, ".env");
        assert_eq!(expanded_rows[2].depth, 0);

        let multi_roots = vec![
            ("backend".to_string(), backend.clone()),
            ("frontend".to_string(), frontend.clone()),
        ];
        let mut multi_expanded = HashSet::new();
        let canon_backend = std::fs::canonicalize(&backend).unwrap();
        multi_expanded.insert(canon_backend);
        let multi_rows = build_multi_root_file_tree(&multi_roots, &multi_expanded, false);
        assert_eq!(multi_rows.len(), 3);
        assert_eq!(multi_rows[0].entry.name, "backend");
        assert_eq!(multi_rows[0].depth, 0);
        assert!(multi_rows[0].is_expanded);
        assert_eq!(multi_rows[1].entry.name, "src");
        assert_eq!(multi_rows[1].depth, 1);
        assert_eq!(multi_rows[2].entry.name, "frontend");
        assert_eq!(multi_rows[2].depth, 0);
        assert!(!multi_rows[2].is_expanded);
    }
}
