//! Phase 49 (`p49-m6`) `InProcessDriver` implementations for tapered ball-nose authoring,
//! single-fault validation rejection, and active-machine preferred tool catalog inspection.

use std::collections::BTreeMap;

use chip_machines::{build_global_tool_catalog, builtin_machine_definitions};
use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{
    CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId, derive_preset_for_material,
};

use super::InProcessDriver;
use crate::{
    driver::p49_types::{P49CoreOutcome, P49CoreRequest, P49ToolRejectOutcome},
    registry::StepError,
};

pub(crate) fn build_tapered_ball_candidate(
    project: &ProjectDocument,
    tip_diameter_mm: f64,
    taper_angle_deg: f64,
    flute_length_mm: f64,
    shank_diameter_mm: f64,
    overall_length_mm: f64,
) -> Tool {
    let next_num = project
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(0)
        + 1;
    let stickout_length_mm = (flute_length_mm + 4.0).min(overall_length_mm.max(flute_length_mm));
    Tool {
        id: ToolId(format!("p49_tapered_ball_t{next_num}")),
        tool_number: next_num,
        length_offset_number: next_num,
        diameter_offset_number: next_num,
        name: format!("T{next_num} Tapered Ball R{:.2}mm", 0.5 * tip_diameter_mm),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes: 2,
        },
        presets: Vec::new(),
    }
}

impl InProcessDriver {
    pub(super) fn p49_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        req: P49CoreRequest,
    ) -> Result<P49CoreOutcome, StepError> {
        match req {
            P49CoreRequest::AddTaperedBallTool {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            } => {
                let mut tool = build_tapered_ball_candidate(
                    project,
                    tip_diameter_mm,
                    taper_angle_deg,
                    flute_length_mm,
                    shank_diameter_mm,
                    overall_length_mm,
                );
                tool.validate().map_err(|e| {
                    StepError::Execution(format!("validate tapered ball tool: {e}"))
                })?;
                let mat = project.effective_workpiece_material();
                tool.presets
                    .push(derive_preset_for_material(&tool, &mat, None));
                project.tools.push(tool.clone());
                Ok(P49CoreOutcome::ToolAdded(tool))
            }
            P49CoreRequest::AttemptInvalidTaperedBallTool {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            } => {
                let before_len = project.tools.len();
                let tool = build_tapered_ball_candidate(
                    project,
                    tip_diameter_mm,
                    taper_angle_deg,
                    flute_length_mm,
                    shank_diameter_mm,
                    overall_length_mm,
                );
                match tool.validate() {
                    Ok(()) => Ok(P49CoreOutcome::ToolRejected(P49ToolRejectOutcome {
                        rejected: false,
                        error_message: String::new(),
                        tool_count_unchanged: project.tools.len() == before_len,
                    })),
                    Err(e) => Ok(P49CoreOutcome::ToolRejected(P49ToolRejectOutcome {
                        rejected: true,
                        error_message: e.to_string(),
                        tool_count_unchanged: project.tools.len() == before_len,
                    })),
                }
            }
            P49CoreRequest::InspectMachinePreferredTools { machine_id } => {
                let machines = builtin_machine_definitions();
                let catalog = build_global_tool_catalog(None, &machines, Some(&machine_id));
                let preferred: Vec<Tool> = catalog.preferred_tools().into_iter().cloned().collect();
                Ok(P49CoreOutcome::PreferredTools(preferred))
            }
        }
    }
}
