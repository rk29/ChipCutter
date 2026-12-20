//! Step bindings and pure read-only verifiers for
//! `behavior/gui/setup_inspector_tabs_and_fixtures.feature`.

use super::invoke_r3;
use crate::{
    driver::{
        GuiR3Outcome, GuiR3Request, SetupFixturePlateCapture, SetupFixturesCatalogCapture,
        SetupMultiPartCapture, SetupStockStepCapture, SetupWcsOrientationCapture,
        SetupWcsOriginStepCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{RawStockModeChoice, WcsOriginSourceChoice, WorkholdingFixtureCatalogParam},
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Raw Stock Modes, Carryover & Standalone Undo ─────────────────────────────────────────────
    reg.given(
        "the workspace contains a multi-setup project with an imported 3D solid model",
        given_multi_setup_solid_workspace,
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
        "I enable stock carryover from Setup 1 on Setup 2 and inspect Pure-2D stock views",
        when_configure_stock_carryover_and_pure2d,
    );
    reg.then_template(
        "the Setup Inspector persists {mode:RawStockModeChoice} raw stock configuration with 0 exotic glyphs",
        then_verify_single_raw_stock_mode,
    );
    reg.then(
        "Setup 2 links carryover with a dirty-upstream warning and Pure-2D stock displays Sheet Thickness and Pure-2D Anchor",
        then_verify_stock_carryover_and_pure2d,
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
    reg.when(
        "I reset target bodies, migrate and clear the legacy pose, and apply all 5 quick pose presets",
        when_wcs_bodies_and_legacy_pose,
    );
    reg.when(
        "I switch the WCS slot to G55 and invert spindle, invert table, and clock Model XYZ",
        when_wcs_slot_and_model_xyz,
    );
    reg.when(
        "I switch WCS orientation to Select Z and X Axes and flip, clock, and clear axis references",
        when_wcs_select_zx_mode,
    );
    reg.when(
        "I switch WCS orientation to Select XY Plane and edit and reset Fine Z Rotation",
        when_wcs_select_xy_and_fine_rot,
    );
    reg.when_param(
        "I switch WCS origin source to {source:WcsOriginSourceChoice} in the Setup Inspector and update its datum controls",
        when_wcs_switch_origin_source,
    );
    reg.then(
        "target bodies reset to all, legacy pose migrates and clears, and all 5 quick pose presets apply",
        then_verify_wcs_bodies_and_legacy_pose,
    );
    reg.then(
        "the setup work offset slot becomes G55 and Model XYZ flips and clocking apply",
        then_verify_wcs_slot_and_model_xyz,
    );
    reg.then(
        "Select Z and X Axes mode flips both axes, clocks X by 90 degrees, and clears the X reference",
        then_verify_wcs_select_zx_mode,
    );
    reg.then(
        "Select XY Plane orientation toggles spindle and clocking and Fine Z Rotation resets to 0 degrees",
        then_verify_wcs_select_xy_and_fine_rot,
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
    reg.when_template(
        "I add and configure the {fixture:WorkholdingFixtureCatalogParam} fixture family in the Setup Inspector",
        when_configure_fixture_catalog_family,
    );
    reg.when(
        "I toggle fixture visibility and rapid auto-avoidance and duplicate and delete fixtures in the Setup Inspector",
        when_configure_fixtures_visibility_and_crud,
    );
    reg.when(
        "I align WCS and cylindrical stock on the Setup Rotary tab and inspect the Setup Heights tab",
        when_configure_setup_rotary_and_heights,
    );
    reg.then_template(
        "the Setup Inspector renders {fixture:WorkholdingFixtureCatalogParam} controls and persists {expected:WorkholdingFixtureCatalogParam} fixture configuration",
        then_verify_fixture_catalog_family,
    );
    reg.then(
        "fixture visibility and rapid avoidance toggle and fixture duplication and deletion update the fixture count",
        then_verify_fixtures_visibility_and_crud,
    );
    reg.then(
        "Setup Rotary alignment buttons execute and Setup Heights displays clearance and retract controls",
        then_verify_setup_rotary_and_heights,
    );

    reg.when(
        "I add an SMW fixture plate, cycle 3 presets, and switch Hole Pattern and Top Z Ref",
        when_configure_fixture_plate_presets_and_grid,
    );
    reg.when(
        "I mount, snap, and delete dowel pins and bolt-down clamps on a modular fixture plate",
        when_configure_fixture_plate_pins_and_clamps,
    );
    reg.then(
        "the modular fixture plate is added, all 3 presets apply, and Hole Pattern and Top Z Ref update",
        then_verify_fixture_plate_presets_and_grid,
    );
    reg.then(
        "locating pins switch reference datum and snap off invalid slots while clamps rotate, snap, and delete",
        then_verify_fixture_plate_pins_and_clamps,
    );

    // ── Multi-Part Placements Card ───────────────────────────────────────────────────────────────
    reg.given(
        "the workspace contains multiple imported 3D part models in the setup",
        given_multipart_setup_workspace,
    );
    reg.when(
        "I toggle part inclusion and click Arrange Parts in XY in the Setup Inspector",
        when_configure_multipart_inclusion_and_arrange,
    );
    reg.when(
        "I cycle Move, Rotate, and Off placement gizmo modes and apply and reset 4 part orientation presets",
        when_configure_multipart_gizmo_and_presets,
    );
    reg.then(
        "excluding and re-including toggles the Excluded badge and XY arrangement separates part origins by over 10 mm",
        then_verify_multipart_inclusion_and_arrange,
    );
    reg.then(
        "all 3 gizmo modes cycle, all 4 orientation presets apply, and Reset restores identity placement",
        then_verify_multipart_gizmo_and_presets,
    );
}

// ── Given / When Implementations ─────────────────────────────────────────────────────────────────

fn given_multi_setup_solid_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_stock_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareMultiSetupSolidWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.stock_steps.clear();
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
    if let Some(last) = world.gui_state.inspectors_r3_p45.stock_steps.last_mut() {
        last.undo_restored_stock = undone && cleared;
    }
    Ok(())
}

fn given_setup2_stock_carryover_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupStockEnableCarryoverOnly)? {
        GuiR3Outcome::SetupStockStep(cap) => {
            world.gui_state.inspectors_r3_p45.stock_steps.push(cap);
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
    match invoke_r3(world, GuiR3Request::SetupStockConfigureMode { mode })? {
        GuiR3Outcome::SetupStockStep(cap) => {
            world.gui_state.inspectors_r3_p45.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for stock mode {mode:?}: {other:?}"
        ))),
    }
}

fn when_configure_stock_carryover_and_pure2d(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupStockCarryoverAndPure2d)? {
        GuiR3Outcome::SetupStockStep(cap) => {
            world.gui_state.inspectors_r3_p45.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for carryover & pure2d: {other:?}"
        ))),
    }
}

fn given_multibody_plate_legacy_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_wcs_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareMultiBodyPlateLegacyPoseWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.wcs_orientation = None;
    world.gui_state.inspectors_r3_p45.wcs_origin_steps.clear();
    Ok(())
}

fn dispatch_wcs_orient(world: &mut BddWorld, req: GuiR3Request) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiR3Outcome::SetupWcsOrientation(cap) => {
            world.gui_state.inspectors_r3_p45.wcs_orientation = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for WCS orientation: {other:?}"
        ))),
    }
}

fn when_wcs_bodies_and_legacy_pose(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiR3Request::SetupWcsBodiesAndLegacyPose)
}

fn when_wcs_slot_and_model_xyz(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiR3Request::SetupWcsSlotAndModelXyz)
}

fn when_wcs_select_zx_mode(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiR3Request::SetupWcsSelectZxMode)
}

fn when_wcs_select_xy_and_fine_rot(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_wcs_orient(world, GuiR3Request::SetupWcsSelectXyAndFineRot)
}

fn when_wcs_switch_origin_source(
    world: &mut BddWorld,
    source: WcsOriginSourceChoice,
) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupWcsSwitchOriginSource { source })? {
        GuiR3Outcome::SetupWcsOriginStep(cap) => {
            world.gui_state.inspectors_r3_p45.wcs_origin_steps.push(cap);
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
        GuiR3Request::PrepareSingleSolidSetupWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.fixtures_catalog = None;
    world.gui_state.inspectors_r3_p45.fixture_plate = None;
    Ok(())
}

fn when_configure_fixture_catalog_family(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fixture: WorkholdingFixtureCatalogParam = args.param("fixture")?;
    match invoke_r3(world, GuiR3Request::SetupFixturesCatalogFamily { fixture })? {
        GuiR3Outcome::SetupFixturesCatalog(cap) => {
            world.gui_state.inspectors_r3_p45.fixtures_catalog = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixture family {fixture:?}: {other:?}"
        ))),
    }
}

fn when_configure_fixtures_visibility_and_crud(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupFixturesVisibilityAndCrud)? {
        GuiR3Outcome::SetupFixturesCatalog(cap) => {
            world.gui_state.inspectors_r3_p45.fixtures_catalog = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixtures visibility/crud: {other:?}"
        ))),
    }
}

fn when_configure_setup_rotary_and_heights(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupRotaryAndHeightsTabs)? {
        GuiR3Outcome::SetupFixturesCatalog(cap) => {
            world.gui_state.inspectors_r3_p45.fixtures_catalog = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for setup rotary/heights: {other:?}"
        ))),
    }
}

fn when_configure_fixture_plate_presets_and_grid(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupFixturePlatePresetsAndGrid)? {
        GuiR3Outcome::SetupFixturePlate(cap) => {
            world.gui_state.inspectors_r3_p45.fixture_plate = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixture plate presets: {other:?}"
        ))),
    }
}

fn when_configure_fixture_plate_pins_and_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupFixturePlatePinsAndClamps)? {
        GuiR3Outcome::SetupFixturePlate(cap) => {
            world.gui_state.inspectors_r3_p45.fixture_plate = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixture plate pins/clamps: {other:?}"
        ))),
    }
}

fn given_multipart_setup_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_mp_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareMultiPartSetupWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.multi_part = None;
    Ok(())
}

fn when_configure_multipart_inclusion_and_arrange(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupMultiPartInclusionAndArrange)? {
        GuiR3Outcome::SetupMultiPart(cap) => {
            world.gui_state.inspectors_r3_p45.multi_part = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for multi-part inclusion/arrange: {other:?}"
        ))),
    }
}

fn when_configure_multipart_gizmo_and_presets(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupMultiPartGizmoAndPresets)? {
        GuiR3Outcome::SetupMultiPart(cap) => {
            world.gui_state.inspectors_r3_p45.multi_part = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for multi-part gizmo/presets: {other:?}"
        ))),
    }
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

/// Pure read-only verifier for Setup 2 stock carryover + Pure-2D stock rendering.
pub fn verify_stock_carryover_and_pure2d(cap: &SetupStockStepCapture) -> Result<(), StepError> {
    if !cap.carryover_enabled_on_setup2 || !cap.pure_2d_stock_rendered || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "stock carryover / Pure-2D verification failed: {cap:?}"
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
    verify_stock_carryover_and_pure2d(rel)?;
    verify_stock_carryover_undo(rel)?;
    let total_frames: usize = steps.iter().map(|s| s.frames_audited).sum();
    if total_frames < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 audited Stock tab frames, got {total_frames}"
        )));
    }
    Ok(())
}

fn then_verify_single_raw_stock_mode(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let mode: RawStockModeChoice = args.param("mode")?;
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .stock_steps
        .last()
        .ok_or_else(|| StepError::MissingState("stock_steps".to_string()))?;
    verify_single_raw_stock_mode(cap, mode)
}

fn then_verify_stock_carryover_and_pure2d(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .stock_steps
        .last()
        .ok_or_else(|| StepError::MissingState("stock_steps".to_string()))?;
    verify_stock_carryover_and_pure2d(cap)
}

fn then_verify_stock_carryover_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .stock_steps
        .last()
        .ok_or_else(|| StepError::MissingState("stock_steps".to_string()))?;
    verify_stock_carryover_undo(cap)
}

/// Pure read-only verifier for WCS target bodies, legacy pose migration/clear, and pose presets.
pub fn verify_wcs_bodies_and_legacy_pose(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.target_bodies_filtered_and_reset
        || !orient.legacy_pose_migrated
        || !orient.legacy_pose_cleared_on_secondary
        || orient.model_pose_presets_applied < 5
        || !orient.undo_recorded
        || orient.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "WCS target bodies / legacy pose / presets verification failed: {orient:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for WCS slot switch and Model XYZ flips/clocking.
pub fn verify_wcs_slot_and_model_xyz(orient: &SetupWcsOrientationCapture) -> Result<(), StepError> {
    if !orient.wcs_slot_changed
        || !orient.model_xyz_flipped_and_clocked
        || !orient.undo_recorded
        || orient.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "WCS slot / Model XYZ verification failed: {orient:?}"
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

/// Pure read-only verifier for Select XY Plane orientation mode & Fine Z Rotation reset.
pub fn verify_wcs_select_xy_and_fine_rot(
    orient: &SetupWcsOrientationCapture,
) -> Result<(), StepError> {
    if !orient.select_xy_plane_configured || !orient.fine_z_rot_reset || orient.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "WCS Select XY Plane / Fine Z Rotation verification failed: {orient:?}"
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
    verify_wcs_bodies_and_legacy_pose(orient)?;
    verify_wcs_slot_and_model_xyz(orient)?;
    verify_wcs_select_zx_mode(orient)?;
    verify_wcs_select_xy_and_fine_rot(orient)?;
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

fn then_verify_wcs_bodies_and_legacy_pose(world: &mut BddWorld) -> Result<(), StepError> {
    let orient = world
        .gui_state
        .inspectors_r3_p45
        .wcs_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wcs_orientation".to_string()))?;
    verify_wcs_bodies_and_legacy_pose(orient)
}

fn then_verify_wcs_slot_and_model_xyz(world: &mut BddWorld) -> Result<(), StepError> {
    let orient = world
        .gui_state
        .inspectors_r3_p45
        .wcs_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wcs_orientation".to_string()))?;
    verify_wcs_slot_and_model_xyz(orient)
}

fn then_verify_wcs_select_zx_mode(world: &mut BddWorld) -> Result<(), StepError> {
    let orient = world
        .gui_state
        .inspectors_r3_p45
        .wcs_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wcs_orientation".to_string()))?;
    verify_wcs_select_zx_mode(orient)
}

fn then_verify_wcs_select_xy_and_fine_rot(world: &mut BddWorld) -> Result<(), StepError> {
    let orient = world
        .gui_state
        .inspectors_r3_p45
        .wcs_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wcs_orientation".to_string()))?;
    verify_wcs_select_xy_and_fine_rot(orient)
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
        .inspectors_r3_p45
        .wcs_origin_steps
        .last()
        .ok_or_else(|| StepError::MissingState("wcs_origin_steps".to_string()))?;
    verify_single_wcs_origin_source(obs, source)
}

/// Pure read-only verifier for a single workholding fixture family outline row.
pub fn verify_fixture_catalog_family(
    cap: &SetupFixturesCatalogCapture,
    fixture: WorkholdingFixtureCatalogParam,
) -> Result<(), StepError> {
    let ok = match fixture {
        WorkholdingFixtureCatalogParam::Vise => cap.vise_presets_and_capacity_exercised,
        WorkholdingFixtureCatalogParam::VBlock => cap.vblock_configured_with_readout,
        WorkholdingFixtureCatalogParam::Parallels => cap.parallels_configured_with_readout,
        WorkholdingFixtureCatalogParam::Block123 => cap.block123_orientations_and_layouts_exercised,
        WorkholdingFixtureCatalogParam::StandardPrimitives => {
            cap.toe_clamp_spoilboard_keepouts_added
        }
        WorkholdingFixtureCatalogParam::RotaryModule => cap.rotary_module_configured_with_readout,
        WorkholdingFixtureCatalogParam::ImportedModel => cap.imported_model_fixture_rendered,
    };
    if !ok || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup Fixtures {fixture:?} verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for fixture visibility, rapid avoidance, and CRUD actions.
pub fn verify_fixtures_visibility_and_crud(
    cap: &SetupFixturesCatalogCapture,
) -> Result<(), StepError> {
    if !cap.visibility_and_rapid_avoid_toggled
        || !cap.duplicate_toggle_and_delete_worked
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Setup Fixtures visibility/CRUD verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Setup Rotary alignment buttons & Heights tab.
pub fn verify_setup_rotary_and_heights(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    if !cap.rotary_and_heights_tabs_exercised || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Setup Rotary/Heights tab verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_fixtures_catalog(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    for fam in [
        WorkholdingFixtureCatalogParam::Vise,
        WorkholdingFixtureCatalogParam::VBlock,
        WorkholdingFixtureCatalogParam::Parallels,
        WorkholdingFixtureCatalogParam::Block123,
        WorkholdingFixtureCatalogParam::StandardPrimitives,
        WorkholdingFixtureCatalogParam::RotaryModule,
        WorkholdingFixtureCatalogParam::ImportedModel,
    ] {
        verify_fixture_catalog_family(cap, fam)?;
    }
    verify_fixtures_visibility_and_crud(cap)?;
    verify_setup_rotary_and_heights(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Setup Fixtures frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_fixture_catalog_family(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fixture: WorkholdingFixtureCatalogParam = args.param("fixture")?;
    let expected: WorkholdingFixtureCatalogParam = args.param("expected")?;
    if fixture != expected {
        return Err(StepError::Assertion(format!(
            "mismatched WorkholdingFixtureCatalogParam: {fixture:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixtures_catalog
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixtures_catalog".to_string()))?;
    verify_fixture_catalog_family(cap, fixture)
}

fn then_verify_fixtures_visibility_and_crud(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixtures_catalog
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixtures_catalog".to_string()))?;
    verify_fixtures_visibility_and_crud(cap)
}

fn then_verify_setup_rotary_and_heights(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixtures_catalog
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixtures_catalog".to_string()))?;
    verify_setup_rotary_and_heights(cap)
}

/// Pure read-only verifier for modular fixture plate presets, hole pattern, and Z reference.
pub fn verify_fixture_plate_presets_and_grid(
    cap: &SetupFixturePlateCapture,
) -> Result<(), StepError> {
    if !cap.plate_added_via_menu
        || cap.presets_switched_count < 3
        || !cap.hole_pattern_and_zref_switched
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Modular fixture plate presets/grid verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for modular fixture plate locating pins & bolt-down clamps.
pub fn verify_fixture_plate_pins_and_clamps(
    cap: &SetupFixturePlateCapture,
) -> Result<(), StepError> {
    if !cap.plate_added_via_menu
        || cap.pins_added_count < 2
        || !cap.ref_datum_pin_switched
        || !cap.slot_error_banner_rendered
        || !cap.pin_snapped_to_valid_hole
        || !cap.pin_deleted
        || cap.clamps_added_count < 2
        || !cap.clamp_snapped_and_rotated
        || !cap.clamp_deleted
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Modular fixture plate pins/clamps verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_fixture_plate(cap: &SetupFixturePlateCapture) -> Result<(), StepError> {
    verify_fixture_plate_presets_and_grid(cap)?;
    verify_fixture_plate_pins_and_clamps(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Modular fixture plate frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_fixture_plate_presets_and_grid(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixture_plate
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_plate".to_string()))?;
    verify_fixture_plate_presets_and_grid(cap)
}

fn then_verify_fixture_plate_pins_and_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixture_plate
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_plate".to_string()))?;
    verify_fixture_plate_pins_and_clamps(cap)
}

/// Pure read-only verifier for multi-part inclusion toggle & XY arrangement.
pub fn verify_multipart_inclusion_and_arrange(
    cap: &SetupMultiPartCapture,
) -> Result<(), StepError> {
    if cap.initial_part_count < 2
        || !cap.excluded_and_reincluded_part
        || !cap.arranged_parts_in_xy
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Multi-part inclusion/XY arrange verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for multi-part 3D placement gizmo modes & orientation presets.
pub fn verify_multipart_gizmo_and_presets(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    if cap.initial_part_count < 2
        || cap.gizmo_modes_cycled < 3
        || cap.part_orientation_presets_applied < 4
        || !cap.part_placement_reset
        || cap.frames_audited < 2
    {
        return Err(StepError::Assertion(format!(
            "Multi-part gizmo/presets verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_multipart_placements(cap: &SetupMultiPartCapture) -> Result<(), StepError> {
    verify_multipart_inclusion_and_arrange(cap)?;
    verify_multipart_gizmo_and_presets(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Multi-part placements frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_multipart_inclusion_and_arrange(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .multi_part
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_part".to_string()))?;
    verify_multipart_inclusion_and_arrange(cap)
}

fn then_verify_multipart_gizmo_and_presets(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .multi_part
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_part".to_string()))?;
    verify_multipart_gizmo_and_presets(cap)
}
