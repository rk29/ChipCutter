//! Standalone headless [`McpBackend`] implementation (`HeadlessMcpBackend`) used by
//! `chipcutter mcp`.

use std::path::PathBuf;

use serde_json::Value;

use crate::{
    backend::{BackendCapabilities, McpBackend},
    catalog::{
        core_prompt_definitions, core_resource_templates, core_static_resources,
        core_tool_definitions, render_core_prompt,
    },
    executor::{McpSessionExecutor, McpSessionState},
    protocol::{
        CallToolResult, McpError, PromptDefinition, PromptMessage, ResourceContent,
        ResourceDefinition, ResourceTemplate, ToolDefinition,
    },
};

/// Configuration for initializing a standalone [`HeadlessMcpBackend`].
#[derive(Debug, Clone, Default)]
pub struct HeadlessMcpConfig {
    /// Optional `.chip.toml` or `.chipz` project preloaded at startup.
    pub initial_project: Option<PathBuf>,
    /// Optional user configuration root directory (`--config-dir` / `CHIPCUTTER_CONFIG_DIR`).
    pub config_dir: Option<PathBuf>,
    /// Explicit write opt-in (`false` by default in standalone `chipcutter mcp`).
    pub allow_write: bool,
}

/// Standalone headless MCP backend wrapping [`McpSessionState`] and delegating all domain tools,
/// resources, and prompts to [`McpSessionExecutor`].
pub struct HeadlessMcpBackend {
    state: McpSessionState,
}

impl HeadlessMcpBackend {
    /// Constructs a new standalone headless backend, preloading `config.initial_project` if provided.
    pub fn new(config: HeadlessMcpConfig) -> Result<Self, String> {
        let mut state = McpSessionState::new(config.allow_write, config.config_dir);
        if let Some(proj_path) = &config.initial_project {
            state.open_project_path(proj_path)?;
        }
        Ok(Self { state })
    }

    /// Returns a shared reference to the underlying session state.
    #[must_use]
    pub fn state(&self) -> &McpSessionState {
        &self.state
    }

    /// Returns a mutable reference to the underlying session state.
    pub fn state_mut(&mut self) -> &mut McpSessionState {
        &mut self.state
    }
}

impl McpBackend for HeadlessMcpBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            tools: true,
            resources: true,
            prompts: true,
            allow_write: self.state.context.allow_write,
            embedded_gui: false,
        }
    }

    fn list_tools(&self) -> Vec<ToolDefinition> {
        core_tool_definitions()
    }

    fn call_tool(&mut self, name: &str, args: Value) -> Result<CallToolResult, McpError> {
        McpSessionExecutor::execute_tool_in_session_with_sim(
            &mut self.state.session,
            &mut self.state.assets,
            &mut self.state.toolpath_cache,
            &mut self.state.sim_results,
            &mut self.state.context,
            &mut self.state._chipz_temp_guard,
            name,
            args,
        )
    }

    fn list_resources(&self) -> Vec<ResourceDefinition> {
        core_static_resources()
    }

    fn list_resource_templates(&self) -> Vec<ResourceTemplate> {
        core_resource_templates()
    }

    fn read_resource(&mut self, uri: &str) -> Result<ResourceContent, McpError> {
        McpSessionExecutor::read_resource(
            self.state.project(),
            &self.state.assets,
            &self.state.context,
            uri,
        )
    }

    fn list_prompts(&self) -> Vec<PromptDefinition> {
        core_prompt_definitions()
    }

    fn get_prompt(&self, name: &str, args: Value) -> Result<Vec<PromptMessage>, McpError> {
        render_core_prompt(name, &args)
    }
}
