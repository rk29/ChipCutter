//! Tool B5 — Cutter, Taper, and Holder Profile Caliper BDD steps.

use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

use super::{P54CutterProfileFault, P54CutterProfileZone};
use crate::{
    builders::tools::flat_endmill,
    registry::{StepError, StepRegistry},
    steps::measurement_quant_stats::{QuantCmp, assert_quant_between, assert_quant_metric},
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "a project tool library containing a tapered ball-nose cutter with tip diameter {tip_dia:VarNum} mm and taper half-angle {taper_deg:VarNum} degrees",
        given_tool_lib_tapered_ball_nose,
    );
    reg.given(
        "a project tool library containing a relieved-neck cutter with a stepped tool holder",
        given_tool_lib_relieved_neck_with_holder,
    );
    reg.given_template(
        "a project tool library containing a flat endmill with stickout {stickout:VarNum} mm and a multi-step collet holder",
        given_tool_lib_flat_with_stickout_holder,
    );
    reg.given(
        "a project tool library containing a standard flat endmill",
        given_tool_lib_standard_flat_endmill,
    );

    reg.when_template(
        "I inspect the tapered cutter profile at axial height {probe_dz:VarNum} mm",
        when_inspect_tapered_cutter_at_dz,
    );
    reg.when_param(
        "I inspect the relieved-neck cutter profile at the {zone:P54CutterProfileZone} axial height",
        when_inspect_relieved_neck_at_zone,
    );
    reg.when(
        "I inspect the cutter and holder assembly profile",
        when_inspect_cutter_and_holder_profile,
    );
    reg.when_param(
        "I submit an invalid {fault:P54CutterProfileFault} cutter profile query",
        when_submit_invalid_cutter_profile_query,
    );

    reg.then_template(
        "I expect that inspected cutter tip diameter is between {low:VarNum} and {high:VarNum} mm",
        then_inspected_cutter_tip_diameter_between,
    );
    reg.then_template(
        "I expect that inspected cutter taper half-angle is between {low:VarNum} and {high:VarNum} degrees",
        then_inspected_cutter_taper_half_angle_between,
    );
    reg.then_template(
        "I expect that inspected cutter diameter at probed height is > {bound:VarNum} mm",
        then_inspected_cutter_diameter_at_probe_gt,
    );
    reg.then_param(
        "the inspected cutter axial zone at probed height is {zone:P54CutterProfileZone}",
        then_inspected_cutter_zone_is,
    );
    reg.then_template(
        "I expect that inspected holder step count is >= {min:usize}",
        then_inspected_holder_step_count_ge,
    );
    reg.then_template(
        "I expect that inspected holder starting height is between {low:VarNum} and {high:VarNum} mm",
        then_inspected_holder_starting_height_between,
    );
    reg.then_param(
        "the cutter profile query is rejected with a {fault:P54CutterProfileFault} error",
        then_cutter_profile_query_rejected,
    );
}

fn init_tool_caliper_project(world: &mut BddWorld, tool: Tool) -> Result<(), StepError> {
    world.reset_contextual_project();
    let project = ProjectDocument::new("P54 Tool Profile Caliper Project");
    world.install_project(project);
    world.execute_project_command(chip_project::ProjectCommand::AddProjectTool {
        tool: Box::new(tool),
        undo_label: None,
    })?;
    world.measurement_queries.last_tool_profile = None;
    world.measurement_queries.last_query_error = None;
    Ok(())
}

fn active_caliper_tool_id(world: &BddWorld) -> Result<String, StepError> {
    world
        .project_doc()
        .and_then(|p| p.tools.first())
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("project tool for caliper".to_string()))
}

fn given_tool_lib_tapered_ball_nose(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tip_dia = args.var_num("tip_dia")?;
    let taper_deg = args.var_num("taper_deg")?;
    let flute_len = 16.0_f64;
    let shank_dia = (tip_dia + 2.0 * flute_len * taper_deg.to_radians().tan()).clamp(6.0, 12.0);
    let tool = Tool {
        id: ToolId("p54_tapered_ball".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Tapered Ball-Nose Caliper Cutter".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 28.0,
        geometry: CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: tip_dia,
            taper_angle_deg: taper_deg,
            flute_length_mm: flute_len,
            overall_length_mm: 55.0,
            shank_diameter_mm: shank_dia,
            flutes: 2,
        },
        presets: Vec::new(),
    };
    init_tool_caliper_project(world, tool)?;
    Ok(())
}

fn given_tool_lib_relieved_neck_with_holder(world: &mut BddWorld) -> Result<(), StepError> {
    // Flute: [0..4], Neck: (4..20], Shank: (20..30], Holder: (30..]
    let tool = Tool {
        id: ToolId("p54_relieved_neck".to_string()),
        tool_number: 2,
        length_offset_number: 2,
        diameter_offset_number: 2,
        name: "Relieved-Neck Caliper Cutter".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::SlotMill {
            diameter_mm: 10.0,
            cutting_thickness_mm: 4.0,
            corner_radius_mm: 0.2,
            neck_diameter_mm: 4.0,
            neck_length_mm: 20.0,
            shank_diameter_mm: 8.0,
            overall_length_mm: 60.0,
            flutes: 4,
        },
        presets: Vec::new(),
    };
    init_tool_caliper_project(world, tool)?;
    Ok(())
}

fn given_tool_lib_flat_with_stickout_holder(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stickout = args.var_num("stickout")?;
    let tool = flat_endmill("p54_holder_flat", 3, 6.0)
        .flute_length(16.0)
        .stickout(stickout)
        .overall_length((stickout + 24.0).max(50.0))
        .build();
    init_tool_caliper_project(world, tool)?;
    Ok(())
}

fn given_tool_lib_standard_flat_endmill(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = flat_endmill("p54_std_flat", 1, 6.0).build();
    init_tool_caliper_project(world, tool)?;
    Ok(())
}

fn when_inspect_tapered_cutter_at_dz(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let probe_dz = args.var_num("probe_dz")?;
    let tool_id = active_caliper_tool_id(world)?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[probe_dz]))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_tool_profile('{tool_id}', dz={probe_dz}) failed: {e}"
            ))
        })?;
    world.record_observation("cutter.tool_id", &rep.tool_id);
    if let Some(p) = rep.probes.first() {
        world.record_observation(
            "cutter.probe",
            format!(
                "dZ={:.2}mm -> D={:.4}mm ({})",
                p.dz_mm,
                p.diameter_mm,
                p.zone.slug()
            ),
        );
    }
    world.measurement_queries.last_tool_profile = Some(rep);
    Ok(())
}

fn when_inspect_relieved_neck_at_zone(
    world: &mut BddWorld,
    zone: P54CutterProfileZone,
) -> Result<(), StepError> {
    let probe_dz = match zone {
        P54CutterProfileZone::Flute => 2.0,
        P54CutterProfileZone::Neck => 12.0,
        P54CutterProfileZone::Shank => 25.0,
        P54CutterProfileZone::Holder => 38.0,
        P54CutterProfileZone::Taper => 6.0,
    };
    let tool_id = active_caliper_tool_id(world)?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[probe_dz]))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_tool_profile('{tool_id}', dz={probe_dz}) failed: {e}"
            ))
        })?;
    if let Some(p) = rep.probes.first() {
        world.record_observation(
            "cutter.zone_probe",
            format!(
                "dZ={:.2}mm -> D={:.4}mm ({})",
                p.dz_mm,
                p.diameter_mm,
                p.zone.slug()
            ),
        );
    }
    world.measurement_queries.last_tool_profile = Some(rep);
    Ok(())
}

fn when_inspect_cutter_and_holder_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_id = active_caliper_tool_id(world)?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &[]))?
        .map_err(|e| {
            StepError::Assertion(format!("query_tool_profile('{tool_id}') failed: {e}"))
        })?;
    world.record_observation("cutter.holder_steps", rep.holder_steps.len().to_string());
    world.record_observation(
        "cutter.holder_start_z_mm",
        format!("{:.4}", rep.holder_start_z_mm),
    );
    world.measurement_queries.last_tool_profile = Some(rep);
    Ok(())
}

fn when_submit_invalid_cutter_profile_query(
    world: &mut BddWorld,
    fault: P54CutterProfileFault,
) -> Result<(), StepError> {
    let (tool_id, probe_dz): (String, Vec<f64>) = match fault {
        P54CutterProfileFault::UnknownToolId => ("non_existent_p54_tool_id".to_string(), vec![]),
        P54CutterProfileFault::NegativeAxialHeight => (active_caliper_tool_id(world)?, vec![-2.5]),
    };
    let outcome =
        world.query_with_driver(|drv, env| drv.query_tool_profile(env, &tool_id, &probe_dz))?;
    match outcome {
        Ok(rep) => {
            world.measurement_queries.last_tool_profile = Some(rep);
            world.measurement_queries.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("cutter.rejected_error_code", qerr.error_code());
            world.measurement_queries.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

fn then_inspected_cutter_tip_diameter_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let tip = world
        .measurement_queries
        .last_tool_profile
        .as_ref()
        .and_then(|r| r.tip_diameter_mm)
        .ok_or_else(|| {
            StepError::Assertion("inspected tool missing tip_diameter_mm".to_string())
        })?;
    assert_quant_between(world, "cutter.tip_diameter_mm", tip, low, high, "mm")
}

fn then_inspected_cutter_taper_half_angle_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let angle = world
        .measurement_queries
        .last_tool_profile
        .as_ref()
        .and_then(|r| r.taper_half_angle_deg)
        .ok_or_else(|| {
            StepError::Assertion("inspected tool missing taper_half_angle_deg".to_string())
        })?;
    assert_quant_between(
        world,
        "cutter.taper_half_angle_deg",
        angle,
        low,
        high,
        "deg",
    )
}

fn then_inspected_cutter_diameter_at_probe_gt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let dia = world
        .measurement_queries
        .last_tool_profile
        .as_ref()
        .and_then(|r| r.probes.first())
        .map(|p| p.diameter_mm)
        .ok_or_else(|| {
            StepError::Assertion("inspected tool missing axial probe diameter".to_string())
        })?;
    assert_quant_metric(
        world,
        "cutter.probed_diameter_mm",
        dia,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_inspected_cutter_zone_is(
    world: &mut BddWorld,
    expected: P54CutterProfileZone,
) -> Result<(), StepError> {
    let actual = world
        .measurement_queries
        .last_tool_profile
        .as_ref()
        .and_then(|r| r.probes.first())
        .map(|p| p.zone)
        .ok_or_else(|| {
            StepError::Assertion("inspected tool missing axial probe zone".to_string())
        })?;
    let expected_zone = expected.to_zone();
    world.record_observation("cutter.probed_zone", actual.slug());
    if actual != expected_zone {
        return Err(StepError::Assertion(format!(
            "inspected cutter axial zone = {:?}, expected {:?}",
            actual, expected_zone
        )));
    }
    Ok(())
}

fn then_inspected_holder_step_count_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let count = world
        .measurement_queries
        .last_tool_profile
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_tool_profile".to_string()))?
        .holder_steps
        .len();
    assert_quant_metric(
        world,
        "cutter.holder_step_count",
        count as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_inspected_holder_starting_height_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let start_z = world
        .measurement_queries
        .last_tool_profile
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_tool_profile".to_string()))?
        .holder_start_z_mm;
    assert_quant_between(world, "cutter.holder_start_z_mm", start_z, low, high, "mm")
}

pub(super) fn then_cutter_profile_query_rejected(
    world: &mut BddWorld,
    fault: P54CutterProfileFault,
) -> Result<(), StepError> {
    let expected = fault.expected_error_code();
    let (actual, detail) = {
        let err = world
            .measurement_queries
            .last_query_error
            .as_ref()
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "expected cutter profile rejection `{expected}`, but query succeeded"
                ))
            })?;
        (err.error_code(), err.to_string())
    };
    world.record_observation("cutter.error_code", actual);
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected cutter profile error code `{expected}`, got `{actual}` ({detail})"
        )));
    }
    Ok(())
}
