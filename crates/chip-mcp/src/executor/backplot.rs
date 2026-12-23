use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use chip_cad::{encode_binary_stl, load_model_bytes_cad_doc};
use chip_cam::{ResolvedStockGeometry, StockAxis};
use chip_gcode::{ArcCenterInputMode, ParseOptions, UnitsFallback};
use chip_math::DVec3;
use chip_project::{
    BackplotReport, BackplotRequest, BackplotStockSpec, BackplotToolBinding, run_gcode_backplot,
};
use chip_sim::{
    SimComputeBackendChoice, SimEngineKind, SimMeshOptions, SimResolution, SimStockColorMode,
    SimVerificationConfig, format_cycle_time_hms,
};
use chip_tools::{CutterGeometry, ToolLibrary};
use serde_json::{Value, json};

use crate::executor::{McpSessionContext, arg_bool, arg_f64, arg_str, resolve_machine_for_session};
use chip_project::ProjectDocument;

/// Validates that a user-supplied input path stays strictly within the active workspace root
/// (`ctx.project_dir` when set, else process CWD) and contains no `..` traversal components.
pub(crate) fn resolve_workspace_scoped_input_path(
    ctx: &McpSessionContext,
    raw: &str,
    field_name: &str,
) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("'{field_name}' cannot be empty"));
    }
    let rel_or_abs = PathBuf::from(trimmed);
    for comp in rel_or_abs.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!(
                "'{field_name}' path '{trimmed}' is rejected: parent directory traversal (`..`) is not permitted"
            ));
        }
    }

    let root = workspace_root(ctx)?;
    let candidate = if rel_or_abs.is_absolute() {
        rel_or_abs
    } else {
        root.join(&rel_or_abs)
    };
    let canon = std::fs::canonicalize(&candidate).map_err(|e| {
        format!(
            "failed to resolve '{field_name}' path '{}': {e}",
            candidate.display()
        )
    })?;
    if !canon.starts_with(&root) {
        return Err(format!(
            "'{field_name}' path '{}' escapes workspace root '{}'",
            canon.display(),
            root.display()
        ));
    }
    Ok(canon)
}

/// Validates that a user-supplied output path stays strictly within the active workspace root
/// and contains no `..` traversal components (works even before parent directories exist).
pub(crate) fn resolve_workspace_scoped_output_path(
    ctx: &McpSessionContext,
    raw: &str,
    field_name: &str,
) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("'{field_name}' cannot be empty"));
    }
    let rel_or_abs = PathBuf::from(trimmed);
    for comp in rel_or_abs.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(format!(
                "'{field_name}' path '{trimmed}' is rejected: parent directory traversal (`..`) is not permitted"
            ));
        }
    }

    let root = workspace_root(ctx)?;
    let candidate = if rel_or_abs.is_absolute() {
        rel_or_abs
    } else {
        root.join(&rel_or_abs)
    };

    // Walk up to the nearest existing ancestor and canonicalize it to defeat symlink escapes.
    let mut existing = candidate.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }
    let canon_existing = std::fs::canonicalize(existing).map_err(|e| {
        format!(
            "failed to resolve ancestor directory for '{field_name}' path '{}': {e}",
            candidate.display()
        )
    })?;
    let mut resolved = canon_existing;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }

    if !resolved.starts_with(&root) {
        return Err(format!(
            "'{field_name}' path '{}' escapes workspace root '{}'",
            resolved.display(),
            root.display()
        ));
    }
    Ok(resolved)
}

fn workspace_root(ctx: &McpSessionContext) -> Result<PathBuf, String> {
    let base = match &ctx.project_dir {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()
            .map_err(|e| format!("failed to determine current working directory: {e}"))?,
    };
    std::fs::canonicalize(&base).or(Ok(base))
}

fn parse_vec3_array(val: &Value, field: &str) -> Result<DVec3, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{field}' must be a 3-element numeric array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{field}' must have exactly 3 numbers"));
    }
    let mut out = [0.0_f64; 3];
    for (i, v) in arr.iter().enumerate() {
        let n = v
            .as_f64()
            .ok_or_else(|| format!("'{field}[{i}]' must be a number"))?;
        if !n.is_finite() {
            return Err(format!("'{field}[{i}]' must be finite"));
        }
        out[i] = n;
    }
    Ok(DVec3::new(out[0], out[1], out[2]))
}

/// Parses optional `tools` JSON field into `BTreeMap<u32, BackplotToolBinding>`.
pub fn parse_backplot_tools_json(
    val: Option<&Value>,
) -> Result<BTreeMap<u32, BackplotToolBinding>, String> {
    let mut out = BTreeMap::new();
    let Some(v) = val else {
        return Ok(out);
    };
    if v.is_null() {
        return Ok(out);
    }

    if let Some(arr) = v.as_array() {
        for item in arr {
            if let Some(obj) = item.as_object() {
                let tnum = obj
                    .get("tool_number")
                    .or_else(|| obj.get("t"))
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0)
                    .ok_or_else(|| {
                        "each entry in 'tools' must provide a positive integer 'tool_number'"
                            .to_string()
                    })?;
                let binding = parse_tool_object(obj, tnum)?;
                out.insert(tnum, binding);
            } else {
                return Err("each entry in 'tools' array must be an object".to_string());
            }
        }
        return Ok(out);
    }

    if let Some(map) = v.as_object() {
        for (k, entry) in map {
            let trimmed = k
                .trim()
                .strip_prefix('T')
                .or_else(|| k.trim().strip_prefix('t'))
                .unwrap_or(k.trim());
            let tnum: u32 = trimmed
                .parse()
                .map_err(|_| format!("invalid tool number key '{k}' in 'tools' map"))?;
            if tnum == 0 {
                return Err("tool number must be >= 1 in 'tools'".to_string());
            }
            let obj = entry
                .as_object()
                .ok_or_else(|| format!("tool entry '{k}' must be an object"))?;
            let binding = parse_tool_object(obj, tnum)?;
            out.insert(tnum, binding);
        }
        return Ok(out);
    }

    Err("'tools' must be an array of tool specs or an object keyed by tool number".to_string())
}

fn parse_tool_object(
    obj: &serde_json::Map<String, Value>,
    tnum: u32,
) -> Result<BackplotToolBinding, String> {
    let flute_length_mm = opt_pos_f64(obj, "flute_length_mm", tnum)?;
    let stickout_length_mm = opt_pos_f64(obj, "stickout_length_mm", tnum)?;
    let shank_diameter_mm = opt_pos_f64(obj, "shank_diameter_mm", tnum)?;
    let corner_radius_mm = opt_pos_f64(obj, "corner_radius_mm", tnum)?;
    let tip_diameter_mm = opt_nonneg_f64(obj, "tip_diameter_mm", tnum)?;
    let included_angle_deg = opt_pos_f64(obj, "included_angle_deg", tnum)?;
    if let Some(ang) = included_angle_deg
        && ang >= 180.0
    {
        return Err(format!("'included_angle_deg' for T{tnum} must be < 180"));
    }
    let taper_angle_deg = opt_pos_f64(obj, "taper_angle_deg", tnum)?;
    if let Some(ang) = taper_angle_deg
        && ang >= 45.0
    {
        return Err(format!("'taper_angle_deg' for T{tnum} must be < 45"));
    }

    let explicit_tapered_ball = obj
        .get("is_tapered_ball")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let kind = obj
        .get("type")
        .or_else(|| obj.get("kind"))
        .and_then(Value::as_str)
        .map(|s| s.to_ascii_lowercase().replace('-', "_"))
        .unwrap_or_else(|| {
            if explicit_tapered_ball {
                "tapered_ball".to_string()
            } else {
                "flat".to_string()
            }
        });
    let (is_ball, is_tapered_ball, is_drill, is_chamfer) = match kind.as_str() {
        "flat" | "flat_endmill" | "endmill" => (false, explicit_tapered_ball, false, false),
        "ball" | "ball_endmill" => (!explicit_tapered_ball, explicit_tapered_ball, false, false),
        "tapered_ball" | "tapered_ball_endmill" | "tapered_ball_nose" => {
            (false, true, false, false)
        }
        "bull" | "bull_nose" | "bullnose" => (false, false, false, false),
        "drill" | "twist_drill" => (false, false, true, false),
        "chamfer" | "chamfer_mill" | "vbit" => (false, false, false, true),
        other => {
            return Err(format!(
                "unsupported tool type '{other}' for T{tnum} (expected flat, ball, tapered_ball, bull, drill, or chamfer)"
            ));
        }
    };

    let diameter_mm = obj
        .get("diameter_mm")
        .or_else(|| obj.get("diameter"))
        .and_then(Value::as_f64)
        .filter(|d| d.is_finite() && *d > 0.0)
        .or_else(|| {
            if is_tapered_ball {
                tip_diameter_mm.filter(|&d| d > 0.0)
            } else {
                None
            }
        })
        .ok_or_else(|| format!("tool T{tnum} requires a positive finite 'diameter_mm'"))?;

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(BackplotToolBinding::Spec {
        diameter_mm,
        flute_length_mm,
        stickout_length_mm,
        shank_diameter_mm,
        corner_radius_mm,
        is_ball,
        is_tapered_ball,
        is_drill,
        is_chamfer,
        tip_diameter_mm,
        included_angle_deg,
        taper_angle_deg,
        name,
    })
}

fn opt_nonneg_f64(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    tnum: u32,
) -> Result<Option<f64>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_f64()
                .ok_or_else(|| format!("'{key}' for T{tnum} must be a number"))?;
            if !n.is_finite() || n < 0.0 {
                return Err(format!("'{key}' for T{tnum} must be non-negative finite"));
            }
            Ok(Some(n))
        }
    }
}

fn opt_pos_f64(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    tnum: u32,
) -> Result<Option<f64>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_f64()
                .ok_or_else(|| format!("'{key}' for T{tnum} must be a number"))?;
            if !n.is_finite() || n <= 0.0 {
                return Err(format!("'{key}' for T{tnum} must be positive finite"));
            }
            Ok(Some(n))
        }
    }
}

/// Parses optional `stock` JSON field into [`BackplotStockSpec`].
pub fn parse_backplot_stock_json(val: Option<&Value>) -> Result<BackplotStockSpec, String> {
    let Some(v) = val else {
        return Ok(BackplotStockSpec::default());
    };
    if v.is_null() {
        return Ok(BackplotStockSpec::default());
    }
    if let Some(s) = v.as_str() {
        if s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("auto_fit") {
            return Ok(BackplotStockSpec::default());
        }
        return Err(format!(
            "unsupported string stock spec '{s}' (use 'auto' or an object with 'mode')"
        ));
    }
    let obj = v
        .as_object()
        .ok_or_else(|| "'stock' must be 'auto' or an object".to_string())?;
    let mode = obj
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("auto")
        .to_ascii_lowercase();
    match mode.as_str() {
        "auto" | "auto_fit" | "autofit" => {
            let def = BackplotStockSpec::default();
            let BackplotStockSpec::AutoFit {
                margin_xy_mm,
                margin_z_top_mm,
                margin_z_bottom_mm,
            } = def
            else {
                return Ok(def);
            };
            Ok(BackplotStockSpec::AutoFit {
                margin_xy_mm: obj
                    .get("margin_xy_mm")
                    .and_then(Value::as_f64)
                    .unwrap_or(margin_xy_mm),
                margin_z_top_mm: obj
                    .get("margin_z_top_mm")
                    .and_then(Value::as_f64)
                    .unwrap_or(margin_z_top_mm),
                margin_z_bottom_mm: obj
                    .get("margin_z_bottom_mm")
                    .and_then(Value::as_f64)
                    .unwrap_or(margin_z_bottom_mm),
            })
        }
        "box" | "bounds" => {
            let min_wcs = parse_vec3_array(
                obj.get("min_wcs")
                    .ok_or_else(|| "'stock.min_wcs' is required for mode='box'".to_string())?,
                "stock.min_wcs",
            )?;
            let max_wcs = parse_vec3_array(
                obj.get("max_wcs")
                    .ok_or_else(|| "'stock.max_wcs' is required for mode='box'".to_string())?,
                "stock.max_wcs",
            )?;
            Ok(BackplotStockSpec::Box { min_wcs, max_wcs })
        }
        "box_centered" | "box-centered" => {
            let size_mm = parse_vec3_array(
                obj.get("size_mm").ok_or_else(|| {
                    "'stock.size_mm' is required for mode='box_centered'".to_string()
                })?,
                "stock.size_mm",
            )?;
            let z_top_mm = obj.get("z_top_mm").and_then(Value::as_f64).unwrap_or(0.0);
            Ok(BackplotStockSpec::BoxCentered { size_mm, z_top_mm })
        }
        "cylinder" | "cyl" => {
            let axis = match obj
                .get("axis")
                .and_then(Value::as_str)
                .unwrap_or("x")
                .to_ascii_lowercase()
                .as_str()
            {
                "x" => StockAxis::X,
                "y" => StockAxis::Y,
                "z" => StockAxis::Z,
                other => {
                    return Err(format!(
                        "invalid cylinder axis '{other}' in 'stock.axis' (expected x, y, or z)"
                    ));
                }
            };
            let diameter_mm = obj
                .get("diameter_mm")
                .and_then(Value::as_f64)
                .filter(|d| d.is_finite() && *d > 0.0)
                .ok_or_else(|| {
                    "'stock.diameter_mm' must be positive finite for mode='cylinder'".to_string()
                })?;
            let length_mm = obj
                .get("length_mm")
                .and_then(Value::as_f64)
                .filter(|l| l.is_finite() && *l > 0.0)
                .ok_or_else(|| {
                    "'stock.length_mm' must be positive finite for mode='cylinder'".to_string()
                })?;
            let center_wcs = match obj.get("center_wcs") {
                Some(c) if !c.is_null() => parse_vec3_array(c, "stock.center_wcs")?,
                _ => DVec3::ZERO,
            };
            Ok(BackplotStockSpec::Cylinder {
                axis,
                diameter_mm,
                length_mm,
                center_wcs,
            })
        }
        other => Err(format!(
            "unsupported stock mode '{other}' (expected auto, box, box_centered, or cylinder)"
        )),
    }
}

/// Converts a [`BackplotReport`] into the canonical deterministic JSON payload shared by MCP tools.
pub fn backplot_report_to_json(
    report: &BackplotReport,
    engine: SimEngineKind,
    resolution: SimResolution,
    strict: bool,
    exported_stock_stl: Option<String>,
    exported_stock_stl_triangles: Option<usize>,
    report_path: Option<String>,
) -> Value {
    let resolved_tools: Vec<Value> = report
        .resolved_tools
        .values()
        .map(|r| {
            let mut entry = json!({
                "tool_number": r.tool_number,
                "name": r.tool.name,
                "kind": r.tool.geometry.kind_label(),
                "diameter_mm": r.tool.geometry.cutting_diameter_mm(),
                "flute_length_mm": r.tool.geometry.flute_length_mm(),
                "stickout_length_mm": r.tool.stickout_length_mm,
                "shank_diameter_mm": r.tool.geometry.shank_diameter_mm(),
                "source": r.source,
                "warning": r.warning,
            });
            if let Some(obj) = entry.as_object_mut() {
                match r.tool.geometry {
                    CutterGeometry::ChamferMill {
                        tip_diameter_mm,
                        included_angle_deg,
                        ..
                    } => {
                        obj.insert("tip_diameter_mm".to_string(), json!(tip_diameter_mm));
                        obj.insert("included_angle_deg".to_string(), json!(included_angle_deg));
                    }
                    CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm,
                        taper_angle_deg,
                        ..
                    } => {
                        obj.insert("tip_diameter_mm".to_string(), json!(tip_diameter_mm));
                        obj.insert("taper_angle_deg".to_string(), json!(taper_angle_deg));
                    }
                    _ => {}
                }
            }
            entry
        })
        .collect();

    let stock_aabb = report.resolved_stock.geometry.aabb_wcs();
    let stock_size = stock_aabb.max - stock_aabb.min;
    let stock_kind = match report.resolved_stock.geometry {
        ResolvedStockGeometry::Box { .. } => "box",
        ResolvedStockGeometry::Cylinder { .. } => "cylinder",
    };

    let (
        backend,
        timeline,
        initial_vol,
        remaining_vol,
        removed_vol,
        sim_critical,
        sim_warnings,
        diagnostics,
        error_report,
    ) = if let Some(sim) = &report.sim_result {
        let counts = sim.diagnostic_counts();
        let cutting_dist: f64 = report
            .parsed
            .sections
            .iter()
            .map(|s| s.toolpath.stats.cutting_distance_mm)
            .sum();
        let rapid_dist: f64 = report
            .parsed
            .sections
            .iter()
            .map(|s| s.toolpath.stats.rapid_distance_mm)
            .sum();
        (
            Some(&sim.active_backend),
            Some(json!({
                "total_time_sec": sim.timeline.total_time_sec,
                "total_time_hms": format_cycle_time_hms(sim.timeline.total_time_sec),
                "cutting_time_sec": sim.timeline.total_cutting_time_sec,
                "rapid_time_sec": sim.timeline.total_rapid_time_sec,
                "tool_change_time_sec": sim.timeline.total_tool_change_time_sec,
                "cutting_distance_mm": cutting_dist,
                "rapid_distance_mm": rapid_dist,
            })),
            sim.initial_stock_volume_mm3,
            sim.remaining_stock_volume_mm3,
            (sim.initial_stock_volume_mm3 - sim.remaining_stock_volume_mm3).max(0.0),
            counts.critical_errors,
            counts.warnings,
            sim.diagnostics.clone(),
            sim.error_report.clone(),
        )
    } else {
        (None, None, 0.0, 0.0, 0.0, 0, 0, Vec::new(), None)
    };

    let fallback_warnings = report
        .resolved_tools
        .values()
        .filter(|r| r.warning.is_some())
        .count();
    let parse_warnings = report.parsed.warning_count();
    let total_warnings =
        parse_warnings + report.machine_warnings.len() + fallback_warnings + sim_warnings;
    let total_critical =
        report.parsed.error_count() + sim_critical + usize::from(report.sim_error.is_some());
    let passed = report.passed && (!strict || total_warnings == 0);

    json!({
        "passed": passed,
        "strict": strict,
        "source_name": report.source_name,
        "engine": engine,
        "resolution": resolution,
        "backend": backend,
        "parse_summary": {
            "generator": report.parsed.header.generator,
            "initial_units": match report.parsed.initial_units {
                UnitsFallback::Millimeters => "mm",
                UnitsFallback::Inches => "in",
            },
            "active_wcs": report.parsed.active_wcs.short_code(),
            "detected_rotary_axis": report.parsed.detected_rotary_axis,
            "total_lines": report.parsed.total_lines,
            "section_count": report.parsed.sections.len(),
            "total_segments": report.parsed.total_segments,
            "tool_numbers_used": report.parsed.tool_numbers_used,
            "parse_error_count": report.parsed.error_count(),
            "parse_warning_count": parse_warnings,
            "program_ended": report.parsed.program_ended,
            "wcs_origin_hint": report.parsed.header.wcs_origin_hint,
            "safe_clearance_z_mm": report.parsed.header.safe_clearance_z_mm,
            "safe_retract_z_mm": report.parsed.header.safe_retract_z_mm,
        },
        "parse_diagnostics": report.parse_diagnostics,
        "resolved_tools": resolved_tools,
        "resolved_stock": {
            "source": report.resolved_stock.source,
            "kind": stock_kind,
            "bounds_min_wcs": [stock_aabb.min.x, stock_aabb.min.y, stock_aabb.min.z],
            "bounds_max_wcs": [stock_aabb.max.x, stock_aabb.max.y, stock_aabb.max.z],
            "size_mm": [stock_size.x, stock_size.y, stock_size.z],
            "rotary_axis": report.resolved_stock.rotary.map(|r| r.axis_letter),
        },
        "machine_warnings": report.machine_warnings,
        "timeline": timeline,
        "initial_stock_volume_mm3": initial_vol,
        "remaining_stock_volume_mm3": remaining_vol,
        "removed_volume_mm3": removed_vol,
        "critical_error_count": total_critical,
        "warning_count": total_warnings,
        "diagnostics": diagnostics,
        "error_report": error_report,
        "sim_error": report.sim_error,
        "exported_stock_stl": exported_stock_stl,
        "exported_stock_stl_triangles": exported_stock_stl_triangles,
        "report_path": report_path,
    })
}

fn export_stock_stl_to_path(
    sim: &chip_sim::SetupSimulationResult,
    out_path: &Path,
) -> Result<usize, String> {
    let mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::Metallic, false),
    );
    let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (Some(v0), Some(v1), Some(v2)) = (
            mesh.vertices.get(tri[0] as usize),
            mesh.vertices.get(tri[1] as usize),
            mesh.vertices.get(tri[2] as usize),
        ) else {
            continue;
        };
        tris.push([
            DVec3::new(
                f64::from(v0.pos_mm[0]),
                f64::from(v0.pos_mm[1]),
                f64::from(v0.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(v1.pos_mm[0]),
                f64::from(v1.pos_mm[1]),
                f64::from(v1.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(v2.pos_mm[0]),
                f64::from(v2.pos_mm[1]),
                f64::from(v2.pos_mm[2]),
            ),
        ]);
    }
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    }
    let bytes = encode_binary_stl("chipcutter_backplot_stock", &tris);
    std::fs::write(out_path, bytes)
        .map_err(|e| format!("failed to write STL '{}': {e}", out_path.display()))?;
    Ok(tris.len())
}

pub(crate) fn tool_verify_gcode(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let gcode_path_arg = arg_str(args, "gcode_path")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let gcode_text_arg = args.get("gcode_text").and_then(Value::as_str);

    let (gcode_text, source_name) = match (gcode_path_arg, gcode_text_arg) {
        (Some(_), Some(_)) => {
            return Err(
                "'gcode_path' and 'gcode_text' are mutually exclusive; provide exactly one"
                    .to_string(),
            );
        }
        (None, None) => {
            return Err("provide either 'gcode_path' or 'gcode_text'".to_string());
        }
        (Some(raw_path), None) => {
            let scoped = resolve_workspace_scoped_input_path(ctx, raw_path, "gcode_path")?;
            let text = std::fs::read_to_string(&scoped)
                .map_err(|e| format!("failed to read G-code '{}': {e}", scoped.display()))?;
            (text, Some(scoped.display().to_string()))
        }
        (None, Some(text)) => (text.to_string(), Some("<inline>".to_string())),
    };

    let engine = match arg_str(args, "engine") {
        Some(raw) => SimEngineKind::from_str_loose(raw)?,
        None => SimEngineKind::TriDexel,
    };
    let resolution = match arg_str(args, "resolution") {
        Some(raw) => SimResolution::from_str_loose(raw)?,
        None => SimResolution::Standard,
    };
    let backend_choice = match arg_str(args, "backend") {
        Some(raw) => SimComputeBackendChoice::from_str_loose(raw)?,
        None => SimComputeBackendChoice::Auto,
    };
    let arc_ijk_mode = match arg_str(args, "arc_ijk")
        .unwrap_or("incremental")
        .to_ascii_lowercase()
        .as_str()
    {
        "incremental" => ArcCenterInputMode::Incremental,
        "absolute" => ArcCenterInputMode::Absolute,
        other => {
            return Err(format!(
                "invalid 'arc_ijk' value '{other}' (expected incremental or absolute)"
            ));
        }
    };
    let units_fallback = match arg_str(args, "units_fallback")
        .unwrap_or("mm")
        .to_ascii_lowercase()
        .as_str()
    {
        "mm" | "millimeters" => UnitsFallback::Millimeters,
        "in" | "inch" | "inches" => UnitsFallback::Inches,
        other => {
            return Err(format!(
                "invalid 'units_fallback' value '{other}' (expected mm or in)"
            ));
        }
    };

    let tool_overrides = parse_backplot_tools_json(args.get("tools"))?;
    let stock = parse_backplot_stock_json(args.get("stock"))?;
    let tool_library: Option<ToolLibrary> = match arg_str(args, "tool_library_path")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_lib) => {
            let scoped = resolve_workspace_scoped_input_path(ctx, raw_lib, "tool_library_path")?;
            let text = std::fs::read_to_string(&scoped).map_err(|e| {
                format!(
                    "failed to read tool_library_path '{}': {e}",
                    scoped.display()
                )
            })?;
            if let Ok(lib) = ToolLibrary::from_toml_str(&text) {
                Some(lib)
            } else if let Ok(doc) = ProjectDocument::from_toml_str(&text) {
                Some(ToolLibrary {
                    schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
                    name: doc.project_name,
                    tools: doc.tools,
                })
            } else {
                return Err(format!(
                    "failed to parse '{}' as a ToolLibrary or ProjectDocument TOML",
                    scoped.display()
                ));
            }
        }
        None if !project.tools.is_empty() => Some(ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: project.project_name.clone(),
            tools: project.tools.clone(),
        }),
        None => None,
    };

    let target_cad = match arg_str(args, "target_path")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_target) => {
            let scoped = resolve_workspace_scoped_input_path(ctx, raw_target, "target_path")?;
            let bytes = std::fs::read(&scoped)
                .map_err(|e| format!("failed to read target model '{}': {e}", scoped.display()))?;
            let name = scoped
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("target.step");
            let doc = load_model_bytes_cad_doc(name, &bytes, None)
                .map_err(|e| format!("failed to load target CAD '{}': {e}", scoped.display()))?;
            Some(Arc::new(doc))
        }
        None => None,
    };

    let machine = match arg_str(args, "machine")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(m) => Some(resolve_machine_for_session(project, ctx, Some(m))?),
        None => None,
    };

    let mut verify_config = SimVerificationConfig::default();
    if let Some(gt) = arg_f64(args, "gouge_tol_mm") {
        if !gt.is_finite() || gt <= 0.0 {
            return Err("'gouge_tol_mm' must be positive finite".to_string());
        }
        verify_config.gouge_tol_mm = gt;
    }
    if let Some(rt) = arg_f64(args, "rapid_crash_tol_mm") {
        if !rt.is_finite() || rt <= 0.0 {
            return Err("'rapid_crash_tol_mm' must be positive finite".to_string());
        }
        verify_config.rapid_crash_tol_mm = rt;
    }

    let strict = arg_bool(args, "strict").unwrap_or(false);

    // Pre-validate output paths before running heavy simulation so traversal errors fail fast.
    let scoped_stl_out = match arg_str(args, "export_stock_stl")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(resolve_workspace_scoped_output_path(
            ctx,
            p,
            "export_stock_stl",
        )?),
        None => None,
    };
    let scoped_report_out = match arg_str(args, "report_path")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(resolve_workspace_scoped_output_path(ctx, p, "report_path")?),
        None => None,
    };

    let mut req = BackplotRequest::new(gcode_text);
    req.source_name = source_name;
    req.parse_options = ParseOptions {
        units_fallback,
        arc_ijk_mode,
        ..ParseOptions::default()
    };
    req.tool_overrides = tool_overrides;
    req.tool_library = tool_library;
    req.stock = stock;
    req.target_cad = target_cad;
    req.machine = machine;
    req.engine = engine;
    req.backend_choice = backend_choice;
    req.resolution = resolution;
    req.verify_config = verify_config;

    let report = run_gcode_backplot(&req).map_err(|e| format!("G-code backplot failed: {e}"))?;

    let (exported_stl_str, exported_stl_tris) = match (&scoped_stl_out, &report.sim_result) {
        (Some(stl_path), Some(sim)) => {
            let tris = export_stock_stl_to_path(sim, stl_path)?;
            (Some(stl_path.display().to_string()), Some(tris))
        }
        (Some(stl_path), None) => {
            return Err(format!(
                "cannot export stock STL to '{}': no simulated stock was generated",
                stl_path.display()
            ));
        }
        (None, _) => (None, None),
    };

    let report_path_str = scoped_report_out.as_ref().map(|p| p.display().to_string());
    let payload = backplot_report_to_json(
        &report,
        engine,
        resolution,
        strict,
        exported_stl_str,
        exported_stl_tris,
        report_path_str,
    );

    if let Some(rep_path) = &scoped_report_out {
        if let Some(parent) = rep_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
        let body = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
        std::fs::write(rep_path, body)
            .map_err(|e| format!("failed to write report '{}': {e}", rep_path.display()))?;
    }

    Ok(payload)
}
