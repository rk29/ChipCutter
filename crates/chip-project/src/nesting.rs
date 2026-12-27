//! Pure-Rust deterministic true-shape 2D sheet nesting engine (`chip-project`).
//!
//! Extracts exact 2D XY outer silhouettes from source 3D CAD / mesh parts via
//! `SurfaceMesh3D` + `project_surface_z_slab_xy` + `simplify_rdp_2d`, packs requested part
//! quantities onto a fixed sheet using a deterministic largest-area-first Bottom-Left-Fill (BLF)
//! placer with exact polygon-to-polygon clearance checks and `-Y`/`-X` binary-search gravity
//! compaction, honors all four [`chip_cam::GrainDirectionRule`] modes and optional mirroring,
//! materializes placed instances into `Setup.part_placements`, optionally synchronizes
//! `Setup.stock` to `FixedBox`, and returns a structured [`chip_cam::SheetNestReport`].

use std::collections::BTreeMap;

use chip_cad::{BodyId, CadDocument};
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, PartSelector, SetupModelTransform, SetupPartPlacement,
    SheetNestOverflow, SheetNestPlacementRecord, SheetNestQuantity, SheetNestReport,
    SheetNestSharedTabPair, SheetNestSpec, StockConfig, SurfaceMesh3D,
    surface3d::project_surface_z_slab_xy,
};
use chip_geom2d::{segment_to_segment_dist_2d, simplify_rdp_2d};
use chip_math::{Aabb2, DVec2, ParamLength, RigidFrame3};
use thiserror::Error;

use crate::document::ProjectDocument;

/// Stable `pattern_id` tag assigned to placements materialized by [`nest_setup_sheet`].
pub const SHEET_NEST_PATTERN_ID: &str = "__sheet_nest__";

/// Structured error returned by [`nest_setup_sheet`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum NestError {
    #[error("setup index {0} is out of bounds")]
    SetupIndexOutOfBounds(usize),
    #[error("invalid sheet nesting specification: {0}")]
    InvalidSpec(String),
    #[error("unknown part selector '{0}'")]
    UnknownPart(String),
    #[error("CAD document missing for part model '{0}'")]
    MissingPartCad(String),
    #[error("no nestable parts with valid 3D geometry found in setup '{0}'")]
    NoNestableParts(String),
    #[error("part '{0}' has invalid or degenerate 2D silhouette")]
    InvalidPartGeometry(String),
    #[error("invalid placement transform: {0}")]
    InvalidTransform(String),
}

#[inline]
fn clean_scalar(v: f64) -> f64 {
    if v.abs() <= 1e-9 { 0.0 } else { v }
}

/// Extracted local 2D XY silhouette for one unique source part `(model_id, body_index)`.
#[derive(Debug, Clone)]
struct SourcePartSilhouette {
    body_name_hint: Option<String>,
    /// One or more simplified CCW outer polygon rings in canonical local part XY coordinates.
    rings: Vec<Vec<DVec2>>,
    area_mm2: f64,
    max_extent_mm: f64,
    z_min_mm: f64,
    z_max_mm: f64,
}

/// Pre-rotated / optionally mirrored variant of a [`SourcePartSilhouette`], normalized so its
/// 2D AABB spans `[0, width_mm] x [0, height_mm]`.
#[derive(Debug, Clone)]
struct OrientedSilhouette {
    angle_deg: f64,
    mirror_x: bool,
    rings: Vec<Vec<DVec2>>,
    width_mm: f64,
    height_mm: f64,
    /// Offset added to `(px, py)` so `SetupPartPlacement.transform.translate_mm` maps local
    /// coordinates directly onto the placed sheet AABB `[px, px + width_mm] x [py, py + height_mm]`.
    shift_to_origin_xy: DVec2,
}

#[derive(Debug, Clone)]
struct PlacedShape {
    part_idx: usize,
    source: PartSelector,
    body_name_hint: Option<String>,
    instance_id: String,
    angle_deg: f64,
    mirror_x: bool,
    translate_mm: [f64; 3],
    aabb: Aabb2,
    rings: Vec<Vec<DVec2>>,
    area_mm2: f64,
    z_height_mm: f64,
}

#[derive(Debug, Clone)]
struct NestWorkItem {
    part_idx: usize,
    source: PartSelector,
    copy_idx: u32,
    area_mm2: f64,
    max_extent_mm: f64,
    sort_key: String,
}

fn ring_signed_area_2d(pts: &[DVec2]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        sum += a.x * b.y - a.y * b.x;
    }
    0.5 * sum
}

fn rings_aabb_2d(rings: &[Vec<DVec2>]) -> Aabb2 {
    let mut bb = Aabb2::EMPTY;
    for r in rings {
        for &p in r {
            bb.extend_point(p);
        }
    }
    bb
}

/// Ray-casting point-in-polygon predicate (strict/inclusive boundary safe for closed 2D rings).
fn point_in_ring_2d(pt: DVec2, ring: &[DVec2]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = ring[i];
        let pj = ring[j];
        let crosses_y = (pi.y > pt.y) != (pj.y > pt.y);
        if crosses_y {
            let x_int = pj.x + (pt.y - pj.y) * (pi.x - pj.x) / (pi.y - pj.y);
            if pt.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Exact minimum Euclidean distance between two closed polygon rings (`0.0` if overlapping or nested).
fn ring_to_ring_distance_2d(a: &[DVec2], b: &[DVec2]) -> f64 {
    if a.len() < 3 || b.len() < 3 {
        return f64::INFINITY;
    }
    if point_in_ring_2d(a[0], b) || point_in_ring_2d(b[0], a) {
        return 0.0;
    }
    let na = a.len();
    let nb = b.len();
    let mut min_d = f64::INFINITY;
    for i in 0..na {
        let a0 = a[i];
        let a1 = a[(i + 1) % na];
        for j in 0..nb {
            let b0 = b[j];
            let b1 = b[(j + 1) % nb];
            let (d, _) = segment_to_segment_dist_2d(a0, a1, b0, b1);
            if d <= 1e-12 {
                return 0.0;
            }
            if d < min_d {
                min_d = d;
            }
        }
    }
    min_d
}

/// Exact minimum Euclidean distance between two multi-ring 2D shapes.
fn shapes_distance_2d(rings_a: &[Vec<DVec2>], rings_b: &[Vec<DVec2>]) -> f64 {
    let mut min_d = f64::INFINITY;
    for ra in rings_a {
        for rb in rings_b {
            let d = ring_to_ring_distance_2d(ra, rb);
            if d <= 1e-12 {
                return 0.0;
            }
            if d < min_d {
                min_d = d;
            }
        }
    }
    min_d
}

/// Returns `true` when candidate rings translated by `(tx, ty)` stay strictly clear of `placed`
/// by at least `spacing_mm` (exact true-shape polygon clearance).
fn candidate_clear_of_placed(
    cand_rings: &[Vec<DVec2>],
    cand_w: f64,
    cand_h: f64,
    tx: f64,
    ty: f64,
    placed: &[PlacedShape],
    spacing_mm: f64,
) -> bool {
    let min_x = tx;
    let min_y = ty;
    let max_x = tx + cand_w;
    let max_y = ty + cand_h;
    let tol = 1e-6;
    let req = (spacing_mm - tol).max(0.0);

    for other in placed {
        // Fast O(1) AABB separation reject
        if max_x + req < other.aabb.min.x
            || other.aabb.max.x + req < min_x
            || max_y + req < other.aabb.min.y
            || other.aabb.max.y + req < min_y
        {
            continue;
        }
        // Exact polygon-to-polygon test with translated candidate rings
        let shift = DVec2::new(tx, ty);
        for cr in cand_rings {
            let n_c = cr.len();
            if n_c < 3 {
                continue;
            }
            for or in &other.rings {
                let n_o = or.len();
                if n_o < 3 {
                    continue;
                }
                // Check containment (handles hollow/concave or full-enclosure overlaps)
                let c_first = cr[0] + shift;
                if point_in_ring_2d(c_first, or) || point_in_ring_2d(or[0] - shift, cr) {
                    return false;
                }
                for i in 0..n_c {
                    let a0 = cr[i] + shift;
                    let a1 = cr[(i + 1) % n_c] + shift;
                    for j in 0..n_o {
                        let b0 = or[j];
                        let b1 = or[(j + 1) % n_o];
                        let (d, _) = segment_to_segment_dist_2d(a0, a1, b0, b1);
                        if d < req {
                            return false;
                        }
                    }
                }
            }
        }
    }
    true
}

fn polyline_to_simplified_ring(
    poly: &chip_math::ArcPolyline2D,
    rdp_tol: f64,
) -> Option<Vec<DVec2>> {
    if !poly.closed || poly.segments.is_empty() {
        return None;
    }
    let mut pts: Vec<DVec2> = Vec::with_capacity(poly.segments.len() * 2);
    for seg in &poly.segments {
        match *seg {
            chip_math::ArcSegment2D::Line { start, .. } => {
                if pts.last().is_none_or(|p| p.distance_squared(start) > 1e-10) {
                    pts.push(start);
                }
            }
            chip_math::ArcSegment2D::Arc { start, radius, .. } => {
                let len = seg.length();
                let steps = ((len / (radius.max(1.0) * 0.25)).ceil() as usize).clamp(4, 24);
                for k in 0..steps {
                    let t = k as f64 / steps as f64;
                    if let Some((p, _)) = seg.eval_at(t)
                        && pts
                            .last()
                            .is_none_or(|prev| prev.distance_squared(p) > 1e-10)
                    {
                        pts.push(p);
                    }
                }
                if pts.is_empty() {
                    pts.push(start);
                }
            }
        }
    }
    if pts.len() >= 2
        && let (Some(&f), Some(&l)) = (pts.first(), pts.last())
        && f.distance_squared(l) <= 1e-10
    {
        pts.pop();
    }
    if pts.len() < 3 {
        return None;
    }
    let mut simp = if pts.len() >= 4 {
        simplify_rdp_2d(&pts, true, rdp_tol)
    } else {
        pts
    };
    if simp.len() < 3 {
        return None;
    }
    if ring_signed_area_2d(&simp) < 0.0 {
        simp.reverse();
    }
    if ring_signed_area_2d(&simp).abs() <= 1e-6 {
        return None;
    }
    Some(simp)
}

fn extract_source_silhouette(
    selector: &PartSelector,
    doc: &CadDocument,
) -> Result<SourcePartSilhouette, NestError> {
    let body_filter: Vec<BodyId> = selector.body_index.map(BodyId).into_iter().collect();
    if let Some(bi) = selector.body_index
        && doc.body_display_name(BodyId(bi)).is_none()
    {
        return Err(NestError::UnknownPart(selector.to_selector_string()));
    }
    let body_name_hint = selector
        .body_index
        .and_then(|bi| doc.body_display_name(BodyId(bi)))
        .map(str::to_string);

    let surface = SurfaceMesh3D::from_cad_document(doc, &body_filter, &RigidFrame3::IDENTITY);
    if surface.triangles.is_empty() || !surface.bounds.is_valid() {
        return Err(NestError::InvalidPartGeometry(
            selector.to_selector_string(),
        ));
    }
    let b = surface.bounds;
    let span_x = (b.max.x - b.min.x).max(0.0);
    let span_y = (b.max.y - b.min.y).max(0.0);
    if span_x <= 1e-5 || span_y <= 1e-5 {
        return Err(NestError::InvalidPartGeometry(
            selector.to_selector_string(),
        ));
    }

    let span_max = span_x.max(span_y);
    let cell_mm = (span_max * 0.01).clamp(0.15, 0.5);
    let projected = project_surface_z_slab_xy(&surface, b.min.z, b.max.z, cell_mm);
    let rdp_tol = (span_max * 0.002).clamp(0.05, 0.25);

    let mut rings: Vec<Vec<DVec2>> = Vec::new();
    for reg in &projected.regions {
        if let Some(ring) = polyline_to_simplified_ring(&reg.outer_ccw, rdp_tol) {
            rings.push(ring);
        }
    }

    // Fallback cleanly to exact 2D AABB rectangle if slab projection returned a degenerate ring.
    if rings.is_empty() {
        rings.push(vec![
            DVec2::new(b.min.x, b.min.y),
            DVec2::new(b.max.x, b.min.y),
            DVec2::new(b.max.x, b.max.y),
            DVec2::new(b.min.x, b.max.y),
        ]);
    }

    let area_mm2: f64 = rings.iter().map(|r| ring_signed_area_2d(r).abs()).sum();
    if !area_mm2.is_finite() || area_mm2 <= 1e-6 {
        return Err(NestError::InvalidPartGeometry(
            selector.to_selector_string(),
        ));
    }

    Ok(SourcePartSilhouette {
        body_name_hint,
        rings,
        area_mm2,
        max_extent_mm: span_max,
        z_min_mm: b.min.z,
        z_max_mm: b.max.z,
    })
}

fn build_oriented_silhouettes(
    src: &SourcePartSilhouette,
    angles_deg: &[f64],
    allow_mirror: bool,
) -> Vec<OrientedSilhouette> {
    let mirror_flags: &[bool] = if allow_mirror {
        &[false, true]
    } else {
        &[false]
    };
    let mut out = Vec::with_capacity(angles_deg.len() * mirror_flags.len());

    for &angle_deg in angles_deg {
        let rad = angle_deg.to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        for &mirror_x in mirror_flags {
            let sx = if mirror_x { -1.0 } else { 1.0 };
            let mut transformed_rings: Vec<Vec<DVec2>> = Vec::with_capacity(src.rings.len());
            for ring in &src.rings {
                let mut tr: Vec<DVec2> = ring
                    .iter()
                    .map(|p| {
                        let mx = p.x * sx;
                        let my = p.y;
                        DVec2::new(mx * cos_a - my * sin_a, mx * sin_a + my * cos_a)
                    })
                    .collect();
                if ring_signed_area_2d(&tr) < 0.0 {
                    tr.reverse();
                }
                transformed_rings.push(tr);
            }
            let bb = rings_aabb_2d(&transformed_rings);
            if !bb.is_valid() {
                continue;
            }
            let shift = DVec2::new(-bb.min.x, -bb.min.y);
            for ring in &mut transformed_rings {
                for p in ring.iter_mut() {
                    *p += shift;
                }
            }
            let norm_bb = rings_aabb_2d(&transformed_rings);
            let width_mm = (norm_bb.max.x - norm_bb.min.x).max(0.0);
            let height_mm = (norm_bb.max.y - norm_bb.min.y).max(0.0);
            out.push(OrientedSilhouette {
                angle_deg: clean_scalar(angle_deg),
                mirror_x,
                rings: transformed_rings,
                width_mm,
                height_mm,
                shift_to_origin_xy: shift,
            });
        }
    }

    out
}

fn push_unique_coord(coords: &mut Vec<f64>, val: f64, lo: f64, hi: f64) {
    if !val.is_finite() || val < lo - 1e-6 || val > hi + 1e-6 {
        return;
    }
    let clamped = val.clamp(lo, hi);
    coords.push(clamped);
}

fn dedup_sorted_coords(coords: &mut Vec<f64>, tol: f64) {
    coords.sort_by(f64::total_cmp);
    let mut write = 0usize;
    for read in 0..coords.len() {
        let v = coords[read];
        if write == 0 || (v - coords[write - 1]).abs() > tol {
            coords[write] = v;
            write += 1;
        }
    }
    coords.truncate(write);
}

/// Gravity-compacts a verified valid placement `(px, py)` toward `(-Y, -X)` inside
/// `[usable_min_x, usable_min_y]`, guaranteeing every intermediate commit remains strictly valid.
#[allow(clippy::too_many_arguments)]
fn gravity_compact(
    orient: &OrientedSilhouette,
    mut px: f64,
    mut py: f64,
    usable_min_x: f64,
    usable_min_y: f64,
    placed: &[PlacedShape],
    spacing_mm: f64,
) -> (f64, f64) {
    for _pass in 0..2 {
        // Slide -Y
        if py > usable_min_y + 1e-5 {
            if candidate_clear_of_placed(
                &orient.rings,
                orient.width_mm,
                orient.height_mm,
                px,
                usable_min_y,
                placed,
                spacing_mm,
            ) {
                py = usable_min_y;
            } else {
                let mut lo = usable_min_y;
                let mut hi = py;
                for _ in 0..14 {
                    let mid = 0.5 * (lo + hi);
                    if candidate_clear_of_placed(
                        &orient.rings,
                        orient.width_mm,
                        orient.height_mm,
                        px,
                        mid,
                        placed,
                        spacing_mm,
                    ) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                py = hi;
            }
        }
        // Slide -X
        if px > usable_min_x + 1e-5 {
            if candidate_clear_of_placed(
                &orient.rings,
                orient.width_mm,
                orient.height_mm,
                usable_min_x,
                py,
                placed,
                spacing_mm,
            ) {
                px = usable_min_x;
            } else {
                let mut lo = usable_min_x;
                let mut hi = px;
                for _ in 0..14 {
                    let mid = 0.5 * (lo + hi);
                    if candidate_clear_of_placed(
                        &orient.rings,
                        orient.width_mm,
                        orient.height_mm,
                        mid,
                        py,
                        placed,
                        spacing_mm,
                    ) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                px = hi;
            }
        }
    }
    (px, py)
}

#[derive(Debug, Clone, Copy)]
struct PlacementCandidate {
    orient_idx: usize,
    px: f64,
    py: f64,
    score: (f64, f64, f64, f64),
}

fn candidate_better(a: &PlacementCandidate, b: &PlacementCandidate) -> bool {
    let eps = 1e-4;
    if (a.score.0 - b.score.0).abs() > eps {
        return a.score.0 < b.score.0;
    }
    if (a.score.1 - b.score.1).abs() > eps {
        return a.score.1 < b.score.1;
    }
    if (a.score.2 - b.score.2).abs() > eps {
        return a.score.2 < b.score.2;
    }
    if (a.score.3 - b.score.3).abs() > eps {
        return a.score.3 < b.score.3;
    }
    a.orient_idx < b.orient_idx
}

#[allow(clippy::too_many_arguments)]
fn find_best_placement_on_sheet(
    orientations: &[OrientedSilhouette],
    placed: &[PlacedShape],
    used_bounds: Aabb2,
    usable_min_x: f64,
    usable_min_y: f64,
    usable_max_x: f64,
    usable_max_y: f64,
    spacing_mm: f64,
) -> Option<PlacementCandidate> {
    let usable_w = usable_max_x - usable_min_x;
    let usable_h = usable_max_y - usable_min_y;
    let mut best: Option<PlacementCandidate> = None;

    for (orient_idx, orient) in orientations.iter().enumerate() {
        if orient.width_mm > usable_w + 1e-6 || orient.height_mm > usable_h + 1e-6 {
            continue;
        }
        let max_px = (usable_max_x - orient.width_mm).max(usable_min_x);
        let max_py = (usable_max_y - orient.height_mm).max(usable_min_y);

        // Fast path when sheet is empty: place flush against usable bottom-left origin.
        if placed.is_empty() {
            let px = usable_min_x;
            let py = usable_min_y;
            let env_area = orient.width_mm * orient.height_mm;
            let cand = PlacementCandidate {
                orient_idx,
                px,
                py,
                score: (env_area, orient.width_mm + orient.height_mm, py, px),
            };
            if best.as_ref().is_none_or(|b| candidate_better(&cand, b)) {
                best = Some(cand);
            }
            continue;
        }

        // Build deterministic anchor coordinates from sheet origin, placed AABB edges, concave
        // vertices, and a bounded coarse scan grid so interlocking concave pockets are always found.
        let mut xs: Vec<f64> = Vec::with_capacity(placed.len() * 4 + 24);
        let mut ys: Vec<f64> = Vec::with_capacity(placed.len() * 4 + 24);
        push_unique_coord(&mut xs, usable_min_x, usable_min_x, max_px);
        push_unique_coord(&mut ys, usable_min_y, usable_min_y, max_py);

        for p in placed {
            push_unique_coord(&mut xs, p.aabb.min.x, usable_min_x, max_px);
            push_unique_coord(&mut xs, p.aabb.max.x + spacing_mm, usable_min_x, max_px);
            push_unique_coord(
                &mut xs,
                p.aabb.min.x - spacing_mm - orient.width_mm,
                usable_min_x,
                max_px,
            );
            push_unique_coord(&mut ys, p.aabb.min.y, usable_min_y, max_py);
            push_unique_coord(&mut ys, p.aabb.max.y + spacing_mm, usable_min_y, max_py);
            push_unique_coord(
                &mut ys,
                p.aabb.min.y - spacing_mm - orient.height_mm,
                usable_min_y,
                max_py,
            );

            // Include vertex anchors of placed non-rectangular shapes for true concave interlocking!
            for ring in &p.rings {
                if ring.len() > 4 && ring.len() <= 48 {
                    for v in ring {
                        push_unique_coord(&mut xs, v.x + spacing_mm, usable_min_x, max_px);
                        push_unique_coord(
                            &mut xs,
                            v.x - spacing_mm - orient.width_mm,
                            usable_min_x,
                            max_px,
                        );
                        push_unique_coord(&mut ys, v.y + spacing_mm, usable_min_y, max_py);
                        push_unique_coord(
                            &mut ys,
                            v.y - spacing_mm - orient.height_mm,
                            usable_min_y,
                            max_py,
                        );
                    }
                }
            }
        }

        // Deterministic fine-scan fallback anchors along both axes (covers arbitrary concave offsets)
        let grid_n = 12_usize;
        if max_px > usable_min_x + 1e-4 {
            for k in 1..=grid_n {
                let x = usable_min_x + (max_px - usable_min_x) * (k as f64 / grid_n as f64);
                push_unique_coord(&mut xs, x, usable_min_x, max_px);
            }
        }
        if max_py > usable_min_y + 1e-4 {
            for k in 1..=grid_n {
                let y = usable_min_y + (max_py - usable_min_y) * (k as f64 / grid_n as f64);
                push_unique_coord(&mut ys, y, usable_min_y, max_py);
            }
        }

        let dedup_tol = ((usable_w.max(usable_h)) * 0.002).clamp(0.05, 0.5);
        dedup_sorted_coords(&mut xs, dedup_tol);
        dedup_sorted_coords(&mut ys, dedup_tol);

        // Evaluate anchors in bottom-left scan order and compact promising valid seeds.
        let mut best_for_orient: Option<PlacementCandidate> = None;
        let mut compacted_count = 0usize;

        for &cy in &ys {
            for &cx in &xs {
                if !candidate_clear_of_placed(
                    &orient.rings,
                    orient.width_mm,
                    orient.height_mm,
                    cx,
                    cy,
                    placed,
                    spacing_mm,
                ) {
                    continue;
                }
                let (px, py) = gravity_compact(
                    orient,
                    cx,
                    cy,
                    usable_min_x,
                    usable_min_y,
                    placed,
                    spacing_mm,
                );
                let new_min_x = used_bounds.min.x.min(px);
                let new_min_y = used_bounds.min.y.min(py);
                let new_max_x = used_bounds.max.x.max(px + orient.width_mm);
                let new_max_y = used_bounds.max.y.max(py + orient.height_mm);
                let env_w = (new_max_x - new_min_x).max(0.0);
                let env_h = (new_max_y - new_min_y).max(0.0);
                let env_area = env_w * env_h;
                let cand = PlacementCandidate {
                    orient_idx,
                    px,
                    py,
                    score: (env_area, env_w + env_h, py, px),
                };
                if best_for_orient
                    .as_ref()
                    .is_none_or(|b| candidate_better(&cand, b))
                {
                    best_for_orient = Some(cand);
                }
                compacted_count += 1;
                if compacted_count >= 16 {
                    break;
                }
            }
            if compacted_count >= 16 {
                break;
            }
        }

        if let Some(cand) = best_for_orient
            && best.as_ref().is_none_or(|b| candidate_better(&cand, b))
        {
            best = Some(cand);
        }
    }

    best
}

fn resolve_nest_quantities(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    spec: &SheetNestSpec,
) -> Result<Vec<SheetNestQuantity>, NestError> {
    let setup_id = project.setups[setup_idx].id.clone();

    if !spec.quantities.is_empty() {
        let mut validated = Vec::with_capacity(spec.quantities.len());
        for q in &spec.quantities {
            if !project
                .models
                .iter()
                .any(|m| m.role.is_part() && m.id == q.part.model_id)
            {
                return Err(NestError::UnknownPart(q.part.to_selector_string()));
            }
            if q.quantity == 0 {
                return Err(NestError::InvalidSpec(format!(
                    "quantity for '{}' must be >= 1",
                    q.part.to_selector_string()
                )));
            }
            validated.push(SheetNestQuantity {
                part: PartSelector {
                    model_id: q.part.model_id.clone(),
                    body_index: q.part.body_index,
                    instance_id: None,
                },
                quantity: q.quantity,
            });
        }
        return Ok(validated);
    }

    // Default quantities (1 per unique included source part/body) — idempotent even after a
    // previous sheet-nest run materialized `__sheet_nest__` derived instances!
    let effective = project.effective_setup_part_placements(setup_idx, part_cads);
    let mut seen: Vec<(String, Option<u32>)> = Vec::new();
    let mut out: Vec<SheetNestQuantity> = Vec::new();

    for pl in &effective {
        if !pl.included {
            continue;
        }
        let base_key = (pl.model_id.clone(), pl.body_index);
        if !seen.contains(&base_key) {
            seen.push(base_key);
            out.push(SheetNestQuantity {
                part: PartSelector {
                    model_id: pl.model_id.clone(),
                    body_index: pl.body_index,
                    instance_id: None,
                },
                quantity: 1,
            });
        }
    }

    if out.is_empty() {
        for m in &project.models {
            if m.role.is_part() {
                out.push(SheetNestQuantity {
                    part: PartSelector::whole_model(m.id.clone()),
                    quantity: 1,
                });
            }
        }
    }

    if out.is_empty() {
        return Err(NestError::NoNestableParts(setup_id));
    }

    Ok(out)
}

/// Deterministically nests requested 3D parts and quantities onto a fixed 2D sheet in
/// `project.setups[setup_idx]`.
///
/// Validates all sheet dimensions, margins, tool spacing, grain-direction rules, and source parts
/// **before** mutating `project`. Materializes placed instances into `Setup.part_placements`
/// tagged with `pattern_id = Some("__sheet_nest__")`, stores `Setup.sheet_nest = Some(spec)`,
/// optionally synchronizes `Setup.stock` to a matching `FixedBox` when `spec.sync_stock == true`,
/// and marks affected Setup operations (plus downstream carryover dependents) `Dirty`.
pub(crate) fn nest_setup_sheet(
    project: &mut ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    spec: &SheetNestSpec,
) -> Result<SheetNestReport, NestError> {
    if setup_idx >= project.setups.len() {
        return Err(NestError::SetupIndexOutOfBounds(setup_idx));
    }
    spec.validate()
        .map_err(|e| NestError::InvalidSpec(e.to_string()))?;

    let setup_id = project.setups[setup_idx].id.clone();
    let effective_spacing_mm = spec.effective_part_spacing_mm();
    let quantities = resolve_nest_quantities(project, setup_idx, part_cads, spec)?;

    // 1. Extract canonical 2D XY outer silhouettes per unique source part (validating every part
    //    before mutating `project`!).
    let mut part_silhouettes: Vec<SourcePartSilhouette> = Vec::new();
    let mut selector_to_idx: BTreeMap<(String, Option<u32>), usize> = BTreeMap::new();
    let mut work_items: Vec<NestWorkItem> = Vec::new();
    let mut max_requested_z_height = 0.0_f64;

    for q in &quantities {
        let key = (q.part.model_id.clone(), q.part.body_index);
        let part_idx = if let Some(&existing_idx) = selector_to_idx.get(&key) {
            existing_idx
        } else {
            let doc = part_cads
                .get(&q.part.model_id)
                .ok_or_else(|| NestError::MissingPartCad(q.part.model_id.clone()))?;
            let sil = extract_source_silhouette(&q.part, doc)?;
            max_requested_z_height =
                max_requested_z_height.max((sil.z_max_mm - sil.z_min_mm).max(0.0));
            let idx = part_silhouettes.len();
            part_silhouettes.push(sil);
            selector_to_idx.insert(key, idx);
            idx
        };
        let sil = &part_silhouettes[part_idx];
        let sort_key = q.part.to_selector_string();
        for copy_idx in 0..q.quantity {
            work_items.push(NestWorkItem {
                part_idx,
                source: q.part.clone(),
                copy_idx,
                area_mm2: sil.area_mm2,
                max_extent_mm: sil.max_extent_mm,
                sort_key: sort_key.clone(),
            });
        }
    }

    if work_items.is_empty() {
        return Err(NestError::NoNestableParts(setup_id));
    }

    // 2. Precompute allowed candidate orientations per unique source part.
    let angles_deg = spec.grain_rule.candidate_angles_deg();
    let part_orientations: Vec<Vec<OrientedSilhouette>> = part_silhouettes
        .iter()
        .map(|sil| build_oriented_silhouettes(sil, &angles_deg, spec.allow_mirror))
        .collect();

    // 3. Sort work items deterministically: largest area first, then largest extent, then key/copy.
    work_items.sort_by(|a, b| {
        b.area_mm2
            .total_cmp(&a.area_mm2)
            .then_with(|| b.max_extent_mm.total_cmp(&a.max_extent_mm))
            .then_with(|| a.sort_key.cmp(&b.sort_key))
            .then_with(|| a.copy_idx.cmp(&b.copy_idx))
    });

    // 4. Execute deterministic true-shape BLF placement with gravity compaction.
    let usable_min_x = spec.border_margin_mm;
    let usable_min_y = spec.border_margin_mm;
    let usable_max_x = spec.sheet_width_mm - spec.border_margin_mm;
    let usable_max_y = spec.sheet_height_mm - spec.border_margin_mm;
    let requested_count = work_items.len();

    let mut placed: Vec<PlacedShape> = Vec::with_capacity(requested_count);
    let mut used_bounds = Aabb2::EMPTY;
    let mut overflow_counts: BTreeMap<PartSelector, u32> = BTreeMap::new();

    for item in &work_items {
        let orients = &part_orientations[item.part_idx];
        let sil = &part_silhouettes[item.part_idx];
        if let Some(winner) = find_best_placement_on_sheet(
            orients,
            &placed,
            used_bounds,
            usable_min_x,
            usable_min_y,
            usable_max_x,
            usable_max_y,
            effective_spacing_mm,
        ) {
            let orient = &orients[winner.orient_idx];
            let shift = DVec2::new(winner.px, winner.py);
            let world_rings: Vec<Vec<DVec2>> = orient
                .rings
                .iter()
                .map(|r| r.iter().map(|&p| p + shift).collect())
                .collect();
            let aabb = rings_aabb_2d(&world_rings);
            used_bounds = used_bounds.union(&aabb);

            let translate_mm = [
                clean_scalar(winner.px + orient.shift_to_origin_xy.x),
                clean_scalar(winner.py + orient.shift_to_origin_xy.y),
                clean_scalar(-sil.z_min_mm),
            ];
            let instance_id = format!("nest_{}", placed.len() + 1);
            placed.push(PlacedShape {
                part_idx: item.part_idx,
                source: item.source.clone(),
                body_name_hint: sil.body_name_hint.clone(),
                instance_id,
                angle_deg: orient.angle_deg,
                mirror_x: orient.mirror_x,
                translate_mm,
                aabb,
                rings: world_rings,
                area_mm2: sil.area_mm2,
                z_height_mm: (sil.z_max_mm - sil.z_min_mm).max(0.0),
            });
        } else {
            *overflow_counts.entry(item.source.clone()).or_insert(0) += 1;
        }
    }

    if placed.is_empty() {
        return Err(NestError::InvalidSpec(format!(
            "oversized part: no requested part fits within usable sheet interior ({:.2} x {:.2} mm after {:.2} mm margin)",
            usable_max_x - usable_min_x,
            usable_max_y - usable_min_y,
            spec.border_margin_mm,
        )));
    }

    // 5. Build validated `SetupPartPlacement` entries before mutating `project`.
    let mut new_placements: Vec<SetupPartPlacement> = Vec::with_capacity(placed.len());
    let mut placed_records: Vec<SheetNestPlacementRecord> = Vec::with_capacity(placed.len());
    let mut total_placed_area = 0.0_f64;
    let mut max_placed_z = 0.0_f64;

    for p in &placed {
        let xf = SetupModelTransform::with_euler_deg([0.0, 0.0, p.angle_deg], p.translate_mm);
        xf.validate()
            .map_err(|e| NestError::InvalidTransform(e.to_string()))?;
        let pl = SetupPartPlacement {
            model_id: p.source.model_id.clone(),
            body_index: p.source.body_index,
            body_name_hint: p.body_name_hint.clone(),
            instance_id: Some(p.instance_id.clone()),
            pattern_id: Some(SHEET_NEST_PATTERN_ID.to_string()),
            included: true,
            transform: xf,
            mirror_x: p.mirror_x,
            mirror_y: false,
        };
        let part_key = pl.part_key().selector_string();
        let _ = p.part_idx;
        total_placed_area += p.area_mm2;
        max_placed_z = max_placed_z.max(p.z_height_mm);
        placed_records.push(SheetNestPlacementRecord {
            part_key,
            source_part: p.source.clone(),
            instance_id: p.instance_id.clone(),
            translate_xy_mm: [p.translate_mm[0], p.translate_mm[1]],
            rotate_z_deg: p.angle_deg,
            mirror_x: p.mirror_x,
            bounds_min_xy_mm: [p.aabb.min.x, p.aabb.min.y],
            bounds_max_xy_mm: [p.aabb.max.x, p.aabb.max.y],
            area_mm2: p.area_mm2,
        });
        new_placements.push(pl);
    }

    // 6. Identify adjacent placed-part pairs within shared holding-tab bridge range.
    let shared_gap_threshold = spec
        .tool_diameter_mm
        .filter(|d| d.is_finite() && *d > 0.0)
        .map_or(effective_spacing_mm * 1.5 + 2.0, |d| d * 1.5 + 2.0);
    let mut shared_tab_pairs: Vec<SheetNestSharedTabPair> = Vec::new();
    for i in 0..placed.len() {
        for j in (i + 1)..placed.len() {
            let a = &placed[i];
            let b = &placed[j];
            if a.aabb.max.x + shared_gap_threshold < b.aabb.min.x
                || b.aabb.max.x + shared_gap_threshold < a.aabb.min.x
                || a.aabb.max.y + shared_gap_threshold < b.aabb.min.y
                || b.aabb.max.y + shared_gap_threshold < a.aabb.min.y
            {
                continue;
            }
            let gap = shapes_distance_2d(&a.rings, &b.rings);
            if gap <= shared_gap_threshold + 1e-4 {
                shared_tab_pairs.push(SheetNestSharedTabPair {
                    part_a: placed_records[i].part_key.clone(),
                    part_b: placed_records[j].part_key.clone(),
                    gap_mm: gap,
                });
            }
        }
    }

    let unplaced_overflow: Vec<SheetNestOverflow> = overflow_counts
        .into_iter()
        .map(|(part, unplaced_count)| SheetNestOverflow {
            part,
            unplaced_count,
            reason: format!(
                "exceeds usable sheet interior ({:.2} x {:.2} mm after {:.2} mm margin and {:.2} mm spacing)",
                usable_max_x - usable_min_x,
                usable_max_y - usable_min_y,
                spec.border_margin_mm,
                effective_spacing_mm
            ),
        })
        .collect();

    let sheet_area = spec.sheet_width_mm * spec.sheet_height_mm;
    let utilization_pct = if sheet_area > 1e-9 {
        (100.0 * total_placed_area / sheet_area).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let used_bounds_xy_mm = if used_bounds.is_valid() {
        Some([
            [used_bounds.min.x, used_bounds.min.y],
            [used_bounds.max.x, used_bounds.max.y],
        ])
    } else {
        None
    };

    // 7. Commit atomically to `project.setups[setup_idx]`.
    let setup = &mut project.setups[setup_idx];
    setup.part_placements = new_placements;
    setup.model_transform = SetupModelTransform::IDENTITY;
    setup.sheet_nest = Some(spec.clone());

    let stock_synced = if spec.sync_stock {
        let (dx, dy) = if used_bounds.is_valid() {
            (used_bounds.min.x, used_bounds.min.y)
        } else {
            (0.0, 0.0)
        };
        let sheet_z = if max_placed_z > 1e-4 {
            max_placed_z
        } else {
            max_requested_z_height.max(1.0)
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(spec.sheet_width_mm),
            depth_y: ParamLength::from_mm(spec.sheet_height_mm),
            height_z: ParamLength::from_mm(sheet_z),
            xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
                dx: ParamLength::from_mm(clean_scalar(dx)),
                dy: ParamLength::from_mm(clean_scalar(dy)),
            },
            z_align: FixedBoxZAlign::OffsetFromBottom {
                bottom_allowance: ParamLength::from_mm(0.0),
            },
        };
        true
    } else {
        false
    };

    project.mark_setup_and_carryover_dependents_dirty(setup_idx);

    Ok(SheetNestReport {
        setup_id,
        sheet_width_mm: spec.sheet_width_mm,
        sheet_height_mm: spec.sheet_height_mm,
        border_margin_mm: spec.border_margin_mm,
        effective_spacing_mm,
        requested_count,
        placed_count: placed_records.len(),
        placed_instances: placed_records,
        unplaced_overflow,
        utilization_pct,
        used_bounds_xy_mm,
        stock_synced,
        shared_tab_pairs,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{ModelEntry, bundle::compose_setup_cad_document};
    use chip_cad::{MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, TriangleMeshBody};
    use chip_cam::{
        GrainDirectionRule, Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot,
    };
    use chip_math::{Aabb3, DVec3, DisplayUnit};

    fn make_box_cad(name: &str, min: [f64; 3], max: [f64; 3]) -> CadDocument {
        let vertices_mm = vec![
            DVec3::new(min[0], min[1], min[2]),
            DVec3::new(max[0], min[1], min[2]),
            DVec3::new(max[0], max[1], min[2]),
            DVec3::new(min[0], max[1], min[2]),
            DVec3::new(min[0], min[1], max[2]),
            DVec3::new(max[0], min[1], max[2]),
            DVec3::new(max[0], max[1], max[2]),
            DVec3::new(min[0], max[1], max[2]),
        ];
        let tris = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let triangles = tris
            .into_iter()
            .map(|indices| {
                let a = vertices_mm[indices[0] as usize];
                let b = vertices_mm[indices[1] as usize];
                let c = vertices_mm[indices[2] as usize];
                MeshTriangle {
                    indices,
                    normal: (b - a).cross(c - a).normalize_or_zero(),
                    aabb: Aabb3::from_points([a, b, c]),
                }
            })
            .collect();
        let mesh = TriangleMeshBody {
            id: BodyId(0),
            name: name.to_string(),
            format: MeshFormat::StlAscii,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm,
            triangles,
            aabb_mm: Aabb3::new(DVec3::from_array(min), DVec3::from_array(max)),
            diagnostics: MeshDiagnostics {
                raw_triangle_count: 12,
                valid_triangle_count: 12,
                degenerate_triangles_removed: 0,
                welded_vertex_count: 8,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: (max[0] - min[0]) * (max[1] - min[1]) * (max[2] - min[2]),
            },
        };
        CadDocument::from_mesh(format!("{name}.stl"), mesh)
    }

    /// Extruded concave L-bracket `[0,60]x[0,60]` minus `[20,60]x[20,60]`, height `10 mm`.
    fn make_l_bracket_cad(name: &str) -> CadDocument {
        // 6-vertex CCW L-polygon extruded from z=0 to z=10
        let poly = [
            DVec2::new(0.0, 0.0),
            DVec2::new(60.0, 0.0),
            DVec2::new(60.0, 20.0),
            DVec2::new(20.0, 20.0),
            DVec2::new(20.0, 60.0),
            DVec2::new(0.0, 60.0),
        ];
        let mut vertices_mm = Vec::with_capacity(12);
        for p in &poly {
            vertices_mm.push(DVec3::new(p.x, p.y, 0.0));
        }
        for p in &poly {
            vertices_mm.push(DVec3::new(p.x, p.y, 10.0));
        }
        // Top cap triangles (CCW looking from +Z) and bottom cap triangles (CW looking from +Z)
        let top_tris: &[[u32; 3]] = &[[6, 7, 8], [6, 8, 9], [6, 9, 10], [6, 10, 11]];
        let bot_tris: &[[u32; 3]] = &[[0, 2, 1], [0, 3, 2], [0, 4, 3], [0, 5, 4]];
        let mut tris: Vec<[u32; 3]> = Vec::new();
        tris.extend_from_slice(top_tris);
        tris.extend_from_slice(bot_tris);
        for i in 0..6u32 {
            let j = (i + 1) % 6;
            tris.push([i, j, j + 6]);
            tris.push([i, j + 6, i + 6]);
        }
        let triangles = tris
            .into_iter()
            .map(|indices| {
                let a = vertices_mm[indices[0] as usize];
                let b = vertices_mm[indices[1] as usize];
                let c = vertices_mm[indices[2] as usize];
                MeshTriangle {
                    indices,
                    normal: (b - a).cross(c - a).normalize_or_zero(),
                    aabb: Aabb3::from_points([a, b, c]),
                }
            })
            .collect();
        let mesh = TriangleMeshBody {
            id: BodyId(0),
            name: name.to_string(),
            format: MeshFormat::StlAscii,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm,
            triangles,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(60.0, 60.0, 10.0)),
            diagnostics: MeshDiagnostics {
                raw_triangle_count: 20,
                valid_triangle_count: 20,
                degenerate_triangles_removed: 0,
                welded_vertex_count: 12,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: 20000.0,
            },
        };
        CadDocument::from_mesh(format!("{name}.stl"), mesh)
    }

    fn make_multi_part_project() -> (ProjectDocument, BTreeMap<String, CadDocument>) {
        let mut proj = ProjectDocument::new("nest-test");
        proj.models
            .push(ModelEntry::new("plate_a", "plate_a.stl", "0".repeat(64)));
        proj.models
            .push(ModelEntry::new("plate_b", "plate_b.stl", "1".repeat(64)));
        let mut setup = Setup::new("setup_1", "Sheet Setup", WorkOffsetSlot::G54);
        let mut op = Operation::new("op_1", "Outer Profile", OperationKind::Contour2D);
        op.runtime_status = OperationStatus::Clean;
        setup.operations.push(op);
        proj.setups = vec![setup];

        let mut cads = BTreeMap::new();
        cads.insert(
            "plate_a".to_string(),
            make_box_cad("PlateA", [0.0, 0.0, 0.0], [60.0, 30.0, 12.0]),
        );
        cads.insert(
            "plate_b".to_string(),
            make_box_cad("PlateB", [0.0, 0.0, 0.0], [40.0, 25.0, 12.0]),
        );
        (proj, cads)
    }

    #[test]
    fn nests_multi_part_quantities_with_margin_tool_clearance_and_stock_sync() {
        let (mut proj, cads) = make_multi_part_project();
        let spec = SheetNestSpec {
            sheet_width_mm: 220.0,
            sheet_height_mm: 120.0,
            border_margin_mm: 10.0,
            part_spacing_mm: 4.0,
            tool_diameter_mm: Some(6.0),
            grain_rule: GrainDirectionRule::Locked0,
            allow_mirror: false,
            sync_stock: true,
            quantities: vec![
                SheetNestQuantity {
                    part: PartSelector::whole_model("plate_a"),
                    quantity: 2,
                },
                SheetNestQuantity {
                    part: PartSelector::whole_model("plate_b"),
                    quantity: 2,
                },
            ],
        };

        let report = nest_setup_sheet(&mut proj, 0, &cads, &spec).unwrap();
        assert_eq!(report.requested_count, 4);
        assert_eq!(report.placed_count, 4);
        assert!(report.unplaced_overflow.is_empty());
        assert!((report.effective_spacing_mm - 6.0).abs() < 1e-6);
        assert!(report.stock_synced);
        assert!(report.utilization_pct > 15.0 && report.utilization_pct <= 100.0);
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        // Verify every placed part fits inside [10, 210] x [10, 110] and maintains >= 6.0 mm clearance.
        for rec in &report.placed_instances {
            assert!(rec.bounds_min_xy_mm[0] >= 10.0 - 1e-4);
            assert!(rec.bounds_min_xy_mm[1] >= 10.0 - 1e-4);
            assert!(rec.bounds_max_xy_mm[0] <= 210.0 + 1e-4);
            assert!(rec.bounds_max_xy_mm[1] <= 110.0 + 1e-4);
            assert!((rec.rotate_z_deg - 0.0).abs() < 1e-6);
        }
        for i in 0..report.placed_instances.len() {
            for j in (i + 1)..report.placed_instances.len() {
                let a = &report.placed_instances[i];
                let b = &report.placed_instances[j];
                let gap_x = (b.bounds_min_xy_mm[0] - a.bounds_max_xy_mm[0])
                    .max(a.bounds_min_xy_mm[0] - b.bounds_max_xy_mm[0])
                    .max(0.0);
                let gap_y = (b.bounds_min_xy_mm[1] - a.bounds_max_xy_mm[1])
                    .max(a.bounds_min_xy_mm[1] - b.bounds_max_xy_mm[1])
                    .max(0.0);
                let sep = gap_x.hypot(gap_y);
                assert!(
                    sep >= 6.0 - 1e-3,
                    "parts {} and {} clearance {:.4} mm < 6.0 mm",
                    a.part_key,
                    b.part_key,
                    sep
                );
            }
        }

        // Verify composed CAD & synced FixedBox stock match sheet dimensions exactly!
        let composed = compose_setup_cad_document(&proj, 0, &cads).unwrap();
        let resolved = proj.setups[0]
            .resolve_with_sketches(&composed.doc, &proj.sketches, DisplayUnit::Millimeter)
            .unwrap();
        let stock_sz = resolved.stock.aabb_wcs().size();
        assert!((stock_sz.x - 220.0).abs() < 1e-3);
        assert!((stock_sz.y - 120.0).abs() < 1e-3);
        assert!((stock_sz.z - 12.0).abs() < 1e-3);
    }

    #[test]
    fn true_shape_concave_l_brackets_interlock_tightly_without_overlap() {
        let mut proj = ProjectDocument::new("l-bracket-nest");
        proj.models
            .push(ModelEntry::new("lbr", "lbr.stl", "2".repeat(64)));
        proj.setups = vec![Setup::new("setup_1", "Sheet", WorkOffsetSlot::G54)];
        let mut cads = BTreeMap::new();
        cads.insert("lbr".to_string(), make_l_bracket_cad("LBracket"));

        // Two 60x60 L-brackets (20mm arms) with 6mm spacing need 60+20+6=86mm usable to interlock,
        // versus 60+6+60=126mm usable side-by-side; a 100x100 sheet (90x90 usable) forces true
        // concave interlocking via 180° rotation!
        let spec = SheetNestSpec {
            sheet_width_mm: 100.0,
            sheet_height_mm: 100.0,
            border_margin_mm: 5.0,
            part_spacing_mm: 6.0,
            tool_diameter_mm: Some(6.0),
            grain_rule: GrainDirectionRule::GrainParallel0Or180,
            allow_mirror: false,
            sync_stock: true,
            quantities: vec![SheetNestQuantity {
                part: PartSelector::whole_model("lbr"),
                quantity: 2,
            }],
        };

        let rep = nest_setup_sheet(&mut proj, 0, &cads, &spec).unwrap();
        assert_eq!(
            rep.placed_count, 2,
            "concave L-brackets must interlock to fit 2 inside 95x95 sheet (overflow={:?})",
            rep.unplaced_overflow
        );
        assert!(rep.unplaced_overflow.is_empty());
        // One of the two L-brackets must be rotated 180° to interlock!
        let angles: Vec<f64> = rep
            .placed_instances
            .iter()
            .map(|r| r.rotate_z_deg)
            .collect();
        assert!(
            angles.iter().any(|&a| (a - 180.0).abs() < 1e-4),
            "expected 180° interlocked orientation, got {angles:?}"
        );
    }

    #[test]
    fn grain_direction_rules_restrict_orientations_and_output_is_deterministic() {
        let (mut proj, cads) = make_multi_part_project();
        // Sheet 90 x 110 with 5mm margin => usable 80 x 100.
        // Plate A is 60x30. Under Orthogonal90 or FreeAngleStep it can rotate; every rule must
        // strictly stay within its allowed candidate angles.
        let rules = [
            GrainDirectionRule::Locked0,
            GrainDirectionRule::GrainParallel0Or180,
            GrainDirectionRule::Orthogonal90,
            GrainDirectionRule::FreeAngleStep { step_deg: 30.0 },
        ];
        for rule in rules {
            let allowed = rule.candidate_angles_deg();
            let spec = SheetNestSpec {
                sheet_width_mm: 180.0,
                sheet_height_mm: 100.0,
                border_margin_mm: 5.0,
                part_spacing_mm: 6.0,
                tool_diameter_mm: Some(6.0),
                grain_rule: rule,
                allow_mirror: false,
                sync_stock: false,
                quantities: Vec::new(),
            };
            let rep_a = nest_setup_sheet(&mut proj, 0, &cads, &spec).unwrap();
            let rep_b = nest_setup_sheet(&mut proj, 0, &cads, &spec).unwrap();
            assert_eq!(
                rep_a, rep_b,
                "sheet nesting must be deterministic for {rule:?}"
            );
            assert_eq!(rep_a.placed_count, 2);
            for inst in &rep_a.placed_instances {
                assert!(
                    allowed
                        .iter()
                        .any(|&a| (a - inst.rotate_z_deg).abs() < 1e-6),
                    "angle {} not in allowed {:?} for rule {:?}",
                    inst.rotate_z_deg,
                    allowed,
                    rule
                );
            }
        }
    }

    #[test]
    fn overflow_reports_unplaced_parts_and_invalid_specs_never_mutate_project() {
        let (mut proj, cads) = make_multi_part_project();
        // Tiny sheet fits at most 1 of 4 requested 60x30 plates
        let small_spec = SheetNestSpec {
            sheet_width_mm: 80.0,
            sheet_height_mm: 50.0,
            border_margin_mm: 5.0,
            part_spacing_mm: 6.0,
            tool_diameter_mm: Some(6.0),
            grain_rule: GrainDirectionRule::Locked0,
            allow_mirror: false,
            sync_stock: false,
            quantities: vec![SheetNestQuantity {
                part: PartSelector::whole_model("plate_a"),
                quantity: 4,
            }],
        };
        let rep = nest_setup_sheet(&mut proj, 0, &cads, &small_spec).unwrap();
        assert_eq!(rep.requested_count, 4);
        assert_eq!(rep.placed_count, 1);
        assert_eq!(rep.unplaced_overflow.len(), 1);
        assert_eq!(rep.unplaced_overflow[0].unplaced_count, 3);

        let before_placements = proj.setups[0].part_placements.clone();
        let before_nest = proj.setups[0].sheet_nest.clone();

        // Reject non-positive sheet width
        let bad_width = SheetNestSpec {
            sheet_width_mm: 0.0,
            ..small_spec.clone()
        };
        assert!(nest_setup_sheet(&mut proj, 0, &cads, &bad_width).is_err());

        // Reject zero effective tool/part spacing
        let bad_spacing = SheetNestSpec {
            part_spacing_mm: 0.0,
            tool_diameter_mm: Some(0.0),
            ..small_spec.clone()
        };
        assert!(nest_setup_sheet(&mut proj, 0, &cads, &bad_spacing).is_err());

        // Reject negative spacing
        let neg_spacing = SheetNestSpec {
            part_spacing_mm: -2.0,
            tool_diameter_mm: None,
            ..small_spec
        };
        assert!(nest_setup_sheet(&mut proj, 0, &cads, &neg_spacing).is_err());

        assert_eq!(proj.setups[0].part_placements, before_placements);
        assert_eq!(proj.setups[0].sheet_nest, before_nest);
    }
}
