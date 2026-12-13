//! Simulation orchestrator, trapezoidal cycle-time timeline, CAD target adapter, and 5-rule
//! crash & gouge verifier (`chip-sim`).
//!
//! Pure volumetric stock kernels (`HeightfieldStock`, `TriDexelStock`, `CylindricalStock`,
//! `SimulatedStock`, `SimStockBackend`, meshing, and metrology) live in `chip-stock` (re-exported
//! as [`chip_stock`] alongside core high-level simulation facade types).

#![deny(unsafe_code)]

pub(crate) mod cad_adapter;
pub(crate) mod driver;
pub mod progress;
pub(crate) mod result;
pub mod surface_finish;
pub(crate) mod timeline;
pub(crate) mod verifier;
pub(crate) mod verify_common;

pub use chip_stock;

pub use cad_adapter::{
    extract_tridexel_target_from_cad, rotary_stock_spec_from_cam, stock_shape_spec_from_cam,
};
pub use chip_stock::{
    ActiveSimBackendInfo, Axis3, CylindricalStock, HeightfieldStock, OperationErrorSnapshot,
    RadialCutterProfile, RotaryStockSpec, SimColoredVertex, SimComputeBackendChoice, SimEngineKind,
    SimError, SimMeshOptions, SimResolution, SimStockBackend, SimStockColorMode, SimStockMesh,
    SimulatedStock, StockCheckpointSnapshot, StockErrorReport, StockModelKind, StockPlaybackCursor,
    StockShapeSpec, StockVerifyTolerances, SweepChord, SweepMotion, SweepToolSpec, TriDexelStock,
    cutting_speed_to_heatmap_rgba, finish_estimate_to_heatmap_rgba,
    target_mesh_has_rotary_centerline_void,
};
#[cfg(feature = "gpu-compute")]
pub use chip_stock::{GpuSimContext, GpuStockBufferSnapshot, WgpuComputeBackend};
pub use driver::{SetupSimulationInput, run_setup_simulation};
pub use progress::{SimProgressScope, SimProgressSnapshot, SimProgressStage, SimProgressTracker};
pub use result::{SetupSimulationResult, SimTimingBreakdown, SimulatedStockPlaybackExt};
pub use surface_finish::{
    OperationSurfaceFinishSummary, SurfaceFinishReport, default_surface_finish_material,
    evaluate_mesh_surface_finish, evaluate_stock_surface_finish,
};
pub use timeline::{
    MachineKinematicsConfig, OperationTimelineSummary, ScrubSnapshot, SimOperationInput,
    SimSourceProvenance, SimulationTimeline, format_cycle_time_hms,
};
pub use verifier::{
    SimDiagnostic, SimDiagnosticCounts, SimIssueKind, SimSeverity, SimVerificationConfig,
};
