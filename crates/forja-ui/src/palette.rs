use crate::grid::{AppearancePreference, ToolKind};
use forja_core::{Locale, TextKey, t};
use forja_tools::{collect_workspace_files, filter_ranked_matches};
use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext, Entity, Window};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Commands,
    QuickOpen,
}

#[derive(Clone)]
pub enum PaletteCommandAction {
    OpenTool(ToolKind),
    SetAppearance(AppearancePreference),
    ResetLayout,
    CloseTab,
    OpenFile(String),
}

#[derive(Clone)]
pub struct PaletteEntry {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub action: PaletteCommandAction,
}

/// Estado de la Paleta de Comandos (`Cmd/Ctrl+K`) y Quick Open (`Cmd/Ctrl+P`).
pub struct PaletteOverlayState {
    pub mode: PaletteMode,
    pub query_input: Entity<InputState>,
    pub workspace_files: Vec<String>,
}

impl PaletteOverlayState {
    pub fn new(
        mode: PaletteMode,
        workspace_root: &Path,
        locale: Locale,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let placeholder = match mode {
            PaletteMode::Commands => t(locale, TextKey::PlaceholderCommandPalette),
            PaletteMode::QuickOpen => t(locale, TextKey::PlaceholderQuickOpen),
        };
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let workspace_files = collect_workspace_files(workspace_root, 1500);
        Self {
            mode,
            query_input,
            workspace_files,
        }
    }

    pub fn filtered_entries(&self, locale: Locale, cx: &App) -> Vec<PaletteEntry> {
        let query = self.query_input.read(cx).value().to_string();
        match self.mode {
            PaletteMode::QuickOpen => filter_ranked_matches(&self.workspace_files, &query, 18)
                .into_iter()
                .map(|rel| {
                    let name = rel.rsplit('/').next().unwrap_or(rel).to_string();
                    PaletteEntry {
                        title: name,
                        subtitle: rel.to_string(),
                        badge: "FILE".into(),
                        action: PaletteCommandAction::OpenFile(rel.to_string()),
                    }
                })
                .collect(),
            PaletteMode::Commands => {
                let mut all_entries: Vec<PaletteEntry> = ToolKind::ALL
                    .iter()
                    .map(|&tool| PaletteEntry {
                        title: tool.menu_label(locale).to_string(),
                        subtitle: "Open tool in active grid".into(),
                        badge: "TOOL".into(),
                        action: PaletteCommandAction::OpenTool(tool),
                    })
                    .collect();

                all_entries.push(PaletteEntry {
                    title: t(locale, TextKey::MenuResetLayout).to_string(),
                    subtitle: "Restore default tiling grid layout".into(),
                    badge: "LAYOUT".into(),
                    action: PaletteCommandAction::ResetLayout,
                });
                all_entries.push(PaletteEntry {
                    title: t(locale, TextKey::MenuCloseTab).to_string(),
                    subtitle: "Cmd/Ctrl+W".into(),
                    badge: "TAB".into(),
                    action: PaletteCommandAction::CloseTab,
                });
                for (pref, key) in [
                    (AppearancePreference::System, TextKey::MenuAppearanceSystem),
                    (AppearancePreference::Light, TextKey::MenuAppearanceLight),
                    (AppearancePreference::Dark, TextKey::MenuAppearanceDark),
                ] {
                    all_entries.push(PaletteEntry {
                        title: format!(
                            "{}: {}",
                            t(locale, TextKey::MenuAppearance),
                            t(locale, key)
                        ),
                        subtitle: "Theme".into(),
                        badge: "THEME".into(),
                        action: PaletteCommandAction::SetAppearance(pref),
                    });
                }

                let keys: Vec<String> = all_entries
                    .iter()
                    .map(|e| format!("{} {}", e.title, e.badge))
                    .collect();
                let matched = filter_ranked_matches(&keys, &query, 18);
                matched
                    .into_iter()
                    .filter_map(|m| keys.iter().position(|k| k == m))
                    .map(|idx| all_entries[idx].clone())
                    .collect()
            }
        }
    }
}
