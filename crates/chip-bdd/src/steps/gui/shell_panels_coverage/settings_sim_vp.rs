//! Step bindings and pure read-only verifiers for
//! `behavior/gui/settings_machine_gcode_and_simulation_ui.feature`.

use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4GcodePreviewCapture, GuiR4MachineManagerCapture, GuiR4SettingsCapture,
        GuiR4SimHeatmapCapture, GuiR4SimulationUiCapture, GuiR4ViewportExtendedCapture,
        GuiShellPanelsOutcome, GuiShellPanelsRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{
        gui::viewport_capture::verify_render_stats_non_blank_and_distinct,
        params::{SettingsSectionGroupParam, SimHeatmapVisualMode},
    },
    world::BddWorld,
};

use super::dispatch_r4;

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Given Preconditions ──────────────────────────────────────────────────────────────────────
    reg.given(
        "a custom machine profile has been cloned in Machine Manager",
        given_machine_manager_cloned,
    );
    reg.given(
        "the simulation timeline has stepped forward with ArrowRight",
        given_simulation_stepped_forward,
    );
    reg.given(
        "simulation playback is running on the Simulation timeline",
        given_simulation_playback_running,
    );
    reg.given(
        "distance-based simulation scrubbing is enabled",
        given_simulation_scrub_dist_enabled,
    );
    reg.given(
        "the Simulation gouge tolerance has been customized",
        given_simulation_gouge_tol_customized,
    );

    // ── When Steps ───────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I configure the {group:SettingsSectionGroupParam} section in Application Settings",
        when_run_settings_section_group,
    );
    reg.when(
        "I clone a built-in machine profile in Machine Manager",
        when_run_machine_manager_clone,
    );
    reg.when(
        "I edit and apply the custom machine profile across all 3 Machine Manager tabs",
        when_run_machine_manager_edit_and_apply,
    );
    reg.when(
        "I click Delete Custom in Machine Manager",
        when_run_machine_manager_delete_custom,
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
        "I click End on the Simulation timeline",
        when_run_simulation_jump_end,
    );
    reg.when(
        "I press ArrowRight in the Simulation timeline",
        when_run_simulation_step_forward,
    );
    reg.when(
        "I press ArrowLeft in the Simulation timeline",
        when_run_simulation_step_backward,
    );
    reg.when(
        "I click Next Op and Next Tool on the Simulation timeline",
        when_run_simulation_next_op_and_tool,
    );
    reg.when(
        "I click Play on the Simulation timeline",
        when_run_simulation_play,
    );
    reg.when(
        "I click Pause on the Simulation timeline",
        when_run_simulation_pause,
    );
    reg.when(
        "I click Dist on the Simulation timeline",
        when_run_simulation_scrub_dist,
    );
    reg.when(
        "I click Time on the Simulation timeline",
        when_run_simulation_scrub_time,
    );
    reg.when(
        "I click Reset Defaults in Simulation Verification Tolerances",
        when_run_simulation_reset_tolerances,
    );
    reg.when(
        "I inspect Simulation metrology, finish, and multi-setup summary cards",
        when_run_simulation_inspect_metrology_cards,
    );
    reg.when_param(
        "I switch the simulation stock display to {mode:SimHeatmapVisualMode} and capture the 3D viewport",
        when_run_sim_heatmap_visual,
    );
    reg.when(
        "I capture offscreen 3D viewport snapshots for daylight ghost-part, fixture-plate grid, and rotary and gizmo overlays",
        when_run_viewport_extended_modes,
    );

    // ── Then Steps ───────────────────────────────────────────────────────────────────────────────
    reg.then_param(
        "Application Settings stays within 1 px drift across 10 frames and applies the {group:SettingsSectionGroupParam} preferences",
        then_verify_settings_section_group,
    );
    reg.then(
        "Machine Manager stays within 1 px drift across 10 frames",
        then_verify_machine_manager_stability,
    );
    reg.then(
        "the Machine Manager search filter matches Carvera",
        then_verify_machine_manager_search,
    );
    reg.then(
        "the Machine Manager machine count increases by 1 with the cloned profile selected",
        then_verify_machine_manager_cloned,
    );
    reg.then(
        "all 3 Machine Manager editor tabs render the edited custom machine",
        then_verify_machine_manager_edited_tabs,
    );
    reg.then(
        "the cloned custom machine is applied as the active project machine",
        then_verify_machine_manager_applied,
    );
    reg.then(
        "the Machine Manager machine count decreases by 1",
        then_verify_machine_manager_count_decreased,
    );
    reg.then(
        "the cloned custom machine is absent from the Machine Manager list",
        then_verify_machine_manager_cloned_absent,
    );
    reg.then(
        "G-Code Preview renders split files and opens the Post Inspector",
        then_verify_gcode_preview_split_and_inspector,
    );
    reg.then(
        "G-Code Preview switches to the new profile and renders backplot lines with 0 exotic glyphs",
        then_verify_gcode_preview_profile_and_backplot,
    );
    reg.then(
        "both G-Code Preview safety-gate modals stay within 1 px drift across 10 frames with 0 exotic glyphs",
        then_verify_gcode_export_safety_gates,
    );
    reg.then(
        "the simulation timeline time equals the total duration with 0 exotic glyphs",
        then_verify_simulation_at_end,
    );
    reg.then(
        "the simulation timeline time advances past 0 seconds",
        then_verify_simulation_stepped_forward,
    );
    reg.then(
        "the simulation timeline time moves back to or before the stepped time",
        then_verify_simulation_stepped_backward,
    );
    reg.then(
        "the simulation timeline advances to a positive operation timestamp",
        then_verify_simulation_next_op_and_tool,
    );
    reg.then(
        "simulation playback is currently running at a positive timestamp",
        then_verify_simulation_playing,
    );
    reg.then(
        "simulation playback is currently paused at a positive timestamp",
        then_verify_simulation_paused,
    );
    reg.then(
        "distance-based simulation scrubbing is currently enabled",
        then_verify_simulation_scrub_dist_enabled,
    );
    reg.then(
        "distance-based simulation scrubbing is currently disabled",
        then_verify_simulation_scrub_dist_disabled,
    );
    reg.then(
        "the Simulation gouge tolerance equals the default value",
        then_verify_simulation_gouge_tol_default,
    );
    reg.then(
        "Simulation metrology and finish cards render with 0 exotic glyphs",
        then_verify_simulation_metrology_cards,
    );
    reg.then(
        "the multi-setup summary card renders in the Simulation panel",
        then_verify_simulation_multi_setup_summary,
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

// ── Given / When Helpers ─────────────────────────────────────────────────────────────────────────

fn dispatch_machine_mgr(world: &mut BddWorld, req: GuiShellPanelsRequest) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::MachineManagerCrud(cap) = dispatch_r4(world, req)? else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.machine_manager = Some(cap);
    Ok(())
}

fn dispatch_sim_ui(world: &mut BddWorld, req: GuiShellPanelsRequest) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::SimulationUiControls(cap) = dispatch_r4(world, req)? else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.simulation_ui = Some(cap);
    Ok(())
}

fn given_machine_manager_cloned(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_machine_mgr(world, GuiShellPanelsRequest::MachineManagerClone)
}

fn given_simulation_stepped_forward(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationStepForward)
}

fn given_simulation_playback_running(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationPlay)
}

fn given_simulation_scrub_dist_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationScrubDist)
}

fn given_simulation_gouge_tol_customized(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(
        world,
        GuiShellPanelsRequest::SimulationCustomizeGougeTolerance,
    )
}

fn when_run_settings_section_group(
    world: &mut BddWorld,
    group: SettingsSectionGroupParam,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::SettingsAllSections(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::SettingsSectionGroup(group))?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.settings = Some(cap);
    Ok(())
}

fn when_run_machine_manager_clone(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_machine_mgr(world, GuiShellPanelsRequest::MachineManagerClone)
}

fn when_run_machine_manager_edit_and_apply(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_machine_mgr(world, GuiShellPanelsRequest::MachineManagerEditAndApply)
}

fn when_run_machine_manager_delete_custom(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_machine_mgr(world, GuiShellPanelsRequest::MachineManagerDeleteCustom)
}

fn when_run_gcode_preview_tabs_and_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::GcodePreviewAndSafetyGates(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::GcodePreviewTabsAndProfile)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.gcode_preview = Some(cap);
    Ok(())
}

fn when_run_gcode_export_safety_gates(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::GcodePreviewAndSafetyGates(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::GcodeExportSafetyGates)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.gcode_preview = Some(cap);
    Ok(())
}

fn when_run_simulation_jump_end(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationJumpEnd)
}

fn when_run_simulation_step_forward(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationStepForward)
}

fn when_run_simulation_step_backward(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationStepBackward)
}

fn when_run_simulation_next_op_and_tool(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationNextOpAndTool)
}

fn when_run_simulation_play(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationPlay)
}

fn when_run_simulation_pause(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationPause)
}

fn when_run_simulation_scrub_dist(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationScrubDist)
}

fn when_run_simulation_scrub_time(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationScrubTime)
}

fn when_run_simulation_reset_tolerances(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(world, GuiShellPanelsRequest::SimulationResetTolerances)
}

fn when_run_simulation_inspect_metrology_cards(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_sim_ui(
        world,
        GuiShellPanelsRequest::SimulationInspectMetrologyCards,
    )
}

fn when_run_sim_heatmap_visual(
    world: &mut BddWorld,
    mode: SimHeatmapVisualMode,
) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::SimHeatmapVisual(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::SimHeatmapVisual(mode))?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
    };
    world.gui_state.shell_panels_r4.sim_heatmap = Some(cap);
    Ok(())
}

fn when_run_viewport_extended_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let GuiShellPanelsOutcome::ViewportExtendedModes(cap) =
        dispatch_r4(world, GuiShellPanelsRequest::ViewportExtendedModes)?
    else {
        return Err(StepError::Execution(
            "unexpected GuiShellPanelsOutcome".to_string(),
        ));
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

pub fn verify_r4_machine_manager_stability(
    cap: &GuiR4MachineManagerCapture,
) -> Result<(), StepError> {
    let rep = cap.modal_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing Machine Manager modal stability report".to_string())
    })?;
    verify_modal_stability_report("Machine Manager", rep)
}

pub fn verify_r4_machine_manager_search(cap: &GuiR4MachineManagerCapture) -> Result<(), StepError> {
    if !cap.search_filtered_machines {
        return Err(StepError::Assertion(
            "Machine Manager search filter did not match Carvera".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_machine_manager_cloned(cap: &GuiR4MachineManagerCapture) -> Result<(), StepError> {
    if cap.machine_count_after != cap.machine_count_before + 1
        || cap.cloned_custom_machine_id.is_none()
        || !cap.cloned_machine_still_present
    {
        return Err(StepError::Assertion(format!(
            "Machine Manager clone check failed: {} -> {} cloned={:?}",
            cap.machine_count_before, cap.machine_count_after, cap.cloned_custom_machine_id
        )));
    }
    Ok(())
}

pub fn verify_r4_machine_manager_edited_tabs(
    cap: &GuiR4MachineManagerCapture,
) -> Result<(), StepError> {
    if cap.tabs_visited < 3 || !cap.edited_travel_and_spindle || !cap.edited_rotary_and_tools_tab {
        return Err(StepError::Assertion(format!(
            "Machine Manager edited tabs check failed: tabs={} specs={} rot={}",
            cap.tabs_visited, cap.edited_travel_and_spindle, cap.edited_rotary_and_tools_tab
        )));
    }
    Ok(())
}

pub fn verify_r4_machine_manager_applied(
    cap: &GuiR4MachineManagerCapture,
) -> Result<(), StepError> {
    if !cap.applied_as_project_and_default {
        return Err(StepError::Assertion(
            "cloned custom machine was not applied as active project machine".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_machine_manager_count_decreased(
    cap: &GuiR4MachineManagerCapture,
) -> Result<(), StepError> {
    if cap.machine_count_after + 1 != cap.machine_count_before {
        return Err(StepError::Assertion(format!(
            "expected Machine Manager count -1 ({} -> {})",
            cap.machine_count_before, cap.machine_count_after
        )));
    }
    Ok(())
}

pub fn verify_r4_machine_manager_cloned_absent(
    cap: &GuiR4MachineManagerCapture,
) -> Result<(), StepError> {
    if cap.cloned_machine_still_present || !cap.deleted_custom_machine {
        return Err(StepError::Assertion(
            "cloned custom machine is still present after Delete Custom".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_machine_manager_crud(cap: &GuiR4MachineManagerCapture) -> Result<(), StepError> {
    verify_r4_machine_manager_stability(cap)?;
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
            "Machine Manager CRUD composite failed: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_r4_gcode_preview_split_and_inspector(
    cap: &GuiR4GcodePreviewCapture,
) -> Result<(), StepError> {
    if cap.pane_frames_audited < 3
        || cap.split_file_count == 0
        || !cap.file_tab_switched
        || !cap.post_inspector_action_emitted
    {
        return Err(StepError::Assertion(format!(
            "G-Code Preview split/inspector failed: frames={} files={} tab_sw={} post_insp={}",
            cap.pane_frames_audited,
            cap.split_file_count,
            cap.file_tab_switched,
            cap.post_inspector_action_emitted
        )));
    }
    Ok(())
}

pub fn verify_r4_gcode_preview_profile_and_backplot(
    cap: &GuiR4GcodePreviewCapture,
) -> Result<(), StepError> {
    if !cap.post_profile_switched
        || !cap.backplot_gcode_viewer_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "G-Code Preview profile/backplot failed: prof_sw={} bp={} glyphs={:?}",
            cap.post_profile_switched,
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
    verify_r4_gcode_preview_split_and_inspector(cap)?;
    verify_r4_gcode_preview_profile_and_backplot(cap)
}

pub fn verify_r4_simulation_at_end(cap: &GuiR4SimulationUiCapture) -> Result<(), StepError> {
    if cap.total_time_sec <= 0.0
        || (cap.current_time_sec - cap.total_time_sec).abs() >= 1e-3
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "expected simulation time at end ({:.4} vs {:.4}) with 0 glyphs: {:?}",
            cap.current_time_sec, cap.total_time_sec, cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_stepped_forward(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if cap.current_time_sec <= 0.0 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected ArrowRight to advance time > 0, got {:.4}",
            cap.current_time_sec
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_stepped_backward(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if cap.current_time_sec > cap.time_before_sec || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected ArrowLeft to move time <= {:.4}, got {:.4}",
            cap.time_before_sec, cap.current_time_sec
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_next_op_and_tool(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if cap.current_time_sec <= 0.0 || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected Next Op / Next Tool time > 0, got {:.4}",
            cap.current_time_sec
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_playing(cap: &GuiR4SimulationUiCapture) -> Result<(), StepError> {
    if !cap.is_playing_now
        || cap.current_time_sec <= 0.0
        || !cap.speed_multiplier_changed
        || cap.pane_frames_audited < 4
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "expected active simulation playback > 0s: playing={} t={:.4} speed={} frames={}",
            cap.is_playing_now,
            cap.current_time_sec,
            cap.speed_multiplier_changed,
            cap.pane_frames_audited
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_paused(cap: &GuiR4SimulationUiCapture) -> Result<(), StepError> {
    if cap.is_playing_now || cap.current_time_sec <= 0.0 || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "expected paused simulation playback at > 0s: playing={} t={:.4}",
            cap.is_playing_now, cap.current_time_sec
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_scrub_dist(
    cap: &GuiR4SimulationUiCapture,
    expected_dist: bool,
) -> Result<(), StepError> {
    if cap.scrub_by_distance_now != expected_dist || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected scrub_by_distance={expected_dist}, got {}",
            cap.scrub_by_distance_now
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_gouge_tol_default(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if !cap.gouge_tol_matches_default || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(
            "expected Simulation gouge tolerance to match default after Reset Defaults".to_string(),
        ));
    }
    Ok(())
}

pub fn verify_r4_simulation_metrology_cards(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if cap.pane_frames_audited < 3
        || !cap.metrology_and_finish_cards_rendered
        || !cap.exotic_glyph_violations.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "Simulation metrology/finish cards check failed: frames={} cards={} glyphs={:?}",
            cap.pane_frames_audited,
            cap.metrology_and_finish_cards_rendered,
            cap.exotic_glyph_violations
        )));
    }
    Ok(())
}

pub fn verify_r4_simulation_multi_setup_summary(
    cap: &GuiR4SimulationUiCapture,
) -> Result<(), StepError> {
    if !cap.multi_setup_summary_rendered || !cap.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(
            "Simulation multi-setup summary card was not rendered".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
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
            "Simulation UI controls composite failed: {cap:?}"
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

fn machine_mgr_cap(world: &BddWorld) -> Result<&GuiR4MachineManagerCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .machine_manager
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.machine_manager".to_string()))
}

fn gcode_preview_cap(world: &BddWorld) -> Result<&GuiR4GcodePreviewCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .gcode_preview
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.gcode_preview".to_string()))
}

fn sim_ui_cap(world: &BddWorld) -> Result<&GuiR4SimulationUiCapture, StepError> {
    world
        .gui_state
        .shell_panels_r4
        .simulation_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shell_panels_r4.simulation_ui".to_string()))
}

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

fn then_verify_machine_manager_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_stability(machine_mgr_cap(world)?)
}

fn then_verify_machine_manager_search(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_search(machine_mgr_cap(world)?)
}

fn then_verify_machine_manager_cloned(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_cloned(machine_mgr_cap(world)?)
}

fn then_verify_machine_manager_edited_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_edited_tabs(machine_mgr_cap(world)?)
}

fn then_verify_machine_manager_applied(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_applied(machine_mgr_cap(world)?)
}

fn then_verify_machine_manager_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_count_decreased(machine_mgr_cap(world)?)
}

fn then_verify_machine_manager_cloned_absent(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_machine_manager_cloned_absent(machine_mgr_cap(world)?)
}

fn then_verify_gcode_preview_split_and_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_gcode_preview_split_and_inspector(gcode_preview_cap(world)?)
}

fn then_verify_gcode_preview_profile_and_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_gcode_preview_profile_and_backplot(gcode_preview_cap(world)?)
}

fn then_verify_gcode_export_safety_gates(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_gcode_export_safety_gates(gcode_preview_cap(world)?)
}

fn then_verify_simulation_at_end(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_at_end(sim_ui_cap(world)?)
}

fn then_verify_simulation_stepped_forward(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_stepped_forward(sim_ui_cap(world)?)
}

fn then_verify_simulation_stepped_backward(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_stepped_backward(sim_ui_cap(world)?)
}

fn then_verify_simulation_next_op_and_tool(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_next_op_and_tool(sim_ui_cap(world)?)
}

fn then_verify_simulation_playing(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_playing(sim_ui_cap(world)?)
}

fn then_verify_simulation_paused(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_paused(sim_ui_cap(world)?)
}

fn then_verify_simulation_scrub_dist_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_scrub_dist(sim_ui_cap(world)?, true)
}

fn then_verify_simulation_scrub_dist_disabled(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_scrub_dist(sim_ui_cap(world)?, false)
}

fn then_verify_simulation_gouge_tol_default(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_gouge_tol_default(sim_ui_cap(world)?)
}

fn then_verify_simulation_metrology_cards(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_metrology_cards(sim_ui_cap(world)?)
}

fn then_verify_simulation_multi_setup_summary(world: &mut BddWorld) -> Result<(), StepError> {
    verify_r4_simulation_multi_setup_summary(sim_ui_cap(world)?)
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
