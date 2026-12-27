//! Per-material cutting preset authoring (`tools preset add|delete`).

use std::path::Path;

use chip_machines::{resolve_machine_definition_cli_override_in, resolve_machine_definition_in};
use chip_tools::{
    CuttingPreset, SurfaceSpeedPresetSpec, WorkpieceMaterialProfile,
    builtin_workpiece_material_by_id, builtin_workpiece_materials, chipload_from_feed,
    derive_preset_for_material, rpm_from_surface_speed, surface_speed_from_rpm,
};
use serde::Serialize;

use super::{
    args::{ToolsPresetAddArgs, ToolsPresetDeleteArgs},
    catalog::{ToolStore, find_tool_index, parse_coolant_mode},
};
use crate::{commands::author_util::print_json, io::CliExitCode};

#[inline(never)]
pub fn run_tools_preset_add(
    args: ToolsPresetAddArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let config_dir = args.config_dir.clone();
    let project_path = args.project.clone();
    let mut store = ToolStore::open_for_write(args.project, args.config_dir, args.output)?;
    let idx = find_tool_index(store.tools(), &args.tool)?;
    let tool_snapshot = store.tools()[idx].clone();
    let dia = tool_snapshot.geometry.cutting_diameter_mm();
    let flutes = tool_snapshot.geometry.flutes();

    // 1. Resolve canonical `--material-id` (validated against built-in catalog) and display label.
    let (resolved_profile, canonical_material_id, material_label): (
        Option<WorkpieceMaterialProfile>,
        Option<String>,
        String,
    ) = if let Some(ref raw_mid) = args.material_id {
        let trimmed = raw_mid.trim();
        let profile = builtin_workpiece_material_by_id(trimmed).ok_or_else(|| {
            format!(
                "unknown --material-id '{trimmed}'; run `chipcutter tools materials` to list valid built-in material IDs"
            )
        })?;
        let label = args
            .material
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| profile.name.clone());
        let mid = profile.id.clone();
        (Some(profile), Some(mid), label)
    } else if let Some(ref raw_mat) = args.material {
        let trimmed = raw_mat.trim();
        if trimmed.is_empty() {
            return Err("--material must not be empty".into());
        }
        if args.derive {
            let builtins = builtin_workpiece_materials();
            let profile = builtins
                .into_iter()
                .find(|m| {
                    m.id.eq_ignore_ascii_case(trimmed) || m.name.eq_ignore_ascii_case(trimmed)
                })
                .ok_or_else(|| {
                    format!(
                        "--derive requires a built-in material via --material-id <id> (could not match '{trimmed}')"
                    )
                })?;
            let mid = profile.id.clone();
            let label = profile.name.clone();
            (Some(profile), Some(mid), label)
        } else {
            (None, None, trimmed.to_string())
        }
    } else if args.derive {
        return Err(
            "--derive requires --material-id <id> (valid built-in workpiece material ID)".into(),
        );
    } else {
        return Err("provide --material <label> or --material-id <id>".into());
    };

    if let Some(sd) = args.stepdown
        && (!sd.is_finite() || sd <= 0.0)
    {
        return Err("invalid --stepdown: must be finite and > 0 mm".into());
    }
    if let Some(so) = args.stepover
        && (!so.is_finite() || so <= 0.0)
    {
        return Err("invalid --stepover: must be finite and > 0 mm".into());
    }

    let derived_baseline = if args.derive {
        let profile = resolved_profile
            .as_ref()
            .ok_or("--derive requires a valid built-in material profile")?;
        let user_machines_dir = config_dir.as_deref().map(|d| d.join("machines"));
        let machine_max_rpm = if let Some(ref m_spec) = args.machine {
            let m = resolve_machine_definition_cli_override_in(
                m_spec,
                user_machines_dir.as_deref(),
                project_path.as_deref().and_then(Path::parent),
            )?;
            Some(m.spindle.max_rpm)
        } else if let Some(eff_machine_id) = store.effective_machine_id() {
            resolve_machine_definition_in(
                eff_machine_id,
                user_machines_dir.as_deref(),
                project_path.as_deref().and_then(Path::parent),
            )
            .ok()
            .map(|m| m.spindle.max_rpm)
        } else {
            None
        };
        Some(derive_preset_for_material(
            &tool_snapshot,
            profile,
            machine_max_rpm,
        ))
    } else {
        None
    };

    let preset_name = match args.name {
        Some(n) if !n.trim().is_empty() => n,
        Some(_) => return Err("--name must not be empty".into()),
        None => {
            if let Some(ref derived) = derived_baseline {
                derived.name.clone()
            } else if let Some(ref profile) = resolved_profile {
                profile.name.clone()
            } else {
                return Err("--name is required unless --derive or --material-id is set".into());
            }
        }
    };

    let preset_id = args.id.unwrap_or_else(|| {
        if let Some(ref derived) = derived_baseline
            && preset_name == derived.name
        {
            return derived.id.clone();
        }
        let slug: String = preset_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed = slug.trim_matches('_').to_string();
        if trimmed.is_empty() {
            format!("preset_{}", tool_snapshot.presets.len() + 1)
        } else {
            trimmed
        }
    });

    let explicit_coolant = match &args.coolant {
        Some(c) => Some(parse_coolant_mode(c)?),
        None => None,
    };

    let mut preset = if let Some(mut derived) = derived_baseline {
        derived.id = preset_id;
        derived.name = preset_name;
        derived.material = material_label;
        derived.material_id = canonical_material_id.clone();
        if let Some(sd) = args.stepdown {
            derived.default_stepdown_mm = sd;
        }
        if let Some(so) = args.stepover {
            derived.default_stepover_mm = so;
        }
        if let Some(opt) = args.optimal_load {
            derived = derived.with_optimal_load_mm(opt);
        }
        if let Some(cl) = explicit_coolant {
            derived.coolant_override = Some(cl);
        }
        let speed_overridden = args.sfm.is_some() || args.rpm.is_some();
        let feed_overridden = args.chipload.is_some() || args.feed.is_some();
        if speed_overridden || feed_overridden {
            let (vc_m_min, rpm) = match (args.sfm, args.rpm) {
                (Some(vc), None) => {
                    let r = rpm_from_surface_speed(vc, dia)
                        .ok_or("invalid --sfm: must be finite and > 0 m/min")?;
                    (vc, r)
                }
                (None, Some(r)) => {
                    let vc = surface_speed_from_rpm(r, dia)
                        .ok_or("invalid --rpm: must be finite and > 0")?;
                    (vc, r)
                }
                (None, None) => (derived.surface_speed_m_min, derived.spindle_rpm),
                (Some(_), Some(_)) => return Err("provide either --sfm or --rpm, not both".into()),
            };
            let fz = match (args.chipload, args.feed) {
                (Some(c), None) => {
                    if !c.is_finite() || c <= 0.0 {
                        return Err("invalid --chipload: must be finite and > 0".into());
                    }
                    c
                }
                (None, Some(vf)) => chipload_from_feed(rpm, flutes, vf)
                    .ok_or("invalid --feed: must be finite and > 0")?,
                (None, None) => derived.chipload_mm_tooth,
                (Some(_), Some(_)) => {
                    return Err("provide either --chipload or --feed, not both".into());
                }
            };
            let mut rebuilt = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: &derived.id,
                name: &derived.name,
                material: &derived.material,
                diameter_mm: dia,
                flutes,
                surface_speed_m_min: vc_m_min,
                chipload_mm_tooth: fz,
                default_stepdown_mm: derived.default_stepdown_mm,
                default_stepover_mm: derived.default_stepover_mm,
                coolant_override: derived.coolant_override,
            });
            rebuilt.material_id = derived.material_id;
            rebuilt.optimal_load_mm = derived.optimal_load_mm;
            rebuilt
        } else {
            derived
        }
    } else {
        let (vc_m_min, rpm) = match (args.sfm, args.rpm) {
            (Some(vc), None) => {
                let r = rpm_from_surface_speed(vc, dia)
                    .ok_or("invalid --sfm: must be finite and > 0 m/min")?;
                (vc, r)
            }
            (None, Some(r)) => {
                let vc = surface_speed_from_rpm(r, dia)
                    .ok_or("invalid --rpm: must be finite and > 0")?;
                (vc, r)
            }
            (None, None) => {
                let vc = 180.0;
                let r = rpm_from_surface_speed(vc, dia).unwrap_or(10_000.0);
                (vc, r)
            }
            (Some(_), Some(_)) => return Err("provide either --sfm or --rpm, not both".into()),
        };

        let fz = match (args.chipload, args.feed) {
            (Some(c), None) => {
                if !c.is_finite() || c <= 0.0 {
                    return Err("invalid --chipload: must be finite and > 0".into());
                }
                c
            }
            (None, Some(vf)) => chipload_from_feed(rpm, flutes, vf)
                .ok_or("invalid --feed: must be finite and > 0")?,
            (None, None) => (dia * 0.005).max(0.01),
            (Some(_), Some(_)) => {
                return Err("provide either --chipload or --feed, not both".into());
            }
        };

        let mut p = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: &preset_id,
            name: &preset_name,
            material: &material_label,
            diameter_mm: dia,
            flutes,
            surface_speed_m_min: vc_m_min,
            chipload_mm_tooth: fz,
            default_stepdown_mm: args.stepdown.unwrap_or(2.0),
            default_stepover_mm: args.stepover.unwrap_or(2.4),
            coolant_override: explicit_coolant,
        });
        if let Some(opt) = args.optimal_load {
            p = p.with_optimal_load_mm(opt);
        }
        p
    };

    if let Some(mid) = canonical_material_id {
        preset = preset.with_material_id(mid);
    }

    let tool_id = store.tools()[idx].id.clone();
    let (preset, dest, invalidated_setup_ids, invalidated_op_ids) =
        store.upsert_preset(idx, tool_id.clone(), preset)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            tool_id: String,
            output_path: String,
            preset: CuttingPreset,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_setup_ids: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_op_ids: Vec<String>,
        }
        print_json(&Resp {
            tool_id: tool_id.0,
            output_path: dest.display().to_string(),
            preset,
            invalidated_setup_ids,
            invalidated_op_ids,
        })?;
    } else {
        let mid_note = preset
            .material_id
            .as_deref()
            .map(|id| format!(" [{id}]"))
            .unwrap_or_default();
        crate::cli_println!(
            "Saved preset '{}' ({}{mid_note}, {:.0} RPM, {:.0} mm/min) on tool '{}' -> {}",
            preset.id,
            preset.material,
            preset.spindle_rpm,
            preset.cutting_feed_mm_min,
            tool_id.0,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_preset_delete(
    args: ToolsPresetDeleteArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut store = ToolStore::open_for_write(args.project, args.config_dir, args.output)?;
    let idx = find_tool_index(store.tools(), &args.tool)?;
    let tool_id = store.tools()[idx].id.clone();
    let needle = args.preset.trim();
    let p_idx = store.tools()[idx]
        .presets
        .iter()
        .position(|p| p.id.eq_ignore_ascii_case(needle) || p.name.eq_ignore_ascii_case(needle))
        .ok_or_else(|| format!("preset '{needle}' not found on tool '{}'", tool_id.0))?;
    let preset_id = store.tools()[idx].presets[p_idx].id.clone();
    let (removed_id, remaining, dest) =
        store.delete_preset(idx, tool_id.clone(), p_idx, preset_id)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            tool_id: String,
            deleted_preset_id: String,
            remaining_presets: usize,
            output_path: String,
        }
        print_json(&Resp {
            tool_id: tool_id.0,
            deleted_preset_id: removed_id,
            remaining_presets: remaining,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Deleted preset '{}' from tool '{}' ({remaining} remaining) -> {}",
            removed_id,
            tool_id.0,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
