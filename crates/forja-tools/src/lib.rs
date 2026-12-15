//! Herramientas locales integradas (terminal PTY, orquestador de procesos, Miller Columns, navegador CDP, REST, Git, Docker, BD) para Forja ADE.

pub mod cdp;
pub mod database;
pub mod docker;
pub mod files;
pub mod git;
pub mod media;
pub mod mobile;
pub mod process;
pub mod pty;
pub mod rest;

pub use cdp::{
    CdpConsoleEntry, CdpController, CdpNetworkEntry, CdpSessionSnapshot, CdpTarget,
};
pub use database::{DbQueryResult, DbTable, is_read_only_sql, list_tables, run_query};
pub use docker::{
    DockerContainer, DockerImage, DockerSnapshot, container_action, container_logs,
    inspect_docker, parse_containers_ndjson, parse_images_ndjson,
};
pub use files::{
    FileEntry, MillerColumn, build_miller_columns, collect_workspace_files, filter_ranked_matches,
    quote_shell_path,
};
pub use git::{
    GitBranchEntry, GitCommitEntry, GitFileChange, GitRepoSnapshot, checkout_branch, commit_staged,
    file_diff, inspect_repo, squash_and_merge, stage_all, stage_file, unstage_file,
};
pub use media::{
    MediaKind, MediaMetadata, classify_media_path, estimate_pdf_pages, format_byte_size,
    inspect_media_file, open_in_system_viewer, render_pdf_page_to_png,
};
pub use mobile::{
    MobileDevice, MobilePlatform, MobileSnapshot, boot_device, capture_device_logs,
    capture_screenshot, inspect_mobile_devices, parse_android_avds_and_devices,
    parse_ios_simctl_json, shutdown_device,
};
pub use process::{ProcessOrchestrator, ProcessSnapshot, ProcessStatus};
pub use pty::{PtyManager, PtySession};
pub use rest::{
    HttpMethod, RestRequestSpec, RestResponse, execute_rest_request, format_headers_text,
    interpolate_vars, parse_headers_text,
};
