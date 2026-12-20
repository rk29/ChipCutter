//! Step bindings and pure read-only verifiers for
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
        params::{SettingsSectionGroupParam, SimHeatmapVisualMode},
    },
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when_param(
        "I configure the {group:SettingsSectionGroupParam} section in Application Settings",
        when_run_settings_section_group,
    );
    reg.when(
        "I clone, edit, and apply a custom machine profile and then delete it in Machine Manager",
        when_run_machine_manager_crud,
    );
    reg.when(
        "I inspect split-by-tool G-code tabs, switch post profiles, and open the backplot G-code viewer",
        when_run_gcode_preview_tabs_and_profile,
    );
    reg.when(
        "I trigger the unverified and critical-crash G-Code Preview export safety gates",
        when_run_gcode_export_safety_gates,
    );
    reg.when(
        "I drive Simulation panel transport buttons, arrow-key stepping, and Play and Pause controls",
        when_run_simulation_transport_and_playback,
    );
    reg.when(
        "I toggle Distance and Time scrubbing, reset verification tolerances, and inspect Simulation metrology cards",
        when_run_simulation_scrub_tolerances_and_metrology,
    );
    reg.when_param(
        "I switch the simulation stock display to {mode:SimHeatmapVisualMode} and capture the 3D viewport",
        when_run_sim_heatmap_visual,
    );
    reg.when(
        "I capture offscreen 3D viewport snapshots for daylight ghost-part, fixture-plate grid, and rotary and gizmo overlays",
        when_run_viewport_extended_modes,
    );

    reg.then_param(
        "Application Settings stays within 1 px drift across 10 frames and applies the {group:SettingsSectionGroupParam} preferences",
        then_verify_settings_section_group,
    );
    reg.then(
        "Machine Manager stays within 1 px drift across 10 frames, visits all 3 tabs, and restores the machine count",
        then_verify_machine_manager_crud,
    );
    reg.then(
        "G-Code Preview renders split files, opens the Post Inspector, switches to the new profile, and renders backplot lines with 0 exotic glyphs",
        then_verify_gcode_preview_tabs_and_profile,
    );
    reg.then(
        "both G-Code Preview safety-gate modals stay within 1 px drift across 10 frames with 0 exotic glyphs",
        then_verify_gcode_export_safety_gates,
    );
    reg.then(
        "Simulation transport reaches timeline end, steps forward and back, jumps to next op and tool, and advances time on Play",
        then_verify_simulation_transport_and_playback,
    );
    reg.then(
        "Distance scrubbing toggles, tolerances reset to defaults, and metrology and multi-setup summary cards render with 0 exotic glyphs",
        then_verify_simulation_scrub_tolerances_and_metrology,
    );
    reg.then_param(
        "the {mode:SimHeatmapVisualMode} stock view renders a non-empty legend and non-blank shaded pixels distinct from the baseline",
        then_verify_sim_heatmap_visual,
    );
    reg.then(
        "every extended 3D viewport snapshot renders non-blank shaded pixels distinct from the baseline with pin and snap overlays",
        then_verify_viewport_extended_modes,
    );
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_run_settings_section_group(
    world: &mut BddWorld,
    group: SettingsSectionGroupParam,
) -> Result<(), StepError> {
    let GuiR4Outcome::SettingsAllSections(cap) =
        dispatch_r4(world, GuiR4Request::SettingsSectionGroup(group))?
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

fn when_run_gcode_preview_tabs_and_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::GcodePreviewAndSafetyGates(cap) =
        dispatch_r4(world, GuiR4Request::GcodePreviewTabsAndProfile)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.gcode_preview = Some(cap);
    Ok(())
}

fn when_run_gcode_export_safety_gates(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::GcodePreviewAndSafetyGates(cap) =
        dispatch_r4(world, GuiR4Request::GcodeExportSafetyGates)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.gcode_preview = Some(cap);
    Ok(())
}

fn when_run_simulation_transport_and_playback(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiR4Outcome::SimulationUiControls(cap) =
        dispatch_r4(world, GuiR4Request::SimulationTransportAndPlayback)?
    else {
        return Err(StepError::Execution("unexpected GuiR4Outcome".to_string()));
    };
    world.gui_state.shell_panels_r4.simulation_ui = Some(cap);
    Ok(())
}

fn when_run_simulation_scrub_tolerances_and_metrology(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let GuiR4Outcome::SimulationUiControls(cap) =
        dispatch_r4(world, GuiR4Request::SimulationScrubTolerancesAndMetrology)?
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

// ── Pure Verifiers (public for negative unit tests) ──────────────────────────────────────────────

pub fn verify_r4_settings_section_group(
    cap: &GuiR4SettingsCapture,
    group: SettingsSectionGroupParam,
) -> Result<(), StepError> {
    let rep = cap.modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Application Settings modal stability report".to_string())
    })?;
    verify_modal_stability_report("Application Settings", rep)?;
    match group {
        SettingsSectionGroupParam::GeneralAndViewport => {
            if cap.sections_visited < 2
                || !cap.theme_switched
                || !cap.units_switched
                || !cap.mouse_preset_and_projection_switched
            {
                return Err(StepError::Assertion(format!(
                    "Application Settings general-and-viewport failed: sections={} theme={} units={} vp={}",
                    cap.sections_visited,
                    cap.theme_switched,
                    cap.units_switched,
                    cap.mouse_preset_and_projection_switched
                )));
            }
        }
        SettingsSectionGroupParam::SimulationAndMachine => {
            if cap.sections_visited < 2
                || !cap.sim_engine_and_skinning_switched
                || !cap.default_machine_switched
            {
                return Err(StepError::Assertion(format!(
                    "Application Settings simulation-and-machine failed: sections={} sim={} mach={}",
                    cap.sections_visited,
                    cap.sim_engine_and_skinning_switched,
                    cap.default_machine_switched
                )));
            }
        }
        SettingsSectionGroupParam::McpServer => {
            if cap.sections_visited < 1
                || !cap.mcp_scopes_and_token_rendered
                || !cap.mcp_read_only_toggled
                || !cap.mcp_save_settings_triggered
            {
                return Err(StepError::Assertion(format!(
                    "Application Settings mcp-server failed: sections={} mcp_tok={} mcp_ro={} mcp_save={}",
                    cap.sections_visited,
                    cap.mcp_scopes_and_token_rendered,
                    cap.mcp_read_only_toggled,
                    cap.mcp_save_settings_triggered
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_settings_all_sections(cap: &GuiR4SettingsCapture) -> Result<(), StepError> {
    verify_r4_settings_section_group(cap, SettingsSectionGroupParam::GeneralAndViewport)?;
    verify_r4_settings_section_group(cap, SettingsSectionGroupParam::SimulationAndMachine)?;
    verify_r4_settings_section_group(cap, SettingsSectionGroupParam::McpServer)?;
    if cap.sections_visited < 5 {
        return Err(StepError::Assertion(format!(
            "Application Settings sections_visited {} < 5",
            cap.sections_visited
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

pub fn verify_r4_gcode_preview_tabs_and_profile(
    cap: &GuiR4GcodePreviewCapture,
) -> Result<(), StepError> {
    if cap.pane_frames_audited < 3
        || cap.split_file_count == 0
        || !cap.file_tab_switched
        || !cap.post_profile_switched
        || !cap.post_inspector_action_emitted
        || !cap.backplot_gcode_viewer_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "G-Code Preview tabs/profile failed: frames={} files={} tab_sw={} prof_sw={} post_insp={} bp={} glyphs={:?}",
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

pub fn verify_r4_gcode_export_safety_gates(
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
    if cap.pane_frames_audited < 3 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "G-Code safety gates audit failed: frames={} glyphs={:?}",
            cap.pane_frames_audited, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_gcode_preview_and_safety_gates(
    cap: &GuiR4GcodePreviewCapture,
) -> Result<(), StepError> {
    verify_r4_gcode_export_safety_gates(cap)?;
    verify_r4_gcode_preview_tabs_and_profile(cap)
}

pub fn verify_r4_simulation_transport_and_playback(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if cap.pane_frames_audited < 4
        || !cap.transport_start_and_end_worked
        || !cap.transport_step_forward_back_worked
        || !cap.transport_next_op_and_tool_worked
        || !cap.play_pause_advanced_time
        || !cap.speed_multiplier_changed
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "Simulation transport/playback failed: frames={} start_end={} step={} next_op_tool={} play={} speed={} glyphs={:?}",
            cap.pane_frames_audited,
            cap.transport_start_and_end_worked,
            cap.transport_step_forward_back_worked,
            cap.transport_next_op_and_tool_worked,
            cap.play_pause_advanced_time,
            cap.speed_multiplier_changed,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_scrub_tolerances_and_metrology(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if cap.pane_frames_audited < 3
        || !cap.scrub_distance_mode_toggled
        || !cap.tolerances_customized_and_reset
        || !cap.metrology_and_finish_cards_rendered
        || !cap.multi_setup_summary_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "Simulation scrub/tolerances/metrology failed: frames={} dist={} tol={} cards={} multi={} glyphs={:?}",
            cap.pane_frames_audited,
            cap.scrub_distance_mode_toggled,
            cap.tolerances_customized_and_reset,
            cap.metrology_and_finish_cards_rendered,
            cap.multi_setup_summary_rendered,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_simulation_ui_controls(cap: &GuiR4SimulationUiCapture) -> Result<(), StepError> {
    if cap.pane_frames_audited < 5 {
        return Err(StepError::Assertion(format!(
            "Simulation UI controls pane_frames_audited {} < 5",
            cap.pane_frames_audited
        )));
    }
    verify_r4_simulation_transport_and_playback(cap)?;
    verify_r4_simulation_scrub_tolerances_and_metrology(cap)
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

fn then_verify_settings_section_group(
    world: &mut BddWorld,
    group: SettingsSectionGroupParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .settings
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.settings".to_string()))?;
    verify_r4_settings_section_group(cap, group)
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

fn then_verify_gcode_preview_tabs_and_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .gcode_preview
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.gcode_preview".to_string()))?;
    verify_r4_gcode_preview_tabs_and_profile(cap)
}

fn then_verify_gcode_export_safety_gates(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .gcode_preview
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.gcode_preview".to_string()))?;
    verify_r4_gcode_export_safety_gates(cap)
}

fn then_verify_simulation_transport_and_playback(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .simulation_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.simulation_ui".to_string()))?;
    verify_r4_simulation_transport_and_playback(cap)
}

fn then_verify_simulation_scrub_tolerances_and_metrology(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .shell_panels_r4
        .simulation_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.simulation_ui".to_string()))?;
    verify_r4_simulation_scrub_tolerances_and_metrology(cap)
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
