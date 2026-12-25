use crate::error::{ForjaError, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Layout completo de un workspace, incluyendo ventana principal y ventanas desacopladas.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkspaceLayout {
    pub main_window: WindowNode,
    pub detached_windows: Vec<WindowNode>,
}

/// Ventana del entorno con columnas del *Tiling Grid*.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowNode {
    pub id: Uuid,
    pub title: String,
    pub bounds: Option<WindowBounds>,
    pub columns: Vec<ColumnNode>,
}

/// Estado de presentación de una ventana del entorno.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowPlacementState {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

/// Geometría persistida de una ventana (posición, tamaño, monitor y estado).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub display_uuid: Option<String>,
    #[serde(default)]
    pub state: WindowPlacementState,
}

/// Columna vertical dentro de una ventana del *Tiling Grid*.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ColumnNode {
    pub id: Uuid,
    pub width_weight: f32,
    pub cells: Vec<GridCellNode>,
}

/// Celda tabular dentro de una columna del grid.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GridCellNode {
    pub id: Uuid,
    pub height_weight: f32,
    pub active_tab_index: usize,
    pub tabs: Vec<ToolTab>,
}

/// Borde de inserción al crear una nueva columna arrastrando una pestaña.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnInsertEdge {
    Left,
    Right,
}

/// Modo de visualización del editor/lector Markdown.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MarkdownViewMode {
    Raw,
    #[default]
    Split,
    Preview,
}

/// Modo de visualización del explorador de archivos.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileManagerViewMode {
    #[default]
    Columns,
    Tree,
}

/// Archivo abierto dentro de una instancia de `ToolTab::CodeEditor`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CodeEditorFile {
    pub path: String,
    #[serde(default)]
    pub cursor_line: Option<usize>,
}

/// Herramientas nativas alojables dentro de cada celda del *Tiling Grid*.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "data")]
pub enum ToolTab {
    Chat { session_id: Uuid },
    MarkdownEditor {
        #[serde(default = "Uuid::new_v4")]
        editor_id: Uuid,
        #[serde(default)]
        open_files: Vec<String>,
        #[serde(default)]
        active_file_index: usize,
        #[serde(default)]
        mode: MarkdownViewMode,
        #[serde(default, skip_serializing)]
        path: Option<String>,
    },
    CodeEditor {
        #[serde(default = "Uuid::new_v4")]
        editor_id: Uuid,
        #[serde(default)]
        open_files: Vec<CodeEditorFile>,
        #[serde(default)]
        active_file_index: usize,
        #[serde(default, skip_serializing)]
        path: Option<String>,
        #[serde(default, skip_serializing)]
        cursor_line: Option<usize>,
    },
    GitVisual { repository_id: String },
    Terminal {
        pty_id: Uuid,
        title: String,
        #[serde(default)]
        cwd: Option<String>,
    },
    ProcessOrchestrator { workspace_id: String },
    /// Panel de control, navegación, consola JS y red conectado al Chromium standalone.
    ChromiumBrowser { url: String, debug_port: u16 },
    MobileEmulator { device_id: String, platform: String },
    FileManager {
        current_path: String,
        #[serde(default)]
        view_mode: FileManagerViewMode,
        #[serde(default)]
        expanded_dirs: Vec<String>,
    },
    DatabaseClient {
        #[serde(default = "Uuid::new_v4")]
        instance_id: Uuid,
        #[serde(default)]
        connection_id: String,
    },
    DockerManager,
    MediaPdfViewer { path: String },
    RestClient { active_collection_id: Option<Uuid> },
    Todo,
}

impl WorkspaceLayout {
    /// Crea un layout inicial con una ventana principal, una columna y una celda con pestaña `FileManager`.
    pub fn default_for_workspace(name: impl Into<String>, root_path: impl Into<String>) -> Self {
        Self {
            main_window: WindowNode {
                id: Uuid::new_v4(),
                title: name.into(),
                bounds: None,
                columns: vec![ColumnNode {
                    id: Uuid::new_v4(),
                    width_weight: 1.0,
                    cells: vec![GridCellNode {
                        id: Uuid::new_v4(),
                        height_weight: 1.0,
                        active_tab_index: 0,
                        tabs: vec![ToolTab::FileManager {
                            current_path: root_path.into(),
                            view_mode: FileManagerViewMode::Columns,
                            expanded_dirs: Vec::new(),
                        }],
                    }],
                }],
            },
            detached_windows: Vec::new(),
        }
    }

    /// Divide una columna existente insertando una nueva columna a la derecha con peso equitativo.
    pub fn split_column(&mut self, column_id: Uuid, initial_tab: ToolTab) -> Result<Uuid> {
        for window in self.windows_mut() {
            if let Some(pos) = window.columns.iter().position(|c| c.id == column_id) {
                let half_weight = window.columns[pos].width_weight * 0.5;
                window.columns[pos].width_weight = half_weight;
                let new_col_id = Uuid::new_v4();
                let new_col = ColumnNode {
                    id: new_col_id,
                    width_weight: half_weight,
                    cells: vec![GridCellNode {
                        id: Uuid::new_v4(),
                        height_weight: 1.0,
                        active_tab_index: 0,
                        tabs: vec![initial_tab],
                    }],
                };
                window.columns.insert(pos + 1, new_col);
                return Ok(new_col_id);
            }
        }
        Err(ForjaError::LayoutNodeNotFound(column_id))
    }

    /// Divide una columna existente insertando una nueva columna a la izquierda con peso equitativo.
    pub fn split_column_left(&mut self, column_id: Uuid, initial_tab: ToolTab) -> Result<Uuid> {
        for window in self.windows_mut() {
            if let Some(pos) = window.columns.iter().position(|c| c.id == column_id) {
                let half_weight = window.columns[pos].width_weight * 0.5;
                window.columns[pos].width_weight = half_weight;
                let new_col_id = Uuid::new_v4();
                let new_col = ColumnNode {
                    id: new_col_id,
                    width_weight: half_weight,
                    cells: vec![GridCellNode {
                        id: Uuid::new_v4(),
                        height_weight: 1.0,
                        active_tab_index: 0,
                        tabs: vec![initial_tab],
                    }],
                };
                window.columns.insert(pos, new_col);
                return Ok(new_col_id);
            }
        }
        Err(ForjaError::LayoutNodeNotFound(column_id))
    }

    /// Divide una celda existente verticalmente insertando una nueva celda debajo.
    pub fn split_cell(&mut self, cell_id: Uuid, initial_tab: ToolTab) -> Result<Uuid> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(pos) = col.cells.iter().position(|c| c.id == cell_id) {
                    let half_weight = col.cells[pos].height_weight * 0.5;
                    col.cells[pos].height_weight = half_weight;
                    let new_cell_id = Uuid::new_v4();
                    let new_cell = GridCellNode {
                        id: new_cell_id,
                        height_weight: half_weight,
                        active_tab_index: 0,
                        tabs: vec![initial_tab],
                    };
                    col.cells.insert(pos + 1, new_cell);
                    return Ok(new_cell_id);
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Añade una pestaña a la celda indicada y la activa.
    pub fn add_tab(&mut self, cell_id: Uuid, tab: ToolTab) -> Result<usize> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    cell.tabs.push(tab);
                    let idx = cell.tabs.len() - 1;
                    cell.active_tab_index = idx;
                    return Ok(idx);
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Selecciona una pestaña por índice dentro de la celda indicada.
    pub fn select_tab(&mut self, cell_id: Uuid, index: usize) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if index < cell.tabs.len() {
                        cell.active_tab_index = index;
                    }
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Si `tab` es una herramienta singleton y ya está abierta en alguna celda o ventana,
    /// la activa y devuelve `(window_id, cell_id, tab_index)`.
    pub fn focus_existing_singleton(&mut self, tab: &ToolTab) -> Option<(Uuid, Uuid, usize)> {
        if !tab.is_singleton() {
            return None;
        }
        for window in self.windows_mut() {
            let window_id = window.id;
            for col in &mut window.columns {
                for cell in &mut col.cells {
                    if let Some(tab_idx) = cell.tabs.iter().position(|t| t.matches_singleton(tab)) {
                        cell.active_tab_index = tab_idx;
                        return Some((window_id, cell.id, tab_idx));
                    }
                }
            }
        }
        None
    }

    /// Cierra la pestaña indicada. Si la celda queda vacía y no es la última de `main_window`, la colapsa.
    pub fn close_tab(&mut self, cell_id: Uuid, index: usize) -> Result<()> {
        let total_main_cells: usize = self.main_window.columns.iter().map(|c| c.cells.len()).sum();
        let in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == cell_id));

        let mut handled = false;
        for window in self.windows_mut() {
            for col_idx in 0..window.columns.len() {
                if let Some(cell_idx) = window.columns[col_idx]
                    .cells
                    .iter()
                    .position(|c| c.id == cell_id)
                {
                    let cell = &mut window.columns[col_idx].cells[cell_idx];
                    if index >= cell.tabs.len() {
                        return Ok(());
                    }
                    if cell.tabs.len() == 1 && in_main && total_main_cells <= 1 {
                        return Ok(());
                    }
                    cell.tabs.remove(index);
                    if cell.tabs.is_empty() {
                        window.columns[col_idx].cells.remove(cell_idx);
                        if window.columns[col_idx].cells.is_empty() {
                            window.columns.remove(col_idx);
                        }
                    } else if cell.active_tab_index >= cell.tabs.len() {
                        cell.active_tab_index = cell.tabs.len() - 1;
                    }
                    Self::normalize_window(window);
                    handled = true;
                    break;
                }
            }
            if handled {
                break;
            }
        }
        if handled {
            self.prune_empty_detached_windows();
            return Ok(());
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Elimina una celda si no es la última de `main_window`, colapsando la columna si queda vacía.
    pub fn close_cell(&mut self, cell_id: Uuid) -> Result<()> {
        let total_main_cells: usize = self.main_window.columns.iter().map(|c| c.cells.len()).sum();
        let in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == cell_id));
        if in_main && total_main_cells <= 1 {
            return Ok(());
        }

        let mut handled = false;
        for window in self.windows_mut() {
            for col_idx in 0..window.columns.len() {
                if let Some(cell_idx) = window.columns[col_idx]
                    .cells
                    .iter()
                    .position(|c| c.id == cell_id)
                {
                    window.columns[col_idx].cells.remove(cell_idx);
                    if window.columns[col_idx].cells.is_empty() {
                        window.columns.remove(col_idx);
                    }
                    Self::normalize_window(window);
                    handled = true;
                    break;
                }
            }
            if handled {
                break;
            }
        }
        if handled {
            self.prune_empty_detached_windows();
            return Ok(());
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Ajusta el peso horizontal de una columna (clamped a `0.2..=5.0`).
    pub fn adjust_column_weight(&mut self, column_id: Uuid, delta: f32) -> Result<()> {
        for window in self.windows_mut() {
            if let Some(col) = window.columns.iter_mut().find(|c| c.id == column_id) {
                col.width_weight = (col.width_weight + delta).clamp(0.2, 5.0);
                return Ok(());
            }
        }
        Err(ForjaError::LayoutNodeNotFound(column_id))
    }

    /// Ajusta el peso vertical de una celda (clamped a `0.2..=5.0`).
    pub fn adjust_cell_weight(&mut self, cell_id: Uuid, delta: f32) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    cell.height_weight = (cell.height_weight + delta).clamp(0.2, 5.0);
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Transfiere peso entre dos columnas adyacentes manteniendo constante su suma.
    pub fn resize_adjacent_columns(
        &mut self,
        left_col_id: Uuid,
        right_col_id: Uuid,
        delta_weight: f32,
    ) -> Result<()> {
        const MIN_WEIGHT: f32 = 0.15;
        for window in self.windows_mut() {
            let left_idx = window.columns.iter().position(|c| c.id == left_col_id);
            let right_idx = window.columns.iter().position(|c| c.id == right_col_id);
            if let (Some(l), Some(r)) = (left_idx, right_idx) {
                let total = (window.columns[l].width_weight + window.columns[r].width_weight)
                    .max(MIN_WEIGHT * 2.0);
                let new_left =
                    (window.columns[l].width_weight + delta_weight).clamp(MIN_WEIGHT, total - MIN_WEIGHT);
                window.columns[l].width_weight = new_left;
                window.columns[r].width_weight = (total - new_left).max(MIN_WEIGHT);
                return Ok(());
            }
        }
        Err(ForjaError::LayoutNodeNotFound(left_col_id))
    }

    /// Transfiere peso entre dos celdas adyacentes manteniendo constante su suma.
    pub fn resize_adjacent_cells(
        &mut self,
        top_cell_id: Uuid,
        bottom_cell_id: Uuid,
        delta_weight: f32,
    ) -> Result<()> {
        const MIN_WEIGHT: f32 = 0.15;
        for window in self.windows_mut() {
            for col in &mut window.columns {
                let top_idx = col.cells.iter().position(|c| c.id == top_cell_id);
                let bot_idx = col.cells.iter().position(|c| c.id == bottom_cell_id);
                if let (Some(t), Some(b)) = (top_idx, bot_idx) {
                    let total =
                        (col.cells[t].height_weight + col.cells[b].height_weight).max(MIN_WEIGHT * 2.0);
                    let new_top =
                        (col.cells[t].height_weight + delta_weight).clamp(MIN_WEIGHT, total - MIN_WEIGHT);
                    col.cells[t].height_weight = new_top;
                    col.cells[b].height_weight = (total - new_top).max(MIN_WEIGHT);
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(top_cell_id))
    }

    /// Devuelve `(columnas, celdas, pestañas)` de `main_window`.
    pub fn window_stats(&self) -> (usize, usize, usize) {
        self.stats_for_window(self.main_window.id)
    }

    /// Devuelve una referencia a la ventana principal o desacoplada según su ID.
    pub fn window_by_id(&self, window_id: Uuid) -> Option<&WindowNode> {
        if self.main_window.id == window_id {
            return Some(&self.main_window);
        }
        self.detached_windows.iter().find(|w| w.id == window_id)
    }

    /// Elimina ventanas desacopladas (y columnas/celdas dentro de ellas) que hayan quedado vacías.
    pub fn prune_empty_detached_windows(&mut self) -> bool {
        let mut changed = false;
        for win in &mut self.detached_windows {
            for col in &mut win.columns {
                let before_cells = col.cells.len();
                col.cells.retain(|cell| !cell.tabs.is_empty());
                if col.cells.len() != before_cells {
                    changed = true;
                }
            }
            let before_cols = win.columns.len();
            win.columns.retain(|col| !col.cells.is_empty());
            if win.columns.len() != before_cols {
                changed = true;
            }
        }
        let before_wins = self.detached_windows.len();
        self.detached_windows.retain(|win| !win.columns.is_empty());
        if self.detached_windows.len() != before_wins {
            changed = true;
        }
        changed
    }

    /// Actualiza la geometría persistida de `window_id`; devuelve `true` si cambió.
    pub fn set_window_bounds(&mut self, window_id: Uuid, bounds: WindowBounds) -> bool {
        for win in self.windows_mut() {
            if win.id == window_id {
                if win.bounds.as_ref() == Some(&bounds) {
                    return false;
                }
                win.bounds = Some(bounds);
                return true;
            }
        }
        false
    }

    /// Devuelve `(columnas, celdas, pestañas)` para una ventana específica.
    pub fn stats_for_window(&self, window_id: Uuid) -> (usize, usize, usize) {
        let Some(win) = self.window_by_id(window_id) else {
            return (0, 0, 0);
        };
        let cols = win.columns.len();
        let cells: usize = win.columns.iter().map(|c| c.cells.len()).sum();
        let tabs: usize = win
            .columns
            .iter()
            .flat_map(|c| &c.cells)
            .map(|cell| cell.tabs.len())
            .sum();
        (cols, cells, tabs)
    }

    /// Actualiza `current_path` de una pestaña `ToolTab::FileManager`.
    pub fn set_file_manager_path(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
        new_path: String,
    ) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if let Some(ToolTab::FileManager { current_path, .. }) =
                        cell.tabs.get_mut(tab_index)
                    {
                        *current_path = new_path;
                    }
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Alterna el modo de vista (`Columns` / `Tree`) de una pestaña `ToolTab::FileManager`.
    pub fn toggle_file_manager_view_mode(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
    ) -> Result<FileManagerViewMode> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if let Some(ToolTab::FileManager { view_mode, .. }) =
                        cell.tabs.get_mut(tab_index)
                    {
                        *view_mode = match *view_mode {
                            FileManagerViewMode::Columns => FileManagerViewMode::Tree,
                            FileManagerViewMode::Tree => FileManagerViewMode::Columns,
                        };
                        return Ok(*view_mode);
                    }
                    return Ok(FileManagerViewMode::Columns);
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Alterna si una carpeta está expandida en la vista de árbol de una pestaña `ToolTab::FileManager`.
    pub fn toggle_file_manager_expanded_dir(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
        dir_path: String,
    ) -> Result<bool> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if let Some(ToolTab::FileManager { expanded_dirs, .. }) =
                        cell.tabs.get_mut(tab_index)
                    {
                        if let Some(pos) = expanded_dirs.iter().position(|p| p == &dir_path) {
                            expanded_dirs.remove(pos);
                            return Ok(false);
                        }
                        expanded_dirs.push(dir_path);
                        return Ok(true);
                    }
                    return Ok(false);
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Contrae todas las carpetas expandidas en la vista de árbol de una pestaña `ToolTab::FileManager`.
    pub fn collapse_all_file_manager_dirs(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
    ) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if let Some(ToolTab::FileManager { expanded_dirs, .. }) =
                        cell.tabs.get_mut(tab_index)
                    {
                        expanded_dirs.clear();
                    }
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Actualiza el directorio de trabajo guardado (`cwd`) de una pestaña `ToolTab::Terminal`.
    pub fn set_terminal_cwd(&mut self, pty_id: Uuid, new_cwd: String) -> bool {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                for cell in &mut col.cells {
                    for tab in &mut cell.tabs {
                        if let ToolTab::Terminal {
                            pty_id: id, cwd, ..
                        } = tab
                            && *id == pty_id
                        {
                            if cwd.as_deref() == Some(new_cwd.as_str()) {
                                return false;
                            }
                            *cwd = Some(new_cwd);
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Actualiza el modo de vista (`Raw`, `Split`, `Preview`) de una pestaña `ToolTab::MarkdownEditor`.
    pub fn set_markdown_mode(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
        new_mode: MarkdownViewMode,
    ) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if let Some(ToolTab::MarkdownEditor { mode, .. }) = cell.tabs.get_mut(tab_index)
                    {
                        *mode = new_mode;
                    }
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Actualiza el modo de vista (`Raw`, `Split`, `Preview`) de una instancia `ToolTab::MarkdownEditor` por `editor_id`.
    pub fn set_markdown_mode_by_id(
        &mut self,
        editor_id: Uuid,
        new_mode: MarkdownViewMode,
    ) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                for cell in &mut col.cells {
                    if let Some(ToolTab::MarkdownEditor { mode, .. }) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.markdown_editor_id() == Some(editor_id))
                    {
                        *mode = new_mode;
                        return Ok(());
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Abre `path` en un `ToolTab::MarkdownEditor` existente (priorizando `preferred_editor_id`,
    /// luego editores Markdown activos y finalmente cualquier editor Markdown abierto) o crea uno nuevo en `fallback_cell_id`.
    /// Devuelve `(cell_id, editor_id)`.
    pub fn open_file_in_markdown_editor(
        &mut self,
        path: String,
        preferred_editor_id: Option<Uuid>,
        fallback_cell_id: Uuid,
    ) -> Result<(Uuid, Uuid)> {
        let mut preferred_match: Option<(Uuid, usize, Uuid)> = None;
        let mut active_match: Option<(Uuid, usize, Uuid)> = None;
        let mut any_match: Option<(Uuid, usize, Uuid)> = None;

        for win in std::iter::once(&self.main_window).chain(self.detached_windows.iter()) {
            for col in &win.columns {
                for cell in &col.cells {
                    let active_idx = cell
                        .active_tab_index
                        .min(cell.tabs.len().saturating_sub(1));
                    for (idx, tab) in cell.tabs.iter().enumerate() {
                        if let Some(ed_id) = tab.markdown_editor_id() {
                            if preferred_editor_id == Some(ed_id) && preferred_match.is_none() {
                                preferred_match = Some((cell.id, idx, ed_id));
                            }
                            if idx == active_idx && active_match.is_none() {
                                active_match = Some((cell.id, idx, ed_id));
                            }
                            if any_match.is_none() {
                                any_match = Some((cell.id, idx, ed_id));
                            }
                        }
                    }
                }
            }
        }

        if let Some((cell_id, tab_idx, editor_id)) = preferred_match.or(active_match).or(any_match)
        {
            for win in self.windows_mut() {
                for col in &mut win.columns {
                    if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                        if let Some(tab) = cell.tabs.get_mut(tab_idx) {
                            tab.upsert_markdown_editor_file(path);
                            cell.active_tab_index = tab_idx;
                            return Ok((cell_id, editor_id));
                        }
                    }
                }
            }
        }

        let tab = ToolTab::markdown_editor_with_file(path, MarkdownViewMode::Split);
        let editor_id = tab
            .markdown_editor_id()
            .expect("MarkdownEditor recién creado tiene editor_id");
        self.add_tab(fallback_cell_id, tab)?;
        Ok((fallback_cell_id, editor_id))
    }

    /// Abre `path` dentro de una instancia específica de `ToolTab::MarkdownEditor` identificada por `editor_id`.
    /// Devuelve el `cell_id` donde reside dicho editor.
    pub fn open_file_in_specific_markdown_editor(
        &mut self,
        editor_id: Uuid,
        path: String,
    ) -> Result<Uuid> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab_idx) = cell
                        .tabs
                        .iter()
                        .position(|t| t.markdown_editor_id() == Some(editor_id))
                    {
                        if let Some(tab) = cell.tabs.get_mut(tab_idx) {
                            tab.upsert_markdown_editor_file(path);
                            cell.active_tab_index = tab_idx;
                            return Ok(cell.id);
                        }
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Selecciona el archivo activo por índice dentro de un `ToolTab::MarkdownEditor`.
    pub fn select_markdown_editor_file(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
    ) -> Result<()> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.markdown_editor_id() == Some(editor_id))
                    {
                        tab.normalize_markdown_editor();
                        if let ToolTab::MarkdownEditor {
                            open_files,
                            active_file_index,
                            ..
                        } = tab
                        {
                            *active_file_index =
                                file_index.min(open_files.len().saturating_sub(1));
                        }
                        return Ok(());
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Cierra un archivo abierto por índice dentro de un `ToolTab::MarkdownEditor`.
    /// Devuelve `Ok(Some(path))` con la ruta cerrada si existía.
    pub fn close_markdown_editor_file(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
    ) -> Result<Option<String>> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.markdown_editor_id() == Some(editor_id))
                    {
                        tab.normalize_markdown_editor();
                        if let ToolTab::MarkdownEditor {
                            open_files,
                            active_file_index,
                            ..
                        } = tab
                        {
                            if file_index >= open_files.len() {
                                return Ok(None);
                            }
                            let removed = open_files.remove(file_index);
                            if open_files.is_empty() {
                                *active_file_index = 0;
                            } else if file_index < *active_file_index {
                                *active_file_index = active_file_index.saturating_sub(1);
                            } else if *active_file_index >= open_files.len() {
                                *active_file_index = open_files.len() - 1;
                            }
                            return Ok(Some(removed));
                        }
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Renombra la ruta de un archivo abierto dentro de un `ToolTab::MarkdownEditor` (por ejemplo al hacer *Save As*).
    pub fn rename_markdown_editor_file(
        &mut self,
        editor_id: Uuid,
        old_path: &str,
        new_path: String,
    ) -> Result<()> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.markdown_editor_id() == Some(editor_id))
                    {
                        tab.normalize_markdown_editor();
                        if let ToolTab::MarkdownEditor {
                            open_files,
                            active_file_index,
                            ..
                        } = tab
                        {
                            let Some(old_idx) = open_files.iter().position(|p| p == old_path)
                            else {
                                return Ok(());
                            };
                            if let Some(existing_idx) = open_files
                                .iter()
                                .position(|p| p == &new_path && p != old_path)
                            {
                                open_files.remove(old_idx);
                                let adjusted = if old_idx < existing_idx {
                                    existing_idx.saturating_sub(1)
                                } else {
                                    existing_idx
                                };
                                *active_file_index = adjusted;
                            } else {
                                open_files[old_idx] = new_path;
                                *active_file_index = old_idx;
                            }
                            return Ok(());
                        }
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Abre `path` en un `ToolTab::CodeEditor` existente (priorizando `preferred_editor_id`,
    /// luego editores activos y finalmente cualquier editor abierto) o crea uno nuevo en `fallback_cell_id`.
    /// Devuelve `(cell_id, editor_id)`.
    pub fn open_file_in_code_editor(
        &mut self,
        path: String,
        cursor_line: Option<usize>,
        preferred_editor_id: Option<Uuid>,
        fallback_cell_id: Uuid,
    ) -> Result<(Uuid, Uuid)> {
        let mut preferred_match: Option<(Uuid, usize, Uuid)> = None;
        let mut active_match: Option<(Uuid, usize, Uuid)> = None;
        let mut any_match: Option<(Uuid, usize, Uuid)> = None;

        for win in std::iter::once(&self.main_window).chain(self.detached_windows.iter()) {
            for col in &win.columns {
                for cell in &col.cells {
                    let active_idx = cell
                        .active_tab_index
                        .min(cell.tabs.len().saturating_sub(1));
                    for (idx, tab) in cell.tabs.iter().enumerate() {
                        if let Some(ed_id) = tab.code_editor_id() {
                            if preferred_editor_id == Some(ed_id) && preferred_match.is_none() {
                                preferred_match = Some((cell.id, idx, ed_id));
                            }
                            if idx == active_idx && active_match.is_none() {
                                active_match = Some((cell.id, idx, ed_id));
                            }
                            if any_match.is_none() {
                                any_match = Some((cell.id, idx, ed_id));
                            }
                        }
                    }
                }
            }
        }

        if let Some((cell_id, tab_idx, editor_id)) = preferred_match.or(active_match).or(any_match)
        {
            for win in self.windows_mut() {
                for col in &mut win.columns {
                    if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                        if let Some(tab) = cell.tabs.get_mut(tab_idx) {
                            tab.upsert_code_editor_file(path, cursor_line);
                            cell.active_tab_index = tab_idx;
                            return Ok((cell_id, editor_id));
                        }
                    }
                }
            }
        }

        let tab = ToolTab::code_editor_with_file(path, cursor_line);
        let editor_id = tab.code_editor_id().expect("CodeEditor recién creado tiene editor_id");
        self.add_tab(fallback_cell_id, tab)?;
        Ok((fallback_cell_id, editor_id))
    }

    /// Abre `path` dentro de una instancia específica de `ToolTab::CodeEditor` identificada por `editor_id`.
    /// Devuelve el `cell_id` donde reside dicho editor.
    pub fn open_file_in_specific_code_editor(
        &mut self,
        editor_id: Uuid,
        path: String,
        cursor_line: Option<usize>,
    ) -> Result<Uuid> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab_idx) = cell
                        .tabs
                        .iter()
                        .position(|t| t.code_editor_id() == Some(editor_id))
                    {
                        if let Some(tab) = cell.tabs.get_mut(tab_idx) {
                            tab.upsert_code_editor_file(path, cursor_line);
                            cell.active_tab_index = tab_idx;
                            return Ok(cell.id);
                        }
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Selecciona el archivo activo por índice dentro de un `ToolTab::CodeEditor`.
    pub fn select_code_editor_file(&mut self, editor_id: Uuid, file_index: usize) -> Result<()> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.code_editor_id() == Some(editor_id))
                    {
                        tab.normalize_code_editor();
                        if let ToolTab::CodeEditor {
                            open_files,
                            active_file_index,
                            ..
                        } = tab
                        {
                            *active_file_index =
                                file_index.min(open_files.len().saturating_sub(1));
                        }
                        return Ok(());
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Cierra un archivo abierto por índice dentro de un `ToolTab::CodeEditor`.
    /// Devuelve `Ok(Some(path))` con la ruta cerrada si existía.
    pub fn close_code_editor_file(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
    ) -> Result<Option<String>> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.code_editor_id() == Some(editor_id))
                    {
                        tab.normalize_code_editor();
                        if let ToolTab::CodeEditor {
                            open_files,
                            active_file_index,
                            ..
                        } = tab
                        {
                            if file_index >= open_files.len() {
                                return Ok(None);
                            }
                            let removed = open_files.remove(file_index);
                            if open_files.is_empty() {
                                *active_file_index = 0;
                            } else if file_index < *active_file_index {
                                *active_file_index = active_file_index.saturating_sub(1);
                            } else if *active_file_index >= open_files.len() {
                                *active_file_index = open_files.len() - 1;
                            }
                            return Ok(Some(removed.path));
                        }
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Renombra la ruta de un archivo abierto dentro de un `ToolTab::CodeEditor` (por ejemplo al hacer *Save As*).
    pub fn rename_code_editor_file(
        &mut self,
        editor_id: Uuid,
        old_path: &str,
        new_path: String,
    ) -> Result<()> {
        for win in self.windows_mut() {
            for col in &mut win.columns {
                for cell in &mut col.cells {
                    if let Some(tab) = cell
                        .tabs
                        .iter_mut()
                        .find(|t| t.code_editor_id() == Some(editor_id))
                    {
                        tab.normalize_code_editor();
                        if let ToolTab::CodeEditor {
                            open_files,
                            active_file_index,
                            ..
                        } = tab
                        {
                            let Some(old_idx) = open_files.iter().position(|f| f.path == old_path)
                            else {
                                return Ok(());
                            };
                            if let Some(existing_idx) = open_files
                                .iter()
                                .position(|f| f.path == new_path && f.path != old_path)
                            {
                                open_files.remove(old_idx);
                                let adjusted = if old_idx < existing_idx {
                                    existing_idx.saturating_sub(1)
                                } else {
                                    existing_idx
                                };
                                *active_file_index = adjusted;
                            } else {
                                open_files[old_idx].path = new_path;
                                *active_file_index = old_idx;
                            }
                            return Ok(());
                        }
                    }
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(editor_id))
    }

    /// Desacopla una pestaña en una nueva ventana independiente y devuelve su `WindowNode.id`.
    pub fn detach_tab(&mut self, cell_id: Uuid, tab_index: usize) -> Result<Uuid> {
        let total_main_tabs: usize = self
            .main_window
            .columns
            .iter()
            .flat_map(|c| &c.cells)
            .map(|cell| cell.tabs.len())
            .sum();
        let in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == cell_id));

        if in_main && total_main_tabs <= 1 {
            return Err(ForjaError::InvalidConfig(
                "no se puede desacoplar la última pestaña de la ventana principal".into(),
            ));
        }

        let mut extracted: Option<ToolTab> = None;
        for window in self.windows_mut() {
            for col_idx in 0..window.columns.len() {
                if let Some(cell_idx) = window.columns[col_idx]
                    .cells
                    .iter()
                    .position(|c| c.id == cell_id)
                {
                    let cell = &mut window.columns[col_idx].cells[cell_idx];
                    if tab_index >= cell.tabs.len() {
                        return Err(ForjaError::LayoutNodeNotFound(cell_id));
                    }
                    let tab = cell.tabs.remove(tab_index);
                    if cell.tabs.is_empty() {
                        window.columns[col_idx].cells.remove(cell_idx);
                        if window.columns[col_idx].cells.is_empty() {
                            window.columns.remove(col_idx);
                        }
                    } else if cell.active_tab_index >= cell.tabs.len() {
                        cell.active_tab_index = cell.tabs.len() - 1;
                    }
                    extracted = Some(tab);
                    break;
                }
            }
            if extracted.is_some() {
                break;
            }
        }

        let tab = extracted.ok_or(ForjaError::LayoutNodeNotFound(cell_id))?;
        self.prune_empty_detached_windows();
        let new_window_id = Uuid::new_v4();
        let title = format!("Forja ADE — {}", tab.display_title());
        self.detached_windows.push(WindowNode {
            id: new_window_id,
            title,
            bounds: None,
            columns: vec![ColumnNode {
                id: Uuid::new_v4(),
                width_weight: 1.0,
                cells: vec![GridCellNode {
                    id: Uuid::new_v4(),
                    height_weight: 1.0,
                    active_tab_index: 0,
                    tabs: vec![tab],
                }],
            }],
        });
        self.normalize_weights();
        Ok(new_window_id)
    }

    /// Reacopla las columnas de una ventana desacoplada a `main_window`.
    pub fn reattach_window(&mut self, detached_window_id: Uuid) -> Result<()> {
        let Some(pos) = self
            .detached_windows
            .iter()
            .position(|w| w.id == detached_window_id)
        else {
            return Err(ForjaError::LayoutNodeNotFound(detached_window_id));
        };
        let win = self.detached_windows.remove(pos);
        self.main_window.columns.extend(win.columns);
        self.normalize_weights();
        Ok(())
    }

    /// Mueve una pestaña de `from_cell_id` hacia `to_cell_id` (incluso entre ventanas) y colapsa la celda origen si queda vacía.
    pub fn move_tab(
        &mut self,
        from_cell_id: Uuid,
        from_tab_index: usize,
        to_cell_id: Uuid,
    ) -> Result<()> {
        if from_cell_id == to_cell_id {
            return Ok(());
        }

        let target_exists = self
            .windows_mut()
            .any(|w| w.columns.iter().any(|c| c.cells.iter().any(|cell| cell.id == to_cell_id)));
        if !target_exists {
            return Err(ForjaError::LayoutNodeNotFound(to_cell_id));
        }

        let from_in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == from_cell_id));
        let to_in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == to_cell_id));
        let total_main_tabs: usize = self
            .main_window
            .columns
            .iter()
            .flat_map(|c| &c.cells)
            .map(|cell| cell.tabs.len())
            .sum();

        if from_in_main && !to_in_main && total_main_tabs <= 1 {
            return Err(ForjaError::InvalidConfig(
                "no se puede vaciar la ventana principal".into(),
            ));
        }

        let mut extracted: Option<ToolTab> = None;
        for window in self.windows_mut() {
            for col_idx in 0..window.columns.len() {
                if let Some(cell_idx) = window.columns[col_idx]
                    .cells
                    .iter()
                    .position(|c| c.id == from_cell_id)
                {
                    let cell = &mut window.columns[col_idx].cells[cell_idx];
                    if from_tab_index >= cell.tabs.len() {
                        return Err(ForjaError::LayoutNodeNotFound(from_cell_id));
                    }
                    let tab = cell.tabs.remove(from_tab_index);
                    if cell.tabs.is_empty() {
                        window.columns[col_idx].cells.remove(cell_idx);
                        if window.columns[col_idx].cells.is_empty() {
                            window.columns.remove(col_idx);
                        }
                    } else if cell.active_tab_index >= cell.tabs.len() {
                        cell.active_tab_index = cell.tabs.len() - 1;
                    }
                    extracted = Some(tab);
                    break;
                }
            }
            if extracted.is_some() {
                break;
            }
        }

        let tab = extracted.ok_or(ForjaError::LayoutNodeNotFound(from_cell_id))?;
        self.prune_empty_detached_windows();
        self.add_tab(to_cell_id, tab)?;
        self.normalize_weights();
        Ok(())
    }

    /// Reordena una pestaña dentro de la misma celda `cell_id` desde `from_index` hacia `to_index`.
    pub fn reorder_tab(
        &mut self,
        cell_id: Uuid,
        from_index: usize,
        to_index: usize,
    ) -> Result<()> {
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(cell) = col.cells.iter_mut().find(|c| c.id == cell_id) {
                    if from_index >= cell.tabs.len() {
                        return Err(ForjaError::LayoutNodeNotFound(cell_id));
                    }
                    let target = to_index.min(cell.tabs.len().saturating_sub(1));
                    if from_index == target {
                        return Ok(());
                    }
                    let tab = cell.tabs.remove(from_index);
                    cell.tabs.insert(target, tab);
                    cell.active_tab_index = target;
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
    }

    /// Mueve una pestaña a una nueva columna en el borde izquierdo o derecho de `target_window_id`.
    /// Devuelve `Some(new_cell_id)` si se creó la columna, o `None` si la ventana solo tenía esa pestaña.
    pub fn move_tab_to_new_column(
        &mut self,
        from_cell_id: Uuid,
        from_tab_index: usize,
        target_window_id: Uuid,
        edge: ColumnInsertEdge,
    ) -> Result<Option<Uuid>> {
        if self.window_by_id(target_window_id).is_none() {
            return Err(ForjaError::LayoutNodeNotFound(target_window_id));
        }

        let from_in_target = self
            .window_by_id(target_window_id)
            .is_some_and(|w| {
                w.columns
                    .iter()
                    .any(|c| c.cells.iter().any(|cell| cell.id == from_cell_id))
            });
        let (_, _, target_tabs) = self.stats_for_window(target_window_id);
        if from_in_target && target_tabs <= 1 {
            return Ok(None);
        }

        let from_in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == from_cell_id));
        let (_, _, total_main_tabs) = self.window_stats();
        if from_in_main && target_window_id != self.main_window.id && total_main_tabs <= 1 {
            return Err(ForjaError::InvalidConfig(
                "no se puede vaciar la ventana principal".into(),
            ));
        }

        let mut extracted: Option<ToolTab> = None;
        for window in self.windows_mut() {
            for col_idx in 0..window.columns.len() {
                if let Some(cell_idx) = window.columns[col_idx]
                    .cells
                    .iter()
                    .position(|c| c.id == from_cell_id)
                {
                    let cell = &mut window.columns[col_idx].cells[cell_idx];
                    if from_tab_index >= cell.tabs.len() {
                        return Err(ForjaError::LayoutNodeNotFound(from_cell_id));
                    }
                    let tab = cell.tabs.remove(from_tab_index);
                    if cell.tabs.is_empty() {
                        window.columns[col_idx].cells.remove(cell_idx);
                        if window.columns[col_idx].cells.is_empty() {
                            window.columns.remove(col_idx);
                        }
                    } else if cell.active_tab_index >= cell.tabs.len() {
                        cell.active_tab_index = cell.tabs.len() - 1;
                    }
                    extracted = Some(tab);
                    break;
                }
            }
            if extracted.is_some() {
                break;
            }
        }

        let tab = extracted.ok_or(ForjaError::LayoutNodeNotFound(from_cell_id))?;
        self.prune_empty_detached_windows();

        let new_cell_id = Uuid::new_v4();
        let new_col = ColumnNode {
            id: Uuid::new_v4(),
            width_weight: 1.0,
            cells: vec![GridCellNode {
                id: new_cell_id,
                height_weight: 1.0,
                active_tab_index: 0,
                tabs: vec![tab],
            }],
        };

        let target_win = self
            .windows_mut()
            .find(|w| w.id == target_window_id)
            .ok_or(ForjaError::LayoutNodeNotFound(target_window_id))?;

        match edge {
            ColumnInsertEdge::Left => target_win.columns.insert(0, new_col),
            ColumnInsertEdge::Right => target_win.columns.push(new_col),
        }

        self.normalize_weights();
        Ok(Some(new_cell_id))
    }

    /// Mueve una pestaña dividiendo `target_cell_id` verticalmente y colocándola en la nueva celda inferior.
    pub fn move_tab_to_split_cell_below(
        &mut self,
        from_cell_id: Uuid,
        from_tab_index: usize,
        target_cell_id: Uuid,
    ) -> Result<Option<Uuid>> {
        let target_exists = self.windows_mut().any(|w| {
            w.columns
                .iter()
                .any(|c| c.cells.iter().any(|cell| cell.id == target_cell_id))
        });
        if !target_exists {
            return Err(ForjaError::LayoutNodeNotFound(target_cell_id));
        }

        if from_cell_id == target_cell_id {
            let single_tab = self
                .windows_mut()
                .flat_map(|w| &w.columns)
                .flat_map(|c| &c.cells)
                .find(|cell| cell.id == from_cell_id)
                .is_some_and(|cell| cell.tabs.len() <= 1);
            if single_tab {
                return Ok(None);
            }
        }

        let from_in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == from_cell_id));
        let to_in_main = self
            .main_window
            .columns
            .iter()
            .any(|c| c.cells.iter().any(|cell| cell.id == target_cell_id));
        let (_, _, total_main_tabs) = self.window_stats();
        if from_in_main && !to_in_main && total_main_tabs <= 1 {
            return Err(ForjaError::InvalidConfig(
                "no se puede vaciar la ventana principal".into(),
            ));
        }

        let mut extracted: Option<ToolTab> = None;
        for window in self.windows_mut() {
            for col_idx in 0..window.columns.len() {
                if let Some(cell_idx) = window.columns[col_idx]
                    .cells
                    .iter()
                    .position(|c| c.id == from_cell_id)
                {
                    let cell = &mut window.columns[col_idx].cells[cell_idx];
                    if from_tab_index >= cell.tabs.len() {
                        return Err(ForjaError::LayoutNodeNotFound(from_cell_id));
                    }
                    let tab = cell.tabs.remove(from_tab_index);
                    if cell.tabs.is_empty() {
                        window.columns[col_idx].cells.remove(cell_idx);
                        if window.columns[col_idx].cells.is_empty() {
                            window.columns.remove(col_idx);
                        }
                    } else if cell.active_tab_index >= cell.tabs.len() {
                        cell.active_tab_index = cell.tabs.len() - 1;
                    }
                    extracted = Some(tab);
                    break;
                }
            }
            if extracted.is_some() {
                break;
            }
        }

        let tab = extracted.ok_or(ForjaError::LayoutNodeNotFound(from_cell_id))?;
        self.prune_empty_detached_windows();

        let new_cell_id = Uuid::new_v4();
        for window in self.windows_mut() {
            for col in &mut window.columns {
                if let Some(pos) = col.cells.iter().position(|c| c.id == target_cell_id) {
                    let half_weight = col.cells[pos].height_weight * 0.5;
                    col.cells[pos].height_weight = half_weight;
                    col.cells.insert(
                        pos + 1,
                        GridCellNode {
                            id: new_cell_id,
                            height_weight: half_weight,
                            active_tab_index: 0,
                            tabs: vec![tab],
                        },
                    );
                    Self::normalize_window(window);
                    return Ok(Some(new_cell_id));
                }
            }
        }

        Err(ForjaError::LayoutNodeNotFound(target_cell_id))
    }

    /// Re-escala pesos de columnas y celdas para garantizar suma >= 1.0 y evitar espacios vacíos en Flexbox.
    fn normalize_weights(&mut self) {
        for window in self.windows_mut() {
            Self::normalize_window(window);
        }
    }

    fn normalize_window(window: &mut WindowNode) {
        if !window.columns.is_empty() {
            let target_sum = window.columns.len() as f32;
            let current_sum: f32 = window.columns.iter().map(|c| c.width_weight.max(0.05)).sum();
            let factor = target_sum / current_sum.max(0.05);
            for col in &mut window.columns {
                col.width_weight = (col.width_weight.max(0.05) * factor).max(0.1);
            }
        }
        for col in &mut window.columns {
            if !col.cells.is_empty() {
                let target_sum = col.cells.len() as f32;
                let current_sum: f32 =
                    col.cells.iter().map(|c| c.height_weight.max(0.05)).sum();
                let factor = target_sum / current_sum.max(0.05);
                for cell in &mut col.cells {
                    cell.height_weight = (cell.height_weight.max(0.05) * factor).max(0.1);
                }
            }
        }
    }

    /// Cierra y elimina una ventana desacoplada del layout.
    pub fn close_detached_window(&mut self, detached_window_id: Uuid) -> Result<()> {
        let Some(pos) = self
            .detached_windows
            .iter()
            .position(|w| w.id == detached_window_id)
        else {
            return Err(ForjaError::LayoutNodeNotFound(detached_window_id));
        };
        self.detached_windows.remove(pos);
        Ok(())
    }

    fn windows_mut(&mut self) -> impl Iterator<Item = &mut WindowNode> {
        std::iter::once(&mut self.main_window).chain(self.detached_windows.iter_mut())
    }
}

impl ToolTab {
    /// Crea un `ToolTab::MarkdownEditor` vacío con un `editor_id` único.
    pub fn empty_markdown_editor() -> Self {
        Self::MarkdownEditor {
            editor_id: Uuid::new_v4(),
            open_files: Vec::new(),
            active_file_index: 0,
            mode: MarkdownViewMode::Split,
            path: None,
        }
    }

    /// Crea un `ToolTab::MarkdownEditor` con un archivo inicial abierto.
    pub fn markdown_editor_with_file(path: impl Into<String>, mode: MarkdownViewMode) -> Self {
        Self::MarkdownEditor {
            editor_id: Uuid::new_v4(),
            open_files: vec![path.into()],
            active_file_index: 0,
            mode,
            path: None,
        }
    }

    /// Devuelve el `editor_id` si la pestaña es `ToolTab::MarkdownEditor`.
    pub fn markdown_editor_id(&self) -> Option<Uuid> {
        match self {
            Self::MarkdownEditor { editor_id, .. } => Some(*editor_id),
            _ => None,
        }
    }

    /// Devuelve `(editor_id, open_files, active_file_index, mode)` normalizados para `ToolTab::MarkdownEditor`.
    pub fn markdown_editor_files(&self) -> Option<(Uuid, Vec<String>, usize, MarkdownViewMode)> {
        match self {
            Self::MarkdownEditor {
                editor_id,
                open_files,
                active_file_index,
                mode,
                path,
            } => {
                if open_files.is_empty() {
                    if let Some(legacy_path) = path {
                        return Some((*editor_id, vec![legacy_path.clone()], 0, *mode));
                    }
                    return Some((*editor_id, Vec::new(), 0, *mode));
                }
                let clamped = (*active_file_index).min(open_files.len().saturating_sub(1));
                Some((*editor_id, open_files.clone(), clamped, *mode))
            }
            _ => None,
        }
    }

    fn normalize_markdown_editor(&mut self) {
        if let Self::MarkdownEditor {
            open_files,
            active_file_index,
            path,
            ..
        } = self
        {
            if open_files.is_empty()
                && let Some(legacy_path) = path.take()
            {
                open_files.push(legacy_path);
                *active_file_index = 0;
            } else {
                *path = None;
                if !open_files.is_empty() {
                    *active_file_index = (*active_file_index).min(open_files.len() - 1);
                } else {
                    *active_file_index = 0;
                }
            }
        }
    }

    fn upsert_markdown_editor_file(&mut self, file_path: String) {
        self.normalize_markdown_editor();
        if let Self::MarkdownEditor {
            open_files,
            active_file_index,
            ..
        } = self
        {
            if let Some(existing_idx) = open_files.iter().position(|p| p == &file_path) {
                *active_file_index = existing_idx;
            } else {
                open_files.push(file_path);
                *active_file_index = open_files.len() - 1;
            }
        }
    }

    /// Crea un `ToolTab::CodeEditor` vacío con un `editor_id` único.
    pub fn empty_code_editor() -> Self {
        Self::CodeEditor {
            editor_id: Uuid::new_v4(),
            open_files: Vec::new(),
            active_file_index: 0,
            path: None,
            cursor_line: None,
        }
    }

    /// Crea un `ToolTab::CodeEditor` con un archivo inicial abierto.
    pub fn code_editor_with_file(path: impl Into<String>, cursor_line: Option<usize>) -> Self {
        Self::CodeEditor {
            editor_id: Uuid::new_v4(),
            open_files: vec![CodeEditorFile {
                path: path.into(),
                cursor_line,
            }],
            active_file_index: 0,
            path: None,
            cursor_line: None,
        }
    }

    /// Devuelve el `editor_id` si la pestaña es `ToolTab::CodeEditor`.
    pub fn code_editor_id(&self) -> Option<Uuid> {
        match self {
            Self::CodeEditor { editor_id, .. } => Some(*editor_id),
            _ => None,
        }
    }

    /// Devuelve `(editor_id, open_files, active_file_index)` normalizados para `ToolTab::CodeEditor`.
    pub fn code_editor_files(&self) -> Option<(Uuid, Vec<CodeEditorFile>, usize)> {
        match self {
            Self::CodeEditor {
                editor_id,
                open_files,
                active_file_index,
                path,
                cursor_line,
            } => {
                if open_files.is_empty() {
                    if let Some(legacy_path) = path {
                        return Some((
                            *editor_id,
                            vec![CodeEditorFile {
                                path: legacy_path.clone(),
                                cursor_line: *cursor_line,
                            }],
                            0,
                        ));
                    }
                    return Some((*editor_id, Vec::new(), 0));
                }
                let clamped = (*active_file_index).min(open_files.len().saturating_sub(1));
                Some((*editor_id, open_files.clone(), clamped))
            }
            _ => None,
        }
    }

    fn normalize_code_editor(&mut self) {
        if let Self::CodeEditor {
            open_files,
            active_file_index,
            path,
            cursor_line,
            ..
        } = self
        {
            if open_files.is_empty()
                && let Some(legacy_path) = path.take()
            {
                open_files.push(CodeEditorFile {
                    path: legacy_path,
                    cursor_line: cursor_line.take(),
                });
                *active_file_index = 0;
            } else {
                *path = None;
                *cursor_line = None;
                if !open_files.is_empty() {
                    *active_file_index = (*active_file_index).min(open_files.len() - 1);
                } else {
                    *active_file_index = 0;
                }
            }
        }
    }

    fn upsert_code_editor_file(&mut self, file_path: String, new_cursor_line: Option<usize>) {
        self.normalize_code_editor();
        if let Self::CodeEditor {
            open_files,
            active_file_index,
            ..
        } = self
        {
            if let Some(existing_idx) = open_files.iter().position(|f| f.path == file_path) {
                if let Some(line) = new_cursor_line {
                    open_files[existing_idx].cursor_line = Some(line);
                }
                *active_file_index = existing_idx;
            } else {
                open_files.push(CodeEditorFile {
                    path: file_path,
                    cursor_line: new_cursor_line,
                });
                *active_file_index = open_files.len() - 1;
            }
        }
    }

    /// Indica si la herramienta solo debe tener una instancia abierta en el workspace.
    pub fn is_singleton(&self) -> bool {
        matches!(
            self,
            Self::ProcessOrchestrator { .. }
                | Self::GitVisual { .. }
                | Self::DockerManager
                | Self::Todo
        )
    }

    /// Indica si dos pestañas representan la misma herramienta singleton (ignorando sus parámetros).
    pub fn matches_singleton(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::ProcessOrchestrator { .. }, Self::ProcessOrchestrator { .. })
                | (Self::GitVisual { .. }, Self::GitVisual { .. })
                | (Self::DockerManager, Self::DockerManager)
                | (Self::Todo, Self::Todo)
        )
    }

    pub fn display_title(&self) -> String {
        match self {
            Self::Chat { .. } => "Chat".into(),
            Self::MarkdownEditor { .. } => "Markdown".into(),
            Self::CodeEditor { .. } => "Editor".into(),
            Self::GitVisual { .. } => "Git".into(),
            Self::Terminal { .. } => "Terminal".into(),
            Self::ProcessOrchestrator { .. } => "Procesos".into(),
            Self::ChromiumBrowser { debug_port, .. } => format!("Browser :{debug_port}"),
            Self::MobileEmulator { platform, .. } => format!("Mobile ({platform})"),
            Self::FileManager { .. } => "Archivos".into(),
            Self::DatabaseClient { .. } => "Bases de datos".into(),
            Self::DockerManager => "Docker".into(),
            Self::MediaPdfViewer { path } => format!("Media: {}", short_name(path)),
            Self::RestClient { .. } => "REST Client".into(),
            Self::Todo => "TODO".into(),
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            Self::Chat { .. } => "AGENT",
            Self::MarkdownEditor { .. } => "MARKDOWN",
            Self::CodeEditor { .. } => "CODE",
            Self::GitVisual { .. } => "GIT",
            Self::Terminal { .. } => "PTY",
            Self::ProcessOrchestrator { .. } => "MPROCS",
            Self::ChromiumBrowser { .. } => "CDP PANEL",
            Self::MobileEmulator { .. } => "MOBILE",
            Self::FileManager { .. } => "FILES",
            Self::DatabaseClient { .. } => "DATA",
            Self::DockerManager => "DOCKER",
            Self::MediaPdfViewer { .. } => "MEDIA",
            Self::RestClient { .. } => "HTTP",
            Self::Todo => "TODO",
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::Chat { session_id } => format!("Sesión de chat: {session_id}"),
            Self::MarkdownEditor { .. } => match self.markdown_editor_files() {
                Some((_, files, idx, mode)) => match files.get(idx) {
                    Some(path) => format!("Archivo: {path} (modo {mode:?})"),
                    None => "Markdown sin archivos abiertos".into(),
                },
                None => "Markdown sin archivos abiertos".into(),
            },
            Self::CodeEditor { .. } => match self.code_editor_files() {
                Some((_, files, idx)) => match files.get(idx) {
                    Some(file) => match file.cursor_line {
                        Some(line) => format!("Archivo: {} (línea {line})", file.path),
                        None => format!("Archivo: {}", file.path),
                    },
                    None => "Editor sin archivos abiertos".into(),
                },
                None => "Editor sin archivos abiertos".into(),
            },
            Self::GitVisual { repository_id } => format!("Repositorio Git: {repository_id}"),
            Self::Terminal { pty_id, title, .. } => format!("Terminal PTY '{title}' ({pty_id})"),
            Self::ProcessOrchestrator { workspace_id } => {
                format!("Orquestador de procesos del workspace '{workspace_id}'")
            }
            Self::ChromiumBrowser { url, debug_port } => {
                format!("Panel de control/red/consola CDP en :{debug_port} -> {url}")
            }
            Self::MobileEmulator { device_id, platform } => {
                format!("Emulador {platform}: {device_id}")
            }
            Self::FileManager { current_path, .. } => format!("Directorio activo: {current_path}"),
            Self::DatabaseClient { connection_id, .. } => {
                format!("Conexión de BD: {connection_id}")
            }
            Self::DockerManager => "Orquestador de contenedores Docker/Compose".into(),
            Self::MediaPdfViewer { path } => format!("Visualizador multimedia/PDF: {path}"),
            Self::RestClient { active_collection_id } => match active_collection_id {
                Some(id) => format!("Colección REST activa: {id}"),
                None => "Cliente HTTP/REST listo".into(),
            },
            Self::Todo => "Lista de notas y tareas TODO".into(),
        }
    }
}

fn short_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_roundtrip_and_splits() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let col_id = layout.main_window.columns[0].id;
        let cell_id = layout.main_window.columns[0].cells[0].id;

        let new_col = layout
            .split_column(
                col_id,
                ToolTab::Terminal {
                    pty_id: Uuid::new_v4(),
                    title: "zsh".into(),
                    cwd: None,
                },
            )
            .unwrap();
        assert_eq!(layout.main_window.columns.len(), 2);
        assert_eq!(layout.main_window.columns[1].id, new_col);

        let new_cell = layout
            .split_cell(
                cell_id,
                ToolTab::ChromiumBrowser {
                    url: "http://localhost:3000".into(),
                    debug_port: 9222,
                },
            )
            .unwrap();
        assert_eq!(layout.main_window.columns[0].cells.len(), 2);

        let tab_idx = layout.add_tab(new_cell, ToolTab::DockerManager).unwrap();
        assert_eq!(tab_idx, 1);

        let json = serde_json::to_string(&layout).unwrap();
        let restored: WorkspaceLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(layout, restored);
    }

    #[test]
    fn select_close_and_weight_adjustments() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let col_id = layout.main_window.columns[0].id;
        let cell_id = layout.main_window.columns[0].cells[0].id;

        // No debe cerrar la única pestaña de la única celda
        layout.close_tab(cell_id, 0).unwrap();
        assert_eq!(layout.window_stats(), (1, 1, 1));

        let new_col = layout
            .split_column(col_id, ToolTab::DockerManager)
            .unwrap();
        let new_cell = layout.main_window.columns[1].cells[0].id;
        layout
            .add_tab(new_cell, ToolTab::RestClient { active_collection_id: None })
            .unwrap();
        assert_eq!(layout.window_stats(), (2, 2, 3));

        layout.select_tab(new_cell, 0).unwrap();
        assert_eq!(layout.main_window.columns[1].cells[0].active_tab_index, 0);

        layout.adjust_column_weight(new_col, 1.0).unwrap();
        assert!(layout.main_window.columns[1].width_weight > 1.0);
        layout.adjust_cell_weight(new_cell, -10.0).unwrap();
        assert_eq!(layout.main_window.columns[1].cells[0].height_weight, 0.2);

        // Cerrar todas las pestañas de la segunda celda colapsa la celda y la columna
        layout.close_tab(new_cell, 1).unwrap();
        layout.close_tab(new_cell, 0).unwrap();
        assert_eq!(layout.window_stats(), (1, 1, 1));
    }

    #[test]
    fn detach_reattach_and_close_detached_windows() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let col_id = layout.main_window.columns[0].id;
        let cell_id = layout.main_window.columns[0].cells[0].id;

        // Protege la última pestaña de la ventana principal
        assert!(layout.detach_tab(cell_id, 0).is_err());

        layout.split_column(col_id, ToolTab::DockerManager).unwrap();
        let second_cell = layout.main_window.columns[1].cells[0].id;
        let detached_id = layout.detach_tab(second_cell, 0).unwrap();

        assert_eq!(layout.window_stats(), (1, 1, 1));
        assert_eq!(layout.detached_windows.len(), 1);
        assert_eq!(layout.stats_for_window(detached_id), (1, 1, 1));

        layout.reattach_window(detached_id).unwrap();
        assert!(layout.detached_windows.is_empty());
        assert_eq!(layout.window_stats(), (2, 2, 2));

        let second_cell_again = layout.main_window.columns[1].cells[0].id;
        let detached_id_2 = layout.detach_tab(second_cell_again, 0).unwrap();
        layout.close_detached_window(detached_id_2).unwrap();
        assert!(layout.detached_windows.is_empty());
    }

    #[::core::prelude::v1::test]
    fn moves_tab_between_cells_and_collapses_empty_source() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let first_col = layout.main_window.columns[0].id;
        let first_cell = layout.main_window.columns[0].cells[0].id;

        layout.split_column(first_col, ToolTab::DockerManager).unwrap();
        let second_cell = layout.main_window.columns[1].cells[0].id;
        layout
            .add_tab(second_cell, ToolTab::RestClient { active_collection_id: None })
            .unwrap();

        // Mover DockerManager desde second_cell hacia first_cell
        layout.move_tab(second_cell, 0, first_cell).unwrap();
        assert_eq!(layout.main_window.columns[0].cells[0].tabs.len(), 2);
        assert_eq!(layout.main_window.columns[1].cells[0].tabs.len(), 1);

        // Mover la última pestaña de second_cell hacia first_cell colapsa la segunda columna
        layout.move_tab(second_cell, 0, first_cell).unwrap();
        assert_eq!(layout.window_stats(), (1, 1, 3));
    }

    #[test]
    fn moves_tab_to_new_left_and_right_columns() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let win_id = layout.main_window.id;
        let first_cell = layout.main_window.columns[0].cells[0].id;
        layout.add_tab(first_cell, ToolTab::DockerManager).unwrap();
        layout
            .add_tab(first_cell, ToolTab::RestClient { active_collection_id: None })
            .unwrap();

        let left_cell = layout
            .move_tab_to_new_column(first_cell, 1, win_id, ColumnInsertEdge::Left)
            .unwrap()
            .unwrap();
        assert_eq!(layout.window_stats(), (2, 2, 3));
        assert_eq!(layout.main_window.columns[0].cells[0].id, left_cell);

        let right_cell = layout
            .move_tab_to_new_column(first_cell, 1, win_id, ColumnInsertEdge::Right)
            .unwrap()
            .unwrap();
        assert_eq!(layout.window_stats(), (3, 3, 3));
        assert_eq!(layout.main_window.columns[2].cells[0].id, right_cell);
    }

    #[test]
    fn moves_tab_to_split_cell_below() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let first_cell = layout.main_window.columns[0].cells[0].id;
        layout.add_tab(first_cell, ToolTab::DockerManager).unwrap();

        let lower_cell = layout
            .move_tab_to_split_cell_below(first_cell, 1, first_cell)
            .unwrap()
            .unwrap();

        assert_eq!(layout.window_stats(), (1, 2, 2));
        assert_eq!(layout.main_window.columns[0].cells[1].id, lower_cell);
    }

    #[test]
    fn splits_column_to_the_left() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let first_col = layout.main_window.columns[0].id;
        let left_col = layout
            .split_column_left(first_col, ToolTab::DockerManager)
            .unwrap();
        assert_eq!(layout.window_stats(), (2, 2, 2));
        assert_eq!(layout.main_window.columns[0].id, left_col);
        assert_eq!(layout.main_window.columns[1].id, first_col);
    }

    #[test]
    fn normalizes_weights_after_split_and_close() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let col0 = layout.main_window.columns[0].id;
        let col1 = layout.split_column(col0, ToolTab::DockerManager).unwrap();
        let col2 = layout.split_column(col1, ToolTab::DockerManager).unwrap();
        let cell2 = layout
            .main_window
            .columns
            .iter()
            .find(|c| c.id == col2)
            .unwrap()
            .cells[0]
            .id;

        layout.close_tab(cell2, 0).unwrap();
        let sum: f32 = layout
            .main_window
            .columns
            .iter()
            .map(|c| c.width_weight)
            .sum();
        assert!(sum >= 1.9, "la suma de pesos debe normalizarse, fue {sum}");
    }

    #[test]
    fn resizes_adjacent_columns_and_cells_preserving_sum() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let col0 = layout.main_window.columns[0].id;
        let col1 = layout.split_column(col0, ToolTab::DockerManager).unwrap();
        let initial_col_sum =
            layout.main_window.columns[0].width_weight + layout.main_window.columns[1].width_weight;

        layout.resize_adjacent_columns(col0, col1, 0.3).unwrap();
        let after_col_sum =
            layout.main_window.columns[0].width_weight + layout.main_window.columns[1].width_weight;
        assert!((initial_col_sum - after_col_sum).abs() < 0.001);
        assert!(layout.main_window.columns[0].width_weight > layout.main_window.columns[1].width_weight);

        let top_cell = layout.main_window.columns[0].cells[0].id;
        let bot_cell = layout.split_cell(top_cell, ToolTab::DockerManager).unwrap();
        let initial_cell_sum = layout.main_window.columns[0].cells[0].height_weight
            + layout.main_window.columns[0].cells[1].height_weight;

        layout.resize_adjacent_cells(top_cell, bot_cell, -0.2).unwrap();
        let after_cell_sum = layout.main_window.columns[0].cells[0].height_weight
            + layout.main_window.columns[0].cells[1].height_weight;
        assert!((initial_cell_sum - after_cell_sum).abs() < 0.001);
        assert!(
            layout.main_window.columns[0].cells[0].height_weight
                < layout.main_window.columns[0].cells[1].height_weight
        );
    }

    #[test]
    fn reorder_tab_moves_tabs_within_cell() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        layout.add_tab(cell_id, ToolTab::DockerManager).unwrap();
        layout
            .add_tab(
                cell_id,
                ToolTab::RestClient {
                    active_collection_id: None,
                },
            )
            .unwrap();
        // Tabs: [0: FileManager, 1: DockerManager, 2: RestClient]
        layout.reorder_tab(cell_id, 0, 2).unwrap();
        let cell = &layout.main_window.columns[0].cells[0];
        assert!(matches!(cell.tabs[0], ToolTab::DockerManager));
        assert!(matches!(cell.tabs[1], ToolTab::RestClient { .. }));
        assert!(matches!(cell.tabs[2], ToolTab::FileManager { .. }));
        assert_eq!(cell.active_tab_index, 2);

        // Move backward + clamp to_index
        layout.reorder_tab(cell_id, 2, 0).unwrap();
        let cell = &layout.main_window.columns[0].cells[0];
        assert!(matches!(cell.tabs[0], ToolTab::FileManager { .. }));
        assert_eq!(cell.active_tab_index, 0);

        layout.reorder_tab(cell_id, 0, usize::MAX).unwrap();
        let cell = &layout.main_window.columns[0].cells[0];
        assert!(matches!(cell.tabs[2], ToolTab::FileManager { .. }));
        assert_eq!(cell.active_tab_index, 2);
    }

    #[test]
    fn persists_and_deserializes_window_bounds_with_display_and_state() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let main_id = layout.main_window.id;
        let bounds = WindowBounds {
            x: 120.0,
            y: 80.0,
            width: 1440.0,
            height: 900.0,
            display_uuid: Some("11111111-2222-3333-4444-555555555555".into()),
            state: WindowPlacementState::Maximized,
        };
        assert!(layout.set_window_bounds(main_id, bounds.clone()));
        assert!(!layout.set_window_bounds(main_id, bounds.clone()));

        let json = serde_json::to_string(&layout).unwrap();
        let restored: WorkspaceLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.main_window.bounds, Some(bounds));

        // Retrocompatibilidad con JSON antiguo sin `display_uuid` ni `state`
        let legacy: WindowBounds =
            serde_json::from_str(r#"{"x":10.0,"y":20.0,"width":800.0,"height":600.0}"#).unwrap();
        assert_eq!(legacy.display_uuid, None);
        assert_eq!(legacy.state, WindowPlacementState::Windowed);
    }

    #[test]
    fn prunes_empty_detached_windows_on_close_and_detach() {
        let mut layout = WorkspaceLayout::default_for_workspace("Forja Test", "/tmp/repo");
        let main_cell = layout.main_window.columns[0].cells[0].id;
        layout.add_tab(main_cell, ToolTab::DockerManager).unwrap();

        let detached_id = layout.detach_tab(main_cell, 1).unwrap();
        assert_eq!(layout.detached_windows.len(), 1);

        let detached_cell = layout.detached_windows[0].columns[0].cells[0].id;
        layout.close_tab(detached_cell, 0).unwrap();
        assert!(
            layout.detached_windows.is_empty(),
            "al cerrar la última pestaña de una ventana desacoplada debe eliminarse la ventana"
        );

        // Si se desacopla la última pestaña de una ventana desacoplada, la fuente vacía debe podarse
        layout.add_tab(main_cell, ToolTab::DockerManager).unwrap();
        let d1 = layout.detach_tab(main_cell, 1).unwrap();
        let d1_cell = layout.window_by_id(d1).unwrap().columns[0].cells[0].id;
        let d2 = layout.detach_tab(d1_cell, 0).unwrap();
        assert_eq!(layout.detached_windows.len(), 1);
        assert_eq!(layout.detached_windows[0].id, d2);

        // Poda de ventanas huérfanas heredadas
        layout.detached_windows.push(WindowNode {
            id: detached_id,
            title: "Orphan".into(),
            bounds: None,
            columns: vec![],
        });
        assert!(layout.prune_empty_detached_windows());
        assert_eq!(layout.detached_windows.len(), 1);
    }

    #[test]
    fn persists_file_manager_view_mode_and_expanded_dirs_per_tab() {
        let legacy_json = r#"{"type":"FileManager","data":{"current_path":"src"}}"#;
        let legacy_tab: ToolTab = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(
            legacy_tab,
            ToolTab::FileManager {
                current_path: "src".into(),
                view_mode: FileManagerViewMode::Columns,
                expanded_dirs: Vec::new(),
            }
        );

        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        layout
            .add_tab(
                cell_id,
                ToolTab::FileManager {
                    current_path: "crates".into(),
                    view_mode: FileManagerViewMode::Columns,
                    expanded_dirs: Vec::new(),
                },
            )
            .unwrap();

        assert_eq!(
            layout.toggle_file_manager_view_mode(cell_id, 0).unwrap(),
            FileManagerViewMode::Tree
        );
        assert!(
            layout
                .toggle_file_manager_expanded_dir(cell_id, 0, "/tmp/src".into())
                .unwrap()
        );

        let serialized = serde_json::to_string(&layout).unwrap();
        let restored: WorkspaceLayout = serde_json::from_str(&serialized).unwrap();
        let tabs = &restored.main_window.columns[0].cells[0].tabs;
        assert_eq!(
            tabs[0],
            ToolTab::FileManager {
                current_path: ".".into(),
                view_mode: FileManagerViewMode::Tree,
                expanded_dirs: vec!["/tmp/src".into()],
            }
        );
        assert_eq!(
            tabs[1],
            ToolTab::FileManager {
                current_path: "crates".into(),
                view_mode: FileManagerViewMode::Columns,
                expanded_dirs: Vec::new(),
            }
        );
    }

    #[test]
    fn collapses_all_file_manager_expanded_dirs() {
        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        layout
            .add_tab(
                cell_id,
                ToolTab::FileManager {
                    current_path: "crates".into(),
                    view_mode: FileManagerViewMode::Tree,
                    expanded_dirs: Vec::new(),
                },
            )
            .unwrap();

        layout
            .toggle_file_manager_expanded_dir(cell_id, 0, "/tmp/src".into())
            .unwrap();
        layout
            .toggle_file_manager_expanded_dir(cell_id, 0, "/tmp/src/nested".into())
            .unwrap();
        layout
            .toggle_file_manager_expanded_dir(cell_id, 1, "/tmp/crates".into())
            .unwrap();

        layout.collapse_all_file_manager_dirs(cell_id, 0).unwrap();

        let tabs = &layout.main_window.columns[0].cells[0].tabs;
        assert_eq!(
            tabs[0],
            ToolTab::FileManager {
                current_path: ".".into(),
                view_mode: FileManagerViewMode::Columns,
                expanded_dirs: Vec::new(),
            }
        );
        assert_eq!(
            tabs[1],
            ToolTab::FileManager {
                current_path: "crates".into(),
                view_mode: FileManagerViewMode::Tree,
                expanded_dirs: vec!["/tmp/crates".into()],
            }
        );

        let err = layout.collapse_all_file_manager_dirs(Uuid::new_v4(), 0);
        assert!(matches!(err, Err(ForjaError::LayoutNodeNotFound(_))));
    }

    #[test]
    fn persists_terminal_cwd_and_supports_legacy_json() {
        let pty_id = Uuid::new_v4();
        let legacy_json = format!(
            r#"{{"type":"Terminal","data":{{"pty_id":"{pty_id}","title":"zsh"}}}}"#
        );
        let legacy_tab: ToolTab = serde_json::from_str(&legacy_json).unwrap();
        assert_eq!(
            legacy_tab,
            ToolTab::Terminal {
                pty_id,
                title: "zsh".into(),
                cwd: None,
            }
        );

        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        layout.add_tab(cell_id, legacy_tab).unwrap();

        assert!(layout.set_terminal_cwd(pty_id, "/tmp/demo".into()));
        assert!(!layout.set_terminal_cwd(pty_id, "/tmp/demo".into()));

        let serialized = serde_json::to_string(&layout).unwrap();
        let restored: WorkspaceLayout = serde_json::from_str(&serialized).unwrap();
        assert_eq!(
            restored.main_window.columns[0].cells[0].tabs[1],
            ToolTab::Terminal {
                pty_id,
                title: "zsh".into(),
                cwd: Some("/tmp/demo".into()),
            }
        );
    }

    #[test]
    fn code_editor_tab_title_and_legacy_deserialization() {
        let empty = ToolTab::empty_code_editor();
        assert_eq!(empty.display_title(), "Editor");

        let legacy_json = r#"{"type":"CodeEditor","data":{"path":"Cargo.toml","cursor_line":1}}"#;
        let legacy_tab: ToolTab = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy_tab.display_title(), "Editor");
        let (_, files, active_idx) = legacy_tab.code_editor_files().unwrap();
        assert_eq!(active_idx, 0);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "Cargo.toml");
        assert_eq!(files[0].cursor_line, Some(1));
    }

    #[test]
    fn open_file_in_code_editor_reuses_and_routes_to_preferred_editor() {
        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let col_id = layout.main_window.columns[0].id;
        let cell1 = layout.main_window.columns[0].cells[0].id;

        // Sin editores abiertos: crea uno nuevo en cell1
        let (opened_cell, ed1) = layout
            .open_file_in_code_editor("src/main.rs".into(), Some(1), None, cell1)
            .unwrap();
        assert_eq!(opened_cell, cell1);

        // Abre otro archivo sin especificar editor: reutiliza ed1 y no duplica pestañas del grid
        let (opened_cell2, ed1_again) = layout
            .open_file_in_code_editor("Cargo.toml".into(), Some(1), None, cell1)
            .unwrap();
        assert_eq!(opened_cell2, cell1);
        assert_eq!(ed1_again, ed1);
        assert_eq!(layout.main_window.columns[0].cells[0].tabs.len(), 2);

        // Abrir el mismo archivo selecciona el tab interno sin duplicarlo
        let (_, ed1_dup) = layout
            .open_file_in_code_editor("src/main.rs".into(), Some(10), None, cell1)
            .unwrap();
        assert_eq!(ed1_dup, ed1);
        let (_, files, active_idx) = layout.main_window.columns[0].cells[0].tabs[1]
            .code_editor_files()
            .unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(active_idx, 0);
        assert_eq!(files[0].cursor_line, Some(10));

        // Segundo editor en otra columna: enruta al preferred_editor_id
        let ed2_tab = ToolTab::empty_code_editor();
        let ed2 = ed2_tab.code_editor_id().unwrap();
        let new_col = layout.split_column(col_id, ed2_tab).unwrap();
        let cell2 = layout
            .main_window
            .columns
            .iter()
            .find(|c| c.id == new_col)
            .unwrap()
            .cells[0]
            .id;

        let (routed_cell, routed_ed) = layout
            .open_file_in_code_editor("README.md".into(), Some(1), Some(ed2), cell1)
            .unwrap();
        assert_eq!(routed_cell, cell2);
        assert_eq!(routed_ed, ed2);

        // Si preferred_editor_id ya no existe, hace fallback a un editor abierto existente
        let missing_id = Uuid::new_v4();
        let (_, fallback_ed) = layout
            .open_file_in_code_editor("lib.rs".into(), Some(1), Some(missing_id), cell1)
            .unwrap();
        assert!(fallback_ed == ed1 || fallback_ed == ed2);
    }

    #[test]
    fn select_and_close_code_editor_file_adjusts_active_index() {
        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        let (_, ed_id) = layout
            .open_file_in_code_editor("a.rs".into(), None, None, cell_id)
            .unwrap();
        layout
            .open_file_in_code_editor("b.rs".into(), None, Some(ed_id), cell_id)
            .unwrap();
        layout
            .open_file_in_code_editor("c.rs".into(), None, Some(ed_id), cell_id)
            .unwrap();

        layout.select_code_editor_file(ed_id, 2).unwrap();
        let closed = layout.close_code_editor_file(ed_id, 0).unwrap();
        assert_eq!(closed.as_deref(), Some("a.rs"));
        let (_, files, active_idx) = layout.main_window.columns[0].cells[0].tabs[1]
            .code_editor_files()
            .unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(active_idx, 1);

        let closed_last = layout.close_code_editor_file(ed_id, 1).unwrap();
        assert_eq!(closed_last.as_deref(), Some("c.rs"));
        let (_, files, active_idx) = layout.main_window.columns[0].cells[0].tabs[1]
            .code_editor_files()
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(active_idx, 0);
    }

    #[test]
    fn rename_code_editor_file_updates_path_and_deduplicates() {
        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        let (_, ed_id) = layout
            .open_file_in_code_editor("untitled:1".into(), Some(1), None, cell_id)
            .unwrap();
        layout
            .open_file_in_code_editor("existing.rs".into(), Some(1), Some(ed_id), cell_id)
            .unwrap();

        layout
            .rename_code_editor_file(ed_id, "untitled:1", "new_file.rs".into())
            .unwrap();
        let (_, files, active_idx) = layout.main_window.columns[0].cells[0].tabs[1]
            .code_editor_files()
            .unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "new_file.rs");
        assert_eq!(active_idx, 0);

        layout
            .rename_code_editor_file(ed_id, "new_file.rs", "existing.rs".into())
            .unwrap();
        let (_, files, active_idx) = layout.main_window.columns[0].cells[0].tabs[1]
            .code_editor_files()
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "existing.rs");
        assert_eq!(active_idx, 0);
    }

    #[test]
    fn open_file_in_markdown_editor_reuses_and_routes_to_preferred_editor() {
        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell1 = layout.main_window.columns[0].cells[0].id;
        let (opened_cell1, md1) = layout
            .open_file_in_markdown_editor("README.md".into(), None, cell1)
            .unwrap();
        assert_eq!(opened_cell1, cell1);

        let (opened_cell2, md1_again) = layout
            .open_file_in_markdown_editor("CHANGELOG.md".into(), None, cell1)
            .unwrap();
        assert_eq!(opened_cell2, cell1);
        assert_eq!(md1_again, md1);

        let (opened_cell3, md1_dedup) = layout
            .open_file_in_markdown_editor("README.md".into(), None, cell1)
            .unwrap();
        assert_eq!(opened_cell3, cell1);
        assert_eq!(md1_dedup, md1);
        let (_, files, active_idx, _) = layout.main_window.columns[0].cells[0].tabs[1]
            .markdown_editor_files()
            .unwrap();
        assert_eq!(files, vec!["README.md".to_string(), "CHANGELOG.md".to_string()]);
        assert_eq!(active_idx, 0);

        let md2_tab = ToolTab::empty_markdown_editor();
        let md2 = md2_tab.markdown_editor_id().unwrap();
        layout.add_tab(cell1, md2_tab).unwrap();

        let (_, routed_ed) = layout
            .open_file_in_markdown_editor("GUIDE.md".into(), Some(md2), cell1)
            .unwrap();
        assert_eq!(routed_ed, md2);

        let missing_id = Uuid::new_v4();
        let (_, fallback_ed) = layout
            .open_file_in_markdown_editor("NOTES.md".into(), Some(missing_id), cell1)
            .unwrap();
        assert_eq!(fallback_ed, md2);
    }

    #[test]
    fn select_close_rename_and_mode_markdown_editor_file() {
        let mut layout = WorkspaceLayout::default_for_workspace("test", ".");
        let cell_id = layout.main_window.columns[0].cells[0].id;
        let (_, md_id) = layout
            .open_file_in_markdown_editor("a.md".into(), None, cell_id)
            .unwrap();
        layout
            .open_file_in_markdown_editor("b.md".into(), Some(md_id), cell_id)
            .unwrap();
        layout
            .open_file_in_markdown_editor("c.md".into(), Some(md_id), cell_id)
            .unwrap();

        layout.select_markdown_editor_file(md_id, 2).unwrap();
        let closed = layout.close_markdown_editor_file(md_id, 0).unwrap();
        assert_eq!(closed.as_deref(), Some("a.md"));
        let (_, files, active_idx, mode) = layout.main_window.columns[0].cells[0].tabs[1]
            .markdown_editor_files()
            .unwrap();
        assert_eq!(files, vec!["b.md".to_string(), "c.md".to_string()]);
        assert_eq!(active_idx, 1);
        assert_eq!(mode, MarkdownViewMode::Split);

        layout
            .set_markdown_mode_by_id(md_id, MarkdownViewMode::Preview)
            .unwrap();
        let (_, _, _, mode) = layout.main_window.columns[0].cells[0].tabs[1]
            .markdown_editor_files()
            .unwrap();
        assert_eq!(mode, MarkdownViewMode::Preview);

        layout
            .rename_markdown_editor_file(md_id, "b.md", "c.md".into())
            .unwrap();
        let (_, files, active_idx, _) = layout.main_window.columns[0].cells[0].tabs[1]
            .markdown_editor_files()
            .unwrap();
        assert_eq!(files, vec!["c.md".to_string()]);
        assert_eq!(active_idx, 0);
    }

    #[test]
    fn markdown_editor_title_and_legacy_deserialization() {
        let tab = ToolTab::empty_markdown_editor();
        assert_eq!(tab.display_title(), "Markdown");

        let legacy_json = r#"{"type":"MarkdownEditor","data":{"path":"README.md","mode":"Raw"}}"#;
        let parsed: ToolTab = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.display_title(), "Markdown");
        let (_, files, active_idx, mode) = parsed.markdown_editor_files().unwrap();
        assert_eq!(files, vec!["README.md".to_string()]);
        assert_eq!(active_idx, 0);
        assert_eq!(mode, MarkdownViewMode::Raw);
    }

    #[test]
    fn singleton_helpers_identify_single_instance_tools() {
        let proc_a = ToolTab::ProcessOrchestrator {
            workspace_id: "ws-a".into(),
        };
        let proc_b = ToolTab::ProcessOrchestrator {
            workspace_id: "ws-b".into(),
        };
        let git_a = ToolTab::GitVisual {
            repository_id: "repo-a".into(),
        };
        let git_b = ToolTab::GitVisual {
            repository_id: "repo-b".into(),
        };
        let docker = ToolTab::DockerManager;
        let todo = ToolTab::Todo;
        let terminal = ToolTab::Terminal {
            pty_id: Uuid::new_v4(),
            title: "zsh".into(),
            cwd: None,
        };
        let chat = ToolTab::Chat {
            session_id: Uuid::new_v4(),
        };
        let files = ToolTab::FileManager {
            current_path: ".".into(),
            view_mode: FileManagerViewMode::Columns,
            expanded_dirs: Vec::new(),
        };
        let rest = ToolTab::RestClient {
            active_collection_id: None,
        };

        assert!(proc_a.is_singleton());
        assert!(git_a.is_singleton());
        assert!(docker.is_singleton());
        assert!(todo.is_singleton());
        assert!(!terminal.is_singleton());
        assert!(!chat.is_singleton());
        assert!(!files.is_singleton());
        assert!(!rest.is_singleton());

        assert!(proc_a.matches_singleton(&proc_b));
        assert!(git_a.matches_singleton(&git_b));
        assert!(docker.matches_singleton(&ToolTab::DockerManager));
        assert!(todo.matches_singleton(&ToolTab::Todo));
        assert!(!proc_a.matches_singleton(&git_a));
        assert!(!git_a.matches_singleton(&docker));
        assert!(!todo.matches_singleton(&docker));
        assert!(!terminal.matches_singleton(&terminal));
    }

    #[test]
    fn focus_existing_singleton_activates_in_main_and_detached_windows() {
        let mut layout = WorkspaceLayout::default_for_workspace("forja", ".");
        let main_win_id = layout.main_window.id;
        let col0 = layout.main_window.columns[0].id;
        let cell0 = layout.main_window.columns[0].cells[0].id;

        // No singleton open initially
        assert_eq!(
            layout.focus_existing_singleton(&ToolTab::DockerManager),
            None
        );

        // Add DockerManager and RestClient to a second column, leaving RestClient active
        let col1 = layout.split_column(col0, ToolTab::DockerManager).unwrap();
        let cell1 = layout.main_window.columns[1].cells[0].id;
        layout
            .add_tab(
                cell1,
                ToolTab::RestClient {
                    active_collection_id: None,
                },
            )
            .unwrap();
        assert_eq!(layout.main_window.columns[1].cells[0].active_tab_index, 1);

        let found = layout.focus_existing_singleton(&ToolTab::DockerManager);
        assert_eq!(found, Some((main_win_id, cell1, 0)));
        assert_eq!(layout.main_window.columns[1].cells[0].active_tab_index, 0);

        // Add ProcessOrchestrator in cell0 and detach a window containing GitVisual
        let proc_idx = layout
            .add_tab(
                cell0,
                ToolTab::ProcessOrchestrator {
                    workspace_id: "ws-1".into(),
                },
            )
            .unwrap();
        layout.select_tab(cell0, 0).unwrap();
        let found_proc = layout.focus_existing_singleton(&ToolTab::ProcessOrchestrator {
            workspace_id: "ws-other".into(),
        });
        assert_eq!(found_proc, Some((main_win_id, cell0, proc_idx)));
        assert_eq!(
            layout.main_window.columns[0].cells[0].active_tab_index,
            proc_idx
        );

        // Detached window with GitVisual (inactive behind a Terminal tab)
        let _col2 = layout
            .split_column(
                col1,
                ToolTab::GitVisual {
                    repository_id: "repo-1".into(),
                },
            )
            .unwrap();
        let cell2 = layout.main_window.columns[2].cells[0].id;
        let detached_id = layout.detach_tab(cell2, 0).unwrap();
        let detached_cell_id = layout.detached_windows[0].columns[0].cells[0].id;
        layout
            .add_tab(
                detached_cell_id,
                ToolTab::Terminal {
                    pty_id: Uuid::new_v4(),
                    title: "zsh".into(),
                    cwd: None,
                },
            )
            .unwrap();
        assert_eq!(
            layout.detached_windows[0].columns[0].cells[0].active_tab_index,
            1
        );

        let found_git = layout.focus_existing_singleton(&ToolTab::GitVisual {
            repository_id: "repo-2".into(),
        });
        assert_eq!(found_git, Some((detached_id, detached_cell_id, 0)));
        assert_eq!(
            layout.detached_windows[0].columns[0].cells[0].active_tab_index,
            0
        );
    }
}
