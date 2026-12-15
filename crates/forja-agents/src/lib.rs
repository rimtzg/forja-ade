//! Orquestación multi-repo y adaptadores de agentes para Forja ADE.

pub mod cli_adapter;
pub mod orchestrator;
pub mod provider;

pub use cli_adapter::{CliAgentAdapter, CliProviderKind};
pub use orchestrator::{OrchestratorDispatcher, SubtaskOutcome, SubtaskSpec};
pub use provider::{AgentEvent, AgentProvider, ExecutionMode};
