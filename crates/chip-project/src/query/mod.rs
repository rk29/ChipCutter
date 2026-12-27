//! Unified typed read-only Query Boundary (`ProjectSession::query`) for ChipCutter (`chip-project`).
//!
//! All 10 read-only measurement and inspection queries across desktop GUI, headless CLI, MCP
//! automation, and InProcess BDD drivers route through [`ProjectSession::query`], eliminating
//! duplicated stock probers and ad-hoc inspection projections across front-end crates.

pub mod cad;
pub mod clearances;
pub mod setup;
pub mod simulation;
pub mod sketch;
#[cfg(test)]
mod tests;
pub mod tool;
pub mod toolpath;

use std::{collections::BTreeMap, path::Path, sync::Arc};

use chip_cad::{
    CadDocument, CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport,
    TopologyGraph,
};
use chip_cam::{GeneratedToolpath, ToolpathInspectionReport};
use chip_sim::{
    SetupSimulationResult, SimulationMetricsReport, StockCaliperProbe, StockCaliperReport,
};
use chip_sketch::{CustomFontMap, SketchInspectionReport};
use chip_tools::{ToolLibrary, ToolProfileReport};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{cache::ToolpathCache, document::ProjectDocument};

pub use clearances::{
    Block123ClearanceReadout, ClampClearanceReadout, FlipJigDowelReadout,
    ParallelsClearanceReadout, PartInstancePoseSummary, PartPairGap, SetupClearanceReport,
    StockBorderMargins, VBlockClearanceReadout, ViseClearanceReadout,
};
pub use setup::{SetupFixtureSummary, SetupInspectionReport, SetupRotaryInspection};
pub use toolpath::SetupToolpathSummaryReport;

/// Typed read-only measurement & inspection queries served by [`crate::ProjectSession::query`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "snake_case")]
pub enum ProjectQuery {
    /// Inspect CAD B-Rep / triangle-mesh bounds, units, faces/edges, holes, and optional topology.
    InspectCadModel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_key: Option<String>,
        #[serde(default)]
        include_topology: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expansion_seed_face: Option<u32>,
    },
    /// Measure a single CAD/sketch/mesh entity or a pair of entities in Setup WCS.
    MeasureCad {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_b: Option<CadMeasureTargetSpec>,
    },
    /// Inspect a Setup's resolved WCS frame, stock, model bounds, heights, rotary & pin datum.
    InspectSetup { setup_idx: usize },
    /// Summarize one or all generated operation toolpaths in a Setup (Part A4).
    InspectToolpathSummary {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        op_idx: Option<usize>,
    },
    /// Deep geometric, kinematic, entry, tab, and optional clearance inspection of an operation
    /// toolpath (Tool B2).
    InspectToolpath {
        setup_idx: usize,
        op_idx: usize,
        #[serde(default)]
        include_clearances: bool,
    },
    /// Project canonical quantitative simulation metrology (volumes, errors, surface finish,
    /// diagnostics, and optional cumulative multi-setup totals) for a simulated Setup (Part A2).
    QuerySimulationMetrics {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        setup_idx: Option<usize>,
        #[serde(default)]
        include_multi_setup: bool,
        #[serde(default)]
        include_surface_finish: bool,
    },
    /// Stateless post-simulation stock caliper probe (`Point`, `Ray`, `VerifyTabs`,
    /// `GrooveSection`, `RotaryUZones`) across Heightfield, Tri-Dexel, and Cylindrical stocks
    /// (Tool B1).
    ProbeSimulatedStock {
        setup_idx: usize,
        probe: StockCaliperProbe,
    },
    /// Measure part-to-part/pattern/nesting gaps, stock border margins, and workholding seating
    /// & clearances for a Setup (Tool B3).
    MeasureSetupClearances { setup_idx: usize },
    /// Inspect evaluated 2D sketch entities, hole patterns, typography, regions/islands, optional
    /// face-anchored 3D WCS plane, and optional inter-entity distance (Part A5 + Tool B4).
    InspectSketch {
        sketch_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        measure_pair: Option<(usize, usize)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        setup_idx: Option<usize>,
    },
    /// Inspect derived cutter dimensions, holder step table, and `R(dZ)` / `Dia(dZ)` / zone
    /// classifications at requested axial heights `dZ >= 0` (Tool B5).
    InspectToolProfile {
        tool_id: String,
        #[serde(default)]
        probe_dz_mm: Vec<f64>,
    },
}

/// Caller-supplied transient runtime artifacts borrowed by [`crate::ProjectSession::query`] so
/// [`crate::ProjectSession`] remains lightweight and serializable.
#[derive(Clone, Copy)]
pub struct QueryContext<'a> {
    pub primary_cad: Option<&'a CadDocument>,
    pub cad_docs: Option<&'a BTreeMap<String, CadDocument>>,
    pub toolpath_cache: Option<&'a ToolpathCache>,
    pub cad_revision: u64,
    pub direct_toolpaths: Option<&'a BTreeMap<String, Arc<GeneratedToolpath>>>,
    pub sim_results: Option<&'a BTreeMap<String, SetupSimulationResult>>,
    pub tool_library: Option<&'a ToolLibrary>,
    pub custom_fonts: Option<&'a CustomFontMap>,
    pub project_dir: Option<&'a Path>,
    pub reload_topo: Option<&'a TopologyGraph>,
}

impl Default for QueryContext<'_> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<'a> QueryContext<'a> {
    /// Creates an empty [`QueryContext`] with no external runtime artifacts attached.
    #[inline]
    pub const fn empty() -> Self {
        Self {
            primary_cad: None,
            cad_docs: None,
            toolpath_cache: None,
            cad_revision: 0,
            direct_toolpaths: None,
            sim_results: None,
            tool_library: None,
            custom_fonts: None,
            project_dir: None,
            reload_topo: None,
        }
    }

    #[inline]
    #[must_use]
    pub const fn with_primary_cad(mut self, doc: &'a CadDocument) -> Self {
        self.primary_cad = Some(doc);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_cad_docs(mut self, docs: &'a BTreeMap<String, CadDocument>) -> Self {
        self.cad_docs = Some(docs);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_toolpath_cache(
        mut self,
        cache: &'a ToolpathCache,
        cad_revision: u64,
    ) -> Self {
        self.toolpath_cache = Some(cache);
        self.cad_revision = cad_revision;
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_direct_toolpaths(
        mut self,
        toolpaths: &'a BTreeMap<String, Arc<GeneratedToolpath>>,
    ) -> Self {
        self.direct_toolpaths = Some(toolpaths);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_sim_results(
        mut self,
        sim_results: &'a BTreeMap<String, SetupSimulationResult>,
    ) -> Self {
        self.sim_results = Some(sim_results);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_tool_library(mut self, lib: &'a ToolLibrary) -> Self {
        self.tool_library = Some(lib);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_custom_fonts(mut self, fonts: &'a CustomFontMap) -> Self {
        self.custom_fonts = Some(fonts);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_project_dir(mut self, dir: &'a Path) -> Self {
        self.project_dir = Some(dir);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_reload_topo(mut self, topo: &'a TopologyGraph) -> Self {
        self.reload_topo = Some(topo);
        self
    }
}

/// Typed read-only report returned by [`crate::ProjectSession::query`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum QueryOutcome {
    CadModelInspection(CadModelInspectionReport),
    CadMeasurement(CadMeasurementReport),
    SetupInspection(SetupInspectionReport),
    ToolpathSummary(SetupToolpathSummaryReport),
    ToolpathInspection(ToolpathInspectionReport),
    SimulationMetrics(SimulationMetricsReport),
    StockCaliper(StockCaliperReport),
    SetupClearances(SetupClearanceReport),
    SketchInspection(SketchInspectionReport),
    ToolProfile(ToolProfileReport),
}

/// Structured validation and lookup errors returned by [`crate::ProjectSession::query`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum QueryError {
    #[error("setup index {setup_idx} out of range (project has {setup_count} setup(s))")]
    SetupOutOfRange {
        setup_idx: usize,
        setup_count: usize,
    },
    #[error(
        "operation index {op_idx} out of range in setup #{setup_idx} (setup has {op_count} operation(s))"
    )]
    OperationOutOfRange {
        setup_idx: usize,
        op_idx: usize,
        op_count: usize,
    },
    #[error("CAD model not found (key: {model_key:?})")]
    ModelNotFound { model_key: Option<String> },
    #[error("CAD face #{face_id} not found")]
    FaceNotFound { face_id: u32 },
    #[error("CAD edge #{edge_id} not found")]
    EdgeNotFound { edge_id: u32 },
    #[error("entity not found: {detail}")]
    EntityNotFound { detail: String },
    #[error("incompatible measurement pair: {reason}")]
    IncompatibleMeasurePair { reason: String },
    #[error("failed to resolve setup '{setup_id}': {reason}")]
    SetupResolutionFailed { setup_id: String, reason: String },
    #[error("toolpath not generated for operation '{op_id}' in setup '{setup_id}'")]
    ToolpathNotGenerated { setup_id: String, op_id: String },
    #[error("simulation result not available for setup '{setup_id}'")]
    SimulationNotAvailable { setup_id: String },
    #[error("invalid stock caliper probe geometry: {reason}")]
    InvalidProbeGeometry { reason: String },
    #[error("sketch '{sketch_id}' not found")]
    SketchNotFound { sketch_id: String },
    #[error("tool '{tool_id}' not found")]
    ToolNotFound { tool_id: String },
    #[error("axial height dZ ({dz_mm:.4} mm) must be >= 0.0 mm")]
    NegativeAxialHeight { dz_mm: f64 },
}

impl QueryError {
    /// Stable lowercase kebab-case error code aligned across CLI, MCP, GUI, and BDD drivers.
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::SetupOutOfRange { .. } => "out-of-range-setup-index",
            Self::OperationOutOfRange { .. } => "out-of-range-operation-index",
            Self::ModelNotFound { .. } => "model-not-found",
            Self::FaceNotFound { .. } => "unknown-face-id",
            Self::EdgeNotFound { .. } => "unknown-edge-id",
            Self::EntityNotFound { .. } => "entity-not-found",
            Self::IncompatibleMeasurePair { .. } => "incompatible-measure-pair",
            Self::SetupResolutionFailed { .. } => "setup-resolution-failed",
            Self::ToolpathNotGenerated { .. } => "ungenerated-operation",
            Self::SimulationNotAvailable { .. } => "unsimulated-setup",
            Self::InvalidProbeGeometry { reason } => {
                if reason.to_ascii_lowercase().contains("zero") {
                    "zero-length-ray"
                } else {
                    "invalid-probe-geometry"
                }
            }
            Self::SketchNotFound { .. } => "sketch-not-found",
            Self::ToolNotFound { .. } => "unknown-tool-id",
            Self::NegativeAxialHeight { .. } => "negative-axial-height",
        }
    }
}

/// Dispatches any [`ProjectQuery`] read-only against `doc` and borrowed runtime `ctx`.
pub(crate) fn execute_project_query(
    doc: &ProjectDocument,
    query: ProjectQuery,
    ctx: &QueryContext<'_>,
) -> Result<QueryOutcome, QueryError> {
    match query {
        ProjectQuery::InspectCadModel {
            model_key,
            include_topology,
            expansion_seed_face,
        } => cad::handle_inspect_cad_model(
            doc,
            ctx,
            model_key.as_deref(),
            include_topology,
            expansion_seed_face,
        )
        .map(QueryOutcome::CadModelInspection),
        ProjectQuery::MeasureCad {
            setup_idx,
            target_a,
            target_b,
        } => cad::handle_measure_cad(doc, ctx, setup_idx, &target_a, target_b.as_ref())
            .map(QueryOutcome::CadMeasurement),
        ProjectQuery::InspectSetup { setup_idx } => {
            setup::handle_inspect_setup(doc, ctx, setup_idx).map(QueryOutcome::SetupInspection)
        }
        ProjectQuery::InspectToolpathSummary { setup_idx, op_idx } => {
            toolpath::handle_inspect_toolpath_summary(doc, ctx, setup_idx, op_idx)
                .map(QueryOutcome::ToolpathSummary)
        }
        ProjectQuery::InspectToolpath {
            setup_idx,
            op_idx,
            include_clearances,
        } => toolpath::handle_inspect_toolpath(doc, ctx, setup_idx, op_idx, include_clearances)
            .map(QueryOutcome::ToolpathInspection),
        ProjectQuery::QuerySimulationMetrics {
            setup_idx,
            include_multi_setup,
            include_surface_finish,
        } => simulation::handle_query_simulation_metrics(
            doc,
            ctx,
            setup_idx,
            include_multi_setup,
            include_surface_finish,
        )
        .map(QueryOutcome::SimulationMetrics),
        ProjectQuery::ProbeSimulatedStock { setup_idx, probe } => {
            simulation::handle_probe_simulated_stock(doc, ctx, setup_idx, &probe)
                .map(QueryOutcome::StockCaliper)
        }
        ProjectQuery::MeasureSetupClearances { setup_idx } => {
            clearances::handle_measure_setup_clearances(doc, ctx, setup_idx)
                .map(QueryOutcome::SetupClearances)
        }
        ProjectQuery::InspectSketch {
            sketch_id,
            measure_pair,
            setup_idx,
        } => sketch::handle_inspect_sketch(doc, ctx, &sketch_id, measure_pair, setup_idx)
            .map(QueryOutcome::SketchInspection),
        ProjectQuery::InspectToolProfile {
            tool_id,
            probe_dz_mm,
        } => tool::handle_inspect_tool_profile(doc, ctx, &tool_id, &probe_dz_mm)
            .map(QueryOutcome::ToolProfile),
    }
}

/// Shared helper resolving the effective [`CadDocument`] for a Setup (honoring composed
/// multi-model placements when `cad_docs` is supplied, falling back to `primary_cad` or empty).
pub(crate) fn resolve_effective_cad_for_setup<'a>(
    doc: &ProjectDocument,
    setup_idx: usize,
    ctx: &'a QueryContext<'a>,
) -> std::borrow::Cow<'a, CadDocument> {
    if let Some(cad_docs) = ctx.cad_docs
        && !cad_docs.is_empty()
        && let Ok(composed) = crate::bundle::compose_setup_cad_document(doc, setup_idx, cad_docs)
    {
        return std::borrow::Cow::Owned(composed.doc);
    }
    if let Some(primary) = ctx.primary_cad {
        return std::borrow::Cow::Borrowed(primary);
    }
    if let Some(cad_docs) = ctx.cad_docs {
        if let Some(first_part) = doc
            .models
            .iter()
            .find(|m| m.role.is_part())
            .and_then(|m| cad_docs.get(&m.id))
        {
            return std::borrow::Cow::Borrowed(first_part);
        }
        if let Some(any) = cad_docs.values().next() {
            return std::borrow::Cow::Borrowed(any);
        }
    }
    std::borrow::Cow::Owned(CadDocument::empty())
}

/// Shared helper resolving a setup index with bounds validation.
pub(crate) fn get_setup(
    doc: &ProjectDocument,
    setup_idx: usize,
) -> Result<&chip_cam::Setup, QueryError> {
    let setup_count = doc.setups.len();
    doc.setups
        .get(setup_idx)
        .ok_or(QueryError::SetupOutOfRange {
            setup_idx,
            setup_count,
        })
}
