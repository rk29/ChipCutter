//! MCP handlers for parametric part patterning (`setup_pattern_parts`), pure-Rust 2D true-shape
//! sheet nesting (`setup_nest_sheet`), and shared part-selector parsing helpers
//! (`parse_mcp_part_selector`).

use chip_cam::{
    GrainDirectionRule, MirrorPlane, PartPatternSpec, PartSelector, SheetNestQuantity,
    SheetNestSpec,
};
use chip_project::{
    ProjectDocument, apply_part_pattern, compose_setup_cad_document, nest_setup_sheet,
    next_pattern_id, parse_part_key_selector, remove_part_pattern,
};
use serde_json::{Value, json};

use super::{LoadedCadAssets, arg_bool, arg_f64, arg_str, arg_u32, find_setup_index};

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

pub(crate) fn tool_setup_pattern_parts(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(project, setup_sel)?;

    let action = arg_str(args, "action")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "apply".to_string());
    let mode_raw = arg_str(args, "mode").map(|s| s.trim().to_ascii_lowercase().replace('-', "_"));

    if action == "list" {
        let setup = &project.setups[idx];
        return Ok(json!({
            "setup_id": setup.id,
            "part_patterns": setup.part_patterns,
            "part_placements": setup.part_placements,
            "pattern_count": setup.part_patterns.len(),
            "placement_count": setup.part_placements.len(),
        }));
    }

    if action == "clear"
        || action == "remove"
        || arg_bool(args, "clear").unwrap_or(false)
        || mode_raw.as_deref() == Some("clear")
        || mode_raw.as_deref() == Some("remove")
    {
        let pattern_id = arg_str(args, "pattern_id")
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let report = remove_part_pattern(project, idx, pattern_id).map_err(|e| e.to_string())?;
        return Ok(json!({
            "setup_id": report.setup_id,
            "action": "clear",
            "removed_pattern_ids": report.removed_pattern_ids,
            "removed_instance_count": report.removed_instance_count,
            "remaining_placement_count": report.remaining_placement_count,
            "placements": project.setups[idx].part_placements,
        }));
    }

    if action != "apply" {
        return Err(format!(
            "unsupported setup_pattern_parts action '{action}'; expected apply, clear, remove, or list"
        ));
    }

    let mode = mode_raw.ok_or_else(|| {
        "setup_pattern_parts requires 'mode' ('rect', 'polar', 'mirror', or 'clear')".to_string()
    })?;
    let source = resolve_source_part(project, args)?;

    let spec = match mode.as_str() {
        "rect" | "rectangular" | "rectangular_2d" | "grid" => {
            let pattern_id = arg_str(args, "pattern_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| next_pattern_id(&project.setups[idx], "rect"));
            let count_x = arg_u32(args, "count_x").unwrap_or(1);
            let count_y = arg_u32(args, "count_y").unwrap_or(1);
            let spacing_x_mm = arg_f64(args, "spacing_x_mm")
                .or_else(|| arg_f64(args, "spacing_x"))
                .unwrap_or(0.0);
            let spacing_y_mm = arg_f64(args, "spacing_y_mm")
                .or_else(|| arg_f64(args, "spacing_y"))
                .unwrap_or(0.0);
            let alternating_mirror_x = arg_bool(args, "alternating_mirror_x").unwrap_or(false);
            PartPatternSpec::Rectangular2D {
                pattern_id,
                source,
                count_x,
                count_y,
                spacing_x_mm,
                spacing_y_mm,
                alternating_mirror_x,
            }
        }
        "polar" | "circular" | "polar_2d" => {
            let pattern_id = arg_str(args, "pattern_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| next_pattern_id(&project.setups[idx], "polar"));
            let count = arg_u32(args, "count")
                .ok_or_else(|| "polar mode requires integer 'count'".to_string())?;
            let center_xy_mm = parse_center_xy(args)?;
            let radius_mm = arg_f64(args, "radius_mm")
                .or_else(|| arg_f64(args, "radius"))
                .unwrap_or(0.0);
            let start_angle_deg = arg_f64(args, "start_angle_deg")
                .or_else(|| arg_f64(args, "start_angle"))
                .unwrap_or(0.0);
            let sweep_opt = arg_f64(args, "sweep_deg");
            let step_opt = arg_f64(args, "step_angle_deg").or_else(|| arg_f64(args, "step_angle"));
            if sweep_opt.is_some() && step_opt.is_some() {
                return Err("specify either 'sweep_deg' or 'step_angle_deg', not both".to_string());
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
                source,
                count,
                center_xy_mm,
                radius_mm,
                start_angle_deg,
                sweep_deg,
                rotate_instances,
            }
        }
        "mirror" => {
            let pattern_id = arg_str(args, "pattern_id")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| next_pattern_id(&project.setups[idx], "mirror"));
            let plane_raw = arg_str(args, "mirror_plane")
                .or_else(|| arg_str(args, "plane"))
                .unwrap_or("yz");
            let plane = MirrorPlane::parse(plane_raw).ok_or_else(|| {
                format!("invalid mirror_plane '{plane_raw}'; expected 'yz'/'x' or 'xz'/'y'")
            })?;
            let offset_mm = arg_f64(args, "offset_mm")
                .or_else(|| arg_f64(args, "offset"))
                .unwrap_or(0.0);
            let keep_original = arg_bool(args, "keep_original").unwrap_or(true);
            PartPatternSpec::Mirror {
                pattern_id,
                source,
                plane,
                offset_mm,
                keep_original,
            }
        }
        other => {
            return Err(format!(
                "invalid pattern mode '{other}'; expected rect, polar, mirror, or clear"
            ));
        }
    };

    let report =
        apply_part_pattern(project, idx, &assets.part_cads, spec).map_err(|e| e.to_string())?;
    let _composed = compose_setup_cad_document(project, idx, &assets.part_cads)?;

    Ok(json!({
        "setup_id": report.setup_id,
        "pattern_id": report.pattern_id,
        "mode": report.mode,
        "source_part": report.source_part,
        "derived_count": report.derived_count,
        "instance_count": report.total_instance_count,
        "total_instance_count": report.total_instance_count,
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
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(project, setup_sel)?;

    let sheet_width_mm = arg_f64(args, "sheet_width_mm")
        .or_else(|| arg_f64(args, "sheet_width"))
        .ok_or_else(|| "setup_nest_sheet requires numeric 'sheet_width_mm'".to_string())?;
    let sheet_height_mm = arg_f64(args, "sheet_height_mm")
        .or_else(|| arg_f64(args, "sheet_height"))
        .ok_or_else(|| "setup_nest_sheet requires numeric 'sheet_height_mm'".to_string())?;
    let border_margin_mm = arg_f64(args, "border_margin_mm")
        .or_else(|| arg_f64(args, "margin_mm"))
        .or_else(|| arg_f64(args, "margin"))
        .unwrap_or(5.0);
    let tool_diameter_mm =
        arg_f64(args, "tool_diameter_mm").or_else(|| arg_f64(args, "tool_diameter"));
    let explicit_spacing =
        arg_f64(args, "part_spacing_mm").or_else(|| arg_f64(args, "part_spacing"));
    let part_spacing_mm = match (explicit_spacing, tool_diameter_mm) {
        (Some(sp), _) => sp,
        (None, Some(_)) => 0.0,
        (None, None) => 6.0,
    };

    let grain_raw = arg_str(args, "grain_rule")
        .or_else(|| arg_str(args, "grain"))
        .unwrap_or("locked");
    let angle_step_deg = arg_f64(args, "angle_step_deg").or_else(|| arg_f64(args, "angle_step"));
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

    let report =
        nest_setup_sheet(project, idx, &assets.part_cads, &spec).map_err(|e| e.to_string())?;
    if report.placed_count > 0 {
        let _composed = compose_setup_cad_document(project, idx, &assets.part_cads)?;
    }

    let mut out = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "placements".to_string(),
            serde_json::to_value(&project.setups[idx].part_placements)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(out)
}
