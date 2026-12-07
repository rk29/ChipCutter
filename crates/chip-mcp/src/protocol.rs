//! JSON-RPC 2.0 and Model Context Protocol (`2025-03-26` / `2024-11-05`) wire types.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Latest supported MCP protocol version (Streamable HTTP + standard MCP 2025-03-26).
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
/// Fallback MCP protocol version accepted during `initialize` negotiation.
pub const MCP_PROTOCOL_FALLBACK_VERSION: &str = "2024-11-05";
/// Canonical MCP server name reported in `serverInfo`.
pub const MCP_SERVER_NAME: &str = "chipcutter-mcp";

// Standard JSON-RPC 2.0 error codes.
pub const JSONRPC_PARSE_ERROR: i64 = -32700;
pub const JSONRPC_INVALID_REQUEST: i64 = -32600;
pub const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
pub const JSONRPC_INVALID_PARAMS: i64 = -32602;
pub const JSONRPC_INTERNAL_ERROR: i64 = -32603;

/// JSON-RPC 2.0 request/response identifier (`String | Number | Null`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcId {
    String(String),
    Number(i64),
    Null,
}

/// Incoming JSON-RPC 2.0 request or notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<JsonRpcId>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

/// Outgoing JSON-RPC 2.0 response envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: JsonRpcId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Creates a successful JSON-RPC 2.0 response.
    #[must_use]
    pub fn ok(id: JsonRpcId, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Creates an error JSON-RPC 2.0 response.
    #[must_use]
    pub fn err(id: JsonRpcId, code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

/// JSON-RPC 2.0 error object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Structured MCP server error mapped cleanly to JSON-RPC error codes.
#[derive(Debug, Clone, Error)]
pub enum McpError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("method not found: {0}")]
    MethodNotFound(String),
    #[error("resource not found: {0}")]
    ResourceNotFound(String),
    #[error("prompt not found: {0}")]
    PromptNotFound(String),
    #[error("tool not found: {0}")]
    ToolNotFound(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl McpError {
    /// Returns the JSON-RPC 2.0 numeric error code corresponding to this error.
    #[must_use]
    pub const fn jsonrpc_code(&self) -> i64 {
        match self {
            Self::InvalidParams(_)
            | Self::ToolNotFound(_)
            | Self::ResourceNotFound(_)
            | Self::PromptNotFound(_) => JSONRPC_INVALID_PARAMS,
            Self::MethodNotFound(_) => JSONRPC_METHOD_NOT_FOUND,
            Self::Internal(_) => JSONRPC_INTERNAL_ERROR,
        }
    }
}

/// MCP `initialize` request parameters.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeParams {
    #[serde(default)]
    pub protocol_version: Option<String>,
    #[serde(default)]
    pub capabilities: Option<Value>,
    #[serde(default)]
    pub client_info: Option<ImplementationInfo>,
}

/// Maximum length (in printable ASCII characters) retained for sanitized client names.
pub const MAX_SANITIZED_CLIENT_LABEL_CHARS: usize = 64;
/// Maximum length (in printable ASCII characters) retained for sanitized client versions.
pub const MAX_SANITIZED_CLIENT_VERSION_CHARS: usize = 32;
/// Fallback label used when an MCP client omits or provides an empty/non-printable name.
pub const FALLBACK_CLIENT_NAME: &str = "MCP Agent";

/// Client or server implementation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImplementationInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
}

/// Capabilities declared by the MCP server during `initialize`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ServerCapabilities {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<ToolsCapability>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<ResourcesCapability>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompts: Option<PromptsCapability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsCapability {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcesCapability {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptsCapability {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

/// MCP `initialize` result payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    pub protocol_version: String,
    pub capabilities: ServerCapabilities,
    pub server_info: ImplementationInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

/// Tool schema definition returned by `tools/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotations: Option<ToolAnnotations>,
}

/// Optional MCP `2025-03-26` tool safety/behavior annotations.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// Content item returned inside [`CallToolResult`] or [`PromptMessage`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Image {
        data: String,
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
}

/// Result returned by `tools/call`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallToolResult {
    pub content: Vec<ContentBlock>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
}

impl CallToolResult {
    /// Creates a successful text tool result.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![ContentBlock::Text { text: text.into() }],
            is_error: false,
        }
    }

    /// Creates a successful pretty-printed JSON text tool result.
    pub fn json<T: Serialize>(value: &T) -> Result<Self, McpError> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| McpError::Internal(format!("failed to serialize tool response: {e}")))?;
        Ok(Self::text(text))
    }

    /// Creates a recoverable domain/validation MCP tool error (`isError: true`).
    #[must_use]
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![ContentBlock::Text {
                text: message.into(),
            }],
            is_error: true,
        }
    }

    /// Creates a structured JSON MCP tool error (`isError: true`).
    #[must_use]
    pub fn error_json(payload: &Value) -> Self {
        let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string());
        Self {
            content: vec![ContentBlock::Text { text }],
            is_error: true,
        }
    }

    /// Creates a tool result containing a base64-encoded PNG image plus optional JSON metadata text.
    #[must_use]
    pub fn png_image(png_bytes: &[u8], metadata_text: Option<String>) -> Self {
        let mut content = Vec::with_capacity(2);
        content.push(ContentBlock::Image {
            data: crate::base64::encode(png_bytes),
            mime_type: "image/png".to_string(),
        });
        if let Some(meta) = metadata_text {
            content.push(ContentBlock::Text { text: meta });
        }
        Self {
            content,
            is_error: false,
        }
    }
}

/// Static resource metadata returned by `resources/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDefinition {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

/// Parameterized resource URI template returned by `resources/templates/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceTemplate {
    pub uri_template: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

/// Resource contents returned by `resources/read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContent {
    pub uri: String,
    pub mime_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

impl ResourceContent {
    /// Creates a UTF-8 text resource content entry.
    #[must_use]
    pub fn text(uri: impl Into<String>, mime_type: impl Into<String>, text: String) -> Self {
        Self {
            uri: uri.into(),
            mime_type: mime_type.into(),
            text: Some(text),
            blob: None,
        }
    }

    /// Serializes `value` as pretty JSON text with `application/json` MIME type.
    pub fn json<T: Serialize>(uri: impl Into<String>, value: &T) -> Result<Self, McpError> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| McpError::Internal(format!("failed to serialize resource: {e}")))?;
        Ok(Self::text(uri, "application/json", text))
    }
}

/// Prompt argument metadata inside [`PromptDefinition`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptArgument {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub required: bool,
}

/// Prompt catalog entry returned by `prompts/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptDefinition {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<PromptArgument>,
}

/// Rendered message returned by `prompts/get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptMessage {
    pub role: String,
    pub content: ContentBlock,
}

impl PromptMessage {
    /// Creates a user-role text prompt message.
    #[must_use]
    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: ContentBlock::Text { text: text.into() },
        }
    }
}

/// Negotiates an MCP protocol version against the client's requested version.
#[must_use]
pub fn negotiate_protocol_version(requested: Option<&str>) -> String {
    match requested.map(str::trim) {
        Some(MCP_PROTOCOL_FALLBACK_VERSION) => MCP_PROTOCOL_FALLBACK_VERSION.to_string(),
        _ => MCP_PROTOCOL_VERSION.to_string(),
    }
}

/// Filters `raw` to printable ASCII (`0x20..=0x7E`), collapses control/whitespace runs to single
/// ASCII spaces, trims outer whitespace, and caps length at `max_chars`.
#[must_use]
pub fn sanitize_printable_ascii(raw: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut pending_space = false;

    for ch in raw.chars() {
        if ch.is_whitespace() || ch.is_control() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        let code = ch as u32;
        if !(0x21..=0x7E).contains(&code) {
            // Drop non-ASCII, bidi override/isolate controls, emoji, and exotic UI glyphs.
            continue;
        }
        if pending_space {
            if out.len() + 1 >= max_chars {
                break;
            }
            out.push(' ');
            pending_space = false;
        }
        if out.len() >= max_chars {
            break;
        }
        out.push(ch);
    }

    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Strictly sanitizes an untrusted MCP `clientInfo.name` for safe display in desktop UI surfaces.
///
/// Retains printable ASCII (`0x20..=0x7E`) only, collapses control/whitespace runs to single ASCII
/// spaces, trims, caps at [`MAX_SANITIZED_CLIENT_LABEL_CHARS`] (64 chars), and falls back to
/// [`FALLBACK_CLIENT_NAME`] (`"MCP Agent"`) when empty.
#[must_use]
pub fn sanitize_client_label(raw: &str) -> String {
    let cleaned = sanitize_printable_ascii(raw, MAX_SANITIZED_CLIENT_LABEL_CHARS);
    if cleaned.is_empty() {
        FALLBACK_CLIENT_NAME.to_string()
    } else {
        cleaned
    }
}

/// Strictly sanitizes an untrusted MCP `clientInfo.version` for safe display, returning `None`
/// when missing or empty after stripping non-printable / non-ASCII characters.
#[must_use]
pub fn sanitize_client_version(raw: &str) -> Option<String> {
    let cleaned = sanitize_printable_ascii(raw, MAX_SANITIZED_CLIENT_VERSION_CHARS);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Strictly sanitizes an untrusted MCP tool name for status telemetry display.
#[must_use]
pub fn sanitize_tool_label(raw: &str) -> Option<String> {
    let cleaned = sanitize_printable_ascii(raw, MAX_SANITIZED_CLIENT_LABEL_CHARS);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_client_label_strips_controls_bidi_unicode_and_caps_at_64_chars() {
        assert_eq!(sanitize_client_label("  Claude\t\r\nCode  "), "Claude Code");
        assert_eq!(
            sanitize_client_label("Agent\u{202E}✓☑☐▾▸↳\u{200F} v2"),
            "Agent v2"
        );
        assert_eq!(sanitize_client_label(""), FALLBACK_CLIENT_NAME);
        assert_eq!(
            sanitize_client_label("   \n\r\t\x00✓☑\u{202E}   "),
            FALLBACK_CLIENT_NAME
        );

        let long = "A".repeat(120);
        let sanitized = sanitize_client_label(&long);
        assert_eq!(sanitized.len(), MAX_SANITIZED_CLIENT_LABEL_CHARS);
        assert!(sanitized.bytes().all(|b| (0x20..=0x7E).contains(&b)));
    }

    #[test]
    fn initialize_params_parses_with_missing_or_partial_client_info() {
        let missing: InitializeParams =
            serde_json::from_value(serde_json::json!({ "protocolVersion": "2025-03-26" }))
                .unwrap_or_default();
        assert!(missing.client_info.is_none());

        let name_only: InitializeParams = serde_json::from_value(serde_json::json!({
            "protocolVersion": "2025-03-26",
            "clientInfo": { "name": "Cursor" }
        }))
        .unwrap_or_default();
        let info = name_only.client_info.unwrap_or_default();
        assert_eq!(info.name, "Cursor");
        assert_eq!(info.version, "");

        let empty_obj: InitializeParams = serde_json::from_value(serde_json::json!({
            "clientInfo": {}
        }))
        .unwrap_or_default();
        let info = empty_obj.client_info.unwrap_or_default();
        assert_eq!(info.name, "");
        assert_eq!(info.version, "");
    }
}
