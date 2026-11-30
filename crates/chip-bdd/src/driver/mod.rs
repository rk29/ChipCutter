//! Multi-Driver BDD Architecture (`InProcessDriver`, `CliDriver`, `GuiDriver`).
//!
//! Decouples Gherkin behavioral scenarios (`behavior/**/*.feature`) from the user-interface
//! boundary exercising ChipCutter so the exact same `.feature` files run identically across:
//! - [`DriverKind::InProcess`]: direct Rust domain crate APIs (all 161 scenarios).
//! - [`DriverKind::Cli`]: real `chipcutter` CLI parser (`clap`), command dispatcher, exit codes,
//!   stdout/stderr/JSON output, and on-disk project/G-code/STL/bundle artifacts.
//! - [`DriverKind::Gui`]: headless `egui` / `wgpu` GUI interaction layer (`@gui` scenarios).

pub mod cli;
pub mod gui;
pub mod in_process;

use std::{
    env, fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

use chip_cad::{CadDocument, CadError, MeshUnitKind, ModelTransform};
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::DVec2;
use chip_post::{PostOutputFile, PostProfile};
use chip_project::{
    CadReloadReport, FlipJigConfig, FlipJigPlan, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawConfig, SoftJawPlan, ToolpathCache,
};
use chip_sim::{
    SetupSimulationResult, SimDiagnostic, SimEngineKind, SimResolution, SimVerificationConfig,
};
use chip_sketch::{DxfImportReport, SvgImportReport, VectorImportUnits};
use chip_stock::StockErrorReport;
use chip_tools::{FusionImportError, FusionImportReport};

use crate::registry::StepError;

pub use cli::CliDriver;
pub use gui::GuiDriver;
pub use in_process::InProcessDriver;

/// Supported user-interface drivers for executing `behavior/**/*.feature` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverKind {
    /// Direct in-process Rust crate API execution (default).
    InProcess,
    /// Real `chipcutter` CLI invocation (`chip_cli::run_from_args`) over scoped disk workspaces.
    Cli,
    /// Headless `egui` / `wgpu` GUI driver exercising interactive UI controls and viewport workflows.
    Gui,
}

impl DriverKind {
    /// Ordered list of all available drivers (used by `--driver all` parity reports).
    pub const ALL: [Self; 3] = [Self::InProcess, Self::Cli, Self::Gui];

    /// Canonical lowercase CLI/env identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in-process",
            Self::Cli => "cli",
            Self::Gui => "gui",
        }
    }

    /// Instantiates a fresh boxed [`BddDriver`] for this driver kind.
    #[must_use]
    pub fn create_driver(self) -> Box<dyn BddDriver> {
        match self {
            Self::InProcess => Box::new(InProcessDriver),
            Self::Cli => Box::new(CliDriver::new()),
            Self::Gui => Box::new(GuiDriver),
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
            other => Err(format!(
                "invalid BDD driver `{other}` (expected `in-process`, `cli`, or `gui`)"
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

/// Driver-neutral simulation summary returned by both [`InProcessDriver`] and [`CliDriver`].
#[derive(Debug)]
pub struct DriverSimResult {
    pub carried_over_from_setup: Option<String>,
    pub initial_stock_volume_mm3: f64,
    pub starting_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub diagnostics: Vec<SimDiagnostic>,
    pub error_report: Option<StockErrorReport>,
    /// Populated by [`InProcessDriver`] for deep stock/mesh assertions (tab bridges, display mesh).
    pub full_result: Option<SetupSimulationResult>,
}

impl DriverSimResult {
    /// Wraps a full in-process [`SetupSimulationResult`].
    #[must_use]
    pub fn from_in_process(sim: SetupSimulationResult) -> Self {
        let starting_stock_volume_mm3 = sim.reconstruct_stock_at_time(0.0).compute_volume_mm3();
        Self {
            carried_over_from_setup: sim.carried_over_from_setup.clone(),
            initial_stock_volume_mm3: sim.initial_stock_volume_mm3,
            starting_stock_volume_mm3,
            remaining_stock_volume_mm3: sim.remaining_stock_volume_mm3,
            removed_volume_mm3: sim.removed_volume_mm3,
            critical_error_count: sim.critical_error_count(),
            warning_count: sim.warning_count(),
            diagnostics: sim.diagnostics.clone(),
            error_report: sim.error_report.clone(),
            full_result: Some(sim),
        }
    }
}

/// Result of reloading a revised STEP model through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverReloadOutcome {
    pub cad_doc: CadDocument,
    pub report: CadReloadReport,
}

/// Parameters for single-setup simulation through [`BddDriver::simulate_setup`].
pub struct DriverSimSetupRequest<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    pub resolution: SimResolution,
    pub engine: SimEngineKind,
    pub verify_config: SimVerificationConfig,
}

/// Parameters for posting G-code for a setup through [`BddDriver::post_project_setup`].
pub struct DriverPostRequest<'a> {
    pub project: &'a ProjectDocument,
    pub setup_idx: usize,
    pub cad_doc: &'a CadDocument,
    pub cad_revision: u64,
    pub cache: &'a ToolpathCache,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    pub post_profile: &'a PostProfile,
    pub program_stem: &'a str,
}

/// Outcome of packing and unpacking a portable `.chipz` bundle through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverBundleRoundtripOutcome {
    pub model_count: usize,
    pub custom_post_count: usize,
    pub custom_machine_count: usize,
    pub unpacked_project: ProjectDocument,
    pub extract_dir: PathBuf,
}

/// Outcome of attempting to unpack an unsafe or corrupted `.chipz` archive.
#[derive(Debug)]
pub struct DriverUnsafeBundleError {
    pub is_unsafe_path: bool,
    pub message: String,
}

/// Outcome of running the Flip-Jig Wizard through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverFlipJigOutcome {
    pub plan: Option<FlipJigPlan>,
    pub pin_centers_setup1_wcs: Vec<DVec2>,
    pub flip_axis: chip_project::FlipAxis,
    pub flip_centerline_mm: f64,
    pub min_part_clearance_mm: f64,
    pub max_symmetry_error_mm: f64,
    pub pin_sketch_entity_count: usize,
    pub setup2_flip: chip_cam::Setup,
}

/// Outcome of running the Auto Soft-Jaw Wizard through a [`BddDriver`].
#[derive(Debug)]
pub struct DriverSoftJawOutcome {
    pub plan: Option<SoftJawPlan>,
    pub machining_setup: Option<chip_cam::Setup>,
    pub pocket_sketch: Option<chip_sketch::SketchLayer>,
    pub has_both_pockets: bool,
    pub fixed_jaw_stl: Option<Vec<u8>>,
    pub movable_jaw_stl: Option<Vec<u8>>,
    pub fixed_jaw_triangle_count: usize,
    pub movable_jaw_triangle_count: usize,
}

/// Outcome of validating/opening a project file on disk (legacy migration vs corrupted/future).
#[derive(Debug)]
pub enum DriverProjectOpenOutcome {
    Loaded(Box<ProjectDocument>),
    ParseError(String),
    UnsupportedVersion { found: Option<u32>, message: String },
    OtherError(String),
}

/// Domain-action driver interface separating Gherkin step logic from the UI surface under test.
pub trait BddDriver {
    /// Returns the concrete [`DriverKind`] of this driver.
    fn kind(&self) -> DriverKind;

    /// Verifies this driver supports interactive GUI steps (supported by `InProcess` and `Gui`).
    fn require_gui(&mut self, action: &str) -> Result<(), StepError>;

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

    /// Runs multi-setup volumetric stock simulation with carryover across all setups.
    fn simulate_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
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
}
