//! Feature 1 (`setup_inspector_tabs_and_fixtures.feature`) headless `egui` driver routines:
//! - `stock_tab.rs`: Fixed Box alignments, Cylindrical bar axes, Relative Box asymmetric margins &
//!   saw-blank rounding, Stock Orientation & Placement tilt/shift/reset, Stock Carryover, Pure-2D.
//! - `wcs_tab.rs`: Target Bodies filtering & stale-body reset, Setup Model Pose quick buttons &
//!   legacy pose migration/clear, WCS orientation modes (Model XYZ / Select Z & X / Select XY),
//!   WCS origin modes (Stock Box / Model Box / CAD Feature / Fixture Datum Pin) + probed-pin datum.
//! - `fixtures_tab.rs` & `fixtures_catalog_editors.rs` & `rotary_tab.rs` & `heights_tab.rs`:
//!   standard + catalog fixtures CRUD, presets, capacity banner, readouts, rotary/heights tabs.
//! - `fixture_plate_editor.rs`: modular plate presets, dowel pins, clamps, snapping, validation.
//! - `part_placements_card.rs`: multi-part inclusion, XY arrangement, gizmo modes, per-part pose.

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{BodyId, ModelTransform};
use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixedBoxAxisAlign, FixedBoxXyAlign,
    FixedBoxZAlign, FixtureBody, FixtureKind, FixturePlatePin, FixturePlatePreset, GridCoord,
    InceptionJawMode, Operation, OperationKind, OperationStatus, RotaryConfig, RotaryDriveMode,
    Setup, StockAxis, StockConfig, StockTransform, VBlockSeatMode, VisePreset, WcsFeaturePointRef,
    WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_step_stop_fixture_stl_bytes;
use chip_gui::{
    PartGizmoMode,
    app::ChipCutterApp,
    panels::{InspectorFocus, SetupTab},
};
use chip_math::ParamLength;
use chip_project::{ModelEntry, ModelRole, ProjectDocument, ToolpathCache};
use chip_tools::default_starter_tool_library;

use super::ui_helpers::{UiDriver, import_plate_step_into_app};
use crate::{
    builders::gui_harness::{click_primary, find_text_rect, trailing_widget_clusters},
    driver::{
        SetupFixturePlateCapture, SetupFixturesCatalogCapture, SetupMultiPartCapture,
        SetupStockStepCapture, SetupWcsOrientationCapture, SetupWcsOriginStepCapture,
    },
    registry::StepError,
    steps::params::{RawStockModeChoice, WcsOriginSourceChoice, WorkholdingFixtureCatalogParam},
};

// ── Scenario 1: Raw Stock Modes, Alignment, Rounding, Orientation & Carryover ────────────────────

pub(super) fn prepare_multi_setup_solid_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "stock")?;
    let mut project = app.project().clone();
    project.project_name = format!("Setup Stock R3 {suffix}");
    if let Some(t) = default_starter_tool_library().tools.first() {
        project.ensure_tool_embedded(t);
    }
    let mut op1 = Operation::new("op_stock_1", "Face Top", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Dirty;
    project.setups[0].operations.push(op1);

    let mut setup2 = Setup::new("setup_2", "Setup 2 (Flip)", WorkOffsetSlot::G55);
    setup2.operations.push(Operation::new(
        "op_stock_2",
        "Back Face",
        OperationKind::Facing,
    ));
    project.setups.push(setup2);

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);
    Ok(())
}

pub(super) fn configure_fixed_box_stock(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupStockStepCapture, StepError> {
    let mut cap = SetupStockStepCapture {
        mode: Some(RawStockModeChoice::FixedBox),
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "stock_initial")?;

    // Switch Stock Mode -> Fixed-Size Box Stock via real combo click.
    if !ui.select_combo_exact("Relative Box Stock", "Fixed-Size Box Stock")? {
        return Err(StepError::Execution(
            "failed to switch Stock Mode to Fixed-Size Box Stock".to_string(),
        ));
    }

    // Cycle X Alignment: Center X -> Offset from -X -> Offset from +X -> Center X
    let x_seq = [
        ("Center X", "Offset from -X"),
        ("Offset from -X", "Offset from +X"),
        ("Offset from +X", "Center X"),
    ];
    for (from, to) in x_seq {
        if ui.select_combo_exact(from, to)? {
            cap.fixed_box_x_alignments_switched += 1;
            if ui.has_text_containing("Left Allowance (-X)")
                || ui.has_text_containing("Right Allowance (+X)")
            {
                cap.fixed_box_allowances_rendered = true;
            }
        }
    }

    // Cycle Y Alignment: Center Y -> Offset from -Y -> Offset from +Y -> Center Y
    let y_seq = [
        ("Center Y", "Offset from -Y"),
        ("Offset from -Y", "Offset from +Y"),
        ("Offset from +Y", "Center Y"),
    ];
    for (from, to) in y_seq {
        if ui.select_combo_exact(from, to)? {
            cap.fixed_box_y_alignments_switched += 1;
        }
    }

    // Cycle Z Alignment: Offset from Top (+Z) -> Offset from Bottom (-Z) -> Center Z -> Offset from Top (+Z)
    let z_seq = [
        ("Offset from Top (+Z)", "Offset from Bottom (-Z)"),
        ("Offset from Bottom (-Z)", "Center Z"),
        ("Center Z", "Offset from Top (+Z)"),
    ];
    for (from, to) in z_seq {
        if ui.select_combo_exact(from, to)? {
            cap.fixed_box_z_alignments_switched += 1;
        }
    }

    // Leave X in OffsetFromMin so FixedBox per-axis alignment is verified active.
    let _ = ui.select_combo_exact("Center X", "Offset from -X")?;
    if !matches!(
        ui.app.project().setups[0].stock,
        StockConfig::FixedBox {
            xy_align: FixedBoxXyAlign::PerAxis {
                x: FixedBoxAxisAlign::OffsetFromMin { .. },
                ..
            },
            z_align: FixedBoxZAlign::OffsetFromTop { .. },
            ..
        }
    ) {
        return Err(StepError::Assertion(
            "expected FixedBox per-axis alignment after combo edits".to_string(),
        ));
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_cylinder_stock(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    mode: RawStockModeChoice,
) -> Result<SetupStockStepCapture, StepError> {
    let mut cap = SetupStockStepCapture {
        mode: Some(mode),
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);

    let target_label = match mode {
        RawStockModeChoice::RelativeCylinder => "Relative Cylindrical Stock",
        RawStockModeChoice::FixedCylinder => "Fixed Cylindrical Stock",
        RawStockModeChoice::FixedBox => "Fixed-Size Box Stock",
        RawStockModeChoice::RelativeBox => "Relative Box Stock",
    };

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "stock_cyl_before")?;
    let cur_label = ui.app.project().setups[0].stock.kind_label();
    if cur_label != target_label && !ui.select_combo_exact(cur_label, target_label)? {
        return Err(StepError::Execution(format!(
            "failed to switch Stock Mode from '{cur_label}' to '{target_label}'"
        )));
    }

    // Switch Bar Axis across X / Y / Z so all cylinder axis offset labels & readouts execute.
    for axis in [StockAxis::X, StockAxis::Y, StockAxis::Z] {
        let cur_ax = match &ui.app.project().setups[0].stock {
            StockConfig::RelativeCylinder { axis, .. }
            | StockConfig::FixedCylinder { axis, .. } => *axis,
            _ => break,
        };
        if cur_ax != axis && ui.select_combo_exact(cur_ax.label(), axis.label())? {
            cap.cylinder_axes_switched += 1;
        }
    }

    cap.cylinder_mode_active = match mode {
        RawStockModeChoice::RelativeCylinder => {
            matches!(
                ui.app.project().setups[0].stock,
                StockConfig::RelativeCylinder { .. }
            )
        }
        RawStockModeChoice::FixedCylinder => {
            matches!(
                ui.app.project().setups[0].stock,
                StockConfig::FixedCylinder { .. }
            )
        }
        _ => false,
    };
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_raw_stock_mode(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    mode: RawStockModeChoice,
) -> Result<SetupStockStepCapture, StepError> {
    match mode {
        RawStockModeChoice::FixedBox => configure_fixed_box_stock(app, ctx),
        RawStockModeChoice::RelativeCylinder | RawStockModeChoice::FixedCylinder => {
            configure_cylinder_stock(app, ctx, mode)
        }
        RawStockModeChoice::RelativeBox => configure_relative_box_options(app, ctx),
    }
}

fn configure_relative_box_options(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupStockStepCapture, StepError> {
    let mut cap = SetupStockStepCapture {
        mode: Some(RawStockModeChoice::RelativeBox),
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);

    app.set_setup_stock_transform_headless(
        0,
        StockTransform::with_euler_deg([5.0, 0.0, 0.0], [3.0, 2.0, 0.0]),
    )
    .map_err(StepError::Execution)?;

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "stock_rel_start")?;
    let cur_label = ui.app.project().setups[0].stock.kind_label();
    if cur_label != "Relative Box Stock"
        && !ui.select_combo_exact(cur_label, "Relative Box Stock")?
    {
        return Err(StepError::Execution(
            "failed to switch Stock Mode back to Relative Box Stock".to_string(),
        ));
    }

    let mut saw_neg_x = false;
    for step_idx in 0..2 {
        if ui.click_exact("Mirror ±X / ±Y")? && step_idx == 0 {
            saw_neg_x = ui.has_text_containing("Side -X Margin");
        }
    }
    cap.asymmetric_xy_toggled = saw_neg_x;

    let before_round = matches!(
        ui.app.project().setups[0].stock,
        StockConfig::RelativeBox {
            round_increment_mm: Some(_),
            ..
        }
    );
    if ui.click_exact("Round up")? {
        let after_round = matches!(
            ui.app.project().setups[0].stock,
            StockConfig::RelativeBox {
                round_increment_mm: Some(_),
                ..
            }
        );
        cap.saw_rounding_toggled = after_round != before_round;
    }

    if ui.click_exact("Clear Shift")? {
        let cleared = ui.app.project().setups[0]
            .stock_transform
            .translate_mm
            .iter()
            .all(|v| v.abs() < 1e-6);
        let _ = ui.click_exact("Reset Stock Orientation & Placement")?;
        cap.stock_orientation_cleared_shift =
            cleared && ui.app.project().setups[0].stock_transform.is_identity();
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn enable_setup2_stock_carryover_only(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupStockStepCapture, StepError> {
    let mut cap = SetupStockStepCapture {
        mode: Some(RawStockModeChoice::RelativeBox),
        ..Default::default()
    };
    app.set_active_setup_idx(1);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 1 });
    app.set_setup_tab(SetupTab::Stock);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "stock_carryover_setup2")?;
    let s0_name = ui.app.project().setups[0].name.clone();
    let carry_opt = format!("Carry Over From: {s0_name}");
    if ui.select_combo_exact("Independent Raw Stock", &carry_opt)? {
        let dirty_warn_seen = ui.has_text_containing("has ungenerated or dirty toolpaths");
        cap.carryover_enabled_on_setup2 =
            ui.app.project().setups[1].carryover_from_setup_id.is_some() && dirty_warn_seen;
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_stock_carryover_and_pure2d(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupStockStepCapture, StepError> {
    let mut cap = enable_setup2_stock_carryover_only(app, ctx)?;
    let mut ui = UiDriver::inspector(app, ctx);

    let saved_project = ui.app.project().clone();
    let saved_cad = ui.app.effective_cad_doc_and_rev().map(|(d, _)| d.clone());
    let mut pure2d_proj = ProjectDocument::new("Pure2D Stock Check");
    pure2d_proj.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(5.0),
        side_neg_x: ParamLength::from_mm(5.0),
        side_pos_y: ParamLength::from_mm(5.0),
        side_neg_y: ParamLength::from_mm(5.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    ui.app.install_headless_project_only(pure2d_proj, None, 0);
    ui.app
        .set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    ui.app.set_setup_tab(SetupTab::Stock);
    let _ = ui.settle(2, "pure2d_rel")?;
    let saw_sheet = ui.has_text_containing("Sheet Thickness (Z)");
    let _ = ui.select_combo_exact("Relative Box Stock", "Fixed-Size Box Stock")?;
    let saw_pure2d_anchor = ui.has_text_containing("Pure-2D Anchor");
    cap.pure_2d_stock_rendered = saw_sheet && saw_pure2d_anchor;

    if let Some(cad_doc) = saved_cad {
        ui.app.install_headless_scene(
            saved_project,
            Arc::new(cad_doc),
            2,
            ToolpathCache::new(16),
            1,
        );
    } else {
        ui.app.install_headless_project_only(saved_project, None, 1);
    }
    ui.app
        .set_inspector_focus(InspectorFocus::Setup { setup_idx: 1 });
    ui.app.set_setup_tab(SetupTab::Stock);
    let _ = ui.settle(2, "stock_restored")?;

    cap.frames_audited += ui.frames_audited;
    Ok(cap)
}

// ── Scenario 2: WCS Orientation, Origin Modes, Target Bodies & Probed-Pin Datum ──────────────────

pub(super) fn prepare_multibody_plate_legacy_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "wcs")?;
    let mut project = app.project().clone();
    project.project_name = format!("Setup WCS R3 {suffix}");
    // Seed an explicit target_bodies filter including a stale BodyId(999) so the Target Bodies
    // card renders with both explicit body checkboxes and the "Reset to All" recovery button
    // (without triggering the separate multi-part placements card).
    if let Some(first_body) = doc.bodies.first() {
        project.setups[0].target_bodies = vec![first_body.id, BodyId(999)];
    } else {
        project.setups[0].target_bodies = vec![BodyId(999)];
    }
    // Add a modular fixture plate with 2 locating dowel pins so Fixture Datum Pin origin works.
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_wcs",
        "SMW 20mm Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_ref",
            "Ref Pin A",
            GridCoord::new(1, 0),
            6.0,
            8.0,
            true,
        ));
        pins.push(FixturePlatePin::new(
            "pin_aux",
            "Locating Pin B",
            GridCoord::new(3, 0),
            6.0,
            8.0,
            false,
        ));
    }
    project.setups[0].fixtures.push(plate);
    // Add a second setup for testing Clear Legacy Pose.
    project
        .setups
        .push(Setup::new("setup_wcs_2", "Setup 2", WorkOffsetSlot::G55));

    // Inject a legacy project-level rigid pose on primary model entry so legacy migration/clear
    // banners render on Setup Inspector WCS tab.
    if let Some(m_idx) = project.primary_part_model_index()
        && let Some(entry) = project.models.get_mut(m_idx)
    {
        entry.transform = ModelTransform {
            rotate_deg: [90.0, 0.0, 0.0],
            translate_mm: [10.0, -5.0, 2.0],
            scale: [1.0, 1.0, 1.0],
            mirror_x: false,
        };
    }
    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    Ok(())
}

pub(super) fn configure_wcs_bodies_and_legacy_pose(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_initial")?;

    let reset_clicked = ui.click_exact("Reset to All")?;
    let cleared_after_reset = ui.app.project().setups[0].target_bodies.is_empty();
    let mut filter_proj = ui.app.project().clone();
    filter_proj.setups[0].target_bodies.push(BodyId(0));
    if let Some((cad_doc, _)) = ui.app.effective_cad_doc_and_rev() {
        let doc_arc = Arc::new(cad_doc.clone());
        ui.app
            .install_headless_scene(filter_proj, doc_arc, 2, ToolpathCache::new(16), 0);
        ui.app
            .set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
        ui.app.set_setup_tab(SetupTab::Wcs);
    }
    let _ = ui.settle(2, "wcs_explicit_body")?;
    let all_bodies_clicked = ui.click_exact("All Part Bodies")?;
    cap.target_bodies_filtered_and_reset = reset_clicked
        && cleared_after_reset
        && all_bodies_clicked
        && ui.app.project().setups[0].target_bodies.is_empty();

    if ui.click_exact("Migrate Pose to Active Setup")? {
        cap.legacy_pose_migrated = !ui.app.project().setups[0].model_transform.is_identity();
    }
    let mut clear_proj = ui.app.project().clone();
    if let Some(m_idx) = clear_proj.primary_part_model_index()
        && let Some(entry) = clear_proj.models.get_mut(m_idx)
    {
        entry.transform = ModelTransform {
            rotate_deg: [0.0, 90.0, 0.0],
            translate_mm: [4.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            mirror_x: false,
        };
    }
    if let Some((cad_doc, _)) = ui.app.effective_cad_doc_and_rev() {
        let doc_arc = Arc::new(cad_doc.clone());
        ui.app
            .install_headless_scene(clear_proj, doc_arc, 3, ToolpathCache::new(16), 0);
        ui.app
            .set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
        ui.app.set_setup_tab(SetupTab::Wcs);
    }
    let _ = ui.settle(2, "wcs_legacy_clear_ready")?;
    if ui.click_exact("Clear Legacy Pose")? {
        cap.legacy_pose_cleared_on_secondary = ui
            .app
            .project()
            .primary_part_model_index()
            .and_then(|idx| ui.app.project().models.get(idx))
            .is_some_and(|m| m.transform.rotate_deg.iter().all(|v| v.abs() < 1e-6));
    }

    for btn in [
        "Y-Up -> Z-Up (+90 X)",
        "Center XY",
        "Drop Bottom to Z=0",
        "Align Top to Z=0",
        "Reset Orientation & Placement",
    ] {
        if ui.click_exact(btn)? {
            cap.model_pose_presets_applied += 1;
        }
    }

    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_wcs_slot_and_model_xyz(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_slot_start")?;

    let cur_slot = ui.app.project().setups[0].wcs_slot.label();
    if ui.select_combo_containing(cur_slot, "G55")? {
        cap.wcs_slot_changed = ui.app.project().setups[0].wcs_slot == WorkOffsetSlot::G55;
    }

    let fz = ui.click_exact("Invert Spindle (+Z)")?;
    let fx = ui.click_exact("Invert Table (+X)")?;
    let clk = ui.click_exact("Clock +90°")?;
    cap.model_xyz_flipped_and_clocked = fz && fx && clk;

    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_wcs_select_zx_mode(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_zx_start")?;

    if ui.select_combo_exact("Model XYZ", "Select Z & X Axes")? {
        let p_z = ui.click_exact("Flip Z")?;
        let p_x = ui.click_exact("Flip X")?;
        let c_x = ui.click_exact("Clock X 90°")?;
        let mut wcs_with_x = ui.app.project().setups[0].wcs.clone();
        if let WcsOrientationMode::SelectZAndX {
            ref z_ref,
            ref mut x_ref,
            ..
        } = wcs_with_x.orientation
        {
            *x_ref = Some(z_ref.clone());
        }
        ui.app
            .set_setup_wcs_headless(0, wcs_with_x)
            .map_err(StepError::Execution)?;
        let _ = ui.settle(2, "wcs_zx_clear")?;
        let cleared_x = ui.click_exact("Clear (Auto)")?;
        cap.select_zx_mode_configured = p_z && p_x && c_x && cleared_x;
    }
    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_wcs_select_xy_and_fine_rot(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_xy_start")?;

    if ui.select_combo_exact("Model XYZ", "Select XY Plane")? {
        let mut toggles_ok = true;
        for lbl in ["Invert Spindle (+Z)", "Clock +90°"] {
            if !ui.click_exact(lbl)? {
                toggles_ok = false;
            }
        }
        if let Some(edge_bind) = ui
            .app
            .effective_cad_doc_and_rev()
            .and_then(|(d, _)| d.edges.first().and_then(|e| d.bind_edge(e.id)))
        {
            let mut wcs_xy = ui.app.project().setups[0].wcs.clone();
            if let WcsOrientationMode::SelectXYPlane {
                ref mut x_edge_ref, ..
            } = wcs_xy.orientation
            {
                *x_edge_ref = Some(edge_bind);
            }
            ui.app
                .set_setup_wcs_headless(0, wcs_xy)
                .map_err(StepError::Execution)?;
            let _ = ui.settle(2, "wcs_xy_clear")?;
            let _ = ui.click_exact("Clear (Auto)")?;
        }
        cap.select_xy_plane_configured = toggles_ok;
    }

    if ui.edit_row_value("Fine Z Rot (°)", "15")? {
        let _ = ui.settle(1, "wcs_fine_z_after")?;
        cap.fine_z_rot_reset = ui.click_exact("0°")?;
    }
    let _ = ui.select_combo_exact("Select XY Plane", "Model XYZ")?;

    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_wcs_origin_source(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    source: WcsOriginSourceChoice,
) -> Result<SetupWcsOriginStepCapture, StepError> {
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_origin_start")?;

    let cur_lbl = match ui.app.project().setups[0].wcs.origin {
        WcsOriginMode::StockBoxPoint { .. } => "Stock Box (27-Pt)",
        WcsOriginMode::ModelBoxPoint { .. } => "Model Box (27-Pt)",
        WcsOriginMode::SelectedCadFeature { .. } => "CAD Feature",
        WcsOriginMode::FixtureDatumPin { .. } => "Fixture Datum Pin",
    };
    let target_lbl = match source {
        WcsOriginSourceChoice::StockBox => "Stock Box (27-Pt)",
        WcsOriginSourceChoice::ModelBox => "Model Box (27-Pt)",
        WcsOriginSourceChoice::CadFeature => "CAD Feature",
        WcsOriginSourceChoice::FixtureDatumPin => "Fixture Datum Pin",
    };

    if cur_lbl != target_lbl && !ui.select_combo_exact(cur_lbl, target_lbl)? {
        return Err(StepError::Execution(format!(
            "failed to switch WCS Origin Source from '{cur_lbl}' to '{target_lbl}'"
        )));
    }

    let (subcontrols_applied, probed_pin_callout_rendered) = match source {
        WcsOriginSourceChoice::StockBox => wcs_origin_stock_box(&mut ui)?,
        WcsOriginSourceChoice::ModelBox => wcs_origin_model_box(&mut ui)?,
        WcsOriginSourceChoice::CadFeature => wcs_origin_cad_feature(&mut ui)?,
        WcsOriginSourceChoice::FixtureDatumPin => wcs_origin_fixture_pin(&mut ui)?,
    };

    let mode_matched = match source {
        WcsOriginSourceChoice::StockBox => matches!(
            ui.app.project().setups[0].wcs.origin,
            WcsOriginMode::StockBoxPoint { .. }
        ),
        WcsOriginSourceChoice::ModelBox => matches!(
            ui.app.project().setups[0].wcs.origin,
            WcsOriginMode::ModelBoxPoint { .. }
        ),
        WcsOriginSourceChoice::CadFeature => matches!(
            ui.app.project().setups[0].wcs.origin,
            WcsOriginMode::SelectedCadFeature { .. }
        ),
        WcsOriginSourceChoice::FixtureDatumPin => matches!(
            ui.app.project().setups[0].wcs.origin,
            WcsOriginMode::FixtureDatumPin { .. }
        ),
    };

    Ok(SetupWcsOriginStepCapture {
        source,
        mode_matched,
        subcontrols_applied,
        probed_pin_callout_rendered,
        frames_audited: ui.frames_audited,
    })
}

fn wcs_origin_stock_box(ui: &mut UiDriver<'_>) -> Result<(bool, bool), StepError> {
    let mut all_ok = true;
    for btn in [
        "Mid",
        "Bot",
        "Top",
        "Show 27-pt overlay",
        "Show 27-pt overlay",
    ] {
        if !ui.click_exact(btn)? {
            all_ok = false;
        }
    }
    let probed_callout = ui.has_text_containing("Probed-Pin Datum Callout")
        || ui.has_text_containing("Reference Pin Callout");
    Ok((all_ok, probed_callout))
}

fn wcs_origin_model_box(ui: &mut UiDriver<'_>) -> Result<(bool, bool), StepError> {
    let mid = ui.click_exact("Mid")?;
    let top = ui.click_exact("Top")?;
    let _ = ui.edit_row_value("ΔX Offset", "1.5")?;
    Ok((mid && top, false))
}

fn wcs_origin_cad_feature(ui: &mut UiDriver<'_>) -> Result<(bool, bool), StepError> {
    let mut worked = false;
    if ui.has_text_containing("Top Rim") {
        worked |= ui.click_exact("Top Rim")?;
    }
    if let Some(edge_bind) = ui
        .app
        .effective_cad_doc_and_rev()
        .and_then(|(d, _)| d.edges.first().and_then(|e| d.bind_edge(e.id)))
    {
        let mut wcs_edge = ui.app.project().setups[0].wcs.clone();
        wcs_edge.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeStart(edge_bind),
        };
        ui.app
            .set_setup_wcs_headless(0, wcs_edge)
            .map_err(StepError::Execution)?;
        let _ = ui.settle(2, "wcs_cad_edge")?;
        let mut edge_ok = true;
        for btn in ["Midpoint", "End", "Start"] {
            if !ui.click_exact(btn)? {
                edge_ok = false;
            }
        }
        worked |= edge_ok;
    }
    Ok((worked, false))
}

fn wcs_origin_fixture_pin(ui: &mut UiDriver<'_>) -> Result<(bool, bool), StepError> {
    let pin_switched = ui.select_row_combo_containing("Datum Pin", "Locating Pin B")?;
    let z_switched = ui.select_row_combo_containing("Z Datum", "Plate Top")?;
    let probe_hdr = ui.click_exact("Emit Probe Macro Header")?;
    let probed_callout = ui.has_text_containing("Probed-Pin Datum Callout")
        || ui.has_text_containing("WCS Anchored to Pin");
    Ok((pin_switched && z_switched && probe_hdr, probed_callout))
}

// ── Scenario 3: Standard & Catalog Workholding Fixtures + Rotary/Heights Tabs ────────────────────

pub(super) fn prepare_single_solid_setup_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "fix")?;
    let mut project = app.project().clone();
    project.project_name = format!("Setup Fixtures R3 {suffix}");
    // Register a fixture model STL on disk so ImportedModel fixture dropdown has an asset.
    let fix_path = std::env::temp_dir().join(format!(
        "chip_bdd_r3_stop_fixture_{}_{suffix}.stl",
        std::process::id()
    ));
    std::fs::write(&fix_path, sample_step_stop_fixture_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write temp fixture STL: {e}")))?;
    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    let _ = app.add_fixture_model_headless(ModelEntry {
        id: "fix_model_stop".to_string(),
        path: fix_path.to_string_lossy().to_string(),
        sha256: String::new(),
        role: ModelRole::Fixture,
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    });
    let _ = std::fs::remove_file(&fix_path);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);
    Ok(())
}

pub(super) fn configure_fixture_catalog_family(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    fixture: WorkholdingFixtureCatalogParam,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "fix_empty")?;

    match fixture {
        WorkholdingFixtureCatalogParam::Vise => fixture_catalog_vise(&mut ui, &mut cap)?,
        WorkholdingFixtureCatalogParam::VBlock => fixture_catalog_vblock(&mut ui, &mut cap)?,
        WorkholdingFixtureCatalogParam::Parallels => fixture_catalog_parallels(&mut ui, &mut cap)?,
        WorkholdingFixtureCatalogParam::Block123 => fixture_catalog_block123(&mut ui, &mut cap)?,
        WorkholdingFixtureCatalogParam::StandardPrimitives => {
            fixture_catalog_primitives(&mut ui, &mut cap)?;
        }
        WorkholdingFixtureCatalogParam::RotaryModule => {
            fixture_catalog_rotary_module(&mut ui, &mut cap)?;
        }
        WorkholdingFixtureCatalogParam::ImportedModel => {
            fixture_catalog_imported_model(&mut ui, &mut cap)?;
        }
    }

    let _ = (VisePreset::Generic, InceptionJawMode::Serrated);
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn fixture_catalog_vise(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if ui.select_combo_exact("+ Vise", "Standard 4\" Machinist Vise")? {
        let p_inc = ui.select_row_combo_containing("Vise Preset", "Inception")?;
        let j_step = ui.select_row_combo_containing("Jaw Mode", "Smooth 3 mm Step")?;
        let mut base_t = false;
        let mut par_t = false;
        for (idx, lbl) in [
            "Include base body",
            "Include base body",
            "Include under-stock parallels",
        ]
        .iter()
        .enumerate()
        {
            let ok = ui.click_exact(lbl)?;
            if idx == 0 {
                base_t = ok;
            } else if idx == 2 {
                par_t = ok;
            }
        }
        let _ = ui.select_row_combo_containing("Clamp Axis", "X")?;
        let _ = ui.edit_row_value("Max Jaw Opening", "10")?;
        let _ = ui.settle(2, "vise_capacity_banner")?;
        let cap_banner = ui.has_text_containing("exceeds vise max jaw opening");
        cap.vise_presets_and_capacity_exercised = p_inc && j_step && base_t && par_t && cap_banner;
    }
    Ok(())
}

fn fixture_catalog_vblock(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if ui.click_exact("+ V-Block")? {
        let pair = ui.click_exact("Matched Pair (2)")?;
        let seat = ui.select_row_combo_containing("Seating Mode", "Explicit")?;
        let bridge = ui.click_exact("Include overhead bridge clamp")?;
        let _ = ui.settle(2, "vblock_readout")?;
        let readout = ui.has_text_containing("Resolved V-Block Seating");
        let is_vblock = ui
            .app
            .project()
            .setups[0]
            .fixtures
            .last()
            .is_some_and(|f| {
                matches!(
                    &f.kind,
                    FixtureKind::VBlock(s) if s.pair_count == 2 && s.seat_mode == VBlockSeatMode::ExplicitZ && s.include_bridge_clamp
                )
            });
        cap.vblock_configured_with_readout = pair && seat && bridge && readout && is_vblock;
    }
    Ok(())
}

fn fixture_catalog_parallels(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if ui.click_exact("+ Parallels")? {
        let preset_ch = ui.select_row_combo_containing("Parallels Preset", "1/8")?;
        let auto_off = ui.click_exact("Align flush to stock edges")?;
        let _ = ui.settle(2, "parallels_readout")?;
        let readout = ui.has_text_containing("Stock Elevation & Through-Cut Channel");
        cap.parallels_configured_with_readout = preset_ch && auto_off && readout;
    }
    Ok(())
}

fn fixture_catalog_block123(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if ui.click_exact("+ 1-2-3 Block")? {
        let std_ch = ui.select_row_combo_containing("Block Standard", "Metric")?;
        let ori2 = ui.click_exact("2\" / 50 mm")?;
        let ori3 = ui.click_exact("3\" / 75 mm")?;
        let lay = ui.select_row_combo_containing("Layout", "Riser Pair")?;
        let is_b123 = ui.app.project().setups[0].fixtures.last().is_some_and(|f| {
            matches!(
                &f.kind,
                FixtureKind::SetupBlock123(s)
                    if s.standard == Block123Standard::Metric255075
                        && s.orientation == Block123Orientation::Standing3Up
                        && s.layout == Block123Layout::RiserPair
            )
        });
        cap.block123_orientations_and_layouts_exercised = std_ch && ori2 && ori3 && lay && is_b123;
    }
    Ok(())
}

fn fixture_catalog_primitives(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    let mut all_ok = true;
    for btn in ["+ Toe Clamp", "+ Spoilboard", "+ Keep-Out", "+ Cylinder"] {
        if !ui.click_exact(btn)? {
            all_ok = false;
        }
    }
    cap.toe_clamp_spoilboard_keepouts_added = all_ok;
    Ok(())
}

fn fixture_catalog_rotary_module(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if ui.select_combo_containing("+ Rotary Module", "Carvera")? {
        let mut all_toggles = true;
        for lbl in [
            "+End",
            "Include live-center tailstock",
            "Include mounting base plate",
        ] {
            if !ui.click_exact(lbl)? {
                all_toggles = false;
            }
        }
        let _ = ui.select_row_combo_containing("Chuck Type", "4-Jaw")?;
        let _ = ui.select_row_combo_containing("Jaw Orientation", "Reverse")?;
        let _ = ui.settle(2, "rotary_readout")?;
        let readout = ui.has_text_containing("Resolved Rotary Placement");
        let bounds = ui.has_text_containing("Resolved WCS Bounds");
        cap.rotary_module_configured_with_readout = all_toggles && readout && bounds;
    }
    Ok(())
}

fn fixture_catalog_imported_model(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    ui.app
        .add_fixture_headless(
            0,
            FixtureBody {
                id: "fix_imp_1".to_string(),
                name: "Step Stop STL".to_string(),
                enabled: true,
                clearance_margin: ParamLength::from_mm(2.0),
                allowed_overcut: ParamLength::from_mm(0.0),
                color_rgba: Some([0.3, 0.5, 0.8, 0.7]),
                kind: FixtureKind::ImportedModel {
                    model_id: "fix_model_stop".to_string(),
                    offset_wcs: [
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                    ],
                    rotate_deg: [0.0; 3],
                },
            },
        )
        .map_err(StepError::Execution)?;
    let last_idx = ui.app.project().setups[0].fixtures.len().saturating_sub(1);
    ui.app.set_selected_fixture_idx(Some(last_idx));
    let _ = ui.settle(2, "imported_model_fixture")?;
    let saw_imp = ui.has_text_containing("Fixture Model") && ui.has_text_containing("Rotate X");
    let reset_col = ui.click_exact("Reset")?;
    cap.imported_model_fixture_rendered = saw_imp && reset_col;
    Ok(())
}

pub(super) fn configure_fixtures_visibility_and_crud(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "fix_crud_start")?;

    let vis_before = ui.app.highlight().show_fixtures;
    let vis_clicked = ui.click_exact("Show in viewport")?;
    let vis_toggled = vis_clicked && ui.app.highlight().show_fixtures != vis_before;
    let rapid_before = ui.app.project().setups[0].auto_avoid_fixtures_on_rapids;
    let rapid_clicked = ui.click_exact("Auto-avoid on rapids")?;
    let rapid_toggled =
        rapid_clicked && ui.app.project().setups[0].auto_avoid_fixtures_on_rapids != rapid_before;
    for restore_lbl in ["Show in viewport", "Auto-avoid on rapids"] {
        let _ = ui.click_exact(restore_lbl)?;
    }
    cap.visibility_and_rapid_avoid_toggled = vis_toggled && rapid_toggled;

    for add_btn in ["+ Toe Clamp", "+ Keep-Out", "+ Cylinder", "+ 1-2-3 Block"] {
        let _ = ui.click_exact(add_btn)?;
    }
    let count_before = ui.app.project().setups[0].fixtures.len();
    let mut dup_worked = false;
    let mut del_worked = false;
    for target_row in ["Toe Clamp 1", "Keep-Out Box 1", "Keep-Out Pin 1", "1-2-3"] {
        if let Some(row_rect) =
            super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, target_row, false)
        {
            let clusters =
                trailing_widget_clusters(&ui.last_shapes, row_rect.center().y, row_rect.right());
            if clusters.len() >= 2 {
                let dup_rect = clusters[clusters.len() - 2];
                ui.click_pos(dup_rect.center(), "dup_fixture")?;
                dup_worked = true;
            }
        }
    }
    let count_after_dup = ui.app.project().setups[0].fixtures.len();
    if let Some(row_rect) =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "Copy", false)
    {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, row_rect.center().y, row_rect.right());
        if let Some(del_rect) = clusters.last() {
            ui.click_pos(del_rect.center(), "del_fixture")?;
            del_worked = ui.app.project().setups[0].fixtures.len() < count_after_dup;
        }
    }
    cap.duplicate_toggle_and_delete_worked =
        dup_worked && count_after_dup > count_before && del_worked;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_setup_rotary_and_heights_tabs(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_rotary_headless(
        0,
        RotaryConfig {
            mode: RotaryDriveMode::Indexed3Plus1,
            ..RotaryConfig::default()
        },
    )
    .map_err(StepError::Execution)?;

    let mut ui = UiDriver::inspector(app, ctx);
    ui.app.set_setup_tab(SetupTab::Rotary);
    let _ = ui.settle(2, "setup_rotary_tab")?;
    let r_center = ui.click_exact("Center WCS on Rotary Axis")?;
    let r_align = ui.click_exact("Align Cylindrical Stock to Rotary Axis")?;
    ui.app.set_setup_tab(SetupTab::Heights);
    let _ = ui.settle(2, "setup_heights_tab")?;
    let saw_heights = ui.has_text_containing("Clearance") || ui.has_text_containing("Retract");
    cap.rotary_and_heights_tabs_exercised = r_center && r_align && saw_heights;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

// ── Scenario 4: Modular Fixture Plate Editor (Presets, Pins, Clamps, Snapping, Badges) ───────────

pub(super) fn configure_fixture_plate_presets_and_grid(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_start")?;

    if ui.select_combo_containing("+ Fixture Plate", "SMW Metric 20")? {
        cap.plate_added_via_menu = ui.app.project().setups[0]
            .fixtures
            .iter()
            .any(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }));
    }

    for opt in ["1/2", "Micro 10", "SMW Metric 20"] {
        if ui.select_row_combo_containing("Preset", opt)? {
            cap.presets_switched_count += 1;
        }
    }

    let pat_ch = ui.select_row_combo_containing("Hole Pattern", "Alternating Checkerboard")?;
    let z_ch = ui.select_row_combo_containing("Top Z Ref", "WCS Origin")?;
    cap.hole_pattern_and_zref_switched = pat_ch && z_ch;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_fixture_plate_pins_and_clamps(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_hw_start")?;
    if ui.select_combo_containing("+ Fixture Plate", "SMW Metric 20")? {
        cap.plate_added_via_menu = true;
    }
    let _ = ui.select_row_combo_containing("Hole Pattern", "Alternating Checkerboard")?;
    fixture_plate_exercise_pins(&mut ui, &mut cap)?;
    fixture_plate_exercise_clamps(&mut ui, &mut cap)?;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn fixture_plate_exercise_pins(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturePlateCapture,
) -> Result<(), StepError> {
    let mut added_both = true;
    for _ in 0..2 {
        if !ui.click_exact("+ Pin")? {
            added_both = false;
        }
    }
    if let Some(FixtureKind::FixturePlate { pins, .. }) =
        ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
    {
        cap.pins_added_count = pins.len();
    }
    if added_both {
        let switched = ui.click_exact_last("Ref Datum")?;
        if let Some(FixtureKind::FixturePlate { pins, .. }) =
            ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
        {
            cap.ref_datum_pin_switched = switched
                && pins.len() >= 2
                && pins[1].is_reference_datum
                && !pins[0].is_reference_datum;
        }
    }

    if let Some(col_rect) =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "col ", false)
    {
        let _ = ui.step(click_primary(col_rect.center()), "edit_pin_col")?;
        let _ = ui.step(
            vec![
                crate::builders::gui_harness::key_press(egui::Key::A, egui::Modifiers::COMMAND),
                crate::builders::gui_harness::key_press(
                    egui::Key::Backspace,
                    egui::Modifiers::NONE,
                ),
                egui::Event::Text("0".to_string()),
                crate::builders::gui_harness::key_press(egui::Key::Enter, egui::Modifiers::NONE),
            ],
            "set_pin_col_0",
        )?;
        let _ = ui.settle(2, "pin_invalid_check")?;
        cap.slot_error_banner_rendered =
            ui.has_text_containing("slot error") || ui.has_text_containing("ERR");
        if ui.click_exact("Snap")? {
            cap.pin_snapped_to_valid_hole = !ui.has_text_containing("slot error");
        }
    }

    if let Some(pin_rect) = find_text_rect(&ui.last_shapes, "Pin 2") {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, pin_rect.center().y, pin_rect.right());
        if let Some(trash) = clusters.last() {
            ui.click_pos(trash.center(), "del_pin_2")?;
            if let Some(FixtureKind::FixturePlate { pins, .. }) =
                ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
            {
                cap.pin_deleted = pins.len() == 1;
            }
        }
    }
    Ok(())
}

fn fixture_plate_exercise_clamps(
    ui: &mut UiDriver<'_>,
    cap: &mut SetupFixturePlateCapture,
) -> Result<(), StepError> {
    let mut added_both = true;
    for _ in 0..2 {
        if !ui.click_exact("+ Clamp")? {
            added_both = false;
        }
    }
    if let Some(FixtureKind::FixturePlate { clamps, .. }) =
        ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
    {
        cap.clamps_added_count = clamps.len();
    }
    if added_both {
        let yaw_step = ui.click_exact("+90°")?;
        let snap_cl = ui.click_exact_last("Snap")?;
        cap.clamp_snapped_and_rotated = yaw_step && snap_cl;
    }

    if let Some(clamp_rect) = find_text_rect(&ui.last_shapes, "Clamp 2") {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, clamp_rect.center().y, clamp_rect.right());
        if let Some(trash) = clusters.last() {
            ui.click_pos(trash.center(), "del_clamp_2")?;
            if let Some(FixtureKind::FixturePlate { clamps, .. }) =
                ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
            {
                cap.clamp_deleted = clamps.len() == 1;
            }
        }
    }
    Ok(())
}

// ── Scenario 5: Multi-Part Placements Card ───────────────────────────────────────────────────────

pub(super) fn prepare_multipart_setup_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc1 = import_plate_step_into_app(app, "mp1")?;
    let doc2 = doc1.clone();
    let mut project = ProjectDocument::new(format!("Multi-Part R3 {suffix}"));
    project.models = vec![
        ModelEntry {
            id: "part_alpha".to_string(),
            path: "alpha_bracket.step".to_string(),
            sha256: String::new(),
            role: ModelRole::Part,
            unit_override: None,
            transform: ModelTransform::IDENTITY,
        },
        ModelEntry {
            id: "part_beta".to_string(),
            path: "beta_cover.step".to_string(),
            sha256: String::new(),
            role: ModelRole::Part,
            unit_override: None,
            transform: ModelTransform::IDENTITY,
        },
    ];
    let mut part_cads = BTreeMap::new();
    part_cads.insert("part_alpha".to_string(), doc1);
    part_cads.insert("part_beta".to_string(), doc2);
    app.install_headless_multimodel_scene(project, part_cads, 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    Ok(())
}

pub(super) fn configure_multipart_inclusion_and_arrange(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupMultiPartCapture, StepError> {
    let mut cap = SetupMultiPartCapture {
        initial_part_count: app.project().models.len(),
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "mp_start")?;

    if let Some(beta_rect) =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "beta_cover", false)
    {
        let cb_pos = egui::pos2((beta_rect.left() - 14.0).max(4.0), beta_rect.center().y);
        ui.click_pos(cb_pos, "exclude_beta")?;
        let excluded_seen = ui.has_text_containing("Excluded")
            && ui.app.project().setups[0]
                .part_placements
                .iter()
                .any(|p| p.model_id == "part_beta" && !p.included);
        ui.click_pos(cb_pos, "reinclude_beta")?;
        let reincluded = ui.app.project().setups[0]
            .part_placements
            .iter()
            .all(|p| p.included);
        cap.excluded_and_reincluded_part = excluded_seen && reincluded;
    }

    if ui.click_exact("Arrange Parts in XY")? {
        let pls = &ui.app.project().setups[0].part_placements;
        cap.arranged_parts_in_xy = pls.len() >= 2
            && (pls[1].transform.translate_mm[0] - pls[0].transform.translate_mm[0]).abs() > 10.0;
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn configure_multipart_gizmo_and_presets(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupMultiPartCapture, StepError> {
    let mut cap = SetupMultiPartCapture {
        initial_part_count: app.project().models.len(),
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "mp_gizmo_start")?;

    let _ = ui.select_row_combo_containing("Active Part", "alpha_bracket")?;
    let _ = ui.settle(2, "mp_selected_alpha")?;
    for btn in ["Move (G)", "Snap", "Rotate (R)", "Snap", "Off"] {
        let ok = ui.click_exact(btn)?;
        match btn {
            "Move (G)"
                if ok
                    && ui.app.part_gizmo_state().enabled
                    && ui.app.part_gizmo_state().mode == PartGizmoMode::Translate =>
            {
                cap.gizmo_modes_cycled += 1;
            }
            "Rotate (R)"
                if ok
                    && ui.app.part_gizmo_state().enabled
                    && ui.app.part_gizmo_state().mode == PartGizmoMode::Rotate =>
            {
                cap.gizmo_modes_cycled += 1;
            }
            "Off" if ok && !ui.app.part_gizmo_state().enabled => {
                cap.gizmo_modes_cycled += 1;
            }
            _ => {}
        }
    }

    for btn in [
        "Y-Up -> Z-Up (+90 X)",
        "Center XY",
        "Drop Bottom to Z=0",
        "Align Top to Z=0",
    ] {
        if ui.click_exact(btn)? {
            cap.part_orientation_presets_applied += 1;
        }
    }
    if ui.click_exact("Reset Part Placement")? {
        cap.part_placement_reset = ui.app.project().setups[0]
            .part_placements
            .iter()
            .find(|p| p.model_id == "part_alpha")
            .is_some_and(|p| p.transform.is_identity());
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}
