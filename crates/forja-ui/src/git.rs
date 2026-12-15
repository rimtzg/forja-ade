use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext, Entity, Window};

/// Estado interactivo del cliente Git visual de 3 paneles dentro de una celda del grid.
pub struct GitPanelState {
    pub selected_file: Option<(String, bool)>,
    pub selected_squash_branch: Option<String>,
    pub commit_input: Entity<InputState>,
    pub last_error: Option<String>,
}

impl GitPanelState {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let commit_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Mensaje de commit..."));
        Self {
            selected_file: None,
            selected_squash_branch: None,
            commit_input,
            last_error: None,
        }
    }
}
