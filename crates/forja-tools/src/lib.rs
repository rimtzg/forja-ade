//! Herramientas locales integradas (terminal PTY, orquestador de procesos, Miller Columns, navegador CDP, REST, Git, Docker, BD) para Forja ADE.

pub mod cdp;
pub mod files;
pub mod process;
pub mod pty;
pub mod rest;

pub use cdp::{
    CdpConsoleEntry, CdpController, CdpNetworkEntry, CdpSessionSnapshot, CdpTarget,
};
pub use files::{FileEntry, MillerColumn, build_miller_columns, quote_shell_path};
pub use process::{ProcessOrchestrator, ProcessSnapshot, ProcessStatus};
pub use pty::{PtyManager, PtySession};
pub use rest::{
    HttpMethod, RestRequestSpec, RestResponse, execute_rest_request, format_headers_text,
    interpolate_vars, parse_headers_text,
};
