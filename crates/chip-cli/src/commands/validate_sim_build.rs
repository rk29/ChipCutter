use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::io::CliExitCode;

use chip_cad::{CadDocument, encode_binary_stl};
use chip_cam::{FixtureKind, MachinabilitySeverity, resolve_setup_fixtures};
use chip_machines::{
    builtin_generic_machine, resolve_machine_definition, resolve_machine_definition_cli_override,
};
use chip_math::{Aabb3, DVec2, DVec3};
use chip_post::{
    PostProfileSource, resolve_post_profile, resolve_post_profile_cli_override,
    validate_safe_output_filename,
};
use chip_project::{
    AllSetupsSimRequest, DiagnosticSeverity, ProjectDocument, ProjectMachinabilityReport,
    SetupPostRequest, SetupSimRequest, ToolpathCache, ValidationDiagnostic,
    analyze_project_machinability, collect_ready_setup_operations, compose_setup_cad_document,
    compute_operation_input_hash, generate_project_blocking_with_parts,
    kinematics_for_post_profile, post_process_project_setup, resolve_setup_kinematics,
    setup_requires_volumetric_sim, simulate_all_setups_with_parts,
    simulate_project_setup_with_parts, validate_project_with_machine_and_parts,
    validate_project_with_parts,
};
use chip_sim::{
    Axis3, HeightfieldStock, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimMeshOptions, SimOperationInput, SimResolution, SimStockColorMode,
    SimStockMesh, SimulatedStock, StockModelKind, TriDexelStock,
    chip_stock::tridexel::spans_contain_coord, extract_tridexel_target_from_cad,
    format_cycle_time_hms, run_setup_simulation, stock_shape_spec_from_cam,
};
use clap::Args;
use serde::Serialize;

use crate::commands::{
    BuildFileSummaryJson, BuildSummaryJson, ProjectSimReportJson, RayProbeResultJson, RaySpanJson,
    SetupSimReportJson, SmoothPreviewReportJson, TabCheckJson, TabVerificationJson,
    generate::{ClExportBundle, matches_setup_filter},
    load_project_or_chipz, load_project_part_cads, parse_sim_backend, parse_sim_engine,
    parse_sim_resolution,
};

#[derive(Debug)]
pub struct ValidateOptions {
    pub project: PathBuf,
    pub generate: bool,
    pub machine_override: Option<String>,
    pub physics: bool,
    pub strict_physics: bool,
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct ValidateReportJson {
    project_name: String,
    machine_id: String,
    passed: bool,
    error_count: usize,
    warning_count: usize,
    diagnostics: Vec<ValidationDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    physics: Option<ProjectMachinabilityReport>,
}

#[inline(never)]
pub fn run_validate(opts: ValidateOptions) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&opts.project)?;
    let mut proj_doc = loaded.proj;
    let proj_dir = loaded.dir.as_deref();
    let loaded_parts = load_project_part_cads(&proj_doc, proj_dir).ok();
    let loaded_cad = loaded_parts.as_ref().and_then(|parts| {
        if proj_doc.setups.is_empty() {
            proj_doc
                .primary_part_model()
                .and_then(|m| parts.get(&m.id))
                .cloned()
        } else {
            compose_setup_cad_document(&proj_doc, 0, parts)
                .ok()
                .map(|c| c.doc)
        }
    });
    let explicit_machine = match opts.machine_override.as_deref() {
        Some(mid) => Some(resolve_machine_definition_cli_override(mid, proj_dir)?),
        None => None,
    };

    let report = validate_project_with_machine_and_parts(
        &proj_doc,
        proj_dir,
        loaded_parts.as_ref(),
        explicit_machine.as_ref(),
    );
    let active_machine_label = explicit_machine
        .as_ref()
        .map_or(proj_doc.effective_machine_id(), |m| m.id.as_str())
        .to_string();

    if !opts.json {
        crate::cli_println!(
            "=== ChipCutter Project Validation: '{}' ===",
            proj_doc.project_name
        );
        crate::cli_println!(
            "Machine: {} | Models: {} | Sketches: {} | Tools: {} | Setups: {}",
            active_machine_label,
            proj_doc.models.len(),
            proj_doc.sketches.len(),
            proj_doc.tools.len(),
            proj_doc.setups.len()
        );
        for diag in &report.diagnostics {
            let tag = match diag.severity {
                DiagnosticSeverity::Warning => "WARN ",
                DiagnosticSeverity::Error => "ERROR",
            };
            crate::cli_println!("  [{tag}] {}: {}", diag.scope, diag.message);
        }
    }

    let mut gen_failed = false;
    if opts.generate {
        if let Some(part_cads) = loaded_parts.as_ref() {
            let mut cache = ToolpathCache::new(64);
            let batch = generate_project_blocking_with_parts(
                &mut proj_doc,
                part_cads,
                proj_dir,
                &mut cache,
                1,
            );
            if !opts.json {
                crate::cli_println!("=== Toolpath Generation Summary ===");
                for (scope, _id, tp) in &batch.generated {
                    crate::cli_println!(
                        "  [OK  ] {}: {} pass(es), {} G1, {} G2/G3, {} drill, cut={:.1} mm, rapid={:.1} mm, est={:.1}s",
                        scope,
                        tp.stats.pass_count,
                        tp.stats.linear_move_count,
                        tp.stats.arc_move_count,
                        tp.stats.drill_cycle_count,
                        tp.stats.cutting_distance_mm,
                        tp.stats.rapid_distance_mm,
                        tp.stats.total_est_time_sec
                    );
                    for w in &tp.warnings {
                        crate::cli_println!("         [WARN] {w}");
                    }
                }
            }
            for (scope, err_msg) in &batch.errors {
                if !opts.json {
                    crate::cli_eprintln!("  [FAIL] {scope}: {err_msg}");
                }
                gen_failed = true;
            }
        } else {
            if !opts.json {
                crate::cli_eprintln!(
                    "  [FAIL] Cannot generate toolpaths: no valid STEP model loaded."
                );
            }
            gen_failed = true;
        }
    }

    let physics_report = if opts.physics {
        let resolved_machine = match explicit_machine {
            Some(m) => m,
            None => resolve_machine_definition(proj_doc.effective_machine_id(), proj_dir)
                .unwrap_or_else(|_| builtin_generic_machine()),
        };
        let phys = analyze_project_machinability(&proj_doc, &resolved_machine, loaded_cad.as_ref());
        if !opts.json {
            crate::cli_println!(
                "=== Machinability & Cutting Physics (Material: {} | Machine: {}) ===",
                phys.material_name,
                phys.machine_name
            );
            for s in &phys.setups {
                for op in &s.operations {
                    if op.suppressed {
                        continue;
                    }
                    if let Some(m) = op.metrics {
                        let load_str = m
                            .spindle_load_pct
                            .map_or_else(|| "n/a".to_string(), |p| format!("{p:.0}%"));
                        let sf_str = if m.deflection.bending_safety_factor.is_finite() {
                            format!("{:.2}", m.deflection.bending_safety_factor)
                        } else {
                            "inf".to_string()
                        };
                        crate::cli_println!(
                            "  [{:<8}] {}/{}: MRR={:.2} cm^3/min | Load={} ({:.1}W) | Defl={:.1}um | SF={} | h_max={:.4}mm",
                            op.severity.label(),
                            s.setup_name,
                            op.op_name,
                            m.mrr_cm3_min,
                            load_str,
                            m.cutting_power_watts,
                            m.deflection.tip_deflection_um,
                            sf_str,
                            m.effective_chip_thickness_mm
                        );
                    }
                    for f in &op.findings {
                        let fix_note = f
                            .suggested_fix
                            .as_ref()
                            .map(|fx| format!(" -> Fix: {}", fx.label()))
                            .unwrap_or_default();
                        crate::cli_println!(
                            "             [{}] {}: {}{}",
                            f.severity.label(),
                            f.title,
                            f.detail,
                            fix_note
                        );
                    }
                }
            }
            crate::cli_println!(
                "Physics summary: {} critical, {} warning(s), {} info (overall: {}).",
                phys.critical_count,
                phys.warning_count,
                phys.info_count,
                phys.severity.label()
            );
        }
        Some(phys)
    } else {
        None
    };

    let strict_physics_failed = opts.strict_physics
        && physics_report
            .as_ref()
            .is_some_and(|p| p.severity == MachinabilitySeverity::Critical || p.critical_count > 0);
    let passed = report.is_valid() && !gen_failed && !strict_physics_failed;

    if opts.json {
        let payload = ValidateReportJson {
            project_name: proj_doc.project_name.clone(),
            machine_id: active_machine_label,
            passed,
            error_count: report.error_count(),
            warning_count: report.warning_count(),
            diagnostics: report.diagnostics,
            physics: physics_report,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else if passed {
        crate::cli_println!(
            "Validation PASSED ({} warning(s), 0 errors).",
            report.warning_count()
        );
    } else if strict_physics_failed {
        crate::cli_eprintln!(
            "Validation FAILED (--strict-physics: {} critical machinability finding(s)).",
            physics_report.as_ref().map_or(0, |p| p.critical_count)
        );
    } else {
        crate::cli_eprintln!(
            "Validation FAILED ({} validation error(s), {} warning(s)).",
            report.error_count(),
            report.warning_count()
        );
    }

    Ok(if passed {
        CliExitCode::SUCCESS
    } else {
        CliExitCode::FAILURE
    })
}

#[derive(Debug, Args)]
pub struct SimulateArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle).
    pub project: PathBuf,
    /// Optional Setup filter (Setup ID, Setup name, or 0-based index).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Simulation engine (`heightmap` fast 2.5D Z-dexel, or `tri-dexel` true 3D volumetric).
    #[arg(long, default_value = "heightmap")]
    pub engine: String,
    /// Simulation compute backend (`auto` GPU with CPU fallback, `gpu`, or `cpu`).
    #[arg(long, default_value = "auto")]
    pub backend: String,
    /// Simulation resolution (`standard`, `fine`, `ultra`).
    #[arg(long, default_value = "standard")]
    pub resolution: String,
    /// Surface deviation pass tolerance band in millimeters for error metrics (`±tolerance`).
    #[arg(long, default_value_t = 0.05)]
    pub tolerance: f64,
    /// Print structured per-stage timing & throughput benchmark summary.
    #[arg(long)]
    pub benchmark: bool,
    /// Simulate all Setups sequentially with volumetric stock carryover and emit cumulative end-of-job metrology.
    #[arg(long)]
    pub all_setups: bool,
    /// Extract raw vs. crease-preserving smoothed display meshes and verify exact metrology invariance.
    #[arg(long)]
    pub smooth_preview: bool,
    /// Evaluate per-vertex effective cutting speed, rubbing/dwell/spike zones, and theoretical finish roughness.
    #[arg(long)]
    pub surface_finish: bool,
    /// Export the final simulated stock mesh as a binary `.stl` file.
    #[arg(long)]
    pub export_stock_stl: Option<PathBuf>,
    /// Probe solid stock spans along a WCS ray `ox,oy,oz,dx,dy,dz` (repeatable).
    #[arg(long = "probe-ray", allow_hyphen_values = true)]
    pub probe_rays: Vec<String>,
    /// Verify uncut holding-tab bridge Z material remains in final stock at every generated tab marker.
    #[arg(long)]
    pub verify_tabs: bool,
    /// Initialize volumetric `TriDexel` stock from the target part solid (for pre-machined 3D deburring/undercut verification).
    #[arg(long)]
    pub initial_stock_from_part: bool,
    /// Optional path to a pre-generated JSON CL-data bundle (`chipcutter generate --emit-cl`) to simulate directly.
    #[arg(long = "cl-bundle")]
    pub cl_bundle: Option<PathBuf>,
    /// Optional target-part gouge verification tolerance in millimeters (defaults to 0.05 mm).
    #[arg(long = "gouge-tol")]
    pub gouge_tol: Option<f64>,
    /// Optional cylindrical rotary U-interval `u_min,u_max` for zone surface-quality metrology (repeatable).
    #[arg(long = "rotary-u-zone", allow_hyphen_values = true)]
    pub rotary_u_zones: Vec<String>,
    /// Emit structured JSON simulation, backend, timing, and error-volume report to stdout.
    #[arg(long)]
    pub json: bool,
    /// Optional path to write structured JSON simulation & error-volume report.
    #[arg(long)]
    pub report: Option<PathBuf>,
}

fn parse_rotary_u_zone(raw: &str) -> Result<(f64, f64), Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!("invalid --rotary-u-zone '{raw}': expected `u_min,u_max`").into());
    }
    let u_min = parts[0].parse::<f64>()?;
    let u_max = parts[1].parse::<f64>()?;
    if !u_min.is_finite() || !u_max.is_finite() || u_min > u_max {
        return Err(
            format!("invalid --rotary-u-zone '{raw}': require finite u_min <= u_max").into(),
        );
    }
    Ok((u_min, u_max))
}

fn evaluate_rotary_u_zones(
    sim: &SetupSimulationResult,
    zones: &[(f64, f64)],
) -> Option<crate::commands::RotaryZoneMetricsJson> {
    let cyl = sim.as_cylindrical()?;
    let mut sum_sq = 0.0_f64;
    let mut sum_signed = 0.0_f64;
    let mut max_gouge = 0.0_f64;
    let mut in_tol = 0usize;
    let mut total = 0usize;
    for iu in 0..cyl.nu {
        let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
        if !zones.iter().any(|&(lo, hi)| (lo..=hi).contains(&u)) {
            continue;
        }
        for it in 0..cyl.ntheta {
            let idx = iu * cyl.ntheta + it;
            let rt = f64::from(cyl.r_target[idx]);
            if rt < 0.0 {
                continue;
            }
            let dev = f64::from(cyl.r_stock[idx]) - rt;
            sum_sq += dev * dev;
            sum_signed += dev;
            if dev < 0.0 {
                max_gouge = max_gouge.max(-dev);
            }
            if dev.abs() <= 0.05 {
                in_tol += 1;
            }
            total += 1;
        }
    }
    let denom = total.max(1) as f64;
    Some(crate::commands::RotaryZoneMetricsJson {
        sample_count: total,
        rms_mm: (sum_sq / denom).sqrt(),
        signed_bias_mm: sum_signed / denom,
        max_gouge_mm: max_gouge,
        in_tol_pct: 100.0 * (in_tol as f64) / denom,
    })
}

fn parse_probe_ray(raw: &str) -> Result<(DVec3, DVec3), Box<dyn std::error::Error>> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 6 {
        return Err(format!(
            "invalid --probe-ray '{raw}': expected 6 comma-separated numbers `ox,oy,oz,dx,dy,dz`"
        )
        .into());
    }
    let mut nums = [0.0_f64; 6];
    for (idx, part) in parts.iter().enumerate() {
        let v = part
            .parse::<f64>()
            .map_err(|e| format!("invalid number '{}' in --probe-ray '{raw}': {e}", part))?;
        if !v.is_finite() {
            return Err(format!("non-finite number '{}' in --probe-ray '{raw}'", part).into());
        }
        nums[idx] = v;
    }
    let origin = DVec3::new(nums[0], nums[1], nums[2]);
    let dir = DVec3::new(nums[3], nums[4], nums[5]);
    let len = dir.length();
    if len <= 1e-12 {
        return Err(format!("invalid --probe-ray '{raw}': direction vector cannot be zero").into());
    }
    Ok((origin, dir / len))
}

fn ray_aabb_slab(origin: DVec3, dir: DVec3, aabb: Aabb3) -> Option<(f64, f64)> {
    let mut tmin = 0.0_f64;
    let mut tmax = f64::INFINITY;
    for axis in 0..3 {
        let (o, d, bmin, bmax) = match axis {
            0 => (origin.x, dir.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, dir.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, dir.z, aabb.min.z, aabb.max.z),
        };
        if d.abs() <= 1e-12 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let mut t1 = (bmin - o) / d;
            let mut t2 = (bmax - o) / d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmax >= tmin && tmax >= 0.0 {
        Some((tmin, tmax))
    } else {
        None
    }
}

fn spans_from_axis_intervals(
    origin: DVec3,
    dir: DVec3,
    axis: Axis3,
    raw_spans: &[(f64, f64)],
) -> Vec<RaySpanJson> {
    let o_w = axis.get(origin);
    let d_w = axis.get(dir);
    if d_w.abs() <= 1e-12 {
        return Vec::new();
    }
    let mut intervals: Vec<(f64, f64)> = Vec::with_capacity(raw_spans.len());
    for &(lo, hi) in raw_spans {
        let mut t0 = (lo - o_w) / d_w;
        let mut t1 = (hi - o_w) / d_w;
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        if t1 < 0.0 {
            continue;
        }
        let t_enter = t0.max(0.0);
        if t1 > t_enter + 1e-9 {
            intervals.push((t_enter, t1));
        }
    }
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    intervals
        .into_iter()
        .map(|(t_enter, t_exit)| {
            let p_enter = origin + dir * t_enter;
            let p_exit = origin + dir * t_exit;
            RaySpanJson {
                t_enter,
                t_exit,
                length_mm: t_exit - t_enter,
                entry_wcs: [p_enter.x, p_enter.y, p_enter.z],
                exit_wcs: [p_exit.x, p_exit.y, p_exit.z],
            }
        })
        .collect()
}

fn tridexel_point_solid(td: &TriDexelStock, p: DVec3) -> bool {
    let mut votes = 0u8;
    for axis in Axis3::ALL {
        let u_ax = axis.u_axis();
        let v_ax = axis.v_axis();
        let iu = ((u_ax.get(p) - u_ax.get(td.origin_wcs)) / td.pitch(u_ax)).floor() as isize;
        let iv = ((v_ax.get(p) - v_ax.get(td.origin_wcs)) / td.pitch(v_ax)).floor() as isize;
        if iu < 0 || iv < 0 || (iu as usize) >= td.dim(u_ax) || (iv as usize) >= td.dim(v_ax) {
            return false;
        }
        let spans = td.plane(axis).ray_spans(iu as usize, iv as usize);
        if spans_contain_coord(&spans, axis.get(p)) {
            votes += 1;
        }
    }
    votes >= 2
}

fn probe_tridexel_ray(td: &TriDexelStock, origin: DVec3, dir: DVec3) -> Vec<RaySpanJson> {
    // Exact axis-aligned dexel plane lookup for +/-X, +/-Y, +/-Z rays
    let aligned_axis = if dir.y.abs() <= 1e-6 && dir.z.abs() <= 1e-6 {
        Some(Axis3::X)
    } else if dir.x.abs() <= 1e-6 && dir.z.abs() <= 1e-6 {
        Some(Axis3::Y)
    } else if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
        Some(Axis3::Z)
    } else {
        None
    };

    if let Some(axis) = aligned_axis {
        let u_ax = axis.u_axis();
        let v_ax = axis.v_axis();
        let iu = ((u_ax.get(origin) - u_ax.get(td.origin_wcs)) / td.pitch(u_ax)).floor() as isize;
        let iv = ((v_ax.get(origin) - v_ax.get(td.origin_wcs)) / td.pitch(v_ax)).floor() as isize;
        if iu < 0 || iv < 0 || (iu as usize) >= td.dim(u_ax) || (iv as usize) >= td.dim(v_ax) {
            return Vec::new();
        }
        let spans: Vec<(f64, f64)> = td
            .plane(axis)
            .ray_spans(iu as usize, iv as usize)
            .iter()
            .map(|s| (s.min_mm, s.max_mm))
            .collect();
        return spans_from_axis_intervals(origin, dir, axis, &spans);
    }

    // General oblique ray marching against the 3-axis majority vote volume
    let Some((t0, t1)) = ray_aabb_slab(origin, dir, td.aabb_wcs()) else {
        return Vec::new();
    };
    let step = (td.mean_pitch_mm() * 0.25).max(0.02);
    let n_steps = (((t1 - t0) / step).ceil() as usize).clamp(1, 200_000);
    let dt = (t1 - t0) / (n_steps as f64);

    let mut out = Vec::new();
    let mut in_solid = false;
    let mut span_start = t0;
    for k in 0..=n_steps {
        let t = t0 + (k as f64) * dt;
        let solid = k < n_steps && tridexel_point_solid(td, origin + dir * (t + 0.5 * dt));
        if solid && !in_solid {
            span_start = t;
            in_solid = true;
        } else if !solid && in_solid {
            let p_enter = origin + dir * span_start;
            let p_exit = origin + dir * t;
            if t > span_start + 1e-9 {
                out.push(RaySpanJson {
                    t_enter: span_start,
                    t_exit: t,
                    length_mm: t - span_start,
                    entry_wcs: [p_enter.x, p_enter.y, p_enter.z],
                    exit_wcs: [p_exit.x, p_exit.y, p_exit.z],
                });
            }
            in_solid = false;
        }
    }
    out
}

fn probe_heightfield_ray(hf: &HeightfieldStock, origin: DVec3, dir: DVec3) -> Vec<RaySpanJson> {
    if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
        let Some(top_z) = hf.sample_stock_z(origin.x, origin.y) else {
            return Vec::new();
        };
        if top_z <= hf.min_bottom_z_mm + 1e-9 {
            return Vec::new();
        }
        return spans_from_axis_intervals(origin, dir, Axis3::Z, &[(hf.min_bottom_z_mm, top_z)]);
    }
    let aabb = Aabb3::new(
        DVec3::new(hf.origin_wcs.x, hf.origin_wcs.y, hf.min_bottom_z_mm),
        DVec3::new(
            hf.origin_wcs.x + (hf.nx as f64) * hf.dx_mm,
            hf.origin_wcs.y + (hf.ny as f64) * hf.dy_mm,
            hf.max_initial_top_z_mm,
        ),
    );
    let Some((t0, t1)) = ray_aabb_slab(origin, dir, aabb) else {
        return Vec::new();
    };
    let step = (hf.dx_mm.min(hf.dy_mm) * 0.25).max(0.02);
    let n_steps = (((t1 - t0) / step).ceil() as usize).clamp(1, 200_000);
    let dt = (t1 - t0) / (n_steps as f64);
    let mut out = Vec::new();
    let mut in_solid = false;
    let mut span_start = t0;
    for k in 0..=n_steps {
        let t = t0 + (k as f64) * dt;
        let p = origin + dir * (t + 0.5 * dt);
        let solid = k < n_steps
            && p.z >= hf.min_bottom_z_mm
            && hf
                .sample_stock_z(p.x, p.y)
                .is_some_and(|top_z| p.z <= top_z);
        if solid && !in_solid {
            span_start = t;
            in_solid = true;
        } else if !solid && in_solid {
            let p_enter = origin + dir * span_start;
            let p_exit = origin + dir * t;
            if t > span_start + 1e-9 {
                out.push(RaySpanJson {
                    t_enter: span_start,
                    t_exit: t,
                    length_mm: t - span_start,
                    entry_wcs: [p_enter.x, p_enter.y, p_enter.z],
                    exit_wcs: [p_exit.x, p_exit.y, p_exit.z],
                });
            }
            in_solid = false;
        }
    }
    out
}

fn probe_stock_ray(stock: &SimulatedStock, origin: DVec3, dir: DVec3) -> RayProbeResultJson {
    let spans = match stock {
        SimulatedStock::TriDexel(td) => probe_tridexel_ray(td, origin, dir),
        SimulatedStock::Heightfield(hf) => probe_heightfield_ray(hf, origin, dir),
        SimulatedStock::Cylindrical(cyl) => {
            if dir.x.abs() <= 1e-6 && dir.y.abs() <= 1e-6 {
                if let Some(top_z) = stock.sample_stock_z(origin.x, origin.y) {
                    let bottom_z = cyl.rotary.center_wcs.z - cyl.rotary.stock_outer_radius_mm;
                    if top_z > bottom_z + 1e-9 {
                        spans_from_axis_intervals(origin, dir, Axis3::Z, &[(bottom_z, top_z)])
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        }
    };
    RayProbeResultJson {
        origin_wcs: [origin.x, origin.y, origin.z],
        dir_wcs: [dir.x, dir.y, dir.z],
        hit: !spans.is_empty(),
        span_count: spans.len(),
        spans,
    }
}

fn count_non_flat_quads(mesh: &SimStockMesh) -> usize {
    if mesh.vertices.len() < 4 || !mesh.vertices.len().is_multiple_of(4) {
        return 0;
    }
    let mut non_flat = 0usize;
    for vs in mesh.vertices.as_chunks::<4>().0 {
        let mut max_angle_deg = 0.0_f64;
        for (a, va) in vs.iter().enumerate() {
            let na = DVec3::new(
                f64::from(va.normal[0]),
                f64::from(va.normal[1]),
                f64::from(va.normal[2]),
            );
            for vb in &vs[(a + 1)..] {
                let nb = DVec3::new(
                    f64::from(vb.normal[0]),
                    f64::from(vb.normal[1]),
                    f64::from(vb.normal[2]),
                );
                let ang = na.cross(nb).length().atan2(na.dot(nb)).to_degrees();
                if ang > max_angle_deg {
                    max_angle_deg = ang;
                }
            }
        }
        if max_angle_deg > 0.1 {
            non_flat += 1;
        }
    }
    non_flat
}

fn evaluate_smooth_preview(
    sim: &SetupSimulationResult,
    tolerance_mm: f64,
) -> SmoothPreviewReportJson {
    let volume_before_mm3 = sim.final_stock.compute_volume_mm3();
    let err_before = sim.error_report.clone();

    let raw_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, false),
    );
    let smooth_mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::ByOperation, true),
    );

    let volume_after_mm3 = sim.final_stock.compute_volume_mm3();
    let volume_delta_mm3 = (volume_after_mm3 - volume_before_mm3).abs();
    let err_after = sim.compute_error_report_at_tolerance(tolerance_mm);
    let error_identical = match (&err_before, &err_after) {
        (Some(a), Some(b)) => {
            (a.total_error_volume_mm3 - b.total_error_volume_mm3).abs() <= 1e-6
                && (a.rms_error_mm - b.rms_error_mm).abs() <= 1e-6
                && (a.max_gouge_mm - b.max_gouge_mm).abs() <= 1e-6
        }
        (None, None) => true,
        _ => false,
    };

    SmoothPreviewReportJson {
        raw_vertex_count: raw_mesh.vertices.len(),
        raw_triangle_count: raw_mesh.indices.len() / 3,
        raw_non_flat_quad_count: count_non_flat_quads(&raw_mesh),
        smoothed_vertex_count: smooth_mesh.vertices.len(),
        smoothed_triangle_count: smooth_mesh.indices.len() / 3,
        smoothed_non_flat_quad_count: count_non_flat_quads(&smooth_mesh),
        volume_before_mm3,
        volume_after_mm3,
        volume_delta_mm3,
        metrology_invariant: volume_delta_mm3 <= 1e-9 && error_identical,
    }
}

fn write_stock_mesh_stl(
    sim: &SetupSimulationResult,
    smooth: bool,
    out_path: &Path,
) -> Result<usize, Box<dyn std::error::Error>> {
    let mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::Metallic, smooth),
    );
    let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
    for idx in mesh.indices.as_chunks::<3>().0 {
        let Some(v0) = mesh.vertices.get(idx[0] as usize) else {
            continue;
        };
        let Some(v1) = mesh.vertices.get(idx[1] as usize) else {
            continue;
        };
        let Some(v2) = mesh.vertices.get(idx[2] as usize) else {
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
        std::fs::create_dir_all(parent)?;
    }
    let bytes = encode_binary_stl("ChipCutter Simulated Stock", &tris);
    std::fs::write(out_path, bytes)?;
    Ok(tris.len())
}

fn verify_setup_tabs(
    proj_doc: &ProjectDocument,
    setup_idx: usize,
    cache: &ToolpathCache,
    sim: &SetupSimulationResult,
) -> TabVerificationJson {
    let ready = collect_ready_setup_operations(proj_doc, setup_idx, cache, 1);
    let mut checks = Vec::new();
    let mut intact_tabs = 0usize;
    let mut failed_tabs = 0usize;

    for item in ready {
        if item.toolpath.tab_markers_wcs.is_empty() {
            continue;
        }
        let tool_radius_mm = 0.5 * item.tool.geometry.cutting_diameter_mm().max(1e-6);
        for (tab_idx, tab) in item.toolpath.tab_markers_wcs.iter().enumerate() {
            let part_bottom_z = tab.center_wcs.z;
            let min_bridge_z = part_bottom_z + (tab.height_mm * 0.45).max(0.35);
            let center_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
            let tan = tab.tangent_xy.normalize_or_zero();
            let shift = tan * (tab.width_mm + tool_radius_mm + 2.0);
            let (kerf_pt, away_z) = if tab.is_shared_bridge {
                let away_pos_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x + shift.x, center_xy.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_neg_z = sim
                    .final_stock
                    .sample_stock_z(center_xy.x - shift.x, center_xy.y - shift.y)
                    .unwrap_or(part_bottom_z);
                (center_xy, away_pos_z.min(away_neg_z))
            } else {
                let n_left = DVec2::new(-tan.y, tan.x);
                let n_right = -n_left;
                let kerf_left = center_xy + n_left * tool_radius_mm;
                let kerf_right = center_xy + n_right * tool_radius_mm;
                let away_left_z = sim
                    .final_stock
                    .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
                    .unwrap_or(part_bottom_z);
                let away_right_z = sim
                    .final_stock
                    .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
                    .unwrap_or(part_bottom_z);
                if away_left_z <= away_right_z {
                    (kerf_left, away_left_z)
                } else {
                    (kerf_right, away_right_z)
                }
            };
            let bridge_z = sim
                .final_stock
                .sample_stock_z(kerf_pt.x, kerf_pt.y)
                .unwrap_or(part_bottom_z);

            let (intact, detail) = if bridge_z < min_bridge_z {
                (
                    false,
                    Some(format!(
                        "kerf Z={bridge_z:.3} mm < min_bridge_z={min_bridge_z:.3} mm (adjacent kerf Z={away_z:.3} mm)"
                    )),
                )
            } else if bridge_z <= away_z + 0.35 {
                (
                    false,
                    Some(format!(
                        "bridge Z={bridge_z:.3} mm is not raised above surrounding cut kerf Z={away_z:.3} mm"
                    )),
                )
            } else {
                (true, None)
            };
            if intact {
                intact_tabs += 1;
            } else {
                failed_tabs += 1;
            }
            checks.push(TabCheckJson {
                op_id: item.op.id.clone(),
                op_name: item.op.name.clone(),
                tab_index: tab_idx,
                contour_index: tab.contour_index,
                center_wcs: [tab.center_wcs.x, tab.center_wcs.y, tab.center_wcs.z],
                kerf_point_xy: [kerf_pt.x, kerf_pt.y],
                width_mm: tab.width_mm,
                height_mm: tab.height_mm,
                is_triangular: tab.is_triangular,
                expected_min_bridge_z_wcs: min_bridge_z,
                actual_bridge_z_wcs: bridge_z,
                adjacent_kerf_z_wcs: away_z,
                intact,
                detail,
            });
        }
    }

    let total_tabs = checks.len();
    TabVerificationJson {
        total_tabs,
        intact_tabs,
        failed_tabs,
        passed: failed_tabs == 0,
        checks,
    }
}

#[allow(clippy::too_many_arguments)]
fn simulate_setup_from_part_solid(
    proj_doc: &ProjectDocument,
    setup_idx: usize,
    cad_doc: &CadDocument,
    proj_dir: Option<&Path>,
    cache: &ToolpathCache,
    resolution: SimResolution,
    backend_choice: SimComputeBackendChoice,
    surface_finish: bool,
) -> Result<SetupSimulationResult, Box<dyn std::error::Error>> {
    let setup = proj_doc
        .setups
        .get(setup_idx)
        .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
    let resolved =
        setup.resolve_with_sketches(cad_doc, &proj_doc.sketches, proj_doc.display_units)?;
    let template =
        TriDexelStock::from_stock_spec(&stock_shape_spec_from_cam(&resolved.stock), resolution)?;
    let init_stock =
        extract_tridexel_target_from_cad(cad_doc, &resolved, &setup.target_bodies, &template)
            .ok_or("cannot initialize stock from part: no valid 3D target part solid found")?;
    let ready = collect_ready_setup_operations(proj_doc, setup_idx, cache, 1);
    let sim_ops: Vec<SimOperationInput<'_>> = ready
        .iter()
        .map(|item| SimOperationInput::from_operation(item.op, item.tool, item.toolpath.as_ref()))
        .collect();

    let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
        let needs_imported = setup
            .fixtures
            .iter()
            .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }));
        let fixture_docs: BTreeMap<String, CadDocument> = if needs_imported {
            proj_doc.load_fixture_cad_documents(proj_dir)
        } else {
            BTreeMap::new()
        };
        resolve_setup_fixtures(setup, &resolved, proj_doc.display_units, |id| {
            fixture_docs.get(id)
        })?
    } else {
        Vec::new()
    };

    let material = proj_doc.effective_workpiece_material();
    let mut input = SetupSimulationInput::new(cad_doc, &resolved, &sim_ops);
    input.target_bodies = &setup.target_bodies;
    input.fixtures = &resolved_fixtures;
    input.resolution = resolution;
    input.engine = SimEngineKind::TriDexel;
    input.backend_choice = backend_choice;
    input.kinematics = resolve_setup_kinematics(proj_doc, setup_idx, proj_dir);
    input.initial_stock = Some(&init_stock);
    input.evaluate_surface_finish = surface_finish;
    input.workpiece_material = Some(&material);

    Ok(run_setup_simulation(&input)?)
}

#[inline(never)]
pub fn run_simulate(args: SimulateArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut sim_engine = parse_sim_engine(&args.engine)?;
    if args.initial_stock_from_part {
        sim_engine = SimEngineKind::TriDexel;
    }
    let sim_backend = parse_sim_backend(&args.backend)?;
    let sim_res_enum = parse_sim_resolution(&args.resolution);
    let tolerance_mm = args.tolerance.abs().max(1e-4);

    let parsed_rays: Vec<(DVec3, DVec3)> = args
        .probe_rays
        .iter()
        .map(|r| parse_probe_ray(r))
        .collect::<Result<Vec<_>, _>>()?;
    let parsed_rotary_zones: Vec<(f64, f64)> = args
        .rotary_u_zones
        .iter()
        .map(|z| parse_rotary_u_zone(z))
        .collect::<Result<Vec<_>, _>>()?;
    let mut verify_config = chip_sim::SimVerificationConfig::default();
    if let Some(gt) = args.gouge_tol {
        verify_config.gouge_tol_mm = gt.abs().max(1e-4);
    }

    let loaded = load_project_or_chipz(&args.project)?;
    let mut proj_doc = loaded.proj;
    let proj_dir = loaded.dir.as_deref();
    let part_cads = load_project_part_cads(&proj_doc, proj_dir)?;
    let empty_cad = CadDocument::empty();
    let primary_cad = proj_doc
        .primary_part_model()
        .and_then(|m| part_cads.get(&m.id))
        .unwrap_or(&empty_cad);

    let mut cache = ToolpathCache::new(128);
    if let Some(cl_path) = &args.cl_bundle {
        let raw_cl = std::fs::read_to_string(cl_path)?;
        let bundle: ClExportBundle = serde_json::from_str(&raw_cl)?;
        for (s_idx, setup) in proj_doc.setups.iter().enumerate() {
            for (o_idx, op) in setup.operations.iter().enumerate() {
                if let Some(entry) = bundle.operations.get(&op.id)
                    && let Some(hash) = compute_operation_input_hash(&proj_doc, s_idx, o_idx, 1)
                {
                    cache.insert(
                        op.id.clone(),
                        hash,
                        std::sync::Arc::new(entry.toolpath.clone()),
                    );
                }
            }
        }
    } else {
        let val_report = validate_project_with_parts(&proj_doc, proj_dir, Some(&part_cads));
        if !val_report.is_valid() {
            for d in &val_report.diagnostics {
                crate::cli_eprintln!(
                    "  [{}] {}: {}",
                    if d.severity == DiagnosticSeverity::Error {
                        "ERROR"
                    } else {
                        "WARN"
                    },
                    d.scope,
                    d.message
                );
            }
            return Ok(CliExitCode::FAILURE);
        }

        let batch = generate_project_blocking_with_parts(
            &mut proj_doc,
            &part_cads,
            proj_dir,
            &mut cache,
            1,
        );
        if !batch.errors.is_empty() {
            for (scope, msg) in &batch.errors {
                crate::cli_eprintln!("  [GEN ERROR] {scope}: {msg}");
            }
            return Ok(CliExitCode::FAILURE);
        }
    }

    if !args.json {
        crate::cli_println!(
            "=== ChipCutter {} Simulation: '{}' [{:?} ({})] ===",
            sim_engine.label(),
            proj_doc.project_name,
            sim_res_enum,
            sim_res_enum.max_grid_dim_for_engine(sim_engine),
        );
    }

    let simulated_pairs: Vec<(usize, SetupSimulationResult)> =
        if let Some(sf) = args.setup_filter.as_deref() {
            let s_idx = proj_doc
                .setups
                .iter()
                .enumerate()
                .find(|(idx, s)| matches_setup_filter(*idx, &s.id, &s.name, sf))
                .map(|(idx, _)| idx)
                .ok_or_else(|| format!("No Setup matched filter '{sf}'"))?;
            let sim = if args.initial_stock_from_part {
                let composed = compose_setup_cad_document(&proj_doc, s_idx, &part_cads)?;
                simulate_setup_from_part_solid(
                    &proj_doc,
                    s_idx,
                    &composed.doc,
                    proj_dir,
                    &cache,
                    sim_res_enum,
                    sim_backend,
                    args.surface_finish,
                )?
            } else {
                let req = SetupSimRequest {
                    project_dir: proj_dir,
                    kinematics: resolve_setup_kinematics(&proj_doc, s_idx, proj_dir),
                    resolution: sim_res_enum,
                    engine: sim_engine,
                    backend_choice: sim_backend,
                    verify_config,
                    evaluate_surface_finish: args.surface_finish,
                    ..SetupSimRequest::new(&proj_doc, s_idx, primary_cad, 1, &cache)
                };
                simulate_project_setup_with_parts(&req, &part_cads)?
            };
            vec![(s_idx, sim)]
        } else if args.initial_stock_from_part {
            let mut pairs = Vec::with_capacity(proj_doc.setups.len());
            for s_idx in 0..proj_doc.setups.len() {
                let composed = compose_setup_cad_document(&proj_doc, s_idx, &part_cads)?;
                let sim = simulate_setup_from_part_solid(
                    &proj_doc,
                    s_idx,
                    &composed.doc,
                    proj_dir,
                    &cache,
                    sim_res_enum,
                    sim_backend,
                    args.surface_finish,
                )?;
                pairs.push((s_idx, sim));
            }
            pairs
        } else {
            let all_sims = simulate_all_setups_with_parts(
                &AllSetupsSimRequest {
                    project_dir: proj_dir,
                    resolution: sim_res_enum,
                    engine: sim_engine,
                    backend_choice: sim_backend,
                    verify_config,
                    evaluate_surface_finish: args.surface_finish,
                    ..AllSetupsSimRequest::new(&proj_doc, primary_cad, 1, &cache)
                },
                &part_cads,
            )?;
            all_sims.into_iter().enumerate().collect()
        };

    let sim_count = simulated_pairs.len();
    let mut setup_reports = Vec::with_capacity(sim_count);
    let mut any_critical = false;
    let mut any_tab_failure = false;
    let mut total_verified_tabs = 0usize;
    let mut final_error_report = None;

    for (pos, (s_idx, mut sim)) in simulated_pairs.into_iter().enumerate() {
        let setup = &proj_doc.setups[s_idx];
        if (tolerance_mm - 0.05).abs() > 1e-6
            && let Some(recomputed) = sim.compute_error_report_at_tolerance(tolerance_mm)
        {
            sim.error_report = Some(recomputed);
        }

        let smooth_preview = if args.smooth_preview {
            Some(evaluate_smooth_preview(&sim, tolerance_mm))
        } else {
            None
        };

        let ray_probes: Vec<RayProbeResultJson> = parsed_rays
            .iter()
            .map(|&(o, d)| probe_stock_ray(&sim.final_stock, o, d))
            .collect();
        let rotary_zone_metrics = if parsed_rotary_zones.is_empty() {
            None
        } else {
            evaluate_rotary_u_zones(&sim, &parsed_rotary_zones)
        };

        let tab_verification = if args.verify_tabs {
            let tv = verify_setup_tabs(&proj_doc, s_idx, &cache, &sim);
            total_verified_tabs += tv.total_tabs;
            if !tv.passed {
                any_tab_failure = true;
            }
            Some(tv)
        } else {
            None
        };

        let mut exported_stock_stl = None;
        let mut exported_stock_stl_triangles = None;
        if let Some(stl_path) = &args.export_stock_stl
            && pos + 1 == sim_count
        {
            let tri_count = write_stock_mesh_stl(&sim, args.smooth_preview, stl_path)?;
            exported_stock_stl = Some(stl_path.display().to_string());
            exported_stock_stl_triangles = Some(tri_count);
        }

        if !args.json {
            let hms = format_cycle_time_hms(sim.timeline.total_time_sec);
            let backend_short = if sim.active_backend.is_gpu {
                format!("GPU/{}", sim.active_backend.backend_api)
            } else {
                "CPU".to_string()
            };
            let stock_tag = stock_kind_slug(sim.stock_kind());
            let carry_tag = sim
                .carried_over_from_setup
                .as_deref()
                .map(|src| format!(" · carried over from '{src}'"))
                .unwrap_or_default();
            crate::cli_println!(
                "Setup '{}' [{}] ({} · {}{}): Cycle = {} ({:.1}s cut, {:.1}s rapid, {:.1}s ATC) | Stock: {:.0} -> {:.0} mm^3 (removed {:.0} mm^3)",
                setup.name,
                setup.wcs_slot.short_code(),
                stock_tag,
                backend_short,
                carry_tag,
                hms,
                sim.timeline.total_cutting_time_sec,
                sim.timeline.total_rapid_time_sec,
                sim.timeline.total_tool_change_time_sec,
                sim.initial_stock_volume_mm3,
                sim.remaining_stock_volume_mm3,
                sim.removed_volume_mm3
            );
            if args.benchmark {
                let backend_mode = if sim.active_backend.is_gpu {
                    "gpu"
                } else {
                    "cpu"
                };
                crate::cli_println!(
                    "  Benchmark: backend={} | adapter='{}' ({}) | engine={} | stock={} | resolution={:?} ({})",
                    backend_mode,
                    sim.active_backend.adapter_name,
                    sim.active_backend.backend_api,
                    sim.engine.short_slug(),
                    stock_tag,
                    sim.resolution,
                    sim.resolution.max_grid_dim_for_engine(sim.engine),
                );
                crate::cli_println!(
                    "  Timing: total={:.2} ms (target_setup={:.2} ms, sweep={:.2} ms, metrics={:.2} ms) | segments={} | throughput={:.1} seg/s",
                    sim.timing.total_ms,
                    sim.timing.target_setup_ms,
                    sim.timing.sweep_ms,
                    sim.timing.metrics_ms,
                    sim.timing.total_segments,
                    sim.timing.segments_per_sec,
                );
            }
            if let Some(err) = &sim.error_report {
                crate::cli_println!(
                    "  Error Volume: total={:.2} mm^3 ({:.2}% of target) | excess={:.2} mm^3 | gouge={:.2} mm^3 | efficiency={:.1}%",
                    err.total_error_volume_mm3,
                    err.error_volume_pct_of_target,
                    err.excess_volume_mm3,
                    err.gouge_volume_mm3,
                    err.material_removal_efficiency_pct
                );
                if let Some(stub_v) = err.holding_stub_volume_mm3 {
                    let part_ex = err
                        .part_excess_volume_mm3
                        .unwrap_or_else(|| (err.excess_volume_mm3 - stub_v).max(0.0));
                    let part_err_pct = if err.target_volume_mm3 > 1e-6 {
                        100.0 * (part_ex + err.gouge_volume_mm3) / err.target_volume_mm3
                    } else {
                        0.0
                    };
                    crate::cli_println!(
                        "  Part Window: part_excess={:.2} mm^3 ({:.2}% of target) | Holding Stub: {:.2} mm^3",
                        part_ex,
                        part_err_pct,
                        stub_v
                    );
                }
                crate::cli_println!(
                    "  Surface Deviation (±{:.3} mm): RMS={:.4} mm | MAE={:.4} mm | Bias={:+.4} mm | P95={:.4} mm | P99={:.4} mm | In-Tol={:.1}% | MaxExcess=+{:.4} mm | MaxGouge=-{:.4} mm",
                    err.tolerance_mm,
                    err.rms_error_mm,
                    err.mean_abs_error_mm,
                    err.mean_signed_error_mm,
                    err.p95_abs_error_mm,
                    err.p99_abs_error_mm,
                    err.in_tolerance_surface_pct,
                    err.max_excess_mm,
                    err.max_gouge_mm
                );
            }
            if let Some(sf) = &sim.surface_finish_report {
                crate::cli_println!(
                    "  Surface Speed & Finish ({} verts): Vc={:.1}/{:.1}/{:.1} m/min (min/med/max, rec {:.0}-{:.0}) | Feed={:.0}/{:.0}/{:.0} mm/min | Rubbing={:.1}% | Dwell={:.1}% | Spike={:.1}% | Cusp={:.1} um (P95 {:.1} um) | Score={:.2}",
                    sf.analyzed_vertex_count,
                    sf.min_vc_m_min,
                    sf.median_vc_m_min,
                    sf.max_vc_m_min,
                    sf.material_recommended_vc_range_m_min.0,
                    sf.material_recommended_vc_range_m_min.1,
                    sf.min_surface_feed_mm_min,
                    sf.median_surface_feed_mm_min,
                    sf.max_surface_feed_mm_min,
                    sf.rubbing_area_pct,
                    sf.dwell_area_pct,
                    sf.speed_spike_area_pct,
                    sf.median_estimated_cusp_um,
                    sf.p95_estimated_cusp_um,
                    sf.estimated_finish_score
                );
            }
            if let Some(sp) = &smooth_preview {
                crate::cli_println!(
                    "  Smooth Preview: raw={} tris ({} verts, {} non-flat quads) | smoothed={} tris ({} verts, {} non-flat quads) | metrology_invariant={} (dV={:.6} mm^3)",
                    sp.raw_triangle_count,
                    sp.raw_vertex_count,
                    sp.raw_non_flat_quad_count,
                    sp.smoothed_triangle_count,
                    sp.smoothed_vertex_count,
                    sp.smoothed_non_flat_quad_count,
                    sp.metrology_invariant,
                    sp.volume_delta_mm3
                );
            }
            for (r_idx, rp) in ray_probes.iter().enumerate() {
                crate::cli_println!(
                    "  Ray Probe #{}: origin=({:.2},{:.2},{:.2}) dir=({:.3},{:.3},{:.3}) -> {} span(s)",
                    r_idx + 1,
                    rp.origin_wcs[0],
                    rp.origin_wcs[1],
                    rp.origin_wcs[2],
                    rp.dir_wcs[0],
                    rp.dir_wcs[1],
                    rp.dir_wcs[2],
                    rp.span_count
                );
                for (si, sp) in rp.spans.iter().enumerate() {
                    crate::cli_println!(
                        "    Span #{}: t=[{:.3}, {:.3}] len={:.3} mm | ({:.2},{:.2},{:.2}) -> ({:.2},{:.2},{:.2})",
                        si + 1,
                        sp.t_enter,
                        sp.t_exit,
                        sp.length_mm,
                        sp.entry_wcs[0],
                        sp.entry_wcs[1],
                        sp.entry_wcs[2],
                        sp.exit_wcs[0],
                        sp.exit_wcs[1],
                        sp.exit_wcs[2]
                    );
                }
            }
            if let Some(tv) = &tab_verification {
                crate::cli_println!(
                    "  Holding Tabs: {}/{} intact (passed={})",
                    tv.intact_tabs,
                    tv.total_tabs,
                    tv.passed
                );
                for ch in &tv.checks {
                    if !ch.intact {
                        crate::cli_eprintln!(
                            "    [TAB FAIL] {} tab #{}: {}",
                            ch.op_name,
                            ch.tab_index,
                            ch.detail.as_deref().unwrap_or("missing uncut bridge")
                        );
                    }
                }
            }
            if let (Some(stl_path), Some(tris)) =
                (&exported_stock_stl, exported_stock_stl_triangles)
            {
                crate::cli_println!("  Exported stock STL ({tris} triangles) to {stl_path}");
            }
            for d in &sim.diagnostics {
                crate::cli_println!(
                    "  {} [{}] {} (seg #{}, t={:.2}s): {}",
                    d.severity.badge(),
                    d.kind.label(),
                    d.op_name,
                    d.global_seg_idx,
                    d.timeline_time_sec,
                    d.message
                );
            }
        }

        if sim.has_critical_errors() {
            any_critical = true;
        }
        if let Some(ref rep) = sim.error_report {
            final_error_report = Some(rep.clone());
        }
        let mut rep = build_sim_report_json(&setup.id, &setup.name, sim_res_enum, sim);
        rep.smooth_preview = smooth_preview;
        rep.ray_probes = ray_probes;
        rep.tab_verification = tab_verification;
        rep.exported_stock_stl = exported_stock_stl;
        rep.exported_stock_stl_triangles = exported_stock_stl_triangles;
        rep.rotary_zone_metrics = rotary_zone_metrics;
        setup_reports.push(rep);
    }

    if args.verify_tabs && total_verified_tabs == 0 {
        any_tab_failure = true;
    }

    let cumulative_error_report = if args.all_setups {
        final_error_report
    } else {
        None
    };

    if !args.json
        && args.all_setups
        && let Some(ref cum) = cumulative_error_report
    {
        crate::cli_println!(
            "=== Cumulative Multi-Setup Metrology ({} Setup(s), ±{:.3} mm) ===",
            setup_reports.len(),
            cum.tolerance_mm
        );
        crate::cli_println!(
            "  Final Error Volume: total={:.2} mm^3 ({:.2}% of target) | excess={:.2} mm^3 | gouge={:.2} mm^3 | efficiency={:.1}%",
            cum.total_error_volume_mm3,
            cum.error_volume_pct_of_target,
            cum.excess_volume_mm3,
            cum.gouge_volume_mm3,
            cum.material_removal_efficiency_pct
        );
        if let Some(stub_v) = cum.holding_stub_volume_mm3 {
            let part_ex = cum
                .part_excess_volume_mm3
                .unwrap_or_else(|| (cum.excess_volume_mm3 - stub_v).max(0.0));
            let part_err_pct = if cum.target_volume_mm3 > 1e-6 {
                100.0 * (part_ex + cum.gouge_volume_mm3) / cum.target_volume_mm3
            } else {
                0.0
            };
            crate::cli_println!(
                "  Final Part Window: part_excess={:.2} mm^3 ({:.2}% of target) | Holding Stub: {:.2} mm^3",
                part_ex,
                part_err_pct,
                stub_v
            );
        }
        crate::cli_println!(
            "  Final Surface Deviation: RMS={:.4} mm | In-Tol={:.1}% | MaxExcess=+{:.4} mm | MaxGouge=-{:.4} mm",
            cum.rms_error_mm,
            cum.in_tolerance_surface_pct,
            cum.max_excess_mm,
            cum.max_gouge_mm
        );
    }

    let passed = !any_critical && !any_tab_failure;
    let full_report = ProjectSimReportJson {
        project_name: proj_doc.project_name.clone(),
        passed,
        setups: setup_reports,
        cumulative_error_report,
    };
    let json_text = if args.json || args.report.is_some() {
        Some(serde_json::to_string_pretty(&full_report)?)
    } else {
        None
    };

    if let Some(report_path) = args.report {
        if let Some(parent) = report_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        if let Some(text) = &json_text {
            std::fs::write(&report_path, text)?;
        }
        if !args.json {
            crate::cli_println!("Wrote JSON simulation report to {}", report_path.display());
        }
    }

    if args.json {
        if let Some(text) = &json_text {
            crate::cli_println!("{text}");
        }
    } else if any_critical {
        crate::cli_eprintln!("Simulation FAILED: Critical crash or gouge detected!");
    } else if any_tab_failure {
        crate::cli_eprintln!("Simulation FAILED: Holding tab verification failed!");
    } else {
        crate::cli_println!("Simulation PASSED (0 critical crashes/gouges).");
    }

    if passed {
        Ok(CliExitCode::SUCCESS)
    } else {
        Ok(CliExitCode::FAILURE)
    }
}

#[derive(Debug, Args)]
pub struct BuildArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle).
    pub project: PathBuf,
    /// Output directory for emitted `.nc`/`.ngc` G-code files and `build_summary.json`.
    #[arg(short, long, default_value = "out")]
    pub output_dir: PathBuf,
    /// Optional filter to build only a specific Setup (by Setup name or ID).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Optional post-processor profile ID (`grbl`, `grblhal_atc`, `linuxcnc`) or `.post.toml` file path override.
    #[arg(long = "post")]
    pub post_override: Option<String>,
    /// Allow non-critical simulation warnings (critical crashes/gouges still block build!).
    #[arg(long)]
    pub allow_warnings: bool,
}

#[inline(never)]
pub fn run_build(args: BuildArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let mut proj_doc = loaded.proj;
    let proj_dir = loaded.dir.as_deref();
    let part_cads = load_project_part_cads(&proj_doc, proj_dir)?;
    let empty_cad = CadDocument::empty();
    let primary_cad = proj_doc
        .primary_part_model()
        .and_then(|m| part_cads.get(&m.id))
        .unwrap_or(&empty_cad);

    let val_report = validate_project_with_parts(&proj_doc, proj_dir, Some(&part_cads));
    if !val_report.is_valid() {
        for d in &val_report.diagnostics {
            crate::cli_eprintln!("  [VALIDATION] {}: {}", d.scope, d.message);
        }
        return Ok(CliExitCode::FAILURE);
    }

    let mut cache = ToolpathCache::new(128);
    let batch =
        generate_project_blocking_with_parts(&mut proj_doc, &part_cads, proj_dir, &mut cache, 1);
    if !batch.errors.is_empty() {
        for (scope, msg) in &batch.errors {
            crate::cli_eprintln!("  [GEN ERROR] {scope}: {msg}");
        }
        return Ok(CliExitCode::FAILURE);
    }

    std::fs::create_dir_all(&args.output_dir)?;

    let proj_file_name = proj_doc.project_name.as_str();
    let proj_stem = args
        .project
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".chip"))
        .unwrap_or("program");

    let mut emitted_summaries = Vec::new();
    let mut sim_summaries = Vec::new();
    let mut matched_any_setup = false;

    let mut carryover_sims: Option<Vec<Option<SetupSimulationResult>>> = if proj_doc
        .setups
        .iter()
        .any(|s| s.carryover_from_setup_id.is_some())
    {
        let all = simulate_all_setups_with_parts(
            &AllSetupsSimRequest {
                project_dir: proj_dir,
                resolution: SimResolution::Standard,
                engine: SimEngineKind::TriDexel,
                backend_choice: SimComputeBackendChoice::Cpu,
                ..AllSetupsSimRequest::new(&proj_doc, primary_cad, 1, &cache)
            },
            &part_cads,
        )?;
        Some(all.into_iter().map(Some).collect())
    } else {
        None
    };

    for (s_idx, setup) in proj_doc.setups.iter().enumerate() {
        if let Some(filter) = &args.setup_filter {
            let f_low = filter.to_ascii_lowercase();
            if setup.name.to_ascii_lowercase() != f_low && setup.id.to_ascii_lowercase() != f_low {
                continue;
            }
        }
        matched_any_setup = true;

        let post_profile = if let Some(cli_post) = args.post_override.as_deref() {
            resolve_post_profile_cli_override(cli_post, proj_dir)?
        } else {
            resolve_post_profile(&setup.post_profile, proj_dir)?
        };
        if post_profile.source == PostProfileSource::ProjectOrBundle {
            crate::cli_eprintln!(
                "  [POST WARN] Setup '{}' uses custom post profile '{}' loaded from project/bundle directory; review emitted header/footer G-code before machining.",
                setup.name,
                post_profile.id
            );
        }
        let kin = if proj_doc.machine_id.is_some() {
            resolve_setup_kinematics(&proj_doc, s_idx, proj_dir)
        } else {
            kinematics_for_post_profile(&post_profile)
        };

        // Mandatory pre-post physical crash, gouge, & fixture gate (`06-simulation.md` §4)!
        // Automatically select full-3D Tri-Dexel when a Setup carries over volumetric stock or
        // runs undercut strategies / relieved-neck undercut/thread cutters.
        let sim = if let Some(slot) = carryover_sims.as_mut().and_then(|v| v.get_mut(s_idx))
            && let Some(precomputed) = slot.take()
        {
            precomputed
        } else {
            let needs_tridexel = setup_requires_volumetric_sim(&proj_doc, s_idx);
            let sim_req = SetupSimRequest {
                project_dir: proj_dir,
                kinematics: kin,
                resolution: SimResolution::Standard,
                engine: if needs_tridexel {
                    SimEngineKind::TriDexel
                } else {
                    SimEngineKind::Heightmap
                },
                backend_choice: if needs_tridexel {
                    SimComputeBackendChoice::Auto
                } else {
                    SimComputeBackendChoice::Cpu
                },
                ..SetupSimRequest::new(&proj_doc, s_idx, primary_cad, 1, &cache)
            };
            simulate_project_setup_with_parts(&sim_req, &part_cads)?
        };

        for d in &sim.diagnostics {
            crate::cli_eprintln!(
                "  {} [{}] {}: {}",
                d.severity.badge(),
                d.kind.label(),
                d.op_name,
                d.message
            );
        }
        let counts = sim.diagnostic_counts();
        if counts.has_critical_errors() {
            crate::cli_eprintln!(
                "Build ABORTED for Setup '{}': {} critical crash/gouge error(s) detected!",
                setup.name,
                counts.critical_errors
            );
            return Ok(CliExitCode::FAILURE);
        }
        if counts.has_warnings() && !args.allow_warnings {
            crate::cli_eprintln!(
                "Build ABORTED for Setup '{}': {} simulation warning(s) detected! Inspect warnings or pass --allow-warnings to override non-critical warnings.",
                setup.name,
                counts.warnings
            );
            return Ok(CliExitCode::FAILURE);
        }

        let setup_stem = if proj_doc.setups.len() > 1 {
            format!("{proj_stem}_{}", setup.id)
        } else {
            proj_stem.to_string()
        };
        let composed_for_post = compose_setup_cad_document(&proj_doc, s_idx, &part_cads)?;
        let nc_files = post_process_project_setup(&SetupPostRequest {
            project: &proj_doc,
            setup_idx: s_idx,
            cad_doc: &composed_for_post.doc,
            cad_revision: 1,
            cache: &cache,
            post_profile: &post_profile,
            project_label: proj_file_name,
            program_stem: &setup_stem,
        })?;

        for nc in nc_files {
            let safe_name = validate_safe_output_filename(&nc.filename)?;
            let out_path = args.output_dir.join(safe_name);
            std::fs::write(&out_path, &nc.content)?;
            crate::cli_println!(
                "  [NC  ] Wrote {} ({} lines, max {} chars/line, tools {:?})",
                out_path.display(),
                nc.line_count,
                nc.max_line_chars,
                nc.tool_numbers
            );
            emitted_summaries.push(BuildFileSummaryJson {
                setup_name: setup.name.clone(),
                post_profile_id: post_profile.id.clone(),
                filename: nc.filename,
                line_count: nc.line_count,
                max_line_chars: nc.max_line_chars,
                tool_numbers: nc.tool_numbers,
                operation_names: nc.operation_names,
                est_time_sec: nc.est_time_sec,
                warnings: nc.warnings,
            });
        }

        sim_summaries.push(build_sim_report_json(
            &setup.id,
            &setup.name,
            SimResolution::Standard,
            sim,
        ));
    }

    if !matched_any_setup {
        crate::cli_eprintln!("No Setup matched filter {:?}.", args.setup_filter);
        return Ok(CliExitCode::FAILURE);
    }

    let summary_path = args.output_dir.join("build_summary.json");
    let summary = BuildSummaryJson {
        project_name: proj_doc.project_name,
        files: emitted_summaries,
        simulation: sim_summaries,
    };
    std::fs::write(&summary_path, serde_json::to_string_pretty(&summary)?)?;
    crate::cli_println!(
        "Build SUCCEEDED — summary written to {}",
        summary_path.display()
    );
    Ok(CliExitCode::SUCCESS)
}

fn stock_kind_slug(kind: StockModelKind) -> &'static str {
    match kind {
        StockModelKind::Heightfield25D => "heightfield",
        StockModelKind::TriDexel3D => "tri_dexel",
        StockModelKind::Cylindrical4Axis(_) => "cylindrical",
    }
}

fn build_sim_report_json(
    setup_id: &str,
    setup_name: &str,
    resolution: SimResolution,
    sim: SetupSimulationResult,
) -> SetupSimReportJson {
    let hms = format_cycle_time_hms(sim.timeline.total_time_sec);
    let counts = sim.diagnostic_counts();
    let crit = counts.critical_errors;
    let warn = counts.warnings;
    let stock_kind = stock_kind_slug(sim.stock_kind()).to_string();
    let starting_stock_volume_mm3 = sim.reconstruct_stock_at_time(0.0).compute_volume_mm3();
    SetupSimReportJson {
        setup_id: setup_id.to_string(),
        setup_name: setup_name.to_string(),
        carried_over_from_setup: sim.carried_over_from_setup,
        engine: sim.engine,
        stock_kind,
        resolution,
        backend: sim.active_backend,
        timing: sim.timing,
        total_time_sec: sim.timeline.total_time_sec,
        total_time_hms: hms,
        cutting_time_sec: sim.timeline.total_cutting_time_sec,
        rapid_time_sec: sim.timeline.total_rapid_time_sec,
        tool_change_time_sec: sim.timeline.total_tool_change_time_sec,
        initial_stock_volume_mm3: sim.initial_stock_volume_mm3,
        starting_stock_volume_mm3,
        remaining_stock_volume_mm3: sim.remaining_stock_volume_mm3,
        removed_volume_mm3: sim.removed_volume_mm3,
        critical_error_count: crit,
        warning_count: warn,
        diagnostics: sim.diagnostics,
        error_report: sim.error_report,
        surface_finish_report: sim.surface_finish_report,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        exported_stock_stl: None,
        exported_stock_stl_triangles: None,
        rotary_zone_metrics: None,
    }
}
