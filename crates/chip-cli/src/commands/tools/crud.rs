//! Tool library listing, inspection, CRUD, pruning, and machine sync commands.

use chip_machines::resolve_machine_definition_cli_override_in;
use chip_project::ProjectDocument;
use chip_tools::{Tool, ToolId};
use serde::Serialize;

use super::{
    args::{
        ToolsAddArgs, ToolsDuplicateArgs, ToolsEditArgs, ToolsInspectArgs, ToolsListArgs,
        ToolsPruneUnusedArgs, ToolsRemoveArgs, ToolsSyncFromMachineArgs,
    },
    catalog::{
        ToolStore, find_tool_in_global_catalog, find_tool_index, load_cli_global_tool_catalog,
        load_cli_global_tool_catalog_for_machine, next_tool_id, next_tool_number,
        parse_coolant_mode, parse_spindle_dir,
    },
    geometry::{apply_geometry_edits, build_cutter_geometry},
};
use crate::{
    commands::{
        author_util::{
            load_json_arg, merge_json_value, parse_display_unit, print_json, save_project_to_dest,
        },
        load_project_or_chipz,
        reach::find_tool_by_filter,
    },
    io::CliExitCode,
};

#[inline(never)]
pub fn run_tools_list(args: ToolsListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    #[derive(Serialize)]
    struct Row {
        id: String,
        tool_number: u32,
        name: String,
        kind: String,
        diameter_mm: f64,
        flutes: u32,
        flute_length_mm: f64,
        stickout_length_mm: f64,
        preset_count: usize,
        preferred: bool,
        origin: String,
    }

    let (source, active_machine, mut rows): (String, Option<String>, Vec<Row>) =
        if let Some(proj_path) = args.project.as_deref() {
            let loaded = load_project_or_chipz(proj_path)?;
            let eff_machine = loaded.proj.effective_machine_id().to_string();
            let catalog = load_cli_global_tool_catalog(
                args.config_dir.as_deref(),
                Some(&eff_machine),
                loaded.dir.as_deref(),
            );
            let rows = loaded
                .proj
                .tools
                .iter()
                .map(|t| Row {
                    id: t.id.0.clone(),
                    tool_number: t.tool_number,
                    name: t.name.clone(),
                    kind: t.geometry.kind_label().to_string(),
                    diameter_mm: t.geometry.cutting_diameter_mm(),
                    flutes: t.geometry.flutes(),
                    flute_length_mm: t.geometry.flute_length_mm(),
                    stickout_length_mm: t.stickout_length_mm,
                    preset_count: t.presets.len(),
                    preferred: catalog.is_preferred(&t.id),
                    origin: "project".to_string(),
                })
                .collect();
            (
                format!("project:{}", loaded.proj.project_name),
                Some(eff_machine),
                rows,
            )
        } else {
            let (catalog, resolved_machine) = load_cli_global_tool_catalog_for_machine(
                args.machine.as_deref(),
                args.config_dir.as_deref(),
                None,
            )?;
            let active_id = resolved_machine
                .as_ref()
                .map(|m| m.id.clone())
                .or_else(|| Some(chip_machines::DEFAULT_MACHINE_ID.to_string()));
            let src = match resolved_machine {
                Some(ref m) => format!("global:machine:{}", m.id),
                None => "global".to_string(),
            };
            let rows = catalog
                .library
                .tools
                .iter()
                .map(|t| {
                    let origin = if catalog.is_user_tool(&t.id) {
                        "user"
                    } else if catalog.is_builtin(&t.id) {
                        "builtin"
                    } else {
                        "machine"
                    };
                    Row {
                        id: t.id.0.clone(),
                        tool_number: t.tool_number,
                        name: t.name.clone(),
                        kind: t.geometry.kind_label().to_string(),
                        diameter_mm: t.geometry.cutting_diameter_mm(),
                        flutes: t.geometry.flutes(),
                        flute_length_mm: t.geometry.flute_length_mm(),
                        stickout_length_mm: t.stickout_length_mm,
                        preset_count: t.presets.len(),
                        preferred: catalog.is_preferred(&t.id),
                        origin: origin.to_string(),
                    }
                })
                .collect();
            (src, active_id, rows)
        };

    if args.preferred_only {
        rows.retain(|r| r.preferred);
    }
    let preferred_count = rows.iter().filter(|r| r.preferred).count();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            source: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            active_machine: Option<String>,
            count: usize,
            preferred_count: usize,
            tools: Vec<Row>,
        }
        print_json(&Resp {
            source,
            active_machine,
            count: rows.len(),
            preferred_count,
            tools: rows,
        })?;
    } else {
        crate::cli_println!(
            "=== Tool Library ({source}, {} tool(s), {preferred_count} preferred) ===",
            rows.len()
        );
        for r in &rows {
            let pref_tag = if r.preferred { " [preferred]" } else { "" };
            let origin_tag = if r.origin == "user" { " [user]" } else { "" };
            crate::cli_println!(
                "  T{:<3} [{}] {:<28} | {:<18} | Ø{:.3} mm | {}F | LOC={:.1} | stickout={:.1} | {} preset(s){pref_tag}{origin_tag}",
                r.tool_number,
                r.id,
                r.name,
                r.kind,
                r.diameter_mm,
                r.flutes,
                r.flute_length_mm,
                r.stickout_length_mm,
                r.preset_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_inspect(
    args: ToolsInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let tool = if let Some(proj_path) = args.project.as_deref() {
        let loaded = load_project_or_chipz(proj_path)?;
        find_tool_by_filter(&loaded.proj.tools, &args.tool)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "no tool matched '{}' in project:{}",
                    args.tool, loaded.proj.project_name
                )
            })?
    } else {
        let (catalog, _) = load_cli_global_tool_catalog_for_machine(
            args.machine.as_deref(),
            args.config_dir.as_deref(),
            None,
        )?;
        find_tool_in_global_catalog(&catalog, &args.tool)
            .cloned()
            .ok_or_else(|| format!("no tool matched '{}' in global tool catalog", args.tool))?
    };

    if args.json {
        print_json(&tool)?;
    } else {
        crate::cli_println!(
            "=== Tool T{}: {} [{}] ({}) ===",
            tool.tool_number,
            tool.name,
            tool.id.0,
            tool.geometry.kind_label()
        );
        crate::cli_println!(
            "Diameter: Ø{:.3} mm | Flutes: {} | LOC: {:.2} mm | OAL: {:.2} mm | Shank: Ø{:.3} mm | Stickout: {:.2} mm",
            tool.geometry.cutting_diameter_mm(),
            tool.geometry.flutes(),
            tool.geometry.flute_length_mm(),
            tool.geometry.overall_length_mm(),
            tool.geometry.shank_diameter_mm(),
            tool.stickout_length_mm
        );
        crate::cli_println!(
            "Spindle: {} | Coolant: {} | Presets: {}",
            tool.spindle_direction.label(),
            tool.default_coolant.label(),
            tool.presets.len()
        );
        for p in &tool.presets {
            let mat_id_note = p
                .material_id
                .as_deref()
                .map(|id| format!(", material_id={id}"))
                .unwrap_or_default();
            crate::cli_println!(
                "  Preset [{}] {} ({}{mat_id_note}) — {:.0} RPM, {:.0} mm/min, fz={:.4} mm, ap={:.2}, ae={:.2}",
                p.id,
                p.name,
                p.material,
                p.spindle_rpm,
                p.cutting_feed_mm_min,
                p.chipload_mm_tooth,
                p.default_stepdown_mm,
                p.default_stepover_mm
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_add(args: ToolsAddArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut store = ToolStore::open_for_write(
        args.project.clone(),
        args.config_dir.clone(),
        args.output.clone(),
    )?;
    let (geometry, prefix) = build_cutter_geometry(&args)?;
    let num = args
        .number
        .unwrap_or_else(|| next_tool_number(store.tools()));
    let id = match args.id {
        Some(ref explicit) => {
            if explicit.trim().is_empty() {
                return Err("--id must not be empty".into());
            }
            if store.tools().iter().any(|t| t.id.0 == *explicit) {
                return Err(format!("tool ID '{explicit}' already exists").into());
            }
            explicit.clone()
        }
        None => next_tool_id(store.tools(), prefix, num),
    };
    let name = args.name.unwrap_or_else(|| {
        format!(
            "Ø{:.2}mm {}",
            geometry.cutting_diameter_mm(),
            geometry.kind_label()
        )
    });
    let stickout = args
        .stickout
        .unwrap_or_else(|| (geometry.flute_length_mm() + 4.0).min(geometry.overall_length_mm()));

    let mut tool = Tool {
        id: ToolId(id),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name,
        vendor: args.vendor,
        product_id: args.product_id,
        native_unit: parse_display_unit(&args.units)?,
        spindle_direction: parse_spindle_dir(&args.spindle)?,
        default_coolant: parse_coolant_mode(&args.coolant)?,
        stickout_length_mm: stickout,
        geometry,
        presets: Vec::new(),
    };

    if let Some(ref tj) = args.tool_json {
        let patch = load_json_arg(tj)?;
        let mut cur = serde_json::to_value(&tool)?;
        merge_json_value(&mut cur, patch);
        tool = serde_json::from_value::<Tool>(cur)?;
    }

    tool.validate()?;
    store.tools_mut().push(tool.clone());
    let dest = store.sort_and_save()?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            tool: Tool,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            tool,
        })?;
    } else {
        crate::cli_println!(
            "Added tool T{} '{}' ({}) -> {}",
            tool.tool_number,
            tool.id.0,
            tool.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_edit(args: ToolsEditArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut store = ToolStore::open_for_write(
        args.project.clone(),
        args.config_dir.clone(),
        args.output.clone(),
    )?;
    let idx = find_tool_index(store.tools(), &args.tool)?;
    let mut edited = store.tools()[idx].clone();

    if let Some(ref tj) = args.tool_json {
        let patch = load_json_arg(tj)?;
        let mut cur = serde_json::to_value(&edited)?;
        merge_json_value(&mut cur, patch);
        edited = serde_json::from_value::<Tool>(cur)?;
    }
    if let Some(ref name) = args.name {
        edited.name = name.clone();
    }
    if let Some(num) = args.number {
        edited.tool_number = num;
        edited.length_offset_number = num;
        edited.diameter_offset_number = num;
    }
    if let Some(ref v) = args.vendor {
        edited.vendor = if v.trim().is_empty() {
            None
        } else {
            Some(v.clone())
        };
    }
    if let Some(ref pid) = args.product_id {
        edited.product_id = if pid.trim().is_empty() {
            None
        } else {
            Some(pid.clone())
        };
    }
    if let Some(ref sp) = args.spindle {
        edited.spindle_direction = parse_spindle_dir(sp)?;
    }
    if let Some(ref cl) = args.coolant {
        edited.default_coolant = parse_coolant_mode(cl)?;
    }
    if let Some(st) = args.stickout {
        edited.stickout_length_mm = st;
    }
    apply_geometry_edits(&mut edited.geometry, &args);
    edited.validate()?;

    let tid = edited.id.clone();
    store.tools_mut()[idx] = edited.clone();
    store.mark_ops_dirty_for_tool(&tid);
    let dest = store.sort_and_save()?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            tool: Tool,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            tool: edited,
        })?;
    } else {
        crate::cli_println!(
            "Updated tool T{} '{}' ({}) -> {}",
            edited.tool_number,
            edited.id.0,
            edited.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_duplicate(
    args: ToolsDuplicateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut store = ToolStore::open_for_write(args.project, args.config_dir, args.output)?;
    let src_idx = find_tool_index(store.tools(), &args.tool)?;
    let mut dup = store.tools()[src_idx].clone();
    let num = args
        .number
        .unwrap_or_else(|| next_tool_number(store.tools()));
    dup.tool_number = num;
    dup.length_offset_number = num;
    dup.diameter_offset_number = num;
    dup.id = ToolId(match args.new_id {
        Some(ref explicit) => {
            if explicit.trim().is_empty() {
                return Err("--new-id must not be empty".into());
            }
            if store.tools().iter().any(|t| t.id.0 == *explicit) {
                return Err(format!("tool ID '{explicit}' already exists").into());
            }
            explicit.clone()
        }
        None => {
            let base = format!("{}_copy", dup.id.0);
            let mut cand = base.clone();
            let mut k = 2usize;
            while store.tools().iter().any(|t| t.id.0 == cand) {
                cand = format!("{base}_{k}");
                k += 1;
            }
            cand
        }
    });
    dup.name = args.name.unwrap_or_else(|| format!("{} (Copy)", dup.name));
    dup.validate()?;
    store.tools_mut().push(dup.clone());
    let dest = store.sort_and_save()?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            tool: Tool,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            tool: dup,
        })?;
    } else {
        crate::cli_println!(
            "Duplicated tool -> T{} '{}' ({}) in {}",
            dup.tool_number,
            dup.id.0,
            dup.name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_remove(args: ToolsRemoveArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut store = ToolStore::open_for_write(args.project, args.config_dir, args.output)?;
    let idx = find_tool_index(store.tools(), &args.tool)?;
    let removed_id = store.tools()[idx].id.clone();
    let removed_name = store.tools()[idx].name.clone();

    if let ToolStore::Project { doc, .. } = &mut store {
        let usage = doc.tool_usage_map();
        if let Some(refs) = usage.get(&removed_id)
            && !refs.is_empty()
        {
            if !args.force {
                return Err(format!(
                    "tool '{}' is referenced by {} operation(s); pass --force to remove and detach it",
                    removed_id.0,
                    refs.len()
                )
                .into());
            }
            for setup in &mut doc.setups {
                for op in &mut setup.operations {
                    if op.tool_id.as_ref() == Some(&removed_id) {
                        op.tool_id = None;
                        op.preset_id = None;
                        op.mark_dirty();
                    }
                    if let Some(chip_cam::StrategyParams::VCarve(vp)) = &mut op.strategy
                        && vp.clearing_tool_id.as_ref() == Some(&removed_id)
                    {
                        vp.clearing_tool_id = None;
                        vp.clearing_preset_id = None;
                        op.mark_dirty();
                    }
                }
            }
        }
    }

    store.tools_mut().remove(idx);
    let remaining = store.tools().len();
    let dest = store.sort_and_save()?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            removed_id: String,
            removed_name: String,
            remaining_tools: usize,
            output_path: String,
        }
        print_json(&Resp {
            removed_id: removed_id.0,
            removed_name,
            remaining_tools: remaining,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed tool '{}' ({}) -> {}",
            removed_id.0,
            removed_name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_prune_unused(
    args: ToolsPruneUnusedArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let pruned_ids: Vec<String> = proj.unused_tool_ids().into_iter().map(|t| t.0).collect();
    let pruned_count = proj.prune_unused_tools();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            pruned_count: usize,
            pruned_ids: Vec<String>,
            remaining_tools: usize,
            output_path: String,
        }
        print_json(&Resp {
            pruned_count,
            pruned_ids,
            remaining_tools: proj.tools.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Pruned {pruned_count} unused tool(s) ({} remaining) -> {}",
            proj.tools.len(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_sync_from_machine(
    args: ToolsSyncFromMachineArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let machine_id = args
        .machine
        .unwrap_or_else(|| proj.effective_machine_id().to_string());
    let machine =
        resolve_machine_definition_cli_override_in(&machine_id, None, args.config_dir.as_deref())?;
    let synced_count = machine.tools.len();
    for tool in &machine.tools {
        proj.sync_tool_from_global(tool);
    }
    let pruned_count = if args.prune_unused {
        proj.prune_unused_tools()
    } else {
        0
    };
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            machine_id: String,
            synced_count: usize,
            pruned_count: usize,
            total_project_tools: usize,
            output_path: String,
        }
        print_json(&Resp {
            machine_id: machine.id,
            synced_count,
            pruned_count,
            total_project_tools: proj.tools.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Synced {synced_count} tool(s) from machine '{}' (pruned: {pruned_count}, total: {}) -> {}",
            machine.id,
            proj.tools.len(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
