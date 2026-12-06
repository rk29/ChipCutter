//! Shared [`McpBackend`] trait decoupling MCP protocol framing and transports from
//! concrete headless (`HeadlessMcpBackend`, M138) and embedded GUI (`GuiMcpBackend`, M139) executors.

use serde_json::Value;

use crate::protocol::{
    CallToolResult, McpError, PromptDefinition, PromptMessage, ResourceContent, ResourceDefinition,
    ResourceTemplate, ToolDefinition,
};

/// Capability flags reported by an [`McpBackend`] implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendCapabilities {
    pub tools: bool,
    pub resources: bool,
    pub prompts: bool,
    pub allow_write: bool,
    pub embedded_gui: bool,
}

impl Default for BackendCapabilities {
    fn default() -> Self {
        Self {
            tools: true,
            resources: true,
            prompts: true,
            allow_write: false,
            embedded_gui: false,
        }
    }
}

/// Shared execution backend trait implemented by [`crate::HeadlessMcpBackend`] (standalone CLI)
/// and `GuiMcpBackend` (embedded desktop GUI, M139).
pub trait McpBackend: Send {
    /// Returns backend capability and safety metadata.
    fn capabilities(&self) -> BackendCapabilities;

    /// Returns all MCP tools exposed by this backend.
    fn list_tools(&self) -> Vec<ToolDefinition>;

    /// Executes a named MCP tool with JSON object arguments.
    fn call_tool(&mut self, name: &str, args: Value) -> Result<CallToolResult, McpError>;

    /// Returns all static resources exposed by this backend.
    fn list_resources(&self) -> Vec<ResourceDefinition>;

    /// Returns all parameterized resource URI templates exposed by this backend.
    fn list_resource_templates(&self) -> Vec<ResourceTemplate>;

    /// Reads the resource identified by `uri`.
    fn read_resource(&mut self, uri: &str) -> Result<ResourceContent, McpError>;

    /// Returns all guided machinist prompts exposed by this backend.
    fn list_prompts(&self) -> Vec<PromptDefinition>;

    /// Renders a named prompt with JSON arguments.
    fn get_prompt(&self, name: &str, args: Value) -> Result<Vec<PromptMessage>, McpError>;
}
