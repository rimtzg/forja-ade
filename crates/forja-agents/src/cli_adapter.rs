use crate::provider::{AgentEvent, AgentProvider, ExecutionMode};
use async_trait::async_trait;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

/// Proveedor CLI envuelto por `CliAgentAdapter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliProviderKind {
    Claude,
    Codex,
    Antigravity,
    Custom { binary: String, args: Vec<String> },
}

/// Adaptador que envuelve CLIs agénticos oficiales (JSON/ACP o texto plano) y emite `AgentEvent`.
pub struct CliAgentAdapter {
    pub kind: CliProviderKind,
    pub model: Option<String>,
    pub working_dir: PathBuf,
}

impl CliAgentAdapter {
    pub fn new(kind: CliProviderKind, model: Option<String>, working_dir: PathBuf) -> Self {
        Self {
            kind,
            model,
            working_dir,
        }
    }

    fn build_command(&self, prompt: &str, execution_mode: ExecutionMode) -> Command {
        let effective_prompt = match execution_mode {
            ExecutionMode::PlanFirst => format!(
                "[MODO PLANIFICACIÓN] Elabora un plan paso a paso sin modificar archivos todavía:\n{prompt}"
            ),
            ExecutionMode::Direct => prompt.to_string(),
        };

        let (binary, mut args) = match &self.kind {
            CliProviderKind::Claude => {
                let mut a = vec![
                    "-p".to_string(),
                    effective_prompt,
                    "--output-format".to_string(),
                    "stream-json".to_string(),
                ];
                if let Some(m) = &self.model {
                    a.push("--model".to_string());
                    a.push(m.clone());
                }
                ("claude".to_string(), a)
            }
            CliProviderKind::Codex => {
                let mut a = vec!["exec".to_string(), "--json".to_string(), effective_prompt];
                if let Some(m) = &self.model {
                    a.push("--model".to_string());
                    a.push(m.clone());
                }
                ("codex".to_string(), a)
            }
            CliProviderKind::Antigravity => (
                "agy".to_string(),
                vec!["--json".to_string(), effective_prompt],
            ),
            CliProviderKind::Custom { binary, args } => {
                let mut a = args.clone();
                a.push(effective_prompt);
                (binary.clone(), a)
            }
        };

        let mut cmd = Command::new(binary);
        cmd.args(&mut args)
            .current_dir(&self.working_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cmd
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum RawCliJsonEvent {
    Thinking { text: String },
    Content { text: String },
    Completed { summary: String },
    Error { message: String },
}

#[async_trait]
impl AgentProvider for CliAgentAdapter {
    async fn stream_prompt(
        &self,
        prompt: &str,
        execution_mode: ExecutionMode,
        event_tx: mpsc::Sender<AgentEvent>,
    ) -> anyhow::Result<()> {
        let mut child = self.build_command(prompt, execution_mode).spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("No se pudo capturar stdout del CLI"))?;
        let stderr = child.stderr.take();

        let stderr_handle = tokio::spawn(async move {
            let mut buf = String::new();
            if let Some(err) = stderr {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    buf.push_str(&line);
                    buf.push('\n');
                }
            }
            buf
        });

        let mut lines = BufReader::new(stdout).lines();
        let mut saw_completed = false;
        let mut accumulated = String::new();

        while let Some(line) = lines.next_line().await? {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(parsed) = serde_json::from_str::<RawCliJsonEvent>(trimmed) {
                match parsed {
                    RawCliJsonEvent::Thinking { text } => {
                        let _ = event_tx.send(AgentEvent::ThinkingDelta { text }).await;
                    }
                    RawCliJsonEvent::Content { text } => {
                        accumulated.push_str(&text);
                        let _ = event_tx.send(AgentEvent::ContentDelta { text }).await;
                    }
                    RawCliJsonEvent::Completed { summary } => {
                        saw_completed = true;
                        let _ = event_tx.send(AgentEvent::Completed { summary }).await;
                    }
                    RawCliJsonEvent::Error { message } => {
                        let _ = event_tx
                            .send(AgentEvent::Error {
                                message,
                                fatal: false,
                            })
                            .await;
                    }
                }
            } else {
                accumulated.push_str(trimmed);
                accumulated.push('\n');
                let _ = event_tx
                    .send(AgentEvent::ContentDelta {
                        text: format!("{trimmed}\n"),
                    })
                    .await;
            }
        }

        let status = child.wait().await?;
        let stderr_text = stderr_handle.await.unwrap_or_default();

        if !status.success() {
            let msg = if stderr_text.trim().is_empty() {
                format!("CLI terminó con código {:?}", status.code())
            } else {
                stderr_text.trim().to_string()
            };
            let _ = event_tx
                .send(AgentEvent::Error {
                    message: msg.clone(),
                    fatal: true,
                })
                .await;
            anyhow::bail!(msg);
        }

        if !saw_completed {
            let summary = if accumulated.trim().is_empty() {
                "Ejecución CLI completada".to_string()
            } else {
                accumulated.trim().to_string()
            };
            let _ = event_tx.send(AgentEvent::Completed { summary }).await;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cli_adapter_streams_json_and_plain_output() {
        let adapter = CliAgentAdapter::new(
            CliProviderKind::Custom {
                binary: "sh".into(),
                args: vec![
                    "-c".into(),
                    r#"printf '{"type":"thinking","text":"analizando"}\n{"type":"content","text":"hola "}\ntexto plano\n'"#
                        .into(),
                    "--".into(),
                ],
            },
            None,
            std::env::current_dir().unwrap(),
        );

        let (tx, mut rx) = mpsc::channel(32);
        adapter
            .stream_prompt("prueba", ExecutionMode::PlanFirst, tx)
            .await
            .unwrap();

        let mut thinking = Vec::new();
        let mut content = Vec::new();
        let mut completed = None;

        while let Some(ev) = rx.recv().await {
            match ev {
                AgentEvent::ThinkingDelta { text } => thinking.push(text),
                AgentEvent::ContentDelta { text } => content.push(text),
                AgentEvent::Completed { summary } => completed = Some(summary),
                _ => {}
            }
        }

        assert_eq!(thinking, vec!["analizando"]);
        assert_eq!(content.join(""), "hola texto plano\n");
        assert!(completed.is_some());
    }
}
