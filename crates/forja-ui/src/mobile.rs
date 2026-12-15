use forja_tools::{MobilePlatform, MobileSnapshot, capture_device_logs, inspect_mobile_devices};
use std::path::PathBuf;

/// Estado local del panel de simuladores/emuladores móviles (iOS y Android).
pub struct MobilePanelState {
    pub snapshot: MobileSnapshot,
    pub selected_device: Option<(MobilePlatform, String)>,
    pub logs: String,
    pub last_screenshot_path: Option<PathBuf>,
    pub last_error: Option<String>,
}

impl MobilePanelState {
    pub fn new() -> Self {
        let snapshot = inspect_mobile_devices();
        let selected_device = snapshot
            .devices
            .first()
            .map(|d| (d.platform, d.id.clone()));
        Self {
            snapshot,
            selected_device,
            logs: String::new(),
            last_screenshot_path: None,
            last_error: None,
        }
    }

    pub fn refresh(&mut self) {
        self.snapshot = inspect_mobile_devices();
        if self.selected_device.as_ref().is_none_or(|(plat, id)| {
            !self
                .snapshot
                .devices
                .iter()
                .any(|d| d.platform == *plat && &d.id == id)
        }) {
            self.selected_device = self
                .snapshot
                .devices
                .first()
                .map(|d| (d.platform, d.id.clone()));
        }
        if let Some((platform, id)) = self.selected_device.clone() {
            match capture_device_logs(platform, &id, 80) {
                Ok(logs) => {
                    self.logs = logs;
                    self.last_error = None;
                }
                Err(err) => {
                    self.logs.clear();
                    self.last_error = Some(err.to_string());
                }
            }
        } else {
            self.logs.clear();
        }
    }
}
