//! Herramientas locales integradas (terminal PTY, orquestador de procesos, Miller Columns, navegador CDP, REST, Git, Docker, BD) para Forja ADE.

pub mod files;
pub mod process;
pub mod pty;

pub use files::{FileEntry, MillerColumn, build_miller_columns, quote_shell_path};
pub use process::{ProcessOrchestrator, ProcessSnapshot, ProcessStatus};
pub use pty::{PtyManager, PtySession};
