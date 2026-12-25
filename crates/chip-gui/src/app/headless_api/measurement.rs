//! Read-only headless observation helpers & Measure-workflow command hooks on [`ChipCutterApp`]
//! backing Wave 3's `GuiDriver` for all Part-A HUD parity cards and Tools B1–B6.
//!
//! Every observation helper delegates strictly through `tab.doc_session.query(ProjectQuery::...,
//! &ctx)` (zero direct document mutation), and [`ChipCutterApp::set_operation_bottom_z_from_measure_headless`]
//! executes [`ProjectCommand::SetOperationBottomHeightWcs`] transactionally with atomic Undo.

use chip_cad::{CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport};
use chip_cam::ToolpathInspectionReport;
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectQuery, QueryError, QueryOutcome,
    SetupClearanceReport, SetupInspectionReport, SetupToolpathSummaryReport,
};
use chip_sim::{SimulationMetricsReport, StockCaliperProbe, StockCaliperReport};
use chip_sketch::SketchInspectionReport;
use chip_tools::ToolProfileReport;

use crate::{
    app::ChipCutterApp,
    panels::{InspectorFocus, ViewportPickMode},
    viewport::MeasureSourceMode,
};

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
        match self.query_active_tab(ProjectQuery::InspectCadModel {
            model_key: model_key.map(str::to_string),
            include_topology,
            expansion_seed_face,
        })? {
            QueryOutcome::CadModelInspection(rep) => Ok(rep),
            _ => Err(QueryError::ModelNotFound {
                model_key: model_key.map(str::to_string),
            }),
        }
    }

    /// Part A1 / Tool B6: Observes exact WCS single-or-pair CAD/sketch/mesh measurement via
    /// `ProjectQuery::MeasureCad`.
    pub fn observe_cad_measure_headless(
        &self,
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        target_b: Option<CadMeasureTargetSpec>,
    ) -> Result<CadMeasurementReport, QueryError> {
        match self.query_active_tab(ProjectQuery::MeasureCad {
            setup_idx,
            target_a,
            target_b,
        })? {
            QueryOutcome::CadMeasurement(rep) => Ok(rep),
            _ => Err(QueryError::IncompatibleMeasurePair {
                reason: "unexpected query outcome".to_string(),
            }),
        }
    }

    /// Part A2: Observes canonical single-setup / multi-setup simulation metrology via
    /// `ProjectQuery::QuerySimulationMetrics` (matching the Simulation Timeline HUD).
    pub fn observe_simulation_metrics_headless(
        &self,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<SimulationMetricsReport, QueryError> {
        match self.query_active_tab(ProjectQuery::QuerySimulationMetrics {
            setup_idx,
            include_multi_setup,
            include_surface_finish,
        })? {
            QueryOutcome::SimulationMetrics(rep) => Ok(rep),
            _ => Err(QueryError::SimulationNotAvailable {
                setup_id: String::new(),
            }),
        }
    }

    /// Part A3: Observes the unified Resolved Setup Summary card readout via
    /// `ProjectQuery::InspectSetup`.
    pub fn observe_setup_inspection_headless(
        &self,
        setup_idx: usize,
    ) -> Result<SetupInspectionReport, QueryError> {
        match self.query_active_tab(ProjectQuery::InspectSetup { setup_idx })? {
            QueryOutcome::SetupInspection(rep) => Ok(rep),
            _ => Err(QueryError::SetupResolutionFailed {
                setup_id: String::new(),
                reason: "unexpected query outcome".to_string(),
            }),
        }
    }

    /// Part A4: Observes the Diagnostics panel's per-operation toolpath summary via
    /// `ProjectQuery::InspectToolpathSummary`.
    pub fn observe_toolpath_summary_headless(
        &self,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<SetupToolpathSummaryReport, QueryError> {
        match self.query_active_tab(ProjectQuery::InspectToolpathSummary { setup_idx, op_idx })? {
            QueryOutcome::ToolpathSummary(rep) => Ok(rep),
            _ => Err(QueryError::ToolpathNotGenerated {
                setup_id: String::new(),
                op_id: String::new(),
            }),
        }
    }

    /// Tool B1: Activates Measure mode in `SimulatedStock` source mode, executes
    /// `ProjectQuery::ProbeSimulatedStock` against `setup_idx`, stores the readout on
    /// `measure_state.stock_caliper`, and syncs the 3D caliper span/leader gizmo.
    pub fn probe_simulated_stock_headless(
        &mut self,
        setup_idx: usize,
        probe: StockCaliperProbe,
    ) -> Result<StockCaliperReport, QueryError> {
        let Some(tab_idx) = self.tab_manager.active_tab_idx else {
            return Err(QueryError::SetupOutOfRange {
                setup_idx,
                setup_count: 0,
            });
        };
        {
            let tab = &mut self.tab_manager.tabs[tab_idx];
            tab.selection.pick_mode = ViewportPickMode::Measure;
            tab.selection.measure_state.stock_caliper.source_mode =
                MeasureSourceMode::SimulatedStock;
        }
        let outcome = self.tab_manager.tabs[tab_idx].query_project(
            ProjectQuery::ProbeSimulatedStock { setup_idx, probe },
            Some(&self.global_tools),
        );
        let tab = &mut self.tab_manager.tabs[tab_idx];
        match outcome {
            Ok(QueryOutcome::StockCaliper(rep)) => {
                tab.selection.measure_state.stock_caliper.last_report = Some(rep.clone());
                tab.selection.measure_state.stock_caliper.last_error = None;
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                Ok(rep)
            }
            Ok(_) => {
                let err = QueryError::InvalidProbeGeometry {
                    reason: "unexpected query outcome".to_string(),
                };
                tab.selection.measure_state.stock_caliper.last_error = Some(err.to_string());
                Err(err)
            }
            Err(err) => {
                tab.selection.measure_state.stock_caliper.last_error =
                    Some(format!("[{}] {err}", err.error_code()));
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                Err(err)
            }
        }
    }

    /// Tool B1: Returns the latest Simulated Stock Caliper report held on the active tab's Measure
    /// overlay state (read-only).
    #[must_use]
    pub fn observe_last_stock_caliper_report_headless(&self) -> Option<&StockCaliperReport> {
        self.tab_manager
            .active_tab()
            .and_then(|t| t.selection.measure_state.stock_caliper.last_report.as_ref())
    }

    /// Tool B1: Returns the latest Simulated Stock Caliper error banner text, if any.
    #[must_use]
    pub fn observe_last_stock_caliper_error_headless(&self) -> Option<&str> {
        self.tab_manager.active_tab().and_then(|t| {
            t.selection
                .measure_state
                .stock_caliper
                .last_error
                .as_deref()
        })
    }

    /// Tool B2: Observes the Operation Toolpath Inspector card readout via
    /// `ProjectQuery::InspectToolpath`.
    pub fn observe_toolpath_inspection_headless(
        &self,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<ToolpathInspectionReport, QueryError> {
        match self.query_active_tab(ProjectQuery::InspectToolpath {
            setup_idx,
            op_idx,
            include_clearances,
        })? {
            QueryOutcome::ToolpathInspection(rep) => Ok(rep),
            _ => Err(QueryError::ToolpathNotGenerated {
                setup_id: String::new(),
                op_id: String::new(),
            }),
        }
    }

    /// Tool B3: Observes the Setup Layout & Workholding Clearances card readout via
    /// `ProjectQuery::MeasureSetupClearances`.
    pub fn observe_setup_clearances_headless(
        &self,
        setup_idx: usize,
    ) -> Result<SetupClearanceReport, QueryError> {
        match self.query_active_tab(ProjectQuery::MeasureSetupClearances { setup_idx })? {
            QueryOutcome::SetupClearances(rep) => Ok(rep),
            _ => Err(QueryError::SetupResolutionFailed {
                setup_id: String::new(),
                reason: "unexpected query outcome".to_string(),
            }),
        }
    }

    /// Tool B4: Observes the Sketch Dimension & Topology Inspector card readout via
    /// `ProjectQuery::InspectSketch`.
    pub fn observe_sketch_inspection_headless(
        &self,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<SketchInspectionReport, QueryError> {
        match self.query_active_tab(ProjectQuery::InspectSketch {
            sketch_id: sketch_id.to_string(),
            measure_pair,
            setup_idx,
        })? {
            QueryOutcome::SketchInspection(rep) => Ok(rep),
            _ => Err(QueryError::SketchNotFound {
                sketch_id: sketch_id.to_string(),
            }),
        }
    }

    /// Tool B5: Observes the Tool Library Axial `dZ` Profile Caliper readout via
    /// `ProjectQuery::InspectToolProfile` (also updating `modals.tool_library.caliper_dz_mm` when
    /// `probe_dz_mm` is non-empty).
    pub fn observe_tool_profile_headless(
        &mut self,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<ToolProfileReport, QueryError> {
        if let Some(&first_dz) = probe_dz_mm.first() {
            self.modals.tool_library.caliper_dz_mm = first_dz;
        }
        match self.query_active_tab(ProjectQuery::InspectToolProfile {
            tool_id: tool_id.to_string(),
            probe_dz_mm: probe_dz_mm.to_vec(),
        })? {
            QueryOutcome::ToolProfile(rep) => Ok(rep),
            _ => Err(QueryError::ToolNotFound {
                tool_id: tool_id.to_string(),
            }),
        }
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
        let outcome = tab.execute_command(ProjectCommand::SetOperationBottomHeightWcs {
            setup_idx,
            op_idx,
            z_wcs,
        })?;
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(outcome)
    }
}
