use forja_tools::{
    MediaKind, MediaMetadata, inspect_media_file, render_pdf_page_to_png,
};
use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext, Entity, Window};
use std::path::PathBuf;
use uuid::Uuid;

/// Estado local del visor integrado de imágenes y documentos PDF.
pub struct MediaViewerState {
    pub path_input: Entity<InputState>,
    pub active_path: PathBuf,
    pub zoom_percent: u16,
    pub current_page: usize,
    pub metadata: Option<MediaMetadata>,
    pub preview_path: Option<PathBuf>,
    pub last_error: Option<String>,
}

impl MediaViewerState {
    pub fn new(
        initial_path: PathBuf,
        cell_id: Uuid,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let initial_str = initial_path.to_string_lossy().into_owned();
        let path_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("/ruta/a/imagen.png o doc.pdf");
            st.set_value(initial_str, window, cx);
            st
        });
        let mut state = Self {
            path_input,
            active_path: initial_path.clone(),
            zoom_percent: 100,
            current_page: 1,
            metadata: None,
            preview_path: None,
            last_error: None,
        };
        if !initial_path.as_os_str().is_empty() {
            state.load(initial_path, cell_id);
        }
        state
    }

    pub fn load(&mut self, path: PathBuf, cell_id: Uuid) {
        self.active_path = path.clone();
        match inspect_media_file(&path) {
            Ok(meta) => {
                match meta.kind {
                    MediaKind::Image => {
                        self.preview_path = Some(path);
                        self.last_error = None;
                    }
                    MediaKind::Pdf => {
                        let out_dir = std::env::temp_dir().join(format!("forja-pdf-{cell_id}"));
                        match render_pdf_page_to_png(&path, self.current_page, &out_dir) {
                            Ok(png) => {
                                self.preview_path = Some(png);
                                self.last_error = None;
                            }
                            Err(err) => {
                                self.preview_path = None;
                                self.last_error = Some(err.to_string());
                            }
                        }
                    }
                    MediaKind::Unsupported => {
                        self.preview_path = None;
                        self.last_error = Some(format!(
                            "Formato no soportado para vista previa: .{}",
                            meta.extension
                        ));
                    }
                }
                self.metadata = Some(meta);
            }
            Err(err) => {
                self.metadata = None;
                self.preview_path = None;
                self.last_error = Some(err.to_string());
            }
        }
    }
}
