use anyhow::Context;
use git2::build::CheckoutBuilder;
use git2::{
    BranchType, DiffFormat, DiffOptions, IndexAddOption, Repository, Signature, Status, StatusOptions,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Cambio de archivo detectado en el árbol de trabajo o en el índice (*staging*).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitFileChange {
    pub path: String,
    pub status: String,
    pub staged: bool,
    pub unstaged: bool,
}

/// Entrada resumida del historial de commits.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitCommitEntry {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    pub timestamp: i64,
}

/// Rama local del repositorio.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitBranchEntry {
    pub name: String,
    pub is_head: bool,
}

/// Instantánea completa del estado Git para la UI de 3 paneles y el servidor MCP.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitRepoSnapshot {
    pub repo_root: String,
    pub current_branch: String,
    pub staged: Vec<GitFileChange>,
    pub unstaged: Vec<GitFileChange>,
    pub commits: Vec<GitCommitEntry>,
    pub branches: Vec<GitBranchEntry>,
}

fn format_status_badge(status: Status, staged_side: bool) -> String {
    if staged_side {
        if status.intersects(Status::INDEX_NEW) {
            "A".into()
        } else if status.intersects(Status::INDEX_DELETED) {
            "D".into()
        } else if status.intersects(Status::INDEX_RENAMED) {
            "R".into()
        } else {
            "M".into()
        }
    } else if status.intersects(Status::WT_NEW) {
        "?".into()
    } else if status.intersects(Status::WT_DELETED) {
        "D".into()
    } else if status.intersects(Status::WT_RENAMED) {
        "R".into()
    } else {
        "M".into()
    }
}

/// Inspecciona el repositorio Git que contiene `repo_path` (cambios, ramas y commits recientes).
pub fn inspect_repo(repo_path: &Path, max_commits: usize) -> anyhow::Result<GitRepoSnapshot> {
    let repo = Repository::discover(repo_path)
        .with_context(|| format!("No se encontró un repositorio Git en {:?}", repo_path))?;
    let repo_root = repo
        .workdir()
        .unwrap_or_else(|| repo.path())
        .to_string_lossy()
        .into_owned();

    let current_branch = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(ToString::to_string))
        .unwrap_or_else(|| "HEAD".into());

    let mut status_opts = StatusOptions::new();
    status_opts
        .include_untracked(true)
        .recurse_untracked_dirs(true);
    let statuses = repo.statuses(Some(&mut status_opts))?;

    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    for entry in statuses.iter() {
        let Some(path) = entry.path() else {
            continue;
        };
        let st = entry.status();
        let is_staged = st.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_RENAMED
                | Status::INDEX_TYPECHANGE,
        );
        let is_unstaged = st.intersects(
            Status::WT_NEW
                | Status::WT_MODIFIED
                | Status::WT_DELETED
                | Status::WT_RENAMED
                | Status::WT_TYPECHANGE,
        );
        if is_staged {
            staged.push(GitFileChange {
                path: path.to_string(),
                status: format_status_badge(st, true),
                staged: true,
                unstaged: is_unstaged,
            });
        }
        if is_unstaged {
            unstaged.push(GitFileChange {
                path: path.to_string(),
                status: format_status_badge(st, false),
                staged: is_staged,
                unstaged: true,
            });
        }
    }

    let mut branches = Vec::new();
    if let Ok(branch_iter) = repo.branches(Some(BranchType::Local)) {
        for item in branch_iter.flatten() {
            let (branch, _) = item;
            if let Ok(Some(name)) = branch.name() {
                branches.push(GitBranchEntry {
                    name: name.to_string(),
                    is_head: branch.is_head(),
                });
            }
        }
    }
    branches.sort_by(|a, b| b.is_head.cmp(&a.is_head).then_with(|| a.name.cmp(&b.name)));

    let mut commits = Vec::new();
    if let Ok(mut revwalk) = repo.revwalk()
        && revwalk.push_head().is_ok()
    {
        for oid in revwalk.take(max_commits).flatten() {
            if let Ok(commit) = repo.find_commit(oid) {
                let id_str = oid.to_string();
                let short_id = id_str.chars().take(7).collect();
                commits.push(GitCommitEntry {
                    id: id_str,
                    short_id,
                    summary: commit.summary().unwrap_or("(sin mensaje)").to_string(),
                    author: commit.author().name().unwrap_or("unknown").to_string(),
                    timestamp: commit.time().seconds(),
                });
            }
        }
    }

    Ok(GitRepoSnapshot {
        repo_root,
        current_branch,
        staged,
        unstaged,
        commits,
        branches,
    })
}

/// Genera el diff unificado de `rel_path` (en *staging* si `staged == true`, o árbol de trabajo si `false`).
pub fn file_diff(repo_path: &Path, rel_path: &str, staged: bool) -> anyhow::Result<String> {
    let repo = Repository::discover(repo_path)?;
    let mut opts = DiffOptions::new();
    opts.pathspec(rel_path);

    let diff = if staged {
        let head_tree = repo
            .head()
            .ok()
            .and_then(|h| h.peel_to_tree().ok());
        repo.diff_tree_to_index(head_tree.as_ref(), None, Some(&mut opts))?
    } else {
        repo.diff_index_to_workdir(None, Some(&mut opts))?
    };

    let mut out = String::new();
    diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
        let origin = line.origin();
        if matches!(origin, '+' | '-' | ' ') {
            out.push(origin);
        }
        out.push_str(&String::from_utf8_lossy(line.content()));
        true
    })?;

    if out.is_empty() && !staged {
        if let Some(workdir) = repo.workdir() {
            let full = workdir.join(rel_path);
            if full.is_file() {
                if let Ok(text) = std::fs::read_to_string(&full) {
                    out.push_str(&format!("--- /dev/null\n+++ b/{rel_path}\n"));
                    let count = text.lines().count();
                    if count > 0 {
                        out.push_str(&format!("@@ -0,0 +1,{count} @@\n"));
                    }
                    for l in text.lines() {
                        out.push('+');
                        out.push_str(l);
                        out.push('\n');
                    }
                }
            }
        }
    }

    Ok(out)
}

/// Agrega `rel_path` al índice (*staging*), manejando archivos nuevos, modificados o eliminados.
pub fn stage_file(repo_path: &Path, rel_path: &str) -> anyhow::Result<()> {
    let repo = Repository::discover(repo_path)?;
    let mut index = repo.index()?;
    let exists = repo
        .workdir()
        .is_some_and(|wd| wd.join(rel_path).exists());
    if exists {
        index.add_path(Path::new(rel_path))?;
    } else {
        index.remove_path(Path::new(rel_path))?;
    }
    index.write()?;
    Ok(())
}

/// Quita `rel_path` del índice (*unstage*) restaurando su estado en `HEAD` (o eliminándolo si no hay `HEAD`).
pub fn unstage_file(repo_path: &Path, rel_path: &str) -> anyhow::Result<()> {
    let repo = Repository::discover(repo_path)?;
    if let Ok(head) = repo.head()
        && let Ok(obj) = head.peel(git2::ObjectType::Commit)
    {
        repo.reset_default(Some(&obj), [rel_path])?;
    } else {
        let mut index = repo.index()?;
        let _ = index.remove_path(Path::new(rel_path));
        index.write()?;
    }
    Ok(())
}

/// Agrega todos los cambios al índice (*stage all*).
pub fn stage_all(repo_path: &Path) -> anyhow::Result<()> {
    let repo = Repository::discover(repo_path)?;
    let mut index = repo.index()?;
    index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
    index.write()?;
    Ok(())
}

/// Crea un commit con el contenido actualmente en *staging*.
pub fn commit_staged(repo_path: &Path, message: &str) -> anyhow::Result<String> {
    let msg = message.trim();
    if msg.is_empty() {
        anyhow::bail!("El mensaje de commit no puede estar vacío");
    }
    let repo = Repository::discover(repo_path)?;
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let sig = repo
        .signature()
        .or_else(|_| Signature::now("Forja ADE", "dev@forja.local"))?;

    let parent_commit = repo
        .head()
        .ok()
        .and_then(|h| h.peel_to_commit().ok());
    let oid = match parent_commit.as_ref() {
        Some(parent) => repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &[parent])?,
        None => repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &[])?,
    };
    Ok(oid.to_string())
}

/// Cambia de rama local de forma segura.
pub fn checkout_branch(repo_path: &Path, branch_name: &str) -> anyhow::Result<()> {
    let repo = Repository::discover(repo_path)?;
    let refname = format!("refs/heads/{branch_name}");
    repo.set_head(&refname)?;
    repo.checkout_head(Some(CheckoutBuilder::new().safe()))?;
    Ok(())
}

/// Fusiona `source_branch` sobre la rama actual generando un único commit (*Squash & Merge*).
pub fn squash_and_merge(
    repo_path: &Path,
    source_branch: &str,
    commit_message: &str,
) -> anyhow::Result<String> {
    let msg = commit_message.trim();
    if msg.is_empty() {
        anyhow::bail!("El mensaje para Squash & Merge no puede estar vacío");
    }
    let repo = Repository::discover(repo_path)?;
    let head = repo.head()?;
    let current_branch = head.shorthand().unwrap_or("HEAD").to_string();
    if current_branch == source_branch {
        anyhow::bail!("No puedes hacer Squash & Merge de la rama actual sobre sí misma");
    }

    let ours = head.peel_to_commit()?;
    let theirs_branch = repo.find_branch(source_branch, BranchType::Local)?;
    let theirs = theirs_branch.get().peel_to_commit()?;

    let mut merged_index = repo.merge_commits(&ours, &theirs, None)?;
    if merged_index.has_conflicts() {
        anyhow::bail!("Conflictos detectados al fusionar '{source_branch}'; resuélvelos antes de continuar");
    }

    let tree_id = merged_index.write_tree_to(&repo)?;
    let tree = repo.find_tree(tree_id)?;
    let sig = repo
        .signature()
        .or_else(|_| Signature::now("Forja ADE", "dev@forja.local"))?;

    let oid = repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &[&ours])?;
    repo.checkout_head(Some(CheckoutBuilder::new().force()))?;
    Ok(oid.to_string())
}

/// Lista los archivos modificados en el commit `commit_oid` respecto a su primer padre.
pub fn commit_files(repo_path: &Path, commit_oid: &str) -> anyhow::Result<Vec<GitFileChange>> {
    let repo = Repository::discover(repo_path)?;
    let oid = git2::Oid::from_str(commit_oid)?;
    let commit = repo.find_commit(oid)?;
    let commit_tree = commit.tree()?;
    let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&commit_tree), None)?;

    let mut files = Vec::new();
    for delta in diff.deltas() {
        let path = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if path.is_empty() {
            continue;
        }
        let status = match delta.status() {
            git2::Delta::Added => "A",
            git2::Delta::Deleted => "D",
            git2::Delta::Renamed => "R",
            git2::Delta::Copied => "C",
            _ => "M",
        };
        files.push(GitFileChange {
            path,
            status: status.to_string(),
            staged: false,
            unstaged: false,
        });
    }
    Ok(files)
}

/// Obtiene el diff unificado de `rel_path` dentro del commit `commit_oid`.
pub fn commit_file_diff(
    repo_path: &Path,
    commit_oid: &str,
    rel_path: &str,
) -> anyhow::Result<String> {
    let repo = Repository::discover(repo_path)?;
    let oid = git2::Oid::from_str(commit_oid)?;
    let commit = repo.find_commit(oid)?;
    let commit_tree = commit.tree()?;
    let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let mut opts = DiffOptions::new();
    opts.pathspec(rel_path);
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&commit_tree), Some(&mut opts))?;

    let mut out = String::new();
    diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
        let origin = line.origin();
        if matches!(origin, '+' | '-' | ' ') {
            out.push(origin);
        }
        out.push_str(&String::from_utf8_lossy(line.content()));
        true
    })?;
    Ok(out)
}

/// Crea una rama nueva desde `HEAD` y cambia a ella.
pub fn create_branch(repo_path: &Path, branch_name: &str) -> anyhow::Result<()> {
    let name = branch_name.trim();
    if name.is_empty() {
        anyhow::bail!("El nombre de la rama no puede estar vacío");
    }
    let repo = Repository::discover(repo_path)?;
    let head_commit = repo.head()?.peel_to_commit()?;
    repo.branch(name, &head_commit, false)?;
    checkout_branch(repo_path, name)
}

fn summarize_git_output(stdout: &[u8], stderr: &[u8], fallback: &str) -> String {
    let text = String::from_utf8_lossy(stdout);
    let err_text = String::from_utf8_lossy(stderr);
    text.lines()
        .chain(err_text.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| fallback.to_string())
}

/// Ejecuta `git pull` en `repo_path`.
pub fn pull_repo(repo_path: &Path) -> anyhow::Result<String> {
    let output = std::process::Command::new("git")
        .arg("pull")
        .current_dir(repo_path)
        .output()
        .context("Error ejecutando git pull")?;
    if output.status.success() {
        Ok(summarize_git_output(
            &output.stdout,
            &output.stderr,
            "Pull completado",
        ))
    } else {
        anyhow::bail!(
            "{}",
            summarize_git_output(&output.stderr, &output.stdout, "Error al ejecutar git pull")
        )
    }
}

/// Ejecuta `git push` en `repo_path`, configurando upstream en `origin HEAD` si hace falta.
pub fn push_repo(repo_path: &Path) -> anyhow::Result<String> {
    let output = std::process::Command::new("git")
        .arg("push")
        .current_dir(repo_path)
        .output()
        .context("Error ejecutando git push")?;
    if output.status.success() {
        return Ok(summarize_git_output(
            &output.stdout,
            &output.stderr,
            "Push completado",
        ));
    }

    let stderr_str = String::from_utf8_lossy(&output.stderr);
    if stderr_str.contains("has no upstream branch") || stderr_str.contains("set-upstream") {
        let retry = std::process::Command::new("git")
            .args(["push", "--set-upstream", "origin", "HEAD"])
            .current_dir(repo_path)
            .output()
            .context("Error ejecutando git push --set-upstream")?;
        if retry.status.success() {
            return Ok(summarize_git_output(
                &retry.stdout,
                &retry.stderr,
                "Push completado",
            ));
        }
        anyhow::bail!(
            "{}",
            summarize_git_output(&retry.stderr, &retry.stdout, "Error al ejecutar git push")
        );
    }

    anyhow::bail!(
        "{}",
        summarize_git_output(&output.stderr, &output.stdout, "Error al ejecutar git push")
    )
}

/// Inicializa un nuevo repositorio Git en `repo_path` (creando la carpeta si no existe).
pub fn init_repo(repo_path: &Path) -> anyhow::Result<()> {
    if !repo_path.exists() {
        std::fs::create_dir_all(repo_path)
            .with_context(|| format!("No se pudo crear la carpeta {:?}", repo_path))?;
    } else if !repo_path.is_dir() {
        anyhow::bail!("La ruta {:?} no es una carpeta válida.", repo_path);
    }
    Repository::init(repo_path)
        .with_context(|| format!("No se pudo inicializar el repositorio Git en {:?}", repo_path))?;
    Ok(())
}

/// Verifica que `repo_path` sea un repositorio Git ya inicializado (sin escalar a carpetas padre).
pub fn open_existing_repo(repo_path: &Path) -> anyhow::Result<PathBuf> {
    if !repo_path.is_dir() {
        anyhow::bail!("La carpeta {:?} no existe.", repo_path);
    }
    Repository::open(repo_path).map_err(|_| {
        anyhow::anyhow!(
            "No se encontró un repositorio Git inicializado en {:?}",
            repo_path
        )
    })?;
    Ok(std::fs::canonicalize(repo_path).unwrap_or_else(|_| repo_path.to_path_buf()))
}

/// Extrae el nombre sugerido de carpeta a partir de una URL Git (HTTPS, SSH, etc.).
pub fn derive_repo_name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let last_segment = trimmed
        .rsplit(['/', ':'])
        .next()
        .map(str::trim)
        .unwrap_or("");
    let name = last_segment
        .strip_suffix(".git")
        .unwrap_or(last_segment)
        .trim();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    Some(name.to_string())
}

/// Clona un repositorio Git desde `source_url` dentro de `dest_parent`, usando `repo_name` si se especifica.
pub fn clone_repo(
    source_url: &str,
    dest_parent: &Path,
    repo_name: Option<&str>,
) -> anyhow::Result<PathBuf> {
    let url = source_url.trim();
    if url.is_empty() {
        anyhow::bail!("La URL de origen no puede estar vacía.");
    }

    let folder_name = match repo_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => name.to_string(),
        None => derive_repo_name_from_url(url)
            .ok_or_else(|| anyhow::anyhow!("No se pudo deducir el nombre del repositorio desde la URL."))?,
    };
    if folder_name.contains('/') || folder_name.contains('\\') || folder_name == "." || folder_name == ".." {
        anyhow::bail!("Nombre de repositorio inválido: {folder_name}");
    }

    if !dest_parent.exists() {
        std::fs::create_dir_all(dest_parent)
            .with_context(|| format!("No se pudo crear la carpeta destino {:?}", dest_parent))?;
    } else if !dest_parent.is_dir() {
        anyhow::bail!("La ruta de destino {:?} no es una carpeta válida.", dest_parent);
    }

    let target_dir = dest_parent.join(&folder_name);
    if target_dir.exists() {
        anyhow::bail!("La carpeta de destino {:?} ya existe.", target_dir);
    }

    let output = std::process::Command::new("git")
        .args(["clone", "--", url, &target_dir.to_string_lossy()])
        .output()
        .context("Error ejecutando git clone")?;
    if !output.status.success() {
        anyhow::bail!(
            "{}",
            summarize_git_output(&output.stderr, &output.stdout, "Error cloning repository")
        );
    }

    Ok(std::fs::canonicalize(&target_dir).unwrap_or(target_dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn git_stage_unstage_diff_commit_and_squash_merge_roundtrip() {
        let dir = tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Tester").unwrap();
        cfg.set_str("user.email", "tester@forja.local").unwrap();

        // Commit inicial en rama base
        std::fs::write(dir.path().join("base.txt"), "hello\n").unwrap();
        stage_file(dir.path(), "base.txt").unwrap();
        commit_staged(dir.path(), "init").unwrap();

        let base_branch = inspect_repo(dir.path(), 10).unwrap().current_branch;

        // Crear rama feature con 2 commits
        let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("feature/test", &head_commit, false).unwrap();
        checkout_branch(dir.path(), "feature/test").unwrap();

        std::fs::write(dir.path().join("feature.txt"), "line 1\n").unwrap();
        let unstaged_diff = file_diff(dir.path(), "feature.txt", false).unwrap();
        assert!(unstaged_diff.contains("+line 1"));

        stage_file(dir.path(), "feature.txt").unwrap();
        assert_eq!(inspect_repo(dir.path(), 10).unwrap().staged.len(), 1);
        unstage_file(dir.path(), "feature.txt").unwrap();
        assert_eq!(inspect_repo(dir.path(), 10).unwrap().staged.len(), 0);

        stage_all(dir.path()).unwrap();
        commit_staged(dir.path(), "feat: step 1").unwrap();

        std::fs::write(dir.path().join("feature.txt"), "line 1\nline 2\n").unwrap();
        stage_file(dir.path(), "feature.txt").unwrap();
        commit_staged(dir.path(), "feat: step 2").unwrap();

        // Volver a la rama base y hacer Squash & Merge
        checkout_branch(dir.path(), &base_branch).unwrap();
        let squash_oid =
            squash_and_merge(dir.path(), "feature/test", "feat: squashed feature").unwrap();
        assert!(!squash_oid.is_empty());

        let snap = inspect_repo(dir.path(), 10).unwrap();
        assert_eq!(snap.commits.len(), 2);
        assert_eq!(snap.commits[0].summary, "feat: squashed feature");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("feature.txt")).unwrap(),
            "line 1\nline 2\n"
        );

        let c_files = commit_files(dir.path(), &squash_oid).unwrap();
        assert_eq!(c_files.len(), 1);
        assert_eq!(c_files[0].path, "feature.txt");
        let c_diff = commit_file_diff(dir.path(), &squash_oid, "feature.txt").unwrap();
        assert!(c_diff.contains("+line 1"));
    }

    #[test]
    fn create_branch_creates_and_checks_out_branch() {
        let dir = tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Tester").unwrap();
        cfg.set_str("user.email", "tester@forja.local").unwrap();

        std::fs::write(dir.path().join("init.txt"), "init\n").unwrap();
        stage_file(dir.path(), "init.txt").unwrap();
        commit_staged(dir.path(), "init").unwrap();

        assert!(create_branch(dir.path(), "   ").is_err());

        create_branch(dir.path(), "feat/new-login").unwrap();
        let snap = inspect_repo(dir.path(), 10).unwrap();
        assert_eq!(snap.current_branch, "feat/new-login");
        assert!(snap.branches.iter().any(|b| b.name == "feat/new-login" && b.is_head));
    }

    #[test]
    fn init_and_open_existing_repo_behavior() {
        let dir = tempdir().unwrap();
        let non_git = dir.path().join("plain-folder");
        std::fs::create_dir_all(&non_git).unwrap();

        assert!(open_existing_repo(&non_git).is_err());
        assert!(open_existing_repo(&dir.path().join("missing")).is_err());

        init_repo(&non_git).unwrap();
        let opened = open_existing_repo(&non_git).unwrap();
        assert!(opened.ends_with("plain-folder"));

        let snap = inspect_repo(&opened, 10).unwrap();
        assert!(snap.staged.is_empty());

        // Subcarpeta sin inicializar dentro de un repo padre debe fallar con open_existing_repo
        let nested = non_git.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(open_existing_repo(&nested).is_err());
    }

    #[test]
    fn derive_repo_name_from_url_handles_common_formats() {
        assert_eq!(
            derive_repo_name_from_url("https://github.com/org/my-repo.git"),
            Some("my-repo".to_string())
        );
        assert_eq!(
            derive_repo_name_from_url("https://github.com/org/my-repo/"),
            Some("my-repo".to_string())
        );
        assert_eq!(
            derive_repo_name_from_url("git@github.com:org/ssh-repo.git"),
            Some("ssh-repo".to_string())
        );
        assert_eq!(derive_repo_name_from_url("   "), None);
        assert_eq!(derive_repo_name_from_url("https://github.com/org/.git"), None);
    }

    #[test]
    fn clone_repo_clones_local_repo_with_derived_and_explicit_names() {
        let src = tempdir().unwrap();
        let repo = Repository::init(src.path()).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Tester").unwrap();
        cfg.set_str("user.email", "tester@forja.local").unwrap();
        std::fs::write(src.path().join("README.md"), "hello\n").unwrap();
        stage_file(src.path(), "README.md").unwrap();
        commit_staged(src.path(), "init").unwrap();

        let dest = tempdir().unwrap();
        let src_url = src.path().to_string_lossy().to_string();

        // Nombre explícito
        let cloned_explicit = clone_repo(&src_url, dest.path(), Some("custom-name")).unwrap();
        assert!(cloned_explicit.ends_with("custom-name"));
        assert!(open_existing_repo(&cloned_explicit).is_ok());

        // Nombre derivado de la URL
        let cloned_derived = clone_repo(&src_url, dest.path(), None).unwrap();
        let expected_name = derive_repo_name_from_url(&src_url).unwrap();
        assert!(cloned_derived.ends_with(&expected_name));
        assert!(open_existing_repo(&cloned_derived).is_ok());
    }
}
