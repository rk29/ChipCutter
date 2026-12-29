//! Standalone backplot explicit stock/tool-library bindings, machine limit warnings,
//! and 4th-axis rotary auto-fit cylinder BDD steps.

use std::collections::BTreeMap;

use chip_cam::StockAxis;
use chip_math::DVec3;
use chip_project::{BackplotStockSource, BackplotStockSpec, BackplotToolSource};
use chip_tools::ToolLibrary;

use crate::{
    builders::tools::flat_endmill,
    driver::{BackplotRunObservation, DriverBackplotRequest},
    registry::{StepError, StepRegistry},
    steps::params::BackplotStockShape,
    world::BddWorld,
};

/// Captured explicit stock & tool-library standalone backplot runs.
#[derive(Debug, Clone)]
pub struct BackplotBindingObservation {
    pub expected_box_size_mm: [f64; 3],
    pub expected_box_top_z_mm: f64,
    pub expected_cyl_dia_mm: f64,
    pub expected_cyl_len_mm: f64,
    pub expected_tool_dia_mm: f64,
    pub box_obs: BackplotRunObservation,
    pub cyl_obs: BackplotRunObservation,
}

/// Captured machine-limit warnings and 4th-axis rotary auto-fit evidence.
#[derive(Debug, Clone)]
pub struct BackplotMachineLimitsObservation {
    pub over_limit_gcode: String,
    pub over_limit_x_mm: f64,
    pub rotary_gcode: String,
    pub over_limit_obs: Option<BackplotRunObservation>,
    pub rotary_obs: Option<BackplotRunObservation>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Explicit box or cylindrical stock & tool library binding in standalone backplot
    reg.given(
        "the external G-code file is open in standalone backplot mode",
        given_external_gcode_open_in_backplot,
    );
    reg.when_param(
        "I bind {shape:BackplotStockShape} stock and a project tool library to the standalone backplot session",
        when_bind_single_stock_and_tool_library_to_backplot,
    );
    reg.then_param(
        "standalone backplot resolves {shape:BackplotStockShape} stock with ExplicitSpec dimensions and ToolLibrary cutter diameter",
        then_backplot_resolves_bound_stock_and_tool,
    );

    // Machine limit warnings (over-limit program)
    reg.given(
        "an external G-code program exceeding machine travel, spindle, and feedrate limits",
        given_over_limit_gcode_program,
    );
    reg.when(
        "I verify the over-limit G-code program against a configured machine profile in standalone backplot mode",
        when_verify_over_limit_program_against_machine,
    );
    reg.then(
        "standalone backplot reports travel, spindle speed, and feedrate machine limit warnings",
        then_backplot_reports_machine_warnings,
    );

    // 4th-axis rotary auto-fit cylindrical stock
    reg.given(
        "an external 4th-axis rotary G-code program",
        given_rotary_gcode_program,
    );
    reg.when(
        "I verify the rotary G-code program against a configured machine profile in standalone backplot mode",
        when_verify_rotary_program_against_machine,
    );
    reg.then(
        "standalone backplot auto-fits X-axis cylindrical stock for the detected A rotary axis",
        then_backplot_reports_rotary_autofit,
    );
}

fn given_external_gcode_open_in_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.backplot.pending_programs.is_empty() {
        return Err(StepError::MissingState(
            "pending backplot program".to_string(),
        ));
    }
    world.simulation.backplot.opened = true;
    Ok(())
}

fn when_bind_single_stock_and_tool_library_to_backplot(
    world: &mut BddWorld,
    shape: BackplotStockShape,
) -> Result<(), StepError> {
    if !world.simulation.backplot.opened {
        return Err(StepError::MissingState(
            "standalone backplot session must be opened first".to_string(),
        ));
    }
    let raw_gcode = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .map(|p| p.gcode_text.clone())
        .ok_or_else(|| StepError::MissingState("pending backplot program".to_string()))?;

    let unhinted_gcode: String = raw_gcode
        .lines()
        .filter(|line| !line.trim_start().starts_with("(T1 "))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";

    let lib_tool_dia = world.rng.f64_step("bp_bind_tool_dia", 7.0, 10.0, 1.0);
    let tool_lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "BDD Bound Backplot Library".to_string(),
        tools: vec![
            flat_endmill("bp_lib_t1", 1, lib_tool_dia)
                .flute_length(24.0)
                .stickout(32.0)
                .build(),
        ],
    };
    let empty_overrides = BTreeMap::new();

    match shape {
        BackplotStockShape::ExplicitBox => {
            let box_x = world.rng.f64_step("bp_bind_box_x", 64.0, 96.0, 4.0);
            let box_y = world.rng.f64_step("bp_bind_box_y", 44.0, 68.0, 4.0);
            let box_z = world.rng.f64_step("bp_bind_box_z", 14.0, 22.0, 2.0);
            let box_top_z = 0.0;
            let box_spec = BackplotStockSpec::BoxCentered {
                size_mm: DVec3::new(box_x, box_y, box_z),
                z_top_mm: box_top_z,
            };
            let box_obs = world
                .driver
                .run_standalone_backplot(&DriverBackplotRequest {
                    label: "explicit_box_and_lib",
                    gcode_text: &unhinted_gcode,
                    tool_overrides: &empty_overrides,
                    cli_tool_specs: &[],
                    tool_library: Some(&tool_lib),
                    machine_id: None,
                    stock: box_spec,
                    target_stl_bytes: None,
                    engine: chip_sim::SimEngineKind::TriDexel,
                    backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
                    resolution: chip_sim::SimResolution::Standard,
                })?;
            world.mark_driver_exercised();
            world.project_state.p45_m3.backplot_binding = Some(BackplotBindingObservation {
                expected_box_size_mm: [box_x, box_y, box_z],
                expected_box_top_z_mm: box_top_z,
                expected_cyl_dia_mm: 0.0,
                expected_cyl_len_mm: 0.0,
                expected_tool_dia_mm: lib_tool_dia,
                box_obs: box_obs.clone(),
                cyl_obs: box_obs,
            });
        }
        BackplotStockShape::ExplicitCylinder => {
            let cyl_dia = world.rng.f64_step("bp_bind_cyl_dia", 32.0, 52.0, 4.0);
            let cyl_len = world.rng.f64_step("bp_bind_cyl_len", 60.0, 96.0, 4.0);
            let cyl_spec = BackplotStockSpec::Cylinder {
                axis: StockAxis::X,
                diameter_mm: cyl_dia,
                length_mm: cyl_len,
                center_wcs: DVec3::new(0.0, 0.0, -0.5 * cyl_dia),
            };
            let cyl_obs = world
                .driver
                .run_standalone_backplot(&DriverBackplotRequest {
                    label: "explicit_cyl_and_lib",
                    gcode_text: &unhinted_gcode,
                    tool_overrides: &empty_overrides,
                    cli_tool_specs: &[],
                    tool_library: Some(&tool_lib),
                    machine_id: None,
                    stock: cyl_spec,
                    target_stl_bytes: None,
                    engine: chip_sim::SimEngineKind::TriDexel,
                    backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
                    resolution: chip_sim::SimResolution::Standard,
                })?;
            world.mark_driver_exercised();
            world.project_state.p45_m3.backplot_binding = Some(BackplotBindingObservation {
                expected_box_size_mm: [0.0; 3],
                expected_box_top_z_mm: 0.0,
                expected_cyl_dia_mm: cyl_dia,
                expected_cyl_len_mm: cyl_len,
                expected_tool_dia_mm: lib_tool_dia,
                box_obs: cyl_obs.clone(),
                cyl_obs,
            });
        }
    }
    Ok(())
}

/// Verifies a single explicit box or cylinder backplot stock binding and bound tool diameter.
pub fn verify_backplot_single_stock_binding(
    obs: &BackplotBindingObservation,
    shape: BackplotStockShape,
) -> Result<(), StepError> {
    let (label, run) = match shape {
        BackplotStockShape::ExplicitBox => {
            if obs.box_obs.stock_source != BackplotStockSource::ExplicitSpec {
                return Err(StepError::Assertion(format!(
                    "expected box stock_source == ExplicitSpec, got {:?}",
                    obs.box_obs.stock_source
                )));
            }
            let [bx, by, bz] = obs.box_obs.stock_size_mm;
            let [ex, ey, ez] = obs.expected_box_size_mm;
            if (bx - ex).abs() > 0.05 || (by - ey).abs() > 0.05 || (bz - ez).abs() > 0.05 {
                return Err(StepError::Assertion(format!(
                    "box backplot stock size ({bx:.2}, {by:.2}, {bz:.2}) mismatches expected ({ex:.2}, {ey:.2}, {ez:.2}) (top_z={:.2})",
                    obs.expected_box_top_z_mm
                )));
            }
            ("box", &obs.box_obs)
        }
        BackplotStockShape::ExplicitCylinder => {
            if obs.cyl_obs.stock_source != BackplotStockSource::ExplicitSpec {
                return Err(StepError::Assertion(format!(
                    "expected cylindrical stock_source == ExplicitSpec, got {:?}",
                    obs.cyl_obs.stock_source
                )));
            }
            let [cx, cy, cz] = obs.cyl_obs.stock_size_mm;
            if (cx - obs.expected_cyl_len_mm).abs() > 0.1
                || (cy - obs.expected_cyl_dia_mm).abs() > 0.1
                || (cz - obs.expected_cyl_dia_mm).abs() > 0.1
            {
                return Err(StepError::Assertion(format!(
                    "cylindrical backplot stock bounds ({cx:.2}, {cy:.2}, {cz:.2}) mismatch expected X-axis (len={:.2}, dia={:.2})",
                    obs.expected_cyl_len_mm, obs.expected_cyl_dia_mm
                )));
            }
            ("cylinder", &obs.cyl_obs)
        }
    };

    let &(src, dia) = run.resolved_tools.get(&1).ok_or_else(|| {
        StepError::Assertion(format!(
            "backplot ({label}) did not resolve T1 in resolved_tools: {:?}",
            run.resolved_tools
        ))
    })?;
    if src != BackplotToolSource::ToolLibrary {
        return Err(StepError::Assertion(format!(
            "backplot ({label}) expected T1 source ToolLibrary, got {src:?}"
        )));
    }
    if (dia - obs.expected_tool_dia_mm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "backplot ({label}) resolved T1 diameter {dia:.3} mm != bound library {:.3} mm",
            obs.expected_tool_dia_mm
        )));
    }
    Ok(())
}

/// Combined box + cylinder binding verifier (kept for `p45_m3_negative_tests`).
#[cfg(test)]
pub fn verify_backplot_explicit_stock_and_tool_library(
    obs: &BackplotBindingObservation,
) -> Result<(), StepError> {
    verify_backplot_single_stock_binding(obs, BackplotStockShape::ExplicitBox)?;
    verify_backplot_single_stock_binding(obs, BackplotStockShape::ExplicitCylinder)
}

fn then_backplot_resolves_bound_stock_and_tool(
    world: &mut BddWorld,
    shape: BackplotStockShape,
) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3
        .backplot_binding
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.backplot_binding".to_string()))?;
    verify_backplot_single_stock_binding(obs, shape)
}

// ── Standalone backplot machine limit warnings & rotary auto-fit cylinder ────────────────────────

fn given_over_limit_gcode_program(world: &mut BddWorld) -> Result<(), StepError> {
    let x_over = world.rng.f64_step("p45_bp_x_over_mm", 320.0, 356.0, 4.0);
    let rpm_over = world
        .rng
        .f64_step("p45_bp_rpm_over", 20_000.0, 26_000.0, 1_000.0);
    let xy_feed_over = world
        .rng
        .f64_step("p45_bp_xy_feed_over", 3_200.0, 4_800.0, 200.0);
    let z_plunge_over = world
        .rng
        .f64_step("p45_bp_z_feed_over", 1_400.0, 2_000.0, 100.0);

    let over_limit_gcode = format!(
        "\
(T1 D=6.000 FL=20.000 STICKOUT=28.000 FLAT)
G90 G21 G17
T1 M6
S{rpm_over:.0} M3
G0 X0.000 Y0.000 Z10.000
G0 X4.000 Y12.000
G1 Z-2.000 F{z_plunge_over:.0}
G1 X{x_over:.3} Y12.000 F{xy_feed_over:.0}
G0 Z10.000
M5
M30
"
    );

    world.project_state.p45_m3.backplot_machine_limits = Some(BackplotMachineLimitsObservation {
        over_limit_gcode,
        over_limit_x_mm: x_over,
        rotary_gcode: String::new(),
        over_limit_obs: None,
        rotary_obs: None,
    });
    Ok(())
}

fn given_rotary_gcode_program(world: &mut BddWorld) -> Result<(), StepError> {
    let rot_len = world.rng.f64_step("p45_bp_rot_len_mm", 60.0, 84.0, 4.0);
    let rot_r = world.rng.f64_step("p45_bp_rot_r_mm", 12.0, 16.0, 2.0);
    let safe_z = rot_r + 10.0;
    let half_len = 0.5 * rot_len;
    let rotary_gcode = format!(
        "\
(T1 D=6.000 FL=20.000 STICKOUT=28.000 FLAT)
G90 G21 G17
T1 M6
S10000 M3
G0 X0.000 Y0.000 Z{safe_z:.3} A0.000
G1 Z{rot_r:.3} F400
G1 X{half_len:.3} A180.000 F800
G1 X{rot_len:.3} A360.000 F800
G0 Z{safe_z:.3}
M5
M30
"
    );

    world.project_state.p45_m3.backplot_machine_limits = Some(BackplotMachineLimitsObservation {
        over_limit_gcode: String::new(),
        over_limit_x_mm: 0.0,
        rotary_gcode,
        over_limit_obs: None,
        rotary_obs: None,
    });
    Ok(())
}

fn when_verify_over_limit_program_against_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let (over_gcode, x_over) = {
        let st = world
            .project_state
            .p45_m3
            .backplot_machine_limits
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p45_m3.backplot_machine_limits".to_string()))?;
        (st.over_limit_gcode.clone(), st.over_limit_x_mm)
    };
    let empty_overrides = BTreeMap::new();
    let over_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "over_limit_carvera_air",
            gcode_text: &over_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            machine_id: Some("carvera-air"),
            stock: BackplotStockSpec::Box {
                min_wcs: DVec3::new(0.0, 0.0, -10.0),
                max_wcs: DVec3::new(x_over, 24.0, 0.0),
            },
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.backplot_machine_limits.as_mut() {
        st.over_limit_obs = Some(over_obs);
    }
    Ok(())
}

fn when_verify_rotary_program_against_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let rot_gcode = world
        .project_state
        .p45_m3
        .backplot_machine_limits
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.backplot_machine_limits".to_string()))?
        .rotary_gcode
        .clone();
    let empty_overrides = BTreeMap::new();
    let rotary_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "rotary_autofit_carvera_air",
            gcode_text: &rot_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            machine_id: Some("carvera-air"),
            stock: BackplotStockSpec::default(),
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.backplot_machine_limits.as_mut() {
        st.rotary_obs = Some(rotary_obs);
    }
    Ok(())
}

/// Verifies standalone backplot emitted machine travel, spindle speed, and feedrate limit warnings.
pub fn verify_backplot_machine_warnings(
    over_obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    let lower: Vec<String> = over_obs
        .machine_warnings
        .iter()
        .map(|w| w.to_ascii_lowercase())
        .collect();
    let has_travel = lower.iter().any(|w| w.contains("travel"));
    let has_spindle = lower
        .iter()
        .any(|w| w.contains("spindle") || w.contains("rpm"));
    let has_feed = lower.iter().any(|w| w.contains("feed"));
    if !has_travel || !has_spindle || !has_feed {
        return Err(StepError::Assertion(format!(
            "expected travel + spindle + feed machine warnings (got travel={has_travel}, spindle={has_spindle}, feed={has_feed}): {:?}",
            over_obs.machine_warnings
        )));
    }
    Ok(())
}

/// Verifies standalone backplot auto-fitted X-axis cylindrical stock for an A-axis rotary program.
pub fn verify_backplot_rotary_autofit(
    rotary_obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    if rotary_obs.stock_source != BackplotStockSource::AutoFitFromToolpath
        || rotary_obs.stock_kind != "cylinder"
        || rotary_obs.stock_rotary_axis != Some('A')
        || rotary_obs.detected_rotary_axis != Some('A')
    {
        return Err(StepError::Assertion(format!(
            "expected auto-fitted X-axis cylindrical stock for A-axis rotary program, got source={:?}, kind={}, axis={:?}, detected={:?}",
            rotary_obs.stock_source,
            rotary_obs.stock_kind,
            rotary_obs.stock_rotary_axis,
            rotary_obs.detected_rotary_axis
        )));
    }
    Ok(())
}

/// Combined machine-warning + rotary auto-fit verifier (kept for `p45_m3_negative_tests`).
#[cfg(test)]
pub fn verify_backplot_machine_warnings_and_rotary_autofit(
    over_obs: &BackplotRunObservation,
    rotary_obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    verify_backplot_machine_warnings(over_obs)?;
    verify_backplot_rotary_autofit(rotary_obs)
}

fn then_backplot_reports_machine_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    let over_obs = world
        .project_state
        .p45_m3
        .backplot_machine_limits
        .as_ref()
        .and_then(|st| st.over_limit_obs.as_ref())
        .ok_or_else(|| StepError::MissingState("over_limit_obs".to_string()))?;
    verify_backplot_machine_warnings(over_obs)
}

fn then_backplot_reports_rotary_autofit(world: &mut BddWorld) -> Result<(), StepError> {
    let rotary_obs = world
        .project_state
        .p45_m3
        .backplot_machine_limits
        .as_ref()
        .and_then(|st| st.rotary_obs.as_ref())
        .ok_or_else(|| StepError::MissingState("rotary_obs".to_string()))?;
    verify_backplot_rotary_autofit(rotary_obs)
}
