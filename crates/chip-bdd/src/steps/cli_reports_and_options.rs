//! Step bindings and pure read-only verifiers for CLI human-readable terminal reports,
//! tool preset CRUD/faults, operation suppression/edit flags, `inspect --expand`, specialty
//! cutter creation, `machines edit`/`posts edit` `--from-file`, workholding geometry flags,
//! keep-out clear/unlink, and sketch authoring options.

use chip_cam::{FixtureBody, SharedAvoidRegion};
use chip_math::ParamLength;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CuttingPreset, SurfaceSpeedPresetSpec};

use crate::{
    driver::cli_mcp_authoring_types::{
        CliHumanReportTarget, CliInspectExpandObs, CliKeepoutFlagObs, CliMachineEditObs,
        CliOpEditFlagsObs, CliOpSuppressedObs, CliPostEditObs, CliPresetFaultObs,
        CliPresetMutationObs, CliSetupWcsEditObs, CliSketchOptionObs, CliSpecialtyCutterObs,
        CliSpecialtyEditObs, CliTerminalReportObs, CliWorkholdingFlagObs, SurfaceProjectEnv,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        CliHumanOpCamReportCmd, CliHumanProfileReportCmd, CliHumanProjectReportCmd,
        CliHumanSetupSketchReportCmd, CliHumanToolReportCmd, CliInspectExpandMode,
        CliInvalidPresetFault, CliMeasureDisplayUnit, CliOpEditFlagKind, CliPresetLibraryScope,
        CliSketchCreationOption, CliSpecialtyCutterKind, CliSpecialtyEditKind,
        CliWorkholdingFlagOption,
    },
    world::BddWorld,
};

const CLI_REMOVABLE_PRESET_ID: &str = "bdd_removable_preset";

/// Pure-data per-scenario state slot on [`BddWorld`] for CLI reports, presets, and flags.
#[derive(Debug, Clone, Default)]
pub struct CliReportsAndOptionsState {
    pub terminal_report: Option<CliTerminalReportObs>,
    pub preset_mutation: Option<CliPresetMutationObs>,
    pub preset_fault: Option<CliPresetFaultObs>,
    pub op_suppressed: Option<CliOpSuppressedObs>,
    pub op_edit_flags: Option<CliOpEditFlagsObs>,
    pub inspect_expand: Option<CliInspectExpandObs>,
    pub specialty_cutter: Option<CliSpecialtyCutterObs>,
    pub machine_edit: Option<CliMachineEditObs>,
    pub post_edit: Option<CliPostEditObs>,
    pub workholding_flag: Option<CliWorkholdingFlagObs>,
    pub keepout_flag: Option<CliKeepoutFlagObs>,
    pub sketch_option: Option<CliSketchOptionObs>,
    pub specialty_edit: Option<CliSpecialtyEditObs>,
    pub setup_wcs_edit: Option<CliSetupWcsEditObs>,
}

/// Registers all CLI human terminal report, tool preset, op control, and flag option steps.
pub fn register(reg: &mut StepRegistry) {
    // ── Given ────────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "a sample sketch, vise fixture, and shared keep-out exist in the project",
        given_sketch_vise_and_keepout,
    );
    reg.given_param(
        "a custom tool exists in the {scope:CliPresetLibraryScope} tool library for CLI preset commands",
        given_custom_tool_for_preset_scope,
    );
    reg.given_param(
        "a custom tool with a removable cutting preset exists in the {scope:CliPresetLibraryScope} tool library",
        given_custom_tool_with_removable_preset,
    );
    reg.given(
        "the primary operation is marked suppressed in the project",
        given_primary_op_suppressed,
    );
    reg.given(
        "a custom machine profile cloned in an isolated CLI config directory",
        |_w| Ok(()),
    );
    reg.given(
        "a custom post profile cloned in an isolated CLI config directory",
        |_w| Ok(()),
    );
    reg.given(
        "a shared keep-out region linked to the primary operation",
        given_shared_keepout_linked_to_primary_op,
    );

    // ── When ─────────────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I run human-readable project report command {cmd:CliHumanProjectReportCmd}",
        |world, cmd| run_human_report(world, CliHumanReportTarget::Project(cmd)),
    );
    reg.when_param(
        "I run human-readable profile report command {cmd:CliHumanProfileReportCmd}",
        |world, cmd| run_human_report(world, CliHumanReportTarget::Profile(cmd)),
    );
    reg.when_param(
        "I run human-readable tool report command {cmd:CliHumanToolReportCmd}",
        |world, cmd| run_human_report(world, CliHumanReportTarget::Tool(cmd)),
    );
    reg.when_param(
        "I run human-readable setup or sketch report command {cmd:CliHumanSetupSketchReportCmd}",
        |world, cmd| run_human_report(world, CliHumanReportTarget::SetupSketch(cmd)),
    );
    reg.when_param(
        "I run human-readable operation or CAM report command {cmd:CliHumanOpCamReportCmd}",
        |world, cmd| run_human_report(world, CliHumanReportTarget::OpCam(cmd)),
    );
    reg.when_param(
        "I run human-readable measure in {unit:CliMeasureDisplayUnit} display units",
        |world, unit| run_human_report(world, CliHumanReportTarget::MeasureUnit(unit)),
    );
    reg.when_param(
        "I add a cutting preset in the {scope:CliPresetLibraryScope} tool library via CLI",
        |world, scope| {
            let obs = with_surface_env(world, |drv, env| drv.cli_run_preset_add(env, scope))?;
            world.cli_reports_and_options.preset_mutation = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I delete the removable cutting preset from the {scope:CliPresetLibraryScope} tool library via CLI",
        |world, scope| {
            let obs = with_surface_env(world, |drv, env| drv.cli_run_preset_delete(env, scope))?;
            world.cli_reports_and_options.preset_mutation = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I run CLI tools preset command with fault {fault:CliInvalidPresetFault}",
        |world, fault| {
            let obs = with_surface_env(world, |drv, env| drv.cli_probe_invalid_preset(env, fault))?;
            world.cli_reports_and_options.preset_fault = Some(obs);
            Ok(())
        },
    );
    reg.when("I suppress the operation via CLI", |world| {
        let obs = with_surface_env(world, |drv, env| drv.cli_set_op_suppressed(env, true))?;
        world.cli_reports_and_options.op_suppressed = Some(obs);
        Ok(())
    });
    reg.when("I unsuppress the operation via CLI", |world| {
        let obs = with_surface_env(world, |drv, env| drv.cli_set_op_suppressed(env, false))?;
        world.cli_reports_and_options.op_suppressed = Some(obs);
        Ok(())
    });
    reg.when_param(
        "I edit the operation via CLI using flag group {flag_group:CliOpEditFlagKind}",
        |world, flag_group| {
            let obs = with_surface_env(world, |drv, env| {
                drv.cli_edit_op_flag_group(env, flag_group)
            })?;
            world.cli_reports_and_options.op_edit_flags = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I run CLI inspect with topology expansion mode {mode:CliInspectExpandMode}",
        |world, mode| {
            let obs = with_surface_env(world, |drv, env| drv.cli_inspect_expand_mode(env, mode))?;
            world.cli_reports_and_options.inspect_expand = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I add a specialty {cutter:CliSpecialtyCutterKind} cutter to the project via CLI",
        |world, cutter| {
            let obs =
                with_surface_env(world, |drv, env| drv.cli_add_specialty_cutter(env, cutter))?;
            world.cli_reports_and_options.specialty_cutter = Some(obs);
            Ok(())
        },
    );
    reg.when_template(
        "I edit the custom machine via CLI from file with max RPM {rpm:VarInt}",
        |world, args| {
            let obs = world
                .driver
                .cli_edit_machine_from_file(args.var_int("rpm")? as f64)?;
            world.mark_driver_exercised();
            world.cli_reports_and_options.machine_edit = Some(obs);
            Ok(())
        },
    );
    reg.when_template(
        "I edit the custom post via CLI from file with expanded drill cycles and max line length {limit:VarInt}",
        |world, args| {
            let obs = world
                .driver
                .cli_edit_post_from_file(args.var_int("limit")? as usize)?;
            world.mark_driver_exercised();
            world.cli_reports_and_options.post_edit = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I run CLI workholding command with option {option:CliWorkholdingFlagOption}",
        |world, option| {
            let obs = with_surface_env(world, |drv, env| {
                drv.cli_run_workholding_flag_option(env, option)
            })?;
            world.cli_reports_and_options.workholding_flag = Some(obs);
            Ok(())
        },
    );
    reg.when("I clear the shared keep-out geometry via CLI", |world| {
        let obs = with_surface_env(world, |drv, env| drv.cli_clear_keepout_geometry(env))?;
        world.cli_reports_and_options.keepout_flag = Some(obs);
        Ok(())
    });
    reg.when(
        "I unlink the shared keep-out across the setup via CLI",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.cli_unlink_keepout_setup(env))?;
            world.cli_reports_and_options.keepout_flag = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I author CLI sketch option {option:CliSketchCreationOption} on the project",
        |world, option| {
            let obs =
                with_surface_env(world, |drv, env| drv.cli_author_sketch_option(env, option))?;
            world.cli_reports_and_options.sketch_option = Some(obs);
            Ok(())
        },
    );
    reg.when_param(
        "I edit specialty {cutter:CliSpecialtyEditKind} cutter geometry flags via CLI",
        |world, cutter| {
            let obs =
                with_surface_env(world, |drv, env| drv.cli_edit_specialty_cutter(env, cutter))?;
            world.cli_reports_and_options.specialty_edit = Some(obs);
            Ok(())
        },
    );
    reg.when(
        "I configure setup WCS origin and clocking flags via CLI",
        |world| {
            let obs = with_surface_env(world, |drv, env| drv.cli_configure_setup_wcs_flags(env))?;
            world.cli_reports_and_options.setup_wcs_edit = Some(obs);
            Ok(())
        },
    );

    // ── Then ─────────────────────────────────────────────────────────────────────────────────────
    reg.then_param(
        "the project report output for {cmd:CliHumanProjectReportCmd} exits zero with non-JSON summary fields",
        |world, cmd| {
            let obs = require_state!(world.cli_reports_and_options.terminal_report.as_ref());
            verify_cli_project_human_report(obs, cmd)
        },
    );
    reg.then_param(
        "the profile report output for {cmd:CliHumanProfileReportCmd} exits zero with non-JSON profile fields",
        |world, cmd| {
            let obs = require_state!(world.cli_reports_and_options.terminal_report.as_ref());
            verify_cli_profile_human_report(obs, cmd)
        },
    );
    reg.then_param(
        "the tool report output for {cmd:CliHumanToolReportCmd} exits zero with non-JSON tooling fields",
        |world, cmd| {
            let obs = require_state!(world.cli_reports_and_options.terminal_report.as_ref());
            verify_cli_tool_human_report(obs, cmd)
        },
    );
    reg.then_param(
        "the setup or sketch report output for {cmd:CliHumanSetupSketchReportCmd} exits zero with non-JSON fields",
        |world, cmd| {
            let obs = require_state!(world.cli_reports_and_options.terminal_report.as_ref());
            verify_cli_setup_sketch_human_report(obs, cmd)
        },
    );
    reg.then_param(
        "the operation or CAM report output for {cmd:CliHumanOpCamReportCmd} exits zero with non-JSON CAM fields",
        |world, cmd| {
            let obs = require_state!(world.cli_reports_and_options.terminal_report.as_ref());
            verify_cli_op_cam_human_report(obs, cmd)
        },
    );
    reg.then_param(
        "the human-readable measure report exits zero and displays values in {unit:CliMeasureDisplayUnit} units",
        |world, unit| {
            let obs = require_state!(world.cli_reports_and_options.terminal_report.as_ref());
            verify_cli_measure_unit_report(obs, unit)
        },
    );
    reg.then_param(
        "the {scope:CliPresetLibraryScope} tool library contains the newly added cutting preset",
        |world, scope| {
            let obs = require_state!(world.cli_reports_and_options.preset_mutation.as_ref());
            verify_cli_preset_added(obs, scope)
        },
    );
    reg.then_param(
        "the {scope:CliPresetLibraryScope} tool library no longer contains the deleted cutting preset",
        |world, scope| {
            let obs = require_state!(world.cli_reports_and_options.preset_mutation.as_ref());
            verify_cli_preset_deleted(obs, scope)
        },
    );
    reg.then_param(
        "the CLI tools preset command exits non-zero reporting fault {fault:CliInvalidPresetFault}",
        |world, fault| {
            let obs = require_state!(world.cli_reports_and_options.preset_fault.as_ref());
            verify_cli_preset_fault(obs, fault)
        },
    );
    reg.then(
        "reloading the project shows the operation is suppressed",
        then_slot!(cli_reports_and_options.op_suppressed => verify_cli_op_suppressed),
    );
    reg.then(
        "reloading the project shows the operation is unsuppressed",
        then_slot!(cli_reports_and_options.op_suppressed => verify_cli_op_unsuppressed),
    );
    reg.then_param(
        "reloading the project confirms operation flag group {flag_group:CliOpEditFlagKind} persisted",
        |world, flag_group| {
            let obs = require_state!(world.cli_reports_and_options.op_edit_flags.as_ref());
            verify_cli_op_edit_flags(obs, flag_group)
        },
    );
    reg.then_param(
        "CLI inspect reports topology expansion results for mode {mode:CliInspectExpandMode}",
        |world, mode| {
            let obs = require_state!(world.cli_reports_and_options.inspect_expand.as_ref());
            verify_cli_inspect_expand(obs, mode)
        },
    );
    reg.then_param(
        "reloading the project contains the specialty {cutter:CliSpecialtyCutterKind} cutter with positive diameter",
        |world, cutter| {
            let obs = require_state!(world.cli_reports_and_options.specialty_cutter.as_ref());
            verify_cli_specialty_cutter(obs, cutter)
        },
    );
    reg.then_template(
        "inspecting the custom machine reports max RPM {rpm:VarInt} and updated kinematic limits",
        |world, args| {
            let obs = require_state!(world.cli_reports_and_options.machine_edit.as_ref());
            verify_cli_machine_edit(obs, args.var_int("rpm")? as f64)
        },
    );
    reg.then_template(
        "inspecting the custom post reports expanded drill cycles enabled and max line length {limit:VarInt}",
        |world, args| {
            let obs = require_state!(world.cli_reports_and_options.post_edit.as_ref());
            verify_cli_post_edit(obs, args.var_int("limit")? as usize)
        },
    );
    reg.then_param(
        "reloading the project confirms workholding option {option:CliWorkholdingFlagOption} took effect",
        |world, option| {
            let obs = require_state!(world.cli_reports_and_options.workholding_flag.as_ref());
            verify_cli_workholding_flag(obs, option)
        },
    );
    reg.then(
        "reloading the project shows 0 selections and 0 fixtures on the shared keep-out",
        then_slot!(cli_reports_and_options.keepout_flag => verify_cli_keepout_cleared),
    );
    reg.then(
        "reloading the project shows 0 shared keep-out links on the primary operation",
        then_slot!(cli_reports_and_options.keepout_flag => verify_cli_keepout_unlinked),
    );
    reg.then_param(
        "reloading the project confirms CLI sketch option {option:CliSketchCreationOption} persisted",
        |world, option| {
            let obs = require_state!(world.cli_reports_and_options.sketch_option.as_ref());
            verify_cli_sketch_option(obs, option)
        },
    );
    reg.then_param(
        "reloading the project confirms updated CLI geometry on the {cutter:CliSpecialtyEditKind} cutter",
        |world, cutter| {
            let obs = require_state!(world.cli_reports_and_options.specialty_edit.as_ref());
            verify_cli_specialty_edit(obs, cutter)
        },
    );
    reg.then(
        "reloading the project confirms the CLI WCS slot, flip-z, and clocking persisted",
        then_slot!(cli_reports_and_options.setup_wcs_edit => verify_cli_setup_wcs_edit),
    );
}

// ── Given Helpers ────────────────────────────────────────────────────────────────────────────────

fn given_sketch_vise_and_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let setup_id = proj
        .setups
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| "setup_1".to_string());
    let mut sk = SketchLayer::new("sk_report", "Report Sketch", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_report".to_string(),
        name: "Pocket Outline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(30.0),
            height: ParamLength::from_mm(20.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    proj.sketches.push(sk);

    let vise_id = "vise_report".to_string();
    proj.setups[0]
        .fixtures
        .push(FixtureBody::default_vise(vise_id.clone(), "Shop Vise"));
    proj.avoid_regions.push(SharedAvoidRegion {
        id: "ko_report".to_string(),
        name: "Vise Keep-Out".to_string(),
        suppressed: false,
        selections: vec![crate::steps::common::sketch_layer_all("sk_report")],
        fixture_ids: vec![vise_id],
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.5)),
    });
    Ok(())
}

fn given_custom_tool_for_preset_scope(
    world: &mut BddWorld,
    scope: CliPresetLibraryScope,
) -> Result<(), StepError> {
    if scope == CliPresetLibraryScope::Project {
        let mut proj = world.edit_project_doc()?;
        if proj.tools.is_empty() {
            proj.tools
                .push(crate::builders::tools::flat_endmill("t_preset_1", 1, 6.0).build());
        }
    }
    Ok(())
}

fn given_custom_tool_with_removable_preset(
    world: &mut BddWorld,
    scope: CliPresetLibraryScope,
) -> Result<(), StepError> {
    if scope == CliPresetLibraryScope::Project {
        let mut proj = world.edit_project_doc()?;
        if proj.tools.is_empty() {
            proj.tools
                .push(crate::builders::tools::flat_endmill("t_preset_1", 1, 6.0).build());
        }
        let tool = &mut proj.tools[0];
        let dia = tool.geometry.cutting_diameter_mm();
        let flutes = tool.geometry.flutes();
        tool.presets.push(
            CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: CLI_REMOVABLE_PRESET_ID,
                name: "Removable CLI Preset",
                material: "Aluminum 6061-T6",
                diameter_mm: dia,
                flutes,
                surface_speed_m_min: 180.0,
                chipload_mm_tooth: 0.03,
                default_stepdown_mm: 2.0,
                default_stepover_mm: dia * 0.4,
                coolant_override: None,
            })
            .with_material_id("aluminum-6061-t6"),
        );
    }
    Ok(())
}

fn given_primary_op_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let op = proj
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("primary operation".into()))?;
    op.suppressed = true;
    Ok(())
}

fn given_shared_keepout_linked_to_primary_op(world: &mut BddWorld) -> Result<(), StepError> {
    let mut proj = world.edit_project_doc()?;
    let ko_id = "ko_linked_setup".to_string();
    proj.avoid_regions.push(SharedAvoidRegion {
        id: ko_id.clone(),
        name: "Linked Keep-Out".to_string(),
        suppressed: false,
        selections: Vec::new(),
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: None,
    });
    let op = proj
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("primary operation".into()))?;
    op.avoid.shared_region_ids.push(ko_id);
    Ok(())
}

// ── When Helpers ─────────────────────────────────────────────────────────────────────────────────

fn with_surface_env<T>(
    world: &mut BddWorld,
    f: impl FnOnce(&mut dyn crate::driver::BddDriver, &SurfaceProjectEnv<'_>) -> Result<T, StepError>,
) -> Result<T, StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let env = SurfaceProjectEnv {
        project: &project,
        model_bytes,
        extra_model_files: &world.model_files,
    };
    let out = f(world.driver.as_mut(), &env)?;
    world.mark_driver_exercised();
    Ok(out)
}

fn run_human_report(world: &mut BddWorld, target: CliHumanReportTarget) -> Result<(), StepError> {
    let obs = with_surface_env(world, |drv, env| {
        drv.cli_run_human_terminal_report(env, target)
    })?;
    world.cli_reports_and_options.terminal_report = Some(obs);
    Ok(())
}

// ── Pure Read-Only Verifiers (public for negative tests) ─────────────────────────────────────────

fn assert_non_json_exit_zero(obs: &CliTerminalReportObs) -> Result<(), StepError> {
    ensure_step!(
        obs.exit_code == 0,
        "CLI report '{}' exited with status {}: {}",
        obs.command_label,
        obs.exit_code,
        obs.stderr
    );
    let trimmed = obs.stdout.trim();
    ensure_step!(
        !trimmed.is_empty(),
        "CLI report '{}' produced empty stdout",
        obs.command_label
    );
    ensure_step!(
        !(trimmed.starts_with('{') && trimmed.ends_with('}'))
            && !(trimmed.starts_with('[') && trimmed.ends_with(']')),
        "CLI report '{}' emitted JSON instead of human-readable text: {trimmed}",
        obs.command_label
    );
    Ok(())
}

pub fn verify_cli_project_human_report(
    obs: &CliTerminalReportObs,
    cmd: CliHumanProjectReportCmd,
) -> Result<(), StepError> {
    assert_non_json_exit_zero(obs)?;
    let lower = obs.stdout.to_ascii_lowercase();
    let matched = match cmd {
        CliHumanProjectReportCmd::ProjectInfo => {
            lower.contains("project") && (lower.contains("setup") || lower.contains("schema"))
        }
        CliHumanProjectReportCmd::ModelList => lower.contains("model") || lower.contains("part"),
        CliHumanProjectReportCmd::ModelReload => {
            lower.contains("reload") || lower.contains("rebound") || lower.contains("unchanged")
        }
        CliHumanProjectReportCmd::BundlePack => {
            lower.contains("pack") || lower.contains("bundle") || lower.contains(".chipz")
        }
        CliHumanProjectReportCmd::BundleUnpack => {
            lower.contains("unpack") || lower.contains("extract") || lower.contains("project")
        }
        CliHumanProjectReportCmd::ModelTransform | CliHumanProjectReportCmd::SetupPoseTransform => {
            lower.contains("transform") || lower.contains("bounds") || lower.contains("mm")
        }
    };
    ensure_step!(
        matched,
        "project report '{}' missing expected summary fields:\n{}",
        cmd.as_str(),
        obs.stdout
    );
    Ok(())
}

pub fn verify_cli_profile_human_report(
    obs: &CliTerminalReportObs,
    cmd: CliHumanProfileReportCmd,
) -> Result<(), StepError> {
    assert_non_json_exit_zero(obs)?;
    let lower = obs.stdout.to_ascii_lowercase();
    let matched = match cmd {
        CliHumanProfileReportCmd::MachinesList => {
            lower.contains("generic") && lower.contains("travel")
        }
        CliHumanProfileReportCmd::MachinesInspect => {
            lower.contains("generic") && (lower.contains("spindle") || lower.contains("rpm"))
        }
        CliHumanProfileReportCmd::PostsList => lower.contains("grbl") && lower.contains("linuxcnc"),
        CliHumanProfileReportCmd::PostsInspect => {
            lower.contains("grbl") && (lower.contains("arc") || lower.contains("units"))
        }
    };
    ensure_step!(
        matched,
        "profile report '{}' missing expected fields:\n{}",
        cmd.as_str(),
        obs.stdout
    );
    Ok(())
}

pub fn verify_cli_tool_human_report(
    obs: &CliTerminalReportObs,
    cmd: CliHumanToolReportCmd,
) -> Result<(), StepError> {
    assert_non_json_exit_zero(obs)?;
    let lower = obs.stdout.to_ascii_lowercase();
    let matched = match cmd {
        CliHumanToolReportCmd::List => lower.contains("tool") || lower.contains("mm"),
        CliHumanToolReportCmd::Inspect => {
            lower.contains("diameter") || lower.contains("flute") || lower.contains("profile")
        }
        CliHumanToolReportCmd::Calc => {
            lower.contains("rpm") && (lower.contains("feed") || lower.contains("thinning"))
        }
        CliHumanToolReportCmd::Match => {
            lower.contains("material") || lower.contains("preset") || lower.contains("rpm")
        }
        CliHumanToolReportCmd::Add => {
            lower.contains("added") || lower.contains("shop 8mm") || lower.contains("tool")
        }
        CliHumanToolReportCmd::Remove => {
            lower.contains("removed") || lower.contains("deleted") || lower.contains("tool")
        }
    };
    ensure_step!(
        matched,
        "tool report '{}' missing expected tooling fields:\n{}",
        cmd.as_str(),
        obs.stdout
    );
    Ok(())
}

pub fn verify_cli_setup_sketch_human_report(
    obs: &CliTerminalReportObs,
    cmd: CliHumanSetupSketchReportCmd,
) -> Result<(), StepError> {
    assert_non_json_exit_zero(obs)?;
    let lower = obs.stdout.to_ascii_lowercase();
    let matched = match cmd {
        CliHumanSetupSketchReportCmd::SetupList => lower.contains("setup") || lower.contains("g54"),
        CliHumanSetupSketchReportCmd::WorkholdingList => {
            lower.contains("vise") || lower.contains("fixture")
        }
        CliHumanSetupSketchReportCmd::KeepoutList => {
            lower.contains("keep") || lower.contains("ko_report") || lower.contains("avoid")
        }
        CliHumanSetupSketchReportCmd::SketchList => {
            lower.contains("sketch") || lower.contains("sk_report")
        }
        CliHumanSetupSketchReportCmd::SketchInspect => {
            lower.contains("sk_report") && (lower.contains("region") || lower.contains("entity"))
        }
        CliHumanSetupSketchReportCmd::SketchExtract => {
            lower.contains("feature") || lower.contains("aligned") || lower.contains("sk_report")
        }
    };
    ensure_step!(
        matched,
        "setup/sketch report '{}' missing expected fields:\n{}",
        cmd.as_str(),
        obs.stdout
    );
    Ok(())
}

pub fn verify_cli_op_cam_human_report(
    obs: &CliTerminalReportObs,
    cmd: CliHumanOpCamReportCmd,
) -> Result<(), StepError> {
    assert_non_json_exit_zero(obs)?;
    let lower = obs.stdout.to_ascii_lowercase();
    let matched = match cmd {
        CliHumanOpCamReportCmd::OpList => lower.contains("facing") || lower.contains("op"),
        CliHumanOpCamReportCmd::OpInspectToolpath => {
            lower.contains("toolpath inspection") && lower.contains("segments")
        }
        CliHumanOpCamReportCmd::Reach => lower.contains("reach") || lower.contains("diameter"),
        CliHumanOpCamReportCmd::AdvisorCheck => {
            lower.contains("advisor") || lower.contains("finding") || lower.contains("machine")
        }
        CliHumanOpCamReportCmd::Build => {
            lower.contains("wrote") || lower.contains("build") || lower.contains("g-code")
        }
        CliHumanOpCamReportCmd::MeasureClearances => {
            lower.contains("clearance") || lower.contains("margin") || lower.contains("stock")
        }
        CliHumanOpCamReportCmd::MeasureStockCaliper => {
            lower.contains("caliper") || lower.contains("ray") || lower.contains("stock")
        }
        CliHumanOpCamReportCmd::MeasureSketchPair => {
            lower.contains("20.0") || lower.contains("distance") || lower.contains("mm")
        }
    };
    ensure_step!(
        matched,
        "operation/CAM report '{}' missing expected CAM fields:\n{}",
        cmd.as_str(),
        obs.stdout
    );
    Ok(())
}

pub fn verify_cli_measure_unit_report(
    obs: &CliTerminalReportObs,
    unit: CliMeasureDisplayUnit,
) -> Result<(), StepError> {
    assert_non_json_exit_zero(obs)?;
    ensure_step!(
        obs.unit == Some(unit),
        "measure unit mismatch: expected {:?}, got {:?}",
        unit,
        obs.unit
    );
    let expected_suffix = match unit {
        CliMeasureDisplayUnit::Mm => "mm",
        CliMeasureDisplayUnit::Inch => "in",
    };
    ensure_step!(
        obs.stdout.contains(expected_suffix),
        "measure report missing '{expected_suffix}' unit token:\n{}",
        obs.stdout
    );
    Ok(())
}

define_multi_verifiers! {
    pub fn verify_cli_preset_added(obs: &CliPresetMutationObs, scope: CliPresetLibraryScope) {
        obs.scope == scope => "preset scope mismatch: expected {:?}, got {:?}", scope, obs.scope;
        obs.exit_code == 0 => "tools preset add exited with {}", obs.exit_code;
        !obs.stdout.trim().is_empty() => "tools preset add printed empty stdout";
        obs.present_after => "added preset '{}' missing in {:?} library after reload", obs.preset_id, scope;
    }

    pub fn verify_cli_preset_deleted(obs: &CliPresetMutationObs, scope: CliPresetLibraryScope) {
        obs.scope == scope => "preset scope mismatch: expected {:?}, got {:?}", scope, obs.scope;
        obs.exit_code == 0 => "tools preset delete exited with {}", obs.exit_code;
        !obs.stdout.trim().is_empty() => "tools preset delete printed empty stdout";
        !obs.present_after => "deleted preset '{}' still present in {:?} library after reload", obs.preset_id, scope;
    }

    pub fn verify_cli_op_suppressed(obs: &CliOpSuppressedObs) {
        obs.exit_code == 0 => "op suppress exited with {}", obs.exit_code;
        obs.persisted_suppressed => "operation was not persisted as suppressed";
        obs.stdout.to_ascii_lowercase().contains("suppressed") => "op suppress stdout missing confirmation: {}", obs.stdout;
    }

    pub fn verify_cli_op_unsuppressed(obs: &CliOpSuppressedObs) {
        obs.exit_code == 0 => "op unsuppress exited with {}", obs.exit_code;
        !obs.persisted_suppressed => "operation remained suppressed after unsuppress";
        obs.stdout.to_ascii_lowercase().contains("unsuppressed") => "op unsuppress stdout missing confirmation: {}", obs.stdout;
    }

    pub fn verify_cli_inspect_expand(obs: &CliInspectExpandObs, mode: CliInspectExpandMode) {
        obs.mode == mode => "expand mode mismatch: expected {:?}, got {:?}", mode, obs.mode;
        obs.exit_code == 0 => "inspect --expand exited with {}", obs.exit_code;
        obs.has_topology_expansion => "inspect --expand missing topology_expansion JSON";
        obs.expand_mode_slug == mode.as_str().replace('-', "_") => "expand_mode mismatch: got '{}'", obs.expand_mode_slug;
        !obs.stdout.trim().is_empty() => "inspect --expand human stdout empty";
    }

    pub fn verify_cli_specialty_cutter(obs: &CliSpecialtyCutterObs, cutter: CliSpecialtyCutterKind) {
        obs.cutter == cutter => "cutter kind mismatch: expected {:?}, got {:?}", cutter, obs.cutter;
        obs.exit_code == 0 => "tools add specialty cutter exited with {}", obs.exit_code;
        obs.geometry_kind_matches => "reloaded tool '{}' geometry did not match {:?}", obs.added_tool_id, cutter;
        obs.cutting_diameter_mm.is_finite() && obs.cutting_diameter_mm > 0.0 => "cutter diameter must be positive, got {}", obs.cutting_diameter_mm;
    }

    pub fn verify_cli_machine_edit(obs: &CliMachineEditObs, expected_rpm: f64) {
        obs.exit_code == 0 => "machines edit exited with {}", obs.exit_code;
        (obs.observed_max_rpm - expected_rpm).abs() <= 1.0 => "machine max_rpm mismatch: expected {}, got {}", expected_rpm, obs.observed_max_rpm;
        (obs.observed_travel_x_mm - 340.0).abs() <= 0.1 => "machine travel_x mismatch: got {}", obs.observed_travel_x_mm;
        (obs.observed_accel_mm_s2 - 650.0).abs() <= 0.1 => "machine accel mismatch: got {}", obs.observed_accel_mm_s2;
    }

    pub fn verify_cli_post_edit(obs: &CliPostEditObs, expected_limit: usize) {
        obs.exit_code == 0 => "posts edit exited with {}", obs.exit_code;
        obs.expand_drill_cycles => "posts edit did not enable expand_drill_cycles";
        obs.observed_max_line_length == Some(expected_limit) => "posts edit max_line_length mismatch: expected Some({}), got {:?}", expected_limit, obs.observed_max_line_length;
    }

    pub fn verify_cli_keepout_cleared(obs: &CliKeepoutFlagObs) {
        obs.exit_code == 0 => "keepout edit --clear-geometry exited with {}", obs.exit_code;
        obs.selection_count == 0 => "expected 0 selections after --clear-geometry, got {}", obs.selection_count;
        obs.fixture_id_count == 0 => "expected 0 fixture_ids after --clear-geometry, got {}", obs.fixture_id_count;
    }

    pub fn verify_cli_keepout_unlinked(obs: &CliKeepoutFlagObs) {
        obs.exit_code == 0 => "keepout apply-to-setup --unlink exited with {}", obs.exit_code;
        obs.linked_keepout_count == 0 => "expected 0 linked keepouts after --unlink, got {}", obs.linked_keepout_count;
    }
}

pub fn verify_cli_preset_fault(
    obs: &CliPresetFaultObs,
    fault: CliInvalidPresetFault,
) -> Result<(), StepError> {
    ensure_step!(
        obs.fault == fault,
        "preset fault mismatch: expected {:?}, got {:?}",
        fault,
        obs.fault
    );
    ensure_step!(
        obs.exit_code != 0,
        "expected non-zero exit code for preset fault {:?}, got 0",
        fault
    );
    let combined = format!("{} {}", obs.stderr, obs.stdout).to_ascii_lowercase();
    let matched = match fault {
        CliInvalidPresetFault::MissingMaterial => {
            combined.contains("material") || combined.contains("--material")
        }
        CliInvalidPresetFault::InvalidFeedOrSpeed => {
            combined.contains("feed") || combined.contains("rpm") || combined.contains("invalid")
        }
        CliInvalidPresetFault::UnknownPresetId => {
            combined.contains("preset") && combined.contains("not found")
        }
    };
    ensure_step!(
        matched,
        "preset fault {:?} stderr missing expected diagnostic: stderr='{}' stdout='{}'",
        fault,
        obs.stderr,
        obs.stdout
    );
    Ok(())
}

pub fn verify_cli_op_edit_flags(
    obs: &CliOpEditFlagsObs,
    flag_group: CliOpEditFlagKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.flag_group == flag_group && obs.exit_code == 0,
        "op edit flag group {:?} failed (got {:?}, exit={})",
        flag_group,
        obs.flag_group,
        obs.exit_code
    );
    match flag_group {
        CliOpEditFlagKind::RestSource => {
            ensure_step!(
                obs.rest_is_prev_tool
                    && obs
                        .rest_prev_dia_mm
                        .is_some_and(|d| (d - 12.0).abs() < 1e-4),
                "expected prev-tool rest mode with 12mm dia, got prev={} dia={:?}",
                obs.rest_is_prev_tool,
                obs.rest_prev_dia_mm
            );
        }
        CliOpEditFlagKind::MachiningBoundary => {
            ensure_step!(
                obs.boundary_is_silhouette && obs.containment_is_inside,
                "expected silhouette + inside boundary, got sil={} inside={}",
                obs.boundary_is_silhouette,
                obs.containment_is_inside
            );
        }
        CliOpEditFlagKind::FeedOptimization => {
            ensure_step!(
                obs.feed_opt_enabled && obs.feed_opt_chip_thinning,
                "expected feed_opt + chip_thinning enabled, got enabled={} ct={}",
                obs.feed_opt_enabled,
                obs.feed_opt_chip_thinning
            );
        }
    }
    Ok(())
}

pub fn verify_cli_workholding_flag(
    obs: &CliWorkholdingFlagObs,
    option: CliWorkholdingFlagOption,
) -> Result<(), StepError> {
    ensure_step!(
        obs.option == option && obs.exit_code == 0,
        "workholding flag {:?} failed (got {:?}, exit={})",
        option,
        obs.option,
        obs.exit_code
    );
    match option {
        CliWorkholdingFlagOption::NoBasePlate => {
            ensure_step!(
                obs.rotary_has_base_plate == Some(false),
                "expected rotary base_plate=false, got {:?}",
                obs.rotary_has_base_plate
            );
        }
        CliWorkholdingFlagOption::NoSpoilboard => {
            ensure_step!(
                obs.setup_count_after_flip == Some(2),
                "expected 2 setups (Op1 + Op2 without spoilboard), got {:?}",
                obs.setup_count_after_flip
            );
        }
        CliWorkholdingFlagOption::JawThickness => {
            ensure_step!(
                obs.vise_jaw_thickness_mm
                    .is_some_and(|t| (t - 22.5).abs() <= 1e-4),
                "expected vise jaw_thickness=22.5mm, got {:?}",
                obs.vise_jaw_thickness_mm
            );
        }
        CliWorkholdingFlagOption::ChuckEnd => {
            ensure_step!(
                obs.rotary_chuck_end_positive == Some(true),
                "expected rotary chuck_end_positive=true, got {:?}",
                obs.rotary_chuck_end_positive
            );
        }
    }
    Ok(())
}

pub fn verify_cli_sketch_option(
    obs: &CliSketchOptionObs,
    option: CliSketchCreationOption,
) -> Result<(), StepError> {
    ensure_step!(
        obs.option == option && obs.exit_code == 0,
        "sketch option {:?} failed (got {:?}, exit={})",
        option,
        obs.option,
        obs.exit_code
    );
    match option {
        CliSketchCreationOption::FaceAnchor | CliSketchCreationOption::EditFaceAnchor => {
            ensure_step!(
                obs.has_planar_face_anchor && obs.is_wcs_projected_origin,
                "expected planar-face sketch with setup-wcs-projected origin"
            );
        }
        CliSketchCreationOption::Polyline => {
            ensure_step!(
                obs.has_polyline_entity && obs.region_or_stroke_count >= 1,
                "expected closed polyline entity with >= 1 region/stroke, got {}",
                obs.region_or_stroke_count
            );
        }
        CliSketchCreationOption::Text => {
            ensure_step!(
                obs.has_text_entity && obs.region_or_stroke_count >= 1,
                "expected typography text entity with >= 1 evaluated stroke/region, got {}",
                obs.region_or_stroke_count
            );
        }
    }
    Ok(())
}

define_multi_verifiers! {
    pub fn verify_cli_specialty_edit(obs: &CliSpecialtyEditObs, cutter: CliSpecialtyEditKind) {
        obs.cutter == cutter => "specialty CLI edit cutter mismatch: expected {:?}, got {:?}", cutter, obs.cutter;
        obs.exit_code == 0 => "tools edit specialty cutter exited with {}", obs.exit_code;
        obs.updated_flutes == 4 => "expected updated flutes=4, got {}", obs.updated_flutes;
        obs.updated_diameter_or_tip_mm.is_finite() && obs.updated_diameter_or_tip_mm > 0.0 => "updated cutter diameter must be positive, got {}", obs.updated_diameter_or_tip_mm;
    }

    pub fn verify_cli_setup_wcs_edit(obs: &CliSetupWcsEditObs) {
        obs.exit_code == 0 => "setup set-wcs exited with {}", obs.exit_code;
        obs.wcs_slot_label.to_ascii_uppercase().starts_with("G55") => "expected WCS slot G55, got '{}'", obs.wcs_slot_label;
        obs.flip_z => "expected flip_z=true on setup WCS";
        (obs.clock_deg - 90.0).abs() <= 0.1 => "expected clock_deg=90, got {}", obs.clock_deg;
        !obs.stdout.trim().is_empty() => "setup set-wcs human stdout empty";
    }
}
