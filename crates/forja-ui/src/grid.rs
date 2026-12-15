use forja_core::{GridCellNode, ToolTab, WorkspaceLayout};
use forja_storage::Storage;
use gpui_kit::component::button::*;
use gpui_kit::component::label::Label;
use gpui_kit::component::*;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

/// Vista principal del sistema *Tiling Grid* con persistencia automática en SQLite.
pub struct TilingGridView {
    workspace_id: String,
    workspace_name: String,
    db_path: PathBuf,
    layout: WorkspaceLayout,
    storage: Storage,
    runtime: Arc<tokio::runtime::Runtime>,
    next_tool_counter: usize,
    status_message: String,
}

impl TilingGridView {
    pub fn new(
        workspace_id: String,
        workspace_name: String,
        db_path: PathBuf,
        layout: WorkspaceLayout,
        storage: Storage,
        runtime: Arc<tokio::runtime::Runtime>,
    ) -> Self {
        Self {
            workspace_id,
            workspace_name,
            db_path,
            layout,
            storage,
            runtime,
            next_tool_counter: 0,
            status_message: "Layout cargado desde SQLite".into(),
        }
    }

    pub fn default_demo_layout(name: &str) -> WorkspaceLayout {
        let mut layout = WorkspaceLayout::default_for_workspace(name, ".");
        let left_col = layout.main_window.columns[0].id;
        let _ = layout.adjust_column_weight(left_col, -0.5);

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
            1 => ToolTab::Chat {
                session_id: Uuid::new_v4(),
            },
            2 => ToolTab::CodeEditor {
                path: "crates/forja-core/src/layout.rs".into(),
                cursor_line: Some(1),
            },
            3 => ToolTab::GitVisual {
                repository_id: "forja-ade".into(),
            },
            4 => ToolTab::ChromiumBrowser {
                url: "http://localhost:3000".into(),
                debug_port: 9222,
            },
            5 => ToolTab::RestClient {
                active_collection_id: None,
            },
            6 => ToolTab::DatabaseClient {
                connection_id: "postgres-dev".into(),
            },
            _ => ToolTab::DockerManager,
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

    fn render_cell(
        &self,
        cell: &GridCellNode,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

        let body = match active_tab {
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
                ),
            None => div().flex_1().p_4().child("Celda vacía"),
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
                                this.layout = Self::default_demo_layout(&this.workspace_name);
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
