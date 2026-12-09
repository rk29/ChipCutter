//! **3D Adaptive Clearing / Roughing** (`OperationKind::Adaptive3D`).
//!
//! Combines primary coarse roughing Z-levels (`max_roughing_stepdown`), automatic
//! **fine step-up passes** (`fine_stepdown`) peeling terraced slopes between coarse levels
//! with zero air-cutting, exact horizontal **flat-plateau detection**, and Milestone 6's
//! constant-engagement trochoidal wavefront engine ([`generate_adaptive_region_slice`]).

use chip_geom2d::PocketRegion2D;
use chip_math::DVec3;
use chip_tools::CutterGeometry;

use crate::{
    params::{Adaptive3DParams, RestMachiningMode},
    rest2d::{RegionSet2D, swept_toolpath_coverage_2d},
    strategies::{
        StrategyExecContext,
        adaptive2d::{AdaptiveSliceSpec, generate_adaptive_region_slice},
    },
    surface3d::{
        PushCutterField, SurfaceCutterProfile, SurfaceMesh3D,
        levels::{detect_flat_plateaus, resolve_3d_boundary_config_detailed, stock_xy_region},
    },
    toolpath::ToolpathBuilder,
    wcs::CamError,
};

/// Generates **3D Adaptive Roughing** toolpaths across `ctx.doc` (triangle mesh or STEP solid).
pub fn generate_adaptive3d(
    ctx: &StrategyExecContext<'_>,
    params: &Adaptive3DParams,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    ctx.check_cancel()?;
    if !ctx.doc.has_3d_geometry() {
        return Err(CamError::EmptyCadDocument);
    }

    let surface = SurfaceMesh3D::from_cad_document(ctx.doc, &[], &ctx.setup.frame);
    if surface.triangles.is_empty() || !surface.bounds.is_valid() {
        return Err(CamError::EmptyCadDocument);
    }

    let radial_stock = ctx.passes.stock_to_leave_radial.value_mm.max(0.0);
    let axial_stock = ctx.passes.stock_to_leave_axial.value_mm.max(0.0);
    let cutter = SurfaceCutterProfile::from_tool(ctx.tool, radial_stock, axial_stock, 0.5);
    let tool_d = ctx.tool.geometry.cutting_diameter_mm().max(0.1);
    let tool_r = 0.5 * tool_d;

    let z_top = ctx.heights.top_z_wcs;
    let z_bottom = ctx
        .heights
        .bottom_z_wcs
        .max(surface.bounds.min.z + axial_stock);
    if z_top <= z_bottom + 1e-4 {
        return Err(CamError::EmptyToolpath {
            op_name: ctx.op.name.clone(),
        });
    }

    // Resolve 2D tool-center containment boundary uniformly across StockBox, ModelSilhouette, and SelectedRegions,
    // subtracting any per-operation or linked shared Avoid / Keep-Out regions.
    let mut resolved_boundary = resolve_3d_boundary_config_detailed(
        &surface,
        ctx.setup,
        &ctx.selection,
        &params.boundary,
        tool_r,
    );
    let avoid_2d = ctx.resolve_avoid_2d(z_bottom, z_top);
    let avoid_nominal = avoid_2d.nominal_region.clone();
    let had_avoid = !avoid_2d.effective_region.is_empty();
    resolved_boundary.apply_avoid(avoid_2d);
    builder.warnings.extend(resolved_boundary.warnings);
    let containment = resolved_boundary.effective_region;
    if containment.is_empty() {
        if had_avoid {
            builder
                .warnings
                .push("Avoid / Keep-Out regions excluded 100% of the cutting area.".to_string());
        }
        return Err(CamError::EmptyToolpath {
            op_name: ctx.op.name.clone(),
        });
    }

    let stock_outer_region = stock_xy_region(ctx.setup);
    let rough_step = params
        .max_roughing_stepdown
        .value_mm
        .clamp(0.1, ctx.tool.geometry.flute_length_mm().max(1.0));
    let fine_step = params.fine_stepdown.value_mm.clamp(0.0, rough_step);

    // Detect exact flat plateaus inside `[z_bottom, z_top]`
    let flat_targets: Vec<f64> = if params.detect_flats {
        detect_flat_plateaus(
            &surface,
            z_bottom - axial_stock,
            z_top - axial_stock,
            params.flat_area_min_mm2,
        )
        .into_iter()
        .map(|zf| zf + axial_stock)
        .filter(|&zt| zt >= z_bottom - 1e-4 && zt <= z_top - 0.05)
        .collect()
    } else {
        Vec::new()
    };

    // Build primary coarse roughing Z-levels descending from `z_top` down to `z_bottom`
    let coarse_levels = build_coarse_levels(z_top, z_bottom, rough_step, &flat_targets);
    let retract_z = ctx.safe_retract_z();

    use crate::surface3d::project_surface_z_slab_xy;
    let push_field = PushCutterField::build_with_z_min(&surface, cutter, z_bottom);
    if let Some(warn) = push_field.reach_limit_warning(&containment, ctx.tool) {
        builder.warnings.push(warn);
    }

    // Optional analytical per-Z-slice Minkowski rest subtraction (`RestMachiningMode::FromPreviousTool`)
    let prev_tool_rest: Option<PrevToolRestContext<'_>> =
        if let RestMachiningMode::FromPreviousTool {
            prev_tool_diameter,
            prev_stock_to_leave,
        } = &ctx.passes.rest_machining.mode
        {
            let prev_d = prev_tool_diameter.value_mm;
            let prev_rad_stock = prev_stock_to_leave.value_mm.max(0.0);
            if prev_d.is_finite()
                && prev_d > 0.1
                && (prev_d > tool_d + 0.05 || prev_rad_stock > radial_stock + 1e-4)
            {
                let ref_r = 0.5 * prev_d;
                let ref_flute = (z_top - z_bottom)
                    .max(prev_d * 2.0)
                    .max(ctx.tool.geometry.flute_length_mm())
                    .max(1.0);
                let ref_geom = CutterGeometry::FlatEndmill {
                    diameter_mm: prev_d,
                    flute_length_mm: ref_flute,
                    overall_length_mm: ref_flute + 25.0,
                    shank_diameter_mm: prev_d,
                    flutes: 3,
                };
                let ref_cutter = SurfaceCutterProfile::from_tool_geometry(
                    &ref_geom,
                    prev_rad_stock,
                    axial_stock,
                );
                let ref_push_field =
                    PushCutterField::build_with_z_min(&surface, ref_cutter, z_bottom);
                let mut containment_ref = resolve_3d_boundary_config_detailed(
                    &surface,
                    ctx.setup,
                    &ctx.selection,
                    &params.boundary,
                    ref_r,
                )
                .effective_region;
                if !avoid_nominal.is_empty() && !containment_ref.is_empty() {
                    let ref_avoid_keepout = avoid_nominal.dilate_outward(ref_r + prev_rad_stock);
                    if !ref_avoid_keepout.is_empty() {
                        containment_ref = containment_ref.difference(&ref_avoid_keepout);
                    }
                }
                Some(PrevToolRestContext {
                    ref_push_field,
                    containment_ref,
                    ref_r,
                    tool_r,
                    rest_overlap: ctx.passes.rest_machining.rest_overlap.value_mm.max(0.0),
                    min_rest_thickness: ctx
                        .passes
                        .rest_machining
                        .min_rest_thickness
                        .value_mm
                        .max(0.02),
                    stock_outer_region: &stock_outer_region,
                })
            } else {
                builder.warnings.push(format!(
                    "3D Adaptive Rest (Previous Tool): reference tool diameter ({prev_d:.2} mm) is not larger than current tool ({tool_d:.2} mm) and leaves no extra radial stock; clearing full region."
                ));
                None
            }
        } else {
            None
        };

    let mut prev_coarse_z = z_top;
    let mut emitted_any = false;

    let carryover_excess_masks = |td: &chip_stock::TriDexelStock,
                                  slab_lo: f64,
                                  slab_hi: f64|
     -> Option<(RegionSet2D, RegionSet2D)> {
        let raw_polys = td.extract_remaining_material_regions_in_z_slab(slab_lo, slab_hi, 0.0);
        let raw_mat = crate::rest2d::contours_to_region_set(&raw_polys);
        if raw_mat.is_empty() {
            return None;
        }
        // Subtract the exact swept target-part solid projection across the full Z slab
        // `[slab_lo - axial_stock, slab_hi - axial_stock]` (+ 1-cell Tri-Dexel quantization halo)
        // so already-finished walls, bosses, and twisting helical blades are NEVER mistaken for
        // uncut excess stock between discrete Z planes!
        let xy_pitch = td.pitch_mm.x.max(td.pitch_mm.y);
        let halo = radial_stock + 1.05 * xy_pitch;
        let slab_cell = (0.5 * xy_pitch).clamp(0.08, 0.25);
        let part_slab = project_surface_z_slab_xy(
            &surface,
            slab_lo - axial_stock,
            slab_hi - axial_stock,
            slab_cell,
        );
        let excess_mat = if part_slab.is_empty() {
            raw_mat.clone()
        } else {
            let part_solid = part_slab.dilate_outward(halo);
            raw_mat.difference(&part_solid)
        };
        if excess_mat.is_empty() || excess_mat.total_area_mm2() <= 0.1 {
            return None;
        }
        let mat_mask = excess_mat.dilate_outward(tool_r + radial_stock + 0.5);
        // Mark tool centers as open air ONLY where physical remaining stock (`raw_mat`) is absent!
        let tight_mask = raw_mat.dilate_outward(tool_r + 0.15);
        Some((mat_mask, tight_mask))
    };

    for &z_curr in &coarse_levels {
        ctx.check_cancel()?;

        // Compute clearable tool-center region at `z_curr` (monotonically includes full vertical
        // overhang shadow for all part geometry above `z_curr`)
        let avoid_curr = push_field.avoidance_region_z(z_curr);

        // Multi-setup carried-over stock rest filtering: skip completely empty Z slabs
        // and clip candidate roughing regions to remaining uncut excess stock!
        if let Some(td) = ctx.carryover_stock
            && !td.has_material_in_z_slab(z_curr + 0.01, prev_coarse_z + 0.05, 0.02)
        {
            prev_coarse_z = z_curr;
            continue;
        }

        let mut clearable_curr = if avoid_curr.is_empty() {
            containment.clone()
        } else {
            containment.difference(&avoid_curr)
        };

        // Optional Rest Machining from preceding operations
        let mut upstream_air = if !ctx.upstream_rest.is_empty() {
            swept_toolpath_coverage_2d(ctx.upstream_rest, z_curr).erode_inward(tool_r * 0.98)
        } else {
            RegionSet2D::empty()
        };
        if !upstream_air.is_empty() {
            clearable_curr = clearable_curr.difference(&upstream_air);
        }

        // Optional analytical per-Z-slice Minkowski rest subtraction from a larger previous tool
        if let Some(ref prev_rest) = prev_tool_rest {
            let (rest_clearable, ref_air) = prev_rest.filter_slice(z_curr, &clearable_curr);
            if !ref_air.is_empty() {
                upstream_air = upstream_air.union(&ref_air);
            }
            clearable_curr = rest_clearable;
        }

        // Clip to carried-over remaining excess material mask (inflated by safe entry margin)
        if let Some(td) = ctx.carryover_stock {
            let slab_lo = z_curr + 0.01;
            let slab_hi = prev_coarse_z + 0.05;
            if let Some((mat_mask, tight_mask)) = carryover_excess_masks(td, slab_lo, slab_hi) {
                let carryover_air = clearable_curr.difference(&tight_mask);
                if !carryover_air.is_empty() {
                    upstream_air = upstream_air.union(&carryover_air);
                }
                clearable_curr = clearable_curr.intersect(&mat_mask);
            } else {
                clearable_curr = RegionSet2D::empty();
            }
        }

        if !clearable_curr.is_empty() && clearable_curr.total_area_mm2() > 0.08 {
            let segs_before = builder.segments_wcs.len();
            clear_region_set_adaptive(
                ctx,
                &clearable_curr,
                &upstream_air,
                &stock_outer_region,
                params,
                prev_coarse_z,
                z_curr,
                builder,
            )?;
            if builder.segments_wcs.len() > segs_before {
                emitted_any = true;
            }
        }

        // Fine step-up passes climbing the terraced slope inside `(z_curr, prev_coarse_z)`
        // Executed top-down from `prev_coarse_z` toward `z_curr` using `clearable_curr` as
        // already-cleared open air (`cleared_air_centers`) so axial load stays `<= fine_step`
        // and ZERO air-cutting occurs over already-cleared stock!
        let band_h = prev_coarse_z - z_curr;
        if fine_step > 0.05 && band_h > fine_step * 1.15 {
            let mut step_ups =
                build_fine_stepup_levels(prev_coarse_z, z_curr, fine_step, &flat_targets);
            step_ups.sort_by(|a, b| b.total_cmp(a));

            let mut step_prev_z = prev_coarse_z;
            let cleared_base = clearable_curr.union(&upstream_air);

            for z_up in step_ups {
                ctx.check_cancel()?;
                if let Some(td) = ctx.carryover_stock
                    && !td.has_material_in_z_slab(z_up + 0.01, step_prev_z + 0.05, 0.02)
                {
                    step_prev_z = z_up;
                    continue;
                }
                let avoid_up = push_field.avoidance_region_z(z_up);
                let mut clearable_up = if avoid_up.is_empty() {
                    containment.clone()
                } else {
                    containment.difference(&avoid_up)
                };
                let mut cleared_up_air = cleared_base.clone();
                if let Some(ref prev_rest) = prev_tool_rest {
                    let (rest_clearable_up, ref_air_up) =
                        prev_rest.filter_slice(z_up, &clearable_up);
                    if !ref_air_up.is_empty() {
                        cleared_up_air = cleared_up_air.union(&ref_air_up);
                    }
                    clearable_up = rest_clearable_up;
                }
                if let Some(td) = ctx.carryover_stock {
                    if let Some((mat_mask, _)) =
                        carryover_excess_masks(td, z_up + 0.01, step_prev_z + 0.05)
                    {
                        clearable_up = clearable_up.intersect(&mat_mask);
                    } else {
                        clearable_up = RegionSet2D::empty();
                    }
                }
                let newly_exposed = clearable_up.difference(&cleared_up_air);
                if newly_exposed.is_empty() || newly_exposed.total_area_mm2() <= 0.08 {
                    step_prev_z = z_up;
                    continue;
                }

                // Retract safely before climbing up into a higher terrace band
                if let Some(cur) = builder.current_pos()
                    && cur.z < z_up - 1e-4
                {
                    let safe_z = retract_z.max(z_up + 1.0);
                    builder.rapid_to(DVec3::new(cur.x, cur.y, safe_z));
                }

                let segs_before = builder.segments_wcs.len();
                clear_region_set_adaptive(
                    ctx,
                    &clearable_up,
                    &cleared_up_air,
                    &stock_outer_region,
                    params,
                    step_prev_z,
                    z_up,
                    builder,
                )?;
                if builder.segments_wcs.len() > segs_before {
                    emitted_any = true;
                }
                step_prev_z = z_up;
            }
        }

        prev_coarse_z = z_curr;
    }

    if !emitted_any {
        return Err(CamError::EmptyToolpath {
            op_name: ctx.op.name.clone(),
        });
    }

    if let Some(cur) = builder.current_pos()
        && cur.z < retract_z - 1e-4
    {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }

    Ok(())
}

struct PrevToolRestContext<'a> {
    ref_push_field: PushCutterField<'a>,
    containment_ref: RegionSet2D,
    ref_r: f64,
    tool_r: f64,
    rest_overlap: f64,
    min_rest_thickness: f64,
    stock_outer_region: &'a RegionSet2D,
}

impl PrevToolRestContext<'_> {
    /// Computes `(rest_clearable_centers, ref_cleared_air_centers)` at height `z_wcs` using exact
    /// 2D Minkowski subtraction of the larger reference cutter's swept footprint at `z_wcs`.
    fn filter_slice(&self, z_wcs: f64, clearable_full: &RegionSet2D) -> (RegionSet2D, RegionSet2D) {
        if clearable_full.is_empty() {
            return (RegionSet2D::empty(), RegionSet2D::empty());
        }
        let ref_avoid = self.ref_push_field.avoidance_region_z(z_wcs);
        let ref_centers = if ref_avoid.is_empty() {
            self.containment_ref.clone()
        } else {
            self.containment_ref.difference(&ref_avoid)
        };
        if ref_centers.is_empty() {
            return (clearable_full.clone(), RegionSet2D::empty());
        }

        // Physical material footprint swept clean by the reference cutter at `z_wcs`
        let ref_swept = ref_centers.dilate_outward(self.ref_r);
        // Tool centers where the current tool sits strictly inside reference-cleared air
        let ref_air = ref_swept.erode_inward((self.tool_r + 0.02).max(0.05));

        // Target physical material reachable by the current tool inside the raw stock footprint
        let cur_swept = clearable_full.dilate_outward(self.tool_r);
        let target_mat = if self.stock_outer_region.is_empty() {
            cur_swept
        } else {
            cur_swept.intersect(self.stock_outer_region)
        };
        if target_mat.is_empty() {
            return (RegionSet2D::empty(), ref_air);
        }

        // Uncut stock thicker than `min_rest_thickness` (suppresses already-cleared straight walls)
        let cleared_with_tol = ref_swept.dilate_outward(self.min_rest_thickness);
        let meaningful_uncut = target_mat.difference(&cleared_with_tol);
        if meaningful_uncut.is_empty() || meaningful_uncut.total_area_mm2() <= 0.02 {
            return (RegionSet2D::empty(), ref_air);
        }

        // Gouge-proof rest tool-center region overlapping smoothly into cleared stock by `rest_overlap`
        let active_center_mask = meaningful_uncut.dilate_outward(self.tool_r + self.rest_overlap);
        let rest_clearable = clearable_full.intersect(&active_center_mask);
        (rest_clearable, ref_air)
    }
}

#[allow(clippy::too_many_arguments)]
fn clear_region_set_adaptive(
    ctx: &StrategyExecContext<'_>,
    clearable: &RegionSet2D,
    cleared_air: &RegionSet2D,
    stock_outer_region: &RegionSet2D,
    params: &Adaptive3DParams,
    prev_level_z: f64,
    z_cut: f64,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    // Process largest components first for stable deterministic ordering
    let mut regions: Vec<&PocketRegion2D> = clearable.regions.iter().collect();
    regions.sort_by(|a, b| b.net_area_mm2().total_cmp(&a.net_area_mm2()));

    for sub_reg in regions {
        if sub_reg.net_area_mm2() <= 0.08 {
            continue;
        }
        // Does this region reach outside the physical stock XY footprint (open-air entry)?
        let sub_set = RegionSet2D::from_single(sub_reg.clone());
        let has_open_air = !sub_set.difference(stock_outer_region).is_empty();

        let spec = AdaptiveSliceSpec {
            sub_reg,
            finish_reg: None,
            raw_floor_outer_ccw: &sub_reg.outer_ccw,
            has_open_air,
            cleared_air_centers: cleared_air,
            adaptive_params: &params.adaptive,
            prev_level_z,
            z_cut,
        };
        generate_adaptive_region_slice(ctx, &spec, builder)?;
    }
    Ok(())
}

fn build_coarse_levels(
    z_top: f64,
    z_bottom: f64,
    rough_step: f64,
    flat_targets: &[f64],
) -> Vec<f64> {
    let span = (z_top - z_bottom).max(0.0);
    let n = (span / rough_step).ceil().max(1.0) as usize;
    let mut levels = Vec::with_capacity(n + flat_targets.len());
    for k in 1..=n {
        levels.push(z_top - (k as f64 / n as f64) * span);
    }
    // Inject significant flat plateaus directly into primary Z levels, snapping accurately within 0.005 mm
    for &zf in flat_targets {
        if zf < z_top - 0.005 && zf > z_bottom + 0.005 {
            if let Some(existing) = levels.iter_mut().find(|z| (**z - zf).abs() <= 0.25) {
                *existing = zf;
            } else {
                levels.push(zf);
            }
        }
    }
    levels.sort_by(|a, b| b.total_cmp(a));
    levels.dedup_by(|a, b| (*a - *b).abs() <= 0.005);
    levels
}

fn build_fine_stepup_levels(
    z_hi: f64,
    z_lo: f64,
    fine_step: f64,
    flat_targets: &[f64],
) -> Vec<f64> {
    let span = z_hi - z_lo;
    let n = (span / fine_step).ceil().max(1.0) as usize;
    let mut levels = Vec::new();
    for k in 1..n {
        let z = z_hi - (k as f64 / n as f64) * span;
        if z < z_hi - 0.005 && z > z_lo + 0.005 {
            levels.push(z);
        }
    }
    let snap_tol = (0.25 * fine_step).clamp(0.05, 0.25);
    for &zf in flat_targets {
        if zf < z_hi - 0.005 && zf > z_lo + 0.005 {
            if let Some(existing) = levels.iter_mut().find(|z| (**z - zf).abs() <= snap_tol) {
                *existing = zf;
            } else {
                levels.push(zf);
            }
        }
    }
    levels.sort_by(|a, b| b.total_cmp(a));
    levels.dedup_by(|a, b| (*a - *b).abs() <= 0.005);
    levels
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use chip_cad::{
        BodyId, CadDocument, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind,
        TriangleMeshBody,
    };
    use chip_math::{Aabb3, DVec3, DisplayUnit, ParamLength};
    use chip_tools::{
        CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
        ToolId,
    };

    use crate::{
        BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, HeightReference, HeightSpec,
        MachiningBoundaryMode, Operation, OperationGenRequest, OperationKind, RestMachiningMode,
        SegmentMotion3D, Setup, StockConfig, StrategyParams, ToolContainmentMode, WcsOriginMode,
        WorkOffsetSlot, generate_operation_toolpath_with_rest,
    };

    fn push_quad(
        verts: &mut Vec<DVec3>,
        tris: &mut Vec<MeshTriangle>,
        a: DVec3,
        b: DVec3,
        c: DVec3,
        d: DVec3,
    ) {
        let base = verts.len() as u32;
        verts.extend_from_slice(&[a, b, c, d]);
        for [i0, i1, i2] in [[base, base + 1, base + 2], [base, base + 2, base + 3]] {
            let v0 = verts[i0 as usize];
            let v1 = verts[i1 as usize];
            let v2 = verts[i2 as usize];
            let normal = (v1 - v0).cross(v2 - v0).normalize_or_zero();
            let aabb = Aabb3 {
                min: v0.min(v1).min(v2),
                max: v0.max(v1).max(v2),
            };
            tris.push(MeshTriangle {
                indices: [i0, i1, i2],
                normal,
                aabb,
            });
        }
    }

    /// Builds a watertight 60×60×15 mm block (`[-30,30] × [-30,30] × [-15,0]`) with an enclosed
    /// sharp-cornered 44×44 mm rectangular cavity (`[-22,22] × [-22,22]`) recessed to `Z = -8.0 mm`.
    fn make_cavity_block_cad_doc() -> CadDocument {
        let mut verts = Vec::new();
        let mut tris = Vec::new();
        let ox = 30.0_f64;
        let oy = 30.0_f64;
        let ix = 22.0_f64;
        let iy = 22.0_f64;
        let z_top = 0.0_f64;
        let z_cav = -8.0_f64;
        let z_bot = -15.0_f64;

        // Top rim (4 rectangular strips around the cavity, normal +Z)
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ox, -oy, z_top),
            DVec3::new(ox, -oy, z_top),
            DVec3::new(ox, -iy, z_top),
            DVec3::new(-ox, -iy, z_top),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ox, iy, z_top),
            DVec3::new(ox, iy, z_top),
            DVec3::new(ox, oy, z_top),
            DVec3::new(-ox, oy, z_top),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ox, -iy, z_top),
            DVec3::new(-ix, -iy, z_top),
            DVec3::new(-ix, iy, z_top),
            DVec3::new(-ox, iy, z_top),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(ix, -iy, z_top),
            DVec3::new(ox, -iy, z_top),
            DVec3::new(ox, iy, z_top),
            DVec3::new(ix, iy, z_top),
        );

        // Cavity floor (normal +Z)
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ix, -iy, z_cav),
            DVec3::new(ix, -iy, z_cav),
            DVec3::new(ix, iy, z_cav),
            DVec3::new(-ix, iy, z_cav),
        );

        // 4 inner cavity walls (normals pointing inward into cavity)
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ix, -iy, z_top),
            DVec3::new(ix, -iy, z_top),
            DVec3::new(ix, -iy, z_cav),
            DVec3::new(-ix, -iy, z_cav),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(ix, -iy, z_top),
            DVec3::new(ix, iy, z_top),
            DVec3::new(ix, iy, z_cav),
            DVec3::new(ix, -iy, z_cav),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(ix, iy, z_top),
            DVec3::new(-ix, iy, z_top),
            DVec3::new(-ix, iy, z_cav),
            DVec3::new(ix, iy, z_cav),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ix, iy, z_top),
            DVec3::new(-ix, -iy, z_top),
            DVec3::new(-ix, -iy, z_cav),
            DVec3::new(-ix, iy, z_cav),
        );

        // Bottom face (normal -Z)
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ox, oy, z_bot),
            DVec3::new(ox, oy, z_bot),
            DVec3::new(ox, -oy, z_bot),
            DVec3::new(-ox, -oy, z_bot),
        );

        // 4 outer side walls (normals pointing outward)
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ox, -oy, z_bot),
            DVec3::new(ox, -oy, z_bot),
            DVec3::new(ox, -oy, z_top),
            DVec3::new(-ox, -oy, z_top),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(ox, -oy, z_bot),
            DVec3::new(ox, oy, z_bot),
            DVec3::new(ox, oy, z_top),
            DVec3::new(ox, -oy, z_top),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(ox, oy, z_bot),
            DVec3::new(-ox, oy, z_bot),
            DVec3::new(-ox, oy, z_top),
            DVec3::new(ox, oy, z_top),
        );
        push_quad(
            &mut verts,
            &mut tris,
            DVec3::new(-ox, oy, z_bot),
            DVec3::new(-ox, -oy, z_bot),
            DVec3::new(-ox, -oy, z_top),
            DVec3::new(-ox, oy, z_top),
        );

        let tri_count = tris.len();
        let vert_count = verts.len();
        let body = TriangleMeshBody {
            id: BodyId(1),
            name: "CavityBlock".to_string(),
            format: MeshFormat::StlBinary,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm: verts,
            triangles: tris,
            aabb_mm: Aabb3 {
                min: DVec3::new(-ox, -oy, z_bot),
                max: DVec3::new(ox, oy, z_top),
            },
            diagnostics: MeshDiagnostics {
                raw_triangle_count: tri_count,
                valid_triangle_count: tri_count,
                welded_vertex_count: vert_count,
                degenerate_triangles_removed: 0,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: 38_512.0,
            },
        };
        CadDocument::from_mesh("CavityBlock.stl".to_string(), body)
    }

    fn make_flat_tool(id: &str, diameter_mm: f64) -> Tool {
        Tool {
            id: ToolId(id.to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: format!("{diameter_mm}mm Flat"),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 28.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm,
                flute_length_mm: 20.0,
                overall_length_mm: 60.0,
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
                default_stepdown_mm: 4.0,
                default_stepover_mm: diameter_mm * 0.25,
                coolant_override: Some(CoolantMode::AirBlast),
            })],
        }
    }

    fn make_adaptive3d_op(id: &str, tool: &Tool, rest_mode: RestMachiningMode) -> Operation {
        let mut op = Operation::new(id, id, OperationKind::Adaptive3D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some("al".to_string());
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.5);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
        op.passes.rest_machining.mode = rest_mode;
        op.passes.rest_machining.rest_overlap = ParamLength::from_mm(0.5);
        op.passes.rest_machining.min_rest_thickness = ParamLength::from_mm(0.1);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
            p.boundary.boundary_offset = ParamLength::from_mm(0.0);
            p.max_roughing_stepdown = ParamLength::from_mm(4.0);
            p.fine_stepdown = ParamLength::from_mm(2.0);
            p.adaptive.optimal_load =
                ParamLength::from_mm(tool.geometry.cutting_diameter_mm() * 0.25);
        }
        op
    }

    #[test]
    fn adaptive3d_from_previous_tool_skips_cleared_center_and_isolates_corners_gouge_free() {
        let doc = make_cavity_block_cad_doc();
        let mut setup = Setup::new("setup_a3d_rest", "Top", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(15.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(0.0),
            },
        };
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();

        let tool_12 = make_flat_tool("t12", 12.0);
        let tool_4 = make_flat_tool("t4", 4.0);
        let cancel = AtomicBool::new(false);

        let op_rough_12 = make_adaptive3d_op("rough_12", &tool_12, RestMachiningMode::Disabled);
        let op_full_4 = make_adaptive3d_op("full_4", &tool_4, RestMachiningMode::Disabled);
        let op_rest_4 = make_adaptive3d_op(
            "rest_4",
            &tool_4,
            RestMachiningMode::FromPreviousTool {
                prev_tool_diameter: ParamLength::from_mm(12.0),
                prev_stock_to_leave: ParamLength::from_mm(0.5),
            },
        );

        let run_gen = |op: &Operation, tool: &Tool| {
            generate_operation_toolpath_with_rest(&OperationGenRequest {
                doc: &doc,
                sketches: &[],
                setup: &resolved,
                op,
                tool,
                clearing_tool: None,
                display_unit: DisplayUnit::Millimeter,
                is_first_tool_in_setup: true,
                upstream_rest: &[],
                carryover_stock: None,
                fixtures: &[],
                shared_avoid_regions: &[],
                cancel: &cancel,
            })
            .unwrap()
        };

        let tp_rough_12 = run_gen(&op_rough_12, &tool_12);
        let tp_full_4 = run_gen(&op_full_4, &tool_4);
        let tp_rest_4 = run_gen(&op_rest_4, &tool_4);

        let cut_len = |tp: &crate::GeneratedToolpath| -> f64 {
            tp.segments_wcs
                .iter()
                .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
                .map(|s| s.length_mm())
                .sum()
        };

        let full_len = cut_len(&tp_full_4);
        let rest_len = cut_len(&tp_rest_4);
        assert!(
            rest_len > 10.0 && rest_len < full_len * 0.45,
            "Adaptive3D FromPreviousTool must skip already-cleared center (rest_len={rest_len:.1} mm vs full_len={full_len:.1} mm)"
        );

        // No cutting moves in the wide already-cleared cavity center (`[-10, 10] × [-10, 10]`)
        let center_cuts = tp_rest_4
            .segments_wcs
            .iter()
            .filter(|s| {
                matches!(
                    s.motion,
                    SegmentMotion3D::Linear {
                        role: crate::MotionRole::Cut | crate::MotionRole::FinishCut,
                        ..
                    } | SegmentMotion3D::Arc {
                        role: crate::MotionRole::Cut | crate::MotionRole::FinishCut,
                        ..
                    }
                )
            })
            .filter(|s| {
                let mid = 0.5 * (s.start_wcs + s.end_wcs);
                mid.x.abs() < 10.0 && mid.y.abs() < 10.0
            })
            .count();
        assert_eq!(
            center_cuts, 0,
            "Adaptive3D FromPreviousTool must not cut inside already-cleared cavity center"
        );

        // All 4 tight corners (`|x| > 16.5 && |y| > 16.5`) must be reached by the Ø4 mm rest tool
        let mut corners_hit = [false; 4];
        for seg in &tp_rest_4.segments_wcs {
            if matches!(seg.motion, SegmentMotion3D::Rapid) {
                continue;
            }
            for pt in [seg.start_wcs, seg.end_wcs] {
                if pt.z < -1.0 && pt.x.abs() > 16.5 && pt.y.abs() > 16.5 {
                    let idx = usize::from(pt.x > 0.0) + 2 * usize::from(pt.y > 0.0);
                    corners_hit[idx] = true;
                }
            }
        }
        assert!(
            corners_hit.iter().all(|&h| h),
            "Adaptive3D FromPreviousTool must reach all 4 tight corners, hit={corners_hit:?}"
        );
        let _ = tp_rough_12;
    }

    #[test]
    fn adaptive3d_from_previous_tool_non_larger_reference_falls_back_cleanly() {
        let doc = make_cavity_block_cad_doc();
        let mut setup = Setup::new("setup_a3d_edge", "Top", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(15.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(0.0),
            },
        };
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();

        let tool_6 = make_flat_tool("t6", 6.0);
        let op = make_adaptive3d_op(
            "rest_smaller_ref",
            &tool_6,
            RestMachiningMode::FromPreviousTool {
                prev_tool_diameter: ParamLength::from_mm(4.0),
                prev_stock_to_leave: ParamLength::from_mm(0.0),
            },
        );
        let cancel = AtomicBool::new(false);
        let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
            doc: &doc,
            sketches: &[],
            setup: &resolved,
            op: &op,
            tool: &tool_6,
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

        assert!(!tp.segments_wcs.is_empty());
        assert!(
            tp.warnings
                .iter()
                .any(|w| w.contains("not larger than current tool")),
            "expected non-fatal fallback warning when prev_tool_diameter <= tool_d, got: {:?}",
            tp.warnings
        );
    }
}
