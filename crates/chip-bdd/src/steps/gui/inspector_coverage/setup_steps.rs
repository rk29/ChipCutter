//! Step bindings and pure read-only verifiers for
//! `behavior/gui/setup_inspector_tabs_and_fixtures.feature`.

use super::invoke_r3;
use crate::{
    driver::{
        GuiInspectorCoverageOutcome, GuiInspectorCoverageRequest, SetupFixturePlateCapture,
        SetupFixturesCatalogCapture, SetupMultiPartCapture, SetupStockStepCapture,
        SetupWcsOrientationCapture, SetupWcsOriginStepCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{RawStockModeChoice, WcsOriginSourceChoice, WorkholdingFixtureKind},
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Raw Stock Modes, Carryover, Pure-2D & Standalone Undo ────────────────────────────────────
    reg.given(
        "the workspace contains a multi-setup project with an imported 3D solid model",
        given_multi_setup_solid_workspace,
    );
    reg.given(
        "the workspace contains a Pure-2D project with no 3D solid model",
        given_pure2d_stock_workspace,
    );
    reg.given(
        "stock carryover from Setup 1 has been enabled on Setup 2",
        given_setup2_stock_carryover_enabled,
    );
    reg.when_template(
        "I configure {mode:RawStockModeChoice} raw stock mode in the Setup Inspector",
        when_configure_raw_stock_mode,
    );
    reg.when(
        "I enable stock carryover from Setup 1 on Setup 2",
        when_enable_setup2_stock_carryover,
    );
    reg.when(
        "I inspect Pure-2D raw stock views in the Setup Inspector",
        when_inspect_pure2d_stock_views,
    );
    reg.then_template(
        "the Setup Inspector persists {mode:RawStockModeChoice} raw stock configuration with 0 exotic glyphs",
        then_verify_single_raw_stock_mode,
    );
    reg.then(
        "Setup 2 links carryover to Setup 1",
        then_verify_setup2_carryover_linked,
    );
    reg.then(
        "the Setup Inspector displays a dirty-upstream warning",
        then_verify_setup2_dirty_warning,
    );
    reg.then(
        "Pure-2D stock displays Sheet Thickness and Pure-2D Anchor controls",
        then_verify_pure2d_stock_controls,
    );
    reg.then(
        "Setup 2 reverts to independent raw stock with no carryover link",
        then_verify_stock_carryover_undo,
    );

    // ── WCS Orientation, Origin Modes, Target Bodies & Probed-Pin Datum ──────────────────────────
    reg.given(
        "the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose",
        given_multibody_plate_legacy_workspace,
    );
    reg.given(
        "Setup WCS Fine Z Rotation has been set to 15 degrees",
        given_wcs_fine_rot_set_to_15,
    );
    reg.when(
        "I reset stale target bodies in the Setup Inspector",
        when_wcs_reset_target_bodies,
    );
    reg.when(
        "I migrate the legacy project pose to the active setup",
        when_wcs_migrate_legacy_pose,
    );
    reg.when(
        "I clear the legacy project pose in the Setup Inspector",
        when_wcs_clear_legacy_pose,
    );
    reg.when(
        "I apply quick model pose presets in the Setup Inspector",
        when_wcs_apply_quick_pose_presets,
    );
    reg.when(
        "I switch the WCS slot to G55 and adjust Model XYZ orientation",
        when_wcs_slot_and_model_xyz,
    );
    reg.when(
        "I configure Select Z and X Axes orientation mode in the Setup Inspector",
        when_wcs_select_zx_mode,
    );
    reg.when(
        "I switch WCS orientation to Select XY Plane and set Fine Z Rotation to 15 degrees",
        when_wcs_select_xy_and_set_fine_rot,
    );
    reg.when(
        "I reset Setup WCS Fine Z Rotation to 0 degrees",
        when_wcs_reset_fine_rot,
    );
    reg.when_param(
        "I switch WCS origin source to {source:WcsOriginSourceChoice} in the Setup Inspector",
        when_wcs_switch_origin_source,
    );
    reg.then(
        "the setup targets all part bodies",
        then_verify_wcs_target_bodies_reset,
    );
    reg.then(
        "the active setup receives the migrated non-identity model transform",
        then_verify_wcs_legacy_pose_migrated,
    );
    reg.then(
        "the project-level model rotation is zeroed",
        then_verify_wcs_legacy_pose_cleared,
    );
    reg.then(
        "all 5 quick model pose presets apply to the active setup",
        then_verify_wcs_quick_pose_presets,
    );
    reg.then(
        "the setup work offset slot becomes G55",
        then_verify_wcs_slot_is_g55,
    );
    reg.then(
        "Model XYZ flips and clocking apply",
        then_verify_wcs_model_xyz_flips_and_clocking,
    );
    reg.then(
        "Select Z/X Axes orientation flips both axes and clocks X by 90 degrees",
        then_verify_wcs_select_zx_mode,
    );
    reg.then(
        "the Select Z and X Axes reference clears to Auto",
        then_verify_wcs_select_zx_ref_cleared,
    );
    reg.then(
        "Select XY Plane orientation is active with spindle and clocking toggled",
        then_verify_wcs_select_xy_active,
    );
    reg.then(
        "Setup WCS Fine Z Rotation is 15 degrees",
        then_verify_wcs_fine_rot_is_15,
    );
    reg.then(
        "Setup WCS Fine Z Rotation is 0 degrees",
        then_verify_wcs_fine_rot_is_0,
    );
    reg.then_template(
        "the Setup Inspector activates {source:WcsOriginSourceChoice} WCS origin and applies its {expected:WcsOriginSourceChoice} datum controls",
        then_verify_single_wcs_origin_source,
    );

    // ── Workholding Fixtures Catalog, Visibility/CRUD, Rotary/Heights & Modular Fixture Plate ────
    reg.given(
        "the workspace contains an imported 3D solid model and a setup",
        given_single_solid_setup_workspace,
    );
    reg.given(
        "the setup contains standard workholding fixtures",
        given_standard_fixtures_seeded,
    );
    reg.given(
        "the setup contains a duplicated workholding fixture",
        given_duplicated_fixture_seeded,
    );
    reg.given(
        "an SMW modular fixture plate has been added to the setup",
        given_smw_fixture_plate_added,
    );
    reg.given(
        "an SMW modular fixture plate has a locating pin on an invalid checkerboard slot",
        given_smw_fixture_plate_invalid_pin,
    );
    reg.given(
        "an SMW modular fixture plate has 2 locating pins",
        given_smw_fixture_plate_with_2_pins,
    );
    reg.given(
        "an SMW modular fixture plate has 2 bolt-down clamps",
        given_smw_fixture_plate_with_2_clamps,
    );
    reg.when_template(
        "I configure the {fixture:WorkholdingFixtureKind} fixture family in the Setup Inspector",
        when_configure_fixture_catalog_family,
    );
    reg.when(
        "I toggle fixture visibility and rapid auto-avoidance in the Setup Inspector",
        when_toggle_fixtures_display_and_avoidance,
    );
    reg.when(
        "I duplicate a workholding fixture in the Setup Inspector",
        when_duplicate_fixture_row,
    );
    reg.when(
        "I delete the duplicated workholding fixture in the Setup Inspector",
        when_delete_duplicated_fixture_row,
    );
    reg.when(
        "I align WCS and cylindrical stock on the Setup Rotary tab",
        when_align_setup_rotary_tab,
    );
    reg.when(
        "I inspect the Setup Heights tab in the Setup Inspector",
        when_inspect_setup_heights_tab,
    );
    reg.when(
        "I configure an SMW fixture plate preset, hole pattern, and Top Z Ref",
        when_configure_fixture_plate_presets_and_grid,
    );
    reg.when(
        "I mount 2 dowel pins and switch the reference datum pin",
        when_mount_fixture_plate_pins_and_ref_datum,
    );
    reg.when(
        "I snap the locating pin to a valid fixture plate hole",
        when_snap_invalid_fixture_plate_pin,
    );
    reg.when(
        "I delete Pin 2 from the modular fixture plate",
        when_delete_fixture_plate_pin2,
    );
    reg.when(
        "I mount 2 bolt-down clamps with rotation and snap adjustments",
        when_mount_rotate_snap_fixture_plate_clamps,
    );
    reg.when(
        "I delete Clamp 2 from the modular fixture plate",
        when_delete_fixture_plate_clamp2,
    );
    reg.then_template(
        "the Setup Inspector renders {fixture:WorkholdingFixtureKind} controls and persists {expected:WorkholdingFixtureKind} fixture configuration",
        then_verify_fixture_catalog_family,
    );
    reg.then(
        "fixture viewport visibility is toggled from its initial state",
        then_verify_fixture_visibility_toggled,
    );
    reg.then(
        "rapid fixture auto-avoidance is toggled from its initial state",
        then_verify_fixture_rapid_avoid_toggled,
    );
    reg.then(
        "the setup fixture count increases by 1",
        then_verify_fixture_count_increased,
    );
    reg.then(
        "the setup fixture count decreases by 1",
        then_verify_fixture_count_decreased,
    );
    reg.then(
        "Setup Rotary alignment buttons execute",
        then_verify_setup_rotary_alignment,
    );
    reg.then(
        "Setup Heights displays clearance and retract controls",
        then_verify_setup_heights_controls,
    );
    reg.then(
        "the modular fixture plate is added with all 3 presets exercised",
        then_verify_fixture_plate_presets,
    );
    reg.then(
        "the modular fixture plate Hole Pattern and Top Z Ref update",
        then_verify_fixture_plate_grid_and_zref,
    );
    reg.then(
        "the modular fixture plate has 2 locating pins",
        then_verify_fixture_plate_has_2_pins,
    );
    reg.then(
        "Pin 2 is the active reference datum pin",
        then_verify_fixture_plate_pin2_ref_datum,
    );
    reg.then(
        "the fixture plate slot error banner is absent",
        then_verify_fixture_plate_slot_error_absent,
    );
    reg.then(
        "the modular fixture plate has 1 locating pin",
        then_verify_fixture_plate_has_1_pin,
    );
    reg.then(
        "the modular fixture plate has 2 bolt-down clamps",
        then_verify_fixture_plate_has_2_clamps,
    );
    reg.then(
        "the clamp yaw rotation and grid snap apply",
        then_verify_fixture_plate_clamp_yaw_and_snap,
    );
    reg.then(
        "the modular fixture plate has 1 bolt-down clamp",
        then_verify_fixture_plate_has_1_clamp,
    );

    // ── Multi-Part Placements Card ───────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains multiple imported 3D part models in the setup",
        given_multipart_setup_workspace,
    );
    reg.given(
        "beta_cover has been excluded from the setup",
        given_multipart_beta_excluded,
    );
    reg.given(
        "the Move part placement gizmo is active in the Setup Inspector",
        given_multipart_gizmo_move_active,
    );
    reg.given(
        "per-part orientation presets have been applied to the active part",
        given_multipart_presets_applied,
    );
    reg.when(
        "I exclude beta_cover from the setup in the Setup Inspector",
        when_multipart_exclude_beta,
    );
    reg.when(
        "I re-include beta_cover in the Setup Inspector",
        when_multipart_reinclude_beta,
    );
    reg.when(
        "I click Arrange Parts in XY in the Setup Inspector",
        when_multipart_arrange_xy,
    );
    reg.when(
        "I activate Move placement gizmo mode in the Setup Inspector",
        when_multipart_gizmo_move,
    );
    reg.when(
        "I activate Rotate placement gizmo mode in the Setup Inspector",
        when_multipart_gizmo_rotate,
    );
    reg.when(
        "I click Off for the part placement gizmo in the Setup Inspector",
        when_multipart_gizmo_off,
    );
    reg.when(
        "I apply all 4 per-part orientation presets in the Setup Inspector",
        when_multipart_apply_presets,
    );
    reg.when(
        "I click Reset Part Placement in the Setup Inspector",
        when_multipart_reset_placement,
    );
    reg.then(
        "the Setup Inspector renders the Excluded badge",
        then_verify_multipart_excluded_badge,
    );
    reg.then(
        "beta_cover is marked excluded in the setup",
        then_verify_multipart_beta_excluded,
    );
    reg.then(
        "all setup part models are marked included",
        then_verify_multipart_all_included,
    );
    reg.then(
        "XY arrangement separates part origins clear of each other",
        then_verify_multipart_arranged_xy,
    );
    reg.then(
        "the part placement gizmo is currently enabled in translate mode",
        then_verify_multipart_gizmo_translate,
    );
    reg.then(
        "the part placement gizmo is currently enabled in rotate mode",
        then_verify_multipart_gizmo_rotate,
    );
    reg.then(
        "the part placement gizmo is currently inactive",
        then_verify_multipart_gizmo_inactive,
    );
    reg.then(
        "all 4 per-part orientation presets apply to the active part",
        then_verify_multipart_presets_applied,
    );
    reg.then(
        "the active part placement transform is identity",
        then_verify_multipart_placement_identity,
    );
}

// ── Given / When Implementations ─────────────────────────────────────────────────────────────────

fn given_multi_setup_solid_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_stock_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareMultiSetupSolidWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.stock_steps.clear();
    Ok(())
}

fn given_pure2d_stock_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_pure2d_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PreparePure2dStockWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.stock_steps.clear();
    Ok(())
}

fn undo_setup2_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let undone = app.undo_headless();
    let cleared = app.project().setups[1].carryover_from_setup_id.is_none();
    if let Some(last) = world.gui_state.inspector_coverage.stock_steps.last_mut() {
        last.undo_restored_stock = undone && cleared;
    }
    Ok(())
}

fn given_setup2_stock_carryover_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupStockEnableCarryoverOnly,
    )? {
        GuiInspectorCoverageOutcome::SetupStockStep(cap) => {
            world.gui_state.inspector_coverage.stock_steps.push(cap);
            world.gui_state.inspectors_modals.undo_hook = Some(undo_setup2_carryover);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for setup2 carryover precondition: {other:?}"
        ))),
    }
}

fn when_configure_raw_stock_mode(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let mode: RawStockModeChoice = args.param("mode")?;
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupStockConfigureMode { mode },
    )? {
        GuiInspectorCoverageOutcome::SetupStockStep(cap) => {
            world.gui_state.inspector_coverage.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for stock mode {mode:?}: {other:?}"
        ))),
    }
}

fn when_enable_setup2_stock_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupStockEnableCarryoverOnly,
    )? {
        GuiInspectorCoverageOutcome::SetupStockStep(cap) => {
            world.gui_state.inspector_coverage.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for setup2 carryover: {other:?}"
        ))),
    }
}

fn when_inspect_pure2d_stock_views(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiInspectorCoverageRequest::SetupStockInspectPure2d)? {
        GuiInspectorCoverageOutcome::SetupStockStep(cap) => {
            world.gui_state.inspector_coverage.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for pure2d stock views: {other:?}"
        ))),
    }
}

fn given_multibody_plate_legacy_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_wcs_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.wcs_orientation = None;
    world.gui_state.inspector_coverage.wcs_origin_steps.clear();
    Ok(())
}

fn dispatch_wcs_orient(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::SetupWcsOrientation(cap) => {
            world.gui_state.inspector_coverage.wcs_orientation = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for WCS orientation: {other:?}"
        ))),
    }
}

fn given_wcs_fine_rot_set_to_15(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(
        world,
        GuiInspectorCoverageRequest::SetupWcsSelectXyAndSetFineRot,
    )
}

fn when_wcs_reset_target_bodies(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(
        world,
        GuiInspectorCoverageRequest::SetupWcsResetTargetBodies,
    )
}

fn when_wcs_migrate_legacy_pose(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(
        world,
        GuiInspectorCoverageRequest::SetupWcsMigrateLegacyPose,
    )
}

fn when_wcs_clear_legacy_pose(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiInspectorCoverageRequest::SetupWcsClearLegacyPose)
}

fn when_wcs_apply_quick_pose_presets(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(
        world,
        GuiInspectorCoverageRequest::SetupWcsApplyQuickPosePresets,
    )
}

fn when_wcs_slot_and_model_xyz(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiInspectorCoverageRequest::SetupWcsSlotAndModelXyz)
}

fn when_wcs_select_zx_mode(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiInspectorCoverageRequest::SetupWcsSelectZxMode)
}

fn when_wcs_select_xy_and_set_fine_rot(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(
        world,
        GuiInspectorCoverageRequest::SetupWcsSelectXyAndSetFineRot,
    )
}

fn when_wcs_reset_fine_rot(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiInspectorCoverageRequest::SetupWcsResetFineRot)
}

fn when_wcs_switch_origin_source(
    world: &mut BddWorld,
    source: WcsOriginSourceChoice,
) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupWcsSwitchOriginSource { source },
    )? {
        GuiInspectorCoverageOutcome::SetupWcsOriginStep(cap) => {
            world
                .gui_state
                .inspector_coverage
                .wcs_origin_steps
                .push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for WCS origin source: {other:?}"
        ))),
    }
}

fn given_single_solid_setup_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_fix_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareSingleSolidSetupWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.fixtures_catalog = None;
    world.gui_state.inspector_coverage.fixture_plate = None;
    Ok(())
}

fn dispatch_fixtures_catalog(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::SetupFixturesCatalog(cap) => {
            world.gui_state.inspector_coverage.fixtures_catalog = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixtures catalog: {other:?}"
        ))),
    }
}

fn given_standard_fixtures_seeded(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupFixturesSeedStandard,
    )?;
    Ok(())
}

fn given_duplicated_fixture_seeded(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupFixturesSeedStandard,
    )?;
    dispatch_fixtures_catalog(
        world,
        GuiInspectorCoverageRequest::SetupFixturesDuplicateRow,
    )
}

fn given_smw_fixture_plate_added(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(world, GuiInspectorCoverageRequest::SetupFixturePlateAddSmw)?;
    Ok(())
}

fn given_smw_fixture_plate_invalid_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateSeedInvalidPin,
    )?;
    Ok(())
}

fn dispatch_fixture_plate(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::SetupFixturePlate(cap) => {
            world.gui_state.inspector_coverage.fixture_plate = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixture plate: {other:?}"
        ))),
    }
}

fn given_smw_fixture_plate_with_2_pins(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(world, GuiInspectorCoverageRequest::SetupFixturePlateAddSmw)?;
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateMountPinsAndRefDatum,
    )
}

fn given_smw_fixture_plate_with_2_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(world, GuiInspectorCoverageRequest::SetupFixturePlateAddSmw)?;
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateMountRotateSnapClamps,
    )
}

fn when_configure_fixture_catalog_family(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fixture: WorkholdingFixtureKind = args.param("fixture")?;
    dispatch_fixtures_catalog(
        world,
        GuiInspectorCoverageRequest::SetupFixturesCatalogFamily { fixture },
    )
}

fn when_toggle_fixtures_display_and_avoidance(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixtures_catalog(
        world,
        GuiInspectorCoverageRequest::SetupFixturesToggleDisplayAndAvoidance,
    )
}

fn when_duplicate_fixture_row(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixtures_catalog(
        world,
        GuiInspectorCoverageRequest::SetupFixturesDuplicateRow,
    )
}

fn when_delete_duplicated_fixture_row(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixtures_catalog(
        world,
        GuiInspectorCoverageRequest::SetupFixturesDeleteDuplicatedRow,
    )
}

fn when_align_setup_rotary_tab(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixtures_catalog(world, GuiInspectorCoverageRequest::SetupRotaryAlignControls)
}

fn when_inspect_setup_heights_tab(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixtures_catalog(world, GuiInspectorCoverageRequest::SetupHeightsInspectTab)
}

fn when_configure_fixture_plate_presets_and_grid(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlatePresetsAndGrid,
    )
}

fn when_mount_fixture_plate_pins_and_ref_datum(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateMountPinsAndRefDatum,
    )
}

fn when_snap_invalid_fixture_plate_pin(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateSnapInvalidPin,
    )
}

fn when_delete_fixture_plate_pin2(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateDeletePin2,
    )
}

fn when_mount_rotate_snap_fixture_plate_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateMountRotateSnapClamps,
    )
}

fn when_delete_fixture_plate_clamp2(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_fixture_plate(
        world,
        GuiInspectorCoverageRequest::SetupFixturePlateDeleteClamp2,
    )
}

fn given_multipart_setup_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_mp_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareMultiPartSetupWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.multi_part = None;
    Ok(())
}

fn dispatch_multipart(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::SetupMultiPart(cap) => {
            world.gui_state.inspector_coverage.multi_part = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for multi-part placement: {other:?}"
        ))),
    }
}

fn given_multipart_beta_excluded(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartExcludeBeta,
    )
}

fn given_multipart_gizmo_move_active(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(world, GuiInspectorCoverageRequest::SetupMultiPartGizmoMove)
}

fn given_multipart_presets_applied(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartApplyPresets,
    )
}

fn when_multipart_exclude_beta(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartExcludeBeta,
    )
}

fn when_multipart_reinclude_beta(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartReincludeBeta,
    )
}

fn when_multipart_arrange_xy(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(world, GuiInspectorCoverageRequest::SetupMultiPartArrangeXy)
}

fn when_multipart_gizmo_move(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(world, GuiInspectorCoverageRequest::SetupMultiPartGizmoMove)
}

fn when_multipart_gizmo_rotate(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartGizmoRotate,
    )
}

fn when_multipart_gizmo_off(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(world, GuiInspectorCoverageRequest::SetupMultiPartGizmoOff)
}

fn when_multipart_apply_presets(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartApplyPresets,
    )
}

fn when_multipart_reset_placement(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_multipart(
        world,
        GuiInspectorCoverageRequest::SetupMultiPartResetPlacement,
    )
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for a single raw stock mode configuration row.
pub fn verify_single_raw_stock_mode(
    cap: &SetupStockStepCapture,
    mode: RawStockModeChoice,
) -> Result<(), StepError> {
    if cap.mode != Some(mode) || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "raw stock mode {mode:?} capture mismatch or low frames: {cap:?}"
        )));
    }
    match mode {
        RawStockModeChoice::FixedBox => {
            if cap.fixed_box_x_alignments_switched < 3
                || cap.fixed_box_y_alignments_switched < 3
                || cap.fixed_box_z_alignments_switched < 3
                || !cap.fixed_box_allowances_rendered
            {
                return Err(StepError::Assertion(format!(
                    "fixed-box per-axis alignments incomplete: {cap:?}"
                )));
            }
        }
        RawStockModeChoice::RelativeCylinder | RawStockModeChoice::FixedCylinder => {
            if !cap.cylinder_mode_active || cap.cylinder_axes_switched < 2 {
                return Err(StepError::Assertion(format!(
                    "{mode:?} cylinder axis/mode check failed: {cap:?}"
                )));
            }
        }
        RawStockModeChoice::RelativeBox => {
            if !cap.asymmetric_xy_toggled
                || !cap.saw_rounding_toggled
                || !cap.stock_orientation_cleared_shift
            {
                return Err(StepError::Assertion(format!(
                    "relative-box margin/rounding/orientation check failed: {cap:?}"
                )));
            }
        }
    }
    Ok(())
}

/// Pure read-only verifier for Setup 2 stock carryover link.
pub fn verify_setup2_carryover_linked(cap: &SetupStockStepCapture) -> Result<(), StepError> {
    if !cap.carryover_linked_to_setup1 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup 2 carryover link check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Setup 2 dirty-upstream carryover warning.
pub fn verify_setup2_dirty_warning(cap: &SetupStockStepCapture) -> Result<(), StepError> {
    if !cap.carryover_dirty_warning_visible || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup 2 dirty-upstream warning check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Pure-2D stock Sheet Thickness & Pure-2D Anchor controls.
pub fn verify_pure2d_stock_controls(cap: &SetupStockStepCapture) -> Result<(), StepError> {
    if !cap.pure_2d_stock_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Pure-2D stock controls check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for standalone Undo of Setup 2 stock carryover.
pub fn verify_stock_carryover_undo(cap: &SetupStockStepCapture) -> Result<(), StepError> {
    if !cap.carryover_enabled_on_setup2 || !cap.undo_restored_stock {
        return Err(StepError::Assertion(format!(
            "stock carryover Undo verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_stock_steps(steps: &[SetupStockStepCapture]) -> Result<(), StepError> {
    for mode in [
        RawStockModeChoice::FixedBox,
        RawStockModeChoice::RelativeCylinder,
        RawStockModeChoice::FixedCylinder,
        RawStockModeChoice::RelativeBox,
    ] {
        let s = steps
            .iter()
            .find(|s| s.mode == Some(mode))
            .ok_or_else(|| StepError::Assertion(format!("missing {mode:?} stock observation")))?;
        verify_single_raw_stock_mode(s, mode)?;
    }
    let rel = steps
        .iter()
        .find(|s| s.mode == Some(RawStockModeChoice::RelativeBox))
        .ok_or_else(|| {
            StepError::Assertion("missing relative-box stock observation".to_string())
        })?;
    if !rel.carryover_enabled_on_setup2 || !rel.pure_2d_stock_rendered {
        return Err(StepError::Assertion(format!(
            "stock carryover / Pure-2D verification failed: {rel:?}"
        )));
    }
    verify_stock_carryover_undo(rel)?;
    let total_frames: usize = steps.iter().map(|s| s.frames_audited).sum();
    if total_frames < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 audited Stock tab frames, got {total_frames}"
        )));
    }
    Ok(())
}

fn last_stock_cap(world: &BddWorld) -> Result<&SetupStockStepCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .stock_steps
        .last()
        .ok_or_else(|| StepError::MissingState("stock_steps".to_string()))
}

fn then_verify_single_raw_stock_mode(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let mode: RawStockModeChoice = args.param("mode")?;
    verify_single_raw_stock_mode(last_stock_cap(world)?, mode)
}

fn then_verify_setup2_carryover_linked(world: &mut BddWorld) -> Result<(), StepError> {
    verify_setup2_carryover_linked(last_stock_cap(world)?)
}

fn then_verify_setup2_dirty_warning(world: &mut BddWorld) -> Result<(), StepError> {
    verify_setup2_dirty_warning(last_stock_cap(world)?)
}

fn then_verify_pure2d_stock_controls(world: &mut BddWorld) -> Result<(), StepError> {
    verify_pure2d_stock_controls(last_stock_cap(world)?)
}

fn then_verify_stock_carryover_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_stock_carryover_undo(last_stock_cap(world)?)
}

fn wcs_orient_cap(world: &BddWorld) -> Result<&SetupWcsOrientationCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .wcs_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wcs_orientation".to_string()))
}

/// Pure read-only verifier for WCS stale target bodies reset.
pub fn verify_wcs_target_bodies_reset(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.target_bodies_filtered_and_reset
        || !orient.undo_recorded
        || orient.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "WCS target bodies reset check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for migrating a legacy pose to the active setup.
pub fn verify_wcs_legacy_pose_migrated(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.legacy_pose_migrated || !orient.undo_recorded || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS legacy pose migration check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for clearing a legacy project pose.
pub fn verify_wcs_legacy_pose_cleared(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.legacy_pose_cleared_on_secondary
        || !orient.undo_recorded
        || orient.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "WCS legacy pose clear check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for applying quick model pose presets.
pub fn verify_wcs_quick_pose_presets(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if orient.model_pose_presets_applied < 5 || !orient.undo_recorded || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS quick pose presets check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for WCS work offset slot becoming G55.
pub fn verify_wcs_slot_is_g55(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if !orient.wcs_slot_changed || !orient.undo_recorded || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS slot G55 check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Model XYZ flips and clocking.
pub fn verify_wcs_model_xyz_flips_and_clocking(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.model_xyz_flipped_and_clocked || !orient.undo_recorded || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS Model XYZ flips/clocking check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Select Z & X Axes orientation mode.
pub fn verify_wcs_select_zx_mode(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if !orient.select_zx_mode_configured || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS Select Z & X Axes verification failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for clearing the Select Z & X reference to Auto.
pub fn verify_wcs_select_zx_ref_cleared(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.select_zx_x_ref_cleared || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS Select Z & X reference clear check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Select XY Plane orientation mode active.
pub fn verify_wcs_select_xy_active(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if !orient.select_xy_plane_configured
        || !orient.select_xy_plane_active
        || orient.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "WCS Select XY Plane active check failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Setup WCS Fine Z Rotation set to 15 degrees.
pub fn verify_wcs_fine_rot_is_15(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if (orient.fine_z_rot_deg - 15.0).abs() > 1e-3 || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected Fine Z Rotation = 15 deg, got {:.3}: {orient:?}",
            orient.fine_z_rot_deg
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Setup WCS Fine Z Rotation reset to 0 degrees.
pub fn verify_wcs_fine_rot_is_0(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if !orient.fine_z_rot_reset || orient.fine_z_rot_deg.abs() > 1e-3 || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected Fine Z Rotation reset to 0 deg, got {:.3}: {orient:?}",
            orient.fine_z_rot_deg
        )));
    }
    Ok(())
}

/// Pure read-only verifier for a single WCS origin source outline row.
pub fn verify_single_wcs_origin_source(
    obs: &SetupWcsOriginStepCapture,
    source: WcsOriginSourceChoice,
) -> Result<(), StepError> {
    if obs.source != source || !obs.mode_matched || !obs.subcontrols_applied {
        return Err(StepError::Assertion(format!(
            "WCS origin {source:?} verification failed: {obs:?}"
        )));
    }
    if source == WcsOriginSourceChoice::FixtureDatumPin && !obs.probed_pin_callout_rendered {
        return Err(StepError::Assertion(
            "Fixture Datum Pin origin did not render probed-pin datum callout".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_wcs_capture(
    orient: &SetupWcsOrientationCapture,
    origins: &[SetupWcsOriginStepCapture],
) -> Result<(), StepError> {
    verify_wcs_target_bodies_reset(orient)?;
    verify_wcs_legacy_pose_migrated(orient)?;
    verify_wcs_legacy_pose_cleared(orient)?;
    verify_wcs_quick_pose_presets(orient)?;
    verify_wcs_slot_is_g55(orient)?;
    verify_wcs_model_xyz_flips_and_clocking(orient)?;
    verify_wcs_select_zx_mode(orient)?;
    if !orient.select_xy_plane_configured || !orient.fine_z_rot_reset {
        return Err(StepError::Assertion(format!(
            "WCS Select XY / Fine Z Rotation check failed: {orient:?}"
        )));
    }
    for req_src in [
        WcsOriginSourceChoice::StockBox,
        WcsOriginSourceChoice::ModelBox,
        WcsOriginSourceChoice::CadFeature,
        WcsOriginSourceChoice::FixtureDatumPin,
    ] {
        let obs = origins
            .iter()
            .find(|o| o.source == req_src)
            .ok_or_else(|| {
                StepError::Assertion(format!("missing WCS origin observation for {req_src:?}"))
            })?;
        verify_single_wcs_origin_source(obs, req_src)?;
    }
    if orient.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 audited WCS frames, got {}",
            orient.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_wcs_target_bodies_reset(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_target_bodies_reset(wcs_orient_cap(world)?)
}

fn then_verify_wcs_legacy_pose_migrated(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_legacy_pose_migrated(wcs_orient_cap(world)?)
}

fn then_verify_wcs_legacy_pose_cleared(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_legacy_pose_cleared(wcs_orient_cap(world)?)
}

fn then_verify_wcs_quick_pose_presets(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_quick_pose_presets(wcs_orient_cap(world)?)
}

fn then_verify_wcs_slot_is_g55(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_slot_is_g55(wcs_orient_cap(world)?)
}

fn then_verify_wcs_model_xyz_flips_and_clocking(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_model_xyz_flips_and_clocking(wcs_orient_cap(world)?)
}

fn then_verify_wcs_select_zx_mode(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_select_zx_mode(wcs_orient_cap(world)?)
}

fn then_verify_wcs_select_zx_ref_cleared(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_select_zx_ref_cleared(wcs_orient_cap(world)?)
}

fn then_verify_wcs_select_xy_active(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_select_xy_active(wcs_orient_cap(world)?)
}

fn then_verify_wcs_fine_rot_is_15(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_fine_rot_is_15(wcs_orient_cap(world)?)
}

fn then_verify_wcs_fine_rot_is_0(world: &mut BddWorld) -> Result<(), StepError> {
    verify_wcs_fine_rot_is_0(wcs_orient_cap(world)?)
}

fn then_verify_single_wcs_origin_source(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let source: WcsOriginSourceChoice = args.param("source")?;
    let expected: WcsOriginSourceChoice = args.param("expected")?;
    if source != expected {
        return Err(StepError::Assertion(format!(
            "mismatched WcsOriginSourceChoice: {source:?} != {expected:?}"
        )));
    }
    let obs = world
        .gui_state
        .inspector_coverage
        .wcs_origin_steps
        .last()
        .ok_or_else(|| StepError::MissingState("wcs_origin_steps".to_string()))?;
    verify_single_wcs_origin_source(obs, source)
}

fn fixtures_catalog_cap(world: &BddWorld) -> Result<&SetupFixturesCatalogCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .fixtures_catalog
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixtures_catalog".to_string()))
}

/// Pure read-only verifier for a single workholding fixture family outline row.
pub fn verify_fixture_catalog_family(
    cap: &SetupFixturesCatalogCapture,
    fixture: WorkholdingFixtureKind,
) -> Result<(), StepError> {
    let ok = match fixture {
        WorkholdingFixtureKind::Vise => cap.vise_presets_and_capacity_exercised,
        WorkholdingFixtureKind::VBlock => cap.vblock_configured_with_readout,
        WorkholdingFixtureKind::Parallels => cap.parallels_configured_with_readout,
        WorkholdingFixtureKind::Block123 => cap.block123_orientations_and_layouts_exercised,
        WorkholdingFixtureKind::StandardPrimitives
        | WorkholdingFixtureKind::Clamp
        | WorkholdingFixtureKind::Spoilboard => cap.toe_clamp_spoilboard_keepouts_added,
        WorkholdingFixtureKind::RotaryModule => cap.rotary_module_configured_with_readout,
        WorkholdingFixtureKind::ImportedModel => cap.imported_model_fixture_rendered,
    };
    if !ok || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup Fixtures {fixture:?} verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for fixture viewport visibility toggle.
pub fn verify_fixture_visibility_toggled(
    cap: &SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if !cap.visibility_toggled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "fixture visibility toggle check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for rapid fixture auto-avoidance toggle.
pub fn verify_fixture_rapid_avoid_toggled(
    cap: &SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if !cap.rapid_avoid_toggled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "rapid fixture auto-avoidance toggle check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for setup fixture count increasing by 1.
pub fn verify_fixture_count_increased(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    if cap.fixture_count_after != cap.fixture_count_before + 1 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected fixture count +1 ({} -> {}): {cap:?}",
            cap.fixture_count_before, cap.fixture_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for setup fixture count decreasing by 1.
pub fn verify_fixture_count_decreased(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    if cap.fixture_count_after + 1 != cap.fixture_count_before || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected fixture count -1 ({} -> {}): {cap:?}",
            cap.fixture_count_before, cap.fixture_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Setup Rotary alignment buttons.
pub fn verify_setup_rotary_alignment(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    if !cap.rotary_alignment_executed || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup Rotary alignment verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Setup Heights tab controls.
pub fn verify_setup_heights_controls(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    if !cap.heights_controls_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup Heights controls verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_fixtures_catalog(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    for fam in [
        WorkholdingFixtureKind::Vise,
        WorkholdingFixtureKind::VBlock,
        WorkholdingFixtureKind::Parallels,
        WorkholdingFixtureKind::Block123,
        WorkholdingFixtureKind::StandardPrimitives,
        WorkholdingFixtureKind::RotaryModule,
        WorkholdingFixtureKind::ImportedModel,
    ] {
        verify_fixture_catalog_family(cap, fam)?;
    }
    if !cap.visibility_and_rapid_avoid_toggled
        || !cap.duplicate_toggle_and_delete_worked
        || !cap.rotary_and_heights_tabs_exercised
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Setup Fixtures composite verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_fixture_catalog_family(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fixture: WorkholdingFixtureKind = args.param("fixture")?;
    let expected: WorkholdingFixtureKind = args.param("expected")?;
    if fixture != expected {
        return Err(StepError::Assertion(format!(
            "mismatched WorkholdingFixtureKind: {fixture:?} != {expected:?}"
        )));
    }
    verify_fixture_catalog_family(fixtures_catalog_cap(world)?, fixture)
}

fn then_verify_fixture_visibility_toggled(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_visibility_toggled(fixtures_catalog_cap(world)?)
}

fn then_verify_fixture_rapid_avoid_toggled(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_rapid_avoid_toggled(fixtures_catalog_cap(world)?)
}

fn then_verify_fixture_count_increased(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_count_increased(fixtures_catalog_cap(world)?)
}

fn then_verify_fixture_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_count_decreased(fixtures_catalog_cap(world)?)
}

fn then_verify_setup_rotary_alignment(world: &mut BddWorld) -> Result<(), StepError> {
    verify_setup_rotary_alignment(fixtures_catalog_cap(world)?)
}

fn then_verify_setup_heights_controls(world: &mut BddWorld) -> Result<(), StepError> {
    verify_setup_heights_controls(fixtures_catalog_cap(world)?)
}

fn fixture_plate_cap(world: &BddWorld) -> Result<&SetupFixturePlateCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .fixture_plate
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_plate".to_string()))
}

/// Pure read-only verifier for modular fixture plate addition and presets.
pub fn verify_fixture_plate_presets(cap: &SetupFixturePlateCapture) -> Result<(), StepError> {
    if !cap.plate_added_via_menu || cap.presets_switched_count < 3 || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Modular fixture plate presets verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for modular fixture plate hole pattern & Top Z Ref.
pub fn verify_fixture_plate_grid_and_zref(cap: &SetupFixturePlateCapture) -> Result<(), StepError> {
    if !cap.hole_pattern_and_zref_switched || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Modular fixture plate hole pattern/Z-ref verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for current locating pin count on modular fixture plate.
pub fn verify_fixture_plate_pin_count(
    cap: &SetupFixturePlateCapture,
    expected: usize,
) -> Result<(), StepError> {
    if cap.current_pin_count != expected || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected {expected} locating pins on modular plate, got {}: {cap:?}",
            cap.current_pin_count
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Pin 2 as active reference datum pin.
pub fn verify_fixture_plate_pin2_ref_datum(
    cap: &SetupFixturePlateCapture,
) -> Result<(), StepError> {
    if !cap.ref_datum_pin_switched || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Pin 2 reference datum check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for fixture plate slot error banner absence after snapping.
pub fn verify_fixture_plate_slot_error_absent(
    cap: &SetupFixturePlateCapture,
) -> Result<(), StepError> {
    if !cap.slot_error_currently_absent || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "fixture plate slot error absence check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for current bolt-down clamp count on modular fixture plate.
pub fn verify_fixture_plate_clamp_count(
    cap: &SetupFixturePlateCapture,
    expected: usize,
) -> Result<(), StepError> {
    if cap.current_clamp_count != expected || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected {expected} bolt-down clamps on modular plate, got {}: {cap:?}",
            cap.current_clamp_count
        )));
    }
    Ok(())
}

/// Pure read-only verifier for clamp yaw rotation and grid snap.
pub fn verify_fixture_plate_clamp_yaw_and_snap(
    cap: &SetupFixturePlateCapture,
) -> Result<(), StepError> {
    if !cap.clamp_snapped_and_rotated || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "clamp yaw rotation & grid snap check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_fixture_plate(cap: &SetupFixturePlateCapture) -> Result<(), StepError> {
    verify_fixture_plate_presets(cap)?;
    verify_fixture_plate_grid_and_zref(cap)?;
    if cap.pins_added_count < 2
        || !cap.ref_datum_pin_switched
        || !cap.slot_error_banner_rendered
        || !cap.pin_snapped_to_valid_hole
        || !cap.pin_deleted
        || cap.clamps_added_count < 2
        || !cap.clamp_snapped_and_rotated
        || !cap.clamp_deleted
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Modular fixture plate composite verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_fixture_plate_presets(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_presets(fixture_plate_cap(world)?)
}

fn then_verify_fixture_plate_grid_and_zref(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_grid_and_zref(fixture_plate_cap(world)?)
}

fn then_verify_fixture_plate_has_2_pins(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_pin_count(fixture_plate_cap(world)?, 2)
}

fn then_verify_fixture_plate_pin2_ref_datum(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_pin2_ref_datum(fixture_plate_cap(world)?)
}

fn then_verify_fixture_plate_slot_error_absent(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_slot_error_absent(fixture_plate_cap(world)?)
}

fn then_verify_fixture_plate_has_1_pin(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_pin_count(fixture_plate_cap(world)?, 1)
}

fn then_verify_fixture_plate_has_2_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_clamp_count(fixture_plate_cap(world)?, 2)
}

fn then_verify_fixture_plate_clamp_yaw_and_snap(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_clamp_yaw_and_snap(fixture_plate_cap(world)?)
}

fn then_verify_fixture_plate_has_1_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    verify_fixture_plate_clamp_count(fixture_plate_cap(world)?, 1)
}

fn multi_part_cap(world: &BddWorld) -> Result<&SetupMultiPartCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .multi_part
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_part".to_string()))
}

/// Pure read-only verifier for Excluded badge rendered in multi-part Setup Inspector.
pub fn verify_multipart_excluded_badge(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2 || !cap.excluded_badge_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part Excluded badge check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for beta_cover currently excluded in setup.
pub fn verify_multipart_beta_excluded(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2 || !cap.beta_currently_excluded || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part beta_cover excluded check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for all setup part models currently included.
pub fn verify_multipart_all_included(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2 || !cap.all_parts_currently_included || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part all-included check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for XY part arrangement separation.
pub fn verify_multipart_arranged_xy(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2 || !cap.arranged_parts_in_xy || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part XY arrange check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for placement gizmo currently enabled in translate mode.
pub fn verify_multipart_gizmo_translate(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if !cap.gizmo_currently_enabled || !cap.gizmo_mode_is_translate || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part translate gizmo check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for placement gizmo currently enabled in rotate mode.
pub fn verify_multipart_gizmo_rotate(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if !cap.gizmo_currently_enabled || !cap.gizmo_mode_is_rotate || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part rotate gizmo check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for placement gizmo currently inactive.
pub fn verify_multipart_gizmo_inactive(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.gizmo_currently_enabled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part inactive gizmo check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for applying 4 per-part orientation presets.
pub fn verify_multipart_presets_applied(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2
        || cap.part_orientation_presets_applied < 4
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Multi-part orientation presets check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Reset Part Placement restoring identity transform.
pub fn verify_multipart_placement_identity(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2 || !cap.part_placement_reset || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Multi-part identity placement check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_multipart_placements(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2
        || !cap.excluded_and_reincluded_part
        || !cap.arranged_parts_in_xy
        || cap.gizmo_modes_cycled < 3
        || cap.part_orientation_presets_applied < 4
        || !cap.part_placement_reset
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Multi-part placements composite verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_multipart_excluded_badge(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_excluded_badge(multi_part_cap(world)?)
}

fn then_verify_multipart_beta_excluded(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_beta_excluded(multi_part_cap(world)?)
}

fn then_verify_multipart_all_included(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_all_included(multi_part_cap(world)?)
}

fn then_verify_multipart_arranged_xy(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_arranged_xy(multi_part_cap(world)?)
}

fn then_verify_multipart_gizmo_translate(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_gizmo_translate(multi_part_cap(world)?)
}

fn then_verify_multipart_gizmo_rotate(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_gizmo_rotate(multi_part_cap(world)?)
}

fn then_verify_multipart_gizmo_inactive(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_gizmo_inactive(multi_part_cap(world)?)
}

fn then_verify_multipart_presets_applied(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_presets_applied(multi_part_cap(world)?)
}

fn then_verify_multipart_placement_identity(world: &mut BddWorld) -> Result<(), StepError> {
    verify_multipart_placement_identity(multi_part_cap(world)?)
}
