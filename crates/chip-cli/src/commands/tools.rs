//! `chipcutter tools` — Tool library CRUD, cutting presets, Fusion 360 import,
//! speeds/feeds calculator, preset matching, and workpiece material catalog
//! (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`,
//! `sync-from-machine`, `preset add|delete`, `import-fusion`, `calc`, `match-preset`, `materials`).

use std::path::{Path, PathBuf};

use chip_machines::{
    GlobalToolCatalog, build_global_tool_catalog, load_available_machines,
    load_available_machines_in, resolve_machine_definition_cli_override_in,
    resolve_machine_definition_in,
};
use chip_project::ProjectDocument;
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, PresetMatchQuality, ProjectMaterialSelection,
    SpindleDirection, SurfaceSpeedPresetSpec, Tool, ToolId, ToolLibrary, WorkpieceMaterialProfile,
    builtin_workpiece_material_by_id, builtin_workpiece_materials, chipload_from_feed,
    compute_adaptive_thinning_feed, compute_radial_chip_thinning, default_global_tool_library_path,
    default_starter_tool_library, derive_preset_for_material, feed_from_chipload,
    match_best_preset_with_quality, resolve_workpiece_material, rpm_from_surface_speed,
    surface_speed_from_rpm,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            load_json_arg, merge_json_value, parse_display_unit, print_json, save_project_to_dest,
        },
        bundle_reload_tools::run_import_fusion,
        load_project_or_chipz,
        reach::find_tool_by_filter,
    },
    io::CliExitCode,
};

const M_MIN_TO_FT_MIN: f64 = 3.280_839_895_013_123;

#[derive(Debug, Subcommand)]
pub enum ToolCommands {
    /// List tools in a project, machine definition, or global user tool library.
    List(Box<ToolsListArgs>),
    /// Inspect full cutter geometry, stickout, and cutting presets for a tool.
    Inspect(Box<ToolsInspectArgs>),
    /// Add a new cutting tool (any of the 10 cutter geometries) to a project or global tool library.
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
    /// Tool ID, tool number (`1` or `T1`), or tool name to inspect.
    pub tool: String,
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
    /// Cutter geometry kind (`flat`, `bull-nose`, `ball`, `chamfer`, `drill`, `face-mill`, `thread-mill`, `lollipop`, `slot-mill`, `dovetail`).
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
    /// Tip flat diameter (`mm`, for `chamfer`).
    #[arg(long)]
    pub tip_diameter: Option<f64>,
    /// Included angle (`deg`, for `chamfer`).
    #[arg(long)]
    pub included_angle: Option<f64>,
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

enum ToolStore {
    Project {
        source: PathBuf,
        output: Option<PathBuf>,
        doc: Box<ProjectDocument>,
    },
    Global {
        path: PathBuf,
        lib: ToolLibrary,
    },
}

impl ToolStore {
    fn open_for_write(
        project: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        output: Option<PathBuf>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if let Some(proj_path) = project {
            let doc = ProjectDocument::load_from_path(&proj_path)?;
            Ok(Self::Project {
                source: proj_path,
                output,
                doc: Box::new(doc),
            })
        } else {
            let path = resolve_global_library_path(config_dir.as_deref())?;
            let lib = if path.exists() {
                ToolLibrary::load_from_path(&path)?
            } else {
                default_starter_tool_library()
            };
            Ok(Self::Global {
                path: output.unwrap_or(path),
                lib,
            })
        }
    }

    fn tools(&self) -> &[Tool] {
        match self {
            Self::Project { doc, .. } => &doc.tools,
            Self::Global { lib, .. } => &lib.tools,
        }
    }

    fn tools_mut(&mut self) -> &mut Vec<Tool> {
        match self {
            Self::Project { doc, .. } => &mut doc.tools,
            Self::Global { lib, .. } => &mut lib.tools,
        }
    }

    fn sort_and_save(&mut self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        match self {
            Self::Project {
                source,
                output,
                doc,
            } => {
                doc.sort_tools_deterministically();
                save_project_to_dest(doc, source, output.clone())
            }
            Self::Global { path, lib } => {
                lib.sort_deterministically();
                lib.save_to_path(path)?;
                Ok(path.clone())
            }
        }
    }

    fn mark_ops_dirty_for_tool(&mut self, tool_id: &ToolId) {
        if let Self::Project { doc, .. } = self {
            for setup in &mut doc.setups {
                for op in &mut setup.operations {
                    if op.tool_id.as_ref() == Some(tool_id)
                        || op.clearing_tool_id() == Some(tool_id)
                    {
                        op.mark_dirty();
                    }
                }
            }
        }
    }
}

fn resolve_global_library_path(config_dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(dir) = config_dir {
        Ok(dir.join("default.tools.toml"))
    } else {
        default_global_tool_library_path().ok_or_else(|| {
            "unable to determine OS user config directory; pass --config-dir <dir> or --project <proj>".to_string()
        })
    }
}

fn load_user_tool_library_for_cli(config_dir: Option<&Path>) -> Option<ToolLibrary> {
    if let Some(dir) = config_dir {
        let default_path = dir.join("default.tools.toml");
        if default_path.exists() {
            return ToolLibrary::load_from_path(&default_path).ok();
        }
        let alt_path = dir.join("tools.toml");
        if alt_path.exists() {
            return ToolLibrary::load_from_path(&alt_path).ok();
        }
        None
    } else {
        default_global_tool_library_path()
            .filter(|p| p.exists())
            .and_then(|p| ToolLibrary::load_from_path(&p).ok())
    }
}

/// Loads the unified [`GlobalToolCatalog`] (user global library + all built-in tools across starter
/// libraries and built-in machines), tagging preferred tools for `active_machine_id`.
pub(crate) fn load_cli_global_tool_catalog(
    config_dir: Option<&Path>,
    active_machine_id: Option<&str>,
    project_dir: Option<&Path>,
) -> GlobalToolCatalog {
    let user_lib = load_user_tool_library_for_cli(config_dir);
    let machines = if let Some(dir) = config_dir {
        let user_machines = dir.join("machines");
        load_available_machines_in(Some(&user_machines), project_dir.or(Some(dir)))
    } else {
        load_available_machines(project_dir)
    };
    build_global_tool_catalog(user_lib.as_ref(), &machines, active_machine_id)
}

/// Loads the unified [`GlobalToolCatalog`] anchored on an explicit `--machine` ID or `.machine.toml`
/// path (returning an error if the machine specification cannot be resolved).
fn load_cli_global_tool_catalog_for_machine(
    machine_spec: Option<&str>,
    config_dir: Option<&Path>,
    project_dir: Option<&Path>,
) -> Result<(GlobalToolCatalog, Option<chip_machines::MachineDefinition>), Box<dyn std::error::Error>>
{
    let user_lib = load_user_tool_library_for_cli(config_dir);
    let user_machines_dir = config_dir.map(|d| d.join("machines"));
    let mut machines = if let Some(ref udir) = user_machines_dir {
        load_available_machines_in(Some(udir.as_path()), project_dir.or(config_dir))
    } else {
        load_available_machines(project_dir)
    };

    let resolved_machine = if let Some(spec) = machine_spec {
        let m = resolve_machine_definition_cli_override_in(
            spec,
            user_machines_dir.as_deref(),
            project_dir.or(config_dir),
        )?;
        if let Some(slot) = machines
            .iter_mut()
            .find(|existing| existing.id.eq_ignore_ascii_case(&m.id))
        {
            *slot = m.clone();
        } else {
            machines.push(m.clone());
        }
        Some(m)
    } else {
        None
    };

    let active_id = resolved_machine.as_ref().map(|m| m.id.as_str());
    let catalog = build_global_tool_catalog(user_lib.as_ref(), &machines, active_id);
    Ok((catalog, resolved_machine))
}

/// Resolves a tool inside a [`GlobalToolCatalog`] by exact ID first, then by tool number or display
/// name preferring the active machine's preferred tools before falling back to all global tools.
pub(crate) fn find_tool_in_global_catalog<'a>(
    catalog: &'a GlobalToolCatalog,
    filter: &str,
) -> Option<&'a Tool> {
    let f = filter.trim();
    if f.is_empty() {
        return None;
    }
    if let Some(t) = catalog
        .library
        .tools
        .iter()
        .find(|t| t.id.0.eq_ignore_ascii_case(f))
    {
        return Some(t);
    }
    let preferred = catalog.preferred_tools();
    let num_str = f
        .strip_prefix('T')
        .or_else(|| f.strip_prefix('t'))
        .unwrap_or(f);
    if let Ok(num) = num_str.parse::<u32>() {
        if let Some(t) = preferred.iter().copied().find(|t| t.tool_number == num) {
            return Some(t);
        }
        if let Some(t) = catalog.library.tools.iter().find(|t| t.tool_number == num) {
            return Some(t);
        }
    }
    if let Some(t) = preferred
        .iter()
        .copied()
        .find(|t| t.name.eq_ignore_ascii_case(f))
    {
        return Some(t);
    }
    catalog
        .library
        .tools
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(f))
}

fn preset_match_quality_str(quality: PresetMatchQuality) -> &'static str {
    match quality {
        PresetMatchQuality::Exact => "exact",
        PresetMatchQuality::FamilyFallback => "family_fallback",
        PresetMatchQuality::Mismatch => "mismatch",
    }
}

fn parse_spindle_dir(raw: &str) -> Result<SpindleDirection, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cw" | "m3" => Ok(SpindleDirection::Cw),
        "ccw" | "m4" => Ok(SpindleDirection::Ccw),
        other => Err(format!("invalid --spindle '{other}'; expected cw or ccw")),
    }
}

fn parse_coolant_mode(raw: &str) -> Result<CoolantMode, String> {
    match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "disabled" | "off" | "none" | "m9" => Ok(CoolantMode::Disabled),
        "flood" | "m8" => Ok(CoolantMode::Flood),
        "mist" | "m7" => Ok(CoolantMode::Mist),
        "air" | "air-blast" | "airblast" => Ok(CoolantMode::AirBlast),
        other => Err(format!(
            "invalid --coolant '{other}'; expected disabled, flood, mist, or air-blast"
        )),
    }
}

fn find_tool_index(tools: &[Tool], filter: &str) -> Result<usize, String> {
    let f = filter.trim();
    if let Some(i) = tools.iter().position(|t| t.id.0.eq_ignore_ascii_case(f)) {
        return Ok(i);
    }
    let num_str = f
        .strip_prefix('T')
        .or_else(|| f.strip_prefix('t'))
        .unwrap_or(f);
    if let Ok(num) = num_str.parse::<u32>()
        && let Some(i) = tools.iter().position(|t| t.tool_number == num)
    {
        return Ok(i);
    }
    tools
        .iter()
        .position(|t| t.name.eq_ignore_ascii_case(f))
        .ok_or_else(|| format!("no tool matched '{filter}'"))
}

fn next_tool_number(tools: &[Tool]) -> u32 {
    let mut n = 1u32;
    while tools.iter().any(|t| t.tool_number == n) {
        n += 1;
    }
    n
}

fn next_tool_id(tools: &[Tool], prefix: &str, num: u32) -> String {
    let base = format!("t{num}_{prefix}");
    if !tools.iter().any(|t| t.id.0 == base) {
        return base;
    }
    let mut k = 2usize;
    loop {
        let cand = format!("{base}_{k}");
        if !tools.iter().any(|t| t.id.0 == cand) {
            return cand;
        }
        k += 1;
    }
}

#[inline(never)]
pub fn dispatch_tools(cmd: ToolCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        ToolCommands::List(args) => run_tools_list(*args),
        ToolCommands::Inspect(args) => run_tools_inspect(*args),
        ToolCommands::Add(args) => run_tools_add(*args),
        ToolCommands::Edit(args) => run_tools_edit(*args),
        ToolCommands::Duplicate(args) => run_tools_duplicate(*args),
        ToolCommands::Remove(args) => run_tools_remove(*args),
        ToolCommands::PruneUnused(args) => run_tools_prune_unused(*args),
        ToolCommands::SyncFromMachine(args) => run_tools_sync_from_machine(*args),
        ToolCommands::Preset { action } => match *action {
            ToolPresetCommands::Add(args) => run_tools_preset_add(*args),
            ToolPresetCommands::Delete(args) => run_tools_preset_delete(*args),
        },
        ToolCommands::AddPreset(args) => run_tools_preset_add(*args),
        ToolCommands::ImportFusion(args) => run_tools_import_fusion(*args),
        ToolCommands::Calc(args) => run_tools_calc(*args),
        ToolCommands::MatchPreset(args) => run_tools_match_preset(*args),
        ToolCommands::Materials(args) => run_tools_materials(*args),
    }
}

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

fn build_cutter_geometry(args: &ToolsAddArgs) -> Result<(CutterGeometry, &'static str), String> {
    let d = args.diameter;
    let flutes = args.flutes;
    let shank = args.shank_diameter.unwrap_or(d);
    let kind_slug = args.tool_type.trim().to_ascii_lowercase().replace('_', "-");
    let geom = match kind_slug.as_str() {
        "flat" | "flat-endmill" | "endmill" => {
            let fl = args.flute_length.unwrap_or((d * 3.0).max(8.0));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(50.0));
            (
                CutterGeometry::FlatEndmill {
                    diameter_mm: d,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "flat",
            )
        }
        "bull-nose" | "bullnose" | "bull-nose-endmill" => {
            let fl = args.flute_length.unwrap_or((d * 3.0).max(8.0));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(50.0));
            let cr = args.corner_radius.unwrap_or((d * 0.1).min(d * 0.4));
            (
                CutterGeometry::BullNoseEndmill {
                    diameter_mm: d,
                    corner_radius_mm: cr,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "bull",
            )
        }
        "ball" | "ball-endmill" => {
            let fl = args.flute_length.unwrap_or((d * 3.0).max(8.0));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(50.0));
            (
                CutterGeometry::BallEndmill {
                    diameter_mm: d,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "ball",
            )
        }
        "chamfer" | "chamfer-mill" | "vbit" | "spot" => {
            let fl = args.flute_length.unwrap_or((d * 1.5).max(6.0));
            let oal = args.overall_length.unwrap_or((fl * 3.0).max(50.0));
            (
                CutterGeometry::ChamferMill {
                    diameter_mm: d,
                    tip_diameter_mm: args.tip_diameter.unwrap_or(0.2),
                    included_angle_deg: args.included_angle.unwrap_or(90.0),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "chamfer",
            )
        }
        "drill" | "twist-drill" => {
            let fl = args.flute_length.unwrap_or((d * 6.0).max(20.0));
            let oal = args.overall_length.unwrap_or((fl * 1.6).max(60.0));
            (
                CutterGeometry::TwistDrill {
                    diameter_mm: d,
                    point_angle_deg: args.point_angle.unwrap_or(118.0),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes: args.flutes.max(2),
                },
                "drill",
            )
        }
        "face-mill" | "facemill" | "face" => {
            let fl = args.flute_length.unwrap_or(8.0);
            let oal = args.overall_length.unwrap_or(45.0);
            (
                CutterGeometry::FaceMill {
                    cutting_diameter_mm: d,
                    outside_diameter_mm: args.outside_diameter.unwrap_or(d + 2.0),
                    corner_radius_mm: args.corner_radius.unwrap_or(0.4),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: args.shank_diameter.unwrap_or(12.0),
                    flutes,
                },
                "face",
            )
        }
        "thread-mill" | "threadmill" | "thread" => {
            let pitch = args.pitch.unwrap_or(1.25);
            let teeth = args.teeth_count.unwrap_or(1);
            let fl = args.flute_length.unwrap_or(pitch * (teeth as f64));
            let nl = args.neck_length.unwrap_or((fl * 3.0).max(16.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(50.0));
            let nd = args.neck_diameter.unwrap_or(d * 0.55);
            (
                CutterGeometry::ThreadMill {
                    diameter_mm: d,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    pitch_mm: pitch,
                    teeth_count: teeth,
                    thread_angle_deg: args.thread_angle.unwrap_or(60.0),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "thread",
            )
        }
        "lollipop" | "lollipop-endmill" => {
            let fl = args.flute_length.unwrap_or(d * 0.9);
            let nl = args.neck_length.unwrap_or((d * 3.0).max(18.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(55.0));
            let nd = args.neck_diameter.unwrap_or(d * 0.55);
            (
                CutterGeometry::LollipopEndmill {
                    diameter_mm: d,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "lollipop",
            )
        }
        "slot-mill" | "slotmill" | "tslot" | "t-slot" => {
            let ct = args.cutting_thickness.or(args.flute_length).unwrap_or(3.0);
            let nl = args.neck_length.unwrap_or((ct * 4.0).max(16.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(55.0));
            let nd = args.neck_diameter.unwrap_or(d * 0.45);
            (
                CutterGeometry::SlotMill {
                    diameter_mm: d,
                    cutting_thickness_mm: ct,
                    corner_radius_mm: args.corner_radius.unwrap_or(0.0),
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    overall_length_mm: oal,
                    shank_diameter_mm: args.shank_diameter.unwrap_or(nd.max(6.0)),
                    flutes,
                },
                "slot",
            )
        }
        "dovetail" | "dovetail-cutter" => {
            let ch = args.cutting_height.or(args.flute_length).unwrap_or(5.0);
            let side = args.side_angle.unwrap_or(60.0);
            let cr = args.corner_radius.unwrap_or(0.0);
            let top_d = CutterGeometry::dovetail_top_diameter_mm(d, side, ch, cr);
            let nd = args.neck_diameter.unwrap_or((top_d * 0.85).max(1.0));
            let nl = args.neck_length.unwrap_or((ch * 3.0).max(16.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(55.0));
            (
                CutterGeometry::DovetailCutter {
                    diameter_mm: d,
                    side_angle_deg: side,
                    cutting_height_mm: ch,
                    corner_radius_mm: cr,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    overall_length_mm: oal,
                    shank_diameter_mm: args.shank_diameter.unwrap_or(nd.max(6.0)),
                    flutes,
                },
                "dovetail",
            )
        }
        other => {
            return Err(format!(
                "unknown --type '{other}'; expected flat, bull-nose, ball, chamfer, drill, face-mill, thread-mill, lollipop, slot-mill, or dovetail"
            ));
        }
    };
    Ok(geom)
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

fn apply_geometry_edits(geom: &mut CutterGeometry, args: &ToolsEditArgs) {
    match geom {
        CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        }
        | CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::BullNoseEndmill {
            diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::ChamferMill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::TwistDrill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::ThreadMill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::LollipopEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::FaceMill {
            cutting_diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *cutting_diameter_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *cutting_thickness_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::DovetailCutter {
            diameter_mm,
            cutting_height_mm,
            corner_radius_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *cutting_height_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
    }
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
        } else if let ToolStore::Project { doc, .. } = &store {
            resolve_machine_definition_in(
                doc.effective_machine_id(),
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
    {
        let presets = &mut store.tools_mut()[idx].presets;
        if let Some(existing) = presets.iter_mut().find(|p| p.id == preset.id) {
            *existing = preset.clone();
        } else {
            presets.push(preset.clone());
        }
    }
    store.mark_ops_dirty_for_tool(&tool_id);
    let dest = store.sort_and_save()?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            tool_id: String,
            output_path: String,
            preset: CuttingPreset,
        }
        print_json(&Resp {
            tool_id: tool_id.0,
            output_path: dest.display().to_string(),
            preset,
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
    let removed = store.tools_mut()[idx].presets.remove(p_idx);
    let remaining = store.tools()[idx].presets.len();
    store.mark_ops_dirty_for_tool(&tool_id);
    let dest = store.sort_and_save()?;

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
            deleted_preset_id: removed.id,
            remaining_presets: remaining,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Deleted preset '{}' from tool '{}' ({remaining} remaining) -> {}",
            removed.id,
            tool_id.0,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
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
