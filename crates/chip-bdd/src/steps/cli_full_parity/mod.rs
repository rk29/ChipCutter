//! Decomposed, driver-routed BDD step bindings for
//! `behavior/automation/cli_full_subcommand_parity.feature`.
//!
//! Routes 100% through `world.driver.cli_run_parity_action(...)` (`CliDriver` executes atomic
//! `<= 5`-call CLI workflows; `InProcess`, `Gui`, and `Mcp` return
//! `StepError::NotApplicableToDriver`).

use chip_cad::SurfaceKind;
use chip_cam::GeometrySelectionItem;
use chip_gcode::UnitsFallback;

pub use crate::driver::{
    CliParitySetupCrudCapture, OpKeepoutCrudCapture, ProjectSetupCrudCapture, ToolsFullCrudCapture,
    ValidateSimMeasureCapture, VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
};
use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::{CliParityAction, CliParityOutcome},
    registry::{StepError, StepRegistry},
    steps::{
        project::verify_project_roundtrip_deterministic,
        simulation::standalone_backplot::PendingBackplotProgram,
    },
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `cli_full_subcommand_parity.feature`.
#[derive(Debug, Clone, Default)]
pub struct CliFullParityState {
    pub project_setup: Option<ProjectSetupCrudCapture>,
    pub setup_crud: Option<CliParitySetupCrudCapture>,
    pub op_keepout: Option<OpKeepoutCrudCapture>,
    pub tools_crud: Option<ToolsFullCrudCapture>,
    pub workholding_samples: Option<WorkholdingSamplesCapture>,
    pub verify_gcode: Option<VerifyGcodeFlagsCapture>,
    pub validate_sim_measure: Option<ValidateSimMeasureCapture>,
}

/// Registers all `cli_full_subcommand_parity.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Explicit G-code program fixtures (`Given`)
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

    // Focused single-target `When` steps
    reg.when(
        "I swap the project machine to carvera-air via the command-line",
        when_cli_swap_machine,
    );
    reg.when(
        "I add and remove a secondary part model via the command-line",
        when_cli_add_remove_model,
    );
    reg.when(
        "I create, configure, and clean up a secondary setup via the command-line",
        when_cli_setup_crud,
    );
    reg.when(
        "I select faces, toggle suppression, and reorder a duplicated operation via the command-line",
        when_cli_op_lifecycle,
    );
    reg.when(
        "I create, edit, and apply a shared keep-out region via the command-line",
        when_cli_keepout_apply,
    );
    reg.when(
        "I attempt to remove the in-use cutter without force via the command-line",
        when_cli_tools_refuse_in_use,
    );
    reg.when(
        "I force-remove the in-use cutter via the command-line",
        when_cli_tools_force_remove,
    );
    reg.when(
        "I edit, duplicate, and prune unused tools via the command-line",
        when_cli_tools_edit_dup_prune,
    );
    reg.when(
        "I add and delete a cutting preset and sync machine tools via the command-line",
        when_cli_tools_preset_sync,
    );
    reg.when(
        "I list built-in post-processors and inspect grbl via the command-line",
        when_cli_posts_list_inspect,
    );
    reg.when(
        "I generate a built-in sample STEP part via the command-line",
        when_cli_samples_generate,
    );
    reg.when(
        "I attach, list, and remove a custom STEP fixture model via the command-line",
        when_cli_fixture_attach_remove,
    );
    reg.when(
        "I run command-line verify-gcode with JSON report, tool library, and stock STL export",
        when_cli_verify_gcode_valid,
    );
    reg.when(
        "I run command-line verify-gcode in strict mode on the rapid-crash program",
        when_cli_verify_gcode_strict_crash,
    );
    reg.when(
        "I run command-line verify-gcode with inch unit fallback",
        when_cli_verify_gcode_inch_fallback,
    );
    reg.when(
        "I run command-line verify-gcode with absolute arc-center mode",
        when_cli_verify_gcode_abs_arc,
    );
    reg.when(
        "I run command-line verify-gcode in strict mode on the undefined-tool program",
        when_cli_verify_gcode_strict_warning,
    );
    reg.when(
        "I run command-line validate with generation enabled",
        when_cli_validate_generate,
    );
    reg.when(
        "I run command-line simulation benchmark with stock STL export",
        when_cli_sim_benchmark,
    );
    reg.when(
        "I run command-line bore entity measurement on the STEP model",
        when_cli_measure_bores,
    );

    // Concrete read-only `Then` steps
    reg.then(
        "the reloaded project persists the swapped machine ID carvera-air",
        then_machine_swap_persists,
    );
    reg.then(
        "the secondary part model is listed after adding and absent after removal",
        then_model_add_remove_persists,
    );
    reg.then(
        "the added setup persists its G55 WCS slot, fixed-box stock, and linuxcnc post override while the duplicated setup is removed",
        then_setup_crud_persists,
    );
    reg.then(
        "the operation has bound selections, is unsuppressed, and places the duplicated operation first",
        then_op_lifecycle_verified,
    );
    reg.then(
        "the operation links the shared keep-out ID and enables fixture avoidance",
        then_keepout_apply_verified,
    );
    reg.then(
        "removing the in-use cutter without force exits non-zero and retains the cutter",
        then_tools_refuse_in_use_verified,
    );
    reg.then(
        "the forced removal deletes the cutter and clears the operation tool reference",
        then_tools_force_remove_verified,
    );
    reg.then(
        "the edited tool name and stickout persist and unused duplicates are pruned",
        then_tools_edit_dup_prune_verified,
    );
    reg.then(
        "the cutting preset is added then deleted and syncing machine tools increases the project tool count",
        then_tools_preset_sync_verified,
    );
    reg.then(
        "the post-processor catalog lists built-in entries and grbl inspection reports post ID grbl",
        then_posts_list_inspect_verified,
    );
    reg.then(
        "the generated sample STEP file imports with at least 1 face and positive bounding dimensions",
        then_samples_generate_verified,
    );
    reg.then(
        "the custom STEP fixture ID is listed after attachment and absent after removal",
        then_fixture_attach_remove_verified,
    );
    reg.then(
        "verify-gcode exits 0, writes a passing JSON report, and exports a stock STL with positive triangle count",
        then_verify_gcode_valid_verified,
    );
    reg.then(
        "verify-gcode exits non-zero and reports at least 1 critical crash diagnostic",
        then_verify_gcode_strict_crash_verified,
    );
    reg.then(
        "verify-gcode reports initial_units as inches",
        then_verify_gcode_inch_verified,
    );
    reg.then(
        "verify-gcode reports passed true for the absolute-arc program",
        then_verify_gcode_abs_arc_verified,
    );
    reg.then(
        "verify-gcode exits non-zero with strict mode active and at least 1 warning diagnostic",
        then_verify_gcode_strict_warning_verified,
    );
    reg.then(
        "command-line validate JSON reports passed true with 0 errors",
        then_validate_generate_verified,
    );
    reg.then(
        "simulation benchmark passes with timing output and exports a stock STL with positive triangle count",
        then_sim_benchmark_verified,
    );
    reg.then(
        "measured bore diameters and center spacing match the generated STEP dimensions within 0.05 mm",
        then_measure_bores_verified,
    );
}

// ── Given (explicit G-code fixtures) ─────────────────────────────────────────────────────────────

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

// ── Helpers ──────────────────────────────────────────────────────────────────────────────────────

fn find_declared_gcode(world: &BddWorld, label: &str) -> Result<String, StepError> {
    world
        .simulation
        .backplot
        .pending_programs
        .iter()
        .find(|p| p.label == label)
        .map(|p| p.gcode_text.clone())
        .ok_or_else(|| StepError::MissingState(format!("declared G-code program '{label}'")))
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

fn verify_machine_swap_reload_identical(world: &mut BddWorld) -> Result<(), StepError> {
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
    Ok(())
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_cli_swap_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::MachineSwap {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ProjectSetup(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.project_setup = Some(cap);
            world.cam_2d.expected_reload_check = Some(verify_machine_swap_reload_identical);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_add_remove_model(world: &mut BddWorld) -> Result<(), StepError> {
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
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ModelAddRemove {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
            secondary_step_bytes: secondary_step.as_bytes(),
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ProjectSetup(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.project_setup = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_setup_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::SetupCreateEditDelete {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::SetupCrud(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.setup_crud = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_op_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let face_id = resolve_pocket_face_id(world)?;
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::OpLifecycle {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
            face_id,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::OpKeepout(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.op_keepout = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_keepout_apply(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::KeepoutLinkApply {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::OpKeepout(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.op_keepout = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_tools_refuse_in_use(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ToolsRefuseInUse {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ToolsCrud(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.tools_crud = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_tools_force_remove(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ToolsForceRemove {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ToolsCrud(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.tools_crud = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_tools_edit_dup_prune(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ToolsEditDupPrune {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ToolsCrud(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.tools_crud = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_tools_preset_sync(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ToolsPresetAndSync {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ToolsCrud(cap, final_proj) => {
            world.project = Some(final_proj);
            world.cli_full_parity.tools_crud = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_posts_list_inspect(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::PostsListInspect)?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::WorkholdingSamples(cap, _) => {
            world.cli_full_parity.workholding_samples = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_samples_generate(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::SamplesGenerate)?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::WorkholdingSamples(cap, _) => {
            world.cli_full_parity.workholding_samples = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_fixture_attach_remove(world: &mut BddWorld) -> Result<(), StepError> {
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
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::FixtureAttachRemove {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
            fixture_step_bytes: fixture_step.as_bytes(),
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::WorkholdingSamples(cap, maybe_proj) => {
            if let Some(p) = maybe_proj {
                world.project = Some(p);
            }
            world.cli_full_parity.workholding_samples = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_verify_gcode_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "valid_multipass")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeValidReportMesh { gcode: &gcode })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::VerifyGcode(cap) => {
            world.cli_full_parity.verify_gcode = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_verify_gcode_strict_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "rapid_crash")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeStrictCrash { gcode: &gcode })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::VerifyGcode(cap) => {
            world.cli_full_parity.verify_gcode = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_verify_gcode_inch_fallback(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "inch_fallback")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeInchFallback { gcode: &gcode })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::VerifyGcode(cap) => {
            world.cli_full_parity.verify_gcode = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_verify_gcode_abs_arc(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "abs_arc")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeAbsArc { gcode: &gcode })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::VerifyGcode(cap) => {
            world.cli_full_parity.verify_gcode = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_verify_gcode_strict_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "warning_only")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeStrictWarning { gcode: &gcode })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::VerifyGcode(cap) => {
            world.cli_full_parity.verify_gcode = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_validate_generate(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ValidateGenerate {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ValidateSimMeasure(cap, report) => {
            world.cam_2d.validation_report = report;
            world.cli_full_parity.validate_sim_measure = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_sim_benchmark(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::SimBenchmarkExport {
            project: &project,
            model_bytes,
            extra_model_files: &world.model_files,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ValidateSimMeasure(cap, _) => {
            world.cli_full_parity.validate_sim_measure = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

fn when_cli_measure_bores(world: &mut BddWorld) -> Result<(), StepError> {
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
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::MeasureBores {
            expected_d1,
            expected_d2,
            expected_spacing,
        })?;
    world.mark_driver_exercised();
    match outcome {
        CliParityOutcome::ValidateSimMeasure(cap, _) => {
            world.cli_full_parity.validate_sim_measure = Some(cap);
            Ok(())
        }
        _ => Err(StepError::Execution(
            "unexpected parity outcome".to_string(),
        )),
    }
}

// ── Public Focused Pure Verifiers ────────────────────────────────────────────────────────────────

/// Verifies `project swap-machine` persisted the target machine ID after reload.
pub fn verify_cli_machine_swap(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if cap.expected_machine_id.trim().is_empty()
        || cap.machine_swapped_to != cap.expected_machine_id
        || !cap.reloaded_machine_matches
    {
        return Err(StepError::Assertion(format!(
            "machine swap mismatch: got '{}', expected '{}', reloaded_ok={}",
            cap.machine_swapped_to, cap.expected_machine_id, cap.reloaded_machine_matches
        )));
    }
    Ok(())
}

/// Verifies `project add-model` + `remove-model` lifecycle.
pub fn verify_cli_model_add_remove(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if !cap.model_added_and_listed || !cap.model_removed_cleanly {
        return Err(StepError::Assertion(format!(
            "model add/list/remove lifecycle incomplete: added_listed={}, removed={}",
            cap.model_added_and_listed, cap.model_removed_cleanly
        )));
    }
    Ok(())
}

/// Verifies `setup add / set-post / set-stock / duplicate / remove` lifecycle.
pub fn verify_cli_setup_crud(cap: &CliParitySetupCrudCapture) -> Result<(), StepError> {
    if cap.added_setup_id.trim().is_empty()
        || !cap.wcs_slot_g55_persisted
        || !cap.fixed_box_stock_persisted
        || !cap.post_override_linuxcnc
        || !cap.duplicate_removed
    {
        return Err(StepError::Assertion(format!(
            "setup CRUD check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Verifies operation face selection, suppress/unsuppress, duplicate, and reorder.
pub fn verify_cli_op_lifecycle(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_selection_updated
        || !cap.op_suppress_unsuppress_roundtrip
        || !cap.op_duplicated_reordered_removed
    {
        return Err(StepError::Assertion(format!(
            "operation lifecycle incomplete: select={}, suppress_roundtrip={}, reordered={}",
            cap.op_selection_updated,
            cap.op_suppress_unsuppress_roundtrip,
            cap.op_duplicated_reordered_removed
        )));
    }
    Ok(())
}

/// Verifies keep-out add, edit, link, and apply-to-setup persistence.
pub fn verify_cli_keepout_apply(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.keepout_added_and_listed
        || !cap.keepout_edited_accurately
        || !cap.keepout_linked_and_unlinked
        || !cap.keepout_applied_to_setup
    {
        return Err(StepError::Assertion(format!(
            "keep-out apply incomplete: add={}, edit={}, link={}, apply={}",
            cap.keepout_added_and_listed,
            cap.keepout_edited_accurately,
            cap.keepout_linked_and_unlinked,
            cap.keepout_applied_to_setup
        )));
    }
    Ok(())
}

/// Verifies `tools remove` without `--force` fails and retains an in-use cutter.
pub fn verify_cli_tools_refuse_in_use(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.in_use_remove_refused {
        return Err(StepError::Assertion(
            "expected removing an in-use cutter without --force to exit non-zero and retain the cutter".to_string(),
        ));
    }
    Ok(())
}

/// Verifies `tools remove --force` deletes the cutter and detaches the referencing operation.
pub fn verify_cli_tools_force_remove(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.forced_remove_succeeded || !cap.forced_remove_detached_op {
        return Err(StepError::Assertion(format!(
            "forced in-use tool removal failed: removed={}, detached_op={}",
            cap.forced_remove_succeeded, cap.forced_remove_detached_op
        )));
    }
    Ok(())
}

/// Verifies `tools edit`, `tools duplicate`, and `tools prune-unused`.
pub fn verify_cli_tools_edit_dup_prune(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.tool_edited || !cap.tool_duplicated || cap.unused_pruned_count == 0 {
        return Err(StepError::Assertion(format!(
            "tool edit/dup/prune failed: edited={}, dup_pruned={}, pruned_count={}",
            cap.tool_edited, cap.tool_duplicated, cap.unused_pruned_count
        )));
    }
    Ok(())
}

/// Verifies `tools preset add/delete` and `tools sync-from-machine`.
pub fn verify_cli_tools_preset_sync(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if !cap.preset_added_and_deleted || !cap.synced_from_machine {
        return Err(StepError::Assertion(format!(
            "tool preset/sync failed: preset_ok={}, synced={}",
            cap.preset_added_and_deleted, cap.synced_from_machine
        )));
    }
    Ok(())
}

/// Verifies `list-posts` and `posts inspect grbl`.
pub fn verify_cli_posts_list_inspect(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if cap.post_catalog_count == 0 || !cap.post_inspected_grbl {
        return Err(StepError::Assertion(format!(
            "post-processor catalog listing/inspect failed: count={}, grbl={}",
            cap.post_catalog_count, cap.post_inspected_grbl
        )));
    }
    Ok(())
}

/// Verifies `generate-sample-step` writes a STEP file with faces and positive bounds.
pub fn verify_cli_samples_generate(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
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

/// Verifies structured JSON `workholding add-model / list / remove`.
pub fn verify_cli_fixture_attach_remove(cap: &WorkholdingSamplesCapture) -> Result<(), StepError> {
    if !cap.custom_fixture_attached || !cap.custom_fixture_listed || !cap.custom_fixture_removed {
        return Err(StepError::Assertion(format!(
            "custom fixture attach/list/remove failed: attached={}, listed={}, removed={}",
            cap.custom_fixture_attached, cap.custom_fixture_listed, cap.custom_fixture_removed
        )));
    }
    Ok(())
}

/// Verifies valid `verify-gcode` JSON report, tool library resolution, target comparison, and STL.
pub fn verify_cli_verify_gcode_valid(cap: &VerifyGcodeFlagsCapture) -> Result<(), StepError> {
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
    if !cap.tool_library_resolved || !cap.target_comparison_ran {
        return Err(StepError::Assertion(format!(
            "verify-gcode tool_library/target checks failed: tool_lib={}, target={}",
            cap.tool_library_resolved, cap.target_comparison_ran
        )));
    }
    Ok(())
}

/// Verifies `verify-gcode --strict` exits non-zero on a rapid crash with critical count > 0.
pub fn verify_cli_verify_gcode_strict_crash(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.strict_crash_exit_nonzero || cap.strict_crash_critical_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected verify-gcode --strict to fail on rapid crash: nonzero={}, critical={}",
            cap.strict_crash_exit_nonzero, cap.strict_crash_critical_count
        )));
    }
    Ok(())
}

/// Verifies `verify-gcode --units-fallback in` detects inch units.
pub fn verify_cli_verify_gcode_inch(cap: &VerifyGcodeFlagsCapture) -> Result<(), StepError> {
    if !cap.units_fallback_inches_detected {
        return Err(StepError::Assertion(
            "expected verify-gcode --units-fallback in to report initial_units == 'in'".to_string(),
        ));
    }
    Ok(())
}

/// Verifies `verify-gcode --arc-ijk absolute` parses absolute arc centers and passes.
pub fn verify_cli_verify_gcode_abs_arc(cap: &VerifyGcodeFlagsCapture) -> Result<(), StepError> {
    if !cap.arc_ijk_absolute_passed {
        return Err(StepError::Assertion(
            "expected verify-gcode --arc-ijk absolute to pass".to_string(),
        ));
    }
    Ok(())
}

/// Verifies `verify-gcode --strict` exits non-zero on an undefined-tool warning.
pub fn verify_cli_verify_gcode_strict_warning(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.strict_warning_exit_nonzero {
        return Err(StepError::Assertion(
            "expected verify-gcode --strict to exit non-zero on undefined-tool warning".to_string(),
        ));
    }
    Ok(())
}

/// Verifies `validate --generate --json` passed with 0 errors.
pub fn verify_cli_validate_generate(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
    if !cap.validate_generate_passed {
        return Err(StepError::Assertion(
            "expected `validate --generate --json` to report passed=true and error_count=0"
                .to_string(),
        ));
    }
    Ok(())
}

/// Verifies `simulate --benchmark --export-stock-stl` passed with timing and STL triangles > 0.
pub fn verify_cli_sim_benchmark(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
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
    Ok(())
}

/// Verifies `measure --entities` + `measure --bores` matches STEP bore diameters and spacing.
pub fn verify_cli_measure_bores(cap: &ValidateSimMeasureCapture) -> Result<(), StepError> {
    const MEASURE_TOL_MM: f64 = 0.05;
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

// ── Backwards-Compatible Aggregate Verifiers (used by existing unit tests) ───────────────────────

#[cfg(test)]
pub fn verify_project_setup_crud_capture(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    verify_cli_machine_swap(cap)?;
    verify_cli_model_add_remove(cap)?;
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
    if cap.reloaded_setup_count == 0 || cap.reloaded_setup_count != cap.expected_setup_count {
        return Err(StepError::Assertion(format!(
            "reloaded setup count mismatch: {} vs {}",
            cap.reloaded_setup_count, cap.expected_setup_count
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_op_keepout_crud_capture(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_listed_and_inspected {
        return Err(StepError::Assertion(
            "operation list/inspect check failed".to_string(),
        ));
    }
    verify_cli_op_lifecycle(cap)?;
    verify_cli_keepout_apply(cap)?;
    if !cap.temp_keepout_removed {
        return Err(StepError::Assertion(
            "temporary keep-out removal check failed".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_tools_full_crud_capture(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if cap.materials_listed_count == 0 {
        return Err(StepError::Assertion(
            "expected built-in workpiece material catalog listing to be non-empty".to_string(),
        ));
    }
    if !cap.tool_inspected {
        return Err(StepError::Assertion("tool inspect failed".to_string()));
    }
    verify_cli_tools_edit_dup_prune(cap)?;
    verify_cli_tools_preset_sync(cap)?;
    verify_cli_tools_refuse_in_use(cap)?;
    verify_cli_tools_force_remove(cap)
}

#[cfg(test)]
pub fn verify_workholding_samples_capture(
    cap: &WorkholdingSamplesCapture,
) -> Result<(), StepError> {
    verify_cli_fixture_attach_remove(cap)?;
    verify_cli_posts_list_inspect(cap)?;
    verify_cli_samples_generate(cap)
}

#[cfg(test)]
pub fn verify_gcode_valid_report_and_mesh_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    verify_cli_verify_gcode_valid(cap)?;
    verify_cli_verify_gcode_inch(cap)?;
    verify_cli_verify_gcode_abs_arc(cap)
}

#[cfg(test)]
pub fn verify_gcode_strict_crash_failure_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    verify_cli_verify_gcode_strict_warning(cap)?;
    verify_cli_verify_gcode_strict_crash(cap)
}

#[cfg(test)]
pub fn verify_validate_sim_measure_capture(
    cap: &ValidateSimMeasureCapture,
) -> Result<(), StepError> {
    verify_cli_validate_generate(cap)?;
    verify_cli_sim_benchmark(cap)?;
    verify_cli_measure_bores(cap)
}

// ── Then Step Handlers (strictly read-only) ──────────────────────────────────────────────────────

fn then_machine_swap_persists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut cap = world
        .cli_full_parity
        .project_setup
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.project_setup".to_string()))?;
    if let Some(reloaded) = world.project_state.reloaded_project.as_ref() {
        cap.reloaded_machine_matches = reloaded.effective_machine_id() == cap.expected_machine_id;
    }
    world.record_observation("swapped_machine_id", cap.machine_swapped_to.clone());
    verify_cli_machine_swap(&cap)
}

fn then_model_add_remove_persists(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .project_setup
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.project_setup".to_string()))?;
    world.record_observation(
        "model_manifest_lifecycle",
        format!(
            "added_listed={} removed={}",
            cap.model_added_and_listed, cap.model_removed_cleanly
        ),
    );
    verify_cli_model_add_remove(&cap)
}

fn then_setup_crud_persists(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    world.record_observation("added_setup_id", cap.added_setup_id.clone());
    verify_cli_setup_crud(&cap)
}

fn then_op_lifecycle_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    world.record_observation(
        "op_lifecycle",
        format!(
            "select={} suppress_rt={} reordered={}",
            cap.op_selection_updated,
            cap.op_suppress_unsuppress_roundtrip,
            cap.op_duplicated_reordered_removed
        ),
    );
    verify_cli_op_lifecycle(&cap)
}

fn then_keepout_apply_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    world.record_observation(
        "keepout_applied_to_setup",
        cap.keepout_applied_to_setup.to_string(),
    );
    verify_cli_keepout_apply(&cap)
}

fn then_tools_refuse_in_use_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    world.record_observation(
        "in_use_remove_refused",
        cap.in_use_remove_refused.to_string(),
    );
    verify_cli_tools_refuse_in_use(&cap)
}

fn then_tools_force_remove_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    world.record_observation(
        "forced_remove",
        format!(
            "removed={} detached={}",
            cap.forced_remove_succeeded, cap.forced_remove_detached_op
        ),
    );
    verify_cli_tools_force_remove(&cap)
}

fn then_tools_edit_dup_prune_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    world.record_observation("unused_pruned_count", cap.unused_pruned_count.to_string());
    verify_cli_tools_edit_dup_prune(&cap)
}

fn then_tools_preset_sync_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    world.record_observation(
        "preset_and_sync",
        format!(
            "preset_ok={} synced={}",
            cap.preset_added_and_deleted, cap.synced_from_machine
        ),
    );
    verify_cli_tools_preset_sync(&cap)
}

fn then_posts_list_inspect_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    world.record_observation("post_catalog_count", cap.post_catalog_count.to_string());
    verify_cli_posts_list_inspect(&cap)
}

fn then_samples_generate_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    world.record_observation("sample_step_faces", cap.sample_step_face_count.to_string());
    verify_cli_samples_generate(&cap)
}

fn then_fixture_attach_remove_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    world.record_observation(
        "fixture_attach_remove",
        format!(
            "attached={} listed={} removed={}",
            cap.custom_fixture_attached, cap.custom_fixture_listed, cap.custom_fixture_removed
        ),
    );
    verify_cli_fixture_attach_remove(&cap)
}

fn then_verify_gcode_valid_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation(
        "verify_gcode_stl_tris",
        cap.stock_stl_triangle_count.to_string(),
    );
    verify_cli_verify_gcode_valid(&cap)
}

fn then_verify_gcode_strict_crash_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation(
        "strict_crash_critical_count",
        cap.strict_crash_critical_count.to_string(),
    );
    verify_cli_verify_gcode_strict_crash(&cap)
}

fn then_verify_gcode_inch_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation(
        "units_fallback_in",
        cap.units_fallback_inches_detected.to_string(),
    );
    verify_cli_verify_gcode_inch(&cap)
}

fn then_verify_gcode_abs_arc_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation(
        "arc_ijk_absolute_passed",
        cap.arc_ijk_absolute_passed.to_string(),
    );
    verify_cli_verify_gcode_abs_arc(&cap)
}

fn then_verify_gcode_strict_warning_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation(
        "strict_warning_exit_nonzero",
        cap.strict_warning_exit_nonzero.to_string(),
    );
    verify_cli_verify_gcode_strict_warning(&cap)
}

fn then_validate_generate_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .validate_sim_measure
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.validate_sim_measure".to_string())
        })?;
    world.record_observation(
        "validate_generate_passed",
        cap.validate_generate_passed.to_string(),
    );
    verify_cli_validate_generate(&cap)
}

fn then_sim_benchmark_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .validate_sim_measure
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.validate_sim_measure".to_string())
        })?;
    world.record_observation(
        "sim_stock_stl_tris",
        cap.sim_stock_stl_triangle_count.to_string(),
    );
    verify_cli_sim_benchmark(&cap)
}

fn then_measure_bores_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .validate_sim_measure
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.validate_sim_measure".to_string())
        })?;
    world.record_observation(
        "measured_bores_mm",
        format!(
            "d1={:.3} d2={:.3} pitch={:.3}",
            cap.measured_bore1_dia_mm, cap.measured_bore2_dia_mm, cap.measured_spacing_mm
        ),
    );
    verify_cli_measure_bores(&cap)
}
