//! Scenario state carried on [`crate::world::BddWorld`] for workpiece material preset matching
//! and shared manual-override / cutting-preset Undo composition.

use chip_cam::OperationStatus;
use chip_project::ProjectDocument;
use chip_tools::Tool;

/// State carried on [`crate::world::BddWorld`] for workpiece material preset scenarios.
#[derive(Clone, Default)]
pub struct MaterialsState {
    pub starter_tool: Option<Tool>,
    pub exact_material_matches: Vec<(String, String, Option<String>)>,
    pub fallback_material_match: Option<(String, String, Option<String>)>,

    // Shared across workpiece_material_presets.feature & global_tools_and_derived_presets.feature
    pub manual_rpm_override: Option<f64>,
    pub pre_apply_project: Option<ProjectDocument>,
    pub expected_preset_id_after_undo: Option<String>,
    pub preset_id_after_undo: Option<String>,

    // Project workpiece material auto-match & selective update captures
    pub pending_material_switch: bool,
    pub effective_initial_material_id: Option<String>,
    pub op0_initial_preset: Option<String>,
    pub op1_initial_preset: Option<String>,
    pub op0_preset_after_apply: Option<String>,
    pub op0_rpm_after_apply: Option<f64>,
    pub expected_doc_rpm: Option<f64>,
    pub expected_doc_feed: Option<f64>,
    pub doc_unmatched_before: Option<(usize, usize)>,
    pub doc_updated_count: Option<usize>,
    pub doc_op0_preset_after: Option<String>,
    pub doc_op0_rpm_after: Option<f64>,
    pub doc_op0_feed_after: Option<f64>,
    pub doc_op0_status_after: Option<OperationStatus>,
    pub doc_op1_status_after: Option<OperationStatus>,
    pub doc_unmatched_after: Option<(usize, usize)>,
}
