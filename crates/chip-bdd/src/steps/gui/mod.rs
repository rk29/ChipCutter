//! Desktop GUI BDD steps: Project Browser controls, hover safety, inline rename, context menus,
//! drag-and-drop reordering, Undo/Redo history, formula expression input, machine-switch tool
//! swap, session guards, missing-model recovery, and 3D viewport picking & measurement.

mod browser_and_undo;
mod browser_controls;
mod mcp_agent_status;
mod pocket_inspector;
mod session_and_viewport;
mod state;
mod viewport_and_hover;
mod workspace_polish;

use crate::registry::StepRegistry;

pub(crate) use browser_and_undo::then_verify_undo_redo_state_restoration;
pub use mcp_agent_status::McpAgentStatusCapture;
#[cfg(test)]
pub use mcp_agent_status::{
    TrackedAgentSession, verify_status_bar_active_connections, verify_status_bar_plural_multi_agent,
};
pub use pocket_inspector::PocketInspectorParityCapture;
#[cfg(test)]
pub use pocket_inspector::{
    PocketLinkingInspectCapture, WaterlinePassesInspectCapture,
    verify_pocket_linking_inspector_parity, verify_waterline_passes_inspector_parity,
};
pub use state::GuiState;
#[cfg(test)]
pub use state::{InlineRenameCapture, KeepOutSetupHoverCapture, OpHoverCapture};
#[cfg(test)]
pub use viewport_and_hover::{
    verify_delete_control_no_overlap, verify_viewport_responsiveness,
    verify_visibility_icon_stationary,
};
pub use workspace_polish::WorkspacePolishCapture;

/// Registers all GUI interaction, Project Browser, session, and viewport BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    viewport_and_hover::register(reg);
    browser_and_undo::register(reg);
    browser_controls::register(reg);
    session_and_viewport::register(reg);
    workspace_polish::register(reg);
    mcp_agent_status::register(reg);
    pocket_inspector::register(reg);
}
