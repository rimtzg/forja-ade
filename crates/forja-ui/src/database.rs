use forja_core::config::{DatabaseConnectionConfig, WorkspaceConfig};
use forja_tools::{
    DbQueryResult, DbTable, MongoEditFieldSpec, MongoFieldType, MongoFilterOperator,
    MongoLogicalCombinator, MongoQueryResult, MongoSortDirection, MongoValue, TableFilterColumn,
    TableFilterOperator, TableSortDirection,
};
use gpui_kit::component::input::{EditorState, InputState};
use gpui_kit::{App, AppContext, Entity, Hsla, ScrollHandle, Window, rgba};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Paleta predefinida de colores para identificar conexiones de base de datos.
pub const DB_CONNECTION_COLORS: &[(&str, &str)] = &[
    ("Blue", "#1e88e5"),
    ("Green", "#2e7d32"),
    ("Amber", "#c68400"),
    ("Red", "#c62828"),
    ("Purple", "#6a1b9a"),
    ("Teal", "#00838f"),
    ("Pink", "#ad1457"),
];

/// Convierte un color hexadecimal `#RRGGBB` a `Hsla` con la opacidad indicada (`0.0..=1.0`).
pub fn parse_hex_color(hex: &str, alpha: f32) -> Option<Hsla> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let rgb = u32::from_str_radix(clean, 16).ok()?;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    Some(Hsla::from(rgba((rgb << 8) | a)))
}

fn load_database_connections(path: Option<&PathBuf>) -> Vec<DatabaseConnectionConfig> {
    path.and_then(|p| WorkspaceConfig::load_from_file(p).ok())
        .map(|cfg| cfg.databases)
        .unwrap_or_default()
}

/// Estado local de una conexión abierta dentro de una celda del grid.
#[derive(Clone)]
pub struct OpenDatabaseConnectionState {
    pub connecting: Arc<AtomicBool>,
    pub databases: Arc<Mutex<Vec<String>>>,
    pub database_tables: Arc<Mutex<HashMap<String, Vec<DbTable>>>>,
    pub database_errors: Arc<Mutex<HashMap<String, String>>>,
    pub loading_databases: HashSet<String>,
    pub error: Arc<Mutex<Option<String>>>,
}

impl OpenDatabaseConnectionState {
    pub fn new() -> Self {
        Self {
            connecting: Arc::new(AtomicBool::new(false)),
            databases: Arc::new(Mutex::new(Vec::new())),
            database_tables: Arc::new(Mutex::new(HashMap::new())),
            database_errors: Arc::new(Mutex::new(HashMap::new())),
            loading_databases: HashSet::new(),
            error: Arc::new(Mutex::new(None)),
        }
    }
}

/// Modo del borrador editable de una fila en la tabla abierta.
#[derive(Clone, PartialEq, Eq)]
pub enum TableRowDraftMode {
    Insert,
    Update {
        row_index: usize,
        original_values: Vec<String>,
    },
}

/// Borrador editable de una fila (nueva o existente) en la tabla abierta.
#[derive(Clone)]
pub struct TableRowDraft {
    pub mode: TableRowDraftMode,
    pub columns: Vec<String>,
    pub column_types: Vec<String>,
    pub inputs: Vec<Entity<InputState>>,
    pub saving: bool,
    pub error: Option<String>,
}

/// Pestaña desplegable del panel de consulta sobre la tabla de resultados.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseQueryPanelTab {
    Filters,
    Sql,
}

/// Estado de una fila de filtro por columna (estilo Postico 2).
#[derive(Clone)]
pub struct TableFilterRowState {
    pub column: TableFilterColumn,
    pub operator: TableFilterOperator,
    pub value_input: Entity<InputState>,
    pub _subscription: Option<Arc<gpui_kit::Subscription>>,
}

/// Pestaña desplegable del panel de consulta de MongoDB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MongoQueryPanelTab {
    Query,
    Sort,
    Project,
}

/// Estado de una fila de filtro `Query` en MongoDB.
#[derive(Clone)]
pub struct MongoFilterRowState {
    pub field_input: Entity<InputState>,
    pub operator: MongoFilterOperator,
    pub value_input: Entity<InputState>,
}

/// Estado de una fila de ordenamiento `Sort` en MongoDB.
#[derive(Clone)]
pub struct MongoSortRowState {
    pub field_input: Entity<InputState>,
    pub direction: MongoSortDirection,
}

/// Estado de una fila de proyección (campo oculto) `Project` en MongoDB.
#[derive(Clone)]
pub struct MongoProjectRowState {
    pub field_input: Entity<InputState>,
}

/// Fila editable individual (recursiva para `Object` y `Array`) en el editor in situ de MongoDB.
#[derive(Clone)]
pub struct MongoEditFieldRow {
    pub key_input: Entity<InputState>,
    pub field_type: MongoFieldType,
    pub value_input: Entity<InputState>,
    pub is_id: bool,
    pub children: Vec<MongoEditFieldRow>,
    pub expanded: bool,
}

impl MongoEditFieldRow {
    /// Construye una fila editable recursiva a partir de un `MongoValue`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_mongo_value(
        key: &str,
        value: &MongoValue,
        is_id: bool,
        path_str: &str,
        doc_idx: usize,
        expanded_paths: &HashSet<(usize, String)>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let (field_type, raw_val) = match value {
            MongoValue::Document(_) => (MongoFieldType::Object, String::new()),
            MongoValue::Array(_) => (MongoFieldType::Array, String::new()),
            other => MongoFieldType::from_mongo_value(other),
        };
        let key_owned = key.to_string();
        let key_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("field");
            st.set_value(key_owned, window, cx);
            st
        });
        let value_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("value");
            if !raw_val.is_empty() {
                st.set_value(raw_val, window, cx);
            }
            st
        });
        let expanded = expanded_paths.contains(&(doc_idx, path_str.to_string()));
        let children = match value {
            MongoValue::Document(sub_fields) => sub_fields
                .iter()
                .map(|(k, v)| {
                    let child_path = format!("{path_str}.{k}");
                    Self::from_mongo_value(
                        k,
                        v,
                        false,
                        &child_path,
                        doc_idx,
                        expanded_paths,
                        window,
                        cx,
                    )
                })
                .collect(),
            MongoValue::Array(items) => items
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let k = i.to_string();
                    let child_path = format!("{path_str}.{k}");
                    Self::from_mongo_value(
                        &k,
                        v,
                        false,
                        &child_path,
                        doc_idx,
                        expanded_paths,
                        window,
                        cx,
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
        Self {
            key_input,
            field_type,
            value_input,
            is_id,
            children,
            expanded,
        }
    }

    /// Convierte la fila editable (y sus hijos) a `MongoEditFieldSpec` para serialización.
    pub fn to_spec(&self, cx: &App) -> MongoEditFieldSpec {
        MongoEditFieldSpec {
            key: self.key_input.read(cx).value().to_string(),
            field_type: self.field_type,
            value: self.value_input.read(cx).value().to_string(),
            children: self.children.iter().map(|c| c.to_spec(cx)).collect(),
        }
    }
}

/// Busca una fila editable mutable dado un camino de índices.
pub fn mongo_edit_row_mut<'a>(
    rows: &'a mut [MongoEditFieldRow],
    path: &[usize],
) -> Option<&'a mut MongoEditFieldRow> {
    let (first, rest) = path.split_first()?;
    let row = rows.get_mut(*first)?;
    if rest.is_empty() {
        Some(row)
    } else {
        mongo_edit_row_mut(&mut row.children, rest)
    }
}

/// Elimina una fila editable en el camino indicado (si no es `_id` de primer nivel).
pub fn mongo_edit_remove_at(rows: &mut Vec<MongoEditFieldRow>, path: &[usize]) {
    if let Some((last, parents)) = path.split_last() {
        if parents.is_empty() {
            if *last < rows.len() && !rows[*last].is_id {
                rows.remove(*last);
            }
        } else if let Some(parent) = mongo_edit_row_mut(rows, parents)
            && *last < parent.children.len()
        {
            parent.children.remove(*last);
        }
    }
}

/// Inserta una fila hermana inmediatamente después del camino indicado.
pub fn mongo_edit_insert_after(
    rows: &mut Vec<MongoEditFieldRow>,
    path: &[usize],
    new_row: MongoEditFieldRow,
) {
    if let Some((last, parents)) = path.split_last() {
        if parents.is_empty() {
            let at = (*last + 1).min(rows.len());
            rows.insert(at, new_row);
        } else if let Some(parent) = mongo_edit_row_mut(rows, parents) {
            let at = (*last + 1).min(parent.children.len());
            parent.children.insert(at, new_row);
        }
    }
}

/// Agrega una fila hija al final de un nodo `Array` u `Object` y lo expande.
pub fn mongo_edit_push_child(
    rows: &mut [MongoEditFieldRow],
    path: &[usize],
    new_row: MongoEditFieldRow,
) {
    if let Some(parent) = mongo_edit_row_mut(rows, path) {
        parent.expanded = true;
        parent.children.push(new_row);
    }
}

/// Modo del borrador editable de un documento MongoDB.
#[derive(Clone)]
pub enum MongoDocumentDraftMode {
    Insert {
        editor: Entity<EditorState>,
    },
    Edit {
        doc_index: usize,
        id_extjson: String,
        rows: Vec<MongoEditFieldRow>,
    },
}

/// Borrador editable de un documento MongoDB (nuevo, clonado o en edición in situ).
#[derive(Clone)]
pub struct MongoDocumentDraft {
    pub mode: MongoDocumentDraftMode,
    pub saving: bool,
    pub error: Option<String>,
}

/// Estado específico de una pestaña abierta de colección MongoDB.
pub struct MongoTabState {
    pub result: Arc<Mutex<Option<Result<MongoQueryResult, String>>>>,
    pub query_panel: Option<MongoQueryPanelTab>,
    pub combinator: MongoLogicalCombinator,
    pub filters: Vec<MongoFilterRowState>,
    pub sorts: Vec<MongoSortRowState>,
    pub projections: Vec<MongoProjectRowState>,
    pub draft: Option<MongoDocumentDraft>,
    pub collapsed_docs: HashSet<usize>,
    pub expanded_paths: HashSet<(usize, String)>,
    pub page_size: i64,
    pub page_index: u64,
}

impl MongoTabState {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let filter_row = MongoFilterRowState {
            field_input: cx.new(|cx| InputState::new(window, cx).placeholder("field")),
            operator: MongoFilterOperator::Equals,
            value_input: cx.new(|cx| InputState::new(window, cx).placeholder("value")),
        };
        let sort_row = MongoSortRowState {
            field_input: cx.new(|cx| InputState::new(window, cx).placeholder("field")),
            direction: MongoSortDirection::Asc,
        };
        let project_row = MongoProjectRowState {
            field_input: cx.new(|cx| InputState::new(window, cx).placeholder("field")),
        };
        Self {
            result: Arc::new(Mutex::new(None)),
            query_panel: None,
            combinator: MongoLogicalCombinator::And,
            filters: vec![filter_row],
            sorts: vec![sort_row],
            projections: vec![project_row],
            draft: None,
            collapsed_docs: HashSet::new(),
            expanded_paths: HashSet::new(),
            page_size: 100,
            page_index: 0,
        }
    }
}

/// Pestaña abierta de una tabla o colección dentro de una instancia de la herramienta de Bases de datos.
pub struct DatabaseTableTab {
    pub id: Uuid,
    pub connection_id: String,
    pub database_name: String,
    pub table_name: String,
    pub sql_input: Entity<EditorState>,
    pub result: Arc<Mutex<Option<Result<DbQueryResult, String>>>>,
    pub result_scroll: ScrollHandle,
    pub in_flight: Arc<AtomicBool>,
    pub row_draft: Option<TableRowDraft>,
    pub sort: Option<(String, TableSortDirection)>,
    pub client_sorted: bool,
    pub query_panel: Option<DatabaseQueryPanelTab>,
    pub filters: Vec<TableFilterRowState>,
    pub hidden_columns: Vec<String>,
    pub known_columns: Vec<String>,
    pub known_column_types: Vec<String>,
    pub mongo: Option<MongoTabState>,
    pub page_size: usize,
    pub page_index: u64,
}

/// Estado local del cliente de base de datos (SQLite / PostgreSQL) en una celda del grid.
pub struct DatabasePanelState {
    pub workspace_config_path: Option<PathBuf>,
    pub connections: Vec<DatabaseConnectionConfig>,
    pub open_connections: HashMap<String, OpenDatabaseConnectionState>,
    pub selected_connection_id: Option<String>,
    pub selected_database: Option<String>,
    pub selected_table: Option<(String, String, String)>,
    pub table_tabs: Vec<DatabaseTableTab>,
    pub active_table_tab_id: Option<Uuid>,
    pub expanded_connections: HashSet<String>,
    pub expanded_databases: HashSet<(String, String)>,
    pub sql_input: Entity<EditorState>,
    pub result: Arc<Mutex<Option<Result<DbQueryResult, String>>>>,
    pub result_scroll: ScrollHandle,
    pub in_flight: Arc<AtomicBool>,
    pub allow_writes: bool,
    pub autoconnect_applied: bool,
}

impl DatabasePanelState {
    pub fn new(
        workspace_config_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let connections = load_database_connections(workspace_config_path.as_ref());
        let sql_input = cx.new(|cx| {
            let mut st = EditorState::new(window, cx)
                .placeholder("SELECT name FROM sqlite_master LIMIT 20;");
            st.set_value("SELECT name, type FROM sqlite_master LIMIT 20;", window, cx);
            st
        });
        Self {
            workspace_config_path,
            connections,
            open_connections: HashMap::new(),
            selected_connection_id: None,
            selected_database: None,
            selected_table: None,
            table_tabs: Vec::new(),
            active_table_tab_id: None,
            expanded_connections: HashSet::new(),
            expanded_databases: HashSet::new(),
            sql_input,
            result: Arc::new(Mutex::new(None)),
            result_scroll: ScrollHandle::new(),
            in_flight: Arc::new(AtomicBool::new(false)),
            allow_writes: false,
            autoconnect_applied: false,
        }
    }

    pub fn save_connections(&self) {
        let Some(path) = self.workspace_config_path.as_ref() else {
            return;
        };
        if let Ok(mut cfg) = WorkspaceConfig::load_from_file(path) {
            cfg.databases = self.connections.clone();
            let _ = cfg.save_to_file(path);
        }
    }
}
