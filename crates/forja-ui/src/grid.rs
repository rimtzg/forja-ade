use forja_core::{GridCellNode, ToolTab, WorkspaceLayout};
use forja_storage::Storage;
use forja_tools::{ProcessOrchestrator, ProcessStatus, PtyManager};
use gpui_kit::component::button::*;
use gpui_kit::component::label::Label;
use gpui_kit::component::*;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// Vista principal del sistema *Tiling Grid* con persistencia automática en SQLite,
/// terminales PTY reales y orquestador de procesos estilo `mprocs`.
pub struct TilingGridView {
    workspace_id: String,
    workspace_name: String,
    workspace_root: PathBuf,
    db_path: PathBuf,
    layout: WorkspaceLayout,
    storage: Storage,
    runtime: Arc<tokio::runtime::Runtime>,
    pty_manager: Arc<PtyManager>,
    orchestrator: Arc<ProcessOrchestrator>,
    terminal_focus_handles: HashMap<Uuid, FocusHandle>,
    selected_process_id: Option<String>,
    next_tool_counter: usize,
    status_message: String,
}

impl TilingGridView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workspace_id: String,
        workspace_name: String,
        workspace_root: PathBuf,
        db_path: PathBuf,
        layout: WorkspaceLayout,
        storage: Storage,
        runtime: Arc<tokio::runtime::Runtime>,
        pty_manager: Arc<PtyManager>,
        orchestrator: Arc<ProcessOrchestrator>,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected_process_id = orchestrator.snapshot().first().map(|p| p.id.clone());

        let pty_bg = Arc::clone(&pty_manager);
        let orch_bg = Arc::clone(&orchestrator);
        cx.spawn(async move |this, cx| {
            let mut last_rev = pty_bg.total_revision() + orch_bg.revision();
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let current_rev = pty_bg.total_revision() + orch_bg.revision();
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
            workspace_id,
            workspace_name,
            workspace_root,
            db_path,
            layout,
            storage,
            runtime,
            pty_manager,
            orchestrator,
            terminal_focus_handles: HashMap::new(),
            selected_process_id,
            next_tool_counter: 0,
            status_message: "Layout cargado desde SQLite".into(),
        }
    }

    pub fn default_demo_layout(workspace_id: &str, name: &str) -> WorkspaceLayout {
        let mut layout = WorkspaceLayout::default_for_workspace(name, ".");
        let left_col = layout.main_window.columns[0].id;
        let _ = layout.adjust_column_weight(left_col, -0.5);

        if let Ok(right_col) = layout.split_column(
            left_col,
            ToolTab::ProcessOrchestrator {
                workspace_id: workspace_id.to_string(),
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
        match idx % 8 {
            0 => ToolTab::Terminal {
                pty_id: Uuid::new_v4(),
                title: format!("zsh-{}", idx + 1),
            },
            1 => ToolTab::ProcessOrchestrator {
                workspace_id: self.workspace_id.clone(),
            },
            2 => ToolTab::Chat {
                session_id: Uuid::new_v4(),
            },
            3 => ToolTab::CodeEditor {
                path: "crates/forja-core/src/layout.rs".into(),
                cursor_line: Some(1),
            },
            4 => ToolTab::GitVisual {
                repository_id: "forja-ade".into(),
            },
            5 => ToolTab::ChromiumBrowser {
                url: "http://localhost:3000".into(),
                debug_port: 9222,
            },
            6 => ToolTab::RestClient {
                active_collection_id: None,
            },
            _ => ToolTab::DatabaseClient {
                connection_id: "postgres-dev".into(),
            },
        }
    }

    fn persist_layout(&mut self, label: impl Into<String>, cx: &mut Context<Self>) {
        let storage = self.storage.clone();
        let workspace_id = self.workspace_id.clone();
        let layout = self.layout.clone();
        self.runtime.spawn(async move {
            let _ = storage.save_workspace_layout(&workspace_id, &layout).await;
        });
        self.status_message = label.into();
        cx.notify();
    }

    fn render_terminal_body(&mut self, pty_id: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let focus_handle = self
            .terminal_focus_handles
            .entry(pty_id)
            .or_insert_with(|| cx.focus_handle())
            .clone();

        let session = match self.pty_manager.get_or_spawn(pty_id, &self.workspace_root) {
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
                            .child(format!("({})", self.workspace_root.display())),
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
                                let _ = this.pty_manager.restart(pty_id, &this.workspace_root);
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
        let snapshots = self.orchestrator.snapshot();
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
                                let orch = Arc::clone(&this.orchestrator);
                                let id = proc_id_action.clone();
                                this.selected_process_id = Some(id.clone());
                                this.runtime.spawn(async move {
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
                                let orch = Arc::clone(&this.orchestrator);
                                let id = proc_id_restart.clone();
                                this.selected_process_id = Some(id.clone());
                                this.runtime.spawn(async move {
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
                    format!("$ {}\n(sin logs todavía — pulsa Start para ejecutar)", proc.command)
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

    fn render_cell(&mut self, cell: &GridCellNode, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let cell_id = cell.id;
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
                    if this.layout.select_tab(cell_id, idx).is_ok() {
                        this.persist_layout("Pestaña seleccionada", cx);
                    }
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
                                this.pty_manager.remove(pty_id);
                                this.terminal_focus_handles.remove(&pty_id);
                            }
                            if this.layout.close_tab(cell_id, idx).is_ok() {
                                this.persist_layout("Pestaña cerrada", cx);
                            }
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
                                if this.layout.add_tab(cell_id, tab).is_ok() {
                                    this.persist_layout("Pestaña añadida", cx);
                                }
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("split-col-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("| Col")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let col_id = this
                                    .layout
                                    .main_window
                                    .columns
                                    .iter()
                                    .find(|c| c.cells.iter().any(|item| item.id == cell_id))
                                    .map(|c| c.id);
                                if let Some(cid) = col_id {
                                    let tab = this.next_sample_tab();
                                    if this.layout.split_column(cid, tab).is_ok() {
                                        this.persist_layout("Columna dividida", cx);
                                    }
                                }
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("split-row-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("— Row")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let tab = this.next_sample_tab();
                                if this.layout.split_cell(cell_id, tab).is_ok() {
                                    this.persist_layout("Celda dividida", cx);
                                }
                            })),
                    ),
            );

        let body: AnyElement = match active_tab {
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

        cell_box.child(header).child(body)
    }
}

impl Render for TilingGridView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (cols_count, cells_count, tabs_count) = self.layout.window_stats();
        let last_col_id = self.layout.main_window.columns.last().map(|c| c.id);
        let columns = self.layout.main_window.columns.clone();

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
                    .child(Label::new("Forja ADE").text_sm())
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} · {} cols · {} celdas · {} tabs",
                                self.workspace_name, cols_count, cells_count, tabs_count
                            )),
                    ),
            )
            .child(
                div()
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
                        Button::new("top-add-col")
                            .small()
                            .primary()
                            .label("+ Columna")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(cid) = last_col_id {
                                    let tab = this.next_sample_tab();
                                    if this.layout.split_column(cid, tab).is_ok() {
                                        this.persist_layout("Columna añadida", cx);
                                    }
                                }
                            })),
                    )
                    .child(
                        Button::new("top-reset-layout")
                            .small()
                            .outline()
                            .label("Reset Layout")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.layout =
                                    Self::default_demo_layout(&this.workspace_id, &this.workspace_name);
                                this.persist_layout("Layout restaurado", cx);
                            })),
                    ),
            );

        let mut col_elements: Vec<AnyElement> = Vec::with_capacity(columns.len());
        for col in &columns {
            let mut cell_elements: Vec<AnyElement> = Vec::with_capacity(col.cells.len());
            for cell in &col.cells {
                cell_elements.push(self.render_cell(cell, cx).into_any_element());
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
            .child(format!("Workspace: {}", self.workspace_id))
            .child(format!("SQLite: {}", self.db_path.display()));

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
