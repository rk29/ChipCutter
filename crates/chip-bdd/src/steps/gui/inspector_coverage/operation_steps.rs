//! Step bindings and pure read-only verifiers for
//! `behavior/gui/operation_inspector_tabs_and_passes.feature`.

use super::dispatch_r3;
#[cfg(test)]
use crate::driver::OpToolTabCapture;
use crate::{
    driver::{
        GuiInspectorCoverageRequest as Req, OpGeometryCapture, OpPasses3dHeightsLinkingCapture,
        OpPasses25dCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{OpGeometryTabAction, OpPasses25dStrategyParam, OpToolTabAction},
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Tool Tab ─────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains an operation with compatible and incompatible cutters available in the tool library",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_op_tool_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareOpToolLibraryWorkspace { suffix })?;
            w.gui_state.inspector_coverage.op_tool_tab = None;
            Ok(())
        },
    );
    reg.given(
        "a compatible cutter has been assigned in the Operation Inspector Tool tab",
        |w| dispatch_r3(w, Req::OpToolTabAssignCompatible),
    );
    reg.given(
        "a mismatched material preset is selected in the Operation Inspector Tool tab",
        |w| dispatch_r3(w, Req::OpToolTabSelectMismatchedPreset),
    );
    reg.given(
        "the Operation Inspector Tool tab is using Auto derived speeds",
        |w| {
            dispatch_r3(w, Req::OpToolTabSelectMismatchedPreset)?;
            dispatch_r3(w, Req::OpToolTabUseDerivedPreset)
        },
    );
    reg.given(
        "coupled cutting speeds, feeds, and coolant overrides have been edited in the Tool tab",
        |w| dispatch_r3(w, Req::OpToolTabEditCoupledFeeds),
    );
    reg.when_param(
        "I perform Tool tab action {action:OpToolTabAction} in the Operation Inspector",
        |w, action: OpToolTabAction| {
            dispatch_r3(
                w,
                match action {
                    OpToolTabAction::InspectEmpty => Req::OpToolTabInspectEmpty,
                    OpToolTabAction::SelectIncompatible => Req::OpToolTabSelectIncompatible,
                    OpToolTabAction::AssignCompatible => Req::OpToolTabAssignCompatible,
                    OpToolTabAction::SelectMismatchedPreset => Req::OpToolTabSelectMismatchedPreset,
                    OpToolTabAction::UseDerivedPreset => Req::OpToolTabUseDerivedPreset,
                    OpToolTabAction::SaveDerivedPreset => Req::OpToolTabSaveDerivedPreset,
                    OpToolTabAction::EditCoupledFeeds => Req::OpToolTabEditCoupledFeeds,
                    OpToolTabAction::ResetOverrides => Req::OpToolTabResetOverrides,
                },
            )
        },
    );
    reg.then_param(
        "the Operation Inspector confirms Tool tab action {action:OpToolTabAction}",
        |w, action: OpToolTabAction| {
            let c = require_state!(w.gui_state.inspector_coverage.op_tool_tab.as_ref());
            let ok = match action {
                OpToolTabAction::InspectEmpty => {
                    c.empty_tool_banner_rendered && c.frames_audited >= 2
                }
                OpToolTabAction::SelectIncompatible => {
                    c.incompatible_tool_warning_rendered && c.frames_audited >= 2
                }
                OpToolTabAction::AssignCompatible => {
                    c.compatible_tool_assigned && c.frames_audited >= 2
                }
                OpToolTabAction::SelectMismatchedPreset => {
                    c.mismatched_preset_badge_rendered && c.frames_audited >= 2
                }
                OpToolTabAction::UseDerivedPreset => {
                    c.switched_to_derived_preset && c.frames_audited >= 2
                }
                OpToolTabAction::SaveDerivedPreset => {
                    c.derived_preset_materialized && c.frames_audited >= 2
                }
                OpToolTabAction::EditCoupledFeeds => {
                    c.rpm_coupled_feed_updated
                        && c.surface_speed_updated_rpm
                        && c.chipload_and_feed_edited
                        && c.rct_banner_rendered
                        && c.coolant_override_is_mist
                        && c.frames_audited >= 2
                }
                OpToolTabAction::ResetOverrides => c.all_overrides_reset && c.frames_audited >= 2,
            };
            ensure_step!(ok, "Tool tab action '{}' failed: {c:?}", action.as_str());
            Ok(())
        },
    );

    // ── Geometry, Cutting Area & Keep-Out Regions ────────────────────────────────────────────────
    reg.given(
        "the workspace contains 2D, 3D, and 4th-axis rotary operations with a 3D model, 2D sketches, and shared keep-out regions",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_op_geom_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareOpGeometryBoundariesWorkspace { suffix })?;
            w.gui_state.inspector_coverage.op_geometry = None;
            Ok(())
        },
    );
    reg.given(
        "sketch selections have been quick-added to the 2D pocket operation in the Geometry tab",
        |w| dispatch_r3(w, Req::OpGeometryPocketContourAndQuickAdd),
    );
    reg.given(
        "a shared keep-out region has been created and linked in the Geometry tab",
        |w| dispatch_r3(w, Req::OpGeometryCreateSharedAvoid),
    );
    reg.when_param(
        "I perform Geometry tab action {action:OpGeometryTabAction} in the Operation Inspector",
        |w, action: OpGeometryTabAction| {
            dispatch_r3(
                w,
                match action {
                    OpGeometryTabAction::Cycle3dBoundaries => Req::OpGeometry3dBoundaries,
                    OpGeometryTabAction::CycleRotaryWindow => Req::OpGeometryRotaryWindow,
                    OpGeometryTabAction::Configure2dQuickAdd => {
                        Req::OpGeometryPocketContourAndQuickAdd
                    }
                    OpGeometryTabAction::ClearSelections => Req::OpGeometryClearSelections,
                    OpGeometryTabAction::CreateSharedKeepout => Req::OpGeometryCreateSharedAvoid,
                    OpGeometryTabAction::EnableAvoidAllFixtures => {
                        Req::OpGeometryEnableAvoidAllFixtures
                    }
                    OpGeometryTabAction::DetachSharedKeepout => Req::OpGeometryDetachSharedAvoid,
                },
            )
        },
    );
    reg.then_param(
        "the Operation Inspector confirms Geometry tab action {action:OpGeometryTabAction}",
        |w, action: OpGeometryTabAction| {
            let c = require_state!(w.gui_state.inspector_coverage.op_geometry.as_ref());
            match action {
                OpGeometryTabAction::Cycle3dBoundaries => {
                    verify_op_geometry_boundary_sources(c)?;
                    verify_op_geometry_tool_containment(c)?;
                    verify_op_geometry_silhouette_fill(c)
                }
                OpGeometryTabAction::CycleRotaryWindow => {
                    verify_op_geometry_rotary_readout(c)?;
                    verify_op_geometry_rotary_axial(c)?;
                    verify_op_geometry_rotary_angular(c)
                }
                OpGeometryTabAction::Configure2dQuickAdd => {
                    ensure_step!(
                        c.pocket_area_modes_toggled
                            && c.pick_targets_and_modes_cycled >= 6
                            && c.selections_non_empty
                            && c.contour_stock_clip_toggled
                            && c.frames_audited >= 2,
                        "2D pocket/contour quick-add failed: {c:?}"
                    );
                    Ok(())
                }
                OpGeometryTabAction::ClearSelections => {
                    ensure_step!(
                        c.selections_cleared && c.frames_audited >= 2,
                        "Clear All failed: {c:?}"
                    );
                    Ok(())
                }
                OpGeometryTabAction::CreateSharedKeepout => {
                    ensure_step!(
                        c.shared_avoid_created && c.frames_audited >= 2,
                        "shared keep-out not created: {c:?}"
                    );
                    Ok(())
                }
                OpGeometryTabAction::EnableAvoidAllFixtures => {
                    ensure_step!(
                        c.avoid_all_fixtures_enabled && c.frames_audited >= 2,
                        "Avoid All Setup Fixtures not enabled: {c:?}"
                    );
                    Ok(())
                }
                OpGeometryTabAction::DetachSharedKeepout => {
                    ensure_step!(
                        c.detached_to_local_keepout && c.frames_audited >= 2,
                        "detach to local keep-out failed: {c:?}"
                    );
                    Ok(())
                }
            }
        },
    );

    // ── 2.5D & Specialty Passes (9-row Scenario Outline) ─────────────────────────────────────────
    reg.given(
        "the workspace contains 2.5D milling, drilling, threading, chamfer, engraving, and undercut operations",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_op_p25d_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareOpPasses25dWorkspace { suffix })?;
            w.gui_state.inspector_coverage.op_passes_25d = None;
            Ok(())
        },
    );
    reg.when_template(
        "I edit {strategy:OpPasses25dStrategyParam} pass parameters in the Operation Inspector Passes tab",
        |w: &mut BddWorld, args: &StepArgs| {
            let strategy: OpPasses25dStrategyParam = args.param("strategy")?;
            dispatch_r3(w, Req::OpPasses25dSingleStrategy { strategy })
        },
    );
    reg.then_template(
        "the Operation Inspector Passes tab updates the {strategy:OpPasses25dStrategyParam} strategy parameters with 0 exotic glyphs",
        |w: &mut BddWorld, args: &StepArgs| {
            let strategy: OpPasses25dStrategyParam = args.param("strategy")?;
            let cap = require_state!(w.gui_state.inspector_coverage.op_passes_25d.as_ref());
            verify_op_passes_25d_strategy(cap, strategy)
        },
    );

    // ── 3D Surfacing, Deburr3D, Rotary Passes, Heights & Linking ─────────────────────────────────
    reg.given(
        "the workspace contains 3D surfacing, 3D deburring, 3D undercut, and 4th-axis rotary operations",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_op_p3d_suffix", 100, 999);
            dispatch_r3(
                w,
                Req::PrepareOpPasses3dRotaryHeightsLinkingWorkspace { suffix },
            )?;
            w.gui_state.inspector_coverage.op_passes_3d_heights_linking = None;
            Ok(())
        },
    );
    reg.when(
        "I edit 3D surfacing, undercut/deburr, and 4th-axis rotary pass options in the Passes tab",
        |w| dispatch_r3(w, Req::OpPasses3dAndRotary),
    );
    reg.when(
        "I toggle Show Z-Planes with Bottom Ref edits across rotary and V-carve operations in the Heights tab",
        |w| dispatch_r3(w, Req::OpHeightsPlanesAndBanners),
    );
    reg.when(
        "I cycle retract policy, all 4 entry modes, and disable Mirror Lead-In in the Operation Inspector Linking tab",
        |w| dispatch_r3(w, Req::OpLinkingRetractEntryAndLeads),
    );
    reg.then(
        "all 5 3D surfacing pass modes update in the Operation Inspector",
        then_slot!(gui_state.inspector_coverage.op_passes_3d_heights_linking => verify_op_passes_3d_surfacing),
    );
    reg.then(
        "3D deburring and undercut cards update in the Operation Inspector",
        then_slot!(gui_state.inspector_coverage.op_passes_3d_heights_linking => verify_op_passes_deburr_undercut),
    );
    reg.then(
        "4th-axis rotary pass modes update in the Operation Inspector",
        then_slot!(gui_state.inspector_coverage.op_passes_3d_heights_linking => verify_op_passes_rotary),
    );
    reg.then(
        "Show Z-Planes and Bottom Ref toggle in the Heights tab",
        then_slot!(gui_state.inspector_coverage.op_passes_3d_heights_linking => verify_op_heights_planes_toggled),
    );
    reg.then(
        "rotary Outer Radius and V-carve Flat Depth notices render in the Heights tab",
        then_slot!(gui_state.inspector_coverage.op_passes_3d_heights_linking => verify_op_heights_banners_rendered),
    );
    reg.then(
        "all 4 entry modes apply including Pre-Drill X and disabling Mirror Lead-In reveals Tangent Lead-Out",
        then_slot!(gui_state.inspector_coverage.op_passes_3d_heights_linking => verify_op_linking_retract_entry_and_leads),
    );
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

define_capture_verifiers! {
    #[cfg(test)]
    pub fn verify_op_tool_incompat_and_assign(cap: &OpToolTabCapture) =>
        cap.empty_tool_banner_rendered
            && cap.incompatible_tool_warning_rendered
            && cap.compatible_tool_assigned
            && cap.frames_audited >= 2,
        "Operation Inspector Tool tab incompatibility/assign check failed: {cap:?}";
    #[cfg(test)]
    pub fn verify_op_tool_preset_materialize(cap: &OpToolTabCapture) =>
        cap.mismatched_preset_badge_rendered
            && cap.switched_to_derived_preset
            && cap.derived_preset_materialized
            && cap.frames_audited >= 2,
        "Operation Inspector Tool tab preset materialization check failed: {cap:?}";
    #[cfg(test)]
    pub fn verify_op_tool_coupled_feeds_and_reset(cap: &OpToolTabCapture) =>
        cap.rpm_coupled_feed_updated
            && cap.surface_speed_updated_rpm
            && cap.chipload_and_feed_edited
            && cap.coolant_changed_and_reset
            && cap.rct_banner_rendered
            && cap.all_overrides_reset
            && cap.frames_audited >= 2,
        "Operation Inspector Tool tab coupled feeds/reset check failed: {cap:?}";

    pub fn verify_op_geometry_boundary_sources(cap: &OpGeometryCapture) =>
        cap.machining_boundary_modes_cycled >= 4 && cap.frames_audited >= 2,
        "Operation Inspector Geometry 3D boundary sources failed: {cap:?}";
    pub fn verify_op_geometry_tool_containment(cap: &OpGeometryCapture) =>
        cap.tool_containment_modes_cycled >= 3 && cap.frames_audited >= 2,
        "Operation Inspector Geometry tool containment modes failed: {cap:?}";
    pub fn verify_op_geometry_silhouette_fill(cap: &OpGeometryCapture) =>
        cap.silhouette_fill_holes_toggled && cap.frames_audited >= 2,
        "Operation Inspector Geometry silhouette fill-through-holes failed: {cap:?}";
    pub fn verify_op_geometry_rotary_readout(cap: &OpGeometryCapture) =>
        cap.rotary_readout_rendered && cap.frames_audited >= 2,
        "Operation Inspector Geometry live Effective U readout missing: {cap:?}";
    pub fn verify_op_geometry_rotary_axial(cap: &OpGeometryCapture) =>
        cap.rotary_axial_modes_cycled >= 4 && cap.frames_audited >= 2,
        "Operation Inspector Geometry rotary axial sources failed: {cap:?}";
    pub fn verify_op_geometry_rotary_angular(cap: &OpGeometryCapture) =>
        cap.rotary_angular_presets_cycled >= 3 && cap.frames_audited >= 2,
        "Operation Inspector Geometry rotary angular presets failed: {cap:?}";
    #[cfg(test)]
    pub fn verify_op_geometry_pocket_contour_and_picks(cap: &OpGeometryCapture) =>
        cap.pocket_area_modes_toggled
            && cap.contour_stock_clip_toggled
            && cap.pick_targets_and_modes_cycled >= 6
            && cap.auto_expand_and_sketch_quick_add_worked
            && cap.frames_audited >= 2,
        "Operation Inspector Geometry 2D pocket/contour/picks check failed: {cap:?}";
    #[cfg(test)]
    pub fn verify_op_geometry_shared_avoid(cap: &OpGeometryCapture) =>
        cap.shared_avoid_created_linked_edited_detached && cap.frames_audited >= 2,
        "Operation Inspector Geometry shared keep-out check failed: {cap:?}";

    pub fn verify_op_passes_3d_surfacing(cap: &OpPasses3dHeightsLinkingCapture) =>
        cap.surface_3d_strategies_updated >= 5 && cap.frames_audited >= 2,
        "Operation Inspector 3D surfacing passes failed: {cap:?}";
    pub fn verify_op_passes_deburr_undercut(cap: &OpPasses3dHeightsLinkingCapture) =>
        cap.deburr3d_and_undercut3d_updated && cap.frames_audited >= 2,
        "Operation Inspector 3D deburr/undercut cards failed: {cap:?}";
    pub fn verify_op_passes_rotary(cap: &OpPasses3dHeightsLinkingCapture) =>
        cap.rotary_strategies_and_indexed_card_updated && cap.frames_audited >= 2,
        "Operation Inspector 4th-axis rotary passes failed: {cap:?}";
    pub fn verify_op_heights_planes_toggled(cap: &OpPasses3dHeightsLinkingCapture) =>
        cap.heights_refs_and_z_planes_toggled && cap.frames_audited >= 2,
        "Operation Inspector Heights Z-Planes/Bottom Ref failed: {cap:?}";
    pub fn verify_op_heights_banners_rendered(cap: &OpPasses3dHeightsLinkingCapture) =>
        cap.heights_contextual_and_error_banners_rendered && cap.frames_audited >= 2,
        "Operation Inspector Heights contextual notices failed: {cap:?}";
    pub fn verify_op_linking_retract_entry_and_leads(cap: &OpPasses3dHeightsLinkingCapture) =>
        cap.linking_retract_and_entry_modes_cycled >= 4
            && cap.linking_lead_in_and_independent_lead_out_toggled
            && cap.frames_audited >= 2,
        "Operation Inspector Linking verification failed: {cap:?}";
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_op_geometry_3d_boundaries(cap: &OpGeometryCapture) => [
        verify_op_geometry_boundary_sources,
        verify_op_geometry_tool_containment,
        verify_op_geometry_silhouette_fill,
    ];
    #[cfg(test)]
    pub fn verify_op_geometry_rotary_window(cap: &OpGeometryCapture) => [
        verify_op_geometry_rotary_readout,
        verify_op_geometry_rotary_axial,
        verify_op_geometry_rotary_angular,
    ];
    #[cfg(test)]
    pub fn verify_op_passes_3d_and_rotary(cap: &OpPasses3dHeightsLinkingCapture) => [
        verify_op_passes_3d_surfacing,
        verify_op_passes_deburr_undercut,
        verify_op_passes_rotary,
    ];
    #[cfg(test)]
    pub fn verify_op_heights_planes_and_banners(cap: &OpPasses3dHeightsLinkingCapture) => [
        verify_op_heights_planes_toggled,
        verify_op_heights_banners_rendered,
    ];
}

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
    ensure_step!(
        ok && cap.frames_audited >= 2,
        "Operation Inspector 2.5D Passes verification failed for {strategy:?}: {cap:?}"
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_op_tool_tab(cap: &OpToolTabCapture) -> Result<(), StepError> {
    verify_op_tool_incompat_and_assign(cap)?;
    verify_op_tool_preset_materialize(cap)?;
    verify_op_tool_coupled_feeds_and_reset(cap)?;
    ensure_step!(
        cap.frames_audited >= 10,
        "Operation Inspector Tool tab frames_audited too low: {}",
        cap.frames_audited
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_op_geometry_tab(cap: &OpGeometryCapture) -> Result<(), StepError> {
    verify_op_geometry_3d_boundaries(cap)?;
    verify_op_geometry_rotary_window(cap)?;
    verify_op_geometry_pocket_contour_and_picks(cap)?;
    verify_op_geometry_shared_avoid(cap)?;
    ensure_step!(
        cap.frames_audited >= 10,
        "Operation Inspector Geometry tab frames_audited too low: {}",
        cap.frames_audited
    );
    Ok(())
}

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
    ensure_step!(
        cap.frames_audited >= 10,
        "Operation Inspector 2.5D Passes frames_audited too low: {}",
        cap.frames_audited
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_op_passes_3d_heights_linking(
    cap: &OpPasses3dHeightsLinkingCapture,
) -> Result<(), StepError> {
    verify_op_passes_3d_and_rotary(cap)?;
    verify_op_heights_planes_and_banners(cap)?;
    verify_op_linking_retract_entry_and_leads(cap)?;
    ensure_step!(
        cap.frames_audited >= 10,
        "Operation Inspector 3D/Heights/Linking frames_audited too low: {}",
        cap.frames_audited
    );
    Ok(())
}
