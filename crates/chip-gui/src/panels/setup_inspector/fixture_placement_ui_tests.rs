#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{FixtureBody, Operation, OperationKind, OperationStatus, WcsOriginMode};
use chip_math::ParamLength;
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, UndoHistory};

use crate::panels::{
    SetupTab, ViewportPickMode,
    setup_inspector::{
        FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector,
        tests::{
            click_at, collect_texts, find_text_center, find_text_containing, find_text_rect,
            run_setup_frame, two_body_cad_doc, with_temp_session,
        },
    },
};

fn add_rotary_fixture_cmd(
    proj: &mut ProjectDocument,
    setup_idx: usize,
    preset: chip_cam::RotaryFixturePreset,
) -> usize {
    let mut sess = ProjectSession::new(std::mem::replace(proj, ProjectDocument::new("")));
    let body = FixtureBody::default_rotary_module("", preset.short_name(), preset);
    let out = sess
        .execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: None,
        })
        .unwrap();
    *proj = sess.into_document();
    match out {
        CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
        other => panic!("expected FixtureAdded, got {other:?}"),
    }
}

#[test]
fn m131_setup_model_and_stock_orientation_panels_edit_reset_and_undo() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{
        Operation, OperationKind, OperationStatus, Setup, SetupModelTransform, StockTransform,
        WorkOffsetSlot,
    };
    use chip_fixtures::sample_machined_plate_step;

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("m131_setup_orient");
    let mut op0 = Operation::new("op0", "Face", OperationKind::Facing);
    op0.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations.push(op0);
    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    let mut op1 = Operation::new("op1", "Face2", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op1);
    proj.setups.push(setup2);

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut tab = SetupTab::Wcs;

    // 1. Setup Inspector [WCS & Post] renders Model Orientation & Placement (This Setup)
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let plus90 = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+90"))
        .expect("+90 quick rotate button must render in Setup Model Orientation card");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(plus90),
    );
    assert!(
        !proj.setups[0].model_transform.is_identity(),
        "Setup 1 model_transform must update on +90 click"
    );
    assert!(
        proj.setups[1].model_transform.is_identity(),
        "Setup 2 model_transform must remain untouched"
    );
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        proj.setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Undo restores identity
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(
        proj.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );

    // 2. Setup Inspector [Stock] auto-expands Stock Orientation & Placement when non-identity
    //    and displays the volumetric Tri-Dexel banner when X/Y tilt is active.
    proj.setups[0].stock_transform =
        StockTransform::with_euler_deg([12.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    tab = SetupTab::Stock;
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let stock_shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let mut stock_texts = Vec::new();
    collect_texts(&stock_shapes, &mut stock_texts);
    assert!(
        stock_texts
            .iter()
            .any(|t| t.contains("Stock Orientation & Placement")),
        "Stock tab must render Stock Orientation & Placement card"
    );
    assert!(
        stock_texts
            .iter()
            .any(|t| t.contains("volumetric Tri-Dexel")),
        "Tilted stock must display volumetric Tri-Dexel info banner"
    );

    let reset_btn = stock_shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Reset Stock Orientation & Placement"))
        .expect("Reset Stock Orientation & Placement button must render");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(reset_btn),
    );
    assert_eq!(proj.setups[0].stock_transform, StockTransform::IDENTITY);
    assert!(hist.undo(&mut proj).is_some());
    assert!(proj.setups[0].stock_transform.has_xy_tilt());
}

#[test]
fn m131_setup_inspector_10_frame_layout_stability_and_zero_exotic_unicode() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{RotaryDriveMode, RotaryFixturePreset, SetupModelTransform, StockTransform};
    use chip_fixtures::sample_machined_plate_step;

    use crate::theme::{AppTheme, apply_theme};

    const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("m131_stability");
    proj.setups[0].model_transform =
        SetupModelTransform::with_euler_deg([15.0, -10.0, 22.5], [4.0, -3.0, 1.5]);
    proj.setups[0].stock_transform =
        StockTransform::with_euler_deg([10.0, 5.0, 15.0], [2.0, -1.0, 0.5]);
    proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    let _ = add_rotary_fixture_cmd(&mut proj, 0, RotaryFixturePreset::MakeraZ14thAxis);
    let resolved = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();

    for theme in [AppTheme::Dark, AppTheme::Light] {
        for target_tab in [
            SetupTab::Wcs,
            SetupTab::Stock,
            SetupTab::Fixtures,
            SetupTab::Rotary,
        ] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut hist = UndoHistory::default();
            let mut tab = target_tab;
            let mut pick_mode = ViewportPickMode::InspectEntity;
            let mut sel_fix = Some(0);
            let mut show_fix = true;
            let mut show_27 = false;
            let mut show_z = false;
            let mut open_mm = false;
            let mut open_post = None;
            let mut m_ch = false;
            let mut sw_mid = None;
            let mut imp_fix = false;
            let mut open_fj = false;
            let mut open_fp = false;
            let mut open_sj = false;

            let mut settled_size: Option<egui::Vec2> = None;
            for frame in 0..10 {
                let mut panel_rect = egui::Rect::NOTHING;
                let mut out = with_temp_session(&mut proj, &mut hist, |doc_session| {
                    ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp =
                                egui::Window::new(format!("setup_stability_{}", target_tab as u8))
                                    .default_width(390.0)
                                    .max_width(400.0)
                                    .max_height(880.0)
                                    .show(ui.ctx(), |ui| {
                                        let _ = show_setup_inspector(
                                            ui,
                                            SetupInspectorCtx {
                                                doc_session,
                                                setup_idx: 0,
                                                project_dir: None,
                                                cad_doc: Some(&doc),
                                                resolved: Some(Ok(&resolved)),
                                                resolved_fixtures: &[],
                                                fixture_safety: FixtureSafetySummary::default(),
                                                tab: &mut tab,
                                                pick_mode: &mut pick_mode,
                                                selected_fixture_idx: &mut sel_fix,
                                                show_fixtures: &mut show_fix,
                                                show_27pt_dots: &mut show_27,
                                                show_z_planes: &mut show_z,
                                                machines: &[],
                                                open_machine_manager: &mut open_mm,
                                                open_post_inspector: &mut open_post,
                                                machine_changed: &mut m_ch,
                                                switch_machine_id: &mut sw_mid,
                                                import_fixture_requested: &mut imp_fix,
                                                open_flip_jig_wizard: &mut open_fj,
                                                open_fixture_plate_wizard: &mut open_fp,
                                                open_soft_jaw_wizard: &mut open_sj,
                                                multi_part: None,
                                            },
                                        );
                                    });
                            if let Some(ir) = resp {
                                panel_rect = ir.response.rect;
                            }
                        },
                    )
                });
                out.textures_delta.clear();

                if frame == 9 {
                    let mut texts = Vec::new();
                    collect_texts(&out.shapes, &mut texts);
                    for txt in &texts {
                        for ch in BANNED {
                            assert!(
                                !txt.contains(ch),
                                "Setup tab {target_tab:?} ({theme:?}) rendered banned glyph '{ch}' in '{txt}'"
                            );
                        }
                    }
                }

                if frame >= 2 {
                    let sz = panel_rect.size();
                    if let Some(base) = settled_size {
                        assert!(
                            (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                            "Setup tab {target_tab:?} ({theme:?}) drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                            sz.x,
                            sz.y,
                            base.x,
                            base.y
                        );
                    } else {
                        settled_size = Some(sz);
                    }
                }
            }
        }
    }
}

#[test]
fn phase34_wcs_27pt_matrix_zero_overlap_and_unambiguous_labels() {
    use chip_cam::{AxisAnchor, BoxAnchor27};

    let ctx = egui::Context::default();
    let doc = two_body_cad_doc();
    let mut proj = ProjectDocument::new("phase34_27pt_overlap");
    proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    const MATRIX_LABELS: [&str; 12] = [
        "Back +Y", "Mid Y", "Front -Y", "BL", "BC", "BR", "ML", "MC", "MR", "FL", "FC", "FR",
    ];

    let mut last_shapes = Vec::new();
    for frame in 1..=10 {
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_ch = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let mut out = with_temp_session(&mut proj, &mut hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 1600.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: None,
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_27,
                                show_z_planes: &mut show_z,
                                machines: &[],
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();

        // Check strict vertical separation: max_y of every 3x3 matrix cell/label <= min_y of "3D Origin Dots"
        let dots_lbl_rect = out
            .shapes
            .iter()
            .find_map(|cs| find_text_rect(&cs.shape, "3D Origin Dots"))
            .expect("'3D Origin Dots' label must render on frame");
        let dots_cb_rect = out
            .shapes
            .iter()
            .find_map(|cs| find_text_rect(&cs.shape, "Show 27-pt overlay"))
            .expect("'Show 27-pt overlay' checkbox must render on frame");
        let next_row_top = dots_lbl_rect.min.y.min(dots_cb_rect.min.y);

        let mut matrix_max_y = f32::NEG_INFINITY;
        for lbl in MATRIX_LABELS {
            let r = out
                .shapes
                .iter()
                .find_map(|cs| find_text_rect(&cs.shape, lbl))
                .unwrap_or_else(|| panic!("3x3 matrix label '{lbl}' must render on frame {frame}"));
            matrix_max_y = matrix_max_y.max(r.max.y);
        }
        assert!(
            matrix_max_y <= next_row_top + 0.5,
            "Frame {frame}: 3x3 XY matrix bottom ({matrix_max_y:.2}) overlapped '3D Origin Dots' top ({next_row_top:.2})"
        );
        last_shapes = out.shapes;
    }

    // Verify muted translation hint in Model Orientation card
    let mut all_texts = Vec::new();
    collect_texts(&last_shapes, &mut all_texts);
    assert!(
        all_texts
            .iter()
            .any(|t| t.contains("Stock -> Stock Offsets") && t.contains("WCS Origin Offset")),
        "Model Orientation card must display muted WCS/stock translation hint"
    );

    // Clicking 'BR' updates anchor to Back (+Y), Right (+X)
    let br_pt = last_shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "BR"))
        .expect("BR button must render");
    let mut sel_fix = None;
    let mut show_fix = true;
    let mut show_27 = false;
    let mut show_z = false;
    let mut open_mm = false;
    let mut open_post = None;
    let mut m_ch = false;
    let mut sw_mid = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_fp = false;
    let mut open_sj = false;
    let _ = with_temp_session(&mut proj, &mut hist, |doc_session| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 1600.0),
                )),
                events: click_at(br_pt),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session,
                            setup_idx: 0,
                            project_dir: None,
                            cad_doc: Some(&doc),
                            resolved: None,
                            resolved_fixtures: &[],
                            fixture_safety: FixtureSafetySummary::default(),
                            tab: &mut tab,
                            pick_mode: &mut pick_mode,
                            selected_fixture_idx: &mut sel_fix,
                            show_fixtures: &mut show_fix,
                            show_27pt_dots: &mut show_27,
                            show_z_planes: &mut show_z,
                            machines: &[],
                            open_machine_manager: &mut open_mm,
                            open_post_inspector: &mut open_post,
                            machine_changed: &mut m_ch,
                            switch_machine_id: &mut sw_mid,
                            import_fixture_requested: &mut imp_fix,
                            open_flip_jig_wizard: &mut open_fj,
                            open_fixture_plate_wizard: &mut open_fp,
                            open_soft_jaw_wizard: &mut open_sj,
                            multi_part: None,
                        },
                    );
                });
            },
        )
    });
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Max,
                y: AxisAnchor::Max,
                z: AxisAnchor::Max,
            }
        }
    );
}

#[test]
fn phase34_rotary_sync_center_wcs_actionable_readouts_and_10frame_stability() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{
        AxisAnchor, BoxAnchor27, FixtureKind, RotaryAxisKind, RotaryDriveMode, RotaryFixturePreset,
        RotaryJawOrientation, StockConfig,
    };
    use chip_fixtures::sample_machined_plate_step;

    use crate::theme::{AppTheme, apply_theme};

    const BANNED: [char; 15] = [
        '✓', '☑', '☐', '▾', '▸', '↳', '↖', '↑', '↗', '←', '•', '→', '↙', '↓', '↘',
    ];

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("phase34_rotary_sync");
    proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    proj.setups[0].rotary.axis = RotaryAxisKind::XAxis;
    proj.setups[0].rotary.center_offset_wcs =
        [ParamLength::from_mm(4.5), ParamLength::from_mm(-3.0)];
    proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    proj.setups[0].wcs.additional_offset_wcs = [
        ParamLength::from_mm(5.0),
        ParamLength::from_mm(2.0),
        ParamLength::from_mm(-1.5),
    ];
    let f_idx = add_rotary_fixture_cmd(&mut proj, 0, RotaryFixturePreset::CarveraAir4thAxis);

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Rotary;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    // 1. On [4th Axis] tab: off-center warning banner shows; clicking "+End" syncs RotaryModule fixture;
    //    clicking "Center WCS on Rotary Axis" centers Y/Z anchors, zeroes transverse offsets, & syncs fixture!
    let rs0 = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();
    let mut sel_fix_rot = Some(f_idx);
    let mut show_fix_rot = true;
    let mut show_27_rot = false;
    let mut show_z_rot = false;
    let mut open_mm_rot = false;
    let mut open_post_rot = None;
    let mut m_ch_rot = false;
    let mut sw_mid_rot = None;
    let mut imp_fix_rot = false;
    let mut open_fj_rot = false;
    let mut open_fp_rot = false;
    let mut open_sj_rot = false;
    let mut run_rot = |proj: &mut ProjectDocument,
                       hist: &mut UndoHistory,
                       rs: &chip_cam::ResolvedSetup,
                       events: Vec<egui::Event>| {
        let mut out = with_temp_session(proj, hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440.0, 1600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(rs)),
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix_rot,
                                show_fixtures: &mut show_fix_rot,
                                show_27pt_dots: &mut show_27_rot,
                                show_z_planes: &mut show_z_rot,
                                machines: &[],
                                open_machine_manager: &mut open_mm_rot,
                                open_post_inspector: &mut open_post_rot,
                                machine_changed: &mut m_ch_rot,
                                switch_machine_id: &mut sw_mid_rot,
                                import_fixture_requested: &mut imp_fix_rot,
                                open_flip_jig_wizard: &mut open_fj_rot,
                                open_fixture_plate_wizard: &mut open_fp_rot,
                                open_soft_jaw_wizard: &mut open_sj_rot,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();
        out.shapes
    };

    let _ = run_rot(&mut proj, &mut hist, &rs0, vec![]);
    let s_rot = run_rot(&mut proj, &mut hist, &rs0, vec![]);
    let mut rot_texts = Vec::new();
    collect_texts(&s_rot, &mut rot_texts);
    let rot_joined = rot_texts.join("\n");
    assert!(
        rot_joined.contains("off the rotary centerline"),
        "Off-center rotary setup must show inline warning banner; got:\n{rot_joined}"
    );

    let plus_end_pt = s_rot
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+End"))
        .expect("+End chuck side toggle must render on [4th Axis]");
    let _ = run_rot(&mut proj, &mut hist, &rs0, click_at(plus_end_pt));
    assert!(proj.setups[0].rotary.chuck_end_positive);
    match &proj.setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(spec) => {
            assert!(
                spec.chuck_end_positive,
                "Editing Chuck Side in [4th Axis] must immediately sync RotaryModule fixture"
            );
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    let center_btn = s_rot
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Center WCS on Rotary Axis"))
        .expect("'Center WCS on Rotary Axis' button must render");
    let _ = run_rot(&mut proj, &mut hist, &rs0, click_at(center_btn));
    drop(run_rot);
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Min,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            }
        }
    );
    // Axial X additional_offset_wcs[0] preserved (5.0 mm), transverse Y/Z zeroed
    assert!((proj.setups[0].wcs.additional_offset_wcs[0].value_mm - 5.0).abs() < 1e-6);
    assert!(proj.setups[0].wcs.additional_offset_wcs[1].value_mm.abs() < 1e-6);
    assert!(proj.setups[0].wcs.additional_offset_wcs[2].value_mm.abs() < 1e-6);
    assert!(proj.setups[0].rotary.center_offset_wcs[0].value_mm.abs() < 1e-6);
    assert!(proj.setups[0].rotary.center_offset_wcs[1].value_mm.abs() < 1e-6);
    match &proj.setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(spec) => {
            assert!(spec.center_offset_wcs[0].value_mm.abs() < 1e-6);
            assert!(spec.center_offset_wcs[1].value_mm.abs() < 1e-6);
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    // 2. On [Fixtures] tab: verify Stock Grip Depth, axis-aware Chuck/Tailstock Offset (X),
    //    Resolved Rotary Placement callouts, radial capacity warning, legacy override reset,
    //    and reverse sync (fixture -> Setup.rotary)!
    tab = SetupTab::Fixtures;
    // Make stock larger than forward jaw capacity of 50 mm chuck (max forward R = 22.5 mm)
    proj.setups[0].stock = StockConfig::FixedCylinder {
        axis: chip_cam::StockAxis::X,
        diameter: ParamLength::from_mm(70.0),
        length: ParamLength::from_mm(120.0),
        axial_top_offset: ParamLength::from_mm(2.0),
    };
    if let FixtureKind::RotaryModule(spec) = &mut proj.setups[0].fixtures[f_idx].kind {
        spec.jaw_orientation = RotaryJawOrientation::Forward;
        spec.chuck_face_u = Some(ParamLength::from_mm(50.0));
    }
    let rs_fix = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();
    let mut sel_fix = Some(f_idx);
    let mut show_fix = true;
    let mut show_27 = false;
    let mut show_z = false;
    let mut open_mm = false;
    let mut open_post = None;
    let mut m_ch = false;
    let mut sw_mid = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_fp = false;
    let mut open_sj = false;
    let mut run_fix = |proj: &mut ProjectDocument,
                       hist: &mut UndoHistory,
                       rs: &chip_cam::ResolvedSetup,
                       events: Vec<egui::Event>| {
        let mut out = with_temp_session(proj, hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440.0, 2200.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(rs)),
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_27,
                                show_z_planes: &mut show_z,
                                machines: &[],
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();
        out.shapes
    };

    let _ = run_fix(&mut proj, &mut hist, &rs_fix, vec![]);
    let s_fix = run_fix(&mut proj, &mut hist, &rs_fix, vec![]);
    let mut fix_texts = Vec::new();
    collect_texts(&s_fix, &mut fix_texts);
    let fix_joined = fix_texts.join("\n");
    assert!(
        fix_joined.contains("Stock Grip Depth")
            && fix_joined.contains("Chuck Offset (X)")
            && fix_joined.contains("Tailstock Offset (X)"),
        "RotaryModule editor must expose Stock Grip Depth and axis-aware X offsets; got:\n{fix_joined}"
    );
    assert!(
        !fix_joined.contains("Chuck Face U") && !fix_joined.contains("Tailstock Tip U"),
        "RotaryModule editor must not expose raw U labels; got:\n{fix_joined}"
    );
    assert!(
        fix_joined.contains("exceeds chuck jaw capacity"),
        "Oversized stock must display radial jaw capacity warning; got:\n{fix_joined}"
    );
    assert!(
        fix_joined.contains("Resolved Rotary Placement")
            && fix_joined.contains("Chuck Face (X):")
            && fix_joined.contains("Jaw Tips (X):")
            && fix_joined.contains("Tailstock Tip (X):")
            && fix_joined.contains("Safe Cut Span (X):"),
        "RotaryModule editor must render axis-aware Resolved Rotary Placement callouts; got:\n{fix_joined}"
    );

    // Click "Reset to Stock-Relative" to clear legacy chuck_face_u
    let reset_rel_pt = s_fix
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Reset to Stock-Relative"))
        .expect("Legacy chuck_face_u must show 'Reset to Stock-Relative' button");
    let _ = run_fix(&mut proj, &mut hist, &rs_fix, click_at(reset_rel_pt));
    match &proj.setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(spec) => {
            assert!(
                spec.chuck_face_u.is_none(),
                "Reset must clear legacy chuck_face_u"
            );
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    // Click "-End" on [Fixtures] -> must reverse-sync Setup.rotary.chuck_end_positive to false!
    let neg_end_pt = s_fix
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "-End"))
        .expect("-End toggle must render in RotaryModule editor");
    let _ = run_fix(&mut proj, &mut hist, &rs_fix, click_at(neg_end_pt));
    assert!(
        !proj.setups[0].rotary.chuck_end_positive,
        "Editing Chuck Side in [Fixtures] must reverse-sync Setup.rotary"
    );

    // 3. 10-frame layout stability (<= 1.0 px drift) + ZERO of all 15 banned glyphs across
    //    [WCS & Post], [Stock], [Fixtures], and [4th Axis] in Dark & Light themes!
    let rs_final = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();
    for theme in [AppTheme::Dark, AppTheme::Light] {
        for target_tab in [
            SetupTab::Wcs,
            SetupTab::Stock,
            SetupTab::Fixtures,
            SetupTab::Rotary,
        ] {
            let s_ctx = egui::Context::default();
            apply_theme(&s_ctx, theme);
            let mut t_hist = UndoHistory::default();
            let mut cur_tab = target_tab;
            let mut t_pick = ViewportPickMode::InspectEntity;
            let mut t_sel = Some(f_idx);
            let mut t_sfix = true;
            let mut t_27 = false;
            let mut t_z = false;
            let mut t_mm = false;
            let mut t_post = None;
            let mut t_mch = false;
            let mut t_sw = None;
            let mut t_imp = false;
            let mut t_fj = false;
            let mut t_fp = false;
            let mut t_sj = false;
            let mut settled_size: Option<egui::Vec2> = None;

            for frame in 0..10 {
                let mut panel_rect = egui::Rect::NOTHING;
                let mut out = with_temp_session(&mut proj, &mut t_hist, |doc_session| {
                    s_ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp = egui::Window::new(format!(
                                "phase34_stability_{}",
                                target_tab as u8
                            ))
                            .default_width(390.0)
                            .max_width(400.0)
                            .max_height(880.0)
                            .show(ui.ctx(), |ui| {
                                let _ = show_setup_inspector(
                                    ui,
                                    SetupInspectorCtx {
                                        doc_session,
                                        setup_idx: 0,
                                        project_dir: None,
                                        cad_doc: Some(&doc),
                                        resolved: Some(Ok(&rs_final)),
                                        resolved_fixtures: &[],
                                        fixture_safety: FixtureSafetySummary::default(),
                                        tab: &mut cur_tab,
                                        pick_mode: &mut t_pick,
                                        selected_fixture_idx: &mut t_sel,
                                        show_fixtures: &mut t_sfix,
                                        show_27pt_dots: &mut t_27,
                                        show_z_planes: &mut t_z,
                                        machines: &[],
                                        open_machine_manager: &mut t_mm,
                                        open_post_inspector: &mut t_post,
                                        machine_changed: &mut t_mch,
                                        switch_machine_id: &mut t_sw,
                                        import_fixture_requested: &mut t_imp,
                                        open_flip_jig_wizard: &mut t_fj,
                                        open_fixture_plate_wizard: &mut t_fp,
                                        open_soft_jaw_wizard: &mut t_sj,
                                        multi_part: None,
                                    },
                                );
                            });
                            if let Some(ir) = resp {
                                panel_rect = ir.response.rect;
                            }
                        },
                    )
                });
                out.textures_delta.clear();

                if frame == 9 {
                    let mut texts = Vec::new();
                    collect_texts(&out.shapes, &mut texts);
                    for txt in &texts {
                        for ch in BANNED {
                            assert!(
                                !txt.contains(ch),
                                "Phase 34 tab {target_tab:?} ({theme:?}) rendered banned glyph '{ch}' in '{txt}'"
                            );
                        }
                    }
                }

                if frame >= 2 {
                    let sz = panel_rect.size();
                    if let Some(base) = settled_size {
                        assert!(
                            (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                            "Phase 34 tab {target_tab:?} ({theme:?}) drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                            sz.x,
                            sz.y,
                            base.x,
                            base.y
                        );
                    } else {
                        settled_size = Some(sz);
                    }
                }
            }
        }
    }
}

#[test]
fn p42_m1_setup_inspector_legacy_pose_migration_clear_undo_and_10_frame_stability() {
    use chip_cad::{MeshImportOptions, ModelTransform, load_mesh_cad_document};
    use chip_cam::{Setup, SetupModelTransform, WorkOffsetSlot};
    use chip_fixtures::sample_sculpted_dome_stl_bytes;
    use chip_project::ModelEntry;

    const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
    let stl = sample_sculpted_dome_stl_bytes();
    let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut proj = ProjectDocument::new("P42 M1 Setup Legacy Pose");
    let mut entry = ModelEntry::new("model_1", "dome.stl", "0".repeat(64));
    entry.transform = ModelTransform {
        rotate_deg: [0.0; 3],
        translate_mm: [0.0; 3],
        scale: [2.0, 2.0, 2.0],
        mirror_x: false,
    };
    proj.models.push(entry);
    let mut op1 = Operation::new("op_1", "Face 1", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations.push(op1);

    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    let setup2_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 45.0], [-10.0, 6.0, 0.0]);
    setup2.model_transform = setup2_pose;
    let mut op2 = Operation::new("op_2", "Face 2", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op2);
    proj.setups.push(setup2);

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    let run = |events: Vec<egui::Event>,
               proj: &mut ProjectDocument,
               hist: &mut UndoHistory,
               tab: &mut SetupTab,
               pick_mode: &mut ViewportPickMode,
               time: f64| {
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post: Option<String> = None;
        let mut m_changed = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let mut res = Default::default();
        let mut win_rect = egui::Rect::NOTHING;
        let mut out = with_temp_session(proj, hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 1200.0),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let resp = egui::Window::new("p42_m1_setup_legacy_win")
                        .default_width(420.0)
                        .default_height(1000.0)
                        .max_width(440.0)
                        .max_height(1080.0)
                        .show(ui.ctx(), |ui| {
                            res = show_setup_inspector(
                                ui,
                                SetupInspectorCtx {
                                    doc_session,
                                    setup_idx: 0,
                                    project_dir: None,
                                    cad_doc: Some(&doc),
                                    resolved: None,
                                    resolved_fixtures: &[],
                                    fixture_safety: FixtureSafetySummary::default(),
                                    tab,
                                    pick_mode,
                                    selected_fixture_idx: &mut sel_fix,
                                    show_fixtures: &mut show_fix,
                                    show_27pt_dots: &mut show_27,
                                    show_z_planes: &mut show_z,
                                    machines: &[],
                                    open_machine_manager: &mut open_mm,
                                    open_post_inspector: &mut open_post,
                                    machine_changed: &mut m_changed,
                                    switch_machine_id: &mut sw_mid,
                                    import_fixture_requested: &mut imp_fix,
                                    open_flip_jig_wizard: &mut open_fj,
                                    open_fixture_plate_wizard: &mut open_fp,
                                    open_soft_jaw_wizard: &mut open_sj,
                                    multi_part: None,
                                },
                            );
                        });
                    if let Some(ir) = resp {
                        win_rect = ir.response.rect;
                    }
                },
            )
        });
        out.textures_delta.clear();
        (out.shapes, res, win_rect)
    };

    // 1. Clean modern project (zero rigid pose) must NOT show the legacy pose migration banner
    let _ = run(vec![], &mut proj, &mut hist, &mut tab, &mut pick_mode, 0.0);
    let (clean_shapes, _, _) = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.016,
    );
    let mut clean_texts = Vec::new();
    collect_texts(&clean_shapes, &mut clean_texts);
    let clean_joined = clean_texts.join("\n");
    assert!(
        !clean_joined.contains("Migrate Pose to Active Setup")
            && !clean_joined.contains("Clear Legacy Pose"),
        "Clean modern project must not render legacy rigid pose migration chrome"
    );

    // 2. Inject legacy project-level rigid pose while preserving scale = [2.0; 3]
    proj.models[0].transform.rotate_deg = [90.0, 0.0, 0.0];
    proj.models[0].transform.translate_mm = [5.0, -3.0, 2.0];

    let _ = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.032,
    );
    let (legacy_shapes, _, _) = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.048,
    );
    let migrate_pt = legacy_shapes
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "Migrate Pose to Active Setup"))
        .expect(
            "Setup Inspector WCS tab must render 'Migrate Pose to Active Setup' for legacy pose",
        );

    let (_, res_mig, _) = run(
        click_at(migrate_pt),
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.064,
    );
    assert!(res_mig.model_transform_changed);
    assert!(res_mig.fit_camera_requested);
    assert_eq!(proj.models[0].transform.rotate_deg, [0.0; 3]);
    assert_eq!(proj.models[0].transform.translate_mm, [0.0; 3]);
    assert_eq!(proj.models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert!((proj.setups[0].model_transform.rotate_deg[0] - 90.0).abs() < 1e-6);
    assert!((proj.setups[0].model_transform.translate_mm[0] - 5.0).abs() < 1e-6);
    assert!((proj.setups[0].model_transform.translate_mm[1] - (-3.0)).abs() < 1e-6);
    assert!((proj.setups[0].model_transform.translate_mm[2] - 2.0).abs() < 1e-6);
    assert_eq!(proj.setups[1].model_transform, setup2_pose);
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Atomic Undo restores both ModelEntry rigid pose and Setup 1 identity pose
    assert_eq!(
        hist.undo(&mut proj).as_deref(),
        Some("Migrate Legacy Model Pose to Active Setup")
    );
    assert_eq!(proj.models[0].transform.rotate_deg, [90.0, 0.0, 0.0]);
    assert_eq!(proj.models[0].transform.translate_mm, [5.0, -3.0, 2.0]);
    assert_eq!(proj.models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert_eq!(
        proj.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );
    assert_eq!(proj.setups[1].model_transform, setup2_pose);

    // 3. Click "Clear Legacy Pose" -> clears legacy pose while preserving scale & Setup poses, with Undo
    let _ = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.080,
    );
    let (legacy_shapes_2, _, _) = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.096,
    );
    let clear_pt = legacy_shapes_2
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "Clear Legacy Pose"))
        .expect("Setup Inspector WCS tab must render 'Clear Legacy Pose' for legacy pose");
    let (_, res_clear, _) = run(
        click_at(clear_pt),
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.112,
    );
    assert!(res_clear.model_transform_changed);
    assert_eq!(proj.models[0].transform.rotate_deg, [0.0; 3]);
    assert_eq!(proj.models[0].transform.translate_mm, [0.0; 3]);
    assert_eq!(proj.models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert_eq!(
        proj.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );
    assert_eq!(proj.setups[1].model_transform, setup2_pose);
    assert_eq!(
        hist.undo(&mut proj).as_deref(),
        Some("Clear Legacy Model Pose")
    );
    assert_eq!(proj.models[0].transform.rotate_deg, [90.0, 0.0, 0.0]);

    // 4. 10-frame layout stability (<= 1.0 px drift across frames 2..10) + zero banned glyphs
    let mut settled: Option<egui::Vec2> = None;
    for frame in 0..10 {
        let (fr_shapes, _, rect) = run(
            vec![],
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            0.2 + frame as f64 * 0.016,
        );
        if frame == 9 {
            let mut texts = Vec::new();
            collect_texts(&fr_shapes, &mut texts);
            for txt in &texts {
                for ch in BANNED {
                    assert!(
                        !txt.contains(ch),
                        "Setup Inspector legacy banner rendered banned glyph '{ch}' in '{txt}'"
                    );
                }
            }
        }
        if frame >= 2 {
            let sz = rect.size();
            if let Some(base) = settled {
                assert!(
                    (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                    "Setup Inspector legacy banner drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                    sz.x,
                    sz.y,
                    base.x,
                    base.y
                );
            } else {
                settled = Some(sz);
            }
        }
    }
}

#[test]
fn wcs_tab_hides_stale_model_pose_card_when_part_placements_active() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::SetupPartPlacement;
    use chip_fixtures::sample_machined_plate_step;

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("stale_card_guard");
    proj.setups[0]
        .part_placements
        .push(SetupPartPlacement::new("model_1"));

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut tab = SetupTab::Wcs;

    let shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let mut texts = Vec::new();
    collect_texts(&shapes, &mut texts);
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("Model Orientation & Placement (This Setup)")),
        "stale Model Orientation & Placement card must not render when part_placements is non-empty"
    );
}
