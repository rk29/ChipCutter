#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Faithful GRBL 1.1 (`gcode.c` + `mc_arc`) and Smoothieware (`Robot::append_arc`) single-precision
//! (`f32`) firmware oracle verifying every posted `G2`/`G3` arc block across dialects, units,
//! center modes, and planes.

use chip_cl::{
    ArcDir, ArcPlane, ClEvent, MotionRole, SegmentMotion3D, ToolpathBuilder, VerticalArcMove,
    WorkOffsetSlot, XyArcMove,
};
use chip_math::{DVec2, DVec3, MM_PER_INCH};
use chip_post::{
    ArcCenterMode, OperationPostInput, PostStockSummary, PostUnits, SetupPostInput,
    post_process_setup, resolve_post_profile,
};
use chip_tools::default_starter_tool_library;

/// Single-precision GRBL 1.1 / Smoothieware angular wraparound epsilon (`5e-7f`).
const FIRMWARE_ANGULAR_WRAP_EPS_F32: f32 = 5e-7;

#[derive(Debug, Clone)]
struct OracleResult {
    arc_blocks_checked: usize,
    linear_blocks_checked: usize,
    swept_points_mm: Vec<DVec3>,
    errors: Vec<String>,
}

/// Faithfully executes a G-code program through BOTH GRBL 1.1 (`f32` Error 33 + `mc_arc`
/// cross/dot `atan2f` + `5e-7f` wraparound) AND Smoothieware (`f32` `atan2f` difference +
/// `<= 5e-7f` wraparound), collecting every swept 3D position and any firmware error or
/// unexpected full-circle blowup.
fn run_f32_firmware_oracle(gcode: &str, allow_intentional_full_circle: bool) -> OracleResult {
    let mut unit_scale_f32 = 1.0_f32; // G21 default
    let mut plane = ArcPlane::XY;
    let mut ijk_absolute = false; // G91.1 default
    let mut motion_mode: Option<&'static str> = None;
    let mut pos_mm = [0.0_f32; 3];
    let mut has_pos = false;

    let mut arc_blocks_checked = 0usize;
    let mut linear_blocks_checked = 0usize;
    let mut swept_points_mm = Vec::new();
    let mut errors = Vec::new();

    for (idx, raw_line) in gcode.lines().enumerate() {
        let line_no = idx + 1;
        // Strip parenthesized and semicolon comments
        let clean = strip_gcode_comments(raw_line);
        let trimmed = clean.trim();
        if trimmed.is_empty() || trimmed == "%" {
            continue;
        }

        let mut x_w: Option<f32> = None;
        let mut y_w: Option<f32> = None;
        let mut z_w: Option<f32> = None;
        let mut i_w: Option<f32> = None;
        let mut j_w: Option<f32> = None;
        let mut k_w: Option<f32> = None;
        let mut r_w: Option<f32> = None;

        for tok in trimmed.split_whitespace() {
            let mut chars = tok.chars();
            let Some(letter) = chars.next() else {
                continue;
            };
            let rest = chars.as_str();
            match letter.to_ascii_uppercase() {
                'G' => match rest {
                    "0" | "00" => motion_mode = Some("G0"),
                    "1" | "01" => motion_mode = Some("G1"),
                    "2" | "02" => motion_mode = Some("G2"),
                    "3" | "03" => motion_mode = Some("G3"),
                    "17" => plane = ArcPlane::XY,
                    "18" => plane = ArcPlane::XZ,
                    "19" => plane = ArcPlane::YZ,
                    "20" => unit_scale_f32 = MM_PER_INCH as f32,
                    "21" => unit_scale_f32 = 1.0_f32,
                    "90.1" => ijk_absolute = true,
                    "91.1" => ijk_absolute = false,
                    _ => {}
                },
                'X' => x_w = rest.parse::<f32>().ok(),
                'Y' => y_w = rest.parse::<f32>().ok(),
                'Z' => z_w = rest.parse::<f32>().ok(),
                'I' => i_w = rest.parse::<f32>().ok(),
                'J' => j_w = rest.parse::<f32>().ok(),
                'K' => k_w = rest.parse::<f32>().ok(),
                'R' => r_w = rest.parse::<f32>().ok(),
                _ => {}
            }
        }

        let has_motion_word = x_w.is_some()
            || y_w.is_some()
            || z_w.is_some()
            || i_w.is_some()
            || j_w.is_some()
            || k_w.is_some()
            || r_w.is_some();
        if !has_motion_word {
            continue;
        }

        let target_mm = [
            x_w.map_or(pos_mm[0], |v| v * unit_scale_f32),
            y_w.map_or(pos_mm[1], |v| v * unit_scale_f32),
            z_w.map_or(pos_mm[2], |v| v * unit_scale_f32),
        ];

        match motion_mode {
            Some("G0") | Some("G1") => {
                linear_blocks_checked += 1;
                if has_pos && motion_mode == Some("G1") {
                    swept_points_mm.push(DVec3::new(
                        f64::from(pos_mm[0]),
                        f64::from(pos_mm[1]),
                        f64::from(pos_mm[2]),
                    ));
                    swept_points_mm.push(DVec3::new(
                        f64::from(target_mm[0]),
                        f64::from(target_mm[1]),
                        f64::from(target_mm[2]),
                    ));
                }
                pos_mm = target_mm;
                has_pos = true;
            }
            Some("G2") | Some("G3") => {
                arc_blocks_checked += 1;
                let is_cw = motion_mode == Some("G2");
                let (ax0, ax1, ax_lin) = match plane {
                    ArcPlane::XY => (0usize, 1usize, 2usize),
                    ArcPlane::XZ => (0usize, 2usize, 1usize),
                    ArcPlane::YZ => (1usize, 2usize, 0usize),
                };
                let (u_ijk, v_ijk) = match plane {
                    ArcPlane::XY => (i_w, j_w),
                    ArcPlane::XZ => (i_w, k_w),
                    ArcPlane::YZ => (j_w, k_w),
                };

                let dx = target_mm[ax0] - pos_mm[ax0];
                let dy = target_mm[ax1] - pos_mm[ax1];
                let dz = target_mm[ax_lin] - pos_mm[ax_lin];

                let (off_u, off_v) = if let Some(r_raw) = r_w {
                    let r_mm = r_raw * unit_scale_f32;
                    let chord = dx.hypot(dy);
                    if chord <= 1e-6_f32 {
                        errors.push(format!(
                            "line {line_no}: GRBL Error 33 (zero-chord R-mode arc): {trimmed}"
                        ));
                        pos_mm = target_mm;
                        continue;
                    }
                    let h_x2_div_d = 4.0_f32 * r_mm * r_mm - dx * dx - dy * dy;
                    if h_x2_div_d < 0.0_f32 {
                        errors.push(format!(
                            "line {line_no}: GRBL Error 34 (R={r_mm:.4} < half_chord={:.4}): {trimmed}",
                            0.5 * chord
                        ));
                        pos_mm = target_mm;
                        continue;
                    }
                    let mut h_fac = -h_x2_div_d.sqrt() / chord;
                    if !is_cw {
                        h_fac = -h_fac;
                    }
                    if r_mm < 0.0_f32 {
                        h_fac = -h_fac;
                    }
                    (0.5_f32 * (dx - dy * h_fac), 0.5_f32 * (dy + dx * h_fac))
                } else {
                    if u_ijk.is_none() && v_ijk.is_none() {
                        errors.push(format!(
                            "line {line_no}: missing I/J/K center offsets on {trimmed}"
                        ));
                        pos_mm = target_mm;
                        continue;
                    }
                    if ijk_absolute {
                        let cu = u_ijk.map_or(pos_mm[ax0], |v| v * unit_scale_f32);
                        let cv = v_ijk.map_or(pos_mm[ax1], |v| v * unit_scale_f32);
                        (cu - pos_mm[ax0], cv - pos_mm[ax1])
                    } else {
                        (
                            u_ijk.unwrap_or(0.0) * unit_scale_f32,
                            v_ijk.unwrap_or(0.0) * unit_scale_f32,
                        )
                    }
                };

                // GRBL 1.1 `gcode.c` Error 33 target-radius validation
                let r_start = off_u.hypot(off_v);
                if r_start <= 1e-6_f32 {
                    errors.push(format!(
                        "line {line_no}: GRBL Error 33 (zero-radius I0 J0 arc): {trimmed}"
                    ));
                    pos_mm = target_mm;
                    continue;
                }
                let rt_u = dx - off_u;
                let rt_v = dy - off_v;
                let r_target = rt_u.hypot(rt_v);
                let delta_r = (r_start - r_target).abs();
                if delta_r > 0.005_f32 && (delta_r > 0.5_f32 || delta_r > 0.001_f32 * r_start) {
                    errors.push(format!(
                        "line {line_no}: GRBL Error 33 (delta_r={delta_r:.5} mm, r_start={r_start:.4}, r_end={r_target:.4}): {trimmed}"
                    ));
                }

                // GRBL 1.1 `mc_arc` f32 cross/dot atan2f angular travel
                let r_u = -off_u;
                let r_v = -off_v;
                let mut grbl_ang = (r_u * rt_v - r_v * rt_u).atan2(r_u * rt_u + r_v * rt_v);
                if is_cw {
                    if grbl_ang >= -FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                        grbl_ang -= std::f32::consts::TAU;
                    }
                } else if grbl_ang <= FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                    grbl_ang += std::f32::consts::TAU;
                }

                // Smoothieware `Robot::append_arc` f32 atan2f difference angular travel
                let mut smoothie_ang = rt_v.atan2(rt_u) - r_v.atan2(r_u);
                if is_cw {
                    if smoothie_ang >= -FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                        smoothie_ang -= std::f32::consts::TAU;
                    }
                    while smoothie_ang < -std::f32::consts::TAU - 1e-5_f32 {
                        smoothie_ang += std::f32::consts::TAU;
                    }
                } else {
                    if smoothie_ang <= FIRMWARE_ANGULAR_WRAP_EPS_F32 {
                        smoothie_ang += std::f32::consts::TAU;
                    }
                    while smoothie_ang > std::f32::consts::TAU + 1e-5_f32 {
                        smoothie_ang -= std::f32::consts::TAU;
                    }
                }

                if (grbl_ang - smoothie_ang).abs() > 0.05_f32 {
                    errors.push(format!(
                        "line {line_no}: GRBL ({grbl_ang:.4} rad) vs Smoothieware ({smoothie_ang:.4} rad) divergence on {trimmed}"
                    ));
                }

                if !allow_intentional_full_circle
                    && (grbl_ang.abs() >= std::f32::consts::TAU - 0.02_f32
                        || smoothie_ang.abs() >= std::f32::consts::TAU - 0.02_f32)
                {
                    errors.push(format!(
                        "line {line_no}: unexpected 360-deg crop-circle blowup (grbl={:.2}deg, smoothie={:.2}deg): {trimmed}",
                        grbl_ang.to_degrees(),
                        smoothie_ang.to_degrees()
                    ));
                }

                // Sample swept f32 arc trajectory in 16 steps for geometric fidelity assertions
                let center_u = pos_mm[ax0] + off_u;
                let center_v = pos_mm[ax1] + off_v;
                let a0 = r_v.atan2(r_u);
                for s in 0..=16 {
                    let u = s as f32 / 16.0_f32;
                    let theta = a0 + grbl_ang * u;
                    let r_u_lerp = r_start + (r_target - r_start) * u;
                    let mut p = [0.0_f32; 3];
                    p[ax0] = center_u + r_u_lerp * theta.cos();
                    p[ax1] = center_v + r_u_lerp * theta.sin();
                    p[ax_lin] = pos_mm[ax_lin] + dz * u;
                    swept_points_mm.push(DVec3::new(
                        f64::from(p[0]),
                        f64::from(p[1]),
                        f64::from(p[2]),
                    ));
                }

                pos_mm = target_mm;
                has_pos = true;
            }
            _ => {}
        }
    }

    OracleResult {
        arc_blocks_checked,
        linear_blocks_checked,
        swept_points_mm,
        errors,
    }
}

fn strip_gcode_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_paren = false;
    for ch in line.chars() {
        if ch == ';' && !in_paren {
            break;
        }
        if ch == '(' {
            in_paren = true;
            continue;
        }
        if ch == ')' {
            in_paren = false;
            continue;
        }
        if !in_paren {
            out.push(ch);
        }
    }
    out
}

fn post_single_op_with_profile(
    tp: &chip_cl::GeneratedToolpath,
    profile: &chip_post::PostProfile,
) -> String {
    let tools = default_starter_tool_library();
    let tool = &tools.tools[0];
    let input = SetupPostInput {
        project_name: "Arc Oracle Test",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(100.0, 100.0, 20.0),
        },
        clearance_z_wcs: 10.0,
        retract_z_wcs: 5.0,
        rotary: None,
        fixture_datum: None,
        operations: vec![OperationPostInput {
            op_name: "Adversarial Arcs",
            tool,
            toolpath: tp,
        }],
    };
    let files = post_process_setup(&input, profile, "oracle").unwrap();
    assert_eq!(files.len(), 1);
    files[0].content.clone()
}

/// Builds a CL toolpath directly injecting `ClEvent::ArcMove` adversarial cases (bypassing
/// `chip-cl` upstream guards so Layer 1 `chip-post` must defend against every root cause on its own!).
fn build_adversarial_raw_cl_toolpath() -> chip_cl::GeneratedToolpath {
    let mut tb = ToolpathBuilder::new("adversarial_raw");
    tb.push_event(ClEvent::OperationStart {
        op_id: "adversarial_raw".to_string(),
        op_name: "Adversarial Arcs".to_string(),
        strategy_name: "Oracle".to_string(),
        est_time_sec: 1.0,
    });
    tb.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: chip_tools::SpindleDirection::Cw,
    });

    // Helper to inject raw ClEvent::ArcMove directly without chip-cl pre-linearization
    let push_raw_arc = |tb: &mut ToolpathBuilder,
                        start: DVec3,
                        end: DVec3,
                        center: DVec3,
                        radius_mm: f64,
                        dir: ArcDir| {
        tb.linear_to(start, 600.0, MotionRole::Cut);
        tb.push_event(ClEvent::ArcMove {
            plane: ArcPlane::XY,
            dir,
            end_wcs: end,
            center_offset_ijk: center - start,
            radius_mm,
            turns: 0,
            feed_mm_min: 600.0,
            role: MotionRole::Cut,
        });
        tb.segments_wcs.push(chip_cl::ToolpathSegment3D {
            start_wcs: start,
            end_wcs: end,
            motion: SegmentMotion3D::Linear {
                feed_mm_min: 600.0,
                role: MotionRole::Cut,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        });
    };

    tb.rapid_to(DVec3::new(10.0, 10.0, 5.0));
    tb.linear_to(DVec3::new(10.0, 10.0, -1.0), 300.0, MotionRole::Plunge);

    // Case 1: Planar micro-arc collapsing to identical quantized XY in G21 3-decimal mm (0.0003 mm)
    let r1 = 5.0_f64;
    let c1 = DVec3::new(10.0 - r1, 10.0, -1.0);
    let ang1 = 0.0003 / r1;
    let end1 = DVec3::new(c1.x + r1 * ang1.cos(), c1.y + r1 * ang1.sin(), -1.0);
    push_raw_arc(
        &mut tb,
        DVec3::new(10.0, 10.0, -1.0),
        end1,
        c1,
        r1,
        ArcDir::CCW,
    );

    // Case 2: Helical ramp micro-arc collapsing in XY while dropping Z by -0.452 mm!
    // Previously emitted `G3 Z-1.452 I-3.536 J3.536` => full 360° helical crop circle!
    let s2 = DVec3::new(20.0, 15.0, -1.0);
    let c2 = DVec3::new(20.0 - 3.536, 15.0 + 3.536, -1.0);
    let r2 = (3.536_f64).hypot(3.536);
    let a2_0 = (s2.y - c2.y).atan2(s2.x - c2.x);
    let a2_1 = a2_0 + 0.0002 / r2;
    let end2 = DVec3::new(c2.x + r2 * a2_1.cos(), c2.y + r2 * a2_1.sin(), -1.452);
    push_raw_arc(&mut tb, s2, end2, c2, r2, ArcDir::CCW);

    // Case 3: Inch-quantization collapse micro-arc (0.01 mm < 0.0254 mm 3-dec inch LSB)
    let s3 = DVec3::new(25.0, 20.0, -1.0);
    let c3 = DVec3::new(25.0, 15.0, -1.0);
    let r3 = 5.0_f64;
    let a3_0 = std::f64::consts::FRAC_PI_2;
    let a3_1 = a3_0 - 0.01 / r3;
    let end3 = DVec3::new(c3.x + r3 * a3_1.cos(), c3.y + r3 * a3_1.sin(), -1.0);
    push_raw_arc(&mut tb, s3, end3, c3, r3, ArcDir::CW);

    // Case 4: Huge-radius short-chord arc hitting f32 5e-7f wraparound (R = 25,000 mm, chord = 0.01 mm)
    let r4 = 25_000.0_f64;
    let s4 = DVec3::new(30.0, 25.0, -1.0);
    let c4 = DVec3::new(30.0, 25.0 - r4, -1.0);
    let dth4 = 0.01 / r4;
    let end4 = DVec3::new(c4.x + r4 * dth4.sin(), c4.y + r4 * dth4.cos(), -1.0);
    push_raw_arc(&mut tb, s4, end4, c4, r4, ArcDir::CW);

    // Case 5: Sub-LSB tiny radius (R = 0.0002 mm) that would emit I0 J0
    let s5 = DVec3::new(35.0, 25.0, -1.0);
    let c5 = DVec3::new(35.0002, 25.0, -1.0);
    let end5 = DVec3::new(35.0002, 25.0002, -1.0);
    push_raw_arc(&mut tb, s5, end5, c5, 0.0002, ArcDir::CW);

    // Case 6: Genuine healthy 90° oblique arc (R = 8.0 mm) that MUST stay clean and accurate!
    let s6 = DVec3::new(40.123, 30.456, -1.0);
    let r6 = 8.0_f64;
    let c6 = DVec3::new(s6.x - r6 * 0.6, s6.y + r6 * 0.8, -1.0);
    let a6_0 = (s6.y - c6.y).atan2(s6.x - c6.x);
    let a6_1 = a6_0 + std::f64::consts::FRAC_PI_2;
    let end6 = DVec3::new(c6.x + r6 * a6_1.cos(), c6.y + r6 * a6_1.sin(), -1.0);
    push_raw_arc(&mut tb, s6, end6, c6, r6, ArcDir::CCW);

    tb.rapid_to(DVec3::new(end6.x, end6.y, 10.0));
    tb.push_event(ClEvent::OperationEnd);
    tb.finish()
}

#[test]
fn post_guards_eliminate_all_crop_circles_and_error33_across_dialects_and_units() {
    let tp = build_adversarial_raw_cl_toolpath();

    for dialect in ["carvera", "grbl", "grblhal_atc", "linuxcnc"] {
        for units in [PostUnits::Mm, PostUnits::Inch] {
            let mut profile = resolve_post_profile(dialect, None).unwrap();
            profile.units = units;
            let gcode = post_single_op_with_profile(&tp, &profile);

            let oracle = run_f32_firmware_oracle(&gcode, false);
            assert!(
                oracle.errors.is_empty(),
                "firmware oracle failed for {dialect} ({units:?}):\n{:#?}\n--- G-code ---\n{gcode}",
                oracle.errors
            );
            assert!(
                oracle.linear_blocks_checked > 0,
                "expected linearized G1 blocks for adversarial micro-arcs"
            );

            // Every single swept point must stay strictly inside [0..60] x [0..50] — a crop circle
            // on the R=25,000 mm arc would swing to Y = -50,000 mm, and on the R=5 mm helical ramp
            // would swing outside the local 5 mm pocket!
            for pt in &oracle.swept_points_mm {
                assert!(
                    pt.x >= 5.0 && pt.x <= 55.0 && pt.y >= 5.0 && pt.y <= 50.0,
                    "runaway crop-circle excursion at {pt:?} for {dialect} ({units:?}):\n{gcode}"
                );
            }
        }
    }
}

#[test]
fn dialect_headers_emit_g91_1_only_on_supporting_controllers() {
    let mut tb = ToolpathBuilder::new("hdr");
    tb.rapid_to(DVec3::new(10.0, 0.0, 5.0));
    tb.linear_to(DVec3::new(10.0, 0.0, -1.0), 300.0, MotionRole::Plunge);
    tb.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(0.0, 10.0, -1.0),
        center_xy: DVec2::ZERO,
        radius_mm: 10.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 600.0,
        role: MotionRole::Cut,
    });
    let tp = tb.finish();

    for supporting in ["linuxcnc", "linuxcnc_4axis", "grblhal_atc", "grblhal_4axis"] {
        let prof = resolve_post_profile(supporting, None).unwrap();
        assert!(
            prof.emit_arc_ijk_mode_code,
            "{supporting} must set emit_arc_ijk_mode_code = true"
        );
        let gcode = post_single_op_with_profile(&tp, &prof);
        assert!(
            gcode
                .lines()
                .any(|l| l.split_whitespace().any(|w| w == "G91.1")),
            "{supporting} header must emit G91.1:\n{gcode}"
        );
        // Switching to AbsoluteIjk must emit G90.1 instead of G91.1
        let mut abs_prof = prof.clone();
        abs_prof.arc_center_mode = ArcCenterMode::AbsoluteIjk;
        let abs_gcode = post_single_op_with_profile(&tp, &abs_prof);
        assert!(
            abs_gcode
                .lines()
                .any(|l| l.split_whitespace().any(|w| w == "G90.1")),
            "{supporting} AbsoluteIjk header must emit G90.1:\n{abs_gcode}"
        );
        let oracle = run_f32_firmware_oracle(&abs_gcode, false);
        assert!(oracle.errors.is_empty(), "{:?}", oracle.errors);
    }

    for non_supporting in ["grbl", "grbl_rotary_wrap", "carvera", "carvera_4axis"] {
        let prof = resolve_post_profile(non_supporting, None).unwrap();
        assert!(
            !prof.emit_arc_ijk_mode_code,
            "{non_supporting} must keep emit_arc_ijk_mode_code = false"
        );
        let gcode = post_single_op_with_profile(&tp, &prof);
        assert!(
            !gcode.contains("G91.1") && !gcode.contains("G90.1"),
            "{non_supporting} must omit G91.1/G90.1:\n{gcode}"
        );
    }
}

#[test]
fn r_mode_caps_sweep_at_175_deg_g19_uses_yz_words_and_allow_arcs_false_linearizes() {
    // 1. 270° CCW arc in R-mode must split into >= 2 sub-arcs each <= 175° and pass f32 oracle
    let mut tb = ToolpathBuilder::new("r_mode_270");
    tb.rapid_to(DVec3::new(10.0, 0.0, 5.0));
    tb.linear_to(DVec3::new(10.0, 0.0, -1.0), 300.0, MotionRole::Plunge);
    tb.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(0.0, -10.0, -1.0),
        center_xy: DVec2::ZERO,
        radius_mm: 10.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 600.0,
        role: MotionRole::Cut,
    });
    let tp_270 = tb.finish();

    let mut r_prof = resolve_post_profile("linuxcnc", None).unwrap();
    r_prof.arc_center_mode = ArcCenterMode::Radius;
    r_prof.max_arc_sweep_deg = 360.0; // must still be clamped to 175° in Radius mode!
    let r_gcode = post_single_op_with_profile(&tp_270, &r_prof);
    assert!(
        !r_gcode.contains("G91.1") && !r_gcode.contains("G90.1"),
        "R-mode must not emit IJK mode codes:\n{r_gcode}"
    );
    let r_oracle = run_f32_firmware_oracle(&r_gcode, false);
    assert!(r_oracle.errors.is_empty(), "{:?}", r_oracle.errors);
    assert!(
        r_oracle.arc_blocks_checked >= 2,
        "270° R-mode arc must split into >= 2 sub-arcs (<= 175° each), got {}",
        r_oracle.arc_blocks_checked
    );

    // 2. `allow_arcs = false` must emit zero G2/G3 blocks
    let mut no_arc_prof = resolve_post_profile("grbl", None).unwrap();
    no_arc_prof.allow_arcs = false;
    let linear_gcode = post_single_op_with_profile(&tp_270, &no_arc_prof);
    let lin_oracle = run_f32_firmware_oracle(&linear_gcode, false);
    assert!(lin_oracle.errors.is_empty(), "{:?}", lin_oracle.errors);
    assert_eq!(lin_oracle.arc_blocks_checked, 0);
    assert!(lin_oracle.linear_blocks_checked >= 4);

    // 3. G19 YZ plane arc must emit G19 with J/K and pass firmware oracle without bogus X words
    let mut tb_yz = ToolpathBuilder::new("g19_yz");
    tb_yz.rapid_to(DVec3::new(5.0, 10.0, 0.0));
    tb_yz.arc_vertical_plane_to(VerticalArcMove {
        plane: ArcPlane::YZ,
        end_wcs: DVec3::new(5.0, 0.0, 10.0),
        center_wcs: DVec3::new(5.0, 0.0, 0.0),
        radius_mm: 10.0,
        signed_sweep_rad: std::f64::consts::FRAC_PI_2,
        feed_mm_min: 500.0,
        role: MotionRole::LeadOut,
    });
    let tp_yz = tb_yz.finish();
    let yz_prof = resolve_post_profile("linuxcnc", None).unwrap();
    let yz_gcode = post_single_op_with_profile(&tp_yz, &yz_prof);
    assert!(
        yz_gcode.contains("G19"),
        "expected G19 plane switch:\n{yz_gcode}"
    );
    let yz_oracle = run_f32_firmware_oracle(&yz_gcode, false);
    assert!(yz_oracle.errors.is_empty(), "{:?}", yz_oracle.errors);
    assert_eq!(yz_oracle.arc_blocks_checked, 1);
}
