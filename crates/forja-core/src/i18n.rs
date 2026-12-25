use serde::{Deserialize, Serialize};

/// Idiomas soportados por Forja ADE. Por defecto inglés (`En`), ampliable agregando nuevas variantes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    #[default]
    En,
    Es,
}

impl Locale {
    /// Interpreta un tag de idioma BCP-47 o POSIX (`es`, `es-MX`, `es_ES.UTF-8`, `en-US`, etc.).
    pub fn from_tag(tag: &str) -> Self {
        let primary = tag
            .trim()
            .split(['-', '_', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match primary.as_str() {
            "es" => Self::Es,
            _ => Self::En,
        }
    }

    /// Detecta el idioma del sistema operativo (con override opcional mediante `FORJA_LANG`).
    pub fn detect_system() -> Self {
        if let Ok(override_lang) = std::env::var("FORJA_LANG")
            && !override_lang.trim().is_empty()
        {
            return Self::from_tag(&override_lang);
        }
        if let Some(sys_tag) = sys_locale::get_locale() {
            return Self::from_tag(&sys_tag);
        }
        for env_var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(env_var)
                && !val.trim().is_empty()
            {
                return Self::from_tag(&val);
            }
        }
        Self::En
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }
}

/// Claves tipadas de localización para menús y componentes de interfaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKey {
    MenuQuit,
    MenuSwitchWorkspace,
    MenuWindow,
    MenuCloseTab,
    MenuReattachWindow,
    MenuCommandPalette,
    MenuQuickOpen,
    MenuAppearance,
    MenuAppearanceWindow,
    MenuAppearanceEditor,
    MenuAppearanceMarkdown,
    MenuAppearanceMode,
    MenuAppearanceTheme,
    MenuThemeClassic,
    MenuThemeDracula,
    MenuAppearanceSystem,
    MenuAppearanceLight,
    MenuAppearanceDark,
    MenuTools,
    MenuOpenActiveTab,
    MenuColumnLeft,
    MenuRowBelow,
    MenuColumnRight,
    MenuResetLayout,
    WindowDetachedTitle,
    ToolChat,
    ToolFiles,
    ToolTerminal,
    ToolProcesses,
    ToolCodeEditor,
    ToolMarkdown,
    ToolGitVisual,
    ToolBrowserCdp,
    ToolRestClient,
    ToolDatabase,
    ToolDocker,
    ToolMobile,
    ToolMediaPdf,
    ToolTodo,
    TodoTopics,
    TodoNewTopicPlaceholder,
    TodoNewTaskPlaceholder,
    TodoNewSubtaskPlaceholder,
    TodoEmptyTopics,
    TodoSelectTopic,
    TodoEmptyTasks,
    TodoTasksLabel,
    StatusLayoutLoaded,
    StatusDetachedWindow,
    StatusLayoutReset,
    StatusTabSelected,
    StatusTabClosed,
    StatusTabClosedShortcut,
    StatusTabAdded,
    StatusColumnSplit,
    StatusCellSplit,
    StatusPanelDetached,
    StatusWindowReattached,
    StatusWindowClosed,
    StatusGridResized,
    BtnAddTab,
    BtnOpen,
    BtnRoot,
    BtnSave,
    BtnGoToLine,
    BtnFindReplace,
    BtnReload,
    BtnGo,
    BtnReplaceAll,
    BtnSend,
    BtnBranch,
    BtnApprove,
    BtnReject,
    BtnStart,
    BtnStop,
    BtnClear,
    BtnRestart,
    BtnDropHere,
    BtnCancel,
    PlaceholderChat,
    PlaceholderGoToLine,
    PlaceholderFind,
    PlaceholderReplace,
    PlaceholderCommandPalette,
    PlaceholderQuickOpen,
    ChatEmptyHint,
    ChatYou,
    ChatThinking,
    ChatPermissionRequired,
    ProcessEmptyHint,
    ProcessNoneConfigured,
    MinimapTitle,
    EmptyCell,
    CodeEditorEmptyHint,
    MarkdownEditorEmptyHint,
    DiffOff,
    DiffInline,
    DiffSplit,
    LinesLabel,
}

/// Devuelve la cadena localizada para `key` en el `locale` indicado.
pub fn t(locale: Locale, key: TextKey) -> &'static str {
    match (locale, key) {
        (Locale::En, TextKey::MenuQuit) => "Quit",
        (Locale::Es, TextKey::MenuQuit) => "Salir",

        (Locale::En, TextKey::MenuSwitchWorkspace) => "Switch Workspace...",
        (Locale::Es, TextKey::MenuSwitchWorkspace) => "Cambiar workspace...",

        (Locale::En, TextKey::MenuWindow) => "Window",
        (Locale::Es, TextKey::MenuWindow) => "Ventana",

        (Locale::En, TextKey::MenuCloseTab) => "Close Tab",
        (Locale::Es, TextKey::MenuCloseTab) => "Cerrar pestaña",

        (Locale::En, TextKey::MenuReattachWindow) => "Reattach Window",
        (Locale::Es, TextKey::MenuReattachWindow) => "Reacoplar ventana",

        (Locale::En, TextKey::MenuCommandPalette) => "Command Palette",
        (Locale::Es, TextKey::MenuCommandPalette) => "Paleta de comandos",

        (Locale::En, TextKey::MenuQuickOpen) => "Quick Open File",
        (Locale::Es, TextKey::MenuQuickOpen) => "Abrir archivo rápido",

        (Locale::En, TextKey::MenuAppearance) => "Appearance",
        (Locale::Es, TextKey::MenuAppearance) => "Apariencia",

        (Locale::En, TextKey::MenuAppearanceWindow) => "Window",
        (Locale::Es, TextKey::MenuAppearanceWindow) => "Ventana",

        (Locale::En, TextKey::MenuAppearanceEditor) => "Editor",
        (Locale::Es, TextKey::MenuAppearanceEditor) => "Editor",

        (Locale::En, TextKey::MenuAppearanceMarkdown) => "Markdown",
        (Locale::Es, TextKey::MenuAppearanceMarkdown) => "Markdown",

        (Locale::En, TextKey::MenuAppearanceMode) => "Mode",
        (Locale::Es, TextKey::MenuAppearanceMode) => "Modo",

        (Locale::En, TextKey::MenuAppearanceTheme) => "Theme",
        (Locale::Es, TextKey::MenuAppearanceTheme) => "Tema",

        (Locale::En, TextKey::MenuThemeClassic) => "Classic",
        (Locale::Es, TextKey::MenuThemeClassic) => "Clásico",

        (Locale::En, TextKey::MenuThemeDracula) => "Dracula",
        (Locale::Es, TextKey::MenuThemeDracula) => "Dracula",

        (Locale::En, TextKey::MenuAppearanceSystem) => "System",
        (Locale::Es, TextKey::MenuAppearanceSystem) => "Sistema",

        (Locale::En, TextKey::MenuAppearanceLight) => "Light",
        (Locale::Es, TextKey::MenuAppearanceLight) => "Claro",

        (Locale::En, TextKey::MenuAppearanceDark) => "Dark",
        (Locale::Es, TextKey::MenuAppearanceDark) => "Oscuro",

        (Locale::En, TextKey::MenuTools) => "Tools",
        (Locale::Es, TextKey::MenuTools) => "Tools",

        (Locale::En, TextKey::MenuOpenActiveTab) => "Open in Active Tab",
        (Locale::Es, TextKey::MenuOpenActiveTab) => "Abrir en pestaña activa",

        (Locale::En, TextKey::MenuColumnLeft) => "Column on Left",
        (Locale::Es, TextKey::MenuColumnLeft) => "Columna a la izquierda",

        (Locale::En, TextKey::MenuRowBelow) => "Row Below",
        (Locale::Es, TextKey::MenuRowBelow) => "Fila abajo",

        (Locale::En, TextKey::MenuColumnRight) => "Column on Right",
        (Locale::Es, TextKey::MenuColumnRight) => "Columna a la derecha",

        (Locale::En, TextKey::MenuResetLayout) => "Reset Layout",
        (Locale::Es, TextKey::MenuResetLayout) => "Reset Layout",

        (Locale::En, TextKey::WindowDetachedTitle) => "Forja ADE · Window",
        (Locale::Es, TextKey::WindowDetachedTitle) => "Forja ADE · Ventana",

        (Locale::En, TextKey::ToolChat) => "Agentic Chat",
        (Locale::Es, TextKey::ToolChat) => "Chat Agéntico",

        (Locale::En, TextKey::ToolFiles) => "File Explorer",
        (Locale::Es, TextKey::ToolFiles) => "Explorador de Archivos",

        (Locale::En, TextKey::ToolTerminal) => "Terminal Emulator",
        (Locale::Es, TextKey::ToolTerminal) => "Emulador de Terminal",

        (Locale::En, TextKey::ToolProcesses) => "Process Orchestrator",
        (Locale::Es, TextKey::ToolProcesses) => "Orquestador de Procesos",

        (Locale::En, TextKey::ToolCodeEditor) => "Code Editor",
        (Locale::Es, TextKey::ToolCodeEditor) => "Editor de Código",

        (Locale::En, TextKey::ToolMarkdown) => "Markdown Editor",
        (Locale::Es, TextKey::ToolMarkdown) => "Editor Markdown",

        (Locale::En, TextKey::ToolGitVisual) => "Git Client",
        (Locale::Es, TextKey::ToolGitVisual) => "Cliente Git",

        (Locale::En, TextKey::ToolBrowserCdp) => "CDP Browser",
        (Locale::Es, TextKey::ToolBrowserCdp) => "Navegador CDP",

        (Locale::En, TextKey::ToolRestClient) => "REST Client",
        (Locale::Es, TextKey::ToolRestClient) => "Cliente REST",

        (Locale::En, TextKey::ToolDatabase) => "Databases",
        (Locale::Es, TextKey::ToolDatabase) => "Bases de datos",

        (Locale::En, TextKey::ToolDocker) => "Docker Manager",
        (Locale::Es, TextKey::ToolDocker) => "Gestor Docker",

        (Locale::En, TextKey::ToolMobile) => "Mobile Emulator",
        (Locale::Es, TextKey::ToolMobile) => "Emulador Móvil",

        (Locale::En, TextKey::ToolMediaPdf) => "Media / PDF Viewer",
        (Locale::Es, TextKey::ToolMediaPdf) => "Visor Media / PDF",

        (Locale::En, TextKey::ToolTodo) => "TODO",
        (Locale::Es, TextKey::ToolTodo) => "TODO",

        (Locale::En, TextKey::TodoTopics) => "Notes",
        (Locale::Es, TextKey::TodoTopics) => "Notas",

        (Locale::En, TextKey::TodoNewTopicPlaceholder) => "New note...",
        (Locale::Es, TextKey::TodoNewTopicPlaceholder) => "Nueva nota...",

        (Locale::En, TextKey::TodoNewTaskPlaceholder) => "Add a task...",
        (Locale::Es, TextKey::TodoNewTaskPlaceholder) => "Agregar una tarea...",

        (Locale::En, TextKey::TodoNewSubtaskPlaceholder) => "Add a subtask...",
        (Locale::Es, TextKey::TodoNewSubtaskPlaceholder) => "Agregar una subtarea...",

        (Locale::En, TextKey::TodoEmptyTopics) => "No notes yet. Create one to get started.",
        (Locale::Es, TextKey::TodoEmptyTopics) => "Aún no hay notas. Crea una para comenzar.",

        (Locale::En, TextKey::TodoSelectTopic) => "Select or create a note on the left",
        (Locale::Es, TextKey::TodoSelectTopic) => "Selecciona o crea una nota a la izquierda",

        (Locale::En, TextKey::TodoEmptyTasks) => "No tasks in this note yet.",
        (Locale::Es, TextKey::TodoEmptyTasks) => "Aún no hay tareas en esta nota.",

        (Locale::En, TextKey::TodoTasksLabel) => "tasks",
        (Locale::Es, TextKey::TodoTasksLabel) => "tareas",

        (Locale::En, TextKey::StatusLayoutLoaded) => "Layout loaded from SQLite",
        (Locale::Es, TextKey::StatusLayoutLoaded) => "Layout cargado desde SQLite",

        (Locale::En, TextKey::StatusDetachedWindow) => "Detached window",
        (Locale::Es, TextKey::StatusDetachedWindow) => "Ventana desacoplada",

        (Locale::En, TextKey::StatusLayoutReset) => "Layout reset",
        (Locale::Es, TextKey::StatusLayoutReset) => "Layout restaurado",

        (Locale::En, TextKey::StatusTabSelected) => "Tab selected",
        (Locale::Es, TextKey::StatusTabSelected) => "Pestaña seleccionada",

        (Locale::En, TextKey::StatusTabClosed) => "Tab closed",
        (Locale::Es, TextKey::StatusTabClosed) => "Pestaña cerrada",

        (Locale::En, TextKey::StatusTabClosedShortcut) => "Tab closed (⌘W)",
        (Locale::Es, TextKey::StatusTabClosedShortcut) => "Pestaña cerrada (⌘W)",

        (Locale::En, TextKey::StatusTabAdded) => "Tab added",
        (Locale::Es, TextKey::StatusTabAdded) => "Pestaña añadida",

        (Locale::En, TextKey::StatusColumnSplit) => "Column split",
        (Locale::Es, TextKey::StatusColumnSplit) => "Columna dividida",

        (Locale::En, TextKey::StatusCellSplit) => "Cell split",
        (Locale::Es, TextKey::StatusCellSplit) => "Celda dividida",

        (Locale::En, TextKey::StatusPanelDetached) => "Panel detached",
        (Locale::Es, TextKey::StatusPanelDetached) => "Panel desacoplado",

        (Locale::En, TextKey::StatusWindowReattached) => "Window reattached",
        (Locale::Es, TextKey::StatusWindowReattached) => "Ventana reacoplada",

        (Locale::En, TextKey::StatusWindowClosed) => "Detached window closed",
        (Locale::Es, TextKey::StatusWindowClosed) => "Ventana desacoplada cerrada",

        (Locale::En, TextKey::StatusGridResized) => "Grid resized",
        (Locale::Es, TextKey::StatusGridResized) => "Grid redimensionado",

        (Locale::En, TextKey::BtnAddTab) => "+ Tab",
        (Locale::Es, TextKey::BtnAddTab) => "+ Tab",

        (Locale::En, TextKey::BtnOpen) => "Open",
        (Locale::Es, TextKey::BtnOpen) => "Abrir",

        (Locale::En, TextKey::BtnRoot) => "↑ Root",
        (Locale::Es, TextKey::BtnRoot) => "↑ Raíz",

        (Locale::En, TextKey::BtnSave) => "Save (⌘S)",
        (Locale::Es, TextKey::BtnSave) => "Guardar (⌘S)",

        (Locale::En, TextKey::BtnGoToLine) => "Go to Line",
        (Locale::Es, TextKey::BtnGoToLine) => "Ir a línea",

        (Locale::En, TextKey::BtnFindReplace) => "Find/Replace",
        (Locale::Es, TextKey::BtnFindReplace) => "Buscar/Reemplazar",

        (Locale::En, TextKey::BtnReload) => "Reload",
        (Locale::Es, TextKey::BtnReload) => "Recargar",

        (Locale::En, TextKey::BtnGo) => "Go",
        (Locale::Es, TextKey::BtnGo) => "Ir",

        (Locale::En, TextKey::BtnReplaceAll) => "Replace All",
        (Locale::Es, TextKey::BtnReplaceAll) => "Reemplazar todo",

        (Locale::En, TextKey::BtnSend) => "Send",
        (Locale::Es, TextKey::BtnSend) => "Enviar",

        (Locale::En, TextKey::BtnBranch) => "⑂ Branch",
        (Locale::Es, TextKey::BtnBranch) => "⑂ Ramificar",

        (Locale::En, TextKey::BtnApprove) => "Approve",
        (Locale::Es, TextKey::BtnApprove) => "Aprobar",

        (Locale::En, TextKey::BtnReject) => "Reject",
        (Locale::Es, TextKey::BtnReject) => "Rechazar",

        (Locale::En, TextKey::BtnStart) => "Start",
        (Locale::Es, TextKey::BtnStart) => "Start",

        (Locale::En, TextKey::BtnStop) => "Stop",
        (Locale::Es, TextKey::BtnStop) => "Stop",

        (Locale::En, TextKey::BtnClear) => "Clear",
        (Locale::Es, TextKey::BtnClear) => "Clear",

        (Locale::En, TextKey::BtnRestart) => "Restart",
        (Locale::Es, TextKey::BtnRestart) => "Restart",

        (Locale::En, TextKey::BtnDropHere) => "Drop Here",
        (Locale::Es, TextKey::BtnDropHere) => "Soltar aquí",

        (Locale::En, TextKey::BtnCancel) => "Cancel",
        (Locale::Es, TextKey::BtnCancel) => "Cancelar",

        (Locale::En, TextKey::PlaceholderChat) => "Write an instruction or question for the agent...",
        (Locale::Es, TextKey::PlaceholderChat) => "Escribe una instrucción o pregunta para el agente...",

        (Locale::En, TextKey::PlaceholderGoToLine) => "Line (e.g. 42)",
        (Locale::Es, TextKey::PlaceholderGoToLine) => "Línea (ej. 42)",

        (Locale::En, TextKey::PlaceholderFind) => "Find...",
        (Locale::Es, TextKey::PlaceholderFind) => "Buscar...",

        (Locale::En, TextKey::PlaceholderReplace) => "Replace with...",
        (Locale::Es, TextKey::PlaceholderReplace) => "Reemplazar con...",

        (Locale::En, TextKey::PlaceholderCommandPalette) => "Type a command or tool...",
        (Locale::Es, TextKey::PlaceholderCommandPalette) => "Escribe un comando o herramienta...",

        (Locale::En, TextKey::PlaceholderQuickOpen) => "Search workspace files...",
        (Locale::Es, TextKey::PlaceholderQuickOpen) => "Buscar archivos del workspace...",

        (Locale::En, TextKey::ChatEmptyHint) => {
            "Start a conversation with the agent. Try typing a plan or `git push` to test permission approval."
        }
        (Locale::Es, TextKey::ChatEmptyHint) => {
            "Inicia una conversación con el agente. Prueba escribir un plan o incluir `git push` para validar la tarjeta de permisos."
        }

        (Locale::En, TextKey::ChatYou) => "You",
        (Locale::Es, TextKey::ChatYou) => "Tú",

        (Locale::En, TextKey::ChatThinking) => "Thinking:",
        (Locale::Es, TextKey::ChatThinking) => "Razonamiento:",

        (Locale::En, TextKey::ChatPermissionRequired) => "Permission required:",
        (Locale::Es, TextKey::ChatPermissionRequired) => "Permiso requerido:",

        (Locale::En, TextKey::ProcessEmptyHint) => "(no logs yet — press Start to run)",
        (Locale::Es, TextKey::ProcessEmptyHint) => "(sin logs todavía — pulsa Start para ejecutar)",

        (Locale::En, TextKey::ProcessNoneConfigured) => "No processes configured",
        (Locale::Es, TextKey::ProcessNoneConfigured) => "No hay procesos configurados",

        (Locale::En, TextKey::MinimapTitle) => "Minimap",
        (Locale::Es, TextKey::MinimapTitle) => "Minimapa",

        (Locale::En, TextKey::EmptyCell) => "Empty cell",
        (Locale::Es, TextKey::EmptyCell) => "Celda vacía",

        (Locale::En, TextKey::CodeEditorEmptyHint) => {
            "No files open. Open a file from Files or Quick Open."
        }
        (Locale::Es, TextKey::CodeEditorEmptyHint) => {
            "No hay archivos abiertos. Abre un archivo desde Archivos o Apertura Rápida."
        }

        (Locale::En, TextKey::MarkdownEditorEmptyHint) => {
            "No open Markdown files. Open a .md file from Files or use the menu."
        }
        (Locale::Es, TextKey::MarkdownEditorEmptyHint) => {
            "Sin archivos Markdown abiertos. Abre un archivo .md desde Archivos o usa el menú."
        }

        (Locale::En, TextKey::DiffOff) => "Diff: Off",
        (Locale::Es, TextKey::DiffOff) => "Diff: Off",

        (Locale::En, TextKey::DiffInline) => "Diff: Inline",
        (Locale::Es, TextKey::DiffInline) => "Diff: Inline",

        (Locale::En, TextKey::DiffSplit) => "Diff: Split",
        (Locale::Es, TextKey::DiffSplit) => "Diff: Split",

        (Locale::En, TextKey::LinesLabel) => "lines",
        (Locale::Es, TextKey::LinesLabel) => "líneas",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_tags_defaulting_to_english() {
        assert_eq!(Locale::from_tag("es"), Locale::Es);
        assert_eq!(Locale::from_tag("es-MX"), Locale::Es);
        assert_eq!(Locale::from_tag("ES_ES.UTF-8"), Locale::Es);
        assert_eq!(Locale::from_tag("en-US"), Locale::En);
        assert_eq!(Locale::from_tag("fr-FR"), Locale::En);
        assert_eq!(Locale::from_tag(""), Locale::En);
    }

    #[test]
    fn translations_are_non_empty_for_all_locales() {
        for loc in [Locale::En, Locale::Es] {
            assert!(!t(loc, TextKey::MenuQuit).is_empty());
            assert!(!t(loc, TextKey::PlaceholderChat).is_empty());
            assert!(!t(loc, TextKey::BtnSave).is_empty());
        }
    }
}
