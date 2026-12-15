use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

const MAX_CDP_ENTRIES: usize = 500;

/// Destino depurable descubierto en `/json/list` de Chromium/Chrome.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpTarget {
    pub id: String,
    pub title: String,
    pub url: String,
    pub target_type: String,
    pub ws_url: String,
}

/// Entrada de consola capturada mediante `Runtime.consoleAPICalled` o `Log.entryAdded`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpConsoleEntry {
    pub level: String,
    pub text: String,
}

/// Petición de red observada mediante `Network.requestWillBeSent` / `responseReceived` / `loadingFailed`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpNetworkEntry {
    pub request_id: String,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub mime_type: String,
    pub resource_type: String,
    pub failed_reason: Option<String>,
}

/// Instantánea inmutable del estado CDP para la UI y el servidor MCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpSessionSnapshot {
    pub connected: bool,
    pub debug_port: u16,
    pub target_url: String,
    pub target_title: String,
    pub console_logs: Vec<CdpConsoleEntry>,
    pub network_entries: Vec<CdpNetworkEntry>,
    pub last_eval_output: Option<String>,
    pub last_error: Option<String>,
}

enum CdpCommand {
    Send {
        method: String,
        params: Value,
        reply: oneshot::Sender<anyhow::Result<Value>>,
    },
}

/// Controlador de sesión Chromium DevTools Protocol (CDP) por WebSocket.
pub struct CdpController {
    debug_port: u16,
    state: Arc<RwLock<CdpSessionSnapshot>>,
    revision: Arc<AtomicU64>,
    cmd_tx: Arc<Mutex<Option<mpsc::UnboundedSender<CdpCommand>>>>,
}

impl CdpController {
    pub fn new(debug_port: u16) -> Self {
        Self {
            debug_port,
            state: Arc::new(RwLock::new(CdpSessionSnapshot {
                connected: false,
                debug_port,
                target_url: "http://localhost:3000".into(),
                target_title: String::new(),
                console_logs: Vec::new(),
                network_entries: Vec::new(),
                last_eval_output: None,
                last_error: None,
            })),
            revision: Arc::new(AtomicU64::new(1)),
            cmd_tx: Arc::new(Mutex::new(None)),
        }
    }

    pub fn debug_port(&self) -> u16 {
        self.debug_port
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> CdpSessionSnapshot {
        self.state
            .read()
            .expect("rwlock cdp state envenenado")
            .clone()
    }

    /// Detecta una instalación local de Chrome, Chromium o Brave.
    pub fn detect_browser_binary() -> Option<PathBuf> {
        let mac_candidates = [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ];
        for path in mac_candidates {
            let p = PathBuf::from(path);
            if p.exists() {
                return Some(p);
            }
        }
        for bin in ["google-chrome", "chromium", "chromium-browser", "chrome"] {
            if let Ok(output) = Command::new("which").arg(bin).output()
                && output.status.success()
            {
                let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(PathBuf::from(s));
                }
            }
        }
        None
    }

    /// Lanza un navegador Chromium/Chrome con `--remote-debugging-port` y perfil temporal aislado.
    pub fn launch_browser(&self, initial_url: &str) -> anyhow::Result<u32> {
        let bin = Self::detect_browser_binary().ok_or_else(|| {
            anyhow::anyhow!("No se encontró Chrome/Chromium instalado en el sistema")
        })?;
        let profile_dir = std::env::temp_dir().join(format!("forja-cdp-{}", self.debug_port));
        let child = Command::new(bin)
            .arg(format!("--remote-debugging-port={}", self.debug_port))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg(initial_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(child.id())
    }

    /// Consulta `/json/list` en `127.0.0.1:{debug_port}` para descubrir pestañas depurables.
    pub async fn discover_targets(debug_port: u16) -> anyhow::Result<Vec<CdpTarget>> {
        let url = format!("http://127.0.0.1:{debug_port}/json/list");
        let list: Vec<Value> = reqwest::get(&url).await?.json().await?;
        let targets = list
            .into_iter()
            .filter_map(|item| {
                let ws_url = item.get("webSocketDebuggerUrl")?.as_str()?.to_string();
                Some(CdpTarget {
                    id: item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    title: item
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    url: item
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    target_type: item
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("page")
                        .to_string(),
                    ws_url,
                })
            })
            .collect();
        Ok(targets)
    }

    /// Descubre el primer target de tipo `page` y abre la sesión WebSocket CDP.
    pub async fn connect(&self) -> anyhow::Result<()> {
        let targets = Self::discover_targets(self.debug_port).await?;
        let target = targets
            .iter()
            .find(|t| t.target_type == "page")
            .or_else(|| targets.first())
            .cloned()
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "No hay pestañas CDP disponibles en el puerto {}",
                    self.debug_port
                )
            })?;
        self.connect_ws_url(&target.ws_url, target.title, target.url)
            .await
    }

    /// Conecta directamente a una URL WebSocket CDP y habilita `Page`, `Runtime`, `Network` y `Log`.
    pub async fn connect_ws_url(
        &self,
        ws_url: &str,
        title: String,
        url: String,
    ) -> anyhow::Result<()> {
        let (ws_stream, _) = tokio_tungstenite::connect_async(ws_url).await?;
        let (mut write, mut read) = ws_stream.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<CdpCommand>();

        *self.cmd_tx.lock().expect("mutex cdp cmd_tx envenenado") = Some(tx.clone());
        {
            let mut st = self.state.write().expect("rwlock cdp state envenenado");
            st.connected = true;
            st.target_title = title;
            if !url.is_empty() {
                st.target_url = url;
            }
            st.last_error = None;
        }
        self.revision.fetch_add(1, Ordering::Relaxed);

        let state_bg = Arc::clone(&self.state);
        let rev_bg = Arc::clone(&self.revision);
        let cmd_tx_slot = Arc::clone(&self.cmd_tx);

        tokio::spawn(async move {
            let mut next_id: u64 = 1;
            let mut pending: HashMap<u64, oneshot::Sender<anyhow::Result<Value>>> = HashMap::new();

            for enable_method in ["Page.enable", "Runtime.enable", "Network.enable", "Log.enable"] {
                let id = next_id;
                next_id += 1;
                let msg = json!({ "id": id, "method": enable_method, "params": {} });
                let _ = write.send(Message::Text(msg.to_string().into())).await;
            }

            loop {
                tokio::select! {
                    cmd = rx.recv() => {
                        match cmd {
                            Some(CdpCommand::Send { method, params, reply }) => {
                                let id = next_id;
                                next_id += 1;
                                pending.insert(id, reply);
                                let payload = json!({ "id": id, "method": method, "params": params });
                                if let Err(err) = write.send(Message::Text(payload.to_string().into())).await {
                                    if let Some(ch) = pending.remove(&id) {
                                        let _ = ch.send(Err(anyhow::anyhow!(err)));
                                    }
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                    incoming = read.next() => {
                        match incoming {
                            Some(Ok(Message::Text(txt))) => {
                                if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                                    if let Some(resp_id) = val.get("id").and_then(Value::as_u64) {
                                        if let Some(ch) = pending.remove(&resp_id) {
                                            if let Some(err_obj) = val.get("error") {
                                                let msg = err_obj.get("message").and_then(Value::as_str).unwrap_or("Error CDP");
                                                let _ = ch.send(Err(anyhow::anyhow!("{msg}")));
                                            } else {
                                                let _ = ch.send(Ok(val.get("result").cloned().unwrap_or(Value::Null)));
                                            }
                                        }
                                    } else if let Some(method) = val.get("method").and_then(Value::as_str) {
                                        handle_cdp_event(method, val.get("params"), &state_bg, &rev_bg);
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                            _ => {}
                        }
                    }
                }
            }

            *cmd_tx_slot.lock().expect("mutex cdp cmd_tx envenenado") = None;
            {
                let mut st = state_bg.write().expect("rwlock cdp state envenenado");
                st.connected = false;
            }
            rev_bg.fetch_add(1, Ordering::Relaxed);
        });

        Ok(())
    }

    pub fn disconnect(&self) {
        *self.cmd_tx.lock().expect("mutex cdp cmd_tx envenenado") = None;
        {
            let mut st = self.state.write().expect("rwlock cdp state envenenado");
            st.connected = false;
        }
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    async fn send_command(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let tx = self
            .cmd_tx
            .lock()
            .expect("mutex cdp cmd_tx envenenado")
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Sesión CDP no conectada"))?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(CdpCommand::Send {
            method: method.to_string(),
            params,
            reply: reply_tx,
        })
        .map_err(|_| anyhow::anyhow!("Canal CDP cerrado"))?;
        reply_rx.await?
    }

    pub async fn navigate(&self, url: &str) -> anyhow::Result<()> {
        self.send_command("Page.navigate", json!({ "url": url }))
            .await?;
        {
            let mut st = self.state.write().expect("rwlock cdp state envenenado");
            st.target_url = url.to_string();
            st.last_error = None;
        }
        self.revision.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    pub async fn reload(&self) -> anyhow::Result<()> {
        self.send_command("Page.reload", json!({})).await?;
        Ok(())
    }

    pub async fn eval_js(&self, expression: &str) -> anyhow::Result<String> {
        let result = self
            .send_command(
                "Runtime.evaluate",
                json!({ "expression": expression, "returnByValue": true }),
            )
            .await?;
        let formatted = if let Some(exc) = result.get("exceptionDetails") {
            let desc = exc
                .pointer("/exception/description")
                .or_else(|| exc.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("Excepción JS");
            format!("Error: {desc}")
        } else if let Some(val) = result.pointer("/result/value") {
            match val {
                Value::String(s) => s.clone(),
                other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
            }
        } else {
            result
                .pointer("/result/description")
                .and_then(Value::as_str)
                .unwrap_or("undefined")
                .to_string()
        };
        {
            let mut st = self.state.write().expect("rwlock cdp state envenenado");
            st.last_eval_output = Some(formatted.clone());
            st.last_error = None;
        }
        self.revision.fetch_add(1, Ordering::Relaxed);
        Ok(formatted)
    }

    pub fn clear_console(&self) {
        self.state
            .write()
            .expect("rwlock cdp state envenenado")
            .console_logs
            .clear();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn clear_network(&self) {
        self.state
            .write()
            .expect("rwlock cdp state envenenado")
            .network_entries
            .clear();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_error(&self, err: impl Into<String>) {
        self.state
            .write()
            .expect("rwlock cdp state envenenado")
            .last_error = Some(err.into());
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

fn handle_cdp_event(
    method: &str,
    params: Option<&Value>,
    state: &Arc<RwLock<CdpSessionSnapshot>>,
    revision: &Arc<AtomicU64>,
) {
    let Some(params) = params else {
        return;
    };
    let mut changed = false;
    {
        let mut st = state.write().expect("rwlock cdp state envenenado");
        match method {
            "Runtime.consoleAPICalled" => {
                let level = params
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("log")
                    .to_string();
                let text = params
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .map(|arg| {
                                arg.get("value")
                                    .map(|v| match v {
                                        Value::String(s) => s.clone(),
                                        other => other.to_string(),
                                    })
                                    .or_else(|| {
                                        arg.get("description")
                                            .and_then(Value::as_str)
                                            .map(ToString::to_string)
                                    })
                                    .unwrap_or_default()
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                push_capped(
                    &mut st.console_logs,
                    CdpConsoleEntry { level, text },
                    MAX_CDP_ENTRIES,
                );
                changed = true;
            }
            "Log.entryAdded" => {
                if let Some(entry) = params.get("entry") {
                    let level = entry
                        .get("level")
                        .and_then(Value::as_str)
                        .unwrap_or("info")
                        .to_string();
                    let text = entry
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    push_capped(
                        &mut st.console_logs,
                        CdpConsoleEntry { level, text },
                        MAX_CDP_ENTRIES,
                    );
                    changed = true;
                }
            }
            "Network.requestWillBeSent" => {
                let req_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let req_obj = params.get("request");
                let method = req_obj
                    .and_then(|r| r.get("method"))
                    .and_then(Value::as_str)
                    .unwrap_or("GET")
                    .to_string();
                let url = req_obj
                    .and_then(|r| r.get("url"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let resource_type = params
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("Other")
                    .to_string();
                push_capped(
                    &mut st.network_entries,
                    CdpNetworkEntry {
                        request_id: req_id,
                        method,
                        url,
                        status: None,
                        mime_type: String::new(),
                        resource_type,
                        failed_reason: None,
                    },
                    MAX_CDP_ENTRIES,
                );
                changed = true;
            }
            "Network.responseReceived" => {
                let req_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Some(entry) = st
                    .network_entries
                    .iter_mut()
                    .rev()
                    .find(|e| e.request_id == req_id)
                {
                    entry.status = params
                        .pointer("/response/status")
                        .and_then(Value::as_u64)
                        .map(|n| n as u16);
                    entry.mime_type = params
                        .pointer("/response/mimeType")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    changed = true;
                }
            }
            "Network.loadingFailed" => {
                let req_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Some(entry) = st
                    .network_entries
                    .iter_mut()
                    .rev()
                    .find(|e| e.request_id == req_id)
                {
                    entry.failed_reason = params
                        .get("errorText")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    changed = true;
                }
            }
            "Page.frameNavigated" => {
                if params.pointer("/frame/parentId").is_none()
                    && let Some(url) = params.pointer("/frame/url").and_then(Value::as_str)
                {
                    st.target_url = url.to_string();
                    changed = true;
                }
            }
            _ => {}
        }
    }
    if changed {
        revision.fetch_add(1, Ordering::Relaxed);
    }
}

fn push_capped<T>(vec: &mut Vec<T>, item: T, max_len: usize) {
    if vec.len() >= max_len {
        vec.remove(0);
    }
    vec.push(item);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn cdp_controller_connects_evaluates_and_captures_console_and_network() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                let (mut write, mut read) = ws.split();

                // Enviar eventos simulados de consola y red
                let events = [
                    json!({
                        "method": "Runtime.consoleAPICalled",
                        "params": {
                            "type": "log",
                            "args": [{ "type": "string", "value": "app ready" }]
                        }
                    }),
                    json!({
                        "method": "Network.requestWillBeSent",
                        "params": {
                            "requestId": "req-1",
                            "type": "XHR",
                            "request": { "method": "GET", "url": "http://localhost:3000/api/health" }
                        }
                    }),
                    json!({
                        "method": "Network.responseReceived",
                        "params": {
                            "requestId": "req-1",
                            "response": { "status": 200, "mimeType": "application/json" }
                        }
                    }),
                ];
                for ev in events {
                    let _ = write.send(Message::Text(ev.to_string().into())).await;
                }

                while let Some(Ok(Message::Text(txt))) = read.next().await {
                    let req: Value = serde_json::from_str(&txt).unwrap();
                    let id = req.get("id").and_then(Value::as_u64).unwrap_or(0);
                    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                    let result = if method == "Runtime.evaluate" {
                        json!({ "result": { "type": "number", "value": 2 } })
                    } else {
                        json!({})
                    };
                    let resp = json!({ "id": id, "result": result });
                    let _ = write.send(Message::Text(resp.to_string().into())).await;
                }
            }
        });

        let cdp = CdpController::new(9222);
        cdp.connect_ws_url(
            &format!("ws://{addr}"),
            "Demo Tab".into(),
            "http://localhost:3000".into(),
        )
        .await
        .unwrap();

        let eval = cdp.eval_js("1 + 1").await.unwrap();
        assert_eq!(eval, "2");

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let snap = cdp.snapshot();
        assert!(snap.connected);
        assert_eq!(snap.console_logs.len(), 1);
        assert_eq!(snap.console_logs[0].text, "app ready");
        assert_eq!(snap.network_entries.len(), 1);
        assert_eq!(snap.network_entries[0].status, Some(200));

        cdp.disconnect();
    }
}
