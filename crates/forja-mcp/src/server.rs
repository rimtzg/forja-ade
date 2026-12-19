use crate::protocol::{JsonRpcRequest, JsonRpcResponse, McpToolCallResult, McpToolDefinition};
use anyhow::Context;
use forja_core::WorkspaceLayout;
use forja_tools::{
    CdpController, HttpMethod, MobilePlatform, ProcessOrchestrator, RestBodyKind, RestHeader,
    RestRequestSpec,
    capture_device_logs, container_logs, execute_rest_request, file_diff, inspect_docker,
    inspect_mobile_devices, inspect_repo, list_tables, run_query,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const MAX_READ_LINES: usize = 500;
const DEFAULT_LOG_TAIL: usize = 50;

/// Estado vivo del workspace compartido entre la UI y el servidor MCP interno.
pub struct ForjaWorkspaceBackend {
    pub workspace_id: String,
    pub workspace_name: String,
    pub workspace_root: PathBuf,
    pub layout: Arc<Mutex<WorkspaceLayout>>,
    pub layout_revision: Arc<AtomicU64>,
    pub orchestrator: Arc<ProcessOrchestrator>,
    pub cdp: Arc<CdpController>,
}

impl ForjaWorkspaceBackend {
    /// Resuelve una ruta relativa o absoluta verificando que permanezca dentro de `workspace_root`.
    pub fn resolve_safe_path(&self, raw_path: &str) -> anyhow::Result<PathBuf> {
        let root = std::fs::canonicalize(&self.workspace_root)
            .with_context(|| format!("no se pudo canonicalizar {:?}", self.workspace_root))?;
        let candidate = Path::new(raw_path);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        let resolved = std::fs::canonicalize(&joined)
            .with_context(|| format!("ruta no encontrada: {raw_path}"))?;
        if !resolved.starts_with(&root) {
            anyhow::bail!("acceso denegado fuera del workspace: {raw_path}");
        }
        Ok(resolved)
    }

    fn relative_display(&self, canonical_path: &Path) -> String {
        let root = std::fs::canonicalize(&self.workspace_root)
            .unwrap_or_else(|_| self.workspace_root.clone());
        canonical_path
            .strip_prefix(&root)
            .unwrap_or(canonical_path)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

/// Servidor MCP interno de Forja ADE que atiende solicitudes JSON-RPC 2.0.
pub struct McpServer {
    backend: Arc<ForjaWorkspaceBackend>,
}

impl McpServer {
    pub fn new(backend: Arc<ForjaWorkspaceBackend>) -> Self {
        Self { backend }
    }

    pub fn backend(&self) -> &Arc<ForjaWorkspaceBackend> {
        &self.backend
    }

    /// Devuelve el catálogo de herramientas MCP disponibles para agentes externos e internos.
    pub fn tool_definitions(&self) -> Vec<McpToolDefinition> {
        vec![
            McpToolDefinition {
                name: "get_workspace_info".into(),
                description: "Obtiene metadatos del workspace activo, conteo de ventanas/celdas/pestañas y procesos.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "list_files".into(),
                description: "Lista archivos y directorios dentro de una ruta del workspace.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Ruta relativa al workspace (por defecto '.')."
                        }
                    },
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "read_file".into(),
                description: "Lee un archivo UTF-8 dentro del workspace con rango opcional de líneas (1-indexado).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Ruta del archivo dentro del workspace." },
                        "start_line": { "type": "integer", "minimum": 1 },
                        "end_line": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "list_processes".into(),
                description: "Lista los procesos configurados en el orquestador del workspace y su estado.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "get_process_logs".into(),
                description: "Obtiene las últimas líneas de salida de un proceso administrado por Forja.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "process_id": { "type": "string", "description": "Identificador del proceso." },
                        "tail": { "type": "integer", "minimum": 1, "maximum": 1000 }
                    },
                    "required": ["process_id"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "open_file_tab".into(),
                description: "Abre un archivo del workspace como pestaña de editor (código o Markdown) en la ventana principal.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Ruta del archivo dentro del workspace." }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "http_request".into(),
                description: "Ejecuta una petición HTTP/REST y devuelve estado, cabeceras, latencia y cuerpo.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "method": { "type": "string", "description": "GET, POST, PUT, PATCH, DELETE o HEAD (por defecto GET)." },
                        "url": { "type": "string", "description": "URL destino completa." },
                        "headers": { "type": "object", "description": "Mapa opcional de cabeceras clave-valor." },
                        "body": { "type": "string", "description": "Cuerpo opcional de la petición." }
                    },
                    "required": ["url"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "cdp_status".into(),
                description: "Devuelve el estado de la sesión Chromium CDP (conectado, URL activa, conteo de consola y red).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "cdp_console_logs".into(),
                description: "Devuelve los últimos mensajes capturados de la consola de Chromium CDP.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "tail": { "type": "integer", "minimum": 1, "maximum": 500 }
                    },
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "cdp_network_requests".into(),
                description: "Devuelve las últimas peticiones de red observadas en Chromium CDP.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "tail": { "type": "integer", "minimum": 1, "maximum": 500 }
                    },
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "git_status".into(),
                description: "Inspecciona el repositorio Git del workspace (rama actual, cambios staged/unstaged, ramas y commits).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "git_diff".into(),
                description: "Obtiene el diff unificado de un archivo del repositorio Git.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Ruta relativa del archivo dentro del repositorio." },
                        "staged": { "type": "boolean", "description": "Si es true, muestra el diff en staging; por defecto false." }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "docker_list".into(),
                description: "Lista los contenedores e imágenes Docker locales y el estado del daemon.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "docker_logs".into(),
                description: "Obtiene las últimas líneas de logs de un contenedor Docker.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "container_id": { "type": "string", "description": "ID o nombre del contenedor." },
                        "tail": { "type": "integer", "minimum": 1, "maximum": 1000 }
                    },
                    "required": ["container_id"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "db_list_tables".into(),
                description: "Lista las tablas y vistas de una base de datos SQLite dentro del workspace.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Ruta del archivo SQLite dentro del workspace." }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "db_query".into(),
                description: "Ejecuta una consulta de solo lectura (SELECT, WITH, PRAGMA, EXPLAIN) sobre una base SQLite del workspace.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Ruta del archivo SQLite dentro del workspace." },
                        "sql": { "type": "string", "description": "Consulta SQL de solo lectura." },
                        "max_rows": { "type": "integer", "minimum": 1, "maximum": 1000 }
                    },
                    "required": ["path", "sql"],
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "mobile_list_devices".into(),
                description: "Lista los simuladores iOS (xcrun simctl) y emuladores/dispositivos Android (adb/emulator).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
            McpToolDefinition {
                name: "mobile_logs".into(),
                description: "Obtiene las últimas líneas de logs de un simulador iOS o dispositivo Android.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "platform": { "type": "string", "description": "'ios' o 'android'." },
                        "device_id": { "type": "string", "description": "UDID del simulador iOS o serial/ID Android." },
                        "tail": { "type": "integer", "minimum": 1, "maximum": 500 }
                    },
                    "required": ["platform", "device_id"],
                    "additionalProperties": false
                }),
            },
        ]
    }

    /// Procesa una línea JSON-RPC 2.0 y devuelve la línea de respuesta serializada (si no es notificación).
    pub async fn handle_line(&self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(req) => req,
            Err(err) => {
                let resp = JsonRpcResponse::err(Value::Null, -32700, format!("Parse error: {err}"));
                return serde_json::to_string(&resp).ok();
            }
        };
        let resp = self.handle_request(req).await?;
        serde_json::to_string(&resp).ok()
    }

    /// Despacha una solicitud JSON-RPC 2.0 ya deserializada.
    pub async fn handle_request(&self, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
        let id = req.id.clone();
        match req.method.as_str() {
            "notifications/initialized" | "notifications/cancelled" => None,
            "initialize" => {
                let id = id.unwrap_or(Value::Null);
                Some(JsonRpcResponse::ok(
                    id,
                    json!({
                        "protocolVersion": "2024-11-05",
                        "capabilities": {
                            "tools": {}
                        },
                        "serverInfo": {
                            "name": "forja-ade",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }),
                ))
            }
            "ping" => Some(JsonRpcResponse::ok(id.unwrap_or(Value::Null), json!({}))),
            "tools/list" => Some(JsonRpcResponse::ok(
                id.unwrap_or(Value::Null),
                json!({ "tools": self.tool_definitions() }),
            )),
            "tools/call" => {
                let id = id.unwrap_or(Value::Null);
                let params = req.params.unwrap_or(Value::Null);
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(JsonRpcResponse::err(id, -32602, "Falta el campo 'name' en tools/call"));
                };
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let call_result = self.call_tool(name, args).await;
                match serde_json::to_value(call_result) {
                    Ok(val) => Some(JsonRpcResponse::ok(id, val)),
                    Err(err) => Some(JsonRpcResponse::err(id, -32603, err.to_string())),
                }
            }
            other => id.map(|req_id| {
                JsonRpcResponse::err(req_id, -32601, format!("Method not found: {other}"))
            }),
        }
    }

    async fn call_tool(&self, name: &str, args: Value) -> McpToolCallResult {
        let outcome = match name {
            "get_workspace_info" => self.tool_get_workspace_info(),
            "list_files" => self.tool_list_files(&args),
            "read_file" => self.tool_read_file(&args),
            "list_processes" => self.tool_list_processes(),
            "get_process_logs" => self.tool_get_process_logs(&args),
            "open_file_tab" => self.tool_open_file_tab(&args),
            "http_request" => self.tool_http_request(&args).await,
            "cdp_status" => self.tool_cdp_status(),
            "cdp_console_logs" => self.tool_cdp_console_logs(&args),
            "cdp_network_requests" => self.tool_cdp_network_requests(&args),
            "git_status" => self.tool_git_status(),
            "git_diff" => self.tool_git_diff(&args),
            "docker_list" => self.tool_docker_list(),
            "docker_logs" => self.tool_docker_logs(&args),
            "db_list_tables" => self.tool_db_list_tables(&args).await,
            "db_query" => self.tool_db_query(&args).await,
            "mobile_list_devices" => self.tool_mobile_list_devices(),
            "mobile_logs" => self.tool_mobile_logs(&args),
            _ => Err(anyhow::anyhow!("Herramienta desconocida: {name}")),
        };
        match outcome {
            Ok(value) => {
                let pretty = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
                McpToolCallResult::text(pretty)
            }
            Err(err) => McpToolCallResult::error(err.to_string()),
        }
    }

    fn tool_get_workspace_info(&self) -> anyhow::Result<Value> {
        let layout = self
            .backend
            .layout
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex layout envenenado"))?;
        let main_cells = layout
            .main_window
            .columns
            .iter()
            .map(|c| c.cells.len())
            .sum::<usize>();
        let main_tabs = layout
            .main_window
            .columns
            .iter()
            .flat_map(|c| &c.cells)
            .map(|cell| cell.tabs.len())
            .sum::<usize>();
        let processes = self.backend.orchestrator.snapshot();
        Ok(json!({
            "workspace_id": self.backend.workspace_id,
            "workspace_name": self.backend.workspace_name,
            "workspace_root": self.backend.workspace_root,
            "layout_revision": self.backend.layout_revision.load(Ordering::Relaxed),
            "main_window_columns": layout.main_window.columns.len(),
            "main_window_cells": main_cells,
            "main_window_tabs": main_tabs,
            "detached_windows": layout.detached_windows.len(),
            "process_count": processes.len(),
        }))
    }

    fn tool_list_files(&self, args: &Value) -> anyhow::Result<Value> {
        let raw_path = args.get("path").and_then(Value::as_str).unwrap_or(".");
        let dir_path = self.backend.resolve_safe_path(raw_path)?;
        if !dir_path.is_dir() {
            anyhow::bail!("la ruta no es un directorio: {raw_path}");
        }
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&dir_path)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            entries.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "is_dir": meta.is_dir(),
                "size": if meta.is_file() { meta.len() } else { 0 },
            }));
        }
        entries.sort_by(|a, b| {
            let a_dir = a.get("is_dir").and_then(Value::as_bool).unwrap_or(false);
            let b_dir = b.get("is_dir").and_then(Value::as_bool).unwrap_or(false);
            b_dir.cmp(&a_dir).then_with(|| {
                let a_name = a.get("name").and_then(Value::as_str).unwrap_or("");
                let b_name = b.get("name").and_then(Value::as_str).unwrap_or("");
                a_name.cmp(b_name)
            })
        });
        Ok(json!({
            "path": self.backend.relative_display(&dir_path),
            "entries": entries,
        }))
    }

    fn tool_read_file(&self, args: &Value) -> anyhow::Result<Value> {
        let raw_path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'path'"))?;
        let file_path = self.backend.resolve_safe_path(raw_path)?;
        if !file_path.is_file() {
            anyhow::bail!("la ruta no es un archivo regular: {raw_path}");
        }
        let content = std::fs::read_to_string(&file_path)
            .with_context(|| format!("no se pudo leer archivo UTF-8: {raw_path}"))?;
        let all_lines: Vec<&str> = content.lines().collect();
        let total_lines = all_lines.len();
        let start = args
            .get("start_line")
            .and_then(Value::as_u64)
            .map(|n| n.max(1) as usize)
            .unwrap_or(1);
        let requested_end = args
            .get("end_line")
            .and_then(Value::as_u64)
            .map(|n| n.max(start as u64) as usize)
            .unwrap_or_else(|| start.saturating_add(MAX_READ_LINES - 1));
        let end = requested_end.min(start.saturating_add(MAX_READ_LINES - 1)).min(total_lines);

        let slice = if total_lines == 0 || start > total_lines {
            String::new()
        } else {
            all_lines[(start - 1)..end].join("\n")
        };

        Ok(json!({
            "path": self.backend.relative_display(&file_path),
            "total_lines": total_lines,
            "start_line": start,
            "end_line": end,
            "content": slice,
        }))
    }

    fn tool_list_processes(&self) -> anyhow::Result<Value> {
        let list: Vec<Value> = self
            .backend
            .orchestrator
            .snapshot()
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "command": p.command,
                    "auto_start": p.auto_start,
                    "dynamic_port": p.dynamic_port,
                    "depends_on": p.depends_on,
                    "status": p.status,
                    "log_lines": p.logs.len(),
                })
            })
            .collect();
        Ok(json!({ "processes": list }))
    }

    fn tool_get_process_logs(&self, args: &Value) -> anyhow::Result<Value> {
        let process_id = args
            .get("process_id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'process_id'"))?;
        let tail = args
            .get("tail")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 1000) as usize)
            .unwrap_or(DEFAULT_LOG_TAIL);
        let snapshot = self
            .backend
            .orchestrator
            .snapshot()
            .into_iter()
            .find(|p| p.id == process_id)
            .ok_or_else(|| anyhow::anyhow!("proceso no encontrado: {process_id}"))?;
        let start = snapshot.logs.len().saturating_sub(tail);
        Ok(json!({
            "process_id": snapshot.id,
            "status": snapshot.status,
            "lines": &snapshot.logs[start..],
        }))
    }

    fn tool_open_file_tab(&self, args: &Value) -> anyhow::Result<Value> {
        let raw_path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'path'"))?;
        let file_path = self.backend.resolve_safe_path(raw_path)?;
        if !file_path.is_file() {
            anyhow::bail!("la ruta no es un archivo regular: {raw_path}");
        }
        let rel = self.backend.relative_display(&file_path);
        let is_markdown = file_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown"));
        let mut layout = self
            .backend
            .layout
            .lock()
            .map_err(|_| anyhow::anyhow!("mutex layout envenenado"))?;
        let target_cell = layout
            .main_window
            .columns
            .first()
            .and_then(|col| col.cells.first())
            .map(|cell| cell.id)
            .ok_or_else(|| anyhow::anyhow!("la ventana principal no tiene celdas disponibles"))?;
        let opened_cell = if is_markdown {
            let (cell_id, _) =
                layout.open_file_in_markdown_editor(rel.clone(), None, target_cell)?;
            cell_id
        } else {
            let (cell_id, _) =
                layout.open_file_in_code_editor(rel.clone(), Some(1), None, target_cell)?;
            cell_id
        };
        let rev = self
            .backend
            .layout_revision
            .fetch_add(1, Ordering::Relaxed)
            + 1;
        Ok(json!({
            "opened_path": rel,
            "cell_id": opened_cell,
            "layout_revision": rev,
        }))
    }

    async fn tool_http_request(&self, args: &Value) -> anyhow::Result<Value> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'url'"))?;
        let method = args
            .get("method")
            .and_then(Value::as_str)
            .map(HttpMethod::from_str_lossy)
            .unwrap_or(HttpMethod::Get);
        let headers = args
            .get("headers")
            .and_then(Value::as_object)
            .map(|obj| {
                obj.iter()
                    .map(|(k, v)| {
                        let val_str = v
                            .as_str()
                            .map(ToString::to_string)
                            .unwrap_or_else(|| v.to_string());
                        RestHeader {
                            key: k.clone(),
                            value: val_str,
                            enabled: true,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let body = args
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let spec = RestRequestSpec {
            id: "mcp-http".into(),
            group_id: None,
            name: "MCP HTTP Request".into(),
            method,
            url: url.to_string(),
            headers,
            body_kind: RestBodyKind::Json,
            body,
            form_fields: Vec::new(),
            binary_file_path: None,
        };
        let resp = execute_rest_request(&spec, &HashMap::new()).await?;
        Ok(json!({
            "status": resp.status,
            "status_text": resp.status_text,
            "elapsed_ms": resp.elapsed_ms,
            "size_bytes": resp.size_bytes,
            "headers": resp.headers,
            "body": resp.body,
        }))
    }

    fn tool_cdp_status(&self) -> anyhow::Result<Value> {
        let snap = self.backend.cdp.snapshot();
        Ok(json!({
            "connected": snap.connected,
            "debug_port": snap.debug_port,
            "target_url": snap.target_url,
            "target_title": snap.target_title,
            "console_count": snap.console_logs.len(),
            "network_count": snap.network_entries.len(),
            "last_eval_output": snap.last_eval_output,
            "last_error": snap.last_error,
        }))
    }

    fn tool_cdp_console_logs(&self, args: &Value) -> anyhow::Result<Value> {
        let tail = args
            .get("tail")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 500) as usize)
            .unwrap_or(DEFAULT_LOG_TAIL);
        let snap = self.backend.cdp.snapshot();
        let start = snap.console_logs.len().saturating_sub(tail);
        Ok(json!({
            "connected": snap.connected,
            "entries": &snap.console_logs[start..],
        }))
    }

    fn tool_cdp_network_requests(&self, args: &Value) -> anyhow::Result<Value> {
        let tail = args
            .get("tail")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 500) as usize)
            .unwrap_or(DEFAULT_LOG_TAIL);
        let snap = self.backend.cdp.snapshot();
        let start = snap.network_entries.len().saturating_sub(tail);
        Ok(json!({
            "connected": snap.connected,
            "entries": &snap.network_entries[start..],
        }))
    }

    fn tool_git_status(&self) -> anyhow::Result<Value> {
        let snap = inspect_repo(&self.backend.workspace_root, 15)?;
        Ok(serde_json::to_value(snap)?)
    }

    fn tool_git_diff(&self, args: &Value) -> anyhow::Result<Value> {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'path'"))?;
        let staged = args
            .get("staged")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let diff = file_diff(&self.backend.workspace_root, path, staged)?;
        Ok(json!({
            "path": path,
            "staged": staged,
            "diff": diff,
        }))
    }

    fn tool_docker_list(&self) -> anyhow::Result<Value> {
        Ok(serde_json::to_value(inspect_docker())?)
    }

    fn tool_docker_logs(&self, args: &Value) -> anyhow::Result<Value> {
        let container_id = args
            .get("container_id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'container_id'"))?;
        let tail = args
            .get("tail")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 1000) as usize)
            .unwrap_or(100);
        let logs = container_logs(container_id, tail)?;
        Ok(json!({
            "container_id": container_id,
            "logs": logs,
        }))
    }

    async fn tool_db_list_tables(&self, args: &Value) -> anyhow::Result<Value> {
        let raw = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'path'"))?;
        let path = self.backend.resolve_safe_path(raw)?;
        let tables = list_tables(&path).await?;
        Ok(json!({
            "path": self.backend.relative_display(&path),
            "tables": tables,
        }))
    }

    async fn tool_db_query(&self, args: &Value) -> anyhow::Result<Value> {
        let raw = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'path'"))?;
        let sql = args
            .get("sql")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'sql'"))?;
        let max_rows = args
            .get("max_rows")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 1000) as usize)
            .unwrap_or(200);
        let path = self.backend.resolve_safe_path(raw)?;
        let result = run_query(&path, sql, true, max_rows).await?;
        Ok(serde_json::to_value(result)?)
    }

    fn tool_mobile_list_devices(&self) -> anyhow::Result<Value> {
        Ok(serde_json::to_value(inspect_mobile_devices())?)
    }

    fn tool_mobile_logs(&self, args: &Value) -> anyhow::Result<Value> {
        let platform_raw = args
            .get("platform")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'platform'"))?;
        let device_id = args
            .get("device_id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("falta parámetro requerido 'device_id'"))?;
        let tail = args
            .get("tail")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 500) as usize)
            .unwrap_or(80);
        let platform = MobilePlatform::from_str_lossy(platform_raw);
        let logs = capture_device_logs(platform, device_id, tail)?;
        Ok(json!({
            "platform": platform.as_str(),
            "device_id": device_id,
            "logs": logs,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_core::PortAllocator;
    use tempfile::tempdir;

    fn test_server(root: &Path) -> McpServer {
        let layout = WorkspaceLayout::default_for_workspace(
            "Forja Test",
            root.to_string_lossy().into_owned(),
        );
        let orchestrator = Arc::new(ProcessOrchestrator::empty(
            root.to_path_buf(),
            Arc::new(PortAllocator::default()),
        ));
        orchestrator
            .add_process(
                forja_core::config::ProcessConfig {
                    id: "dev-heartbeat".into(),
                    repository: None,
                    command: "echo ok".into(),
                    auto_start: false,
                    dynamic_port: false,
                    depends_on: vec![],
                },
                root.to_path_buf(),
            )
            .unwrap();
        let backend = Arc::new(ForjaWorkspaceBackend {
            workspace_id: "default".into(),
            workspace_name: "Forja Test".into(),
            workspace_root: root.to_path_buf(),
            layout: Arc::new(Mutex::new(layout)),
            layout_revision: Arc::new(AtomicU64::new(1)),
            orchestrator,
            cdp: Arc::new(CdpController::new(9222)),
        });
        McpServer::new(backend)
    }

    #[tokio::test]
    async fn initialize_ping_and_tools_list_succeed() {
        let dir = tempdir().unwrap();
        let server = test_server(dir.path());

        let init = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(1)),
                method: "initialize".into(),
                params: None,
            })
            .await
            .unwrap();
        assert_eq!(init.result.as_ref().unwrap()["protocolVersion"], "2024-11-05");

        let ping = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(2)),
                method: "ping".into(),
                params: None,
            })
            .await
            .unwrap();
        assert!(ping.error.is_none());

        let list = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(3)),
                method: "tools/list".into(),
                params: None,
            })
            .await
            .unwrap();
        let tools = list.result.unwrap()["tools"].as_array().unwrap().clone();
        assert_eq!(tools.len(), 18);
    }

    #[tokio::test]
    async fn db_query_tool_reads_sqlite_and_rejects_writes() {
        use sqlx::ConnectOptions;
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("app.db");
        let mut conn = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::query("CREATE TABLE t (id INTEGER, name TEXT)")
            .execute(&mut conn)
            .await
            .unwrap();
        sqlx::query("INSERT INTO t VALUES (1, 'uno')")
            .execute(&mut conn)
            .await
            .unwrap();
        drop(conn);

        let server = test_server(dir.path());
        let call = |sql: &'static str, id: u64| JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(id)),
            method: "tools/call".into(),
            params: Some(json!({
                "name": "db_query",
                "arguments": { "path": "app.db", "sql": sql }
            })),
        };

        let ok = server.handle_request(call("SELECT name FROM t", 1)).await.unwrap();
        let text = ok.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("uno"));

        let blocked = server
            .handle_request(call("DELETE FROM t", 2))
            .await
            .unwrap();
        assert_eq!(blocked.result.unwrap()["isError"], true);
    }

    #[tokio::test]
    async fn file_tools_read_list_and_reject_traversal() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("hello.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        let server = test_server(dir.path());

        let list_resp = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(1)),
                method: "tools/call".into(),
                params: Some(json!({ "name": "list_files", "arguments": { "path": "." } })),
            })
            .await
            .unwrap();
        let text = list_resp.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("hello.rs"));

        let read_resp = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(2)),
                method: "tools/call".into(),
                params: Some(json!({
                    "name": "read_file",
                    "arguments": { "path": "hello.rs", "start_line": 2, "end_line": 2 }
                })),
            })
            .await
            .unwrap();
        let read_text = read_resp.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(read_text.contains("println!"));

        let traversal_resp = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(3)),
                method: "tools/call".into(),
                params: Some(json!({ "name": "read_file", "arguments": { "path": "../etc/passwd" } })),
            })
            .await
            .unwrap();
        assert_eq!(traversal_resp.result.unwrap()["isError"], true);
    }

    #[tokio::test]
    async fn workspace_process_and_open_tab_tools_work() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "# Demo\n").unwrap();
        let server = test_server(dir.path());

        let info_resp = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(1)),
                method: "tools/call".into(),
                params: Some(json!({ "name": "get_workspace_info", "arguments": {} })),
            })
            .await
            .unwrap();
        assert!(info_resp.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Forja Test"));

        let proc_resp = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(2)),
                method: "tools/call".into(),
                params: Some(json!({ "name": "list_processes", "arguments": {} })),
            })
            .await
            .unwrap();
        assert!(proc_resp.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("dev-heartbeat"));

        let open_resp = server
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(3)),
                method: "tools/call".into(),
                params: Some(json!({
                    "name": "open_file_tab",
                    "arguments": { "path": "README.md" }
                })),
            })
            .await
            .unwrap();
        assert!(open_resp.result.unwrap()["isError"].is_null());
        assert_eq!(server.backend().layout_revision.load(Ordering::Relaxed), 2);
        let guard = server.backend().layout.lock().unwrap();
        let tabs = &guard.main_window.columns[0].cells[0].tabs;
        assert!(tabs.iter().any(|t| {
            t.markdown_editor_files()
                .is_some_and(|(_, files, _, _)| files.iter().any(|f| f == "README.md"))
        }));
    }
}
