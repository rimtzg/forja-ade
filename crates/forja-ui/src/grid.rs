use crate::cdp::{CdpPanelState, CdpPanelTab};
use crate::chat::ChatHub;
use crate::database::DatabasePanelState;
use crate::diff::{DiffLineKind, DiffViewMode, compute_line_diff, to_split_rows};
use crate::docker::DockerPanelState;
use crate::editor::{
    CodeEditorBuffer, format_editor_tab_name, is_untitled_path,
};
use crate::git::{GitPanelState, UnifiedDiffLineKind, parse_unified_diff};
use crate::icons::{
    ICON_CHEVRON_RIGHT, ICON_CODE_TAGS, ICON_COLLAPSE_ALL_OUTLINE, ICON_CONSOLE, ICON_DOTS_VERTICAL,
    ICON_EXPAND_ALL_OUTLINE, ICON_FILE_CODE_OUTLINE, ICON_FILE_DOCUMENT_OUTLINE,
    ICON_FILE_IMAGE, ICON_FILE_MINUS, ICON_FILE_PLUS_OUTLINE, ICON_FILE_TREE,
    ICON_FOLDER_HOME_OUTLINE, ICON_FOLDER_OUTLINE, ICON_FOLDER_PLUS_OUTLINE, ICON_FORMAT_BOLD,
    ICON_FORMAT_ITALIC, ICON_FORMAT_LIST_BULLETED, ICON_FORMAT_LIST_CHECKS,
    ICON_FORMAT_LIST_NUMBERED, ICON_FORMAT_QUOTE_CLOSE, ICON_FORMAT_SIZE,
    ICON_FORMAT_STRIKETHROUGH, ICON_IMPORT, ICON_LINK_VARIANT, ICON_PLAY, ICON_POWERLINE_ARROW,
    ICON_REDO,
    ICON_RESTART, ICON_SOURCE_BRANCH, ICON_SOURCE_BRANCH_PLUS, ICON_SOURCE_MERGE, ICON_STOP,
    ICON_TABLE, ICON_TAG_EDIT_OUTLINE, ICON_TRASH_CAN_OUTLINE, ICON_TRAY_ARROW_DOWN,
    ICON_TRAY_ARROW_UP, ICON_UNDO, ICON_VIEW_COLUMN_OUTLINE,
    ICON_VIEW_SPLIT_VERTICAL, current_os_icon, git_status_color, git_status_icon_path,
};
use crate::markdown::{MarkdownBuffer, MarkdownFormatAction, split_markdown_blocks};
use crate::media::MediaViewerState;
use crate::mobile::MobilePanelState;
use crate::palette::{PaletteCommandAction, PaletteMode, PaletteOverlayState};
use crate::rest::{
    RestClientState, RestEditTarget, RestHistoryEntry, RestInlineEdit, RestRequestTab,
    RestResponseTab, RestSidebarMode, RestVariableStoreState,
};
use forja_agents::ExecutionMode;
use forja_core::{
    CodeEditorFile, ColumnInsertEdge, FileManagerViewMode, GridCellNode, Locale,
    MarkdownViewMode, TextKey, ToolTab, WindowBounds as CoreWindowBounds, WindowPlacementState,
    WorkspaceConfig, WorkspaceLayout, t,
};
use forja_core::config::{
    DockerServiceConfig, ProcessConfig, RepositoryConfig, RestClientConfig, RestFormFieldConfig,
    RestGroupConfig, RestHeaderConfig, RestOpenApiSourceConfig, RestRequestConfig,
};
use forja_storage::{
    RestHistoryRecord, RestVariableRecord, RestVariableStoreRecord, Storage,
};
use forja_tools::{
    COMMON_HTTP_HEADERS, CdpController, HttpMethod, MediaKind, MobilePlatform, OpenApiImportResult,
    ProcessOrchestrator, ProcessStatus, PtyManager, RestBodyKind, RestFormField, RestGroup,
    RestHeader, RestOpenApiSource, RestRequestSpec, boot_device, build_multi_root_file_tree,
    build_multi_root_miller_columns_with_options, capture_device_logs, capture_screenshot,
    checkout_branch, clone_repo, commit_file_diff, commit_files, commit_staged, container_action,
    container_logs, create_branch, create_directory_in, create_file_in, delete_file,
    execute_rest_request, file_diff, forja_container_name, format_byte_size, format_json_body,
    format_xml_body, import_openapi_from_url, init_repo,
    inspect_docker, inspect_repo, list_docker_networks, list_docker_volumes, list_tables,
    open_existing_repo, open_in_system_viewer, parse_ansi_lines, pull_repo, push_repo,
    quote_shell_path, run_configured_service, run_query, shutdown_device, squash_and_merge,
    stage_file, start_docker_daemon, stop_and_remove_container, to_virtual_miller_path,
    unstage_file,
};
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::base::input as base_input;
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::input::{Editor, Input, InputState};
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

gpui_kit::actions!(
    forja,
    [
        QuitApp,
        CloseActiveTab,
        ResetLayoutAction,
        ReattachWindowAction,
        OpenCommandPaletteAction,
        OpenQuickOpenAction,
        DismissOverlayAction,
        SwitchWorkspaceAction,
        TerminalTabAction,
        TerminalBacktabAction
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearancePreference {
    System,
    Light,
    Dark,
}

impl AppearancePreference {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    #[default]
    Classic,
    Dracula,
}

impl ThemeChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Dracula => "dracula",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value {
            "dracula" => Self::Dracula,
            _ => Self::Classic,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceTarget {
    Window,
    Editor,
    Markdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppearanceSettings {
    pub window_mode: AppearancePreference,
    pub window_theme: ThemeChoice,
    pub editor_mode: AppearancePreference,
    pub editor_theme: ThemeChoice,
    pub markdown_mode: AppearancePreference,
    pub markdown_theme: ThemeChoice,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            window_mode: AppearancePreference::System,
            window_theme: ThemeChoice::Classic,
            editor_mode: AppearancePreference::System,
            editor_theme: ThemeChoice::Classic,
            markdown_mode: AppearancePreference::System,
            markdown_theme: ThemeChoice::Classic,
        }
    }
}

#[derive(gpui_kit::Action, Clone, PartialEq)]
#[action(namespace = forja, no_json)]
pub struct SetAppearanceAction {
    pub target: AppearanceTarget,
    pub mode: Option<AppearancePreference>,
    pub theme: Option<ThemeChoice>,
}

const DRACULA_THEME_JSON: &str = include_str!("../assets/themes/dracula.json");

/// Registra los temas personalizados (Alucard claro y Dracula oscuro) en `ThemeRegistry`.
pub fn install_custom_themes(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    if let Err(err) = registry.load_themes_from_str(DRACULA_THEME_JSON) {
        eprintln!("No se pudo cargar el tema Dracula/Alucard: {err}");
    }
}

fn resolve_mode(pref: AppearancePreference, system_mode: ThemeMode) -> ThemeMode {
    match pref {
        AppearancePreference::System => system_mode,
        AppearancePreference::Light => ThemeMode::Light,
        AppearancePreference::Dark => ThemeMode::Dark,
    }
}

fn build_highlight_theme(
    choice: ThemeChoice,
    mode: ThemeMode,
    cx: &App,
) -> Arc<HighlightTheme> {
    let mut base = if mode.is_dark() {
        (*HighlightTheme::default_dark()).clone()
    } else {
        (*HighlightTheme::default_light()).clone()
    };

    if choice == ThemeChoice::Dracula {
        let name = if mode.is_dark() { "Dracula" } else { "Alucard" };
        if let Some(cfg) = ThemeRegistry::global(cx).themes().get(name) {
            base.name = cfg.name.to_string();
            base.appearance = cfg.mode;
            if let Some(style) = &cfg.highlight {
                base.style = style.clone();
            }
        }
    }

    Arc::new(base)
}

/// Aplica de forma independiente la apariencia de la ventana y del editor de código.
pub fn apply_appearance(
    settings: AppearanceSettings,
    mut window: Option<&mut Window>,
    cx: &mut App,
) {
    let system_appearance = window
        .as_ref()
        .map(|w| w.appearance())
        .unwrap_or_else(|| cx.window_appearance());
    let system_mode: ThemeMode = system_appearance.into();

    let win_mode = resolve_mode(settings.window_mode, system_mode);
    let ed_mode = resolve_mode(settings.editor_mode, system_mode);

    let (light_cfg, dark_cfg) = {
        let registry = ThemeRegistry::global(cx);
        let light = match settings.window_theme {
            ThemeChoice::Classic => registry.default_light_theme().clone(),
            ThemeChoice::Dracula => registry
                .themes()
                .get("Alucard")
                .cloned()
                .unwrap_or_else(|| registry.default_light_theme().clone()),
        };
        let dark = match settings.window_theme {
            ThemeChoice::Classic => registry.default_dark_theme().clone(),
            ThemeChoice::Dracula => registry
                .themes()
                .get("Dracula")
                .cloned()
                .unwrap_or_else(|| registry.default_dark_theme().clone()),
        };
        (light, dark)
    };

    if !cx.has_global::<Theme>() {
        Theme::change(win_mode, window.as_deref_mut(), cx);
    }
    {
        let global_theme = Theme::global_mut(cx);
        global_theme.light_theme = light_cfg;
        global_theme.dark_theme = dark_cfg;
    }
    Theme::change(win_mode, window, cx);

    let editor_highlight = build_highlight_theme(settings.editor_theme, ed_mode, cx);
    Theme::global_mut(cx).highlight_theme = editor_highlight;
    cx.refresh_windows();
}

fn build_markdown_theme(settings: AppearanceSettings, window: &Window, cx: &App) -> Theme {
    let system_mode: ThemeMode = window.appearance().into();
    let md_mode = resolve_mode(settings.markdown_mode, system_mode);

    let cfg = {
        let registry = ThemeRegistry::global(cx);
        match (settings.markdown_theme, md_mode.is_dark()) {
            (ThemeChoice::Classic, false) => registry.default_light_theme().clone(),
            (ThemeChoice::Classic, true) => registry.default_dark_theme().clone(),
            (ThemeChoice::Dracula, false) => registry
                .themes()
                .get("Alucard")
                .cloned()
                .unwrap_or_else(|| registry.default_light_theme().clone()),
            (ThemeChoice::Dracula, true) => registry
                .themes()
                .get("Dracula")
                .cloned()
                .unwrap_or_else(|| registry.default_dark_theme().clone()),
        }
    };

    let mut md_theme = cx.theme().clone();
    md_theme.apply_config(&cfg);
    md_theme.mode = md_mode;
    md_theme.highlight_theme = build_highlight_theme(settings.markdown_theme, md_mode, cx);
    md_theme
}

struct ScopedThemeElement {
    theme: Theme,
    child: AnyElement,
}

impl ScopedThemeElement {
    fn new(theme: Theme, child: impl IntoElement) -> Self {
        Self {
            theme,
            child: child.into_any_element(),
        }
    }
}

impl Element for ScopedThemeElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        std::mem::swap(Theme::global_mut(cx), &mut self.theme);
        let layout_id = self.child.request_layout(window, cx);
        std::mem::swap(Theme::global_mut(cx), &mut self.theme);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        std::mem::swap(Theme::global_mut(cx), &mut self.theme);
        self.child.prepaint(window, cx);
        std::mem::swap(Theme::global_mut(cx), &mut self.theme);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        std::mem::swap(Theme::global_mut(cx), &mut self.theme);
        self.child.paint(window, cx);
        std::mem::swap(Theme::global_mut(cx), &mut self.theme);
    }
}

#[derive(gpui_kit::Action, Clone, PartialEq)]
#[action(namespace = forja, no_json)]
pub struct OpenToolAction {
    pub tool: ToolKind,
    pub placement: ToolPlacement,
}

fn build_appearance_target_submenu(
    locale: Locale,
    target: AppearanceTarget,
    title_key: TextKey,
    active_mode: AppearancePreference,
    active_theme: ThemeChoice,
) -> MenuItem {
    let mode_items: Vec<MenuItem> = [
        (AppearancePreference::System, TextKey::MenuAppearanceSystem),
        (AppearancePreference::Light, TextKey::MenuAppearanceLight),
        (AppearancePreference::Dark, TextKey::MenuAppearanceDark),
    ]
    .into_iter()
    .map(|(pref, key)| {
        let base = t(locale, key);
        let label = if active_mode == pref {
            format!("✓ {base}")
        } else {
            base.to_string()
        };
        MenuItem::action(
            label,
            SetAppearanceAction {
                target,
                mode: Some(pref),
                theme: None,
            },
        )
    })
    .collect();

    let theme_items: Vec<MenuItem> = [
        (ThemeChoice::Classic, TextKey::MenuThemeClassic),
        (ThemeChoice::Dracula, TextKey::MenuThemeDracula),
    ]
    .into_iter()
    .map(|(choice, key)| {
        let base = t(locale, key);
        let label = if active_theme == choice {
            format!("✓ {base}")
        } else {
            base.to_string()
        };
        MenuItem::action(
            label,
            SetAppearanceAction {
                target,
                mode: None,
                theme: Some(choice),
            },
        )
    })
    .collect();

    MenuItem::submenu(Menu {
        name: t(locale, title_key).into(),
        items: vec![
            MenuItem::submenu(Menu {
                name: t(locale, TextKey::MenuAppearanceMode).into(),
                items: mode_items,
                disabled: false,
            }),
            MenuItem::submenu(Menu {
                name: t(locale, TextKey::MenuAppearanceTheme).into(),
                items: theme_items,
                disabled: false,
            }),
        ],
        disabled: false,
    })
}

/// Construye la barra de menú nativa del sistema para Forja ADE en el idioma activo.
pub fn build_app_menus(locale: Locale, appearance: AppearanceSettings) -> Vec<Menu> {
    let mut tool_items: Vec<MenuItem> = ToolKind::ALL
        .iter()
        .map(|&tool| {
            MenuItem::action(
                tool.menu_label(locale),
                OpenToolAction {
                    tool,
                    placement: ToolPlacement::ActiveTab,
                },
            )
        })
        .collect();
    tool_items.push(MenuItem::separator());
    tool_items.push(MenuItem::action(
        t(locale, TextKey::MenuResetLayout),
        ResetLayoutAction,
    ));

    vec![
        Menu {
            name: "Forja ADE".into(),
            items: vec![
                MenuItem::action(
                    t(locale, TextKey::MenuSwitchWorkspace),
                    SwitchWorkspaceAction,
                ),
                MenuItem::separator(),
                MenuItem::action(t(locale, TextKey::MenuQuit), QuitApp),
            ],
            disabled: false,
        },
        Menu {
            name: t(locale, TextKey::MenuWindow).into(),
            items: vec![
                MenuItem::action(
                    t(locale, TextKey::MenuCommandPalette),
                    OpenCommandPaletteAction,
                ),
                MenuItem::action(t(locale, TextKey::MenuQuickOpen), OpenQuickOpenAction),
                MenuItem::separator(),
                MenuItem::action(t(locale, TextKey::MenuCloseTab), CloseActiveTab),
                MenuItem::action(t(locale, TextKey::MenuReattachWindow), ReattachWindowAction),
                MenuItem::separator(),
                MenuItem::submenu(Menu {
                    name: t(locale, TextKey::MenuAppearance).into(),
                    items: vec![
                        build_appearance_target_submenu(
                            locale,
                            AppearanceTarget::Window,
                            TextKey::MenuAppearanceWindow,
                            appearance.window_mode,
                            appearance.window_theme,
                        ),
                        build_appearance_target_submenu(
                            locale,
                            AppearanceTarget::Editor,
                            TextKey::MenuAppearanceEditor,
                            appearance.editor_mode,
                            appearance.editor_theme,
                        ),
                        build_appearance_target_submenu(
                            locale,
                            AppearanceTarget::Markdown,
                            TextKey::MenuAppearanceMarkdown,
                            appearance.markdown_mode,
                            appearance.markdown_theme,
                        ),
                    ],
                    disabled: false,
                }),
            ],
            disabled: false,
        },
        Menu {
            name: t(locale, TextKey::MenuTools).into(),
            items: tool_items,
            disabled: false,
        },
    ]
}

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
            .h_flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .rounded(px(4.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .text_color(theme.foreground)
            .text_xs()
            .child(
                svg()
                    .path(if self.is_dir {
                        ICON_FOLDER_OUTLINE
                    } else {
                        ICON_FILE_CODE_OUTLINE
                    })
                    .size(px(14.0))
                    .flex_shrink_0()
                    .text_color(theme.foreground),
            )
            .child(self.label.clone())
    }
}

/// Payload arrastrado al mover una pestaña de herramienta entre celdas del *Tiling Grid*.
#[derive(Clone)]
pub struct DraggedTab {
    pub source_cell_id: Uuid,
    pub tab_index: usize,
    pub title: String,
    pub tab: ToolTab,
}

struct DraggedTabPreview {
    title: String,
}

impl Render for DraggedTabPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .py_1()
            .rounded(px(4.0))
            .border_1()
            .border_color(theme.primary)
            .bg(theme.secondary)
            .text_color(theme.foreground)
            .text_xs()
            .child(format!("⇄ {}", self.title))
    }
}

/// Posición donde abrir una herramienta respecto al grid activo.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolPlacement {
    ActiveTab,
    ColumnLeft,
    RowBelow,
    ColumnRight,
}

/// Catálogo de herramientas nativas disponibles desde el menú del sistema.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Chat,
    FileManager,
    Terminal,
    ProcessOrchestrator,
    CodeEditor,
    MarkdownEditor,
    GitVisual,
    ChromiumBrowser,
    RestClient,
    DatabaseClient,
    DockerManager,
    MobileEmulator,
    MediaPdfViewer,
}

impl ToolKind {
    pub const ALL: [Self; 13] = [
        Self::Chat,
        Self::FileManager,
        Self::Terminal,
        Self::ProcessOrchestrator,
        Self::CodeEditor,
        Self::MarkdownEditor,
        Self::GitVisual,
        Self::ChromiumBrowser,
        Self::RestClient,
        Self::DatabaseClient,
        Self::DockerManager,
        Self::MobileEmulator,
        Self::MediaPdfViewer,
    ];

    pub fn menu_label(self, locale: Locale) -> &'static str {
        match self {
            Self::Chat => t(locale, TextKey::ToolChat),
            Self::FileManager => t(locale, TextKey::ToolFiles),
            Self::Terminal => t(locale, TextKey::ToolTerminal),
            Self::ProcessOrchestrator => t(locale, TextKey::ToolProcesses),
            Self::CodeEditor => t(locale, TextKey::ToolCodeEditor),
            Self::MarkdownEditor => t(locale, TextKey::ToolMarkdown),
            Self::GitVisual => t(locale, TextKey::ToolGitVisual),
            Self::ChromiumBrowser => t(locale, TextKey::ToolBrowserCdp),
            Self::RestClient => t(locale, TextKey::ToolRestClient),
            Self::DatabaseClient => t(locale, TextKey::ToolDatabase),
            Self::DockerManager => t(locale, TextKey::ToolDocker),
            Self::MobileEmulator => t(locale, TextKey::ToolMobile),
            Self::MediaPdfViewer => t(locale, TextKey::ToolMediaPdf),
        }
    }

    fn into_tab(self, workspace_id: &str) -> ToolTab {
        match self {
            Self::Chat => ToolTab::Chat {
                session_id: Uuid::new_v4(),
            },
            Self::FileManager => ToolTab::FileManager {
                current_path: ".".into(),
                view_mode: FileManagerViewMode::Columns,
                expanded_dirs: Vec::new(),
            },
            Self::Terminal => ToolTab::Terminal {
                pty_id: Uuid::new_v4(),
                title: "zsh".into(),
                cwd: None,
            },
            Self::ProcessOrchestrator => ToolTab::ProcessOrchestrator {
                workspace_id: workspace_id.to_string(),
            },
            Self::CodeEditor => ToolTab::empty_code_editor(),
            Self::MarkdownEditor => ToolTab::empty_markdown_editor(),
            Self::GitVisual => ToolTab::GitVisual {
                repository_id: "forja-ade".into(),
            },
            Self::ChromiumBrowser => ToolTab::ChromiumBrowser {
                url: "http://localhost:3000".into(),
                debug_port: 9222,
            },
            Self::RestClient => ToolTab::RestClient {
                active_collection_id: None,
            },
            Self::DatabaseClient => ToolTab::DatabaseClient {
                connection_id: "postgres-dev".into(),
            },
            Self::DockerManager => ToolTab::DockerManager,
            Self::MobileEmulator => ToolTab::MobileEmulator {
                device_id: "pixel-8".into(),
                platform: "Android".into(),
            },
            Self::MediaPdfViewer => ToolTab::MediaPdfViewer {
                path: "docs/diagram.png".into(),
            },
        }
    }
}

#[derive(Clone, Copy)]
enum ResizeAxis {
    Column { left_id: Uuid, right_id: Uuid },
    Cell { top_id: Uuid, bottom_id: Uuid },
}

#[derive(Clone, Copy)]
struct ActiveResize {
    axis: ResizeAxis,
    last_mouse_pos: Point<Pixels>,
}

/// Estado compartido entre la ventana principal y las ventanas desacopladas del workspace.
#[derive(Clone)]
pub struct SharedAppState {
    pub locale: Locale,
    pub appearance_preference: Arc<Mutex<AppearanceSettings>>,
    pub workspace_id: String,
    pub workspace_name: String,
    pub workspace_root: PathBuf,
    pub workspace_folders: Arc<Mutex<Vec<(String, PathBuf)>>>,
    pub workspace_config_path: Option<PathBuf>,
    pub db_path: PathBuf,
    pub layout: Arc<Mutex<WorkspaceLayout>>,
    pub layout_revision: Arc<AtomicU64>,
    pub storage: Storage,
    pub runtime: Arc<tokio::runtime::Runtime>,
    pub pty_manager: Arc<PtyManager>,
    pub orchestrator: Arc<ProcessOrchestrator>,
    pub app_started_docker_ids: Arc<Mutex<HashSet<String>>>,
    pub chat_hub: Arc<ChatHub>,
    pub cdp: Arc<CdpController>,
    pub mcp_addr: Option<String>,
    #[allow(dead_code)]
    pub mcp_handle: Option<Arc<forja_mcp::McpIpcHandle>>,
    pub is_quitting: Arc<AtomicBool>,
    pub is_switching_workspace: Arc<AtomicBool>,
    pub cross_window_drag_tab: Arc<Mutex<Option<(PathBuf, DraggedTab)>>>,
    pub last_active_code_editor_id: Arc<Mutex<Option<Uuid>>>,
    pub last_active_markdown_editor_id: Arc<Mutex<Option<Uuid>>>,
    pub recent_editor_files: Arc<Mutex<Vec<String>>>,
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

    let saved_bounds = state
        .layout
        .lock()
        .expect("mutex layout envenenado")
        .window_by_id(target_window_id)
        .and_then(|w| w.bounds.clone());

    let (resolved_bounds, resolved_display_id) = match saved_bounds {
        Some(saved) if saved.width >= 200.0 && saved.height >= 150.0 => {
            let matched_display_id = saved.display_uuid.as_deref().and_then(|target_uuid| {
                cx.displays()
                    .into_iter()
                    .find(|d| {
                        d.uuid()
                            .ok()
                            .map(|u| u.to_string())
                            .as_deref()
                            == Some(target_uuid)
                    })
                    .map(|d| d.id())
            });

            if saved.display_uuid.is_some() && matched_display_id.is_none() {
                (
                    WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(saved.width), px(saved.height)),
                        cx,
                    )),
                    None,
                )
            } else {
                let rect = Bounds::new(
                    point(px(saved.x), px(saved.y)),
                    size(px(saved.width), px(saved.height)),
                );
                let wb = match saved.state {
                    WindowPlacementState::Windowed => WindowBounds::Windowed(rect),
                    WindowPlacementState::Maximized => WindowBounds::Maximized(rect),
                    WindowPlacementState::Fullscreen => WindowBounds::Fullscreen(rect),
                };
                (wb, matched_display_id)
            }
        }
        _ => (
            WindowBounds::Windowed(Bounds::centered(None, win_size, cx)),
            None,
        ),
    };

    let locale = state.locale;
    gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(resolved_bounds),
            display_id: resolved_display_id,
            titlebar: Some(TitlebarOptions {
                title: Some(
                    if is_main_window {
                        "Forja ADE"
                    } else {
                        t(locale, TextKey::WindowDetachedTitle)
                    }
                    .into(),
                ),
                ..Default::default()
            }),
            ..WindowOptions::default()
        },
        cx,
        move |window, cx| {
            state.is_switching_workspace.store(false, Ordering::SeqCst);
            let initial_pref = *state
                .appearance_preference
                .lock()
                .expect("mutex appearance envenenado");
            if initial_pref.window_mode == AppearancePreference::System
                || initial_pref.editor_mode == AppearancePreference::System
                || initial_pref.markdown_mode == AppearancePreference::System
            {
                apply_appearance(initial_pref, Some(window), cx);
            }
            let appearance_pref = Arc::clone(&state.appearance_preference);
            window
                .observe_window_appearance(move |window, cx| {
                    let pref = *appearance_pref
                        .lock()
                        .expect("mutex appearance envenenado");
                    if pref.window_mode == AppearancePreference::System
                        || pref.editor_mode == AppearancePreference::System
                        || pref.markdown_mode == AppearancePreference::System
                    {
                        apply_appearance(pref, Some(window), cx);
                    }
                })
                .detach();

            let view =
                cx.new(|cx| TilingGridView::new(state.clone(), target_window_id, is_main_window, cx));
            if !is_main_window {
                let state_for_close = state.clone();
                window.on_window_should_close(cx, move |_window, _cx| {
                    if !state_for_close.is_quitting.load(Ordering::SeqCst)
                        && !state_for_close.is_switching_workspace.load(Ordering::SeqCst)
                    {
                        let snapshot_to_save = {
                            let mut guard = state_for_close
                                .layout
                                .lock()
                                .expect("mutex layout envenenado");
                            let _ = guard.close_detached_window(target_window_id);
                            guard.prune_empty_detached_windows();
                            guard.clone()
                        };
                        state_for_close
                            .layout_revision
                            .fetch_add(1, Ordering::Relaxed);
                        let storage = state_for_close.storage.clone();
                        let ws_id = state_for_close.workspace_id.clone();
                        state_for_close.runtime.spawn(async move {
                            let _ = storage.save_workspace_layout(&ws_id, &snapshot_to_save).await;
                        });
                    }
                    true
                });
            }
            view.update(cx, |_, cx| {
                cx.observe_window_bounds(window, |this, window, cx| {
                    this.record_window_bounds(window, cx);
                })
                .detach();
            });
            let focus_handle = view.read(cx).root_focus_handle.clone();
            window.focus(&focus_handle, cx);
            view
        },
    )
    .detach_and_log_err(cx);
}

#[derive(Clone)]
struct FileManagerContextMenu {
    cell_id: Uuid,
    tab_index: usize,
    target_dir: PathBuf,
    target_file: Option<PathBuf>,
    target_folder: Option<PathBuf>,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct FileManagerOptionsMenu {
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RestAddMenu {
    cell_id: Uuid,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RestMethodMenu {
    cell_id: Uuid,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RestHeaderPresetMenu {
    cell_id: Uuid,
    row_id: String,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RestDeleteConfirm {
    cell_id: Uuid,
    target: RestEditTarget,
    name: String,
}

#[derive(Clone)]
struct RestBodyKindMenu {
    cell_id: Uuid,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RestImportMenu {
    cell_id: Uuid,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RestOpenApiImportModal {
    cell_id: Uuid,
    url_input: Entity<InputState>,
    sync: bool,
    loading: bool,
    error: Option<String>,
}

#[derive(Clone)]
struct RestSidebarModeMenu {
    cell_id: Uuid,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct TerminalOptionsMenu {
    pty_id: Uuid,
    position: Point<Pixels>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeEditorMenuSection {
    File,
    Edit,
    Find,
    Goto,
}

#[derive(Clone)]
struct CodeEditorOptionsMenu {
    editor_id: Uuid,
    active_path: Option<String>,
    position: Point<Pixels>,
    open_section: Option<CodeEditorMenuSection>,
    recent_submenu_open: bool,
}

struct CodeEditorSaveConfirm {
    editor_id: Uuid,
    file_index: usize,
    path: String,
    error: Option<String>,
}

#[derive(Clone)]
struct MarkdownEditorOptionsMenu {
    editor_id: Uuid,
    active_path: Option<String>,
    position: Point<Pixels>,
}

struct MarkdownEditorSaveConfirm {
    editor_id: Uuid,
    file_index: usize,
    path: String,
    close_tool_tab: Option<(Uuid, usize)>,
    error: Option<String>,
}

struct FileManagerCreatePrompt {
    cell_id: Uuid,
    target_dir: PathBuf,
    is_dir: bool,
    input: Entity<InputState>,
    error: Option<String>,
}

struct FileManagerDeleteConfirm {
    cell_id: Uuid,
    tab_index: usize,
    file_path: PathBuf,
    parent_dir: PathBuf,
    error: Option<String>,
}

struct ProcessCreateModal {
    name_input: Entity<InputState>,
    command_input: Entity<InputState>,
    directories: Vec<(String, PathBuf)>,
    selected_dir_index: usize,
    dir_dropdown_open: bool,
    auto_start: bool,
    error: Option<String>,
}

struct DockerEnvRow {
    key_input: Entity<InputState>,
    value_input: Entity<InputState>,
}

struct DockerVolumeRow {
    source_input: Entity<InputState>,
    target_input: Entity<InputState>,
    dropdown_open: bool,
}

struct DockerCreateModal {
    cell_id: Uuid,
    editing_service_id: Option<String>,
    was_running: bool,
    existing_container_id: Option<String>,
    name_input: Entity<InputState>,
    image_input: Entity<InputState>,
    auto_start: bool,
    show_advanced: bool,
    env_rows: Vec<DockerEnvRow>,
    volume_rows: Vec<DockerVolumeRow>,
    available_volumes: Vec<String>,
    network_options: Vec<String>,
    selected_network_index: usize,
    network_dropdown_open: bool,
    host_port_input: Entity<InputState>,
    container_port_input: Entity<InputState>,
    restart_options: Vec<&'static str>,
    selected_restart_index: usize,
    restart_dropdown_open: bool,
    extra_args_input: Entity<InputState>,
    error: Option<String>,
}

#[derive(Clone)]
struct DockerContextMenu {
    cell_id: Uuid,
    service_id: String,
    container_id: Option<String>,
    is_running: bool,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct DockerDeleteConfirmModal {
    cell_id: Uuid,
    service_id: String,
    container_id: Option<String>,
    is_running: bool,
}

#[derive(Clone)]
struct GitRepoMenu {
    cell_id: Uuid,
    position: Point<Pixels>,
}

struct GitCloneRepoModal {
    cell_id: Uuid,
    source_url_input: Entity<InputState>,
    repo_name_input: Entity<InputState>,
    dest_path_input: Entity<InputState>,
    cloning: bool,
    error: Option<String>,
}

struct ProcessLogSelection {
    process_id: String,
    anchor: usize,
    head: usize,
    dragging: bool,
}

/// Vista del sistema *Tiling Grid* para una ventana específica (principal o desacoplada).
pub struct TilingGridView {
    state: SharedAppState,
    target_window_id: Uuid,
    is_main_window: bool,
    root_focus_handle: FocusHandle,
    active_cell_id: Option<Uuid>,
    persisted_active_cell_id: Option<Uuid>,
    terminal_focus_handles: HashMap<Uuid, FocusHandle>,
    terminal_scroll_handles: HashMap<Uuid, ScrollHandle>,
    terminal_last_revisions: HashMap<Uuid, u64>,
    terminal_options_menu: Option<TerminalOptionsMenu>,
    code_editor_options_menu: Option<CodeEditorOptionsMenu>,
    code_editor_save_confirm: Option<CodeEditorSaveConfirm>,
    markdown_editor_options_menu: Option<MarkdownEditorOptionsMenu>,
    markdown_editor_save_confirm: Option<MarkdownEditorSaveConfirm>,
    next_untitled_counter: usize,
    file_manager_scroll_handles: HashMap<Uuid, ScrollHandle>,
    file_manager_col_scroll_handles: HashMap<(Uuid, usize), ScrollHandle>,
    file_manager_tree_scroll_handles: HashMap<Uuid, ScrollHandle>,
    pending_scroll_to_right: HashSet<Uuid>,
    file_manager_show_hidden: bool,
    file_manager_context_menu: Option<FileManagerContextMenu>,
    file_manager_options_menu: Option<FileManagerOptionsMenu>,
    file_manager_create_prompt: Option<FileManagerCreatePrompt>,
    file_manager_delete_confirm: Option<FileManagerDeleteConfirm>,
    chat_inputs: HashMap<Uuid, Entity<InputState>>,
    code_editors: HashMap<(Uuid, String), CodeEditorBuffer>,
    markdown_editors: HashMap<(Uuid, String), MarkdownBuffer>,
    diff_modes: HashMap<(Uuid, String), DiffViewMode>,
    rest_clients: HashMap<Uuid, RestClientState>,
    rest_add_menu: Option<RestAddMenu>,
    rest_method_menu: Option<RestMethodMenu>,
    rest_header_preset_menu: Option<RestHeaderPresetMenu>,
    rest_delete_confirm: Option<RestDeleteConfirm>,
    rest_body_kind_menu: Option<RestBodyKindMenu>,
    rest_import_menu: Option<RestImportMenu>,
    rest_openapi_import_modal: Option<RestOpenApiImportModal>,
    rest_sidebar_mode_menu: Option<RestSidebarModeMenu>,
    cdp_panels: HashMap<Uuid, CdpPanelState>,
    git_panels: HashMap<Uuid, GitPanelState>,
    docker_panels: HashMap<Uuid, DockerPanelState>,
    database_panels: HashMap<Uuid, DatabasePanelState>,
    mobile_panels: HashMap<Uuid, MobilePanelState>,
    media_viewers: HashMap<Uuid, MediaViewerState>,
    palette: Option<PaletteOverlayState>,
    selected_process_id: Option<String>,
    process_list_scroll_handle: ScrollHandle,
    process_log_scroll_handles: HashMap<String, ScrollHandle>,
    process_log_last_revisions: HashMap<String, u64>,
    process_log_focus_handles: HashMap<String, FocusHandle>,
    process_log_selection: Option<ProcessLogSelection>,
    process_create_modal: Option<ProcessCreateModal>,
    docker_create_modal: Option<DockerCreateModal>,
    docker_context_menu: Option<DockerContextMenu>,
    docker_delete_confirm: Option<DockerDeleteConfirmModal>,
    git_repo_menu: Option<GitRepoMenu>,
    git_clone_modal: Option<GitCloneRepoModal>,
    active_resize: Option<ActiveResize>,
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
        let first_cell = state
            .layout
            .lock()
            .expect("mutex layout envenenado")
            .window_by_id(target_window_id)
            .and_then(|w| w.columns.first())
            .and_then(|c| c.cells.first())
            .map(|cell| cell.id);

        // Restaura el grid activo guardado si todavía existe en esta ventana.
        let saved_active_cell: Option<Uuid> = {
            let storage = state.storage.clone();
            let key = format!("active_cell:{target_window_id}");
            state
                .runtime
                .block_on(async move { storage.get_setting(&key).await })
                .ok()
                .flatten()
                .and_then(|raw| Uuid::parse_str(raw.trim()).ok())
        };
        let initial_active_cell = saved_active_cell
            .filter(|saved_id| {
                state
                    .layout
                    .lock()
                    .expect("mutex layout envenenado")
                    .window_by_id(target_window_id)
                    .is_some_and(|w| {
                        w.columns
                            .iter()
                            .flat_map(|c| &c.cells)
                            .any(|cell| cell.id == *saved_id)
                    })
            })
            .or(first_cell);

        let pty_bg = Arc::clone(&state.pty_manager);
        let orch_bg = Arc::clone(&state.orchestrator);
        let chat_bg = Arc::clone(&state.chat_hub);
        let cdp_bg = Arc::clone(&state.cdp);
        let layout_rev_bg = Arc::clone(&state.layout_revision);
        cx.spawn(async move |this, cx| {
            let mut last_rev = pty_bg.total_revision()
                + orch_bg.revision()
                + chat_bg.revision()
                + cdp_bg.revision()
                + layout_rev_bg.load(Ordering::Relaxed);
            loop {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let current_rev = pty_bg.total_revision()
                    + orch_bg.revision()
                    + chat_bg.revision()
                    + cdp_bg.revision()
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

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let mut visible_panels: Vec<(Uuid, Option<String>, bool, String, HashSet<String>)> =
                    Vec::new();
                let alive = this
                    .update(cx, |view, _| {
                        if view.docker_panels.is_empty() {
                            return;
                        }
                        let visible_docker_cells: HashSet<Uuid> = {
                            let guard = view.state.layout.lock().expect("mutex layout envenenado");
                            guard
                                .window_by_id(view.target_window_id)
                                .map(|win| {
                                    win.columns
                                        .iter()
                                        .flat_map(|col| col.cells.iter())
                                        .filter(|c| {
                                            let idx = c
                                                .active_tab_index
                                                .min(c.tabs.len().saturating_sub(1));
                                            matches!(c.tabs.get(idx), Some(ToolTab::DockerManager))
                                        })
                                        .map(|c| c.id)
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        for (cell_id, panel) in &view.docker_panels {
                            if visible_docker_cells.contains(cell_id) {
                                let started_ids = panel
                                    .app_started_ids
                                    .lock()
                                    .expect("mutex app_started_docker_ids envenenado")
                                    .clone();
                                visible_panels.push((
                                    *cell_id,
                                    panel.selected_container_id.clone(),
                                    panel.auto_refresh_logs,
                                    panel.workspace_id.clone(),
                                    started_ids,
                                ));
                            }
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                if visible_panels.is_empty() {
                    continue;
                }
                let (new_snapshot, updates) = cx
                    .background_executor()
                    .spawn(async move {
                        let snap = inspect_docker();
                        let panel_updates: Vec<(
                            Uuid,
                            bool,
                            Option<String>,
                            Option<Result<String, String>>,
                        )> = visible_panels
                            .into_iter()
                            .map(|(cell_id, sel_cid, auto_logs, ws_id, started_ids)| {
                                let was_none = sel_cid.is_none();
                                let effective_cid = sel_cid.or_else(|| {
                                    snap.containers
                                        .iter()
                                        .find(|c| {
                                            let is_ours = started_ids.iter().any(|id| {
                                                !id.is_empty()
                                                    && (c.id == *id
                                                        || c.id.starts_with(id)
                                                        || id.starts_with(&c.id))
                                            }) || (c.managed_by_app
                                                && c.workspace_id
                                                    .as_deref()
                                                    .is_none_or(|w| w == ws_id));
                                            is_ours && c.state.eq_ignore_ascii_case("running")
                                        })
                                        .map(|c| c.id.clone())
                                });
                                let log_res = if (auto_logs || was_none)
                                    && let Some(cid) = effective_cid.as_deref()
                                {
                                    Some(container_logs(cid, 120).map_err(|e| e.to_string()))
                                } else {
                                    None
                                };
                                (cell_id, was_none, effective_cid, log_res)
                            })
                            .collect();
                        (snap, panel_updates)
                    })
                    .await;
                let alive = this
                    .update(cx, |view, cx| {
                        let mut changed = false;
                        for (cell_id, was_none, effective_cid, log_res) in updates {
                            let Some(panel) = view.docker_panels.get_mut(&cell_id) else {
                                continue;
                            };
                            if panel.snapshot != new_snapshot {
                                panel.snapshot = new_snapshot.clone();
                                changed = true;
                            }
                            if was_none
                                && panel.selected_container_id.is_none()
                                && let Some(cid) = effective_cid.as_ref()
                            {
                                panel.selected_container_id = Some(cid.clone());
                                panel.pending_scroll_to_bottom = true;
                                changed = true;
                            }
                            if let (Some(cid), Some(res)) = (effective_cid, log_res)
                                && panel.selected_container_id.as_deref() == Some(cid.as_str())
                            {
                                match res {
                                    Ok(logs) => {
                                        if panel.selected_logs != logs {
                                            let should_follow = panel.pending_scroll_to_bottom
                                                || panel.is_logs_at_bottom();
                                            panel.selected_logs = logs;
                                            if should_follow {
                                                panel.pending_scroll_to_bottom = true;
                                            }
                                            changed = true;
                                        }
                                        if panel.last_error.is_some() {
                                            panel.last_error = None;
                                            changed = true;
                                        }
                                    }
                                    Err(err) => {
                                        if panel.last_error.as_deref() != Some(err.as_str()) {
                                            panel.last_error = Some(err);
                                            changed = true;
                                        }
                                    }
                                }
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        let initial_status = if is_main_window {
            t(state.locale, TextKey::StatusLayoutLoaded)
        } else {
            t(state.locale, TextKey::StatusDetachedWindow)
        };
        Self {
            state,
            target_window_id,
            is_main_window,
            root_focus_handle: cx.focus_handle(),
            active_cell_id: initial_active_cell,
            persisted_active_cell_id: initial_active_cell,
            terminal_focus_handles: HashMap::new(),
            terminal_scroll_handles: HashMap::new(),
            terminal_last_revisions: HashMap::new(),
            terminal_options_menu: None,
            code_editor_options_menu: None,
            code_editor_save_confirm: None,
            markdown_editor_options_menu: None,
            markdown_editor_save_confirm: None,
            next_untitled_counter: 1,
            file_manager_scroll_handles: HashMap::new(),
            file_manager_col_scroll_handles: HashMap::new(),
            file_manager_tree_scroll_handles: HashMap::new(),
            pending_scroll_to_right: HashSet::new(),
            file_manager_show_hidden: false,
            file_manager_context_menu: None,
            file_manager_options_menu: None,
            file_manager_create_prompt: None,
            file_manager_delete_confirm: None,
            chat_inputs: HashMap::new(),
            code_editors: HashMap::new(),
            markdown_editors: HashMap::new(),
            diff_modes: HashMap::new(),
            rest_clients: HashMap::new(),
            rest_add_menu: None,
            rest_method_menu: None,
            rest_header_preset_menu: None,
            rest_delete_confirm: None,
            rest_body_kind_menu: None,
            rest_import_menu: None,
            rest_openapi_import_modal: None,
            rest_sidebar_mode_menu: None,
            cdp_panels: HashMap::new(),
            git_panels: HashMap::new(),
            docker_panels: HashMap::new(),
            database_panels: HashMap::new(),
            mobile_panels: HashMap::new(),
            media_viewers: HashMap::new(),
            palette: None,
            selected_process_id,
            process_list_scroll_handle: ScrollHandle::new(),
            process_log_scroll_handles: HashMap::new(),
            process_log_last_revisions: HashMap::new(),
            process_log_focus_handles: HashMap::new(),
            process_log_selection: None,
            process_create_modal: None,
            docker_create_modal: None,
            docker_context_menu: None,
            docker_delete_confirm: None,
            git_repo_menu: None,
            git_clone_modal: None,
            active_resize: None,
            status_message: initial_status.into(),
        }
    }

    fn add_folder_to_workspace(&mut self, dir: PathBuf) -> PathBuf {
        let canon = std::fs::canonicalize(&dir).unwrap_or(dir);
        let mut new_entry: Option<(String, PathBuf)> = None;
        if let Ok(mut folders) = self.state.workspace_folders.lock() {
            if !folders.iter().any(|(_, p)| {
                std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == canon
            }) {
                let base_label = canon
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("repo")
                    .to_string();
                let mut label = base_label.clone();
                let mut suffix = 2usize;
                while folders.iter().any(|(l, _)| l == &label) {
                    label = format!("{base_label}-{suffix}");
                    suffix += 1;
                }
                folders.push((label.clone(), canon.clone()));
                new_entry = Some((label, canon.clone()));
            }
        }
        if let Some((id, path)) = new_entry {
            if let Some(cfg_path) = &self.state.workspace_config_path
                && let Ok(mut cfg) = WorkspaceConfig::load_from_file(cfg_path)
            {
                cfg.repositories.push(RepositoryConfig {
                    id,
                    path: path.to_string_lossy().into_owned(),
                    base_branch: "main".into(),
                    pr_target_branch: None,
                });
                let _ = cfg.save_to_file(cfg_path);
            }
            self.state.layout_revision.fetch_add(1, Ordering::Relaxed);
        }
        canon
    }

    fn open_palette(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.as_ref().is_some_and(|p| p.mode == mode) {
            self.palette = None;
            window.focus(&self.root_focus_handle, cx);
            cx.notify();
            return;
        }
        let state = PaletteOverlayState::new(
            mode,
            &self.state.workspace_root,
            self.state.locale,
            window,
            cx,
        );
        let focus_handle = state.query_input.read(cx).focus_handle(cx);
        self.palette = Some(state);
        window.focus(&focus_handle, cx);
        cx.notify();
    }

    fn execute_palette_action(
        &mut self,
        action: PaletteCommandAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette = None;
        match action {
            PaletteCommandAction::OpenTool(tool) => {
                self.open_tool_kind(tool, ToolPlacement::ActiveTab, cx);
            }
            PaletteCommandAction::SetAppearance(pref) => {
                window.dispatch_action(
                    Box::new(SetAppearanceAction {
                        target: AppearanceTarget::Window,
                        mode: Some(pref),
                        theme: None,
                    }),
                    cx,
                );
            }
            PaletteCommandAction::ResetLayout => {
                self.reset_layout(cx);
            }
            PaletteCommandAction::CloseTab => {
                self.close_active_tab_in_window(window, cx);
            }
            PaletteCommandAction::OpenFile(rel) => {
                let full_path = self.state.workspace_root.join(&rel);
                let name = full_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&rel)
                    .to_string();
                let dragged = DraggedFile {
                    path: full_path,
                    name,
                    is_dir: false,
                };
                let target_cell = self.active_cell_id.or_else(|| {
                    self.state
                        .layout
                        .lock()
                        .expect("mutex layout envenenado")
                        .window_by_id(self.target_window_id)
                        .and_then(|w| w.columns.first())
                        .and_then(|c| c.cells.first())
                        .map(|c| c.id)
                });
                if let Some(cell_id) = target_cell {
                    self.open_file_path(&dragged, cell_id, cx);
                }
            }
        }
        window.focus(&self.root_focus_handle, cx);
        cx.notify();
    }

    fn record_window_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (rect, placement_state) = match window.window_bounds() {
            WindowBounds::Windowed(r) => (r, WindowPlacementState::Windowed),
            WindowBounds::Maximized(r) => (r, WindowPlacementState::Maximized),
            WindowBounds::Fullscreen(r) => (r, WindowPlacementState::Fullscreen),
        };
        let width = f32::from(rect.size.width);
        let height = f32::from(rect.size.height);
        if width < 100.0 || height < 100.0 {
            return;
        }
        let display_uuid = window
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|u| u.to_string());
        let core_bounds = CoreWindowBounds {
            x: f32::from(rect.origin.x),
            y: f32::from(rect.origin.y),
            width,
            height,
            display_uuid,
            state: placement_state,
        };
        let snapshot_to_save = {
            let mut guard = self.state.layout.lock().expect("mutex layout envenenado");
            if guard.set_window_bounds(self.target_window_id, core_bounds) {
                Some(guard.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = snapshot_to_save {
            let storage = self.state.storage.clone();
            let ws_id = self.state.workspace_id.clone();
            self.state.runtime.spawn(async move {
                let _ = storage.save_workspace_layout(&ws_id, &snapshot).await;
            });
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
                        cwd: None,
                    },
                );
            }
        }
        layout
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

    fn set_last_active_code_editor(&self, editor_id: Uuid) {
        if let Ok(mut guard) = self.state.last_active_code_editor_id.lock() {
            *guard = Some(editor_id);
        }
    }

    fn last_active_code_editor(&self) -> Option<Uuid> {
        self.state
            .last_active_code_editor_id
            .lock()
            .ok()
            .and_then(|g| *g)
    }

    fn clear_last_active_code_editor_if(&self, editor_id: Uuid) {
        if let Ok(mut guard) = self.state.last_active_code_editor_id.lock()
            && *guard == Some(editor_id)
        {
            *guard = None;
        }
    }

    fn set_last_active_markdown_editor(&self, editor_id: Uuid) {
        if let Ok(mut guard) = self.state.last_active_markdown_editor_id.lock() {
            *guard = Some(editor_id);
        }
    }

    fn last_active_markdown_editor(&self) -> Option<Uuid> {
        self.state
            .last_active_markdown_editor_id
            .lock()
            .ok()
            .and_then(|g| *g)
    }

    fn clear_last_active_markdown_editor_if(&self, editor_id: Uuid) {
        if let Ok(mut guard) = self.state.last_active_markdown_editor_id.lock()
            && *guard == Some(editor_id)
        {
            *guard = None;
        }
    }

    fn cell_belongs_to_current_window(&self, cell_id: Uuid) -> bool {
        let guard = self.state.layout.lock().expect("mutex layout envenenado");
        guard
            .window_by_id(self.target_window_id)
            .is_some_and(|win| {
                win.columns
                    .iter()
                    .any(|col| col.cells.iter().any(|c| c.id == cell_id))
            })
    }

    fn record_recent_editor_file(&self, path: &str) {
        if is_untitled_path(path) || path.is_empty() {
            return;
        }
        let updated_json = {
            let mut guard = self
                .state
                .recent_editor_files
                .lock()
                .expect("mutex recent_editor_files envenenado");
            guard.retain(|p| p != path);
            guard.insert(0, path.to_string());
            guard.truncate(10);
            serde_json::to_string(&*guard).ok()
        };
        if let Some(json) = updated_json {
            let storage = self.state.storage.clone();
            self.state.runtime.spawn(async move {
                let _ = storage.set_setting("recent_editor_files", &json).await;
            });
        }
    }

    fn recent_editor_files(&self) -> Vec<String> {
        self.state
            .recent_editor_files
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn open_file_path(
        &mut self,
        dragged: &DraggedFile,
        fallback_cell_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        let tab = tool_tab_for_dropped_path(&self.state.workspace_root, dragged);
        if let Some((_, files, _)) = tab.code_editor_files()
            && let Some(first_file) = files.into_iter().next()
        {
            let preferred = self.last_active_code_editor();
            let opened_name = dragged.name.clone();
            let recent_path = first_file.path.clone();
            if let Some((target_cell_id, editor_id)) =
                self.mutate_layout(format!("Abierto: {opened_name}"), cx, |layout| {
                    layout.open_file_in_code_editor(
                        first_file.path,
                        first_file.cursor_line,
                        preferred,
                        fallback_cell_id,
                    )
                })
            {
                self.set_last_active_code_editor(editor_id);
                self.record_recent_editor_file(&recent_path);
                if self.cell_belongs_to_current_window(target_cell_id) {
                    self.active_cell_id = Some(target_cell_id);
                }
            }
            return;
        }

        if let Some((_, files, _, _)) = tab.markdown_editor_files()
            && let Some(first_file) = files.into_iter().next()
        {
            let preferred = self.last_active_markdown_editor();
            let opened_name = dragged.name.clone();
            if let Some((target_cell_id, editor_id)) =
                self.mutate_layout(format!("Abierto: {opened_name}"), cx, |layout| {
                    layout.open_file_in_markdown_editor(
                        first_file,
                        preferred,
                        fallback_cell_id,
                    )
                })
            {
                self.set_last_active_markdown_editor(editor_id);
                if self.cell_belongs_to_current_window(target_cell_id) {
                    self.active_cell_id = Some(target_cell_id);
                }
            }
            return;
        }

        let opened_name = dragged.name.clone();
        self.mutate_layout(format!("Abierto: {opened_name}"), cx, |layout| {
            layout.add_tab(fallback_cell_id, tab)
        });
    }

    fn open_dropped_file_in_cell(
        &mut self,
        dragged: &DraggedFile,
        target_cell_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        let tab = tool_tab_for_dropped_path(&self.state.workspace_root, dragged);
        if let Some((_, files, _)) = tab.code_editor_files()
            && let Some(first_file) = files.into_iter().next()
        {
            let active_editor_in_cell = {
                let guard = self.state.layout.lock().expect("mutex layout envenenado");
                guard.window_by_id(self.target_window_id).and_then(|win| {
                    win.columns.iter().find_map(|col| {
                        col.cells.iter().find(|c| c.id == target_cell_id).and_then(|c| {
                            let idx = c.active_tab_index.min(c.tabs.len().saturating_sub(1));
                            c.tabs.get(idx).and_then(|t| t.code_editor_id())
                        })
                    })
                })
            };

            if let Some(editor_id) = active_editor_in_cell {
                let opened_name = dragged.name.clone();
                let recent_path = first_file.path.clone();
                if self
                    .mutate_layout(format!("Abierto por Drop: {opened_name}"), cx, |layout| {
                        layout.open_file_in_specific_code_editor(
                            editor_id,
                            first_file.path,
                            first_file.cursor_line,
                        )
                    })
                    .is_some()
                {
                    self.set_last_active_code_editor(editor_id);
                    self.record_recent_editor_file(&recent_path);
                    self.active_cell_id = Some(target_cell_id);
                }
                return;
            }
            self.record_recent_editor_file(&first_file.path);
        }

        if let Some((_, files, _, _)) = tab.markdown_editor_files()
            && let Some(first_file) = files.into_iter().next()
        {
            let active_md_in_cell = {
                let guard = self.state.layout.lock().expect("mutex layout envenenado");
                guard.window_by_id(self.target_window_id).and_then(|win| {
                    win.columns.iter().find_map(|col| {
                        col.cells.iter().find(|c| c.id == target_cell_id).and_then(|c| {
                            let idx = c.active_tab_index.min(c.tabs.len().saturating_sub(1));
                            c.tabs.get(idx).and_then(|t| t.markdown_editor_id())
                        })
                    })
                })
            };

            if let Some(editor_id) = active_md_in_cell {
                let opened_name = dragged.name.clone();
                if self
                    .mutate_layout(format!("Abierto por Drop: {opened_name}"), cx, |layout| {
                        layout.open_file_in_specific_markdown_editor(editor_id, first_file)
                    })
                    .is_some()
                {
                    self.set_last_active_markdown_editor(editor_id);
                    self.active_cell_id = Some(target_cell_id);
                }
                return;
            }
        }

        let new_editor_id = tab.code_editor_id();
        let new_md_editor_id = tab.markdown_editor_id();
        let opened_name = dragged.name.clone();
        if self
            .mutate_layout(format!("Abierto por Drop: {opened_name}"), cx, |layout| {
                layout.add_tab(target_cell_id, tab)
            })
            .is_some()
        {
            if let Some(ed_id) = new_editor_id {
                self.set_last_active_code_editor(ed_id);
            }
            if let Some(md_id) = new_md_editor_id {
                self.set_last_active_markdown_editor(md_id);
            }
        }
    }

    fn open_tool_relative_to_active(
        &mut self,
        tab: ToolTab,
        placement: ToolPlacement,
        cx: &mut Context<Self>,
    ) {
        let target_window_id = self.target_window_id;
        let preferred_cell = self.active_cell_id;
        let title = tab.display_title();
        let new_editor_id = tab.code_editor_id();
        let new_md_editor_id = tab.markdown_editor_id();

        let new_active = self.mutate_layout(format!("Tool abierto: {title}"), cx, |layout| {
            if let Some((found_window_id, found_cell_id, _)) = layout.focus_existing_singleton(&tab)
            {
                return Ok((found_window_id, found_cell_id));
            }

            let win = layout
                .window_by_id(target_window_id)
                .ok_or(forja_core::ForjaError::LayoutNodeNotFound(target_window_id))?;

            let (col_id, cell_id) = preferred_cell
                .and_then(|cid| {
                    win.columns.iter().find_map(|c| {
                        c.cells
                            .iter()
                            .find(|cell| cell.id == cid)
                            .map(|cell| (c.id, cell.id))
                    })
                })
                .or_else(|| {
                    win.columns
                        .first()
                        .and_then(|c| c.cells.first().map(|cell| (c.id, cell.id)))
                })
                .ok_or(forja_core::ForjaError::LayoutNodeNotFound(target_window_id))?;

            let result_cell_id = match placement {
                ToolPlacement::ActiveTab => {
                    layout.add_tab(cell_id, tab)?;
                    cell_id
                }
                ToolPlacement::ColumnLeft => {
                    let new_col_id = layout.split_column_left(col_id, tab)?;
                    layout
                        .window_by_id(target_window_id)
                        .and_then(|w| w.columns.iter().find(|c| c.id == new_col_id))
                        .and_then(|c| c.cells.first())
                        .map(|c| c.id)
                        .unwrap_or(cell_id)
                }
                ToolPlacement::RowBelow => layout.split_cell(cell_id, tab)?,
                ToolPlacement::ColumnRight => {
                    let new_col_id = layout.split_column(col_id, tab)?;
                    layout
                        .window_by_id(target_window_id)
                        .and_then(|w| w.columns.iter().find(|c| c.id == new_col_id))
                        .and_then(|c| c.cells.first())
                        .map(|c| c.id)
                        .unwrap_or(cell_id)
                }
            };
            Ok((target_window_id, result_cell_id))
        });

        if let Some((win_id, cell_id)) = new_active {
            if win_id == target_window_id {
                self.active_cell_id = Some(cell_id);
            }
            if let Some(editor_id) = new_editor_id {
                self.set_last_active_code_editor(editor_id);
            }
            if let Some(md_id) = new_md_editor_id {
                self.set_last_active_markdown_editor(md_id);
            }
        }
        cx.notify();
    }

    fn open_tool_kind(
        &mut self,
        kind: ToolKind,
        placement: ToolPlacement,
        cx: &mut Context<Self>,
    ) {
        let tab = kind.into_tab(&self.state.workspace_id);
        self.open_tool_relative_to_active(tab, placement, cx);
    }

    fn reset_layout(&mut self, cx: &mut Context<Self>) {
        if !self.is_main_window {
            return;
        }
        let default_layout =
            Self::default_demo_layout(&self.state.workspace_id, &self.state.workspace_name);
        let new_main_id = default_layout.main_window.id;
        self.target_window_id = new_main_id;
        self.active_cell_id = default_layout
            .main_window
            .columns
            .first()
            .and_then(|c| c.cells.first())
            .map(|c| c.id);
        let reset_label = t(self.state.locale, TextKey::StatusLayoutReset);
        self.mutate_layout(reset_label, cx, |layout| {
            *layout = default_layout;
            Ok(())
        });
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

    fn cleanup_tab_state(&mut self, cell_id: Uuid, tab: &ToolTab) {
        match tab {
            ToolTab::Terminal { pty_id, .. } => {
                self.state.pty_manager.remove(*pty_id);
                self.terminal_focus_handles.remove(pty_id);
            }
            ToolTab::CodeEditor { editor_id, .. } => {
                self.code_editors.retain(|(id, _), _| id != editor_id);
                self.diff_modes.retain(|(id, _), _| id != editor_id);
                self.clear_last_active_code_editor_if(*editor_id);
                if self
                    .code_editor_options_menu
                    .as_ref()
                    .is_some_and(|m| m.editor_id == *editor_id)
                {
                    self.code_editor_options_menu = None;
                }
                if self
                    .code_editor_save_confirm
                    .as_ref()
                    .is_some_and(|c| c.editor_id == *editor_id)
                {
                    self.code_editor_save_confirm = None;
                }
            }
            ToolTab::MarkdownEditor { editor_id, .. } => {
                self.markdown_editors.retain(|(id, _), _| id != editor_id);
                self.clear_last_active_markdown_editor_if(*editor_id);
                if self
                    .markdown_editor_options_menu
                    .as_ref()
                    .is_some_and(|m| m.editor_id == *editor_id)
                {
                    self.markdown_editor_options_menu = None;
                }
                if self
                    .markdown_editor_save_confirm
                    .as_ref()
                    .is_some_and(|c| c.editor_id == *editor_id)
                {
                    self.markdown_editor_save_confirm = None;
                }
            }
            ToolTab::RestClient { .. } => {
                self.rest_clients.remove(&cell_id);
            }
            ToolTab::ChromiumBrowser { .. } => {
                self.cdp_panels.remove(&cell_id);
            }
            ToolTab::GitVisual { .. } => {
                self.git_panels.remove(&cell_id);
            }
            ToolTab::DockerManager => {
                self.docker_panels.remove(&cell_id);
            }
            ToolTab::DatabaseClient { .. } => {
                self.database_panels.remove(&cell_id);
            }
            ToolTab::MobileEmulator { .. } => {
                self.mobile_panels.remove(&cell_id);
            }
            ToolTab::MediaPdfViewer { .. } => {
                self.media_viewers.remove(&cell_id);
            }
            _ => {}
        }
    }

    fn close_tab_in_window(
        &mut self,
        cell_id: Uuid,
        tab_idx: usize,
        status_label: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tab_to_close, is_last_tab_in_window) = {
            let guard = self.state.layout.lock().expect("mutex layout envenenado");
            let Some(win) = guard.window_by_id(self.target_window_id) else {
                return;
            };
            let Some(cell) = win
                .columns
                .iter()
                .flat_map(|c| &c.cells)
                .find(|cell| cell.id == cell_id)
            else {
                return;
            };
            let tab = cell.tabs.get(tab_idx).cloned();
            let total_tabs: usize = win.columns.iter().flat_map(|c| &c.cells).map(|c| c.tabs.len()).sum();
            (tab, total_tabs <= 1)
        };

        if is_last_tab_in_window {
            if !self.is_main_window {
                let win_id = self.target_window_id;
                if self
                    .mutate_layout("Ventana desacoplada cerrada", cx, |layout| {
                        layout.close_detached_window(win_id)
                    })
                    .is_some()
                {
                    if let Some(tab) = tab_to_close {
                        self.cleanup_tab_state(cell_id, &tab);
                    }
                    window.remove_window();
                }
            } else {
                if let Some(tab) = tab_to_close {
                    self.cleanup_tab_state(cell_id, &tab);
                }
                window.remove_window();
            }
            return;
        }

        if let Some(tab) = tab_to_close {
            self.cleanup_tab_state(cell_id, &tab);
        }
        if self
            .mutate_layout(status_label, cx, |layout| {
                layout.close_tab(cell_id, tab_idx)
            })
            .is_some()
        {
            let next_active_cell = {
                let guard = self.state.layout.lock().expect("mutex layout envenenado");
                guard.window_by_id(self.target_window_id).and_then(|win| {
                    let cell_still_exists = win
                        .columns
                        .iter()
                        .flat_map(|c| &c.cells)
                        .any(|c| c.id == cell_id);
                    if cell_still_exists {
                        None
                    } else {
                        win.columns
                            .first()
                            .and_then(|c| c.cells.first())
                            .map(|c| Some(c.id))
                    }
                })
            };
            if let Some(next_id) = next_active_cell {
                self.active_cell_id = next_id;
                cx.notify();
            }
        }
    }

    fn close_code_editor_file_now(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(Some(closed_path)) =
            self.mutate_layout("Archivo cerrado", cx, |layout| {
                layout.close_code_editor_file(editor_id, file_index)
            })
        {
            self.code_editors
                .remove(&(editor_id, closed_path.clone()));
            self.diff_modes.remove(&(editor_id, closed_path.clone()));
            if self
                .code_editor_options_menu
                .as_ref()
                .is_some_and(|m| {
                    m.editor_id == editor_id && m.active_path.as_deref() == Some(closed_path.as_str())
                })
            {
                self.code_editor_options_menu = None;
            }
        }
    }

    fn new_untitled_code_editor_file(&mut self, editor_id: Uuid, cx: &mut Context<Self>) {
        let idx = self.next_untitled_counter;
        self.next_untitled_counter += 1;
        let untitled_path = format!("untitled:{idx}");
        let label = format_editor_tab_name(&untitled_path, self.state.locale);
        if self
            .mutate_layout(format!("Nuevo archivo: {label}"), cx, |layout| {
                layout.open_file_in_specific_code_editor(editor_id, untitled_path, Some(1))
            })
            .is_some()
        {
            self.set_last_active_code_editor(editor_id);
        }
    }

    fn prompt_open_file_in_editor(&mut self, editor_id: Uuid, cx: &mut Context<Self>) {
        let is_es = self.state.locale == Locale::Es;
        let prompt = if is_es {
            "Abrir archivo en el editor"
        } else {
            "Open File in Editor"
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |view, cx| {
                    let rel = path
                        .strip_prefix(&view.state.workspace_root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .into_owned();
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&rel)
                        .to_string();
                    if view
                        .mutate_layout(format!("Abierto: {name}"), cx, |layout| {
                            layout.open_file_in_specific_code_editor(
                                editor_id,
                                rel.clone(),
                                Some(1),
                            )
                        })
                        .is_some()
                    {
                        view.set_last_active_code_editor(editor_id);
                        view.record_recent_editor_file(&rel);
                    }
                });
            }
        })
        .detach();
    }

    fn prompt_save_as_code_editor_file(
        &mut self,
        editor_id: Uuid,
        old_path: String,
        cx: &mut Context<Self>,
    ) {
        let key = (editor_id, old_path.clone());
        let Some(content) = self.code_editors.get(&key).map(|b| b.current_content(cx)) else {
            return;
        };
        let default_dir = self
            .code_editors
            .get(&key)
            .and_then(|b| (!b.is_untitled).then(|| b.path.parent().map(Path::to_path_buf)).flatten())
            .unwrap_or_else(|| self.state.workspace_root.clone());
        let suggested_name = if is_untitled_path(&old_path) {
            "untitled.txt".to_string()
        } else {
            Path::new(&old_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("untitled.txt")
                .to_string()
        };

        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested_name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(chosen_path))) = rx.await {
                if let Some(parent) = chosen_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let write_res = std::fs::write(&chosen_path, &content);
                let _ = this.update(cx, |view, cx| match write_res {
                    Ok(()) => {
                        let new_rel = chosen_path
                            .strip_prefix(&view.state.workspace_root)
                            .unwrap_or(&chosen_path)
                            .to_string_lossy()
                            .into_owned();
                        if view
                            .mutate_layout(format!("Guardado como: {new_rel}"), cx, |layout| {
                                layout.rename_code_editor_file(
                                    editor_id,
                                    &old_path,
                                    new_rel.clone(),
                                )
                            })
                            .is_some()
                        {
                            view.code_editors.remove(&(editor_id, old_path.clone()));
                            view.diff_modes.remove(&(editor_id, old_path));
                            view.record_recent_editor_file(&new_rel);
                            view.status_message = format!("Guardado: {new_rel}");
                            cx.notify();
                        }
                    }
                    Err(err) => {
                        view.status_message = format!("Error al guardar: {err}");
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn save_code_editor_file(&mut self, editor_id: Uuid, path: String, cx: &mut Context<Self>) {
        let is_untitled = is_untitled_path(&path)
            || self
                .code_editors
                .get(&(editor_id, path.clone()))
                .is_some_and(|b| b.is_untitled);
        if is_untitled {
            self.prompt_save_as_code_editor_file(editor_id, path, cx);
            return;
        }
        if let Some(buf) = self.code_editors.get_mut(&(editor_id, path)) {
            match buf.save(cx) {
                Ok(()) => {
                    self.status_message = format!("Guardado: {}", buf.display_path);
                }
                Err(err) => {
                    self.status_message = format!("Error al guardar: {err}");
                }
            }
            cx.notify();
        }
    }

    fn dispatch_editor_action<A: gpui_kit::Action>(
        &mut self,
        editor_id: Uuid,
        path: &str,
        action: A,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(buf) = self.code_editors.get(&(editor_id, path.to_string())) {
            let fh = buf.editor_state.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            window.dispatch_action(Box::new(action), cx);
        }
    }

    fn request_close_code_editor_file(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
        cx: &mut Context<Self>,
    ) {
        let file_path = {
            let guard = self.state.layout.lock().expect("mutex layout envenenado");
            std::iter::once(&guard.main_window)
                .chain(guard.detached_windows.iter())
                .flat_map(|w| &w.columns)
                .flat_map(|c| &c.cells)
                .flat_map(|cell| &cell.tabs)
                .find_map(|tab| {
                    tab.code_editor_files()
                        .filter(|(id, _, _)| *id == editor_id)
                        .and_then(|(_, files, _)| files.get(file_index).map(|f| f.path.clone()))
                })
        };

        let Some(path) = file_path else {
            return;
        };

        let is_dirty = self
            .code_editors
            .get(&(editor_id, path.clone()))
            .is_some_and(|buf| buf.is_dirty(cx));

        if is_dirty {
            self.code_editor_save_confirm = Some(CodeEditorSaveConfirm {
                editor_id,
                file_index,
                path,
                error: None,
            });
            cx.notify();
        } else {
            self.close_code_editor_file_now(editor_id, file_index, cx);
        }
    }

    fn close_active_tab_in_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = {
            let guard = self.state.layout.lock().expect("mutex layout envenenado");
            let Some(win) = guard.window_by_id(self.target_window_id) else {
                return;
            };
            let cell = self
                .active_cell_id
                .and_then(|cid| {
                    win.columns
                        .iter()
                        .flat_map(|c| &c.cells)
                        .find(|cell| cell.id == cid)
                })
                .or_else(|| win.columns.first().and_then(|c| c.cells.first()));
            cell.map(|cell| {
                let idx = cell
                    .active_tab_index
                    .min(cell.tabs.len().saturating_sub(1));
                (cell.id, idx, cell.tabs.get(idx).cloned())
            })
        };
        let Some((target_cell, active_idx, active_tab)) = target else {
            return;
        };
        if let Some(ref tab @ ToolTab::CodeEditor { .. }) = active_tab
            && let Some((editor_id, open_files, active_file_index)) = tab.code_editor_files()
            && !open_files.is_empty()
        {
            self.request_close_code_editor_file(editor_id, active_file_index, cx);
            return;
        }
        if let Some(ref tab @ ToolTab::MarkdownEditor { .. }) = active_tab
            && let Some((editor_id, open_files, active_file_index, _)) = tab.markdown_editor_files()
            && !open_files.is_empty()
        {
            let close_tool_tab = (open_files.len() == 1).then_some((target_cell, active_idx));
            self.request_close_markdown_editor_file(
                editor_id,
                active_file_index,
                close_tool_tab,
                window,
                cx,
            );
            return;
        }
        if let Some(ToolTab::RestClient { .. }) = active_tab
            && let Some(active_req_id) = self
                .rest_clients
                .get(&target_cell)
                .and_then(|st| st.active_tab_id.clone())
        {
            let synced = self
                .rest_clients
                .get_mut(&target_cell)
                .is_some_and(|st| st.close_tab(&active_req_id, cx));
            if synced {
                self.persist_rest_state_to_workspace_config(target_cell);
            }
            self.persist_rest_open_tabs(target_cell);
            cx.notify();
            return;
        }
        let close_label = t(self.state.locale, TextKey::StatusTabClosedShortcut);
        self.close_tab_in_window(target_cell, active_idx, close_label, window, cx);
    }

    fn close_markdown_editor_file_now(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(Some(closed_path)) =
            self.mutate_layout("Archivo Markdown cerrado", cx, |layout| {
                layout.close_markdown_editor_file(editor_id, file_index)
            })
        {
            self.markdown_editors
                .remove(&(editor_id, closed_path.clone()));
            if self
                .markdown_editor_options_menu
                .as_ref()
                .is_some_and(|m| {
                    m.editor_id == editor_id
                        && m.active_path.as_deref() == Some(closed_path.as_str())
                })
            {
                self.markdown_editor_options_menu = None;
            }
        }
    }

    fn request_close_markdown_editor_file(
        &mut self,
        editor_id: Uuid,
        file_index: usize,
        close_tool_tab: Option<(Uuid, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file_path = {
            let guard = self.state.layout.lock().expect("mutex layout envenenado");
            std::iter::once(&guard.main_window)
                .chain(guard.detached_windows.iter())
                .flat_map(|w| &w.columns)
                .flat_map(|c| &c.cells)
                .flat_map(|cell| &cell.tabs)
                .find_map(|tab| {
                    tab.markdown_editor_files()
                        .filter(|(id, _, _, _)| *id == editor_id)
                        .and_then(|(_, files, _, _)| files.get(file_index).cloned())
                })
        };

        let Some(path) = file_path else {
            return;
        };

        let is_dirty = self
            .markdown_editors
            .get(&(editor_id, path.clone()))
            .is_some_and(|buf| buf.is_dirty(cx));

        if is_dirty {
            self.markdown_editor_save_confirm = Some(MarkdownEditorSaveConfirm {
                editor_id,
                file_index,
                path,
                close_tool_tab,
                error: None,
            });
            cx.notify();
        } else {
            self.close_markdown_editor_file_now(editor_id, file_index, cx);
            if let Some((cell_id, tab_idx)) = close_tool_tab {
                let close_label = t(self.state.locale, TextKey::StatusTabClosedShortcut);
                self.close_tab_in_window(cell_id, tab_idx, close_label, window, cx);
            }
        }
    }

    fn new_untitled_markdown_file(&mut self, editor_id: Uuid, cx: &mut Context<Self>) {
        let idx = self.next_untitled_counter;
        self.next_untitled_counter += 1;
        let untitled_path = format!("untitled:{idx}");
        let label = format_editor_tab_name(&untitled_path, self.state.locale);
        if self
            .mutate_layout(format!("Nuevo Markdown: {label}"), cx, |layout| {
                layout.open_file_in_specific_markdown_editor(editor_id, untitled_path)
            })
            .is_some()
        {
            self.set_last_active_markdown_editor(editor_id);
        }
    }

    fn prompt_open_file_in_markdown_editor(&mut self, editor_id: Uuid, cx: &mut Context<Self>) {
        let is_es = self.state.locale == Locale::Es;
        let prompt = if is_es {
            "Abrir archivo Markdown"
        } else {
            "Open Markdown File"
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |view, cx| {
                    let rel = path
                        .strip_prefix(&view.state.workspace_root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .into_owned();
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&rel)
                        .to_string();
                    if view
                        .mutate_layout(format!("Abierto: {name}"), cx, |layout| {
                            layout.open_file_in_specific_markdown_editor(editor_id, rel)
                        })
                        .is_some()
                    {
                        view.set_last_active_markdown_editor(editor_id);
                    }
                });
            }
        })
        .detach();
    }

    fn prompt_save_as_markdown_editor_file(
        &mut self,
        editor_id: Uuid,
        old_path: String,
        cx: &mut Context<Self>,
    ) {
        let key = (editor_id, old_path.clone());
        let Some(content) = self.markdown_editors.get(&key).map(|b| b.current_content(cx)) else {
            return;
        };
        let default_dir = self
            .markdown_editors
            .get(&key)
            .and_then(|b| (!b.is_untitled).then(|| b.path.parent().map(Path::to_path_buf)).flatten())
            .unwrap_or_else(|| self.state.workspace_root.clone());
        let suggested_name = if is_untitled_path(&old_path) {
            "untitled.md".to_string()
        } else {
            Path::new(&old_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("untitled.md")
                .to_string()
        };

        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested_name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(chosen_path))) = rx.await {
                if let Some(parent) = chosen_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let write_res = std::fs::write(&chosen_path, &content);
                let _ = this.update(cx, |view, cx| match write_res {
                    Ok(()) => {
                        let new_rel = chosen_path
                            .strip_prefix(&view.state.workspace_root)
                            .unwrap_or(&chosen_path)
                            .to_string_lossy()
                            .into_owned();
                        if view
                            .mutate_layout(format!("Guardado como: {new_rel}"), cx, |layout| {
                                layout.rename_markdown_editor_file(
                                    editor_id,
                                    &old_path,
                                    new_rel.clone(),
                                )
                            })
                            .is_some()
                        {
                            view.markdown_editors.remove(&(editor_id, old_path));
                            view.status_message = format!("Guardado: {new_rel}");
                            cx.notify();
                        }
                    }
                    Err(err) => {
                        view.status_message = format!("Error al guardar: {err}");
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn save_markdown_editor_file(&mut self, editor_id: Uuid, path: String, cx: &mut Context<Self>) {
        let is_untitled = is_untitled_path(&path)
            || self
                .markdown_editors
                .get(&(editor_id, path.clone()))
                .is_some_and(|b| b.is_untitled);
        if is_untitled {
            self.prompt_save_as_markdown_editor_file(editor_id, path, cx);
            return;
        }
        if let Some(buf) = self.markdown_editors.get_mut(&(editor_id, path)) {
            match buf.save(cx) {
                Ok(()) => {
                    self.status_message = format!("Guardado: {}", buf.display_path);
                }
                Err(err) => {
                    self.status_message = format!("Error al guardar: {err}");
                }
            }
            cx.notify();
        }
    }

    fn dispatch_markdown_editor_action<A: gpui_kit::Action>(
        &mut self,
        editor_id: Uuid,
        path: &str,
        action: A,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(buf) = self.markdown_editors.get(&(editor_id, path.to_string())) {
            let fh = buf.editor_state.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            window.dispatch_action(Box::new(action), cx);
        }
    }

    fn migrate_tab_state(&mut self, from_cell_id: Uuid, to_cell_id: Uuid, tab: &ToolTab) {
        if from_cell_id == to_cell_id {
            return;
        }
        match tab {
            ToolTab::CodeEditor { .. } | ToolTab::MarkdownEditor { .. } => {}
            _ => {}
        }
    }

    fn handle_tab_drop(&mut self, dragged: &DraggedTab, target_cell_id: Uuid, cx: &mut Context<Self>) {
        if dragged.source_cell_id == target_cell_id {
            let tab_index = dragged.tab_index;
            let title = dragged.title.clone();
            self.active_cell_id = Some(target_cell_id);
            self.mutate_layout(format!("Pestaña reordenada: {title}"), cx, |layout| {
                layout.reorder_tab(target_cell_id, tab_index, usize::MAX)
            });
            return;
        }
        let source_cell_id = dragged.source_cell_id;
        let tab_index = dragged.tab_index;
        let title = dragged.title.clone();
        let tab = dragged.tab.clone();
        if self
            .mutate_layout(format!("Pestaña movida: {title}"), cx, |layout| {
                layout.move_tab(source_cell_id, tab_index, target_cell_id)
            })
            .is_some()
        {
            self.migrate_tab_state(source_cell_id, target_cell_id, &tab);
        }
    }

    fn handle_tab_reorder_drop(
        &mut self,
        dragged: &DraggedTab,
        target_cell_id: Uuid,
        target_index: usize,
        cx: &mut Context<Self>,
    ) {
        if dragged.source_cell_id == target_cell_id {
            if dragged.tab_index == target_index {
                return;
            }
            let tab_index = dragged.tab_index;
            let title = dragged.title.clone();
            self.active_cell_id = Some(target_cell_id);
            self.mutate_layout(format!("Pestaña reordenada: {title}"), cx, |layout| {
                layout.reorder_tab(target_cell_id, tab_index, target_index)
            });
        } else {
            self.handle_tab_drop(dragged, target_cell_id, cx);
        }
    }

    fn handle_tab_edge_drop(
        &mut self,
        dragged: &DraggedTab,
        edge: ColumnInsertEdge,
        cx: &mut Context<Self>,
    ) {
        let source_cell_id = dragged.source_cell_id;
        let tab_index = dragged.tab_index;
        let title = dragged.title.clone();
        let tab = dragged.tab.clone();
        let target_window_id = self.target_window_id;
        let side_label = match edge {
            ColumnInsertEdge::Left => "izquierda",
            ColumnInsertEdge::Right => "derecha",
        };
        if let Some(Some(new_cell_id)) = self.mutate_layout(
            format!("Nueva columna a la {side_label}: {title}"),
            cx,
            |layout| layout.move_tab_to_new_column(source_cell_id, tab_index, target_window_id, edge),
        ) {
            self.migrate_tab_state(source_cell_id, new_cell_id, &tab);
        }
    }

    fn handle_external_edge_drop(
        &mut self,
        external: &ExternalPaths,
        edge: ColumnInsertEdge,
        cx: &mut Context<Self>,
    ) {
        if let Some(dragged_tab) =
            consume_cross_window_tab(external, &self.state.cross_window_drag_tab)
        {
            self.handle_tab_edge_drop(&dragged_tab, edge, cx);
        }
    }

    fn handle_tab_split_below_drop(
        &mut self,
        dragged: &DraggedTab,
        target_cell_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        let source_cell_id = dragged.source_cell_id;
        let tab_index = dragged.tab_index;
        let title = dragged.title.clone();
        let tab = dragged.tab.clone();
        if let Some(Some(new_cell_id)) = self.mutate_layout(
            format!("Celda dividida abajo: {title}"),
            cx,
            |layout| layout.move_tab_to_split_cell_below(source_cell_id, tab_index, target_cell_id),
        ) {
            self.migrate_tab_state(source_cell_id, new_cell_id, &tab);
        }
    }

    fn handle_external_split_below_drop(
        &mut self,
        external: &ExternalPaths,
        target_cell_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        if let Some(dragged_tab) =
            consume_cross_window_tab(external, &self.state.cross_window_drag_tab)
        {
            self.handle_tab_split_below_drop(&dragged_tab, target_cell_id, cx);
        }
    }

    fn handle_external_drop(
        &mut self,
        external: &ExternalPaths,
        target_cell_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        if let Some(dragged_tab) =
            consume_cross_window_tab(external, &self.state.cross_window_drag_tab)
        {
            self.handle_tab_drop(&dragged_tab, target_cell_id, cx);
            return;
        }

        for path in external.paths() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("archivo")
                .to_string();
            let dragged = DraggedFile {
                path: path.clone(),
                name,
                is_dir: path.is_dir(),
            };
            self.open_dropped_file_in_cell(&dragged, target_cell_id, cx);
        }
    }

    fn render_file_manager_body(
        &mut self,
        cell_id: Uuid,
        tab_index: usize,
        current_path: String,
        view_mode: FileManagerViewMode,
        expanded_dirs: Vec<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let workspace_folders = self
            .state
            .workspace_folders
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let active_current_path = current_path.clone();
        let active_path = PathBuf::from(&current_path);

        let hover_btn_color = theme.primary;
        let hover_btn_bg = theme.background;
        let root_group: SharedString = format!("fm-root-btn-{cell_id}").into();
        let view_mode_group: SharedString = format!("fm-view-mode-btn-{cell_id}").into();
        let dots_group: SharedString = format!("fm-dots-btn-{cell_id}").into();
        let view_mode_icon = if view_mode == FileManagerViewMode::Columns {
            ICON_FILE_TREE
        } else {
            ICON_VIEW_COLUMN_OUTLINE
        };

        let header = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_1()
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
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        svg()
                            .path(ICON_FOLDER_OUTLINE)
                            .size(px(14.0))
                            .flex_shrink_0()
                            .text_color(theme.muted_foreground),
                    )
                    .child(div().truncate().child(current_path)),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id(ElementId::Name(root_group.clone()))
                            .group(root_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_btn_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| match view_mode {
                                FileManagerViewMode::Columns => {
                                    this.mutate_layout("Directorio raíz", cx, |layout| {
                                        layout.set_file_manager_path(cell_id, tab_index, ".".into())
                                    });
                                }
                                FileManagerViewMode::Tree => {
                                    this.mutate_layout("Carpetas contraídas", cx, |layout| {
                                        layout.collapse_all_file_manager_dirs(cell_id, tab_index)?;
                                        layout.set_file_manager_path(cell_id, tab_index, ".".into())
                                    });
                                }
                            }))
                            .child(
                                svg()
                                    .path(ICON_FOLDER_HOME_OUTLINE)
                                    .size(px(15.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(root_group, move |s| {
                                        s.text_color(hover_btn_color)
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(view_mode_group.clone()))
                            .group(view_mode_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_btn_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mutate_layout("Modo de vista actualizado", cx, |layout| {
                                    layout
                                        .toggle_file_manager_view_mode(cell_id, tab_index)
                                        .map(|_| ())
                                });
                            }))
                            .child(
                                svg()
                                    .path(view_mode_icon)
                                    .size(px(15.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(view_mode_group, move |s| {
                                        s.text_color(hover_btn_color)
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(dots_group.clone()))
                            .group(dots_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_btn_bg))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.file_manager_context_menu = None;
                                    this.file_manager_options_menu =
                                        Some(FileManagerOptionsMenu {
                                            position: event.position,
                                        });
                                    cx.notify();
                                }),
                            )
                            .child(
                                svg()
                                    .path(ICON_DOTS_VERTICAL)
                                    .size(px(15.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(dots_group, move |s| {
                                        s.text_color(hover_btn_color)
                                    }),
                            ),
                    ),
            );

        let create_prompt_row: Option<AnyElement> = self
            .file_manager_create_prompt
            .as_ref()
            .filter(|p| p.cell_id == cell_id)
            .map(|prompt| {
                let prompt_icon = if prompt.is_dir {
                    ICON_FOLDER_PLUS_OUTLINE
                } else {
                    ICON_FILE_PLUS_OUTLINE
                };
                let target_dir_label = prompt
                    .target_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(".")
                    .to_string();
                let input_entity = prompt.input.clone();
                let err_msg = prompt.error.clone();
                let hover_ok_bg = theme.background;
                div()
                    .v_flex()
                    .gap_1()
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
                                svg()
                                    .path(prompt_icon)
                                    .size(px(14.0))
                                    .flex_shrink_0()
                                    .text_color(theme.primary),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{target_dir_label}/")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&input_entity)),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(format!("fm-create-ok-{cell_id}").into()))
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.primary)
                                    .hover(move |s| s.bg(hover_ok_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let Some(p) = this.file_manager_create_prompt.as_mut() else {
                                            return;
                                        };
                                        let name = p.input.read(cx).value().to_string();
                                        let res = if p.is_dir {
                                            create_directory_in(&p.target_dir, &name)
                                        } else {
                                            create_file_in(&p.target_dir, &name)
                                        };
                                        match res {
                                            Ok(created_path) => {
                                                let created_name = created_path
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("")
                                                    .to_string();
                                                let is_dir = p.is_dir;
                                                p.input.update(cx, |st, cx| {
                                                    st.set_value("", window, cx);
                                                });
                                                this.file_manager_create_prompt = None;
                                                this.status_message = if is_dir {
                                                    format!("Carpeta creada: {created_name}")
                                                } else {
                                                    format!("Archivo creado: {created_name}")
                                                };
                                            }
                                            Err(err) => {
                                                p.error = Some(err.to_string());
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child("✓"),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(
                                        format!("fm-create-cancel-{cell_id}").into(),
                                    ))
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .hover(move |s| s.bg(hover_ok_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.file_manager_create_prompt = None;
                                        cx.notify();
                                    }))
                                    .child("×"),
                            ),
                    )
                    .when_some(err_msg, |el, err| {
                        el.child(div().text_xs().text_color(theme.danger).child(err))
                    })
                    .into_any_element()
            });

        let body_element: AnyElement = match view_mode {
            FileManagerViewMode::Columns => {
                let columns = build_multi_root_miller_columns_with_options(
                    &workspace_folders,
                    &active_path,
                    self.file_manager_show_hidden,
                );
                let scroll_handle = self
                    .file_manager_scroll_handles
                    .entry(cell_id)
                    .or_insert_with(ScrollHandle::new)
                    .clone();
                if self.pending_scroll_to_right.remove(&cell_id) && !columns.is_empty() {
                    scroll_handle.scroll_to_item(columns.len() - 1);
                }

                let mut col_elements: Vec<AnyElement> = Vec::with_capacity(columns.len());
                for (col_idx, col) in columns.iter().enumerate() {
            let mut rows: Vec<AnyElement> = Vec::with_capacity(col.entries.len());
            for (entry_idx, entry) in col.entries.iter().enumerate() {
                let is_selected = col.selected_path.as_ref() == Some(&entry.path);
                let rel_path = to_virtual_miller_path(&workspace_folders, &entry.path);
                let is_dir = entry.is_dir;
                let entry_path = entry.path.clone();
                let entry_path_for_menu = entry.path.clone();
                let col_dir_for_row = col.dir_path.clone();
                let entry_name = entry.name.clone();
                let drag_payload = DraggedFile {
                    path: entry_path.clone(),
                    name: entry_name.clone(),
                    is_dir,
                };
                let entry_text_color = if is_selected {
                    theme.foreground
                } else {
                    theme.muted_foreground
                };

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
                    .text_color(entry_text_color)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if !is_dir && event.click_count() >= 2 {
                            let dragged = DraggedFile {
                                path: entry_path.clone(),
                                name: entry_name.clone(),
                                is_dir: false,
                            };
                            this.open_file_path(&dragged, cell_id, cx);
                            return;
                        }
                        let target = rel_path.clone();
                        if is_dir {
                            this.pending_scroll_to_right.insert(cell_id);
                        }
                        this.mutate_layout(format!("Seleccionado: {target}"), cx, |layout| {
                            layout.set_file_manager_path(cell_id, tab_index, target)
                        });
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.file_manager_options_menu = None;
                            if is_dir {
                                this.file_manager_context_menu = Some(FileManagerContextMenu {
                                    cell_id,
                                    tab_index,
                                    target_dir: entry_path_for_menu.clone(),
                                    target_file: None,
                                    target_folder: Some(entry_path_for_menu.clone()),
                                    position: event.position,
                                });
                            } else {
                                this.file_manager_context_menu = Some(FileManagerContextMenu {
                                    cell_id,
                                    tab_index,
                                    target_dir: col_dir_for_row.clone(),
                                    target_file: Some(entry_path_for_menu.clone()),
                                    target_folder: None,
                                    position: event.position,
                                });
                            }
                            cx.notify();
                        }),
                    )
                    .on_drag(drag_payload, |dragged, _, _, cx| {
                        cx.new(|_| DraggedFilePreview {
                            label: dragged.name.clone(),
                            is_dir: dragged.is_dir,
                        })
                    })
                    .external_drag_payload::<DraggedFile>(|dragged, _, _| {
                        Some(ExternalDragPayload::Files(FileDragPaths::new([(
                            dragged.path.clone(),
                            dragged.is_dir,
                        )])))
                    })
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .min_w_0()
                            .flex_1()
                            .when(is_dir, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .child("▸"),
                                )
                                .child(
                                    svg()
                                        .path(ICON_FOLDER_OUTLINE)
                                        .size(px(14.0))
                                        .flex_shrink_0()
                                        .text_color(entry_text_color),
                                )
                                .child(div().truncate().child(entry.name.clone()))
                            })
                            .when(!is_dir, |el| {
                                el.child(div().w(px(10.0)).flex_shrink_0())
                                    .child(
                                        svg()
                                            .path(ICON_FILE_CODE_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(entry_text_color),
                                    )
                                    .child(div().truncate().child(entry.name.clone()))
                            }),
                    )
                    .into_any_element();
                rows.push(row);
            }

            let can_create_in_col = col.dir_path.is_dir();
            let target_dir_for_menu = col.dir_path.clone();
            let col_scroll = self
                .file_manager_col_scroll_handles
                .entry((cell_id, col_idx))
                .or_insert_with(ScrollHandle::new)
                .clone();
            let col_view = div()
                .relative()
                .w(px(200.0))
                .min_w(px(200.0))
                .flex_shrink_0()
                .h_full()
                .border_r_1()
                .border_color(theme.border)
                .child(
                    div()
                        .id(ElementId::Name(format!("fm-col-{cell_id}-{col_idx}").into()))
                        .track_scroll(&col_scroll)
                        .restrict_scroll_to_axis()
                        .v_flex()
                        .size_full()
                        .min_h_0()
                        .p_1()
                        .gap_1()
                        .overflow_y_scroll()
                        .when(can_create_in_col, |el| {
                            el.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.file_manager_options_menu = None;
                                    this.file_manager_context_menu = Some(FileManagerContextMenu {
                                        cell_id,
                                        tab_index,
                                        target_dir: target_dir_for_menu.clone(),
                                        target_file: None,
                                        target_folder: None,
                                        position: event.position,
                                    });
                                    cx.notify();
                                }),
                            )
                        })
                        .children(rows),
                )
                .child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&col_scroll)
                        .id(ElementId::Name(
                            format!("fm-col-vbar-{cell_id}-{col_idx}").into(),
                        ))
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                )
                .into_any_element();
            col_elements.push(col_view);
        }

                div()
                    .relative()
                    .flex_1()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .child(
                        div()
                            .id(ElementId::Name(format!("fm-scroll-{cell_id}").into()))
                            .track_scroll(&scroll_handle)
                            .restrict_scroll_to_axis()
                            .h_flex()
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .overflow_x_scroll()
                            .children(col_elements),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::horizontal(&scroll_handle)
                            .id(ElementId::Name(format!("fm-hbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    )
                    .into_any_element()
            }
            FileManagerViewMode::Tree => {
                let expanded: HashSet<PathBuf> =
                    expanded_dirs.iter().map(PathBuf::from).collect();
                let tree_rows = build_multi_root_file_tree(
                    &workspace_folders,
                    &expanded,
                    self.file_manager_show_hidden,
                );
                let tree_scroll = self
                    .file_manager_tree_scroll_handles
                    .entry(cell_id)
                    .or_insert_with(ScrollHandle::new)
                    .clone();
                let single_root_dir = if workspace_folders.len() == 1 {
                    let canon = std::fs::canonicalize(&workspace_folders[0].1)
                        .unwrap_or_else(|_| workspace_folders[0].1.clone());
                    canon.is_dir().then_some(canon)
                } else {
                    None
                };

                let mut rendered_rows: Vec<AnyElement> = Vec::with_capacity(tree_rows.len());
                for (row_idx, tree_row) in tree_rows.iter().enumerate() {
                    let entry = &tree_row.entry;
                    let rel_path = to_virtual_miller_path(&workspace_folders, &entry.path);
                    let is_selected = rel_path == active_current_path;
                    let is_dir = entry.is_dir;
                    let is_expanded = tree_row.is_expanded;
                    let entry_path = entry.path.clone();
                    let entry_path_for_menu = entry.path.clone();
                    let parent_dir_for_menu = tree_row.parent_dir.clone();
                    let entry_name = entry.name.clone();
                    let drag_payload = DraggedFile {
                        path: entry_path.clone(),
                        name: entry_name.clone(),
                        is_dir,
                    };
                    let entry_text_color = if is_selected {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    };
                    let left_pad = px(8.0 + (tree_row.depth as f32) * 16.0);

                    let row = div()
                        .id(ElementId::Name(format!("fm-tree-{cell_id}-{row_idx}").into()))
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .pl(left_pad)
                        .pr_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if is_selected {
                            theme.secondary
                        } else {
                            theme.transparent
                        })
                        .text_xs()
                        .text_color(entry_text_color)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            if !is_dir && event.click_count() >= 2 {
                                let dragged = DraggedFile {
                                    path: entry_path.clone(),
                                    name: entry_name.clone(),
                                    is_dir: false,
                                };
                                this.open_file_path(&dragged, cell_id, cx);
                                return;
                            }
                            let target = rel_path.clone();
                            if is_dir {
                                let dir_key = entry_path.to_string_lossy().into_owned();
                                this.mutate_layout(
                                    format!("Seleccionado: {target}"),
                                    cx,
                                    |layout| {
                                        layout.toggle_file_manager_expanded_dir(
                                            cell_id, tab_index, dir_key,
                                        )?;
                                        layout.set_file_manager_path(cell_id, tab_index, target)
                                    },
                                );
                            } else {
                                this.mutate_layout(
                                    format!("Seleccionado: {target}"),
                                    cx,
                                    |layout| layout.set_file_manager_path(cell_id, tab_index, target),
                                );
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.file_manager_options_menu = None;
                                if is_dir {
                                    this.file_manager_context_menu =
                                        Some(FileManagerContextMenu {
                                            cell_id,
                                            tab_index,
                                            target_dir: entry_path_for_menu.clone(),
                                            target_file: None,
                                            target_folder: Some(entry_path_for_menu.clone()),
                                            position: event.position,
                                        });
                                } else {
                                    this.file_manager_context_menu =
                                        Some(FileManagerContextMenu {
                                            cell_id,
                                            tab_index,
                                            target_dir: parent_dir_for_menu.clone(),
                                            target_file: Some(entry_path_for_menu.clone()),
                                            target_folder: None,
                                            position: event.position,
                                        });
                                }
                                cx.notify();
                            }),
                        )
                        .on_drag(drag_payload, |dragged, _, _, cx| {
                            cx.new(|_| DraggedFilePreview {
                                label: dragged.name.clone(),
                                is_dir: dragged.is_dir,
                            })
                        })
                        .external_drag_payload::<DraggedFile>(|dragged, _, _| {
                            Some(ExternalDragPayload::Files(FileDragPaths::new([(
                                dragged.path.clone(),
                                dragged.is_dir,
                            )])))
                        })
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1()
                                .min_w_0()
                                .flex_1()
                                .when(is_dir, |el| {
                                    el.child(
                                        div()
                                            .flex_shrink_0()
                                            .child(if is_expanded { "▾" } else { "▸" }),
                                    )
                                    .child(
                                        svg()
                                            .path(ICON_FOLDER_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(entry_text_color),
                                    )
                                    .child(div().truncate().child(entry.name.clone()))
                                })
                                .when(!is_dir, |el| {
                                    el.child(div().w(px(10.0)).flex_shrink_0())
                                        .child(
                                            svg()
                                                .path(ICON_FILE_CODE_OUTLINE)
                                                .size(px(14.0))
                                                .flex_shrink_0()
                                                .text_color(entry_text_color),
                                        )
                                        .child(div().truncate().child(entry.name.clone()))
                                }),
                        )
                        .into_any_element();
                    rendered_rows.push(row);
                }

                div()
                    .relative()
                    .flex_1()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .child(
                        div()
                            .id(ElementId::Name(format!("fm-tree-scroll-{cell_id}").into()))
                            .track_scroll(&tree_scroll)
                            .restrict_scroll_to_axis()
                            .v_flex()
                            .size_full()
                            .min_h_0()
                            .p_1()
                            .gap_0p5()
                            .overflow_y_scroll()
                            .when_some(single_root_dir, |el, root_dir| {
                                el.on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.file_manager_options_menu = None;
                                        this.file_manager_context_menu =
                                            Some(FileManagerContextMenu {
                                                cell_id,
                                                tab_index,
                                                target_dir: root_dir.clone(),
                                                target_file: None,
                                                target_folder: None,
                                                position: event.position,
                                            });
                                        cx.notify();
                                    }),
                                )
                            })
                            .children(rendered_rows),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&tree_scroll)
                            .id(ElementId::Name(format!("fm-tree-vbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    )
                    .into_any_element()
            }
        };

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(header)
            .when_some(create_prompt_row, |el, row| el.child(row))
            .child(body_element)
            .into_any_element()
    }

    fn render_terminal_body(
        &mut self,
        cell_id: Uuid,
        pty_id: Uuid,
        saved_cwd: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let focus_handle = self
            .terminal_focus_handles
            .entry(pty_id)
            .or_insert_with(|| cx.focus_handle())
            .clone();

        let initial_cwd = saved_cwd
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.state.workspace_root.clone());

        let session = match self.state.pty_manager.get_or_spawn(pty_id, &initial_cwd) {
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
        let current_cwd = session.current_cwd().display().to_string();
        if saved_cwd.as_deref() != Some(current_cwd.as_str()) {
            let changed_snap = {
                let mut guard = self.state.layout.lock().expect("mutex layout envenenado");
                if guard.set_terminal_cwd(pty_id, current_cwd.clone()) {
                    Some(guard.clone())
                } else {
                    None
                }
            };
            if let Some(snap) = changed_snap {
                self.state.layout_revision.fetch_add(1, Ordering::Relaxed);
                let storage = self.state.storage.clone();
                let workspace_id = self.state.workspace_id.clone();
                self.state.runtime.spawn(async move {
                    let _ = storage.save_workspace_layout(&workspace_id, &snap).await;
                });
            }
        }
        let git_info = session.git_info();
        let os_bg = rgb(0xd4d4d8);
        let os_fg = rgb(0x111318);
        let path_bg = rgb(0x1d4ed8);
        let path_fg = rgb(0xf8fafc);
        let branch_bg = git_info
            .as_ref()
            .map(|g| if g.dirty { rgb(0xca8a04) } else { rgb(0x16a34a) });
        let branch_fg = rgb(0x111318);
        let term_view = session.snapshot_styled_view(2000);
        let scroll_handle = self
            .terminal_scroll_handles
            .entry(pty_id)
            .or_insert_with(ScrollHandle::new)
            .clone();
        let rev = session.revision();
        let prev_rev = self.terminal_last_revisions.insert(pty_id, rev);
        if prev_rev != Some(rev) {
            scroll_handle.scroll_to_bottom();
        }
        let is_focused = focus_handle.is_focused(window);
        let cursor_bg = if is_focused {
            Hsla::from(rgb(0xe5e7eb))
        } else {
            hsla(0.0, 0.0, 0.9, 0.30)
        };
        let (cursor_row, cursor_col) = term_view.cursor;
        let mut output_text = String::new();
        let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        let push_styled = |slice: &str,
                           st: forja_tools::AnsiStyle,
                           as_cursor: bool,
                           out: &mut String,
                           hl: &mut Vec<(std::ops::Range<usize>, HighlightStyle)>| {
            if slice.is_empty() {
                return;
            }
            let start = out.len();
            out.push_str(slice);
            let end = out.len();
            let has_style = st.fg.is_some()
                || st.bg.is_some()
                || st.bold
                || st.dim
                || st.italic
                || st.underline
                || st.inverse;
            if as_cursor {
                hl.push((
                    start..end,
                    HighlightStyle {
                        color: if is_focused {
                            Some(Hsla::from(rgb(0x111318)))
                        } else {
                            st.fg.map(|c| Hsla::from(rgb(c)))
                        },
                        background_color: Some(cursor_bg),
                        font_weight: st.bold.then_some(FontWeight::BOLD),
                        font_style: st.italic.then_some(FontStyle::Italic),
                        ..Default::default()
                    },
                ));
            } else if has_style {
                let (fg_color, bg_color) = if st.inverse {
                    (
                        Some(Hsla::from(rgb(st.bg.unwrap_or(0x111318)))),
                        Some(Hsla::from(rgb(st.fg.unwrap_or(0xe5e7eb)))),
                    )
                } else {
                    (
                        st.fg.map(|c| Hsla::from(rgb(c))),
                        st.bg.map(|c| Hsla::from(rgb(c))),
                    )
                };
                hl.push((
                    start..end,
                    HighlightStyle {
                        color: fg_color,
                        background_color: bg_color,
                        font_weight: st.bold.then_some(FontWeight::BOLD),
                        font_style: st.italic.then_some(FontStyle::Italic),
                        underline: st.underline.then_some(UnderlineStyle {
                            thickness: px(1.0),
                            color: None,
                            wavy: false,
                        }),
                        fade_out: st.dim.then_some(0.35),
                        ..Default::default()
                    },
                ));
            }
        };

        for (line_idx, line) in term_view.lines.iter().enumerate() {
            if line_idx > 0 {
                output_text.push('\n');
            }
            if line_idx != cursor_row {
                for span in &line.spans {
                    push_styled(&span.text, span.style, false, &mut output_text, &mut highlights);
                }
                continue;
            }
            let mut col = 0usize;
            let mut cursor_drawn = false;
            for span in &line.spans {
                if span.text.is_empty() {
                    continue;
                }
                let span_chars = span.text.chars().count();
                if !cursor_drawn && cursor_col >= col && cursor_col < col + span_chars {
                    let local_idx = cursor_col - col;
                    let mut byte_split_start = 0;
                    let mut byte_split_end = span.text.len();
                    for (idx, (b_idx, ch)) in span.text.char_indices().enumerate() {
                        if idx == local_idx {
                            byte_split_start = b_idx;
                            byte_split_end = b_idx + ch.len_utf8();
                            break;
                        }
                    }
                    push_styled(
                        &span.text[..byte_split_start],
                        span.style,
                        false,
                        &mut output_text,
                        &mut highlights,
                    );
                    push_styled(
                        &span.text[byte_split_start..byte_split_end],
                        span.style,
                        true,
                        &mut output_text,
                        &mut highlights,
                    );
                    push_styled(
                        &span.text[byte_split_end..],
                        span.style,
                        false,
                        &mut output_text,
                        &mut highlights,
                    );
                    cursor_drawn = true;
                } else {
                    push_styled(&span.text, span.style, false, &mut output_text, &mut highlights);
                }
                col += span_chars;
            }
            if !cursor_drawn {
                if cursor_col > col {
                    for _ in 0..(cursor_col - col) {
                        output_text.push(' ');
                    }
                }
                push_styled(
                    " ",
                    forja_tools::AnsiStyle::default(),
                    true,
                    &mut output_text,
                    &mut highlights,
                );
            }
        }
        if output_text.is_empty() {
            output_text.push(' ');
        }
        let terminal_output = StyledText::new(output_text).with_highlights(highlights);

        let pty_key = Arc::clone(&session);
        let pty_tab = Arc::clone(&session);
        let pty_backtab = Arc::clone(&session);
        let pty_drop = Arc::clone(&session);
        let pty_ext_drop = Arc::clone(&session);
        let focus_click = focus_handle.clone();
        let scroll_key = scroll_handle.clone();
        let scroll_tab = scroll_handle.clone();
        let scroll_backtab = scroll_handle.clone();
        let hover_btn_color = theme.primary;
        let hover_btn_bg = theme.background;
        let pty_dots_group: SharedString = format!("pty-dots-btn-{pty_id}").into();

        let controls = div()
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
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .h(px(20.0))
                            .px_2()
                            .bg(os_bg)
                            .flex_shrink_0()
                            .child(
                                svg()
                                    .path(current_os_icon())
                                    .size(px(13.0))
                                    .flex_shrink_0()
                                    .text_color(os_fg),
                            ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .h(px(20.0))
                            .bg(path_bg)
                            .flex_shrink_0()
                            .child(
                                svg()
                                    .path(ICON_POWERLINE_ARROW)
                                    .w(px(8.0))
                                    .h(px(20.0))
                                    .flex_shrink_0()
                                    .text_color(os_bg),
                            ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .h(px(20.0))
                            .px_2()
                            .min_w_0()
                            .bg(path_bg)
                            .child(
                                svg()
                                    .path(ICON_FOLDER_OUTLINE)
                                    .size(px(13.0))
                                    .flex_shrink_0()
                                    .text_color(path_fg),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(path_fg)
                                    .truncate()
                                    .child(current_cwd),
                            ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .h(px(20.0))
                            .flex_shrink_0()
                            .when_some(branch_bg, |el, bg_c| el.bg(bg_c))
                            .child(
                                svg()
                                    .path(ICON_POWERLINE_ARROW)
                                    .w(px(8.0))
                                    .h(px(20.0))
                                    .flex_shrink_0()
                                    .text_color(path_bg),
                            ),
                    )
                    .when_some(git_info, |el, git| {
                        let b_bg = if git.dirty {
                            rgb(0xca8a04)
                        } else {
                            rgb(0x16a34a)
                        };
                        el.child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1()
                                .h(px(20.0))
                                .px_2()
                                .flex_shrink_0()
                                .bg(b_bg)
                                .child(
                                    svg()
                                        .path(ICON_SOURCE_BRANCH)
                                        .size(px(13.0))
                                        .flex_shrink_0()
                                        .text_color(branch_fg),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(branch_fg)
                                        .child(git.branch),
                                ),
                        )
                        .child(
                            svg()
                                .path(ICON_POWERLINE_ARROW)
                                .w(px(8.0))
                                .h(px(20.0))
                                .flex_shrink_0()
                                .text_color(b_bg),
                        )
                    }),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .when(!alive, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(theme.danger)
                                .px_1()
                                .child("EXITED"),
                        )
                    })
                    .child(
                        div()
                            .id(ElementId::Name(pty_dots_group.clone()))
                            .group(pty_dots_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_btn_bg))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.file_manager_context_menu = None;
                                    this.file_manager_options_menu = None;
                                    this.terminal_options_menu = Some(TerminalOptionsMenu {
                                        pty_id,
                                        position: event.position,
                                    });
                                    cx.notify();
                                }),
                            )
                            .child(
                                svg()
                                    .path(ICON_DOTS_VERTICAL)
                                    .size(px(15.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(pty_dots_group, move |s| {
                                        s.text_color(hover_btn_color)
                                    }),
                            ),
                    ),
            );

        let screen = div()
            .id(ElementId::Name(format!("pty-screen-{pty_id}").into()))
            .key_context("ForjaTerminal")
            .track_focus(&focus_handle)
            .track_scroll(&scroll_handle)
            .restrict_scroll_to_axis()
            .v_flex()
            .size_full()
            .min_h_0()
            .p_3()
            .bg(rgb(0x111318))
            .text_color(rgb(0xe5e7eb))
            .font_family("Menlo")
            .text_xs()
            .overflow_y_scroll()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus_click, cx);
            })
            .on_action(move |_: &TerminalTabAction, _, cx| {
                let _ = pty_tab.write_bytes(b"\t");
                scroll_tab.scroll_to_bottom();
                cx.stop_propagation();
            })
            .on_action(move |_: &TerminalBacktabAction, _, cx| {
                let _ = pty_backtab.write_bytes(b"\x1b[Z");
                scroll_backtab.scroll_to_bottom();
                cx.stop_propagation();
            })
            .on_key_down(move |event, _, cx| {
                if let Some(bytes) = keystroke_to_pty_bytes(&event.keystroke) {
                    let _ = pty_key.write_bytes(&bytes);
                    scroll_key.scroll_to_bottom();
                    cx.stop_propagation();
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedFile, _, cx| {
                let quoted = format!("{} ", quote_shell_path(&dragged.path));
                let _ = pty_drop.write_bytes(quoted.as_bytes());
                this.status_message = format!("Ruta inyectada en terminal: {}", dragged.name);
                cx.notify();
            }))
            .on_drop(cx.listener(move |this, external: &ExternalPaths, _, cx| {
                if let Some(dragged_tab) =
                    consume_cross_window_tab(external, &this.state.cross_window_drag_tab)
                {
                    this.handle_tab_drop(&dragged_tab, cell_id, cx);
                    return;
                }
                for path in external.paths() {
                    let quoted = format!("{} ", quote_shell_path(path));
                    let _ = pty_ext_drop.write_bytes(quoted.as_bytes());
                }
                this.status_message = "Ruta inyectada en terminal".into();
                cx.notify();
            }))
            .child(div().w_full().child(terminal_output));

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(controls)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .size_full()
                    .min_h_0()
                    .child(screen)
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&scroll_handle)
                            .id(ElementId::Name(format!("pty-vbar-{pty_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    ),
            )
            .into_any_element()
    }

    fn render_process_orchestrator_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let snapshots = self.state.orchestrator.snapshot();
        if self.selected_process_id.is_none() {
            self.selected_process_id = snapshots.first().map(|p| p.id.clone());
        }
        let selected_id = self.selected_process_id.clone();
        let is_es = self.state.locale == Locale::Es;

        let mut list_items: Vec<AnyElement> = Vec::with_capacity(snapshots.len());
        for snap in &snapshots {
            let is_selected = selected_id.as_deref() == Some(snap.id.as_str());
            let (badge_label, badge_color) = match &snap.status {
                ProcessStatus::Running { port: Some(p), .. } => (
                    if is_es {
                        format!("Ejecutándose :{p}")
                    } else {
                        format!("Running :{p}")
                    },
                    Hsla::from(rgb(0x22c55e)),
                ),
                ProcessStatus::Running { port: None, .. } => (
                    if is_es {
                        "Ejecutándose".into()
                    } else {
                        "Running".into()
                    },
                    Hsla::from(rgb(0x22c55e)),
                ),
                ProcessStatus::Stopped => (
                    if is_es {
                        "Detenido".into()
                    } else {
                        "Stopped".into()
                    },
                    theme.muted_foreground,
                ),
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
                            .small()
                            .ghost()
                            .child(
                                svg()
                                    .path(if is_running {
                                        ICON_STOP
                                    } else {
                                        ICON_PLAY
                                    })
                                    .size(px(18.0))
                                    .flex_shrink_0()
                                    .text_color(if is_running {
                                        Hsla::from(rgb(0xef4444))
                                    } else {
                                        Hsla::from(rgb(0x22c55e))
                                    }),
                            )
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
                            .small()
                            .ghost()
                            .child(
                                svg()
                                    .path(ICON_RESTART)
                                    .size(px(18.0))
                                    .flex_shrink_0()
                                    .text_color(theme.foreground),
                            )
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
                let mut output_text = String::new();
                let mut ansi_spans: Vec<(std::ops::Range<usize>, forja_tools::AnsiStyle)> =
                    Vec::new();

                if proc.logs.is_empty() {
                    output_text = format!(
                        "$ {}\n{}",
                        proc.command,
                        t(self.state.locale, TextKey::ProcessEmptyHint)
                    );
                } else {
                    let styled_lines = parse_ansi_lines(&proc.logs);
                    for (line_idx, line) in styled_lines.iter().enumerate() {
                        if line_idx > 0 {
                            output_text.push('\n');
                        }
                        for span in &line.spans {
                            if span.text.is_empty() {
                                continue;
                            }
                            let start = output_text.len();
                            output_text.push_str(&span.text);
                            let end = output_text.len();
                            ansi_spans.push((start..end, span.style));
                        }
                    }
                }

                let url_ranges = find_urls_in_text(&output_text);
                let active_sel = self
                    .process_log_selection
                    .as_ref()
                    .filter(|s| s.process_id == proc.id)
                    .and_then(|s| {
                        let a = snap_to_char_boundary(&output_text, s.anchor);
                        let b = snap_to_char_boundary(&output_text, s.head);
                        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                        (lo < hi).then_some(lo..hi)
                    });

                let highlights = build_process_log_highlights(
                    output_text.len(),
                    &ansi_spans,
                    &url_ranges,
                    active_sel,
                );
                let styled_text = StyledText::new(output_text.clone()).with_highlights(highlights);
                let text_layout = styled_text.layout().clone();

                let scroll_handle = self
                    .process_log_scroll_handles
                    .entry(proc.id.clone())
                    .or_insert_with(ScrollHandle::new)
                    .clone();
                let prev_rev = self
                    .process_log_last_revisions
                    .insert(proc.id.clone(), proc.log_revision);
                if prev_rev != Some(proc.log_revision) {
                    scroll_handle.scroll_to_bottom();
                }

                let log_focus_handle = self
                    .process_log_focus_handles
                    .entry(proc.id.clone())
                    .or_insert_with(|| cx.focus_handle())
                    .clone();

                let proc_id_down = proc.id.clone();
                let proc_id_move = proc.id.clone();
                let proc_id_up = proc.id.clone();
                let proc_id_key = proc.id.clone();
                let focus_for_down = log_focus_handle.clone();
                let layout_for_down = text_layout.clone();
                let layout_for_move = text_layout.clone();
                let text_for_down = output_text.clone();
                let text_for_move = output_text.clone();
                let text_for_key = output_text.clone();
                let urls_for_down = url_ranges.clone();

                let log_scroll_view = div()
                    .id(ElementId::Name(format!("proc-log-scroll-{}", proc.id).into()))
                    .track_focus(&log_focus_handle)
                    .track_scroll(&scroll_handle)
                    .flex_1()
                    .size_full()
                    .min_h_0()
                    .p_3()
                    .bg(rgb(0x111318))
                    .text_color(rgb(0xd1d5db))
                    .font_family("Menlo")
                    .text_xs()
                    .overflow_y_scroll()
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            window.focus(&focus_for_down, cx);
                            let idx = match layout_for_down.index_for_position(event.position) {
                                Ok(i) | Err(i) => i,
                            };
                            let idx = snap_to_char_boundary(&text_for_down, idx);

                            if event.modifiers.secondary(cx)
                                && let Some((_, url)) = urls_for_down
                                    .iter()
                                    .find(|(range, _)| range.start <= idx && idx < range.end)
                            {
                                cx.open_url(url);
                                return;
                            }

                            this.process_log_selection = Some(ProcessLogSelection {
                                process_id: proc_id_down.clone(),
                                anchor: idx,
                                head: idx,
                                dragging: true,
                            });
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        let Some(sel) = this.process_log_selection.as_mut() else {
                            return;
                        };
                        if sel.process_id != proc_id_move || !sel.dragging {
                            return;
                        }
                        if !event.dragging() {
                            sel.dragging = false;
                            return;
                        }
                        let idx = match layout_for_move.index_for_position(event.position) {
                            Ok(i) | Err(i) => i,
                        };
                        let idx = snap_to_char_boundary(&text_for_move, idx);
                        if sel.head != idx {
                            sel.head = idx;
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, _| {
                            if let Some(sel) = this.process_log_selection.as_mut()
                                && sel.process_id == proc_id_up
                            {
                                sel.dragging = false;
                            }
                        }),
                    )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if !event.keystroke.modifiers.secondary(cx) {
                            return;
                        }
                        match event.keystroke.key.as_str() {
                            "c" => {
                                if let Some(sel) = this
                                    .process_log_selection
                                    .as_ref()
                                    .filter(|s| s.process_id == proc_id_key)
                                {
                                    let a = snap_to_char_boundary(&text_for_key, sel.anchor);
                                    let b = snap_to_char_boundary(&text_for_key, sel.head);
                                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                                    if lo < hi {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text_for_key[lo..hi].to_string(),
                                        ));
                                        this.status_message = if is_es {
                                            "Texto copiado al portapapeles".into()
                                        } else {
                                            "Copied to clipboard".into()
                                        };
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                }
                            }
                            "a" => {
                                this.process_log_selection = Some(ProcessLogSelection {
                                    process_id: proc_id_key.clone(),
                                    anchor: 0,
                                    head: text_for_key.len(),
                                    dragging: false,
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }
                            _ => {}
                        }
                    }))
                    .child(div().w_full().child(styled_text));

                div()
                    .v_flex()
                    .flex_1()
                    .h_full()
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
                            .relative()
                            .flex_1()
                            .size_full()
                            .min_h_0()
                            .child(log_scroll_view)
                            .child(
                                gpui_kit::component::scroll::Scrollbar::vertical(&scroll_handle)
                                    .id(ElementId::Name(
                                        format!("proc-log-vbar-{}", proc.id).into(),
                                    ))
                                    .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                            ),
                    )
            }
            None => div()
                .flex_1()
                .h_full()
                .p_4()
                .child(t(self.state.locale, TextKey::ProcessNoneConfigured)),
        };

        let top_bar = div()
            .h_flex()
            .items_center()
            .justify_end()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(
                Button::new("proc-add-btn")
                    .icon(IconName::Plus)
                    .ghost()
                    .xsmall()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let name_ph = if is_es { "Nombre del proceso..." } else { "Process name..." };
                        let cmd_ph = if is_es { "Comando (ej. npm run dev)" } else { "Command (e.g. npm run dev)" };
                        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_ph));
                        let command_input = cx.new(|cx| InputState::new(window, cx).placeholder(cmd_ph));
                        let mut directories = this
                            .state
                            .workspace_folders
                            .lock()
                            .expect("mutex workspace_folders envenenado")
                            .clone();
                        if directories.is_empty() {
                            directories.push((
                                this.state.workspace_name.clone(),
                                this.state.workspace_root.clone(),
                            ));
                        }
                        this.process_create_modal = Some(ProcessCreateModal {
                            name_input,
                            command_input,
                            directories,
                            selected_dir_index: 0,
                            dir_dropdown_open: false,
                            auto_start: false,
                            error: None,
                        });
                        cx.notify();
                    })),
            );

        div()
            .h_flex()
            .items_stretch()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .v_flex()
                    .w(px(230.0))
                    .h_full()
                    .border_r_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(top_bar)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                div()
                                    .id("proc-list-scroll")
                                    .track_scroll(&self.process_list_scroll_handle)
                                    .v_flex()
                                    .size_full()
                                    .min_h_0()
                                    .p_2()
                                    .gap_1()
                                    .overflow_y_scroll()
                                    .children(list_items),
                            )
                            .child(
                                gpui_kit::component::scroll::Scrollbar::vertical(
                                    &self.process_list_scroll_handle,
                                )
                                .id("proc-list-vbar")
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                            ),
                    ),
            )
            .child(logs_panel)
            .into_any_element()
    }

    fn rest_request_to_config(r: &RestRequestSpec) -> RestRequestConfig {
        RestRequestConfig {
            id: r.id.clone(),
            group_id: None,
            name: r.name.clone(),
            method: r.method.as_str().to_string(),
            url: r.url.clone(),
            headers: r
                .headers
                .iter()
                .map(|h| RestHeaderConfig {
                    key: h.key.clone(),
                    value: h.value.clone(),
                    enabled: h.enabled,
                })
                .collect(),
            body_kind: r.body_kind.as_str().to_string(),
            body: r.body.clone(),
            form_fields: r
                .form_fields
                .iter()
                .map(|f| RestFormFieldConfig {
                    key: f.key.clone(),
                    value: f.value.clone(),
                    is_file: f.is_file,
                    enabled: f.enabled,
                })
                .collect(),
            binary_file_path: r.binary_file_path.clone(),
        }
    }

    fn build_nested_group_config(
        group: &RestGroup,
        groups: &[RestGroup],
        requests: &[RestRequestSpec],
    ) -> RestGroupConfig {
        let subgroups = groups
            .iter()
            .filter(|g| g.parent_id.as_deref() == Some(group.id.as_str()))
            .map(|child| Self::build_nested_group_config(child, groups, requests))
            .collect();
        let group_requests = requests
            .iter()
            .filter(|r| r.group_id.as_deref() == Some(group.id.as_str()))
            .map(Self::rest_request_to_config)
            .collect();
        RestGroupConfig {
            id: group.id.clone(),
            name: group.name.clone(),
            parent_id: None,
            import_source: group.import_source.clone(),
            openapi: group.openapi.as_ref().map(|o| RestOpenApiSourceConfig {
                url: o.url.clone(),
                sync: o.sync,
            }),
            subgroups,
            requests: group_requests,
        }
    }

    fn build_nested_rest_client_config(
        groups: &[RestGroup],
        requests: &[RestRequestSpec],
    ) -> RestClientConfig {
        let root_groups = groups
            .iter()
            .filter(|g| {
                g.parent_id.is_none()
                    || !groups
                        .iter()
                        .any(|cand| Some(cand.id.as_str()) == g.parent_id.as_deref())
            })
            .map(|g| Self::build_nested_group_config(g, groups, requests))
            .collect();
        let root_requests = requests
            .iter()
            .filter(|r| {
                r.group_id.is_none()
                    || !groups
                        .iter()
                        .any(|g| Some(g.id.as_str()) == r.group_id.as_deref())
            })
            .map(Self::rest_request_to_config)
            .collect();
        RestClientConfig {
            groups: root_groups,
            requests: root_requests,
        }
    }

    fn rest_request_from_config(
        r: RestRequestConfig,
        fallback_group_id: Option<String>,
    ) -> RestRequestSpec {
        RestRequestSpec {
            id: r.id,
            group_id: fallback_group_id.or(r.group_id),
            name: r.name,
            method: HttpMethod::from_str_lossy(&r.method),
            url: r.url,
            headers: r
                .headers
                .into_iter()
                .map(|h| RestHeader {
                    key: h.key,
                    value: h.value,
                    enabled: h.enabled,
                })
                .collect(),
            body_kind: RestBodyKind::from_str_lossy(&r.body_kind),
            body: r.body,
            form_fields: r
                .form_fields
                .into_iter()
                .map(|f| RestFormField {
                    key: f.key,
                    value: f.value,
                    is_file: f.is_file,
                    enabled: f.enabled,
                })
                .collect(),
            binary_file_path: r.binary_file_path,
        }
    }

    fn flatten_rest_group_config(
        g: RestGroupConfig,
        fallback_parent_id: Option<String>,
        out_groups: &mut Vec<RestGroup>,
        out_requests: &mut Vec<RestRequestSpec>,
    ) {
        let gid = g.id.clone();
        out_groups.push(RestGroup {
            id: g.id,
            parent_id: fallback_parent_id.or(g.parent_id),
            name: g.name,
            import_source: g.import_source,
            openapi: g.openapi.map(|o| RestOpenApiSource {
                url: o.url,
                sync: o.sync,
            }),
        });
        for req in g.requests {
            out_requests.push(Self::rest_request_from_config(req, Some(gid.clone())));
        }
        for sub in g.subgroups {
            Self::flatten_rest_group_config(sub, Some(gid.clone()), out_groups, out_requests);
        }
    }

    fn flatten_rest_client_config(cfg: RestClientConfig) -> (Vec<RestGroup>, Vec<RestRequestSpec>) {
        let mut groups = Vec::new();
        let mut requests = Vec::new();
        for g in cfg.groups {
            Self::flatten_rest_group_config(g, None, &mut groups, &mut requests);
        }
        for r in cfg.requests {
            requests.push(Self::rest_request_from_config(r, None));
        }
        (groups, requests)
    }

    fn apply_openapi_sync(
        st: &mut RestClientState,
        root_group_id: &str,
        imported: OpenApiImportResult,
    ) {
        let Some(existing_root_idx) = st.groups.iter().position(|g| g.id == root_group_id) else {
            return;
        };
        let imported_root_id = imported.root_group_id.clone();
        if let Some(new_root) = imported.groups.iter().find(|g| g.id == imported_root_id) {
            st.groups[existing_root_idx].name = new_root.name.clone();
            st.groups[existing_root_idx].import_source = Some("openapi".into());
            st.groups[existing_root_idx].openapi = new_root.openapi.clone();
        }

        // Collect all existing descendant group IDs under root_group_id.
        let mut old_desc_ids: HashSet<String> = HashSet::new();
        let mut changed = true;
        while changed {
            changed = false;
            for g in &st.groups {
                if let Some(ref pid) = g.parent_id
                    && (pid == root_group_id || old_desc_ids.contains(pid))
                    && old_desc_ids.insert(g.id.clone())
                {
                    changed = true;
                }
            }
        }

        // Map old subgroup names -> IDs so we preserve subgroup identity & expanded state.
        let mut old_sub_by_name: HashMap<String, String> = HashMap::new();
        for g in &st.groups {
            if old_desc_ids.contains(&g.id) {
                old_sub_by_name.insert(g.name.clone(), g.id.clone());
            }
        }

        // Collect existing requests under root_group_id or its descendants for preserving user data.
        let mut old_subtree_ids = old_desc_ids.clone();
        old_subtree_ids.insert(root_group_id.to_string());
        let old_requests: Vec<RestRequestSpec> = st
            .requests
            .iter()
            .filter(|r| {
                r.group_id
                    .as_deref()
                    .is_some_and(|gid| old_subtree_ids.contains(gid))
            })
            .cloned()
            .collect();

        let mut group_id_remap: HashMap<String, String> = HashMap::new();
        group_id_remap.insert(imported_root_id.clone(), root_group_id.to_string());
        let mut new_subgroups: Vec<RestGroup> = Vec::new();
        for mut g in imported.groups {
            if g.id == imported_root_id {
                continue;
            }
            let mapped_id = old_sub_by_name
                .get(&g.name)
                .cloned()
                .unwrap_or_else(|| g.id.clone());
            group_id_remap.insert(g.id.clone(), mapped_id.clone());
            g.id = mapped_id;
            g.parent_id = Some(root_group_id.to_string());
            new_subgroups.push(g);
        }

        let mut kept_req_ids: HashSet<String> = HashSet::new();
        let mut new_requests: Vec<RestRequestSpec> = Vec::new();
        for mut req in imported.requests {
            req.group_id = req
                .group_id
                .and_then(|gid| group_id_remap.get(&gid).cloned())
                .or_else(|| Some(root_group_id.to_string()));
            if let Some(prev) = old_requests
                .iter()
                .find(|old| old.method == req.method && old.url == req.url)
            {
                req.id = prev.id.clone();
                if !prev.headers.is_empty() {
                    req.headers = prev.headers.clone();
                }
                if !prev.body.is_empty() {
                    req.body = prev.body.clone();
                }
                if !prev.form_fields.is_empty() {
                    req.form_fields = prev.form_fields.clone();
                }
                if prev.binary_file_path.is_some() {
                    req.binary_file_path = prev.binary_file_path.clone();
                }
            }
            kept_req_ids.insert(req.id.clone());
            new_requests.push(req);
        }

        let removed_req_ids: Vec<String> = old_requests
            .iter()
            .filter(|r| !kept_req_ids.contains(&r.id))
            .map(|r| r.id.clone())
            .collect();

        st.groups.retain(|g| !old_desc_ids.contains(&g.id));
        st.groups.extend(new_subgroups);
        st.requests.retain(|r| {
            !r.group_id
                .as_deref()
                .is_some_and(|gid| old_subtree_ids.contains(gid))
        });
        st.requests.extend(new_requests);
        st.remove_request_tabs(&removed_req_ids);
    }

    fn persist_rest_open_tabs(&self, cell_id: Uuid) {
        let Some(st) = self.rest_clients.get(&cell_id) else {
            return;
        };
        let open_ids: Vec<String> = st.open_tabs.iter().map(|t| t.request_id.clone()).collect();
        let payload = serde_json::json!({
            "open_ids": open_ids,
            "active_id": st.active_tab_id,
        });
        let Ok(json) = serde_json::to_string(&payload) else {
            return;
        };
        let key = format!("rest_open_tabs:{}", self.state.workspace_id);
        let storage = self.state.storage.clone();
        self.state.runtime.spawn(async move {
            let _ = storage.set_setting(&key, &json).await;
        });
    }

    fn persist_rest_expanded_groups(&self, cell_id: Uuid) {
        let Some(st) = self.rest_clients.get(&cell_id) else {
            return;
        };
        let ids: Vec<String> = st.expanded_groups.iter().cloned().collect();
        let Ok(json) = serde_json::to_string(&ids) else {
            return;
        };
        let key = format!("rest_expanded_groups:{}", self.state.workspace_id);
        let storage = self.state.storage.clone();
        self.state.runtime.spawn(async move {
            let _ = storage.set_setting(&key, &json).await;
        });
    }

    fn persist_rest_state_to_workspace_config(&self, cell_id: Uuid) {
        let Some(cfg_path) = &self.state.workspace_config_path else {
            return;
        };
        let Some(st) = self.rest_clients.get(&cell_id) else {
            return;
        };
        let Ok(mut cfg) = WorkspaceConfig::load_from_file(cfg_path) else {
            return;
        };
        cfg.rest_client = Self::build_nested_rest_client_config(&st.groups, &st.requests);
        let _ = cfg.save_to_file(cfg_path);
    }

    fn format_utc_timestamp_now() -> String {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let days = secs.div_euclid(86_400);
        let sod = secs.rem_euclid(86_400);
        let hour = sod / 3_600;
        let minute = (sod % 3_600) / 60;
        let second = sod % 60;
        // Civil date from days since Unix epoch (Howard Hinnant algorithm)
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if m <= 2 { y + 1 } else { y };
        format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02}")
    }

    fn persist_rest_variable_store(&self, cell_id: Uuid, store_id: &str, cx: &App) {
        let Some(store) = self
            .rest_clients
            .get(&cell_id)
            .and_then(|st| st.variable_stores.iter().find(|s| s.id == store_id))
        else {
            return;
        };
        let store_rec = RestVariableStoreRecord {
            id: store.id.clone(),
            workspace_id: self.state.workspace_id.clone(),
            name: store.name.clone(),
            is_active: store.is_active,
        };
        let vars: Vec<RestVariableRecord> = store
            .variables
            .iter()
            .filter_map(|row| {
                let key = row.key_input.read(cx).value().trim().to_string();
                let value = row.value_input.read(cx).value().to_string();
                if key.is_empty() && value.is_empty() {
                    return None;
                }
                Some(RestVariableRecord {
                    id: row.id.clone(),
                    store_id: store.id.clone(),
                    key,
                    value,
                    enabled: row.enabled,
                })
            })
            .collect();
        let store_id_owned = store.id.clone();
        let storage = self.state.storage.clone();
        self.state.runtime.spawn(async move {
            let _ = storage.upsert_rest_variable_store(&store_rec).await;
            let _ = storage
                .replace_rest_store_variables(&store_id_owned, &vars)
                .await;
        });
    }

    fn persist_all_rest_variable_stores(&self, cell_id: Uuid, cx: &App) {
        let store_ids: Vec<String> = self
            .rest_clients
            .get(&cell_id)
            .map(|st| st.variable_stores.iter().map(|s| s.id.clone()).collect())
            .unwrap_or_default();
        for sid in store_ids {
            self.persist_rest_variable_store(cell_id, &sid, cx);
        }
    }

    fn start_rest_inline_edit(
        &mut self,
        cell_id: Uuid,
        target: RestEditTarget,
        initial_name: String,
        is_new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_es = self.state.locale == Locale::Es;
        let placeholder = match (&target, is_es) {
            (RestEditTarget::Group(_), true) => "Nombre del grupo...",
            (RestEditTarget::Group(_), false) => "Group name...",
            (RestEditTarget::Request(_), true) => "Nombre de la consulta...",
            (RestEditTarget::Request(_), false) => "Request name...",
            (RestEditTarget::VariableStore(_), true) => "Nombre del almacén...",
            (RestEditTarget::VariableStore(_), false) => "Store name...",
        };
        let initial_value = initial_name.clone();
        let input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(placeholder);
            st.set_value(initial_value, window, cx);
            st
        });
        let focus_handle = input.read(cx).focus_handle(cx);
        let subscription = cx.subscribe_in(
            &input,
            window,
            move |this, _, event: &base_input::InputEvent, window, cx| {
                if matches!(
                    event,
                    base_input::InputEvent::PressEnter { .. } | base_input::InputEvent::Blur
                ) {
                    this.commit_rest_inline_edit(cell_id, window, cx);
                }
            },
        );
        if let Some(st) = self.rest_clients.get_mut(&cell_id) {
            st.editing_item = Some(RestInlineEdit {
                target,
                input,
                previous_name: initial_name,
                is_new,
                _subscription: subscription,
            });
        }
        window.focus(&focus_handle, cx);
        cx.notify();
    }

    fn commit_rest_inline_edit(
        &mut self,
        cell_id: Uuid,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self
            .rest_clients
            .get_mut(&cell_id)
            .and_then(|st| st.editing_item.take())
        else {
            return;
        };
        let is_es = self.state.locale == Locale::Es;
        let raw_name = edit.input.read(cx).value().trim().to_string();
        let final_name = if !raw_name.is_empty() {
            raw_name
        } else if edit.is_new {
            match edit.target {
                RestEditTarget::Group(_) => {
                    if is_es { "Nuevo grupo".into() } else { "New Group".into() }
                }
                RestEditTarget::Request(_) => {
                    if is_es { "Nueva consulta".into() } else { "New Request".into() }
                }
                RestEditTarget::VariableStore(_) => {
                    if is_es { "Nuevo almacén".into() } else { "New Store".into() }
                }
            }
        } else {
            edit.previous_name
        };

        let mut store_to_persist: Option<String> = None;
        let mut persist_workspace_json = false;
        if let Some(st) = self.rest_clients.get_mut(&cell_id) {
            match edit.target {
                RestEditTarget::Group(group_id) => {
                    if let Some(grp) = st.groups.iter_mut().find(|g| g.id == group_id) {
                        grp.name = final_name;
                    }
                    persist_workspace_json = true;
                }
                RestEditTarget::Request(req_id) => {
                    if let Some(req) = st.requests.iter_mut().find(|r| r.id == req_id) {
                        req.name = final_name;
                    }
                    persist_workspace_json = true;
                }
                RestEditTarget::VariableStore(store_id) => {
                    if let Some(store) = st.variable_stores.iter_mut().find(|s| s.id == store_id) {
                        store.name = final_name;
                        store_to_persist = Some(store_id);
                    }
                }
            }
        }
        if persist_workspace_json {
            self.persist_rest_state_to_workspace_config(cell_id);
        }
        if let Some(sid) = store_to_persist {
            self.persist_rest_variable_store(cell_id, &sid, cx);
        }
        cx.notify();
    }

    fn cancel_rest_inline_edit(
        &mut self,
        cell_id: Uuid,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self
            .rest_clients
            .get_mut(&cell_id)
            .and_then(|st| st.editing_item.take())
        else {
            return;
        };
        if edit.is_new && edit.previous_name.is_empty() {
            if let Some(st) = self.rest_clients.get_mut(&cell_id) {
                match edit.target {
                    RestEditTarget::Group(group_id) => {
                        st.groups.retain(|g| g.id != group_id);
                        st.expanded_groups.remove(&group_id);
                        if st.selected_group_id.as_deref() == Some(group_id.as_str()) {
                            st.selected_group_id = None;
                        }
                    }
                    RestEditTarget::Request(req_id) => {
                        st.requests.retain(|r| r.id != req_id);
                        st.remove_request_tabs(&[req_id]);
                    }
                    RestEditTarget::VariableStore(store_id) => {
                        st.variable_stores.retain(|s| s.id != store_id);
                        if st.selected_variable_store_id.as_deref() == Some(store_id.as_str()) {
                            st.selected_variable_store_id =
                                st.variable_stores.first().map(|s| s.id.clone());
                        }
                    }
                }
            }
            self.persist_rest_expanded_groups(cell_id);
            self.persist_rest_open_tabs(cell_id);
        }
        cx.notify();
    }

    fn send_active_rest_request(&mut self, cell_id: Uuid, cx: &mut Context<Self>) {
        self.persist_all_rest_variable_stores(cell_id, cx);
        let (mode, env_vars, updated_req) = {
            let Some(st) = self.rest_clients.get_mut(&cell_id) else {
                return;
            };
            let mode = st.sidebar_mode;
            let env_vars = st.collect_active_env_vars(cx);
            let updated = if mode == RestSidebarMode::History {
                st.history_session.as_ref().map(|sess| {
                    let existing_name = st
                        .selected_history_id
                        .as_deref()
                        .and_then(|hid| {
                            st.history
                                .lock()
                                .ok()
                                .and_then(|h| h.iter().find(|e| e.id == hid).map(|e| e.request.name.clone()))
                        })
                        .unwrap_or_else(|| "History".into());
                    sess.to_spec(None, existing_name, cx)
                })
            } else {
                st.sync_active_tab(cx)
            };
            (mode, env_vars, updated)
        };
        if mode != RestSidebarMode::History && updated_req.is_some() {
            self.persist_rest_state_to_workspace_config(cell_id);
        }
        let Some(st) = self.rest_clients.get(&cell_id) else {
            return;
        };
        let Some(tab) = st.current_session() else {
            return;
        };
        if tab.in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(spec) = updated_req else {
            tab.in_flight.store(false, Ordering::SeqCst);
            return;
        };
        let in_flight_flag = Arc::clone(&tab.in_flight);
        let resp_slot = Arc::clone(&tab.last_response);
        let resp_rev = Arc::clone(&tab.response_revision);
        let layout_rev = Arc::clone(&self.state.layout_revision);
        let history_arc = Arc::clone(&st.history);
        let storage = self.state.storage.clone();
        let workspace_id = self.state.workspace_id.clone();
        self.status_message = format!("{} {}...", spec.method.as_str(), spec.url);
        self.state.runtime.spawn(async move {
            let res = execute_rest_request(&spec, &env_vars)
                .await
                .map_err(|err| err.to_string());
            let executed_at = Self::format_utc_timestamp_now();
            let hist_id = Uuid::new_v4().to_string();
            let (response_json, error_text, status_code, elapsed_ms) = match &res {
                Ok(resp) => (
                    serde_json::to_string(resp).ok(),
                    None,
                    Some(resp.status as i64),
                    Some(resp.elapsed_ms as i64),
                ),
                Err(err) => (None, Some(err.clone()), None, None),
            };
            let request_json = serde_json::to_string(&spec).unwrap_or_else(|_| "{}".into());
            let rec = RestHistoryRecord {
                id: hist_id.clone(),
                workspace_id,
                request_json,
                response_json,
                error_text,
                status_code,
                elapsed_ms,
                executed_at: executed_at.clone(),
            };
            let _ = storage.insert_rest_history(&rec).await;
            let entry = RestHistoryEntry {
                id: hist_id,
                request: spec,
                response: Some(res.clone()),
                status_code: status_code.map(|s| s as u16),
                elapsed_ms: elapsed_ms.map(|e| e as u64),
                executed_at,
            };
            if let Ok(mut list) = history_arc.lock() {
                list.insert(0, entry);
                list.truncate(200);
            }
            *resp_slot
                .lock()
                .expect("mutex rest last_response envenenado") = Some(res);
            in_flight_flag.store(false, Ordering::SeqCst);
            resp_rev.fetch_add(1, Ordering::Relaxed);
            layout_rev.fetch_add(1, Ordering::Relaxed);
        });
        cx.notify();
    }

    fn ensure_rest_url_submit_subscriptions(
        &mut self,
        cell_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (pending_tabs, pending_hist): (Vec<(usize, Entity<InputState>)>, Option<Entity<InputState>>) = self
            .rest_clients
            .get(&cell_id)
            .map(|st| {
                let tabs = st
                    .open_tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| tab.url_submit_subscription.is_none())
                    .map(|(idx, tab)| (idx, tab.url_input.clone()))
                    .collect();
                let hist = st
                    .history_session
                    .as_ref()
                    .filter(|s| s.url_submit_subscription.is_none())
                    .map(|s| s.url_input.clone());
                (tabs, hist)
            })
            .unwrap_or_default();

        for (idx, url_input) in pending_tabs {
            let sub = cx.subscribe_in(
                &url_input,
                window,
                move |this, _, event: &base_input::InputEvent, _, cx| {
                    if matches!(event, base_input::InputEvent::PressEnter { .. }) {
                        this.send_active_rest_request(cell_id, cx);
                    }
                },
            );
            if let Some(tab) = self
                .rest_clients
                .get_mut(&cell_id)
                .and_then(|st| st.open_tabs.get_mut(idx))
            {
                tab.url_submit_subscription = Some(sub);
            }
        }
        if let Some(hist_url) = pending_hist {
            let sub = cx.subscribe_in(
                &hist_url,
                window,
                move |this, _, event: &base_input::InputEvent, _, cx| {
                    if matches!(event, base_input::InputEvent::PressEnter { .. }) {
                        this.send_active_rest_request(cell_id, cx);
                    }
                },
            );
            if let Some(sess) = self
                .rest_clients
                .get_mut(&cell_id)
                .and_then(|st| st.history_session.as_mut())
            {
                sess.url_submit_subscription = Some(sub);
            }
        }
    }

    fn ensure_rest_variable_change_subscriptions(
        &mut self,
        cell_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending: Vec<(
            usize,
            usize,
            String,
            Option<Entity<InputState>>,
            Option<Entity<InputState>>,
        )> = self
            .rest_clients
            .get(&cell_id)
            .map(|st| {
                let mut out = Vec::new();
                for (s_idx, store) in st.variable_stores.iter().enumerate() {
                    for (v_idx, row) in store.variables.iter().enumerate() {
                        let key_opt = row
                            .key_change_subscription
                            .is_none()
                            .then(|| row.key_input.clone());
                        let val_opt = row
                            .value_change_subscription
                            .is_none()
                            .then(|| row.value_input.clone());
                        if key_opt.is_some() || val_opt.is_some() {
                            out.push((s_idx, v_idx, store.id.clone(), key_opt, val_opt));
                        }
                    }
                }
                out
            })
            .unwrap_or_default();

        for (s_idx, v_idx, store_id, key_opt, val_opt) in pending {
            if let Some(key_input) = key_opt {
                let sid = store_id.clone();
                let sub = cx.subscribe_in(
                    &key_input,
                    window,
                    move |this, _, event: &base_input::InputEvent, _, cx| {
                        if matches!(
                            event,
                            base_input::InputEvent::Change
                                | base_input::InputEvent::Blur
                                | base_input::InputEvent::PressEnter { .. }
                        ) {
                            this.persist_rest_variable_store(cell_id, &sid, cx);
                        }
                    },
                );
                if let Some(row) = self
                    .rest_clients
                    .get_mut(&cell_id)
                    .and_then(|st| st.variable_stores.get_mut(s_idx))
                    .and_then(|s| s.variables.get_mut(v_idx))
                {
                    row.key_change_subscription = Some(sub);
                }
            }
            if let Some(value_input) = val_opt {
                let sid = store_id;
                let sub = cx.subscribe_in(
                    &value_input,
                    window,
                    move |this, _, event: &base_input::InputEvent, _, cx| {
                        if matches!(
                            event,
                            base_input::InputEvent::Change
                                | base_input::InputEvent::Blur
                                | base_input::InputEvent::PressEnter { .. }
                        ) {
                            this.persist_rest_variable_store(cell_id, &sid, cx);
                        }
                    },
                );
                if let Some(row) = self
                    .rest_clients
                    .get_mut(&cell_id)
                    .and_then(|st| st.variable_stores.get_mut(s_idx))
                    .and_then(|s| s.variables.get_mut(v_idx))
                {
                    row.value_change_subscription = Some(sub);
                }
            }
        }
    }

    fn render_rest_client_body(
        &mut self,
        cell_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let is_es = self.state.locale == Locale::Es;
        if !self.rest_clients.contains_key(&cell_id) {
            let (groups, specs) = self
                .state
                .workspace_config_path
                .as_ref()
                .and_then(|cfg_path| WorkspaceConfig::load_from_file(cfg_path).ok())
                .map(|cfg| Self::flatten_rest_client_config(cfg.rest_client))
                .unwrap_or_default();
            let ws_id = self.state.workspace_id.clone();
            let storage = self.state.storage.clone();
            let (hist_records, store_records, saved_expanded_raw, saved_tabs_raw) =
                self.state.runtime.block_on(async move {
                    let history = storage
                        .list_rest_history(&ws_id, 200)
                        .await
                        .unwrap_or_default();
                    let stores = storage
                        .list_rest_variable_stores(&ws_id)
                        .await
                        .unwrap_or_default();
                    let mut store_with_vars = Vec::with_capacity(stores.len());
                    for s in stores {
                        let vars = storage
                            .list_rest_variables(&s.id)
                            .await
                            .unwrap_or_default();
                        store_with_vars.push((s, vars));
                    }
                    let expanded_key = format!("rest_expanded_groups:{ws_id}");
                    let expanded_raw = storage.get_setting(&expanded_key).await.ok().flatten();
                    let tabs_key = format!("rest_open_tabs:{ws_id}");
                    let tabs_raw = storage.get_setting(&tabs_key).await.ok().flatten();
                    (history, store_with_vars, expanded_raw, tabs_raw)
                });
            let saved_expanded_groups: Option<HashSet<String>> = saved_expanded_raw
                .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                .map(|ids| ids.into_iter().collect());
            let saved_open_tabs: Option<(Vec<String>, Option<String>)> = saved_tabs_raw
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .map(|val| {
                    let open_ids = val
                        .get("open_ids")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| item.as_str().map(ToString::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let active_id = val
                        .get("active_id")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    (open_ids, active_id)
                });
            let history_entries: Vec<RestHistoryEntry> = hist_records
                .into_iter()
                .filter_map(|rec| {
                    let request: RestRequestSpec = serde_json::from_str(&rec.request_json).ok()?;
                    let response = if let Some(resp_json) = rec.response_json {
                        serde_json::from_str(&resp_json).ok().map(Ok)
                    } else {
                        rec.error_text.map(Err)
                    };
                    Some(RestHistoryEntry {
                        id: rec.id,
                        request,
                        response,
                        status_code: rec.status_code.map(|s| s as u16),
                        elapsed_ms: rec.elapsed_ms.map(|e| e as u64),
                        executed_at: rec.executed_at,
                    })
                })
                .collect();
            let variable_stores: Vec<RestVariableStoreState> = store_records
                .into_iter()
                .map(|(s, vars)| {
                    let variables = vars
                        .into_iter()
                        .map(|v| {
                            crate::rest::RestVariableRowState::new(
                                v.id, v.key, v.value, v.enabled, window, cx,
                            )
                        })
                        .collect();
                    RestVariableStoreState {
                        id: s.id,
                        name: s.name,
                        is_active: s.is_active,
                        variables,
                    }
                })
                .collect();
            let sync_targets: Vec<(String, String)> = groups
                .iter()
                .filter_map(|g| {
                    let oa = g.openapi.as_ref()?;
                    if oa.sync && !oa.url.trim().is_empty() {
                        Some((g.id.clone(), oa.url.clone()))
                    } else {
                        None
                    }
                })
                .collect();
            self.rest_clients.insert(
                cell_id,
                RestClientState::new(
                    groups,
                    specs,
                    saved_expanded_groups,
                    saved_open_tabs,
                    history_entries,
                    variable_stores,
                    window,
                    cx,
                ),
            );
            for (root_gid, sync_url) in sync_targets {
                let (tx, rx) = tokio::sync::oneshot::channel();
                self.state.runtime.spawn(async move {
                    let res = import_openapi_from_url(&sync_url, true)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(res);
                });
                cx.spawn_in(window, async move |view, cx| {
                    if let Ok(Ok(imported)) = rx.await {
                        let _ = view.update_in(cx, |this, _, cx| {
                            let count = imported.requests.len();
                            if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                Self::apply_openapi_sync(st, &root_gid, imported);
                            }
                            this.persist_rest_state_to_workspace_config(cell_id);
                            this.persist_rest_open_tabs(cell_id);
                            this.status_message = if is_es {
                                format!("Sincronizadas {count} consultas desde OpenAPI")
                            } else {
                                format!("Synced {count} requests from OpenAPI")
                            };
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }

        self.ensure_rest_url_submit_subscriptions(cell_id, window, cx);
        self.ensure_rest_variable_change_subscriptions(cell_id, window, cx);
        if let Some(tab) = self
            .rest_clients
            .get_mut(&cell_id)
            .and_then(|st| st.current_session_mut())
        {
            tab.sync_response_editor(is_es, window, cx);
        }

        let Some(rest) = self.rest_clients.get(&cell_id) else {
            return div().into_any_element();
        };

        let sidebar_mode = rest.sidebar_mode;
        let groups_snapshot = rest.groups.clone();
        let requests_snapshot = rest.requests.clone();
        let expanded_groups = rest.expanded_groups.clone();
        let sidebar_scroll_handle = rest.sidebar_scroll_handle.clone();
        let active_tab_id = rest.active_tab_id.clone();
        let selected_tree_item = rest.selected_tree_item.clone();
        let history_snapshot = rest
            .history
            .lock()
            .expect("mutex rest history envenenado")
            .clone();
        let selected_history_id = rest.selected_history_id.clone();
        let selected_variable_store_id = rest.selected_variable_store_id.clone();
        let variable_stores_snapshot: Vec<(
            String,
            String,
            bool,
            Vec<(String, bool, Entity<InputState>, Entity<InputState>)>,
        )> = rest
            .variable_stores
            .iter()
            .map(|s| {
                let vars = s
                    .variables
                    .iter()
                    .map(|v| (v.id.clone(), v.enabled, v.key_input.clone(), v.value_input.clone()))
                    .collect();
                (s.id.clone(), s.name.clone(), s.is_active, vars)
            })
            .collect();
        let editing_snapshot = rest
            .editing_item
            .as_ref()
            .map(|e| (e.target.clone(), e.input.clone()));
        let open_tabs_snapshot: Vec<(String, HttpMethod, String)> = rest
            .open_tabs
            .iter()
            .map(|tab| {
                let label = rest
                    .requests
                    .iter()
                    .find(|r| r.id == tab.request_id)
                    .map(|r| r.name.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| {
                        if is_es {
                            "Sin título".into()
                        } else {
                            "Untitled".into()
                        }
                    });
                (tab.request_id.clone(), tab.method, label)
            })
            .collect();
        let active_session = rest.current_session().map(|tab| {
            let last_response = tab
                .last_response
                .lock()
                .expect("mutex rest last_response envenenado")
                .clone();
            (
                tab.request_id.clone(),
                tab.method,
                tab.request_tab,
                tab.in_flight.load(Ordering::Relaxed),
                tab.url_input.clone(),
                tab.headers
                    .iter()
                    .map(|h| (h.id.clone(), h.enabled, h.key_input.clone(), h.value_input.clone()))
                    .collect::<Vec<_>>(),
                tab.body_kind,
                tab.body_input.clone(),
                tab.form_fields
                    .iter()
                    .map(|f| {
                        (
                            f.id.clone(),
                            f.enabled,
                            f.is_file,
                            f.key_input.clone(),
                            f.value_input.clone(),
                        )
                    })
                    .collect::<Vec<_>>(),
                tab.binary_file_path.clone(),
                tab.response_editor.clone(),
                last_response,
            )
        });

        let hover_fg = theme.foreground;
        let hover_danger = theme.danger;

        let render_request_row = |req: &RestRequestSpec,
                                  indent_px: f32,
                                  cx: &mut Context<Self>|
         -> AnyElement {
            let is_selected = selected_tree_item.as_ref()
                == Some(&RestEditTarget::Request(req.id.clone()));
            let is_editing = matches!(
                editing_snapshot.as_ref(),
                Some((RestEditTarget::Request(id), _)) if id == &req.id
            );
            let req_id = req.id.clone();
            let req_id_del = req.id.clone();
            let req_name_del = req.name.clone();
            let req_id_edit = req.id.clone();
            let req_group_id = req.group_id.clone();
            let req_name_edit = req.name.clone();
            let req_method = req.method;
            let item_bg = if is_selected {
                theme.secondary
            } else {
                theme.transparent
            };

            let name_el: AnyElement = if is_editing {
                let edit_input = editing_snapshot.as_ref().unwrap().1.clone();
                div()
                    .flex_1()
                    .min_w_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key.as_str() == "escape" {
                            cx.stop_propagation();
                            this.cancel_rest_inline_edit(cell_id, window, cx);
                        }
                    }))
                    .child(Input::new(&edit_input).small())
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(theme.foreground)
                    .truncate()
                    .child(req.name.clone())
                    .into_any_element()
            };

            div()
                .id(ElementId::Name(format!("rest-item-{cell_id}-{req_id}").into()))
                .h_flex()
                .items_center()
                .justify_between()
                .gap_1()
                .pl(px(indent_px))
                .pr_2()
                .py_1()
                .rounded(px(4.0))
                .bg(item_bg)
                .cursor_pointer()
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if is_editing {
                        return;
                    }
                    if event.click_count() >= 2 {
                        let prev_spec = this
                            .rest_clients
                            .get_mut(&cell_id)
                            .and_then(|st| st.sync_active_tab(cx));
                        if prev_spec.is_some() {
                            this.persist_rest_state_to_workspace_config(cell_id);
                        }
                        if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                            st.open_or_focus_tab(&req_id, window, cx);
                        }
                        this.persist_rest_open_tabs(cell_id);
                        cx.notify();
                        return;
                    }
                    if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                        st.selected_tree_item = Some(RestEditTarget::Request(req_id.clone()));
                        st.selected_group_id = req_group_id.clone();
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .flex_shrink_0()
                                .text_color(theme.primary)
                                .child(req_method.as_str()),
                        )
                        .child(name_el),
                )
                .when(!is_editing, |el| {
                    el.child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_0p5()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .id(ElementId::Name(
                                        format!("rest-edit-{cell_id}-{req_id_edit}").into(),
                                    ))
                                    .p_0p5()
                                    .rounded(px(3.0))
                                    .text_color(theme.muted_foreground)
                                    .hover(move |s| s.text_color(hover_fg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.start_rest_inline_edit(
                                            cell_id,
                                            RestEditTarget::Request(req_id_edit.clone()),
                                            req_name_edit.clone(),
                                            false,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_TAG_EDIT_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.muted_foreground),
                                    ),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(
                                        format!("rest-del-{cell_id}-{req_id_del}").into(),
                                    ))
                                    .p_0p5()
                                    .rounded(px(3.0))
                                    .text_color(theme.danger)
                                    .hover(move |s| s.text_color(hover_danger))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.rest_delete_confirm = Some(RestDeleteConfirm {
                                            cell_id,
                                            target: RestEditTarget::Request(req_id_del.clone()),
                                            name: req_name_del.clone(),
                                        });
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_TRASH_CAN_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.danger),
                                    ),
                            ),
                    )
                })
                .into_any_element()
        };

        let mut sidebar_items: Vec<AnyElement> = Vec::new();
        // Stack entries: (depth, Either Group or Request) rendered in tree order.
        enum TreeEntry {
            Group(usize),
            Request(usize),
        }
        let mut stack: Vec<(usize, TreeEntry)> = Vec::new();
        for (idx, req) in requests_snapshot.iter().enumerate().rev() {
            if req.group_id.is_none() {
                stack.push((0, TreeEntry::Request(idx)));
            }
        }
        for (idx, group) in groups_snapshot.iter().enumerate().rev() {
            if group.parent_id.is_none()
                || !groups_snapshot
                    .iter()
                    .any(|g| Some(g.id.as_str()) == group.parent_id.as_deref())
            {
                stack.push((0, TreeEntry::Group(idx)));
            }
        }

        while let Some((depth, entry)) = stack.pop() {
            match entry {
                TreeEntry::Request(req_idx) => {
                    let req = &requests_snapshot[req_idx];
                    let indent_px = 8.0 + (depth as f32) * 14.0;
                    sidebar_items.push(render_request_row(req, indent_px, cx));
                }
                TreeEntry::Group(grp_idx) => {
                    let group = &groups_snapshot[grp_idx];
                    let is_expanded = expanded_groups.contains(&group.id);
                    let is_group_selected = selected_tree_item.as_ref()
                        == Some(&RestEditTarget::Group(group.id.clone()));
                    let is_editing = matches!(
                        editing_snapshot.as_ref(),
                        Some((RestEditTarget::Group(id), _)) if id == &group.id
                    );
                    let grp_id = group.id.clone();
                    let grp_id_toggle = group.id.clone();
                    let grp_id_del = group.id.clone();
                    let grp_name_del = group.name.clone();
                    let grp_id_edit = group.id.clone();
                    let grp_name_edit = group.name.clone();
                    let grp_indent_px = 8.0 + (depth as f32) * 14.0;
                    let grp_bg = if is_group_selected {
                        theme.secondary
                    } else {
                        theme.transparent
                    };

                    let name_el: AnyElement = if is_editing {
                        let edit_input = editing_snapshot.as_ref().unwrap().1.clone();
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key.as_str() == "escape" {
                                    cx.stop_propagation();
                                    this.cancel_rest_inline_edit(cell_id, window, cx);
                                }
                            }))
                            .child(Input::new(&edit_input).small())
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(group.name.clone())
                            .into_any_element()
                    };

                    sidebar_items.push(
                        div()
                            .id(ElementId::Name(format!("rest-grp-{cell_id}-{grp_id}").into()))
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .pl(px(grp_indent_px))
                            .pr_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(grp_bg)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                if is_editing {
                                    return;
                                }
                                if event.click_count() >= 2 {
                                    if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                        if st.expanded_groups.contains(&grp_id) {
                                            st.expanded_groups.remove(&grp_id);
                                        } else {
                                            st.expanded_groups.insert(grp_id.clone());
                                        }
                                        st.selected_group_id = Some(grp_id.clone());
                                        st.selected_tree_item =
                                            Some(RestEditTarget::Group(grp_id.clone()));
                                    }
                                    this.persist_rest_expanded_groups(cell_id);
                                    cx.notify();
                                    return;
                                }
                                if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                    st.selected_group_id = Some(grp_id.clone());
                                    st.selected_tree_item =
                                        Some(RestEditTarget::Group(grp_id.clone()));
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .id(ElementId::Name(
                                                format!("rest-grp-toggle-{cell_id}-{grp_id_toggle}")
                                                    .into(),
                                            ))
                                            .px_0p5()
                                            .rounded(px(3.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .hover(move |s| s.text_color(hover_fg))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(st) = this.rest_clients.get_mut(&cell_id)
                                                {
                                                    if st.expanded_groups.contains(&grp_id_toggle) {
                                                        st.expanded_groups.remove(&grp_id_toggle);
                                                    } else {
                                                        st.expanded_groups
                                                            .insert(grp_id_toggle.clone());
                                                    }
                                                }
                                                this.persist_rest_expanded_groups(cell_id);
                                                cx.notify();
                                            }))
                                            .child(if is_expanded { "▾" } else { "▸" }),
                                    )
                                    .child(
                                        svg()
                                            .path(ICON_FOLDER_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.muted_foreground),
                                    )
                                    .child(name_el),
                            )
                            .when(!is_editing, |el| {
                                el.child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap_0p5()
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .id(ElementId::Name(
                                                    format!("rest-grp-edit-{cell_id}-{grp_id_edit}")
                                                        .into(),
                                                ))
                                                .p_0p5()
                                                .rounded(px(3.0))
                                                .text_color(theme.muted_foreground)
                                                .hover(move |s| s.text_color(hover_fg))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.start_rest_inline_edit(
                                                        cell_id,
                                                        RestEditTarget::Group(grp_id_edit.clone()),
                                                        grp_name_edit.clone(),
                                                        false,
                                                        window,
                                                        cx,
                                                    );
                                                }))
                                                .child(
                                                    svg()
                                                        .path(ICON_TAG_EDIT_OUTLINE)
                                                        .size(px(14.0))
                                                        .flex_shrink_0()
                                                        .text_color(theme.muted_foreground),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id(ElementId::Name(
                                                    format!("rest-grp-del-{cell_id}-{grp_id_del}")
                                                        .into(),
                                                ))
                                                .p_0p5()
                                                .rounded(px(3.0))
                                                .text_color(theme.danger)
                                                .hover(move |s| s.text_color(hover_danger))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.rest_delete_confirm =
                                                        Some(RestDeleteConfirm {
                                                            cell_id,
                                                            target: RestEditTarget::Group(
                                                                grp_id_del.clone(),
                                                            ),
                                                            name: grp_name_del.clone(),
                                                        });
                                                    cx.notify();
                                                }))
                                                .child(
                                                    svg()
                                                        .path(ICON_TRASH_CAN_OUTLINE)
                                                        .size(px(14.0))
                                                        .flex_shrink_0()
                                                        .text_color(theme.danger),
                                                ),
                                        ),
                                )
                            })
                            .into_any_element(),
                    );

                    if is_expanded {
                        let parent_id_str = group.id.as_str();
                        for (r_idx, req) in requests_snapshot.iter().enumerate().rev() {
                            if req.group_id.as_deref() == Some(parent_id_str) {
                                stack.push((depth + 1, TreeEntry::Request(r_idx)));
                            }
                        }
                        for (c_idx, child) in groups_snapshot.iter().enumerate().rev() {
                            if child.parent_id.as_deref() == Some(parent_id_str) {
                                stack.push((depth + 1, TreeEntry::Group(c_idx)));
                            }
                        }
                    }
                }
            }
        }

        if sidebar_items.is_empty() {
            sidebar_items.push(
                div()
                    .px_2()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(if is_es {
                        "Sin consultas guardadas"
                    } else {
                        "No saved requests"
                    })
                    .into_any_element(),
            );
        }

        let hover_add_bg = theme.background;
        let any_group_expanded = !expanded_groups.is_empty();
        let sidebar_header_actions: AnyElement = match sidebar_mode {
            RestSidebarMode::Requests => div()
                .h_flex()
                .items_center()
                .gap_0p5()
                .child(
                    div()
                        .id(ElementId::Name(format!("rest-expand-toggle-{cell_id}").into()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_add_bg))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                if !st.expanded_groups.is_empty() {
                                    st.expanded_groups.clear();
                                } else {
                                    st.expanded_groups =
                                        st.groups.iter().map(|g| g.id.clone()).collect();
                                }
                            }
                            this.persist_rest_expanded_groups(cell_id);
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path(if any_group_expanded {
                                    ICON_COLLAPSE_ALL_OUTLINE
                                } else {
                                    ICON_EXPAND_ALL_OUTLINE
                                })
                                .size(px(14.0))
                                .flex_shrink_0()
                                .text_color(theme.foreground),
                        ),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("rest-import-{cell_id}").into()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_add_bg))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.rest_add_menu = None;
                                this.rest_sidebar_mode_menu = None;
                                this.rest_import_menu = Some(RestImportMenu {
                                    cell_id,
                                    position: event.position,
                                });
                                cx.notify();
                            }),
                        )
                        .child(
                            svg()
                                .path(ICON_IMPORT)
                                .size(px(14.0))
                                .flex_shrink_0()
                                .text_color(theme.foreground),
                        ),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("rest-new-{cell_id}").into()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .text_color(theme.foreground)
                        .hover(move |s| s.bg(hover_add_bg))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.rest_import_menu = None;
                                this.rest_sidebar_mode_menu = None;
                                this.rest_add_menu = Some(RestAddMenu {
                                    cell_id,
                                    position: event.position,
                                });
                                cx.notify();
                            }),
                        )
                        .child(Icon::new(IconName::Plus).size(px(14.0))),
                )
                .into_any_element(),
            RestSidebarMode::History => {
                if history_snapshot.is_empty() {
                    div().into_any_element()
                } else {
                    div()
                        .id(ElementId::Name(format!("rest-hist-clear-{cell_id}").into()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_add_bg))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let ws_id = this.state.workspace_id.clone();
                            let storage = this.state.storage.clone();
                            this.state.runtime.spawn(async move {
                                let _ = storage.clear_rest_history(&ws_id).await;
                            });
                            if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                if let Ok(mut list) = st.history.lock() {
                                    list.clear();
                                }
                                st.selected_history_id = None;
                                st.history_session = None;
                            }
                            this.status_message = if is_es {
                                "Historial REST limpiado".into()
                            } else {
                                "REST history cleared".into()
                            };
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path(ICON_TRASH_CAN_OUTLINE)
                                .size(px(14.0))
                                .flex_shrink_0()
                                .text_color(theme.danger),
                        )
                        .into_any_element()
                }
            }
            RestSidebarMode::Variables => div()
                .id(ElementId::Name(format!("rest-var-store-new-{cell_id}").into()))
                .flex()
                .items_center()
                .justify_center()
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(4.0))
                .text_color(theme.foreground)
                .hover(move |s| s.bg(hover_add_bg))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    let new_id = Uuid::new_v4().to_string();
                    if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                        st.variable_stores.push(RestVariableStoreState {
                            id: new_id.clone(),
                            name: String::new(),
                            is_active: true,
                            variables: Vec::new(),
                        });
                        st.selected_variable_store_id = Some(new_id.clone());
                    }
                    this.start_rest_inline_edit(
                        cell_id,
                        RestEditTarget::VariableStore(new_id),
                        String::new(),
                        true,
                        window,
                        cx,
                    );
                }))
                .child(Icon::new(IconName::Plus).size(px(14.0)))
                .into_any_element(),
        };

        let sidebar_body_items: Vec<AnyElement> = match sidebar_mode {
            RestSidebarMode::Requests => sidebar_items,
            RestSidebarMode::History => {
                if history_snapshot.is_empty() {
                    vec![
                        div()
                            .px_2()
                            .py_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if is_es {
                                "Sin historial"
                            } else {
                                "No history yet"
                            })
                            .into_any_element(),
                    ]
                } else {
                    history_snapshot
                        .iter()
                        .map(|entry| {
                            let is_sel =
                                selected_history_id.as_deref() == Some(entry.id.as_str());
                            let entry_clone = entry.clone();
                            let entry_id_click = entry.id.clone();
                            let status_label = match entry.status_code {
                                Some(code) => code.to_string(),
                                None => "ERR".to_string(),
                            };
                            let status_color = match entry.status_code {
                                Some(c) if c < 300 => Hsla::from(rgb(0x22c55e)),
                                Some(c) if c < 500 => theme.warning,
                                _ => theme.danger,
                            };
                            let display_name = if !entry.request.name.trim().is_empty()
                                && entry.request.name != "Untitled"
                            {
                                entry.request.name.clone()
                            } else {
                                entry.request.url.clone()
                            };
                            div()
                                .id(ElementId::Name(
                                    format!("rest-hist-{cell_id}-{entry_id_click}").into(),
                                ))
                                .v_flex()
                                .gap_0p5()
                                .px_2()
                                .py_1p5()
                                .rounded(px(4.0))
                                .bg(if is_sel {
                                    theme.secondary
                                } else {
                                    theme.transparent
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                        st.select_history_entry(&entry_clone, window, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_1()
                                        .child(
                                            div()
                                                .h_flex()
                                                .items_center()
                                                .gap_1()
                                                .min_w_0()
                                                .flex_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .flex_shrink_0()
                                                        .text_color(theme.primary)
                                                        .child(entry.request.method.as_str()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.foreground)
                                                        .truncate()
                                                        .child(display_name),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .flex_shrink_0()
                                                .text_color(status_color)
                                                .child(status_label),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(match entry.elapsed_ms {
                                            Some(ms) => format!("{} · {} ms", entry.executed_at, ms),
                                            None => entry.executed_at.clone(),
                                        }),
                                )
                                .into_any_element()
                        })
                        .collect()
                }
            }
            RestSidebarMode::Variables => {
                if variable_stores_snapshot.is_empty() {
                    vec![
                        div()
                            .px_2()
                            .py_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if is_es {
                                "Sin almacenes"
                            } else {
                                "No stores yet"
                            })
                            .into_any_element(),
                    ]
                } else {
                    variable_stores_snapshot
                        .iter()
                        .map(|(store_id, store_name, is_active, _)| {
                            let is_sel = selected_variable_store_id.as_deref()
                                == Some(store_id.as_str());
                            let is_editing = matches!(
                                editing_snapshot.as_ref(),
                                Some((RestEditTarget::VariableStore(id), _)) if id == store_id
                            );
                            let sid_sel = store_id.clone();
                            let sid_chk = store_id.clone();
                            let sid_edit = store_id.clone();
                            let sid_del = store_id.clone();
                            let sname_edit = store_name.clone();
                            let sname_del = store_name.clone();

                            let name_el: AnyElement = if is_editing {
                                let edit_input = editing_snapshot.as_ref().unwrap().1.clone();
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_key_down(cx.listener(
                                        move |this, event: &KeyDownEvent, window, cx| {
                                            if event.keystroke.key.as_str() == "escape" {
                                                cx.stop_propagation();
                                                this.cancel_rest_inline_edit(cell_id, window, cx);
                                            }
                                        },
                                    ))
                                    .child(Input::new(&edit_input).small())
                                    .into_any_element()
                            } else {
                                div()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(store_name.clone())
                                    .into_any_element()
                            };

                            div()
                                .id(ElementId::Name(
                                    format!("rest-vs-{cell_id}-{store_id}").into(),
                                ))
                                .h_flex()
                                .items_center()
                                .justify_between()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(if is_sel {
                                    theme.secondary
                                } else {
                                    theme.transparent
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if is_editing {
                                        return;
                                    }
                                    this.persist_all_rest_variable_stores(cell_id, cx);
                                    if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                        st.selected_variable_store_id = Some(sid_sel.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .min_w_0()
                                        .flex_1()
                                        .child(
                                            Checkbox::new(ElementId::Name(
                                                format!("rest-vs-chk-{cell_id}-{store_id}").into(),
                                            ))
                                            .checked(*is_active)
                                            .on_click(cx.listener(
                                                move |this, checked: &bool, _, cx| {
                                                    if let Some(store) = this
                                                        .rest_clients
                                                        .get_mut(&cell_id)
                                                        .and_then(|st| {
                                                            st.variable_stores
                                                                .iter_mut()
                                                                .find(|s| s.id == sid_chk)
                                                        })
                                                    {
                                                        store.is_active = *checked;
                                                    }
                                                    this.persist_rest_variable_store(
                                                        cell_id, &sid_chk, cx,
                                                    );
                                                    cx.notify();
                                                },
                                            )),
                                        )
                                        .child(name_el),
                                )
                                .when(!is_editing, |el| {
                                    el.child(
                                        div()
                                            .h_flex()
                                            .items_center()
                                            .gap_0p5()
                                            .flex_shrink_0()
                                            .child(
                                                div()
                                                    .id(ElementId::Name(
                                                        format!(
                                                            "rest-vs-edit-{cell_id}-{sid_edit}"
                                                        )
                                                        .into(),
                                                    ))
                                                    .p_0p5()
                                                    .rounded(px(3.0))
                                                    .hover(move |s| s.text_color(hover_fg))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.start_rest_inline_edit(
                                                                cell_id,
                                                                RestEditTarget::VariableStore(
                                                                    sid_edit.clone(),
                                                                ),
                                                                sname_edit.clone(),
                                                                false,
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(
                                                        svg()
                                                            .path(ICON_TAG_EDIT_OUTLINE)
                                                            .size(px(14.0))
                                                            .flex_shrink_0()
                                                            .text_color(theme.muted_foreground),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id(ElementId::Name(
                                                        format!("rest-vs-del-{cell_id}-{sid_del}")
                                                            .into(),
                                                    ))
                                                    .p_0p5()
                                                    .rounded(px(3.0))
                                                    .hover(move |s| s.text_color(hover_danger))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.rest_delete_confirm =
                                                                Some(RestDeleteConfirm {
                                                                    cell_id,
                                                                    target:
                                                                        RestEditTarget::VariableStore(
                                                                            sid_del.clone(),
                                                                        ),
                                                                    name: sname_del.clone(),
                                                                });
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(
                                                        svg()
                                                            .path(ICON_TRASH_CAN_OUTLINE)
                                                            .size(px(14.0))
                                                            .flex_shrink_0()
                                                            .text_color(theme.danger),
                                                    ),
                                            ),
                                    )
                                })
                                .into_any_element()
                        })
                        .collect()
                }
            }
        };

        let sidebar = div()
            .v_flex()
            .w(px(210.0))
            .min_w(px(210.0))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .p_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .child(
                        div()
                            .id(ElementId::Name(format!("rest-sidebar-mode-{cell_id}").into()))
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_add_bg))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.rest_add_menu = None;
                                    this.rest_import_menu = None;
                                    this.rest_sidebar_mode_menu = Some(RestSidebarModeMenu {
                                        cell_id,
                                        position: event.position,
                                    });
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(sidebar_mode.label(is_es)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("▾"),
                            ),
                    )
                    .child(sidebar_header_actions),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id(ElementId::Name(format!("rest-list-{cell_id}").into()))
                            .v_flex()
                            .size_full()
                            .track_scroll(&sidebar_scroll_handle)
                            .overflow_y_scroll()
                            .p_1()
                            .gap_1()
                            .children(sidebar_body_items),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&sidebar_scroll_handle)
                            .id(ElementId::Name(format!("rest-list-vbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    ),
            );

        let right_column: AnyElement = match active_session {
            None => div()
                .v_flex()
                .flex_1()
                .h_full()
                .min_w_0()
                .min_h_0()
                .items_center()
                .justify_center()
                .bg(theme.background)
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(if is_es {
                            "Selecciona una consulta o crea una con (+)"
                        } else {
                            "Select a request or create one with (+)"
                        }),
                )
                .into_any_element(),
            Some((
                _active_req_id,
                current_method,
                request_tab,
                in_flight,
                url_input,
                header_rows,
                body_kind,
                body_input,
                form_field_rows,
                binary_file_path,
                response_editor,
                last_response,
            )) => {
                let tab_elements: Vec<AnyElement> = open_tabs_snapshot
                    .iter()
                    .map(|(tab_id, tab_method, tab_label)| {
                        let is_active_tab =
                            active_tab_id.as_deref() == Some(tab_id.as_str());
                        let tab_id_click = tab_id.clone();
                        let tab_id_close = tab_id.clone();
                        let tab_bg = if is_active_tab {
                            theme.secondary
                        } else {
                            theme.transparent
                        };
                        let tab_text_color = if is_active_tab {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        };
                        let hover_bg = theme.secondary;

                        div()
                            .id(ElementId::Name(
                                format!("rest-tab-{cell_id}-{tab_id}").into(),
                            ))
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(tab_bg)
                            .text_xs()
                            .text_color(tab_text_color)
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let prev_spec = this
                                    .rest_clients
                                    .get_mut(&cell_id)
                                    .and_then(|st| st.sync_active_tab(cx));
                                if prev_spec.is_some() {
                                    this.persist_rest_state_to_workspace_config(cell_id);
                                }
                                if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                    st.open_or_focus_tab(&tab_id_click, window, cx);
                                }
                                this.persist_rest_open_tabs(cell_id);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .flex_shrink_0()
                                    .text_color(theme.primary)
                                    .child(tab_method.as_str()),
                            )
                            .child(
                                div()
                                    .max_w(px(140.0))
                                    .truncate()
                                    .child(tab_label.clone()),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(
                                        format!("rest-tab-close-{cell_id}-{tab_id_close}").into(),
                                    ))
                                    .px_1()
                                    .rounded(px(3.0))
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let synced = this
                                            .rest_clients
                                            .get_mut(&cell_id)
                                            .is_some_and(|st| st.close_tab(&tab_id_close, cx));
                                        if synced {
                                            this.persist_rest_state_to_workspace_config(cell_id);
                                        }
                                        this.persist_rest_open_tabs(cell_id);
                                        cx.notify();
                                    }))
                                    .child("×"),
                            )
                            .into_any_element()
                    })
                    .collect();

                let rest_tabs_bar = div()
                    .id(ElementId::Name(format!("rest-tabs-{cell_id}").into()))
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .overflow_x_scroll()
                    .children(tab_elements);

                let top_bar = div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .child({
                        let hover_method_bg = theme.background;
                        div()
                            .id(ElementId::Name(format!("rest-method-{cell_id}").into()))
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .px_2p5()
                            .py_1()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .hover(move |s| s.bg(hover_method_bg))
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.rest_add_menu = None;
                                    this.rest_method_menu = Some(RestMethodMenu {
                                        cell_id,
                                        position: event.position,
                                    });
                                    cx.notify();
                                }),
                            )
                            .child(current_method.as_str())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("▾"),
                            )
                    })
                    .child(div().flex_1().min_w_0().child(Input::new(&url_input)))
                    .child(
                        Button::new(ElementId::Name(format!("rest-send-{cell_id}").into()))
                            .small()
                            .primary()
                            .label(if in_flight { "..." } else { "Send" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send_active_rest_request(cell_id, cx);
                            })),
                    );

                let req_editor_panel = div()
                    .v_flex()
                    .h(px(230.0))
                    .min_h(px(160.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("rest-req-body-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .label("Body")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(tab) = this
                                                .rest_clients
                                                .get_mut(&cell_id)
                                                .and_then(|st| st.current_session_mut())
                                            {
                                                tab.request_tab = RestRequestTab::Body;
                                            }
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("rest-req-hdr-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .label("Headers")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(tab) = this
                                                .rest_clients
                                                .get_mut(&cell_id)
                                                .and_then(|st| st.current_session_mut())
                                            {
                                                tab.request_tab = RestRequestTab::Headers;
                                            }
                                            cx.notify();
                                        })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_h_0()
                            .bg(theme.background)
                            .child(match request_tab {
                                RestRequestTab::Body => {
                                    let hover_bg_sec = theme.secondary;
                                    let hover_fg_col = theme.foreground;
                                    let hover_danger_col = theme.danger;
                                    let hover_bg_main = theme.background;
                                    let body_input_fmt = body_input.clone();

                                    let body_subbar = div()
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
                                                .id(ElementId::Name(
                                                    format!("rest-body-kind-{cell_id}").into(),
                                                ))
                                                .h_flex()
                                                .items_center()
                                                .gap_1()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.background)
                                                .hover(move |s| s.bg(hover_bg_main))
                                                .text_xs()
                                                .text_color(theme.foreground)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(
                                                        move |this,
                                                              event: &MouseDownEvent,
                                                              _,
                                                              cx| {
                                                            cx.stop_propagation();
                                                            this.rest_add_menu = None;
                                                            this.rest_method_menu = None;
                                                            this.rest_header_preset_menu = None;
                                                            this.rest_body_kind_menu =
                                                                Some(RestBodyKindMenu {
                                                                    cell_id,
                                                                    position: event.position,
                                                                });
                                                            cx.notify();
                                                        },
                                                    ),
                                                )
                                                .child(body_kind.label(is_es))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child("▾"),
                                                ),
                                        )
                                        .when(
                                            matches!(
                                                body_kind,
                                                RestBodyKind::Json | RestBodyKind::Xml
                                            ),
                                            |el| {
                                                el.child(
                                                    Button::new(ElementId::Name(
                                                        format!("rest-body-fmt-{cell_id}").into(),
                                                    ))
                                                    .xsmall()
                                                    .outline()
                                                    .label(if is_es {
                                                        "Formatear"
                                                    } else {
                                                        "Format"
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            let raw = body_input_fmt
                                                                .read(cx)
                                                                .value()
                                                                .to_string();
                                                            let res = match body_kind {
                                                                RestBodyKind::Json => {
                                                                    format_json_body(&raw)
                                                                }
                                                                RestBodyKind::Xml => {
                                                                    Ok(format_xml_body(&raw))
                                                                }
                                                                _ => Ok(raw),
                                                            };
                                                            match res {
                                                                Ok(formatted) => {
                                                                    body_input_fmt.update(
                                                                        cx,
                                                                        |ed, cx| {
                                                                            ed.set_value(
                                                                                formatted, window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    );
                                                                    let updated = this
                                                                        .rest_clients
                                                                        .get_mut(&cell_id)
                                                                        .and_then(|st| {
                                                                            st.sync_active_tab(cx)
                                                                        });
                                                                    if updated.is_some() {
                                                                        this.persist_rest_state_to_workspace_config(cell_id);
                                                                    }
                                                                }
                                                                Err(err) => {
                                                                    this.status_message = format!(
                                                                        "JSON error: {err}"
                                                                    );
                                                                }
                                                            }
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                            },
                                        );

                                    let body_content: AnyElement = match body_kind {
                                        RestBodyKind::Json
                                        | RestBodyKind::Xml
                                        | RestBodyKind::PlainText => div()
                                            .flex_1()
                                            .min_h_0()
                                            .p_1()
                                            .child(Editor::new(&body_input).h_full().bordered(false))
                                            .into_any_element(),
                                        RestBodyKind::FormUrlEncoded
                                        | RestBodyKind::MultipartFormData => {
                                            let is_multipart =
                                                body_kind == RestBodyKind::MultipartFormData;
                                            let rows_el: Vec<AnyElement> =
                                                if form_field_rows.is_empty() {
                                                    vec![
                                                        div()
                                                            .id(ElementId::Name(
                                                                format!("rest-ff-empty-{cell_id}")
                                                                    .into(),
                                                            ))
                                                            .px_2()
                                                            .py_2()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .hover(move |s| {
                                                                s.text_color(hover_fg_col)
                                                            })
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    if let Some(tab) = this
                                                                        .rest_clients
                                                                        .get_mut(&cell_id)
                                                                        .and_then(|st| {
                                                                            st.active_tab_mut()
                                                                        })
                                                                    {
                                                                        tab.add_form_field_row(
                                                                            false, window, cx,
                                                                        );
                                                                    }
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(if is_es {
                                                                "+ Agregar campo"
                                                            } else {
                                                                "+ Add Field"
                                                            })
                                                            .into_any_element(),
                                                    ]
                                                } else {
                                                    form_field_rows
                                                        .iter()
                                                        .map(
                                                            |(
                                                                row_id,
                                                                enabled,
                                                                is_file,
                                                                key_input,
                                                                value_input,
                                                            )| {
                                                                let rid_chk = row_id.clone();
                                                                let rid_type = row_id.clone();
                                                                let rid_file = row_id.clone();
                                                                let rid_del = row_id.clone();
                                                                let row_enabled = *enabled;
                                                                let row_is_file = *is_file;
                                                                let file_label = value_input
                                                                    .read(cx)
                                                                    .value()
                                                                    .trim()
                                                                    .to_string();
                                                                let value_input_file =
                                                                    value_input.clone();

                                                                let value_cell: AnyElement =
                                                                    if is_multipart && row_is_file {
                                                                        div()
                                                                            .h_flex()
                                                                            .items_center()
                                                                            .gap_1()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .child(
                                                                                Button::new(
                                                                                    ElementId::Name(
                                                                                        format!(
                                                                                            "rest-ff-pick-{cell_id}-{rid_file}"
                                                                                        )
                                                                                        .into(),
                                                                                    ),
                                                                                )
                                                                                .xsmall()
                                                                                .outline()
                                                                                .label(if is_es {
                                                                                    "Archivo..."
                                                                                } else {
                                                                                    "File..."
                                                                                })
                                                                                .on_click(
                                                                                    cx.listener(
                                                                                        move |_,
                                                                                              _,
                                                                                              window,
                                                                                              cx| {
                                                                                            let vi = value_input_file.clone();
                                                                                            let rx = cx.prompt_for_paths(PathPromptOptions {
                                                                                                files: true,
                                                                                                directories: false,
                                                                                                multiple: false,
                                                                                                prompt: Some("Select file".into()),
                                                                                            });
                                                                                            cx.spawn_in(window, async move |view, cx| {
                                                                                                if let Ok(Ok(Some(paths))) = rx.await
                                                                                                    && let Some(path) = paths.into_iter().next()
                                                                                                {
                                                                                                    let path_str = path.to_string_lossy().into_owned();
                                                                                                    let _ = view.update_in(cx, |this, window, cx| {
                                                                                                        vi.update(cx, |st, cx| {
                                                                                                            st.set_value(path_str, window, cx);
                                                                                                        });
                                                                                                        let updated = this
                                                                                                            .rest_clients
                                                                                                            .get_mut(&cell_id)
                                                                                                            .and_then(|st| st.sync_active_tab(cx));
                                                                                                        if updated.is_some() {
                                                                                                            this.persist_rest_state_to_workspace_config(cell_id);
                                                                                                        }
                                                                                                        cx.notify();
                                                                                                    });
                                                                                                }
                                                                                            }).detach();
                                                                                        },
                                                                                    ),
                                                                                ),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .flex_1()
                                                                                    .min_w_0()
                                                                                    .text_xs()
                                                                                    .text_color(if file_label.is_empty() {
                                                                                        theme.muted_foreground
                                                                                    } else {
                                                                                        theme.foreground
                                                                                    })
                                                                                    .truncate()
                                                                                    .child(if file_label.is_empty() {
                                                                                        if is_es { "Sin archivo".to_string() } else { "No file".to_string() }
                                                                                    } else {
                                                                                        file_label
                                                                                    }),
                                                                            )
                                                                            .into_any_element()
                                                                    } else {
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .child(
                                                                                Input::new(
                                                                                    value_input,
                                                                                )
                                                                                .small(),
                                                                            )
                                                                            .into_any_element()
                                                                    };

                                                                div()
                                                                    .h_flex()
                                                                    .items_center()
                                                                    .gap_1p5()
                                                                    .px_2()
                                                                    .py_1()
                                                                    .border_b_1()
                                                                    .border_color(theme.border)
                                                                    .when(!row_enabled, |el| {
                                                                        el.opacity(0.55)
                                                                    })
                                                                    .child(
                                                                        Checkbox::new(
                                                                            ElementId::Name(
                                                                                format!(
                                                                                    "rest-ff-chk-{cell_id}-{row_id}"
                                                                                )
                                                                                .into(),
                                                                            ),
                                                                        )
                                                                        .checked(row_enabled)
                                                                        .on_click(cx.listener(
                                                                            move |this,
                                                                                  checked: &bool,
                                                                                  _,
                                                                                  cx| {
                                                                                let updated = if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                                                                    if let Some(row) = st.active_tab_mut().and_then(|t| t.form_fields.iter_mut().find(|r| r.id == rid_chk)) {
                                                                                        row.enabled = *checked;
                                                                                    }
                                                                                    st.sync_active_tab(cx)
                                                                                } else {
                                                                                    None
                                                                                };
                                                                                if updated.is_some() {
                                                                                    this.persist_rest_state_to_workspace_config(cell_id);
                                                                                }
                                                                                cx.notify();
                                                                            },
                                                                        )),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .w(px(150.0))
                                                                            .min_w(px(90.0))
                                                                            .child(
                                                                                Input::new(
                                                                                    key_input,
                                                                                )
                                                                                .small(),
                                                                            ),
                                                                    )
                                                                    .when(is_multipart, |el| {
                                                                        el.child(
                                                                            Button::new(
                                                                                ElementId::Name(
                                                                                    format!(
                                                                                        "rest-ff-type-{cell_id}-{rid_type}"
                                                                                    )
                                                                                    .into(),
                                                                                ),
                                                                            )
                                                                            .xsmall()
                                                                            .outline()
                                                                            .label(if row_is_file {
                                                                                if is_es { "Archivo" } else { "File" }
                                                                            } else if is_es {
                                                                                "Texto"
                                                                            } else {
                                                                                "Text"
                                                                            })
                                                                            .on_click(cx.listener(
                                                                                move |this, _, window, cx| {
                                                                                    let updated = if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                                                                        if let Some(row) = st.active_tab_mut().and_then(|t| t.form_fields.iter_mut().find(|r| r.id == rid_type)) {
                                                                                            row.is_file = !row.is_file;
                                                                                            let vi = row.value_input.clone();
                                                                                            vi.update(cx, |s, cx| {
                                                                                                s.set_value(String::new(), window, cx);
                                                                                            });
                                                                                        }
                                                                                        st.sync_active_tab(cx)
                                                                                    } else {
                                                                                        None
                                                                                    };
                                                                                    if updated.is_some() {
                                                                                        this.persist_rest_state_to_workspace_config(cell_id);
                                                                                    }
                                                                                    cx.notify();
                                                                                },
                                                                            )),
                                                                        )
                                                                    })
                                                                    .child(value_cell)
                                                                    .child(
                                                                        div()
                                                                            .id(ElementId::Name(
                                                                                format!(
                                                                                    "rest-ff-del-{cell_id}-{row_id}"
                                                                                )
                                                                                .into(),
                                                                            ))
                                                                            .px_1()
                                                                            .text_xs()
                                                                            .text_color(
                                                                                theme.muted_foreground,
                                                                            )
                                                                            .hover(move |s| {
                                                                                s.text_color(
                                                                                    hover_danger_col,
                                                                                )
                                                                            })
                                                                            .cursor_pointer()
                                                                            .on_click(cx.listener(
                                                                                move |this, _, _, cx| {
                                                                                    let updated = if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                                                                        if let Some(tab) = st.active_tab_mut() {
                                                                                            tab.remove_form_field_row(&rid_del);
                                                                                        }
                                                                                        st.sync_active_tab(cx)
                                                                                    } else {
                                                                                        None
                                                                                    };
                                                                                    if updated.is_some() {
                                                                                        this.persist_rest_state_to_workspace_config(cell_id);
                                                                                    }
                                                                                    cx.notify();
                                                                                },
                                                                            ))
                                                                            .child("×"),
                                                                    )
                                                                    .into_any_element()
                                                            },
                                                        )
                                                        .collect()
                                                };

                                            div()
                                                .v_flex()
                                                .flex_1()
                                                .min_h_0()
                                                .child(
                                                    div()
                                                        .h_flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .px_2()
                                                        .py_1()
                                                        .border_b_1()
                                                        .border_color(theme.border)
                                                        .bg(hover_bg_sec)
                                                        .child(div().w(px(18.0)).flex_shrink_0())
                                                        .child(
                                                            div()
                                                                .w(px(150.0))
                                                                .min_w(px(90.0))
                                                                .text_xs()
                                                                .font_semibold()
                                                                .text_color(theme.muted_foreground)
                                                                .child(if is_es {
                                                                    "Campo"
                                                                } else {
                                                                    "Field"
                                                                }),
                                                        )
                                                        .when(is_multipart, |el| {
                                                            el.child(
                                                                div()
                                                                    .w(px(58.0))
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .child(if is_es {
                                                                        "Tipo"
                                                                    } else {
                                                                        "Type"
                                                                    }),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_xs()
                                                                .font_semibold()
                                                                .text_color(theme.muted_foreground)
                                                                .child(if is_multipart {
                                                                    if is_es {
                                                                        "Valor / Archivo"
                                                                    } else {
                                                                        "Value / File"
                                                                    }
                                                                } else if is_es {
                                                                    "Valor"
                                                                } else {
                                                                    "Value"
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(ElementId::Name(
                                                                    format!("rest-ff-add-{cell_id}")
                                                                        .into(),
                                                                ))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .w(px(20.0))
                                                                .h(px(20.0))
                                                                .rounded(px(4.0))
                                                                .text_color(theme.foreground)
                                                                .hover(move |s| {
                                                                    s.bg(hover_bg_main)
                                                                })
                                                                .cursor_pointer()
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        if let Some(tab) = this
                                                                            .rest_clients
                                                                            .get_mut(&cell_id)
                                                                            .and_then(|st| {
                                                                                st.active_tab_mut()
                                                                            })
                                                                        {
                                                                            tab.add_form_field_row(
                                                                                false, window, cx,
                                                                            );
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    Icon::new(IconName::Plus)
                                                                        .size(px(13.0)),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .id(ElementId::Name(
                                                            format!("rest-ff-scroll-{cell_id}")
                                                                .into(),
                                                        ))
                                                        .v_flex()
                                                        .flex_1()
                                                        .min_h_0()
                                                        .overflow_y_scroll()
                                                        .children(rows_el),
                                                )
                                                .into_any_element()
                                        }
                                        RestBodyKind::Binary => {
                                            let has_file = binary_file_path
                                                .as_deref()
                                                .is_some_and(|p| !p.trim().is_empty());
                                            let file_text = binary_file_path
                                                .clone()
                                                .filter(|p| !p.trim().is_empty())
                                                .unwrap_or_else(|| {
                                                    if is_es {
                                                        "Ningún archivo seleccionado".into()
                                                    } else {
                                                        "No file selected".into()
                                                    }
                                                });
                                            div()
                                                .h_flex()
                                                .items_center()
                                                .gap_2()
                                                .p_3()
                                                .child(
                                                    Button::new(ElementId::Name(
                                                        format!("rest-bin-pick-{cell_id}").into(),
                                                    ))
                                                    .small()
                                                    .outline()
                                                    .label(if is_es {
                                                        "Elegir archivo..."
                                                    } else {
                                                        "Choose file..."
                                                    })
                                                    .on_click(cx.listener(
                                                        move |_, _, window, cx| {
                                                            let rx = cx.prompt_for_paths(
                                                                PathPromptOptions {
                                                                    files: true,
                                                                    directories: false,
                                                                    multiple: false,
                                                                    prompt: Some(
                                                                        "Select file".into(),
                                                                    ),
                                                                },
                                                            );
                                                            cx.spawn_in(
                                                                window,
                                                                async move |view, cx| {
                                                                    if let Ok(Ok(Some(paths))) =
                                                                        rx.await
                                                                        && let Some(path) = paths
                                                                            .into_iter()
                                                                            .next()
                                                                    {
                                                                        let path_str = path
                                                                            .to_string_lossy()
                                                                            .into_owned();
                                                                        let _ = view.update_in(
                                                                            cx,
                                                                            |this, _, cx| {
                                                                                let updated = if let Some(st) = this.rest_clients.get_mut(&cell_id) {
                                                                                    if let Some(tab) = st.active_tab_mut() {
                                                                                        tab.binary_file_path = Some(path_str);
                                                                                    }
                                                                                    st.sync_active_tab(cx)
                                                                                } else {
                                                                                    None
                                                                                };
                                                                                if updated.is_some() {
                                                                                    this.persist_rest_state_to_workspace_config(cell_id);
                                                                                }
                                                                                cx.notify();
                                                                            },
                                                                        );
                                                                    }
                                                                },
                                                            )
                                                            .detach();
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .text_color(if has_file {
                                                            theme.foreground
                                                        } else {
                                                            theme.muted_foreground
                                                        })
                                                        .truncate()
                                                        .child(file_text),
                                                )
                                                .when(has_file, |el| {
                                                    el.child(
                                                        div()
                                                            .id(ElementId::Name(
                                                                format!("rest-bin-clr-{cell_id}")
                                                                    .into(),
                                                            ))
                                                            .px_1()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .hover(move |s| {
                                                                s.text_color(hover_danger_col)
                                                            })
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    let updated = if let Some(st) =
                                                                        this.rest_clients
                                                                            .get_mut(&cell_id)
                                                                    {
                                                                        if let Some(tab) =
                                                                            st.active_tab_mut()
                                                                        {
                                                                            tab.binary_file_path =
                                                                                None;
                                                                        }
                                                                        st.sync_active_tab(cx)
                                                                    } else {
                                                                        None
                                                                    };
                                                                    if updated.is_some() {
                                                                        this.persist_rest_state_to_workspace_config(cell_id);
                                                                    }
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("×"),
                                                    )
                                                })
                                                .into_any_element()
                                        }
                                    };

                                    div()
                                        .v_flex()
                                        .size_full()
                                        .min_h_0()
                                        .child(body_subbar)
                                        .child(body_content)
                                        .into_any_element()
                                }
                                RestRequestTab::Headers => {
                                    let hover_row_bg = theme.secondary;
                                    let hover_fg = theme.foreground;
                                    let hover_danger = theme.danger;
                                    let hover_add_hdr_bg = theme.background;
                                    let rows_elements: Vec<AnyElement> = if header_rows.is_empty() {
                                        vec![
                                            div()
                                                .id(ElementId::Name(
                                                    format!("rest-hdr-empty-{cell_id}").into(),
                                                ))
                                                .px_2()
                                                .py_2()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .hover(move |s| s.text_color(hover_fg))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if let Some(tab) = this
                                                        .rest_clients
                                                        .get_mut(&cell_id)
                                                        .and_then(|st| st.active_tab_mut())
                                                    {
                                                        tab.add_header_row(window, cx);
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(if is_es {
                                                    "+ Agregar header"
                                                } else {
                                                    "+ Add Header"
                                                })
                                                .into_any_element(),
                                        ]
                                    } else {
                                        header_rows
                                            .iter()
                                            .map(|(row_id, enabled, key_input, value_input)| {
                                                let row_id_toggle = row_id.clone();
                                                let row_id_preset = row_id.clone();
                                                let row_id_del = row_id.clone();
                                                let row_enabled = *enabled;

                                                div()
                                                    .h_flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .px_2()
                                                    .py_1()
                                                    .border_b_1()
                                                    .border_color(theme.border)
                                                    .when(!row_enabled, |el| el.opacity(0.55))
                                                    .child(
                                                        Checkbox::new(ElementId::Name(
                                                            format!(
                                                                "rest-hdr-chk-{cell_id}-{row_id}"
                                                            )
                                                            .into(),
                                                        ))
                                                        .checked(row_enabled)
                                                        .on_click(cx.listener(
                                                            move |this, checked: &bool, _, cx| {
                                                                let updated = if let Some(st) = this
                                                                    .rest_clients
                                                                    .get_mut(&cell_id)
                                                                {
                                                                    if let Some(row) = st
                                                                        .active_tab_mut()
                                                                        .and_then(|t| {
                                                                            t.headers
                                                                                .iter_mut()
                                                                                .find(|r| {
                                                                                    r.id == row_id_toggle
                                                                                })
                                                                        })
                                                                    {
                                                                        row.enabled = *checked;
                                                                    }
                                                                    st.sync_active_tab(cx)
                                                                } else {
                                                                    None
                                                                };
                                                                if updated.is_some() {
                                                                    this.persist_rest_state_to_workspace_config(
                                                                        cell_id,
                                                                    );
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                    .child(
                                                        div()
                                                            .h_flex()
                                                            .items_center()
                                                            .gap_0p5()
                                                            .w(px(180.0))
                                                            .min_w(px(120.0))
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .child(
                                                                        Input::new(key_input)
                                                                            .small(),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(ElementId::Name(
                                                                        format!(
                                                                            "rest-hdr-pick-{cell_id}-{row_id}"
                                                                        )
                                                                        .into(),
                                                                    ))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .w(px(18.0))
                                                                    .h(px(22.0))
                                                                    .rounded(px(3.0))
                                                                    .text_xs()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .hover(move |s| {
                                                                        s.bg(hover_row_bg)
                                                                    })
                                                                    .cursor_pointer()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        cx.listener(
                                                                            move |this,
                                                                                  event: &MouseDownEvent,
                                                                                  _,
                                                                                  cx| {
                                                                                cx.stop_propagation();
                                                                                this.rest_add_menu =
                                                                                    None;
                                                                                this.rest_method_menu =
                                                                                    None;
                                                                                this.rest_header_preset_menu =
                                                                                    Some(
                                                                                        RestHeaderPresetMenu {
                                                                                            cell_id,
                                                                                            row_id: row_id_preset.clone(),
                                                                                            position: event.position,
                                                                                        },
                                                                                    );
                                                                                cx.notify();
                                                                            },
                                                                        ),
                                                                    )
                                                                    .child("▾"),
                                                            ),
                                                    )
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Input::new(value_input).small(),
                                                        ),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(ElementId::Name(
                                                                format!(
                                                                    "rest-hdr-del-{cell_id}-{row_id}"
                                                                )
                                                                .into(),
                                                            ))
                                                            .px_1()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .hover(move |s| {
                                                                s.text_color(hover_danger)
                                                            })
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    let updated =
                                                                        if let Some(st) = this
                                                                            .rest_clients
                                                                            .get_mut(&cell_id)
                                                                        {
                                                                            if let Some(tab) =
                                                                                st.active_tab_mut()
                                                                            {
                                                                                tab.remove_header_row(
                                                                                    &row_id_del,
                                                                                );
                                                                            }
                                                                            st.sync_active_tab(cx)
                                                                        } else {
                                                                            None
                                                                        };
                                                                    if updated.is_some() {
                                                                        this.persist_rest_state_to_workspace_config(
                                                                            cell_id,
                                                                        );
                                                                    }
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("×"),
                                                    )
                                                    .into_any_element()
                                            })
                                            .collect()
                                    };

                                    div()
                                        .v_flex()
                                        .size_full()
                                        .min_h_0()
                                        .child(
                                            div()
                                                .h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .px_2()
                                                .py_1()
                                                .border_b_1()
                                                .border_color(theme.border)
                                                .bg(theme.secondary)
                                                .child(div().w(px(18.0)).flex_shrink_0())
                                                .child(
                                                    div()
                                                        .w(px(180.0))
                                                        .min_w(px(120.0))
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(theme.muted_foreground)
                                                        .child("Header Name"),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(theme.muted_foreground)
                                                        .child("Header Value"),
                                                )
                                                .child(
                                                    div()
                                                        .id(ElementId::Name(
                                                            format!("rest-hdr-add-{cell_id}")
                                                                .into(),
                                                        ))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .w(px(20.0))
                                                        .h(px(20.0))
                                                        .rounded(px(4.0))
                                                        .text_color(theme.foreground)
                                                        .hover(move |s| s.bg(hover_add_hdr_bg))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if let Some(tab) = this
                                                                    .rest_clients
                                                                    .get_mut(&cell_id)
                                                                    .and_then(|st| {
                                                                        st.active_tab_mut()
                                                                    })
                                                                {
                                                                    tab.add_header_row(window, cx);
                                                                }
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(Icon::new(IconName::Plus).size(px(13.0))),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id(ElementId::Name(
                                                    format!("rest-hdr-scroll-{cell_id}").into(),
                                                ))
                                                .v_flex()
                                                .flex_1()
                                                .min_h_0()
                                                .overflow_y_scroll()
                                                .children(rows_elements),
                                        )
                                        .into_any_element()
                                }
                            }),
                    );

                let (status_badge, status_color) = match &last_response {
                    None => ("Ready".to_string(), theme.muted_foreground),
                    Some(Err(_)) => ("ERROR".to_string(), theme.danger),
                    Some(Ok(resp)) => {
                        let badge = format!(
                            "{} {} · {} ms · {} B",
                            resp.status, resp.status_text, resp.elapsed_ms, resp.size_bytes
                        );
                        let color = if resp.status < 300 {
                            Hsla::from(rgb(0x22c55e))
                        } else if resp.status < 500 {
                            theme.warning
                        } else {
                            theme.danger
                        };
                        (badge, color)
                    }
                };
                let response_editor_copy = response_editor.clone();

                let response_panel = div()
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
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
                                    .gap_1()
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("rest-resp-body-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .label("Response Body")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(tab) = this
                                                .rest_clients
                                                .get_mut(&cell_id)
                                                .and_then(|st| st.current_session_mut())
                                            {
                                                tab.response_tab = RestResponseTab::Body;
                                            }
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("rest-resp-hdr-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .label("Response Headers")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(tab) = this
                                                .rest_clients
                                                .get_mut(&cell_id)
                                                .and_then(|st| st.current_session_mut())
                                            {
                                                tab.response_tab = RestResponseTab::Headers;
                                            }
                                            cx.notify();
                                        })),
                                    ),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("rest-resp-copy-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .outline()
                                        .label(if is_es { "Copiar" } else { "Copy" })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let text = response_editor_copy
                                                .read(cx)
                                                .value()
                                                .to_string();
                                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                                            this.status_message = if is_es {
                                                "Respuesta copiada al portapapeles".into()
                                            } else {
                                                "Response copied to clipboard".into()
                                            };
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(status_color)
                                            .child(status_badge),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p_1()
                            .bg(theme.background)
                            .child(Editor::new(&response_editor).h_full().bordered(false)),
                    );

                div()
                    .v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .when(sidebar_mode == RestSidebarMode::Requests, |el| {
                        el.child(rest_tabs_bar)
                    })
                    .child(top_bar)
                    .child(req_editor_panel)
                    .child(response_panel)
                    .into_any_element()
            }
        };

        let right_column: AnyElement = if sidebar_mode == RestSidebarMode::Variables {
            let selected_store = selected_variable_store_id
                .as_deref()
                .and_then(|sid| variable_stores_snapshot.iter().find(|(id, _, _, _)| id == sid));
            match selected_store {
                None => div()
                    .v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .bg(theme.background)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if is_es {
                                "Selecciona o crea un almacén de variables con (+)"
                            } else {
                                "Select or create a variable store with (+)"
                            }),
                    )
                    .into_any_element(),
                Some((store_id, store_name, _, var_rows)) => {
                    let sid_add = store_id.clone();
                    let sid_empty = store_id.clone();
                    let hover_bg_main = theme.background;
                    let var_row_els: Vec<AnyElement> = if var_rows.is_empty() {
                        vec![
                            div()
                                .id(ElementId::Name(
                                    format!("rest-var-empty-{cell_id}-{sid_empty}").into(),
                                ))
                                .px_2()
                                .py_2()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .hover(move |s| s.text_color(hover_fg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(store) = this
                                        .rest_clients
                                        .get_mut(&cell_id)
                                        .and_then(|st| {
                                            st.variable_stores
                                                .iter_mut()
                                                .find(|s| s.id == sid_empty)
                                        })
                                    {
                                        store.add_variable_row(window, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(if is_es {
                                    "+ Agregar variable"
                                } else {
                                    "+ Add variable"
                                })
                                .into_any_element(),
                        ]
                    } else {
                        var_rows
                            .iter()
                            .map(|(vid, enabled, key_input, value_input)| {
                                let sid_chk = store_id.clone();
                                let sid_del = store_id.clone();
                                let vid_chk = vid.clone();
                                let vid_del = vid.clone();
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .px_2()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .when(!*enabled, |el| el.opacity(0.55))
                                    .child(
                                        Checkbox::new(ElementId::Name(
                                            format!("rest-var-chk-{cell_id}-{vid}").into(),
                                        ))
                                        .checked(*enabled)
                                        .on_click(cx.listener(
                                            move |this, checked: &bool, _, cx| {
                                                if let Some(row) = this
                                                    .rest_clients
                                                    .get_mut(&cell_id)
                                                    .and_then(|st| {
                                                        st.variable_stores
                                                            .iter_mut()
                                                            .find(|s| s.id == sid_chk)
                                                    })
                                                    .and_then(|s| {
                                                        s.variables
                                                            .iter_mut()
                                                            .find(|r| r.id == vid_chk)
                                                    })
                                                {
                                                    row.enabled = *checked;
                                                }
                                                this.persist_rest_variable_store(
                                                    cell_id, &sid_chk, cx,
                                                );
                                                cx.notify();
                                            },
                                        )),
                                    )
                                    .child(
                                        div()
                                            .w(px(200.0))
                                            .min_w(px(120.0))
                                            .child(Input::new(key_input).small()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(value_input).small()),
                                    )
                                    .child(
                                        div()
                                            .id(ElementId::Name(
                                                format!("rest-var-del-{cell_id}-{vid}").into(),
                                            ))
                                            .px_1()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .hover(move |s| s.text_color(hover_danger))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(store) = this
                                                    .rest_clients
                                                    .get_mut(&cell_id)
                                                    .and_then(|st| {
                                                        st.variable_stores
                                                            .iter_mut()
                                                            .find(|s| s.id == sid_del)
                                                    })
                                                {
                                                    store.remove_variable_row(&vid_del);
                                                }
                                                this.persist_rest_variable_store(
                                                    cell_id, &sid_del, cx,
                                                );
                                                cx.notify();
                                            }))
                                            .child("×"),
                                    )
                                    .into_any_element()
                            })
                            .collect()
                    };

                    div()
                        .v_flex()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .min_h_0()
                        .bg(theme.background)
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .justify_between()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(theme.border)
                                .bg(theme.secondary)
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground)
                                        .child(store_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("{key}"),
                                ),
                        )
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_1()
                                .border_b_1()
                                .border_color(theme.border)
                                .bg(theme.secondary)
                                .child(div().w(px(18.0)).flex_shrink_0())
                                .child(
                                    div()
                                        .w(px(200.0))
                                        .min_w(px(120.0))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.muted_foreground)
                                        .child(if is_es { "Clave" } else { "Key" }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.muted_foreground)
                                        .child(if is_es { "Valor" } else { "Value" }),
                                )
                                .child(
                                    div()
                                        .id(ElementId::Name(
                                            format!("rest-var-add-{cell_id}").into(),
                                        ))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .rounded(px(4.0))
                                        .text_color(theme.foreground)
                                        .hover(move |s| s.bg(hover_bg_main))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(store) = this
                                                .rest_clients
                                                .get_mut(&cell_id)
                                                .and_then(|st| {
                                                    st.variable_stores
                                                        .iter_mut()
                                                        .find(|s| s.id == sid_add)
                                                })
                                            {
                                                store.add_variable_row(window, cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child(Icon::new(IconName::Plus).size(px(13.0))),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(format!("rest-var-scroll-{cell_id}").into()))
                                .v_flex()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(var_row_els),
                        )
                        .into_any_element()
                }
            }
        } else {
            right_column
        };

        div()
            .h_flex()
            .items_stretch()
            .flex_1()
            .size_full()
            .min_h_0()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| {
                this.active_cell_id = Some(cell_id);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.secondary(cx)
                    && !event.keystroke.modifiers.shift
                    && !event.keystroke.modifiers.alt
                    && event.keystroke.key.eq_ignore_ascii_case("r")
                {
                    cx.stop_propagation();
                    this.send_active_rest_request(cell_id, cx);
                }
            }))
            .child(sidebar)
            .child(right_column)
            .into_any_element()
    }

    fn render_cdp_panel_body(
        &mut self,
        cell_id: Uuid,
        initial_url: String,
        debug_port: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.cdp_panels.contains_key(&cell_id) {
            self.cdp_panels
                .insert(cell_id, CdpPanelState::new(&initial_url, window, cx));
        }

        let Some(panel) = self.cdp_panels.get(&cell_id) else {
            return div().into_any_element();
        };
        let active_tab = panel.active_tab;
        let url_input = panel.url_input.clone();
        let eval_input = panel.eval_input.clone();
        let url_for_launch = url_input.clone();
        let url_for_go = url_input.clone();
        let eval_for_run = eval_input.clone();

        let snap = self.state.cdp.snapshot();
        let conn_color = if snap.connected {
            Hsla::from(rgb(0x22c55e))
        } else {
            theme.muted_foreground
        };

        let top_bar = div()
            .h_flex()
            .items_center()
            .gap_1()
            .p_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(conn_color)
                    .child(format!("● CDP :{debug_port}")),
            )
            .child(
                Button::new(ElementId::Name(format!("cdp-launch-{cell_id}").into()))
                    .xsmall()
                    .outline()
                    .label("Launch")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let target_url = url_for_launch.read(cx).value().to_string();
                        match this.state.cdp.launch_browser(&target_url) {
                            Ok(pid) => {
                                this.status_message = format!("Chromium lanzado (PID {pid})");
                            }
                            Err(err) => {
                                this.state.cdp.set_error(err.to_string());
                                this.status_message = format!("Error CDP: {err}");
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new(ElementId::Name(format!("cdp-conn-{cell_id}").into()))
                    .xsmall()
                    .primary()
                    .label(if snap.connected { "Disconnect" } else { "Connect" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let cdp = Arc::clone(&this.state.cdp);
                        if snap.connected {
                            cdp.disconnect();
                            this.status_message = "CDP desconectado".into();
                        } else {
                            this.status_message = format!("Conectando CDP :{debug_port}...");
                            this.state.runtime.spawn(async move {
                                if let Err(err) = cdp.connect().await {
                                    cdp.set_error(err.to_string());
                                }
                            });
                        }
                        cx.notify();
                    })),
            )
            .child(div().flex_1().min_w_0().child(Input::new(&url_input)))
            .child(
                Button::new(ElementId::Name(format!("cdp-go-{cell_id}").into()))
                    .xsmall()
                    .outline()
                    .label("Go")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let url = url_for_go.read(cx).value().to_string();
                        let cdp = Arc::clone(&this.state.cdp);
                        this.state.runtime.spawn(async move {
                            if let Err(err) = cdp.navigate(&url).await {
                                cdp.set_error(err.to_string());
                            }
                        });
                    })),
            )
            .child(
                Button::new(ElementId::Name(format!("cdp-reload-{cell_id}").into()))
                    .xsmall()
                    .outline()
                    .label("↻")
                    .on_click(cx.listener(move |this, _, _, _| {
                        let cdp = Arc::clone(&this.state.cdp);
                        this.state.runtime.spawn(async move {
                            if let Err(err) = cdp.reload().await {
                                cdp.set_error(err.to_string());
                            }
                        });
                    })),
            );

        let subtabs_bar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("cdp-tab-ctrl-{cell_id}").into()))
                            .xsmall()
                            .label("Control / JS")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.cdp_panels.get_mut(&cell_id) {
                                    p.active_tab = CdpPanelTab::Control;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("cdp-tab-net-{cell_id}").into()))
                            .xsmall()
                            .label(format!("Red ({})", snap.network_entries.len()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.cdp_panels.get_mut(&cell_id) {
                                    p.active_tab = CdpPanelTab::Network;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("cdp-tab-con-{cell_id}").into()))
                            .xsmall()
                            .label(format!("Consola ({})", snap.console_logs.len()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.cdp_panels.get_mut(&cell_id) {
                                    p.active_tab = CdpPanelTab::Console;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Button::new(ElementId::Name(format!("cdp-clear-{cell_id}").into()))
                    .xsmall()
                    .ghost()
                    .label("Clear")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match active_tab {
                            CdpPanelTab::Network => this.state.cdp.clear_network(),
                            CdpPanelTab::Console => this.state.cdp.clear_console(),
                            CdpPanelTab::Control => {
                                this.state.cdp.clear_console();
                                this.state.cdp.clear_network();
                            }
                        }
                        cx.notify();
                    })),
            );

        let content: AnyElement = match active_tab {
            CdpPanelTab::Control => {
                let eval_output = snap
                    .last_error
                    .clone()
                    .or(snap.last_eval_output.clone())
                    .unwrap_or_else(|| {
                        "Ejecuta una expresión JS (ej. `document.title`) tras conectar con Chromium."
                            .to_string()
                    });
                div()
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .gap_2()
                    .bg(theme.background)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "Target: {} ({})",
                                if snap.target_title.is_empty() {
                                    "sin sesión"
                                } else {
                                    &snap.target_title
                                },
                                snap.target_url
                            )),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Input::new(&eval_input)))
                            .child(
                                Button::new(ElementId::Name(format!("cdp-eval-{cell_id}").into()))
                                    .small()
                                    .primary()
                                    .label("Eval")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let expr = eval_for_run.read(cx).value().to_string();
                                        let cdp = Arc::clone(&this.state.cdp);
                                        this.state.runtime.spawn(async move {
                                            if let Err(err) = cdp.eval_js(&expr).await {
                                                cdp.set_error(err.to_string());
                                            }
                                        });
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p_2()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(rgb(0x111318))
                            .text_xs()
                            .text_color(rgb(0xe5e7eb))
                            .child(eval_output),
                    )
                    .into_any_element()
            }
            CdpPanelTab::Network => {
                let rows: Vec<AnyElement> = snap
                    .network_entries
                    .iter()
                    .rev()
                    .map(|entry| {
                        let status_label = entry
                            .failed_reason
                            .clone()
                            .or_else(|| entry.status.map(|s| s.to_string()))
                            .unwrap_or_else(|| "...".into());
                        let status_color = match entry.status {
                            Some(s) if s < 300 => Hsla::from(rgb(0x22c55e)),
                            Some(s) if s < 500 => theme.warning,
                            Some(_) => theme.danger,
                            None if entry.failed_reason.is_some() => theme.danger,
                            None => theme.muted_foreground,
                        };
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .text_xs()
                            .child(
                                div()
                                    .w(px(52.0))
                                    .font_semibold()
                                    .text_color(theme.primary)
                                    .child(entry.method.clone()),
                            )
                            .child(
                                div()
                                    .w(px(64.0))
                                    .font_semibold()
                                    .text_color(status_color)
                                    .child(status_label),
                            )
                            .child(
                                div()
                                    .w(px(72.0))
                                    .text_color(theme.muted_foreground)
                                    .child(entry.resource_type.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme.foreground)
                                    .child(entry.url.clone()),
                            )
                            .into_any_element()
                    })
                    .collect();
                div()
                    .id(ElementId::Name(format!("cdp-net-scroll-{cell_id}").into()))
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(theme.background)
                    .children(rows)
                    .into_any_element()
            }
            CdpPanelTab::Console => {
                let rows: Vec<AnyElement> = snap
                    .console_logs
                    .iter()
                    .rev()
                    .map(|entry| {
                        let lvl_color = match entry.level.as_str() {
                            "error" => theme.danger,
                            "warning" | "warn" => theme.warning,
                            _ => Hsla::from(rgb(0x60a5fa)),
                        };
                        div()
                            .h_flex()
                            .items_start()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .text_xs()
                            .child(
                                div()
                                    .w(px(58.0))
                                    .font_semibold()
                                    .text_color(lvl_color)
                                    .child(entry.level.to_ascii_uppercase()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(rgb(0xe5e7eb))
                                    .child(entry.text.clone()),
                            )
                            .into_any_element()
                    })
                    .collect();
                div()
                    .id(ElementId::Name(format!("cdp-con-scroll-{cell_id}").into()))
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(rgb(0x111318))
                    .children(rows)
                    .into_any_element()
            }
        };

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(top_bar)
            .child(subtabs_bar)
            .child(content)
            .into_any_element()
    }

    fn render_git_visual_body(
        &mut self,
        cell_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.git_panels.contains_key(&cell_id) {
            self.git_panels
                .insert(cell_id, GitPanelState::new(window, cx));
        }

        let workspace_folders = self
            .state
            .workspace_folders
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let mut repos: Vec<(String, PathBuf, forja_tools::GitRepoSnapshot)> = workspace_folders
            .iter()
            .filter_map(|(label, path)| {
                inspect_repo(path, 40)
                    .ok()
                    .map(|snap| (label.clone(), path.clone(), snap))
            })
            .collect();
        if repos.is_empty()
            && let Ok(snap) = inspect_repo(&self.state.workspace_root, 40)
        {
            repos.push((
                self.state.workspace_name.clone(),
                self.state.workspace_root.clone(),
                snap,
            ));
        }

        let is_es = self.state.locale == Locale::Es;
        let build_col1_header = |count: usize, cx: &mut Context<Self>| -> AnyElement {
            let title = if is_es {
                format!("Repositorios ({count})")
            } else {
                format!("Repositories ({count})")
            };
            let add_btn_group: SharedString = format!("git-add-repo-btn-{cell_id}").into();
            let hover_btn_bg = theme.secondary;
            let hover_btn_color = theme.foreground;
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .gap_1()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .id(ElementId::Name(add_btn_group.clone()))
                        .group(add_btn_group.clone())
                        .px_1()
                        .py_0p5()
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_btn_bg))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.git_repo_menu = Some(GitRepoMenu {
                                    cell_id,
                                    position: event.position,
                                });
                                cx.notify();
                            }),
                        )
                        .child(
                            svg()
                                .path(ICON_FOLDER_PLUS_OUTLINE)
                                .size(px(15.0))
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .group_hover(add_btn_group, move |s| {
                                    s.text_color(hover_btn_color)
                                }),
                        ),
                )
                .into_any_element()
        };

        if repos.is_empty() {
            let empty_err = self
                .git_panels
                .get(&cell_id)
                .and_then(|p| p.last_error.clone());
            let empty_msg = if is_es {
                "No se encontraron repositorios Git en las carpetas del workspace."
            } else {
                "No Git repositories found in the workspace folders."
            };
            let header = build_col1_header(0, cx);
            return div()
                .h_flex()
                .flex_1()
                .size_full()
                .min_h_0()
                .child(
                    div()
                        .v_flex()
                        .w(px(210.0))
                        .min_w(px(170.0))
                        .flex_shrink_0()
                        .h_full()
                        .border_r_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .child(header),
                )
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .size_full()
                        .p_4()
                        .gap_2()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(empty_msg)
                        .when_some(empty_err, |el, err| {
                            el.child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_3()
                                    .py_2()
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(theme.danger)
                                    .bg(theme.secondary)
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(err)
                                    .child(
                                        div()
                                            .id(ElementId::Name(
                                                format!("git-empty-err-close-{cell_id}").into(),
                                            ))
                                            .cursor_pointer()
                                            .px_1()
                                            .text_color(theme.muted_foreground)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                    p.last_error = None;
                                                }
                                                cx.notify();
                                            }))
                                            .child("✕"),
                                    ),
                            )
                        }),
                )
                .into_any_element();
        }

        let active_idx = {
            let sel_path = self
                .git_panels
                .get(&cell_id)
                .and_then(|p| p.selected_repo_path.as_ref());
            sel_path
                .and_then(|p| repos.iter().position(|(_, rp, _)| rp == p))
                .unwrap_or(0)
        };
        let (_, active_repo_path, snap) = repos[active_idx].clone();

        let active_commit_id_pre = self
            .git_panels
            .get(&cell_id)
            .and_then(|p| p.selected_commit_id.clone());
        let commit_changed_files = active_commit_id_pre
            .as_deref()
            .and_then(|oid| commit_files(&active_repo_path, oid).ok())
            .unwrap_or_default();

        if let Some(panel) = self.git_panels.get_mut(&cell_id) {
            if panel.selected_repo_path.as_ref() != Some(&active_repo_path) {
                panel.selected_repo_path = Some(active_repo_path.clone());
            }
            if panel.selected_file.is_none() {
                if active_commit_id_pre.is_some() {
                    if let Some(first) = commit_changed_files.first() {
                        panel.selected_file = Some((first.path.clone(), false));
                    }
                } else if let Some(first) = snap.staged.first() {
                    panel.selected_file = Some((first.path.clone(), true));
                } else if let Some(first) = snap.unstaged.first() {
                    panel.selected_file = Some((first.path.clone(), false));
                }
            }
        }

        let Some(panel) = self.git_panels.get(&cell_id) else {
            return div().into_any_element();
        };
        let selected_commit_id = panel.selected_commit_id.clone();
        let selected_file = panel.selected_file.clone();
        let creating_branch_repo = panel.creating_branch_repo.clone();
        let branch_input = panel.branch_input.clone();
        let commit_input = panel.commit_input.clone();
        let commit_for_btn = commit_input.clone();
        let commit_for_squash = commit_input.clone();
        let last_error = panel.last_error.clone();
        let board_scroll = panel.board_scroll.clone();
        let repos_scroll = panel.repos_scroll.clone();
        let commits_scroll = panel.commits_scroll.clone();
        let files_scroll = panel.files_scroll.clone();
        let diff_scroll = panel.diff_scroll.clone();
        let repo_for_commit = active_repo_path.clone();

        // Columna 1: Repositorios y sus ramas debajo
        let mut repo_tree_items: Vec<AnyElement> = Vec::new();
        for (r_idx, (r_label, r_path, r_snap)) in repos.iter().enumerate() {
            let is_active_repo = r_idx == active_idx;
            let r_path_click = r_path.clone();
            repo_tree_items.push(
                div()
                    .id(ElementId::Name(format!("git-repo-{cell_id}-{r_idx}").into()))
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(if is_active_repo {
                        theme.secondary
                    } else {
                        theme.transparent
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.git_panels.get_mut(&cell_id) {
                            p.selected_repo_path = Some(r_path_click.clone());
                            p.selected_commit_id = None;
                            p.selected_file = None;
                            p.last_error = None;
                        }
                        cx.notify();
                    }))
                    .child({
                        let repo_color = if is_active_repo {
                            theme.primary
                        } else {
                            theme.foreground
                        };
                        div()
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .min_w_0()
                            .child(
                                svg()
                                    .path(ICON_FOLDER_OUTLINE)
                                    .size(px(14.0))
                                    .flex_shrink_0()
                                    .text_color(repo_color),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(repo_color)
                                    .truncate()
                                    .child(r_label.clone()),
                            )
                    })
                    .into_any_element(),
            );

            let hover_action_color = theme.primary;
            let hover_action_bg = theme.secondary;
            let r_path_new_br = r_path.clone();
            let r_path_pull = r_path.clone();
            let r_path_push = r_path.clone();
            let r_label_pull = r_label.clone();
            let r_label_push = r_label.clone();
            let branch_input_toggle = branch_input.clone();

            repo_tree_items.push(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .pl_4()
                    .pr_2()
                    .py_0p5()
                    .child({
                        let new_br_group: SharedString =
                            format!("git-repo-new-branch-{cell_id}-{r_idx}").into();
                        div()
                            .id(ElementId::Name(new_br_group.clone()))
                            .group(new_br_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_action_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                    p.selected_repo_path = Some(r_path_new_br.clone());
                                    if p.creating_branch_repo.as_ref() == Some(&r_path_new_br) {
                                        p.creating_branch_repo = None;
                                    } else {
                                        p.creating_branch_repo = Some(r_path_new_br.clone());
                                        branch_input_toggle.update(cx, |st, cx| {
                                            st.set_value("", window, cx);
                                        });
                                    }
                                    p.last_error = None;
                                }
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path(ICON_SOURCE_BRANCH_PLUS)
                                    .size(px(14.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(new_br_group, move |s| {
                                        s.text_color(hover_action_color)
                                    }),
                            )
                    })
                    .child({
                        let pull_group: SharedString =
                            format!("git-repo-pull-{cell_id}-{r_idx}").into();
                        div()
                            .id(ElementId::Name(pull_group.clone()))
                            .group(pull_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_action_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.status_message = format!("Pull en {r_label_pull}...");
                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                    p.selected_repo_path = Some(r_path_pull.clone());
                                    p.last_error = None;
                                }
                                let repo_bg = r_path_pull.clone();
                                let label_done = r_label_pull.clone();
                                let task = cx
                                    .background_executor()
                                    .spawn(async move { pull_repo(&repo_bg) });
                                cx.spawn_in(window, async move |view, cx| {
                                    let res = task.await;
                                    let _ = view.update_in(cx, |this, _, cx| {
                                        match res {
                                            Ok(msg) => {
                                                this.status_message =
                                                    format!("Pull ({label_done}): {msg}");
                                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                    p.last_error = None;
                                                }
                                            }
                                            Err(err) => {
                                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                    p.last_error = Some(err.to_string());
                                                }
                                            }
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path(ICON_TRAY_ARROW_DOWN)
                                    .size(px(14.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(pull_group, move |s| {
                                        s.text_color(hover_action_color)
                                    }),
                            )
                    })
                    .child({
                        let push_group: SharedString =
                            format!("git-repo-push-{cell_id}-{r_idx}").into();
                        div()
                            .id(ElementId::Name(push_group.clone()))
                            .group(push_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_action_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.status_message = format!("Push en {r_label_push}...");
                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                    p.selected_repo_path = Some(r_path_push.clone());
                                    p.last_error = None;
                                }
                                let repo_bg = r_path_push.clone();
                                let label_done = r_label_push.clone();
                                let task = cx
                                    .background_executor()
                                    .spawn(async move { push_repo(&repo_bg) });
                                cx.spawn_in(window, async move |view, cx| {
                                    let res = task.await;
                                    let _ = view.update_in(cx, |this, _, cx| {
                                        match res {
                                            Ok(msg) => {
                                                this.status_message =
                                                    format!("Push ({label_done}): {msg}");
                                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                    p.last_error = None;
                                                }
                                            }
                                            Err(err) => {
                                                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                    p.last_error = Some(err.to_string());
                                                }
                                            }
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path(ICON_TRAY_ARROW_UP)
                                    .size(px(14.0))
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .group_hover(push_group, move |s| {
                                        s.text_color(hover_action_color)
                                    }),
                            )
                    })
                    .into_any_element(),
            );

            if creating_branch_repo.as_ref() == Some(r_path) {
                let r_path_create = r_path.clone();
                let branch_input_confirm = branch_input.clone();
                repo_tree_items.push(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .pl_4()
                        .pr_2()
                        .py_1()
                        .child(div().flex_1().min_w_0().child(Input::new(&branch_input)))
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("git-repo-create-br-ok-{cell_id}-{r_idx}").into(),
                                ))
                                .px_1()
                                .py_0p5()
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(theme.primary)
                                .hover(move |s| s.bg(hover_action_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let name = branch_input_confirm.read(cx).value().to_string();
                                    match create_branch(&r_path_create, &name) {
                                        Ok(()) => {
                                            let trimmed = name.trim().to_string();
                                            branch_input_confirm.update(cx, |st, cx| {
                                                st.set_value("", window, cx);
                                            });
                                            this.status_message =
                                                format!("Rama creada: {trimmed}");
                                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                p.creating_branch_repo = None;
                                                p.selected_commit_id = None;
                                                p.selected_file = None;
                                                p.last_error = None;
                                            }
                                        }
                                        Err(err) => {
                                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                p.last_error = Some(err.to_string());
                                            }
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child("✓"),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("git-repo-create-br-cancel-{cell_id}-{r_idx}").into(),
                                ))
                                .px_1()
                                .py_0p5()
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .hover(move |s| s.bg(hover_action_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                        p.creating_branch_repo = None;
                                    }
                                    cx.notify();
                                }))
                                .child("×"),
                        )
                        .into_any_element(),
                );
            }

            for (b_idx, br) in r_snap.branches.iter().enumerate() {
                let r_path_br = r_path.clone();
                let r_path_sq = r_path.clone();
                let b_checkout = br.name.clone();
                let b_squash = br.name.clone();
                let is_head = br.is_head;
                repo_tree_items.push(
                    div()
                        .id(ElementId::Name(
                            format!("git-br-{cell_id}-{r_idx}-{b_idx}").into(),
                        ))
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .pl_4()
                        .pr_2()
                        .py_1()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                p.selected_repo_path = Some(r_path_br.clone());
                                p.selected_commit_id = None;
                                p.selected_file = None;
                            }
                            if !is_head {
                                match checkout_branch(&r_path_br, &b_checkout) {
                                    Ok(()) => {
                                        this.status_message = format!("Rama activa: {b_checkout}");
                                        if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                            p.last_error = None;
                                        }
                                    }
                                    Err(err) => {
                                        if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                            p.last_error = Some(err.to_string());
                                        }
                                    }
                                }
                            }
                            cx.notify();
                        }))
                        .child({
                            let branch_color = if is_head && is_active_repo {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            };
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1()
                                .min_w_0()
                                .flex_1()
                                .when(is_head, |el| {
                                    el.child(
                                        svg()
                                            .path(ICON_CHEVRON_RIGHT)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(branch_color),
                                    )
                                })
                                .when(!is_head, |el| {
                                    el.child(div().w(px(14.0)).flex_shrink_0())
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(branch_color)
                                        .truncate()
                                        .child(br.name.clone()),
                                )
                        })
                        .when(!is_head, |el| {
                            let hover_color = theme.primary;
                            let hover_bg = theme.secondary;
                            let target_branch = r_snap.current_branch.clone();
                            let repo_name_sq = r_label.clone();
                            let commit_sq = commit_for_squash.clone();
                            let sq_group: SharedString =
                                format!("git-br-sq-{cell_id}-{r_idx}-{b_idx}").into();
                            el.child(
                                div()
                                    .id(ElementId::Name(sq_group.clone()))
                                    .group(sq_group.clone())
                                    .px_1()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .hover(move |s| s.bg(hover_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let yes_label = if this.state.locale == Locale::Es {
                                            "Sí"
                                        } else {
                                            "Yes"
                                        };
                                        let title = format!(
                                            "Squash & Merge '{b_squash}' → '{target_branch}'?"
                                        );
                                        let detail = format!(
                                            "Todos los commits de '{b_squash}' se combinarán en un único commit sobre '{target_branch}' en {repo_name_sq}."
                                        );
                                        let answer_rx = window.prompt(
                                            PromptLevel::Info,
                                            &title,
                                            Some(&detail),
                                            &[PromptButton::ok(yes_label), PromptButton::cancel("No")],
                                            cx,
                                        );
                                        let repo_exec = r_path_sq.clone();
                                        let branch_exec = b_squash.clone();
                                        let commit_exec = commit_sq.clone();
                                        cx.spawn_in(window, async move |view, cx| {
                                            if let Ok(0) = answer_rx.await {
                                                let _ = view.update_in(cx, |this, window, cx| {
                                                    let raw_msg =
                                                        commit_exec.read(cx).value().to_string();
                                                    let msg = if raw_msg.trim().is_empty() {
                                                        format!("Squash & Merge {branch_exec}")
                                                    } else {
                                                        raw_msg
                                                    };
                                                    match squash_and_merge(
                                                        &repo_exec,
                                                        &branch_exec,
                                                        &msg,
                                                    ) {
                                                        Ok(oid) => {
                                                            commit_exec.update(cx, |st, cx| {
                                                                st.set_value("", window, cx);
                                                            });
                                                            this.status_message = format!(
                                                                "Squash & Merge listo ({})",
                                                                &oid[..7.min(oid.len())]
                                                            );
                                                            if let Some(p) =
                                                                this.git_panels.get_mut(&cell_id)
                                                            {
                                                                p.selected_repo_path =
                                                                    Some(repo_exec.clone());
                                                                p.selected_commit_id = None;
                                                                p.selected_file = None;
                                                                p.last_error = None;
                                                            }
                                                        }
                                                        Err(err) => {
                                                            if let Some(p) =
                                                                this.git_panels.get_mut(&cell_id)
                                                            {
                                                                p.last_error =
                                                                    Some(err.to_string());
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_SOURCE_MERGE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.muted_foreground)
                                            .group_hover(sq_group, move |s| {
                                                s.text_color(hover_color)
                                            }),
                                    ),
                            )
                        })
                        .into_any_element(),
                );
            }
        }

        let col1_header = build_col1_header(repos.len(), cx);
        let col1_err = last_error.clone();
        let col1_repos = div()
            .v_flex()
            .w(px(210.0))
            .min_w(px(170.0))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(col1_header)
            .when_some(col1_err, |el, err| {
                el.child(
                    div()
                        .h_flex()
                        .items_start()
                        .justify_between()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(theme.border)
                        .bg(theme.secondary)
                        .text_xs()
                        .text_color(theme.danger)
                        .child(div().flex_1().min_w_0().child(err))
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("git-col1-err-close-{cell_id}").into(),
                                ))
                                .cursor_pointer()
                                .px_1()
                                .text_color(theme.muted_foreground)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                        p.last_error = None;
                                    }
                                    cx.notify();
                                }))
                                .child("✕"),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .size_full()
                    .min_h_0()
                    .child(
                        div()
                            .id(ElementId::Name(format!("git-repos-scroll-{cell_id}").into()))
                            .track_scroll(&repos_scroll)
                            .restrict_scroll_to_axis()
                            .v_flex()
                            .size_full()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_1()
                            .gap_1()
                            .children(repo_tree_items),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&repos_scroll)
                            .id(ElementId::Name(format!("git-repos-vbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    ),
            );

        // Columna 2: Historial de commits (con fila inicial de cambios sin confirmar)
        let working_selected = selected_commit_id.is_none();
        let total_working = snap.staged.len() + snap.unstaged.len();
        let working_row = div()
            .id(ElementId::Name(format!("git-working-{cell_id}").into()))
            .v_flex()
            .px_2()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(if working_selected {
                theme.secondary
            } else {
                theme.transparent
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(p) = this.git_panels.get_mut(&cell_id) {
                    p.selected_commit_id = None;
                    p.selected_file = None;
                }
                cx.notify();
            }))
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.primary)
                    .child(format!("Cambios locales ({total_working})")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "{} staged · {} unstaged",
                        snap.staged.len(),
                        snap.unstaged.len()
                    )),
            );

        let commit_rows: Vec<AnyElement> = snap
            .commits
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                let cid = c.id.clone();
                let repo_for_commit_files = active_repo_path.clone();
                let is_sel = selected_commit_id.as_deref() == Some(c.id.as_str());
                div()
                    .id(ElementId::Name(format!("git-commit-row-{cell_id}-{idx}").into()))
                    .v_flex()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(if is_sel {
                        theme.secondary
                    } else {
                        theme.transparent
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let first_file = commit_files(&repo_for_commit_files, &cid)
                            .ok()
                            .and_then(|files| files.into_iter().next())
                            .map(|f| (f.path, false));
                        if let Some(p) = this.git_panels.get_mut(&cell_id) {
                            p.selected_commit_id = Some(cid.clone());
                            p.selected_file = first_file;
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.primary)
                                    .child(c.short_id.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(c.author.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(c.summary.clone()),
                    )
                    .into_any_element()
            })
            .collect();

        let col2_commits = div()
            .v_flex()
            .w(px(240.0))
            .min_w(px(200.0))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(format!("Commits ({})", snap.commits.len())),
            )
            .child(working_row)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .size_full()
                    .min_h_0()
                    .child(
                        div()
                            .id(ElementId::Name(format!("git-commits-scroll-{cell_id}").into()))
                            .track_scroll(&commits_scroll)
                            .restrict_scroll_to_axis()
                            .v_flex()
                            .size_full()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(commit_rows),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&commits_scroll)
                            .id(ElementId::Name(format!("git-commits-vbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    ),
            );

        // Columna 3: Staged / Unstaged (o archivos del commit seleccionado)
        let col3_files: AnyElement = if let Some(commit_oid) = &selected_commit_id {
            let short_oid: String = commit_oid.chars().take(7).collect();
            let file_rows: Vec<AnyElement> = commit_changed_files
                .iter()
                .enumerate()
                .map(|(idx, ch)| {
                    let path = ch.path.clone();
                    let is_sel = selected_file.as_ref().is_some_and(|(p, _)| p == &ch.path);
                    div()
                        .id(ElementId::Name(format!("git-cfile-{cell_id}-{idx}").into()))
                        .h_flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if is_sel {
                            theme.secondary
                        } else {
                            theme.transparent
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                p.selected_file = Some((path.clone(), false));
                            }
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path(git_status_icon_path(&ch.status))
                                .size(px(14.0))
                                .flex_shrink_0()
                                .text_color(git_status_color(&ch.status)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .truncate()
                                .child(ch.path.clone()),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .v_flex()
                .w(px(240.0))
                .min_w(px(200.0))
                .flex_shrink_0()
                .h_full()
                .border_r_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(theme.border)
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "Cambios {short_oid} ({})",
                            commit_changed_files.len()
                        )),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .size_full()
                        .min_h_0()
                        .child(
                            div()
                                .id(ElementId::Name(format!("git-cfiles-scroll-{cell_id}").into()))
                                .track_scroll(&files_scroll)
                                .restrict_scroll_to_axis()
                                .v_flex()
                                .size_full()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p_2()
                                .gap_1()
                                .children(file_rows),
                        )
                        .child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&files_scroll)
                                .id(ElementId::Name(
                                    format!("git-cfiles-vbar-{cell_id}").into(),
                                ))
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                        ),
                )
                .into_any_element()
        } else {
            let staged_rows: Vec<AnyElement> = snap
                .staged
                .iter()
                .enumerate()
                .map(|(idx, ch)| {
                    let path = ch.path.clone();
                    let path_unstage = ch.path.clone();
                    let repo_unstage = active_repo_path.clone();
                    let is_sel = selected_file.as_ref() == Some(&(ch.path.clone(), true));
                    div()
                        .id(ElementId::Name(format!("git-staged-{cell_id}-{idx}").into()))
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if is_sel {
                            theme.secondary
                        } else {
                            theme.transparent
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                p.selected_file = Some((path.clone(), true));
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    svg()
                                        .path(git_status_icon_path(&ch.status))
                                        .size(px(14.0))
                                        .flex_shrink_0()
                                        .text_color(git_status_color(&ch.status)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.foreground)
                                        .truncate()
                                        .child(ch.path.clone()),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("git-unstage-btn-{cell_id}-{idx}").into(),
                                ))
                                .px_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Err(err) = unstage_file(&repo_unstage, &path_unstage)
                                        && let Some(p) = this.git_panels.get_mut(&cell_id)
                                    {
                                        p.last_error = Some(err.to_string());
                                    }
                                    cx.notify();
                                }))
                                .child("-"),
                        )
                        .into_any_element()
                })
                .collect();

            let unstaged_rows: Vec<AnyElement> = snap
                .unstaged
                .iter()
                .enumerate()
                .map(|(idx, ch)| {
                    let path = ch.path.clone();
                    let path_stage = ch.path.clone();
                    let repo_stage = active_repo_path.clone();
                    let is_sel = selected_file.as_ref() == Some(&(ch.path.clone(), false));
                    div()
                        .id(ElementId::Name(format!("git-unstaged-{cell_id}-{idx}").into()))
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if is_sel {
                            theme.secondary
                        } else {
                            theme.transparent
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                p.selected_file = Some((path.clone(), false));
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_1()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    svg()
                                        .path(git_status_icon_path(&ch.status))
                                        .size(px(14.0))
                                        .flex_shrink_0()
                                        .text_color(git_status_color(&ch.status)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.foreground)
                                        .truncate()
                                        .child(ch.path.clone()),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(
                                    format!("git-stage-btn-{cell_id}-{idx}").into(),
                                ))
                                .px_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Err(err) = stage_file(&repo_stage, &path_stage)
                                        && let Some(p) = this.git_panels.get_mut(&cell_id)
                                    {
                                        p.last_error = Some(err.to_string());
                                    }
                                    cx.notify();
                                }))
                                .child("+"),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .v_flex()
                .w(px(240.0))
                .min_w(px(200.0))
                .flex_shrink_0()
                .h_full()
                .border_r_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .size_full()
                        .min_h_0()
                        .child(
                            div()
                                .id(ElementId::Name(format!("git-changes-scroll-{cell_id}").into()))
                                .track_scroll(&files_scroll)
                                .restrict_scroll_to_axis()
                                .v_flex()
                                .size_full()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p_2()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("Staged ({})", snap.staged.len())),
                                )
                                .children(staged_rows)
                                .child(
                                    div()
                                        .pt_2()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("Unstaged ({})", snap.unstaged.len())),
                                )
                                .children(unstaged_rows),
                        )
                        .child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&files_scroll)
                                .id(ElementId::Name(
                                    format!("git-changes-vbar-{cell_id}").into(),
                                ))
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                        ),
                )
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .p_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.secondary)
                        .when_some(last_error, |el, err| {
                            el.child(div().text_xs().text_color(theme.danger).child(err))
                        })
                        .child(Input::new(&commit_input))
                        .child(
                            Button::new(ElementId::Name(format!("git-commit-{cell_id}").into()))
                                .small()
                                .primary()
                                .label("Commit Staged")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let msg = commit_for_btn.read(cx).value().to_string();
                                    match commit_staged(&repo_for_commit, &msg) {
                                        Ok(oid) => {
                                            commit_for_btn.update(cx, |st, cx| {
                                                st.set_value("", window, cx);
                                            });
                                            this.status_message = format!(
                                                "Commit creado ({})",
                                                &oid[..7.min(oid.len())]
                                            );
                                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                p.last_error = None;
                                            }
                                        }
                                        Err(err) => {
                                            if let Some(p) = this.git_panels.get_mut(&cell_id) {
                                                p.last_error = Some(err.to_string());
                                            }
                                        }
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element()
        };

        // Columna 4: Diff del archivo seleccionado
        let (diff_header, diff_text) = match (&selected_commit_id, &selected_file) {
            (Some(oid), Some((path, _))) => {
                let text = commit_file_diff(&active_repo_path, oid, path)
                    .unwrap_or_else(|err| format!("Error leyendo diff del commit: {err}"));
                let short_oid: String = oid.chars().take(7).collect();
                (format!("{path} ({short_oid})"), text)
            }
            (None, Some((path, is_staged))) => {
                let text = file_diff(&active_repo_path, path, *is_staged)
                    .unwrap_or_else(|err| format!("Error leyendo diff: {err}"));
                let label = if *is_staged {
                    format!("{path} (staged)")
                } else {
                    format!("{path} (working tree)")
                };
                (label, text)
            }
            _ => (
                "Sin archivo seleccionado".into(),
                "Selecciona un archivo para ver su diff.".into(),
            ),
        };

        let diff_lines: Vec<AnyElement> = parse_unified_diff(&diff_text)
            .into_iter()
            .map(|row| match row.kind {
                UnifiedDiffLineKind::Hunk => div()
                    .h_flex()
                    .w_full()
                    .items_start()
                    .px_2()
                    .py_0p5()
                    .bg(rgb(0x1e293b))
                    .text_xs()
                    .text_color(rgb(0x60a5fa))
                    .child(row.content)
                    .into_any_element(),
                UnifiedDiffLineKind::Header => div()
                    .h_flex()
                    .w_full()
                    .items_start()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child(row.content)
                    .into_any_element(),
                UnifiedDiffLineKind::Context
                | UnifiedDiffLineKind::Added
                | UnifiedDiffLineKind::Removed => {
                    let (bg, fg) = match row.kind {
                        UnifiedDiffLineKind::Added => {
                            (Hsla::from(rgb(0x14532d)), Hsla::from(rgb(0xbbf7d0)))
                        }
                        UnifiedDiffLineKind::Removed => {
                            (Hsla::from(rgb(0x7f1d1d)), Hsla::from(rgb(0xfecaca)))
                        }
                        _ => (theme.transparent, Hsla::from(rgb(0xd1d5db))),
                    };
                    let old_str = row
                        .old_line
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    let new_str = row
                        .new_line
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    div()
                        .h_flex()
                        .w_full()
                        .items_start()
                        .text_xs()
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(38.))
                                .px_1()
                                .text_right()
                                .text_color(rgb(0x6b7280))
                                .child(old_str),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(38.))
                                .px_1()
                                .border_r_1()
                                .border_color(rgb(0x27272a))
                                .text_right()
                                .text_color(rgb(0x6b7280))
                                .child(new_str),
                        )
                        .child(
                            div()
                                .flex_1()
                                .px_2()
                                .bg(bg)
                                .text_color(fg)
                                .child(row.content),
                        )
                        .into_any_element()
                }
            })
            .collect();

        let col4_diff = div()
            .v_flex()
            .flex_1()
            .h_full()
            .justify_start()
            .min_w(px(360.0))
            .min_h_0()
            .child(
                div()
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(diff_header),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .size_full()
                    .min_h_0()
                    .child(
                        div()
                            .id(ElementId::Name(format!("git-diff-scroll-{cell_id}").into()))
                            .track_scroll(&diff_scroll)
                            .restrict_scroll_to_axis()
                            .v_flex()
                            .size_full()
                            .min_h_0()
                            .overflow_scroll()
                            .bg(rgb(0x111318))
                            .py_1()
                            .children(diff_lines),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&diff_scroll)
                            .id(ElementId::Name(format!("git-diff-vbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::horizontal(&diff_scroll)
                            .id(ElementId::Name(format!("git-diff-hbar-{cell_id}").into()))
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
                    ),
            );

        div()
            .relative()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .id(ElementId::Name(format!("git-board-scroll-{cell_id}").into()))
                    .track_scroll(&board_scroll)
                    .restrict_scroll_to_axis()
                    .h_flex()
                    .items_start()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_x_scroll()
                    .child(col1_repos)
                    .child(col2_commits)
                    .child(col3_files)
                    .child(col4_diff),
            )
            .child(
                gpui_kit::component::scroll::Scrollbar::horizontal(&board_scroll)
                    .id(ElementId::Name(format!("git-board-hbar-{cell_id}").into()))
                    .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling),
            )
            .into_any_element()
    }

    fn load_database_tables(&mut self, cell_id: Uuid, cx: &mut Context<Self>) {
        let Some(panel) = self.database_panels.get_mut(&cell_id) else {
            return;
        };
        panel.loaded = true;
        let path = PathBuf::from(panel.path_input.read(cx).value().to_string());
        let tables_slot = Arc::clone(&panel.tables);
        let err_slot = Arc::clone(&panel.tables_error);
        let layout_rev = Arc::clone(&self.state.layout_revision);
        self.state.runtime.spawn(async move {
            match list_tables(&path).await {
                Ok(tables) => {
                    *tables_slot.lock().expect("mutex db tables envenenado") = tables;
                    *err_slot.lock().expect("mutex db error envenenado") = None;
                }
                Err(err) => {
                    tables_slot.lock().expect("mutex db tables envenenado").clear();
                    *err_slot.lock().expect("mutex db error envenenado") = Some(err.to_string());
                }
            }
            layout_rev.fetch_add(1, Ordering::Relaxed);
        });
    }

    fn run_database_query(&mut self, cell_id: Uuid, sql: String, cx: &mut Context<Self>) {
        let Some(panel) = self.database_panels.get(&cell_id) else {
            return;
        };
        if panel.in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let path = PathBuf::from(panel.path_input.read(cx).value().to_string());
        let read_only = !panel.allow_writes;
        let result_slot = Arc::clone(&panel.result);
        let in_flight = Arc::clone(&panel.in_flight);
        let layout_rev = Arc::clone(&self.state.layout_revision);
        self.status_message = "Ejecutando consulta SQL...".into();
        self.state.runtime.spawn(async move {
            let res = run_query(&path, &sql, read_only, 500)
                .await
                .map_err(|err| err.to_string());
            *result_slot.lock().expect("mutex db result envenenado") = Some(res);
            in_flight.store(false, Ordering::SeqCst);
            layout_rev.fetch_add(1, Ordering::Relaxed);
        });
        cx.notify();
    }

    fn render_database_body(
        &mut self,
        cell_id: Uuid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.database_panels.contains_key(&cell_id) {
            let default_path = self.state.db_path.clone();
            self.database_panels
                .insert(cell_id, DatabasePanelState::new(&default_path, window, cx));
        }
        if self.database_panels.get(&cell_id).is_some_and(|p| !p.loaded) {
            self.load_database_tables(cell_id, cx);
        }
        let Some(panel) = self.database_panels.get(&cell_id) else {
            return div().into_any_element();
        };

        let path_input = panel.path_input.clone();
        let sql_input = panel.sql_input.clone();
        let sql_for_run = sql_input.clone();
        let allow_writes = panel.allow_writes;
        let in_flight = panel.in_flight.load(Ordering::Relaxed);
        let tables = panel.tables.lock().expect("mutex db tables envenenado").clone();
        let tables_error = panel
            .tables_error
            .lock()
            .expect("mutex db error envenenado")
            .clone();
        let result = panel.result.lock().expect("mutex db result envenenado").clone();

        let top_bar = div()
            .h_flex()
            .items_center()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(div().flex_1().min_w_0().child(Input::new(&path_input)))
            .child(
                Button::new(ElementId::Name(format!("db-open-{cell_id}").into()))
                    .small()
                    .outline()
                    .label("Abrir")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.load_database_tables(cell_id, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new(ElementId::Name(format!("db-writes-{cell_id}").into()))
                    .small()
                    .outline()
                    .label(if allow_writes {
                        "Escritura: ON"
                    } else {
                        "Escritura: OFF"
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.database_panels.get_mut(&cell_id) {
                            p.allow_writes = !p.allow_writes;
                        }
                        cx.notify();
                    })),
            );

        let table_rows: Vec<AnyElement> = tables
            .iter()
            .enumerate()
            .map(|(idx, table)| {
                let name = table.name.clone();
                let sql_target = sql_input.clone();
                div()
                    .id(ElementId::Name(format!("db-table-{cell_id}-{idx}").into()))
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let sql = format!("SELECT * FROM \"{}\" LIMIT 100;", name.replace('"', "\"\""));
                        sql_target.update(cx, |st, cx| {
                            st.set_value(sql.clone(), window, cx);
                        });
                        this.run_database_query(cell_id, sql, cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if table.kind == "view" { "V" } else { "T" }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(table.name.clone()),
                    )
                    .into_any_element()
            })
            .collect();

        let sidebar = div()
            .v_flex()
            .w(px(220.0))
            .min_w(px(180.0))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(format!("Tablas ({})", tables.len())),
            )
            .when_some(tables_error, |el, err| {
                el.child(div().p_2().text_xs().text_color(theme.danger).child(err))
            })
            .child(
                div()
                    .id(ElementId::Name(format!("db-tables-scroll-{cell_id}").into()))
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_1()
                    .gap_1()
                    .children(table_rows),
            );

        let editor_panel = div()
            .v_flex()
            .h(px(160.0))
            .min_h(px(120.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_1()
                    .bg(theme.background)
                    .child(Editor::new(&sql_input).h_full().bordered(false)),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .child(
                        Button::new(ElementId::Name(format!("db-run-{cell_id}").into()))
                            .small()
                            .primary()
                            .label(if in_flight { "..." } else { "Ejecutar" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let sql = sql_for_run.read(cx).value().to_string();
                                this.run_database_query(cell_id, sql, cx);
                            })),
                    ),
            );

        let (summary, summary_color, grid): (String, Hsla, AnyElement) = match result {
            None => (
                "Selecciona una tabla o escribe una consulta SQL.".into(),
                theme.muted_foreground,
                div().into_any_element(),
            ),
            Some(Err(err)) => (err, theme.danger, div().into_any_element()),
            Some(Ok(res)) => {
                let summary = match res.rows_affected {
                    Some(n) => format!("{n} filas afectadas · {} ms", res.elapsed_ms),
                    None => format!(
                        "{} filas · {} ms{}",
                        res.rows.len(),
                        res.elapsed_ms,
                        if res.truncated { " · resultado truncado" } else { "" }
                    ),
                };
                let header = div()
                    .h_flex()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .children(res.columns.iter().map(|c| {
                        div()
                            .w(px(150.0))
                            .min_w(px(150.0))
                            .px_2()
                            .py_1()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(c.clone())
                    }));
                let body_rows: Vec<AnyElement> = res
                    .rows
                    .iter()
                    .map(|row| {
                        div()
                            .h_flex()
                            .border_b_1()
                            .border_color(theme.border)
                            .children(row.iter().map(|cell| {
                                div()
                                    .w(px(150.0))
                                    .min_w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(cell.clone())
                            }))
                            .into_any_element()
                    })
                    .collect();
                (
                    summary,
                    theme.muted_foreground,
                    div()
                        .id(ElementId::Name(format!("db-result-scroll-{cell_id}").into()))
                        .v_flex()
                        .flex_1()
                        .min_h_0()
                        .overflow_scroll()
                        .bg(theme.background)
                        .child(header)
                        .children(body_rows)
                        .into_any_element(),
                )
            }
        };

        let result_panel = div()
            .v_flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(summary_color)
                    .child(summary),
            )
            .child(grid);

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(top_bar)
            .child(
                div()
                    .h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar)
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(editor_panel)
                            .child(result_panel),
                    ),
            )
            .into_any_element()
    }

    fn render_mobile_emulator_body(&mut self, cell_id: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.mobile_panels.contains_key(&cell_id) {
            self.mobile_panels.insert(cell_id, MobilePanelState::new());
        }
        let Some(panel) = self.mobile_panels.get(&cell_id) else {
            return div().into_any_element();
        };

        let snapshot = panel.snapshot.clone();
        let selected_device = panel.selected_device.clone();
        let logs = panel.logs.clone();
        let screenshot_path = panel.last_screenshot_path.clone();
        let last_error = panel.last_error.clone();

        let top_bar = div()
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
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(if snapshot.ios_available {
                                Hsla::from(rgb(0x22c55e))
                            } else {
                                theme.muted_foreground
                            })
                            .child("● iOS"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(if snapshot.android_available {
                                Hsla::from(rgb(0x22c55e))
                            } else {
                                theme.muted_foreground
                            })
                            .child("● Android"),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("mob-shot-{cell_id}").into()))
                            .xsmall()
                            .outline()
                            .label("📷 Screenshot")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let Some(p) = this.mobile_panels.get_mut(&cell_id) else {
                                    return;
                                };
                                let Some((plat, dev_id)) = p.selected_device.clone() else {
                                    p.last_error = Some("Selecciona un dispositivo primero".into());
                                    cx.notify();
                                    return;
                                };
                                let out_path = std::env::temp_dir()
                                    .join(format!("forja-mobile-{cell_id}.png"));
                                match capture_screenshot(plat, &dev_id, &out_path) {
                                    Ok(path) => {
                                        p.last_screenshot_path = Some(path);
                                        p.last_error = None;
                                        this.status_message = "Captura móvil guardada".into();
                                    }
                                    Err(err) => {
                                        p.last_error = Some(err.to_string());
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("mob-refresh-{cell_id}").into()))
                            .xsmall()
                            .outline()
                            .label("↻ Refresh")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.mobile_panels.get_mut(&cell_id) {
                                    p.refresh();
                                }
                                cx.notify();
                            })),
                    ),
            );

        let device_rows: Vec<AnyElement> = snapshot
            .devices
            .iter()
            .enumerate()
            .map(|(idx, dev)| {
                let plat_sel = dev.platform;
                let id_sel = dev.id.clone();
                let plat_act = dev.platform;
                let id_act = dev.id.clone();
                let is_selected = selected_device
                    .as_ref()
                    .is_some_and(|(p, id)| *p == dev.platform && id == &dev.id);
                let is_active = dev.state.eq_ignore_ascii_case("booted")
                    || dev.state.eq_ignore_ascii_case("device");
                let is_avd = dev.state.eq_ignore_ascii_case("avd");
                let dot_color = if is_active {
                    Hsla::from(rgb(0x22c55e))
                } else {
                    theme.muted_foreground
                };

                div()
                    .id(ElementId::Name(format!("mob-dev-{cell_id}-{idx}").into()))
                    .v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(px(4.0))
                    .bg(if is_selected {
                        theme.secondary
                    } else {
                        theme.transparent
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.mobile_panels.get_mut(&cell_id) {
                            p.selected_device = Some((plat_sel, id_sel.clone()));
                            match capture_device_logs(plat_sel, &id_sel, 80) {
                                Ok(out) => {
                                    p.logs = out;
                                    p.last_error = None;
                                }
                                Err(err) => {
                                    p.logs.clear();
                                    p.last_error = Some(err.to_string());
                                }
                            }
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().text_xs().text_color(dot_color).child("●"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(theme.foreground)
                                            .truncate()
                                            .child(dev.name.clone()),
                                    ),
                            )
                            .when(is_active || is_avd || plat_act == MobilePlatform::Ios, |el| {
                                el.child(
                                    Button::new(ElementId::Name(
                                        format!("mob-act-{cell_id}-{idx}").into(),
                                    ))
                                    .xsmall()
                                    .outline()
                                    .label(if is_active { "Stop" } else { "Boot" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let res = if is_active {
                                            shutdown_device(plat_act, &id_act)
                                        } else {
                                            boot_device(plat_act, &id_act)
                                        };
                                        if let Some(p) = this.mobile_panels.get_mut(&cell_id) {
                                            match res {
                                                Ok(msg) => {
                                                    this.status_message = msg;
                                                    p.last_error = None;
                                                    p.refresh();
                                                }
                                                Err(err) => {
                                                    p.last_error = Some(err.to_string());
                                                }
                                            }
                                        }
                                        cx.notify();
                                    })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(format!(
                                "{} · {} · {}",
                                dev.platform.as_str(),
                                dev.runtime,
                                dev.state
                            )),
                    )
                    .into_any_element()
            })
            .collect();

        let left_sidebar = div()
            .id(ElementId::Name(format!("mob-list-{cell_id}").into()))
            .v_flex()
            .w(px(290.0))
            .min_w(px(230.0))
            .h_full()
            .overflow_y_scroll()
            .p_2()
            .gap_1()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.background)
            .children(device_rows);

        let logs_text = if logs.trim().is_empty() {
            "Selecciona un dispositivo o simulador activo para ver sus logs.".to_string()
        } else {
            logs
        };

        let right_panel = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when_some(screenshot_path, |el, path| {
                el.child(
                    div()
                        .v_flex()
                        .border_b_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .justify_between()
                                .px_2()
                                .py_1()
                                .bg(theme.secondary)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(format!("Captura: {}", path.display())),
                                )
                                .child(
                                    Button::new(ElementId::Name(
                                        format!("mob-clear-shot-{cell_id}").into(),
                                    ))
                                    .xsmall()
                                    .ghost()
                                    .label("×")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(p) = this.mobile_panels.get_mut(&cell_id) {
                                            p.last_screenshot_path = None;
                                        }
                                        cx.notify();
                                    })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .p_2()
                                .child(img(path).max_h(px(240.0)).object_fit(ObjectFit::Contain)),
                        ),
                )
            })
            .child(
                div()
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
                            .child("Logs del dispositivo"),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("mob-logs-btn-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .label("↻ Logs")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.mobile_panels.get_mut(&cell_id) {
                                    p.refresh();
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id(ElementId::Name(format!("mob-logs-scroll-{cell_id}").into()))
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .bg(rgb(0x111318))
                    .text_xs()
                    .text_color(rgb(0xe5e7eb))
                    .child(logs_text),
            );

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(top_bar)
            .when_some(last_error.or(snapshot.note), |el, msg| {
                el.child(
                    div()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(theme.border)
                        .bg(theme.secondary)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(msg),
                )
            })
            .child(
                div()
                    .h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(left_sidebar)
                    .child(right_panel),
            )
            .into_any_element()
    }

    fn render_media_viewer_body(
        &mut self,
        cell_id: Uuid,
        raw_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.media_viewers.contains_key(&cell_id) {
            let trimmed = raw_path.trim();
            let resolved = if trimmed.is_empty() {
                PathBuf::new()
            } else {
                let p = PathBuf::from(trimmed);
                if p.is_absolute() {
                    p
                } else {
                    self.state.workspace_root.join(p)
                }
            };
            self.media_viewers
                .insert(cell_id, MediaViewerState::new(resolved, cell_id, window, cx));
        }

        let Some(viewer) = self.media_viewers.get(&cell_id) else {
            return div().into_any_element();
        };

        let path_input = viewer.path_input.clone();
        let path_for_open = path_input.clone();
        let active_path = viewer.active_path.clone();
        let zoom = viewer.zoom_percent;
        let current_page = viewer.current_page;
        let metadata = viewer.metadata.clone();
        let preview_path = viewer.preview_path.clone();
        let last_error = viewer.last_error.clone();
        let is_pdf = metadata
            .as_ref()
            .is_some_and(|m| m.kind == MediaKind::Pdf);
        let total_pages = metadata
            .as_ref()
            .and_then(|m| m.page_count)
            .unwrap_or(1);

        let top_bar = div()
            .h_flex()
            .items_center()
            .gap_1()
            .p_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(div().flex_1().min_w_0().child(Input::new(&path_input)))
            .child(
                Button::new(ElementId::Name(format!("med-open-{cell_id}").into()))
                    .xsmall()
                    .primary()
                    .label("Abrir")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let raw = path_for_open.read(cx).value().to_string();
                        let p = PathBuf::from(raw.trim());
                        let target = if p.is_absolute() {
                            p
                        } else {
                            this.state.workspace_root.join(p)
                        };
                        if let Some(v) = this.media_viewers.get_mut(&cell_id) {
                            v.current_page = 1;
                            v.load(target, cell_id);
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new(ElementId::Name(format!("med-zout-{cell_id}").into()))
                    .xsmall()
                    .outline()
                    .label("-")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(v) = this.media_viewers.get_mut(&cell_id) {
                            v.zoom_percent = v.zoom_percent.saturating_sub(25).max(25);
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new(ElementId::Name(format!("med-z100-{cell_id}").into()))
                    .xsmall()
                    .ghost()
                    .label(format!("{zoom}%"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(v) = this.media_viewers.get_mut(&cell_id) {
                            v.zoom_percent = 100;
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new(ElementId::Name(format!("med-zin-{cell_id}").into()))
                    .xsmall()
                    .outline()
                    .label("+")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(v) = this.media_viewers.get_mut(&cell_id) {
                            v.zoom_percent = (v.zoom_percent + 25).min(400);
                        }
                        cx.notify();
                    })),
            )
            .when(is_pdf, |el| {
                el.child(
                    Button::new(ElementId::Name(format!("med-prev-{cell_id}").into()))
                        .xsmall()
                        .outline()
                        .label("◀")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(v) = this.media_viewers.get_mut(&cell_id)
                                && v.current_page > 1
                            {
                                v.current_page -= 1;
                                let p = v.active_path.clone();
                                v.load(p, cell_id);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .px_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("Pág {current_page}/{total_pages}")),
                )
                .child(
                    Button::new(ElementId::Name(format!("med-next-{cell_id}").into()))
                        .xsmall()
                        .outline()
                        .label("▶")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(v) = this.media_viewers.get_mut(&cell_id)
                                && v.current_page < total_pages
                            {
                                v.current_page += 1;
                                let p = v.active_path.clone();
                                v.load(p, cell_id);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                Button::new(ElementId::Name(format!("med-sys-{cell_id}").into()))
                    .xsmall()
                    .outline()
                    .label("↗ Sistema")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !active_path.as_os_str().is_empty()
                            && let Err(err) = open_in_system_viewer(&active_path)
                            && let Some(v) = this.media_viewers.get_mut(&cell_id)
                        {
                            v.last_error = Some(err.to_string());
                        }
                        cx.notify();
                    })),
            );

        let info_text = match (&metadata, &last_error) {
            (_, Some(err)) => err.clone(),
            (Some(meta), None) => {
                let kind_label = match meta.kind {
                    MediaKind::Image => "Imagen",
                    MediaKind::Pdf => "PDF",
                    MediaKind::Unsupported => "Archivo",
                };
                format!(
                    "{} · {} · {}",
                    meta.file_name,
                    kind_label,
                    format_byte_size(meta.size_bytes)
                )
            }
            (None, None) => {
                "Introduce una ruta o arrastra una imagen / PDF desde el explorador de archivos."
                    .into()
            }
        };

        let info_color = if last_error.is_some() {
            theme.danger
        } else {
            theme.muted_foreground
        };

        let canvas = div()
            .id(ElementId::Name(format!("med-canvas-{cell_id}").into()))
            .v_flex()
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .items_center()
            .justify_center()
            .p_4()
            .bg(rgb(0x111318))
            .when_some(preview_path, |el, path| {
                let scaled_w = px(640.0 * (zoom as f32) / 100.0);
                el.child(img(path).w(scaled_w).object_fit(ObjectFit::Contain))
            });

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .child(top_bar)
            .child(
                div()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(info_color)
                    .child(info_text),
            )
            .child(canvas)
            .into_any_element()
    }

    fn render_docker_manager_body(&mut self, cell_id: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if !self.docker_panels.contains_key(&cell_id) {
            self.docker_panels.insert(
                cell_id,
                DockerPanelState::new(
                    self.state.workspace_id.clone(),
                    self.state.workspace_config_path.clone(),
                    Arc::clone(&self.state.app_started_docker_ids),
                ),
            );
        }
        let Some(panel) = self.docker_panels.get_mut(&cell_id) else {
            return div().into_any_element();
        };
        if panel.pending_scroll_to_bottom {
            panel.logs_scroll.scroll_to_bottom();
            panel.pending_scroll_to_bottom = false;
        }
        let snapshot = panel.snapshot.clone();
        let workspace_id = panel.workspace_id.clone();
        let configured_services = panel.configured_services.clone();
        let busy_services = panel.busy_services.clone();
        let running_count = panel.app_running_containers().len();
        let app_started_ids_snapshot: HashSet<String> = panel
            .app_started_ids
            .lock()
            .expect("mutex app_started_docker_ids envenenado")
            .clone();
        let selected_id = panel.selected_container_id.clone();
        let selected_logs = panel.selected_logs.clone();
        let last_error = panel.last_error.clone();
        let logs_scroll = panel.logs_scroll.clone();
        let auto_refresh_logs = panel.auto_refresh_logs;
        let starting_daemon = panel.starting_daemon;
        let is_es = self.state.locale == Locale::Es;

        let daemon_color = if snapshot.daemon_available {
            Hsla::from(rgb(0x22c55e))
        } else {
            theme.danger
        };

        let top_bar = div()
            .h_flex()
            .flex_shrink_0()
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
                    .text_xs()
                    .font_semibold()
                    .text_color(daemon_color)
                    .child(if snapshot.daemon_available {
                        "● Docker Ready"
                    } else {
                        "● Docker Offline"
                    }),
            );

        let left_tabs = div()
            .h_flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child(if is_es {
                        format!("Contenedores ({running_count})")
                    } else {
                        format!("Containers ({running_count})")
                    }),
            )
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(ElementId::Name(format!("dk-add-{cell_id}").into()))
                            .icon(IconName::Plus)
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let name_ph = if is_es { "Nombre (ej. mongodb)" } else { "Name (e.g. mongodb)" };
                                let img_ph = if is_es { "Imagen (ej. mongo:latest)" } else { "Image (e.g. mongo:latest)" };
                                let host_ph = if is_es { "Puerto host" } else { "Host port" };
                                let client_ph = if is_es { "Puerto cliente" } else { "Container port" };
                                let extra_ph = if is_es { "Ej. --cpus 1.5 --privileged" } else { "e.g. --cpus 1.5 --privileged" };
                                let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_ph));
                                let image_input = cx.new(|cx| InputState::new(window, cx).placeholder(img_ph));
                                let host_port_input = cx.new(|cx| InputState::new(window, cx).placeholder(host_ph));
                                let container_port_input = cx.new(|cx| InputState::new(window, cx).placeholder(client_ph));
                                let extra_args_input = cx.new(|cx| InputState::new(window, cx).placeholder(extra_ph));
                                this.docker_create_modal = Some(DockerCreateModal {
                                    cell_id,
                                    editing_service_id: None,
                                    was_running: false,
                                    existing_container_id: None,
                                    name_input,
                                    image_input,
                                    auto_start: false,
                                    show_advanced: false,
                                    env_rows: Vec::new(),
                                    volume_rows: Vec::new(),
                                    available_volumes: Vec::new(),
                                    network_options: vec![
                                        "bridge".to_string(),
                                        "host".to_string(),
                                        "none".to_string(),
                                    ],
                                    selected_network_index: 0,
                                    network_dropdown_open: false,
                                    host_port_input,
                                    container_port_input,
                                    restart_options: vec![
                                        "no",
                                        "always",
                                        "unless-stopped",
                                        "on-failure",
                                    ],
                                    selected_restart_index: 0,
                                    restart_dropdown_open: false,
                                    extra_args_input,
                                    error: None,
                                });
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    let (volumes, networks) = cx
                                        .background_executor()
                                        .spawn(async move {
                                            (list_docker_volumes(), list_docker_networks())
                                        })
                                        .await;
                                    let _ = this.update(cx, |view, cx| {
                                        if let Some(m) = view.docker_create_modal.as_mut() {
                                            m.available_volumes = volumes;
                                            if !networks.is_empty() {
                                                let current = m
                                                    .network_options
                                                    .get(m.selected_network_index)
                                                    .cloned();
                                                m.network_options = networks;
                                                if let Some(cur) = current
                                                    && let Some(pos) =
                                                        m.network_options.iter().position(|n| n == &cur)
                                                {
                                                    m.selected_network_index = pos;
                                                }
                                            }
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("dk-refresh-{cell_id}").into()))
                            .xsmall()
                            .ghost()
                            .child(
                                svg()
                                    .path(ICON_RESTART)
                                    .size(px(16.0))
                                    .flex_shrink_0()
                                    .text_color(theme.foreground),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.docker_panels.get_mut(&cell_id) {
                                    p.refresh();
                                }
                                cx.notify();
                            })),
                    ),
            );

        let left_rows: Vec<AnyElement> = if configured_services.is_empty() {
            vec![
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(if is_es {
                        "No hay imágenes/servicios Docker configurados en este workspace."
                    } else {
                        "No Docker services configured in this workspace."
                    })
                    .into_any_element(),
            ]
        } else {
            configured_services
                .iter()
                .enumerate()
                .map(|(idx, svc)| {
                    let matching = snapshot.containers.iter().find(|c| {
                        let is_ours = app_started_ids_snapshot
                            .iter()
                            .any(|id| !id.is_empty() && (c.id == *id || c.id.starts_with(id) || id.starts_with(&c.id)))
                            || (c.managed_by_app
                                && c.workspace_id
                                    .as_deref()
                                    .is_none_or(|ws| ws == workspace_id));
                        is_ours && c.service_id.as_deref() == Some(svc.id.as_str())
                    });
                            let is_running = matching
                                .is_some_and(|c| c.state.eq_ignore_ascii_case("running"));
                            let is_busy = busy_services.contains(&svc.id);
                            let is_selected = matching.is_some_and(|c| {
                                selected_id.as_deref() == Some(c.id.as_str())
                            });
                            let state_color = if is_running {
                                Hsla::from(rgb(0x22c55e))
                            } else {
                                theme.muted_foreground
                            };
                            let svc_for_start = svc.clone();
                            let svc_id_start = svc.id.clone();
                            let ws_id_start = workspace_id.clone();
                            let cid_select = matching.map(|c| c.id.clone());
                            let cid_stop = matching.map(|c| c.id.clone());
                            let cid_restart = matching.map(|c| c.id.clone());
                            let svc_id_menu = svc.id.clone();
                            let cid_menu = matching.map(|c| c.id.clone());
                            let ports_text = svc.ports.join(", ");

                            div()
                                .id(ElementId::Name(format!("dk-cfg-{cell_id}-{idx}").into()))
                                .v_flex()
                                .gap_1()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(if is_selected {
                                    theme.secondary
                                } else {
                                    theme.transparent
                                })
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.docker_context_menu = Some(DockerContextMenu {
                                            cell_id,
                                            service_id: svc_id_menu.clone(),
                                            container_id: cid_menu.clone(),
                                            is_running,
                                            position: event.position,
                                        });
                                        cx.notify();
                                    }),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(cid) = cid_select.clone() {
                                        if let Some(p) = this.docker_panels.get_mut(&cell_id) {
                                            p.selected_container_id = Some(cid.clone());
                                            p.pending_scroll_to_bottom = true;
                                            match container_logs(&cid, 120) {
                                                Ok(logs) => {
                                                    p.selected_logs = logs;
                                                    p.last_error = None;
                                                }
                                                Err(err) => {
                                                    p.last_error = Some(err.to_string());
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_1()
                                        .child(
                                            div()
                                                .h_flex()
                                                .items_center()
                                                .gap_1()
                                                .min_w_0()
                                                .flex_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(state_color)
                                                        .child("●"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(theme.foreground)
                                                        .truncate()
                                                        .child(svc.id.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .h_flex()
                                                .items_center()
                                                .gap_1()
                                                .when(is_running, |row| {
                                                    let cid_s = cid_stop.clone();
                                                    let cid_r = cid_restart.clone();
                                                    row.child(
                                                        Button::new(ElementId::Name(
                                                            format!("dk-cfg-stop-{cell_id}-{idx}")
                                                                .into(),
                                                        ))
                                                        .xsmall()
                                                        .ghost()
                                                        .child(
                                                            svg()
                                                                .path(ICON_STOP)
                                                                .size(px(16.0))
                                                                .flex_shrink_0()
                                                                .text_color(Hsla::from(rgb(
                                                                    0xef4444,
                                                                ))),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                if let Some(cid) = cid_s.as_deref()
                                                                {
                                                                    let res = container_action(
                                                                        cid, "stop",
                                                                    );
                                                                    if let Some(p) = this
                                                                        .docker_panels
                                                                        .get_mut(&cell_id)
                                                                    {
                                                                        if let Err(err) = res {
                                                                            p.last_error = Some(
                                                                                err.to_string(),
                                                                            );
                                                                        } else {
                                                                            p.refresh();
                                                                        }
                                                                    }
                                                                    cx.notify();
                                                                }
                                                            },
                                                        )),
                                                    )
                                                    .child(
                                                        Button::new(ElementId::Name(
                                                            format!("dk-cfg-rst-{cell_id}-{idx}")
                                                                .into(),
                                                        ))
                                                        .xsmall()
                                                        .ghost()
                                                        .child(
                                                            svg()
                                                                .path(ICON_RESTART)
                                                                .size(px(16.0))
                                                                .flex_shrink_0()
                                                                .text_color(theme.foreground),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                if let Some(cid) = cid_r.as_deref()
                                                                {
                                                                    let res = container_action(
                                                                        cid, "restart",
                                                                    );
                                                                    if let Some(p) = this
                                                                        .docker_panels
                                                                        .get_mut(&cell_id)
                                                                    {
                                                                        if let Err(err) = res {
                                                                            p.last_error = Some(
                                                                                err.to_string(),
                                                                            );
                                                                        } else {
                                                                            p.refresh();
                                                                        }
                                                                    }
                                                                    cx.notify();
                                                                }
                                                            },
                                                        )),
                                                    )
                                                })
                                                .when(!is_running, |row| {
                                                    let start_btn = Button::new(ElementId::Name(
                                                        format!("dk-cfg-start-{cell_id}-{idx}")
                                                            .into(),
                                                    ))
                                                    .xsmall()
                                                    .ghost();
                                                    let start_btn = if is_busy {
                                                        start_btn.label("...")
                                                    } else {
                                                        start_btn.child(
                                                            svg()
                                                                .path(ICON_PLAY)
                                                                .size(px(16.0))
                                                                .flex_shrink_0()
                                                                .text_color(Hsla::from(rgb(
                                                                    0x22c55e,
                                                                ))),
                                                        )
                                                    };
                                                    row.child(start_btn.on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                if let Some(p) = this
                                                                    .docker_panels
                                                                    .get_mut(&cell_id)
                                                                {
                                                                    if p.busy_services
                                                                        .contains(&svc_id_start)
                                                                    {
                                                                        return;
                                                                    }
                                                                    p.busy_services
                                                                        .insert(svc_id_start.clone());
                                                                    p.last_error = None;
                                                                }
                                                                cx.notify();
                                                                let svc_bg = svc_for_start.clone();
                                                                let svc_id_bg = svc_id_start.clone();
                                                                let ws_id_bg = ws_id_start.clone();
                                                                cx.spawn(async move |this, cx| {
                                                                    let res = cx
                                                                        .background_executor()
                                                                        .spawn(async move {
                                                                            let cid =
                                                                                run_configured_service(
                                                                                    &ws_id_bg,
                                                                                    &svc_bg,
                                                                                )
                                                                                .map_err(|e| {
                                                                                    e.to_string()
                                                                                })?;
                                                                            let snap =
                                                                                inspect_docker();
                                                                            let logs =
                                                                                container_logs(
                                                                                    &cid, 120,
                                                                                )
                                                                                .unwrap_or_default();
                                                                            Ok::<_, String>((
                                                                                cid, snap, logs,
                                                                            ))
                                                                        })
                                                                        .await;
                                                                    let _ = this.update(
                                                                        cx,
                                                                        |view, cx| {
                                                                            if let Some(p) = view
                                                                                .docker_panels
                                                                                .get_mut(&cell_id)
                                                                            {
                                                                                p.busy_services
                                                                                    .remove(
                                                                                        &svc_id_bg,
                                                                                    );
                                                                                match res {
                                                                                    Ok((
                                                                                        cid,
                                                                                        snap,
                                                                                        logs,
                                                                                    )) => {
                                                                                        p.record_started_container(&cid);
                                                                                        p.snapshot =
                                                                                            snap;
                                                                                        p.selected_container_id =
                                                                                            Some(cid);
                                                                                        p.selected_logs =
                                                                                            logs;
                                                                                        p.last_error =
                                                                                            None;
                                                                                        p.pending_scroll_to_bottom =
                                                                                            true;
                                                                                    }
                                                                                    Err(err) => {
                                                                                        p.last_error =
                                                                                            Some(
                                                                                                err,
                                                                                            );
                                                                                    }
                                                                                }
                                                                            }
                                                                            cx.notify();
                                                                        },
                                                                    );
                                                                })
                                                                .detach();
                                                            },
                                                        )),
                                                    )
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(svc.image.clone()),
                                )
                                .when(!ports_text.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.primary)
                                            .truncate()
                                            .child(ports_text),
                                    )
                                })
                                .into_any_element()
                        })
                        .collect()
        };

        let logs_text = if selected_logs.trim().is_empty() {
            if is_es {
                "Selecciona un contenedor para ver sus logs.".to_string()
            } else {
                "Select a container to view its logs.".to_string()
            }
        } else {
            selected_logs
        };

        let body: AnyElement = div()
            .h_flex()
            .items_stretch()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .v_flex()
                    .flex_shrink_0()
                    .w(px(300.0))
                    .min_w(px(240.0))
                    .h_full()
                    .min_h_0()
                    .border_r_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(left_tabs)
                    .child(
                        div()
                            .id(ElementId::Name(format!("dk-c-scroll-{cell_id}").into()))
                            .v_flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_2()
                            .gap_1()
                            .children(left_rows),
                    ),
            )
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .h_flex()
                            .flex_shrink_0()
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
                                    .child(format!(
                                        "Logs ({})",
                                        selected_id.as_deref().unwrap_or(if is_es {
                                            "ninguno"
                                        } else {
                                            "none"
                                        })
                                    )),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("dk-logs-auto-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .ghost()
                                        .label(if auto_refresh_logs {
                                            "● Auto"
                                        } else {
                                            "○ Auto"
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(p) = this.docker_panels.get_mut(&cell_id) {
                                                p.auto_refresh_logs = !p.auto_refresh_logs;
                                            }
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("dk-logs-btn-{cell_id}").into(),
                                        ))
                                        .xsmall()
                                        .ghost()
                                        .label("↻ Logs")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(p) = this.docker_panels.get_mut(&cell_id) {
                                                p.refresh();
                                            }
                                            cx.notify();
                                        })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .size_full()
                            .min_h_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id(ElementId::Name(
                                        format!("dk-logs-scroll-{cell_id}").into(),
                                    ))
                                    .track_scroll(&logs_scroll)
                                    .flex_1()
                                    .size_full()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .p_2()
                                    .pr_3()
                                    .bg(rgb(0x111318))
                                    .font_family("Menlo")
                                    .text_xs()
                                    .text_color(rgb(0xe5e7eb))
                                    .child(div().w_full().child(logs_text)),
                            )
                            .child(
                                gpui_kit::component::scroll::Scrollbar::vertical(&logs_scroll)
                                    .id(ElementId::Name(format!("dk-logs-vbar-{cell_id}").into()))
                                    .mode(
                                        gpui_kit::component::scroll::ScrollbarMode::Scrolling,
                                    ),
                            ),
                    ),
            )
            .into_any_element();

        let daemon_available = snapshot.daemon_available;
        let banner_msg = snapshot
            .daemon_error
            .clone()
            .or(last_error)
            .or_else(|| (!daemon_available).then(|| "El daemon de Docker no está activo.".to_string()));

        div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(top_bar)
            .when_some(banner_msg, |el, msg| {
                let start_btn = {
                    let btn = Button::new(ElementId::Name(
                        format!("dk-start-daemon-{cell_id}").into(),
                    ))
                    .xsmall()
                    .label(if starting_daemon {
                        "Iniciando Docker..."
                    } else {
                        "▶ Iniciar Docker"
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let already_starting = this
                            .docker_panels
                            .get(&cell_id)
                            .is_some_and(|p| p.starting_daemon);
                        if already_starting {
                            return;
                        }
                        if let Some(p) = this.docker_panels.get_mut(&cell_id) {
                            p.starting_daemon = true;
                            p.last_error = None;
                        }
                        cx.notify();
                        let ws_for_daemon = workspace_id.clone();
                        cx.spawn(async move |this, cx| {
                            let start_res = cx
                                .background_executor()
                                .spawn(async move {
                                    start_docker_daemon().map_err(|e| e.to_string())
                                })
                                .await;
                            if let Err(err) = start_res {
                                let _ = this.update(cx, |view, cx| {
                                    if let Some(p) = view.docker_panels.get_mut(&cell_id) {
                                        p.starting_daemon = false;
                                        p.last_error = Some(err);
                                    }
                                    cx.notify();
                                });
                                return;
                            }
                            for attempt in 0..20 {
                                cx.background_executor()
                                    .timer(Duration::from_millis(1500))
                                    .await;
                                let ws_for_poll = ws_for_daemon.clone();
                                let (new_snapshot, first_id, first_logs) = cx
                                    .background_executor()
                                    .spawn(async move {
                                        let snap = inspect_docker();
                                        let first = if snap.daemon_available {
                                            snap.containers
                                                .iter()
                                                .find(|c| {
                                                    c.managed_by_app
                                                        && c.workspace_id
                                                            .as_deref()
                                                            .is_none_or(|ws| ws == ws_for_poll)
                                                        && c.state.eq_ignore_ascii_case("running")
                                                })
                                                .map(|c| c.id.clone())
                                        } else {
                                            None
                                        };
                                        let logs = first
                                            .as_deref()
                                            .and_then(|id| container_logs(id, 120).ok())
                                            .unwrap_or_default();
                                        (snap, first, logs)
                                    })
                                    .await;
                                if new_snapshot.daemon_available || attempt == 19 {
                                    let _ = this.update(cx, |view, cx| {
                                        if let Some(p) = view.docker_panels.get_mut(&cell_id) {
                                            let available = new_snapshot.daemon_available;
                                            p.snapshot = new_snapshot;
                                            if available {
                                                p.selected_container_id = first_id;
                                                p.selected_logs = first_logs;
                                                p.last_error = None;
                                                p.pending_scroll_to_bottom = true;
                                            }
                                            p.starting_daemon = false;
                                        }
                                        cx.notify();
                                    });
                                    break;
                                }
                            }
                        })
                        .detach();
                    }));
                    if starting_daemon {
                        btn.outline()
                    } else {
                        btn.primary()
                    }
                };
                el.child(
                    div()
                        .h_flex()
                        .flex_shrink_0()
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
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.danger)
                                .child(msg),
                        )
                        .when(!daemon_available, |row| row.child(start_btn)),
                )
            })
            .child(body)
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

        let locale = self.state.locale;
        let input_entity = self
            .chat_inputs
            .entry(session_id)
            .or_insert_with(|| {
                cx.new(|cx| {
                    InputState::new(window, cx).placeholder(t(locale, TextKey::PlaceholderChat))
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
                            .label(t(locale, TextKey::BtnBranch))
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
                    .child(t(locale, TextKey::ChatEmptyHint))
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
                    t(locale, TextKey::ChatYou).to_string()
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
                        .child(format!("{} {}", t(locale, TextKey::ChatThinking), snap.streaming_thinking))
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
                                    "{} {} ({})",
                                    t(locale, TextKey::ChatPermissionRequired),
                                    perm.action_description,
                                    p.display()
                                ),
                                None => format!(
                                    "{} {}",
                                    t(locale, TextKey::ChatPermissionRequired),
                                    perm.action_description
                                ),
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
                                    .label(t(locale, TextKey::BtnApprove))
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
                                    .label(t(locale, TextKey::BtnReject))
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
                    .label(if is_streaming {
                        "..."
                    } else {
                        t(locale, TextKey::BtnSend)
                    })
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
        editor_id: Uuid,
        open_files: Vec<CodeEditorFile>,
        active_file_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let locale = self.state.locale;
        let workspace_root = self.state.workspace_root.clone();

        if open_files.is_empty() {
            let ed_menu_group = SharedString::from(format!("ed-menu-btn-{editor_id}"));
            let hover_menu_bg = theme.background;
            let hover_menu_fg = theme.foreground;
            let empty_toolbar = div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .child(
                    div()
                        .id(ElementId::Name(ed_menu_group.clone()))
                        .group(ed_menu_group.clone())
                        .px_1()
                        .py_0p5()
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_menu_bg))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.set_last_active_code_editor(editor_id);
                                this.file_manager_context_menu = None;
                                this.file_manager_options_menu = None;
                                this.terminal_options_menu = None;
                                this.code_editor_options_menu = Some(CodeEditorOptionsMenu {
                                    editor_id,
                                    active_path: None,
                                    position: event.position,
                                    open_section: None,
                                    recent_submenu_open: false,
                                });
                                this.markdown_editor_options_menu = None;
                                cx.notify();
                            }),
                        )
                        .child(
                            svg()
                                .path(ICON_DOTS_VERTICAL)
                                .size(px(15.0))
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .group_hover(ed_menu_group, move |s| s.text_color(hover_menu_fg)),
                        ),
                );
            return div()
                .id(ElementId::Name(format!("ed-empty-{editor_id}").into()))
                .v_flex()
                .flex_1()
                .size_full()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| {
                    this.set_last_active_code_editor(editor_id);
                }))
                .child(empty_toolbar)
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .p_4()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t(locale, TextKey::CodeEditorEmptyHint)),
                )
                .into_any_element();
        }

        let clamped_idx = active_file_index.min(open_files.len().saturating_sub(1));
        let active_file = open_files[clamped_idx].clone();
        let key = (editor_id, active_file.path.clone());

        if !self.code_editors.contains_key(&key) {
            let buf = if is_untitled_path(&active_file.path) {
                let display_name = format_editor_tab_name(&active_file.path, locale);
                CodeEditorBuffer::open_untitled(&display_name, locale, window, cx)
            } else {
                CodeEditorBuffer::open(
                    &workspace_root,
                    &active_file.path,
                    active_file.cursor_line,
                    locale,
                    window,
                    cx,
                )
            };
            self.code_editors.insert(key.clone(), buf);
        }

        let mut file_tab_elements: Vec<AnyElement> = Vec::with_capacity(open_files.len());
        for (idx, file) in open_files.iter().enumerate() {
            let is_active_file = idx == clamped_idx;
            let file_key = (editor_id, file.path.clone());
            let is_file_dirty = self
                .code_editors
                .get(&file_key)
                .is_some_and(|b| b.is_dirty(cx));
            let short_name = format_editor_tab_name(&file.path, locale);
            let tab_label = if is_file_dirty {
                format!("● {short_name}")
            } else {
                short_name
            };
            let bg = if is_active_file {
                theme.secondary
            } else {
                theme.transparent
            };
            let text_color = if is_active_file {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            let hover_bg = theme.secondary;

            let file_tab_el = div()
                .id(ElementId::Name(format!("ed-tab-{editor_id}-{idx}").into()))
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
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_last_active_code_editor(editor_id);
                    this.mutate_layout("Archivo seleccionado", cx, |layout| {
                        layout.select_code_editor_file(editor_id, idx)
                    });
                }))
                .child(tab_label)
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("ed-tab-close-{editor_id}-{idx}").into(),
                        ))
                        .px_1()
                        .rounded(px(3.0))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.set_last_active_code_editor(editor_id);
                            this.request_close_code_editor_file(editor_id, idx, cx);
                        }))
                        .child("×"),
                )
                .into_any_element();
            file_tab_elements.push(file_tab_el);
        }

        let file_tabs_bar = div()
            .id(ElementId::Name(format!("ed-tabs-{editor_id}").into()))
            .h_flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .overflow_x_scroll()
            .children(file_tab_elements);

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
            minimap,
            goto_input,
            find_input,
            replace_input,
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
                buf.minimap.clone(),
                buf.goto_input.clone(),
                buf.find_input.clone(),
                buf.replace_input.clone(),
            )
        };

        let buf_focused = editor_state.read(cx).focus_handle(cx).is_focused(window);
        if buf_focused {
            self.set_last_active_code_editor(editor_id);
        }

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
        let key_menu_path = active_file.path.clone();
        let key_shortcuts = key.clone();
        let key_goto_exec = key.clone();
        let key_replace_exec = key.clone();
        let ed_menu_group = SharedString::from(format!("ed-menu-btn-{editor_id}"));
        let hover_menu_bg = theme.background;
        let hover_menu_fg = theme.foreground;

        let toolbar = div()
            .h_flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .id(ElementId::Name(ed_menu_group.clone()))
                    .group(ed_menu_group.clone())
                    .px_1()
                    .py_0p5()
                    .rounded(px(4.0))
                    .hover(move |s| s.bg(hover_menu_bg))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.set_last_active_code_editor(editor_id);
                            this.file_manager_context_menu = None;
                            this.file_manager_options_menu = None;
                            this.terminal_options_menu = None;
                            this.code_editor_options_menu = Some(CodeEditorOptionsMenu {
                                editor_id,
                                active_path: Some(key_menu_path.clone()),
                                position: event.position,
                                open_section: None,
                                recent_submenu_open: false,
                            });
                            this.markdown_editor_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        svg()
                            .path(ICON_DOTS_VERTICAL)
                            .size(px(15.0))
                            .flex_shrink_0()
                            .text_color(theme.muted_foreground)
                            .group_hover(ed_menu_group, move |s| s.text_color(hover_menu_fg)),
                    ),
            )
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
                            .child(format!(
                                "{language} · {line_count} {}",
                                t(locale, TextKey::LinesLabel)
                            )),
                    ),
            );

        let mut container = div()
            .id(ElementId::Name(format!("ed-wrap-{editor_id}").into()))
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| {
                this.set_last_active_code_editor(editor_id);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.set_last_active_code_editor(editor_id);
                let cmd_or_ctrl =
                    event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if !cmd_or_ctrl {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "s" => {
                        this.save_code_editor_file(editor_id, key_shortcuts.1.clone(), cx);
                    }
                    "g" => {
                        if let Some(buf) = this.code_editors.get_mut(&key_shortcuts) {
                            buf.show_goto_bar = !buf.show_goto_bar;
                            let goto_fh = buf.goto_input.read(cx).focus_handle(cx);
                            if buf.show_goto_bar {
                                window.focus(&goto_fh, cx);
                            }
                            cx.notify();
                        }
                    }
                    "f" => {
                        if let Some(buf) = this.code_editors.get_mut(&key_shortcuts) {
                            buf.show_find_bar = !buf.show_find_bar;
                            let find_fh = buf.find_input.read(cx).focus_handle(cx);
                            if buf.show_find_bar {
                                window.focus(&find_fh, cx);
                            }
                            cx.notify();
                        }
                    }
                    "r" => {
                        if let Some(buf) = this.code_editors.get_mut(&key_shortcuts) {
                            buf.show_find_bar = true;
                            let rep_fh = buf.replace_input.read(cx).focus_handle(cx);
                            window.focus(&rep_fh, cx);
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            }))
            .child(file_tabs_bar)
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
                        Button::new(ElementId::Name(format!("ed-goto-btn-{editor_id}").into()))
                            .xsmall()
                            .primary()
                            .label(t(locale, TextKey::BtnGo))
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
                        Button::new(ElementId::Name(format!("ed-rep-btn-{editor_id}").into()))
                            .xsmall()
                            .primary()
                            .label(t(locale, TextKey::BtnReplaceAll))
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
                        .id(ElementId::Name(format!("ed-diff-inline-{editor_id}").into()))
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
                        .id(ElementId::Name(format!("ed-diff-split-{editor_id}").into()))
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

        let editor_bg = theme
            .highlight_theme
            .style
            .editor_background
            .unwrap_or(theme.background);
        let editor_fg = theme
            .highlight_theme
            .style
            .editor_foreground
            .unwrap_or(theme.foreground);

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
                            .bg(editor_bg)
                            .text_color(editor_fg)
                            .child(Editor::new(&editor_state).h_full().bordered(false)),
                    )
                    .child(minimap),
            )
            .into_any_element()
    }

    fn render_markdown_editor_body(
        &mut self,
        editor_id: Uuid,
        open_files: Vec<String>,
        active_file_index: usize,
        mode: MarkdownViewMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let locale = self.state.locale;
        let workspace_root = self.state.workspace_root.clone();

        if open_files.is_empty() {
            let md_menu_group = SharedString::from(format!("md-menu-btn-{editor_id}"));
            let hover_menu_bg = theme.background;
            let hover_menu_fg = theme.foreground;
            let empty_toolbar = div()
                .h_flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .child(
                    div()
                        .id(ElementId::Name(md_menu_group.clone()))
                        .group(md_menu_group.clone())
                        .px_1()
                        .py_0p5()
                        .rounded(px(4.0))
                        .hover(move |s| s.bg(hover_menu_bg))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.set_last_active_markdown_editor(editor_id);
                                this.file_manager_context_menu = None;
                                this.file_manager_options_menu = None;
                                this.terminal_options_menu = None;
                                this.code_editor_options_menu = None;
                                this.markdown_editor_options_menu =
                                    Some(MarkdownEditorOptionsMenu {
                                        editor_id,
                                        active_path: None,
                                        position: event.position,
                                    });
                                cx.notify();
                            }),
                        )
                        .child(
                            svg()
                                .path(ICON_DOTS_VERTICAL)
                                .size(px(15.0))
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .group_hover(md_menu_group, move |s| s.text_color(hover_menu_fg)),
                        ),
                );
            return div()
                .id(ElementId::Name(format!("md-empty-{editor_id}").into()))
                .v_flex()
                .flex_1()
                .size_full()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| {
                    this.set_last_active_markdown_editor(editor_id);
                }))
                .child(empty_toolbar)
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .p_4()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(t(locale, TextKey::MarkdownEditorEmptyHint)),
                )
                .into_any_element();
        }

        let clamped_idx = active_file_index.min(open_files.len().saturating_sub(1));
        let active_path = open_files[clamped_idx].clone();
        let key = (editor_id, active_path.clone());

        if !self.markdown_editors.contains_key(&key) {
            let mut buf = if is_untitled_path(&active_path) {
                let display_name = format_editor_tab_name(&active_path, locale);
                MarkdownBuffer::open_untitled(&display_name, window, cx)
            } else {
                MarkdownBuffer::open(&workspace_root, &active_path, window, cx)
            };
            let obs_key = key.clone();
            let sub = cx.observe(&buf.editor_state, move |this, _, cx| {
                let is_split = {
                    let guard = this.state.layout.lock().expect("mutex layout envenenado");
                    std::iter::once(&guard.main_window)
                        .chain(guard.detached_windows.iter())
                        .flat_map(|w| &w.columns)
                        .flat_map(|c| &c.cells)
                        .flat_map(|cell| &cell.tabs)
                        .find_map(|tab| {
                            tab.markdown_editor_files()
                                .filter(|(id, _, _, _)| *id == editor_id)
                                .map(|(_, _, _, m)| m == MarkdownViewMode::Split)
                        })
                        .unwrap_or(false)
                };
                if is_split
                    && let Some(buf) = this.markdown_editors.get_mut(&obs_key)
                    && buf.sync_preview_to_cursor_line(cx)
                {
                    cx.notify();
                }
            });
            buf._cursor_sync_subscription = Some(sub);
            self.markdown_editors.insert(key.clone(), buf);
        }

        let mut file_tab_elements: Vec<AnyElement> = Vec::with_capacity(open_files.len());
        for (idx, file_path) in open_files.iter().enumerate() {
            let is_active_file = idx == clamped_idx;
            let file_key = (editor_id, file_path.clone());
            let is_file_dirty = self
                .markdown_editors
                .get(&file_key)
                .is_some_and(|b| b.is_dirty(cx));
            let short_name = format_editor_tab_name(file_path, locale);
            let tab_label = if is_file_dirty {
                format!("● {short_name}")
            } else {
                short_name
            };
            let bg = if is_active_file {
                theme.secondary
            } else {
                theme.transparent
            };
            let text_color = if is_active_file {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            let hover_bg = theme.secondary;

            let file_tab_el = div()
                .id(ElementId::Name(format!("md-tab-{editor_id}-{idx}").into()))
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
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_last_active_markdown_editor(editor_id);
                    this.mutate_layout("Archivo Markdown seleccionado", cx, |layout| {
                        layout.select_markdown_editor_file(editor_id, idx)
                    });
                }))
                .child(tab_label)
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("md-tab-close-{editor_id}-{idx}").into(),
                        ))
                        .px_1()
                        .rounded(px(3.0))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.set_last_active_markdown_editor(editor_id);
                            this.request_close_markdown_editor_file(
                                editor_id,
                                idx,
                                None,
                                window,
                                cx,
                            );
                        }))
                        .child("×"),
                )
                .into_any_element();
            file_tab_elements.push(file_tab_el);
        }

        let file_tabs_bar = div()
            .id(ElementId::Name(format!("md-tabs-{editor_id}").into()))
            .h_flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .overflow_x_scroll()
            .children(file_tab_elements);

        if mode == MarkdownViewMode::Split
            && let Some(buf) = self.markdown_editors.get_mut(&key)
        {
            buf.sync_preview_to_cursor_line(cx);
        }

        let (content, editor_state, preview_scroll) = {
            let buf = self
                .markdown_editors
                .get(&key)
                .expect("MarkdownBuffer recién insertado");
            (
                buf.current_content(cx),
                buf.editor_state.clone(),
                buf.preview_scroll.clone(),
            )
        };

        let buf_focused = editor_state.read(cx).focus_handle(cx).is_focused(window);
        if buf_focused {
            self.set_last_active_markdown_editor(editor_id);
        }

        let md_menu_group = SharedString::from(format!("md-menu-btn-{editor_id}"));
        let hover_btn_bg = theme.background;
        let hover_btn_fg = theme.foreground;
        let muted_fg = theme.muted_foreground;
        let key_menu_path = active_path.clone();
        let key_undo = active_path.clone();
        let key_redo = active_path.clone();
        let key_shortcut = active_path.clone();

        let make_divider = || div().w(px(1.0)).h(px(14.0)).mx_0p5().bg(theme.border);

        let undo_group = SharedString::from(format!("md-undo-{editor_id}"));
        let redo_group = SharedString::from(format!("md-redo-{editor_id}"));

        let format_buttons: [(&str, &str, MarkdownFormatAction); 12] = [
            (ICON_FORMAT_BOLD, "Bold", MarkdownFormatAction::Bold),
            (ICON_FORMAT_ITALIC, "Italic", MarkdownFormatAction::Italic),
            (ICON_FORMAT_SIZE, "Heading", MarkdownFormatAction::Heading),
            (
                ICON_FORMAT_STRIKETHROUGH,
                "Strikethrough",
                MarkdownFormatAction::Strikethrough,
            ),
            (
                ICON_FORMAT_LIST_BULLETED,
                "Bulleted list",
                MarkdownFormatAction::BulletedList,
            ),
            (
                ICON_FORMAT_LIST_NUMBERED,
                "Numbered list",
                MarkdownFormatAction::NumberedList,
            ),
            (
                ICON_FORMAT_LIST_CHECKS,
                "Checklist",
                MarkdownFormatAction::Checklist,
            ),
            (
                ICON_FORMAT_QUOTE_CLOSE,
                "Quote",
                MarkdownFormatAction::Quote,
            ),
            (ICON_CODE_TAGS, "Code", MarkdownFormatAction::Code),
            (ICON_TABLE, "Table", MarkdownFormatAction::Table),
            (ICON_LINK_VARIANT, "Link", MarkdownFormatAction::Link),
            (ICON_FILE_IMAGE, "Image", MarkdownFormatAction::Image),
        ];

        let mut fmt_row = div()
            .h_flex()
            .items_center()
            .gap_0p5()
            .child(
                div()
                    .id(ElementId::Name(undo_group.clone()))
                    .group(undo_group.clone())
                    .px_1()
                    .py_0p5()
                    .rounded(px(4.0))
                    .hover(move |s| s.bg(hover_btn_bg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_last_active_markdown_editor(editor_id);
                        this.dispatch_markdown_editor_action(
                            editor_id,
                            &key_undo,
                            base_input::Undo,
                            window,
                            cx,
                        );
                    }))
                    .child(
                        svg()
                            .path(ICON_UNDO)
                            .size(px(15.0))
                            .flex_shrink_0()
                            .text_color(muted_fg)
                            .group_hover(undo_group, move |s| s.text_color(hover_btn_fg)),
                    ),
            )
            .child(
                div()
                    .id(ElementId::Name(redo_group.clone()))
                    .group(redo_group.clone())
                    .px_1()
                    .py_0p5()
                    .rounded(px(4.0))
                    .hover(move |s| s.bg(hover_btn_bg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_last_active_markdown_editor(editor_id);
                        this.dispatch_markdown_editor_action(
                            editor_id,
                            &key_redo,
                            base_input::Redo,
                            window,
                            cx,
                        );
                    }))
                    .child(
                        svg()
                            .path(ICON_REDO)
                            .size(px(15.0))
                            .flex_shrink_0()
                            .text_color(muted_fg)
                            .group_hover(redo_group, move |s| s.text_color(hover_btn_fg)),
                    ),
            )
            .child(make_divider());

        for (btn_idx, (icon_path, label, action)) in format_buttons.into_iter().enumerate() {
            if btn_idx == 4 || btn_idx == 7 {
                fmt_row = fmt_row.child(make_divider());
            }
            let key_fmt = key.clone();
            let btn_group = SharedString::from(format!("md-fmt-{editor_id}-{btn_idx}"));
            fmt_row = fmt_row.child(
                div()
                    .id(ElementId::Name(btn_group.clone()))
                    .group(btn_group.clone())
                    .px_1()
                    .py_0p5()
                    .rounded(px(4.0))
                    .hover(move |s| s.bg(hover_btn_bg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_last_active_markdown_editor(editor_id);
                        if let Some(buf) = this.markdown_editors.get(&key_fmt) {
                            buf.apply_format_action(action, window, cx);
                            this.status_message = format!("Formato aplicado: {label}");
                            cx.notify();
                        }
                    }))
                    .child(
                        svg()
                            .path(icon_path)
                            .size(px(15.0))
                            .flex_shrink_0()
                            .text_color(muted_fg)
                            .group_hover(btn_group, move |s| s.text_color(hover_btn_fg)),
                    ),
            );
        }

        let view_modes: [(MarkdownViewMode, &str, &str, &str); 3] = [
            (MarkdownViewMode::Raw, "raw", "Raw", ICON_FILE_CODE_OUTLINE),
            (
                MarkdownViewMode::Split,
                "split",
                "Split",
                ICON_VIEW_SPLIT_VERTICAL,
            ),
            (
                MarkdownViewMode::Preview,
                "preview",
                "Preview",
                ICON_FILE_DOCUMENT_OUTLINE,
            ),
        ];
        let mut mode_toggle_group = div()
            .h_flex()
            .items_center()
            .p(px(2.0))
            .gap(px(2.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background);
        let hover_inactive_bg = theme.secondary;
        for (target_mode, id_suffix, label, icon_path) in view_modes {
            let is_active = mode == target_mode;
            let btn_group = SharedString::from(format!("md-view-{editor_id}-{id_suffix}"));
            mode_toggle_group = mode_toggle_group.child(
                div()
                    .id(ElementId::Name(btn_group.clone()))
                    .group(btn_group.clone())
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(3.5))
                    .when(is_active, |s| s.bg(theme.primary))
                    .when(!is_active, |s| s.hover(move |h| h.bg(hover_inactive_bg)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_last_active_markdown_editor(editor_id);
                        this.mutate_layout(format!("Vista Markdown: {label}"), cx, |layout| {
                            layout.set_markdown_mode_by_id(editor_id, target_mode)
                        });
                    }))
                    .child(
                        svg()
                            .path(icon_path)
                            .size(px(14.0))
                            .flex_shrink_0()
                            .text_color(if is_active {
                                theme.primary_foreground
                            } else {
                                muted_fg
                            })
                            .when(!is_active, |el| {
                                el.group_hover(btn_group, move |s| s.text_color(hover_btn_fg))
                            }),
                    ),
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
                    .gap_1()
                    .child(
                        div()
                            .id(ElementId::Name(md_menu_group.clone()))
                            .group(md_menu_group.clone())
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(hover_btn_bg))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.set_last_active_markdown_editor(editor_id);
                                    this.file_manager_context_menu = None;
                                    this.file_manager_options_menu = None;
                                    this.terminal_options_menu = None;
                                    this.code_editor_options_menu = None;
                                    this.markdown_editor_options_menu =
                                        Some(MarkdownEditorOptionsMenu {
                                            editor_id,
                                            active_path: Some(key_menu_path.clone()),
                                            position: event.position,
                                        });
                                    cx.notify();
                                }),
                            )
                            .child(
                                svg()
                                    .path(ICON_DOTS_VERTICAL)
                                    .size(px(15.0))
                                    .flex_shrink_0()
                                    .text_color(muted_fg)
                                    .group_hover(md_menu_group, move |s| {
                                        s.text_color(hover_btn_fg)
                                    }),
                            ),
                    )
                    .child(make_divider())
                    .child(fmt_row),
            )
            .child(mode_toggle_group);

        let appearance = *self
            .state
            .appearance_preference
            .lock()
            .expect("mutex appearance envenenado");
        let md_theme = build_markdown_theme(appearance, window, cx);

        let preview_blocks = split_markdown_blocks(&content);
        let preview_style = TextViewStyle {
            highlight_theme: md_theme.highlight_theme.clone(),
            table: StyleRefinement::default().bg(md_theme.table),
            is_dark: md_theme.mode.is_dark(),
            ..Default::default()
        };

        let viewport_h = preview_scroll.bounds().size.height;
        let bottom_spacer_h = if viewport_h > px(0.0) {
            viewport_h * 0.65
        } else {
            px(320.0)
        };

        let preview_pane = div()
            .id(ElementId::Name(format!("md-preview-{editor_id}").into()))
            .track_scroll(&preview_scroll)
            .v_flex()
            .gap_3()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .p_4()
            .bg(md_theme.background)
            .text_color(md_theme.foreground)
            .overflow_y_scroll()
            .children(preview_blocks.into_iter().enumerate().map(|(block_idx, block)| {
                div().w_full().child(
                    TextView::markdown(
                        ElementId::Name(format!("md-tv-{editor_id}-{block_idx}").into()),
                        block.markdown,
                    )
                    .style(preview_style.clone()),
                )
            }))
            .child(div().w_full().h(bottom_spacer_h).flex_shrink_0());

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
                        .border_color(md_theme.border)
                        .child(editor_pane),
                )
                .child(preview_pane)
                .into_any_element(),
        };
        let themed_body = ScopedThemeElement::new(md_theme, body);

        div()
            .id(ElementId::Name(format!("md-wrap-{editor_id}").into()))
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| {
                this.set_last_active_markdown_editor(editor_id);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                this.set_last_active_markdown_editor(editor_id);
                let cmd_or_ctrl =
                    event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if cmd_or_ctrl && event.keystroke.key.as_str() == "s" {
                    this.save_markdown_editor_file(editor_id, key_shortcut.clone(), cx);
                }
            }))
            .child(file_tabs_bar)
            .child(toolbar)
            .child(themed_body)
            .into_any_element()
    }

    fn render_cell(
        &mut self,
        cell: &GridCellNode,
        normalized_height_grow: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let cell_id = cell.id;
        let active_idx = cell
            .active_tab_index
            .min(cell.tabs.len().saturating_sub(1));
        let active_tab = cell.tabs.get(active_idx).cloned();

        let active_code_editor_id = active_tab.as_ref().and_then(|t| t.code_editor_id());
        let active_md_editor_id = active_tab.as_ref().and_then(|t| t.markdown_editor_id());
        let mut cell_box = div()
            .v_flex()
            .w_full()
            .min_h_0()
            .flex_basis(px(0.0))
            .overflow_hidden()
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| {
                this.active_cell_id = Some(cell_id);
                if let Some(ed_id) = active_code_editor_id {
                    this.set_last_active_code_editor(ed_id);
                }
                if let Some(md_id) = active_md_editor_id {
                    this.set_last_active_markdown_editor(md_id);
                }
            }));
        cell_box.style().flex_grow = Some(normalized_height_grow);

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
            let tab_title = tab.display_title();
            let drag_tab = DraggedTab {
                source_cell_id: cell_id,
                tab_index: idx,
                title: tab_title.clone(),
                tab: tab.clone(),
            };
            let cross_drag_slot = Arc::clone(&self.state.cross_window_drag_tab);
            let drop_indicator_color = theme.primary;

            let tab_editor_id = tab.code_editor_id();
            let tab_md_editor_id = tab.markdown_editor_id();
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
                    this.active_cell_id = Some(cell_id);
                    if let Some(ed_id) = tab_editor_id {
                        this.set_last_active_code_editor(ed_id);
                    }
                    if let Some(md_id) = tab_md_editor_id {
                        this.set_last_active_markdown_editor(md_id);
                    }
                    this.mutate_layout("Pestaña seleccionada", cx, |layout| {
                        layout.select_tab(cell_id, idx)
                    });
                }))
                .on_drag(drag_tab, |dragged, _, _, cx| {
                    cx.new(|_| DraggedTabPreview {
                        title: dragged.title.clone(),
                    })
                })
                .external_drag_payload::<DraggedTab>(move |dragged, _, _| {
                    create_tab_drag_marker(dragged, &cross_drag_slot)
                })
                .drag_over::<DraggedTab>(move |style, _, _, _| {
                    style.border_l_2().border_color(drop_indicator_color)
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                    cx.stop_propagation();
                    this.handle_tab_reorder_drop(dragged, cell_id, idx, cx);
                }))
                .child(tab_title)
                .child(
                    div()
                        .id(ElementId::Name(format!("close-tab-{cell_id}-{idx}").into()))
                        .px_1()
                        .rounded(px(3.0))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.active_cell_id = Some(cell_id);
                            this.close_tab_in_window(cell_id, idx, "Pestaña cerrada", window, cx);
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

        let drop_accent = theme.accent;
        let is_active_cell = self.active_cell_id == Some(cell_id);
        let header_bg = if is_active_cell {
            theme.secondary
        } else {
            theme.background
        };
        let header = div()
            .h_flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(header_bg)
            .drag_over::<DraggedFile>(move |style, _, _, _| style.bg(drop_accent))
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(drop_accent))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_accent))
            .on_drop(cx.listener(move |this, dragged: &DraggedFile, _, cx| {
                this.open_dropped_file_in_cell(dragged, cell_id, cx);
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.handle_tab_drop(dragged, cell_id, cx);
            }))
            .on_drop(cx.listener(move |this, external: &ExternalPaths, _, cx| {
                this.handle_external_drop(external, cell_id, cx);
            }))
            .child(tabs_row)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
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
            Some(ref tab @ ToolTab::CodeEditor { .. }) => {
                let (editor_id, open_files, active_file_index) = tab
                    .code_editor_files()
                    .expect("CodeEditor debe devolver sus archivos");
                self.render_code_editor_body(
                    editor_id,
                    open_files,
                    active_file_index,
                    window,
                    cx,
                )
            }
            Some(ref tab @ ToolTab::MarkdownEditor { .. }) => {
                let (editor_id, open_files, active_file_index, mode) = tab
                    .markdown_editor_files()
                    .expect("MarkdownEditor debe devolver sus archivos");
                self.render_markdown_editor_body(
                    editor_id,
                    open_files,
                    active_file_index,
                    mode,
                    window,
                    cx,
                )
            }
            Some(ToolTab::FileManager {
                current_path,
                view_mode,
                expanded_dirs,
            }) => self.render_file_manager_body(
                cell_id,
                active_idx,
                current_path,
                view_mode,
                expanded_dirs,
                cx,
            ),
            Some(ToolTab::Terminal { pty_id, cwd, .. }) => {
                self.render_terminal_body(cell_id, pty_id, cwd, window, cx)
            }
            Some(ToolTab::ProcessOrchestrator { .. }) => self.render_process_orchestrator_body(cx),
            Some(ToolTab::RestClient { .. }) => self.render_rest_client_body(cell_id, window, cx),
            Some(ToolTab::ChromiumBrowser { url, debug_port }) => {
                self.render_cdp_panel_body(cell_id, url, debug_port, window, cx)
            }
            Some(ToolTab::GitVisual { .. }) => self.render_git_visual_body(cell_id, window, cx),
            Some(ToolTab::DockerManager) => self.render_docker_manager_body(cell_id, cx),
            Some(ToolTab::DatabaseClient { .. }) => {
                self.render_database_body(cell_id, window, cx)
            }
            Some(ToolTab::MobileEmulator { .. }) => {
                self.render_mobile_emulator_body(cell_id, cx)
            }
            Some(ToolTab::MediaPdfViewer { path }) => {
                self.render_media_viewer_body(cell_id, path, window, cx)
            }
            None => div()
                .flex_1()
                .p_4()
                .child(t(self.state.locale, TextKey::EmptyCell))
                .into_any_element(),
        };

        let mut body_wrapper = div()
            .v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(drop_accent))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_accent))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.handle_tab_drop(dragged, cell_id, cx);
            }))
            .on_drop(cx.listener(move |this, external: &ExternalPaths, _, cx| {
                this.handle_external_drop(external, cell_id, cx);
            }))
            .child(body);

        if !is_terminal_or_chat {
            body_wrapper = body_wrapper.on_drop(cx.listener(
                move |this, dragged: &DraggedFile, _, cx| {
                    this.open_dropped_file_in_cell(dragged, cell_id, cx);
                },
            ));
        }

        let cell_el = cell_box.child(header);

        let bottom_hover_bg = theme.primary;
        let bottom_split_zone = div()
            .id(ElementId::Name(format!("cell-bottom-split-{cell_id}").into()))
            .h(px(10.0))
            .min_h(px(10.0))
            .w_full()
            .flex_shrink_0()
            .rounded(px(4.0))
            .bg(theme.transparent)
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(bottom_hover_bg))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(bottom_hover_bg))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.handle_tab_split_below_drop(dragged, cell_id, cx);
            }))
            .on_drop(cx.listener(move |this, external: &ExternalPaths, _, cx| {
                this.handle_external_split_below_drop(external, cell_id, cx);
            }));

        cell_el.child(body_wrapper).child(bottom_split_zone)
    }
}

impl Render for TilingGridView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (window_exists, columns) = {
            let guard = self.state.layout.lock().expect("mutex layout envenenado");
            let exists = guard.window_by_id(self.target_window_id).is_some();
            let cols_vec = guard
                .window_by_id(self.target_window_id)
                .map(|w| w.columns.clone())
                .unwrap_or_default();
            (exists, cols_vec)
        };

        if !self.is_main_window && (!window_exists || columns.is_empty()) {
            window.defer(cx, |window, _| {
                window.remove_window();
            });
            return div().id("win-empty").size_full();
        }

        let target_window_id = self.target_window_id;

        // Persiste el grid activo cuando cambia (se restaura al reabrir la aplicación).
        if self.active_cell_id != self.persisted_active_cell_id {
            if let Some(active_id) = self.active_cell_id {
                let storage = self.state.storage.clone();
                let key = format!("active_cell:{target_window_id}");
                self.state.runtime.spawn(async move {
                    let _ = storage.set_setting(&key, &active_id.to_string()).await;
                });
            }
            self.persisted_active_cell_id = self.active_cell_id;
        }

        let total_col_weight: f32 = columns
            .iter()
            .map(|c| c.width_weight.max(0.05))
            .sum::<f32>()
            .max(0.05);
        let mut col_elements: Vec<AnyElement> = Vec::with_capacity(columns.len() * 2);
        for (col_idx, col) in columns.iter().enumerate() {
            let total_cell_weight: f32 = col
                .cells
                .iter()
                .map(|c| c.height_weight.max(0.05))
                .sum::<f32>()
                .max(0.05);
            let mut cell_elements: Vec<AnyElement> = Vec::with_capacity(col.cells.len() * 2);
            for (cell_idx, cell) in col.cells.iter().enumerate() {
                let height_grow = (cell.height_weight.max(0.05) / total_cell_weight) * 100.0;
                cell_elements.push(
                    self.render_cell(cell, height_grow, window, cx)
                        .into_any_element(),
                );
                if cell_idx + 1 < col.cells.len() {
                    let top_id = cell.id;
                    let bottom_id = col.cells[cell_idx + 1].id;
                    let hover_bg = theme.primary;
                    let divider = div()
                        .id(ElementId::Name(
                            format!("row-resize-{top_id}-{bottom_id}").into(),
                        ))
                        .h(px(6.0))
                        .min_h(px(6.0))
                        .w_full()
                        .flex_shrink_0()
                        .rounded(px(3.0))
                        .cursor_row_resize()
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.active_resize = Some(ActiveResize {
                                    axis: ResizeAxis::Cell { top_id, bottom_id },
                                    last_mouse_pos: event.position,
                                });
                            }),
                        )
                        .into_any_element();
                    cell_elements.push(divider);
                }
            }

            let mut col_box = div()
                .v_flex()
                .h_full()
                .min_w_0()
                .min_h_0()
                .flex_basis(px(0.0))
                .children(cell_elements);
            col_box.style().flex_grow =
                Some((col.width_weight.max(0.05) / total_col_weight) * 100.0);
            col_elements.push(col_box.into_any_element());

            if col_idx + 1 < columns.len() {
                let left_id = col.id;
                let right_id = columns[col_idx + 1].id;
                let hover_bg = theme.primary;
                let col_divider = div()
                    .id(ElementId::Name(
                        format!("col-resize-{left_id}-{right_id}").into(),
                    ))
                    .w(px(6.0))
                    .min_w(px(6.0))
                    .h_full()
                    .flex_shrink_0()
                    .rounded(px(3.0))
                    .cursor_col_resize()
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.active_resize = Some(ActiveResize {
                                axis: ResizeAxis::Column { left_id, right_id },
                                last_mouse_pos: event.position,
                            });
                        }),
                    )
                    .into_any_element();
                col_elements.push(col_divider);
            }
        }

        let edge_hover_bg = theme.primary;

        let left_edge = div()
            .id(ElementId::Name(
                format!("edge-left-{target_window_id}").into(),
            ))
            .absolute()
            .top_2()
            .bottom_2()
            .left_0()
            .w(px(8.0))
            .rounded(px(4.0))
            .bg(theme.transparent)
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(edge_hover_bg))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(edge_hover_bg))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                this.handle_tab_edge_drop(dragged, ColumnInsertEdge::Left, cx);
            }))
            .on_drop(cx.listener(|this, external: &ExternalPaths, _, cx| {
                this.handle_external_edge_drop(external, ColumnInsertEdge::Left, cx);
            }));

        let right_edge = div()
            .id(ElementId::Name(
                format!("edge-right-{target_window_id}").into(),
            ))
            .absolute()
            .top_2()
            .bottom_2()
            .right_0()
            .w(px(8.0))
            .rounded(px(4.0))
            .bg(theme.transparent)
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(edge_hover_bg))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(edge_hover_bg))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                this.handle_tab_edge_drop(dragged, ColumnInsertEdge::Right, cx);
            }))
            .on_drop(cx.listener(|this, external: &ExternalPaths, _, cx| {
                this.handle_external_edge_drop(external, ColumnInsertEdge::Right, cx);
            }));

        let grid_body = div()
            .relative()
            .h_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .p_2()
            .bg(theme.background)
            .child(left_edge)
            .children(col_elements)
            .child(right_edge);

        let bottom_bar = div()
            .h_flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.title_bar)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(format!("Workspace: {}", self.state.workspace_id))
            .child(self.status_message.clone())
            .child(match &self.state.mcp_addr {
                Some(addr) => format!("MCP: {addr} · SQLite: {}", self.state.db_path.display()),
                None => format!("SQLite: {}", self.state.db_path.display()),
            });

        let palette_overlay: Option<AnyElement> = self.palette.as_ref().map(|pal| {
            let entries = pal.filtered_entries(self.state.locale, cx);
            let top_action = entries.first().map(|e| e.action.clone());
            let mode = pal.mode;
            let query_input = pal.query_input.clone();

            let entry_rows: Vec<AnyElement> = entries
                .into_iter()
                .enumerate()
                .map(|(idx, entry)| {
                    let act = entry.action.clone();
                    div()
                        .id(ElementId::Name(format!("pal-row-{idx}").into()))
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(px(4.0))
                        .bg(if idx == 0 {
                            theme.secondary
                        } else {
                            theme.transparent
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.execute_palette_action(act.clone(), window, cx);
                        }))
                        .child(
                            div()
                                .v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(theme.foreground)
                                        .truncate()
                                        .child(entry.title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(entry.subtitle),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.background)
                                .text_xs()
                                .text_color(theme.primary)
                                .child(entry.badge),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .id("palette-backdrop")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.0))
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.palette = None;
                        window.focus(&this.root_focus_handle, cx);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("palette-card")
                        .occlude()
                        .v_flex()
                        .w(px(540.0))
                        .max_h(px(440.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(theme.primary)
                        .bg(theme.background)
                        .shadow_lg()
                        .on_scroll(|_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(theme.border)
                                .bg(theme.secondary)
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new("pal-mode-cmd")
                                                .xsmall()
                                                .label(if mode == PaletteMode::Commands {
                                                    "● Comandos (⌘K)"
                                                } else {
                                                    "Comandos (⌘K)"
                                                })
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.palette = None;
                                                    this.open_palette(
                                                        PaletteMode::Commands,
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new("pal-mode-file")
                                                .xsmall()
                                                .label(if mode == PaletteMode::QuickOpen {
                                                    "● Archivos (⌘P)"
                                                } else {
                                                    "Archivos (⌘P)"
                                                })
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.palette = None;
                                                    this.open_palette(
                                                        PaletteMode::QuickOpen,
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        ),
                                )
                                .child(
                                    Button::new("pal-close")
                                        .xsmall()
                                        .ghost()
                                        .label("Esc ×")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.palette = None;
                                            window.focus(&this.root_focus_handle, cx);
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .p_2()
                                .border_b_1()
                                .border_color(theme.border)
                                .child(div().flex_1().min_w_0().child(Input::new(&query_input)))
                                .when_some(top_action, |el, act| {
                                    el.child(
                                        Button::new("pal-run-top")
                                            .small()
                                            .primary()
                                            .label("Abrir")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.execute_palette_action(act.clone(), window, cx);
                                            })),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id("palette-list-scroll")
                                .v_flex()
                                .flex_1()
                                .min_h_0()
                                .max_h(px(330.0))
                                .overflow_y_scroll()
                                .p_1()
                                .gap_1()
                                .children(entry_rows),
                        ),
                )
                .into_any_element()
        });

        let fm_context_overlay: Option<AnyElement> =
            self.file_manager_context_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let menu_tab_index = menu.tab_index;
                let target_dir_folder = menu.target_dir.clone();
                let target_dir_file = menu.target_dir.clone();
                let target_dir_delete = menu.target_dir.clone();
                let target_file = menu.target_file.clone();
                let target_folder = menu.target_folder.clone();
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y).max(8.0);
                let is_es = self.state.locale == Locale::Es;
                let lbl_folder = if is_es { "Crear carpeta" } else { "New Folder" };
                let lbl_file = if is_es { "Crear archivo" } else { "New File" };
                let lbl_open_terminal = if is_es {
                    "Abrir terminal"
                } else {
                    "Open Terminal"
                };
                let lbl_delete = if is_es {
                    "Eliminar archivo"
                } else {
                    "Delete File"
                };

                div()
                    .id("fm-ctx-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.file_manager_context_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.file_manager_context_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("fm-ctx-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(190.0))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("fm-ctx-new-folder")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let input = cx.new(|cx| {
                                            InputState::new(window, cx)
                                                .placeholder("Nombre de carpeta...")
                                        });
                                        this.file_manager_context_menu = None;
                                        this.file_manager_create_prompt =
                                            Some(FileManagerCreatePrompt {
                                                cell_id: menu_cell_id,
                                                target_dir: target_dir_folder.clone(),
                                                is_dir: true,
                                                input,
                                                error: None,
                                            });
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_FOLDER_PLUS_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.foreground),
                                    )
                                    .child(lbl_folder),
                            )
                            .child(
                                div()
                                    .id("fm-ctx-new-file")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let input = cx.new(|cx| {
                                            InputState::new(window, cx)
                                                .placeholder("Nombre de archivo...")
                                        });
                                        this.file_manager_context_menu = None;
                                        this.file_manager_create_prompt =
                                            Some(FileManagerCreatePrompt {
                                                cell_id: menu_cell_id,
                                                target_dir: target_dir_file.clone(),
                                                is_dir: false,
                                                input,
                                                error: None,
                                            });
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_FILE_PLUS_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.foreground),
                                    )
                                    .child(lbl_file),
                            )
                            .when_some(target_file, |el, file_path| {
                                el.child(div().h(px(1.0)).my_0p5().bg(theme.border))
                                    .child(
                                        div()
                                            .id("fm-ctx-delete-file")
                                            .h_flex()
                                            .items_center()
                                            .gap_2()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(4.0))
                                            .text_xs()
                                            .text_color(theme.danger)
                                            .hover(move |s| s.bg(hover_item_bg))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.file_manager_context_menu = None;
                                                this.file_manager_delete_confirm =
                                                    Some(FileManagerDeleteConfirm {
                                                        cell_id: menu_cell_id,
                                                        tab_index: menu_tab_index,
                                                        file_path: file_path.clone(),
                                                        parent_dir: target_dir_delete.clone(),
                                                        error: None,
                                                    });
                                                cx.notify();
                                            }))
                                            .child(
                                                svg()
                                                    .path(ICON_FILE_MINUS)
                                                    .size(px(14.0))
                                                    .flex_shrink_0()
                                                    .text_color(theme.danger),
                                            )
                                            .child(lbl_delete),
                                    )
                            })
                            .when_some(target_folder, |el, folder_path| {
                                el.child(div().h(px(1.0)).my_0p5().bg(theme.border))
                                    .child(
                                        div()
                                            .id("fm-ctx-open-terminal")
                                            .h_flex()
                                            .items_center()
                                            .gap_2()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(4.0))
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .hover(move |s| s.bg(hover_item_bg))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let pty_id = Uuid::new_v4();
                                                let _ = this
                                                    .state
                                                    .pty_manager
                                                    .get_or_spawn(pty_id, &folder_path);
                                                let tab = ToolTab::Terminal {
                                                    pty_id,
                                                    title: "Terminal".into(),
                                                    cwd: Some(
                                                        folder_path.to_string_lossy().into_owned(),
                                                    ),
                                                };
                                                let folder_display =
                                                    folder_path.display().to_string();
                                                this.file_manager_context_menu = None;
                                                this.mutate_layout(
                                                    format!("Terminal abierta en: {folder_display}"),
                                                    cx,
                                                    |layout| layout.add_tab(menu_cell_id, tab),
                                                );
                                            }))
                                            .child(
                                                svg()
                                                    .path(ICON_CONSOLE)
                                                    .size(px(14.0))
                                                    .flex_shrink_0()
                                                    .text_color(theme.foreground),
                                            )
                                            .child(lbl_open_terminal),
                                    )
                            }),
                    )
                    .into_any_element()
            });

        let fm_options_overlay: Option<AnyElement> =
            self.file_manager_options_menu.as_ref().map(|menu| {
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_w = 240.0_f32;
                let menu_x = (f32::from(pos.x) - menu_w + 16.0).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let is_es = self.state.locale == Locale::Es;
                let show_hidden = self.file_manager_show_hidden;
                let lbl_add_dir = if is_es {
                    "Agregar directorio al workspace"
                } else {
                    "Add directory to workspace"
                };
                let lbl_hidden = if is_es {
                    if show_hidden {
                        "Ocultar archivos con punto"
                    } else {
                        "Mostrar archivos con punto"
                    }
                } else if show_hidden {
                    "Hide dot files"
                } else {
                    "Show dot files"
                };

                div()
                    .id("fm-opts-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.file_manager_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.file_manager_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("fm-opts-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("fm-opts-add-dir")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.file_manager_options_menu = None;
                                        let rx = cx.prompt_for_paths(PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: true,
                                            prompt: Some("Añadir".into()),
                                        });
                                        cx.spawn_in(window, async move |view, cx| {
                                            if let Ok(Ok(Some(paths))) = rx.await {
                                                let _ = view.update_in(cx, |this, _, cx| {
                                                    let mut added = 0usize;
                                                    let mut new_entries = Vec::new();
                                                    if let Ok(mut folders) =
                                                        this.state.workspace_folders.lock()
                                                    {
                                                        for dir in paths {
                                                            let canon = std::fs::canonicalize(&dir)
                                                                .unwrap_or(dir);
                                                            if folders.iter().any(|(_, p)| {
                                                                std::fs::canonicalize(p)
                                                                    .unwrap_or_else(|_| p.clone())
                                                                    == canon
                                                            }) {
                                                                continue;
                                                            }
                                                            let base_label = canon
                                                                .file_name()
                                                                .and_then(|n| n.to_str())
                                                                .unwrap_or("repo")
                                                                .to_string();
                                                            let mut label = base_label.clone();
                                                            let mut suffix = 2usize;
                                                            while folders
                                                                .iter()
                                                                .any(|(l, _)| l == &label)
                                                            {
                                                                label = format!(
                                                                    "{base_label}-{suffix}"
                                                                );
                                                                suffix += 1;
                                                            }
                                                            folders.push((
                                                                label.clone(),
                                                                canon.clone(),
                                                            ));
                                                            new_entries.push((label, canon));
                                                            added += 1;
                                                        }
                                                    }
                                                    if added > 0 {
                                                        if let Some(cfg_path) =
                                                            &this.state.workspace_config_path
                                                            && let Ok(mut cfg) =
                                                                WorkspaceConfig::load_from_file(
                                                                    cfg_path,
                                                                )
                                                        {
                                                            for (id, path) in new_entries {
                                                                cfg.repositories.push(
                                                                    RepositoryConfig {
                                                                        id,
                                                                        path: path
                                                                            .to_string_lossy()
                                                                            .into_owned(),
                                                                        base_branch: "main".into(),
                                                                        pr_target_branch: None,
                                                                    },
                                                                );
                                                            }
                                                            let _ = cfg.save_to_file(cfg_path);
                                                        }
                                                        this.state
                                                            .layout_revision
                                                            .fetch_add(1, Ordering::Relaxed);
                                                        this.status_message = format!(
                                                            "Directorios agregados: {added}"
                                                        );
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_FOLDER_PLUS_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.foreground),
                                    )
                                    .child(lbl_add_dir),
                            )
                            .child(
                                div()
                                    .id("fm-opts-toggle-hidden")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.file_manager_show_hidden =
                                            !this.file_manager_show_hidden;
                                        this.file_manager_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_FILE_CODE_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(if show_hidden {
                                                theme.primary
                                            } else {
                                                theme.muted_foreground
                                            }),
                                    )
                                    .child(lbl_hidden),
                            ),
                    )
                    .into_any_element()
            });

        let rest_sidebar_mode_menu_overlay: Option<AnyElement> =
            self.rest_sidebar_mode_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let is_es = self.state.locale == Locale::Es;
                let menu_w = 160.0_f32;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let current_mode = self
                    .rest_clients
                    .get(&menu_cell_id)
                    .map(|st| st.sidebar_mode)
                    .unwrap_or_default();

                let mode_items: Vec<AnyElement> = RestSidebarMode::ALL
                    .into_iter()
                    .map(|mode| {
                        let is_current = current_mode == mode;
                        div()
                            .id(ElementId::Name(
                                format!("rest-mode-opt-{}", mode.label(false)).into(),
                            ))
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .text_xs()
                            .bg(if is_current {
                                theme.secondary
                            } else {
                                theme.transparent
                            })
                            .text_color(if is_current {
                                theme.primary
                            } else {
                                theme.foreground
                            })
                            .hover(move |s| s.bg(hover_item_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rest_sidebar_mode_menu = None;
                                this.persist_all_rest_variable_stores(menu_cell_id, cx);
                                if let Some(st) = this.rest_clients.get_mut(&menu_cell_id) {
                                    st.sidebar_mode = mode;
                                }
                                cx.notify();
                            }))
                            .child(mode.label(is_es))
                            .into_any_element()
                    })
                    .collect();

                div()
                    .id("rest-sidebar-mode-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_sidebar_mode_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_sidebar_mode_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-sidebar-mode-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .children(mode_items),
                    )
                    .into_any_element()
            });

        let rest_import_menu_overlay: Option<AnyElement> =
            self.rest_import_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_w = 180.0_f32;
                let menu_x = (f32::from(pos.x) - menu_w + 16.0).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;

                div()
                    .id("rest-import-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_import_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_import_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-import-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("rest-import-openapi")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.rest_import_menu = None;
                                        let url_input = cx.new(|cx| {
                                            InputState::new(window, cx)
                                                .placeholder("openapi.json")
                                        });
                                        let fh = url_input.read(cx).focus_handle(cx);
                                        this.rest_openapi_import_modal =
                                            Some(RestOpenApiImportModal {
                                                cell_id: menu_cell_id,
                                                url_input,
                                                sync: false,
                                                loading: false,
                                                error: None,
                                            });
                                        window.focus(&fh, cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_IMPORT)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.foreground),
                                    )
                                    .child("From OpenAPI"),
                            ),
                    )
                    .into_any_element()
            });

        let rest_openapi_import_modal_overlay: Option<AnyElement> =
            self.rest_openapi_import_modal.as_ref().map(|modal| {
                let modal_cell_id = modal.cell_id;
                let url_input = modal.url_input.clone();
                let url_input_submit = url_input.clone();
                let sync_enabled = modal.sync;
                let loading = modal.loading;
                let err_msg = modal.error.clone();
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es {
                    "Importar desde OpenAPI"
                } else {
                    "Import from OpenAPI"
                };
                let subtitle = if is_es {
                    "Ingresa la URL del JSON OpenAPI/Swagger:"
                } else {
                    "Enter the OpenAPI/Swagger JSON URL:"
                };
                let lbl_cancel = if is_es { "Cancelar" } else { "Cancel" };
                let lbl_import = if loading {
                    if is_es { "Importando..." } else { "Importing..." }
                } else if is_es {
                    "Importar"
                } else {
                    "Import"
                };

                div()
                    .id("rest-openapi-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this
                                .rest_openapi_import_modal
                                .as_ref()
                                .is_some_and(|m| !m.loading)
                            {
                                this.rest_openapi_import_modal = None;
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        div()
                            .id("rest-openapi-modal")
                            .occlude()
                            .v_flex()
                            .w(px(440.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(subtitle),
                            )
                            .child(Input::new(&url_input).small())
                            .child(
                                Checkbox::new("rest-openapi-sync")
                                    .checked(sync_enabled)
                                    .label(if is_es {
                                        "Sincronizar al abrir el cliente REST"
                                    } else {
                                        "Sync when opening REST Client"
                                    })
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(m) = this.rest_openapi_import_modal.as_mut() {
                                            m.sync = *checked;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("rest-openapi-cancel")
                                            .small()
                                            .outline()
                                            .label(lbl_cancel)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rest_openapi_import_modal = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("rest-openapi-submit")
                                            .small()
                                            .primary()
                                            .label(lbl_import)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if this
                                                    .rest_openapi_import_modal
                                                    .as_ref()
                                                    .is_some_and(|m| m.loading)
                                                {
                                                    return;
                                                }
                                                let url = url_input_submit
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if url.is_empty() {
                                                    if let Some(m) =
                                                        this.rest_openapi_import_modal.as_mut()
                                                    {
                                                        m.error = Some(if is_es {
                                                            "Ingresa una URL válida.".into()
                                                        } else {
                                                            "Enter a valid URL.".into()
                                                        });
                                                    }
                                                    cx.notify();
                                                    return;
                                                }
                                                if let Some(m) =
                                                    this.rest_openapi_import_modal.as_mut()
                                                {
                                                    m.loading = true;
                                                    m.error = None;
                                                }
                                                let (tx, rx) =
                                                    tokio::sync::oneshot::channel();
                                                this.state.runtime.spawn(async move {
                                                    let res = import_openapi_from_url(
                                                        &url,
                                                        sync_enabled,
                                                    )
                                                    .await
                                                    .map_err(|e| e.to_string());
                                                    let _ = tx.send(res);
                                                });
                                                cx.spawn_in(window, async move |view, cx| {
                                                    if let Ok(res) = rx.await {
                                                        let _ = view.update_in(
                                                            cx,
                                                            |this, _, cx| {
                                                                match res {
                                                                    Ok(imported) => {
                                                                        let req_count = imported
                                                                            .requests
                                                                            .len();
                                                                        if let Some(st) = this
                                                                            .rest_clients
                                                                            .get_mut(&modal_cell_id)
                                                                        {
                                                                            st.expanded_groups
                                                                                .insert(
                                                                                    imported
                                                                                        .root_group_id
                                                                                        .clone(),
                                                                                );
                                                                            st.groups.extend(
                                                                                imported.groups,
                                                                            );
                                                                            st.requests.extend(
                                                                                imported.requests,
                                                                            );
                                                                        }
                                                                        this.persist_rest_state_to_workspace_config(modal_cell_id);
                                                                        this.persist_rest_expanded_groups(modal_cell_id);
                                                                        this.rest_openapi_import_modal = None;
                                                                        this.status_message = if is_es {
                                                                            format!("Importadas {req_count} consultas desde OpenAPI")
                                                                        } else {
                                                                            format!("Imported {req_count} requests from OpenAPI")
                                                                        };
                                                                    }
                                                                    Err(err) => {
                                                                        if let Some(m) = this
                                                                            .rest_openapi_import_modal
                                                                            .as_mut()
                                                                        {
                                                                            m.loading = false;
                                                                            m.error = Some(err);
                                                                        }
                                                                    }
                                                                }
                                                                cx.notify();
                                                            },
                                                        );
                                                    }
                                                })
                                                .detach();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let rest_body_kind_menu_overlay: Option<AnyElement> =
            self.rest_body_kind_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let is_es = self.state.locale == Locale::Es;
                let menu_w = 185.0_f32;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let active_kind = self
                    .rest_clients
                    .get(&menu_cell_id)
                    .and_then(|st| st.current_session())
                    .map(|t| t.body_kind);

                let kind_items: Vec<AnyElement> = RestBodyKind::ALL
                    .into_iter()
                    .map(|kind| {
                        let is_current = active_kind == Some(kind);
                        div()
                            .id(ElementId::Name(
                                format!("rest-body-kind-opt-{}", kind.as_str()).into(),
                            ))
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .text_xs()
                            .bg(if is_current {
                                theme.secondary
                            } else {
                                theme.transparent
                            })
                            .text_color(if is_current {
                                theme.primary
                            } else {
                                theme.foreground
                            })
                            .hover(move |s| s.bg(hover_item_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.rest_body_kind_menu = None;
                                let updated =
                                    if let Some(st) = this.rest_clients.get_mut(&menu_cell_id) {
                                        if let Some(tab) = st.current_session_mut() {
                                            tab.set_body_kind(kind, window, cx);
                                        }
                                        st.sync_active_tab(cx)
                                    } else {
                                        None
                                    };
                                if updated.is_some() {
                                    this.persist_rest_state_to_workspace_config(menu_cell_id);
                                }
                                cx.notify();
                            }))
                            .child(kind.label(is_es))
                            .into_any_element()
                    })
                    .collect();

                div()
                    .id("rest-body-kind-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_body_kind_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_body_kind_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-body-kind-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .children(kind_items),
                    )
                    .into_any_element()
            });

        let rest_delete_confirm_overlay: Option<AnyElement> =
            self.rest_delete_confirm.as_ref().map(|confirm| {
                let cell_id = confirm.cell_id;
                let target = confirm.target.clone();
                let item_name = confirm.name.clone();
                let is_es = self.state.locale == Locale::Es;
                let (title, prompt_text) = match (&target, is_es) {
                    (RestEditTarget::Group(_), true) => (
                        "Eliminar grupo",
                        format!("¿Deseas eliminar el grupo \"{item_name}\" y sus consultas?"),
                    ),
                    (RestEditTarget::Group(_), false) => (
                        "Delete Group",
                        format!("Are you sure you want to delete group \"{item_name}\" and its requests?"),
                    ),
                    (RestEditTarget::Request(_), true) => (
                        "Eliminar consulta",
                        format!("¿Deseas eliminar \"{item_name}\"?"),
                    ),
                    (RestEditTarget::Request(_), false) => (
                        "Delete Request",
                        format!("Are you sure you want to delete \"{item_name}\"?"),
                    ),
                    (RestEditTarget::VariableStore(_), true) => (
                        "Eliminar almacén",
                        format!("¿Deseas eliminar el almacén \"{item_name}\" y sus variables?"),
                    ),
                    (RestEditTarget::VariableStore(_), false) => (
                        "Delete Store",
                        format!("Are you sure you want to delete store \"{item_name}\" and its variables?"),
                    ),
                };
                let lbl_no = "No";
                let lbl_yes = if is_es { "Sí" } else { "Yes" };

                div()
                    .id("rest-delete-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_delete_confirm = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_delete_confirm = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-delete-modal")
                            .occlude()
                            .v_flex()
                            .w(px(380.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(prompt_text),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("rest-delete-no")
                                            .small()
                                            .outline()
                                            .label(lbl_no)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rest_delete_confirm = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("rest-delete-yes")
                                            .small()
                                            .danger()
                                            .label(lbl_yes)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.rest_delete_confirm = None;
                                                match &target {
                                                    RestEditTarget::Request(req_id) => {
                                                        if let Some(st) =
                                                            this.rest_clients.get_mut(&cell_id)
                                                        {
                                                            st.requests.retain(|r| r.id != *req_id);
                                                            st.remove_request_tabs(&[req_id.clone()]);
                                                            if st.selected_tree_item.as_ref()
                                                                == Some(&RestEditTarget::Request(
                                                                    req_id.clone(),
                                                                ))
                                                            {
                                                                st.selected_tree_item = None;
                                                            }
                                                        }
                                                        this.status_message = if is_es {
                                                            "Consulta REST eliminada".into()
                                                        } else {
                                                            "REST request deleted".into()
                                                        };
                                                    }
                                                    RestEditTarget::Group(grp_id) => {
                                                        if let Some(st) =
                                                            this.rest_clients.get_mut(&cell_id)
                                                        {
                                                            let mut to_remove: HashSet<String> =
                                                                HashSet::new();
                                                            to_remove.insert(grp_id.clone());
                                                            let mut changed = true;
                                                            while changed {
                                                                changed = false;
                                                                for g in &st.groups {
                                                                    if let Some(ref pid) = g.parent_id
                                                                        && to_remove.contains(pid)
                                                                        && to_remove
                                                                            .insert(g.id.clone())
                                                                    {
                                                                        changed = true;
                                                                    }
                                                                }
                                                            }
                                                            let removed_ids: Vec<String> = st
                                                                .requests
                                                                .iter()
                                                                .filter(|r| {
                                                                    r.group_id.as_deref().is_some_and(
                                                                        |gid| {
                                                                            to_remove.contains(gid)
                                                                        },
                                                                    )
                                                                })
                                                                .map(|r| r.id.clone())
                                                                .collect();
                                                            st.groups.retain(|g| {
                                                                !to_remove.contains(&g.id)
                                                            });
                                                            for rid in &to_remove {
                                                                st.expanded_groups.remove(rid);
                                                            }
                                                            st.requests.retain(|r| {
                                                                !r.group_id.as_deref().is_some_and(
                                                                    |gid| to_remove.contains(gid),
                                                                )
                                                            });
                                                            st.remove_request_tabs(&removed_ids);
                                                            if st
                                                                .selected_group_id
                                                                .as_deref()
                                                                .is_some_and(|gid| {
                                                                    to_remove.contains(gid)
                                                                })
                                                            {
                                                                st.selected_group_id = None;
                                                            }
                                                            let clear_sel =
                                                                match st.selected_tree_item.as_ref()
                                                                {
                                                                    Some(RestEditTarget::Group(
                                                                        id,
                                                                    )) => to_remove.contains(id),
                                                                    Some(
                                                                        RestEditTarget::Request(id),
                                                                    ) => removed_ids
                                                                        .iter()
                                                                        .any(|rid| rid == id),
                                                                    Some(
                                                                        RestEditTarget::VariableStore(_),
                                                                    )
                                                                    | None => false,
                                                                };
                                                            if clear_sel {
                                                                st.selected_tree_item = None;
                                                            }
                                                        }
                                                        this.status_message = if is_es {
                                                            "Grupo REST eliminado".into()
                                                        } else {
                                                            "REST group deleted".into()
                                                        };
                                                        this.persist_rest_expanded_groups(cell_id);
                                                    }
                                                    RestEditTarget::VariableStore(store_id) => {
                                                        let del_id = store_id.clone();
                                                        let storage = this.state.storage.clone();
                                                        this.state.runtime.spawn(async move {
                                                            let _ = storage
                                                                .delete_rest_variable_store(&del_id)
                                                                .await;
                                                        });
                                                        if let Some(st) =
                                                            this.rest_clients.get_mut(&cell_id)
                                                        {
                                                            st.variable_stores
                                                                .retain(|s| s.id != *store_id);
                                                            if st
                                                                .selected_variable_store_id
                                                                .as_deref()
                                                                == Some(store_id.as_str())
                                                            {
                                                                st.selected_variable_store_id = st
                                                                    .variable_stores
                                                                    .first()
                                                                    .map(|s| s.id.clone());
                                                            }
                                                        }
                                                        this.status_message = if is_es {
                                                            "Almacén de variables eliminado".into()
                                                        } else {
                                                            "Variable store deleted".into()
                                                        };
                                                    }
                                                }
                                                this.persist_rest_state_to_workspace_config(
                                                    cell_id,
                                                );
                                                this.persist_rest_open_tabs(cell_id);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let rest_header_preset_menu_overlay: Option<AnyElement> =
            self.rest_header_preset_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let menu_row_id = menu.row_id.clone();
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_w = 200.0_f32;
                let menu_x = (f32::from(pos.x) - menu_w + 16.0).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;

                let preset_items: Vec<AnyElement> = COMMON_HTTP_HEADERS
                    .iter()
                    .map(|header_name| {
                        let name_str = (*header_name).to_string();
                        let row_id_click = menu_row_id.clone();
                        div()
                            .id(ElementId::Name(
                                format!("rest-hdr-preset-{header_name}").into(),
                            ))
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .text_xs()
                            .text_color(theme.foreground)
                            .hover(move |s| s.bg(hover_item_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.rest_header_preset_menu = None;
                                let updated =
                                    if let Some(st) = this.rest_clients.get_mut(&menu_cell_id) {
                                        if let Some(row) = st
                                            .current_session()
                                            .and_then(|t| {
                                                t.headers.iter().find(|r| r.id == row_id_click)
                                            })
                                        {
                                            let key_input = row.key_input.clone();
                                            let val = name_str.clone();
                                            key_input.update(cx, |input_st, cx| {
                                                input_st.set_value(val, window, cx);
                                            });
                                        }
                                        st.sync_active_tab(cx)
                                    } else {
                                        None
                                    };
                                if updated.is_some() {
                                    this.persist_rest_state_to_workspace_config(menu_cell_id);
                                }
                                cx.notify();
                            }))
                            .child(*header_name)
                            .into_any_element()
                    })
                    .collect();

                div()
                    .id("rest-hdr-preset-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_header_preset_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_header_preset_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-hdr-preset-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .max_h(px(260.0))
                            .overflow_y_scroll()
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .children(preset_items),
                    )
                    .into_any_element()
            });

        let rest_method_menu_overlay: Option<AnyElement> =
            self.rest_method_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_w = 120.0_f32;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let active_method = self
                    .rest_clients
                    .get(&menu_cell_id)
                    .and_then(|st| st.current_session())
                    .map(|t| t.method);

                let method_items: Vec<AnyElement> = HttpMethod::ALL
                    .into_iter()
                    .map(|method| {
                        let is_current = active_method == Some(method);
                        div()
                            .id(ElementId::Name(
                                format!("rest-method-opt-{}", method.as_str()).into(),
                            ))
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .text_xs()
                            .font_semibold()
                            .bg(if is_current {
                                theme.secondary
                            } else {
                                theme.transparent
                            })
                            .text_color(if is_current {
                                theme.primary
                            } else {
                                theme.foreground
                            })
                            .hover(move |s| s.bg(hover_item_bg))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rest_method_menu = None;
                                let updated =
                                    if let Some(st) = this.rest_clients.get_mut(&menu_cell_id) {
                                        if let Some(tab) = st.current_session_mut() {
                                            tab.method = method;
                                        }
                                        st.sync_active_tab(cx)
                                    } else {
                                        None
                                    };
                                if updated.is_some() {
                                    this.persist_rest_state_to_workspace_config(menu_cell_id);
                                }
                                cx.notify();
                            }))
                            .child(method.as_str())
                            .into_any_element()
                    })
                    .collect();

                div()
                    .id("rest-method-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_method_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_method_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-method-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .children(method_items),
                    )
                    .into_any_element()
            });

        let rest_add_menu_overlay: Option<AnyElement> =
            self.rest_add_menu.as_ref().map(|menu| {
                let menu_cell_id = menu.cell_id;
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_w = 170.0_f32;
                let menu_x = (f32::from(pos.x) - menu_w + 16.0).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let is_es = self.state.locale == Locale::Es;
                let lbl_group = if is_es { "Grupo" } else { "Group" };
                let lbl_request = if is_es { "Consulta" } else { "Request" };

                div()
                    .id("rest-add-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.rest_add_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.rest_add_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("rest-add-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("rest-add-group")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.rest_add_menu = None;
                                        let new_id = Uuid::new_v4().to_string();
                                        if let Some(st) = this.rest_clients.get_mut(&menu_cell_id) {
                                            let parent_id = match st.selected_tree_item.as_ref() {
                                                Some(RestEditTarget::Group(gid))
                                                    if st.groups.iter().any(|g| &g.id == gid) =>
                                                {
                                                    Some(gid.clone())
                                                }
                                                _ => None,
                                            };
                                            if let Some(ref pid) = parent_id {
                                                st.expanded_groups.insert(pid.clone());
                                            }
                                            st.groups.push(RestGroup {
                                                id: new_id.clone(),
                                                parent_id,
                                                name: String::new(),
                                                import_source: None,
                                                openapi: None,
                                            });
                                            st.expanded_groups.insert(new_id.clone());
                                            st.selected_group_id = Some(new_id.clone());
                                            st.selected_tree_item =
                                                Some(RestEditTarget::Group(new_id.clone()));
                                        }
                                        this.persist_rest_expanded_groups(menu_cell_id);
                                        this.start_rest_inline_edit(
                                            menu_cell_id,
                                            RestEditTarget::Group(new_id),
                                            String::new(),
                                            true,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_FOLDER_PLUS_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.foreground),
                                    )
                                    .child(lbl_group),
                            )
                            .child(
                                div()
                                    .id("rest-add-request")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.rest_add_menu = None;
                                        let prev_spec = this
                                            .rest_clients
                                            .get_mut(&menu_cell_id)
                                            .and_then(|st| st.sync_active_tab(cx));
                                        if prev_spec.is_some() {
                                            this.persist_rest_state_to_workspace_config(menu_cell_id);
                                        }
                                        let new_id = Uuid::new_v4().to_string();
                                        if let Some(st) = this.rest_clients.get_mut(&menu_cell_id) {
                                            let target_group = st
                                                .selected_group_id
                                                .clone()
                                                .filter(|gid| st.groups.iter().any(|g| g.id == *gid));
                                            if let Some(ref gid) = target_group {
                                                st.expanded_groups.insert(gid.clone());
                                            }
                                            st.requests.push(RestRequestSpec {
                                                id: new_id.clone(),
                                                group_id: target_group,
                                                name: String::new(),
                                                method: HttpMethod::Get,
                                                url: String::new(),
                                                headers: Vec::new(),
                                                body_kind: RestBodyKind::Json,
                                                body: String::new(),
                                                form_fields: Vec::new(),
                                                binary_file_path: None,
                                            });
                                            st.open_or_focus_tab(&new_id, window, cx);
                                        }
                                        this.persist_rest_expanded_groups(menu_cell_id);
                                        this.persist_rest_open_tabs(menu_cell_id);
                                        this.start_rest_inline_edit(
                                            menu_cell_id,
                                            RestEditTarget::Request(new_id),
                                            String::new(),
                                            true,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        svg()
                                            .path(ICON_FILE_PLUS_OUTLINE)
                                            .size(px(14.0))
                                            .flex_shrink_0()
                                            .text_color(theme.foreground),
                                    )
                                    .child(lbl_request),
                            ),
                    )
                    .into_any_element()
            });

        let terminal_options_overlay: Option<AnyElement> =
            self.terminal_options_menu.as_ref().map(|menu| {
                let menu_pty_id = menu.pty_id;
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_w = 160.0_f32;
                let menu_x = (f32::from(pos.x) - menu_w + 16.0).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let lbl_restart = t(self.state.locale, TextKey::BtnRestart);

                div()
                    .id("pty-opts-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.terminal_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.terminal_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("pty-opts-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(menu_w))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("pty-opts-ctrlc")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(session) = this.state.pty_manager.get(menu_pty_id)
                                        {
                                            let _ = session.write_bytes(&[0x03]);
                                        }
                                        this.terminal_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child("Ctrl+C"),
                            )
                            .child(
                                div()
                                    .id("pty-opts-restart")
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let cwd = this
                                            .state
                                            .pty_manager
                                            .get(menu_pty_id)
                                            .map(|s| s.current_cwd())
                                            .filter(|p| p.is_dir())
                                            .or_else(|| {
                                                let guard = this
                                                    .state
                                                    .layout
                                                    .lock()
                                                    .expect("mutex layout envenenado");
                                                std::iter::once(&guard.main_window)
                                                    .chain(guard.detached_windows.iter())
                                                    .flat_map(|w| w.columns.iter())
                                                    .flat_map(|c| c.cells.iter())
                                                    .flat_map(|cell| cell.tabs.iter())
                                                    .find_map(|tab| match tab {
                                                        ToolTab::Terminal { pty_id, cwd, .. }
                                                            if *pty_id == menu_pty_id =>
                                                        {
                                                            cwd.as_deref()
                                                                .map(PathBuf::from)
                                                                .filter(|p| p.is_dir())
                                                        }
                                                        _ => None,
                                                    })
                                            })
                                            .unwrap_or_else(|| this.state.workspace_root.clone());
                                        let _ = this.state.pty_manager.restart(menu_pty_id, &cwd);
                                        this.terminal_last_revisions.remove(&menu_pty_id);
                                        this.terminal_options_menu = None;
                                        this.status_message = "Terminal reiniciada".into();
                                        cx.notify();
                                    }))
                                    .child(lbl_restart),
                            ),
                    )
                    .into_any_element()
            });

        let code_editor_options_overlay: Option<AnyElement> =
            self.code_editor_options_menu.as_ref().map(|menu| {
                let editor_id = menu.editor_id;
                let active_path = menu.active_path.clone();
                let pos = menu.position;
                let open_section = menu.open_section;
                let recent_open =
                    open_section == Some(CodeEditorMenuSection::File) && menu.recent_submenu_open;
                let hover_item_bg = theme.secondary;
                let menu_w = 152.0_f32;
                let sub_w = 204.0_f32;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let is_es = self.state.locale == Locale::Es;
                let recent_files = self.recent_editor_files();

                let shortcut_mod = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl+"
                };
                let has_file = active_path.is_some();

                let active_save = active_path.clone();
                let active_save_as = active_path.clone();
                let active_undo = active_path.clone();
                let active_redo = active_path.clone();
                let active_copy = active_path.clone();
                let active_paste = active_path.clone();
                let active_cut = active_path.clone();
                let active_find = active_path.clone();
                let active_replace = active_path.clone();
                let active_goto = active_path.clone();

                let sub_x = menu_x + menu_w + 4.0;
                let sub_y = match open_section {
                    Some(CodeEditorMenuSection::File) => menu_y,
                    Some(CodeEditorMenuSection::Edit) => menu_y + 24.0,
                    Some(CodeEditorMenuSection::Find) => menu_y + 48.0,
                    Some(CodeEditorMenuSection::Goto) => menu_y + 72.0,
                    None => menu_y,
                };

                let recent_submenu: Option<AnyElement> = recent_open.then(|| {
                    let recent_x = sub_x + sub_w + 4.0;
                    let recent_y = sub_y + 48.0;
                    let mut recent_els: Vec<AnyElement> = Vec::new();
                    if recent_files.is_empty() {
                        recent_els.push(
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(if is_es {
                                    "Sin archivos recientes"
                                } else {
                                    "No recent files"
                                })
                                .into_any_element(),
                        );
                    } else {
                        for (r_idx, r_path) in recent_files.into_iter().enumerate() {
                            let r_label = format_editor_tab_name(&r_path, self.state.locale);
                            let r_status_label = r_label.clone();
                            let r_open = r_path.clone();
                            recent_els.push(
                                div()
                                    .id(ElementId::Name(format!("ed-recent-{r_idx}").into()))
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this
                                            .mutate_layout(
                                                format!("Abierto: {r_status_label}"),
                                                cx,
                                                |layout| {
                                                layout.open_file_in_specific_code_editor(
                                                    editor_id,
                                                    r_open.clone(),
                                                    Some(1),
                                                )
                                            })
                                            .is_some()
                                        {
                                            this.set_last_active_code_editor(editor_id);
                                            this.record_recent_editor_file(&r_open);
                                        }
                                        this.code_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child(r_label)
                                    .into_any_element(),
                            );
                        }
                    }

                    div()
                        .id("ed-opts-recent-submenu")
                        .occlude()
                        .v_flex()
                        .absolute()
                        .left(px(recent_x))
                        .top(px(recent_y))
                        .w(px(220.0))
                        .p_1()
                        .gap_0p5()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .shadow_md()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .children(recent_els)
                        .into_any_element()
                });

                let section_submenu: Option<AnyElement> = open_section.map(|section| {
                    let mut items: Vec<AnyElement> = Vec::new();
                    match section {
                        CodeEditorMenuSection::File => {
                            items.push(
                                div()
                                    .id("ed-opts-new-file")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.new_untitled_code_editor_file(editor_id, cx);
                                        this.code_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child("New file")
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-open")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.code_editor_options_menu = None;
                                        this.prompt_open_file_in_editor(editor_id, cx);
                                        cx.notify();
                                    }))
                                    .child("Open")
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-recent")
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .bg(if recent_open {
                                        theme.secondary
                                    } else {
                                        theme.transparent
                                    })
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                                        if let Some(m) = this.code_editor_options_menu.as_mut()
                                            && !m.recent_submenu_open
                                        {
                                            m.recent_submenu_open = true;
                                            cx.notify();
                                        }
                                    }))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(m) = this.code_editor_options_menu.as_mut() {
                                            m.recent_submenu_open = !m.recent_submenu_open;
                                        }
                                        cx.notify();
                                    }))
                                    .child("Recent")
                                    .child(div().text_color(theme.muted_foreground).child("▸"))
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-save")
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(path) = active_save.clone() {
                                            this.save_code_editor_file(editor_id, path, cx);
                                        }
                                        this.code_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child("Save")
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{shortcut_mod}S")),
                                    )
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-save-as")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.code_editor_options_menu = None;
                                        if let Some(path) = active_save_as.clone() {
                                            this.prompt_save_as_code_editor_file(
                                                editor_id, path, cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("Save as...")
                                    .into_any_element(),
                            );
                        }
                        CodeEditorMenuSection::Edit => {
                            items.push(
                                div()
                                    .id("ed-opts-undo")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.code_editor_options_menu = None;
                                        if let Some(path) = active_undo.as_deref() {
                                            this.dispatch_editor_action(
                                                editor_id,
                                                path,
                                                base_input::Undo,
                                                window,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("Undo")
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-redo")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.code_editor_options_menu = None;
                                        if let Some(path) = active_redo.as_deref() {
                                            this.dispatch_editor_action(
                                                editor_id,
                                                path,
                                                base_input::Redo,
                                                window,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("Redo")
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-copy")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.code_editor_options_menu = None;
                                        if let Some(path) = active_copy.as_deref() {
                                            this.dispatch_editor_action(
                                                editor_id,
                                                path,
                                                base_input::Copy,
                                                window,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("Copy")
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-paste")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.code_editor_options_menu = None;
                                        if let Some(path) = active_paste.as_deref() {
                                            this.dispatch_editor_action(
                                                editor_id,
                                                path,
                                                base_input::Paste,
                                                window,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("Paste")
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-cut")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.code_editor_options_menu = None;
                                        if let Some(path) = active_cut.as_deref() {
                                            this.dispatch_editor_action(
                                                editor_id,
                                                path,
                                                base_input::Cut,
                                                window,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("Cut")
                                    .into_any_element(),
                            );
                        }
                        CodeEditorMenuSection::Find => {
                            items.push(
                                div()
                                    .id("ed-opts-find")
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(path) = active_find.clone()
                                            && let Some(buf) =
                                                this.code_editors.get_mut(&(editor_id, path))
                                        {
                                            buf.show_find_bar = true;
                                            let find_fh = buf.find_input.read(cx).focus_handle(cx);
                                            window.focus(&find_fh, cx);
                                        }
                                        this.code_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child("Find...")
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{shortcut_mod}F")),
                                    )
                                    .into_any_element(),
                            );
                            items.push(
                                div()
                                    .id("ed-opts-replace")
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(path) = active_replace.clone()
                                            && let Some(buf) =
                                                this.code_editors.get_mut(&(editor_id, path))
                                        {
                                            buf.show_find_bar = true;
                                            let rep_fh =
                                                buf.replace_input.read(cx).focus_handle(cx);
                                            window.focus(&rep_fh, cx);
                                        }
                                        this.code_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child("Replace")
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{shortcut_mod}R")),
                                    )
                                    .into_any_element(),
                            );
                        }
                        CodeEditorMenuSection::Goto => {
                            items.push(
                                div()
                                    .id("ed-opts-goto")
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(path) = active_goto.clone()
                                            && let Some(buf) =
                                                this.code_editors.get_mut(&(editor_id, path))
                                        {
                                            buf.show_goto_bar = true;
                                            let goto_fh = buf.goto_input.read(cx).focus_handle(cx);
                                            window.focus(&goto_fh, cx);
                                        }
                                        this.code_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child("Goto line...")
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{shortcut_mod}G")),
                                    )
                                    .into_any_element(),
                            );
                        }
                    }

                    div()
                        .id("ed-opts-submenu")
                        .occlude()
                        .v_flex()
                        .absolute()
                        .left(px(sub_x))
                        .top(px(sub_y))
                        .w(px(sub_w))
                        .p_1()
                        .gap_0p5()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .shadow_md()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .children(items)
                        .into_any_element()
                });

                let mut section_rows: Vec<AnyElement> = Vec::with_capacity(4);
                for (sec, label, row_id) in [
                    (CodeEditorMenuSection::File, "File", "ed-sec-file"),
                    (CodeEditorMenuSection::Edit, "Edit", "ed-sec-edit"),
                    (CodeEditorMenuSection::Find, "Find", "ed-sec-find"),
                    (CodeEditorMenuSection::Goto, "Goto", "ed-sec-goto"),
                ] {
                    let is_open = open_section == Some(sec);
                    section_rows.push(
                        div()
                            .id(row_id)
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .text_xs()
                            .bg(if is_open {
                                theme.secondary
                            } else {
                                theme.transparent
                            })
                            .text_color(theme.foreground)
                            .hover(move |s| s.bg(hover_item_bg))
                            .cursor_pointer()
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if let Some(m) = this.code_editor_options_menu.as_mut()
                                    && m.open_section != Some(sec)
                                {
                                    m.open_section = Some(sec);
                                    m.recent_submenu_open = false;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(m) = this.code_editor_options_menu.as_mut() {
                                    m.open_section = Some(sec);
                                    m.recent_submenu_open = false;
                                }
                                cx.notify();
                            }))
                            .child(label)
                            .child(div().text_color(theme.muted_foreground).child("▸"))
                            .into_any_element(),
                    );
                }

                let menu_box = div()
                    .id("ed-opts-menu")
                    .occlude()
                    .v_flex()
                    .absolute()
                    .left(px(menu_x))
                    .top(px(menu_y))
                    .w(px(menu_w))
                    .p_1()
                    .gap_0p5()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .shadow_md()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .children(section_rows);

                div()
                    .id("ed-opts-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.code_editor_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.code_editor_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(menu_box)
                    .when_some(section_submenu, |el, sub| el.child(sub))
                    .when_some(recent_submenu, |el, sub| el.child(sub))
                    .into_any_element()
            });

        let fm_delete_confirm_overlay: Option<AnyElement> =
            self.file_manager_delete_confirm.as_ref().map(|confirm| {
                let cell_id = confirm.cell_id;
                let tab_index = confirm.tab_index;
                let file_path = confirm.file_path.clone();
                let parent_dir = confirm.parent_dir.clone();
                let err_msg = confirm.error.clone();
                let file_name = file_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archivo")
                    .to_string();
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es {
                    "Eliminar archivo"
                } else {
                    "Delete File"
                };
                let prompt_text = if is_es {
                    format!("¿Deseas eliminar \"{file_name}\"?")
                } else {
                    format!("Are you sure you want to delete \"{file_name}\"?")
                };
                let lbl_no = "No";
                let lbl_yes = if is_es { "Sí" } else { "Yes" };

                div()
                    .id("fm-delete-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.file_manager_delete_confirm = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.file_manager_delete_confirm = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("fm-delete-modal")
                            .occlude()
                            .v_flex()
                            .w(px(380.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(prompt_text),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("fm-delete-no")
                                            .small()
                                            .outline()
                                            .label(lbl_no)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.file_manager_delete_confirm = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("fm-delete-yes")
                                            .small()
                                            .danger()
                                            .label(lbl_yes)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                match delete_file(&file_path) {
                                                    Ok(()) => {
                                                        let folders = this
                                                            .state
                                                            .workspace_folders
                                                            .lock()
                                                            .map(|g| g.clone())
                                                            .unwrap_or_default();
                                                        let parent_vpath = to_virtual_miller_path(
                                                            &folders,
                                                            &parent_dir,
                                                        );
                                                        this.file_manager_delete_confirm = None;
                                                        this.mutate_layout(
                                                            format!(
                                                                "Archivo eliminado: {file_name}"
                                                            ),
                                                            cx,
                                                            |layout| {
                                                                layout.set_file_manager_path(
                                                                    cell_id,
                                                                    tab_index,
                                                                    parent_vpath,
                                                                )
                                                            },
                                                        );
                                                    }
                                                    Err(err) => {
                                                        if let Some(c) = this
                                                            .file_manager_delete_confirm
                                                            .as_mut()
                                                        {
                                                            c.error = Some(err.to_string());
                                                        }
                                                        cx.notify();
                                                    }
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let code_editor_save_confirm_overlay: Option<AnyElement> =
            self.code_editor_save_confirm.as_ref().map(|confirm| {
                let editor_id = confirm.editor_id;
                let file_index = confirm.file_index;
                let file_path = confirm.path.clone();
                let err_msg = confirm.error.clone();
                let file_name = Path::new(&file_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&file_path)
                    .to_string();
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es {
                    "Cambios sin guardar"
                } else {
                    "Unsaved Changes"
                };
                let prompt_text = if is_es {
                    format!("¿Deseas guardar los cambios en \"{file_name}\" antes de cerrar?")
                } else {
                    format!("Do you want to save changes to \"{file_name}\" before closing?")
                };
                let lbl_cancel = t(self.state.locale, TextKey::BtnCancel);
                let lbl_dont_save = if is_es { "No guardar" } else { "Don't Save" };
                let lbl_save = t(self.state.locale, TextKey::BtnSave);

                div()
                    .id("ed-save-confirm-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.code_editor_save_confirm = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.code_editor_save_confirm = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("ed-save-confirm-modal")
                            .occlude()
                            .v_flex()
                            .w(px(400.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(prompt_text),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("ed-save-confirm-cancel")
                                            .small()
                                            .ghost()
                                            .label(lbl_cancel)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.code_editor_save_confirm = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("ed-save-confirm-discard")
                                            .small()
                                            .outline()
                                            .label(lbl_dont_save)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.code_editor_save_confirm = None;
                                                this.close_code_editor_file_now(
                                                    editor_id,
                                                    file_index,
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(
                                        Button::new("ed-save-confirm-save")
                                            .small()
                                            .primary()
                                            .label(lbl_save)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let is_untitled = is_untitled_path(&file_path)
                                                    || this
                                                        .code_editors
                                                        .get(&(editor_id, file_path.clone()))
                                                        .is_some_and(|b| b.is_untitled);
                                                if is_untitled {
                                                    this.code_editor_save_confirm = None;
                                                    this.prompt_save_as_code_editor_file(
                                                        editor_id,
                                                        file_path.clone(),
                                                        cx,
                                                    );
                                                    return;
                                                }
                                                let save_res = this
                                                    .code_editors
                                                    .get_mut(&(editor_id, file_path.clone()))
                                                    .map(|buf| buf.save(cx));
                                                match save_res {
                                                    Some(Ok(())) | None => {
                                                        this.status_message =
                                                            format!("Guardado: {file_name}");
                                                        this.code_editor_save_confirm = None;
                                                        this.close_code_editor_file_now(
                                                            editor_id,
                                                            file_index,
                                                            cx,
                                                        );
                                                    }
                                                    Some(Err(err)) => {
                                                        if let Some(c) =
                                                            this.code_editor_save_confirm.as_mut()
                                                        {
                                                            c.error = Some(err.to_string());
                                                        }
                                                        cx.notify();
                                                    }
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let markdown_editor_options_overlay: Option<AnyElement> =
            self.markdown_editor_options_menu.as_ref().map(|menu| {
                let editor_id = menu.editor_id;
                let active_path = menu.active_path.clone();
                let pos = menu.position;
                let hover_item_bg = theme.secondary;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y) + 12.0;
                let is_es = self.state.locale == Locale::Es;
                let shortcut_mod = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl+"
                };
                let has_file = active_path.is_some();

                let active_save = active_path.clone();
                let active_save_as = active_path.clone();

                let lbl_new_file = if is_es { "Nuevo archivo" } else { "New file" };
                let lbl_open = if is_es { "Abrir..." } else { "Open..." };
                let lbl_save = t(self.state.locale, TextKey::BtnSave);
                let lbl_save_as = if is_es { "Guardar como..." } else { "Save As..." };

                div()
                    .id("md-opts-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.markdown_editor_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.markdown_editor_options_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("md-opts-menu")
                            .occlude()
                            .v_flex()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(196.0))
                            .p_1()
                            .gap_0p5()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_md()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("md-opts-new-file")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.new_untitled_markdown_file(editor_id, cx);
                                        this.markdown_editor_options_menu = None;
                                        cx.notify();
                                    }))
                                    .child(lbl_new_file),
                            )
                            .child(
                                div()
                                    .id("md-opts-open")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.markdown_editor_options_menu = None;
                                        this.prompt_open_file_in_markdown_editor(editor_id, cx);
                                        cx.notify();
                                    }))
                                    .child(lbl_open),
                            )
                            .child(
                                div()
                                    .id("md-opts-save")
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.markdown_editor_options_menu = None;
                                        if let Some(path) = active_save.clone() {
                                            this.save_markdown_editor_file(editor_id, path, cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(lbl_save)
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{shortcut_mod}S")),
                                    ),
                            )
                            .child(
                                div()
                                    .id("md-opts-save-as")
                                    .h_flex()
                                    .items_center()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(if has_file {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.markdown_editor_options_menu = None;
                                        if let Some(path) = active_save_as.clone() {
                                            this.prompt_save_as_markdown_editor_file(
                                                editor_id,
                                                path,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child(lbl_save_as),
                            ),
                    )
                    .into_any_element()
            });

        let markdown_editor_save_confirm_overlay: Option<AnyElement> =
            self.markdown_editor_save_confirm.as_ref().map(|confirm| {
                let editor_id = confirm.editor_id;
                let file_index = confirm.file_index;
                let file_path = confirm.path.clone();
                let close_tool_tab = confirm.close_tool_tab;
                let err_msg = confirm.error.clone();
                let file_name = format_editor_tab_name(&file_path, self.state.locale);
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es {
                    "Cambios sin guardar"
                } else {
                    "Unsaved Changes"
                };
                let prompt_text = if is_es {
                    format!("¿Deseas guardar los cambios en \"{file_name}\" antes de cerrar?")
                } else {
                    format!("Do you want to save changes to \"{file_name}\" before closing?")
                };
                let lbl_cancel = t(self.state.locale, TextKey::BtnCancel);
                let lbl_dont_save = if is_es { "No guardar" } else { "Don't Save" };
                let lbl_save = t(self.state.locale, TextKey::BtnSave);

                div()
                    .id("md-save-confirm-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.markdown_editor_save_confirm = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.markdown_editor_save_confirm = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("md-save-confirm-modal")
                            .occlude()
                            .v_flex()
                            .w(px(400.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(prompt_text),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("md-save-confirm-cancel")
                                            .small()
                                            .ghost()
                                            .label(lbl_cancel)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.markdown_editor_save_confirm = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("md-save-confirm-discard")
                                            .small()
                                            .outline()
                                            .label(lbl_dont_save)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.markdown_editor_save_confirm = None;
                                                this.close_markdown_editor_file_now(
                                                    editor_id,
                                                    file_index,
                                                    cx,
                                                );
                                                if let Some((cell_id, tab_idx)) = close_tool_tab {
                                                    let close_label = t(
                                                        this.state.locale,
                                                        TextKey::StatusTabClosedShortcut,
                                                    );
                                                    this.close_tab_in_window(
                                                        cell_id,
                                                        tab_idx,
                                                        close_label,
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("md-save-confirm-save")
                                            .small()
                                            .primary()
                                            .label(lbl_save)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let is_untitled = is_untitled_path(&file_path)
                                                    || this
                                                        .markdown_editors
                                                        .get(&(editor_id, file_path.clone()))
                                                        .is_some_and(|b| b.is_untitled);
                                                if is_untitled {
                                                    this.markdown_editor_save_confirm = None;
                                                    this.prompt_save_as_markdown_editor_file(
                                                        editor_id,
                                                        file_path.clone(),
                                                        cx,
                                                    );
                                                    return;
                                                }
                                                let save_res = this
                                                    .markdown_editors
                                                    .get_mut(&(editor_id, file_path.clone()))
                                                    .map(|buf| buf.save(cx));
                                                match save_res {
                                                    Some(Ok(())) | None => {
                                                        this.status_message =
                                                            format!("Guardado: {file_name}");
                                                        this.markdown_editor_save_confirm = None;
                                                        this.close_markdown_editor_file_now(
                                                            editor_id,
                                                            file_index,
                                                            cx,
                                                        );
                                                        if let Some((cell_id, tab_idx)) =
                                                            close_tool_tab
                                                        {
                                                            let close_label = t(
                                                                this.state.locale,
                                                                TextKey::StatusTabClosedShortcut,
                                                            );
                                                            this.close_tab_in_window(
                                                                cell_id,
                                                                tab_idx,
                                                                close_label,
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                    }
                                                    Some(Err(err)) => {
                                                        if let Some(c) = this
                                                            .markdown_editor_save_confirm
                                                            .as_mut()
                                                        {
                                                            c.error = Some(err.to_string());
                                                        }
                                                        cx.notify();
                                                    }
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let process_create_overlay: Option<AnyElement> =
            self.process_create_modal.as_ref().map(|modal| {
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es { "Agregar proceso" } else { "Add Process" };
                let lbl_name = if is_es { "Nombre" } else { "Name" };
                let lbl_cmd = if is_es { "Comando" } else { "Command" };
                let lbl_dir = if is_es { "Directorio" } else { "Directory" };
                let lbl_cancel = t(self.state.locale, TextKey::BtnCancel);
                let lbl_add = if is_es { "Agregar" } else { "Add" };

                let name_input = modal.name_input.clone();
                let command_input = modal.command_input.clone();
                let directories = modal.directories.clone();
                let selected_idx = modal
                    .selected_dir_index
                    .min(directories.len().saturating_sub(1));
                let dropdown_open = modal.dir_dropdown_open;
                let auto_start = modal.auto_start;
                let err_msg = modal.error.clone();

                let selected_dir_label = directories
                    .get(selected_idx)
                    .map(|(label, path)| format!("{label} ({})", path.display()))
                    .unwrap_or_else(|| self.state.workspace_root.display().to_string());

                let mut dir_items: Vec<AnyElement> = Vec::with_capacity(directories.len());
                if dropdown_open {
                    let hover_bg = theme.secondary;
                    for (idx, (label, path)) in directories.iter().enumerate() {
                        let is_sel = idx == selected_idx;
                        let item_text = format!("{label} ({})", path.display());
                        dir_items.push(
                            div()
                                .id(ElementId::Name(format!("proc-dir-opt-{idx}").into()))
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(theme.foreground)
                                .bg(if is_sel { theme.secondary } else { theme.transparent })
                                .hover(move |s| s.bg(hover_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = this.process_create_modal.as_mut() {
                                        m.selected_dir_index = idx;
                                        m.dir_dropdown_open = false;
                                    }
                                    cx.notify();
                                }))
                                .child(item_text)
                                .into_any_element(),
                        );
                    }
                }

                let name_input_submit = name_input.clone();
                let command_input_submit = command_input.clone();

                div()
                    .id("proc-create-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.process_create_modal = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.process_create_modal = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("proc-create-modal")
                            .occlude()
                            .v_flex()
                            .w(px(420.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(lbl_name),
                                    )
                                    .child(Input::new(&name_input).small()),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(lbl_cmd),
                                    )
                                    .child(Input::new(&command_input).small()),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(lbl_dir),
                                    )
                                    .child(
                                        div()
                                            .id("proc-dir-select")
                                            .h_flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(6.0))
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(theme.secondary)
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(m) = this.process_create_modal.as_mut() {
                                                    m.dir_dropdown_open = !m.dir_dropdown_open;
                                                }
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .child(selected_dir_label),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(if dropdown_open { "▴" } else { "▾" }),
                                            ),
                                    )
                                    .when(dropdown_open, |el| {
                                        el.child(
                                            div()
                                                .v_flex()
                                                .max_h(px(140.0))
                                                .overflow_hidden()
                                                .p_1()
                                                .gap_0p5()
                                                .rounded(px(6.0))
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.background)
                                                .children(dir_items),
                                        )
                                    }),
                            )
                            .child(
                                Checkbox::new("proc-create-autostart")
                                    .checked(auto_start)
                                    .label("Autostart")
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(m) = this.process_create_modal.as_mut() {
                                            m.auto_start = *checked;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("proc-create-cancel")
                                            .ghost()
                                            .small()
                                            .label(lbl_cancel)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.process_create_modal = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("proc-create-submit")
                                            .primary()
                                            .small()
                                            .label(lbl_add)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let name = name_input_submit
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let command = command_input_submit
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if name.is_empty() || command.is_empty() {
                                                    if let Some(m) =
                                                        this.process_create_modal.as_mut()
                                                    {
                                                        m.error = Some(if is_es {
                                                            "Nombre y comando son obligatorios."
                                                                .into()
                                                        } else {
                                                            "Name and command are required.".into()
                                                        });
                                                    }
                                                    cx.notify();
                                                    return;
                                                }

                                                let (repo_id, dir_path, auto_start_flag) = {
                                                    let Some(m) =
                                                        this.process_create_modal.as_ref()
                                                    else {
                                                        return;
                                                    };
                                                    let (rid, dpath) = m
                                                        .directories
                                                        .get(m.selected_dir_index)
                                                        .cloned()
                                                        .unwrap_or_else(|| {
                                                            (
                                                                this.state.workspace_name.clone(),
                                                                this.state.workspace_root.clone(),
                                                            )
                                                        });
                                                    (rid, dpath, m.auto_start)
                                                };

                                                let mut proc_cfg = ProcessConfig {
                                                    id: name.clone(),
                                                    repository: None,
                                                    command,
                                                    auto_start: auto_start_flag,
                                                    dynamic_port: false,
                                                    depends_on: vec![],
                                                };

                                                if let Err(err) = this
                                                    .state
                                                    .orchestrator
                                                    .add_process(proc_cfg.clone(), dir_path)
                                                {
                                                    if let Some(m) =
                                                        this.process_create_modal.as_mut()
                                                    {
                                                        m.error = Some(err.to_string());
                                                    }
                                                    cx.notify();
                                                    return;
                                                }

                                                if let Some(cfg_path) =
                                                    &this.state.workspace_config_path
                                                    && let Ok(mut cfg) =
                                                        WorkspaceConfig::load_from_file(cfg_path)
                                                {
                                                    proc_cfg.repository = cfg
                                                        .repositories
                                                        .iter()
                                                        .any(|r| r.id == repo_id)
                                                        .then_some(repo_id);
                                                    cfg.services.processes.push(proc_cfg);
                                                    let _ = cfg.save_to_file(cfg_path);
                                                }

                                                if auto_start_flag {
                                                    let orch = Arc::clone(&this.state.orchestrator);
                                                    let proc_id = name.clone();
                                                    this.state.runtime.spawn(async move {
                                                        let _ = orch.start(&proc_id).await;
                                                    });
                                                }

                                                this.selected_process_id = Some(name);
                                                this.process_create_modal = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let docker_create_overlay: Option<AnyElement> =
            self.docker_create_modal.as_ref().map(|modal| {
                let is_es = self.state.locale == Locale::Es;
                let cell_id = modal.cell_id;
                let is_editing = modal.editing_service_id.is_some();
                let name_input = modal.name_input.clone();
                let image_input = modal.image_input.clone();
                let host_port_input = modal.host_port_input.clone();
                let container_port_input = modal.container_port_input.clone();
                let extra_args_input = modal.extra_args_input.clone();
                let auto_start = modal.auto_start;
                let show_advanced = modal.show_advanced;
                let err_msg = modal.error.clone();
                let available_volumes = modal.available_volumes.clone();
                let network_options = modal.network_options.clone();
                let selected_network_index = modal.selected_network_index;
                let network_dropdown_open = modal.network_dropdown_open;
                let restart_options = modal.restart_options.clone();
                let selected_restart_index = modal.selected_restart_index;
                let restart_dropdown_open = modal.restart_dropdown_open;

                let current_network = network_options
                    .get(selected_network_index)
                    .cloned()
                    .unwrap_or_else(|| "bridge".to_string());
                let current_restart = restart_options
                    .get(selected_restart_index)
                    .copied()
                    .unwrap_or("no");

                let env_row_elements: Vec<AnyElement> = modal
                    .env_rows
                    .iter()
                    .enumerate()
                    .map(|(idx, row)| {
                        let k_in = row.key_input.clone();
                        let v_in = row.value_input.clone();
                        div()
                            .h_flex()
                            .items_center()
                            .gap_1()
                            .child(div().flex_1().min_w_0().child(Input::new(&k_in)))
                            .child(div().flex_1().min_w_0().child(Input::new(&v_in)))
                            .child(
                                Button::new(ElementId::Name(format!("dk-env-rm-{idx}").into()))
                                    .xsmall()
                                    .ghost()
                                    .label("×")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = this.docker_create_modal.as_mut()
                                            && idx < m.env_rows.len()
                                        {
                                            m.env_rows.remove(idx);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .into_any_element()
                    })
                    .collect();

                let volume_row_elements: Vec<AnyElement> = modal
                    .volume_rows
                    .iter()
                    .enumerate()
                    .map(|(idx, row)| {
                        let src_in = row.source_input.clone();
                        let tgt_in = row.target_input.clone();
                        let is_open = row.dropdown_open;
                        let vol_opts = available_volumes.clone();
                        let src_for_select = src_in.clone();
                        let hover_bg = theme.secondary;

                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().flex_1().min_w_0().child(Input::new(&src_in)))
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("dk-vol-dd-{idx}").into(),
                                        ))
                                        .xsmall()
                                        .outline()
                                        .label("▾")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(m) = this.docker_create_modal.as_mut()
                                                && let Some(r) = m.volume_rows.get_mut(idx)
                                            {
                                                r.dropdown_open = !r.dropdown_open;
                                            }
                                            cx.notify();
                                        })),
                                    )
                                    .child(div().flex_1().min_w_0().child(Input::new(&tgt_in)))
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("dk-vol-rm-{idx}").into(),
                                        ))
                                        .xsmall()
                                        .ghost()
                                        .label("×")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(m) = this.docker_create_modal.as_mut()
                                                && idx < m.volume_rows.len()
                                            {
                                                m.volume_rows.remove(idx);
                                            }
                                            cx.notify();
                                        })),
                                    ),
                            )
                            .when(is_open, |el| {
                                let opts_el: Vec<AnyElement> = if vol_opts.is_empty() {
                                    vec![
                                        div()
                                            .px_2()
                                            .py_1()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(if is_es {
                                                "No hay volúmenes existentes"
                                            } else {
                                                "No existing volumes"
                                            })
                                            .into_any_element(),
                                    ]
                                } else {
                                    vol_opts
                                        .into_iter()
                                        .enumerate()
                                        .map(|(v_idx, vol_name)| {
                                            let src_target = src_for_select.clone();
                                            let vol_val = vol_name.clone();
                                            div()
                                                .id(ElementId::Name(
                                                    format!("dk-vol-opt-{idx}-{v_idx}").into(),
                                                ))
                                                .px_2()
                                                .py_1()
                                                .text_xs()
                                                .text_color(theme.foreground)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        src_target.update(cx, |st, cx| {
                                                            st.set_value(&vol_val, window, cx);
                                                        });
                                                        if let Some(m) =
                                                            this.docker_create_modal.as_mut()
                                                            && let Some(r) =
                                                                m.volume_rows.get_mut(idx)
                                                        {
                                                            r.dropdown_open = false;
                                                        }
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(vol_name)
                                                .into_any_element()
                                        })
                                        .collect()
                                };
                                el.child(
                                    div()
                                        .id(ElementId::Name(format!("dk-vol-list-{idx}").into()))
                                        .v_flex()
                                        .max_h(px(140.0))
                                        .overflow_y_scroll()
                                        .rounded(px(4.0))
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.background)
                                        .children(opts_el),
                                )
                            })
                            .into_any_element()
                    })
                    .collect();

                let hover_net_bg = theme.secondary;
                let hover_rst_bg = theme.secondary;

                div()
                    .id("dk-create-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.docker_create_modal = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("dk-create-modal")
                            .occlude()
                            .v_flex()
                            .w(px(540.0))
                            .max_h(px(620.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(if is_editing {
                                        if is_es {
                                            "Editar contenedor Docker"
                                        } else {
                                            "Edit Docker Container"
                                        }
                                    } else if is_es {
                                        "Agregar contenedor Docker"
                                    } else {
                                        "Add Docker Container"
                                    }),
                            )
                            .child(
                                div()
                                    .id("dk-create-scroll-body")
                                    .v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .gap_3()
                                    .pr_1()
                                    .child(
                                        div()
                                            .v_flex()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(if is_es { "Nombre" } else { "Name" }),
                                            )
                                            .child(Input::new(&name_input)),
                                    )
                                    .child(
                                        div()
                                            .v_flex()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(if is_es {
                                                        "Imagen (ej. mongo:latest)"
                                                    } else {
                                                        "Image (e.g. mongo:latest)"
                                                    }),
                                            )
                                            .child(Input::new(&image_input)),
                                    )
                                    .child(
                                        div()
                                            .h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Checkbox::new("dk-create-autostart")
                                                    .checked(auto_start)
                                                    .on_click(cx.listener(
                                                        |this, checked: &bool, _, cx| {
                                                            if let Some(m) =
                                                                this.docker_create_modal.as_mut()
                                                            {
                                                                m.auto_start = *checked;
                                                            }
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.foreground)
                                                    .child("Autostart"),
                                            ),
                                    )
                                    .child(
                                        Button::new("dk-create-adv-toggle")
                                            .xsmall()
                                            .ghost()
                                            .label(if show_advanced {
                                                if is_es {
                                                    "▾ Avanzado"
                                                } else {
                                                    "▾ Advanced"
                                                }
                                            } else if is_es {
                                                "▸ Avanzado"
                                            } else {
                                                "▸ Advanced"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(m) = this.docker_create_modal.as_mut() {
                                                    m.show_advanced = !m.show_advanced;
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .when(show_advanced, |adv| {
                                        adv.child(
                                            div()
                                                .v_flex()
                                                .gap_3()
                                                .p_3()
                                                .rounded(px(6.0))
                                                .border_1()
                                                .border_color(theme.border)
                                                .bg(theme.secondary)
                                                .child(
                                                    div()
                                                        .v_flex()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .h_flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_semibold()
                                                                        .text_color(
                                                                            theme.foreground,
                                                                        )
                                                                        .child(if is_es {
                                                                            "Variables de entorno"
                                                                        } else {
                                                                            "Environment variables"
                                                                        }),
                                                                )
                                                                .child(
                                                                    Button::new("dk-env-add")
                                                                        .xsmall()
                                                                        .outline()
                                                                        .label(if is_es {
                                                                            "+ Agregar"
                                                                        } else {
                                                                            "+ Add"
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            |this, _, window, cx| {
                                                                                let k = cx.new(
                                                                                    |cx| {
                                                                                        InputState::new(
                                                                                            window,
                                                                                            cx,
                                                                                        )
                                                                                        .placeholder(
                                                                                            if this.state.locale == Locale::Es {
                                                                                                "Variable"
                                                                                            } else {
                                                                                                "Key"
                                                                                            },
                                                                                        )
                                                                                    },
                                                                                );
                                                                                let v = cx.new(
                                                                                    |cx| {
                                                                                        InputState::new(
                                                                                            window,
                                                                                            cx,
                                                                                        )
                                                                                        .placeholder(
                                                                                            if this.state.locale == Locale::Es {
                                                                                                "Valor"
                                                                                            } else {
                                                                                                "Value"
                                                                                            },
                                                                                        )
                                                                                    },
                                                                                );
                                                                                if let Some(m) = this
                                                                                    .docker_create_modal
                                                                                    .as_mut()
                                                                                {
                                                                                    m.env_rows.push(
                                                                                        DockerEnvRow {
                                                                                            key_input: k,
                                                                                            value_input: v,
                                                                                        },
                                                                                    );
                                                                                }
                                                                                cx.notify();
                                                                            },
                                                                        )),
                                                                ),
                                                        )
                                                        .when(!env_row_elements.is_empty(), |el| {
                                                            el.child(
                                                                div()
                                                                    .h_flex()
                                                                    .gap_1()
                                                                    .pr_5()
                                                                    .text_xs()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .child(if is_es {
                                                                                "Variable"
                                                                            } else {
                                                                                "Key"
                                                                            }),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .child(if is_es {
                                                                                "Valor"
                                                                            } else {
                                                                                "Value"
                                                                            }),
                                                                    ),
                                                            )
                                                            .children(env_row_elements)
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .v_flex()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .h_flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_semibold()
                                                                        .text_color(
                                                                            theme.foreground,
                                                                        )
                                                                        .child(if is_es {
                                                                            "Volúmenes"
                                                                        } else {
                                                                            "Volumes"
                                                                        }),
                                                                )
                                                                .child(
                                                                    Button::new("dk-vol-add")
                                                                        .xsmall()
                                                                        .outline()
                                                                        .label(if is_es {
                                                                            "+ Agregar"
                                                                        } else {
                                                                            "+ Add"
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            |this, _, window, cx| {
                                                                                let is_es_l = this
                                                                                    .state
                                                                                    .locale
                                                                                    == Locale::Es;
                                                                                let src = cx.new(
                                                                                    |cx| {
                                                                                        InputState::new(
                                                                                            window,
                                                                                            cx,
                                                                                        )
                                                                                        .placeholder(
                                                                                            if is_es_l {
                                                                                                "Volumen o ruta host"
                                                                                            } else {
                                                                                                "Volume or host path"
                                                                                            },
                                                                                        )
                                                                                    },
                                                                                );
                                                                                let tgt = cx.new(
                                                                                    |cx| {
                                                                                        InputState::new(
                                                                                            window,
                                                                                            cx,
                                                                                        )
                                                                                        .placeholder(
                                                                                            "/data/db",
                                                                                        )
                                                                                    },
                                                                                );
                                                                                if let Some(m) = this
                                                                                    .docker_create_modal
                                                                                    .as_mut()
                                                                                {
                                                                                    m.volume_rows
                                                                                        .push(
                                                                                            DockerVolumeRow {
                                                                                                source_input: src,
                                                                                                target_input: tgt,
                                                                                                dropdown_open: false,
                                                                                            },
                                                                                        );
                                                                                }
                                                                                cx.notify();
                                                                            },
                                                                        )),
                                                                ),
                                                        )
                                                        .children(volume_row_elements),
                                                )
                                                .child(
                                                    div()
                                                        .v_flex()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child(if is_es {
                                                                    "Tipo de red"
                                                                } else {
                                                                    "Network type"
                                                                }),
                                                        )
                                                        .child(
                                                            Button::new("dk-net-select")
                                                                .xsmall()
                                                                .outline()
                                                                .label(format!(
                                                                    "{current_network} ▾"
                                                                ))
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        if let Some(m) = this
                                                                            .docker_create_modal
                                                                            .as_mut()
                                                                        {
                                                                            m.network_dropdown_open =
                                                                                !m.network_dropdown_open;
                                                                            m.restart_dropdown_open =
                                                                                false;
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .when(network_dropdown_open, |el| {
                                                            el.child(
                                                                div()
                                                                    .id("dk-net-list")
                                                                    .v_flex()
                                                                    .max_h(px(120.0))
                                                                    .overflow_y_scroll()
                                                                    .rounded(px(4.0))
                                                                    .border_1()
                                                                    .border_color(theme.border)
                                                                    .bg(theme.background)
                                                                    .children(
                                                                        network_options
                                                                            .iter()
                                                                            .enumerate()
                                                                            .map(|(n_idx, net)| {
                                                                                div()
                                                                                    .id(
                                                                                        ElementId::Name(
                                                                                            format!("dk-net-opt-{n_idx}").into(),
                                                                                        ),
                                                                                    )
                                                                                    .px_2()
                                                                                    .py_1()
                                                                                    .text_xs()
                                                                                    .cursor_pointer()
                                                                                    .hover(move |s| {
                                                                                        s.bg(hover_net_bg)
                                                                                    })
                                                                                    .on_click(
                                                                                        cx.listener(
                                                                                            move |this, _, _, cx| {
                                                                                                if let Some(m) = this
                                                                                                    .docker_create_modal
                                                                                                    .as_mut()
                                                                                                {
                                                                                                    m.selected_network_index = n_idx;
                                                                                                    m.network_dropdown_open = false;
                                                                                                }
                                                                                                cx.notify();
                                                                                            },
                                                                                        ),
                                                                                    )
                                                                                    .child(net.clone())
                                                                            }),
                                                                    ),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .h_flex()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .v_flex()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .gap_1()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(
                                                                            theme.muted_foreground,
                                                                        )
                                                                        .child(if is_es {
                                                                            "Puerto host"
                                                                        } else {
                                                                            "Host port"
                                                                        }),
                                                                )
                                                                .child(Input::new(&host_port_input)),
                                                        )
                                                        .child(
                                                            div()
                                                                .v_flex()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .gap_1()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(
                                                                            theme.muted_foreground,
                                                                        )
                                                                        .child(if is_es {
                                                                            "Puerto cliente"
                                                                        } else {
                                                                            "Container port"
                                                                        }),
                                                                )
                                                                .child(Input::new(
                                                                    &container_port_input,
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .v_flex()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child("Restart"),
                                                        )
                                                        .child(
                                                            Button::new("dk-rst-select")
                                                                .xsmall()
                                                                .outline()
                                                                .label(format!(
                                                                    "{current_restart} ▾"
                                                                ))
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        if let Some(m) = this
                                                                            .docker_create_modal
                                                                            .as_mut()
                                                                        {
                                                                            m.restart_dropdown_open =
                                                                                !m.restart_dropdown_open;
                                                                            m.network_dropdown_open =
                                                                                false;
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .when(restart_dropdown_open, |el| {
                                                            el.child(
                                                                div()
                                                                    .v_flex()
                                                                    .rounded(px(4.0))
                                                                    .border_1()
                                                                    .border_color(theme.border)
                                                                    .bg(theme.background)
                                                                    .children(
                                                                        restart_options
                                                                            .iter()
                                                                            .enumerate()
                                                                            .map(|(r_idx, pol)| {
                                                                                div()
                                                                                    .id(
                                                                                        ElementId::Name(
                                                                                            format!("dk-rst-opt-{r_idx}").into(),
                                                                                        ),
                                                                                    )
                                                                                    .px_2()
                                                                                    .py_1()
                                                                                    .text_xs()
                                                                                    .cursor_pointer()
                                                                                    .hover(move |s| {
                                                                                        s.bg(hover_rst_bg)
                                                                                    })
                                                                                    .on_click(
                                                                                        cx.listener(
                                                                                            move |this, _, _, cx| {
                                                                                                if let Some(m) = this
                                                                                                    .docker_create_modal
                                                                                                    .as_mut()
                                                                                                {
                                                                                                    m.selected_restart_index = r_idx;
                                                                                                    m.restart_dropdown_open = false;
                                                                                                }
                                                                                                cx.notify();
                                                                                            },
                                                                                        ),
                                                                                    )
                                                                                    .child(*pol)
                                                                            }),
                                                                    ),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .v_flex()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child(if is_es {
                                                                    "Más comandos"
                                                                } else {
                                                                    "Extra commands"
                                                                }),
                                                        )
                                                        .child(Input::new(&extra_args_input)),
                                                ),
                                        )
                                    }),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("dk-create-cancel")
                                            .small()
                                            .ghost()
                                            .label(if is_es { "Cancelar" } else { "Cancel" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.docker_create_modal = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("dk-create-submit")
                                            .small()
                                            .primary()
                                            .label(if is_editing {
                                                if is_es { "Guardar" } else { "Save" }
                                            } else if is_es {
                                                "Agregar"
                                            } else {
                                                "Add"
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let Some(m) = this.docker_create_modal.as_ref()
                                                else {
                                                    return;
                                                };
                                                let editing_id = m.editing_service_id.clone();
                                                let was_running = m.was_running;
                                                let existing_cid = m.existing_container_id.clone();
                                                let name = m
                                                    .name_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let image = m
                                                    .image_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if name.is_empty() || image.is_empty() {
                                                    let msg = if this.state.locale == Locale::Es {
                                                        "Nombre e imagen son obligatorios."
                                                    } else {
                                                        "Name and image are required."
                                                    };
                                                    if let Some(m_mut) =
                                                        this.docker_create_modal.as_mut()
                                                    {
                                                        m_mut.error = Some(msg.to_string());
                                                    }
                                                    cx.notify();
                                                    return;
                                                }
                                                let duplicate = this
                                                    .docker_panels
                                                    .get(&cell_id)
                                                    .is_some_and(|p| {
                                                        p.configured_services.iter().any(|s| {
                                                            s.id == name
                                                                && editing_id.as_deref()
                                                                    != Some(s.id.as_str())
                                                        })
                                                    });
                                                if duplicate {
                                                    let msg = if this.state.locale == Locale::Es {
                                                        format!("Ya existe un contenedor llamado \"{name}\".")
                                                    } else {
                                                        format!("A container named \"{name}\" already exists.")
                                                    };
                                                    if let Some(m_mut) =
                                                        this.docker_create_modal.as_mut()
                                                    {
                                                        m_mut.error = Some(msg);
                                                    }
                                                    cx.notify();
                                                    return;
                                                }
                                                let mut environment = HashMap::new();
                                                for row in &m.env_rows {
                                                    let k = row
                                                        .key_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    let v = row
                                                        .value_input
                                                        .read(cx)
                                                        .value()
                                                        .to_string();
                                                    if !k.is_empty() {
                                                        environment.insert(k, v);
                                                    }
                                                }
                                                let mut volumes = Vec::new();
                                                for row in &m.volume_rows {
                                                    let src = row
                                                        .source_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    let tgt = row
                                                        .target_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    if !src.is_empty() && !tgt.is_empty() {
                                                        volumes.push(format!("{src}:{tgt}"));
                                                    } else if !src.is_empty() {
                                                        volumes.push(src);
                                                    }
                                                }
                                                let host_port = m
                                                    .host_port_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let container_port = m
                                                    .container_port_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let mut ports = Vec::new();
                                                if !host_port.is_empty()
                                                    && !container_port.is_empty()
                                                {
                                                    ports.push(format!(
                                                        "{host_port}:{container_port}"
                                                    ));
                                                } else if !container_port.is_empty() {
                                                    ports.push(container_port);
                                                }
                                                let network = m
                                                    .network_options
                                                    .get(m.selected_network_index)
                                                    .cloned()
                                                    .filter(|n| !n.trim().is_empty());
                                                let restart_policy = m
                                                    .restart_options
                                                    .get(m.selected_restart_index)
                                                    .map(|s| s.to_string())
                                                    .filter(|p| p != "no");
                                                let extra_args = {
                                                    let raw = m
                                                        .extra_args_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    (!raw.is_empty()).then_some(raw)
                                                };
                                                let should_autostart = m.auto_start;

                                                let svc = DockerServiceConfig {
                                                    id: name.clone(),
                                                    image,
                                                    auto_start: should_autostart,
                                                    environment,
                                                    ports,
                                                    volumes,
                                                    network,
                                                    restart_policy,
                                                    extra_args,
                                                    healthcheck: None,
                                                    depends_on: Vec::new(),
                                                };

                                                if let Some(cfg_path) =
                                                    &this.state.workspace_config_path
                                                    && let Ok(mut cfg) =
                                                        WorkspaceConfig::load_from_file(cfg_path)
                                                {
                                                    if let Some(old_id) = editing_id.as_deref() {
                                                        if let Some(pos) = cfg
                                                            .services
                                                            .docker
                                                            .iter()
                                                            .position(|s| s.id == old_id)
                                                        {
                                                            cfg.services.docker[pos] = svc.clone();
                                                        } else {
                                                            cfg.services.docker.push(svc.clone());
                                                        }
                                                    } else {
                                                        cfg.services.docker.push(svc.clone());
                                                    }
                                                    let _ = cfg.save_to_file(cfg_path);
                                                }

                                                let ws_id = this.state.workspace_id.clone();
                                                let should_restart =
                                                    if editing_id.is_some() {
                                                        was_running || should_autostart
                                                    } else {
                                                        should_autostart
                                                    };
                                                if let Some(p) =
                                                    this.docker_panels.get_mut(&cell_id)
                                                {
                                                    if let Some(old_id) = editing_id.as_deref() {
                                                        if let Some(pos) = p
                                                            .configured_services
                                                            .iter()
                                                            .position(|s| s.id == old_id)
                                                        {
                                                            p.configured_services[pos] =
                                                                svc.clone();
                                                        } else {
                                                            p.configured_services.push(svc.clone());
                                                        }
                                                    } else {
                                                        p.configured_services.push(svc.clone());
                                                    }
                                                    if should_restart || editing_id.is_some() {
                                                        p.busy_services.insert(name.clone());
                                                        p.last_error = None;
                                                    }
                                                }
                                                this.docker_create_modal = None;
                                                cx.notify();

                                                if let Some(old_id) = editing_id {
                                                    let old_target = existing_cid
                                                        .clone()
                                                        .unwrap_or_else(|| {
                                                            forja_container_name(&ws_id, &old_id)
                                                        });
                                                    let old_cid_remove = existing_cid.clone();
                                                    let new_name_target =
                                                        forja_container_name(&ws_id, &name);
                                                    cx.spawn(async move |this, cx| {
                                                        let res = cx
                                                            .background_executor()
                                                            .spawn(async move {
                                                                let _ = stop_and_remove_container(
                                                                    &old_target,
                                                                );
                                                                if new_name_target != old_target {
                                                                    let _ =
                                                                        stop_and_remove_container(
                                                                            &new_name_target,
                                                                        );
                                                                }
                                                                if should_restart {
                                                                    let cid =
                                                                        run_configured_service(
                                                                            &ws_id, &svc,
                                                                        )
                                                                        .map_err(|e| {
                                                                            e.to_string()
                                                                        })?;
                                                                    let snap = inspect_docker();
                                                                    let logs =
                                                                        container_logs(&cid, 120)
                                                                            .unwrap_or_default();
                                                                    Ok::<_, String>((
                                                                        Some(cid),
                                                                        snap,
                                                                        logs,
                                                                    ))
                                                                } else {
                                                                    let snap = inspect_docker();
                                                                    Ok::<_, String>((
                                                                        None,
                                                                        snap,
                                                                        String::new(),
                                                                    ))
                                                                }
                                                            })
                                                            .await;
                                                        let _ = this.update(cx, |view, cx| {
                                                            if let Some(p) =
                                                                view.docker_panels.get_mut(&cell_id)
                                                            {
                                                                p.busy_services.remove(&name);
                                                                if let Some(old_cid) =
                                                                    old_cid_remove.as_deref()
                                                                {
                                                                    p.remove_started_container(
                                                                        old_cid,
                                                                    );
                                                                }
                                                                match res {
                                                                    Ok((
                                                                        Some(cid),
                                                                        snap,
                                                                        logs,
                                                                    )) => {
                                                                        p.record_started_container(
                                                                            &cid,
                                                                        );
                                                                        p.snapshot = snap;
                                                                        p.selected_container_id =
                                                                            Some(cid);
                                                                        p.selected_logs = logs;
                                                                        p.last_error = None;
                                                                        p.pending_scroll_to_bottom =
                                                                            true;
                                                                    }
                                                                    Ok((None, snap, _)) => {
                                                                        p.snapshot = snap;
                                                                        if old_cid_remove.is_some()
                                                                            && p.selected_container_id
                                                                                == old_cid_remove
                                                                        {
                                                                            p.selected_container_id =
                                                                                None;
                                                                            p.selected_logs.clear();
                                                                        }
                                                                    }
                                                                    Err(err) => {
                                                                        p.last_error = Some(err);
                                                                    }
                                                                }
                                                            }
                                                            cx.notify();
                                                        });
                                                    })
                                                    .detach();
                                                } else if should_autostart {
                                                    cx.spawn(async move |this, cx| {
                                                        let res = cx
                                                            .background_executor()
                                                            .spawn(async move {
                                                                let cid = run_configured_service(
                                                                    &ws_id, &svc,
                                                                )
                                                                .map_err(|e| e.to_string())?;
                                                                let snap = inspect_docker();
                                                                let logs =
                                                                    container_logs(&cid, 120)
                                                                        .unwrap_or_default();
                                                                Ok::<_, String>((cid, snap, logs))
                                                            })
                                                            .await;
                                                        let _ = this.update(cx, |view, cx| {
                                                            if let Some(p) =
                                                                view.docker_panels.get_mut(&cell_id)
                                                            {
                                                                p.busy_services.remove(&name);
                                                                match res {
                                                                    Ok((cid, snap, logs)) => {
                                                                        p.record_started_container(
                                                                            &cid,
                                                                        );
                                                                        p.snapshot = snap;
                                                                        p.selected_container_id =
                                                                            Some(cid);
                                                                        p.selected_logs = logs;
                                                                        p.last_error = None;
                                                                        p.pending_scroll_to_bottom =
                                                                            true;
                                                                    }
                                                                    Err(err) => {
                                                                        p.last_error = Some(err);
                                                                    }
                                                                }
                                                            }
                                                            cx.notify();
                                                        });
                                                    })
                                                    .detach();
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let docker_context_menu_overlay: Option<AnyElement> =
            self.docker_context_menu.as_ref().map(|menu| {
                let pos = menu.position;
                let cell_id = menu.cell_id;
                let service_id = menu.service_id.clone();
                let container_id = menu.container_id.clone();
                let is_running = menu.is_running;
                let hover_item_bg = theme.secondary;
                let menu_x = f32::from(pos.x).max(8.0);
                let menu_y = f32::from(pos.y) + 4.0;
                let is_es = self.state.locale == Locale::Es;
                let lbl_edit = if is_es { "Editar" } else { "Edit" };
                let lbl_delete = if is_es { "Eliminar" } else { "Delete" };
                let svc_for_edit = service_id.clone();
                let cid_for_edit = container_id.clone();
                let svc_for_del = service_id;
                let cid_for_del = container_id;

                div()
                    .id("dk-ctx-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.docker_context_menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.docker_context_menu = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("dk-ctx-menu")
                            .occlude()
                            .absolute()
                            .left(px(menu_x))
                            .top(px(menu_y))
                            .w(px(150.0))
                            .v_flex()
                            .p_1()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id("dk-ctx-edit")
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.docker_context_menu = None;
                                        let Some(svc) = this
                                            .docker_panels
                                            .get(&cell_id)
                                            .and_then(|p| {
                                                p.configured_services
                                                    .iter()
                                                    .find(|s| s.id == svc_for_edit)
                                                    .cloned()
                                            })
                                        else {
                                            cx.notify();
                                            return;
                                        };
                                        let is_es_l = this.state.locale == Locale::Es;
                                        let name_ph = if is_es_l { "Nombre (ej. mongodb)" } else { "Name (e.g. mongodb)" };
                                        let img_ph = if is_es_l { "Imagen (ej. mongo:latest)" } else { "Image (e.g. mongo:latest)" };
                                        let host_ph = if is_es_l { "Puerto host" } else { "Host port" };
                                        let client_ph = if is_es_l { "Puerto cliente" } else { "Container port" };
                                        let extra_ph = if is_es_l { "Ej. --cpus 1.5 --privileged" } else { "e.g. --cpus 1.5 --privileged" };

                                        let name_input = cx.new(|cx| {
                                            let mut st = InputState::new(window, cx).placeholder(name_ph);
                                            st.set_value(&svc.id, window, cx);
                                            st
                                        });
                                        let image_input = cx.new(|cx| {
                                            let mut st = InputState::new(window, cx).placeholder(img_ph);
                                            st.set_value(&svc.image, window, cx);
                                            st
                                        });
                                        let (host_port_val, client_port_val) = svc
                                            .ports
                                            .first()
                                            .map(|p| {
                                                if let Some((h, c)) = p.split_once(':') {
                                                    (h.trim().to_string(), c.trim().to_string())
                                                } else {
                                                    (String::new(), p.trim().to_string())
                                                }
                                            })
                                            .unwrap_or_default();
                                        let host_port_input = cx.new(|cx| {
                                            let mut st = InputState::new(window, cx).placeholder(host_ph);
                                            st.set_value(&host_port_val, window, cx);
                                            st
                                        });
                                        let container_port_input = cx.new(|cx| {
                                            let mut st = InputState::new(window, cx).placeholder(client_ph);
                                            st.set_value(&client_port_val, window, cx);
                                            st
                                        });
                                        let extra_val = svc.extra_args.clone().unwrap_or_default();
                                        let extra_args_input = cx.new(|cx| {
                                            let mut st = InputState::new(window, cx).placeholder(extra_ph);
                                            st.set_value(&extra_val, window, cx);
                                            st
                                        });

                                        let mut env_pairs: Vec<(String, String)> =
                                            svc.environment.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                                        env_pairs.sort_by(|a, b| a.0.cmp(&b.0));
                                        let env_rows: Vec<DockerEnvRow> = env_pairs
                                            .into_iter()
                                            .map(|(k, v)| DockerEnvRow {
                                                key_input: cx.new(|cx| {
                                                    let mut st = InputState::new(window, cx).placeholder(if is_es_l { "Variable" } else { "Key" });
                                                    st.set_value(&k, window, cx);
                                                    st
                                                }),
                                                value_input: cx.new(|cx| {
                                                    let mut st = InputState::new(window, cx).placeholder(if is_es_l { "Valor" } else { "Value" });
                                                    st.set_value(&v, window, cx);
                                                    st
                                                }),
                                            })
                                            .collect();

                                        let volume_rows: Vec<DockerVolumeRow> = svc
                                            .volumes
                                            .iter()
                                            .map(|vol| {
                                                let (src_v, tgt_v) = if let Some((s, t)) = vol.split_once(':') {
                                                    (s.trim().to_string(), t.trim().to_string())
                                                } else {
                                                    (vol.trim().to_string(), String::new())
                                                };
                                                DockerVolumeRow {
                                                    source_input: cx.new(|cx| {
                                                        let mut st = InputState::new(window, cx).placeholder(if is_es_l { "Volumen o ruta host" } else { "Volume or host path" });
                                                        st.set_value(&src_v, window, cx);
                                                        st
                                                    }),
                                                    target_input: cx.new(|cx| {
                                                        let mut st = InputState::new(window, cx).placeholder("/data/db");
                                                        st.set_value(&tgt_v, window, cx);
                                                        st
                                                    }),
                                                    dropdown_open: false,
                                                }
                                            })
                                            .collect();

                                        let mut network_options = vec![
                                            "bridge".to_string(),
                                            "host".to_string(),
                                            "none".to_string(),
                                        ];
                                        let selected_network_index = if let Some(net) = svc.network.as_deref() {
                                            if let Some(pos) = network_options.iter().position(|n| n == net) {
                                                pos
                                            } else {
                                                network_options.push(net.to_string());
                                                network_options.len() - 1
                                            }
                                        } else {
                                            0
                                        };
                                        let restart_options = vec![
                                            "no",
                                            "always",
                                            "unless-stopped",
                                            "on-failure",
                                        ];
                                        let selected_restart_index = svc
                                            .restart_policy
                                            .as_deref()
                                            .and_then(|p| restart_options.iter().position(|r| *r == p))
                                            .unwrap_or(0);
                                        let has_advanced = !env_rows.is_empty()
                                            || !volume_rows.is_empty()
                                            || !svc.ports.is_empty()
                                            || svc.network.as_deref().is_some_and(|n| n != "bridge")
                                            || svc.restart_policy.as_deref().is_some_and(|r| r != "no")
                                            || svc.extra_args.as_deref().is_some_and(|e| !e.trim().is_empty());

                                        this.docker_create_modal = Some(DockerCreateModal {
                                            cell_id,
                                            editing_service_id: Some(svc.id.clone()),
                                            was_running: is_running,
                                            existing_container_id: cid_for_edit.clone(),
                                            name_input,
                                            image_input,
                                            auto_start: svc.auto_start,
                                            show_advanced: has_advanced,
                                            env_rows,
                                            volume_rows,
                                            available_volumes: Vec::new(),
                                            network_options,
                                            selected_network_index,
                                            network_dropdown_open: false,
                                            host_port_input,
                                            container_port_input,
                                            restart_options,
                                            selected_restart_index,
                                            restart_dropdown_open: false,
                                            extra_args_input,
                                            error: None,
                                        });
                                        cx.notify();
                                        cx.spawn(async move |this, cx| {
                                            let (volumes, networks) = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    (list_docker_volumes(), list_docker_networks())
                                                })
                                                .await;
                                            let _ = this.update(cx, |view, cx| {
                                                if let Some(m) = view.docker_create_modal.as_mut() {
                                                    m.available_volumes = volumes;
                                                    if !networks.is_empty() {
                                                        let current = m
                                                            .network_options
                                                            .get(m.selected_network_index)
                                                            .cloned();
                                                        m.network_options = networks;
                                                        if let Some(cur) = current {
                                                            if let Some(pos) = m
                                                                .network_options
                                                                .iter()
                                                                .position(|n| n == &cur)
                                                            {
                                                                m.selected_network_index = pos;
                                                            } else {
                                                                m.network_options.push(cur);
                                                                m.selected_network_index =
                                                                    m.network_options.len() - 1;
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                }
                                            });
                                        })
                                        .detach();
                                    }))
                                    .child(lbl_edit),
                            )
                            .child(
                                div()
                                    .id("dk-ctx-delete")
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_item_bg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.docker_context_menu = None;
                                        this.docker_delete_confirm =
                                            Some(DockerDeleteConfirmModal {
                                                cell_id,
                                                service_id: svc_for_del.clone(),
                                                container_id: cid_for_del.clone(),
                                                is_running,
                                            });
                                        cx.notify();
                                    }))
                                    .child(lbl_delete),
                            ),
                    )
                    .into_any_element()
            });

        let docker_delete_confirm_overlay: Option<AnyElement> =
            self.docker_delete_confirm.as_ref().map(|confirm| {
                let cell_id = confirm.cell_id;
                let service_id = confirm.service_id.clone();
                let container_id = confirm.container_id.clone();
                let is_running = confirm.is_running;
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es {
                    "Eliminar contenedor"
                } else {
                    "Delete container"
                };
                let prompt = if is_es {
                    if is_running {
                        format!(
                            "¿Deseas eliminar \"{service_id}\"? El contenedor está corriendo y se detendrá."
                        )
                    } else {
                        format!("¿Deseas eliminar \"{service_id}\" del workspace?")
                    }
                } else if is_running {
                    format!(
                        "Do you want to delete \"{service_id}\"? The running container will be stopped."
                    )
                } else {
                    format!("Do you want to delete \"{service_id}\" from the workspace?")
                };

                div()
                    .id("dk-del-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.docker_delete_confirm = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("dk-del-modal")
                            .occlude()
                            .v_flex()
                            .w(px(380.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(prompt),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("dk-del-cancel")
                                            .small()
                                            .ghost()
                                            .label(if is_es { "Cancelar" } else { "Cancel" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.docker_delete_confirm = None;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("dk-del-confirm")
                                            .small()
                                            .danger()
                                            .label(if is_es { "Eliminar" } else { "Delete" })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.docker_delete_confirm = None;
                                                if let Some(cfg_path) =
                                                    &this.state.workspace_config_path
                                                    && let Ok(mut cfg) =
                                                        WorkspaceConfig::load_from_file(cfg_path)
                                                {
                                                    cfg.services
                                                        .docker
                                                        .retain(|s| s.id != service_id);
                                                    let _ = cfg.save_to_file(cfg_path);
                                                }
                                                let ws_id = this.state.workspace_id.clone();
                                                let target = container_id
                                                    .clone()
                                                    .unwrap_or_else(|| {
                                                        forja_container_name(&ws_id, &service_id)
                                                    });
                                                let cid_removed = container_id.clone();
                                                if let Some(p) =
                                                    this.docker_panels.get_mut(&cell_id)
                                                {
                                                    p.configured_services
                                                        .retain(|s| s.id != service_id);
                                                    p.busy_services.remove(&service_id);
                                                    if let Some(cid) = cid_removed.as_deref() {
                                                        p.remove_started_container(cid);
                                                    }
                                                    if cid_removed.is_some()
                                                        && p.selected_container_id == cid_removed
                                                    {
                                                        p.selected_container_id = None;
                                                        p.selected_logs.clear();
                                                    }
                                                }
                                                cx.notify();
                                                cx.spawn(async move |this, cx| {
                                                    let snap = cx
                                                        .background_executor()
                                                        .spawn(async move {
                                                            let _ =
                                                                stop_and_remove_container(&target);
                                                            inspect_docker()
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |view, cx| {
                                                        if let Some(p) =
                                                            view.docker_panels.get_mut(&cell_id)
                                                        {
                                                            p.snapshot = snap;
                                                        }
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        let git_repo_menu_overlay: Option<AnyElement> = self.git_repo_menu.as_ref().map(|menu| {
            let pos = menu.position;
            let cell_id = menu.cell_id;
            let hover_item_bg = theme.secondary;
            let menu_w = 210.0_f32;
            let menu_x = f32::from(pos.x).max(8.0);
            let menu_y = f32::from(pos.y) + 12.0;
            let is_es = self.state.locale == Locale::Es;
            let lbl_new = if is_es {
                "Nuevo repositorio"
            } else {
                "New repository"
            };
            let lbl_open = if is_es {
                "Abrir repositorio"
            } else {
                "Open repository"
            };
            let lbl_clone = if is_es {
                "Clonar repositorio"
            } else {
                "Clone repository"
            };

            div()
                .id("git-repo-menu-backdrop")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.git_repo_menu = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.git_repo_menu = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("git-repo-menu")
                        .occlude()
                        .v_flex()
                        .absolute()
                        .left(px(menu_x))
                        .top(px(menu_y))
                        .w(px(menu_w))
                        .p_1()
                        .gap_0p5()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .shadow_md()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .id("git-menu-new-repo")
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(theme.foreground)
                                .hover(move |s| s.bg(hover_item_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.git_repo_menu = None;
                                    let prompt = if is_es {
                                        "Seleccionar carpeta para nuevo repositorio"
                                    } else {
                                        "Select folder for new repository"
                                    };
                                    let rx = cx.prompt_for_paths(PathPromptOptions {
                                        files: false,
                                        directories: true,
                                        multiple: false,
                                        prompt: Some(prompt.into()),
                                    });
                                    cx.spawn_in(window, async move |view, cx| {
                                        if let Ok(Ok(Some(paths))) = rx.await
                                            && let Some(dir) = paths.into_iter().next()
                                        {
                                            let _ = view.update_in(cx, |this, _, cx| {
                                                match init_repo(&dir) {
                                                    Ok(()) => {
                                                        let canon =
                                                            this.add_folder_to_workspace(dir);
                                                        if let Some(p) =
                                                            this.git_panels.get_mut(&cell_id)
                                                        {
                                                            p.selected_repo_path = Some(canon);
                                                            p.selected_commit_id = None;
                                                            p.selected_file = None;
                                                            p.last_error = None;
                                                        }
                                                        this.status_message = if is_es {
                                                            "Repositorio inicializado y agregado al workspace".into()
                                                        } else {
                                                            "Repository initialized and added to workspace".into()
                                                        };
                                                    }
                                                    Err(err) => {
                                                        if let Some(p) =
                                                            this.git_panels.get_mut(&cell_id)
                                                        {
                                                            p.last_error = Some(err.to_string());
                                                        }
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        }
                                    })
                                    .detach();
                                    cx.notify();
                                }))
                                .child(
                                    svg()
                                        .path(ICON_FOLDER_PLUS_OUTLINE)
                                        .size(px(14.0))
                                        .flex_shrink_0()
                                        .text_color(theme.foreground),
                                )
                                .child(lbl_new),
                        )
                        .child(
                            div()
                                .id("git-menu-open-repo")
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(theme.foreground)
                                .hover(move |s| s.bg(hover_item_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.git_repo_menu = None;
                                    let prompt = if is_es {
                                        "Abrir repositorio Git"
                                    } else {
                                        "Open Git repository"
                                    };
                                    let rx = cx.prompt_for_paths(PathPromptOptions {
                                        files: false,
                                        directories: true,
                                        multiple: false,
                                        prompt: Some(prompt.into()),
                                    });
                                    cx.spawn_in(window, async move |view, cx| {
                                        if let Ok(Ok(Some(paths))) = rx.await
                                            && let Some(dir) = paths.into_iter().next()
                                        {
                                            let _ = view.update_in(cx, |this, _, cx| {
                                                match open_existing_repo(&dir) {
                                                    Ok(canon) => {
                                                        let canon =
                                                            this.add_folder_to_workspace(canon);
                                                        if let Some(p) =
                                                            this.git_panels.get_mut(&cell_id)
                                                        {
                                                            p.selected_repo_path = Some(canon);
                                                            p.selected_commit_id = None;
                                                            p.selected_file = None;
                                                            p.last_error = None;
                                                        }
                                                        this.status_message = if is_es {
                                                            "Repositorio abierto y agregado al workspace".into()
                                                        } else {
                                                            "Repository opened and added to workspace".into()
                                                        };
                                                    }
                                                    Err(err) => {
                                                        if let Some(p) =
                                                            this.git_panels.get_mut(&cell_id)
                                                        {
                                                            p.last_error = Some(err.to_string());
                                                        }
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        }
                                    })
                                    .detach();
                                    cx.notify();
                                }))
                                .child(
                                    svg()
                                        .path(ICON_FOLDER_OUTLINE)
                                        .size(px(14.0))
                                        .flex_shrink_0()
                                        .text_color(theme.foreground),
                                )
                                .child(lbl_open),
                        )
                        .child(
                            div()
                                .id("git-menu-clone-repo")
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .text_xs()
                                .text_color(theme.foreground)
                                .hover(move |s| s.bg(hover_item_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.git_repo_menu = None;
                                    let default_dest = if this
                                        .state
                                        .workspace_root
                                        .join(".git")
                                        .exists()
                                    {
                                        this.state
                                            .workspace_root
                                            .parent()
                                            .unwrap_or(&this.state.workspace_root)
                                            .to_path_buf()
                                    } else {
                                        this.state.workspace_root.clone()
                                    };
                                    let source_url_input = cx.new(|cx| {
                                        InputState::new(window, cx)
                                            .placeholder("https://github.com/org/repo.git")
                                    });
                                    let repo_name_input = cx.new(|cx| {
                                        InputState::new(window, cx)
                                            .placeholder(if is_es { "Opcional (se deduce de la URL)" } else { "Optional (auto-detected from URL)" })
                                    });
                                    let dest_str = default_dest.to_string_lossy().into_owned();
                                    let dest_path_input = cx.new(|cx| {
                                        let mut st = InputState::new(window, cx);
                                        st.set_value(&dest_str, window, cx);
                                        st
                                    });
                                    this.git_clone_modal = Some(GitCloneRepoModal {
                                        cell_id,
                                        source_url_input,
                                        repo_name_input,
                                        dest_path_input,
                                        cloning: false,
                                        error: None,
                                    });
                                    cx.notify();
                                }))
                                .child(
                                    svg()
                                        .path(ICON_TRAY_ARROW_DOWN)
                                        .size(px(14.0))
                                        .flex_shrink_0()
                                        .text_color(theme.foreground),
                                )
                                .child(lbl_clone),
                        ),
                )
                .into_any_element()
        });

        let git_clone_modal_overlay: Option<AnyElement> =
            self.git_clone_modal.as_ref().map(|modal| {
                let is_es = self.state.locale == Locale::Es;
                let title = if is_es {
                    "Clonar repositorio"
                } else {
                    "Clone Repository"
                };
                let lbl_source = "Source URL";
                let lbl_name = "Repository Name";
                let lbl_dest = "Destination Path";
                let lbl_cancel = t(self.state.locale, TextKey::BtnCancel);
                let lbl_clone = if modal.cloning {
                    if is_es { "Clonando..." } else { "Cloning..." }
                } else {
                    "Clone"
                };

                let cell_id = modal.cell_id;
                let source_url_input = modal.source_url_input.clone();
                let repo_name_input = modal.repo_name_input.clone();
                let dest_path_input = modal.dest_path_input.clone();
                let dest_path_browse = dest_path_input.clone();
                let source_url_submit = source_url_input.clone();
                let repo_name_submit = repo_name_input.clone();
                let dest_path_submit = dest_path_input.clone();
                let cloning = modal.cloning;
                let err_msg = modal.error.clone();

                div()
                    .id("git-clone-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .on_scroll(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if !this.git_clone_modal.as_ref().is_some_and(|m| m.cloning) {
                                this.git_clone_modal = None;
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, _, cx| {
                            if !this.git_clone_modal.as_ref().is_some_and(|m| m.cloning) {
                                this.git_clone_modal = None;
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        div()
                            .id("git-clone-modal")
                            .occlude()
                            .v_flex()
                            .w(px(520.0))
                            .p_4()
                            .gap_3()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(125.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(lbl_source),
                                    )
                                    .child(div().flex_1().min_w_0().child(Input::new(&source_url_input).small())),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(125.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(lbl_name),
                                    )
                                    .child(div().flex_1().min_w_0().child(Input::new(&repo_name_input).small())),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(125.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(lbl_dest),
                                    )
                                    .child(div().flex_1().min_w_0().child(Input::new(&dest_path_input).small()))
                                    .child(
                                        Button::new("git-clone-browse")
                                            .small()
                                            .label("...")
                                            .on_click(cx.listener(move |_, _, window, cx| {
                                                let prompt = if is_es {
                                                    "Seleccionar carpeta destino"
                                                } else {
                                                    "Select destination folder"
                                                };
                                                let rx = cx.prompt_for_paths(PathPromptOptions {
                                                    files: false,
                                                    directories: true,
                                                    multiple: false,
                                                    prompt: Some(prompt.into()),
                                                });
                                                let input_ref = dest_path_browse.clone();
                                                cx.spawn_in(window, async move |_, cx| {
                                                    if let Ok(Ok(Some(paths))) = rx.await
                                                        && let Some(dir) = paths.into_iter().next()
                                                    {
                                                        let dir_str =
                                                            dir.to_string_lossy().into_owned();
                                                        let _ = cx.update(|window, cx| {
                                                            input_ref.update(cx, |st, cx| {
                                                                st.set_value(&dir_str, window, cx);
                                                            });
                                                        });
                                                    }
                                                })
                                                .detach();
                                            })),
                                    ),
                            )
                            .when_some(err_msg, |el, err| {
                                el.child(div().text_xs().text_color(theme.danger).child(err))
                            })
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("git-clone-cancel")
                                            .ghost()
                                            .small()
                                            .label(lbl_cancel)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if !this
                                                    .git_clone_modal
                                                    .as_ref()
                                                    .is_some_and(|m| m.cloning)
                                                {
                                                    this.git_clone_modal = None;
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("git-clone-submit")
                                            .primary()
                                            .small()
                                            .label(lbl_clone)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if cloning {
                                                    return;
                                                }
                                                let source_url = source_url_submit
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let repo_name = repo_name_submit
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                let dest_path = dest_path_submit
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if source_url.is_empty() || dest_path.is_empty() {
                                                    if let Some(m) = this.git_clone_modal.as_mut() {
                                                        m.error = Some(if is_es {
                                                            "Source URL y Destination Path son obligatorios.".into()
                                                        } else {
                                                            "Source URL and Destination Path are required.".into()
                                                        });
                                                    }
                                                    cx.notify();
                                                    return;
                                                }
                                                if let Some(m) = this.git_clone_modal.as_mut() {
                                                    m.cloning = true;
                                                    m.error = None;
                                                }
                                                cx.notify();

                                                let dest_buf = PathBuf::from(&dest_path);
                                                let opt_name = if repo_name.is_empty() {
                                                    None
                                                } else {
                                                    Some(repo_name)
                                                };
                                                let task = cx.background_executor().spawn(
                                                    async move {
                                                        clone_repo(
                                                            &source_url,
                                                            &dest_buf,
                                                            opt_name.as_deref(),
                                                        )
                                                    },
                                                );
                                                cx.spawn_in(window, async move |view, cx| {
                                                    let res = task.await;
                                                    let _ = view.update_in(cx, |this, _, cx| {
                                                        match res {
                                                            Ok(canon) => {
                                                                let canon = this
                                                                    .add_folder_to_workspace(canon);
                                                                if let Some(p) = this
                                                                    .git_panels
                                                                    .get_mut(&cell_id)
                                                                {
                                                                    p.selected_repo_path =
                                                                        Some(canon);
                                                                    p.selected_commit_id = None;
                                                                    p.selected_file = None;
                                                                    p.last_error = None;
                                                                }
                                                                this.git_clone_modal = None;
                                                                this.status_message = if is_es {
                                                                    "Repositorio clonado y agregado al workspace".into()
                                                                } else {
                                                                    "Repository cloned and added to workspace".into()
                                                                };
                                                            }
                                                            Err(err) => {
                                                                if let Some(m) =
                                                                    this.git_clone_modal.as_mut()
                                                                {
                                                                    m.cloning = false;
                                                                    m.error =
                                                                        Some(err.to_string());
                                                                }
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            });

        div()
            .id(ElementId::Name(
                format!("win-root-{}", self.target_window_id).into(),
            ))
            .track_focus(&self.root_focus_handle)
            .on_action(cx.listener(|this, _: &CloseActiveTab, window, cx| {
                this.close_active_tab_in_window(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPaletteAction, window, cx| {
                this.open_palette(PaletteMode::Commands, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenQuickOpenAction, window, cx| {
                this.open_palette(PaletteMode::QuickOpen, window, cx);
            }))
            .on_action(cx.listener(|this, _: &DismissOverlayAction, window, cx| {
                let mut changed = false;
                if this.palette.take().is_some() {
                    window.focus(&this.root_focus_handle, cx);
                    changed = true;
                }
                if this.file_manager_context_menu.take().is_some() {
                    changed = true;
                }
                if this.file_manager_options_menu.take().is_some() {
                    changed = true;
                }
                if this.file_manager_create_prompt.take().is_some() {
                    changed = true;
                }
                if this.file_manager_delete_confirm.take().is_some() {
                    changed = true;
                }
                if this.terminal_options_menu.take().is_some() {
                    changed = true;
                }
                if this.code_editor_options_menu.take().is_some() {
                    changed = true;
                }
                if this.code_editor_save_confirm.take().is_some() {
                    changed = true;
                }
                if this.markdown_editor_options_menu.take().is_some() {
                    changed = true;
                }
                if this.git_repo_menu.take().is_some() {
                    changed = true;
                }
                if !this.git_clone_modal.as_ref().is_some_and(|m| m.cloning)
                    && this.git_clone_modal.take().is_some()
                {
                    changed = true;
                }
                if this.markdown_editor_save_confirm.take().is_some() {
                    changed = true;
                }
                if this.process_create_modal.take().is_some() {
                    changed = true;
                }
                if this.docker_create_modal.take().is_some() {
                    changed = true;
                }
                if this.docker_context_menu.take().is_some() {
                    changed = true;
                }
                if this.docker_delete_confirm.take().is_some() {
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, action: &OpenToolAction, _, cx| {
                this.open_tool_kind(action.tool, action.placement, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetLayoutAction, _, cx| {
                this.reset_layout(cx);
            }))
            .on_action(cx.listener(|this, _: &ReattachWindowAction, window, cx| {
                if !this.is_main_window {
                    let win_id = this.target_window_id;
                    if this
                        .mutate_layout("Ventana reacoplada", cx, |layout| {
                            layout.reattach_window(win_id)
                        })
                        .is_some()
                    {
                        window.remove_window();
                    }
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some(mut resize) = this.active_resize else {
                    return;
                };
                if !event.dragging() {
                    this.active_resize = None;
                    let snap = this
                        .state
                        .layout
                        .lock()
                        .expect("mutex layout envenenado")
                        .clone();
                    this.persist_snapshot(snap, "Grid redimensionado", cx);
                    return;
                }

                let viewport = window.viewport_size();
                let dx = f32::from(event.position.x - resize.last_mouse_pos.x);
                let dy = f32::from(event.position.y - resize.last_mouse_pos.y);
                resize.last_mouse_pos = event.position;
                this.active_resize = Some(resize);

                let mut guard = this.state.layout.lock().expect("mutex layout envenenado");
                match resize.axis {
                    ResizeAxis::Column { left_id, right_id } => {
                        let total_w = f32::from(viewport.width).max(200.0);
                        let weight_sum: f32 = guard
                            .window_by_id(this.target_window_id)
                            .map(|w| w.columns.iter().map(|c| c.width_weight).sum())
                            .unwrap_or(1.0)
                            .max(1.0);
                        let delta = (dx / total_w) * weight_sum;
                        let _ = guard.resize_adjacent_columns(left_id, right_id, delta);
                    }
                    ResizeAxis::Cell { top_id, bottom_id } => {
                        let total_h = f32::from(viewport.height).max(200.0);
                        let weight_sum: f32 = guard
                            .window_by_id(this.target_window_id)
                            .and_then(|w| {
                                w.columns.iter().find(|c| {
                                    c.cells.iter().any(|cell| cell.id == top_id)
                                })
                            })
                            .map(|c| c.cells.iter().map(|cell| cell.height_weight).sum())
                            .unwrap_or(1.0)
                            .max(1.0);
                        let delta = (dy / total_h) * weight_sum;
                        let _ = guard.resize_adjacent_cells(top_id, bottom_id, delta);
                    }
                }
                drop(guard);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.active_resize.take().is_some() {
                        let snap = this
                            .state
                            .layout
                            .lock()
                            .expect("mutex layout envenenado")
                            .clone();
                        this.persist_snapshot(snap, "Grid redimensionado", cx);
                    }
                }),
            )
            .relative()
            .v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(grid_body)
            .child(bottom_bar)
            .when_some(palette_overlay, |el, overlay| el.child(overlay))
            .when_some(fm_context_overlay, |el, overlay| el.child(overlay))
            .when_some(fm_options_overlay, |el, overlay| el.child(overlay))
            .when_some(rest_add_menu_overlay, |el, overlay| el.child(overlay))
            .when_some(rest_method_menu_overlay, |el, overlay| el.child(overlay))
            .when_some(rest_header_preset_menu_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(rest_delete_confirm_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(rest_body_kind_menu_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(rest_import_menu_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(rest_openapi_import_modal_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(rest_sidebar_mode_menu_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(fm_delete_confirm_overlay, |el, overlay| el.child(overlay))
            .when_some(terminal_options_overlay, |el, overlay| el.child(overlay))
            .when_some(code_editor_options_overlay, |el, overlay| el.child(overlay))
            .when_some(code_editor_save_confirm_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(markdown_editor_options_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(markdown_editor_save_confirm_overlay, |el, overlay| {
                el.child(overlay)
            })
            .when_some(process_create_overlay, |el, overlay| el.child(overlay))
            .when_some(docker_create_overlay, |el, overlay| el.child(overlay))
            .when_some(docker_context_menu_overlay, |el, overlay| el.child(overlay))
            .when_some(docker_delete_confirm_overlay, |el, overlay| el.child(overlay))
            .when_some(git_repo_menu_overlay, |el, overlay| el.child(overlay))
            .when_some(git_clone_modal_overlay, |el, overlay| el.child(overlay))
    }
}

fn create_tab_drag_marker(
    dragged: &DraggedTab,
    slot: &Arc<Mutex<Option<(PathBuf, DraggedTab)>>>,
) -> Option<ExternalDragPayload> {
    let marker_path =
        std::env::temp_dir().join(format!("forja-tab-{}.forjatab", Uuid::new_v4()));
    if std::fs::write(&marker_path, b"").is_err() {
        return None;
    }
    let mut guard = slot.lock().expect("mutex cross_window_drag_tab envenenado");
    if let Some((old_path, _)) = guard.take() {
        let _ = std::fs::remove_file(old_path);
    }
    *guard = Some((marker_path.clone(), dragged.clone()));
    Some(ExternalDragPayload::Files(FileDragPaths::new([(
        marker_path,
        false,
    )])))
}

fn consume_cross_window_tab(
    external: &ExternalPaths,
    slot: &Arc<Mutex<Option<(PathBuf, DraggedTab)>>>,
) -> Option<DraggedTab> {
    let mut guard = slot.lock().expect("mutex cross_window_drag_tab envenenado");
    let (marker_path, _) = guard.as_ref()?;
    let marker_name = marker_path.file_name();
    let matched = external.paths().iter().any(|p| {
        p == marker_path || (marker_name.is_some() && p.file_name() == marker_name)
    });
    if matched {
        let (path, dragged) = guard.take()?;
        let _ = std::fs::remove_file(path);
        Some(dragged)
    } else {
        None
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
        return ToolTab::FileManager {
            current_path: rel,
            view_mode: FileManagerViewMode::Columns,
            expanded_dirs: Vec::new(),
        };
    }

    let ext = dragged
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "md" | "markdown" => ToolTab::markdown_editor_with_file(rel, MarkdownViewMode::Split),
        "pdf" | "png" | "jpg" | "jpeg" | "svg" | "webp" | "gif" | "bmp" => {
            ToolTab::MediaPdfViewer { path: rel }
        }
        _ => ToolTab::code_editor_with_file(rel, Some(1)),
    }
}

fn keystroke_to_pty_bytes(keystroke: &Keystroke) -> Option<Vec<u8>> {
    if keystroke.modifiers.platform {
        return None;
    }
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

fn snap_to_char_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn find_urls_in_text(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut urls = Vec::new();
    let mut search_start = 0;

    while search_start < text.len() {
        let rest = &text[search_start..];
        let next_http = rest.find("http://");
        let next_https = rest.find("https://");
        let rel_start = match (next_http, next_https) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };

        let start = search_start + rel_start;
        let after = &text[start..];
        let mut end_rel = after.len();
        for (offset, ch) in after.char_indices() {
            if ch.is_whitespace()
                || ch.is_control()
                || matches!(ch, '"' | '\'' | '<' | '>' | '`')
            {
                end_rel = offset;
                break;
            }
        }
        let mut end = start + end_rel;
        while end > start {
            let Some(last_ch) = text[start..end].chars().next_back() else {
                break;
            };
            if matches!(last_ch, '.' | ',' | ';' | ')' | ']' | '}') {
                end -= last_ch.len_utf8();
            } else {
                break;
            }
        }

        let candidate = &text[start..end];
        if candidate.len() > "http://".len() && candidate != "https://" {
            urls.push((start..end, candidate.to_string()));
        }
        search_start = end.max(start + 1);
    }

    urls
}

fn build_process_log_highlights(
    text_len: usize,
    ansi_spans: &[(std::ops::Range<usize>, forja_tools::AnsiStyle)],
    url_ranges: &[(std::ops::Range<usize>, String)],
    selection: Option<std::ops::Range<usize>>,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    if text_len == 0 {
        return Vec::new();
    }

    let mut bounds = Vec::with_capacity(
        2 + ansi_spans.len() * 2 + url_ranges.len() * 2 + usize::from(selection.is_some()) * 2,
    );
    bounds.push(0);
    bounds.push(text_len);
    for (r, _) in ansi_spans {
        bounds.push(r.start.min(text_len));
        bounds.push(r.end.min(text_len));
    }
    for (r, _) in url_ranges {
        bounds.push(r.start.min(text_len));
        bounds.push(r.end.min(text_len));
    }
    if let Some(sel) = &selection {
        bounds.push(sel.start.min(text_len));
        bounds.push(sel.end.min(text_len));
    }
    bounds.sort_unstable();
    bounds.dedup();

    let mut result = Vec::new();
    for pair in bounds.windows(2) {
        let seg_start = pair[0];
        let seg_end = pair[1];
        if seg_start >= seg_end {
            continue;
        }

        let ansi = ansi_spans
            .iter()
            .find(|(r, _)| r.start <= seg_start && seg_end <= r.end)
            .map(|(_, st)| *st);
        let is_url = url_ranges
            .iter()
            .any(|(r, _)| r.start <= seg_start && seg_end <= r.end);
        let is_selected = selection
            .as_ref()
            .is_some_and(|sel| sel.start <= seg_start && seg_end <= sel.end);

        if ansi.is_none() && !is_url && !is_selected {
            continue;
        }

        let st = ansi.unwrap_or_default();
        let (mut fg_color, mut bg_color) = if st.inverse {
            (
                Some(Hsla::from(rgb(st.bg.unwrap_or(0x111318)))),
                Some(Hsla::from(rgb(st.fg.unwrap_or(0xd1d5db)))),
            )
        } else {
            (
                st.fg.map(|c| Hsla::from(rgb(c))),
                st.bg.map(|c| Hsla::from(rgb(c))),
            )
        };

        if is_url && fg_color.is_none() {
            fg_color = Some(Hsla::from(rgb(0x60a5fa)));
        }
        if is_selected {
            bg_color = Some(hsla(0.6, 0.75, 0.45, 0.45));
        }

        let has_style = fg_color.is_some()
            || bg_color.is_some()
            || st.bold
            || st.dim
            || st.italic
            || st.underline
            || is_url;
        if !has_style {
            continue;
        }

        result.push((
            seg_start..seg_end,
            HighlightStyle {
                color: fg_color,
                background_color: bg_color,
                font_weight: st.bold.then_some(FontWeight::BOLD),
                font_style: st.italic.then_some(FontStyle::Italic),
                underline: (st.underline || is_url).then_some(UnderlineStyle {
                    thickness: px(1.0),
                    color: None,
                    wavy: false,
                }),
                fade_out: st.dim.then_some(0.35),
                ..Default::default()
            },
        ));
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn find_urls_in_text_extracts_http_and_https_links() {
        let sample = "Local: http://localhost:3031/ and docs at https://example.com/path?a=1.";
        let urls = find_urls_in_text(sample);
        assert_eq!(urls.len(), 2);
        assert_eq!(urls[0].1, "http://localhost:3031/");
        assert_eq!(urls[1].1, "https://example.com/path?a=1");
        assert_eq!(&sample[urls[0].0.clone()], "http://localhost:3031/");
        assert_eq!(&sample[urls[1].0.clone()], "https://example.com/path?a=1");
    }

    #[::core::prelude::v1::test]
    fn dracula_theme_json_parses_with_spec_colors() {
        let theme_set: ThemeSet =
            serde_json::from_str(DRACULA_THEME_JSON).expect("dracula.json debe ser un ThemeSet válido");
        assert_eq!(theme_set.themes.len(), 2);

        let alucard = theme_set
            .themes
            .iter()
            .find(|t| t.name.as_ref() == "Alucard")
            .expect("Debe incluir Alucard");
        assert_eq!(alucard.mode, ThemeMode::Light);
        let alucard_hl = alucard
            .highlight
            .as_ref()
            .expect("Alucard debe definir colores de resaltado");
        assert!(alucard_hl.syntax.keyword.is_some());
        assert!(alucard_hl.syntax.function.is_some());
        assert!(alucard_hl.syntax.string.is_some());
        assert!(alucard_hl.syntax.comment.is_some());

        let dracula = theme_set
            .themes
            .iter()
            .find(|t| t.name.as_ref() == "Dracula")
            .expect("Debe incluir Dracula");
        assert_eq!(dracula.mode, ThemeMode::Dark);
        let dracula_hl = dracula
            .highlight
            .as_ref()
            .expect("Dracula debe definir colores de resaltado");
        assert!(dracula_hl.syntax.keyword.is_some());
        assert!(dracula_hl.syntax.function.is_some());
        assert!(dracula_hl.syntax.string.is_some());
        assert!(dracula_hl.syntax.comment.is_some());
    }
}
