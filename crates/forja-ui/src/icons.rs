use gpui_kit::{AssetSource, Hsla, Result, SharedString, rgb};
use std::borrow::Cow;

pub const ICON_CHEVRON_RIGHT: &str = "icons/mdi/chevron-right.svg";
pub const ICON_CHEVRON_LEFT: &str = "icons/mdi/chevron-left.svg";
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
pub const ICON_UNDO: &str = "icons/mdi/undo.svg";
pub const ICON_REDO: &str = "icons/mdi/redo.svg";
pub const ICON_FORMAT_BOLD: &str = "icons/mdi/format-bold.svg";
pub const ICON_FORMAT_ITALIC: &str = "icons/mdi/format-italic.svg";
pub const ICON_FORMAT_SIZE: &str = "icons/mdi/format-size.svg";
pub const ICON_FORMAT_STRIKETHROUGH: &str = "icons/mdi/format-strikethrough-variant.svg";
pub const ICON_FORMAT_LIST_BULLETED: &str = "icons/mdi/format-list-bulleted.svg";
pub const ICON_FORMAT_LIST_NUMBERED: &str = "icons/mdi/format-list-numbered.svg";
pub const ICON_FORMAT_LIST_CHECKS: &str = "icons/mdi/format-list-checks.svg";
pub const ICON_FORMAT_QUOTE_CLOSE: &str = "icons/mdi/format-quote-close.svg";
pub const ICON_CODE_TAGS: &str = "icons/mdi/code-tags.svg";
pub const ICON_TABLE: &str = "icons/mdi/table.svg";
pub const ICON_LINK_VARIANT: &str = "icons/mdi/link-variant.svg";
pub const ICON_FILE_IMAGE: &str = "icons/mdi/file-image.svg";
pub const ICON_VIEW_SPLIT_VERTICAL: &str = "icons/mdi/view-split-vertical.svg";
pub const ICON_EYE_OUTLINE: &str = "icons/mdi/eye-outline.svg";
pub const ICON_FILE_DOCUMENT_OUTLINE: &str = "icons/mdi/file-document-outline.svg";
pub const ICON_TRASH_CAN_OUTLINE: &str = "icons/mdi/trash-can-outline.svg";
pub const ICON_TAG_EDIT_OUTLINE: &str = "icons/mdi/tag-edit-outline.svg";
pub const ICON_IMPORT: &str = "icons/mdi/import.svg";
pub const ICON_EXPAND_ALL_OUTLINE: &str = "icons/mdi/expand-all-outline.svg";
pub const ICON_COLLAPSE_ALL_OUTLINE: &str = "icons/mdi/collapse-all-outline.svg";
pub const ICON_CONNECTION: &str = "icons/mdi/connection.svg";
pub const ICON_PLUS: &str = "icons/mdi/plus.svg";
pub const ICON_CHEVRON_DOWN: &str = "icons/mdi/chevron-down.svg";
pub const ICON_CHEVRON_UP: &str = "icons/mdi/chevron-up.svg";
pub const ICON_UNFOLD_MORE_HORIZONTAL: &str = "icons/mdi/unfold-more-horizontal.svg";
pub const ICON_FILTER_OUTLINE: &str = "icons/mdi/filter-outline.svg";
pub const ICON_MINUS: &str = "icons/mdi/minus.svg";
pub const ICON_CALENDAR_OUTLINE: &str = "icons/mdi/calendar-outline.svg";
pub const ICON_CLOCK_OUTLINE: &str = "icons/mdi/clock-outline.svg";
pub const ICON_DATABASE: &str = "icons/mdi/database.svg";
pub const ICON_SERVER: &str = "icons/mdi/server.svg";
pub const ICON_POWER_PLUG_OFF: &str = "icons/mdi/power-plug-off.svg";
pub const ICON_PENCIL_OUTLINE: &str = "icons/mdi/pencil-outline.svg";
pub const ICON_CONTENT_COPY: &str = "icons/mdi/content-copy.svg";
pub const ICON_CONTENT_DUPLICATE: &str = "icons/mdi/content-duplicate.svg";
pub const ICON_SORT: &str = "icons/mdi/sort.svg";
pub const ICON_EYE_OFF_OUTLINE: &str = "icons/mdi/eye-off-outline.svg";
pub const ICON_LEAF: &str = "icons/mdi/leaf.svg";
pub const ICON_CHECK: &str = "icons/mdi/check.svg";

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
        ICON_CHEVRON_LEFT,
        include_bytes!("../assets/icons/mdi/chevron-left.svg"),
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
    (
        ICON_UNDO,
        include_bytes!("../assets/icons/mdi/undo.svg"),
    ),
    (
        ICON_REDO,
        include_bytes!("../assets/icons/mdi/redo.svg"),
    ),
    (
        ICON_FORMAT_BOLD,
        include_bytes!("../assets/icons/mdi/format-bold.svg"),
    ),
    (
        ICON_FORMAT_ITALIC,
        include_bytes!("../assets/icons/mdi/format-italic.svg"),
    ),
    (
        ICON_FORMAT_SIZE,
        include_bytes!("../assets/icons/mdi/format-size.svg"),
    ),
    (
        ICON_FORMAT_STRIKETHROUGH,
        include_bytes!("../assets/icons/mdi/format-strikethrough-variant.svg"),
    ),
    (
        ICON_FORMAT_LIST_BULLETED,
        include_bytes!("../assets/icons/mdi/format-list-bulleted.svg"),
    ),
    (
        ICON_FORMAT_LIST_NUMBERED,
        include_bytes!("../assets/icons/mdi/format-list-numbered.svg"),
    ),
    (
        ICON_FORMAT_LIST_CHECKS,
        include_bytes!("../assets/icons/mdi/format-list-checks.svg"),
    ),
    (
        ICON_FORMAT_QUOTE_CLOSE,
        include_bytes!("../assets/icons/mdi/format-quote-close.svg"),
    ),
    (
        ICON_CODE_TAGS,
        include_bytes!("../assets/icons/mdi/code-tags.svg"),
    ),
    (
        ICON_TABLE,
        include_bytes!("../assets/icons/mdi/table.svg"),
    ),
    (
        ICON_LINK_VARIANT,
        include_bytes!("../assets/icons/mdi/link-variant.svg"),
    ),
    (
        ICON_FILE_IMAGE,
        include_bytes!("../assets/icons/mdi/file-image.svg"),
    ),
    (
        ICON_VIEW_SPLIT_VERTICAL,
        include_bytes!("../assets/icons/mdi/view-split-vertical.svg"),
    ),
    (
        ICON_EYE_OUTLINE,
        include_bytes!("../assets/icons/mdi/eye-outline.svg"),
    ),
    (
        ICON_FILE_DOCUMENT_OUTLINE,
        include_bytes!("../assets/icons/mdi/file-document-outline.svg"),
    ),
    (
        ICON_TRASH_CAN_OUTLINE,
        include_bytes!("../assets/icons/mdi/trash-can-outline.svg"),
    ),
    (
        ICON_TAG_EDIT_OUTLINE,
        include_bytes!("../assets/icons/mdi/tag-edit-outline.svg"),
    ),
    (
        ICON_IMPORT,
        include_bytes!("../assets/icons/mdi/import.svg"),
    ),
    (
        ICON_EXPAND_ALL_OUTLINE,
        include_bytes!("../assets/icons/mdi/expand-all-outline.svg"),
    ),
    (
        ICON_COLLAPSE_ALL_OUTLINE,
        include_bytes!("../assets/icons/mdi/collapse-all-outline.svg"),
    ),
    (
        ICON_CONNECTION,
        include_bytes!("../assets/icons/mdi/connection.svg"),
    ),
    (
        ICON_PLUS,
        include_bytes!("../assets/icons/mdi/plus.svg"),
    ),
    (
        ICON_CHEVRON_DOWN,
        include_bytes!("../assets/icons/mdi/chevron-down.svg"),
    ),
    (
        ICON_CHEVRON_UP,
        include_bytes!("../assets/icons/mdi/chevron-up.svg"),
    ),
    (
        ICON_UNFOLD_MORE_HORIZONTAL,
        include_bytes!("../assets/icons/mdi/unfold-more-horizontal.svg"),
    ),
    (
        ICON_FILTER_OUTLINE,
        include_bytes!("../assets/icons/mdi/filter-outline.svg"),
    ),
    (
        ICON_MINUS,
        include_bytes!("../assets/icons/mdi/minus.svg"),
    ),
    (
        ICON_CALENDAR_OUTLINE,
        include_bytes!("../assets/icons/mdi/calendar-outline.svg"),
    ),
    (
        ICON_CLOCK_OUTLINE,
        include_bytes!("../assets/icons/mdi/clock-outline.svg"),
    ),
    (
        ICON_DATABASE,
        include_bytes!("../assets/icons/mdi/database.svg"),
    ),
    (
        ICON_SERVER,
        include_bytes!("../assets/icons/mdi/server.svg"),
    ),
    (
        ICON_POWER_PLUG_OFF,
        include_bytes!("../assets/icons/mdi/power-plug-off.svg"),
    ),
    (
        ICON_PENCIL_OUTLINE,
        include_bytes!("../assets/icons/mdi/pencil-outline.svg"),
    ),
    (
        ICON_CONTENT_COPY,
        include_bytes!("../assets/icons/mdi/content-copy.svg"),
    ),
    (
        ICON_CONTENT_DUPLICATE,
        include_bytes!("../assets/icons/mdi/content-duplicate.svg"),
    ),
    (
        ICON_SORT,
        include_bytes!("../assets/icons/mdi/sort.svg"),
    ),
    (
        ICON_EYE_OFF_OUTLINE,
        include_bytes!("../assets/icons/mdi/eye-off-outline.svg"),
    ),
    (
        ICON_LEAF,
        include_bytes!("../assets/icons/mdi/leaf.svg"),
    ),
    (
        ICON_CHECK,
        include_bytes!("../assets/icons/mdi/check.svg"),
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
            ICON_CHEVRON_LEFT,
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
            ICON_UNDO,
            ICON_REDO,
            ICON_FORMAT_BOLD,
            ICON_FORMAT_ITALIC,
            ICON_FORMAT_SIZE,
            ICON_FORMAT_STRIKETHROUGH,
            ICON_FORMAT_LIST_BULLETED,
            ICON_FORMAT_LIST_NUMBERED,
            ICON_FORMAT_LIST_CHECKS,
            ICON_FORMAT_QUOTE_CLOSE,
            ICON_CODE_TAGS,
            ICON_TABLE,
            ICON_LINK_VARIANT,
            ICON_FILE_IMAGE,
            ICON_VIEW_SPLIT_VERTICAL,
            ICON_EYE_OUTLINE,
            ICON_FILE_DOCUMENT_OUTLINE,
            ICON_CONNECTION,
            ICON_PLUS,
            ICON_CHEVRON_DOWN,
            ICON_CHEVRON_UP,
            ICON_UNFOLD_MORE_HORIZONTAL,
            ICON_FILTER_OUTLINE,
            ICON_MINUS,
            ICON_CALENDAR_OUTLINE,
            ICON_CLOCK_OUTLINE,
            ICON_DATABASE,
            ICON_SERVER,
            ICON_POWER_PLUG_OFF,
            ICON_PENCIL_OUTLINE,
            ICON_CONTENT_COPY,
            ICON_CONTENT_DUPLICATE,
            ICON_SORT,
            ICON_EYE_OFF_OUTLINE,
            ICON_LEAF,
            ICON_CHECK,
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
