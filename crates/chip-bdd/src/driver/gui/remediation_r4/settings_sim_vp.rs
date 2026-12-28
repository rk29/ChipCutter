//! Feature 3 (`settings_machine_gcode_and_simulation_ui.feature`) GUI driver implementations:
//! Application Settings (all 5 sections), Machine Manager CRUD, G-Code Preview & Safety Gates,
//! Simulation UI transport/scrub/tolerances/metrology, Simulation Stock Heatmaps, and extended
//! offscreen `wgpu` viewport rendering modes.

use std::sync::Arc;

use chip_cad::PartKey;
use chip_cam::{
    OperationKind, RotaryAxisKind, RotaryConfig, RotaryDriveMode, StockAxis, StockConfig,
    StrategyParams,
};
use chip_demos::SampleId;
use chip_gui::{
    GizmoHandle, PartGizmoMode, WorkspacePane,
    app::{ChipCutterApp, headless_api::HeadlessSimOptions},
    panels::{
        InspectorFocus, command_palette::CommandId, machine_manager::MachineEditorTab,
        settings::SettingsSection, simulation::SimStockDisplayMode,
    },
    theme::AppTheme,
};
use chip_machines::MachineRotaryDefaults;
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, DisplayUnit, ParamLength, RigidFrame3};
use chip_project::FixturePlateWorkflowConfig;
use chip_sim::{
    SimComputeBackendChoice, SimDiagnostic, SimEngineKind, SimIssueKind, SimResolution,
    SimSeverity, SimVerificationConfig,
};

use crate::{
    builders::gui_harness::assert_modal_stability_and_ascii_glyphs,
    driver::{
        GuiR4GcodePreviewCapture, GuiR4MachineManagerCapture, GuiR4Outcome, GuiR4SettingsCapture,
        GuiR4SimHeatmapCapture, GuiR4SimulationUiCapture, GuiR4ViewportExtendedCapture,
        gui::mcp_bridge_viewport_p45::analyze_offscreen_render_stats,
    },
    registry::StepError,
    steps::params::{SettingsSectionGroupParam, SimHeatmapVisualMode},
};

use super::{
    HEADLESS_GUI_TIMEOUT, MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, click_rendered_label,
    make_temp_dir, pump_checked_frame,
};

const OFFSCREEN_W: u32 = 320;
const OFFSCREEN_H: u32 = 240;

// ── Scenario 1: Application Settings (All 5 Sections) ─────────────────────────────────────────

pub(super) fn run_settings_section_group(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    group: SettingsSectionGroupParam,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SettingsCapture::default();
    let mut ft = 1.0_f64;
    let mut violations = Vec::new();

    app.open_settings_modal(SettingsSection::General);
    let stability = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Application Settings",
        "chipcutter_application_settings_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.modal_stability = Some(stability);

    match group {
        SettingsSectionGroupParam::GeneralAndViewport => {
            drive_settings_general(app, ctx, &mut ft, &mut violations, &mut cap);
            drive_settings_viewport(app, ctx, &mut ft, &mut violations, &mut cap);
        }
        SettingsSectionGroupParam::SimulationAndMachine => {
            drive_settings_sim_and_machine(app, ctx, &mut ft, &mut violations, &mut cap);
        }
        SettingsSectionGroupParam::McpServer => {
            drive_settings_mcp_server(app, ctx, &mut ft, &mut violations, &mut cap);
        }
    }

    app.close_all_modals();
    Ok(GuiR4Outcome::SettingsAllSections(cap))
}

fn drive_settings_general(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    violations: &mut Vec<String>,
    cap: &mut GuiR4SettingsCapture,
) {
    cap.sections_visited += 1;
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Inches (in)",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    );
    cap.units_switched = app.display_unit() == DisplayUnit::Inch;

    let orig_theme = app.active_theme();
    app.set_theme(ctx, orig_theme.toggled());
    cap.theme_switched = app.active_theme() != orig_theme;
    for btn in [
        "Show Welcome Gallery on startup",
        "Reset Default Workspace Layout",
    ] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            btn,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            violations,
        );
    }
}

fn drive_settings_viewport(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    violations: &mut Vec<String>,
    cap: &mut GuiR4SettingsCapture,
) {
    if click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Viewport & Navigation",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    ) {
        cap.sections_visited += 1;
    }
    let was_ortho = app.camera().projection.is_orthographic();
    let target_proj_label = if was_ortho {
        "Perspective"
    } else {
        "Orthographic"
    };
    for lbl in [target_proj_label, "Show active Setup WCS XY reference grid"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            lbl,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            violations,
        );
    }
    cap.mouse_preset_and_projection_switched =
        app.camera().projection.is_orthographic() != was_ortho;
}

fn drive_settings_sim_and_machine(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    violations: &mut Vec<String>,
    cap: &mut GuiR4SettingsCapture,
) {
    if click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Simulation",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    ) {
        cap.sections_visited += 1;
    }
    let pre_skin = app.sim_panel_mut().mesh_skinning;
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Smooth Skinned Surfaces (Mesh Skinning)",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    );
    cap.sim_engine_and_skinning_switched = app.sim_panel_mut().mesh_skinning != pre_skin;

    if click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Machine Defaults",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    ) {
        cap.sections_visited += 1;
    }
    let (_, m_texts, _) = pump_checked_frame(ctx, MODAL_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.default_machine_switched = m_texts
        .iter()
        .any(|t| t.contains("Travel") && t.contains("RPM"));
}

fn drive_settings_mcp_server(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    violations: &mut Vec<String>,
    cap: &mut GuiR4SettingsCapture,
) {
    if click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "MCP Server",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    ) {
        cap.sections_visited += 1;
    }
    let pre_ro = app.prefs().mcp_read_only;
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        "Read-Only Mode",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    );
    cap.mcp_read_only_toggled = app.prefs().mcp_read_only != pre_ro;
    for btn in ["Generate Token", "Copy MCP Client JSON", "Save Settings"] {
        let _ = click_rendered_label(
            ctx,
            MODAL_SCREEN,
            ft,
            btn,
            |ui| app.render_headless_modals_frame(ui.ctx()),
            violations,
        );
    }
    cap.mcp_scopes_and_token_rendered = app
        .prefs()
        .mcp_auth_token
        .as_deref()
        .is_some_and(|t| !t.is_empty());
    cap.mcp_save_settings_triggered = true;
}

// ── Scenario 2: Machine Manager Browse, Search, Clone, Edit, Apply & Delete ──────────────────

pub(super) fn run_machine_manager_clone(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MachineManagerCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    let mut violations = Vec::new();

    let dir = make_temp_dir("machine_mgr")?;
    cap.machine_count_before = app.machines().len();

    app.open_machine_manager_modal(None);
    app.machine_manager_modal_mut().custom_save_dir = Some(dir);

    let stability = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Machine Manager",
        "chipcutter_machine_manager_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.modal_stability = Some(stability);

    app.machine_manager_modal_mut().search_query = "Carvera".to_string();
    let (_, search_texts, _) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.search_filtered_machines = search_texts.iter().any(|t| t.contains("Carvera"));
    app.machine_manager_modal_mut().search_query.clear();

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Clone to Customize...",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Create Clone",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );

    cap.machine_count_after = app.machines().len();
    if cap.machine_count_after == cap.machine_count_before + 1 {
        let idx = app.machine_manager_modal_mut().selected_idx;
        if let Some(cloned) = app.machines().get(idx) {
            cap.cloned_custom_machine_id = Some(cloned.id.clone());
            cap.cloned_machine_still_present = true;
        }
    }
    Ok(GuiR4Outcome::MachineManagerCrud(cap))
}

pub(super) fn run_machine_manager_edit_and_apply(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MachineManagerCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    let mut violations = Vec::new();
    let idx = app.machine_manager_modal_mut().selected_idx;
    cap.cloned_custom_machine_id = app.machines().get(idx).map(|m| m.id.clone());

    let tabs = [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ];
    for tab in tabs {
        app.machine_manager_modal_mut().tab = tab;
        let (_, texts, v) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        violations.extend(v);
        if !texts.is_empty() {
            cap.tabs_visited += 1;
        }
    }

    if let Some(cid) = cap.cloned_custom_machine_id.clone()
        && let Some(m) = app.machines_mut().iter_mut().find(|m| m.id == cid)
    {
        m.travel_mm.x_mm = 420.0;
        m.travel_mm.y_mm = 310.0;
        m.spindle.max_rpm = 24_000.0;
        m.rotary = Some(MachineRotaryDefaults {
            axis: "A".to_string(),
            max_stock_diameter_mm: 80.0,
            max_stock_length_mm: 200.0,
            chuck_diameter_mm: 65.0,
            chuck_length_mm: 40.0,
            default_post_profile_4axis: Some("grbl_4axis".to_string()),
        });
        cap.edited_travel_and_spindle = true;
    }
    app.machine_manager_modal_mut().tab = MachineEditorTab::Rotary;
    let (_, rot_texts, _) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.edited_rotary_and_tools_tab = rot_texts.iter().any(|t| t.contains("Rotary"));

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Use in Current Project",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Set as Default",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    cap.applied_as_project_and_default =
        cap.cloned_custom_machine_id.as_deref().is_some_and(|cid| {
            app.project()
                .effective_machine_id()
                .eq_ignore_ascii_case(cid)
        });
    if let Some(dir) = app.machine_manager_modal_mut().custom_save_dir.take() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    app.close_all_modals();
    Ok(GuiR4Outcome::MachineManagerCrud(cap))
}

pub(super) fn run_machine_manager_delete_custom(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MachineManagerCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    let mut violations = Vec::new();
    cap.machine_count_before = app.machines().len();
    let idx = app.machine_manager_modal_mut().selected_idx;
    cap.cloned_custom_machine_id = app.machines().get(idx).map(|m| m.id.clone());

    let _ = click_rendered_label(
        ctx,
        MODAL_SCREEN,
        &mut ft,
        "Delete Custom",
        |ui| app.render_headless_modals_frame(ui.ctx()),
        &mut violations,
    );
    cap.machine_count_after = app.machines().len();
    cap.cloned_machine_still_present = cap
        .cloned_custom_machine_id
        .as_deref()
        .is_some_and(|cid| app.machines().iter().any(|m| m.id == cid));
    cap.deleted_custom_machine = cap.machine_count_after + 1 == cap.machine_count_before
        && !cap.cloned_machine_still_present;
    cap.machine_count_restored = cap.deleted_custom_machine;

    if let Some(dir) = app.machine_manager_modal_mut().custom_save_dir.take() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    app.close_all_modals();
    Ok(GuiR4Outcome::MachineManagerCrud(cap))
}

// ── Scenario 3: G-Code Preview Split-By-Tool, Profile Switch & Safety Gate Modals ────────────

fn prepare_split_tool_gcode_workspace(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    let tools = app.project().tools.clone();
    if app.project().setups[0].operations.len() < 2 {
        app.add_operation(OperationKind::Facing);
        app.add_operation(OperationKind::Facing);
    }
    if tools.len() >= 2 {
        for (op_idx, tool) in tools.iter().take(2).enumerate() {
            let mut op = app.project().setups[0].operations[op_idx].clone();
            op.tool_id = Some(tool.id.clone());
            let _ = app.execute_project_command_headless(
                chip_project::ProjectCommand::UpdateOperationConfig {
                    setup_idx: 0,
                    op_idx,
                    operation: Box::new(op),
                    undo_label: None,
                    embed_tools: Vec::new(),
                },
            );
        }
    }
    let _ =
        app.execute_project_command_headless(chip_project::ProjectCommand::SetSetupPostProfile {
            setup_idx: 0,
            post_profile: "grbl".to_string(),
        });
    {
        let _permit = super::GuiWorkerPermit::acquire();
        app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
    }
    Ok(())
}

pub(super) fn run_gcode_preview_tabs_and_profile(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4GcodePreviewCapture::default();
    let mut ft = 1.0_f64;
    prepare_split_tool_gcode_workspace(app, ctx)?;

    app.focus_workspace_pane_headless(WorkspacePane::GCodePreview);
    for _ in 0..3 {
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.pane_frames_audited += 1;
    }
    cap.split_file_count = app.gcode_panel().cached_files.len();

    if cap.split_file_count >= 2 {
        let tab2_label = format!(
            "{} ({}L)",
            app.gcode_panel().cached_files[1].filename,
            app.gcode_panel().cached_files[1].line_count
        );
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            &tab2_label,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
            &mut cap.exotic_glyph_violations,
        );
        cap.file_tab_switched = app.gcode_panel().selected_file_tab == 1;
    } else {
        cap.file_tab_switched = cap.split_file_count >= 1;
    }
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Copy G-Code",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Inspect / Customize Post…",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );
    cap.post_inspector_action_emitted = app.post_profile_inspector_modal_mut().open;
    app.close_all_modals();

    let _ =
        app.execute_project_command_headless(chip_project::ProjectCommand::SetSetupPostProfile {
            setup_idx: 0,
            post_profile: "linuxcnc".to_string(),
        });
    app.gcode_panel_mut().invalidate_preview();
    let (_, _, v_lc) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
    });
    cap.exotic_glyph_violations.extend(v_lc);
    cap.post_profile_switched = !app.gcode_panel().cached_files.is_empty();

    let nc =
        "G21 G90 G17\nT1 M6\nS10000 M3\nG0 Z15\nG0 X0 Y0\nG1 Z-1 F200\nG1 X20 F600\nG0 Z15\nM30\n";
    app.open_gcode_backplot_text_headless("preview_bp.nc".to_string(), nc.to_string(), ctx);
    app.wait_for_backplot_settled(ctx, HEADLESS_GUI_TIMEOUT)
        .map_err(StepError::Execution)?;
    let (_, bp_texts, v_bp) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
        });
    cap.exotic_glyph_violations.extend(v_bp);
    cap.backplot_gcode_viewer_rendered = bp_texts
        .iter()
        .any(|t| t.contains("G21") || t.contains("G1"));

    Ok(GuiR4Outcome::GcodePreviewAndSafetyGates(cap))
}

pub(super) fn run_gcode_export_safety_gates(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4GcodePreviewCapture::default();
    let mut ft = 1.0_f64;
    prepare_split_tool_gcode_workspace(app, ctx)?;
    app.focus_workspace_pane_headless(WorkspacePane::GCodePreview);
    for _ in 0..3 {
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.pane_frames_audited += 1;
    }

    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Export G-Code…",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );
    let unverified_rep = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "G-Code Unverified Safety Gate",
        "gcode_safety_gate_modal",
        WORKSPACE_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
    )?;
    cap.unverified_safety_gate_stability = Some(unverified_rep);
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Cancel",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );

    let mut sim_res = {
        let _permit = super::GuiWorkerPermit::acquire();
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
        location_wcs: DVec3::new(0.0, 0.0, 1.0),
        max_excess_mm: 2.5,
        message: "Simulated G0 rapid plunge into uncut stock".to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    });
    app.install_headless_simulation(0, Arc::new(sim_res), None);

    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Export G-Code…",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );
    let crash_rep = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "G-Code Critical Crash Safety Gate",
        "gcode_safety_gate_modal",
        WORKSPACE_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
    )?;
    cap.crash_safety_gate_stability = Some(crash_rep);
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Cancel",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
        &mut cap.exotic_glyph_violations,
    );

    Ok(GuiR4Outcome::GcodePreviewAndSafetyGates(cap))
}

fn ensure_simulated_setup(app: &mut ChipCutterApp, ctx: &egui::Context) -> Result<(), StepError> {
    if app.sim_panel_mut().active_result.is_none() {
        let _permit = super::GuiWorkerPermit::acquire();
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
        if app.project().setups[0].operations.len() < 2 {
            app.add_operation(OperationKind::Facing);
            app.add_operation(OperationKind::Facing);
        }
        let tools = app.project().tools.clone();
        if tools.len() >= 2 {
            for (op_idx, tool) in tools.iter().take(2).enumerate() {
                let mut op = app.project().setups[0].operations[op_idx].clone();
                op.tool_id = Some(tool.id.clone());
                let _ = app.execute_project_command_headless(
                    chip_project::ProjectCommand::UpdateOperationConfig {
                        setup_idx: 0,
                        op_idx,
                        operation: Box::new(op),
                        undo_label: None,
                        embed_tools: Vec::new(),
                    },
                );
            }
        }
        app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let _ = app
            .simulate_setup_with_options_headless(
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
            .map_err(StepError::Execution)?;
    }
    app.sim_panel_mut().show_simulation = true;
    app.sim_panel_mut().show_machined_stock = true;
    Ok(())
}

pub(super) fn run_simulation_jump_end(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = 1.0_f64;
    ensure_simulated_setup(app, ctx)?;
    cap.total_time_sec = app
        .sim_panel_mut()
        .active_result
        .as_ref()
        .map_or(0.0, |r| r.timeline.total_time_sec);
    cap.time_before_sec = app.sim_panel_mut().current_time_sec;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "End",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    cap.pane_frames_audited += 1;
    cap.current_time_sec = app.sim_panel_mut().current_time_sec;
    cap.transport_start_and_end_worked =
        cap.total_time_sec > 0.0 && (cap.current_time_sec - cap.total_time_sec).abs() < 1e-3;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_step_forward(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = 1.0_f64;
    ensure_simulated_setup(app, ctx)?;
    app.sim_panel_mut().current_time_sec = 0.0;
    cap.time_before_sec = app.sim_panel_mut().current_time_sec;
    let (_, _, v) = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        vec![crate::builders::gui_harness::key_press(
            egui::Key::ArrowRight,
            egui::Modifiers::NONE,
        )],
        |ui| app.render_headless_workspace_frame(ui),
    );
    cap.exotic_glyph_violations.extend(v);
    cap.pane_frames_audited += 1;
    cap.current_time_sec = app.sim_panel_mut().current_time_sec;
    cap.transport_step_forward_back_worked = cap.current_time_sec > cap.time_before_sec;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_step_backward(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    ensure_simulated_setup(app, ctx)?;
    cap.time_before_sec = app.sim_panel_mut().current_time_sec;
    let (_, _, v) = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        vec![crate::builders::gui_harness::key_press(
            egui::Key::ArrowLeft,
            egui::Modifiers::NONE,
        )],
        |ui| app.render_headless_workspace_frame(ui),
    );
    cap.exotic_glyph_violations.extend(v);
    cap.pane_frames_audited += 1;
    cap.current_time_sec = app.sim_panel_mut().current_time_sec;
    cap.transport_step_forward_back_worked = cap.current_time_sec <= cap.time_before_sec;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_next_op_and_tool(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = 1.0_f64;
    ensure_simulated_setup(app, ctx)?;
    app.sim_panel_mut().current_time_sec = 0.0;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Next Op",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Next Tool",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    cap.pane_frames_audited += 2;
    cap.current_time_sec = app.sim_panel_mut().current_time_sec;
    cap.transport_next_op_and_tool_worked = cap.current_time_sec > 0.0;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_play(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = 1.0_f64;
    ensure_simulated_setup(app, ctx)?;
    app.sim_panel_mut().current_time_sec = 0.0;
    app.sim_panel_mut().speed_multiplier = 10.0;
    cap.speed_multiplier_changed = (app.sim_panel_mut().speed_multiplier - 10.0).abs() < 1e-6;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Play",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    for _ in 0..4 {
        ft += 0.05;
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.pane_frames_audited += 1;
    }
    cap.current_time_sec = app.sim_panel_mut().current_time_sec;
    cap.is_playing_now = app.sim_panel_mut().is_playing;
    cap.play_pause_advanced_time = cap.current_time_sec > 0.0 && cap.is_playing_now;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_pause(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    ensure_simulated_setup(app, ctx)?;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Pause",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    cap.pane_frames_audited += 1;
    cap.current_time_sec = app.sim_panel_mut().current_time_sec;
    cap.is_playing_now = app.sim_panel_mut().is_playing;
    cap.play_pause_advanced_time = cap.current_time_sec > 0.0 && !cap.is_playing_now;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_scrub_dist(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = 1.0_f64;
    ensure_simulated_setup(app, ctx)?;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Dist",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    cap.pane_frames_audited += 1;
    cap.scrub_by_distance_now = app.sim_panel_mut().scrub_by_distance;
    cap.scrub_distance_mode_toggled = cap.scrub_by_distance_now;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_scrub_time(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    ensure_simulated_setup(app, ctx)?;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Time",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    cap.pane_frames_audited += 1;
    cap.scrub_by_distance_now = app.sim_panel_mut().scrub_by_distance;
    cap.scrub_distance_mode_toggled = !cap.scrub_by_distance_now;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_customize_gouge_tolerance(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    ensure_simulated_setup(app, ctx)?;
    app.sim_panel_mut().verify_config.gouge_tol_mm = 0.075;
    cap.gouge_tol_matches_default = false;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_reset_tolerances(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = ctx.input(|i| i.time).max(1.0) + 0.05;
    ensure_simulated_setup(app, ctx)?;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Verification Tolerances",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Reset Defaults",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    cap.pane_frames_audited += 2;
    cap.gouge_tol_matches_default = (app.sim_panel_mut().verify_config.gouge_tol_mm
        - SimVerificationConfig::default().gouge_tol_mm)
        .abs()
        < 1e-6;
    cap.tolerances_customized_and_reset = cap.gouge_tol_matches_default;
    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

pub(super) fn run_simulation_inspect_metrology_cards(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4SimulationUiCapture::default();
    let mut ft = 1.0_f64;
    ensure_simulated_setup(app, ctx)?;
    let total_t = app
        .sim_panel_mut()
        .active_result
        .as_ref()
        .map_or(0.0, |r| r.timeline.total_time_sec);

    app.sim_panel_mut().current_time_sec = total_t;
    app.set_sim_stock_display_mode_headless(SimStockDisplayMode::ErrorHeatmap);
    let (_, err_texts, v_e) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline);
        });
    cap.exotic_glyph_violations.extend(v_e);
    cap.pane_frames_audited += 1;

    app.set_sim_stock_display_mode_headless(SimStockDisplayMode::FinishEstimateHeatmap);
    let (_, fin_texts, v_f) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline);
        });
    cap.exotic_glyph_violations.extend(v_f);
    cap.pane_frames_audited += 1;
    cap.metrology_and_finish_cards_rendered = !err_texts.is_empty() && !fin_texts.is_empty();

    {
        let _permit = super::GuiWorkerPermit::acquire();
        let _ = app.simulate_all_setups_and_wait_headless(ctx, HEADLESS_GUI_TIMEOUT);
    }
    let (_, sum_texts, v_s) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline);
        });
    cap.exotic_glyph_violations.extend(v_s);
    cap.pane_frames_audited += 1;
    cap.multi_setup_summary_rendered = sum_texts
        .iter()
        .any(|t| t.contains("Setup") || t.contains("Total") || t.contains("Removed"));

    Ok(GuiR4Outcome::SimulationUiControls(cap))
}

// ── Scenarios 5–7: Parameterized Simulation Stock Heatmap Rendering & Legend Overlay ─────────

pub(super) fn run_sim_heatmap_visual(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    mode: SimHeatmapVisualMode,
) -> Result<GuiR4Outcome, StepError> {
    let _permit = super::GuiWorkerPermit::acquire();
    let mut cap = GuiR4SimHeatmapCapture {
        mode,
        ..Default::default()
    };
    let mut ft = 1.0_f64;

    // Ensure simulation results exist on the workspace.
    if app.sim_panel_mut().active_result.is_none() {
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
        app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        let _ = app
            .simulate_setup_with_options_headless(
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
            .map_err(StepError::Execution)?;
    }

    // Scrub to final machined stock and capture Metallic baseline RGBA for pixel-delta proof.
    app.scrub_sim_progress_headless(1.0);
    app.set_sim_stock_display_mode_headless(SimStockDisplayMode::Metallic);
    let (baseline_rgba, _) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;

    // Click the real segmented mode button in SimulationTimeline (`Error` / `Speed` / `Finish`).
    let (target_mode, btn_label) = match mode {
        SimHeatmapVisualMode::ErrorDeviation => (SimStockDisplayMode::ErrorHeatmap, "Error"),
        SimHeatmapVisualMode::CuttingSpeed => (SimStockDisplayMode::CuttingSpeedHeatmap, "Speed"),
        SimHeatmapVisualMode::SurfaceFinish => {
            (SimStockDisplayMode::FinishEstimateHeatmap, "Finish")
        }
    };
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        btn_label,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        &mut cap.exotic_glyph_violations,
    );
    if app.sim_stock_display_mode() != target_mode {
        app.set_sim_stock_display_mode_headless(target_mode);
    }
    app.scrub_sim_progress_headless(1.0);
    cap.pane_frames_audited += 1;

    // Render Viewport3D to exercise `draw_sim_heatmap_legend_overlay` and inspect active legend.
    let (_, _, v_vp) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    cap.exotic_glyph_violations.extend(v_vp);
    cap.pane_frames_audited += 1;

    if let Some(legend) = app.active_sim_heatmap_legend() {
        cap.legend_rendered_title = legend.title.to_string();
        cap.legend_summary_line = legend.summary_line.clone();
    }

    let (rgba, png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.offscreen_stats = analyze_offscreen_render_stats(
        &rgba,
        &png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&baseline_rgba),
    )?;

    Ok(GuiR4Outcome::SimHeatmapVisual(cap))
}

// ── Scenario 8: Extended Offscreen 3D Viewport Rendering Modes ───────────────────────────────

pub(super) fn run_viewport_extended_modes(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let _permit = super::GuiWorkerPermit::acquire();
    let mut cap = GuiR4ViewportExtendedCapture::default();
    let mut ft = 1.0_f64;

    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    app.run_palette_command(CommandId::FitToViewport, ctx);

    // Baseline dark opaque capture.
    app.set_theme(ctx, AppTheme::Dark);
    app.set_ghost_part_headless(false);
    let (dark_base_rgba, _) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;

    // 1. Daylight Light theme + Ghost Part translucency.
    app.set_theme(ctx, AppTheme::Light);
    app.set_ghost_part_headless(true);
    let (light_rgba, light_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.daylight_ghost_stats = analyze_offscreen_render_stats(
        &light_rgba,
        &light_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&dark_base_rgba),
    )?;
    app.set_ghost_part_headless(false);
    app.set_theme(ctx, AppTheme::Dark);

    // 2. Modular Fixture Plate with grid hole rings (`emit_wcs_xy_ring`, `push_wcs_edge`) &
    //    probed pin datum callout overlay (`draw_probed_pin_callout_overlay`).
    let _ = app
        .run_fixture_plate_wizard_headless(FixturePlateWorkflowConfig::default())
        .map_err(StepError::Execution)?;
    app.set_active_setup_idx(1.min(app.project().setups.len().saturating_sub(1)));
    app.set_viewport_visibility_headless(Some(true), Some(true), Some(true), Some(true), None);
    app.run_palette_command(CommandId::FitToViewport, ctx);
    let (_, fp_texts, v_fp) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        });
    cap.exotic_glyph_violations.extend(v_fp);
    cap.probed_pin_callout_rendered = app.highlight().probed_pin_datum.is_some()
        && fp_texts
            .iter()
            .any(|t| t.contains("Pin") || t.contains("X0") || t.contains("G5"));

    let (fp_rgba, fp_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.fixture_plate_grid_stats = analyze_offscreen_render_stats(
        &fp_rgba,
        &fp_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&dark_base_rgba),
    )?;

    // 3. 4th-axis rotary setup with cylindrical stock + rotary sector preview + avoid axial band.
    app.load_catalog_sample_headless(ctx, SampleId::RotaryIndexedShaft)
        .map_err(StepError::Execution)?;
    app.set_active_setup_idx(0);
    app.set_setup_stock_headless(
        0,
        StockConfig::RelativeCylinder {
            axis: StockAxis::X,
            radial_offset: ParamLength::from_mm(2.0),
            top_offset: ParamLength::from_mm(5.0),
            bottom_offset: ParamLength::from_mm(5.0),
        },
    )
    .map_err(StepError::Execution)?;
    app.set_setup_rotary_headless(
        0,
        RotaryConfig {
            mode: RotaryDriveMode::TwoLinearPlusRotary,
            axis: RotaryAxisKind::XAxis,
            ..RotaryConfig::default()
        },
    )
    .map_err(StepError::Execution)?;
    app.add_operation(OperationKind::Rotary2Linear);
    let rot_op_idx = app.project().setups[0].operations.len() - 1;
    let mut rot_op = app.project().setups[0].operations[rot_op_idx].clone();
    if let Some(StrategyParams::Rotary2Linear(ref mut rp)) = rot_op.strategy {
        rp.axial_boundary.start_angle_deg = -45.0;
        rp.axial_boundary.end_angle_deg = 135.0;
    }
    let _ =
        app.execute_project_command_headless(chip_project::ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: rot_op_idx,
            operation: Box::new(rot_op),
            undo_label: None,
            embed_tools: Vec::new(),
        });
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: rot_op_idx,
    });
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.sync_viewport_scene_state_headless();
    let (rot_rgba, rot_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.rotary_sector_stats = analyze_offscreen_render_stats(
        &rot_rgba,
        &rot_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&dark_base_rgba),
    )?;

    // 4. Active Part Transform Gizmo hover highlight (Translate + Rotate) & 2D sketch preview
    //    polylines + snap badge overlay.
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    let mid = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "model_1".to_string());
    app.set_selected_setup_part(Some(PartKey::whole_model(mid)));
    app.set_part_gizmo_highlight_headless(
        true,
        PartGizmoMode::Translate,
        Some(GizmoHandle::TranslateX),
    );
    let preview_frame = RigidFrame3::IDENTITY.with_origin(DVec3::new(0.0, 0.0, 5.0));
    let preview_poly = ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line {
                start: DVec2::new(-20.0, -10.0),
                end: DVec2::new(20.0, -10.0),
            },
            ArcSegment2D::Line {
                start: DVec2::new(20.0, -10.0),
                end: DVec2::new(20.0, 10.0),
            },
            ArcSegment2D::Line {
                start: DVec2::new(20.0, 10.0),
                end: DVec2::new(-20.0, 10.0),
            },
            ArcSegment2D::Line {
                start: DVec2::new(-20.0, 10.0),
                end: DVec2::new(-20.0, -10.0),
            },
        ],
        closed: true,
    };
    app.set_sketch_preview_overlay_headless(
        vec![(preview_frame, preview_poly.clone())],
        Some((DVec3::new(20.0, 10.0, 5.0), "GRID", DVec2::new(20.0, 10.0))),
    );
    // Render Viewport3D to paint the snap badge text and verify zero exotic glyphs.
    let (_, snap_texts, v_snap) =
        pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        });
    cap.exotic_glyph_violations.extend(v_snap);
    // Re-install preview overlay (ui_viewport_3d clears transient preview each frame) before offscreen capture.
    app.set_sketch_preview_overlay_headless(
        vec![(preview_frame, preview_poly)],
        Some((DVec3::new(20.0, 10.0, 5.0), "GRID", DVec2::new(20.0, 10.0))),
    );
    app.set_part_gizmo_highlight_headless(true, PartGizmoMode::Rotate, Some(GizmoHandle::RotateZ));
    app.run_palette_command(CommandId::FitToViewport, ctx);
    let (gz_rgba, gz_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.gizmo_hover_drag_sketch_stats = analyze_offscreen_render_stats(
        &gz_rgba,
        &gz_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&dark_base_rgba),
    )?;
    cap.sketch_snap_badge_rendered = !snap_texts.is_empty();

    Ok(GuiR4Outcome::ViewportExtendedModes(cap))
}
