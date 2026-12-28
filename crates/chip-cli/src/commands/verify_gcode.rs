use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::{encode_binary_stl, load_model_bytes_cad_doc};
use chip_cam::{ResolvedStockGeometry, StockAxis};
use chip_gcode::{ArcCenterInputMode, ParseDiagnostic, ParseOptions, ParseSeverity, UnitsFallback};
use chip_machines::resolve_machine_definition_cli_override;
use chip_math::DVec3;
use chip_project::{
    BackplotReport, BackplotRequest, BackplotStockSource, BackplotStockSpec, BackplotToolBinding,
    BackplotToolSource, run_gcode_backplot,
};
use chip_sim::{
    ActiveSimBackendInfo, SetupSimulationResult, SimDiagnostic, SimEngineKind, SimMeshOptions,
    SimResolution, SimSeverity, SimStockColorMode, SimVerificationConfig, StockErrorReport,
    format_cycle_time_hms,
};
use chip_tools::{CutterGeometry, ToolLibrary, import_fusion_library_path};
use clap::Args;
use serde::Serialize;

use crate::{
    commands::{parse_sim_backend, parse_sim_engine, parse_sim_resolution},
    io::CliExitCode,
};

#[derive(Debug, Args)]
pub struct VerifyGcodeArgs {
    /// Path to external G-code file (`.nc`, `.ngc`, `.tap`, `.gcode`, `.cnc`).
    pub file: PathBuf,
    /// Explicit per-tool geometry override `T#=SPEC` (e.g. `T1=flat:6:flute=18:stickout=28`, `T2=tapered-ball:1:taper=5:shank=3.175`, `T3=chamfer:3.175:angle=20:tip=0.1`; repeatable).
    #[arg(long = "tool", value_name = "T#=SPEC")]
    pub tools: Vec<String>,
    /// Optional `.tools.toml` or Fusion 360 `.json`/`.tools` library used to resolve `T#` numbers.
    #[arg(long = "tool-library")]
    pub tool_library: Option<PathBuf>,
    /// Explicit XY-centered rectangular box stock `X,Y,Z[,Z_TOP]` in mm (mutually exclusive with other `--stock-*` flags).
    #[arg(
        long = "stock-box",
        value_name = "X,Y,Z",
        conflicts_with_all = ["stock_bounds", "stock_cyl", "stock_auto"]
    )]
    pub stock_box: Option<String>,
    /// Explicit WCS axis-aligned stock bounds `MINX,MINY,MINZ,MAXX,MAXY,MAXZ` in mm.
    #[arg(
        long = "stock-bounds",
        value_name = "MINX,MINY,MINZ,MAXX,MAXY,MAXZ",
        allow_hyphen_values = true,
        conflicts_with_all = ["stock_box", "stock_cyl", "stock_auto"]
    )]
    pub stock_bounds: Option<String>,
    /// Explicit cylindrical bar stock `DIA,LEN[,AXIS]` in mm (`AXIS`: `x`, `y`, or `z`, default `x`).
    #[arg(
        long = "stock-cyl",
        value_name = "DIA,LEN",
        conflicts_with_all = ["stock_box", "stock_bounds", "stock_auto"]
    )]
    pub stock_cyl: Option<String>,
    /// Explicitly request auto-sized stock from header comments or cutting-move bounds (default).
    #[arg(
        long = "stock-auto",
        conflicts_with_all = ["stock_box", "stock_bounds", "stock_cyl"]
    )]
    pub stock_auto: bool,
    /// Optional reference 3D target CAD/mesh model (`.step`/`.stp`/`.stl`/`.obj`/`.3mf`) for Rule 2 target gouge verification.
    #[arg(long)]
    pub target: Option<PathBuf>,
    /// Optional target machine definition ID or `.machine.toml` path for envelope, spindle RPM, and feed limit checks.
    #[arg(long)]
    pub machine: Option<String>,
    /// Volumetric simulation engine (`tri-dexel` true 3D volumetric default, or `heightmap` fast 2.5D).
    #[arg(long, default_value = "tri-dexel", value_parser = ["tri-dexel", "heightmap"])]
    pub engine: String,
    /// Simulation compute backend (`auto` GPU with CPU fallback, `gpu`, or `cpu`).
    #[arg(long, default_value = "auto", value_parser = ["auto", "gpu", "cpu"])]
    pub backend: String,
    /// Simulation voxel/dexel resolution (`standard`, `fine`, `ultra`).
    #[arg(long, default_value = "standard", value_parser = ["standard", "fine", "ultra"])]
    pub resolution: String,
    /// Target-part gouge verification tolerance in millimeters (default `0.05` mm).
    #[arg(long = "gouge-tol", value_name = "MM")]
    pub gouge_tol: Option<f64>,
    /// Rapid-into-stock crash tolerance in millimeters (default `0.05` mm).
    #[arg(long = "rapid-tol", value_name = "MM")]
    pub rapid_tol: Option<f64>,
    /// Default IJK arc-center interpretation when neither `G91.1` nor `G90.1` is active (`incremental` or `absolute`).
    #[arg(long = "arc-ijk", default_value = "incremental", value_parser = ["incremental", "absolute"])]
    pub arc_ijk: String,
    /// Fallback units when neither `G20` nor `G21` appears before motion (`mm` or `in`).
    #[arg(long = "units-fallback", default_value = "mm", value_parser = ["mm", "in"])]
    pub units_fallback: String,
    /// Export the final simulated stock mesh as a binary `.stl` file.
    #[arg(long = "export-stock-stl")]
    pub export_stock_stl: Option<PathBuf>,
    /// Exit non-zero on any warning (parse warnings, fallback tool warnings, machine warnings, or simulation warnings).
    #[arg(long)]
    pub strict: bool,
    /// Emit structured JSON backplot & verification report to stdout.
    #[arg(long)]
    pub json: bool,
    /// Optional path to write the structured JSON verification report to disk.
    #[arg(long)]
    pub report: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
pub struct BackplotParseSummaryJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    pub initial_units: &'static str,
    pub active_wcs: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_rotary_axis: Option<char>,
    pub total_lines: usize,
    pub section_count: usize,
    pub total_segments: usize,
    pub tool_numbers_used: Vec<u32>,
    pub parse_error_count: usize,
    pub parse_warning_count: usize,
    pub program_ended: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wcs_origin_hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safe_clearance_z_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safe_retract_z_mm: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct BackplotResolvedToolJson {
    pub tool_number: u32,
    pub name: String,
    pub kind: String,
    pub diameter_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip_diameter_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub included_angle_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taper_angle_deg: Option<f64>,
    pub flute_length_mm: f64,
    pub stickout_length_mm: f64,
    pub shank_diameter_mm: f64,
    pub source: BackplotToolSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BackplotResolvedStockJson {
    pub source: BackplotStockSource,
    pub kind: &'static str,
    pub bounds_min_wcs: [f64; 3],
    pub bounds_max_wcs: [f64; 3],
    pub size_mm: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotary_axis: Option<char>,
}

#[derive(Debug, Serialize)]
pub struct BackplotTimelineJson {
    pub total_time_sec: f64,
    pub total_time_hms: String,
    pub cutting_time_sec: f64,
    pub rapid_time_sec: f64,
    pub tool_change_time_sec: f64,
    pub cutting_distance_mm: f64,
    pub rapid_distance_mm: f64,
}

#[derive(Debug, Serialize)]
pub struct VerifyGcodeReportJson {
    pub passed: bool,
    pub strict: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub engine: SimEngineKind,
    pub resolution: SimResolution,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<ActiveSimBackendInfo>,
    pub parse_summary: BackplotParseSummaryJson,
    pub parse_diagnostics: Vec<ParseDiagnostic>,
    pub resolved_tools: Vec<BackplotResolvedToolJson>,
    pub resolved_stock: BackplotResolvedStockJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub machine_warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline: Option<BackplotTimelineJson>,
    pub initial_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub diagnostics: Vec<SimDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_report: Option<StockErrorReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sim_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl_triangles: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_path: Option<String>,
}

/// Parses a single `--tool <T#=spec>` CLI override string.
pub fn parse_tool_override(raw: &str) -> Result<(u32, BackplotToolBinding), String> {
    let trimmed = raw.trim();
    let (lhs, rhs) = trimmed
        .split_once('=')
        .ok_or_else(|| format!("invalid --tool '{raw}': expected `T#=SPEC` (e.g. `T1=flat:6`)"))?;
    let t_str = lhs
        .trim()
        .strip_prefix('T')
        .or_else(|| lhs.trim().strip_prefix('t'))
        .unwrap_or(lhs.trim());
    let tool_num: u32 = t_str
        .parse()
        .map_err(|_| format!("invalid tool number '{lhs}' in --tool '{raw}'"))?;
    if tool_num == 0 {
        return Err(format!("tool number must be >= 1 in --tool '{raw}'"));
    }

    let parts: Vec<&str> = rhs
        .split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(format!("missing tool geometry spec in --tool '{raw}'"));
    }

    let mut diameter_mm: Option<f64> = None;
    let mut flute_length_mm: Option<f64> = None;
    let mut stickout_length_mm: Option<f64> = None;
    let mut shank_diameter_mm: Option<f64> = None;
    let mut corner_radius_mm: Option<f64> = None;
    let mut is_ball = false;
    let mut is_tapered_ball = false;
    let mut is_drill = false;
    let mut is_chamfer = false;
    let mut tip_diameter_mm: Option<f64> = None;
    let mut included_angle_deg: Option<f64> = None;
    let mut taper_angle_deg: Option<f64> = None;
    let mut name: Option<String> = None;

    let mut idx = 0usize;
    if !parts[0].contains('=') {
        if let Ok(d) = parts[0].parse::<f64>() {
            diameter_mm = Some(d);
            idx = 1;
        } else {
            match parts[0].to_ascii_lowercase().replace('_', "-").as_str() {
                "flat" | "flat-endmill" | "endmill" => {}
                "ball" | "ball-endmill" => is_ball = true,
                "tapered-ball" | "tapered-ball-endmill" | "tapered-ball-nose" => {
                    is_tapered_ball = true;
                }
                "bull" | "bullnose" | "bull-nose" => {}
                "drill" | "twist-drill" => is_drill = true,
                "chamfer" | "chamfer-mill" | "vbit" => is_chamfer = true,
                other => {
                    return Err(format!(
                        "unsupported cutter type '{other}' in --tool '{raw}' (expected flat, ball, tapered-ball, bull, drill, or chamfer)"
                    ));
                }
            }
            idx = 1;
            if idx < parts.len() && !parts[idx].contains('=') {
                let d: f64 = parts[idx].parse().map_err(|_| {
                    format!("invalid cutter diameter '{}' in --tool '{raw}'", parts[idx])
                })?;
                diameter_mm = Some(d);
                idx += 1;
            }
        }
    }

    for token in &parts[idx..] {
        let (k, v) = token.split_once('=').ok_or_else(|| {
            format!("unexpected token '{token}' in --tool '{raw}' (expected key=value)")
        })?;
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match key.as_str() {
            "d" | "dia" | "diameter" | "diameter_mm" => {
                diameter_mm = Some(parse_pos_f64(val, &key, raw)?);
            }
            "flute" | "flute_length" | "flute_length_mm" | "fl" | "loc" => {
                flute_length_mm = Some(parse_pos_f64(val, &key, raw)?);
            }
            "stickout" | "stickout_length" | "stickout_length_mm" | "so" => {
                stickout_length_mm = Some(parse_pos_f64(val, &key, raw)?);
            }
            "shank" | "shank_dia" | "shank_diameter_mm" => {
                shank_diameter_mm = Some(parse_pos_f64(val, &key, raw)?);
            }
            "cr" | "corner_radius" | "corner_radius_mm" => {
                corner_radius_mm = Some(parse_pos_f64(val, &key, raw)?);
            }
            "tip" | "tip_dia" | "tip_diameter" | "tip_diameter_mm" => {
                let n: f64 = val
                    .parse()
                    .map_err(|_| format!("invalid numeric value '{val}' for '{key}' in '{raw}'"))?;
                if !n.is_finite() || n < 0.0 {
                    return Err(format!("'{key}' must be >= 0 in '{raw}'"));
                }
                tip_diameter_mm = Some(n);
            }
            "angle" | "included_angle" | "included_angle_deg" => {
                let ang = parse_pos_f64(val, &key, raw)?;
                if ang >= 180.0 {
                    return Err(format!("'{key}' must be < 180 in '{raw}'"));
                }
                included_angle_deg = Some(ang);
            }
            "taper" | "taper_angle" | "taper_angle_deg" => {
                let ang = parse_pos_f64(val, &key, raw)?;
                if ang >= 45.0 {
                    return Err(format!("'{key}' must be < 45 in '{raw}'"));
                }
                taper_angle_deg = Some(ang);
            }
            "name" => {
                if !val.is_empty() {
                    name = Some(val.to_string());
                }
            }
            _ => {
                return Err(format!(
                    "unknown attribute '{k}' in --tool '{raw}' (supported: dia, flute, stickout, shank, cr, tip, angle, taper, name)"
                ));
            }
        }
    }

    let d = diameter_mm
        .or_else(|| is_tapered_ball.then_some(tip_diameter_mm).flatten())
        .ok_or_else(|| format!("missing cutter diameter in --tool '{raw}' (e.g. `T1=flat:6`)"))?;
    if !d.is_finite() || d <= 0.0 {
        return Err(format!(
            "cutter diameter must be positive finite in --tool '{raw}'"
        ));
    }

    Ok((
        tool_num,
        BackplotToolBinding::Spec {
            diameter_mm: d,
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
        },
    ))
}

fn parse_pos_f64(val: &str, key: &str, raw: &str) -> Result<f64, String> {
    let n: f64 = val
        .parse()
        .map_err(|_| format!("invalid numeric value '{val}' for '{key}' in '{raw}'"))?;
    if !n.is_finite() || n <= 0.0 {
        return Err(format!("'{key}' must be > 0 in '{raw}'"));
    }
    Ok(n)
}

fn parse_csv_f64s(raw: &str, flag: &str) -> Result<Vec<f64>, String> {
    let mut out = Vec::new();
    for tok in raw.split(',') {
        let n: f64 = tok
            .trim()
            .parse()
            .map_err(|_| format!("invalid number '{tok}' in {flag} '{raw}'"))?;
        if !n.is_finite() {
            return Err(format!("non-finite number '{tok}' in {flag} '{raw}'"));
        }
        out.push(n);
    }
    Ok(out)
}

fn parse_stock_spec(args: &VerifyGcodeArgs) -> Result<BackplotStockSpec, String> {
    if let Some(raw) = &args.stock_box {
        let vals = parse_csv_f64s(raw, "--stock-box")?;
        if vals.len() != 3 && vals.len() != 4 {
            return Err(format!(
                "--stock-box expects `X,Y,Z` or `X,Y,Z,Z_TOP`, got '{raw}'"
            ));
        }
        if vals[0] <= 0.0 || vals[1] <= 0.0 || vals[2] <= 0.0 {
            return Err(format!("--stock-box dimensions must be > 0, got '{raw}'"));
        }
        let z_top_mm = if vals.len() == 4 { vals[3] } else { 0.0 };
        return Ok(BackplotStockSpec::BoxCentered {
            size_mm: DVec3::new(vals[0], vals[1], vals[2]),
            z_top_mm,
        });
    }
    if let Some(raw) = &args.stock_bounds {
        let vals = parse_csv_f64s(raw, "--stock-bounds")?;
        if vals.len() != 6 {
            return Err(format!(
                "--stock-bounds expects `MINX,MINY,MINZ,MAXX,MAXY,MAXZ`, got '{raw}'"
            ));
        }
        return Ok(BackplotStockSpec::Box {
            min_wcs: DVec3::new(vals[0], vals[1], vals[2]),
            max_wcs: DVec3::new(vals[3], vals[4], vals[5]),
        });
    }
    if let Some(raw) = &args.stock_cyl {
        let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
        if parts.len() != 2 && parts.len() != 3 {
            return Err(format!("--stock-cyl expects `DIA,LEN[,AXIS]`, got '{raw}'"));
        }
        let dia: f64 = parts[0]
            .parse()
            .map_err(|_| format!("invalid cylinder diameter '{}' in --stock-cyl", parts[0]))?;
        let len: f64 = parts[1]
            .parse()
            .map_err(|_| format!("invalid cylinder length '{}' in --stock-cyl", parts[1]))?;
        if !dia.is_finite() || dia <= 0.0 || !len.is_finite() || len <= 0.0 {
            return Err(format!(
                "--stock-cyl diameter and length must be > 0, got '{raw}'"
            ));
        }
        let axis = if parts.len() == 3 {
            match parts[2].to_ascii_lowercase().as_str() {
                "x" => StockAxis::X,
                "y" => StockAxis::Y,
                "z" => StockAxis::Z,
                other => {
                    return Err(format!(
                        "invalid cylinder axis '{other}' in --stock-cyl (expected x, y, or z)"
                    ));
                }
            }
        } else {
            StockAxis::X
        };
        return Ok(BackplotStockSpec::Cylinder {
            axis,
            diameter_mm: dia,
            length_mm: len,
            center_wcs: DVec3::ZERO,
        });
    }
    Ok(BackplotStockSpec::default())
}

fn load_tool_library_from_path(path: &Path) -> Result<ToolLibrary, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "json" || ext == "tools" {
        let rep = import_fusion_library_path(path, None).map_err(|e| {
            format!(
                "failed to import Fusion tool library '{}': {e}",
                path.display()
            )
        })?;
        return Ok(rep.library);
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read tool library '{}': {e}", path.display()))?;
    ToolLibrary::from_toml_str(&text)
        .map_err(|e| format!("failed to parse tool library '{}': {e}", path.display()))
}

fn export_backplot_stock_stl(
    sim: &SetupSimulationResult,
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
    let bytes = encode_binary_stl("ChipCutter Backplot Stock", &tris);
    std::fs::write(out_path, bytes)
        .map_err(|e| format!("failed to write STL '{}': {e}", out_path.display()))?;
    Ok(tris.len())
}

fn build_json_report(
    report: &BackplotReport,
    engine: SimEngineKind,
    resolution: SimResolution,
    strict: bool,
    exported_stock_stl: Option<String>,
    exported_stock_stl_triangles: Option<usize>,
    report_path: Option<String>,
) -> VerifyGcodeReportJson {
    let resolved_tools: Vec<BackplotResolvedToolJson> = report
        .resolved_tools
        .values()
        .map(|r| {
            let (tip_diameter_mm, included_angle_deg, taper_angle_deg) = match r.tool.geometry {
                CutterGeometry::ChamferMill {
                    tip_diameter_mm,
                    included_angle_deg,
                    ..
                } => (Some(tip_diameter_mm), Some(included_angle_deg), None),
                CutterGeometry::TaperedBallEndmill {
                    tip_diameter_mm,
                    taper_angle_deg,
                    ..
                } => (Some(tip_diameter_mm), None, Some(taper_angle_deg)),
                _ => (None, None, None),
            };
            BackplotResolvedToolJson {
                tool_number: r.tool_number,
                name: r.tool.name.clone(),
                kind: r.tool.geometry.kind_label().to_string(),
                diameter_mm: r.tool.geometry.cutting_diameter_mm(),
                tip_diameter_mm,
                included_angle_deg,
                taper_angle_deg,
                flute_length_mm: r.tool.geometry.flute_length_mm(),
                stickout_length_mm: r.tool.stickout_length_mm,
                shank_diameter_mm: r.tool.geometry.shank_diameter_mm(),
                source: r.source,
                warning: r.warning.clone(),
            }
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
            Some(sim.active_backend.clone()),
            Some(BackplotTimelineJson {
                total_time_sec: sim.timeline.total_time_sec,
                total_time_hms: format_cycle_time_hms(sim.timeline.total_time_sec),
                cutting_time_sec: sim.timeline.total_cutting_time_sec,
                rapid_time_sec: sim.timeline.total_rapid_time_sec,
                tool_change_time_sec: sim.timeline.total_tool_change_time_sec,
                cutting_distance_mm: cutting_dist,
                rapid_distance_mm: rapid_dist,
            }),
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

    VerifyGcodeReportJson {
        passed,
        strict,
        source_name: report.source_name.clone(),
        engine,
        resolution,
        backend,
        parse_summary: BackplotParseSummaryJson {
            generator: report.parsed.header.generator.clone(),
            initial_units: match report.parsed.initial_units {
                UnitsFallback::Millimeters => "mm",
                UnitsFallback::Inches => "in",
            },
            active_wcs: report.parsed.active_wcs.short_code().to_string(),
            detected_rotary_axis: report.parsed.detected_rotary_axis,
            total_lines: report.parsed.total_lines,
            section_count: report.parsed.sections.len(),
            total_segments: report.parsed.total_segments,
            tool_numbers_used: report.parsed.tool_numbers_used.clone(),
            parse_error_count: report.parsed.error_count(),
            parse_warning_count: parse_warnings,
            program_ended: report.parsed.program_ended,
            wcs_origin_hint: report.parsed.header.wcs_origin_hint.clone(),
            safe_clearance_z_mm: report.parsed.header.safe_clearance_z_mm,
            safe_retract_z_mm: report.parsed.header.safe_retract_z_mm,
        },
        parse_diagnostics: report.parse_diagnostics.clone(),
        resolved_tools,
        resolved_stock: BackplotResolvedStockJson {
            source: report.resolved_stock.source,
            kind: stock_kind,
            bounds_min_wcs: [stock_aabb.min.x, stock_aabb.min.y, stock_aabb.min.z],
            bounds_max_wcs: [stock_aabb.max.x, stock_aabb.max.y, stock_aabb.max.z],
            size_mm: [stock_size.x, stock_size.y, stock_size.z],
            rotary_axis: report.resolved_stock.rotary.map(|r| r.axis_letter),
        },
        machine_warnings: report.machine_warnings.clone(),
        timeline,
        initial_stock_volume_mm3: initial_vol,
        remaining_stock_volume_mm3: remaining_vol,
        removed_volume_mm3: removed_vol,
        critical_error_count: total_critical,
        warning_count: total_warnings,
        diagnostics,
        error_report,
        sim_error: report.sim_error.clone(),
        exported_stock_stl,
        exported_stock_stl_triangles,
        report_path,
    }
}

#[inline(never)]
pub fn run_verify_gcode(args: VerifyGcodeArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let gcode_text = std::fs::read_to_string(&args.file)
        .map_err(|e| format!("failed to read G-code file '{}': {e}", args.file.display()))?;

    let engine = parse_sim_engine(&args.engine)?;
    let backend_choice = parse_sim_backend(&args.backend)?;
    let resolution = parse_sim_resolution(&args.resolution)?;

    let arc_ijk_mode = match args.arc_ijk.as_str() {
        "absolute" => ArcCenterInputMode::Absolute,
        _ => ArcCenterInputMode::Incremental,
    };
    let units_fallback = match args.units_fallback.as_str() {
        "in" => UnitsFallback::Inches,
        _ => UnitsFallback::Millimeters,
    };

    let mut tool_overrides: BTreeMap<u32, BackplotToolBinding> = BTreeMap::new();
    for raw in &args.tools {
        let (tnum, binding) = parse_tool_override(raw)?;
        tool_overrides.insert(tnum, binding);
    }

    let tool_library = match &args.tool_library {
        Some(p) => Some(load_tool_library_from_path(p)?),
        None => None,
    };

    let stock = parse_stock_spec(&args)?;

    let target_cad = match &args.target {
        Some(path) => {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("failed to read target model '{}': {e}", path.display()))?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("target.step");
            let doc = load_model_bytes_cad_doc(name, &bytes, None)?;
            Some(Arc::new(doc))
        }
        None => None,
    };

    let machine = match args.machine.as_deref() {
        Some(m) => Some(resolve_machine_definition_cli_override(
            m,
            args.file.parent(),
        )?),
        None => None,
    };

    let mut verify_config = SimVerificationConfig::default();
    if let Some(gt) = args.gouge_tol {
        if !gt.is_finite() || gt <= 0.0 {
            return Err("--gouge-tol must be a positive finite number".into());
        }
        verify_config.gouge_tol_mm = gt;
    }
    if let Some(rt) = args.rapid_tol {
        if !rt.is_finite() || rt <= 0.0 {
            return Err("--rapid-tol must be a positive finite number".into());
        }
        verify_config.rapid_crash_tol_mm = rt;
    }

    let mut req = BackplotRequest::new(gcode_text);
    req.source_name = Some(args.file.display().to_string());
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

    let report = run_gcode_backplot(&req)?;

    let (exported_stl_str, exported_stl_tris) = match (&args.export_stock_stl, &report.sim_result) {
        (Some(stl_path), Some(sim)) => {
            let tris = export_backplot_stock_stl(sim, stl_path)?;
            (Some(stl_path.display().to_string()), Some(tris))
        }
        (Some(stl_path), None) => {
            return Err(format!(
                "cannot export stock STL to '{}': no simulated stock was generated",
                stl_path.display()
            )
            .into());
        }
        (None, _) => (None, None),
    };

    let report_path_str = args.report.as_ref().map(|p| p.display().to_string());
    let json_report = build_json_report(
        &report,
        engine,
        resolution,
        args.strict,
        exported_stl_str,
        exported_stl_tris,
        report_path_str,
    );

    if let Some(rep_path) = &args.report {
        if let Some(parent) = rep_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(&json_report)?;
        std::fs::write(rep_path, body)?;
    }

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&json_report)?);
    } else {
        print_human_report(&json_report);
    }

    if json_report.passed {
        Ok(CliExitCode::SUCCESS)
    } else {
        Ok(CliExitCode::FAILURE)
    }
}

fn print_human_report(rep: &VerifyGcodeReportJson) {
    let label = rep.source_name.as_deref().unwrap_or("<inline>");
    crate::cli_println!("=== ChipCutter G-Code Backplot & Verification: '{label}' ===");
    crate::cli_println!(
        "Units: {} | WCS: {} | Sections: {} | Segments: {} | Engine: {} ({})",
        rep.parse_summary.initial_units,
        rep.parse_summary.active_wcs,
        rep.parse_summary.section_count,
        rep.parse_summary.total_segments,
        rep.engine.label(),
        rep.resolution.label()
    );
    if let Some(rot) = rep.parse_summary.detected_rotary_axis {
        crate::cli_println!("Rotary 4th Axis: {rot}-Axis detected");
    }
    if let Some(tl) = &rep.timeline {
        crate::cli_println!(
            "Cycle Time: {} ({:.1}s) | Cut={:.1} mm | Rapid={:.1} mm | Removed={:.1} mm^3",
            tl.total_time_hms,
            tl.total_time_sec,
            tl.cutting_distance_mm,
            tl.rapid_distance_mm,
            rep.removed_volume_mm3
        );
    }
    for t in &rep.resolved_tools {
        crate::cli_println!(
            "  Tool T{}: {} (D={:.3} mm, FL={:.1} mm, SO={:.1} mm) [{:?}]",
            t.tool_number,
            t.kind,
            t.diameter_mm,
            t.flute_length_mm,
            t.stickout_length_mm,
            t.source
        );
        if let Some(w) = &t.warning {
            crate::cli_println!("    [WARN] {w}");
        }
    }
    for d in &rep.parse_diagnostics {
        let tag = match d.severity {
            ParseSeverity::Error => "ERROR",
            ParseSeverity::Warning => "WARN ",
            ParseSeverity::Info => "INFO ",
        };
        crate::cli_println!("  [{tag}] Line {}: {} | {}", d.line, d.message, d.raw_line);
    }
    for w in &rep.machine_warnings {
        crate::cli_println!("  [WARN ] Machine: {w}");
    }
    for d in &rep.diagnostics {
        let tag = match d.severity {
            SimSeverity::CriticalError => "ERROR",
            SimSeverity::Warning => "WARN ",
        };
        let line_prefix = d
            .source_line
            .map_or_else(String::new, |ln| format!("Line {ln}: "));
        let snippet = d
            .source_gcode
            .as_deref()
            .map_or_else(String::new, |s| format!(" | {s}"));
        crate::cli_println!(
            "  [{tag}] {line_prefix}[{}] {}{snippet}",
            d.kind.label(),
            d.message
        );
    }
    if let Some(err) = &rep.sim_error {
        crate::cli_eprintln!("  [ERROR] Simulation failed: {err}");
    }
    if let Some(stl) = &rep.exported_stock_stl {
        crate::cli_println!(
            "Exported final stock STL: {stl} ({} triangles)",
            rep.exported_stock_stl_triangles.unwrap_or(0)
        );
    }
    if rep.passed {
        crate::cli_println!(
            "Verification PASSED ({} warning(s), 0 critical errors).",
            rep.warning_count
        );
    } else {
        crate::cli_eprintln!(
            "Verification FAILED ({} critical error(s), {} warning(s){}).",
            rep.critical_error_count,
            rep.warning_count,
            if rep.strict { ", --strict" } else { "" }
        );
    }
}
