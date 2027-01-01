//! `chipcutter project` — Project lifecycle, metadata, machine swap, and model management
//! (`new`, `info`, `set-properties`, `swap-machine`, `add-model`, `remove-model`, `save`).

use std::{collections::BTreeMap, path::PathBuf};

use chip_cad::load_model_bytes_cad_doc;
use chip_project::{
    CommandOutcome, ModelEntry, ModelRole, NewProjectSpec, NewProjectStockSpec, ProjectCommand,
    ProjectDocument, ProjectPresetMatchSummary, ProjectSession, QueryContext, SwapToolChoice,
    ToolSwapChoice, compute_sha256_hex, portable_model_path,
};
use chip_tools::ToolId;
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        author_util::{
            parse_display_unit, parse_material_selection, print_json, save_project_to_dest,
        },
        import_mesh::parse_mesh_unit_override,
        load_project_or_chipz, load_project_part_cads,
        tools::load_cli_global_tool_catalog,
    },
    io::CliExitCode,
};

#[derive(Debug, Subcommand)]
pub enum ProjectCommands {
    /// Create a new `.chip.toml` project (3D or Pure-2D sheet) with optional machine & material defaults.
    New(Box<ProjectNewArgs>),
    /// Inspect normalized project metadata (schema version, models, sketches, keep-outs, tools, setups, machine, material).
    Info(Box<ProjectInfoArgs>),
    /// Edit project-level properties (name, units, machine, workpiece material) and optionally auto-match presets.
    #[command(name = "set-properties")]
    SetProperties(Box<ProjectSetPropertiesArgs>),
    /// Preview or atomically apply a machine switch with compatible tool replacement & optional unused-tool pruning.
    #[command(name = "swap-machine")]
    SwapMachine(Box<ProjectSwapMachineArgs>),
    /// Attach a 3D STEP/STL/OBJ/3MF model (`part` or `fixture` role) to an existing project.
    #[command(name = "add-model")]
    AddModel(Box<ProjectAddModelArgs>),
    /// List all 3D models (`part` and `fixture`) in a project with transforms and per-body STEP summaries.
    #[command(name = "list-models")]
    ListModels(Box<ProjectListModelsArgs>),
    /// Edit a 3D model entry's semantic role (`part`/`fixture`) and/or mesh unit override.
    #[command(name = "edit-model")]
    EditModel(Box<ProjectEditModelArgs>),
    /// Remove a 3D model entry by ID from a project.
    #[command(name = "remove-model")]
    RemoveModel(Box<ProjectRemoveModelArgs>),
    /// Re-serialize a project deterministically and migrate v1/v2 schemas losslessly to schema v3.
    Save(Box<ProjectSaveArgs>),
}

#[derive(Debug, Args)]
pub struct ProjectNewArgs {
    /// Destination `.chip.toml` file path.
    pub output: PathBuf,
    /// Project display name (defaults to output file stem).
    #[arg(long)]
    pub name: Option<String>,
    /// Display units (`mm` or `in`).
    #[arg(long, default_value = "mm")]
    pub units: String,
    /// Optional target CNC machine preset ID (embeds machine tools & applies post defaults; mutually exclusive with `--machine-file`).
    #[arg(long, conflicts_with = "machine_file")]
    pub machine: Option<String>,
    /// Optional explicit external `.machine.toml` file path (mutually exclusive with `--machine`).
    #[arg(long = "machine-file", conflicts_with = "machine")]
    pub machine_file: Option<PathBuf>,
    /// Optional user configuration root directory for custom machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Optional workpiece material ID (e.g. `aluminum-6061-t6`, `brass-c360`, `mild-steel-1018`).
    #[arg(long)]
    pub material: Option<String>,
    /// Initialize a Pure-2D sheet job (`models = []`).
    #[arg(long)]
    pub pure_2d: bool,
    /// Explicit stock width along X (`mm`, creates FixedBox stock when combined with `--stock-y`).
    #[arg(long)]
    pub stock_x: Option<f64>,
    /// Explicit stock depth along Y (`mm`, creates FixedBox stock when combined with `--stock-x`).
    #[arg(long)]
    pub stock_y: Option<f64>,
    /// Explicit stock/sheet thickness along Z (`mm`, default `12.0` for `--pure-2d`).
    #[arg(long)]
    pub stock_z: Option<f64>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectInfoArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Emit structured JSON summary to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectSetPropertiesArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Update project display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Update display units (`mm` or `in`).
    #[arg(long)]
    pub units: Option<String>,
    /// Associate project with a CNC machine preset ID (mutually exclusive with `--machine-file`).
    #[arg(long, conflicts_with = "machine_file")]
    pub machine: Option<String>,
    /// Associate project with an external `.machine.toml` file path (mutually exclusive with `--machine`).
    #[arg(long = "machine-file", conflicts_with = "machine")]
    pub machine_file: Option<PathBuf>,
    /// Also sync setup post-processor profiles & rotary chuck defaults when `--machine` is provided.
    #[arg(long)]
    pub sync_setups: bool,
    /// Optional user configuration root directory for custom machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Set project workpiece material ID (or custom material name).
    #[arg(long)]
    pub material: Option<String>,
    /// Auto-match cutting presets across existing operations for the project material (preserving manual overrides).
    #[arg(long)]
    pub apply_presets: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectSwapMachineArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target CNC machine preset ID (mutually exclusive with `--machine-file`).
    #[arg(long, conflicts_with = "machine_file")]
    pub machine: Option<String>,
    /// Target external `.machine.toml` file path (mutually exclusive with `--machine`).
    #[arg(long = "machine-file", conflicts_with = "machine")]
    pub machine_file: Option<PathBuf>,
    /// Optional user configuration root directory for custom machine lookup.
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Skip syncing setup post-processor profiles and rotary chuck defaults.
    #[arg(long)]
    pub no_sync_setups: bool,
    /// Prune embedded project tools that are no longer referenced by any operation.
    #[arg(long)]
    pub prune_unused: bool,
    /// Preview the tool swap plan without modifying or saving the project.
    #[arg(long)]
    pub dry_run: bool,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectAddModelArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Path to 3D CAD (`.step`/`.stp`) or mesh (`.stl`/`.obj`/`.3mf`) model file.
    pub model: PathBuf,
    /// Optional explicit model ID (defaults to `model_<n>` or `fixture_model_<n>`).
    #[arg(long)]
    pub id: Option<String>,
    /// Semantic model role (`part` or `fixture`).
    #[arg(long, default_value = "part")]
    pub role: String,
    /// Optional explicit unit override for mesh imports (`auto`, `mm`, `in`, `cm`, `m`, `ft`, `um`).
    #[arg(long, default_value = "auto")]
    pub mesh_units: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectListModelsArgs {
    /// Path to `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectEditModelArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Target model ID or 0-based index.
    #[arg(long)]
    pub id: String,
    /// Optional updated semantic model role (`part` or `fixture`).
    #[arg(long)]
    pub role: Option<String>,
    /// Optional updated mesh unit override (`auto`/`none` clears override; `mm`, `in`, `cm`, `m`, `ft`, `um`).
    #[arg(long)]
    pub mesh_units: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectRemoveModelArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Model ID to remove.
    #[arg(long)]
    pub id: String,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProjectSaveArgs {
    /// Input `.chip.toml` project file or `.chipz` bundle.
    pub project: PathBuf,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct ModelSummaryJson {
    id: String,
    path: String,
    role: ModelRole,
    sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit_override: Option<chip_cad::MeshUnitKind>,
    has_transform: bool,
}

#[derive(Debug, Serialize)]
struct SketchSummaryJson {
    id: String,
    name: String,
    setup_id: String,
    visible: bool,
    entity_count: usize,
    region_count: usize,
}

#[derive(Debug, Serialize)]
struct AvoidSummaryJson {
    id: String,
    name: String,
    suppressed: bool,
    selection_count: usize,
    fixture_count: usize,
    usage_count: usize,
}

#[derive(Debug, Serialize)]
struct ToolSummaryJson {
    id: String,
    tool_number: u32,
    name: String,
    kind: String,
    diameter_mm: f64,
    preset_count: usize,
}

#[derive(Debug, Serialize)]
struct SetupSummaryJson {
    id: String,
    name: String,
    wcs_slot: String,
    post_profile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    post_profile_file: Option<String>,
    stock_kind: String,
    operation_count: usize,
    fixture_count: usize,
    rotary_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    carryover_from_setup_id: Option<String>,
}

#[derive(Debug, Serialize)]
struct ProjectInfoJson {
    schema_version: u32,
    project_name: String,
    display_units: chip_math::DisplayUnit,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools_file: Option<String>,
    effective_machine_id: String,
    workpiece_material_id: String,
    workpiece_material_name: String,
    preset_match_summary: ProjectPresetMatchSummary,
    pure_2d: bool,
    models: Vec<ModelSummaryJson>,
    sketches: Vec<SketchSummaryJson>,
    avoid_regions: Vec<AvoidSummaryJson>,
    tools: Vec<ToolSummaryJson>,
    setups: Vec<SetupSummaryJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    machine_library_drift: Option<chip_project::MachineLibraryDriftReport>,
}

#[derive(Debug, Serialize)]
struct SwapEntryJson {
    current_tool_id: String,
    current_tool_name: String,
    usage_count: usize,
    suggested_action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_replacement_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_replacement_name: Option<String>,
    candidate_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
struct SwapMachineJson {
    dry_run: bool,
    target_machine_id: String,
    target_machine_name: String,
    exact_matches: Vec<String>,
    entries: Vec<SwapEntryJson>,
    unused_project_tools: Vec<String>,
    replaced_tool_count: usize,
    updated_operation_count: usize,
    pruned_unused_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    invalidated_setup_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    invalidated_op_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_path: Option<String>,
}

#[inline(never)]
pub fn dispatch_project(cmd: ProjectCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        ProjectCommands::New(args) => run_project_new(*args),
        ProjectCommands::Info(args) => run_project_info(*args),
        ProjectCommands::SetProperties(args) => run_project_set_properties(*args),
        ProjectCommands::SwapMachine(args) => run_project_swap_machine(*args),
        ProjectCommands::AddModel(args) => run_project_add_model(*args),
        ProjectCommands::ListModels(args) => run_project_list_models(*args),
        ProjectCommands::EditModel(args) => run_project_edit_model(*args),
        ProjectCommands::RemoveModel(args) => run_project_remove_model(*args),
        ProjectCommands::Save(args) => run_project_save(*args),
    }
}

fn build_project_info(
    proj: &ProjectDocument,
    proj_dir: Option<&std::path::Path>,
) -> ProjectInfoJson {
    let mat = proj.effective_workpiece_material();
    let active_mid = proj.effective_machine_id();
    let catalog =
        crate::commands::tools::load_cli_global_tool_catalog(None, Some(active_mid), proj_dir);
    let active_machine = chip_project::resolve_project_machine_in(proj, proj_dir, None)
        .ok()
        .map(|resolved| resolved.machine);
    let drift =
        chip_project::detect_machine_library_drift(proj, &catalog.library, active_machine.as_ref());
    let machine_library_drift = (!drift.is_empty()).then_some(drift);
    ProjectInfoJson {
        schema_version: proj.schema_version,
        project_name: proj.project_name.clone(),
        display_units: proj.display_units,
        machine_id: proj.machine_id.clone(),
        machine_file: proj.machine_file.clone(),
        tools_file: proj.tools_file.clone(),
        effective_machine_id: active_machine
            .as_ref()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| proj.effective_machine_id().to_string()),
        workpiece_material_id: mat.id,
        workpiece_material_name: mat.name,
        preset_match_summary: proj.preset_match_summary(),
        pure_2d: proj.primary_part_model().is_none(),
        models: proj
            .models
            .iter()
            .map(|m| ModelSummaryJson {
                id: m.id.clone(),
                path: m.path.clone(),
                role: m.role,
                sha256: m.sha256.clone(),
                unit_override: m.unit_override,
                has_transform: !m.transform.is_identity(),
            })
            .collect(),
        sketches: proj
            .sketches
            .iter()
            .map(|s| SketchSummaryJson {
                id: s.id.clone(),
                name: s.name.clone(),
                setup_id: s.anchor.setup_id().to_string(),
                visible: s.visible,
                entity_count: s.entities.len(),
                region_count: s.regions.len(),
            })
            .collect(),
        avoid_regions: proj
            .avoid_regions
            .iter()
            .map(|r| AvoidSummaryJson {
                id: r.id.clone(),
                name: r.name.clone(),
                suppressed: r.suppressed,
                selection_count: r.selections.len(),
                fixture_count: r.fixture_ids.len(),
                usage_count: proj.avoid_region_usage_count(&r.id),
            })
            .collect(),
        tools: proj
            .tools
            .iter()
            .map(|t| ToolSummaryJson {
                id: t.id.0.clone(),
                tool_number: t.tool_number,
                name: t.name.clone(),
                kind: t.geometry.kind_label().to_string(),
                diameter_mm: t.geometry.cutting_diameter_mm(),
                preset_count: t.presets.len(),
            })
            .collect(),
        setups: proj
            .setups
            .iter()
            .map(|s| SetupSummaryJson {
                id: s.id.clone(),
                name: s.name.clone(),
                wcs_slot: s.wcs_slot.short_code().to_string(),
                post_profile: s.post_profile.clone(),
                post_profile_file: s.post_profile_file.clone(),
                stock_kind: s.stock.kind_label().to_string(),
                operation_count: s.operations.len(),
                fixture_count: s.fixtures.len(),
                rotary_enabled: s.rotary.is_enabled(),
                carryover_from_setup_id: s.carryover_from_setup_id.clone(),
            })
            .collect(),
        machine_library_drift,
    }
}

#[inline(never)]
pub fn run_project_new(args: ProjectNewArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let units = parse_display_unit(&args.units)?;
    let name = args.name.unwrap_or_else(|| {
        args.output
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.trim_end_matches(".chip"))
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled Job")
            .to_string()
    });

    let (machine_file_rel, machine_def) =
        match (args.machine.as_deref(), args.machine_file.as_deref()) {
            (Some(mid), Some(mfile)) => {
                return Err(Box::new(
                    chip_project::ProfileRefError::AmbiguousMachineReference {
                        preset_id: mid.to_string(),
                        file_path: mfile.display().to_string(),
                    },
                ));
            }
            (Some(m_id), None) => {
                let mref = chip_project::MachineRef::preset_id(m_id)?;
                let def = chip_machines::resolve_machine_definition_in(
                    mref.as_str(),
                    args.config_dir
                        .as_deref()
                        .map(|d| d.join("machines"))
                        .as_deref(),
                    args.output.parent(),
                )?;
                (None, Some(def))
            }
            (None, Some(mfile)) => {
                let _ = chip_project::MachineRef::explicit_file_arg(mfile.to_string_lossy())?;
                let disk_path = if mfile.is_absolute() {
                    mfile.to_path_buf()
                } else {
                    args.output
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .map_or_else(|| mfile.to_path_buf(), |p| p.join(mfile))
                };
                let def = chip_machines::MachineDefinition::load_from_path(&disk_path)?;
                let stored_rel = if mfile.is_absolute() {
                    portable_model_path(Some(&args.output), &disk_path)
                } else {
                    mfile.to_string_lossy().replace('\\', "/")
                };
                let _ = chip_project::MachineRef::file(&stored_rel)?;
                (Some(stored_rel), Some(def))
            }
            (None, None) => (None, None),
        };

    let stock = if args.pure_2d {
        match (args.stock_x, args.stock_y) {
            (Some(sx), Some(sy)) => Some(NewProjectStockSpec::FixedBox {
                width_x_mm: sx,
                depth_y_mm: sy,
                height_z_mm: args.stock_z.unwrap_or(12.0),
                z_align: None,
            }),
            _ => None,
        }
    } else {
        match (args.stock_x, args.stock_y, args.stock_z) {
            (Some(sx), Some(sy), Some(sz)) => Some(NewProjectStockSpec::FixedBox {
                width_x_mm: sx,
                depth_y_mm: sy,
                height_z_mm: sz,
                z_align: None,
            }),
            _ => None,
        }
    };

    let mut spec = NewProjectSpec::new(name);
    spec.display_units = units;
    spec.machine_file = machine_file_rel;
    spec.machine_definition = machine_def.map(Box::new);
    spec.workpiece_material = args.material.as_deref().map(parse_material_selection);
    spec.pure_2d = args.pure_2d;
    spec.pure_2d_sheet_thickness_mm = args.stock_z;
    spec.stock = stock;
    spec.config_dir = args.config_dir;

    let mut session = ProjectSession::create_new(spec)?;
    session.save_to_path(&args.output, None)?;
    let proj = session.doc();

    if args.json {
        #[derive(Serialize)]
        struct NewResp {
            output_path: String,
            info: ProjectInfoJson,
        }
        print_json(&NewResp {
            output_path: args.output.display().to_string(),
            info: build_project_info(proj, args.output.parent()),
        })?;
    } else {
        crate::cli_println!(
            "Created {} project '{}' at {} (schema v{}, {} tool(s), machine='{}', material='{}').",
            if args.pure_2d { "Pure-2D" } else { "3D" },
            proj.project_name,
            args.output.display(),
            proj.schema_version,
            proj.tools.len(),
            proj.effective_machine_id(),
            proj.effective_workpiece_material().id
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_info(args: ProjectInfoArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let info = build_project_info(&loaded.proj, loaded.dir.as_deref());
    if args.json {
        print_json(&info)?;
    } else {
        crate::cli_println!(
            "=== ChipCutter Project: {} (schema v{}) ===",
            info.project_name,
            info.schema_version
        );
        crate::cli_println!(
            "Units: {:?} | Machine: {} | Material: {} ({}) | Mode: {}",
            info.display_units,
            info.effective_machine_id,
            info.workpiece_material_name,
            info.workpiece_material_id,
            if info.pure_2d {
                "Pure-2D"
            } else {
                "3D CAD/Mesh"
            }
        );
        crate::cli_println!(
            "Counts: {} model(s), {} sketch(es), {} keep-out(s), {} tool(s), {} setup(s)",
            info.models.len(),
            info.sketches.len(),
            info.avoid_regions.len(),
            info.tools.len(),
            info.setups.len()
        );
        let pm = info.preset_match_summary;
        if pm.ops_with_tools > 0 {
            crate::cli_println!(
                "Presets ({} op(s)): {} exact/auto, {} family, {} mismatched (needing update: {})",
                pm.ops_with_tools,
                pm.exact_or_auto_count,
                pm.family_fallback_count,
                pm.mismatched_count,
                pm.needing_update_count
            );
        }
        for m in &info.models {
            crate::cli_println!("  Model [{}] ({:?}): {}", m.id, m.role, m.path);
        }
        for s in &info.setups {
            crate::cli_println!(
                "  Setup [{}] {} ({}, post={}, {} op(s), {} fixture(s))",
                s.id,
                s.name,
                s.wcs_slot,
                s.post_profile,
                s.operation_count,
                s.fixture_count
            );
        }
        if let Some(drift) = &info.machine_library_drift {
            crate::cli_println!(
                "Machine Setup Drift: {} tool(s), {} machine field(s) differ from global machine setup (project values preserved; sync explicitly to update)",
                drift.tool_drifts.len(),
                drift.machine_field_drifts.len()
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_set_properties(
    args: ProjectSetPropertiesArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let display_units = args.units.as_deref().map(parse_display_unit).transpose()?;
    let (resolved_machine, resolved_machine_file) =
        match (args.machine.as_deref(), args.machine_file.as_deref()) {
            (Some(mid), Some(mfile)) => {
                return Err(Box::new(
                    chip_project::ProfileRefError::AmbiguousMachineReference {
                        preset_id: mid.to_string(),
                        file_path: mfile.display().to_string(),
                    },
                ));
            }
            (Some(m_id), None) => {
                let mref = chip_project::MachineRef::preset_id(m_id)?;
                let user_machines = args.config_dir.as_deref().map(|d| d.join("machines"));
                let def = chip_machines::resolve_machine_definition_in(
                    mref.as_str(),
                    user_machines.as_deref(),
                    args.project.parent(),
                )?;
                (Some(def), None)
            }
            (None, Some(mfile)) => {
                let _ = chip_project::MachineRef::explicit_file_arg(mfile.to_string_lossy())?;
                let disk_path = if mfile.is_absolute() {
                    mfile.to_path_buf()
                } else {
                    args.project
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .map_or_else(|| mfile.to_path_buf(), |p| p.join(mfile))
                };
                let def = chip_machines::MachineDefinition::load_from_path(&disk_path)?;
                let stored_rel = if mfile.is_absolute() {
                    portable_model_path(Some(&args.project), &disk_path)
                } else {
                    mfile.to_string_lossy().replace('\\', "/")
                };
                let _ = chip_project::MachineRef::file(&stored_rel)?;
                (Some(def), Some(stored_rel))
            }
            (None, None) => (None, None),
        };
    let workpiece_material = args.material.as_deref().map(parse_material_selection);

    let project_dir = args.project.parent();
    let custom_fonts = doc.load_custom_fonts(project_dir);
    let part_cads = load_project_part_cads(&doc, project_dir).unwrap_or_default();
    let effective_machine = resolved_machine
        .as_ref()
        .map(|m| m.id.as_str())
        .unwrap_or_else(|| doc.effective_machine_id());
    let tool_catalog = load_cli_global_tool_catalog(
        args.config_dir.as_deref(),
        Some(effective_machine),
        project_dir,
    );

    let mut qctx = QueryContext::empty()
        .with_tool_library(&tool_catalog.library)
        .with_custom_fonts(&custom_fonts);
    if !part_cads.is_empty() {
        qctx = qctx.with_cad_docs(&part_cads);
    }
    if let Some(dir) = project_dir {
        qctx = qctx.with_project_dir(dir);
    }

    let mut session = ProjectSession::new(doc);
    let (updated_presets, invalidated_setup_ids, invalidated_op_ids) = if args.name.is_none()
        && display_units.is_none()
        && workpiece_material.is_none()
        && resolved_machine.is_none()
        && !args.sync_setups
    {
        if args.apply_presets {
            match session.execute_with_context(
                ProjectCommand::ApplyMatchingMaterialPresets {
                    workpiece_material: None,
                    undo_label: None,
                },
                &qctx,
            )? {
                CommandOutcome::MaterialPresetsApplied {
                    updated_op_count,
                    invalidated_setup_ids,
                    invalidated_op_ids,
                    ..
                } => (updated_op_count, invalidated_setup_ids, invalidated_op_ids),
                _ => (0, Vec::new(), Vec::new()),
            }
        } else {
            (0, Vec::new(), Vec::new())
        }
    } else {
        let machine_id = if resolved_machine_file.is_some() {
            None
        } else {
            resolved_machine.as_ref().map(|m| m.id.clone())
        };
        let machine_definition = resolved_machine.map(Box::new);
        match session.execute_with_context(
            ProjectCommand::UpdateProjectProperties {
                name: args.name,
                display_units,
                workpiece_material,
                machine_id,
                machine_file: resolved_machine_file,
                machine_definition,
                sync_setups: args.sync_setups,
                apply_matching_presets: args.apply_presets,
                undo_label: None,
                undo_coalesce_key: None,
            },
            &qctx,
        )? {
            CommandOutcome::ProjectPropertiesUpdated {
                presets_updated,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (presets_updated, invalidated_setup_ids, invalidated_op_ids),
            _ => (0, Vec::new(), Vec::new()),
        }
    };

    let preset_match_summary = session.doc().preset_match_summary();
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct SetPropsJson {
            output_path: String,
            presets_updated: usize,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_setup_ids: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_op_ids: Vec<String>,
            preset_match_summary: ProjectPresetMatchSummary,
            info: ProjectInfoJson,
        }
        print_json(&SetPropsJson {
            output_path: dest.display().to_string(),
            presets_updated: updated_presets,
            invalidated_setup_ids,
            invalidated_op_ids,
            preset_match_summary,
            info: build_project_info(session.doc(), args.project.parent()),
        })?;
    } else {
        crate::cli_println!(
            "Updated project properties for '{}' -> {} (presets updated: {}; presets: {} exact/auto, {} family, {} mismatched).",
            session.doc().project_name,
            dest.display(),
            updated_presets,
            preset_match_summary.exact_or_auto_count,
            preset_match_summary.family_fallback_count,
            preset_match_summary.mismatched_count
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_swap_machine(
    args: ProjectSwapMachineArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let (target_machine, target_machine_file) =
        match (args.machine.as_deref(), args.machine_file.as_deref()) {
            (Some(mid), Some(mfile)) => {
                return Err(Box::new(
                    chip_project::ProfileRefError::AmbiguousMachineReference {
                        preset_id: mid.to_string(),
                        file_path: mfile.display().to_string(),
                    },
                ));
            }
            (Some(m_id), None) => {
                let mref = chip_project::MachineRef::preset_id(m_id)?;
                let user_machines = args.config_dir.as_deref().map(|d| d.join("machines"));
                let def = chip_machines::resolve_machine_definition_in(
                    mref.as_str(),
                    user_machines.as_deref(),
                    args.project.parent(),
                )?;
                (def, None)
            }
            (None, Some(mfile)) => {
                let _ = chip_project::MachineRef::explicit_file_arg(mfile.to_string_lossy())?;
                let disk_path = if mfile.is_absolute() {
                    mfile.to_path_buf()
                } else {
                    args.project
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .map_or_else(|| mfile.to_path_buf(), |p| p.join(mfile))
                };
                let def = chip_machines::MachineDefinition::load_from_path(&disk_path)?;
                let stored_rel = if mfile.is_absolute() {
                    portable_model_path(Some(&args.project), &disk_path)
                } else {
                    mfile.to_string_lossy().replace('\\', "/")
                };
                let _ = chip_project::MachineRef::file(&stored_rel)?;
                (def, Some(stored_rel))
            }
            (None, None) => {
                return Err("either --machine <ID> or --machine-file <PATH> is required".into());
            }
        };
    let plan = doc.plan_machine_tool_swap(&target_machine);

    let entries_json: Vec<SwapEntryJson> = plan
        .entries
        .iter()
        .map(|e| {
            let (action, rep_id, rep_name) = match &e.suggested {
                ToolSwapChoice::ReplaceWith(t) => (
                    "replace".to_string(),
                    Some(t.id.0.clone()),
                    Some(t.name.clone()),
                ),
                ToolSwapChoice::KeepExisting => ("keep_existing".to_string(), None, None),
            };
            SwapEntryJson {
                current_tool_id: e.current_tool.id.0.clone(),
                current_tool_name: e.current_tool.name.clone(),
                usage_count: e.usages.len(),
                suggested_action: action,
                suggested_replacement_id: rep_id,
                suggested_replacement_name: rep_name,
                candidate_ids: e.candidates.iter().map(|c| c.id.0.clone()).collect(),
            }
        })
        .collect();

    let (summary, invalidated_setup_ids, invalidated_op_ids, output_path) = if args.dry_run {
        (
            chip_project::MachineToolSwapSummary::default(),
            Vec::new(),
            Vec::new(),
            None,
        )
    } else {
        let mut choices: BTreeMap<ToolId, SwapToolChoice> = BTreeMap::new();
        for entry in &plan.entries {
            choices.insert(
                entry.current_tool.id.clone(),
                SwapToolChoice::from(entry.suggested.clone()),
            );
        }
        let project_dir = args.project.parent();
        let custom_fonts = doc.load_custom_fonts(project_dir);
        let part_cads = load_project_part_cads(&doc, project_dir).unwrap_or_default();
        let tool_catalog = load_cli_global_tool_catalog(
            args.config_dir.as_deref(),
            Some(&target_machine.id),
            project_dir,
        );
        let mut qctx = QueryContext::empty()
            .with_tool_library(&tool_catalog.library)
            .with_custom_fonts(&custom_fonts);
        if !part_cads.is_empty() {
            qctx = qctx.with_cad_docs(&part_cads);
        }
        if let Some(dir) = project_dir {
            qctx = qctx.with_project_dir(dir);
        }

        let target_machine_id = if target_machine_file.is_some() {
            String::new()
        } else {
            target_machine.id.clone()
        };
        let mut session = ProjectSession::new(doc);
        let (s, inv_setups, inv_ops) = match session.execute_with_context(
            ProjectCommand::SwapProjectMachine {
                target_machine_id,
                target_machine_file,
                target_machine_definition: Some(Box::new(target_machine)),
                sync_setups: !args.no_sync_setups,
                choices,
                prune_unused: args.prune_unused,
                undo_label: None,
            },
            &qctx,
        )? {
            CommandOutcome::ProjectMachineSwapped {
                summary,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (summary, invalidated_setup_ids, invalidated_op_ids),
            _ => (
                chip_project::MachineToolSwapSummary::default(),
                Vec::new(),
                Vec::new(),
            ),
        };
        let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;
        (s, inv_setups, inv_ops, Some(dest.display().to_string()))
    };

    let payload = SwapMachineJson {
        dry_run: args.dry_run,
        target_machine_id: plan.target_machine_id,
        target_machine_name: plan.target_machine_name,
        exact_matches: plan.exact_matches.into_iter().map(|t| t.0).collect(),
        entries: entries_json,
        unused_project_tools: plan.unused_project_tools.into_iter().map(|t| t.0).collect(),
        replaced_tool_count: summary.replaced_tool_count,
        updated_operation_count: summary.updated_operation_count,
        pruned_unused_count: summary.pruned_unused_count,
        invalidated_setup_ids,
        invalidated_op_ids,
        output_path,
    };

    if args.json {
        print_json(&payload)?;
    } else {
        crate::cli_println!(
            "=== Machine Swap ({}) -> {} ({}) ===",
            if payload.dry_run {
                "DRY-RUN"
            } else {
                "APPLIED"
            },
            payload.target_machine_name,
            payload.target_machine_id
        );
        crate::cli_println!(
            "Exact matches: {} | Planned swaps: {} | Replaced: {} | Updated ops: {} | Pruned unused: {}",
            payload.exact_matches.len(),
            payload.entries.len(),
            payload.replaced_tool_count,
            payload.updated_operation_count,
            payload.pruned_unused_count
        );
        if let Some(ref p) = payload.output_path {
            crate::cli_println!("Saved updated project to {p}");
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_add_model(
    args: ProjectAddModelArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut session = ProjectSession::open_from_path(&args.project)?;
    let role = match args.role.trim().to_ascii_lowercase().as_str() {
        "part" | "target" => ModelRole::Part,
        "fixture" | "workholding" => ModelRole::Fixture,
        other => {
            return Err(format!("invalid --role '{other}'; expected 'part' or 'fixture'").into());
        }
    };
    let unit_override = parse_mesh_unit_override(&args.mesh_units)?;
    let bytes = std::fs::read(&args.model)?;
    let file_name = args
        .model
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("model.step");
    // Validate model parses cleanly before attaching to project
    let cad_doc = load_model_bytes_cad_doc(file_name, &bytes, unit_override)?;

    let explicit_id = if let Some(explicit) = args.id {
        Some(explicit)
    } else if role.is_fixture() {
        let mut n = session.doc().models.len() + 1;
        loop {
            let cand = format!("fixture_model_{n}");
            if session.doc().model_by_id(&cand).is_none() {
                break Some(cand);
            }
            n += 1;
        }
    } else {
        None
    };

    let dest = args.output.unwrap_or_else(|| args.project.clone());
    let rel_for_source = portable_model_path(Some(&args.project), &args.model);
    let sha = compute_sha256_hex(&bytes);
    let mut entry = if role.is_fixture() {
        ModelEntry::new_fixture(String::new(), rel_for_source, sha.clone())
    } else {
        ModelEntry::new(String::new(), rel_for_source, sha.clone())
    };
    entry.unit_override = unit_override;

    let CommandOutcome::ModelAdded {
        model_idx,
        model_id,
        ..
    } = session.execute(ProjectCommand::AddModel {
        entry,
        explicit_id,
        insert_at: None,
        upsert: false,
        record_undo: false,
        undo_label: Some("CLI Add Model".to_string()),
    })?
    else {
        return Err("unexpected command outcome for AddModel".into());
    };

    session.save_to_path(&dest, args.project.parent())?;
    let rel_path = session.doc().models[model_idx].path.clone();

    if args.json {
        #[derive(Serialize)]
        struct AddModelJson {
            id: String,
            role: ModelRole,
            path: String,
            sha256: String,
            bodies: usize,
            faces: usize,
            output_path: String,
        }
        print_json(&AddModelJson {
            id: model_id,
            role,
            path: rel_path,
            sha256: sha,
            bodies: cad_doc.bodies.len(),
            faces: cad_doc.faces.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Added {:?} model '{}' ({}) to {}",
            role,
            model_id,
            rel_path,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_list_models(
    args: ProjectListModelsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    #[derive(Debug, Serialize)]
    struct ModelBodyJson {
        body_index: usize,
        id: u32,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        step_entity_id: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        occurrence_key: Option<String>,
        faces: usize,
        edges: usize,
        aabb_min_mm: [f64; 3],
        aabb_max_mm: [f64; 3],
    }

    #[derive(Debug, Serialize)]
    struct ModelDetailJson {
        id: String,
        role: ModelRole,
        path: String,
        sha256: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        unit_override: Option<chip_cad::MeshUnitKind>,
        transform: chip_cad::ModelTransform,
        solid_bodies: usize,
        mesh_bodies: usize,
        bodies: Vec<ModelBodyJson>,
        #[serde(skip_serializing_if = "Option::is_none")]
        aabb_min_mm: Option<[f64; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        aabb_max_mm: Option<[f64; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        load_error: Option<String>,
    }

    #[derive(Debug, Serialize)]
    struct ListModelsJson {
        project_name: String,
        model_count: usize,
        models: Vec<ModelDetailJson>,
    }

    let loaded = load_project_or_chipz(&args.project)?;
    let proj = &loaded.proj;
    let proj_dir = loaded.dir.as_deref();

    let mut details = Vec::with_capacity(proj.models.len());
    for entry in &proj.models {
        match chip_project::load_model_entry_cad_doc_from_project(proj_dir, entry) {
            Ok(doc) => {
                let bodies: Vec<ModelBodyJson> = doc
                    .bodies
                    .iter()
                    .enumerate()
                    .map(|(body_index, body)| {
                        let edge_count = doc.edges.iter().filter(|e| e.body_id == body.id).count();
                        ModelBodyJson {
                            body_index,
                            id: body.id.0,
                            name: body.name.clone(),
                            step_entity_id: body.step_entity_id,
                            occurrence_key: body.occurrence_key.clone(),
                            faces: body.faces.len(),
                            edges: edge_count,
                            aabb_min_mm: [
                                body.aabb_mm.min.x,
                                body.aabb_mm.min.y,
                                body.aabb_mm.min.z,
                            ],
                            aabb_max_mm: [
                                body.aabb_mm.max.x,
                                body.aabb_mm.max.y,
                                body.aabb_mm.max.z,
                            ],
                        }
                    })
                    .collect();
                let (aabb_min_mm, aabb_max_mm) = if doc.aabb_mm.is_valid() {
                    (
                        Some([doc.aabb_mm.min.x, doc.aabb_mm.min.y, doc.aabb_mm.min.z]),
                        Some([doc.aabb_mm.max.x, doc.aabb_mm.max.y, doc.aabb_mm.max.z]),
                    )
                } else {
                    (None, None)
                };
                details.push(ModelDetailJson {
                    id: entry.id.clone(),
                    role: entry.role,
                    path: entry.path.clone(),
                    sha256: entry.sha256.clone(),
                    unit_override: entry.unit_override,
                    transform: entry.transform,
                    solid_bodies: doc.bodies.len(),
                    mesh_bodies: doc.meshes.len(),
                    bodies,
                    aabb_min_mm,
                    aabb_max_mm,
                    load_error: None,
                });
            }
            Err(err) => {
                details.push(ModelDetailJson {
                    id: entry.id.clone(),
                    role: entry.role,
                    path: entry.path.clone(),
                    sha256: entry.sha256.clone(),
                    unit_override: entry.unit_override,
                    transform: entry.transform,
                    solid_bodies: 0,
                    mesh_bodies: 0,
                    bodies: Vec::new(),
                    aabb_min_mm: None,
                    aabb_max_mm: None,
                    load_error: Some(err),
                });
            }
        }
    }

    if args.json {
        print_json(&ListModelsJson {
            project_name: proj.project_name.clone(),
            model_count: details.len(),
            models: details,
        })?;
    } else {
        crate::cli_println!(
            "=== Project Models: '{}' ({}) ===",
            proj.project_name,
            details.len()
        );
        for m in &details {
            crate::cli_println!(
                "  [{}] ({:?}) {} — {} solid(s), {} mesh(es)",
                m.id,
                m.role,
                m.path,
                m.solid_bodies,
                m.mesh_bodies
            );
            if m.bodies.len() > 1 {
                for b in &m.bodies {
                    crate::cli_println!(
                        "      Body [{}] '{}' ({} faces, {} edges): X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}] Z=[{:.2}..{:.2}] mm",
                        b.id,
                        b.name,
                        b.faces,
                        b.edges,
                        b.aabb_min_mm[0],
                        b.aabb_max_mm[0],
                        b.aabb_min_mm[1],
                        b.aabb_max_mm[1],
                        b.aabb_min_mm[2],
                        b.aabb_max_mm[2],
                    );
                }
            }
            if let Some(ref err) = m.load_error {
                crate::cli_println!("      [LOAD ERROR] {err}");
            }
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_edit_model(
    args: ProjectEditModelArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut session = ProjectSession::open_from_path(&args.project)?;
    let raw = args.id.trim();
    let model_idx = session
        .doc()
        .models
        .iter()
        .position(|m| m.id.eq_ignore_ascii_case(raw))
        .or_else(|| {
            raw.parse::<usize>()
                .ok()
                .filter(|&i| i < session.doc().models.len())
        })
        .ok_or_else(|| format!("model '{raw}' not found in project"))?;

    let role = match args.role.as_deref() {
        Some(r) => match r.trim().to_ascii_lowercase().as_str() {
            "part" => Some(ModelRole::Part),
            "fixture" => Some(ModelRole::Fixture),
            other => {
                return Err(
                    format!("invalid --role '{other}'; expected 'part' or 'fixture'").into(),
                );
            }
        },
        None => None,
    };
    let unit_override = match args.mesh_units.as_deref() {
        Some(raw_units) => {
            if raw_units.trim().eq_ignore_ascii_case("none") {
                Some(None)
            } else {
                Some(parse_mesh_unit_override(raw_units)?)
            }
        }
        None => None,
    };

    let CommandOutcome::ModelMetadataUpdated {
        model_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute(ProjectCommand::UpdateModelMetadata {
        model_idx,
        role,
        unit_override,
        undo_label: Some("CLI Edit Model Metadata".to_string()),
    })?
    else {
        return Err("unexpected command outcome for UpdateModelMetadata".into());
    };
    let dest = args.output.unwrap_or_else(|| args.project.clone());
    session.save_to_path(&dest, args.project.parent())?;
    let entry = &session.doc().models[model_idx];

    if args.json {
        #[derive(Serialize)]
        struct EditModelJson {
            model_index: usize,
            id: String,
            role: ModelRole,
            #[serde(skip_serializing_if = "Option::is_none")]
            unit_override: Option<chip_cad::MeshUnitKind>,
            changed: bool,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&EditModelJson {
            model_index: model_idx,
            id: model_id,
            role: entry.role,
            unit_override: entry.unit_override,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated model '{}' (role={:?}, unit_override={:?}, changed={changed}) -> {}",
            model_id,
            entry.role,
            entry.unit_override,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_remove_model(
    args: ProjectRemoveModelArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut session = ProjectSession::open_from_path(&args.project)?;
    let CommandOutcome::ModelRemoved {
        model_id,
        remaining_models,
        ..
    } = session.execute(ProjectCommand::RemoveModel { model_id: args.id })?
    else {
        return Err("unexpected command outcome for RemoveModel".into());
    };
    let dest = args.output.unwrap_or_else(|| args.project.clone());
    session.save_to_path(&dest, args.project.parent())?;

    if args.json {
        #[derive(Serialize)]
        struct RemoveModelJson {
            removed_id: String,
            remaining_models: usize,
            output_path: String,
        }
        print_json(&RemoveModelJson {
            removed_id: model_id,
            remaining_models,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!("Removed model '{}' from {}", model_id, dest.display());
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_project_save(args: ProjectSaveArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut opened = ProjectSession::open_or_chipz(&args.project)?;
    let prev_schema = opened.session.doc().schema_version;
    let old_dir = opened.dir.clone();
    let dest = args.output.unwrap_or_else(|| args.project.clone());
    opened.session.save_to_path(&dest, old_dir.as_deref())?;
    let proj = opened.session.doc();

    if args.json {
        #[derive(Serialize)]
        struct SaveJson {
            previous_schema_version: u32,
            schema_version: u32,
            output_path: String,
        }
        print_json(&SaveJson {
            previous_schema_version: prev_schema,
            schema_version: proj.schema_version,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Saved canonical project '{}' (schema v{} -> v{}) to {}",
            proj.project_name,
            prev_schema,
            proj.schema_version,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
