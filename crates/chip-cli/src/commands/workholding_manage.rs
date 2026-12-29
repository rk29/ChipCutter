//! CLI subcommands for editing, duplicating, reordering, and configuring auto-avoid on
//! Setup workholding fixtures (`workholding edit`, `duplicate`, `reorder`, `set-auto-avoid`).
//!
//! All argument structs are boxed inside [`crate::cli::WorkholdingCommands`] and every command
//! entry point is marked `#[inline(never)]` to preserve the Windows `768 KiB` CLI parser stack
//! guard.

use std::path::PathBuf;

use chip_cam::{FixtureBody, FixtureKind, Setup};
use chip_math::{EvalContext, ParamLength};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use clap::Args;
use serde::Serialize;

use crate::io::CliExitCode;

use super::{
    author_util::{
        dest_index_to_slot, find_setup_index, load_json_arg, merge_json_value, parse_f64_vec3,
        parse_param_vec2, parse_param_vec3, print_json, save_project_to_dest,
    },
    workholding::parse_z_ref,
};

#[derive(Debug, Args)]
pub struct EditFixtureArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target fixture ID, name, or 0-based index to edit.
    #[arg(long)]
    pub id: String,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional new display name for the fixture.
    #[arg(long)]
    pub name: Option<String>,
    /// Enable or disable the fixture (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Safety clearance margin halo (`mm`).
    #[arg(long)]
    pub clearance: Option<f64>,
    /// Permitted sacrificial overcut depth (`mm`).
    #[arg(long)]
    pub allowed_overcut: Option<f64>,
    /// Optional pose offset (`x,y,z` for `ImportedModel`/`BoxKeepOut`, or `x,y` for `ToeClamp`/`VBlock`/`SetupBlock123`/`FixturePlate`/`CylinderKeepOut`).
    #[arg(long, allow_hyphen_values = true)]
    pub offset: Option<String>,
    /// Optional Euler XYZ rotation `rx,ry,rz` (`deg`) for `ImportedModel` fixtures.
    #[arg(long, allow_hyphen_values = true)]
    pub rotate: Option<String>,
    /// Optional planar yaw rotation (`deg`) for `ToeClamp`, `BoxKeepOut`, or `SetupBlock123`.
    #[arg(long, allow_hyphen_values = true)]
    pub yaw: Option<f64>,
    /// Optional Z datum reference (`stock_top`, `stock_bottom`, `wcs_origin`).
    #[arg(long)]
    pub z_ref: Option<String>,
    /// Optional signed Z offset from Z datum (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub z_offset: Option<f64>,
    /// Optional partial or full `FixtureKind` JSON patch (inline or `@file.json`).
    #[arg(long)]
    pub kind_json: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DuplicateFixtureArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Source fixture ID, name, or 0-based index to duplicate.
    #[arg(long)]
    pub id: String,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ReorderFixtureArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target fixture ID, name, or 0-based index to move.
    #[arg(long)]
    pub id: String,
    /// Destination 0-based index within the Setup's fixture list.
    #[arg(long)]
    pub to: usize,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SetAutoAvoidArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Enable or disable automatic rapid-lift fixture avoidance on the Setup (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set)]
    pub enabled: bool,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

pub(crate) fn find_fixture_index(setup: &Setup, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if raw.is_empty() {
        return Err("fixture filter must not be empty".to_string());
    }
    setup
        .fixtures
        .iter()
        .position(|f| f.id.eq_ignore_ascii_case(raw) || f.name.eq_ignore_ascii_case(raw))
        .or_else(|| {
            raw.parse::<usize>()
                .ok()
                .filter(|&i| i < setup.fixtures.len())
        })
        .ok_or_else(|| format!("fixture '{raw}' not found in setup '{}'", setup.id))
}

fn apply_fixture_edits(
    fixture: &mut FixtureBody,
    args: &EditFixtureArgs,
    ctx: &EvalContext,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(ref name) = args.name {
        fixture.name = name.clone();
    }
    if let Some(enabled) = args.enabled {
        fixture.enabled = enabled;
    }
    if let Some(clearance) = args.clearance {
        fixture.clearance_margin = ParamLength::from_mm(clearance);
    }
    if let Some(overcut) = args.allowed_overcut {
        fixture.allowed_overcut = ParamLength::from_mm(overcut);
    }
    if let Some(ref raw_json) = args.kind_json {
        let patch = load_json_arg(raw_json)?;
        let mut kind_val = serde_json::to_value(&fixture.kind)?;
        merge_json_value(&mut kind_val, patch);
        fixture.kind = serde_json::from_value::<FixtureKind>(kind_val)?;
    }
    if let Some(ref raw_offset) = args.offset {
        match &mut fixture.kind {
            FixtureKind::ImportedModel { offset_wcs, .. } => {
                *offset_wcs = parse_param_vec3(raw_offset, ctx)?;
            }
            FixtureKind::BoxKeepOut { center_wcs, .. } => {
                *center_wcs = parse_param_vec3(raw_offset, ctx)?;
            }
            FixtureKind::ToeClamp { anchor_xy, .. } => {
                *anchor_xy = parse_param_vec2(raw_offset, ctx)?;
            }
            FixtureKind::CylinderKeepOut { center_xy_wcs, .. } => {
                *center_xy_wcs = parse_param_vec2(raw_offset, ctx)?;
            }
            FixtureKind::FixturePlate { origin_xy_wcs, .. } => {
                *origin_xy_wcs = parse_param_vec2(raw_offset, ctx)?;
            }
            FixtureKind::VBlock(spec) => {
                spec.center_offset_xy = parse_param_vec2(raw_offset, ctx)?;
            }
            FixtureKind::SetupBlock123(spec) => {
                spec.anchor_xy = parse_param_vec2(raw_offset, ctx)?;
            }
            other => {
                return Err(format!(
                    "--offset is not supported on {} fixtures (use --kind-json)",
                    other.short_badge()
                )
                .into());
            }
        }
    }
    if let Some(ref raw_rot) = args.rotate {
        match &mut fixture.kind {
            FixtureKind::ImportedModel { rotate_deg, .. } => {
                *rotate_deg = parse_f64_vec3(raw_rot)?;
            }
            other => {
                return Err(format!(
                    "--rotate is only supported on ImportedModel fixtures (got {})",
                    other.short_badge()
                )
                .into());
            }
        }
    }
    if let Some(yaw) = args.yaw {
        match &mut fixture.kind {
            FixtureKind::ToeClamp { yaw_deg, .. } | FixtureKind::BoxKeepOut { yaw_deg, .. } => {
                *yaw_deg = yaw;
            }
            FixtureKind::SetupBlock123(spec) => {
                spec.yaw_deg = yaw;
            }
            other => {
                return Err(
                    format!("--yaw is not supported on {} fixtures", other.short_badge()).into(),
                );
            }
        }
    }
    if let Some(ref raw_z_ref) = args.z_ref {
        let parsed = parse_z_ref(raw_z_ref)?;
        match &mut fixture.kind {
            FixtureKind::ToeClamp { z_reference, .. } => *z_reference = parsed,
            FixtureKind::Spoilboard { z_top_ref, .. }
            | FixtureKind::FixturePlate { z_top_ref, .. } => *z_top_ref = parsed,
            FixtureKind::VBlock(spec) => spec.z_ref = parsed,
            FixtureKind::ParallelsPair(spec) => spec.z_top_ref = parsed,
            FixtureKind::SetupBlock123(spec) => spec.z_ref = parsed,
            other => {
                return Err(format!(
                    "--z-ref is not supported on {} fixtures",
                    other.short_badge()
                )
                .into());
            }
        }
    }
    if let Some(z_off) = args.z_offset {
        let z_len = ParamLength::from_mm(z_off);
        match &mut fixture.kind {
            FixtureKind::ToeClamp { z_offset, .. }
            | FixtureKind::Spoilboard { z_offset, .. }
            | FixtureKind::FixturePlate { z_offset, .. } => *z_offset = z_len,
            FixtureKind::VBlock(spec) => spec.z_offset = z_len,
            FixtureKind::ParallelsPair(spec) => spec.z_offset = z_len,
            FixtureKind::SetupBlock123(spec) => spec.z_offset = z_len,
            other => {
                return Err(format!(
                    "--z-offset is not supported on {} fixtures",
                    other.short_badge()
                )
                .into());
            }
        }
    }
    Ok(())
}

#[inline(never)]
pub fn run_workholding_edit(
    args: EditFixtureArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let f_idx = find_fixture_index(&proj.setups[s_idx], &args.id)?;
    let ctx = EvalContext::new(proj.display_units);

    let mut updated = proj.setups[s_idx].fixtures[f_idx].clone();
    apply_fixture_edits(&mut updated, &args, &ctx)?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::FixtureUpdated {
        setup_id,
        fixture_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::UpdateFixture {
        setup_idx: s_idx,
        fixture_idx: f_idx,
        fixture: Box::new(updated),
        undo_label: Some("CLI Edit Workholding Fixture".to_string()),
    })?
    else {
        return Err("unexpected command outcome for UpdateFixture".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let saved = &proj.setups[s_idx].fixtures[f_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_index: usize,
            setup_id: String,
            fixture_index: usize,
            fixture_id: String,
            fixture_name: String,
            kind: String,
            enabled: bool,
            clearance_margin_mm: f64,
            allowed_overcut_mm: f64,
            changed: bool,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_index: s_idx,
            setup_id,
            fixture_index: f_idx,
            fixture_id,
            fixture_name: saved.name.clone(),
            kind: saved.kind.short_badge().to_string(),
            enabled: saved.enabled,
            clearance_margin_mm: saved.clearance_margin.value_mm,
            allowed_overcut_mm: saved.allowed_overcut.value_mm,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated fixture '{}' ({}) in setup '{}' (changed={changed}) -> {}",
            saved.id,
            saved.name,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_duplicate(
    args: DuplicateFixtureArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let f_idx = find_fixture_index(&proj.setups[s_idx], &args.id)?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::FixtureDuplicated {
        setup_id,
        source_idx,
        new_idx,
        new_fixture_id,
        new_name,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::DuplicateFixture {
        setup_idx: s_idx,
        fixture_idx: f_idx,
    })?
    else {
        return Err("unexpected command outcome for DuplicateFixture".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let kind = proj.setups[s_idx].fixtures[new_idx]
        .kind
        .short_badge()
        .to_string();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_index: usize,
            setup_id: String,
            source_index: usize,
            fixture_index: usize,
            fixture_id: String,
            fixture_name: String,
            kind: String,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_index: s_idx,
            setup_id,
            source_index: source_idx,
            fixture_index: new_idx,
            fixture_id: new_fixture_id,
            fixture_name: new_name,
            kind,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Duplicated fixture #{source_idx} -> #{new_idx} '{}' ({}) in setup '{}' -> {}",
            new_fixture_id,
            new_name,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_reorder(
    args: ReorderFixtureArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;
    let from_idx = find_fixture_index(&proj.setups[s_idx], &args.id)?;
    let len = proj.setups[s_idx].fixtures.len();
    let to_slot = dest_index_to_slot(len, from_idx, args.to)?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::FixtureReordered {
        setup_id,
        to_idx,
        changed,
        ..
    } = session.execute(ProjectCommand::ReorderFixture {
        setup_idx: s_idx,
        from_idx,
        to_slot,
    })?
    else {
        return Err("unexpected command outcome for ReorderFixture".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let fixture_order: Vec<String> = proj.setups[s_idx]
        .fixtures
        .iter()
        .map(|f| f.id.clone())
        .collect();
    let moved_id = proj.setups[s_idx].fixtures[to_idx].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_index: usize,
            setup_id: String,
            fixture_id: String,
            from_index: usize,
            to_index: usize,
            changed: bool,
            fixture_order: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_index: s_idx,
            setup_id,
            fixture_id: moved_id,
            from_index: from_idx,
            to_index: to_idx,
            changed,
            fixture_order,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Reordered fixture '{}' from #{from_idx} to #{to_idx} in setup '{}' -> {}",
            moved_id,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_workholding_set_auto_avoid(
    args: SetAutoAvoidArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let s_idx = find_setup_index(&proj, args.setup.as_deref())?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SetupAutoAvoidFixturesUpdated {
        setup_id,
        enabled,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::SetSetupAutoAvoidFixtures {
        setup_idx: s_idx,
        enabled: args.enabled,
    })?
    else {
        return Err("unexpected command outcome for SetSetupAutoAvoidFixtures".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_index: usize,
            setup_id: String,
            auto_avoid_fixtures_on_rapids: bool,
            changed: bool,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_index: s_idx,
            setup_id,
            auto_avoid_fixtures_on_rapids: enabled,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Set auto_avoid_fixtures_on_rapids={enabled} on setup '{}' (changed={changed}) -> {}",
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
