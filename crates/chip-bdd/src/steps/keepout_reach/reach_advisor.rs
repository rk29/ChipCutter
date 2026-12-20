//! Single-project tool reach inspection and Machinability Advisor BDD steps
//! (`behavior/cam/reach_and_machinability_advisor.feature`).
//!
//! Every scenario populates `world.project` directly (one project, one cutter/machine per row)
//! and routes through `world.cam_3d.advisor` with zero hidden interceptor hooks.

use chip_cad::{CadDocument, FaceId};
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode,
    MachinabilityCheckKind, MachinabilitySeverity, OperationMachinabilityReport,
    ReachAnalysisResult, ReachIssueKind, ReachSeverity, StrategyParams, WcsOriginMode,
};
use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
use chip_math::ParamLength;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, ProjectMaterialSelection};

use crate::{
    builders::{
        project::fixed_box_stock,
        tools::{flat_endmill, lollipop_endmill},
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::{StepError, StepRegistry},
    steps::{
        cam_3d::MachinabilityAdvisorState,
        params::{DeepPocketReachCutter, MachinePowerTier, SpindleStallOutcome, ToolReachFinding},
    },
    template::StepArgs,
    world::BddWorld,
};

use super::state::{FacingDepthReductionState, SingleToolReachState};

pub(super) fn register(reg: &mut StepRegistry) {
    // Reach inspection `Given` + `When` + `Then`
    reg.given(
        "tool reach inspection targets the 3D filleted pocket cutter",
        given_reach_targets_3d_filleted_pocket,
    );
    reg.given(
        "tool reach inspection targets a 2D rounded pocket and small hole sketch",
        given_reach_targets_2d_rounded_pocket_and_hole,
    );
    reg.given_param(
        "the deep pocket reach check uses a {cutter:DeepPocketReachCutter} cutter",
        given_deep_pocket_reach_cutter,
    );
    reg.when(
        "I inspect tool reach for the setup",
        when_inspect_tool_reach_for_setup,
    );
    reg.then_param(
        "tool reach inspection reports {finding:ToolReachFinding}",
        then_reach_inspection_reports_finding,
    );

    // Machinability Advisor facing deflection, spindle power tier, & deep helical bore
    reg.given(
        "the facing operation uses excessive router cut depth",
        given_facing_excessive_router_cut_depth,
    );
    reg.given_param(
        "the contour operation uses heavy slotting on a {tier:MachinePowerTier}",
        given_contour_heavy_slotting_on_tier,
    );
    reg.given(
        "the helical bore uses uncompensated deep-bore parameters",
        given_helical_bore_uncompensated_deep_params,
    );
    reg.when(
        "I reduce the facing cut depth",
        when_reduce_facing_cut_depth,
    );
    reg.then_template(
        "the {tier:MachinePowerTier} {outcome:SpindleStallOutcome}",
        then_machine_power_tier_stall_outcome,
    );
    reg.then(
        "the Machinability Advisor flags helical inner-arc overload, full-depth finish, and deep-hole chip evacuation hazards",
        then_advisor_flags_deep_helical_bore_three_hazards,
    );
}

// ── Reach Inspection `Given` Steps ───────────────────────────────────────────────────────────────

fn active_op_uses_oversized_cutter(world: &BddWorld) -> Result<bool, StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tid = project.setups[setup_idx].operations[op_idx]
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("active op tool_id".to_string()))?;
    let diameter = project
        .tool(tid)
        .map_or(6.0, |t| t.geometry.cutting_diameter_mm());
    // Contextual `larger-flat-endmill` builds >= 8mm; `smaller-flat-endmill` builds <= 3.175mm.
    Ok(diameter >= 5.0)
}

fn given_reach_targets_3d_filleted_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let fillet_r = features.fillet_radius_mm.unwrap_or(2.0);
    let fillet_face_id = features
        .fillet_face_id
        .ok_or_else(|| StepError::MissingState("ModelFeatures.fillet_face_id".to_string()))?;
    let is_oversized = active_op_uses_oversized_cutter(world)?;
    let tool_d = if is_oversized {
        2.0 * fillet_r + world.rng.f64_step("big_extra_d_mm", 1.5, 2.5, 0.5)
    } else {
        (2.0 * fillet_r - 0.8).max(1.5)
    };
    let tool = flat_endmill("ctx_reach_3d_flat", 1, tool_d)
        .flute_length(18.0)
        .stickout(25.0)
        .build();
    let tool_id = tool.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }
    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);

    world.keepout_reach.single_tool_reach = Some(SingleToolReachState {
        tool,
        fillet_face_id: Some(fillet_face_id),
        fillet_r_mm: Some(fillet_r),
        pocket_depth_mm: None,
        result: None,
    });
    Ok(())
}

fn given_reach_targets_2d_rounded_pocket_and_hole(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let is_oversized = active_op_uses_oversized_cutter(world)?;
    let fillet_r = world.rng.f64_step("reach_2d_fillet_r_mm", 1.8, 2.4, 0.2);
    let hole_d = 2.0 * fillet_r;
    let tool_d = if is_oversized {
        2.0 * fillet_r + world.rng.f64_step("big_extra_d_mm", 1.5, 2.5, 0.5)
    } else {
        (2.0 * fillet_r - 0.8).max(1.5)
    };
    let tool = flat_endmill("ctx_reach_2d_flat", 1, tool_d)
        .flute_length(18.0)
        .stickout(25.0)
        .build();
    let tool_id = tool.id.clone();

    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    let mut sk = SketchLayer::new("sk_reach_2d", "Panel", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "r1".to_string(),
        name: "Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(50.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(fillet_r),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Small Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(25.0),
            ParamLength::from_mm(15.0),
            ParamLength::from_mm(hole_d),
        ),
    });

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
        project.sketches = vec![sk];
    }
    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    world.cad_doc = Some(CadDocument::empty());

    world.keepout_reach.single_tool_reach = Some(SingleToolReachState {
        tool,
        fillet_face_id: None,
        fillet_r_mm: Some(fillet_r),
        pocket_depth_mm: None,
        result: None,
    });
    Ok(())
}

fn given_deep_pocket_reach_cutter(
    world: &mut BddWorld,
    cutter: DeepPocketReachCutter,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let depth = features.pocket_depth_mm.unwrap_or(18.0);
    let tool = match cutter {
        DeepPocketReachCutter::ShortFlute => flat_endmill("short_flute", 1, 6.0)
            .flute_length(depth - 5.0)
            .stickout(depth + 6.0)
            .build(),
        DeepPocketReachCutter::ShortStickout => flat_endmill("short_stick", 2, 6.0)
            .flute_length(depth - 5.0)
            .stickout(depth - 3.0)
            .build(),
        DeepPocketReachCutter::RelievedNeck => {
            lollipop_endmill("relieved_neck", 3, 6.0, 4.0, 5.0, depth + 2.5, depth + 7.0)
        }
    };
    let tool_id = tool.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }
    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);

    world.keepout_reach.single_tool_reach = Some(SingleToolReachState {
        tool,
        fillet_face_id: None,
        fillet_r_mm: None,
        pocket_depth_mm: Some(depth),
        result: None,
    });
    Ok(())
}

// ── Reach Inspection `When` & `Then` ─────────────────────────────────────────────────────────────

fn when_inspect_tool_reach_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(tool) = world
        .keepout_reach
        .single_tool_reach
        .as_ref()
        .map(|s| s.tool.clone())
    {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let empty = CadDocument::empty();
        let cad_doc = world.cad_doc.as_ref().unwrap_or(&empty);
        let model_ref = world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let reach = world.driver.analyze_tool_reach(
            project,
            world.active_setup_idx,
            cad_doc,
            model_ref,
            &tool,
        )?;
        world.mark_driver_exercised();
        if let Some(st) = world.keepout_reach.single_tool_reach.as_mut() {
            st.result = Some(reach);
        }
        return Ok(());
    }
    if let Some(rough_tool_id) = world
        .cam_2d
        .p45_narrow_slot_reach
        .as_ref()
        .map(|s| s.rough_tool_id.clone())
    {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let tool = project
            .tool(&rough_tool_id)
            .ok_or_else(|| StepError::MissingState(format!("tool {}", rough_tool_id.0)))?
            .clone();
        let model_ref = world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let reach = world.driver.analyze_tool_reach(
            project,
            world.active_setup_idx,
            cad_doc,
            model_ref,
            &tool,
        )?;
        world.mark_driver_exercised();
        if let Some(st) = world.cam_2d.p45_narrow_slot_reach.as_mut() {
            st.reach_result = Some(reach);
        }
        return Ok(());
    }
    Err(StepError::MissingState(
        "single_tool_reach or p45_narrow_slot_reach".to_string(),
    ))
}

/// Verifies a single-cutter tool reach analysis result matches `finding`.
/// Exposed publicly for negative unit testing.
pub fn verify_single_tool_reach_finding(
    reach: &ReachAnalysisResult,
    finding: ToolReachFinding,
    fillet_face_id: Option<FaceId>,
    fillet_r_mm: Option<f64>,
    pocket_depth_mm: Option<f64>,
) -> Result<(), StepError> {
    match finding {
        ToolReachFinding::TightCornerWarning => {
            if let Some(expected_r) = fillet_r_mm
                && reach
                    .min_internal_radius_mm
                    .is_none_or(|r| (r - expected_r).abs() > 1e-3)
            {
                return Err(StepError::Assertion(format!(
                    "3D min internal radius mismatch: expected {expected_r:.3}, got {:?}",
                    reach.min_internal_radius_mm
                )));
            }
            let face_matched = fillet_face_id.is_none_or(|fid| {
                reach.highlight_faces.iter().any(|f| {
                    f.face_id == Some(fid)
                        && f.kind == ReachIssueKind::TightCorner
                        && f.severity == ReachSeverity::Warning
                })
            });
            if reach.tight_corner_count != 1
                || reach.narrow_slot_count != 0
                || reach.crimson_count != 0
                || reach.amber_count < 1
                || !face_matched
            {
                return Err(StepError::Assertion(format!(
                    "3D oversized cutter failed expected tight-corner warning: {reach:?}"
                )));
            }
            Ok(())
        }
        ToolReachFinding::TightCornersAndBlockedHole => {
            if reach.tight_corner_count != 4
                || reach.narrow_slot_count != 1
                || reach.amber_count != 4
                || reach.crimson_count != 1
            {
                return Err(StepError::Assertion(format!(
                    "2D oversized cutter expected 4 tight corners & 1 blocked hole, got {reach:?}"
                )));
            }
            Ok(())
        }
        ToolReachFinding::FluteLengthWarning => {
            if let Some(depth) = pocket_depth_mm
                && (reach.max_feature_depth_mm - depth).abs() > 1e-6
            {
                return Err(StepError::Assertion(format!(
                    "short-flute max feature depth {:.3} != expected {depth:.3}",
                    reach.max_feature_depth_mm
                )));
            }
            if reach.flute_exceeded_count < 1
                || reach.stickout_exceeded_count != 0
                || reach.crimson_count != 0
                || reach.amber_count < 1
            {
                return Err(StepError::Assertion(format!(
                    "short-flute cutter expected flute-length warning only, got {reach:?}"
                )));
            }
            Ok(())
        }
        ToolReachFinding::CriticalStickoutError => {
            if reach.stickout_exceeded_count < 1 || reach.crimson_count < 1 {
                return Err(StepError::Assertion(format!(
                    "short-stickout cutter expected critical stickout error, got {reach:?}"
                )));
            }
            Ok(())
        }
        ToolReachFinding::ZeroIssues => {
            if reach.tight_corner_count != 0
                || reach.narrow_slot_count != 0
                || reach.flute_exceeded_count != 0
                || reach.stickout_exceeded_count != 0
                || reach.amber_count != 0
                || reach.crimson_count != 0
            {
                return Err(StepError::Assertion(format!(
                    "expected zero reach issues, got {reach:?}"
                )));
            }
            Ok(())
        }
    }
}

fn then_reach_inspection_reports_finding(
    world: &mut BddWorld,
    finding: ToolReachFinding,
) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .single_tool_reach
        .as_ref()
        .ok_or_else(|| StepError::MissingState("single_tool_reach".to_string()))?;
    let reach = st
        .result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("single_tool_reach.result".to_string()))?;
    verify_single_tool_reach_finding(
        reach,
        finding,
        st.fillet_face_id,
        st.fillet_r_mm,
        st.pocket_depth_mm,
    )
}

// ── Machinability Advisor: Facing Deflection, Spindle Power Tier & Deep Helical Bore ─────────────

fn given_facing_excessive_router_cut_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let air = builtin_carvera_air_machine();
    let t2 = air
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();

    let agg_stepdown = world.rng.f64_step("agg_facing_stepdown_mm", 4.1, 4.8, 0.1);
    let agg_stepover = world
        .rng
        .f64_step("agg_facing_stepover_mm", 0.50, 0.60, 0.02);
    let red_stepdown = world
        .rng
        .f64_step("red_facing_stepdown_mm", 1.8, 2.05, 0.05);
    let red_stepover = world
        .rng
        .f64_step("red_facing_stepover_mm", 0.26, 0.30, 0.02);

    {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = fixed_box_stock(80.0, 25.0, 20.2, 0.0);
    }
    let t2_id = t2.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.machine_id = Some(air.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        project.ensure_tool_embedded(&t2);
    }
    {
        let op = active_op_mut(world)?;
        op.name = "Face Stock".to_string();
        op.tool_id = Some(t2_id);
        op.preset_id = Some("carvera_al6061_deep".to_string());
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.08);
        op.passes.max_stepdown = ParamLength::from_mm(agg_stepdown);
        if let StrategyParams::Facing(p) = op.strategy_mut() {
            p.stepover = ParamLength::from_mm(agg_stepover);
        }
    }

    world.keepout_reach.facing_depth_reduction = Some(FacingDepthReductionState {
        reduced_stepdown_mm: red_stepdown,
        reduced_stepover_mm: red_stepover,
    });
    world.keepout_reach.advisor_require_ok_severity = true;
    world.keepout_reach.advisor_require_zero_warnings = false;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine: air,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });
    Ok(())
}

fn when_reduce_facing_cut_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let red = world
        .keepout_reach
        .facing_depth_reduction
        .ok_or_else(|| StepError::MissingState("facing_depth_reduction".to_string()))?;
    let op = active_op_mut(world)?;
    op.passes.max_stepdown = ParamLength::from_mm(red.reduced_stepdown_mm);
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.stepover = ParamLength::from_mm(red.reduced_stepover_mm);
    }
    Ok(())
}

fn given_contour_heavy_slotting_on_tier(
    world: &mut BddWorld,
    tier: MachinePowerTier,
) -> Result<(), StepError> {
    let milo = builtin_milo_1_5_machine();
    let machine = match tier {
        MachinePowerTier::LowerPowerMachine => builtin_carvera_z1_machine(),
        MachinePowerTier::HigherPowerMill => milo.clone(),
    };
    let em6 = milo
        .tools
        .iter()
        .find(|t| t.tool_number == 1)
        .ok_or_else(|| StepError::Execution("Milo missing T1".to_string()))?
        .clone();

    let slot_stepdown = world.rng.f64_step("slot_stepdown_mm", 2.8, 3.6, 0.2);
    let slot_feed = world.rng.f64_step("slot_feed_mm_min", 780.0, 880.0, 20.0);

    let em6_id = em6.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
        project.ensure_tool_embedded(&em6);
    }
    {
        let op = active_op_mut(world)?;
        op.name = "Full Slot".to_string();
        op.tool_id = Some(em6_id);
        op.preset_id = None;
        op.feed_overrides.spindle_rpm = Some(12_000.0);
        op.feed_overrides.cutting_feed_mm_min = Some(slot_feed);
        op.passes.max_stepdown = ParamLength::from_mm(slot_stepdown);
    }

    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });
    Ok(())
}

/// Verifies whether an operation machinability report flags a `Critical` `SpindlePowerStall`.
/// Exposed publicly for negative unit testing.
pub fn verify_spindle_power_tier_outcome(
    op_report: &OperationMachinabilityReport,
    tier: MachinePowerTier,
    outcome: SpindleStallOutcome,
) -> Result<(), StepError> {
    let has_critical_stall = op_report.findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::SpindlePowerStall
            && f.severity == MachinabilitySeverity::Critical
    });
    let has_any_stall = op_report
        .findings
        .iter()
        .any(|f| f.kind == MachinabilityCheckKind::SpindlePowerStall);

    match outcome {
        SpindleStallOutcome::FlagsCriticalStall => {
            if op_report.severity != MachinabilitySeverity::Critical || !has_critical_stall {
                return Err(StepError::Assertion(format!(
                    "{tier:?} expected Critical SpindlePowerStall, got {:?}",
                    op_report.findings
                )));
            }
            Ok(())
        }
        SpindleStallOutcome::ReportsNoStall => {
            if has_any_stall {
                return Err(StepError::Assertion(format!(
                    "{tier:?} should NOT flag SpindlePowerStall, got {:?}",
                    op_report.findings
                )));
            }
            Ok(())
        }
    }
}

fn then_machine_power_tier_stall_outcome(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tier: MachinePowerTier = args.param("tier")?;
    let outcome: SpindleStallOutcome = args.param("outcome")?;
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let op_report = st
        .initial_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor.initial_report".to_string()))?;
    verify_spindle_power_tier_outcome(op_report, tier, outcome)
}

fn given_helical_bore_uncompensated_deep_params(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let machine = builtin_carvera_air_machine();
    let t2 = machine
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();

    let bore_d = world.rng.f64_step("bore_diam_mm", 4.8, 5.2, 0.1);
    let bore_depth = world.rng.f64_step("bore_depth_mm", 19.6, 21.6, 0.4);

    let setup_id = {
        let setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = fixed_box_stock(40.0, 40.0, bore_depth, 0.0);
        setup.id.clone()
    };

    let mut sk = SketchLayer::new("sk_holes", "Holes", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "c1".to_string(),
        name: "Deep Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(bore_d),
        ),
    });

    let t2_id = t2.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        project.tools = machine.tools.clone();
        project.sketches = vec![sk];
    }
    {
        let op = active_op_mut(world)?;
        op.name = "Deep Helical Bore".to_string();
        op.tool_id = Some(t2_id);
        op.preset_id = Some("carvera_al6061_deep".to_string());
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bore_depth);
        op.selections = vec![GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_holes".to_string(),
            entity_id: "c1".to_string(),
            reverse: false,
            side_flip: false,
        }];
        if let StrategyParams::DrillBore(p) = op.strategy_mut() {
            p.mode = HoleMachiningMode::HelicalBore;
            p.bore_finish_pass = true;
            p.bore_inner_arc_feed_comp = false;
            p.bore_chip_clear_depth = None;
        }
    }

    let _ = setup_idx;
    world.keepout_reach.advisor_require_ok_severity = true;
    world.keepout_reach.advisor_require_zero_warnings = true;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: true,
        initial_setup_report: None,
        after_setup_report: None,
    });
    Ok(())
}

/// Verifies a deep helical bore machinability report flags `HelicalInnerArcOverload`,
/// `DeepBoreFullDepthFinish` (both Critical) and `DeepHoleChipEvacuation` (Warning).
/// Exposed publicly for negative unit testing.
pub fn verify_deep_helical_bore_three_hazards(
    op_report: &OperationMachinabilityReport,
) -> Result<(), StepError> {
    let findings = &op_report.findings;
    if op_report.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "expected Critical initial bore severity, got {:?}",
            op_report.severity
        )));
    }
    let has_inner_arc = findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::HelicalInnerArcOverload
            && f.severity == MachinabilitySeverity::Critical
    });
    let has_full_finish = findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::DeepBoreFullDepthFinish
            && f.severity == MachinabilitySeverity::Critical
    });
    let has_chip_evac = findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::DeepHoleChipEvacuation
            && f.severity == MachinabilitySeverity::Warning
    });
    if !(has_inner_arc && has_full_finish && has_chip_evac) {
        return Err(StepError::Assertion(format!(
            "missing expected helical bore hazards (inner_arc={has_inner_arc}, full_finish={has_full_finish}, chip_evac={has_chip_evac}): {findings:?}"
        )));
    }
    Ok(())
}

fn then_advisor_flags_deep_helical_bore_three_hazards(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let initial = st
        .initial_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor.initial_report".to_string()))?;
    verify_deep_helical_bore_three_hazards(initial)
}
