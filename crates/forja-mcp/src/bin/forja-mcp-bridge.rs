use forja_core::{PortAllocator, WorkspaceConfig, WorkspaceLayout};
use forja_mcp::{ForjaWorkspaceBackend, McpServer, run_standalone_stdio, run_stdio_bridge};
use forja_tools::{CdpController, ProcessOrchestrator};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut addr = std::env::var("FORJA_MCP_ADDR").ok();
    let mut token = std::env::var("FORJA_MCP_TOKEN").ok();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--addr" => addr = args.next(),
            "--token" => token = args.next(),
            _ => {}
        }
    }

    if let (Some(addr), Some(token)) = (addr, token) {
        return run_stdio_bridge(&addr, &token).await;
    }

    let workspace_root = std::env::current_dir()?;
    let port_allocator = Arc::new(PortAllocator::default());
    let orchestrator = match WorkspaceConfig::load_from_dir(&workspace_root) {
        Ok(cfg) => Arc::new(ProcessOrchestrator::from_config(
            workspace_root.clone(),
            &cfg,
            port_allocator,
        )),
        Err(_) => Arc::new(ProcessOrchestrator::with_default_demo_processes(
            workspace_root.clone(),
            port_allocator,
        )),
    };
    let layout = WorkspaceLayout::default_for_workspace(
        "Forja ADE CLI",
        workspace_root.to_string_lossy().into_owned(),
    );
    let backend = Arc::new(ForjaWorkspaceBackend {
        workspace_id: "default".into(),
        workspace_name: "Forja ADE CLI".into(),
        workspace_root,
        layout: Arc::new(Mutex::new(layout)),
        layout_revision: Arc::new(AtomicU64::new(1)),
        orchestrator,
        cdp: Arc::new(CdpController::new(9222)),
    });
    run_standalone_stdio(Arc::new(McpServer::new(backend))).await
}
