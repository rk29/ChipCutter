//! Milestone `p45-m8` closing GUI driver implementations for Scenarios 8, 9, and 10:
//! - Single-part & multi-part viewport Lay Flat / Align Edge orientation (`picking.rs`)
//! - Command Palette execution (`commands.rs`), bottom status bar (`status_bar.rs`),
//!   Diagnostics Log filtering (`diagnostics.rs`), & full tiled workspace modes (`pane_behavior.rs`)
//! - Interactive Soft Jaw (`soft_jaws.rs`), Fixture Plate (`fixture_plate.rs`), & Vector Import
//!   (`vector_import_modal.rs`) wizard option toggles.

use std::sync::Arc;

use chip_cad::PartKey;
use chip_demos::SampleId;
use chip_gui::{
    WorkspacePane,
    app::{ChipCutterApp, headless_api::HeadlessSimOptions},
    panels::{
        AlignEdgeTarget, InspectorFocus, ViewportPickMode, command_palette::CommandId,
        machine_manager::MachineEditorTab,
    },
};
use chip_math::DVec3;
use chip_sim::{
    SimComputeBackendChoice, SimDiagnostic, SimEngineKind, SimIssueKind, SimResolution,
    SimSeverity, SimVerificationConfig,
};

use crate::{
    builders::{
        geometry::build_parametric_multi_body_step,
        gui_harness::assert_modal_stability_and_ascii_glyphs,
    },
    driver::{
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture, GuiM8WizardsVectorCapture,
        GuiR4Outcome,
    },
    registry::StepError,
    steps::params::M8ModalOptionsParam,
};

use super::{
    HEADLESS_GUI_TIMEOUT, MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, click_rendered_label,
    make_temp_dir, pump_checked_frame,
};

// ── Scenario 8: Single-Part & Multi-Part Viewport Lay Flat & Align Edge Picks ─────────────────

pub(super) fn run_m8_picking_orientation_apply(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8PickingOrientationCapture::default();
    let mut ft = 1.0_f64;

    // 1. Single-part Lay Flat & Align Edge orientation (`picking.rs` single-part branch).
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    let undo_start = app.undo_len();
    app.set_selected_setup_part(None);
    app.apply_lay_flat_face_headless(0, DVec3::new(1.0, 0.0, 0.0));
    cap.single_part_lay_flat_applied = app.undo_len() > undo_start;

    let undo_mid = app.undo_len();
    app.apply_align_edge_headless(0, DVec3::new(0.0, 1.0, 0.0), AlignEdgeTarget::PosX);
    app.apply_align_edge_headless(0, DVec3::new(1.0, 0.0, 0.0), AlignEdgeTarget::PosY);
    cap.single_part_align_edge_applied = app.undo_len() > undo_mid;

    let (_, _, v1) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    cap.exotic_glyph_violations.extend(v1);

    // 2. Multi-body STEP setup Lay Flat & Align Edge (`picking.rs` multi-part placement branch).
    let tmp = make_temp_dir("m8_pick_orient")?;
    let step_path = tmp.join("two_body_pick.step");
    let step_txt = build_parametric_multi_body_step(
        "two_body_pick.step",
        &[
            ("PartA", [0.0, 0.0, 0.0], [40.0, 30.0, 12.0]),
            ("PartB", [55.0, 0.0, 0.0], [30.0, 25.0, 10.0]),
        ],
    );
    std::fs::write(&step_path, step_txt)
        .map_err(|e| StepError::Execution(format!("write multi-body STEP: {e}")))?;
    app.spawn_step_file_load_headless(step_path, ctx);
    if !app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT) {
        return Err(StepError::Execution(
            "timed out loading multi-body STEP for orientation picks".to_string(),
        ));
    }

    let mid = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "model_1".to_string());
    app.set_selected_setup_part(Some(PartKey::model_body(mid, 0)));
    let undo_mb1 = app.undo_len();
    app.apply_lay_flat_face_headless(0, DVec3::new(0.0, 1.0, 0.0));
    cap.multi_part_lay_flat_applied = app.undo_len() > undo_mb1;

    let undo_mb2 = app.undo_len();
    app.apply_align_edge_headless(0, DVec3::new(0.0, 1.0, 0.0), AlignEdgeTarget::PosX);
    app.apply_align_edge_headless(0, DVec3::new(1.0, 0.0, 0.0), AlignEdgeTarget::PosY);
    cap.multi_part_align_edge_applied = app.undo_len() > undo_mb2;
    cap.undo_count_after_picks = app.undo_len();

    let (_, _, v2) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    cap.exotic_glyph_violations.extend(v2);

    let _ = std::fs::remove_dir_all(&tmp);
    Ok(GuiR4Outcome::M8PickingOrientation(cap))
}

// ── Scenario 9: Command Palette, Bottom Status Bar & Diagnostics Log Filtering ──────────────────

pub(super) fn run_m8_palette_status_diagnostics(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8PaletteStatusDiagCapture::default();
    let mut ft = 1.0_f64;

    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;

    // Execute every non-dialog CommandId across authoring, view, theme, units, and modal openers
    // (`app/commands.rs` `execute_palette_command`).
    let ops_before = app.project().setups[0].operations.len();
    let add_op_cmds = [
        CommandId::AddOpAdaptive2D,
        CommandId::AddOpFacing,
        CommandId::AddOpContour2D,
        CommandId::AddOpPocket2D,
        CommandId::AddOpDrillBore,
        CommandId::AddOpThreadMill,
        CommandId::AddOpSlotUndercut,
        CommandId::AddOpDovetail,
        CommandId::AddOpChamferTrace,
        CommandId::AddOpVCarve,
        CommandId::AddOpAdaptive3D,
        CommandId::AddOpWaterline3D,
        CommandId::AddOpParallel3D,
        CommandId::AddOpScallop3D,
        CommandId::AddOpPencil3D,
        CommandId::AddOpDeburr3D,
        CommandId::AddOpUndercut3D,
        CommandId::AddOpRotary2Linear,
        CommandId::AddOpRotary4AxisSim,
    ];
    for cmd in add_op_cmds {
        app.run_palette_command(cmd, ctx);
        cap.palette_commands_executed += 1;
    }
    cap.ops_created_via_palette = app.project().setups[0]
        .operations
        .len()
        .saturating_sub(ops_before);

    let other_cmds = [
        CommandId::DuplicateOperation,
        CommandId::MoveOperationUp,
        CommandId::MoveOperationDown,
        CommandId::NewSketchSetupXy,
        CommandId::ToggleMeasureTool,
        CommandId::ToggleMeasureTool,
        CommandId::ToggleReachHeatmap,
        CommandId::ToggleReachHeatmap,
        CommandId::ToggleOrthoPerspective,
        CommandId::ToggleOrthoPerspective,
        CommandId::AlignViewSetupTop,
        CommandId::FitToViewport,
        CommandId::SwitchUnitsInch,
        CommandId::SwitchUnitsMillimeter,
        CommandId::ToggleThemeDarkLight,
        CommandId::ToggleThemeDarkLight,
        CommandId::ToggleCuttingSpeedHeatmap,
        CommandId::ToggleFinishEstimateHeatmap,
        CommandId::OpenGCodePreview,
        CommandId::OpenDiagnosticsLog,
        CommandId::OpenMcpSettings,
        CommandId::OpenSettings,
        CommandId::OpenAboutModal,
        CommandId::OpenShortcutCheatsheet,
        CommandId::OpenToolLibrary,
        CommandId::OpenMachineManager,
        CommandId::OpenProjectProperties,
        CommandId::NewTab,
        CommandId::CloseTab,
        CommandId::OpenSampleGallery,
        CommandId::ResetWorkspaceLayout,
    ];
    for cmd in other_cmds {
        app.run_palette_command(cmd, ctx);
        cap.palette_commands_executed += 1;
        app.close_all_modals();
    }

    // Run fast simulation and attach mixed Critical / Warning diagnostics to exercise DiagnosticsLog filters.
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    let mut sim_res = {
        let _permit = super::GuiWorkerPermit::acquire();
        app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        app.simulate_setup_with_options_headless(
            ctx,
            0,
            &HeadlessSimOptions {
                engine: SimEngineKind::Heightmap,
                resolution: SimResolution::Standard,
                backend_choice: SimComputeBackendChoice::Cpu,
                verify_config: SimVerificationConfig::default(),
                initial_stock_from_part: false,
                tolerance_mm: None,
                cl_override: None,
                auto_generate_if_needed: true,
            },
            HEADLESS_GUI_TIMEOUT,
        )
        .map_err(StepError::Execution)?
    };
    sim_res.diagnostics.push(SimDiagnostic {
        severity: SimSeverity::CriticalError,
        kind: SimIssueKind::RapidIntoStock,
        op_idx: 0,
        op_id: "op_1".to_string(),
        op_name: "Facing".to_string(),
        tool_number: 1,
        global_seg_idx: 1,
        timeline_time_sec: 0.25,
        location_wcs: DVec3::new(5.0, 5.0, 1.0),
        max_excess_mm: 2.0,
        message: "Critical G0 rapid into uncut stock".to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    });
    sim_res.diagnostics.push(SimDiagnostic {
        severity: SimSeverity::Warning,
        kind: SimIssueKind::UnsafeVerticalPlunge,
        op_idx: 0,
        op_id: "op_1".to_string(),
        op_name: "Facing".to_string(),
        tool_number: 1,
        global_seg_idx: 2,
        timeline_time_sec: 0.5,
        location_wcs: DVec3::new(10.0, 10.0, 0.0),
        max_excess_mm: 0.4,
        message: "Center-cutting plunge warning".to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    });
    app.install_headless_simulation(0, Arc::new(sim_res), None);

    for filter_btn in [
        "Jump to Move",
        "Copy All",
        "All",
        "Errors",
        "Warnings",
        "Clear",
    ] {
        if click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            filter_btn,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
            &mut cap.exotic_glyph_violations,
        ) {
            cap.diagnostics_filters_exercised += 1;
        }
    }

    // Render InspectorFocus::CadEntity on a 3D mesh model (`pane_behavior.rs` L1297-L1328) and
    // InspectorFocus::Tool (`pane_behavior.rs` L1213-L1243).
    app.load_catalog_sample_headless(ctx, SampleId::SculptedMeshDome)
        .map_err(StepError::Execution)?;
    app.set_inspector_focus(InspectorFocus::CadEntity);
    let (_, _, v_mesh_insp) =
        pump_checked_frame(ctx, egui::vec2(520.0, 1600.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    cap.exotic_glyph_violations.extend(v_mesh_insp);
    if !app.project().tools.is_empty() {
        app.set_inspector_focus(InspectorFocus::ProjectTool { tool_idx: 0 });
        let (_, _, v_tool_insp) =
            pump_checked_frame(ctx, egui::vec2(520.0, 1600.0), &mut ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Inspector);
            });
        cap.exotic_glyph_violations.extend(v_tool_insp);
    }

    // Render full tiled workspace frames across multiple pick modes & status bar states
    // (`app/pane_behavior.rs` + `app/status_bar.rs`).
    for pick in [
        ViewportPickMode::InspectEntity,
        ViewportPickMode::Measure,
        ViewportPickMode::PickSetupLayFlatFace { setup_idx: 0 },
        ViewportPickMode::PickSetupAlignEdge {
            setup_idx: 0,
            target_axis: AlignEdgeTarget::PosX,
        },
    ] {
        app.set_pick_mode(pick);
        let (_, ws_texts, v_ws) =
            pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_workspace_frame(ui);
            });
        cap.exotic_glyph_violations.extend(v_ws);
        if !ws_texts.is_empty() {
            cap.workspace_modes_rendered += 1;
        }
        if ws_texts
            .iter()
            .any(|t| t.contains("MCP") || t.contains("mm") || t.contains("Setup"))
        {
            cap.status_bar_rendered = true;
        }
    }
    app.set_pick_mode(ViewportPickMode::InspectEntity);

    Ok(GuiR4Outcome::M8CommandPaletteStatusDiagnostics(cap))
}

// ── Scenario 10: Interactive Soft Jaw, Fixture Plate & Vector Import Modal Option Toggles ────

pub(super) fn run_m8_modal_options(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    opt: M8ModalOptionsParam,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiM8WizardsVectorCapture::default();
    let mut ft = 1.0_f64;

    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;

    match opt {
        M8ModalOptionsParam::SoftJaw => {
            run_m8_soft_jaw_options(app, ctx, &mut ft, &mut cap)?;
        }
        M8ModalOptionsParam::FixturePlate => {
            run_m8_fixture_plate_options(app, ctx, &mut ft, &mut cap)?;
        }
        M8ModalOptionsParam::VectorImport => {
            run_m8_vector_import_options(app, ctx, &mut ft, &mut cap)?;
            run_m8_machine_manager_rotary_tabs(app, ctx, &mut ft, &mut cap);
        }
    }

    Ok(GuiR4Outcome::M8WizardsVectorOptions(cap))
}

fn run_m8_soft_jaw_options(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    cap: &mut GuiM8WizardsVectorCapture,
) -> Result<(), StepError> {
    app.open_soft_jaw_wizard_modal(0);
    let sj_stab = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Soft Jaw Wizard",
        "chipcutter_soft_jaw_wizard_modal",
        MODAL_SCREEN,
        ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.soft_jaw_stability = Some(sj_stab);
    for lbl in ["Al 0.05", "3DP 0.15", "Advanced Tool & WCS Overrides"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            lbl,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            &mut cap.exotic_glyph_violations,
        );
    }
    let (_, sj_texts, v_sj) = pump_checked_frame(ctx, MODAL_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.exotic_glyph_violations.extend(v_sj);
    cap.soft_jaw_options_rendered = sj_texts
        .iter()
        .any(|t| t.contains("Jaw") || t.contains("Soft") || t.contains("Vise"));
    app.close_all_modals();
    Ok(())
}

fn run_m8_fixture_plate_options(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    cap: &mut GuiM8WizardsVectorCapture,
) -> Result<(), StepError> {
    app.open_fixture_plate_wizard_modal(0);
    let fp_stab = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Fixture Plate Wizard",
        "chipcutter_fixture_plate_wizard_modal",
        MODAL_SCREEN,
        ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.fixture_plate_stability = Some(fp_stab);
    for lbl in [
        "0",
        "4",
        "2",
        "Emit Probe Macro Header in G-Code",
        "Advanced Tool & WCS Overrides",
    ] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            lbl,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            &mut cap.exotic_glyph_violations,
        );
    }
    let (_, fp_texts, v_fp) = pump_checked_frame(ctx, MODAL_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.exotic_glyph_violations.extend(v_fp);
    cap.fixture_plate_options_rendered = fp_texts
        .iter()
        .any(|t| t.contains("Plate") || t.contains("Dowel") || t.contains("Grid"));
    app.close_all_modals();
    Ok(())
}

fn run_m8_vector_import_options(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    cap: &mut GuiM8WizardsVectorCapture,
) -> Result<(), StepError> {
    let tmp = make_temp_dir("m8_vec_modal")?;
    let svg_path = tmp.join("m8_badge.svg");
    std::fs::write(
        &svg_path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60"><rect x="5" y="5" width="90" height="50"/><circle cx="50" cy="30" r="15"/></svg>"#,
    )
    .map_err(|e| StepError::Execution(format!("write SVG: {e}")))?;
    app.open_vector_import_modal(Some(svg_path));
    let mut vec_texts = Vec::new();
    for _ in 0..3 {
        let (_, t, v_vec) = pump_checked_frame(ctx, MODAL_SCREEN, ft, Vec::new(), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        cap.exotic_glyph_violations.extend(v_vec);
        vec_texts = t;
    }
    for lbl in ["96 DPI", "72 DPI", "Millimeters", "Inches"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            lbl,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            &mut cap.exotic_glyph_violations,
        );
    }
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Start New Pure-2D Sheet Job",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut cap.exotic_glyph_violations,
    );
    cap.vector_import_options_rendered = vec_texts.iter().any(|t| {
        t.contains("Vector")
            || t.contains("SVG")
            || t.contains("DXF")
            || t.contains("Import")
            || t.contains("Sketch")
    });
    app.close_all_modals();
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

fn run_m8_machine_manager_rotary_tabs(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    cap: &mut GuiM8WizardsVectorCapture,
) {
    app.open_machine_manager_modal(Some("makera_carvera_air"));
    for lbl in ["Clone", "Create Clone"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            lbl,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            &mut cap.exotic_glyph_violations,
        );
    }
    for tab in [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ] {
        app.machine_manager_modal_mut().tab = tab;
        let (_, _, v_mm) =
            pump_checked_frame(ctx, egui::vec2(1280.0, 1400.0), ft, Vec::new(), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
        cap.exotic_glyph_violations.extend(v_mm);
    }
    app.close_all_modals();
}
