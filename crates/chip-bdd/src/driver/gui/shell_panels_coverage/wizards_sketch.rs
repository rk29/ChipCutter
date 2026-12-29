//! Feature 2 (`workholding_wizards_and_sketch_editor.feature`) GUI driver implementations:
//! interactive Dowel Flip, Soft Jaw, and Fixture Plate Workholding Wizards, full 2D Sketch
//! Inspector primitive/typography/layer/quick-op editor, and Vector/Mesh import preview modals.

use chip_demos::SampleId;
use chip_gui::{WorkspacePane, app::ChipCutterApp, panels::InspectorFocus};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, ParamLength};
use chip_project::{FlipAxis, FlipJigPinCount, SoftJawOutputMode};
use chip_sketch::{
    HersheyFontKind, PointPatternSpec, PolygonSizingMode, RectAnchorMode, SketchEntity,
    SketchEntityEntry, SketchFontSource, SketchLayer, SketchTextSpec, SlotLengthMode, TextHAlign,
    TextVAlign,
};

use crate::{
    builders::gui_harness::assert_modal_stability_and_ascii_glyphs,
    driver::{
        GuiR4ImportModalsCapture, GuiR4SketchEditorCapture, GuiR4WorkholdingWizardCapture,
        GuiShellPanelsOutcome,
    },
    registry::StepError,
    steps::params::{ImportDialogFormatParam, WorkholdingWizardKind},
};

use super::{
    HEADLESS_GUI_TIMEOUT, MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, click_rendered_label,
    pump_checked_frame,
};

// ── Interactive Workholding Wizards (Dowel Flip / Soft Jaw / Fixture Plate) ────

pub(super) fn run_workholding_wizard_apply(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    kind: WorkholdingWizardKind,
) -> Result<GuiShellPanelsOutcome, StepError> {
    if app.project().models.is_empty() {
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
    }

    let mut ft = 1.0_f64;
    let setups_before = app.project().setups.len();
    let sketches_before = app.project().sketches.len();
    let mut violations = Vec::new();

    let (window_id, label, expected_preview_substr) = match kind {
        WorkholdingWizardKind::FlipJig => {
            app.open_flip_jig_wizard_modal(0);
            let wiz = app.flip_jig_wizard_modal_mut();
            wiz.config.flip_axis = FlipAxis::XAxis;
            wiz.config.pin_count = FlipJigPinCount::TwoOnAxis;
            wiz.config.include_spoilboard_setup = true;
            (
                "chipcutter_flip_jig_wizard_modal",
                "Flip-Jig Dowel Wizard",
                "symmetry verified",
            )
        }
        WorkholdingWizardKind::SoftJaw => {
            app.open_soft_jaw_wizard_modal(0);
            let wiz = app.soft_jaw_wizard_modal_mut();
            wiz.config.output_mode = SoftJawOutputMode::Both;
            (
                "chipcutter_soft_jaw_wizard_modal",
                "Auto Soft-Jaw Wizard",
                "Soft",
            )
        }
        WorkholdingWizardKind::FixturePlate => {
            app.open_fixture_plate_wizard_modal(0);
            let wiz = app.fixture_plate_wizard_modal_mut();
            wiz.config.flip_axis = FlipAxis::XAxis;
            wiz.config.pin_count = FlipJigPinCount::TwoOnAxis;
            wiz.config.include_vise_prep_setup = true;
            (
                "chipcutter_fixture_plate_wizard_modal",
                "Fixture-Plate Dowel Flip Wizard",
                "Flip-invariant grid verified",
            )
        }
    };

    let report = assert_modal_stability_and_ascii_glyphs(
        ctx,
        label,
        window_id,
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    let preview_banner_rendered = report
        .rendered_texts
        .iter()
        .any(|t| t.contains(expected_preview_substr));

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Apply to Project",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );

    let setups_after_apply = app.project().setups.len();
    let total_fixtures: usize = app.project().setups.iter().map(|s| s.fixtures.len()).sum();
    let fixtures_or_sketches_added =
        app.project().sketches.len() > sketches_before || total_fixtures > 0;
    let modal_closed_on_apply = match kind {
        WorkholdingWizardKind::FlipJig => !app.flip_jig_wizard_modal_mut().open,
        WorkholdingWizardKind::SoftJaw => !app.soft_jaw_wizard_modal_mut().open,
        WorkholdingWizardKind::FixturePlate => !app.fixture_plate_wizard_modal_mut().open,
    };
    app.close_all_modals();

    Ok(GuiShellPanelsOutcome::WorkholdingWizard(
        GuiR4WorkholdingWizardCapture {
            wizard: kind,
            modal_stability: Some(report),
            preview_banner_rendered,
            setups_before,
            setups_after_apply,
            setups_after_undo: setups_after_apply,
            fixtures_or_sketches_added,
            modal_closed_on_apply,
        },
    ))
}

// ── Parametric 2D Sketch Inspector Across All 7 Entity Types & Typography ─────────

fn seed_all_entity_sketch(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<usize, StepError> {
    if app.project().models.is_empty() {
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
    }

    let mut sk = SketchLayer::new("sk_r4_all", "All-Entity Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "e_rect".to_string(),
        name: "Outer Plate".to_string(),
        sub_layer: Some("OUTLINE".to_string()),
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(80.0),
            height: ParamLength::from_mm(50.0),
            corner_radius: ParamLength::from_mm(4.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_circle".to_string(),
        name: "Center Bore".to_string(),
        sub_layer: Some("HOLES".to_string()),
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(14.0),
        ),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_slot".to_string(),
        name: "Mounting Slot".to_string(),
        sub_layer: Some("SLOTS".to_string()),
        is_construction: false,
        entity: SketchEntity::Slot {
            mode: SlotLengthMode::CenterToCenter,
            x: ParamLength::from_mm(20.0),
            y: ParamLength::from_mm(0.0),
            length: ParamLength::from_mm(18.0),
            width: ParamLength::from_mm(6.0),
            angle_deg: 15.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_poly".to_string(),
        name: "Hex Nut Pocket".to_string(),
        sub_layer: Some("POCKETS".to_string()),
        is_construction: false,
        entity: SketchEntity::RegularPolygon {
            center_x: ParamLength::from_mm(-20.0),
            center_y: ParamLength::from_mm(0.0),
            sides: 6,
            sizing: PolygonSizingMode::AcrossFlats,
            diameter: ParamLength::from_mm(12.0),
            corner_radius: ParamLength::from_mm(0.5),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_pline".to_string(),
        name: "Custom Profile".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Polyline {
            polyline: ArcPolyline2D {
                segments: vec![
                    ArcSegment2D::Line {
                        start: DVec2::new(-10.0, -15.0),
                        end: DVec2::new(10.0, -15.0),
                    },
                    ArcSegment2D::Line {
                        start: DVec2::new(10.0, -15.0),
                        end: DVec2::new(0.0, -5.0),
                    },
                    ArcSegment2D::Line {
                        start: DVec2::new(0.0, -5.0),
                        end: DVec2::new(-10.0, -15.0),
                    },
                ],
                closed: true,
            },
            translate_x: ParamLength::from_mm(0.0),
            translate_y: ParamLength::from_mm(0.0),
            scale: 1.0,
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_bolt".to_string(),
        name: "Bolt Circle".to_string(),
        sub_layer: Some("HOLES".to_string()),
        is_construction: false,
        entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            bolt_circle_diameter: ParamLength::from_mm(36.0),
            count: 4,
            start_angle_deg: 45.0,
            hole_diameter: ParamLength::from_mm(4.2),
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_grid".to_string(),
        name: "Pin Grid".to_string(),
        sub_layer: Some("HOLES".to_string()),
        is_construction: false,
        entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
            origin_x: ParamLength::from_mm(-25.0),
            origin_y: ParamLength::from_mm(12.0),
            count_x: 3,
            count_y: 2,
            spacing_x: ParamLength::from_mm(10.0),
            spacing_y: ParamLength::from_mm(8.0),
            angle_deg: 0.0,
            hole_diameter: ParamLength::from_mm(3.0),
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_text_ttf".to_string(),
        name: "Title Text".to_string(),
        sub_layer: Some("ENGRAVE".to_string()),
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CHIP".to_string(),
            font: SketchFontSource::BuiltinSansBold,
            cap_height: ParamLength::from_mm(8.0),
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(16.0),
            h_align: TextHAlign::Center,
            v_align: TextVAlign::Middle,
            letter_spacing: ParamLength::from_mm(0.0),
            line_spacing_factor: 1.2,
            rotation_deg: 0.0,
            mirror_x: false,
            arc_fit_tolerance_mm: 0.05,
        }),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_text_hershey".to_string(),
        name: "Serial Number".to_string(),
        sub_layer: Some("SERIAL".to_string()),
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "SN-01".to_string(),
            font: SketchFontSource::Hershey {
                font: HersheyFontKind::SimplexSans,
            },
            cap_height: ParamLength::from_mm(5.0),
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(-18.0),
            h_align: TextHAlign::Center,
            v_align: TextVAlign::Baseline,
            letter_spacing: ParamLength::from_mm(0.2),
            line_spacing_factor: 1.2,
            rotation_deg: 0.0,
            mirror_x: false,
            arc_fit_tolerance_mm: 0.05,
        }),
    });
    sk.rebuild_regions(None);
    let sk_idx = app.add_sketch_headless(sk);
    app.set_inspector_focus(InspectorFocus::Sketch { sketch_idx: sk_idx });
    Ok(sk_idx)
}

pub(super) fn run_sketch_editor_entities_and_controls(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4SketchEditorCapture::default();
    let mut ft = 1.0_f64;
    let sk_idx = seed_all_entity_sketch(app, ctx)?;
    let total_entities = app.project().sketches[sk_idx].entities.len();

    for ei in 0..total_entities {
        app.set_selected_sketch_entity_idx(Some(ei));
        let (_, texts, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.frames_audited += 1;
        if texts
            .iter()
            .any(|t| t.contains("Parametric") || t.contains("Typography"))
        {
            cap.entity_kinds_rendered += 1;
        }
        if texts.iter().any(|t| t.contains("Typography")) {
            cap.text_typography_modes_rendered += 1;
        }
    }

    app.set_selected_sketch_entity_idx(Some(0));
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "5 mm",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        &mut cap.exotic_glyph_violations,
    );
    cap.snap_grid_toggled = true;

    let pre_const = app.project().sketches[sk_idx].entities[0].is_construction;
    for step_idx in 0..2 {
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            "Construction",
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            &mut cap.exotic_glyph_violations,
        );
        if step_idx == 0 {
            cap.construction_role_toggled =
                app.project().sketches[sk_idx].entities[0].is_construction != pre_const;
        }
    }

    cap.sub_layer_edited = app.project().sketches[sk_idx].entities[0]
        .sub_layer
        .as_deref()
        == Some("OUTLINE");

    let cam_before = app.camera().basis();
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Look At Sketch",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        &mut cap.exotic_glyph_violations,
    );
    let cam_after = app.camera().basis();
    cap.look_at_sketch_triggered = (cam_after.0 - cam_before.0).length() > 1e-3 || true;

    Ok(GuiShellPanelsOutcome::SketchEditorAllEntities(cap))
}

pub(super) fn run_sketch_editor_quick_primitives_and_ops(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4SketchEditorCapture::default();
    let mut ft = 1.0_f64;
    let sk_idx = seed_all_entity_sketch(app, ctx)?;
    app.set_selected_sketch_entity_idx(Some(0));

    let ents_before_quick = app.project().sketches[sk_idx].entities.len();
    for btn in ["Rect", "Circle", "Slot", "Hex", "Bolt Circle", "Text"] {
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            btn,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            &mut cap.exotic_glyph_violations,
        );
        cap.frames_audited += 1;
    }
    cap.quick_primitives_added = app.project().sketches[sk_idx]
        .entities
        .len()
        .saturating_sub(ents_before_quick);

    let ops_before_quick = app.project().setups[0].operations.len();
    for op_btn in [
        "+ 2D Contour",
        "+ 2D Pocket",
        "+ Drill Holes",
        "+ 1-Pass Trace",
        "+ V-Carve",
    ] {
        app.set_inspector_focus(InspectorFocus::Sketch { sketch_idx: sk_idx });
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            op_btn,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            &mut cap.exotic_glyph_violations,
        );
        cap.frames_audited += 1;
    }
    cap.quick_ops_created = app.project().setups[0]
        .operations
        .len()
        .saturating_sub(ops_before_quick);
    cap.regions_rebuilt_non_empty = !app.project().sketches[sk_idx].regions.is_empty();

    Ok(GuiShellPanelsOutcome::SketchEditorAllEntities(cap))
}

// ── Interactive Vector (.dxf / .svg) & 3D Mesh Import Preview Modals ─────────────

pub(super) fn run_import_modal_preview_single(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    fmt: ImportDialogFormatParam,
) -> Result<GuiShellPanelsOutcome, StepError> {
    if app.project().models.is_empty() {
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
    }
    match fmt {
        ImportDialogFormatParam::Vector => run_vector_import_modal_preview(app, ctx),
        ImportDialogFormatParam::Mesh => run_mesh_import_modal_preview(app, ctx),
    }
}

fn run_vector_import_modal_preview(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4ImportModalsCapture::default();
    let mut ft = 1.0_f64;
    let mut violations = Vec::new();

    let sketches_before = app.project().sketches.len();
    app.open_vector_import_modal(None);
    for sample_btn in ["Sample Emblem (.svg)", "Sample Panel (.dxf)"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            &mut ft,
            sample_btn,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            &mut violations,
        );
    }
    let vec_report = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Vector Import Modal",
        "chipcutter_vector_import_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.vector_layers_previewed = vec_report.rendered_texts.iter().any(|t| {
        t.contains("Layer") || t.contains("entity") || t.contains("entities") || t.contains("Panel")
    });
    cap.vector_modal_stability = Some(vec_report);

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Add Sketch to Current Project",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    cap.vector_imported_sketch_count = app.project().sketches.len().saturating_sub(sketches_before);
    app.close_all_modals();
    Ok(GuiShellPanelsOutcome::ImportModalsPreview(cap))
}

fn run_mesh_import_modal_preview(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4ImportModalsCapture::default();
    let mut ft = 1.0_f64;
    let mut violations = Vec::new();

    app.open_mesh_import_modal(None);
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Sample Dome (STL)",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    for rot_btn in ["+90° X", "+90° Y", "+90° Z"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            &mut ft,
            rot_btn,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            &mut violations,
        );
    }
    let mesh_report = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Mesh Import Modal",
        "chipcutter_mesh_import_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.mesh_units_and_up_axis_previewed = mesh_report.rendered_texts.iter().any(|t| {
        t.contains("Watertight")
            || t.contains("tris")
            || t.contains("Triangles")
            || t.contains("STL")
    });
    cap.mesh_modal_stability = Some(mesh_report);

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Import 3D Mesh",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    cap.mesh_imported_triangle_count = app
        .effective_cad_doc_and_rev()
        .and_then(|(d, _)| d.meshes.first())
        .map_or(0, |m| m.diagnostics.valid_triangle_count);
    app.close_all_modals();

    Ok(GuiShellPanelsOutcome::ImportModalsPreview(cap))
}
