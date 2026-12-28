//! Decomposed, single-action, driver-routed BDD step bindings for
//! `behavior/automation/cli_full_subcommand_parity.feature`.
//!
//! Routes 100% through `world.driver.cli_run_parity_action(...)` (`CliDriver` executes atomic
//! single-action CLI workflows; `InProcess`, `Gui`, and `Mcp` return
//! `StepError::NotApplicableToDriver`).

mod verifiers;

pub use verifiers::*;

use chip_cad::SurfaceKind;
use chip_cam::{
    FixtureBody, FixtureKind, GeometrySelectionItem, Operation, OperationKind, Setup,
    SharedAvoidRegion, WorkOffsetSlot,
};
use chip_gcode::UnitsFallback;
use chip_math::ParamLength;
use chip_project::{ModelEntry, ModelRole, compute_sha256_hex};
use chip_tools::{CuttingPreset, ToolId};

pub use crate::driver::{
    CliParitySetupCrudCapture, OpKeepoutCrudCapture, ProjectSetupCrudCapture, ToolsFullCrudCapture,
    ValidateSimMeasureCapture, VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
};
use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::{CliParityAction, CliParityOutcome},
    registry::{StepError, StepRegistry},
    steps::{
        project::verify_project_roundtrip_deterministic,
        simulation::standalone_backplot::PendingBackplotProgram,
    },
    world::BddWorld,
};

const SECONDARY_MODEL_ID: &str = "model_secondary";
const SECONDARY_SETUP_ID: &str = "setup_secondary_cli";
const SHARED_KEEPOUT_ID: &str = "ko_cli_parity";
const SPARE_TOOL_ID: &str = "spare_unused_mill";
const CLI_PRESET_ID: &str = "cli_alu_preset";
const CUSTOM_FIXTURE_ID: &str = "fix_custom_step_cli";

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
    // Explicit prerequisite & G-code fixtures (`Given`)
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
    reg.given(
        "a secondary part model exists in the project",
        given_secondary_part_model_exists,
    );
    reg.given(
        "a secondary setup exists in the project",
        given_secondary_setup_exists,
    );
    reg.given(
        "the primary operation is suppressed",
        given_primary_operation_suppressed,
    );
    reg.given(
        "a second operation exists in the primary setup",
        given_second_operation_exists,
    );
    reg.given(
        "a shared keep-out region exists in the project",
        given_shared_keepout_exists,
    );
    reg.given(
        "an unused spare cutter exists in the project tool library",
        given_unused_spare_cutter_exists,
    );
    reg.given(
        "a cutting preset exists on the project cutter",
        given_cutting_preset_exists,
    );
    reg.given(
        "a custom STEP fixture model is attached to the setup",
        given_custom_step_fixture_attached,
    );

    // Focused single-action `When` steps
    reg.when(
        "I swap the project machine to carvera-air via the command-line",
        when_cli_swap_machine,
    );
    reg.when(
        "I add a secondary part model via the command-line",
        when_cli_model_add,
    );
    reg.when(
        "I remove the secondary part model via the command-line",
        when_cli_model_remove,
    );
    reg.when(
        "I add a secondary setup with G55 WCS slot via the command-line",
        when_cli_setup_add_g55,
    );
    reg.when(
        "I configure fixed-box stock on the secondary setup via the command-line",
        when_cli_setup_set_stock,
    );
    reg.when(
        "I override the secondary setup post-processor to linuxcnc via the command-line",
        when_cli_setup_set_post,
    );
    reg.when(
        "I duplicate the secondary setup via the command-line",
        when_cli_setup_duplicate,
    );
    reg.when(
        "I remove the secondary setup via the command-line",
        when_cli_setup_remove,
    );
    reg.when(
        "I select the pocket planar face on the operation via the command-line",
        when_cli_op_select_face,
    );
    reg.when(
        "I suppress the operation via the command-line",
        when_cli_op_suppress,
    );
    reg.when(
        "I unsuppress the operation via the command-line",
        when_cli_op_unsuppress,
    );
    reg.when(
        "I duplicate the operation via the command-line",
        when_cli_op_duplicate,
    );
    reg.when(
        "I reorder the second operation to index 0 via the command-line",
        when_cli_op_reorder_first,
    );
    reg.when(
        "I add a shared keep-out region via the command-line",
        when_cli_keepout_add,
    );
    reg.when(
        "I edit the shared keep-out region via the command-line",
        when_cli_keepout_edit,
    );
    reg.when(
        "I link the shared keep-out region to the operation via the command-line",
        when_cli_keepout_link,
    );
    reg.when(
        "I apply the shared keep-out region to the setup via the command-line",
        when_cli_keepout_apply_setup,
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
        "I edit the project cutter name and stickout via the command-line",
        when_cli_tools_edit,
    );
    reg.when(
        "I duplicate the project cutter via the command-line",
        when_cli_tools_duplicate,
    );
    reg.when(
        "I prune unused project cutters via the command-line",
        when_cli_tools_prune_unused,
    );
    reg.when(
        "I add a derived cutting preset to the cutter via the command-line",
        when_cli_tools_preset_add,
    );
    reg.when(
        "I delete the cutting preset from the cutter via the command-line",
        when_cli_tools_preset_delete,
    );
    reg.when(
        "I sync machine tools from carvera-air via the command-line",
        when_cli_tools_sync_machine,
    );
    reg.when(
        "I list built-in post-processors via the command-line",
        when_cli_posts_list,
    );
    reg.when(
        "I inspect the grbl post-processor via the command-line",
        when_cli_posts_inspect_grbl,
    );
    reg.when(
        "I generate a built-in sample STEP part via the command-line",
        when_cli_samples_generate,
    );
    reg.when(
        "I attach a custom STEP fixture model via the command-line",
        when_cli_fixture_attach,
    );
    reg.when(
        "I remove the custom STEP fixture model via the command-line",
        when_cli_fixture_remove,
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

    // Concrete, current-state, atomic read-only `Then` steps
    reg.then(
        "the reloaded project persists the swapped machine ID carvera-air",
        then_machine_swap_persists,
    );
    reg.then(
        "the project model list includes the secondary part model",
        then_model_list_includes_secondary,
    );
    reg.then(
        "the project model list does not contain the secondary part model",
        then_model_list_excludes_secondary,
    );
    reg.then(
        "the reloaded project contains the added secondary setup",
        then_setup_added_present,
    );
    reg.then(
        "the added secondary setup uses WCS slot G55",
        then_setup_uses_g55,
    );
    reg.then(
        "the secondary setup persists fixed-box stock",
        then_setup_fixed_box_stock,
    );
    reg.then(
        "the secondary setup persists post override linuxcnc",
        then_setup_post_linuxcnc,
    );
    reg.then(
        "the reloaded project includes the duplicated setup",
        then_setup_duplicated_present,
    );
    reg.then(
        "the removed secondary setup is absent from the reloaded project",
        then_setup_removed_absent,
    );
    reg.then(
        "the operation has bound face selections",
        then_op_has_bound_selections,
    );
    reg.then(
        "the operation is suppressed in the reloaded project",
        then_op_is_suppressed,
    );
    reg.then(
        "the operation is active in the reloaded project",
        then_op_is_active,
    );
    reg.then(
        "the setup contains the duplicated operation",
        then_op_duplicated_present,
    );
    reg.then(
        "the reordered operation appears first in the setup",
        then_op_reordered_first,
    );
    reg.then(
        "the project contains the shared keep-out region",
        then_keepout_present,
    );
    reg.then(
        "the shared keep-out region persists its updated name and clearance",
        then_keepout_edited,
    );
    reg.then(
        "the operation links the shared keep-out ID",
        then_keepout_linked,
    );
    reg.then(
        "the operation enables fixture avoidance",
        then_keepout_avoid_all_fixtures,
    );
    reg.then(
        "the command-line tool removal exits non-zero",
        then_tools_remove_exits_nonzero,
    );
    reg.then(
        "the in-use cutter remains in the project tool library",
        then_in_use_cutter_retained,
    );
    reg.then(
        "the cutter is absent from the project tool library",
        then_cutter_absent_after_force_remove,
    );
    reg.then(
        "the operation tool reference is cleared",
        then_op_tool_reference_cleared,
    );
    reg.then(
        "the edited cutter persists its updated name and stickout",
        then_tools_edited_persists,
    );
    reg.then(
        "the duplicated cutter is present in the project tool library",
        then_tools_duplicated_present,
    );
    reg.then(
        "the unused spare cutter is absent from the project tool library",
        then_unused_spare_cutter_absent,
    );
    reg.then(
        "the cutter contains the added cutting preset",
        then_preset_added_present,
    );
    reg.then(
        "the deleted cutting preset is absent from the cutter",
        then_preset_deleted_absent,
    );
    reg.then(
        "the project tool count increases after machine tool sync",
        then_tools_synced_from_machine,
    );
    reg.then(
        "the post-processor catalog lists at least 1 built-in entry",
        then_posts_list_verified,
    );
    reg.then(
        "post-processor inspection reports post ID grbl",
        then_posts_inspect_grbl_verified,
    );
    reg.then(
        "the generated sample STEP file imports with at least 1 face",
        then_sample_step_has_faces,
    );
    reg.then(
        "the generated sample STEP file has positive bounding dimensions",
        then_sample_step_has_positive_bounds,
    );
    reg.then(
        "the setup workholding list includes the custom STEP fixture ID",
        then_fixture_attached_listed,
    );
    reg.then(
        "the custom STEP fixture ID is absent from the setup workholding list",
        then_fixture_removed_absent,
    );
    reg.then("verify-gcode exits 0", then_verify_gcode_exits_zero);
    reg.then(
        "verify-gcode writes a passing JSON report",
        then_verify_gcode_passing_report,
    );
    reg.then(
        "verify-gcode exports a stock STL with positive triangle count",
        then_verify_gcode_stock_stl,
    );
    reg.then(
        "verify-gcode exits non-zero",
        then_verify_gcode_exits_nonzero,
    );
    reg.then(
        "verify-gcode reports at least 1 critical crash diagnostic",
        then_verify_gcode_critical_crash,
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
        "verify-gcode reports strict mode active with at least 1 warning diagnostic",
        then_verify_gcode_strict_warning_diag,
    );
    reg.then(
        "command-line validate JSON reports passed true with 0 errors",
        then_validate_generate_verified,
    );
    reg.then(
        "simulation benchmark passes with timing output",
        then_sim_benchmark_passed_timing,
    );
    reg.then(
        "simulation benchmark exports a stock STL with positive triangle count",
        then_sim_benchmark_stock_stl,
    );
    reg.then(
        "measured bore diameters and center spacing match the generated STEP dimensions within 0.05 mm",
        then_measure_bores_verified,
    );
}

// ── Given (explicit prerequisite & G-code fixtures) ──────────────────────────────────────────────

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

fn given_secondary_part_model_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let sec_x = world.rng.f64_step("cli_p1_sec_x_mm", 28.0, 44.0, 2.0);
    let sec_y = world.rng.f64_step("cli_p1_sec_y_mm", 20.0, 34.0, 2.0);
    let sec_z = world.rng.f64_step("cli_p1_sec_z_mm", 8.0, 14.0, 1.0);
    let step_text = build_parametric_plate_step(
        "secondary_part.step",
        [sec_x, sec_y, sec_z],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let sha = compute_sha256_hex(&bytes);
    world
        .model_files
        .insert("secondary_part.step".to_string(), bytes);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.models.push(ModelEntry::new(
        SECONDARY_MODEL_ID,
        "secondary_part.step",
        &sha,
    ));
    Ok(())
}

fn given_secondary_setup_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.setups.push(Setup::new(
        SECONDARY_SETUP_ID,
        "Secondary Setup",
        WorkOffsetSlot::G55,
    ));
    Ok(())
}

fn given_primary_operation_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let op = project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("primary operation".to_string()))?;
    op.suppressed = true;
    Ok(())
}

fn given_second_operation_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.clone());
    let mut op2 = Operation::new("op_second_cli", "Cloned Pocket", OperationKind::Pocket2D);
    op2.tool_id = tool_id;
    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
    setup.operations.push(op2);
    Ok(())
}

fn given_shared_keepout_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.avoid_regions.push(SharedAvoidRegion {
        id: SHARED_KEEPOUT_ID.to_string(),
        name: "Clamp Zone".to_string(),
        suppressed: false,
        selections: Vec::new(),
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.5)),
    });
    Ok(())
}

fn given_unused_spare_cutter_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let spare = flat_endmill(SPARE_TOOL_ID, 9, 4.0).build();
    project.ensure_tool_embedded(&spare);
    Ok(())
}

fn given_cutting_preset_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id: ToolId = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.tool_id.clone())
        .ok_or_else(|| StepError::MissingState("primary operation tool_id".to_string()))?;
    let tool = project
        .tools
        .iter_mut()
        .find(|t| t.id == tool_id)
        .ok_or_else(|| StepError::MissingState("project cutter".to_string()))?;
    tool.presets.push(CuttingPreset {
        id: CLI_PRESET_ID.to_string(),
        name: "Alu 6061 Derive".to_string(),
        material: "Aluminum 6061-T6".to_string(),
        material_id: Some("aluminum-6061-t6".to_string()),
        spindle_rpm: 12000.0,
        surface_speed_m_min: 180.0,
        chipload_mm_tooth: 0.03,
        cutting_feed_mm_min: 1080.0,
        lead_feed_mm_min: 800.0,
        ramp_feed_mm_min: 400.0,
        plunge_feed_mm_min: 300.0,
        default_stepdown_mm: 2.0,
        default_stepover_mm: 2.4,
        optimal_load_mm: None,
        coolant_override: None,
    });
    Ok(())
}

fn given_custom_step_fixture_attached(world: &mut BddWorld) -> Result<(), StepError> {
    let fx_x = world.rng.f64_step("cli_p4_fix_x_mm", 20.0, 36.0, 2.0);
    let fx_y = world.rng.f64_step("cli_p4_fix_y_mm", 14.0, 26.0, 2.0);
    let fx_z = world.rng.f64_step("cli_p4_fix_z_mm", 6.0, 12.0, 1.0);
    let step_text = build_parametric_plate_step(
        "custom_fixture.step",
        [fx_x, fx_y, fx_z],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let sha = compute_sha256_hex(&bytes);
    world
        .model_files
        .insert("custom_fixture.step".to_string(), bytes);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut entry = ModelEntry::new("fixture_model_cli", "custom_fixture.step", &sha);
    entry.role = ModelRole::Fixture;
    project.models.push(entry);
    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
    setup.fixtures.push(FixtureBody {
        id: CUSTOM_FIXTURE_ID.to_string(),
        name: "Custom Fixture Block".to_string(),
        enabled: true,
        clearance_margin: ParamLength::from_mm(1.5),
        allowed_overcut: ParamLength::from_mm(0.0),
        kind: FixtureKind::ImportedModel {
            model_id: "fixture_model_cli".to_string(),
            offset_wcs: [
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(-10.0),
            ],
            rotate_deg: [0.0; 3],
        },
        color_rgba: None,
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
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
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

fn dispatch_project_parity<F>(world: &mut BddWorld, build: F) -> Result<CliParityOutcome, StepError>
where
    F: for<'a> FnOnce(
        &'a chip_project::ProjectDocument,
        Option<(&'a str, &'a [u8])>,
        &'a std::collections::BTreeMap<String, Vec<u8>>,
    ) -> CliParityAction<'a>,
{
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome =
        world
            .driver
            .cli_run_parity_action(build(&project, model_bytes, &world.model_files))?;
    world.mark_driver_exercised();
    Ok(outcome)
}

fn store_parity_outcome(world: &mut BddWorld, outcome: CliParityOutcome) -> Result<(), StepError> {
    match outcome {
        CliParityOutcome::ProjectSetup(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.project_setup = Some(cap);
        }
        CliParityOutcome::SetupCrud(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.setup_crud = Some(cap);
        }
        CliParityOutcome::OpKeepout(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.op_keepout = Some(cap);
        }
        CliParityOutcome::ToolsCrud(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.tools_crud = Some(cap);
        }
        CliParityOutcome::WorkholdingSamples(cap, maybe_proj) => {
            if let Some(p) = maybe_proj {
                world.install_project(p);
            }
            world.cli_full_parity.workholding_samples = Some(cap);
        }
        CliParityOutcome::VerifyGcode(cap) => {
            world.cli_full_parity.verify_gcode = Some(cap);
        }
        CliParityOutcome::ValidateSimMeasure(cap, report) => {
            if report.is_some() {
                world.cam_2d.validation_report = report;
            }
            world.cli_full_parity.validate_sim_measure = Some(cap);
        }
    }
    Ok(())
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_cli_swap_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::MachineSwap {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)?;
    world.cam_2d.expected_reload_check = Some(verify_machine_swap_reload_identical);
    Ok(())
}

fn when_cli_model_add(world: &mut BddWorld) -> Result<(), StepError> {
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
    let project_clone = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let owned_model = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.clone(), b.clone()));
    let model_bytes = owned_model
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let extra_files = world.model_files.clone();
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::ModelAdd {
            project: &project_clone,
            model_bytes,
            extra_model_files: &extra_files,
            secondary_step_bytes: secondary_step.as_bytes(),
        })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_model_remove(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ModelRemove {
            project,
            model_bytes,
            extra_model_files,
            model_id: SECONDARY_MODEL_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_setup_add_g55(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::SetupAddG55 {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_setup_set_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::SetupSetFixedBoxStock {
            project,
            model_bytes,
            extra_model_files,
            setup_id: SECONDARY_SETUP_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_setup_set_post(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::SetupSetPostLinuxcnc {
            project,
            model_bytes,
            extra_model_files,
            setup_id: SECONDARY_SETUP_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_setup_duplicate(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::SetupDuplicate {
            project,
            model_bytes,
            extra_model_files,
            setup_id: SECONDARY_SETUP_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_setup_remove(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::SetupRemove {
            project,
            model_bytes,
            extra_model_files,
            setup_id: SECONDARY_SETUP_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_op_select_face(world: &mut BddWorld) -> Result<(), StepError> {
    let face_id = resolve_pocket_face_id(world)?;
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::OpSelectFace {
            project,
            model_bytes,
            extra_model_files,
            face_id,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_op_suppress(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::OpSuppress {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_op_unsuppress(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::OpUnsuppress {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_op_duplicate(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::OpDuplicate {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_op_reorder_first(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::OpReorderSecondFirst {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_keepout_add(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::KeepoutAdd {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_keepout_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::KeepoutEdit {
            project,
            model_bytes,
            extra_model_files,
            keepout_id: SHARED_KEEPOUT_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_keepout_link(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::KeepoutLink {
            project,
            model_bytes,
            extra_model_files,
            keepout_id: SHARED_KEEPOUT_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_keepout_apply_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::KeepoutApplyToSetup {
            project,
            model_bytes,
            extra_model_files,
            keepout_id: SHARED_KEEPOUT_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_refuse_in_use(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsRefuseInUse {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_force_remove(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsForceRemove {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsEdit {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_duplicate(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsDuplicate {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_prune_unused(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsPruneUnused {
            project,
            model_bytes,
            extra_model_files,
            spare_tool_id: SPARE_TOOL_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_preset_add(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsPresetAdd {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_preset_delete(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsPresetDelete {
            project,
            model_bytes,
            extra_model_files,
            preset_id: CLI_PRESET_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_tools_sync_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ToolsSyncFromMachine {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_posts_list(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::PostsList)?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_posts_inspect_grbl(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::PostsInspectGrbl)?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_samples_generate(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::SamplesGenerate)?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_fixture_attach(world: &mut BddWorld) -> Result<(), StepError> {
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
    let project_clone = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let owned_model = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.clone(), b.clone()));
    let model_bytes = owned_model
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let extra_files = world.model_files.clone();
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::FixtureAttach {
            project: &project_clone,
            model_bytes,
            extra_model_files: &extra_files,
            fixture_step_bytes: fixture_step.as_bytes(),
        })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_fixture_remove(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::FixtureRemove {
            project,
            model_bytes,
            extra_model_files,
            fixture_id: CUSTOM_FIXTURE_ID,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_verify_gcode_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "valid_multipass")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeValidReportMesh { gcode: &gcode })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_verify_gcode_strict_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "rapid_crash")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeStrictCrash { gcode: &gcode })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_verify_gcode_inch_fallback(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "inch_fallback")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeInchFallback { gcode: &gcode })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_verify_gcode_abs_arc(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "abs_arc")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeAbsArc { gcode: &gcode })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_verify_gcode_strict_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = find_declared_gcode(world, "warning_only")?;
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::VerifyGcodeStrictWarning { gcode: &gcode })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_validate_generate(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::ValidateGenerate {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
}

fn when_cli_sim_benchmark(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
        CliParityAction::SimBenchmarkExport {
            project,
            model_bytes,
            extra_model_files,
        }
    })?;
    store_parity_outcome(world, outcome)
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
    store_parity_outcome(world, outcome)
}

// ── Then Step Handlers (strictly read-only, current-state) ───────────────────────────────────────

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

fn then_model_list_includes_secondary(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .project_setup
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.project_setup".to_string()))?;
    world.record_observation("model_added_listed", cap.model_added_and_listed.to_string());
    verify_cli_model_added(&cap)
}

fn then_model_list_excludes_secondary(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .project_setup
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.project_setup".to_string()))?;
    world.record_observation(
        "model_removed_cleanly",
        cap.model_removed_cleanly.to_string(),
    );
    verify_cli_model_removed(&cap)
}

fn then_setup_added_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    world.record_observation("added_setup_id", cap.added_setup_id.clone());
    verify_cli_setup_added_present(&cap)
}

fn then_setup_uses_g55(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    verify_cli_setup_uses_g55(&cap)
}

fn then_setup_fixed_box_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    verify_cli_setup_fixed_box(&cap)
}

fn then_setup_post_linuxcnc(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    verify_cli_setup_post_linuxcnc(&cap)
}

fn then_setup_duplicated_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    world.record_observation("duplicated_setup_id", cap.duplicated_setup_id.clone());
    verify_cli_setup_duplicated(&cap)
}

fn then_setup_removed_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .setup_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.setup_crud".to_string()))?;
    verify_cli_setup_removed(&cap)
}

fn then_op_has_bound_selections(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_op_bound_selections(&cap)
}

fn then_op_is_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_op_suppressed(&cap)
}

fn then_op_is_active(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_op_active(&cap)
}

fn then_op_duplicated_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_op_duplicated(&cap)
}

fn then_op_reordered_first(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_op_reordered_first(&cap)
}

fn then_keepout_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    world.record_observation("keepout_id", cap.keepout_id.clone());
    verify_cli_keepout_present(&cap)
}

fn then_keepout_edited(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_keepout_edited(&cap)
}

fn then_keepout_linked(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_keepout_linked(&cap)
}

fn then_keepout_avoid_all_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_cli_keepout_avoid_all(&cap)
}

fn then_tools_remove_exits_nonzero(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_tools_remove_exits_nonzero(&cap)
}

fn then_in_use_cutter_retained(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_in_use_cutter_retained(&cap)
}

fn then_cutter_absent_after_force_remove(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_cutter_absent_after_force_remove(&cap)
}

fn then_op_tool_reference_cleared(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_op_tool_reference_cleared(&cap)
}

fn then_tools_edited_persists(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_tools_edited(&cap)
}

fn then_tools_duplicated_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_tools_duplicated(&cap)
}

fn then_unused_spare_cutter_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    world.record_observation("unused_pruned_count", cap.unused_pruned_count.to_string());
    verify_cli_unused_spare_pruned(&cap)
}

fn then_preset_added_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_preset_added(&cap)
}

fn then_preset_deleted_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_preset_deleted(&cap)
}

fn then_tools_synced_from_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_cli_tools_synced(&cap)
}

fn then_posts_list_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    world.record_observation("post_catalog_count", cap.post_catalog_count.to_string());
    verify_cli_posts_list(&cap)
}

fn then_posts_inspect_grbl_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    verify_cli_posts_inspect_grbl(&cap)
}

fn then_sample_step_has_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    world.record_observation("sample_step_faces", cap.sample_step_face_count.to_string());
    verify_cli_sample_step_faces(&cap)
}

fn then_sample_step_has_positive_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    verify_cli_sample_step_bounds(&cap)
}

fn then_fixture_attached_listed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    world.record_observation("custom_fixture_id", cap.custom_fixture_id.clone());
    verify_cli_fixture_attached(&cap)
}

fn then_fixture_removed_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    verify_cli_fixture_removed(&cap)
}

fn then_verify_gcode_exits_zero(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    if !cap.valid_exit_zero {
        return Err(StepError::Assertion(
            "expected verify-gcode to exit 0".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_gcode_passing_report(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    if !cap.valid_report_written
        || !cap.valid_report_passed
        || !cap.tool_library_resolved
        || !cap.target_comparison_ran
    {
        return Err(StepError::Assertion(format!(
            "verify-gcode passing report check failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_gcode_stock_stl(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation(
        "verify_gcode_stl_tris",
        cap.stock_stl_triangle_count.to_string(),
    );
    if !cap.stock_stl_exported || cap.stock_stl_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "verify-gcode stock STL invalid: exported={}, tris={}",
            cap.stock_stl_exported, cap.stock_stl_triangle_count
        )));
    }
    Ok(())
}

fn then_verify_gcode_exits_nonzero(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    if !cap.strict_crash_exit_nonzero && !cap.strict_warning_exit_nonzero {
        return Err(StepError::Assertion(
            "expected strict verify-gcode to exit non-zero".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_gcode_critical_crash(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_verify_gcode_strict_warning_diag(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    world.record_observation("strict_warning_count", cap.strict_warning_count.to_string());
    if !cap.strict_warning_mode_active || cap.strict_warning_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected strict mode active with >= 1 warning, got strict={}, warnings={}",
            cap.strict_warning_mode_active, cap.strict_warning_count
        )));
    }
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

fn then_sim_benchmark_passed_timing(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .validate_sim_measure
        .clone()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.validate_sim_measure".to_string())
        })?;
    if !cap.sim_benchmark_passed || !cap.sim_benchmark_has_timing {
        return Err(StepError::Assertion(format!(
            "simulation benchmark did not pass with timing output: passed={}, timing={}",
            cap.sim_benchmark_passed, cap.sim_benchmark_has_timing
        )));
    }
    Ok(())
}

fn then_sim_benchmark_stock_stl(world: &mut BddWorld) -> Result<(), StepError> {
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
