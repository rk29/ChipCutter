//! Built-in post-processor & machine profile read-only guards, unsafe input & CLI pre-post
//! crash gates, and machine travel-envelope validation BDD steps
//! (`behavior/post/post_safety_and_profile_guards.feature`,
//! `behavior/post/machine_definitions_and_limits.feature`).

use std::process::ExitCode;

use chip_machines::builtin_machine_definitions;
use chip_post::{PostError, builtin_post_profiles, clone_post_profile, resolve_post_profile};
use chip_project::{
    DiagnosticSeverity, ProjectValidationReport, TempExtractGuard, create_private_temp_extract_dir,
};

use crate::{
    driver::DriverPostRequest,
    registry::{StepError, StepRegistry},
    steps::params::{PostRejectReason, ProfileKind},
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared built-in profile guard & cloning steps (post-processor & machine profiles)
    reg.when(
        "I attempt to modify, delete, or overwrite the built-in profile",
        when_attempt_modify_delete_or_overwrite_builtin_profile,
    );
    reg.when(
        "I clone the built-in profile to a custom profile and update its settings",
        when_clone_and_update_custom_profile,
    );
    reg.then(
        "direct modification, deletion, and overwriting of the built-in profile are rejected",
        then_builtin_profile_guards_reject_mutations,
    );
    reg.then(
        "the cloned custom profile persists its updated settings",
        then_cloned_custom_profile_persists_updates,
    );

    // Built-in post-processor & machine read-only guards & custom cloning
    reg.given_param(
        "a built-in read-only {profile:ProfileKind} profile",
        given_builtin_readonly_profile,
    );
    reg.given(
        "a cloned custom post-processor profile",
        given_cloned_custom_post_profile,
    );
    reg.given(
        "a custom post-processor profile with injected control characters in the header",
        given_custom_post_profile_with_injected_control_chars,
    );
    reg.when(
        "I delete the custom post-processor profile",
        when_delete_custom_post_profile,
    );
    reg.then(
        "the deleted custom post-processor profile is no longer listed",
        then_deleted_custom_post_profile_no_longer_listed,
    );

    // Empty setup & unsafe control characters
    reg.then_param(
        "G-code posting rejects with {reason:PostRejectReason} error",
        then_post_rejects_reason,
    );

    // CLI build pre-post crash gate
    reg.when(
        "I run command-line build for the project",
        when_run_cli_build_for_project,
    );
    reg.then(
        "the command-line build fails and writes no G-code files to the output directory",
        then_verify_cli_build_blocked_no_gcode,
    );

    // Built-in machine profile read-only guards & cloning
    reg.then(
        "the built-in machine profile remains read-only",
        then_builtin_machine_profile_remains_readonly,
    );
}

// ── Built-in post-processor & machine guards & custom cloning ────────────────────────────────────

fn given_builtin_readonly_profile(
    world: &mut BddWorld,
    profile: ProfileKind,
) -> Result<(), StepError> {
    match profile {
        ProfileKind::Machine => given_builtin_readonly_machine_profile(world),
        ProfileKind::PostProcessor => given_builtin_readonly_post_profile(world),
    }
}

fn then_post_rejects_reason(
    world: &mut BddWorld,
    reason: PostRejectReason,
) -> Result<(), StepError> {
    match reason {
        PostRejectReason::EmptySetup => then_post_rejects_empty_setup(world),
        PostRejectReason::UnsafeInjectedControlChars => {
            then_post_rejects_unsafe_control_chars(world)
        }
        PostRejectReason::ExtendedWcsUnsupported => {
            super::extended_controls::then_post_rejects_extended_wcs_unsupported(world)
        }
    }
}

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

fn given_cloned_custom_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    given_builtin_readonly_post_profile(world)?;
    when_clone_and_update_custom_post_profile(world)
}

fn given_custom_post_profile_with_injected_control_chars(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctrl_char = *world
        .rng
        .pick("unsafe_ctrl_char", &['\n', '\r'])
        .ok_or_else(|| StepError::Execution("failed to pick control char".to_string()))?;
    let base = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;
    let mut bad_profile = clone_post_profile(&base, "bdd_ctrl_inject", "BDD Injected Ctrl")
        .map_err(|e| StepError::Execution(format!("clone ctrl profile: {e}")))?;
    bad_profile
        .program_header
        .push(format!("G90 G17{ctrl_char}M30"));
    world.post_state.unsafe_ctrl_profile = Some(bad_profile);
    Ok(())
}

fn when_attempt_modify_delete_or_overwrite_builtin_profile(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.post_state.builtin_machine.is_some() {
        return when_attempt_modify_delete_or_overwrite_builtin_machine_profile(world);
    }
    when_attempt_modify_delete_or_overwrite_builtin_post_profile(world)
}

fn when_clone_and_update_custom_profile(world: &mut BddWorld) -> Result<(), StepError> {
    if world.post_state.builtin_machine.is_some() {
        return when_clone_and_update_custom_machine_profile(world);
    }
    when_clone_and_update_custom_post_profile(world)
}

pub(super) fn when_attempt_post_active_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if world.post_state.unsafe_ctrl_profile.is_some() {
        when_attempt_post_with_unsafe_control_chars(world)
    } else {
        when_attempt_post_empty_setup(world)
    }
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

fn then_builtin_profile_guards_reject_mutations(world: &mut BddWorld) -> Result<(), StepError> {
    if world.post_state.builtin_machine.is_some() {
        return then_builtin_machine_profile_guards_reject_mutations(world);
    }
    then_builtin_post_profile_guards_reject_mutations(world)
}

fn then_cloned_custom_profile_persists_updates(world: &mut BddWorld) -> Result<(), StepError> {
    if world.post_state.builtin_machine.is_some() {
        return then_cloned_custom_machine_persists_limits_and_tools(world);
    }
    then_cloned_custom_post_profile_reloads_with_updates(world)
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

fn when_attempt_post_empty_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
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
            project: &project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &good_profile,
            program_stem: "empty_job",
        })?
        .err();
    world.mark_driver_exercised();
    Ok(())
}

fn when_attempt_post_with_unsafe_control_chars(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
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
            project: &project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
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

fn when_run_cli_build_for_project(world: &mut BddWorld) -> Result<(), StepError> {
    if world.post_state.cli_project_path.is_none() {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let temp_dir = create_private_temp_extract_dir("bdd_cli_crash")
            .map_err(|e| StepError::Execution(format!("create cli temp dir: {e}")))?;
        for (rel_path, bytes) in &world.model_files {
            if rel_path.starts_with("builtin://") {
                continue;
            }
            let out_path = temp_dir.join(rel_path);
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| StepError::Execution(format!("create model dir: {e}")))?;
            }
            std::fs::write(&out_path, bytes)
                .map_err(|e| StepError::Execution(format!("write model '{rel_path}': {e}")))?;
        }
        let proj_path = temp_dir.join("crash_job.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save crash project: {e}")))?;
        let out_dir = temp_dir.join("gcode_out");
        world.post_state.cli_temp_guard = Some(TempExtractGuard::new(temp_dir));
        world.post_state.cli_project_path = Some(proj_path);
        world.post_state.cli_output_dir = Some(out_dir);
    }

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

pub(crate) fn then_verify_travel_limit_warning(world: &mut BddWorld) -> Result<(), StepError> {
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
