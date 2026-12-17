use gpui_kit::{AssetSource, Hsla, Result, SharedString, rgb};
use std::borrow::Cow;

pub const ICON_CHEVRON_RIGHT: &str = "icons/mdi/chevron-right.svg";
pub const ICON_FOLDER_OUTLINE: &str = "icons/mdi/folder-outline.svg";
pub const ICON_SOURCE_MERGE: &str = "icons/mdi/source-merge.svg";
pub const ICON_SOURCE_BRANCH_PLUS: &str = "icons/mdi/source-branch-plus.svg";
pub const ICON_TRAY_ARROW_DOWN: &str = "icons/mdi/tray-arrow-down.svg";
pub const ICON_TRAY_ARROW_UP: &str = "icons/mdi/tray-arrow-up.svg";
pub const ICON_FILE_CODE_OUTLINE: &str = "icons/mdi/file-code-outline.svg";
pub const ICON_FOLDER_HOME_OUTLINE: &str = "icons/mdi/folder-home-outline.svg";
pub const ICON_DOTS_VERTICAL: &str = "icons/mdi/dots-vertical.svg";
pub const ICON_FOLDER_PLUS_OUTLINE: &str = "icons/mdi/folder-plus-outline.svg";
pub const ICON_FILE_PLUS_OUTLINE: &str = "icons/mdi/file-plus-outline.svg";
pub const ICON_FILE_MINUS: &str = "icons/mdi/file-minus.svg";
pub const ICON_VIEW_COLUMN_OUTLINE: &str = "icons/mdi/view-column-outline.svg";
pub const ICON_FILE_TREE: &str = "icons/mdi/file-tree.svg";
pub const ICON_APPLE: &str = "icons/mdi/apple.svg";
pub const ICON_WINDOWS: &str = "icons/mdi/microsoft-windows.svg";
pub const ICON_LINUX: &str = "icons/mdi/linux.svg";
pub const ICON_SOURCE_BRANCH: &str = "icons/mdi/source-branch.svg";
pub const ICON_POWERLINE_ARROW: &str = "icons/mdi/powerline-arrow.svg";
pub const ICON_CONSOLE: &str = "icons/mdi/console.svg";
pub const ICON_PLAY: &str = "icons/mdi/play.svg";
pub const ICON_STOP: &str = "icons/mdi/stop.svg";
pub const ICON_RESTART: &str = "icons/mdi/restart.svg";

const MDI_ICONS: &[(&str, &[u8])] = &[
    (
        "icons/mdi/file-plus.svg",
        include_bytes!("../assets/icons/mdi/file-plus.svg"),
    ),
    (
        "icons/mdi/file-edit.svg",
        include_bytes!("../assets/icons/mdi/file-edit.svg"),
    ),
    (
        ICON_FILE_MINUS,
        include_bytes!("../assets/icons/mdi/file-minus.svg"),
    ),
    (
        "icons/mdi/file-arrow-left-right.svg",
        include_bytes!("../assets/icons/mdi/file-arrow-left-right.svg"),
    ),
    (
        "icons/mdi/file-question.svg",
        include_bytes!("../assets/icons/mdi/file-question.svg"),
    ),
    (
        ICON_CHEVRON_RIGHT,
        include_bytes!("../assets/icons/mdi/chevron-right.svg"),
    ),
    (
        ICON_FOLDER_OUTLINE,
        include_bytes!("../assets/icons/mdi/folder-outline.svg"),
    ),
    (
        ICON_SOURCE_MERGE,
        include_bytes!("../assets/icons/mdi/source-merge.svg"),
    ),
    (
        ICON_SOURCE_BRANCH_PLUS,
        include_bytes!("../assets/icons/mdi/source-branch-plus.svg"),
    ),
    (
        ICON_TRAY_ARROW_DOWN,
        include_bytes!("../assets/icons/mdi/tray-arrow-down.svg"),
    ),
    (
        ICON_TRAY_ARROW_UP,
        include_bytes!("../assets/icons/mdi/tray-arrow-up.svg"),
    ),
    (
        ICON_FILE_CODE_OUTLINE,
        include_bytes!("../assets/icons/mdi/file-code-outline.svg"),
    ),
    (
        ICON_FOLDER_HOME_OUTLINE,
        include_bytes!("../assets/icons/mdi/folder-home-outline.svg"),
    ),
    (
        ICON_DOTS_VERTICAL,
        include_bytes!("../assets/icons/mdi/dots-vertical.svg"),
    ),
    (
        ICON_FOLDER_PLUS_OUTLINE,
        include_bytes!("../assets/icons/mdi/folder-plus-outline.svg"),
    ),
    (
        ICON_FILE_PLUS_OUTLINE,
        include_bytes!("../assets/icons/mdi/file-plus-outline.svg"),
    ),
    (
        ICON_VIEW_COLUMN_OUTLINE,
        include_bytes!("../assets/icons/mdi/view-column-outline.svg"),
    ),
    (
        ICON_FILE_TREE,
        include_bytes!("../assets/icons/mdi/file-tree.svg"),
    ),
    (
        ICON_APPLE,
        include_bytes!("../assets/icons/mdi/apple.svg"),
    ),
    (
        ICON_WINDOWS,
        include_bytes!("../assets/icons/mdi/microsoft-windows.svg"),
    ),
    (
        ICON_LINUX,
        include_bytes!("../assets/icons/mdi/linux.svg"),
    ),
    (
        ICON_SOURCE_BRANCH,
        include_bytes!("../assets/icons/mdi/source-branch.svg"),
    ),
    (
        ICON_POWERLINE_ARROW,
        include_bytes!("../assets/icons/mdi/powerline-arrow.svg"),
    ),
    (
        ICON_CONSOLE,
        include_bytes!("../assets/icons/mdi/console.svg"),
    ),
    (
        ICON_PLAY,
        include_bytes!("../assets/icons/mdi/play.svg"),
    ),
    (
        ICON_STOP,
        include_bytes!("../assets/icons/mdi/stop.svg"),
    ),
    (
        ICON_RESTART,
        include_bytes!("../assets/icons/mdi/restart.svg"),
    ),
];

/// Fuente de assets de Forja ADE que combina los SVG MDI embebidos con los de `gpui_kit::assets::Assets`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ForjaAssets;

impl AssetSource for ForjaAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = MDI_ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = MDI_ICONS
            .iter()
            .map(|(p, _)| *p)
            .filter(|p| p.starts_with(path))
            .map(Into::into)
            .collect();
        items.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(items)
    }
}

/// Devuelve la ruta del icono SVG MDI correspondiente al código de estado de Git.
pub fn git_status_icon_path(status: &str) -> &'static str {
    match status {
        "A" => "icons/mdi/file-plus.svg",
        "M" => "icons/mdi/file-edit.svg",
        "D" => ICON_FILE_MINUS,
        "R" => "icons/mdi/file-arrow-left-right.svg",
        "?" => "icons/mdi/file-question.svg",
        _ => "icons/mdi/file-edit.svg",
    }
}

/// Devuelve el icono del sistema operativo actual.
pub fn current_os_icon() -> &'static str {
    if cfg!(target_os = "macos") {
        ICON_APPLE
    } else if cfg!(target_os = "windows") {
        ICON_WINDOWS
    } else {
        ICON_LINUX
    }
}

/// Devuelve el color semántico correspondiente al código de estado de Git.
pub fn git_status_color(status: &str) -> Hsla {
    match status {
        "A" => Hsla::from(rgb(0x22c55e)),
        "M" => Hsla::from(rgb(0xf59e0b)),
        "D" => Hsla::from(rgb(0xef4444)),
        "R" => Hsla::from(rgb(0x3b82f6)),
        "?" => Hsla::from(rgb(0x9ca3af)),
        _ => Hsla::from(rgb(0x9ca3af)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_status_icons_map_and_load_valid_svgs() {
        let expected = [
            ("A", "icons/mdi/file-plus.svg"),
            ("M", "icons/mdi/file-edit.svg"),
            ("D", "icons/mdi/file-minus.svg"),
            ("R", "icons/mdi/file-arrow-left-right.svg"),
            ("?", "icons/mdi/file-question.svg"),
        ];

        for (status, path) in expected {
            assert_eq!(git_status_icon_path(status), path);
            let bytes = ForjaAssets
                .load(path)
                .expect("asset load should not error")
                .expect("svg asset should exist");
            let text = std::str::from_utf8(&bytes).expect("svg must be valid utf-8");
            assert!(text.contains("<svg"), "missing <svg tag in {path}");
        }

        for path in [
            ICON_CHEVRON_RIGHT,
            ICON_FOLDER_OUTLINE,
            ICON_SOURCE_MERGE,
            ICON_SOURCE_BRANCH_PLUS,
            ICON_TRAY_ARROW_DOWN,
            ICON_TRAY_ARROW_UP,
            ICON_FILE_CODE_OUTLINE,
            ICON_FOLDER_HOME_OUTLINE,
            ICON_DOTS_VERTICAL,
            ICON_FOLDER_PLUS_OUTLINE,
            ICON_FILE_PLUS_OUTLINE,
            ICON_VIEW_COLUMN_OUTLINE,
            ICON_FILE_TREE,
            ICON_APPLE,
            ICON_WINDOWS,
            ICON_LINUX,
            ICON_SOURCE_BRANCH,
            ICON_POWERLINE_ARROW,
            ICON_CONSOLE,
            ICON_PLAY,
            ICON_STOP,
            ICON_RESTART,
        ] {
            let bytes = ForjaAssets
                .load(path)
                .expect("asset load should not error")
                .expect("svg asset should exist");
            let text = std::str::from_utf8(&bytes).expect("svg must be valid utf-8");
            assert!(text.contains("<svg"), "missing <svg tag in {path}");
        }
    }
}
