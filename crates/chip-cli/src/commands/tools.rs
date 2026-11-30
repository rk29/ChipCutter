//! `chipcutter tools` — Tool library utilities (`import-fusion`, `calc`, `match-preset`, `materials`).

use std::path::PathBuf;

use chip_machines::resolve_machine_definition_cli_override;
use chip_tools::{
    CuttingPreset, ProjectMaterialSelection, WorkpieceMaterialProfile, builtin_workpiece_materials,
    chipload_from_feed, compute_adaptive_thinning_feed, compute_radial_chip_thinning,
    default_starter_tool_library, feed_from_chipload, match_best_preset_for_material,
    resolve_workpiece_material, rpm_from_surface_speed, surface_speed_from_rpm,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        bundle_reload_tools::run_import_fusion, load_project_or_chipz, reach::find_tool_by_filter,
    },
    io::CliExitCode,
};

const M_MIN_TO_FT_MIN: f64 = 3.280_839_895_013_123;

#[derive(Debug, Subcommand)]
pub enum ToolCommands {
    /// Convert a Fusion 360 `.json` or `.tools` (ZIP) library into a native `.tools.toml` file.
    ImportFusion(Box<ToolsImportFusionArgs>),
    /// Coupled SFM/RPM/chipload/feed and radial chip-thinning calculator.
    Calc(Box<ToolsCalcArgs>),
    /// Match the best cutting preset on a tool for a workpiece material (with family fallback).
    #[command(name = "match-preset")]
    MatchPreset(Box<ToolsMatchPresetArgs>),
    /// List the curated built-in workpiece material physics catalog.
    Materials(Box<ToolsMaterialsArgs>),
}

#[derive(Debug, Args)]
pub struct ToolsImportFusionArgs {
    /// Input Fusion 360 `.json` or `.tools` file.
    pub input: PathBuf,
    /// Output `.tools.toml` destination path.
    #[arg(short, long)]
    pub output: PathBuf,
    /// Optional custom library name.
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Debug, Args)]
pub struct ToolsCalcArgs {
    /// Cutter diameter in millimeters (`D`).
    #[arg(long)]
    pub diameter: f64,
    /// Number of cutting flutes (`z`).
    #[arg(long)]
    pub flutes: u32,
    /// Surface cutting speed `Vc` in `m/min` (mutually exclusive with `--rpm`).
    #[arg(long, alias = "vc", conflicts_with = "rpm")]
    pub sfm: Option<f64>,
    /// Spindle speed in `RPM` (mutually exclusive with `--sfm`).
    #[arg(long, conflicts_with = "sfm")]
    pub rpm: Option<f64>,
    /// Target chipload `fz` in `mm/tooth` (mutually exclusive with `--feed`).
    #[arg(long, alias = "fz", conflicts_with = "feed")]
    pub chipload: Option<f64>,
    /// Linear cutting feedrate `Vf` in `mm/min` (mutually exclusive with `--chipload`).
    #[arg(long, conflicts_with = "chipload")]
    pub feed: Option<f64>,
    /// Radial engagement / stepover `ae` in millimeters for radial chip-thinning compensation.
    #[arg(long)]
    pub ae: Option<f64>,
    /// Maximum radial chip-thinning feed boost multiplier (clamped to `[1.0, 5.0]`).
    #[arg(long, default_value_t = 2.5)]
    pub max_thinning_mult: f64,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsMatchPresetArgs {
    /// Optional `.chip.toml` or `.chipz` project providing the tool library.
    #[arg(long, conflicts_with = "machine")]
    pub project: Option<PathBuf>,
    /// Optional machine ID or `.machine.toml` path providing the tool library.
    #[arg(long, conflicts_with = "project")]
    pub machine: Option<String>,
    /// Tool ID, tool number (`1` or `T1`), or tool name to inspect.
    #[arg(long)]
    pub tool: String,
    /// Target workpiece material ID (e.g. `aluminum-6063-t5`, `brass-c360`, `mild-steel-1018`).
    #[arg(long)]
    pub material: String,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsMaterialsArgs {
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct RadialThinningJson {
    ae_mm: f64,
    ae_pct_of_diameter: f64,
    thinning_active: bool,
    thickness_ratio: f64,
    actual_hex_mm: f64,
    max_thinning_mult: f64,
    applied_multiplier: f64,
    compensated_feed_mm_min: f64,
    uncapped_hint_feed_mm_min: f64,
}

#[derive(Debug, Serialize)]
struct ToolsCalcJson {
    diameter_mm: f64,
    flutes: u32,
    surface_speed_m_min: f64,
    surface_speed_sfm_imperial: f64,
    spindle_rpm: f64,
    chipload_mm_tooth: f64,
    cutting_feed_mm_min: f64,
    lead_feed_mm_min: f64,
    ramp_feed_mm_min: f64,
    plunge_feed_mm_min: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    radial_thinning: Option<RadialThinningJson>,
}

#[derive(Debug, Serialize)]
struct MatchPresetJson {
    tool_id: String,
    tool_number: u32,
    tool_name: String,
    requested_material: String,
    resolved_material_id: String,
    resolved_material_name: String,
    material_category: String,
    exact_builtin_material: bool,
    preset_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_preset: Option<CuttingPreset>,
}

#[inline(never)]
pub fn run_tools_import_fusion(
    args: ToolsImportFusionArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    run_import_fusion(args.input, args.output, args.name)
}

#[inline(never)]
pub fn run_tools_calc(args: ToolsCalcArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if !args.diameter.is_finite() || args.diameter <= 0.0 {
        return Err("invalid --diameter: must be finite and > 0 mm".into());
    }
    if args.flutes == 0 {
        return Err("invalid --flutes: must be >= 1".into());
    }

    let (surface_speed_m_min, spindle_rpm) = match (args.sfm, args.rpm) {
        (Some(vc), None) => {
            let rpm = rpm_from_surface_speed(vc, args.diameter)
                .ok_or("invalid --sfm: must be finite and > 0 m/min")?;
            (vc, rpm)
        }
        (None, Some(rpm)) => {
            let vc = surface_speed_from_rpm(rpm, args.diameter)
                .ok_or("invalid --rpm: must be finite and > 0")?;
            (vc, rpm)
        }
        (None, None) => {
            return Err("provide either --sfm <m/min> or --rpm <RPM>".into());
        }
        (Some(_), Some(_)) => {
            return Err("provide either --sfm or --rpm, not both".into());
        }
    };

    let (chipload_mm_tooth, cutting_feed_mm_min) = match (args.chipload, args.feed) {
        (Some(fz), None) => {
            if !fz.is_finite() || fz <= 0.0 {
                return Err("invalid --chipload: must be finite and > 0 mm/tooth".into());
            }
            let vf = feed_from_chipload(spindle_rpm, args.flutes, fz);
            (fz, vf)
        }
        (None, Some(vf)) => {
            if !vf.is_finite() || vf <= 0.0 {
                return Err("invalid --feed: must be finite and > 0 mm/min".into());
            }
            let fz = chipload_from_feed(spindle_rpm, args.flutes, vf)
                .ok_or("unable to derive chipload from --feed")?;
            (fz, vf)
        }
        (None, None) => {
            // Sensible default chipload (0.5% of D, min 0.01 mm/tooth) when only speed is supplied
            let fz = (args.diameter * 0.005).max(0.01);
            let vf = feed_from_chipload(spindle_rpm, args.flutes, fz);
            (fz, vf)
        }
        (Some(_), Some(_)) => {
            return Err("provide either --chipload or --feed, not both".into());
        }
    };

    let radial_thinning = if let Some(ae) = args.ae {
        if !ae.is_finite() || ae <= 0.0 {
            return Err("invalid --ae: must be finite and > 0 mm".into());
        }
        if !args.max_thinning_mult.is_finite() || args.max_thinning_mult < 1.0 {
            return Err("invalid --max-thinning-mult: must be finite and >= 1.0".into());
        }
        let adaptive_feed = compute_adaptive_thinning_feed(
            args.diameter,
            ae,
            cutting_feed_mm_min,
            args.max_thinning_mult,
        );
        let hint =
            compute_radial_chip_thinning(args.diameter, ae, chipload_mm_tooth, cutting_feed_mm_min);
        let (thinning_active, thickness_ratio, actual_hex_mm, uncapped_hint_feed_mm_min) =
            match hint {
                Some(h) => (
                    true,
                    h.thickness_ratio,
                    h.actual_hex_mm,
                    h.compensated_feed_mm_min,
                ),
                None => (false, 1.0, chipload_mm_tooth, cutting_feed_mm_min),
            };
        let applied_multiplier = if cutting_feed_mm_min > 1e-9 {
            adaptive_feed / cutting_feed_mm_min
        } else {
            1.0
        };
        Some(RadialThinningJson {
            ae_mm: ae,
            ae_pct_of_diameter: (ae / args.diameter) * 100.0,
            thinning_active,
            thickness_ratio,
            actual_hex_mm,
            max_thinning_mult: args.max_thinning_mult,
            applied_multiplier,
            compensated_feed_mm_min: adaptive_feed,
            uncapped_hint_feed_mm_min,
        })
    } else {
        None
    };

    let report = ToolsCalcJson {
        diameter_mm: args.diameter,
        flutes: args.flutes,
        surface_speed_m_min,
        surface_speed_sfm_imperial: surface_speed_m_min * M_MIN_TO_FT_MIN,
        spindle_rpm,
        chipload_mm_tooth,
        cutting_feed_mm_min,
        lead_feed_mm_min: 0.8 * cutting_feed_mm_min,
        ramp_feed_mm_min: 0.5 * cutting_feed_mm_min,
        plunge_feed_mm_min: (cutting_feed_mm_min / 3.0).max(10.0),
        radial_thinning,
    };

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        crate::cli_println!("=== ChipCutter Speeds & Feeds Calculator ===");
        crate::cli_println!(
            "Cutter:       Ø{:.3} mm | {} flute(s)",
            report.diameter_mm,
            report.flutes
        );
        crate::cli_println!(
            "Speed:        Vc={:.1} m/min ({:.0} SFM) -> {:.0} RPM",
            report.surface_speed_m_min,
            report.surface_speed_sfm_imperial,
            report.spindle_rpm
        );
        crate::cli_println!(
            "Feed:         fz={:.4} mm/tooth -> Vf={:.1} mm/min (lead={:.1}, ramp={:.1}, plunge={:.1})",
            report.chipload_mm_tooth,
            report.cutting_feed_mm_min,
            report.lead_feed_mm_min,
            report.ramp_feed_mm_min,
            report.plunge_feed_mm_min
        );
        if let Some(rt) = &report.radial_thinning {
            crate::cli_println!(
                "Chip Thinning: ae={:.3} mm ({:.1}% D) | active={} | ratio={:.3} | h_ex={:.4} mm | mult={:.2}x -> Vf_comp={:.1} mm/min",
                rt.ae_mm,
                rt.ae_pct_of_diameter,
                if rt.thinning_active { "yes" } else { "no" },
                rt.thickness_ratio,
                rt.actual_hex_mm,
                rt.applied_multiplier,
                rt.compensated_feed_mm_min
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_match_preset(
    args: ToolsMatchPresetArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let tools = if let Some(proj_path) = &args.project {
        let loaded = load_project_or_chipz(proj_path)?;
        loaded.proj.tools
    } else if let Some(machine_id) = &args.machine {
        resolve_machine_definition_cli_override(machine_id, None)?.tools
    } else {
        default_starter_tool_library().tools
    };

    let tool = find_tool_by_filter(&tools, &args.tool)
        .ok_or_else(|| format!("No tool matched '{}' in tool library", args.tool))?;

    let builtins = builtin_workpiece_materials();
    let exact_builtin_material = builtins
        .iter()
        .any(|m| m.id.eq_ignore_ascii_case(args.material.trim()));
    let sel = if exact_builtin_material {
        ProjectMaterialSelection::builtin(args.material.trim())
    } else {
        let mut s = ProjectMaterialSelection::builtin("custom");
        s.custom_name = Some(args.material.trim().to_string());
        s
    };
    let material = resolve_workpiece_material(Some(&sel));
    let matched = match_best_preset_for_material(tool, &material).cloned();

    let payload = MatchPresetJson {
        tool_id: tool.id.0.clone(),
        tool_number: tool.tool_number,
        tool_name: tool.name.clone(),
        requested_material: args.material,
        resolved_material_id: material.id,
        resolved_material_name: material.name,
        material_category: material.category.label().to_string(),
        exact_builtin_material,
        preset_count: tool.presets.len(),
        matched_preset: matched,
    };

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!(
            "=== Preset Match: T{} '{}' for '{}' ===",
            payload.tool_number,
            payload.tool_name,
            payload.resolved_material_name
        );
        if let Some(p) = &payload.matched_preset {
            crate::cli_println!(
                "Matched: {} ({}) [material='{}'] | RPM={:.0} | Vc={:.1} m/min | fz={:.4} mm | Vf={:.0} mm/min | ap={:.2} mm | ae={:.2} mm",
                p.name,
                p.id,
                p.material,
                p.spindle_rpm,
                p.surface_speed_m_min,
                p.chipload_mm_tooth,
                p.cutting_feed_mm_min,
                p.default_stepdown_mm,
                p.default_stepover_mm
            );
        } else {
            crate::cli_println!("No cutting presets defined on tool '{}'.", payload.tool_id);
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_materials(
    args: ToolsMaterialsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let materials: Vec<WorkpieceMaterialProfile> = builtin_workpiece_materials();

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&materials)?);
    } else {
        crate::cli_println!(
            "{:<22} {:<20} {:<8} {:<8} {:<10} {:<14} Name",
            "ID",
            "Category",
            "u_s",
            "K_c",
            "h_min",
            "Vc (m/min)"
        );
        for m in &materials {
            crate::cli_println!(
                "{:<22} {:<20} {:<8.2} {:<8.0} {:<10.4} {:<14} {}",
                m.id,
                m.category.label(),
                m.specific_cutting_energy_w_s_mm3,
                m.specific_cutting_force_n_mm2,
                m.min_chip_thickness_mm,
                format!(
                    "{:.0}-{:.0}",
                    m.recommended_sfm_range_m_min.0, m.recommended_sfm_range_m_min.1
                ),
                m.name
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}
