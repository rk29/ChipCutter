//! BDD step bindings and read-only verifiers for
//! `behavior/gui/desktop_panels_expressions_and_viewport_tools.feature`.

use crate::{
    driver::tier3_types::{GuiDesktopWorkflowRequest, GuiInteractiveObs},
    registry::{StepError, StepRegistry},
    steps::params::{
        GuiDesktopPanelInteraction, GuiExprInputInteraction, GuiExtendedPickWorkflow,
        GuiFocusTargetKind, GuiPaletteSearchAction, GuiViewportOverlayWorkflow,
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a desktop GUI project focused on an expression-enabled inspector field",
        |world| {
            world.prefix_cache_eligible = false;
            Ok(())
        },
    );
    reg.given(
        "a desktop GUI project loaded with the Machined Plate sample",
        |world| {
            world.prefix_cache_eligible = false;
            Ok(())
        },
    );
    reg.when_param(
        "I drive the expression input widget with {interaction:GuiExprInputInteraction}",
        |world, interaction: GuiExprInputInteraction| {
            run_gui_desktop(world, GuiDesktopWorkflowRequest::ExprInput(interaction))
        },
    );
    reg.then_param(
        "the expression input interaction {interaction:GuiExprInputInteraction} updates state with zero exotic glyphs",
        |world, interaction: GuiExprInputInteraction| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_desktop_obs(obs, &format!("{interaction:?}"))
        },
    );

    reg.when_param(
        "I open the command palette and execute {action:GuiPaletteSearchAction}",
        |world, action: GuiPaletteSearchAction| {
            run_gui_desktop(world, GuiDesktopWorkflowRequest::PaletteAction(action))
        },
    );
    reg.then_param(
        "the command palette action {action:GuiPaletteSearchAction} completes with zero exotic glyphs",
        |world, action: GuiPaletteSearchAction| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_desktop_obs(obs, &format!("{action:?}"))
        },
    );

    reg.when_param(
        "I drive extended 3D viewport pick workflow {mode:GuiExtendedPickWorkflow}",
        |world, mode: GuiExtendedPickWorkflow| {
            run_gui_desktop(world, GuiDesktopWorkflowRequest::ExtendedPick(mode))
        },
    );
    reg.then_param(
        "the extended 3D viewport pick workflow {mode:GuiExtendedPickWorkflow} transitions state with zero exotic glyphs",
        |world, mode: GuiExtendedPickWorkflow| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_desktop_obs(obs, &format!("{mode:?}"))
        },
    );

    reg.when_param(
        "I drive the viewport inspection overlay workflow {workflow:GuiViewportOverlayWorkflow}",
        |world, workflow: GuiViewportOverlayWorkflow| {
            run_gui_desktop(world, GuiDesktopWorkflowRequest::ViewportOverlay(workflow))
        },
    );
    reg.then_param(
        "the viewport inspection overlay workflow {workflow:GuiViewportOverlayWorkflow} renders with zero exotic glyphs",
        |world, workflow: GuiViewportOverlayWorkflow| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_desktop_obs(obs, &format!("{workflow:?}"))
        },
    );

    reg.when_param(
        "I interact with desktop modal or workspace panel {panel:GuiDesktopPanelInteraction}",
        |world, panel: GuiDesktopPanelInteraction| {
            run_gui_desktop(world, GuiDesktopWorkflowRequest::DesktopPanel(panel))
        },
    );
    reg.then_param(
        "the desktop panel interaction {panel:GuiDesktopPanelInteraction} completes with zero exotic glyphs",
        |world, panel: GuiDesktopPanelInteraction| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_desktop_obs(obs, &format!("{panel:?}"))
        },
    );

    reg.when_param(
        "I focus {target:GuiFocusTargetKind} through the embedded GUI focus tool",
        |world, target: GuiFocusTargetKind| {
            run_gui_desktop(world, GuiDesktopWorkflowRequest::FocusItem(target))
        },
    );
    reg.then_param(
        "the embedded GUI workspace focuses {target:GuiFocusTargetKind} with zero exotic glyphs",
        |world, target: GuiFocusTargetKind| {
            let obs = require_state!(world.tier3.gui_obs.as_ref());
            verify_gui_desktop_obs(obs, &format!("{target:?}"))
        },
    );
}

fn run_gui_desktop(world: &mut BddWorld, req: GuiDesktopWorkflowRequest) -> Result<(), StepError> {
    world.tier3.wave2_gui_req = Some(req);
    let obs = world.driver.tier3_gui_desktop_workflow(req)?;
    world.mark_driver_exercised();
    world.tier3.gui_obs = Some(obs);
    Ok(())
}

/// Pure read-only verifier for Wave 2 real-widget desktop GUI workflows.
pub fn verify_gui_desktop_obs(obs: &GuiInteractiveObs, label: &str) -> Result<(), StepError> {
    ensure_step!(
        obs.exotic_glyph_violations == 0 && obs.state_changed,
        "GUI desktop workflow '{label}' failed: glyphs={}, changed={}, summary={}",
        obs.exotic_glyph_violations,
        obs.state_changed,
        obs.summary
    );
    Ok(())
}
