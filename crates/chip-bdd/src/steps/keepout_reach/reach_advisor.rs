//! Tool reach inspection and Machinability Advisor BDD steps:
//! scenarios A1–A4 (tight concave corner & blocked hole reach, deep pocket LOC/stickout &
//! relieved-neck reach, spindle-power stall & cut-depth deflection advisor, and deep helical
//! bore hazards & recommended auto-fixes).

use chip_cad::CadDocument;
use chip_cam::{
    MachinabilityCheckKind, MachinabilitySeverity, ReachIssueKind, ReachSeverity, StrategyParams,
};
use chip_math::ParamLength;

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        common::make_single_setup_project,
        params::{MachinePowerTier, SpindleStallOutcome, ToolReachFinding},
    },
    template::StepArgs,
    world::BddWorld,
};

use super::state::AdvisorMachineSlot;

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

    // A3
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
        "reach_corner_hole, reach_depth_neck, or p45_narrow_slot_reach".to_string(),
    ))
}

pub(crate) fn try_run_advisor(world: &mut BddWorld) -> Option<Result<(), StepError>> {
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

pub(crate) fn try_apply_advisor_fixes(world: &mut BddWorld) -> Option<Result<(), StepError>> {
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

pub(crate) fn try_verify_advisor_flags_critical(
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

pub(crate) fn try_verify_advisor_zero_critical(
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
