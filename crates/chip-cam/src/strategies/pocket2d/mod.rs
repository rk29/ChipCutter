mod leads;
mod strategies;
pub(crate) mod vertical_wall;

#[cfg(test)]
mod tests;

use chip_geom2d::PocketRegion2D;
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3};

use crate::{
    avoid_regions::clip_polyline_outside_avoid,
    cl_data::MotionRole,
    params::{Pocket2DParams, PocketBoundaryMode, PocketPassOrder, PocketStrategyKind},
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
        is_2d_segment_clear_of_avoid, stock_xy_region,
    },
    toolpath::{ToolpathBuilder, XyArcMove},
    wcs::CamError,
};

use self::{
    leads::{
        PocketCavityEntrySpec, choose_lead_safe_finish_seam, emit_pocket_cavity_entry,
        is_chord_inside_region, plan_pocket_finish_lead_in, plan_pocket_finish_lead_out,
        retract_and_plunge,
    },
    vertical_wall::{VerticalWallRegionInput, resolve_vertical_wall_pocket_regions},
};

#[allow(unused_imports)]
pub use self::strategies::PocketSubpath2D;
pub use self::strategies::{
    ContourParallelStrategy, PocketEngagementParams, PocketStrategy, ZigZagPocketStrategy,
};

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

    // Explicitly reject sloped / angled chamfer faces selected for 2D Pocket rather than
    // silently dropping them into `EmptySelection`.
    for feat in &ctx.selection.features {
        if let ExtractedFeature25D::ModeledChamfer {
            source_face_id,
            bevel_half_angle_rad,
            ..
        } = feat
        {
            return Err(CamError::UnsupportedPocketFaceOrientation {
                face_id: source_face_id.map_or(0, |f| f.0),
                cos_z: bevel_half_angle_rad.abs().sin(),
            });
        }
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

    let has_vertical_walls = ctx
        .selection
        .features
        .iter()
        .any(|f| matches!(f, ExtractedFeature25D::VerticalWall { .. }));

    // Build `SurfaceMesh3D` once when needed for vertical-wall anti-gouge OR 3D overhang avoidance.
    let needs_surface =
        ctx.doc.has_3d_geometry() && (ctx.passes.avoid_model_overhangs || has_vertical_walls);
    let part_surface =
        needs_surface.then(|| SurfaceMesh3D::from_cad_document(ctx.doc, &[], &ctx.setup.frame));

    // `(clearing_region, raw_floor_outer_ccw, has_open_air_edges, skip_outer_finish_pass)`
    let mut raw_pockets: Vec<(PocketRegion2D, ArcPolyline2D, bool, bool)> = Vec::new();

    if has_vertical_walls {
        let resolved_vw = resolve_vertical_wall_pocket_regions(&VerticalWallRegionInput {
            features: &ctx.selection.features,
            setup: ctx.setup,
            surface_mesh: part_surface.as_ref(),
            tool_diameter_mm: tool_d,
            radial_leave_mm: radial_leave,
            finish_allowance_mm: finish_allowance,
            open_edge_overhang_mm: params.open_edge_overhang.value_mm,
            top_z_wcs: ctx.heights.top_z_wcs,
            target_bottom_z_wcs: target_bottom_z,
        });
        raw_pockets.extend(resolved_vw.pockets);
    }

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
            if boss_sets.is_empty() && raw_pockets.is_empty() {
                return Err(CamError::EmptySelection {
                    op_name: ctx.op.name.clone(),
                    op_kind: ctx.op.kind.label(),
                });
            }
            if !boss_sets.is_empty() {
                let boss_union = RegionSet2D::union_many(&mut boss_sets);
                let raw_stock = stock_xy_region(ctx.setup);
                if let Some(raw_stock_outer) =
                    raw_stock.regions.first().map(|r| r.outer_ccw.clone())
                {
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
    let overhang_surface = ctx
        .passes
        .avoid_model_overhangs
        .then_some(part_surface.as_ref())
        .flatten();
    let overhang_field = overhang_surface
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
                            (overhang_surface, overhang_avoid.as_ref())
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
pub(super) fn clip_pocket_region_to_rotary_guards(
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
pub(super) fn open_edges_stock_margin_mm(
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
    for i in 0..n_samples {
        let frac = (i as f64 + 0.5) / (n_samples as f64);
        let Some((pt, _)) = raw_island.sample_at_fraction(frac) else {
            continue;
        };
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

pub(super) fn rotate_seam_to_air_overhang(
    expanded_outer_ccw: &ArcPolyline2D,
    raw_floor_outer_ccw: &ArcPolyline2D,
) -> ArcPolyline2D {
    let perim = expanded_outer_ccw.perimeter();
    if perim <= 1e-4 {
        return expanded_outer_ccw.clone();
    }
    let mut best_s = 0.0_f64;
    let mut best_outside_dist = -1.0_f64;
    let mut consider = |pt: DVec2, s_mm: f64| {
        if !raw_floor_outer_ccw.contains_point(pt) {
            let d = raw_floor_outer_ccw.distance_to_point(pt);
            if d > best_outside_dist {
                best_outside_dist = d;
                best_s = s_mm;
            }
        }
    };
    for i in 0..64 {
        let frac = (i as f64 + 0.5) / 64.0;
        if let Some((pt, _)) = expanded_outer_ccw.sample_at_fraction(frac) {
            consider(pt, frac * perim);
        }
    }
    let mut accum = 0.0_f64;
    for seg in &expanded_outer_ccw.segments {
        let seg_len = seg.length();
        if seg_len > 1e-4
            && let Some((pt, _)) = seg.eval_at(0.5)
        {
            consider(pt, accum + 0.5 * seg_len);
        }
        accum += seg_len;
    }
    if best_outside_dist > 0.0 {
        expanded_outer_ccw.rotate_closed_seam(best_s)
    } else {
        expanded_outer_ccw.clone()
    }
}
