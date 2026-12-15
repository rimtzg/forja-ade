mod cdp;
mod chat;
mod database;
mod diff;
mod docker;
mod editor;
mod git;
mod grid;
mod markdown;
mod media;
mod mobile;
mod palette;
mod rest;

use chat::ChatHub;
use forja_core::{Locale, PortAllocator, WorkspaceConfig};
use forja_mcp::{ForjaWorkspaceBackend, McpServer, bind_and_serve};
use forja_storage::{Storage, default_db_path};
use forja_tools::{CdpController, ProcessOrchestrator, PtyManager};
use gpui_kit::KeyBinding;
use grid::{
    AppearancePreference, CloseActiveTab, DismissOverlayAction, OpenCommandPaletteAction,
    OpenQuickOpenAction, QuitApp, SetAppearanceAction, SharedAppState, TilingGridView,
    apply_appearance, build_app_menus, open_window_for_state,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn main() -> anyhow::Result<()> {
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let locale = Locale::detect_system();
    let db_path = default_db_path()?;
    let workspace_root = std::env::current_dir()?;
    let port_allocator = Arc::new(PortAllocator::default());
    let pty_manager = Arc::new(PtyManager::new());
    let chat_hub = Arc::new(ChatHub::new());
    let cdp = Arc::new(CdpController::new(9222));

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

    let (storage, workspace_id, workspace_name, layout, initial_appearance) = runtime.block_on(async {
        let storage = Storage::open(&db_path).await?;
        let workspace_id = "default".to_string();
        let workspace_name = "Forja ADE Workspace".to_string();

        let mut layout = match storage.get_workspace(&workspace_id).await? {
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
        if layout.prune_empty_detached_windows() {
            storage.save_workspace_layout(&workspace_id, &layout).await?;
        }

        let initial_appearance = storage
            .get_setting("appearance")
            .await?
            .as_deref()
            .map(AppearancePreference::from_str_lossy)
            .unwrap_or(AppearancePreference::System);

        let _ = orchestrator.start_auto_processes().await;
        anyhow::Ok((storage, workspace_id, workspace_name, layout, initial_appearance))
    })?;

    let main_window_id = layout.main_window.id;
    let detached_ids: Vec<_> = layout.detached_windows.iter().map(|w| w.id).collect();
    let shared_layout = Arc::new(Mutex::new(layout));
    let layout_revision = Arc::new(AtomicU64::new(1));

    let mcp_backend = Arc::new(ForjaWorkspaceBackend {
        workspace_id: workspace_id.clone(),
        workspace_name: workspace_name.clone(),
        workspace_root: workspace_root.clone(),
        layout: Arc::clone(&shared_layout),
        layout_revision: Arc::clone(&layout_revision),
        orchestrator: Arc::clone(&orchestrator),
        cdp: Arc::clone(&cdp),
    });
    let _mcp_handle = runtime.block_on(async {
        bind_and_serve(Arc::new(McpServer::new(mcp_backend))).await
    })?;
    let mcp_addr = Some(_mcp_handle.addr().to_string());

    let shared_state = SharedAppState {
        locale,
        appearance_preference: Arc::new(Mutex::new(initial_appearance)),
        workspace_id,
        workspace_name,
        workspace_root,
        db_path,
        layout: shared_layout,
        layout_revision,
        storage,
        runtime,
        pty_manager,
        orchestrator,
        chat_hub,
        cdp,
        mcp_addr,
        is_quitting: Arc::new(AtomicBool::new(false)),
        cross_window_drag_tab: Arc::new(Mutex::new(None)),
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_appearance(initial_appearance, None, cx);
            cx.bind_keys([
                KeyBinding::new("cmd-q", QuitApp, None),
                KeyBinding::new("ctrl-q", QuitApp, None),
                KeyBinding::new("cmd-w", CloseActiveTab, None),
                KeyBinding::new("ctrl-w", CloseActiveTab, None),
                KeyBinding::new("cmd-k", OpenCommandPaletteAction, None),
                KeyBinding::new("ctrl-k", OpenCommandPaletteAction, None),
                KeyBinding::new("cmd-p", OpenQuickOpenAction, None),
                KeyBinding::new("ctrl-p", OpenQuickOpenAction, None),
                KeyBinding::new("escape", DismissOverlayAction, None),
            ]);
            let is_quitting_for_action = Arc::clone(&shared_state.is_quitting);
            cx.on_action(move |_: &QuitApp, cx| {
                is_quitting_for_action.store(true, Ordering::SeqCst);
                cx.quit();
            });
            let appearance_for_action = Arc::clone(&shared_state.appearance_preference);
            let storage_for_appearance = shared_state.storage.clone();
            let runtime_for_appearance = Arc::clone(&shared_state.runtime);
            cx.on_action(move |action: &SetAppearanceAction, cx| {
                *appearance_for_action
                    .lock()
                    .expect("mutex appearance envenenado") = action.preference;
                apply_appearance(action.preference, None, cx);
                cx.set_menus(build_app_menus(locale, action.preference));
                let pref = action.preference;
                let storage = storage_for_appearance.clone();
                runtime_for_appearance.spawn(async move {
                    let _ = storage.set_setting("appearance", pref.as_str()).await;
                });
            });
            cx.set_menus(build_app_menus(locale, initial_appearance));
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            open_window_for_state(shared_state.clone(), main_window_id, true, cx);
            for detached_id in detached_ids {
                open_window_for_state(shared_state.clone(), detached_id, false, cx);
            }
        });

    Ok(())
}
