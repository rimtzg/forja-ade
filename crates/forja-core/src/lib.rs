//! Modelos de dominio, layout Tiling Grid, configuración de workspaces, puertos y git worktrees.

pub mod config;
pub mod error;
pub mod layout;
pub mod permissions;
pub mod ports;
pub mod worktree;

pub use config::WorkspaceConfig;
pub use error::{ForjaError, Result};
pub use layout::{
    ColumnNode, GridCellNode, MarkdownViewMode, ToolTab, WindowBounds, WindowNode, WorkspaceLayout,
};
pub use permissions::{PermissionDecision, PermissionEvaluator, PermissionPolicy};
pub use ports::PortAllocator;
pub use worktree::{WorktreeInfo, WorktreeManager};
