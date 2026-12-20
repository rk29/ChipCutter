//! Step bindings and pure the reusable step-library rule verifiers for
//! `behavior/gui/settings_machine_gcode_and_simulation_ui.feature`.

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4GcodePreviewCapture, GuiR4MachineManagerCapture, GuiR4Outcome, GuiR4Request,
        GuiR4SettingsCapture, GuiR4SimHeatmapCapture, GuiR4SimulationUiCapture,
        GuiR4ViewportExtendedCapture,
    },
    registry::{StepError, StepRegistry},
    steps::{
        gui::viewport_capture_p45::verify_render_stats_non_blank_and_distinct,
        params::SimHeatmapVisualMode,
    },
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when(
        "I step through every section of Application Settings and update desktop preferences",
        when_run_settings_all_sections,
    );
    reg.when(
        "I browse, clone, customize, apply, and delete a custom machine profile in Machine Manager",
        when_run_machine_manager_crud,
    );
    reg.when(
        "I inspect split-by-tool G-code tabs, switch post profiles, and trigger export safety gates in G-Code Preview",
        when_run_gcode_preview_and_safety_gates,
    );
    reg.when(
        "I drive playback transport controls, scrubbing modes, tolerances, and metrology cards in the Simulation panel",
        when_run_simulation_ui_controls,
    );
    reg.when_param(
        "I switch the simulation stock display to {mode:SimHeatmapVisualMode} and capture the 3D viewport",
        when_run_sim_heatmap_visual,
    );
    reg.when(
        "I capture offscreen 3D viewport snapshots across daylight ghost-part, fixture-plate grid, rotary sector, and active transform handle modes",
        when_run_viewport_extended_modes,
    );

    reg.then(
        "every Application Settings section renders with stable layout and applies the updated preferences",
        then_verify_settings_all_sections,
    );
    reg.then(
        "Machine Manager maintains stable layout and completes custom profile cloning, editing, assignment, and deletion cleanly",
        then_verify_machine_manager_crud,
    );
    reg.then(
        "G-Code Preview renders split files, updates post profiles, and enforces stable safety-gate confirmations",
        then_verify_gcode_preview_and_safety_gates,
    );
    reg.then(
        "the Simulation panel transport, scrubbing, tolerance reset, and metrology cards update cleanly",
        then_verify_simulation_ui_controls,
    );
    reg.then_param(
        "the {mode:SimHeatmapVisualMode} stock view renders its legend and shaded heatmap snapshot cleanly",
        then_verify_sim_heatmap_visual,
    );
    reg.then(
        "every extended 3D viewport snapshot renders non-blank shaded visuals distinct from the baseline scene",
        then_verify_viewport_extended_modes,
    );
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_run_settings_all_sections(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::SettingsAllSections(cap) =
        dispatch_r4(world, GuiR4Request::SettingsAllSections)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.settings = Some(cap);
    Ok(())
}

fn when_run_machine_manager_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::MachineManagerCrud(cap) =
        dispatch_r4(world, GuiR4Request::MachineManagerCrud)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.machine_manager = Some(cap);
    Ok(())
}

fn when_run_gcode_preview_and_safety_gates(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::GcodePreviewAndSafetyGates(cap) =
        dispatch_r4(world, GuiR4Request::GcodePreviewAndSafetyGates)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.gcode_preview = Some(cap);
    Ok(())
}

fn when_run_simulation_ui_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::SimulationUiControls(cap) =
        dispatch_r4(world, GuiR4Request::SimulationUiControls)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.simulation_ui = Some(cap);
    Ok(())
}

fn when_run_sim_heatmap_visual(
    world: &mut BddWorld,
    mode: SimHeatmapVisualMode,
) -> Result<(), StepError> {
    let GuiR4Outcome::SimHeatmapVisual(cap) =
        dispatch_r4(world, GuiR4Request::SimHeatmapVisual(mode))?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.sim_heatmap = Some(cap);
    Ok(())
}

fn when_run_viewport_extended_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::ViewportExtendedModes(cap) =
        dispatch_r4(world, GuiR4Request::ViewportExtendedModes)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.viewport_extended = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for negative unit tests) ───────────────────────────────────────

pub fn verify_r4_settings_all_sections(cap: &GuiR4SettingsCapture) -> Result<(), StepError> {
    let rep = cap.modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Application Settings modal stability report".to_string())
    })?;
    verify_modal_stability_report("Application Settings", rep)?;
    if cap.sections_visited < 5
        || !cap.theme_switched
        || !cap.units_switched
        || !cap.mouse_preset_and_projection_switched
        || !cap.sim_engine_and_skinning_switched
        || !cap.default_machine_switched
        || !cap.mcp_scopes_and_token_rendered
        || !cap.mcp_read_only_toggled
        || !cap.mcp_save_settings_triggered
    {
        return Err(StepError::Assertion(format!(
            "Application Settings controls failed: sections={} theme={} units={} vp={} sim={} mach={} mcp_tok={} mcp_ro={} mcp_save={}",
            cap.sections_visited,
            cap.theme_switched,
            cap.units_switched,
            cap.mouse_preset_and_projection_switched,
            cap.sim_engine_and_skinning_switched,
            cap.default_machine_switched,
            cap.mcp_scopes_and_token_rendered,
            cap.mcp_read_only_toggled,
            cap.mcp_save_settings_triggered
        )));
    }
    Ok(())
}

pub fn verify_r4_machine_manager_crud(cap: &GuiR4MachineManagerCapture) -> Result<(), StepError> {
    let rep = cap.modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Machine Manager modal stability report".to_string())
    })?;
    verify_modal_stability_report("Machine Manager", rep)?;
    if cap.tabs_visited < 3
        || !cap.search_filtered_machines
        || cap.cloned_custom_machine_id.is_none()
        || !cap.edited_travel_and_spindle
        || !cap.edited_rotary_and_tools_tab
        || !cap.applied_as_project_and_default
        || !cap.deleted_custom_machine
        || !cap.machine_count_restored
    {
        return Err(StepError::Assertion(format!(
            "Machine Manager CRUD failed: tabs={} search={} cloned={:?} edit_specs={} edit_rot={} applied={} deleted={} restored={}",
            cap.tabs_visited,
            cap.search_filtered_machines,
            cap.cloned_custom_machine_id,
            cap.edited_travel_and_spindle,
            cap.edited_rotary_and_tools_tab,
            cap.applied_as_project_and_default,
            cap.deleted_custom_machine,
            cap.machine_count_restored
        )));
    }
    Ok(())
}

pub fn verify_r4_gcode_preview_and_safety_gates(
    cap: &GuiR4GcodePreviewCapture,
) -> Result<(), StepError> {
    let unv = cap
        .unverified_safety_gate_stability
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion("missing unverified safety gate stability report".to_string())
        })?;
    verify_modal_stability_report("G-Code Unverified Safety Gate", unv)?;
    let crash = cap.crash_safety_gate_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing crash safety gate stability report".to_string())
    })?;
    verify_modal_stability_report("G-Code Critical Crash Safety Gate", crash)?;

    if cap.pane_frames_audited < 3
        || cap.split_file_count == 0
        || !cap.file_tab_switched
        || !cap.post_profile_switched
        || !cap.post_inspector_action_emitted
        || !cap.backplot_gcode_viewer_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "G-Code Preview workflow failed: frames={} files={} tab_sw={} prof_sw={} post_insp={} bp={} glyphs={:?}",
            cap.pane_frames_audited,
            cap.split_file_count,
            cap.file_tab_switched,
            cap.post_profile_switched,
            cap.post_inspector_action_emitted,
            cap.backplot_gcode_viewer_rendered,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_ui_controls(cap: &GuiR4SimulationUiCapture) -> Result<(), StepError> {
    if cap.pane_frames_audited < 5
        || !cap.transport_start_and_end_worked
        || !cap.transport_step_forward_back_worked
        || !cap.transport_next_op_and_tool_worked
        || !cap.play_pause_advanced_time
        || !cap.speed_multiplier_changed
        || !cap.scrub_distance_mode_toggled
        || !cap.tolerances_customized_and_reset
        || !cap.metrology_and_finish_cards_rendered
        || !cap.multi_setup_summary_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "Simulation UI controls failed: frames={} start_end={} step={} next_op_tool={} play={} speed={} dist={} tol={} cards={} multi={} glyphs={:?}",
            cap.pane_frames_audited,
            cap.transport_start_and_end_worked,
            cap.transport_step_forward_back_worked,
            cap.transport_next_op_and_tool_worked,
            cap.play_pause_advanced_time,
            cap.speed_multiplier_changed,
            cap.scrub_distance_mode_toggled,
            cap.tolerances_customized_and_reset,
            cap.metrology_and_finish_cards_rendered,
            cap.multi_setup_summary_rendered,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_sim_heatmap_visual(
    cap: &GuiR4SimHeatmapCapture,
    expected_mode: SimHeatmapVisualMode,
) -> Result<(), StepError> {
    if cap.mode != expected_mode {
        return Err(StepError::Assertion(format!(
            "heatmap mode mismatch: expected {expected_mode:?}, got {:?}",
            cap.mode
        )));
    }
    if cap.legend_rendered_title.is_empty()
        || cap.legend_summary_line.is_empty()
        || cap.pane_frames_audited < 2
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "heatmap legend/ASCII audit failed: title={:?} summary={:?} frames={} glyphs={:?}",
            cap.legend_rendered_title,
            cap.legend_summary_line,
            cap.pane_frames_audited,
            cap.exotic_glyph_violations
        )));
    }
    verify_render_stats_non_blank_and_distinct(
        &cap.offscreen_stats,
        &format!("sim-heatmap-{expected_mode:?}"),
        true,
    )?;
    Ok(())
}

pub fn verify_r4_viewport_extended_modes(
    cap: &GuiR4ViewportExtendedCapture,
) -> Result<(), StepError> {
    verify_render_stats_non_blank_and_distinct(
        &cap.daylight_ghost_stats,
        "daylight-ghost-part",
        true,
    )?;
    verify_render_stats_non_blank_and_distinct(
        &cap.fixture_plate_grid_stats,
        "fixture-plate-grid",
        true,
    )?;
    verify_render_stats_non_blank_and_distinct(&cap.rotary_sector_stats, "rotary-sector", true)?;
    verify_render_stats_non_blank_and_distinct(
        &cap.gizmo_hover_drag_sketch_stats,
        "gizmo-hover-sketch-snap",
        true,
    )?;
    if !cap.probed_pin_callout_rendered
        || !cap.sketch_snap_badge_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "extended viewport overlays failed: pin_callout={} sketch_snap={} glyphs={:?}",
            cap.probed_pin_callout_rendered,
            cap.sketch_snap_badge_rendered,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_verify_settings_all_sections(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .settings
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.settings".to_string()))?;
    verify_r4_settings_all_sections(cap)
}

fn then_verify_machine_manager_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .machine_manager
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.machine_manager".to_string()))?;
    verify_r4_machine_manager_crud(cap)
}

fn then_verify_gcode_preview_and_safety_gates(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .gcode_preview
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.gcode_preview".to_string()))?;
    verify_r4_gcode_preview_and_safety_gates(cap)
}

fn then_verify_simulation_ui_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .simulation_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.simulation_ui".to_string()))?;
    verify_r4_simulation_ui_controls(cap)
}

fn then_verify_sim_heatmap_visual(
    world: &mut BddWorld,
    mode: SimHeatmapVisualMode,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .sim_heatmap
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.sim_heatmap".to_string()))?;
    verify_r4_sim_heatmap_visual(cap, mode)
}

fn then_verify_viewport_extended_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .viewport_extended
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.viewport_extended".to_string()))?;
    verify_r4_viewport_extended_modes(cap)
}
