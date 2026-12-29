//! Typed scenario execution world (`BddWorld`) holding `GenCtx`, core ChipCutter documents,
//! and domain-specific scenario state slots.

use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};

use chip_cad::CadDocument;
use chip_cam::{Operation, Setup};
use chip_math::DVec2;
use chip_post::PostOutputFile;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, ToolpathCache, UndoHistory,
};
use chip_sim::SetupSimulationResult;

use crate::{
    context::WorldCursor,
    driver::{BddDriver, DriverGenerateSummary, DriverKind, DriverSimResult},
    gen_ctx::GenCtx,
    registry::{StepError, StepKind},
    steps::{
        cad::CadState,
        cam_2d::Cam2dState,
        cam_3d::{Cam3dState, CamEdgeCoverageState},
        cam_boundaries::CamBoundariesState,
        cam_rotary::CamRotaryState,
        cli_command_coverage::CliCommandCoverageState,
        cli_full_parity::CliFullParityState,
        cli_human_errors::CliHumanErrorsState,
        fixture_plate::FixturePlateBddState,
        global_tools_derived_presets::GlobalToolsDerivedPresetsState,
        gui::GuiState,
        keepout_reach::KeepoutReachState,
        materials::MaterialsState,
        mcp_automation::McpAutomationState,
        mcp_edge_coverage::McpEdgeCoverageState,
        mcp_http_sessions::McpHttpSessionsState,
        orientation_workholding::OrientationWorkholdingState,
        post::PostState,
        project::ProjectState,
        setups::SetupsState,
        simulation::SimulationState,
        sketches::SketchesState,
    },
    trace::ExecutionValueLog,
    vars::ScenarioVars,
};

/// STEP import integrity state: parametric STEP solid with generated through-holes and counterbores.
#[derive(Debug, Clone)]
pub struct StepIntegrityState {
    pub step_text: String,
    pub length_x_mm: f64,
    pub width_y_mm: f64,
    pub height_z_mm: f64,
    pub z_base_mm: f64,
    /// `(cx, cy, radius_mm)` of each generated through-hole.
    pub through_holes: Vec<(f64, f64, f64)>,
    /// `(cx, cy, cb_radius_mm, pilot_radius_mm, cb_depth_mm)` of each generated counterbore.
    pub counterbores: Vec<(f64, f64, f64, f64, f64)>,
}

/// CAD reload & rebinding state: Rev 1 & Rev 2 STEP solids for associative bore rebinding.
#[derive(Debug, Clone)]
pub struct ReloadRebindState {
    pub plate_length_x_mm: f64,
    pub plate_width_y_mm: f64,
    pub plate_height_z_mm: f64,
    pub target_bore_new_xy: DVec2,
    pub target_bore_radius_mm: f64,
    pub other_holes_xyr: Vec<(f64, f64, f64)>,
    pub op_id: String,
    pub reload_report: Option<chip_project::CadReloadReport>,
}

/// Project Browser hover safety state: headless egui sketch hover interaction capture.
pub struct BrowserHoverState {
    pub browser: crate::builders::gui_harness::HeadlessBrowserSession,
    pub sketch_idx: usize,
    pub sketch_name: String,
    pub unhovered_eye_rect: Option<egui::Rect>,
    pub hovered_eye_rect: Option<egui::Rect>,
    pub hovered_trash_rect: Option<egui::Rect>,
    pub initial_sketch_count: usize,
    pub initial_visible: bool,
}

/// Viewport performance state: real viewport navigation responsiveness telemetry.
#[derive(Debug, Clone)]
pub struct ViewportPerfState {
    pub adapter_name: String,
    pub is_hardware_gpu: bool,
    pub frame_count: usize,
    pub mean_frame_ms: f64,
    pub p95_frame_ms: f64,
    pub max_frame_ms: f64,
    pub mean_cpu_prep_ms: f64,
    pub max_cpu_prep_ms: f64,
}

/// Mutable state passed through every step of a BDD scenario execution.
pub struct BddWorld {
    pub rng: GenCtx,
    /// First-class deterministic randomized scenario variables (`$name` / `$(expr)`).
    pub vars: ScenarioVars,
    /// Structured chronological execution value log for manual GUI/CLI reproduction & `--trace`.
    pub value_log: ExecutionValueLog,
    pub driver_kind: DriverKind,
    pub driver: Box<dyn BddDriver>,
    pub driver_invoked: bool,
    /// Remains `true` while every executed `Given` step produces pure-data cloneable state; set
    /// to `false` as soon as a live GUI session or non-cloneable handle is allocated.
    pub prefix_cache_eligible: bool,
    session: Option<ProjectSession>,
    pub cad_doc: Option<CadDocument>,
    pub primary_model_bytes: Option<(String, Vec<u8>)>,
    /// All disk-backed CAD/fixture model files registered by this scenario, keyed by relative path.
    /// Synchronized with `primary_model_bytes` via [`Self::set_primary_model_bytes`] and
    /// [`Self::register_model_bytes`] so multi-model CLI workspaces materialize every file cleanly.
    pub model_files: BTreeMap<String, Vec<u8>>,
    pub cad_revision: u64,
    pub toolpath_cache: ToolpathCache,
    /// Structured summary of the most recent driver toolpath generation run.
    pub last_generate_outcome: Option<DriverGenerateSummary>,
    pub active_setup_idx: usize,
    /// Composable contextual builder cursor, `ModelFeatures`, semantic tags, and `ContextSimPlan`.
    pub cursor: WorldCursor,
    sim_results: Vec<SetupSimulationResult>,
    pub driver_sim_results: Vec<DriverSimResult>,
    pub posted_files: Vec<PostOutputFile>,

    pub step_integrity: Option<StepIntegrityState>,
    pub reload_rebind: Option<ReloadRebindState>,
    pub browser_hover: Option<BrowserHoverState>,
    pub viewport_perf: Option<ViewportPerfState>,
    pub cad_state: CadState,
    pub cam_2d: Cam2dState,
    pub sketches: SketchesState,
    pub setups_state: SetupsState,
    pub fixture_plate: FixturePlateBddState,
    pub simulation: SimulationState,
    pub post_state: PostState,
    pub project_state: ProjectState,
    pub gui_state: GuiState,
    pub materials: MaterialsState,
    pub global_tools_derived_presets: GlobalToolsDerivedPresetsState,
    pub orientation_workholding: OrientationWorkholdingState,
    pub mcp_automation: McpAutomationState,
    pub cam_3d: Cam3dState,
    pub cam_boundaries: CamBoundariesState,
    pub cam_rotary: CamRotaryState,
    pub keepout_reach: KeepoutReachState,
    pub cli_full_parity: CliFullParityState,
    pub cli_human_errors: CliHumanErrorsState,
    pub cli_command_coverage: CliCommandCoverageState,
    pub mcp_http_sessions: McpHttpSessionsState,
    pub mcp_edge_coverage: McpEdgeCoverageState,
    pub cam_edge_coverage: CamEdgeCoverageState,
    pub part_placement: crate::driver::part_placement_types::PartPlacementState,
    pub nesting_patterns: crate::driver::nesting_patterns_types::NestingPatternsState,
    pub tapered_cutters: crate::driver::tapered_cutters_types::TaperedCuttersState,
    pub cross_surface_parity: crate::driver::cross_surface_parity_types::CrossSurfaceParityState,
    pub mesh_features_vcarve: crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveState,
    pub lifecycle_commands: crate::driver::lifecycle_commands_types::LifecycleCommandsState,
    pub measurement_queries: crate::driver::measurement_queries_types::MeasurementQueriesState,
    pub cam_config_commands: crate::driver::cam_config_commands_types::CamConfigCommandsState,
    pub workholding_placement_commands:
        crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandsState,
    pub project_tools_sketch_commands:
        crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandsState,
    pub models_persistence_commands:
        crate::driver::models_persistence_commands_types::ModelsPersistenceCommandsState,
    pub surface_command_parity:
        crate::driver::surface_command_parity_types::SurfaceCommandParityState,
}

impl BddWorld {
    /// Creates an empty world initialized with `rng` and the default [`DriverKind::InProcess`] driver.
    #[must_use]
    pub fn new(rng: GenCtx) -> Self {
        Self::new_with_driver(rng, DriverKind::InProcess)
    }

    /// Creates an empty world initialized with `rng` and the specified [`DriverKind`].
    #[must_use]
    pub fn new_with_driver(rng: GenCtx, driver_kind: DriverKind) -> Self {
        Self {
            rng,
            vars: ScenarioVars::new(),
            value_log: ExecutionValueLog::new(),
            driver_kind,
            driver: driver_kind.create_driver(),
            driver_invoked: false,
            prefix_cache_eligible: true,
            session: None,
            cad_doc: None,
            primary_model_bytes: None,
            model_files: BTreeMap::new(),
            cad_revision: 1,
            toolpath_cache: ToolpathCache::new(64),
            last_generate_outcome: None,
            active_setup_idx: 0,
            cursor: WorldCursor::default(),
            sim_results: Vec::new(),
            driver_sim_results: Vec::new(),
            posted_files: Vec::new(),
            step_integrity: None,
            reload_rebind: None,
            browser_hover: None,
            viewport_perf: None,
            cad_state: CadState::default(),
            cam_2d: Cam2dState::default(),
            sketches: SketchesState::default(),
            setups_state: SetupsState::default(),
            fixture_plate: FixturePlateBddState::default(),
            simulation: SimulationState::default(),
            post_state: PostState::default(),
            project_state: ProjectState::default(),
            gui_state: GuiState::default(),
            materials: MaterialsState::default(),
            global_tools_derived_presets: GlobalToolsDerivedPresetsState::default(),
            orientation_workholding: OrientationWorkholdingState::default(),
            mcp_automation: McpAutomationState::default(),
            cam_3d: Cam3dState::default(),
            cam_boundaries: CamBoundariesState::default(),
            cam_rotary: CamRotaryState::default(),
            keepout_reach: KeepoutReachState::default(),
            cli_full_parity: CliFullParityState::default(),
            cli_human_errors: CliHumanErrorsState::default(),
            cli_command_coverage: CliCommandCoverageState::default(),
            mcp_http_sessions: McpHttpSessionsState::default(),
            mcp_edge_coverage: McpEdgeCoverageState::default(),
            cam_edge_coverage: CamEdgeCoverageState::default(),
            part_placement: Default::default(),
            nesting_patterns: Default::default(),
            tapered_cutters: Default::default(),
            cross_surface_parity: Default::default(),
            mesh_features_vcarve: Default::default(),
            lifecycle_commands: Default::default(),
            measurement_queries: Default::default(),
            cam_config_commands: Default::default(),
            workholding_placement_commands: Default::default(),
            project_tools_sketch_commands: Default::default(),
            models_persistence_commands: Default::default(),
            surface_command_parity: Default::default(),
        }
    }

    /// Returns a read-only reference to the active [`ProjectDocument`], if installed.
    #[must_use]
    pub fn project_doc(&self) -> Option<&ProjectDocument> {
        self.session.as_ref().map(ProjectSession::doc)
    }

    /// Returns a read-only reference to the active [`ProjectSession`], if installed.
    #[must_use]
    pub fn session(&self) -> Option<&ProjectSession> {
        self.session.as_ref()
    }

    /// Installs a freshly constructed or driver-returned [`ProjectDocument`] into this world.
    pub fn install_project(&mut self, project: ProjectDocument) {
        self.session = Some(ProjectSession::new(project));
    }

    /// Installs a complete [`ProjectSession`] (preserving its [`chip_project::UndoHistory`]) into
    /// this world.
    pub fn install_session(&mut self, session: ProjectSession) {
        self.session = Some(session);
    }

    /// Clears any installed [`ProjectSession`] from this world.
    pub fn clear_project(&mut self) {
        self.session = None;
    }

    /// Temporarily removes `(ProjectDocument, UndoHistory)` for split-borrow driver dispatches;
    /// callers must restore via [`Self::restore_project_parts`].
    pub(crate) fn take_project_parts(
        &mut self,
    ) -> Option<(ProjectDocument, chip_project::UndoHistory)> {
        self.session.take().map(ProjectSession::into_parts)
    }

    /// Restores a `(ProjectDocument, UndoHistory)` pair previously taken by
    /// [`Self::take_project_parts`].
    pub(crate) fn restore_project_parts(
        &mut self,
        project: ProjectDocument,
        history: chip_project::UndoHistory,
    ) {
        self.session = Some(ProjectSession::from_parts(project, history));
    }

    /// Takes the owned [`ProjectDocument`] out of `self.session` (if present); callers reinstall
    /// via [`Self::install_project`].
    pub(crate) fn take_project_doc(&mut self) -> Option<ProjectDocument> {
        self.session.take().map(ProjectSession::into_document)
    }

    /// Executes `f` against the owned [`ProjectDocument`] while preserving
    /// [`chip_project::UndoHistory`], returning `None` if no project is installed.
    pub(crate) fn with_project_setup<T>(
        &mut self,
        f: impl FnOnce(&mut ProjectDocument) -> T,
    ) -> Option<T> {
        let (mut doc, history) = self.session.take()?.into_parts();
        let out = f(&mut doc);
        self.session = Some(ProjectSession::from_parts(doc, history));
        Some(out)
    }

    /// Opens a scoped RAII [`ProjectDocGuard`] over `self.session`'s owned [`ProjectDocument`],
    /// automatically restoring `(ProjectDocument, UndoHistory)` back into [`ProjectSession`] on
    /// drop (including on early `?` returns).
    pub(crate) fn edit_project_doc(&mut self) -> Result<ProjectDocGuard<'_>, StepError> {
        let (doc, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        Ok(ProjectDocGuard {
            world: self,
            doc,
            history,
        })
    }

    /// Opens a scoped RAII [`SetupGuard`] over `setup_idx` inside `self.session`.
    pub(crate) fn edit_setup_doc(&mut self, setup_idx: usize) -> Result<SetupGuard<'_>, StepError> {
        let setup_count = self
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .setups
            .len();
        if setup_idx >= setup_count {
            return Err(StepError::MissingState(format!(
                "active setup index {setup_idx} out of bounds (setups.len()={setup_count})"
            )));
        }
        let guard = self.edit_project_doc()?;
        Ok(SetupGuard { guard, setup_idx })
    }

    /// Opens a scoped RAII [`OpGuard`] over `(setup_idx, op_idx)` inside `self.session`.
    pub(crate) fn edit_op_doc(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
    ) -> Result<OpGuard<'_>, StepError> {
        let (setup_count, op_count) = {
            let proj = self
                .project_doc()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            let sc = proj.setups.len();
            let oc = proj.setups.get(setup_idx).map(|s| s.operations.len());
            (sc, oc)
        };
        let Some(op_count) = op_count else {
            return Err(StepError::MissingState(format!(
                "active setup index {setup_idx} out of bounds (setups.len()={setup_count})"
            )));
        };
        if op_idx >= op_count {
            return Err(StepError::MissingState(format!(
                "active operation index {op_idx} out of bounds in setup {setup_idx}"
            )));
        }
        let guard = self.edit_project_doc()?;
        Ok(OpGuard {
            guard,
            setup_idx,
            op_idx,
        })
    }

    /// Ensures a contextual project exists and returns a scoped RAII [`ProjectDocGuard`] over it.
    pub(crate) fn edit_contextual_project(&mut self) -> ProjectDocGuard<'_> {
        self.ensure_contextual_project();
        let (doc, history) = self
            .session
            .take()
            .map(ProjectSession::into_parts)
            .unwrap_or_else(|| {
                let mut fallback = ProjectDocument::new("Contextual BDD Project");
                fallback.setups.clear();
                (fallback, UndoHistory::default())
            });
        ProjectDocGuard {
            world: self,
            doc,
            history,
        }
    }

    /// Executes a typed [`ProjectCommand`] against `self.session` via [`ProjectSession::execute`].
    pub fn execute_project_command(
        &mut self,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, StepError> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        session
            .execute(cmd)
            .map_err(|e| StepError::Execution(format!("ProjectSession::execute failed: {e}")))
    }

    /// Dispatches a Phase 46 core workflow command through `self.driver` with clean split borrows.
    pub fn dispatch_part_placement(
        &mut self,
        req: crate::driver::part_placement_types::PartPlacementRequest,
    ) -> Result<crate::driver::part_placement_types::PartPlacementOutcome, StepError> {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let res = self
            .driver
            .part_placement_execute(&mut project, &self.model_files, req);
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a Phase 47 core workflow command through `self.driver` with clean split borrows.
    pub fn dispatch_nesting_patterns(
        &mut self,
        req: crate::driver::nesting_patterns_types::NestingPatternsRequest,
    ) -> Result<crate::driver::nesting_patterns_types::NestingPatternsOutcome, StepError> {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let res = self
            .driver
            .nesting_patterns_execute(&mut project, &self.model_files, req);
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a Phase 49 core workflow command through `self.driver` with clean split borrows.
    pub fn dispatch_tapered_cutters(
        &mut self,
        req: crate::driver::tapered_cutters_types::TaperedCuttersRequest,
    ) -> Result<crate::driver::tapered_cutters_types::TaperedCuttersOutcome, StepError> {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let res = self
            .driver
            .tapered_cutters_execute(&mut project, &self.model_files, req);
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a Phase 50 core workflow command through `self.driver` with clean split borrows.
    pub fn dispatch_cross_surface_parity(
        &mut self,
        req: crate::driver::cross_surface_parity_types::CrossSurfaceParityRequest,
    ) -> Result<crate::driver::cross_surface_parity_types::CrossSurfaceParityOutcome, StepError>
    {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let res = self
            .driver
            .cross_surface_parity_execute(&mut project, &self.model_files, req);
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a Phase 53 lifecycle command through `self.driver` with clean split borrows.
    pub fn dispatch_lifecycle_command(
        &mut self,
        req: crate::driver::lifecycle_commands_types::LifecycleCommandRequest,
    ) -> Result<crate::driver::lifecycle_commands_types::LifecycleCommandOutcome, StepError> {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let cad_doc = self.cad_doc.as_ref();
        let res = self.driver.lifecycle_command_execute(
            &mut project,
            &self.model_files,
            cad_doc,
            self.cad_revision,
            &mut self.toolpath_cache,
            req,
        );
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a Phase 55 Core CAM editing command through `self.driver` with clean split borrows.
    pub fn dispatch_cam_config_command(
        &mut self,
        req: crate::driver::cam_config_commands_types::CamConfigCommandRequest,
    ) -> Result<crate::driver::cam_config_commands_types::CamConfigCommandOutcome, StepError> {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let cad_doc = self.cad_doc.as_ref();
        let res = self.driver.cam_config_command_execute(
            &mut project,
            &self.model_files,
            cad_doc,
            self.cad_revision,
            &mut self.toolpath_cache,
            req,
        );
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Executes a typed [`ProjectCommand`] against `self.session` via
    /// [`ProjectSession::execute_with_context`] using loaded part CAD documents and primary CAD.
    pub fn execute_project_command_with_context(
        &mut self,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, StepError> {
        let (part_cads, custom_fonts) = {
            let proj = self
                .project_doc()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            (
                crate::driver::load_part_cads_from_files(proj, &self.model_files)
                    .unwrap_or_default(),
                proj.load_custom_fonts(None),
            )
        };
        let mut qctx = chip_project::QueryContext::empty().with_cad_docs(&part_cads);
        if let Some(ref primary) = self.cad_doc {
            qctx = qctx.with_primary_cad(primary);
        }
        if !custom_fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&custom_fonts);
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        session.execute_with_context(cmd, &qctx).map_err(|e| {
            StepError::Execution(format!("ProjectSession::execute_with_context failed: {e}"))
        })
    }

    /// Dispatches a Phase 56 Workholding / Placement command through `self.driver` with clean split borrows.
    pub fn dispatch_workholding_placement_command(
        &mut self,
        req: crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest,
    ) -> Result<
        crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome,
        StepError,
    > {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let cad_doc = self.cad_doc.as_ref();
        let res = self.driver.workholding_placement_command_execute(
            &mut project,
            &self.model_files,
            cad_doc,
            self.cad_revision,
            &mut self.toolpath_cache,
            req,
        );
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a Project/Tool or 2D Sketch command parity request through `self.driver` with
    /// clean split borrows.
    pub fn dispatch_project_tools_sketch_command(
        &mut self,
        req: crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest,
    ) -> Result<
        crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome,
        StepError,
    > {
        let (mut project, history) = self
            .session
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?
            .into_parts();
        let cad_doc = self.cad_doc.as_ref();
        let res = self.driver.project_tools_sketch_command_execute(
            &mut project,
            &self.model_files,
            cad_doc,
            self.cad_revision,
            &mut self.toolpath_cache,
            req,
        );
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a CAD Model Management, Reload, Persistence (`D8`), or Filtered Generation
    /// (`D9`) command parity request through `self.driver` with clean split borrows.
    pub fn dispatch_models_persistence_command(
        &mut self,
        req: crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest,
    ) -> Result<
        crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome,
        StepError,
    > {
        let (mut project, history) = self
            .session
            .take()
            .map(ProjectSession::into_parts)
            .unwrap_or_else(|| {
                (
                    ProjectDocument::new("Pending Project"),
                    chip_project::UndoHistory::default(),
                )
            });
        let cad_doc = self.cad_doc.as_ref();
        let res = self.driver.models_persistence_command_execute(
            &mut project,
            &self.model_files,
            cad_doc,
            self.cad_revision,
            &mut self.toolpath_cache,
            req,
        );
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Dispatches a typed command-completeness, automation parity, canonical DTO, desktop safety
    /// gate, or machine setup library / load-time drift request through the active [`BddDriver`].
    pub fn dispatch_surface_command_parity(
        &mut self,
        req: crate::driver::surface_command_parity_types::SurfaceCommandParityRequest,
    ) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>
    {
        let (mut project, history) = self
            .session
            .take()
            .map(ProjectSession::into_parts)
            .unwrap_or_else(|| {
                (
                    ProjectDocument::new("Pending Project"),
                    chip_project::UndoHistory::default(),
                )
            });
        let cad_doc = self.cad_doc.as_ref();
        let res = self.driver.surface_command_parity_execute(
            &mut project,
            &self.model_files,
            cad_doc,
            self.cad_revision,
            &mut self.toolpath_cache,
            req,
        );
        self.session = Some(ProjectSession::from_parts(project, history));
        self.driver_invoked = true;
        res
    }

    /// Marks that a real driver action was exercised during this scenario execution.
    pub fn mark_driver_exercised(&mut self) {
        self.driver_invoked = true;
    }

    /// Returns a read-only slice of cached full simulation results (for driver query envs and
    /// prefix-cache snapshots).
    #[must_use]
    pub(crate) fn sim_results_slice(&self) -> &[SetupSimulationResult] {
        &self.sim_results
    }

    /// Returns the cached full simulation result for `setup_idx`, if present.
    #[must_use]
    pub(crate) fn sim_result_at(&self, setup_idx: usize) -> Option<&SetupSimulationResult> {
        self.sim_results.get(setup_idx)
    }

    /// Returns `true` when at least one setup simulation has completed on the active driver or
    /// cached in-process simulation state.
    #[must_use]
    pub(crate) fn has_any_simulated_setup(&self) -> bool {
        !self.driver_sim_results.is_empty() || !self.sim_results.is_empty()
    }

    /// Replaces the cached full simulation results vector.
    pub(crate) fn set_sim_results(&mut self, results: Vec<SetupSimulationResult>) {
        self.sim_results = results;
    }

    /// Appends a full simulation result to the world cache.
    #[cfg(test)]
    pub(crate) fn record_sim_result(&mut self, result: SetupSimulationResult) {
        self.sim_results.push(result);
    }

    /// Replaces the cached full simulation results with an optional single setup result.
    pub(crate) fn replace_sim_result(&mut self, result: Option<SetupSimulationResult>) {
        self.sim_results.clear();
        if let Some(full) = result {
            self.sim_results.push(full);
        }
    }

    /// Executes a read-only Phase 54 driver query with clean split borrows across `self.driver`
    /// and the rest of `BddWorld`, marking the driver exercised automatically.
    pub fn query_with_driver<T>(
        &mut self,
        f: impl FnOnce(
            &mut dyn BddDriver,
            &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        ) -> Result<T, StepError>,
    ) -> Result<T, StepError> {
        let env = crate::driver::measurement_queries_types::DriverQueryEnv {
            project: self.session.as_ref().map(ProjectSession::doc),
            cad_doc: self.cad_doc.as_ref(),
            primary_model_bytes: self
                .primary_model_bytes
                .as_ref()
                .map(|(n, b)| (n.as_str(), b.as_slice())),
            model_files: &self.model_files,
            cad_revision: self.cad_revision,
            toolpath_cache: &self.toolpath_cache,
            sim_results: &self.sim_results,
            tool_library: None,
            project_dir: None,
            has_simulated_setup: !self.driver_sim_results.is_empty()
                || !self.sim_results.is_empty(),
        };
        let out = f(self.driver.as_mut(), &env)?;
        self.driver_invoked = true;
        Ok(out)
    }

    /// Records a scenario variable assignment in [`Self::value_log`].
    pub fn record_var(
        &mut self,
        name: impl Into<String>,
        value: impl Into<String>,
        range: impl Into<String>,
    ) {
        self.value_log.record_var_assigned(name, value, range);
    }

    /// Records a concrete resolved step dispatched at `step_idx` in [`Self::value_log`].
    pub fn record_resolved_step(
        &mut self,
        step_idx: usize,
        kind: StepKind,
        raw_text: impl Into<String>,
        resolved_text: impl Into<String>,
    ) {
        self.value_log
            .record_step_resolved(step_idx, kind, raw_text, resolved_text);
    }

    /// Records a key user-observable value produced or verified during the current step.
    pub fn record_observation(&mut self, label: impl Into<String>, value: impl Into<String>) {
        self.value_log.record_observation(label, value);
    }

    /// Asserts the active driver supports GUI interaction (`InProcess` or `Gui`) and marks it exercised.
    pub fn require_gui(&mut self, action: &str) -> Result<(), StepError> {
        self.driver.require_gui(action)?;
        self.driver_invoked = true;
        self.prefix_cache_eligible = false;
        Ok(())
    }

    /// Opens an isolated headless desktop GUI session via the active [`BddDriver`].
    pub fn open_desktop_session(
        &mut self,
        theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), StepError> {
        let session = self.driver.open_desktop_session(theme)?;
        self.driver_invoked = true;
        self.prefix_cache_eligible = false;
        Ok(session)
    }

    /// Asserts the active driver is `InProcess`, returning [`StepError::UnsupportedByDriver`] otherwise.
    pub fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        self.driver.require_in_process_only(action)
    }

    /// Records raw bytes for the primary CAD model so filesystem-backed drivers (e.g. `CliDriver`)
    /// can materialize the exact CAD file on disk, keeping `model_files` synchronized.
    pub fn set_primary_model_bytes(&mut self, file_name: impl Into<String>, bytes: Vec<u8>) {
        let name = file_name.into();
        self.model_files.insert(name.clone(), bytes.clone());
        self.primary_model_bytes = Some((name, bytes));
    }

    /// Registers an additional (or initial) disk-backed CAD/fixture model file under `rel_path`.
    /// When `primary_model_bytes` is not yet set, also populates `primary_model_bytes` for
    /// backward compatibility with single-model driver helpers.
    pub fn register_model_bytes(&mut self, rel_path: impl Into<String>, bytes: Vec<u8>) {
        let path = rel_path.into();
        if self.primary_model_bytes.is_none() {
            self.primary_model_bytes = Some((path.clone(), bytes.clone()));
        }
        self.model_files.insert(path, bytes);
    }

    /// Synchronizes both `self.active_setup_idx` and `self.cursor.active_setup_idx`, clearing the
    /// active operation slot when switching setups.
    pub fn set_active_setup(&mut self, setup_idx: usize) {
        self.active_setup_idx = setup_idx;
        self.cursor.active_setup_idx = Some(setup_idx);
        self.cursor.active_op_idx = None;
    }

    /// Implicitly initializes a clean contextual [`ProjectDocument`] (starting with empty setups
    /// so explicit setup steps establish the active setup cursor), clearing toolpath/simulation
    /// caches, registered model files, and [`WorldCursor`].
    pub fn reset_contextual_project(&mut self) {
        let mut project = ProjectDocument::new("Contextual BDD Project");
        project.setups.clear();
        self.session = Some(ProjectSession::new(project));
        self.cad_doc = None;
        self.primary_model_bytes = None;
        self.model_files.clear();
        self.cad_revision = 1;
        self.toolpath_cache.clear();
        self.last_generate_outcome = None;
        self.active_setup_idx = 0;
        self.sim_results.clear();
        self.driver_sim_results.clear();
        self.posted_files.clear();
        self.cursor.reset();
    }

    /// Ensures a contextual [`ProjectDocument`] exists on `self`, implicitly calling
    /// [`Self::reset_contextual_project`] when no project has been initialized yet.
    pub fn ensure_contextual_project(&mut self) {
        if self.session.is_none() {
            self.reset_contextual_project();
        }
    }
}

/// Scoped RAII guard for mutating the owned [`ProjectDocument`] inside [`BddWorld::session`] while
/// preserving [`UndoHistory`] on drop.
pub(crate) struct ProjectDocGuard<'a> {
    world: &'a mut BddWorld,
    doc: ProjectDocument,
    history: UndoHistory,
}

impl Deref for ProjectDocGuard<'_> {
    type Target = ProjectDocument;

    fn deref(&self) -> &Self::Target {
        &self.doc
    }
}

impl DerefMut for ProjectDocGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.doc
    }
}

impl Drop for ProjectDocGuard<'_> {
    fn drop(&mut self) {
        let doc = std::mem::replace(&mut self.doc, ProjectDocument::new(""));
        let history = std::mem::take(&mut self.history);
        self.world.restore_project_parts(doc, history);
    }
}

/// Scoped RAII guard for mutating a single validated [`Setup`] inside [`BddWorld::session`].
pub(crate) struct SetupGuard<'a> {
    guard: ProjectDocGuard<'a>,
    setup_idx: usize,
}

impl Deref for SetupGuard<'_> {
    type Target = Setup;

    fn deref(&self) -> &Self::Target {
        &self.guard.setups[self.setup_idx]
    }
}

impl DerefMut for SetupGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard.setups[self.setup_idx]
    }
}

/// Scoped RAII guard for mutating a single validated [`Operation`] inside [`BddWorld::session`].
pub(crate) struct OpGuard<'a> {
    guard: ProjectDocGuard<'a>,
    setup_idx: usize,
    op_idx: usize,
}

impl Deref for OpGuard<'_> {
    type Target = Operation;

    fn deref(&self) -> &Self::Target {
        &self.guard.setups[self.setup_idx].operations[self.op_idx]
    }
}

impl DerefMut for OpGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard.setups[self.setup_idx].operations[self.op_idx]
    }
}
