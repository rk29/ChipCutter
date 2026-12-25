//! `chipcutter tools inspect` — Cutter, taper & holder axial profile caliper routed through
//! `ProjectSession::query(ProjectQuery::InspectToolProfile, ...)`.

use std::path::Path;

use chip_project::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome,
};
use chip_tools::{Tool, ToolProfileReport};
use serde::Serialize;

use super::{
    args::ToolsInspectArgs,
    catalog::{find_tool_in_global_catalog, load_cli_global_tool_catalog_for_machine},
};
use crate::{
    commands::{author_util::print_json, load_project_or_chipz, reach::find_tool_by_filter},
    io::CliExitCode,
};

fn looks_like_project_path(raw: &str) -> bool {
    let low = raw.to_ascii_lowercase();
    low.ends_with(".chip.toml") || low.ends_with(".chipz")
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

#[derive(Debug, Serialize)]
struct ToolInspectJson {
    #[serde(flatten)]
    tool: Tool,
    profile: ToolProfileReport,
}

#[inline(never)]
pub fn run_tools_inspect(
    args: ToolsInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let (project_path_opt, tool_query) = if let Some(ref p) = args.project {
        let q = args
            .tool_filter
            .as_deref()
            .unwrap_or(args.target.as_str())
            .to_string();
        (Some(p.as_path()), q)
    } else if args.tool_filter.is_some() || looks_like_project_path(&args.target) {
        let q = args.tool_filter.clone().ok_or(
            "when passing a project path to `tools inspect`, provide `--tool <id|number|name>`",
        )?;
        (Some(Path::new(&args.target)), q)
    } else {
        (None, args.target.clone())
    };

    let (session, catalog_opt, resolved_tool) = if let Some(proj_path) = project_path_opt {
        let loaded = load_project_or_chipz(proj_path)?;
        let matched = find_tool_by_filter(&loaded.proj.tools, &tool_query).cloned();
        (ProjectSession::new(loaded.proj), None, matched)
    } else {
        let (catalog, _) = load_cli_global_tool_catalog_for_machine(
            args.machine.as_deref(),
            args.config_dir.as_deref(),
            None,
        )?;
        let matched = find_tool_in_global_catalog(&catalog, &tool_query).cloned();
        (
            ProjectSession::new(ProjectDocument::default()),
            Some(catalog),
            matched,
        )
    };

    let canonical_tool_id = resolved_tool
        .as_ref()
        .map_or_else(|| tool_query.clone(), |t| t.id.0.clone());

    let mut ctx = QueryContext::empty();
    if let Some(ref cat) = catalog_opt {
        ctx = ctx.with_tool_library(&cat.library);
    }

    let profile = match session.query(
        ProjectQuery::InspectToolProfile {
            tool_id: canonical_tool_id,
            probe_dz_mm: args.at_z,
        },
        &ctx,
    ) {
        Ok(QueryOutcome::ToolProfile(rep)) => rep,
        Ok(_) => return Err("unexpected query outcome for InspectToolProfile".into()),
        Err(err) => return emit_query_error(&err, args.json),
    };

    let tool = resolved_tool.ok_or_else(|| format!("no tool matched '{tool_query}'"))?;

    if args.json {
        print_json(&ToolInspectJson { tool, profile })?;
    } else {
        crate::cli_println!(
            "=== Tool T{}: {} [{}] ({}) ===",
            profile.tool_number,
            profile.tool_name,
            profile.tool_id,
            tool.geometry.kind_label()
        );
        crate::cli_println!(
            "Diameter: Ø{:.3} mm (upper Ø{:.3} mm) | Flutes: {} | LOC: {:.2} mm | OAL: {:.2} mm | Shank: Ø{:.3} mm | Stickout: {:.2} mm | Non-rub reach: {:.2} mm",
            profile.cutting_diameter_mm,
            profile.upper_diameter_mm,
            tool.geometry.flutes(),
            profile.flute_length_mm,
            profile.overall_length_mm,
            profile.shank_diameter_mm,
            profile.stickout_length_mm,
            profile.effective_non_rubbing_reach_mm
        );
        if profile.tip_diameter_mm.is_some()
            || profile.taper_half_angle_deg.is_some()
            || profile.neck_diameter_mm.is_some()
        {
            crate::cli_println!(
                "Derived: tip_dia={:?} mm | corner_r={:?} mm | taper_half_angle={:?}° | included_angle={:?}° | neck_dia={:?} mm | neck_len={:?} mm",
                profile.tip_diameter_mm,
                profile.corner_radius_mm,
                profile.taper_half_angle_deg,
                profile.included_angle_deg,
                profile.neck_diameter_mm,
                profile.neck_length_mm
            );
        }
        crate::cli_println!(
            "Holder: start_z={:.2} mm | nut Ø{:.2} mm | body Ø{:.2} mm | {} step station(s)",
            profile.holder_start_z_mm,
            profile.holder_nut_diameter_mm,
            profile.holder_body_diameter_mm,
            profile.holder_steps.len()
        );
        for pr in &profile.probes {
            crate::cli_println!(
                "  Probe dZ={:.3} mm -> R={:.4} mm (Ø{:.4} mm) [{}]",
                pr.dz_mm,
                pr.radius_mm,
                pr.diameter_mm,
                pr.zone.label()
            );
        }
        crate::cli_println!(
            "Spindle: {} | Coolant: {} | Presets: {}",
            tool.spindle_direction.label(),
            tool.default_coolant.label(),
            tool.presets.len()
        );
        for p in &tool.presets {
            let mat_id_note = p
                .material_id
                .as_deref()
                .map(|id| format!(", material_id={id}"))
                .unwrap_or_default();
            crate::cli_println!(
                "  Preset [{}] {} ({}{mat_id_note}) — {:.0} RPM, {:.0} mm/min, fz={:.4} mm, ap={:.2}, ae={:.2}",
                p.id,
                p.name,
                p.material,
                p.spindle_rpm,
                p.cutting_feed_mm_min,
                p.chipload_mm_tooth,
                p.default_stepdown_mm,
                p.default_stepover_mm
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}
