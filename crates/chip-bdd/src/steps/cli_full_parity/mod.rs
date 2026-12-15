//! Clean, driver-routed BDD step bindings for
//! `behavior/automation/cli_full_subcommand_parity.feature` (`H4`, `H5`, `H6`, `L5` resolved):
//! - Routes 100% through `world.driver.cli_run_*` (`CliDriver` executes real `chipcutter` CLI
//!   subcommands; `InProcess`, `Gui`, and `Mcp` return `StepError::NotApplicableToDriver`).
//! - Zero macro-enum bundles, zero driver bypasses, zero fake headless GUI parity, zero docgen
//!   sweeps, and zero hidden synthesized G-code programs.

use chip_cad::SurfaceKind;
use chip_cam::GeometrySelectionItem;
use chip_gcode::UnitsFallback;

pub use crate::driver::{
    OpKeepoutCrudCapture, ProjectSetupCrudCapture, ToolsFullCrudCapture, ValidateSimMeasureCapture,
    VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
};
use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::CliVerifyGcodeFlagsRequest,
    registry::{StepError, StepRegistry},
    steps::{
        project::verify_project_roundtrip_deterministic,
        simulation::standalone_backplot::PendingBackplotProgram,
    },
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `cli_full_subcommand_parity.feature`.
#[derive(Debug, Default)]
pub struct CliFullParityState {
    pub project_setup: Option<ProjectSetupCrudCapture>,
    pub op_keepout: Option<OpKeepoutCrudCapture>,
    pub tools_crud: Option<ToolsFullCrudCapture>,
    pub workholding_samples: Option<WorkholdingSamplesCapture>,
    pub verify_gcode: Option<VerifyGcodeFlagsCapture>,
    pub validate_sim_measure: Option<ValidateSimMeasureCapture>,
}

/// Registers all `cli_full_subcommand_parity.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Explicit `L5` G-code input declarations (`Given`)
    reg.given(
        "an external G-code file containing an inch-units cutting program without a unit modal code",
        given_inch_fallback_gcode,
    );
    reg.given(
        "an external G-code file containing an absolute arc-center cutting program",
        given_absolute_arc_gcode,
    );
    reg.given(
        "an external G-code file containing a cutting program referencing an undefined tool number",
        given_undefined_tool_warning_gcode,
    );

    // Focused honest CLI `When` steps (replacing retired `CliWorkflowKind` macro)
    reg.when(
        "I run the command-line project and setup management commands",
        when_run_project_and_setup_commands,
    );
    reg.when(
        "I run the command-line operation and keep-out management commands",
        when_run_op_and_keepout_commands,
    );
    reg.when(
        "I run the command-line tool library and preset management commands",
        when_run_tools_library_commands,
    );
    reg.when(
        "I attach and remove a custom fixture model, list post-processors, and generate a sample part via the command-line",
        when_run_workholding_posts_and_sample_commands,
    );
    reg.when(
        "I verify the declared G-code programs with command-line report, mesh export, unit fallback, arc mode, and strict flags",
        when_verify_declared_gcode_programs_with_cli_flags,
    );
    reg.when(
        "I run command-line validation with generation, simulation benchmarking with mesh export, and bore entity measurement",
        when_run_validate_sim_measure_commands,
    );

    // Strictly read-only `Then` steps
    reg.then(
        "the command-line project and setup management workflow persists every machine swap, model change, and setup edit cleanly",
        then_project_setup_workflow_persists_cleanly,
    );
    reg.then(
        "the command-line operation and keep-out management workflow updates operations and keep-out regions accurately",
        then_op_keepout_workflow_updates_accurately,
    );
    reg.then(
        "removing an in-use cutter is refused unless forced while tool edits, duplication, unused pruning, machine sync, preset management, and material listing succeed",
        then_tools_full_crud_succeeds,
    );
    reg.then(
        "the custom fixture model attaches and removes cleanly, available post-processors are listed, and the generated sample CAD part imports with valid bounds",
        then_workholding_and_samples_succeeds,
    );
    reg.then(
        "standalone command-line G-code verification writes the structured report and exported stock mesh for valid programs",
        then_verify_gcode_writes_report_and_mesh,
    );
    reg.then(
        "standalone command-line G-code verification exits with failure under strict mode when critical crashes are detected",
        then_verify_gcode_strict_crash_exits_failure,
    );
    reg.then(
        "command-line simulation benchmarking exports a valid stock mesh while entity measurement reports accurate dimensions",
        then_validate_sim_measure_succeeds,
    );
}

// ── Given (`L5` explicit G-code program fixtures) ────────────────────────────────────────────────

fn given_inch_fallback_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let inch_gcode = "\
G90 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z0.6
G0 X0 Y0 Z0.1
G1 Z-0.06 F12
G1 X1.2 Y0 F32
G1 X1.2 Y0.8
G0 Z0.6
M5
M30
"
    .to_string();
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "inch_fallback".to_string(),
            gcode_text: inch_gcode,
            expected_units: Some(UnitsFallback::Inches),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_absolute_arc_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let abs_arc_gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-1.5 F300
G2 X20.0 Y0.0 I10.0 J0.0 F600
G0 Z15
M5
M30
"
    .to_string();
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "abs_arc".to_string(),
            gcode_text: abs_arc_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_undefined_tool_warning_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let warning_gcode = "\
G90 G21 G17 G54
T99 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-1.0 F300
G1 X20.0 Y0 F600
G0 Z15
M5
M30
"
    .to_string();
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "warning_only".to_string(),
            gcode_text: warning_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

// ── When Steps (100% routed through `world.driver`) ──────────────────────────────────────────────

fn when_run_project_and_setup_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let sec_x = world.rng.f64_step("cli_p1_sec_x_mm", 28.0, 44.0, 2.0);
    let sec_y = world.rng.f64_step("cli_p1_sec_y_mm", 20.0, 34.0, 2.0);
    let sec_z = world.rng.f64_step("cli_p1_sec_z_mm", 8.0, 14.0, 1.0);
    let secondary_step = build_parametric_plate_step(
        "secondary_part.step",
        [sec_x, sec_y, sec_z],
        0.0,
        &[],
        &[],
        false,
    )?;

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let (capture, final_proj) = world.driver.cli_run_project_and_setup_crud(
        project,
        model_bytes,
        &world.model_files,
        secondary_step.as_bytes(),
    )?;
    world.mark_driver_exercised();
    world.project = Some(final_proj);
    world.cli_full_parity.project_setup = Some(capture);
    world.cam_2d.expected_reload_check = Some(verify_project_setup_reload_identical);
    Ok(())
}

fn verify_project_setup_reload_identical(world: &mut BddWorld) -> Result<(), StepError> {
    let original = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    verify_project_roundtrip_deterministic(
        original,
        reloaded,
        &world.project_state.saved_toml,
        &world.project_state.resaved_toml,
    )?;
    if reloaded.effective_machine_id() != original.effective_machine_id() {
        return Err(StepError::Assertion(format!(
            "reloaded machine '{}' != saved '{}'",
            reloaded.effective_machine_id(),
            original.effective_machine_id()
        )));
    }
    for (orig_s, rel_s) in original.setups.iter().zip(reloaded.setups.iter()) {
        if orig_s.post_profile != rel_s.post_profile
            || orig_s.rotary.mode != rel_s.rotary.mode
            || orig_s.target_bodies != rel_s.target_bodies
        {
            return Err(StepError::Assertion(format!(
                "setup '{}' lost post/rotary/target_bodies across save/reload",
                orig_s.id
            )));
        }
    }
    Ok(())
}

fn when_run_op_and_keepout_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let target_face_id = resolve_pocket_face_id(world)?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let (capture, final_proj) = world.driver.cli_run_op_and_keepout_crud(
        project,
        model_bytes,
        &world.model_files,
        target_face_id,
    )?;
    world.mark_driver_exercised();
    world.project = Some(final_proj);
    world.cli_full_parity.op_keepout = Some(capture);
    Ok(())
}

fn resolve_pocket_face_id(world: &BddWorld) -> Result<u32, StepError> {
    if let Some(proj) = world.project.as_ref()
        && let Some(op) = proj.setups.first().and_then(|s| s.operations.first())
    {
        for sel in &op.selections {
            if let GeometrySelectionItem::PlanarFace { binding } = sel {
                return Ok(binding.last_index);
            }
        }
    }
    let cad = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    cad.faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.z > 0.9
            )
        })
        .map(|f| f.id.0)
        .ok_or_else(|| StepError::MissingState("planar pocket face".to_string()))
}

fn when_run_tools_library_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let (capture, final_proj) =
        world
            .driver
            .cli_run_tools_full_crud(project, model_bytes, &world.model_files)?;
    world.mark_driver_exercised();
    world.project = Some(final_proj);
    world.cli_full_parity.tools_crud = Some(capture);
    Ok(())
}

fn when_run_workholding_posts_and_sample_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let fx_x = world.rng.f64_step("cli_p4_fix_x_mm", 20.0, 36.0, 2.0);
    let fx_y = world.rng.f64_step("cli_p4_fix_y_mm", 14.0, 26.0, 2.0);
    let fx_z = world.rng.f64_step("cli_p4_fix_z_mm", 6.0, 12.0, 1.0);
    let fixture_step = build_parametric_plate_step(
        "custom_fixture.step",
        [fx_x, fx_y, fx_z],
        0.0,
        &[],
        &[],
        false,
    )?;

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let (capture, final_proj) = world.driver.cli_run_workholding_and_samples(
        project,
        model_bytes,
        &world.model_files,
        fixture_step.as_bytes(),
    )?;
    world.mark_driver_exercised();
    world.project = Some(final_proj);
    world.cli_full_parity.workholding_samples = Some(capture);
    Ok(())
}

fn when_verify_declared_gcode_programs_with_cli_flags(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let find_prog = |label: &str| -> Result<String, StepError> {
        world
            .simulation
            .backplot
            .pending_programs
            .iter()
            .find(|p| p.label == label)
            .map(|p| p.gcode_text.clone())
            .ok_or_else(|| StepError::MissingState(format!("declared G-code program '{label}'")))
    };
    let req = CliVerifyGcodeFlagsRequest {
        valid_gcode: find_prog("valid_multipass")?,
        rapid_crash_gcode: find_prog("rapid_crash")?,
        inch_fallback_gcode: find_prog("inch_fallback")?,
        abs_arc_gcode: find_prog("abs_arc")?,
        warning_only_gcode: find_prog("warning_only")?,
    };
    let capture = world.driver.cli_run_verify_gcode_flags(&req)?;
    world.mark_driver_exercised();
    world.cli_full_parity.verify_gcode = Some(capture);
    Ok(())
}

fn when_run_validate_sim_measure_commands(world: &mut BddWorld) -> Result<(), StepError> {
    let (expected_d1, expected_d2, expected_spacing) = world
        .cad_state
        .measurement
        .as_ref()
        .map(|m| {
            (
                m.bore1_diameter_mm,
                m.bore2_diameter_mm,
                m.expected_spacing_mm,
            )
        })
        .unwrap_or((10.0, 8.0, 32.0));
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let (capture, report) = world.driver.cli_run_validate_sim_measure_flags(
        project,
        model_bytes,
        &world.model_files,
        expected_d1,
        expected_d2,
        expected_spacing,
    )?;
    world.mark_driver_exercised();
    world.cam_2d.validation_report = Some(report);
    world.cli_full_parity.validate_sim_measure = Some(capture);
    Ok(())
}

// ── Pure Verifiers (public for Rule 4 negative tests) ────────────────────────────────────────────

/// Verifies Scenario 1 (`project` & `setup` CRUD) outcomes.
pub fn verify_project_setup_crud_capture(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if cap.expected_machine_id.trim().is_empty()
        || cap.machine_swapped_to != cap.expected_machine_id
    {
        return Err(StepError::Assertion(format!(
            "machine swap mismatch: got '{}', expected '{}'",
            cap.machine_swapped_to, cap.expected_machine_id
        )));
    }
    if !cap.model_added_and_listed || !cap.model_removed_cleanly {
        return Err(StepError::Assertion(format!(
            "model add/list/remove lifecycle incomplete: added_listed={}, removed={}",
            cap.model_added_and_listed, cap.model_removed_cleanly
        )));
    }
    if cap.setup_added_id.trim().is_empty()
        || !cap.setup_duplicated_and_removed
        || !cap.setup_reordered
    {
        return Err(StepError::Assertion(format!(
            "setup CRUD lifecycle incomplete: added='{}', dup_removed={}, reordered={}",
            cap.setup_added_id, cap.setup_duplicated_and_removed, cap.setup_reordered
        )));
    }
    if !cap.rotary_configured
        || cap.post_overridden_to != "linuxcnc"
        || !cap.target_bodies_configured
    {
        return Err(StepError::Assertion(format!(
            "setup rotary/post/target-bodies config incomplete: rotary={}, post='{}', target_bodies={}",
            cap.rotary_configured, cap.post_overridden_to, cap.target_bodies_configured
        )));
    }
    if !cap.reloaded_machine_matches
        || cap.reloaded_setup_count == 0
        || cap.reloaded_setup_count != cap.expected_setup_count
    {
        return Err(StepError::Assertion(format!(
            "reloaded project state mismatch: machine_ok={}, setups={} vs expected={}",
            cap.reloaded_machine_matches, cap.reloaded_setup_count, cap.expected_setup_count
        )));
    }
    Ok(())
}

/// Verifies Scenario 2 (`op` & `keepout` CRUD) outcomes.
pub fn verify_op_keepout_crud_capture(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_listed_and_inspected
        || !cap.op_selection_updated
        || !cap.op_suppress_unsuppress_roundtrip
        || !cap.op_duplicated_reordered_removed
    {
        return Err(StepError::Assertion(format!(
            "operation CRUD workflow incomplete: list_inspect={}, select={}, suppress_roundtrip={}, dup_reorder_remove={}",
            cap.op_listed_and_inspected,
            cap.op_selection_updated,
            cap.op_suppress_unsuppress_roundtrip,
            cap.op_duplicated_reordered_removed
        )));
    }
    if !cap.keepout_added_and_listed
        || !cap.keepout_edited_accurately
        || !cap.keepout_linked_and_unlinked
        || !cap.keepout_applied_to_setup
        || !cap.temp_keepout_removed
    {
        return Err(StepError::Assertion(format!(
            "keep-out CRUD workflow incomplete: add_list={}, edit={}, link_unlink={}, apply_setup={}, remove={}",
            cap.keepout_added_and_listed,
            cap.keepout_edited_accurately,
            cap.keepout_linked_and_unlinked,
            cap.keepout_applied_to_setup,
            cap.temp_keepout_removed
        )));
    }
    Ok(())
}

/// Verifies Scenario 3 (`tools` CRUD) outcomes.
pub fn verify_tools_full_crud_capture(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if cap.materials_listed_count == 0 {
        return Err(StepError::Assertion(
            "expected built-in workpiece material catalog listing to be non-empty".to_string(),
        ));
    }
    if !cap.tool_inspected || !cap.tool_edited || !cap.tool_duplicated {
        return Err(StepError::Assertion(format!(
            "tool inspect/edit/duplicate incomplete: inspect={}, edit={}, dup={}",
            cap.tool_inspected, cap.tool_edited, cap.tool_duplicated
        )));
    }
    if !cap.preset_added_and_deleted {
        return Err(StepError::Assertion(
            "tool cutting preset add/delete lifecycle did not succeed".to_string(),
        ));
    }
    if !cap.in_use_remove_refused {
        return Err(StepError::Assertion(
            "expected removing an in-use cutter without --force to be refused".to_string(),
        ));
    }
    if !cap.synced_from_machine || cap.unused_pruned_count == 0 {
        return Err(StepError::Assertion(format!(
            "tool machine-sync or unused pruning failed: synced={}, pruned={}",
            cap.synced_from_machine, cap.unused_pruned_count
        )));
    }
    if !cap.forced_remove_succeeded || !cap.forced_remove_detached_op {
        return Err(StepError::Assertion(format!(
            "forced in-use tool removal failed: removed={}, detached_op={}",
            cap.forced_remove_succeeded, cap.forced_remove_detached_op
        )));
    }
    Ok(())
}

/// Verifies Scenario 4 (`workholding`, `posts`, `sample`) outcomes.
pub fn verify_workholding_samples_capture(
    cap: &WorkholdingSamplesCapture,
) -> Result<(), StepError> {
    if !cap.custom_fixture_attached || !cap.custom_fixture_listed || !cap.custom_fixture_removed {
        return Err(StepError::Assertion(format!(
            "custom fixture attach/list/remove failed: attached={}, listed={}, removed={}",
            cap.custom_fixture_attached, cap.custom_fixture_listed, cap.custom_fixture_removed
        )));
    }
    if cap.post_catalog_count == 0 || !cap.post_inspected_grbl {
        return Err(StepError::Assertion(format!(
            "post-processor catalog listing/inspect failed: count={}, grbl={}",
            cap.post_catalog_count, cap.post_inspected_grbl
        )));
    }
    if !cap.sample_step_generated
        || cap.sample_step_face_count == 0
        || !cap.sample_step_bounds_valid
    {
        return Err(StepError::Assertion(format!(
            "generated sample STEP invalid: generated={}, faces={}, bounds_valid={}",
            cap.sample_step_generated, cap.sample_step_face_count, cap.sample_step_bounds_valid
        )));
    }
    Ok(())
}

/// Verifies Scenario 5 valid program report, exported STL mesh, and CLI flags.
pub fn verify_gcode_valid_report_and_mesh_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.valid_exit_zero || !cap.valid_report_written || !cap.valid_report_passed {
        return Err(StepError::Assertion(format!(
            "valid G-code CLI verification failed: exit0={}, report_written={}, report_passed={}",
            cap.valid_exit_zero, cap.valid_report_written, cap.valid_report_passed
        )));
    }
    if !cap.stock_stl_exported || cap.stock_stl_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "exported stock STL invalid: exported={}, triangles={}",
            cap.stock_stl_exported, cap.stock_stl_triangle_count
        )));
    }
    if !cap.tool_library_resolved
        || !cap.target_comparison_ran
        || !cap.units_fallback_inches_detected
        || !cap.arc_ijk_absolute_passed
    {
        return Err(StepError::Assertion(format!(
            "verify-gcode flag matrix incomplete: tool_lib={}, target={}, inch_fallback={}, arc_abs={}",
            cap.tool_library_resolved,
            cap.target_comparison_ran,
            cap.units_fallback_inches_detected,
            cap.arc_ijk_absolute_passed
        )));
    }
    Ok(())
}

/// Verifies Scenario 5 strict mode non-zero exits on warnings and critical crashes.
pub fn verify_gcode_strict_crash_failure_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.strict_warning_exit_nonzero {
        return Err(StepError::Assertion(
            "expected `verify-gcode --strict` to exit non-zero when warnings are present"
                .to_string(),
        ));
    }
    if !cap.strict_crash_exit_nonzero || cap.strict_crash_critical_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected `verify-gcode --strict` to exit non-zero on critical crash: nonzero={}, critical={}",
            cap.strict_crash_exit_nonzero, cap.strict_crash_critical_count
        )));
    }
    Ok(())
}

/// Verifies Scenario 6 (`validate`, `simulate`, `measure`) outcomes (`H5` cleaned).
pub fn verify_validate_sim_measure_capture(
    cap: &ValidateSimMeasureCapture,
) -> Result<(), StepError> {
    const MEASURE_TOL_MM: f64 = 0.05;
    if !cap.validate_generate_passed {
        return Err(StepError::Assertion(
            "expected `validate --generate` to pass cleanly".to_string(),
        ));
    }
    if !cap.sim_benchmark_passed
        || !cap.sim_benchmark_has_timing
        || !cap.sim_stock_stl_exported
        || cap.sim_stock_stl_triangle_count == 0
    {
        return Err(StepError::Assertion(format!(
            "simulate --benchmark --export-stock-stl failed: passed={}, timing={}, stl={}, tris={}",
            cap.sim_benchmark_passed,
            cap.sim_benchmark_has_timing,
            cap.sim_stock_stl_exported,
            cap.sim_stock_stl_triangle_count
        )));
    }
    if cap.measure_entities_hole_count < 2 {
        return Err(StepError::Assertion(format!(
            "measure --entities expected >= 2 logical holes, got {}",
            cap.measure_entities_hole_count
        )));
    }
    let d1_err = (cap.measured_bore1_dia_mm - cap.expected_bore1_dia_mm).abs();
    let d2_err = (cap.measured_bore2_dia_mm - cap.expected_bore2_dia_mm).abs();
    let sp_err = (cap.measured_spacing_mm - cap.expected_spacing_mm).abs();
    if d1_err > MEASURE_TOL_MM || d2_err > MEASURE_TOL_MM || sp_err > MEASURE_TOL_MM {
        return Err(StepError::Assertion(format!(
            "CLI entity measurement drift exceeded {MEASURE_TOL_MM} mm: d1={:.4} vs {:.4}, d2={:.4} vs {:.4}, spacing={:.4} vs {:.4}",
            cap.measured_bore1_dia_mm,
            cap.expected_bore1_dia_mm,
            cap.measured_bore2_dia_mm,
            cap.expected_bore2_dia_mm,
            cap.measured_spacing_mm,
            cap.expected_spacing_mm
        )));
    }
    Ok(())
}

// ── Then Step Handlers (strictly read-only) ──────────────────────────────────────────────────────

fn then_project_setup_workflow_persists_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let base = world
        .cli_full_parity
        .project_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.project_setup".to_string()))?;
    let mut cap = base.clone();
    if let Some(reloaded) = world.project_state.reloaded_project.as_ref() {
        cap.reloaded_machine_matches = reloaded.effective_machine_id() == cap.expected_machine_id;
        cap.reloaded_setup_count = reloaded.setups.len();
    }
    verify_project_setup_crud_capture(&cap)
}

fn then_op_keepout_workflow_updates_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_op_keepout_crud_capture(cap)
}

fn then_tools_full_crud_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_tools_full_crud_capture(cap)
}

fn then_workholding_and_samples_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    verify_workholding_samples_capture(cap)
}

fn then_verify_gcode_writes_report_and_mesh(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    verify_gcode_valid_report_and_mesh_capture(cap)
}

fn then_verify_gcode_strict_crash_exits_failure(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    verify_gcode_strict_crash_failure_capture(cap)
}

fn then_validate_sim_measure_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .validate_sim_measure
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.validate_sim_measure".to_string())
        })?;
    verify_validate_sim_measure_capture(cap)
}
