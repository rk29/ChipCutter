//! CLI argument definitions for `chipcutter tools` subcommands.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum ToolCommands {
    /// List tools in a project, machine definition, or global user tool library.
    List(Box<ToolsListArgs>),
    /// Inspect full cutter geometry, stickout, and cutting presets for a tool.
    Inspect(Box<ToolsInspectArgs>),
    /// Add a new cutting tool (any of the 11 cutter geometries) to a project or global tool library.
    Add(Box<ToolsAddArgs>),
    /// Edit an existing cutting tool's dimensions, stickout, spindle/coolant, or metadata.
    Edit(Box<ToolsEditArgs>),
    /// Duplicate an existing cutting tool with a new ID and tool number.
    Duplicate(Box<ToolsDuplicateArgs>),
    /// Remove a cutting tool from a project (refuses in-use tools unless `--force`) or global library.
    Remove(Box<ToolsRemoveArgs>),
    /// Prune all embedded project tools not referenced by any operation.
    #[command(name = "prune-unused")]
    PruneUnused(Box<ToolsPruneUnusedArgs>),
    /// Sync tools from a machine definition (defaults to project's active machine) into a project.
    #[command(name = "sync-from-machine")]
    SyncFromMachine(Box<ToolsSyncFromMachineArgs>),
    /// Manage per-material cutting presets on a tool (`add`, `delete`).
    Preset {
        #[command(subcommand)]
        action: Box<ToolPresetCommands>,
    },
    /// Add (or replace) a per-material cutting preset on a tool (shorthand for `tools preset add`).
    #[command(name = "add-preset")]
    AddPreset(Box<ToolsPresetAddArgs>),
    /// Convert a Fusion 360 `.json` or `.tools` (ZIP) library into a native `.tools.toml` file.
    ImportFusion(Box<ToolsImportFusionArgs>),
    /// Coupled SFM/RPM/chipload/feed and radial chip-thinning calculator.
    Calc(Box<ToolsCalcArgs>),
    /// Match the best cutting preset on a tool for a workpiece material (with family fallback).
    #[command(name = "match-preset")]
    MatchPreset(Box<ToolsMatchPresetArgs>),
    /// List the curated built-in workpiece material physics catalog.
    #[command(alias = "list-materials")]
    Materials(Box<ToolsMaterialsArgs>),
}

#[derive(Debug, Subcommand)]
pub enum ToolPresetCommands {
    /// Add (or replace) a per-material cutting preset on a tool.
    Add(Box<ToolsPresetAddArgs>),
    /// Delete a cutting preset by ID from a tool.
    Delete(Box<ToolsPresetDeleteArgs>),
}

#[derive(Debug, Args)]
pub struct ToolsListArgs {
    /// Optional `.chip.toml` or `.chipz` project providing the tool library.
    #[arg(long, conflicts_with = "machine")]
    pub project: Option<PathBuf>,
    /// Optional active machine ID or `.machine.toml` path (tags preferred tools in the unified global catalog).
    #[arg(long, conflicts_with = "project")]
    pub machine: Option<String>,
    /// Show only tools preferred for the active machine.
    #[arg(long)]
    pub preferred_only: bool,
    /// Override user configuration root directory (`<dir>/default.tools.toml`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsInspectArgs {
    /// Tool ID/number/name (`T1`, `1`, or ID), OR a `.chip.toml`/`.chipz` project path when `--tool <id>` is supplied.
    pub target: String,
    /// Tool ID, tool number (`1` or `T1`), or tool name when the positional argument is a project path.
    #[arg(long = "tool")]
    pub tool_filter: Option<String>,
    /// Optional axial height `dZ` (mm above cutter tip, `>= 0`) at which to evaluate `R(dZ)`, `Dia(dZ)`, and profile zone (repeatable).
    #[arg(long = "at-z", allow_hyphen_values = true)]
    pub at_z: Vec<f64>,
    /// Optional `.chip.toml` or `.chipz` project providing the tool library.
    #[arg(long, conflicts_with = "machine")]
    pub project: Option<PathBuf>,
    /// Optional machine ID or `.machine.toml` path providing the tool library.
    #[arg(long, conflicts_with = "project")]
    pub machine: Option<String>,
    /// Override user configuration root directory (`<dir>/default.tools.toml`).
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsAddArgs {
    /// Target `.chip.toml` project file (edits global user library when omitted).
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Override user configuration root directory when editing the global tool library.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional explicit tool ID (auto-generated if omitted).
    #[arg(long)]
    pub id: Option<String>,
    /// Optional tool number `T<n>` (defaults to next unused number).
    #[arg(long)]
    pub number: Option<u32>,
    /// Tool display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional vendor label.
    #[arg(long)]
    pub vendor: Option<String>,
    /// Optional vendor SKU / product ID.
    #[arg(long)]
    pub product_id: Option<String>,
    /// Native authoring units (`mm` or `in`).
    #[arg(long, default_value = "mm")]
    pub units: String,
    /// Spindle direction (`cw` or `ccw`).
    #[arg(long, default_value = "cw")]
    pub spindle: String,
    /// Default coolant mode (`disabled`, `flood`, `mist`, `air-blast`).
    #[arg(long, default_value = "flood")]
    pub coolant: String,
    /// Cutter geometry kind (`flat`, `bull-nose`, `ball`, `tapered-ball`, `chamfer`, `drill`, `face-mill`, `thread-mill`, `lollipop`, `slot-mill`, `dovetail`).
    #[arg(long = "type", default_value = "flat")]
    pub tool_type: String,
    /// Cutting diameter (`mm`).
    #[arg(long, default_value_t = 6.0)]
    pub diameter: f64,
    /// Number of cutting flutes (`>= 1`).
    #[arg(long, default_value_t = 3)]
    pub flutes: u32,
    /// Flute / cutting length (`mm`; defaults to `3 * diameter` or type-appropriate value).
    #[arg(long)]
    pub flute_length: Option<f64>,
    /// Overall tool length (`mm`; defaults to `max(flute_length * 2.5, 50.0)`).
    #[arg(long)]
    pub overall_length: Option<f64>,
    /// Shank diameter (`mm`; defaults to `diameter`).
    #[arg(long)]
    pub shank_diameter: Option<f64>,
    /// Tool stickout / projection below holder (`mm`; defaults to `flute_length + 4.0`).
    #[arg(long)]
    pub stickout: Option<f64>,
    /// Corner fillet radius (`mm`, for `bull-nose`, `face-mill`, `slot-mill`, `dovetail`).
    #[arg(long)]
    pub corner_radius: Option<f64>,
    /// Tip diameter (`mm`, flat tip for `chamfer` or ball tip for `tapered-ball`).
    #[arg(long)]
    pub tip_diameter: Option<f64>,
    /// Included angle (`deg`, for `chamfer`).
    #[arg(long)]
    pub included_angle: Option<f64>,
    /// Per-side taper half-angle (`deg`, for `tapered-ball`; must satisfy `0 < angle < 45`).
    #[arg(long)]
    pub taper_angle: Option<f64>,
    /// Drill point angle (`deg`, for `drill`).
    #[arg(long)]
    pub point_angle: Option<f64>,
    /// Face mill body outside diameter (`mm`, for `face-mill`).
    #[arg(long)]
    pub outside_diameter: Option<f64>,
    /// Relieved neck diameter (`mm`, for `thread-mill`, `lollipop`, `slot-mill`, `dovetail`).
    #[arg(long)]
    pub neck_diameter: Option<f64>,
    /// Relieved neck reach length (`mm`, for `thread-mill`, `lollipop`, `slot-mill`, `dovetail`).
    #[arg(long)]
    pub neck_length: Option<f64>,
    /// Thread pitch (`mm`, for `thread-mill`).
    #[arg(long)]
    pub pitch: Option<f64>,
    /// Thread tooth count (for `thread-mill`).
    #[arg(long)]
    pub teeth_count: Option<u32>,
    /// Thread profile included angle (`deg`, for `thread-mill`).
    #[arg(long)]
    pub thread_angle: Option<f64>,
    /// Slot cutter disc thickness (`mm`, for `slot-mill`).
    #[arg(long)]
    pub cutting_thickness: Option<f64>,
    /// Dovetail side angle (`deg`, for `dovetail`).
    #[arg(long)]
    pub side_angle: Option<f64>,
    /// Dovetail cutting height (`mm`, for `dovetail`).
    #[arg(long)]
    pub cutting_height: Option<f64>,
    /// Optional partial/full `Tool` JSON patch (inline or `@file.json`).
    #[arg(long)]
    pub tool_json: Option<String>,
    /// Optional output path (when `--project` is set, overwrites in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsEditArgs {
    /// Tool ID, tool number (`1` or `T1`), or tool name to edit.
    pub tool: String,
    /// Target `.chip.toml` project file (edits global user library when omitted).
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Override user configuration root directory when editing the global tool library.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Update tool display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Update tool number `T<n>` (also updates length/diameter offset numbers).
    #[arg(long)]
    pub number: Option<u32>,
    /// Update vendor label.
    #[arg(long)]
    pub vendor: Option<String>,
    /// Update product ID.
    #[arg(long)]
    pub product_id: Option<String>,
    /// Update spindle direction (`cw` or `ccw`).
    #[arg(long)]
    pub spindle: Option<String>,
    /// Update default coolant mode (`disabled`, `flood`, `mist`, `air-blast`).
    #[arg(long)]
    pub coolant: Option<String>,
    /// Update cutting diameter (`mm`).
    #[arg(long)]
    pub diameter: Option<f64>,
    /// Update flute count.
    #[arg(long)]
    pub flutes: Option<u32>,
    /// Update flute / cutting length (`mm`).
    #[arg(long)]
    pub flute_length: Option<f64>,
    /// Update overall length (`mm`).
    #[arg(long)]
    pub overall_length: Option<f64>,
    /// Update shank diameter (`mm`).
    #[arg(long)]
    pub shank_diameter: Option<f64>,
    /// Update holder stickout / projection length (`mm`).
    #[arg(long)]
    pub stickout: Option<f64>,
    /// Update corner radius (`mm`).
    #[arg(long)]
    pub corner_radius: Option<f64>,
    /// Update tip diameter (`mm`, flat tip for `chamfer` or ball tip for `tapered-ball`).
    #[arg(long)]
    pub tip_diameter: Option<f64>,
    /// Update included angle (`deg`, for `chamfer`).
    #[arg(long)]
    pub included_angle: Option<f64>,
    /// Update per-side taper half-angle (`deg`, for `tapered-ball`).
    #[arg(long)]
    pub taper_angle: Option<f64>,
    /// Optional partial/full `Tool` JSON patch (inline or `@file.json`).
    #[arg(long)]
    pub tool_json: Option<String>,
    /// Optional output path (when `--project` is set, overwrites in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsDuplicateArgs {
    /// Source tool ID, tool number (`1` or `T1`), or tool name.
    pub tool: String,
    /// Optional new tool ID (auto-generated if omitted).
    #[arg(long)]
    pub new_id: Option<String>,
    /// Optional new tool display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Optional new tool number (defaults to next unused number).
    #[arg(long)]
    pub number: Option<u32>,
    /// Target `.chip.toml` project file (edits global user library when omitted).
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Override user configuration root directory when editing the global tool library.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional output path.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsRemoveArgs {
    /// Target tool ID, tool number (`1` or `T1`), or tool name.
    pub tool: String,
    /// In project mode, force removal even if referenced by operations (detaches tool from those ops).
    #[arg(long)]
    pub force: bool,
    /// Target `.chip.toml` project file (edits global user library when omitted).
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Override user configuration root directory when editing the global tool library.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional output path.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsPruneUnusedArgs {
    /// Target `.chip.toml` project file.
    #[arg(long)]
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsSyncFromMachineArgs {
    /// Target `.chip.toml` project file.
    #[arg(long)]
    pub project: PathBuf,
    /// Optional machine ID or `.machine.toml` path (defaults to project's active machine).
    #[arg(long)]
    pub machine: Option<String>,
    /// Override user configuration root directory for custom machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Also prune unreferenced embedded tools after syncing.
    #[arg(long)]
    pub prune_unused: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsPresetAddArgs {
    /// Target `.chip.toml` project file (edits global user library when omitted).
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Override user configuration root directory when editing the global tool library.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Target tool ID, tool number (`1` or `T1`), or tool name.
    #[arg(long)]
    pub tool: String,
    /// Optional explicit preset ID (auto-derived from name/material if omitted).
    #[arg(long)]
    pub id: Option<String>,
    /// Preset display name (e.g. `Alu 6061 Roughing`; optional when `--material-id` or `--derive` is set).
    #[arg(long)]
    pub name: Option<String>,
    /// Target material label (optional when `--material-id` is set, which populates the canonical material name).
    #[arg(long)]
    pub material: Option<String>,
    /// Canonical built-in workpiece material ID (validated against built-in catalog; populates both `material_id` and `material`).
    #[arg(long)]
    pub material_id: Option<String>,
    /// Auto-populate physics-derived defaults (RPM/SFM/chipload/feed/ap/ae/coolant) from `--material-id`; explicit flags override.
    #[arg(long)]
    pub derive: bool,
    /// Optional machine ID or `.machine.toml` path providing the spindle RPM ceiling when `--derive` is set.
    #[arg(long)]
    pub machine: Option<String>,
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
    /// Default axial stepdown (`mm`; defaults to derived value with `--derive`, otherwise `2.0`).
    #[arg(long)]
    pub stepdown: Option<f64>,
    /// Default radial stepover (`mm`; defaults to derived value with `--derive`, otherwise `2.4`).
    #[arg(long)]
    pub stepover: Option<f64>,
    /// Optional Adaptive Clearing optimal radial load (`mm`).
    #[arg(long)]
    pub optimal_load: Option<f64>,
    /// Optional coolant override (`disabled`, `flood`, `mist`, `air-blast`).
    #[arg(long)]
    pub coolant: Option<String>,
    /// Optional output path.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ToolsPresetDeleteArgs {
    /// Target `.chip.toml` project file (edits global user library when omitted).
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Override user configuration root directory when editing the global tool library.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Target tool ID, tool number (`1` or `T1`), or tool name.
    #[arg(long)]
    pub tool: String,
    /// Preset ID (or name) to delete.
    #[arg(long)]
    pub preset: String,
    /// Optional output path.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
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
    /// Optional machine ID or `.machine.toml` path providing the active machine context.
    #[arg(long, conflicts_with = "project")]
    pub machine: Option<String>,
    /// Override user configuration root directory for global tool/machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Tool ID, tool number (`1` or `T1`), or tool name to inspect.
    #[arg(long)]
    pub tool: String,
    /// Target workpiece material ID (e.g. `aluminum-6063-t5`, `brass-c360`, `mild-steel-1018`).
    #[arg(long)]
    pub material: String,
    /// Synthesize a physics-derived preset when no authored preset matches (`quality == mismatch`).
    #[arg(long)]
    pub derive_if_mismatch: bool,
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
