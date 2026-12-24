use chip_cl::{
    ArcDir, ArcPlane, DrillCycleKind, DrillCycleSpec, MotionRole, SegmentMotion3D,
    ToolpathSegment3D, expand_drill_cycle_segments,
};
use chip_math::{DVec2, DVec3, MM_PER_INCH};

use crate::{
    modal::{
        LineWriter, ModalState, collapse_spaces, emit_linear_or_rapid, format_finite_decimal,
        quantize_coord, sanitize_comment_ascii, validate_no_control_chars,
    },
    profile::{ArcCenterMode, PostError, PostProfile, PostUnits},
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolChangeEmitSpec<'a> {
    pub suppress_m6: bool,
    pub tool_number: u32,
    pub length_offset: u32,
    pub tool_desc: &'a str,
    pub is_first_tool: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ArcEmitSpec {
    pub start_wcs: DVec3,
    pub plane: ArcPlane,
    pub dir: ArcDir,
    pub end_wcs: DVec3,
    pub center_offset_ijk: DVec3,
    pub radius_mm: f64,
    pub turns: u32,
    pub feed_mm_min: f64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DrillEmitSpec {
    pub cur_wcs: DVec3,
    pub kind: DrillCycleKind,
    pub bottom_wcs: DVec3,
    pub r_plane_z_wcs: f64,
    pub clear_z_wcs: f64,
    pub peck_q_mm: f64,
    pub decreasing_factor: Option<f64>,
    pub min_peck_mm: f64,
    pub chip_break_retract_mm: f64,
    pub dwell_sec: f64,
    pub feed_mm_min: f64,
}

pub(crate) fn handle_tool_change(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    active_tool_num: &mut Option<u32>,
    spec: &ToolChangeEmitSpec<'_>,
) -> Result<(), PostError> {
    let _ = spec.is_first_tool;
    if *active_tool_num == Some(spec.tool_number) {
        return Ok(());
    }
    *active_tool_num = Some(spec.tool_number);

    writer.push_comment_text(&format!("Tool T{}: {}", spec.tool_number, spec.tool_desc))?;

    if spec.suppress_m6 {
        return Ok(());
    }

    if profile.tool_change_block.is_empty() {
        writer.push_code_line(&format!("T{} M6", spec.tool_number))?;
        if profile.use_g43_length_offset {
            writer.push_code_line(&format!("G43 H{}", spec.length_offset))?;
        }
    } else {
        let safe_desc = sanitize_comment_ascii(spec.tool_desc);
        for tmpl in &profile.tool_change_block {
            validate_no_control_chars(tmpl)?;
            if tmpl.contains("G43") && !profile.use_g43_length_offset {
                continue;
            }
            let line = tmpl
                .replace("{tool_number}", &spec.tool_number.to_string())
                .replace("{length_offset}", &spec.length_offset.to_string())
                .replace("{tool_desc}", &safe_desc);
            validate_no_control_chars(&line)?;
            let collapsed = collapse_spaces(&line);
            if !collapsed.is_empty() {
                writer.push_code_line(&collapsed)?;
            }
        }
    }
    modal.force_full_next_move();
    Ok(())
}

pub(crate) fn emit_split_arc_move(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    spec: &ArcEmitSpec,
) -> Result<(), PostError> {
    let center_wcs = spec.start_wcs + spec.center_offset_ijk;
    let signed_sweep_rad = compute_arc_signed_sweep(
        spec.start_wcs,
        spec.end_wcs,
        center_wcs,
        spec.plane,
        spec.dir,
        spec.turns,
    );
    if signed_sweep_rad.abs() <= 1e-8 || spec.radius_mm <= 1e-6 {
        return emit_linear_or_rapid(writer, profile, modal, spec.end_wcs, Some(spec.feed_mm_min));
    }

    let full_seg = ToolpathSegment3D {
        start_wcs: spec.start_wcs,
        end_wcs: spec.end_wcs,
        motion: SegmentMotion3D::Arc {
            plane: spec.plane,
            dir: spec.dir,
            center_wcs,
            radius_mm: spec.radius_mm,
            signed_sweep_rad,
            feed_mm_min: spec.feed_mm_min,
            role: MotionRole::Cut,
        },
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
    };

    let axial_delta = match spec.plane {
        ArcPlane::XY => (spec.end_wcs.z - spec.start_wcs.z).abs(),
        ArcPlane::XZ => (spec.end_wcs.y - spec.start_wcs.y).abs(),
        ArcPlane::YZ => (spec.end_wcs.x - spec.start_wcs.x).abs(),
    };
    let is_helical = axial_delta > 1e-5;

    // Linearize to `G1` chords whenever arcs (or helical arcs) are disabled in the post profile.
    if !profile.allow_arcs || (is_helical && !profile.allow_helical_arcs) {
        let tol = profile.helical_linearize_tol_mm.clamp(0.002, 0.2);
        return linearize_arc_span_to_g1(
            writer,
            profile,
            modal,
            &full_seg,
            0.0,
            1.0,
            spec.end_wcs,
            signed_sweep_rad.abs(),
            spec.radius_mm,
            spec.feed_mm_min,
            tol,
            4,
        );
    }

    let max_sweep_deg = if profile.arc_center_mode == ArcCenterMode::Radius {
        profile.max_arc_sweep_deg.clamp(15.0, 175.0)
    } else {
        profile.max_arc_sweep_deg.clamp(15.0, 360.0)
    };
    // Subtract a tiny tolerance before `ceil()` so exact quadrant/semicircle arcs
    // (e.g. `90.00000000000001°` due to 1-ULP trig differences between x86_64 and ARM64)
    // do not spuriously split into two 45° halves.
    const ARC_SWEEP_RATIO_EPS: f64 = 1e-6;
    let sweep_ratio = signed_sweep_rad.abs().to_degrees() / max_sweep_deg;
    let sub_count = ((sweep_ratio - ARC_SWEEP_RATIO_EPS).ceil() as usize).max(1);

    let g_arc = match spec.dir {
        ArcDir::CW => "G2",
        ArcDir::CCW => "G3",
    };
    let strip = profile.suppress_trailing_zeros;
    let fallback_tol = profile.helical_linearize_tol_mm.clamp(0.002, 0.02);

    if !spec.feed_mm_min.is_finite() {
        return Err(PostError::NonFiniteValue { field: "F" });
    }
    let f_scaled = profile.units.scale_from_mm(spec.feed_mm_min).max(0.1);
    let fs = format_finite_decimal("F", f_scaled, profile.feed_decimals, strip)?;

    for k in 1..=sub_count {
        let t0 = (k - 1) as f64 / sub_count as f64;
        let t1 = k as f64 / sub_count as f64;
        let sub_end = if k == sub_count {
            spec.end_wcs
        } else {
            full_seg.sample_point(t1)
        };
        let sub_sweep_rad = signed_sweep_rad / (sub_count as f64);

        let Some(verified) = prepare_verified_quantized_sub_arc(
            profile,
            modal,
            spec,
            center_wcs,
            sub_end,
            sub_sweep_rad,
        )?
        else {
            linearize_arc_span_to_g1(
                writer,
                profile,
                modal,
                &full_seg,
                t0,
                t1,
                sub_end,
                sub_sweep_rad.abs(),
                spec.radius_mm,
                spec.feed_mm_min,
                fallback_tol,
                1,
            )?;
            continue;
        };

        // Switch active plane (`G17` / `G18` / `G19`) lazily only when emitting a true `G2`/`G3`.
        if modal.plane != spec.plane {
            let pcode = match spec.plane {
                ArcPlane::XY => "G17",
                ArcPlane::XZ => "G18",
                ArcPlane::YZ => "G19",
            };
            writer.push_code_line(pcode)?;
            modal.plane = spec.plane;
        }

        let mut words: Vec<String> = Vec::with_capacity(8);
        if modal.motion_code != Some(g_arc) {
            words.push(g_arc.to_string());
            modal.motion_code = Some(g_arc);
        }

        // Emit changed coordinates (forcing the first in-plane axis only for verified full-360° arcs
        // so G17/G18/G19 blocks always carry an in-plane coordinate word).
        let mut emitted_coord = false;
        if verified.x_changed {
            words.push(format!("X{}", verified.xs));
            modal.x_word = Some(verified.xs.clone());
            modal.last_emitted_pos_units[0] = verified.qx_u;
            modal.last_emitted_pos_mm[0] = verified.qx_mm;
            emitted_coord = true;
        }
        if verified.y_changed {
            words.push(format!("Y{}", verified.ys));
            modal.y_word = Some(verified.ys.clone());
            modal.last_emitted_pos_units[1] = verified.qy_u;
            modal.last_emitted_pos_mm[1] = verified.qy_mm;
            emitted_coord = true;
        }
        if verified.z_changed {
            words.push(format!("Z{}", verified.zs));
            modal.z_word = Some(verified.zs.clone());
            modal.last_emitted_pos_units[2] = verified.qz_u;
            modal.last_emitted_pos_mm[2] = verified.qz_mm;
            emitted_coord = true;
        }
        if !emitted_coord {
            match spec.plane {
                ArcPlane::XY | ArcPlane::XZ => {
                    words.push(format!("X{}", verified.xs));
                    modal.x_word = Some(verified.xs);
                    modal.last_emitted_pos_units[0] = verified.qx_u;
                    modal.last_emitted_pos_mm[0] = verified.qx_mm;
                }
                ArcPlane::YZ => {
                    words.push(format!("Y{}", verified.ys));
                    modal.y_word = Some(verified.ys);
                    modal.last_emitted_pos_units[1] = verified.qy_u;
                    modal.last_emitted_pos_mm[1] = verified.qy_mm;
                }
            }
        }

        words.extend(verified.center_or_r_words);

        if modal.f_word.as_deref() != Some(fs.as_str()) {
            words.push(format!("F{fs}"));
            modal.f_word = Some(fs.clone());
        }

        writer.push_code_line(&words.join(" "))?;
    }

    Ok(())
}

struct VerifiedSubArc {
    xs: String,
    ys: String,
    zs: String,
    qx_u: f64,
    qy_u: f64,
    qz_u: f64,
    qx_mm: f64,
    qy_mm: f64,
    qz_mm: f64,
    x_changed: bool,
    y_changed: bool,
    z_changed: bool,
    center_or_r_words: Vec<String>,
}

/// Verifies a quantized sub-arc in both `f64` and simulated `f32` (GRBL 1.1 `mc_arc` + Error 33
/// and Smoothieware `atan2f` wraparound), returning `Ok(None)` when the sub-arc must fall back to
/// chord-bounded `G1` linearization.
fn prepare_verified_quantized_sub_arc(
    profile: &PostProfile,
    modal: &ModalState,
    spec: &ArcEmitSpec,
    center_wcs: DVec3,
    sub_end: DVec3,
    sub_sweep_rad: f64,
) -> Result<Option<VerifiedSubArc>, PostError> {
    const MAX_F64_RADIUS_MISMATCH_MM: f64 = 0.002;
    const MAX_F32_RADIUS_MISMATCH_MM: f32 = 0.003;
    const GRBL_ANGULAR_WRAP_EPS_F32: f32 = 5e-7;
    const SAFE_F32_ANGULAR_MARGIN: f32 = 1e-4;
    const MAX_R_MODE_SWEEP_RAD: f64 = 175.0 * std::f64::consts::PI / 180.0;

    let (xs, qx_u, qx_mm) = quantize_coord("X", sub_end.x, profile)?;
    let (ys, qy_u, qy_mm) = quantize_coord("Y", sub_end.y, profile)?;
    let (zs, qz_u, qz_mm) = quantize_coord("Z", sub_end.z, profile)?;

    let x_changed = modal.x_word.as_deref() != Some(xs.as_str());
    let y_changed = modal.y_word.as_deref() != Some(ys.as_str());
    let z_changed = modal.z_word.as_deref() != Some(zs.as_str());

    let (u_changed, v_changed) = match spec.plane {
        ArcPlane::XY => (x_changed, y_changed),
        ArcPlane::XZ => (x_changed, z_changed),
        ArcPlane::YZ => (y_changed, z_changed),
    };

    let q_start_mm = DVec3::from_array(modal.last_emitted_pos_mm);
    let q_start_u = DVec3::from_array(modal.last_emitted_pos_units);
    let q_end_mm = DVec3::new(qx_mm, qy_mm, qz_mm);
    let q_end_u = DVec3::new(qx_u, qy_u, qz_u);

    let qs = project_plane_2d(spec.plane, q_start_mm);
    let qe = project_plane_2d(spec.plane, q_end_mm);
    let qs_u = project_plane_2d(spec.plane, q_start_u);
    let qe_u = project_plane_2d(spec.plane, q_end_u);
    let q_chord_mm = qs.distance(qe);

    let sub_is_full_circle = sub_sweep_rad.abs() >= std::f64::consts::TAU - 1e-4;
    let unit_lsb_u = 10_f64.powi(-(profile.coord_decimals as i32));
    let unit_lsb_mm = profile.units.scale_to_mm(unit_lsb_u);
    let min_chord_mm = profile.min_arc_chord_mm.max(2.0 * unit_lsb_mm);
    let min_radius_mm = profile.min_arc_radius_mm.max(1e-4);
    let max_radius_mm = profile.max_arc_radius_mm.max(min_radius_mm);

    // 1. Non-360° endpoint collapse & modal-suppression guard (catches both planar micro-arcs
    //    and helical ramps where only the axial coordinate changed!).
    if !sub_is_full_circle
        && ((!u_changed && !v_changed) || q_chord_mm <= 1e-9 || q_chord_mm < min_chord_mm)
    {
        return Ok(None);
    }

    let unit_scale_f32 = match profile.units {
        PostUnits::Mm => 1.0_f32,
        PostUnits::Inch => MM_PER_INCH as f32,
    };

    // Helper verifying a candidate quantized center in both `f64` and simulated `f32` firmware.
    let verify_candidate = |qc_mm: DVec2,
                            off_u32: f32,
                            off_v32: f32,
                            r_s32: f32,
                            r_e32: f32,
                            r_u32: f32,
                            r_v32: f32,
                            rt_u32: f32,
                            rt_v32: f32|
     -> bool {
        let r_start_64 = qs.distance(qc_mm);
        let r_end_64 = qe.distance(qc_mm);
        let r_avg_64 = 0.5 * (r_start_64 + r_end_64);
        if !r_start_64.is_finite()
            || !r_end_64.is_finite()
            || r_avg_64 < min_radius_mm
            || r_avg_64 > max_radius_mm
            || (r_start_64 - r_end_64).abs() > MAX_F64_RADIUS_MISMATCH_MM
        {
            return false;
        }
        if !off_u32.is_finite()
            || !off_v32.is_finite()
            || off_u32.hypot(off_v32) <= 1e-5_f32
            || !r_s32.is_finite()
            || !r_e32.is_finite()
            || r_s32 < min_radius_mm as f32 * 0.99
            || (r_s32 - r_e32).abs() > MAX_F32_RADIUS_MISMATCH_MM
        {
            return false;
        }

        // Verify f64 angular sweep matches intended sweep without flipping or wrapping.
        let a0_64 = (qs.y - qc_mm.y).atan2(qs.x - qc_mm.x);
        let a1_64 = (qe.y - qc_mm.y).atan2(qe.x - qc_mm.x);
        let ccw = spec.dir == ArcDir::CCW;
        let raw_64 = if ccw {
            (a1_64 - a0_64).rem_euclid(std::f64::consts::TAU)
        } else {
            (a0_64 - a1_64).rem_euclid(std::f64::consts::TAU)
        };
        if !sub_is_full_circle {
            if raw_64 <= 1e-4 || raw_64 >= std::f64::consts::TAU - 1e-4 {
                return false;
            }
            if (raw_64 - sub_sweep_rad.abs()).abs() > 0.12 {
                return false;
            }
        }

        // Faithful GRBL 1.1 `mc_arc` f32 cross/dot `atan2f` travel check.
        let cross32 = r_u32 * rt_v32 - r_v32 * rt_u32;
        let dot32 = r_u32 * rt_u32 + r_v32 * rt_v32;
        let raw_grbl = cross32.atan2(dot32);
        let mut grbl_travel = raw_grbl;
        match spec.dir {
            ArcDir::CW => {
                if grbl_travel >= -GRBL_ANGULAR_WRAP_EPS_F32 {
                    grbl_travel -= std::f32::consts::TAU;
                }
            }
            ArcDir::CCW => {
                if grbl_travel <= GRBL_ANGULAR_WRAP_EPS_F32 {
                    grbl_travel += std::f32::consts::TAU;
                }
            }
        }

        // Faithful Smoothieware `atan2f` difference travel check.
        let mut smoothie_travel = rt_v32.atan2(rt_u32) - r_v32.atan2(r_u32);
        match spec.dir {
            ArcDir::CW => {
                if smoothie_travel >= -GRBL_ANGULAR_WRAP_EPS_F32 {
                    smoothie_travel -= std::f32::consts::TAU;
                }
                while smoothie_travel < -std::f32::consts::TAU - 1e-5_f32 {
                    smoothie_travel += std::f32::consts::TAU;
                }
            }
            ArcDir::CCW => {
                if smoothie_travel <= GRBL_ANGULAR_WRAP_EPS_F32 {
                    smoothie_travel += std::f32::consts::TAU;
                }
                while smoothie_travel > std::f32::consts::TAU + 1e-5_f32 {
                    smoothie_travel -= std::f32::consts::TAU;
                }
            }
        }

        if !sub_is_full_circle {
            if raw_grbl.abs() <= SAFE_F32_ANGULAR_MARGIN {
                return false;
            }
            if grbl_travel.abs() >= std::f32::consts::TAU - 1e-3_f32
                || smoothie_travel.abs() >= std::f32::consts::TAU - 1e-3_f32
            {
                return false;
            }
        }

        (f64::from(grbl_travel) - sub_sweep_rad).abs() <= 0.05
            && (f64::from(smoothie_travel) - sub_sweep_rad).abs() <= 0.05
    };

    let ps_u32 = (qs_u.x as f32) * unit_scale_f32;
    let ps_v32 = (qs_u.y as f32) * unit_scale_f32;
    let pe_u32 = (qe_u.x as f32) * unit_scale_f32;
    let pe_v32 = (qe_u.y as f32) * unit_scale_f32;

    let center_or_r_words = match profile.arc_center_mode {
        ArcCenterMode::IncrementalIjk => {
            let (u_lbl, v_lbl) = plane_ijk_labels(spec.plane);
            let raw_ijk_mm = center_wcs - q_start_mm;
            let raw_2d_mm = project_plane_2d(spec.plane, raw_ijk_mm);
            let base_u_units = profile.units.scale_from_mm(raw_2d_mm.x);
            let base_v_units = profile.units.scale_from_mm(raw_2d_mm.y);

            let eval_ijk =
                |u_in: f64, v_in: f64| -> Result<Option<(Vec<String>, f64)>, PostError> {
                    let u_word = format_finite_decimal(
                        u_lbl,
                        u_in,
                        profile.coord_decimals,
                        profile.suppress_trailing_zeros,
                    )?;
                    let v_word = format_finite_decimal(
                        v_lbl,
                        v_in,
                        profile.coord_decimals,
                        profile.suppress_trailing_zeros,
                    )?;
                    let q_iu_u = u_word.parse::<f64>().unwrap_or(0.0);
                    let q_iv_u = v_word.parse::<f64>().unwrap_or(0.0);
                    let q_iu_mm = profile.units.scale_to_mm(q_iu_u);
                    let q_iv_mm = profile.units.scale_to_mm(q_iv_u);
                    if q_iu_mm.hypot(q_iv_mm) <= 1e-9 {
                        return Ok(None);
                    }
                    let qc_mm = DVec2::new(qs.x + q_iu_mm, qs.y + q_iv_mm);
                    let off_u32 = (q_iu_u as f32) * unit_scale_f32;
                    let off_v32 = (q_iv_u as f32) * unit_scale_f32;
                    let r_s32 = off_u32.hypot(off_v32);
                    let rt_u32 = (pe_u32 - ps_u32) - off_u32;
                    let rt_v32 = (pe_v32 - ps_v32) - off_v32;
                    let r_e32 = rt_u32.hypot(rt_v32);
                    if verify_candidate(
                        qc_mm, off_u32, off_v32, r_s32, r_e32, -off_u32, -off_v32, rt_u32, rt_v32,
                    ) {
                        let mismatch = (qs.distance(qc_mm) - qe.distance(qc_mm)).abs();
                        Ok(Some((
                            vec![format!("{u_lbl}{u_word}"), format!("{v_lbl}{v_word}")],
                            mismatch,
                        )))
                    } else {
                        Ok(None)
                    }
                };

            if let Some((words, _)) = eval_ijk(base_u_units, base_v_units)? {
                words
            } else {
                // If default 0.5-LSB rounding narrowly misses the 0.002 mm target (e.g. adverse
                // diagonal rounding on a 90° arc), probe the 8 adjacent ±1-LSB quantized centers
                // before falling back to chord-bounded `G1` linearization.
                let mut best: Option<(Vec<String>, f64)> = None;
                for du in [-1.0_f64, 0.0, 1.0] {
                    for dv in [-1.0_f64, 0.0, 1.0] {
                        if du == 0.0 && dv == 0.0 {
                            continue;
                        }
                        if let Some(cand) = eval_ijk(
                            base_u_units + du * unit_lsb_u,
                            base_v_units + dv * unit_lsb_u,
                        )? && best.as_ref().is_none_or(|b| cand.1 < b.1)
                        {
                            best = Some(cand);
                        }
                    }
                }
                match best {
                    Some((words, _)) => words,
                    None => return Ok(None),
                }
            }
        }
        ArcCenterMode::AbsoluteIjk => {
            let (u_lbl, v_lbl) = plane_ijk_labels(spec.plane);
            let raw_c_2d = project_plane_2d(spec.plane, center_wcs);
            let base_u_units = profile.units.scale_from_mm(raw_c_2d.x);
            let base_v_units = profile.units.scale_from_mm(raw_c_2d.y);

            let eval_abs =
                |u_in: f64, v_in: f64| -> Result<Option<(Vec<String>, f64)>, PostError> {
                    let u_word = format_finite_decimal(
                        u_lbl,
                        u_in,
                        profile.coord_decimals,
                        profile.suppress_trailing_zeros,
                    )?;
                    let v_word = format_finite_decimal(
                        v_lbl,
                        v_in,
                        profile.coord_decimals,
                        profile.suppress_trailing_zeros,
                    )?;
                    let q_cu_u = u_word.parse::<f64>().unwrap_or(0.0);
                    let q_cv_u = v_word.parse::<f64>().unwrap_or(0.0);
                    let qc_mm = DVec2::new(
                        profile.units.scale_to_mm(q_cu_u),
                        profile.units.scale_to_mm(q_cv_u),
                    );
                    let off_mm = qc_mm - qs;
                    if off_mm.length() <= 1e-9 {
                        return Ok(None);
                    }
                    let c_u32 = (q_cu_u as f32) * unit_scale_f32;
                    let c_v32 = (q_cv_u as f32) * unit_scale_f32;
                    let r_u32 = ps_u32 - c_u32;
                    let r_v32 = ps_v32 - c_v32;
                    let rt_u32 = pe_u32 - c_u32;
                    let rt_v32 = pe_v32 - c_v32;
                    let r_s32 = r_u32.hypot(r_v32);
                    let r_e32 = rt_u32.hypot(rt_v32);
                    if verify_candidate(
                        qc_mm, -r_u32, -r_v32, r_s32, r_e32, r_u32, r_v32, rt_u32, rt_v32,
                    ) {
                        let mismatch = (qs.distance(qc_mm) - qe.distance(qc_mm)).abs();
                        Ok(Some((
                            vec![format!("{u_lbl}{u_word}"), format!("{v_lbl}{v_word}")],
                            mismatch,
                        )))
                    } else {
                        Ok(None)
                    }
                };

            if let Some((words, _)) = eval_abs(base_u_units, base_v_units)? {
                words
            } else {
                let mut best: Option<(Vec<String>, f64)> = None;
                for du in [-1.0_f64, 0.0, 1.0] {
                    for dv in [-1.0_f64, 0.0, 1.0] {
                        if du == 0.0 && dv == 0.0 {
                            continue;
                        }
                        if let Some(cand) = eval_abs(
                            base_u_units + du * unit_lsb_u,
                            base_v_units + dv * unit_lsb_u,
                        )? && best.as_ref().is_none_or(|b| cand.1 < b.1)
                        {
                            best = Some(cand);
                        }
                    }
                }
                match best {
                    Some((words, _)) => words,
                    None => return Ok(None),
                }
            }
        }
        ArcCenterMode::Radius => {
            if sub_is_full_circle || sub_sweep_rad.abs() > MAX_R_MODE_SWEEP_RAD + 1e-6 {
                return Ok(None);
            }
            let r_word = format_finite_decimal(
                "R",
                profile.units.scale_from_mm(spec.radius_mm),
                profile.coord_decimals,
                profile.suppress_trailing_zeros,
            )?;
            let q_r_u = r_word.parse::<f64>().unwrap_or(0.0);
            let q_r_mm = profile.units.scale_to_mm(q_r_u);
            if q_r_mm < 0.5 * q_chord_mm + 1e-6 || q_r_mm < min_radius_mm || q_r_mm > max_radius_mm
            {
                return Ok(None);
            }

            // Reconstruct R-mode center in f64
            let half_chord = 0.5 * q_chord_mm;
            let h = (q_r_mm * q_r_mm - half_chord * half_chord).max(0.0).sqrt();
            let mid = 0.5 * (qs + qe);
            let dir_u = (qe - qs) / q_chord_mm;
            let left_perp = DVec2::new(-dir_u.y, dir_u.x);
            let qc_mm = if spec.dir == ArcDir::CCW {
                mid + left_perp * h
            } else {
                mid - left_perp * h
            };

            // Reconstruct R-mode center using GRBL 1.1's exact f32 formula
            let x32 = pe_u32 - ps_u32;
            let y32 = pe_v32 - ps_v32;
            let r32 = (q_r_u as f32) * unit_scale_f32;
            let h_x2_div_d = 4.0_f32 * r32 * r32 - x32 * x32 - y32 * y32;
            if h_x2_div_d <= 0.0_f32 {
                return Ok(None);
            }
            let chord32 = x32.hypot(y32);
            if chord32 <= 1e-5_f32 {
                return Ok(None);
            }
            let mut h_fac = -h_x2_div_d.sqrt() / chord32;
            if spec.dir == ArcDir::CCW {
                h_fac = -h_fac;
            }
            let off_u32 = 0.5_f32 * (x32 - y32 * h_fac);
            let off_v32 = 0.5_f32 * (y32 + x32 * h_fac);
            let r_s32 = off_u32.hypot(off_v32);
            let rt_u32 = x32 - off_u32;
            let rt_v32 = y32 - off_v32;
            let r_e32 = rt_u32.hypot(rt_v32);
            if !verify_candidate(
                qc_mm, off_u32, off_v32, r_s32, r_e32, -off_u32, -off_v32, rt_u32, rt_v32,
            ) {
                return Ok(None);
            }
            vec![format!("R{r_word}")]
        }
    };

    Ok(Some(VerifiedSubArc {
        xs,
        ys,
        zs,
        qx_u,
        qy_u,
        qz_u,
        qx_mm,
        qy_mm,
        qz_mm,
        x_changed,
        y_changed,
        z_changed,
        center_or_r_words,
    }))
}

#[allow(clippy::too_many_arguments)]
fn linearize_arc_span_to_g1(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    full_seg: &ToolpathSegment3D,
    t0: f64,
    t1: f64,
    span_end_wcs: DVec3,
    span_sweep_abs: f64,
    radius_mm: f64,
    feed_mm_min: f64,
    tol_mm: f64,
    min_chords: usize,
) -> Result<(), PostError> {
    let sagitta_mm = radius_mm * (1.0 - (0.5 * span_sweep_abs).cos());
    let n_chords = if min_chords <= 1 && sagitta_mm <= tol_mm {
        1
    } else {
        let cos_arg = (1.0 - (tol_mm / radius_mm.max(1e-4)).clamp(0.0, 0.5)).clamp(-1.0, 1.0);
        let step_rad = (2.0 * cos_arg.acos()).max(0.01);
        ((span_sweep_abs / step_rad).ceil() as usize).clamp(min_chords.max(1), 4096)
    };
    for j in 1..=n_chords {
        let pt = if j == n_chords {
            span_end_wcs
        } else {
            let u = t0 + (t1 - t0) * (j as f64 / n_chords as f64);
            full_seg.sample_point(u)
        };
        emit_linear_or_rapid(writer, profile, modal, pt, Some(feed_mm_min))?;
    }
    Ok(())
}

#[inline]
fn project_plane_2d(plane: ArcPlane, p: DVec3) -> DVec2 {
    match plane {
        ArcPlane::XY => DVec2::new(p.x, p.y),
        ArcPlane::XZ => DVec2::new(p.x, p.z),
        ArcPlane::YZ => DVec2::new(p.y, p.z),
    }
}

#[inline]
const fn plane_ijk_labels(plane: ArcPlane) -> (&'static str, &'static str) {
    match plane {
        ArcPlane::XY => ("I", "J"),
        ArcPlane::XZ => ("I", "K"),
        ArcPlane::YZ => ("J", "K"),
    }
}

pub(crate) fn emit_drill_cycle(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    spec: &DrillEmitSpec,
) -> Result<DVec3, PostError> {
    let has_decreasing_peck = matches!(
        spec.kind,
        DrillCycleKind::ChipBreak | DrillCycleKind::DeepPeck
    ) && spec.decreasing_factor.is_some_and(|f| f < 0.999);

    if profile.expand_drill_cycles || has_decreasing_peck {
        if modal.canned_active {
            writer.push_code_line("G80")?;
            modal.canned_active = false;
            modal.force_full_next_move();
        }
        let segs: Vec<ToolpathSegment3D> = expand_drill_cycle_segments(
            spec.cur_wcs,
            DrillCycleSpec {
                kind: spec.kind,
                bottom_wcs: spec.bottom_wcs,
                r_plane_z_wcs: spec.r_plane_z_wcs,
                clear_z_wcs: spec.clear_z_wcs,
                peck_q_mm: spec.peck_q_mm,
                decreasing_factor: spec.decreasing_factor,
                min_peck_mm: spec.min_peck_mm,
                chip_break_retract_mm: spec.chip_break_retract_mm,
                dwell_sec: spec.dwell_sec,
                feed_mm_min: spec.feed_mm_min,
            },
        );
        let mut cur_wcs = spec.cur_wcs;
        let mut emitted_dwell = false;
        for seg in &segs {
            match seg.motion {
                SegmentMotion3D::Rapid => {
                    emit_linear_or_rapid(writer, profile, modal, seg.end_wcs, None)?;
                }
                SegmentMotion3D::Linear {
                    feed_mm_min: f_seg, ..
                } => {
                    emit_linear_or_rapid(writer, profile, modal, seg.end_wcs, Some(f_seg))?;
                    if !emitted_dwell
                        && spec.dwell_sec > 1e-4
                        && (seg.end_wcs.z - spec.bottom_wcs.z).abs() <= 1e-4
                    {
                        writer.push_code_line(&format!(
                            "G4 P{}",
                            format_finite_decimal("P", spec.dwell_sec, 2, true)?
                        ))?;
                        emitted_dwell = true;
                    }
                }
                SegmentMotion3D::Arc { .. } => {}
            }
            cur_wcs = seg.end_wcs;
        }
        Ok(cur_wcs)
    } else {
        emit_native_drill_cycle(writer, profile, modal, spec)?;
        let end_z = spec.clear_z_wcs.max(spec.r_plane_z_wcs);
        Ok(DVec3::new(spec.bottom_wcs.x, spec.bottom_wcs.y, end_z))
    }
}

fn emit_native_drill_cycle(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    spec: &DrillEmitSpec,
) -> Result<(), PostError> {
    let retract_mode = if spec.clear_z_wcs > spec.r_plane_z_wcs + 1e-4 {
        "G98"
    } else {
        "G99"
    };
    let cycle_code = match spec.kind {
        DrillCycleKind::Spot if spec.dwell_sec > 1e-4 => "G82",
        DrillCycleKind::Spot | DrillCycleKind::Simple => "G81",
        DrillCycleKind::ChipBreak => "G73",
        DrillCycleKind::DeepPeck => "G83",
    };

    let c_dec = profile.coord_decimals;
    let strip = profile.suppress_trailing_zeros;
    let (xs, qx_u, qx_mm) = quantize_coord("X", spec.bottom_wcs.x, profile)?;
    let (ys, qy_u, qy_mm) = quantize_coord("Y", spec.bottom_wcs.y, profile)?;
    let zs = format_finite_decimal(
        "Z",
        profile.units.scale_from_mm(spec.bottom_wcs.z),
        c_dec,
        strip,
    )?;
    let rs = format_finite_decimal(
        "R",
        profile.units.scale_from_mm(spec.r_plane_z_wcs),
        c_dec,
        strip,
    )?;
    if !spec.feed_mm_min.is_finite() {
        return Err(PostError::NonFiniteValue { field: "F" });
    }
    let fs = format_finite_decimal(
        "F",
        profile.units.scale_from_mm(spec.feed_mm_min).max(0.1),
        profile.feed_decimals,
        strip,
    )?;

    let mut words = vec![
        retract_mode.to_string(),
        cycle_code.to_string(),
        format!("X{xs}"),
        format!("Y{ys}"),
        format!("Z{zs}"),
        format!("R{rs}"),
    ];
    if matches!(
        spec.kind,
        DrillCycleKind::ChipBreak | DrillCycleKind::DeepPeck
    ) {
        if !spec.peck_q_mm.is_finite() {
            return Err(PostError::NonFiniteValue { field: "Q" });
        }
        let qs = format_finite_decimal(
            "Q",
            profile.units.scale_from_mm(spec.peck_q_mm.max(0.05)),
            c_dec,
            strip,
        )?;
        words.push(format!("Q{qs}"));
    }
    if cycle_code == "G82" {
        words.push(format!(
            "P{}",
            format_finite_decimal("P", spec.dwell_sec, 2, true)?
        ));
    }
    words.push(format!("F{fs}"));

    writer.push_code_line(&words.join(" "))?;
    let (ret_zs, q_ret_z_u, q_ret_z_mm) =
        quantize_coord("Z", spec.clear_z_wcs.max(spec.r_plane_z_wcs), profile)?;
    modal.canned_active = true;
    modal.motion_code = Some(cycle_code);
    modal.x_word = Some(xs);
    modal.y_word = Some(ys);
    modal.z_word = Some(ret_zs);
    modal.last_emitted_pos_units = [qx_u, qy_u, q_ret_z_u];
    modal.last_emitted_pos_mm = [qx_mm, qy_mm, q_ret_z_mm];
    modal.f_word = Some(fs);
    Ok(())
}

fn compute_arc_signed_sweep(
    start_wcs: DVec3,
    end_wcs: DVec3,
    center_wcs: DVec3,
    plane: ArcPlane,
    dir: ArcDir,
    turns: u32,
) -> f64 {
    let (su, sv, eu, ev) = match plane {
        ArcPlane::XY => (
            start_wcs.x - center_wcs.x,
            start_wcs.y - center_wcs.y,
            end_wcs.x - center_wcs.x,
            end_wcs.y - center_wcs.y,
        ),
        ArcPlane::XZ => (
            start_wcs.x - center_wcs.x,
            start_wcs.z - center_wcs.z,
            end_wcs.x - center_wcs.x,
            end_wcs.z - center_wcs.z,
        ),
        ArcPlane::YZ => (
            start_wcs.y - center_wcs.y,
            start_wcs.z - center_wcs.z,
            end_wcs.y - center_wcs.y,
            end_wcs.z - center_wcs.z,
        ),
    };
    let a0 = sv.atan2(su);
    let a1 = ev.atan2(eu);
    let ccw = dir == ArcDir::CCW;
    let raw = if ccw {
        (a1 - a0).rem_euclid(std::f64::consts::TAU)
    } else {
        (a0 - a1).rem_euclid(std::f64::consts::TAU)
    };
    let chord = (su - eu).hypot(sv - ev);
    let r_start = su.hypot(sv);
    let base = if raw <= 1e-8 || raw >= std::f64::consts::TAU - 1e-8 {
        if chord <= 1e-7 && r_start > 1e-5 {
            std::f64::consts::TAU
        } else {
            0.0
        }
    } else {
        raw
    };
    let total = base + f64::from(turns) * std::f64::consts::TAU;
    if ccw { total } else { -total }
}
