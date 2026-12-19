//! `chipcutter setup pattern-parts` — Parametric rectangular, polar, and mirror part instancing.

use chip_cam::{
    GrainDirectionRule, MirrorPlane, PartPatternSpec, PartSelector, SheetNestQuantity,
    SheetNestReport, SheetNestSpec,
};
use chip_project::{
    PartPatternReport, ProjectDocument, RemovePatternReport, apply_part_pattern,
    compose_setup_cad_document, load_project_part_cads, nest_setup_sheet, next_pattern_id,
    parse_part_key_selector, remove_part_pattern,
};
use serde::Serialize;

use super::args::{SetupNestSheetArgs, SetupPatternPartsArgs};
use crate::{
    commands::author_util::{find_setup_index, print_json, save_project_to_dest},
    io::CliExitCode,
};

fn parse_xy_csv(raw: &str, flag_name: &str) -> Result<[f64; 2], Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!("invalid {flag_name} '{raw}'; expected 'x,y'").into());
    }
    let x: f64 = parts[0]
        .parse()
        .map_err(|_| format!("invalid X component '{}' in {flag_name}", parts[0]))?;
    let y: f64 = parts[1]
        .parse()
        .map_err(|_| format!("invalid Y component '{}' in {flag_name}", parts[1]))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(format!("{flag_name} coordinates must be finite").into());
    }
    Ok([x, y])
}

fn resolve_source_selector(
    proj: &ProjectDocument,
    source_raw: Option<&str>,
) -> Result<PartSelector, Box<dyn std::error::Error>> {
    if let Some(raw) = source_raw {
        Ok(parse_part_key_selector(raw)?)
    } else if let Some(primary) = proj.primary_part_model() {
        Ok(PartSelector::whole_model(primary.id.clone()))
    } else {
        Err("no part model found in project; specify --source-part <model_id>".into())
    }
}

#[inline(never)]
pub fn run_setup_pattern_parts(
    args: SetupPatternPartsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;

    let mode_norm = args
        .mode
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase().replace('_', "-"));

    if args.clear || mode_norm.as_deref() == Some("clear") || mode_norm.as_deref() == Some("remove")
    {
        let report = remove_part_pattern(&mut proj, idx, args.pattern_id.as_deref())?;
        let dest = save_project_to_dest(&proj, &args.project, args.output)?;
        if args.json {
            #[derive(Serialize)]
            struct ClearResp {
                output_path: String,
                #[serde(flatten)]
                report: RemovePatternReport,
            }
            print_json(&ClearResp {
                output_path: dest.display().to_string(),
                report,
            })?;
        } else {
            crate::cli_println!(
                "Cleared {} derived instance(s) from setup '{}' ({} placement(s) remaining) -> {}",
                report.removed_instance_count,
                report.setup_id,
                report.remaining_placement_count,
                dest.display()
            );
        }
        return Ok(CliExitCode::SUCCESS);
    }

    let mode = mode_norm.ok_or(
        "--mode is required unless --clear is specified (expected rect, polar, mirror, or clear)",
    )?;
    let source = resolve_source_selector(&proj, args.source_part.as_deref())?;
    let part_cads = load_project_part_cads(&proj, args.project.parent())?;

    let spec = match mode.as_str() {
        "rect" | "rectangular" | "rectangular-2d" | "grid" => {
            let pattern_id = args
                .pattern_id
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| next_pattern_id(&proj.setups[idx], "rect"));
            let count_x = args.count_x.unwrap_or(1);
            let count_y = args.count_y.unwrap_or(1);
            let spacing_x_mm = args.spacing_x.unwrap_or(0.0);
            let spacing_y_mm = args.spacing_y.unwrap_or(0.0);
            PartPatternSpec::Rectangular2D {
                pattern_id,
                source,
                count_x,
                count_y,
                spacing_x_mm,
                spacing_y_mm,
                alternating_mirror_x: args.alternating_mirror_x,
            }
        }
        "polar" | "circular" | "polar-2d" => {
            let pattern_id = args
                .pattern_id
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| next_pattern_id(&proj.setups[idx], "polar"));
            let count = args.count.ok_or("--count is required for --mode polar")?;
            let center_xy_mm = match args.center.as_deref() {
                Some(raw) => parse_xy_csv(raw, "--center")?,
                None => [0.0, 0.0],
            };
            let radius_mm = args.radius.unwrap_or(0.0);
            let start_angle_deg = args.start_angle.unwrap_or(0.0);
            if args.sweep_deg.is_some() && args.step_angle.is_some() {
                return Err("specify either --sweep-deg or --step-angle, not both".into());
            }
            let sweep_deg = if let Some(sw) = args.sweep_deg {
                sw
            } else if let Some(step) = args.step_angle {
                if !step.is_finite() || step.abs() <= 1e-6 {
                    return Err(format!(
                        "invalid --step-angle '{step}'; must be finite and non-zero"
                    )
                    .into());
                }
                if (step.abs() * f64::from(count) - 360.0).abs() <= 1e-6 {
                    step.signum() * 360.0
                } else {
                    step * f64::from(count.saturating_sub(1))
                }
            } else {
                360.0
            };
            PartPatternSpec::Polar2D {
                pattern_id,
                source,
                count,
                center_xy_mm,
                radius_mm,
                start_angle_deg,
                sweep_deg,
                rotate_instances: args.rotate_instances.unwrap_or(true),
            }
        }
        "mirror" => {
            let pattern_id = args
                .pattern_id
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| next_pattern_id(&proj.setups[idx], "mirror"));
            let plane_raw = args.mirror_plane.as_deref().unwrap_or("yz");
            let plane = MirrorPlane::parse(plane_raw).ok_or_else(|| {
                format!("invalid --mirror-plane '{plane_raw}'; expected yz/x or xz/y")
            })?;
            PartPatternSpec::Mirror {
                pattern_id,
                source,
                plane,
                offset_mm: args.offset.unwrap_or(0.0),
                keep_original: args.keep_original.unwrap_or(true),
            }
        }
        other => {
            return Err(format!(
                "invalid --mode '{other}'; expected rect, polar, mirror, or clear"
            )
            .into());
        }
    };

    let report = apply_part_pattern(&mut proj, idx, &part_cads, spec)?;
    // Verify composed CAD & Setup resolution succeed cleanly before writing!
    let composed = compose_setup_cad_document(&proj, idx, &part_cads)?;
    let _resolved = proj.setups[idx].resolve_with_sketches(
        &composed.doc,
        &proj.sketches,
        proj.display_units,
    )?;

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    if args.json {
        #[derive(Serialize)]
        struct ApplyResp {
            output_path: String,
            #[serde(flatten)]
            report: PartPatternReport,
        }
        print_json(&ApplyResp {
            output_path: dest.display().to_string(),
            report,
        })?;
    } else {
        crate::cli_println!(
            "Applied {} pattern '{}' on '{}' in setup '{}' ({} total instance(s), {} derived) -> {}",
            report.mode,
            report.pattern_id,
            report.source_part,
            report.setup_id,
            report.total_instance_count,
            report.derived_count,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_qty_entry(raw: &str) -> Result<SheetNestQuantity, Box<dyn std::error::Error>> {
    let trimmed = raw.trim();
    let Some((part_raw, qty_raw)) = trimmed.rsplit_once('=') else {
        return Err(format!("invalid --qty '{raw}'; expected '<PART_SELECTOR>=<N>'").into());
    };
    let part = parse_part_key_selector(part_raw)?;
    let quantity: u32 = qty_raw
        .trim()
        .parse()
        .map_err(|_| format!("invalid quantity '{}' in --qty '{raw}'", qty_raw.trim()))?;
    if quantity == 0 {
        return Err(format!("quantity in --qty '{raw}' must be >= 1").into());
    }
    Ok(SheetNestQuantity { part, quantity })
}

#[inline(never)]
pub fn run_setup_nest_sheet(
    args: SetupNestSheetArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let grain_rule = GrainDirectionRule::parse(&args.grain, args.angle_step)?;

    let mut quantities = Vec::with_capacity(args.qty.len());
    for entry in &args.qty {
        quantities.push(parse_qty_entry(entry)?);
    }

    let part_spacing_mm = match (args.part_spacing, args.tool_diameter) {
        (Some(sp), _) => sp,
        (None, Some(_)) => 0.0,
        (None, None) => 6.0,
    };

    let spec = SheetNestSpec {
        sheet_width_mm: args.sheet_width,
        sheet_height_mm: args.sheet_height,
        border_margin_mm: args.margin,
        part_spacing_mm,
        tool_diameter_mm: args.tool_diameter,
        grain_rule,
        allow_mirror: args.allow_mirror,
        sync_stock: args.sync_stock,
        quantities,
    };

    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let report = nest_setup_sheet(&mut proj, idx, &part_cads, &spec)?;
    if report.placed_count > 0 {
        let composed = compose_setup_cad_document(&proj, idx, &part_cads)?;
        let _resolved = proj.setups[idx].resolve_with_sketches(
            &composed.doc,
            &proj.sketches,
            proj.display_units,
        )?;
    }

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    if args.json {
        #[derive(Serialize)]
        struct NestResp {
            output_path: String,
            #[serde(flatten)]
            report: SheetNestReport,
        }
        print_json(&NestResp {
            output_path: dest.display().to_string(),
            report,
        })?;
    } else {
        let overflow_total: u32 = report
            .unplaced_overflow
            .iter()
            .map(|o| o.unplaced_count)
            .sum();
        crate::cli_println!(
            "Nested {}/{} part(s) onto {:.1}x{:.1} mm sheet in setup '{}' ({:.1}% utilization, {} overflow, spacing {:.2} mm) -> {}",
            report.placed_count,
            report.requested_count,
            report.sheet_width_mm,
            report.sheet_height_mm,
            report.setup_id,
            report.utilization_pct,
            overflow_total,
            report.effective_spacing_mm,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
