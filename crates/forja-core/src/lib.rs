//! Modelos de dominio, layout Tiling Grid, configuración de workspaces, puertos y git worktrees.

pub mod config;
pub mod error;
pub mod i18n;
pub mod layout;
pub mod permissions;
pub mod ports;
pub mod worktree;

pub use config::WorkspaceConfig;
pub use error::{ForjaError, Result};
pub use i18n::{Locale, TextKey, t};
pub use layout::{
    CodeEditorFile, ColumnInsertEdge, ColumnNode, FileManagerViewMode, GridCellNode,
    MarkdownViewMode, ToolTab, WindowBounds, WindowNode, WindowPlacementState, WorkspaceLayout,
};
pub use permissions::{PermissionDecision, PermissionEvaluator, PermissionPolicy};
pub use ports::PortAllocator;
pub use worktree::{WorktreeInfo, WorktreeManager};
