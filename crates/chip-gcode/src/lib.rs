//! Pure-Rust, UI-agnostic standalone G-code parser (`chip-gcode`) converting external
//! `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` programs into canonical `f64` millimeter `chip-cl`
//! toolpath sections with exact 1-to-1 line provenance and safety-first diagnostics.

#![deny(unsafe_code)]

pub(crate) mod arcs;
pub mod comments;
pub(crate) mod cycles;
pub mod diagnostics;
pub(crate) mod lexer;
pub mod modal;
pub mod parser;

pub use comments::{
    HeaderCutterKind, HeaderRotaryHint, HeaderStockHint, HeaderToolHint, ParsedHeaderMetadata,
};
pub use diagnostics::{
    GCodeError, GCodeSourceSpan, ParseDiagnostic, ParseDiagnosticKind, ParseSeverity,
};
pub use modal::{ArcCenterInputMode, UnitsFallback};
pub use parser::{
    DEFAULT_MAX_INPUT_BYTES, DEFAULT_MAX_LINES, DEFAULT_MAX_PECKS_PER_HOLE, DEFAULT_MAX_SEGMENTS,
    ParseOptions, ParsedGCodeProgram, ParsedToolSection, parse_gcode,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cl::{ArcDir, ArcPlane, SegmentMotion3D, WorkOffsetSlot};
    use chip_math::approx_eq;

    use super::*;

    #[test]
    fn whitespace_optional_leading_zeros_case_insensitive_and_comments() {
        let gcode = "\
%
O1234 (TEST PROGRAM)
N10 g90 g21 g17 g54 ; inline semicolon comment
N20 s12000 m03
N30 g00x10.y-5.z15.
N40 g01z-.5f300
N50 x20.5y+.25f800 (cut)
N60 g00z15
N70 m05
N80 m30
%
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        assert!(
            !prog.has_errors(),
            "unexpected errors: {:?}",
            prog.diagnostics
        );
        assert_eq!(prog.warning_count(), 0);
        assert_eq!(prog.active_wcs, WorkOffsetSlot::G54);
        assert!(prog.program_ended);
        assert_eq!(prog.sections.len(), 1);
        let sec = &prog.sections[0];
        assert_eq!(
            sec.toolpath.segments_wcs.len(),
            sec.segment_source_lines.len()
        );
        assert_eq!(
            sec.toolpath.segments_wcs.len(),
            sec.segment_source_spans.len()
        );
        assert_eq!(sec.toolpath.events.len(), sec.event_source_spans.len());
        assert_eq!(sec.toolpath.segments_wcs.len(), 3);
        // Line 6: N40 g01z-.5f300
        assert_eq!(sec.segment_source_lines[0], 6);
        assert_eq!(sec.segment_source_spans[0].block_number, Some(40));
        assert!(approx_eq(
            sec.toolpath.segments_wcs[0].end_wcs.z,
            -0.5,
            1e-9
        ));
        // Line 7: N50 x20.5y+.25f800
        assert_eq!(sec.segment_source_lines[1], 7);
        assert!(approx_eq(
            sec.toolpath.segments_wcs[1].end_wcs.x,
            20.5,
            1e-9
        ));
        assert!(approx_eq(
            sec.toolpath.segments_wcs[1].end_wcs.y,
            0.25,
            1e-9
        ));
        // Line 8: N60 g00z15
        assert_eq!(sec.segment_source_lines[2], 8);
    }

    #[test]
    fn g20_inches_convert_strictly_at_boundary_into_mm() {
        let gcode = "\
G90 G20 G17 G54
M3 S10000
G0 X0 Y0 Z1.0
G1 Z-0.25 F10.0
G1 X2.0 Y1.0 F40.0
G2 X3.0 Y0.0 I0.0 J-1.0
M5
M30
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);
        assert_eq!(prog.initial_units, UnitsFallback::Inches);
        let segs = &prog.sections[0].toolpath.segments_wcs;
        assert_eq!(segs.len(), 3);
        assert!(approx_eq(segs[0].start_wcs.z, 25.4, 1e-6));
        assert!(approx_eq(segs[0].end_wcs.z, -6.35, 1e-6));
        assert!(approx_eq(segs[1].end_wcs.x, 50.8, 1e-6));
        assert!(approx_eq(segs[1].end_wcs.y, 25.4, 1e-6));
        if let SegmentMotion3D::Linear { feed_mm_min, .. } = segs[1].motion {
            assert!(approx_eq(feed_mm_min, 40.0 * 25.4, 1e-6));
        } else {
            panic!("expected linear move");
        }
        if let SegmentMotion3D::Arc { radius_mm, .. } = segs[2].motion {
            assert!(approx_eq(radius_mm, 25.4, 1e-6));
        } else {
            panic!("expected arc move");
        }
    }

    #[test]
    fn arcs_ijk_r_minor_major_full_circle_and_helical_p() {
        let gcode = "\
G90 G21 G17 G91.1
M3 S12000
G0 X10 Y0 Z5
G1 Z-1 F500
G3 X0 Y10 I-10 J0 F800
G3 X10 Y0 R10
G2 X0 Y10 R-10
G3 X0 Y10 I0 J-10 Z-3 P2
G18
G0 X0 Y0 Z10
G2 X10 Z0 I0 K-10 F500
M5
M30
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);
        let segs = &prog.sections[0].toolpath.segments_wcs;
        // 1: linear Z-1, 2: G3 IJK, 3: G3 R+, 4: G2 R-, 5: G3 full+P2, 6: G0, 7: G18 G2
        assert_eq!(segs.len(), 7);

        // Minor R=+10 CCW from (0,10) to (10,0): sweep is 90 deg = +pi/2
        if let SegmentMotion3D::Arc {
            dir,
            radius_mm,
            signed_sweep_rad,
            ..
        } = segs[2].motion
        {
            assert_eq!(dir, ArcDir::CCW);
            assert!(approx_eq(radius_mm, 10.0, 1e-6));
            assert!(approx_eq(
                signed_sweep_rad,
                std::f64::consts::FRAC_PI_2,
                1e-6
            ));
        } else {
            panic!("expected R+ arc");
        }

        // Major R=-10 CW from (10,0) to (0,10): sweep is -270 deg = -3*pi/2
        if let SegmentMotion3D::Arc {
            dir,
            radius_mm,
            signed_sweep_rad,
            ..
        } = segs[3].motion
        {
            assert_eq!(dir, ArcDir::CW);
            assert!(approx_eq(radius_mm, 10.0, 1e-6));
            assert!(approx_eq(
                signed_sweep_rad,
                -1.5 * std::f64::consts::PI,
                1e-6
            ));
        } else {
            panic!("expected R- arc");
        }

        // Full circle + P2 = 2 full revolutions = 4*pi
        if let SegmentMotion3D::Arc {
            signed_sweep_rad, ..
        } = segs[4].motion
        {
            assert!(approx_eq(
                signed_sweep_rad,
                4.0 * std::f64::consts::PI,
                1e-6
            ));
        } else {
            panic!("expected helical P2 arc");
        }

        // G18 XZ plane arc
        if let SegmentMotion3D::Arc { plane, .. } = segs[6].motion {
            assert_eq!(plane, ArcPlane::XZ);
        } else {
            panic!("expected G18 XZ arc");
        }
    }

    #[test]
    fn malformed_arcs_rejected_with_line_numbers() {
        let gcode = "\
G90 G21 G17
M3 S12000
G0 X10 Y0 Z5
G1 Z-1 F400
G2 X10 Y0 R10
G3 X20 Y0 I-5 J0
G2 X100 Y0 R10
G2 X20 Y0 I5 J0 R5
M5
M30
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        let arc_errors: Vec<usize> = prog
            .diagnostics
            .iter()
            .filter(|d| {
                d.severity == ParseSeverity::Error && d.kind == ParseDiagnosticKind::MalformedArc
            })
            .map(|d| d.line)
            .collect();
        assert_eq!(arc_errors, vec![5, 6, 7, 8]);
    }

    #[test]
    fn canned_cycles_modal_repeat_and_peck_limit() {
        let gcode = "\
G90 G21 G17
M3 S8000
G0 X0 Y0 Z15
G98 G83 X10 Y10 Z-10 R2 Q2.5 F200
X20 Y10
X30 Y10
G80
G0 Z15
M5
M30
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);
        let sec = &prog.sections[0];
        // All 3 holes expanded; verify line 4, 5, 6 all appear in segment_source_lines
        assert!(sec.segment_source_lines.contains(&4));
        assert!(sec.segment_source_lines.contains(&5));
        assert!(sec.segment_source_lines.contains(&6));
        assert_eq!(sec.toolpath.stats.drill_cycle_count, 3);

        // Excessive pecks (> 2000) must be rejected cleanly
        let bad_peck = "\
G90 G21
M3 S8000
G0 X0 Y0 Z15
G98 G83 X10 Y10 Z-100 R2 Q0.01 F200
G80
";
        let bad = parse_gcode(bad_peck, &ParseOptions::default()).unwrap();
        assert!(bad.diagnostics.iter().any(|d| {
            d.line == 4
                && d.severity == ParseSeverity::Error
                && d.kind == ParseDiagnosticKind::InvalidCannedCycle
        }));
    }

    #[test]
    fn safety_first_unsupported_and_hazard_diagnostics() {
        let gcode = "\
G90 G21 G54
G41 D1
G92 X0 Y0
G68 X0 Y0 R45
G38.2 Z-10 F100
G33 Z-10 K1.5
G84 X0 Y0 Z-10 R2 F200
G05 P1
M98 P1000
#100 = 5.0
O100 sub
G55
/ G0 Z15
G1 X10 Y10
G93 G1 X20 Y10
G94
G999
M777
M30
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        let has_err = |line: usize, kind: ParseDiagnosticKind| {
            prog.diagnostics
                .iter()
                .any(|d| d.line == line && d.severity == ParseSeverity::Error && d.kind == kind)
        };
        let has_warn = |line: usize, kind: ParseDiagnosticKind| {
            prog.diagnostics
                .iter()
                .any(|d| d.line == line && d.severity == ParseSeverity::Warning && d.kind == kind)
        };

        assert!(has_err(2, ParseDiagnosticKind::UnsupportedCode)); // G41
        assert!(has_err(3, ParseDiagnosticKind::UnsupportedCode)); // G92
        assert!(has_err(4, ParseDiagnosticKind::UnsupportedCode)); // G68
        assert!(has_err(5, ParseDiagnosticKind::UnsupportedCode)); // G38.2
        assert!(has_err(6, ParseDiagnosticKind::UnsupportedCode)); // G33
        assert!(has_err(7, ParseDiagnosticKind::UnsupportedCode)); // G84
        assert!(has_err(8, ParseDiagnosticKind::UnsupportedCode)); // G05
        assert!(has_err(9, ParseDiagnosticKind::UnsupportedCode)); // M98
        assert!(has_err(10, ParseDiagnosticKind::UnsupportedCode)); // #100
        assert!(has_err(11, ParseDiagnosticKind::UnsupportedCode)); // O100 sub
        assert!(has_warn(12, ParseDiagnosticKind::WcsSwitch)); // G55
        assert!(has_warn(13, ParseDiagnosticKind::BlockDelete)); // /
        assert!(has_warn(14, ParseDiagnosticKind::SpindleNotRunning)); // cutting with spindle off
        assert!(has_err(14, ParseDiagnosticKind::InvalidFeedrate)); // F == 0
        assert!(has_err(15, ParseDiagnosticKind::InvalidFeedrate)); // G93 missing F
        assert!(has_warn(17, ParseDiagnosticKind::UnknownCode)); // G999
        assert!(has_warn(18, ParseDiagnosticKind::UnknownCode)); // M777
    }

    #[test]
    fn header_extractors_chipcutter_and_fusion360() {
        let chip_gcode = "\
( Generated by ChipCutter v0.41.0 )
( WCS Zero:     Stock Top Front-Left )
( Stock:        X=100.000  Y=60.000  Z=20.000 mm )
( Safe Z:       Clearance=15.000  Retract=5.000 mm )
( Tools Used: )
(   T1: 6mm 6mm Flat Endmill [Stickout: 25mm] )
(   T2: 3.175mm 1/8in Ball Endmill [Stickout: 20mm] )
G90 G21 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2 F400
T2 M6
S16000 M3
G0 X10 Y10 Z15
G1 Z-4 F500
M5
M30
";
        let prog = parse_gcode(chip_gcode, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);
        assert_eq!(prog.sections.len(), 2);
        assert_eq!(prog.tool_numbers_used, vec![1, 2]);
        assert_eq!(
            prog.header.wcs_origin_hint.as_deref(),
            Some("Stock Top Front-Left")
        );
        assert!(matches!(
            prog.header.stock_hint,
            Some(HeaderStockHint::Box { size_mm, .. })
                if approx_eq(size_mm.x, 100.0, 1e-6)
                    && approx_eq(size_mm.y, 60.0, 1e-6)
                    && approx_eq(size_mm.z, 20.0, 1e-6)
        ));
        let t1 = prog.header.tool_hints.get(&1).unwrap();
        assert!(approx_eq(t1.diameter_mm, 6.0, 1e-6));
        assert!(approx_eq(t1.stickout_mm.unwrap(), 25.0, 1e-6));
        assert_eq!(t1.cutter_kind, Some(HeaderCutterKind::FlatEndmill));

        let fusion_inch = "\
(T1 D=0.25 CR=0. - ZMIN=-0.5 - flat end mill)
(STOCK/BLOCK,4.0,2.0,1.0,2.0,1.0,1.0)
G90 G20 G54
M3 S10000
G0 X0 Y0 Z1.0
G1 Z-0.1 F20.0
M5
M30
";
        let fprog = parse_gcode(fusion_inch, &ParseOptions::default()).unwrap();
        assert!(!fprog.has_errors(), "{:?}", fprog.diagnostics);
        let ft1 = fprog.header.tool_hints.get(&1).unwrap();
        assert!(approx_eq(ft1.diameter_mm, 6.35, 1e-6));
        assert!(matches!(
            fprog.header.stock_hint,
            Some(HeaderStockHint::Box { size_mm, .. })
                if approx_eq(size_mm.x, 101.6, 1e-6)
                    && approx_eq(size_mm.y, 50.8, 1e-6)
                    && approx_eq(size_mm.z, 25.4, 1e-6)
        ));
    }

    #[test]
    fn dos_ceilings_return_limit_exceeded() {
        let opts = ParseOptions {
            max_input_bytes: 16,
            ..ParseOptions::default()
        };
        let err = parse_gcode("G0 X0 Y0 Z10\nG1 X10 F500\n", &opts).unwrap_err();
        assert!(matches!(
            err,
            GCodeError::LimitExceeded {
                kind: "input_bytes",
                ..
            }
        ));

        let opts_lines = ParseOptions {
            max_lines: 2,
            ..ParseOptions::default()
        };
        let err2 = parse_gcode("G0 X0\nG0 X1\nG0 X2\n", &opts_lines).unwrap_err();
        assert!(matches!(
            err2,
            GCodeError::LimitExceeded { kind: "lines", .. }
        ));
    }

    #[test]
    fn rotary_g93_and_safe_g53_g28_retract() {
        let gcode = "\
( Stock:        Cyl(X) D=40.000  L=80.000 mm )
( Rotary 4th:   A-Axis (X) | Continuous | Clearance R=25mm )
G90 G94 G17 G21 G54
S12000 M3
G0 X0 Y0 Z25 A0
G1 Z20 F400
G93
G1 X30 A90 F10.0
G94
G0 Z25
M5
G53 G0 Z0
G28
M30
";
        let prog = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);
        assert_eq!(prog.detected_rotary_axis, Some('A'));
        // Verify G53 G0 Z0 and G28 did NOT drop Z to 0.0 (stayed at safe Z >= 25.0)!
        let last_seg = prog.sections[0].toolpath.segments_wcs.last().unwrap();
        assert!(
            last_seg.end_wcs.z >= 25.0 - 1e-6,
            "G53/G28 must not plunge below safe clearance Z=25: got {}",
            last_seg.end_wcs.z
        );
    }

    #[test]
    fn header_extractors_tapered_ball_and_engraving_chipcutter_and_fusion() {
        // 1. ChipCutter structured Spec lines (metric) + legacy description fallback
        let chip_metric = "\
( Generated by ChipCutter v0.48.0 )
( Tools Used: )
(   T27: 3.175mm 20deg 0.1mm Tip 1FL V-Engraving Bit [1/8\" Shank] [Stickout: 16mm] )
(   T27 Spec: Chamfer Angle=20deg Tip=0.1mm LOC=8.75mm Shank=3.175mm )
(   T28: 1mm 5deg R0.5mm [1.0mm Tip] 2FL Tapered Ball Nose [1/8\" Shank] [Stickout: 20mm] )
(   T28 Spec: TaperedBall Tip=1mm Taper=5deg LOC=15mm Shank=3.175mm )
(   T29: 6mm 60deg V-Bit [Angle: 60deg Tip: 0.2mm LOC: 8mm Shank: 6mm Stickout: 22mm] )
(   T30: 1.5mm 4.5deg Tapered Ball Endmill [Stickout: 24mm] )
G90 G21 G54
T27 M6
S15000 M3
G0 X0 Y0 Z10
G1 Z-0.5 F200
T28 M6
G0 X10 Y0 Z10
G1 Z-2 F400
T29 M6
G0 X20 Y0 Z10
G1 Z-1 F300
T30 M6
G0 X30 Y0 Z10
G1 Z-2 F400
M5
M30
";
        let prog = parse_gcode(chip_metric, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);

        let t27 = prog.header.tool_hints.get(&27).unwrap();
        assert_eq!(t27.cutter_kind, Some(HeaderCutterKind::ChamferMill));
        assert!(approx_eq(t27.diameter_mm, 3.175, 1e-6));
        assert!(approx_eq(t27.included_angle_deg.unwrap(), 20.0, 1e-6));
        assert!(approx_eq(t27.tip_diameter_mm.unwrap(), 0.1, 1e-6));
        assert!(approx_eq(t27.flute_length_mm.unwrap(), 8.75, 1e-6));
        assert!(approx_eq(t27.shank_diameter_mm.unwrap(), 3.175, 1e-6));
        assert!(approx_eq(t27.stickout_mm.unwrap(), 16.0, 1e-6));

        let t28 = prog.header.tool_hints.get(&28).unwrap();
        assert_eq!(t28.cutter_kind, Some(HeaderCutterKind::TaperedBallEndmill));
        assert!(approx_eq(t28.tip_diameter_mm.unwrap(), 1.0, 1e-6));
        assert!(approx_eq(t28.taper_angle_deg.unwrap(), 5.0, 1e-6));
        assert!(approx_eq(t28.flute_length_mm.unwrap(), 15.0, 1e-6));
        assert!(approx_eq(t28.shank_diameter_mm.unwrap(), 3.175, 1e-6));

        let t29 = prog.header.tool_hints.get(&29).unwrap();
        assert_eq!(t29.cutter_kind, Some(HeaderCutterKind::ChamferMill));
        assert!(approx_eq(t29.included_angle_deg.unwrap(), 60.0, 1e-6));
        assert!(approx_eq(t29.tip_diameter_mm.unwrap(), 0.2, 1e-6));
        assert!(approx_eq(t29.flute_length_mm.unwrap(), 8.0, 1e-6));
        assert!(approx_eq(t29.shank_diameter_mm.unwrap(), 6.0, 1e-6));
        assert!(approx_eq(t29.stickout_mm.unwrap(), 22.0, 1e-6));

        // Legacy description fallback: "Tapered Ball" MUST match TaperedBallEndmill BEFORE BallEndmill!
        let t30 = prog.header.tool_hints.get(&30).unwrap();
        assert_eq!(t30.cutter_kind, Some(HeaderCutterKind::TaperedBallEndmill));
        assert!(approx_eq(t30.tip_diameter_mm.unwrap(), 1.5, 1e-6));
        assert!(approx_eq(t30.taper_angle_deg.unwrap(), 4.5, 1e-6));

        // 2. Fusion 360 headers (metric + inch G20)
        let fusion_metric = "\
(T1 D=3.175 CR=0. TAPER=10deg - ZMIN=-1. - chamfer mill)
(T2 D=1. CR=0.5 TAPER=5deg - ZMIN=-5. - tapered mill)
(T3 D=1. CR=0.5 TAPER=5deg - ZMIN=-5. - ball end mill)
G90 G21 G54
T1 M6
S12000 M3
G0 X0 Y0 Z10
G1 Z-0.5 F300
T2 M6
G1 X10 F400
T3 M6
G1 X20 F400
M5
M30
";
        let fm = parse_gcode(fusion_metric, &ParseOptions::default()).unwrap();
        let fm1 = fm.header.tool_hints.get(&1).unwrap();
        assert_eq!(fm1.cutter_kind, Some(HeaderCutterKind::ChamferMill));
        assert!(approx_eq(fm1.diameter_mm, 3.175, 1e-6));
        assert!(approx_eq(fm1.taper_angle_deg.unwrap(), 10.0, 1e-6));

        let fm2 = fm.header.tool_hints.get(&2).unwrap();
        assert_eq!(fm2.cutter_kind, Some(HeaderCutterKind::TaperedBallEndmill));
        assert!(approx_eq(fm2.tip_diameter_mm.unwrap(), 1.0, 1e-6));
        assert!(approx_eq(fm2.taper_angle_deg.unwrap(), 5.0, 1e-6));

        let fm3 = fm.header.tool_hints.get(&3).unwrap();
        assert_eq!(fm3.cutter_kind, Some(HeaderCutterKind::TaperedBallEndmill));
        assert!(approx_eq(fm3.tip_diameter_mm.unwrap(), 1.0, 1e-6));
        assert!(approx_eq(fm3.taper_angle_deg.unwrap(), 5.0, 1e-6));

        let fusion_inch = "\
(T1 D=0.0625 CR=0.03125 TAPER=5deg SHANK=0.25 - ZMIN=-0.25 - tapered mill)
G90 G20 G54
T1 M6
S12000 M3
G0 X0 Y0 Z1.0
G1 Z-0.1 F20.0
M5
M30
";
        let fi = parse_gcode(fusion_inch, &ParseOptions::default()).unwrap();
        let fi1 = fi.header.tool_hints.get(&1).unwrap();
        assert_eq!(fi1.cutter_kind, Some(HeaderCutterKind::TaperedBallEndmill));
        assert!(approx_eq(fi1.diameter_mm, 0.0625 * 25.4, 1e-5));
        assert!(approx_eq(fi1.tip_diameter_mm.unwrap(), 0.0625 * 25.4, 1e-5));
        assert!(approx_eq(fi1.shank_diameter_mm.unwrap(), 0.25 * 25.4, 1e-5));
        assert!(approx_eq(fi1.taper_angle_deg.unwrap(), 5.0, 1e-6));
    }

    #[test]
    fn header_extractors_inch_no_double_scaling_and_all_undercut_cutters() {
        // Inch box stock + Safe Z with BOTH per-token "in" AND trailing "in" MUST NOT double-scale!
        let inch_box_gcode = "\
( Generated by ChipCutter v0.49.0 )
( WCS Zero:     At Datum Pin | Z0: Plate Top )
( Stock:        X=4.000in  Y=2.000in  Z=1.000in in )
( Safe Z:       Clearance=0.500in  Retract=0.200in in )
( Tools Used: )
( T9: 0.25in 6mm Lollipop Endmill [Stickout: 1in] )
( T9 Spec: Lollipop Neck=0.125in NeckLen=0.75in LOC=0.22in Shank=0.25in )
( T10: 0.5in 12mm T-Slot Cutter [Stickout: 1in] )
( T10 Spec: SlotMill CR=0.01in Neck=0.2in NeckLen=0.75in LOC=0.15in Shank=0.25in )
( T11: 0.375in Dovetail Endmill [Stickout: 1in] )
( T11 Spec: Dovetail Side=60deg CR=0.01in Neck=0.15in )
( T11 Spec: Dovetail NeckLen=0.7in LOC=0.2in Shank=0.25in )
( T12: 0.2in Single-Point Thread Mill [Stickout: 0.9in] )
( T12 Spec: ThreadMill Pitch=0.05in Teeth=1 ThreadAngle=60deg Neck=0.12in )
( T12 Spec: ThreadMill NeckLen=0.6in LOC=0.05in Shank=0.25in )
( T13: 6mm Lollipop Endmill [Stickout: 24mm] )
G90 G20 G54
T9 M6
S12000 M3
G0 X0 Y0 Z0.5
G1 Z-0.1 F20
M5
M30
";
        let prog = parse_gcode(inch_box_gcode, &ParseOptions::default()).unwrap();
        assert!(!prog.has_errors(), "{:?}", prog.diagnostics);
        assert_eq!(
            prog.header.wcs_origin_hint.as_deref(),
            Some("At Datum Pin | Z0: Plate Top")
        );
        assert!(matches!(
            prog.header.stock_hint,
            Some(HeaderStockHint::Box { size_mm, .. })
                if approx_eq(size_mm.x, 4.0 * 25.4, 1e-6)
                    && approx_eq(size_mm.y, 2.0 * 25.4, 1e-6)
                    && approx_eq(size_mm.z, 1.0 * 25.4, 1e-6)
        ));
        assert!(approx_eq(
            prog.header.safe_clearance_z_mm.unwrap(),
            0.5 * 25.4,
            1e-6
        ));
        assert!(approx_eq(
            prog.header.safe_retract_z_mm.unwrap(),
            0.2 * 25.4,
            1e-6
        ));

        let t9 = prog.header.tool_hints.get(&9).unwrap();
        assert_eq!(t9.cutter_kind, Some(HeaderCutterKind::LollipopEndmill));
        assert!(approx_eq(t9.diameter_mm, 0.25 * 25.4, 1e-5));
        assert!(approx_eq(t9.neck_diameter_mm.unwrap(), 0.125 * 25.4, 1e-5));
        assert!(approx_eq(t9.neck_length_mm.unwrap(), 0.75 * 25.4, 1e-5));

        let t10 = prog.header.tool_hints.get(&10).unwrap();
        assert_eq!(t10.cutter_kind, Some(HeaderCutterKind::SlotMill));
        assert!(approx_eq(t10.corner_radius_mm.unwrap(), 0.01 * 25.4, 1e-5));
        assert!(approx_eq(t10.flute_length_mm.unwrap(), 0.15 * 25.4, 1e-5));

        let t11 = prog.header.tool_hints.get(&11).unwrap();
        assert_eq!(t11.cutter_kind, Some(HeaderCutterKind::DovetailCutter));
        assert!(approx_eq(t11.side_angle_deg.unwrap(), 60.0, 1e-6));
        assert!(approx_eq(t11.neck_length_mm.unwrap(), 0.7 * 25.4, 1e-5));
        assert!(approx_eq(t11.shank_diameter_mm.unwrap(), 0.25 * 25.4, 1e-5));

        let t12 = prog.header.tool_hints.get(&12).unwrap();
        assert_eq!(t12.cutter_kind, Some(HeaderCutterKind::ThreadMill));
        assert!(approx_eq(t12.pitch_mm.unwrap(), 0.05 * 25.4, 1e-5));
        assert_eq!(t12.teeth_count, Some(1));
        assert!(approx_eq(t12.thread_angle_deg.unwrap(), 60.0, 1e-6));
        assert!(approx_eq(t12.neck_length_mm.unwrap(), 0.6 * 25.4, 1e-5));

        // Heuristic fallback without T13 Spec: "Lollipop Endmill" MUST NOT match FlatEndmill!
        let t13 = prog.header.tool_hints.get(&13).unwrap();
        assert_eq!(t13.cutter_kind, Some(HeaderCutterKind::LollipopEndmill));

        // Inch cylindrical rotary stock + rotary clearance radius without double-scaling
        let inch_cyl_gcode = "\
( Stock:        Cyl(X) D=2.000in  L=4.000in in )
( Rotary 4th:   A-Axis (X) | Continuous | Clearance R=1.500in )
G90 G20 G54
S12000 M3
G0 X0 Y0 Z1.5 A0
G1 Z1.0 F20
M5
M30
";
        let cprog = parse_gcode(inch_cyl_gcode, &ParseOptions::default()).unwrap();
        assert!(matches!(
            cprog.header.stock_hint,
            Some(HeaderStockHint::Cylinder {
                axis_label: 'X',
                diameter_mm,
                length_mm,
            }) if approx_eq(diameter_mm, 2.0 * 25.4, 1e-6) && approx_eq(length_mm, 4.0 * 25.4, 1e-6)
        ));
        assert!(approx_eq(
            cprog
                .header
                .rotary_hint
                .as_ref()
                .and_then(|r| r.clearance_radius_mm)
                .unwrap(),
            1.5 * 25.4,
            1e-6
        ));
    }
}
