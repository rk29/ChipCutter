//! UI-agnostic Model Context Protocol (MCP `2025-03-26` / `2024-11-05`) protocol core,
//! zero-external-dependency `stdio` & Streamable HTTP transports, transport security guards,
//! shared [`McpBackend`] trait, [`McpSessionExecutor`], and standalone [`HeadlessMcpBackend`].
//!
//! Shared between standalone headless CLI (`chipcutter mcp`, M138) and embedded desktop GUI
//! (`chip-gui`, M139).

pub mod backend;
pub mod base64;
pub mod catalog;
pub mod executor;
pub mod headless;
pub mod protocol;
pub mod security;
pub mod server;
pub mod transport;

pub use backend::{BackendCapabilities, McpBackend};
pub use catalog::{
    core_prompt_definitions, core_resource_templates, core_static_resources, core_tool_definitions,
    render_core_prompt, tool_requires_write,
};
pub use executor::{
    LoadedCadAssets, McpSessionContext, McpSessionExecutor, McpSessionState,
    backplot::{backplot_report_to_json, parse_backplot_stock_json, parse_backplot_tools_json},
};
pub use headless::{HeadlessMcpBackend, HeadlessMcpConfig};
pub use protocol::{
    CallToolResult, ContentBlock, FALLBACK_CLIENT_NAME, ImplementationInfo, InitializeParams,
    InitializeResult, JSONRPC_INTERNAL_ERROR, JSONRPC_INVALID_PARAMS, JSONRPC_INVALID_REQUEST,
    JSONRPC_METHOD_NOT_FOUND, JSONRPC_PARSE_ERROR, JsonRpcError, JsonRpcId, JsonRpcRequest,
    JsonRpcResponse, MAX_SANITIZED_CLIENT_LABEL_CHARS, MAX_SANITIZED_CLIENT_VERSION_CHARS,
    MCP_PROTOCOL_FALLBACK_VERSION, MCP_PROTOCOL_VERSION, MCP_SERVER_NAME, McpError, PromptArgument,
    PromptDefinition, PromptMessage, ResourceContent, ResourceDefinition, ResourceTemplate,
    ServerCapabilities, ToolAnnotations, ToolDefinition, negotiate_protocol_version,
    sanitize_client_label, sanitize_client_version, sanitize_printable_ascii, sanitize_tool_label,
};
pub use security::{
    BindScope, DEFAULT_GUI_HTTP_PORT, DEFAULT_HTTP_HOST, DEFAULT_SESSION_IDLE_TTL_SECS,
    DEFAULT_STANDALONE_HTTP_PORT, HttpSecurityError, HttpServerConfig, MAX_BODY_BYTES,
    MAX_CONCURRENT_HTTP_REQUESTS, MAX_HEADER_BYTES, SOCKET_READ_TIMEOUT_SECS,
    SecurityValidationError, ValidatedHttpServerConfig, constant_time_eq, generate_bearer_token,
    require_write_access, validate_http_request_security,
};
pub use server::{
    McpDispatchOutcome, McpRequestMeta, McpServer, McpServerStats, inspect_raw_request_meta,
    inspect_request_meta,
};
pub use transport::{
    HttpServerHandle, HttpTransportError, MAX_REMEMBERED_CLIENTS, MAX_TRACKED_SESSIONS,
    McpSessionInfo, McpSessionRegistry, McpSessionsSnapshot, SessionAttachOutcome,
    SessionChangeCallback, StdioTransportError, serve_stdio, serve_stdio_with_io,
    start_http_server, start_http_server_with_hooks,
};
