use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::Command;

/// Contenedor Docker reportado por `docker ps -a --format '{{json .}}'`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
}

/// Imagen Docker local reportada por `docker images --format '{{json .}}'`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockerImage {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
}

/// Instantánea del estado del daemon Docker, contenedores e imágenes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockerSnapshot {
    pub daemon_available: bool,
    pub daemon_error: Option<String>,
    pub containers: Vec<DockerContainer>,
    pub images: Vec<DockerImage>,
}

/// Parsea líneas NDJSON generadas por `docker ps -a --format '{{json .}}'`.
pub fn parse_containers_ndjson(stdout: &str) -> Vec<DockerContainer> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let val: Value = serde_json::from_str(trimmed).ok()?;
            Some(DockerContainer {
                id: val.get("ID").and_then(Value::as_str).unwrap_or_default().to_string(),
                name: val
                    .get("Names")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                image: val
                    .get("Image")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                state: val
                    .get("State")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                status: val
                    .get("Status")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                ports: val
                    .get("Ports")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

/// Parsea líneas NDJSON generadas por `docker images --format '{{json .}}'`.
pub fn parse_images_ndjson(stdout: &str) -> Vec<DockerImage> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let val: Value = serde_json::from_str(trimmed).ok()?;
            Some(DockerImage {
                id: val.get("ID").and_then(Value::as_str).unwrap_or_default().to_string(),
                repository: val
                    .get("Repository")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                tag: val
                    .get("Tag")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                size: val
                    .get("Size")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

/// Inspecciona contenedores e imágenes locales mediante la CLI `docker`.
pub fn inspect_docker() -> DockerSnapshot {
    let ps_out = match Command::new("docker")
        .args(["ps", "-a", "--format", "{{json .}}"])
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            return DockerSnapshot {
                daemon_available: false,
                daemon_error: Some(format!("No se pudo ejecutar `docker`: {err}")),
                containers: Vec::new(),
                images: Vec::new(),
            };
        }
    };

    if !ps_out.status.success() {
        let stderr = String::from_utf8_lossy(&ps_out.stderr).trim().to_string();
        return DockerSnapshot {
            daemon_available: false,
            daemon_error: Some(if stderr.is_empty() {
                "El daemon de Docker no está activo".into()
            } else {
                stderr
            }),
            containers: Vec::new(),
            images: Vec::new(),
        };
    }

    let containers = parse_containers_ndjson(&String::from_utf8_lossy(&ps_out.stdout));
    let images = Command::new("docker")
        .args(["images", "--format", "{{json .}}"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_images_ndjson(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

    DockerSnapshot {
        daemon_available: true,
        daemon_error: None,
        containers,
        images,
    }
}

/// Ejecuta una acción permitida (`start`, `stop`, `restart`, `rm`) sobre `container_id`.
pub fn container_action(container_id: &str, action: &str) -> anyhow::Result<String> {
    if !matches!(action, "start" | "stop" | "restart" | "rm") {
        anyhow::bail!("Acción Docker no permitida: {action}");
    }
    let out = Command::new("docker")
        .args([action, container_id])
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                format!("`docker {action} {container_id}` falló")
            } else {
                stderr
            }
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Obtiene las últimas `tail` líneas de logs de un contenedor Docker.
pub fn container_logs(container_id: &str, tail: usize) -> anyhow::Result<String> {
    let tail_str = tail.clamp(1, 2000).to_string();
    let out = Command::new("docker")
        .args(["logs", "--tail", &tail_str, container_id])
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                format!("No se pudieron leer logs de {container_id}")
            } else {
                stderr
            }
        );
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
        (false, false) => format!("{stdout}\n{stderr}"),
        (false, true) => stdout.into_owned(),
        (true, false) => stderr.into_owned(),
        (true, true) => String::new(),
    };
    Ok(combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docker_ps_and_images_ndjson() {
        let ps_json = r#"{"ID":"abc123","Names":"forja-pg","Image":"postgres:16","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:5432->5432/tcp"}
{"ID":"def456","Names":"forja-redis","Image":"redis:7","State":"exited","Status":"Exited (0)","Ports":""}"#;
        let containers = parse_containers_ndjson(ps_json);
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0].name, "forja-pg");
        assert_eq!(containers[0].state, "running");
        assert_eq!(containers[1].state, "exited");

        let img_json = r#"{"ID":"sha111","Repository":"postgres","Tag":"16","Size":"412MB"}"#;
        let images = parse_images_ndjson(img_json);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].repository, "postgres");
        assert_eq!(images[0].tag, "16");
        assert_eq!(images[0].size, "412MB");
    }

    #[test]
    fn rejects_invalid_docker_action() {
        let err = container_action("abc123", "exec").unwrap_err();
        assert!(err.to_string().contains("no permitida"));
    }
}
