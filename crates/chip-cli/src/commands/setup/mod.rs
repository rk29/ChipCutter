//! `chipcutter setup` — Setup creation, inspection, stock, WCS, model pose, rotary, post, and target body authoring
//! (`list`, `inspect`, `add`, `duplicate`, `remove`, `reorder`, `rename`, `set-stock`, `set-wcs`, `set-model-pose`,
//! `set-rotary`, `set-post`, `set-target-bodies`).

mod args;
mod crud;
mod inspect;
mod nesting_patterns;
mod pose_rotary;
mod stock_wcs;
#[cfg(test)]
mod tests;

pub use args::{
    SetupAddArgs, SetupAlignPartsArgs, SetupArrangePartsArgs, SetupCommands, SetupDuplicateArgs,
    SetupInspectArgs, SetupListArgs, SetupListPartsArgs, SetupNestSheetArgs, SetupPatternPartsArgs,
    SetupRemoveArgs, SetupRenameArgs, SetupReorderArgs, SetupSetModelPoseArgs,
    SetupSetPartPoseArgs, SetupSetPostArgs, SetupSetRotaryArgs, SetupSetStockArgs,
    SetupSetTargetBodiesArgs, SetupSetWcsArgs,
};
pub use crud::{
    run_setup_add, run_setup_duplicate, run_setup_list, run_setup_remove, run_setup_rename,
    run_setup_reorder,
};
pub use inspect::{run_setup_inspect, run_setup_list_parts};
pub use nesting_patterns::{run_setup_nest_sheet, run_setup_pattern_parts};
pub use pose_rotary::{
    run_setup_align_parts, run_setup_arrange_parts, run_setup_set_model_pose,
    run_setup_set_part_pose, run_setup_set_post, run_setup_set_rotary, run_setup_set_target_bodies,
};
pub use stock_wcs::{run_setup_set_stock, run_setup_set_wcs};

use chip_math::DVec3;
use chip_project::ProjectDocument;

use crate::io::CliExitCode;

pub(super) fn mark_setup_and_carryover_dirty(proj: &mut ProjectDocument, setup_idx: usize) {
    let changed_id = proj.setups[setup_idx].id.clone();
    for op in &mut proj.setups[setup_idx].operations {
        op.mark_dirty();
    }
    for s in &mut proj.setups {
        if s.carryover_from_setup_id.as_deref() == Some(changed_id.as_str()) {
            for op in &mut s.operations {
                op.mark_dirty();
            }
        }
    }
}

pub(super) fn parse_vec3_csv(
    raw: &str,
    flag_name: &str,
) -> Result<DVec3, Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(format!("invalid {flag_name} '{raw}'; expected 'x,y,z'").into());
    }
    let x: f64 = parts[0]
        .parse()
        .map_err(|_| format!("invalid X component '{}' in {flag_name}", parts[0]))?;
    let y: f64 = parts[1]
        .parse()
        .map_err(|_| format!("invalid Y component '{}' in {flag_name}", parts[1]))?;
    let z: f64 = parts[2]
        .parse()
        .map_err(|_| format!("invalid Z component '{}' in {flag_name}", parts[2]))?;
    let v = DVec3::new(x, y, z);
    if !v.is_finite() {
        return Err(format!("{flag_name} components must be finite").into());
    }
    Ok(v)
}

#[inline(never)]
pub fn dispatch_setup(cmd: SetupCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        SetupCommands::List(args) => run_setup_list(*args),
        SetupCommands::Inspect(args) => run_setup_inspect(*args),
        SetupCommands::ListParts(args) => run_setup_list_parts(*args),
        SetupCommands::Add(args) => run_setup_add(*args),
        SetupCommands::Duplicate(args) => run_setup_duplicate(*args),
        SetupCommands::Remove(args) => run_setup_remove(*args),
        SetupCommands::Reorder(args) => run_setup_reorder(*args),
        SetupCommands::Rename(args) => run_setup_rename(*args),
        SetupCommands::SetStock(args) => run_setup_set_stock(*args),
        SetupCommands::SetWcs(args) => run_setup_set_wcs(*args),
        SetupCommands::SetModelPose(args) => run_setup_set_model_pose(*args),
        SetupCommands::SetPartPose(args) => run_setup_set_part_pose(*args),
        SetupCommands::ArrangeParts(args) => run_setup_arrange_parts(*args),
        SetupCommands::AlignParts(args) => run_setup_align_parts(*args),
        SetupCommands::PatternParts(args) => run_setup_pattern_parts(*args),
        SetupCommands::NestSheet(args) => run_setup_nest_sheet(*args),
        SetupCommands::SetRotary(args) => run_setup_set_rotary(*args),
        SetupCommands::SetPost(args) => run_setup_set_post(*args),
        SetupCommands::SetTargetBodies(args) => run_setup_set_target_bodies(*args),
    }
}
