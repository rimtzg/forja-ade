use crate::grid::{AppearancePreference, AppearanceSettings, apply_appearance};
use forja_core::{Locale, WorkspaceConfig};
use forja_storage::{Storage, WorkspaceRecord};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Solicitud emitida por el selector de workspace al pulsar **Aceptar**.
#[derive(Debug, Clone)]
pub enum WorkspaceOpenRequest {
    Saved {
        workspace_id: String,
    },
    FromFile {
        config_path: PathBuf,
    },
    New {
        name: String,
        directories: Vec<PathBuf>,
        save_path: PathBuf,
    },
}

/// Dependencias compartidas necesarias para abrir o cambiar de workspace.
#[derive(Clone)]
pub struct LauncherContext {
    pub storage: Storage,
    pub runtime: Arc<tokio::runtime::Runtime>,
    pub db_path: PathBuf,
    pub locale: Locale,
    pub appearance_preference: Arc<Mutex<AppearanceSettings>>,
    pub recent_editor_files: Arc<Mutex<Vec<String>>>,
    pub is_quitting: Arc<AtomicBool>,
    pub is_switching_workspace: Arc<AtomicBool>,
    pub active_orchestrator: Arc<Mutex<Option<Arc<forja_tools::ProcessOrchestrator>>>>,
    pub active_docker_ids: Arc<Mutex<HashSet<String>>>,
}

#[derive(Clone, PartialEq, Eq)]
enum LauncherMode {
    Recent(Option<String>),
    OpenFile(Option<PathBuf>),
    NewWorkspace,
}

type OpenWorkspaceCallback = Arc<dyn Fn(WorkspaceOpenRequest, &mut App) + Send + Sync>;

/// Ventana de selección, apertura y creación de workspaces.
pub struct WorkspaceLauncherView {
    is_switching_workspace: Arc<AtomicBool>,
    recent_workspaces: Vec<WorkspaceRecord>,
    mode: LauncherMode,
    name_input: Entity<InputState>,
    new_directories: Vec<PathBuf>,
    custom_save_path: Option<PathBuf>,
    last_error: Option<String>,
    on_open: OpenWorkspaceCallback,
}

impl WorkspaceLauncherView {
    pub fn new(
        ctx: LauncherContext,
        on_open: OpenWorkspaceCallback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let storage = ctx.storage.clone();
        let recent_workspaces = ctx
            .runtime
            .block_on(async move { storage.list_workspaces().await })
            .unwrap_or_default();
        let mode = if let Some(first) = recent_workspaces.first() {
            LauncherMode::Recent(Some(first.id.clone()))
        } else {
            LauncherMode::NewWorkspace
        };
        let name_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Nombre del workspace");
            st.set_value("Mi Workspace", window, cx);
            st
        });

        Self {
            is_switching_workspace: Arc::clone(&ctx.is_switching_workspace),
            recent_workspaces,
            mode,
            name_input,
            new_directories: Vec::new(),
            custom_save_path: None,
            last_error: None,
            on_open,
        }
    }

    fn choose_open_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Seleccionar archivo workspace (.json)".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |view, cx| {
                    view.mode = LauncherMode::OpenFile(Some(path));
                    view.last_error = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn add_directory_for_new(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Añadir".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |view, cx| {
                    for p in paths {
                        if !view.new_directories.contains(&p) {
                            view.new_directories.push(p);
                        }
                    }
                    view.last_error = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn workspace_filename_for_name(name: &str) -> String {
        let mut slug = String::new();
        let mut prev_underscore = false;
        for ch in name.trim().chars() {
            if ch.is_ascii_alphanumeric() {
                slug.push(ch.to_ascii_lowercase());
                prev_underscore = false;
            } else if !prev_underscore && !slug.is_empty() {
                slug.push('_');
                prev_underscore = true;
            }
        }
        let slug = slug.trim_matches('_');
        let base = if slug.is_empty() { "workspace" } else { slug };
        format!("{base}_workspace.json")
    }

    fn resolved_save_path(&self, cx: &App) -> PathBuf {
        if let Some(custom) = &self.custom_save_path {
            return custom.clone();
        }
        let raw_name = self.name_input.read(cx).value().to_string();
        let filename = Self::workspace_filename_for_name(if raw_name.trim().is_empty() {
            "Mi Workspace"
        } else {
            &raw_name
        });
        let base_dir = self
            .new_directories
            .first()
            .cloned()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        base_dir.join(".forja").join(filename)
    }

    fn change_save_path(&mut self, cx: &mut Context<Self>) {
        let current = self.resolved_save_path(cx);
        let default_dir = current
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = current
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace.json")
            .to_string();

        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            match rx.await {
                Ok(Ok(Some(mut chosen_path))) => {
                    if chosen_path.extension().is_none() {
                        chosen_path.set_extension("json");
                    }
                    let _ = this.update(cx, |view, cx| {
                        view.custom_save_path = Some(chosen_path);
                        view.last_error = None;
                        cx.notify();
                    });
                }
                Ok(Ok(None)) => {}
                Ok(Err(err)) => {
                    let _ = this.update(cx, |view, cx| {
                        view.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |view, cx| {
                        view.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn save_and_create_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_name = self.name_input.read(cx).value().to_string();
        let name = if raw_name.trim().is_empty() {
            "Mi Workspace".to_string()
        } else {
            raw_name.trim().to_string()
        };
        let save_path = self.resolved_save_path(cx);
        let directories = self.new_directories.clone();
        self.is_switching_workspace.store(true, Ordering::SeqCst);
        (self.on_open)(
            WorkspaceOpenRequest::New {
                name,
                directories,
                save_path,
            },
            cx,
        );
        window.remove_window();
    }
}

fn render_repo_directories_box(
    scroll_id: &'static str,
    repositories: &[forja_core::config::RepositoryConfig],
    empty_label: &str,
    theme: &Theme,
) -> AnyElement {
    let rows: Vec<AnyElement> = repositories
        .iter()
        .map(|repo| {
            div()
                .v_flex()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(theme.secondary)
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .child(
                            svg()
                                .path(crate::icons::ICON_FOLDER_OUTLINE)
                                .size(px(14.0))
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .truncate()
                                .child(repo.id.clone()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(repo.path.clone()),
                )
                .into_any_element()
        })
        .collect();

    div()
        .v_flex()
        .flex_1()
        .min_h_0()
        .gap_1()
        .pt_2()
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(format!("Directorios ({})", repositories.len())),
        )
        .child(
            div()
                .id(scroll_id)
                .v_flex()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_2()
                .gap_1()
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .when(rows.is_empty(), |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(empty_label.to_string()),
                    )
                })
                .children(rows),
        )
        .into_any_element()
}

impl Render for WorkspaceLauncherView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mode = self.mode.clone();

        let recent_rows: Vec<AnyElement> = self
            .recent_workspaces
            .iter()
            .enumerate()
            .map(|(idx, ws)| {
                let ws_id = ws.id.clone();
                let is_selected = matches!(&mode, LauncherMode::Recent(Some(id)) if id == &ws.id);
                div()
                    .id(ElementId::Name(format!("launcher-recent-{idx}").into()))
                    .v_flex()
                    .gap_1()
                    .px_2()
                    .py_2()
                    .rounded(px(4.0))
                    .bg(if is_selected {
                        theme.secondary
                    } else {
                        theme.transparent
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mode = LauncherMode::Recent(Some(ws_id.clone()));
                        this.last_error = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(ws.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(ws.config_path.clone()),
                    )
                    .into_any_element()
            })
            .collect();

        let sidebar = div()
            .v_flex()
            .w(px(260.0))
            .min_w(px(240.0))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_sm()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child("Workspaces recientes"),
            )
            .child(
                div()
                    .id("launcher-recent-scroll")
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .gap_1()
                    .when(recent_rows.is_empty(), |el| {
                        el.child(
                            div()
                                .p_2()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("No hay workspaces recientes todavía."),
                        )
                    })
                    .children(recent_rows),
            )
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .p_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .child(
                        Button::new("launcher-new-btn")
                            .small()
                            .primary()
                            .label("+ Nuevo workspace")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mode = LauncherMode::NewWorkspace;
                                this.last_error = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("launcher-open-file-btn")
                            .small()
                            .outline()
                            .label("Abrir workspace...")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choose_open_file(cx);
                            })),
                    ),
            );

        let right_pane: AnyElement = match &mode {
            LauncherMode::Recent(Some(ws_id)) => {
                let selected = self
                    .recent_workspaces
                    .iter()
                    .find(|w| &w.id == ws_id)
                    .cloned();
                match selected {
                    Some(ws) => {
                        let id_open = ws.id.clone();
                        let loaded_cfg =
                            WorkspaceConfig::load_from_file(std::path::Path::new(&ws.config_path));
                        let (repos, empty_msg) = match &loaded_cfg {
                            Ok(cfg) => (
                                cfg.repositories.as_slice(),
                                "Este workspace no tiene directorios configurados.",
                            ),
                            Err(_) => (
                                [].as_slice(),
                                "No se pudo leer el archivo de configuración del workspace.",
                            ),
                        };
                        let dirs_box = render_repo_directories_box(
                            "launcher-recent-dirs-scroll",
                            repos,
                            empty_msg,
                            &theme,
                        );
                        div()
                            .v_flex()
                            .flex_1()
                            .size_full()
                            .justify_between()
                            .p_6()
                            .gap_3()
                            .child(
                                div()
                                    .v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_semibold()
                                            .text_color(theme.foreground)
                                            .child(ws.name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("Configuración: {}", ws.config_path)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("Última actividad: {}", ws.last_active_at)),
                                    )
                                    .child(dirs_box),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .justify_end()
                                    .child(
                                        Button::new("launcher-accept-recent")
                                            .primary()
                                            .label("Aceptar")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.is_switching_workspace
                                                    .store(true, Ordering::SeqCst);
                                                (this.on_open)(
                                                    WorkspaceOpenRequest::Saved {
                                                        workspace_id: id_open.clone(),
                                                    },
                                                    cx,
                                                );
                                                window.remove_window();
                                            })),
                                    ),
                            )
                            .into_any_element()
                    }
                    None => div().flex_1().into_any_element(),
                }
            }
            LauncherMode::OpenFile(Some(path)) => {
                let path_clone = path.clone();
                let preview = WorkspaceConfig::load_from_file(path);
                div()
                    .v_flex()
                    .flex_1()
                    .size_full()
                    .justify_between()
                    .p_6()
                    .gap_3()
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_h_0()
                            .gap_2()
                            .child(
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child("Abrir archivo de workspace"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(path.display().to_string()),
                            )
                            .child(match &preview {
                                Ok(cfg) => div()
                                    .v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .gap_1()
                                    .pt_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(theme.primary)
                                            .child(format!("Nombre: {}", cfg.name)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .child(format!(
                                                "Repositorios: {} · Procesos: {}",
                                                cfg.repositories.len(),
                                                cfg.services.processes.len()
                                            )),
                                    )
                                    .child(render_repo_directories_box(
                                        "launcher-open-dirs-scroll",
                                        &cfg.repositories,
                                        "Este archivo no tiene directorios configurados.",
                                        &theme,
                                    ))
                                    .into_any_element(),
                                Err(err) => div()
                                    .pt_2()
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(format!("Error leyendo archivo: {err}"))
                                    .into_any_element(),
                            }),
                    )
                    .child(
                        div()
                            .h_flex()
                            .justify_end()
                            .gap_2()
                            .when(preview.is_ok(), |el| {
                                el.child(
                                    Button::new("launcher-accept-file")
                                        .primary()
                                        .label("Aceptar")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.is_switching_workspace
                                                .store(true, Ordering::SeqCst);
                                            (this.on_open)(
                                                WorkspaceOpenRequest::FromFile {
                                                    config_path: path_clone.clone(),
                                                },
                                                cx,
                                            );
                                            window.remove_window();
                                        })),
                                )
                            }),
                    )
                    .into_any_element()
            }
            LauncherMode::NewWorkspace | LauncherMode::Recent(None) | LauncherMode::OpenFile(None) => {
                let dir_rows: Vec<AnyElement> = self
                    .new_directories
                    .iter()
                    .enumerate()
                    .map(|(idx, dir)| {
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(theme.secondary)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(dir.display().to_string()),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(format!("launcher-rm-dir-{idx}").into()))
                                    .px_1()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if idx < this.new_directories.len() {
                                            this.new_directories.remove(idx);
                                        }
                                        cx.notify();
                                    }))
                                    .child("×"),
                            )
                            .into_any_element()
                    })
                    .collect();

                div()
                    .v_flex()
                    .flex_1()
                    .size_full()
                    .justify_between()
                    .p_6()
                    .gap_3()
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_h_0()
                            .gap_3()
                            .child(
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child("Nuevo Workspace"),
                            )
                            .child(Input::new(&self.name_input))
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(theme.muted_foreground)
                                            .child(format!(
                                                "Directorios ({})",
                                                self.new_directories.len()
                                            )),
                                    )
                                    .child(
                                        Button::new("launcher-add-dir")
                                            .xsmall()
                                            .outline()
                                            .label("+ Añadir directorio")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.add_directory_for_new(cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .id("launcher-dirs-scroll")
                                    .v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .p_2()
                                    .gap_1()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(theme.border)
                                    .when(dir_rows.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child("Lista vacía. Pulsa '+ Añadir directorio' para incluir carpetas."),
                                        )
                                    })
                                    .children(dir_rows),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(theme.muted_foreground)
                                            .child("Ruta del workspace"),
                                    )
                                    .child(
                                        div()
                                            .h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .px_2()
                                                    .py_1()
                                                    .rounded(px(4.0))
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .bg(theme.secondary)
                                                    .text_xs()
                                                    .text_color(theme.foreground)
                                                    .truncate()
                                                    .child(
                                                        self.resolved_save_path(cx)
                                                            .display()
                                                            .to_string(),
                                                    ),
                                            )
                                            .child(
                                                Button::new("launcher-change-save-path")
                                                    .xsmall()
                                                    .outline()
                                                    .label("Cambiar")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.change_save_path(cx);
                                                    })),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(self.last_error.clone().unwrap_or_default()),
                            )
                            .child(
                                Button::new("launcher-accept-new")
                                    .primary()
                                    .label("Aceptar")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_and_create_new(window, cx);
                                    })),
                            ),
                    )
                    .into_any_element()
            }
        };

        div()
            .h_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(sidebar)
            .child(right_pane)
    }
}

/// Abre la ventana del selector de workspaces (recientes, nuevo o abrir desde archivo).
pub fn open_launcher_window(
    ctx: LauncherContext,
    on_open: OpenWorkspaceCallback,
    cx: &mut App,
) {
    let win_size = size(px(820.0), px(540.0));
    gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None, win_size, cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Forja ADE — Workspace".into()),
                ..Default::default()
            }),
            ..WindowOptions::default()
        },
        cx,
        move |window, cx| {
            let pref = *ctx
                .appearance_preference
                .lock()
                .expect("mutex appearance envenenado");
            if pref.window_mode == AppearancePreference::System
                || pref.editor_mode == AppearancePreference::System
                || pref.markdown_mode == AppearancePreference::System
            {
                apply_appearance(pref, Some(window), cx);
            }
            cx.new(|cx| WorkspaceLauncherView::new(ctx, on_open, window, cx))
        },
    )
    .detach_and_log_err(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn formats_workspace_filename_slug() {
        assert_eq!(
            WorkspaceLauncherView::workspace_filename_for_name("Mi proyecto"),
            "mi_proyecto_workspace.json"
        );
        assert_eq!(
            WorkspaceLauncherView::workspace_filename_for_name("  Forja-ADE 2  "),
            "forja_ade_2_workspace.json"
        );
    }
}
