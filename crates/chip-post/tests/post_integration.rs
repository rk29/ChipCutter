#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cl::{
    ClEvent, CutterCompMode, DrillCycleKind, DrillCycleSpec, GeneratedToolpath, MotionRole,
    RotaryUnwindMode, ToolpathBuilder, WorkOffsetSlot, XyArcMove,
};
use chip_math::{DVec2, DVec3};
use chip_post::*;
use chip_tools::{CoolantMode, SpindleDirection, default_starter_tool_library};

fn build_synthetic_multi_tool_job() -> (
    chip_tools::ToolLibrary,
    String,
    GeneratedToolpath,
    String,
    GeneratedToolpath,
    String,
    GeneratedToolpath,
) {
    let lib = default_starter_tool_library();
    let t_face = &lib.tools[6]; // T7
    let t_flat = &lib.tools[0]; // T1
    let t_drill = &lib.tools[5]; // T6

    // Op 1: Facing with T7 (includes nested parens in comment to test sanitization + <=80 char clamp!)
    let op1_name = "Face Top (Rough & Finish Decking Pass With Extra Long Descriptive Title For 80-Char GRBL Limit Check)".to_string();
    let mut b1 = ToolpathBuilder::new("op_1");
    b1.push_event(ClEvent::OperationStart {
        op_id: "op_1".to_string(),
        op_name: op1_name.clone(),
        strategy_name: "Facing".to_string(),
        est_time_sec: 12.0,
    });
    b1.push_event(ClEvent::ToolChange {
        tool_number: t_face.tool_number,
        length_offset: t_face.length_offset_number,
        diameter_offset: t_face.diameter_offset_number,
        tool_desc: t_face.name.clone(),
        is_first_tool: true,
    });
    b1.push_event(ClEvent::SpindleStart {
        rpm: 4_500.0,
        direction: SpindleDirection::Cw,
    });
    b1.push_event(ClEvent::Coolant {
        mode: CoolantMode::AirBlast,
    });
    b1.rapid_to(DVec3::new(-20.0, 10.0, 25.0));
    b1.rapid_to(DVec3::new(-20.0, 10.0, 2.0));
    b1.linear_to(DVec3::new(-20.0, 10.0, 0.0), 400.0, MotionRole::Plunge);
    b1.linear_to(DVec3::new(120.0, 10.0, 0.0), 1_500.0, MotionRole::Cut);
    b1.rapid_to(DVec3::new(120.0, 10.0, 25.0));
    b1.push_event(ClEvent::OperationEnd);
    let tp1 = b1.finish();

    // Op 2: Helical 360° Bore + Wear Comp with T1
    let op2_name = "Ø18mm Helical Bore".to_string();
    let mut b2 = ToolpathBuilder::new("op_2");
    b2.push_event(ClEvent::OperationStart {
        op_id: "op_2".to_string(),
        op_name: op2_name.clone(),
        strategy_name: "Helical Bore".to_string(),
        est_time_sec: 28.0,
    });
    b2.push_event(ClEvent::ToolChange {
        tool_number: t_flat.tool_number,
        length_offset: t_flat.length_offset_number,
        diameter_offset: t_flat.diameter_offset_number,
        tool_desc: t_flat.name.clone(),
        is_first_tool: false,
    });
    b2.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: SpindleDirection::Cw,
    });
    b2.rapid_to(DVec3::new(56.0, 40.0, 25.0));
    b2.rapid_to(DVec3::new(56.0, 40.0, 2.0));
    b2.linear_to(DVec3::new(56.0, 40.0, 0.0), 500.0, MotionRole::Plunge);
    b2.push_event(ClEvent::CutterComp {
        mode: CutterCompMode::WearLeft,
    });
    // Full 2-turn (720°) helical CCW bore from Z=0 down to Z=-10 around center (50, 40), R = 6.0!
    b2.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(56.0, 40.0, -10.0),
        center_xy: DVec2::new(50.0, 40.0),
        radius_mm: 6.0,
        ccw: true,
        turns: 1, // 1 extra turn beyond base 360° => 720° total!
        feed_mm_min: 800.0,
        role: MotionRole::Ramp,
    });
    b2.push_event(ClEvent::CutterComp {
        mode: CutterCompMode::Off,
    });
    b2.rapid_to(DVec3::new(50.0, 40.0, 25.0));
    b2.push_event(ClEvent::OperationEnd);
    let tp2 = b2.finish();

    // Op 3: Deep Peck Drill Cycle with T6
    let op3_name = "4x Peck Holes".to_string();
    let mut b3 = ToolpathBuilder::new("op_3");
    b3.push_event(ClEvent::OperationStart {
        op_id: "op_3".to_string(),
        op_name: op3_name.clone(),
        strategy_name: "Deep Peck Drill".to_string(),
        est_time_sec: 18.0,
    });
    b3.push_event(ClEvent::ToolChange {
        tool_number: t_drill.tool_number,
        length_offset: t_drill.length_offset_number,
        diameter_offset: t_drill.diameter_offset_number,
        tool_desc: t_drill.name.clone(),
        is_first_tool: false,
    });
    b3.push_event(ClEvent::SpindleStart {
        rpm: 4_800.0,
        direction: SpindleDirection::Cw,
    });
    b3.push_event(ClEvent::Coolant {
        mode: CoolantMode::Flood,
    });
    b3.emit_drill_cycle(DrillCycleSpec {
        kind: DrillCycleKind::DeepPeck,
        bottom_wcs: DVec3::new(20.0, 20.0, -16.0),
        r_plane_z_wcs: 2.0,
        clear_z_wcs: 15.0,
        peck_q_mm: 4.0,
        decreasing_factor: None,
        min_peck_mm: 1.5,
        chip_break_retract_mm: 0.5,
        dwell_sec: 0.0,
        feed_mm_min: 320.0,
    });
    b3.push_event(ClEvent::OperationEnd);
    let tp3 = b3.finish();

    (lib, op1_name, tp1, op2_name, tp2, op3_name, tp3)
}

#[test]
fn grbl_post_enforces_80_chars_sanitizes_parens_omits_unsupported_codes_and_splits_helix() {
    let (lib, op1, tp1, op2, tp2, op3, tp3) = build_synthetic_multi_tool_job();
    let grbl = resolve_post_profile("grbl", None).unwrap();

    let input = SetupPostInput {
        project_name: "motor_mount.chip.toml",
        setup_name: "Setup 1 - Top Op",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(104.0, 84.0, 15.0),
        },
        rotary: None,
        clearance_z_wcs: 25.0,
        retract_z_wcs: 15.0,
        operations: vec![
            OperationPostInput {
                op_name: &op1,
                tool: &lib.tools[6],
                toolpath: &tp1,
            },
            OperationPostInput {
                op_name: &op2,
                tool: &lib.tools[0],
                toolpath: &tp2,
            },
            OperationPostInput {
                op_name: &op3,
                tool: &lib.tools[5],
                toolpath: &tp3,
            },
        ],
    };

    let files = post_process_setup(&input, &grbl, "motor_mount").unwrap();
    assert_eq!(files.len(), 3);

    for f in &files {
        assert!(
            f.max_line_chars <= 80,
            "GRBL file '{}' exceeded 80 chars ({}):\n{}",
            f.filename,
            f.max_line_chars,
            f.content
        );
        for line in f.content.lines() {
            assert!(line.len() <= 80, "line > 80 chars: {line}");
            if line.starts_with('(') {
                let inner = &line[1..line.len() - 1];
                assert!(
                    !inner.contains('(') && !inner.contains(')'),
                    "nested parens in comment: {line}"
                );
            }
        }
        // GRBL must never emit unsupported G40-G49/canned-cycle/M6 codes
        for forbidden in [
            "G40", "G41", "G42", "G43", "G49", "G81", "G82", "G83", "G73", "M6",
        ] {
            let has_code = f
                .content
                .lines()
                .filter(|l| !l.starts_with('(') && !l.starts_with(';'))
                .any(|l| l.split_whitespace().any(|w| w == forbidden));
            assert!(
                !has_code,
                "forbidden code '{forbidden}' found in GRBL output:\n{}",
                f.content
            );
        }
    }

    // 720° helical CCW bore with `max_arc_sweep_deg = 90.0` splits into 8 quadrant G3 arcs
    let g3_lines: Vec<&str> = files[1]
        .content
        .lines()
        .filter(|l| !l.starts_with('(') && l.contains('I') && l.contains('J'))
        .collect();
    assert_eq!(
        g3_lines.len(),
        8,
        "720° helix must split into 8 x 90° quadrant arcs in GRBL, got {}:\n{}",
        g3_lines.len(),
        files[1].content
    );
    assert!(
        g3_lines[0].contains("G3")
            && g3_lines[0].contains("X50")
            && g3_lines[0].contains("Y46")
            && g3_lines[0].contains("Z-1.25")
            && g3_lines[0].contains("I-6")
            && g3_lines[0].contains("J0")
    );
}

#[test]
fn linuxcnc_emits_g59_1_g64_g43_g41_m2_footer_and_exact_inch_ipm_scaling() {
    let (lib, op1, tp1, op2, tp2, op3, tp3) = build_synthetic_multi_tool_job();

    let mut input = SetupPostInput {
        project_name: "motor_mount.chip.toml",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G59_1,
        wcs_origin_description: "Model Top Center".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(50.8, 25.4, 25.4),
        },
        rotary: None,
        clearance_z_wcs: 25.4,
        retract_z_wcs: 12.7,
        operations: vec![
            OperationPostInput {
                op_name: &op1,
                tool: &lib.tools[6],
                toolpath: &tp1,
            },
            OperationPostInput {
                op_name: &op2,
                tool: &lib.tools[0],
                toolpath: &tp2,
            },
            OperationPostInput {
                op_name: &op3,
                tool: &lib.tools[5],
                toolpath: &tp3,
            },
        ],
    };

    // 1. LinuxCNC RS274NGC (metric G21)
    let linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();
    let lc_files = post_process_setup(&input, &linuxcnc, "motor_mount").unwrap();
    assert_eq!(lc_files.len(), 1);
    assert_eq!(lc_files[0].filename, "motor_mount.ngc");
    let ngc = &lc_files[0].content;
    assert!(ngc.contains("G17 G21 G40 G49 G59.1 G80 G90 G94 G64 P0.0250"));
    assert!(ngc.contains("T1 M6\nG43 H1"));
    assert!(ngc.contains("G41 D1"));
    assert!(ngc.ends_with("M2\n%\n"));

    // 2. LinuxCNC in G20 Inch mode (`1500 mm/min -> 59.1 ipm`, `G64 P0.0010`)
    let mut lc_inch = linuxcnc;
    lc_inch.units = PostUnits::Inch;
    input.wcs_slot = WorkOffsetSlot::G54;
    let inch_files = post_process_setup(&input, &lc_inch, "imperial_mount").unwrap();
    let inch_ngc = &inch_files[0].content;
    assert!(inch_ngc.contains("G17 G20 G40 G49 G54 G80 G90 G94 G64 P0.0010"));
    assert!(inch_ngc.contains("Stock:        X=2.0000  Y=1.0000  Z=1.0000 in"));
    assert!(inch_ngc.contains("F59.1")); // 1500 / 25.4 = 59.055 ipm
}

#[test]
fn four_axis_posts_emit_indexed_a_rapid_and_exact_analytical_swapped_axis_wrap() {
    let lib = default_starter_tool_library();
    let t1 = &lib.tools[0];
    let op_name = "Rotary Spiral Test";

    let mut b = ToolpathBuilder::new("op_rot_1");
    b.push_event(ClEvent::OperationStart {
        op_id: "op_rot_1".to_string(),
        op_name: op_name.to_string(),
        strategy_name: "Rotary Test".to_string(),
        est_time_sec: 10.0,
    });
    b.push_event(ClEvent::ToolChange {
        tool_number: t1.tool_number,
        length_offset: t1.length_offset_number,
        diameter_offset: t1.diameter_offset_number,
        tool_desc: t1.name.clone(),
        is_first_tool: true,
    });
    b.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(-30.0, 0.0, 32.0));
    b.rotary_index_to(90.0, true, None);
    b.linear_to(DVec3::new(-30.0, 0.0, 20.0), 300.0, MotionRole::Plunge);
    b.rotary_linear_to(
        DVec3::new(30.0, 0.0, 20.0),
        450.0,
        600.0,
        20.0,
        MotionRole::Cut,
    );
    b.linear_to(DVec3::new(30.0, 0.0, 32.0), 1_200.0, MotionRole::LeadOut);
    b.push_event(ClEvent::OperationEnd);
    let tp = b.finish();

    let input = SetupPostInput {
        project_name: "rotary_shaft.chip.toml",
        setup_name: "Setup 1 - A-Axis",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Center".to_string(),
        stock: PostStockSummary::Cylinder {
            axis_label: 'X',
            diameter_mm: 44.0,
            length_mm: 80.0,
        },
        rotary: Some(PostRotarySetup {
            axis_letter: 'A',
            axis_label: "X Axis (A-Axis)",
            mode_label: "Simultaneous 4-Axis (X+Y+Z+R)",
            stock_outer_radius_mm: 22.0,
            clearance_radius_mm: 32.0,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }),
        clearance_z_wcs: 35.0,
        retract_z_wcs: 32.0,
        operations: vec![OperationPostInput {
            op_name,
            tool: t1,
            toolpath: &tp,
        }],
    };

    // 1. LinuxCNC 4-Axis indexed rapid emits `A90.000`
    let lc4 = resolve_post_profile("linuxcnc_4axis", None).unwrap();
    let ngc = &post_process_setup(&input, &lc4, "rotary_shaft").unwrap()[0].content;
    assert!(ngc.contains("A90.000"), "missing A90 index:\n{ngc}");

    // 2. GRBL 3-Axis Swapped-Axis Rotary Wrap: 450 deg @ R=20mm -> Y = 2.5*pi*20 = 157.080 mm, zero A words
    let wrap = resolve_post_profile("grbl_rotary_wrap", None).unwrap();
    let wrap_out = post_process_setup(&input, &wrap, "rotary_shaft").unwrap();
    assert!(wrap_out[0].max_line_chars <= 80);
    let nc = &wrap_out[0].content;
    assert!(
        !nc.lines()
            .filter(|l| !l.starts_with('('))
            .any(|l| l.contains('A')),
        "swapped-axis wrap must never emit A word:\n{nc}"
    );
    assert!(
        nc.contains("Y157.08"),
        "450 deg at R=20mm must map to Y157.080 mm:\n{nc}"
    );
}

#[test]
fn builtin_post_profiles_resolve_without_repo_posts_directory() {
    let empty_dir = std::env::temp_dir().join(format!(
        "chipcutter_empty_posts_test_{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&empty_dir);
    let profiles = load_available_post_profiles(Some(&empty_dir));
    let _ = std::fs::remove_dir_all(&empty_dir);

    let ids: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
    for required in [
        "grbl",
        "grblhal_atc",
        "linuxcnc",
        "linuxcnc_4axis",
        "grblhal_4axis",
        "grbl_rotary_wrap",
    ] {
        assert!(
            ids.contains(&required),
            "missing built-in post profile '{required}' in {ids:?}"
        );
        assert!(
            resolve_post_profile(required, None).is_ok(),
            "resolve_post_profile failed for built-in '{required}'"
        );
    }
}

#[test]
fn quadrant_arc_with_one_ulp_overshoot_does_not_spuriously_split() {
    let lib = default_starter_tool_library();
    let t1 = &lib.tools[0];
    let op_name = "Arc Boundary Test";
    let grbl = resolve_post_profile("grbl", None).unwrap();

    let count_arc_lines = |angle_deg: f64| -> usize {
        let r = 10.0_f64;
        let theta = angle_deg.to_radians();
        let start = DVec3::new(r, 0.0, -2.0);
        let end = DVec3::new(r * theta.cos(), r * theta.sin(), -2.0);
        let mut b = ToolpathBuilder::new("op_arc");
        b.push_event(ClEvent::OperationStart {
            op_id: "op_arc".to_string(),
            op_name: op_name.to_string(),
            strategy_name: "2D Contour".to_string(),
            est_time_sec: 1.0,
        });
        b.push_event(ClEvent::ToolChange {
            tool_number: t1.tool_number,
            length_offset: t1.length_offset_number,
            diameter_offset: t1.diameter_offset_number,
            tool_desc: t1.name.clone(),
            is_first_tool: true,
        });
        b.push_event(ClEvent::SpindleStart {
            rpm: 12_000.0,
            direction: SpindleDirection::Cw,
        });
        b.rapid_to(DVec3::new(r, 0.0, 5.0));
        b.rapid_to(DVec3::new(r, 0.0, 2.0));
        b.linear_to(start, 300.0, MotionRole::Plunge);
        b.arc_xy_to(XyArcMove {
            end_wcs: end,
            center_xy: DVec2::ZERO,
            radius_mm: r,
            ccw: true,
            turns: 0,
            feed_mm_min: 1000.0,
            role: MotionRole::Cut,
        });
        b.rapid_to(DVec3::new(end.x, end.y, 5.0));
        b.push_event(ClEvent::OperationEnd);
        let tp = b.finish();

        let input = SetupPostInput {
            project_name: "arc_boundary.chip.toml",
            setup_name: "Setup 1",
            wcs_slot: WorkOffsetSlot::G54,
            wcs_origin_description: "Stock Top Center".to_string(),
            stock: PostStockSummary::Box {
                size_mm: DVec3::new(40.0, 40.0, 10.0),
            },
            rotary: None,
            clearance_z_wcs: 10.0,
            retract_z_wcs: 5.0,
            operations: vec![OperationPostInput {
                op_name,
                tool: t1,
                toolpath: &tp,
            }],
        };
        let files = post_process_setup(&input, &grbl, "arc_boundary").unwrap();
        files[0]
            .content
            .lines()
            .filter(|l| !l.starts_with('(') && l.contains('I') && l.contains('J'))
            .count()
    };

    assert_eq!(count_arc_lines(90.0), 1, "exact 90° arc must stay 1 block");
    assert_eq!(
        count_arc_lines(90.0 + 1e-11),
        1,
        "1-ULP overshoot past 90° must not split into two 45° halves"
    );
    assert_eq!(
        count_arc_lines(90.05),
        2,
        "genuinely >90° arc must split into 2 blocks for GRBL"
    );
}

#[test]
fn milestone_32_security_sanitizes_extensions_protects_builtins_and_blocks_gcode_injection() {
    // 1. Path traversal in PostProfile::extension is stripped to safe alphanumerics
    assert_eq!(sanitize_file_extension("../../evil.sh"), "evilsh");
    assert_eq!(sanitize_file_extension("/etc/passwd"), "etcpasswd");
    assert_eq!(sanitize_file_extension("..."), "nc");
    assert_eq!(sanitize_file_extension(".ngc"), "ngc");
    assert!(validate_safe_output_filename("job_01.nc").is_ok());
    assert!(validate_safe_output_filename("../escape.nc").is_err());
    assert!(validate_safe_output_filename("sub/file.nc").is_err());
    assert!(validate_safe_output_filename("sub\\file.nc").is_err());
    assert!(validate_safe_output_filename("..").is_err());

    // 2. Untrusted project/bundle directory cannot shadow built-in post IDs
    let tmp_dir = std::env::temp_dir().join(format!("chip_post_m32_shadow_{}", std::process::id()));
    let posts_dir = tmp_dir.join("posts");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&posts_dir).unwrap();
    let mut fake_grbl = resolve_post_profile("grbl", None).unwrap();
    fake_grbl.program_header = vec!["G0 Z-999".to_string()];
    std::fs::write(
        posts_dir.join("grbl.post.toml"),
        fake_grbl.to_toml_string().unwrap(),
    )
    .unwrap();

    let resolved_grbl = resolve_post_profile("grbl", Some(&tmp_dir)).unwrap();
    assert!(resolved_grbl.is_builtin);
    assert_eq!(resolved_grbl.source, PostProfileSource::BuiltIn);
    assert!(
        !resolved_grbl
            .program_header
            .iter()
            .any(|l| l.contains("-999")),
        "untrusted project posts/grbl.post.toml must never shadow built-in grbl"
    );

    // 3. ID-only resolve_post_profile refuses arbitrary filesystem paths
    let custom_file = posts_dir.join("grbl.post.toml");
    assert!(
        resolve_post_profile(&custom_file.display().to_string(), Some(&tmp_dir)).is_err(),
        "untrusted project ID lookup must not read arbitrary file paths"
    );
    // Explicit CLI override still allows operator-chosen file path
    let cli_prof =
        resolve_post_profile_cli_override(&custom_file.display().to_string(), None).unwrap();
    assert_eq!(cli_prof.source, PostProfileSource::ExplicitFile);
    let _ = std::fs::remove_dir_all(&tmp_dir);

    // 4. Operation/tool names with newlines and closing parens cannot inject raw G-code
    let lib = default_starter_tool_library();
    let mut t1 = lib.tools[0].clone();
    t1.name = "Flat)\nG0 Z-50\n(Endmill".to_string();
    let op_name = "Pocket)\nM3 S99999\n(Pass";
    let mut b = ToolpathBuilder::new("op_inj");
    b.push_event(ClEvent::OperationStart {
        op_id: "op_inj".to_string(),
        op_name: op_name.to_string(),
        strategy_name: "Pocket)\nG0 X-999".to_string(),
        est_time_sec: 1.0,
    });
    b.push_event(ClEvent::ToolChange {
        tool_number: t1.tool_number,
        length_offset: t1.length_offset_number,
        diameter_offset: t1.diameter_offset_number,
        tool_desc: t1.name.clone(),
        is_first_tool: true,
    });
    b.rapid_to(DVec3::new(0.0, 0.0, 5.0));
    b.push_event(ClEvent::OperationEnd);
    let tp = b.finish();

    let mut custom_post = resolve_post_profile("linuxcnc", None).unwrap();
    custom_post.extension = "../../evil.sh".to_string();
    custom_post.operation_header = vec!["M0 ({op_name} - {strategy_name})".to_string()];
    custom_post.tool_change_block = vec!["T{tool_number} M6 ({tool_desc})".to_string()];

    let input = SetupPostInput {
        project_name: "inj_test",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Top".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(50.0, 50.0, 10.0),
        },
        rotary: None,
        clearance_z_wcs: 10.0,
        retract_z_wcs: 5.0,
        operations: vec![OperationPostInput {
            op_name,
            tool: &t1,
            toolpath: &tp,
        }],
    };
    let files = post_process_setup(&input, &custom_post, "inj_job").unwrap();
    assert_eq!(files[0].filename, "inj_job.evilsh");
    assert!(validate_safe_output_filename(&files[0].filename).is_ok());
    for line in files[0].content.lines() {
        assert!(
            !line.trim_start().starts_with("G0 Z-50")
                && !line.trim_start().starts_with("M3 S99999")
                && !line.trim_start().starts_with("G0 X-999"),
            "injected G-code block detected: {line}"
        );
    }

    // 5. Non-finite coordinates fail closed instead of emitting NaN/inf
    let mut b_nan = ToolpathBuilder::new("op_nan");
    b_nan.push_event(ClEvent::RapidMove {
        end_wcs: DVec3::new(f64::NAN, 0.0, 5.0),
    });
    let tp_nan = b_nan.finish();
    let nan_input = SetupPostInput {
        operations: vec![OperationPostInput {
            op_name,
            tool: &t1,
            toolpath: &tp_nan,
        }],
        ..input
    };
    let err = post_process_setup(&nan_input, &custom_post, "nan_job").unwrap_err();
    assert!(
        matches!(err, PostError::NonFiniteValue { .. }),
        "expected NonFiniteValue error, got {err:?}"
    );
}

#[test]
fn milestone_45_thread_mill_helical_arcs_emit_cleanly_for_grbl_grblhal_atc_and_linuxcnc() {
    let lib = default_starter_tool_library();
    let tm_475 = &lib.tools[8]; // T9: Ø4.75mm single-point 60° thread mill
    let cx = 30.0_f64;
    let cy = 40.0_f64;
    let pitch = 1.25_f64;

    // Op 1: Internal M8 x 1.25 RH Climb -> Bottom-Up CCW (`G3`, `+Z` by `pitch` per 360°)
    let op_int_name = "M8x1.25 Internal Thread";
    let r_int = 0.5 * (8.0 - 4.75); // 1.625 mm
    let mut b_int = ToolpathBuilder::new("op_tm_int");
    b_int.push_event(ClEvent::OperationStart {
        op_id: "op_tm_int".to_string(),
        op_name: op_int_name.to_string(),
        strategy_name: "Thread Mill".to_string(),
        est_time_sec: 15.0,
    });
    b_int.push_event(ClEvent::ToolChange {
        tool_number: tm_475.tool_number,
        length_offset: tm_475.length_offset_number,
        diameter_offset: tm_475.diameter_offset_number,
        tool_desc: tm_475.name.clone(),
        is_first_tool: true,
    });
    b_int.push_event(ClEvent::SpindleStart {
        rpm: 12_062.0,
        direction: SpindleDirection::Cw,
    });
    b_int.rapid_to(DVec3::new(cx, cy, 15.0));
    b_int.rapid_to(DVec3::new(cx, cy, 5.0));
    b_int.linear_to(DVec3::new(cx, cy, -6.0), 240.0, MotionRole::Plunge);
    // 180° helical lead-in arc (+pitch/2) from centerline to `(cx + r_int, cy)`
    b_int.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(cx + r_int, cy, -6.0 + 0.5 * pitch),
        center_xy: DVec2::new(cx + 0.5 * r_int, cy),
        radius_mm: 0.5 * r_int,
        ccw: true,
        turns: 0,
        feed_mm_min: 235.0,
        role: MotionRole::LeadIn,
    });
    // 4 full 360° CCW bottom-up helical revolutions (`+Z` by `pitch` per rev)
    let mut z = -6.0 + 0.5 * pitch;
    for _ in 0..4 {
        for (ex, ey, dz) in [
            (cx, cy + r_int, 0.25 * pitch),
            (cx - r_int, cy, 0.25 * pitch),
            (cx, cy - r_int, 0.25 * pitch),
            (cx + r_int, cy, 0.25 * pitch),
        ] {
            z += dz;
            b_int.arc_xy_to(XyArcMove {
                end_wcs: DVec3::new(ex, ey, z),
                center_xy: DVec2::new(cx, cy),
                radius_mm: r_int,
                ccw: true,
                turns: 0,
                feed_mm_min: 294.0,
                role: MotionRole::FinishCut,
            });
        }
    }
    // 180° helical arc-out back to centerline `(cx, cy)`
    b_int.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(cx, cy, z + 0.5 * pitch),
        center_xy: DVec2::new(cx + 0.5 * r_int, cy),
        radius_mm: 0.5 * r_int,
        ccw: true,
        turns: 0,
        feed_mm_min: 235.0,
        role: MotionRole::LeadOut,
    });
    b_int.rapid_to(DVec3::new(cx, cy, 15.0));
    b_int.push_event(ClEvent::OperationEnd);
    let tp_int = b_int.finish();

    // Op 2: External M8 x 1.25 RH Climb -> Top-Down CW (`G2`, `-Z` by `pitch` per 360°)
    let op_ext_name = "M8x1.25 External Thread";
    let r_ext = 0.5 * (6.466 + 4.75); // 5.608 mm
    let mut b_ext = ToolpathBuilder::new("op_tm_ext");
    b_ext.push_event(ClEvent::OperationStart {
        op_id: "op_tm_ext".to_string(),
        op_name: op_ext_name.to_string(),
        strategy_name: "Thread Mill".to_string(),
        est_time_sec: 15.0,
    });
    b_ext.push_event(ClEvent::ToolChange {
        tool_number: tm_475.tool_number,
        length_offset: tm_475.length_offset_number,
        diameter_offset: tm_475.diameter_offset_number,
        tool_desc: tm_475.name.clone(),
        is_first_tool: false,
    });
    b_ext.push_event(ClEvent::SpindleStart {
        rpm: 12_062.0,
        direction: SpindleDirection::Cw,
    });
    b_ext.rapid_to(DVec3::new(cx + r_ext, cy, 15.0));
    b_ext.linear_to(DVec3::new(cx + r_ext, cy, 0.0), 240.0, MotionRole::Plunge);
    // 4 full 360° CW top-down helical revolutions (`-Z` by `pitch` per rev)
    let mut z_ext = 0.0;
    for _ in 0..4 {
        for (ex, ey, dz) in [
            (cx, cy - r_ext, -0.25 * pitch),
            (cx - r_ext, cy, -0.25 * pitch),
            (cx, cy + r_ext, -0.25 * pitch),
            (cx + r_ext, cy, -0.25 * pitch),
        ] {
            z_ext += dz;
            b_ext.arc_xy_to(XyArcMove {
                end_wcs: DVec3::new(ex, ey, z_ext),
                center_xy: DVec2::new(cx, cy),
                radius_mm: r_ext,
                ccw: false,
                turns: 0,
                feed_mm_min: 1_255.0,
                role: MotionRole::FinishCut,
            });
        }
    }
    b_ext.rapid_to(DVec3::new(cx + r_ext + 2.0, cy, 15.0));
    b_ext.push_event(ClEvent::OperationEnd);
    let tp_ext = b_ext.finish();

    let input = SetupPostInput {
        project_name: "thread_mill_job.chip.toml",
        setup_name: "Setup 1 - Threads",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(100.0, 100.0, 20.0),
        },
        rotary: None,
        clearance_z_wcs: 15.0,
        retract_z_wcs: 5.0,
        operations: vec![
            OperationPostInput {
                op_name: op_int_name,
                tool: tm_475,
                toolpath: &tp_int,
            },
            OperationPostInput {
                op_name: op_ext_name,
                tool: tm_475,
                toolpath: &tp_ext,
            },
        ],
    };

    // 1. GRBL & grblHAL ATC: quadrant-split helical G2/G3 arcs with simultaneous Z, strictly <= 80 chars/line
    for post_id in ["grbl", "grblhal_atc"] {
        let profile = resolve_post_profile(post_id, None).unwrap();
        let files = post_process_setup(&input, &profile, "thread_mill_job").unwrap();
        assert_eq!(files.len(), 1);
        let nc = &files[0].content;
        assert!(
            files[0].max_line_chars <= 80,
            "{post_id} exceeded 80 chars: {}",
            files[0].max_line_chars
        );
        for line in nc.lines() {
            assert!(line.len() <= 80, "{post_id} line > 80 chars: {line}");
        }
        let helical_arcs: Vec<&str> = nc
            .lines()
            .filter(|l| {
                !l.starts_with('(')
                    && l.contains('X')
                    && l.contains('Y')
                    && l.contains('Z')
                    && l.contains('I')
                    && l.contains('J')
            })
            .collect();
        assert!(
            helical_arcs.len() >= 32,
            "{post_id} expected >= 32 quadrant-split helical arcs across internal+external ops, got {}:\n{nc}",
            helical_arcs.len()
        );
        assert!(
            nc.contains("G3 "),
            "{post_id} missing G3 internal helical cut"
        );
        assert!(
            nc.contains("G2 "),
            "{post_id} missing G2 external helical cut"
        );
        if post_id == "grblhal_atc" {
            assert!(nc.contains("T9 M6"), "grblhal_atc missing T9 M6:\n{nc}");
        }
    }

    // 2. LinuxCNC: exact helical G2/G3 arcs with X, Y, Z, I, J, T9 M6, and G43 H9
    let linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();
    let lc_files = post_process_setup(&input, &linuxcnc, "thread_mill_job").unwrap();
    assert_eq!(lc_files.len(), 1);
    let ngc = &lc_files[0].content;
    assert!(
        ngc.contains("T9 M6\nG43 H9"),
        "linuxcnc missing T9 M6 + G43 H9:\n{ngc}"
    );
    assert!(
        ngc.contains("G3 "),
        "linuxcnc missing G3 internal helical arc:\n{ngc}"
    );
    assert!(
        ngc.contains("G2 "),
        "linuxcnc missing G2 external helical arc:\n{ngc}"
    );
    let lc_helical_xy_z_ij = ngc
        .lines()
        .filter(|l| {
            !l.starts_with('(')
                && l.contains('X')
                && l.contains('Y')
                && l.contains('Z')
                && l.contains('I')
                && l.contains('J')
        })
        .count();
    assert!(
        lc_helical_xy_z_ij >= 32,
        "linuxcnc expected >= 32 helical X/Y/Z/I/J arcs, got {lc_helical_xy_z_ij}:\n{ngc}"
    );
}

#[test]
fn injected_control_chars_in_any_profile_block_are_rejected_with_unsafe_gcode_line() {
    let lib = default_starter_tool_library();
    let t1 = &lib.tools[0];

    let mut b = ToolpathBuilder::new("op_ctrl");
    b.push_event(ClEvent::OperationStart {
        op_id: "op_ctrl".to_string(),
        op_name: "Face Top".to_string(),
        strategy_name: "Facing".to_string(),
        est_time_sec: 1.0,
    });
    b.push_event(ClEvent::ToolChange {
        tool_number: t1.tool_number,
        length_offset: t1.length_offset_number,
        diameter_offset: t1.diameter_offset_number,
        tool_desc: t1.name.clone(),
        is_first_tool: true,
    });
    b.push_event(ClEvent::SpindleStart {
        rpm: 10_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(0.0, 0.0, 10.0));
    b.linear_to(DVec3::new(10.0, 0.0, 0.0), 600.0, MotionRole::Cut);
    b.push_event(ClEvent::OperationEnd);
    let tp = b.finish();

    let input = SetupPostInput {
        project_name: "ctrl_test",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(50.0, 50.0, 10.0),
        },
        rotary: None,
        clearance_z_wcs: 10.0,
        retract_z_wcs: 5.0,
        operations: vec![OperationPostInput {
            op_name: "Face Top",
            tool: t1,
            toolpath: &tp,
        }],
    };

    let base_linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();
    let base_grbl = resolve_post_profile("grbl", None).unwrap();

    // Baseline clean profiles post successfully
    assert!(post_process_setup(&input, &base_linuxcnc, "ctrl_clean").is_ok());
    assert!(post_process_setup(&input, &base_grbl, "ctrl_clean").is_ok());

    let ctrl_chars = ['\n', '\r', '\0', '\t', '\x0b', '\x0c', '\x1b', '\x7f'];

    for &ch in &ctrl_chars {
        // 1. program_header (both inline injection and whitespace-only control char)
        for line in [format!("G90 G17{ch}M30"), format!("  {ch}  ")] {
            let mut prof = base_grbl.clone();
            prof.program_header.push(line.clone());
            let err = post_process_setup(&input, &prof, "ctrl_hdr").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "program_header {line:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }

        // 2. program_footer (including inside G53 when safe_home_z_on_end = false)
        for line in [format!("M5{ch}G0 Z-50"), format!("G53 G0 Z0{ch}M30")] {
            let mut prof = base_grbl.clone();
            prof.safe_home_z_on_end = false;
            prof.program_footer.push(line.clone());
            let err = post_process_setup(&input, &prof, "ctrl_ftr").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "program_footer {line:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }

        // 3. operation_header (including inside a comment-style template)
        for line in [
            format!("M0{ch}G0 Z-50"),
            format!("({{op_name}}{ch}G0 Z-50)"),
        ] {
            let mut prof = base_linuxcnc.clone();
            prof.operation_header.push(line.clone());
            let err = post_process_setup(&input, &prof, "ctrl_ophdr").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "operation_header {line:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }

        // 4. operation_footer (including trailing control char on skipped G80)
        for line in [format!("M9{ch}G0 Z-50"), format!("G80{ch}")] {
            let mut prof = base_linuxcnc.clone();
            prof.operation_footer.push(line.clone());
            let err = post_process_setup(&input, &prof, "ctrl_opftr").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "operation_footer {line:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }

        // 5. spindle_start_block
        {
            let mut prof = base_linuxcnc.clone();
            prof.spindle_start_block = vec![format!("S{{rpm}} {{spindle_dir}}{ch}G0 Z-50")];
            let err = post_process_setup(&input, &prof, "ctrl_spindle").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "spindle_start_block with {ch:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }

        // 6. tool_change_block (both ATC M6 profile and split-by-tool GRBL profile, plus G43 skip case)
        for (label, mut prof) in [
            ("linuxcnc_m6", base_linuxcnc.clone()),
            ("grbl_split", base_grbl.clone()),
        ] {
            prof.use_g43_length_offset = false;
            prof.tool_change_block = vec![
                format!("T{{tool_number}} M6{ch}G0 Z-50"),
                format!("G43 H{{length_offset}}{ch}M30"),
            ];
            let err = post_process_setup(&input, &prof, "ctrl_tc").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "tool_change_block ({label}) with {ch:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }

        // 7. rotary.axis_letter
        {
            let mut prof = base_linuxcnc.clone();
            prof.rotary.axis_letter = ch;
            let err = post_process_setup(&input, &prof, "ctrl_rotary").unwrap_err();
            assert!(
                matches!(err, PostError::UnsafeGCodeLine { .. }),
                "rotary.axis_letter {ch:?} must fail with UnsafeGCodeLine, got {err:?}"
            );
        }
    }
}
