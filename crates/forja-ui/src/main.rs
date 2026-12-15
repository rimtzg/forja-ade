mod chat;
mod diff;
mod editor;
mod grid;
mod markdown;

use chat::ChatHub;
use forja_core::{PortAllocator, WorkspaceConfig};
use forja_storage::{Storage, default_db_path};
use forja_tools::{ProcessOrchestrator, PtyManager};
use grid::{SharedAppState, TilingGridView, open_window_for_state};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

fn main() -> anyhow::Result<()> {
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let db_path = default_db_path()?;
    let workspace_root = std::env::current_dir()?;
    let port_allocator = Arc::new(PortAllocator::default());
    let pty_manager = Arc::new(PtyManager::new());
    let chat_hub = Arc::new(ChatHub::new());

    let orchestrator = match WorkspaceConfig::load_from_dir(&workspace_root) {
        Ok(cfg) => Arc::new(ProcessOrchestrator::from_config(
            workspace_root.clone(),
            &cfg,
            Arc::clone(&port_allocator),
        )),
        Err(_) => Arc::new(ProcessOrchestrator::with_default_demo_processes(
            workspace_root.clone(),
            Arc::clone(&port_allocator),
        )),
    };

    let (storage, workspace_id, workspace_name, layout) = runtime.block_on(async {
        let storage = Storage::open(&db_path).await?;
        let workspace_id = "default".to_string();
        let workspace_name = "Forja ADE Workspace".to_string();

        let layout = match storage.get_workspace(&workspace_id).await? {
            Some(record) => record.layout,
            None => {
                let default_layout =
                    TilingGridView::default_demo_layout(&workspace_id, &workspace_name);
                storage
                    .upsert_workspace(
                        &workspace_id,
                        &workspace_name,
                        ".forja/workspace.json",
                        &default_layout,
                    )
                    .await?;
                default_layout
            }
        };

        let _ = orchestrator.start_auto_processes().await;
        anyhow::Ok((storage, workspace_id, workspace_name, layout))
    })?;

    let main_window_id = layout.main_window.id;
    let detached_ids: Vec<_> = layout.detached_windows.iter().map(|w| w.id).collect();
    let shared_state = SharedAppState {
        workspace_id,
        workspace_name,
        workspace_root,
        db_path,
        layout: Arc::new(Mutex::new(layout)),
        layout_revision: Arc::new(AtomicU64::new(1)),
        storage,
        runtime,
        pty_manager,
        orchestrator,
        chat_hub,
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            open_window_for_state(shared_state.clone(), main_window_id, true, cx);
            for detached_id in detached_ids {
                open_window_for_state(shared_state.clone(), detached_id, false, cx);
            }
        });

    Ok(())
}
