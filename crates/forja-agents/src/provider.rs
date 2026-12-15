use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

/// Modo de ejecución de un agente en el workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    PlanFirst,
    Direct,
}

/// Eventos normalizados emitidos por cualquier proveedor agéntico hacia el chat.
#[derive(Debug)]
pub enum AgentEvent {
    ThinkingDelta {
        text: String,
    },
    ContentDelta {
        text: String,
    },
    ToolCallRequested {
        call_id: String,
        tool_name: String,
        arguments_json: String,
    },
    ToolCallCompleted {
        call_id: String,
        result_json: String,
    },
    PermissionRequired {
        request_id: Uuid,
        action_description: String,
        target_path: Option<PathBuf>,
        is_dangerous: bool,
        responder: oneshot::Sender<bool>,
    },
    SubAgentSpawned {
        sub_agent_id: Uuid,
        repository_id: String,
        worktree_path: PathBuf,
        task: String,
    },
    Completed {
        summary: String,
    },
    Error {
        message: String,
        fatal: bool,
    },
}

/// Contrato común para adaptadores CLI (Fase 2) y APIs nativas (Fase 5).
#[async_trait]
pub trait AgentProvider: Send + Sync {
    async fn stream_prompt(
        &self,
        prompt: &str,
        execution_mode: ExecutionMode,
        event_tx: mpsc::Sender<AgentEvent>,
    ) -> anyhow::Result<()>;
}
