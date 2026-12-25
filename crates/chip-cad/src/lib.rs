//! UI-agnostic CAD & B-Rep kernel layer for ChipCutter (`chip-cad`).
//!
//! Isolates `monstertruck` behind [`CadKernel`] and exposes canonical `f64` millimeter
//! B-Rep topology (`BodyId`, `FaceId`, `LoopId`, `EdgeId`), analytic geometry classification,
//! `GeometricSignature`s for associative STEP reload, welded vertex-edge topology graphs,
//! open-chain pathfinding, assistive hole/coplanar queries, per-entity tessellations, and
//! spatial ray-picking.

pub(crate) mod compose;
pub mod inspect_report;
pub(crate) mod kernel;
pub(crate) mod loader;
pub(crate) mod measurement;
pub(crate) mod mesh;
pub(crate) mod model;
pub(crate) mod monstertruck_kernel;
pub(crate) mod picking;
pub(crate) mod rematch;
mod step_assembly;
mod step_periodic;
pub mod topology;
pub(crate) mod transform;

pub use compose::{ComposedCadDocument, ComposedCadProvenance, ComposedPartInput, PartKey};
pub use inspect_report::{
    BodyInspectionSummary, CadModelInspectionReport, CoaxialHoleSummary, FaceTopologyDetail,
    MeshInspectionSummary, TopologyExpansionPreview, inspect_cad_document,
};
pub use kernel::{CadError, CadKernel};
pub use loader::{
    is_mesh_path, load_model_bytes_cad_doc, load_model_entry_cad_doc,
    load_model_entry_cad_doc_transformed,
};
pub use measurement::{
    CadMeasureResolveError, CadMeasureTargetSpec, CadMeasurementReport, MeasureSnapTarget,
    MeasurementResult, build_cad_measurement_report, measure_pair, measure_single,
    resolve_cad_measure_target, snap_brep_edge_to_measure_target, snap_brep_face_to_measure_target,
    snap_brep_pick_to_measure_target, snap_mesh_hit_to_measure_target,
};
pub use mesh::{
    ExtractedMeshFeatures, MAX_FEATURE_EXTRACT_TRIANGLES, MeshDiagnostics, MeshFormat,
    MeshImportOptions, MeshTriangle, MeshUnitKind, TriangleMeshBody,
    build_render_mesh_for_triangle_mesh, encode_binary_stl, extract_mesh_features,
    is_mesh_extension, load_mesh_bytes, load_mesh_cad_document,
};
pub use model::{
    BRepEdge, BRepFace, BodyId, CadDocument, CurveKind, EdgeId, EntitySignatureKind, FaceId,
    GeometricSignature, LoopId, MESH_FACE_SENTINEL, MESH_FACE_SENTINEL_MAX_SLOTS, OrientedEdgeUse,
    SelectionBinding, SolidBody, StepLoadDiagnostics, StepUnitKind, SurfaceKind,
    is_mesh_face_sentinel, mesh_face_sentinel_for_slot, mesh_slot_from_sentinel,
};
pub use monstertruck_kernel::MonstertruckKernel;
pub use picking::{CadPicker, PickFilter, PickTarget};
pub use rematch::{RematchOutcome, rematch_edge, rematch_face, rematch_loop};
pub use topology::{
    TopologyGraph, analyze_cylindrical_hole, expand_coaxial_hole_faces, find_coplanar_faces,
    find_same_diameter_holes, group_coaxial_holes,
};
pub use transform::{
    MAX_MODEL_SCALE, MIN_MODEL_SCALE, ModelTransform, align_edge_rotation_matrix,
    axis_angle_rotation_matrix, euler_xyz_deg_to_rotation_matrix, rotation_matrix_to_xyz_euler_deg,
    shortest_arc_rotation_to_neg_z,
};
