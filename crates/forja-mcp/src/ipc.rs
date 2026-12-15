use crate::server::McpServer;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
struct AuthHandshake {
    auth_token: String,
}

/// Controlador del servidor IPC autenticado sobre loopback TCP (`127.0.0.1:0`).
pub struct McpIpcHandle {
    addr: SocketAddr,
    token: String,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl McpIpcHandle {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Genera un snippet JSON listo para registrar `forja-mcp-bridge` en un cliente MCP externo.
    pub fn mcp_config_json(&self) -> String {
        json!({
            "mcpServers": {
                "forja-ade": {
                    "command": "forja-mcp-bridge",
                    "env": {
                        "FORJA_MCP_ADDR": self.addr.to_string(),
                        "FORJA_MCP_TOKEN": self.token,
                    }
                }
            }
        })
        .to_string()
    }

    /// Detiene limpiamente el listener IPC en segundo plano.
    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Inicia un servidor IPC TCP loopback autenticado por token de sesión y atiende conexiones en paralelo.
pub async fn bind_and_serve(server: Arc<McpServer>) -> anyhow::Result<McpIpcHandle> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("no se pudo abrir listener IPC MCP en 127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let token = Uuid::new_v4().to_string();
    let expected_token = token.clone();
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else {
                        break;
                    };
                    let srv = Arc::clone(&server);
                    let tok = expected_token.clone();
                    tokio::spawn(async move {
                        let _ = handle_ipc_client(stream, srv, &tok).await;
                    });
                }
            }
        }
    });

    Ok(McpIpcHandle {
        addr,
        token,
        shutdown_tx: Some(shutdown_tx),
    })
}

async fn handle_ipc_client(
    stream: TcpStream,
    server: Arc<McpServer>,
    expected_token: &str,
) -> anyhow::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    let Some(first_line) = lines.next_line().await? else {
        return Ok(());
    };
    let Ok(auth) = serde_json::from_str::<AuthHandshake>(&first_line) else {
        writer.write_all(b"{\"ok\":false,\"error\":\"invalid_handshake\"}\n").await?;
        return Ok(());
    };
    if auth.auth_token != expected_token {
        writer.write_all(b"{\"ok\":false,\"error\":\"unauthorized\"}\n").await?;
        return Ok(());
    }
    writer.write_all(b"{\"ok\":true}\n").await?;
    writer.flush().await?;

    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        match server.handle_line(&line).await {
            Some(resp) => {
                writer.write_all(resp.as_bytes()).await?;
                writer.write_all(b"\n").await?;
            }
            None => {
                writer.write_all(b"{\"notification_ack\":true}\n").await?;
            }
        }
        writer.flush().await?;
    }
    Ok(())
}

/// Puente `stdio` <-> IPC TCP autenticado usado por `forja-mcp-bridge`.
pub async fn run_stdio_bridge(addr: &str, token: &str) -> anyhow::Result<()> {
    let stream = TcpStream::connect(addr)
        .await
        .with_context(|| format!("no se pudo conectar al servidor IPC MCP en {addr}"))?;
    let (reader, mut writer) = stream.into_split();
    let mut sock_lines = BufReader::new(reader).lines();

    let auth_line = serde_json::to_string(&AuthHandshake {
        auth_token: token.to_string(),
    })?;
    writer.write_all(auth_line.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;

    let ack = sock_lines
        .next_line()
        .await?
        .ok_or_else(|| anyhow::anyhow!("el servidor IPC cerró durante el handshake"))?;
    let ack_json: serde_json::Value = serde_json::from_str(&ack)?;
    if ack_json.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        anyhow::bail!("autenticación IPC rechazada: {ack}");
    }

    let mut stdin_lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = stdin_lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        writer.write_all(line.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;

        let Some(resp) = sock_lines.next_line().await? else {
            break;
        };
        if resp.contains("\"notification_ack\":true") {
            continue;
        }
        stdout.write_all(resp.as_bytes()).await?;
        stdout.write_all(b"\n").await?;
        stdout.flush().await?;
    }
    Ok(())
}

/// Ejecuta el servidor MCP directamente sobre `stdin`/`stdout` (modo autónomo sin GUI).
pub async fn run_standalone_stdio(server: Arc<McpServer>) -> anyhow::Result<()> {
    let mut stdin_lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = stdin_lines.next_line().await? {
        if let Some(resp) = server.handle_line(&line).await {
            stdout.write_all(resp.as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::ForjaWorkspaceBackend;
    use forja_core::{PortAllocator, WorkspaceLayout};
    use forja_tools::{CdpController, ProcessOrchestrator};
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU64;
    use tempfile::tempdir;

    #[tokio::test]
    async fn authenticated_ipc_accepts_valid_token_and_rejects_invalid_token() {
        let dir = tempdir().unwrap();
        let layout = WorkspaceLayout::default_for_workspace(
            "IPC Test",
            dir.path().to_string_lossy().into_owned(),
        );
        let orchestrator = Arc::new(ProcessOrchestrator::with_default_demo_processes(
            dir.path().to_path_buf(),
            Arc::new(PortAllocator::default()),
        ));
        let backend = Arc::new(ForjaWorkspaceBackend {
            workspace_id: "default".into(),
            workspace_name: "IPC Test".into(),
            workspace_root: dir.path().to_path_buf(),
            layout: Arc::new(Mutex::new(layout)),
            layout_revision: Arc::new(AtomicU64::new(1)),
            orchestrator,
            cdp: Arc::new(CdpController::new(9222)),
        });
        let handle = bind_and_serve(Arc::new(McpServer::new(backend)))
            .await
            .unwrap();

        // Token inválido rechazado
        let bad_stream = TcpStream::connect(handle.addr()).await.unwrap();
        let (bad_r, mut bad_w) = bad_stream.into_split();
        bad_w
            .write_all(b"{\"auth_token\":\"wrong\"}\n")
            .await
            .unwrap();
        let mut bad_lines = BufReader::new(bad_r).lines();
        let bad_ack = bad_lines.next_line().await.unwrap().unwrap();
        assert!(bad_ack.contains("unauthorized"));

        // Token válido aceptado y ping exitoso
        let ok_stream = TcpStream::connect(handle.addr()).await.unwrap();
        let (ok_r, mut ok_w) = ok_stream.into_split();
        let auth = format!("{{\"auth_token\":\"{}\"}}\n", handle.token());
        ok_w.write_all(auth.as_bytes()).await.unwrap();
        let mut ok_lines = BufReader::new(ok_r).lines();
        let ok_ack = ok_lines.next_line().await.unwrap().unwrap();
        assert!(ok_ack.contains("\"ok\":true"));

        ok_w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n")
            .await
            .unwrap();
        let ping_resp = ok_lines.next_line().await.unwrap().unwrap();
        assert!(ping_resp.contains("\"id\":7"));

        handle.shutdown();
    }
}
