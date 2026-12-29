//! Step bindings and pure read-only verifiers for
//! `behavior/gui/operation_inspector_tabs_and_passes.feature`.

use super::invoke_r3;
use crate::{
    driver::{
        GuiInspectorCoverageOutcome, GuiInspectorCoverageRequest, OpGeometryCapture,
        OpPasses3dHeightsLinkingCapture, OpPasses25dCapture, OpToolTabCapture,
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
    reg.given(
        "a compatible cutter has been assigned in the Operation Inspector Tool tab",
        when_drive_op_tool_assign_compatible,
    );
    reg.given(
        "a mismatched material preset is selected in the Operation Inspector Tool tab",
        when_drive_op_tool_select_mismatched_preset,
    );
    reg.given(
        "the Operation Inspector Tool tab is using Auto derived speeds",
        given_op_tool_using_derived_preset,
    );
    reg.given(
        "coupled cutting speeds, feeds, and coolant overrides have been edited in the Tool tab",
        when_drive_op_tool_edit_coupled_feeds,
    );
    reg.when(
        "I inspect the Operation Inspector Tool tab for an unassigned operation",
        when_drive_op_tool_inspect_empty,
    );
    reg.when(
        "I select an incompatible cutter in the Operation Inspector Tool tab",
        when_drive_op_tool_select_incompatible,
    );
    reg.when(
        "I assign a compatible cutter in the Operation Inspector Tool tab",
        when_drive_op_tool_assign_compatible,
    );
    reg.when(
        "I select a mismatched material preset in the Operation Inspector Tool tab",
        when_drive_op_tool_select_mismatched_preset,
    );
    reg.when(
        "I switch to Use Derived in the Operation Inspector Tool tab",
        when_drive_op_tool_use_derived_preset,
    );
    reg.when(
        "I click Save Preset in the Operation Inspector Tool tab",
        when_drive_op_tool_save_derived_preset,
    );
    reg.when(
        "I edit coupled cutting speeds, feeds, and coolant overrides in the Tool tab",
        when_drive_op_tool_edit_coupled_feeds,
    );
    reg.when(
        "I click Reset in the Operation Inspector Tool tab",
        when_drive_op_tool_reset_overrides,
    );
    reg.then(
        "the Operation Inspector Tool tab displays the empty-tool guidance banner",
        then_verify_op_tool_empty_banner,
    );
    reg.then(
        "the Operation Inspector Tool tab displays an incompatibility warning",
        then_verify_op_tool_incompat_warning,
    );
    reg.then(
        "the active operation binds the compatible cutter",
        then_verify_op_tool_compatible_assigned,
    );
    reg.then(
        "the Operation Inspector Tool tab displays the Mismatch badge",
        then_verify_op_tool_mismatch_badge,
    );
    reg.then(
        "the Operation Inspector Tool tab displays Auto derived speeds",
        then_verify_op_tool_auto_derived,
    );
    reg.then(
        "the active cutter gains a new saved material preset",
        then_verify_op_tool_saved_preset,
    );
    reg.then(
        "coupled speed and feed overrides are active on the operation",
        then_verify_op_tool_coupled_overrides_active,
    );
    reg.then(
        "the Operation Inspector Tool tab displays the RCT banner",
        then_verify_op_tool_rct_banner,
    );
    reg.then(
        "the active operation coolant override is Mist",
        then_verify_op_tool_coolant_mist,
    );
    reg.then(
        "every operation speed, feed, and coolant override is inherited",
        then_verify_op_tool_overrides_inherited,
    );

    // ── Geometry, Cutting Area & Keep-Out Regions ────────────────────────────────────────────────
    reg.given(
        "the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions",
        given_op_geometry_boundaries_workspace,
    );
    reg.given(
        "sketch selections have been quick-added to the 2D pocket operation in the Geometry tab",
        when_drive_op_geometry_pocket_contour_and_quick_add,
    );
    reg.given(
        "a shared keep-out region has been created and linked in the Geometry tab",
        when_drive_op_geometry_create_shared_avoid,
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
        "I configure 2D pocket/contour cutting areas and quick-add sketch selections in the Geometry tab",
        when_drive_op_geometry_pocket_contour_and_quick_add,
    );
    reg.when(
        "I click Clear All in the Operation Inspector Geometry tab",
        when_drive_op_geometry_clear_selections,
    );
    reg.when(
        "I create a shared keep-out region in the Operation Inspector Geometry tab",
        when_drive_op_geometry_create_shared_avoid,
    );
    reg.when(
        "I enable Avoid All Setup Fixtures in the Operation Inspector Geometry tab",
        when_drive_op_geometry_enable_avoid_all_fixtures,
    );
    reg.when(
        "I detach the linked shared keep-out region to local in the Geometry tab",
        when_drive_op_geometry_detach_shared_avoid,
    );
    reg.then(
        "all 4 3D machining boundary sources update",
        then_verify_op_geometry_boundary_sources,
    );
    reg.then(
        "all 3 tool containment modes update",
        then_verify_op_geometry_tool_containment,
    );
    reg.then(
        "silhouette fill-through-holes toggles",
        then_verify_op_geometry_silhouette_fill,
    );
    reg.then(
        "the Geometry tab renders the live Effective U readout",
        then_verify_op_geometry_rotary_readout,
    );
    reg.then(
        "all 4 rotary axial sources apply",
        then_verify_op_geometry_rotary_axial,
    );
    reg.then(
        "all 3 rotary angular presets apply",
        then_verify_op_geometry_rotary_angular,
    );
    reg.then(
        "pocket boundary mode and 6 pick modes update",
        then_verify_op_geometry_pocket_and_picks,
    );
    reg.then(
        "the 2D pocket operation contains the quick-added sketch selections",
        then_verify_op_geometry_selections_non_empty,
    );
    reg.then(
        "contour stock clipping toggles",
        then_verify_op_geometry_contour_clip_toggled,
    );
    reg.then(
        "the 2D pocket operation selection list is empty",
        then_verify_op_geometry_selections_cleared,
    );
    reg.then(
        "the project shared keep-out region count increases by 1",
        then_verify_op_geometry_shared_avoid_created,
    );
    reg.then(
        "Avoid All Setup Fixtures is enabled on the active operation",
        then_verify_op_geometry_avoid_all_fixtures,
    );
    reg.then(
        "the active operation has a local keep-out region with no shared keep-out link",
        then_verify_op_geometry_detached_to_local,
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
        "I edit 3D surfacing, undercut/deburr, and 4th-axis rotary pass options in the Passes tab",
        when_drive_op_passes_3d_and_rotary,
    );
    reg.when(
        "I toggle Show Z-Planes with Bottom Ref edits across rotary and V-carve operations in the Heights tab",
        when_drive_op_heights_planes_and_banners,
    );
    reg.when(
        "I cycle retract policy, all 4 entry modes, and disable Mirror Lead-In in the Operation Inspector Linking tab",
        when_drive_op_linking_retract_entry_and_leads,
    );
    reg.then(
        "all 5 3D surfacing pass modes update in the Operation Inspector",
        then_verify_op_passes_3d_surfacing,
    );
    reg.then(
        "3D deburring and undercut cards update in the Operation Inspector",
        then_verify_op_passes_deburr_undercut,
    );
    reg.then(
        "4th-axis rotary pass modes update in the Operation Inspector",
        then_verify_op_passes_rotary,
    );
    reg.then(
        "Show Z-Planes and Bottom Ref toggle in the Heights tab",
        then_verify_op_heights_planes_toggled,
    );
    reg.then(
        "rotary Outer Radius and V-carve Flat Depth notices render in the Heights tab",
        then_verify_op_heights_banners_rendered,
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
        GuiInspectorCoverageRequest::PrepareOpToolLibraryWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.op_tool_tab = None;
    Ok(())
}

fn dispatch_op_tool(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::OpToolTab(cap) => {
            world.gui_state.inspector_coverage.op_tool_tab = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op tool tab: {other:?}"
        ))),
    }
}

fn when_drive_op_tool_inspect_empty(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(world, GuiInspectorCoverageRequest::OpToolTabInspectEmpty)
}

fn when_drive_op_tool_select_incompatible(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(
        world,
        GuiInspectorCoverageRequest::OpToolTabSelectIncompatible,
    )
}

fn when_drive_op_tool_assign_compatible(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(
        world,
        GuiInspectorCoverageRequest::OpToolTabAssignCompatible,
    )
}

fn when_drive_op_tool_select_mismatched_preset(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(
        world,
        GuiInspectorCoverageRequest::OpToolTabSelectMismatchedPreset,
    )
}

fn when_drive_op_tool_use_derived_preset(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(
        world,
        GuiInspectorCoverageRequest::OpToolTabUseDerivedPreset,
    )
}

fn given_op_tool_using_derived_preset(world: &mut BddWorld) -> Result<(), StepError> {
    when_drive_op_tool_select_mismatched_preset(world)?;
    when_drive_op_tool_use_derived_preset(world)
}

fn when_drive_op_tool_save_derived_preset(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(
        world,
        GuiInspectorCoverageRequest::OpToolTabSaveDerivedPreset,
    )
}

fn when_drive_op_tool_edit_coupled_feeds(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(
        world,
        GuiInspectorCoverageRequest::OpToolTabEditCoupledFeeds,
    )
}

fn when_drive_op_tool_reset_overrides(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_tool(world, GuiInspectorCoverageRequest::OpToolTabResetOverrides)
}

fn given_op_geometry_boundaries_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_geom_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareOpGeometryBoundariesWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.op_geometry = None;
    Ok(())
}

fn dispatch_op_geometry(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::OpGeometry(cap) => {
            world.gui_state.inspector_coverage.op_geometry = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op geometry tab: {other:?}"
        ))),
    }
}

fn when_drive_op_geometry_3d_boundaries(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(world, GuiInspectorCoverageRequest::OpGeometry3dBoundaries)
}

fn when_drive_op_geometry_rotary_window(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(world, GuiInspectorCoverageRequest::OpGeometryRotaryWindow)
}

fn when_drive_op_geometry_pocket_contour_and_quick_add(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    dispatch_op_geometry(
        world,
        GuiInspectorCoverageRequest::OpGeometryPocketContourAndQuickAdd,
    )
}

fn when_drive_op_geometry_clear_selections(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(
        world,
        GuiInspectorCoverageRequest::OpGeometryClearSelections,
    )
}

fn when_drive_op_geometry_create_shared_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(
        world,
        GuiInspectorCoverageRequest::OpGeometryCreateSharedAvoid,
    )
}

fn when_drive_op_geometry_enable_avoid_all_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(
        world,
        GuiInspectorCoverageRequest::OpGeometryEnableAvoidAllFixtures,
    )
}

fn when_drive_op_geometry_detach_shared_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_geometry(
        world,
        GuiInspectorCoverageRequest::OpGeometryDetachSharedAvoid,
    )
}

fn given_op_passes_25d_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_op_p25d_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareOpPasses25dWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.op_passes_25d = None;
    Ok(())
}

fn when_drive_op_passes_25d_strategy(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let strategy: OpPasses25dStrategyParam = args.param("strategy")?;
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::OpPasses25dSingleStrategy { strategy },
    )? {
        GuiInspectorCoverageOutcome::OpPasses25d(cap) => {
            world.gui_state.inspector_coverage.op_passes_25d = Some(cap);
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
        GuiInspectorCoverageRequest::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix },
    )?;
    world
        .gui_state
        .inspector_coverage
        .op_passes_3d_heights_linking = None;
    Ok(())
}

fn dispatch_op_3d_hl(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::OpPasses3dHeightsLinking(cap) => {
            world
                .gui_state
                .inspector_coverage
                .op_passes_3d_heights_linking = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for op 3D/heights/linking: {other:?}"
        ))),
    }
}

fn when_drive_op_passes_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_3d_hl(world, GuiInspectorCoverageRequest::OpPasses3dAndRotary)
}

fn when_drive_op_heights_planes_and_banners(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_3d_hl(
        world,
        GuiInspectorCoverageRequest::OpHeightsPlanesAndBanners,
    )
}

fn when_drive_op_linking_retract_entry_and_leads(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_op_3d_hl(
        world,
        GuiInspectorCoverageRequest::OpLinkingRetractEntryAndLeads,
    )
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for Tool tab incompatible warning + compatible assignment (unit tests).
#[cfg(test)]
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

/// Pure read-only verifier for Tool tab mismatched preset + derived preset materialization (unit tests).
#[cfg(test)]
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

/// Pure read-only verifier for Tool tab coupled speeds/feeds + RCT banner + Reset (unit tests).
#[cfg(test)]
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

fn require_op_tool_cap(world: &BddWorld) -> Result<&OpToolTabCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .op_tool_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_tool_tab".to_string()))
}

fn then_verify_op_tool_empty_banner(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.empty_tool_banner_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "empty-tool guidance banner did not render: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_incompat_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.incompatible_tool_warning_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "incompatibility warning did not render: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_compatible_assigned(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.compatible_tool_assigned || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "compatible cutter was not bound to active operation: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_mismatch_badge(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.mismatched_preset_badge_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Mismatch badge did not render: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_auto_derived(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.switched_to_derived_preset || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Auto derived speeds did not activate: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_saved_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.derived_preset_materialized || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "saving derived preset did not add a preset to cutter: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_coupled_overrides_active(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.rpm_coupled_feed_updated
        || !cap.surface_speed_updated_rpm
        || !cap.chipload_and_feed_edited
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "coupled speed/feed overrides did not update: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_rct_banner(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.rct_banner_rendered {
        return Err(StepError::Assertion(format!(
            "RCT banner did not render: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_coolant_mist(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.coolant_override_is_mist {
        return Err(StepError::Assertion(format!(
            "coolant override did not become Mist: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_tool_overrides_inherited(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_tool_cap(world)?;
    if !cap.all_overrides_reset || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "clicking Reset did not restore every override to inherited: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for all 4 3D machining boundary sources.
pub fn verify_op_geometry_boundary_sources(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.machining_boundary_modes_cycled < 4 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry 3D boundary sources failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for all 3 tool containment modes.
pub fn verify_op_geometry_tool_containment(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.tool_containment_modes_cycled < 3 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry tool containment modes failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for silhouette fill-through-holes toggle.
pub fn verify_op_geometry_silhouette_fill(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if !cap.silhouette_fill_holes_toggled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry silhouette fill-through-holes failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Geometry tab 3D machining boundaries & tool containment.
#[cfg(test)]
pub fn verify_op_geometry_3d_boundaries(cap: &OpGeometryCapture) -> Result<(), StepError> {
    verify_op_geometry_boundary_sources(cap)?;
    verify_op_geometry_tool_containment(cap)?;
    verify_op_geometry_silhouette_fill(cap)
}

/// Pure read-only verifier for Geometry tab live Effective U readout.
pub fn verify_op_geometry_rotary_readout(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if !cap.rotary_readout_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry live Effective U readout missing: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for all 4 rotary axial sources.
pub fn verify_op_geometry_rotary_axial(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.rotary_axial_modes_cycled < 4 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry rotary axial sources failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for all 3 rotary angular presets.
pub fn verify_op_geometry_rotary_angular(cap: &OpGeometryCapture) -> Result<(), StepError> {
    if cap.rotary_angular_presets_cycled < 3 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Geometry rotary angular presets failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Geometry tab rotary axial & angular windows.
#[cfg(test)]
pub fn verify_op_geometry_rotary_window(cap: &OpGeometryCapture) -> Result<(), StepError> {
    verify_op_geometry_rotary_readout(cap)?;
    verify_op_geometry_rotary_axial(cap)?;
    verify_op_geometry_rotary_angular(cap)
}

/// Pure read-only verifier for Geometry tab 2D pocket/contour modes & pick/quick-select controls (unit tests).
#[cfg(test)]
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

/// Pure read-only verifier for Geometry tab shared keep-out region CRUD & detach (unit tests).
#[cfg(test)]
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

fn require_op_geometry_cap(world: &BddWorld) -> Result<&OpGeometryCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .op_geometry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_geometry".to_string()))
}

fn then_verify_op_geometry_boundary_sources(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_geometry_boundary_sources(require_op_geometry_cap(world)?)
}

fn then_verify_op_geometry_tool_containment(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_geometry_tool_containment(require_op_geometry_cap(world)?)
}

fn then_verify_op_geometry_silhouette_fill(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_geometry_silhouette_fill(require_op_geometry_cap(world)?)
}

fn then_verify_op_geometry_rotary_readout(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_geometry_rotary_readout(require_op_geometry_cap(world)?)
}

fn then_verify_op_geometry_rotary_axial(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_geometry_rotary_axial(require_op_geometry_cap(world)?)
}

fn then_verify_op_geometry_rotary_angular(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_geometry_rotary_angular(require_op_geometry_cap(world)?)
}

fn then_verify_op_geometry_pocket_and_picks(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.pocket_area_modes_toggled
        || cap.pick_targets_and_modes_cycled < 6
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "2D pocket boundary mode / pick modes did not update: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_selections_non_empty(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.selections_non_empty {
        return Err(StepError::Assertion(format!(
            "2D pocket operation did not store quick-added sketch selections: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_contour_clip_toggled(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.contour_stock_clip_toggled {
        return Err(StepError::Assertion(format!(
            "contour stock clipping did not toggle: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_selections_cleared(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.selections_cleared || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Clear All did not empty 2D pocket operation selections: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_shared_avoid_created(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.shared_avoid_created || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "creating shared keep-out region did not increment count: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_avoid_all_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.avoid_all_fixtures_enabled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Avoid All Setup Fixtures did not enable on active operation: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_op_geometry_detached_to_local(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_op_geometry_cap(world)?;
    if !cap.detached_to_local_keepout || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "detaching linked shared keep-out region to local failed: {cap:?}"
        )));
    }
    Ok(())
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
        .inspector_coverage
        .op_passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_25d".to_string()))?;
    verify_op_passes_25d_strategy(cap, strategy)
}

/// Pure read-only verifier for all 5 3D surfacing pass modes.
pub fn verify_op_passes_3d_surfacing(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if cap.surface_3d_strategies_updated < 5 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 3D surfacing passes failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for 3D deburring and undercut cards.
pub fn verify_op_passes_deburr_undercut(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if !cap.deburr3d_and_undercut3d_updated || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 3D deburr/undercut cards failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for 4th-axis rotary pass modes.
pub fn verify_op_passes_rotary(cap: &OpPasses3dHeightsLinkingCapture) -> Result<(), StepError> {
    if !cap.rotary_strategies_and_indexed_card_updated || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector 4th-axis rotary passes failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for 3D surfacing, Deburr3D, Undercut3D, and 4th-axis rotary passes.
#[cfg(test)]
pub fn verify_op_passes_3d_and_rotary(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    verify_op_passes_3d_surfacing(cap)?;
    verify_op_passes_deburr_undercut(cap)?;
    verify_op_passes_rotary(cap)
}

/// Pure read-only verifier for Heights tab Show Z-Planes and Bottom Ref toggle.
pub fn verify_op_heights_planes_toggled(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if !cap.heights_refs_and_z_planes_toggled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Heights Z-Planes/Bottom Ref failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Heights tab rotary Outer Radius and V-carve Flat Depth notices.
pub fn verify_op_heights_banners_rendered(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    if !cap.heights_contextual_and_error_banners_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Operation Inspector Heights contextual notices failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Heights tab Z-planes, Bottom Ref, and contextual banners.
#[cfg(test)]
pub fn verify_op_heights_planes_and_banners(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    verify_op_heights_planes_toggled(cap)?;
    verify_op_heights_banners_rendered(cap)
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

fn require_op_passes_3d_cap(
    world: &BddWorld,
) -> Result<&OpPasses3dHeightsLinkingCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .op_passes_3d_heights_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_3d_heights_linking".to_string()))
}

fn then_verify_op_passes_3d_surfacing(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_passes_3d_surfacing(require_op_passes_3d_cap(world)?)
}

fn then_verify_op_passes_deburr_undercut(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_passes_deburr_undercut(require_op_passes_3d_cap(world)?)
}

fn then_verify_op_passes_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_passes_rotary(require_op_passes_3d_cap(world)?)
}

fn then_verify_op_heights_planes_toggled(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_heights_planes_toggled(require_op_passes_3d_cap(world)?)
}

fn then_verify_op_heights_banners_rendered(world: &mut BddWorld) -> Result<(), StepError> {
    verify_op_heights_banners_rendered(require_op_passes_3d_cap(world)?)
}

fn then_verify_op_linking_retract_entry_and_leads(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspector_coverage
        .op_passes_3d_heights_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_passes_3d_heights_linking".to_string()))?;
    verify_op_linking_retract_entry_and_leads(cap)
}
