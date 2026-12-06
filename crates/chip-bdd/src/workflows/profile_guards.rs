//! Driver-agnostic built-in post-processor & machine profile read-only guard and custom
//! clone/edit/discovery/delete atomic helpers.

use std::path::Path;

use chip_machines::MachineDefinition;
use chip_post::{PostError, PostProfile};

use crate::{
    driver::{BddDriver, DriverMachineProfileAction, DriverPostProfileAction},
    registry::StepError,
};

#[cfg(test)]
use crate::driver::TempWorkspacePool;

/// Outcome of probing built-in post-processor profile read-only guards.
#[derive(Debug)]
pub struct BuiltinPostGuardErrors {
    pub save_builtin_err: Option<PostError>,
    pub delete_builtin_err: Option<PostError>,
    pub shadow_clone_err: Option<PostError>,
}

/// Outcome of probing built-in machine profile read-only guards.
#[derive(Debug)]
pub struct BuiltinMachineGuardErrors {
    pub save_builtin_err: Option<String>,
    pub delete_builtin_err: Option<String>,
    pub shadow_clone_err: Option<String>,
}

/// Combined outcome of [`run_post_profile_guards_and_clone`].
#[cfg(test)]
#[derive(Debug)]
pub struct PostGuardOutcome {
    pub save_builtin_err: Option<PostError>,
    pub delete_builtin_err: Option<PostError>,
    pub shadow_clone_err: Option<PostError>,
    pub reloaded_custom: Option<PostProfile>,
    pub custom_deleted: bool,
}

/// Combined outcome of [`run_machine_profile_guards_and_clone`].
#[cfg(test)]
#[derive(Debug)]
pub struct MachineGuardOutcome {
    pub save_builtin_err: Option<String>,
    pub delete_builtin_err: Option<String>,
    pub shadow_clone_err: Option<String>,
    pub reloaded_custom: Option<MachineDefinition>,
    pub builtin_still_readonly: bool,
}

/// Attempts direct edit, delete, and shadow-clone against `builtin` post profile in `cfg_dir`.
pub(crate) fn probe_builtin_post_profile_guards(
    driver: &mut dyn BddDriver,
    cfg_dir: &Path,
    builtin: &PostProfile,
    custom_decimals: usize,
) -> Result<BuiltinPostGuardErrors, StepError> {
    let save_builtin_err = driver
        .run_post_profile_action(
            cfg_dir,
            DriverPostProfileAction::EditCoordDecimals {
                profile: builtin,
                coord_decimals: custom_decimals,
            },
        )?
        .err();
    let delete_builtin_err = driver
        .run_post_profile_action(cfg_dir, DriverPostProfileAction::Delete { id: &builtin.id })?
        .err();
    let shadow_clone_err = driver
        .run_post_profile_action(
            cfg_dir,
            DriverPostProfileAction::Clone {
                source: builtin,
                target_id: &builtin.id,
                target_name: "Shadow Builtin",
            },
        )?
        .err();
    Ok(BuiltinPostGuardErrors {
        save_builtin_err,
        delete_builtin_err,
        shadow_clone_err,
    })
}

/// Clones `builtin` post profile to `custom_id`, updates `coord_decimals`, and reloads it.
pub(crate) fn clone_and_edit_custom_post_profile(
    driver: &mut dyn BddDriver,
    cfg_dir: &Path,
    builtin: &PostProfile,
    custom_id: &str,
    custom_name: &str,
    custom_decimals: usize,
) -> Result<Option<PostProfile>, StepError> {
    driver
        .run_post_profile_action(
            cfg_dir,
            DriverPostProfileAction::Clone {
                source: builtin,
                target_id: custom_id,
                target_name: custom_name,
            },
        )?
        .map_err(|e| StepError::Execution(format!("clone custom post failed: {e}")))?;

    let cloned = driver
        .list_post_profiles(cfg_dir)?
        .into_iter()
        .find(|p| p.id == custom_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom post '{custom_id}' missing before edit"
            ))
        })?;
    driver
        .run_post_profile_action(
            cfg_dir,
            DriverPostProfileAction::EditCoordDecimals {
                profile: &cloned,
                coord_decimals: custom_decimals,
            },
        )?
        .map_err(|e| StepError::Execution(format!("edit custom post failed: {e}")))?;

    Ok(driver
        .list_post_profiles(cfg_dir)?
        .into_iter()
        .find(|p| p.id == custom_id))
}

/// Deletes `custom_id` from `cfg_dir` and returns `true` when it is no longer listed.
pub(crate) fn delete_custom_post_profile(
    driver: &mut dyn BddDriver,
    cfg_dir: &Path,
    custom_id: &str,
) -> Result<bool, StepError> {
    driver
        .run_post_profile_action(cfg_dir, DriverPostProfileAction::Delete { id: custom_id })?
        .map_err(|e| StepError::Execution(format!("delete custom post failed: {e}")))?;
    Ok(!driver
        .list_post_profiles(cfg_dir)?
        .iter()
        .any(|p| p.id == custom_id))
}

/// Attempts direct edit, delete, and shadow-clone against `builtin` machine profile in `cfg_dir`.
pub(crate) fn probe_builtin_machine_profile_guards(
    driver: &mut dyn BddDriver,
    cfg_dir: &Path,
    builtin: &MachineDefinition,
    new_x_travel_mm: f64,
) -> Result<BuiltinMachineGuardErrors, StepError> {
    let save_builtin_err = driver
        .run_machine_profile_action(
            cfg_dir,
            DriverMachineProfileAction::EditXTravel {
                machine: builtin,
                x_travel_mm: new_x_travel_mm,
            },
        )?
        .err();
    let delete_builtin_err = driver
        .run_machine_profile_action(
            cfg_dir,
            DriverMachineProfileAction::Delete { id: &builtin.id },
        )?
        .err();
    let shadow_clone_err = driver
        .run_machine_profile_action(
            cfg_dir,
            DriverMachineProfileAction::Clone {
                source: builtin,
                target_id: &builtin.id,
                target_name: "Shadow Machine",
            },
        )?
        .err();
    Ok(BuiltinMachineGuardErrors {
        save_builtin_err,
        delete_builtin_err,
        shadow_clone_err,
    })
}

/// Clones `builtin` machine profile to `custom_id`, updates `travel_mm.x_mm`, and reloads all
/// profiles, returning `(builtin_still_readonly, reloaded_custom)`.
pub(crate) fn clone_and_edit_custom_machine_profile(
    driver: &mut dyn BddDriver,
    cfg_dir: &Path,
    builtin: &MachineDefinition,
    custom_id: &str,
    custom_name: &str,
    new_x_travel_mm: f64,
) -> Result<(bool, Option<MachineDefinition>), StepError> {
    driver
        .run_machine_profile_action(
            cfg_dir,
            DriverMachineProfileAction::Clone {
                source: builtin,
                target_id: custom_id,
                target_name: custom_name,
            },
        )?
        .map_err(|e| StepError::Execution(format!("clone custom machine failed: {e}")))?;

    let cloned = driver
        .list_machine_profiles(cfg_dir)?
        .into_iter()
        .find(|m| m.id == custom_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom machine '{custom_id}' missing before edit"
            ))
        })?;
    driver
        .run_machine_profile_action(
            cfg_dir,
            DriverMachineProfileAction::EditXTravel {
                machine: &cloned,
                x_travel_mm: new_x_travel_mm,
            },
        )?
        .map_err(|e| StepError::Execution(format!("edit custom machine failed: {e}")))?;

    let all = driver.list_machine_profiles(cfg_dir)?;
    let builtin_still_readonly = all.iter().any(|m| m.id == builtin.id && m.is_builtin);
    let reloaded_custom = all.into_iter().find(|m| m.id == custom_id);
    Ok((builtin_still_readonly, reloaded_custom))
}

/// Composite helper retained for driver-level unit tests verifying all post guard & clone steps.
#[cfg(test)]
pub(crate) fn run_post_profile_guards_and_clone(
    driver: &mut dyn BddDriver,
    builtin: &PostProfile,
    custom_id: &str,
    custom_name: &str,
    custom_decimals: usize,
) -> Result<PostGuardOutcome, StepError> {
    let mut pool = TempWorkspacePool::default();
    let cfg_dir = pool.alloc_dir("bdd_post_guard")?;
    let errs = probe_builtin_post_profile_guards(driver, &cfg_dir, builtin, custom_decimals)?;
    let reloaded_custom = clone_and_edit_custom_post_profile(
        driver,
        &cfg_dir,
        builtin,
        custom_id,
        custom_name,
        custom_decimals,
    )?;
    let custom_deleted = delete_custom_post_profile(driver, &cfg_dir, custom_id)?;
    Ok(PostGuardOutcome {
        save_builtin_err: errs.save_builtin_err,
        delete_builtin_err: errs.delete_builtin_err,
        shadow_clone_err: errs.shadow_clone_err,
        reloaded_custom,
        custom_deleted,
    })
}

/// Composite helper retained for driver-level unit tests verifying all machine guard & clone steps.
#[cfg(test)]
pub(crate) fn run_machine_profile_guards_and_clone(
    driver: &mut dyn BddDriver,
    builtin: &MachineDefinition,
    custom_id: &str,
    custom_name: &str,
    new_x_travel_mm: f64,
) -> Result<MachineGuardOutcome, StepError> {
    let mut pool = TempWorkspacePool::default();
    let cfg_dir = pool.alloc_dir("bdd_machine_guard")?;
    let errs = probe_builtin_machine_profile_guards(driver, &cfg_dir, builtin, new_x_travel_mm)?;
    let (builtin_still_readonly, reloaded_custom) = clone_and_edit_custom_machine_profile(
        driver,
        &cfg_dir,
        builtin,
        custom_id,
        custom_name,
        new_x_travel_mm,
    )?;
    Ok(MachineGuardOutcome {
        save_builtin_err: errs.save_builtin_err,
        delete_builtin_err: errs.delete_builtin_err,
        shadow_clone_err: errs.shadow_clone_err,
        reloaded_custom,
        builtin_still_readonly,
    })
}
