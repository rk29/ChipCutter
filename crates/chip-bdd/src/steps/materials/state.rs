//! Scenario state carried on [`crate::world::BddWorld`] for workpiece material preset matching.

use chip_cam::OperationStatus;
use chip_tools::Tool;

/// State carried on [`crate::world::BddWorld`] for workpiece material preset scenarios.
#[derive(Default)]
pub struct MaterialsState {
    pub starter_tool: Option<Tool>,
    pub material_matches: Vec<(String, String, Option<String>)>,
    pub project_material_capture: Option<ProjectMaterialCapture>,
}

#[derive(Debug, Clone)]
pub struct ProjectMaterialCapture {
    pub effective_initial_material_id: String,
    pub op0_initial_preset: Option<String>,
    pub op1_initial_preset: Option<String>,
    pub manual_rpm_override: f64,
    pub op0_preset_after_apply: Option<String>,
    pub op0_rpm_after_apply: Option<f64>,
    pub op0_preset_after_undo: Option<String>,
    pub doc_unmatched_before: (usize, usize),
    pub doc_updated_count: usize,
    pub doc_op0_preset_after: Option<String>,
    pub doc_op0_rpm_after: Option<f64>,
    pub doc_op0_feed_after: Option<f64>,
    pub doc_op0_status_after: OperationStatus,
    pub doc_op1_status_after: OperationStatus,
    pub doc_unmatched_after: (usize, usize),
    pub expected_doc_rpm: f64,
    pub expected_doc_feed: f64,
}
