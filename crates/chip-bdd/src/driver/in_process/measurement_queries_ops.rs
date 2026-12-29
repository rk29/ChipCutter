//! Phase 54 (`p54-m5`) `InProcessDriver` implementations routing all 10 read-only measurement
//! & inspection queries directly through [`ProjectSession::query`] and measured bottom-height
//! updates (+ Undo) through [`ProjectSession::execute`] / [`ProjectSession::undo`].

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectQuery, ProjectSession,
    QueryContext, QueryError, QueryOutcome, ToolpathCache,
};
use chip_sim::SetupSimulationResult;

use super::InProcessDriver;
use crate::{
    driver::{
        load_part_cads_from_files,
        measurement_queries_types::{
            CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport, DriverQueryEnv,
            SetOperationBottomHeightRequest, SetupClearanceReport, SetupInspectionReport,
            SetupToolpathSummaryReport, SimulationMetricsReport, SketchInspectionReport,
            StockCaliperProbe, StockCaliperReport, ToolProfileReport, ToolpathInspectionReport,
        },
        project_uses_multimodel_composition,
    },
    registry::StepError,
};

impl InProcessDriver {
    fn execute_p54_query(
        &self,
        env: &DriverQueryEnv<'_>,
        query: ProjectQuery,
    ) -> Result<Result<QueryOutcome, QueryError>, StepError> {
        let default_doc;
        let doc: &ProjectDocument = match env.project {
            Some(p) => p,
            None => {
                default_doc = ProjectDocument::default();
                &default_doc
            }
        };

        let part_cads = if project_uses_multimodel_composition(doc) && !env.model_files.is_empty() {
            Some(load_part_cads_from_files(doc, env.model_files)?)
        } else {
            None
        };

        let mut sim_map: BTreeMap<String, SetupSimulationResult> = self.p54_sim_results.clone();
        for (idx, sim) in env.sim_results.iter().enumerate() {
            if let Some(setup) = doc.setups.get(idx) {
                sim_map
                    .entry(setup.id.clone())
                    .or_insert_with(|| sim.clone());
            }
        }

        let custom_fonts = doc.load_custom_fonts(env.project_dir);
        let session = ProjectSession::new(doc.clone());
        let mut qctx = QueryContext::empty()
            .with_toolpath_cache(env.toolpath_cache, env.cad_revision)
            .with_sim_results(&sim_map);
        if let Some(cad) = env.cad_doc {
            qctx = qctx.with_primary_cad(cad);
        }
        if let Some(ref parts) = part_cads {
            qctx = qctx.with_cad_docs(parts);
        }
        if let Some(lib) = env.tool_library {
            qctx = qctx.with_tool_library(lib);
        }
        if !custom_fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&custom_fonts);
        }
        if let Some(dir) = env.project_dir {
            qctx = qctx.with_project_dir(dir);
        }

        Ok(session.query(query, &qctx))
    }

    pub(super) fn query_cad_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<Result<CadModelInspectionReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::InspectCadModel {
                model_key: model_key.map(str::to_string),
                include_topology,
                expansion_seed_face,
            },
        )? {
            Ok(QueryOutcome::CadModelInspection(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for InspectCadModel".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_cad_measure_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        target_b: Option<CadMeasureTargetSpec>,
    ) -> Result<Result<CadMeasurementReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::MeasureCad {
                setup_idx,
                target_a,
                target_b,
            },
        )? {
            Ok(QueryOutcome::CadMeasurement(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for MeasureCad".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_setup_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupInspectionReport, QueryError>, StepError> {
        match self.execute_p54_query(env, ProjectQuery::InspectSetup { setup_idx })? {
            Ok(QueryOutcome::SetupInspection(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for InspectSetup".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_toolpath_summary_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<Result<SetupToolpathSummaryReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::InspectToolpathSummary { setup_idx, op_idx },
        )? {
            Ok(QueryOutcome::ToolpathSummary(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for InspectToolpathSummary".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_toolpath_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<Result<ToolpathInspectionReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::InspectToolpath {
                setup_idx,
                op_idx,
                include_clearances,
            },
        )? {
            Ok(QueryOutcome::ToolpathInspection(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for InspectToolpath".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_simulation_metrics_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<Result<SimulationMetricsReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::QuerySimulationMetrics {
                setup_idx,
                include_multi_setup,
                include_surface_finish,
            },
        )? {
            Ok(QueryOutcome::SimulationMetrics(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for QuerySimulationMetrics".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn probe_simulated_stock_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
        probe: StockCaliperProbe,
    ) -> Result<Result<StockCaliperReport, QueryError>, StepError> {
        match self.execute_p54_query(env, ProjectQuery::ProbeSimulatedStock { setup_idx, probe })? {
            Ok(QueryOutcome::StockCaliper(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for ProbeSimulatedStock".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_setup_clearances_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupClearanceReport, QueryError>, StepError> {
        match self.execute_p54_query(env, ProjectQuery::MeasureSetupClearances { setup_idx })? {
            Ok(QueryOutcome::SetupClearances(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for MeasureSetupClearances".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_sketch_inspection_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<Result<SketchInspectionReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::InspectSketch {
                sketch_id: sketch_id.to_string(),
                measure_pair,
                setup_idx,
            },
        )? {
            Ok(QueryOutcome::SketchInspection(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for InspectSketch".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn query_tool_profile_impl(
        &mut self,
        env: &DriverQueryEnv<'_>,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<Result<ToolProfileReport, QueryError>, StepError> {
        match self.execute_p54_query(
            env,
            ProjectQuery::InspectToolProfile {
                tool_id: tool_id.to_string(),
                probe_dz_mm: probe_dz_mm.to_vec(),
            },
        )? {
            Ok(QueryOutcome::ToolProfile(rep)) => Ok(Ok(rep)),
            Ok(_) => Err(StepError::Execution(
                "unexpected QueryOutcome for InspectToolProfile".into(),
            )),
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn apply_measured_operation_bottom_height_impl(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &ToolpathCache,
        req: SetOperationBottomHeightRequest,
    ) -> Result<Result<CommandOutcome, CommandError>, StepError> {
        let mut session = ProjectSession::new(project.clone());
        match session.execute(ProjectCommand::SetOperationBottomHeightWcs {
            setup_idx: req.setup_idx,
            op_idx: req.op_idx,
            z_wcs: req.z_wcs,
        }) {
            Ok(outcome) => {
                *project = session.doc().clone();
                self.p54_session = Some(session);
                Ok(Ok(outcome))
            }
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn undo_measured_operation_bottom_height_impl(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        let Some(session) = self.p54_session.as_mut() else {
            return Err(StepError::MissingState(
                "no active Phase 54 ProjectSession with recorded Undo history".into(),
            ));
        };
        let label = session.undo();
        *project = session.doc().clone();
        Ok(label)
    }
}
