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

    if ui.click_exact("Mirror ±X / ±Y")? {
        cap.asymmetric_xy_toggled = ui.has_text_containing("Side -X Margin")
            && matches!(
                ui.app.project().setups[0].stock,
                StockConfig::RelativeBox {
                    symmetric_xy: false,
                    ..
                }
            );
    }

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

pub(super) fn prepare_pure2d_stock_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let mut pure2d_proj = ProjectDocument::new(format!("Pure2D Stock Check {suffix}"));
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
    app.install_headless_project_only(pure2d_proj, None, 0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);
    Ok(())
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
        let linked = ui.app.project().setups[1].carryover_from_setup_id.is_some();
        cap.carryover_linked_to_setup1 = linked;
        cap.carryover_dirty_warning_visible = dirty_warn_seen;
        cap.carryover_enabled_on_setup2 = linked && dirty_warn_seen;
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn inspect_pure2d_stock_views(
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

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "pure2d_rel")?;
    let saw_sheet = ui.has_text_containing("Sheet Thickness (Z)");
    let _ = ui.select_combo_exact("Relative Box Stock", "Fixed-Size Box Stock")?;
    let saw_pure2d_anchor = ui.has_text_containing("Pure-2D Anchor");
    cap.pure_2d_stock_rendered = saw_sheet && saw_pure2d_anchor;
    cap.frames_audited = ui.frames_audited;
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

pub(super) fn reset_wcs_target_bodies(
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
    cap.target_bodies_filtered_and_reset =
        reset_clicked && ui.app.project().setups[0].target_bodies.is_empty();
    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn migrate_wcs_legacy_pose(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_migrate_initial")?;
    if ui.click_exact("Migrate Pose to Active Setup")? {
        cap.legacy_pose_migrated = !ui.app.project().setups[0].model_transform.is_identity();
    }
    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn clear_wcs_legacy_pose(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_clear_initial")?;
    if ui.click_exact("Clear Legacy Pose")? {
        cap.legacy_pose_cleared_on_secondary = ui
            .app
            .project()
            .primary_part_model_index()
            .and_then(|idx| ui.app.project().models.get(idx))
            .is_some_and(|m| m.transform.rotate_deg.iter().all(|v| v.abs() < 1e-6));
    }
    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn apply_wcs_quick_pose_presets(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_presets_initial")?;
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
        let x_ref_is_none = matches!(
            &ui.app.project().setups[0].wcs.orientation,
            WcsOrientationMode::SelectZAndX { x_ref: None, .. }
        );
        cap.select_zx_x_ref_cleared = cleared_x && x_ref_is_none;
        cap.select_zx_mode_configured = p_z && p_x && c_x && cap.select_zx_x_ref_cleared;
    }
    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn current_fine_z_rot_deg(orientation: &WcsOrientationMode) -> f64 {
    match orientation {
        WcsOrientationMode::ModelOrientation {
            extra_z_rot_deg, ..
        }
        | WcsOrientationMode::SelectZAndX {
            extra_z_rot_deg, ..
        }
        | WcsOrientationMode::SelectXYPlane {
            extra_z_rot_deg, ..
        } => *extra_z_rot_deg,
    }
}

pub(super) fn configure_wcs_select_xy_and_set_fine_rot(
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
    }

    let orient = &ui.app.project().setups[0].wcs.orientation;
    cap.select_xy_plane_active = matches!(orient, WcsOrientationMode::SelectXYPlane { .. });
    cap.fine_z_rot_deg = current_fine_z_rot_deg(orient);
    cap.undo_recorded = ui.app.undo_len() > 0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn reset_wcs_fine_rot(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupWcsOrientationCapture, StepError> {
    let mut cap = SetupWcsOrientationCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "wcs_fine_z_reset_start")?;
    let clicked = ui.click_exact("0°")?;
    let orient = &ui.app.project().setups[0].wcs.orientation;
    cap.select_xy_plane_active = matches!(orient, WcsOrientationMode::SelectXYPlane { .. });
    cap.fine_z_rot_deg = current_fine_z_rot_deg(orient);
    cap.fine_z_rot_reset = clicked && cap.fine_z_rot_deg.abs() < 1e-6;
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
    for btn in ["Mid", "Bot", "Top", "Show 27-pt overlay"] {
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
        let mut toggles_ok = true;
        for lbl in ["Include base body", "Include under-stock parallels"] {
            if !ui.click_exact(lbl)? {
                toggles_ok = false;
            }
        }
        let _ = ui.select_row_combo_containing("Clamp Axis", "X")?;
        let _ = ui.edit_row_value("Max Jaw Opening", "10")?;
        let _ = ui.settle(2, "vise_capacity_banner")?;
        let cap_banner = ui.has_text_containing("exceeds vise max jaw opening");
        cap.vise_presets_and_capacity_exercised = p_inc && j_step && toggles_ok && cap_banner;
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

pub(super) fn toggle_fixtures_display_and_avoidance(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "fix_toggle_start")?;

    let vis_before = ui.app.highlight().show_fixtures;
    let vis_clicked = ui.click_exact("Show in viewport")?;
    cap.visibility_toggled = vis_clicked && ui.app.highlight().show_fixtures != vis_before;

    let rapid_before = ui.app.project().setups[0].auto_avoid_fixtures_on_rapids;
    let rapid_clicked = ui.click_exact("Auto-avoid on rapids")?;
    cap.rapid_avoid_toggled =
        rapid_clicked && ui.app.project().setups[0].auto_avoid_fixtures_on_rapids != rapid_before;

    cap.visibility_and_rapid_avoid_toggled = cap.visibility_toggled && cap.rapid_avoid_toggled;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn seed_standard_fixtures(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "fix_seed_start")?;
    for add_btn in ["+ Toe Clamp", "+ Keep-Out", "+ Cylinder", "+ 1-2-3 Block"] {
        let _ = ui.click_exact(add_btn)?;
    }
    Ok(())
}

pub(super) fn duplicate_fixture_row(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "fix_dup_start")?;
    cap.fixture_count_before = ui.app.project().setups[0].fixtures.len();
    let mut dup_worked = false;
    if let Some(row_rect) =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "Toe Clamp 1", false)
    {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, row_rect.center().y, row_rect.right());
        if clusters.len() >= 2 {
            let dup_rect = clusters[clusters.len() - 2];
            ui.click_pos(dup_rect.center(), "dup_fixture")?;
            dup_worked = true;
        }
    }
    cap.fixture_count_after = ui.app.project().setups[0].fixtures.len();
    cap.duplicate_toggle_and_delete_worked =
        dup_worked && cap.fixture_count_after == cap.fixture_count_before + 1;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn delete_duplicated_fixture_row(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "fix_del_start")?;
    cap.fixture_count_before = ui.app.project().setups[0].fixtures.len();
    let mut del_worked = false;
    if let Some(row_rect) =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "Copy", false)
    {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, row_rect.center().y, row_rect.right());
        if let Some(del_rect) = clusters.last() {
            ui.click_pos(del_rect.center(), "del_fixture")?;
            del_worked = true;
        }
    }
    cap.fixture_count_after = ui.app.project().setups[0].fixtures.len();
    cap.duplicate_toggle_and_delete_worked =
        del_worked && cap.fixture_count_after + 1 == cap.fixture_count_before;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn align_setup_rotary_tab(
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
    cap.rotary_alignment_executed = r_center && r_align;
    cap.rotary_and_heights_tabs_exercised = cap.rotary_alignment_executed;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn inspect_setup_heights_tab(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturesCatalogCapture, StepError> {
    let mut cap = SetupFixturesCatalogCapture::default();
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Heights);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "setup_heights_tab")?;
    cap.heights_controls_rendered =
        ui.has_text_containing("Clearance") || ui.has_text_containing("Retract");
    cap.rotary_and_heights_tabs_exercised = cap.heights_controls_rendered;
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

pub(super) fn add_smw_fixture_plate_precondition(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_hw_start")?;
    if !ui.select_combo_containing("+ Fixture Plate", "SMW Metric 20")? {
        return Err(StepError::Execution(
            "failed to add SMW Metric 20 fixture plate".to_string(),
        ));
    }
    let _ = ui.select_row_combo_containing("Hole Pattern", "Alternating Checkerboard")?;
    Ok(())
}

pub(super) fn mount_fixture_plate_pins_and_ref_datum(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture {
        plate_added_via_menu: true,
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_pins_start")?;
    let mut added_both = true;
    for _ in 0..2 {
        if !ui.click_exact("+ Pin")? {
            added_both = false;
        }
    }
    if added_both {
        let switched = ui.click_exact_last("Ref Datum")?;
        if let Some(FixtureKind::FixturePlate { pins, .. }) =
            ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
        {
            cap.pins_added_count = pins.len();
            cap.current_pin_count = pins.len();
            cap.ref_datum_pin_switched = switched
                && pins.len() >= 2
                && pins[1].is_reference_datum
                && !pins[0].is_reference_datum;
        }
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn seed_invalid_fixture_plate_pin(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    {
        let mut ui = UiDriver::inspector(app, ctx);
        let _ = ui.settle(2, "plate_hw_start")?;
        if !ui.select_combo_containing("+ Fixture Plate", "SMW Metric 20")? {
            return Err(StepError::Execution(
                "failed to add SMW Metric 20 fixture plate".to_string(),
            ));
        }
    }
    let _ = mount_fixture_plate_pins_and_ref_datum(app, ctx)?;
    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_invalid_pin_prep")?;
    let col_rect =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "col ", false)
            .ok_or_else(|| {
                StepError::Execution("failed to locate pin column input for invalid slot".into())
            })?;
    let _ = ui.step(click_primary(col_rect.center()), "edit_pin_col")?;
    let _ = ui.step(
        vec![
            crate::builders::gui_harness::key_press(egui::Key::A, egui::Modifiers::COMMAND),
            crate::builders::gui_harness::key_press(egui::Key::Backspace, egui::Modifiers::NONE),
            egui::Event::Text("0".to_string()),
            crate::builders::gui_harness::key_press(egui::Key::Enter, egui::Modifiers::NONE),
        ],
        "set_pin_col_0",
    )?;
    let _ = ui.select_row_combo_containing("Hole Pattern", "Alternating Checkerboard")?;
    let _ = ui.settle(2, "pin_invalid_check")?;
    if !(ui.has_text_containing("slot error") || ui.has_text_containing("ERR")) {
        return Err(StepError::Execution(
            "expected slot error banner after moving pin to invalid checkerboard column".into(),
        ));
    }
    Ok(())
}

pub(super) fn snap_invalid_fixture_plate_pin(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture {
        plate_added_via_menu: true,
        slot_error_banner_rendered: true,
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_snap_pin_start")?;
    let snapped = ui.click_exact("Snap")?;
    cap.slot_error_currently_absent = snapped && !ui.has_text_containing("slot error");
    cap.pin_snapped_to_valid_hole = cap.slot_error_currently_absent;
    if let Some(FixtureKind::FixturePlate { pins, .. }) =
        ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
    {
        cap.current_pin_count = pins.len();
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn delete_fixture_plate_pin2(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture {
        plate_added_via_menu: true,
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_del_pin_start")?;
    if let Some(pin_rect) = find_text_rect(&ui.last_shapes, "Pin 2") {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, pin_rect.center().y, pin_rect.right());
        if let Some(trash) = clusters.last() {
            ui.click_pos(trash.center(), "del_pin_2")?;
        }
    }
    if let Some(FixtureKind::FixturePlate { pins, .. }) =
        ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
    {
        cap.current_pin_count = pins.len();
        cap.pin_deleted = pins.len() == 1;
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn mount_rotate_snap_fixture_plate_clamps(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture {
        plate_added_via_menu: true,
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_clamps_start")?;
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
        cap.current_clamp_count = clamps.len();
    }
    if added_both {
        let yaw_step = ui.click_exact("+90°")?;
        let snap_cl = ui.click_exact_last("Snap")?;
        cap.clamp_snapped_and_rotated = yaw_step && snap_cl;
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn delete_fixture_plate_clamp2(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<SetupFixturePlateCapture, StepError> {
    let mut cap = SetupFixturePlateCapture {
        plate_added_via_menu: true,
        ..Default::default()
    };
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "plate_del_clamp_start")?;
    if let Some(clamp_rect) = find_text_rect(&ui.last_shapes, "Clamp 2") {
        let clusters =
            trailing_widget_clusters(&ui.last_shapes, clamp_rect.center().y, clamp_rect.right());
        if let Some(trash) = clusters.last() {
            ui.click_pos(trash.center(), "del_clamp_2")?;
        }
    }
    if let Some(FixtureKind::FixturePlate { clamps, .. }) =
        ui.app.project().setups[0].fixtures.first().map(|f| &f.kind)
    {
        cap.current_clamp_count = clamps.len();
        cap.clamp_deleted = clamps.len() == 1;
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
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

fn click_beta_cover_checkbox(ui: &mut UiDriver<'_>, tag: &str) -> Result<bool, StepError> {
    if let Some(beta_rect) =
        super::ui_helpers::find_visible_text_rect_containing(&ui.last_shapes, "beta_cover", false)
    {
        let cb_pos = egui::pos2((beta_rect.left() - 14.0).max(4.0), beta_rect.center().y);
        ui.click_pos(cb_pos, tag)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub(super) fn exclude_multipart_beta(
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
    let _ = ui.settle(2, "mp_exclude_start")?;
    if click_beta_cover_checkbox(&mut ui, "exclude_beta")? {
        cap.excluded_badge_rendered = ui.has_text_containing("Excluded");
        cap.beta_currently_excluded = ui.app.project().setups[0]
            .part_placements
            .iter()
            .any(|p| p.model_id == "part_beta" && !p.included);
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn reinclude_multipart_beta(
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
    let _ = ui.settle(2, "mp_reinclude_start")?;
    if click_beta_cover_checkbox(&mut ui, "reinclude_beta")? {
        cap.all_parts_currently_included = ui.app.project().setups[0]
            .part_placements
            .iter()
            .all(|p| p.included);
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn arrange_multipart_xy(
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
    let _ = ui.settle(2, "mp_arrange_start")?;
    if ui.click_exact("Arrange Parts in XY")? {
        let pls = &ui.app.project().setups[0].part_placements;
        cap.arranged_parts_in_xy = pls.len() >= 2
            && (pls[1].transform.translate_mm[0] - pls[0].transform.translate_mm[0]).abs() > 10.0;
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn select_alpha_active_part(ui: &mut UiDriver<'_>) -> Result<(), StepError> {
    let _ = ui.select_row_combo_containing("Active Part", "alpha_bracket")?;
    let _ = ui.settle(2, "mp_selected_alpha")?;
    Ok(())
}

pub(super) fn activate_multipart_gizmo_move(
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
    let _ = ui.settle(2, "mp_gizmo_move_start")?;
    select_alpha_active_part(&mut ui)?;
    let _ = ui.click_exact("Move (G)")?;
    let _ = ui.click_exact("Snap")?;
    cap.gizmo_currently_enabled = ui.app.part_gizmo_state().enabled;
    cap.gizmo_mode_is_translate = ui.app.part_gizmo_state().mode == PartGizmoMode::Translate;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn activate_multipart_gizmo_rotate(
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
    let _ = ui.settle(2, "mp_gizmo_rotate_start")?;
    select_alpha_active_part(&mut ui)?;
    let _ = ui.click_exact("Rotate (R)")?;
    let _ = ui.click_exact("Snap")?;
    cap.gizmo_currently_enabled = ui.app.part_gizmo_state().enabled;
    cap.gizmo_mode_is_rotate = ui.app.part_gizmo_state().mode == PartGizmoMode::Rotate;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn disable_multipart_gizmo(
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
    let _ = ui.settle(2, "mp_gizmo_off_start")?;
    let _ = ui.click_exact("Off")?;
    cap.gizmo_currently_enabled = ui.app.part_gizmo_state().enabled;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn apply_multipart_orientation_presets(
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
    let _ = ui.settle(2, "mp_presets_start")?;
    select_alpha_active_part(&mut ui)?;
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
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn reset_multipart_placement(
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
    let _ = ui.settle(2, "mp_reset_start")?;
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
