//! [`GuiDriver`] — headless `egui` / `wgpu` GUI interaction driver (`@gui` scenarios).
//!
//! Executes interactive GUI scenarios (Project Browser hover safety, controls/menus,
//! selection/drag-and-drop reordering, undo/redo history, formula expressions, machine switch
//! tool swap, viewport picking/camera, project session/measurement, and viewport navigation
//! responsiveness) while cleanly reporting [`crate::registry::StepError::UnsupportedByDriver`]
//! for non-GUI domain actions until GUI driver parity expands.

use std::path::Path;

use chip_cad::{CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform};
use chip_cam::{CamError, ReachAnalysisResult, ResolvedSetup};
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_math::{ArcPolyline2D, DVec2};
use chip_post::{PostOutputFile, PostProfile};
use chip_project::{
    FlipJigConfig, ProjectDocument, ProjectMachinabilityReport, ProjectValidationReport,
    SoftJawConfig, ToolpathCache,
};
use chip_sketch::{DxfImportReport, SketchTextSpec, SvgImportReport, VectorImportUnits};
use chip_tools::{FusionImportError, FusionImportReport, Tool};

use crate::{
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverBundleRoundtripOutcome, DriverFeedsCalcRequest,
        DriverFeedsCalcResult, DriverFlipJigOutcome, DriverGenerateOutcome, DriverGenerateRequest,
        DriverKind, DriverMachineGuardOutcome, DriverMaterialWorkflowOutcome,
        DriverParametricSketchSpec, DriverPostGuardOutcome, DriverPostRequest,
        DriverProjectOpenOutcome, DriverReloadOutcome, DriverSimResult, DriverSimSetupRequest,
        DriverSoftJawOutcome, DriverUnsafeBundleError, not_applicable, unsupported,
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

    fn generate_project(
        &mut self,
        _req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "generate_project"))
    }

    fn suppress_operation(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _op_id: &str,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Gui, "suppress_operation"))
    }

    fn edit_operation_stepdown(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _op_id: &str,
        _stepdown_mm: f64,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        Err(unsupported(DriverKind::Gui, "edit_operation_stepdown"))
    }

    fn measure_single_bore(
        &mut self,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        Err(unsupported(DriverKind::Gui, "measure_single_bore"))
    }

    fn measure_bore_pair(
        &mut self,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _face_a: FaceId,
        _face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        Err(unsupported(DriverKind::Gui, "measure_bore_pair"))
    }

    fn measure_face_pair(
        &mut self,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _face_a: FaceId,
        _face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        Err(unsupported(DriverKind::Gui, "measure_face_pair"))
    }

    fn analyze_tool_reach(
        &mut self,
        _project: &ProjectDocument,
        _setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        Err(unsupported(DriverKind::Gui, "analyze_tool_reach"))
    }

    fn apply_machinability_fixes(
        &mut self,
        _project: &mut ProjectDocument,
        _machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
        _model_bytes: Option<(&str, &[u8])>,
        _apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        Err(unsupported(DriverKind::Gui, "apply_machinability_fixes"))
    }

    fn calculate_feeds_and_speeds(
        &mut self,
        _req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        Err(unsupported(DriverKind::Gui, "calculate_feeds_and_speeds"))
    }

    fn match_material_preset(
        &mut self,
        _tool: &Tool,
        _material_id: &str,
    ) -> Result<Option<String>, StepError> {
        Err(unsupported(DriverKind::Gui, "match_material_preset"))
    }

    fn exercise_material_preset_workflow(
        &mut self,
        _manual_rpm_override: f64,
        _expected_doc_rpm: f64,
        _expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        Err(unsupported(
            DriverKind::Gui,
            "exercise_material_preset_workflow",
        ))
    }

    fn exercise_post_profile_guards_and_clone(
        &mut self,
        _builtin: &PostProfile,
        _custom_id: &str,
        _custom_name: &str,
        _custom_decimals: usize,
    ) -> Result<DriverPostGuardOutcome, StepError> {
        Err(unsupported(
            DriverKind::Gui,
            "exercise_post_profile_guards_and_clone",
        ))
    }

    fn exercise_machine_profile_guards_and_clone(
        &mut self,
        _builtin: &MachineDefinition,
        _custom_id: &str,
        _custom_name: &str,
        _new_x_travel_mm: f64,
    ) -> Result<DriverMachineGuardOutcome, StepError> {
        Err(unsupported(
            DriverKind::Gui,
            "exercise_machine_profile_guards_and_clone",
        ))
    }

    fn resolve_setup(
        &mut self,
        _project: &ProjectDocument,
        _setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        Err(unsupported(DriverKind::Gui, "resolve_setup"))
    }

    fn author_parametric_sketch(
        &mut self,
        _project: &mut ProjectDocument,
        _spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Gui, "author_parametric_sketch"))
    }

    fn set_sketch_entity_construction(
        &mut self,
        _project: &mut ProjectDocument,
        _sketch_id: &str,
        _entity_id: &str,
        _is_construction: bool,
    ) -> Result<(), StepError> {
        Err(unsupported(
            DriverKind::Gui,
            "set_sketch_entity_construction",
        ))
    }

    fn extract_sketch_features(
        &mut self,
        _project: &ProjectDocument,
        _setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        _sketch_id: &str,
        _region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        Err(unsupported(DriverKind::Gui, "extract_sketch_features"))
    }

    fn add_typography_sketch(
        &mut self,
        _project: &mut ProjectDocument,
        _sketch_id: &str,
        _spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        Err(unsupported(DriverKind::Gui, "add_typography_sketch"))
    }

    fn link_shared_keepout(
        &mut self,
        _project: &mut ProjectDocument,
        _setup_idx: usize,
        _keepout_id: &str,
        _op_ids: &[String],
        _model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Gui, "link_shared_keepout"))
    }
}
