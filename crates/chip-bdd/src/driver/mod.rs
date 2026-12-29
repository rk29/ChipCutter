//! Multi-Driver BDD Architecture (`InProcessDriver`, `CliDriver`, `GuiDriver`, `McpDriver`).
//!
//! Decouples Gherkin behavioral scenarios (`behavior/**/*.feature`) from the user-interface
//! boundary exercising ChipCutter so the exact same `.feature` files run identically across:
//! - [`DriverKind::InProcess`]: direct Rust domain crate APIs.
//! - [`DriverKind::Cli`]: real `chipcutter` CLI parser (`clap`), command dispatcher, exit codes,
//!   stdout/stderr/JSON output, and on-disk project/G-code/STL/bundle artifacts.
//! - [`DriverKind::Gui`]: headless `egui` / `wgpu` GUI interaction layer (`@gui` scenarios).
//! - [`DriverKind::Mcp`]: real `chip-mcp` JSON-RPC 2.0 `McpServer<HeadlessMcpBackend>` tool,
//!   resource, and prompt dispatch over isolated on-disk workspaces.

pub(crate) mod backplot_shared;
pub mod cam_config_commands_types;
pub mod cam_mcp_edge_coverage_types;
pub mod cli;
pub mod cli_command_coverage_types;
pub mod cross_surface_parity_types;
pub mod gui;
pub mod gui_inspector_coverage_types;
pub mod gui_shell_panels_coverage_types;
pub mod in_process;
pub(crate) mod json_dto_shared;
pub mod lifecycle_commands_types;
pub mod mcp;
pub(crate) mod mcp_shared;
pub mod measurement_queries_types;
pub mod mesh_features_vcarve_types;
pub mod models_persistence_commands_types;
pub mod nesting_patterns_types;
pub mod part_placement_types;
pub mod project_tools_sketch_commands_types;
pub mod surface_command_parity_types;
pub mod surface_types;
pub mod tapered_cutters_types;
pub mod types;
pub mod workholding_placement_commands_types;
pub use cam_mcp_edge_coverage_types::*;
pub use gui_inspector_coverage_types::*;

use std::{
    collections::BTreeMap,
    env, fmt, fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use chip_cad::{
    CadDocument, CadError, EdgeId, FaceId, MeasurementResult, MeshUnitKind, ModelTransform,
    PartKey, PickFilter,
};
use chip_cam::{
    CamError, InceptionJawMode, OperationKind, ParallelsSpec, PinWcsZDatum, ReachAnalysisResult,
    RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, SetupBlock123Spec,
    SetupModelTransform, StockTransform, VBlockSpec, VisePreset,
};
use chip_cli::CliRunOutput;
use chip_demos::SampleId;
use chip_machines::MachineDefinition;
use chip_math::{ArcPolyline2D, DVec2, DVec3, Ray3};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawConfig, TempExtractGuard, ToolpathCache,
    create_private_temp_extract_dir,
};
use chip_sketch::{
    DxfImportReport, SketchEntityEntry, SketchLayer, SketchPickHit, SketchSnapResult,
    SketchTextSpec, SvgImportReport, VectorImportUnits,
};
use chip_tools::{FusionImportError, FusionImportReport, Tool};

use crate::registry::StepError;

#[cfg(test)]
pub use backplot_shared::BackplotParseDiagObs;
pub use backplot_shared::{BackplotRunObservation, BackplotSimDiagObs, DriverBackplotRequest};
pub use cli::CliDriver;
pub use gui::GuiDriver;
pub use gui_shell_panels_coverage_types::*;
pub use in_process::InProcessDriver;
pub use mcp::McpDriver;
pub use surface_types::*;
pub use types::*;

/// Supported user-interface drivers for executing `behavior/**/*.feature` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverKind {
    /// Direct in-process Rust crate API execution (default).
    InProcess,
    /// Real `chipcutter` CLI invocation (`chip_cli::run_from_args`) over scoped disk workspaces.
    Cli,
    /// Headless `egui` / `wgpu` GUI driver exercising interactive UI controls and viewport workflows.
    Gui,
    /// Real `chip-mcp` JSON-RPC 2.0 server (`McpServer<HeadlessMcpBackend>`) over scoped workspaces.
    Mcp,
}

impl DriverKind {
    /// Ordered list of all available drivers (used by `--driver all` parity reports).
    pub const ALL: [Self; 4] = [Self::InProcess, Self::Cli, Self::Gui, Self::Mcp];

    /// Canonical lowercase CLI/env identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in-process",
            Self::Cli => "cli",
            Self::Gui => "gui",
            Self::Mcp => "mcp",
        }
    }

    /// Instantiates a fresh boxed [`BddDriver`] for this driver kind.
    #[must_use]
    pub fn create_driver(self) -> Box<dyn BddDriver> {
        match self {
            Self::InProcess => Box::new(InProcessDriver::new()),
            Self::Cli => Box::new(CliDriver::new()),
            Self::Gui => Box::new(GuiDriver::new()),
            Self::Mcp => Box::new(McpDriver::new()),
        }
    }
}

impl fmt::Display for DriverKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DriverKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "in-process" | "in_process" | "inprocess" => Ok(Self::InProcess),
            "cli" => Ok(Self::Cli),
            "gui" => Ok(Self::Gui),
            "mcp" => Ok(Self::Mcp),
            other => Err(format!(
                "invalid BDD driver `{other}` (expected `in-process`, `cli`, `gui`, or `mcp`)"
            )),
        }
    }
}

/// Driver selection parsed from `CHIP_BDD_DRIVER` or `bdd-report --driver <...>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverSelection {
    Single(DriverKind),
    All,
}

impl DriverSelection {
    /// Expands this selection into the ordered list of [`DriverKind`]s to execute.
    #[must_use]
    pub fn drivers(self) -> Vec<DriverKind> {
        match self {
            Self::Single(d) => vec![d],
            Self::All => DriverKind::ALL.to_vec(),
        }
    }
}

impl fmt::Display for DriverSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Single(d) => d.fmt(f),
            Self::All => f.write_str("all"),
        }
    }
}

impl FromStr for DriverSelection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let norm = s.trim().to_ascii_lowercase();
        if norm == "all" {
            Ok(Self::All)
        } else {
            DriverKind::from_str(&norm).map(Self::Single)
        }
    }
}

/// Reads `CHIP_BDD_DRIVER` (defaulting to [`DriverSelection::Single(DriverKind::InProcess)`]).
pub fn configured_driver_selection() -> Result<DriverSelection, String> {
    match env::var("CHIP_BDD_DRIVER") {
        Ok(raw) if !raw.trim().is_empty() => DriverSelection::from_str(&raw),
        _ => Ok(DriverSelection::Single(DriverKind::InProcess)),
    }
}

/// Helper for returning a uniform [`StepError::UnsupportedByDriver`].
#[must_use]
pub fn unsupported(driver: DriverKind, action: impl Into<String>) -> StepError {
    StepError::UnsupportedByDriver {
        driver,
        action: action.into(),
    }
}

/// Helper for returning a uniform [`StepError::NotApplicableToDriver`] for behaviors that
/// permanently belong to a different interface surface (e.g., pointer/viewport GUI interactions
/// under [`DriverKind::Cli`], or CLI-only build flags under [`DriverKind::Gui`]).
#[must_use]
pub fn not_applicable(driver: DriverKind, action: impl Into<String>) -> StepError {
    StepError::NotApplicableToDriver {
        driver,
        action: action.into(),
    }
}

/// Scoped temporary workspace pool shared by filesystem-backed BDD drivers ([`CliDriver`],
/// [`GuiDriver`]). Every directory allocated through [`Self::alloc_dir`] is tracked by a
/// [`TempExtractGuard`] and automatically cleaned up when the owning driver is dropped.
#[derive(Debug, Default)]
pub(crate) struct TempWorkspacePool {
    guards: Vec<TempExtractGuard>,
}

impl TempWorkspacePool {
    /// Allocates a fresh private temporary directory with `prefix` and registers it for cleanup.
    pub(crate) fn alloc_dir(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = create_private_temp_extract_dir(prefix).map_err(|e| {
            StepError::Execution(format!("create private temp dir '{prefix}': {e}"))
        })?;
        self.guards.push(TempExtractGuard::new(dir.clone()));
        Ok(dir)
    }

    /// Writes `bytes` to `dir.join(rel)`, creating parent directories as needed, and returns the
    /// resulting file path.
    pub(crate) fn write_file(dir: &Path, rel: &str, bytes: &[u8]) -> Result<PathBuf, StepError> {
        let path = dir.join(rel);
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                StepError::Execution(format!("create dir '{}': {e}", parent.display()))
            })?;
        }
        fs::write(&path, bytes)
            .map_err(|e| StepError::Execution(format!("write file '{}': {e}", path.display())))?;
        Ok(path)
    }

    /// Number of tracked temporary workspaces currently owned by this pool.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.guards.len()
    }
}

/// Returns `true` when `project` has multiple `ModelRole::Part` models or any Setup with explicit
/// `part_placements`, requiring multi-part composition (`compose_setup_cad_document`).
#[must_use]
pub(crate) fn project_uses_multimodel_composition(project: &ProjectDocument) -> bool {
    project.models.iter().filter(|m| m.role.is_part()).count() > 1
        || project.setups.iter().any(|s| !s.part_placements.is_empty())
}

/// Parses every `ModelRole::Part` model in `project` whose `path` is present in `files` into a
/// `model_id -> CadDocument` map (applying each `ModelEntry`'s `unit_override` and `transform`).
pub(crate) fn load_part_cads_from_files(
    project: &ProjectDocument,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut out = BTreeMap::new();
    for entry in &project.models {
        if !entry.role.is_part() {
            continue;
        }
        let bytes = files
            .get(&entry.path)
            .or_else(|| {
                let fname = Path::new(&entry.path).file_name()?.to_str()?;
                files.get(fname)
            })
            .ok_or_else(|| {
                StepError::MissingState(format!(
                    "model file '{}' for part '{}' not found in BddWorld.model_files",
                    entry.path, entry.id
                ))
            })?;
        let mut doc = chip_cad::load_model_bytes_cad_doc(&entry.path, bytes, entry.unit_override)
            .map_err(|e| {
            StepError::Execution(format!("load part '{}' ('{}'): {e}", entry.id, entry.path))
        })?;
        if !entry.transform.is_identity() {
            doc = doc.transformed(&entry.transform);
        }
        out.insert(entry.id.clone(), doc);
    }
    Ok(out)
}

/// Parses every `ModelRole::Fixture` model in `project` whose `path` is present in `files` into a
/// `model_id -> CadDocument` map (applying each `ModelEntry`'s `unit_override` and `transform`).
pub(crate) fn load_fixture_cads_from_files(
    project: &ProjectDocument,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut out = BTreeMap::new();
    for entry in project.fixture_models() {
        let Some(bytes) = files.get(&entry.path).or_else(|| {
            let fname = Path::new(&entry.path).file_name()?.to_str()?;
            files.get(fname)
        }) else {
            continue;
        };
        let mut doc = chip_cad::load_model_bytes_cad_doc(&entry.path, bytes, entry.unit_override)
            .map_err(|e| {
            StepError::Execution(format!(
                "load fixture '{}' ('{}'): {e}",
                entry.id, entry.path
            ))
        })?;
        if !entry.transform.is_identity() {
            doc = doc.transformed(&entry.transform);
        }
        out.insert(entry.id.clone(), doc);
    }
    Ok(out)
}

/// Domain-action driver interface separating Gherkin step logic from the UI surface under test.
pub trait BddDriver {
    /// Returns the concrete [`DriverKind`] of this driver.
    fn kind(&self) -> DriverKind;

    /// Verifies this driver supports interactive GUI steps (supported by `InProcess` and `Gui`).
    fn require_gui(&mut self, action: &str) -> Result<(), StepError>;

    /// Opens an isolated headless desktop GUI session (`egui::Context` + `ChipCutterApp`) for
    /// `@gui` scenarios, returning [`StepError::NotApplicableToDriver`] on non-GUI drivers.
    fn open_desktop_session(
        &mut self,
        _theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        Err(unsupported(self.kind(), "open_desktop_session"))
    }

    /// Opens an isolated headless desktop GUI session starting in the zero-tab Welcome View
    /// (`ChipCutterApp::new_headless_welcome`), returning [`StepError::NotApplicableToDriver`] on
    /// non-GUI drivers.
    fn open_welcome_desktop_session(
        &mut self,
        _theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only zero-tab Welcome View desktop session",
        ))
    }

    /// Materializes a built-in catalog sample project onto disk at `dest` via a headless desktop
    /// session without leaking secondary `ChipCutterApp` construction into step modules.
    fn export_catalog_sample_project_file(
        &mut self,
        _sample_id: SampleId,
        _dest: &Path,
    ) -> Result<(), StepError> {
        Err(unsupported(
            self.kind(),
            "export_catalog_sample_project_file",
        ))
    }

    /// Verifies this driver supports direct in-process-only domain steps (supported by `InProcess`).
    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError>;

    /// Imports/inspects a valid STEP model into a project.
    fn import_step(&mut self, file_name: &str, step_bytes: &[u8])
    -> Result<CadDocument, StepError>;

    /// Attempts to import/inspect a STEP file on disk that may be empty or malformed.
    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError>;

    /// Reloads a revised STEP model into `project`, returning the updated `CadDocument` and
    /// [`CadReloadReport`].
    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError>;

    /// Imports a triangle mesh (`.stl`/`.obj`/`.3mf`) with optional unit override.
    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError>;

    /// Applies a non-destructive [`ModelTransform`] to a saved CAD model file on disk.
    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError>;

    /// Imports a DXF drawing with unit override and gap-healing join tolerance.
    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError>;

    /// Imports an SVG artwork with the configured pixel DPI.
    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError>;

    /// Adds parametric vise, toe clamp, spoilboard, and fixture-role model to `project` and validates.
    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError>;

    /// Runs the Flip-Jig Wizard on `project.setups[0]`.
    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError>;

    /// Runs the Auto Soft-Jaw Wizard on `project.setups[0]`.
    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError>;

    /// Validates a project (optionally against a project directory, CAD doc, or machine override).
    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError>;

    /// Runs physics-backed Machinability Advisor analysis on `project` against `machine`.
    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError>;

    /// Opens/validates a saved `.chip.toml` file (legacy migration or invalid/future error check).
    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError>;

    /// Runs single-setup stock simulation.
    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError>;

    /// Runs multi-setup stock simulation across all setups (preserving volumetric carryover chains).
    fn simulate_all_setups(
        &mut self,
        req: DriverAllSetupsSimRequest<'_>,
    ) -> Result<Vec<DriverSimResult>, StepError>;

    /// Posts G-code for a single setup using the requested post profile.
    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError>;

    /// Executes `chipcutter build <project_path> -o <output_dir>` directly against disk artifacts.
    fn run_cli_build_on_disk(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError>;

    /// Packs a saved project directory into a `.chipz` bundle and unpacks it into `extract_dir`.
    fn pack_and_unpack_bundle(
        &mut self,
        project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError>;

    /// Attempts to unpack an unsafe or corrupted `.chipz` archive into `extract_dir`.
    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError>;

    /// Imports a Fusion 360 `.json` or `.tools` tool library.
    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError>;

    /// Generates toolpaths in parallel for a project (or filtered setup/operation) and populates `cache`.
    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError>;

    /// Suppresses an operation by ID within `project.setups[setup_idx]`.
    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError>;

    /// Edits an operation's max axial stepdown (`mm`) and returns invalidated operation IDs (including Rest DAG dependents).
    fn edit_operation_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError>;

    /// Measures a single cylindrical B-Rep bore face on `cad_doc`.
    fn measure_single_bore(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError>;

    /// Measures center-to-center pitch and minimum wall thickness between two cylindrical bore faces.
    fn measure_bore_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError>;

    /// Measures gap or dihedral angle between two planar B-Rep faces.
    fn measure_face_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError>;

    /// Analyzes minimum internal radii, blocked holes/slots, and flute/stickout reach for `tool` in `setup_idx`.
    fn analyze_tool_reach(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError>;

    /// Runs Machinability Advisor check + fix (`--all` when `apply_all` is true) and reloads `project`.
    fn apply_machinability_fixes(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError>;

    /// Evaluates coupled SFM/RPM/chipload/feed kinematics and radial chip thinning.
    fn calculate_feeds_and_speeds(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError>;

    /// Matches the best cutting preset on `tool` for workpiece material `material_id` (with family fallback).
    fn match_material_preset(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError>;

    /// Executes an atomic post-profile store action (clone, edit, or delete) inside `config_dir`.
    fn run_post_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError>;

    /// Lists all available post-processor profiles (built-ins + custom profiles in `config_dir`).
    fn list_post_profiles(&mut self, config_dir: &Path) -> Result<Vec<PostProfile>, StepError>;

    /// Executes an atomic machine-profile store action (clone, edit, or delete) inside `config_dir`.
    fn run_machine_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError>;

    /// Lists all available machine profiles (built-ins + custom profiles in `config_dir`).
    fn list_machine_profiles(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError>;

    /// Authors a stock-linked parametric sketch with perimeter rectangle and bolt circle pattern.
    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError>;

    /// Toggles `is_construction` on a sketch entity and rebuilds regions.
    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError>;

    /// Extracts 2.5D CAM features from a sketch against `setup_idx` (validating spindle-axis alignment).
    fn extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<Result<(), CamError>, StepError>;

    /// Adds a typography entity (outline TrueType or single-line Hershey) to `sketch_id`, rebuilds regions,
    /// and returns evaluated stroke polylines.
    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError>;

    /// Links a shared keep-out region to the specified operation IDs in `setup_idx`.
    fn link_shared_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError>;

    /// Adds a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps
    /// to `project.setups[setup_idx]`, optionally verifying rejection of incompatible hole slots.
    fn add_fixture_plate_with_hardware(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError>;

    /// Configures probed dowel-pin WCS (either anchoring WCS to `(fixture_id, pin_id, z_datum)` or
    /// preserving Part/Stock Center WCS with an active reference pin) and `emit_probe_datum_macro`,
    /// returning the resolved [`DriverProbedPinDatum`].
    fn set_probed_pin_wcs(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError>;

    /// Runs the Vise-to-Fixture-Plate Dowel Flip Wizard on `project.setups[setup_idx]` and applies
    /// the resulting multi-setup plan to `project`.
    fn run_fixture_plate_flip_wizard(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError>;

    /// Adds a built-in 4th-axis rotary module fixture to `project.setups[setup_idx]`.
    /// When `chuck_override` / `jaw_override` are `None`, preserves the preset defaults.
    #[allow(clippy::too_many_arguments)]
    fn add_rotary_module_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError>;

    /// Adds a catalog machinist vise preset (`Generic` or `InceptionLowProfile` with selectable
    /// reversible jaw mode) to `project.setups[setup_idx]`.
    fn add_vise_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError>;

    /// Adds a parametric precision V-block fixture (`VBlockSpec`) to `project.setups[setup_idx]`.
    fn add_vblock_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError>;

    /// Adds a matched pair of machinist parallels (`ParallelsSpec`) to `project.setups[setup_idx]`.
    fn add_parallels_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError>;

    /// Adds precision 1-2-3 setup blocks (`SetupBlock123Spec`) to `project.setups[setup_idx]`.
    fn add_block123_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError>;

    /// Resolves a built-in or user machine profile by canonical ID or alias (e.g., `"makera-z1"`).
    fn resolve_machine_profile(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError>;

    /// Applies an independent per-setup `SetupModelTransform` to `project.setups[setup_idx]`.
    fn set_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError>;

    /// Reverts the last model-pose edit on `project.setups[setup_idx]` (via `UndoHistory` /
    /// GUI `undo_headless` / CLI `setup set-model-pose --reset`).
    fn revert_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError>;

    /// Applies a `StockTransform` (rotation + translation) to `project.setups[setup_idx]`.
    fn set_setup_stock_transform(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError>;

    /// Saves `project` to a `.chip.toml` file on disk and reloads it through the driver surface.
    fn save_and_reload_project(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError>;

    /// Creates a project for `machine_id` and `material_id` and adds `op_kinds` so each newly
    /// added operation auto-matches the active workpiece material preset.
    fn create_project_and_add_ops_for_material(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError>;

    /// Sets `project`'s workpiece material to `material_id` and, when `apply_matching_presets`
    /// is `true`, updates unmatched operations to match while preserving manual overrides.
    fn apply_workpiece_material_presets(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError>;

    /// Undoes the last project edit recorded by this driver (`UndoHistory` / GUI `undo_headless`),
    /// or restores `fallback_snapshot` through `chipcutter project save` on stateless CLI runs.
    fn undo_last_project_edit(
        &mut self,
        project: &mut ProjectDocument,
        fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError>;

    /// Runs `advisor check` on `project` against `machine` independent of structural CAD/sketch validation.
    fn check_machinability_advisor(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError>;

    /// Materializes a physics-derived cutting preset onto `project.setups[setup_idx].operations[op_idx]`'s
    /// cutter for the active workpiece material, assigns it to the operation, and returns the saved preset ID.
    fn materialize_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError>;

    /// Registers `custom_tool` in the isolated user Global Tool Library under `config_dir` and
    /// returns catalog views prioritized for each machine ID in `machine_ids`.
    fn register_and_list_global_tools(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError>;

    /// Optionally switches `project` to `switch_machine_id`, adds a new operation of `op_kind`
    /// with ID `op_id`, and assigns `tool_id` from the Global Tool Library under `config_dir`.
    #[allow(clippy::too_many_arguments)]
    fn assign_global_tool_to_new_op(
        &mut self,
        project: &mut ProjectDocument,
        config_dir: &Path,
        custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError>;

    /// Executes an ordered sequence of `(tool_name, arguments)` MCP calls over this driver's native
    /// MCP transport (`InProcess`: direct `McpServer`, `Cli`: standalone HTTP server + optional
    /// `chipcutter validate`, `Gui`: embedded `ChipCutterApp` HTTP MCP server).
    fn run_mcp_tool_sequence(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, serde_json::Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<serde_json::Value>, StepError>;

    /// Probes MCP HTTP transport security rejections (unauthenticated `0.0.0.0` bind refusal,
    /// missing/wrong bearer token `401`, cross-origin `403`, and untouched project state).
    fn probe_mcp_security_rejections(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError>;

    /// Applies an authorized MCP edit with a valid bearer token and exercises Undo/rollback over
    /// this driver's native MCP surface.
    fn apply_authorized_mcp_edit_and_undo(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError>;

    /// Updates a specific part model or STEP solid body's inclusion and/or rigid SE(3) placement on
    /// `project.setups[setup_idx]` (`InProcess`: `seed_setup_part_placements` + `apply_setup_part_placement`,
    /// `Cli`: `chipcutter setup set-part-pose`, `Gui`: `set_setup_part_pose_headless`).
    fn set_setup_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        part_key: &PartKey,
        included: Option<bool>,
        transform: Option<SetupModelTransform>,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError>;

    /// Reloads a specific part model (`model_id`) in a multi-model project with revised CAD bytes,
    /// rebinding only operations targeting `model_id` without disturbing untouched sibling models
    /// (`InProcess`: `rebind_project_to_reloaded_cad`, `Cli`: `chipcutter reload-step --model`,
    /// `Gui`: `reload_part_model_headless`).
    fn reload_project_model(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError>;

    /// Attempts to pack `project_path` into `archive_path`, enforcing `allow_external_assets`.
    fn attempt_pack_bundle(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError>;

    /// Appends a sketch entity (`Slot`, `RegularPolygon`, `Polyline`, `PointPattern`, etc.) to
    /// `sketch_id` and rebuilds planar regions.
    fn author_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<(), StepError>;

    /// Translates `entity_id` inside `sketch_id` by `(dx_mm, dy_mm)` and rebuilds planar regions.
    fn move_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), StepError>;

    /// Removes `entity_id` from `sketch_id` and rebuilds planar regions.
    fn remove_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
    ) -> Result<(), StepError>;

    /// Attempts to add a typography entity (supporting custom `.ttf` files and returning structured
    /// domain errors on corrupt font files).
    fn attempt_add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError>;

    /// Materializes and opens a built-in catalog sample or tutorial through this driver surface.
    fn load_builtin_sample(&mut self, sample_id: SampleId)
    -> Result<DriverLoadedSample, StepError>;

    /// Measures a B-Rep edge length, cylindrical bore-to-planar-face clearance, and a snapped
    /// mesh-hit point pair on `cad_doc`.
    #[allow(clippy::too_many_arguments)]
    fn measure_entity_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        edge_id: EdgeId,
        bore_face_id: FaceId,
        plane_face_id: FaceId,
        mesh_p1: DVec3,
        mesh_p2: DVec3,
    ) -> Result<DriverExtendedMeasurements, StepError>;

    /// Runs simulation and scrubs checkpoints at `scrub_fractions` (and, when
    /// `scrub_crash_timestamp` is true, at the first critical diagnostic timestamp of `req`)
    /// to verify monotonic volume reduction and exact cursor sync.
    fn scrub_simulation_timeline(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<DriverTimelineScrubReport, StepError>;

    /// Executes standalone G-code backplot verification through this driver's native surface
    /// (`InProcess`: `run_gcode_backplot`, `Cli`: `chipcutter verify-gcode --json`,
    /// `Gui`: `ChipCutterApp::open_gcode_backplot_file`, `Mcp`: `verify_gcode` tool).
    fn run_standalone_backplot(
        &mut self,
        req: &DriverBackplotRequest<'_>,
    ) -> Result<BackplotRunObservation, StepError>;

    /// Attempts to open or verify an invalid/oversized G-code file on disk through this driver,
    /// returning `Some(error_message)` when rejected or `None` if accepted.
    fn attempt_open_invalid_gcode_file(&mut self, path: &Path)
    -> Result<Option<String>, StepError>;

    /// Probes default standalone read-only MCP write-gating through this driver, returning whether
    /// read-only catalog inspection succeeded, mutating writes were blocked, and `--allow-write`
    /// guidance was surfaced.
    fn probe_standalone_mcp_readonly_mode(
        &mut self,
        config_dir: &Path,
    ) -> Result<DriverMcpReadonlyProbeOutcome, StepError>;

    /// Snaps a 2D sketch cursor coordinate against `sketch` (`InProcess` and `Gui`; returns
    /// `NotApplicableToDriver` on `Cli` and `Mcp`).
    fn snap_sketch_point_2d(
        &mut self,
        sketch: &SketchLayer,
        query_xy: DVec2,
        stock_xy_bounds: Option<chip_math::Aabb2>,
        projected_cad_points: &[DVec2],
        snap_radius_mm: f64,
        grid_step_mm: Option<f64>,
    ) -> Result<SketchSnapResult, StepError>;

    /// Picks a 2D sketch entity or closed region at `query_xy` (`InProcess` and `Gui`; returns
    /// `NotApplicableToDriver` on `Cli` and `Mcp`).
    fn pick_sketch_entity_2d(
        &mut self,
        sketch: &SketchLayer,
        query_xy: DVec2,
        edge_tol_mm: f64,
        prefer_regions: bool,
    ) -> Result<Option<SketchPickHit>, StepError>;

    /// Performs filtered 3D viewport ray-picking (`CadPicker::pick` + `pick_surface_normal`).
    /// Applicable to `InProcess` and `Gui`; returns `NotApplicableToDriver` on `Cli` and `Mcp`.
    fn pick_cad_entity(
        &mut self,
        _cad_doc: &CadDocument,
        _ray: Ray3,
        _mm_per_pixel: f64,
        _filter: PickFilter,
    ) -> Result<DriverCadPickOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "interactive 3D viewport picking",
        ))
    }

    /// Expands a 3D CAD selection along connected edges, coplanar faces, matching-diameter holes,
    /// or coaxial bores. Applicable to `InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`.
    fn expand_cad_topology(
        &mut self,
        _cad_doc: &CadDocument,
        _req: &DriverTopologyExpandRequest,
    ) -> Result<DriverTopologyExpandOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "interactive 3D topology selection expansion",
        ))
    }

    /// Measures vertex-to-vertex, point-to-plane, and coaxial-bore-alignment pairs plus formatted
    /// copyable readouts across all 4 drivers (`p45-m3`).
    #[allow(clippy::too_many_arguments)]
    fn measure_extended_pair_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        v1_edge: EdgeId,
        v1_hint: DVec3,
        v2_edge: EdgeId,
        v2_hint: DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<DriverExtendedPairMeasureOutcome, StepError>;

    /// Runs asynchronous background `JobDispatcher` generation for `setup_idx` and observes staged
    /// progress until completion (`InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`).
    fn run_background_generation(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _setup_filter: Option<usize>,
    ) -> Result<DriverBackgroundGenOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "asynchronous background JobDispatcher progress polling",
        ))
    }

    /// Starts asynchronous background `JobDispatcher` generation for `setup_idx` and cancels it
    /// mid-flight (`InProcess` and `Gui`; `NotApplicableToDriver` on `Cli`/`Mcp`).
    fn start_and_cancel_background_generation(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _setup_idx: usize,
    ) -> Result<DriverBackgroundCancelOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "asynchronous background JobDispatcher cancellation",
        ))
    }

    /// Reorders sketches and operations in `project` and verifies deterministic persistence across
    /// all 4 drivers (`p45-m3`).
    fn reorder_project_sketches_and_ops(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError>;

    /// Batch-exports G-code files for every setup in `project` into `output_dir` across all 4
    /// drivers (`p45-m3`).
    fn export_all_setups_gcode(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
        output_dir: &Path,
    ) -> Result<DriverBatchExportOutcome, StepError>;

    /// Promotes an operation's local keep-out selections into a project-level shared keep-out.
    fn promote_local_keepout_to_shared(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _op_idx: usize,
    ) -> Result<String, StepError> {
        Err(not_applicable(
            self.kind(),
            "promote local keep-out to shared region",
        ))
    }

    /// Detaches a linked shared keep-out region back into independent local selections on an op.
    fn detach_shared_keepout_to_local(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _op_idx: usize,
        _shared_id: &str,
    ) -> Result<bool, StepError> {
        Err(not_applicable(
            self.kind(),
            "detach shared keep-out back to local selections",
        ))
    }

    /// Updates a dowel pin and clamp on a modular fixture plate.
    fn update_fixture_plate_hardware(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _fixture_idx: usize,
        _updated_pin: chip_cam::FixturePlatePin,
        _updated_clamp: chip_cam::FixturePlateClamp,
    ) -> Result<(bool, bool), StepError> {
        Err(not_applicable(
            self.kind(),
            "update modular fixture plate pin and clamp",
        ))
    }

    /// Removes a hardware item (pin or clamp) by ID from a modular fixture plate.
    fn remove_fixture_plate_hardware(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _fixture_idx: usize,
        _remove_hardware_id: &str,
    ) -> Result<bool, StepError> {
        Err(not_applicable(
            self.kind(),
            "remove modular fixture plate hardware",
        ))
    }

    /// Generates all dirty setups in `project` through this driver's native `generate_project`
    /// implementation, updating `cache` and operation statuses cleanly.
    #[allow(clippy::too_many_arguments)]
    fn generate_project_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cache: &mut ToolpathCache,
        cad_revision: u64,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        self.generate_project(DriverGenerateRequest {
            project,
            cad_doc,
            cad_revision,
            cache,
            model_bytes,
            extra_model_files,
            setup_filter: None,
            op_filter: None,
        })
    }

    // ── CLI-Surface-Scoped Operations (default: NotApplicableToDriver; implemented on CliDriver) ──

    /// Executes a single focused CLI parity action (`<= 5` CLI invocations per action).
    fn cli_run_parity_action(
        &mut self,
        _action: CliParityAction<'_>,
    ) -> Result<CliParityOutcome, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only subcommand parity action",
        ))
    }

    /// Runs one human-readable (non-`--json`) CLI inspection command (`inspect`, `setup-inspect`,
    /// `op-inspect`, `measure`, or `validate`).
    fn cli_run_human_inspect_cmd(
        &mut self,
        _cmd: crate::steps::params::CliHumanInspectCmd,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only human-readable inspection terminal output",
        ))
    }

    /// Runs one human-readable (non-`--json`) CLI shop-catalog command (`tools-list`,
    /// `machines-list`, `posts-list`, `materials-list`, or `samples-list`).
    fn cli_run_human_catalog_cmd(
        &mut self,
        _cmd: crate::steps::params::CliHumanCatalogCmd,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only human-readable catalog terminal output",
        ))
    }

    /// Runs one human-readable (non-`--json`) CLI execution command (`generate`, `sim`,
    /// `advisor`, `verify-gcode`, or `post`).
    fn cli_run_human_pipeline_cmd(
        &mut self,
        _cmd: crate::steps::params::CliHumanPipelineCmd,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _gcode_text: Option<&str>,
    ) -> Result<CliHumanOutputRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only human-readable execution terminal output",
        ))
    }

    /// Runs one negative CLI error-exit case and returns its non-zero status and stdout/stderr.
    fn cli_run_error_case(
        &mut self,
        _case: crate::steps::params::CliErrorCase,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliErrorExitRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only negative error exit verification",
        ))
    }

    /// Runs `workholding add-model` + `workholding list` in human-readable mode and updates `project`.
    fn cli_add_custom_fixture_model(
        &mut self,
        _project: &mut ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _fixture_path: &Path,
    ) -> Result<CliCustomFixtureLifecycleCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only workholding add-model command",
        ))
    }

    /// Runs `workholding remove` in human-readable mode and updates `project` + `capture`.
    fn cli_remove_workholding_fixture(
        &mut self,
        _project: &mut ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
        _capture: &mut CliCustomFixtureLifecycleCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "CLI-only workholding remove command",
        ))
    }

    // ── MCP-Surface-Scoped Operations (default: NotApplicableToDriver; implemented on McpDriver) ──

    /// Executes a single focused MCP tool surface action (`<= 5` tool calls per action).
    fn mcp_run_surface_action(
        &mut self,
        _action: McpSurfaceAction,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        Err(not_applicable(self.kind(), "MCP-only tool surface action"))
    }

    /// Reads MCP static or parameterized setup/operation resources via `resources/list` + `resources/read`.
    fn mcp_read_resources(
        &mut self,
        _kind: crate::steps::params::McpResourceKind,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _acc: &mut McpResourcesCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only resource catalog surface",
        ))
    }

    /// Lists and resolves all 4 guided machining MCP prompts via `prompts/list` + `prompts/get`.
    fn mcp_get_guided_prompts(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpPromptsCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only guided prompt surface",
        ))
    }

    /// Probes read-only write-gate refusal and workspace path-confinement rejections.
    fn mcp_probe_readonly_security_and_escapes(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpReadOnlySecurityCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only read-only security and workspace confinement surface",
        ))
    }

    /// Sends read-only inspection queries over `serve_stdio_with_io` newline-delimited JSON-RPC.
    fn mcp_run_readonly_stdio_queries(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpStdioTransportCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only stdio JSON-RPC transport surface",
        ))
    }

    /// Starts a live loopback HTTP MCP server (`start_http_server_with_hooks`) backed by `project`.
    fn mcp_http_start_server(
        &mut self,
        _project: &ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _idle_ttl_ms: u64,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only loopback HTTP server session lifecycle",
        ))
    }

    /// Connects multiple HTTP MCP clients with distinct identities (including `User-Agent` hint)
    /// and captures the active `McpSessionsSnapshot`.
    fn mcp_http_connect_clients(
        &mut self,
        _identities: &[(&str, Option<&str>, Option<&str>)],
    ) -> Result<McpHttpMultiSessionCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP multi-session tracking",
        ))
    }

    /// Explicitly terminates `session_id` via `DELETE /mcp` and updates `capture`.
    fn mcp_http_disconnect_session(
        &mut self,
        _session_id: &str,
        _capture: &mut McpHttpMultiSessionCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP DELETE session teardown",
        ))
    }

    /// Waits past `session_idle_ttl` and captures the post-expiry active session count.
    fn mcp_http_expire_idle_session(
        &mut self,
        _session_id: &str,
        _original_client_name: &str,
        _original_client_version: Option<&str>,
        _wait_ms: u64,
    ) -> Result<McpHttpIdleExpiryCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP idle session expiry",
        ))
    }

    /// Sends a follow-up request carrying an expired `Mcp-Session-Id` and captures revived identity.
    fn mcp_http_followup_expired_session(
        &mut self,
        _session_id: &str,
        _capture: &mut McpHttpIdleExpiryCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP expired session follow-up",
        ))
    }

    /// Sends a `Transfer-Encoding: chunked` JSON-RPC request over loopback HTTP.
    fn mcp_http_send_chunked_message(
        &mut self,
        _expected_project_name: &str,
        _capture: &mut McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP chunked transfer framing",
        ))
    }

    /// Sends `GET /health`, stateless JSON-RPC `ping`, `initialize`, and `notifications/initialized`.
    fn mcp_http_send_health_ping_and_initialized(
        &mut self,
        _capture: &mut McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP health ping and initialized notification",
        ))
    }

    /// Sends one negative HTTP/protocol rejection probe (`McpHttpRejectCase`) over loopback TCP.
    fn mcp_http_send_reject_probe(
        &mut self,
        _case: crate::steps::params::McpHttpRejectCase,
    ) -> Result<McpHttpRejectRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP security/protocol rejection probes",
        ))
    }

    /// Verifies the active loopback HTTP server's `chipcutter://project/manifest` is unchanged.
    fn mcp_http_manifest_unchanged(&mut self) -> Result<bool, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only HTTP manifest integrity check",
        ))
    }

    /// Triggers one structured MCP executor/resource/prompt negative error class in read-only mode.
    fn mcp_trigger_executor_error(
        &mut self,
        _case: crate::steps::params::McpExecutorErrorCase,
    ) -> Result<McpExecutorErrorRecord, StepError> {
        Err(not_applicable(
            self.kind(),
            "MCP-only structured executor/resource/prompt negative errors",
        ))
    }

    // ── Live Desktop GUI–MCP Bridge & Offscreen Viewport Capture (`p45-m6`) ──────────────────────

    /// Seeds the open desktop workspace with an imported 3D model, a setup, and a cutting operation
    /// via `ChipCutterApp`'s headless sample-loading API.
    fn gui_mcp_seed_model_setup_and_op(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only desktop workspace seeding for live MCP bridge",
        ))
    }

    /// Queries live desktop workspace state, resources, project details, camera/visibility/focus
    /// tools, and viewport capture over loopback HTTP MCP while pumping UI frames and auditing
    /// 10-frame layout stability and ASCII glyph hygiene.
    fn gui_mcp_query_live_state_and_project(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpInspectionCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge state & project query",
        ))
    }

    /// Adds a setup operation, fixture, and keep-out region on the live desktop workspace over
    /// loopback HTTP MCP (`op_add`, `workholding_add`, `keepout_manage`).
    fn gui_mcp_add_op_fixture_keepout(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpAuthorUndoCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge authoring",
        ))
    }

    /// Invokes live desktop workspace `gui_undo_redo` (`undo`) over loopback HTTP MCP
    /// and records restored item counts in `cap`.
    fn gui_mcp_invoke_undo(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
        _cap: &mut GuiMcpAuthorUndoCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge undo",
        ))
    }

    /// Invokes live desktop workspace `gui_undo_redo` (`redo`) over loopback HTTP MCP
    /// and records re-applied item counts in `cap`.
    fn gui_mcp_invoke_redo(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
        _cap: &mut GuiMcpAuthorUndoCapture,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP bridge redo",
        ))
    }

    /// Dispatches live async `generate` and `simulate` over loopback HTTP MCP while pumping
    /// headless frames through `poll_pending_mcp_jobs` until both complete.
    fn gui_mcp_run_live_generate_and_simulate(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpAsyncPipelineCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP async generate & simulate",
        ))
    }

    /// Probes read-only inspection and modifying edit refusal against a desktop MCP server in
    /// `local-read-only` mode, also auditing bottom status bar layout stability.
    fn gui_mcp_probe_read_only_guard(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _session_id: &str,
        _auth_token: Option<&str>,
    ) -> Result<GuiMcpReadOnlyGuardCapture, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only live desktop MCP read-only guard",
        ))
    }

    /// Prepares the open desktop workspace scene for one [`ViewportCaptureScene`] variant.
    fn gui_viewport_prepare_scene(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<(), StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only 3D viewport scene preparation",
        ))
    }

    /// Captures real offscreen `wgpu` PNG snapshot(s) for `scene`, decodes the PNG output, and
    /// computes foreground coverage, color diversity, and pixel delta against a baseline render.
    fn gui_viewport_capture_scene(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<GuiViewportCaptureAudit, StepError> {
        Err(not_applicable(
            self.kind(),
            "GUI-only offscreen wgpu 3D viewport capture",
        ))
    }
    fn drive_gui_r3(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: GuiInspectorCoverageRequest,
    ) -> Result<GuiInspectorCoverageOutcome, StepError> {
        Err(not_applicable(self.kind(), "GUI-only desktop r3"))
    }
    fn gui_shell_panels_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: GuiShellPanelsRequest,
    ) -> Result<GuiShellPanelsOutcome, StepError> {
        Err(not_applicable(self.kind(), "GUI-only desktop r4"))
    }
    fn mcp_execute_edge_workflow(
        &mut self,
        _req: McpEdgeWorkflowRequest<'_>,
    ) -> Result<McpEdgeWorkflowOutcome, StepError> {
        Err(not_applicable(self.kind(), "MCP-only executor workflow"))
    }
    fn cli_run_command_coverage_action(
        &mut self,
        _action: cli_command_coverage_types::CliCommandCoverageAction,
        _project: &mut ProjectDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<cli_command_coverage_types::CliCommandCoverageOutcome, StepError> {
        Err(not_applicable(self.kind(), "CLI-only subcommand workflow"))
    }
    fn part_placement_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _req: part_placement_types::PartPlacementRequest,
    ) -> Result<part_placement_types::PartPlacementOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 46 core workflow"))
    }
    fn part_placement_gui_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: part_placement_types::PartPlacementGuiRequest,
    ) -> Result<part_placement_types::PartPlacementGuiOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 46 GUI workflow"))
    }
    fn nesting_patterns_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _req: nesting_patterns_types::NestingPatternsRequest,
    ) -> Result<nesting_patterns_types::NestingPatternsOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 47 core workflow"))
    }
    fn nesting_patterns_gui_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: nesting_patterns_types::NestingPatternsGuiRequest,
    ) -> Result<nesting_patterns_types::NestingPatternsGuiOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 47 GUI workflow"))
    }
    fn tapered_cutters_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _req: tapered_cutters_types::TaperedCuttersRequest,
    ) -> Result<tapered_cutters_types::TaperedCuttersOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 49 core workflow"))
    }
    fn tapered_cutters_gui_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: tapered_cutters_types::TaperedCuttersGuiRequest,
    ) -> Result<tapered_cutters_types::TaperedCuttersGuiOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 49 GUI workflow"))
    }
    fn cross_surface_parity_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _req: cross_surface_parity_types::CrossSurfaceParityRequest,
    ) -> Result<cross_surface_parity_types::CrossSurfaceParityOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 50 core workflow"))
    }
    fn cross_surface_parity_gui_execute(
        &mut self,
        _app: &mut chip_gui::app::ChipCutterApp,
        _ctx: &egui::Context,
        _req: cross_surface_parity_types::CrossSurfaceParityGuiRequest,
    ) -> Result<cross_surface_parity_types::CrossSurfaceParityGuiOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 50 GUI workflow"))
    }
    fn mesh_features_vcarve_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _req: mesh_features_vcarve_types::MeshFeaturesVcarveRequest,
    ) -> Result<mesh_features_vcarve_types::MeshFeaturesVcarveOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 52 core workflow"))
    }
    fn lifecycle_command_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _req: lifecycle_commands_types::LifecycleCommandRequest,
    ) -> Result<lifecycle_commands_types::LifecycleCommandOutcome, StepError> {
        Err(not_applicable(self.kind(), "Phase 53 lifecycle workflow"))
    }

    // ── Phase 54 Unified Read-Only Query & Measured Bottom-Height Command Surface ──────────────

    fn query_cad_inspection(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _model_key: Option<&str>,
        _include_topology: bool,
        _expansion_seed_face: Option<u32>,
    ) -> Result<
        Result<
            measurement_queries_types::CadModelInspectionReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_cad_inspection"))
    }

    fn query_cad_measure(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: Option<usize>,
        _target_a: measurement_queries_types::CadMeasureTargetSpec,
        _target_b: Option<measurement_queries_types::CadMeasureTargetSpec>,
    ) -> Result<
        Result<
            measurement_queries_types::CadMeasurementReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_cad_measure"))
    }

    fn query_setup_inspection(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: usize,
    ) -> Result<
        Result<
            measurement_queries_types::SetupInspectionReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_setup_inspection"))
    }

    fn query_toolpath_summary(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: usize,
        _op_idx: Option<usize>,
    ) -> Result<
        Result<
            measurement_queries_types::SetupToolpathSummaryReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_toolpath_summary"))
    }

    fn query_toolpath_inspection(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: usize,
        _op_idx: usize,
        _include_clearances: bool,
    ) -> Result<
        Result<
            measurement_queries_types::ToolpathInspectionReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_toolpath_inspection"))
    }

    fn query_simulation_metrics(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: Option<usize>,
        _include_multi_setup: bool,
        _include_surface_finish: bool,
    ) -> Result<
        Result<
            measurement_queries_types::SimulationMetricsReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_simulation_metrics"))
    }

    fn probe_simulated_stock(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: usize,
        _probe: measurement_queries_types::StockCaliperProbe,
    ) -> Result<
        Result<
            measurement_queries_types::StockCaliperReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "probe_simulated_stock"))
    }

    fn query_setup_clearances(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _setup_idx: usize,
    ) -> Result<
        Result<
            measurement_queries_types::SetupClearanceReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_setup_clearances"))
    }

    fn query_sketch_inspection(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _sketch_id: &str,
        _measure_pair: Option<(usize, usize)>,
        _setup_idx: Option<usize>,
    ) -> Result<
        Result<
            measurement_queries_types::SketchInspectionReport,
            measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_sketch_inspection"))
    }

    fn query_tool_profile(
        &mut self,
        _env: &measurement_queries_types::DriverQueryEnv<'_>,
        _tool_id: &str,
        _probe_dz_mm: &[f64],
    ) -> Result<
        Result<measurement_queries_types::ToolProfileReport, measurement_queries_types::QueryError>,
        StepError,
    > {
        Err(unsupported(self.kind(), "query_tool_profile"))
    }

    fn apply_measured_operation_bottom_height(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &ToolpathCache,
        _req: measurement_queries_types::SetOperationBottomHeightRequest,
    ) -> Result<
        Result<measurement_queries_types::CommandOutcome, measurement_queries_types::CommandError>,
        StepError,
    > {
        Err(unsupported(
            self.kind(),
            "apply_measured_operation_bottom_height",
        ))
    }

    fn undo_measured_operation_bottom_height(
        &mut self,
        _project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        Err(not_applicable(
            self.kind(),
            "undo_measured_operation_bottom_height",
        ))
    }

    /// Executes a Phase 55 Core CAM Editing command (`D1` Setup Config, `D3` Keep-Out,
    /// `D2` Operation Config/Advisor, or Undo) through this driver's native user interface.
    #[allow(clippy::too_many_arguments)]
    fn cam_config_command_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _req: cam_config_commands_types::CamConfigCommandRequest,
    ) -> Result<cam_config_commands_types::CamConfigCommandOutcome, StepError> {
        Err(unsupported(self.kind(), "cam_config_command_execute"))
    }

    /// Executes a Phase 56 Workholding / Placement command (`D4` Workholding Fixtures, Plate
    /// Hardware, & Wizards; `D5` Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet
    /// Nesting; or Undo) through this driver's native user interface.
    #[allow(clippy::too_many_arguments)]
    fn workholding_placement_command_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _req: workholding_placement_commands_types::WorkholdingPlacementCommandRequest,
    ) -> Result<workholding_placement_commands_types::WorkholdingPlacementCommandOutcome, StepError>
    {
        Err(unsupported(
            self.kind(),
            "workholding_placement_command_execute",
        ))
    }

    /// Executes a typed Project Properties, Tool Library, Material Presets, Machine Swap, or
    /// 2D Sketch command parity request (or Undo) through this driver's native user interface.
    #[allow(clippy::too_many_arguments)]
    fn project_tools_sketch_command_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _req: project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest,
    ) -> Result<project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome, StepError>
    {
        Err(unsupported(
            self.kind(),
            "project_tools_sketch_command_execute",
        ))
    }

    /// Executes a typed CAD Model Management, Associative Reload, Persistence (`D8`), or Read-Only
    /// Filtered Generation (`D9`) command parity request (or Undo) through this driver's native
    /// user interface.
    #[allow(clippy::too_many_arguments)]
    fn models_persistence_command_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _req: models_persistence_commands_types::ModelsPersistenceCommandRequest,
    ) -> Result<models_persistence_commands_types::ModelsPersistenceCommandOutcome, StepError> {
        Err(unsupported(
            self.kind(),
            "models_persistence_command_execute",
        ))
    }

    /// Executes a typed command-completeness, automation parity, canonical DTO, desktop safety
    /// gate, or machine setup library / load-time drift request through this driver's native UI.
    #[allow(clippy::too_many_arguments)]
    fn surface_command_parity_execute(
        &mut self,
        _project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _req: surface_command_parity_types::SurfaceCommandParityRequest,
    ) -> Result<surface_command_parity_types::SurfaceCommandParityOutcome, StepError> {
        Err(unsupported(self.kind(), "surface_command_parity_execute"))
    }

    /// Attempts to apply an invalid stock simulation configuration (`engine`, `backend`, or
    /// `resolution`) through the active surface (`InProcess`, `CLI`, `GUI`, `MCP`), returning
    /// `Ok(Err((code, message)))` when rejected cleanly or `Ok(Ok(()))` if erroneously accepted.
    fn apply_invalid_sim_config(
        &mut self,
        _project: &ProjectDocument,
        _setup_idx: usize,
        _model_bytes: Option<(&str, &[u8])>,
        _extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
        _fault: crate::steps::params::InvalidSimConfigFault,
    ) -> Result<Result<(), (String, String)>, StepError> {
        Err(unsupported(self.kind(), "apply_invalid_sim_config"))
    }

    /// Returns `true` iff this driver's state is eligible for pure-data `PrefixSnapshot` caching
    /// (bypassed for live loopback HTTP MCP sockets or live interactive GUI widget mutations).
    fn is_prefix_snapshot_eligible(&self) -> bool {
        true
    }

    /// Captures optional pure-data driver state alongside a [`crate::prefix_cache::PrefixSnapshot`].
    fn snapshot_driver_state(&self) -> Option<crate::prefix_cache::DriverPrefixState> {
        None
    }

    /// Restores driver state from a cached [`crate::prefix_cache::PrefixSnapshot`] (e.g.,
    /// `InProcessDriver` `UndoHistory` or `GuiDriver` hybrid scene re-install via
    /// `install_headless_scene(...)`).
    #[allow(clippy::too_many_arguments)]
    fn restore_prefix_state(
        &mut self,
        _state: Option<&crate::prefix_cache::DriverPrefixState>,
        _project: Option<&ProjectDocument>,
        _cad_doc: Option<&std::sync::Arc<CadDocument>>,
        _cad_revision: u64,
        _toolpath_cache: &ToolpathCache,
        _active_setup_idx: usize,
        _model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        Ok(())
    }
}
