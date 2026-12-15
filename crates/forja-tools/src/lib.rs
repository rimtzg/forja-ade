//! Herramientas locales integradas (terminal PTY, orquestador de procesos, navegador CDP, REST, Git, Docker, BD) para Forja ADE.

pub mod process;
pub mod pty;

pub use process::{ProcessOrchestrator, ProcessSnapshot, ProcessStatus};
pub use pty::{PtyManager, PtySession};
