//! `chipcutter keepout` — Shared Avoid / Keep-Out region authoring
//! (`list`, `add`, `edit`, `remove`, `link`, `unlink`, `apply-to-setup`, `promote`, `detach`, `reorder`).

use std::path::PathBuf;

use chip_cam::{FixtureBody, FixtureKind, SharedAvoidRegion};
use chip_math::{DVec3, EvalContext, ParamLength};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            GeometrySelectionQuery, build_geometry_selections, dest_index_to_slot,
            find_avoid_index, find_op_indices, find_setup_index, parse_param_length_deferred,
            print_json, save_project_to_dest, split_csv,
        },
        load_project_or_chipz, load_setup_cad_doc,
    },
    io::CliExitCode,
};

#[derive(Debug, Subcommand)]
pub enum KeepoutCommands {
    /// List all reusable Shared Avoid / Keep-Out regions in a project.
    List(Box<KeepoutListArgs>),
    /// Add a named Shared Avoid / Keep-Out region (from sketch, CAD face/edge/hole, fixture IDs, or a 3D box).
    Add(Box<KeepoutAddArgs>),
    /// Edit a Shared Avoid / Keep-Out region's name, clearances, geometry, or suppressed state.
    Edit(Box<KeepoutEditArgs>),
    /// Delete a Shared Avoid / Keep-Out region and prune references across all operations.
    Remove(Box<KeepoutRemoveArgs>),
    /// Link a Shared Avoid / Keep-Out region to an operation.
    Link(Box<KeepoutLinkArgs>),
    /// Unlink a Shared Avoid / Keep-Out region from an operation.
    Unlink(Box<KeepoutLinkArgs>),
    /// Apply a Shared Keep-Out region and/or `avoid_all_fixtures` across every operation in a Setup.
    #[command(name = "apply-to-setup")]
    ApplyToSetup(Box<KeepoutApplyToSetupArgs>),
    /// Promote an operation's local keep-out geometry/fixtures into a reusable Shared Keep-Out region and link it.
    Promote(Box<KeepoutPromoteArgs>),
    /// Copy a linked Shared Keep-Out region into an operation's local avoid list and unlink the shared region.
    Detach(Box<KeepoutDetachArgs>),
    /// Reorder a Shared Keep-Out region to a destination 0-based index in the project list.
    Reorder(Box<KeepoutReorderArgs>),
}

#[derive(Debug, Args)]
pub struct KeepoutListArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct KeepoutAddArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Display name for the keep-out region.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional explicit keep-out ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Comma-separated sketch specs (`<sk>`, `<sk>:<sublayer>`, `<sk>/region/<id>`, `<sk>/entity/<id>`).
    #[arg(long)]
    pub sketches: Option<String>,
    /// Comma-separated 3D planar face IDs.
    #[arg(long)]
    pub faces: Option<String>,
    /// Comma-separated 3D closed loop edge IDs.
    #[arg(long)]
    pub edges: Option<String>,
    /// Comma-separated 3D cylindrical hole face IDs.
    #[arg(long)]
    pub holes: Option<String>,
    /// Comma-separated existing Setup fixture IDs to include in this keep-out region.
    #[arg(long)]
    pub fixtures: Option<String>,
    /// Optional 3D keep-out box `cx,cy,cz,sx,sy,sz` (`mm` in Setup WCS; creates a `BoxKeepOut` fixture on `--setup` and binds it).
    #[arg(long = "box", allow_hyphen_values = true)]
    pub box_spec: Option<String>,
    /// Target Setup for `--box` fixture creation (defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional yaw rotation in degrees for `--box`.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub yaw: f64,
    /// Optional radial clearance override (`mm` or expression).
    #[arg(long)]
    pub radial_clearance: Option<String>,
    /// Optional axial clearance override (`mm` or expression).
    #[arg(long)]
    pub axial_clearance: Option<String>,
    /// Create the keep-out region initially suppressed.
    #[arg(long)]
    pub suppressed: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct KeepoutEditArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target keep-out region (ID, name, or 0-based index).
    #[arg(long)]
    pub id: String,
    /// Rename keep-out region.
    #[arg(long)]
    pub name: Option<String>,
    /// Set or clear (`none`) radial clearance override (`mm` or expression).
    #[arg(long)]
    pub radial_clearance: Option<String>,
    /// Set or clear (`none`) axial clearance override (`mm` or expression).
    #[arg(long)]
    pub axial_clearance: Option<String>,
    /// Set suppressed flag (`true` or `false`).
    #[arg(long)]
    pub suppressed: Option<bool>,
    /// Comma-separated sketch specs to add.
    #[arg(long)]
    pub sketches: Option<String>,
    /// Comma-separated 3D planar face IDs to add.
    #[arg(long)]
    pub faces: Option<String>,
    /// Comma-separated 3D edge loop IDs to add.
    #[arg(long)]
    pub edges: Option<String>,
    /// Comma-separated 3D hole face IDs to add.
    #[arg(long)]
    pub holes: Option<String>,
    /// Comma-separated fixture IDs to add.
    #[arg(long)]
    pub fixtures: Option<String>,
    /// Clear existing selections and fixture IDs before applying additions.
    #[arg(long)]
    pub clear_geometry: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct KeepoutRemoveArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target keep-out region (ID, name, or 0-based index).
    #[arg(long)]
    pub id: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct KeepoutLinkArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target keep-out region (ID, name, or 0-based index).
    #[arg(long)]
    pub id: String,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator.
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
pub struct KeepoutApplyToSetupArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional Shared Keep-Out ID to link (or unlink with `--unlink`) across all operations in the Setup.
    #[arg(long)]
    pub id: Option<String>,
    /// When `--id` is set, unlink it from all operations in the Setup instead of linking.
    #[arg(long)]
    pub unlink: bool,
    /// Set `op.avoid.avoid_all_fixtures` across all operations in the Setup (defaults to `true` when `--id` is omitted).
    #[arg(long)]
    pub avoid_all_fixtures: Option<bool>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct KeepoutPromoteArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Source operation containing local keep-out geometry/fixtures (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the newly promoted Shared Keep-Out region.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct KeepoutDetachArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Shared Keep-Out region (ID, name, or 0-based index).
    #[arg(long)]
    pub id: String,
    /// Target operation to detach into local keep-out geometry (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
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
pub struct KeepoutReorderArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Shared Keep-Out region (ID, name, or 0-based index).
    #[arg(long)]
    pub id: String,
    /// Destination 0-based index in the project's Shared Keep-Out list.
    #[arg(long)]
    pub to: usize,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

fn parse_box_six(raw: &str) -> Result<(DVec3, DVec3), String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 6 {
        return Err(format!(
            "invalid --box '{raw}'; expected 6 comma-separated mm values 'cx,cy,cz,sx,sy,sz'"
        ));
    }
    let mut vals = [0.0_f64; 6];
    for (i, p) in parts.iter().enumerate() {
        let v: f64 = p
            .trim()
            .parse()
            .map_err(|_| format!("invalid number '{}' in --box", p.trim()))?;
        if !v.is_finite() {
            return Err("non-finite value in --box".to_string());
        }
        vals[i] = v;
    }
    if vals[3] <= 0.0 || vals[4] <= 0.0 || vals[5] <= 0.0 {
        return Err("--box dimensions sx, sy, sz must be > 0 mm".to_string());
    }
    Ok((
        DVec3::new(vals[0], vals[1], vals[2]),
        DVec3::new(vals[3], vals[4], vals[5]),
    ))
}

#[inline(never)]
pub fn dispatch_keepout(cmd: KeepoutCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        KeepoutCommands::List(args) => run_keepout_list(*args),
        KeepoutCommands::Add(args) => run_keepout_add(*args),
        KeepoutCommands::Edit(args) => run_keepout_edit(*args),
        KeepoutCommands::Remove(args) => run_keepout_remove(*args),
        KeepoutCommands::Link(args) => run_keepout_link(*args, true),
        KeepoutCommands::Unlink(args) => run_keepout_link(*args, false),
        KeepoutCommands::ApplyToSetup(args) => run_keepout_apply_to_setup(*args),
        KeepoutCommands::Promote(args) => run_keepout_promote(*args),
        KeepoutCommands::Detach(args) => run_keepout_detach(*args),
        KeepoutCommands::Reorder(args) => run_keepout_reorder(*args),
    }
}

#[inline(never)]
pub fn run_keepout_list(args: KeepoutListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;

    #[derive(Serialize)]
    struct Row {
        index: usize,
        id: String,
        name: String,
        suppressed: bool,
        selection_count: usize,
        fixture_ids: Vec<String>,
        radial_clearance_mm: Option<f64>,
        axial_clearance_mm: Option<f64>,
        usage_count: usize,
    }

    let rows: Vec<Row> = proj
        .avoid_regions
        .iter()
        .enumerate()
        .map(|(i, r)| Row {
            index: i,
            id: r.id.clone(),
            name: r.name.clone(),
            suppressed: r.suppressed,
            selection_count: r.selections.len(),
            fixture_ids: r.fixture_ids.clone(),
            radial_clearance_mm: r.radial_clearance.as_ref().map(|p| p.value_mm),
            axial_clearance_mm: r.axial_clearance.as_ref().map(|p| p.value_mm),
            usage_count: proj.avoid_region_usage_count(&r.id),
        })
        .collect();

    if args.json {
        print_json(&rows)?;
    } else {
        crate::cli_println!(
            "=== Shared Keep-Out Regions in '{}' ({}) ===",
            proj.project_name,
            rows.len()
        );
        for r in &rows {
            let sup = if r.suppressed { " [SUPPRESSED]" } else { "" };
            crate::cli_println!(
                "  #{}: [{}] {} | {} sel(s), {} fixture(s), used by {} op(s){sup}",
                r.index,
                r.id,
                r.name,
                r.selection_count,
                r.fixture_ids.len(),
                r.usage_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_add(args: KeepoutAddArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let ctx = EvalContext::new(proj.display_units);
    let cad_doc = load_setup_cad_doc(&proj, 0, args.project.parent())?;

    let selections = build_geometry_selections(
        &proj,
        &cad_doc,
        &GeometrySelectionQuery {
            model_id: None,
            faces: args.faces.as_deref(),
            edges: args.edges.as_deref(),
            holes: args.holes.as_deref(),
            sketches: args.sketches.as_deref(),
            reverse: false,
            side_flip: false,
        },
    )?;

    let mut fixture_ids = Vec::new();
    if let Some(ref fids) = args.fixtures {
        for fid in split_csv(fids) {
            if !fixture_ids.contains(&fid) {
                fixture_ids.push(fid);
            }
        }
    }

    let pending_box_fixture = if let Some(ref bspec) = args.box_spec {
        let (center, size) = parse_box_six(bspec)?;
        let si = find_setup_index(&proj, args.setup.as_deref())?;
        let mut n = proj.setups[si].fixtures.len() + 1;
        let fix_id = loop {
            let cand = format!("keepout_box_{n}");
            if !proj.setups[si].fixtures.iter().any(|f| f.id == cand) {
                break cand;
            }
            n += 1;
        };
        let box_name = args
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&fix_id)
            .to_string();
        let mut body = FixtureBody::default_box_keepout(fix_id, box_name, center);
        if let FixtureKind::BoxKeepOut {
            size_wcs, yaw_deg, ..
        } = &mut body.kind
        {
            *size_wcs = [
                ParamLength::from_mm(size.x),
                ParamLength::from_mm(size.y),
                ParamLength::from_mm(size.z),
            ];
            *yaw_deg = args.yaw;
        }
        Some((si, body))
    } else {
        None
    };

    let radial_clearance = args
        .radial_clearance
        .as_deref()
        .map(|rc| parse_param_length_deferred(rc, &ctx))
        .transpose()?;
    let axial_clearance = args
        .axial_clearance
        .as_deref()
        .map(|ac| parse_param_length_deferred(ac, &ctx))
        .transpose()?;

    let mut session = ProjectSession::new(proj);
    let mut created_box_fixture_id: Option<String> = None;
    if let Some((si, body)) = pending_box_fixture {
        let CommandOutcome::FixtureAdded { fixture_id, .. } =
            session.execute(ProjectCommand::AddFixture {
                setup_idx: si,
                fixture: Box::new(body),
                register_fixture_model: None,
                undo_label: Some("CLI Add Keep-Out Box Fixture".to_string()),
            })?
        else {
            return Err("unexpected command outcome for AddFixture".into());
        };
        fixture_ids.push(fixture_id.clone());
        created_box_fixture_id = Some(fixture_id);
    }

    let CommandOutcome::SharedKeepOutAdded { region_id, .. } =
        session.execute(ProjectCommand::AddSharedKeepOut {
            id: args.id,
            name: args.name,
            selections,
            fixture_ids,
            radial_clearance,
            axial_clearance,
            suppressed: args.suppressed,
            insert_at: None,
            link_to_op: None,
        })?
    else {
        return Err("unexpected command outcome for AddSharedKeepOut".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let added = proj
        .avoid_region(&region_id)
        .ok_or("internal keep-out lookup error")?;

    if args.json {
        #[derive(Serialize)]
        struct Resp<'a> {
            output_path: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            created_box_fixture_id: Option<String>,
            keepout: &'a SharedAvoidRegion,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            created_box_fixture_id,
            keepout: added,
        })?;
    } else {
        crate::cli_println!(
            "Added keep-out region '{}' ({}) with {} selection(s) and {} fixture(s) -> {}",
            added.id,
            added.name,
            added.selections.len(),
            added.fixture_ids.len(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_edit(args: KeepoutEditArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_avoid_index(&proj, &args.id)?;
    let ctx = EvalContext::new(proj.display_units);
    let cad_doc = load_setup_cad_doc(&proj, 0, args.project.parent())?;

    let new_sels = build_geometry_selections(
        &proj,
        &cad_doc,
        &GeometrySelectionQuery {
            model_id: None,
            faces: args.faces.as_deref(),
            edges: args.edges.as_deref(),
            holes: args.holes.as_deref(),
            sketches: args.sketches.as_deref(),
            reverse: false,
            side_flip: false,
        },
    )?;

    let shared_id = proj.avoid_regions[idx].id.clone();
    let radial_clearance = match args.radial_clearance.as_deref() {
        None => None,
        Some(rc) if rc.eq_ignore_ascii_case("none") || rc.trim().is_empty() => Some(None),
        Some(rc) => Some(Some(parse_param_length_deferred(rc, &ctx)?)),
    };
    let axial_clearance = match args.axial_clearance.as_deref() {
        None => None,
        Some(ac) if ac.eq_ignore_ascii_case("none") || ac.trim().is_empty() => Some(None),
        Some(ac) => Some(Some(parse_param_length_deferred(ac, &ctx)?)),
    };
    let selections = if args.clear_geometry || !new_sels.is_empty() {
        let mut merged = if args.clear_geometry {
            Vec::new()
        } else {
            proj.avoid_regions[idx].selections.clone()
        };
        for sel in new_sels {
            if !merged.contains(&sel) {
                merged.push(sel);
            }
        }
        Some(merged)
    } else {
        None
    };
    let fixture_ids = if args.clear_geometry || args.fixtures.is_some() {
        let mut merged = if args.clear_geometry {
            Vec::new()
        } else {
            proj.avoid_regions[idx].fixture_ids.clone()
        };
        if let Some(ref fids) = args.fixtures {
            for fid in split_csv(fids) {
                if !merged.contains(&fid) {
                    merged.push(fid);
                }
            }
        }
        Some(merged)
    } else {
        None
    };

    let mut session = ProjectSession::new(proj);
    let invalidated_op_ids = match session.execute(ProjectCommand::UpdateSharedKeepOut {
        region_id: shared_id,
        name: args.name,
        selections,
        fixture_ids,
        radial_clearance,
        axial_clearance,
        suppressed: args.suppressed,
    })? {
        CommandOutcome::SharedKeepOutUpdated {
            invalidated_op_ids, ..
        } => invalidated_op_ids,
        _ => Vec::new(),
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let edited = &proj.avoid_regions[idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp<'a> {
            output_path: String,
            invalidated_op_ids: Vec<String>,
            keepout: &'a SharedAvoidRegion,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_op_ids,
            keepout: edited,
        })?;
    } else {
        crate::cli_println!(
            "Updated keep-out region '{}' ({}) -> {}",
            edited.id,
            edited.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_remove(
    args: KeepoutRemoveArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_avoid_index(&proj, &args.id)?;
    let target_id = proj.avoid_regions[idx].id.clone();

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SharedKeepOutRemoved {
        removed_id,
        removed_name,
        remaining_regions,
        invalidated_op_ids,
    } = session.execute(ProjectCommand::RemoveSharedKeepOut {
        region_id: target_id,
    })?
    else {
        return Err("unexpected command outcome for RemoveSharedKeepOut".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            removed_id: String,
            removed_name: String,
            remaining_keepouts: usize,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            removed_id,
            removed_name,
            remaining_keepouts: remaining_regions,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed keep-out region '{}' ({}) -> {}",
            removed_id,
            removed_name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_link(
    args: KeepoutLinkArgs,
    link: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let ko_idx = find_avoid_index(&proj, &args.id)?;
    let shared_id = proj.avoid_regions[ko_idx].id.clone();
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationKeepOutLinkUpdated {
        op_id,
        changed,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::SetOperationKeepOutLink {
        setup_idx: si,
        op_idx: oi,
        region_id: shared_id.clone(),
        linked: link,
    })?
    else {
        return Err("unexpected command outcome for SetOperationKeepOutLink".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            keepout_id: String,
            setup_id: String,
            op_id: String,
            linked: bool,
            changed: bool,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            keepout_id: shared_id,
            setup_id: proj.setups[si].id.clone(),
            op_id,
            linked: link,
            changed,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "{} keep-out '{}' {} operation '{}' -> {}",
            if link { "Linked" } else { "Unlinked" },
            shared_id,
            if link { "to" } else { "from" },
            op_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_apply_to_setup(
    args: KeepoutApplyToSetupArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let si = find_setup_index(&proj, args.setup.as_deref())?;

    let applied_keepout_id = match args.id.as_deref() {
        Some(ko_ref) => {
            let ko_idx = find_avoid_index(&proj, ko_ref)?;
            Some(proj.avoid_regions[ko_idx].id.clone())
        }
        None => None,
    };

    let effective_avoid_all_fixtures = match (args.avoid_all_fixtures, &applied_keepout_id) {
        (Some(v), _) => Some(v),
        (None, None) => Some(true),
        (None, Some(_)) => None,
    };

    let linked = !args.unlink;
    let keepout_changed = applied_keepout_id.as_ref().is_some_and(|rid| {
        proj.setups[si]
            .operations
            .iter()
            .any(|op| op.avoid.shared_region_ids.iter().any(|id| id == rid) != linked)
    });
    let avoid_all_updated_ops = effective_avoid_all_fixtures.map_or(0, |val| {
        proj.setups[si]
            .operations
            .iter()
            .filter(|op| op.avoid.avoid_all_fixtures != val)
            .count()
    });

    let mut session = ProjectSession::new(proj);
    let invalidated_op_ids = match session.execute(ProjectCommand::SetSetupKeepOutForAllOps {
        setup_idx: si,
        region_id: applied_keepout_id.clone(),
        linked,
        avoid_all_fixtures: effective_avoid_all_fixtures,
    })? {
        CommandOutcome::SetupKeepOutAppliedToAllOps {
            invalidated_op_ids, ..
        } => invalidated_op_ids,
        _ => Vec::new(),
    };
    let proj = session.into_document();

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();
    let op_count = proj.setups[si].operations.len();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            operation_count: usize,
            #[serde(skip_serializing_if = "Option::is_none")]
            keepout_id: Option<String>,
            keepout_changed: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            avoid_all_fixtures: Option<bool>,
            avoid_all_updated_ops: usize,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id,
            operation_count: op_count,
            keepout_id: applied_keepout_id,
            keepout_changed,
            avoid_all_fixtures: effective_avoid_all_fixtures,
            avoid_all_updated_ops,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Applied keep-out policy to setup '{}' ({op_count} op(s)) -> {}",
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_promote(
    args: KeepoutPromoteArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::LocalKeepOutPromotedToShared {
        op_id,
        region_id,
        name,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::PromoteLocalKeepOutToShared {
        setup_idx: si,
        op_idx: oi,
        name: args.name,
    })?
    else {
        return Err("unexpected command outcome for PromoteLocalKeepOutToShared".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            keepout_id: String,
            name: String,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id,
            op_id,
            keepout_id: region_id,
            name,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Promoted local keep-out on operation '{}' to shared keep-out '{}' ({}) -> {}",
            op_id,
            region_id,
            name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_detach(
    args: KeepoutDetachArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let ko_idx = find_avoid_index(&proj, &args.id)?;
    let region_id = proj.avoid_regions[ko_idx].id.clone();
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SharedKeepOutDetachedToLocal {
        op_id,
        region_id,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::DetachSharedKeepOutToLocal {
        setup_idx: si,
        op_idx: oi,
        region_id,
    })?
    else {
        return Err("unexpected command outcome for DetachSharedKeepOutToLocal".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            keepout_id: String,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id,
            op_id,
            keepout_id: region_id,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Detached shared keep-out '{}' to local keep-out on operation '{}' -> {}",
            region_id,
            op_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_keepout_reorder(
    args: KeepoutReorderArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let from_idx = find_avoid_index(&proj, &args.id)?;
    let to_slot = dest_index_to_slot(proj.avoid_regions.len(), from_idx, args.to)?;

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SharedKeepOutReordered {
        to_idx, changed, ..
    } = session.execute(ProjectCommand::ReorderSharedKeepOut { from_idx, to_slot })?
    else {
        return Err("unexpected command outcome for ReorderSharedKeepOut".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let keepout_id = proj.avoid_regions[to_idx].id.clone();
    let keepout_order: Vec<String> = proj.avoid_regions.iter().map(|r| r.id.clone()).collect();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            keepout_id: String,
            from_index: usize,
            to_index: usize,
            changed: bool,
            keepout_order: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            keepout_id,
            from_index: from_idx,
            to_index: to_idx,
            changed,
            keepout_order,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Reordered keep-out '{}' from #{from_idx} to #{to_idx} -> {}",
            keepout_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
