use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use chip_math::{Aabb3, DVec3, RigidFrame3};
use serde::{Deserialize, Serialize};

use crate::{
    mesh::{MeshTriangle, TriangleMeshBody, build_render_mesh_for_triangle_mesh},
    model::{
        BRepEdge, BRepFace, BRepLoop, BodyId, CadDocument, CurveKind, EdgeId, EdgePolyline,
        EntitySignatureKind, FaceId, FaceTriangle, GeometricSignature, LoopId, OrientedEdgeUse,
        RenderMesh, RenderVertex, SolidBody, StepUnitKind, SurfaceKind,
        mesh_face_sentinel_for_slot,
    },
};

/// Stable composite key identifying a logical part (whole model, individual STEP solid body,
/// or patterned/mirrored instance) inside a composed Setup [`CadDocument`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PartKey {
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
}

impl PartKey {
    pub fn whole_model(model_id: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            body_index: None,
            instance_id: None,
        }
    }

    pub fn model_body(model_id: impl Into<String>, body_index: u32) -> Self {
        Self {
            model_id: model_id.into(),
            body_index: Some(body_index),
            instance_id: None,
        }
    }

    /// Attaches a deterministic `instance_id` to this [`PartKey`].
    #[must_use]
    pub fn with_instance(mut self, instance_id: impl Into<String>) -> Self {
        let id = instance_id.into();
        self.instance_id = if id.is_empty() { None } else { Some(id) };
        self
    }

    /// Returns the optional instance identifier suffix (without leading `#`).
    #[inline]
    pub fn instance_suffix(&self) -> Option<&str> {
        self.instance_id.as_deref()
    }

    /// Formats this key as `<model_id>[:<body_index>][#<instance_id>]`.
    pub fn selector_string(&self) -> String {
        let mut out = self.model_id.clone();
        if let Some(bi) = self.body_index {
            out.push(':');
            out.push_str(&bi.to_string());
        }
        if let Some(ref inst) = self.instance_id {
            out.push('#');
            out.push_str(inst);
        }
        out
    }
}

/// Borrowed input entry passed to [`CadDocument::compose`].
#[derive(Debug, Clone)]
pub struct ComposedPartInput<'a> {
    pub key: PartKey,
    pub display_name: String,
    pub doc: &'a CadDocument,
    /// When `Some(bid)`, only that single body (`SolidBody` or `TriangleMeshBody`) is extracted
    /// from `doc`; when `None`, every solid and mesh body in `doc` is included.
    pub body_filter: Option<BodyId>,
    /// Rigid frame (`f64` mm) mapping part-local coordinates into composed Setup coordinates.
    pub transform: RigidFrame3,
    /// Reflect part-local X coordinates (`x -> -x`) prior to applying `transform`.
    pub mirror_x: bool,
    /// Reflect part-local Y coordinates (`y -> -y`) prior to applying `transform`.
    pub mirror_y: bool,
}

/// Bidirectional provenance mapping between composed Setup [`CadDocument`] entity IDs and their
/// originating part-local [`PartKey`] and local entity IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComposedCadProvenance {
    /// Optional primary `ModelRole::Part` ID used when resolving legacy `SelectionBinding`s
    /// whose `model_id` is `None`.
    pub primary_model_id: Option<String>,
    pub body_to_part: BTreeMap<BodyId, PartKey>,
    pub body_display_names: BTreeMap<BodyId, String>,
    pub body_to_local: BTreeMap<BodyId, (PartKey, BodyId)>,
    pub local_to_body: BTreeMap<(PartKey, BodyId), BodyId>,
    pub face_to_local: BTreeMap<FaceId, (PartKey, FaceId)>,
    pub local_to_face: BTreeMap<(PartKey, FaceId), FaceId>,
    pub edge_to_local: BTreeMap<EdgeId, (PartKey, EdgeId)>,
    pub local_to_edge: BTreeMap<(PartKey, EdgeId), EdgeId>,
    pub loop_to_local: BTreeMap<LoopId, (PartKey, LoopId)>,
    pub local_to_loop: BTreeMap<(PartKey, LoopId), LoopId>,
    pub mesh_sentinel_to_part: BTreeMap<FaceId, PartKey>,
    pub mesh_sentinel_to_body: BTreeMap<FaceId, BodyId>,
}

impl ComposedCadProvenance {
    /// Resolves an explicit [`PartKey`] and local [`FaceId`] to its composed [`FaceId`].
    pub fn resolve_composed_face_for_key(
        &self,
        key: &PartKey,
        local_face_id: FaceId,
    ) -> Option<FaceId> {
        self.local_to_face
            .get(&(key.clone(), local_face_id))
            .copied()
    }

    /// Resolves an explicit [`PartKey`] and local [`LoopId`] to its composed [`LoopId`].
    pub fn resolve_composed_loop_for_key(
        &self,
        key: &PartKey,
        local_loop_id: LoopId,
    ) -> Option<LoopId> {
        self.local_to_loop
            .get(&(key.clone(), local_loop_id))
            .copied()
    }

    /// Resolves an explicit [`PartKey`] and local [`EdgeId`] to its composed [`EdgeId`].
    pub fn resolve_composed_edge_for_key(
        &self,
        key: &PartKey,
        local_edge_id: EdgeId,
    ) -> Option<EdgeId> {
        self.local_to_edge
            .get(&(key.clone(), local_edge_id))
            .copied()
    }

    /// Resolves an explicit [`PartKey`] and local [`BodyId`] to its composed [`BodyId`].
    pub fn resolve_composed_body_for_key(
        &self,
        key: &PartKey,
        local_body_id: BodyId,
    ) -> Option<BodyId> {
        self.local_to_body
            .get(&(key.clone(), local_body_id))
            .copied()
    }

    fn resolve_composed_entry<Id: Copy + Eq + Ord>(
        map: &BTreeMap<(PartKey, Id), Id>,
        primary_model_id: Option<&str>,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_id: Id,
    ) -> Option<Id> {
        let effective_mid = model_id.or(primary_model_id)?;
        let by_body = PartKey::model_body(effective_mid, local_body_id.0);
        if let Some(&id) = map.get(&(by_body, local_id)) {
            return Some(id);
        }
        let whole = PartKey::whole_model(effective_mid);
        if let Some(&id) = map.get(&(whole, local_id)) {
            return Some(id);
        }
        map.iter()
            .find(|((k, lid), _)| {
                *lid == local_id
                    && k.model_id == effective_mid
                    && (k.body_index == Some(local_body_id.0) || k.body_index.is_none())
            })
            .map(|(_, &id)| id)
    }

    fn resolve_all_composed_entries<Id: Copy + Eq + Ord>(
        map: &BTreeMap<(PartKey, Id), Id>,
        primary_model_id: Option<&str>,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_id: Id,
    ) -> Vec<Id> {
        let Some(effective_mid) = model_id.or(primary_model_id) else {
            return Vec::new();
        };
        let mut out: Vec<Id> = map
            .iter()
            .filter(|((k, lid), _)| {
                *lid == local_id
                    && k.model_id == effective_mid
                    && (k.body_index == Some(local_body_id.0) || k.body_index.is_none())
            })
            .map(|(_, &id)| id)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Resolves a part-local `(model_id, local_body_id, local_face_id)` triple to every live
    /// composed [`FaceId`] across all included instances of that part in deterministic order.
    pub fn resolve_all_composed_faces(
        &self,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_face_id: FaceId,
    ) -> Vec<FaceId> {
        Self::resolve_all_composed_entries(
            &self.local_to_face,
            self.primary_model_id.as_deref(),
            model_id,
            local_body_id,
            local_face_id,
        )
    }

    /// Resolves a part-local `(model_id, local_body_id, local_loop_id)` triple to every live
    /// composed [`LoopId`] across all included instances of that part in deterministic order.
    pub fn resolve_all_composed_loops(
        &self,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_loop_id: LoopId,
    ) -> Vec<LoopId> {
        Self::resolve_all_composed_entries(
            &self.local_to_loop,
            self.primary_model_id.as_deref(),
            model_id,
            local_body_id,
            local_loop_id,
        )
    }

    /// Resolves a part-local `(model_id, local_body_id, local_face_id)` triple to its composed
    /// [`FaceId`], honoring per-body STEP placements (`body_index: Some(...)`), whole-model
    /// placements (`body_index: None`), and deterministic instanced fallback when only instanced
    /// keys exist.
    pub fn resolve_composed_face(
        &self,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_face_id: FaceId,
    ) -> Option<FaceId> {
        Self::resolve_composed_entry(
            &self.local_to_face,
            self.primary_model_id.as_deref(),
            model_id,
            local_body_id,
            local_face_id,
        )
    }

    /// Resolves a part-local `(model_id, local_body_id, local_loop_id)` triple to its composed
    /// [`LoopId`].
    pub fn resolve_composed_loop(
        &self,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_loop_id: LoopId,
    ) -> Option<LoopId> {
        Self::resolve_composed_entry(
            &self.local_to_loop,
            self.primary_model_id.as_deref(),
            model_id,
            local_body_id,
            local_loop_id,
        )
    }

    /// Resolves a part-local `(model_id, local_body_id, local_edge_id)` triple to its composed
    /// [`EdgeId`].
    pub fn resolve_composed_edge(
        &self,
        model_id: Option<&str>,
        local_body_id: BodyId,
        local_edge_id: EdgeId,
    ) -> Option<EdgeId> {
        Self::resolve_composed_entry(
            &self.local_to_edge,
            self.primary_model_id.as_deref(),
            model_id,
            local_body_id,
            local_edge_id,
        )
    }

    /// Resolves a part-local `(model_id, local_body_id)` pair to its composed [`BodyId`].
    pub fn resolve_composed_body(
        &self,
        model_id: Option<&str>,
        local_body_id: BodyId,
    ) -> Option<BodyId> {
        Self::resolve_composed_entry(
            &self.local_to_body,
            self.primary_model_id.as_deref(),
            model_id,
            local_body_id,
            local_body_id,
        )
    }

    /// Returns the human-readable display name for a composed [`BodyId`].
    pub fn part_display_name_for_body(&self, body_id: BodyId) -> Option<&str> {
        self.body_display_names.get(&body_id).map(String::as_str)
    }

    /// Returns the human-readable display name for a composed mesh pick sentinel [`FaceId`].
    pub fn part_display_name_for_mesh_sentinel(&self, sentinel: FaceId) -> Option<&str> {
        let bid = self.mesh_sentinel_to_body.get(&sentinel)?;
        self.part_display_name_for_body(*bid)
    }
}

/// Output of [`CadDocument::compose`]: a single deterministic Setup [`CadDocument`] paired with its
/// bidirectional [`ComposedCadProvenance`].
#[derive(Debug, Clone)]
pub struct ComposedCadDocument {
    pub doc: CadDocument,
    pub provenance: ComposedCadProvenance,
}

impl ComposedCadDocument {
    /// Returns an empty composed document (used for Pure-2D projects or Setups excluding all parts).
    pub fn empty() -> Self {
        Self {
            doc: CadDocument::empty(),
            provenance: ComposedCadProvenance::default(),
        }
    }

    /// Zero-overhead single-model wrapper preserving `doc` verbatim (with `composed_provenance = None`
    /// so single-model uniform-pose Setups retain 100% bit-for-bit parity).
    pub fn from_single_model(model_id: impl Into<String>, doc: CadDocument) -> Self {
        let mid = model_id.into();
        let key = PartKey::whole_model(mid.clone());
        let mut prov = ComposedCadProvenance {
            primary_model_id: Some(mid),
            ..ComposedCadProvenance::default()
        };
        for b in &doc.bodies {
            prov.body_to_part.insert(b.id, key.clone());
            prov.body_display_names.insert(b.id, b.name.clone());
            prov.body_to_local.insert(b.id, (key.clone(), b.id));
            prov.local_to_body.insert((key.clone(), b.id), b.id);
        }
        for (slot, m) in doc.meshes.iter().enumerate() {
            let sentinel = mesh_face_sentinel_for_slot(slot as u32);
            prov.body_to_part.insert(m.id, key.clone());
            prov.body_display_names.insert(m.id, m.name.clone());
            prov.body_to_local.insert(m.id, (key.clone(), m.id));
            prov.local_to_body.insert((key.clone(), m.id), m.id);
            prov.mesh_sentinel_to_part.insert(sentinel, key.clone());
            prov.mesh_sentinel_to_body.insert(sentinel, m.id);
        }
        for f in &doc.faces {
            prov.face_to_local.insert(f.id, (key.clone(), f.id));
            prov.local_to_face.insert((key.clone(), f.id), f.id);
        }
        for e in &doc.edges {
            prov.edge_to_local.insert(e.id, (key.clone(), e.id));
            prov.local_to_edge.insert((key.clone(), e.id), e.id);
        }
        for lp in &doc.loops {
            prov.loop_to_local.insert(lp.id, (key.clone(), lp.id));
            prov.local_to_loop.insert((key.clone(), lp.id), lp.id);
        }
        Self {
            doc,
            provenance: prov,
        }
    }

    /// Sets `primary_model_id` on both `self.provenance` and `self.doc.composed_provenance`.
    pub fn set_primary_model_id(&mut self, primary_model_id: Option<String>) {
        self.provenance.primary_model_id = primary_model_id;
        if self.doc.composed_provenance.is_some() {
            self.doc.composed_provenance = Some(Arc::new(self.provenance.clone()));
        }
    }
}

impl CadDocument {
    /// Extracts a single [`SolidBody`] or [`TriangleMeshBody`] (`body_id`) into a standalone
    /// [`CadDocument`] with dense 0-based `BodyId`/`FaceId`/`LoopId`/`EdgeId` indices, preserving
    /// exact local `f64` geometry, render/pick tessellations, and [`GeometricSignature`]s.
    pub fn extract_body(&self, body_id: BodyId) -> Option<CadDocument> {
        if let Some(body) = self.bodies.iter().find(|b| b.id == body_id) {
            let mut face_map: HashMap<FaceId, FaceId> = HashMap::with_capacity(body.faces.len());
            let mut edge_map: HashMap<EdgeId, EdgeId> = HashMap::with_capacity(body.edges.len());
            let mut loop_map: HashMap<LoopId, LoopId> = HashMap::new();

            let mut new_faces: Vec<BRepFace> = Vec::with_capacity(body.faces.len());
            let mut new_loops: Vec<BRepLoop> = Vec::new();
            let mut new_edges: Vec<BRepEdge> = Vec::with_capacity(body.edges.len());

            for &old_fid in &body.faces {
                if self.face(old_fid).is_some() && !face_map.contains_key(&old_fid) {
                    let nf = FaceId(face_map.len() as u32);
                    face_map.insert(old_fid, nf);
                }
            }
            for &old_eid in &body.edges {
                if self.edge(old_eid).is_some() && !edge_map.contains_key(&old_eid) {
                    let ne = EdgeId(edge_map.len() as u32);
                    edge_map.insert(old_eid, ne);
                }
            }
            // Collect loops belonging to any face in this body (and any edges referenced by those loops).
            for &old_fid in &body.faces {
                let Some(f) = self.face(old_fid) else {
                    continue;
                };
                for old_lid in f
                    .outer_loop
                    .into_iter()
                    .chain(f.inner_loops.iter().copied())
                {
                    if let Some(lp) = self.brep_loop(old_lid) {
                        if !loop_map.contains_key(&old_lid) {
                            let nl = LoopId(loop_map.len() as u32);
                            loop_map.insert(old_lid, nl);
                        }
                        for eu in &lp.edges {
                            if self.edge(eu.edge_id).is_some()
                                && !edge_map.contains_key(&eu.edge_id)
                            {
                                let ne = EdgeId(edge_map.len() as u32);
                                edge_map.insert(eu.edge_id, ne);
                            }
                        }
                    }
                }
            }

            // Emit edges in deterministic new EdgeId order
            let mut sorted_edges: Vec<(EdgeId, EdgeId)> =
                edge_map.iter().map(|(&old, &new)| (new, old)).collect();
            sorted_edges.sort_by_key(|(new, _)| new.0);
            for (new_eid, old_eid) in sorted_edges {
                let Some(old_e) = self.edge(old_eid) else {
                    continue;
                };
                new_edges.push(BRepEdge {
                    id: new_eid,
                    body_id: BodyId(0),
                    curve: old_e.curve,
                    length_mm: old_e.length_mm,
                    aabb_mm: old_e.aabb_mm,
                    adjacent_faces: old_e
                        .adjacent_faces
                        .iter()
                        .filter_map(|fid| face_map.get(fid).copied())
                        .collect(),
                    loops: old_e
                        .loops
                        .iter()
                        .filter_map(|lid| loop_map.get(lid).copied())
                        .collect(),
                    signature: old_e.signature.clone(),
                });
            }

            // Emit loops in deterministic new LoopId order
            let mut sorted_loops: Vec<(LoopId, LoopId)> =
                loop_map.iter().map(|(&old, &new)| (new, old)).collect();
            sorted_loops.sort_by_key(|(new, _)| new.0);
            for (new_lid, old_lid) in sorted_loops {
                let Some(old_lp) = self.brep_loop(old_lid) else {
                    continue;
                };
                let Some(&new_fid) = face_map.get(&old_lp.face_id) else {
                    continue;
                };
                new_loops.push(BRepLoop {
                    id: new_lid,
                    face_id: new_fid,
                    is_outer: old_lp.is_outer,
                    edges: old_lp
                        .edges
                        .iter()
                        .filter_map(|eu| {
                            edge_map.get(&eu.edge_id).map(|&new_eid| OrientedEdgeUse {
                                edge_id: new_eid,
                                forward: eu.forward,
                            })
                        })
                        .collect(),
                    signature: old_lp.signature.clone(),
                });
            }

            // Emit faces in deterministic new FaceId order
            let mut sorted_faces: Vec<(FaceId, FaceId)> =
                face_map.iter().map(|(&old, &new)| (new, old)).collect();
            sorted_faces.sort_by_key(|(new, _)| new.0);
            let mut body_aabb = Aabb3::EMPTY;
            for (new_fid, old_fid) in sorted_faces {
                let Some(old_f) = self.face(old_fid) else {
                    continue;
                };
                body_aabb = body_aabb.union(&old_f.aabb_mm);
                new_faces.push(BRepFace {
                    id: new_fid,
                    body_id: BodyId(0),
                    surface: old_f.surface,
                    area_mm2: old_f.area_mm2,
                    aabb_mm: old_f.aabb_mm,
                    outer_loop: old_f.outer_loop.and_then(|l| loop_map.get(&l).copied()),
                    inner_loops: old_f
                        .inner_loops
                        .iter()
                        .filter_map(|l| loop_map.get(l).copied())
                        .collect(),
                    signature: old_f.signature.clone(),
                });
            }
            if !body_aabb.is_valid() {
                body_aabb = body.aabb_mm;
            }

            // Filter render triangles, pick triangles, and edge polylines
            let mut vert_remap: HashMap<u32, u32> = HashMap::new();
            let mut new_verts: Vec<RenderVertex> = Vec::new();
            let mut new_indices: Vec<u32> = Vec::new();
            for tri in self.render_mesh.indices.as_chunks::<3>().0 {
                let Some(v0) = self.render_mesh.vertices.get(tri[0] as usize) else {
                    continue;
                };
                let Some(&new_fid) = face_map.get(&FaceId(v0.face_id)) else {
                    continue;
                };
                for &old_vi in tri {
                    let Some(v) = self.render_mesh.vertices.get(old_vi as usize) else {
                        continue;
                    };
                    let new_vi = *vert_remap.entry(old_vi).or_insert_with(|| {
                        let idx = new_verts.len() as u32;
                        new_verts.push(RenderVertex {
                            position_mm: v.position_mm,
                            normal: v.normal,
                            face_id: new_fid.0,
                        });
                        idx
                    });
                    new_indices.push(new_vi);
                }
            }

            let pick_triangles: Vec<FaceTriangle> = self
                .render_mesh
                .pick_triangles
                .iter()
                .filter_map(|t| {
                    face_map.get(&t.face_id).map(|&new_fid| FaceTriangle {
                        face_id: new_fid,
                        v0_mm: t.v0_mm,
                        v1_mm: t.v1_mm,
                        v2_mm: t.v2_mm,
                    })
                })
                .collect();

            let edge_polylines: Vec<EdgePolyline> = self
                .render_mesh
                .edge_polylines
                .iter()
                .filter_map(|ep| {
                    edge_map.get(&ep.edge_id).map(|&new_eid| EdgePolyline {
                        edge_id: new_eid,
                        points_mm: ep.points_mm.clone(),
                    })
                })
                .collect();

            let new_body = SolidBody {
                id: BodyId(0),
                name: body.name.clone(),
                step_entity_id: body.step_entity_id,
                occurrence_key: body.occurrence_key.clone(),
                faces: (0..new_faces.len()).map(|i| FaceId(i as u32)).collect(),
                edges: (0..new_edges.len()).map(|i| EdgeId(i as u32)).collect(),
                aabb_mm: body_aabb,
            };

            return Some(CadDocument {
                source_name: format!("{}::{}", self.source_name, body.name),
                detected_unit: self.detected_unit,
                bodies: vec![new_body],
                meshes: Vec::new(),
                faces: new_faces,
                loops: new_loops,
                edges: new_edges,
                aabb_mm: body_aabb,
                render_mesh: RenderMesh {
                    vertices: new_verts,
                    indices: new_indices,
                    pick_triangles,
                    edge_polylines,
                },
                load_diagnostics: self.load_diagnostics.clone(),
                composed_provenance: None,
            });
        }

        if let Some(mesh) = self.meshes.iter().find(|m| m.id == body_id) {
            let mut cloned = mesh.clone();
            cloned.id = BodyId(0);
            return Some(CadDocument::from_mesh(
                format!("{}::{}", self.source_name, mesh.name),
                cloned,
            ));
        }

        None
    }

    /// Deterministically composes one or more positioned CAD/mesh parts into a unified
    /// [`ComposedCadDocument`] with globally unique sequential [`BodyId`]s across **both**
    /// `doc.bodies` and `doc.meshes`, distinct per-mesh pick sentinels, exact `f64` rigid-frame
    /// transformed analytic surfaces/curves/meshes, and full bidirectional [`ComposedCadProvenance`].
    pub fn compose(parts: &[ComposedPartInput<'_>]) -> ComposedCadDocument {
        if parts.is_empty() {
            return ComposedCadDocument::empty();
        }

        let mut bodies: Vec<SolidBody> = Vec::new();
        let mut meshes: Vec<TriangleMeshBody> = Vec::new();
        let mut faces: Vec<BRepFace> = Vec::new();
        let mut loops: Vec<BRepLoop> = Vec::new();
        let mut edges: Vec<BRepEdge> = Vec::new();
        let mut render_mesh = RenderMesh::default();
        let mut doc_aabb = Aabb3::EMPTY;

        let mut prov = ComposedCadProvenance {
            primary_model_id: Some(parts[0].key.model_id.clone()),
            ..ComposedCadProvenance::default()
        };

        let mut next_body_id: u32 = 0;
        let mut next_mesh_slot: u32 = 0;

        for part in parts {
            let src = part.doc;
            let mxf = MirrorRigidTransform::new(part.transform, part.mirror_x, part.mirror_y);
            let is_id = mxf.is_identity();
            let is_odd = mxf.is_odd_reflection();

            // 1. Compose B-Rep solid bodies from `part.doc` matching `part.body_filter`
            let matching_bodies: Vec<&SolidBody> = src
                .bodies
                .iter()
                .filter(|b| part.body_filter.is_none_or(|want| b.id == want))
                .collect();

            if !matching_bodies.is_empty() {
                let mut local_face_to_global: HashMap<FaceId, FaceId> = HashMap::new();
                let mut local_edge_to_global: HashMap<EdgeId, EdgeId> = HashMap::new();
                let mut local_loop_to_global: HashMap<LoopId, LoopId> = HashMap::new();
                let mut local_body_to_global: HashMap<BodyId, BodyId> = HashMap::new();

                // Assign globally unique BodyIds, FaceIds, LoopIds, EdgeIds deterministically
                for src_body in &matching_bodies {
                    let g_bid = BodyId(next_body_id);
                    next_body_id = next_body_id.saturating_add(1);
                    local_body_to_global.insert(src_body.id, g_bid);

                    let disp_name = if matching_bodies.len() == 1 && !part.display_name.is_empty() {
                        part.display_name.clone()
                    } else if !src_body.name.is_empty() {
                        src_body.name.clone()
                    } else {
                        part.display_name.clone()
                    };
                    prov.body_to_part.insert(g_bid, part.key.clone());
                    prov.body_display_names.insert(g_bid, disp_name);
                    prov.body_to_local
                        .insert(g_bid, (part.key.clone(), src_body.id));
                    prov.local_to_body
                        .insert((part.key.clone(), src_body.id), g_bid);

                    for &old_fid in &src_body.faces {
                        if src.face(old_fid).is_some()
                            && !local_face_to_global.contains_key(&old_fid)
                        {
                            let g_fid =
                                FaceId(faces.len() as u32 + local_face_to_global.len() as u32);
                            local_face_to_global.insert(old_fid, g_fid);
                        }
                    }
                    for &old_eid in &src_body.edges {
                        if src.edge(old_eid).is_some()
                            && !local_edge_to_global.contains_key(&old_eid)
                        {
                            let g_eid =
                                EdgeId(edges.len() as u32 + local_edge_to_global.len() as u32);
                            local_edge_to_global.insert(old_eid, g_eid);
                        }
                    }
                    for &old_fid in &src_body.faces {
                        let Some(f) = src.face(old_fid) else {
                            continue;
                        };
                        for old_lid in f
                            .outer_loop
                            .into_iter()
                            .chain(f.inner_loops.iter().copied())
                        {
                            if let Some(lp) = src.brep_loop(old_lid) {
                                if !local_loop_to_global.contains_key(&old_lid) {
                                    let g_lid = LoopId(
                                        loops.len() as u32 + local_loop_to_global.len() as u32,
                                    );
                                    local_loop_to_global.insert(old_lid, g_lid);
                                }
                                for eu in &lp.edges {
                                    if src.edge(eu.edge_id).is_some()
                                        && !local_edge_to_global.contains_key(&eu.edge_id)
                                    {
                                        let g_eid = EdgeId(
                                            edges.len() as u32 + local_edge_to_global.len() as u32,
                                        );
                                        local_edge_to_global.insert(eu.edge_id, g_eid);
                                    }
                                }
                            }
                        }
                    }
                }

                // Append transformed pick_triangles, render vertices/indices, and edge polylines first
                // so we compute tight transformed per-face & per-edge AABBs in exact `f64` mm!
                let mut face_aabbs: HashMap<FaceId, Aabb3> = HashMap::new();
                for t in &src.render_mesh.pick_triangles {
                    let Some(&g_fid) = local_face_to_global.get(&t.face_id) else {
                        continue;
                    };
                    let v0 = if is_id {
                        t.v0_mm
                    } else {
                        mxf.map_point(t.v0_mm)
                    };
                    let v1 = if is_id {
                        t.v1_mm
                    } else {
                        mxf.map_point(t.v1_mm)
                    };
                    let v2 = if is_id {
                        t.v2_mm
                    } else {
                        mxf.map_point(t.v2_mm)
                    };
                    let (v1_out, v2_out) = if is_odd { (v2, v1) } else { (v1, v2) };
                    let ent = face_aabbs.entry(g_fid).or_insert(Aabb3::EMPTY);
                    ent.extend_point(v0);
                    ent.extend_point(v1_out);
                    ent.extend_point(v2_out);
                    render_mesh.pick_triangles.push(FaceTriangle {
                        face_id: g_fid,
                        v0_mm: v0,
                        v1_mm: v1_out,
                        v2_mm: v2_out,
                    });
                }

                let mut vert_remap: HashMap<u32, u32> = HashMap::new();
                for tri in src.render_mesh.indices.as_chunks::<3>().0 {
                    let Some(v0) = src.render_mesh.vertices.get(tri[0] as usize) else {
                        continue;
                    };
                    let Some(&g_fid) = local_face_to_global.get(&FaceId(v0.face_id)) else {
                        continue;
                    };
                    let ordered = if is_odd {
                        [tri[0], tri[2], tri[1]]
                    } else {
                        *tri
                    };
                    for old_vi in ordered {
                        let Some(v) = src.render_mesh.vertices.get(old_vi as usize) else {
                            continue;
                        };
                        let new_vi = *vert_remap.entry(old_vi).or_insert_with(|| {
                            let idx = render_mesh.vertices.len() as u32;
                            let (pos_mm, norm) = if is_id {
                                (v.position_mm, v.normal)
                            } else {
                                let p = mxf.map_point(DVec3::new(
                                    f64::from(v.position_mm[0]),
                                    f64::from(v.position_mm[1]),
                                    f64::from(v.position_mm[2]),
                                ));
                                let n = mxf.map_dir_norm(DVec3::new(
                                    f64::from(v.normal[0]),
                                    f64::from(v.normal[1]),
                                    f64::from(v.normal[2]),
                                ));
                                (
                                    [p.x as f32, p.y as f32, p.z as f32],
                                    [n.x as f32, n.y as f32, n.z as f32],
                                )
                            };
                            render_mesh.vertices.push(RenderVertex {
                                position_mm: pos_mm,
                                normal: norm,
                                face_id: g_fid.0,
                            });
                            idx
                        });
                        render_mesh.indices.push(new_vi);
                    }
                }

                let mut edge_aabbs: HashMap<EdgeId, Aabb3> = HashMap::new();
                for ep in &src.render_mesh.edge_polylines {
                    let Some(&g_eid) = local_edge_to_global.get(&ep.edge_id) else {
                        continue;
                    };
                    let pts: Vec<DVec3> = if is_id {
                        ep.points_mm.clone()
                    } else {
                        ep.points_mm.iter().map(|&p| mxf.map_point(p)).collect()
                    };
                    let ent = edge_aabbs.entry(g_eid).or_insert(Aabb3::EMPTY);
                    for &p in &pts {
                        ent.extend_point(p);
                    }
                    render_mesh.edge_polylines.push(EdgePolyline {
                        edge_id: g_eid,
                        points_mm: pts,
                    });
                }

                // Append transformed edges in deterministic global EdgeId order
                let mut sorted_edges: Vec<(EdgeId, EdgeId)> = local_edge_to_global
                    .iter()
                    .map(|(&old, &new)| (new, old))
                    .collect();
                sorted_edges.sort_by_key(|(new, _)| new.0);
                for (g_eid, old_eid) in sorted_edges {
                    let Some(old_e) = src.edge(old_eid) else {
                        continue;
                    };
                    let g_bid = local_body_to_global
                        .get(&old_e.body_id)
                        .copied()
                        .unwrap_or(BodyId(0));
                    let aabb_mm = edge_aabbs
                        .get(&g_eid)
                        .copied()
                        .filter(|b| b.is_valid())
                        .unwrap_or_else(|| transform_aabb_mirrored(old_e.aabb_mm, &mxf));
                    let curve = if is_id {
                        old_e.curve
                    } else {
                        transform_curve_mirrored(old_e.curve, &mxf)
                    };
                    let sig = if is_id {
                        old_e.signature.clone()
                    } else {
                        transform_signature_mirrored(&old_e.signature, &mxf, aabb_mm)
                    };
                    prov.edge_to_local
                        .insert(g_eid, (part.key.clone(), old_eid));
                    prov.local_to_edge
                        .insert((part.key.clone(), old_eid), g_eid);
                    edges.push(BRepEdge {
                        id: g_eid,
                        body_id: g_bid,
                        curve,
                        length_mm: old_e.length_mm,
                        aabb_mm,
                        adjacent_faces: old_e
                            .adjacent_faces
                            .iter()
                            .filter_map(|fid| local_face_to_global.get(fid).copied())
                            .collect(),
                        loops: old_e
                            .loops
                            .iter()
                            .filter_map(|lid| local_loop_to_global.get(lid).copied())
                            .collect(),
                        signature: sig,
                    });
                }

                // Append transformed loops in deterministic global LoopId order
                let mut sorted_loops: Vec<(LoopId, LoopId)> = local_loop_to_global
                    .iter()
                    .map(|(&old, &new)| (new, old))
                    .collect();
                sorted_loops.sort_by_key(|(new, _)| new.0);
                for (g_lid, old_lid) in sorted_loops {
                    let Some(old_lp) = src.brep_loop(old_lid) else {
                        continue;
                    };
                    let Some(&g_fid) = local_face_to_global.get(&old_lp.face_id) else {
                        continue;
                    };
                    let mut mapped_uses: Vec<OrientedEdgeUse> = old_lp
                        .edges
                        .iter()
                        .filter_map(|eu| {
                            local_edge_to_global
                                .get(&eu.edge_id)
                                .map(|&g_eid| OrientedEdgeUse {
                                    edge_id: g_eid,
                                    forward: if is_odd { !eu.forward } else { eu.forward },
                                })
                        })
                        .collect();
                    if is_odd {
                        mapped_uses.reverse();
                    }
                    let mut lp_aabb = Aabb3::EMPTY;
                    for eu in &mapped_uses {
                        if let Some(e) = edges.get(eu.edge_id.0 as usize) {
                            lp_aabb = lp_aabb.union(&e.aabb_mm);
                        }
                    }
                    if !lp_aabb.is_valid() {
                        lp_aabb = transform_aabb_mirrored(old_lp.signature.aabb_mm, &mxf);
                    }
                    let sig = if is_id {
                        old_lp.signature.clone()
                    } else {
                        transform_signature_mirrored(&old_lp.signature, &mxf, lp_aabb)
                    };
                    prov.loop_to_local
                        .insert(g_lid, (part.key.clone(), old_lid));
                    prov.local_to_loop
                        .insert((part.key.clone(), old_lid), g_lid);
                    loops.push(BRepLoop {
                        id: g_lid,
                        face_id: g_fid,
                        is_outer: old_lp.is_outer,
                        edges: mapped_uses,
                        signature: sig,
                    });
                }

                // Append transformed faces in deterministic global FaceId order
                let mut sorted_faces: Vec<(FaceId, FaceId)> = local_face_to_global
                    .iter()
                    .map(|(&old, &new)| (new, old))
                    .collect();
                sorted_faces.sort_by_key(|(new, _)| new.0);
                for (g_fid, old_fid) in sorted_faces {
                    let Some(old_f) = src.face(old_fid) else {
                        continue;
                    };
                    let g_bid = local_body_to_global
                        .get(&old_f.body_id)
                        .copied()
                        .unwrap_or(BodyId(0));
                    let aabb_mm = face_aabbs
                        .get(&g_fid)
                        .copied()
                        .filter(|b| b.is_valid())
                        .unwrap_or_else(|| transform_aabb_mirrored(old_f.aabb_mm, &mxf));
                    let surface = if is_id {
                        old_f.surface
                    } else {
                        transform_surface_mirrored(old_f.surface, &mxf)
                    };
                    let sig = if is_id {
                        old_f.signature.clone()
                    } else {
                        transform_signature_mirrored(&old_f.signature, &mxf, aabb_mm)
                    };
                    prov.face_to_local
                        .insert(g_fid, (part.key.clone(), old_fid));
                    prov.local_to_face
                        .insert((part.key.clone(), old_fid), g_fid);
                    faces.push(BRepFace {
                        id: g_fid,
                        body_id: g_bid,
                        surface,
                        area_mm2: old_f.area_mm2,
                        aabb_mm,
                        outer_loop: old_f
                            .outer_loop
                            .and_then(|l| local_loop_to_global.get(&l).copied()),
                        inner_loops: old_f
                            .inner_loops
                            .iter()
                            .filter_map(|l| local_loop_to_global.get(l).copied())
                            .collect(),
                        signature: sig,
                    });
                }

                // Append SolidBody records with tight recomputed AABBs
                for src_body in &matching_bodies {
                    let Some(&g_bid) = local_body_to_global.get(&src_body.id) else {
                        continue;
                    };
                    let g_faces: Vec<FaceId> = src_body
                        .faces
                        .iter()
                        .filter_map(|fid| local_face_to_global.get(fid).copied())
                        .collect();
                    let g_edges: Vec<EdgeId> = src_body
                        .edges
                        .iter()
                        .filter_map(|eid| local_edge_to_global.get(eid).copied())
                        .collect();
                    let mut b_aabb = Aabb3::EMPTY;
                    for &g_fid in &g_faces {
                        if let Some(f) = faces.get(g_fid.0 as usize) {
                            b_aabb = b_aabb.union(&f.aabb_mm);
                        }
                    }
                    if !b_aabb.is_valid() {
                        b_aabb = transform_aabb_mirrored(src_body.aabb_mm, &mxf);
                    }
                    doc_aabb = doc_aabb.union(&b_aabb);
                    let body_name = prov
                        .body_display_names
                        .get(&g_bid)
                        .cloned()
                        .unwrap_or_else(|| src_body.name.clone());
                    bodies.push(SolidBody {
                        id: g_bid,
                        name: body_name,
                        step_entity_id: src_body.step_entity_id,
                        occurrence_key: src_body.occurrence_key.clone(),
                        faces: g_faces,
                        edges: g_edges,
                        aabb_mm: b_aabb,
                    });
                }
            }

            // 2. Compose imported triangle meshes (`STL`/`OBJ`/`3MF`) with globally unique BodyIds
            //    and distinct non-colliding per-mesh pick sentinel FaceIds!
            let matching_meshes: Vec<&TriangleMeshBody> = src
                .meshes
                .iter()
                .filter(|m| part.body_filter.is_none_or(|want| m.id == want))
                .collect();

            for src_mesh in &matching_meshes {
                let g_bid = BodyId(next_body_id);
                next_body_id = next_body_id.saturating_add(1);

                let sentinel = mesh_face_sentinel_for_slot(next_mesh_slot);
                next_mesh_slot = next_mesh_slot.saturating_add(1);

                let disp_name = if matching_meshes.len() == 1 && !part.display_name.is_empty() {
                    part.display_name.clone()
                } else if !src_mesh.name.is_empty() {
                    src_mesh.name.clone()
                } else {
                    part.display_name.clone()
                };

                let mut transformed_mesh = if is_id {
                    (*src_mesh).clone()
                } else {
                    transform_triangle_mesh_mirrored(src_mesh, &mxf)
                };
                transformed_mesh.id = g_bid;
                transformed_mesh.name = disp_name.clone();

                let mesh_rm =
                    build_render_mesh_for_triangle_mesh(&transformed_mesh, 35.0, sentinel);
                let base_v = render_mesh.vertices.len() as u32;
                render_mesh.vertices.extend(mesh_rm.vertices);
                render_mesh
                    .indices
                    .extend(mesh_rm.indices.into_iter().map(|idx| idx + base_v));
                render_mesh.pick_triangles.extend(mesh_rm.pick_triangles);

                doc_aabb = doc_aabb.union(&transformed_mesh.aabb_mm);

                prov.body_to_part.insert(g_bid, part.key.clone());
                prov.body_display_names.insert(g_bid, disp_name);
                prov.body_to_local
                    .insert(g_bid, (part.key.clone(), src_mesh.id));
                prov.local_to_body
                    .insert((part.key.clone(), src_mesh.id), g_bid);
                prov.mesh_sentinel_to_part
                    .insert(sentinel, part.key.clone());
                prov.mesh_sentinel_to_body.insert(sentinel, g_bid);

                meshes.push(transformed_mesh);
            }
        }

        let source_name = if parts.len() == 1 {
            parts[0].doc.source_name.clone()
        } else {
            format!("Composed ({} parts)", parts.len())
        };
        let detected_unit = parts
            .first()
            .map_or(StepUnitKind::Millimeter, |p| p.doc.detected_unit);

        let prov_arc = Arc::new(prov.clone());
        let doc = CadDocument {
            source_name,
            detected_unit,
            bodies,
            meshes,
            faces,
            loops,
            edges,
            aabb_mm: doc_aabb,
            render_mesh,
            load_diagnostics: None,
            composed_provenance: Some(prov_arc),
        };

        ComposedCadDocument {
            doc,
            provenance: prov,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct MirrorRigidTransform {
    frame: RigidFrame3,
    sx: f64,
    sy: f64,
    odd_reflection: bool,
}

impl MirrorRigidTransform {
    #[inline]
    fn new(frame: RigidFrame3, mirror_x: bool, mirror_y: bool) -> Self {
        Self {
            frame,
            sx: if mirror_x { -1.0 } else { 1.0 },
            sy: if mirror_y { -1.0 } else { 1.0 },
            odd_reflection: mirror_x ^ mirror_y,
        }
    }

    #[inline]
    fn rigid(frame: RigidFrame3) -> Self {
        Self::new(frame, false, false)
    }

    #[inline]
    fn is_identity(&self) -> bool {
        self.frame == RigidFrame3::IDENTITY && self.sx > 0.0 && self.sy > 0.0
    }

    #[inline]
    fn is_odd_reflection(&self) -> bool {
        self.odd_reflection
    }

    #[inline]
    fn map_point(&self, p: DVec3) -> DVec3 {
        self.frame
            .local_to_world_point(DVec3::new(p.x * self.sx, p.y * self.sy, p.z))
    }

    #[inline]
    fn map_dir_norm(&self, d: DVec3) -> DVec3 {
        self.frame
            .local_to_world_dir(DVec3::new(d.x * self.sx, d.y * self.sy, d.z))
            .normalize_or_zero()
    }
}

fn transform_aabb_mirrored(aabb: Aabb3, xf: &MirrorRigidTransform) -> Aabb3 {
    if !aabb.is_valid() {
        return Aabb3::EMPTY;
    }
    if xf.is_identity() {
        return aabb;
    }
    let xs = [aabb.min.x, aabb.max.x];
    let ys = [aabb.min.y, aabb.max.y];
    let zs = [aabb.min.z, aabb.max.z];
    let mut out = Aabb3::EMPTY;
    for &x in &xs {
        for &y in &ys {
            for &z in &zs {
                out.extend_point(xf.map_point(DVec3::new(x, y, z)));
            }
        }
    }
    out
}

fn transform_surface_mirrored(surface: SurfaceKind, xf: &MirrorRigidTransform) -> SurfaceKind {
    match surface {
        SurfaceKind::Plane { origin_mm, normal } => SurfaceKind::Plane {
            origin_mm: xf.map_point(origin_mm),
            normal: xf.map_dir_norm(normal),
        },
        SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            radius_mm,
            is_internal,
        } => SurfaceKind::Cylinder {
            axis_origin_mm: xf.map_point(axis_origin_mm),
            axis_dir: xf.map_dir_norm(axis_dir),
            radius_mm,
            is_internal,
        },
        SurfaceKind::Cone {
            apex_mm,
            axis_dir,
            half_angle_rad,
        } => SurfaceKind::Cone {
            apex_mm: xf.map_point(apex_mm),
            axis_dir: xf.map_dir_norm(axis_dir),
            half_angle_rad,
        },
        SurfaceKind::Torus {
            center_mm,
            axis_dir,
            major_radius_mm,
            minor_radius_mm,
        } => SurfaceKind::Torus {
            center_mm: xf.map_point(center_mm),
            axis_dir: xf.map_dir_norm(axis_dir),
            major_radius_mm,
            minor_radius_mm,
        },
        SurfaceKind::OtherNurbs => SurfaceKind::OtherNurbs,
    }
}

fn transform_curve_mirrored(curve: CurveKind, xf: &MirrorRigidTransform) -> CurveKind {
    match curve {
        CurveKind::Line { start_mm, end_mm } => CurveKind::Line {
            start_mm: xf.map_point(start_mm),
            end_mm: xf.map_point(end_mm),
        },
        CurveKind::CircleArc {
            center_mm,
            normal,
            radius_mm,
            start_mm,
            end_mm,
            is_full_circle,
        } => {
            let mapped_normal = xf.map_dir_norm(normal);
            CurveKind::CircleArc {
                center_mm: xf.map_point(center_mm),
                normal: if xf.is_odd_reflection() {
                    -mapped_normal
                } else {
                    mapped_normal
                },
                radius_mm,
                start_mm: xf.map_point(start_mm),
                end_mm: xf.map_point(end_mm),
                is_full_circle,
            }
        }
        CurveKind::EllipseArc => CurveKind::EllipseArc,
        CurveKind::OtherNurbs => CurveKind::OtherNurbs,
    }
}

fn transform_signature_mirrored(
    sig: &GeometricSignature,
    xf: &MirrorRigidTransform,
    transformed_aabb: Aabb3,
) -> GeometricSignature {
    let mut normal_or_axis = match sig.kind {
        EntitySignatureKind::PlanarFace
        | EntitySignatureKind::InternalCylinderFace
        | EntitySignatureKind::ExternalCylinderFace
        | EntitySignatureKind::ConicalFace
        | EntitySignatureKind::OtherFace
        | EntitySignatureKind::LineEdge
        | EntitySignatureKind::CircleEdge
        | EntitySignatureKind::OtherEdge
        | EntitySignatureKind::EdgeLoop => xf.map_dir_norm(sig.normal_or_axis),
    };
    if xf.is_odd_reflection() && sig.kind == EntitySignatureKind::CircleEdge {
        normal_or_axis = -normal_or_axis;
    }
    GeometricSignature {
        kind: sig.kind,
        normal_or_axis,
        centroid_mm: xf.map_point(sig.centroid_mm),
        characteristic_measure: sig.characteristic_measure,
        aabb_mm: transformed_aabb,
    }
}

fn transform_triangle_mesh_mirrored(
    mesh: &TriangleMeshBody,
    xf: &MirrorRigidTransform,
) -> TriangleMeshBody {
    let vertices_mm: Vec<DVec3> = mesh.vertices_mm.iter().map(|&v| xf.map_point(v)).collect();
    let mut aabb_mm = Aabb3::EMPTY;
    for &v in &vertices_mm {
        aabb_mm.extend_point(v);
    }
    let is_odd = xf.is_odd_reflection();
    let mut triangles = Vec::with_capacity(mesh.triangles.len());
    for tri in &mesh.triangles {
        let [i0, i1, i2] = tri.indices;
        let out_indices = if is_odd { [i0, i2, i1] } else { [i0, i1, i2] };
        let v0 = vertices_mm[out_indices[0] as usize];
        let v1 = vertices_mm[out_indices[1] as usize];
        let v2 = vertices_mm[out_indices[2] as usize];
        let normal = xf.map_dir_norm(tri.normal);
        let mut taabb = Aabb3::EMPTY;
        taabb.extend_point(v0);
        taabb.extend_point(v1);
        taabb.extend_point(v2);
        triangles.push(MeshTriangle {
            indices: out_indices,
            normal,
            aabb: taabb,
        });
    }
    TriangleMeshBody {
        id: mesh.id,
        name: mesh.name.clone(),
        format: mesh.format,
        detected_unit: mesh.detected_unit,
        applied_unit: mesh.applied_unit,
        vertices_mm,
        triangles,
        aabb_mm,
        diagnostics: mesh.diagnostics.clone(),
    }
}

pub(crate) fn transform_aabb_rigid(aabb: Aabb3, frame: &RigidFrame3) -> Aabb3 {
    transform_aabb_mirrored(aabb, &MirrorRigidTransform::rigid(*frame))
}

pub(crate) fn transform_surface_rigid(surface: SurfaceKind, frame: &RigidFrame3) -> SurfaceKind {
    transform_surface_mirrored(surface, &MirrorRigidTransform::rigid(*frame))
}

pub(crate) fn transform_curve_rigid(curve: CurveKind, frame: &RigidFrame3) -> CurveKind {
    transform_curve_mirrored(curve, &MirrorRigidTransform::rigid(*frame))
}

pub(crate) fn transform_signature_rigid(
    sig: &GeometricSignature,
    frame: &RigidFrame3,
    transformed_aabb: Aabb3,
) -> GeometricSignature {
    transform_signature_mirrored(sig, &MirrorRigidTransform::rigid(*frame), transformed_aabb)
}
