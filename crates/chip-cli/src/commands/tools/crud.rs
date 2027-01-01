//! Tool library listing, inspection, CRUD, pruning, and machine sync commands.

use chip_machines::resolve_machine_definition_cli_override_in;
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext};
use chip_tools::{Tool, ToolId};
use serde::Serialize;

use super::{
    args::{
        ToolsAddArgs, ToolsDuplicateArgs, ToolsEditArgs, ToolsListArgs, ToolsPruneUnusedArgs,
        ToolsRemoveArgs, ToolsSyncFromMachineArgs,
    },
    catalog::{
        ToolStore, find_tool_index, load_cli_global_tool_catalog,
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
            let resolved_tools =
                chip_project::resolve_project_tools(&loaded.proj, loaded.dir.as_deref())?;
            let rows = resolved_tools
                .effective_tools
                .iter()
                .map(|t| {
                    let origin = if loaded.proj.tool(&t.id).is_some() {
                        "project"
                    } else {
                        "tools_file"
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

    let (tool, dest) = store.add_tool(tool)?;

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
    let original_id = store.tools()[idx].id.clone();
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
    let (edited, dest, invalidated_setup_ids, invalidated_op_ids) =
        store.update_tool(idx, original_id, edited)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            tool: Tool,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_setup_ids: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_op_ids: Vec<String>,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            tool: edited,
            invalidated_setup_ids,
            invalidated_op_ids,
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
    let source_id = store.tools()[src_idx].id.clone();
    let (dup, dest) =
        store.duplicate_tool(src_idx, source_id, args.new_id, args.name, args.number)?;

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

    let (remaining, dest, invalidated_setup_ids, invalidated_op_ids) =
        store.remove_tool(idx, removed_id.clone(), args.force)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            removed_id: String,
            removed_name: String,
            remaining_tools: usize,
            output_path: String,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_setup_ids: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_op_ids: Vec<String>,
        }
        print_json(&Resp {
            removed_id: removed_id.0,
            removed_name,
            remaining_tools: remaining,
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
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
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let mut qctx = QueryContext::empty();
    if let Some(dir) = args.project.parent() {
        qctx = qctx.with_project_dir(dir);
    }
    let mut session = ProjectSession::new(doc);
    let (removed_tool_ids, remaining_tools) = match session.execute_with_context(
        ProjectCommand::PruneUnusedProjectTools { undo_label: None },
        &qctx,
    )? {
        CommandOutcome::UnusedProjectToolsPruned {
            removed_tool_ids,
            remaining_tools,
        } => (removed_tool_ids, remaining_tools),
        _ => return Err("unexpected command outcome for PruneUnusedProjectTools".into()),
    };
    let pruned_ids: Vec<String> = removed_tool_ids.into_iter().map(|t| t.0).collect();
    let pruned_count = pruned_ids.len();
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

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
            remaining_tools,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Pruned {pruned_count} unused tool(s) ({remaining_tools} remaining) -> {}",
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_tools_sync_from_machine(
    args: ToolsSyncFromMachineArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let machine_id = args
        .machine
        .unwrap_or_else(|| doc.effective_machine_id().to_string());
    let machine =
        resolve_machine_definition_cli_override_in(&machine_id, None, args.config_dir.as_deref())?;
    let synced_count = machine.tools.len();
    let mut qctx = QueryContext::empty();
    if let Some(dir) = args.project.parent() {
        qctx = qctx.with_project_dir(dir);
    }
    let mut session = ProjectSession::new(doc);
    let (pruned_count, total_project_tools, invalidated_setup_ids, invalidated_op_ids) =
        match session.execute_with_context(
            ProjectCommand::SyncProjectTools {
                tools: machine.tools.clone(),
                overwrite_existing: true,
                prune_unused: args.prune_unused,
                undo_label: None,
            },
            &qctx,
        )? {
            CommandOutcome::ProjectToolsSynced {
                pruned_ids,
                tool_count,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (
                pruned_ids.len(),
                tool_count,
                invalidated_setup_ids,
                invalidated_op_ids,
            ),
            _ => return Err("unexpected command outcome for SyncProjectTools".into()),
        };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            machine_id: String,
            synced_count: usize,
            pruned_count: usize,
            total_project_tools: usize,
            output_path: String,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_setup_ids: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_op_ids: Vec<String>,
        }
        print_json(&Resp {
            machine_id: machine.id,
            synced_count,
            pruned_count,
            total_project_tools,
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
        })?;
    } else {
        crate::cli_println!(
            "Synced {synced_count} tool(s) from machine '{}' (pruned: {pruned_count}, total: {total_project_tools}) -> {}",
            machine.id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
