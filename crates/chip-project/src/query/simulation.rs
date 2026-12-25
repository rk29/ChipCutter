//! Simulation metrology & stateless post-simulation stock caliper query handlers
//! (`ProjectQuery::QuerySimulationMetrics`, `ProjectQuery::ProbeSimulatedStock`).

use chip_sim::{
    SetupSimulationResult, SimulationMetricsReport, StockCaliperError, StockCaliperProbe,
    StockCaliperReport, TabProbeSource, probe_simulated_stock,
};

use crate::document::ProjectDocument;

use super::{QueryContext, QueryError, get_setup, toolpath::lookup_op_toolpath};

pub(crate) fn handle_query_simulation_metrics(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: Option<usize>,
    include_multi_setup: bool,
    include_surface_finish: bool,
) -> Result<SimulationMetricsReport, QueryError> {
    let target_idx = match setup_idx {
        Some(idx) => {
            get_setup(doc, idx)?;
            idx
        }
        None => {
            // When omitted, pick the last simulated setup in project order (or setup 0)
            let sim_map = ctx.sim_results;
            doc.setups
                .iter()
                .rposition(|s| sim_map.is_some_and(|m| m.contains_key(&s.id)))
                .unwrap_or(0)
        }
    };
    let setup = get_setup(doc, target_idx)?;
    let sim = ctx
        .sim_results
        .and_then(|m| m.get(&setup.id))
        .ok_or_else(|| QueryError::SimulationNotAvailable {
            setup_id: setup.id.clone(),
        })?;

    let mut report = SimulationMetricsReport::from_setup_result(
        &setup.id,
        &setup.name,
        sim,
        include_surface_finish,
    );

    if include_multi_setup && let Some(sim_map) = ctx.sim_results {
        let ordered: Vec<(&str, &SetupSimulationResult)> = doc
            .setups
            .iter()
            .filter_map(|s| sim_map.get(&s.id).map(|r| (s.id.as_str(), r)))
            .collect();
        if !ordered.is_empty() {
            report.multi_setup = SimulationMetricsReport::build_multi_setup_summary(&ordered);
        }
    }

    Ok(report)
}

pub(crate) fn handle_probe_simulated_stock(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: usize,
    probe: &StockCaliperProbe,
) -> Result<StockCaliperReport, QueryError> {
    let setup = get_setup(doc, setup_idx)?;
    let sim = ctx
        .sim_results
        .and_then(|m| m.get(&setup.id))
        .ok_or_else(|| QueryError::SimulationNotAvailable {
            setup_id: setup.id.clone(),
        })?;

    // Collect tab markers from cached/direct toolpaths when VerifyTabs is requested
    let mut owned_tps = Vec::new();
    if matches!(probe, StockCaliperProbe::VerifyTabs) {
        for (op_idx, op) in setup.operations.iter().enumerate() {
            if op.suppressed {
                continue;
            }
            if let Some(tp) = lookup_op_toolpath(doc, ctx, setup_idx, op_idx) {
                let tool_radius_mm = op
                    .tool_id
                    .as_ref()
                    .and_then(|tid| {
                        doc.tools.iter().find(|t| &t.id == tid).or_else(|| {
                            ctx.tool_library
                                .and_then(|lib| lib.tools.iter().find(|t| &t.id == tid))
                        })
                    })
                    .map_or(3.0, |t| 0.5 * t.geometry.cutting_diameter_mm().max(1e-6));
                owned_tps.push((op.id.as_str(), op.name.as_str(), tool_radius_mm, tp));
            }
        }
    }
    let tab_sources: Vec<TabProbeSource<'_>> = owned_tps
        .iter()
        .map(|(op_id, op_name, tool_r, tp)| TabProbeSource {
            op_id,
            op_name,
            tool_radius_mm: *tool_r,
            tab_markers_wcs: &tp.tab_markers_wcs,
        })
        .collect();

    probe_simulated_stock(sim, probe, &tab_sources).map_err(|e| match e {
        StockCaliperError::InvalidProbeGeometry { reason } => {
            QueryError::InvalidProbeGeometry { reason }
        }
        StockCaliperError::UnsupportedStockKind { expected, actual } => {
            QueryError::InvalidProbeGeometry {
                reason: format!("probe requires {expected} stock, got {actual}"),
            }
        }
    })
}
