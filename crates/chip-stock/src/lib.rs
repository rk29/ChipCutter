//! Pure volumetric stock material-removal kernels (`chip-stock`).
//!
//! Provides UI-agnostic, CAD/CAM-agnostic volumetric stock representations and sweep/meshing/
//! metrology kernels with GPU-ready flat storage-buffer layouts:
//! - 2.5D Z-Dexel heightfield (`HeightfieldStock`)
//! - 3D axis-generic orthogonal Tri-Dexel (`TriDexelStock`) with flat fixed-`K` span pools
//! - 4th-axis polar cylindrical stock (`CylindricalStock`)
//! - Unified polymorphic `SimulatedStock`, `StockCheckpointSnapshot`, and `SimStockBackend` trait
//!
//! Zero dependency on `chip-cad`, `chip-cam`, `egui`, or `wgpu`.

#![deny(unsafe_code)]

pub(crate) mod backend;
pub mod caliper;
pub(crate) mod cylindrical;
#[cfg(feature = "gpu-compute")]
pub mod gpu;
pub(crate) mod heightfield;
pub(crate) mod metrics;
pub mod tridexel;
pub mod types;
pub(crate) mod visual;

pub use backend::{
    CpuExactBackend, SimStockBackend, SimulatedStock, StockCheckpointSnapshot, StockModelKind,
};
pub use caliper::{
    RotaryUZoneSpec, RotaryUZoneSummary, RotaryUZonesReport, StockAirCavity, StockCaliperError,
    StockGrooveSectionReport, StockPointProbeReport, StockRayProbeReport, StockRaySpan,
    probe_rotary_u_zones, probe_stock_groove_section, probe_stock_point, probe_stock_ray,
    stock_kind_slug,
};
pub use cylindrical::{
    CylindricalStock, target_mesh_has_rotary_centerline_void, tessellate_cylindrical_stock_mesh,
    tessellate_cylindrical_stock_mesh_colored,
};
#[cfg(feature = "gpu-compute")]
pub use gpu::{
    GpuCheckpointCache, GpuCylindricalBuffers, GpuHeightfieldBuffers, GpuSimContext,
    GpuStockBufferSnapshot, GpuTriDexelBuffers, TriDexelOverflowData, WgpuComputeBackend,
    build_tridexel_overflow_supplement_mesh,
};
pub use heightfield::{HeightfieldStock, tessellate_stock_mesh};
pub use metrics::{
    OperationErrorSnapshot, StockErrorReport, compute_heightmap_error_report,
    compute_tridexel_error_report,
};
pub use tridexel::{
    DexelPlane, DexelSpan, INLINE_DEXEL_SLOTS, TriDexelStock, spans_contain_coord,
    subtract_dexel_interval, tessellate_tridexel_stock_mesh,
    tessellate_tridexel_stock_mesh_colored, tessellate_tridexel_stock_mesh_with_options,
};
pub use types::{
    ActiveSimBackendInfo, AnalyticHorizFace, Axis3, RadialCutterProfile, RotaryStockSpec,
    SimColoredVertex, SimComputeBackendChoice, SimEngineKind, SimError, SimMeshOptions,
    SimResolution, SimStockMesh, SpanRuleViolations, StockPlaybackCursor, StockShapeSpec,
    StockVerifyTolerances, SweepChord, SweepMotion, SweepToolSpec, TargetTriangle, UNCUT_OP_IDX,
    ray_intersect_obb, ray_intersect_oriented_cylinder,
};
pub use visual::{
    MACHINED_METAL_COLOR, OPERATION_STOCK_PALETTE, RAW_STOCK_SIDE_COLOR, RAW_STOCK_TOP_COLOR,
    SimStockColorMode, cutting_speed_to_heatmap_rgba, deviation_to_heatmap_rgba,
    finish_estimate_to_heatmap_rgba,
};
