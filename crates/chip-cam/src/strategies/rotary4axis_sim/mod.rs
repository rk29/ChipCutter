//! Simultaneous 4-Axis Milling (`X + Y + Z + A` / `X + Y + Z + B`) Strategy
//! (`OperationKind::Rotary4AxisSim`).
//!
//! Drives all three linear axes simultaneously with the 4th rotary axis using either a fixed
//! off-centerline lateral shift or smoothed automatic surface-normal tilt (`c_cross(u, θ)`),
//! followed by exact `f64` direct off-centerline Drop-Cutter contact evaluation in parallel
//! (`rayon`), adaptive gouge-free chord-midpoint subdivision, concentric multi-depth roughing
//! without mid-air unwinding, and tight convex-safe chord decimation.

mod flowline;
mod offset_field;
mod spiral;
mod strip_eval;
mod void_probe;

use chip_math::DVec3;

use crate::{
    heights::HeightReference,
    params::{Rotary4AxisPattern, Rotary4AxisSimParams},
    rotary::{
        RotaryAxisKind, RotaryDriveMode, RotaryWindowInput, detect_rotary_axial_undercut_warning,
        estimate_rotary_flank_cos_phi, resolve_rotary_window,
    },
    strategies::StrategyExecContext,
    surface3d::{SurfaceCutterProfile, SurfaceMesh3D, stepover_for_cusp_height},
    toolpath::ToolpathBuilder,
    wcs::CamError,
};

use flowline::emit_helical_flowline;
use offset_field::compute_cross_offset_field;
use spiral::emit_simultaneous_spiral;
use void_probe::compute_under_axis_z_rel_min;

/// Generates a full simultaneous 4-axis (`X + Y + Z + Rotary`) toolpath directly onto `builder`.
pub fn generate_rotary4axis_sim(
    ctx: &StrategyExecContext<'_>,
    params: &Rotary4AxisSimParams,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    ctx.check_cancel()?;

    let Some(rot) = ctx.setup.rotary else {
        return Err(CamError::InvalidRotarySetup {
            op_name: ctx.op.name.clone(),
            reason: "Simultaneous 4-Axis Milling requires a Setup with 4th-Axis Rotary enabled"
                .to_string(),
        });
    };
    if rot.mode != RotaryDriveMode::Simultaneous4Axis {
        return Err(CamError::InvalidRotarySetup {
            op_name: ctx.op.name.clone(),
            reason: format!(
                "Simultaneous 4-Axis Milling requires Setup Rotary Mode 'Simultaneous 4-Axis (X+Y+Z+Rotary)' (currently '{}')",
                rot.mode.label()
            ),
        });
    }
    if rot.axis == RotaryAxisKind::ZAxis {
        return Err(CamError::InvalidRotarySetup {
            op_name: ctx.op.name.clone(),
            reason: "Simultaneous 4-Axis Milling requires a horizontal rotary axis (A/X or B/Y)"
                .to_string(),
        });
    }

    let base_mesh = SurfaceMesh3D::from_cad_document(ctx.doc, &[], &ctx.setup.frame);
    if base_mesh.triangles.is_empty() {
        return Err(CamError::EmptySelection {
            op_name: ctx.op.name.clone(),
            op_kind: ctx.op.kind.label(),
        });
    }

    let tool_d = ctx.tool.geometry.cutting_diameter_mm().max(0.1);
    let stock_aabb = ctx.setup.stock.aabb_wcs();
    let top_height_ref = ctx.op.heights.top.reference;
    let top_offset_mm = if top_height_ref == HeightReference::StockTop && stock_aabb.is_valid() {
        ctx.heights.top_z_wcs - stock_aabb.max.z
    } else {
        ctx.op.heights.top.offset.value_mm
    };
    let win = resolve_rotary_window(&RotaryWindowInput {
        rot: &rot,
        frame: &ctx.setup.frame,
        doc: Some(ctx.doc),
        base_mesh: &base_mesh,
        selections: &ctx.op.selections,
        extracted_selection: Some(&ctx.selection),
        boundary: &params.axial_boundary,
        tool_diameter_mm: tool_d,
        top_height_ref,
        top_offset_mm,
        top_z_wcs: ctx.heights.top_z_wcs,
        bottom_z_wcs: ctx.heights.bottom_z_wcs,
        op_name: &ctx.op.name,
    })?;
    builder.warnings.extend(win.warnings);

    let u_start = win.u_start;
    let u_end = win.u_end;
    let start_deg = win.start_angle_deg;
    let end_deg = win.end_angle_deg;
    let angular_span_deg = end_deg - start_deg;
    let is_full_turn = (angular_span_deg - 360.0).abs() <= 1e-3;

    // Fine direct sampling bounds keeping curved helical flanks accurate prior to adaptive midpoint refinement
    let axial_sample = params.axial_sample_step.value_mm.clamp(0.08, 0.25);
    let n_u = (((u_end - u_start) / axial_sample).ceil() as usize).clamp(4, 2_000);
    let du = (u_end - u_start) / (n_u as f64);
    let u_samples: Vec<f64> = (0..=n_u).map(|i| u_start + (i as f64) * du).collect();

    let d_theta_req = params.angular_sample_deg.clamp(0.5, 1.5);
    let n_theta = ((angular_span_deg / d_theta_req).ceil() as usize).clamp(8, 720);
    let d_theta = angular_span_deg / (n_theta as f64);

    let cutter = SurfaceCutterProfile::from_tool_geometry(
        &ctx.tool.geometry,
        ctx.passes.stock_to_leave_radial.value_mm,
        ctx.passes.stock_to_leave_axial.value_mm,
    );
    let r_floor = win.r_floor;
    let z_rel_min = compute_under_axis_z_rel_min(ctx, &base_mesh, &rot, &cutter, r_floor);
    let r_ceiling_override =
        (win.r_ceiling < rot.stock_outer_radius_mm - 1e-6).then_some(win.r_ceiling);
    let r_outer_est = rot.stock_outer_radius_mm.max(2.0);
    let max_safe_cross = (r_outer_est * 0.65).max(0.5);

    // Stage A: Compute smooth C1-continuous cross-axis offset field `c_cross(u, θ)`
    let (c_field, has_eccentric_voids) = compute_cross_offset_field(
        &base_mesh,
        &rot,
        &cutter,
        params,
        u_start,
        u_end,
        start_deg,
        angular_span_deg,
        is_full_turn,
        r_floor,
        z_rel_min,
        max_safe_cross,
    );
    ctx.check_cancel()?;

    // Slope-compensated cusp-height stepover scaling when enabled
    let stepover_mm = if params.use_cusp_height {
        let cusp = params.cusp_height.value_mm.clamp(0.002, 2.0);
        let base_step = stepover_for_cusp_height(&cutter, cusp, params.stepover.value_mm.max(0.05));
        let cos_phi = estimate_rotary_flank_cos_phi(
            &base_mesh,
            &rot,
            &cutter,
            u_start,
            u_end,
            start_deg,
            end_deg,
            is_full_turn,
            r_floor,
            matches!(params.pattern, Rotary4AxisPattern::HelicalFlowline),
        );
        (base_step * cos_phi).clamp(0.08, tool_d * 0.75)
    } else {
        params.stepover.value_mm.max(0.05)
    };

    let cut_feed = ctx.cutting.cutting_feed_mm_min;
    let plunge_feed = ctx.cutting.plunge_feed_mm_min.min(cut_feed).max(10.0);
    let smooth_tol = params.smoothing_tolerance.value_mm.clamp(0.0, 0.25);

    let avoid_bands = ctx.resolve_avoid_axial_bands(&rot, r_floor, r_outer_est);
    builder.warnings.extend(avoid_bands.warnings);
    let allowed_spans = if avoid_bands.effective_bands.is_empty() {
        vec![(u_start, u_end)]
    } else {
        let spans = crate::avoid_regions::subtract_u_intervals_1d(
            (u_start, u_end),
            &avoid_bands.effective_bands,
            0.05,
        );
        if spans.is_empty() {
            builder.warnings.push(
                "Avoid / Keep-Out bands excluded 100% of the rotary axial window.".to_string(),
            );
            return Err(CamError::EmptyToolpath {
                op_name: ctx.op.name.clone(),
            });
        }
        spans
    };

    // Stage B: Exact direct f64 off-centerline drop-cutter evaluation + adaptive chord refinement
    let safe_z_wcs = rot.center_wcs.z + rot.clearance_radius_mm.max(r_outer_est + 5.0);
    for (span_idx, &(span_u_start, span_u_end)) in allowed_spans.iter().enumerate() {
        ctx.check_cancel()?;
        if span_idx > 0
            && let Some(last) = builder.current_pos()
            && last.z < safe_z_wcs - 1e-4
        {
            builder.rotary_rapid_to(
                DVec3::new(last.x, last.y, safe_z_wcs),
                builder.current_rotary_deg(),
            );
        }
        match params.pattern {
            Rotary4AxisPattern::SimultaneousSpiral => {
                emit_simultaneous_spiral(
                    ctx,
                    &base_mesh,
                    &rot,
                    &cutter,
                    &c_field,
                    span_u_start,
                    span_u_end,
                    start_deg,
                    end_deg,
                    is_full_turn,
                    r_floor,
                    has_eccentric_voids,
                    r_ceiling_override,
                    stepover_mm,
                    d_theta,
                    params.cut_direction,
                    cut_feed,
                    plunge_feed,
                    smooth_tol,
                    builder,
                )?;
            }
            Rotary4AxisPattern::HelicalFlowline => {
                let span_u_samples: Vec<f64> = if allowed_spans.len() == 1
                    && (span_u_start - u_start).abs() <= 1e-9
                    && (span_u_end - u_end).abs() <= 1e-9
                {
                    u_samples.clone()
                } else {
                    let sn_u = (((span_u_end - span_u_start) / axial_sample).ceil() as usize)
                        .clamp(4, 2_000);
                    let sdu = (span_u_end - span_u_start) / (sn_u as f64);
                    (0..=sn_u)
                        .map(|i| span_u_start + (i as f64) * sdu)
                        .collect()
                };
                emit_helical_flowline(
                    ctx,
                    &base_mesh,
                    &rot,
                    &cutter,
                    &c_field,
                    &span_u_samples,
                    start_deg,
                    end_deg,
                    is_full_turn,
                    r_floor,
                    has_eccentric_voids,
                    r_ceiling_override,
                    r_outer_est,
                    stepover_mm,
                    params.cut_direction,
                    cut_feed,
                    plunge_feed,
                    smooth_tol,
                    builder,
                )?;
            }
        }
    }

    if let Some(last) = builder.current_pos()
        && last.z < safe_z_wcs - 1e-4
    {
        builder.rotary_rapid_to(
            DVec3::new(last.x, last.y, safe_z_wcs),
            builder.current_rotary_deg(),
        );
    }

    if let Some(warn) =
        detect_rotary_axial_undercut_warning(&base_mesh, &rot, u_start, u_end, r_floor)
    {
        builder.warnings.push(warn);
    }

    Ok(())
}
