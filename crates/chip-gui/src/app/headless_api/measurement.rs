//! Read-only headless observation helpers & Measure-workflow command hooks on [`ChipCutterApp`]
//! backing Wave 3's `GuiDriver` for all Part-A HUD parity cards and Tools B1–B6.
//!
//! Every observation helper delegates strictly through `tab.doc_session.query(ProjectQuery::...,
//! &ctx)` (zero direct document mutation), and [`ChipCutterApp::set_operation_bottom_z_from_measure_headless`]
//! executes [`ProjectCommand::SetOperationBottomHeightWcs`] transactionally with atomic Undo.

use chip_cad::{CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport};
use chip_cam::ToolpathInspectionReport;
use chip_project::{
    CommandError, CommandOutcome, ProjectQuery, QueryError, QueryOutcome, SetupClearanceReport,
    SetupInspectionReport, SetupToolpathSummaryReport,
};
use chip_sim::{SimulationMetricsReport, StockCaliperProbe, StockCaliperReport};
use chip_sketch::SketchInspectionReport;
use chip_tools::ToolProfileReport;

use crate::{
    app::ChipCutterApp,
    panels::{InspectorFocus, ViewportPickMode},
    viewport::MeasureSourceMode,
};

fn unexpected_query_outcome() -> QueryError {
    QueryError::SetupResolutionFailed {
        setup_id: String::new(),
        reason: "unexpected query outcome".to_string(),
    }
}

macro_rules! extract_query_outcome {
    ($res:expr, $pat:pat => $val:expr) => {
        match $res {
            $pat => Ok($val),
            _ => Err(unexpected_query_outcome()),
        }
    };
}

impl ChipCutterApp {
    fn query_active_tab(&self, query: ProjectQuery) -> Result<QueryOutcome, QueryError> {
        let Some(tab) = self.tab_manager.active_tab() else {
            return Err(QueryError::SetupOutOfRange {
                setup_idx: 0,
                setup_count: 0,
            });
        };
        tab.query_project(query, Some(&self.global_tools))
    }

    /// Part A1 / Tool B6: Observes canonical CAD model & surface topology inspection via
    /// `ProjectQuery::InspectCadModel` on the active tab's [`chip_project::ProjectSession`].
    pub fn observe_cad_model_inspection_headless(
        &self,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<CadModelInspectionReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::InspectCadModel {
                model_key: model_key.map(str::to_string),
                include_topology,
                expansion_seed_face,
            })?,
            QueryOutcome::CadModelInspection(rep) => rep
        )
    }

    /// Part A1 / Tool B6: Observes exact WCS single-or-pair CAD/sketch/mesh measurement via
    /// `ProjectQuery::MeasureCad`.
    pub fn observe_cad_measure_headless(
        &self,
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        target_b: Option<CadMeasureTargetSpec>,
    ) -> Result<CadMeasurementReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::MeasureCad {
                setup_idx,
                target_a,
                target_b,
            })?,
            QueryOutcome::CadMeasurement(rep) => rep
        )
    }

    /// Part A2: Observes canonical single-setup / multi-setup simulation metrology via
    /// `ProjectQuery::QuerySimulationMetrics` (matching the Simulation Timeline HUD).
    pub fn observe_simulation_metrics_headless(
        &self,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<SimulationMetricsReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::QuerySimulationMetrics {
                setup_idx,
                include_multi_setup,
                include_surface_finish,
            })?,
            QueryOutcome::SimulationMetrics(rep) => rep
        )
    }

    /// Part A3: Observes the unified Resolved Setup Summary card readout via
    /// `ProjectQuery::InspectSetup`.
    pub fn observe_setup_inspection_headless(
        &self,
        setup_idx: usize,
    ) -> Result<SetupInspectionReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::InspectSetup { setup_idx })?,
            QueryOutcome::SetupInspection(rep) => rep
        )
    }

    /// Part A4: Observes the Diagnostics panel's per-operation toolpath summary via
    /// `ProjectQuery::InspectToolpathSummary`.
    pub fn observe_toolpath_summary_headless(
        &self,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<SetupToolpathSummaryReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::InspectToolpathSummary { setup_idx, op_idx })?,
            QueryOutcome::ToolpathSummary(rep) => rep
        )
    }

    /// Tool B1: Activates Measure mode in `SimulatedStock` source mode, executes
    /// `ProjectQuery::ProbeSimulatedStock` against `setup_idx`, stores the readout on
    /// `measure_state.stock_caliper`, and syncs the 3D caliper span/leader gizmo.
    pub fn probe_simulated_stock_headless(
        &mut self,
        setup_idx: usize,
        probe: StockCaliperProbe,
    ) -> Result<StockCaliperReport, QueryError> {
        let Some(tab_idx) = self.tab_manager.active_project_tab_idx() else {
            return Err(QueryError::SetupOutOfRange {
                setup_idx,
                setup_count: 0,
            });
        };
        if let Some(tab) = self.tab_manager.project_tab_at_mut(tab_idx) {
            tab.selection.pick_mode = ViewportPickMode::Measure;
            tab.selection.measure_state.stock_caliper.source_mode =
                MeasureSourceMode::SimulatedStock;
        }
        let outcome = self
            .tab_manager
            .project_tab_at(tab_idx)
            .ok_or(QueryError::SetupOutOfRange {
                setup_idx,
                setup_count: 0,
            })?
            .query_project(
                ProjectQuery::ProbeSimulatedStock { setup_idx, probe },
                Some(&self.global_tools),
            )
            .and_then(|o| extract_query_outcome!(o, QueryOutcome::StockCaliper(rep) => rep));
        let tab =
            self.tab_manager
                .project_tab_at_mut(tab_idx)
                .ok_or(QueryError::SetupOutOfRange {
                    setup_idx,
                    setup_count: 0,
                })?;
        match outcome {
            Ok(rep) => {
                tab.selection.measure_state.stock_caliper.last_report = Some(rep.clone());
                tab.selection.measure_state.stock_caliper.last_error = None;
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                Ok(rep)
            }
            Err(err) => {
                tab.selection.measure_state.stock_caliper.last_error =
                    Some(format!("[{}] {err}", err.error_code()));
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                Err(err)
            }
        }
    }

    /// Tool B2: Observes the Operation Toolpath Inspector card readout via
    /// `ProjectQuery::InspectToolpath`.
    pub fn observe_toolpath_inspection_headless(
        &self,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<ToolpathInspectionReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::InspectToolpath {
                setup_idx,
                op_idx,
                include_clearances,
            })?,
            QueryOutcome::ToolpathInspection(rep) => rep
        )
    }

    /// Tool B3: Observes the Setup Layout & Workholding Clearances card readout via
    /// `ProjectQuery::MeasureSetupClearances`.
    pub fn observe_setup_clearances_headless(
        &self,
        setup_idx: usize,
    ) -> Result<SetupClearanceReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::MeasureSetupClearances { setup_idx })?,
            QueryOutcome::SetupClearances(rep) => rep
        )
    }

    /// Tool B4: Observes the Sketch Dimension & Topology Inspector card readout via
    /// `ProjectQuery::InspectSketch`.
    pub fn observe_sketch_inspection_headless(
        &self,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<SketchInspectionReport, QueryError> {
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::InspectSketch {
                sketch_id: sketch_id.to_string(),
                measure_pair,
                setup_idx,
            })?,
            QueryOutcome::SketchInspection(rep) => rep
        )
    }

    /// Tool B5: Observes the Tool Library Axial `dZ` Profile Caliper readout via
    /// `ProjectQuery::InspectToolProfile` (also updating the active `[T]` tab's `caliper_dz_mm`
    /// when `probe_dz_mm` is non-empty).
    pub fn observe_tool_profile_headless(
        &mut self,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<ToolProfileReport, QueryError> {
        if let Some(&first_dz) = probe_dz_mm.first()
            && let Some(tl) = self.tab_manager.active_tool_library_tab_mut()
        {
            tl.editor.caliper_dz_mm = first_dz;
        }
        extract_query_outcome!(
            self.query_active_tab(ProjectQuery::InspectToolProfile {
                tool_id: tool_id.to_string(),
                probe_dz_mm: probe_dz_mm.to_vec(),
            })?,
            QueryOutcome::ToolProfile(rep) => rep
        )
    }

    /// Executes `ProjectCommand::SetOperationBottomHeightWcs` via the Measure card's `Set Op
    /// Bottom Z` workflow with atomic Undo & Rest Machining invalidation.
    pub fn set_operation_bottom_z_from_measure_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        z_wcs: f64,
    ) -> Result<CommandOutcome, CommandError> {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return Err(CommandError::SetupOutOfRange {
                setup_idx,
                setup_count: 0,
            });
        };
        tab.selection.active_setup_idx = setup_idx;
        tab.selection.inspector_focus = InspectorFocus::Operation { setup_idx, op_idx };
        let outcome = tab.set_op_bottom_height_wcs(setup_idx, op_idx, z_wcs)?;
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(outcome)
    }
}
