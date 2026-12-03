//! Workarounds for ISO 10303-21 STEP B-spline / NURBS edge trimming and periodic
//! (closed-seam) surface tessellation on top of `monstertruck`.
//!
//! Three gaps in `monstertruck 0.4` affect periodic and freeform STEP solids
//! (such as FreeCAD/OpenCASCADE cylinders, cones, revolutions, and helical sweeps):
//! 1. `EDGE_CURVE` parsing leaves `CurveAny::BoundedCurve` (`B_SPLINE_CURVE` /
//!    `RATIONAL_B_SPLINE_CURVE`) untrimmed when `edge_start` / `edge_end` lie in the
//!    interior of the curve domain (e.g., seam edges shortened by a Boolean union).
//! 2. `BsplineSurface` and `NurbsSurface` report `period_u() == None` and
//!    `period_v() == None` even when geometrically closed (`u_closed = .T.` /
//!    `v_closed = .T.`), causing seam-split boundary wires to collapse onto a single
//!    seam coordinate during UV projection and producing missing or inverted face
//!    tessellations.
//! 3. `CompressedTrimmedShell::robust_triangulation` corrupts seam-split boundary
//!    loops on natively periodic analytic/sweep surfaces (`CylindricalSurface`,
//!    `ConicalSurface`, `Sphere`, `ToroidalSurface`, `RevolutionSurface`, etc.):
//!    - `PolyBoundaryPiece::try_new_from_aligned_trimmed` resets its periodic UV
//!      hint to `None` at every edge boundary and projects onto unbounded 2D trim
//!      lines, causing seam-vertex collisions and half-circle reversal;
//!    - `PolyBoundaryPiece::try_new_from_trimmed` calls `orient_boundary_to_edge`,
//!      which returns early when `edge_front == edge_back` (every closed full-circle
//!      edge), leaving closed trim curves un-reversed whenever `face.orientation` is
//!      `false`. The resulting `4π`-wide or zero-area UV loop causes `PolyBoundary`
//!      to either fall back to the placeholder `[0, 2π] × [0, 1]` surface rectangle
//!      (overshooting axial bounds) or drop valid sleeves due to inverted winding.

mod bounded_surface;
mod edge_trim;
mod periodic_surface;
mod placement;
mod planar;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
mod unwrap_chart;
mod unwrap_types;

use std::collections::HashMap;

use monstertruck_io::step::load::step_geometry::{
    Curve3D, ElementarySurface, ParameterBoundary2D, ParameterDivision2D, ParametricSurface,
    ParametricSurface3D, Plane, Point3, SearchNearestParameter, SearchParameter, Surface,
    SurfaceParameter,
};
use monstertruck_meshing::prelude::{
    ExactTrimBoundary2D, Parallelizable, PolygonMesh, PolylineCurve, RobustMeshableShape,
};
use monstertruck_topology::compress::{
    CompressedEdge, CompressedEdgeIndex, CompressedEdgeUse, CompressedFace, CompressedShell,
    CompressedTrimmedFace, CompressedTrimmedShell,
};
use rayon::prelude::*;

use self::bounded_surface::{BoundedDivisionSurface, BoundedStepCurve, SanitizedTrimCurve};
pub(crate) use self::edge_trim::trim_bounded_step_edges;
use self::periodic_surface::{PeriodicStepCurve, PeriodicStepSurface};
pub(crate) use self::placement::sanitize_step_axis2_placements;
use self::planar::try_tessellate_planar_face;
use self::unwrap_chart::{PeriodicAxisHint, try_tessellate_unwrapped_periodic_face};

/// Minimum boundary-wire count on a STEP `PLANE` face above which ChipCutter unconditionally
/// routes the face through the fast `O(N log N)` Morton-indexed `earcut` tessellator even on
/// small single-part STEP files (`<= 2,500` faces), preventing `spade` CDT stalls on
/// perforated plates and grilles while preserving exact bit-for-bit parity on simple CAM parts.
const FAST_PLANAR_BOUNDARY_THRESHOLD: usize = 8;

/// Maximum number of boundary wires on a failed planar face allowed to fall back to
/// `monstertruck-meshing`'s `spade` CDT triangulator. Faces with more than this many
/// boundaries are never sent to CDT to avoid multi-minute `legalize_edge` stalls on
/// heavily perforated panels.
const MAX_PLANAR_CDT_FALLBACK_BOUNDARIES: usize = 32;

/// Tessellates `trimmed` cleanly, routing:
/// - STEP `PLANE` faces through ChipCutter's fast `O(N log N)` Morton-indexed `earcut`
///   planar tessellator ([`planar::try_tessellate_planar_face`]) whenever
///   `use_fast_planar_for_all` is `true` (large assemblies with `> 2,500` STEP faces) OR
///   the face has `> 8` boundary wires (any perforated planar panel regardless of file size),
/// - natively periodic surfaces (`CylindricalSurface`, `ConicalSurface`, `Sphere`,
///   `ToroidalSurface`, `RevolutionSurface`, etc.) and geometrically closed
///   `BsplineSurface` / `NurbsSurface` faces through `PolyBoundaryPiece::try_new` (via
///   [`PeriodicStepCurve`]), and
/// - all other non-periodic faces through `CompressedTrimmedShell::robust_triangulation`,
///
/// all sharing the exact same pre-meshed 3D shell edge polylines so adjacent faces stitch
/// watertightly.
pub(crate) fn tessellate_step_shell<T>(
    trimmed: &CompressedTrimmedShell<Point3, Curve3D, Surface, T>,
    tol_file_units: f64,
    use_fast_planar_for_all: bool,
) -> CompressedShell<Point3, PolylineCurve<Point3>, Option<PolygonMesh>>
where
    T: Clone + ExactTrimBoundary2D + Parallelizable,
{
    let mut planar_faces: Vec<(usize, Plane, Vec<Vec<CompressedEdgeIndex>>, bool)> = Vec::new();
    let mut non_periodic_indices = Vec::new();
    let mut non_periodic_faces = Vec::new();
    let mut native_periodic_faces = Vec::new();
    let mut closed_nurbs_faces = Vec::new();

    for (face_idx, face) in trimmed.faces.iter().enumerate() {
        if let Surface::ElementarySurface(ElementarySurface::Plane(plane)) = &face.surface
            && (use_fast_planar_for_all || face.boundaries.len() > FAST_PLANAR_BOUNDARY_THRESHOLD)
        {
            planar_faces.push((
                face_idx,
                *plane,
                strip_trim_curves(&face.boundaries),
                face.orientation,
            ));
        } else if let Some(ps) = PeriodicStepSurface::try_from_surface(&face.surface) {
            closed_nurbs_faces.push((
                face_idx,
                CompressedFace {
                    boundaries: strip_trim_curves(&face.boundaries),
                    orientation: face.orientation,
                    surface: ps.with_fast_adaptive_division(use_fast_planar_for_all),
                },
            ));
        } else if face.surface.period_u().is_some() || face.surface.period_v().is_some() {
            native_periodic_faces.push((
                face_idx,
                CompressedFace {
                    boundaries: strip_trim_curves(&face.boundaries),
                    orientation: face.orientation,
                    surface: BoundedDivisionSurface::new(face.surface.clone())
                        .with_fast_adaptive_division(use_fast_planar_for_all),
                },
            ));
        } else {
            non_periodic_indices.push(face_idx);
            non_periodic_faces.push(face.clone());
        }
    }

    if planar_faces.is_empty() && native_periodic_faces.is_empty() && closed_nurbs_faces.is_empty()
    {
        let bounded_shell = wrap_trimmed_shell_bounded(
            &trimmed.vertices,
            &trimmed.edges,
            &trimmed.faces,
            use_fast_planar_for_all,
        );
        return bounded_shell.robust_triangulation(tol_file_units);
    }

    // 1. Tessellate all curved non-periodic faces AND all shell edges once so every face
    //    (planar, periodic, or curved non-periodic) shares identical 3D boundary polylines.
    let non_periodic_shell = wrap_trimmed_shell_bounded(
        &trimmed.vertices,
        &trimmed.edges,
        &non_periodic_faces,
        use_fast_planar_for_all,
    );
    let meshed_base = non_periodic_shell.robust_triangulation(tol_file_units);

    let mut ordered_faces: Vec<Option<CompressedFace<Option<PolygonMesh>>>> =
        vec![None; trimmed.faces.len()];

    for (face_idx, meshed_face) in non_periodic_indices.into_iter().zip(meshed_base.faces) {
        ordered_faces[face_idx] = Some(meshed_face);
    }

    // 2. Tessellate STEP `PLANE` faces in parallel via the Morton-indexed `earcut` tessellator.
    if !planar_faces.is_empty() {
        let planar_results: Vec<Option<PolygonMesh>> = planar_faces
            .par_iter()
            .map(|(_, plane, boundaries, _)| {
                try_tessellate_planar_face(plane, boundaries, &meshed_base.edges)
            })
            .collect();

        let mut planar_fallback_indices = Vec::new();
        for ((face_idx, _, boundaries, orientation), poly) in
            planar_faces.into_iter().zip(planar_results)
        {
            if let Some(mesh) = poly {
                ordered_faces[face_idx] = Some(CompressedFace {
                    boundaries,
                    orientation,
                    surface: Some(mesh),
                });
            } else if boundaries.len() <= MAX_PLANAR_CDT_FALLBACK_BOUNDARIES {
                planar_fallback_indices.push(face_idx);
            } else {
                // Never route > 32-boundary perforated planar faces into `spade` CDT.
                ordered_faces[face_idx] = Some(CompressedFace {
                    boundaries,
                    orientation,
                    surface: None,
                });
            }
        }

        if !planar_fallback_indices.is_empty() {
            let fallback_faces: Vec<CompressedTrimmedFace<Surface, T>> = planar_fallback_indices
                .iter()
                .map(|&idx| trimmed.faces[idx].clone())
                .collect();
            let (fallback_shell, local_to_orig_edge) =
                compact_trimmed_shell_for_faces(&trimmed.vertices, &trimmed.edges, fallback_faces);
            let bounded_fallback = wrap_trimmed_shell_bounded(
                &fallback_shell.vertices,
                &fallback_shell.edges,
                &fallback_shell.faces,
                use_fast_planar_for_all,
            );
            let meshed_fallback = bounded_fallback.robust_triangulation(tol_file_units);
            for (face_idx, mut meshed_face) in planar_fallback_indices
                .into_iter()
                .zip(meshed_fallback.faces)
            {
                restore_face_edge_indices(&mut meshed_face.boundaries, &local_to_orig_edge);
                ordered_faces[face_idx] = Some(meshed_face);
            }
        }
    }

    // 3. Build shared pre-meshed periodic edges only when periodic/closed-NURBS faces exist.
    if !native_periodic_faces.is_empty() || !closed_nurbs_faces.is_empty() {
        let shared_periodic_edges: Vec<CompressedEdge<PeriodicStepCurve>> = trimmed
            .edges
            .iter()
            .enumerate()
            .map(|(edge_idx, src_edge)| {
                let curve = meshed_base
                    .edges
                    .get(edge_idx)
                    .filter(|me| me.curve.len() >= 2)
                    .map(|me| PeriodicStepCurve::PreMeshed(me.curve.clone()))
                    .unwrap_or_else(|| PeriodicStepCurve::Exact(src_edge.curve.clone()));
                CompressedEdge {
                    vertices: src_edge.vertices,
                    curve,
                }
            })
            .collect();

        // 3a. Tessellate natively periodic faces:
        //    - First attempt clean single-chart UV unwrapping for periodic faces with
        //      two full-wrap ends and either a non-planar 360° end loop or interior cutout
        //      holes (avoiding `monstertruck-meshing`'s planar-only `periodic_open_axis_full_span`
        //      rejection and `[0, 2π] × [0, 1]` placeholder fallback).
        //    - Route all other natively periodic faces through `CompressedShell::robust_triangulation`
        //      with `PeriodicStepCurve`.
        if !native_periodic_faces.is_empty() {
            let failed_indices = tessellate_periodic_bucket(
                &trimmed.vertices,
                &shared_periodic_edges,
                native_periodic_faces,
                tol_file_units,
                &mut ordered_faces,
            );

            // Safety fallback: if a degenerate periodic face failed 3D wire projection,
            // retry it through the standard trimmed tessellator so no face is ever dropped.
            if !failed_indices.is_empty() {
                let failed_faces: Vec<CompressedTrimmedFace<Surface, T>> = failed_indices
                    .iter()
                    .map(|&idx| trimmed.faces[idx].clone())
                    .collect();
                let (fallback_shell, local_to_orig_edge) = compact_trimmed_shell_for_faces(
                    &trimmed.vertices,
                    &trimmed.edges,
                    failed_faces,
                );
                let bounded_fallback = wrap_trimmed_shell_bounded(
                    &fallback_shell.vertices,
                    &fallback_shell.edges,
                    &fallback_shell.faces,
                    use_fast_planar_for_all,
                );
                let meshed_fallback = bounded_fallback.robust_triangulation(tol_file_units);
                for (face_idx, mut meshed_face) in
                    failed_indices.into_iter().zip(meshed_fallback.faces)
                {
                    restore_face_edge_indices(&mut meshed_face.boundaries, &local_to_orig_edge);
                    ordered_faces[face_idx] = Some(meshed_face);
                }
            }
        }

        // 3b. Tessellate geometrically closed B-spline / NURBS faces via `PeriodicStepSurface`.
        if !closed_nurbs_faces.is_empty() {
            let _ = tessellate_periodic_bucket(
                &trimmed.vertices,
                &shared_periodic_edges,
                closed_nurbs_faces,
                tol_file_units,
                &mut ordered_faces,
            );
        }
    }

    let faces = ordered_faces
        .into_iter()
        .enumerate()
        .map(|(face_idx, slot)| {
            slot.unwrap_or_else(|| CompressedFace {
                boundaries: Vec::new(),
                orientation: trimmed.faces[face_idx].orientation,
                surface: None,
            })
        })
        .collect();

    CompressedShell {
        vertices: meshed_base.vertices,
        edges: meshed_base.edges,
        faces,
        vertex_stable_ids: meshed_base.vertex_stable_ids,
        edge_stable_ids: meshed_base.edge_stable_ids,
        face_stable_ids: meshed_base.face_stable_ids,
    }
}

/// Tessellates a homogeneous bucket of periodic faces (either native analytic/sweep
/// `Surface` or wrapped closed-NURBS `PeriodicStepSurface`), first attempting clean
/// single-chart UV unwrapping and routing all remaining faces through
/// `CompressedShell::robust_triangulation`. Returns the original face indices whose
/// triangulation came back empty.
fn tessellate_periodic_bucket<S>(
    vertices: &[Point3],
    shared_edges: &[CompressedEdge<PeriodicStepCurve>],
    bucket: Vec<(usize, CompressedFace<S>)>,
    tol_file_units: f64,
    ordered_faces: &mut [Option<CompressedFace<Option<PolygonMesh>>>],
) -> Vec<usize>
where
    S: ParametricSurface3D
        + ParameterDivision2D
        + SearchParameter<SurfaceParameter, Point = Point3>
        + SearchNearestParameter<SurfaceParameter, Point = Point3>
        + PeriodicAxisHint
        + Clone
        + Send
        + Sync,
    PeriodicStepCurve: ParameterBoundary2D<S>,
{
    let unwrapped_results: Vec<Option<PolygonMesh>> = bucket
        .par_iter()
        .map(|(_, face)| {
            try_tessellate_unwrapped_periodic_face(
                &face.surface,
                &face.boundaries,
                shared_edges,
                tol_file_units,
            )
        })
        .collect();

    let mut remaining_indices = Vec::new();
    let mut remaining_faces = Vec::new();

    for ((face_idx, face), unwrapped) in bucket.into_iter().zip(unwrapped_results) {
        if let Some(poly) = unwrapped {
            ordered_faces[face_idx] = Some(CompressedFace {
                boundaries: face.boundaries,
                orientation: face.orientation,
                surface: Some(poly),
            });
        } else {
            remaining_indices.push(face_idx);
            remaining_faces.push(face);
        }
    }

    let mut failed_indices = Vec::new();
    if !remaining_faces.is_empty() {
        let (periodic_shell, local_to_orig_edge) =
            compact_shell_for_faces(vertices, shared_edges, remaining_faces);
        let meshed_periodic = periodic_shell.robust_triangulation(tol_file_units);

        for (face_idx, mut meshed_face) in remaining_indices.into_iter().zip(meshed_periodic.faces)
        {
            restore_face_edge_indices(&mut meshed_face.boundaries, &local_to_orig_edge);
            let non_empty = meshed_face.surface.filter(|m| !m.faces().is_empty());
            if non_empty.is_none() {
                failed_indices.push(face_idx);
            }
            ordered_faces[face_idx] = Some(CompressedFace {
                boundaries: meshed_face.boundaries,
                orientation: meshed_face.orientation,
                surface: non_empty,
            });
        }
    }

    failed_indices
}

struct SubShellCompactor<'a, C> {
    src_vertices: &'a [Point3],
    src_edges: &'a [CompressedEdge<C>],
    vertex_remap: HashMap<usize, usize>,
    edge_remap: HashMap<usize, usize>,
    compact_vertices: Vec<Point3>,
    compact_edges: Vec<CompressedEdge<C>>,
    local_to_orig_edge: Vec<usize>,
}

impl<'a, C: Clone> SubShellCompactor<'a, C> {
    fn new(src_vertices: &'a [Point3], src_edges: &'a [CompressedEdge<C>]) -> Self {
        Self {
            src_vertices,
            src_edges,
            vertex_remap: HashMap::new(),
            edge_remap: HashMap::new(),
            compact_vertices: Vec::new(),
            compact_edges: Vec::new(),
            local_to_orig_edge: Vec::new(),
        }
    }

    fn map_vertex(&mut self, orig_v: usize) -> Option<usize> {
        if let Some(&local_v) = self.vertex_remap.get(&orig_v) {
            return Some(local_v);
        }
        let pt = *self.src_vertices.get(orig_v)?;
        let local_v = self.compact_vertices.len();
        self.compact_vertices.push(pt);
        self.vertex_remap.insert(orig_v, local_v);
        Some(local_v)
    }

    fn map_edge(&mut self, orig_e: usize) -> Option<usize> {
        if let Some(&local_e) = self.edge_remap.get(&orig_e) {
            return Some(local_e);
        }
        let src_edge = self.src_edges.get(orig_e)?;
        let v0 = self.map_vertex(src_edge.vertices.0)?;
        let v1 = self.map_vertex(src_edge.vertices.1)?;
        let local_e = self.compact_edges.len();
        self.compact_edges.push(CompressedEdge {
            vertices: (v0, v1),
            curve: src_edge.curve.clone(),
        });
        self.local_to_orig_edge.push(orig_e);
        self.edge_remap.insert(orig_e, local_e);
        Some(local_e)
    }
}

/// Builds a compacted [`CompressedShell`] containing only the vertices and edges
/// actually referenced by `faces`, returning `(shell, local_to_orig_edge)` so the
/// caller can restore each meshed face's original boundary edge indices.
fn compact_shell_for_faces<C: Clone, S>(
    vertices: &[Point3],
    edges: &[CompressedEdge<C>],
    mut faces: Vec<CompressedFace<S>>,
) -> (CompressedShell<Point3, C, S>, Vec<usize>) {
    let mut compactor = SubShellCompactor::new(vertices, edges);
    for face in &mut faces {
        for wire in &mut face.boundaries {
            for edge_use in wire {
                if let Some(local_e) = compactor.map_edge(edge_use.index) {
                    edge_use.index = local_e;
                }
            }
        }
    }
    let shell = CompressedShell {
        vertices: compactor.compact_vertices,
        edges: compactor.compact_edges,
        faces,
        vertex_stable_ids: None,
        edge_stable_ids: None,
        face_stable_ids: None,
    };
    (shell, compactor.local_to_orig_edge)
}

/// Builds a compacted [`CompressedTrimmedShell`] containing only the vertices and edges
/// actually referenced by `faces`, returning `(shell, local_to_orig_edge)`.
fn compact_trimmed_shell_for_faces<C: Clone, S, T>(
    vertices: &[Point3],
    edges: &[CompressedEdge<C>],
    mut faces: Vec<CompressedTrimmedFace<S, T>>,
) -> (CompressedTrimmedShell<Point3, C, S, T>, Vec<usize>) {
    let mut compactor = SubShellCompactor::new(vertices, edges);
    for face in &mut faces {
        for wire in &mut face.boundaries {
            for edge_use in wire {
                if let Some(local_e) = compactor.map_edge(edge_use.index) {
                    edge_use.index = local_e;
                }
            }
        }
    }
    let shell = CompressedTrimmedShell {
        vertices: compactor.compact_vertices,
        edges: compactor.compact_edges,
        faces,
    };
    (shell, compactor.local_to_orig_edge)
}

fn restore_face_edge_indices(
    boundaries: &mut [Vec<CompressedEdgeIndex>],
    local_to_orig_edge: &[usize],
) {
    for wire in boundaries {
        for edge_use in wire {
            if let Some(&orig_e) = local_to_orig_edge.get(edge_use.index) {
                edge_use.index = orig_e;
            }
        }
    }
}

fn wrap_trimmed_shell_bounded<T: Clone>(
    vertices: &[Point3],
    edges: &[CompressedEdge<Curve3D>],
    faces: &[CompressedTrimmedFace<Surface, T>],
    prefer_fast_adaptive_division: bool,
) -> CompressedTrimmedShell<Point3, BoundedStepCurve, BoundedDivisionSurface, SanitizedTrimCurve<T>>
{
    let wrapped_edges = edges
        .iter()
        .map(|edge| CompressedEdge {
            vertices: edge.vertices,
            curve: BoundedStepCurve(edge.curve.clone()),
        })
        .collect();

    let wrapped_faces = faces
        .iter()
        .map(|face| {
            let surface = BoundedDivisionSurface::new(face.surface.clone())
                .with_fast_adaptive_division(prefer_fast_adaptive_division);
            let valid_domain = surface.finite_domain();
            let boundaries = face
                .boundaries
                .iter()
                .map(|wire| {
                    wire.iter()
                        .map(|eu| CompressedEdgeUse {
                            index: eu.index,
                            orientation: eu.orientation,
                            trim_curve: eu
                                .trim_curve
                                .as_ref()
                                .map(|tc| SanitizedTrimCurve::new(tc.clone(), valid_domain)),
                        })
                        .collect()
                })
                .collect();
            CompressedTrimmedFace {
                boundaries,
                orientation: face.orientation,
                surface,
            }
        })
        .collect();

    CompressedTrimmedShell {
        vertices: vertices.to_vec(),
        edges: wrapped_edges,
        faces: wrapped_faces,
    }
}

fn strip_trim_curves<T>(boundaries: &[Vec<CompressedEdgeUse<T>>]) -> Vec<Vec<CompressedEdgeIndex>> {
    boundaries
        .iter()
        .map(|wire| {
            wire.iter()
                .map(|eu| CompressedEdgeIndex {
                    index: eu.index,
                    orientation: eu.orientation,
                })
                .collect()
        })
        .collect()
}

/// Wraps `val` modulo `period` relative to `origin` when periodic, or clamps to
/// `clamp_range` when non-periodic and a finite clamp range is provided.
///
/// When both `period` and `clamp_range` are `Some`, values already inside
/// `[lo, hi]` are returned verbatim to preserve exact upper-seam knot evaluation.
#[inline]
pub(super) fn wrap_periodic_axis(
    val: f64,
    origin: f64,
    period: Option<f64>,
    clamp_range: Option<(f64, f64)>,
) -> f64 {
    match period {
        Some(p) => {
            if let Some((lo, hi)) = clamp_range
                && val >= lo
                && val <= hi
            {
                val
            } else {
                origin + (val - origin).rem_euclid(p)
            }
        }
        None => match clamp_range {
            Some((lo, hi)) => val.clamp(lo, hi),
            None => val,
        },
    }
}

/// Shifts `val` by an integer multiple of `period` to lie closest to `target`
/// when `period` is `Some(p)`, or returns `val` unchanged when non-periodic.
#[inline]
pub(super) fn unwrap_near_periodic(val: f64, target: f64, period: Option<f64>) -> f64 {
    match period {
        Some(p) => val + ((target - val) / p).round() * p,
        None => val,
    }
}

/// Returns a 1-to-1 `(params, points)` parameter division for a pre-meshed 3D polyline.
#[inline]
pub(super) fn polyline_parameter_division(poly: &PolylineCurve<Point3>) -> (Vec<f64>, Vec<Point3>) {
    let pts = poly.0.clone();
    let params = (0..pts.len()).map(|i| i as f64).collect();
    (params, pts)
}
