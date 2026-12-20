//! Step bindings and pure the reusable step-library rule verifiers for
//! `behavior/gui/operation_inspector_tabs_and_passes.feature`.

use super::invoke_r3;
use crate::{
    driver::{
        GuiR3Outcome, GuiR3Request, OpGeometryCapture, OpPasses3dHeightsLinkingCapture,
        OpPasses25dCapture, OpToolTabCapture,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Scenario 1: Tool Tab ─────────────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains an operation with compatible and incompatible cutters available in the tool library",
        given_op_tool_library_workspace,
    );
    reg.when(
        "I select a cutter, switch material presets, toggle chipload locking, edit coupled spindle speed, surface speed, feedrate, chipload, and coolant, and reset overrides in the Operation Inspector Tool tab",
        when_drive_op_tool_tab,
    );
    reg.then(
        "the Operation Inspector Tool tab couples speeds and feeds accurately, materializes derived presets, and resets overrides cleanly",
        then_verify_op_tool_tab,
    );

    // ── Scenario 2: Geometry, Cutting Area & Keep-Out Regions ────────────────────────────────────
    reg.given(
        "the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions",
        given_op_geometry_boundaries_workspace,
    );
    reg.when(
        "I configure machining boundaries, pocket and contour cutting areas, rotary axial and angular windows, interactive pick modes, and shared keep-out regions in the Operation Inspector Geometry tab",
        when_drive_op_geometry_tab,
    );
    reg.then(
        "the Operation Inspector Geometry tab applies boundary modes, tool containment, rotary windows, selection expansion, and keep-out links accurately",
        then_verify_op_geometry_tab,
    );

    // ── Scenario 3: 2.5D & Specialty Passes ──────────────────────────────────────────────────────
    reg.given(
        "the workspace contains 2.5D milling, drilling, threading, chamfer, engraving, and undercut operations",
        given_op_passes_25d_workspace,
    );
    reg.when(
        "I edit pass parameters across facing, 2D pocket, 2D contour with holding tabs, drilling, thread milling, chamfer, engraving, slot undercut, and dovetail in the Operation Inspector Passes tab",
        when_drive_op_passes_25d,
    );
    reg.then(
        "every 2.5D and specialty strategy updates its pass parameters and holding tab settings cleanly in the Operation Inspector",
        then_verify_op_passes_25d,
    );

    // ── Scenario 4: 3D Surfacing, Deburr3D, Rotary Passes, Heights & Linking ─────────────────────
    reg.given(
        "the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations",
        given_op_passes_3d_rotary_workspace,
    );
    reg.when(
        "I edit 3D surfacing, deburring, and rotary pass options, Z-height references, and linking entry and lead settings in the Operation Inspector",
        when_drive_op_passes_3d_heights_linking,
    );
    reg.then(
        "3D and rotary pass modes, Z-height planes, and linking entry and lead-out settings update accurately in the Operation Inspector",
        then_verify_op_passes_3d_heights_linking,
    );
}

// ── Given / When Implementations ─────────────────────────────────────────────────────────────────

fn given_op_tool_library_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_tool_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareOpToolLibraryWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.op_tool_tab = None;
    Ok(())
}

fn when_drive_op_tool_tab(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::OpToolTabPresetsCouplingAndReset)? {
        GuiR3Outcome::OpToolTab(cap) => {
            world.gui_state.inspectors_r3_p45.op_tool_tab = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op tool tab: {other:?}"
        ))),
    }
}

fn given_op_geometry_boundaries_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_geom_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareOpGeometryBoundariesWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.op_geometry = None;
    Ok(())
}

fn when_drive_op_geometry_tab(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::OpGeometryCuttingAreasAndKeepOuts)? {
        GuiR3Outcome::OpGeometry(cap) => {
            world.gui_state.inspectors_r3_p45.op_geometry = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op geometry tab: {other:?}"
        ))),
    }
}

fn given_op_passes_25d_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_p25d_suffix", 100, 999);
    let _ = invoke_r3(world, GuiR3Request::PrepareOpPasses25dWorkspace { suffix })?;
    world.gui_state.inspectors_r3_p45.op_passes_25d = None;
    Ok(())
}

fn when_drive_op_passes_25d(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::OpPasses25dAndSpecialtyEdit)? {
        GuiR3Outcome::OpPasses25d(cap) => {
            world.gui_state.inspectors_r3_p45.op_passes_25d = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op 2.5D passes: {other:?}"
        ))),
    }
}

fn given_op_passes_3d_rotary_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_p3d_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix },
    )?;
    world
        .gui_state
        .inspectors_r3_p45
        .op_passes_3d_heights_linking = None;
    Ok(())
}

fn when_drive_op_passes_3d_heights_linking(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::OpPasses3dRotaryHeightsAndLinkingEdit)? {
        GuiR3Outcome::OpPasses3dHeightsLinking(cap) => {
            world
                .gui_state
                .inspectors_r3_p45
                .op_passes_3d_heights_linking = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op 3D/heights/linking: {other:?}"
        ))),
    }
}

// ── Pure the reusable step-library rule Verifiers ────────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for Operation Inspector Tool tab.
pub fn verify_op_tool_tab(cap: &OpToolTabCapture) -> Result<(), StepError> {
    if !cap.empty_tool_banner_rendered
        || !cap.incompatible_tool_warning_rendered
        || !cap.compatible_tool_assigned
        || !cap.mismatched_preset_badge_rendered
        || !cap.switched_to_derived_preset
        || !cap.derived_preset_materialized
        || !cap.rpm_coupled_feed_updated
        || !cap.surface_speed_updated_rpm
        || !cap.chipload_and_feed_edited
        || !cap.coolant_changed_and_reset
        || !cap.rct_banner_rendered
        || !cap.all_overrides_reset
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Tool tab verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_tool_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_tool_tab".to_string()))?;
    verify_op_tool_tab(cap)
}

/// Pure read-only verifier for Operation Inspector Geometry, Cutting Area & Keep-Out cards.
pub fn verify_op_geometry_tab(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.machining_boundary_modes_cycled < 4
        || cap.tool_containment_modes_cycled < 3
        || !cap.silhouette_fill_holes_toggled
        || cap.rotary_axial_modes_cycled < 4
        || cap.rotary_angular_presets_cycled < 3
        || !cap.rotary_readout_rendered
        || !cap.pocket_area_modes_toggled
        || !cap.contour_stock_clip_toggled
        || cap.pick_targets_and_modes_cycled < 6
        || !cap.auto_expand_and_sketch_quick_add_worked
        || !cap.shared_avoid_created_linked_edited_detached
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry tab verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_geometry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_geometry".to_string()))?;
    verify_op_geometry_tab(cap)
}

/// Pure read-only verifier for Operation Inspector 2.5D & Specialty Passes tab.
pub fn verify_op_passes_25d(cap: &OpPasses25dCapture) -> Result<(), StepError> {
    if !cap.facing_controls_updated
        || !cap.pocket_modes_and_adaptive_card_updated
        || !cap.contour_passes_and_holding_tabs_updated
        || !cap.manual_tab_footer_and_removal_worked
        || !cap.drill_modes_and_cycles_updated
        || !cap.thread_mill_standard_and_spec_updated
        || !cap.chamfer_modes_updated
        || !cap.vcarve_depth_and_clearing_tool_updated
        || !cap.slot_undercut_and_dovetail_updated
        || !cap.rest_and_feed_opt_cards_toggled
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 2.5D Passes verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_passes_25d(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_25d".to_string()))?;
    verify_op_passes_25d(cap)
}

/// Pure read-only verifier for Operation Inspector 3D/Rotary Passes, Heights & Linking tabs.
pub fn verify_op_passes_3d_heights_linking(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if cap.surface_3d_strategies_updated < 5
        || !cap.deburr3d_and_undercut3d_updated
        || !cap.rotary_strategies_and_indexed_card_updated
        || !cap.heights_refs_and_z_planes_toggled
        || !cap.heights_contextual_and_error_banners_rendered
        || cap.linking_retract_and_entry_modes_cycled < 4
        || !cap.linking_lead_in_and_independent_lead_out_toggled
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 3D/Rotary/Heights/Linking verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_passes_3d_heights_linking(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_passes_3d_heights_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_3d_heights_linking".to_string()))?;
    verify_op_passes_3d_heights_linking(cap)
}
