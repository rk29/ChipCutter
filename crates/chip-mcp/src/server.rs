//! Pure-Rust JSON-RPC 2.0 & MCP lifecycle router (`McpServer<B>`).

use serde_json::{Value, json};

use crate::{
    backend::McpBackend,
    protocol::{
        ImplementationInfo, InitializeParams, InitializeResult, JSONRPC_INTERNAL_ERROR,
        JSONRPC_INVALID_PARAMS, JSONRPC_INVALID_REQUEST, JSONRPC_METHOD_NOT_FOUND,
        JSONRPC_PARSE_ERROR, JsonRpcId, JsonRpcRequest, JsonRpcResponse, MCP_SERVER_NAME,
        PromptsCapability, ResourcesCapability, ServerCapabilities, ToolsCapability,
        negotiate_protocol_version,
    },
};

/// Concise CNC safety & workflow guidance returned in `initialize.instructions`.
const SERVER_INSTRUCTIONS_READ_ONLY: &str = "ChipCutter MCP server (read-only mode). Always inspect geometry and setups before recommending toolpaths, verify Clearance >= Retract >= Feed >= Top >= Bottom, check cutting physics via advisor_check and validate, and run simulate (preferring tri-dexel for undercuts, 4th-axis, tilted stock, and carryover) to verify 0 crashes/gouges. Mutating and file-writing tools require starting `chipcutter mcp` with `--allow-write`.";

const SERVER_INSTRUCTIONS_READ_WRITE: &str = "ChipCutter MCP server (read-write mode). Always verify Z-height hierarchy (Clearance >= Retract >= Feed >= Top >= Bottom), check cutting physics via advisor_check and validate (strict_physics=true), and verify 0 crashes, 0 gouges, and 0 fixture collisions via simulate (preferring tri-dexel for undercuts, 4th-axis, tilted stock, and carryover) before calling build_gcode.";

const SERVER_INSTRUCTIONS_EMBEDDED_GUI: &str = "ChipCutter embedded desktop GUI MCP server (live collaborative session). Every project edit records an atomic Undo snapshot (reversible via Ctrl+Z or gui_undo_redo) and syncs the live 3D viewport immediately. Use gui_get_session_state, gui_set_camera, gui_set_visibility, gui_focus_item, and gui_capture_viewport to collaborate with the operator; always verify Z-height hierarchy, advisor_check, validate, and simulate (0 crashes/gouges) before posting G-code.";

/// Outcome of routing a raw JSON-RPC message through [`McpServer`].
#[derive(Debug, Clone, PartialEq)]
pub enum McpDispatchOutcome {
    /// Request produced a JSON-RPC 2.0 response payload.
    Response(JsonRpcResponse),
    /// Notification (no `id`) was accepted with no response body.
    NotificationAccepted,
}

/// Lightweight pre-dispatch request metadata extracted without locking [`McpServer`],
/// enabling lock-isolated transport session tracking (`initialize` client identity and
/// in-flight `tools/call` tool names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpRequestMeta {
    /// Client `initialize` handshake request carrying optional `clientInfo` fields.
    Initialize {
        client_name: Option<String>,
        client_version: Option<String>,
    },
    /// Client `tools/call` invocation carrying the requested tool name.
    ToolCall { tool_name: String },
    /// Any other JSON-RPC request or notification.
    Other {
        method: String,
        is_notification: bool,
    },
}

/// Extracts [`McpRequestMeta`] from a parsed [`JsonRpcRequest`] without touching server locks.
#[must_use]
pub fn inspect_request_meta(req: &JsonRpcRequest) -> McpRequestMeta {
    let is_notification = req.id.is_none();
    if req.jsonrpc != "2.0" {
        return McpRequestMeta::Other {
            method: req.method.clone(),
            is_notification,
        };
    }
    match req.method.as_str() {
        "initialize" if !is_notification => {
            let client_info = req
                .params
                .as_ref()
                .and_then(|p| p.get("clientInfo"))
                .and_then(Value::as_object);
            let client_name = client_info
                .and_then(|obj| obj.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let client_version = client_info
                .and_then(|obj| obj.get("version"))
                .and_then(Value::as_str)
                .map(str::to_string);
            McpRequestMeta::Initialize {
                client_name,
                client_version,
            }
        }
        "tools/call" if !is_notification => {
            let tool_name = req
                .params
                .as_ref()
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            match tool_name {
                Some(name) => McpRequestMeta::ToolCall { tool_name: name },
                None => McpRequestMeta::Other {
                    method: req.method.clone(),
                    is_notification,
                },
            }
        }
        _ => McpRequestMeta::Other {
            method: req.method.clone(),
            is_notification,
        },
    }
}

/// Parses a raw UTF-8 JSON-RPC message strictly for lightweight metadata inspection without
/// acquiring any [`McpServer`] lock. Returns `None` for malformed JSON, non-2.0 requests, or
/// empty methods.
#[must_use]
pub fn inspect_raw_request_meta(raw: &str) -> Option<McpRequestMeta> {
    let req: JsonRpcRequest = serde_json::from_str(raw).ok()?;
    if req.jsonrpc != "2.0" || req.method.trim().is_empty() {
        return None;
    }
    Some(inspect_request_meta(&req))
}

/// Live session counters exposed for observability (e.g., GUI MCP Settings telemetry in M139).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpServerStats {
    pub requests_total: u64,
    pub tool_calls_total: u64,
    pub resource_reads_total: u64,
    pub prompt_gets_total: u64,
    pub errors_total: u64,
    pub initialized: bool,
    pub negotiated_protocol_version: Option<String>,
}

/// Stateful JSON-RPC 2.0 MCP router parameterized over any [`McpBackend`].
pub struct McpServer<B: McpBackend> {
    backend: B,
    stats: McpServerStats,
}

impl<B: McpBackend> McpServer<B> {
    /// Wraps `backend` in a new MCP JSON-RPC 2.0 server instance.
    #[must_use]
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            stats: McpServerStats::default(),
        }
    }

    /// Returns a shared reference to the underlying backend.
    #[must_use]
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Returns a mutable reference to the underlying backend.
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Returns live session statistics.
    #[must_use]
    pub fn stats(&self) -> &McpServerStats {
        &self.stats
    }

    /// Parses and dispatches a single raw JSON-RPC 2.0 UTF-8 JSON message.
    pub fn handle_raw_message(&mut self, raw: &str) -> McpDispatchOutcome {
        let parsed: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => {
                self.stats.errors_total += 1;
                return McpDispatchOutcome::Response(JsonRpcResponse::err(
                    JsonRpcId::Null,
                    JSONRPC_PARSE_ERROR,
                    format!("Parse error: {err}"),
                    None,
                ));
            }
        };

        let request: JsonRpcRequest = match serde_json::from_value(parsed) {
            Ok(req) => req,
            Err(err) => {
                self.stats.errors_total += 1;
                return McpDispatchOutcome::Response(JsonRpcResponse::err(
                    JsonRpcId::Null,
                    JSONRPC_INVALID_REQUEST,
                    format!("Invalid Request: {err}"),
                    None,
                ));
            }
        };

        self.handle_request(request)
    }

    /// Dispatches a parsed [`JsonRpcRequest`].
    pub fn handle_request(&mut self, req: JsonRpcRequest) -> McpDispatchOutcome {
        self.stats.requests_total += 1;

        if req.jsonrpc != "2.0" {
            self.stats.errors_total += 1;
            let id = req.id.unwrap_or(JsonRpcId::Null);
            return McpDispatchOutcome::Response(JsonRpcResponse::err(
                id,
                JSONRPC_INVALID_REQUEST,
                format!(
                    "Invalid Request: expected jsonrpc '2.0', got '{}'",
                    req.jsonrpc
                ),
                None,
            ));
        }

        if req.method.trim().is_empty() {
            self.stats.errors_total += 1;
            let id = req.id.unwrap_or(JsonRpcId::Null);
            return McpDispatchOutcome::Response(JsonRpcResponse::err(
                id,
                JSONRPC_INVALID_REQUEST,
                "Invalid Request: method cannot be empty",
                None,
            ));
        }

        // Notifications have no `id` and never produce a JSON-RPC response body.
        let Some(id) = req.id else {
            if req.method == "notifications/initialized" {
                self.stats.initialized = true;
            }
            return McpDispatchOutcome::NotificationAccepted;
        };

        let params = req.params.unwrap_or_else(|| json!({}));

        let result = match req.method.as_str() {
            "initialize" => self.handle_initialize(params),
            "ping" => Ok(json!({})),
            "tools/list" => self.handle_tools_list(),
            "tools/call" => self.handle_tools_call(params),
            "resources/list" => self.handle_resources_list(),
            "resources/templates/list" => self.handle_resource_templates_list(),
            "resources/read" => self.handle_resources_read(params),
            "prompts/list" => self.handle_prompts_list(),
            "prompts/get" => self.handle_prompts_get(params),
            other => Err((
                JSONRPC_METHOD_NOT_FOUND,
                format!("Method not found: '{other}'"),
            )),
        };

        match result {
            Ok(val) => McpDispatchOutcome::Response(JsonRpcResponse::ok(id, val)),
            Err((code, msg)) => {
                self.stats.errors_total += 1;
                McpDispatchOutcome::Response(JsonRpcResponse::err(id, code, msg, None))
            }
        }
    }

    fn handle_initialize(&mut self, params: Value) -> Result<Value, (i64, String)> {
        let parsed: InitializeParams = serde_json::from_value(params).map_err(|e| {
            (
                JSONRPC_INVALID_PARAMS,
                format!("invalid initialize params: {e}"),
            )
        })?;

        let negotiated = negotiate_protocol_version(parsed.protocol_version.as_deref());
        self.stats.negotiated_protocol_version = Some(negotiated.clone());

        let caps = self.backend.capabilities();
        let instructions = if caps.embedded_gui {
            SERVER_INSTRUCTIONS_EMBEDDED_GUI
        } else if caps.allow_write {
            SERVER_INSTRUCTIONS_READ_WRITE
        } else {
            SERVER_INSTRUCTIONS_READ_ONLY
        };
        let server_name = if caps.embedded_gui {
            "chipcutter-gui-mcp"
        } else {
            MCP_SERVER_NAME
        };

        let result = InitializeResult {
            protocol_version: negotiated,
            capabilities: ServerCapabilities {
                tools: caps.tools.then_some(ToolsCapability {
                    list_changed: Some(false),
                }),
                resources: caps.resources.then_some(ResourcesCapability {
                    subscribe: Some(false),
                    list_changed: Some(false),
                }),
                prompts: caps.prompts.then_some(PromptsCapability {
                    list_changed: Some(false),
                }),
            },
            server_info: ImplementationInfo {
                name: server_name.to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
            instructions: Some(instructions.to_string()),
        };

        serde_json::to_value(result)
            .map_err(|e| (JSONRPC_INTERNAL_ERROR, format!("serialize initialize: {e}")))
    }

    fn handle_tools_list(&self) -> Result<Value, (i64, String)> {
        let tools = self.backend.list_tools();
        Ok(json!({ "tools": tools }))
    }

    fn handle_tools_call(&mut self, params: Value) -> Result<Value, (i64, String)> {
        self.stats.tool_calls_total += 1;
        let obj = params.as_object().ok_or_else(|| {
            (
                JSONRPC_INVALID_PARAMS,
                "tools/call params must be a JSON object".to_string(),
            )
        })?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                (
                    JSONRPC_INVALID_PARAMS,
                    "tools/call requires non-empty string 'name'".to_string(),
                )
            })?;
        let arguments = obj
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        if !arguments.is_object() {
            return Err((
                JSONRPC_INVALID_PARAMS,
                "tools/call 'arguments' must be a JSON object".to_string(),
            ));
        }

        let res = self
            .backend
            .call_tool(name, arguments)
            .map_err(|e| (e.jsonrpc_code(), e.to_string()))?;
        serde_json::to_value(res).map_err(|e| {
            (
                JSONRPC_INTERNAL_ERROR,
                format!("serialize tool result: {e}"),
            )
        })
    }

    fn handle_resources_list(&self) -> Result<Value, (i64, String)> {
        let resources = self.backend.list_resources();
        Ok(json!({ "resources": resources }))
    }

    fn handle_resource_templates_list(&self) -> Result<Value, (i64, String)> {
        let templates = self.backend.list_resource_templates();
        Ok(json!({ "resourceTemplates": templates }))
    }

    fn handle_resources_read(&mut self, params: Value) -> Result<Value, (i64, String)> {
        self.stats.resource_reads_total += 1;
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                (
                    JSONRPC_INVALID_PARAMS,
                    "resources/read requires non-empty string 'uri'".to_string(),
                )
            })?;
        let content = self
            .backend
            .read_resource(uri)
            .map_err(|e| (e.jsonrpc_code(), e.to_string()))?;
        Ok(json!({ "contents": [content] }))
    }

    fn handle_prompts_list(&self) -> Result<Value, (i64, String)> {
        let prompts = self.backend.list_prompts();
        Ok(json!({ "prompts": prompts }))
    }

    fn handle_prompts_get(&mut self, params: Value) -> Result<Value, (i64, String)> {
        self.stats.prompt_gets_total += 1;
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                (
                    JSONRPC_INVALID_PARAMS,
                    "prompts/get requires non-empty string 'name'".to_string(),
                )
            })?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        if !args.is_object() {
            return Err((
                JSONRPC_INVALID_PARAMS,
                "prompts/get 'arguments' must be a JSON object".to_string(),
            ));
        }

        let messages = self
            .backend
            .get_prompt(name, args)
            .map_err(|e| (e.jsonrpc_code(), e.to_string()))?;
        let description = self
            .backend
            .list_prompts()
            .into_iter()
            .find(|p| p.name == name)
            .map(|p| p.description)
            .unwrap_or_default();
        Ok(json!({
            "description": description,
            "messages": messages,
        }))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        HeadlessMcpBackend, HeadlessMcpConfig,
        protocol::{
            JSONRPC_INVALID_PARAMS, JSONRPC_INVALID_REQUEST, JSONRPC_METHOD_NOT_FOUND,
            JSONRPC_PARSE_ERROR,
        },
    };

    fn make_headless_server() -> McpServer<HeadlessMcpBackend> {
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: None,
            allow_write: false,
        })
        .expect("init read-only headless MCP backend");
        McpServer::new(backend)
    }

    fn expect_rpc_error(outcome: McpDispatchOutcome, expected_code: i64, needle: &str) {
        let resp = match outcome {
            McpDispatchOutcome::Response(r) => r,
            McpDispatchOutcome::NotificationAccepted => {
                panic!(
                    "expected JSON-RPC error response ({expected_code}), got NotificationAccepted"
                )
            }
        };
        assert!(resp.result.is_none(), "error response must omit result");
        let err = resp
            .error
            .unwrap_or_else(|| panic!("expected JSON-RPC error {expected_code}, got None"));
        assert_eq!(
            err.code, expected_code,
            "unexpected error code for '{}'",
            err.message
        );
        assert!(
            err.message
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase()),
            "expected error message '{}' to contain '{needle}'",
            err.message
        );
    }

    #[test]
    fn jsonrpc_parse_method_tool_resource_and_prompt_errors_return_expected_codes() {
        let mut server = make_headless_server();

        // 1. Malformed JSON -> -32700 Parse Error
        expect_rpc_error(
            server.handle_raw_message("{not-valid-json"),
            JSONRPC_PARSE_ERROR,
            "parse",
        );

        // 2. Wrong JSON-RPC version -> -32600 Invalid Request
        expect_rpc_error(
            server.handle_request(JsonRpcRequest {
                jsonrpc: "1.0".to_string(),
                id: Some(JsonRpcId::Number(900)),
                method: "ping".to_string(),
                params: None,
            }),
            JSONRPC_INVALID_REQUEST,
            "2.0",
        );

        // 3. Unknown method -> -32601 Method Not Found
        expect_rpc_error(
            server.handle_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(JsonRpcId::Number(901)),
                method: "nonexistent/method".to_string(),
                params: None,
            }),
            JSONRPC_METHOD_NOT_FOUND,
            "nonexistent/method",
        );

        // 4. Nonexistent tool -> structured CallToolResult { isError: true } OR JSON-RPC -32602
        match server.handle_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(JsonRpcId::Number(902)),
            method: "tools/call".to_string(),
            params: Some(json!({ "name": "nonexistent_tool", "arguments": {} })),
        }) {
            McpDispatchOutcome::Response(resp) => {
                if let Some(err) = resp.error {
                    assert_eq!(err.code, JSONRPC_INVALID_PARAMS);
                    assert!(err.message.contains("nonexistent_tool"));
                } else {
                    let res = resp.result.expect("tool error response must carry result");
                    assert_eq!(res.get("isError").and_then(Value::as_bool), Some(true));
                    let text = res["content"][0]["text"].as_str().unwrap_or("");
                    assert!(
                        text.contains("nonexistent_tool"),
                        "expected unknown tool text, got '{text}'"
                    );
                }
            }
            McpDispatchOutcome::NotificationAccepted => {
                panic!("tools/call must not return NotificationAccepted");
            }
        }

        // 5. Nonexistent resource URI -> -32602 Invalid Params (ResourceNotFound)
        expect_rpc_error(
            server.handle_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(JsonRpcId::Number(903)),
                method: "resources/read".to_string(),
                params: Some(json!({ "uri": "chipcutter://nonexistent/uri" })),
            }),
            JSONRPC_INVALID_PARAMS,
            "nonexistent",
        );

        // 6. Nonexistent prompt -> -32602 Invalid Params (PromptNotFound)
        expect_rpc_error(
            server.handle_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(JsonRpcId::Number(904)),
                method: "prompts/get".to_string(),
                params: Some(json!({ "name": "nonexistent-prompt", "arguments": {} })),
            }),
            JSONRPC_INVALID_PARAMS,
            "nonexistent-prompt",
        );
    }
}
