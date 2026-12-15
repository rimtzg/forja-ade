mod grid;

use forja_core::{PortAllocator, WorkspaceConfig};
use forja_storage::{Storage, default_db_path};
use forja_tools::{ProcessOrchestrator, PtyManager};
use gpui_kit::*;
use grid::TilingGridView;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let db_path = default_db_path()?;
    let workspace_root = std::env::current_dir()?;
    let port_allocator = Arc::new(PortAllocator::default());
    let pty_manager = Arc::new(PtyManager::new());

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

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let storage = storage.clone();
            let runtime = Arc::clone(&runtime);
            let pty_manager = Arc::clone(&pty_manager);
            let orchestrator = Arc::clone(&orchestrator);
            let workspace_root = workspace_root.clone();
            let db_path = db_path.clone();
            let workspace_id = workspace_id.clone();
            let workspace_name = workspace_name.clone();
            let layout = layout.clone();

            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1280.0), px(800.0)),
                        cx,
                    ))),
                    ..WindowOptions::default()
                },
                cx,
                move |_, cx| {
                    cx.new(|cx| {
                        TilingGridView::new(
                            workspace_id,
                            workspace_name,
                            workspace_root,
                            db_path,
                            layout,
                            storage,
                            runtime,
                            pty_manager,
                            orchestrator,
                            cx,
                        )
                    })
                },
            )
            .detach_and_log_err(cx);
        });

    Ok(())
}
