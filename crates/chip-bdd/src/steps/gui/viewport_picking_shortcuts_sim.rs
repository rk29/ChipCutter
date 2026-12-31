//! BDD step bindings and read-only verifiers for
//! `behavior/gui/viewport_picking_shortcuts_and_sim_controls.feature` (`DriverKind::Gui` ONLY).

use crate::{
    driver::tier3_types::GuiInteractiveObs,
    registry::{StepError, StepRegistry},
    steps::params::{
        GuiEscapeCascadeLayer, GuiGlobalShortcutAction, GuiSimDisplayToggle,
        GuiViewportHotkeyAction, GuiViewportPickScenario,
    },
};

pub fn register(reg: &mut StepRegistry) {
    // 1. Interactive viewport picking modes
    reg.given(
        "an open desktop workspace with a 3D machined plate and active CAM setup",
        |world| {
            world.prefix_cache_eligible = false;
            Ok(())
        },
    );
    reg.when_param(
        "I drive interactive viewport picking mode {mode:GuiViewportPickScenario} through rendered widgets",
        |world, mode: GuiViewportPickScenario| {
            let obs = world.driver.tier3_gui_viewport_pick(mode)?;
            world.mark_driver_exercised();
            world.tier3.gui_pick_scenario = Some(mode);
            world.tier3.gui_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "interactive viewport picking mode {mode:GuiViewportPickScenario} updates workspace state with 0 exotic glyphs",
        |world, mode: GuiViewportPickScenario| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_viewport_pick(obs, mode)
        },
    );

    // 2. Global keyboard shortcuts
    reg.given_param(
        "an open desktop workspace prepared for global shortcut {shortcut:GuiGlobalShortcutAction}",
        |world, shortcut: GuiGlobalShortcutAction| {
            world.prefix_cache_eligible = false;
            world.tier3.gui_shortcut_action = Some(shortcut);
            Ok(())
        },
    );
    reg.when_param(
        "I press global desktop keyboard shortcut {shortcut:GuiGlobalShortcutAction}",
        |world, shortcut: GuiGlobalShortcutAction| {
            let obs = world.driver.tier3_gui_global_shortcut(shortcut)?;
            world.mark_driver_exercised();
            world.tier3.gui_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "global desktop keyboard shortcut {shortcut:GuiGlobalShortcutAction} produces the expected workspace state",
        |world, shortcut: GuiGlobalShortcutAction| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_global_shortcut(obs, shortcut)
        },
    );

    // 3. Viewport single-key hotkeys
    reg.when_param(
        "I press viewport hotkey {hotkey:GuiViewportHotkeyAction}",
        |world, hotkey: GuiViewportHotkeyAction| {
            let obs = world.driver.tier3_gui_viewport_hotkey(hotkey)?;
            world.mark_driver_exercised();
            world.tier3.gui_hotkey_action = Some(hotkey);
            world.tier3.gui_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "viewport hotkey {hotkey:GuiViewportHotkeyAction} updates camera or viewport interaction state",
        |world, hotkey: GuiViewportHotkeyAction| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_viewport_hotkey(obs, hotkey)
        },
    );

    // 4. Escape cascade
    reg.given_param(
        "an open desktop workspace with Escape cascade layer {layer:GuiEscapeCascadeLayer} active",
        |world, layer: GuiEscapeCascadeLayer| {
            world.prefix_cache_eligible = false;
            world.tier3.gui_escape_layer = Some(layer);
            Ok(())
        },
    );
    reg.when("I press Escape to unwind the desktop cascade", |world| {
        let layer = require_state!(world.tier3.gui_escape_layer);
        let obs = world.driver.tier3_gui_escape_cascade(layer)?;
        world.mark_driver_exercised();
        world.tier3.gui_obs = Some(obs);
        Ok(())
    });
    reg.then_param(
        "Escape unwinds the {layer:GuiEscapeCascadeLayer} cascade layer to the expected mode",
        |world, layer: GuiEscapeCascadeLayer| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_escape_cascade(obs, layer)
        },
    );

    // 5. Standalone Ctrl+Shift+Z Redo
    reg.given(
        "an open desktop workspace with an undone operation addition",
        |world| {
            world.prefix_cache_eligible = false;
            Ok(())
        },
    );
    reg.when("I invoke redo via Ctrl+Shift+Z", |world| {
        let obs = world.driver.tier3_gui_redo_ctrl_shift_z()?;
        world.mark_driver_exercised();
        world.tier3.gui_obs = Some(obs);
        Ok(())
    });
    reg.then(
        "the workspace operation count reflects the re-applied edit",
        then_slot!(tier3.gui_obs => verify_gui_redo_ctrl_shift_z),
    );

    // 6. Simulation display toggles
    reg.given(
        "an open desktop workspace with completed simulation results for display toggles",
        |world| {
            world.prefix_cache_eligible = false;
            Ok(())
        },
    );
    reg.when_param(
        "I click simulation display toggle {toggle:GuiSimDisplayToggle} in the Simulation panel",
        |world, toggle: GuiSimDisplayToggle| {
            let obs = world.driver.tier3_gui_sim_display_toggle(toggle)?;
            world.mark_driver_exercised();
            world.tier3.gui_sim_toggle = Some(toggle);
            world.tier3.gui_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "simulation display toggle {toggle:GuiSimDisplayToggle} updates simulation panel visibility with 0 exotic glyphs",
        |world, toggle: GuiSimDisplayToggle| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_sim_display_toggle(obs, toggle)
        },
    );

    // 7. Simulation speed selector & collision/end jump
    reg.given(
        "an open desktop workspace with a simulated rapid-collision diagnostic",
        |world| {
            world.prefix_cache_eligible = false;
            Ok(())
        },
    );
    reg.when(
        "I click the simulation speed selector and collision jump controls in the Simulation panel",
        |world| {
            let obs = world.driver.tier3_gui_sim_speed_and_collision_jump()?;
            world.mark_driver_exercised();
            world.tier3.gui_obs = Some(obs);
            Ok(())
        },
    );
    reg.then(
        "the simulation speed multiplier updates with 0 exotic glyphs",
        then_slot!(tier3.gui_obs => verify_gui_sim_speed_updated),
    );
    reg.then(
        "playback jumps to the collision timestamp",
        then_slot!(tier3.gui_obs => verify_gui_sim_timestamp_jumped),
    );
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_gui_viewport_pick(
    obs: &GuiInteractiveObs,
    mode: GuiViewportPickScenario,
) -> Result<(), StepError> {
    ensure_step!(
        obs.exotic_glyph_violations == 0 && obs.state_changed,
        "GUI viewport pick {mode:?} failed: glyphs={}, changed={}, summary={}",
        obs.exotic_glyph_violations,
        obs.state_changed,
        obs.summary
    );
    Ok(())
}

pub fn verify_gui_global_shortcut(
    obs: &GuiInteractiveObs,
    shortcut: GuiGlobalShortcutAction,
) -> Result<(), StepError> {
    ensure_step!(
        obs.exotic_glyph_violations == 0 && obs.state_changed,
        "GUI global shortcut {shortcut:?} failed: glyphs={}, changed={}, summary={}",
        obs.exotic_glyph_violations,
        obs.state_changed,
        obs.summary
    );
    Ok(())
}

pub fn verify_gui_viewport_hotkey(
    obs: &GuiInteractiveObs,
    hotkey: GuiViewportHotkeyAction,
) -> Result<(), StepError> {
    ensure_step!(
        obs.exotic_glyph_violations == 0 && obs.state_changed,
        "GUI viewport hotkey {hotkey:?} failed: glyphs={}, changed={}, summary={}",
        obs.exotic_glyph_violations,
        obs.state_changed,
        obs.summary
    );
    Ok(())
}

pub fn verify_gui_escape_cascade(
    obs: &GuiInteractiveObs,
    layer: GuiEscapeCascadeLayer,
) -> Result<(), StepError> {
    ensure_step!(
        obs.exotic_glyph_violations == 0 && obs.state_changed,
        "GUI Escape cascade {layer:?} failed: glyphs={}, changed={}, summary={}",
        obs.exotic_glyph_violations,
        obs.state_changed,
        obs.summary
    );
    Ok(())
}

pub fn verify_gui_sim_display_toggle(
    obs: &GuiInteractiveObs,
    toggle: GuiSimDisplayToggle,
) -> Result<(), StepError> {
    ensure_step!(
        obs.exotic_glyph_violations == 0 && obs.state_changed && obs.before_flag != obs.after_flag,
        "GUI simulation display toggle {toggle:?} failed: glyphs={}, changed={}, {} -> {}",
        obs.exotic_glyph_violations,
        obs.state_changed,
        obs.before_flag,
        obs.after_flag
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_gui_redo_ctrl_shift_z(obs: &GuiInteractiveObs) =>
        obs.exotic_glyph_violations == 0 && obs.state_changed && obs.after_count == obs.before_count + 1,
        "expected Ctrl+Shift+Z redo to restore op count ({} -> {}), glyphs={}",
        obs.before_count, obs.after_count, obs.exotic_glyph_violations;

    pub fn verify_gui_sim_speed_updated(obs: &GuiInteractiveObs) =>
        obs.exotic_glyph_violations == 0 && (obs.speed_multiplier - 5.0).abs() <= 1e-6,
        "expected speed_multiplier == 5.0x with 0 glyphs, got {}x (glyphs={})",
        obs.speed_multiplier, obs.exotic_glyph_violations;

    pub fn verify_gui_sim_timestamp_jumped(obs: &GuiInteractiveObs) =>
        obs.current_time_sec > 0.0 && obs.target_time_sec > 0.0,
        "expected playback timestamp > 0.0, got {:.3} / {:.3}",
        obs.current_time_sec, obs.target_time_sec;
}
