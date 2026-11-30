use chip_geom2d::{clip_scanline_to_region, offset_polyline};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3};

use crate::{
    avoid_regions::clip_polyline_outside_avoid,
    cl_data::{ArcPlane, ClEvent, CutterCompMode, MotionRole},
    params::{
        Contour2DParams, ContourCompensation, EntryStrategy, HoldingTabsConfig, LeadConfig,
        TabPlacementMode, TabProfileKind,
    },
    rest2d::{
        ContourRestClipQuery, RegionSet2D, clip_contour_path_to_rest, clip_polyline_by_region_set,
    },
    selection::ExtractedFeature25D,
    strategies::{StrategyExecContext, compute_z_levels},
    surface3d::{
        PushCutterField, SurfaceCutterProfile, SurfaceMesh3D, clip_2d_contour_outside_overhangs,
        is_2d_arc_clear_of_avoid, is_2d_segment_clear_of_avoid, stock_xy_region,
    },
    toolpath::{TabMarker3D, ToolpathBuilder, VerticalArcMove, XyArcMove},
    wcs::CamError,
};

#[derive(Debug, Clone)]
struct SourceContour {
    poly_wcs: ArcPolyline2D,
    side_flip: bool,
}

#[derive(Debug, Clone, Copy)]
struct TabInterval {
    center_s_mm: f64,
    enter_s_mm: f64,
    apex_start_s_mm: f64,
    apex_end_s_mm: f64,
    exit_s_mm: f64,
    tab_top_z_wcs: f64,
    is_triangular: bool,
}

/// Generates a **2D Contour / Profile** toolpath with multi-pass side/depth offsets, horizontal & vertical
/// lead-in/lead-out arcs, seam overlap, spiral/linear ramps, and Rectangular/Triangular holding tabs (`05-operations.md` §2).
pub fn generate_contour2d(
    ctx: &StrategyExecContext<'_>,
    params: &Contour2DParams,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    let open_ext = params.open_chain_extension.value_mm;
    if !open_ext.is_finite() || open_ext < 0.0 {
        return Err(CamError::InvalidParameter {
            param: "contour_2d.open_chain_extension",
            value: open_ext,
            reason: "must be finite and >= 0.0 mm",
        });
    }

    let mut contours: Vec<SourceContour> = Vec::new();
    for feat in &ctx.selection.features {
        match feat {
            ExtractedFeature25D::Contour {
                polyline_wcs,
                side_flip,
                ..
            } => {
                if !polyline_wcs.segments.is_empty() {
                    let poly = if !polyline_wcs.closed && open_ext > 1e-4 {
                        extend_open_polyline_tangents(polyline_wcs, open_ext)
                    } else {
                        polyline_wcs.clone()
                    };
                    contours.push(SourceContour {
                        poly_wcs: poly,
                        side_flip: *side_flip,
                    });
                }
            }
            ExtractedFeature25D::PlanarFace {
                outer_boundary_wcs,
                raised_islands_wcs,
                ..
            } => {
                // For a planar face in 2D Contour, profile the outer boundary (outside if boss, inside if cavity;
                // default CCW outer loop with LeftClimb offsets inward unless flipped, so ensure CW for exterior climb
                // or honor compensation cleanly).
                if !outer_boundary_wcs.segments.is_empty() {
                    contours.push(SourceContour {
                        poly_wcs: outer_boundary_wcs.ensure_orientation(false),
                        side_flip: false,
                    });
                }
                for isl in raised_islands_wcs {
                    if !isl.segments.is_empty() {
                        contours.push(SourceContour {
                            poly_wcs: isl.ensure_orientation(false),
                            side_flip: false,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    if contours.is_empty() {
        return Err(CamError::EmptySelection {
            op_name: ctx.op.name.clone(),
            op_kind: ctx.op.kind.label(),
        });
    }

    let tool_d = ctx.tool.geometry.cutting_diameter_mm();
    let tool_r = 0.5 * tool_d;
    let radial_leave = ctx.passes.stock_to_leave_radial.value_mm;
    let target_bottom_z = ctx.heights.bottom_z_wcs + ctx.passes.stock_to_leave_axial.value_mm;

    let z_levels = compute_z_levels(
        ctx.heights.top_z_wcs,
        target_bottom_z,
        ctx.passes.multiple_depths,
        ctx.passes.max_stepdown.value_mm,
        ctx.passes.even_stepdowns,
    )?;

    // Side pass offsets (extra radial allowance beyond `tool_r + radial_leave`), ordered outermost -> innermost!
    let finish_count = params.finish_passes as usize;
    let finish_step = params.finish_stepover.value_mm.max(0.01);
    let rough_count = params
        .roughing_passes
        .max(if finish_count == 0 { 1 } else { 0 }) as usize;
    let rough_step = params.roughing_stepover.value_mm.max(0.05);

    let total_finish_stock = (finish_count as f64) * finish_step;
    let mut side_passes: Vec<(f64, bool)> = Vec::new(); // `(extra_offset_mm, is_finish)`
    for r_idx in (0..rough_count).rev() {
        let extra = total_finish_stock + (r_idx as f64) * rough_step;
        side_passes.push((extra, false));
    }
    for f_idx in (0..finish_count).rev() {
        let extra = (f_idx as f64) * finish_step;
        side_passes.push((extra, true));
    }
    if params.repeat_finish_pass {
        side_passes.push((0.0, true));
    }
    if side_passes.is_empty() {
        side_passes.push((0.0, false));
    }

    let stock_clip_region = params
        .clip_to_stock_bounds
        .then(|| stock_xy_region(ctx.setup))
        .filter(|r| !r.is_empty());

    let avoid_2d = ctx.resolve_avoid_2d(target_bottom_z, ctx.heights.top_z_wcs);
    builder.warnings.extend(avoid_2d.warnings);
    let avoid_keepout = avoid_2d.effective_region;
    let has_avoid_keepout = !avoid_keepout.is_empty();

    let overhang_cutter = SurfaceCutterProfile::from_tool(
        ctx.tool,
        radial_leave.max(0.0),
        ctx.passes.stock_to_leave_axial.value_mm.max(0.0),
        0.5,
    );
    let overhang_surface = (ctx.passes.avoid_model_overhangs && ctx.doc.has_3d_geometry())
        .then(|| SurfaceMesh3D::from_cad_document(ctx.doc, &[], &ctx.setup.frame));
    let overhang_field = overhang_surface
        .as_ref()
        .filter(|s| !s.triangles.is_empty() && s.bounds.is_valid())
        .map(|s| PushCutterField::build_with_z_min(s, overhang_cutter, target_bottom_z));

    for (contour_idx, src) in contours.iter().enumerate() {
        ctx.check_cancel()?;

        // Determine signed left-hand offset direction (`+1` = left of travel, `-1` = right, `0` = center)
        let base_sign: f64 = match params.compensation {
            ContourCompensation::LeftClimb => {
                if src.side_flip {
                    -1.0
                } else {
                    1.0
                }
            }
            ContourCompensation::RightConventional => {
                if src.side_flip {
                    1.0
                } else {
                    -1.0
                }
            }
            ContourCompensation::CenterOff => 0.0,
        };

        // Precompute holding tab centers on the source contour, then resolve them against the
        // innermost closed offset pass at `target_bottom_z` so `tab_markers_wcs` and ALL radial /
        // depth passes share the exact same seam-safe, non-overlapping tab positions.
        let src_tab_s_norms = if params.tabs.enabled && src.poly_wcs.closed {
            resolve_tab_s_norms(contour_idx, &src.poly_wcs, &params.tabs, tool_d)
        } else {
            Vec::new()
        };

        let resolved_tabs = if !src_tab_s_norms.is_empty() {
            resolve_contour_tabs(&ResolveContourTabsSpec {
                contour_index: contour_idx,
                src_poly: &src.poly_wcs,
                src_tab_s_norms: &src_tab_s_norms,
                base_sign,
                tool_r,
                radial_leave,
                target_bottom_z,
                tabs: &params.tabs,
                stock_clip_region: stock_clip_region.as_ref(),
            })
        } else {
            ResolvedContourTabs::default()
        };
        builder.tab_markers_wcs.extend(resolved_tabs.markers);

        for &(extra_radial, is_finish) in &side_passes {
            ctx.check_cancel()?;
            let offset_mag = if base_sign == 0.0 {
                0.0
            } else {
                (tool_r + radial_leave + extra_radial).max(0.0)
            };
            let signed_offset = base_sign * offset_mag;

            let offset_loops = offset_polyline(&src.poly_wcs, signed_offset);
            if offset_loops.is_empty() {
                continue;
            }

            let cut_feed = if is_finish {
                params
                    .finish_feed_mm_min
                    .unwrap_or(ctx.cutting.cutting_feed_mm_min)
            } else {
                ctx.cutting.cutting_feed_mm_min
            };
            let cut_role = if is_finish {
                MotionRole::FinishCut
            } else {
                MotionRole::Cut
            };

            let mut closed_poly_idx = 0usize;
            for raw_loop in offset_loops {
                ctx.check_cancel()?;
                // Shift closed-loop seam to the midpoint of its longest smooth segment so lead-in/out never lands on a sharp corner!
                let base_poly = if raw_loop.closed {
                    shift_seam_to_longest_segment_midpoint(&raw_loop)
                } else {
                    raw_loop
                };
                if base_poly.perimeter() <= 1e-4 {
                    continue;
                }

                let clipped_polys: Vec<ArcPolyline2D> =
                    if let Some(ref stock_reg) = stock_clip_region {
                        clip_contour_to_region_exact(&base_poly, stock_reg)
                    } else {
                        vec![base_poly]
                    };

                for poly in clipped_polys {
                    if poly.perimeter() <= 1e-4 {
                        continue;
                    }

                    // Project resolved holding tabs onto EVERY closed offset pass (both roughing
                    // and finishing) so roughing passes below tab top height never slice through
                    // the holding tab bridges!
                    let loop_tabs_s_mm: Vec<f64> = if poly.closed {
                        let cur_closed_idx = closed_poly_idx;
                        closed_poly_idx += 1;
                        if extra_radial <= 1e-4
                            && let Some(exact_inner) =
                                resolved_tabs.inner_closed_s_mm.get(cur_closed_idx)
                        {
                            exact_inner.clone()
                        } else if !resolved_tabs.anchor_pts_xy.is_empty() {
                            resolved_tabs
                                .anchor_pts_xy
                                .iter()
                                .filter_map(|&anchor_pt| {
                                    poly.project_point(anchor_pt).map(|pr| pr.s_mm)
                                })
                                .collect()
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    };

                    let rest_enabled = !ctx.passes.rest_machining.is_disabled();
                    let avoid_overhangs = overhang_field.is_some();
                    if params.continuous_spiral_ramp
                        && poly.closed
                        && loop_tabs_s_mm.is_empty()
                        && !rest_enabled
                        && !avoid_overhangs
                        && !has_avoid_keepout
                    {
                        emit_continuous_spiral_contour(
                            ctx,
                            params,
                            builder,
                            &SpiralContourEmitSpec {
                                poly: &poly,
                                base_sign,
                                z_levels: &z_levels,
                                target_bottom_z,
                                cut_feed,
                                cut_role,
                            },
                        );
                    } else if rest_enabled || avoid_overhangs || has_avoid_keepout {
                        for &z_cut in &z_levels {
                            ctx.check_cancel()?;
                            let mut spans = if rest_enabled {
                                clip_contour_path_to_rest(&ContourRestClipQuery {
                                    raw_contour: &src.poly_wcs,
                                    offset_sign: base_sign,
                                    candidate_path: &poly,
                                    current_tool_radius_mm: tool_r,
                                    rest_cfg: &ctx.passes.rest_machining,
                                    upstream: ctx.upstream_rest,
                                    z_level_wcs: z_cut,
                                })
                            } else {
                                vec![poly.clone()]
                            };
                            let overhang_z = overhang_field
                                .as_ref()
                                .map(|f| f.avoidance_region_z(z_cut))
                                .filter(|r| !r.is_empty());
                            if let (Some(surf), Some(avoid)) =
                                (overhang_surface.as_ref(), overhang_z.as_ref())
                            {
                                spans = spans
                                    .iter()
                                    .flat_map(|sp| {
                                        clip_2d_contour_outside_overhangs(
                                            sp,
                                            avoid,
                                            surf,
                                            &overhang_cutter,
                                            z_cut,
                                        )
                                    })
                                    .collect();
                            }
                            if has_avoid_keepout {
                                spans = spans
                                    .iter()
                                    .flat_map(|sp| clip_polyline_outside_avoid(sp, &avoid_keepout))
                                    .filter(|sp| sp.perimeter() > 0.05)
                                    .collect();
                            }
                            let combined_avoid_z: Option<RegionSet2D> =
                                match (overhang_z.as_ref(), has_avoid_keepout) {
                                    (Some(ov), true) => Some(ov.union(&avoid_keepout)),
                                    (Some(ov), false) => Some(ov.clone()),
                                    (None, true) => Some(avoid_keepout.clone()),
                                    (None, false) => None,
                                };
                            for span in &spans {
                                let span_tabs: Vec<f64> =
                                    if !resolved_tabs.anchor_pts_xy.is_empty() && span.closed {
                                        if (span.perimeter() - poly.perimeter()).abs() <= 1e-3 {
                                            loop_tabs_s_mm.clone()
                                        } else {
                                            resolved_tabs
                                                .anchor_pts_xy
                                                .iter()
                                                .filter_map(|&anchor_pt| {
                                                    span.project_point(anchor_pt).map(|pr| pr.s_mm)
                                                })
                                                .collect()
                                        }
                                    } else {
                                        Vec::new()
                                    };
                                emit_single_depth_contour_pass(
                                    ctx,
                                    params,
                                    builder,
                                    &SingleDepthContourPassSpec {
                                        poly: span,
                                        base_sign,
                                        z_cut,
                                        target_bottom_z,
                                        tab_centers_s_mm: &span_tabs,
                                        tool_r,
                                        cut_feed,
                                        cut_role,
                                        avoid_z: combined_avoid_z.as_ref(),
                                    },
                                );
                            }
                        }
                    } else {
                        for &z_cut in &z_levels {
                            ctx.check_cancel()?;
                            emit_single_depth_contour_pass(
                                ctx,
                                params,
                                builder,
                                &SingleDepthContourPassSpec {
                                    poly: &poly,
                                    base_sign,
                                    z_cut,
                                    target_bottom_z,
                                    tab_centers_s_mm: &loop_tabs_s_mm,
                                    tool_r,
                                    cut_feed,
                                    cut_role,
                                    avoid_z: None,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn extend_open_polyline_tangents(poly: &ArcPolyline2D, ext_mm: f64) -> ArcPolyline2D {
    if poly.closed || poly.segments.is_empty() || !ext_mm.is_finite() || ext_mm <= 1e-4 {
        return poly.clone();
    }
    let mut segs = poly.segments.clone();
    if let Some(first) = segs.first().copied()
        && let Some((start_pt, start_tan)) = first.eval_at(0.0)
    {
        let dir = start_tan.normalize_or_zero();
        if dir.length_squared() > 0.5 {
            let new_start = start_pt - dir * ext_mm;
            match segs[0] {
                ArcSegment2D::Line { ref mut start, .. } => *start = new_start,
                ArcSegment2D::Arc { .. } => {
                    segs.insert(
                        0,
                        ArcSegment2D::Line {
                            start: new_start,
                            end: start_pt,
                        },
                    );
                }
            }
        }
    }
    if let Some(last) = segs.last().copied()
        && let Some((end_pt, end_tan)) = last.eval_at(1.0)
    {
        let dir = end_tan.normalize_or_zero();
        if dir.length_squared() > 0.5 {
            let new_end = end_pt + dir * ext_mm;
            let last_idx = segs.len() - 1;
            match segs[last_idx] {
                ArcSegment2D::Line { ref mut end, .. } => *end = new_end,
                ArcSegment2D::Arc { .. } => {
                    segs.push(ArcSegment2D::Line {
                        start: end_pt,
                        end: new_end,
                    });
                }
            }
        }
    }
    ArcPolyline2D {
        segments: segs,
        closed: false,
    }
}

/// Clips a 2D contour polyline to stay strictly inside `region`, using exact analytic ray-region
/// intersections on linear segments and arc-preserving subdivision on curved segments.
fn clip_contour_to_region_exact(poly: &ArcPolyline2D, region: &RegionSet2D) -> Vec<ArcPolyline2D> {
    if poly.segments.is_empty() || region.is_empty() {
        return Vec::new();
    }

    let mut kept_segs: Vec<ArcSegment2D> = Vec::new();
    let mut clipped_any = false;

    for &seg in &poly.segments {
        match seg {
            ArcSegment2D::Line { start, end } => {
                let len = start.distance(end);
                if len <= 1e-6 {
                    continue;
                }
                let mut seg_spans: Vec<(f64, f64)> = Vec::new();
                let dir = (end - start) / len;
                for reg in &region.regions {
                    for (a, b) in clip_scanline_to_region(start, end, reg) {
                        let t0 = (a - start).dot(dir).clamp(0.0, len);
                        let t1 = (b - start).dot(dir).clamp(0.0, len);
                        let (lo, hi) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
                        if hi - lo > 1e-5 {
                            seg_spans.push((lo, hi));
                        }
                    }
                }
                if seg_spans.is_empty() {
                    clipped_any = true;
                    continue;
                }
                seg_spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut merged: Vec<(f64, f64)> = Vec::with_capacity(seg_spans.len());
                for (a, b) in seg_spans {
                    if let Some(last) = merged.last_mut()
                        && a <= last.1 + 1e-4
                    {
                        last.1 = last.1.max(b);
                        continue;
                    }
                    merged.push((a, b));
                }
                if merged.len() == 1 && merged[0].0 <= 1e-4 && (len - merged[0].1).abs() <= 1e-4 {
                    kept_segs.push(seg);
                } else {
                    clipped_any = true;
                    for (lo, hi) in merged {
                        kept_segs.push(ArcSegment2D::Line {
                            start: start + dir * lo,
                            end: start + dir * hi,
                        });
                    }
                }
            }
            ArcSegment2D::Arc { .. } => {
                let single = ArcPolyline2D {
                    segments: vec![seg],
                    closed: false,
                };
                let pieces = clip_polyline_by_region_set(&single, region, true);
                if pieces.len() == 1
                    && pieces[0].segments.len() == 1
                    && (pieces[0].perimeter() - seg.length()).abs() <= 1e-3
                {
                    kept_segs.push(seg);
                } else {
                    clipped_any = true;
                    for p in pieces {
                        kept_segs.extend(p.segments);
                    }
                }
            }
        }
    }

    if kept_segs.is_empty() {
        return Vec::new();
    }
    if !clipped_any {
        return vec![poly.clone()];
    }

    // Stitch contiguous kept segments into clean polylines (and wrap around if closed loop stayed intact).
    let mut chains: Vec<Vec<ArcSegment2D>> = Vec::new();
    for seg in kept_segs {
        if let Some(cur) = chains.last_mut()
            && let Some(prev) = cur.last()
            && prev.end().distance(seg.start()) <= 1e-3
        {
            cur.push(seg);
        } else {
            chains.push(vec![seg]);
        }
    }

    if poly.closed
        && chains.len() >= 2
        && let (Some(first_start), Some(last_end)) = (
            chains.first().and_then(|c| c.first()).map(|s| s.start()),
            chains.last().and_then(|c| c.last()).map(|s| s.end()),
        )
        && first_start.distance(last_end) <= 1e-3
        && let Some(mut tail) = chains.pop()
    {
        tail.extend(chains[0].iter().copied());
        chains[0] = tail;
    }

    chains
        .into_iter()
        .filter(|segs| !segs.is_empty())
        .map(|segs| {
            let is_closed = poly.closed
                && segs.len() >= 2
                && segs
                    .first()
                    .zip(segs.last())
                    .is_some_and(|(f, l)| f.start().distance(l.end()) <= 1e-3);
            ArcPolyline2D {
                segments: segs,
                closed: is_closed,
            }
        })
        .collect()
}

fn shift_seam_to_longest_segment_midpoint(poly: &ArcPolyline2D) -> ArcPolyline2D {
    if !poly.closed || poly.segments.is_empty() {
        return poly.clone();
    }
    let mut best_mid_s = 0.0;
    let mut best_len = -1.0_f64;
    let mut accum = 0.0;
    for seg in &poly.segments {
        let len = seg.length();
        if len > best_len {
            best_len = len;
            best_mid_s = accum + 0.5 * len;
        }
        accum += len;
    }
    poly.rotate_closed_seam(best_mid_s)
}

#[derive(Debug, Clone, Default)]
struct ResolvedContourTabs {
    markers: Vec<TabMarker3D>,
    anchor_pts_xy: Vec<DVec2>,
    inner_closed_s_mm: Vec<Vec<f64>>,
}

struct ResolveContourTabsSpec<'a> {
    contour_index: usize,
    src_poly: &'a ArcPolyline2D,
    src_tab_s_norms: &'a [f64],
    base_sign: f64,
    tool_r: f64,
    radial_leave: f64,
    target_bottom_z: f64,
    tabs: &'a HoldingTabsConfig,
    stock_clip_region: Option<&'a RegionSet2D>,
}

/// Resolves holding tabs against the innermost closed offset loop at `target_bottom_z` so that:
/// 1. `TabMarker3D` markers match the exact seam-clamped, non-overlapping lifted tab ramp centers.
/// 2. All outer roughing passes and upper Z-levels share the exact same tab centers without drift.
fn resolve_contour_tabs(spec: &ResolveContourTabsSpec<'_>) -> ResolvedContourTabs {
    let &ResolveContourTabsSpec {
        contour_index,
        src_poly,
        src_tab_s_norms,
        base_sign,
        tool_r,
        radial_leave,
        target_bottom_z,
        tabs,
        stock_clip_region,
    } = spec;

    let is_tri = matches!(tabs.profile, TabProfileKind::Triangular { .. });
    let tab_width = tabs.width.value_mm.max(0.5);
    let tab_height = tabs.height.value_mm.max(0.1);
    let tab_top_z = target_bottom_z + tabs.height.value_mm.max(0.0);
    let src_perim = src_poly.perimeter().max(1e-6);

    let mut out = ResolvedContourTabs::default();

    let inner_offset_mag = if base_sign == 0.0 {
        0.0
    } else {
        (tool_r + radial_leave).max(0.0)
    };
    let inner_loops = offset_polyline(src_poly, base_sign * inner_offset_mag);

    if target_bottom_z < tab_top_z - 1e-5 {
        for raw_loop in inner_loops {
            let base_poly = if raw_loop.closed {
                shift_seam_to_longest_segment_midpoint(&raw_loop)
            } else {
                raw_loop
            };
            if base_poly.perimeter() <= 1e-4 {
                continue;
            }
            let clipped_polys = if let Some(stock_reg) = stock_clip_region {
                clip_contour_to_region_exact(&base_poly, stock_reg)
            } else {
                vec![base_poly]
            };
            for poly in clipped_polys {
                if !poly.closed || poly.perimeter() <= 1e-4 {
                    continue;
                }
                let raw_centers_s_mm: Vec<f64> = src_tab_s_norms
                    .iter()
                    .filter_map(|&sn| {
                        let (src_pt, _) = src_poly.sample_at_fraction(sn)?;
                        poly.project_point(src_pt).map(|pr| pr.s_mm)
                    })
                    .collect();
                let intervals = build_sorted_tab_intervals(
                    poly.perimeter(),
                    &raw_centers_s_mm,
                    tabs,
                    tool_r,
                    target_bottom_z,
                    tab_top_z,
                );
                let mut loop_s_mm = Vec::with_capacity(intervals.len());
                for tab in intervals {
                    loop_s_mm.push(tab.center_s_mm);
                    if let Some((offset_pt, offset_tan)) = poly.eval_at_distance(tab.center_s_mm) {
                        out.anchor_pts_xy.push(offset_pt);
                        if let Some(src_proj) = src_poly.project_point(offset_pt) {
                            let s_norm = (src_proj.s_mm / src_perim).rem_euclid(1.0);
                            let tan_xy = if offset_tan.length_squared() > 1e-8 {
                                offset_tan.normalize_or_zero()
                            } else {
                                src_poly
                                    .eval_at_distance(src_proj.s_mm)
                                    .map_or(DVec2::X, |(_, t)| t.normalize_or_zero())
                            };
                            out.markers.push(TabMarker3D {
                                center_wcs: DVec3::new(
                                    src_proj.point.x,
                                    src_proj.point.y,
                                    target_bottom_z,
                                ),
                                tangent_xy: tan_xy,
                                width_mm: tab_width,
                                height_mm: tab_height,
                                is_triangular: is_tri,
                                contour_index,
                                s_norm,
                            });
                        }
                    }
                }
                out.inner_closed_s_mm.push(loop_s_mm);
            }
        }
    }

    // Fallback when no closed innermost offset loop produced intervals (e.g. clipped open or zero-height tabs)
    if out.markers.is_empty() {
        for &s_norm in src_tab_s_norms {
            if let Some((pt2, tan2)) = src_poly.sample_at_fraction(s_norm) {
                out.anchor_pts_xy.push(pt2);
                out.markers.push(TabMarker3D {
                    center_wcs: DVec3::new(pt2.x, pt2.y, target_bottom_z),
                    tangent_xy: tan2,
                    width_mm: tab_width,
                    height_mm: tab_height,
                    is_triangular: is_tri,
                    contour_index,
                    s_norm,
                });
            }
        }
    }

    out
}

fn resolve_tab_s_norms(
    contour_index: usize,
    poly: &ArcPolyline2D,
    tabs: &HoldingTabsConfig,
    tool_d: f64,
) -> Vec<f64> {
    let perim = poly.perimeter();
    if perim <= 1e-3 {
        return Vec::new();
    }
    match &tabs.placement {
        TabPlacementMode::Manual => tabs
            .manual_anchors
            .iter()
            .filter(|a| a.contour_index == contour_index)
            .map(|a| a.s_norm.clamp(0.0, 1.0))
            .collect(),
        TabPlacementMode::Automatic {
            count,
            by_spacing,
            target_spacing,
        } => {
            let n_tabs = if *by_spacing && target_spacing.value_mm > 1.0 {
                (perim / target_spacing.value_mm).round().clamp(1.0, 64.0) as usize
            } else {
                (*count).clamp(1, 64) as usize
            };

            // Build candidate safe segments (`Line` or `Arc` with `radius >= 2.0 * tool_d` and length `>= tab_width`)
            let min_arc_r = 2.0 * tool_d;
            let mut out = Vec::with_capacity(n_tabs);
            for i in 0..n_tabs {
                let ideal_frac = (i as f64 + 0.5) / (n_tabs as f64);
                let best_frac = nudge_tab_away_from_corners(poly, ideal_frac, min_arc_r);
                out.push(best_frac);
            }
            out
        }
    }
}

/// Nudges an automatic tab candidate within `±0.08 * perimeter` so it lands away from segment
/// vertices and avoids tight corner arcs (`radius < min_arc_r`).
fn nudge_tab_away_from_corners(poly: &ArcPolyline2D, ideal_frac: f64, min_arc_r: f64) -> f64 {
    let perim = poly.perimeter();
    if perim <= 1e-6 {
        return ideal_frac;
    }

    let score_s = |frac: f64| -> f64 {
        let f = frac.rem_euclid(1.0);
        let target_s = f * perim;
        let mut accum = 0.0;
        for seg in &poly.segments {
            let len = seg.length();
            if accum + len >= target_s {
                let dist_to_ends = (target_s - accum).min((accum + len) - target_s);
                let tight_arc_penalty = match *seg {
                    ArcSegment2D::Arc { radius, .. } if radius < min_arc_r => -1_000.0,
                    _ => 0.0,
                };
                let drift_penalty = -15.0 * (f - ideal_frac).abs();
                return dist_to_ends + tight_arc_penalty + drift_penalty;
            }
            accum += len;
        }
        0.0
    };

    let mut best_f = ideal_frac;
    let mut best_score = score_s(ideal_frac);
    for step in -8..=8 {
        let cand = (ideal_frac + (step as f64) * 0.01).rem_euclid(1.0);
        let sc = score_s(cand);
        if sc > best_score {
            best_score = sc;
            best_f = cand;
        }
    }
    best_f
}

struct SpiralContourEmitSpec<'a> {
    poly: &'a ArcPolyline2D,
    base_sign: f64,
    z_levels: &'a [f64],
    target_bottom_z: f64,
    cut_feed: f64,
    cut_role: MotionRole,
}

struct SingleDepthContourPassSpec<'a> {
    poly: &'a ArcPolyline2D,
    base_sign: f64,
    z_cut: f64,
    target_bottom_z: f64,
    tab_centers_s_mm: &'a [f64],
    tool_r: f64,
    cut_feed: f64,
    cut_role: MotionRole,
    avoid_z: Option<&'a RegionSet2D>,
}

struct LeadArcSpec<'a> {
    poly: &'a ArcPolyline2D,
    anchor_pt: DVec2,
    anchor_tan: DVec2,
    base_sign: f64,
    z_cut: f64,
    retract_z: f64,
    avoid_z: Option<&'a RegionSet2D>,
}

fn emit_continuous_spiral_contour(
    ctx: &StrategyExecContext<'_>,
    params: &Contour2DParams,
    builder: &mut ToolpathBuilder,
    spec: &SpiralContourEmitSpec<'_>,
) {
    let &SpiralContourEmitSpec {
        poly,
        base_sign,
        z_levels,
        target_bottom_z,
        cut_feed,
        cut_role,
    } = spec;
    let Some((entry_pt, entry_tan)) = poly.sample_at_fraction(0.0) else {
        return;
    };
    let retract_z = ctx.safe_retract_z();
    let start_z = ctx.heights.top_z_wcs;

    emit_approach_and_lead_in(
        ctx,
        &ctx.linking.lead_in,
        builder,
        &LeadArcSpec {
            poly,
            anchor_pt: entry_pt,
            anchor_tan: entry_tan,
            base_sign,
            z_cut: start_z,
            retract_z,
            avoid_z: None,
        },
    );

    if params.wear_comp_metadata && base_sign != 0.0 {
        builder.push_event(ClEvent::CutterComp {
            mode: if base_sign > 0.0 {
                CutterCompMode::WearLeft
            } else {
                CutterCompMode::WearRight
            },
        });
    }

    // Spiral continuously down through each Z level per revolution around `poly`
    let mut prev_z = start_z;
    for &z_lvl in z_levels {
        builder.pass_count += 1;
        builder.emit_polyline_2d_z_interp(poly, prev_z, z_lvl, cut_feed, MotionRole::Ramp);
        prev_z = z_lvl;
    }

    // Flat 360° cleanup lap at `target_bottom_z` + seam overlap!
    builder.pass_count += 1;
    builder.emit_polyline_2d_z_interp(poly, target_bottom_z, target_bottom_z, cut_feed, cut_role);
    let overlap = ctx
        .linking
        .seam_overlap
        .value_mm
        .clamp(0.0, 0.25 * poly.perimeter());
    if overlap > 1e-4 {
        let ov_slice = poly.slice_interval(0.0, overlap);
        builder.emit_polyline_2d_z_interp(
            &ov_slice,
            target_bottom_z,
            target_bottom_z,
            cut_feed,
            cut_role,
        );
    }

    if params.wear_comp_metadata && base_sign != 0.0 {
        builder.push_event(ClEvent::CutterComp {
            mode: CutterCompMode::Off,
        });
    }

    let exit_s = overlap;
    if let Some((exit_pt, exit_tan)) = poly.eval_at_distance(exit_s) {
        let lead_out_cfg = if ctx.linking.lead_out_same_as_in {
            &ctx.linking.lead_in
        } else {
            &ctx.linking.lead_out
        };
        emit_lead_out_and_retract(
            ctx,
            lead_out_cfg,
            builder,
            &LeadArcSpec {
                poly,
                anchor_pt: exit_pt,
                anchor_tan: exit_tan,
                base_sign,
                z_cut: target_bottom_z,
                retract_z,
                avoid_z: None,
            },
        );
    }
}

fn emit_single_depth_contour_pass(
    ctx: &StrategyExecContext<'_>,
    params: &Contour2DParams,
    builder: &mut ToolpathBuilder,
    spec: &SingleDepthContourPassSpec<'_>,
) {
    let &SingleDepthContourPassSpec {
        poly,
        base_sign,
        z_cut,
        target_bottom_z,
        tab_centers_s_mm,
        tool_r,
        cut_feed,
        cut_role,
        avoid_z,
    } = spec;
    let Some((entry_pt, entry_tan)) = poly.sample_at_fraction(0.0) else {
        return;
    };
    let retract_z = ctx.safe_retract_z();
    builder.pass_count += 1;

    // Linear ramp along closed contour when Lead-In is disabled and EntryStrategy::LinearRamp is requested!
    let use_profile_ramp = poly.closed
        && !ctx.linking.lead_in.enabled
        && matches!(
            ctx.linking.entry_mode,
            EntryStrategy::LinearRamp | EntryStrategy::HelicalRamp
        );

    if use_profile_ramp {
        let ramp_start_z = (z_cut + ctx.passes.max_stepdown.value_mm).min(ctx.heights.top_z_wcs);
        if let Some(cur) = builder.current_pos()
            && cur.z < retract_z - 1e-6
        {
            builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
        }
        builder.rapid_to(DVec3::new(entry_pt.x, entry_pt.y, retract_z));
        builder.rapid_to(DVec3::new(entry_pt.x, entry_pt.y, ctx.heights.feed_z_wcs));
        builder.linear_to(
            DVec3::new(entry_pt.x, entry_pt.y, ramp_start_z),
            ctx.cutting.plunge_feed_mm_min,
            MotionRole::Plunge,
        );
        let angle_rad = ctx.linking.ramp_angle_deg.clamp(0.5, 30.0).to_radians();
        let needed_len = ((ramp_start_z - z_cut).max(0.0)) / angle_rad.tan();
        let perim = poly.perimeter();
        let full_laps = (needed_len / perim).floor() as usize;
        let rem_len = needed_len - (full_laps as f64) * perim;
        let mut cur_z = ramp_start_z;
        let dz_per_mm = if needed_len > 1e-6 {
            (ramp_start_z - z_cut) / needed_len
        } else {
            0.0
        };
        for _ in 0..full_laps {
            let next_z = (cur_z - dz_per_mm * perim).max(z_cut);
            builder.emit_polyline_2d_z_interp(
                poly,
                cur_z,
                next_z,
                ctx.cutting.ramp_feed_mm_min,
                MotionRole::Ramp,
            );
            cur_z = next_z;
        }
        if rem_len > 1e-4 {
            let sub = poly.slice_interval(0.0, rem_len);
            builder.emit_polyline_2d_z_interp(
                &sub,
                cur_z,
                z_cut,
                ctx.cutting.ramp_feed_mm_min,
                MotionRole::Ramp,
            );
            // Complete the rest of the loop back to s=0 at z_cut so the full pass starts cleanly at s=0
            let tail = poly.slice_interval(rem_len, perim);
            builder.emit_polyline_2d_z_interp(&tail, z_cut, z_cut, cut_feed, cut_role);
        }
    } else {
        emit_approach_and_lead_in(
            ctx,
            &ctx.linking.lead_in,
            builder,
            &LeadArcSpec {
                poly,
                anchor_pt: entry_pt,
                anchor_tan: entry_tan,
                base_sign,
                z_cut,
                retract_z,
                avoid_z,
            },
        );
    }

    if params.wear_comp_metadata && base_sign != 0.0 {
        builder.push_event(ClEvent::CutterComp {
            mode: if base_sign > 0.0 {
                CutterCompMode::WearLeft
            } else {
                CutterCompMode::WearRight
            },
        });
    }

    // Check if Holding Tabs are active at `z_cut`!
    let tab_top_z = target_bottom_z + params.tabs.height.value_mm.max(0.0);
    let active_tabs = if poly.closed && !tab_centers_s_mm.is_empty() && z_cut < tab_top_z - 1e-5 {
        build_sorted_tab_intervals(
            poly.perimeter(),
            tab_centers_s_mm,
            &params.tabs,
            tool_r,
            z_cut,
            tab_top_z,
        )
    } else {
        Vec::new()
    };

    if active_tabs.is_empty() {
        builder.emit_polyline_2d_z_interp(poly, z_cut, z_cut, cut_feed, cut_role);
    } else {
        emit_contour_with_holding_tabs(ctx, builder, poly, z_cut, &active_tabs, cut_feed, cut_role);
    }

    // Seam overlap on closed contours (when `s=0` is not inside a tab)
    let mut exit_s = if poly.closed { 0.0 } else { poly.perimeter() };
    if poly.closed && active_tabs.is_empty() {
        let overlap = ctx
            .linking
            .seam_overlap
            .value_mm
            .clamp(0.0, 0.25 * poly.perimeter());
        if overlap > 1e-4 {
            let ov_slice = poly.slice_interval(0.0, overlap);
            builder.emit_polyline_2d_z_interp(&ov_slice, z_cut, z_cut, cut_feed, cut_role);
            exit_s = overlap;
        }
    }

    if params.wear_comp_metadata && base_sign != 0.0 {
        builder.push_event(ClEvent::CutterComp {
            mode: CutterCompMode::Off,
        });
    }

    if let Some((exit_pt, exit_tan)) = poly.eval_at_distance(exit_s) {
        let lead_out_cfg = if ctx.linking.lead_out_same_as_in {
            &ctx.linking.lead_in
        } else {
            &ctx.linking.lead_out
        };
        emit_lead_out_and_retract(
            ctx,
            lead_out_cfg,
            builder,
            &LeadArcSpec {
                poly,
                anchor_pt: exit_pt,
                anchor_tan: exit_tan,
                base_sign,
                z_cut,
                retract_z,
                avoid_z,
            },
        );
    } else if let Some(cur) = builder.current_pos() {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }
}

fn build_sorted_tab_intervals(
    perim: f64,
    centers_s_mm: &[f64],
    tabs: &HoldingTabsConfig,
    tool_r: f64,
    z_cut: f64,
    tab_top_z: f64,
) -> Vec<TabInterval> {
    let dz = (tab_top_z - z_cut).max(0.0);
    let half_flat = 0.5 * tabs.width.value_mm.max(0.5) + tool_r;

    let mut list = Vec::with_capacity(centers_s_mm.len());
    for &raw_c in centers_s_mm {
        let c = raw_c.rem_euclid(perim);
        let (ramp_len, apex_half, is_tri) = match tabs.profile {
            TabProfileKind::Rectangular => (0.0, half_flat, false),
            TabProfileKind::Triangular { ramp_angle_deg } => {
                let rad = ramp_angle_deg.clamp(5.0, 80.0).to_radians();
                let r_len = dz / rad.tan();
                // Smooth apex bridge (`tool_r` + small flat crown) with symmetric sloped sides!
                let crown_half = tool_r + 0.15 * tabs.width.value_mm.max(0.4);
                (r_len, crown_half, true)
            }
        };
        let total_half = (apex_half + ramp_len).min(0.42 * perim);
        // Avoid wrapping across seam `s = 0` so single-pass interval slicing is monotonic `[0..perim]`
        let c_clamped = c.clamp(
            total_half + 1e-3,
            (perim - total_half - 1e-3).max(total_half + 1e-3),
        );
        if c_clamped + total_half >= perim {
            continue;
        }
        list.push(TabInterval {
            center_s_mm: c_clamped,
            enter_s_mm: (c_clamped - total_half).max(0.0),
            apex_start_s_mm: (c_clamped - apex_half).max(0.0),
            apex_end_s_mm: (c_clamped + apex_half).min(perim),
            exit_s_mm: (c_clamped + total_half).min(perim),
            tab_top_z_wcs: tab_top_z,
            is_triangular: is_tri,
        });
    }

    list.sort_by(|a, b| a.enter_s_mm.total_cmp(&b.enter_s_mm));

    // Drop any overlapping duplicate tabs
    let mut non_overlapping: Vec<TabInterval> = Vec::with_capacity(list.len());
    for item in list {
        if non_overlapping
            .last()
            .is_none_or(|prev| item.enter_s_mm > prev.exit_s_mm + 1e-3)
        {
            non_overlapping.push(item);
        }
    }
    non_overlapping
}

fn emit_contour_with_holding_tabs(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    poly: &ArcPolyline2D,
    z_cut: f64,
    tabs: &[TabInterval],
    cut_feed: f64,
    cut_role: MotionRole,
) {
    let perim = poly.perimeter();
    let mut cursor_s = 0.0_f64;

    for tab in tabs {
        // 1. Cut normally at `z_cut` from `cursor_s` up to `tab.enter_s_mm`
        if tab.enter_s_mm > cursor_s + 1e-4 {
            let cut_seg = poly.slice_interval(cursor_s, tab.enter_s_mm);
            builder.emit_polyline_2d_z_interp(&cut_seg, z_cut, z_cut, cut_feed, cut_role);
        }

        if tab.is_triangular {
            // 2a. Smooth 3D linear Z-ramp UP along the contour curve to `tab_top_z_wcs`!
            if tab.apex_start_s_mm > tab.enter_s_mm + 1e-4 {
                let up_seg = poly.slice_interval(tab.enter_s_mm, tab.apex_start_s_mm);
                builder.emit_polyline_2d_z_interp(
                    &up_seg,
                    z_cut,
                    tab.tab_top_z_wcs,
                    ctx.cutting.ramp_feed_mm_min,
                    MotionRole::TabRamp,
                );
            }
            // Crown across tab apex
            if tab.apex_end_s_mm > tab.apex_start_s_mm + 1e-4 {
                let crown_seg = poly.slice_interval(tab.apex_start_s_mm, tab.apex_end_s_mm);
                builder.emit_polyline_2d_z_interp(
                    &crown_seg,
                    tab.tab_top_z_wcs,
                    tab.tab_top_z_wcs,
                    cut_feed,
                    MotionRole::TabRamp,
                );
            }
            // Smooth 3D linear Z-ramp DOWN along the contour curve back to `z_cut`!
            if tab.exit_s_mm > tab.apex_end_s_mm + 1e-4 {
                let down_seg = poly.slice_interval(tab.apex_end_s_mm, tab.exit_s_mm);
                builder.emit_polyline_2d_z_interp(
                    &down_seg,
                    tab.tab_top_z_wcs,
                    z_cut,
                    ctx.cutting.ramp_feed_mm_min,
                    MotionRole::TabRamp,
                );
            }
        } else {
            // 2b. Rectangular tab: vertical feed lift -> bridge across tab -> vertical plunge!
            if let Some((p_in, _)) = poly.eval_at_distance(tab.enter_s_mm) {
                builder.linear_to(
                    DVec3::new(p_in.x, p_in.y, tab.tab_top_z_wcs),
                    ctx.cutting.lead_feed_mm_min,
                    MotionRole::TabRamp,
                );
            }
            let bridge_seg = poly.slice_interval(tab.enter_s_mm, tab.exit_s_mm);
            builder.emit_polyline_2d_z_interp(
                &bridge_seg,
                tab.tab_top_z_wcs,
                tab.tab_top_z_wcs,
                cut_feed,
                MotionRole::TabRamp,
            );
            if let Some((p_out, _)) = poly.eval_at_distance(tab.exit_s_mm) {
                builder.linear_to(
                    DVec3::new(p_out.x, p_out.y, z_cut),
                    ctx.cutting.plunge_feed_mm_min,
                    MotionRole::Plunge,
                );
            }
        }

        let _ = tab.center_s_mm;
        cursor_s = tab.exit_s_mm;
    }

    // 3. Cut remaining tail back to `perim`
    if perim > cursor_s + 1e-4 {
        let tail_seg = poly.slice_interval(cursor_s, perim);
        builder.emit_polyline_2d_z_interp(&tail_seg, z_cut, z_cut, cut_feed, cut_role);
    }
}

fn emit_approach_and_lead_in(
    ctx: &StrategyExecContext<'_>,
    lead: &LeadConfig,
    builder: &mut ToolpathBuilder,
    spec: &LeadArcSpec<'_>,
) {
    let &LeadArcSpec {
        poly,
        anchor_pt: entry_pt,
        anchor_tan: entry_tan,
        base_sign,
        z_cut,
        retract_z,
        avoid_z,
    } = spec;
    let feed_z = ctx.heights.feed_z_wcs;
    if let Some(cur) = builder.current_pos()
        && cur.z < retract_z - 1e-6
    {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }

    if !lead.enabled || base_sign == 0.0 {
        builder.rapid_to(DVec3::new(entry_pt.x, entry_pt.y, retract_z));
        builder.rapid_to(DVec3::new(entry_pt.x, entry_pt.y, feed_z));
        builder.linear_to(
            DVec3::new(entry_pt.x, entry_pt.y, z_cut),
            ctx.cutting.plunge_feed_mm_min,
            MotionRole::Plunge,
        );
        return;
    }

    let aabb_sz = poly.exact_aabb().size();
    let max_safe_r = if poly.closed {
        (0.35 * aabb_sz.x.min(aabb_sz.y)).max(0.2)
    } else {
        50.0
    };
    let r_h = lead.horizontal_radius.value_mm.clamp(0.0, max_safe_r);
    let l_lin = lead.linear_length.value_mm.max(0.0);
    let sweep_rad = lead.horizontal_sweep_deg.clamp(0.0, 180.0).to_radians();
    let r_v = lead.vertical_radius.value_mm.max(0.0);

    let t = entry_tan.normalize_or_zero();
    let n_safe = if base_sign >= 0.0 {
        DVec2::new(-t.y, t.x)
    } else {
        DVec2::new(t.y, -t.x)
    };

    let p_arc_end = entry_pt - t * l_lin;
    let p_arc_start = if r_h > 1e-4 && sweep_rad > 1e-3 {
        p_arc_end + n_safe * (r_h * (1.0 - sweep_rad.cos())) - t * (r_h * sweep_rad.sin())
    } else {
        p_arc_end
    };

    // Optional Vertical Lead-In (`G18` XZ or `G19` YZ if tangent aligns with X/Y, otherwise smooth 3D linear/helical drop)
    let approach_xy = if r_v > 1e-4 && r_h <= 1e-4 {
        p_arc_start - t * r_v
    } else {
        p_arc_start
    };

    // Keep lead-in strictly inside verified overhang-free air when `avoid_model_overhangs` is active
    if let Some(av) = avoid_z {
        let c_in = p_arc_end + n_safe * r_h;
        let signed_sweep = if base_sign >= 0.0 {
            sweep_rad
        } else {
            -sweep_rad
        };
        let approach_ok = is_2d_segment_clear_of_avoid(approach_xy, p_arc_start, av);
        let arc_ok = r_h <= 1e-4
            || sweep_rad <= 1e-3
            || is_2d_arc_clear_of_avoid(p_arc_start, c_in, r_h, signed_sweep, av);
        let lin_ok = l_lin <= 1e-4 || is_2d_segment_clear_of_avoid(p_arc_end, entry_pt, av);
        if !(approach_ok && arc_ok && lin_ok) {
            builder.rapid_to(DVec3::new(entry_pt.x, entry_pt.y, retract_z));
            builder.rapid_to(DVec3::new(entry_pt.x, entry_pt.y, feed_z));
            builder.linear_to(
                DVec3::new(entry_pt.x, entry_pt.y, z_cut),
                ctx.cutting.plunge_feed_mm_min,
                MotionRole::Plunge,
            );
            return;
        }
    }
    let plunge_target_z = if r_v > 1e-4 {
        (z_cut + r_v).min(feed_z)
    } else {
        z_cut
    };

    builder.rapid_to(DVec3::new(approach_xy.x, approach_xy.y, retract_z));
    builder.rapid_to(DVec3::new(approach_xy.x, approach_xy.y, feed_z));
    builder.linear_to(
        DVec3::new(approach_xy.x, approach_xy.y, plunge_target_z),
        ctx.cutting.plunge_feed_mm_min,
        MotionRole::Plunge,
    );

    if r_v > 1e-4 && r_h <= 1e-4 {
        let dz = plunge_target_z - z_cut;
        if t.y.abs() <= 1e-4 && dz > 1e-4 {
            let sign_x = t.x.signum();
            let center_xz = DVec3::new(p_arc_start.x, p_arc_start.y, z_cut + r_v);
            let sweep = if sign_x > 0.0 {
                std::f64::consts::FRAC_PI_2
            } else {
                -std::f64::consts::FRAC_PI_2
            };
            builder.arc_vertical_plane_to(VerticalArcMove {
                plane: ArcPlane::XZ,
                end_wcs: DVec3::new(p_arc_start.x, p_arc_start.y, z_cut),
                center_wcs: center_xz,
                radius_mm: r_v,
                signed_sweep_rad: sweep,
                feed_mm_min: ctx.cutting.lead_feed_mm_min,
                role: MotionRole::LeadIn,
            });
        } else if t.x.abs() <= 1e-4 && dz > 1e-4 {
            let sign_y = t.y.signum();
            let center_yz = DVec3::new(p_arc_start.x, p_arc_start.y, z_cut + r_v);
            let sweep = if sign_y > 0.0 {
                std::f64::consts::FRAC_PI_2
            } else {
                -std::f64::consts::FRAC_PI_2
            };
            builder.arc_vertical_plane_to(VerticalArcMove {
                plane: ArcPlane::YZ,
                end_wcs: DVec3::new(p_arc_start.x, p_arc_start.y, z_cut),
                center_wcs: center_yz,
                radius_mm: r_v,
                signed_sweep_rad: sweep,
                feed_mm_min: ctx.cutting.lead_feed_mm_min,
                role: MotionRole::LeadIn,
            });
        } else {
            builder.linear_to(
                DVec3::new(p_arc_start.x, p_arc_start.y, z_cut),
                ctx.cutting.lead_feed_mm_min,
                MotionRole::LeadIn,
            );
        }
    }

    if r_h > 1e-4 && sweep_rad > 1e-3 {
        let c_in = p_arc_end + n_safe * r_h;
        builder.arc_xy_to(XyArcMove {
            end_wcs: DVec3::new(p_arc_end.x, p_arc_end.y, z_cut),
            center_xy: c_in,
            radius_mm: r_h,
            ccw: base_sign >= 0.0,
            turns: 0,
            feed_mm_min: ctx.cutting.lead_feed_mm_min,
            role: MotionRole::LeadIn,
        });
    }

    if l_lin > 1e-4 {
        builder.linear_to(
            DVec3::new(entry_pt.x, entry_pt.y, z_cut),
            ctx.cutting.lead_feed_mm_min,
            MotionRole::LeadIn,
        );
    }
}

fn emit_lead_out_and_retract(
    ctx: &StrategyExecContext<'_>,
    lead: &LeadConfig,
    builder: &mut ToolpathBuilder,
    spec: &LeadArcSpec<'_>,
) {
    let &LeadArcSpec {
        poly,
        anchor_pt: exit_pt,
        anchor_tan: exit_tan,
        base_sign,
        z_cut,
        retract_z,
        avoid_z,
    } = spec;
    if lead.enabled && base_sign != 0.0 {
        let aabb_sz = poly.exact_aabb().size();
        let max_safe_r = if poly.closed {
            (0.35 * aabb_sz.x.min(aabb_sz.y)).max(0.2)
        } else {
            50.0
        };
        let r_h = lead.horizontal_radius.value_mm.clamp(0.0, max_safe_r);
        let l_lin = lead.linear_length.value_mm.max(0.0);
        let sweep_rad = lead.horizontal_sweep_deg.clamp(0.0, 180.0).to_radians();

        let t = exit_tan.normalize_or_zero();
        let n_safe = if base_sign >= 0.0 {
            DVec2::new(-t.y, t.x)
        } else {
            DVec2::new(t.y, -t.x)
        };

        let p_arc_start = exit_pt + t * l_lin;
        let c_out = p_arc_start + n_safe * r_h;
        let signed_sweep = if base_sign >= 0.0 {
            sweep_rad
        } else {
            -sweep_rad
        };
        let lead_out_safe = avoid_z.is_none_or(|av| {
            let lin_ok = l_lin <= 1e-4 || is_2d_segment_clear_of_avoid(exit_pt, p_arc_start, av);
            let arc_ok = r_h <= 1e-4
                || sweep_rad <= 1e-3
                || is_2d_arc_clear_of_avoid(p_arc_start, c_out, r_h, signed_sweep, av);
            lin_ok && arc_ok
        });

        if lead_out_safe {
            if l_lin > 1e-4 {
                builder.linear_to(
                    DVec3::new(p_arc_start.x, p_arc_start.y, z_cut),
                    ctx.cutting.lead_feed_mm_min,
                    MotionRole::LeadOut,
                );
            }
            if r_h > 1e-4 && sweep_rad > 1e-3 {
                let p_arc_end = p_arc_start
                    + n_safe * (r_h * (1.0 - sweep_rad.cos()))
                    + t * (r_h * sweep_rad.sin());
                builder.arc_xy_to(XyArcMove {
                    end_wcs: DVec3::new(p_arc_end.x, p_arc_end.y, z_cut),
                    center_xy: c_out,
                    radius_mm: r_h,
                    ccw: base_sign >= 0.0,
                    turns: 0,
                    feed_mm_min: ctx.cutting.lead_feed_mm_min,
                    role: MotionRole::LeadOut,
                });
            }
        }
    }

    if let Some(cur) = builder.current_pos() {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use chip_cad::CadDocument;
    use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DisplayUnit, ParamLength};
    use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
    use chip_tools::{
        CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
        ToolId,
    };

    use crate::{
        BoxAnchor27, ContourCompensation, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem,
        HeightReference, HeightSpec, ManualTabAnchor, MotionRole, Operation, OperationGenRequest,
        OperationKind, SegmentMotion3D, Setup, StockConfig, StrategyParams, TabPlacementMode,
        TabProfileKind, WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath_with_rest,
    };

    fn make_flat_tool(diameter_mm: f64) -> Tool {
        Tool {
            id: ToolId(format!("flat_{diameter_mm}")),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: format!("{diameter_mm}mm Flat"),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm,
                flute_length_mm: 16.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: diameter_mm,
                flutes: 3,
            },
            presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "al",
                name: "Al",
                material: "Al",
                diameter_mm,
                flutes: 3,
                surface_speed_m_min: 220.0,
                chipload_mm_tooth: 0.04,
                default_stepdown_mm: 3.0,
                default_stepover_mm: diameter_mm * 0.4,
                coolant_override: Some(CoolantMode::AirBlast),
            })],
        }
    }

    fn rect_cw(w: f64, h: f64) -> ArcPolyline2D {
        let hx = 0.5 * w;
        let hy = 0.5 * h;
        let pts = [
            DVec2::new(-hx, -hy),
            DVec2::new(-hx, hy),
            DVec2::new(hx, hy),
            DVec2::new(hx, -hy),
        ];
        ArcPolyline2D {
            segments: vec![
                ArcSegment2D::Line {
                    start: pts[0],
                    end: pts[1],
                },
                ArcSegment2D::Line {
                    start: pts[1],
                    end: pts[2],
                },
                ArcSegment2D::Line {
                    start: pts[2],
                    end: pts[3],
                },
                ArcSegment2D::Line {
                    start: pts[3],
                    end: pts[0],
                },
            ],
            closed: true,
        }
    }

    fn make_rect_sketch(sketch_id: &str, w: f64, h: f64) -> (SketchLayer, String) {
        let mut sk = SketchLayer::new(sketch_id, "Rect", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "ent_rect".to_string(),
            name: "Outer Rect".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_polyline(rect_cw(w, h)),
        });
        sk.rebuild_regions(None);
        (sk, "ent_rect".to_string())
    }

    fn make_box_setup(w: f64, h: f64, lz: f64) -> Setup {
        let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(w + 20.0),
            depth_y: ParamLength::from_mm(h + 20.0),
            height_z: ParamLength::from_mm(lz),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(0.0),
            },
        };
        setup
    }

    #[test]
    fn roughing_and_finishing_passes_both_lift_over_holding_tabs() {
        let (lx, ly, lz) = (60.0, 40.0, 8.0);
        let tool_d = 4.0;
        let tool_r = 0.5 * tool_d;
        let tab_height = 2.0;
        let tab_top_z = -lz + tab_height;

        let doc = CadDocument::empty();
        let (sk, ent_id) = make_rect_sketch("sk_tabs_rf", lx, ly);
        let setup = make_box_setup(lx, ly, lz);
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();
        let tool = make_flat_tool(tool_d);

        let mut op = Operation::new("op_tabs_rf", "Rough+Finish Tabs", OperationKind::Contour2D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some("al".to_string());
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_tabs_rf".to_string(),
            entity_id: ent_id,
            reverse: false,
            side_flip: false,
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(3.5);
        if let StrategyParams::Contour2D(p) = op.strategy_mut() {
            p.compensation = ContourCompensation::LeftClimb;
            p.roughing_passes = 2;
            p.roughing_stepover = ParamLength::from_mm(1.5);
            p.finish_passes = 1;
            p.finish_stepover = ParamLength::from_mm(0.3);
            p.tabs.enabled = true;
            p.tabs.placement = TabPlacementMode::Manual;
            p.tabs.manual_anchors = vec![
                ManualTabAnchor {
                    contour_index: 0,
                    s_norm: 0.10, // on -X edge
                    world_point_mm: chip_math::DVec3::ZERO,
                },
                ManualTabAnchor {
                    contour_index: 0,
                    s_norm: 0.60, // on +X edge
                    world_point_mm: chip_math::DVec3::ZERO,
                },
            ];
            p.tabs.profile = TabProfileKind::Triangular {
                ramp_angle_deg: 30.0,
            };
            p.tabs.width = ParamLength::from_mm(6.0);
            p.tabs.height = ParamLength::from_mm(tab_height);
        }

        let cancel = AtomicBool::new(false);
        let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
            doc: &doc,
            sketches: &[sk],
            setup: &resolved,
            op: &op,
            tool: &tool,
            clearing_tool: None,
            display_unit: DisplayUnit::Millimeter,
            is_first_tool_in_setup: true,
            upstream_rest: &[],
            carryover_stock: None,
            fixtures: &[],
            shared_avoid_regions: &[],
            cancel: &cancel,
        })
        .unwrap();

        assert_eq!(tp.tab_markers_wcs.len(), 2);

        // Verify ALL 3 radial passes (roughing at extra=1.8, roughing at extra=0.3, finishing at extra=0.0)
        // lift to `tab_top_z` over every tab and NEVER cut straight through the tab center below `tab_top_z`!
        let expected_offsets = [tool_r, tool_r + 0.3, tool_r + 1.8];
        for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
            let tab_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
            let tan = tab.tangent_xy.normalize_or_zero();

            for &expected_perp in &expected_offsets {
                let lifted_at_offset = tp.segments_wcs.iter().any(|seg| {
                    let is_ramp = matches!(
                        seg.motion,
                        SegmentMotion3D::Linear {
                            role: MotionRole::TabRamp,
                            ..
                        } | SegmentMotion3D::Arc {
                            role: MotionRole::TabRamp,
                            ..
                        }
                    );
                    if !is_ramp {
                        return false;
                    }
                    let mid = seg.sample_point(0.5);
                    let delta = DVec2::new(mid.x, mid.y) - tab_xy;
                    let along = delta.dot(tan).abs();
                    let perp = delta.perp_dot(tan).abs();
                    along <= 1.0
                        && (perp - expected_perp).abs() <= 0.15
                        && (mid.z - tab_top_z).abs() <= 0.08
                });
                assert!(
                    lifted_at_offset,
                    "tab #{idx} missing TabRamp lift at radial offset {expected_perp:.2} mm"
                );
            }

            // Confirm NO non-rapid segment slices through the tab center at any radial offset below tab_top_z
            for seg in &tp.segments_wcs {
                if matches!(seg.motion, SegmentMotion3D::Rapid) {
                    continue;
                }
                let steps = ((seg.length_mm() / 0.25).ceil() as usize).clamp(2, 32);
                for k in 0..=steps {
                    let p = seg.sample_point(k as f64 / steps as f64);
                    let delta = DVec2::new(p.x, p.y) - tab_xy;
                    let along = delta.dot(tan).abs();
                    let perp = delta.perp_dot(tan).abs();
                    if along < 0.8 && perp <= tool_r + 2.5 {
                        assert!(
                            p.z >= tab_top_z - 0.1,
                            "tab #{idx} sliced at radial offset {perp:.2} mm with Z={:.3} < tab_top_z={tab_top_z:.3}",
                            p.z
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn automatic_tab_markers_align_with_clamped_ramp_centers_near_seam() {
        // Aspect ratio 0.70 with 5 automatic tabs places one candidate right at the shifted
        // longest-edge seam (`s = 0`), triggering seam clamping in `build_sorted_tab_intervals`.
        let (lx, ly, lz) = (60.0, 42.0, 10.0);
        let tool_d = 4.0;
        let tool_r = 0.5 * tool_d;
        let tab_height = 3.0;
        let tab_top_z = -lz + tab_height;

        let doc = CadDocument::empty();
        let (sk, ent_id) = make_rect_sketch("sk_auto_seam", lx, ly);
        let setup = make_box_setup(lx, ly, lz);
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();
        let tool = make_flat_tool(tool_d);

        // Exercise BOTH single-depth and multi-depth (2 Z levels below tab_top_z)
        for multi_depth in [false, true] {
            let mut op = Operation::new("op_auto_seam", "Auto Tabs Seam", OperationKind::Contour2D);
            op.tool_id = Some(tool.id.clone());
            op.preset_id = Some("al".to_string());
            op.selections.push(GeometrySelectionItem::SketchEntity {
                sketch_id: "sk_auto_seam".to_string(),
                entity_id: ent_id.clone(),
                reverse: false,
                side_flip: false,
            });
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
            op.passes.multiple_depths = multi_depth;
            op.passes.max_stepdown = ParamLength::from_mm(1.5);
            if let StrategyParams::Contour2D(p) = op.strategy_mut() {
                p.compensation = ContourCompensation::LeftClimb;
                p.roughing_passes = 1;
                p.finish_passes = 0;
                p.tabs.enabled = true;
                p.tabs.placement = TabPlacementMode::Automatic {
                    count: 5,
                    by_spacing: false,
                    target_spacing: ParamLength::from_mm(50.0),
                };
                p.tabs.profile = TabProfileKind::Triangular {
                    ramp_angle_deg: 30.0,
                };
                p.tabs.width = ParamLength::from_mm(6.0);
                p.tabs.height = ParamLength::from_mm(tab_height);
            }

            let cancel = AtomicBool::new(false);
            let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
                doc: &doc,
                sketches: std::slice::from_ref(&sk),
                setup: &resolved,
                op: &op,
                tool: &tool,
                clearing_tool: None,
                display_unit: DisplayUnit::Millimeter,
                is_first_tool_in_setup: true,
                upstream_rest: &[],
                carryover_stock: None,
                fixtures: &[],
                shared_avoid_regions: &[],
                cancel: &cancel,
            })
            .unwrap();

            assert_eq!(tp.tab_markers_wcs.len(), 5);

            // Cluster contiguous TabRamp apex peaks into lifted ramp center points
            let mut apex_centers: Vec<DVec2> = Vec::new();
            let mut cur_pts: Vec<DVec2> = Vec::new();
            for seg in &tp.segments_wcs {
                let is_ramp = matches!(
                    seg.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::TabRamp,
                        ..
                    } | SegmentMotion3D::Arc {
                        role: MotionRole::TabRamp,
                        ..
                    }
                );
                if is_ramp {
                    if (seg.start_wcs.z - tab_top_z).abs() <= 0.05 {
                        cur_pts.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
                    }
                    if (seg.end_wcs.z - tab_top_z).abs() <= 0.05 {
                        cur_pts.push(DVec2::new(seg.end_wcs.x, seg.end_wcs.y));
                    }
                } else if !cur_pts.is_empty() {
                    let sum = cur_pts.iter().copied().fold(DVec2::ZERO, |a, b| a + b);
                    apex_centers.push(sum / (cur_pts.len() as f64));
                    cur_pts.clear();
                }
            }
            if !cur_pts.is_empty() {
                let sum = cur_pts.iter().copied().fold(DVec2::ZERO, |a, b| a + b);
                apex_centers.push(sum / (cur_pts.len() as f64));
            }

            // Every single tab marker must align within 0.05 mm along contour with an apex center,
            // and EVERY emitted apex center (across all Z levels!) must align with a tab marker!
            for (idx, m) in tp.tab_markers_wcs.iter().enumerate() {
                let m_xy = DVec2::new(m.center_wcs.x, m.center_wcs.y);
                let tan = m.tangent_xy.normalize_or_zero();
                let best_along = apex_centers
                    .iter()
                    .filter_map(|&ap| {
                        let d = ap - m_xy;
                        let perp = d.perp_dot(tan).abs();
                        ((perp - tool_r).abs() <= 0.1).then_some(d.dot(tan).abs())
                    })
                    .min_by(|a, b| a.total_cmp(b))
                    .expect("matching lifted ramp apex");
                assert!(
                    best_along <= 0.05,
                    "multi_depth={multi_depth} marker #{idx} drifted by {best_along:.4} mm along contour"
                );
            }
            for &ap in &apex_centers {
                let matched = tp.tab_markers_wcs.iter().any(|m| {
                    let d = ap - DVec2::new(m.center_wcs.x, m.center_wcs.y);
                    let tan = m.tangent_xy.normalize_or_zero();
                    (d.perp_dot(tan).abs() - tool_r).abs() <= 0.1 && d.dot(tan).abs() <= 0.05
                });
                assert!(
                    matched,
                    "multi_depth={multi_depth} emitted tab ramp apex ({:.2}, {:.2}) did not match any tab marker",
                    ap.x, ap.y
                );
            }
        }
    }
}
