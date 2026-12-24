//! Thin CAD/CAM -> `chip-stock` geometric adapter isolating `chip-cad` and `chip-cam` types
//! from the pure volumetric `chip-stock` kernels.

use std::collections::{BTreeMap, HashSet};

use chip_bvh::TriMesh3D;
use chip_cad::{BodyId, CadDocument, SurfaceKind, is_mesh_face_sentinel};
use chip_cam::{
    ExtractedFeature25D, GeometrySelectionItem, ResolvedRotaryConfig, ResolvedSetup,
    ResolvedStockGeometry, RotaryAxisKind, StockAxis, extract_selection_features,
};
use chip_math::{Aabb3, DVec3};
use chip_stock::{
    AnalyticHorizFace, Axis3, RotaryStockSpec, StockShapeSpec, TargetTriangle, TriDexelStock,
};

/// Converts `chip-cam`'s [`StockAxis`] into `chip-stock`'s [`Axis3`].
#[inline]
pub const fn axis3_from_stock_axis(axis: StockAxis) -> Axis3 {
    match axis {
        StockAxis::X => Axis3::X,
        StockAxis::Y => Axis3::Y,
        StockAxis::Z => Axis3::Z,
    }
}

/// Converts `chip-cam`'s [`RotaryAxisKind`] into `chip-stock`'s [`Axis3`].
#[inline]
pub const fn axis3_from_rotary_axis(axis: RotaryAxisKind) -> Axis3 {
    match axis {
        RotaryAxisKind::XAxis => Axis3::X,
        RotaryAxisKind::YAxis => Axis3::Y,
        RotaryAxisKind::ZAxis => Axis3::Z,
    }
}

/// Converts `chip-cam`'s [`ResolvedStockGeometry`] into `chip-stock`'s pure [`StockShapeSpec`],
/// preserving the exact axis-aligned fast path (`Box` / `Cylinder`) when unrotated and passing
/// exact OBB / oriented-cylinder geometry (`OrientedBox` / `OrientedCylinder`) otherwise.
pub fn stock_shape_spec_from_cam(stock: &ResolvedStockGeometry) -> StockShapeSpec {
    match *stock {
        ResolvedStockGeometry::Box {
            aabb_wcs,
            local_half_extents_mm,
            frame_wcs,
        } => {
            if stock.is_axis_aligned() {
                StockShapeSpec::Box { aabb_wcs }
            } else {
                StockShapeSpec::OrientedBox {
                    aabb_wcs,
                    local_half_extents_mm,
                    frame_wcs,
                }
            }
        }
        ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            aabb_wcs,
        } => {
            if stock.is_axis_aligned() {
                StockShapeSpec::Cylinder {
                    axis: axis3_from_stock_axis(axis),
                    center_wcs,
                    radius_mm,
                    min_axial_mm,
                    max_axial_mm,
                    aabb_wcs,
                }
            } else {
                StockShapeSpec::OrientedCylinder {
                    center_wcs,
                    axis_dir_wcs,
                    radius_mm,
                    half_length_mm: 0.5 * (max_axial_mm - min_axial_mm).abs(),
                    aabb_wcs,
                }
            }
        }
    }
}

/// Converts `chip-cam`'s [`ResolvedRotaryConfig`] into `chip-stock`'s pure [`RotaryStockSpec`].
pub const fn rotary_stock_spec_from_cam(rotary: ResolvedRotaryConfig) -> RotaryStockSpec {
    RotaryStockSpec {
        axis: axis3_from_rotary_axis(rotary.axis),
        direction_sign: rotary.direction.sign(),
        axis_letter: rotary.axis_letter,
        center_wcs: rotary.center_wcs,
        stock_u_min: rotary.stock_u_min,
        stock_u_max: rotary.stock_u_max,
        stock_outer_radius_mm: rotary.stock_outer_radius_mm,
        chuck_u_min: rotary.chuck_u_min,
        chuck_u_max: rotary.chuck_u_max,
        chuck_radius_mm: rotary.chuck_radius_mm,
    }
}

/// Collects exact analytic horizontal B-Rep planar faces in Setup WCS together with a face-ID
/// handled mask so tessellated `pick_triangles` on those faces can be skipped cleanly.
///
/// When `upward_only` is `true`, only upward-facing planes (`n_wcs.z > 0.999`, `dir_sign = -1`)
/// are collected (2.5D heightfield). When `false`, both `+Z` and `-Z` horizontal planes
/// (`|n_wcs.z| > 0.999`) are collected with signed Z-ray crossing directions (3D Tri-Dexel).
fn collect_analytic_horiz_faces(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    target_bodies: &[BodyId],
    upward_only: bool,
) -> (Vec<AnalyticHorizFace>, Vec<bool>) {
    let include_body = |bid: BodyId| target_bodies.is_empty() || target_bodies.contains(&bid);
    let mesh_body_ids: HashSet<BodyId> = doc.meshes.iter().map(|m| m.id).collect();
    let mut horiz_faces: Vec<AnalyticHorizFace> = Vec::new();
    let mut handled_horiz_face_ids = vec![false; doc.faces.len()];

    for face in &doc.faces {
        if !include_body(face.body_id) || mesh_body_ids.contains(&face.body_id) {
            continue;
        }
        if let SurfaceKind::Plane { normal, .. } = face.surface {
            let n_wcs = setup.frame.world_to_local_dir(normal.normalize_or_zero());
            let matches_normal = if upward_only {
                n_wcs.z > 0.999
            } else {
                n_wcs.z.abs() > 0.999
            };
            if matches_normal
                && let Some(binding) = doc.bind_face(face.id)
                && let Ok(summary) = extract_selection_features(
                    doc,
                    setup,
                    &[GeometrySelectionItem::PlanarFace { binding }],
                )
            {
                let dir_sign: i8 = if n_wcs.z < 0.0 { 1 } else { -1 };
                for feat in summary.features {
                    if let ExtractedFeature25D::PlanarFace {
                        source_face_id,
                        outer_boundary_wcs,
                        inner_islands_wcs,
                        face_z_wcs,
                        ..
                    } = feat
                        && source_face_id == Some(face.id)
                        && !outer_boundary_wcs.segments.is_empty()
                    {
                        let aabb = outer_boundary_wcs.exact_aabb();
                        if aabb.is_valid() {
                            horiz_faces.push(AnalyticHorizFace {
                                outer: outer_boundary_wcs,
                                inners: inner_islands_wcs,
                                aabb,
                                z_wcs: face_z_wcs,
                                dir_sign,
                            });
                            if (face.id.0 as usize) < handled_horiz_face_ids.len() {
                                handled_horiz_face_ids[face.id.0 as usize] = true;
                            }
                        }
                    }
                }
            }
        }
    }

    (horiz_faces, handled_horiz_face_ids)
}

/// Extracts upward-facing exact analytic horizontal B-Rep faces (`n_wcs.z > 0.999`) and
/// sloped/freeform/mesh target triangles in Setup WCS for [`chip_stock::HeightfieldStock::rasterize_target`].
///
/// Filters both STEP B-Rep faces (`doc.faces`) and imported STL/OBJ/3MF mesh bodies (`doc.meshes`)
/// accurately by `target_bodies` (or includes all bodies when `target_bodies` is empty).
pub fn extract_heightfield_target_from_cad(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    target_bodies: &[BodyId],
) -> (Vec<AnalyticHorizFace>, Vec<TargetTriangle>) {
    let include_body = |bid: BodyId| target_bodies.is_empty() || target_bodies.contains(&bid);
    let mesh_body_ids: HashSet<BodyId> = doc.meshes.iter().map(|m| m.id).collect();
    let (horiz_faces, handled_horiz_face_ids) =
        collect_analytic_horiz_faces(doc, setup, target_bodies, true);

    let mut triangles: Vec<TargetTriangle> = Vec::new();

    // 1. Sloped / conical / toroidal / freeform STEP B-Rep triangles (strictly filtered by body_id;
    //    skip mesh sentinel FaceIds AND segmented mesh body faces since `doc.meshes` are iterated below)
    for tri in &doc.render_mesh.pick_triangles {
        if is_mesh_face_sentinel(tri.face_id) {
            continue;
        }
        let fid_idx = tri.face_id.0 as usize;
        if fid_idx < handled_horiz_face_ids.len() && handled_horiz_face_ids[fid_idx] {
            continue;
        }
        let Some(face) = doc.face(tri.face_id) else {
            continue;
        };
        if !include_body(face.body_id) || mesh_body_ids.contains(&face.body_id) {
            continue;
        }
        let v0 = setup.frame.world_to_local_point(tri.v0_mm);
        let v1 = setup.frame.world_to_local_point(tri.v1_mm);
        let v2 = setup.frame.world_to_local_point(tri.v2_mm);
        let analytic_plane = if let SurfaceKind::Plane { origin_mm, normal } = face.surface {
            let o_wcs = setup.frame.world_to_local_point(origin_mm);
            let n_wcs = setup.frame.world_to_local_dir(normal.normalize_or_zero());
            (n_wcs.z.abs() > 1e-4).then_some((o_wcs, n_wcs))
        } else {
            None
        };
        triangles.push(TargetTriangle {
            v: [v0, v1, v2],
            analytic_plane,
        });
    }

    // 2. Imported triangle mesh bodies (`STL`/`OBJ`/`3MF`), filtered accurately by `mesh.id`
    for mesh in &doc.meshes {
        if !include_body(mesh.id) {
            continue;
        }
        for tri in &mesh.triangles {
            let [i0, i1, i2] = tri.indices;
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                mesh.vertices_mm.get(i0 as usize),
                mesh.vertices_mm.get(i1 as usize),
                mesh.vertices_mm.get(i2 as usize),
            ) else {
                continue;
            };
            triangles.push(TargetTriangle {
                v: [
                    setup.frame.world_to_local_point(p0),
                    setup.frame.world_to_local_point(p1),
                    setup.frame.world_to_local_point(p2),
                ],
                analytic_plane: None,
            });
        }
    }

    (horiz_faces, triangles)
}

/// Voxelizes the targeted 3D CAD solid(s) from `doc` (both STEP B-Rep solids AND imported
/// STL/OBJ/3MF mesh bodies in `doc.meshes`, accurately filtered by `target_bodies`) onto a
/// [`TriDexelStock`] lattice matching `template`.
///
/// Returns `None` if no targeted 3D geometry exists in `doc`.
pub fn extract_tridexel_target_from_cad(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    target_bodies: &[BodyId],
    template: &TriDexelStock,
) -> Option<TriDexelStock> {
    if !doc.has_3d_geometry() {
        return None;
    }
    let include_body = |bid: BodyId| target_bodies.is_empty() || target_bodies.contains(&bid);
    let mesh_body_ids: HashSet<BodyId> = doc.meshes.iter().map(|m| m.id).collect();

    // 1. Collect horizontal B-Rep planar faces (`±Z`) analytically for exact Z-ray hole/island cuts
    let (horiz_faces, handled_horiz_face_ids) =
        collect_analytic_horiz_faces(doc, setup, target_bodies, false);

    let mut tris_wcs_all: Vec<[DVec3; 3]> = Vec::new();
    let mut tris_wcs_z: Vec<[DVec3; 3]> = Vec::new();

    // 2. STEP B-Rep `pick_triangles` (skip mesh sentinel IDs AND segmented mesh body faces so
    //    `doc.meshes` are never double-counted below)
    for tri in &doc.render_mesh.pick_triangles {
        if is_mesh_face_sentinel(tri.face_id) {
            continue;
        }
        let Some(face) = doc.face(tri.face_id) else {
            continue;
        };
        if !include_body(face.body_id) || mesh_body_ids.contains(&face.body_id) {
            continue;
        }
        let v0 = setup.frame.world_to_local_point(tri.v0_mm);
        let v1 = setup.frame.world_to_local_point(tri.v1_mm);
        let v2 = setup.frame.world_to_local_point(tri.v2_mm);
        if (v1 - v0).cross(v2 - v0).length_squared() > 1e-14 {
            tris_wcs_all.push([v0, v1, v2]);
            let fid_idx = tri.face_id.0 as usize;
            let handled_z =
                fid_idx < handled_horiz_face_ids.len() && handled_horiz_face_ids[fid_idx];
            if !handled_z {
                tris_wcs_z.push([v0, v1, v2]);
            }
        }
    }

    // 3. Imported triangle mesh bodies (`STL`/`OBJ`/`3MF`) filtered accurately by `mesh.id`!
    for mesh in &doc.meshes {
        if !include_body(mesh.id) {
            continue;
        }
        for tri in &mesh.triangles {
            let [i0, i1, i2] = tri.indices;
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                mesh.vertices_mm.get(i0 as usize),
                mesh.vertices_mm.get(i1 as usize),
                mesh.vertices_mm.get(i2 as usize),
            ) else {
                continue;
            };
            let v0 = setup.frame.world_to_local_point(p0);
            let v1 = setup.frame.world_to_local_point(p1);
            let v2 = setup.frame.world_to_local_point(p2);
            if (v1 - v0).cross(v2 - v0).length_squared() > 1e-14 {
                tris_wcs_all.push([v0, v1, v2]);
                tris_wcs_z.push([v0, v1, v2]);
            }
        }
    }

    if tris_wcs_all.is_empty() && horiz_faces.is_empty() {
        return None;
    }

    Some(TriDexelStock::from_target_geometry(
        &tris_wcs_all,
        &tris_wcs_z,
        &horiz_faces,
        template,
    ))
}

/// Builds a WCS-space [`TriMesh3D`] target solid for GPU BVH and cylindrical target rasterization,
/// accurately filtering both `doc.meshes` and B-Rep `doc.faces` by `target_bodies`.
pub fn extract_target_trimesh_from_cad(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    target_bodies: &[BodyId],
) -> Option<TriMesh3D> {
    if !doc.has_3d_geometry() {
        return None;
    }
    let mesh = doc.build_wcs_tri_mesh(target_bodies, &setup.frame);
    (!mesh.is_empty()).then_some(mesh)
}

struct TargetPartEntry {
    part_name: String,
    aabb_wcs: Aabb3,
    triangles: Vec<[DVec3; 3]>,
}

/// Spatial target-part lookup attributing a WCS gouge location to the offending part or STEP body
/// display name across `Heightmap`, `TriDexel`, and `Cylindrical` verifiers.
///
/// Built lazily only when a `TargetModelGouge` diagnostic actually triggers (zero overhead on
/// clean gouge-free simulations).
pub(crate) struct TargetPartLocator {
    parts: Vec<TargetPartEntry>,
}

impl TargetPartLocator {
    pub(crate) fn from_cad(
        doc: &CadDocument,
        setup: &ResolvedSetup,
        target_bodies: &[BodyId],
    ) -> Self {
        let include_body = |bid: BodyId| target_bodies.is_empty() || target_bodies.contains(&bid);
        let mesh_body_ids: HashSet<BodyId> = doc.meshes.iter().map(|m| m.id).collect();
        let mut by_body: BTreeMap<BodyId, TargetPartEntry> = BTreeMap::new();

        for body in &doc.bodies {
            if !include_body(body.id) || mesh_body_ids.contains(&body.id) {
                continue;
            }
            let part_name = doc
                .body_display_name(body.id)
                .map(str::to_string)
                .unwrap_or_else(|| body.name.clone());
            by_body.insert(
                body.id,
                TargetPartEntry {
                    part_name,
                    aabb_wcs: Aabb3::EMPTY,
                    triangles: Vec::new(),
                },
            );
        }

        for tri in &doc.render_mesh.pick_triangles {
            if is_mesh_face_sentinel(tri.face_id) {
                continue;
            }
            let Some(face) = doc.face(tri.face_id) else {
                continue;
            };
            let Some(entry) = by_body.get_mut(&face.body_id) else {
                continue;
            };
            let v0 = setup.frame.world_to_local_point(tri.v0_mm);
            let v1 = setup.frame.world_to_local_point(tri.v1_mm);
            let v2 = setup.frame.world_to_local_point(tri.v2_mm);
            entry.aabb_wcs.extend_point(v0);
            entry.aabb_wcs.extend_point(v1);
            entry.aabb_wcs.extend_point(v2);
            entry.triangles.push([v0, v1, v2]);
        }

        let mut parts: Vec<TargetPartEntry> = by_body
            .into_values()
            .filter(|e| !e.triangles.is_empty() && e.aabb_wcs.is_valid())
            .collect();

        for mesh in &doc.meshes {
            if !include_body(mesh.id) {
                continue;
            }
            let part_name = doc
                .body_display_name(mesh.id)
                .map(str::to_string)
                .unwrap_or_else(|| mesh.name.clone());
            let mut aabb_wcs = Aabb3::EMPTY;
            let mut triangles = Vec::with_capacity(mesh.triangles.len());
            for tri in &mesh.triangles {
                let [i0, i1, i2] = tri.indices;
                let (Some(&p0), Some(&p1), Some(&p2)) = (
                    mesh.vertices_mm.get(i0 as usize),
                    mesh.vertices_mm.get(i1 as usize),
                    mesh.vertices_mm.get(i2 as usize),
                ) else {
                    continue;
                };
                let v0 = setup.frame.world_to_local_point(p0);
                let v1 = setup.frame.world_to_local_point(p1);
                let v2 = setup.frame.world_to_local_point(p2);
                aabb_wcs.extend_point(v0);
                aabb_wcs.extend_point(v1);
                aabb_wcs.extend_point(v2);
                triangles.push([v0, v1, v2]);
            }
            if !triangles.is_empty() && aabb_wcs.is_valid() {
                parts.push(TargetPartEntry {
                    part_name,
                    aabb_wcs,
                    triangles,
                });
            }
        }

        Self { parts }
    }

    /// Returns the display name of the target part closest to `point_wcs`.
    pub(crate) fn locate_part_at_wcs(&self, point_wcs: DVec3) -> Option<String> {
        if self.parts.is_empty() {
            return None;
        }
        if self.parts.len() == 1 {
            return Some(self.parts[0].part_name.clone());
        }

        let mut best_dist_sq = f64::INFINITY;
        let mut best_idx: Option<usize> = None;

        for (idx, part) in self.parts.iter().enumerate() {
            let box_d2 = point_aabb_dist_sq(point_wcs, &part.aabb_wcs);
            if box_d2 > best_dist_sq {
                continue;
            }
            for &[a, b, c] in &part.triangles {
                let d2 = point_triangle_dist_sq(point_wcs, a, b, c);
                if d2 < best_dist_sq {
                    best_dist_sq = d2;
                    best_idx = Some(idx);
                    if best_dist_sq <= 1e-12 {
                        return Some(part.part_name.clone());
                    }
                }
            }
        }

        best_idx.map(|i| self.parts[i].part_name.clone())
    }
}

#[inline]
fn point_aabb_dist_sq(p: DVec3, aabb: &Aabb3) -> f64 {
    let dx = if p.x < aabb.min.x {
        aabb.min.x - p.x
    } else if p.x > aabb.max.x {
        p.x - aabb.max.x
    } else {
        0.0
    };
    let dy = if p.y < aabb.min.y {
        aabb.min.y - p.y
    } else if p.y > aabb.max.y {
        p.y - aabb.max.y
    } else {
        0.0
    };
    let dz = if p.z < aabb.min.z {
        aabb.min.z - p.z
    } else if p.z > aabb.max.z {
        p.z - aabb.max.z
    } else {
        0.0
    };
    dx * dx + dy * dy + dz * dz
}

/// Exact squared Euclidean distance from point `p` to 3D triangle `(a, b, c)` (Ericson, RTCD §5.1.5).
#[inline]
fn point_triangle_dist_sq(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> f64 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length_squared();
    }

    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length_squared();
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (p - (a + ab * v)).length_squared();
    }

    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length_squared();
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (p - (a + ac * w)).length_squared();
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (p - (b + (c - b) * w)).length_squared();
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    (p - (a + ab * v + ac * w)).length_squared()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{
        BodyId, CadDocument, MESH_FACE_SENTINEL, MeshDiagnostics, MeshFormat, MeshTriangle,
        MeshUnitKind, TriangleMeshBody, build_render_mesh_for_triangle_mesh,
    };
    use chip_cam::{ResolvedSetup, ResolvedStockGeometry};
    use chip_math::{Aabb3, DVec3, RigidFrame3};
    use chip_stock::{HeightfieldStock, SimResolution, TriDexelStock};

    use super::*;

    fn make_box_mesh_body(id: BodyId, name: &str, min: DVec3, max: DVec3) -> TriangleMeshBody {
        let vertices_mm = vec![
            DVec3::new(min.x, min.y, min.z), // 0
            DVec3::new(max.x, min.y, min.z), // 1
            DVec3::new(max.x, max.y, min.z), // 2
            DVec3::new(min.x, max.y, min.z), // 3
            DVec3::new(min.x, min.y, max.z), // 4
            DVec3::new(max.x, min.y, max.z), // 5
            DVec3::new(max.x, max.y, max.z), // 6
            DVec3::new(min.x, max.y, max.z), // 7
        ];
        // Outward-facing CCW triangles for all 6 faces
        let raw_tris: [[u32; 3]; 12] = [
            // Bottom (-Z)
            [0, 2, 1],
            [0, 3, 2],
            // Top (+Z)
            [4, 5, 6],
            [4, 6, 7],
            // Front (-Y)
            [0, 1, 5],
            [0, 5, 4],
            // Back (+Y)
            [3, 7, 6],
            [3, 6, 2],
            // Left (-X)
            [0, 4, 7],
            [0, 7, 3],
            // Right (+X)
            [1, 2, 6],
            [1, 6, 5],
        ];
        let triangles = raw_tris
            .into_iter()
            .map(|indices| {
                let v0 = vertices_mm[indices[0] as usize];
                let v1 = vertices_mm[indices[1] as usize];
                let v2 = vertices_mm[indices[2] as usize];
                MeshTriangle {
                    indices,
                    normal: (v1 - v0).cross(v2 - v0).normalize_or_zero(),
                    aabb: Aabb3::from_points([v0, v1, v2]),
                }
            })
            .collect();
        let size = max - min;
        TriangleMeshBody {
            id,
            name: name.to_string(),
            format: MeshFormat::ThreeMf,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm,
            triangles,
            aabb_mm: Aabb3::new(min, max),
            diagnostics: MeshDiagnostics {
                raw_triangle_count: 12,
                valid_triangle_count: 12,
                degenerate_triangles_removed: 0,
                welded_vertex_count: 8,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: size.x * size.y * size.z,
            },
        }
    }

    #[test]
    fn multibody_stl_mesh_target_bodies_filter_isolates_selected_mesh_across_tridexel_and_heightfield()
     {
        // Two disjoint 20 × 20 × 10 mm STL/OBJ mesh bodies inside the same CadDocument:
        // - Body 0 (`mesh_left`):  X ∈ [0, 20],  Y ∈ [0, 20], Z ∈ [-10, 0] -> vol = 4,000 mm³
        // - Body 1 (`mesh_right`): X ∈ [30, 50], Y ∈ [0, 20], Z ∈ [-10, 0] -> vol = 4,000 mm³
        let mesh_left = make_box_mesh_body(
            BodyId(0),
            "Left Part",
            DVec3::new(0.0, 0.0, -10.0),
            DVec3::new(20.0, 20.0, 0.0),
        );
        let mesh_right = make_box_mesh_body(
            BodyId(1),
            "Right Part",
            DVec3::new(30.0, 0.0, -10.0),
            DVec3::new(50.0, 20.0, 0.0),
        );

        // Populate BOTH `doc.meshes` AND `doc.render_mesh.pick_triangles` with `MESH_FACE_SENTINEL`
        // (matching how real multi-body STL/OBJ/3MF documents populate the render mesh!).
        let mut render_mesh =
            build_render_mesh_for_triangle_mesh(&mesh_left, 35.0, MESH_FACE_SENTINEL);
        let rm_right = build_render_mesh_for_triangle_mesh(&mesh_right, 35.0, MESH_FACE_SENTINEL);
        let v_off = render_mesh.vertices.len() as u32;
        render_mesh.vertices.extend(rm_right.vertices);
        render_mesh
            .indices
            .extend(rm_right.indices.into_iter().map(|idx| idx + v_off));
        render_mesh.pick_triangles.extend(rm_right.pick_triangles);

        let full_aabb = Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(50.0, 20.0, 0.0));
        let mut doc = CadDocument::empty();
        doc.source_name = "two_meshes.3mf".to_string();
        doc.meshes = vec![mesh_left, mesh_right];
        doc.aabb_mm = full_aabb;
        doc.render_mesh = render_mesh;

        let setup = ResolvedSetup {
            frame: RigidFrame3::IDENTITY,
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: full_aabb,
            stock: ResolvedStockGeometry::axis_aligned_box(full_aabb),
            rotary: None,
            clearance_z_wcs: 15.0,
            retract_z_wcs: 5.0,
            fixture_plate_wcs_shift_xy_mm: chip_math::DVec2::ZERO,
            probed_pin_datum: None,
        };

        let stock_spec = stock_shape_spec_from_cam(&setup.stock);
        let td_template =
            TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();

        // 1. Empty `target_bodies`: BOTH bodies included (~8,000 mm³)
        let td_all = extract_tridexel_target_from_cad(&doc, &setup, &[], &td_template).unwrap();
        assert!(
            (td_all.compute_volume_mm3() - 8_000.0).abs() < 120.0,
            "all meshes vol expected ~8000, got {:.1}",
            td_all.compute_volume_mm3()
        );
        assert!(td_all.sample_top_z(10.0, 10.0).is_some());
        assert!(td_all.sample_top_z(40.0, 10.0).is_some());

        // 2. Filter to ONLY BodyId(1) (`mesh_right`): ONLY right body included (~4,000 mm³)!
        //    Previously `from_target_cad` leaked BodyId(0) through `MESH_FACE_SENTINEL` pick_triangles!
        let td_right =
            extract_tridexel_target_from_cad(&doc, &setup, &[BodyId(1)], &td_template).unwrap();
        assert!(
            (td_right.compute_volume_mm3() - 4_000.0).abs() < 80.0,
            "filtered right mesh vol expected ~4000, got {:.1}",
            td_right.compute_volume_mm3()
        );
        assert!(
            td_right.sample_top_z(10.0, 10.0).is_none(),
            "excluded BodyId(0) must NOT appear in filtered TriDexel target"
        );
        assert!(
            td_right.sample_top_z(40.0, 10.0).is_some(),
            "selected BodyId(1) must appear in filtered TriDexel target"
        );

        // 3. Heightfield target adapter filters `doc.meshes` identically!
        let mut hf =
            HeightfieldStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
        let (hf_horiz, hf_tris) = extract_heightfield_target_from_cad(&doc, &setup, &[BodyId(0)]);
        hf.rasterize_target(&hf_horiz, &hf_tris);
        let i_left = ((10.0 - hf.origin_wcs.x) / hf.dx_mm).floor() as usize;
        let i_right = ((40.0 - hf.origin_wcs.x) / hf.dx_mm).floor() as usize;
        let j_mid = ((10.0 - hf.origin_wcs.y) / hf.dy_mm).floor() as usize;
        assert!(
            hf.z_target[j_mid * hf.nx + i_left].is_finite(),
            "selected BodyId(0) must be rasterized into Heightfield z_target"
        );
        assert!(
            !hf.z_target[j_mid * hf.nx + i_right].is_finite(),
            "excluded BodyId(1) must NOT be rasterized into Heightfield z_target"
        );

        // 4. TriMesh3D target adapter filters `doc.meshes` identically!
        let cyl_mesh = extract_target_trimesh_from_cad(&doc, &setup, &[BodyId(1)]).unwrap();
        assert_eq!(cyl_mesh.len(), 12);
    }

    #[test]
    fn segmented_stl_mesh_with_extracted_faces_skips_analytic_circle_fit_and_avoids_double_counting()
     {
        use chip_cad::{MeshImportOptions, load_mesh_cad_document};

        // Build a watertight binary STL of a 20 × 20 × 10 mm prism (12 triangles) and load it
        // with feature extraction enabled (`extract_features = true`) so `doc.faces` contains real
        // `FaceId(0..N)` planar patches alongside `doc.meshes[0]`.
        let box_body = make_box_mesh_body(
            BodyId(0),
            "Segmented Box",
            DVec3::new(0.0, 0.0, -10.0),
            DVec3::new(20.0, 20.0, 0.0),
        );
        let mut stl_bytes = vec![0u8; 80];
        stl_bytes.extend_from_slice(&(box_body.triangles.len() as u32).to_le_bytes());
        for tri in &box_body.triangles {
            for c in [tri.normal.x, tri.normal.y, tri.normal.z] {
                stl_bytes.extend_from_slice(&(c as f32).to_le_bytes());
            }
            for idx in tri.indices {
                let v = box_body.vertices_mm[idx as usize];
                for c in [v.x, v.y, v.z] {
                    stl_bytes.extend_from_slice(&(c as f32).to_le_bytes());
                }
            }
            stl_bytes.extend_from_slice(&0u16.to_le_bytes());
        }

        let doc = load_mesh_cad_document(
            "segmented_box.stl",
            &stl_bytes,
            &MeshImportOptions {
                extract_features: true,
                ..MeshImportOptions::default()
            },
        )
        .expect("segmented STL import succeeds");
        assert_eq!(doc.meshes.len(), 1);
        assert!(
            !doc.faces.is_empty(),
            "segmented STL must populate doc.faces"
        );

        let aabb = doc.aabb_mm;
        let setup = ResolvedSetup {
            frame: RigidFrame3::IDENTITY,
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: aabb,
            stock: ResolvedStockGeometry::axis_aligned_box(aabb),
            rotary: None,
            clearance_z_wcs: 15.0,
            retract_z_wcs: 5.0,
            fixture_plate_wcs_shift_xy_mm: chip_math::DVec2::ZERO,
            probed_pin_datum: None,
        };

        // Heightfield adapter must NOT promote segmented STL faces into analytic circle-fitted
        // `horiz_faces`, and must emit exactly the 12 triangles from `doc.meshes[0]` (zero
        // double-counting against `pick_triangles`).
        let (hf_horiz, hf_tris) = extract_heightfield_target_from_cad(&doc, &setup, &[]);
        assert!(
            hf_horiz.is_empty(),
            "segmented STL faces must not become analytic B-Rep horiz_faces"
        );
        assert_eq!(
            hf_tris.len(),
            doc.meshes[0].triangles.len(),
            "segmented STL triangles must be emitted once, not double-counted"
        );

        // TriDexel adapter must produce the exact ~4,000 mm³ solid without double-counting parity
        // cancellation from duplicate triangles.
        let stock_spec = stock_shape_spec_from_cam(&setup.stock);
        let td_template =
            TriDexelStock::from_stock_spec(&stock_spec, SimResolution::Standard).unwrap();
        let td = extract_tridexel_target_from_cad(&doc, &setup, &[], &td_template).unwrap();
        assert!(
            (td.compute_volume_mm3() - 4_000.0).abs() < 120.0,
            "segmented STL TriDexel target vol expected ~4000, got {:.1}",
            td.compute_volume_mm3()
        );
    }
}
