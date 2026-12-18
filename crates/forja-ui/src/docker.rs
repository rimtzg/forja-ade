use forja_core::config::{DockerServiceConfig, WorkspaceConfig};
use forja_tools::{DockerContainer, DockerSnapshot, container_logs, inspect_docker};
use gpui_kit::{ScrollHandle, px};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn load_configured_services(path: Option<&PathBuf>) -> Vec<DockerServiceConfig> {
    path.and_then(|p| WorkspaceConfig::load_from_file(p).ok())
        .map(|cfg| cfg.services.docker)
        .unwrap_or_default()
}

fn matches_container_id(candidate: &str, stored: &str) -> bool {
    !candidate.is_empty()
        && !stored.is_empty()
        && (candidate == stored
            || candidate.starts_with(stored)
            || stored.starts_with(candidate))
}

/// Estado local del gestor de servicios y contenedores Docker en una celda del grid.
pub struct DockerPanelState {
    pub workspace_id: String,
    pub workspace_config_path: Option<PathBuf>,
    pub configured_services: Vec<DockerServiceConfig>,
    pub busy_services: HashSet<String>,
    pub app_started_ids: Arc<Mutex<HashSet<String>>>,
    pub snapshot: DockerSnapshot,
    pub selected_container_id: Option<String>,
    pub selected_logs: String,
    pub last_error: Option<String>,
    pub logs_scroll: ScrollHandle,
    pub auto_refresh_logs: bool,
    pub pending_scroll_to_bottom: bool,
    pub starting_daemon: bool,
}

impl DockerPanelState {
    pub fn new(
        workspace_id: String,
        workspace_config_path: Option<PathBuf>,
        app_started_ids: Arc<Mutex<HashSet<String>>>,
    ) -> Self {
        let configured_services = load_configured_services(workspace_config_path.as_ref());
        let snapshot = inspect_docker();
        let selected_container_id = {
            let started = app_started_ids
                .lock()
                .expect("mutex app_started_docker_ids envenenado");
            snapshot
                .containers
                .iter()
                .find(|c| {
                    let is_ours = started.iter().any(|id| matches_container_id(&c.id, id))
                        || (c.managed_by_app
                            && c.workspace_id
                                .as_deref()
                                .is_none_or(|ws| ws == workspace_id));
                    is_ours && c.state.eq_ignore_ascii_case("running")
                })
                .map(|c| c.id.clone())
        };
        let selected_logs = selected_container_id
            .as_deref()
            .and_then(|id| container_logs(id, 120).ok())
            .unwrap_or_default();
        Self {
            workspace_id,
            workspace_config_path,
            configured_services,
            busy_services: HashSet::new(),
            app_started_ids,
            snapshot,
            selected_container_id,
            selected_logs,
            last_error: None,
            logs_scroll: ScrollHandle::new(),
            auto_refresh_logs: true,
            pending_scroll_to_bottom: true,
            starting_daemon: false,
        }
    }

    pub fn record_started_container(&self, container_id: &str) {
        let id = container_id.trim();
        if !id.is_empty() {
            self.app_started_ids
                .lock()
                .expect("mutex app_started_docker_ids envenenado")
                .insert(id.to_string());
        }
    }

    pub fn remove_started_container(&self, container_id: &str) {
        let id = container_id.trim();
        if !id.is_empty() {
            self.app_started_ids
                .lock()
                .expect("mutex app_started_docker_ids envenenado")
                .retain(|stored| !matches_container_id(stored, id));
        }
    }

    pub fn is_app_container(&self, c: &DockerContainer) -> bool {
        let matched_id = self
            .app_started_ids
            .lock()
            .expect("mutex app_started_docker_ids envenenado")
            .iter()
            .any(|id| matches_container_id(&c.id, id));
        matched_id
            || (c.managed_by_app
                && c.workspace_id
                    .as_deref()
                    .is_none_or(|ws| ws == self.workspace_id))
    }

    pub fn app_running_containers(&self) -> Vec<DockerContainer> {
        self.snapshot
            .containers
            .iter()
            .filter(|c| self.is_app_container(c) && c.state.eq_ignore_ascii_case("running"))
            .cloned()
            .collect()
    }

    pub fn is_logs_at_bottom(&self) -> bool {
        let max_y = self.logs_scroll.max_offset().y;
        if max_y <= px(0.0) {
            return true;
        }
        (self.logs_scroll.offset().y + max_y) <= px(24.0)
    }

    pub fn refresh(&mut self) {
        let prev_container_id = self.selected_container_id.clone();
        self.configured_services = load_configured_services(self.workspace_config_path.as_ref());
        self.snapshot = inspect_docker();
        if self
            .selected_container_id
            .as_ref()
            .is_none_or(|id| !self.snapshot.containers.iter().any(|c| &c.id == id))
        {
            self.selected_container_id = self
                .app_running_containers()
                .into_iter()
                .next()
                .map(|c| c.id);
        }
        let container_changed = prev_container_id != self.selected_container_id;
        if let Some(id) = self.selected_container_id.as_deref() {
            match container_logs(id, 120) {
                Ok(logs) => {
                    if container_changed
                        || (logs != self.selected_logs
                            && (self.pending_scroll_to_bottom || self.is_logs_at_bottom()))
                    {
                        self.pending_scroll_to_bottom = true;
                    }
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
