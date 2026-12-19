use reqwest::Method;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Métodos HTTP soportados por el cliente REST nativo de Forja ADE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
}

impl HttpMethod {
    pub const ALL: [HttpMethod; 6] = [
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Head,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "PATCH" => Self::Patch,
            "DELETE" => Self::Delete,
            "HEAD" => Self::Head,
            _ => Self::Get,
        }
    }

    fn to_reqwest(self) -> Method {
        match self {
            Self::Get => Method::GET,
            Self::Post => Method::POST,
            Self::Put => Method::PUT,
            Self::Patch => Method::PATCH,
            Self::Delete => Method::DELETE,
            Self::Head => Method::HEAD,
        }
    }
}

/// Lista de cabeceras HTTP comunes para el selector del cliente REST.
pub const COMMON_HTTP_HEADERS: &[&str] = &[
    "Accept",
    "Accept-Language",
    "Authorization",
    "Cache-Control",
    "Content-Type",
    "Cookie",
    "If-None-Match",
    "Origin",
    "Referer",
    "User-Agent",
    "X-API-Key",
    "X-Idempotency-Key",
    "X-Request-Id",
];

fn default_header_enabled() -> bool {
    true
}

/// Cabecera HTTP individual con estado de activación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestHeader {
    pub key: String,
    pub value: String,
    #[serde(default = "default_header_enabled")]
    pub enabled: bool,
}

/// Metadatos de origen OpenAPI para un grupo importado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestOpenApiSource {
    pub url: String,
    #[serde(default)]
    pub sync: bool,
}

/// Grupo lógico para organizar peticiones REST en el árbol del cliente (soporta subgrupos mediante `parent_id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestGroup {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openapi: Option<RestOpenApiSource>,
}

/// Resultado de importar una especificación OpenAPI/Swagger JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenApiImportResult {
    pub root_group_id: String,
    pub groups: Vec<RestGroup>,
    pub requests: Vec<RestRequestSpec>,
}

/// Tipo de cuerpo soportado por el cliente REST nativo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestBodyKind {
    #[default]
    Json,
    FormUrlEncoded,
    MultipartFormData,
    PlainText,
    Xml,
    Binary,
}

impl RestBodyKind {
    pub const ALL: [RestBodyKind; 6] = [
        RestBodyKind::Json,
        RestBodyKind::FormUrlEncoded,
        RestBodyKind::MultipartFormData,
        RestBodyKind::PlainText,
        RestBodyKind::Xml,
        RestBodyKind::Binary,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::FormUrlEncoded => "form_urlencoded",
            Self::MultipartFormData => "multipart_form_data",
            Self::PlainText => "plain_text",
            Self::Xml => "xml",
            Self::Binary => "binary",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "form_urlencoded" | "form-urlencoded" | "x-www-form-urlencoded" => Self::FormUrlEncoded,
            "multipart_form_data" | "multipart-form-data" | "multipart" => Self::MultipartFormData,
            "plain_text" | "text" | "plain" => Self::PlainText,
            "xml" => Self::Xml,
            "binary" => Self::Binary,
            _ => Self::Json,
        }
    }

    pub fn label(self, is_es: bool) -> &'static str {
        match (self, is_es) {
            (Self::Json, _) => "JSON",
            (Self::FormUrlEncoded, _) => "Form URL Encoded",
            (Self::MultipartFormData, _) => "Multipart Form Data",
            (Self::PlainText, true) => "Texto plano",
            (Self::PlainText, false) => "Plain Text",
            (Self::Xml, _) => "XML",
            (Self::Binary, true) => "Binario",
            (Self::Binary, false) => "Binary",
        }
    }
}

/// Campo individual de un cuerpo `form-urlencoded` o `multipart/form-data`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestFormField {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub is_file: bool,
    #[serde(default = "default_header_enabled")]
    pub enabled: bool,
}

/// Especificación de una petición REST guardada o en edición.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestRequestSpec {
    pub id: String,
    #[serde(default)]
    pub group_id: Option<String>,
    pub name: String,
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<RestHeader>,
    #[serde(default)]
    pub body_kind: RestBodyKind,
    pub body: String,
    #[serde(default)]
    pub form_fields: Vec<RestFormField>,
    #[serde(default)]
    pub binary_file_path: Option<String>,
}

/// Respuesta HTTP capturada por `execute_rest_request`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestResponse {
    pub status: u16,
    pub status_text: String,
    pub elapsed_ms: u64,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub size_bytes: usize,
}

/// Sustituye ocurrencias `{{clave}}` y `{clave}` usando el mapa de variables `vars`.
pub fn interpolate_vars(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars {
        let double_pattern = format!("{{{{{k}}}}}");
        out = out.replace(&double_pattern, v);
        let single_pattern = format!("{{{k}}}");
        out = out.replace(&single_pattern, v);
    }
    out
}

/// Parsea líneas `Key: Value` ignorando líneas vacías o sin separador `:`.
pub fn parse_headers_text(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (k, v) = trimmed.split_once(':')?;
            let key = k.trim();
            if key.is_empty() {
                return None;
            }
            Some((key.to_string(), v.trim().to_string()))
        })
        .collect()
}

/// Formatea cabeceras como líneas `Key: Value`.
pub fn format_headers_text(headers: &[(String, String)]) -> String {
    headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formatea una cadena JSON con sangría de 2 espacios.
pub fn format_json_body(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&val).map_err(|e| e.to_string())
}

/// Formatea XML básico indentando etiquetas con sangría de 2 espacios.
pub fn format_xml_body(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let mut indent: usize = 0;
    let mut chars = trimmed.chars().peekable();
    let mut buf = String::new();

    let flush_text = |text: &mut String, out: &mut String, indent: usize| {
        let t = text.trim();
        if !t.is_empty() {
            for _ in 0..indent {
                out.push_str("  ");
            }
            out.push_str(t);
            out.push('\n');
        }
        text.clear();
    };

    while let Some(c) = chars.next() {
        if c == '<' {
            flush_text(&mut buf, &mut out, indent);
            let mut tag = String::from("<");
            while let Some(tc) = chars.next() {
                tag.push(tc);
                if tc == '>' {
                    break;
                }
            }
            let is_closing = tag.starts_with("</");
            let is_self_closing = tag.ends_with("/>");
            let is_decl_or_comment = tag.starts_with("<?") || tag.starts_with("<!");
            if is_closing {
                indent = indent.saturating_sub(1);
            }
            for _ in 0..indent {
                out.push_str("  ");
            }
            out.push_str(&tag);
            out.push('\n');
            if !is_closing && !is_self_closing && !is_decl_or_comment {
                indent += 1;
            }
        } else {
            buf.push(c);
        }
    }
    flush_text(&mut buf, &mut out, indent);
    out.trim_end().to_string()
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Codifica campos habilitados como `application/x-www-form-urlencoded`.
pub fn encode_form_urlencoded(
    fields: &[RestFormField],
    env_vars: &HashMap<String, String>,
) -> String {
    fields
        .iter()
        .filter(|f| f.enabled && !f.key.trim().is_empty())
        .map(|f| {
            let k = interpolate_vars(f.key.trim(), env_vars);
            let v = interpolate_vars(&f.value, env_vars);
            format!(
                "{}={}",
                percent_encode_component(&k),
                percent_encode_component(&v)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Construye el cuerpo `multipart/form-data` y devuelve `(content_type, bytes)`.
pub async fn build_multipart_body(
    fields: &[RestFormField],
    env_vars: &HashMap<String, String>,
) -> anyhow::Result<(String, Vec<u8>)> {
    let boundary = format!("----ForjaBoundary{}", uuid::Uuid::new_v4().simple());
    let mut body: Vec<u8> = Vec::new();
    for field in fields {
        if !field.enabled {
            continue;
        }
        let key = interpolate_vars(field.key.trim(), env_vars);
        if key.is_empty() {
            continue;
        }
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        if field.is_file {
            let path_str = field.value.trim();
            if path_str.is_empty() {
                continue;
            }
            let path = std::path::Path::new(path_str);
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file.bin");
            let bytes = tokio::fs::read(path).await?;
            body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{key}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(&bytes);
            body.extend_from_slice(b"\r\n");
        } else {
            let val = interpolate_vars(&field.value, env_vars);
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{key}\"\r\n\r\n{val}\r\n")
                    .as_bytes(),
            );
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), body))
}

/// Ejecuta una petición HTTP/REST asíncrona con interpolación de variables y pretty-print JSON.
pub async fn execute_rest_request(
    spec: &RestRequestSpec,
    env_vars: &HashMap<String, String>,
) -> anyhow::Result<RestResponse> {
    let url = interpolate_vars(spec.url.trim(), env_vars);

    let mut header_map = HeaderMap::new();
    let mut has_content_type = false;
    for header in &spec.headers {
        if !header.enabled {
            continue;
        }
        let key_trimmed = header.key.trim();
        if key_trimmed.is_empty() {
            continue;
        }
        if key_trimmed.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        }
        let val_interp = interpolate_vars(&header.value, env_vars);
        let name = HeaderName::from_bytes(key_trimmed.as_bytes())?;
        let val = HeaderValue::from_str(val_interp.trim())?;
        header_map.insert(name, val);
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;

    let mut req = client.request(spec.method.to_reqwest(), &url);
    if !matches!(spec.method, HttpMethod::Get | HttpMethod::Head) {
        match spec.body_kind {
            RestBodyKind::Json => {
                let body_text = interpolate_vars(&spec.body, env_vars);
                if !body_text.trim().is_empty() {
                    if !has_content_type {
                        header_map.insert(
                            HeaderName::from_static("content-type"),
                            HeaderValue::from_static("application/json"),
                        );
                    }
                    req = req.body(body_text);
                }
            }
            RestBodyKind::Xml => {
                let body_text = interpolate_vars(&spec.body, env_vars);
                if !body_text.trim().is_empty() {
                    if !has_content_type {
                        header_map.insert(
                            HeaderName::from_static("content-type"),
                            HeaderValue::from_static("application/xml"),
                        );
                    }
                    req = req.body(body_text);
                }
            }
            RestBodyKind::PlainText => {
                let body_text = interpolate_vars(&spec.body, env_vars);
                if !body_text.trim().is_empty() {
                    if !has_content_type {
                        header_map.insert(
                            HeaderName::from_static("content-type"),
                            HeaderValue::from_static("text/plain"),
                        );
                    }
                    req = req.body(body_text);
                }
            }
            RestBodyKind::FormUrlEncoded => {
                let encoded = encode_form_urlencoded(&spec.form_fields, env_vars);
                if !encoded.is_empty() {
                    if !has_content_type {
                        header_map.insert(
                            HeaderName::from_static("content-type"),
                            HeaderValue::from_static("application/x-www-form-urlencoded"),
                        );
                    }
                    req = req.body(encoded);
                }
            }
            RestBodyKind::MultipartFormData => {
                let (ct, bytes) = build_multipart_body(&spec.form_fields, env_vars).await?;
                header_map.insert(
                    HeaderName::from_static("content-type"),
                    HeaderValue::from_str(&ct)?,
                );
                req = req.body(bytes);
            }
            RestBodyKind::Binary => {
                if let Some(ref path_str) = spec.binary_file_path
                    && !path_str.trim().is_empty()
                {
                    let bytes = tokio::fs::read(path_str.trim()).await?;
                    if !has_content_type {
                        header_map.insert(
                            HeaderName::from_static("content-type"),
                            HeaderValue::from_static("application/octet-stream"),
                        );
                    }
                    req = req.body(bytes);
                }
            }
        }
    }
    req = req.headers(header_map);

    let started = Instant::now();
    let resp = req.send().await?;
    let status = resp.status();
    let status_code = status.as_u16();
    let status_text = status.canonical_reason().unwrap_or("").to_string();
    let resp_headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    let raw_bytes = resp.bytes().await?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let size_bytes = raw_bytes.len();
    let raw_text = String::from_utf8_lossy(&raw_bytes).into_owned();
    let body = match serde_json::from_str::<serde_json::Value>(&raw_text) {
        Ok(json_val) => serde_json::to_string_pretty(&json_val).unwrap_or(raw_text),
        Err(_) => raw_text,
    };

    Ok(RestResponse {
        status: status_code,
        status_text,
        elapsed_ms,
        headers: resp_headers,
        body,
        size_bytes,
    })
}

fn origin_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let scheme_end = trimmed.find("://")?;
    let after_scheme = &trimmed[scheme_end + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() {
        return None;
    }
    Some(format!("{}://{authority}", &trimmed[..scheme_end]))
}

fn resolve_openapi_base_url(doc: &serde_json::Value, source_url: Option<&str>) -> String {
    let source_origin = source_url.and_then(origin_from_url);
    if let Some(server_url) = doc
        .get("servers")
        .and_then(|s| s.as_array())
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("url"))
        .and_then(|u| u.as_str())
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        if server_url.starts_with("http://") || server_url.starts_with("https://") {
            return server_url.trim_end_matches('/').to_string();
        }
        if let Some(origin) = source_origin {
            let rel = if server_url.starts_with('/') {
                server_url.to_string()
            } else {
                format!("/{server_url}")
            };
            return format!("{origin}{}", rel.trim_end_matches('/'));
        }
        return server_url.trim_end_matches('/').to_string();
    }

    // Swagger 2.0 fallback: schemes + host + basePath
    if let Some(host) = doc
        .get("host")
        .and_then(|h| h.as_str())
        .map(str::trim)
        .filter(|h| !h.is_empty())
    {
        let scheme = doc
            .get("schemes")
            .and_then(|s| s.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .unwrap_or("http");
        let base_path = doc
            .get("basePath")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .trim_end_matches('/');
        return format!("{scheme}://{host}{base_path}");
    }

    source_origin.unwrap_or_default()
}

fn resolve_schema_ref<'a>(
    doc: &'a serde_json::Value,
    schema: &'a serde_json::Value,
    depth: usize,
) -> &'a serde_json::Value {
    if depth >= 4 {
        return schema;
    }
    let Some(ref_path) = schema.get("$ref").and_then(|r| r.as_str()) else {
        return schema;
    };
    let pointer = if let Some(stripped) = ref_path.strip_prefix('#') {
        stripped
    } else {
        return schema;
    };
    doc.pointer(pointer)
        .map(|target| resolve_schema_ref(doc, target, depth + 1))
        .unwrap_or(schema)
}

fn example_from_schema(
    doc: &serde_json::Value,
    schema: &serde_json::Value,
    depth: usize,
) -> serde_json::Value {
    if depth >= 4 {
        return serde_json::Value::Object(serde_json::Map::new());
    }
    let resolved = resolve_schema_ref(doc, schema, depth);
    if let Some(ex) = resolved.get("example") {
        return ex.clone();
    }
    if let Some(default_val) = resolved.get("default") {
        return default_val.clone();
    }
    if let Some(first_enum) = resolved
        .get("enum")
        .and_then(|e| e.as_array())
        .and_then(|arr| arr.first())
    {
        return first_enum.clone();
    }
    let schema_type = resolved.get("type").and_then(|t| t.as_str()).unwrap_or("");
    match schema_type {
        "string" => serde_json::Value::String(String::new()),
        "integer" | "number" => serde_json::json!(0),
        "boolean" => serde_json::Value::Bool(false),
        "array" => {
            if let Some(items) = resolved.get("items") {
                serde_json::Value::Array(vec![example_from_schema(doc, items, depth + 1)])
            } else {
                serde_json::Value::Array(Vec::new())
            }
        }
        _ => {
            if let Some(props) = resolved.get("properties").and_then(|p| p.as_object()) {
                let mut map = serde_json::Map::new();
                for (k, v) in props {
                    map.insert(k.clone(), example_from_schema(doc, v, depth + 1));
                }
                serde_json::Value::Object(map)
            } else {
                serde_json::Value::Object(serde_json::Map::new())
            }
        }
    }
}

/// Parsea una especificación OpenAPI 3.x o Swagger 2.0 JSON y genera un grupo raíz (`info.title`),
/// subgrupos por `tag` y las consultas correspondientes.
pub fn parse_openapi_json(
    raw_json: &str,
    source_url: Option<&str>,
) -> anyhow::Result<OpenApiImportResult> {
    let doc: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| anyhow::anyhow!("Invalid OpenAPI JSON: {e}"))?;

    let root_title = doc
        .get("info")
        .and_then(|i| i.get("title"))
        .and_then(|t| t.as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or("OpenAPI")
        .to_string();
    let root_group_id = uuid::Uuid::new_v4().to_string();
    let base_url = resolve_openapi_base_url(&doc, source_url);

    let mut tag_order: Vec<String> = Vec::new();
    if let Some(tags_arr) = doc.get("tags").and_then(|t| t.as_array()) {
        for tag_item in tags_arr {
            if let Some(name) = tag_item
                .get("name")
                .and_then(|n| n.as_str())
                .map(str::trim)
                .filter(|n| !n.is_empty())
                && !tag_order.iter().any(|t| t == name)
            {
                tag_order.push(name.to_string());
            }
        }
    }

    let mut tag_group_ids: HashMap<String, String> = HashMap::new();
    let mut requests: Vec<RestRequestSpec> = Vec::new();

    if let Some(paths_obj) = doc.get("paths").and_then(|p| p.as_object()) {
        for (path, path_item) in paths_obj {
            let Some(item_obj) = path_item.as_object() else {
                continue;
            };
            let full_url = if base_url.is_empty() {
                path.clone()
            } else if path.starts_with('/') {
                format!("{base_url}{path}")
            } else {
                format!("{base_url}/{path}")
            };

            for method_key in ["get", "post", "put", "patch", "delete", "head"] {
                let Some(op) = item_obj.get(method_key).and_then(|v| v.as_object()) else {
                    continue;
                };
                let method = HttpMethod::from_str_lossy(method_key);
                let name = op
                    .get("summary")
                    .and_then(|s| s.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        op.get("operationId")
                            .and_then(|s| s.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or(path.as_str())
                    .to_string();

                let tag_opt = op
                    .get("tags")
                    .and_then(|t| t.as_array())
                    .and_then(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str())
                            .map(str::trim)
                            .find(|s| !s.is_empty())
                    })
                    .map(ToString::to_string);

                let group_id = if let Some(tag_name) = tag_opt {
                    let gid = tag_group_ids
                        .entry(tag_name.clone())
                        .or_insert_with(|| uuid::Uuid::new_v4().to_string())
                        .clone();
                    if !tag_order.iter().any(|t| t == &tag_name) {
                        tag_order.push(tag_name);
                    }
                    Some(gid)
                } else {
                    Some(root_group_id.clone())
                };

                let mut headers: Vec<RestHeader> = Vec::new();
                if let Some(params) = op.get("parameters").and_then(|p| p.as_array()) {
                    for param in params {
                        if param.get("in").and_then(|i| i.as_str()) == Some("header")
                            && let Some(param_name) = param
                                .get("name")
                                .and_then(|n| n.as_str())
                                .map(str::trim)
                                .filter(|n| !n.is_empty())
                        {
                            let enabled = param
                                .get("required")
                                .and_then(|r| r.as_bool())
                                .unwrap_or(false);
                            headers.push(RestHeader {
                                key: param_name.to_string(),
                                value: String::new(),
                                enabled,
                            });
                        }
                    }
                }

                let mut body_kind = RestBodyKind::Json;
                let mut body = String::new();
                let mut form_fields: Vec<RestFormField> = Vec::new();

                if let Some(content) = op
                    .get("requestBody")
                    .and_then(|rb| rb.get("content"))
                    .and_then(|c| c.as_object())
                {
                    if let Some(json_media) = content
                        .get("application/json")
                        .or_else(|| content.iter().find(|(k, _)| k.contains("json")).map(|(_, v)| v))
                    {
                        body_kind = RestBodyKind::Json;
                        if let Some(ex) = json_media.get("example") {
                            body = serde_json::to_string_pretty(ex).unwrap_or_default();
                        } else if let Some(schema) = json_media.get("schema") {
                            let ex = example_from_schema(&doc, schema, 0);
                            body = serde_json::to_string_pretty(&ex).unwrap_or_default();
                        }
                    } else if let Some(form_media) =
                        content.get("application/x-www-form-urlencoded")
                    {
                        body_kind = RestBodyKind::FormUrlEncoded;
                        if let Some(schema) = form_media.get("schema") {
                            let resolved = resolve_schema_ref(&doc, schema, 0);
                            if let Some(props) =
                                resolved.get("properties").and_then(|p| p.as_object())
                            {
                                for (fk, _) in props {
                                    form_fields.push(RestFormField {
                                        key: fk.clone(),
                                        value: String::new(),
                                        is_file: false,
                                        enabled: true,
                                    });
                                }
                            }
                        }
                    } else if let Some(mp_media) = content.get("multipart/form-data") {
                        body_kind = RestBodyKind::MultipartFormData;
                        if let Some(schema) = mp_media.get("schema") {
                            let resolved = resolve_schema_ref(&doc, schema, 0);
                            if let Some(props) =
                                resolved.get("properties").and_then(|p| p.as_object())
                            {
                                for (fk, fv) in props {
                                    let is_file =
                                        fv.get("format").and_then(|f| f.as_str()) == Some("binary");
                                    form_fields.push(RestFormField {
                                        key: fk.clone(),
                                        value: String::new(),
                                        is_file,
                                        enabled: true,
                                    });
                                }
                            }
                        }
                    } else if content.contains_key("application/xml")
                        || content.contains_key("text/xml")
                    {
                        body_kind = RestBodyKind::Xml;
                    } else if content.contains_key("text/plain") {
                        body_kind = RestBodyKind::PlainText;
                    } else if content.contains_key("application/octet-stream") {
                        body_kind = RestBodyKind::Binary;
                    }
                }

                requests.push(RestRequestSpec {
                    id: uuid::Uuid::new_v4().to_string(),
                    group_id,
                    name,
                    method,
                    url: full_url.clone(),
                    headers,
                    body_kind,
                    body,
                    form_fields,
                    binary_file_path: None,
                });
            }
        }
    }

    let mut groups: Vec<RestGroup> = Vec::with_capacity(1 + tag_group_ids.len());
    groups.push(RestGroup {
        id: root_group_id.clone(),
        parent_id: None,
        name: root_title,
        import_source: Some("openapi".into()),
        openapi: source_url
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(|u| RestOpenApiSource {
                url: u.to_string(),
                sync: false,
            }),
    });

    for tag_name in tag_order {
        if let Some(gid) = tag_group_ids.remove(&tag_name) {
            groups.push(RestGroup {
                id: gid,
                parent_id: Some(root_group_id.clone()),
                name: tag_name,
                import_source: None,
                openapi: None,
            });
        }
    }
    let mut remaining_tags: Vec<(String, String)> = tag_group_ids.into_iter().collect();
    remaining_tags.sort_by(|a, b| a.0.cmp(&b.0));
    for (tag_name, gid) in remaining_tags {
        groups.push(RestGroup {
            id: gid,
            parent_id: Some(root_group_id.clone()),
            name: tag_name,
            import_source: None,
            openapi: None,
        });
    }

    Ok(OpenApiImportResult {
        root_group_id,
        groups,
        requests,
    })
}

/// Descarga un documento JSON OpenAPI desde `url` y lo transforma en grupos/subgrupos/consultas.
pub async fn import_openapi_from_url(url: &str, sync: bool) -> anyhow::Result<OpenApiImportResult> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        anyhow::bail!("OpenAPI URL is empty");
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let resp = client.get(trimmed).send().await?;
    let status = resp.status();
    if !status.is_success() {
        anyhow::bail!("HTTP {status} fetching {trimmed}");
    }
    let raw = resp.text().await?;
    let mut result = parse_openapi_json(&raw, Some(trimmed))?;
    if let Some(root) = result.groups.first_mut() {
        root.import_source = Some("openapi".into());
        root.openapi = Some(RestOpenApiSource {
            url: trimmed.to_string(),
            sync,
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn interpolate_vars_and_header_parsing_work() {
        let mut vars = HashMap::new();
        vars.insert("host".into(), "127.0.0.1:4000".into());
        vars.insert("token".into(), "abc123".into());
        vars.insert("access_token".into(), "jwt_xyz".into());

        assert_eq!(
            interpolate_vars("http://{{host}}/api", &vars),
            "http://127.0.0.1:4000/api"
        );
        assert_eq!(
            interpolate_vars("Bearer {access_token}", &vars),
            "Bearer jwt_xyz"
        );
        assert_eq!(
            interpolate_vars(r#"{"token":"{access_token}"}"#, &vars),
            r#"{"token":"jwt_xyz"}"#
        );
        let parsed = parse_headers_text("Accept: application/json\nAuthorization: Bearer {{token}}\n\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], ("Accept".into(), "application/json".into()));
        assert_eq!(
            format_headers_text(&parsed),
            "Accept: application/json\nAuthorization: Bearer {{token}}"
        );
    }

    #[tokio::test]
    async fn execute_rest_request_roundtrip_against_local_tcp_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();

        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let payload = r#"{"ok":true,"service":"forja"}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                let _ = sock.write_all(response.as_bytes()).await;
            }
        });

        let mut vars = HashMap::new();
        vars.insert("base_url".into(), format!("http://{addr}"));
        let spec = RestRequestSpec {
            id: "req-1".into(),
            group_id: None,
            name: "Local POST".into(),
            method: HttpMethod::Post,
            url: "{{base_url}}/test".into(),
            headers: vec![
                RestHeader {
                    key: "Content-Type".into(),
                    value: "application/json".into(),
                    enabled: true,
                },
                RestHeader {
                    key: "X-Disabled".into(),
                    value: "should-not-send".into(),
                    enabled: false,
                },
            ],
            body: r#"{"hello":"world"}"#.into(),
            body_kind: RestBodyKind::Json,
            form_fields: Vec::new(),
            binary_file_path: None,
        };

        let resp = execute_rest_request(&spec, &vars).await.unwrap();
        let raw_req = rx.await.unwrap();
        assert!(!raw_req.to_ascii_lowercase().contains("x-disabled"));
        assert_eq!(resp.status, 200);
        assert!(resp.size_bytes > 0);
        assert!(resp.body.contains("\"service\": \"forja\""));
        assert!(resp.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")));
    }

    #[test]
    fn format_json_xml_and_urlencoded_work() {
        let pretty = format_json_body(r#"{"a":1,"b":true}"#).unwrap();
        assert!(pretty.contains("\n  \"a\": 1"));

        let xml = format_xml_body("<root><item>ok</item><empty/></root>");
        assert!(xml.contains("  <item>"));
        assert!(xml.contains("  <empty/>"));

        let mut vars = HashMap::new();
        vars.insert("user".into(), "juan perez".into());
        let encoded = encode_form_urlencoded(
            &[
                RestFormField {
                    key: "name".into(),
                    value: "{{user}}".into(),
                    is_file: false,
                    enabled: true,
                },
                RestFormField {
                    key: "skip".into(),
                    value: "1".into(),
                    is_file: false,
                    enabled: false,
                },
            ],
            &vars,
        );
        assert_eq!(encoded, "name=juan+perez");
    }

    #[tokio::test]
    async fn build_multipart_body_includes_text_and_file() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"hello-bytes").unwrap();
        let (ct, body) = build_multipart_body(
            &[
                RestFormField {
                    key: "title".into(),
                    value: "doc".into(),
                    is_file: false,
                    enabled: true,
                },
                RestFormField {
                    key: "upload".into(),
                    value: tmp.path().to_string_lossy().into_owned(),
                    is_file: true,
                    enabled: true,
                },
            ],
            &HashMap::new(),
        )
        .await
        .unwrap();
        assert!(ct.starts_with("multipart/form-data; boundary="));
        let as_str = String::from_utf8_lossy(&body);
        assert!(as_str.contains("name=\"title\""));
        assert!(as_str.contains("doc"));
        assert!(as_str.contains("name=\"upload\""));
        assert!(as_str.contains("hello-bytes"));
    }

    #[test]
    fn parse_openapi_json_creates_root_group_tag_subgroups_and_requests() {
        let openapi = r##"{
            "openapi": "3.0.3",
            "info": { "title": "SuperMart API", "version": "1.0.0" },
            "servers": [{ "url": "/api/v1" }],
            "tags": [{ "name": "Applicant" }, { "name": "Applicants" }],
            "components": {
                "schemas": {
                    "RegisterPayload": {
                        "type": "object",
                        "properties": { "email": { "type": "string" } }
                    }
                }
            },
            "paths": {
                "/": {
                    "get": { "summary": "Index" }
                },
                "/applicant/messages": {
                    "get": { "summary": "List My Messages", "tags": ["Applicant"] }
                },
                "/applicants": {
                    "get": { "summary": "List All", "tags": ["Applicants"] },
                    "post": {
                        "summary": "Register",
                        "tags": ["Applicants"],
                        "requestBody": {
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/RegisterPayload" }
                                }
                            }
                        }
                    }
                }
            }
        }"##;

        let imported =
            parse_openapi_json(openapi, Some("http://localhost:10000/openapi.json")).unwrap();
        assert_eq!(imported.groups.len(), 3);
        let root = &imported.groups[0];
        assert_eq!(root.name, "SuperMart API");
        assert!(root.parent_id.is_none());
        assert_eq!(root.import_source.as_deref(), Some("openapi"));
        assert_eq!(
            root.openapi.as_ref().map(|o| (o.url.as_str(), o.sync)),
            Some(("http://localhost:10000/openapi.json", false))
        );
        assert_eq!(imported.groups[1].name, "Applicant");
        assert_eq!(imported.groups[1].parent_id.as_deref(), Some(root.id.as_str()));
        assert_eq!(imported.groups[2].name, "Applicants");
        assert_eq!(imported.groups[2].parent_id.as_deref(), Some(root.id.as_str()));

        let index_req = imported.requests.iter().find(|r| r.name == "Index").unwrap();
        assert_eq!(index_req.group_id.as_deref(), Some(root.id.as_str()));
        assert_eq!(index_req.url, "http://localhost:10000/api/v1/");

        let reg_req = imported.requests.iter().find(|r| r.name == "Register").unwrap();
        assert_eq!(reg_req.method, HttpMethod::Post);
        assert_eq!(reg_req.body_kind, RestBodyKind::Json);
        assert!(reg_req.body.contains("\"email\""));
    }
}
