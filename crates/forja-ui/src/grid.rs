use crate::chat::ChatHub;
use crate::diff::{
    DiffLineKind, DiffViewMode, compute_line_diff, diff_stats, to_split_rows,
};
use crate::editor::{CodeEditorBuffer, build_minimap_bars};
use crate::markdown::MarkdownBuffer;
use forja_agents::ExecutionMode;
use forja_core::{GridCellNode, MarkdownViewMode, ToolTab, WorkspaceLayout};
use forja_storage::Storage;
use forja_tools::{
    ProcessOrchestrator, ProcessStatus, PtyManager, build_miller_columns, quote_shell_path,
};
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Editor, Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::text::TextView;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

/// Payload arrastrado desde el gestor de archivos Miller Columns hacia cualquier celda o terminal.
#[derive(Clone)]
pub struct DraggedFile {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
}

struct DraggedFilePreview {
    label: String,
    is_dir: bool,
}

impl Render for DraggedFilePreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .py_1()
            .rounded(px(4.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .text_color(theme.foreground)
            .text_xs()
            .child(format!(
                "{} {}",
                if self.is_dir { "📁" } else { "📄" },
                self.label
            ))
    }
}

/// Estado compartido entre la ventana principal y las ventanas desacopladas del workspace.
#[derive(Clone)]
pub struct SharedAppState {
    pub workspace_id: String,
    pub workspace_name: String,
    pub workspace_root: PathBuf,
    pub db_path: PathBuf,
    pub layout: Arc<Mutex<WorkspaceLayout>>,
    pub layout_revision: Arc<AtomicU64>,
    pub storage: Storage,
    pub runtime: Arc<tokio::runtime::Runtime>,
    pub pty_manager: Arc<PtyManager>,
    pub orchestrator: Arc<ProcessOrchestrator>,
    pub chat_hub: Arc<ChatHub>,
}

/// Abre una ventana nativa GPUI para `target_window_id` (principal o desacoplada).
pub fn open_window_for_state(
    state: SharedAppState,
    target_window_id: Uuid,
    is_main_window: bool,
    cx: &mut App,
) {
    let win_size = if is_main_window {
        size(px(1280.0), px(800.0))
    } else {
        size(px(860.0), px(580.0))
    };

    gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None, win_size, cx,
            ))),
            ..WindowOptions::default()
        },
        cx,
        move |_, cx| cx.new(|cx| TilingGridView::new(state, target_window_id, is_main_window, cx)),
    )
    .detach_and_log_err(cx);
}

/// Vista del sistema *Tiling Grid* para una ventana específica (principal o desacoplada).
pub struct TilingGridView {
    state: SharedAppState,
    target_window_id: Uuid,
    is_main_window: bool,
    terminal_focus_handles: HashMap<Uuid, FocusHandle>,
    file_manager_scroll_handles: HashMap<Uuid, ScrollHandle>,
    pending_scroll_to_right: HashSet<Uuid>,
    chat_inputs: HashMap<Uuid, Entity<InputState>>,
    code_editors: HashMap<(Uuid, String), CodeEditorBuffer>,
    markdown_editors: HashMap<(Uuid, String), MarkdownBuffer>,
    diff_modes: HashMap<(Uuid, String), DiffViewMode>,
    selected_process_id: Option<String>,
    next_tool_counter: usize,
    status_message: String,
}

impl TilingGridView {
    pub fn new(
        state: SharedAppState,
        target_window_id: Uuid,
        is_main_window: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected_process_id = state.orchestrator.snapshot().first().map(|p| p.id.clone());

        let pty_bg = Arc::clone(&state.pty_manager);
        let orch_bg = Arc::clone(&state.orchestrator);
        let chat_bg = Arc::clone(&state.chat_hub);
        let layout_rev_bg = Arc::clone(&state.layout_revision);
        cx.spawn(async move |this, cx| {
            let mut last_rev = pty_bg.total_revision()
                + orch_bg.revision()
                + chat_bg.revision()
                + layout_rev_bg.load(Ordering::Relaxed);
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let current_rev = pty_bg.total_revision()
                    + orch_bg.revision()
                    + chat_bg.revision()
                    + layout_rev_bg.load(Ordering::Relaxed);
                if current_rev != last_rev {
                    last_rev = current_rev;
                    let alive = this.update(cx, |_, cx| cx.notify()).is_ok();
                    if !alive {
                        break;
                    }
                }
            }
        })
        .detach();

        Self {
            state,
            target_window_id,
            is_main_window,
            terminal_focus_handles: HashMap::new(),
            file_manager_scroll_handles: HashMap::new(),
            pending_scroll_to_right: HashSet::new(),
            chat_inputs: HashMap::new(),
            code_editors: HashMap::new(),
            markdown_editors: HashMap::new(),
            diff_modes: HashMap::new(),
            selected_process_id,
            next_tool_counter: 0,
            status_message: if is_main_window {
                "Layout cargado desde SQLite".into()
            } else {
                "Ventana desacoplada".into()
            },
        }
    }

    pub fn default_demo_layout(workspace_id: &str, name: &str) -> WorkspaceLayout {
        let mut layout = WorkspaceLayout::default_for_workspace(name, ".");
        let left_col = layout.main_window.columns[0].id;
        let _ = layout.adjust_column_weight(left_col, -0.3);

        if let Ok(right_col) = layout.split_column(
            left_col,
            ToolTab::Chat {
                session_id: Uuid::new_v4(),
            },
        ) {
            let _ = layout.adjust_column_weight(right_col, 0.8);
            if let Some(right_cell) = layout
                .main_window
                .columns
                .iter()
                .find(|c| c.id == right_col)
                .and_then(|c| c.cells.first())
                .map(|cell| cell.id)
            {
                let _ = layout.add_tab(
                    right_cell,
                    ToolTab::ProcessOrchestrator {
                        workspace_id: workspace_id.to_string(),
                    },
                );
                let _ = layout.select_tab(right_cell, 0);
                let _ = layout.split_cell(
                    right_cell,
                    ToolTab::Terminal {
                        pty_id: Uuid::new_v4(),
                        title: "zsh".into(),
                    },
                );
            }
        }
        layout
    }

    fn next_sample_tab(&mut self) -> ToolTab {
        let idx = self.next_tool_counter;
        self.next_tool_counter += 1;
        match idx % 10 {
            0 => ToolTab::Terminal {
                pty_id: Uuid::new_v4(),
                title: format!("zsh-{}", idx + 1),
            },
            1 => ToolTab::FileManager {
                current_path: ".".into(),
            },
            2 => ToolTab::ProcessOrchestrator {
                workspace_id: self.state.workspace_id.clone(),
            },
            3 => ToolTab::Chat {
                session_id: Uuid::new_v4(),
            },
            4 => ToolTab::CodeEditor {
                path: "crates/forja-core/src/layout.rs".into(),
                cursor_line: Some(1),
            },
            5 => ToolTab::MarkdownEditor {
                path: "README.md".into(),
                mode: MarkdownViewMode::Split,
            },
            6 => ToolTab::GitVisual {
                repository_id: "forja-ade".into(),
            },
            7 => ToolTab::ChromiumBrowser {
                url: "http://localhost:3000".into(),
                debug_port: 9222,
            },
            8 => ToolTab::RestClient {
                active_collection_id: None,
            },
            _ => ToolTab::DatabaseClient {
                connection_id: "postgres-dev".into(),
            },
        }
    }

    fn persist_snapshot(&mut self, layout_snapshot: WorkspaceLayout, label: impl Into<String>, cx: &mut Context<Self>) {
        self.state.layout_revision.fetch_add(1, Ordering::Relaxed);
        let storage = self.state.storage.clone();
        let workspace_id = self.state.workspace_id.clone();
        self.state.runtime.spawn(async move {
            let _ = storage.save_workspace_layout(&workspace_id, &layout_snapshot).await;
        });
        self.status_message = label.into();
        cx.notify();
    }

    fn mutate_layout<F, R>(&mut self, label: impl Into<String>, cx: &mut Context<Self>, f: F) -> Option<R>
    where
        F: FnOnce(&mut WorkspaceLayout) -> forja_core::Result<R>,
    {
        let (result, snapshot) = {
            let mut guard = self.state.layout.lock().expect("mutex layout envenenado");
            let res = f(&mut guard);
            let snap = res.as_ref().ok().map(|_| guard.clone());
            (res, snap)
        };
        match (result, snapshot) {
            (Ok(val), Some(snap)) => {
                self.persist_snapshot(snap, label, cx);
                Some(val)
            }
            (Err(err), _) => {
                self.status_message = format!("Aviso: {err}");
                cx.notify();
                None
            }
            _ => None,
        }
    }

    fn render_file_manager_body(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
        current_path: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let active_path = PathBuf::from(&current_path);
        let columns = build_miller_columns(&self.state.workspace_root, &active_path);
        let scroll_handle = self
            .file_manager_scroll_handles
            .entry(cell_id)
            .or_insert_with(ScrollHandle::new)
            .clone();
        if self.pending_scroll_to_right.remove(&cell_id) && !columns.is_empty() {
            scroll_handle.scroll_to_item(columns.len() - 1);
        }

        let active_is_file = self.state.workspace_root.join(&active_path).is_file();
        let active_path_for_open = current_path.clone();

        let header = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("Miller Columns · {current_path} (arrastra a Terminal o celda)")),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .when(active_is_file, |el| {
                        el.child(
                            Button::new(ElementId::Name(format!("fm-open-{cell_id}").into()))
                                .xsmall()
                                .primary()
                                .label("Abrir")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let dragged = DraggedFile {
                                        path: this.state.workspace_root.join(&active_path_for_open),
                                        name: active_path_for_open.clone(),
                                        is_dir: false,
                                    };
                                    let tab = tool_tab_for_dropped_path(
                                        &this.state.workspace_root,
                                        &dragged,
                                    );
                                    this.mutate_layout(
                                        format!("Abierto: {}", active_path_for_open),
                                        cx,
                                        |layout| layout.add_tab(cell_id, tab),
                                    );
                                })),
                        )
                    })
                    .child(
                        Button::new(ElementId::Name(format!("fm-root-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("↑ Raíz")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mutate_layout("Directorio raíz", cx, |layout| {
                                    layout.set_file_manager_path(cell_id, tab_index, ".".into())
                                });
                            })),
                    ),
            );

        let mut col_elements: Vec<AnyElement> = Vec::with_capacity(columns.len());
        for (col_idx, col) in columns.iter().enumerate() {
            let mut rows: Vec<AnyElement> = Vec::with_capacity(col.entries.len());
            for (entry_idx, entry) in col.entries.iter().enumerate() {
                let is_selected = col.selected_path.as_ref() == Some(&entry.path);
                let rel_path = entry
                    .path
                    .strip_prefix(&self.state.workspace_root)
                    .unwrap_or(&entry.path)
                    .to_string_lossy()
                    .into_owned();
                let is_dir = entry.is_dir;
                let drag_payload = DraggedFile {
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    is_dir,
                };
                let icon = if is_dir { "▸ 📁" } else { "  📄" };

                let row = div()
                    .id(ElementId::Name(
                        format!("fm-{cell_id}-{col_idx}-{entry_idx}").into(),
                    ))
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(if is_selected {
                        theme.secondary
                    } else {
                        theme.transparent
                    })
                    .text_xs()
                    .text_color(if is_selected {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let target = rel_path.clone();
                        if is_dir {
                            this.pending_scroll_to_right.insert(cell_id);
                        }
                        this.mutate_layout(format!("Abierto: {target}"), cx, |layout| {
                            layout.set_file_manager_path(cell_id, tab_index, target)
                        });
                    }))
                    .on_drag(drag_payload, |dragged, _, _, cx| {
                        cx.new(|_| DraggedFilePreview {
                            label: dragged.name.clone(),
                            is_dir: dragged.is_dir,
                        })
                    })
                    .child(format!("{icon} {}", entry.name))
                    .into_any_element();
                rows.push(row);
            }

            let col_view = div()
                .id(ElementId::Name(format!("fm-col-{cell_id}-{col_idx}").into()))
                .v_flex()
                .w(px(200.0))
                .min_w(px(200.0))
                .flex_shrink_0()
                .h_full()
                .p_1()
                .gap_1()
                .border_r_1()
                .border_color(theme.border)
                .overflow_y_scroll()
                .children(rows)
                .into_any_element();
            col_elements.push(col_view);
        }

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(header)
            .child(
                div()
                    .id(ElementId::Name(format!("fm-scroll-{cell_id}").into()))
                    .track_scroll(&scroll_handle)
                    .h_flex()
                    .flex_1()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_x_scroll()
                    .children(col_elements),
            )
            .into_any_element()
    }

    fn render_terminal_body(&mut self, pty_id: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let focus_handle = self
            .terminal_focus_handles
            .entry(pty_id)
            .or_insert_with(|| cx.focus_handle())
            .clone();

        let session = match self
            .state
            .pty_manager
            .get_or_spawn(pty_id, &self.state.workspace_root)
        {
            Ok(s) => s,
            Err(err) => {
                return div()
                    .flex_1()
                    .p_4()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(format!("Error iniciando PTY: {err}"))
                    .into_any_element();
            }
        };

        let alive = session.is_alive();
        let lines = session.snapshot_lines(40);
        let output_text = if lines.is_empty() {
            String::from(" ")
        } else {
            lines.join("\n")
        };

        let pty_ctrl_c = Arc::clone(&session);
        let pty_clear = Arc::clone(&session);
        let pty_key = Arc::clone(&session);
        let pty_drop = Arc::clone(&session);
        let focus_click = focus_handle.clone();

        let controls = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(if alive { "PTY LIVE" } else { "PTY EXITED" })
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(format!("({})", self.state.workspace_root.display())),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("pty-ctrlc-{pty_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("Ctrl+C")
                            .on_click(move |_, _, _| {
                                let _ = pty_ctrl_c.write_bytes(&[0x03]);
                            }),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("pty-clear-{pty_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("Clear")
                            .on_click(move |_, _, _| {
                                pty_clear.clear();
                            }),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("pty-restart-{pty_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("Restart")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let _ = this
                                    .state
                                    .pty_manager
                                    .restart(pty_id, &this.state.workspace_root);
                                this.status_message = "Terminal PTY reiniciada".into();
                                cx.notify();
                            })),
                    ),
            );

        let screen = div()
            .id(ElementId::Name(format!("pty-screen-{pty_id}").into()))
            .track_focus(&focus_handle)
            .flex_1()
            .size_full()
            .p_3()
            .bg(rgb(0x111318))
            .text_color(rgb(0xe5e7eb))
            .font_family("Menlo")
            .text_xs()
            .overflow_hidden()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus_click, cx);
            })
            .on_key_down(move |event, _, _| {
                if let Some(bytes) = keystroke_to_pty_bytes(&event.keystroke) {
                    let _ = pty_key.write_bytes(&bytes);
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedFile, _, cx| {
                let quoted = format!("{} ", quote_shell_path(&dragged.path));
                let _ = pty_drop.write_bytes(quoted.as_bytes());
                this.status_message = format!("Ruta inyectada en terminal: {}", dragged.name);
                cx.notify();
            }))
            .child(output_text);

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(controls)
            .child(screen)
            .into_any_element()
    }

    fn render_process_orchestrator_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let snapshots = self.state.orchestrator.snapshot();
        if self.selected_process_id.is_none() {
            self.selected_process_id = snapshots.first().map(|p| p.id.clone());
        }
        let selected_id = self.selected_process_id.clone();

        let mut list_items: Vec<AnyElement> = Vec::with_capacity(snapshots.len());
        for snap in &snapshots {
            let is_selected = selected_id.as_deref() == Some(snap.id.as_str());
            let (badge_label, badge_color) = match &snap.status {
                ProcessStatus::Running { port: Some(p), .. } => {
                    (format!("UP :{p}"), Hsla::from(rgb(0x22c55e)))
                }
                ProcessStatus::Running { port: None, .. } => {
                    ("UP".into(), Hsla::from(rgb(0x22c55e)))
                }
                ProcessStatus::Stopped => ("DOWN".into(), theme.muted_foreground),
                ProcessStatus::Exited { code } => {
                    (format!("EXIT({})", code.unwrap_or(-1)), theme.warning)
                }
                ProcessStatus::Failed { .. } => ("ERR".into(), theme.danger),
            };
            let is_running = matches!(snap.status, ProcessStatus::Running { .. });
            let proc_id_select = snap.id.clone();
            let proc_id_action = snap.id.clone();
            let proc_id_restart = snap.id.clone();

            let row = div()
                .id(ElementId::Name(format!("proc-row-{}", snap.id).into()))
                .h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(if is_selected {
                    theme.secondary
                } else {
                    theme.transparent
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_process_id = Some(proc_id_select.clone());
                    cx.notify();
                }))
                .child(
                    div()
                        .v_flex()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(snap.id.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(badge_color)
                                .child(badge_label),
                        ),
                )
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new(ElementId::Name(
                                format!("proc-toggle-{}", snap.id).into(),
                            ))
                            .xsmall()
                            .ghost()
                            .label(if is_running { "Stop" } else { "Start" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let orch = Arc::clone(&this.state.orchestrator);
                                let id = proc_id_action.clone();
                                this.selected_process_id = Some(id.clone());
                                this.state.runtime.spawn(async move {
                                    if is_running {
                                        let _ = orch.stop(&id).await;
                                    } else {
                                        let _ = orch.start(&id).await;
                                    }
                                });
                                cx.notify();
                            })),
                        )
                        .child(
                            Button::new(ElementId::Name(
                                format!("proc-restart-{}", snap.id).into(),
                            ))
                            .xsmall()
                            .ghost()
                            .label("↻")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let orch = Arc::clone(&this.state.orchestrator);
                                let id = proc_id_restart.clone();
                                this.selected_process_id = Some(id.clone());
                                this.state.runtime.spawn(async move {
                                    let _ = orch.restart(&id).await;
                                });
                                cx.notify();
                            })),
                        ),
                )
                .into_any_element();
            list_items.push(row);
        }

        let selected_proc = snapshots
            .iter()
            .find(|s| selected_id.as_deref() == Some(s.id.as_str()))
            .or_else(|| snapshots.first());

        let logs_panel = match selected_proc {
            Some(proc) => {
                let tail_start = proc.logs.len().saturating_sub(60);
                let log_text = if proc.logs.is_empty() {
                    format!(
                        "$ {}\n(sin logs todavía — pulsa Start para ejecutar)",
                        proc.command
                    )
                } else {
                    proc.logs[tail_start..].join("\n")
                };

                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .bg(theme.secondary)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{} — $ {}", proc.id, proc.command)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .size_full()
                            .p_3()
                            .bg(rgb(0x111318))
                            .text_color(rgb(0xd1d5db))
                            .font_family("Menlo")
                            .text_xs()
                            .overflow_hidden()
                            .child(log_text),
                    )
            }
            None => div().flex_1().p_4().child("No hay procesos configurados"),
        };

        div()
            .h_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .v_flex()
                    .w(px(230.0))
                    .h_full()
                    .p_2()
                    .gap_1()
                    .border_r_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .children(list_items),
            )
            .child(logs_panel)
            .into_any_element()
    }

    fn render_chat_body(
        &mut self,
        cell_id: Uuid,
        session_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        self.state.chat_hub.ensure_session(
            session_id,
            &self.state.workspace_id,
            &self.state.storage,
            &self.state.runtime,
        );
        let snap = self.state.chat_hub.snapshot(session_id);

        let input_entity = self
            .chat_inputs
            .entry(session_id)
            .or_insert_with(|| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("Escribe una instrucción o pregunta para el agente...")
                })
            })
            .clone();

        let is_plan_first = snap.execution_mode == ExecutionMode::PlanFirst;
        let is_streaming = snap.is_streaming;
        let provider_label = snap.provider.label();

        let header = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("chat-plan-{session_id}").into()))
                            .xsmall()
                            .label("Plan First")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.state
                                    .chat_hub
                                    .set_execution_mode(session_id, ExecutionMode::PlanFirst);
                                this.status_message = "Modo Chat: PlanFirst".into();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("chat-direct-{session_id}").into()))
                            .xsmall()
                            .label("Direct")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.state
                                    .chat_hub
                                    .set_execution_mode(session_id, ExecutionMode::Direct);
                                this.status_message = "Modo Chat: Direct".into();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if is_plan_first {
                                "· [PlanFirst]"
                            } else {
                                "· [Direct]"
                            }),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(
                            format!("chat-provider-{session_id}").into(),
                        ))
                        .xsmall()
                        .ghost()
                        .label(format!("Agente: {provider_label}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.state.chat_hub.cycle_provider(session_id);
                            cx.notify();
                        })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("chat-branch-{session_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("⑂ Ramificar")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let child_id = this.state.chat_hub.branch_session(
                                    session_id,
                                    &this.state.workspace_id,
                                    &this.state.storage,
                                    &this.state.runtime,
                                );
                                this.mutate_layout("Sesión de chat ramificada", cx, |layout| {
                                    layout.add_tab(cell_id, ToolTab::Chat { session_id: child_id })
                                });
                            })),
                    ),
            );

        let mut msg_elements: Vec<AnyElement> = Vec::new();
        if snap.messages.is_empty() && !is_streaming {
            msg_elements.push(
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Inicia una conversación con el agente. Prueba escribir un plan o incluir `git push` para validar la tarjeta de permisos.")
                    .into_any_element(),
            );
        } else {
            for msg in &snap.messages {
                let is_user = msg.role == "user";
                let bubble_bg = if is_user {
                    theme.secondary
                } else {
                    theme.background
                };
                let role_label = if is_user {
                    "Tú".to_string()
                } else {
                    msg.sender.clone()
                };
                msg_elements.push(
                    div()
                        .v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(bubble_bg)
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(role_label),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(msg.content.clone()),
                        )
                        .into_any_element(),
                );
            }
        }

        if is_streaming {
            if !snap.streaming_thinking.is_empty() {
                msg_elements.push(
                    div()
                        .p_2()
                        .rounded(px(6.0))
                        .bg(theme.secondary)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("Razonamiento: {}", snap.streaming_thinking))
                        .into_any_element(),
                );
            }
            if !snap.streaming_content.is_empty() {
                msg_elements.push(
                    div()
                        .p_2()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.foreground)
                        .child(snap.streaming_content.clone())
                        .into_any_element(),
                );
            }
        }

        for perm in &snap.pending_permissions {
            let req_id = perm.request_id;
            msg_elements.push(
                div()
                    .v_flex()
                    .gap_2()
                    .p_2()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(if perm.is_dangerous {
                        theme.danger
                    } else {
                        theme.warning
                    })
                    .bg(theme.secondary)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(match &perm.target_path {
                                Some(p) => format!(
                                    "Permiso requerido: {} ({})",
                                    perm.action_description,
                                    p.display()
                                ),
                                None => format!("Permiso requerido: {}", perm.action_description),
                            }),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap_2()
                            .child(
                                Button::new(ElementId::Name(format!("perm-allow-{req_id}").into()))
                                    .xsmall()
                                    .primary()
                                    .label("Aprobar")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.state.chat_hub.resolve_permission(
                                            session_id,
                                            req_id,
                                            true,
                                        );
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new(ElementId::Name(format!("perm-deny-{req_id}").into()))
                                    .xsmall()
                                    .outline()
                                    .label("Rechazar")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.state.chat_hub.resolve_permission(
                                            session_id,
                                            req_id,
                                            false,
                                        );
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element(),
            );
        }

        let input_for_send = input_entity.clone();
        let input_for_drop = input_entity.clone();

        let composer = div()
            .h_flex()
            .items_center()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(div().flex_1().min_w_0().child(Input::new(&input_entity)))
            .child(
                Button::new(ElementId::Name(format!("chat-send-{session_id}").into()))
                    .small()
                    .primary()
                    .label(if is_streaming { "..." } else { "Enviar" })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let prompt = input_for_send.read(cx).value().to_string();
                        if prompt.trim().is_empty() {
                            return;
                        }
                        input_for_send.update(cx, |state, cx| {
                            state.set_value("", window, cx);
                        });
                        this.state.chat_hub.send_prompt(
                            session_id,
                            &this.state.workspace_id,
                            prompt,
                            this.state.workspace_root.clone(),
                            &this.state.storage,
                            &this.state.runtime,
                        );
                        cx.notify();
                    })),
            );

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .on_drop(cx.listener(move |this, dragged: &DraggedFile, window, cx| {
                let rel = dragged
                    .path
                    .strip_prefix(&this.state.workspace_root)
                    .unwrap_or(&dragged.path)
                    .to_string_lossy()
                    .into_owned();
                let current = input_for_drop.read(cx).value().to_string();
                let next_val = if current.is_empty() {
                    format!("@{rel} ")
                } else {
                    format!("{current} @{rel} ")
                };
                input_for_drop.update(cx, |state, cx| {
                    state.set_value(next_val, window, cx);
                });
                this.status_message = format!("Referencia añadida al chat: {rel}");
                cx.notify();
            }))
            .child(header)
            .child(
                div()
                    .id(ElementId::Name(format!("chat-msgs-{session_id}").into()))
                    .v_flex()
                    .flex_1()
                    .size_full()
                    .min_h_0()
                    .p_3()
                    .gap_2()
                    .overflow_y_scroll()
                    .children(msg_elements),
            )
            .child(composer)
            .into_any_element()
    }

    fn render_code_editor_body(
        &mut self,
        cell_id: Uuid,
        path: String,
        cursor_line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let key = (cell_id, path.clone());
        let workspace_root = self.state.workspace_root.clone();

        if !self.code_editors.contains_key(&key) {
            let buf = CodeEditorBuffer::open(&workspace_root, &path, cursor_line, window, cx);
            self.code_editors.insert(key.clone(), buf);
        }

        let (
            display_path,
            language,
            is_dirty,
            line_count,
            show_goto,
            show_find,
            saved_content,
            current_content,
            editor_state,
            goto_input,
            find_input,
            replace_input,
            minimap_bars,
        ) = {
            let buf = self.code_editors.get(&key).expect("CodeEditorBuffer recién insertado");
            let content = buf.current_content(cx);
            (
                buf.display_path.clone(),
                buf.language,
                buf.is_dirty(cx),
                content.lines().count().max(1),
                buf.show_goto_bar,
                buf.show_find_bar,
                buf.saved_content.clone(),
                content.clone(),
                buf.editor_state.clone(),
                buf.goto_input.clone(),
                buf.find_input.clone(),
                buf.replace_input.clone(),
                build_minimap_bars(&content, 72),
            )
        };

        let diff_mode = self
            .diff_modes
            .get(&key)
            .copied()
            .unwrap_or(DiffViewMode::Off);
        let diff_lines = if diff_mode != DiffViewMode::Off {
            compute_line_diff(&saved_content, &current_content)
        } else {
            Vec::new()
        };
        let (added_count, removed_count) = diff_stats(&diff_lines);

        let key_save = key.clone();
        let key_goto_toggle = key.clone();
        let key_find_toggle = key.clone();
        let key_diff_toggle = key.clone();
        let key_reload = key.clone();
        let key_shortcuts = key.clone();
        let key_goto_exec = key.clone();
        let key_replace_exec = key.clone();
        let key_minimap = key.clone();

        let toolbar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .text_color(theme.foreground)
                            .child(if is_dirty {
                                format!("● {display_path}")
                            } else {
                                display_path.clone()
                            }),
                    )
                    .child(
                        div()
                            .px_1()
                            .rounded(px(3.0))
                            .bg(theme.background)
                            .text_color(theme.muted_foreground)
                            .child(format!("{language} · {line_count} líneas")),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("ed-save-{cell_id}").into()))
                            .xsmall()
                            .primary()
                            .label("Guardar (⌘S)")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(buf) = this.code_editors.get_mut(&key_save) {
                                    match buf.save(cx) {
                                        Ok(()) => {
                                            this.status_message =
                                                format!("Guardado: {}", buf.display_path);
                                        }
                                        Err(err) => {
                                            this.status_message =
                                                format!("Error al guardar: {err}");
                                        }
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("ed-goto-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("Ir a línea")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(buf) = this.code_editors.get_mut(&key_goto_toggle) {
                                    buf.show_goto_bar = !buf.show_goto_bar;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("ed-find-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("Buscar/Reemplazar")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(buf) = this.code_editors.get_mut(&key_find_toggle) {
                                    buf.show_find_bar = !buf.show_find_bar;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("ed-diff-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label(if diff_mode == DiffViewMode::Off {
                                diff_mode.label().to_string()
                            } else {
                                format!("{} (+{added_count}/-{removed_count})", diff_mode.label())
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = this
                                    .diff_modes
                                    .get(&key_diff_toggle)
                                    .copied()
                                    .unwrap_or(DiffViewMode::Off)
                                    .next();
                                this.diff_modes.insert(key_diff_toggle.clone(), next);
                                this.status_message = format!("Comparador: {}", next.label());
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("ed-reload-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("Recargar")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(buf) = this.code_editors.get_mut(&key_reload) {
                                    match buf.reload(window, cx) {
                                        Ok(()) => {
                                            this.status_message =
                                                format!("Recargado: {}", buf.display_path);
                                        }
                                        Err(err) => {
                                            this.status_message =
                                                format!("Error al recargar: {err}");
                                        }
                                    }
                                    cx.notify();
                                }
                            })),
                    ),
            );

        let mut container = div()
            .id(ElementId::Name(format!("ed-wrap-{cell_id}").into()))
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let cmd_or_ctrl =
                    event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if !cmd_or_ctrl {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "s" => {
                        if let Some(buf) = this.code_editors.get_mut(&key_shortcuts) {
                            if let Err(err) = buf.save(cx) {
                                this.status_message = format!("Error al guardar: {err}");
                            } else {
                                this.status_message = format!("Guardado: {}", buf.display_path);
                            }
                            cx.notify();
                        }
                    }
                    "g" => {
                        if let Some(buf) = this.code_editors.get_mut(&key_shortcuts) {
                            buf.show_goto_bar = !buf.show_goto_bar;
                            cx.notify();
                        }
                    }
                    "f" => {
                        if let Some(buf) = this.code_editors.get_mut(&key_shortcuts) {
                            buf.show_find_bar = !buf.show_find_bar;
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            }))
            .child(toolbar);

        if show_goto {
            let goto_input_read = goto_input.clone();
            container = container.child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(div().w(px(160.0)).child(Input::new(&goto_input)))
                    .child(
                        Button::new(ElementId::Name(format!("ed-goto-btn-{cell_id}").into()))
                            .xsmall()
                            .primary()
                            .label("Ir")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let raw = goto_input_read.read(cx).value().to_string();
                                if let Ok(line) = raw.trim().parse::<usize>()
                                    && let Some(buf) = this.code_editors.get(&key_goto_exec)
                                {
                                    buf.jump_to_line(line, window, cx);
                                    this.status_message = format!("Ir a línea {line}");
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }

        if show_find {
            container = container.child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(div().flex_1().min_w_0().child(Input::new(&find_input)))
                    .child(div().flex_1().min_w_0().child(Input::new(&replace_input)))
                    .child(
                        Button::new(ElementId::Name(format!("ed-rep-btn-{cell_id}").into()))
                            .xsmall()
                            .primary()
                            .label("Reemplazar todo")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(buf) = this.code_editors.get_mut(&key_replace_exec) {
                                    let count = buf.replace_all(window, cx);
                                    this.status_message =
                                        format!("{count} reemplazo(s) aplicados");
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }

        if diff_mode == DiffViewMode::Inline {
            let mut rows = Vec::with_capacity(diff_lines.len());
            for line in &diff_lines {
                let (prefix, bg, text_color) = match line.kind {
                    DiffLineKind::Context => (" ", theme.transparent, theme.muted_foreground),
                    DiffLineKind::Added => ("+", Hsla::from(rgb(0x14532d)), Hsla::from(rgb(0xbbf7d0))),
                    DiffLineKind::Removed => ("-", Hsla::from(rgb(0x7f1d1d)), Hsla::from(rgb(0xfecaca))),
                };
                let old_no = line
                    .old_line
                    .map(|n| format!("{n:>4}"))
                    .unwrap_or_else(|| "    ".into());
                let new_no = line
                    .new_line
                    .map(|n| format!("{n:>4}"))
                    .unwrap_or_else(|| "    ".into());
                rows.push(
                    div()
                        .h_flex()
                        .gap_2()
                        .px_2()
                        .py(px(1.0))
                        .bg(bg)
                        .text_color(text_color)
                        .font_family("Menlo")
                        .text_xs()
                        .child(format!("{old_no} {new_no} {prefix} {}", line.text))
                        .into_any_element(),
                );
            }
            return container
                .child(
                    div()
                        .id(ElementId::Name(format!("ed-diff-inline-{cell_id}").into()))
                        .v_flex()
                        .flex_1()
                        .size_full()
                        .min_h_0()
                        .p_2()
                        .bg(rgb(0x111318))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element();
        }

        if diff_mode == DiffViewMode::Split {
            let split_rows = to_split_rows(&diff_lines);
            let mut left_els = Vec::with_capacity(split_rows.len());
            let mut right_els = Vec::with_capacity(split_rows.len());
            for row in &split_rows {
                let (l_bg, l_fg, l_txt) = match &row.left {
                    Some(l) => (
                        Hsla::from(rgb(0x7f1d1d)),
                        Hsla::from(rgb(0xfecaca)),
                        format!("{:>4} - {}", l.old_line.unwrap_or(0), l.text),
                    ),
                    None => (theme.transparent, theme.muted_foreground, String::new()),
                };
                let (l_bg, l_fg) = match row.left.as_ref().map(|l| l.kind) {
                    Some(DiffLineKind::Context) => (theme.transparent, theme.muted_foreground),
                    _ => (l_bg, l_fg),
                };
                left_els.push(
                    div()
                        .px_2()
                        .py(px(1.0))
                        .bg(l_bg)
                        .text_color(l_fg)
                        .font_family("Menlo")
                        .text_xs()
                        .child(if l_txt.is_empty() { " ".into() } else { l_txt })
                        .into_any_element(),
                );

                let (r_bg, r_fg, r_txt) = match &row.right {
                    Some(r) if r.kind == DiffLineKind::Added => (
                        Hsla::from(rgb(0x14532d)),
                        Hsla::from(rgb(0xbbf7d0)),
                        format!("{:>4} + {}", r.new_line.unwrap_or(0), r.text),
                    ),
                    Some(r) => (
                        theme.transparent,
                        theme.muted_foreground,
                        format!("{:>4}   {}", r.new_line.unwrap_or(0), r.text),
                    ),
                    None => (theme.transparent, theme.muted_foreground, String::new()),
                };
                right_els.push(
                    div()
                        .px_2()
                        .py(px(1.0))
                        .bg(r_bg)
                        .text_color(r_fg)
                        .font_family("Menlo")
                        .text_xs()
                        .child(if r_txt.is_empty() { " ".into() } else { r_txt })
                        .into_any_element(),
                );
            }

            return container
                .child(
                    div()
                        .id(ElementId::Name(format!("ed-diff-split-{cell_id}").into()))
                        .h_flex()
                        .flex_1()
                        .size_full()
                        .min_h_0()
                        .bg(rgb(0x111318))
                        .overflow_y_scroll()
                        .child(
                            div()
                                .v_flex()
                                .flex_1()
                                .min_w_0()
                                .border_r_1()
                                .border_color(theme.border)
                                .children(left_els),
                        )
                        .child(div().v_flex().flex_1().min_w_0().children(right_els)),
                )
                .into_any_element();
        }

        let mut minimap_items: Vec<AnyElement> = Vec::with_capacity(minimap_bars.len());
        for (bar_idx, (target_line, density)) in minimap_bars.into_iter().enumerate() {
            let key_jump = key_minimap.clone();
            let bar_width = (density * 72.0).max(8.0);
            let bar = div()
                .id(ElementId::Name(
                    format!("ed-mm-{cell_id}-{bar_idx}").into(),
                ))
                .w(px(bar_width))
                .h(px(3.0))
                .rounded(px(1.0))
                .bg(theme.muted_foreground)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(buf) = this.code_editors.get(&key_jump) {
                        buf.jump_to_line(target_line, window, cx);
                        this.status_message = format!("Minimapa → línea {target_line}");
                        cx.notify();
                    }
                }))
                .into_any_element();
            minimap_items.push(bar);
        }

        let minimap = div()
            .id(ElementId::Name(format!("ed-minimap-{cell_id}").into()))
            .v_flex()
            .w(px(88.0))
            .min_w(px(88.0))
            .flex_shrink_0()
            .h_full()
            .p_2()
            .gap_1()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .overflow_y_scroll()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Minimapa"),
            )
            .children(minimap_items);

        container
            .child(
                div()
                    .h_flex()
                    .flex_1()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .child(Editor::new(&editor_state).h_full().bordered(false)),
                    )
                    .child(minimap),
            )
            .into_any_element()
    }

    fn render_markdown_editor_body(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
        path: String,
        mode: MarkdownViewMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let key = (cell_id, path.clone());
        let workspace_root = self.state.workspace_root.clone();

        if !self.markdown_editors.contains_key(&key) {
            let buf = MarkdownBuffer::open(&workspace_root, &path, window, cx);
            self.markdown_editors.insert(key.clone(), buf);
        }

        let (display_path, is_dirty, content, editor_state, preview_scroll) = {
            let buf = self
                .markdown_editors
                .get(&key)
                .expect("MarkdownBuffer recién insertado");
            (
                buf.display_path.clone(),
                buf.is_dirty(cx),
                buf.current_content(cx),
                buf.editor_state.clone(),
                buf.preview_scroll.clone(),
            )
        };

        let key_save = key.clone();
        let key_shortcut = key.clone();
        let key_sync_top = key.clone();
        let key_sync_mid = key.clone();
        let key_sync_bot = key.clone();

        let format_buttons: [(&str, &str); 6] = [
            ("H1", "# "),
            ("H2", "## "),
            ("B", "**negrita**"),
            ("I", "*cursiva*"),
            ("Code", "```rust\n\n```"),
            ("Lista", "- elemento"),
        ];

        let mut fmt_row = div().h_flex().items_center().gap_1();
        for (btn_idx, (label, snippet)) in format_buttons.into_iter().enumerate() {
            let key_fmt = key.clone();
            fmt_row = fmt_row.child(
                Button::new(ElementId::Name(format!("md-fmt-{cell_id}-{btn_idx}").into()))
                    .xsmall()
                    .ghost()
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(buf) = this.markdown_editors.get(&key_fmt) {
                            buf.insert_format_snippet(snippet, window, cx);
                            this.status_message = format!("Formato aplicado: {label}");
                            cx.notify();
                        }
                    })),
            );
        }

        let toolbar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(if is_dirty {
                                format!("● {display_path}")
                            } else {
                                display_path.clone()
                            }),
                    )
                    .child(fmt_row),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("md-raw-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label(if mode == MarkdownViewMode::Raw {
                                "[Raw]"
                            } else {
                                "Raw"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mutate_layout("Vista Markdown: Raw", cx, |layout| {
                                    layout.set_markdown_mode(cell_id, tab_index, MarkdownViewMode::Raw)
                                });
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("md-split-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label(if mode == MarkdownViewMode::Split {
                                "[Split]"
                            } else {
                                "Split"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mutate_layout("Vista Markdown: Split", cx, |layout| {
                                    layout.set_markdown_mode(cell_id, tab_index, MarkdownViewMode::Split)
                                });
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("md-prev-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label(if mode == MarkdownViewMode::Preview {
                                "[Preview]"
                            } else {
                                "Preview"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mutate_layout("Vista Markdown: Preview", cx, |layout| {
                                    layout.set_markdown_mode(
                                        cell_id,
                                        tab_index,
                                        MarkdownViewMode::Preview,
                                    )
                                });
                            })),
                    )
                    .when(mode != MarkdownViewMode::Raw, |el| {
                        el.child(
                            Button::new(ElementId::Name(format!("md-sync-top-{cell_id}").into()))
                                .xsmall()
                                .ghost()
                                .label("Sync↑")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(buf) = this.markdown_editors.get(&key_sync_top) {
                                        buf.sync_preview_scroll(0.0);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new(ElementId::Name(format!("md-sync-mid-{cell_id}").into()))
                                .xsmall()
                                .ghost()
                                .label("50%")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(buf) = this.markdown_editors.get(&key_sync_mid) {
                                        buf.sync_preview_scroll(0.5);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new(ElementId::Name(format!("md-sync-bot-{cell_id}").into()))
                                .xsmall()
                                .ghost()
                                .label("Sync↓")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(buf) = this.markdown_editors.get(&key_sync_bot) {
                                        buf.sync_preview_scroll(1.0);
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(
                        Button::new(ElementId::Name(format!("md-save-{cell_id}").into()))
                            .xsmall()
                            .primary()
                            .label("Guardar (⌘S)")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(buf) = this.markdown_editors.get_mut(&key_save) {
                                    match buf.save(cx) {
                                        Ok(()) => {
                                            this.status_message =
                                                format!("Guardado: {}", buf.display_path);
                                        }
                                        Err(err) => {
                                            this.status_message =
                                                format!("Error al guardar: {err}");
                                        }
                                    }
                                    cx.notify();
                                }
                            })),
                    ),
            );

        let preview_pane = div()
            .id(ElementId::Name(format!("md-preview-{cell_id}").into()))
            .track_scroll(&preview_scroll)
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .p_4()
            .overflow_y_scroll()
            .child(TextView::markdown(
                ElementId::Name(format!("md-tv-{cell_id}").into()),
                content,
            ));

        let editor_pane = div()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(Editor::new(&editor_state).h_full().bordered(false));

        let body: AnyElement = match mode {
            MarkdownViewMode::Raw => editor_pane.into_any_element(),
            MarkdownViewMode::Preview => preview_pane.into_any_element(),
            MarkdownViewMode::Split => div()
                .h_flex()
                .flex_1()
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(
                    div()
                        .flex_1()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .border_r_1()
                        .border_color(theme.border)
                        .child(editor_pane),
                )
                .child(preview_pane)
                .into_any_element(),
        };

        div()
            .id(ElementId::Name(format!("md-wrap-{cell_id}").into()))
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let cmd_or_ctrl =
                    event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if cmd_or_ctrl && event.keystroke.key.as_str() == "s"
                    && let Some(buf) = this.markdown_editors.get_mut(&key_shortcut)
                {
                    if let Err(err) = buf.save(cx) {
                        this.status_message = format!("Error al guardar: {err}");
                    } else {
                        this.status_message = format!("Guardado: {}", buf.display_path);
                    }
                    cx.notify();
                }
            }))
            .child(toolbar)
            .child(body)
            .into_any_element()
    }

    fn render_cell(
        &mut self,
        cell: &GridCellNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let cell_id = cell.id;
        let target_window_id = self.target_window_id;
        let active_idx = cell
            .active_tab_index
            .min(cell.tabs.len().saturating_sub(1));
        let active_tab = cell.tabs.get(active_idx).cloned();

        let mut cell_box = div()
            .v_flex()
            .w_full()
            .min_h_0()
            .flex_basis(px(0.0))
            .overflow_hidden()
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background);
        cell_box.style().flex_grow = Some(cell.height_weight);

        let mut tab_elements: Vec<AnyElement> = Vec::with_capacity(cell.tabs.len());
        for (idx, tab) in cell.tabs.iter().enumerate() {
            let is_active = idx == active_idx;
            let bg = if is_active {
                theme.secondary
            } else {
                theme.transparent
            };
            let text_color = if is_active {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            let tab_to_close = tab.clone();

            let tab_el = div()
                .id(ElementId::Name(format!("tab-{cell_id}-{idx}").into()))
                .h_flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(bg)
                .text_color(text_color)
                .text_xs()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.mutate_layout("Pestaña seleccionada", cx, |layout| {
                        layout.select_tab(cell_id, idx)
                    });
                }))
                .child(tab.display_title())
                .child(
                    div()
                        .id(ElementId::Name(format!("close-tab-{cell_id}-{idx}").into()))
                        .px_1()
                        .rounded(px(3.0))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let ToolTab::Terminal { pty_id, .. } = tab_to_close {
                                this.state.pty_manager.remove(pty_id);
                                this.terminal_focus_handles.remove(&pty_id);
                            } else if let ToolTab::CodeEditor { path, .. } = &tab_to_close {
                                this.code_editors.remove(&(cell_id, path.clone()));
                                this.diff_modes.remove(&(cell_id, path.clone()));
                            } else if let ToolTab::MarkdownEditor { path, .. } = &tab_to_close {
                                this.markdown_editors.remove(&(cell_id, path.clone()));
                            }
                            this.mutate_layout("Pestaña cerrada", cx, |layout| {
                                layout.close_tab(cell_id, idx)
                            });
                        }))
                        .child("×"),
                )
                .into_any_element();
            tab_elements.push(tab_el);
        }

        let tabs_row = div()
            .h_flex()
            .items_center()
            .gap_1()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .children(tab_elements);

        let header = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.tab_bar)
            .child(tabs_row)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("add-tab-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("+ Tab")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let tab = this.next_sample_tab();
                                this.mutate_layout("Pestaña añadida", cx, |layout| {
                                    layout.add_tab(cell_id, tab)
                                });
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("split-col-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("| Col")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let tab = this.next_sample_tab();
                                this.mutate_layout("Columna dividida", cx, |layout| {
                                    let col_id = layout
                                        .window_by_id(target_window_id)
                                        .and_then(|w| {
                                            w.columns.iter().find(|c| {
                                                c.cells.iter().any(|item| item.id == cell_id)
                                            })
                                        })
                                        .map(|c| c.id)
                                        .ok_or(forja_core::ForjaError::LayoutNodeNotFound(cell_id))?;
                                    layout.split_column(col_id, tab)
                                });
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("split-row-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("— Row")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let tab = this.next_sample_tab();
                                this.mutate_layout("Celda dividida", cx, |layout| {
                                    layout.split_cell(cell_id, tab)
                                });
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("detach-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("↗")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(detached_id) =
                                    this.mutate_layout("Panel desacoplado", cx, |layout| {
                                        layout.detach_tab(cell_id, active_idx)
                                    })
                                {
                                    open_window_for_state(
                                        this.state.clone(),
                                        detached_id,
                                        false,
                                        cx,
                                    );
                                }
                            })),
                    ),
            );

        let is_terminal_or_chat = matches!(
            active_tab,
            Some(ToolTab::Terminal { .. } | ToolTab::Chat { .. })
        );
        let body: AnyElement = match active_tab {
            Some(ToolTab::Chat { session_id }) => {
                self.render_chat_body(cell_id, session_id, window, cx)
            }
            Some(ToolTab::CodeEditor { path, cursor_line }) => {
                self.render_code_editor_body(cell_id, path, cursor_line, window, cx)
            }
            Some(ToolTab::MarkdownEditor { path, mode }) => {
                self.render_markdown_editor_body(cell_id, active_idx, path, mode, window, cx)
            }
            Some(ToolTab::FileManager { current_path }) => {
                self.render_file_manager_body(cell_id, active_idx, current_path, cx)
            }
            Some(ToolTab::Terminal { pty_id, .. }) => self.render_terminal_body(pty_id, cx),
            Some(ToolTab::ProcessOrchestrator { .. }) => self.render_process_orchestrator_body(cx),
            Some(tab) => div()
                .v_flex()
                .flex_1()
                .size_full()
                .p_4()
                .gap_2()
                .justify_center()
                .items_center()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.secondary)
                        .text_xs()
                        .text_color(theme.secondary_foreground)
                        .child(tab.badge()),
                )
                .child(Label::new(tab.display_title()).text_lg())
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tab.summary()),
                )
                .into_any_element(),
            None => div().flex_1().p_4().child("Celda vacía").into_any_element(),
        };

        let mut cell_el = cell_box.child(header).child(body);
        if !is_terminal_or_chat {
            cell_el = cell_el.on_drop(cx.listener(move |this, dragged: &DraggedFile, _, cx| {
                let tab = tool_tab_for_dropped_path(&this.state.workspace_root, dragged);
                this.mutate_layout(format!("Abierto por Drop: {}", dragged.name), cx, |layout| {
                    layout.add_tab(cell_id, tab)
                });
            }));
        }
        cell_el
    }
}

impl Render for TilingGridView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (cols_count, cells_count, tabs_count, last_col_id, columns) = {
            let guard = self.state.layout.lock().expect("mutex layout envenenado");
            let (cols, cells, tabs) = guard.stats_for_window(self.target_window_id);
            let cols_vec = guard
                .window_by_id(self.target_window_id)
                .map(|w| w.columns.clone())
                .unwrap_or_default();
            let last_col = cols_vec.last().map(|c| c.id);
            (cols, cells, tabs, last_col, cols_vec)
        };

        let target_window_id = self.target_window_id;
        let is_main = self.is_main_window;

        let mut action_bar = div()
            .h_flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(self.status_message.clone()),
            )
            .child(
                Button::new(ElementId::Name(
                    format!("top-add-col-{target_window_id}").into(),
                ))
                .small()
                .primary()
                .label("+ Columna")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(cid) = last_col_id {
                        let tab = this.next_sample_tab();
                        this.mutate_layout("Columna añadida", cx, |layout| {
                            layout.split_column(cid, tab)
                        });
                    }
                })),
            );

        if is_main {
            action_bar = action_bar.child(
                Button::new("top-reset-layout")
                    .small()
                    .outline()
                    .label("Reset Layout")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let default_layout = Self::default_demo_layout(
                            &this.state.workspace_id,
                            &this.state.workspace_name,
                        );
                        let new_main_id = default_layout.main_window.id;
                        this.target_window_id = new_main_id;
                        this.mutate_layout("Layout restaurado", cx, |layout| {
                            *layout = default_layout;
                            Ok(())
                        });
                    })),
            );
        } else {
            action_bar = action_bar
                .child(
                    Button::new(ElementId::Name(
                        format!("reattach-win-{target_window_id}").into(),
                    ))
                    .small()
                    .outline()
                    .label("Reacoplar")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this
                            .mutate_layout("Ventana reacoplada", cx, |layout| {
                                layout.reattach_window(target_window_id)
                            })
                            .is_some()
                        {
                            window.remove_window();
                        }
                    })),
                )
                .child(
                    Button::new(ElementId::Name(
                        format!("close-win-{target_window_id}").into(),
                    ))
                    .small()
                    .ghost()
                    .label("Cerrar")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this
                            .mutate_layout("Ventana desacoplada cerrada", cx, |layout| {
                                layout.close_detached_window(target_window_id)
                            })
                            .is_some()
                        {
                            window.remove_window();
                        }
                    })),
                );
        }

        let top_bar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_3()
                    .child(Label::new(if is_main {
                        "Forja ADE"
                    } else {
                        "Forja ADE · Ventana"
                    })
                    .text_sm())
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} · {} cols · {} celdas · {} tabs",
                                self.state.workspace_name, cols_count, cells_count, tabs_count
                            )),
                    ),
            )
            .child(action_bar);

        let mut col_elements: Vec<AnyElement> = Vec::with_capacity(columns.len());
        for col in &columns {
            let mut cell_elements: Vec<AnyElement> = Vec::with_capacity(col.cells.len());
            for cell in &col.cells {
                cell_elements.push(self.render_cell(cell, window, cx).into_any_element());
            }

            let mut col_box = div()
                .v_flex()
                .h_full()
                .min_w_0()
                .min_h_0()
                .flex_basis(px(0.0))
                .gap_2()
                .children(cell_elements);
            col_box.style().flex_grow = Some(col.width_weight);
            col_elements.push(col_box.into_any_element());
        }

        let grid_body = div()
            .h_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .gap_2()
            .p_2()
            .bg(theme.background)
            .children(col_elements);

        let bottom_bar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(format!("Workspace: {}", self.state.workspace_id))
            .child(format!("SQLite: {}", self.state.db_path.display()));

        div()
            .v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(top_bar)
            .child(grid_body)
            .child(bottom_bar)
    }
}

fn tool_tab_for_dropped_path(workspace_root: &Path, dragged: &DraggedFile) -> ToolTab {
    let rel = dragged
        .path
        .strip_prefix(workspace_root)
        .unwrap_or(&dragged.path)
        .to_string_lossy()
        .into_owned();

    if dragged.is_dir {
        return ToolTab::FileManager { current_path: rel };
    }

    let ext = dragged
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "md" | "markdown" => ToolTab::MarkdownEditor {
            path: rel,
            mode: MarkdownViewMode::Split,
        },
        "pdf" | "png" | "jpg" | "jpeg" | "svg" | "webp" => ToolTab::MediaPdfViewer { path: rel },
        _ => ToolTab::CodeEditor {
            path: rel,
            cursor_line: Some(1),
        },
    }
}

fn keystroke_to_pty_bytes(keystroke: &Keystroke) -> Option<Vec<u8>> {
    if keystroke.modifiers.control {
        match keystroke.key.as_str() {
            "c" => return Some(vec![0x03]),
            "d" => return Some(vec![0x04]),
            "l" => return Some(vec![0x0c]),
            _ => {}
        }
    }

    match keystroke.key.as_str() {
        "enter" => Some(vec![b'\r']),
        "backspace" => Some(vec![0x7f]),
        "tab" => Some(vec![b'\t']),
        "escape" => Some(vec![0x1b]),
        "up" => Some(b"\x1b[A".to_vec()),
        "down" => Some(b"\x1b[B".to_vec()),
        "right" => Some(b"\x1b[C".to_vec()),
        "left" => Some(b"\x1b[D".to_vec()),
        "space" => Some(vec![b' ']),
        _ => keystroke.key_char.as_ref().map(|s| s.as_bytes().to_vec()),
    }
}
