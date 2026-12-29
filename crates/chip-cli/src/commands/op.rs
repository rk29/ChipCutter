//! `chipcutter op` — CAM operation authoring (`list`, `inspect`, `add`, `edit`, `select`,
//! `suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`).

use std::path::PathBuf;

use chip_cam::{
    HeightSpec, LinkingParams, MachiningBoundaryMode, Operation, OperationHeights, OperationKind,
    OperationRotaryMode, PassesParams, RestMachiningMode, StrategyParams, TabPlacementMode,
    TabProfileKind, ToolContainmentMode,
};
use chip_math::{EvalContext, ParamLength};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, SelectionEditMode,
    SelectionTarget,
};
use chip_tools::{AUTO_MATERIAL_PRESET_ID, is_auto_material_preset_id};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            GeometrySelectionQuery, build_geometry_selections, dest_index_to_slot, find_op_indices,
            find_setup_index, load_json_arg, merge_json_value, parse_param_length_deferred,
            print_json, save_project_to_dest, split_csv,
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
    /// Inspect generated toolpath geometry, Z-levels, stepover/cusp, entry modes, kinematics, and optional clearances.
    #[command(name = "inspect-toolpath")]
    InspectToolpath(Box<crate::commands::op_toolpath::OpInspectToolpathArgs>),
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
    /// Configure holding tabs (`enabled`, automatic/manual placement, and manual tab anchors) on a `contour-2d` operation.
    #[command(name = "set-tabs")]
    SetTabs(Box<crate::commands::op_extras::OpSetTabsArgs>),
    /// Materialize a physics-derived cutting preset onto an operation's tool and clear manual feed overrides.
    #[command(name = "materialize-preset")]
    MaterializePreset(Box<crate::commands::op_extras::OpMaterializePresetArgs>),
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
        op.heights.clearance = HeightSpec::parse(s, ctx)?;
    }
    if let Some(ref s) = flags.retract {
        op.heights.retract = HeightSpec::parse(s, ctx)?;
    }
    if let Some(ref s) = flags.feed_height {
        op.heights.feed = HeightSpec::parse(s, ctx)?;
    }
    if let Some(ref s) = flags.top {
        op.heights.top = HeightSpec::parse(s, ctx)?;
    }
    if let Some(ref s) = flags.bottom {
        op.heights.bottom = HeightSpec::parse(s, ctx)?;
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
        strat.set_stepover(val)?;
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
        OpCommands::InspectToolpath(args) => {
            crate::commands::op_toolpath::run_op_inspect_toolpath(*args)
        }
        OpCommands::Add(args) => run_op_add(*args),
        OpCommands::Edit(args) => run_op_edit(*args),
        OpCommands::Select(args) => run_op_select(*args),
        OpCommands::Suppress(args) => run_op_set_suppressed(*args, true),
        OpCommands::Unsuppress(args) => run_op_set_suppressed(*args, false),
        OpCommands::Duplicate(args) => run_op_duplicate(*args),
        OpCommands::Remove(args) => run_op_remove(*args),
        OpCommands::Reorder(args) => run_op_reorder(*args),
        OpCommands::SetTabs(args) => crate::commands::op_extras::run_op_set_tabs(*args),
        OpCommands::MaterializePreset(args) => {
            crate::commands::op_extras::run_op_materialize_preset(*args)
        }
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let si = find_setup_index(&proj, args.setup.as_deref())?;
    let (kind, adaptive_2d) = OperationKind::parse_with_adaptive_flag(&args.strategy)?;
    let catalog = load_cli_global_tool_catalog(
        args.config_dir.as_deref(),
        Some(proj.effective_machine_id()),
        args.project.parent(),
    );

    let resolved_tool_id = if let Some(ref tool_filter) = args.tool {
        let found = find_tool_by_filter(&proj.tools, tool_filter)
            .or_else(|| find_tool_in_global_catalog(&catalog, tool_filter))
            .ok_or_else(|| {
                format!("tool '{tool_filter}' not found in project or global tool library")
            })?;
        Some(found.id.clone())
    } else {
        None
    };

    let ctx = EvalContext::new(proj.display_units);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationAdded { op_idx, .. } =
        session.execute(ProjectCommand::AddOperation {
            setup_idx: si,
            kind,
            adaptive_2d,
            name: args.name,
            tool_library: Some(catalog.library.clone()),
            explicit_id: args.id,
            tool_id: resolved_tool_id,
        })?
    else {
        return Err("unexpected command outcome for AddOperation".into());
    };

    let mut draft = session.doc().setups[si].operations[op_idx].clone();
    apply_op_param_flags(&mut draft, &args.params, &ctx)?;
    session.execute(ProjectCommand::UpdateOperationConfig {
        setup_idx: si,
        op_idx,
        operation: Box::new(draft),
        undo_label: Some("CLI Configure Added Operation".to_string()),
        embed_tools: Vec::new(),
    })?;

    let proj = session.into_document();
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);

    let resolved_tool = if let Some(ref tool_filter) = args.tool {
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
        Some(found)
    } else {
        None
    };

    let mut session = ProjectSession::new(proj);
    let mut invalidated_op_ids: Vec<String> = Vec::new();

    if let Some(tool) = resolved_tool {
        let CommandOutcome::OperationToolAssigned {
            invalidated_op_ids: inv,
            ..
        } = session.execute(ProjectCommand::AssignOperationTool {
            setup_idx: si,
            op_idx: oi,
            tool,
            preset_id: None,
            clear_feed_overrides: args.clear_overrides,
        })?
        else {
            return Err("unexpected command outcome for AssignOperationTool".into());
        };
        for id in inv {
            if !invalidated_op_ids.contains(&id) {
                invalidated_op_ids.push(id);
            }
        }
    }

    let mut draft = session.doc().setups[si].operations[oi].clone();
    if let Some(ref name) = args.name {
        draft.name = name.clone();
    }
    if args.clear_overrides {
        draft.feed_overrides.clear_all();
    }
    apply_op_param_flags(&mut draft, &args.params, &ctx)?;

    let CommandOutcome::OperationConfigUpdated {
        invalidated_op_ids: inv,
        ..
    } = session.execute(ProjectCommand::UpdateOperationConfig {
        setup_idx: si,
        op_idx: oi,
        operation: Box::new(draft),
        undo_label: Some("CLI Edit Operation".to_string()),
        embed_tools: Vec::new(),
    })?
    else {
        return Err("unexpected command outcome for UpdateOperationConfig".into());
    };
    for id in inv {
        if !invalidated_op_ids.contains(&id) {
            invalidated_op_ids.push(id);
        }
    }

    let proj = session.into_document();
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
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

    let mut session = ProjectSession::new(proj);
    let invalidated_op_ids = match session.execute(ProjectCommand::SetOperationSelections {
        setup_idx: si,
        op_idx: oi,
        target: SelectionTarget::Machining,
        mode: if args.clear {
            SelectionEditMode::Replace
        } else {
            SelectionEditMode::Add
        },
        items: new_items,
    })? {
        CommandOutcome::OperationSelectionsUpdated {
            invalidated_op_ids, ..
        } => invalidated_op_ids,
        _ => Vec::new(),
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    let op = &proj.setups[si].operations[oi];
    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            selection_count: usize,
            selections: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            op_id: op.id.clone(),
            selection_count: op.selections.len(),
            selections: op.selections.iter().map(|s| s.short_label()).collect(),
            invalidated_op_ids,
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationSuppressedChanged {
        op_id,
        suppressed: final_suppressed,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::SetOperationSuppressed {
        setup_idx: si,
        op_idx: oi,
        suppressed,
    })?
    else {
        return Err("unexpected command outcome for SetOperationSuppressed".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            op_id: String,
            suppressed: bool,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            op_id,
            suppressed: final_suppressed,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "{} operation '{}' in setup '{}' -> {}",
            if final_suppressed {
                "Suppressed"
            } else {
                "Unsuppressed"
            },
            op_id,
            proj.setups[si].id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_op_duplicate(args: OpDuplicateArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationDuplicated {
        op_idx: new_oi,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::DuplicateOperation {
        setup_idx: si,
        op_idx: oi,
        name: args.name,
    })?
    else {
        return Err("unexpected command outcome for DuplicateOperation".into());
    };
    let proj = session.into_document();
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
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            source_index: oi,
            op_index: new_oi,
            id: op.id.clone(),
            name: op.name.clone(),
            invalidated_op_ids,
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationRemoved {
        removed_id,
        removed_name,
        remaining_ops,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::RemoveOperation {
        setup_idx: si,
        op_idx: oi,
    })?
    else {
        return Err("unexpected command outcome for RemoveOperation".into());
    };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            removed_id: String,
            removed_name: String,
            remaining_operations: usize,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            removed_id,
            removed_name,
            remaining_operations: remaining_ops,
            invalidated_op_ids,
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let (si, from_oi) = find_op_indices(&proj, &args.op, args.setup.as_deref())?;
    let len = proj.setups[si].operations.len();
    let slot = dest_index_to_slot(len, from_oi, args.to)?;
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::OperationReordered {
        to_idx: new_oi,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::ReorderOperation {
        setup_idx: si,
        from_idx: from_oi,
        to_slot: slot,
    })?
    else {
        return Err("unexpected command outcome for ReorderOperation".into());
    };
    let proj = session.into_document();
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
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[si].id.clone(),
            op_id: proj.setups[si].operations[new_oi].id.clone(),
            from_index: from_oi,
            to_index: new_oi,
            operation_order: order,
            invalidated_op_ids,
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn empty_flags() -> OpParamFlags {
        OpParamFlags {
            preset: None,
            clearance: None,
            retract: None,
            feed_height: None,
            top: None,
            bottom: None,
            heights_json: None,
            stepdown: None,
            multiple_depths: None,
            stepover: None,
            stock_radial: None,
            stock_axial: None,
            rpm: None,
            feed: None,
            plunge_feed: None,
            boundary_mode: None,
            tool_containment: None,
            boundary_offset: None,
            tabs_count: None,
            tabs_width: None,
            tabs_height: None,
            tabs_shape: None,
            shared_tabs: None,
            shared_tab_max_gap: None,
            rest_mode: None,
            rest_prev_dia: None,
            rest_prev_stock: None,
            rest_sources: None,
            feed_opt: None,
            feed_opt_min_frac: None,
            feed_opt_chip_thinning: None,
            rotary_mode: None,
            rotary_angle: None,
            wrap_radius: None,
            params_json: None,
            passes_json: None,
            linking_json: None,
        }
    }

    #[test]
    fn cli_op_param_flags_rejects_non_positive_rpm_feed_and_drill_stepover() {
        let ctx = EvalContext::new(chip_math::DisplayUnit::Millimeter);
        let mut op = Operation::new("op_1", "Pocket", OperationKind::Pocket2D);

        for bad_rpm in [0.0, -500.0, f64::NAN, f64::INFINITY] {
            let mut f = empty_flags();
            f.rpm = Some(bad_rpm);
            assert!(apply_op_param_flags(&mut op, &f, &ctx).is_err());
        }
        for bad_feed in [0.0, -10.0, f64::NAN] {
            let mut f = empty_flags();
            f.feed = Some(bad_feed);
            assert!(apply_op_param_flags(&mut op, &f, &ctx).is_err());
        }
        for bad_plunge in [0.0, -25.0, f64::NEG_INFINITY] {
            let mut f = empty_flags();
            f.plunge_feed = Some(bad_plunge);
            assert!(apply_op_param_flags(&mut op, &f, &ctx).is_err());
        }

        // 2D Adaptive stepover persists onto optimal_load
        let mut adapt = Operation::new_adaptive_2d("op_a", "Adaptive");
        let mut f = empty_flags();
        f.stepover = Some("0.95".to_string());
        apply_op_param_flags(&mut adapt, &f, &ctx).unwrap();
        assert!((adapt.resolved_strategy().stepover().unwrap().value_mm - 0.95).abs() < 1e-12);

        // Drill rejects stepover with explicit error
        let mut drill = Operation::new("op_d", "Drill", OperationKind::DrillBore);
        assert!(apply_op_param_flags(&mut drill, &f, &ctx).is_err());

        // Bare numeric height spec and <ref>:<expr> both work via HeightSpec::parse
        let mut fh = empty_flags();
        fh.bottom = Some("-4.5".to_string());
        fh.top = Some("stock_top:-0.5".to_string());
        apply_op_param_flags(&mut op, &fh, &ctx).unwrap();
        assert_eq!(
            op.heights.bottom.reference,
            chip_cam::HeightReference::WcsOrigin
        );
        assert!((op.heights.bottom.offset.value_mm - (-4.5)).abs() < 1e-12);
        assert_eq!(
            op.heights.top.reference,
            chip_cam::HeightReference::StockTop
        );
        assert!((op.heights.top.offset.value_mm - (-0.5)).abs() < 1e-12);
    }
}
