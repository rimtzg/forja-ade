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

/// Especificación de una petición REST guardada o en edición.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestRequestSpec {
    pub id: String,
    pub name: String,
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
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

/// Sustituye ocurrencias `{{clave}}` usando el mapa de variables `vars`.
pub fn interpolate_vars(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars {
        let pattern = format!("{{{{{k}}}}}");
        out = out.replace(&pattern, v);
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

/// Ejecuta una petición HTTP/REST asíncrona con interpolación de variables y pretty-print JSON.
pub async fn execute_rest_request(
    spec: &RestRequestSpec,
    env_vars: &HashMap<String, String>,
) -> anyhow::Result<RestResponse> {
    let url = interpolate_vars(spec.url.trim(), env_vars);
    let body_text = interpolate_vars(&spec.body, env_vars);

    let mut header_map = HeaderMap::new();
    for (k, v) in &spec.headers {
        let key_trimmed = k.trim();
        if key_trimmed.is_empty() {
            continue;
        }
        let val_interp = interpolate_vars(v, env_vars);
        let name = HeaderName::from_bytes(key_trimmed.as_bytes())?;
        let val = HeaderValue::from_str(val_interp.trim())?;
        header_map.insert(name, val);
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;

    let mut req = client.request(spec.method.to_reqwest(), &url).headers(header_map);
    if !body_text.trim().is_empty() && !matches!(spec.method, HttpMethod::Get | HttpMethod::Head) {
        req = req.body(body_text);
    }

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

        assert_eq!(
            interpolate_vars("http://{{host}}/api", &vars),
            "http://127.0.0.1:4000/api"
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

        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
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
            name: "Local POST".into(),
            method: HttpMethod::Post,
            url: "{{base_url}}/test".into(),
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: r#"{"hello":"world"}"#.into(),
        };

        let resp = execute_rest_request(&spec, &vars).await.unwrap();
        assert_eq!(resp.status, 200);
        assert!(resp.size_bytes > 0);
        assert!(resp.body.contains("\"service\": \"forja\""));
        assert!(resp.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")));
    }
}
