//! Built-in post-processor & machine profile read-only guards, unsafe input & CLI pre-post
//! crash gates, and machine travel-envelope validation BDD steps
//! (`behavior/post/post_safety_and_profile_guards.feature`,
//! `behavior/post/machine_definitions_and_limits.feature`).

use std::process::ExitCode;

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec, Operation,
    OperationKind, Setup, StockConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_machines::builtin_machine_definitions;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, ParamLength};
use chip_post::{PostError, builtin_post_profiles, clone_post_profile, resolve_post_profile};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    compute_sha256_hex, create_private_temp_extract_dir, generate_project_blocking,
};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use crate::{
    driver::DriverPostRequest,
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Built-in post-processor read-only guards & custom cloning
    reg.given(
        "a built-in read-only post-processor profile",
        given_builtin_readonly_post_profile,
    );
    reg.when(
        "I attempt to modify, delete, or overwrite the built-in post-processor profile",
        when_attempt_modify_delete_or_overwrite_builtin_post_profile,
    );
    reg.when(
        "I clone the built-in post-processor profile to a custom profile and update its coordinate precision",
        when_clone_and_update_custom_post_profile,
    );
    reg.when(
        "I delete the custom post-processor profile",
        when_delete_custom_post_profile,
    );
    reg.then(
        "direct modification, deletion, and overwriting of the built-in post-processor profile are rejected",
        then_builtin_post_profile_guards_reject_mutations,
    );
    reg.then(
        "the cloned custom post-processor profile reloads with its updated coordinate precision",
        then_cloned_custom_post_profile_reloads_with_updates,
    );
    reg.then(
        "the deleted custom post-processor profile is no longer listed",
        then_deleted_custom_post_profile_no_longer_listed,
    );

    // Empty setup & unsafe control characters
    reg.given(
        "a setup with no enabled operations and a custom post-processor profile containing unsafe injected control characters",
        given_empty_setup_and_unsafe_control_char_post,
    );
    reg.when(
        "I attempt to post G-code for the empty setup",
        when_attempt_post_empty_setup,
    );
    reg.when(
        "I attempt to post G-code using the post-processor profile with unsafe injected control characters",
        when_attempt_post_with_unsafe_control_chars,
    );
    reg.then(
        "G-code posting rejects the empty setup with a clear error",
        then_post_rejects_empty_setup,
    );
    reg.then(
        "G-code posting rejects the unsafe injected control characters with a clear error",
        then_post_rejects_unsafe_control_chars,
    );

    // CLI build pre-post crash gate
    reg.given(
        "a saved project on disk whose generated setup causes a critical crash in stock simulation",
        given_saved_project_with_critical_sim_crash,
    );
    reg.when(
        "I run command-line build for the project",
        when_run_cli_build_for_project,
    );
    reg.then(
        "the command-line build fails and writes no G-code files to the output directory",
        then_verify_cli_build_blocked_no_gcode,
    );

    // Built-in machine profile read-only guards & cloning
    reg.given(
        "a built-in read-only machine profile",
        given_builtin_readonly_machine_profile,
    );
    reg.when(
        "I attempt to modify, delete, or overwrite the built-in machine profile",
        when_attempt_modify_delete_or_overwrite_builtin_machine_profile,
    );
    reg.when(
        "I clone the built-in machine profile to a custom machine and update its travel limits",
        when_clone_and_update_custom_machine_profile,
    );
    reg.then(
        "direct modification, deletion, and overwriting of the built-in machine profile are rejected",
        then_builtin_machine_profile_guards_reject_mutations,
    );
    reg.then(
        "the built-in machine profile remains read-only",
        then_builtin_machine_profile_remains_readonly,
    );
    reg.then(
        "the cloned custom machine persists its updated travel limits and tool library",
        then_cloned_custom_machine_persists_limits_and_tools,
    );

    // Machine travel-envelope validation
    reg.given(
        "a project whose setup raw stock exceeds the target machine's travel limits",
        given_project_with_stock_exceeding_machine_travel,
    );
    reg.when(
        "I validate the project against its target machine profile",
        when_validate_project_against_target_machine,
    );
    reg.then(
        "project validation emits a travel-limit warning identifying the oversized stock and target machine",
        then_verify_travel_limit_warning,
    );
}

// ── Built-in post-processor guards & custom cloning ──────────────────────────────────────────────

fn given_builtin_readonly_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtins = builtin_post_profiles();
    let picked = world
        .rng
        .pick("guard_builtin_post_id", &builtins)
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in post profiles available".to_string()))?;
    let suffix = world.rng.u32_range("custom_post_suffix", 100, 999);
    let custom_decimals = world.rng.usize_range("custom_post_decimals", 2, 5);
    let cfg_dir = create_private_temp_extract_dir("bdd_post_guard")
        .map_err(|e| StepError::Execution(format!("create post guard temp dir: {e}")))?;

    world.post_state.builtin_post_profile = Some(picked);
    world.post_state.post_guard_temp_guard = Some(TempExtractGuard::new(cfg_dir.clone()));
    world.post_state.post_guard_cfg_dir = Some(cfg_dir);
    world.post_state.post_guard_custom_id = format!("shop_custom_post_{suffix}");
    world.post_state.post_guard_custom_name = format!("Shop Custom {suffix}");
    world.post_state.post_guard_expected_decimals = custom_decimals;
    Ok(())
}

fn when_attempt_modify_delete_or_overwrite_builtin_post_profile(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_post_profile
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_post_profile".to_string()))?;
    let cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_decimals = world.post_state.post_guard_expected_decimals;

    let errs = crate::workflows::profile_guards::probe_builtin_post_profile_guards(
        &mut *world.driver,
        &cfg_dir,
        &builtin,
        custom_decimals,
    )?;
    world.mark_driver_exercised();

    world.post_state.post_guard_save_err = errs.save_builtin_err;
    world.post_state.post_guard_delete_err = errs.delete_builtin_err;
    world.post_state.post_guard_shadow_clone_err = errs.shadow_clone_err;
    Ok(())
}

fn when_clone_and_update_custom_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_post_profile
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_post_profile".to_string()))?;
    let cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.post_guard_custom_id.clone();
    let custom_name = world.post_state.post_guard_custom_name.clone();
    let custom_decimals = world.post_state.post_guard_expected_decimals;

    let reloaded_custom = crate::workflows::profile_guards::clone_and_edit_custom_post_profile(
        &mut *world.driver,
        &cfg_dir,
        &builtin,
        &custom_id,
        &custom_name,
        custom_decimals,
    )?;
    world.mark_driver_exercised();

    world.post_state.post_guard_reloaded_custom = reloaded_custom;
    Ok(())
}

fn when_delete_custom_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.post_guard_custom_id.clone();

    let custom_deleted = crate::workflows::profile_guards::delete_custom_post_profile(
        &mut *world.driver,
        &cfg_dir,
        &custom_id,
    )?;
    world.mark_driver_exercised();

    world.post_state.post_guard_custom_deleted = custom_deleted;
    Ok(())
}

fn then_builtin_post_profile_guards_reject_mutations(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if !matches!(
        world.post_state.post_guard_save_err,
        Some(PostError::BuiltInReadOnly { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "saving built-in post profile must fail with BuiltInReadOnly, got {:?}",
            world.post_state.post_guard_save_err
        )));
    }
    if !matches!(
        world.post_state.post_guard_delete_err,
        Some(PostError::BuiltInReadOnly { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "deleting built-in post profile must fail with BuiltInReadOnly, got {:?}",
            world.post_state.post_guard_delete_err
        )));
    }
    if !matches!(
        world.post_state.post_guard_shadow_clone_err,
        Some(PostError::BuiltInReadOnly { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "cloning onto built-in post ID must fail with BuiltInReadOnly, got {:?}",
            world.post_state.post_guard_shadow_clone_err
        )));
    }
    Ok(())
}

fn then_cloned_custom_post_profile_reloads_with_updates(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let reloaded = world
        .post_state
        .post_guard_reloaded_custom
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom post '{}' was not discovered after saving",
                world.post_state.post_guard_custom_id
            ))
        })?;
    if reloaded.is_builtin {
        return Err(StepError::Assertion(
            "cloned custom post profile must not be marked is_builtin".to_string(),
        ));
    }
    if reloaded.coord_decimals != world.post_state.post_guard_expected_decimals {
        return Err(StepError::Assertion(format!(
            "reloaded custom post coord_decimals {} != expected {}",
            reloaded.coord_decimals, world.post_state.post_guard_expected_decimals
        )));
    }
    Ok(())
}

fn then_deleted_custom_post_profile_no_longer_listed(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if !world.post_state.post_guard_custom_deleted {
        return Err(StepError::Assertion(
            "custom post profile still discovered after deletion".to_string(),
        ));
    }
    Ok(())
}

// ── Empty setup & unsafe control characters ──────────────────────────────────────────────────────

fn given_empty_setup_and_unsafe_control_char_post(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("unsafe_plate_x_mm", 40.0, 64.0, 4.0);
    let ly = world.rng.f64_step("unsafe_plate_y_mm", 36.0, 56.0, 4.0);
    let lz = world.rng.f64_step("unsafe_plate_z_mm", 10.0, 14.0, 2.0);
    let ctrl_char = *world
        .rng
        .pick("unsafe_ctrl_char", &['\n', '\r'])
        .ok_or_else(|| StepError::Execution("failed to pick control char".to_string()))?;

    let step =
        build_parametric_plate_step("bdd_unsafe_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_unsafe_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load unsafe test STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Unsafe Post Input Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_unsafe_part.step", &sha));
    let starter = default_starter_tool_library();
    let flat = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter FlatEndmill".to_string()))?;
    project.ensure_tool_embedded(&flat);

    // Setup 0: empty setup (no enabled operations)
    let setup_empty = Setup::new("setup_empty", "Empty Setup", WorkOffsetSlot::G54);

    // Setup 1: valid setup with a generated facing op (used to test control-char injection)
    let mut setup_valid = Setup::new("setup_valid", "Valid Setup", WorkOffsetSlot::G54);
    setup_valid.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + 1.0),
        round_increment_mm: None,
    };
    let mut op = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op.tool_id = Some(flat.id.clone());
    op.preset_id = flat.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.multiple_depths = false;
    setup_valid.operations.push(op);

    project.setups = vec![setup_empty, setup_valid];
    let batch = generate_project_blocking(
        &mut project,
        &doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "valid setup generation errors: {:?}",
            batch.errors
        )));
    }

    let base = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;
    let mut bad_profile = clone_post_profile(&base, "bdd_ctrl_inject", "BDD Injected Ctrl")
        .map_err(|e| StepError::Execution(format!("clone ctrl profile: {e}")))?;
    bad_profile
        .program_header
        .push(format!("G90 G17{ctrl_char}M30"));

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_unsafe_part.step", step.into_bytes());
    world.post_state.unsafe_ctrl_profile = Some(bad_profile);
    Ok(())
}

fn when_attempt_post_empty_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let good_profile = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;

    world.post_state.empty_setup_post_err = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 0,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &good_profile,
            program_stem: "empty_job",
        })?
        .err();
    world.mark_driver_exercised();
    Ok(())
}

fn when_attempt_post_with_unsafe_control_chars(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let bad_profile = world
        .post_state
        .unsafe_ctrl_profile
        .as_ref()
        .ok_or_else(|| StepError::MissingState("unsafe_ctrl_profile".to_string()))?;

    world.post_state.ctrl_char_post_err = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 1,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: bad_profile,
            program_stem: "ctrl_inject_job",
        })?
        .err();
    world.mark_driver_exercised();
    Ok(())
}

fn verify_empty_setup_post_rejected(empty_err: Option<&str>) -> Result<(), StepError> {
    let empty_msg = empty_err.ok_or_else(|| {
        StepError::Assertion("posting an empty setup succeeded but must fail".to_string())
    })?;
    let empty_lower = empty_msg.to_ascii_lowercase();
    if !empty_lower.contains("no ") && !empty_lower.contains("toolpath") {
        return Err(StepError::Assertion(format!(
            "empty-setup error message lacks clear explanation: '{empty_msg}'"
        )));
    }
    Ok(())
}

fn verify_ctrl_char_post_rejected(ctrl_err: Option<&str>) -> Result<(), StepError> {
    let ctrl_msg = ctrl_err.ok_or_else(|| {
        StepError::Assertion(
            "posting with injected control characters succeeded but must fail".to_string(),
        )
    })?;
    if !ctrl_msg.to_ascii_lowercase().contains("control character")
        && !ctrl_msg.to_ascii_lowercase().contains("unsafe")
    {
        return Err(StepError::Assertion(format!(
            "control-character error message lacks clear safety explanation: '{ctrl_msg}'"
        )));
    }
    Ok(())
}

/// Verifies both empty-setup rejection and unsafe control-character rejection produced clear errors.
/// Exposed for negative unit testing.
#[cfg(test)]
pub fn verify_unsafe_post_rejections(
    empty_err: Option<&str>,
    ctrl_err: Option<&str>,
) -> Result<(), StepError> {
    verify_empty_setup_post_rejected(empty_err)?;
    verify_ctrl_char_post_rejected(ctrl_err)
}

fn then_post_rejects_empty_setup(world: &mut BddWorld) -> Result<(), StepError> {
    verify_empty_setup_post_rejected(world.post_state.empty_setup_post_err.as_deref())
}

fn then_post_rejects_unsafe_control_chars(world: &mut BddWorld) -> Result<(), StepError> {
    verify_ctrl_char_post_rejected(world.post_state.ctrl_char_post_err.as_deref())
}

// ── CLI build blocks G-code export on critical crash ─────────────────────────────────────────────

fn given_saved_project_with_critical_sim_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cli_crash_x_mm", 48.0, 68.0, 4.0);
    let ly = world.rng.f64_step("cli_crash_y_mm", 36.0, 52.0, 4.0);
    let lz = world.rng.f64_step("cli_crash_z_mm", 12.0, 18.0, 2.0);
    let gouge_depth = world
        .rng
        .f64_step("cli_crash_gouge_depth_mm", 2.5, 4.5, 0.5);

    let step = build_parametric_plate_step("crash_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let sha = compute_sha256_hex(step.as_bytes());

    let temp_dir = create_private_temp_extract_dir("bdd_cli_crash")
        .map_err(|e| StepError::Execution(format!("create cli temp dir: {e}")))?;
    let step_path = temp_dir.join("crash_part.step");
    std::fs::write(&step_path, step.as_bytes())
        .map_err(|e| StepError::Execution(format!("write crash STEP: {e}")))?;

    let mut project = ProjectDocument::new("CLI Crash Gate Project");
    project
        .models
        .push(ModelEntry::new("model_1", "crash_part.step", &sha));
    let starter = default_starter_tool_library();
    let flat = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter FlatEndmill".to_string()))?;
    project.ensure_tool_embedded(&flat);

    let mut setup = Setup::new("setup_1", "Setup 1 — Crash Gate", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    // Intentionally machine deep into the solid CAD part below ModelTop to trigger a CriticalError gouge.
    let mut op = Operation::new("op_crash_face", "Over-Deep Face", OperationKind::Facing);
    op.tool_id = Some(flat.id.clone());
    op.preset_id = flat.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.5);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -gouge_depth);
    op.passes.multiple_depths = false;
    setup.operations.push(op);
    project.setups = vec![setup];

    let proj_path = temp_dir.join("crash_job.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save crash project: {e}")))?;

    let out_dir = temp_dir.join("gcode_out");
    world.post_state.cli_temp_guard = Some(TempExtractGuard::new(temp_dir));
    world.post_state.cli_project_path = Some(proj_path);
    world.post_state.cli_output_dir = Some(out_dir);
    Ok(())
}

fn when_run_cli_build_for_project(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_path = world
        .post_state
        .cli_project_path
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_project_path".to_string()))?;
    let out_dir = world
        .post_state
        .cli_output_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_output_dir".to_string()))?;

    let res = world.driver.run_cli_build_on_disk(&proj_path, &out_dir)?;
    world.mark_driver_exercised();
    if !res.success()
        && !res.stderr.contains("Build ABORTED")
        && !res.stderr.contains("Target Model Gouge")
    {
        return Err(StepError::Assertion(format!(
            "CLI build aborted without expected target-gouge diagnostic on stderr:\n{}",
            res.stderr
        )));
    }
    world.post_state.cli_build_exit = Some(ExitCode::from(res.exit_code));
    Ok(())
}

/// Verifies CLI build exited with `ExitCode::FAILURE` and emitted zero G-code or summary files.
/// Exposed publicly for negative unit testing.
pub fn verify_cli_build_blocked_no_gcode(
    exit: ExitCode,
    output_dir: &std::path::Path,
) -> Result<(), StepError> {
    if exit == ExitCode::SUCCESS {
        return Err(StepError::Assertion(
            "command-line build succeeded despite critical stock simulation crash".to_string(),
        ));
    }
    if output_dir.exists() {
        let entries = std::fs::read_dir(output_dir)
            .map_err(|e| StepError::Execution(format!("read cli output_dir: {e}")))?;
        let mut leaked = Vec::new();
        for entry in entries.flatten() {
            leaked.push(entry.file_name().to_string_lossy().into_owned());
        }
        if !leaked.is_empty() {
            return Err(StepError::Assertion(format!(
                "blocked command-line build leaked output file(s): {leaked:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_cli_build_blocked_no_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let exit = world
        .post_state
        .cli_build_exit
        .ok_or_else(|| StepError::MissingState("cli_build_exit".to_string()))?;
    let out_dir = world
        .post_state
        .cli_output_dir
        .as_deref()
        .ok_or_else(|| StepError::MissingState("cli_output_dir".to_string()))?;
    verify_cli_build_blocked_no_gcode(exit, out_dir)
}

// ── Built-in machine profile guards & cloning ────────────────────────────────────────────────────

fn given_builtin_readonly_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtins = builtin_machine_definitions();
    let picked = world
        .rng
        .pick("guard_builtin_machine_id", &builtins)
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in machines available".to_string()))?;
    let suffix = world.rng.u32_range("custom_machine_suffix", 100, 999);
    let extra_x = world
        .rng
        .f64_step("custom_machine_extra_x_mm", 25.0, 125.0, 25.0);
    let cfg_dir = create_private_temp_extract_dir("bdd_machine_guard")
        .map_err(|e| StepError::Execution(format!("create machine guard temp dir: {e}")))?;

    world.post_state.machine_guard_expected_x_travel_mm = picked.travel_mm.x_mm + extra_x;
    world.post_state.machine_guard_expected_tool_count = picked.tools.len();
    world.post_state.machine_guard_custom_id = format!("shop-mill-{suffix}");
    world.post_state.machine_guard_custom_name = format!("Shop Mill {suffix}");
    world.post_state.machine_guard_temp_guard = Some(TempExtractGuard::new(cfg_dir.clone()));
    world.post_state.machine_guard_cfg_dir = Some(cfg_dir);
    world.post_state.builtin_machine = Some(picked);
    Ok(())
}

fn when_attempt_modify_delete_or_overwrite_builtin_machine_profile(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_machine".to_string()))?;
    let cfg_dir = world
        .post_state
        .machine_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("machine_guard_cfg_dir".to_string()))?;
    let expected_x = world.post_state.machine_guard_expected_x_travel_mm;

    let errs = crate::workflows::profile_guards::probe_builtin_machine_profile_guards(
        &mut *world.driver,
        &cfg_dir,
        &builtin,
        expected_x,
    )?;
    world.mark_driver_exercised();

    world.post_state.machine_guard_save_err = errs.save_builtin_err;
    world.post_state.machine_guard_delete_err = errs.delete_builtin_err;
    world.post_state.machine_guard_shadow_clone_err = errs.shadow_clone_err;
    Ok(())
}

fn when_clone_and_update_custom_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_machine".to_string()))?;
    let cfg_dir = world
        .post_state
        .machine_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("machine_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.machine_guard_custom_id.clone();
    let custom_name = world.post_state.machine_guard_custom_name.clone();
    let expected_x = world.post_state.machine_guard_expected_x_travel_mm;

    let (builtin_still_readonly, reloaded_custom) =
        crate::workflows::profile_guards::clone_and_edit_custom_machine_profile(
            &mut *world.driver,
            &cfg_dir,
            &builtin,
            &custom_id,
            &custom_name,
            expected_x,
        )?;
    world.mark_driver_exercised();

    world.post_state.machine_guard_reloaded_custom = reloaded_custom;
    world.post_state.machine_guard_builtin_still_readonly = builtin_still_readonly;
    Ok(())
}

fn then_builtin_machine_profile_guards_reject_mutations(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    for (label, err_opt) in [
        ("save built-in", &world.post_state.machine_guard_save_err),
        (
            "delete built-in",
            &world.post_state.machine_guard_delete_err,
        ),
        (
            "clone onto built-in ID",
            &world.post_state.machine_guard_shadow_clone_err,
        ),
    ] {
        let Some(tag) = err_opt.as_deref() else {
            return Err(StepError::Assertion(format!(
                "{label} machine succeeded but must fail with BuiltInReadOnly"
            )));
        };
        if !tag.starts_with("BuiltInReadOnly:") {
            return Err(StepError::Assertion(format!(
                "{label} machine returned '{tag}', expected BuiltInReadOnly"
            )));
        }
    }
    Ok(())
}

fn then_builtin_machine_profile_remains_readonly(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.post_state.machine_guard_builtin_still_readonly {
        return Err(StepError::Assertion(
            "built-in machine profile lost its read-only flag after cloning".to_string(),
        ));
    }
    Ok(())
}

fn then_cloned_custom_machine_persists_limits_and_tools(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let custom = world
        .post_state
        .machine_guard_reloaded_custom
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom machine '{}' was not discovered",
                world.post_state.machine_guard_custom_id
            ))
        })?;
    if custom.is_builtin {
        return Err(StepError::Assertion(
            "cloned custom machine must not be marked is_builtin".to_string(),
        ));
    }
    if (custom.travel_mm.x_mm - world.post_state.machine_guard_expected_x_travel_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "custom machine X travel {:.2} mm != expected {:.2} mm",
            custom.travel_mm.x_mm, world.post_state.machine_guard_expected_x_travel_mm
        )));
    }
    if custom.tools.len() != world.post_state.machine_guard_expected_tool_count {
        return Err(StepError::Assertion(format!(
            "custom machine tool count {} != source tool count {}",
            custom.tools.len(),
            world.post_state.machine_guard_expected_tool_count
        )));
    }
    Ok(())
}

// ── Travel-envelope warning ──────────────────────────────────────────────────────────────────────

fn given_project_with_stock_exceeding_machine_travel(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let builtins = builtin_machine_definitions();
    let machine = world
        .rng
        .pick("travel_machine_id", &builtins)
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in machines available".to_string()))?;
    let axis = world.rng.usize_range("travel_exceed_axis", 0, 2);
    let excess_mm = world.rng.f64_step("travel_excess_mm", 20.0, 60.0, 10.0);

    let mut stock_x = (machine.travel_mm.x_mm * 0.5).clamp(40.0, 120.0);
    let mut stock_y = (machine.travel_mm.y_mm * 0.5).clamp(40.0, 120.0);
    let mut stock_z = (machine.travel_mm.z_mm * 0.4).clamp(12.0, 40.0);
    match axis {
        0 => stock_x = machine.travel_mm.x_mm + excess_mm,
        1 => stock_y = machine.travel_mm.y_mm + excess_mm,
        _ => stock_z = machine.travel_mm.z_mm + excess_mm,
    }

    let mut project = ProjectDocument::new("Oversized Stock Validation Job");
    project.machine_id = Some(machine.id.clone());
    let mut setup = Setup::new("setup_1", "Setup 1 — Oversized", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x),
        depth_y: ParamLength::from_mm(stock_y),
        height_z: ParamLength::from_mm(stock_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.post_state.travel_target_machine = Some(machine);
    Ok(())
}

fn when_validate_project_against_target_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world.cad_doc.as_ref();
    let machine = world
        .post_state
        .travel_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;

    let report = world
        .driver
        .validate_project(project, None, cad_doc, None, Some(machine))?;
    world.mark_driver_exercised();
    world.post_state.travel_validation_report = Some(report);
    Ok(())
}

/// Verifies project validation emitted a warning referencing the target machine's travel envelope.
/// Exposed publicly for negative unit testing.
pub fn verify_travel_envelope_warning(
    report: &ProjectValidationReport,
    machine_name: &str,
) -> Result<(), StepError> {
    if !report.is_valid() {
        return Err(StepError::Assertion(format!(
            "oversized stock should emit a warning (not hard errors), got {} error(s): {:?}",
            report.error_count(),
            report.diagnostics
        )));
    }
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Warning
            && d.message.contains("travel envelope")
            && d.message.contains(machine_name)
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected travel-envelope warning for machine '{machine_name}', got {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn then_verify_travel_limit_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .post_state
        .travel_validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("travel_validation_report".to_string()))?;
    let machine = world
        .post_state
        .travel_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;
    verify_travel_envelope_warning(report, &machine.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_unsafe_post_cli_gate_and_travel_warning_assertions_reject_missing_guards() {
        assert!(matches!(
            verify_unsafe_post_rejections(None, Some("control character rejected")),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_unsafe_post_rejections(Some("setup has no operations"), None),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_cli_build_blocked_no_gcode(
                ExitCode::SUCCESS,
                std::path::Path::new("/nonexistent")
            ),
            Err(StepError::Assertion(_))
        ));
        let empty_report = ProjectValidationReport::default();
        assert!(matches!(
            verify_travel_envelope_warning(&empty_report, "Generic 3-Axis Mill"),
            Err(StepError::Assertion(_))
        ));
    }
}
