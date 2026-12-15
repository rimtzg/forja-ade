use crate::error::{ForjaError, Result};
use git2::{BranchType, Repository, WorktreeAddOptions, WorktreePruneOptions};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Metadatos de un *git worktree* gestionado por Forja ADE.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub name: String,
    pub path: PathBuf,
    pub branch: Option<String>,
}

/// Gestor de ciclo de vida de *git worktrees* sobre `git2`.
pub struct WorktreeManager;

impl WorktreeManager {
    /// Crea un worktree aislado partiendo desde el commit actual de `base_branch`.
    pub fn create_worktree(
        repo_root: &Path,
        base_branch: &str,
        worktree_name: &str,
        worktree_path: &Path,
        new_branch_name: &str,
    ) -> Result<WorktreeInfo> {
        let repo = Repository::open(repo_root)?;
        let base_ref = repo
            .find_branch(base_branch, BranchType::Local)
            .map_err(|_| ForjaError::BaseBranchNotFound(base_branch.to_string()))?;
        let base_commit = base_ref.get().peel_to_commit()?;

        let branch = repo.branch(new_branch_name, &base_commit, false)?;
        let branch_ref = branch.into_reference();

        if let Some(parent) = worktree_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut opts = WorktreeAddOptions::new();
        opts.reference(Some(&branch_ref));
        let wt = repo.worktree(worktree_name, worktree_path, Some(&opts))?;

        Ok(WorktreeInfo {
            name: wt.name().unwrap_or(worktree_name).to_string(),
            path: wt.path().to_path_buf(),
            branch: Some(new_branch_name.to_string()),
        })
    }

    /// Lista los worktrees registrados en el repositorio.
    pub fn list_worktrees(repo_root: &Path) -> Result<Vec<WorktreeInfo>> {
        let repo = Repository::open(repo_root)?;
        let names = repo.worktrees()?;
        let mut out = Vec::new();

        for name in names.iter().flatten() {
            if let Ok(wt) = repo.find_worktree(name) {
                let wt_path = wt.path().to_path_buf();
                let branch = Repository::open(&wt_path)
                    .ok()
                    .and_then(|r| r.head().ok().and_then(|h| h.shorthand().map(str::to_string)));
                out.push(WorktreeInfo {
                    name: name.to_string(),
                    path: wt_path,
                    branch,
                });
            }
        }
        Ok(out)
    }

    /// Limpia (prune) un worktree y elimina su rama temporal local.
    pub fn remove_worktree(
        repo_root: &Path,
        worktree_name: &str,
        branch_name: Option<&str>,
    ) -> Result<()> {
        let repo = Repository::open(repo_root)?;
        if let Ok(wt) = repo.find_worktree(worktree_name) {
            let mut prune_opts = WorktreePruneOptions::new();
            prune_opts.valid(true).working_tree(true);
            wt.prune(Some(&mut prune_opts))?;
        }

        if let Some(branch) = branch_name
            && let Ok(mut b) = repo.find_branch(branch, BranchType::Local)
        {
            b.delete()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Signature;
    use tempfile::TempDir;

    fn init_repo_with_develop(dir: &Path) -> Repository {
        let repo = Repository::init(dir).unwrap();
        let sig = Signature::now("Forja Test", "test@forja.dev").unwrap();
        std::fs::write(dir.join("README.md"), "# Test\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("README.md")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let commit_oid = repo
            .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
        let commit = repo.find_commit(commit_oid).unwrap();
        repo.branch("develop", &commit, true).unwrap();
        drop(tree);
        drop(commit);
        repo
    }

    #[test]
    fn creates_lists_and_removes_worktree() {
        let tmp = TempDir::new().unwrap();
        let repo_dir = tmp.path().join("repo");
        let wt_dir = tmp.path().join("worktrees").join("task-1");
        std::fs::create_dir_all(&repo_dir).unwrap();
        init_repo_with_develop(&repo_dir);

        let info = WorktreeManager::create_worktree(
            &repo_dir,
            "develop",
            "task-1",
            &wt_dir,
            "agent/task-1",
        )
        .unwrap();

        assert_eq!(info.name, "task-1");
        assert!(wt_dir.join("README.md").exists());

        let listed = WorktreeManager::list_worktrees(&repo_dir).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].branch.as_deref(), Some("agent/task-1"));

        WorktreeManager::remove_worktree(&repo_dir, "task-1", Some("agent/task-1")).unwrap();
        assert!(!wt_dir.exists());
        assert!(WorktreeManager::list_worktrees(&repo_dir).unwrap().is_empty());
    }
}
