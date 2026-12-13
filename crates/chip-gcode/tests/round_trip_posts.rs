#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cl::{
    ClEvent, DrillCycleKind, DrillCycleSpec, MotionRole, ToolpathBuilder, WorkOffsetSlot, XyArcMove,
};
use chip_gcode::{HeaderStockHint, ParseOptions, parse_gcode};
use chip_math::{DVec2, DVec3, approx_eq};
use chip_post::{
    OperationPostInput, PostRotarySetup, PostStockSummary, SetupPostInput, post_process_setup,
    resolve_post_profile,
};
use chip_tools::{SpindleDirection, default_starter_tool_library};

fn build_3axis_multi_tool_job() -> (
    chip_tools::ToolLibrary,
    chip_cl::GeneratedToolpath,
    chip_cl::GeneratedToolpath,
    chip_cl::GeneratedToolpath,
) {
    let lib = default_starter_tool_library();

    // Op 1: Facing passes + planar XY arc with T1 (6mm flat)
    let mut b1 = ToolpathBuilder::new("op_face_arc");
    b1.push_event(ClEvent::OperationStart {
        op_id: "op_face_arc".to_string(),
        op_name: "Facing & Contour".to_string(),
        strategy_name: "Pocket2D".to_string(),
        est_time_sec: 0.0,
    });
    b1.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[0].tool_number,
        length_offset: lib.tools[0].length_offset_number,
        diameter_offset: lib.tools[0].diameter_offset_number,
        tool_desc: lib.tools[0].name.clone(),
        is_first_tool: true,
    });
    b1.push_event(ClEvent::SpindleStart {
        rpm: 14_000.0,
        direction: SpindleDirection::Cw,
    });
    b1.rapid_to(DVec3::new(15.0, 15.0, 15.0));
    b1.rapid_to(DVec3::new(15.0, 15.0, 3.0));
    b1.linear_to(DVec3::new(15.0, 15.0, -2.0), 300.0, MotionRole::Plunge);
    b1.linear_to(DVec3::new(65.0, 15.0, -2.0), 900.0, MotionRole::Cut);
    b1.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(65.0, 35.0, -2.0),
        center_xy: DVec2::new(65.0, 25.0),
        radius_mm: 10.0,
        ccw: true,
        turns: 0,
        feed_mm_min: 900.0,
        role: MotionRole::Cut,
    });
    b1.linear_to(DVec3::new(15.0, 35.0, -2.0), 900.0, MotionRole::Cut);
    b1.rapid_to(DVec3::new(15.0, 35.0, 15.0));
    b1.push_event(ClEvent::OperationEnd);
    let tp1 = b1.finish();

    // Op 2: Helical bore ramp with T2 (different tool number)
    let mut b2 = ToolpathBuilder::new("op_helix");
    b2.push_event(ClEvent::OperationStart {
        op_id: "op_helix".to_string(),
        op_name: "Helical Bore".to_string(),
        strategy_name: "Bore2D".to_string(),
        est_time_sec: 0.0,
    });
    b2.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[1].tool_number,
        length_offset: lib.tools[1].length_offset_number,
        diameter_offset: lib.tools[1].diameter_offset_number,
        tool_desc: lib.tools[1].name.clone(),
        is_first_tool: false,
    });
    b2.push_event(ClEvent::SpindleStart {
        rpm: 16_000.0,
        direction: SpindleDirection::Cw,
    });
    b2.rapid_to(DVec3::new(45.0, 25.0, 15.0));
    b2.rapid_to(DVec3::new(45.0, 25.0, 2.0));
    b2.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(45.0, 25.0, -4.0),
        center_xy: DVec2::new(40.0, 25.0),
        radius_mm: 5.0,
        ccw: true,
        turns: 1,
        feed_mm_min: 600.0,
        role: MotionRole::Ramp,
    });
    b2.rapid_to(DVec3::new(45.0, 25.0, 15.0));
    b2.push_event(ClEvent::OperationEnd);
    let tp2 = b2.finish();

    // Op 3: Peck drilling G83 with drill tool
    let mut b3 = ToolpathBuilder::new("op_drill");
    b3.push_event(ClEvent::OperationStart {
        op_id: "op_drill".to_string(),
        op_name: "Mounting Holes".to_string(),
        strategy_name: "Drill".to_string(),
        est_time_sec: 0.0,
    });
    b3.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[5].tool_number,
        length_offset: lib.tools[5].length_offset_number,
        diameter_offset: lib.tools[5].diameter_offset_number,
        tool_desc: lib.tools[5].name.clone(),
        is_first_tool: false,
    });
    b3.push_event(ClEvent::SpindleStart {
        rpm: 6_000.0,
        direction: SpindleDirection::Cw,
    });
    for &(hx, hy) in &[(20.0, 45.0), (60.0, 45.0)] {
        b3.emit_drill_cycle(DrillCycleSpec {
            kind: DrillCycleKind::DeepPeck,
            bottom_wcs: DVec3::new(hx, hy, -8.0),
            r_plane_z_wcs: 2.0,
            clear_z_wcs: 15.0,
            peck_q_mm: 2.5,
            decreasing_factor: None,
            min_peck_mm: 1.0,
            chip_break_retract_mm: 0.5,
            dwell_sec: 0.0,
            feed_mm_min: 240.0,
        });
    }
    b3.push_event(ClEvent::OperationEnd);
    let tp3 = b3.finish();

    (lib, tp1, tp2, tp3)
}

fn build_4axis_rotary_job() -> (chip_tools::ToolLibrary, chip_cl::GeneratedToolpath) {
    let lib = default_starter_tool_library();
    let mut b = ToolpathBuilder::new("op_rotary_spiral");
    b.push_event(ClEvent::OperationStart {
        op_id: "op_rotary_spiral".to_string(),
        op_name: "4-Axis Rotary Pass".to_string(),
        strategy_name: "RotaryRoughing".to_string(),
        est_time_sec: 0.0,
    });
    b.push_event(ClEvent::ToolChange {
        tool_number: lib.tools[0].tool_number,
        length_offset: lib.tools[0].length_offset_number,
        diameter_offset: lib.tools[0].diameter_offset_number,
        tool_desc: lib.tools[0].name.clone(),
        is_first_tool: true,
    });
    b.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rotary_rapid_to(DVec3::new(10.0, 0.0, 28.0), 0.0);
    b.rotary_linear_to(
        DVec3::new(10.0, 0.0, 18.0),
        0.0,
        400.0,
        18.0,
        MotionRole::Plunge,
    );
    b.rotary_linear_to(
        DVec3::new(40.0, 0.0, 18.0),
        90.0,
        800.0,
        18.0,
        MotionRole::Cut,
    );
    b.rotary_linear_to(
        DVec3::new(70.0, 0.0, 18.0),
        180.0,
        800.0,
        18.0,
        MotionRole::Cut,
    );
    b.rotary_rapid_to(DVec3::new(70.0, 0.0, 28.0), 180.0);
    b.rotary_index_to(270.0, true, None);
    b.push_event(ClEvent::OperationEnd);
    (lib, b.finish())
}

#[test]
fn all_four_3axis_builtin_posts_round_trip_cleanly_through_chip_gcode() {
    let (lib, tp1, tp2, tp3) = build_3axis_multi_tool_job();

    let input = SetupPostInput {
        project_name: "round_trip_3axis.chip.toml",
        setup_name: "Setup 1",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(90.0, 60.0, 16.0),
        },
        rotary: None,
        fixture_datum: None,
        clearance_z_wcs: 15.0,
        retract_z_wcs: 5.0,
        operations: vec![
            OperationPostInput {
                op_name: "Facing & Contour",
                tool: &lib.tools[0],
                toolpath: &tp1,
            },
            OperationPostInput {
                op_name: "Helical Bore",
                tool: &lib.tools[1],
                toolpath: &tp2,
            },
            OperationPostInput {
                op_name: "Mounting Holes",
                tool: &lib.tools[5],
                toolpath: &tp3,
            },
        ],
    };

    for profile_id in ["grbl", "grblhal_atc", "carvera", "linuxcnc"] {
        let profile = resolve_post_profile(profile_id, None).unwrap();
        let files = post_process_setup(&input, &profile, "rt3").unwrap();
        assert!(!files.is_empty(), "profile {profile_id} produced no files");

        let mut total_parsed_sections = 0usize;
        for f in &files {
            let parsed = parse_gcode(&f.content, &ParseOptions::default()).unwrap();
            assert!(
                !parsed.has_errors(),
                "profile {profile_id} file {} had parse errors: {:?}",
                f.filename,
                parsed.diagnostics
            );
            assert_eq!(
                parsed.warning_count(),
                0,
                "profile {profile_id} file {} had unexpected warnings: {:?}",
                f.filename,
                parsed.diagnostics
            );
            assert!(parsed.program_ended);
            assert_eq!(parsed.active_wcs, WorkOffsetSlot::G54);
            assert!(matches!(
                parsed.header.stock_hint,
                Some(HeaderStockHint::Box { size_mm, .. })
                    if approx_eq(size_mm.x, 90.0, 1e-3)
                        && approx_eq(size_mm.y, 60.0, 1e-3)
                        && approx_eq(size_mm.z, 16.0, 1e-3)
            ));
            for sec in &parsed.sections {
                assert_eq!(
                    sec.toolpath.segments_wcs.len(),
                    sec.segment_source_lines.len()
                );
                assert_eq!(
                    sec.toolpath.segments_wcs.len(),
                    sec.segment_source_spans.len()
                );
                assert_eq!(sec.toolpath.events.len(), sec.event_source_spans.len());
                assert!(!sec.toolpath.segments_wcs.is_empty());
            }
            total_parsed_sections += parsed.sections.len();
        }
        assert_eq!(
            total_parsed_sections, 3,
            "profile {profile_id} should preserve all 3 tool sections"
        );
    }
}

#[test]
fn all_three_4axis_builtin_posts_round_trip_cleanly_through_chip_gcode() {
    let (lib, tp) = build_4axis_rotary_job();

    let input = SetupPostInput {
        project_name: "round_trip_4axis.chip.toml",
        setup_name: "Rotary Setup",
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Rotary Centerline".to_string(),
        stock: PostStockSummary::Cylinder {
            axis_label: 'X',
            diameter_mm: 40.0,
            length_mm: 80.0,
        },
        rotary: Some(PostRotarySetup {
            axis_letter: 'A',
            axis_label: "X",
            mode_label: "Continuous 4-Axis",
            stock_outer_radius_mm: 20.0,
            clearance_radius_mm: 28.0,
            unwind_mode: chip_cl::RotaryUnwindMode::ContinuousMultiTurn,
        }),
        fixture_datum: None,
        clearance_z_wcs: 28.0,
        retract_z_wcs: 24.0,
        operations: vec![OperationPostInput {
            op_name: "4-Axis Rotary Pass",
            tool: &lib.tools[0],
            toolpath: &tp,
        }],
    };

    for profile_id in ["grblhal_4axis", "carvera_4axis", "linuxcnc_4axis"] {
        let profile = resolve_post_profile(profile_id, None).unwrap();
        let files = post_process_setup(&input, &profile, "rt4").unwrap();
        assert_eq!(files.len(), 1);
        let parsed = parse_gcode(&files[0].content, &ParseOptions::default()).unwrap();
        assert!(
            !parsed.has_errors(),
            "profile {profile_id} had parse errors: {:?}",
            parsed.diagnostics
        );
        assert_eq!(
            parsed.warning_count(),
            0,
            "profile {profile_id} had unexpected warnings: {:?}",
            parsed.diagnostics
        );
        assert_eq!(parsed.detected_rotary_axis, Some('A'));
        assert!(matches!(
            parsed.header.stock_hint,
            Some(HeaderStockHint::Cylinder {
                axis_label: 'X',
                diameter_mm,
                length_mm,
            }) if approx_eq(diameter_mm, 40.0, 1e-3) && approx_eq(length_mm, 80.0, 1e-3)
        ));
        assert_eq!(parsed.sections.len(), 1);
        let segs = &parsed.sections[0].toolpath.segments_wcs;
        assert!(segs.len() >= 4);
        let last = segs.last().unwrap();
        assert!(
            last.end_wcs.z >= 28.0 - 1e-3,
            "profile {profile_id} end retract must remain above rotary clearance Z=28 (got {})",
            last.end_wcs.z
        );
        assert!(approx_eq(last.end_rotary_deg, 270.0, 1e-3));
    }
}
