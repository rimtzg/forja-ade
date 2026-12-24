use crate::error::{ForjaError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// Configuración declarativa del workspace (`.forja/workspace.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkspaceConfig {
    #[serde(rename = "$schema", default)]
    pub schema: Option<String>,
    pub name: String,
    #[serde(default)]
    pub repositories: Vec<RepositoryConfig>,
    #[serde(default)]
    pub services: ServicesConfig,
    #[serde(default)]
    pub agents: Option<AgentsConfig>,
    #[serde(default)]
    pub permissions: Option<PermissionsConfig>,
    #[serde(default, skip_serializing_if = "RestClientConfig::is_empty")]
    pub rest_client: RestClientConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<DatabaseConnectionConfig>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseConnectionKind {
    #[default]
    SqliteFile,
    #[serde(alias = "sql_server")]
    Postgres,
    #[serde(rename = "mongodb", alias = "mongo_db")]
    MongoDb,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DatabaseConnectionConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: DatabaseConnectionKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub autoconnect: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestClientConfig {
    #[serde(default)]
    pub groups: Vec<RestGroupConfig>,
    #[serde(default)]
    pub requests: Vec<RestRequestConfig>,
}

impl RestClientConfig {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.requests.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestOpenApiSourceConfig {
    pub url: String,
    #[serde(default)]
    pub sync: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestGroupConfig {
    pub id: String,
    #[serde(alias = "group")]
    pub name: String,
    #[serde(default, skip_serializing)]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openapi: Option<RestOpenApiSourceConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subgroups: Vec<RestGroupConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<RestRequestConfig>,
}

fn default_rest_header_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestHeaderConfig {
    pub key: String,
    pub value: String,
    #[serde(default = "default_rest_header_enabled")]
    pub enabled: bool,
}

fn deserialize_rest_headers<'de, D>(
    deserializer: D,
) -> std::result::Result<Vec<RestHeaderConfig>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum HeaderRepr {
        Object {
            key: String,
            value: String,
            #[serde(default = "default_rest_header_enabled")]
            enabled: bool,
        },
        Tuple(String, String),
    }

    let items: Vec<HeaderRepr> = Vec::deserialize(deserializer)?;
    Ok(items
        .into_iter()
        .map(|item| match item {
            HeaderRepr::Object {
                key,
                value,
                enabled,
            } => RestHeaderConfig {
                key,
                value,
                enabled,
            },
            HeaderRepr::Tuple(key, value) => RestHeaderConfig {
                key,
                value,
                enabled: true,
            },
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestFormFieldConfig {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub is_file: bool,
    #[serde(default = "default_rest_header_enabled")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestRequestConfig {
    pub id: String,
    #[serde(default, skip_serializing)]
    pub group_id: Option<String>,
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(default, deserialize_with = "deserialize_rest_headers")]
    pub headers: Vec<RestHeaderConfig>,
    #[serde(default)]
    pub body_kind: String,
    #[serde(default)]
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub form_fields: Vec<RestFormFieldConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RepositoryConfig {
    pub id: String,
    pub path: String,
    pub base_branch: String,
    #[serde(default)]
    pub pr_target_branch: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ServicesConfig {
    #[serde(default)]
    pub docker: Vec<DockerServiceConfig>,
    #[serde(default)]
    pub processes: Vec<ProcessConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DockerServiceConfig {
    pub id: String,
    pub image: String,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub environment: HashMap<String, String>,
    #[serde(default)]
    pub ports: Vec<String>,
    #[serde(default)]
    pub volumes: Vec<String>,
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default)]
    pub restart_policy: Option<String>,
    #[serde(default)]
    pub extra_args: Option<String>,
    #[serde(default)]
    pub healthcheck: Option<HealthcheckConfig>,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HealthcheckConfig {
    pub test: Vec<String>,
    pub interval_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcessConfig {
    pub id: String,
    #[serde(default)]
    pub repository: Option<String>,
    pub command: String,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub dynamic_port: bool,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentsConfig {
    #[serde(default)]
    pub execution_mode: Option<String>,
    #[serde(default)]
    pub parallel_subagents: Option<bool>,
    #[serde(default)]
    pub orchestrator: Option<AgentProfile>,
    #[serde(default)]
    pub task_profiles: HashMap<String, AgentProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentProfile {
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PermissionsConfig {
    #[serde(default)]
    pub auto_approve_in_worktree: Option<bool>,
    #[serde(default)]
    pub require_confirmation_for: Vec<String>,
    #[serde(default)]
    pub terminal: Option<TerminalPermissions>,
    #[serde(default)]
    pub database: Option<DatabasePermissions>,
    #[serde(default)]
    pub docker: Option<DockerPermissions>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TerminalPermissions {
    #[serde(default)]
    pub auto_approve_commands: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DatabasePermissions {
    #[serde(default)]
    pub allow_read_queries: bool,
    #[serde(default)]
    pub require_approval_for_mutations: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DockerPermissions {
    #[serde(default)]
    pub allow_container_restart: bool,
}

impl WorkspaceConfig {
    /// Crea una configuración predeterminada de workspace a partir de una lista de directorios.
    pub fn from_directories(name: impl Into<String>, directories: &[PathBuf]) -> Self {
        let mut used_ids = HashSet::new();
        let mut repositories = Vec::with_capacity(directories.len());
        for (idx, dir) in directories.iter().enumerate() {
            let base_id = dir
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| {
                    let clean: String = s
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                                c.to_ascii_lowercase()
                            } else {
                                '-'
                            }
                        })
                        .collect();
                    clean.trim_matches('-').to_string()
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("repo-{}", idx + 1));

            let mut id = base_id.clone();
            let mut suffix = 2usize;
            while !used_ids.insert(id.clone()) {
                id = format!("{base_id}-{suffix}");
                suffix += 1;
            }
            repositories.push(RepositoryConfig {
                id,
                path: dir.to_string_lossy().into_owned(),
                base_branch: "main".into(),
                pr_target_branch: None,
            });
        }
        Self {
            schema: None,
            name: name.into(),
            repositories,
            services: ServicesConfig::default(),
            agents: None,
            permissions: None,
            rest_client: RestClientConfig::default(),
            databases: Vec::new(),
        }
    }

    /// Carga un archivo JSON de workspace arbitrario (aplicando `*.local.json` si existe junto a él).
    pub fn load_from_file(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Err(ForjaError::ConfigNotFound(path.to_path_buf()));
        }
        let base_raw = std::fs::read_to_string(path)?;
        let mut merged: Value = serde_json::from_str(&base_raw)?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !file_name.ends_with(".local.json")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let local_path = path.with_file_name(format!("{stem}.local.json"));
            if local_path.exists() {
                let local_raw = std::fs::read_to_string(&local_path)?;
                let local_val: Value = serde_json::from_str(&local_raw)?;
                deep_merge_json(&mut merged, local_val);
            }
        }

        let cfg: WorkspaceConfig = serde_json::from_value(merged)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Guarda la configuración del workspace en `path` como JSON formateado.
    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Resuelve el directorio raíz efectivo del workspace a partir de la ruta de `config_file`.
    pub fn resolve_root_dir(&self, config_file: &Path) -> PathBuf {
        let parent = config_file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let base_dir = if parent.file_name().and_then(|n| n.to_str()) == Some(".forja") {
            parent
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or(parent)
        } else {
            parent
        };
        if let Some(first_repo) = self.repositories.first() {
            let repo_path = Path::new(&first_repo.path);
            if repo_path.is_absolute() {
                return repo_path.to_path_buf();
            }
            return base_dir.join(repo_path);
        }
        base_dir
    }

    /// Carga `.forja/workspace.json` y aplica overrides profundos de `.forja/workspace.local.json` si existe.
    pub fn load_from_dir(workspace_dir: &Path) -> Result<Self> {
        let base_path = workspace_dir.join(".forja").join("workspace.json");
        if !base_path.exists() {
            return Err(ForjaError::ConfigNotFound(base_path));
        }

        let base_raw = std::fs::read_to_string(&base_path)?;
        let mut merged: Value = serde_json::from_str(&base_raw)?;

        let local_path = workspace_dir.join(".forja").join("workspace.local.json");
        if local_path.exists() {
            let local_raw = std::fs::read_to_string(&local_path)?;
            let local_val: Value = serde_json::from_str(&local_raw)?;
            deep_merge_json(&mut merged, local_val);
        }

        let config: WorkspaceConfig = serde_json::from_value(merged)?;
        config.validate()?;
        Ok(config)
    }

    /// Valida unicidad de repositorios, referencias válidas y ausencia de ciclos en `depends_on`.
    pub fn validate(&self) -> Result<()> {
        let mut repo_ids = HashSet::new();
        for repo in &self.repositories {
            if !repo_ids.insert(repo.id.as_str()) {
                return Err(ForjaError::InvalidConfig(format!(
                    "repositorio duplicado: '{}'",
                    repo.id
                )));
            }
        }

        let mut service_ids = HashSet::new();
        let mut deps_map: HashMap<&str, Vec<&str>> = HashMap::new();

        for docker in &self.services.docker {
            if !service_ids.insert(docker.id.as_str()) {
                return Err(ForjaError::InvalidConfig(format!(
                    "servicio/proceso duplicado: '{}'",
                    docker.id
                )));
            }
            deps_map.insert(
                docker.id.as_str(),
                docker.depends_on.iter().map(String::as_str).collect(),
            );
        }

        for proc in &self.services.processes {
            if !service_ids.insert(proc.id.as_str()) {
                return Err(ForjaError::InvalidConfig(format!(
                    "servicio/proceso duplicado: '{}'",
                    proc.id
                )));
            }
            if let Some(repo_id) = &proc.repository {
                if !repo_ids.contains(repo_id.as_str()) {
                    return Err(ForjaError::InvalidConfig(format!(
                        "proceso '{}' referencia repositorio inexistente '{}'",
                        proc.id, repo_id
                    )));
                }
            }
            deps_map.insert(
                proc.id.as_str(),
                proc.depends_on.iter().map(String::as_str).collect(),
            );
        }

        for (node, deps) in &deps_map {
            for dep in deps {
                if !service_ids.contains(dep) {
                    return Err(ForjaError::InvalidConfig(format!(
                        "'{}' depende de servicio/proceso inexistente '{}'",
                        node, dep
                    )));
                }
            }
        }

        // Ordenamiento topológico (Kahn) para detectar ciclos en el grafo de dependencias
        let mut in_degree: HashMap<&str, usize> = deps_map.keys().map(|&k| (k, 0)).collect();
        let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
        for (&node, deps) in &deps_map {
            for &dep in deps {
                *in_degree.entry(node).or_insert(0) += 1;
                dependents.entry(dep).or_default().push(node);
            }
        }

        let mut queue: VecDeque<&str> = in_degree
            .iter()
            .filter_map(|(&node, &deg)| (deg == 0).then_some(node))
            .collect();
        let mut visited = 0usize;

        while let Some(curr) = queue.pop_front() {
            visited += 1;
            if let Some(children) = dependents.get(curr) {
                for &child in children {
                    let deg = in_degree.get_mut(child).unwrap();
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(child);
                    }
                }
            }
        }

        if visited != deps_map.len() {
            let stuck: Vec<&str> = in_degree
                .into_iter()
                .filter_map(|(k, deg)| (deg > 0).then_some(k))
                .collect();
            return Err(ForjaError::DependencyCycle(stuck.join(", ")));
        }

        Ok(())
    }
}

fn deep_merge_json(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(base_map), Value::Object(overlay_map)) => {
            for (k, v) in overlay_map {
                match base_map.get_mut(&k) {
                    Some(existing) => deep_merge_json(existing, v),
                    None => {
                        base_map.insert(k, v);
                    }
                }
            }
        }
        (base_slot, overlay_val) => {
            *base_slot = overlay_val;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn load_merges_local_override() {
        let dir = TempDir::new().unwrap();
        let forja_dir = dir.path().join(".forja");
        std::fs::create_dir_all(&forja_dir).unwrap();

        std::fs::write(
            forja_dir.join("workspace.json"),
            r#"{
              "name": "Demo",
              "repositories": [
                { "id": "api", "path": "./api", "base_branch": "develop" }
              ],
              "services": {
                "processes": [
                  { "id": "srv", "repository": "api", "command": "cargo run", "auto_start": true }
                ]
              }
            }"#,
        )
        .unwrap();

        std::fs::write(
            forja_dir.join("workspace.local.json"),
            r#"{ "name": "Demo Local" }"#,
        )
        .unwrap();

        let cfg = WorkspaceConfig::load_from_dir(dir.path()).unwrap();
        assert_eq!(cfg.name, "Demo Local");
        assert_eq!(cfg.repositories.len(), 1);
    }

    #[test]
    fn detects_dependency_cycle() {
        let cfg = WorkspaceConfig {
            schema: None,
            name: "Cycle".into(),
            repositories: vec![],
            services: ServicesConfig {
                docker: vec![],
                processes: vec![
                    ProcessConfig {
                        id: "a".into(),
                        repository: None,
                        command: "echo a".into(),
                        auto_start: false,
                        dynamic_port: false,
                        depends_on: vec!["b".into()],
                    },
                    ProcessConfig {
                        id: "b".into(),
                        repository: None,
                        command: "echo b".into(),
                        auto_start: false,
                        dynamic_port: false,
                        depends_on: vec!["a".into()],
                    },
                ],
            },
            agents: None,
            permissions: None,
            rest_client: RestClientConfig::default(),
            databases: Vec::new(),
        };

        assert!(matches!(cfg.validate(), Err(ForjaError::DependencyCycle(_))));
    }

    #[test]
    fn rejects_duplicate_repositories() {
        let cfg = WorkspaceConfig {
            schema: None,
            name: "Dup".into(),
            repositories: vec![
                RepositoryConfig {
                    id: "api".into(),
                    path: "./a".into(),
                    base_branch: "develop".into(),
                    pr_target_branch: None,
                },
                RepositoryConfig {
                    id: "api".into(),
                    path: "./b".into(),
                    base_branch: "develop".into(),
                    pr_target_branch: None,
                },
            ],
            services: ServicesConfig::default(),
            agents: None,
            permissions: None,
            rest_client: RestClientConfig::default(),
            databases: Vec::new(),
        };

        assert!(matches!(cfg.validate(), Err(ForjaError::InvalidConfig(_))));
    }

    #[test]
    fn workspace_config_from_directories_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let repo_a = dir.path().join("backend");
        let repo_b = dir.path().join("frontend");
        std::fs::create_dir_all(&repo_a).unwrap();
        std::fs::create_dir_all(&repo_b).unwrap();

        let cfg = WorkspaceConfig::from_directories("Demo", &[repo_a.clone(), repo_b]);
        assert_eq!(cfg.repositories.len(), 2);
        assert_eq!(cfg.repositories[0].id, "backend");
        assert_eq!(cfg.repositories[1].id, "frontend");

        let save_path = dir.path().join("demo.workspace.json");
        cfg.save_to_file(&save_path).unwrap();
        let loaded = WorkspaceConfig::load_from_file(&save_path).unwrap();
        assert_eq!(loaded, cfg);
        assert_eq!(loaded.resolve_root_dir(&save_path), repo_a);
    }

    #[test]
    fn workspace_config_rest_client_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let save_path = dir.path().join("workspace.json");
        let mut cfg = WorkspaceConfig::from_directories("RestDemo", &[]);
        cfg.rest_client = RestClientConfig {
            groups: vec![RestGroupConfig {
                id: "grp-root".into(),
                name: "SuperMart API".into(),
                parent_id: None,
                import_source: Some("openapi".into()),
                openapi: Some(RestOpenApiSourceConfig {
                    url: "http://localhost:10000/openapi.json".into(),
                    sync: true,
                }),
                subgroups: vec![RestGroupConfig {
                    id: "grp-1".into(),
                    name: "Auth".into(),
                    parent_id: None,
                    import_source: None,
                    openapi: None,
                    subgroups: Vec::new(),
                    requests: vec![RestRequestConfig {
                        id: "req-1".into(),
                        group_id: None,
                        name: "Login".into(),
                        method: "POST".into(),
                        url: "https://api.example.com/login".into(),
                        headers: vec![
                            RestHeaderConfig {
                                key: "Content-Type".into(),
                                value: "application/json".into(),
                                enabled: true,
                            },
                            RestHeaderConfig {
                                key: "X-Debug".into(),
                                value: "1".into(),
                                enabled: false,
                            },
                        ],
                        body_kind: "json".into(),
                        body: r#"{"user":"demo"}"#.into(),
                        form_fields: vec![RestFormFieldConfig {
                            key: "file".into(),
                            value: "/tmp/demo.png".into(),
                            is_file: true,
                            enabled: true,
                        }],
                        binary_file_path: Some("/tmp/payload.bin".into()),
                    }],
                }],
                requests: Vec::new(),
            }],
            requests: Vec::new(),
        };

        cfg.save_to_file(&save_path).unwrap();
        let raw_json = std::fs::read_to_string(&save_path).unwrap();
        assert!(raw_json.contains("\"subgroups\""));
        assert!(raw_json.contains("\"import_source\": \"openapi\""));
        assert!(raw_json.contains("\"sync\": true"));
        assert!(!raw_json.contains("\"group_id\""));
        assert!(!raw_json.contains("\"parent_id\""));
        let loaded = WorkspaceConfig::load_from_file(&save_path).unwrap();
        assert_eq!(loaded.rest_client, cfg.rest_client);
    }

    #[test]
    fn workspace_config_databases_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let save_path = dir.path().join("workspace.json");
        let mut cfg = WorkspaceConfig::from_directories("DbDemo", &[]);
        cfg.databases = vec![
            DatabaseConnectionConfig {
                id: "db-1".into(),
                name: "Local SQLite".into(),
                kind: DatabaseConnectionKind::SqliteFile,
                target: "/tmp/local.db".into(),
                color: Some("#2e7d32".into()),
                autoconnect: true,
            },
            DatabaseConnectionConfig {
                id: "db-2".into(),
                name: "Staging PostgreSQL".into(),
                kind: DatabaseConnectionKind::Postgres,
                target: "postgres://localhost:5432/app".into(),
                color: None,
                autoconnect: false,
            },
            DatabaseConnectionConfig {
                id: "db-3".into(),
                name: "Local MongoDB".into(),
                kind: DatabaseConnectionKind::MongoDb,
                target: "mongodb://localhost:27017/app".into(),
                color: Some("#00838f".into()),
                autoconnect: false,
            },
        ];

        cfg.save_to_file(&save_path).unwrap();
        let raw_json = std::fs::read_to_string(&save_path).unwrap();
        assert!(raw_json.contains("\"databases\""));
        assert!(raw_json.contains("\"sqlite_file\""));
        assert!(raw_json.contains("\"postgres\""));
        assert!(raw_json.contains("\"mongodb\""));
        assert!(raw_json.contains("\"#2e7d32\""));
        let loaded = WorkspaceConfig::load_from_file(&save_path).unwrap();
        assert_eq!(loaded.databases, cfg.databases);
    }
}
