//! Step bindings and pure read-only verifiers for
//! `behavior/gui/setup_inspector_tabs_and_fixtures.feature`.

use super::dispatch_r3;
use crate::{
    driver::{
        GuiInspectorCoverageRequest as Req, SetupFixturePlateCapture, SetupFixturesCatalogCapture,
        SetupMultiPartCapture, SetupStockStepCapture, SetupWcsOrientationCapture,
        SetupWcsOriginStepCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        FixturePlateInspectorAction, MultiPartPlacementAction, RawStockModeChoice,
        SetupFixtureCrudAction, SetupWcsInspectorAction, WcsOriginSourceChoice,
        WorkholdingFixtureKind,
    },
    template::StepArgs,
    world::BddWorld,
};

fn last_stock_cap(world: &BddWorld) -> Result<&SetupStockStepCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .stock_steps
        .last()
        .ok_or_else(|| StepError::MissingState("stock_steps".to_string()))
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Raw Stock Modes, Carryover, Pure-2D & Standalone Undo ────────────────────────────────────
    reg.given(
        "the workspace contains a multi-setup project with an imported 3D solid model",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_stock_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareMultiSetupSolidWorkspace { suffix })?;
            w.gui_state.inspector_coverage.stock_steps.clear();
            Ok(())
        },
    );
    reg.given(
        "the workspace contains a Pure-2D project with no 3D solid model",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_pure2d_suffix", 100, 999);
            dispatch_r3(w, Req::PreparePure2dStockWorkspace { suffix })?;
            w.gui_state.inspector_coverage.stock_steps.clear();
            Ok(())
        },
    );
    reg.given(
        "stock carryover from Setup 1 has been enabled on Setup 2",
        |w| {
            dispatch_r3(w, Req::SetupStockEnableCarryoverOnly)?;
            w.gui_state.inspectors_modals.undo_hook = Some(undo_setup2_carryover);
            Ok(())
        },
    );
    reg.when_template(
        "I configure {mode:RawStockModeChoice} raw stock mode in the Setup Inspector",
        |w: &mut BddWorld, args: &StepArgs| {
            let mode: RawStockModeChoice = args.param("mode")?;
            dispatch_r3(w, Req::SetupStockConfigureMode { mode })
        },
    );
    reg.when("I enable stock carryover from Setup 1 on Setup 2", |w| {
        dispatch_r3(w, Req::SetupStockEnableCarryoverOnly)
    });
    reg.when(
        "I inspect Pure-2D raw stock views in the Setup Inspector",
        |w| dispatch_r3(w, Req::SetupStockInspectPure2d),
    );
    reg.then_template(
        "the Setup Inspector persists {mode:RawStockModeChoice} raw stock configuration with 0 exotic glyphs",
        |w: &mut BddWorld, args: &StepArgs| {
            verify_single_raw_stock_mode(last_stock_cap(w)?, args.param("mode")?)
        },
    );
    reg.then("Setup 2 links carryover to Setup 1", |w| {
        verify_setup2_carryover_linked(last_stock_cap(w)?)
    });
    reg.then(
        "the Setup Inspector displays a dirty-upstream warning",
        |w| verify_setup2_dirty_warning(last_stock_cap(w)?),
    );
    reg.then(
        "Pure-2D stock displays Sheet Thickness and Pure-2D Anchor controls",
        |w| verify_pure2d_stock_controls(last_stock_cap(w)?),
    );
    reg.then(
        "Setup 2 reverts to independent raw stock with no carryover link",
        |w| verify_stock_carryover_undo(last_stock_cap(w)?),
    );

    // ── WCS Orientation, Origin Modes, Target Bodies & Probed-Pin Datum ──────────────────────────
    reg.given(
        "the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_wcs_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix })?;
            w.gui_state.inspector_coverage.wcs_orientation = None;
            w.gui_state.inspector_coverage.wcs_origin_steps.clear();
            Ok(())
        },
    );
    reg.given(
        "Setup WCS Fine Z Rotation has been set to 15 degrees",
        |w| dispatch_r3(w, Req::SetupWcsSelectXyAndSetFineRot),
    );
    reg.when_param(
        "I perform WCS action {action:SetupWcsInspectorAction} in the Setup Inspector",
        |w, action: SetupWcsInspectorAction| {
            dispatch_r3(
                w,
                match action {
                    SetupWcsInspectorAction::ResetTargetBodies => Req::SetupWcsResetTargetBodies,
                    SetupWcsInspectorAction::MigrateLegacyPose => Req::SetupWcsMigrateLegacyPose,
                    SetupWcsInspectorAction::ClearLegacyPose => Req::SetupWcsClearLegacyPose,
                    SetupWcsInspectorAction::ApplyQuickPosePresets => {
                        Req::SetupWcsApplyQuickPosePresets
                    }
                    SetupWcsInspectorAction::SwitchG55ModelXyz => Req::SetupWcsSlotAndModelXyz,
                    SetupWcsInspectorAction::ConfigureSelectZx => Req::SetupWcsSelectZxMode,
                    SetupWcsInspectorAction::ConfigureSelectXyFineRot => {
                        Req::SetupWcsSelectXyAndSetFineRot
                    }
                    SetupWcsInspectorAction::ResetFineRot => Req::SetupWcsResetFineRot,
                },
            )
        },
    );
    reg.when_param(
        "I switch WCS origin source to {source:WcsOriginSourceChoice} in the Setup Inspector",
        |w: &mut BddWorld, source: WcsOriginSourceChoice| {
            dispatch_r3(w, Req::SetupWcsSwitchOriginSource { source })
        },
    );
    reg.then_param(
        "the Setup Inspector confirms WCS action {action:SetupWcsInspectorAction}",
        |w, action: SetupWcsInspectorAction| {
            let c = require_state!(w.gui_state.inspector_coverage.wcs_orientation.as_ref());
            match action {
                SetupWcsInspectorAction::ResetTargetBodies => verify_wcs_target_bodies_reset(c),
                SetupWcsInspectorAction::MigrateLegacyPose => verify_wcs_legacy_pose_migrated(c),
                SetupWcsInspectorAction::ClearLegacyPose => verify_wcs_legacy_pose_cleared(c),
                SetupWcsInspectorAction::ApplyQuickPosePresets => verify_wcs_quick_pose_presets(c),
                SetupWcsInspectorAction::SwitchG55ModelXyz => {
                    verify_wcs_slot_is_g55(c)?;
                    verify_wcs_model_xyz_flips_and_clocking(c)
                }
                SetupWcsInspectorAction::ConfigureSelectZx => {
                    verify_wcs_select_zx_mode(c)?;
                    verify_wcs_select_zx_ref_cleared(c)
                }
                SetupWcsInspectorAction::ConfigureSelectXyFineRot => {
                    verify_wcs_select_xy_active(c)?;
                    verify_wcs_fine_rot_is_15(c)
                }
                SetupWcsInspectorAction::ResetFineRot => verify_wcs_fine_rot_is_0(c),
            }
        },
    );
    reg.then_template(
        "the Setup Inspector activates {source:WcsOriginSourceChoice} WCS origin and applies its {expected:WcsOriginSourceChoice} datum controls",
        |w: &mut BddWorld, args: &StepArgs| {
            let source: WcsOriginSourceChoice = args.param("source")?;
            let expected: WcsOriginSourceChoice = args.param("expected")?;
            ensure_step!(
                source == expected,
                "mismatched WcsOriginSourceChoice: {source:?} != {expected:?}"
            );
            let obs = require_state!(w.gui_state.inspector_coverage.wcs_origin_steps.last());
            verify_single_wcs_origin_source(obs, source)
        },
    );

    // ── Workholding Fixtures Catalog, Visibility/CRUD, Rotary/Heights & Modular Fixture Plate ────
    reg.given(
        "the workspace contains an imported 3D solid model and a setup",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_fix_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareSingleSolidSetupWorkspace { suffix })?;
            w.gui_state.inspector_coverage.fixtures_catalog = None;
            w.gui_state.inspector_coverage.fixture_plate = None;
            Ok(())
        },
    );
    reg.given("the setup contains standard workholding fixtures", |w| {
        dispatch_r3(w, Req::SetupFixturesSeedStandard)
    });
    reg.given("the setup contains a duplicated workholding fixture", |w| {
        dispatch_r3(w, Req::SetupFixturesSeedStandard)?;
        dispatch_r3(w, Req::SetupFixturesDuplicateRow)
    });
    reg.given(
        "an SMW modular fixture plate has been added to the setup",
        |w| dispatch_r3(w, Req::SetupFixturePlateAddSmw),
    );
    reg.given(
        "an SMW modular fixture plate has a locating pin on an invalid checkerboard slot",
        |w| dispatch_r3(w, Req::SetupFixturePlateSeedInvalidPin),
    );
    reg.given("an SMW modular fixture plate has 2 locating pins", |w| {
        dispatch_r3(w, Req::SetupFixturePlateAddSmw)?;
        dispatch_r3(w, Req::SetupFixturePlateMountPinsAndRefDatum)
    });
    reg.given("an SMW modular fixture plate has 2 bolt-down clamps", |w| {
        dispatch_r3(w, Req::SetupFixturePlateAddSmw)?;
        dispatch_r3(w, Req::SetupFixturePlateMountRotateSnapClamps)
    });
    reg.when_template(
        "I configure the {fixture:WorkholdingFixtureKind} fixture family in the Setup Inspector",
        |w: &mut BddWorld, args: &StepArgs| {
            let fixture: WorkholdingFixtureKind = args.param("fixture")?;
            dispatch_r3(w, Req::SetupFixturesCatalogFamily { fixture })
        },
    );
    reg.when_param(
        "I perform setup fixture action {action:SetupFixtureCrudAction} in the Setup Inspector",
        |w, action: SetupFixtureCrudAction| {
            dispatch_r3(
                w,
                match action {
                    SetupFixtureCrudAction::ToggleDisplayAndAvoidance => {
                        Req::SetupFixturesToggleDisplayAndAvoidance
                    }
                    SetupFixtureCrudAction::DuplicateFixture => Req::SetupFixturesDuplicateRow,
                    SetupFixtureCrudAction::DeleteDuplicatedFixture => {
                        Req::SetupFixturesDeleteDuplicatedRow
                    }
                    SetupFixtureCrudAction::AlignRotaryTab => Req::SetupRotaryAlignControls,
                    SetupFixtureCrudAction::InspectHeightsTab => Req::SetupHeightsInspectTab,
                },
            )
        },
    );
    reg.when_param(
        "I perform modular fixture plate action {action:FixturePlateInspectorAction}",
        |w, action: FixturePlateInspectorAction| {
            dispatch_r3(
                w,
                match action {
                    FixturePlateInspectorAction::ConfigurePresetsAndGrid => {
                        Req::SetupFixturePlatePresetsAndGrid
                    }
                    FixturePlateInspectorAction::MountPinsAndDatum => {
                        Req::SetupFixturePlateMountPinsAndRefDatum
                    }
                    FixturePlateInspectorAction::SnapInvalidPin => {
                        Req::SetupFixturePlateSnapInvalidPin
                    }
                    FixturePlateInspectorAction::DeletePin2 => Req::SetupFixturePlateDeletePin2,
                    FixturePlateInspectorAction::MountRotateSnapClamps => {
                        Req::SetupFixturePlateMountRotateSnapClamps
                    }
                    FixturePlateInspectorAction::DeleteClamp2 => Req::SetupFixturePlateDeleteClamp2,
                },
            )
        },
    );
    reg.then_template(
        "the Setup Inspector renders {fixture:WorkholdingFixtureKind} controls and persists {expected:WorkholdingFixtureKind} fixture configuration",
        |w: &mut BddWorld, args: &StepArgs| {
            let fixture: WorkholdingFixtureKind = args.param("fixture")?;
            let expected: WorkholdingFixtureKind = args.param("expected")?;
            ensure_step!(
                fixture == expected,
                "mismatched WorkholdingFixtureKind: {fixture:?} != {expected:?}"
            );
            let cap = require_state!(w.gui_state.inspector_coverage.fixtures_catalog.as_ref());
            verify_fixture_catalog_family(cap, fixture)
        },
    );
    reg.then_param(
        "the Setup Inspector confirms setup fixture action {action:SetupFixtureCrudAction}",
        |w, action: SetupFixtureCrudAction| {
            let c = require_state!(w.gui_state.inspector_coverage.fixtures_catalog.as_ref());
            match action {
                SetupFixtureCrudAction::ToggleDisplayAndAvoidance => {
                    verify_fixture_visibility_toggled(c)?;
                    verify_fixture_rapid_avoid_toggled(c)
                }
                SetupFixtureCrudAction::DuplicateFixture => verify_fixture_count_increased(c),
                SetupFixtureCrudAction::DeleteDuplicatedFixture => {
                    verify_fixture_count_decreased(c)
                }
                SetupFixtureCrudAction::AlignRotaryTab => verify_setup_rotary_alignment(c),
                SetupFixtureCrudAction::InspectHeightsTab => verify_setup_heights_controls(c),
            }
        },
    );
    reg.then_param(
        "the modular fixture plate confirms {action:FixturePlateInspectorAction}",
        |w, action: FixturePlateInspectorAction| {
            let c = require_state!(w.gui_state.inspector_coverage.fixture_plate.as_ref());
            match action {
                FixturePlateInspectorAction::ConfigurePresetsAndGrid => {
                    verify_fixture_plate_presets(c)?;
                    verify_fixture_plate_grid_and_zref(c)
                }
                FixturePlateInspectorAction::MountPinsAndDatum => {
                    verify_fixture_plate_pin_count(c, 2)?;
                    verify_fixture_plate_pin2_ref_datum(c)
                }
                FixturePlateInspectorAction::SnapInvalidPin => {
                    verify_fixture_plate_slot_error_absent(c)
                }
                FixturePlateInspectorAction::DeletePin2 => verify_fixture_plate_pin_count(c, 1),
                FixturePlateInspectorAction::MountRotateSnapClamps => {
                    verify_fixture_plate_clamp_count(c, 2)?;
                    verify_fixture_plate_clamp_yaw_and_snap(c)
                }
                FixturePlateInspectorAction::DeleteClamp2 => verify_fixture_plate_clamp_count(c, 1),
            }
        },
    );

    // ── Multi-Part Placements Card ───────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains multiple imported 3D part models in the setup",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_mp_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareMultiPartSetupWorkspace { suffix })?;
            w.gui_state.inspector_coverage.multi_part = None;
            Ok(())
        },
    );
    reg.given("beta_cover has been excluded from the setup", |w| {
        dispatch_r3(w, Req::SetupMultiPartExcludeBeta)
    });
    reg.given(
        "the Move part placement gizmo is active in the Setup Inspector",
        |w| dispatch_r3(w, Req::SetupMultiPartGizmoMove),
    );
    reg.given(
        "per-part orientation presets have been applied to the active part",
        |w| dispatch_r3(w, Req::SetupMultiPartApplyPresets),
    );
    reg.when_param(
        "I perform multi-part placement action {action:MultiPartPlacementAction} in the Setup Inspector",
        |w, action: MultiPartPlacementAction| {
            dispatch_r3(
                w,
                match action {
                    MultiPartPlacementAction::ExcludeBeta => Req::SetupMultiPartExcludeBeta,
                    MultiPartPlacementAction::ReincludeBeta => Req::SetupMultiPartReincludeBeta,
                    MultiPartPlacementAction::ArrangeXy => Req::SetupMultiPartArrangeXy,
                    MultiPartPlacementAction::GizmoMove => Req::SetupMultiPartGizmoMove,
                    MultiPartPlacementAction::GizmoRotate => Req::SetupMultiPartGizmoRotate,
                    MultiPartPlacementAction::GizmoOff => Req::SetupMultiPartGizmoOff,
                    MultiPartPlacementAction::ApplyOrientationPresets => {
                        Req::SetupMultiPartApplyPresets
                    }
                    MultiPartPlacementAction::ResetPlacement => Req::SetupMultiPartResetPlacement,
                },
            )
        },
    );
    reg.then_param(
        "the Setup Inspector confirms multi-part placement action {action:MultiPartPlacementAction}",
        |w, action: MultiPartPlacementAction| {
            let c = require_state!(w.gui_state.inspector_coverage.multi_part.as_ref());
            match action {
                MultiPartPlacementAction::ExcludeBeta => {
                    verify_multipart_excluded_badge(c)?;
                    verify_multipart_beta_excluded(c)
                }
                MultiPartPlacementAction::ReincludeBeta => verify_multipart_all_included(c),
                MultiPartPlacementAction::ArrangeXy => verify_multipart_arranged_xy(c),
                MultiPartPlacementAction::GizmoMove => verify_multipart_gizmo_translate(c),
                MultiPartPlacementAction::GizmoRotate => verify_multipart_gizmo_rotate(c),
                MultiPartPlacementAction::GizmoOff => verify_multipart_gizmo_inactive(c),
                MultiPartPlacementAction::ApplyOrientationPresets => {
                    verify_multipart_presets_applied(c)
                }
                MultiPartPlacementAction::ResetPlacement => verify_multipart_placement_identity(c),
            }
        },
    );
}

fn undo_setup2_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let undone = app.undo_headless();
    let cleared = app.project().setups[1].carryover_from_setup_id.is_none();
    if let Some(last) = world.gui_state.inspector_coverage.stock_steps.last_mut() {
        last.undo_restored_stock = undone && cleared;
    }
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for a single raw stock mode configuration row.
pub fn verify_single_raw_stock_mode(
    cap: &SetupStockStepCapture,
    mode: RawStockModeChoice,
) -> Result<(), StepError> {
    ensure_step!(
        cap.mode == Some(mode) && cap.frames_audited >= 2,
        "raw stock mode {mode:?} capture mismatch or low frames: {cap:?}"
    );
    match mode {
        RawStockModeChoice::FixedBox => ensure_step!(
            cap.fixed_box_x_alignments_switched >= 3
                && cap.fixed_box_y_alignments_switched >= 3
                && cap.fixed_box_z_alignments_switched >= 3
                && cap.fixed_box_allowances_rendered,
            "fixed-box per-axis alignments incomplete: {cap:?}"
        ),
        RawStockModeChoice::RelativeCylinder | RawStockModeChoice::FixedCylinder => ensure_step!(
            cap.cylinder_mode_active && cap.cylinder_axes_switched >= 2,
            "{mode:?} cylinder axis/mode check failed: {cap:?}"
        ),
        RawStockModeChoice::RelativeBox => ensure_step!(
            cap.asymmetric_xy_toggled
                && cap.saw_rounding_toggled
                && cap.stock_orientation_cleared_shift,
            "relative-box margin/rounding/orientation check failed: {cap:?}"
        ),
    }
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_setup2_carryover_linked(cap: &SetupStockStepCapture) =>
        cap.carryover_linked_to_setup1 && cap.frames_audited >= 2,
        "Setup 2 carryover link check failed: {cap:?}";
    pub fn verify_setup2_dirty_warning(cap: &SetupStockStepCapture) =>
        cap.carryover_dirty_warning_visible && cap.frames_audited >= 2,
        "Setup 2 dirty-upstream warning check failed: {cap:?}";
    pub fn verify_pure2d_stock_controls(cap: &SetupStockStepCapture) =>
        cap.pure_2d_stock_rendered && cap.frames_audited >= 2,
        "Pure-2D stock controls check failed: {cap:?}";
    pub fn verify_stock_carryover_undo(cap: &SetupStockStepCapture) =>
        cap.carryover_enabled_on_setup2 && cap.undo_restored_stock,
        "stock carryover Undo verification failed: {cap:?}";

    pub fn verify_wcs_target_bodies_reset(orient: &SetupWcsOrientationCapture) =>
        orient.target_bodies_filtered_and_reset && orient.undo_recorded && orient.frames_audited >= 2,
        "WCS target bodies reset check failed: {orient:?}";
    pub fn verify_wcs_legacy_pose_migrated(orient: &SetupWcsOrientationCapture) =>
        orient.legacy_pose_migrated && orient.undo_recorded && orient.frames_audited >= 2,
        "WCS legacy pose migration check failed: {orient:?}";
    pub fn verify_wcs_legacy_pose_cleared(orient: &SetupWcsOrientationCapture) =>
        orient.legacy_pose_cleared_on_secondary && orient.undo_recorded && orient.frames_audited >= 2,
        "WCS legacy pose clear check failed: {orient:?}";
    pub fn verify_wcs_quick_pose_presets(orient: &SetupWcsOrientationCapture) =>
        orient.model_pose_presets_applied >= 5 && orient.undo_recorded && orient.frames_audited >= 2,
        "WCS quick pose presets check failed: {orient:?}";
    pub fn verify_wcs_slot_is_g55(orient: &SetupWcsOrientationCapture) =>
        orient.wcs_slot_changed && orient.undo_recorded && orient.frames_audited >= 2,
        "WCS slot G55 check failed: {orient:?}";
    pub fn verify_wcs_model_xyz_flips_and_clocking(orient: &SetupWcsOrientationCapture) =>
        orient.model_xyz_flipped_and_clocked && orient.undo_recorded && orient.frames_audited >= 2,
        "WCS Model XYZ flips/clocking check failed: {orient:?}";
    pub fn verify_wcs_select_zx_mode(orient: &SetupWcsOrientationCapture) =>
        orient.select_zx_mode_configured && orient.frames_audited >= 2,
        "WCS Select Z & X Axes verification failed: {orient:?}";
    pub fn verify_wcs_select_zx_ref_cleared(orient: &SetupWcsOrientationCapture) =>
        orient.select_zx_x_ref_cleared && orient.frames_audited >= 2,
        "WCS Select Z & X reference clear check failed: {orient:?}";
    pub fn verify_wcs_select_xy_active(orient: &SetupWcsOrientationCapture) =>
        orient.select_xy_plane_configured && orient.select_xy_plane_active && orient.frames_audited >= 2,
        "WCS Select XY Plane active check failed: {orient:?}";
    pub fn verify_wcs_fine_rot_is_15(orient: &SetupWcsOrientationCapture) =>
        (orient.fine_z_rot_deg - 15.0).abs() <= 1e-3 && orient.frames_audited >= 2,
        "expected Fine Z Rotation = 15 deg, got {:.3}: {orient:?}", orient.fine_z_rot_deg;
    pub fn verify_wcs_fine_rot_is_0(orient: &SetupWcsOrientationCapture) =>
        orient.fine_z_rot_reset && orient.fine_z_rot_deg.abs() <= 1e-3 && orient.frames_audited >= 2,
        "expected Fine Z Rotation reset to 0 deg, got {:.3}: {orient:?}", orient.fine_z_rot_deg;

    pub fn verify_fixture_visibility_toggled(cap: &SetupFixturesCatalogCapture) =>
        cap.visibility_toggled && cap.frames_audited >= 2,
        "fixture visibility toggle check failed: {cap:?}";
    pub fn verify_fixture_rapid_avoid_toggled(cap: &SetupFixturesCatalogCapture) =>
        cap.rapid_avoid_toggled && cap.frames_audited >= 2,
        "rapid fixture auto-avoidance toggle check failed: {cap:?}";
    pub fn verify_fixture_count_increased(cap: &SetupFixturesCatalogCapture) =>
        cap.fixture_count_after == cap.fixture_count_before + 1 && cap.frames_audited >= 2,
        "expected fixture count +1 ({} -> {}): {cap:?}", cap.fixture_count_before, cap.fixture_count_after;
    pub fn verify_fixture_count_decreased(cap: &SetupFixturesCatalogCapture) =>
        cap.fixture_count_after + 1 == cap.fixture_count_before && cap.frames_audited >= 2,
        "expected fixture count -1 ({} -> {}): {cap:?}", cap.fixture_count_before, cap.fixture_count_after;
    pub fn verify_setup_rotary_alignment(cap: &SetupFixturesCatalogCapture) =>
        cap.rotary_alignment_executed && cap.frames_audited >= 2,
        "Setup Rotary alignment verification failed: {cap:?}";
    pub fn verify_setup_heights_controls(cap: &SetupFixturesCatalogCapture) =>
        cap.heights_controls_rendered && cap.frames_audited >= 2,
        "Setup Heights controls verification failed: {cap:?}";

    pub fn verify_fixture_plate_presets(cap: &SetupFixturePlateCapture) =>
        cap.plate_added_via_menu && cap.presets_switched_count >= 3 && cap.frames_audited >= 2,
        "Modular fixture plate presets verification failed: {cap:?}";
    pub fn verify_fixture_plate_grid_and_zref(cap: &SetupFixturePlateCapture) =>
        cap.hole_pattern_and_zref_switched && cap.frames_audited >= 2,
        "Modular fixture plate hole pattern/Z-ref verification failed: {cap:?}";
    pub fn verify_fixture_plate_pin2_ref_datum(cap: &SetupFixturePlateCapture) =>
        cap.ref_datum_pin_switched && cap.frames_audited >= 2,
        "Pin 2 reference datum check failed: {cap:?}";
    pub fn verify_fixture_plate_slot_error_absent(cap: &SetupFixturePlateCapture) =>
        cap.slot_error_currently_absent && cap.frames_audited >= 2,
        "fixture plate slot error absence check failed: {cap:?}";
    pub fn verify_fixture_plate_clamp_yaw_and_snap(cap: &SetupFixturePlateCapture) =>
        cap.clamp_snapped_and_rotated && cap.frames_audited >= 2,
        "clamp yaw rotation & grid snap check failed: {cap:?}";

    pub fn verify_multipart_excluded_badge(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2 && cap.excluded_badge_rendered && cap.frames_audited >= 2,
        "Multi-part Excluded badge check failed: {cap:?}";
    pub fn verify_multipart_beta_excluded(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2 && cap.beta_currently_excluded && cap.frames_audited >= 2,
        "Multi-part beta_cover excluded check failed: {cap:?}";
    pub fn verify_multipart_all_included(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2 && cap.all_parts_currently_included && cap.frames_audited >= 2,
        "Multi-part all-included check failed: {cap:?}";
    pub fn verify_multipart_arranged_xy(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2 && cap.arranged_parts_in_xy && cap.frames_audited >= 2,
        "Multi-part XY arrange check failed: {cap:?}";
    pub fn verify_multipart_gizmo_translate(cap: &SetupMultiPartCapture) =>
        cap.gizmo_currently_enabled && cap.gizmo_mode_is_translate && cap.frames_audited >= 2,
        "Multi-part translate gizmo check failed: {cap:?}";
    pub fn verify_multipart_gizmo_rotate(cap: &SetupMultiPartCapture) =>
        cap.gizmo_currently_enabled && cap.gizmo_mode_is_rotate && cap.frames_audited >= 2,
        "Multi-part rotate gizmo check failed: {cap:?}";
    pub fn verify_multipart_gizmo_inactive(cap: &SetupMultiPartCapture) =>
        !cap.gizmo_currently_enabled && cap.frames_audited >= 2,
        "Multi-part inactive gizmo check failed: {cap:?}";
    pub fn verify_multipart_presets_applied(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2 && cap.part_orientation_presets_applied >= 4 && cap.frames_audited >= 2,
        "Multi-part orientation presets check failed: {cap:?}";
    pub fn verify_multipart_placement_identity(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2 && cap.part_placement_reset && cap.frames_audited >= 2,
        "Multi-part identity placement check failed: {cap:?}";
    #[cfg(test)]
    pub fn verify_setup_multipart_placements(cap: &SetupMultiPartCapture) =>
        cap.initial_part_count >= 2
            && cap.excluded_and_reincluded_part
            && cap.arranged_parts_in_xy
            && cap.gizmo_modes_cycled >= 3
            && cap.part_orientation_presets_applied >= 4
            && cap.part_placement_reset
            && cap.frames_audited >= 10,
        "Multi-part placements composite verification failed: {cap:?}";
}

define_multi_verifiers! {
    pub fn verify_single_wcs_origin_source(obs: &SetupWcsOriginStepCapture, source: WcsOriginSourceChoice) {
        obs.source == source && obs.mode_matched && obs.subcontrols_applied => "WCS origin {source:?} verification failed: {obs:?}";
        !(source == WcsOriginSourceChoice::FixtureDatumPin && !obs.probed_pin_callout_rendered) => "Fixture Datum Pin origin did not render probed-pin datum callout";
    }
}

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
    ensure_step!(
        ok && cap.frames_audited >= 2,
        "Setup Fixtures {fixture:?} verification failed: {cap:?}"
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_fixture_plate_pin_count(cap: &SetupFixturePlateCapture, expected: usize) => cap.current_pin_count == expected && cap.frames_audited >= 2, "expected {expected} locating pins on modular plate, got {}: {cap:?}",
        cap.current_pin_count;
    pub fn verify_fixture_plate_clamp_count(cap: &SetupFixturePlateCapture, expected: usize) => cap.current_clamp_count == expected && cap.frames_audited >= 2, "expected {expected} bolt-down clamps on modular plate, got {}: {cap:?}",
        cap.current_clamp_count;
}

// ── Composite Verifiers (retained for unit tests) ────────────────────────────────────────────────

#[cfg(test)]
pub fn verify_setup_stock_steps(steps: &[SetupStockStepCapture]) -> Result<(), StepError> {
    for mode in [
        RawStockModeChoice::FixedBox,
        RawStockModeChoice::RelativeCylinder,
        RawStockModeChoice::FixedCylinder,
        RawStockModeChoice::RelativeBox,
    ] {
        let s = require_step!(
            steps.iter().find(|s| s.mode == Some(mode)),
            "missing {mode:?} stock observation"
        );
        verify_single_raw_stock_mode(s, mode)?;
    }
    let rel = require_step!(
        steps
            .iter()
            .find(|s| s.mode == Some(RawStockModeChoice::RelativeBox)),
        "missing relative-box stock observation"
    );
    ensure_step!(
        rel.carryover_enabled_on_setup2 && rel.pure_2d_stock_rendered,
        "stock carryover / Pure-2D verification failed: {rel:?}"
    );
    verify_stock_carryover_undo(rel)?;
    let total_frames: usize = steps.iter().map(|s| s.frames_audited).sum();
    ensure_step!(
        total_frames >= 10,
        "expected >= 10 audited Stock tab frames, got {total_frames}"
    );
    Ok(())
}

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
    ensure_step!(
        orient.select_xy_plane_configured && orient.fine_z_rot_reset && orient.frames_audited >= 10,
        "WCS Select XY / Fine Z Rotation / frames check failed: {orient:?}"
    );
    for req_src in [
        WcsOriginSourceChoice::StockBox,
        WcsOriginSourceChoice::ModelBox,
        WcsOriginSourceChoice::CadFeature,
        WcsOriginSourceChoice::FixtureDatumPin,
    ] {
        let obs = require_step!(
            origins.iter().find(|o| o.source == req_src),
            "missing WCS origin observation for {req_src:?}"
        );
        verify_single_wcs_origin_source(obs, req_src)?;
    }
    Ok(())
}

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
    ensure_step!(
        cap.visibility_and_rapid_avoid_toggled
            && cap.duplicate_toggle_and_delete_worked
            && cap.rotary_and_heights_tabs_exercised
            && cap.frames_audited >= 10,
        "Setup Fixtures composite verification failed: {cap:?}"
    );
    Ok(())
}

#[cfg(test)]
pub fn verify_setup_fixture_plate(cap: &SetupFixturePlateCapture) -> Result<(), StepError> {
    verify_fixture_plate_presets(cap)?;
    verify_fixture_plate_grid_and_zref(cap)?;
    ensure_step!(
        cap.pins_added_count >= 2
            && cap.ref_datum_pin_switched
            && cap.slot_error_banner_rendered
            && cap.pin_snapped_to_valid_hole
            && cap.pin_deleted
            && cap.clamps_added_count >= 2
            && cap.clamp_snapped_and_rotated
            && cap.clamp_deleted
            && cap.frames_audited >= 10,
        "Modular fixture plate composite verification failed: {cap:?}"
    );
    Ok(())
}
