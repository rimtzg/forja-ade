use crate::config::PermissionsConfig;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Política de permisos y sandboxing por worktree y herramienta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PermissionPolicy {
    pub auto_approve_in_worktree: bool,
    pub allowed_terminal_commands: Vec<String>,
    pub require_approval_for_git_push: bool,
    pub require_approval_for_services: bool,
}

impl Default for PermissionPolicy {
    fn default() -> Self {
        Self {
            auto_approve_in_worktree: true,
            allowed_terminal_commands: vec![
                "git status".into(),
                "cargo check".into(),
                "pnpm test".into(),
            ],
            require_approval_for_git_push: true,
            require_approval_for_services: true,
        }
    }
}

impl From<&PermissionsConfig> for PermissionPolicy {
    fn from(cfg: &PermissionsConfig) -> Self {
        let mut policy = Self::default();
        if let Some(auto) = cfg.auto_approve_in_worktree {
            policy.auto_approve_in_worktree = auto;
        }
        if let Some(term) = &cfg.terminal
            && !term.auto_approve_commands.is_empty()
        {
            policy.allowed_terminal_commands = term.auto_approve_commands.clone();
        }
        if cfg
            .require_confirmation_for
            .iter()
            .any(|s| s == "git_push")
        {
            policy.require_approval_for_git_push = true;
        }
        if cfg
            .require_confirmation_for
            .iter()
            .any(|s| s == "service_lifecycle")
        {
            policy.require_approval_for_services = true;
        }
        policy
    }
}

/// Resultado de evaluar una operación solicitada por un agente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    RequireApproval { reason: String, is_dangerous: bool },
}

/// Evaluador de sandboxing de rutas y comandos de terminal.
pub struct PermissionEvaluator;

impl PermissionEvaluator {
    /// Verifica de forma segura que `target` esté dentro de `worktree_root`,
    /// incluso cuando el archivo destino aún no existe en disco.
    pub fn is_path_inside_worktree(target: &Path, worktree_root: &Path) -> bool {
        let Ok(canonical_root) = std::fs::canonicalize(worktree_root) else {
            return false;
        };
        let Ok(normalized_target) = Self::canonicalize_with_nonexistent_tail(target) else {
            return false;
        };
        normalized_target.starts_with(&canonical_root)
    }

    fn canonicalize_with_nonexistent_tail(path: &Path) -> std::io::Result<PathBuf> {
        let mut existing = path.to_path_buf();
        let mut tail: Vec<std::ffi::OsString> = Vec::new();

        while !existing.exists() {
            let Some(name) = existing.file_name() else {
                break;
            };
            tail.push(name.to_os_string());
            if !existing.pop() {
                break;
            }
        }

        let mut resolved = std::fs::canonicalize(&existing)?;
        for segment in tail.into_iter().rev() {
            for comp in Path::new(&segment).components() {
                match comp {
                    Component::Normal(p) => resolved.push(p),
                    Component::CurDir => {}
                    Component::ParentDir => {
                        resolved.pop();
                    }
                    Component::RootDir | Component::Prefix(_) => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "Componente raíz inesperado",
                        ));
                    }
                }
            }
        }
        Ok(resolved)
    }

    pub fn has_shell_metacharacters(cmd: &str) -> bool {
        ["&&", "||", ";", "|", "`", "$(", ">", "<"]
            .iter()
            .any(|op| cmd.contains(op))
    }

    pub fn is_destructive_command(cmd: &str) -> bool {
        if Self::has_shell_metacharacters(cmd) {
            return true;
        }
        let tokens: Vec<String> = cmd.split_whitespace().map(|t| t.to_lowercase()).collect();
        if tokens.is_empty() {
            return false;
        }
        let joined = tokens.join(" ");
        matches!(tokens[0].as_str(), "sudo" | "su" | "mkfs" | "dd")
            || joined.contains("sh -c")
            || joined.contains("bash -c")
            || joined.contains("rm -rf")
            || joined.contains("drop database")
            || joined.contains("git reset --hard")
    }

    pub fn is_git_push(cmd: &str) -> bool {
        let tokens: Vec<String> = cmd.split_whitespace().map(|t| t.to_lowercase()).collect();
        tokens.first().map(|s| s.as_str()) == Some("git")
            && tokens.iter().skip(1).any(|t| t == "push")
    }

    pub fn is_command_auto_approved(policy: &PermissionPolicy, cmd: &str) -> bool {
        if Self::has_shell_metacharacters(cmd) || Self::is_destructive_command(cmd) {
            return false;
        }
        if policy.require_approval_for_git_push && Self::is_git_push(cmd) {
            return false;
        }
        let normalized = cmd.split_whitespace().collect::<Vec<_>>().join(" ");
        policy
            .allowed_terminal_commands
            .iter()
            .any(|allowed| normalized == *allowed || normalized.starts_with(&format!("{allowed} ")))
    }

    pub fn evaluate_file_access(
        policy: &PermissionPolicy,
        target: &Path,
        worktree_root: &Path,
    ) -> PermissionDecision {
        if !Self::is_path_inside_worktree(target, worktree_root) {
            return PermissionDecision::RequireApproval {
                reason: format!(
                    "La ruta '{}' está fuera del worktree '{}'",
                    target.display(),
                    worktree_root.display()
                ),
                is_dangerous: true,
            };
        }
        if policy.auto_approve_in_worktree {
            PermissionDecision::Allow
        } else {
            PermissionDecision::RequireApproval {
                reason: "La auto-aprobación dentro del worktree está desactivada".into(),
                is_dangerous: false,
            }
        }
    }

    pub fn evaluate_terminal_command(policy: &PermissionPolicy, cmd: &str) -> PermissionDecision {
        if Self::is_destructive_command(cmd) {
            return PermissionDecision::RequireApproval {
                reason: format!("Comando potencialmente destructivo o encadenado: '{cmd}'"),
                is_dangerous: true,
            };
        }
        if policy.require_approval_for_git_push && Self::is_git_push(cmd) {
            return PermissionDecision::RequireApproval {
                reason: "git push requiere confirmación explícita".into(),
                is_dangerous: true,
            };
        }
        if Self::is_command_auto_approved(policy, cmd) {
            PermissionDecision::Allow
        } else {
            PermissionDecision::RequireApproval {
                reason: format!("Comando no incluido en la allowlist: '{cmd}'"),
                is_dangerous: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn validates_worktree_paths_including_nonexistent_and_traversal() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("wt-1");
        let outside = tmp.path().join("secret.txt");
        std::fs::create_dir_all(wt.join("src")).unwrap();
        std::fs::write(&outside, "top-secret").unwrap();

        assert!(PermissionEvaluator::is_path_inside_worktree(
            &wt.join("src").join("new_file.rs"),
            &wt
        ));
        assert!(!PermissionEvaluator::is_path_inside_worktree(&outside, &wt));
        assert!(!PermissionEvaluator::is_path_inside_worktree(
            &wt.join("src").join("..").join("..").join("secret.txt"),
            &wt
        ));
    }

    #[test]
    fn evaluates_terminal_commands_with_strict_guards() {
        let policy = PermissionPolicy::default();

        assert_eq!(
            PermissionEvaluator::evaluate_terminal_command(&policy, "git status"),
            PermissionDecision::Allow
        );
        assert_eq!(
            PermissionEvaluator::evaluate_terminal_command(&policy, "cargo check --workspace"),
            PermissionDecision::Allow
        );

        assert!(matches!(
            PermissionEvaluator::evaluate_terminal_command(&policy, "git status && rm -rf /"),
            PermissionDecision::RequireApproval {
                is_dangerous: true,
                ..
            }
        ));
        assert!(matches!(
            PermissionEvaluator::evaluate_terminal_command(&policy, "git -C /tmp/repo push origin main"),
            PermissionDecision::RequireApproval {
                is_dangerous: true,
                ..
            }
        ));
        assert!(matches!(
            PermissionEvaluator::evaluate_terminal_command(&policy, "ls -la"),
            PermissionDecision::RequireApproval {
                is_dangerous: false,
                ..
            }
        ));
    }
}
