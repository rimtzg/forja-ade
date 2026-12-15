//! Servidor MCP interno, protocolo JSON-RPC 2.0 y puente IPC autenticado para Forja ADE.

pub mod ipc;
pub mod protocol;
pub mod server;

pub use ipc::{McpIpcHandle, bind_and_serve, run_standalone_stdio, run_stdio_bridge};
pub use protocol::{
    JsonRpcError, JsonRpcRequest, JsonRpcResponse, McpContent, McpToolCallResult,
    McpToolDefinition,
};
pub use server::{ForjaWorkspaceBackend, McpServer};
