//! Toolpath summary and deep geometric/kinematic/clearance query handlers
//! (`ProjectQuery::InspectToolpathSummary`, `ProjectQuery::InspectToolpath`).

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, GeneratedToolpath, ToolpathInspectContext, ToolpathInspectionReport,
    ToolpathSummaryReport, inspect_toolpath, resolve_setup_fixtures, summarize_toolpath,
};
use serde::{Deserialize, Serialize};

use crate::document::ProjectDocument;

use super::{QueryContext, QueryError, get_setup, resolve_effective_cad_for_setup};

/// Aggregated summary of one or all generated operation toolpaths in a Setup (Part A4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupToolpathSummaryReport {
    pub setup_idx: usize,
    pub setup_id: String,
    pub setup_name: String,
    pub operations: Vec<ToolpathSummaryReport>,
    pub total_cutting_distance_mm: f64,
    pub total_rapid_distance_mm: f64,
    pub total_est_time_sec: f64,
}

pub(crate) fn lookup_op_toolpath(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: usize,
    op_idx: usize,
) -> Option<Arc<GeneratedToolpath>> {
    let op_id = &doc.setups.get(setup_idx)?.operations.get(op_idx)?.id;
    if let Some(direct) = ctx.direct_toolpaths
        && let Some(tp) = direct.get(op_id)
    {
        return Some(Arc::clone(tp));
    }
    if let Some(cache) = ctx.toolpath_cache {
        return cache
            .get_for_operation(doc, setup_idx, op_idx, ctx.cad_revision)
            .map(|(_, tp)| tp);
    }
    None
}

pub(crate) fn handle_inspect_toolpath_summary(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: usize,
    op_idx: Option<usize>,
) -> Result<SetupToolpathSummaryReport, QueryError> {
    let setup = get_setup(doc, setup_idx)?;
    let mut operations = Vec::new();
    let mut total_cut = 0.0_f64;
    let mut total_rapid = 0.0_f64;
    let mut total_time = 0.0_f64;

    if let Some(oidx) = op_idx {
        let op_count = setup.operations.len();
        let op = setup
            .operations
            .get(oidx)
            .ok_or(QueryError::OperationOutOfRange {
                setup_idx,
                op_idx: oidx,
                op_count,
            })?;
        let tp = lookup_op_toolpath(doc, ctx, setup_idx, oidx).ok_or_else(|| {
            QueryError::ToolpathNotGenerated {
                setup_id: setup.id.clone(),
                op_id: op.id.clone(),
            }
        })?;
        let sum = summarize_toolpath(op, &tp);
        total_cut += sum.cutting_distance_mm;
        total_rapid += sum.rapid_distance_mm;
        total_time += sum.total_est_time_sec;
        operations.push(sum);
    } else {
        for (oidx, op) in setup.operations.iter().enumerate() {
            if op.suppressed {
                continue;
            }
            if let Some(tp) = lookup_op_toolpath(doc, ctx, setup_idx, oidx) {
                let sum = summarize_toolpath(op, &tp);
                total_cut += sum.cutting_distance_mm;
                total_rapid += sum.rapid_distance_mm;
                total_time += sum.total_est_time_sec;
                operations.push(sum);
            }
        }
    }

    Ok(SetupToolpathSummaryReport {
        setup_idx,
        setup_id: setup.id.clone(),
        setup_name: setup.name.clone(),
        operations,
        total_cutting_distance_mm: total_cut,
        total_rapid_distance_mm: total_rapid,
        total_est_time_sec: total_time,
    })
}

pub(crate) fn handle_inspect_toolpath(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: usize,
    op_idx: usize,
    include_clearances: bool,
) -> Result<ToolpathInspectionReport, QueryError> {
    let setup = get_setup(doc, setup_idx)?;
    let op_count = setup.operations.len();
    let op = setup
        .operations
        .get(op_idx)
        .ok_or(QueryError::OperationOutOfRange {
            setup_idx,
            op_idx,
            op_count,
        })?;
    let tp = lookup_op_toolpath(doc, ctx, setup_idx, op_idx).ok_or_else(|| {
        QueryError::ToolpathNotGenerated {
            setup_id: setup.id.clone(),
            op_id: op.id.clone(),
        }
    })?;

    let tool = op.tool_id.as_ref().and_then(|tid| {
        doc.tools.iter().find(|t| &t.id == tid).or_else(|| {
            ctx.tool_library
                .and_then(|lib| lib.tools.iter().find(|t| &t.id == tid))
        })
    });

    let cad = resolve_effective_cad_for_setup(doc, setup_idx, ctx);
    let resolved_setup = setup
        .resolve_with_sketches(&cad, &doc.sketches, doc.display_units)
        .ok();

    let resolved_fixtures = if include_clearances
        && let Some(rs) = resolved_setup.as_ref()
        && setup.fixtures.iter().any(|f| f.enabled)
    {
        let fixture_docs: BTreeMap<String, CadDocument> = if setup
            .fixtures
            .iter()
            .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }))
        {
            doc.load_fixture_cad_documents(ctx.project_dir)
        } else {
            BTreeMap::new()
        };
        resolve_setup_fixtures(setup, rs, doc.display_units, |id| fixture_docs.get(id))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let report = inspect_toolpath(&ToolpathInspectContext {
        op,
        toolpath: &tp,
        resolved_setup: resolved_setup.as_ref(),
        tool,
        doc: Some(cad.as_ref()),
        sketches: &doc.sketches,
        shared_avoid_regions: &doc.avoid_regions,
        fixtures: &resolved_fixtures,
        display_unit: doc.display_units,
        include_clearances,
    });

    Ok(report)
}
