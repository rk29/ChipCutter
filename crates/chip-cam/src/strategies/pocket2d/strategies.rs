use std::sync::atomic::{AtomicBool, Ordering};

use chip_geom2d::{
    OffsetRegionNode, PocketRegion2D, build_offset_region_tree, clip_scanline_to_region,
};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2};

use crate::{cl_data::MotionRole, wcs::CamError};

use super::{leads::is_chord_inside_region, rotate_seam_to_air_overhang};

/// 2D clearing pass produced by a [`PocketStrategy`] at a single Z level (`05-operations.md` §3).
#[derive(Debug, Clone)]
pub struct PocketSubpath2D {
    pub polyline: ArcPolyline2D,
    /// Optional collision-free sub-region from which a helical/linear entry should be computed
    /// when a stay-down transition from the previous pass is not possible.
    pub entry_region: Option<PocketRegion2D>,
    pub prefer_air_entry: bool,
    pub role: MotionRole,
}

/// Parameters supplied to [`PocketStrategy::generate_level_passes`] (`05-operations.md` §3).
/// Kept clean and strategy-neutral so constant-engagement Adaptive/Trochoidal clearing slots in seamlessly in v2.
#[derive(Debug, Clone, Copy)]
pub struct PocketEngagementParams {
    pub stepover_mm: f64,
    pub inside_out: bool,
    pub has_open_air_edges: bool,
}

/// Pluggable 2D pocket clearing strategy trait (`05-operations.md` §3).
pub trait PocketStrategy: Send + Sync {
    fn generate_level_passes(
        &self,
        eroded_region: &PocketRegion2D,
        raw_floor_outer_ccw: &ArcPolyline2D,
        engagement: &PocketEngagementParams,
        cancel: &AtomicBool,
    ) -> Result<Vec<PocketSubpath2D>, CamError>;
}

/// Strategy 1: **Contour-Parallel Offset** over an [`OffsetRegionNode`] tree (`05-operations.md` §3).
pub struct ContourParallelStrategy;

impl PocketStrategy for ContourParallelStrategy {
    fn generate_level_passes(
        &self,
        eroded_region: &PocketRegion2D,
        raw_floor_outer_ccw: &ArcPolyline2D,
        engagement: &PocketEngagementParams,
        cancel: &AtomicBool,
    ) -> Result<Vec<PocketSubpath2D>, CamError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(CamError::Cancelled);
        }
        let tree = build_offset_region_tree(eroded_region, engagement.stepover_mm, 256);
        let mut passes = Vec::new();
        if engagement.inside_out {
            collect_tree_inside_out(&tree, &mut passes, cancel)?;
        } else {
            collect_tree_outside_in(
                &tree,
                raw_floor_outer_ccw,
                engagement.has_open_air_edges,
                &mut passes,
                cancel,
            )?;
        }
        Ok(passes)
    }
}

fn collect_tree_inside_out(
    node: &OffsetRegionNode,
    out: &mut Vec<PocketSubpath2D>,
    cancel: &AtomicBool,
) -> Result<(), CamError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CamError::Cancelled);
    }
    let is_leaf = node.children.is_empty();
    for child in &node.children {
        collect_tree_inside_out(child, out, cancel)?;
    }

    out.push(PocketSubpath2D {
        polyline: node.region.outer_ccw.clone(),
        entry_region: if is_leaf {
            Some(node.region.clone())
        } else {
            None
        },
        prefer_air_entry: false,
        role: MotionRole::Cut,
    });
    for isl in &node.region.islands_cw {
        out.push(PocketSubpath2D {
            polyline: isl.clone(),
            entry_region: None,
            prefer_air_entry: false,
            role: MotionRole::Cut,
        });
    }
    Ok(())
}

fn collect_tree_outside_in(
    node: &OffsetRegionNode,
    raw_floor_outer_ccw: &ArcPolyline2D,
    has_open_air_edges: bool,
    out: &mut Vec<PocketSubpath2D>,
    cancel: &AtomicBool,
) -> Result<(), CamError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CamError::Cancelled);
    }
    let is_root_open = node.depth_index == 0 && has_open_air_edges;
    let outer_poly = if is_root_open {
        rotate_seam_to_air_overhang(&node.region.outer_ccw, raw_floor_outer_ccw)
    } else {
        node.region.outer_ccw.clone()
    };

    out.push(PocketSubpath2D {
        polyline: outer_poly,
        entry_region: if node.depth_index == 0 && !has_open_air_edges {
            Some(node.region.clone())
        } else {
            None
        },
        prefer_air_entry: is_root_open,
        role: MotionRole::Cut,
    });
    for isl in &node.region.islands_cw {
        out.push(PocketSubpath2D {
            polyline: isl.clone(),
            entry_region: None,
            prefer_air_entry: false,
            role: MotionRole::Cut,
        });
    }

    for child in &node.children {
        collect_tree_outside_in(child, raw_floor_outer_ccw, has_open_air_edges, out, cancel)?;
    }
    Ok(())
}

/// Signed clearance of `pt` outside `raw_outer_ccw` (`> 0` strictly outside, `< 0` inside).
fn signed_outside_clearance(pt: DVec2, raw_outer_ccw: &ArcPolyline2D) -> f64 {
    if raw_outer_ccw.segments.is_empty() {
        return 0.0;
    }
    let dist = raw_outer_ccw.distance_to_point(pt);
    if raw_outer_ccw.contains_point(pt) {
        -dist
    } else {
        dist
    }
}

/// Strategy 2: **Zig-Zag / Raster Clearing** + Boundary Cleanup (`05-operations.md` §3).
pub struct ZigZagPocketStrategy {
    pub pass_angle_deg: f64,
}

impl PocketStrategy for ZigZagPocketStrategy {
    fn generate_level_passes(
        &self,
        eroded_region: &PocketRegion2D,
        raw_floor_outer_ccw: &ArcPolyline2D,
        engagement: &PocketEngagementParams,
        cancel: &AtomicBool,
    ) -> Result<Vec<PocketSubpath2D>, CamError> {
        let aabb = eroded_region.exact_aabb();
        if !aabb.is_valid() {
            return Ok(Vec::new());
        }
        let angle = self.pass_angle_deg.to_radians();
        let u = DVec2::new(angle.cos(), angle.sin());
        let v = DVec2::new(-angle.sin(), angle.cos());

        let corners = [
            aabb.min,
            DVec2::new(aabb.max.x, aabb.min.y),
            aabb.max,
            DVec2::new(aabb.min.x, aabb.max.y),
        ];
        let mut u_min = f64::INFINITY;
        let mut u_max = f64::NEG_INFINITY;
        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for c in corners {
            u_min = u_min.min(c.dot(u));
            u_max = u_max.max(c.dot(u));
            v_min = v_min.min(c.dot(v));
            v_max = v_max.max(c.dot(v));
        }

        let step = engagement.stepover_mm.max(0.05);
        let span_v = (v_max - v_min).max(0.0);
        let n_lines = (span_v / step).ceil().max(1.0) as usize;
        let dv = if n_lines > 0 {
            span_v / (n_lines as f64)
        } else {
            0.0
        };

        let mut raw_segments: Vec<Vec<(DVec2, DVec2)>> = Vec::with_capacity(n_lines + 1);
        for i in 0..=n_lines {
            if cancel.load(Ordering::Relaxed) {
                return Err(CamError::Cancelled);
            }
            let sv = (v_min + dv * (i as f64)).clamp(v_min + 1e-4, v_max - 1e-4);
            let p0 = u * (u_min - 2.0) + v * sv;
            let p1 = u * (u_max + 2.0) + v * sv;
            let mut spans = clip_scanline_to_region(p0, p1, eroded_region);
            if i % 2 == 1 {
                spans.reverse();
                for s in &mut spans {
                    std::mem::swap(&mut s.0, &mut s.1);
                }
            }
            if !spans.is_empty() {
                raw_segments.push(spans);
            }
        }

        // Chain consecutive scanline segments into continuous bi-directional polylines whenever the stay-down link stays inside `eroded_region`
        let mut passes: Vec<PocketSubpath2D> = Vec::new();
        let mut visited: Vec<Vec<bool>> = raw_segments
            .iter()
            .map(|row| vec![false; row.len()])
            .collect();

        for r in 0..raw_segments.len() {
            for c in 0..raw_segments[r].len() {
                if visited[r][c] {
                    continue;
                }
                visited[r][c] = true;
                let (mut cur_s, mut cur_e) = raw_segments[r][c];
                let mut chain_segs = vec![ArcSegment2D::Line {
                    start: cur_s,
                    end: cur_e,
                }];

                let mut cur_row = r;
                while cur_row + 1 < raw_segments.len() {
                    let next_row = cur_row + 1;
                    let mut best_col: Option<(usize, bool, f64)> = None;
                    for (nc, &(ns, ne)) in raw_segments[next_row].iter().enumerate() {
                        if visited[next_row][nc] {
                            continue;
                        }
                        for (flip, cand_start) in [(false, ns), (true, ne)] {
                            let d = cur_e.distance(cand_start);
                            if d <= 2.5 * step
                                && is_chord_inside_region(cur_e, cand_start, eroded_region)
                                && best_col.is_none_or(|(_, _, prev_d)| d < prev_d)
                            {
                                best_col = Some((nc, flip, d));
                            }
                        }
                    }
                    if let Some((nc, flip, d)) = best_col {
                        visited[next_row][nc] = true;
                        let (ns, ne) = raw_segments[next_row][nc];
                        let (next_s, next_e) = if flip { (ne, ns) } else { (ns, ne) };
                        if d > 1e-5 {
                            chain_segs.push(ArcSegment2D::Line {
                                start: cur_e,
                                end: next_s,
                            });
                        }
                        chain_segs.push(ArcSegment2D::Line {
                            start: next_s,
                            end: next_e,
                        });
                        cur_s = next_s;
                        cur_e = next_e;
                        cur_row = next_row;
                    } else {
                        break;
                    }
                }
                let _ = cur_s;
                let mut poly = ArcPolyline2D {
                    segments: chain_segs,
                    closed: false,
                };
                // On open-air pockets, orient each open scanline chain so it starts from the
                // free-air exterior end rather than plunging inside raw stock.
                if engagement.has_open_air_edges
                    && let (Some(first_seg), Some(last_seg)) =
                        (poly.segments.first(), poly.segments.last())
                {
                    let clr_start =
                        signed_outside_clearance(first_seg.start(), raw_floor_outer_ccw);
                    let clr_end = signed_outside_clearance(last_seg.end(), raw_floor_outer_ccw);
                    if clr_end > clr_start + 1e-4 && clr_start <= 0.1 {
                        poly = poly.reverse();
                    }
                }
                let first_pt = poly.segments[0].start();
                let prefer_air = engagement.has_open_air_edges
                    && signed_outside_clearance(first_pt, raw_floor_outer_ccw) > 1e-4;
                passes.push(PocketSubpath2D {
                    polyline: poly,
                    entry_region: if !prefer_air {
                        Some(eroded_region.clone())
                    } else {
                        None
                    },
                    prefer_air_entry: prefer_air,
                    role: MotionRole::Cut,
                });
            }
        }

        // On open-air pockets, ensure the very first raster chain enters from free air outside
        // stock whenever any chain starts in free air.
        if engagement.has_open_air_edges && passes.len() > 1 {
            let first_clr = passes[0]
                .polyline
                .segments
                .first()
                .map_or(f64::NEG_INFINITY, |s| {
                    signed_outside_clearance(s.start(), raw_floor_outer_ccw)
                });
            if first_clr <= 1e-4
                && let Some((best_idx, _)) = passes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        let c =
                            p.polyline.segments.first().map(|s| {
                                signed_outside_clearance(s.start(), raw_floor_outer_ccw)
                            })?;
                        (c > 1e-4).then_some((i, c))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
            {
                let first_open = passes.remove(best_idx);
                passes.insert(0, first_open);
            }
        }

        // Keep `entry_region` only on the first non-air raster pass (subsequent passes link or ramp as needed).
        let mut assigned_entry = false;
        for p in &mut passes {
            if p.prefer_air_entry {
                p.entry_region = None;
            } else if !assigned_entry {
                assigned_entry = true;
            } else {
                p.entry_region = None;
            }
        }

        // Perimeter cleanup pass around outer boundary + every island!
        passes.push(PocketSubpath2D {
            polyline: if engagement.has_open_air_edges {
                rotate_seam_to_air_overhang(&eroded_region.outer_ccw, raw_floor_outer_ccw)
            } else {
                eroded_region.outer_ccw.clone()
            },
            entry_region: None,
            prefer_air_entry: engagement.has_open_air_edges,
            role: MotionRole::Cut,
        });
        for isl in &eroded_region.islands_cw {
            passes.push(PocketSubpath2D {
                polyline: isl.clone(),
                entry_region: None,
                prefer_air_entry: false,
                role: MotionRole::Cut,
            });
        }

        Ok(passes)
    }
}
