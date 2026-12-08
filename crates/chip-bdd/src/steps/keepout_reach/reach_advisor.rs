//! Tool reach inspection and Machinability Advisor BDD steps:
//! scenarios A1–A4 (tight concave corner & blocked hole reach, deep pocket LOC/stickout &
//! relieved-neck reach, spindle-power stall & cut-depth deflection advisor, and deep helical
//! bore hazards & recommended auto-fixes).

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode,
    MachinabilityCheckKind, MachinabilitySeverity, Operation, OperationKind, ReachIssueKind,
    ReachSeverity, Setup, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, ProjectMaterialSelection};

use crate::{
    builders::tools::lollipop_endmill,
    registry::{StepError, StepRegistry},
    steps::{
        common::{flat_endmill, make_single_setup_project},
        params::{MachinePowerTier, SpindleStallOutcome, ToolReachFinding},
    },
    template::StepArgs,
    world::BddWorld,
};

use super::{
    fixtures::{build_filleted_l_plate_step, zero_margin_setup},
    state::{
        AdvisorHelicalBoreState, AdvisorMachineSlot, AdvisorPowerDepthState, ReachCornerHoleState,
        ReachDepthNeckState,
    },
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Shared canonical reach inspection steps
    reg.when(
        "I inspect tool reach for the setup",
        when_inspect_tool_reach_for_setup,
    );
    reg.then_param(
        "tool reach inspection reports {finding:ToolReachFinding}",
        then_reach_inspection_reports_finding,
    );

    // A1
    reg.given(
        "a 3D pocket with a tight concave corner fillet and a 2D sketch with rounded corners and a small hole",
        given_reach_corner_and_hole,
    );

    // A2
    reg.given(
        "a deep 3D pocket exceeding a standard cutter's flute length and stickout",
        given_reach_deep_pocket,
    );

    // A3
    reg.given(
        "a facing operation with excessive cut depth on a desktop router and a heavy slotting operation evaluated on both a lower-power machine and a higher-power mill",
        given_advisor_power_and_depth,
    );
    reg.when(
        "I reduce the facing cut depth",
        when_reduce_facing_cut_depth,
    );
    reg.when_param(
        "I select the {tier:MachinePowerTier} profile for the setup",
        when_select_machine_power_tier,
    );
    reg.then_template(
        "the {tier:MachinePowerTier} {outcome:SpindleStallOutcome}",
        then_machine_power_tier_stall_outcome,
    );

    // A4
    reg.given(
        "a deep helical bore operation in aluminum without inner-arc feed compensation, with a full-depth finish pass, and without chip-clearing retracts",
        given_advisor_deep_helical_bore,
    );
}

fn then_reach_inspection_reports_finding(
    world: &mut BddWorld,
    finding: ToolReachFinding,
) -> Result<(), StepError> {
    match finding {
        ToolReachFinding::ZeroIssues => then_reach_reports_zero_issues(world),
        ToolReachFinding::CriticalStickoutError => then_reach_short_stickout_error(world),
        ToolReachFinding::FluteLengthWarning => then_reach_short_flute_warning(world),
        ToolReachFinding::TightCornersAndBlockedHole => {
            then_reach_oversized_flags_corners_and_hole(world)
        }
    }
}

fn then_machine_power_tier_stall_outcome(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tier: MachinePowerTier = args.param("tier")?;
    let outcome: SpindleStallOutcome = args.param("outcome")?;
    match (tier, outcome) {
        (MachinePowerTier::LowerPowerMachine, SpindleStallOutcome::FlagsCriticalStall) => {
            then_advisor_lower_power_flags_stall(world)
        }
        (MachinePowerTier::HigherPowerMill, SpindleStallOutcome::ReportsNoStall) => {
            then_advisor_higher_power_no_stall(world)
        }
        (MachinePowerTier::LowerPowerMachine, SpindleStallOutcome::ReportsNoStall) => {
            if then_advisor_lower_power_flags_stall(world).is_ok() {
                Err(StepError::Assertion(
                    "lower-power machine flagged a critical spindle-power stall, expected none"
                        .to_string(),
                ))
            } else {
                Ok(())
            }
        }
        (MachinePowerTier::HigherPowerMill, SpindleStallOutcome::FlagsCriticalStall) => {
            if then_advisor_higher_power_no_stall(world).is_ok() {
                Err(StepError::Assertion(
                    "higher-power mill reported no spindle-power stall, expected critical stall"
                        .to_string(),
                ))
            } else {
                Ok(())
            }
        }
    }
}

fn when_select_machine_power_tier(
    world: &mut BddWorld,
    tier: MachinePowerTier,
) -> Result<(), StepError> {
    match tier {
        MachinePowerTier::HigherPowerMill => when_select_higher_power_mill(world),
        MachinePowerTier::LowerPowerMachine => when_select_lower_power_machine(world),
    }
}

fn when_inspect_tool_reach_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if world.keepout_reach.reach_corner_hole.is_some() {
        when_inspect_reach_oversized(world)?;
        when_inspect_reach_smaller(world)?;
        return Ok(());
    }
    if world.keepout_reach.reach_depth_neck.is_some() {
        when_inspect_reach_short_flute(world)?;
        when_inspect_reach_short_stickout(world)?;
        when_inspect_reach_relieved_neck(world)?;
        return Ok(());
    }
    Err(StepError::MissingState(
        "reach_corner_hole or reach_depth_neck".to_string(),
    ))
}

pub(super) fn try_run_advisor(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if let Some(slot) = world
        .keepout_reach
        .advisor_power_depth
        .as_ref()
        .map(|s| s.active_slot)
    {
        return Some(match slot {
            AdvisorMachineSlot::FacingInitial => when_run_advisor_facing_initial(world),
            AdvisorMachineSlot::FacingReduced => when_rerun_advisor_facing_reduced(world),
            AdvisorMachineSlot::LowerPower => when_run_advisor_slotting_lower_power(world),
            AdvisorMachineSlot::HigherPower => when_run_advisor_slotting_higher_power(world),
        });
    }
    if world.keepout_reach.advisor_helical_bore.is_some() {
        return Some(when_run_advisor_deep_helical_bore(world));
    }
    None
}

pub(super) fn try_apply_advisor_fixes(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.keepout_reach.advisor_helical_bore.is_some() {
        return Some(when_apply_advisor_fixes_deep_helical_bore(world));
    }
    None
}

fn when_select_lower_power_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    st.active_slot = AdvisorMachineSlot::LowerPower;
    Ok(())
}

fn when_select_higher_power_mill(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    st.active_slot = AdvisorMachineSlot::HigherPower;
    Ok(())
}

// ── Scenario A1: Tool reach inspection for tight concave corners & blocked holes ─────────────────

fn given_reach_corner_and_hole(world: &mut BddWorld) -> Result<(), StepError> {
    let fillet_r = world.rng.f64_step("fillet_radius_mm", 1.8, 2.4, 0.2);
    let pocket_depth = world.rng.f64_step("pocket_depth_mm", 8.0, 12.0, 1.0);
    let big_d = 2.0 * fillet_r + world.rng.f64_step("big_extra_d_mm", 1.5, 2.5, 0.5);
    let small_d = (2.0 * fillet_r - 0.8).max(1.5);
    let hole_d = 2.0 * fillet_r;

    let (doc_3d, step_bytes, fillet_face_id) =
        build_filleted_l_plate_step("reach_corner.step", fillet_r, pocket_depth)?;
    let (setup_3d, rs_3d) = zero_margin_setup(&doc_3d)?;

    let mut sk = SketchLayer::new("sk_1", "Panel", "setup_1");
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

    let setup_2d = Setup::new("setup_1", "Pure 2D", WorkOffsetSlot::G54);
    let rs_2d = setup_2d
        .resolve_with_sketches(
            &CadDocument::empty(),
            &[sk.clone()],
            DisplayUnit::Millimeter,
        )
        .map_err(|e| StepError::Execution(format!("resolve 2d reach setup: {e}")))?;

    let big_tool = flat_endmill("big_flat", 1, big_d)
        .flute_length(18.0)
        .stickout(25.0)
        .build();
    let small_tool = flat_endmill("small_flat", 2, small_d)
        .flute_length(18.0)
        .stickout(25.0)
        .build();

    world.keepout_reach.reach_corner_hole = Some(ReachCornerHoleState {
        doc_3d,
        step_bytes,
        fillet_face_id,
        setup_3d,
        rs_3d,
        sketch_2d: sk,
        setup_2d,
        rs_2d,
        fillet_r_mm: fillet_r,
        big_tool,
        small_tool,
        res_3d_big: None,
        res_3d_small: None,
        res_2d_big: None,
        res_2d_small: None,
    });
    Ok(())
}

fn inspect_reach_corner_and_hole_for_tool(
    world: &mut BddWorld,
    use_oversized: bool,
) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .reach_corner_hole
        .take()
        .ok_or_else(|| StepError::MissingState("reach_corner_hole".to_string()))?;

    let tool = if use_oversized {
        st.big_tool.clone()
    } else {
        st.small_tool.clone()
    };
    let model_ref = Some(("reach_corner.step", st.step_bytes.as_slice()));
    let proj_3d = make_single_setup_project(
        "Reach 3D",
        model_ref,
        st.setup_3d.clone(),
        Vec::new(),
        vec![st.big_tool.clone(), st.small_tool.clone()],
        Vec::new(),
    );
    let res_3d = world
        .driver
        .analyze_tool_reach(&proj_3d, 0, &st.doc_3d, model_ref, &tool)?;

    let empty = CadDocument::empty();
    let proj_2d = make_single_setup_project(
        "Reach 2D",
        None,
        st.setup_2d.clone(),
        vec![st.sketch_2d.clone()],
        vec![st.big_tool.clone(), st.small_tool.clone()],
        Vec::new(),
    );
    let res_2d = world
        .driver
        .analyze_tool_reach(&proj_2d, 0, &empty, None, &tool)?;

    if use_oversized {
        st.res_3d_big = Some(res_3d);
        st.res_2d_big = Some(res_2d);
    } else {
        st.res_3d_small = Some(res_3d);
        st.res_2d_small = Some(res_2d);
    }
    world.mark_driver_exercised();
    world.keepout_reach.reach_corner_hole = Some(st);
    Ok(())
}

fn when_inspect_reach_oversized(world: &mut BddWorld) -> Result<(), StepError> {
    inspect_reach_corner_and_hole_for_tool(world, true)
}

fn when_inspect_reach_smaller(world: &mut BddWorld) -> Result<(), StepError> {
    inspect_reach_corner_and_hole_for_tool(world, false)
}

fn then_reach_oversized_flags_corners_and_hole(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .reach_corner_hole
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_corner_hole".to_string()))?;
    let r3_big = st
        .res_3d_big
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_3d_big".to_string()))?;
    let r2_big = st
        .res_2d_big
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_2d_big".to_string()))?;

    // 3D pocket concave fillet
    if r3_big
        .min_internal_radius_mm
        .is_none_or(|r| (r - st.fillet_r_mm).abs() > 1e-3)
    {
        return Err(StepError::Assertion(format!(
            "3D min internal radius mismatch: expected {:.3}, got {:?}",
            st.fillet_r_mm, r3_big.min_internal_radius_mm
        )));
    }
    if r3_big.tight_corner_count != 1
        || r3_big.narrow_slot_count != 0
        || r3_big.crimson_count != 0
        || r3_big.amber_count < 1
        || !r3_big.highlight_faces.iter().any(|f| {
            f.face_id == Some(st.fillet_face_id)
                && f.kind == ReachIssueKind::TightCorner
                && f.severity == ReachSeverity::Warning
        })
    {
        return Err(StepError::Assertion(format!(
            "3D oversized cutter failed expected tight-corner warning: {r3_big:?}"
        )));
    }

    // 2D rounded rectangle (4 corners) + small circle (1 blocked hole)
    if r2_big.tight_corner_count != 4
        || r2_big.narrow_slot_count != 1
        || r2_big.amber_count != 4
        || r2_big.crimson_count != 1
    {
        return Err(StepError::Assertion(format!(
            "2D oversized cutter expected 4 tight corners & 1 blocked hole, got {r2_big:?}"
        )));
    }
    Ok(())
}

fn then_reach_smaller_clears_all_issues(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .reach_corner_hole
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_corner_hole".to_string()))?;
    let r3_small = st
        .res_3d_small
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_3d_small".to_string()))?;
    let r2_small = st
        .res_2d_small
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_2d_small".to_string()))?;

    if r3_small.tight_corner_count != 0 || r3_small.amber_count != 0 || r3_small.crimson_count != 0
    {
        return Err(StepError::Assertion(format!(
            "3D smaller cutter should have 0 reach issues, got {r3_small:?}"
        )));
    }
    if r2_small.tight_corner_count != 0
        || r2_small.narrow_slot_count != 0
        || r2_small.amber_count != 0
        || r2_small.crimson_count != 0
    {
        return Err(StepError::Assertion(format!(
            "2D smaller cutter should clear all tight corners and hole, got {r2_small:?}"
        )));
    }
    Ok(())
}

// ── Scenario A2: Tool reach inspection for deep pocket LOC, stickout & relieved neck ─────────────

fn given_reach_deep_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let depth = world.rng.f64_step("deep_pocket_depth_mm", 16.0, 22.0, 2.0);
    let (doc, step_bytes, _fillet_face_id) =
        build_filleted_l_plate_step("reach_deep.step", 4.0, depth)?;
    let (setup, rs) = zero_margin_setup(&doc)?;

    let short_flute = flat_endmill("short_flute", 1, 6.0)
        .flute_length(depth - 5.0)
        .stickout(depth + 6.0)
        .build();
    let short_stickout = flat_endmill("short_stick", 2, 6.0)
        .flute_length(depth - 5.0)
        .stickout(depth - 3.0)
        .build();
    let relieved = lollipop_endmill("relieved_neck", 2, 6.0, 4.0, 5.0, depth + 2.5, depth + 7.0);

    world.keepout_reach.reach_depth_neck = Some(ReachDepthNeckState {
        doc,
        step_bytes,
        setup,
        rs,
        pocket_depth_mm: depth,
        short_flute_tool: short_flute,
        short_stickout_tool: short_stickout,
        relieved_tool: relieved,
        res_flute: None,
        res_stickout: None,
        res_relieved: None,
    });
    Ok(())
}

enum DeepPocketToolChoice {
    ShortFlute,
    ShortStickout,
    RelievedNeck,
}

fn inspect_deep_pocket_reach_for_tool(
    world: &mut BddWorld,
    choice: DeepPocketToolChoice,
) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .reach_depth_neck
        .take()
        .ok_or_else(|| StepError::MissingState("reach_depth_neck".to_string()))?;

    let model_ref = Some(("reach_deep.step", st.step_bytes.as_slice()));
    let proj = make_single_setup_project(
        "Reach Deep Pocket",
        model_ref,
        st.setup.clone(),
        Vec::new(),
        vec![
            st.short_flute_tool.clone(),
            st.short_stickout_tool.clone(),
            st.relieved_tool.clone(),
        ],
        Vec::new(),
    );

    match choice {
        DeepPocketToolChoice::ShortFlute => {
            st.res_flute = Some(world.driver.analyze_tool_reach(
                &proj,
                0,
                &st.doc,
                model_ref,
                &st.short_flute_tool,
            )?);
        }
        DeepPocketToolChoice::ShortStickout => {
            st.res_stickout = Some(world.driver.analyze_tool_reach(
                &proj,
                0,
                &st.doc,
                model_ref,
                &st.short_stickout_tool,
            )?);
        }
        DeepPocketToolChoice::RelievedNeck => {
            st.res_relieved = Some(world.driver.analyze_tool_reach(
                &proj,
                0,
                &st.doc,
                model_ref,
                &st.relieved_tool,
            )?);
        }
    }
    world.mark_driver_exercised();
    world.keepout_reach.reach_depth_neck = Some(st);
    Ok(())
}

fn when_inspect_reach_short_flute(world: &mut BddWorld) -> Result<(), StepError> {
    inspect_deep_pocket_reach_for_tool(world, DeepPocketToolChoice::ShortFlute)
}

fn when_inspect_reach_short_stickout(world: &mut BddWorld) -> Result<(), StepError> {
    inspect_deep_pocket_reach_for_tool(world, DeepPocketToolChoice::ShortStickout)
}

fn when_inspect_reach_relieved_neck(world: &mut BddWorld) -> Result<(), StepError> {
    inspect_deep_pocket_reach_for_tool(world, DeepPocketToolChoice::RelievedNeck)
}

fn then_reach_short_flute_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .reach_depth_neck
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_depth_neck".to_string()))?;
    let r_loc = st
        .res_flute
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_flute".to_string()))?;

    if (r_loc.max_feature_depth_mm - st.pocket_depth_mm).abs() > 1e-6
        || r_loc.flute_exceeded_count < 1
        || r_loc.stickout_exceeded_count != 0
        || r_loc.crimson_count != 0
        || r_loc.amber_count < 1
    {
        return Err(StepError::Assertion(format!(
            "short-flute cutter expected flute-length warning only, got {r_loc:?}"
        )));
    }
    Ok(())
}

fn then_reach_short_stickout_error(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .reach_depth_neck
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_depth_neck".to_string()))?;
    let r_stick = st
        .res_stickout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_stickout".to_string()))?;

    if r_stick.stickout_exceeded_count < 1 || r_stick.crimson_count < 1 {
        return Err(StepError::Assertion(format!(
            "short-stickout cutter expected critical stickout error, got {r_stick:?}"
        )));
    }
    Ok(())
}

fn then_reach_relieved_neck_clears_all(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .reach_depth_neck
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reach_depth_neck".to_string()))?;
    let r_rel = st
        .res_relieved
        .as_ref()
        .ok_or_else(|| StepError::MissingState("res_relieved".to_string()))?;

    if r_rel.flute_exceeded_count != 0
        || r_rel.stickout_exceeded_count != 0
        || r_rel.amber_count != 0
        || r_rel.crimson_count != 0
    {
        return Err(StepError::Assertion(format!(
            "relieved-neck cutter expected zero reach issues, got {r_rel:?}"
        )));
    }
    Ok(())
}

// ── Scenario A3: Machinability Advisor spindle-power stall & cut-depth deflection ────────────────

fn given_advisor_power_and_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let air = builtin_carvera_air_machine();
    let z1 = builtin_carvera_z1_machine();
    let milo = builtin_milo_1_5_machine();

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
    let slot_stepdown = world.rng.f64_step("slot_stepdown_mm", 2.8, 3.6, 0.2);
    let slot_feed = world.rng.f64_step("slot_feed_mm_min", 780.0, 880.0, 20.0);

    let t2 = air
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();
    let mut facing_proj = ProjectDocument::new("Facing Deflection");
    facing_proj.machine_id = Some(air.id.clone());
    facing_proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    facing_proj.tools = vec![t2.clone()];
    facing_proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    facing_proj.setups[0].stock = crate::steps::common::fixed_box_stock(80.0, 25.0, 20.2);
    let mut op_face = Operation::new("op_face", "Face Stock", OperationKind::Facing);
    op_face.tool_id = Some(t2.id.clone());
    op_face.preset_id = Some("carvera_al6061_deep".to_string());
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.08);
    op_face.passes.max_stepdown = ParamLength::from_mm(agg_stepdown);
    if let StrategyParams::Facing(p) = op_face.strategy_mut() {
        p.stepover = ParamLength::from_mm(agg_stepover);
    }
    facing_proj.setups[0].operations.push(op_face);

    let em6 = milo
        .tools
        .iter()
        .find(|t| t.tool_number == 1)
        .ok_or_else(|| StepError::Execution("Milo missing T1".to_string()))?
        .clone();
    let mut slotting_proj = ProjectDocument::new("Heavy Slotting");
    slotting_proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    slotting_proj.tools = vec![em6.clone()];
    let mut op_slot = Operation::new("op_slot", "Full Slot", OperationKind::Contour2D);
    op_slot.tool_id = Some(em6.id.clone());
    op_slot.feed_overrides.spindle_rpm = Some(12_000.0);
    op_slot.feed_overrides.cutting_feed_mm_min = Some(slot_feed);
    op_slot.passes.max_stepdown = ParamLength::from_mm(slot_stepdown);
    slotting_proj.setups[0].operations.push(op_slot);

    world.keepout_reach.advisor_power_depth = Some(AdvisorPowerDepthState {
        air,
        z1,
        milo,
        active_slot: AdvisorMachineSlot::FacingInitial,
        facing_proj,
        reduced_stepdown_mm: red_stepdown,
        reduced_stepover_mm: red_stepover,
        slotting_proj,
        rep_face_bad: None,
        rep_face_ok: None,
        rep_z1: None,
        rep_milo: None,
    });
    Ok(())
}

fn when_run_advisor_facing_initial(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .advisor_power_depth
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;

    st.rep_face_bad = Some(
        world
            .driver
            .analyze_machinability(&st.facing_proj, &st.air, None)?,
    );
    world.mark_driver_exercised();
    world.keepout_reach.advisor_power_depth = Some(st);
    Ok(())
}

fn when_reduce_facing_cut_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;

    st.facing_proj.setups[0].operations[0].passes.max_stepdown =
        ParamLength::from_mm(st.reduced_stepdown_mm);
    if let StrategyParams::Facing(p) = st.facing_proj.setups[0].operations[0].strategy_mut() {
        p.stepover = ParamLength::from_mm(st.reduced_stepover_mm);
    }
    st.active_slot = AdvisorMachineSlot::FacingReduced;
    Ok(())
}

fn when_rerun_advisor_facing_reduced(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .advisor_power_depth
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;

    st.rep_face_ok = Some(
        world
            .driver
            .analyze_machinability(&st.facing_proj, &st.air, None)?,
    );
    world.mark_driver_exercised();
    world.keepout_reach.advisor_power_depth = Some(st);
    Ok(())
}

fn when_run_advisor_slotting_lower_power(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .advisor_power_depth
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;

    st.rep_z1 = Some(
        world
            .driver
            .analyze_machinability(&st.slotting_proj, &st.z1, None)?,
    );
    world.mark_driver_exercised();
    world.keepout_reach.advisor_power_depth = Some(st);
    Ok(())
}

fn when_run_advisor_slotting_higher_power(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .advisor_power_depth
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;

    st.rep_milo = Some(
        world
            .driver
            .analyze_machinability(&st.slotting_proj, &st.milo, None)?,
    );
    world.mark_driver_exercised();
    world.keepout_reach.advisor_power_depth = Some(st);
    Ok(())
}

fn then_advisor_facing_initial_critical(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    let rep_bad = st
        .rep_face_bad
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_face_bad".to_string()))?;

    if rep_bad.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "aggressive facing expected Critical severity, got {:?}",
            rep_bad.severity
        )));
    }
    Ok(())
}

fn then_advisor_facing_reduced_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    let rep_ok = st
        .rep_face_ok
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_face_ok".to_string()))?;

    if rep_ok.severity != MachinabilitySeverity::Ok {
        return Err(StepError::Assertion(format!(
            "reduced cut-depth facing expected Ok severity, got {:?}",
            rep_ok.severity
        )));
    }
    Ok(())
}

fn then_advisor_lower_power_flags_stall(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    let rep_z1 = st
        .rep_z1
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_z1".to_string()))?;

    let z1_stall = rep_z1.setups[0].operations[0].findings.iter().any(|f| {
        f.kind == MachinabilityCheckKind::SpindlePowerStall
            && f.severity == MachinabilitySeverity::Critical
    });
    if rep_z1.severity != MachinabilitySeverity::Critical || !z1_stall {
        return Err(StepError::Assertion(format!(
            "lower-power machine expected Critical SpindlePowerStall, got {:?}",
            rep_z1.setups[0].operations[0].findings
        )));
    }
    Ok(())
}

fn then_advisor_higher_power_no_stall(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_power_depth
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_power_depth".to_string()))?;
    let rep_milo = st
        .rep_milo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_milo".to_string()))?;

    let milo_stall = rep_milo.setups[0].operations[0]
        .findings
        .iter()
        .any(|f| f.kind == MachinabilityCheckKind::SpindlePowerStall);
    if milo_stall {
        return Err(StepError::Assertion(
            "higher-power mill should NOT flag SpindlePowerStall".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario A4: Deep helical bore hazards & applying all recommended fixes ──────────────────────

fn given_advisor_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = builtin_carvera_air_machine();
    let t2 = machine
        .tools
        .iter()
        .find(|t| t.tool_number == 2)
        .ok_or_else(|| StepError::Execution("Carvera Air missing T2".to_string()))?
        .clone();

    let bore_d = world.rng.f64_step("bore_diam_mm", 4.8, 5.2, 0.1);
    let bore_depth = world.rng.f64_step("bore_depth_mm", 19.6, 21.6, 0.4);

    let mut sk = SketchLayer::new("sk_holes", "Holes", "setup_1");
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

    let mut setup = Setup::new("setup_1", "Deep Bore Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = crate::steps::common::fixed_box_stock(40.0, 40.0, bore_depth);

    let mut op = Operation::new("op_bore_bad", "Deep Helical Bore", OperationKind::DrillBore);
    op.tool_id = Some(t2.id.clone());
    op.preset_id = Some("carvera_al6061_deep".to_string());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bore_depth);
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_holes".to_string(),
        entity_id: "c1".to_string(),
        reverse: false,
        side_flip: false,
    });
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_finish_pass = true;
        p.bore_inner_arc_feed_comp = false;
        p.bore_chip_clear_depth = None;
    }
    setup.operations = vec![op];

    let mut project = ProjectDocument::new("Deep Helical Bore Advisor");
    project.machine_id = Some(machine.id.clone());
    project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    project.tools = machine.tools.clone();
    project.setups = vec![setup];
    project.sketches = vec![sk];

    world.keepout_reach.advisor_helical_bore = Some(AdvisorHelicalBoreState {
        machine,
        project,
        rep_initial: None,
        rep_fixed: None,
    });
    Ok(())
}

fn when_run_advisor_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .advisor_helical_bore
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_helical_bore".to_string()))?;

    let rep = world
        .driver
        .analyze_machinability(&st.project, &st.machine, None)?;
    world.mark_driver_exercised();
    st.rep_initial = rep.setups.into_iter().next();
    world.keepout_reach.advisor_helical_bore = Some(st);
    Ok(())
}

fn when_apply_advisor_fixes_deep_helical_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .advisor_helical_bore
        .take()
        .ok_or_else(|| StepError::MissingState("advisor_helical_bore".to_string()))?;

    let outcome =
        world
            .driver
            .apply_machinability_fixes(&mut st.project, &st.machine, None, None, true)?;
    world.mark_driver_exercised();
    st.rep_fixed = outcome.after.setups.into_iter().next();
    world.keepout_reach.advisor_helical_bore = Some(st);
    Ok(())
}

fn then_advisor_deep_helical_bore_initial_hazards(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_helical_bore
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_helical_bore".to_string()))?;
    let rep_bad = st
        .rep_initial
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_initial".to_string()))?;

    let findings = &rep_bad.operations[0].findings;
    if rep_bad.operations[0].severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "expected Critical initial bore severity, got {:?}",
            rep_bad.operations[0].severity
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

fn then_reach_reports_zero_issues(world: &mut BddWorld) -> Result<(), StepError> {
    if world.keepout_reach.reach_corner_hole.is_some() {
        return then_reach_smaller_clears_all_issues(world);
    }
    then_reach_relieved_neck_clears_all(world)
}

pub(super) fn try_verify_advisor_flags_critical(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.keepout_reach.advisor_power_depth.is_some() {
        return Some(then_advisor_facing_initial_critical(world));
    }
    if world.keepout_reach.advisor_helical_bore.is_some() {
        return Some(then_advisor_deep_helical_bore_initial_hazards(world));
    }
    None
}

pub(super) fn try_verify_advisor_zero_critical(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.keepout_reach.advisor_power_depth.is_some() {
        return Some(then_advisor_facing_reduced_ok(world));
    }
    if world.keepout_reach.advisor_helical_bore.is_some() {
        return Some(then_advisor_deep_helical_bore_fixed_ok(world));
    }
    None
}

fn then_advisor_deep_helical_bore_fixed_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .advisor_helical_bore
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor_helical_bore".to_string()))?;
    let rep_tuned = st
        .rep_fixed
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_fixed".to_string()))?;

    if rep_tuned.critical_count != 0
        || rep_tuned.warning_count != 0
        || rep_tuned.operations[0].severity != MachinabilitySeverity::Ok
    {
        return Err(StepError::Assertion(format!(
            "applying recommended fixes should clear all bore hazards, got {:?}",
            rep_tuned.operations[0].findings
        )));
    }
    Ok(())
}
