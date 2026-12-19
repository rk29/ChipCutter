//! `chipcutter op` — CAM operation authoring (`list`, `inspect`, `add`, `edit`, `select`,
//! `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`).

use std::path::PathBuf;

use chip_cam::{
    LinkingParams, MachiningBoundaryMode, Operation, OperationHeights, OperationKind,
    OperationRotaryMode, PassesParams, PocketStrategyKind, RestMachiningMode, StrategyParams,
    TabPlacementMode, TabProfileKind, ToolContainmentMode,
};
use chip_math::{EvalContext, ParamLength};
use chip_project::{
    ProjectDocument, create_adaptive_2d_operation_in_setup, create_default_operation_in_setup,
    delete_operation_in_setup, duplicate_operation_in_setup, invalidate_changed_rest_dependents,
    mark_ops_dirty_with_rest, move_operation_to_slot, snapshot_rest_upstream_ids,
};
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, PresetMatchQuality, Tool, WorkpieceMaterialProfile,
    is_auto_material_preset_id, match_best_preset_with_quality,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            GeometrySelectionQuery, build_geometry_selections, dest_index_to_slot, find_op_indices,
            find_setup_index, load_json_arg, merge_json_value, parse_height_spec,
            parse_param_length_deferred, print_json, save_project_to_dest, split_csv,
        },
        load_project_or_chipz, load_project_part_cads,
        reach::find_tool_by_filter,
        tools::{find_tool_in_global_catalog, load_cli_global_tool_catalog},
    },
    io::CliExitCode,
};

#[derive(Debug, Subcommand)]
pub enum OpCommands {
    /// List operations in a project (optionally filtered to one Setup).
    List(Box<OpListArgs>),
    /// Inspect full operation details, selections, heights, passes, and strategy parameters.
    Inspect(Box<OpInspectArgs>),
    /// Add a new CAM operation of any of the 18 strategies (plus `adaptive-2d`) to a Setup.
    Add(Box<OpAddArgs>),
    /// Edit an existing operation's tool, preset, heights, passes, strategy params, rest, or feed-opt (propagating Rest DAG dirty flags).
    #[command(alias = "set", alias = "set-tool")]
    Edit(Box<OpEditArgs>),
    /// Bind 3D B-Rep faces/edges/holes or 2D sketch regions/entities/layers to an operation.
    Select(Box<OpSelectArgs>),
    /// Suppress an operation so it is excluded from generation/simulation/posting.
    Suppress(Box<OpSuppressArgs>),
    /// Unsuppress a suppressed operation.
    Unsuppress(Box<OpSuppressArgs>),
    /// Duplicate an operation immediately below it (propagating Rest DAG dirty flags).
    Duplicate(Box<OpDuplicateArgs>),
    /// Remove an operation from its Setup (propagating Rest DAG dirty flags).
    Remove(Box<OpRemoveArgs>),
    /// Reorder an operation to a destination 0-based index within its Setup (propagating Rest DAG dirty flags).
    Reorder(Box<OpReorderArgs>),
}

#[derive(Debug, Args)]
pub struct OpListArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Optional Setup filter (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpInspectArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

/// Shared ergonomic cutting/height/boundary/tabs/rest/feed-opt/JSON flags for `op add` and `op edit`.
#[derive(Debug, Args)]
pub struct OpParamFlags {
    /// Optional preset ID override on the assigned tool (`auto` / `__auto_material__` selects dynamic physics-derived feeds/speeds; `none` clears).
    #[arg(long)]
    pub preset: Option<String>,
    /// Clearance Z height spec (e.g. `setup_clearance`, `stock_top+10`).
    #[arg(long)]
    pub clearance: Option<String>,
    /// Retract Z height spec (e.g. `setup_retract`, `stock_top+5`).
    #[arg(long)]
    pub retract: Option<String>,
    /// Feed Z height spec (e.g. `operation_top+2`).
    #[arg(long)]
    pub feed_height: Option<String>,
    /// Top Z height spec (e.g. `from_selection`, `stock_top`, `model_top+0.5`).
    #[arg(long)]
    pub top: Option<String>,
    /// Bottom Z height spec (e.g. `from_selection`, `model_bottom`, `stock_top-5`).
    #[arg(long)]
    pub bottom: Option<String>,
    /// Partial or full `OperationHeights` JSON patch (inline or `@file.json`).
    #[arg(long)]
    pub heights_json: Option<String>,
    /// Maximum axial stepdown (`mm` or expression, e.g. `2.5` or `tool_d * 0.5`).
    #[arg(long)]
    pub stepdown: Option<String>,
    /// Enable/disable multi-depth stepping (`true` or `false`).
    #[arg(long)]
    pub multiple_depths: Option<bool>,
    /// Strategy radial stepover / optimal load (`mm` or expression).
    #[arg(long)]
    pub stepover: Option<String>,
    /// Radial stock to leave (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub stock_radial: Option<String>,
    /// Axial stock to leave (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub stock_axial: Option<String>,
    /// Override spindle speed (`RPM`).
    #[arg(long)]
    pub rpm: Option<f64>,
    /// Override cutting feedrate (`mm/min`).
    #[arg(long)]
    pub feed: Option<f64>,
    /// Override plunge feedrate (`mm/min`).
    #[arg(long)]
    pub plunge_feed: Option<f64>,
    /// 3D / Facing machining boundary mode (`stock`, `model-box`, `silhouette`, `selected`).
    #[arg(long)]
    pub boundary_mode: Option<String>,
    /// Tool containment relative to boundary (`center`, `inside`, `outside`).
    #[arg(long)]
    pub tool_containment: Option<String>,
    /// Boundary radial offset (`mm` or expression).
    #[arg(long, allow_hyphen_values = true)]
    pub boundary_offset: Option<String>,
    /// Automatic holding tab count (`> 0` enables holding tabs on `contour_2d`; `0` disables).
    #[arg(long)]
    pub tabs_count: Option<u32>,
    /// Holding tab width (`mm` or expression).
    #[arg(long)]
    pub tabs_width: Option<String>,
    /// Holding tab height (`mm` or expression).
    #[arg(long)]
    pub tabs_height: Option<String>,
    /// Holding tab cross-section shape (`triangular` or `rectangular`).
    #[arg(long)]
    pub tabs_shape: Option<String>,
    /// Enable/disable shared holding tabs bridging closely spaced adjacent contours on `contour_2d` (`true` or `false`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub shared_tabs: Option<bool>,
    /// Maximum wall-to-wall gap for shared holding tab bridges on `contour_2d` (`mm` or expression).
    #[arg(long)]
    pub shared_tab_max_gap: Option<String>,
    /// 2.5D Rest machining mode (`disabled`, `prev-tool`, `preceding`).
    #[arg(long)]
    pub rest_mode: Option<String>,
    /// Previous cutter diameter for `--rest-mode prev-tool` (`mm` or expression).
    #[arg(long)]
    pub rest_prev_dia: Option<String>,
    /// Previous stock-to-leave for `--rest-mode prev-tool` (`mm` or expression).
    #[arg(long)]
    pub rest_prev_stock: Option<String>,
    /// Comma-separated upstream op IDs for `--rest-mode preceding` (empty = all preceding ops).
    #[arg(long)]
    pub rest_sources: Option<String>,
    /// Enable/disable engagement-aware feedrate optimization (`true` or `false`).
    #[arg(long)]
    pub feed_opt: Option<bool>,
    /// Minimum corner slowdown feed fraction (`0.15..=1.0`).
    #[arg(long)]
    pub feed_opt_min_frac: Option<f64>,
    /// Enable/disable constant-chipload chip-thinning boost inside feed optimization.
    #[arg(long)]
    pub feed_opt_chip_thinning: Option<bool>,
    /// Operation-level rotary mode (`none`, `indexed`, `wrap`).
    #[arg(long)]
    pub rotary_mode: Option<String>,
    /// Indexed 3+1 rotary angle (`deg`) or wrap angular offset (`deg`).
    #[arg(long, allow_hyphen_values = true)]
    pub rotary_angle: Option<f64>,
    /// Cylindrical wrap radius (`mm` or expression) for `--rotary-mode wrap`.
    #[arg(long)]
    pub wrap_radius: Option<String>,
    /// Partial or full strategy parameter JSON patch merged into `Operation.strategy` (inline or `@file.json`).
    #[arg(long)]
    pub params_json: Option<String>,
    /// Partial or full `PassesParams` JSON patch (inline or `@file.json`).
    #[arg(long)]
    pub passes_json: Option<String>,
    /// Partial or full `LinkingParams` JSON patch (inline or `@file.json`).
    #[arg(long)]
    pub linking_json: Option<String>,
}

#[derive(Debug, Args)]
pub struct OpAddArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target Setup (0-based index, ID, or name; defaults to Setup 0).
    #[arg(long)]
    pub setup: Option<String>,
    /// Operation strategy kind (all 18 strategies + `adaptive-2d`: `facing`, `contour-2d`, `pocket-2d`, `adaptive-2d`, `drill-bore`, `chamfer-trace`, `vcarve`, `waterline-3d`, `adaptive-3d`, `parallel-3d`, `scallop-3d`, `pencil-3d`, `deburr-3d`, `rotary-2linear`, `rotary-4axis-sim`, `thread-mill`, `slot-undercut`, `dovetail`, `undercut-3d`).
    #[arg(long)]
    pub strategy: String,
    /// Optional cutting tool ID, number (`T1` / `1`), or name from project or unified global tool library (auto-selects first compatible tool if omitted).
    #[arg(long)]
    pub tool: Option<String>,
    /// Override user configuration root directory for global tool/machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional explicit operation ID.
    #[arg(long)]
    pub id: Option<String>,
    /// Optional operation display name.
    #[arg(long)]
    pub name: Option<String>,
    #[command(flatten)]
    pub params: OpParamFlags,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpEditArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator (0-based index, ID, or name).
    #[arg(long)]
    pub setup: Option<String>,
    /// Rename operation.
    #[arg(long)]
    pub name: Option<String>,
    /// Change assigned cutting tool (ID, number `T1`/`1`, or name from project or unified global tool library).
    #[arg(long)]
    pub tool: Option<String>,
    /// Override user configuration root directory for global tool/machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Clear all per-operation feed/speed overrides so preset values are inherited.
    #[arg(long)]
    pub clear_overrides: bool,
    #[command(flatten)]
    pub params: OpParamFlags,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpSelectArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator.
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional target part model ID for 3D CAD face/edge/hole selection (defaults to the primary part model).
    #[arg(long)]
    pub model: Option<String>,
    /// Comma-separated 3D planar face IDs (e.g. `0,3`).
    #[arg(long)]
    pub faces: Option<String>,
    /// Comma-separated 3D edge loop IDs (e.g. `12,13`).
    #[arg(long)]
    pub edges: Option<String>,
    /// Comma-separated 3D cylindrical hole face IDs (e.g. `4,5`).
    #[arg(long)]
    pub holes: Option<String>,
    /// Comma-separated sketch specs (`<sk>`, `<sk>:<sublayer>`, `<sk>/region/<id>`, `<sk>/entity/<id>`, `<sk>/<id>`).
    #[arg(long)]
    pub sketches: Option<String>,
    /// Select outer 2D XY perimeter silhouettes of all included 3D parts (pass bare flag or `all`, or comma-separated part selectors `<model_id>[:<body_idx>][#<instance_id>]`).
    #[arg(long, num_args = 0..=1, default_missing_value = "all")]
    pub part_outer_silhouettes: Option<String>,
    /// Reverse direction on newly added contour/sketch curve selections.
    #[arg(long)]
    pub reverse: bool,
    /// Flip offset side on newly added contour/sketch curve selections.
    #[arg(long)]
    pub side_flip: bool,
    /// Clear existing selections before adding new ones.
    #[arg(long)]
    pub clear: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpSuppressArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator.
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpDuplicateArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator.
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional display name for the duplicated operation.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpRemoveArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator.
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct OpReorderArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target operation (ID, name, or 0-based index).
    #[arg(long)]
    pub op: String,
    /// Optional Setup disambiguator.
    #[arg(long)]
    pub setup: Option<String>,
    /// Destination 0-based index within the Setup.
    #[arg(long)]
    pub to: usize,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

enum ParsedStrategyKind {
    Kind(OperationKind),
    Adaptive2D,
}

fn parse_strategy_kind(raw: &str) -> Result<ParsedStrategyKind, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "facing" | "face" => Ok(ParsedStrategyKind::Kind(OperationKind::Facing)),
        "contour_2d" | "contour2d" | "contour" | "profile" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Contour2D))
        }
        "pocket_2d" | "pocket2d" | "pocket" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Pocket2D))
        }
        "adaptive_2d" | "adaptive2d" => Ok(ParsedStrategyKind::Adaptive2D),
        "drill_bore" | "drill" | "bore" | "helical_bore" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::DrillBore))
        }
        "chamfer_trace" | "chamfer" | "trace" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::ChamferTrace))
        }
        "vcarve" | "v_carve" => Ok(ParsedStrategyKind::Kind(OperationKind::VCarve)),
        "waterline_3d" | "waterline3d" | "waterline" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Waterline3D))
        }
        "adaptive_3d" | "adaptive3d" => Ok(ParsedStrategyKind::Kind(OperationKind::Adaptive3D)),
        "parallel_3d" | "parallel3d" | "parallel" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Parallel3D))
        }
        "scallop_3d" | "scallop3d" | "scallop" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Scallop3D))
        }
        "pencil_3d" | "pencil3d" | "pencil" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Pencil3D))
        }
        "deburr_3d" | "deburr3d" | "deburr" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Deburr3D))
        }
        "rotary_2linear" | "rotary_2_linear" | "rotary2linear" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Rotary2Linear))
        }
        "rotary_4axis_sim" | "rotary_4axis" | "rotary4axissim" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Rotary4AxisSim))
        }
        "thread_mill" | "threadmill" | "thread" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::ThreadMill))
        }
        "slot_undercut" | "slot" | "t_slot" | "tslot" | "keyway" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::SlotUndercut))
        }
        "dovetail" => Ok(ParsedStrategyKind::Kind(OperationKind::Dovetail)),
        "undercut_3d" | "undercut3d" | "lollipop" => {
            Ok(ParsedStrategyKind::Kind(OperationKind::Undercut3D))
        }
        other => Err(format!(
            "unknown strategy '{other}'; expected one of: facing, contour-2d, pocket-2d, adaptive-2d, drill-bore, chamfer-trace, vcarve, waterline-3d, adaptive-3d, parallel-3d, scallop-3d, pencil-3d, deburr-3d, rotary-2linear, rotary-4axis-sim, thread-mill, slot-undercut, dovetail, undercut-3d"
        )),
    }
}

fn apply_stepover_to_strategy(strategy: &mut StrategyParams, val: ParamLength) {
    match strategy {
        StrategyParams::Facing(p) => p.stepover = val,
        StrategyParams::Contour2D(p) => p.roughing_stepover = val,
        StrategyParams::Pocket2D(p) => match &mut p.strategy {
            PocketStrategyKind::Adaptive(a) => a.optimal_load = val,
            _ => p.stepover = val,
        },
        StrategyParams::Adaptive3D(p) => p.adaptive.optimal_load = val,
        StrategyParams::Parallel3D(p) => p.stepover = val,
        StrategyParams::Scallop3D(p) => p.max_stepover = val,
        StrategyParams::Pencil3D(p) => p.offset_stepover = val,
        StrategyParams::Rotary2Linear(p) => p.stepover = val,
        StrategyParams::Rotary4AxisSim(p) => p.stepover = val,
        StrategyParams::SlotUndercut(p) => p.radial_stepover = val,
        StrategyParams::Dovetail(p) => p.radial_stepover = val,
        _ => {}
    }
}

fn initial_preset_id_for_tool(tool: &Tool, material: &WorkpieceMaterialProfile) -> String {
    match match_best_preset_with_quality(tool, material) {
        Some(best) if best.quality != PresetMatchQuality::Mismatch => best.preset.id.clone(),
        _ => AUTO_MATERIAL_PRESET_ID.to_string(),
    }
}

fn apply_op_param_flags(
    op: &mut Operation,
    flags: &OpParamFlags,
    ctx: &EvalContext,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(ref pid) = flags.preset {
        let trimmed = pid.trim();
        op.preset_id = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            None
        } else if trimmed.eq_ignore_ascii_case("auto")
            || trimmed.eq_ignore_ascii_case(AUTO_MATERIAL_PRESET_ID)
        {
            Some(AUTO_MATERIAL_PRESET_ID.to_string())
        } else {
            Some(trimmed.to_string())
        };
    }

    // Heights JSON patch first, then explicit CLI height flags take precedence
    if let Some(ref hj) = flags.heights_json {
        let patch = load_json_arg(hj)?;
        let mut cur = serde_json::to_value(&op.heights)?;
        merge_json_value(&mut cur, patch);
        op.heights = serde_json::from_value::<OperationHeights>(cur)?;
    }
    if let Some(ref s) = flags.clearance {
        op.heights.clearance = parse_height_spec(s, ctx)?;
    }
    if let Some(ref s) = flags.retract {
        op.heights.retract = parse_height_spec(s, ctx)?;
    }
    if let Some(ref s) = flags.feed_height {
        op.heights.feed = parse_height_spec(s, ctx)?;
    }
    if let Some(ref s) = flags.top {
        op.heights.top = parse_height_spec(s, ctx)?;
    }
    if let Some(ref s) = flags.bottom {
        op.heights.bottom = parse_height_spec(s, ctx)?;
    }

    // Passes JSON patch + ergonomic flags
    if let Some(ref pj) = flags.passes_json {
        let patch = load_json_arg(pj)?;
        let mut cur = serde_json::to_value(&op.passes)?;
        merge_json_value(&mut cur, patch);
        op.passes = serde_json::from_value::<PassesParams>(cur)?;
    }
    if let Some(ref sd) = flags.stepdown {
        op.passes.max_stepdown = parse_param_length_deferred(sd, ctx)?;
    }
    if let Some(md) = flags.multiple_depths {
        op.passes.multiple_depths = md;
    }
    if let Some(ref sr) = flags.stock_radial {
        op.passes.stock_to_leave_radial = parse_param_length_deferred(sr, ctx)?;
    }
    if let Some(ref sa) = flags.stock_axial {
        op.passes.stock_to_leave_axial = parse_param_length_deferred(sa, ctx)?;
    }

    // Linking JSON patch
    if let Some(ref lj) = flags.linking_json {
        let patch = load_json_arg(lj)?;
        let mut cur = serde_json::to_value(&op.linking)?;
        merge_json_value(&mut cur, patch);
        op.linking = serde_json::from_value::<LinkingParams>(cur)?;
    }

    // Feed/speed overrides
    if let Some(rpm) = flags.rpm {
        if !rpm.is_finite() || rpm <= 0.0 {
            return Err("invalid --rpm: must be finite and > 0".into());
        }
        op.feed_overrides.spindle_rpm = Some(rpm);
    }
    if let Some(vf) = flags.feed {
        if !vf.is_finite() || vf <= 0.0 {
            return Err("invalid --feed: must be finite and > 0".into());
        }
        op.feed_overrides.cutting_feed_mm_min = Some(vf);
    }
    if let Some(pf) = flags.plunge_feed {
        if !pf.is_finite() || pf <= 0.0 {
            return Err("invalid --plunge-feed: must be finite and > 0".into());
        }
        op.feed_overrides.plunge_feed_mm_min = Some(pf);
    }

    // Rest machining
    if let Some(ref rm) = flags.rest_mode {
        match rm.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "disabled" | "off" | "none" => {
                op.passes.rest_machining.mode = RestMachiningMode::Disabled;
            }
            "prev-tool" | "from-previous-tool" => {
                let prev_tool_diameter = match &flags.rest_prev_dia {
                    Some(s) => parse_param_length_deferred(s, ctx)?,
                    None => ParamLength::from_mm(12.0),
                };
                let prev_stock_to_leave = match &flags.rest_prev_stock {
                    Some(s) => parse_param_length_deferred(s, ctx)?,
                    None => ParamLength::from_mm(0.0),
                };
                op.passes.rest_machining.mode = RestMachiningMode::FromPreviousTool {
                    prev_tool_diameter,
                    prev_stock_to_leave,
                };
            }
            "preceding" | "from-preceding-operations" => {
                let source_op_ids = flags
                    .rest_sources
                    .as_deref()
                    .map(split_csv)
                    .unwrap_or_default();
                op.passes.rest_machining.mode =
                    RestMachiningMode::FromPrecedingOperations { source_op_ids };
            }
            other => {
                return Err(format!(
                    "invalid --rest-mode '{other}'; expected disabled, prev-tool, or preceding"
                )
                .into());
            }
        }
    } else if flags.rest_prev_dia.is_some() || flags.rest_prev_stock.is_some() {
        if let RestMachiningMode::FromPreviousTool {
            prev_tool_diameter,
            prev_stock_to_leave,
        } = &mut op.passes.rest_machining.mode
        {
            if let Some(ref s) = flags.rest_prev_dia {
                *prev_tool_diameter = parse_param_length_deferred(s, ctx)?;
            }
            if let Some(ref s) = flags.rest_prev_stock {
                *prev_stock_to_leave = parse_param_length_deferred(s, ctx)?;
            }
        }
    } else if let Some(ref src) = flags.rest_sources
        && let RestMachiningMode::FromPrecedingOperations { source_op_ids } =
            &mut op.passes.rest_machining.mode
    {
        *source_op_ids = split_csv(src);
    }

    // Feed optimization
    if let Some(fo) = flags.feed_opt {
        op.passes.feed_optimization.enabled = fo;
    }
    if let Some(frac) = flags.feed_opt_min_frac {
        if !frac.is_finite() || !(0.05..=1.0).contains(&frac) {
            return Err("invalid --feed-opt-min-frac: expected value in 0.05..=1.0".into());
        }
        op.passes.feed_optimization.min_feed_fraction = frac;
        op.passes.feed_optimization.enabled = true;
    }
    if let Some(ct) = flags.feed_opt_chip_thinning {
        op.passes.feed_optimization.chip_thinning_boost = ct;
        if ct {
            op.passes.feed_optimization.enabled = true;
        }
    }

    // Operation-level rotary
    if let Some(ref rmode) = flags.rotary_mode {
        match rmode.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "none" | "disabled" | "off" => op.rotary = OperationRotaryMode::None,
            "indexed" | "3+1" | "indexed-3plus1" => {
                op.rotary = OperationRotaryMode::Indexed3Plus1 {
                    angle_deg: flags.rotary_angle.unwrap_or(0.0),
                };
            }
            "wrap" | "wrap-cylinder" => {
                let wrap_radius = match &flags.wrap_radius {
                    Some(s) => parse_param_length_deferred(s, ctx)?,
                    None => ParamLength {
                        expr: Some("rotary_radius".to_string()),
                        value_mm: 20.0,
                    },
                };
                op.rotary = OperationRotaryMode::WrapCylinder {
                    wrap_radius,
                    axial_offset: ParamLength::from_mm(0.0),
                    angle_offset_deg: flags.rotary_angle.unwrap_or(0.0),
                };
            }
            other => {
                return Err(format!(
                    "invalid --rotary-mode '{other}'; expected none, indexed, or wrap"
                )
                .into());
            }
        }
    } else if let Some(ang) = flags.rotary_angle {
        match &mut op.rotary {
            OperationRotaryMode::Indexed3Plus1 { angle_deg } => *angle_deg = ang,
            OperationRotaryMode::WrapCylinder {
                angle_offset_deg, ..
            } => *angle_offset_deg = ang,
            OperationRotaryMode::None => {
                op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: ang };
            }
        }
    }

    // Ensure strategy matches op.kind before patching
    let mut strat = op
        .strategy
        .take()
        .unwrap_or_else(|| StrategyParams::default_for_kind(op.kind));
    strat.ensure_matches_kind(op.kind);

    // Apply `--params-json` (deep merge into StrategyParams JSON object, preserving `strategy_kind` tag!)
    if let Some(ref pj) = flags.params_json {
        let patch = load_json_arg(pj)?;
        let mut cur = serde_json::to_value(&strat)?;
        merge_json_value(&mut cur, patch);
        strat = serde_json::from_value::<StrategyParams>(cur)?;
        strat.ensure_matches_kind(op.kind);
    }

    // Ergonomic strategy flags
    if let Some(ref so) = flags.stepover {
        let val = parse_param_length_deferred(so, ctx)?;
        apply_stepover_to_strategy(&mut strat, val);
    }

    if (flags.boundary_mode.is_some()
        || flags.tool_containment.is_some()
        || flags.boundary_offset.is_some())
        && let Some(b) = strat.machining_boundary_mut()
    {
        if let Some(ref bm) = flags.boundary_mode {
            b.boundary_mode = match bm.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                "stock" | "stock-box" => MachiningBoundaryMode::StockBox,
                "model-box" | "model-bounding-box" => MachiningBoundaryMode::ModelBoundingBox,
                "silhouette" | "model-silhouette" => MachiningBoundaryMode::ModelSilhouette,
                "selected" | "selected-regions" => MachiningBoundaryMode::SelectedRegions,
                other => {
                    return Err(format!(
                        "invalid --boundary-mode '{other}'; expected stock, model-box, silhouette, or selected"
                    )
                    .into());
                }
            };
        }
        if let Some(ref tc) = flags.tool_containment {
            b.tool_containment = match tc.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                "center" | "tool-center-on-boundary" => ToolContainmentMode::ToolCenterOnBoundary,
                "inside" | "tool-inside-boundary" => ToolContainmentMode::ToolInsideBoundary,
                "outside" | "tool-outside-boundary" => ToolContainmentMode::ToolOutsideBoundary,
                other => {
                    return Err(format!(
                        "invalid --tool-containment '{other}'; expected center, inside, or outside"
                    )
                    .into());
                }
            };
        }
        if let Some(ref bo) = flags.boundary_offset {
            b.boundary_offset = parse_param_length_deferred(bo, ctx)?;
        }
    }

    if (flags.tabs_count.is_some()
        || flags.tabs_width.is_some()
        || flags.tabs_height.is_some()
        || flags.tabs_shape.is_some()
        || flags.shared_tabs.is_some()
        || flags.shared_tab_max_gap.is_some())
        && let StrategyParams::Contour2D(c) = &mut strat
    {
        if let Some(cnt) = flags.tabs_count {
            if cnt == 0 {
                c.tabs.enabled = false;
            } else {
                c.tabs.enabled = true;
                c.tabs.placement = TabPlacementMode::Automatic {
                    count: cnt,
                    by_spacing: false,
                    target_spacing: ParamLength::from_mm(60.0),
                };
            }
        }
        if let Some(ref w) = flags.tabs_width {
            c.tabs.width = parse_param_length_deferred(w, ctx)?;
            c.tabs.enabled = true;
        }
        if let Some(ref h) = flags.tabs_height {
            c.tabs.height = parse_param_length_deferred(h, ctx)?;
            c.tabs.enabled = true;
        }
        if let Some(ref sh) = flags.tabs_shape {
            c.tabs.profile = match sh.trim().to_ascii_lowercase().as_str() {
                "rectangular" | "rect" => TabProfileKind::Rectangular,
                "triangular" | "tri" => TabProfileKind::Triangular {
                    ramp_angle_deg: 25.0,
                },
                other => {
                    return Err(format!(
                        "invalid --tabs-shape '{other}'; expected triangular or rectangular"
                    )
                    .into());
                }
            };
            c.tabs.enabled = true;
        }
        if let Some(st) = flags.shared_tabs {
            c.tabs.shared_tabs = st;
            if st {
                c.tabs.enabled = true;
            }
        }
        if let Some(ref gap_s) = flags.shared_tab_max_gap {
            let trimmed = gap_s.trim();
            if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("none") {
                c.tabs.shared_tab_max_gap_mm = None;
            } else {
                c.tabs.shared_tab_max_gap_mm = Some(parse_param_length_deferred(trimmed, ctx)?);
                c.tabs.shared_tabs = true;
                c.tabs.enabled = true;
            }
        }
    }

    op.strategy = Some(strat);
    Ok(())
}

#[inline(never)]
pub fn dispatch_op(cmd: OpCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        OpCommands::List(args) => run_op_list(*args),
        OpCommands::Inspect(args) => run_op_inspect(*args),
        OpCommands::Add(args) => run_op_add(*args),
        OpCommands::Edit(args) => run_op_edit(*args),
        OpCommands::Select(args) => run_op_select(*args),
        OpCommands::Suppress(args) => run_op_set_suppressed(*args, true),
        OpCommands::Unsuppress(args) => run_op_set_suppressed(*args, false),
        OpCommands::Duplicate(args) => run_op_duplicate(*args),
        OpCommands::Remove(args) => run_op_remove(*args),
        OpCommands::Reorder(args) => run_op_reorder(*args),
    }
}

#[inline(never)]
pub fn run_op_list(args: OpListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;
    let setup_indices: Vec<usize> = if let Some(ref sf) = args.setup {
        vec![find_setup_index(proj, Some(sf))?]
    } else {
        (0..proj.setups.len()).collect()
    };

    #[derive(Serialize)]
    struct Row {
        setup_index: usize,
        setup_id: String,
        op_index: usize,
        id: String,
        name: String,
        kind: OperationKind,
        adaptive_2d: bool,
        suppressed: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        preset_id: Option<String>,
        selection_count: usize,
        has_rest: bool,
        shared_keepout_count: usize,
    }

    let mut rows = Vec::new();
    for si in setup_indices {
        let s = &proj.setups[si];
        for (oi, op) in s.operations.iter().enumerate() {
            rows.push(Row {
                setup_index: si,
                setup_id: s.id.clone(),
                op_index: oi,
                id: op.id.clone(),
                name: op.name.clone(),
                kind: op.kind,
                adaptive_2d: op.is_adaptive_2d(),
                suppressed: op.suppressed,
                tool_id: op.tool_id.as_ref().map(|t| t.0.clone()),
                preset_id: op.preset_id.clone(),
                selection_count: op.selections.len(),
                has_rest: op.has_rest_machining(),
                shared_keepout_count: op.avoid.shared_region_ids.len(),
            });
        }
    }

    if args.json {
        print_json(&rows)?;
    } else {
        crate::cli_println!(
            "=== Operations in '{}' ({}) ===",
            proj.project_name,
            rows.len()
        );
        for r in &rows {
            let sup = if r.suppressed { " [SUPPRESSED]" } else { "" };
            crate::cli_println!(
                "  {}/#{}: [{}] {} ({}) | tool={} | {} sel(s){sup}",
                r.setup_id,
                r.op_index,
                r.id,
                r.name,
                r.kind.label(),
                r.tool_id.as_deref().unwrap_or("<none>"),
                r.selection_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_inspect(args: OpInspectArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;
    let (si, oi) = find_op_indices(proj, &args.op, args.setup.as_deref())?;
    let setup = &proj.setups[si];
    let op = &setup.operations[oi];

    if args.json {
        #[derive(Serialize)]
        struct InspectResp<'a> {
            setup_index: usize,
            setup_id: &'a str,
            op_index: usize,
            operation: &'a Operation,
        }
        print_json(&InspectResp {
            setup_index: si,
            setup_id: &setup.id,
            op_index: oi,
            operation: op,
        })?;
    } else {
        crate::cli_println!(
            "=== Operation '{}' ({}) in setup '{}' ===",
            op.id,
            op.name,
            setup.id
        );
        let preset_display = match op.preset_id.as_deref() {
            None => "<default>",
            Some(pid) if is_auto_material_preset_id(Some(pid)) => {
                "Auto (Derived from Project Material)"
            }
            Some(pid) => pid,
        };
        crate::cli_println!(
            "Kind: {} | Suppressed: {} | Tool: {} | Preset: {}",
            op.kind.label(),
            op.suppressed,
            op.tool_id.as_ref().map_or("<none>", |t| t.0.as_str()),
            preset_display
        );
        crate::cli_println!(
            "Selections ({}): {}",
            op.selections.len(),
            op.selections
                .iter()
                .map(|s| s.short_label())
                .collect::<Vec<_>>()
                .join(", ")
        );
        crate::cli_println!(
            "Passes: multi_depth={}, max_stepdown={:.3} mm, stock_radial={:.3} mm, stock_axial={:.3} mm, rest={}",
            op.passes.multiple_depths,
            op.passes.max_stepdown.value_mm,
            op.passes.stock_to_leave_radial.value_mm,
            op.passes.stock_to_leave_axial.value_mm,
            op.has_rest_machining()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_add(args: OpAddArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let si = find_setup_index(&proj, args.setup.as_deref())?;
    let parsed_kind = parse_strategy_kind(&args.strategy)?;
    let catalog = load_cli_global_tool_catalog(
        args.config_dir.as_deref(),
        Some(proj.effective_machine_id()),
        args.project.parent(),
    );

    let op_idx = match parsed_kind {
        ParsedStrategyKind::Kind(kind) => {
            create_default_operation_in_setup(&mut proj, &catalog.library, si, kind)
                .ok_or("failed to create operation")?
        }
        ParsedStrategyKind::Adaptive2D => {
            create_adaptive_2d_operation_in_setup(&mut proj, &catalog.library, si)
                .ok_or("failed to create 2D adaptive operation")?
        }
    };

    if let Some(ref explicit_id) = args.id {
        if explicit_id.trim().is_empty() {
            return Err("--id must not be empty".into());
        }
        if proj.setups[si]
            .operations
            .iter()
            .enumerate()
            .any(|(i, o)| i != op_idx && o.id == *explicit_id)
        {
            return Err(format!("operation ID '{explicit_id}' already exists in setup").into());
        }
        proj.setups[si].operations[op_idx].id = explicit_id.clone();
    }
    if let Some(ref name) = args.name {
        proj.setups[si].operations[op_idx].name = name.clone();
    }

    if let Some(ref tool_filter) = args.tool {
        let found = find_tool_by_filter(&proj.tools, tool_filter)
            .cloned()
            .or_else(|| find_tool_in_global_catalog(&catalog, tool_filter).cloned())
            .ok_or_else(|| {
                format!("tool '{tool_filter}' not found in project or global tool library")
            })?;
        let op_kind = proj.setups[si].operations[op_idx].kind;
        if !op_kind.is_compatible_with_tool(&found) {
            return Err(format!(
                "tool '{}' ({}) is incompatible with operation kind '{}'",
                found.id.0,
                found.geometry.kind_label(),
                op_kind.label()
            )
            .into());
        }
        let mat = proj.effective_workpiece_material();
        proj.ensure_tool_embedded(&found);
        let op = &mut proj.setups[si].operations[op_idx];
        op.tool_id = Some(found.id.clone());
        op.preset_id = Some(initial_preset_id_for_tool(&found, &mat));
    }

    let ctx = EvalContext::new(proj.display_units);
    apply_op_param_flags(&mut proj.setups[si].operations[op_idx], &args.params, &ctx)?;
    mark_ops_dirty_with_rest(&mut proj.setups[si], &[op_idx]);

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();
    let op = &proj.setups[si].operations[op_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp<'a> {
            setup_id: &'a str,
            op_index: usize,
            output_path: String,
            operation: &'a Operation,
        }
        print_json(&Resp {
            setup_id: &setup_id,
            op_index: op_idx,
            output_path: dest.display().to_string(),
            operation: op,
        })?;
    } else {
        crate::cli_println!(
            "Added operation '{}' ({}, {}) to setup '{}' -> {}",
            op.id,
            op.name,
            op.kind.label(),
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_edit(args: OpEditArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);

    if let Some(ref name) = args.name {
        proj.setups[si].operations[oi].name = name.clone();
    }
    if let Some(ref tool_filter) = args.tool {
        let found = find_tool_by_filter(&proj.tools, tool_filter)
            .cloned()
            .or_else(|| {
                let catalog = load_cli_global_tool_catalog(
                    args.config_dir.as_deref(),
                    Some(proj.effective_machine_id()),
                    args.project.parent(),
                );
                find_tool_in_global_catalog(&catalog, tool_filter).cloned()
            })
            .ok_or_else(|| {
                format!("tool '{tool_filter}' not found in project or global tool library")
            })?;
        let op_kind = proj.setups[si].operations[oi].kind;
        if !op_kind.is_compatible_with_tool(&found) {
            return Err(format!(
                "tool '{}' ({}) is incompatible with operation kind '{}'",
                found.id.0,
                found.geometry.kind_label(),
                op_kind.label()
            )
            .into());
        }
        let mat = proj.effective_workpiece_material();
        proj.ensure_tool_embedded(&found);
        let op = &mut proj.setups[si].operations[oi];
        op.tool_id = Some(found.id.clone());
        op.preset_id = Some(initial_preset_id_for_tool(&found, &mat));
    }
    if args.clear_overrides {
        proj.setups[si].operations[oi].feed_overrides.clear_all();
    }

    apply_op_param_flags(&mut proj.setups[si].operations[oi], &args.params, &ctx)?;
    for op in &mut proj.setups[si].operations {
        op.runtime_status = chip_cam::OperationStatus::Clean;
    }
    mark_ops_dirty_with_rest(&mut proj.setups[si], &[oi]);
    let invalidated_op_ids: Vec<String> = proj.setups[si]
        .operations
        .iter()
        .filter(|o| o.runtime_status == chip_cam::OperationStatus::Dirty)
        .map(|o| o.id.clone())
        .collect();

    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let setup_id = proj.setups[si].id.clone();
    let op = &proj.setups[si].operations[oi];

    if args.json {
        #[derive(Serialize)]
        struct Resp<'a> {
            setup_id: &'a str,
            op_index: usize,
            output_path: String,
            invalidated_op_ids: Vec<String>,
            operation: &'a Operation,
        }
        print_json(&Resp {
            setup_id: &setup_id,
            op_index: oi,
            output_path: dest.display().to_string(),
            invalidated_op_ids,
            operation: op,
        })?;
    } else {
        crate::cli_println!(
            "Updated operation '{}' ({}) in setup '{}' -> {}",
            op.id,
            op.name,
            setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_select(args: OpSelectArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let (target_model_id, cad_doc): (Option<String>, chip_cad::CadDocument) =
        if let Some(ref mid) = args.model {
            let doc = part_cads
                .get(mid)
                .ok_or_else(|| format!("part model '{mid}' not found in project"))?
                .clone();
            (Some(mid.clone()), doc)
        } else if let Some(primary) = proj.primary_part_model() {
            let doc = part_cads
                .get(&primary.id)
                .cloned()
                .unwrap_or_else(chip_cad::CadDocument::empty);
            let explicit_mid = if proj.models.iter().filter(|m| m.role.is_part()).count() > 1 {
                Some(primary.id.clone())
            } else {
                None
            };
            (explicit_mid, doc)
        } else {
            (None, chip_cad::CadDocument::empty())
        };

    let mut new_items = build_geometry_selections(
        &proj,
        &cad_doc,
        &GeometrySelectionQuery {
            model_id: target_model_id.as_deref(),
            faces: args.faces.as_deref(),
            edges: args.edges.as_deref(),
            holes: args.holes.as_deref(),
            sketches: args.sketches.as_deref(),
            reverse: args.reverse,
            side_flip: args.side_flip,
        },
    )?;

    if let Some(ref raw_sil) = args.part_outer_silhouettes {
        let trimmed = raw_sil.trim();
        let part_keys =
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") || trimmed == "*" {
                Vec::new()
            } else {
                let mut keys = Vec::new();
                for tok in split_csv(trimmed) {
                    let sel = chip_project::parse_part_key_selector(&tok)?;
                    keys.push(sel.to_part_key());
                }
                keys
            };
        new_items.push(chip_cam::GeometrySelectionItem::PartOuterSilhouettes { part_keys });
    }

    {
        let op = &mut proj.setups[si].operations[oi];
        if args.clear {
            op.selections.clear();
        }
        for item in new_items {
            if !op.selections.contains(&item) {
                op.selections.push(item);
            }
        }
    }
    mark_ops_dirty_with_rest(&mut proj.setups[si], &[oi]);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    let op = &proj.setups[si].operations[oi];
    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            selection_count: usize,
            selections: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            op_id: op.id.clone(),
            selection_count: op.selections.len(),
            selections: op.selections.iter().map(|s| s.short_label()).collect(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated selections on operation '{}' ({} item(s)) -> {}",
            op.id,
            op.selections.len(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_set_suppressed(
    args: OpSuppressArgs,
    suppressed: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let before_rest = snapshot_rest_upstream_ids(&proj.setups[si]);
    proj.setups[si].operations[oi].suppressed = suppressed;
    mark_ops_dirty_with_rest(&mut proj.setups[si], &[oi]);
    invalidate_changed_rest_dependents(&mut proj.setups[si], &before_rest);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let op = &proj.setups[si].operations[oi];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            suppressed: bool,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            op_id: op.id.clone(),
            suppressed: op.suppressed,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "{} operation '{}' in setup '{}' -> {}",
            if suppressed {
                "Suppressed"
            } else {
                "Unsuppressed"
            },
            op.id,
            proj.setups[si].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_duplicate(args: OpDuplicateArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let new_oi = duplicate_operation_in_setup(&mut proj.setups[si], oi)
        .ok_or("failed to duplicate operation")?;
    if let Some(name) = args.name {
        proj.setups[si].operations[new_oi].name = name;
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let op = &proj.setups[si].operations[new_oi];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            source_index: usize,
            op_index: usize,
            id: String,
            name: String,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            source_index: oi,
            op_index: new_oi,
            id: op.id.clone(),
            name: op.name.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Duplicated operation #{oi} -> #{new_oi} '{}' ({}) in setup '{}' -> {}",
            op.id,
            op.name,
            proj.setups[si].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_remove(args: OpRemoveArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let removed_id = proj.setups[si].operations[oi].id.clone();
    let removed_name = proj.setups[si].operations[oi].name.clone();
    if !delete_operation_in_setup(&mut proj.setups[si], oi) {
        return Err("failed to remove operation".into());
    }
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            removed_id: String,
            removed_name: String,
            remaining_operations: usize,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            removed_id,
            removed_name,
            remaining_operations: proj.setups[si].operations.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed operation '{}' ({}) from setup '{}' -> {}",
            removed_id,
            removed_name,
            proj.setups[si].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_reorder(args: OpReorderArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, from_oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let len = proj.setups[si].operations.len();
    let slot = dest_index_to_slot(len, from_oi, args.to)?;
    let new_oi = move_operation_to_slot(&mut proj.setups[si], from_oi, slot).unwrap_or(from_oi);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let order: Vec<String> = proj.setups[si]
        .operations
        .iter()
        .map(|o| o.id.clone())
        .collect();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            from_index: usize,
            to_index: usize,
            operation_order: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            op_id: proj.setups[si].operations[new_oi].id.clone(),
            from_index: from_oi,
            to_index: new_oi,
            operation_order: order,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Reordered operation '{}' from #{from_oi} to #{new_oi} in setup '{}' -> {}",
            proj.setups[si].operations[new_oi].id,
            proj.setups[si].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
