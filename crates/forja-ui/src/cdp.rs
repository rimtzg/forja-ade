use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext, Entity, Window};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CdpPanelTab {
    Control,
    Network,
    Console,
}

/// Estado local de la pestaña de control/red/consola Chromium CDP en una celda del grid.
pub struct CdpPanelState {
    pub active_tab: CdpPanelTab,
    pub url_input: Entity<InputState>,
    pub eval_input: Entity<InputState>,
}

impl CdpPanelState {
    pub fn new(initial_url: &str, window: &mut Window, cx: &mut App) -> Self {
        let initial_url_str = initial_url.to_string();
        let url_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("http://localhost:3000");
            st.set_value(initial_url_str, window, cx);
            st
        });
        let eval_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("document.title");
            st.set_value("document.title", window, cx);
            st
        });
        Self {
            active_tab: CdpPanelTab::Control,
            url_input,
            eval_input,
        }
    }
}
