//! MCP handlers for parametric part patterning (`setup_pattern_parts`), pure-Rust 2D true-shape
//! sheet nesting (`setup_nest_sheet`), and shared part-selector parsing helpers
//! (`parse_mcp_part_selector`), routed exclusively through [`ProjectSession::execute_with_context`].

use chip_cam::{
    GrainDirectionRule, MirrorPlane, PartPatternSpec, PartSelector, SheetNestQuantity,
    SheetNestSpec,
};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    compose_setup_cad_document, parse_part_key_selector,
};
use serde_json::{Value, json};

use super::{LoadedCadAssets, arg_bool, arg_str, arg_u32, find_setup_index};

fn opt_f64_strict(args: &Value, key: &str) -> Result<Option<f64>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let num = val
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("'{key}' must be a finite number"))?;
    Ok(Some(num))
}

fn cad_query_context(assets: &LoadedCadAssets) -> QueryContext<'_> {
    QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
}

/// Parses a part selector from MCP tool arguments (`part` as `<model_id>[:<body_index>][#<instance_id>]`,
/// or `model_id` with optional `body_index` and `instance_id`).
pub(crate) fn parse_mcp_part_selector(args: &Value) -> Result<PartSelector, String> {
    let mut sel = if let Some(part_raw) = arg_str(args, "part") {
        parse_part_key_selector(part_raw).map_err(|e| e.to_string())?
    } else if let Some(mid) = arg_str(args, "model_id") {
        let trimmed = mid.trim();
        if trimmed.is_empty() {
            return Err("'model_id' must not be empty".to_string());
        }
        PartSelector::whole_model(trimmed)
    } else {
        return Err("requires 'part' or 'model_id'".to_string());
    };
    if sel.body_index.is_none() {
        sel.body_index = arg_u32(args, "body_index");
    }
    if sel.instance_id.is_none() {
        sel.instance_id = arg_str(args, "instance_id")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(sel)
}

fn parse_center_xy(args: &Value) -> Result<[f64; 2], String> {
    let Some(val) = args.get("center_xy_mm").filter(|v| !v.is_null()) else {
        return Ok([0.0, 0.0]);
    };
    let arr = val
        .as_array()
        .ok_or_else(|| "'center_xy_mm' must be a 2-element number array [cx, cy]".to_string())?;
    if arr.len() != 2 {
        return Err("'center_xy_mm' must contain exactly 2 numbers [cx, cy]".to_string());
    }
    let cx = arr[0]
        .as_f64()
        .ok_or_else(|| "'center_xy_mm[0]' must be a finite number".to_string())?;
    let cy = arr[1]
        .as_f64()
        .ok_or_else(|| "'center_xy_mm[1]' must be a finite number".to_string())?;
    if !cx.is_finite() || !cy.is_finite() {
        return Err("'center_xy_mm' values must be finite".to_string());
    }
    Ok([cx, cy])
}

fn resolve_source_part(project: &ProjectDocument, args: &Value) -> Result<PartSelector, String> {
    if let Some(raw) = arg_str(args, "source_part").or_else(|| arg_str(args, "part")) {
        let mut sel = parse_part_key_selector(raw).map_err(|e| e.to_string())?;
        if sel.body_index.is_none() {
            sel.body_index = arg_u32(args, "body_index");
        }
        if sel.instance_id.is_none() {
            sel.instance_id = arg_str(args, "instance_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        Ok(sel)
    } else if let Some(mid) = arg_str(args, "model_id") {
        let mut sel = PartSelector::whole_model(mid.trim());
        sel.body_index = arg_u32(args, "body_index");
        sel.instance_id = arg_str(args, "instance_id")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Ok(sel)
    } else if let Some(primary) = project.primary_part_model() {
        Ok(PartSelector::whole_model(primary.id.clone()))
    } else {
        Err("no part model found in project; supply 'source_part'".to_string())
    }
}

fn build_mirror_xy_batch(
    setup: &chip_cam::Setup,
    explicit_base: Option<&str>,
    source: &PartSelector,
    offset_mm: f64,
    keep_original: bool,
) -> Vec<PartPatternSpec> {
    let (pid_x, pid_y, pid_xy) = if let Some(base) = explicit_base {
        (
            format!("{base}_x"),
            format!("{base}_y"),
            format!("{base}_xy"),
        )
    } else {
        let mut n = 1usize;
        loop {
            let x = format!("mirror_x_{n}");
            let y = format!("mirror_y_{n}");
            let xy = format!("mirror_xy_{n}");
            let used = setup.part_patterns.iter().any(|p| {
                let id = p.pattern_id();
                id == x || id == y || id == xy
            });
            if !used {
                break (x, y, xy);
            }
            n += 1;
        }
    };

    vec![
        PartPatternSpec::Mirror {
            pattern_id: pid_x.clone(),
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
            source: source.clone().with_instance(format!("{pid_x}_mirror_x")),
            plane: MirrorPlane::Xz,
            offset_mm,
            keep_original: true,
        },
    ]
}

pub(crate) fn tool_setup_pattern_parts(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(session.doc(), setup_sel)?;

    let action = arg_str(args, "action")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "apply".to_string());
    let mode_raw = arg_str(args, "mode").map(|s| s.trim().to_ascii_lowercase().replace('-', "_"));

    if action == "list" {
        let setup = &session.doc().setups[idx];
        return Ok(json!({
            "setup_id": setup.id,
            "part_patterns": setup.part_patterns,
            "part_placements": setup.part_placements,
            "pattern_count": setup.part_patterns.len(),
            "placement_count": setup.part_placements.len(),
        }));
    }

    let is_clear_action = action == "clear"
        || arg_bool(args, "clear").unwrap_or(false)
        || mode_raw.as_deref() == Some("clear");
    let is_remove_action = action == "remove" || mode_raw.as_deref() == Some("remove");

    if is_clear_action || is_remove_action {
        let pattern_id = arg_str(args, "pattern_id")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let clear_sheet_nest = arg_bool(args, "clear_sheet_nest").unwrap_or(is_clear_action);
        let outcome = session
            .execute(ProjectCommand::RemovePartPattern {
                setup_idx: idx,
                pattern_id,
                clear_sheet_nest,
            })
            .map_err(|e| e.to_string())?;
        let CommandOutcome::PartPatternRemoved {
            report,
            sheet_nest_cleared,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } = outcome
        else {
            return Err("unexpected command outcome for RemovePartPattern".to_string());
        };
        return Ok(json!({
            "setup_id": report.setup_id,
            "action": "clear",
            "removed_pattern_ids": report.removed_pattern_ids,
            "removed_instance_count": report.removed_instance_count,
            "remaining_placement_count": report.remaining_placement_count,
            "sheet_nest_cleared": sheet_nest_cleared,
            "changed": changed,
            "invalidated_setup_ids": invalidated_setup_ids,
            "invalidated_op_ids": invalidated_op_ids,
            "placements": session.doc().setups[idx].part_placements,
        }));
    }

    if action != "apply" {
        return Err(format!(
            "unsupported setup_pattern_parts action '{action}'; expected apply, clear, remove, or list"
        ));
    }

    let mirror_xy_flag = arg_bool(args, "mirror_xy").unwrap_or(false);
    let mode = if let Some(m) = mode_raw {
        m
    } else if mirror_xy_flag {
        "mirror_xy".to_string()
    } else {
        return Err(
            "setup_pattern_parts requires 'mode' ('rect', 'polar', 'mirror', 'mirror_xy', or 'clear')"
                .to_string(),
        );
    };
    let source = resolve_source_part(session.doc(), args)?;
    let explicit_pid = arg_str(args, "pattern_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let plane_raw = arg_str(args, "mirror_plane")
        .or_else(|| arg_str(args, "plane"))
        .map(|s| s.trim().to_ascii_lowercase());
    let is_mirror_xy = matches!(
        mode.as_str(),
        "mirror_xy" | "mirror_both" | "quad" | "four_quadrant"
    ) || (mode == "mirror"
        && (mirror_xy_flag || matches!(plane_raw.as_deref(), Some("xy" | "both"))));

    let (specs, undo_label): (Vec<PartPatternSpec>, Option<String>) = if is_mirror_xy {
        let offset_mm = opt_f64_strict(args, "offset_mm")?
            .or(opt_f64_strict(args, "offset")?)
            .unwrap_or(0.0);
        let keep_original = arg_bool(args, "keep_original").unwrap_or(true);
        let batch = build_mirror_xy_batch(
            &session.doc().setups[idx],
            explicit_pid,
            &source,
            offset_mm,
            keep_original,
        );
        (batch, Some("Apply 4-Quadrant MirrorXY Pattern".to_string()))
    } else {
        let pattern_id = explicit_pid.unwrap_or_default().to_string();
        let spec = match mode.as_str() {
            "rect" | "rectangular" | "rectangular_2d" | "grid" => {
                let count_x = arg_u32(args, "count_x").unwrap_or(1);
                let count_y = arg_u32(args, "count_y").unwrap_or(1);
                let spacing_x_mm = opt_f64_strict(args, "spacing_x_mm")?
                    .or(opt_f64_strict(args, "spacing_x")?)
                    .unwrap_or(0.0);
                let spacing_y_mm = opt_f64_strict(args, "spacing_y_mm")?
                    .or(opt_f64_strict(args, "spacing_y")?)
                    .unwrap_or(0.0);
                let alternating_mirror_x = arg_bool(args, "alternating_mirror_x").unwrap_or(false);
                PartPatternSpec::Rectangular2D {
                    pattern_id,
                    source: source.clone(),
                    count_x,
                    count_y,
                    spacing_x_mm,
                    spacing_y_mm,
                    alternating_mirror_x,
                }
            }
            "polar" | "circular" | "polar_2d" => {
                let count = arg_u32(args, "count")
                    .ok_or_else(|| "polar mode requires integer 'count'".to_string())?;
                let center_xy_mm = parse_center_xy(args)?;
                let radius_mm = opt_f64_strict(args, "radius_mm")?
                    .or(opt_f64_strict(args, "radius")?)
                    .unwrap_or(0.0);
                let start_angle_deg = opt_f64_strict(args, "start_angle_deg")?
                    .or(opt_f64_strict(args, "start_angle")?)
                    .unwrap_or(0.0);
                let sweep_opt = opt_f64_strict(args, "sweep_deg")?;
                let step_opt =
                    opt_f64_strict(args, "step_angle_deg")?.or(opt_f64_strict(args, "step_angle")?);
                if sweep_opt.is_some() && step_opt.is_some() {
                    return Err(
                        "specify either 'sweep_deg' or 'step_angle_deg', not both".to_string()
                    );
                }
                let sweep_deg = if let Some(sw) = sweep_opt {
                    sw
                } else if let Some(step) = step_opt {
                    if !step.is_finite() || step.abs() <= 1e-6 {
                        return Err(format!(
                            "invalid step_angle_deg '{step}'; must be finite and non-zero"
                        ));
                    }
                    if (step.abs() * f64::from(count) - 360.0).abs() <= 1e-6 {
                        step.signum() * 360.0
                    } else {
                        step * f64::from(count.saturating_sub(1))
                    }
                } else {
                    360.0
                };
                let rotate_instances = arg_bool(args, "rotate_instances").unwrap_or(true);
                PartPatternSpec::Polar2D {
                    pattern_id,
                    source: source.clone(),
                    count,
                    center_xy_mm,
                    radius_mm,
                    start_angle_deg,
                    sweep_deg,
                    rotate_instances,
                }
            }
            "mirror" => {
                let pr = plane_raw.as_deref().unwrap_or("yz");
                let plane = MirrorPlane::parse(pr).ok_or_else(|| {
                    format!("invalid mirror_plane '{pr}'; expected 'yz'/'x', 'xz'/'y', or 'xy'")
                })?;
                let offset_mm = opt_f64_strict(args, "offset_mm")?
                    .or(opt_f64_strict(args, "offset")?)
                    .unwrap_or(0.0);
                let keep_original = arg_bool(args, "keep_original").unwrap_or(true);
                PartPatternSpec::Mirror {
                    pattern_id,
                    source: source.clone(),
                    plane,
                    offset_mm,
                    keep_original,
                }
            }
            other => {
                return Err(format!(
                    "invalid pattern mode '{other}'; expected rect, polar, mirror, mirror_xy, or clear"
                ));
            }
        };
        (vec![spec], None)
    };

    let qctx = cad_query_context(assets);
    let outcome = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: idx,
                specs,
                undo_label,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;

    let CommandOutcome::PartPatternApplied {
        setup_id,
        pattern_ids,
        total_generated_instances,
        reports,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = outcome
    else {
        return Err("unexpected command outcome for ApplyPartPattern".to_string());
    };

    let _composed = compose_setup_cad_document(session.doc(), idx, &assets.part_cads)?;

    if is_mirror_xy {
        let setup_placements = &session.doc().setups[idx].part_placements;
        return Ok(json!({
            "setup_id": setup_id,
            "pattern_id": pattern_ids.first().cloned().unwrap_or_default(),
            "pattern_ids": pattern_ids,
            "mode": "mirror_xy",
            "source_part": source.to_string(),
            "derived_count": total_generated_instances,
            "instance_count": setup_placements.len(),
            "total_instance_count": setup_placements.len(),
            "invalidated_setup_ids": invalidated_setup_ids,
            "invalidated_op_ids": invalidated_op_ids,
            "placements": setup_placements,
        }));
    }

    let report = reports
        .into_iter()
        .next()
        .ok_or_else(|| "ApplyPartPattern returned no reports".to_string())?;
    Ok(json!({
        "setup_id": report.setup_id,
        "pattern_id": report.pattern_id,
        "pattern_ids": pattern_ids,
        "mode": report.mode,
        "source_part": report.source_part,
        "derived_count": report.derived_count,
        "instance_count": report.total_instance_count,
        "total_instance_count": report.total_instance_count,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
        "placements": report.placements,
    }))
}

fn parse_mcp_nest_quantities(args: &Value) -> Result<Vec<SheetNestQuantity>, String> {
    let Some(val) = args.get("quantities").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    if let Some(arr) = val.as_array() {
        let mut out = Vec::with_capacity(arr.len());
        for (i, item) in arr.iter().enumerate() {
            let obj = item.as_object().ok_or_else(|| {
                format!("quantities[{i}] must be an object with 'part' and 'quantity'")
            })?;
            let part_raw = obj
                .get("part")
                .or_else(|| obj.get("part_key"))
                .or_else(|| obj.get("model_id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("quantities[{i}] missing non-empty 'part' string"))?;
            let part = parse_part_key_selector(part_raw).map_err(|e| e.to_string())?;
            let qty = obj
                .get("quantity")
                .or_else(|| obj.get("qty"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| format!("quantities[{i}] missing integer 'quantity'"))?;
            out.push(SheetNestQuantity {
                part,
                quantity: qty,
            });
        }
        return Ok(out);
    }
    if let Some(map) = val.as_object() {
        let mut out = Vec::with_capacity(map.len());
        for (k, v) in map {
            let part = parse_part_key_selector(k).map_err(|e| e.to_string())?;
            let qty = v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("quantities['{k}'] must be a non-negative integer"))?;
            out.push(SheetNestQuantity {
                part,
                quantity: qty,
            });
        }
        return Ok(out);
    }
    Err(
        "'quantities' must be an array of {part, quantity} objects or a {part: qty} map"
            .to_string(),
    )
}

pub(crate) fn tool_setup_nest_sheet(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(session.doc(), setup_sel)?;

    let sheet_width_mm = opt_f64_strict(args, "sheet_width_mm")?
        .or(opt_f64_strict(args, "sheet_width")?)
        .ok_or_else(|| "setup_nest_sheet requires numeric 'sheet_width_mm'".to_string())?;
    let sheet_height_mm = opt_f64_strict(args, "sheet_height_mm")?
        .or(opt_f64_strict(args, "sheet_height")?)
        .ok_or_else(|| "setup_nest_sheet requires numeric 'sheet_height_mm'".to_string())?;
    let border_margin_mm = opt_f64_strict(args, "border_margin_mm")?
        .or(opt_f64_strict(args, "margin_mm")?)
        .or(opt_f64_strict(args, "margin")?)
        .unwrap_or(5.0);
    let tool_diameter_mm =
        opt_f64_strict(args, "tool_diameter_mm")?.or(opt_f64_strict(args, "tool_diameter")?);
    let explicit_spacing =
        opt_f64_strict(args, "part_spacing_mm")?.or(opt_f64_strict(args, "part_spacing")?);
    let part_spacing_mm = match (explicit_spacing, tool_diameter_mm) {
        (Some(sp), _) => sp,
        (None, Some(_)) => 0.0,
        (None, None) => 6.0,
    };

    let grain_raw = arg_str(args, "grain_rule")
        .or_else(|| arg_str(args, "grain"))
        .unwrap_or("locked");
    let angle_step_deg =
        opt_f64_strict(args, "angle_step_deg")?.or(opt_f64_strict(args, "angle_step")?);
    let grain_rule =
        GrainDirectionRule::parse(grain_raw, angle_step_deg).map_err(|e| e.to_string())?;
    let allow_mirror = arg_bool(args, "allow_mirror").unwrap_or(false);
    let sync_stock = arg_bool(args, "sync_stock").unwrap_or(false);
    let quantities = parse_mcp_nest_quantities(args)?;

    let spec = SheetNestSpec {
        sheet_width_mm,
        sheet_height_mm,
        border_margin_mm,
        part_spacing_mm,
        tool_diameter_mm,
        grain_rule,
        allow_mirror,
        sync_stock,
        quantities,
    };

    let qctx = cad_query_context(assets);
    let outcome = session
        .execute_with_context(
            ProjectCommand::NestSetupSheet {
                setup_idx: idx,
                spec: Box::new(spec),
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;

    let CommandOutcome::SetupSheetNested { report, .. } = outcome else {
        return Err("unexpected command outcome for NestSetupSheet".to_string());
    };

    if report.placed_count > 0 {
        let _composed = compose_setup_cad_document(session.doc(), idx, &assets.part_cads)?;
    }

    let mut out = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "placements".to_string(),
            serde_json::to_value(&session.doc().setups[idx].part_placements)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot};
    use chip_project::ModelEntry;

    fn make_part_session() -> (ProjectSession, LoadedCadAssets) {
        let step_bytes =
            chip_fixtures::sample_machined_plate_step().expect("sample machined plate step");
        let kernel = MonstertruckKernel;
        let cad = kernel
            .load_step_bytes("plate.step", step_bytes.as_bytes(), 0.05)
            .expect("load step bytes");

        let mut doc = ProjectDocument::new("Nesting & Pattern MCP Test");
        let mut op = Operation::new("op_face", "Face 1", OperationKind::Facing);
        op.runtime_status = OperationStatus::Clean;
        doc.setups[0].operations.push(op);

        // Add downstream carryover setup with Clean op to verify transitive dirtying.
        let mut s2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
        s2.carryover_from_setup_id = Some(doc.setups[0].id.clone());
        let mut op2 = Operation::new("op_face_2", "Face 2", OperationKind::Facing);
        op2.runtime_status = OperationStatus::Clean;
        s2.operations.push(op2);
        doc.setups.push(s2);

        let mut session = ProjectSession::new(doc);
        session
            .execute(ProjectCommand::AddModel {
                entry: ModelEntry::new("plate", "plate.step", ""),
                explicit_id: Some("plate".to_string()),
                insert_at: None,
                upsert: false,
                record_undo: false,
                undo_label: None,
            })
            .expect("add plate model");
        session.set_operation_runtime_status(0, 0, OperationStatus::Clean);
        session.set_operation_runtime_status(1, 0, OperationStatus::Clean);

        let mut assets = LoadedCadAssets::default();
        assets.set_part("plate", cad);
        (session, assets)
    }

    #[test]
    fn pattern_manage_atomic_mirror_xy_single_undo_and_clear_sheet_nest_parity() {
        let (mut session, assets) = make_part_session();
        assert_eq!(session.undo_len(), 0);

        // 1. Atomic 4-quadrant mirror_xy creates 4 placements (3 derived) under ONE Undo step!
        let res = tool_setup_pattern_parts(
            &mut session,
            &assets,
            &json!({
                "mode": "mirror_xy",
                "source_part": "plate",
                "offset_mm": 120.0,
                "keep_original": true
            }),
        )
        .expect("mirror_xy pattern succeeds");
        assert_eq!(res["mode"], json!("mirror_xy"));
        assert_eq!(res["pattern_ids"].as_array().unwrap().len(), 3);
        assert_eq!(res["derived_count"], json!(3));
        assert_eq!(res["total_instance_count"], json!(4));
        assert_eq!(session.undo_len(), 1);
        assert_eq!(session.doc().setups[0].part_placements.len(), 4);
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            session.doc().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        // Single Undo removes all 3 derived instances & 3 patterns atomically
        assert!(session.undo().is_some());
        assert_eq!(session.doc().setups[0].part_patterns.len(), 0);
        assert!(session.doc().setups[0].part_placements.len() <= 1);
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );

        // 2. Nest sheet populates setup.sheet_nest, and action='clear' clears setup.sheet_nest too!
        let nest_res = tool_setup_nest_sheet(
            &mut session,
            &assets,
            &json!({
                "sheet_width_mm": 300.0,
                "sheet_height_mm": 180.0,
                "border_margin_mm": 10.0,
                "part_spacing_mm": 6.0,
                "quantities": [{ "part": "plate", "quantity": 2 }]
            }),
        )
        .expect("nest_sheet succeeds");
        assert_eq!(nest_res["placed_count"], json!(2));
        assert!(session.doc().setups[0].sheet_nest.is_some());
        assert_eq!(session.undo_len(), 1);

        let clear_res =
            tool_setup_pattern_parts(&mut session, &assets, &json!({ "action": "clear" }))
                .expect("clear patterns & sheet nest");
        assert_eq!(clear_res["sheet_nest_cleared"], json!(true));
        assert!(session.doc().setups[0].part_patterns.is_empty());
        assert!(session.doc().setups[0].sheet_nest.is_none());
        assert_eq!(session.undo_len(), 2);

        // Single Undo restores both the nested placements and setup.sheet_nest
        assert!(session.undo().is_some());
        assert!(session.doc().setups[0].sheet_nest.is_some());
    }

    #[test]
    fn nest_sheet_rejects_oversized_part_with_zero_undo_and_supports_success_undo() {
        let (mut session, assets) = make_part_session();
        assert_eq!(session.undo_len(), 0);

        // Invalid non-positive sheet dimensions fail with zero Undo and zero mutation
        let err_dim = tool_setup_nest_sheet(
            &mut session,
            &assets,
            &json!({
                "sheet_width_mm": 0.0,
                "sheet_height_mm": 180.0,
                "border_margin_mm": 5.0,
                "part_spacing_mm": 6.0,
                "quantities": [{ "part": "plate", "quantity": 1 }]
            }),
        );
        assert!(err_dim.is_err(), "zero sheet width must be rejected");
        assert_eq!(
            session.undo_len(),
            0,
            "failed nest_sheet must push zero Undo snapshots"
        );
        assert!(session.doc().setups[0].sheet_nest.is_none());

        // Oversized part on tiny sheet (0 parts fit) is rejected with zero Undo and untouched state
        let err_oversized = tool_setup_nest_sheet(
            &mut session,
            &assets,
            &json!({
                "sheet_width_mm": 10.0,
                "sheet_height_mm": 10.0,
                "border_margin_mm": 1.0,
                "part_spacing_mm": 2.0,
                "quantities": [{ "part": "plate", "quantity": 1 }]
            }),
        );
        assert!(
            err_oversized.is_err(),
            "oversized part that cannot fit on sheet must be rejected"
        );
        assert_eq!(
            session.undo_len(),
            0,
            "rejected oversized nest_sheet must push zero Undo snapshots"
        );
        assert!(session.doc().setups[0].sheet_nest.is_none());

        // Unknown pattern_id removal fails with zero Undo
        let err_pat = tool_setup_pattern_parts(
            &mut session,
            &assets,
            &json!({ "action": "remove", "pattern_id": "does_not_exist" }),
        );
        assert!(err_pat.is_err());
        assert_eq!(session.undo_len(), 0);

        // Valid sheet nest pushes 1 Undo entry and cleanly reverts on Undo
        let ok = tool_setup_nest_sheet(
            &mut session,
            &assets,
            &json!({
                "sheet_width_mm": 300.0,
                "sheet_height_mm": 180.0,
                "border_margin_mm": 10.0,
                "part_spacing_mm": 6.0,
                "quantities": [{ "part": "plate", "quantity": 2 }]
            }),
        )
        .expect("valid nest_sheet succeeds");
        assert_eq!(ok["placed_count"], json!(2));
        assert_eq!(session.undo_len(), 1);
        assert!(session.undo().is_some());
        assert!(session.doc().setups[0].sheet_nest.is_none());
    }
}
