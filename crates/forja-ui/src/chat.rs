use forja_agents::{
    AgentEvent, AgentProvider, CliAgentAdapter, CliProviderKind, ExecutionMode,
};
use forja_core::{PermissionDecision, PermissionEvaluator, PermissionPolicy};
use forja_storage::{ChatMessageRecord, Storage};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatProviderChoice {
    Demo,
    Claude,
    Codex,
    Antigravity,
}

impl ChatProviderChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Demo => "Demo Local",
            Self::Claude => "Claude CLI",
            Self::Codex => "Codex CLI",
            Self::Antigravity => "Antigravity",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Demo => Self::Claude,
            Self::Claude => Self::Codex,
            Self::Codex => Self::Antigravity,
            Self::Antigravity => Self::Demo,
        }
    }
}

struct PendingPermissionEntry {
    request_id: Uuid,
    action_description: String,
    target_path: Option<PathBuf>,
    is_dangerous: bool,
    responder: Option<oneshot::Sender<bool>>,
}

#[derive(Debug, Clone)]
pub struct PendingPermissionView {
    pub request_id: Uuid,
    pub action_description: String,
    pub target_path: Option<PathBuf>,
    pub is_dangerous: bool,
}

#[derive(Debug, Clone)]
pub struct ChatSessionSnapshot {
    pub messages: Vec<ChatMessageRecord>,
    pub streaming_thinking: String,
    pub streaming_content: String,
    pub is_streaming: bool,
    pub execution_mode: ExecutionMode,
    pub provider: ChatProviderChoice,
    pub pending_permissions: Vec<PendingPermissionView>,
}

struct ChatSessionState {
    messages: Vec<ChatMessageRecord>,
    streaming_thinking: String,
    streaming_content: String,
    is_streaming: bool,
    execution_mode: ExecutionMode,
    provider: ChatProviderChoice,
    pending_permissions: Vec<PendingPermissionEntry>,
    loaded_from_db: bool,
}

impl Default for ChatSessionState {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            streaming_thinking: String::new(),
            streaming_content: String::new(),
            is_streaming: false,
            execution_mode: ExecutionMode::PlanFirst,
            provider: ChatProviderChoice::Demo,
            pending_permissions: Vec::new(),
            loaded_from_db: false,
        }
    }
}

/// Gestor central de sesiones de chat, streaming en tiempo real y aprobaciones de permisos.
#[derive(Default)]
pub struct ChatHub {
    sessions: Arc<Mutex<HashMap<Uuid, ChatSessionState>>>,
    revision: Arc<AtomicU64>,
}

impl ChatHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn ensure_session(
        &self,
        session_id: Uuid,
        workspace_id: &str,
        storage: &Storage,
        runtime: &tokio::runtime::Runtime,
    ) {
        let needs_load = {
            let mut guard = self.sessions.lock().expect("mutex ChatHub envenenado");
            let entry = guard.entry(session_id).or_default();
            if entry.loaded_from_db {
                false
            } else {
                entry.loaded_from_db = true;
                true
            }
        };

        if !needs_load {
            return;
        }

        let sessions = Arc::clone(&self.sessions);
        let revision = Arc::clone(&self.revision);
        let storage = storage.clone();
        let workspace_id = workspace_id.to_string();
        let sid = session_id.to_string();

        runtime.spawn(async move {
            let _ = storage
                .create_chat_session(&sid, &workspace_id, "Sesión de Chat", None)
                .await;
            if let Ok(msgs) = storage.list_chat_messages(&sid).await {
                let mut guard = sessions.lock().expect("mutex ChatHub envenenado");
                if let Some(st) = guard.get_mut(&session_id)
                    && st.messages.is_empty()
                {
                    st.messages = msgs;
                    revision.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
    }

    pub fn snapshot(&self, session_id: Uuid) -> ChatSessionSnapshot {
        let guard = self.sessions.lock().expect("mutex ChatHub envenenado");
        let st = guard.get(&session_id);
        match st {
            Some(s) => ChatSessionSnapshot {
                messages: s.messages.clone(),
                streaming_thinking: s.streaming_thinking.clone(),
                streaming_content: s.streaming_content.clone(),
                is_streaming: s.is_streaming,
                execution_mode: s.execution_mode,
                provider: s.provider,
                pending_permissions: s
                    .pending_permissions
                    .iter()
                    .map(|p| PendingPermissionView {
                        request_id: p.request_id,
                        action_description: p.action_description.clone(),
                        target_path: p.target_path.clone(),
                        is_dangerous: p.is_dangerous,
                    })
                    .collect(),
            },
            None => ChatSessionSnapshot {
                messages: Vec::new(),
                streaming_thinking: String::new(),
                streaming_content: String::new(),
                is_streaming: false,
                execution_mode: ExecutionMode::PlanFirst,
                provider: ChatProviderChoice::Demo,
                pending_permissions: Vec::new(),
            },
        }
    }

    pub fn set_execution_mode(&self, session_id: Uuid, mode: ExecutionMode) {
        let mut guard = self.sessions.lock().expect("mutex ChatHub envenenado");
        guard.entry(session_id).or_default().execution_mode = mode;
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn cycle_provider(&self, session_id: Uuid) {
        let mut guard = self.sessions.lock().expect("mutex ChatHub envenenado");
        let entry = guard.entry(session_id).or_default();
        entry.provider = entry.provider.next();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn resolve_permission(&self, session_id: Uuid, request_id: Uuid, approved: bool) {
        let responder = {
            let mut guard = self.sessions.lock().expect("mutex ChatHub envenenado");
            let Some(st) = guard.get_mut(&session_id) else {
                return;
            };
            let pos = st
                .pending_permissions
                .iter()
                .position(|p| p.request_id == request_id);
            pos.and_then(|idx| st.pending_permissions.remove(idx).responder)
        };
        if let Some(tx) = responder {
            let _ = tx.send(approved);
        }
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn branch_session(
        &self,
        source_session_id: Uuid,
        workspace_id: &str,
        storage: &Storage,
        runtime: &tokio::runtime::Runtime,
    ) -> Uuid {
        let new_id = Uuid::new_v4();
        let cloned_messages = {
            let mut guard = self.sessions.lock().expect("mutex ChatHub envenenado");
            let (msgs, mode, provider) = match guard.get(&source_session_id) {
                Some(src) => (src.messages.clone(), src.execution_mode, src.provider),
                None => (Vec::new(), ExecutionMode::PlanFirst, ChatProviderChoice::Demo),
            };
            let copied: Vec<ChatMessageRecord> = msgs
                .into_iter()
                .map(|mut m| {
                    m.id = Uuid::new_v4().to_string();
                    m.session_id = new_id.to_string();
                    m
                })
                .collect();

            guard.insert(
                new_id,
                ChatSessionState {
                    messages: copied.clone(),
                    execution_mode: mode,
                    provider,
                    loaded_from_db: true,
                    ..ChatSessionState::default()
                },
            );
            copied
        };
        self.revision.fetch_add(1, Ordering::Relaxed);

        let storage = storage.clone();
        let workspace_id = workspace_id.to_string();
        let parent_str = source_session_id.to_string();
        let child_str = new_id.to_string();

        runtime.spawn(async move {
            let _ = storage
                .create_chat_session(&child_str, &workspace_id, "Rama de Chat", Some(&parent_str))
                .await;
            for msg in &cloned_messages {
                let _ = storage.append_chat_message(msg).await;
            }
        });

        new_id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send_prompt(
        &self,
        session_id: Uuid,
        workspace_id: &str,
        prompt: String,
        workspace_root: PathBuf,
        storage: &Storage,
        runtime: &tokio::runtime::Runtime,
    ) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }

        let user_msg = ChatMessageRecord {
            id: Uuid::new_v4().to_string(),
            session_id: session_id.to_string(),
            sender: "user".into(),
            role: "user".into(),
            content: trimmed.clone(),
            tool_calls_json: None,
            tool_results_json: None,
            created_at: String::new(),
        };

        let (execution_mode, provider) = {
            let mut guard = self.sessions.lock().expect("mutex ChatHub envenenado");
            let st = guard.entry(session_id).or_default();
            if st.is_streaming {
                return;
            }
            st.messages.push(user_msg.clone());
            st.streaming_thinking.clear();
            st.streaming_content.clear();
            st.is_streaming = true;
            (st.execution_mode, st.provider)
        };
        self.revision.fetch_add(1, Ordering::Relaxed);

        let sessions = Arc::clone(&self.sessions);
        let revision = Arc::clone(&self.revision);
        let storage = storage.clone();
        let workspace_id = workspace_id.to_string();

        runtime.spawn(async move {
            let sid = session_id.to_string();
            let _ = storage
                .create_chat_session(&sid, &workspace_id, "Sesión de Chat", None)
                .await;
            let _ = storage.append_chat_message(&user_msg).await;

            let (tx, mut rx) = mpsc::channel::<AgentEvent>(64);

            let sessions_ev = Arc::clone(&sessions);
            let rev_ev = Arc::clone(&revision);
            let storage_ev = storage.clone();
            let provider_name = provider.label().to_string();

            let consumer = tokio::spawn(async move {
                let mut final_text: Option<String> = None;
                while let Some(event) = rx.recv().await {
                    let mut guard = sessions_ev.lock().expect("mutex ChatHub envenenado");
                    let st = guard.entry(session_id).or_default();
                    match event {
                        AgentEvent::ThinkingDelta { text } => {
                            st.streaming_thinking.push_str(&text);
                        }
                        AgentEvent::ContentDelta { text } => {
                            st.streaming_content.push_str(&text);
                        }
                        AgentEvent::PermissionRequired {
                            request_id,
                            action_description,
                            target_path,
                            is_dangerous,
                            responder,
                        } => {
                            st.pending_permissions.push(PendingPermissionEntry {
                                request_id,
                                action_description,
                                target_path,
                                is_dangerous,
                                responder: Some(responder),
                            });
                        }
                        AgentEvent::Completed { summary } => {
                            let content = if st.streaming_content.trim().is_empty() {
                                summary
                            } else {
                                st.streaming_content.clone()
                            };
                            final_text = Some(content);
                            st.is_streaming = false;
                            st.streaming_thinking.clear();
                            st.streaming_content.clear();
                        }
                        AgentEvent::Error { message, fatal } => {
                            if fatal {
                                final_text = Some(format!("Error ({provider_name}): {message}"));
                                st.is_streaming = false;
                                st.streaming_thinking.clear();
                                st.streaming_content.clear();
                            } else {
                                st.streaming_content.push_str(&format!("\n[Aviso] {message}"));
                            }
                        }
                        AgentEvent::ToolCallRequested { tool_name, .. } => {
                            st.streaming_thinking
                                .push_str(&format!("\n→ Tool: {tool_name}"));
                        }
                        AgentEvent::ToolCallCompleted { .. }
                        | AgentEvent::SubAgentSpawned { .. } => {}
                    }
                    rev_ev.fetch_add(1, Ordering::Relaxed);
                }

                if let Some(content) = final_text {
                    let assistant_msg = ChatMessageRecord {
                        id: Uuid::new_v4().to_string(),
                        session_id: session_id.to_string(),
                        sender: provider_name,
                        role: "assistant".into(),
                        content,
                        tool_calls_json: None,
                        tool_results_json: None,
                        created_at: String::new(),
                    };
                    let _ = storage_ev.append_chat_message(&assistant_msg).await;
                    let mut guard = sessions_ev.lock().expect("mutex ChatHub envenenado");
                    if let Some(st) = guard.get_mut(&session_id) {
                        st.messages.push(assistant_msg);
                        st.is_streaming = false;
                    }
                    rev_ev.fetch_add(1, Ordering::Relaxed);
                }
            });

            let run_result = match provider {
                ChatProviderChoice::Demo => {
                    run_demo_agent(&trimmed, execution_mode, &workspace_root, tx).await
                }
                ChatProviderChoice::Claude => {
                    CliAgentAdapter::new(CliProviderKind::Claude, None, workspace_root)
                        .stream_prompt(&trimmed, execution_mode, tx)
                        .await
                }
                ChatProviderChoice::Codex => {
                    CliAgentAdapter::new(CliProviderKind::Codex, None, workspace_root)
                        .stream_prompt(&trimmed, execution_mode, tx)
                        .await
                }
                ChatProviderChoice::Antigravity => {
                    CliAgentAdapter::new(CliProviderKind::Antigravity, None, workspace_root)
                        .stream_prompt(&trimmed, execution_mode, tx)
                        .await
                }
            };

            if let Err(err) = run_result {
                let mut guard = sessions.lock().expect("mutex ChatHub envenenado");
                if let Some(st) = guard.get_mut(&session_id)
                    && st.is_streaming
                {
                    st.is_streaming = false;
                    st.messages.push(ChatMessageRecord {
                        id: Uuid::new_v4().to_string(),
                        session_id: session_id.to_string(),
                        sender: provider.label().into(),
                        role: "assistant".into(),
                        content: format!("No se pudo ejecutar {}: {err}", provider.label()),
                        tool_calls_json: None,
                        tool_results_json: None,
                        created_at: String::new(),
                    });
                    revision.fetch_add(1, Ordering::Relaxed);
                }
            }

            let _ = consumer.await;
        });
    }
}

async fn run_demo_agent(
    prompt: &str,
    mode: ExecutionMode,
    workspace_root: &std::path::Path,
    tx: mpsc::Sender<AgentEvent>,
) -> anyhow::Result<()> {
    tx.send(AgentEvent::ThinkingDelta {
        text: format!("Analizando solicitud en '{}'... ", workspace_root.display()),
    })
    .await?;
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;

    let policy = PermissionPolicy::default();
    let lower = prompt.to_lowercase();
    let maybe_cmd = if lower.contains("git push") {
        Some("git push origin develop")
    } else if lower.contains("rm -rf") {
        Some("rm -rf ./tmp")
    } else {
        None
    };

    if let Some(cmd) = maybe_cmd
        && let PermissionDecision::RequireApproval {
            reason,
            is_dangerous,
        } = PermissionEvaluator::evaluate_terminal_command(&policy, cmd)
    {
        let (resp_tx, resp_rx) = oneshot::channel::<bool>();
        tx.send(AgentEvent::PermissionRequired {
            request_id: Uuid::new_v4(),
            action_description: format!("{reason} (`{cmd}`)"),
            target_path: None,
            is_dangerous,
            responder: resp_tx,
        })
        .await?;

        let approved = resp_rx.await.unwrap_or(false);
        if !approved {
            tx.send(AgentEvent::ContentDelta {
                text: format!("Acción cancelada: el usuario rechazó `{cmd}`."),
            })
            .await?;
            tx.send(AgentEvent::Completed {
                summary: "Operación cancelada por política de permisos".into(),
            })
            .await?;
            return Ok(());
        }
    }

    let response = match mode {
        ExecutionMode::PlanFirst => format!(
            "[Modo PlanFirst]\n1. Revisar contexto de la solicitud: \"{prompt}\".\n2. Crear worktree aislado y validar cambios con `cargo check --workspace`.\n3. Ejecutar pruebas con `cargo nextest run --workspace`."
        ),
        ExecutionMode::Direct => format!(
            "[Modo Direct]\nListo para ejecutar sobre \"{prompt}\" dentro del worktree activo."
        ),
    };

    for chunk in response.chars().collect::<Vec<_>>().chunks(24) {
        let piece: String = chunk.iter().collect();
        tx.send(AgentEvent::ContentDelta { text: piece }).await?;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    tx.send(AgentEvent::Completed { summary: response }).await?;
    Ok(())
}
