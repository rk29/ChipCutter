use chip_geom2d::{PocketRegion2D, RegionSet2D, contours_to_region_set};
use chip_math::{Aabb2, ArcPolyline2D, ArcSegment2D, DVec2};

use crate::{
    selection::ExtractedFeature25D,
    setup::ResolvedSetup,
    surface3d::{
        SurfaceMesh3D, project_surface_z_slab_xy, slice_surface_contours_z, stock_xy_region,
    },
};

use super::clip_pocket_region_to_rotary_guards;

/// Inputs to the shared single/multi vertical-wall open-pocket region resolver (consumed by both
/// `pocket2d` toolpath generation and live `boundary_preview.rs` viewport rendering).
pub(crate) struct VerticalWallRegionInput<'a> {
    pub features: &'a [ExtractedFeature25D],
    pub setup: &'a ResolvedSetup,
    pub surface_mesh: Option<&'a SurfaceMesh3D>,
    pub tool_diameter_mm: f64,
    pub radial_leave_mm: f64,
    pub finish_allowance_mm: f64,
    pub open_edge_overhang_mm: f64,
    pub top_z_wcs: f64,
    pub target_bottom_z_wcs: f64,
}

/// Output of [`resolve_vertical_wall_pocket_regions`].
#[derive(Debug, Clone, Default)]
pub(crate) struct ResolvedVerticalWallRegions {
    /// `(clearing_region, raw_reference_outer_ccw, has_open_air_edges, skip_outer_finish_pass)`
    pub pockets: Vec<(PocketRegion2D, ArcPolyline2D, bool, bool)>,
    /// Un-expanded nominal clearing region clipped to raw stock XY (for live viewport preview).
    pub nominal_region: RegionSet2D,
    /// Full expanded clearing region before tool-radius erosion.
    pub clearing_region: RegionSet2D,
}

#[derive(Debug, Clone)]
struct VerticalWallPiece {
    curve: ArcPolyline2D,
    start_normal_xy: DVec2,
    end_normal_xy: DVec2,
}

#[derive(Debug, Clone)]
struct StitchedWallChain {
    curve: ArcPolyline2D,
    start_normal_xy: DVec2,
    end_normal_xy: DVec2,
}

/// Resolves exact stock-bounded open (or closed) 2D pocket regions from one or more
/// [`ExtractedFeature25D::VerticalWall`] selections:
/// 1. Stitches adjacent vertical-wall curves head-to-tail into maximal chains.
/// 2. Classifies closed chains as external bosses (`signed_area < 0` -> stock minus boss) vs.
///    internal pockets (`signed_area > 0` -> interior).
/// 3. Partitions expanded stock XY cleanly on the air (`+n_xy`, LEFT) side of open chains,
///    applying convex tangent overrun (`open_shift`) at convex arc endpoints (eliminating bar-end
///    corner cusps) and outward mouth-ray extension on concave cylindrical notches.
/// 4. Subtracts the eroded target CAD solid Z-slab over `[target_bottom_z + 0.05, top_z]` so
///    adjacent part walls and bosses are never gouged.
/// 5. Clips open regions against active 4th-axis rotary holding-stub / chuck / tailstock guards.
pub(crate) fn resolve_vertical_wall_pocket_regions(
    input: &VerticalWallRegionInput<'_>,
) -> ResolvedVerticalWallRegions {
    let mut pieces = Vec::new();
    for feat in input.features {
        if let ExtractedFeature25D::VerticalWall {
            wall_curve_wcs,
            start_outward_normal_xy,
            end_outward_normal_xy,
            ..
        } = feat
            && !wall_curve_wcs.segments.is_empty()
            && wall_curve_wcs.perimeter() > 1e-4
        {
            pieces.push(VerticalWallPiece {
                curve: wall_curve_wcs.clone(),
                start_normal_xy: *start_outward_normal_xy,
                end_normal_xy: *end_outward_normal_xy,
            });
        }
    }
    if pieces.is_empty() {
        return ResolvedVerticalWallRegions::default();
    }

    let tool_d = input.tool_diameter_mm.max(0.1);
    let tool_r = 0.5 * tool_d;
    let radial_leave = input.radial_leave_mm.max(0.0);
    let finish_allowance = input.finish_allowance_mm.max(0.0);
    let d_finish = (tool_r + input.radial_leave_mm).max(0.01);
    // Guarantee `open_shift - d_rough >= tool_r + 1.0 mm` so ContourParallel, ZigZag, and Adaptive2D
    // all have a clean free-air entry band outside the raw stock perimeter.
    let open_shift =
        2.0 * tool_r + radial_leave + finish_allowance + input.open_edge_overhang_mm.max(1.0);

    let raw_stock = stock_xy_region(input.setup);
    let expanded_stock = input.setup.stock.footprint_2d_wcs_offset(open_shift);
    let raw_stock_outer = raw_stock
        .regions
        .first()
        .map(|r| r.outer_ccw.clone())
        .unwrap_or_default();

    let chains = stitch_vertical_wall_chains(pieces);

    let mut open_sets: Vec<RegionSet2D> = Vec::new();
    let mut closed_internal_sets: Vec<RegionSet2D> = Vec::new();
    let mut all_walls_aabb = Aabb2::EMPTY;

    for chain in &chains {
        let cb = chain.curve.exact_aabb();
        if cb.is_valid() {
            all_walls_aabb = all_walls_aabb.union(&cb);
        }

        if chain.curve.closed {
            let signed_area = chain.curve.signed_area();
            if signed_area < -1e-4 {
                // CW loop with air on LEFT -> external boss: clear expanded stock minus boss!
                let boss = RegionSet2D::from_single(PocketRegion2D::new(
                    chain.curve.ensure_orientation(true),
                    Vec::new(),
                ));
                let cleared = expanded_stock.difference(&boss);
                if !cleared.is_empty() {
                    open_sets.push(cleared);
                }
            } else if signed_area > 1e-4 {
                // CCW loop with air on LEFT -> internal closed pocket!
                let inner = RegionSet2D::from_single(PocketRegion2D::new(
                    chain.curve.ensure_orientation(true),
                    Vec::new(),
                ));
                if !inner.is_empty() {
                    closed_internal_sets.push(inner);
                }
            }
            continue;
        }

        if let Some(region_set) = build_open_chain_half_space_region(
            chain,
            &expanded_stock,
            input.setup.stock.aabb_wcs(),
            open_shift,
        ) && !region_set.is_empty()
        {
            open_sets.push(region_set);
        }
    }

    let mut open_clearing = RegionSet2D::union_many(&mut open_sets);
    let mut closed_clearing = RegionSet2D::union_many(&mut closed_internal_sets);

    // Automatic part Z-slab anti-gouge subtraction over `[target_bottom_z + 0.05, top_z]`.
    if let Some(surf) = input.surface_mesh {
        let part_guard =
            build_part_z_slab_guard(surf, &chains, input.target_bottom_z_wcs, input.top_z_wcs);
        if !part_guard.is_empty() {
            if !open_clearing.is_empty() {
                open_clearing = open_clearing.difference(&part_guard);
            }
            if !closed_clearing.is_empty() {
                closed_clearing = closed_clearing.difference(&part_guard);
            }
        }
    }

    // Apply rotary holding-stub / chuck / tailstock guards when on a 4th-axis rotary setup.
    let axial_overhang =
        tool_r + radial_leave + finish_allowance + input.open_edge_overhang_mm.max(0.5);
    let mut final_open_regions = Vec::with_capacity(open_clearing.regions.len());
    for reg in open_clearing.regions {
        let clipped = clip_pocket_region_to_rotary_guards(
            reg,
            all_walls_aabb,
            input.setup.rotary,
            tool_d,
            d_finish,
            axial_overhang,
        );
        if clipped.net_area_mm2() > 1e-4 {
            final_open_regions.push(clipped);
        }
    }
    let open_set = RegionSet2D {
        regions: final_open_regions,
    };

    let clearing_region = open_set.union(&closed_clearing);
    let nominal_clipped = clearing_region.intersect(&raw_stock);
    let nominal_region = if nominal_clipped.is_empty() {
        clearing_region.clone()
    } else {
        nominal_clipped
    };

    let mut pockets = Vec::with_capacity(open_set.regions.len() + closed_clearing.regions.len());
    for reg in open_set.regions {
        let ref_outer = if !raw_stock_outer.segments.is_empty() {
            raw_stock_outer.clone()
        } else {
            reg.outer_ccw.clone()
        };
        pockets.push((reg, ref_outer, true, false));
    }
    for reg in closed_clearing.regions {
        let raw_outer = reg.outer_ccw.clone();
        pockets.push((reg, raw_outer, false, false));
    }

    ResolvedVerticalWallRegions {
        pockets,
        nominal_region,
        clearing_region,
    }
}

/// Stitches adjacent [`VerticalWallPiece`]s head-to-tail (all deterministically oriented with air
/// on the LEFT) into maximal open or closed chains.
fn stitch_vertical_wall_chains(pieces: Vec<VerticalWallPiece>) -> Vec<StitchedWallChain> {
    const STITCH_TOL_MM: f64 = 0.05;
    let mut chains = Vec::new();
    let mut open_pieces: Vec<VerticalWallPiece> = Vec::new();

    for p in pieces {
        if p.curve.closed {
            chains.push(StitchedWallChain {
                curve: p.curve,
                start_normal_xy: p.start_normal_xy,
                end_normal_xy: p.end_normal_xy,
            });
        } else {
            open_pieces.push(p);
        }
    }

    let mut used = vec![false; open_pieces.len()];
    for i in 0..open_pieces.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut segs = open_pieces[i].curve.segments.clone();
        let mut start_n = open_pieces[i].start_normal_xy;
        let mut end_n = open_pieces[i].end_normal_xy;

        // Extend forward from chain end (`chain_end ≈ candidate.start`).
        while let Some(cur_end) = segs.last().map(ArcSegment2D::end) {
            let mut best: Option<(usize, f64)> = None;
            for (j, cand) in open_pieces.iter().enumerate() {
                if used[j] {
                    continue;
                }
                let Some(cand_start) = cand.curve.segments.first().map(ArcSegment2D::start) else {
                    continue;
                };
                let d = cur_end.distance(cand_start);
                if d <= STITCH_TOL_MM && best.is_none_or(|(_, prev)| d < prev) {
                    best = Some((j, d));
                }
            }
            if let Some((j, d)) = best {
                used[j] = true;
                let next_segs = &open_pieces[j].curve.segments;
                if d > 1e-6
                    && let Some(cand_start) = next_segs.first().map(ArcSegment2D::start)
                {
                    segs.push(ArcSegment2D::Line {
                        start: cur_end,
                        end: cand_start,
                    });
                }
                segs.extend_from_slice(next_segs);
                end_n = open_pieces[j].end_normal_xy;
            } else {
                break;
            }
        }

        // Extend backward from chain start (`candidate.end ≈ chain_start`).
        while let Some(cur_start) = segs.first().map(ArcSegment2D::start) {
            let mut best: Option<(usize, f64)> = None;
            for (j, cand) in open_pieces.iter().enumerate() {
                if used[j] {
                    continue;
                }
                let Some(cand_end) = cand.curve.segments.last().map(ArcSegment2D::end) else {
                    continue;
                };
                let d = cur_start.distance(cand_end);
                if d <= STITCH_TOL_MM && best.is_none_or(|(_, prev)| d < prev) {
                    best = Some((j, d));
                }
            }
            if let Some((j, d)) = best {
                used[j] = true;
                let mut prefix = open_pieces[j].curve.segments.clone();
                if d > 1e-6
                    && let Some(cand_end) = prefix.last().map(ArcSegment2D::end)
                {
                    prefix.push(ArcSegment2D::Line {
                        start: cand_end,
                        end: cur_start,
                    });
                }
                prefix.extend(segs);
                segs = prefix;
                start_n = open_pieces[j].start_normal_xy;
            } else {
                break;
            }
        }

        let mut closed = false;
        if let (Some(first_pt), Some(last_pt)) = (
            segs.first().map(ArcSegment2D::start),
            segs.last().map(ArcSegment2D::end),
        ) && segs.len() >= 2
            && first_pt.distance(last_pt) <= STITCH_TOL_MM
        {
            if first_pt.distance(last_pt) > 1e-6 {
                segs.push(ArcSegment2D::Line {
                    start: last_pt,
                    end: first_pt,
                });
            }
            closed = true;
        }

        chains.push(StitchedWallChain {
            curve: ArcPolyline2D {
                segments: segs,
                closed,
            },
            start_normal_xy: start_n,
            end_normal_xy: end_n,
        });
    }

    chains
}

/// Builds the exact CCW air-side clearing polygon for an open vertical-wall chain inside
/// `expanded_stock`, applying convex tangent overrun at convex arc endpoints and outward mouth
/// rays at concave/planar endpoints.
fn build_open_chain_half_space_region(
    chain: &StitchedWallChain,
    expanded_stock: &RegionSet2D,
    stock_aabb_3d: chip_math::Aabb3,
    open_shift: f64,
) -> Option<RegionSet2D> {
    let (p_start, t_start) = chain.curve.sample_at_fraction(0.0)?;
    let (p_end, t_end) = chain.curve.sample_at_fraction(1.0)?;
    let t_start = t_start.normalize_or_zero();
    let t_end = t_end.normalize_or_zero();
    if t_start.length_squared() < 0.5 || t_end.length_squared() < 0.5 {
        return None;
    }

    // Build an enclosing rectangle `B = [x0, x1] x [y0, y1]` strictly containing both `expanded_stock`
    // and the chain + tangent overrun margin.
    let mut env = expanded_stock.exact_aabb().unwrap_or(Aabb2::EMPTY);
    if stock_aabb_3d.is_valid() {
        env = env.union(&Aabb2::from_points([
            DVec2::new(
                stock_aabb_3d.min.x - open_shift,
                stock_aabb_3d.min.y - open_shift,
            ),
            DVec2::new(
                stock_aabb_3d.max.x + open_shift,
                stock_aabb_3d.max.y + open_shift,
            ),
        ]));
    }
    let cb = chain.curve.exact_aabb();
    if cb.is_valid() {
        env = env.union(&Aabb2::from_points([
            cb.min - DVec2::splat(open_shift + 4.0),
            cb.max + DVec2::splat(open_shift + 4.0),
        ]));
    }
    if !env.is_valid() {
        return None;
    }
    let box_pad = 2.0;
    let x0 = env.min.x - box_pad;
    let y0 = env.min.y - box_pad;
    let x1 = env.max.x + box_pad;
    let y1 = env.max.y + box_pad;

    let start_is_convex_arc = matches!(
        chain.curve.segments.first(),
        Some(ArcSegment2D::Arc { ccw: false, .. })
    );
    let end_is_convex_arc = matches!(
        chain.curve.segments.last(),
        Some(ArcSegment2D::Arc { ccw: false, .. })
    );

    let n_start = if chain.start_normal_xy.length_squared() > 0.5 {
        chain.start_normal_xy.normalize_or_zero()
    } else {
        DVec2::new(-t_start.y, t_start.x).normalize_or_zero()
    };
    let n_end = if chain.end_normal_xy.length_squared() > 0.5 {
        chain.end_normal_xy.normalize_or_zero()
    } else {
        DVec2::new(-t_end.y, t_end.x).normalize_or_zero()
    };

    // Determine optional tangent overrun shoulders `q_start` / `q_end` (for convex arc ends) and
    // boundary hit points `b_start` / `b_end` on the enclosing rectangle `[x0, x1] x [y0, y1]`.
    let mut start_overrun = if start_is_convex_arc { open_shift } else { 0.0 };
    let mut end_overrun = if end_is_convex_arc { open_shift } else { 0.0 };

    // Prevent tangent overruns on >180° convex bosses from crossing each other behind the boss.
    if start_is_convex_arc
        && end_is_convex_arc
        && let Some((ts, te)) = ray_ray_intersection(p_start, -t_start, p_end, t_end)
        && ts > 1e-4
        && te > 1e-4
    {
        start_overrun = start_overrun.min(0.4 * ts);
        end_overrun = end_overrun.min(0.4 * te);
    }

    let (q_start_opt, b_start, q_end_opt, b_end) = if !start_is_convex_arc && !end_is_convex_arc {
        // Non-convex open chain (planar wall, concave cylindrical notch, L/U wall, vertical NURBS):
        // shoot rays along `-t_start` and `+t_end`, falling back to parallel outward mouth normal
        // `N_mouth` if the two tangent rays would converge and cross inside the box (e.g. >180° notch).
        let mut dir_s = -t_start;
        let mut dir_e = t_end;
        let ts_box = ray_exit_rect_t(p_start, dir_s, x0, y0, x1, y1)?;
        let te_box = ray_exit_rect_t(p_end, dir_e, x0, y0, x1, y1)?;
        if let Some((ts, te)) = ray_ray_intersection(p_start, dir_s, p_end, dir_e)
            && ts > 1e-5
            && te > 1e-5
            && ts < ts_box
            && te < te_box
        {
            let chord = p_end - p_start;
            let n_mouth = DVec2::new(-chord.y, chord.x).normalize_or_zero();
            if n_mouth.length_squared() > 0.5 {
                dir_s = n_mouth;
                dir_e = n_mouth;
            }
        }
        let bs = ray_exit_rect_point(p_start, dir_s, x0, y0, x1, y1)?;
        let be = ray_exit_rect_point(p_end, dir_e, x0, y0, x1, y1)?;
        (None, bs, None, be)
    } else {
        let (qs_opt, bs) = if start_is_convex_arc && start_overrun > 1e-4 {
            let t_tan_box = ray_exit_rect_t(p_start, -t_start, x0, y0, x1, y1)?;
            if start_overrun >= t_tan_box - 1e-4 {
                (None, p_start - t_start * t_tan_box)
            } else {
                let qs = p_start - t_start * start_overrun;
                let bs = ray_exit_rect_point(qs, n_start, x0, y0, x1, y1)?;
                (Some(qs), bs)
            }
        } else {
            let bs = ray_exit_rect_point(p_start, -t_start, x0, y0, x1, y1)?;
            (None, bs)
        };

        let (qe_opt, be) = if end_is_convex_arc && end_overrun > 1e-4 {
            let t_tan_box = ray_exit_rect_t(p_end, t_end, x0, y0, x1, y1)?;
            if end_overrun >= t_tan_box - 1e-4 {
                (None, p_end + t_end * t_tan_box)
            } else {
                let qe = p_end + t_end * end_overrun;
                let be = ray_exit_rect_point(qe, n_end, x0, y0, x1, y1)?;
                (Some(qe), be)
            }
        } else {
            let be = ray_exit_rect_point(p_end, t_end, x0, y0, x1, y1)?;
            (None, be)
        };

        (qs_opt, bs, qe_opt, be)
    };

    // Assemble the exact closed CCW air-side polygon:
    //   `b_start -> [q_start] -> p_start -> [chain segments] -> p_end -> [q_end] -> b_end -> [CCW rect walk] -> b_start`
    let mut segs: Vec<ArcSegment2D> = Vec::with_capacity(chain.curve.segments.len() + 10);
    let push_line = |out: &mut Vec<ArcSegment2D>, a: DVec2, b: DVec2| {
        if a.distance(b) > 1e-6 {
            out.push(ArcSegment2D::Line { start: a, end: b });
        }
    };

    if let Some(qs) = q_start_opt {
        push_line(&mut segs, b_start, qs);
        push_line(&mut segs, qs, p_start);
    } else {
        push_line(&mut segs, b_start, p_start);
    }

    segs.extend_from_slice(&chain.curve.segments);

    if let Some(qe) = q_end_opt {
        push_line(&mut segs, p_end, qe);
        push_line(&mut segs, qe, b_end);
    } else {
        push_line(&mut segs, p_end, b_end);
    }

    let mut cur = b_end;
    for corner in ccw_rect_corners_between(b_end, b_start, x0, y0, x1, y1) {
        push_line(&mut segs, cur, corner);
        cur = corner;
    }
    push_line(&mut segs, cur, b_start);

    if segs.len() < 3 {
        return None;
    }

    let poly = ArcPolyline2D {
        segments: segs,
        closed: true,
    };
    if poly.signed_area() <= 1e-4 {
        return None;
    }

    let half_space = RegionSet2D::from_single(PocketRegion2D::new(poly, Vec::new()));
    if expanded_stock.is_empty() {
        Some(half_space)
    } else {
        Some(half_space.intersect(expanded_stock))
    }
}

/// Computes the eroded target CAD solid XY footprint across `[target_bottom_z + 0.05, top_z]`
/// so adjacent walls/bosses on the part are protected from gouging while preventing grazing
/// interference along the selected vertical wall itself.
fn build_part_z_slab_guard(
    surface: &SurfaceMesh3D,
    chains: &[StitchedWallChain],
    target_bottom_z: f64,
    top_z: f64,
) -> RegionSet2D {
    if surface.triangles.is_empty() || !surface.bounds.is_valid() {
        return RegionSet2D::empty();
    }
    let slab_lo = target_bottom_z + 0.05;
    let slab_hi = top_z;
    if !slab_lo.is_finite() || !slab_hi.is_finite() || slab_hi <= slab_lo + 1e-4 {
        return RegionSet2D::empty();
    }
    let mesh_lo = surface.bounds.min.z + 1e-3;
    let mesh_hi = surface.bounds.max.z - 1e-3;
    if slab_lo > mesh_hi || slab_hi < mesh_lo || mesh_hi <= mesh_lo {
        return RegionSet2D::empty();
    }

    let z_a = slab_lo.clamp(mesh_lo, mesh_hi);
    let z_b = slab_hi.clamp(mesh_lo, mesh_hi);
    let mut slice_sets: Vec<RegionSet2D> = Vec::with_capacity(6);
    let n_slices = if (z_b - z_a).abs() <= 1e-3 { 1 } else { 5 };
    for k in 0..n_slices {
        let t = if n_slices == 1 {
            0.5
        } else {
            (k as f64) / ((n_slices - 1) as f64)
        };
        let z = z_a + (z_b - z_a) * t;
        let sl = contours_to_region_set(&slice_surface_contours_z(surface, z));
        if !sl.is_empty() {
            slice_sets.push(sl);
        }
    }

    // If the part has any sloped/overhanging faces inside `[slab_lo, slab_hi]`, also include a
    // conservatively eroded swept Z-slab projection so overhangs between Z-slices cannot be gouged.
    let has_sloped_in_slab = surface
        .bvh
        .query_z_slab(slab_lo - 1e-4, slab_hi + 1e-4)
        .iter()
        .any(|&ti| {
            surface.triangles.get(ti).is_some_and(|tri| {
                let [i0, i1, i2] = tri.indices;
                let (Some(&v0), Some(&v1), Some(&v2)) = (
                    surface.vertices.get(i0 as usize),
                    surface.vertices.get(i1 as usize),
                    surface.vertices.get(i2 as usize),
                ) else {
                    return false;
                };
                let n = (v1 - v0).cross(v2 - v0).normalize_or_zero();
                let nz = n.z.abs();
                nz > 0.05 && nz < 0.95
            })
        });
    if has_sloped_in_slab {
        let swept = project_surface_z_slab_xy(surface, slab_lo, slab_hi, 0.1).erode_inward(0.1);
        if !swept.is_empty() {
            slice_sets.push(swept);
        }
    }

    let combined = RegionSet2D::union_many(&mut slice_sets);
    if combined.is_empty() {
        return RegionSet2D::empty();
    }

    let mut guard = combined.erode_inward(0.02);

    // Protect exact analytic concave wall arcs from coarse tessellation chord sagitta poking
    // `~0.03-0.05 mm` into the concave air cavity: carve out a thin `0.06 mm` interior strip along
    // each selected concave arc so the smooth `ArcSegment2D::Arc` wall is preserved intact.
    let mut concave_relief: Vec<RegionSet2D> = Vec::new();
    for ch in chains {
        for seg in &ch.curve.segments {
            if let ArcSegment2D::Arc {
                center,
                radius,
                ccw: true,
                ..
            } = *seg
                && radius > 0.2
            {
                let outer_disk = RegionSet2D::from_circle(center, radius - 1e-4);
                let inner_r = (radius - 0.06).max(0.05);
                let strip = if inner_r < radius - 1e-3 {
                    outer_disk.difference(&RegionSet2D::from_circle(center, inner_r))
                } else {
                    outer_disk
                };
                if !strip.is_empty() {
                    concave_relief.push(strip);
                }
            }
        }
    }
    if !concave_relief.is_empty() {
        let relief_union = RegionSet2D::union_many(&mut concave_relief);
        guard = guard.difference(&relief_union);
    }

    guard
}

fn ray_ray_intersection(p1: DVec2, d1: DVec2, p2: DVec2, d2: DVec2) -> Option<(f64, f64)> {
    let denom = d1.perp_dot(d2);
    if denom.abs() <= 1e-9 {
        return None;
    }
    let diff = p2 - p1;
    let t1 = diff.perp_dot(d2) / denom;
    let t2 = diff.perp_dot(d1) / denom;
    Some((t1, t2))
}

fn ray_exit_rect_t(origin: DVec2, dir: DVec2, x0: f64, y0: f64, x1: f64, y1: f64) -> Option<f64> {
    let tx = if dir.x > 1e-12 {
        (x1 - origin.x) / dir.x
    } else if dir.x < -1e-12 {
        (x0 - origin.x) / dir.x
    } else {
        f64::INFINITY
    };
    let ty = if dir.y > 1e-12 {
        (y1 - origin.y) / dir.y
    } else if dir.y < -1e-12 {
        (y0 - origin.y) / dir.y
    } else {
        f64::INFINITY
    };
    let t = tx.min(ty);
    (t.is_finite() && t >= -1e-6).then_some(t.max(0.0))
}

fn ray_exit_rect_point(
    origin: DVec2,
    dir: DVec2,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> Option<DVec2> {
    let t = ray_exit_rect_t(origin, dir, x0, y0, x1, y1)?;
    let pt = origin + dir * t;
    Some(DVec2::new(pt.x.clamp(x0, x1), pt.y.clamp(y0, y1)))
}

/// CCW perimeter parameter `s ∈ [0, 2*(W + H))` of point `p` on rectangle `[x0, x1] x [y0, y1]`.
fn rect_perimeter_param(p: DVec2, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let w = (x1 - x0).max(0.0);
    let h = (y1 - y0).max(0.0);
    let d_bot = (p.y - y0).abs();
    let d_right = (p.x - x1).abs();
    let d_top = (p.y - y1).abs();
    let d_left = (p.x - x0).abs();
    let min_d = d_bot.min(d_right).min(d_top).min(d_left);
    if (min_d - d_bot).abs() <= 1e-7 {
        (p.x - x0).clamp(0.0, w)
    } else if (min_d - d_right).abs() <= 1e-7 {
        w + (p.y - y0).clamp(0.0, h)
    } else if (min_d - d_top).abs() <= 1e-7 {
        w + h + (x1 - p.x).clamp(0.0, w)
    } else {
        2.0 * w + h + (y1 - p.y).clamp(0.0, h)
    }
}

/// Returns the rectangle corners encountered strictly between `p_from` and `p_to` when walking
/// **CCW** around `[x0, x1] x [y0, y1]`.
fn ccw_rect_corners_between(
    p_from: DVec2,
    p_to: DVec2,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> Vec<DVec2> {
    let w = (x1 - x0).max(0.0);
    let h = (y1 - y0).max(0.0);
    let perim = 2.0 * (w + h);
    if perim <= 1e-6 {
        return Vec::new();
    }
    let s_from = rect_perimeter_param(p_from, x0, y0, x1, y1);
    let s_to = rect_perimeter_param(p_to, x0, y0, x1, y1);
    let dist_ccw = (s_to - s_from).rem_euclid(perim);
    if dist_ccw <= 1e-6 {
        return Vec::new();
    }

    let corners = [
        (0.0, DVec2::new(x0, y0)),
        (w, DVec2::new(x1, y0)),
        (w + h, DVec2::new(x1, y1)),
        (2.0 * w + h, DVec2::new(x0, y1)),
    ];
    let mut hits: Vec<(f64, DVec2)> = Vec::with_capacity(4);
    for &(sc, pt) in &corners {
        let rel = (sc - s_from).rem_euclid(perim);
        if rel > 1e-5 && rel < dist_ccw - 1e-5 {
            hits.push((rel, pt));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.into_iter().map(|(_, pt)| pt).collect()
}
