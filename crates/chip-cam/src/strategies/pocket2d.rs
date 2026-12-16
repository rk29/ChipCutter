use std::sync::atomic::{AtomicBool, Ordering};

use chip_geom2d::{
    OffsetRegionNode, PocketRegion2D, build_offset_region_tree, clip_scanline_to_region,
    find_helical_entry_pole,
};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3};

use crate::{
    avoid_regions::clip_polyline_outside_avoid,
    cl_data::MotionRole,
    params::{
        EntryStrategy, LeadConfig, Pocket2DParams, PocketBoundaryMode, PocketPassOrder,
        PocketStrategyKind,
    },
    rest2d::{
        ContourRestClipQuery, PocketRestQuery, RegionSet2D, clip_contour_path_to_rest,
        compute_rest_pocket_work_items,
    },
    rotary::{
        ResolvedRotaryConfig, RotaryAxisKind, rotary_chuck_guard_u, rotary_tailstock_guard_u,
    },
    selection::ExtractedFeature25D,
    strategies::{
        StrategyExecContext,
        adaptive2d::{AdaptiveSliceSpec, generate_adaptive_region_slice},
        compute_z_levels,
    },
    surface3d::{
        PushCutterField, SurfaceCutterProfile, SurfaceMesh3D, clip_2d_contour_outside_overhangs,
        is_2d_arc_clear_of_avoid, is_2d_segment_clear_of_avoid, stock_xy_region,
    },
    toolpath::{ToolpathBuilder, XyArcMove},
    wcs::CamError,
};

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

        // Leave a slight inset from `eroded_region` for the perimeter cleanup pass so scanline ends blend cleanly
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
                let mut chain_segs = vec![chip_math::ArcSegment2D::Line {
                    start: cur_s,
                    end: cur_e,
                }];

                let mut cur_row = r;
                while cur_row + 1 < raw_segments.len() {
                    let next_row = cur_row + 1;
                    // Find closest unvisited span in `next_row` within `2.2 * step` whose chord stays inside `eroded_region`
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
                            chain_segs.push(chip_math::ArcSegment2D::Line {
                                start: cur_e,
                                end: next_s,
                            });
                        }
                        chain_segs.push(chip_math::ArcSegment2D::Line {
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
                let first_pt = chain_segs[0].start();
                let prefer_air =
                    engagement.has_open_air_edges && !raw_floor_outer_ccw.contains_point(first_pt);
                passes.push(PocketSubpath2D {
                    polyline: ArcPolyline2D {
                        segments: chain_segs,
                        closed: false,
                    },
                    entry_region: if passes.is_empty() && !prefer_air {
                        Some(eroded_region.clone())
                    } else {
                        None
                    },
                    prefer_air_entry: prefer_air,
                    role: MotionRole::Cut,
                });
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

/// Generates a **2D Pocket** toolpath (`05-operations.md` §3).
pub fn generate_pocket2d(
    ctx: &StrategyExecContext<'_>,
    params: &Pocket2DParams,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    let tool_d = ctx.tool.geometry.cutting_diameter_mm();
    let tool_r = 0.5 * tool_d;
    let stepover = params.stepover.value_mm;
    if !stepover.is_finite() || stepover <= 0.02 || stepover > tool_d {
        return Err(CamError::InvalidParameter {
            param: "pocket_2d.stepover",
            value: stepover,
            reason: "must be > 0.02 mm and <= tool diameter",
        });
    }

    let radial_leave = ctx.passes.stock_to_leave_radial.value_mm;
    let target_bottom_z = ctx.heights.bottom_z_wcs + ctx.passes.stock_to_leave_axial.value_mm;
    let z_levels = compute_z_levels(
        ctx.heights.top_z_wcs,
        target_bottom_z,
        ctx.passes.multiple_depths,
        ctx.passes.max_stepdown.value_mm,
        ctx.passes.even_stepdowns,
    )?;

    let finish_allowance = if params.finish_wall_pass {
        params.finish_wall_stepover.value_mm.max(0.0)
    } else {
        0.0
    };
    let d_finish = (tool_r + radial_leave).max(0.01);
    let d_rough = d_finish + finish_allowance;

    // `(clearing_region, raw_floor_outer_ccw, has_open_air_edges, skip_outer_finish_pass)`
    let mut raw_pockets: Vec<(PocketRegion2D, ArcPolyline2D, bool, bool)> = Vec::new();
    match params.boundary_mode {
        PocketBoundaryMode::SelectedPockets => {
            for feat in &ctx.selection.features {
                match feat {
                    ExtractedFeature25D::PlanarFace {
                        outer_boundary_wcs,
                        open_outer_segments,
                        raised_islands_wcs,
                        ..
                    } => {
                        let outer_ccw = outer_boundary_wcs.ensure_orientation(true);
                        if params.treat_outer_boundary_as_open {
                            let open_shift = 2.0 * tool_r
                                + radial_leave
                                + finish_allowance
                                + params.open_edge_overhang.value_mm.max(0.5);
                            let mut expanded = RegionSet2D::from_single(PocketRegion2D::new(
                                outer_ccw.clone(),
                                Vec::new(),
                            ))
                            .dilate_outward(open_shift);
                            if !raised_islands_wcs.is_empty() {
                                let mut isl_sets: Vec<RegionSet2D> = raised_islands_wcs
                                    .iter()
                                    .filter(|i| i.closed && !i.segments.is_empty())
                                    .map(|i| {
                                        RegionSet2D::from_single(PocketRegion2D::new(
                                            i.ensure_orientation(true),
                                            Vec::new(),
                                        ))
                                    })
                                    .collect();
                                let isl_union = RegionSet2D::union_many(&mut isl_sets);
                                if !isl_union.is_empty() {
                                    expanded = expanded.difference(&isl_union);
                                }
                            }
                            for reg in expanded.regions {
                                raw_pockets.push((reg, outer_ccw.clone(), true, true));
                            }
                        } else {
                            let has_open = open_outer_segments.iter().any(|&b| b);
                            let base_open_shift = 2.0 * tool_r
                                + radial_leave
                                + finish_allowance
                                + params.open_edge_overhang.value_mm.max(0.2);
                            let open_stock_margin = if has_open {
                                open_edges_stock_margin_mm(
                                    outer_boundary_wcs,
                                    open_outer_segments,
                                    ctx.setup.stock.aabb_wcs(),
                                    ctx.setup.rotary,
                                )
                            } else {
                                0.0
                            };
                            let open_shift = if has_open {
                                base_open_shift + open_stock_margin
                            } else {
                                0.0
                            };
                            let mut region = PocketRegion2D::from_face_with_open_extensions(
                                outer_boundary_wcs,
                                open_outer_segments,
                                raised_islands_wcs,
                                open_shift,
                            );
                            // When different open edges have asymmetric distances to the stock
                            // exterior (e.g. a plateau opening onto a wide lower step on +X while
                            // sitting only 2 mm from stock on -X/-Y/+Y), cap the outward open-air
                            // expansion to `stock + base_open_shift` so we never waste air-cutting
                            // passes tens of millimeters beyond the physical stock boundary.
                            if has_open && open_stock_margin > 1e-4 {
                                let expanded_stock =
                                    ctx.setup.stock.footprint_2d_wcs_offset(base_open_shift);
                                if !expanded_stock.is_empty() {
                                    let stock_aabb = ctx.setup.stock.aabb_wcs();
                                    let feat_aabb = outer_ccw.exact_aabb();
                                    let floor_within_stock = stock_aabb.is_valid()
                                        && feat_aabb.is_valid()
                                        && feat_aabb.min.x >= stock_aabb.min.x - 1e-3
                                        && feat_aabb.max.x <= stock_aabb.max.x + 1e-3
                                        && feat_aabb.min.y >= stock_aabb.min.y - 1e-3
                                        && feat_aabb.max.y <= stock_aabb.max.y + 1e-3;
                                    let mut clipped = RegionSet2D::from_single(region.clone())
                                        .intersect(&expanded_stock);
                                    if !floor_within_stock {
                                        let raw_floor_reg = PocketRegion2D::new(
                                            outer_ccw.clone(),
                                            raised_islands_wcs.clone(),
                                        );
                                        clipped =
                                            clipped.union(&RegionSet2D::from_single(raw_floor_reg));
                                    }
                                    if let Some(best) =
                                        clipped.regions.into_iter().max_by(|a, b| {
                                            a.net_area_mm2().total_cmp(&b.net_area_mm2())
                                        })
                                    {
                                        region = best;
                                    }
                                }
                            }
                            if has_open {
                                let axial_overhang = tool_r
                                    + radial_leave
                                    + finish_allowance
                                    + params.open_edge_overhang.value_mm.max(0.2);
                                region = clip_pocket_region_to_rotary_guards(
                                    region,
                                    outer_ccw.exact_aabb(),
                                    ctx.setup.rotary,
                                    tool_d,
                                    d_finish,
                                    axial_overhang,
                                );
                            }
                            raw_pockets.push((region, outer_ccw, has_open, false));
                        }
                    }
                    ExtractedFeature25D::Contour { polyline_wcs, .. } if polyline_wcs.closed => {
                        let ccw = polyline_wcs.ensure_orientation(true);
                        if params.treat_outer_boundary_as_open {
                            let open_shift = 2.0 * tool_r
                                + radial_leave
                                + finish_allowance
                                + params.open_edge_overhang.value_mm.max(0.5);
                            let expanded = RegionSet2D::from_single(PocketRegion2D::new(
                                ccw.clone(),
                                Vec::new(),
                            ))
                            .dilate_outward(open_shift);
                            for reg in expanded.regions {
                                raw_pockets.push((reg, ccw.clone(), true, true));
                            }
                        } else {
                            raw_pockets.push((
                                PocketRegion2D::new(ccw.clone(), Vec::new()),
                                ccw,
                                false,
                                false,
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        PocketBoundaryMode::ClearOutsideSelectedToStock => {
            let mut boss_sets: Vec<RegionSet2D> = Vec::new();
            for feat in &ctx.selection.features {
                match feat {
                    ExtractedFeature25D::PlanarFace {
                        outer_boundary_wcs, ..
                    } if outer_boundary_wcs.closed && !outer_boundary_wcs.segments.is_empty() => {
                        boss_sets.push(RegionSet2D::from_single(PocketRegion2D::new(
                            outer_boundary_wcs.ensure_orientation(true),
                            Vec::new(),
                        )));
                    }
                    ExtractedFeature25D::Contour { polyline_wcs, .. }
                        if polyline_wcs.closed && !polyline_wcs.segments.is_empty() =>
                    {
                        boss_sets.push(RegionSet2D::from_single(PocketRegion2D::new(
                            polyline_wcs.ensure_orientation(true),
                            Vec::new(),
                        )));
                    }
                    _ => {}
                }
            }
            if boss_sets.is_empty() {
                return Err(CamError::EmptySelection {
                    op_name: ctx.op.name.clone(),
                    op_kind: ctx.op.kind.label(),
                });
            }
            let boss_union = RegionSet2D::union_many(&mut boss_sets);
            let raw_stock = stock_xy_region(ctx.setup);
            if let Some(raw_stock_outer) = raw_stock.regions.first().map(|r| r.outer_ccw.clone()) {
                let open_shift = 2.0 * tool_r
                    + radial_leave
                    + finish_allowance
                    + params.open_edge_overhang.value_mm.max(0.5);
                let expanded_stock = ctx.setup.stock.footprint_2d_wcs_offset(open_shift);
                let clear_set = expanded_stock.difference(&boss_union);
                for reg in clear_set.regions {
                    raw_pockets.push((reg, raw_stock_outer.clone(), true, true));
                }
            }
        }
    }

    if raw_pockets.is_empty() {
        return Err(CamError::EmptySelection {
            op_name: ctx.op.name.clone(),
            op_kind: ctx.op.kind.label(),
        });
    }

    let legacy_strategy_impl: Option<Box<dyn PocketStrategy>> = match &params.strategy {
        PocketStrategyKind::ContourParallel => Some(Box::new(ContourParallelStrategy)),
        PocketStrategyKind::ZigZag { pass_angle_deg } => Some(Box::new(ZigZagPocketStrategy {
            pass_angle_deg: *pass_angle_deg,
        })),
        PocketStrategyKind::Adaptive(_) => None,
    };

    let mut any_valid_region = false;
    let retract_z = ctx.safe_retract_z();
    let stay_down_limit = ctx
        .linking
        .safe_stay_down_distance
        .value_mm
        .max(stepover * 1.6);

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

    for (pkt_region, raw_floor_outer_ccw, has_open, skip_outer_finish) in &raw_pockets {
        ctx.check_cancel()?;

        let finish_regions = pkt_region.erode_inward(d_finish);
        if finish_regions.is_empty() {
            continue;
        }
        any_valid_region = true;

        let rough_regions = pkt_region.erode_inward(d_rough);
        let effective_rough = if rough_regions.is_empty() {
            &finish_regions
        } else {
            &rough_regions
        };

        let inside_out = match params.pass_order {
            PocketPassOrder::InsideOut => true,
            PocketPassOrder::OutsideIn => false,
            PocketPassOrder::Auto => !*has_open,
        };

        let engagement = PocketEngagementParams {
            stepover_mm: stepover,
            inside_out,
            has_open_air_edges: *has_open,
        };

        for (lvl_idx, &z_cut) in z_levels.iter().enumerate() {
            ctx.check_cancel()?;
            let prev_level_z = if lvl_idx == 0 {
                ctx.heights.top_z_wcs
            } else {
                z_levels[lvl_idx - 1]
            };

            // Multi-setup carried-over stock rest filtering: skip Z levels with no remaining
            // solid material and clip clearing regions to carried-over stock + safe overlap!
            let carryover_masks: Option<(RegionSet2D, RegionSet2D)> =
                if let Some(td) = ctx.carryover_stock {
                    let slab_lo = z_cut + 0.01;
                    let slab_hi = prev_level_z.max(z_cut + 0.02) + 0.05;
                    if !td.has_material_in_z_slab(slab_lo, slab_hi, 0.02) {
                        continue;
                    }
                    let mat_polys = td.extract_remaining_material_regions_in_z_slab(
                        slab_lo,
                        slab_hi,
                        tool_r + radial_leave + 0.5,
                    );
                    let mat_mask = crate::rest2d::contours_to_region_set(&mat_polys);
                    if mat_mask.is_empty() {
                        continue;
                    }
                    let tight_polys = td.extract_remaining_material_regions_in_z_slab(
                        slab_lo,
                        slab_hi,
                        tool_r + 0.05,
                    );
                    let tight_mask = crate::rest2d::contours_to_region_set(&tight_polys);
                    Some((mat_mask, tight_mask))
                } else {
                    None
                };

            let rest_enabled = !ctx.passes.rest_machining.is_disabled();
            let base_work_items: Vec<(PocketRegion2D, RegionSet2D)> = if rest_enabled {
                compute_rest_pocket_work_items(&PocketRestQuery {
                    raw_pocket: pkt_region,
                    safe_tool_regions: effective_rough,
                    current_tool_radius_mm: tool_r,
                    radial_stock_to_leave_mm: radial_leave,
                    rest_cfg: &ctx.passes.rest_machining,
                    upstream: ctx.upstream_rest,
                    z_level_wcs: z_cut,
                })
                .into_iter()
                .map(|w| (w.rest_tool_region, w.cleared_air_centers))
                .collect()
            } else {
                effective_rough
                    .iter()
                    .cloned()
                    .map(|r| (r, RegionSet2D::empty()))
                    .collect()
            };

            let mut work_items: Vec<(PocketRegion2D, RegionSet2D)> =
                if let Some((ref mat_mask, ref tight_mask)) = carryover_masks {
                    let mut clipped_items = Vec::new();
                    for (orig_reg, orig_air) in base_work_items {
                        let orig_set = RegionSet2D::from_single(orig_reg);
                        let clipped = orig_set.intersect(mat_mask);
                        if clipped.is_empty() {
                            continue;
                        }
                        let carryover_air = orig_set.difference(tight_mask);
                        let combined_air = if carryover_air.is_empty() {
                            orig_air
                        } else {
                            orig_air.union(&carryover_air)
                        };
                        for sub in clipped.regions {
                            if sub.net_area_mm2() > 0.05 {
                                clipped_items.push((sub, combined_air.clone()));
                            }
                        }
                    }
                    clipped_items
                } else {
                    base_work_items
                };

            let overhang_avoid: Option<RegionSet2D> = overhang_field
                .as_ref()
                .map(|f| f.avoidance_region_z(z_cut))
                .filter(|r| !r.is_empty());
            let combined_avoid: Option<RegionSet2D> =
                match (overhang_avoid.as_ref(), has_avoid_keepout) {
                    (Some(ov), true) => Some(ov.union(&avoid_keepout)),
                    (Some(ov), false) => Some(ov.clone()),
                    (None, true) => Some(avoid_keepout.clone()),
                    (None, false) => None,
                };
            if let Some(ref avoid) = combined_avoid {
                let mut safe_items = Vec::new();
                for (orig_reg, orig_air) in work_items {
                    let diff = RegionSet2D::from_single(orig_reg).difference(avoid);
                    for sub in diff.regions {
                        if sub.net_area_mm2() > 0.05 {
                            safe_items.push((sub, orig_air.clone()));
                        }
                    }
                }
                work_items = safe_items;
            }

            if let PocketStrategyKind::Adaptive(adaptive_params) = &params.strategy {
                for (sub_reg, cleared_air) in &work_items {
                    generate_adaptive_region_slice(
                        ctx,
                        &AdaptiveSliceSpec {
                            sub_reg,
                            finish_reg: None,
                            raw_floor_outer_ccw,
                            has_open_air: *has_open,
                            cleared_air_centers: cleared_air,
                            adaptive_params,
                            prev_level_z,
                            z_cut,
                        },
                        builder,
                    )?;
                }
            } else if let Some(strategy_impl) = &legacy_strategy_impl {
                for (sub_reg, cleared_air) in &work_items {
                    let item_eng = PocketEngagementParams {
                        has_open_air_edges: engagement.has_open_air_edges
                            || !cleared_air.is_empty(),
                        inside_out: if !cleared_air.is_empty() {
                            false
                        } else {
                            engagement.inside_out
                        },
                        ..engagement
                    };
                    let subpaths = strategy_impl.generate_level_passes(
                        sub_reg,
                        raw_floor_outer_ccw,
                        &item_eng,
                        ctx.cancel,
                    )?;

                    for sp in &subpaths {
                        ctx.check_cancel()?;
                        if sp.polyline.segments.is_empty() {
                            continue;
                        }
                        builder.pass_count += 1;

                        // Rotate closed ring seam onto `cleared_air` (when Rest Machining) or closest cursor point!
                        let mut poly = if sp.polyline.closed && !cleared_air.is_empty() {
                            rotate_seam_to_cleared_air(&sp.polyline, cleared_air)
                        } else if sp.polyline.closed
                            && !sp.prefer_air_entry
                            && let Some(cur) = builder.current_pos()
                            && (cur.z - z_cut).abs() <= 1e-4
                            && let Some(proj) = sp.polyline.project_point(DVec2::new(cur.x, cur.y))
                        {
                            sp.polyline.rotate_closed_seam(proj.s_mm)
                        } else {
                            sp.polyline.clone()
                        };

                        let Some((start_xy, _)) = poly.sample_at_fraction(0.0) else {
                            continue;
                        };

                        let can_stay_down = if let Some(cur) = builder.current_pos()
                            && (cur.z - z_cut).abs() <= 1e-4
                        {
                            let cur_xy = DVec2::new(cur.x, cur.y);
                            let dist = cur_xy.distance(start_xy);
                            dist <= stay_down_limit
                                && is_chord_inside_region(cur_xy, start_xy, sub_reg)
                        } else {
                            false
                        };

                        if can_stay_down {
                            builder.linear_to(
                                DVec3::new(start_xy.x, start_xy.y, z_cut),
                                ctx.cutting.lead_feed_mm_min,
                                MotionRole::LinkTransition,
                            );
                        } else if sp.prefer_air_entry || cleared_air.contains_point(start_xy) {
                            retract_and_plunge(ctx, builder, start_xy, z_cut, retract_z);
                        } else if let Some(entry_reg) = &sp.entry_region {
                            emit_pocket_cavity_entry(
                                ctx,
                                builder,
                                &mut PocketCavityEntrySpec {
                                    entry_region: entry_reg,
                                    cavity_region: sub_reg,
                                    first_ring: &mut poly,
                                    ring_start_xy: start_xy,
                                    prev_level_z,
                                    z_cut,
                                    retract_z,
                                },
                            );
                        } else {
                            retract_and_plunge(ctx, builder, start_xy, z_cut, retract_z);
                        }

                        builder.emit_polyline_2d_z_interp(
                            &poly,
                            z_cut,
                            z_cut,
                            ctx.cutting.cutting_feed_mm_min,
                            sp.role,
                        );
                    }
                }
            }

            // Optional Finish Wall Pass around outer boundary & islands (`MotionRole::FinishCut`)
            if params.finish_wall_pass && !rough_regions.is_empty() && !work_items.is_empty() {
                for fin_reg in &finish_regions {
                    let outer_fin = if *has_open {
                        rotate_seam_to_air_overhang(&fin_reg.outer_ccw, raw_floor_outer_ccw)
                    } else if let Some(cur) = builder.current_pos()
                        && let Some(proj) =
                            fin_reg.outer_ccw.project_point(DVec2::new(cur.x, cur.y))
                    {
                        fin_reg.outer_ccw.rotate_closed_seam(proj.s_mm)
                    } else {
                        fin_reg.outer_ccw.clone()
                    };

                    for (loop_idx, loop_poly) in std::iter::once(&outer_fin)
                        .chain(fin_reg.islands_cw.iter())
                        .enumerate()
                    {
                        if loop_idx == 0 && *skip_outer_finish {
                            continue;
                        }
                        let raw_wall = if loop_idx == 0 {
                            raw_floor_outer_ccw
                        } else {
                            &pkt_region.islands_cw
                                [(loop_idx - 1).min(pkt_region.islands_cw.len().saturating_sub(1))]
                        };
                        let mut finish_spans = if rest_enabled {
                            clip_contour_path_to_rest(&ContourRestClipQuery {
                                raw_contour: raw_wall,
                                offset_sign: 1.0,
                                candidate_path: loop_poly,
                                current_tool_radius_mm: tool_r,
                                rest_cfg: &ctx.passes.rest_machining,
                                upstream: ctx.upstream_rest,
                                z_level_wcs: z_cut,
                            })
                        } else {
                            vec![loop_poly.clone()]
                        };
                        // Guard against closed island courtyard holes collapsing during 2D upstream
                        // swept-capsule union: verify directly against upstream cutting segments
                        // whether radial stock exceeding `min_rest_thickness` remains on an island wall.
                        if rest_enabled
                            && loop_idx >= 1
                            && finish_spans.is_empty()
                            && island_wall_has_uncut_rest_stock(
                                raw_wall,
                                &ctx.passes.rest_machining,
                                ctx.upstream_rest,
                                z_cut,
                            )
                        {
                            finish_spans.push(loop_poly.clone());
                        }

                        if let (Some(surf), Some(avoid)) =
                            (overhang_surface.as_ref(), overhang_avoid.as_ref())
                        {
                            finish_spans = finish_spans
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
                            finish_spans = finish_spans
                                .iter()
                                .flat_map(|sp| clip_polyline_outside_avoid(sp, &avoid_keepout))
                                .filter(|sp| sp.perimeter() > 0.05)
                                .collect();
                        }

                        let effective_lead_out = if ctx.linking.lead_out_same_as_in {
                            &ctx.linking.lead_in
                        } else {
                            &ctx.linking.lead_out
                        };
                        for raw_span in &finish_spans {
                            let cur_xy = builder.current_pos().map(|c| DVec2::new(c.x, c.y));
                            let span = if raw_span.closed
                                && ctx.linking.lead_in.enabled
                                && !(*has_open && loop_idx == 0)
                            {
                                choose_lead_safe_finish_seam(
                                    raw_span,
                                    cur_xy,
                                    &ctx.linking.lead_in,
                                    fin_reg,
                                    combined_avoid.as_ref(),
                                )
                            } else {
                                raw_span.clone()
                            };
                            let Some((s_xy, s_tan)) = span.sample_at_fraction(0.0) else {
                                continue;
                            };
                            let lead_in_plan = plan_pocket_finish_lead_in(
                                s_xy,
                                s_tan,
                                &ctx.linking.lead_in,
                                fin_reg,
                                combined_avoid.as_ref(),
                            );
                            let approach_xy = lead_in_plan.as_ref().map_or(s_xy, |p| p.p_arc_start);
                            let stay = builder.current_pos().is_some_and(|cur| {
                                let cur_xy = DVec2::new(cur.x, cur.y);
                                (cur.z - z_cut).abs() <= 1e-4
                                    && cur_xy.distance(approach_xy) <= stay_down_limit
                                    && is_chord_inside_region(cur_xy, approach_xy, fin_reg)
                                    && combined_avoid.as_ref().is_none_or(|av| {
                                        is_2d_segment_clear_of_avoid(cur_xy, approach_xy, av)
                                    })
                            });
                            if stay {
                                if lead_in_plan.is_some() {
                                    if builder.current_pos().is_none_or(|cur| {
                                        DVec2::new(cur.x, cur.y).distance(approach_xy) > 1e-4
                                    }) {
                                        builder.linear_to(
                                            DVec3::new(approach_xy.x, approach_xy.y, z_cut),
                                            ctx.cutting.lead_feed_mm_min,
                                            MotionRole::LinkTransition,
                                        );
                                    }
                                } else {
                                    builder.linear_to(
                                        DVec3::new(s_xy.x, s_xy.y, z_cut),
                                        ctx.cutting.lead_feed_mm_min,
                                        MotionRole::LeadIn,
                                    );
                                }
                            } else {
                                retract_and_plunge(ctx, builder, approach_xy, z_cut, retract_z);
                            }

                            if let Some(plan) = &lead_in_plan {
                                if plan.has_arc {
                                    builder.arc_xy_to(XyArcMove {
                                        end_wcs: DVec3::new(
                                            plan.p_arc_end.x,
                                            plan.p_arc_end.y,
                                            z_cut,
                                        ),
                                        center_xy: plan.center_xy,
                                        radius_mm: plan.radius_mm,
                                        ccw: plan.ccw,
                                        turns: 0,
                                        feed_mm_min: ctx.cutting.lead_feed_mm_min,
                                        role: MotionRole::LeadIn,
                                    });
                                }
                                if plan.has_linear {
                                    builder.linear_to(
                                        DVec3::new(s_xy.x, s_xy.y, z_cut),
                                        ctx.cutting.lead_feed_mm_min,
                                        MotionRole::LeadIn,
                                    );
                                }
                            }

                            builder.pass_count += 1;
                            builder.emit_polyline_2d_z_interp(
                                &span,
                                z_cut,
                                z_cut,
                                ctx.cutting.cutting_feed_mm_min,
                                MotionRole::FinishCut,
                            );

                            let mut exit_s = if span.closed { 0.0 } else { span.perimeter() };
                            if span.closed {
                                let overlap = ctx
                                    .linking
                                    .seam_overlap
                                    .value_mm
                                    .clamp(0.0, 0.25 * span.perimeter());
                                if overlap > 1e-4 {
                                    let ov_slice = span.slice_interval(0.0, overlap);
                                    builder.emit_polyline_2d_z_interp(
                                        &ov_slice,
                                        z_cut,
                                        z_cut,
                                        ctx.cutting.cutting_feed_mm_min,
                                        MotionRole::FinishCut,
                                    );
                                    exit_s = overlap;
                                }
                            }

                            if let Some((exit_pt, exit_tan)) = span.eval_at_distance(exit_s)
                                && let Some(out_plan) = plan_pocket_finish_lead_out(
                                    exit_pt,
                                    exit_tan,
                                    effective_lead_out,
                                    fin_reg,
                                    combined_avoid.as_ref(),
                                )
                            {
                                if out_plan.has_linear {
                                    builder.linear_to(
                                        DVec3::new(
                                            out_plan.p_arc_start.x,
                                            out_plan.p_arc_start.y,
                                            z_cut,
                                        ),
                                        ctx.cutting.lead_feed_mm_min,
                                        MotionRole::LeadOut,
                                    );
                                }
                                if out_plan.has_arc {
                                    builder.arc_xy_to(XyArcMove {
                                        end_wcs: DVec3::new(
                                            out_plan.p_arc_end.x,
                                            out_plan.p_arc_end.y,
                                            z_cut,
                                        ),
                                        center_xy: out_plan.center_xy,
                                        radius_mm: out_plan.radius_mm,
                                        ccw: out_plan.ccw,
                                        turns: 0,
                                        feed_mm_min: ctx.cutting.lead_feed_mm_min,
                                        role: MotionRole::LeadOut,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            if let Some(cur) = builder.current_pos() {
                builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
            }
        }
    }

    if !any_valid_region {
        return Err(CamError::PocketTooNarrowForTool {
            tool_diameter_mm: tool_d + 2.0 * radial_leave,
        });
    }

    Ok(())
}

/// Clamps open-edge pocket expansions on active 4th-axis rotary setups (`XAxis` / `YAxis`):
/// 1. Preserves unmachined bar holding stubs by capping open-edge expansion along the rotary
///    axis `U` to the feature's axial bounds plus `axial_overhang` (while keeping full
///    cross-axis stock-margin clearing across square-bar corners).
/// 2. Enforces any active rotary chuck or tailstock axial keep-out plane so outward overhang
///    never drives a cutter into chuck jaws or tailstock centers.
fn clip_pocket_region_to_rotary_guards(
    region: PocketRegion2D,
    feat_aabb: chip_math::Aabb2,
    rotary: Option<ResolvedRotaryConfig>,
    tool_d: f64,
    d_finish: f64,
    axial_overhang: f64,
) -> PocketRegion2D {
    let Some(rot) = rotary else {
        return region;
    };
    if rot.axis == RotaryAxisKind::ZAxis {
        return region;
    }
    let reg_aabb = region.exact_aabb();
    if !reg_aabb.is_valid() {
        return region;
    }

    // 1. Preserve axial holding stubs beyond the selected feature's rotary-axis span.
    let (mut safe_u_min, mut safe_u_max) = if feat_aabb.is_valid() {
        let ov = axial_overhang.max(0.0);
        match rot.axis {
            RotaryAxisKind::XAxis => (feat_aabb.min.x - ov, feat_aabb.max.x + ov),
            RotaryAxisKind::YAxis => (feat_aabb.min.y - ov, feat_aabb.max.y + ov),
            RotaryAxisKind::ZAxis => return region,
        }
    } else {
        (f64::NEG_INFINITY, f64::INFINITY)
    };

    // 2. Enforce hard chuck & tailstock axial safety planes when configured.
    let pad = (d_finish - 0.01).max(0.0);
    let has_chuck = (rot.chuck_u_max - rot.chuck_u_min).abs() > 1e-6;
    let tail_u = rotary_tailstock_guard_u(&rot, tool_d);
    if has_chuck {
        let chuck_u = rotary_chuck_guard_u(&rot, tool_d);
        if rot.chuck_end_positive {
            safe_u_max = safe_u_max.min(chuck_u + pad);
        } else {
            safe_u_min = safe_u_min.max(chuck_u - pad);
        }
    }
    if let Some(tu) = tail_u {
        if rot.chuck_end_positive {
            safe_u_min = safe_u_min.max(tu - pad);
        } else {
            safe_u_max = safe_u_max.min(tu + pad);
        }
    }

    let (x0, x1, y0, y1, needs_clip) = match rot.axis {
        RotaryAxisKind::XAxis => {
            let needs = reg_aabb.min.x < safe_u_min - 1e-6 || reg_aabb.max.x > safe_u_max + 1e-6;
            (
                reg_aabb.min.x.max(safe_u_min),
                reg_aabb.max.x.min(safe_u_max),
                reg_aabb.min.y - 1.0,
                reg_aabb.max.y + 1.0,
                needs,
            )
        }
        RotaryAxisKind::YAxis => {
            let needs = reg_aabb.min.y < safe_u_min - 1e-6 || reg_aabb.max.y > safe_u_max + 1e-6;
            (
                reg_aabb.min.x - 1.0,
                reg_aabb.max.x + 1.0,
                reg_aabb.min.y.max(safe_u_min),
                reg_aabb.max.y.min(safe_u_max),
                needs,
            )
        }
        RotaryAxisKind::ZAxis => return region,
    };
    if !needs_clip || x1 <= x0 + 1e-4 || y1 <= y0 + 1e-4 {
        return region;
    }

    let p0 = DVec2::new(x0, y0);
    let p1 = DVec2::new(x1, y0);
    let p2 = DVec2::new(x1, y1);
    let p3 = DVec2::new(x0, y1);
    let safe_rect = PocketRegion2D::new(
        ArcPolyline2D {
            segments: vec![
                ArcSegment2D::Line { start: p0, end: p1 },
                ArcSegment2D::Line { start: p1, end: p2 },
                ArcSegment2D::Line { start: p2, end: p3 },
                ArcSegment2D::Line { start: p3, end: p0 },
            ],
            closed: true,
        },
        Vec::new(),
    );
    let clipped =
        RegionSet2D::from_single(region.clone()).intersect(&RegionSet2D::from_single(safe_rect));
    clipped
        .regions
        .into_iter()
        .max_by(|a, b| a.net_area_mm2().total_cmp(&b.net_area_mm2()))
        .unwrap_or(region)
}

/// Computes the maximum outward distance (`[0.0, 25.0] mm`) from open outer segments of a planar
/// pocket boundary to the exterior of `stock_aabb` along each open segment's outward 2D normal.
///
/// On active 4th-axis rotary setups (`XAxis` / `YAxis`), excludes the rotary-axis stock extent
/// so unmachined axial holding stubs do not inflate open-edge clearing distance.
fn open_edges_stock_margin_mm(
    outer_boundary_wcs: &ArcPolyline2D,
    open_outer_segments: &[bool],
    stock_aabb: chip_math::Aabb3,
    rotary: Option<ResolvedRotaryConfig>,
) -> f64 {
    if !stock_aabb.is_valid()
        || outer_boundary_wcs.segments.is_empty()
        || open_outer_segments.len() != outer_boundary_wcs.segments.len()
    {
        return 0.0;
    }

    let ignore_x = matches!(rotary.map(|r| r.axis), Some(RotaryAxisKind::XAxis));
    let ignore_y = matches!(rotary.map(|r| r.axis), Some(RotaryAxisKind::YAxis));

    let (outer_ccw, flags_ccw): (ArcPolyline2D, Vec<bool>) =
        if outer_boundary_wcs.signed_area() >= 0.0 {
            (outer_boundary_wcs.clone(), open_outer_segments.to_vec())
        } else {
            let mut rev = open_outer_segments.to_vec();
            rev.reverse();
            (outer_boundary_wcs.reverse(), rev)
        };

    let mut max_margin = 0.0_f64;
    for (seg, &is_open) in outer_ccw.segments.iter().zip(flags_ccw.iter()) {
        if !is_open {
            continue;
        }
        for t in [0.0_f64, 0.5, 1.0] {
            let Some((p, tangent)) = seg.eval_at(t) else {
                continue;
            };
            // Outward unit normal of a CCW outer loop points to the RIGHT of travel: `(ty, -tx)`.
            let n = DVec2::new(tangent.y, -tangent.x).normalize_or_zero();
            if n.length_squared() < 0.5 {
                continue;
            }
            let tx = if ignore_x {
                f64::INFINITY
            } else if n.x > 1e-9 {
                (stock_aabb.max.x - p.x) / n.x
            } else if n.x < -1e-9 {
                (stock_aabb.min.x - p.x) / n.x
            } else {
                f64::INFINITY
            };
            let ty = if ignore_y {
                f64::INFINITY
            } else if n.y > 1e-9 {
                (stock_aabb.max.y - p.y) / n.y
            } else if n.y < -1e-9 {
                (stock_aabb.min.y - p.y) / n.y
            } else {
                f64::INFINITY
            };
            let exit_dist = tx.min(ty);
            if exit_dist.is_finite() && exit_dist > max_margin {
                max_margin = exit_dist;
            }
        }
    }

    max_margin.clamp(0.0, 25.0)
}

fn island_wall_has_uncut_rest_stock(
    raw_island: &ArcPolyline2D,
    rest_cfg: &crate::params::RestMachiningConfig,
    upstream: &[crate::rest2d::UpstreamSweptInput],
    z_level_wcs: f64,
) -> bool {
    let crate::params::RestMachiningMode::FromPrecedingOperations { source_op_ids } =
        &rest_cfg.mode
    else {
        return false;
    };
    let min_thick = rest_cfg.min_rest_thickness.value_mm.max(0.02);
    let active_upstream: Vec<&crate::rest2d::UpstreamSweptInput> = if source_op_ids.is_empty() {
        upstream.iter().collect()
    } else {
        upstream
            .iter()
            .filter(|u| source_op_ids.iter().any(|id| id == &u.op_id))
            .collect()
    };
    if active_upstream.is_empty() {
        return false;
    }

    let n_samples = 24usize;
    let mut sampled_any = false;
    for i in 0..n_samples {
        let frac = (i as f64 + 0.5) / (n_samples as f64);
        let Some((pt, _)) = raw_island.sample_at_fraction(frac) else {
            continue;
        };
        sampled_any = true;
        let mut min_remaining = f64::INFINITY;
        for up in &active_upstream {
            let r_tool = 0.5 * up.tool_diameter_mm;
            if r_tool <= 1e-4 {
                continue;
            }
            for seg in &up.toolpath.segments_wcs {
                if matches!(seg.motion, crate::toolpath::SegmentMotion3D::Rapid) {
                    continue;
                }
                if seg.start_wcs.z.max(seg.end_wcs.z) > z_level_wcs + 0.03 {
                    continue;
                }
                let d_xy = point_to_segment_xy_distance(pt, seg);
                min_remaining = min_remaining.min(d_xy - r_tool);
                if min_remaining <= min_thick {
                    break;
                }
            }
            if min_remaining <= min_thick {
                break;
            }
        }
        if min_remaining > min_thick {
            return true;
        }
    }
    let _ = sampled_any;
    false
}

fn point_to_segment_xy_distance(pt: DVec2, seg: &crate::toolpath::ToolpathSegment3D) -> f64 {
    let a = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
    let b = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
    match seg.motion {
        crate::toolpath::SegmentMotion3D::Arc {
            plane: crate::cl_data::ArcPlane::XY,
            center_wcs,
            radius_mm,
            signed_sweep_rad,
            ..
        } if radius_mm > 1e-5 => {
            let c = DVec2::new(center_wcs.x, center_wcs.y);
            let a0 = (a.y - c.y).atan2(a.x - c.x);
            let ap = (pt.y - c.y).atan2(pt.x - c.x);
            let in_sweep = if signed_sweep_rad.abs() >= std::f64::consts::TAU - 1e-3 {
                true
            } else if signed_sweep_rad >= 0.0 {
                (ap - a0).rem_euclid(std::f64::consts::TAU) <= signed_sweep_rad + 1e-5
            } else {
                (a0 - ap).rem_euclid(std::f64::consts::TAU) <= (-signed_sweep_rad) + 1e-5
            };
            if in_sweep {
                (pt.distance(c) - radius_mm).abs()
            } else {
                pt.distance(a).min(pt.distance(b))
            }
        }
        _ => {
            let ab = b - a;
            let len2 = ab.length_squared();
            if len2 <= 1e-12 {
                pt.distance(a)
            } else {
                let t = ((pt - a).dot(ab) / len2).clamp(0.0, 1.0);
                pt.distance(a + ab * t)
            }
        }
    }
}

fn rotate_seam_to_cleared_air(poly: &ArcPolyline2D, cleared_air: &RegionSet2D) -> ArcPolyline2D {
    let perim = poly.perimeter();
    if perim <= 1e-4 {
        return poly.clone();
    }
    let mut best_s = 0.0_f64;
    let mut best_dist = f64::INFINITY;
    for i in 0..48 {
        let frac = (i as f64 + 0.5) / 48.0;
        if let Some((pt, _)) = poly.sample_at_fraction(frac) {
            if cleared_air.contains_point(pt) {
                return poly.rotate_closed_seam(frac * perim);
            }
            let d = cleared_air.min_distance_to_boundary(pt);
            if d < best_dist {
                best_dist = d;
                best_s = frac * perim;
            }
        }
    }
    poly.rotate_closed_seam(best_s)
}

fn rotate_seam_to_air_overhang(
    expanded_outer_ccw: &ArcPolyline2D,
    raw_floor_outer_ccw: &ArcPolyline2D,
) -> ArcPolyline2D {
    let perim = expanded_outer_ccw.perimeter();
    if perim <= 1e-4 {
        return expanded_outer_ccw.clone();
    }
    let mut best_s = 0.0_f64;
    let mut best_outside_dist = -1.0_f64;
    for i in 0..32 {
        let frac = (i as f64 + 0.5) / 32.0;
        if let Some((pt, _)) = expanded_outer_ccw.sample_at_fraction(frac)
            && !raw_floor_outer_ccw.contains_point(pt)
        {
            let d = raw_floor_outer_ccw.distance_to_point(pt);
            if d > best_outside_dist {
                best_outside_dist = d;
                best_s = frac * perim;
            }
        }
    }
    if best_outside_dist > 0.0 {
        expanded_outer_ccw.rotate_closed_seam(best_s)
    } else {
        expanded_outer_ccw.clone()
    }
}

struct PocketFinishLeadPlan {
    p_arc_start: DVec2,
    p_arc_end: DVec2,
    center_xy: DVec2,
    radius_mm: f64,
    ccw: bool,
    has_arc: bool,
    has_linear: bool,
    scale_used: f64,
}

#[inline]
fn is_point_inside_or_on_region(pt: DVec2, region: &PocketRegion2D) -> bool {
    region.contains_interior_point(pt) || region.min_boundary_distance(pt) <= 1e-3
}

fn is_segment_inside_or_on_region(a: DVec2, b: DVec2, region: &PocketRegion2D) -> bool {
    let dist = a.distance(b);
    if dist <= 1e-5 {
        return is_point_inside_or_on_region(a, region);
    }
    let steps = ((dist / 0.25).ceil() as usize).clamp(4, 32);
    for i in 0..=steps {
        let t = (i as f64) / (steps as f64);
        if !is_point_inside_or_on_region(a.lerp(b, t), region) {
            return false;
        }
    }
    true
}

fn is_arc_inside_or_on_region(
    start: DVec2,
    center: DVec2,
    radius: f64,
    signed_sweep_rad: f64,
    region: &PocketRegion2D,
) -> bool {
    if radius <= 1e-6 {
        return is_point_inside_or_on_region(start, region);
    }
    let a0 = (start.y - center.y).atan2(start.x - center.x);
    let arc_len = radius * signed_sweep_rad.abs();
    let n = (arc_len / 0.25).ceil().clamp(8.0, 64.0) as usize;
    for k in 0..=n {
        let theta = a0 + signed_sweep_rad * (k as f64 / n as f64);
        let pt = DVec2::new(
            center.x + radius * theta.cos(),
            center.y + radius * theta.sin(),
        );
        if !is_point_inside_or_on_region(pt, region) {
            return false;
        }
    }
    true
}

fn resolve_finish_wall_inward_normal(
    anchor_pt: DVec2,
    t: DVec2,
    fin_reg: &PocketRegion2D,
) -> Option<(DVec2, bool)> {
    let n_left = DVec2::new(-t.y, t.x);
    let n_right = DVec2::new(t.y, -t.x);
    for eps in [0.05_f64, 0.01] {
        if fin_reg.contains_interior_point(anchor_pt + n_left * eps) {
            return Some((n_left, true));
        }
        if fin_reg.contains_interior_point(anchor_pt + n_right * eps) {
            return Some((n_right, false));
        }
    }
    None
}

fn plan_pocket_finish_lead_in(
    anchor_pt: DVec2,
    anchor_tan: DVec2,
    lead: &LeadConfig,
    fin_reg: &PocketRegion2D,
    combined_avoid: Option<&RegionSet2D>,
) -> Option<PocketFinishLeadPlan> {
    if !lead.enabled {
        return None;
    }
    let t = anchor_tan.normalize_or_zero();
    if t.length_squared() < 0.5 {
        return None;
    }
    let (n_safe, ccw) = resolve_finish_wall_inward_normal(anchor_pt, t, fin_reg)?;

    let base_r = lead.horizontal_radius.value_mm.max(0.0);
    let base_lin = lead.linear_length.value_mm.max(0.0);
    let sweep_rad = lead.horizontal_sweep_deg.clamp(0.0, 180.0).to_radians();
    if (base_r <= 1e-4 || sweep_rad <= 1e-3) && base_lin <= 1e-4 {
        return None;
    }

    for &scale in &[1.0_f64, 0.75, 0.5, 0.25] {
        let r_h = base_r * scale;
        let l_lin = base_lin * scale;
        let has_arc = r_h > 1e-4 && sweep_rad > 1e-3;
        let has_linear = l_lin > 1e-4;
        if !has_arc && !has_linear {
            continue;
        }
        if base_r > 0.15 && has_arc && r_h < 0.15 {
            continue;
        }

        let p_arc_end = anchor_pt - t * l_lin;
        let c_in = p_arc_end + n_safe * r_h;
        let p_arc_start = if has_arc {
            p_arc_end + n_safe * (r_h * (1.0 - sweep_rad.cos())) - t * (r_h * sweep_rad.sin())
        } else {
            p_arc_end
        };
        let signed_sweep = if ccw { sweep_rad } else { -sweep_rad };

        if has_arc {
            if !fin_reg.contains_interior_point(p_arc_start) {
                continue;
            }
            if !is_arc_inside_or_on_region(p_arc_start, c_in, r_h, signed_sweep, fin_reg) {
                continue;
            }
        }
        if has_linear && !is_segment_inside_or_on_region(p_arc_end, anchor_pt, fin_reg) {
            continue;
        }
        if let Some(av) = combined_avoid {
            if has_arc && !is_2d_arc_clear_of_avoid(p_arc_start, c_in, r_h, signed_sweep, av) {
                continue;
            }
            if has_linear && !is_2d_segment_clear_of_avoid(p_arc_end, anchor_pt, av) {
                continue;
            }
        }

        return Some(PocketFinishLeadPlan {
            p_arc_start,
            p_arc_end,
            center_xy: c_in,
            radius_mm: r_h,
            ccw,
            has_arc,
            has_linear,
            scale_used: scale,
        });
    }
    None
}

fn plan_pocket_finish_lead_out(
    anchor_pt: DVec2,
    anchor_tan: DVec2,
    lead: &LeadConfig,
    fin_reg: &PocketRegion2D,
    combined_avoid: Option<&RegionSet2D>,
) -> Option<PocketFinishLeadPlan> {
    if !lead.enabled {
        return None;
    }
    let t = anchor_tan.normalize_or_zero();
    if t.length_squared() < 0.5 {
        return None;
    }
    let (n_safe, ccw) = resolve_finish_wall_inward_normal(anchor_pt, t, fin_reg)?;

    let base_r = lead.horizontal_radius.value_mm.max(0.0);
    let base_lin = lead.linear_length.value_mm.max(0.0);
    let sweep_rad = lead.horizontal_sweep_deg.clamp(0.0, 180.0).to_radians();
    if (base_r <= 1e-4 || sweep_rad <= 1e-3) && base_lin <= 1e-4 {
        return None;
    }

    for &scale in &[1.0_f64, 0.75, 0.5, 0.25] {
        let r_h = base_r * scale;
        let l_lin = base_lin * scale;
        let has_arc = r_h > 1e-4 && sweep_rad > 1e-3;
        let has_linear = l_lin > 1e-4;
        if !has_arc && !has_linear {
            continue;
        }
        if base_r > 0.15 && has_arc && r_h < 0.15 {
            continue;
        }

        let p_arc_start = anchor_pt + t * l_lin;
        let c_out = p_arc_start + n_safe * r_h;
        let p_arc_end = if has_arc {
            p_arc_start + n_safe * (r_h * (1.0 - sweep_rad.cos())) + t * (r_h * sweep_rad.sin())
        } else {
            p_arc_start
        };
        let signed_sweep = if ccw { sweep_rad } else { -sweep_rad };

        if has_linear && !is_segment_inside_or_on_region(anchor_pt, p_arc_start, fin_reg) {
            continue;
        }
        if has_arc {
            if !fin_reg.contains_interior_point(p_arc_end) {
                continue;
            }
            if !is_arc_inside_or_on_region(p_arc_start, c_out, r_h, signed_sweep, fin_reg) {
                continue;
            }
        }
        if let Some(av) = combined_avoid {
            if has_linear && !is_2d_segment_clear_of_avoid(anchor_pt, p_arc_start, av) {
                continue;
            }
            if has_arc && !is_2d_arc_clear_of_avoid(p_arc_start, c_out, r_h, signed_sweep, av) {
                continue;
            }
        }

        return Some(PocketFinishLeadPlan {
            p_arc_start,
            p_arc_end,
            center_xy: c_out,
            radius_mm: r_h,
            ccw,
            has_arc,
            has_linear,
            scale_used: scale,
        });
    }
    None
}

fn choose_lead_safe_finish_seam(
    span: &ArcPolyline2D,
    cur_xy: Option<DVec2>,
    lead_in: &LeadConfig,
    fin_reg: &PocketRegion2D,
    combined_avoid: Option<&RegionSet2D>,
) -> ArcPolyline2D {
    if !span.closed || !lead_in.enabled || span.segments.is_empty() {
        return span.clone();
    }
    if let Some((s_xy, s_tan)) = span.sample_at_fraction(0.0)
        && let Some(plan) =
            plan_pocket_finish_lead_in(s_xy, s_tan, lead_in, fin_reg, combined_avoid)
        && (plan.scale_used - 1.0).abs() <= 1e-6
    {
        return span.clone();
    }

    let mut best: Option<(f64, f64, f64)> = None; // (scale_used, metric_lower_is_better, s_mm)
    let mut accum = 0.0_f64;
    for seg in &span.segments {
        let seg_len = seg.length();
        if seg_len > 1e-4
            && let Some((mid_pt, mid_tan)) = seg.eval_at(0.5)
            && let Some(plan) =
                plan_pocket_finish_lead_in(mid_pt, mid_tan, lead_in, fin_reg, combined_avoid)
        {
            let metric = cur_xy.map_or(-seg_len, |c| c.distance_squared(plan.p_arc_start));
            let s_mid = accum + 0.5 * seg_len;
            let is_better = match best {
                None => true,
                Some((prev_scale, prev_metric, _)) => {
                    plan.scale_used > prev_scale + 1e-6
                        || ((plan.scale_used - prev_scale).abs() <= 1e-6 && metric < prev_metric)
                }
            };
            if is_better {
                best = Some((plan.scale_used, metric, s_mid));
            }
        }
        accum += seg_len;
    }

    if let Some((_, _, best_s)) = best {
        span.rotate_closed_seam(best_s)
    } else {
        span.clone()
    }
}

fn is_chord_inside_region(a: DVec2, b: DVec2, region: &PocketRegion2D) -> bool {
    let dist = a.distance(b);
    if dist <= 1e-5 {
        return true;
    }
    let steps = ((dist / 0.5).ceil() as usize).clamp(4, 32);
    for i in 1..steps {
        let t = (i as f64) / (steps as f64);
        if !region.contains_interior_point(a.lerp(b, t)) {
            return false;
        }
    }
    true
}

fn retract_and_plunge(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    xy: DVec2,
    z_cut: f64,
    retract_z: f64,
) {
    if let Some(cur) = builder.current_pos()
        && cur.z < retract_z - 1e-6
    {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }
    builder.rapid_to(DVec3::new(xy.x, xy.y, retract_z));
    builder.rapid_to(DVec3::new(xy.x, xy.y, ctx.heights.feed_z_wcs));
    builder.linear_to(
        DVec3::new(xy.x, xy.y, z_cut),
        ctx.cutting.plunge_feed_mm_min,
        MotionRole::Plunge,
    );
}

struct PocketCavityEntrySpec<'a> {
    entry_region: &'a PocketRegion2D,
    /// Full collision-free eroded pocket cavity containing `entry_region` (used when an inside-out
    /// innermost leaf sliver is narrower than `min_ramp_diameter` despite the cavity being wide).
    cavity_region: &'a PocketRegion2D,
    first_ring: &'a mut ArcPolyline2D,
    ring_start_xy: DVec2,
    prev_level_z: f64,
    z_cut: f64,
    retract_z: f64,
}

struct RingLinearRampSpec<'a> {
    ring: &'a ArcPolyline2D,
    ring_start_xy: DVec2,
    ramp_top_z: f64,
    z_cut: f64,
    angle_rad: f64,
    retract_z: f64,
}

struct ResolvedHelicalEntry {
    center_xy: DVec2,
    radius_mm: f64,
    target_ring_xy: DVec2,
    rotate_ring_seam_s_mm: Option<f64>,
}

/// Resolves a collision-free helical entry pole for `entry_region`, falling back to the full
/// collision-free `cavity_region` when an inside-out innermost leaf ring is narrower than
/// `min_helix_r` due to stepover remainder while still verifying a collision-free transition into
/// `first_ring`.
fn resolve_helical_entry_in_cavity(
    entry_region: &PocketRegion2D,
    cavity_region: &PocketRegion2D,
    first_ring: &ArcPolyline2D,
    ring_start_xy: DVec2,
    min_helix_r: f64,
    max_helix_r: f64,
) -> Option<ResolvedHelicalEntry> {
    // 1. Primary path: if the local entry sub-region already fits `min_helix_r`, keep its exact pole.
    let leaf_pole = find_helical_entry_pole(entry_region);
    if let Some(pole) = leaf_pole
        && pole.max_helix_radius_mm >= min_helix_r
    {
        return Some(ResolvedHelicalEntry {
            center_xy: pole.center_xy,
            radius_mm: pole.max_helix_radius_mm.min(max_helix_r).max(min_helix_r),
            target_ring_xy: ring_start_xy,
            rotate_ring_seam_s_mm: None,
        });
    }

    // 2. Fallback into the full collision-free eroded cavity (`cavity_region`): evaluate candidate
    //    poles locally near the leaf ring first (keeping multi-lobe island pockets inside their own
    //    lobe), then fall back to the cavity-wide pole if needed, always verifying that the bottom
    //    transition chord into `first_ring` stays strictly inside `cavity_region`.
    let eval_candidate = |c: DVec2| -> Option<(ResolvedHelicalEntry, f64, f64)> {
        if !cavity_region.contains_interior_point(c) {
            return None;
        }
        let clr = cavity_region.min_boundary_distance(c);
        if clr < min_helix_r {
            return None;
        }
        let r_helix = clr.min(max_helix_r).max(min_helix_r);
        let h_start = c + DVec2::new(r_helix, 0.0);
        let (target_ring_xy, rotate_ring_seam_s_mm) =
            if is_chord_inside_region(h_start, ring_start_xy, cavity_region) {
                (ring_start_xy, None)
            } else if first_ring.closed
                && let Some(proj) = first_ring.project_point(h_start)
                && is_chord_inside_region(h_start, proj.point, cavity_region)
            {
                (proj.point, Some(proj.s_mm))
            } else {
                return None;
            };
        let link_dist = h_start.distance(target_ring_xy);
        Some((
            ResolvedHelicalEntry {
                center_xy: c,
                radius_mm: r_helix,
                target_ring_xy,
                rotate_ring_seam_s_mm,
            },
            clr,
            link_dist,
        ))
    };

    let mut local_candidates: Vec<DVec2> = Vec::with_capacity(18);
    if let Some(pole) = leaf_pole {
        local_candidates.push(pole.center_xy);
    }
    let leaf_aabb = entry_region.exact_aabb();
    if leaf_aabb.is_valid() {
        local_candidates.push(leaf_aabb.center());
    }
    for i in 0..16 {
        let frac = (i as f64 + 0.5) / 16.0;
        if let Some((pt, _)) = first_ring.sample_at_fraction(frac) {
            local_candidates.push(pt);
        }
    }

    let mut best_local: Option<(ResolvedHelicalEntry, f64, f64)> = None;
    for cand in local_candidates {
        if let Some(res) = eval_candidate(cand) {
            let better = match &best_local {
                None => true,
                Some((prev, prev_clr, prev_dist)) => {
                    if (res.0.radius_mm - prev.radius_mm).abs() > 1e-3 {
                        res.0.radius_mm > prev.radius_mm
                    } else if (res.1 - *prev_clr).abs() > 1e-3 {
                        res.1 > *prev_clr
                    } else {
                        res.2 < *prev_dist
                    }
                }
            };
            if better {
                best_local = Some(res);
            }
        }
    }
    if let Some((entry, _, _)) = best_local {
        return Some(entry);
    }

    // 3. Last resort: evaluate the global widest pole of `cavity_region` (accepted only when a
    //    collision-free straight transition chord into `first_ring` exists inside `cavity_region`).
    find_helical_entry_pole(cavity_region)
        .and_then(|pole| eval_candidate(pole.center_xy))
        .map(|(entry, _, _)| entry)
}

fn emit_pocket_cavity_entry(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    spec: &mut PocketCavityEntrySpec<'_>,
) {
    let entry_region = spec.entry_region;
    let cavity_region = spec.cavity_region;
    let ring_start_xy = spec.ring_start_xy;
    let prev_level_z = spec.prev_level_z;
    let z_cut = spec.z_cut;
    let retract_z = spec.retract_z;

    let tool_d = ctx.tool.geometry.cutting_diameter_mm();
    let ramp_top_z = (prev_level_z + 0.5).min(ctx.heights.feed_z_wcs);
    let angle_rad = ctx.linking.ramp_angle_deg.clamp(0.5, 25.0).to_radians();

    match ctx.linking.entry_mode {
        EntryStrategy::Plunge => {
            retract_and_plunge(ctx, builder, ring_start_xy, z_cut, retract_z);
        }
        EntryStrategy::PreDrilled { point_wcs } => {
            retract_and_plunge(ctx, builder, point_wcs, z_cut, retract_z);
            builder.linear_to(
                DVec3::new(ring_start_xy.x, ring_start_xy.y, z_cut),
                ctx.cutting.lead_feed_mm_min,
                MotionRole::LeadIn,
            );
        }
        EntryStrategy::HelicalRamp => {
            let max_helix_r = (0.42 * tool_d).max(0.05);
            let min_helix_r =
                (0.5 * ctx.linking.min_ramp_diameter.value_mm.max(0.2)).min(max_helix_r);
            if let Some(resolved) = resolve_helical_entry_in_cavity(
                entry_region,
                cavity_region,
                spec.first_ring,
                ring_start_xy,
                min_helix_r,
                max_helix_r,
            ) {
                if let Some(rot_s) = resolved.rotate_ring_seam_s_mm {
                    *spec.first_ring = spec.first_ring.rotate_closed_seam(rot_s);
                }
                let r_helix = resolved.radius_mm;
                let c = resolved.center_xy;
                let target_ring_xy = resolved.target_ring_xy;
                let h_start = c + DVec2::new(r_helix, 0.0);
                let h_opp = c - DVec2::new(r_helix, 0.0);

                if let Some(cur) = builder.current_pos()
                    && cur.z < retract_z - 1e-6
                {
                    builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
                }
                builder.rapid_to(DVec3::new(h_start.x, h_start.y, retract_z));
                builder.rapid_to(DVec3::new(h_start.x, h_start.y, ctx.heights.feed_z_wcs));
                builder.linear_to(
                    DVec3::new(h_start.x, h_start.y, ramp_top_z),
                    ctx.cutting.plunge_feed_mm_min,
                    MotionRole::Plunge,
                );

                let drop = (ramp_top_z - z_cut).max(0.0);
                let pitch = (std::f64::consts::TAU * r_helix * angle_rad.tan())
                    .clamp(0.15, ctx.passes.max_stepdown.value_mm.max(0.5));
                let n_revs = (drop / pitch).ceil().max(1.0) as usize;
                let dz = drop / (n_revs as f64);

                for rev in 1..=n_revs {
                    let z_end = if rev == n_revs {
                        z_cut
                    } else {
                        ramp_top_z - dz * (rev as f64)
                    };
                    let z_mid = 0.5 * (builder.current_pos().map_or(ramp_top_z, |p| p.z) + z_end);
                    builder.arc_xy_to(XyArcMove {
                        end_wcs: DVec3::new(h_opp.x, h_opp.y, z_mid),
                        center_xy: c,
                        radius_mm: r_helix,
                        ccw: true,
                        turns: 0,
                        feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                        role: MotionRole::Ramp,
                    });
                    builder.arc_xy_to(XyArcMove {
                        end_wcs: DVec3::new(h_start.x, h_start.y, z_end),
                        center_xy: c,
                        radius_mm: r_helix,
                        ccw: true,
                        turns: 0,
                        feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                        role: MotionRole::Ramp,
                    });
                }
                // Flat cleanup circle at helix bottom, then feed to `target_ring_xy`!
                builder.arc_xy_to(XyArcMove {
                    end_wcs: DVec3::new(h_opp.x, h_opp.y, z_cut),
                    center_xy: c,
                    radius_mm: r_helix,
                    ccw: true,
                    turns: 0,
                    feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                    role: MotionRole::Ramp,
                });
                builder.arc_xy_to(XyArcMove {
                    end_wcs: DVec3::new(h_start.x, h_start.y, z_cut),
                    center_xy: c,
                    radius_mm: r_helix,
                    ccw: true,
                    turns: 0,
                    feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                    role: MotionRole::Ramp,
                });
                builder.linear_to(
                    DVec3::new(target_ring_xy.x, target_ring_xy.y, z_cut),
                    ctx.cutting.lead_feed_mm_min,
                    MotionRole::LeadIn,
                );
                return;
            }

            // Automatic fallback to Linear Profile Ramp when pocket is narrower than min_ramp_diameter (`05-operations.md` §3)!
            if builder.warnings.is_empty() {
                builder.warnings.push(
                    "Pocket sub-region narrower than min helix diameter; fell back to linear profile ramp."
                        .to_string(),
                );
            }
            emit_linear_ramp_on_ring(
                ctx,
                builder,
                &RingLinearRampSpec {
                    ring: spec.first_ring,
                    ring_start_xy,
                    ramp_top_z,
                    z_cut,
                    angle_rad,
                    retract_z,
                },
            );
        }
        EntryStrategy::LinearRamp => {
            emit_linear_ramp_on_ring(
                ctx,
                builder,
                &RingLinearRampSpec {
                    ring: spec.first_ring,
                    ring_start_xy,
                    ramp_top_z,
                    z_cut,
                    angle_rad,
                    retract_z,
                },
            );
        }
    }
}

fn emit_linear_ramp_on_ring(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    spec: &RingLinearRampSpec<'_>,
) {
    let &RingLinearRampSpec {
        ring,
        ring_start_xy,
        ramp_top_z,
        z_cut,
        angle_rad,
        retract_z,
    } = spec;
    if ring.perimeter() <= 1e-3 {
        retract_and_plunge(ctx, builder, ring_start_xy, z_cut, retract_z);
        return;
    }
    if let Some(cur) = builder.current_pos()
        && cur.z < retract_z - 1e-6
    {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }
    builder.rapid_to(DVec3::new(ring_start_xy.x, ring_start_xy.y, retract_z));
    builder.rapid_to(DVec3::new(
        ring_start_xy.x,
        ring_start_xy.y,
        ctx.heights.feed_z_wcs,
    ));
    builder.linear_to(
        DVec3::new(ring_start_xy.x, ring_start_xy.y, ramp_top_z),
        ctx.cutting.plunge_feed_mm_min,
        MotionRole::Plunge,
    );

    let drop = (ramp_top_z - z_cut).max(0.0);
    let perim = ring.perimeter();
    let needed_len = drop / angle_rad.tan();
    let n_laps = (needed_len / perim).ceil().max(1.0) as usize;
    let dz = drop / (n_laps as f64);
    let mut cur_z = ramp_top_z;
    for lap in 1..=n_laps {
        let next_z = if lap == n_laps {
            z_cut
        } else {
            ramp_top_z - dz * (lap as f64)
        };
        builder.emit_polyline_2d_z_interp(
            ring,
            cur_z,
            next_z,
            ctx.cutting.ramp_feed_mm_min,
            MotionRole::Ramp,
        );
        cur_z = next_z;
    }
    if builder
        .current_pos()
        .is_some_and(|p| DVec2::new(p.x, p.y).distance(ring_start_xy) > 1e-4)
    {
        builder.linear_to(
            DVec3::new(ring_start_xy.x, ring_start_xy.y, z_cut),
            ctx.cutting.lead_feed_mm_min,
            MotionRole::LeadIn,
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use chip_math::{DisplayUnit, ParamLength};
    use chip_tools::{
        CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
        ToolId,
    };

    use crate::{
        GeometrySelectionItem, Operation, OperationGenRequest, PocketStrategyKind, Setup,
        StrategyParams, WorkOffsetSlot, generate_operation_toolpath_with_rest,
    };

    fn rect_ccw_poly(cx: f64, cy: f64, w: f64, h: f64) -> chip_math::ArcPolyline2D {
        let hx = 0.5 * w;
        let hy = 0.5 * h;
        let pts = [
            chip_math::DVec2::new(cx - hx, cy - hy),
            chip_math::DVec2::new(cx + hx, cy - hy),
            chip_math::DVec2::new(cx + hx, cy + hy),
            chip_math::DVec2::new(cx - hx, cy + hy),
        ];
        chip_math::ArcPolyline2D {
            segments: vec![
                chip_math::ArcSegment2D::Line {
                    start: pts[0],
                    end: pts[1],
                },
                chip_math::ArcSegment2D::Line {
                    start: pts[1],
                    end: pts[2],
                },
                chip_math::ArcSegment2D::Line {
                    start: pts[2],
                    end: pts[3],
                },
                chip_math::ArcSegment2D::Line {
                    start: pts[3],
                    end: pts[0],
                },
            ],
            closed: true,
        }
    }

    fn make_pocket_tool(diameter_mm: f64) -> Tool {
        Tool {
            id: ToolId(format!("pkt_{diameter_mm}")),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: format!("{diameter_mm}mm Flat"),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 25.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm,
                flute_length_mm: 16.0,
                overall_length_mm: 55.0,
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
                default_stepdown_mm: 5.0,
                default_stepover_mm: diameter_mm * 0.45,
                coolant_override: Some(CoolantMode::AirBlast),
            })],
        }
    }

    #[test]
    fn genuinely_narrow_slot_pocket_still_falls_back_to_linear_ramp() {
        let tool_d = 5.0;
        // 6.2 mm wide slot with 5.0 mm tool -> eroded cavity is 1.2 mm wide (`max_helix_r = 0.6 mm < min_helix_r = 1.0 mm`)
        let (enc_w, enc_h) = (26.0, 6.2);

        let doc = chip_cad::CadDocument::empty();
        let mut sk = chip_sketch::SketchLayer::new("sk_slot", "Narrow Slot", "setup_1");
        sk.entities.push(chip_sketch::SketchEntityEntry {
            id: "ent_slot".to_string(),
            name: "Narrow Slot".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: chip_sketch::SketchEntity::new_polyline(rect_ccw_poly(0.0, 0.0, enc_w, enc_h)),
        });
        sk.rebuild_regions(None);
        let reg_id = sk.regions[0].id.clone();

        let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
        setup.wcs.origin = crate::WcsOriginMode::StockBoxPoint {
            anchor: crate::BoxAnchor27::TOP_CENTER,
        };
        setup.stock = crate::StockConfig::FixedBox {
            width_x: ParamLength::from_mm(40.0),
            depth_y: ParamLength::from_mm(20.0),
            height_z: ParamLength::from_mm(10.0),
            xy_align: crate::FixedBoxXyAlign::CenterXy,
            z_align: crate::FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(0.0),
            },
        };
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();
        let tool = make_pocket_tool(tool_d);

        let mut op = Operation::new("op_slot", "Narrow Slot", crate::OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some("al".to_string());
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_slot".to_string(),
            region_id: reg_id,
        });
        op.heights.top = crate::HeightSpec::new(crate::HeightReference::StockTop, 0.0);
        op.heights.bottom = crate::HeightSpec::new(crate::HeightReference::StockTop, -4.0);
        op.passes.multiple_depths = false;
        op.linking.entry_mode = crate::EntryStrategy::HelicalRamp;
        op.linking.min_ramp_diameter = ParamLength::from_mm(2.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.boundary_mode = crate::PocketBoundaryMode::SelectedPockets;
            p.strategy = PocketStrategyKind::ContourParallel;
            p.pass_order = crate::PocketPassOrder::InsideOut;
            p.stepover = ParamLength::from_mm(2.0);
            p.finish_wall_pass = false;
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

        let helical_ramp_arcs = tp
            .segments_wcs
            .iter()
            .filter(|s| {
                matches!(
                    s.motion,
                    crate::SegmentMotion3D::Arc {
                        role: crate::MotionRole::Ramp,
                        ..
                    }
                ) && s.end_wcs.z < s.start_wcs.z - 1e-4
            })
            .count();
        assert_eq!(helical_ramp_arcs, 0);
        assert!(
            tp.warnings
                .iter()
                .any(|w| w.contains("narrower than min helix diameter")),
            "expected linear-ramp fallback warning on genuinely narrow slot, got: {:?}",
            tp.warnings
        );
    }

    #[test]
    fn rotary_open_pocket_preserves_axial_holding_stubs_and_clears_cross_axis_margin() {
        use super::{
            ArcPolyline2D, ArcSegment2D, DVec2, DVec3, PocketRegion2D, ResolvedRotaryConfig,
            RotaryAxisKind, clip_pocket_region_to_rotary_guards, open_edges_stock_margin_mm,
        };
        use crate::rotary::{RotaryDirection, RotaryDriveMode, RotaryUnwindMode};

        // 70 mm x 24 mm indexed planar face centered in a 90 mm x 36 mm x 36 mm X-axis bar
        // (10 mm holding stubs at ±X, 6 mm cross-axis stock margin at ±Y).
        let outer = ArcPolyline2D {
            segments: vec![
                ArcSegment2D::Line {
                    start: DVec2::new(-35.0, -12.0),
                    end: DVec2::new(35.0, -12.0),
                },
                ArcSegment2D::Line {
                    start: DVec2::new(35.0, -12.0),
                    end: DVec2::new(35.0, 12.0),
                },
                ArcSegment2D::Line {
                    start: DVec2::new(35.0, 12.0),
                    end: DVec2::new(-35.0, 12.0),
                },
                ArcSegment2D::Line {
                    start: DVec2::new(-35.0, 12.0),
                    end: DVec2::new(-35.0, -12.0),
                },
            ],
            closed: true,
        };
        let all_open = [true, true, true, true];
        let stock_aabb = chip_math::Aabb3 {
            min: DVec3::new(-45.0, -18.0, -18.0),
            max: DVec3::new(45.0, 18.0, 18.0),
        };
        let rot = ResolvedRotaryConfig {
            mode: RotaryDriveMode::Indexed3Plus1,
            axis: RotaryAxisKind::XAxis,
            direction: RotaryDirection::RightHandCcw,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: -45.0,
            stock_u_max: 45.0,
            stock_outer_radius_mm: 25.5,
            clearance_radius_mm: 35.5,
            chuck_end_positive: false,
            chuck_u_min: -65.0,
            chuck_u_max: -45.0,
            chuck_radius_mm: 32.5,
            tailstock_tip_u_mm: None,
            unwind_mode: RotaryUnwindMode::WrapShortestPath,
        };

        // Cross-axis stock margin is 6 mm (±Y), NOT 10 mm (±X holding stub).
        let margin = open_edges_stock_margin_mm(&outer, &all_open, stock_aabb, Some(rot));
        assert!(
            (margin - 6.0).abs() < 1e-6,
            "expected 6.0 mm cross-axis margin ignoring axial stub, got {margin:.4}"
        );

        let tool_d = 6.0;
        let tool_r = 3.0;
        let d_finish = tool_r;
        let base_open_shift = 2.0 * tool_r + 0.5;
        let axial_overhang = tool_r + 0.5;
        let expanded = PocketRegion2D::from_face_with_open_extensions(
            &outer,
            &all_open,
            &[],
            base_open_shift + margin,
        );
        let clipped = clip_pocket_region_to_rotary_guards(
            expanded,
            outer.exact_aabb(),
            Some(rot),
            tool_d,
            d_finish,
            axial_overhang,
        );
        let bb = clipped.exact_aabb();
        assert!(
            (bb.min.x - (-35.0 - axial_overhang)).abs() < 1e-4
                && (bb.max.x - (35.0 + axial_overhang)).abs() < 1e-4,
            "expected axial bounds capped to feature ± {axial_overhang} mm, got [{:.3}, {:.3}]",
            bb.min.x,
            bb.max.x
        );
        assert!(
            bb.min.y <= -18.0 - tool_r && bb.max.y >= 18.0 + tool_r,
            "expected cross-axis bounds to still clear square bar corners (±18 ± tool_r), got [{:.3}, {:.3}]",
            bb.min.y,
            bb.max.y
        );
    }
}
