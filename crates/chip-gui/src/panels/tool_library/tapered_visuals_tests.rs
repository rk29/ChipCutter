#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Geometric parity tests across all 11 `CutterGeometry` variants (2D schematic & 3D mesh vs
//! `AnalyticCutterEnvelope`) plus 10-frame headless egui layout stability and zero-exotic-glyph
//! checks for Tool Library, Project Tool Inspector, Backplot Inspector, and Operation Inspector.

use std::sync::Arc;

use chip_cam::{Deburr3DParams, Operation, OperationKind, Setup, WorkOffsetSlot};
use chip_math::DisplayUnit;
use chip_project::{BackplotRequest, BackplotToolBinding, ProjectDocument, run_gcode_backplot};
use chip_tools::{
    AnalyticCutterEnvelope, CoolantMode, CutterGeometry, ProfileZone, SpindleDirection, Tool,
    ToolId, ToolLibrary, default_starter_tool_library, starter_undercut_tools,
};

use super::{
    ToolLibraryEditorState, ToolLibraryTabHeaderCtx, build_schematic_zone_polygons,
    canonical_2d_schematic_stations_mm,
};
use crate::{
    app::backplot::BackplotSessionState,
    panels::{
        backplot_inspector::show_backplot_inspector,
        operation_inspector::{
            passes_tab::deburr3d_card::collect_deburr3d_banners,
            tool_tab::{ToolTabCtx, show_tool_tab},
        },
        project_tool_inspector::{ProjectToolInspectorCtx, show_project_tool_inspector},
    },
    theme::{AppTheme, apply_theme},
    viewport::build_cutter_assembly_mesh,
    widgets::BannerKind,
};

const FORBIDDEN_GLYPHS: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓'];

fn collect_texts_and_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

fn assert_no_forbidden_glyphs(texts: &[(String, egui::Rect)], context: &str) {
    for (txt, _) in texts {
        for &g in FORBIDDEN_GLYPHS {
            assert!(
                !txt.contains(g),
                "{context}: rendered forbidden exotic glyph '{g}' in text {txt:?}"
            );
        }
    }
}

fn bounding_rect_of_texts(texts: &[(String, egui::Rect)]) -> egui::Rect {
    let mut r = egui::Rect::NOTHING;
    for (_, rect) in texts {
        if rect.is_finite() {
            r = r.union(*rect);
        }
    }
    r
}

fn rect_drift_px(a: egui::Rect, b: egui::Rect) -> f32 {
    (a.min.x - b.min.x)
        .abs()
        .max((a.min.y - b.min.y).abs())
        .max((a.max.x - b.max.x).abs())
        .max((a.max.y - b.max.y).abs())
}

fn click_events(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn make_tool(id: &str, tool_number: u32, name: &str, stickout: f64, geom: CutterGeometry) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: name.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: stickout,
        geometry: geom,
        presets: Vec::new(),
    }
}

fn carvera_t27_vbit() -> Tool {
    make_tool(
        "carvera_t27",
        27,
        "T27 20deg 0.1mm V-Bit",
        20.0,
        CutterGeometry::ChamferMill {
            diameter_mm: 3.175,
            tip_diameter_mm: 0.1,
            included_angle_deg: 20.0,
            flute_length_mm: 12.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 1,
        },
    )
}

fn flute_capped_20deg_vbit() -> Tool {
    make_tool(
        "vbit_20_capped",
        29,
        "20deg 0.1mm Short-Flute V-Bit",
        18.0,
        CutterGeometry::ChamferMill {
            diameter_mm: 3.175,
            tip_diameter_mm: 0.1,
            included_angle_deg: 20.0,
            flute_length_mm: 3.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 1,
        },
    )
}

fn carvera_t28_tapered_ball() -> Tool {
    make_tool(
        "carvera_t28",
        28,
        "T28 R0.5 5deg Tapered Ball",
        22.0,
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
    )
}

/// Evaluates the linearly interpolated outer radius `r(z)` of an ordered `(r, z)` cutting profile.
fn interpolate_profile_radius_at_z(pts: &[(f64, f64)], z: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for seg in pts.windows(2) {
        let (r0, z0) = seg[0];
        let (r1, z1) = seg[1];
        let zlo = z0.min(z1);
        let zhi = z0.max(z1);
        if z < zlo - 1e-6 || z > zhi + 1e-6 {
            continue;
        }
        let r_cand = if (z1 - z0).abs() <= 1e-9 {
            r0.max(r1)
        } else {
            let t = ((z - z0) / (z1 - z0)).clamp(0.0, 1.0);
            r0 + t * (r1 - r0)
        };
        best = Some(best.map_or(r_cand, |prev| prev.max(r_cand)));
    }
    best
}

/// Evaluates the outer cutting radius at height `z` directly from a 3D `SimToolMesh` by intersecting
/// all gold cutting-zone triangles with the horizontal plane `Z = z`.
fn mesh_cutting_radius_at_z(mesh: &crate::SimToolMesh, z: f64) -> Option<f64> {
    let cutting_color = [0.94_f32, 0.75, 0.24, 1.0];
    let mut max_r: Option<f64> = None;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let v0 = &mesh.vertices[tri[0] as usize];
        let v1 = &mesh.vertices[tri[1] as usize];
        let v2 = &mesh.vertices[tri[2] as usize];
        if v0.color_rgba != cutting_color {
            continue;
        }
        let verts = [v0, v1, v2];
        for edge in [(0, 1), (1, 2), (2, 0)] {
            let a = verts[edge.0];
            let b = verts[edge.1];
            let za = f64::from(a.pos_mm[2]);
            let zb = f64::from(b.pos_mm[2]);
            let zlo = za.min(zb);
            let zhi = za.max(zb);
            if z < zlo - 1e-5 || z > zhi + 1e-5 {
                continue;
            }
            let r = if (zb - za).abs() <= 1e-7 {
                f64::from(a.pos_mm[0])
                    .hypot(f64::from(a.pos_mm[1]))
                    .max(f64::from(b.pos_mm[0]).hypot(f64::from(b.pos_mm[1])))
            } else {
                let t = ((z - za) / (zb - za)).clamp(0.0, 1.0);
                let x =
                    f64::from(a.pos_mm[0]) + t * (f64::from(b.pos_mm[0]) - f64::from(a.pos_mm[0]));
                let y =
                    f64::from(a.pos_mm[1]) + t * (f64::from(b.pos_mm[1]) - f64::from(a.pos_mm[1]));
                x.hypot(y)
            };
            max_r = Some(max_r.map_or(r, |prev| prev.max(r)));
        }
    }
    max_r
}

#[test]
fn all_eleven_cutter_variants_2d_schematic_and_3d_mesh_match_analytic_envelope_within_0_01_mm() {
    let mut catalog = default_starter_tool_library().tools;
    catalog.extend(starter_undercut_tools());
    let t27 = carvera_t27_vbit();
    let t27_capped = flute_capped_20deg_vbit();
    let t28 = carvera_t28_tapered_ball();
    catalog.push(t27.clone());
    catalog.push(t27_capped.clone());
    catalog.push(t28.clone());

    let mut seen_kinds = std::collections::BTreeSet::new();
    let mut worst_2d_err_mm = 0.0_f64;
    let mut worst_3d_err_mm = 0.0_f64;

    for tool in &catalog {
        seen_kinds.insert(tool.geometry.kind_label());
        let env = AnalyticCutterEnvelope::from_geometry(&tool.geometry);

        // 1. Canonical 2D schematic stations & mirrored polygons
        let stations = canonical_2d_schematic_stations_mm(tool);
        let polys = build_schematic_zone_polygons(tool);
        assert!(
            !stations.is_empty() && !polys.is_empty(),
            "'{}' must emit non-empty 2D schematic stations and zone polygons",
            tool.name
        );

        let cutting_pts: Vec<(f64, f64)> = stations
            .iter()
            .filter(|s| s.zone == ProfileZone::Cutting)
            .map(|s| (s.r_mm, s.z_mm))
            .collect();
        assert!(
            cutting_pts.len() >= 2,
            "'{}' must have >= 2 cutting stations",
            tool.name
        );

        // Verify left/right mirror symmetry on every zone polygon
        for (zone, poly) in &polys {
            let max_pos_x = poly.iter().map(|&(x, _)| x).fold(0.0_f64, f64::max);
            let min_neg_x = poly.iter().map(|&(x, _)| x).fold(0.0_f64, f64::min);
            assert!(
                (max_pos_x + min_neg_x).abs() <= 1e-6,
                "'{}' zone {zone:?} polygon is asymmetric: max_x={max_pos_x}, min_x={min_neg_x}",
                tool.name
            );
        }

        // 2. Canonical 3D viewport cutter mesh
        let mesh = build_cutter_assembly_mesh(tool, 32, false);
        let head_top_z = cutting_pts.iter().map(|&(_, z)| z).fold(0.0_f64, f64::max);

        // Sample 64 axial heights across the cutting zone `[0, head_top_z]` and verify BOTH 2D
        // schematic silhouette and 3D revolved mesh match `AnalyticCutterEnvelope::cutting_radius_at_dz`
        // within <= 0.01 mm!
        for k in 0..=64 {
            let z = head_top_z * (k as f64 / 64.0);
            let expected = env.cutting_radius_at_dz(z).unwrap();

            let r_2d = interpolate_profile_radius_at_z(&cutting_pts, z).unwrap_or_else(|| {
                panic!(
                    "'{}': 2D schematic missing cutting radius at z={z:.4}",
                    tool.name
                )
            });
            let err_2d = (r_2d - expected).abs();
            worst_2d_err_mm = worst_2d_err_mm.max(err_2d);
            assert!(
                err_2d <= 0.01,
                "'{}': 2D schematic radius mismatch at z={z:.4}: got {r_2d:.4}, expected {expected:.4} (err={err_2d:.4} mm)",
                tool.name
            );

            let r_3d = mesh_cutting_radius_at_z(&mesh, z).unwrap_or_else(|| {
                panic!(
                    "'{}': 3D mesh missing cutting radius at z={z:.4}",
                    tool.name
                )
            });
            let err_3d = (r_3d - expected).abs();
            worst_3d_err_mm = worst_3d_err_mm.max(err_3d);
            assert!(
                err_3d <= 0.01,
                "'{}': 3D mesh radius mismatch at z={z:.4}: got {r_3d:.4}, expected {expected:.4} (err={err_3d:.4} mm)",
                tool.name
            );
        }
    }

    assert_eq!(
        seen_kinds.len(),
        11,
        "must cover all 11 CutterGeometry variants"
    );
    assert!(worst_2d_err_mm <= 0.01);
    assert!(worst_3d_err_mm <= 0.01);

    // Explicit physical quantitative checks for T27 (20 deg V-bit) & T28 (5 deg tapered ball):
    let expected_t27_z3 = 0.05 + 3.0 * 10.0_f64.to_radians().tan(); // ~0.57898 mm
    let t27_2d_pts: Vec<(f64, f64)> = canonical_2d_schematic_stations_mm(&t27)
        .into_iter()
        .filter(|s| s.zone == ProfileZone::Cutting)
        .map(|s| (s.r_mm, s.z_mm))
        .collect();
    let t27_2d_r3 = interpolate_profile_radius_at_z(&t27_2d_pts, 3.0).unwrap();
    let t27_3d_r3 =
        mesh_cutting_radius_at_z(&build_cutter_assembly_mesh(&t27, 32, false), 3.0).unwrap();
    assert!(
        (t27_2d_r3 - expected_t27_z3).abs() < 0.002 && t27_2d_r3 < 0.65,
        "T27 2D schematic radius at z=3mm must be ~0.579 mm (not 90 deg 3.05 mm), got {t27_2d_r3:.4}"
    );
    assert!(
        (t27_3d_r3 - expected_t27_z3).abs() < 0.002 && t27_3d_r3 < 0.65,
        "T27 3D mesh radius at z=3mm must be ~0.579 mm (not 90 deg 3.05 mm), got {t27_3d_r3:.4}"
    );

    // Flute-capped 20 deg V-bit (flute_length = 3.0 mm) max cutting radius is ~0.579 mm
    let capped_2d_max_r = canonical_2d_schematic_stations_mm(&t27_capped)
        .into_iter()
        .filter(|s| s.zone == ProfileZone::Cutting)
        .map(|s| s.r_mm)
        .fold(0.0_f64, f64::max);
    assert!(
        (capped_2d_max_r - expected_t27_z3).abs() < 0.002,
        "Flute-capped 20 deg V-bit 2D max cutting radius {capped_2d_max_r:.4} != {expected_t27_z3:.4}"
    );

    // T28 (5 deg tapered ball nose, R0.5 mm) radius at z=6.0 mm is ~0.983 mm (> 0.500 mm straight ball)
    let (r_tan, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(1.0, 5.0);
    let expected_t28_z6 = r_tan + (6.0 - z_tan) * 5.0_f64.to_radians().tan(); // ~0.98310 mm
    let t28_2d_pts: Vec<(f64, f64)> = canonical_2d_schematic_stations_mm(&t28)
        .into_iter()
        .filter(|s| s.zone == ProfileZone::Cutting)
        .map(|s| (s.r_mm, s.z_mm))
        .collect();
    let t28_2d_r6 = interpolate_profile_radius_at_z(&t28_2d_pts, 6.0).unwrap();
    let t28_3d_r6 =
        mesh_cutting_radius_at_z(&build_cutter_assembly_mesh(&t28, 32, false), 6.0).unwrap();
    assert!(
        (t28_2d_r6 - expected_t28_z6).abs() < 0.002 && t28_2d_r6 > 0.90,
        "T28 2D schematic radius at z=6mm must be ~0.983 mm, got {t28_2d_r6:.4}"
    );
    assert!(
        (t28_3d_r6 - expected_t28_z6).abs() < 0.002 && t28_3d_r6 > 0.90,
        "T28 3D mesh radius at z=6mm must be ~0.983 mm, got {t28_3d_r6:.4}"
    );
}

#[test]
fn tool_library_tapered_ball_and_narrow_chamfer_10_frame_stability_and_zero_exotic_glyphs() {
    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);

        let mut lib = default_starter_tool_library();
        let tb_idx = lib.tools.len();
        lib.tools.push(carvera_t28_tapered_ball());
        let v20_idx = lib.tools.len();
        lib.tools.push(carvera_t27_vbit());

        let mut editor = ToolLibraryEditorState::new();
        let mut session =
            chip_project::ProjectSession::new(ProjectDocument::new("tapered_tl_stability"));
        let mut logs = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 900.0),
            )),
            ..Default::default()
        };

        for (idx, expected_kind, expected_row) in [
            (tb_idx, "Tapered Ball Endmill", "Upper Dia (Derived)"),
            (v20_idx, "Chamfer / Spot Mill", "Included Angle"),
        ] {
            editor.selected_tool_idx = idx;
            // Warm up 2 frames for initial layout settlement
            for _ in 0..2 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = editor.show_tab_ui(
                            ui,
                            &mut lib,
                            &mut session,
                            &mut logs,
                            None,
                            ToolLibraryTabHeaderCtx::default(),
                        );
                    });
                });
                out.textures_delta.clear();
            }

            let mut baseline: Option<egui::Rect> = None;
            let mut max_drift = 0.0_f32;
            for frame in 0..10 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = editor.show_tab_ui(
                            ui,
                            &mut lib,
                            &mut session,
                            &mut logs,
                            None,
                            ToolLibraryTabHeaderCtx::default(),
                        );
                    });
                });
                out.textures_delta.clear();
                let texts = collect_texts_and_rects(&out.shapes);
                assert_no_forbidden_glyphs(
                    &texts,
                    &format!("ToolLibrary/{theme:?}/{expected_kind}"),
                );
                if frame == 0 {
                    assert!(
                        texts.iter().any(|(t, _)| t == expected_kind),
                        "expected '{expected_kind}' in Tool Library"
                    );
                    assert!(
                        texts.iter().any(|(t, _)| t == expected_row),
                        "expected '{expected_row}' in Tool Library"
                    );
                    assert!(
                        texts.iter().any(|(t, _)| t == "Geometry Valid"),
                        "expected 'Geometry Valid' for '{expected_kind}'"
                    );
                }
                let bbox = bounding_rect_of_texts(&texts);
                if let Some(base) = baseline {
                    max_drift = max_drift.max(rect_drift_px(base, bbox));
                } else {
                    baseline = Some(bbox);
                }
            }
            assert!(
                max_drift <= 1.0,
                "ToolLibrary ({theme:?}, {expected_kind}) drifted {max_drift:.2} px over 10 frames (> 1.0 px)"
            );
        }

        // Verify narrow 5.0 deg ChamferMill is preserved without clamping
        if let CutterGeometry::ChamferMill {
            included_angle_deg, ..
        } = &mut lib.tools[v20_idx].geometry
        {
            *included_angle_deg = 5.0;
        }
        editor.selected_tool_idx = v20_idx;
        let mut out = ctx.run_ui(input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = editor.show_tab_ui(
                    ui,
                    &mut lib,
                    &mut session,
                    &mut logs,
                    None,
                    ToolLibraryTabHeaderCtx::default(),
                );
            });
        });
        out.textures_delta.clear();
        match lib.tools[v20_idx].geometry {
            CutterGeometry::ChamferMill {
                included_angle_deg, ..
            } => assert!(
                (included_angle_deg - 5.0).abs() < 1e-6,
                "5.0 deg ChamferMill must not be clamped to 10 deg; got {included_angle_deg}"
            ),
            _ => panic!("expected ChamferMill"),
        }

        let mut frame_time = 1.0_f64;
        let mut next_input = |events: Vec<egui::Event>| {
            frame_time += 0.25;
            egui::RawInput {
                time: Some(frame_time),
                events,
                ..input.clone()
            }
        };

        // Drive "+ New Cutter" -> Cutter Type ComboBox -> "Tapered Ball Endmill" via real egui clicks
        let mut pump = |events: Vec<egui::Event>,
                        ed: &mut ToolLibraryEditorState,
                        lib: &mut ToolLibrary,
                        session: &mut chip_project::ProjectSession,
                        logs: &mut Vec<String>| {
            let mut out = ctx.run_ui(next_input(events), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = ed.show_tab_ui(
                        ui,
                        lib,
                        session,
                        logs,
                        None,
                        ToolLibraryTabHeaderCtx::default(),
                    );
                });
            });
            out.textures_delta.clear();
            out
        };

        let out_cur = pump(Vec::new(), &mut editor, &mut lib, &mut session, &mut logs);
        let new_btn_pos = collect_texts_and_rects(&out_cur.shapes)
            .into_iter()
            .find(|(t, _)| t == "+ New Cutter")
            .expect("expected '+ New Cutter' button")
            .1
            .center();
        let _ = pump(
            click_events(new_btn_pos),
            &mut editor,
            &mut lib,
            &mut session,
            &mut logs,
        );
        let out_settle = pump(Vec::new(), &mut editor, &mut lib, &mut session, &mut logs);
        let kind_cb_pos = collect_texts_and_rects(&out_settle.shapes)
            .into_iter()
            .find(|(t, _)| t == "Flat Endmill")
            .expect("new cutter must default to 'Flat Endmill'")
            .1
            .center();
        let _ = pump(
            click_events(kind_cb_pos),
            &mut editor,
            &mut lib,
            &mut session,
            &mut logs,
        );
        let out_cb = pump(Vec::new(), &mut editor, &mut lib, &mut session, &mut logs);
        let tb_choice_pos = collect_texts_and_rects(&out_cb.shapes)
            .into_iter()
            .find(|(t, _)| t == "Tapered Ball Endmill")
            .expect("Cutter Type dropdown must list 'Tapered Ball Endmill'")
            .1
            .center();
        let _ = pump(
            click_events(tb_choice_pos),
            &mut editor,
            &mut lib,
            &mut session,
            &mut logs,
        );
        let created = &lib.tools[editor.selected_tool_idx];
        assert!(
            matches!(created.geometry, CutterGeometry::TaperedBallEndmill { .. }),
            "switching Cutter Type must create TaperedBallEndmill, got {:?}",
            created.geometry
        );
        assert!(
            created.validate().is_ok(),
            "newly switched TaperedBallEndmill must validate cleanly: {:?}",
            created.validate()
        );
    }
}

#[test]
fn project_tool_inspector_tapered_ball_and_chamfer_10_frame_stability() {
    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let global_tools = default_starter_tool_library();
        let mut project = ProjectDocument::new("pti_tapered");
        project.tools = vec![carvera_t28_tapered_ball(), carvera_t27_vbit()];

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(380.0, 900.0),
            )),
            ..Default::default()
        };

        for (tool_idx, expected_labels) in [
            (
                0usize,
                vec![
                    "Tapered Ball",
                    "Tip Diameter",
                    "Taper Angle (Per Side)",
                    "Upper Dia (Derived)",
                ],
            ),
            (1usize, vec!["Tip Diameter", "Included Angle"]),
        ] {
            for _ in 0..2 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_project_tool_inspector(
                            ui,
                            ProjectToolInspectorCtx {
                                project: &project,
                                global_tools: &global_tools,
                                tool_idx,
                            },
                        );
                    });
                });
                out.textures_delta.clear();
            }

            let mut baseline: Option<egui::Rect> = None;
            let mut max_drift = 0.0_f32;
            for frame in 0..10 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_project_tool_inspector(
                            ui,
                            ProjectToolInspectorCtx {
                                project: &project,
                                global_tools: &global_tools,
                                tool_idx,
                            },
                        );
                    });
                });
                out.textures_delta.clear();
                let texts = collect_texts_and_rects(&out.shapes);
                assert_no_forbidden_glyphs(
                    &texts,
                    &format!("ProjectToolInspector/{theme:?}/{tool_idx}"),
                );
                if frame == 0 {
                    for lbl in &expected_labels {
                        assert!(
                            texts.iter().any(|(t, _)| t == lbl),
                            "Project Tool Inspector missing '{lbl}' for tool_idx={tool_idx}"
                        );
                    }
                }
                let bbox = bounding_rect_of_texts(&texts);
                if let Some(base) = baseline {
                    max_drift = max_drift.max(rect_drift_px(base, bbox));
                } else {
                    baseline = Some(bbox);
                }
            }
            assert!(
                max_drift <= 1.0,
                "ProjectToolInspector ({theme:?}, idx={tool_idx}) drifted {max_drift:.2} px over 10 frames"
            );
        }
    }
}

#[test]
fn backplot_inspector_preserves_tapered_and_narrow_chamfer_angles_with_10_frame_stability() {
    let gcode = "\
(T1 20deg 0.1mm V-Bit)\n\
G21 G90 G17 G54\n\
T1 M6\n\
S12000 M3\n\
G0 X0 Y0 Z10\n\
G1 Z-1.0 F200\n\
G1 X20 Y0 F500\n\
G0 Z10\n\
M30\n";
    let mut req = BackplotRequest::new(gcode.to_string());
    req.tool_overrides.insert(
        1,
        BackplotToolBinding::Spec {
            diameter_mm: 3.175,
            flute_length_mm: Some(12.0),
            stickout_length_mm: Some(20.0),
            shank_diameter_mm: Some(3.175),
            corner_radius_mm: None,
            is_ball: false,
            is_tapered_ball: false,
            is_drill: false,
            is_chamfer: true,
            tip_diameter_mm: Some(0.1),
            included_angle_deg: Some(20.0),
            taper_angle_deg: None,
            name: Some("T1 20deg V-Bit".to_string()),
        },
    );
    let report = run_gcode_backplot(&req).expect("backplot report must succeed");
    let report_arc = Arc::new(report);
    let global_tools = default_starter_tool_library();

    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut bp = BackplotSessionState::new(
            #[cfg(feature = "gpu-compute")]
            None,
        );
        bp.source_label = "engrave_20deg.nc".to_string();
        bp.last_report = Some(Arc::clone(&report_arc));

        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(380.0, 1200.0),
            )),
            ..Default::default()
        };

        // 1. Render initial 20 deg ChamferMill and check controls & 10-frame stability
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
                });
            });
            out.textures_delta.clear();
        }
        let mut base_chamfer: Option<egui::Rect> = None;
        let mut drift_chamfer = 0.0_f32;
        for frame in 0..10 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
                });
            });
            out.textures_delta.clear();
            let texts = collect_texts_and_rects(&out.shapes);
            assert_no_forbidden_glyphs(&texts, &format!("BackplotInspector/Chamfer/{theme:?}"));
            if frame == 0 {
                assert!(texts.iter().any(|(t, _)| t == "Chamfer"));
                assert!(texts.iter().any(|(t, _)| t == "Tip Dia (mm):"));
                assert!(texts.iter().any(|(t, _)| t == "Angle (deg):"));
                assert!(
                    texts.iter().any(|(t, _)| t == "20.0" || t == "20"),
                    "Backplot Inspector must show preserved 20 deg angle, texts={:?}",
                    texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>()
                );
            }
            let bbox = bounding_rect_of_texts(&texts);
            if let Some(b) = base_chamfer {
                drift_chamfer = drift_chamfer.max(rect_drift_px(b, bbox));
            } else {
                base_chamfer = Some(bbox);
            }
        }
        assert!(
            drift_chamfer <= 1.0,
            "BackplotInspector Chamfer ({theme:?}) drifted {drift_chamfer:.2} px over 10 frames"
        );

        // 1b. Edit Flute (mm) via real egui click + keyboard commit on the 20 deg Chamfer row
        // and confirm `included_angle_deg = 20.0` and `tip_diameter_mm = 0.1` are preserved (no 90 deg reset!)
        let mut out_fl = ctx.run_ui(input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
            });
        });
        out_fl.textures_delta.clear();
        let flute_pos = collect_texts_and_rects(&out_fl.shapes)
            .into_iter()
            .find(|(t, _)| t == "12 mm" || t == "12.0 mm" || t == "12.0")
            .expect("expected Flute DragValue showing 12 mm")
            .1
            .center();
        let mut out_focus = ctx.run_ui(
            egui::RawInput {
                events: click_events(flute_pos),
                ..input.clone()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
                });
            },
        );
        out_focus.textures_delta.clear();
        let mut out_commit = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::Text("14".to_string()),
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..input.clone()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
                });
            },
        );
        out_commit.textures_delta.clear();
        match bp.tool_overrides.get(&1) {
            Some(BackplotToolBinding::Spec {
                is_chamfer: true,
                flute_length_mm: Some(fl),
                tip_diameter_mm: Some(tip),
                included_angle_deg: Some(ang),
                ..
            }) => {
                assert!(
                    (*fl - 14.0).abs() < 1e-6,
                    "flute should update to 14.0, got {fl}"
                );
                assert!((*tip - 0.1).abs() < 1e-6, "tip must remain 0.1, got {tip}");
                assert!(
                    (*ang - 20.0).abs() < 1e-6,
                    "angle must remain 20.0 (not reset to 90), got {ang}"
                );
            }
            other => panic!(
                "expected preserved 20 deg Chamfer Spec override after flute edit, got {other:?}"
            ),
        }

        // 2. Drive Type ComboBox via real egui clicks -> select "Tapered Ball"
        let mut t = 1.0_f64;
        let mut next_bp_input = |events: Vec<egui::Event>| {
            t += 0.25;
            egui::RawInput {
                time: Some(t),
                events,
                ..input.clone()
            }
        };
        let mut out = ctx.run_ui(next_bp_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
            });
        });
        out.textures_delta.clear();
        let texts = collect_texts_and_rects(&out.shapes);
        let type_combo_pos = texts
            .iter()
            .find(|(t, _)| t == "Chamfer")
            .expect("expected Chamfer type combo")
            .1
            .center();
        let mut out_open_click = ctx.run_ui(next_bp_input(click_events(type_combo_pos)), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
            });
        });
        out_open_click.textures_delta.clear();
        let mut out_open = ctx.run_ui(next_bp_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
            });
        });
        out_open.textures_delta.clear();
        let open_texts = collect_texts_and_rects(&out_open.shapes);
        let tb_option_pos = open_texts
            .iter()
            .find(|(t, _)| t == "Tapered Ball")
            .expect("Type dropdown must list 'Tapered Ball'")
            .1
            .center();
        let mut out_sel = ctx.run_ui(next_bp_input(click_events(tb_option_pos)), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
            });
        });
        out_sel.textures_delta.clear();

        // Verify explicit override is immediately active with `is_tapered_ball = true`
        match bp.tool_overrides.get(&1) {
            Some(BackplotToolBinding::Spec {
                is_tapered_ball: true,
                taper_angle_deg: Some(taper),
                ..
            }) => assert!((*taper - 5.0).abs() < 1e-6),
            other => panic!("expected TaperedBall Spec override, got {other:?}"),
        }

        // Update taper angle to 7.5 deg and verify 10-frame layout stability
        if let Some(BackplotToolBinding::Spec {
            taper_angle_deg, ..
        }) = bp.tool_overrides.get_mut(&1)
        {
            *taper_angle_deg = Some(7.5);
        }

        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
                });
            });
            out.textures_delta.clear();
        }
        let mut base_tb: Option<egui::Rect> = None;
        let mut drift_tb = 0.0_f32;
        for frame in 0..10 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_inspector(ui, &mut bp, &global_tools, &[]);
                });
            });
            out.textures_delta.clear();
            let texts = collect_texts_and_rects(&out.shapes);
            assert_no_forbidden_glyphs(&texts, &format!("BackplotInspector/TaperedBall/{theme:?}"));
            if frame == 0 {
                assert!(texts.iter().any(|(t, _)| t == "Tapered Ball"));
                assert!(texts.iter().any(|(t, _)| t == "Taper (deg):"));
                assert!(texts.iter().any(|(t, _)| t == "Shank (mm):"));
                assert!(texts.iter().any(|(t, _)| t == "Upper (mm):"));
                assert!(texts.iter().any(|(t, _)| t == "7.5" || t == "7.50"));
            }
            let bbox = bounding_rect_of_texts(&texts);
            if let Some(b) = base_tb {
                drift_tb = drift_tb.max(rect_drift_px(b, bbox));
            } else {
                base_tb = Some(bbox);
            }
        }
        assert!(
            drift_tb <= 1.0,
            "BackplotInspector TaperedBall ({theme:?}) drifted {drift_tb:.2} px over 10 frames"
        );
    }
}

#[test]
fn operation_inspector_tool_tab_and_deburr3d_card_support_tapered_ball() {
    let tb = carvera_t28_tapered_ball();
    let mut deburr_params = Deburr3DParams::default();
    let info_banners =
        collect_deburr3d_banners(&deburr_params, Some(&tb.geometry), DisplayUnit::Millimeter);
    assert!(
        info_banners
            .iter()
            .any(|(k, m)| *k == BannerKind::Info && m.contains("Tapered Ball Endmill")),
        "Deburr3D top-edge banner must accept TaperedBallEndmill as Info, got {info_banners:?}"
    );
    deburr_params.allow_underside_back_chamfer = true;
    let err_banners =
        collect_deburr3d_banners(&deburr_params, Some(&tb.geometry), DisplayUnit::Millimeter);
    assert!(
        err_banners
            .iter()
            .any(|(k, m)| *k == BannerKind::Error && m.contains("Lollipop")),
        "Deburr3D underside back-chamfer must require Lollipop, got {err_banners:?}"
    );

    // Render Operation Inspector [Tool] tab with TaperedBallEndmill assigned
    let ctx = egui::Context::default();
    apply_theme(&ctx, AppTheme::Dark);
    let mut project = ProjectDocument::new("op_tool_tab_tb");
    project.tools = vec![tb.clone()];
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    let mut op = Operation::new("op1", "3D Relief Finish", OperationKind::Parallel3D);
    op.tool_id = Some(tb.id.clone());
    setup.operations = vec![op];
    project.setups = vec![setup];

    let global_tools = ToolLibrary::default();
    let mut lock_chipload = true;
    let mut open_tool_manager = false;
    let mut open_project_material = false;
    let mut materialize_derived_preset = false;
    let mut pending_assign_tool = None;
    let mut show_reach_heatmap = false;
    let mut applied_fix = None;
    let mut mutated_label = None;
    let mut op_draft = project.setups[0].operations[0].clone();

    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(420.0, 1200.0),
        )),
        ..Default::default()
    };

    for _ in 0..2 {
        let mut out = ctx.run_ui(input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_tool_tab(
                    ui,
                    ToolTabCtx {
                        project: &project,
                        op: &mut op_draft,
                        setup_idx: 0,
                        op_idx: 0,
                        global_tools: &global_tools,
                        active_machine: None,
                        display_unit: DisplayUnit::Millimeter,
                        lock_chipload: &mut lock_chipload,
                        open_tool_manager: &mut open_tool_manager,
                        open_project_material: &mut open_project_material,
                        materialize_derived_preset: &mut materialize_derived_preset,
                        pending_assign_tool: &mut pending_assign_tool,
                        machinability_report: None,
                        machine_name: "Carvera Air",
                        show_reach_heatmap: &mut show_reach_heatmap,
                        force_expand_machinability: false,
                        applied_fix: &mut applied_fix,
                        mutated_label: &mut mutated_label,
                    },
                );
            });
        });
        out.textures_delta.clear();
    }

    let mut baseline: Option<egui::Rect> = None;
    let mut max_drift = 0.0_f32;
    for frame in 0..10 {
        let mut out = ctx.run_ui(input.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_tool_tab(
                    ui,
                    ToolTabCtx {
                        project: &project,
                        op: &mut op_draft,
                        setup_idx: 0,
                        op_idx: 0,
                        global_tools: &global_tools,
                        active_machine: None,
                        display_unit: DisplayUnit::Millimeter,
                        lock_chipload: &mut lock_chipload,
                        open_tool_manager: &mut open_tool_manager,
                        open_project_material: &mut open_project_material,
                        materialize_derived_preset: &mut materialize_derived_preset,
                        pending_assign_tool: &mut pending_assign_tool,
                        machinability_report: None,
                        machine_name: "Carvera Air",
                        show_reach_heatmap: &mut show_reach_heatmap,
                        force_expand_machinability: false,
                        applied_fix: &mut applied_fix,
                        mutated_label: &mut mutated_label,
                    },
                );
            });
        });
        out.textures_delta.clear();
        let texts = collect_texts_and_rects(&out.shapes);
        assert_no_forbidden_glyphs(&texts, "OperationInspector/ToolTab/TaperedBall");
        if frame == 0 {
            assert!(texts.iter().any(|(t, _)| t == "Cutter Profile"));
            assert!(texts.iter().any(|(t, _)| t == "Tapered Ball"));
            assert!(texts.iter().any(|(t, _)| t.contains("5.0 deg/side")));
        }
        let bbox = bounding_rect_of_texts(&texts);
        if let Some(base) = baseline {
            max_drift = max_drift.max(rect_drift_px(base, bbox));
        } else {
            baseline = Some(bbox);
        }
    }
    assert!(
        max_drift <= 1.0,
        "Operation Inspector ToolTab with TaperedBall drifted {max_drift:.2} px over 10 frames"
    );
}
