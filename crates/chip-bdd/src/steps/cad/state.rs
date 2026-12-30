//! Scenario state and tolerance constants for CAD, mesh import, transforms, and geometry
//! measurement BDD steps.

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cad::{CadError, FaceId, MeasurementResult, ModelTransform, TopologyGraph};
use chip_cam::{
    LinkingParams, Operation, OperationFeedOverrides, OperationHeights, OperationKind,
    PassesParams, StrategyParams,
};
use chip_tools::ToolId;

use crate::registry::StepError;

/// Geometric tolerance for mesh unit conversion & transform bounds (`<= 0.02 mm`).
pub const CAD_BOUND_TOL_MM: f64 = 0.02;
/// Measurement tolerance for B-Rep bore diameters & center-to-center spacing (`<= 0.01 mm`).
pub const CAD_MEASURE_TOL_MM: f64 = 0.01;
/// Geometric tolerance (`mm`) for converted imperial STEP bounds.
pub const INCH_STEP_BOUND_TOL_MM: f64 = 0.05;
/// Measurement tolerance (`mm`) for exact analytical parallel planar face gaps.
pub const PARALLEL_GAP_TOL_MM: f64 = 1e-4;
/// Measurement tolerance (`deg`) for exact analytical dihedral angles.
pub const DIHEDRAL_ANGLE_TOL_DEG: f64 = 1e-6;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// RAII handle that removes a temporary disk file when dropped.
#[derive(Debug)]
pub struct TempDiskFile {
    pub path: PathBuf,
}

impl TempDiskFile {
    pub(crate) fn create(prefix: &str, ext: &str, bytes: &[u8]) -> Result<Self, StepError> {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let file_name = format!("chip_bdd_{prefix}_{pid}_{seq}.{ext}");
        let path = std::env::temp_dir().join(file_name);
        fs::write(&path, bytes).map_err(|e| {
            StepError::Execution(format!(
                "failed to write temporary file '{}': {e}",
                path.display()
            ))
        })?;
        Ok(Self { path })
    }
}

impl Drop for TempDiskFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Snapshot of an operation's machining parameters taken prior to CAD reload.
#[derive(Debug, Clone)]
pub struct OperationParamSnapshot {
    pub op_id: String,
    pub kind: OperationKind,
    pub tool_id: Option<ToolId>,
    pub preset_id: Option<String>,
    pub feed_overrides: OperationFeedOverrides,
    pub heights: OperationHeights,
    pub passes: PassesParams,
    pub linking: LinkingParams,
    pub strategy: Option<StrategyParams>,
}

impl OperationParamSnapshot {
    pub(super) fn from_operation(op: &Operation) -> Self {
        Self {
            op_id: op.id.clone(),
            kind: op.kind,
            tool_id: op.tool_id.clone(),
            preset_id: op.preset_id.clone(),
            feed_overrides: op.feed_overrides.clone(),
            heights: op.heights.clone(),
            passes: op.passes.clone(),
            linking: op.linking.clone(),
            strategy: op.strategy.clone(),
        }
    }
}

#[derive(Debug)]
pub struct StepErrorScenarioState {
    pub temp_file: TempDiskFile,
    pub import_error: Option<CadError>,
}

#[derive(Debug)]
pub struct MeshImportScenarioState {
    pub file_name: String,
    pub raw_bytes: Vec<u8>,
    pub size_inches: [f64; 3],
    pub import_error: Option<CadError>,
}

#[derive(Debug)]
pub struct ModelTransformScenarioState {
    pub temp_file: TempDiskFile,
    pub original_bytes: Vec<u8>,
    pub original_sha256: String,
    pub size_mm: [f64; 3],
    pub applied_transform: Option<ModelTransform>,
    pub validation_error: Option<CadError>,
}

#[derive(Debug, Clone)]
pub struct CadMeasureScenarioState {
    pub topo: TopologyGraph,
    pub bore1_face: FaceId,
    pub bore1_diameter_mm: f64,
    pub bore2_face: FaceId,
    pub bore2_diameter_mm: f64,
    pub expected_spacing_mm: f64,
    pub single_result: Option<MeasurementResult>,
    pub pair_result: Option<MeasurementResult>,
}

/// Scenario state carried on [`crate::world::BddWorld`] for CAD, mesh import, transform,
/// unit conversion, and face measurement scenarios.
#[derive(Debug, Default)]
pub struct CadState {
    pub missing_feature_snapshot: Option<OperationParamSnapshot>,
    pub step_error: Option<StepErrorScenarioState>,
    pub mesh_import: Option<MeshImportScenarioState>,
    pub model_transform: Option<ModelTransformScenarioState>,
    pub measurement: Option<CadMeasureScenarioState>,

    // Imperial STEP & planar face measurement
    pub inch_step_text: Option<String>,
    pub inch_expected_mm: [f64; 3],
    pub parallel_gap_expected_mm: f64,
    pub parallel_faces: Option<(FaceId, FaceId)>,
    pub parallel_result: Option<MeasurementResult>,
    pub angled_expected_deg: f64,
    pub angled_faces: Option<(FaceId, FaceId)>,
    pub angled_result: Option<MeasurementResult>,

    // Multi-body STEP, NAUO assembly, independent body pose & selective reload (`p42-m3`)
    pub multi_body: super::multi_body_step::MultiBodyStepState,

    // Extended 3MF/OBJ formats, periodic CAD rematch & entity measurement (`p44-m4`)
    pub p44_m4: super::mesh_formats::MeshPeriodicP44State,

    // Mesh format edge cases & malformed mesh rejection (`p45-m2`)
    pub p45_m2: super::mesh_edge_cases::MeshEdgeCasesP45State,

    // Mesh codec syntax variants & archive safety limits
    pub codec_syntax: super::mesh_codec_syntax::MeshCodecSyntaxState,

    // STEP surfaces, filtered 3D picking, topology expansion & reload warnings (`p45-m3`)
    pub p45_m3: super::step_topology::StepTopologyP45State,
    pub p45_m3_extra: super::step_surfaces_extra::StepSurfacesExtraP45State,
}

impl CadState {
    /// Clones pure-data CAD state for [`crate::prefix_cache::PrefixSnapshot`], returning `None`
    /// if any RAII [`TempDiskFile`] handle or non-cloneable [`CadError`] is currently held.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.step_error.is_some() || self.model_transform.is_some() {
            return None;
        }
        let mesh_import = match &self.mesh_import {
            None => None,
            Some(m) if m.import_error.is_some() => return None,
            Some(m) => Some(MeshImportScenarioState {
                file_name: m.file_name.clone(),
                raw_bytes: m.raw_bytes.clone(),
                size_inches: m.size_inches,
                import_error: None,
            }),
        };
        Some(Self {
            missing_feature_snapshot: self.missing_feature_snapshot.clone(),
            step_error: None,
            mesh_import,
            model_transform: None,
            measurement: self.measurement.clone(),
            inch_step_text: self.inch_step_text.clone(),
            inch_expected_mm: self.inch_expected_mm,
            parallel_gap_expected_mm: self.parallel_gap_expected_mm,
            parallel_faces: self.parallel_faces,
            parallel_result: self.parallel_result.clone(),
            angled_expected_deg: self.angled_expected_deg,
            angled_faces: self.angled_faces,
            angled_result: self.angled_result.clone(),
            multi_body: self.multi_body.clone(),
            p44_m4: self.p44_m4.clone_pure_snapshot()?,
            p45_m2: self.p45_m2.clone_pure_snapshot()?,
            codec_syntax: self.codec_syntax.clone_pure_snapshot()?,
            p45_m3: self.p45_m3.clone(),
            p45_m3_extra: self.p45_m3_extra.clone_pure_snapshot()?,
        })
    }
}
