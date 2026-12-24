use forja_core::config::DockerServiceConfig;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const DOCKER_INSPECT_TIMEOUT: Duration = Duration::from_secs(4);

fn run_docker_with_timeout(args: &[&str], timeout: Duration) -> std::io::Result<Output> {
    let mut child = Command::new("docker")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe.take() {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe.take() {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("docker {} timed out after {}s", args.join(" "), timeout.as_secs()),
                ));
            }
            None => std::thread::sleep(Duration::from_millis(25)),
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Contenedor Docker reportado por `docker ps -a --format '{{json .}}'`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
    #[serde(default)]
    pub managed_by_app: bool,
    #[serde(default)]
    pub service_id: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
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
            let labels = val
                .get("Labels")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut managed_by_app = false;
            let mut service_id = None;
            let mut workspace_id = None;
            for entry in labels.split(',') {
                let entry = entry.trim();
                if let Some((k, v)) = entry.split_once('=') {
                    match k.trim() {
                        "forja.managed" => managed_by_app = v.trim() == "true",
                        "forja.service" => {
                            let val = v.trim();
                            if !val.is_empty() {
                                service_id = Some(val.to_string());
                            }
                        }
                        "forja.workspace" => {
                            let val = v.trim();
                            if !val.is_empty() {
                                workspace_id = Some(val.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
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
                managed_by_app,
                service_id,
                workspace_id,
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
    let ps_out = match run_docker_with_timeout(
        &["ps", "-a", "--format", "{{json .}}"],
        DOCKER_INSPECT_TIMEOUT,
    ) {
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
    let images = run_docker_with_timeout(
        &["images", "--format", "{{json .}}"],
        DOCKER_INSPECT_TIMEOUT,
    )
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

/// Divide una cadena de argumentos adicionales respetando comillas simples y dobles.
pub fn split_shell_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if !in_single => {
                escaped = true;
            }
            '\'' if !in_double => {
                in_single = !in_single;
            }
            '"' if !in_single => {
                in_double = !in_double;
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Lista los volúmenes Docker locales existentes.
pub fn list_docker_volumes() -> Vec<String> {
    run_docker_with_timeout(
        &["volume", "ls", "--format", "{{.Name}}"],
        DOCKER_INSPECT_TIMEOUT,
    )
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Lista las redes Docker locales asegurando `bridge`, `host` y `none` con `bridge` primero.
pub fn list_docker_networks() -> Vec<String> {
    let mut result = vec!["bridge".to_string(), "host".to_string(), "none".to_string()];
    if let Ok(out) = run_docker_with_timeout(
        &["network", "ls", "--format", "{{.Name}}"],
        DOCKER_INSPECT_TIMEOUT,
    )
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let name = line.trim();
            if !name.is_empty() && !result.iter().any(|n| n == name) {
                result.push(name.to_string());
            }
        }
    }
    result
}

fn sanitize_name_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    cleaned.trim_matches('-').to_string()
}

/// Genera un nombre determinista y válido para un contenedor administrado por Forja.
pub fn forja_container_name(workspace_id: &str, service_id: &str) -> String {
    let ws_clean = sanitize_name_segment(workspace_id);
    let ws_prefix: String = ws_clean.chars().take(12).collect();
    let ws_part = if ws_prefix.is_empty() {
        "ws"
    } else {
        ws_prefix.trim_end_matches('-')
    };
    let svc_clean = sanitize_name_segment(service_id);
    let svc_part = if svc_clean.is_empty() {
        "service"
    } else {
        svc_clean.as_str()
    };
    format!("forja-{ws_part}-{svc_part}")
}

/// Inicia (o crea y arranca) un contenedor Docker para un servicio configurado del workspace.
pub fn run_configured_service(
    workspace_id: &str,
    service: &DockerServiceConfig,
) -> anyhow::Result<String> {
    let name = forja_container_name(workspace_id, &service.id);

    if let Ok(inspect) = Command::new("docker")
        .args(["inspect", "-f", "{{.State.Running}} {{.Id}}", &name])
        .output()
        && inspect.status.success()
    {
        let stdout = String::from_utf8_lossy(&inspect.stdout);
        let mut parts = stdout.trim().split_whitespace();
        let running = parts.next() == Some("true");
        let id = parts.next().unwrap_or(&name).to_string();
        if running {
            return Ok(id);
        }
        let start_out = Command::new("docker").args(["start", &name]).output()?;
        if !start_out.status.success() {
            let stderr = String::from_utf8_lossy(&start_out.stderr).trim().to_string();
            anyhow::bail!(
                "{}",
                if stderr.is_empty() {
                    format!("`docker start {name}` falló")
                } else {
                    stderr
                }
            );
        }
        return Ok(id);
    }

    let mut cmd = Command::new("docker");
    cmd.args([
        "run",
        "-d",
        "--name",
        &name,
        "--label",
        "forja.managed=true",
        "--label",
        &format!("forja.service={}", service.id),
        "--label",
        &format!("forja.workspace={workspace_id}"),
    ]);
    for (k, v) in &service.environment {
        cmd.arg("-e").arg(format!("{k}={v}"));
    }
    for port in &service.ports {
        let p = port.trim();
        if !p.is_empty() {
            cmd.arg("-p").arg(p);
        }
    }
    for vol in &service.volumes {
        let v = vol.trim();
        if !v.is_empty() {
            cmd.arg("-v").arg(v);
        }
    }
    if let Some(net) = service.network.as_deref().map(str::trim)
        && !net.is_empty()
    {
        cmd.arg("--network").arg(net);
    }
    if let Some(policy) = service.restart_policy.as_deref().map(str::trim)
        && !policy.is_empty()
        && policy != "no"
    {
        cmd.arg("--restart").arg(policy);
    }
    let extra_tokens = service
        .extra_args
        .as_deref()
        .map(split_shell_args)
        .unwrap_or_default();
    let extra_is_flags = extra_tokens
        .first()
        .is_some_and(|t| t.starts_with('-'));
    if extra_is_flags {
        cmd.args(&extra_tokens);
    }
    cmd.arg(&service.image);
    if !extra_is_flags && !extra_tokens.is_empty() {
        cmd.args(&extra_tokens);
    }

    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                format!("`docker run` para `{}` falló", service.id)
            } else {
                stderr
            }
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Detiene y elimina un contenedor Docker (ignorando si ya no existe).
pub fn stop_and_remove_container(container_id_or_name: &str) -> anyhow::Result<()> {
    let target = container_id_or_name.trim();
    if target.is_empty() {
        return Ok(());
    }
    let out = Command::new("docker").args(["rm", "-f", target]).output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.to_ascii_lowercase().contains("no such container") {
            return Ok(());
        }
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                format!("`docker rm -f {target}` falló")
            } else {
                stderr
            }
        );
    }
    Ok(())
}

/// Detiene de forma síncrona todos los contenedores indicados al salir de la aplicación.
pub fn stop_containers_sync(container_ids: &[String]) {
    let ids: Vec<&str> = container_ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if ids.is_empty() {
        return;
    }
    let _ = Command::new("docker").arg("stop").args(&ids).output();
}

/// Obtiene las últimas `tail` líneas de logs de un contenedor Docker.
pub fn container_logs(container_id: &str, tail: usize) -> anyhow::Result<String> {
    let tail_str = tail.clamp(1, 2000).to_string();
    let out = run_docker_with_timeout(
        &["logs", "--tail", &tail_str, container_id],
        DOCKER_INSPECT_TIMEOUT,
    )?;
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

/// Intenta iniciar el servicio/daemon local de Docker según el sistema operativo.
pub fn start_docker_daemon() -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let candidates = [
            ("/Applications/Docker.app", "Docker"),
            ("/Applications/OrbStack.app", "OrbStack"),
            ("/Applications/Rancher Desktop.app", "Rancher Desktop"),
        ];
        for (path, app_name) in candidates {
            if std::path::Path::new(path).exists()
                && let Ok(out) = Command::new("open").args(["-a", app_name]).output()
                && out.status.success()
            {
                return Ok(());
            }
        }
        if let Ok(out) = Command::new("colima").arg("start").output()
            && out.status.success()
        {
            return Ok(());
        }
        let out = Command::new("open").args(["-a", "Docker"]).output()?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                "No se pudo iniciar Docker Desktop, OrbStack, Rancher Desktop ni Colima."
            } else {
                &stderr
            }
        );
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("systemctl")
            .args(["--user", "start", "docker-desktop"])
            .output()
            && out.status.success()
        {
            return Ok(());
        }
        let out = Command::new("systemctl")
            .args(["start", "docker"])
            .output()?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                "No se pudo iniciar el servicio de Docker."
            } else {
                &stderr
            }
        );
    }

    #[cfg(target_os = "windows")]
    {
        let out = Command::new("docker")
            .args(["desktop", "start"])
            .output()?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        anyhow::bail!(
            "{}",
            if stderr.is_empty() {
                "No se pudo iniciar Docker Desktop."
            } else {
                &stderr
            }
        );
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        anyhow::bail!("Inicio automático de Docker no soportado en esta plataforma.")
    }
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

    #[test]
    fn parses_forja_managed_labels_and_builds_container_name() {
        let ps_json = r#"{"ID":"id1","Names":"forja-demo-postgres","Image":"postgres:16","State":"running","Status":"Up 5m","Ports":"5432->5432","Labels":"forja.managed=true,forja.service=postgres,forja.workspace=demo-ws"}
{"ID":"id2","Names":"external-mongo","Image":"mongo:latest","State":"running","Status":"Up 10m","Ports":"27017->27017","Labels":"com.example=1"}"#;
        let containers = parse_containers_ndjson(ps_json);
        assert_eq!(containers.len(), 2);
        assert!(containers[0].managed_by_app);
        assert_eq!(containers[0].service_id.as_deref(), Some("postgres"));
        assert_eq!(containers[0].workspace_id.as_deref(), Some("demo-ws"));
        assert!(!containers[1].managed_by_app);
        assert_eq!(containers[1].service_id, None);
        assert_eq!(containers[1].workspace_id, None);

        assert_eq!(
            forja_container_name("my-workspace-123456", "Postgres DB"),
            "forja-my-workspace-postgres-db"
        );
    }

    #[test]
    fn splits_shell_args_with_quotes() {
        assert_eq!(
            split_shell_args(r#"--cpus "1.5" --label 'a=b c' --rm"#),
            vec!["--cpus", "1.5", "--label", "a=b c", "--rm"]
        );
        assert!(split_shell_args("   ").is_empty());
    }
}
