//! Driver-agnostic built-in post-processor & machine profile read-only guard and custom
//! clone/edit/discovery/delete workflows.

use chip_machines::MachineDefinition;
use chip_post::{PostError, PostProfile};

use crate::{
    driver::{BddDriver, DriverMachineProfileAction, DriverPostProfileAction, TempWorkspacePool},
    registry::StepError,
};

/// Outcome of [`run_post_profile_guards_and_clone`].
#[derive(Debug)]
pub struct PostGuardOutcome {
    pub save_builtin_err: Option<PostError>,
    pub delete_builtin_err: Option<PostError>,
    pub shadow_clone_err: Option<PostError>,
    pub reloaded_custom: Option<PostProfile>,
    pub custom_deleted: bool,
}

/// Outcome of [`run_machine_profile_guards_and_clone`].
#[derive(Debug)]
pub struct MachineGuardOutcome {
    pub save_builtin_err: Option<String>,
    pub delete_builtin_err: Option<String>,
    pub shadow_clone_err: Option<String>,
    pub reloaded_custom: Option<MachineDefinition>,
    pub builtin_still_readonly: bool,
}

/// Verifies read-only guards on `builtin` post profile plus cloning, editing, discovery, and
/// deletion in an isolated config directory.
pub(crate) fn run_post_profile_guards_and_clone(
    driver: &mut dyn BddDriver,
    builtin: &PostProfile,
    custom_id: &str,
    custom_name: &str,
    custom_decimals: usize,
) -> Result<PostGuardOutcome, StepError> {
    let mut pool = TempWorkspacePool::default();
    let cfg_dir = pool.alloc_dir("bdd_post_guard")?;

    let save_builtin_err = driver
        .run_post_profile_action(
            &cfg_dir,
            DriverPostProfileAction::EditCoordDecimals {
                profile: builtin,
                coord_decimals: custom_decimals,
            },
        )?
        .err();
    let delete_builtin_err = driver
        .run_post_profile_action(
            &cfg_dir,
            DriverPostProfileAction::Delete { id: &builtin.id },
        )?
        .err();
    let shadow_clone_err = driver
        .run_post_profile_action(
            &cfg_dir,
            DriverPostProfileAction::Clone {
                source: builtin,
                target_id: &builtin.id,
                target_name: "Shadow Builtin",
            },
        )?
        .err();

    driver
        .run_post_profile_action(
            &cfg_dir,
            DriverPostProfileAction::Clone {
                source: builtin,
                target_id: custom_id,
                target_name: custom_name,
            },
        )?
        .map_err(|e| StepError::Execution(format!("clone custom post failed: {e}")))?;

    let cloned = driver
        .list_post_profiles(&cfg_dir)?
        .into_iter()
        .find(|p| p.id == custom_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom post '{custom_id}' missing before edit"
            ))
        })?;
    driver
        .run_post_profile_action(
            &cfg_dir,
            DriverPostProfileAction::EditCoordDecimals {
                profile: &cloned,
                coord_decimals: custom_decimals,
            },
        )?
        .map_err(|e| StepError::Execution(format!("edit custom post failed: {e}")))?;

    let reloaded_custom = driver
        .list_post_profiles(&cfg_dir)?
        .into_iter()
        .find(|p| p.id == custom_id);

    driver
        .run_post_profile_action(&cfg_dir, DriverPostProfileAction::Delete { id: custom_id })?
        .map_err(|e| StepError::Execution(format!("delete custom post failed: {e}")))?;
    let custom_deleted = !driver
        .list_post_profiles(&cfg_dir)?
        .iter()
        .any(|p| p.id == custom_id);

    Ok(PostGuardOutcome {
        save_builtin_err,
        delete_builtin_err,
        shadow_clone_err,
        reloaded_custom,
        custom_deleted,
    })
}

/// Verifies read-only guards on `builtin` machine profile plus cloning, editing, and discovery
/// in an isolated config directory.
pub(crate) fn run_machine_profile_guards_and_clone(
    driver: &mut dyn BddDriver,
    builtin: &MachineDefinition,
    custom_id: &str,
    custom_name: &str,
    new_x_travel_mm: f64,
) -> Result<MachineGuardOutcome, StepError> {
    let mut pool = TempWorkspacePool::default();
    let cfg_dir = pool.alloc_dir("bdd_machine_guard")?;

    let save_builtin_err = driver
        .run_machine_profile_action(
            &cfg_dir,
            DriverMachineProfileAction::EditXTravel {
                machine: builtin,
                x_travel_mm: new_x_travel_mm,
            },
        )?
        .err();
    let delete_builtin_err = driver
        .run_machine_profile_action(
            &cfg_dir,
            DriverMachineProfileAction::Delete { id: &builtin.id },
        )?
        .err();
    let shadow_clone_err = driver
        .run_machine_profile_action(
            &cfg_dir,
            DriverMachineProfileAction::Clone {
                source: builtin,
                target_id: &builtin.id,
                target_name: "Shadow Machine",
            },
        )?
        .err();

    driver
        .run_machine_profile_action(
            &cfg_dir,
            DriverMachineProfileAction::Clone {
                source: builtin,
                target_id: custom_id,
                target_name: custom_name,
            },
        )?
        .map_err(|e| StepError::Execution(format!("clone custom machine failed: {e}")))?;

    let cloned = driver
        .list_machine_profiles(&cfg_dir)?
        .into_iter()
        .find(|m| m.id == custom_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom machine '{custom_id}' missing before edit"
            ))
        })?;
    driver
        .run_machine_profile_action(
            &cfg_dir,
            DriverMachineProfileAction::EditXTravel {
                machine: &cloned,
                x_travel_mm: new_x_travel_mm,
            },
        )?
        .map_err(|e| StepError::Execution(format!("edit custom machine failed: {e}")))?;

    let all = driver.list_machine_profiles(&cfg_dir)?;
    let builtin_still_readonly = all.iter().any(|m| m.id == builtin.id && m.is_builtin);
    let reloaded_custom = all.into_iter().find(|m| m.id == custom_id);

    Ok(MachineGuardOutcome {
        save_builtin_err,
        delete_builtin_err,
        shadow_clone_err,
        reloaded_custom,
        builtin_still_readonly,
    })
}
