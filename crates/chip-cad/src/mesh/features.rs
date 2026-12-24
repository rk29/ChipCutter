//! 5-stage pure-Rust 2.5D feature segmentation pipeline for imported triangle meshes.
//!
//! Converts a canonical `f64` millimeter [`TriangleMeshBody`] into selectable planar faces,
//! internal cylindrical holes, external cylindrical bosses/fillets, freeform clusters, shared
//! topological `BRepEdge`s / `BRepLoop`s, `GeometricSignature`s, and per-face `RenderMesh`
//! geometry without any external dependencies.

use std::collections::{HashMap, VecDeque};

use chip_math::{Aabb3, DVec3};

use crate::{
    mesh::TriangleMeshBody,
    model::{BRepEdge, BRepFace, BRepLoop, FaceId, RenderMesh, SurfaceKind},
};

use super::{
    cylinder_fit::{
        CARDINAL_SNAP_DEG, SMOOTH_MAX_DEG, detect_cylindrical_patches, snap_cardinal_direction,
    },
    loops::build_mesh_topology_and_render_mesh,
};

/// Strict coplanar patch normal tolerance (`1.5°`).
const COPLANAR_MAX_ANGLE_DEG: f64 = 1.5;
/// Strict coplanar patch plane distance tolerance (`0.02 mm`).
const COPLANAR_MAX_PLANE_DIST_MM: f64 = 0.02;
/// Minimum planar patch area (`0.25 mm²`) for smooth-blended flat faces.
const MIN_PLANAR_AREA_MM2: f64 = 0.25;
/// Sharp crease angle threshold (`20°`) separating prismatic flat faces from smooth freeform blends.
const HARD_CREASE_DEG: f64 = 20.0;

/// Stage-1 manifold half-edge adjacency and per-triangle geometric cache.
pub(crate) struct MeshAdjacency {
    /// For each triangle `ti` and local edge `0..3` (`(v0,v1)`, `(v1,v2)`, `(v2,v0)`), the unique
    /// manifold opposite triangle index (`None` on open or non-manifold edges).
    pub tri_neighbors: Vec<[Option<usize>; 3]>,
    pub tri_areas: Vec<f64>,
    pub tri_centroids: Vec<DVec3>,
}

/// Stage-2 atomic coplanar triangle patch.
#[derive(Debug, Clone)]
pub(crate) struct CoplanarPatch {
    pub triangles: Vec<usize>,
    pub area: f64,
    pub normal: DVec3,
    pub origin: DVec3,
    pub aabb: Aabb3,
}

/// Stage-4 finalized face specification prior to Stage-5 loop/edge construction.
#[derive(Debug, Clone)]
pub(crate) struct FinalizedFaceSpec {
    pub surface: SurfaceKind,
    pub triangles: Vec<usize>,
    pub area_mm2: f64,
    pub centroid_mm: DVec3,
    pub aabb_mm: Aabb3,
    pub min_tri_idx: usize,
}

/// Extracted canonical B-Rep topology and per-face pick geometry for a segmented triangle mesh.
#[derive(Debug, Clone)]
pub struct ExtractedMeshFeatures {
    pub faces: Vec<BRepFace>,
    pub loops: Vec<BRepLoop>,
    pub edges: Vec<BRepEdge>,
    pub render_mesh: RenderMesh,
}

/// Runs the full 5-stage 2.5D feature extraction pipeline on `mesh`.
pub fn extract_mesh_features(mesh: &TriangleMeshBody) -> Option<ExtractedMeshFeatures> {
    if mesh.triangles.is_empty() || mesh.vertices_mm.is_empty() {
        return None;
    }

    // Stage 1: Manifold half-edge adjacency & triangle areas/centroids
    let adj = build_manifold_adjacency(mesh);

    // Stage 2: Strict coplanar patch growing (`1.5°`, `0.02 mm`)
    let (patches, tri_patch) = grow_coplanar_patches(mesh, &adj);
    if patches.is_empty() {
        return None;
    }

    // Stage 3: Cylindrical hole & boss detection (BEFORE finalizing planar faces)
    let cylinders = detect_cylindrical_patches(mesh, &adj, &patches, &tri_patch);

    // Stage 4: Planar & freeform face finalization with deterministic topological ordering
    let (face_specs, tri_face) = finalize_faces(mesh, &adj, &patches, &tri_patch, &cylinders);
    if face_specs.is_empty() {
        return None;
    }

    // Stage 5: Shared BRepEdges, directed BRepLoops, GeometricSignatures, & per-face RenderMesh
    let built = build_mesh_topology_and_render_mesh(mesh, &adj, &face_specs, &tri_face);

    Some(ExtractedMeshFeatures {
        faces: built.faces,
        loops: built.loops,
        edges: built.edges,
        render_mesh: built.render_mesh,
    })
}

/// Stage 1: Builds deterministic manifold half-edge adjacency across already-welded mesh triangles.
fn build_manifold_adjacency(mesh: &TriangleMeshBody) -> MeshAdjacency {
    let n_tris = mesh.triangles.len();
    let mut tri_areas = Vec::with_capacity(n_tris);
    let mut tri_centroids = Vec::with_capacity(n_tris);

    // Track undirected edge incidence `(min(u,v), max(u,v)) -> up to 2 directed uses`.
    #[derive(Clone, Copy)]
    enum EdgeSlot {
        One(usize, u8, bool),
        Two(usize, u8, usize, u8),
        NonManifold,
    }

    let mut undir_map: HashMap<(u32, u32), EdgeSlot> = HashMap::with_capacity(n_tris * 2);

    for (ti, tri) in mesh.triangles.iter().enumerate() {
        let [i0, i1, i2] = tri.indices;
        let v0 = mesh.vertices_mm[i0 as usize];
        let v1 = mesh.vertices_mm[i1 as usize];
        let v2 = mesh.vertices_mm[i2 as usize];
        let area = 0.5 * (v1 - v0).cross(v2 - v0).length();
        tri_areas.push(area);
        tri_centroids.push((v0 + v1 + v2) / 3.0);

        for (e_idx, (a, b)) in [(i0, i1), (i1, i2), (i2, i0)].into_iter().enumerate() {
            let (key, fwd) = if a < b {
                ((a, b), true)
            } else {
                ((b, a), false)
            };
            let e_u8 = e_idx as u8;
            undir_map
                .entry(key)
                .and_modify(|slot| {
                    *slot = match *slot {
                        EdgeSlot::One(t0, e0, f0) => {
                            if f0 != fwd {
                                EdgeSlot::Two(t0, e0, ti, e_u8)
                            } else {
                                EdgeSlot::NonManifold
                            }
                        }
                        EdgeSlot::Two(..) | EdgeSlot::NonManifold => EdgeSlot::NonManifold,
                    };
                })
                .or_insert(EdgeSlot::One(ti, e_u8, fwd));
        }
    }

    let mut tri_neighbors = vec![[None; 3]; n_tris];
    for slot in undir_map.values() {
        if let EdgeSlot::Two(t0, e0, t1, e1) = *slot {
            tri_neighbors[t0][e0 as usize] = Some(t1);
            tri_neighbors[t1][e1 as usize] = Some(t0);
        }
    }

    MeshAdjacency {
        tri_neighbors,
        tri_areas,
        tri_centroids,
    }
}

/// Stage 2: Region-grows strict coplanar patches (`1.5°` normal deviation, `0.02 mm` plane distance),
/// seeding from largest-area triangles first so major planar faces establish exact normals cleanly.
fn grow_coplanar_patches(
    mesh: &TriangleMeshBody,
    adj: &MeshAdjacency,
) -> (Vec<CoplanarPatch>, Vec<usize>) {
    let n_tris = mesh.triangles.len();
    let cos_coplanar = COPLANAR_MAX_ANGLE_DEG.to_radians().cos();

    let mut seed_order: Vec<usize> = (0..n_tris).collect();
    seed_order.sort_by(|&a, &b| {
        adj.tri_areas[b]
            .total_cmp(&adj.tri_areas[a])
            .then_with(|| a.cmp(&b))
    });

    let mut tri_patch = vec![usize::MAX; n_tris];
    let mut patches: Vec<CoplanarPatch> = Vec::new();
    let mut queue: VecDeque<usize> = VecDeque::new();

    for seed in seed_order {
        if tri_patch[seed] != usize::MAX {
            continue;
        }
        let pid = patches.len();
        tri_patch[seed] = pid;
        queue.clear();
        queue.push_back(seed);

        let seed_area = adj.tri_areas[seed].max(1e-12);
        let mut weighted_normal = mesh.triangles[seed].normal * seed_area;
        let mut weighted_origin = adj.tri_centroids[seed] * seed_area;
        let mut area_sum = seed_area;
        let mut aabb = mesh.triangles[seed].aabb;
        let mut tris = vec![seed];

        while let Some(cur) = queue.pop_front() {
            let cur_n = mesh.triangles[cur].normal;
            let patch_n = weighted_normal.normalize_or_zero();
            let patch_o = weighted_origin / area_sum;

            for nbr_opt in adj.tri_neighbors[cur] {
                let Some(nbr) = nbr_opt else {
                    continue;
                };
                if tri_patch[nbr] != usize::MAX {
                    continue;
                }
                let nbr_n = mesh.triangles[nbr].normal;
                if cur_n.dot(nbr_n) < cos_coplanar || patch_n.dot(nbr_n) < cos_coplanar {
                    continue;
                }
                let [i0, i1, i2] = mesh.triangles[nbr].indices;
                let within_plane = [i0, i1, i2].into_iter().all(|vi| {
                    let v = mesh.vertices_mm[vi as usize];
                    (v - patch_o).dot(patch_n).abs() <= COPLANAR_MAX_PLANE_DIST_MM
                });
                if !within_plane {
                    continue;
                }

                tri_patch[nbr] = pid;
                queue.push_back(nbr);
                let a = adj.tri_areas[nbr].max(1e-12);
                weighted_normal += nbr_n * a;
                weighted_origin += adj.tri_centroids[nbr] * a;
                area_sum += a;
                aabb = aabb.union(&mesh.triangles[nbr].aabb);
                tris.push(nbr);
            }
        }

        tris.sort_unstable();
        let exact_area: f64 = tris.iter().map(|&ti| adj.tri_areas[ti]).sum();
        let normal = weighted_normal.normalize_or_zero();
        let origin = weighted_origin / area_sum;
        patches.push(CoplanarPatch {
            triangles: tris,
            area: exact_area,
            normal: if normal.length_squared() > 0.5 {
                normal
            } else {
                mesh.triangles[seed].normal
            },
            origin,
            aabb,
        });
    }

    (patches, tri_patch)
}

/// Stage 4: Finalizes cylinders, planar faces, and grouped freeform `OtherNurbs` faces with
/// deterministic topological ordering.
fn finalize_faces(
    mesh: &TriangleMeshBody,
    adj: &MeshAdjacency,
    patches: &[CoplanarPatch],
    tri_patch: &[usize],
    cylinders: &[super::cylinder_fit::FittedCylinder],
) -> (Vec<FinalizedFaceSpec>, Vec<FaceId>) {
    let mut patch_is_cyl = vec![false; patches.len()];
    let mut specs: Vec<FinalizedFaceSpec> = Vec::new();

    // 1. Emit detected cylindrical faces
    for cyl in cylinders {
        let mut tris = Vec::new();
        let mut area_mm2 = 0.0_f64;
        let mut weighted_c = DVec3::ZERO;
        let mut aabb_mm = Aabb3::EMPTY;
        for &pi in &cyl.patch_indices {
            patch_is_cyl[pi] = true;
            for &ti in &patches[pi].triangles {
                tris.push(ti);
                let a = adj.tri_areas[ti];
                area_mm2 += a;
                weighted_c += adj.tri_centroids[ti] * a;
                aabb_mm = aabb_mm.union(&mesh.triangles[ti].aabb);
            }
        }
        tris.sort_unstable();
        let min_tri_idx = tris.first().copied().unwrap_or(0);
        let centroid_mm = if area_mm2 > 1e-12 {
            weighted_c / area_mm2
        } else {
            aabb_mm.center()
        };
        specs.push(FinalizedFaceSpec {
            surface: SurfaceKind::Cylinder {
                axis_origin_mm: cyl.axis_origin_mm,
                axis_dir: cyl.axis_dir,
                radius_mm: cyl.radius_mm,
                is_internal: cyl.is_internal,
            },
            triangles: tris,
            area_mm2,
            centroid_mm,
            aabb_mm,
            min_tri_idx,
        });
    }

    // 2. Partition remaining coplanar patches into true planar faces vs smooth organic patches.
    let hard_cos = HARD_CREASE_DEG.to_radians().cos();
    let mut patch_is_plane = vec![false; patches.len()];
    let mut freeform_patches: Vec<usize> = Vec::new();

    for (pi, patch) in patches.iter().enumerate() {
        if patch_is_cyl[pi] {
            continue;
        }
        let (hard_len, total_len) =
            measure_patch_hard_boundary(mesh, adj, patch, pi, tri_patch, &patch_is_cyl, hard_cos);
        let hard_frac = if total_len > 1e-9 {
            hard_len / total_len
        } else {
            1.0
        };

        let is_plane =
            (patch.area >= MIN_PLANAR_AREA_MM2 && hard_frac >= 0.50) || hard_frac >= 0.85;

        if is_plane {
            patch_is_plane[pi] = true;
            let snapped_n = snap_cardinal_direction(patch.normal, CARDINAL_SNAP_DEG);
            let min_tri_idx = patch.triangles.first().copied().unwrap_or(0);
            specs.push(FinalizedFaceSpec {
                surface: SurfaceKind::Plane {
                    origin_mm: patch.origin,
                    normal: snapped_n,
                },
                triangles: patch.triangles.clone(),
                area_mm2: patch.area,
                centroid_mm: patch.origin,
                aabb_mm: patch.aabb,
                min_tri_idx,
            });
        } else {
            freeform_patches.push(pi);
        }
    }

    // 3. Group connected leftover organic/curved patches across smooth manifold edges into
    //    `SurfaceKind::OtherNurbs` faces so sculpted domes & waves remain compact and smooth.
    if !freeform_patches.is_empty() {
        let freeform_cos = SMOOTH_MAX_DEG.to_radians().cos();
        let mut is_freeform = vec![false; patches.len()];
        for &pi in &freeform_patches {
            is_freeform[pi] = true;
        }
        let mut ff_adj: HashMap<usize, Vec<usize>> = HashMap::new();
        for &pi in &freeform_patches {
            for &ti in &patches[pi].triangles {
                for nbr_opt in adj.tri_neighbors[ti] {
                    let Some(nti) = nbr_opt else {
                        continue;
                    };
                    let npi = tri_patch[nti];
                    if npi != pi
                        && is_freeform[npi]
                        && patches[pi].normal.dot(patches[npi].normal) >= freeform_cos
                    {
                        ff_adj.entry(pi).or_default().push(npi);
                    }
                }
            }
        }
        for nbrs in ff_adj.values_mut() {
            nbrs.sort_unstable();
            nbrs.dedup();
        }

        let mut visited = vec![false; patches.len()];
        for &seed in &freeform_patches {
            if visited[seed] {
                continue;
            }
            visited[seed] = true;
            let mut queue = VecDeque::new();
            queue.push_back(seed);
            let mut tris = Vec::new();
            let mut area_mm2 = 0.0_f64;
            let mut weighted_c = DVec3::ZERO;
            let mut aabb_mm = Aabb3::EMPTY;

            while let Some(cur) = queue.pop_front() {
                for &ti in &patches[cur].triangles {
                    tris.push(ti);
                    let a = adj.tri_areas[ti];
                    area_mm2 += a;
                    weighted_c += adj.tri_centroids[ti] * a;
                    aabb_mm = aabb_mm.union(&mesh.triangles[ti].aabb);
                }
                if let Some(nbrs) = ff_adj.get(&cur) {
                    for &npi in nbrs {
                        if !visited[npi] {
                            visited[npi] = true;
                            queue.push_back(npi);
                        }
                    }
                }
            }
            tris.sort_unstable();
            let min_tri_idx = tris.first().copied().unwrap_or(0);
            let centroid_mm = if area_mm2 > 1e-12 {
                weighted_c / area_mm2
            } else {
                aabb_mm.center()
            };
            specs.push(FinalizedFaceSpec {
                surface: SurfaceKind::OtherNurbs,
                triangles: tris,
                area_mm2,
                centroid_mm,
                aabb_mm,
                min_tri_idx,
            });
        }
    }

    // 4. Deterministic topological ordering so FaceIds are invariant across runs & platforms.
    specs.sort_by_key(face_sort_key);

    let mut tri_face = vec![FaceId(0); mesh.triangles.len()];
    for (idx, spec) in specs.iter().enumerate() {
        let fid = FaceId(idx as u32);
        for &ti in &spec.triangles {
            tri_face[ti] = fid;
        }
    }

    (specs, tri_face)
}

/// Measures hard-boundary perimeter (open edges, cylinder seams, or dihedral `> 20°`) vs total
/// perimeter of a coplanar patch.
fn measure_patch_hard_boundary(
    mesh: &TriangleMeshBody,
    adj: &MeshAdjacency,
    patch: &CoplanarPatch,
    patch_idx: usize,
    tri_patch: &[usize],
    patch_is_cyl: &[bool],
    hard_cos: f64,
) -> (f64, f64) {
    let mut hard_len = 0.0_f64;
    let mut total_len = 0.0_f64;

    for &ti in &patch.triangles {
        let tri = &mesh.triangles[ti];
        let [i0, i1, i2] = tri.indices;
        let edges = [(i0, i1), (i1, i2), (i2, i0)];
        for (e_idx, (u, v)) in edges.into_iter().enumerate() {
            let nbr_opt = adj.tri_neighbors[ti][e_idx];
            if let Some(nti) = nbr_opt
                && tri_patch[nti] == patch_idx
            {
                continue;
            }
            let len = mesh.vertices_mm[u as usize].distance(mesh.vertices_mm[v as usize]);
            total_len += len;
            let is_hard = match nbr_opt {
                None => true,
                Some(nti) => {
                    patch_is_cyl[tri_patch[nti]]
                        || tri.normal.dot(mesh.triangles[nti].normal) < hard_cos
                }
            };
            if is_hard {
                hard_len += len;
            }
        }
    }

    (hard_len, total_len)
}

/// Stable quantized sort key `(kind_rank, z, y, x, nz, ny, nx, -area, min_tri_idx)` for
/// deterministic `FaceId` assignment.
fn face_sort_key(spec: &FinalizedFaceSpec) -> (u8, i64, i64, i64, i64, i64, i64, i64, usize) {
    let (rank, dir) = match spec.surface {
        SurfaceKind::Plane { normal, .. } => (0u8, normal),
        SurfaceKind::Cylinder {
            axis_dir,
            is_internal: true,
            ..
        } => (1u8, axis_dir),
        SurfaceKind::Cylinder {
            axis_dir,
            is_internal: false,
            ..
        } => (2u8, axis_dir),
        SurfaceKind::Cone { axis_dir, .. } => (3u8, axis_dir),
        SurfaceKind::Torus { axis_dir, .. } => (4u8, axis_dir),
        SurfaceKind::OtherNurbs => (5u8, DVec3::Z),
    };
    let q = |v: f64, scale: f64| -> i64 { (v * scale).round() as i64 };
    (
        rank,
        q(spec.centroid_mm.z, 1e3),
        q(spec.centroid_mm.y, 1e3),
        q(spec.centroid_mm.x, 1e3),
        q(dir.z, 1e3),
        q(dir.y, 1e3),
        q(dir.x, 1e3),
        -q(spec.area_mm2, 1e2),
        spec.min_tri_idx,
    )
}
