//! Shared JSON deserialization DTOs, domain converters, and argument formatters reused across
//! [`super::cli`] and [`super::mcp`] BDD drivers.

use std::collections::{HashMap, HashSet};

use chip_cad::{EdgeId, FaceId};
use chip_cam::{
    FixturePlatePreset, GridCoord, OperationStatus, ReachAnalysisResult, ReachHighlightEdge,
    ReachHighlightFace, ReachIssueKind, ReachSeverity,
};
use chip_project::{ProjectDocument, ProjectMachinabilityReport, ValidationDiagnostic};
use chip_sim::{SimEngineKind, SimResolution};
use chip_sketch::VectorImportUnits;
use chip_tools::FusionImportError;
use serde::Deserialize;
use serde_json::Value;

use crate::driver::DriverPlateFlipOutcome;

#[derive(Debug, Deserialize)]
pub(crate) struct ValidateReportSharedJson {
    pub(crate) passed: bool,
    pub(crate) diagnostics: Vec<ValidationDiagnostic>,
    #[serde(default)]
    pub(crate) physics: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReachFaceIssueSharedJson {
    pub(crate) face_id: Option<u32>,
    pub(crate) kind: String,
    pub(crate) severity: String,
    pub(crate) measured_value_mm: f64,
    pub(crate) limit_value_mm: f64,
    pub(crate) detail: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReachEdgeIssueSharedJson {
    pub(crate) edge_id: Option<u32>,
    pub(crate) kind: String,
    pub(crate) severity: String,
    pub(crate) measured_value_mm: f64,
    pub(crate) limit_value_mm: f64,
    pub(crate) detail: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReachReportSharedJson {
    pub(crate) tool_name: String,
    pub(crate) tool_diameter_mm: f64,
    pub(crate) tool_flute_length_mm: f64,
    pub(crate) tool_effective_reach_mm: f64,
    pub(crate) tool_stickout_length_mm: f64,
    #[serde(default)]
    pub(crate) min_internal_radius_mm: Option<f64>,
    pub(crate) has_sharp_internal_corners: bool,
    pub(crate) max_feature_depth_mm: f64,
    pub(crate) amber_count: usize,
    pub(crate) crimson_count: usize,
    pub(crate) tight_corner_count: usize,
    pub(crate) narrow_slot_count: usize,
    pub(crate) flute_exceeded_count: usize,
    pub(crate) stickout_exceeded_count: usize,
    #[serde(default)]
    pub(crate) face_issues: Vec<ReachFaceIssueSharedJson>,
    #[serde(default)]
    pub(crate) edge_issues: Vec<ReachEdgeIssueSharedJson>,
}

impl ReachReportSharedJson {
    pub(crate) fn into_reach_result(self) -> ReachAnalysisResult {
        ReachAnalysisResult {
            tool_name: self.tool_name,
            tool_diameter_mm: self.tool_diameter_mm,
            tool_flute_length_mm: self.tool_flute_length_mm,
            tool_effective_reach_mm: self.tool_effective_reach_mm,
            tool_stickout_length_mm: self.tool_stickout_length_mm,
            min_internal_radius_mm: self.min_internal_radius_mm,
            has_sharp_internal_corners: self.has_sharp_internal_corners,
            max_feature_depth_mm: self.max_feature_depth_mm,
            amber_count: self.amber_count,
            crimson_count: self.crimson_count,
            tight_corner_count: self.tight_corner_count,
            narrow_slot_count: self.narrow_slot_count,
            flute_exceeded_count: self.flute_exceeded_count,
            stickout_exceeded_count: self.stickout_exceeded_count,
            highlight_faces: self
                .face_issues
                .into_iter()
                .map(|f| ReachHighlightFace {
                    face_id: f.face_id.map(FaceId),
                    kind: parse_reach_issue_kind(&f.kind),
                    severity: parse_reach_severity(&f.severity),
                    triangles_world: Vec::new(),
                    measured_value_mm: f.measured_value_mm,
                    limit_value_mm: f.limit_value_mm,
                    detail: f.detail,
                })
                .collect(),
            highlight_edges: self
                .edge_issues
                .into_iter()
                .map(|e| ReachHighlightEdge {
                    edge_id: e.edge_id.map(EdgeId),
                    kind: parse_reach_issue_kind(&e.kind),
                    severity: parse_reach_severity(&e.severity),
                    segments_world: Vec::new(),
                    measured_value_mm: e.measured_value_mm,
                    limit_value_mm: e.limit_value_mm,
                    detail: e.detail,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct PlateFlipWizardSharedJson {
    pub(crate) preset: FixturePlatePreset,
    pub(crate) grid_pitch_mm: f64,
    pub(crate) pin_spacing_mm: f64,
    pub(crate) pin_grid_coords: Vec<[i32; 2]>,
    pub(crate) setup2_pin_grid_coords: Vec<[i32; 2]>,
    pub(crate) clamp_grid_coords: Vec<[i32; 2]>,
    pub(crate) max_flip_alignment_error_mm: f64,
    pub(crate) probed_pin_wcs: bool,
    pub(crate) emit_probe_macro: bool,
    #[serde(default)]
    pub(crate) vise_prep_setup_idx: Option<usize>,
    pub(crate) setup1_idx: usize,
    pub(crate) setup2_idx: usize,
}

impl PlateFlipWizardSharedJson {
    pub(crate) fn into_outcome(self) -> DriverPlateFlipOutcome {
        let to_coords = |v: Vec<[i32; 2]>| -> Vec<GridCoord> {
            v.into_iter().map(|[c, r]| GridCoord::new(c, r)).collect()
        };
        DriverPlateFlipOutcome {
            preset: self.preset,
            grid_pitch_mm: self.grid_pitch_mm,
            pin_spacing_mm: self.pin_spacing_mm,
            max_flip_alignment_error_mm: self.max_flip_alignment_error_mm,
            pin_grid_coords: to_coords(self.pin_grid_coords),
            setup2_pin_grid_coords: to_coords(self.setup2_pin_grid_coords),
            clamp_grid_coords: to_coords(self.clamp_grid_coords),
            vise_prep_setup_idx: self.vise_prep_setup_idx,
            setup1_idx: self.setup1_idx,
            setup2_idx: self.setup2_idx,
            probed_pin_wcs: self.probed_pin_wcs,
            emit_probe_macro: self.emit_probe_macro,
        }
    }
}

pub(crate) fn parse_reach_issue_kind(s: &str) -> ReachIssueKind {
    match s {
        "narrow_slot_blocked" => ReachIssueKind::NarrowSlotBlocked,
        "exceeds_flute_length" => ReachIssueKind::ExceedsFluteLength,
        "exceeds_stickout" => ReachIssueKind::ExceedsStickout,
        _ => ReachIssueKind::TightCorner,
    }
}

pub(crate) fn parse_reach_severity(s: &str) -> ReachSeverity {
    if s == "critical" {
        ReachSeverity::Critical
    } else {
        ReachSeverity::Warning
    }
}

pub(crate) fn sim_engine_wire_arg(engine: SimEngineKind) -> &'static str {
    match engine {
        SimEngineKind::Heightmap => "heightmap",
        SimEngineKind::TriDexel => "tri-dexel",
    }
}

pub(crate) fn sim_resolution_wire_arg(res: SimResolution) -> &'static str {
    match res {
        SimResolution::Standard => "standard",
        SimResolution::Fine => "fine",
        SimResolution::Ultra => "ultra",
    }
}

pub(crate) fn vector_units_wire_arg(units: VectorImportUnits) -> &'static str {
    match units {
        VectorImportUnits::Millimeters => "mm",
        VectorImportUnits::Inches => "in",
        VectorImportUnits::Centimeters => "cm",
        VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Inch,
        } => "auto_in",
        VectorImportUnits::AutoDetect { .. } => "auto",
    }
}

pub(crate) fn synthetic_fusion_json_error() -> FusionImportError {
    match serde_json::from_str::<serde_json::Value>("{") {
        Err(err) => FusionImportError::Json(err),
        Ok(_) => FusionImportError::MissingJsonInArchive,
    }
}

pub(crate) fn snapshot_statuses(
    project: &ProjectDocument,
) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
}

pub(crate) fn restore_unaffected_statuses(
    reloaded: &mut ProjectDocument,
    prev: &HashMap<(String, String), OperationStatus>,
    dirty_setup_ids: &HashSet<String>,
    dirty_op_ids: &HashSet<String>,
) {
    for setup in &mut reloaded.setups {
        let whole_setup_dirty = dirty_setup_ids.contains(&setup.id);
        for op in &mut setup.operations {
            if whole_setup_dirty || dirty_op_ids.contains(&op.id) {
                op.runtime_status = OperationStatus::Dirty;
            } else if let Some(status) = prev.get(&(setup.id.clone(), op.id.clone())) {
                op.runtime_status = status.clone();
            } else {
                op.runtime_status = OperationStatus::Dirty;
            }
        }
    }
}

pub(crate) fn collect_new_op_ids(before: &ProjectDocument, after: &ProjectDocument) -> Vec<String> {
    let prev_ids: HashSet<String> = before
        .setups
        .iter()
        .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
        .collect();
    after
        .setups
        .iter()
        .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
        .filter(|id| !prev_ids.contains(id))
        .collect()
}

pub(crate) fn json_string_set(val: &Value, key: &str) -> HashSet<String> {
    val.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}
