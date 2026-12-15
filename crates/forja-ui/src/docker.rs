use forja_tools::{DockerSnapshot, container_logs, inspect_docker};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DockerPanelTab {
    Containers,
    Images,
}

/// Estado local del gestor de contenedores e imágenes Docker en una celda del grid.
pub struct DockerPanelState {
    pub active_tab: DockerPanelTab,
    pub snapshot: DockerSnapshot,
    pub selected_container_id: Option<String>,
    pub selected_logs: String,
    pub last_error: Option<String>,
}

impl DockerPanelState {
    pub fn new() -> Self {
        let snapshot = inspect_docker();
        let selected_container_id = snapshot.containers.first().map(|c| c.id.clone());
        let selected_logs = selected_container_id
            .as_deref()
            .and_then(|id| container_logs(id, 120).ok())
            .unwrap_or_default();
        Self {
            active_tab: DockerPanelTab::Containers,
            snapshot,
            selected_container_id,
            selected_logs,
            last_error: None,
        }
    }

    pub fn refresh(&mut self) {
        self.snapshot = inspect_docker();
        if self
            .selected_container_id
            .as_ref()
            .is_none_or(|id| !self.snapshot.containers.iter().any(|c| &c.id == id))
        {
            self.selected_container_id = self.snapshot.containers.first().map(|c| c.id.clone());
        }
        if let Some(id) = self.selected_container_id.as_deref() {
            match container_logs(id, 120) {
                Ok(logs) => {
                    self.selected_logs = logs;
                    self.last_error = None;
                }
                Err(err) => {
                    self.selected_logs.clear();
                    self.last_error = Some(err.to_string());
                }
            }
        } else {
            self.selected_logs.clear();
        }
    }
}
