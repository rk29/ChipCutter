//! Fusion 360 import, speeds/feeds calculator, preset matching, and material catalog commands.

use chip_machines::resolve_machine_definition_in;
use chip_math::DisplayUnit;
use chip_tools::{
    CuttingPreset, PresetMatchQuality, ProjectMaterialSelection, Tool, WorkpieceMaterialProfile,
    builtin_workpiece_materials, chipload_from_feed, compute_adaptive_thinning_feed,
    compute_radial_chip_thinning, derive_preset_for_material, feed_from_chipload,
    match_best_preset_with_quality, resolve_workpiece_material, rpm_from_surface_speed,
    surface_speed_from_rpm,
};
use serde::Serialize;

use super::{
    args::{ToolsCalcArgs, ToolsImportFusionArgs, ToolsMatchPresetArgs, ToolsMaterialsArgs},
    catalog::{
        find_tool_in_global_catalog, load_cli_global_tool_catalog,
        load_cli_global_tool_catalog_for_machine,
    },
};
use crate::{
    commands::{
        author_util::print_json, bundle_reload_tools::run_import_fusion, load_project_or_chipz,
        reach::find_tool_by_filter,
    },
    io::CliExitCode,
};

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
    material_id: String,
    resolved_material_id: String,
    resolved_material_name: String,
    material_category: String,
    exact_builtin_material: bool,
    quality: PresetMatchQuality,
    score: u32,
    preset_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_preset: Option<CuttingPreset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    derived_preset: Option<CuttingPreset>,
}

fn preset_match_quality_str(quality: PresetMatchQuality) -> &'static str {
    match quality {
        PresetMatchQuality::Exact => "exact",
        PresetMatchQuality::FamilyFallback => "family_fallback",
        PresetMatchQuality::Mismatch => "mismatch",
    }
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

    let (lead_feed_mm_min, ramp_feed_mm_min, plunge_feed_mm_min) =
        CuttingPreset::default_secondary_feeds(cutting_feed_mm_min);
    let report = ToolsCalcJson {
        diameter_mm: args.diameter,
        flutes: args.flutes,
        surface_speed_m_min,
        surface_speed_sfm_imperial: DisplayUnit::Inch.surface_speed_from_m_min(surface_speed_m_min),
        spindle_rpm,
        chipload_mm_tooth,
        cutting_feed_mm_min,
        lead_feed_mm_min,
        ramp_feed_mm_min,
        plunge_feed_mm_min,
        radial_thinning,
    };

    if args.json {
        print_json(&report)?;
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
    let (tool, machine_max_rpm): (Tool, Option<f64>) = if let Some(proj_path) = &args.project {
        let loaded = load_project_or_chipz(proj_path)?;
        let eff_machine = loaded.proj.effective_machine_id().to_string();
        let user_machines_dir = args.config_dir.as_deref().map(|d| d.join("machines"));
        let max_rpm = resolve_machine_definition_in(
            &eff_machine,
            user_machines_dir.as_deref(),
            loaded.dir.as_deref(),
        )
        .ok()
        .map(|m| m.spindle.max_rpm);
        let found = find_tool_by_filter(&loaded.proj.tools, &args.tool)
            .cloned()
            .or_else(|| {
                let catalog = load_cli_global_tool_catalog(
                    args.config_dir.as_deref(),
                    Some(&eff_machine),
                    loaded.dir.as_deref(),
                );
                find_tool_in_global_catalog(&catalog, &args.tool).cloned()
            })
            .ok_or_else(|| {
                format!(
                    "No tool matched '{}' in project or global tool library",
                    args.tool
                )
            })?;
        (found, max_rpm)
    } else {
        let (catalog, resolved_machine) = load_cli_global_tool_catalog_for_machine(
            args.machine.as_deref(),
            args.config_dir.as_deref(),
            None,
        )?;
        let max_rpm = resolved_machine.as_ref().map(|m| m.spindle.max_rpm);
        let found = find_tool_in_global_catalog(&catalog, &args.tool)
            .cloned()
            .ok_or_else(|| format!("No tool matched '{}' in global tool catalog", args.tool))?;
        (found, max_rpm)
    };

    let mat_raw = args.material.trim();
    let builtins = builtin_workpiece_materials();
    let matched_builtin = builtins
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(mat_raw) || m.name.eq_ignore_ascii_case(mat_raw));
    let exact_builtin_material = matched_builtin.is_some();
    let sel = if let Some(bm) = matched_builtin {
        ProjectMaterialSelection::builtin(bm.id.clone())
    } else {
        let mut s = ProjectMaterialSelection::builtin("custom");
        s.custom_name = Some(mat_raw.to_string());
        s
    };
    let material = resolve_workpiece_material(Some(&sel));
    let match_result = match_best_preset_with_quality(&tool, &material);
    let (matched_preset, quality, score) = match match_result {
        Some(res) => (Some(res.preset.clone()), res.quality, res.score),
        None => (None, PresetMatchQuality::Mismatch, 0),
    };
    let derived_preset = if args.derive_if_mismatch && quality == PresetMatchQuality::Mismatch {
        Some(derive_preset_for_material(
            &tool,
            &material,
            machine_max_rpm,
        ))
    } else {
        None
    };

    let payload = MatchPresetJson {
        tool_id: tool.id.0.clone(),
        tool_number: tool.tool_number,
        tool_name: tool.name.clone(),
        requested_material: args.material,
        material_id: material.id.clone(),
        resolved_material_id: material.id,
        resolved_material_name: material.name,
        material_category: material.category.label().to_string(),
        exact_builtin_material,
        quality,
        score,
        preset_count: tool.presets.len(),
        matched_preset,
        derived_preset,
    };

    if args.json {
        print_json(&payload)?;
    } else {
        crate::cli_println!(
            "=== Preset Match: T{} '{}' for '{}' ({}) ===",
            payload.tool_number,
            payload.tool_name,
            payload.resolved_material_name,
            payload.material_id
        );
        crate::cli_println!(
            "Quality: {} (score={}) | Material ID: {}",
            preset_match_quality_str(payload.quality),
            payload.score,
            payload.material_id
        );
        if let Some(p) = &payload.matched_preset {
            let p_mid = p.material_id.as_deref().unwrap_or("none");
            crate::cli_println!(
                "Matched: {} ({}) [material='{}', material_id='{}'] | RPM={:.0} | Vc={:.1} m/min | fz={:.4} mm | Vf={:.0} mm/min | ap={:.2} mm | ae={:.2} mm",
                p.name,
                p.id,
                p.material,
                p_mid,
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
        if let Some(dp) = &payload.derived_preset {
            crate::cli_println!(
                "Derived: {} ({}) [material='{}', material_id='{}'] | RPM={:.0} | Vc={:.1} m/min | fz={:.4} mm | Vf={:.0} mm/min | ap={:.2} mm | ae={:.2} mm",
                dp.name,
                dp.id,
                dp.material,
                dp.material_id.as_deref().unwrap_or("none"),
                dp.spindle_rpm,
                dp.surface_speed_m_min,
                dp.chipload_mm_tooth,
                dp.cutting_feed_mm_min,
                dp.default_stepdown_mm,
                dp.default_stepover_mm
            );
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
        print_json(&materials)?;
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
