//! Typed machine setup library commands, project copy isolation, and load-time drift prompt
//! steps (`behavior/project/machine_library_commands_and_resync.feature`).

use std::path::PathBuf;

use chip_project::create_private_temp_extract_dir;

use crate::{
    driver::surface_command_parity_types::{
        CUSTOM_GLOBAL_TOOL_ID, MachineLibraryObs, SurfaceCommandParityOutcome,
        SurfaceCommandParityRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::MachineSetupCatalogKind,
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "an isolated machine setup library workspace",
        given_isolated_library_workspace,
    );
    reg.given_template(
        "a custom {catalog:MachineSetupCatalogKind} entry exists in the machine setup library",
        given_custom_entry_exists,
    );
    reg.when_template(
        "I create a custom {catalog:MachineSetupCatalogKind} entry via machine setup library commands",
        when_create_custom_entry,
    );
    reg.then_template(
        "the custom {catalog:MachineSetupCatalogKind} entry is persisted in the machine setup library",
        then_custom_entry_persisted,
    );

    reg.when_template(
        "I attempt to mutate a built-in {catalog:MachineSetupCatalogKind} entry via machine setup library commands",
        when_mutate_builtin_entry,
    );
    reg.then_template(
        "the machine setup library rejects the {catalog:MachineSetupCatalogKind} mutation as read-only",
        then_builtin_mutation_rejected_read_only,
    );

    reg.when_template(
        "I delete the custom {catalog:MachineSetupCatalogKind} entry via machine setup library commands",
        when_delete_custom_entry,
    );
    reg.then_template(
        "the custom {catalog:MachineSetupCatalogKind} entry is absent from the machine setup library",
        then_custom_entry_absent,
    );

    reg.given_template(
        "a saved project embedding a custom tool of diameter {orig_dia:VarNum} mm",
        given_saved_project_with_custom_tool,
    );
    reg.when_template(
        "I update the custom tool diameter in the global tool library to {new_dia:VarNum} mm",
        when_update_global_tool_diameter,
    );
    reg.then_template(
        "reopening the project preserves its embedded tool diameter of {orig_dia:VarNum} mm",
        then_reopened_project_preserves_dia,
    );

    reg.given_template(
        "the global tool library has updated that custom tool diameter to {new_dia:VarNum} mm",
        given_global_tool_updated_for_drift,
    );
    reg.when(
        "I open the project on desktop and confirm Re-Sync from Machine Setup",
        when_desktop_open_and_confirm_resync,
    );
    reg.then_template(
        "the loaded desktop project tool diameter equals {dia:VarNum} mm",
        then_loaded_desktop_tool_dia_equals,
    );
    reg.then(
        "the dependent desktop operation is marked out of date",
        then_dependent_desktop_op_dirty,
    );

    reg.given(
        "the desktop project has been re-synced from Machine Setup on load",
        given_desktop_project_resynced_on_load,
    );
    reg.when(
        "I invoke desktop Undo after drift re-sync",
        when_desktop_undo_after_resync,
    );

    reg.when(
        "I open the project on desktop and choose Keep Project Values",
        when_desktop_open_and_keep_values,
    );
    reg.then(
        "the loaded desktop project has 0 pending edit history entries",
        then_loaded_desktop_zero_pending_history,
    );

    reg.when(
        "I inspect the drifted project for machine setup drift",
        when_inspect_drifted_project_non_destructive,
    );
    reg.then(
        "the non-destructive drift report identifies the drifted custom tool",
        then_non_destructive_drift_identifies_tool,
    );
    reg.then_template(
        "the project on disk retains its embedded tool diameter of {orig_dia:VarNum} mm",
        then_reopened_project_preserves_dia,
    );
}

fn ensure_isolated_workspace(world: &mut BddWorld) -> Result<(PathBuf, PathBuf), StepError> {
    if let (Some(cfg), Some(proj)) = (
        world.surface_command_parity.isolated_config_dir.clone(),
        world.surface_command_parity.isolated_project_path.clone(),
    ) {
        return Ok((cfg, proj));
    }
    let root = create_private_temp_extract_dir("chipcutter_bdd_p60_lib")
        .map_err(|e| StepError::Execution(format!("alloc isolated workspace: {e}")))?;
    let cfg = root.join("config");
    let proj = root.join("job.chip.toml");
    std::fs::create_dir_all(&cfg)
        .map_err(|e| StepError::Execution(format!("mkdir config: {e}")))?;
    world.surface_command_parity.temp_root = Some(root);
    world.surface_command_parity.isolated_config_dir = Some(cfg.clone());
    world.surface_command_parity.isolated_project_path = Some(proj.clone());
    world.prefix_cache_eligible = false;
    Ok((cfg, proj))
}

fn given_isolated_library_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = ensure_isolated_workspace(world)?;
    Ok(())
}

fn given_custom_entry_exists(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let (config_dir, _) = ensure_isolated_workspace(world)?;
    let _ = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibraryCreateCustom {
            config_dir,
            catalog,
        },
    )?;
    Ok(())
}

fn when_create_custom_entry(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let (config_dir, _) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibraryCreateCustom {
            config_dir,
            catalog,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn then_custom_entry_persisted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_custom_entry_persisted(obs, catalog)
}

pub(crate) fn verify_custom_entry_persisted(
    obs: &MachineLibraryObs,
    expected_catalog: MachineSetupCatalogKind,
) -> Result<(), StepError> {
    if obs.catalog_kind != Some(expected_catalog) || !obs.entry_present || obs.entry_id.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected custom {expected_catalog:?} entry persisted, got kind={:?} id='{}' present={}",
            obs.catalog_kind, obs.entry_id, obs.entry_present
        )));
    }
    Ok(())
}

fn when_mutate_builtin_entry(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let (config_dir, _) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibraryMutateBuiltin {
            config_dir,
            catalog,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn then_builtin_mutation_rejected_read_only(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_builtin_mutation_rejected_read_only(obs, catalog)
}

pub(crate) fn verify_builtin_mutation_rejected_read_only(
    obs: &MachineLibraryObs,
    expected_catalog: MachineSetupCatalogKind,
) -> Result<(), StepError> {
    if obs.catalog_kind != Some(expected_catalog) || !obs.rejected_read_only {
        return Err(StepError::Assertion(format!(
            "expected built-in {expected_catalog:?} mutation rejected as read-only, got rejected={} msg='{}'",
            obs.rejected_read_only, obs.error_message
        )));
    }
    Ok(())
}

fn when_delete_custom_entry(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let (config_dir, _) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibraryDeleteCustom {
            config_dir,
            catalog,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn then_custom_entry_absent(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let catalog: MachineSetupCatalogKind = args.param("catalog")?;
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_custom_entry_absent(obs, catalog)
}

pub(crate) fn verify_custom_entry_absent(
    obs: &MachineLibraryObs,
    expected_catalog: MachineSetupCatalogKind,
) -> Result<(), StepError> {
    if obs.catalog_kind != Some(expected_catalog) || obs.entry_present {
        return Err(StepError::Assertion(format!(
            "expected custom {expected_catalog:?} entry absent after delete, got present={}",
            obs.entry_present
        )));
    }
    Ok(())
}

fn given_saved_project_with_custom_tool(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let orig_dia_mm = args.var_num("orig_dia")?;
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    world.surface_command_parity.seeded_orig_dia_mm = Some(orig_dia_mm);
    let _ = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibrarySeedDriftedProject {
            config_dir,
            project_path,
            orig_dia_mm,
            updated_global_dia_mm: None,
        },
    )?;
    Ok(())
}

fn given_global_tool_updated_for_drift(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let new_dia_mm = args.var_num("new_dia")?;
    let orig_dia_mm = world
        .surface_command_parity
        .seeded_orig_dia_mm
        .ok_or_else(|| StepError::MissingState("seeded_orig_dia_mm".into()))?;
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    let _ = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibrarySeedDriftedProject {
            config_dir,
            project_path,
            orig_dia_mm,
            updated_global_dia_mm: Some(new_dia_mm),
        },
    )?;
    Ok(())
}

fn when_update_global_tool_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let new_dia_mm = args.var_num("new_dia")?;
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::LibraryUpdateGlobalToolDia {
            config_dir,
            project_path,
            new_dia_mm,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn then_reopened_project_preserves_dia(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.var_num("orig_dia")?;
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_observed_project_tool_dia(obs, expected)
}

pub(crate) fn verify_observed_project_tool_dia(
    obs: &MachineLibraryObs,
    expected_dia_mm: f64,
) -> Result<(), StepError> {
    let actual = obs
        .observed_project_tool_dia_mm
        .ok_or_else(|| StepError::Assertion("observed project tool diameter missing".into()))?;
    if (actual - expected_dia_mm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected project tool diameter {expected_dia_mm:.3} mm, got {actual:.3} mm"
        )));
    }
    Ok(())
}

fn when_desktop_open_and_confirm_resync(world: &mut BddWorld) -> Result<(), StepError> {
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopOpenDriftedAndResync {
            config_dir,
            project_path,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn given_desktop_project_resynced_on_load(world: &mut BddWorld) -> Result<(), StepError> {
    when_desktop_open_and_confirm_resync(world)
}

fn when_desktop_undo_after_resync(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopUndoAfterDriftResync,
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn when_desktop_open_and_keep_values(world: &mut BddWorld) -> Result<(), StepError> {
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopOpenDriftedAndKeep {
            config_dir,
            project_path,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn then_loaded_desktop_tool_dia_equals(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.var_num("dia")?;
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_observed_project_tool_dia(obs, expected)
}

fn then_dependent_desktop_op_dirty(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_dependent_desktop_op_dirty(obs)
}

pub(crate) fn verify_dependent_desktop_op_dirty(obs: &MachineLibraryObs) -> Result<(), StepError> {
    if !obs.dependent_op_dirty {
        return Err(StepError::Assertion(
            "expected dependent desktop operation to be marked Dirty after drift re-sync".into(),
        ));
    }
    Ok(())
}

fn then_loaded_desktop_zero_pending_history(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_loaded_desktop_zero_pending_history(obs)
}

pub(crate) fn verify_loaded_desktop_zero_pending_history(
    obs: &MachineLibraryObs,
) -> Result<(), StepError> {
    if !obs.drift_prompt_shown || obs.pending_edit_history_len != 0 {
        return Err(StepError::Assertion(format!(
            "expected drift prompt shown and 0 pending edit history entries, got shown={} history_len={}",
            obs.drift_prompt_shown, obs.pending_edit_history_len
        )));
    }
    Ok(())
}

fn when_inspect_drifted_project_non_destructive(world: &mut BddWorld) -> Result<(), StepError> {
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::InspectDriftedProjectNonDestructive {
            config_dir,
            project_path,
        },
    )?;
    if let SurfaceCommandParityOutcome::MachineLibrary(obs) = out {
        world.surface_command_parity.lib_obs = Some(obs);
    }
    Ok(())
}

fn then_non_destructive_drift_identifies_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .lib_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 lib_obs".into()))?;
    verify_non_destructive_drift_identifies_tool(obs)
}

pub(crate) fn verify_non_destructive_drift_identifies_tool(
    obs: &MachineLibraryObs,
) -> Result<(), StepError> {
    let report = obs.drift_report.as_ref().ok_or_else(|| {
        StepError::Assertion("expected non-empty machine_library_drift report".into())
    })?;
    let found = report
        .tool_drifts
        .iter()
        .any(|d| d.tool_id.0 == CUSTOM_GLOBAL_TOOL_ID);
    if !found {
        return Err(StepError::Assertion(format!(
            "expected drifted tool '{}' in drift report, got {:?}",
            CUSTOM_GLOBAL_TOOL_ID, report.tool_drifts
        )));
    }
    Ok(())
}
