//! `chipcutter setup pattern-parts` & `setup nest-sheet` — Parametric rectangular, polar,
//! mirror / 4-quadrant mirror-xy part instancing, and true-shape 2D sheet nesting routed through
//! [`ProjectSession::execute_with_context`].

use chip_cam::{
    GrainDirectionRule, MirrorPlane, PartPatternSpec, PartSelector, Setup, SheetNestQuantity,
    SheetNestReport, SheetNestSpec,
};
use chip_project::{
    CommandOutcome, PartPatternReport, ProjectCommand, ProjectDocument, ProjectSession,
    QueryContext, RemovePatternReport, SHEET_NEST_PATTERN_ID, compose_setup_cad_document,
    load_project_part_cads, parse_part_key_selector,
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

fn allocate_unique_pattern_id(setup: &Setup, prefix: &str, reserved: &[String]) -> String {
    let mut n = 1_u32;
    loop {
        let cand = format!("{prefix}_{n}");
        let used = reserved.iter().any(|r| r == &cand)
            || setup.part_patterns.iter().any(|p| p.pattern_id() == cand)
            || setup
                .part_placements
                .iter()
                .any(|p| p.pattern_id.as_deref() == Some(cand.as_str()));
        if !used {
            return cand;
        }
        n = n.saturating_add(1);
    }
}

#[inline(never)]
pub fn run_setup_pattern_parts(
    args: SetupPatternPartsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;

    let mode_norm = args
        .mode
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase().replace('_', "-"));

    if args.clear || mode_norm.as_deref() == Some("clear") || mode_norm.as_deref() == Some("remove")
    {
        let clear_sheet_nest = args.pattern_id.is_none()
            || args.pattern_id.as_deref().map(str::trim) == Some(SHEET_NEST_PATTERN_ID);
        let mut session = ProjectSession::new(proj);
        let CommandOutcome::PartPatternRemoved {
            report,
            sheet_nest_cleared,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } = session.execute(ProjectCommand::RemovePartPattern {
            setup_idx: idx,
            pattern_id: args.pattern_id,
            clear_sheet_nest,
        })?
        else {
            return Err("unexpected command outcome for RemovePartPattern".into());
        };
        let proj = session.into_document();
        let dest = save_project_to_dest(&proj, &args.project, args.output)?;
        if args.json {
            #[derive(Serialize)]
            struct ClearResp {
                output_path: String,
                sheet_nest_cleared: bool,
                invalidated_setup_ids: Vec<String>,
                invalidated_op_ids: Vec<String>,
                #[serde(flatten)]
                report: RemovePatternReport,
            }
            print_json(&ClearResp {
                output_path: dest.display().to_string(),
                sheet_nest_cleared,
                invalidated_setup_ids,
                invalidated_op_ids,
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
        "--mode is required unless --clear is specified (expected rect, polar, mirror, mirror-xy, or clear)",
    )?;
    let source = resolve_source_selector(&proj, args.source_part.as_deref())?;
    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let explicit_pid = args
        .pattern_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let (specs, undo_label, is_mirror_xy) = match mode.as_str() {
        "rect" | "rectangular" | "rectangular-2d" | "grid" => {
            let count_x = args.count_x.unwrap_or(1);
            let count_y = args.count_y.unwrap_or(1);
            let spacing_x_mm = args.spacing_x.unwrap_or(0.0);
            let spacing_y_mm = args.spacing_y.unwrap_or(0.0);
            (
                vec![PartPatternSpec::Rectangular2D {
                    pattern_id: explicit_pid.unwrap_or_default(),
                    source: source.clone(),
                    count_x,
                    count_y,
                    spacing_x_mm,
                    spacing_y_mm,
                    alternating_mirror_x: args.alternating_mirror_x,
                }],
                Some("CLI Apply Rectangular Pattern".to_string()),
                false,
            )
        }
        "polar" | "circular" | "polar-2d" => {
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
            (
                vec![PartPatternSpec::Polar2D {
                    pattern_id: explicit_pid.unwrap_or_default(),
                    source: source.clone(),
                    count,
                    center_xy_mm,
                    radius_mm,
                    start_angle_deg,
                    sweep_deg,
                    rotate_instances: args.rotate_instances.unwrap_or(true),
                }],
                Some("CLI Apply Polar Pattern".to_string()),
                false,
            )
        }
        "mirror" => {
            let plane_raw = args.mirror_plane.as_deref().unwrap_or("yz");
            let plane = MirrorPlane::parse(plane_raw).ok_or_else(|| {
                format!("invalid --mirror-plane '{plane_raw}'; expected yz/x or xz/y")
            })?;
            (
                vec![PartPatternSpec::Mirror {
                    pattern_id: explicit_pid.unwrap_or_default(),
                    source: source.clone(),
                    plane,
                    offset_mm: args.offset.unwrap_or(0.0),
                    keep_original: args.keep_original.unwrap_or(true),
                }],
                Some("CLI Apply Mirror Pattern".to_string()),
                false,
            )
        }
        "mirror-xy" | "quadrant" | "4-quadrant" => {
            let setup_ref = &proj.setups[idx];
            let mut reserved = Vec::new();
            let (pid_x, pid_y, pid_xy) = if let Some(base) = explicit_pid {
                (
                    format!("{base}_x"),
                    format!("{base}_y"),
                    format!("{base}_xy"),
                )
            } else {
                let px = allocate_unique_pattern_id(setup_ref, "mirror_x", &reserved);
                reserved.push(px.clone());
                let py = allocate_unique_pattern_id(setup_ref, "mirror_y", &reserved);
                reserved.push(py.clone());
                let pxy = allocate_unique_pattern_id(setup_ref, "mirror_xy", &reserved);
                (px, py, pxy)
            };
            let offset_mm = args.offset.unwrap_or(0.0);
            let keep_original = args.keep_original.unwrap_or(true);
            let mirrored_x_src = source.clone().with_instance(format!("{pid_x}_mirror_x"));
            (
                vec![
                    PartPatternSpec::Mirror {
                        pattern_id: pid_x,
                        source: source.clone(),
                        plane: MirrorPlane::Yz,
                        offset_mm,
                        keep_original,
                    },
                    PartPatternSpec::Mirror {
                        pattern_id: pid_y,
                        source: source.clone(),
                        plane: MirrorPlane::Xz,
                        offset_mm,
                        keep_original,
                    },
                    PartPatternSpec::Mirror {
                        pattern_id: pid_xy,
                        source: mirrored_x_src,
                        plane: MirrorPlane::Xz,
                        offset_mm,
                        keep_original: true,
                    },
                ],
                Some("CLI Apply 4-Quadrant Mirror-XY Pattern".to_string()),
                true,
            )
        }
        other => {
            return Err(format!(
                "invalid --mode '{other}'; expected rect, polar, mirror, mirror-xy, or clear"
            )
            .into());
        }
    };

    let qctx = QueryContext::empty().with_cad_docs(&part_cads);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::PartPatternApplied {
        setup_id,
        pattern_ids,
        total_generated_instances,
        mut reports,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::ApplyPartPattern {
            setup_idx: idx,
            specs,
            undo_label,
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for ApplyPartPattern".into());
    };
    let proj = session.into_document();

    // Verify composed CAD & Setup resolution succeed cleanly before writing!
    let composed = compose_setup_cad_document(&proj, idx, &part_cads)?;
    let _resolved = proj.setups[idx].resolve_with_sketches(
        &composed.doc,
        &proj.sketches,
        proj.display_units,
    )?;

    let report = if !is_mirror_xy && reports.len() == 1 {
        reports.remove(0)
    } else {
        PartPatternReport {
            setup_id,
            pattern_id: pattern_ids.first().cloned().unwrap_or_default(),
            mode: "mirror-xy".to_string(),
            source_part: source.to_selector_string(),
            derived_count: total_generated_instances,
            total_instance_count: proj.setups[idx].part_placements.len(),
            placements: proj.setups[idx].part_placements.clone(),
        }
    };

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    if args.json {
        #[derive(Serialize)]
        struct ApplyResp {
            output_path: String,
            pattern_ids: Vec<String>,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            #[serde(flatten)]
            report: PartPatternReport,
        }
        print_json(&ApplyResp {
            output_path: dest.display().to_string(),
            pattern_ids,
            invalidated_setup_ids,
            invalidated_op_ids,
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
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
    let qctx = QueryContext::empty().with_cad_docs(&part_cads);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SetupSheetNested {
        report,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::NestSetupSheet {
            setup_idx: idx,
            spec: Box::new(spec),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for NestSetupSheet".into());
    };
    let proj = session.into_document();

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
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            #[serde(flatten)]
            report: SheetNestReport,
        }
        print_json(&NestResp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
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
