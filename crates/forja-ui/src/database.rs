use forja_tools::{DbQueryResult, DbTable};
use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::{App, AppContext, Entity, Window};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// Estado local del cliente de base de datos (SQLite) en una celda del grid.
pub struct DatabasePanelState {
    pub path_input: Entity<InputState>,
    pub sql_input: Entity<EditorState>,
    pub tables: Arc<Mutex<Vec<DbTable>>>,
    pub result: Arc<Mutex<Option<Result<DbQueryResult, String>>>>,
    pub tables_error: Arc<Mutex<Option<String>>>,
    pub in_flight: Arc<AtomicBool>,
    pub allow_writes: bool,
    pub loaded: bool,
}

impl DatabasePanelState {
    pub fn new(default_path: &PathBuf, window: &mut Window, cx: &mut App) -> Self {
        let path_value = default_path.to_string_lossy().into_owned();
        let path_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("/ruta/a/base.db");
            st.set_value(path_value, window, cx);
            st
        });
        let sql_input = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .placeholder("SELECT name FROM sqlite_master LIMIT 20;");
            st.set_value("SELECT name, type FROM sqlite_master LIMIT 20;", window, cx);
            st
        });
        Self {
            path_input,
            sql_input,
            tables: Arc::new(Mutex::new(Vec::new())),
            result: Arc::new(Mutex::new(None)),
            tables_error: Arc::new(Mutex::new(None)),
            in_flight: Arc::new(AtomicBool::new(false)),
            allow_writes: false,
            loaded: false,
        }
    }
}
