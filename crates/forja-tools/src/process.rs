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

const MAX_PROCESS_LOGS: usize = 5000;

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
    pub log_revision: u64,
}

struct ManagedProcess {
    config: ProcessConfig,
    cwd: PathBuf,
    status: ProcessStatus,
    logs: VecDeque<String>,
    log_revision: u64,
    stop_tx: Option<oneshot::Sender<()>>,
    assigned_port: Option<u16>,
}

struct OrchestratorInner {
    order: Vec<String>,
    processes: HashMap<String, ManagedProcess>,
}

/// Orquestador de procesos por workspace estilo `mprocs`.
pub struct ProcessOrchestrator {
    inner: Arc<RwLock<OrchestratorInner>>,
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
                    log_revision: 0,
                    stop_tx: None,
                    assigned_port: None,
                },
            );
        }

        Self {
            inner: Arc::new(RwLock::new(OrchestratorInner { order, processes })),
            port_allocator,
            revision: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Crea un orquestador vacío sin procesos configurados.
    pub fn empty(_workspace_root: PathBuf, port_allocator: Arc<PortAllocator>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(OrchestratorInner {
                order: Vec::new(),
                processes: HashMap::new(),
            })),
            port_allocator,
            revision: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Agrega dinámicamente un proceso al orquestador.
    pub fn add_process(&self, mut config: ProcessConfig, cwd: PathBuf) -> anyhow::Result<()> {
        config.id = config.id.trim().to_string();
        config.command = config.command.trim().to_string();
        if config.id.is_empty() {
            anyhow::bail!("El nombre del proceso no puede estar vacío");
        }
        if config.command.is_empty() {
            anyhow::bail!("El comando del proceso no puede estar vacío");
        }

        let mut guard = self
            .inner
            .write()
            .expect("mutex ProcessOrchestrator envenenado");
        if guard.processes.contains_key(&config.id) {
            anyhow::bail!("Ya existe un proceso con el nombre '{}'", config.id);
        }

        let id = config.id.clone();
        guard.order.push(id.clone());
        guard.processes.insert(
            id,
            ManagedProcess {
                config,
                cwd,
                status: ProcessStatus::Stopped,
                logs: VecDeque::new(),
                log_revision: 0,
                stop_tx: None,
                assigned_port: None,
            },
        );
        self.revision.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Inicia el proceso indicado, asignando `$FORJA_PORT` si `dynamic_port` está activo.
    pub async fn start(&self, id: &str) -> anyhow::Result<()> {
        let (command_str, cwd, dynamic_port) = {
            let mut guard = self
                .inner
                .write()
                .expect("mutex ProcessOrchestrator envenenado");
            let proc = guard
                .processes
                .get_mut(id)
                .ok_or_else(|| anyhow::anyhow!("Proceso '{}' no encontrado", id))?;

            if matches!(proc.status, ProcessStatus::Running { .. }) {
                return Ok(());
            }

            proc.logs.clear();
            proc.log_revision += 1;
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
            .env("FORCE_COLOR", "1")
            .env("CLICOLOR_FORCE", "1")
            .env("TERM", "xterm-256color")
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
                let mut guard = self
                    .inner
                    .write()
                    .expect("mutex ProcessOrchestrator envenenado");
                if let Some(proc) = guard.processes.get_mut(id) {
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
            let mut guard = self
                .inner
                .write()
                .expect("mutex ProcessOrchestrator envenenado");
            if let Some(proc) = guard.processes.get_mut(id) {
                proc.assigned_port = assigned_port;
                proc.stop_tx = Some(stop_tx);
                proc.status = ProcessStatus::Running {
                    pid,
                    port: assigned_port,
                };
                push_log(
                    &mut proc.logs,
                    &mut proc.log_revision,
                    format!(
                        "[forja] iniciado '{}' (pid={:?}, port={:?})",
                        id, pid, assigned_port
                    ),
                );
            }
            self.revision.fetch_add(1, Ordering::Relaxed);
        }

        if let Some(out) = stdout {
            let inner = Arc::clone(&self.inner);
            let rev = Arc::clone(&self.revision);
            let proc_id = id.to_string();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = inner.write().expect("mutex ProcessOrchestrator envenenado");
                    if let Some(proc) = guard.processes.get_mut(&proc_id) {
                        push_log(&mut proc.logs, &mut proc.log_revision, line);
                        rev.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }

        if let Some(err) = stderr {
            let inner = Arc::clone(&self.inner);
            let rev = Arc::clone(&self.revision);
            let proc_id = id.to_string();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = inner.write().expect("mutex ProcessOrchestrator envenenado");
                    if let Some(proc) = guard.processes.get_mut(&proc_id) {
                        push_log(&mut proc.logs, &mut proc.log_revision, format!("[stderr] {line}"));
                        rev.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }

        let inner = Arc::clone(&self.inner);
        let rev = Arc::clone(&self.revision);
        let allocator = Arc::clone(&self.port_allocator);
        let proc_id = id.to_string();

        tokio::spawn(async move {
            let final_status = tokio::select! {
                _ = &mut stop_rx => {
                    if let Some(pid) = pid {
                        terminate_process_tree_graceful(pid);
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_millis(250),
                            child.wait(),
                        )
                        .await;
                        kill_process_tree_force(pid);
                    }
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    ProcessStatus::Stopped
                }
                status = child.wait() => {
                    match status {
                        Ok(s) if s.code() == Some(0) => ProcessStatus::Stopped,
                        Ok(s) => ProcessStatus::Exited { code: s.code() },
                        Err(e) => ProcessStatus::Failed { error: e.to_string() },
                    }
                }
            };

            if let Some(port) = assigned_port {
                allocator.release(port);
            }

            let mut guard = inner.write().expect("mutex ProcessOrchestrator envenenado");
            if let Some(proc) = guard.processes.get_mut(&proc_id) {
                proc.stop_tx = None;
                proc.assigned_port = None;
                proc.status = final_status.clone();
                push_log(&mut proc.logs, &mut proc.log_revision, format!("[forja] estado: {final_status:?}"));
                rev.fetch_add(1, Ordering::Relaxed);
            }
        });

        Ok(())
    }

    /// Detiene un proceso en ejecución y libera su puerto asignado.
    pub async fn stop(&self, id: &str) -> anyhow::Result<()> {
        let tx = {
            let mut guard = self
                .inner
                .write()
                .expect("mutex ProcessOrchestrator envenenado");
            let proc = guard
                .processes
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

    /// Detiene de forma síncrona todos los procesos en ejecución y sus árboles de hijos.
    pub fn stop_all_sync(&self) {
        let mut pids = Vec::new();
        let mut txs = Vec::new();
        {
            let mut guard = self
                .inner
                .write()
                .expect("mutex ProcessOrchestrator envenenado");
            for proc in guard.processes.values_mut() {
                if let ProcessStatus::Running { pid: Some(pid), .. } = proc.status {
                    pids.push(pid);
                }
                if let Some(port) = proc.assigned_port.take() {
                    self.port_allocator.release(port);
                }
                if let Some(tx) = proc.stop_tx.take() {
                    txs.push(tx);
                }
                if matches!(proc.status, ProcessStatus::Running { .. }) {
                    proc.status = ProcessStatus::Stopped;
                    push_log(
                        &mut proc.logs,
                        &mut proc.log_revision,
                        "[forja] detenido al cerrar".into(),
                    );
                }
            }
            if !pids.is_empty() || !txs.is_empty() {
                self.revision.fetch_add(1, Ordering::Relaxed);
            }
        }

        for tx in txs {
            let _ = tx.send(());
        }
        for &pid in &pids {
            terminate_process_tree_graceful(pid);
        }
        if !pids.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(100));
            for &pid in &pids {
                kill_process_tree_force(pid);
            }
        }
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
        let guard = self
            .inner
            .read()
            .expect("mutex ProcessOrchestrator envenenado");
        guard
            .order
            .iter()
            .filter_map(|id| guard.processes.get(id))
            .map(|proc| ProcessSnapshot {
                id: proc.config.id.clone(),
                command: proc.config.command.clone(),
                auto_start: proc.config.auto_start,
                dynamic_port: proc.config.dynamic_port,
                depends_on: proc.config.depends_on.clone(),
                status: proc.status.clone(),
                logs: proc.logs.iter().cloned().collect(),
                log_revision: proc.log_revision,
            })
            .collect()
    }

    fn topological_auto_order(&self) -> Vec<String> {
        let guard = self
            .inner
            .read()
            .expect("mutex ProcessOrchestrator envenenado");
        let mut visited = HashSet::new();
        let mut result = Vec::new();

        fn visit(
            id: &str,
            processes: &HashMap<String, ManagedProcess>,
            visited: &mut HashSet<String>,
            result: &mut Vec<String>,
        ) {
            if visited.contains(id) {
                return;
            }
            visited.insert(id.to_string());
            if let Some(proc) = processes.get(id) {
                for dep in &proc.config.depends_on {
                    if processes.contains_key(dep) {
                        visit(dep, processes, visited, result);
                    }
                }
                if proc.config.auto_start {
                    result.push(id.to_string());
                }
            }
        }

        for id in &guard.order {
            if let Some(proc) = guard.processes.get(id)
                && proc.config.auto_start
            {
                visit(id, &guard.processes, &mut visited, &mut result);
            }
        }
        result
    }
}

impl Drop for ProcessOrchestrator {
    fn drop(&mut self) {
        self.stop_all_sync();
    }
}

fn push_log(logs: &mut VecDeque<String>, log_revision: &mut u64, line: String) {
    logs.push_back(line);
    while logs.len() > MAX_PROCESS_LOGS {
        logs.pop_front();
    }
    *log_revision += 1;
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
        cmd.process_group(0);
        cmd
    }
}

#[cfg(unix)]
fn collect_descendant_pids(root_pid: u32) -> Vec<u32> {
    let mut visited = std::collections::HashSet::new();
    let mut queue = VecDeque::new();
    let mut descendants = Vec::new();
    visited.insert(root_pid);
    queue.push_back(root_pid);

    while let Some(parent) = queue.pop_front() {
        let Ok(out) = std::process::Command::new("pgrep")
            .args(["-P", &parent.to_string()])
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Ok(child_pid) = line.trim().parse::<u32>()
                && visited.insert(child_pid)
            {
                descendants.push(child_pid);
                queue.push_back(child_pid);
            }
        }
    }
    descendants
}

fn terminate_process_tree_graceful(pid: u32) {
    #[cfg(unix)]
    {
        let descendants = collect_descendant_pids(pid);
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        for child_pid in descendants.into_iter().rev() {
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &child_pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn kill_process_tree_force(pid: u32) {
    #[cfg(unix)]
    {
        let descendants = collect_descendant_pids(pid);
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        for child_pid in descendants.into_iter().rev() {
            let _ = std::process::Command::new("kill")
                .args(["-KILL", &child_pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(windows)]
    {
        terminate_process_tree_graceful(pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_core::config::{RepositoryConfig, RestClientConfig, ServicesConfig};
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
            rest_client: RestClientConfig::default(),
            databases: Vec::new(),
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

    #[test]
    fn empty_orchestrator_supports_adding_processes_and_rejects_duplicates() {
        let cwd = std::env::current_dir().unwrap();
        let orchestrator = ProcessOrchestrator::empty(cwd.clone(), Arc::new(PortAllocator::default()));
        assert!(orchestrator.snapshot().is_empty());

        let proc_cfg = ProcessConfig {
            id: "api-server".into(),
            repository: None,
            command: "cargo run".into(),
            auto_start: true,
            dynamic_port: false,
            depends_on: vec![],
        };
        orchestrator.add_process(proc_cfg.clone(), cwd.clone()).unwrap();

        let snaps = orchestrator.snapshot();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].id, "api-server");
        assert_eq!(snaps[0].command, "cargo run");
        assert!(snaps[0].auto_start);

        let dup_err = orchestrator.add_process(proc_cfg, cwd);
        assert!(dup_err.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_kills_grandchild_process_in_process_group() {
        let cwd = std::env::current_dir().unwrap();
        let orchestrator = ProcessOrchestrator::empty(cwd.clone(), Arc::new(PortAllocator::default()));
        let proc_cfg = ProcessConfig {
            id: "tree-test".into(),
            repository: None,
            command: "sleep 30 & echo GRANDCHILD:$!; wait".into(),
            auto_start: false,
            dynamic_port: false,
            depends_on: vec![],
        };
        orchestrator.add_process(proc_cfg, cwd).unwrap();
        orchestrator.start("tree-test").await.unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut grandchild_pid: Option<u32> = None;
        while Instant::now() < deadline {
            let snaps = orchestrator.snapshot();
            if let Some(line) = snaps[0].logs.iter().find(|l| l.starts_with("GRANDCHILD:"))
                && let Ok(pid) = line.trim_start_matches("GRANDCHILD:").trim().parse::<u32>()
            {
                grandchild_pid = Some(pid);
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        let child_pid = grandchild_pid.expect("no se capturó PID del proceso hijo");

        orchestrator.stop("tree-test").await.unwrap();

        let stop_deadline = Instant::now() + Duration::from_secs(3);
        let mut child_dead = false;
        while Instant::now() < stop_deadline {
            let alive = std::process::Command::new("kill")
                .args(["-0", &child_pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !alive {
                child_dead = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(child_dead, "el proceso hijo {child_pid} siguió vivo tras stop()");
    }
}
