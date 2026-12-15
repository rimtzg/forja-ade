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

    fn windows_mut(&mut self) -> impl Iterator<Item = &mut WindowNode> {
        std::iter::once(&mut self.main_window).chain(self.detached_windows.iter_mut())
    }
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
}
