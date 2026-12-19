//! Shared holding-tab bridge detection, anchor merging, and seam rotation for multi-part nested
//! `Contour2D` profiling (`crates/chip-cam/src/strategies/shared_tabs.rs`).
//!
//! When closely spaced adjacent nested contours face each other across a gap `<= max_gap_mm`,
//! standard independent holding tabs can be severed by the neighboring contour's pass. This module
//! detects opposing parallel wall pairs, aligns synchronized tab centers `(P_a, P_b)` across the
//! shared bridge midline, rotates closed-contour seams away from every tab span (preferring
//! exterior edges open to the sheet margin), and tags emitted `TabMarker3D` markers with
//! `is_shared_bridge = true`.

use chip_geom2d::{PocketRegion2D, RegionSet2D, point_to_segment_dist_2d};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, closest_point_on_segment_2d};

use crate::params::{HoldingTabsConfig, TabPlacementMode};

/// Synchronized shared holding-tab bridge connecting two closely spaced opposing contours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharedTabBridge {
    pub contour_a: usize,
    pub s_norm_a: f64,
    pub point_a: DVec2,
    pub contour_b: usize,
    pub s_norm_b: f64,
    pub point_b: DVec2,
    pub bridge_mid_xy: DVec2,
    pub tangent_xy: DVec2,
    pub gap_mm: f64,
}

/// Unified per-contour tab anchor (either a synchronized shared bridge or a standard exterior tab).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContourTabAnchor {
    pub s_norm: f64,
    pub point_on_contour: DVec2,
    pub marker_center_xy: DVec2,
    pub tangent_xy: DVec2,
    pub is_shared_bridge: bool,
    /// `true` for regular tabs and the primary side (`contour_a < contour_b`) of a shared bridge;
    /// `false` for the secondary side (`contour_b`) so each physical bridge emits one canonical
    /// `TabMarker3D` while both contours lift symmetrically over it.
    pub emit_marker: bool,
}

#[derive(Debug, Clone, Copy)]
struct ContourEdgeSpan {
    start: DVec2,
    end: DVec2,
    mid: DVec2,
    dir: DVec2,
    len: f64,
    outward_normal: DVec2,
    start_s_mm: f64,
}

fn extract_contour_edges(
    poly: &ArcPolyline2D,
    base_sign: f64,
    min_arc_r: f64,
) -> Vec<ContourEdgeSpan> {
    let mut edges = Vec::new();
    let mut accum_s = 0.0_f64;

    for seg in &poly.segments {
        let seg_len = seg.length();
        match *seg {
            ArcSegment2D::Line { start, end } => {
                if seg_len > 1e-4 {
                    let dir = (end - start) / seg_len;
                    let outward = if base_sign >= 0.0 {
                        DVec2::new(-dir.y, dir.x)
                    } else {
                        DVec2::new(dir.y, -dir.x)
                    };
                    edges.push(ContourEdgeSpan {
                        start,
                        end,
                        mid: 0.5 * (start + end),
                        dir,
                        len: seg_len,
                        outward_normal: outward,
                        start_s_mm: accum_s,
                    });
                }
            }
            ArcSegment2D::Arc { radius, .. } if radius >= min_arc_r && seg_len > 1.0 => {
                let steps = ((seg_len / (radius * 0.25)).ceil() as usize).clamp(2, 16);
                let mut prev = seg.start();
                for k in 1..=steps {
                    let t = k as f64 / steps as f64;
                    if let Some((pt, _)) = seg.eval_at(t) {
                        let d = pt - prev;
                        let l = d.length();
                        if l > 1e-4 {
                            let dir = d / l;
                            let outward = if base_sign >= 0.0 {
                                DVec2::new(-dir.y, dir.x)
                            } else {
                                DVec2::new(dir.y, -dir.x)
                            };
                            edges.push(ContourEdgeSpan {
                                start: prev,
                                end: pt,
                                mid: 0.5 * (prev + pt),
                                dir,
                                len: l,
                                outward_normal: outward,
                                start_s_mm: accum_s + seg_len * ((k - 1) as f64 / steps as f64),
                            });
                            prev = pt;
                        }
                    }
                }
            }
            ArcSegment2D::Arc { .. } => {}
        }
        accum_s += seg_len;
    }

    edges
}

/// Returns the effective maximum wall-to-wall gap (`mm`) for shared holding-tab pairing.
#[inline]
pub fn effective_shared_tab_max_gap_mm(tabs: &HoldingTabsConfig, tool_d: f64) -> f64 {
    match tabs.shared_tab_max_gap_mm.as_ref() {
        Some(p) if p.value_mm.is_finite() && p.value_mm >= 0.0 => p.value_mm,
        _ => tool_d.max(0.1) * 1.5 + 2.0,
    }
}

/// Detects opposing parallel outer-contour segment pairs across adjacent closed contours separated
/// by `<= max_gap_mm` and returns deterministic synchronized [`SharedTabBridge`] pairs.
pub fn detect_shared_tab_bridges(
    contours: &[(&ArcPolyline2D, f64)],
    tabs: &HoldingTabsConfig,
    tool_d: f64,
) -> Vec<SharedTabBridge> {
    if !tabs.enabled || !tabs.shared_tabs || contours.len() < 2 {
        return Vec::new();
    }
    let max_gap_mm = effective_shared_tab_max_gap_mm(tabs, tool_d);
    if !max_gap_mm.is_finite() || max_gap_mm <= 1e-3 {
        return Vec::new();
    }
    let tab_width = tabs.width.value_mm.max(0.5);
    let min_arc_r = 2.0 * tool_d.max(0.1);

    let aabbs: Vec<chip_math::Aabb2> = contours.iter().map(|(p, _)| p.exact_aabb()).collect();
    let perims: Vec<f64> = contours.iter().map(|(p, _)| p.perimeter()).collect();
    let regions: Vec<Option<PocketRegion2D>> = contours
        .iter()
        .map(|(p, _)| {
            if p.closed && p.signed_area().abs() > 1e-4 {
                Some(PocketRegion2D::new(p.ensure_orientation(true), Vec::new()))
            } else {
                None
            }
        })
        .collect();
    let all_edges: Vec<Vec<ContourEdgeSpan>> = contours
        .iter()
        .map(|(p, sign)| {
            if p.closed && *sign != 0.0 {
                extract_contour_edges(p, *sign, min_arc_r)
            } else {
                Vec::new()
            }
        })
        .collect();

    let mut bridges: Vec<SharedTabBridge> = Vec::new();
    let gap_tol = 0.05;
    let dedup_dist = (tab_width + tool_d).max(2.0);

    for i in 0..contours.len() {
        if all_edges[i].is_empty() || perims[i] <= 1e-3 || !aabbs[i].is_valid() {
            continue;
        }
        let poly_a = contours[i].0;
        let perim_a = perims[i];

        for j in (i + 1)..contours.len() {
            if all_edges[j].is_empty() || perims[j] <= 1e-3 || !aabbs[j].is_valid() {
                continue;
            }
            // Fast AABB reject inflated by `max_gap_mm + gap_tol`
            if aabbs[i].max.x + max_gap_mm + gap_tol < aabbs[j].min.x
                || aabbs[j].max.x + max_gap_mm + gap_tol < aabbs[i].min.x
                || aabbs[i].max.y + max_gap_mm + gap_tol < aabbs[j].min.y
                || aabbs[j].max.y + max_gap_mm + gap_tol < aabbs[i].min.y
            {
                continue;
            }
            let poly_b = contours[j].0;
            let perim_b = perims[j];

            let mut pair_bridges: Vec<(f64, SharedTabBridge)> = Vec::new();

            for ea in &all_edges[i] {
                for eb in &all_edges[j] {
                    // 1. Outward normals must point directly toward each other (opposing walls)
                    if ea.outward_normal.dot(eb.outward_normal) > -0.85 {
                        continue;
                    }
                    // 2. Wall B must lie in front of wall A's outward normal within `max_gap_mm`
                    let perp = (eb.mid - ea.mid).dot(ea.outward_normal);
                    if perp < -1e-3 || perp > max_gap_mm + gap_tol {
                        continue;
                    }
                    // 3. Longitudinal overlap interval along `ea.dir`
                    let tb0 = (eb.start - ea.start).dot(ea.dir);
                    let tb1 = (eb.end - ea.start).dot(ea.dir);
                    let ov_lo = 0.0_f64.max(tb0.min(tb1));
                    let ov_hi = ea.len.min(tb0.max(tb1));
                    let ov_len = ov_hi - ov_lo;
                    let min_overlap = (0.5 * tab_width).max(0.5);
                    if ov_len < min_overlap {
                        continue;
                    }

                    let n_bridges = match &tabs.placement {
                        TabPlacementMode::Automatic {
                            by_spacing: true,
                            target_spacing,
                            ..
                        } if target_spacing.value_mm > 1.0 => {
                            ((ov_len / target_spacing.value_mm).floor() as usize).clamp(1, 8)
                        }
                        _ => {
                            if ov_len >= 2.5 * (tab_width + tool_d) && ov_len >= 80.0 {
                                2
                            } else {
                                1
                            }
                        }
                    };

                    for b_idx in 0..n_bridges {
                        let frac = (b_idx as f64 + 0.5) / (n_bridges as f64);
                        let t_m = ov_lo + frac * ov_len;
                        let p_a = ea.start + ea.dir * t_m;
                        let p_b = closest_point_on_segment_2d(p_a, eb.start, eb.end);
                        let delta = p_b - p_a;
                        let gap = delta.length();
                        if gap <= 1e-3 || gap > max_gap_mm + gap_tol {
                            continue;
                        }
                        if (delta / gap).dot(ea.outward_normal) < 0.85 {
                            continue;
                        }
                        let bridge_mid = 0.5 * (p_a + p_b);

                        // Ensure no third contour blocks the gap between `p_a` and `p_b`
                        let occluded = regions.iter().enumerate().any(|(k, opt_reg)| {
                            k != i
                                && k != j
                                && opt_reg
                                    .as_ref()
                                    .is_some_and(|r| r.contains_interior_point(bridge_mid))
                        });
                        if occluded {
                            continue;
                        }

                        let Some(proj_b) = poly_b.project_point(p_b) else {
                            continue;
                        };
                        let s_a = ((ea.start_s_mm + t_m) / perim_a).rem_euclid(1.0);
                        let s_b = (proj_b.s_mm / perim_b).rem_euclid(1.0);
                        let s_a_proj = poly_a
                            .project_point(p_a)
                            .map_or(s_a, |pr| (pr.s_mm / perim_a).rem_euclid(1.0));

                        pair_bridges.push((
                            ov_len,
                            SharedTabBridge {
                                contour_a: i,
                                s_norm_a: s_a_proj,
                                point_a: p_a,
                                contour_b: j,
                                s_norm_b: s_b,
                                point_b: p_b,
                                bridge_mid_xy: bridge_mid,
                                tangent_xy: ea.dir,
                                gap_mm: gap,
                            },
                        ));
                    }
                }
            }

            // Sort longest-overlap spans first and deduplicate bridges close to one another.
            pair_bridges.sort_by(|a, b| {
                b.0.total_cmp(&a.0)
                    .then_with(|| a.1.bridge_mid_xy.x.total_cmp(&b.1.bridge_mid_xy.x))
                    .then_with(|| a.1.bridge_mid_xy.y.total_cmp(&b.1.bridge_mid_xy.y))
            });
            let mut kept_pair: Vec<SharedTabBridge> = Vec::new();
            for (_, br) in pair_bridges {
                let too_close = kept_pair
                    .iter()
                    .any(|ex| ex.bridge_mid_xy.distance(br.bridge_mid_xy) < dedup_dist);
                if !too_close {
                    kept_pair.push(br);
                }
            }
            bridges.extend(kept_pair);
        }
    }

    bridges
}

/// Merges synchronized shared bridges for `contour_idx` with standard per-contour tabs, ensuring
/// shared bridges take priority and never collide with an offset auto tab on the same wall.
pub fn merge_contour_tabs(
    contour_idx: usize,
    src_poly: &ArcPolyline2D,
    standard_s_norms: &[f64],
    bridges: &[SharedTabBridge],
    tab_width_mm: f64,
    tool_r: f64,
) -> Vec<ContourTabAnchor> {
    let perim = src_poly.perimeter();
    if perim <= 1e-4 {
        return Vec::new();
    }

    let mut anchors: Vec<ContourTabAnchor> = Vec::new();
    for br in bridges {
        if br.contour_a == contour_idx {
            anchors.push(ContourTabAnchor {
                s_norm: br.s_norm_a,
                point_on_contour: br.point_a,
                marker_center_xy: br.bridge_mid_xy,
                tangent_xy: br.tangent_xy,
                is_shared_bridge: true,
                emit_marker: true,
            });
        } else if br.contour_b == contour_idx {
            anchors.push(ContourTabAnchor {
                s_norm: br.s_norm_b,
                point_on_contour: br.point_b,
                marker_center_xy: br.bridge_mid_xy,
                tangent_xy: br.tangent_xy,
                is_shared_bridge: true,
                emit_marker: false,
            });
        }
    }

    let min_sep_arc = tab_width_mm + 2.0 * tool_r + 2.0;
    let min_sep_xy = tab_width_mm + 2.0 * tool_r + 2.0;
    let shared_count = anchors.len();

    for &sn in standard_s_norms {
        let Some((pt, tan)) = src_poly.sample_at_fraction(sn) else {
            continue;
        };
        let s_mm = sn.rem_euclid(1.0) * perim;
        let collides_shared = anchors[..shared_count].iter().any(|sh| {
            let sh_s = sh.s_norm.rem_euclid(1.0) * perim;
            let ds = (s_mm - sh_s).abs();
            let circ_ds = ds.min(perim - ds);
            circ_ds < min_sep_arc || pt.distance(sh.point_on_contour) < min_sep_xy
        });
        if !collides_shared {
            anchors.push(ContourTabAnchor {
                s_norm: sn.rem_euclid(1.0),
                point_on_contour: pt,
                marker_center_xy: pt,
                tangent_xy: tan.normalize_or_zero(),
                is_shared_bridge: false,
                emit_marker: true,
            });
        }
    }

    anchors
}

/// Minimum distance from 2D point `pt` to any segment of `poly`.
fn min_dist_to_polyline(pt: DVec2, poly: &ArcPolyline2D) -> f64 {
    let mut best = f64::INFINITY;
    for seg in &poly.segments {
        let d = match *seg {
            ArcSegment2D::Line { start, end } => point_to_segment_dist_2d(pt, start, end),
            ArcSegment2D::Arc { .. } => {
                let mut m = f64::INFINITY;
                for k in 0..=4 {
                    if let Some((p, _)) = seg.eval_at(k as f64 * 0.25) {
                        m = m.min(pt.distance(p));
                    }
                }
                m
            }
        };
        if d < best {
            best = d;
        }
    }
    best
}

/// Rotates a closed offset contour's seam (`s = 0`) strictly outside every tab span (both shared
/// and standard), strongly preferring exterior segments away from neighboring contours so
/// seam-clamping never desynchronizes shared tab pairs and lead-in/out never enters a shared gap.
pub fn shift_seam_away_from_tabs(
    poly: &ArcPolyline2D,
    tab_anchor_pts: &[DVec2],
    other_contours: &[&ArcPolyline2D],
    min_tab_clearance_mm: f64,
    tool_d: f64,
) -> ArcPolyline2D {
    if !poly.closed || poly.segments.is_empty() {
        return poly.clone();
    }
    let perim = poly.perimeter();
    if perim <= 1e-4 {
        return poly.clone();
    }

    let mut tab_s: Vec<f64> = tab_anchor_pts
        .iter()
        .filter_map(|&pt| poly.project_point(pt).map(|pr| pr.s_mm.rem_euclid(perim)))
        .collect();
    tab_s.sort_by(f64::total_cmp);

    // Build candidate seam positions: segment midpoints (plus quarter points on long segments)
    // and midpoints of every circular gap between consecutive tabs.
    let mut candidates: Vec<(f64, f64)> = Vec::with_capacity(poly.segments.len() * 2 + tab_s.len());
    let mut accum = 0.0_f64;
    for seg in &poly.segments {
        let len = seg.length();
        if len > 1e-4 {
            candidates.push((accum + 0.5 * len, len));
            if len >= 20.0 {
                candidates.push((accum + 0.25 * len, len * 0.5));
                candidates.push((accum + 0.75 * len, len * 0.5));
            }
        }
        accum += len;
    }
    if tab_s.len() >= 2 {
        for k in 0..tab_s.len() {
            let a = tab_s[k];
            let b = if k + 1 < tab_s.len() {
                tab_s[k + 1]
            } else {
                tab_s[0] + perim
            };
            let mid = (0.5 * (a + b)).rem_euclid(perim);
            candidates.push((mid, (b - a).max(0.0)));
        }
    } else if let Some(&t0) = tab_s.first() {
        candidates.push(((t0 + 0.5 * perim).rem_euclid(perim), 0.5 * perim));
    }

    let exterior_thresh = tool_d.max(1.0) * 1.5 + 3.0;
    let mut best_s = 0.0_f64;
    let mut best_key: (u8, u8, f64, f64) = (0, 0, -1.0, -1.0);

    for (cand_s, span_len) in candidates {
        let d_tab = if tab_s.is_empty() {
            0.5 * perim
        } else {
            tab_s
                .iter()
                .map(|&ts| {
                    let diff = (cand_s - ts).abs();
                    diff.min(perim - diff)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let d_other = if other_contours.is_empty() {
            exterior_thresh + 10.0
        } else if let Some((pt, _)) = poly.eval_at_distance(cand_s) {
            other_contours
                .iter()
                .map(|oc| min_dist_to_polyline(pt, oc))
                .fold(f64::INFINITY, f64::min)
        } else {
            0.0
        };

        let clear_of_tabs = u8::from(d_tab >= min_tab_clearance_mm);
        let is_exterior = u8::from(d_other >= exterior_thresh);
        let primary_score = d_tab.min(25.0) + d_other.min(20.0);
        let key = (clear_of_tabs, is_exterior, primary_score, span_len);

        if key.0 > best_key.0
            || (key.0 == best_key.0 && key.1 > best_key.1)
            || (key.0 == best_key.0
                && key.1 == best_key.1
                && (key.2 > best_key.2 + 1e-4
                    || ((key.2 - best_key.2).abs() <= 1e-4 && key.3 > best_key.3)))
        {
            best_key = key;
            best_s = cand_s;
        }
    }

    poly.rotate_closed_seam(best_s)
}

/// Builds a 2D lead-in/lead-out keepout region covering neighboring contours (dilated by
/// `tool_r + radial_leave - 1e-3`) so lead arcs on densely nested parts never gouge adjacent parts.
pub fn build_neighbor_lead_keepout(
    other_contours: &[&ArcPolyline2D],
    tool_r: f64,
    radial_leave: f64,
) -> Option<RegionSet2D> {
    if other_contours.is_empty() {
        return None;
    }
    let dilate = (tool_r + radial_leave.max(0.0) - 0.02).max(0.05);
    let mut regions = Vec::with_capacity(other_contours.len());
    for poly in other_contours {
        if poly.closed && poly.signed_area().abs() > 1e-4 {
            regions.push(PocketRegion2D::new(
                poly.ensure_orientation(true),
                Vec::new(),
            ));
        }
    }
    if regions.is_empty() {
        return None;
    }
    let set = RegionSet2D::from_regions(regions).dilate_outward(dilate);
    if set.is_empty() { None } else { Some(set) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chip_math::ParamLength;

    fn rect_cw(x0: f64, y0: f64, x1: f64, y1: f64) -> ArcPolyline2D {
        let p0 = DVec2::new(x0, y0);
        let p1 = DVec2::new(x0, y1);
        let p2 = DVec2::new(x1, y1);
        let p3 = DVec2::new(x1, y0);
        ArcPolyline2D {
            segments: vec![
                ArcSegment2D::Line { start: p0, end: p1 },
                ArcSegment2D::Line { start: p1, end: p2 },
                ArcSegment2D::Line { start: p2, end: p3 },
                ArcSegment2D::Line { start: p3, end: p0 },
            ],
            closed: true,
        }
    }

    #[test]
    fn detects_opposing_bridge_between_adjacent_plates_and_ignores_distant_plates() {
        let a = rect_cw(10.0, 10.0, 50.0, 50.0);
        let b = rect_cw(57.0, 10.0, 97.0, 50.0); // 7.0 mm gap along x=[50, 57], y=[10, 50]
        let c = rect_cw(140.0, 10.0, 180.0, 50.0); // 43.0 mm gap -> out of range

        let tabs = HoldingTabsConfig {
            enabled: true,
            shared_tabs: true,
            width: ParamLength::from_mm(6.0),
            height: ParamLength::from_mm(2.0),
            ..HoldingTabsConfig::default()
        };

        let contours = [(&a, 1.0), (&b, 1.0), (&c, 1.0)];
        let bridges = detect_shared_tab_bridges(&contours, &tabs, 6.0);
        assert_eq!(
            bridges.len(),
            1,
            "expected exactly 1 shared bridge between A and B"
        );
        let br = bridges[0];
        assert_eq!(br.contour_a, 0);
        assert_eq!(br.contour_b, 1);
        assert!((br.gap_mm - 7.0).abs() < 1e-4);
        assert!((br.bridge_mid_xy.x - 53.5).abs() < 1e-4);
        assert!((br.bridge_mid_xy.y - 30.0).abs() < 1e-4);
    }

    #[test]
    fn seam_rotation_moves_seam_to_exterior_wall_far_from_shared_tab() {
        let a = rect_cw(10.0, 10.0, 50.0, 50.0);
        let b = rect_cw(57.0, 10.0, 97.0, 50.0);
        let shared_pt = DVec2::new(50.0, 30.0);
        let rotated = shift_seam_away_from_tabs(&a, &[shared_pt], &[&b], 10.0, 6.0);
        let (entry_pt, _) = rotated.sample_at_fraction(0.0).unwrap();
        assert!(
            entry_pt.distance(shared_pt) >= 10.0,
            "seam entry {entry_pt:?} must stay far from shared tab {shared_pt:?}"
        );
        // Must pick an exterior wall rather than the shared wall at x=50
        assert!(
            entry_pt.x < 49.0,
            "seam entry {entry_pt:?} should prefer an exterior wall away from neighbor B"
        );
    }
}
