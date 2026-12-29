//! Additional operation authoring CLI subcommands (`op set-tabs` and `op materialize-preset`)
//! routed directly through [`ProjectCommand::SetOperationHoldingTabs`] and
//! [`ProjectCommand::MaterializeOperationDerivedPreset`].

use std::path::PathBuf;

use chip_cam::{ManualTabAnchor, StrategyParams, TabPlacementMode};
use chip_machines::resolve_machine_definition_in;
use chip_math::{EvalContext, ParamLength};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use clap::Args;
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            find_op_indices, load_json_arg, parse_param_length_deferred, print_json,
            save_project_to_dest,
        },
        tools::load_cli_global_tool_catalog,
    },
    io::CliExitCode,
};

#[derive(Debug, Args)]
pub struct OpSetTabsArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target `contour-2d` operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Enable or disable holding tabs (`true` or `false`).
    #[arg(long, action = clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Tab placement mode (`auto` or `manual`).
    #[arg(long)]
    pub placement: Option<String>,
    /// Automatic holding tab count per contour (implies `--placement auto`, `by_spacing = false`).
    #[arg(long)]
    pub count: Option<u32>,
    /// Automatic target spacing between holding tabs (`mm` or expression; implies `--placement auto`, `by_spacing = true`).
    #[arg(long)]
    pub spacing: Option<String>,
    /// Manual holding-tab anchors JSON array (`Vec<ManualTabAnchor>`, inline or `@file.json`).
    #[arg(long)]
    pub manual_anchors_json: Option<String>,
    /// Clear all manual holding-tab anchors (`[]`).
    #[arg(long, conflicts_with = "manual_anchors_json")]
    pub clear_anchors: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpMaterializePresetArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional explicit spindle RPM ceiling (defaults to the project machine's `spindle_max_rpm` when configured).
    #[arg(long)]
    pub max_spindle_rpm: Option<f64>,
    /// Override user configuration root directory for global tool/machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[inline(never)]
pub fn run_op_set_tabs(args: OpSetTabsArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);

    let existing_placement = match proj.setups[si].operations[oi].resolved_strategy() {
        StrategyParams::Contour2D(p) => Some(p.tabs.placement.clone()),
        _ => None,
    };

    let placement = if args.placement.is_some() || args.count.is_some() || args.spacing.is_some() {
        let mode = args
            .placement
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase().replace('_', "-"));
        match mode.as_deref() {
            Some("manual") => {
                if args.count.is_some() || args.spacing.is_some() {
                    return Err(
                        "--count and --spacing cannot be combined with --placement manual".into(),
                    );
                }
                Some(TabPlacementMode::Manual)
            }
            Some("auto" | "automatic") | None => {
                let (mut count, mut by_spacing, mut target_spacing) = match existing_placement {
                    Some(TabPlacementMode::Automatic {
                        count,
                        by_spacing,
                        target_spacing,
                    }) => (count, by_spacing, target_spacing),
                    _ => (4, false, ParamLength::from_mm(50.0)),
                };
                if let Some(c) = args.count {
                    count = c;
                    by_spacing = false;
                }
                if let Some(ref sp) = args.spacing {
                    target_spacing = parse_param_length_deferred(sp, &ctx)?;
                    by_spacing = true;
                }
                Some(TabPlacementMode::Automatic {
                    count,
                    by_spacing,
                    target_spacing,
                })
            }
            Some(other) => {
                return Err(
                    format!("invalid --placement '{other}'; expected 'auto' or 'manual'").into(),
                );
            }
        }
    } else {
        None
    };

    let manual_anchors = if args.clear_anchors {
        Some(Vec::new())
    } else if let Some(ref raw) = args.manual_anchors_json {
        let val = load_json_arg(raw)?;
        Some(serde_json::from_value::<Vec<ManualTabAnchor>>(val)?)
    } else {
        None
    };

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationHoldingTabsUpdated {
        op_id,
        tab_count,
        changed,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::SetOperationHoldingTabs {
        setup_idx: si,
        op_idx: oi,
        enabled: args.enabled,
        placement,
        manual_anchors,
        undo_label: Some("CLI Set Operation Holding Tabs".to_string()),
    })?
    else {
        return Err("unexpected command outcome for SetOperationHoldingTabs".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            tab_count: usize,
            changed: bool,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id,
            op_id,
            tab_count,
            changed,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated holding tabs on operation '{}' in setup '{}' (tab_count={tab_count}, changed={changed}) -> {}",
            op_id,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_materialize_preset(
    args: OpMaterializePresetArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let proj_dir = args.project.parent();

    let tool_fallback = proj.setups[si].operations[oi]
        .tool_id
        .as_ref()
        .and_then(|tid| {
            if proj.tool(tid).is_some() {
                None
            } else {
                let catalog = load_cli_global_tool_catalog(
                    args.config_dir.as_deref(),
                    Some(proj.effective_machine_id()),
                    proj_dir,
                );
                catalog.library.tools.into_iter().find(|t| &t.id == tid)
            }
        });

    let max_spindle_rpm = match args.max_spindle_rpm {
        Some(rpm) => Some(rpm),
        None => resolve_machine_definition_in(
            proj.effective_machine_id(),
            proj_dir,
            args.config_dir.as_deref(),
        )
        .ok()
        .map(|m| m.spindle.max_rpm),
    };

    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationDerivedPresetMaterialized {
        op_id,
        tool_id,
        preset_id,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::MaterializeOperationDerivedPreset {
        setup_idx: si,
        op_idx: oi,
        tool_fallback,
        max_spindle_rpm,
    })?
    else {
        return Err("unexpected command outcome for MaterializeOperationDerivedPreset".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            tool_id: String,
            preset_id: String,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id,
            op_id,
            tool_id: tool_id.0,
            preset_id,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Materialized derived preset '{}' on tool '{}' for operation '{}' -> {}",
            preset_id,
            tool_id.0,
            op_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
