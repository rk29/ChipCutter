use std::{collections::HashSet, sync::Arc};

use chip_bvh::TriMesh3D;
use chip_math::{Aabb3, DVec3, RigidFrame3};
use serde::{Deserialize, Serialize};

use crate::{
    compose::ComposedCadProvenance,
    mesh::{TriangleMeshBody, build_render_mesh_for_triangle_mesh, extract_mesh_features},
};

/// Sentinel [`FaceId`] attached to [`RenderVertex::face_id`] for imported triangle meshes
/// (slot `0`, distinct from `u32::MAX` "no hovered face" and valid B-Rep face indices).
pub const MESH_FACE_SENTINEL: FaceId = FaceId(u32::MAX - 1);

/// Maximum number of distinct per-mesh pick sentinel slots reserved below `u32::MAX`.
pub const MESH_FACE_SENTINEL_MAX_SLOTS: u32 = 65_536;

/// Allocates a deterministic high-range pick sentinel [`FaceId`] for triangle mesh slot `slot`.
///
/// Slot `0` returns [`MESH_FACE_SENTINEL`] (`u32::MAX - 1`) for 100% single-mesh backward
/// compatibility; subsequent slots descend (`u32::MAX - 2`, `u32::MAX - 3`, ...) so multiple
/// composed triangle meshes never collide on a single pick ID.
#[inline]
pub const fn mesh_face_sentinel_for_slot(slot: u32) -> FaceId {
    let clamped = if slot < MESH_FACE_SENTINEL_MAX_SLOTS {
        slot
    } else {
        MESH_FACE_SENTINEL_MAX_SLOTS - 1
    };
    FaceId(MESH_FACE_SENTINEL.0 - clamped)
}

/// Returns `true` when `id` lies inside the reserved triangle-mesh pick sentinel range.
#[inline]
pub const fn is_mesh_face_sentinel(id: FaceId) -> bool {
    id.0 <= MESH_FACE_SENTINEL.0 && id.0 > MESH_FACE_SENTINEL.0 - MESH_FACE_SENTINEL_MAX_SLOTS
}

/// Recovers the 0-based triangle mesh slot index from a mesh pick sentinel [`FaceId`], or `None`
/// for regular B-Rep faces and `u32::MAX`.
#[inline]
pub const fn mesh_slot_from_sentinel(id: FaceId) -> Option<u32> {
    if is_mesh_face_sentinel(id) {
        Some(MESH_FACE_SENTINEL.0 - id.0)
    } else {
        None
    }
}

/// Identifier of a solid or shell body within a [`CadDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BodyId(pub u32);

/// Identifier of a topological B-Rep face across a [`CadDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FaceId(pub u32);

/// Identifier of a closed or open edge loop / wire across a [`CadDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LoopId(pub u32);

/// Identifier of a topological B-Rep edge across a [`CadDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EdgeId(pub u32);

/// Original length unit declared inside an imported STEP file prior to `f64` mm normalization.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StepUnitKind {
    Millimeter,
    Centimeter,
    Meter,
    Inch,
    CustomScaleToMm(f64),
}

impl StepUnitKind {
    pub fn scale_to_mm(self) -> f64 {
        match self {
            Self::Millimeter => 1.0,
            Self::Centimeter => 10.0,
            Self::Meter => 1000.0,
            Self::Inch => 25.4,
            Self::CustomScaleToMm(s) => s,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Millimeter => "MILLIMETRE (1.0 mm)",
            Self::Centimeter => "CENTIMETRE (10.0 mm)",
            Self::Meter => "METRE (1000.0 mm)",
            Self::Inch => "INCH (25.4 mm)",
            Self::CustomScaleToMm(_) => "CUSTOM",
        }
    }
}

/// Analytic or freeform classification of a B-Rep face in canonical `f64` millimeters.
/// `normal` on [`SurfaceKind::Plane`] always reflects the outward solid face orientation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SurfaceKind {
    Plane {
        origin_mm: DVec3,
        normal: DVec3,
    },
    Cylinder {
        axis_origin_mm: DVec3,
        axis_dir: DVec3,
        radius_mm: f64,
        /// `true` when the face normal points inward toward the cylinder axis (a hole / bore).
        is_internal: bool,
    },
    Cone {
        apex_mm: DVec3,
        axis_dir: DVec3,
        half_angle_rad: f64,
    },
    Torus {
        center_mm: DVec3,
        axis_dir: DVec3,
        major_radius_mm: f64,
        minor_radius_mm: f64,
    },
    OtherNurbs,
}

impl SurfaceKind {
    pub fn short_label(&self) -> &'static str {
        match self {
            Self::Plane { .. } => "Plane",
            Self::Cylinder {
                is_internal: true, ..
            } => "Cylindrical Hole (Internal)",
            Self::Cylinder {
                is_internal: false, ..
            } => "Cylindrical Boss/Fillet (External)",
            Self::Cone { .. } => "Cone",
            Self::Torus { .. } => "Torus",
            Self::OtherNurbs => "Freeform / NURBS",
        }
    }
}

/// Analytic or freeform classification of a 3D B-Rep edge curve in canonical `f64` millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CurveKind {
    Line {
        start_mm: DVec3,
        end_mm: DVec3,
    },
    CircleArc {
        center_mm: DVec3,
        normal: DVec3,
        radius_mm: f64,
        start_mm: DVec3,
        end_mm: DVec3,
        is_full_circle: bool,
    },
    EllipseArc,
    OtherNurbs,
}

impl CurveKind {
    pub fn short_label(&self) -> &'static str {
        match self {
            Self::Line { .. } => "Line",
            Self::CircleArc {
                is_full_circle: true,
                ..
            } => "Full Circle",
            Self::CircleArc {
                is_full_circle: false,
                ..
            } => "Circular Arc",
            Self::EllipseArc => "Ellipse Arc",
            Self::OtherNurbs => "Spline / NURBS Curve",
        }
    }
}

/// Entity category stored inside a [`GeometricSignature`] for CAD reload re-matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntitySignatureKind {
    PlanarFace,
    InternalCylinderFace,
    ExternalCylinderFace,
    ConicalFace,
    OtherFace,
    LineEdge,
    CircleEdge,
    OtherEdge,
    EdgeLoop,
}

/// Topology-independent geometric fingerprint used to re-bind selections on STEP reload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometricSignature {
    pub kind: EntitySignatureKind,
    pub normal_or_axis: DVec3,
    pub centroid_mm: DVec3,
    /// Characteristic scalar: area (`mm²`) for planar/general faces, radius (`mm`) for cylinders/arcs,
    /// or chord/arc length (`mm`) for linear/loop entities.
    pub characteristic_measure: f64,
    pub aabb_mm: Aabb3,
}

/// Persistent CAD entity reference combining optional owning `model_id`, last-known topology
/// index, and [`GeometricSignature`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionBinding {
    /// Owning `ModelEntry.id` in multi-model projects (`None` resolves against the primary part
    /// model for 100% backward compatibility with `schema_version = 1 / 2 / 3` projects).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub body_id: BodyId,
    pub last_index: u32,
    pub signature: GeometricSignature,
}

impl SelectionBinding {
    /// Attaches an explicit `model_id` to this binding (chainable builder helper).
    #[must_use]
    pub fn with_model_id(mut self, model_id: impl Into<String>) -> Self {
        self.model_id = Some(model_id.into());
        self
    }
}

/// Directed use of an [`EdgeId`] inside a [`BRepLoop`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrientedEdgeUse {
    pub edge_id: EdgeId,
    pub forward: bool,
}

/// Boundary edge loop (outer face perimeter or inner island/hole wire).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BRepLoop {
    pub id: LoopId,
    pub face_id: FaceId,
    pub is_outer: bool,
    pub edges: Vec<OrientedEdgeUse>,
    pub signature: GeometricSignature,
}

/// Topological B-Rep face with exact `f64` analytic metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BRepFace {
    pub id: FaceId,
    pub body_id: BodyId,
    pub surface: SurfaceKind,
    pub area_mm2: f64,
    pub aabb_mm: Aabb3,
    pub outer_loop: Option<LoopId>,
    pub inner_loops: Vec<LoopId>,
    pub signature: GeometricSignature,
}

/// Topological B-Rep edge shared by one or more faces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BRepEdge {
    pub id: EdgeId,
    pub body_id: BodyId,
    pub curve: CurveKind,
    pub length_mm: f64,
    pub aabb_mm: Aabb3,
    pub adjacent_faces: Vec<FaceId>,
    pub loops: Vec<LoopId>,
    pub signature: GeometricSignature,
}

/// Solid or closed shell body inside a [`CadDocument`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolidBody {
    pub id: BodyId,
    pub name: String,
    /// Optional ISO 10303-21 STEP entity ID (`MANIFOLD_SOLID_BREP` or `CLOSED_SHELL` `#id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_entity_id: Option<u64>,
    /// Optional deterministic STEP assembly occurrence key (`NAUO` path + shell ID) distinguishing
    /// multiple instances of a shared `CLOSED_SHELL`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence_key: Option<String>,
    pub faces: Vec<FaceId>,
    pub edges: Vec<EdgeId>,
    pub aabb_mm: Aabb3,
}

/// Vertex of the viewport tessellation mesh (`f32` positions/normals + `FaceId` for GPU highlighting).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderVertex {
    pub position_mm: [f32; 3],
    pub normal: [f32; 3],
    pub face_id: u32,
}

/// Exact `f64` triangle retained on CPU for sub-millimeter ray-picking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceTriangle {
    pub face_id: FaceId,
    pub v0_mm: DVec3,
    pub v1_mm: DVec3,
    pub v2_mm: DVec3,
}

/// Discretized 3D polyline for a single topological [`EdgeId`].
#[derive(Debug, Clone, PartialEq)]
pub struct EdgePolyline {
    pub edge_id: EdgeId,
    pub points_mm: Vec<DVec3>,
}

/// Combined tessellation output for viewport rendering and CPU ray-picking.
#[derive(Debug, Clone, Default)]
pub struct RenderMesh {
    pub vertices: Vec<RenderVertex>,
    pub indices: Vec<u32>,
    pub pick_triangles: Vec<FaceTriangle>,
    pub edge_polylines: Vec<EdgePolyline>,
}

/// Structured diagnostics collected while loading and tessellating a STEP document.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StepLoadDiagnostics {
    pub requested_chord_tol_mm: f64,
    pub effective_chord_tol_mm: f64,
    pub total_step_faces: usize,
    pub refused_step_entities: usize,
    pub topology_loss_count: usize,
    pub dropped_tessellation_faces: usize,
}

/// Complete imported CAD document normalized to canonical `f64` millimeters.
#[derive(Debug, Clone)]
pub struct CadDocument {
    pub source_name: String,
    pub detected_unit: StepUnitKind,
    pub bodies: Vec<SolidBody>,
    pub meshes: Vec<TriangleMeshBody>,
    pub faces: Vec<BRepFace>,
    pub loops: Vec<BRepLoop>,
    pub edges: Vec<BRepEdge>,
    pub aabb_mm: Aabb3,
    pub render_mesh: RenderMesh,
    pub load_diagnostics: Option<StepLoadDiagnostics>,
    /// Optional provenance map attached by [`CadDocument::compose`] enabling part-local
    /// [`SelectionBinding`] resolution and multi-part diagnostic attribution without changing
    /// downstream CAM/Sim signatures.
    pub composed_provenance: Option<Arc<ComposedCadProvenance>>,
}

impl From<crate::mesh::MeshUnitKind> for StepUnitKind {
    fn from(unit: crate::mesh::MeshUnitKind) -> Self {
        match unit {
            crate::mesh::MeshUnitKind::Millimeter => Self::Millimeter,
            crate::mesh::MeshUnitKind::Centimeter => Self::Centimeter,
            crate::mesh::MeshUnitKind::Meter => Self::Meter,
            crate::mesh::MeshUnitKind::Inch => Self::Inch,
            crate::mesh::MeshUnitKind::Foot | crate::mesh::MeshUnitKind::Micron => {
                Self::CustomScaleToMm(unit.scale_to_mm())
            }
        }
    }
}

impl CadDocument {
    /// Returns an empty canonical `CadDocument` with zero 3D solid or mesh bodies (used for Pure-2D projects).
    pub fn empty() -> Self {
        Self {
            source_name: String::new(),
            detected_unit: StepUnitKind::Millimeter,
            bodies: Vec::new(),
            meshes: Vec::new(),
            faces: Vec::new(),
            loops: Vec::new(),
            edges: Vec::new(),
            aabb_mm: Aabb3::EMPTY,
            render_mesh: RenderMesh {
                vertices: Vec::new(),
                indices: Vec::new(),
                pick_triangles: Vec::new(),
                edge_polylines: Vec::new(),
            },
            load_diagnostics: None,
            composed_provenance: None,
        }
    }

    /// Constructs a [`CadDocument`] wrapping a single imported [`TriangleMeshBody`] (`STL`/`OBJ`/`3MF`)
    /// with crease-angle viewport shading (`35°`) and unified `aabb_mm`.
    pub fn from_mesh(source_name: String, mesh: TriangleMeshBody) -> Self {
        let detected_unit = StepUnitKind::from(mesh.applied_unit);
        let aabb_mm = mesh.aabb_mm;
        let render_mesh = build_render_mesh_for_triangle_mesh(&mesh, 35.0, MESH_FACE_SENTINEL);
        Self {
            source_name,
            detected_unit,
            bodies: Vec::new(),
            meshes: vec![mesh],
            faces: Vec::new(),
            loops: Vec::new(),
            edges: Vec::new(),
            aabb_mm,
            render_mesh,
            load_diagnostics: None,
            composed_provenance: None,
        }
    }

    /// Constructs a [`CadDocument`] wrapping an imported [`TriangleMeshBody`] and populates
    /// canonical selectable 2.5D B-Rep faces, loops, edges, and per-face pick geometry via
    /// [`extract_mesh_features`]. Falls back cleanly to [`Self::from_mesh`] if no features are
    /// extracted.
    pub fn from_mesh_with_features(source_name: String, mesh: TriangleMeshBody) -> Self {
        let Some(extracted) = extract_mesh_features(&mesh) else {
            return Self::from_mesh(source_name, mesh);
        };
        if extracted.faces.is_empty() {
            return Self::from_mesh(source_name, mesh);
        }
        let detected_unit = StepUnitKind::from(mesh.applied_unit);
        let aabb_mm = mesh.aabb_mm;
        Self {
            source_name,
            detected_unit,
            bodies: Vec::new(),
            meshes: vec![mesh],
            faces: extracted.faces,
            loops: extracted.loops,
            edges: extracted.edges,
            aabb_mm,
            render_mesh: extracted.render_mesh,
            load_diagnostics: None,
            composed_provenance: None,
        }
    }

    /// Returns `true` if this document holds at least one 3D B-Rep solid body or imported triangle mesh.
    #[inline]
    pub fn has_3d_geometry(&self) -> bool {
        !self.bodies.is_empty() || !self.meshes.is_empty()
    }

    #[inline]
    pub fn face(&self, id: FaceId) -> Option<&BRepFace> {
        self.faces.get(id.0 as usize)
    }

    #[inline]
    pub fn edge(&self, id: EdgeId) -> Option<&BRepEdge> {
        self.edges.get(id.0 as usize)
    }

    #[inline]
    pub fn brep_loop(&self, id: LoopId) -> Option<&BRepLoop> {
        self.loops.get(id.0 as usize)
    }

    /// Creates a persistent [`SelectionBinding`] for a [`FaceId`].
    pub fn bind_face(&self, id: FaceId) -> Option<SelectionBinding> {
        let f = self.face(id)?;
        Some(SelectionBinding {
            model_id: None,
            body_id: f.body_id,
            last_index: id.0,
            signature: f.signature.clone(),
        })
    }

    /// Creates a persistent [`SelectionBinding`] for a [`FaceId`] tagged with `model_id`.
    pub fn bind_face_for_model(
        &self,
        model_id: Option<&str>,
        id: FaceId,
    ) -> Option<SelectionBinding> {
        let mut b = self.bind_face(id)?;
        b.model_id = model_id.map(str::to_string);
        Some(b)
    }

    /// Creates a persistent [`SelectionBinding`] for an [`EdgeId`].
    pub fn bind_edge(&self, id: EdgeId) -> Option<SelectionBinding> {
        let e = self.edge(id)?;
        Some(SelectionBinding {
            model_id: None,
            body_id: e.body_id,
            last_index: id.0,
            signature: e.signature.clone(),
        })
    }

    /// Creates a persistent [`SelectionBinding`] for an [`EdgeId`] tagged with `model_id`.
    pub fn bind_edge_for_model(
        &self,
        model_id: Option<&str>,
        id: EdgeId,
    ) -> Option<SelectionBinding> {
        let mut b = self.bind_edge(id)?;
        b.model_id = model_id.map(str::to_string);
        Some(b)
    }

    /// Creates a persistent [`SelectionBinding`] for a [`LoopId`].
    pub fn bind_loop(&self, id: LoopId) -> Option<SelectionBinding> {
        let lp = self.brep_loop(id)?;
        let face = self.face(lp.face_id)?;
        Some(SelectionBinding {
            model_id: None,
            body_id: face.body_id,
            last_index: id.0,
            signature: lp.signature.clone(),
        })
    }

    /// Creates a persistent [`SelectionBinding`] for a [`LoopId`] tagged with `model_id`.
    pub fn bind_loop_for_model(
        &self,
        model_id: Option<&str>,
        id: LoopId,
    ) -> Option<SelectionBinding> {
        let mut b = self.bind_loop(id)?;
        b.model_id = model_id.map(str::to_string);
        Some(b)
    }

    /// Resolves a part-local [`SelectionBinding`] to all live [`FaceId`]s inside `self`, expanding
    /// automatically across every included patterned/mirrored/nested instance of the target part.
    pub fn resolve_face_bindings_all(&self, binding: &SelectionBinding) -> Vec<FaceId> {
        if let Some(prov) = &self.composed_provenance {
            return prov
                .resolve_all_composed_faces(
                    binding.model_id.as_deref(),
                    binding.body_id,
                    FaceId(binding.last_index),
                )
                .into_iter()
                .filter(|&fid| self.face(fid).is_some())
                .collect();
        }
        let fid = FaceId(binding.last_index);
        self.face(fid).map(|_| vec![fid]).unwrap_or_default()
    }

    /// Resolves a part-local [`SelectionBinding`] to all live [`LoopId`]s inside `self`, expanding
    /// automatically across every included patterned/mirrored/nested instance of the target part.
    pub fn resolve_loop_bindings_all(&self, binding: &SelectionBinding) -> Vec<LoopId> {
        if let Some(prov) = &self.composed_provenance {
            return prov
                .resolve_all_composed_loops(
                    binding.model_id.as_deref(),
                    binding.body_id,
                    LoopId(binding.last_index),
                )
                .into_iter()
                .filter(|&lid| self.brep_loop(lid).is_some())
                .collect();
        }
        let lid = LoopId(binding.last_index);
        self.brep_loop(lid).map(|_| vec![lid]).unwrap_or_default()
    }

    /// Resolves a part-local [`SelectionBinding`] to its live [`FaceId`] inside `self`, consulting
    /// [`Self::composed_provenance`] when present (multi-model / per-part Setup documents) and
    /// falling back to direct O(1) index lookup for single-model documents.
    pub fn resolve_face_binding(&self, binding: &SelectionBinding) -> Option<FaceId> {
        if let Some(prov) = &self.composed_provenance {
            let mapped = prov.resolve_composed_face(
                binding.model_id.as_deref(),
                binding.body_id,
                FaceId(binding.last_index),
            )?;
            return self.face(mapped).map(|_| mapped);
        }
        let fid = FaceId(binding.last_index);
        self.face(fid).map(|_| fid)
    }

    /// Resolves a part-local [`SelectionBinding`] to its live [`LoopId`] inside `self`.
    pub fn resolve_loop_binding(&self, binding: &SelectionBinding) -> Option<LoopId> {
        if let Some(prov) = &self.composed_provenance {
            let mapped = prov.resolve_composed_loop(
                binding.model_id.as_deref(),
                binding.body_id,
                LoopId(binding.last_index),
            )?;
            return self.brep_loop(mapped).map(|_| mapped);
        }
        let lid = LoopId(binding.last_index);
        self.brep_loop(lid).map(|_| lid)
    }

    /// Resolves a part-local [`SelectionBinding`] to its live [`EdgeId`] inside `self`.
    pub fn resolve_edge_binding(&self, binding: &SelectionBinding) -> Option<EdgeId> {
        if let Some(prov) = &self.composed_provenance {
            let mapped = prov.resolve_composed_edge(
                binding.model_id.as_deref(),
                binding.body_id,
                EdgeId(binding.last_index),
            )?;
            return self.edge(mapped).map(|_| mapped);
        }
        let eid = EdgeId(binding.last_index);
        self.edge(eid).map(|_| eid)
    }

    /// Resolves an open edge chain's `resolved_edges` from part-local IDs (scoped by `start_edge`)
    /// into live [`OrientedEdgeUse`]s in `self`.
    pub fn resolve_open_chain_edges(
        &self,
        start_edge: &SelectionBinding,
        resolved_edges: &[OrientedEdgeUse],
    ) -> Option<Vec<OrientedEdgeUse>> {
        if let Some(prov) = &self.composed_provenance {
            let mut out = Vec::with_capacity(resolved_edges.len());
            for u in resolved_edges {
                let mapped = prov.resolve_composed_edge(
                    start_edge.model_id.as_deref(),
                    start_edge.body_id,
                    u.edge_id,
                )?;
                self.edge(mapped)?;
                out.push(OrientedEdgeUse {
                    edge_id: mapped,
                    forward: u.forward,
                });
            }
            return Some(out);
        }
        Some(resolved_edges.to_vec())
    }

    /// Returns the human-readable display name for `body_id` (consulting composed provenance first,
    /// then `SolidBody.name` and `TriangleMeshBody.name`).
    pub fn body_display_name(&self, body_id: BodyId) -> Option<&str> {
        if let Some(prov) = &self.composed_provenance
            && let Some(name) = prov.part_display_name_for_body(body_id)
            && !name.is_empty()
        {
            return Some(name);
        }
        if let Some(b) = self.bodies.iter().find(|b| b.id == body_id)
            && !b.name.is_empty()
        {
            return Some(b.name.as_str());
        }
        if let Some(m) = self.meshes.iter().find(|m| m.id == body_id)
            && !m.name.is_empty()
        {
            return Some(m.name.as_str());
        }
        None
    }

    /// Expands an [`EdgeId`] to all edges belonging to its primary boundary loop.
    pub fn expand_primary_loop(&self, edge_id: EdgeId) -> Vec<EdgeId> {
        let Some(edge) = self.edge(edge_id) else {
            return vec![edge_id];
        };
        if let Some(&loop_id) = edge.loops.first()
            && let Some(lp) = self.brep_loop(loop_id)
        {
            return lp.edges.iter().map(|u| u.edge_id).collect();
        }
        vec![edge_id]
    }

    /// Builds a unified WCS-space [`chip_bvh::TriMesh3D`] from all targeted bodies (`self.meshes`
    /// and/or `self.render_mesh.pick_triangles` for STEP B-Rep solids) transformed into `setup_frame`.
    pub fn build_wcs_tri_mesh(
        &self,
        target_bodies: &[BodyId],
        setup_frame: &RigidFrame3,
    ) -> TriMesh3D {
        let include_body = |bid: BodyId| target_bodies.is_empty() || target_bodies.contains(&bid);

        let mut vertices: Vec<DVec3> = Vec::new();
        let mut indexed_faces: Vec<([u32; 3], u32)> = Vec::new();
        let mut emitted_mesh_bodies: HashSet<BodyId> = HashSet::with_capacity(self.meshes.len());

        // 1. Imported triangle meshes (`STL` / `OBJ` / `3MF`) with distinct per-mesh pick sentinels
        for (mesh_slot, mesh) in self.meshes.iter().enumerate() {
            if !include_body(mesh.id) {
                continue;
            }
            emitted_mesh_bodies.insert(mesh.id);
            let sentinel_id = mesh_face_sentinel_for_slot(mesh_slot as u32).0;
            let Ok(base) = u32::try_from(vertices.len()) else {
                break;
            };
            vertices.extend(
                mesh.vertices_mm
                    .iter()
                    .map(|&v| setup_frame.world_to_local_point(v)),
            );
            for tri in &mesh.triangles {
                indexed_faces.push((
                    [
                        base + tri.indices[0],
                        base + tri.indices[1],
                        base + tri.indices[2],
                    ],
                    sentinel_id,
                ));
            }
        }

        // 2. STEP B-Rep `pick_triangles` (exact `f64` surface tessellation).
        // Skip segmented mesh `pick_triangles` whose `body_id` was already emitted in step 1 so
        // 3-axis Drop-Cutter / Push-Cutter and BVH builders never double-count mesh triangles.
        for tri in &self.render_mesh.pick_triangles {
            let Some(face) = self.face(tri.face_id) else {
                continue;
            };
            if !include_body(face.body_id) || emitted_mesh_bodies.contains(&face.body_id) {
                continue;
            }
            let Ok(base) = u32::try_from(vertices.len()) else {
                break;
            };
            vertices.push(setup_frame.world_to_local_point(tri.v0_mm));
            vertices.push(setup_frame.world_to_local_point(tri.v1_mm));
            vertices.push(setup_frame.world_to_local_point(tri.v2_mm));
            indexed_faces.push(([base, base + 1, base + 2], tri.face_id.0));
        }

        TriMesh3D::from_indexed_with_faces(vertices, &indexed_faces)
    }
}
