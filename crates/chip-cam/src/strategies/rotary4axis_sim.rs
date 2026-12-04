//! Simultaneous 4-Axis Milling (`X + Y + Z + A` / `X + Y + Z + B`) Strategy
//! (`OperationKind::Rotary4AxisSim`).
//!
//! Drives all three linear axes simultaneously with the 4th rotary axis using either a fixed
//! off-centerline lateral shift or smoothed automatic surface-normal tilt (`c_cross(u, θ)`),
//! followed by exact `f64` direct off-centerline Drop-Cutter contact evaluation in parallel
//! (`rayon`), adaptive gouge-free chord-midpoint subdivision, concentric multi-depth roughing
//! without mid-air unwinding, and tight convex-safe chord decimation.

use chip_math::DVec3;
use rayon::prelude::*;

use crate::{
    cl_data::MotionRole,
    heights::HeightReference,
    params::{Rotary4AxisPattern, Rotary4AxisSimParams, RotaryCutDirection, RotaryTiltMode},
    rotary::{
        ResolvedRotaryConfig, RotaryAxisKind, RotaryDriveMode, RotaryWindowInput,
        detect_rotary_axial_undercut_warning, drop_cutter_rotary_z_rel,
        estimate_rotary_flank_cos_phi, eval_rotary_stock_z_rel_under_cutter,
        extract_padded_merged_rotary_runs, find_box_corner_active_angular_bands,
        mesh_has_steep_circumferential_overhang, next_monotonic_rotary_deg, resolve_rotary_window,
    },
    strategies::{StrategyExecContext, compute_z_levels},
    surface3d::{
        SurfaceCutterProfile, SurfaceCutterShape, SurfaceMesh3D, stepover_for_cusp_height,
    },
    toolpath::ToolpathBuilder,
    wcs::CamError,
};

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

/// Smooth cross-axis lateral offset field `c_cross(u, θ)` (`mm`) with optional per-cell
/// under-axis floor `z_floor_rel(u, θ)` (`mm`) for eccentric off-axis voids.
enum CrossOffsetField {
    Fixed(f64),
    Grid {
        u_start: f64,
        du: f64,
        n_u: usize,
        start_deg: f64,
        d_theta: f64,
        n_theta: usize,
        is_full_turn: bool,
        c_cross_slices: Vec<Vec<f64>>,
        z_floor_slices: Option<Vec<Vec<f64>>>,
    },
}

impl CrossOffsetField {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn sample_grid(
        slices: &[Vec<f64>],
        u_start: f64,
        du: f64,
        n_u: usize,
        start_deg: f64,
        d_theta: f64,
        n_theta: usize,
        is_full_turn: bool,
        u: f64,
        theta_deg: f64,
    ) -> f64 {
        let fu = ((u - u_start) / du).clamp(0.0, n_u as f64);
        let iu0 = (fu.floor() as usize).min(n_u);
        let iu1 = (iu0 + 1).min(n_u);
        let tu = (fu - iu0 as f64).clamp(0.0, 1.0);

        let (it0, it1, tt) = if is_full_turn {
            let wrapped = (theta_deg - start_deg).rem_euclid(360.0);
            let ft = wrapped / d_theta;
            let i0 = (ft.floor() as usize) % n_theta;
            let i1 = (i0 + 1) % n_theta;
            (i0, i1, (ft - ft.floor()).clamp(0.0, 1.0))
        } else {
            let max_idx = slices.len().saturating_sub(1);
            let ft = ((theta_deg - start_deg) / d_theta).clamp(0.0, max_idx as f64);
            let i0 = (ft.floor() as usize).min(max_idx);
            let i1 = (i0 + 1).min(max_idx);
            (i0, i1, (ft - i0 as f64).clamp(0.0, 1.0))
        };

        let c00 = slices[it0][iu0];
        let c01 = slices[it0][iu1];
        let c10 = slices[it1][iu0];
        let c11 = slices[it1][iu1];
        let c0 = c00 + (c01 - c00) * tu;
        let c1 = c10 + (c11 - c10) * tu;
        c0 + (c1 - c0) * tt
    }

    #[inline]
    fn sample(&self, u: f64, theta_deg: f64) -> f64 {
        match self {
            Self::Fixed(c) => *c,
            Self::Grid {
                u_start,
                du,
                n_u,
                start_deg,
                d_theta,
                n_theta,
                is_full_turn,
                c_cross_slices,
                ..
            } => Self::sample_grid(
                c_cross_slices,
                *u_start,
                *du,
                *n_u,
                *start_deg,
                *d_theta,
                *n_theta,
                *is_full_turn,
                u,
                theta_deg,
            ),
        }
    }

    #[inline]
    fn z_floor_at(&self, u: f64, theta_deg: f64, default_r_floor: f64) -> f64 {
        match self {
            Self::Grid {
                u_start,
                du,
                n_u,
                start_deg,
                d_theta,
                n_theta,
                is_full_turn,
                z_floor_slices: Some(z_slices),
                ..
            } => Self::sample_grid(
                z_slices,
                *u_start,
                *du,
                *n_u,
                *start_deg,
                *d_theta,
                *n_theta,
                *is_full_turn,
                u,
                theta_deg,
            ),
            _ => default_r_floor,
        }
    }
}

/// Samples the centerline drop-cutter radius grid `r_center[it][iu]` over the rotary window.
#[allow(clippy::too_many_arguments)]
fn sample_centerline_radius_grid(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    params: &Rotary4AxisSimParams,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    angular_span_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
) -> (usize, f64, usize, f64, Vec<Vec<f64>>) {
    let axial_tilt = params.axial_sample_step.value_mm.clamp(0.20, 0.40);
    let n_u = (((u_end - u_start) / axial_tilt).ceil() as usize).clamp(4, 1_000);
    let du = (u_end - u_start) / (n_u as f64);
    let u_samples: Vec<f64> = (0..=n_u).map(|i| u_start + (i as f64) * du).collect();

    let d_theta_req = params.angular_sample_deg.clamp(1.0, 2.0);
    let n_theta = ((angular_span_deg / d_theta_req).ceil() as usize).clamp(8, 360);
    let d_theta = angular_span_deg / (n_theta as f64);
    let theta_count = if is_full_turn { n_theta } else { n_theta + 1 };

    let r_center: Vec<Vec<f64>> = (0..theta_count)
        .into_par_iter()
        .map(|it| {
            let theta_deg = start_deg + (it as f64) * d_theta;
            u_samples
                .iter()
                .map(|&u_val| {
                    drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_val, 0.0, theta_deg, r_floor)
                })
                .collect()
        })
        .collect();

    (n_u, du, n_theta, d_theta, r_center)
}

#[inline]
fn cutter_corner_radius_mm(cutter: &SurfaceCutterProfile) -> f64 {
    match cutter.shape {
        SurfaceCutterShape::Ball { radius_mm } => radius_mm,
        SurfaceCutterShape::BullNose {
            corner_radius_mm, ..
        } => corner_radius_mm,
        SurfaceCutterShape::Flat { .. } | SurfaceCutterShape::TaperedVBit { .. } => 0.0,
    }
}

/// Computes the collision-checked negative tip height allowance `z_rel_min <= r_floor` (`mm`
/// relative to `rot.center_wcs.z`) for off-axis / eccentric centerline voids so ball- and
/// bull-nose cutters can bring their cutting equator down to `Z = rot.center_wcs.z` without
/// holder or shank interference.
fn compute_under_axis_z_rel_min(
    ctx: &StrategyExecContext<'_>,
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    r_floor: f64,
) -> f64 {
    if ctx.heights.bottom_z_wcs >= rot.center_wcs.z - 1e-4 {
        return r_floor;
    }
    let desired_dip = cutter_corner_radius_mm(cutter).max(0.5 * cutter.max_radius_mm());
    let bottom_budget = (rot.center_wcs.z - ctx.heights.bottom_z_wcs).max(0.0);
    let asm_prof = SurfaceCutterProfile::from_tool(
        ctx.tool,
        ctx.passes.stock_to_leave_radial.value_mm,
        ctx.passes.stock_to_leave_axial.value_mm,
        0.5,
    );
    let r_part_max = mesh_max_radius_clear(
        base_mesh,
        rot,
        cutter,
        ctx.passes.stock_to_leave_radial.value_mm,
    );
    let reach_budget = if let Some(asm) = asm_prof.assembly {
        let holder_margin =
            (asm.stickout_length_mm - asm.holder_clearance_mm - r_part_max).max(0.0);
        let shank_margin = if asm.effective_shank_radius_mm() > cutter.max_radius_mm() + 1e-4 {
            (asm.flute_length_mm - r_part_max).max(0.0)
        } else {
            (asm.flute_length_mm - cutter.max_radius_mm()).max(0.0)
        };
        holder_margin.min(shank_margin)
    } else {
        (cutter.flute_length_mm - cutter.max_radius_mm()).max(0.0)
    };
    let safe_dip = desired_dip.min(bottom_budget).min(reach_budget);
    if safe_dip > 1e-4 { -safe_dip } else { r_floor }
}

/// Probes a symmetric lateral fan `c ∈ [-c_void_lim, +c_void_lim]` at an eccentric centerline void
/// cell (`r_center <= r_floor + 1e-4`) using exact `drop_cutter_rotary_z_rel` at `z_void_floor`,
/// bisecting the nearest air-to-part tangent contact boundary along the off-axis flank/underside.
///
/// Returns `(c_target, dip_weight)` where `dip_weight ∈ [0.0, 1.0]` activates under-axis tip dip
/// only when an asymmetric off-axis flank is present, keeping open empty-air cells and symmetric
/// multi-prong open channels centered at `(c = 0, z = r_floor)` so no center stem is ever left.
fn probe_eccentric_void_tangent_c(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    u_val: f64,
    theta_deg: f64,
    z_void_floor: f64,
    c_void_lim: f64,
) -> (f64, f64) {
    const SCAN_STEPS: usize = 8;
    const BISECT_ITERS: usize = 7;
    let hit_thresh = z_void_floor + 1e-3;
    let tool_r = cutter.max_radius_mm().max(0.25);

    let mut side_hits: [Option<(f64, f64, f64)>; 2] = [None, None]; // (abs_c_air, c_target, weight)
    for (side_idx, sign) in [-1.0_f64, 1.0_f64].into_iter().enumerate() {
        let mut prev_c = 0.0_f64;
        let mut hit_c: Option<f64> = None;
        for step in 1..=SCAN_STEPS {
            let c_cand = sign * ((step as f64) / (SCAN_STEPS as f64)) * c_void_lim;
            let z_cand = drop_cutter_rotary_z_rel(
                base_mesh,
                rot,
                cutter,
                u_val,
                c_cand,
                theta_deg,
                z_void_floor,
            );
            if z_cand > hit_thresh {
                hit_c = Some(c_cand);
                break;
            }
            prev_c = c_cand;
        }
        let Some(mut c_part) = hit_c else {
            continue;
        };
        let mut c_air = prev_c;
        for _ in 0..BISECT_ITERS {
            let c_mid = 0.5 * (c_air + c_part);
            let z_mid = drop_cutter_rotary_z_rel(
                base_mesh,
                rot,
                cutter,
                u_val,
                c_mid,
                theta_deg,
                z_void_floor,
            );
            if z_mid > hit_thresh {
                c_part = c_mid;
            } else {
                c_air = c_mid;
            }
        }
        // Hold full tangent reach along substantial vertical/underside flanks and taper smoothly
        // to `0.0` as the off-axis cylinder drops beneath `z_void_floor` on the far side.
        let probe_step = (0.35 * tool_r).clamp(0.25, 0.75);
        let c_in = (c_part + sign * probe_step).clamp(-c_void_lim, c_void_lim);
        let z_in =
            drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_val, c_in, theta_deg, z_void_floor);
        let wall_rise = (z_in - z_void_floor).max(0.0);
        let weight = (wall_rise / (0.8 * tool_r)).clamp(0.0, 1.0);
        let c_target = (c_air * weight).clamp(-c_void_lim, c_void_lim);
        side_hits[side_idx] = Some((c_air.abs(), c_target, weight));
    }

    match side_hits {
        [Some((an, cn, wn)), Some((ap, cp, wp))] => {
            // Symmetric two-sided open channel (e.g. twin prongs straddling the rotary axis):
            // keep cutter centered on `(c = 0, z = r_floor)` so centerline stock clears cleanly.
            if (an - ap).abs() <= 0.5 * tool_r {
                (0.0, 0.0)
            } else if an < ap {
                (cn, wn)
            } else {
                (cp, wp)
            }
        }
        [Some((_, cn, wn)), None] => (cn, wn),
        [None, Some((_, cp, wp))] => (cp, wp),
        [None, None] => (0.0, 0.0),
    }
}

/// Applies `smooth_passes` of bounded 5-point stencil smoothing to a `(theta, u)` cross-offset grid.
///
/// On centered (non-eccentric) slices, enforces `|c_cross| <= min(r_center, max_safe_cross)` at
/// every cell so smoothing never bleeds non-zero lateral offsets into empty-center voids. On
/// detected eccentric off-axis slices (`eccentric_void_lim[iu] > 0.0`), relaxes the per-cell bound
/// to `max(r_center, eccentric_void_lim[iu]).min(max_safe_cross)` so the cutter can smoothly shift
/// into collision-free underside tangent contact.
fn smooth_cross_offset_grid(
    mut cur: Vec<Vec<f64>>,
    r_center: &[Vec<f64>],
    eccentric_void_lim: Option<&[f64]>,
    is_full_turn: bool,
    smooth_passes: usize,
    max_safe_cross: f64,
) -> Vec<Vec<f64>> {
    let theta_count = cur.len();
    let nu = cur.first().map_or(0, Vec::len);
    if theta_count == 0 || nu == 0 || smooth_passes == 0 {
        return cur;
    }
    let mut next = vec![vec![0.0_f64; nu]; theta_count];
    for _ in 0..smooth_passes {
        for it in 0..theta_count {
            let itp = if is_full_turn {
                (it + theta_count - 1) % theta_count
            } else {
                it.saturating_sub(1)
            };
            let itn = if is_full_turn {
                (it + 1) % theta_count
            } else {
                (it + 1).min(theta_count - 1)
            };
            for iu in 0..nu {
                let iup = iu.saturating_sub(1);
                let iun = (iu + 1).min(nu - 1);
                let val = 0.40 * cur[it][iu]
                    + 0.20 * cur[itp][iu]
                    + 0.20 * cur[itn][iu]
                    + 0.10 * cur[it][iup]
                    + 0.10 * cur[it][iun];
                let r_bound = match eccentric_void_lim {
                    Some(void_lims) if void_lims[iu] > 0.0 => r_center[it][iu].max(void_lims[iu]),
                    _ => r_center[it][iu].max(0.0),
                };
                let cell_limit = r_bound.min(max_safe_cross);
                next[it][iu] = val.clamp(-cell_limit, cell_limit);
            }
        }
        std::mem::swap(&mut cur, &mut next);
    }
    cur
}

/// Computes the smooth cross-axis lateral offset field `c_cross(u, θ)` (`mm`) using direct
/// exact `f64` centerline drop-cutter queries, together with a flag indicating whether any axial
/// slice exhibits an eccentric off-axis centerline void.
#[allow(clippy::too_many_arguments)]
fn compute_cross_offset_field(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    params: &Rotary4AxisSimParams,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    angular_span_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
    z_rel_min: f64,
    max_safe_cross: f64,
) -> (CrossOffsetField, bool) {
    let smooth_passes = params.tilt_smoothing_window.clamp(0, 12) as usize;
    match params.tilt_mode {
        RotaryTiltMode::FixedLateralOffset => {
            let c_fixed = params
                .lateral_offset
                .value_mm
                .clamp(-max_safe_cross, max_safe_cross);
            if c_fixed.abs() <= 1e-6 {
                return (CrossOffsetField::Fixed(0.0), false);
            }

            let (n_u, du, n_theta, d_theta, r_center) = sample_centerline_radius_grid(
                base_mesh,
                rot,
                cutter,
                params,
                u_start,
                u_end,
                start_deg,
                angular_span_deg,
                is_full_turn,
                r_floor,
            );
            let c_abs = c_fixed.abs();
            let needs_center_taper = r_center
                .iter()
                .any(|row| row.iter().any(|&r| r < c_abs - 1e-4));
            if !needs_center_taper {
                return (CrossOffsetField::Fixed(c_fixed), false);
            }

            let raw: Vec<Vec<f64>> = r_center
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|&r| c_fixed * (r.max(0.0) / c_abs).clamp(0.0, 1.0))
                        .collect()
                })
                .collect();
            let cur =
                smooth_cross_offset_grid(raw, &r_center, None, is_full_turn, smooth_passes, c_abs);

            (
                CrossOffsetField::Grid {
                    u_start,
                    du,
                    n_u,
                    start_deg,
                    d_theta,
                    n_theta,
                    is_full_turn,
                    c_cross_slices: cur,
                    z_floor_slices: None,
                },
                false,
            )
        }
        RotaryTiltMode::SurfaceNormalAutoTilt => {
            let max_tilt_rad = params.max_tilt_deg.clamp(0.0, 40.0).to_radians();
            if max_tilt_rad <= 1e-4 {
                return (CrossOffsetField::Fixed(0.0), false);
            }

            // Exact centerline drop-cutter pass to estimate local circumferential flank slope `dr/(r*dθ)`
            let (n_u, du, n_theta, d_theta, r_center) = sample_centerline_radius_grid(
                base_mesh,
                rot,
                cutter,
                params,
                u_start,
                u_end,
                start_deg,
                angular_span_deg,
                is_full_turn,
                r_floor,
            );
            let theta_count = r_center.len();
            let nu = n_u + 1;

            // Detect eccentric axial slices where some angles have an empty centerline void
            // (`r_center <= r_floor`) while other angles at the same `iu` have off-axis material
            // (`r_center > r_floor + 0.5 mm`). Centered slices keep `eccentric_void_lim[iu] == 0.0`.
            let sin_max_tilt = max_tilt_rad.sin();
            let tool_r = cutter.max_radius_mm();
            let mut eccentric_void_lim = vec![0.0_f64; nu];
            let mut has_eccentric_voids = false;
            for iu in 0..nu {
                let mut r_slice_max = 0.0_f64;
                let mut has_void = false;
                for row in &r_center {
                    let r = row[iu].max(0.0);
                    r_slice_max = r_slice_max.max(r);
                    if r <= r_floor + 1e-4 {
                        has_void = true;
                    }
                }
                if has_void && r_slice_max > r_floor + 0.5 {
                    eccentric_void_lim[iu] =
                        max_safe_cross.min(r_slice_max * sin_max_tilt + tool_r);
                    has_eccentric_voids = true;
                }
            }
            let z_void_floor = if has_eccentric_voids {
                z_rel_min
            } else {
                r_floor
            };

            // Convert circumferential slope into bounded cross-axis offset aligning cutter with flank normal
            let d_th_rad = d_theta.to_radians().max(1e-4);
            let axis_cross_sign = match rot.axis {
                // XAxis: e2 = -Y -> +theta moves toward -Y (for CCW); positive dr/dθ faces -theta (+Y)
                RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => rot.direction.sign(),
                // YAxis: e2 = +X -> +theta moves toward +X (for CCW); positive dr/dθ faces -theta (-X)
                RotaryAxisKind::YAxis => -rot.direction.sign(),
            };

            let mut raw = vec![vec![0.0_f64; nu]; theta_count];
            let mut local_slope = vec![vec![0.0_f64; nu]; theta_count];
            for it in 0..theta_count {
                let it_prev = if is_full_turn {
                    (it + theta_count - 1) % theta_count
                } else {
                    it.saturating_sub(1)
                };
                let it_next = if is_full_turn {
                    (it + 1) % theta_count
                } else {
                    (it + 1).min(theta_count - 1)
                };
                let span_rad = if !is_full_turn && (it == 0 || it + 1 == theta_count) {
                    d_th_rad
                } else {
                    2.0 * d_th_rad
                };
                for iu in 0..nu {
                    let r_raw = r_center[it][iu].max(0.0);
                    let r_denom = r_raw.max(1.0);
                    let dr_dtheta = (r_center[it_next][iu] - r_center[it_prev][iu]) / span_rad;
                    let slope = dr_dtheta / r_denom;
                    local_slope[it][iu] = slope;
                    let slope_angle = slope.atan();
                    let clamped_alpha = slope_angle.clamp(-max_tilt_rad, max_tilt_rad);
                    let c_val = (axis_cross_sign * r_raw * clamped_alpha.sin())
                        .clamp(-max_safe_cross, max_safe_cross);
                    raw[it][iu] = c_val;
                }
            }

            let mut raw_dip_weights = if has_eccentric_voids && z_void_floor < r_floor - 1e-4 {
                Some(vec![vec![0.0_f64; nu]; theta_count])
            } else {
                None
            };

            // Overhang-aware multi-offset circumferential flank probing: activates strictly when
            // the target mesh contains steep (>70°) or overhanging circumferential blade walls so
            // non-overhanging flutes/cams (and Phase 5 goldens) remain 100% bit-identical.
            let probed_overhangs = mesh_has_steep_circumferential_overhang(
                base_mesh,
                rot,
                u_start,
                u_end,
                cutter.max_radius_mm(),
            );
            if probed_overhangs || has_eccentric_voids {
                const CLIFF_SLOPE_THRESH: f64 = 0.700_207_538_209_709_7; // tan(35°)
                let look_steps =
                    ((params.max_tilt_deg.clamp(5.0, 40.0) * 0.90) / d_theta).ceil() as usize;
                let look_steps = look_steps.clamp(2, 24);

                let probed: Vec<(Vec<f64>, Vec<f64>)> = (0..theta_count)
                    .into_par_iter()
                    .map(|it| {
                        let theta_deg = start_deg + (it as f64) * d_theta;
                        let mut row = raw[it].clone();
                        let mut dip_row = vec![0.0_f64; nu];

                        for (iu, c_out) in row.iter_mut().enumerate() {
                            let r_raw = r_center[it][iu].max(0.0);
                            let c_void_lim = eccentric_void_lim[iu];

                            // Eccentric off-axis slice: probe void cells directly for collision-free
                            // side-wall/underside tangent contact and preserve smooth slope offsets
                            // on non-void angles without dropping off the cliff into empty air.
                            if c_void_lim > 0.0 {
                                if r_raw <= r_floor + 1e-4 {
                                    let u_val = u_start + (iu as f64) * du;
                                    let (c_void, dip_w) = probe_eccentric_void_tangent_c(
                                        base_mesh,
                                        rot,
                                        cutter,
                                        u_val,
                                        theta_deg,
                                        z_void_floor,
                                        c_void_lim,
                                    );
                                    *c_out = c_void;
                                    dip_row[iu] = dip_w;
                                }
                                continue;
                            }

                            if !probed_overhangs || r_raw <= r_floor + 1e-4 {
                                continue;
                            }
                            let c_lim = (r_raw * sin_max_tilt).min(r_raw).min(max_safe_cross);
                            if c_lim <= 0.05 {
                                continue;
                            }

                            let c_slope = *c_out;
                            let is_cliff = local_slope[it][iu].abs() > CLIFF_SLOPE_THRESH;

                            // Local crest check + nearby overhanging cliff search within ±look_steps
                            let mut r_local_max = r_raw;
                            for delta in 1..=3usize {
                                if is_full_turn {
                                    let im = (it + theta_count - delta % theta_count) % theta_count;
                                    let ip = (it + delta) % theta_count;
                                    r_local_max =
                                        r_local_max.max(r_center[im][iu]).max(r_center[ip][iu]);
                                } else {
                                    if it >= delta {
                                        r_local_max = r_local_max.max(r_center[it - delta][iu]);
                                    }
                                    if it + delta < theta_count {
                                        r_local_max = r_local_max.max(r_center[it + delta][iu]);
                                    }
                                }
                            }

                            let mut neg_dist: Option<usize> = None;
                            let mut pos_dist: Option<usize> = None;
                            for step in 1..=look_steps {
                                if neg_dist.is_none() {
                                    let im_opt = if is_full_turn {
                                        Some((it + theta_count - step % theta_count) % theta_count)
                                    } else {
                                        it.checked_sub(step)
                                    };
                                    if let Some(im) = im_opt
                                        && local_slope[im][iu].abs() > CLIFF_SLOPE_THRESH
                                        && r_center[im][iu] > r_raw + 0.5
                                    {
                                        neg_dist = Some(step);
                                    }
                                }
                                if pos_dist.is_none() {
                                    let ip_opt = if is_full_turn {
                                        Some((it + step) % theta_count)
                                    } else if it + step < theta_count {
                                        Some(it + step)
                                    } else {
                                        None
                                    };
                                    if let Some(ip) = ip_opt
                                        && local_slope[ip][iu].abs() > CLIFF_SLOPE_THRESH
                                        && r_center[ip][iu] > r_raw + 0.5
                                    {
                                        pos_dist = Some(step);
                                    }
                                }
                                if neg_dist.is_some() && pos_dist.is_some() {
                                    break;
                                }
                            }

                            let has_nearby_cliff = neg_dist.is_some() || pos_dist.is_some();
                            if !is_cliff && !has_nearby_cliff {
                                continue;
                            }

                            // Symmetric 7-sample lateral probe fan c ∈ [-c_lim, +c_lim]
                            let u_val = u_start + (iu as f64) * du;
                            let mut samples = [(0.0_f64, r_raw, r_raw); 7];
                            let mut r_eff_min = r_raw;
                            for (idx, &k) in [-3_i32, -2, -1, 0, 1, 2, 3].iter().enumerate() {
                                if k == 0 {
                                    samples[idx] = (0.0, r_raw, r_raw);
                                } else {
                                    let c_cand = (f64::from(k) / 3.0) * c_lim;
                                    let z_cand = drop_cutter_rotary_z_rel(
                                        base_mesh, rot, cutter, u_val, c_cand, theta_deg, r_floor,
                                    );
                                    let r_eff = z_cand.hypot(c_cand);
                                    samples[idx] = (c_cand, z_cand, r_eff);
                                    if z_cand >= r_floor {
                                        r_eff_min = r_eff_min.min(r_eff);
                                    }
                                }
                            }

                            let on_blade_crest = r_raw >= r_local_max - 0.75;
                            let mut c_target = c_slope;

                            if !on_blade_crest && r_eff_min < r_raw - 0.12 {
                                // Flank or narrow overhanging groove: pick candidate reaching deepest
                                // into the groove while preferring smoothness with `c_slope`.
                                let mut best_c = c_slope;
                                let mut best_cost = f64::INFINITY;
                                for &(c_cand, z_cand, r_eff) in &samples {
                                    if z_cand < r_floor || r_eff > r_eff_min + 0.08 {
                                        continue;
                                    }
                                    let cost =
                                        (r_eff - r_eff_min) + 0.02 * (c_cand - c_slope).abs();
                                    if cost < best_cost {
                                        best_cost = cost;
                                        best_c = c_cand;
                                    }
                                }
                                c_target = 0.75 * best_c + 0.25 * c_slope;
                            } else if has_nearby_cliff {
                                // Recessed groove floor beside an overhanging helical crest: tilt
                                // toward the closer overhanging cliff as far as stays clear of the
                                // overhanging blade tip (`r_eff <= r_eff_min + 0.35 mm`).
                                let (overhang_dir, dist) = match (neg_dist, pos_dist) {
                                    (Some(dn), Some(dp)) => {
                                        if dn <= dp {
                                            (-axis_cross_sign, dn)
                                        } else {
                                            (axis_cross_sign, dp)
                                        }
                                    }
                                    (Some(dn), None) => (-axis_cross_sign, dn),
                                    (None, Some(dp)) => (axis_cross_sign, dp),
                                    (None, None) => (0.0, look_steps),
                                };
                                if overhang_dir.abs() > 0.5 {
                                    let mut best_reach_c = 0.0_f64;
                                    for &(c_cand, z_cand, r_eff) in &samples {
                                        if z_cand >= r_floor
                                            && c_cand * overhang_dir > 0.0
                                            && r_eff <= r_eff_min + 0.35
                                            && c_cand.abs() > best_reach_c.abs()
                                        {
                                            best_reach_c = c_cand;
                                        }
                                    }
                                    let prox = (1.0 - (dist as f64) / ((look_steps + 2) as f64))
                                        .clamp(0.25, 1.0);
                                    let c_reach = best_reach_c * prox;
                                    c_target = if is_cliff {
                                        0.75 * c_reach + 0.25 * c_slope
                                    } else {
                                        c_reach
                                    };
                                }
                            }

                            *c_out = c_target.clamp(-c_lim, c_lim);
                        }
                        (row, dip_row)
                    })
                    .collect();
                let (probed_c, probed_dip): (Vec<Vec<f64>>, Vec<Vec<f64>>) =
                    probed.into_iter().unzip();
                raw = probed_c;
                if raw_dip_weights.is_some() {
                    raw_dip_weights = Some(probed_dip);
                }
            }

            // Smooth cross-axis tilt field so simultaneous Y/X & rotary motion stays C1-smooth
            // with zero sudden cross-axis jerks across steep overhang or eccentric transitions.
            let cur = if probed_overhangs || has_eccentric_voids {
                let void_lims_opt = has_eccentric_voids.then_some(eccentric_void_lim.as_slice());
                let pre_passes = if has_eccentric_voids {
                    smooth_passes.max(4)
                } else {
                    smooth_passes.max(8)
                };
                let mut g = smooth_cross_offset_grid(
                    raw,
                    &r_center,
                    void_lims_opt,
                    is_full_turn,
                    pre_passes,
                    max_safe_cross,
                );
                // Enforce a strict angular & axial rate-of-change bound (`<= 0.45 mm/deg`) via
                // iterative projection so steep overhang reversals never create cross-axis jerks.
                let max_dc_th = (0.45 * d_theta).max(0.15);
                let max_dc_u = if has_eccentric_voids {
                    (1.0 * du).max(0.25)
                } else {
                    (0.60 * du).max(0.15)
                };
                for _ in 0..8 {
                    let mut changed = false;
                    for it in 0..theta_count {
                        let it_next = if is_full_turn {
                            (it + 1) % theta_count
                        } else if it + 1 < theta_count {
                            it + 1
                        } else {
                            continue;
                        };
                        for iu in 0..nu {
                            let diff = g[it_next][iu] - g[it][iu];
                            if diff.abs() > max_dc_th {
                                let excess = 0.5 * (diff.abs() - max_dc_th) * diff.signum();
                                g[it][iu] += excess;
                                g[it_next][iu] -= excess;
                                changed = true;
                            }
                        }
                    }
                    for row in &mut g {
                        for iu in 0..(nu.saturating_sub(1)) {
                            let diff = row[iu + 1] - row[iu];
                            if diff.abs() > max_dc_u {
                                let excess = 0.5 * (diff.abs() - max_dc_u) * diff.signum();
                                row[iu] += excess;
                                row[iu + 1] -= excess;
                                changed = true;
                            }
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                smooth_cross_offset_grid(
                    g,
                    &r_center,
                    void_lims_opt,
                    is_full_turn,
                    2,
                    max_safe_cross,
                )
            } else {
                smooth_cross_offset_grid(
                    raw,
                    &r_center,
                    None,
                    is_full_turn,
                    smooth_passes,
                    max_safe_cross,
                )
            };

            let z_floor_slices = raw_dip_weights.map(|raw_dip| {
                let mut dip = raw_dip.clone();
                let mut next = vec![vec![0.0_f64; nu]; theta_count];
                for _ in 0..3 {
                    for it in 0..theta_count {
                        let itp = if is_full_turn {
                            (it + theta_count - 1) % theta_count
                        } else {
                            it.saturating_sub(1)
                        };
                        let itn = if is_full_turn {
                            (it + 1) % theta_count
                        } else {
                            (it + 1).min(theta_count - 1)
                        };
                        for iu in 0..nu {
                            if eccentric_void_lim[iu] <= 0.0
                                || (raw_dip[it][iu] <= 1e-6 && cur[it][iu].abs() < 0.05)
                            {
                                next[it][iu] = 0.0;
                                continue;
                            }
                            let iup = iu.saturating_sub(1);
                            let iun = (iu + 1).min(nu - 1);
                            let val = 0.40 * dip[it][iu]
                                + 0.20 * dip[itp][iu]
                                + 0.20 * dip[itn][iu]
                                + 0.10 * dip[it][iup]
                                + 0.10 * dip[it][iun];
                            next[it][iu] = val.clamp(0.0, 1.0);
                        }
                    }
                    std::mem::swap(&mut dip, &mut next);
                }
                for it in 0..theta_count {
                    for iu in 0..nu {
                        let w = if eccentric_void_lim[iu] <= 0.0
                            || (raw_dip[it][iu] <= 1e-6 && cur[it][iu].abs() < 0.05)
                        {
                            0.0
                        } else {
                            dip[it][iu].max(raw_dip[it][iu]).clamp(0.0, 1.0)
                        };
                        dip[it][iu] = r_floor + (z_void_floor - r_floor) * w;
                    }
                }
                dip
            });

            (
                CrossOffsetField::Grid {
                    u_start,
                    du,
                    n_u,
                    start_deg,
                    d_theta,
                    n_theta,
                    is_full_turn,
                    c_cross_slices: cur,
                    z_floor_slices,
                },
                has_eccentric_voids,
            )
        }
    }
}

#[inline]
fn off_center_wcs(rot: &ResolvedRotaryConfig, u_axial: f64, c_cross: f64, z_rel: f64) -> DVec3 {
    let z_wcs = rot.center_wcs.z + z_rel;
    match rot.axis {
        RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => {
            DVec3::new(u_axial, rot.center_wcs.y + c_cross, z_wcs)
        }
        RotaryAxisKind::YAxis => DVec3::new(rot.center_wcs.x + c_cross, u_axial, z_wcs),
    }
}

#[inline]
fn clamp_to_shell(c_cross: f64, z_surf: f64, r_ceil: f64) -> f64 {
    let z_shell = if r_ceil < 0.0 {
        r_ceil
    } else {
        (r_ceil * r_ceil - c_cross * c_cross).max(0.0).sqrt()
    };
    z_surf.max(z_shell)
}

/// Evaluates exact `(u, theta_deg, c_cross, z_rel)` in parallel along a sequence of `(u, theta_deg)`
/// coordinates, then recursively refines every chord whose midpoint deviates from exact `f64`
/// off-centerline drop-cutter contact (guarding both convex peaks `> 4 µm` and concave valleys).
#[allow(clippy::too_many_arguments)]
fn evaluate_and_refine_4axis_strip(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    coords: &[(f64, f64)],
    r_floor: f64,
    has_eccentric_voids: bool,
    smooth_tol: f64,
) -> Vec<(f64, f64, f64, f64)> {
    if coords.is_empty() {
        return Vec::new();
    }

    let evaluated: Vec<(f64, f64, f64, f64)> = coords
        .par_iter()
        .map(|&(u, th)| {
            let c = c_field.sample(u, th);
            let z_floor = c_field.z_floor_at(u, th, r_floor);
            let z = drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u, c, th, z_floor);
            (u, th, c, z)
        })
        .collect();

    if evaluated.len() <= 1 {
        return evaluated;
    }

    let concave_tol = smooth_tol.clamp(0.004, 0.015);
    let inserted: Vec<Vec<(f64, f64, f64, f64)>> = (0..(evaluated.len() - 1))
        .into_par_iter()
        .map(|i| {
            let mut mid_pts = Vec::new();
            refine_4axis_segment(
                base_mesh,
                rot,
                cutter,
                c_field,
                r_floor,
                has_eccentric_voids,
                evaluated[i],
                evaluated[i + 1],
                concave_tol,
                0,
                &mut mid_pts,
            );
            mid_pts
        })
        .collect();

    let extra: usize = inserted.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(evaluated.len() + extra);
    for (i, seg_mids) in inserted.into_iter().enumerate() {
        out.push(evaluated[i]);
        out.extend(seg_mids);
    }
    if let Some(&last) = evaluated.last() {
        out.push(last);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn refine_4axis_segment(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    r_floor: f64,
    has_eccentric_voids: bool,
    a: (f64, f64, f64, f64),
    b: (f64, f64, f64, f64),
    concave_tol: f64,
    depth: u8,
    out: &mut Vec<(f64, f64, f64, f64)>,
) {
    let max_depth = if (b.3 - a.3).abs() > 0.25 || (has_eccentric_voids && (b.2 - a.2).abs() > 0.25)
    {
        8
    } else {
        4
    };
    if depth >= max_depth {
        return;
    }
    let d_u = (b.0 - a.0).abs();
    let d_th = (b.1 - a.1).abs();
    let d_z = (b.3 - a.3).abs();
    let d_c = (b.2 - a.2).abs();
    if d_th <= 0.35 && d_z <= 0.015 && d_c <= 0.02 && (d_th > 1e-6 || d_u <= 0.05) {
        return;
    }

    let u_mid = 0.5 * (a.0 + b.0);
    let th_mid = 0.5 * (a.1 + b.1);
    let c_mid = c_field.sample(u_mid, th_mid);
    let z_floor_mid = c_field.z_floor_at(u_mid, th_mid, r_floor);
    let z_mid = drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_mid, c_mid, th_mid, z_floor_mid);

    let c_chord = 0.5 * (a.2 + b.2);
    let z_chord = 0.5 * (a.3 + b.3);
    // Also verify exact contact at the linearly interpolated cross-axis offset `c_chord`
    let z_at_chord_c = if (c_mid - c_chord).abs() > 1e-4 {
        drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_mid, c_chord, th_mid, z_floor_mid)
    } else {
        z_mid
    };

    let convex_err = (z_mid - z_chord).max(z_at_chord_c - z_chord);
    let concave_err = z_chord - z_mid;
    let cross_err = (c_mid - c_chord).abs();

    let mut needs_split =
        convex_err > 0.0025 || concave_err > concave_tol || cross_err > concave_tol.min(0.006);
    // On pure-axial strips/links (`d_th == 0`) crossing steep vertical cliffs, or on eccentric
    // multi-throw transitions (`|d_z| > 0.25` or `|d_c| > 0.25`), also check quarter-points so
    // asymmetric crank-web walls and off-axis shoulders never clip or bridge (leaves centered
    // full-turn spirals 100% bit-identical).
    if !needs_split
        && ((d_th <= 1e-6 && d_z > 0.25) || (has_eccentric_voids && (d_z > 0.25 || d_c > 0.25)))
    {
        for t in [0.25_f64, 0.75] {
            let u_q = a.0 + t * (b.0 - a.0);
            let th_q = a.1 + t * (b.1 - a.1);
            let c_q = a.2 + t * (b.2 - a.2);
            let z_floor_q = c_field.z_floor_at(u_q, th_q, r_floor);
            let z_q = drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_q, c_q, th_q, z_floor_q);
            let z_c = a.3 + t * (b.3 - a.3);
            if (z_q - z_c) > 0.0025 || (has_eccentric_voids && (z_c - z_q) > concave_tol) {
                needs_split = true;
                break;
            }
        }
    }

    if needs_split {
        let mid = (u_mid, th_mid, c_mid, z_mid);
        refine_4axis_segment(
            base_mesh,
            rot,
            cutter,
            c_field,
            r_floor,
            has_eccentric_voids,
            a,
            mid,
            concave_tol,
            depth + 1,
            out,
        );
        out.push(mid);
        refine_4axis_segment(
            base_mesh,
            rot,
            cutter,
            c_field,
            r_floor,
            has_eccentric_voids,
            mid,
            b,
            concave_tol,
            depth + 1,
            out,
        );
    }
}

fn surface_radius_bounds(pts: &[(f64, f64, f64, f64)]) -> (f64, f64) {
    let mut r_min = f64::INFINITY;
    let mut r_max = 0.0_f64;
    for &(_, _, c, z) in pts {
        let r_mag = z.hypot(c);
        let r_eff = if z < 0.0 { z } else { r_mag };
        r_min = r_min.min(r_eff);
        r_max = r_max.max(r_mag);
    }
    (r_min, r_max)
}

fn mesh_max_radius_clear(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    stock_to_leave_radial_mm: f64,
) -> f64 {
    let (e1, e2, _) = rot.axis.basis();
    let mesh_r = base_mesh.vertices.iter().fold(0.0_f64, |acc, &v| {
        let rel = v - rot.center_wcs;
        acc.max(rel.dot(e1).hypot(rel.dot(e2)))
    });
    mesh_r + cutter.stock_axial_mm.max(stock_to_leave_radial_mm).max(0.0)
}

#[allow(clippy::too_many_arguments)]
fn emit_safe_link_and_plunge_4ax(
    builder: &mut ToolpathBuilder,
    stock: &crate::stock::ResolvedStockGeometry,
    rot: &ResolvedRotaryConfig,
    u0: f64,
    th0: f64,
    c0: f64,
    z0: f64,
    z_link: f64,
    r_stock_bound: f64,
    tool_r: f64,
    stepover_mm: f64,
    tool_d: f64,
    plunge_feed: f64,
) {
    let p0 = off_center_wcs(rot, u0, c0, z0);
    let z_travel = builder
        .current_pos()
        .map_or(z_link, |last| last.z.max(z_link));
    if let Some(last) = builder.current_pos()
        && last.z < z_travel - 1e-4
    {
        builder.rotary_rapid_to(
            DVec3::new(last.x, last.y, z_travel),
            builder.current_rotary_deg(),
        );
    }
    builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, z_travel), th0);

    let z_stock_entry =
        eval_rotary_stock_z_rel_under_cutter(stock, rot, u0, c0, tool_r, th0).min(r_stock_bound);
    let approach_margin = 2.0
        + if stepover_mm < tool_d * 0.95 {
            tool_r.min(0.5 * stepover_mm)
        } else {
            0.0
        };
    let z_approach = rot.center_wcs.z + (z0.max(z_stock_entry) + approach_margin);
    if z_travel > z_approach + 0.5 {
        builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, z_approach), th0);
    }
    builder.rotary_linear_to(
        p0,
        th0,
        plunge_feed,
        c0.hypot(z0).max(1.0),
        MotionRole::Plunge,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_simultaneous_spiral(
    ctx: &StrategyExecContext<'_>,
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    end_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
    has_eccentric_voids: bool,
    r_ceiling_override: Option<f64>,
    stepover_mm: f64,
    d_theta: f64,
    cut_direction: RotaryCutDirection,
    cut_feed: f64,
    plunge_feed: f64,
    smooth_tol: f64,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    if is_full_turn {
        let n_turns = ((u_end - u_start) / stepover_mm).ceil().max(1.0);
        let steps_per_rev = ((360.0 / d_theta).ceil() as usize).clamp(48, 720);
        let rev_step_deg = 360.0 / (steps_per_rev as f64);

        let helix_steps = ((n_turns * (steps_per_rev as f64)).round() as usize).max(steps_per_rev);
        let th_helix_start = start_deg + 360.0;
        let th_helix_span = n_turns * 360.0;
        let th_end_start = th_helix_start + th_helix_span;

        let mut base_coords: Vec<(f64, f64)> =
            Vec::with_capacity(2 * steps_per_rev + helix_steps + 2);
        // 1. Start 360° cleanup ring at u_start
        for k in 0..=steps_per_rev {
            base_coords.push((u_start, start_deg + (k as f64) * rev_step_deg));
        }
        // 2. Continuous simultaneous 4-axis helix
        for k in 1..=helix_steps {
            let t = (k as f64) / (helix_steps as f64);
            let u = u_start + t * (u_end - u_start);
            let th = th_helix_start + t * th_helix_span;
            base_coords.push((u, th));
        }
        // 3. End 360° cleanup ring at u_end
        for k in 1..=steps_per_rev {
            base_coords.push((u_end, th_end_start + (k as f64) * rev_step_deg));
        }

        let base_refined = evaluate_and_refine_4axis_strip(
            base_mesh,
            rot,
            cutter,
            c_field,
            &base_coords,
            r_floor,
            has_eccentric_voids,
            smooth_tol,
        );
        ctx.check_cancel()?;

        let (r_min_surf, r_max_surf) = surface_radius_bounds(&base_refined);
        if !r_min_surf.is_finite() {
            return Err(CamError::EmptyToolpath {
                op_name: ctx.op.name.clone(),
            });
        }
        let r_outer = rot.stock_outer_radius_mm.max(r_max_surf);
        let r_rough_top = r_ceiling_override.map_or(r_outer, |c| c.clamp(r_min_surf, r_outer));
        let radial_levels = compute_z_levels(
            r_rough_top,
            r_min_surf,
            ctx.passes.multiple_depths,
            ctx.passes.max_stepdown.value_mm,
            ctx.passes.even_stepdowns,
        )?;
        let safe_z_rel = rot.clearance_radius_mm.max(r_outer + 5.0);
        let safe_z_wcs = rot.center_wcs.z + safe_z_rel;
        let n_levels = radial_levels.len();
        let tool_d = (2.0 * cutter.max_radius_mm()).max(0.1);
        let tool_r = 0.5 * tool_d;
        let rough_tol = smooth_tol.max(0.05);
        let mesh_max_r_clear = mesh_max_radius_clear(
            base_mesh,
            rot,
            cutter,
            ctx.passes.stock_to_leave_radial.value_mm,
        )
        .max(r_max_surf);
        let base_coords_refined: Vec<(f64, f64)> =
            base_refined.iter().map(|&(u, th, _, _)| (u, th)).collect();
        let mut cur_th = start_deg;
        let mut has_emitted = false;
        let mut last_u = u_start;

        for (li, &r_ceil) in radial_levels.iter().enumerate() {
            ctx.check_cancel()?;
            let is_finish = li + 1 == n_levels;
            let r_prev_ceil = if li == 0 {
                r_rough_top
            } else {
                radial_levels[li - 1]
            };

            if is_finish {
                // Keep final FinishCut pass 100% continuous over the full window at tight smooth_tol.
                // When n_levels == 1 (!has_emitted), level_th_offset == 0.0 for bit-exact golden parity.
                let level_th_offset = if has_emitted {
                    let base_th0 = base_refined.first().map_or(start_deg, |p| p.1);
                    next_monotonic_rotary_deg(cur_th, base_th0) - base_th0
                } else {
                    0.0
                };
                let level_pts: Vec<(f64, f64, f64, f64)> = base_refined
                    .iter()
                    .map(|&(u, th, c, z)| {
                        (u, th + level_th_offset, c, clamp_to_shell(c, z, r_ceil))
                    })
                    .collect();

                let pts = decimate_4axis_strip(&level_pts, smooth_tol);
                if let Some(&(u0, th0, c0, z0)) = pts.first() {
                    let p0 = off_center_wcs(rot, u0, c0, z0);
                    builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, safe_z_wcs), th0);
                    builder.rotary_linear_to(
                        p0,
                        th0,
                        plunge_feed,
                        c0.hypot(z0).max(1.0),
                        MotionRole::Plunge,
                    );
                    for &(u, th, c, z) in pts.iter().skip(1) {
                        builder.rotary_linear_to(
                            off_center_wcs(rot, u, c, z),
                            th,
                            cut_feed,
                            c.hypot(z).max(1.0),
                            MotionRole::FinishCut,
                        );
                    }
                    if let Some(&(ul, thl, cl, zl)) = pts.last() {
                        let pl = off_center_wcs(rot, ul, cl, zl);
                        builder.rotary_rapid_to(DVec3::new(pl.x, pl.y, safe_z_wcs), thl);
                        cur_th = thl;
                        last_u = ul;
                        has_emitted = true;
                    }
                    builder.pass_count += 1;
                }
                continue;
            }

            // Roughing level (`li + 1 < n_levels`): stock-aware air-cut & already-cleared skipping.
            // Never assume stock is cleared below `r_outer` on `li == 0` or when a lowered radial
            // top ceiling override skipped outer stock, so approach/link rapids never enter uncut stock.
            let has_off_center = !matches!(c_field, CrossOffsetField::Fixed(c) if c.abs() <= 1e-3);
            let r_stock_bound = if li > 0
                && r_ceiling_override.is_none()
                && stepover_mm < tool_d * 0.95
                && !has_off_center
            {
                r_prev_ceil
            } else {
                r_outer
            };
            let pad_deg = (tool_r / r_ceil.max(2.0)).to_degrees().clamp(3.0, 15.0);

            // Fast axial corner-clearing on box-stock levels strictly above the entire target mesh
            if r_ceil >= mesh_max_r_clear + 0.05 && n_turns >= 3.0 {
                let delta_deg = (stepover_mm.min(tool_d * 0.75) / r_ceil.max(2.0))
                    .to_degrees()
                    .clamp(0.5, 15.0);
                let (active_frac, bands) = find_box_corner_active_angular_bands(
                    &ctx.setup.stock,
                    rot,
                    u_start,
                    u_end,
                    start_deg,
                    tool_r,
                    r_ceil,
                    delta_deg.max(pad_deg * 0.5),
                    15.0,
                );
                if active_frac <= 0.0 || bands.is_empty() {
                    continue;
                }
                if active_frac < 0.75 {
                    let r_corner_bound =
                        if li > 0 && r_ceiling_override.is_none() && stepover_mm < tool_d * 0.95 {
                            r_prev_ceil
                        } else {
                            r_outer
                        };
                    let r_link = (r_corner_bound + 2.0).min(safe_z_rel);
                    let z_link = rot.center_wcs.z + r_link;
                    for (th_lo, th_hi) in bands {
                        ctx.check_cancel()?;
                        let span_deg = (th_hi - th_lo).max(0.0);
                        let n_band_lanes = ((span_deg / delta_deg).ceil() as usize).max(1);
                        let band_step = span_deg / (n_band_lanes as f64);
                        let band_start_th = if has_emitted {
                            next_monotonic_rotary_deg(cur_th, th_lo)
                        } else {
                            start_deg + (th_lo - start_deg).rem_euclid(360.0)
                        };
                        let (mut u_cur, mut u_other) =
                            if (last_u - u_end).abs() < (last_u - u_start).abs() {
                                (u_end, u_start)
                            } else {
                                (u_start, u_end)
                            };
                        let z_travel_req = if has_emitted { z_link } else { safe_z_wcs };
                        emit_safe_link_and_plunge_4ax(
                            builder,
                            &ctx.setup.stock,
                            rot,
                            u_cur,
                            band_start_th,
                            0.0,
                            r_ceil,
                            z_travel_req,
                            r_corner_bound,
                            tool_r,
                            stepover_mm,
                            tool_d,
                            plunge_feed,
                        );
                        for k in 0..=n_band_lanes {
                            let th_k = band_start_th + (k as f64) * band_step;
                            if k > 0 {
                                builder.rotary_linear_to(
                                    off_center_wcs(rot, u_cur, 0.0, r_ceil),
                                    th_k,
                                    cut_feed,
                                    r_ceil.max(1.0),
                                    MotionRole::LinkTransition,
                                );
                            }
                            builder.rotary_linear_to(
                                off_center_wcs(rot, u_other, 0.0, r_ceil),
                                th_k,
                                cut_feed,
                                r_ceil.max(1.0),
                                MotionRole::Cut,
                            );
                            std::mem::swap(&mut u_cur, &mut u_other);
                            cur_th = th_k;
                            last_u = u_cur;
                        }
                        has_emitted = true;
                        builder.pass_count += 1;
                    }
                    if let Some(last) = builder.current_pos()
                        && last.z < z_link - 1e-4
                    {
                        builder.rotary_rapid_to(
                            DVec3::new(last.x, last.y, z_link),
                            builder.current_rotary_deg(),
                        );
                    }
                    continue;
                }
            }

            let active: Vec<bool> = base_refined
                .par_iter()
                .map(|&(u, th, c, z)| {
                    let z_prev = clamp_to_shell(c, z, r_prev_ceil);
                    let z_cut = clamp_to_shell(c, z, r_ceil);
                    if z_cut >= z_prev - 0.02 {
                        return false;
                    }
                    let z_stock = eval_rotary_stock_z_rel_under_cutter(
                        &ctx.setup.stock,
                        rot,
                        u,
                        c,
                        tool_r,
                        th,
                    );
                    z_cut < z_stock + 0.05
                })
                .collect();

            // Merge intra-revolution cleared-crest gaps (< 270°) within the same axial pass so
            // eccentric parts (e.g., crankshafts) skim smoothly over a single-turn crest at
            // `clamp_to_shell(c, z, r_ceil)` without per-revolution lift/plunge thrashing, while
            // still lifting and skipping multi-turn completely cleared axial bands.
            let runs = extract_padded_merged_rotary_runs(
                &base_coords_refined,
                &active,
                tool_r.max(0.5),
                pad_deg,
                stepover_mm.max(tool_d),
                270.0,
            );
            if runs.is_empty() {
                continue;
            }

            let mut prev_run_end_idx: Option<usize> = None;
            for (s, e) in runs {
                ctx.check_cancel()?;
                let base_th0 = base_refined[s].1;
                let th_start_actual = if has_emitted {
                    next_monotonic_rotary_deg(cur_th, base_th0)
                } else {
                    start_deg + (base_th0 - start_deg).rem_euclid(360.0)
                };
                let th_shift = th_start_actual - base_th0;
                let level_pts: Vec<(f64, f64, f64, f64)> = base_refined[s..=e]
                    .iter()
                    .map(|&(u, th, c, z)| (u, th + th_shift, c, clamp_to_shell(c, z, r_ceil)))
                    .collect();
                let pts = decimate_4axis_strip(&level_pts, rough_tol);
                let Some(&(u0, th0, c0, z0)) = pts.first() else {
                    continue;
                };

                let z_link = if !has_emitted {
                    safe_z_wcs
                } else if let Some(prev_end) = prev_run_end_idx {
                    if base_refined[s].1 - base_refined[prev_end].1 >= 360.0 {
                        safe_z_wcs
                    } else {
                        let max_r_gap = base_refined[prev_end..=s]
                            .iter()
                            .fold(0.0_f64, |acc, &(_, _, c, z)| acc.max(z.hypot(c)));
                        let max_stock_gap = if has_off_center {
                            base_refined[prev_end..=s]
                                .iter()
                                .fold(0.0_f64, |acc, &(u, th, c, _)| {
                                    acc.max(eval_rotary_stock_z_rel_under_cutter(
                                        &ctx.setup.stock,
                                        rot,
                                        u,
                                        c,
                                        tool_r,
                                        th,
                                    ))
                                })
                                .min(r_outer)
                        } else {
                            r_stock_bound
                        };
                        let r_link = (max_r_gap.max(max_stock_gap) + 2.0).min(safe_z_rel);
                        rot.center_wcs.z + r_link
                    }
                } else {
                    safe_z_wcs
                };

                emit_safe_link_and_plunge_4ax(
                    builder,
                    &ctx.setup.stock,
                    rot,
                    u0,
                    th0,
                    c0,
                    z0,
                    z_link,
                    r_stock_bound,
                    tool_r,
                    stepover_mm,
                    tool_d,
                    plunge_feed,
                );
                for &(u, th, c, z) in pts.iter().skip(1) {
                    builder.rotary_linear_to(
                        off_center_wcs(rot, u, c, z),
                        th,
                        cut_feed,
                        c.hypot(z).max(1.0),
                        MotionRole::Cut,
                    );
                }
                if let Some(&(ul, thl, _, _)) = pts.last() {
                    cur_th = thl;
                    last_u = ul;
                    has_emitted = true;
                }
                prev_run_end_idx = Some(e);
                builder.pass_count += 1;
            }
            if let Some(last) = builder.current_pos()
                && last.z < safe_z_wcs - 1e-4
            {
                builder.rotary_rapid_to(
                    DVec3::new(last.x, last.y, safe_z_wcs),
                    builder.current_rotary_deg(),
                );
            }
        }
    } else {
        let n_lanes = (((u_end - u_start) / stepover_mm).ceil() as usize).max(1);
        let lane_du = (u_end - u_start) / (n_lanes as f64);
        let n_ang = (((end_deg - start_deg) / d_theta).ceil() as usize).max(4);
        let ang_step = (end_deg - start_deg) / (n_ang as f64);

        let refined_lanes: Vec<Vec<(f64, f64, f64, f64)>> = (0..=n_lanes)
            .map(|lane| {
                let u = u_start + (lane as f64) * lane_du;
                let reverse = match cut_direction {
                    RotaryCutDirection::ZigZag => lane % 2 == 1,
                    RotaryCutDirection::Climb => false,
                    RotaryCutDirection::Conventional => true,
                };
                let coords: Vec<(f64, f64)> = (0..=n_ang)
                    .map(|k| {
                        let kk = if reverse { n_ang - k } else { k };
                        (u, start_deg + (kk as f64) * ang_step)
                    })
                    .collect();
                evaluate_and_refine_4axis_strip(
                    base_mesh,
                    rot,
                    cutter,
                    c_field,
                    &coords,
                    r_floor,
                    has_eccentric_voids,
                    smooth_tol,
                )
            })
            .collect();
        ctx.check_cancel()?;

        // Precompute exact gouge-free ZigZag axial link transitions (`u_prev -> u_cur`) at the
        // shared sector endpoint angle `th0` so diagonal helical crests are never clipped.
        let link_steps = ((lane_du / 0.25).ceil() as usize).clamp(2, 64);
        let lane_links: Vec<Vec<(f64, f64, f64, f64)>> = (0..=n_lanes)
            .map(|lane| {
                if lane == 0 || cut_direction != RotaryCutDirection::ZigZag {
                    return Vec::new();
                }
                let Some(&(u0, th0, _, _)) = refined_lanes[lane].first() else {
                    return Vec::new();
                };
                let u_prev = u_start + ((lane - 1) as f64) * lane_du;
                let coords: Vec<(f64, f64)> = (0..=link_steps)
                    .map(|s| {
                        let t = (s as f64) / (link_steps as f64);
                        (u_prev + t * (u0 - u_prev), th0)
                    })
                    .collect();
                evaluate_and_refine_4axis_strip(
                    base_mesh,
                    rot,
                    cutter,
                    c_field,
                    &coords,
                    r_floor,
                    has_eccentric_voids,
                    smooth_tol,
                )
            })
            .collect();
        ctx.check_cancel()?;

        let mut r_min_surf = f64::INFINITY;
        let mut r_max_surf = 0.0_f64;
        for lane in &refined_lanes {
            let (lo, hi) = surface_radius_bounds(lane);
            r_min_surf = r_min_surf.min(lo);
            r_max_surf = r_max_surf.max(hi);
        }
        for link in &lane_links {
            let (lo, hi) = surface_radius_bounds(link);
            r_min_surf = r_min_surf.min(lo);
            r_max_surf = r_max_surf.max(hi);
        }
        if !r_min_surf.is_finite() {
            return Err(CamError::EmptyToolpath {
                op_name: ctx.op.name.clone(),
            });
        }
        let r_outer = rot.stock_outer_radius_mm.max(r_max_surf);
        let r_rough_top = r_ceiling_override.map_or(r_outer, |c| c.clamp(r_min_surf, r_outer));
        let radial_levels = compute_z_levels(
            r_rough_top,
            r_min_surf,
            ctx.passes.multiple_depths,
            ctx.passes.max_stepdown.value_mm,
            ctx.passes.even_stepdowns,
        )?;
        let safe_z_rel = rot.clearance_radius_mm.max(r_outer + 5.0);
        let safe_z_wcs = rot.center_wcs.z + safe_z_rel;
        let n_levels = radial_levels.len();
        let tool_d = (2.0 * cutter.max_radius_mm()).max(0.1);
        let tool_r = 0.5 * tool_d;
        let rough_tol = smooth_tol.max(0.05);

        for (li, &r_ceil) in radial_levels.iter().enumerate() {
            ctx.check_cancel()?;
            let is_finish = li + 1 == n_levels;
            let r_prev_ceil = if li == 0 {
                r_rough_top
            } else {
                radial_levels[li - 1]
            };

            if is_finish {
                for (lane, base_lane) in refined_lanes.iter().enumerate() {
                    let level_pts: Vec<(f64, f64, f64, f64)> = base_lane
                        .iter()
                        .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                        .collect();
                    let pts = decimate_4axis_strip(&level_pts, smooth_tol);
                    if let Some(&(u0, th0, c0, z0)) = pts.first() {
                        let p0 = off_center_wcs(rot, u0, c0, z0);
                        let need_retract = lane == 0 || cut_direction != RotaryCutDirection::ZigZag;
                        if need_retract {
                            builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, safe_z_wcs), th0);
                            builder.rotary_linear_to(
                                p0,
                                th0,
                                plunge_feed,
                                c0.hypot(z0).max(1.0),
                                MotionRole::Plunge,
                            );
                        } else if lane_links[lane].len() >= 2 {
                            for &(lu, lth, lc, lz) in lane_links[lane].iter().skip(1) {
                                let z_clamped = clamp_to_shell(lc, lz, r_ceil);
                                builder.rotary_linear_to(
                                    off_center_wcs(rot, lu, lc, z_clamped),
                                    lth,
                                    cut_feed,
                                    lc.hypot(z_clamped).max(1.0),
                                    MotionRole::LinkTransition,
                                );
                            }
                        } else {
                            builder.rotary_linear_to(
                                p0,
                                th0,
                                cut_feed,
                                c0.hypot(z0).max(1.0),
                                MotionRole::LinkTransition,
                            );
                        }
                        for &(uu, th, c, z) in pts.iter().skip(1) {
                            builder.rotary_linear_to(
                                off_center_wcs(rot, uu, c, z),
                                th,
                                cut_feed,
                                c.hypot(z).max(1.0),
                                MotionRole::FinishCut,
                            );
                        }
                        if cut_direction != RotaryCutDirection::ZigZag
                            && let Some(&(ul, thl, cl, zl)) = pts.last()
                        {
                            let pl = off_center_wcs(rot, ul, cl, zl);
                            builder.rotary_rapid_to(DVec3::new(pl.x, pl.y, safe_z_wcs), thl);
                        }
                        builder.pass_count += 1;
                    }
                }
            } else {
                let has_off_center =
                    !matches!(c_field, CrossOffsetField::Fixed(c) if c.abs() <= 1e-3);
                let r_stock_bound = if li > 0
                    && r_ceiling_override.is_none()
                    && stepover_mm < tool_d * 0.95
                    && !has_off_center
                {
                    r_prev_ceil
                } else {
                    r_outer
                };
                let pad_deg = (tool_r / r_ceil.max(2.0)).to_degrees().clamp(3.0, 15.0);
                let mut prev_lane_continuous = false;

                for (lane, base_lane) in refined_lanes.iter().enumerate() {
                    let lane_coords: Vec<(f64, f64)> =
                        base_lane.iter().map(|&(u, th, _, _)| (u, th)).collect();
                    let active: Vec<bool> = base_lane
                        .iter()
                        .map(|&(u, th, c, z)| {
                            let z_prev = clamp_to_shell(c, z, r_prev_ceil);
                            let z_cut = clamp_to_shell(c, z, r_ceil);
                            if z_cut >= z_prev - 0.02 {
                                return false;
                            }
                            z_cut
                                < eval_rotary_stock_z_rel_under_cutter(
                                    &ctx.setup.stock,
                                    rot,
                                    u,
                                    c,
                                    tool_r,
                                    th,
                                ) + 0.05
                        })
                        .collect();
                    let runs = extract_padded_merged_rotary_runs(
                        &lane_coords,
                        &active,
                        tool_r.max(0.5),
                        pad_deg,
                        tool_d,
                        15.0,
                    );
                    if runs.is_empty() {
                        prev_lane_continuous = false;
                        continue;
                    }

                    let is_full_lane =
                        runs.len() == 1 && runs[0].0 == 0 && runs[0].1 + 1 == base_lane.len();
                    let mut prev_run_end: Option<usize> = None;

                    for (ri, &(s, e)) in runs.iter().enumerate() {
                        let level_pts: Vec<(f64, f64, f64, f64)> = base_lane[s..=e]
                            .iter()
                            .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                            .collect();
                        let pts = decimate_4axis_strip(&level_pts, rough_tol);
                        let Some(&(u0, th0, c0, z0)) = pts.first() else {
                            continue;
                        };
                        let can_zigzag = ri == 0
                            && is_full_lane
                            && prev_lane_continuous
                            && lane > 0
                            && cut_direction == RotaryCutDirection::ZigZag;
                        if can_zigzag {
                            if lane_links[lane].len() >= 2 {
                                for &(lu, lth, lc, lz) in lane_links[lane].iter().skip(1) {
                                    let z_clamped = clamp_to_shell(lc, lz, r_ceil);
                                    builder.rotary_linear_to(
                                        off_center_wcs(rot, lu, lc, z_clamped),
                                        lth,
                                        cut_feed,
                                        lc.hypot(z_clamped).max(1.0),
                                        MotionRole::LinkTransition,
                                    );
                                }
                            } else {
                                builder.rotary_linear_to(
                                    off_center_wcs(rot, u0, c0, z0),
                                    th0,
                                    cut_feed,
                                    c0.hypot(z0).max(1.0),
                                    MotionRole::LinkTransition,
                                );
                            }
                        } else {
                            let z_link = if let Some(pe) = prev_run_end {
                                let max_r_gap = base_lane[pe..=s]
                                    .iter()
                                    .fold(0.0_f64, |acc, &(_, _, c, z)| acc.max(z.hypot(c)));
                                rot.center_wcs.z
                                    + (max_r_gap.max(r_stock_bound) + 2.0).min(safe_z_rel)
                            } else {
                                safe_z_wcs
                            };
                            emit_safe_link_and_plunge_4ax(
                                builder,
                                &ctx.setup.stock,
                                rot,
                                u0,
                                th0,
                                c0,
                                z0,
                                z_link,
                                r_stock_bound,
                                tool_r,
                                stepover_mm,
                                tool_d,
                                plunge_feed,
                            );
                        }
                        for &(uu, th, c, z) in pts.iter().skip(1) {
                            builder.rotary_linear_to(
                                off_center_wcs(rot, uu, c, z),
                                th,
                                cut_feed,
                                c.hypot(z).max(1.0),
                                MotionRole::Cut,
                            );
                        }
                        prev_run_end = Some(e);
                        builder.pass_count += 1;
                    }
                    prev_lane_continuous = is_full_lane;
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
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_helical_flowline(
    ctx: &StrategyExecContext<'_>,
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    u_samples: &[f64],
    start_deg: f64,
    end_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
    has_eccentric_voids: bool,
    r_ceiling_override: Option<f64>,
    r_outer_est: f64,
    stepover_mm: f64,
    cut_direction: RotaryCutDirection,
    cut_feed: f64,
    plunge_feed: f64,
    smooth_tol: f64,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    let angular_span = end_deg - start_deg;
    let delta_deg = (stepover_mm / r_outer_est.max(2.0))
        .to_degrees()
        .clamp(0.5, 45.0);
    let n_lanes = ((angular_span / delta_deg).ceil() as usize).max(4);
    let lane_step_deg = angular_span / (n_lanes as f64);
    let lane_count = if is_full_turn { n_lanes } else { n_lanes + 1 };

    let refined_lanes: Vec<Vec<(f64, f64, f64, f64)>> = (0..lane_count)
        .map(|lane| {
            let th = start_deg + (lane as f64) * lane_step_deg;
            let reverse = match cut_direction {
                RotaryCutDirection::ZigZag => lane % 2 == 1,
                RotaryCutDirection::Climb => false,
                RotaryCutDirection::Conventional => true,
            };
            let coords: Vec<(f64, f64)> = if reverse {
                u_samples.iter().rev().map(|&u| (u, th)).collect()
            } else {
                u_samples.iter().map(|&u| (u, th)).collect()
            };
            evaluate_and_refine_4axis_strip(
                base_mesh,
                rot,
                cutter,
                c_field,
                &coords,
                r_floor,
                has_eccentric_voids,
                smooth_tol,
            )
        })
        .collect();
    ctx.check_cancel()?;

    let mut r_min_surf = f64::INFINITY;
    let mut r_max_surf = 0.0_f64;
    for lane in &refined_lanes {
        let (lo, hi) = surface_radius_bounds(lane);
        r_min_surf = r_min_surf.min(lo);
        r_max_surf = r_max_surf.max(hi);
    }
    if !r_min_surf.is_finite() {
        return Err(CamError::EmptyToolpath {
            op_name: ctx.op.name.clone(),
        });
    }

    let r_outer = rot.stock_outer_radius_mm.max(r_max_surf);
    let r_rough_top = r_ceiling_override.map_or(r_outer, |c| c.clamp(r_min_surf, r_outer));
    let radial_levels = compute_z_levels(
        r_rough_top,
        r_min_surf,
        ctx.passes.multiple_depths,
        ctx.passes.max_stepdown.value_mm,
        ctx.passes.even_stepdowns,
    )?;
    let safe_z_rel = rot.clearance_radius_mm.max(r_outer + 5.0);
    let safe_z_wcs = rot.center_wcs.z + safe_z_rel;
    let n_levels = radial_levels.len();
    let tool_d = (2.0 * cutter.max_radius_mm()).max(0.1);
    let tool_r = 0.5 * tool_d;
    let rough_tol = smooth_tol.max(0.05);

    // Precompute exact gouge-free ZigZag link transitions between adjacent lanes
    let link_steps = ((lane_step_deg / 1.5).ceil() as usize).clamp(2, 24);
    let lane_links: Vec<Vec<(f64, f64, f64, f64)>> = (0..lane_count)
        .map(|lane| {
            if lane == 0 || cut_direction != RotaryCutDirection::ZigZag {
                return Vec::new();
            }
            let Some(&(u0, th0, _, _)) = refined_lanes[lane].first() else {
                return Vec::new();
            };
            let prev_th = start_deg + ((lane - 1) as f64) * lane_step_deg;
            let coords: Vec<(f64, f64)> = (0..=link_steps)
                .map(|s| {
                    let t = (s as f64) / (link_steps as f64);
                    (u0, prev_th + t * (th0 - prev_th))
                })
                .collect();
            evaluate_and_refine_4axis_strip(
                base_mesh,
                rot,
                cutter,
                c_field,
                &coords,
                r_floor,
                has_eccentric_voids,
                smooth_tol,
            )
        })
        .collect();

    for (li, &r_ceil) in radial_levels.iter().enumerate() {
        ctx.check_cancel()?;
        let is_finish = li + 1 == n_levels;
        let r_prev_ceil = if li == 0 {
            r_rough_top
        } else {
            radial_levels[li - 1]
        };

        if is_finish {
            for (lane, base_lane) in refined_lanes.iter().enumerate() {
                ctx.check_cancel()?;
                let level_pts: Vec<(f64, f64, f64, f64)> = base_lane
                    .iter()
                    .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                    .collect();
                let pts = decimate_4axis_strip(&level_pts, smooth_tol);
                if let Some(&(u0, th0, c0, z0)) = pts.first() {
                    let p0 = off_center_wcs(rot, u0, c0, z0);
                    if lane == 0 || cut_direction != RotaryCutDirection::ZigZag {
                        builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, safe_z_wcs), th0);
                        builder.rotary_linear_to(
                            p0,
                            th0,
                            plunge_feed,
                            c0.hypot(z0).max(1.0),
                            MotionRole::Plunge,
                        );
                    } else {
                        for &(lu, lth, lc, lz) in lane_links[lane].iter().skip(1) {
                            let z_clamped = clamp_to_shell(lc, lz, r_ceil);
                            builder.rotary_linear_to(
                                off_center_wcs(rot, lu, lc, z_clamped),
                                lth,
                                cut_feed,
                                lc.hypot(z_clamped).max(1.0),
                                MotionRole::LinkTransition,
                            );
                        }
                    }

                    for &(u, theta, c, z) in pts.iter().skip(1) {
                        builder.rotary_linear_to(
                            off_center_wcs(rot, u, c, z),
                            theta,
                            cut_feed,
                            c.hypot(z).max(1.0),
                            MotionRole::FinishCut,
                        );
                    }

                    if cut_direction != RotaryCutDirection::ZigZag
                        && let Some(&(ul, thl, cl, zl)) = pts.last()
                    {
                        let pl = off_center_wcs(rot, ul, cl, zl);
                        builder.rotary_rapid_to(DVec3::new(pl.x, pl.y, safe_z_wcs), thl);
                    }
                    builder.pass_count += 1;
                }
            }
        } else {
            let has_off_center = !matches!(c_field, CrossOffsetField::Fixed(c) if c.abs() <= 1e-3);
            let r_stock_bound = if li > 0
                && r_ceiling_override.is_none()
                && stepover_mm < tool_d * 0.95
                && !has_off_center
            {
                r_prev_ceil
            } else {
                r_outer
            };
            let mut prev_lane_continuous = false;

            for (lane, base_lane) in refined_lanes.iter().enumerate() {
                ctx.check_cancel()?;
                let lane_coords: Vec<(f64, f64)> =
                    base_lane.iter().map(|&(u, th, _, _)| (u, th)).collect();
                let active: Vec<bool> = base_lane
                    .iter()
                    .map(|&(u, th, c, z)| {
                        let z_prev = clamp_to_shell(c, z, r_prev_ceil);
                        let z_cut = clamp_to_shell(c, z, r_ceil);
                        if z_cut >= z_prev - 0.02 {
                            return false;
                        }
                        z_cut
                            < eval_rotary_stock_z_rel_under_cutter(
                                &ctx.setup.stock,
                                rot,
                                u,
                                c,
                                tool_r,
                                th,
                            ) + 0.05
                    })
                    .collect();
                let runs = extract_padded_merged_rotary_runs(
                    &lane_coords,
                    &active,
                    tool_r.max(0.5),
                    15.0,
                    tool_d,
                    15.0,
                );
                if runs.is_empty() {
                    prev_lane_continuous = false;
                    continue;
                }

                let is_full_lane =
                    runs.len() == 1 && runs[0].0 == 0 && runs[0].1 + 1 == base_lane.len();
                let mut prev_run_end: Option<usize> = None;

                for (ri, &(s, e)) in runs.iter().enumerate() {
                    let level_pts: Vec<(f64, f64, f64, f64)> = base_lane[s..=e]
                        .iter()
                        .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                        .collect();
                    let pts = decimate_4axis_strip(&level_pts, rough_tol);
                    let Some(&(u0, th0, c0, z0)) = pts.first() else {
                        continue;
                    };
                    let can_zigzag = ri == 0
                        && is_full_lane
                        && prev_lane_continuous
                        && lane > 0
                        && cut_direction == RotaryCutDirection::ZigZag;
                    if can_zigzag {
                        for &(lu, lth, lc, lz) in lane_links[lane].iter().skip(1) {
                            let z_clamped = clamp_to_shell(lc, lz, r_ceil);
                            builder.rotary_linear_to(
                                off_center_wcs(rot, lu, lc, z_clamped),
                                lth,
                                cut_feed,
                                lc.hypot(z_clamped).max(1.0),
                                MotionRole::LinkTransition,
                            );
                        }
                    } else {
                        let z_link = if let Some(pe) = prev_run_end {
                            let max_r_gap = base_lane[pe..=s]
                                .iter()
                                .fold(0.0_f64, |acc, &(_, _, c, z)| acc.max(z.hypot(c)));
                            rot.center_wcs.z + (max_r_gap.max(r_stock_bound) + 2.0).min(safe_z_rel)
                        } else {
                            safe_z_wcs
                        };
                        emit_safe_link_and_plunge_4ax(
                            builder,
                            &ctx.setup.stock,
                            rot,
                            u0,
                            th0,
                            c0,
                            z0,
                            z_link,
                            r_stock_bound,
                            tool_r,
                            stepover_mm,
                            tool_d,
                            plunge_feed,
                        );
                    }
                    for &(u, theta, c, z) in pts.iter().skip(1) {
                        builder.rotary_linear_to(
                            off_center_wcs(rot, u, c, z),
                            theta,
                            cut_feed,
                            c.hypot(z).max(1.0),
                            MotionRole::Cut,
                        );
                    }
                    prev_run_end = Some(e);
                    builder.pass_count += 1;
                }
                prev_lane_continuous = is_full_lane;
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
    }

    Ok(())
}

/// Conservative 4-axis chord decimation in `(u, theta_deg, c_cross, z_rel)` space:
/// never dips `> 2 µm` below convex ridges in `z`, preserves cross-axis `c_cross` accuracy within
/// `tol_mm`, and keeps angular spans `<= 1.5°` on curved contours (`<= 4.0°` on constant-radius zones).
fn decimate_4axis_strip(pts: &[(f64, f64, f64, f64)], tol_mm: f64) -> Vec<(f64, f64, f64, f64)> {
    if pts.len() <= 2 || tol_mm <= 1e-7 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    let mut anchor_idx = 0usize;

    let is_roughing = tol_mm >= 0.04;
    let convex_tol = if is_roughing { 0.002 } else { 0.0015 };
    let cross_tol = if is_roughing {
        tol_mm.min(0.05)
    } else {
        tol_mm.min(0.005)
    };
    let max_ang_curved = if is_roughing { 5.0 } else { 1.5 };
    let max_ang_flat = if is_roughing { 10.0 } else { 4.0 };
    for i in 1..(pts.len() - 1) {
        let a = pts[anchor_idx];
        let b = pts[i + 1];
        let curved = (b.3 - a.3).abs() > 1e-3 || (b.2 - a.2).abs() > 1e-3 || a.2.abs() > 0.5;
        let max_ang = if curved { max_ang_curved } else { max_ang_flat };
        if (b.1 - a.1).abs() > max_ang {
            out.push(pts[i]);
            anchor_idx = i;
            continue;
        }
        let du = b.0 - a.0;
        let dth = b.1 - a.1;
        let denom = du.hypot(dth);
        let mut exceeds = false;
        for &(pu, pth, pc, pz) in &pts[(anchor_idx + 1)..=i] {
            let t = if denom > 1e-12 {
                (((pu - a.0) * du + (pth - a.1) * dth) / (denom * denom)).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let c_interp = a.2 + t * (b.2 - a.2);
            let z_interp = a.3 + t * (b.3 - a.3);
            if (pz - z_interp) > convex_tol
                || (z_interp - pz) > tol_mm
                || (pc - c_interp).abs() > cross_tol
            {
                exceeds = true;
                break;
            }
        }
        if exceeds {
            out.push(pts[i]);
            anchor_idx = i;
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}
