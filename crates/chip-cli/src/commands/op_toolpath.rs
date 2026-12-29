//! `chipcutter op inspect-toolpath` — Toolpath Geometry, Kinematics & Clearance Inspector
//! routed directly through `ProjectSession::query(ProjectQuery::InspectToolpath, ...)`.

use std::{path::PathBuf, sync::Arc};

use chip_cam::ToolpathInspectionReport;
use chip_project::{
    ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome, ToolpathCache,
    compute_operation_input_hash, reports::ClExportBundle,
};
use clap::Args;
use serde::Serialize;

use crate::{
    commands::{
        author_util::{find_op_indices, find_setup_index, print_json},
        load_project_part_cads,
        tools::load_cli_global_tool_catalog,
    },
    io::CliExitCode,
};

#[derive(Debug, Args)]
pub struct OpInspectToolpathArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Compute minimum 3D/XY/Z clearances against fixtures, keep-outs, rotary chuck/tailstock, islands, walls, and relieved cutter necks.
    #[arg(long)]
    pub clearances: bool,
    /// Optional pre-generated CL-data bundle (`chipcutter generate --emit-cl`) to inspect without re-generating.
    #[arg(long = "cl-bundle")]
    pub cl_bundle: Option<PathBuf>,
    /// Require an existing CL-data bundle instead of auto-generating (returns `ungenerated-operation` if absent).
    #[arg(long)]
    pub require_generated: bool,
    /// Emit structured JSON `ToolpathInspectionReport` to stdout.
    #[arg(long)]
    pub json: bool,
}

fn emit_query_error(
    err: &QueryError,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if json {
        #[derive(Serialize)]
        struct ErrJson<'a> {
            error_code: &'a str,
            error: String,
        }
        print_json(&ErrJson {
            error_code: err.error_code(),
            error: err.to_string(),
        })?;
    }
    crate::cli_eprintln!("error [{}]: {err}", err.error_code());
    Ok(CliExitCode::FAILURE)
}

fn print_toolpath_inspection_text(rep: &ToolpathInspectionReport) {
    let s = &rep.summary;
    crate::cli_println!(
        "=== Toolpath Inspection: {} [{}] ({}) ===",
        s.op_name,
        s.op_id,
        s.op_kind.label()
    );
    crate::cli_println!(
        "Segments: {} ({} rapid, {} linear, {} arc, {} drill) | Passes: {} | Est: {:.2}s",
        s.segment_count,
        s.rapid_move_count,
        s.linear_move_count,
        s.arc_move_count,
        s.drill_cycle_count,
        s.pass_count,
        s.total_est_time_sec
    );
    crate::cli_println!(
        "Cutting Bounds WCS: X:[{:.3}..{:.3}] Y:[{:.3}..{:.3}] Z:[{:.3}..{:.3}] mm",
        rep.cutting_bounds_min_wcs[0],
        rep.cutting_bounds_max_wcs[0],
        rep.cutting_bounds_min_wcs[1],
        rep.cutting_bounds_max_wcs[1],
        rep.cutting_bounds_min_wcs[2],
        rep.cutting_bounds_max_wcs[2],
    );
    crate::cli_println!(
        "Z Levels ({}): {:?} | Stepdown: min={:?} max={:?} uniform={}",
        rep.distinct_z_level_count,
        rep.distinct_z_levels_wcs,
        rep.min_stepdown_mm,
        rep.max_stepdown_mm,
        rep.stepdown_uniform
    );
    if rep.min_stepover_mm.is_some() || rep.theoretical_cusp_mm.is_some() {
        crate::cli_println!(
            "Stepover: min={:?} med={:?} max={:?} mm | Theoretical Cusp: {:?} mm",
            rep.min_stepover_mm,
            rep.median_stepover_mm,
            rep.max_stepover_mm,
            rep.theoretical_cusp_mm
        );
    }
    let entries: Vec<&str> = rep.detected_entry_modes.iter().map(|e| e.slug()).collect();
    crate::cli_println!(
        "Entries: [{}] | Climb: {:.1}% / Conv: {:.1}% | Feed: {:.0}/{:.0}/{:.0} mm/min (slowdowns: {})",
        entries.join(", "),
        rep.climb_cutting_share_pct,
        rep.conventional_cutting_share_pct,
        rep.feed_min_mm_min,
        rep.feed_median_mm_min,
        rep.feed_max_mm_min,
        rep.corner_slowdown_count
    );
    if let (Some(amin), Some(amax)) = (rep.rotary_angle_min_deg, rep.rotary_angle_max_deg) {
        crate::cli_println!(
            "Rotary: Angle=[{:.2}°..{:.2}°] (span {:.2}°) | R=[{:?}..{:?}] mm | U=[{:?}..{:?}] mm",
            amin,
            amax,
            rep.rotary_angular_span_deg,
            rep.rotary_r_min_mm,
            rep.rotary_r_max_mm,
            rep.rotary_u_min_mm,
            rep.rotary_u_max_mm
        );
    }
    if rep.min_fixture_clearance_3d_mm.is_some()
        || rep.min_keepout_clearance_xy_mm.is_some()
        || rep.min_chuck_clearance_mm.is_some()
        || rep.min_island_clearance_xy_mm.is_some()
        || rep.min_wall_clearance_xy_mm.is_some()
        || rep.min_relieved_neck_clearance_mm.is_some()
    {
        crate::cli_println!(
            "Clearances: fixture_3d={:?} fixture_xy={:?} fixture_z={:?} keepout_xy={:?} chuck={:?} tailstock={:?} island_xy={:?} wall_xy={:?} neck={:?} mm",
            rep.min_fixture_clearance_3d_mm,
            rep.min_fixture_clearance_xy_mm,
            rep.min_fixture_clearance_z_mm,
            rep.min_keepout_clearance_xy_mm,
            rep.min_chuck_clearance_mm,
            rep.min_tailstock_clearance_mm,
            rep.min_island_clearance_xy_mm,
            rep.min_wall_clearance_xy_mm,
            rep.min_relieved_neck_clearance_mm
        );
    }
}

#[inline(never)]
pub fn run_op_inspect_toolpath(
    args: OpInspectToolpathArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut opened = ProjectSession::open_or_chipz(&args.project)?;
    let proj_dir_owned = opened.dir.clone();
    let proj_dir = proj_dir_owned.as_deref();

    // Resolve (setup_idx, op_idx), allowing out-of-range numeric indices to flow to ProjectQuery
    let (setup_idx, op_idx) =
        match find_op_indices(opened.session.doc(), &args.op, args.setup.as_deref()) {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(ref sf) = args.setup
                    && let Ok(raw_s) = sf.trim().parse::<usize>()
                    && raw_s >= opened.session.doc().setups.len()
                {
                    let raw_o = args.op.trim().parse::<usize>().unwrap_or(0);
                    (raw_s, raw_o)
                } else if let Ok(raw_o) = args.op.trim().parse::<usize>() {
                    let s_idx = match args.setup.as_deref() {
                        Some(sf) => find_setup_index(opened.session.doc(), Some(sf))?,
                        None => 0,
                    };
                    (s_idx, raw_o)
                } else {
                    return Err(err.into());
                }
            }
        };

    let part_cads = load_project_part_cads(opened.session.doc(), proj_dir).unwrap_or_default();
    let catalog = load_cli_global_tool_catalog(
        None,
        Some(opened.session.doc().effective_machine_id()),
        proj_dir,
    );
    let mut cache = ToolpathCache::new(128);

    if let Some(cl_path) = &args.cl_bundle {
        let raw_cl = std::fs::read_to_string(cl_path)?;
        let bundle: ClExportBundle = serde_json::from_str(&raw_cl)?;
        let doc = opened.session.doc();
        for (s_idx, setup) in doc.setups.iter().enumerate() {
            for (o_idx, op) in setup.operations.iter().enumerate() {
                if let Some(entry) = bundle.find_operation(&setup.id, &op.id)
                    && let Some(hash) = compute_operation_input_hash(doc, s_idx, o_idx, 1)
                {
                    cache.insert(op.id.clone(), hash, Arc::new(entry.toolpath.clone()));
                }
            }
        }
    } else if !args.require_generated
        && setup_idx < opened.session.doc().setups.len()
        && op_idx < opened.session.doc().setups[setup_idx].operations.len()
    {
        let _batch = opened
            .session
            .generate_blocking_with_parts(&part_cads, proj_dir, &mut cache, 1);
    }

    let session = &opened.session;
    let mut ctx = QueryContext::empty()
        .with_toolpath_cache(&cache, 1)
        .with_tool_library(&catalog.library);
    if !part_cads.is_empty() {
        ctx = ctx.with_cad_docs(&part_cads);
    }
    if let Some(dir) = proj_dir {
        ctx = ctx.with_project_dir(dir);
    }

    match session.query(
        ProjectQuery::InspectToolpath {
            setup_idx,
            op_idx,
            include_clearances: args.clearances,
        },
        &ctx,
    ) {
        Ok(QueryOutcome::ToolpathInspection(rep)) => {
            if args.json {
                print_json(&rep)?;
            } else {
                print_toolpath_inspection_text(&rep);
            }
            Ok(CliExitCode::SUCCESS)
        }
        Ok(_) => Err("unexpected query outcome for InspectToolpath".into()),
        Err(err) => emit_query_error(&err, args.json),
    }
}
