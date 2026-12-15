use forja_core::config::ProcessConfig;
use forja_core::{PortAllocator, WorkspaceConfig};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

const MAX_PROCESS_LOGS: usize = 1000;

/// Estado de ejecución de un proceso gestionado por el orquestador.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessStatus {
    Stopped,
    Running { pid: Option<u32>, port: Option<u16> },
    Exited { code: Option<i32> },
    Failed { error: String },
}

/// Vista inmutable de un proceso para la interfaz GPUI y consultas externas.
#[derive(Debug, Clone)]
pub struct ProcessSnapshot {
    pub id: String,
    pub command: String,
    pub auto_start: bool,
    pub dynamic_port: bool,
    pub depends_on: Vec<String>,
    pub status: ProcessStatus,
    pub logs: Vec<String>,
}

struct ManagedProcess {
    config: ProcessConfig,
    cwd: PathBuf,
    status: ProcessStatus,
    logs: VecDeque<String>,
    stop_tx: Option<oneshot::Sender<()>>,
    assigned_port: Option<u16>,
}

/// Orquestador de procesos por workspace estilo `mprocs`.
pub struct ProcessOrchestrator {
    order: Vec<String>,
    processes: Arc<RwLock<HashMap<String, ManagedProcess>>>,
    port_allocator: Arc<PortAllocator>,
    revision: Arc<AtomicU64>,
}

impl ProcessOrchestrator {
    /// Construye el orquestador a partir de `.forja/workspace.json`.
    pub fn from_config(
        workspace_root: PathBuf,
        config: &WorkspaceConfig,
        port_allocator: Arc<PortAllocator>,
    ) -> Self {
        let repo_paths: HashMap<&str, PathBuf> = config
            .repositories
            .iter()
            .map(|r| (r.id.as_str(), workspace_root.join(&r.path)))
            .collect();

        let mut order = Vec::with_capacity(config.services.processes.len());
        let mut processes = HashMap::new();

        for proc_cfg in &config.services.processes {
            let cwd = proc_cfg
                .repository
                .as_deref()
                .and_then(|id| repo_paths.get(id).cloned())
                .unwrap_or_else(|| workspace_root.clone());

            order.push(proc_cfg.id.clone());
            processes.insert(
                proc_cfg.id.clone(),
                ManagedProcess {
                    config: proc_cfg.clone(),
                    cwd,
                    status: ProcessStatus::Stopped,
                    logs: VecDeque::new(),
                    stop_tx: None,
                    assigned_port: None,
                },
            );
        }

        Self {
            order,
            processes: Arc::new(RwLock::new(processes)),
            port_allocator,
            revision: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Crea un orquestador con procesos de demostración cuando el workspace aún no tiene `.forja/workspace.json`.
    pub fn with_default_demo_processes(
        workspace_root: PathBuf,
        port_allocator: Arc<PortAllocator>,
    ) -> Self {
        let demo_processes = vec![
            ProcessConfig {
                id: "dev-heartbeat".into(),
                repository: None,
                command: "while true; do echo \"[forja] heartbeat on port $FORJA_PORT\"; sleep 2; done"
                    .into(),
                auto_start: false,
                dynamic_port: true,
                depends_on: vec![],
            },
            ProcessConfig {
                id: "workspace-check".into(),
                repository: None,
                command: "cargo check --workspace".into(),
                auto_start: false,
                dynamic_port: false,
                depends_on: vec![],
            },
        ];

        let mut order = Vec::with_capacity(demo_processes.len());
        let mut processes = HashMap::new();
        for proc_cfg in demo_processes {
            order.push(proc_cfg.id.clone());
            processes.insert(
                proc_cfg.id.clone(),
                ManagedProcess {
                    config: proc_cfg,
                    cwd: workspace_root.clone(),
                    status: ProcessStatus::Stopped,
                    logs: VecDeque::new(),
                    stop_tx: None,
                    assigned_port: None,
                },
            );
        }

        Self {
            order,
            processes: Arc::new(RwLock::new(processes)),
            port_allocator,
            revision: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Inicia el proceso indicado, asignando `$FORJA_PORT` si `dynamic_port` está activo.
    pub async fn start(&self, id: &str) -> anyhow::Result<()> {
        let (command_str, cwd, dynamic_port) = {
            let mut guard = self.processes.write().expect("mutex ProcessOrchestrator envenenado");
            let proc = guard
                .get_mut(id)
                .ok_or_else(|| anyhow::anyhow!("Proceso '{}' no encontrado", id))?;

            if matches!(proc.status, ProcessStatus::Running { .. }) {
                return Ok(());
            }

            proc.logs.clear();
            (
                proc.config.command.clone(),
                proc.cwd.clone(),
                proc.config.dynamic_port,
            )
        };

        let assigned_port = if dynamic_port {
            Some(self.port_allocator.allocate()?)
        } else {
            None
        };

        let mut cmd = shell_command(&command_str);
        cmd.current_dir(&cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(port) = assigned_port {
            cmd.env("FORJA_PORT", port.to_string());
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                if let Some(port) = assigned_port {
                    self.port_allocator.release(port);
                }
                let mut guard = self.processes.write().expect("mutex ProcessOrchestrator envenenado");
                if let Some(proc) = guard.get_mut(id) {
                    proc.status = ProcessStatus::Failed {
                        error: e.to_string(),
                    };
                }
                self.revision.fetch_add(1, Ordering::Relaxed);
                return Err(e.into());
            }
        };

        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

        {
            let mut guard = self.processes.write().expect("mutex ProcessOrchestrator envenenado");
            if let Some(proc) = guard.get_mut(id) {
                proc.assigned_port = assigned_port;
                proc.stop_tx = Some(stop_tx);
                proc.status = ProcessStatus::Running {
                    pid,
                    port: assigned_port,
                };
                push_log(
                    &mut proc.logs,
                    format!(
                        "[forja] iniciado '{}' (pid={:?}, port={:?})",
                        id, pid, assigned_port
                    ),
                );
            }
            self.revision.fetch_add(1, Ordering::Relaxed);
        }

        if let Some(out) = stdout {
            let procs = Arc::clone(&self.processes);
            let rev = Arc::clone(&self.revision);
            let proc_id = id.to_string();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = procs.write().expect("mutex ProcessOrchestrator envenenado");
                    if let Some(proc) = guard.get_mut(&proc_id) {
                        push_log(&mut proc.logs, line);
                        rev.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }

        if let Some(err) = stderr {
            let procs = Arc::clone(&self.processes);
            let rev = Arc::clone(&self.revision);
            let proc_id = id.to_string();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = procs.write().expect("mutex ProcessOrchestrator envenenado");
                    if let Some(proc) = guard.get_mut(&proc_id) {
                        push_log(&mut proc.logs, format!("[stderr] {line}"));
                        rev.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }

        let procs = Arc::clone(&self.processes);
        let rev = Arc::clone(&self.revision);
        let allocator = Arc::clone(&self.port_allocator);
        let proc_id = id.to_string();

        tokio::spawn(async move {
            let final_status = tokio::select! {
                _ = &mut stop_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    ProcessStatus::Stopped
                }
                status = child.wait() => {
                    match status {
                        Ok(s) => ProcessStatus::Exited { code: s.code() },
                        Err(e) => ProcessStatus::Failed { error: e.to_string() },
                    }
                }
            };

            if let Some(port) = assigned_port {
                allocator.release(port);
            }

            let mut guard = procs.write().expect("mutex ProcessOrchestrator envenenado");
            if let Some(proc) = guard.get_mut(&proc_id) {
                proc.stop_tx = None;
                proc.assigned_port = None;
                proc.status = final_status.clone();
                push_log(&mut proc.logs, format!("[forja] estado: {final_status:?}"));
                rev.fetch_add(1, Ordering::Relaxed);
            }
        });

        Ok(())
    }

    /// Detiene un proceso en ejecución y libera su puerto asignado.
    pub async fn stop(&self, id: &str) -> anyhow::Result<()> {
        let tx = {
            let mut guard = self.processes.write().expect("mutex ProcessOrchestrator envenenado");
            let proc = guard
                .get_mut(id)
                .ok_or_else(|| anyhow::anyhow!("Proceso '{}' no encontrado", id))?;
            if let Some(port) = proc.assigned_port.take() {
                self.port_allocator.release(port);
            }
            proc.stop_tx.take()
        };

        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        Ok(())
    }

    /// Reinicia el proceso indicado.
    pub async fn restart(&self, id: &str) -> anyhow::Result<()> {
        self.stop(id).await?;
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        self.start(id).await
    }

    /// Inicia todos los procesos marcados con `auto_start: true` respetando el orden topológico de `depends_on`.
    pub async fn start_auto_processes(&self) -> anyhow::Result<()> {
        let ordered = self.topological_auto_order();
        for id in ordered {
            self.start(&id).await?;
        }
        Ok(())
    }

    /// Devuelve una instantánea no bloqueante de todos los procesos y sus logs recientes.
    pub fn snapshot(&self) -> Vec<ProcessSnapshot> {
        let guard = self.processes.read().expect("mutex ProcessOrchestrator envenenado");
        self.order
            .iter()
            .filter_map(|id| guard.get(id))
            .map(|proc| ProcessSnapshot {
                id: proc.config.id.clone(),
                command: proc.config.command.clone(),
                auto_start: proc.config.auto_start,
                dynamic_port: proc.config.dynamic_port,
                depends_on: proc.config.depends_on.clone(),
                status: proc.status.clone(),
                logs: proc.logs.iter().cloned().collect(),
            })
            .collect()
    }

    fn topological_auto_order(&self) -> Vec<String> {
        let guard = self.processes.read().expect("mutex ProcessOrchestrator envenenado");
        let mut visited = HashSet::new();
        let mut result = Vec::new();

        fn visit(
            id: &str,
            guard: &HashMap<String, ManagedProcess>,
            visited: &mut HashSet<String>,
            result: &mut Vec<String>,
        ) {
            if visited.contains(id) {
                return;
            }
            visited.insert(id.to_string());
            if let Some(proc) = guard.get(id) {
                for dep in &proc.config.depends_on {
                    if guard.contains_key(dep) {
                        visit(dep, guard, visited, result);
                    }
                }
                if proc.config.auto_start {
                    result.push(id.to_string());
                }
            }
        }

        for id in &self.order {
            if let Some(proc) = guard.get(id)
                && proc.config.auto_start
            {
                visit(id, &guard, &mut visited, &mut result);
            }
        }
        result
    }
}

fn push_log(logs: &mut VecDeque<String>, line: String) {
    logs.push_back(line);
    while logs.len() > MAX_PROCESS_LOGS {
        logs.pop_front();
    }
}

fn shell_command(command: &str) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command]);
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_core::config::{RepositoryConfig, ServicesConfig};
    use std::time::{Duration, Instant};

    fn test_config(processes: Vec<ProcessConfig>) -> WorkspaceConfig {
        WorkspaceConfig {
            schema: None,
            name: "Test".into(),
            repositories: vec![RepositoryConfig {
                id: "app".into(),
                path: ".".into(),
                base_branch: "develop".into(),
                pr_target_branch: None,
            }],
            services: ServicesConfig {
                docker: vec![],
                processes,
            },
            agents: None,
            permissions: None,
        }
    }

    #[tokio::test]
    async fn runs_process_and_captures_logs() {
        let cfg = test_config(vec![ProcessConfig {
            id: "hello".into(),
            repository: None,
            command: "echo HELLO_MPROCS".into(),
            auto_start: false,
            dynamic_port: false,
            depends_on: vec![],
        }]);
        let orchestrator = ProcessOrchestrator::from_config(
            std::env::current_dir().unwrap(),
            &cfg,
            Arc::new(PortAllocator::default()),
        );
        orchestrator.start("hello").await.unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut saw_log = false;
        while Instant::now() < deadline {
            let snaps = orchestrator.snapshot();
            if snaps[0].logs.iter().any(|l| l.contains("HELLO_MPROCS")) {
                saw_log = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        assert!(saw_log);
    }

    #[tokio::test]
    async fn starts_and_stops_long_running_process_with_dynamic_port() {
        let cfg = test_config(vec![ProcessConfig {
            id: "worker".into(),
            repository: None,
            command: "sleep 30".into(),
            auto_start: false,
            dynamic_port: true,
            depends_on: vec![],
        }]);
        let orchestrator = ProcessOrchestrator::from_config(
            std::env::current_dir().unwrap(),
            &cfg,
            Arc::new(PortAllocator::new(29200, 29210)),
        );

        orchestrator.start("worker").await.unwrap();
        let snap = &orchestrator.snapshot()[0];
        assert!(matches!(
            snap.status,
            ProcessStatus::Running {
                port: Some(29200),
                ..
            }
        ));

        orchestrator.stop("worker").await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut stopped = false;
        while Instant::now() < deadline {
            if matches!(orchestrator.snapshot()[0].status, ProcessStatus::Stopped) {
                stopped = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        assert!(stopped);
    }

    #[tokio::test]
    async fn starts_auto_processes_in_dependency_order() {
        let cfg = test_config(vec![
            ProcessConfig {
                id: "web".into(),
                repository: None,
                command: "echo WEB".into(),
                auto_start: true,
                dynamic_port: false,
                depends_on: vec!["api".into()],
            },
            ProcessConfig {
                id: "api".into(),
                repository: None,
                command: "echo API".into(),
                auto_start: true,
                dynamic_port: false,
                depends_on: vec![],
            },
            ProcessConfig {
                id: "manual".into(),
                repository: None,
                command: "echo MANUAL".into(),
                auto_start: false,
                dynamic_port: false,
                depends_on: vec![],
            },
        ]);
        let orchestrator = ProcessOrchestrator::from_config(
            std::env::current_dir().unwrap(),
            &cfg,
            Arc::new(PortAllocator::default()),
        );

        assert_eq!(orchestrator.topological_auto_order(), vec!["api", "web"]);
        orchestrator.start_auto_processes().await.unwrap();
        tokio::time::sleep(Duration::from_millis(120)).await;

        let snaps = orchestrator.snapshot();
        let manual = snaps.iter().find(|s| s.id == "manual").unwrap();
        assert_eq!(manual.status, ProcessStatus::Stopped);
    }
}
