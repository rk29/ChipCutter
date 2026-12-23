//! Desktop GUI BDD steps: Project Browser controls, hover safety, inline rename, context menus,
//! drag-and-drop reordering, Undo/Redo history, formula expression input, machine-switch tool
//! swap, session guards, missing-model recovery, and 3D viewport picking & measurement.

mod browser_and_undo;
mod browser_controls;
pub mod desktop_ux_p45;
pub mod formula_functions_p45;
pub mod inspectors_modals;
pub mod inspectors_r3_p45;
mod mcp_agent_status;
pub mod mcp_bridge_p45;
mod model_inspector_scope;
pub(crate) mod p46_gizmo_and_scaling;
pub(crate) mod p47_tabs_and_nesting_ui;
pub(crate) mod p49_tapered_ui;
pub(crate) mod p50_ssot_ui;
mod pocket_inspector;
mod session_and_viewport;
pub mod shell_panels_r4_p45;
mod state;
mod viewport_and_hover;
pub mod viewport_capture_p45;
pub mod workspace_gizmos;
mod workspace_polish;

use crate::registry::StepRegistry;

pub use inspectors_modals::GuiInspectorsModalsCapture;
pub use mcp_agent_status::McpAgentStatusCapture;
#[cfg(test)]
pub use mcp_agent_status::{
    TrackedAgentSession, verify_status_bar_active_connections, verify_status_bar_plural_multi_agent,
};
pub use model_inspector_scope::ModelInspectorScopeCapture;
#[cfg(test)]
pub use model_inspector_scope::{
    LegacyPoseMigrationCapture, ModelPropertiesInspectCapture, SetupPoseInspectCapture,
    verify_legacy_pose_migration_outcome, verify_model_inspector_omits_setup_pose_controls,
    verify_model_inspector_shows_global_controls, verify_setup_inspector_displays_pose_controls,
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
pub use workspace_gizmos::GuiWorkspaceGizmosCapture;
pub use workspace_polish::WorkspacePolishCapture;
#[cfg(test)]
pub use workspace_polish::verify_status_bar_stable_height;

/// Registers all GUI interaction, Project Browser, session, and viewport BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    viewport_and_hover::register(reg);
    browser_and_undo::register(reg);
    formula_functions_p45::register(reg);
    browser_controls::register(reg);
    session_and_viewport::register(reg);
    workspace_polish::register(reg);
    mcp_agent_status::register(reg);
    mcp_bridge_p45::register(reg);
    viewport_capture_p45::register(reg);
    model_inspector_scope::register(reg);
    pocket_inspector::register(reg);
    inspectors_modals::register(reg);
    inspectors_r3_p45::register(reg);
    workspace_gizmos::register(reg);
    desktop_ux_p45::register(reg);
    shell_panels_r4_p45::register(reg);
    p46_gizmo_and_scaling::register(reg);
    p47_tabs_and_nesting_ui::register(reg);
    p49_tapered_ui::register(reg);
    p50_ssot_ui::register(reg);
}
