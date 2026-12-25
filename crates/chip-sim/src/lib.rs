//! Simulation orchestrator, trapezoidal cycle-time timeline, CAD target adapter, and 5-rule
//! crash & gouge verifier (`chip-sim`).
//!
//! Pure volumetric stock kernels (`HeightfieldStock`, `TriDexelStock`, `CylindricalStock`,
//! `SimulatedStock`, `SimStockBackend`, meshing, and metrology) live in `chip-stock` (re-exported
//! as [`chip_stock`] alongside core high-level simulation facade types).

#![deny(unsafe_code)]

pub(crate) mod cad_adapter;
pub(crate) mod driver;
pub mod metrics_report;
pub mod progress;
pub(crate) mod result;
pub mod stock_caliper;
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
    RadialCutterProfile, RotaryStockSpec, RotaryUZoneSpec, RotaryUZoneSummary, RotaryUZonesReport,
    SimColoredVertex, SimComputeBackendChoice, SimEngineKind, SimError, SimMeshOptions,
    SimResolution, SimStockBackend, SimStockColorMode, SimStockMesh, SimulatedStock,
    StockAirCavity, StockCaliperError, StockCheckpointSnapshot, StockErrorReport,
    StockGrooveSectionReport, StockModelKind, StockPlaybackCursor, StockPointProbeReport,
    StockRayProbeReport, StockRaySpan, StockShapeSpec, StockVerifyTolerances, SweepChord,
    SweepMotion, SweepToolSpec, TriDexelStock, cutting_speed_to_heatmap_rgba,
    finish_estimate_to_heatmap_rgba, probe_rotary_u_zones, probe_stock_groove_section,
    probe_stock_point, probe_stock_ray, stock_kind_slug, target_mesh_has_rotary_centerline_void,
};
#[cfg(feature = "gpu-compute")]
pub use chip_stock::{GpuSimContext, GpuStockBufferSnapshot, WgpuComputeBackend};
pub use driver::{SetupSimulationInput, run_setup_simulation};
pub use metrics_report::{MultiSetupSimulationMetrics, SimulationMetricsReport};
pub use progress::{SimProgressScope, SimProgressSnapshot, SimProgressStage, SimProgressTracker};
pub use result::{SetupSimulationResult, SimTimingBreakdown, SimulatedStockPlaybackExt};
pub use stock_caliper::{
    SmoothPreviewReport, StockCaliperProbe, StockCaliperReport, TabBridgeCheck, TabProbeSource,
    TabVerificationReport, evaluate_smooth_preview, probe_simulated_stock,
    verify_simulated_stock_tabs,
};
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
