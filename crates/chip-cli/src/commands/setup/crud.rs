//! Setup listing and structural lifecycle commands (`list`, `add`, `duplicate`, `remove`, `reorder`).

use chip_cam::RotaryDriveMode;
use chip_project::{
    ProjectDocument, add_setup_in_project, duplicate_setup_in_project,
    move_setup_to_slot_in_project,
};
use serde::Serialize;

use super::args::{
    SetupAddArgs, SetupDuplicateArgs, SetupListArgs, SetupRemoveArgs, SetupReorderArgs,
};
use crate::{
    commands::{
        author_util::{
            dest_index_to_slot, find_setup_index, parse_wcs_slot, print_json, save_project_to_dest,
        },
        load_project_or_chipz,
    },
    io::CliExitCode,
};

#[inline(never)]
pub fn run_setup_list(args: SetupListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;

    #[derive(Serialize)]
    struct Row {
        index: usize,
        id: String,
        name: String,
        wcs_slot: String,
        post_profile: String,
        stock_kind: String,
        rotary_mode: RotaryDriveMode,
        operation_count: usize,
        fixture_count: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        carryover_from_setup_id: Option<String>,
    }

    let rows: Vec<Row> = proj
        .setups
        .iter()
        .enumerate()
        .map(|(idx, s)| Row {
            index: idx,
            id: s.id.clone(),
            name: s.name.clone(),
            wcs_slot: s.wcs_slot.short_code().to_string(),
            post_profile: s.post_profile.clone(),
            stock_kind: s.stock.kind_label().to_string(),
            rotary_mode: s.rotary.mode,
            operation_count: s.operations.len(),
            fixture_count: s.fixtures.len(),
            carryover_from_setup_id: s.carryover_from_setup_id.clone(),
        })
        .collect();

    if args.json {
        print_json(&rows)?;
    } else {
        crate::cli_println!("=== Setups in '{}' ({}) ===", proj.project_name, rows.len());
        for r in &rows {
            crate::cli_println!(
                "  #{}: [{}] {} | {} | post={} | {} | {} op(s), {} fixture(s)",
                r.index,
                r.id,
                r.name,
                r.wcs_slot,
                r.post_profile,
                r.stock_kind,
                r.operation_count,
                r.fixture_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_add(args: SetupAddArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (new_idx, _) = add_setup_in_project(&mut proj);
    if let Some(id) = args.id {
        if id.trim().is_empty() {
            return Err("--id must not be empty".into());
        }
        if proj
            .setups
            .iter()
            .enumerate()
            .any(|(i, s)| i != new_idx && s.id == id)
        {
            return Err(format!("setup ID '{id}' already exists").into());
        }
        proj.setups[new_idx].id = id;
    }
    if let Some(name) = args.name {
        proj.setups[new_idx].name = name;
    }
    if let Some(slot) = args.wcs_slot {
        proj.setups[new_idx].wcs_slot = parse_wcs_slot(&slot)?;
    }
    if let Some(post) = args.post {
        proj.setups[new_idx].post_profile = post;
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let s = &proj.setups[new_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            index: usize,
            id: String,
            name: String,
            wcs_slot: String,
            post_profile: String,
            output_path: String,
        }
        print_json(&Resp {
            index: new_idx,
            id: s.id.clone(),
            name: s.name.clone(),
            wcs_slot: s.wcs_slot.short_code().to_string(),
            post_profile: s.post_profile.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added setup #{new_idx} '{}' ({}, {}) -> {}",
            s.id,
            s.name,
            s.wcs_slot.short_code(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_duplicate(
    args: SetupDuplicateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let src_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let new_idx =
        duplicate_setup_in_project(&mut proj, src_idx).ok_or("failed to duplicate setup")?;
    if let Some(name) = args.name {
        proj.setups[new_idx].name = name;
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let s = &proj.setups[new_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            source_index: usize,
            index: usize,
            id: String,
            name: String,
            output_path: String,
        }
        print_json(&Resp {
            source_index: src_idx,
            index: new_idx,
            id: s.id.clone(),
            name: s.name.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Duplicated setup #{src_idx} -> #{new_idx} '{}' ({}) in {}",
            s.id,
            s.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_remove(args: SetupRemoveArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    if proj.setups.len() <= 1 {
        return Err("cannot remove the last remaining setup in a project".into());
    }
    let idx = find_setup_index(&proj, Some(&args.setup))?;
    let removed = proj.setups.remove(idx);
    // Clear any downstream carryover references to the removed setup
    for s in &mut proj.setups {
        if s.carryover_from_setup_id.as_deref() == Some(removed.id.as_str()) {
            s.carryover_from_setup_id = None;
            for op in &mut s.operations {
                op.mark_dirty();
            }
        }
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            removed_id: String,
            removed_name: String,
            remaining_setups: usize,
            output_path: String,
        }
        print_json(&Resp {
            removed_id: removed.id,
            removed_name: removed.name,
            remaining_setups: proj.setups.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed setup '{}' ({}) from {}",
            removed.id,
            removed.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_reorder(
    args: SetupReorderArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let from_idx = find_setup_index(&proj, Some(&args.setup))?;
    let slot = dest_index_to_slot(proj.setups.len(), from_idx, args.to)?;
    let new_idx = move_setup_to_slot_in_project(&mut proj, from_idx, slot).unwrap_or(from_idx);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let order: Vec<String> = proj.setups.iter().map(|s| s.id.clone()).collect();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            from_index: usize,
            to_index: usize,
            setup_order: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[new_idx].id.clone(),
            from_index: from_idx,
            to_index: new_idx,
            setup_order: order,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Reordered setup '{}' from #{from_idx} to #{new_idx} -> {}",
            proj.setups[new_idx].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
