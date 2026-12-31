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
pub mod cli_mcp_authoring_types;
pub mod cross_surface_parity_types;
pub(crate) mod delegates;
pub mod gui;
pub mod gui_inspector_coverage_types;
pub mod gui_shell_panels_coverage_types;
pub mod in_process;
pub(crate) mod json_dto_shared;
mod kind;
pub mod lifecycle_commands_types;
pub mod mcp;
pub(crate) mod mcp_shared;
pub mod measurement_queries_types;
pub mod mesh_features_vcarve_types;
pub mod models_persistence_commands_types;
pub mod nesting_patterns_types;
pub mod part_placement_types;
pub mod portable_profiles_types;
pub mod project_tools_sketch_commands_types;
pub mod sim_playback_types;
pub mod surface_command_parity_types;
pub mod surface_types;
pub mod tapered_cutters_types;
pub mod tier3_types;
pub mod types;
pub mod workholding_placement_commands_types;
mod workspace;
pub use cam_mcp_edge_coverage_types::*;
pub use gui_inspector_coverage_types::*;

use std::{collections::BTreeMap, path::Path};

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
    ProjectValidationReport, SoftJawConfig, ToolpathCache,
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
pub use kind::{
    DriverKind, DriverSelection, configured_driver_selection, not_applicable, unsupported,
};
pub use mcp::McpDriver;
pub use surface_types::*;
pub use types::*;

pub(crate) use workspace::{
    TempWorkspacePool, load_fixture_cads_from_files, load_part_cads_from_files,
    project_uses_multimodel_composition, resolve_part_cads_for_validation,
};

/// Domain-action driver interface separating Gherkin step logic from the UI surface under test.
/// Generates default `BddDriver` trait methods returning `Err(not_applicable/unsupported(...))`.
macro_rules! default_driver_methods {
    (
        $(
            $(#[$meta:meta])*
            fn $name:ident ( &mut self $(, $arg:ident : $arg_ty:ty )* $(,)? ) -> Result<$ret:ty, StepError> = $kind:ident($label:expr);
        )*
    ) => {
        $(
            $(#[$meta])*
            fn $name(&mut self $(, $arg: $arg_ty)*) -> Result<$ret, StepError> {
                Err($kind(self.kind(), $label))
            }
        )*
    };
}

pub trait BddDriver {
    /// Returns the concrete [`DriverKind`] of this driver.
    fn kind(&self) -> DriverKind;

    /// Verifies this driver supports interactive GUI steps (supported by `InProcess` and `Gui`).
    fn require_gui(&mut self, action: &str) -> Result<(), StepError>;

    default_driver_methods! {
        fn open_desktop_session(&mut self, _theme: Option<chip_gui::theme::AppTheme>) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> = unsupported("open_desktop_session");
        fn open_welcome_desktop_session(&mut self, _theme: Option<chip_gui::theme::AppTheme>) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> = not_applicable("GUI-only zero-tab Welcome View desktop session");
        fn export_catalog_sample_project_file(&mut self, _sample_id: SampleId, _dest: &Path) -> Result<(), StepError> = unsupported("export_catalog_sample_project_file");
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

    // CLI-only `chipcutter build` subcommand.
    default_driver_methods! {
        fn run_cli_build_on_disk(&mut self, _project_path: &Path, _output_dir: &Path) -> Result<CliRunOutput, StepError> = not_applicable("CLI-only build subcommand");
    }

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

    /// Opens a built-in catalog sample by canonical or alias slug (optionally in empty starter
    /// mode), returning `Ok(Err(msg))` when the slug is unrecognized.
    fn load_builtin_sample_by_slug(
        &mut self,
        slug: &str,
        empty_project: bool,
    ) -> Result<Result<DriverLoadedSample, String>, StepError>;

    /// Attempts to open and load geometry for a project file on disk referencing a `builtin://`
    /// model URI, capturing any rejection error and resulting loaded model count.
    fn probe_builtin_uri_project_load(
        &mut self,
        path: &Path,
    ) -> Result<DriverBuiltinUriLoadOutcome, StepError>;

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

    // Desktop-interactive 2D/3D picking & topology expansion (`InProcess` and `Gui` only).
    default_driver_methods! {
        fn snap_sketch_point_2d(&mut self, _sketch: &SketchLayer, _query_xy: DVec2, _stock_xy_bounds: Option<chip_math::Aabb2>, _projected_cad_points: &[DVec2], _snap_radius_mm: f64, _grid_step_mm: Option<f64>) -> Result<SketchSnapResult, StepError> = not_applicable("snap_sketch_point_2d");
        fn pick_sketch_entity_2d(&mut self, _sketch: &SketchLayer, _query_xy: DVec2, _edge_tol_mm: f64, _prefer_regions: bool) -> Result<Option<SketchPickHit>, StepError> = not_applicable("pick_sketch_entity_2d");
        fn pick_cad_entity(&mut self, _cad_doc: &CadDocument, _ray: Ray3, _mm_per_pixel: f64, _filter: PickFilter) -> Result<DriverCadPickOutcome, StepError> = not_applicable("interactive 3D viewport picking");
        fn expand_cad_topology(&mut self, _cad_doc: &CadDocument, _req: &DriverTopologyExpandRequest) -> Result<DriverTopologyExpandOutcome, StepError> = not_applicable("interactive 3D topology selection expansion");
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

    default_driver_methods! {
        fn run_background_generation(&mut self, _project: &mut ProjectDocument, _cad_doc: &CadDocument, _cad_revision: u64, _cache: &mut ToolpathCache, _setup_filter: Option<usize>) -> Result<DriverBackgroundGenOutcome, StepError> = not_applicable("asynchronous background JobDispatcher progress polling");
        fn start_and_cancel_background_generation(&mut self, _project: &mut ProjectDocument, _cad_doc: &CadDocument, _cad_revision: u64, _cache: &mut ToolpathCache, _setup_idx: usize) -> Result<DriverBackgroundCancelOutcome, StepError> = not_applicable("asynchronous background JobDispatcher cancellation");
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

    default_driver_methods! {
        fn promote_local_keepout_to_shared(&mut self, _project: &mut ProjectDocument, _setup_idx: usize, _op_idx: usize) -> Result<String, StepError> = not_applicable("promote local keep-out to shared region");
        fn detach_shared_keepout_to_local(&mut self, _project: &mut ProjectDocument, _setup_idx: usize, _op_idx: usize, _shared_id: &str) -> Result<bool, StepError> = not_applicable("detach shared keep-out back to local selections");
        fn update_fixture_plate_hardware(&mut self, _project: &mut ProjectDocument, _setup_idx: usize, _fixture_idx: usize, _updated_pin: chip_cam::FixturePlatePin, _updated_clamp: chip_cam::FixturePlateClamp) -> Result<(bool, bool), StepError> = not_applicable("update modular fixture plate pin and clamp");
        fn remove_fixture_plate_hardware(&mut self, _project: &mut ProjectDocument, _setup_idx: usize, _fixture_idx: usize, _remove_hardware_id: &str) -> Result<bool, StepError> = not_applicable("remove modular fixture plate hardware");
        fn cli_run_parity_action(&mut self, _action: CliParityAction<'_>) -> Result<CliParityOutcome, StepError> = not_applicable("CLI-only subcommand parity action");
        fn cli_run_human_inspect_cmd(&mut self, _cmd: crate::steps::params::CliHumanInspectCmd, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<CliHumanOutputRecord, StepError> = not_applicable("CLI-only human-readable inspection terminal output");
        fn cli_run_human_catalog_cmd(&mut self, _cmd: crate::steps::params::CliHumanCatalogCmd, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<CliHumanOutputRecord, StepError> = not_applicable("CLI-only human-readable catalog terminal output");
        fn cli_run_human_pipeline_cmd(&mut self, _cmd: crate::steps::params::CliHumanPipelineCmd, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>, _gcode_text: Option<&str>) -> Result<CliHumanOutputRecord, StepError> = not_applicable("CLI-only human-readable execution terminal output");
        fn cli_run_error_case(&mut self, _case: crate::steps::params::CliErrorCase, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<CliErrorExitRecord, StepError> = not_applicable("CLI-only negative error exit verification");
        fn cli_add_custom_fixture_model(&mut self, _project: &mut ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>, _fixture_path: &Path) -> Result<CliCustomFixtureLifecycleCapture, StepError> = not_applicable("CLI-only workholding add-model command");
        fn cli_remove_workholding_fixture(&mut self, _project: &mut ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>, _capture: &mut CliCustomFixtureLifecycleCapture) -> Result<(), StepError> = not_applicable("CLI-only workholding remove command");
        fn mcp_run_surface_action(&mut self, _action: McpSurfaceAction, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>) -> Result<McpSurfaceActionCapture, StepError> = not_applicable("MCP-only tool surface action");
        fn mcp_read_resources(&mut self, _kind: crate::steps::params::McpResourceKind, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _acc: &mut McpResourcesCapture) -> Result<(), StepError> = not_applicable("MCP-only resource catalog surface");
        fn mcp_get_guided_prompts(&mut self, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>) -> Result<McpPromptsCapture, StepError> = not_applicable("MCP-only guided prompt surface");
        fn mcp_probe_workspace_escapes(&mut self, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>) -> Result<McpWorkspaceEscapeCapture, StepError> = not_applicable("MCP-only workspace path-confinement surface");
        fn mcp_run_stdio_queries(&mut self, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>) -> Result<McpStdioTransportCapture, StepError> = not_applicable("MCP-only stdio JSON-RPC transport surface");
        fn mcp_http_start_server(&mut self, _project: &ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _idle_ttl_ms: u64) -> Result<(), StepError> = not_applicable("MCP-only loopback HTTP server session lifecycle");
        fn mcp_http_connect_clients(&mut self, _identities: &[(&str, Option<&str>, Option<&str>)]) -> Result<McpHttpMultiSessionCapture, StepError> = not_applicable("MCP-only HTTP multi-session tracking");
        fn mcp_http_disconnect_session(&mut self, _session_id: &str, _capture: &mut McpHttpMultiSessionCapture) -> Result<(), StepError> = not_applicable("MCP-only HTTP DELETE session teardown");
        fn mcp_http_expire_idle_session(&mut self, _session_id: &str, _original_client_name: &str, _original_client_version: Option<&str>, _wait_ms: u64) -> Result<McpHttpIdleExpiryCapture, StepError> = not_applicable("MCP-only HTTP idle session expiry");
        fn mcp_http_followup_expired_session(&mut self, _session_id: &str, _capture: &mut McpHttpIdleExpiryCapture) -> Result<(), StepError> = not_applicable("MCP-only HTTP expired session follow-up");
        fn mcp_http_send_chunked_message(&mut self, _expected_project_name: &str, _capture: &mut McpHttpChunkedPingCapture) -> Result<(), StepError> = not_applicable("MCP-only HTTP chunked transfer framing");
        fn mcp_http_send_health_ping_and_initialized(&mut self, _capture: &mut McpHttpChunkedPingCapture) -> Result<(), StepError> = not_applicable("MCP-only HTTP health ping and initialized notification");
        fn mcp_http_send_reject_probe(&mut self, _case: crate::steps::params::McpHttpRejectCase) -> Result<McpHttpRejectRecord, StepError> = not_applicable("MCP-only HTTP security/protocol rejection probes");
        fn mcp_http_manifest_unchanged(&mut self) -> Result<bool, StepError> = not_applicable("MCP-only HTTP manifest integrity check");
        fn mcp_trigger_executor_error(&mut self, _case: crate::steps::params::McpExecutorErrorCase) -> Result<McpExecutorErrorRecord, StepError> = not_applicable("MCP-only structured executor/resource/prompt negative errors");
        fn gui_viewport_prepare_scene(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _scene: crate::steps::params::ViewportCaptureScene) -> Result<(), StepError> = not_applicable("GUI-only 3D viewport scene preparation");
        fn gui_viewport_capture_scene(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _scene: crate::steps::params::ViewportCaptureScene) -> Result<GuiViewportCaptureAudit, StepError> = not_applicable("GUI-only offscreen wgpu 3D viewport capture");
        fn drive_gui_r3(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _req: GuiInspectorCoverageRequest) -> Result<GuiInspectorCoverageOutcome, StepError> = not_applicable("GUI-only desktop r3");
        fn gui_shell_panels_execute(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _req: GuiShellPanelsRequest) -> Result<GuiShellPanelsOutcome, StepError> = not_applicable("GUI-only desktop r4");
        fn mcp_execute_edge_workflow(&mut self, _req: McpEdgeWorkflowRequest<'_>) -> Result<McpEdgeWorkflowOutcome, StepError> = not_applicable("MCP-only executor workflow");
        fn cli_run_command_coverage_action(&mut self, _action: cli_command_coverage_types::CliCommandCoverageAction, _project: &mut ProjectDocument, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: &BTreeMap<String, Vec<u8>>) -> Result<cli_command_coverage_types::CliCommandCoverageOutcome, StepError> = not_applicable("CLI-only subcommand workflow");
        fn part_placement_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: part_placement_types::PartPlacementRequest) -> Result<part_placement_types::PartPlacementOutcome, StepError> = not_applicable("Phase 46 core workflow");
        fn part_placement_gui_execute(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _req: part_placement_types::PartPlacementGuiRequest) -> Result<part_placement_types::PartPlacementGuiOutcome, StepError> = not_applicable("Phase 46 GUI workflow");
        fn nesting_patterns_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: nesting_patterns_types::NestingPatternsRequest) -> Result<nesting_patterns_types::NestingPatternsOutcome, StepError> = not_applicable("Phase 47 core workflow");
        fn nesting_patterns_gui_execute(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _req: nesting_patterns_types::NestingPatternsGuiRequest) -> Result<nesting_patterns_types::NestingPatternsGuiOutcome, StepError> = not_applicable("Phase 47 GUI workflow");
        fn tapered_cutters_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: tapered_cutters_types::TaperedCuttersRequest) -> Result<tapered_cutters_types::TaperedCuttersOutcome, StepError> = not_applicable("Phase 49 core workflow");
        fn tapered_cutters_gui_execute(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _req: tapered_cutters_types::TaperedCuttersGuiRequest) -> Result<tapered_cutters_types::TaperedCuttersGuiOutcome, StepError> = not_applicable("Phase 49 GUI workflow");
        fn cross_surface_parity_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: cross_surface_parity_types::CrossSurfaceParityRequest) -> Result<cross_surface_parity_types::CrossSurfaceParityOutcome, StepError> = not_applicable("Phase 50 core workflow");
        fn cross_surface_parity_gui_execute(&mut self, _app: &mut chip_gui::app::ChipCutterApp, _ctx: &egui::Context, _req: cross_surface_parity_types::CrossSurfaceParityGuiRequest) -> Result<cross_surface_parity_types::CrossSurfaceParityGuiOutcome, StepError> = not_applicable("Phase 50 GUI workflow");
        fn mesh_features_vcarve_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: mesh_features_vcarve_types::MeshFeaturesVcarveRequest) -> Result<mesh_features_vcarve_types::MeshFeaturesVcarveOutcome, StepError> = not_applicable("Phase 52 core workflow");
        fn lifecycle_command_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: lifecycle_commands_types::LifecycleCommandRequest) -> Result<lifecycle_commands_types::LifecycleCommandOutcome, StepError> = not_applicable("Phase 53 lifecycle workflow");
    }

    // ── Phase 54 Unified Read-Only Query & Measured Bottom-Height Command Surface ──────────────

    default_driver_methods! {
        fn query_cad_inspection(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _model_key: Option<&str>, _include_topology: bool, _expansion_seed_face: Option<u32>) -> Result<Result<measurement_queries_types::CadModelInspectionReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_cad_inspection");
        fn query_cad_measure(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: Option<usize>, _target_a: measurement_queries_types::CadMeasureTargetSpec, _target_b: Option<measurement_queries_types::CadMeasureTargetSpec>) -> Result<Result<measurement_queries_types::CadMeasurementReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_cad_measure");
        fn query_setup_inspection(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: usize) -> Result<Result<measurement_queries_types::SetupInspectionReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_setup_inspection");
        fn query_toolpath_summary(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: usize, _op_idx: Option<usize>) -> Result<Result<measurement_queries_types::SetupToolpathSummaryReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_toolpath_summary");
        fn query_toolpath_inspection(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: usize, _op_idx: usize, _include_clearances: bool) -> Result<Result<measurement_queries_types::ToolpathInspectionReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_toolpath_inspection");
        fn query_simulation_metrics(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: Option<usize>, _include_multi_setup: bool, _include_surface_finish: bool) -> Result<Result<measurement_queries_types::SimulationMetricsReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_simulation_metrics");
        fn probe_simulated_stock(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: usize, _probe: measurement_queries_types::StockCaliperProbe) -> Result<Result<measurement_queries_types::StockCaliperReport, measurement_queries_types::QueryError>, StepError> = unsupported("probe_simulated_stock");
        fn query_setup_clearances(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _setup_idx: usize) -> Result<Result<measurement_queries_types::SetupClearanceReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_setup_clearances");
        fn query_sketch_inspection(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _sketch_id: &str, _measure_pair: Option<(usize, usize)>, _setup_idx: Option<usize>) -> Result<Result<measurement_queries_types::SketchInspectionReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_sketch_inspection");
        fn query_tool_profile(&mut self, _env: &measurement_queries_types::DriverQueryEnv<'_>, _tool_id: &str, _probe_dz_mm: &[f64]) -> Result<Result<measurement_queries_types::ToolProfileReport, measurement_queries_types::QueryError>, StepError> = unsupported("query_tool_profile");
        fn apply_measured_operation_bottom_height(&mut self, _project: &mut ProjectDocument, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &ToolpathCache, _req: measurement_queries_types::SetOperationBottomHeightRequest) -> Result<Result<measurement_queries_types::CommandOutcome, measurement_queries_types::CommandError>, StepError> = unsupported("apply_measured_operation_bottom_height");
        fn undo_measured_operation_bottom_height(&mut self, _project: &mut ProjectDocument) -> Result<Option<String>, StepError> = not_applicable("undo_measured_operation_bottom_height");
        #[allow(clippy::too_many_arguments)]
        fn cam_config_command_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: cam_config_commands_types::CamConfigCommandRequest) -> Result<cam_config_commands_types::CamConfigCommandOutcome, StepError> = unsupported("cam_config_command_execute");
        #[allow(clippy::too_many_arguments)]
        fn workholding_placement_command_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: workholding_placement_commands_types::WorkholdingPlacementCommandRequest) -> Result<workholding_placement_commands_types::WorkholdingPlacementCommandOutcome, StepError> = unsupported("workholding_placement_command_execute");
        #[allow(clippy::too_many_arguments)]
        fn project_tools_sketch_command_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest) -> Result<project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome, StepError> = unsupported("project_tools_sketch_command_execute");
        #[allow(clippy::too_many_arguments)]
        fn models_persistence_command_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: models_persistence_commands_types::ModelsPersistenceCommandRequest) -> Result<models_persistence_commands_types::ModelsPersistenceCommandOutcome, StepError> = unsupported("models_persistence_command_execute");
        fn cli_command_completeness_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: surface_command_parity_types::CliCompletenessRequest) -> Result<surface_command_parity_types::CliCompletenessObs, StepError> = not_applicable("cli_command_completeness");
        fn mcp_automation_parity_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _req: surface_command_parity_types::McpParityRequest) -> Result<surface_command_parity_types::McpParityObs, StepError> = not_applicable("mcp_automation_parity");
        #[allow(clippy::too_many_arguments)]
        fn gui_desktop_safety_drift_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: surface_command_parity_types::DesktopSafetyDriftRequest) -> Result<surface_command_parity_types::SurfaceCommandParityOutcome, StepError> = not_applicable("desktop_gui_only");
        #[allow(clippy::too_many_arguments)]
        fn surface_command_parity_execute(&mut self, _project: &mut ProjectDocument, _model_files: &BTreeMap<String, Vec<u8>>, _cad_doc: Option<&CadDocument>, _cad_revision: u64, _cache: &mut ToolpathCache, _req: surface_command_parity_types::SurfaceCommandParityRequest) -> Result<surface_command_parity_types::SurfaceCommandParityOutcome, StepError> = unsupported("surface_command_parity_execute");
        fn portable_profiles_execute(&mut self, _req: portable_profiles_types::PortableProfilesRequest) -> Result<portable_profiles_types::PortableProfilesOutcome, StepError> = unsupported("portable_profiles_execute");
        fn apply_invalid_sim_config(&mut self, _project: &ProjectDocument, _setup_idx: usize, _model_bytes: Option<(&str, &[u8])>, _extra_model_files: Option<&BTreeMap<String, Vec<u8>>>, _fault: crate::steps::params::InvalidSimConfigFault) -> Result<Result<(), (String, String)>, StepError> = unsupported("apply_invalid_sim_config");
        // MCP-specific authoring, measurement, tool-preset/calc/resources, and boundary/setup-mode actions
        fn mcp_create_face_anchored_sketch(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _origin_mode: crate::steps::params::McpFaceOriginMode) -> Result<cli_mcp_authoring_types::McpFaceAnchoredSketchObs, StepError> = not_applicable("MCP-only face-anchored sketch authoring");
        fn mcp_mutate_sketch_entity(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _mutation: crate::steps::params::McpSketchEntityMutation) -> Result<cli_mcp_authoring_types::McpSketchEntityMutationObs, StepError> = not_applicable("MCP-only sketch entity mutation");
        fn mcp_mutate_sketch_layer(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _mutation: crate::steps::params::McpSketchLayerMutation) -> Result<cli_mcp_authoring_types::McpSketchLayerMutationObs, StepError> = not_applicable("MCP-only sketch layer mutation");
        fn mcp_inspect_authored_sketch(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpSketchInspectObs, StepError> = not_applicable("MCP-only sketch_inspect");
        fn mcp_probe_sketch_fault(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _fault: crate::steps::params::McpSketchFaultKind) -> Result<cli_mcp_authoring_types::McpSketchFaultObs, StepError> = not_applicable("MCP-only sketch fault probe");
        fn mcp_measure_cad_target(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _target: crate::steps::params::McpCadMeasureTarget) -> Result<cli_mcp_authoring_types::McpCadMeasureObs, StepError> = not_applicable("MCP-only CAD measurement target");
        fn mcp_inspect_generated_toolpath(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpToolpathInspectObs, StepError> = not_applicable("MCP-only toolpath_inspect");
        fn mcp_run_tools_calc(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _diameter_mm: f64, _sfm_m_min: f64, _chipload_mm: f64) -> Result<cli_mcp_authoring_types::McpToolsCalcObs, StepError> = not_applicable("MCP-only tools_calc");
        fn mcp_match_tool_preset(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpToolsMatchPresetObs, StepError> = not_applicable("MCP-only tools_match_preset");
        fn mcp_remove_tool_preset(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _preset_id: &str) -> Result<cli_mcp_authoring_types::McpRemovePresetObs, StepError> = not_applicable("MCP-only remove_preset");
        fn mcp_sync_tools_from_machine(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpSyncMachineToolsObs, StepError> = not_applicable("MCP-only sync_from_machine");
        fn mcp_read_static_catalog_resource(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _resource: crate::steps::params::McpCatalogResourceUri) -> Result<cli_mcp_authoring_types::McpStaticCatalogResourceObs, StepError> = not_applicable("MCP-only static catalog resource");
        fn mcp_apply_face_selection_mode(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _mode: crate::steps::params::McpSelectionEditMode) -> Result<cli_mcp_authoring_types::McpFaceSelectModeObs, StepError> = not_applicable("MCP-only op_select append/toggle");
        fn mcp_assign_boundary_target(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _target: crate::steps::params::McpSelectionTargetMode) -> Result<cli_mcp_authoring_types::McpBoundaryTargetObs, StepError> = not_applicable("MCP-only op_select boundary target");
        fn mcp_configure_rest_source(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _mode: crate::steps::params::McpRestSourceMode) -> Result<cli_mcp_authoring_types::McpRestSourceObs, StepError> = not_applicable("MCP-only op_edit rest source");
        fn mcp_configure_setup_mode(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _mode: crate::steps::params::McpSetupModeKind) -> Result<cli_mcp_authoring_types::McpSetupModeObs, StepError> = not_applicable("MCP-only setup stock/rotary mode");
        fn mcp_enable_auto_avoid(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpAutoAvoidObs, StepError> = not_applicable("MCP-only set_auto_avoid");
        fn mcp_update_plate_clamp(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpUpdateClampObs, StepError> = not_applicable("MCP-only update_clamp");
        fn mcp_inspect_cad_asset(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _target: crate::steps::params::McpCadInspectTarget) -> Result<cli_mcp_authoring_types::McpCadInspectAssetObs, StepError> = not_applicable("MCP-only cad_inspect asset target");
        fn mcp_query_layout_clearances(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpLayoutClearancesObs, StepError> = not_applicable("MCP-only measure layout_clearances");
        fn mcp_query_tool_profile_probes(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpToolProfileProbeObs, StepError> = not_applicable("MCP-only tools_inspect probe_dz_mm");
        fn mcp_edit_specialty_cutter(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _cutter: crate::steps::params::CliSpecialtyCutterKind) -> Result<cli_mcp_authoring_types::McpSpecialtyCutterEditObs, StepError> = not_applicable("MCP-only specialty cutter edit");
        fn mcp_duplicate_global_tool(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpGlobalToolActionObs, StepError> = not_applicable("MCP-only global tool duplicate");
        fn mcp_sync_tools_from_global(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpGlobalToolActionObs, StepError> = not_applicable("MCP-only sync_from_global");
        fn mcp_configure_contour_tabs(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpContourTabsOrSilObs, StepError> = not_applicable("MCP-only contour holding tabs");
        fn mcp_select_part_outer_silhouettes(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::McpContourTabsOrSilObs, StepError> = not_applicable("MCP-only part_outer_silhouettes");
        fn mcp_update_fixture_kind(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _kind: crate::steps::params::McpFixtureUpdateKind) -> Result<cli_mcp_authoring_types::McpFixtureUpdateObs, StepError> = not_applicable("MCP-only fixture update overrides");
        // CLI-specific human reports, tool presets, operation controls, and flag options
        fn cli_run_human_terminal_report(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _target: cli_mcp_authoring_types::CliHumanReportTarget) -> Result<cli_mcp_authoring_types::CliTerminalReportObs, StepError> = not_applicable("CLI-only human-readable terminal report");
        fn cli_run_preset_add(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _scope: crate::steps::params::CliPresetLibraryScope) -> Result<cli_mcp_authoring_types::CliPresetMutationObs, StepError> = not_applicable("CLI-only tools preset add");
        fn cli_run_preset_delete(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _scope: crate::steps::params::CliPresetLibraryScope) -> Result<cli_mcp_authoring_types::CliPresetMutationObs, StepError> = not_applicable("CLI-only tools preset delete");
        fn cli_probe_invalid_preset(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _fault: crate::steps::params::CliInvalidPresetFault) -> Result<cli_mcp_authoring_types::CliPresetFaultObs, StepError> = not_applicable("CLI-only tools preset fault probe");
        fn cli_set_op_suppressed(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _suppressed: bool) -> Result<cli_mcp_authoring_types::CliOpSuppressedObs, StepError> = not_applicable("CLI-only op suppress/unsuppress");
        fn cli_edit_op_flag_group(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _flag_group: crate::steps::params::CliOpEditFlagKind) -> Result<cli_mcp_authoring_types::CliOpEditFlagsObs, StepError> = not_applicable("CLI-only op edit flag group");
        fn cli_inspect_expand_mode(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _mode: crate::steps::params::CliInspectExpandMode) -> Result<cli_mcp_authoring_types::CliInspectExpandObs, StepError> = not_applicable("CLI-only inspect --expand");
        fn cli_add_specialty_cutter(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _cutter: crate::steps::params::CliSpecialtyCutterKind) -> Result<cli_mcp_authoring_types::CliSpecialtyCutterObs, StepError> = not_applicable("CLI-only specialty cutter creation");
        fn cli_edit_specialty_cutter(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _cutter: crate::steps::params::CliSpecialtyEditKind) -> Result<cli_mcp_authoring_types::CliSpecialtyEditObs, StepError> = not_applicable("CLI-only specialty cutter edit");
        fn cli_edit_machine_from_file(&mut self, _max_rpm: f64) -> Result<cli_mcp_authoring_types::CliMachineEditObs, StepError> = not_applicable("CLI-only machines edit --from-file");
        fn cli_edit_post_from_file(&mut self, _max_line_length: usize) -> Result<cli_mcp_authoring_types::CliPostEditObs, StepError> = not_applicable("CLI-only posts edit --from-file");
        fn cli_run_workholding_flag_option(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _option: crate::steps::params::CliWorkholdingFlagOption) -> Result<cli_mcp_authoring_types::CliWorkholdingFlagObs, StepError> = not_applicable("CLI-only workholding geometry flag");
        fn cli_clear_keepout_geometry(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::CliKeepoutFlagObs, StepError> = not_applicable("CLI-only keepout --clear-geometry");
        fn cli_unlink_keepout_setup(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::CliKeepoutFlagObs, StepError> = not_applicable("CLI-only keepout --unlink");
        fn cli_author_sketch_option(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>, _option: crate::steps::params::CliSketchCreationOption) -> Result<cli_mcp_authoring_types::CliSketchOptionObs, StepError> = not_applicable("CLI-only sketch creation option");
        fn cli_configure_setup_wcs_flags(&mut self, _env: &cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<cli_mcp_authoring_types::CliSetupWcsEditObs, StepError> = not_applicable("CLI-only setup set-wcs flags");
        // Interactive simulation playback transitions, cancellation, and preview shading meshes
        fn run_sim_playback_action(&mut self, _req: DriverSimSetupRequest<'_>, _action: crate::steps::params::SimPlaybackActionKind) -> Result<sim_playback_types::SimPlaybackObservation, StepError> = not_applicable("interactive simulation timeline playback");
        fn run_cancelled_simulation(&mut self, _req: DriverSimSetupRequest<'_>) -> Result<sim_playback_types::SimCancelObservation, StepError> = not_applicable("interactive simulation cancellation");
        fn generate_stock_preview_mesh(&mut self, _req: DriverSimSetupRequest<'_>, _shading: crate::steps::params::StockPreviewShadingKind) -> Result<sim_playback_types::SimPreviewShadingObservation, StepError> = not_applicable("interactive stock preview shading mesh");
        // Tier 3 core domain evaluations (advisor fixes, substrate physics, engineering modes, drift, tools, sketch, CAD)
        fn tier3_apply_advisor_fix(&mut self, _project: &mut ProjectDocument, _setup_idx: usize, _op_idx: usize, _machine: &MachineDefinition, _fix: chip_cam::MachinabilityFix) -> Result<tier3_types::AdvisorFixObservation, StepError> = not_applicable("direct single-fix Machinability Advisor kernel check");
        fn tier3_analyze_drill_or_substrates(&mut self, _project: &ProjectDocument, _setup_idx: usize, _op_idx: usize, _machine: &MachineDefinition, _compare_substrates: bool) -> Result<(Option<tier3_types::DrillMachinabilityObs>, Option<tier3_types::SubstratePhysicsComparison>), StepError> = not_applicable("direct drill/substrate cutting physics check");
        fn tier3_run_cam_engineering(&mut self, _mode: crate::steps::params::CamFeedRotaryStockMode) -> Result<tier3_types::CamEngineeringObs, StepError> = not_applicable("direct CAM feed-opt/rotary/stock/fixture-plate kernel check");
        fn tier3_detect_library_drift(&mut self, _project: &ProjectDocument, _global_lib: &chip_tools::ToolLibrary, _machine: Option<&MachineDefinition>) -> Result<tier3_types::LibraryDriftObs, StepError> = not_applicable("direct machine library drift kernel check");
        fn tier3_validate_or_convert_tool(&mut self, _tool: &chip_tools::Tool, _convert_target: Option<crate::steps::params::CutterConversionTarget>) -> Result<tier3_types::ToolValidationAndConvertObs, StepError> = not_applicable("direct Tool::validate / cutter conversion kernel check");
        fn tier3_derive_material_or_thread(&mut self, _tool: &chip_tools::Tool, _material: Option<crate::steps::params::WorkpieceMaterialFamily>, _thread_case: Option<crate::steps::params::ThreadStandardCase>) -> Result<tier3_types::MaterialAndThreadObs, StepError> = not_applicable("direct material preset / thread-table kernel check");
        fn tier3_sketch_transform_or_import(&mut self, _layer: Option<&chip_sketch::SketchLayer>, _non_uniform_xy: Option<(f64, f64)>, _pivot: Option<crate::steps::params::SketchPivotMode>, _fault: Option<crate::steps::params::SketchTransformFault>, _dxf_fixture: Option<crate::steps::params::DxfExtendedFixtureKind>, _typo_kind: Option<crate::steps::params::SketchTypographyAndPrimitiveKind>) -> Result<tier3_types::SketchExtendedObs, StepError> = not_applicable("direct sketch transform/DXF/typography kernel check");
        fn tier3_cad_topology_or_measure(&mut self, _rich_shape: Option<crate::steps::params::StepRichTopologyShape>, _measure_pair: Option<crate::steps::params::CadExtendedMeasurePair>, _measure_fault: Option<crate::steps::params::CadMeasureFaultKind>, _transform_mode: Option<crate::steps::params::CadModelTransformMode>) -> Result<tier3_types::CadExtendedObs, StepError> = not_applicable("direct CAD topology/measurement/transform kernel check");
        // Tier 3 strictly GUI-only real-widget desktop picking, shortcuts, Escape cascade, and simulation controls
        fn tier3_gui_viewport_pick(&mut self, _scenario: crate::steps::params::GuiViewportPickScenario) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only interactive viewport picking");
        fn tier3_gui_global_shortcut(&mut self, _action: crate::steps::params::GuiGlobalShortcutAction) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only global keyboard shortcut");
        fn tier3_gui_viewport_hotkey(&mut self, _hotkey: crate::steps::params::GuiViewportHotkeyAction) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only viewport hotkey");
        fn tier3_gui_escape_cascade(&mut self, _layer: crate::steps::params::GuiEscapeCascadeLayer) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only Escape cascade");
        fn tier3_gui_redo_ctrl_shift_z(&mut self) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only Ctrl+Shift+Z redo");
        fn tier3_gui_sim_display_toggle(&mut self, _toggle: crate::steps::params::GuiSimDisplayToggle) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only simulation display toggle");
        fn tier3_gui_sim_speed_and_collision_jump(&mut self) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only simulation speed and collision jump");
        // Tier 3 reach/avoidance/patterns, CLI/MCP surface edit, and GUI panel/viewport workflows
        fn tier3_run_cam_kernel_workflow(&mut self, _req: tier3_types::CamKernelWorkflowRequest) -> Result<tier3_types::CamEngineeringObs, StepError> = not_applicable("direct CAM/project/library/CAD/BVH kernel workflow");
        fn tier3_run_surface_edit(&mut self, _req: tier3_types::SurfaceEditRequest) -> Result<tier3_types::CamEngineeringObs, StepError> = not_applicable("CLI/MCP surface tool, WCS, sketch, and workholding edit");
        fn tier3_gui_desktop_workflow(&mut self, _req: tier3_types::GuiDesktopWorkflowRequest) -> Result<tier3_types::GuiInteractiveObs, StepError> = not_applicable("GUI-only desktop panel, expression, and viewport tool workflow");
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
