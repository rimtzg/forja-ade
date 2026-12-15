use forja_tools::{
    HttpMethod, RestRequestSpec, RestResponse, format_headers_text, parse_headers_text,
};
use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::{App, AppContext, Entity, Window};
use std::sync::atomic::{AtomicBool, AtomicU64};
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

/// Estado interactivo de una pestaña de Cliente REST/HTTP dentro de una celda del grid.
pub struct RestClientState {
    pub requests: Vec<RestRequestSpec>,
    pub selected_index: usize,
    pub method: HttpMethod,
    pub name_input: Entity<InputState>,
    pub url_input: Entity<InputState>,
    pub headers_input: Entity<EditorState>,
    pub body_input: Entity<EditorState>,
    pub request_tab: RestRequestTab,
    pub response_tab: RestResponseTab,
    pub in_flight: Arc<AtomicBool>,
    pub last_response: Arc<Mutex<Option<Result<RestResponse, String>>>>,
    pub response_revision: Arc<AtomicU64>,
}

impl RestClientState {
    pub fn default_request() -> RestRequestSpec {
        RestRequestSpec {
            id: Uuid::new_v4().to_string(),
            name: "Health Check".into(),
            method: HttpMethod::Get,
            url: "http://127.0.0.1:8080/health".into(),
            headers: vec![("Accept".into(), "application/json".into())],
            body: String::new(),
        }
    }

    pub fn new(mut saved: Vec<RestRequestSpec>, window: &mut Window, cx: &mut App) -> Self {
        if saved.is_empty() {
            saved.push(Self::default_request());
        }
        let first = saved[0].clone();
        let name_val = first.name.clone();
        let url_val = first.url.clone();
        let headers_val = format_headers_text(&first.headers);
        let body_val = first.body.clone();

        let name_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Request name");
            st.set_value(name_val, window, cx);
            st
        });
        let url_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("https://api.example.com/v1/...");
            st.set_value(url_val, window, cx);
            st
        });
        let headers_input = cx.new(|cx| {
            let mut st = EditorState::new(window, cx).placeholder("Key: Value");
            st.set_value(headers_val, window, cx);
            st
        });
        let body_input = cx.new(|cx| {
            let mut st = EditorState::new(window, cx).placeholder("{ \"key\": \"value\" }");
            st.set_value(body_val, window, cx);
            st
        });

        Self {
            requests: saved,
            selected_index: 0,
            method: first.method,
            name_input,
            url_input,
            headers_input,
            body_input,
            request_tab: RestRequestTab::Body,
            response_tab: RestResponseTab::Body,
            in_flight: Arc::new(AtomicBool::new(false)),
            last_response: Arc::new(Mutex::new(None)),
            response_revision: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn load_selected_into_inputs(&mut self, window: &mut Window, cx: &mut App) {
        let Some(req) = self.requests.get(self.selected_index).cloned() else {
            return;
        };
        self.method = req.method;
        let headers_text = format_headers_text(&req.headers);
        self.name_input.update(cx, |st, cx| {
            st.set_value(req.name, window, cx);
        });
        self.url_input.update(cx, |st, cx| {
            st.set_value(req.url, window, cx);
        });
        self.headers_input.update(cx, |st, cx| {
            st.set_value(headers_text, window, cx);
        });
        self.body_input.update(cx, |st, cx| {
            st.set_value(req.body, window, cx);
        });
    }

    pub fn current_spec(&self, cx: &App) -> RestRequestSpec {
        let id = self
            .requests
            .get(self.selected_index)
            .map(|r| r.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let name = self.name_input.read(cx).value().to_string();
        let url = self.url_input.read(cx).value().to_string();
        let headers = parse_headers_text(&self.headers_input.read(cx).value());
        let body = self.body_input.read(cx).value().to_string();
        RestRequestSpec {
            id,
            name: if name.trim().is_empty() {
                "Untitled".into()
            } else {
                name
            },
            method: self.method,
            url,
            headers,
            body,
        }
    }
}
