use forja_tools::{
    HttpMethod, RestBodyKind, RestFormField, RestGroup, RestHeader, RestRequestSpec, RestResponse,
};
use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::{App, AppContext, Entity, ScrollHandle, Subscription, Window};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestRequestTab {
    Body,
    Headers,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RestResponseTab {
    Body,
    Headers,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum RestSidebarMode {
    #[default]
    Requests,
    History,
    Variables,
}

impl RestSidebarMode {
    pub const ALL: [RestSidebarMode; 3] = [
        RestSidebarMode::Requests,
        RestSidebarMode::History,
        RestSidebarMode::Variables,
    ];

    pub fn label(self, is_es: bool) -> &'static str {
        match (self, is_es) {
            (Self::Requests, true) => "Consultas",
            (Self::Requests, false) => "Requests",
            (Self::History, true) => "Historial",
            (Self::History, false) => "History",
            (Self::Variables, _) => "Variables",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestEditTarget {
    Group(String),
    Request(String),
    VariableStore(String),
}

#[derive(Clone)]
pub struct RestHistoryEntry {
    pub id: String,
    pub request: RestRequestSpec,
    pub response: Option<Result<RestResponse, String>>,
    pub status_code: Option<u16>,
    pub elapsed_ms: Option<u64>,
    pub executed_at: String,
}

pub struct RestVariableRowState {
    pub id: String,
    pub enabled: bool,
    pub key_input: Entity<InputState>,
    pub value_input: Entity<InputState>,
    pub key_change_subscription: Option<Subscription>,
    pub value_change_subscription: Option<Subscription>,
}

impl RestVariableRowState {
    pub fn new(
        id: String,
        key: String,
        value: String,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("access_token");
            st.set_value(key, window, cx);
            st
        });
        let value_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("value");
            st.set_value(value, window, cx);
            st
        });
        Self {
            id,
            enabled,
            key_input,
            value_input,
            key_change_subscription: None,
            value_change_subscription: None,
        }
    }
}

pub struct RestVariableStoreState {
    pub id: String,
    pub name: String,
    pub is_active: bool,
    pub variables: Vec<RestVariableRowState>,
}

impl RestVariableStoreState {
    pub fn add_variable_row(&mut self, window: &mut Window, cx: &mut App) {
        self.variables.push(RestVariableRowState::new(
            Uuid::new_v4().to_string(),
            String::new(),
            String::new(),
            true,
            window,
            cx,
        ));
    }

    pub fn remove_variable_row(&mut self, row_id: &str) {
        self.variables.retain(|r| r.id != row_id);
    }
}

pub struct RestInlineEdit {
    pub target: RestEditTarget,
    pub input: Entity<InputState>,
    pub previous_name: String,
    pub is_new: bool,
    pub _subscription: Subscription,
}

/// Fila editable de una cabecera HTTP con checkbox para activar o desactivar.
pub struct RestHeaderRowState {
    pub id: String,
    pub enabled: bool,
    pub key_input: Entity<InputState>,
    pub value_input: Entity<InputState>,
}

impl RestHeaderRowState {
    pub fn new(
        key: String,
        value: String,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Header Name");
            st.set_value(key, window, cx);
            st
        });
        let value_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Header Value");
            st.set_value(value, window, cx);
            st
        });
        Self {
            id: Uuid::new_v4().to_string(),
            enabled,
            key_input,
            value_input,
        }
    }
}

/// Fila editable de un campo `form-urlencoded` o `multipart/form-data`.
pub struct RestFormFieldRowState {
    pub id: String,
    pub enabled: bool,
    pub is_file: bool,
    pub key_input: Entity<InputState>,
    pub value_input: Entity<InputState>,
}

impl RestFormFieldRowState {
    pub fn new(
        key: String,
        value: String,
        is_file: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Field");
            st.set_value(key, window, cx);
            st
        });
        let value_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Value");
            st.set_value(value, window, cx);
            st
        });
        Self {
            id: Uuid::new_v4().to_string(),
            enabled,
            is_file,
            key_input,
            value_input,
        }
    }
}

fn body_editor_language_and_placeholder(kind: RestBodyKind) -> (&'static str, &'static str) {
    match kind {
        RestBodyKind::Json => ("json", "{ \"key\": \"value\" }"),
        RestBodyKind::Xml => ("html", "<root><item>value</item></root>"),
        _ => ("plain", "Plain text..."),
    }
}

fn create_body_editor(
    kind: RestBodyKind,
    value: String,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    let (language, placeholder) = body_editor_language_and_placeholder(kind);
    cx.new(|cx| {
        let mut st = EditorState::new(window, cx)
            .language(language)
            .placeholder(placeholder);
        st.set_value(value, window, cx);
        st
    })
}

/// Estado interactivo independiente para una consulta abierta en pestaña.
pub struct RestTabSession {
    pub request_id: String,
    pub method: HttpMethod,
    pub url_input: Entity<InputState>,
    pub headers: Vec<RestHeaderRowState>,
    pub body_kind: RestBodyKind,
    pub body_input: Entity<EditorState>,
    pub form_fields: Vec<RestFormFieldRowState>,
    pub binary_file_path: Option<String>,
    pub request_tab: RestRequestTab,
    pub response_tab: RestResponseTab,
    pub in_flight: Arc<AtomicBool>,
    pub last_response: Arc<Mutex<Option<Result<RestResponse, String>>>>,
    pub response_revision: Arc<AtomicU64>,
    pub response_editor: Entity<EditorState>,
    pub synced_response_revision: u64,
    pub synced_response_tab: RestResponseTab,
    pub url_submit_subscription: Option<Subscription>,
}

impl RestTabSession {
    pub fn from_spec(spec: &RestRequestSpec, window: &mut Window, cx: &mut App) -> Self {
        Self::from_spec_and_response(spec, None, window, cx)
    }

    pub fn from_spec_and_response(
        spec: &RestRequestSpec,
        response: Option<Result<RestResponse, String>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let url_val = spec.url.clone();
        let headers: Vec<RestHeaderRowState> = spec
            .headers
            .iter()
            .map(|h| RestHeaderRowState::new(h.key.clone(), h.value.clone(), h.enabled, window, cx))
            .collect();
        let form_fields: Vec<RestFormFieldRowState> = spec
            .form_fields
            .iter()
            .map(|f| {
                RestFormFieldRowState::new(
                    f.key.clone(),
                    f.value.clone(),
                    f.is_file,
                    f.enabled,
                    window,
                    cx,
                )
            })
            .collect();
        let body_val = spec.body.clone();

        let url_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("https://api.example.com/v1/...");
            st.set_value(url_val, window, cx);
            st
        });
        let body_input = create_body_editor(spec.body_kind, body_val, window, cx);
        let response_editor = cx.new(|cx| EditorState::new(window, cx).language("plain"));

        Self {
            request_id: spec.id.clone(),
            method: spec.method,
            url_input,
            headers,
            body_kind: spec.body_kind,
            body_input,
            form_fields,
            binary_file_path: spec.binary_file_path.clone(),
            request_tab: RestRequestTab::Body,
            response_tab: RestResponseTab::Body,
            in_flight: Arc::new(AtomicBool::new(false)),
            last_response: Arc::new(Mutex::new(response)),
            response_revision: Arc::new(AtomicU64::new(0)),
            response_editor,
            synced_response_revision: u64::MAX,
            synced_response_tab: RestResponseTab::Body,
            url_submit_subscription: None,
        }
    }

    pub fn sync_response_editor(&mut self, is_es: bool, window: &mut Window, cx: &mut App) {
        let rev = self.response_revision.load(Ordering::Relaxed);
        if rev == self.synced_response_revision && self.response_tab == self.synced_response_tab {
            return;
        }
        let snapshot = self
            .last_response
            .lock()
            .expect("mutex rest last_response envenenado")
            .clone();
        let (text, language) = match snapshot {
            None => (
                if is_es {
                    "Pulsa Send para ejecutar la petición HTTP.".to_string()
                } else {
                    "Press Send to execute the HTTP request.".to_string()
                },
                "plain",
            ),
            Some(Err(err)) => (err, "plain"),
            Some(Ok(resp)) => match self.response_tab {
                RestResponseTab::Headers => {
                    let hdrs = resp
                        .headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    (hdrs, "plain")
                }
                RestResponseTab::Body => {
                    let ct_is_json = resp
                        .headers
                        .iter()
                        .any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.to_ascii_lowercase().contains("json"));
                    let trimmed = resp.body.trim();
                    match serde_json::from_str::<serde_json::Value>(trimmed) {
                        Ok(val) => {
                            let pretty =
                                serde_json::to_string_pretty(&val).unwrap_or_else(|_| resp.body);
                            (pretty, "json")
                        }
                        Err(_) if ct_is_json => (resp.body, "json"),
                        Err(_) => (resp.body, "plain"),
                    }
                }
            },
        };
        self.response_editor = cx.new(|cx| {
            let mut st = EditorState::new(window, cx).language(language);
            st.set_value(text, window, cx);
            st
        });
        self.synced_response_revision = rev;
        self.synced_response_tab = self.response_tab;
    }

    pub fn set_body_kind(&mut self, kind: RestBodyKind, window: &mut Window, cx: &mut App) {
        if self.body_kind == kind {
            return;
        }
        let current_text = self.body_input.read(cx).value().to_string();
        self.body_kind = kind;
        self.body_input = create_body_editor(kind, current_text, window, cx);
    }

    pub fn add_form_field_row(&mut self, is_file: bool, window: &mut Window, cx: &mut App) {
        self.form_fields.push(RestFormFieldRowState::new(
            String::new(),
            String::new(),
            is_file,
            true,
            window,
            cx,
        ));
    }

    pub fn remove_form_field_row(&mut self, row_id: &str) {
        self.form_fields.retain(|r| r.id != row_id);
    }

    pub fn add_header_row(&mut self, window: &mut Window, cx: &mut App) {
        self.headers.push(RestHeaderRowState::new(
            String::new(),
            String::new(),
            true,
            window,
            cx,
        ));
    }

    pub fn remove_header_row(&mut self, row_id: &str) {
        self.headers.retain(|r| r.id != row_id);
    }

    pub fn to_spec(&self, group_id: Option<String>, name: String, cx: &App) -> RestRequestSpec {
        let url = self.url_input.read(cx).value().to_string();
        let headers: Vec<RestHeader> = self
            .headers
            .iter()
            .filter_map(|row| {
                let key = row.key_input.read(cx).value().trim().to_string();
                let value = row.value_input.read(cx).value().trim().to_string();
                if key.is_empty() && value.is_empty() {
                    return None;
                }
                Some(RestHeader {
                    key,
                    value,
                    enabled: row.enabled,
                })
            })
            .collect();
        let form_fields: Vec<RestFormField> = self
            .form_fields
            .iter()
            .filter_map(|row| {
                let key = row.key_input.read(cx).value().trim().to_string();
                let value = row.value_input.read(cx).value().trim().to_string();
                if key.is_empty() && value.is_empty() {
                    return None;
                }
                Some(RestFormField {
                    key,
                    value,
                    is_file: row.is_file,
                    enabled: row.enabled,
                })
            })
            .collect();
        let body = self.body_input.read(cx).value().to_string();
        RestRequestSpec {
            id: self.request_id.clone(),
            group_id,
            name: if name.trim().is_empty() {
                "Untitled".into()
            } else {
                name
            },
            method: self.method,
            url,
            headers,
            body_kind: self.body_kind,
            body,
            form_fields,
            binary_file_path: self.binary_file_path.clone(),
        }
    }
}

/// Estado interactivo de una pestaña de Cliente REST/HTTP dentro de una celda del grid.
pub struct RestClientState {
    pub sidebar_mode: RestSidebarMode,
    pub groups: Vec<RestGroup>,
    pub requests: Vec<RestRequestSpec>,
    pub expanded_groups: HashSet<String>,
    pub open_tabs: Vec<RestTabSession>,
    pub active_tab_id: Option<String>,
    pub selected_group_id: Option<String>,
    pub selected_tree_item: Option<RestEditTarget>,
    pub editing_item: Option<RestInlineEdit>,
    pub history: Arc<Mutex<Vec<RestHistoryEntry>>>,
    pub selected_history_id: Option<String>,
    pub history_session: Option<RestTabSession>,
    pub variable_stores: Vec<RestVariableStoreState>,
    pub selected_variable_store_id: Option<String>,
    pub sidebar_scroll_handle: ScrollHandle,
}

impl RestClientState {
    pub fn new(
        groups: Vec<RestGroup>,
        saved: Vec<RestRequestSpec>,
        saved_expanded_groups: Option<HashSet<String>>,
        saved_open_tabs: Option<(Vec<String>, Option<String>)>,
        history: Vec<RestHistoryEntry>,
        variable_stores: Vec<RestVariableStoreState>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let expanded_groups: HashSet<String> = match saved_expanded_groups {
            Some(saved_set) => groups
                .iter()
                .filter(|g| saved_set.contains(&g.id))
                .map(|g| g.id.clone())
                .collect(),
            None => groups.iter().map(|g| g.id.clone()).collect(),
        };
        let (open_tabs, active_tab_id, selected_group_id, selected_tree_item) =
            match saved_open_tabs {
                Some((open_ids, saved_active_id)) => {
                    let mut seen = HashSet::new();
                    let mut tabs = Vec::new();
                    for id in open_ids {
                        if seen.insert(id.clone())
                            && let Some(req) = saved.iter().find(|r| r.id == id)
                        {
                            tabs.push(RestTabSession::from_spec(req, window, cx));
                        }
                    }
                    let active_id = saved_active_id
                        .filter(|id| tabs.iter().any(|t| &t.request_id == id))
                        .or_else(|| tabs.first().map(|t| t.request_id.clone()));
                    let sel_group = active_id.as_deref().and_then(|aid| {
                        saved
                            .iter()
                            .find(|r| r.id == aid)
                            .and_then(|r| r.group_id.clone())
                    });
                    let sel_tree = active_id
                        .as_ref()
                        .map(|aid| RestEditTarget::Request(aid.clone()));
                    (tabs, active_id, sel_group, sel_tree)
                }
                None => match saved.first() {
                    Some(first) => (
                        vec![RestTabSession::from_spec(first, window, cx)],
                        Some(first.id.clone()),
                        first.group_id.clone(),
                        Some(RestEditTarget::Request(first.id.clone())),
                    ),
                    None => (Vec::new(), None, None, None),
                },
            };
        let selected_variable_store_id = variable_stores.first().map(|s| s.id.clone());

        Self {
            sidebar_mode: RestSidebarMode::Requests,
            groups,
            requests: saved,
            expanded_groups,
            open_tabs,
            active_tab_id,
            selected_group_id,
            selected_tree_item,
            editing_item: None,
            history: Arc::new(Mutex::new(history)),
            selected_history_id: None,
            history_session: None,
            variable_stores,
            selected_variable_store_id,
            sidebar_scroll_handle: ScrollHandle::new(),
        }
    }

    pub fn select_history_entry(
        &mut self,
        entry: &RestHistoryEntry,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.selected_history_id = Some(entry.id.clone());
        self.history_session = Some(RestTabSession::from_spec_and_response(
            &entry.request,
            entry.response.clone(),
            window,
            cx,
        ));
    }

    pub fn collect_active_env_vars(&self, cx: &App) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for store in &self.variable_stores {
            if !store.is_active {
                continue;
            }
            for row in &store.variables {
                if !row.enabled {
                    continue;
                }
                let key = row.key_input.read(cx).value().trim().to_string();
                if key.is_empty() {
                    continue;
                }
                let val = row.value_input.read(cx).value().to_string();
                out.insert(key, val);
            }
        }
        out
    }

    pub fn active_tab(&self) -> Option<&RestTabSession> {
        let active_id = self.active_tab_id.as_deref()?;
        self.open_tabs.iter().find(|t| t.request_id == active_id)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut RestTabSession> {
        let active_id = self.active_tab_id.as_deref()?;
        self.open_tabs
            .iter_mut()
            .find(|t| t.request_id == active_id)
    }

    pub fn current_session(&self) -> Option<&RestTabSession> {
        if self.sidebar_mode == RestSidebarMode::History {
            self.history_session.as_ref()
        } else {
            self.active_tab()
        }
    }

    pub fn current_session_mut(&mut self) -> Option<&mut RestTabSession> {
        if self.sidebar_mode == RestSidebarMode::History {
            self.history_session.as_mut()
        } else {
            self.active_tab_mut()
        }
    }

    pub fn open_or_focus_tab(&mut self, req_id: &str, window: &mut Window, cx: &mut App) {
        let Some(req) = self.requests.iter().find(|r| r.id == req_id).cloned() else {
            return;
        };
        if !self.open_tabs.iter().any(|t| t.request_id == req_id) {
            self.open_tabs
                .push(RestTabSession::from_spec(&req, window, cx));
        }
        self.active_tab_id = Some(req.id.clone());
        self.selected_group_id = req.group_id;
        self.selected_tree_item = Some(RestEditTarget::Request(req.id));
    }

    pub fn sync_tab_to_request(&mut self, req_id: &str, cx: &App) -> Option<RestRequestSpec> {
        let (group_id, existing_name) = self
            .requests
            .iter()
            .find(|r| r.id == req_id)
            .map(|r| (r.group_id.clone(), r.name.clone()))?;
        let spec = self
            .open_tabs
            .iter()
            .find(|t| t.request_id == req_id)?
            .to_spec(group_id, existing_name, cx);
        let slot = self.requests.iter_mut().find(|r| r.id == req_id)?;
        *slot = spec.clone();
        Some(spec)
    }

    pub fn sync_active_tab(&mut self, cx: &App) -> Option<RestRequestSpec> {
        let active_id = self.active_tab_id.clone()?;
        self.sync_tab_to_request(&active_id, cx)
    }

    pub fn close_tab(&mut self, req_id: &str, cx: &App) -> bool {
        let synced = self.sync_tab_to_request(req_id, cx).is_some();
        let Some(idx) = self.open_tabs.iter().position(|t| t.request_id == req_id) else {
            return synced;
        };
        self.open_tabs.remove(idx);
        if self.active_tab_id.as_deref() == Some(req_id) {
            if self.open_tabs.is_empty() {
                self.active_tab_id = None;
            } else {
                let next_idx = idx.min(self.open_tabs.len() - 1);
                let next_id = self.open_tabs[next_idx].request_id.clone();
                self.selected_group_id = self
                    .requests
                    .iter()
                    .find(|r| r.id == next_id)
                    .and_then(|r| r.group_id.clone());
                self.active_tab_id = Some(next_id);
            }
        }
        synced
    }

    pub fn remove_request_tabs(&mut self, removed_ids: &[String]) {
        if removed_ids.is_empty() {
            return;
        }
        self.open_tabs
            .retain(|t| !removed_ids.iter().any(|id| id == &t.request_id));
        let active_missing = self
            .active_tab_id
            .as_deref()
            .is_some_and(|id| !self.open_tabs.iter().any(|t| t.request_id == id));
        if active_missing {
            if let Some(first) = self.open_tabs.first() {
                let next_id = first.request_id.clone();
                self.selected_group_id = self
                    .requests
                    .iter()
                    .find(|r| r.id == next_id)
                    .and_then(|r| r.group_id.clone());
                self.active_tab_id = Some(next_id);
            } else {
                self.active_tab_id = None;
            }
        }
    }
}
