mod cdp;
mod chat;
mod database;
mod diff;
mod docker;
mod editor;
mod git;
mod grid;
mod icons;
mod launcher;
mod markdown;
mod media;
mod mobile;
mod palette;
mod rest;
mod todo;

use chat::ChatHub;
use forja_core::{Locale, PortAllocator, WorkspaceConfig};
use forja_mcp::{ForjaWorkspaceBackend, McpServer, bind_and_serve};
use forja_storage::{Storage, default_db_path};
use forja_tools::{
    CdpController, ProcessOrchestrator, PtyManager, run_configured_service, stop_containers_sync,
};
use gpui_kit::{App, KeyBinding};
use grid::{
    AppearancePreference, AppearanceSettings, AppearanceTarget, CloseActiveTab,
    DismissOverlayAction, OpenCommandPaletteAction, OpenQuickOpenAction, QuitApp,
    RunDatabaseQueryAction, SetAppearanceAction, SharedAppState, SwitchWorkspaceAction, TerminalBacktabAction,
    TerminalTabAction, ThemeChoice, TilingGridView, apply_appearance, build_app_menus,
    install_custom_themes, open_window_for_state,
};
use launcher::{LauncherContext, WorkspaceOpenRequest, open_launcher_window};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn stop_all_docker_containers_sync(ids: &Arc<Mutex<HashSet<String>>>) {
    let drained: Vec<String> = ids
        .lock()
        .expect("mutex active_docker_ids envenenado")
        .drain()
        .collect();
    if !drained.is_empty() {
        stop_containers_sync(&drained);
    }
}

fn install_shutdown_signal_handler(ctx: &LauncherContext) {
    let is_quitting = Arc::clone(&ctx.is_quitting);
    let active_orch = Arc::clone(&ctx.active_orchestrator);
    let active_docker = Arc::clone(&ctx.active_docker_ids);

    ctx.runtime.spawn(async move {
        #[cfg(unix)]
        let exit_code = {
            use tokio::signal::unix::{SignalKind, signal};
            let mut sigint = signal(SignalKind::interrupt()).ok();
            let mut sigterm = signal(SignalKind::terminate()).ok();
            let mut sighup = signal(SignalKind::hangup()).ok();
            tokio::select! {
                _ = async {
                    if let Some(s) = sigint.as_mut() {
                        s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => 130,
                _ = async {
                    if let Some(s) = sigterm.as_mut() {
                        s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => 143,
                _ = async {
                    if let Some(s) = sighup.as_mut() {
                        s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => 129,
            }
        };

        #[cfg(not(unix))]
        let exit_code = {
            let _ = tokio::signal::ctrl_c().await;
            130
        };

        is_quitting.store(true, Ordering::SeqCst);
        let orch = active_orch
            .lock()
            .expect("mutex active_orchestrator envenenado")
            .take();
        if let Some(orch) = orch {
            let _ = tokio::task::spawn_blocking(move || {
                orch.stop_all_sync();
            })
            .await;
        }
        let docker_ids = Arc::clone(&active_docker);
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            tokio::task::spawn_blocking(move || {
                stop_all_docker_containers_sync(&docker_ids);
            }),
        )
        .await;
        std::process::exit(exit_code);
    });
}

fn parse_workspace_arg<I>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--workspace" {
            return iter.next().map(PathBuf::from);
        }
        if let Some(rest) = arg.strip_prefix("--workspace=")
            && !rest.is_empty()
        {
            return Some(PathBuf::from(rest));
        }
    }
    None
}

fn stable_workspace_id(config_path: &std::path::Path) -> String {
    let canonical = std::fs::canonicalize(config_path).unwrap_or_else(|_| config_path.to_path_buf());
    canonical.to_string_lossy().into_owned()
}

fn launch_workspace_session(
    ctx: &LauncherContext,
    request: WorkspaceOpenRequest,
    cx: &mut App,
) -> anyhow::Result<()> {
    let port_allocator = Arc::new(PortAllocator::default());

    let (workspace_id, workspace_name, workspace_root, workspace_config_path, config_opt, mut layout) =
        match request {
        WorkspaceOpenRequest::Saved { workspace_id } => {
            let storage = ctx.storage.clone();
            let ws_id = workspace_id.clone();
            let rec = ctx
                .runtime
                .block_on(async move { storage.get_workspace(&ws_id).await })?
                .ok_or_else(|| anyhow::anyhow!("Workspace no encontrado: {workspace_id}"))?;
            let cfg_path = PathBuf::from(&rec.config_path);
            let cfg_opt = WorkspaceConfig::load_from_file(&cfg_path).ok();
            let root = cfg_opt
                .as_ref()
                .map(|c| c.resolve_root_dir(&cfg_path))
                .filter(|p| p.exists())
                .or_else(|| {
                    cfg_path
                        .parent()
                        .filter(|p| p.exists())
                        .map(|p| p.to_path_buf())
                })
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let cfg_opt_path = cfg_opt.as_ref().map(|_| cfg_path.clone());
            (rec.id, rec.name, root, cfg_opt_path, cfg_opt, rec.layout)
        }
        WorkspaceOpenRequest::FromFile { config_path } => {
            let cfg = WorkspaceConfig::load_from_file(&config_path)?;
            let canonical_cfg =
                std::fs::canonicalize(&config_path).unwrap_or_else(|_| config_path.clone());
            let ws_id = stable_workspace_id(&canonical_cfg);
            let root = cfg.resolve_root_dir(&canonical_cfg);
            let cfg_str = canonical_cfg.to_string_lossy().into_owned();
            let storage = ctx.storage.clone();
            let ws_id_db = ws_id.clone();
            let ws_name_db = cfg.name.clone();
            let layout = ctx.runtime.block_on(async move {
                match storage.get_workspace(&ws_id_db).await? {
                    Some(rec) => anyhow::Ok(rec.layout),
                    None => {
                        let def = TilingGridView::default_demo_layout(&ws_id_db, &ws_name_db);
                        storage
                            .upsert_workspace(&ws_id_db, &ws_name_db, &cfg_str, &def)
                            .await?;
                        anyhow::Ok(def)
                    }
                }
            })?;
            (ws_id, cfg.name.clone(), root, Some(canonical_cfg), Some(cfg), layout)
        }
        WorkspaceOpenRequest::New {
            name,
            directories,
            save_path,
        } => {
            let cfg = WorkspaceConfig::from_directories(name, &directories);
            cfg.save_to_file(&save_path)?;
            let canonical_cfg =
                std::fs::canonicalize(&save_path).unwrap_or_else(|_| save_path.clone());
            let ws_id = stable_workspace_id(&canonical_cfg);
            let root = cfg.resolve_root_dir(&canonical_cfg);
            let cfg_str = canonical_cfg.to_string_lossy().into_owned();
            let def = TilingGridView::default_demo_layout(&ws_id, &cfg.name);
            let storage = ctx.storage.clone();
            let ws_id_db = ws_id.clone();
            let ws_name_db = cfg.name.clone();
            let def_db = def.clone();
            ctx.runtime.block_on(async move {
                storage
                    .upsert_workspace(&ws_id_db, &ws_name_db, &cfg_str, &def_db)
                    .await
            })?;
            (ws_id, cfg.name.clone(), root, Some(canonical_cfg), Some(cfg), def)
        }
    };

    let storage_save = ctx.storage.clone();
    let ws_id_save = workspace_id.clone();
    let layout = ctx.runtime.block_on(async move {
        if layout.prune_empty_detached_windows() {
            storage_save
                .save_workspace_layout(&ws_id_save, &layout)
                .await?;
        }
        storage_save
            .set_setting("active_workspace_id", &ws_id_save)
            .await?;
        anyhow::Ok(layout)
    })?;

    let pty_manager = Arc::new(PtyManager::new());
    let chat_hub = Arc::new(ChatHub::new());
    let cdp = Arc::new(CdpController::new(9222));
    let orchestrator = match &config_opt {
        Some(cfg) => Arc::new(ProcessOrchestrator::from_config(
            workspace_root.clone(),
            cfg,
            Arc::clone(&port_allocator),
        )),
        None => Arc::new(ProcessOrchestrator::empty(
            workspace_root.clone(),
            Arc::clone(&port_allocator),
        )),
    };
    let prev_orch = ctx
        .active_orchestrator
        .lock()
        .expect("mutex active_orchestrator envenenado")
        .replace(Arc::clone(&orchestrator));
    if let Some(prev) = prev_orch {
        prev.stop_all_sync();
    }
    stop_all_docker_containers_sync(&ctx.active_docker_ids);
    let orch_start = Arc::clone(&orchestrator);
    ctx.runtime.spawn(async move {
        let _ = orch_start.start_auto_processes().await;
    });

    let app_started_docker_ids = Arc::clone(&ctx.active_docker_ids);
    if let Some(cfg) = &config_opt {
        let auto_docker: Vec<_> = cfg
            .services
            .docker
            .iter()
            .filter(|s| s.auto_start)
            .cloned()
            .collect();
        if !auto_docker.is_empty() {
            let ws_id_docker = workspace_id.clone();
            let started_ids_bg = Arc::clone(&app_started_docker_ids);
            ctx.runtime.spawn_blocking(move || {
                for svc in auto_docker {
                    if let Ok(cid) = run_configured_service(&ws_id_docker, &svc) {
                        started_ids_bg
                            .lock()
                            .expect("mutex app_started_docker_ids envenenado")
                            .insert(cid);
                    }
                }
            });
        }
    }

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
    let mcp_handle = ctx
        .runtime
        .block_on(async { bind_and_serve(Arc::new(McpServer::new(mcp_backend))).await })?;
    let mcp_addr = Some(mcp_handle.addr().to_string());

    let workspace_folders: Vec<(String, PathBuf)> = match &config_opt {
        Some(cfg) if !cfg.repositories.is_empty() => cfg
            .repositories
            .iter()
            .map(|r| {
                let p = PathBuf::from(&r.path);
                let abs = if p.is_absolute() {
                    p
                } else {
                    workspace_root.join(p)
                };
                (r.id.clone(), abs)
            })
            .collect(),
        _ => vec![(workspace_name.clone(), workspace_root.clone())],
    };

    let shared_state = SharedAppState {
        locale: ctx.locale,
        appearance_preference: Arc::clone(&ctx.appearance_preference),
        workspace_id,
        workspace_name,
        workspace_root,
        workspace_folders: Arc::new(Mutex::new(workspace_folders)),
        workspace_config_path,
        db_path: ctx.db_path.clone(),
        layout: shared_layout,
        layout_revision,
        storage: ctx.storage.clone(),
        runtime: Arc::clone(&ctx.runtime),
        pty_manager,
        orchestrator,
        app_started_docker_ids,
        db_pools: forja_tools::DbPoolManager::new(),
        chat_hub,
        cdp,
        mcp_addr,
        mcp_handle: Some(Arc::new(mcp_handle)),
        is_quitting: Arc::clone(&ctx.is_quitting),
        is_switching_workspace: Arc::clone(&ctx.is_switching_workspace),
        cross_window_drag_tab: Arc::new(Mutex::new(None)),
        cross_window_drag_db_tab: Arc::new(Mutex::new(None)),
        pending_removed_db_tabs: Arc::new(Mutex::new(Vec::new())),
        last_active_code_editor_id: Arc::new(Mutex::new(None)),
        last_active_markdown_editor_id: Arc::new(Mutex::new(None)),
        recent_editor_files: Arc::clone(&ctx.recent_editor_files),
    };

    ctx.is_switching_workspace.store(true, Ordering::SeqCst);
    let previous_windows = cx.windows();
    open_window_for_state(shared_state.clone(), main_window_id, true, cx);
    for detached_id in detached_ids {
        open_window_for_state(shared_state.clone(), detached_id, false, cx);
    }
    for handle in previous_windows {
        let _ = handle.update(cx, |_, window, _| {
            window.remove_window();
        });
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let locale = Locale::detect_system();
    let db_path = default_db_path()?;
    let cli_workspace = parse_workspace_arg(std::env::args().skip(1));

    let (storage, initial_appearance, initial_recent_files, saved_active_ws_id) =
        runtime.block_on(async {
        let storage = Storage::open(&db_path).await?;
        let window_mode = storage
            .get_setting("appearance")
            .await?
            .as_deref()
            .map(AppearancePreference::from_str_lossy)
            .unwrap_or(AppearancePreference::System);
        let window_theme = storage
            .get_setting("window_theme")
            .await?
            .as_deref()
            .map(ThemeChoice::from_str_lossy)
            .unwrap_or(ThemeChoice::Classic);
        let editor_mode = storage
            .get_setting("editor_appearance")
            .await?
            .as_deref()
            .map(AppearancePreference::from_str_lossy)
            .unwrap_or(AppearancePreference::System);
        let editor_theme = storage
            .get_setting("editor_theme")
            .await?
            .as_deref()
            .map(ThemeChoice::from_str_lossy)
            .unwrap_or(ThemeChoice::Classic);
        let markdown_mode = storage
            .get_setting("markdown_appearance")
            .await?
            .as_deref()
            .map(AppearancePreference::from_str_lossy)
            .unwrap_or(AppearancePreference::System);
        let markdown_theme = storage
            .get_setting("markdown_theme")
            .await?
            .as_deref()
            .map(ThemeChoice::from_str_lossy)
            .unwrap_or(ThemeChoice::Classic);
        let initial_appearance = AppearanceSettings {
            window_mode,
            window_theme,
            editor_mode,
            editor_theme,
            markdown_mode,
            markdown_theme,
        };
        let mut initial_recent_files: Vec<String> = storage
            .get_setting("recent_editor_files")
            .await?
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .unwrap_or_default();
        initial_recent_files.truncate(10);
        let active_ws = storage.get_setting("active_workspace_id").await?;
        let valid_active = match active_ws {
            Some(id) if storage.get_workspace(&id).await?.is_some() => Some(id),
            _ => None,
        };
        anyhow::Ok((
            storage,
            initial_appearance,
            initial_recent_files,
            valid_active,
        ))
    })?;

    let launcher_ctx = LauncherContext {
        storage,
        runtime,
        db_path,
        locale,
        appearance_preference: Arc::new(Mutex::new(initial_appearance)),
        recent_editor_files: Arc::new(Mutex::new(initial_recent_files)),
        is_quitting: Arc::new(AtomicBool::new(false)),
        is_switching_workspace: Arc::new(AtomicBool::new(false)),
        active_orchestrator: Arc::new(Mutex::new(None)),
        active_docker_ids: Arc::new(Mutex::new(HashSet::new())),
    };
    install_shutdown_signal_handler(&launcher_ctx);

    gpui_kit::application()
        .with_assets(icons::ForjaAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            install_custom_themes(cx);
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
                #[cfg(target_os = "macos")]
                KeyBinding::new("cmd-r", RunDatabaseQueryAction, None),
                #[cfg(not(target_os = "macos"))]
                KeyBinding::new("ctrl-r", RunDatabaseQueryAction, None),
                KeyBinding::new("escape", DismissOverlayAction, None),
                KeyBinding::new("tab", TerminalTabAction, Some("ForjaTerminal")),
                KeyBinding::new("shift-tab", TerminalBacktabAction, Some("ForjaTerminal")),
            ]);

            let is_quitting_for_action = Arc::clone(&launcher_ctx.is_quitting);
            let orch_for_quit_action = Arc::clone(&launcher_ctx.active_orchestrator);
            let docker_for_quit_action = Arc::clone(&launcher_ctx.active_docker_ids);
            cx.on_action(move |_: &QuitApp, cx| {
                is_quitting_for_action.store(true, Ordering::SeqCst);
                if let Some(orch) = orch_for_quit_action
                    .lock()
                    .expect("mutex active_orchestrator envenenado")
                    .take()
                {
                    orch.stop_all_sync();
                }
                stop_all_docker_containers_sync(&docker_for_quit_action);
                cx.quit();
            });

            let orch_for_app_quit = Arc::clone(&launcher_ctx.active_orchestrator);
            let docker_for_app_quit = Arc::clone(&launcher_ctx.active_docker_ids);
            cx.on_app_quit(move |_cx| {
                let orch = orch_for_app_quit
                    .lock()
                    .expect("mutex active_orchestrator envenenado")
                    .take();
                let docker_ids = Arc::clone(&docker_for_app_quit);
                async move {
                    if let Some(orch) = orch {
                        orch.stop_all_sync();
                    }
                    stop_all_docker_containers_sync(&docker_ids);
                }
            })
            .detach();

            let appearance_for_action = Arc::clone(&launcher_ctx.appearance_preference);
            let storage_for_appearance = launcher_ctx.storage.clone();
            let runtime_for_appearance = Arc::clone(&launcher_ctx.runtime);
            cx.on_action(move |action: &SetAppearanceAction, cx| {
                let updated = {
                    let mut guard = appearance_for_action
                        .lock()
                        .expect("mutex appearance envenenado");
                    match action.target {
                        AppearanceTarget::Window => {
                            if let Some(mode) = action.mode {
                                guard.window_mode = mode;
                            }
                            if let Some(theme) = action.theme {
                                guard.window_theme = theme;
                            }
                        }
                        AppearanceTarget::Editor => {
                            if let Some(mode) = action.mode {
                                guard.editor_mode = mode;
                            }
                            if let Some(theme) = action.theme {
                                guard.editor_theme = theme;
                            }
                        }
                        AppearanceTarget::Markdown => {
                            if let Some(mode) = action.mode {
                                guard.markdown_mode = mode;
                            }
                            if let Some(theme) = action.theme {
                                guard.markdown_theme = theme;
                            }
                        }
                    }
                    *guard
                };
                apply_appearance(updated, None, cx);
                cx.set_menus(build_app_menus(locale, updated));
                let storage = storage_for_appearance.clone();
                let target = action.target;
                let mode = action.mode;
                let theme = action.theme;
                runtime_for_appearance.spawn(async move {
                    match (target, mode, theme) {
                        (AppearanceTarget::Window, Some(m), _) => {
                            let _ = storage.set_setting("appearance", m.as_str()).await;
                        }
                        (AppearanceTarget::Window, _, Some(t)) => {
                            let _ = storage.set_setting("window_theme", t.as_str()).await;
                        }
                        (AppearanceTarget::Editor, Some(m), _) => {
                            let _ = storage.set_setting("editor_appearance", m.as_str()).await;
                        }
                        (AppearanceTarget::Editor, _, Some(t)) => {
                            let _ = storage.set_setting("editor_theme", t.as_str()).await;
                        }
                        (AppearanceTarget::Markdown, Some(m), _) => {
                            let _ = storage.set_setting("markdown_appearance", m.as_str()).await;
                        }
                        (AppearanceTarget::Markdown, _, Some(t)) => {
                            let _ = storage.set_setting("markdown_theme", t.as_str()).await;
                        }
                        _ => {}
                    }
                });
            });

            let ctx_for_open = launcher_ctx.clone();
            let on_open: Arc<dyn Fn(WorkspaceOpenRequest, &mut App) + Send + Sync> =
                Arc::new(move |req, cx| {
                    if let Err(err) = launch_workspace_session(&ctx_for_open, req, cx) {
                        eprintln!("[forja] error abriendo workspace: {err:#}");
                        ctx_for_open
                            .is_switching_workspace
                            .store(false, Ordering::SeqCst);
                    }
                });

            let ctx_for_switch = launcher_ctx.clone();
            let on_open_for_switch = Arc::clone(&on_open);
            cx.on_action(move |_: &SwitchWorkspaceAction, cx| {
                open_launcher_window(ctx_for_switch.clone(), Arc::clone(&on_open_for_switch), cx);
            });

            cx.set_menus(build_app_menus(locale, initial_appearance));
            let is_switching_for_close = Arc::clone(&launcher_ctx.is_switching_workspace);
            let orch_for_close = Arc::clone(&launcher_ctx.active_orchestrator);
            let docker_for_close = Arc::clone(&launcher_ctx.active_docker_ids);
            cx.on_window_closed(move |cx, _| {
                if cx.windows().is_empty() && !is_switching_for_close.load(Ordering::SeqCst) {
                    if let Some(orch) = orch_for_close
                        .lock()
                        .expect("mutex active_orchestrator envenenado")
                        .take()
                    {
                        orch.stop_all_sync();
                    }
                    stop_all_docker_containers_sync(&docker_for_close);
                    cx.quit();
                }
            })
            .detach();

            if let Some(ws_file) = cli_workspace {
                if launch_workspace_session(
                    &launcher_ctx,
                    WorkspaceOpenRequest::FromFile {
                        config_path: ws_file,
                    },
                    cx,
                )
                .is_err()
                {
                    open_launcher_window(launcher_ctx.clone(), on_open, cx);
                }
            } else if let Some(ws_id) = saved_active_ws_id {
                if launch_workspace_session(
                    &launcher_ctx,
                    WorkspaceOpenRequest::Saved {
                        workspace_id: ws_id,
                    },
                    cx,
                )
                .is_err()
                {
                    open_launcher_window(launcher_ctx.clone(), on_open, cx);
                }
            } else {
                open_launcher_window(launcher_ctx.clone(), on_open, cx);
            }
        });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn parses_workspace_cli_flag() {
        assert_eq!(parse_workspace_arg([]), None);
        assert_eq!(
            parse_workspace_arg(["--workspace".into(), "demo.json".into()]),
            Some(PathBuf::from("demo.json"))
        );
        assert_eq!(
            parse_workspace_arg(["--workspace=/tmp/ws.json".into()]),
            Some(PathBuf::from("/tmp/ws.json"))
        );
    }
}
