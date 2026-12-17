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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MarkdownViewMode {
    Raw,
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

/// Herramientas nativas alojables dentro de cada celda del *Tiling Grid*.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "data")]
pub enum ToolTab {
    Chat { session_id: Uuid },
    MarkdownEditor { path: String, mode: MarkdownViewMode },
    CodeEditor { path: String, cursor_line: Option<usize> },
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
    DatabaseClient { connection_id: String },
    DockerManager,
    MediaPdfViewer { path: String },
    RestClient { active_collection_id: Option<Uuid> },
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
    pub fn display_title(&self) -> String {
        match self {
            Self::Chat { .. } => "Chat".into(),
            Self::MarkdownEditor { path, .. } => format!("MD: {}", short_name(path)),
            Self::CodeEditor { path, .. } => short_name(path),
            Self::GitVisual { .. } => "Git".into(),
            Self::Terminal { .. } => "Terminal".into(),
            Self::ProcessOrchestrator { .. } => "Procesos".into(),
            Self::ChromiumBrowser { debug_port, .. } => format!("Browser :{debug_port}"),
            Self::MobileEmulator { platform, .. } => format!("Mobile ({platform})"),
            Self::FileManager { .. } => "Archivos".into(),
            Self::DatabaseClient { connection_id } => format!("DB: {connection_id}"),
            Self::DockerManager => "Docker".into(),
            Self::MediaPdfViewer { path } => format!("Media: {}", short_name(path)),
            Self::RestClient { .. } => "REST Client".into(),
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
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::Chat { session_id } => format!("Sesión de chat: {session_id}"),
            Self::MarkdownEditor { path, mode } => format!("Archivo: {path} (modo {mode:?})"),
            Self::CodeEditor { path, cursor_line } => match cursor_line {
                Some(line) => format!("Archivo: {path} (línea {line})"),
                None => format!("Archivo: {path}"),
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
            Self::DatabaseClient { connection_id } => format!("Conexión de BD: {connection_id}"),
            Self::DockerManager => "Orquestador de contenedores Docker/Compose".into(),
            Self::MediaPdfViewer { path } => format!("Visualizador multimedia/PDF: {path}"),
            Self::RestClient { active_collection_id } => match active_collection_id {
                Some(id) => format!("Colección REST activa: {id}"),
                None => "Cliente HTTP/REST listo".into(),
            },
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
}
