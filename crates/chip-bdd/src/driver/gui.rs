//! [`GuiDriver`] — headless `egui` / `wgpu` GUI interaction driver (`@gui` scenarios).
//!
//! Executes interactive GUI scenarios (Project Browser hover safety, controls/menus,
//! selection/drag-and-drop reordering, undo/redo history, formula expressions, machine switch
//! tool swap, viewport picking/camera, project session/measurement, and viewport navigation
//! responsiveness) while cleanly reporting [`crate::registry::StepError::UnsupportedByDriver`]
//! for non-GUI domain actions until GUI driver parity expands.

use std::path::Path;

use chip_cad::{CadDocument, CadError, MeshUnitKind, ModelTransform};
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::DVec2;
use chip_post::PostOutputFile;
use chip_project::{
    FlipJigConfig, ProjectDocument, ProjectMachinabilityReport, ProjectValidationReport,
    SoftJawConfig, ToolpathCache,
};
use chip_sketch::{DxfImportReport, SvgImportReport, VectorImportUnits};
use chip_tools::{FusionImportError, FusionImportReport};

use crate::{
    driver::{
        BddDriver, DriverBundleRoundtripOutcome, DriverFlipJigOutcome, DriverKind,
        DriverPostRequest, DriverProjectOpenOutcome, DriverReloadOutcome, DriverSimResult,
        DriverSimSetupRequest, DriverSoftJawOutcome, DriverUnsafeBundleError, not_applicable,
        unsupported,
    },
    registry::StepError,
};

/// Headless GUI driver supporting `@gui` interactive scenarios.
#[derive(Debug, Default)]
pub struct GuiDriver;

impl BddDriver for GuiDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Gui
    }

    fn require_gui(&mut self, _action: &str) -> Result<(), StepError> {
        Ok(())
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Gui, action))
    }

    fn import_step(
        &mut self,
        _file_name: &str,
        _step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        Err(unsupported(DriverKind::Gui, "import_step"))
    }

    fn attempt_import_step_file(
        &mut self,
        _path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Err(unsupported(DriverKind::Gui, "attempt_import_step_file"))
    }

    fn reload_step(
        &mut self,
        _project: &mut ProjectDocument,
        _v1_file_name: &str,
        _v1_step_bytes: &[u8],
        _v2_file_name: &str,
        _v2_step_bytes: &[u8],
        _expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "reload_step"))
    }

    fn import_mesh(
        &mut self,
        _file_name: &str,
        _bytes: &[u8],
        _unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Err(unsupported(DriverKind::Gui, "import_mesh"))
    }

    fn transform_model(
        &mut self,
        _model_path: &Path,
        _xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        Err(unsupported(DriverKind::Gui, "transform_model"))
    }

    fn import_dxf(
        &mut self,
        _dxf_bytes: &[u8],
        _units: VectorImportUnits,
        _join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        Err(unsupported(DriverKind::Gui, "import_dxf"))
    }

    fn import_svg(
        &mut self,
        _svg_bytes: &[u8],
        _dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        Err(unsupported(DriverKind::Gui, "import_svg"))
    }

    fn add_workholding_fixtures(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        _clamp_xy: DVec2,
        _fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        Err(unsupported(DriverKind::Gui, "add_workholding_fixtures"))
    }

    fn run_flip_jig_wizard(
        &mut self,
        _project: &ProjectDocument,
        _cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        _config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "run_flip_jig_wizard"))
    }

    fn run_soft_jaw_wizard(
        &mut self,
        _project: &ProjectDocument,
        _cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        _config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "run_soft_jaw_wizard"))
    }

    fn validate_project(
        &mut self,
        _project: &ProjectDocument,
        _project_dir: Option<&Path>,
        _cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        _machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        Err(unsupported(DriverKind::Gui, "validate_project"))
    }

    fn analyze_machinability(
        &mut self,
        _project: &ProjectDocument,
        _machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        Err(unsupported(DriverKind::Gui, "analyze_machinability"))
    }

    fn open_project_file(&mut self, _path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "open_project_file"))
    }

    fn simulate_setup(
        &mut self,
        _req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        Err(unsupported(DriverKind::Gui, "simulate_setup"))
    }

    fn simulate_all_setups(
        &mut self,
        _project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        Err(unsupported(DriverKind::Gui, "simulate_all_setups"))
    }

    fn post_project_setup(
        &mut self,
        _req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        Err(unsupported(DriverKind::Gui, "post_project_setup"))
    }

    fn run_cli_build_on_disk(
        &mut self,
        _project_path: &Path,
        _output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Err(not_applicable(DriverKind::Gui, "run_cli_build_on_disk"))
    }

    fn pack_and_unpack_bundle(
        &mut self,
        _project: &ProjectDocument,
        _src_dir: &Path,
        _archive_path: &Path,
        _extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "pack_and_unpack_bundle"))
    }

    fn attempt_unpack_bundle(
        &mut self,
        _archive_path: &Path,
        _extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        Err(unsupported(DriverKind::Gui, "attempt_unpack_bundle"))
    }

    fn import_fusion_tools(
        &mut self,
        _file_ext: &str,
        _raw_bytes: &[u8],
        _lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        Err(unsupported(DriverKind::Gui, "import_fusion_tools"))
    }
}
