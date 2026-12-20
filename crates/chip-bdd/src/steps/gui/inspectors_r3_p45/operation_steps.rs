//! Step bindings and pure read-only verifiers for
//! `behavior/gui/operation_inspector_tabs_and_passes.feature`.

use super::invoke_r3;
use crate::{
    driver::{
        GuiR3Outcome, GuiR3Request, OpGeometryCapture, OpPasses3dHeightsLinkingCapture,
        OpPasses25dCapture, OpToolTabCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::OpPasses25dStrategyParam,
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Tool Tab ─────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains an operation with compatible and incompatible cutters available in the tool library",
        given_op_tool_library_workspace,
    );
    reg.when(
        "I select an incompatible cutter and then assign a compatible cutter in the Operation Inspector Tool tab",
        when_drive_op_tool_incompat_and_assign,
    );
    reg.when(
        "I select a mismatched material preset, switch to Use Derived, and save the preset in the Tool tab",
        when_drive_op_tool_preset_materialize,
    );
    reg.when(
        "I edit coupled cutting speeds, feeds, and coolant overrides and click Reset in the Tool tab",
        when_drive_op_tool_coupled_feeds_and_reset,
    );
    reg.then(
        "the Operation Inspector Tool tab displays the empty and incompatibility banners and binds the compatible cutter",
        then_verify_op_tool_incompat_and_assign,
    );
    reg.then(
        "the Operation Inspector Tool tab displays the Mismatch badge, activates Auto derived speeds, and saves a new tool preset",
        then_verify_op_tool_preset_materialize,
    );
    reg.then(
        "coupled speeds and feeds update with an RCT banner and clicking Reset restores every override to inherited",
        then_verify_op_tool_coupled_feeds_and_reset,
    );

    // ── Geometry, Cutting Area & Keep-Out Regions ────────────────────────────────────────────────
    reg.given(
        "the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions",
        given_op_geometry_boundaries_workspace,
    );
    reg.when(
        "I cycle 3D machining boundary sources, silhouette hole fill, and tool containment modes in the Geometry tab",
        when_drive_op_geometry_3d_boundaries,
    );
    reg.when(
        "I cycle 4th-axis rotary axial sources, containment, and angular presets in the Operation Inspector Geometry tab",
        when_drive_op_geometry_rotary_window,
    );
    reg.when(
        "I toggle 2D pocket and contour cutting areas, pick modes, and sketch quick-select in the Geometry tab",
        when_drive_op_geometry_pocket_contour_and_picks,
    );
    reg.when(
        "I create a shared keep-out region, toggle Avoid All Setup Fixtures, and detach it to local in the Geometry tab",
        when_drive_op_geometry_shared_avoid,
    );
    reg.then(
        "all 4 boundary sources and 3 tool containment modes update and silhouette fill-through-holes toggles",
        then_verify_op_geometry_3d_boundaries,
    );
    reg.then(
        "the Geometry tab renders the live Effective U readout and applies all 4 axial sources and 3 angular presets",
        then_verify_op_geometry_rotary_window,
    );
    reg.then(
        "pocket boundary mode, 6 pick modes, sketch quick-add and clear, and contour stock clipping all update",
        then_verify_op_geometry_pocket_contour_and_picks,
    );
    reg.then(
        "the shared keep-out region count increments and fixture avoidance and local detachment both succeed",
        then_verify_op_geometry_shared_avoid,
    );

    // ── 2.5D & Specialty Passes (9-row Scenario Outline) ─────────────────────────────────────────
    reg.given(
        "the workspace contains 2.5D milling, drilling, threading, chamfer, engraving, and undercut operations",
        given_op_passes_25d_workspace,
    );
    reg.when_template(
        "I edit {strategy:OpPasses25dStrategyParam} pass parameters in the Operation Inspector Passes tab",
        when_drive_op_passes_25d_strategy,
    );
    reg.then_template(
        "the Operation Inspector Passes tab updates the {strategy:OpPasses25dStrategyParam} strategy parameters with 0 exotic glyphs",
        then_verify_op_passes_25d_strategy,
    );

    // ── 3D Surfacing, Deburr3D, Rotary Passes, Heights & Linking ─────────────────────────────────
    reg.given(
        "the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations",
        given_op_passes_3d_rotary_workspace,
    );
    reg.when(
        "I edit 3D surfacing, deburr and undercut, and 4th-axis rotary pass options in the Passes tab",
        when_drive_op_passes_3d_and_rotary,
    );
    reg.when(
        "I toggle Show Z-Planes and switch Bottom Ref across rotary and V-carve operations in the Heights tab",
        when_drive_op_heights_planes_and_banners,
    );
    reg.when(
        "I cycle retract policy, all 4 entry modes, and disable Mirror Lead-In in the Operation Inspector Linking tab",
        when_drive_op_linking_retract_entry_and_leads,
    );
    reg.then(
        "all 5 3D surfacing passes, deburr and undercut cards, and rotary pass modes update in the Operation Inspector",
        then_verify_op_passes_3d_and_rotary,
    );
    reg.then(
        "Show Z-Planes and Bottom Ref toggle and rotary Outer Radius and V-carve Flat Depth notices render",
        then_verify_op_heights_planes_and_banners,
    );
    reg.then(
        "all 4 entry modes apply including Pre-Drill X and disabling Mirror Lead-In reveals Tangent Lead-Out",
        then_verify_op_linking_retract_entry_and_leads,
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

fn dispatch_op_tool(world: &mut BddWorld, req: GuiR3Request) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiR3Outcome::OpToolTab(cap) => {
            world.gui_state.inspectors_r3_p45.op_tool_tab = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op tool tab: {other:?}"
        ))),
    }
}

fn when_drive_op_tool_incompat_and_assign(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(world, GuiR3Request::OpToolTabIncompatAndAssign)
}

fn when_drive_op_tool_preset_materialize(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(world, GuiR3Request::OpToolTabPresetMaterialize)
}

fn when_drive_op_tool_coupled_feeds_and_reset(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(world, GuiR3Request::OpToolTabCoupledFeedsAndReset)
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

fn dispatch_op_geometry(world: &mut BddWorld, req: GuiR3Request) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiR3Outcome::OpGeometry(cap) => {
            world.gui_state.inspectors_r3_p45.op_geometry = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op geometry tab: {other:?}"
        ))),
    }
}

fn when_drive_op_geometry_3d_boundaries(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(world, GuiR3Request::OpGeometry3dBoundaries)
}

fn when_drive_op_geometry_rotary_window(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(world, GuiR3Request::OpGeometryRotaryWindow)
}

fn when_drive_op_geometry_pocket_contour_and_picks(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(world, GuiR3Request::OpGeometryPocketContourAndPickModes)
}

fn when_drive_op_geometry_shared_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(world, GuiR3Request::OpGeometrySharedAvoidRegions)
}

fn given_op_passes_25d_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_p25d_suffix", 100, 999);
    let _ = invoke_r3(world, GuiR3Request::PrepareOpPasses25dWorkspace { suffix })?;
    world.gui_state.inspectors_r3_p45.op_passes_25d = None;
    Ok(())
}

fn when_drive_op_passes_25d_strategy(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let strategy: OpPasses25dStrategyParam = args.param("strategy")?;
    match invoke_r3(world, GuiR3Request::OpPasses25dSingleStrategy { strategy })? {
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

fn dispatch_op_3d_hl(world: &mut BddWorld, req: GuiR3Request) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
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

fn when_drive_op_passes_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_3d_hl(world, GuiR3Request::OpPasses3dAndRotary)
}

fn when_drive_op_heights_planes_and_banners(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_3d_hl(world, GuiR3Request::OpHeightsPlanesAndBanners)
}

fn when_drive_op_linking_retract_entry_and_leads(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_3d_hl(world, GuiR3Request::OpLinkingRetractEntryAndLeads)
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for Tool tab incompatible warning + compatible assignment.
pub fn verify_op_tool_incompat_and_assign(cap: &OpToolTabCapture) -> Result<(), StepError> {
    if !cap.empty_tool_banner_rendered
        || !cap.incompatible_tool_warning_rendered
        || !cap.compatible_tool_assigned
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Tool tab incompatibility/assign check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool tab mismatched preset + derived preset materialization.
pub fn verify_op_tool_preset_materialize(cap: &OpToolTabCapture) -> Result<(), StepError> {
    if !cap.mismatched_preset_badge_rendered
        || !cap.switched_to_derived_preset
        || !cap.derived_preset_materialized
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Tool tab preset materialization check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool tab coupled speeds/feeds + RCT banner + Reset.
pub fn verify_op_tool_coupled_feeds_and_reset(cap: &OpToolTabCapture) -> Result<(), StepError> {
    if !cap.rpm_coupled_feed_updated
        || !cap.surface_speed_updated_rpm
        || !cap.chipload_and_feed_edited
        || !cap.coolant_changed_and_reset
        || !cap.rct_banner_rendered
        || !cap.all_overrides_reset
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Tool tab coupled feeds/reset check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_op_tool_tab(cap: &OpToolTabCapture) -> Result<(), StepError> {
    verify_op_tool_incompat_and_assign(cap)?;
    verify_op_tool_preset_materialize(cap)?;
    verify_op_tool_coupled_feeds_and_reset(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Tool tab frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_op_tool_incompat_and_assign(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_tool_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_tool_tab".to_string()))?;
    verify_op_tool_incompat_and_assign(cap)
}

fn then_verify_op_tool_preset_materialize(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_tool_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_tool_tab".to_string()))?;
    verify_op_tool_preset_materialize(cap)
}

fn then_verify_op_tool_coupled_feeds_and_reset(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_tool_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_tool_tab".to_string()))?;
    verify_op_tool_coupled_feeds_and_reset(cap)
}

/// Pure read-only verifier for Geometry tab 3D machining boundaries & tool containment.
pub fn verify_op_geometry_3d_boundaries(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.machining_boundary_modes_cycled < 4
        || cap.tool_containment_modes_cycled < 3
        || !cap.silhouette_fill_holes_toggled
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry 3D boundaries check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Geometry tab rotary axial & angular windows.
pub fn verify_op_geometry_rotary_window(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.rotary_axial_modes_cycled < 4
        || cap.rotary_angular_presets_cycled < 3
        || !cap.rotary_readout_rendered
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry rotary window check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Geometry tab 2D pocket/contour modes & pick/quick-select controls.
pub fn verify_op_geometry_pocket_contour_and_picks(
    cap: &OpGeometryCapture,
) -> Result<(), StepError> {
    if !cap.pocket_area_modes_toggled
        || !cap.contour_stock_clip_toggled
        || cap.pick_targets_and_modes_cycled < 6
        || !cap.auto_expand_and_sketch_quick_add_worked
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry 2D pocket/contour/picks check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Geometry tab shared keep-out region CRUD & detach.
pub fn verify_op_geometry_shared_avoid(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if !cap.shared_avoid_created_linked_edited_detached || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry shared keep-out check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_op_geometry_tab(cap: &OpGeometryCapture) -> Result<(), StepError> {
    verify_op_geometry_3d_boundaries(cap)?;
    verify_op_geometry_rotary_window(cap)?;
    verify_op_geometry_pocket_contour_and_picks(cap)?;
    verify_op_geometry_shared_avoid(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry tab frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_3d_boundaries(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_geometry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_geometry".to_string()))?;
    verify_op_geometry_3d_boundaries(cap)
}

fn then_verify_op_geometry_rotary_window(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_geometry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_geometry".to_string()))?;
    verify_op_geometry_rotary_window(cap)
}

fn then_verify_op_geometry_pocket_contour_and_picks(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_geometry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_geometry".to_string()))?;
    verify_op_geometry_pocket_contour_and_picks(cap)
}

fn then_verify_op_geometry_shared_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_geometry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_geometry".to_string()))?;
    verify_op_geometry_shared_avoid(cap)
}

/// Pure read-only verifier for a single 2.5D/specialty Passes strategy row.
pub fn verify_op_passes_25d_strategy(
    cap: &OpPasses25dCapture,
    strategy: OpPasses25dStrategyParam,
) -> Result<(), StepError> {
    let ok = match strategy {
        OpPasses25dStrategyParam::Facing => cap.facing_controls_updated,
        OpPasses25dStrategyParam::Pocket2d => {
            cap.pocket_modes_and_adaptive_card_updated && cap.rest_and_feed_opt_cards_toggled
        }
        OpPasses25dStrategyParam::Contour2d => {
            cap.contour_passes_and_holding_tabs_updated && cap.manual_tab_footer_and_removal_worked
        }
        OpPasses25dStrategyParam::DrillBore => cap.drill_modes_and_cycles_updated,
        OpPasses25dStrategyParam::ThreadMill => cap.thread_mill_standard_and_spec_updated,
        OpPasses25dStrategyParam::ChamferTrace => cap.chamfer_modes_updated,
        OpPasses25dStrategyParam::VCarve => cap.vcarve_depth_and_clearing_tool_updated,
        OpPasses25dStrategyParam::SlotUndercut | OpPasses25dStrategyParam::Dovetail => {
            cap.slot_undercut_and_dovetail_updated
        }
    };
    if !ok || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 2.5D Passes verification failed for {strategy:?}: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_op_passes_25d(cap: &OpPasses25dCapture) -> Result<(), StepError> {
    for strat in [
        OpPasses25dStrategyParam::Facing,
        OpPasses25dStrategyParam::Pocket2d,
        OpPasses25dStrategyParam::Contour2d,
        OpPasses25dStrategyParam::DrillBore,
        OpPasses25dStrategyParam::ThreadMill,
        OpPasses25dStrategyParam::ChamferTrace,
        OpPasses25dStrategyParam::VCarve,
        OpPasses25dStrategyParam::SlotUndercut,
        OpPasses25dStrategyParam::Dovetail,
    ] {
        verify_op_passes_25d_strategy(cap, strat)?;
    }
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 2.5D Passes frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_op_passes_25d_strategy(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let strategy: OpPasses25dStrategyParam = args.param("strategy")?;
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_25d".to_string()))?;
    verify_op_passes_25d_strategy(cap, strategy)
}

/// Pure read-only verifier for 3D surfacing, Deburr3D, Undercut3D, and 4th-axis rotary passes.
pub fn verify_op_passes_3d_and_rotary(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if cap.surface_3d_strategies_updated < 5
        || !cap.deburr3d_and_undercut3d_updated
        || !cap.rotary_strategies_and_indexed_card_updated
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 3D/Rotary Passes verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Heights tab Z-planes, Bottom Ref, and contextual banners.
pub fn verify_op_heights_planes_and_banners(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if !cap.heights_refs_and_z_planes_toggled
        || !cap.heights_contextual_and_error_banners_rendered
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Heights verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Linking tab retract policy, entry modes, and independent lead-out.
pub fn verify_op_linking_retract_entry_and_leads(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if cap.linking_retract_and_entry_modes_cycled < 4
        || !cap.linking_lead_in_and_independent_lead_out_toggled
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Linking verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_op_passes_3d_heights_linking(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    verify_op_passes_3d_and_rotary(cap)?;
    verify_op_heights_planes_and_banners(cap)?;
    verify_op_linking_retract_entry_and_leads(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 3D/Heights/Linking frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_op_passes_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_passes_3d_heights_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_3d_heights_linking".to_string()))?;
    verify_op_passes_3d_and_rotary(cap)
}

fn then_verify_op_heights_planes_and_banners(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_passes_3d_heights_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_3d_heights_linking".to_string()))?;
    verify_op_heights_planes_and_banners(cap)
}

fn then_verify_op_linking_retract_entry_and_leads(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .op_passes_3d_heights_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_3d_heights_linking".to_string()))?;
    verify_op_linking_retract_entry_and_leads(cap)
}
