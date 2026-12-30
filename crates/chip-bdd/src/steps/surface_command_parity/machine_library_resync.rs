//! Typed machine setup library commands, project copy isolation, and load-time drift prompt
//! steps (`behavior/project/machine_library_commands_and_resync.feature`).

use std::path::PathBuf;

use chip_project::create_private_temp_extract_dir;

use super::dispatch_p60;
use crate::{
    driver::surface_command_parity_types::{
        CUSTOM_GLOBAL_TOOL_ID, MachineLibraryObs, SurfaceCommandParityRequest as Req,
    },
    registry::{StepError, StepRegistry},
    steps::params::MachineSetupCatalogKind,
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given("an isolated machine setup library workspace", |w| {
        ensure_isolated_workspace(w).map(|_| ())
    });
    reg.given_template(
        "a custom {catalog:MachineSetupCatalogKind} entry exists in the machine setup library",
        |w: &mut BddWorld, args: &StepArgs| {
            let (config_dir, _) = ensure_isolated_workspace(w)?;
            let catalog = args.param("catalog")?;
            let _ = w.dispatch_surface_command_parity(Req::LibraryCreateCustom {
                config_dir,
                catalog,
            })?;
            Ok(())
        },
    );
    reg.when_template(
        "I create a custom {catalog:MachineSetupCatalogKind} entry via machine setup library commands",
        |w: &mut BddWorld, args: &StepArgs| {
            let (config_dir, _) = ensure_isolated_workspace(w)?;
            dispatch_p60(w, Req::LibraryCreateCustom { config_dir, catalog: args.param("catalog")? })
        },
    );
    reg.then_template(
        "the custom {catalog:MachineSetupCatalogKind} entry is persisted in the machine setup library",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.lib_obs.as_ref(), "p60 lib_obs");
            verify_custom_entry_persisted(obs, args.param("catalog")?)
        },
    );

    reg.when_template(
        "I attempt to mutate a built-in {catalog:MachineSetupCatalogKind} entry via machine setup library commands",
        |w: &mut BddWorld, args: &StepArgs| {
            let (config_dir, _) = ensure_isolated_workspace(w)?;
            dispatch_p60(w, Req::LibraryMutateBuiltin { config_dir, catalog: args.param("catalog")? })
        },
    );
    reg.then_template(
        "the machine setup library rejects the {catalog:MachineSetupCatalogKind} mutation as read-only",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.lib_obs.as_ref(), "p60 lib_obs");
            verify_builtin_mutation_rejected_read_only(obs, args.param("catalog")?)
        },
    );

    reg.when_template(
        "I delete the custom {catalog:MachineSetupCatalogKind} entry via machine setup library commands",
        |w: &mut BddWorld, args: &StepArgs| {
            let (config_dir, _) = ensure_isolated_workspace(w)?;
            dispatch_p60(w, Req::LibraryDeleteCustom { config_dir, catalog: args.param("catalog")? })
        },
    );
    reg.then_template(
        "the custom {catalog:MachineSetupCatalogKind} entry is absent from the machine setup library",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.lib_obs.as_ref(), "p60 lib_obs");
            verify_custom_entry_absent(obs, args.param("catalog")?)
        },
    );

    reg.given_template(
        "a saved project embedding a custom tool of diameter {orig_dia:VarNum} mm",
        |w: &mut BddWorld, args: &StepArgs| {
            let orig_dia_mm = args.var_num("orig_dia")?;
            let (config_dir, project_path) = ensure_isolated_workspace(w)?;
            w.surface_command_parity.seeded_orig_dia_mm = Some(orig_dia_mm);
            let _ = w.dispatch_surface_command_parity(Req::LibrarySeedDriftedProject {
                config_dir,
                project_path,
                orig_dia_mm,
                updated_global_dia_mm: None,
            })?;
            Ok(())
        },
    );
    reg.when_template(
        "I update the custom tool diameter in the global tool library to {new_dia:VarNum} mm",
        |w: &mut BddWorld, args: &StepArgs| {
            let (config_dir, project_path) = ensure_isolated_workspace(w)?;
            dispatch_p60(
                w,
                Req::LibraryUpdateGlobalToolDia {
                    config_dir,
                    project_path,
                    new_dia_mm: args.var_num("new_dia")?,
                },
            )
        },
    );
    reg.then_template(
        "reopening the project preserves its embedded tool diameter of {orig_dia:VarNum} mm",
        then_reopened_project_preserves_dia,
    );

    reg.given_template(
        "the global tool library has updated that custom tool diameter to {new_dia:VarNum} mm",
        |w: &mut BddWorld, args: &StepArgs| {
            let new_dia_mm = args.var_num("new_dia")?;
            let orig_dia_mm = require_state!(
                w.surface_command_parity.seeded_orig_dia_mm,
                "seeded_orig_dia_mm"
            );
            let (config_dir, project_path) = ensure_isolated_workspace(w)?;
            let _ = w.dispatch_surface_command_parity(Req::LibrarySeedDriftedProject {
                config_dir,
                project_path,
                orig_dia_mm,
                updated_global_dia_mm: Some(new_dia_mm),
            })?;
            Ok(())
        },
    );
    reg.when(
        "I open the project on desktop and confirm Re-Sync from Machine Setup",
        when_desktop_open_and_confirm_resync,
    );
    reg.then_template(
        "the loaded desktop project tool diameter equals {dia:VarNum} mm",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.lib_obs.as_ref(), "p60 lib_obs");
            verify_observed_project_tool_dia(obs, args.var_num("dia")?)
        },
    );
    reg.then(
        "the dependent desktop operation is marked out of date",
        then_slot!(surface_command_parity.lib_obs, "p60 lib_obs" => verify_dependent_desktop_op_dirty),
    );

    reg.given(
        "the desktop project has been re-synced from Machine Setup on load",
        when_desktop_open_and_confirm_resync,
    );
    reg.when("I invoke desktop Undo after drift re-sync", |w| {
        dispatch_p60(w, Req::DesktopUndoAfterDriftResync)
    });

    reg.when(
        "I open the project on desktop and choose Keep Project Values",
        |w| {
            let (config_dir, project_path) = ensure_isolated_workspace(w)?;
            dispatch_p60(
                w,
                Req::DesktopOpenDriftedAndKeep {
                    config_dir,
                    project_path,
                },
            )
        },
    );
    reg.then(
        "the loaded desktop project has 0 pending edit history entries",
        then_slot!(surface_command_parity.lib_obs, "p60 lib_obs" => verify_loaded_desktop_zero_pending_history),
    );

    reg.when(
        "I inspect the drifted project for machine setup drift",
        |w| {
            let (config_dir, project_path) = ensure_isolated_workspace(w)?;
            dispatch_p60(
                w,
                Req::InspectDriftedProjectNonDestructive {
                    config_dir,
                    project_path,
                },
            )
        },
    );
    reg.then(
        "the non-destructive drift report identifies the drifted custom tool",
        then_slot!(surface_command_parity.lib_obs, "p60 lib_obs" => verify_non_destructive_drift_identifies_tool),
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

fn when_desktop_open_and_confirm_resync(world: &mut BddWorld) -> Result<(), StepError> {
    let (config_dir, project_path) = ensure_isolated_workspace(world)?;
    dispatch_p60(
        world,
        Req::DesktopOpenDriftedAndResync {
            config_dir,
            project_path,
        },
    )
}

fn then_reopened_project_preserves_dia(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let obs = require_state!(world.surface_command_parity.lib_obs.as_ref(), "p60 lib_obs");
    verify_observed_project_tool_dia(obs, args.var_num("orig_dia")?)
}

pub(crate) fn verify_custom_entry_persisted(
    obs: &MachineLibraryObs,
    expected_catalog: MachineSetupCatalogKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.catalog_kind == Some(expected_catalog) && obs.entry_present && !obs.entry_id.is_empty(),
        "expected custom {expected_catalog:?} entry persisted, got kind={:?} id='{}' present={}",
        obs.catalog_kind,
        obs.entry_id,
        obs.entry_present
    );
    Ok(())
}

pub(crate) fn verify_builtin_mutation_rejected_read_only(
    obs: &MachineLibraryObs,
    expected_catalog: MachineSetupCatalogKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.catalog_kind == Some(expected_catalog) && obs.rejected_read_only,
        "expected built-in {expected_catalog:?} mutation rejected as read-only, got rejected={} msg='{}'",
        obs.rejected_read_only,
        obs.error_message
    );
    Ok(())
}

pub(crate) fn verify_custom_entry_absent(
    obs: &MachineLibraryObs,
    expected_catalog: MachineSetupCatalogKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.catalog_kind == Some(expected_catalog) && !obs.entry_present,
        "expected custom {expected_catalog:?} entry absent after delete, got present={}",
        obs.entry_present
    );
    Ok(())
}

pub(crate) fn verify_observed_project_tool_dia(
    obs: &MachineLibraryObs,
    expected_dia_mm: f64,
) -> Result<(), StepError> {
    let actual = require_step!(
        obs.observed_project_tool_dia_mm,
        "observed project tool diameter missing"
    );
    ensure_approx_eq!(
        actual,
        expected_dia_mm,
        1e-3,
        "expected project tool diameter {expected_dia_mm:.3} mm, got {actual:.3} mm"
    );
    Ok(())
}

define_capture_verifiers! {
    pub(crate) fn verify_dependent_desktop_op_dirty(obs: &MachineLibraryObs) =>
        obs.dependent_op_dirty,
        "expected dependent desktop operation to be marked Dirty after drift re-sync";
    pub(crate) fn verify_loaded_desktop_zero_pending_history(obs: &MachineLibraryObs) =>
        obs.drift_prompt_shown && obs.pending_edit_history_len == 0,
        "expected drift prompt shown and 0 pending edit history entries, got shown={} history_len={}",
        obs.drift_prompt_shown, obs.pending_edit_history_len;
}

pub(crate) fn verify_non_destructive_drift_identifies_tool(
    obs: &MachineLibraryObs,
) -> Result<(), StepError> {
    let report = require_step!(
        obs.drift_report.as_ref(),
        "expected non-empty machine_library_drift report"
    );
    let found = report
        .tool_drifts
        .iter()
        .any(|d| d.tool_id.0 == CUSTOM_GLOBAL_TOOL_ID);
    ensure_step!(
        found,
        "expected drifted tool '{}' in drift report, got {:?}",
        CUSTOM_GLOBAL_TOOL_ID,
        report.tool_drifts
    );
    Ok(())
}
