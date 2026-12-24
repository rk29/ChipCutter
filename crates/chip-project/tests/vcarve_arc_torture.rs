#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end Flat-Depth V-Carve Arc Torture Matrix:
//! Curved TrueType glyphs + biarc-fitted curved SVG artwork -> `chip-cam` flat-depth V-Carve ->
//! `chip-post` across `carvera`, `grbl`, `grblhal_atc`, and `linuxcnc` in both `G21` (mm) and
//! `G20` (inch) -> faithful GRBL 1.1 + Smoothieware `f32` firmware oracle -> `chip-gcode` strict
//! standalone backplot (0 errors, 0 arc warnings) -> `chip-sim` verification (0 rapid crashes).

use std::sync::atomic::AtomicBool;

use chip_cad::CadDocument;
use chip_cam::{
    ArcPlane, GeometrySelectionItem, Operation, OperationGenRequest, OperationKind, Setup,
    StockConfig, StrategyParams, WorkOffsetSlot, generate_operation_toolpath_with_rest,
};
use chip_gcode::{ParseDiagnosticKind, ParseOptions, ParseSeverity, parse_gcode};
use chip_math::{Aabb2, DVec3, DisplayUnit, MM_PER_INCH, ParamLength};
use chip_post::{
    OperationPostInput, PostStockSummary, PostUnits, SetupPostInput, post_process_setup,
    resolve_post_profile,
};
use chip_sim::{
    SetupSimulationInput, SimIssueKind, SimOperationInput, SimResolution, run_setup_simulation,
};
use chip_sketch::{
    SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchPlaneRef,
    SketchTextSpec, SvgImportOptions, import_svg_bytes,
};
use chip_tools::default_starter_tool_library;

const FIRMWARE_ANGULAR_WRAP_EPS_F32: f32 = 5e-7;

const CURVED_SVG_ARTWORK: &str = r##"
<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="50mm" viewBox="0 0 80 50">
  <path d="M 10,25 C 10,8 35,8 35,25 C 35,42 10,42 10,25 Z M 18,25 C 18,16 27,16 27,25 C 27,34 18,34 18,25 Z" fill="black"/>
  <path d="M 44,12 Q 58,4 70,15 C 76,22 68,36 56,38 Q 44,40 44,28 C 44,21 52,18 58,22 C 64,26 56,32 50,28 L 44,12 Z" fill="black"/>
</svg>
"##;

fn strip_comments(line: &str) -> String {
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

/// Faithful GRBL 1.1 + Smoothieware `f32` firmware oracle asserting zero Error 33 rejections,
/// zero `5e-7f` wraparound blowups, zero implicit 360° full circles, and strict XY containment.
fn verify_gcode_with_f32_firmware_oracle(
    gcode: &str,
    bounds_min_x: f64,
    bounds_max_x: f64,
    bounds_min_y: f64,
    bounds_max_y: f64,
    label: &str,
) -> usize {
    let mut unit_scale_f32 = 1.0_f32;
    let mut plane = ArcPlane::XY;
    let mut ijk_absolute = false;
    let mut motion_mode: Option<&'static str> = None;
    let mut pos_mm = [0.0_f32; 3];
    let mut has_pos = false;
    let mut arc_count = 0usize;

    for (idx, raw) in gcode.lines().enumerate() {
        let line_no = idx + 1;
        let clean = strip_comments(raw);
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
                _ => {}
            }
        }

        if x_w.is_none()
            && y_w.is_none()
            && z_w.is_none()
            && i_w.is_none()
            && j_w.is_none()
            && k_w.is_none()
        {
            continue;
        }

        let target_mm = [
            x_w.map_or(pos_mm[0], |v| v * unit_scale_f32),
            y_w.map_or(pos_mm[1], |v| v * unit_scale_f32),
            z_w.map_or(pos_mm[2], |v| v * unit_scale_f32),
        ];

        match motion_mode {
            Some("G0") | Some("G1") => {
                if has_pos && motion_mode == Some("G1") && target_mm[2] < -1e-3_f32 {
                    assert!(
                        f64::from(target_mm[0]) >= bounds_min_x
                            && f64::from(target_mm[0]) <= bounds_max_x
                            && f64::from(target_mm[1]) >= bounds_min_y
                            && f64::from(target_mm[1]) <= bounds_max_y,
                        "{label} line {line_no}: G1 cutting move {target_mm:?} exceeded bounds [{bounds_min_x:.2}..{bounds_max_x:.2}]x[{bounds_min_y:.2}..{bounds_max_y:.2}]: {trimmed}"
                    );
                }
                pos_mm = target_mm;
                has_pos = true;
            }
            Some("G2") | Some("G3") => {
                arc_count += 1;
                assert_eq!(plane, ArcPlane::XY, "{label} line {line_no}: expected G17");
                let is_cw = motion_mode == Some("G2");
                let dx = target_mm[0] - pos_mm[0];
                let dy = target_mm[1] - pos_mm[1];
                let (off_u, off_v) = if ijk_absolute {
                    let cu = i_w.map_or(pos_mm[0], |v| v * unit_scale_f32);
                    let cv = j_w.map_or(pos_mm[1], |v| v * unit_scale_f32);
                    (cu - pos_mm[0], cv - pos_mm[1])
                } else {
                    (
                        i_w.unwrap_or(0.0) * unit_scale_f32,
                        j_w.unwrap_or(0.0) * unit_scale_f32,
                    )
                };

                // GRBL 1.1 Error 33 check
                let r_start = off_u.hypot(off_v);
                assert!(
                    r_start > 1e-4_f32,
                    "{label} line {line_no}: zero-radius arc {trimmed}"
                );
                let rt_u = dx - off_u;
                let rt_v = dy - off_v;
                let r_end = rt_u.hypot(rt_v);
                let delta_r = (r_start - r_end).abs();
                assert!(
                    delta_r <= 0.005_f32,
                    "{label} line {line_no}: GRBL Error 33 mismatch delta_r={delta_r:.5} mm (r_start={r_start:.4}, r_end={r_end:.4}): {trimmed}"
                );

                // GRBL 1.1 mc_arc f32 angular travel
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

                // Smoothieware f32 angular travel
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

                assert!(
                    grbl_ang.abs() < std::f32::consts::TAU - 0.02_f32
                        && smoothie_ang.abs() < std::f32::consts::TAU - 0.02_f32,
                    "{label} line {line_no}: unexpected 360-deg crop-circle blowup (grbl={:.2}deg, smoothie={:.2}deg): {trimmed}",
                    grbl_ang.to_degrees(),
                    smoothie_ang.to_degrees()
                );

                let cx = pos_mm[0] + off_u;
                let cy = pos_mm[1] + off_v;
                let a0 = r_v.atan2(r_u);
                for s in 0..=12 {
                    let u = s as f32 / 12.0_f32;
                    let theta = a0 + grbl_ang * u;
                    let r_lerp = r_start + (r_end - r_start) * u;
                    let px = f64::from(cx + r_lerp * theta.cos());
                    let py = f64::from(cy + r_lerp * theta.sin());
                    assert!(
                        px >= bounds_min_x
                            && px <= bounds_max_x
                            && py >= bounds_min_y
                            && py <= bounds_max_y,
                        "{label} line {line_no}: arc sample ({px:.3}, {py:.3}) exceeded bounds [{bounds_min_x:.2}..{bounds_max_x:.2}]x[{bounds_min_y:.2}..{bounds_max_y:.2}]: {trimmed}"
                    );
                }

                pos_mm = target_mm;
                has_pos = true;
            }
            _ => {}
        }
    }

    arc_count
}

fn run_vcarve_post_torture_matrix(sketch: &SketchLayer, flat_depth_mm: f64, artwork_label: &str) {
    let starter = default_starter_tool_library();
    let vbit = &starter.tools[7]; // 6mm 60deg V-bit
    let cutter_radius = 0.5 * vbit.geometry.cutting_diameter_mm();

    let mut setup = Setup::new("setup_vc", "V-Carve Torture", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(10.0),
        side_neg_x: ParamLength::from_mm(10.0),
        side_pos_y: ParamLength::from_mm(10.0),
        side_neg_y: ParamLength::from_mm(10.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    let empty_cad = CadDocument::empty();
    let resolved = setup
        .resolve_with_sketches(
            &empty_cad,
            std::slice::from_ref(sketch),
            DisplayUnit::Millimeter,
        )
        .unwrap();

    let mut op = Operation::new("vc_torture", artwork_label, OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    for reg in &sketch.regions {
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sketch.id.clone(),
            region_id: reg.id.clone(),
        });
    }
    if let Some(StrategyParams::VCarve(ref mut vp)) = op.strategy {
        vp.flat_depth = Some(ParamLength::from_mm(flat_depth_mm));
    }

    let cancel = AtomicBool::new(false);
    let req = OperationGenRequest {
        doc: &empty_cad,
        sketches: std::slice::from_ref(sketch),
        setup: &resolved,
        op: &op,
        tool: vbit,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    };
    let tp = generate_operation_toolpath_with_rest(&req).unwrap();

    let mut art_box = Aabb2::EMPTY;
    for reg in &sketch.regions {
        let local_bb = reg.outer_ccw.exact_aabb();
        for p in [
            DVec3::new(local_bb.min.x, local_bb.min.y, 0.0),
            DVec3::new(local_bb.max.x, local_bb.max.y, 0.0),
        ] {
            let wcs = resolved.frame.world_to_local_point(p);
            art_box.extend_point(chip_math::DVec2::new(wcs.x, wcs.y));
        }
    }
    let min_x = art_box.min.x - cutter_radius - 0.5;
    let max_x = art_box.max.x + cutter_radius + 0.5;
    let min_y = art_box.min.y - cutter_radius - 0.5;
    let max_y = art_box.max.y + cutter_radius + 0.5;

    let stock_size = resolved.stock.aabb_wcs().max - resolved.stock.aabb_wcs().min;
    let post_input = SetupPostInput {
        project_name: artwork_label,
        setup_name: &setup.name,
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(stock_size.x, stock_size.y, stock_size.z),
        },
        clearance_z_wcs: 10.0,
        retract_z_wcs: 5.0,
        rotary: None,
        fixture_datum: None,
        operations: vec![OperationPostInput {
            op_name: artwork_label,
            tool: vbit,
            toolpath: &tp,
        }],
    };

    for (dialect, expect_g91_1) in [
        ("carvera", false),
        ("grbl", false),
        ("grblhal_atc", true),
        ("linuxcnc", true),
    ] {
        for units in [PostUnits::Mm, PostUnits::Inch] {
            let mut profile = resolve_post_profile(dialect, None).unwrap();
            profile.units = units;
            let files = post_process_setup(&post_input, &profile, "vcarve_torture").unwrap();
            assert_eq!(files.len(), 1);
            let gcode = &files[0].content;
            let case_lbl = format!("{artwork_label} [{dialect}/{units:?}]");

            // 1. Dialect G91.1 header verification
            let has_g91_1 = gcode
                .lines()
                .any(|l| l.split_whitespace().any(|w| w == "G91.1"));
            assert_eq!(
                has_g91_1, expect_g91_1,
                "{case_lbl}: G91.1 header mismatch (expected={expect_g91_1}, actual={has_g91_1})"
            );

            // 2. Faithful GRBL 1.1 + Smoothieware f32 firmware oracle
            let _arc_count =
                verify_gcode_with_f32_firmware_oracle(gcode, min_x, max_x, min_y, max_y, &case_lbl);

            // 3. Strict standalone `chip-gcode` backplot audit (zero errors, zero arc warnings!)
            let parsed = parse_gcode(gcode, &ParseOptions::default()).unwrap();
            assert!(
                !parsed.has_errors(),
                "{case_lbl}: backplot parse errors: {:?}",
                parsed.diagnostics
            );
            let arc_warnings: Vec<_> = parsed
                .diagnostics
                .iter()
                .filter(|d| {
                    d.severity == ParseSeverity::Warning
                        && d.kind == ParseDiagnosticKind::MalformedArc
                })
                .collect();
            assert!(
                arc_warnings.is_empty(),
                "{case_lbl}: backplot emitted arc warnings: {arc_warnings:?}"
            );

            // 4. `chip-sim` verification directly on the backplotted G-code toolpath (for metric)
            if units == PostUnits::Mm {
                assert!(!parsed.sections.is_empty());
                let bp_tp = &parsed.sections[0].toolpath;
                let sim_ops = [SimOperationInput {
                    op_id: &op.id,
                    op_name: &op.name,
                    tool: vbit,
                    fallback_spindle_rpm: 18_000.0,
                    intentional_edge_break_mm: 0.0,
                    toolpath: bp_tp,
                    source_provenance: None,
                }];
                let mut sim_in = SetupSimulationInput::new(&empty_cad, &resolved, &sim_ops);
                sim_in.resolution = SimResolution::Standard;
                let sim = run_setup_simulation(&sim_in).unwrap();
                let rapid_crashes: Vec<_> = sim
                    .diagnostics
                    .iter()
                    .filter(|d| d.kind == SimIssueKind::RapidIntoStock)
                    .collect();
                assert!(
                    rapid_crashes.is_empty(),
                    "{case_lbl}: chip-sim rapid crash on backplotted G-code: {rapid_crashes:?}"
                );
                assert!(
                    sim.removed_volume_mm3 > 1.0,
                    "{case_lbl}: expected positive carved material volume"
                );
            }
        }
    }
}

#[test]
fn flat_depth_vcarve_curved_ttf_glyphs_pass_4_dialects_x_2_units_oracle_backplot_and_sim() {
    let mut sketch = SketchLayer::new("sk_ttf_post", "Curved TTF Glyphs", "setup_vc");
    sketch.entities.push(SketchEntityEntry {
        id: "txt_1".to_string(),
        name: "Curved TTF".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CO8S".to_string(),
            font: SketchFontSource::BuiltinSansBold,
            cap_height: ParamLength::from_mm(22.0),
            ..SketchTextSpec::default()
        }),
    });
    sketch.rebuild_regions(None);
    assert!(!sketch.regions.is_empty());

    run_vcarve_post_torture_matrix(&sketch, 2.0, "TTF_CO8S");
}

#[test]
fn flat_depth_vcarve_biarc_svg_curves_pass_4_dialects_x_2_units_oracle_backplot_and_sim() {
    let mut report =
        import_svg_bytes(CURVED_SVG_ARTWORK.as_bytes(), &SvgImportOptions::default()).unwrap();
    report.sketch.id = "sk_svg_post".to_string();
    report.sketch.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_vc".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    report.sketch.rebuild_regions(None);
    assert!(!report.sketch.regions.is_empty());

    run_vcarve_post_torture_matrix(&report.sketch, 1.8, "SVG_Biarc");
}

#[test]
fn two_stage_flat_depth_vcarve_with_clearing_tool_passes_4_dialects_x_2_units() {
    let starter = default_starter_tool_library();
    let clear_flat = &starter.tools[2]; // 1/8" flat endmill (Stage 1 helical ramps + pocket)
    let vbit = &starter.tools[7]; // 6mm 60deg V-bit (Stage 2 bevels + corners)
    let max_cutter_r = 0.5
        * clear_flat
            .geometry
            .cutting_diameter_mm()
            .max(vbit.geometry.cutting_diameter_mm());

    let mut sketch = SketchLayer::new("sk_ttf_2stage", "Two-Stage TTF", "setup_vc2");
    sketch.entities.push(SketchEntityEntry {
        id: "txt_2s".to_string(),
        name: "Wide Curved O".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "OS".to_string(),
            font: SketchFontSource::BuiltinSansBold,
            cap_height: ParamLength::from_mm(45.0),
            ..SketchTextSpec::default()
        }),
    });
    sketch.rebuild_regions(None);
    assert!(!sketch.regions.is_empty());

    let mut setup = Setup::new("setup_vc2", "Two-Stage V-Carve", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(10.0),
        side_neg_x: ParamLength::from_mm(10.0),
        side_pos_y: ParamLength::from_mm(10.0),
        side_neg_y: ParamLength::from_mm(10.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let empty_cad = CadDocument::empty();
    let resolved = setup
        .resolve_with_sketches(
            &empty_cad,
            std::slice::from_ref(&sketch),
            DisplayUnit::Millimeter,
        )
        .unwrap();

    let mut op = Operation::new("vc_2s", "Two-Stage Curved OS", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    for reg in &sketch.regions {
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sketch.id.clone(),
            region_id: reg.id.clone(),
        });
    }
    if let Some(StrategyParams::VCarve(ref mut vp)) = op.strategy {
        vp.flat_depth = Some(ParamLength::from_mm(2.0));
        vp.clearing_tool_id = Some(clear_flat.id.clone());
    }

    let cancel = AtomicBool::new(false);
    let req = OperationGenRequest {
        doc: &empty_cad,
        sketches: std::slice::from_ref(&sketch),
        setup: &resolved,
        op: &op,
        tool: vbit,
        clearing_tool: Some(clear_flat),
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    };
    let tp = generate_operation_toolpath_with_rest(&req).unwrap();
    let stage1 = tp
        .clearing_stage
        .as_ref()
        .expect("expected Stage 1 flat clearing sub-toolpath on 45mm OS");

    let mut art_box = Aabb2::EMPTY;
    for reg in &sketch.regions {
        let local_bb = reg.outer_ccw.exact_aabb();
        for p in [
            DVec3::new(local_bb.min.x, local_bb.min.y, 0.0),
            DVec3::new(local_bb.max.x, local_bb.max.y, 0.0),
        ] {
            let wcs = resolved.frame.world_to_local_point(p);
            art_box.extend_point(chip_math::DVec2::new(wcs.x, wcs.y));
        }
    }
    let min_x = art_box.min.x - max_cutter_r - 0.5;
    let max_x = art_box.max.x + max_cutter_r + 0.5;
    let min_y = art_box.min.y - max_cutter_r - 0.5;
    let max_y = art_box.max.y + max_cutter_r + 0.5;
    let stock_size = resolved.stock.aabb_wcs().max - resolved.stock.aabb_wcs().min;

    let post_input = SetupPostInput {
        project_name: "Two-Stage VCarve",
        setup_name: &setup.name,
        wcs_slot: WorkOffsetSlot::G54,
        wcs_origin_description: "Stock Top Front-Left".to_string(),
        stock: PostStockSummary::Box {
            size_mm: DVec3::new(stock_size.x, stock_size.y, stock_size.z),
        },
        clearance_z_wcs: 10.0,
        retract_z_wcs: 5.0,
        rotary: None,
        fixture_datum: None,
        operations: vec![
            OperationPostInput {
                op_name: "Stage 1 Clear",
                tool: clear_flat,
                toolpath: &stage1.toolpath,
            },
            OperationPostInput {
                op_name: "Stage 2 V-Bit",
                tool: vbit,
                toolpath: &tp,
            },
        ],
    };

    for dialect in ["carvera", "grbl", "grblhal_atc", "linuxcnc"] {
        for units in [PostUnits::Mm, PostUnits::Inch] {
            let mut profile = resolve_post_profile(dialect, None).unwrap();
            profile.units = units;
            let files = post_process_setup(&post_input, &profile, "vcarve_2stage").unwrap();
            assert!(!files.is_empty());
            for f in &files {
                let lbl = format!("TwoStage [{dialect}/{units:?}/{}]", f.filename);
                verify_gcode_with_f32_firmware_oracle(&f.content, min_x, max_x, min_y, max_y, &lbl);
                let parsed = parse_gcode(&f.content, &ParseOptions::default()).unwrap();
                assert!(
                    !parsed.has_errors(),
                    "{lbl}: backplot errors: {:?}",
                    parsed.diagnostics
                );
                let arc_warnings: Vec<_> = parsed
                    .diagnostics
                    .iter()
                    .filter(|d| {
                        d.severity == ParseSeverity::Warning
                            && d.kind == ParseDiagnosticKind::MalformedArc
                    })
                    .collect();
                assert!(
                    arc_warnings.is_empty(),
                    "{lbl}: backplot arc warnings: {arc_warnings:?}"
                );
            }
        }
    }
}
