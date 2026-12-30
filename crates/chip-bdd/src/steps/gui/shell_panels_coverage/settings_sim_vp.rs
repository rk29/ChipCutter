//! Step bindings and pure read-only verifiers for
//! `behavior/gui/settings_machine_gcode_and_simulation_ui.feature`.

use super::dispatch_r4;
use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        GuiR4GcodePreviewCapture, GuiR4MachineManagerCapture, GuiR4SettingsCapture,
        GuiR4SimHeatmapCapture, GuiR4SimulationUiCapture, GuiR4ViewportExtendedCapture,
        GuiShellPanelsRequest as Req,
    },
    registry::{StepError, StepRegistry},
    steps::{
        gui::viewport_capture::verify_render_stats_non_blank_and_distinct,
        params::{SettingsSectionGroupParam, SimHeatmapVisualMode},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Given Preconditions ──────────────────────────────────────────────────────────────────────
    reg.given(
        "a custom machine profile has been cloned in Machine Manager",
        |w| dispatch_r4(w, Req::MachineManagerClone),
    );
    reg.given(
        "the simulation timeline has stepped forward with ArrowRight",
        |w| dispatch_r4(w, Req::SimulationStepForward),
    );
    reg.given(
        "simulation playback is running on the Simulation timeline",
        |w| dispatch_r4(w, Req::SimulationPlay),
    );
    reg.given("distance-based simulation scrubbing is enabled", |w| {
        dispatch_r4(w, Req::SimulationScrubDist)
    });
    reg.given("the Simulation gouge tolerance has been customized", |w| {
        dispatch_r4(w, Req::SimulationCustomizeGougeTolerance)
    });

    // ── When Steps ───────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I configure the {group:SettingsSectionGroupParam} section in Application Settings",
        |w: &mut BddWorld, group: SettingsSectionGroupParam| {
            dispatch_r4(w, Req::SettingsSectionGroup(group))
        },
    );
    reg.when(
        "I clone a built-in machine profile in Machine Manager",
        |w| dispatch_r4(w, Req::MachineManagerClone),
    );
    reg.when(
        "I edit and apply the custom machine profile across all 3 Machine Manager tabs",
        |w| dispatch_r4(w, Req::MachineManagerEditAndApply),
    );
    reg.when("I click Delete Custom in Machine Manager", |w| {
        dispatch_r4(w, Req::MachineManagerDeleteCustom)
    });
    reg.when(
        "I inspect split-by-tool G-code tabs, switch post profiles, and open the backplot G-code viewer",
        |w| dispatch_r4(w, Req::GcodePreviewTabsAndProfile),
    );
    reg.when(
        "I trigger the unverified and critical-crash G-Code Preview export safety gates",
        |w| dispatch_r4(w, Req::GcodeExportSafetyGates),
    );
    reg.when("I click End on the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationJumpEnd)
    });
    reg.when("I press ArrowRight in the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationStepForward)
    });
    reg.when("I press ArrowLeft in the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationStepBackward)
    });
    reg.when(
        "I click Next Op and Next Tool on the Simulation timeline",
        |w| dispatch_r4(w, Req::SimulationNextOpAndTool),
    );
    reg.when("I click Play on the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationPlay)
    });
    reg.when("I click Pause on the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationPause)
    });
    reg.when("I click Dist on the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationScrubDist)
    });
    reg.when("I click Time on the Simulation timeline", |w| {
        dispatch_r4(w, Req::SimulationScrubTime)
    });
    reg.when(
        "I click Reset Defaults in Simulation Verification Tolerances",
        |w| dispatch_r4(w, Req::SimulationResetTolerances),
    );
    reg.when(
        "I inspect Simulation metrology, finish, and multi-setup summary cards",
        |w| dispatch_r4(w, Req::SimulationInspectMetrologyCards),
    );
    reg.when_param(
        "I switch the simulation stock display to {mode:SimHeatmapVisualMode} and capture the 3D viewport",
        |w: &mut BddWorld, mode: SimHeatmapVisualMode| {
            dispatch_r4(w, Req::SimHeatmapVisual(mode))
        },
    );
    reg.when(
        "I capture offscreen 3D viewport snapshots for daylight, fixture-plate, and rotary gizmo overlays",
        |w| dispatch_r4(w, Req::ViewportExtendedModes),
    );

    // ── Then Steps ───────────────────────────────────────────────────────────────────────────────
    reg.then_param(
        "Application Settings stays within 1 px drift across 10 frames and applies the {group:SettingsSectionGroupParam} preferences",
        |w: &mut BddWorld, group: SettingsSectionGroupParam| {
            let cap = require_state!(w.gui_state.shell_panels_r4.settings.as_ref());
            verify_r4_settings_section_group(cap, group)
        },
    );
    reg.then(
        "Machine Manager stays within 1 px drift across 10 frames",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_stability),
    );
    reg.then(
        "the Machine Manager search filter matches Carvera",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_search),
    );
    reg.then(
        "the Machine Manager machine count increases by 1 with the cloned profile selected",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_cloned),
    );
    reg.then(
        "all 3 Machine Manager editor tabs render the edited custom machine",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_edited_tabs),
    );
    reg.then(
        "the cloned custom machine is applied as the active project machine",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_applied),
    );
    reg.then(
        "the Machine Manager machine count decreases by 1",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_count_decreased),
    );
    reg.then(
        "the cloned custom machine is absent from the Machine Manager list",
        then_slot!(gui_state.shell_panels_r4.machine_manager => verify_r4_machine_manager_cloned_absent),
    );
    reg.then(
        "G-Code Preview renders split files and opens the Post Inspector",
        then_slot!(gui_state.shell_panels_r4.gcode_preview => verify_r4_gcode_preview_split_and_inspector),
    );
    reg.then(
        "G-Code Preview switches to the new profile and renders backplot lines with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.gcode_preview => verify_r4_gcode_preview_profile_and_backplot),
    );
    reg.then(
        "both G-Code Preview safety-gate modals stay within 1 px drift across 10 frames with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.gcode_preview => verify_r4_gcode_export_safety_gates),
    );
    reg.then(
        "the simulation timeline time equals the total duration with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_at_end),
    );
    reg.then(
        "the simulation timeline time advances past 0 seconds",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_stepped_forward),
    );
    reg.then(
        "the simulation timeline time moves back to or before the stepped time",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_stepped_backward),
    );
    reg.then(
        "the simulation timeline advances to a positive operation timestamp",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_next_op_and_tool),
    );
    reg.then(
        "simulation playback is currently running at a positive timestamp",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_playing),
    );
    reg.then(
        "simulation playback is currently paused at a positive timestamp",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_paused),
    );
    reg.then(
        "distance-based simulation scrubbing is currently enabled",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => |c| verify_r4_simulation_scrub_dist(c, true)),
    );
    reg.then(
        "distance-based simulation scrubbing is currently disabled",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => |c| verify_r4_simulation_scrub_dist(c, false)),
    );
    reg.then(
        "the Simulation gouge tolerance equals the default value",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_gouge_tol_default),
    );
    reg.then(
        "Simulation metrology and finish cards render with 0 exotic glyphs",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_metrology_cards),
    );
    reg.then(
        "the multi-setup summary card renders in the Simulation panel",
        then_slot!(gui_state.shell_panels_r4.simulation_ui => verify_r4_simulation_multi_setup_summary),
    );
    reg.then_param(
        "the {mode:SimHeatmapVisualMode} stock view renders a non-empty legend and non-blank shaded pixels distinct from the baseline",
        |w: &mut BddWorld, mode: SimHeatmapVisualMode| {
            let cap = require_state!(w.gui_state.shell_panels_r4.sim_heatmap.as_ref());
            verify_r4_sim_heatmap_visual(cap, mode)
        },
    );
    reg.then(
        "every extended 3D viewport snapshot renders non-blank shaded pixels distinct from the baseline with pin and snap overlays",
        then_slot!(gui_state.shell_panels_r4.viewport_extended => verify_r4_viewport_extended_modes),
    );
}

// ── Pure Verifiers (public for negative unit tests) ──────────────────────────────────────────────

pub fn verify_r4_settings_section_group(
    cap: &GuiR4SettingsCapture,
    group: SettingsSectionGroupParam,
) -> Result<(), StepError> {
    let rep = require_step!(
        cap.modal_stability.as_ref(),
        "missing Application Settings modal stability report"
    );
    verify_modal_stability_report("Application Settings", rep)?;
    match group {
        SettingsSectionGroupParam::GeneralAndViewport => ensure_step!(
            cap.sections_visited >= 2
                && cap.theme_switched
                && cap.units_switched
                && cap.mouse_preset_and_projection_switched,
            "Application Settings general-and-viewport failed: sections={} theme={} units={} vp={}",
            cap.sections_visited,
            cap.theme_switched,
            cap.units_switched,
            cap.mouse_preset_and_projection_switched
        ),
        SettingsSectionGroupParam::SimulationAndMachine => ensure_step!(
            cap.sections_visited >= 2
                && cap.sim_engine_and_skinning_switched
                && cap.default_machine_switched,
            "Application Settings simulation-and-machine failed: sections={} sim={} mach={}",
            cap.sections_visited,
            cap.sim_engine_and_skinning_switched,
            cap.default_machine_switched
        ),
        SettingsSectionGroupParam::McpServer => ensure_step!(
            cap.sections_visited >= 1
                && cap.mcp_scopes_and_token_rendered
                && cap.mcp_save_settings_triggered,
            "Application Settings mcp-server failed: sections={} mcp_tok={} mcp_save={}",
            cap.sections_visited,
            cap.mcp_scopes_and_token_rendered,
            cap.mcp_save_settings_triggered
        ),
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r4_settings_all_sections(cap: &GuiR4SettingsCapture) -> Result<(), StepError> {
    verify_r4_settings_section_group(cap, SettingsSectionGroupParam::GeneralAndViewport)?;
    verify_r4_settings_section_group(cap, SettingsSectionGroupParam::SimulationAndMachine)?;
    verify_r4_settings_section_group(cap, SettingsSectionGroupParam::McpServer)?;
    ensure_step!(
        cap.sections_visited >= 5,
        "Application Settings sections_visited {} < 5",
        cap.sections_visited
    );
    Ok(())
}

pub fn verify_r4_machine_manager_stability(
    cap: &GuiR4MachineManagerCapture,
) -> Result<(), StepError> {
    let rep = require_step!(
        cap.modal_stability.as_ref(),
        "missing Machine Manager modal stability report"
    );
    verify_modal_stability_report("Machine Manager", rep)
}

define_capture_verifiers! {
    pub fn verify_r4_machine_manager_search(cap: &GuiR4MachineManagerCapture) =>
        cap.search_filtered_machines,
        "Machine Manager search filter did not match Carvera";
    pub fn verify_r4_machine_manager_cloned(cap: &GuiR4MachineManagerCapture) =>
        cap.machine_count_after == cap.machine_count_before + 1
            && cap.cloned_custom_machine_id.is_some()
            && cap.cloned_machine_still_present,
        "Machine Manager clone check failed: {} -> {} cloned={:?}",
        cap.machine_count_before, cap.machine_count_after, cap.cloned_custom_machine_id;
    pub fn verify_r4_machine_manager_edited_tabs(cap: &GuiR4MachineManagerCapture) =>
        cap.tabs_visited >= 3 && cap.edited_travel_and_spindle && cap.edited_rotary_and_tools_tab,
        "Machine Manager edited tabs check failed: tabs={} specs={} rot={}",
        cap.tabs_visited, cap.edited_travel_and_spindle, cap.edited_rotary_and_tools_tab;
    pub fn verify_r4_machine_manager_applied(cap: &GuiR4MachineManagerCapture) =>
        cap.applied_as_project_and_default,
        "cloned custom machine was not applied as active project machine";
    pub fn verify_r4_machine_manager_count_decreased(cap: &GuiR4MachineManagerCapture) =>
        cap.machine_count_after + 1 == cap.machine_count_before,
        "expected Machine Manager count -1 ({} -> {})",
        cap.machine_count_before, cap.machine_count_after;
    pub fn verify_r4_machine_manager_cloned_absent(cap: &GuiR4MachineManagerCapture) =>
        !cap.cloned_machine_still_present && cap.deleted_custom_machine,
        "cloned custom machine is still present after Delete Custom";

    pub fn verify_r4_gcode_preview_split_and_inspector(cap: &GuiR4GcodePreviewCapture) =>
        cap.pane_frames_audited >= 3
            && cap.split_file_count != 0
            && cap.file_tab_switched
            && cap.post_inspector_action_emitted,
        "G-Code Preview split/inspector failed: frames={} files={} tab_sw={} post_insp={}",
        cap.pane_frames_audited, cap.split_file_count, cap.file_tab_switched, cap.post_inspector_action_emitted;
    pub fn verify_r4_gcode_preview_profile_and_backplot(cap: &GuiR4GcodePreviewCapture) =>
        cap.post_profile_switched
            && cap.backplot_gcode_viewer_rendered
            && cap.exotic_glyph_violations.is_empty(),
        "G-Code Preview profile/backplot failed: prof_sw={} bp={} glyphs={:?}",
        cap.post_profile_switched, cap.backplot_gcode_viewer_rendered, cap.exotic_glyph_violations;

    pub fn verify_r4_simulation_at_end(cap: &GuiR4SimulationUiCapture) =>
        cap.total_time_sec > 0.0
            && (cap.current_time_sec - cap.total_time_sec).abs() < 1e-3
            && cap.exotic_glyph_violations.is_empty(),
        "expected simulation time at end ({:.4} vs {:.4}) with 0 glyphs: {:?}",
        cap.current_time_sec, cap.total_time_sec, cap.exotic_glyph_violations;
    pub fn verify_r4_simulation_stepped_forward(cap: &GuiR4SimulationUiCapture) =>
        cap.current_time_sec > 0.0 && cap.exotic_glyph_violations.is_empty(),
        "expected ArrowRight to advance time > 0, got {:.4}", cap.current_time_sec;
    pub fn verify_r4_simulation_stepped_backward(cap: &GuiR4SimulationUiCapture) =>
        cap.current_time_sec <= cap.time_before_sec && cap.exotic_glyph_violations.is_empty(),
        "expected ArrowLeft to move time <= {:.4}, got {:.4}", cap.time_before_sec, cap.current_time_sec;
    pub fn verify_r4_simulation_next_op_and_tool(cap: &GuiR4SimulationUiCapture) =>
        cap.current_time_sec > 0.0 && cap.exotic_glyph_violations.is_empty(),
        "expected Next Op / Next Tool time > 0, got {:.4}", cap.current_time_sec;
    pub fn verify_r4_simulation_playing(cap: &GuiR4SimulationUiCapture) =>
        cap.is_playing_now
            && cap.current_time_sec > 0.0
            && cap.speed_multiplier_changed
            && cap.pane_frames_audited >= 4
            && cap.exotic_glyph_violations.is_empty(),
        "expected active simulation playback > 0s: playing={} t={:.4} speed={} frames={}",
        cap.is_playing_now, cap.current_time_sec, cap.speed_multiplier_changed, cap.pane_frames_audited;
    pub fn verify_r4_simulation_paused(cap: &GuiR4SimulationUiCapture) =>
        !cap.is_playing_now && cap.current_time_sec > 0.0 && cap.exotic_glyph_violations.is_empty(),
        "expected paused simulation playback at > 0s: playing={} t={:.4}",
        cap.is_playing_now, cap.current_time_sec;
    pub fn verify_r4_simulation_gouge_tol_default(cap: &GuiR4SimulationUiCapture) =>
        cap.gouge_tol_matches_default && cap.exotic_glyph_violations.is_empty(),
        "expected Simulation gouge tolerance to match default after Reset Defaults";
    pub fn verify_r4_simulation_metrology_cards(cap: &GuiR4SimulationUiCapture) =>
        cap.pane_frames_audited >= 3
            && cap.metrology_and_finish_cards_rendered
            && cap.exotic_glyph_violations.is_empty(),
        "Simulation metrology/finish cards check failed: frames={} cards={} glyphs={:?}",
        cap.pane_frames_audited, cap.metrology_and_finish_cards_rendered, cap.exotic_glyph_violations;
    pub fn verify_r4_simulation_multi_setup_summary(cap: &GuiR4SimulationUiCapture) =>
        cap.multi_setup_summary_rendered && cap.exotic_glyph_violations.is_empty(),
        "Simulation multi-setup summary card was not rendered";
    #[cfg(test)]
    pub fn verify_r4_simulation_ui_controls(cap: &GuiR4SimulationUiCapture) =>
        cap.pane_frames_audited >= 5
            && cap.transport_start_and_end_worked
            && cap.transport_step_forward_back_worked
            && cap.transport_next_op_and_tool_worked
            && cap.play_pause_advanced_time
            && cap.speed_multiplier_changed
            && cap.scrub_distance_mode_toggled
            && cap.tolerances_customized_and_reset
            && cap.metrology_and_finish_cards_rendered
            && cap.multi_setup_summary_rendered
            && cap.exotic_glyph_violations.is_empty(),
        "Simulation UI controls composite failed: {cap:?}";
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_r4_gcode_preview_and_safety_gates(cap: &GuiR4GcodePreviewCapture) => [
        verify_r4_gcode_export_safety_gates,
        verify_r4_gcode_preview_split_and_inspector,
        verify_r4_gcode_preview_profile_and_backplot,
    ];
}

#[cfg(test)]
pub fn verify_r4_machine_manager_crud(cap: &GuiR4MachineManagerCapture) -> Result<(), StepError> {
    verify_r4_machine_manager_stability(cap)?;
    ensure_step!(
        cap.tabs_visited >= 3
            && cap.search_filtered_machines
            && cap.cloned_custom_machine_id.is_some()
            && cap.edited_travel_and_spindle
            && cap.edited_rotary_and_tools_tab
            && cap.applied_as_project_and_default
            && cap.deleted_custom_machine
            && cap.machine_count_restored,
        "Machine Manager CRUD composite failed: {cap:?}"
    );
    Ok(())
}

pub fn verify_r4_gcode_export_safety_gates(
    cap: &GuiR4GcodePreviewCapture,
) -> Result<(), StepError> {
    let unv = require_step!(
        cap.unverified_safety_gate_stability.as_ref(),
        "missing unverified safety gate stability report"
    );
    verify_modal_stability_report("G-Code Unverified Safety Gate", unv)?;
    let crash = require_step!(
        cap.crash_safety_gate_stability.as_ref(),
        "missing crash safety gate stability report"
    );
    verify_modal_stability_report("G-Code Critical Crash Safety Gate", crash)?;
    ensure_step!(
        cap.pane_frames_audited >= 3 && cap.exotic_glyph_violations.is_empty(),
        "G-Code safety gates audit failed: frames={} glyphs={:?}",
        cap.pane_frames_audited,
        cap.exotic_glyph_violations
    );
    Ok(())
}

pub fn verify_r4_simulation_scrub_dist(
    cap: &GuiR4SimulationUiCapture,
    expected_dist: bool,
) -> Result<(), StepError> {
    ensure_step!(
        cap.scrub_by_distance_now == expected_dist && cap.exotic_glyph_violations.is_empty(),
        "expected scrub_by_distance={expected_dist}, got {}",
        cap.scrub_by_distance_now
    );
    Ok(())
}

pub fn verify_r4_sim_heatmap_visual(
    cap: &GuiR4SimHeatmapCapture,
    expected_mode: SimHeatmapVisualMode,
) -> Result<(), StepError> {
    ensure_step!(
        cap.mode == expected_mode,
        "heatmap mode mismatch: expected {expected_mode:?}, got {:?}",
        cap.mode
    );
    ensure_step!(
        !cap.legend_rendered_title.is_empty()
            && !cap.legend_summary_line.is_empty()
            && cap.pane_frames_audited >= 2
            && cap.exotic_glyph_violations.is_empty(),
        "heatmap legend/ASCII audit failed: title={:?} summary={:?} frames={} glyphs={:?}",
        cap.legend_rendered_title,
        cap.legend_summary_line,
        cap.pane_frames_audited,
        cap.exotic_glyph_violations
    );
    verify_render_stats_non_blank_and_distinct(
        &cap.offscreen_stats,
        &format!("sim-heatmap-{expected_mode:?}"),
        true,
    )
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
    ensure_step!(
        cap.probed_pin_callout_rendered
            && cap.sketch_snap_badge_rendered
            && cap.exotic_glyph_violations.is_empty(),
        "extended viewport overlays failed: pin_callout={} sketch_snap={} glyphs={:?}",
        cap.probed_pin_callout_rendered,
        cap.sketch_snap_badge_rendered,
        cap.exotic_glyph_violations
    );
    Ok(())
}
