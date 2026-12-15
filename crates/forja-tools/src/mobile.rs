use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Plataforma móvil soportada por el panel de simuladores/emuladores.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MobilePlatform {
    Ios,
    Android,
}

impl MobilePlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ios => "iOS",
            Self::Android => "Android",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "android" => Self::Android,
            _ => Self::Ios,
        }
    }
}

/// Dispositivo, simulador iOS o AVD Android detectado localmente.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MobileDevice {
    pub id: String,
    pub name: String,
    pub platform: MobilePlatform,
    pub state: String,
    pub runtime: String,
}

/// Instantánea de herramientas móviles disponibles y dispositivos detectados.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MobileSnapshot {
    pub ios_available: bool,
    pub android_available: bool,
    pub devices: Vec<MobileDevice>,
    pub note: Option<String>,
}

fn format_ios_runtime(runtime_key: &str) -> String {
    runtime_key
        .rsplit('.')
        .next()
        .unwrap_or(runtime_key)
        .replace('-', " ")
}

/// Parsea la salida JSON de `xcrun simctl list devices --json`.
pub fn parse_ios_simctl_json(stdout: &str) -> Vec<MobileDevice> {
    let Ok(root) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(devices_map) = root.get("devices").and_then(Value::as_object) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (runtime_key, list_val) in devices_map {
        let Some(arr) = list_val.as_array() else {
            continue;
        };
        let runtime = format_ios_runtime(runtime_key);
        for item in arr {
            if item.get("isAvailable").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let Some(udid) = item.get("udid").and_then(Value::as_str) else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("iOS Simulator")
                .to_string();
            let state = item
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("Shutdown")
                .to_string();
            out.push(MobileDevice {
                id: udid.to_string(),
                name,
                platform: MobilePlatform::Ios,
                state,
                runtime: runtime.clone(),
            });
        }
    }
    out.sort_by(|a, b| {
        let a_booted = a.state.eq_ignore_ascii_case("booted");
        let b_booted = b.state.eq_ignore_ascii_case("booted");
        b_booted
            .cmp(&a_booted)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Parsea salidas de `emulator -list-avds` y `adb devices -l`.
pub fn parse_android_avds_and_devices(avds_stdout: &str, adb_stdout: &str) -> Vec<MobileDevice> {
    let mut out = Vec::new();

    for line in adb_stdout.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let state = parts.next().unwrap_or("device").to_string();
        let model = parts
            .find_map(|tok| tok.strip_prefix("model:"))
            .map(|m| m.replace('_', " "))
            .unwrap_or_else(|| serial.to_string());
        out.push(MobileDevice {
            id: serial.to_string(),
            name: model,
            platform: MobilePlatform::Android,
            state,
            runtime: "Android (ADB)".into(),
        });
    }

    for line in avds_stdout.lines() {
        let name = line.trim();
        if name.is_empty() || name.starts_with("INFO") || name.starts_with("WARNING") {
            continue;
        }
        out.push(MobileDevice {
            id: name.to_string(),
            name: name.to_string(),
            platform: MobilePlatform::Android,
            state: "AVD".into(),
            runtime: "Android AVD".into(),
        });
    }

    out
}

/// Inspecciona simuladores iOS (`xcrun simctl`) y dispositivos/AVDs Android (`adb`/`emulator`).
pub fn inspect_mobile_devices() -> MobileSnapshot {
    let mut devices = Vec::new();
    let mut ios_available = false;
    let mut android_available = false;

    if let Ok(out) = Command::new("xcrun")
        .args(["simctl", "list", "devices", "--json"])
        .output()
        && out.status.success()
    {
        ios_available = true;
        devices.extend(parse_ios_simctl_json(&String::from_utf8_lossy(&out.stdout)));
    }

    let adb_out = Command::new("adb").args(["devices", "-l"]).output().ok();
    let emu_out = Command::new("emulator").arg("-list-avds").output().ok();
    let adb_str = adb_out
        .as_ref()
        .filter(|o| o.status.success())
        .map(|o| {
            android_available = true;
            String::from_utf8_lossy(&o.stdout).into_owned()
        })
        .unwrap_or_default();
    let avd_str = emu_out
        .as_ref()
        .filter(|o| o.status.success())
        .map(|o| {
            android_available = true;
            String::from_utf8_lossy(&o.stdout).into_owned()
        })
        .unwrap_or_default();

    if android_available {
        devices.extend(parse_android_avds_and_devices(&avd_str, &adb_str));
    }

    let note = if !ios_available && !android_available {
        Some("No se detectaron herramientas de Xcode (`xcrun`) ni Android SDK (`adb`/`emulator`).".into())
    } else if devices.is_empty() {
        Some("Herramientas detectadas, pero no hay simuladores ni AVDs configurados.".into())
    } else {
        None
    };

    MobileSnapshot {
        ios_available,
        android_available,
        devices,
        note,
    }
}

/// Arranca un simulador iOS (`xcrun simctl boot`) o un AVD Android (`emulator -avd`).
pub fn boot_device(platform: MobilePlatform, device_id: &str) -> anyhow::Result<String> {
    match platform {
        MobilePlatform::Ios => {
            let out = Command::new("xcrun")
                .args(["simctl", "boot", device_id])
                .output()?;
            let _ = Command::new("open").args(["-a", "Simulator"]).spawn();
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if !stderr.contains("Unable to boot device in current state: Booted") {
                    anyhow::bail!(
                        "{}",
                        if stderr.is_empty() {
                            format!("No se pudo arrancar el simulador iOS {device_id}")
                        } else {
                            stderr
                        }
                    );
                }
            }
            Ok(format!("Simulador iOS iniciado: {device_id}"))
        }
        MobilePlatform::Android => {
            let child = Command::new("emulator")
                .args(["-avd", device_id])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(format!(
                "Emulador Android '{device_id}' lanzado (PID {})",
                child.id()
            ))
        }
    }
}

/// Apaga un simulador iOS o emulador Android activo.
pub fn shutdown_device(platform: MobilePlatform, device_id: &str) -> anyhow::Result<String> {
    let out = match platform {
        MobilePlatform::Ios => Command::new("xcrun")
            .args(["simctl", "shutdown", device_id])
            .output()?,
        MobilePlatform::Android => Command::new("adb")
            .args(["-s", device_id, "emu", "kill"])
            .output()?,
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                format!("No se pudo detener {device_id}")
            } else {
                stderr
            }
        );
    }
    Ok(format!("Dispositivo detenido: {device_id}"))
}

/// Captura las últimas `tail` líneas de logs del simulador iOS o dispositivo Android.
pub fn capture_device_logs(
    platform: MobilePlatform,
    device_id: &str,
    tail: usize,
) -> anyhow::Result<String> {
    let tail = tail.clamp(1, 500);
    let out = match platform {
        MobilePlatform::Android => Command::new("adb")
            .args(["-s", device_id, "logcat", "-d", "-t", &tail.to_string()])
            .output()?,
        MobilePlatform::Ios => Command::new("xcrun")
            .args([
                "simctl",
                "spawn",
                device_id,
                "log",
                "show",
                "--last",
                "2m",
                "--style",
                "compact",
            ])
            .output()?,
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                format!("No se pudieron leer logs de {device_id}")
            } else {
                stderr
            }
        );
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(tail);
    Ok(lines[start..].join("\n"))
}

/// Captura una pantalla PNG del simulador iOS o dispositivo Android en `out_path`.
pub fn capture_screenshot(
    platform: MobilePlatform,
    device_id: &str,
    out_path: &Path,
) -> anyhow::Result<PathBuf> {
    match platform {
        MobilePlatform::Ios => {
            let out = Command::new("xcrun")
                .args(["simctl", "io", device_id, "screenshot"])
                .arg(out_path)
                .output()?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                anyhow::bail!("Error capturando pantalla iOS: {stderr}");
            }
        }
        MobilePlatform::Android => {
            let out = Command::new("adb")
                .args(["-s", device_id, "exec-out", "screencap", "-p"])
                .output()?;
            if !out.status.success() || out.stdout.is_empty() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                anyhow::bail!("Error capturando pantalla Android: {stderr}");
            }
            std::fs::write(out_path, &out.stdout)?;
        }
    }
    Ok(out_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ios_simctl_json_and_skips_unavailable() {
        let json = r#"{
            "devices": {
                "com.apple.CoreSimulator.SimRuntime.iOS-18-2": [
                    { "udid": "UDID-1", "name": "iPhone 16 Pro", "state": "Booted", "isAvailable": true },
                    { "udid": "UDID-2", "name": "iPhone SE", "state": "Shutdown", "isAvailable": false }
                ]
            }
        }"#;
        let devices = parse_ios_simctl_json(json);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "UDID-1");
        assert_eq!(devices[0].name, "iPhone 16 Pro");
        assert_eq!(devices[0].state, "Booted");
        assert_eq!(devices[0].runtime, "iOS 18 2");
    }

    #[test]
    fn parses_android_avds_and_adb_devices() {
        let adb = "List of devices attached\nemulator-5554 device product:sdk_gphone64 model:Pixel_8_Pro\n";
        let avds = "Pixel_8_Pro_API_35\nMedium_Phone_API_34\n";
        let devices = parse_android_avds_and_devices(avds, adb);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].id, "emulator-5554");
        assert_eq!(devices[0].name, "Pixel 8 Pro");
        assert_eq!(devices[0].state, "device");
        assert_eq!(devices[1].id, "Pixel_8_Pro_API_35");
        assert_eq!(devices[1].state, "AVD");
    }
}
