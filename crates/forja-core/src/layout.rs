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

/// Geometría persistida de una ventana.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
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

/// Modo de visualización del editor/lector Markdown.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MarkdownViewMode {
    Raw,
    Split,
    Preview,
}

/// Herramientas nativas alojables dentro de cada celda del *Tiling Grid*.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "data")]
pub enum ToolTab {
    Chat { session_id: Uuid },
    MarkdownEditor { path: String, mode: MarkdownViewMode },
    CodeEditor { path: String, cursor_line: Option<usize> },
    GitVisual { repository_id: String },
    Terminal { pty_id: Uuid, title: String },
    ProcessOrchestrator { workspace_id: String },
    /// Panel de control, navegación, consola JS y red conectado al Chromium standalone.
    ChromiumBrowser { url: String, debug_port: u16 },
    MobileEmulator { device_id: String, platform: String },
    FileManager { current_path: String },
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
                    return Ok(());
                }
            }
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
                    return Ok(());
                }
            }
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
                    if let Some(ToolTab::FileManager { current_path }) = cell.tabs.get_mut(tab_index)
                    {
                        *current_path = new_path;
                    }
                    return Ok(());
                }
            }
        }
        Err(ForjaError::LayoutNodeNotFound(cell_id))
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
        Ok(())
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
            Self::GitVisual { repository_id } => format!("Git: {repository_id}"),
            Self::Terminal { title, .. } => title.clone(),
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
            Self::Terminal { pty_id, title } => format!("Terminal PTY '{title}' ({pty_id})"),
            Self::ProcessOrchestrator { workspace_id } => {
                format!("Orquestador de procesos del workspace '{workspace_id}'")
            }
            Self::ChromiumBrowser { url, debug_port } => {
                format!("Panel de control/red/consola CDP en :{debug_port} -> {url}")
            }
            Self::MobileEmulator { device_id, platform } => {
                format!("Emulador {platform}: {device_id}")
            }
            Self::FileManager { current_path } => format!("Directorio activo: {current_path}"),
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
}
