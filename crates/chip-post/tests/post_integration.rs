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
        fixture_datum: None,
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
        fixture_datum: None,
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
        fixture_datum: None,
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
        "carvera",
        "carvera_4axis",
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
            fixture_datum: None,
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
        fixture_datum: None,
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
        fixture_datum: None,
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

#[test]
fn milestone_107_fixture_datum_header_probe_macro_line_limits_and_control_char_rejection() {
    use chip_math::DisplayUnit;

    let lib = default_starter_tool_library();
    let t1 = &lib.tools[0];
    let mut b = ToolpathBuilder::new("op_datum");
    b.push_event(ClEvent::OperationStart {
        op_id: "op_datum".to_string(),
        op_name: "Pocket Center".to_string(),
        strategy_name: "2D Pocket".to_string(),
        est_time_sec: 15.0,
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
    b.rapid_to(DVec3::new(0.0, 0.0, 15.0));
    b.linear_to(DVec3::new(20.0, 0.0, -2.0), 800.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(20.0, 0.0, 15.0));
    b.push_event(ClEvent::OperationEnd);
    let tp = b.finish();

    let grbl = resolve_post_profile("grbl", None).unwrap();
    let grblhal = resolve_post_profile("grblhal_atc", None).unwrap();
    let linuxcnc = resolve_post_profile("linuxcnc", None).unwrap();

    let base_input = SetupPostInput {
        project_name: "fixture_job.chip.toml",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Center".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(100.0, 80.0, 20.0),
        },
        rotary: None,
        fixture_datum: None,
        clearance_z_wcs: 15.0,
        retract_z_wcs: 5.0,
        operations: vec![OperationPostInput {
            op_name: "Pocket Center",
            tool: t1,
            toolpath: &tp,
        }],
    };

    // 1. fixture_datum = None emits zero datum or probe lines across GRBL, grblHAL, and LinuxCNC
    for prof in [&grbl, &grblhal, &linuxcnc] {
        let out = post_process_setup(&base_input, prof, "no_datum").unwrap();
        let nc = &out[0].content;
        assert!(!nc.contains("Datum Pin:"));
        assert!(!nc.contains("PROBE DATUM SETUP"));
    }

    // 2. Non-anchored datum pin in mm + ultra-long name with nested parens respects GRBL <= 80 chars!
    let mut with_datum_mm = base_input.clone();
    with_datum_mm.fixture_datum = Some(PostFixtureDatumSummary {
        fixture_name: "SMW 20mm Modular Plate".to_string(),
        pin_name: "Reference Dowel Pin (Alpha; Extra Long Name For 80-Char Limit Verification)"
            .to_string(),
        grid_col: -3,
        grid_row: 1,
        pin_diameter_mm: 6.0,
        z_datum_label: "Stock Top".to_string(),
        wcs_anchored_to_pin: false,
        wcs_offset_from_pin_xy_mm: [60.0, -20.0],
        part_center_from_pin_xy_mm: [60.0, -20.0],
        display_units: DisplayUnit::Millimeter,
        emit_probe_macro: false,
    });
    let grbl_out = post_process_setup(&with_datum_mm, &grbl, "datum_mm").unwrap();
    assert!(grbl_out[0].max_line_chars <= 80);
    let grbl_nc = &grbl_out[0].content;
    for line in grbl_nc.lines() {
        assert!(line.len() <= 80, "GRBL line > 80 chars: {line}");
        if line.starts_with('(') {
            let inner = &line[1..line.len() - 1];
            assert!(!inner.contains('(') && !inner.contains(')'));
        }
    }
    assert!(grbl_nc.contains("Datum Pin:"));
    assert!(grbl_nc.contains("WCS from Pin: X60.000 Y-20.000 mm | Z0: Stock Top"));
    assert!(grbl_nc.contains("Part Center from Pin: X60.000 Y-20.000 mm"));
    assert!(!grbl_nc.contains("PROBE DATUM SETUP"));

    // 3. Anchored datum pin in Inch units + emit_probe_macro = true on GRBL and LinuxCNC!
    let mut with_probe = base_input.clone();
    with_probe.wcs_slot = WorkOffsetSlot::G55;
    with_probe.fixture_datum = Some(PostFixtureDatumSummary {
        fixture_name: "SMW Half-Inch Plate".to_string(),
        pin_name: "Pin A".to_string(),
        grid_col: 2,
        grid_row: -1,
        pin_diameter_mm: 6.35, // 0.25 in
        z_datum_label: "Plate Top".to_string(),
        wcs_anchored_to_pin: true,
        wcs_offset_from_pin_xy_mm: [0.0, 0.0],
        part_center_from_pin_xy_mm: [25.4, -12.7], // (1.0000, -0.5000) in
        display_units: DisplayUnit::Inch,
        emit_probe_macro: true,
    });

    let grbl_probe = post_process_setup(&with_probe, &grbl, "probe_grbl").unwrap();
    assert!(grbl_probe[0].max_line_chars <= 80);
    let g_txt = &grbl_probe[0].content;
    assert!(g_txt.contains("Datum Pin:    Pin A grid [2,-1] dia 0.25in"));
    assert!(g_txt.contains("WCS Zero:     At Datum Pin | Z0: Plate Top"));
    assert_eq!(
        g_txt.lines().filter(|l| l.contains("WCS Zero:")).count(),
        1,
        "anchored datum-pin header must emit exactly 1 WCS Zero line:\n{g_txt}"
    );
    assert!(g_txt.contains("Part Center from Pin: X1.0000 Y-0.5000 in"));
    assert!(g_txt.contains("PROBE DATUM SETUP [GRBL/grblHAL]"));
    assert!(g_txt.contains("G38.2"));
    assert!(g_txt.contains("G10 L20 P2 X0 Y0"));
    // Probe setup block must appear strictly before spindle start!
    let probe_pos = g_txt.find("PROBE DATUM SETUP").unwrap();
    let spindle_pos = g_txt.find("S12000 M3").unwrap();
    assert!(probe_pos < spindle_pos);

    let lc_probe = post_process_setup(&with_probe, &linuxcnc, "probe_lc").unwrap();
    let l_txt = &lc_probe[0].content;
    assert!(l_txt.contains("PROBE DATUM SETUP [LinuxCNC RS274NGC]"));
    assert!(l_txt.contains("G38.2"));
    assert!(l_txt.contains("G10 L20 P2 X0.0000 Y0.0000"));
    assert!(l_txt.find("PROBE DATUM SETUP").unwrap() < l_txt.find("S12000 M3").unwrap());

    // 4. Control-character injection in pin_name, fixture_name, or z_datum_label MUST fail closed!
    for bad in ["Pin\nG0 Z-50", "Pin\rM30", "Pin\0X0", "Pin\tY0", "Pin\x1b"] {
        let mut inj_pin = with_probe.clone();
        inj_pin.fixture_datum.as_mut().unwrap().pin_name = bad.to_string();
        assert!(matches!(
            post_process_setup(&inj_pin, &grbl, "inj_pin"),
            Err(PostError::UnsafeGCodeLine { .. })
        ));

        let mut inj_fix = with_probe.clone();
        inj_fix.fixture_datum.as_mut().unwrap().fixture_name = bad.to_string();
        assert!(matches!(
            post_process_setup(&inj_fix, &linuxcnc, "inj_fix"),
            Err(PostError::UnsafeGCodeLine { .. })
        ));

        let mut inj_z = with_probe.clone();
        inj_z.fixture_datum.as_mut().unwrap().z_datum_label = bad.to_string();
        assert!(matches!(
            post_process_setup(&inj_z, &grbl, "inj_z"),
            Err(PostError::UnsafeGCodeLine { .. })
        ));
    }

    // 5. Non-finite datum metrics fail closed with NonFiniteValue!
    let mut nan_datum = with_probe.clone();
    nan_datum
        .fixture_datum
        .as_mut()
        .unwrap()
        .wcs_offset_from_pin_xy_mm[0] = f64::NAN;
    assert!(matches!(
        post_process_setup(&nan_datum, &grbl, "nan_datum"),
        Err(PostError::NonFiniteValue { .. })
    ));
}

#[test]
fn continuous_multiturn_interop_aligns_whole_turns_without_unwind_and_preserves_g93() {
    let lib = default_starter_tool_library();
    let t1 = &lib.tools[0];
    let t2 = &lib.tools[3]; // Ball endmill

    // Op 1: Continuous multi-turn spiral winding monotonically from 0° to 10800° (30 full turns)
    let mut b1 = ToolpathBuilder::new("op_1_spiral");
    b1.push_event(ClEvent::OperationStart {
        op_id: "op_1_spiral".to_string(),
        op_name: "Spiral Rough".to_string(),
        strategy_name: "Rotary 2-Linear".to_string(),
        est_time_sec: 60.0,
    });
    b1.push_event(ClEvent::ToolChange {
        tool_number: t1.tool_number,
        length_offset: t1.length_offset_number,
        diameter_offset: t1.diameter_offset_number,
        tool_desc: t1.name.clone(),
        is_first_tool: true,
    });
    b1.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: SpindleDirection::Cw,
    });
    b1.rotary_rapid_to(DVec3::new(-25.0, 0.0, 32.0), 0.0);
    b1.linear_to(DVec3::new(-25.0, 0.0, 20.0), 400.0, MotionRole::Plunge);
    for step in 1..=120 {
        let frac = step as f64 / 120.0;
        let x = -25.0 + 50.0 * frac;
        let a = 10_800.0 * frac;
        b1.rotary_linear_to(DVec3::new(x, 0.0, 20.0), a, 1_200.0, 20.0, MotionRole::Cut);
    }
    b1.rapid_to(DVec3::new(25.0, 0.0, 32.0));
    b1.push_event(ClEvent::OperationEnd);
    let tp1 = b1.finish();

    // Op 2: Simultaneous finishing starting raw at 0.0° and sweeping +358.0° in 2° increments
    let mut b2 = ToolpathBuilder::new("op_2_flowline");
    b2.push_event(ClEvent::OperationStart {
        op_id: "op_2_flowline".to_string(),
        op_name: "Flowline Finish".to_string(),
        strategy_name: "Rotary 4-Axis".to_string(),
        est_time_sec: 45.0,
    });
    b2.push_event(ClEvent::ToolChange {
        tool_number: t2.tool_number,
        length_offset: t2.length_offset_number,
        diameter_offset: t2.diameter_offset_number,
        tool_desc: t2.name.clone(),
        is_first_tool: false,
    });
    b2.push_event(ClEvent::SpindleStart {
        rpm: 14_000.0,
        direction: SpindleDirection::Cw,
    });
    b2.rotary_rapid_to(DVec3::new(-25.0, 0.0, 32.0), 0.0);
    b2.rotary_linear_to(
        DVec3::new(-25.0, 0.0, 20.0),
        0.0,
        400.0,
        20.0,
        MotionRole::Plunge,
    );
    for deg in (2..=358).step_by(2) {
        b2.rotary_linear_to(
            DVec3::new(-25.0, 0.0, 20.0),
            deg as f64,
            1_200.0,
            20.0,
            MotionRole::FinishCut,
        );
    }
    b2.rapid_to(DVec3::new(-25.0, 0.0, 32.0));
    b2.push_event(ClEvent::OperationEnd);
    let tp2 = b2.finish();

    // Op 3: Indexed 90° flat after Op 2 ends at 10800 + 358 = 11158° -> aligns to 11250° (+92°)
    let mut b3 = ToolpathBuilder::new("op_3_indexed");
    b3.push_event(ClEvent::OperationStart {
        op_id: "op_3_indexed".to_string(),
        op_name: "Indexed Flat 90".to_string(),
        strategy_name: "2D Pocket".to_string(),
        est_time_sec: 10.0,
    });
    b3.push_event(ClEvent::SpindleStart {
        rpm: 14_000.0,
        direction: SpindleDirection::Cw,
    });
    b3.rapid_to(DVec3::new(0.0, 0.0, 32.0));
    b3.rotary_index_to(90.0, true, None);
    b3.linear_to(DVec3::new(0.0, 0.0, 18.0), 400.0, MotionRole::Plunge);
    b3.rapid_to(DVec3::new(0.0, 0.0, 32.0));
    b3.push_event(ClEvent::OperationEnd);
    let tp3 = b3.finish();

    let input = SetupPostInput {
        project_name: "multiturn_interop.chip.toml",
        setup_name: "Setup 1 - A-Axis",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Center".to_string(),
        stock: PostStockSummary::Cylinder {
            axis_label: 'X',
            diameter_mm: 40.0,
            length_mm: 60.0,
        },
        rotary: Some(PostRotarySetup {
            axis_letter: 'A',
            axis_label: "X Axis (A-Axis)",
            mode_label: "Simultaneous 4-Axis (X+Y+Z+R)",
            stock_outer_radius_mm: 20.0,
            clearance_radius_mm: 32.0,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }),
        fixture_datum: None,
        clearance_z_wcs: 35.0,
        retract_z_wcs: 32.0,
        operations: vec![
            OperationPostInput {
                op_name: "Spiral Rough",
                tool: t1,
                toolpath: &tp1,
            },
            OperationPostInput {
                op_name: "Flowline Finish",
                tool: t2,
                toolpath: &tp2,
            },
            OperationPostInput {
                op_name: "Indexed Flat 90",
                tool: t2,
                toolpath: &tp3,
            },
        ],
    };

    for profile_id in ["grblhal_4axis", "linuxcnc_4axis"] {
        let profile = resolve_post_profile(profile_id, None).unwrap();
        let files = post_process_setup(&input, &profile, "multiturn_interop").unwrap();
        assert_eq!(files.len(), 1);
        let nc = &files[0].content;

        let a_words: Vec<f64> = nc
            .lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('(') && !t.starts_with(';')
            })
            .flat_map(|l| {
                l.split(['(', ';'])
                    .next()
                    .unwrap_or(l)
                    .split_whitespace()
                    .filter_map(|tok| tok.strip_prefix('A').and_then(|v| v.parse::<f64>().ok()))
                    .collect::<Vec<_>>()
            })
            .collect();

        assert!(a_words.len() >= 250, "{profile_id}: too few A words");
        for pair in a_words.windows(2) {
            let delta = (pair[1] - pair[0]).abs();
            assert!(
                delta <= 180.0,
                "{profile_id}: consecutive A-word delta {delta:.3}° ({:.3}° -> {:.3}°) exceeded 180°!",
                pair[0],
                pair[1]
            );
        }

        // Op 1 ends at 10800°, Op 2 preserves its +358° sweep (10800° -> 11158°),
        // and Op 3 indexes shortest-path to 11250° (≡ 90° mod 360°).
        assert!(
            a_words.iter().any(|&a| (a - 10_800.0).abs() < 1e-6),
            "{profile_id}: missing 10800° Op 1 end / Op 2 start"
        );
        assert!(
            a_words.iter().any(|&a| (a - 11_158.0).abs() < 1e-6),
            "{profile_id}: missing 11158° Op 2 end (+358° progression from 10800°)"
        );
        assert!(
            (a_words.last().copied().unwrap() - 11_250.0).abs() < 1e-6,
            "{profile_id}: expected Op 3 indexed end at 11250.0°, got {:?}",
            a_words.last()
        );

        // Verify Op 2's 2° G93 cutting steps use physically accurate inverse-time F (not tiny unwind F)
        let op2_section = nc.split("Flowline Finish").nth(1).unwrap();
        let op2_g93_feeds: Vec<f64> = op2_section
            .lines()
            .filter(|l| l.contains("A10802") || l.contains("A10804"))
            .filter_map(|l| {
                l.split_whitespace()
                    .find_map(|tok| tok.strip_prefix('F').and_then(|v| v.parse::<f64>().ok()))
            })
            .collect();
        assert!(
            !op2_g93_feeds.is_empty(),
            "{profile_id}: missing Op 2 G93 cutting lines"
        );
        // 2° arc at R=20mm = 0.69813 mm at 1200 mm/min => F_g93 ≈ 1718.87 (1/min), bounded by max rotary rate
        for f in op2_g93_feeds {
            assert!(
                f > 100.0,
                "{profile_id}: expected physically accurate G93 F (>100 1/min), got {f}"
            );
        }
    }
}

#[test]
fn carvera_posts_emit_m6_g28_m2_without_g53_and_4axis_g93_g94() {
    let (lib, op1, tp1, op2, tp2, op3, tp3) = build_synthetic_multi_tool_job();

    // 1. 3-axis Carvera profile (`carvera`)
    let carvera = resolve_post_profile("carvera", None).unwrap();
    assert!(carvera.is_builtin);
    assert!(!carvera.safe_home_z_on_end);
    assert!(!carvera.rotary.enabled);

    let input_3ax = SetupPostInput {
        project_name: "carvera_bracket.chip.toml",
        setup_name: "Setup 1 - Top Op",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(104.0, 84.0, 15.0),
        },
        rotary: None,
        fixture_datum: None,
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

    let files_3ax = post_process_setup(&input_3ax, &carvera, "carvera_bracket").unwrap();
    assert_eq!(files_3ax.len(), 1);
    assert_eq!(files_3ax[0].filename, "carvera_bracket.nc");
    assert!(files_3ax[0].max_line_chars <= 80);
    let nc3 = &files_3ax[0].content;
    assert!(nc3.contains("T7 M6"), "missing T7 M6:\n{nc3}");
    assert!(nc3.contains("T1 M6"), "missing T1 M6:\n{nc3}");
    assert!(nc3.contains("T6 M6"), "missing T6 M6:\n{nc3}");
    assert!(nc3.contains("\nG28\n"), "missing G28 park:\n{nc3}");
    assert!(nc3.ends_with("M2\n"), "expected M2 footer:\n{nc3}");
    assert!(!nc3.contains("G53"), "Carvera must never emit G53:\n{nc3}");

    // 2. 4-axis Carvera profile (`carvera_4axis`)
    let carvera4 = resolve_post_profile("carvera_4axis", None).unwrap();
    assert!(carvera4.is_builtin);
    assert!(!carvera4.safe_home_z_on_end);
    assert!(carvera4.rotary.enabled);

    let t1 = &lib.tools[0];
    let mut b = ToolpathBuilder::new("op_carvera_rot");
    b.push_event(ClEvent::OperationStart {
        op_id: "op_carvera_rot".to_string(),
        op_name: "Carvera Rotary Pass".to_string(),
        strategy_name: "Rotary 4-Axis".to_string(),
        est_time_sec: 12.0,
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
    b.rapid_to(DVec3::new(-20.0, 0.0, 30.0));
    b.rotary_index_to(90.0, true, None);
    b.linear_to(DVec3::new(-20.0, 0.0, 20.0), 300.0, MotionRole::Plunge);
    b.rotary_linear_to(
        DVec3::new(20.0, 0.0, 20.0),
        270.0,
        600.0,
        20.0,
        MotionRole::Cut,
    );
    b.rapid_to(DVec3::new(20.0, 0.0, 30.0));
    b.push_event(ClEvent::OperationEnd);
    let tp_rot = b.finish();

    let input_4ax = SetupPostInput {
        project_name: "carvera_rotary.chip.toml",
        setup_name: "Setup 1 - A-Axis",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Center".to_string(),
        stock: PostStockSummary::Cylinder {
            axis_label: 'X',
            diameter_mm: 40.0,
            length_mm: 60.0,
        },
        rotary: Some(PostRotarySetup {
            axis_letter: 'A',
            axis_label: "X Axis (A-Axis)",
            mode_label: "Simultaneous 4-Axis (X+Y+Z+R)",
            stock_outer_radius_mm: 20.0,
            clearance_radius_mm: 30.0,
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        }),
        fixture_datum: None,
        clearance_z_wcs: 32.0,
        retract_z_wcs: 30.0,
        operations: vec![OperationPostInput {
            op_name: "Carvera Rotary Pass",
            tool: t1,
            toolpath: &tp_rot,
        }],
    };

    let files_4ax = post_process_setup(&input_4ax, &carvera4, "carvera_rotary").unwrap();
    assert_eq!(files_4ax.len(), 1);
    assert_eq!(files_4ax[0].filename, "carvera_rotary.nc");
    assert!(files_4ax[0].max_line_chars <= 80);
    let nc4 = &files_4ax[0].content;
    assert!(nc4.contains("T1 M6"), "missing T1 M6:\n{nc4}");
    assert!(nc4.contains("G93"), "missing G93 inverse-time feed:\n{nc4}");
    assert!(nc4.contains("\nG94\n"), "missing G94 restore:\n{nc4}");
    assert!(nc4.contains("\nG28\n"), "missing G28 park:\n{nc4}");
    assert!(nc4.ends_with("M2\n"), "expected M2 footer:\n{nc4}");
    assert!(
        !nc4.contains("G53"),
        "Carvera 4-axis must never emit G53:\n{nc4}"
    );
}

#[test]
fn grbl_rejects_unsupported_extended_wcs_with_clear_error() {
    let (lib, op1, tp1, _, _, _, _) = build_synthetic_multi_tool_job();
    let grbl = resolve_post_profile("grbl", None).unwrap();
    assert!(!grbl.allow_extended_wcs);

    let input = SetupPostInput {
        project_name: "ext_wcs.chip.toml",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G59_1,
        wcs_origin_description: "Stock Top Center".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(100.0, 80.0, 15.0),
        },
        rotary: None,
        fixture_datum: None,
        clearance_z_wcs: 20.0,
        retract_z_wcs: 10.0,
        operations: vec![OperationPostInput {
            op_name: &op1,
            tool: &lib.tools[6],
            toolpath: &tp1,
        }],
    };

    let err = post_process_setup(&input, &grbl, "ext_wcs")
        .expect_err("GRBL must reject extended WCS G59.1 instead of silently falling back to G59");
    assert!(
        matches!(
            err,
            PostError::UnsupportedExtendedWcs {
                ref profile_id,
                ref wcs_code
            } if profile_id == "grbl" && wcs_code == "G59.1"
        ),
        "unexpected error: {err:?}"
    );
}
