//! Step bindings and pure the reusable step-library rule verifiers for
//! `behavior/gui/setup_inspector_tabs_and_fixtures.feature`.

use super::invoke_r3;
use crate::{
    driver::{
        GuiR3Outcome, GuiR3Request, SetupFixturePlateCapture, SetupFixturesCatalogCapture,
        SetupMultiPartCapture, SetupStockStepCapture, SetupWcsOrientationCapture,
        SetupWcsOriginStepCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{RawStockModeChoice, WcsOriginSourceChoice},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Scenario 1: Raw Stock Modes & Carryover ──────────────────────────────────────────────────
    reg.given(
        "the workspace contains a multi-setup project with an imported 3D solid model",
        given_multi_setup_solid_workspace,
    );
    reg.when_param(
        "I switch raw stock mode to {mode:RawStockModeChoice} in the Setup Inspector and configure per-axis fixed box alignment",
        when_stock_mode_fixed_box,
    );
    reg.when_param(
        "I switch raw stock mode to {mode:RawStockModeChoice} in the Setup Inspector and configure cylindrical bar options",
        when_stock_mode_cylinder,
    );
    reg.when_param(
        "I switch raw stock mode to {mode:RawStockModeChoice} in the Setup Inspector and toggle asymmetric margins, saw-blank rounding, stock orientation, and carryover",
        when_stock_mode_relative_and_carryover,
    );
    reg.then(
        "the Setup Inspector updates stock modes, fixed box alignment, cylindrical bar stock options, and carryover state cleanly",
        then_verify_setup_stock_tabs,
    );

    // ── Scenario 2: WCS Orientation, Origin Modes, Target Bodies & Probed-Pin Datum ──────────────
    reg.given(
        "the workspace contains a multi-body 3D solid model, a fixture plate with locating pins, and a legacy project pose",
        given_multibody_plate_legacy_workspace,
    );
    reg.when(
        "I filter target bodies, migrate the legacy pose, and switch WCS orientation modes with axis flips and clocking in the Setup Inspector",
        when_wcs_bodies_pose_and_orientation,
    );
    reg.when_param(
        "I switch WCS origin source to {source:WcsOriginSourceChoice} in the Setup Inspector and update its datum controls",
        when_wcs_switch_origin_source,
    );
    reg.then(
        "the Setup Inspector applies WCS orientation, origin anchors, legacy pose migration, and probed-pin datum callouts accurately",
        then_verify_setup_wcs_tabs,
    );

    // ── Scenario 3 & 4: Workholding Fixtures Catalog & Modular Fixture Plate ─────────────────────
    reg.given(
        "the workspace contains an imported 3D solid model and a setup",
        given_single_solid_setup_workspace,
    );
    reg.when(
        "I add, configure, duplicate, toggle, and remove vise, V-block, parallels, setup block, toe clamp, spoilboard, keep-out, and rotary fixtures in the Setup Inspector",
        when_configure_standard_and_catalog_fixtures,
    );
    reg.then(
        "every workholding fixture type renders its controls and resolved bounds and updates cleanly in the Setup Inspector",
        then_verify_setup_fixtures_catalog,
    );

    reg.when(
        "I add a modular fixture plate, switch plate presets, mount and snap locating pins and bolt-down clamps, and remove hardware in the Setup Inspector",
        when_configure_fixture_plate_hardware,
    );
    reg.then(
        "the modular fixture plate editor manages presets, reference datum pins, grid snapping, slot validation status, and hardware removal accurately",
        then_verify_setup_fixture_plate,
    );

    // ── Scenario 5: Multi-Part Placements Card ───────────────────────────────────────────────────
    reg.given(
        "the workspace contains multiple imported 3D part models in the setup",
        given_multipart_setup_workspace,
    );
    reg.when(
        "I toggle part inclusion, arrange parts in XY, switch 3D placement handle modes, and apply per-part orientation presets in the Setup Inspector",
        when_configure_multipart_placements,
    );
    reg.then(
        "the Setup Inspector updates individual part inclusion, XY arrangement, placement handle mode, and part transforms cleanly",
        then_verify_setup_multipart_placements,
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

fn when_stock_mode_fixed_box(
    world: &mut BddWorld,
    mode: RawStockModeChoice,
) -> Result<(), StepError> {
    if mode != RawStockModeChoice::FixedBox {
        return Err(StepError::Execution(format!(
            "expected fixed-box stock mode, got {mode:?}"
        )));
    }
    match invoke_r3(world, GuiR3Request::SetupStockConfigureFixedBox)? {
        GuiR3Outcome::SetupStockStep(cap) => {
            world.gui_state.inspectors_r3_p45.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixed-box stock: {other:?}"
        ))),
    }
}

fn when_stock_mode_cylinder(
    world: &mut BddWorld,
    mode: RawStockModeChoice,
) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupStockConfigureCylinder { mode })? {
        GuiR3Outcome::SetupStockStep(cap) => {
            world.gui_state.inspectors_r3_p45.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for cylinder stock: {other:?}"
        ))),
    }
}

fn when_stock_mode_relative_and_carryover(
    world: &mut BddWorld,
    mode: RawStockModeChoice,
) -> Result<(), StepError> {
    if mode != RawStockModeChoice::RelativeBox {
        return Err(StepError::Execution(format!(
            "expected relative-box stock mode, got {mode:?}"
        )));
    }
    match invoke_r3(world, GuiR3Request::SetupStockConfigureRelativeAndCarryover)? {
        GuiR3Outcome::SetupStockStep(cap) => {
            world.gui_state.inspectors_r3_p45.stock_steps.push(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for relative stock & carryover: {other:?}"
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

fn when_wcs_bodies_pose_and_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupWcsBodiesPoseAndOrientation)? {
        GuiR3Outcome::SetupWcsOrientation(cap) => {
            world.gui_state.inspectors_r3_p45.wcs_orientation = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for WCS orientation: {other:?}"
        ))),
    }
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

fn when_configure_standard_and_catalog_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupFixturesStandardAndCatalogCrud)? {
        GuiR3Outcome::SetupFixturesCatalog(cap) => {
            world.gui_state.inspectors_r3_p45.fixtures_catalog = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixtures catalog: {other:?}"
        ))),
    }
}

fn when_configure_fixture_plate_hardware(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupFixturePlateHardwareAndSnapping)? {
        GuiR3Outcome::SetupFixturePlate(cap) => {
            world.gui_state.inspectors_r3_p45.fixture_plate = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixture plate: {other:?}"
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

fn when_configure_multipart_placements(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::SetupMultiPartPlacementsAndGizmo)? {
        GuiR3Outcome::SetupMultiPart(cap) => {
            world.gui_state.inspectors_r3_p45.multi_part = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for multi-part placements: {other:?}"
        ))),
    }
}

// ── Pure the reusable step-library rule Verifiers (pub for negative assertion tests) ─────────────────────────────────────

/// Pure read-only verifier for Setup Inspector Stock tab (Fixed Box, Cylinders, Relative, Carryover).
pub fn verify_setup_stock_steps(steps: &[SetupStockStepCapture]) -> Result<(), StepError> {
    let fixed = steps
        .iter()
        .find(|s| s.mode == Some(RawStockModeChoice::FixedBox))
        .ok_or_else(|| StepError::Assertion("missing fixed-box stock observation".to_string()))?;
    if fixed.fixed_box_x_alignments_switched < 3
        || fixed.fixed_box_y_alignments_switched < 3
        || fixed.fixed_box_z_alignments_switched < 3
        || !fixed.fixed_box_allowances_rendered
    {
        return Err(StepError::Assertion(format!(
            "fixed-box per-axis alignments incomplete: x={}, y={}, z={}, allowances={}",
            fixed.fixed_box_x_alignments_switched,
            fixed.fixed_box_y_alignments_switched,
            fixed.fixed_box_z_alignments_switched,
            fixed.fixed_box_allowances_rendered
        )));
    }

    for cyl_mode in [
        RawStockModeChoice::RelativeCylinder,
        RawStockModeChoice::FixedCylinder,
    ] {
        let cyl = steps
            .iter()
            .find(|s| s.mode == Some(cyl_mode))
            .ok_or_else(|| StepError::Assertion(format!("missing {cyl_mode:?} observation")))?;
        if !cyl.cylinder_mode_active || cyl.cylinder_axes_switched < 2 {
            return Err(StepError::Assertion(format!(
                "{cyl_mode:?} failed axis/mode update: active={}, axes={}",
                cyl.cylinder_mode_active, cyl.cylinder_axes_switched
            )));
        }
    }

    let rel = steps
        .iter()
        .find(|s| s.mode == Some(RawStockModeChoice::RelativeBox))
        .ok_or_else(|| {
            StepError::Assertion("missing relative-box stock observation".to_string())
        })?;
    if !rel.asymmetric_xy_toggled
        || !rel.saw_rounding_toggled
        || !rel.stock_orientation_cleared_shift
        || !rel.carryover_enabled_on_setup2
        || !rel.pure_2d_stock_rendered
        || !rel.undo_restored_stock
    {
        return Err(StepError::Assertion(format!(
            "relative stock & carryover check failed: {rel:?}"
        )));
    }
    let total_frames: usize = steps.iter().map(|s| s.frames_audited).sum();
    if total_frames < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 audited Stock tab frames, got {total_frames}"
        )));
    }
    Ok(())
}

fn then_verify_setup_stock_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_setup_stock_steps(&world.gui_state.inspectors_r3_p45.stock_steps)
}

/// Pure read-only verifier for Setup Inspector WCS tab (Target Bodies, Pose, Orientation, Origins).
pub fn verify_setup_wcs_capture(
    orient: &SetupWcsOrientationCapture,
    origins: &[SetupWcsOriginStepCapture],
) -> Result<(), StepError> {
    if !orient.target_bodies_filtered_and_reset
        || !orient.legacy_pose_migrated
        || !orient.legacy_pose_cleared_on_secondary
        || orient.model_pose_presets_applied < 5
        || !orient.wcs_slot_changed
        || !orient.model_xyz_flipped_and_clocked
        || !orient.select_zx_mode_configured
        || !orient.select_xy_plane_configured
        || !orient.fine_z_rot_reset
        || !orient.undo_recorded
    {
        return Err(StepError::Assertion(format!(
            "WCS orientation/pose verification failed: {orient:?}"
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
        if !obs.mode_matched || !obs.subcontrols_applied {
            return Err(StepError::Assertion(format!(
                "WCS origin {req_src:?} failed: {obs:?}"
            )));
        }
        if req_src == WcsOriginSourceChoice::FixtureDatumPin && !obs.probed_pin_callout_rendered {
            return Err(StepError::Assertion(
                "Fixture Datum Pin origin did not render probed-pin datum callout".to_string(),
            ));
        }
    }
    if orient.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 audited WCS frames, got {}",
            orient.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_setup_wcs_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let orient = world
        .gui_state
        .inspectors_r3_p45
        .wcs_orientation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wcs_orientation".to_string()))?;
    verify_setup_wcs_capture(orient, &world.gui_state.inspectors_r3_p45.wcs_origin_steps)
}

/// Pure read-only verifier for Setup Inspector standard & catalog workholding fixtures.
pub fn verify_setup_fixtures_catalog(cap: &SetupFixturesCatalogCapture) -> Result<(), StepError> {
    if !cap.visibility_and_rapid_avoid_toggled
        || !cap.vise_presets_and_capacity_exercised
        || !cap.vblock_configured_with_readout
        || !cap.parallels_configured_with_readout
        || !cap.block123_orientations_and_layouts_exercised
        || !cap.toe_clamp_spoilboard_keepouts_added
        || !cap.rotary_module_configured_with_readout
        || !cap.imported_model_fixture_rendered
        || !cap.duplicate_toggle_and_delete_worked
        || !cap.rotary_and_heights_tabs_exercised
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Setup Fixtures catalog verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_setup_fixtures_catalog(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixtures_catalog
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixtures_catalog".to_string()))?;
    verify_setup_fixtures_catalog(cap)
}

/// Pure read-only verifier for Setup Inspector modular fixture plate editor.
pub fn verify_setup_fixture_plate(cap: &SetupFixturePlateCapture) -> Result<(), StepError> {
    if !cap.plate_added_via_menu
        || cap.presets_switched_count < 3
        || !cap.hole_pattern_and_zref_switched
        || cap.pins_added_count < 2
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
            "Modular fixture plate editor verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_setup_fixture_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .fixture_plate
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_plate".to_string()))?;
    verify_setup_fixture_plate(cap)
}

/// Pure read-only verifier for Setup Inspector multi-part placements card.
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
            "Multi-part placements verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_setup_multipart_placements(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .multi_part
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_part".to_string()))?;
    verify_setup_multipart_placements(cap)
}
