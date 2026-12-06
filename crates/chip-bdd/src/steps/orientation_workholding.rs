//! BDD step definitions for per-setup orientation, stock placement, and workholding:
//! - `behavior/setups/rotary_fixtures_and_plate_clamps.feature`
//! - `behavior/setups/per_setup_orientation_and_stock_placement.feature`

use chip_cam::{FixtureGridPattern, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation};
use chip_project::FlipAxis;

use crate::{
    driver::{
        DriverOrientedStockOutcome, DriverOrientedStockRequest, DriverPerSetupModelPoseOutcome,
        DriverPerSetupModelPoseRequest, DriverRotaryFixtureOutcome, DriverRotaryFixtureRequest,
        DriverSmwAliasClampsOutcome, DriverSmwAliasClampsRequest,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Mutable state for orientation, stock placement, and workholding scenarios.
#[derive(Debug, Default)]
pub struct OrientationWorkholdingState {
    pub rotary_req: Option<DriverRotaryFixtureRequest>,
    pub rotary_out: Option<DriverRotaryFixtureOutcome>,
    pub smw_req: Option<DriverSmwAliasClampsRequest>,
    pub smw_out: Option<DriverSmwAliasClampsOutcome>,
    pub model_pose_req: Option<DriverPerSetupModelPoseRequest>,
    pub model_pose_out: Option<DriverPerSetupModelPoseOutcome>,
    pub oriented_stock_req: Option<DriverOrientedStockRequest>,
    pub oriented_stock_out: Option<DriverOrientedStockOutcome>,
}

/// Registers canonical step bindings for orientation, stock placement, and workholding scenarios.
pub fn register(reg: &mut StepRegistry) {
    // ── rotary_fixtures_and_plate_clamps.feature ──
    reg.given(
        "a 4th-axis rotary setup with cylindrical stock and a built-in rotary machine profile",
        given_rotary_setup_for_module_fixture,
    );
    reg.when(
        "I add a built-in 4th-axis rotary module fixture with configurable jaw chuck and tailstock and test a toolpath encroaching into the rotary assembly",
        when_add_rotary_fixture_and_test_collisions,
    );
    reg.then(
        "the rotary module fixture resolves headstock, chuck, and tailstock keep-out geometry with four-jaw and three-jaw options",
        then_rotary_fixture_resolves_geometry_and_jaws,
    );
    reg.then(
        "simulation catches fixture collisions against the rotary assembly while safe-clearance operations finish with zero collisions",
        then_rotary_sim_catches_encroaching_and_passes_safe,
    );

    reg.given(
        "a part mounted on raw stock ready for a metric modular fixture plate flip setup",
        given_part_for_metric_plate_flip,
    );
    reg.when(
        "I inspect the default metric modular fixture plate grid, resolve the Makera Z1 machine alias, and run the modular plate flip wizard with two clamps",
        when_inspect_smw_resolve_alias_and_run_plate_wizard,
    );
    reg.then(
        "the metric modular fixture plate defaults to a staggered combined hole grid and the Makera Z1 alias resolves cleanly to the Makera Z1 profile",
        then_smw_staggered_and_makera_z1_alias_resolved,
    );
    reg.then(
        "the two generated low-profile clamps are positioned on opposing ends or sides of the workpiece with zero fixture collisions",
        then_two_clamps_oppose_with_zero_collisions,
    );

    // ── per_setup_orientation_and_stock_placement.feature ──
    reg.given(
        "a two-setup project sharing one 3D part model with stock carryover from Setup 1 to Setup 2",
        given_two_setup_shared_model_carryover,
    );
    reg.when(
        "I orient and position the part independently in Setup 1 and Setup 2 using arbitrary axis-angle rotation, direct Euler angles, and linear placement, simulate both setups, and invoke Undo",
        when_orient_two_setups_simulate_and_undo,
    );
    reg.then(
        "Setup 1 and Setup 2 resolve independent part bounds without altering each other, two-setup volumetric carryover completes with zero crashes or gouges, and Undo restores the prior pose",
        then_two_setups_independent_carryover_clean_and_undo_restored,
    );

    reg.given(
        "a setup with a 3D part model and raw stock ready for arbitrary orientation and placement",
        given_setup_ready_for_oriented_stock,
    );
    reg.when(
        "I rotate and translate the raw stock with an out-of-plane tilt, generate and simulate facing and 3D roughing toolpaths, and save and reload the project file",
        when_rotate_translate_stock_simulate_and_roundtrip,
    );
    reg.then(
        "tilted stock automatically selects volumetric stock simulation, facing and roughing clear the oriented blank with zero rapid crashes or gouges, and the reloaded project preserves the exact stock pose",
        then_tilted_stock_promotes_volumetric_clears_and_persists,
    );
}

// ── Scenario 1: 4th-axis rotary module fixtures ──────────────────────────────────────────────────

fn given_rotary_setup_for_module_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let preset = *world
        .rng
        .pick(
            "rotary_fixture_preset",
            &[
                RotaryFixturePreset::CarveraAir4thAxis,
                RotaryFixturePreset::MakeraZ14thAxis,
            ],
        )
        .ok_or_else(|| StepError::Execution("pick rotary fixture preset".to_string()))?;
    let chuck_kind = *world
        .rng
        .pick(
            "rotary_fixture_chuck",
            &[RotaryChuckKind::FourJaw, RotaryChuckKind::ThreeJaw],
        )
        .ok_or_else(|| StepError::Execution("pick rotary chuck kind".to_string()))?;
    let jaw_orientation = *world
        .rng
        .pick(
            "rotary_fixture_jaws",
            &[RotaryJawOrientation::Reverse, RotaryJawOrientation::Forward],
        )
        .ok_or_else(|| StepError::Execution("pick rotary jaw orientation".to_string()))?;
    let stock_diameter_mm = world
        .rng
        .f64_step("rotary_fixture_stock_dia_mm", 46.0, 52.0, 2.0);
    let stock_length_mm = world
        .rng
        .f64_step("rotary_fixture_stock_len_mm", 100.0, 120.0, 5.0);

    world.orientation_workholding.rotary_req = Some(DriverRotaryFixtureRequest {
        preset,
        chuck_kind,
        jaw_orientation,
        include_tailstock: true,
        stock_diameter_mm,
        stock_length_mm,
    });
    Ok(())
}

fn when_add_rotary_fixture_and_test_collisions(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .rotary_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing rotary fixture request".to_string()))?;
    let out = world.driver.exercise_rotary_module_fixture(&req)?;
    world.mark_driver_exercised();
    world.orientation_workholding.rotary_out = Some(out);
    Ok(())
}

pub(crate) fn verify_rotary_fixture_geometry(
    req: &DriverRotaryFixtureRequest,
    out: &DriverRotaryFixtureOutcome,
) -> Result<(), StepError> {
    if !out.default_chuck_is_four_jaw {
        return Err(StepError::Assertion(
            "Carvera Air and Makera Z1 rotary presets must default to 4-jaw chuck".to_string(),
        ));
    }
    if out.applied_chuck_kind != req.chuck_kind {
        return Err(StepError::Assertion(format!(
            "applied chuck kind {:?} != requested {:?}",
            out.applied_chuck_kind, req.chuck_kind
        )));
    }
    if out.applied_jaw_orientation != req.jaw_orientation {
        return Err(StepError::Assertion(format!(
            "applied jaw orientation {:?} != requested {:?}",
            out.applied_jaw_orientation, req.jaw_orientation
        )));
    }
    if out.has_tailstock != req.include_tailstock {
        return Err(StepError::Assertion(format!(
            "tailstock flag {} != requested {}",
            out.has_tailstock, req.include_tailstock
        )));
    }
    if out.resolved_triangle_count < 24 {
        return Err(StepError::Assertion(format!(
            "expected substantial rotary module mesh triangles, got {}",
            out.resolved_triangle_count
        )));
    }
    if out.resolved_span_u_mm <= req.stock_length_mm + 40.0 {
        return Err(StepError::Assertion(format!(
            "rotary module assembly U span ({:.2} mm) must extend past both chuck and tailstock ends of {:.2} mm stock",
            out.resolved_span_u_mm, req.stock_length_mm
        )));
    }
    Ok(())
}

pub(crate) fn verify_rotary_fixture_collisions(
    out: &DriverRotaryFixtureOutcome,
) -> Result<(), StepError> {
    if out.encroaching_fixture_collisions == 0 {
        return Err(StepError::Assertion(
            "expected encroaching pass into rotary chuck/headstock to trigger >= 1 FixtureCollision"
                .to_string(),
        ));
    }
    if out.safe_fixture_collisions != 0 {
        return Err(StepError::Assertion(format!(
            "expected safe-clearance rotary pass to have 0 FixtureCollisions, got {}",
            out.safe_fixture_collisions
        )));
    }
    Ok(())
}

fn then_rotary_fixture_resolves_geometry_and_jaws(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .rotary_req
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rotary_req".to_string()))?;
    let out = world
        .orientation_workholding
        .rotary_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rotary_out".to_string()))?;
    verify_rotary_fixture_geometry(req, out)
}

fn then_rotary_sim_catches_encroaching_and_passes_safe(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let out = world
        .orientation_workholding
        .rotary_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rotary_out".to_string()))?;
    verify_rotary_fixture_collisions(out)
}

// ── Scenario 2: SMW 20mm Staggered + Makera Z1 Alias + Opposing Clamps ──────────────────────────

fn given_part_for_metric_plate_flip(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("smw_flip_part_x_mm", 56.0, 72.0, 4.0);
    let ly = world.rng.f64_step("smw_flip_part_y_mm", 36.0, 48.0, 4.0);
    let lz = world.rng.f64_step("smw_flip_part_z_mm", 10.0, 14.0, 2.0);
    let flip_axis = *world
        .rng
        .pick("smw_flip_axis", &[FlipAxis::XAxis, FlipAxis::YAxis])
        .ok_or_else(|| StepError::Execution("pick flip axis".to_string()))?;

    world.orientation_workholding.smw_req = Some(DriverSmwAliasClampsRequest {
        part_size_xyz_mm: [lx, ly, lz],
        flip_axis,
    });
    Ok(())
}

fn when_inspect_smw_resolve_alias_and_run_plate_wizard(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .smw_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing smw_req".to_string()))?;
    let out = world
        .driver
        .exercise_smw_plate_alias_and_opposing_clamps(&req)?;
    world.mark_driver_exercised();
    world.orientation_workholding.smw_out = Some(out);
    Ok(())
}

pub(crate) fn verify_smw_default_and_alias(
    out: &DriverSmwAliasClampsOutcome,
) -> Result<(), StepError> {
    if out.smw_default_pattern != FixtureGridPattern::StaggeredCombined {
        return Err(StepError::Assertion(format!(
            "SMW 20mm default hole pattern must be StaggeredCombined, got {:?}",
            out.smw_default_pattern
        )));
    }
    if out.alias_resolved_id != "carvera-z1" {
        return Err(StepError::Assertion(format!(
            "alias 'makera-z1' must resolve to canonical ID 'carvera-z1', got '{}'",
            out.alias_resolved_id
        )));
    }
    if out.alias_resolved_name != "Makera Z1" {
        return Err(StepError::Assertion(format!(
            "canonical 'carvera-z1' display name must be 'Makera Z1', got '{}'",
            out.alias_resolved_name
        )));
    }
    Ok(())
}

pub(crate) fn verify_opposing_clamps_and_clean_sim(
    out: &DriverSmwAliasClampsOutcome,
) -> Result<(), StepError> {
    if out.clamp_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 balanced clamps, got {}",
            out.clamp_count
        )));
    }
    if out.clamp_inward_dot >= -0.5 {
        return Err(StepError::Assertion(format!(
            "2 clamps must oppose each other (inward unit dot < -0.5), got {:.3}",
            out.clamp_inward_dot
        )));
    }
    if out.sim_fixture_collisions != 0 || out.sim_rapid_crashes != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 fixture collisions and 0 rapid crashes, got fixtures={} rapids={}",
            out.sim_fixture_collisions, out.sim_rapid_crashes
        )));
    }
    Ok(())
}

fn then_smw_staggered_and_makera_z1_alias_resolved(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .orientation_workholding
        .smw_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing smw_out".to_string()))?;
    verify_smw_default_and_alias(out)
}

fn then_two_clamps_oppose_with_zero_collisions(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .orientation_workholding
        .smw_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing smw_out".to_string()))?;
    verify_opposing_clamps_and_clean_sim(out)
}

// ── Scenario 3: Per-Setup Model Pose + Carryover + Undo ──────────────────────────────────────────

fn given_two_setup_shared_model_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("setup_pose_part_x_mm", 44.0, 56.0, 4.0);
    let ly = world.rng.f64_step("setup_pose_part_y_mm", 26.0, 34.0, 4.0);
    let lz = world.rng.f64_step("setup_pose_part_z_mm", 10.0, 14.0, 2.0);
    // Setup 1 rotates around Z by a non-trivial angle (+90 deg swaps X and Y bounds cleanly!)
    let setup1_angle_deg = *world
        .rng
        .pick("setup_pose_s1_angle_deg", &[90.0_f64, -90.0])
        .ok_or_else(|| StepError::Execution("pick setup 1 angle".to_string()))?;
    let s1_tx = world.rng.f64_step("setup_pose_s1_tx_mm", -10.0, 10.0, 5.0);
    let s1_ty = world.rng.f64_step("setup_pose_s1_ty_mm", -8.0, 8.0, 4.0);
    let s2_tx = world.rng.f64_step("setup_pose_s2_tx_mm", -6.0, 6.0, 3.0);

    world.orientation_workholding.model_pose_req = Some(DriverPerSetupModelPoseRequest {
        part_size_xyz_mm: [lx, ly, lz],
        setup1_axis: [0.0, 0.0, 1.0],
        setup1_angle_deg,
        setup1_translate_mm: [s1_tx, s1_ty, 0.0],
        // Setup 2 flips 180 deg around X (Op 2 underside) without swapping X/Y extents!
        setup2_euler_deg: [180.0, 0.0, 0.0],
        setup2_translate_mm: [s2_tx, 0.0, 0.0],
    });
    Ok(())
}

fn when_orient_two_setups_simulate_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .model_pose_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing model_pose_req".to_string()))?;
    let out = world
        .driver
        .exercise_per_setup_model_pose_carryover_and_undo(&req)?;
    world.mark_driver_exercised();
    world.orientation_workholding.model_pose_out = Some(out);
    Ok(())
}

pub(crate) fn verify_per_setup_model_pose_outcome(
    req: &DriverPerSetupModelPoseRequest,
    out: &DriverPerSetupModelPoseOutcome,
) -> Result<(), StepError> {
    let [lx, ly, lz] = req.part_size_xyz_mm;
    if !out.setup1_pose_unchanged_after_setup2_edit {
        return Err(StepError::Assertion(
            "editing Setup 2 model pose must not mutate Setup 1 model pose".to_string(),
        ));
    }
    if out.setup1_pose_applied.is_identity() || out.setup2_pose_applied.is_identity() {
        return Err(StepError::Assertion(
            "expected non-identity independent model poses on Setup 1 and Setup 2".to_string(),
        ));
    }
    // Setup 1 rotated ±90 deg about Z -> X/Y bounds swap (`ly × lx × lz`)
    if (out.setup1_model_aabb_size[0] - ly).abs() > 0.2
        || (out.setup1_model_aabb_size[1] - lx).abs() > 0.2
        || (out.setup1_model_aabb_size[2] - lz).abs() > 0.2
    {
        return Err(StepError::Assertion(format!(
            "Setup 1 bounds {:?} do not match ±90 deg Z-rotated part ({ly} x {lx} x {lz})",
            out.setup1_model_aabb_size
        )));
    }
    // Setup 2 flipped 180 deg about X -> X/Y/Z extents remain (`lx × ly × lz`)
    if (out.setup2_model_aabb_size[0] - lx).abs() > 0.2
        || (out.setup2_model_aabb_size[1] - ly).abs() > 0.2
        || (out.setup2_model_aabb_size[2] - lz).abs() > 0.2
    {
        return Err(StepError::Assertion(format!(
            "Setup 2 bounds {:?} do not match 180 deg X-flipped part ({lx} x {ly} x {lz})",
            out.setup2_model_aabb_size
        )));
    }
    if out.carryover_from_setup1.is_none() {
        return Err(StepError::Assertion(
            "expected Setup 2 simulation to carry over remaining stock from Setup 1".to_string(),
        ));
    }
    if out.setup1_removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "expected Setup 1 facing to remove material, got {:.2} mm^3",
            out.setup1_removed_volume_mm3
        )));
    }
    if out.setup2_starting_volume_mm3 >= out.setup2_initial_volume_mm3 - 0.5 {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 starting stock ({:.2}) < uncut initial stock ({:.2})",
            out.setup2_starting_volume_mm3, out.setup2_initial_volume_mm3
        )));
    }
    if out.total_critical_errors != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 critical simulation errors across posed Setup 1 & 2, got {}",
            out.total_critical_errors
        )));
    }
    if !out.pose_restored_after_undo {
        return Err(StepError::Assertion(
            "Undo/revert must restore Setup 2 prior pose without disturbing Setup 1".to_string(),
        ));
    }
    Ok(())
}

fn then_two_setups_independent_carryover_clean_and_undo_restored(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .model_pose_req
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing model_pose_req".to_string()))?;
    let out = world
        .orientation_workholding
        .model_pose_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing model_pose_out".to_string()))?;
    verify_per_setup_model_pose_outcome(req, out)
}

// ── Scenario 4: Arbitrary Oriented/Tilted Stock + Volumetric Promotion + Round-Trip ──────────────

fn given_setup_ready_for_oriented_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world
        .rng
        .f64_step("oriented_stock_part_x_mm", 34.0, 42.0, 4.0);
    let ly = world
        .rng
        .f64_step("oriented_stock_part_y_mm", 24.0, 32.0, 4.0);
    let lz = world
        .rng
        .f64_step("oriented_stock_part_z_mm", 10.0, 14.0, 2.0);
    let tilt_rx_deg = world.rng.f64_step("oriented_stock_rx_deg", 5.0, 11.0, 2.0);
    let tilt_ry_deg = world.rng.f64_step("oriented_stock_ry_deg", -4.0, 4.0, 2.0);
    let yaw_rz_deg = world.rng.f64_step("oriented_stock_rz_deg", 10.0, 25.0, 5.0);
    let tx = world.rng.f64_step("oriented_stock_tx_mm", -2.0, 2.0, 1.0);
    let ty = world.rng.f64_step("oriented_stock_ty_mm", -2.0, 2.0, 1.0);
    let tz = world.rng.f64_step("oriented_stock_tz_mm", 0.5, 2.0, 0.5);

    world.orientation_workholding.oriented_stock_req = Some(DriverOrientedStockRequest {
        part_size_xyz_mm: [lx, ly, lz],
        tilt_rx_deg,
        tilt_ry_deg,
        yaw_rz_deg,
        translate_mm: [tx, ty, tz],
        stock_margin_xy_mm: 12.0,
        stock_margin_top_mm: 6.0,
        stock_margin_bottom_mm: 6.0,
    });
    Ok(())
}

fn when_rotate_translate_stock_simulate_and_roundtrip(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .oriented_stock_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing oriented_stock_req".to_string()))?;
    let out = world
        .driver
        .exercise_oriented_stock_volumetric_sim_and_roundtrip(&req)?;
    world.mark_driver_exercised();
    world.orientation_workholding.oriented_stock_out = Some(out);
    Ok(())
}

pub(crate) fn verify_oriented_stock_outcome(
    req: &DriverOrientedStockRequest,
    out: &DriverOrientedStockOutcome,
) -> Result<(), StepError> {
    if !out.requires_volumetric_sim {
        return Err(StepError::Assertion(
            "tilted stock must mark Setup::requires_volumetric_sim() == true".to_string(),
        ));
    }
    if out.sim_stock_kind != "tri_dexel" {
        return Err(StepError::Assertion(format!(
            "tilted stock must auto-promote simulation to volumetric 'tri_dexel', got '{}'",
            out.sim_stock_kind
        )));
    }
    if !out.facing_and_roughing_generated {
        return Err(StepError::Assertion(
            "expected Facing and 3D Adaptive roughing operations to generate cleanly".to_string(),
        ));
    }
    if out.removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "expected positive stock removal on oriented blank, got {:.2} mm^3",
            out.removed_volume_mm3
        )));
    }
    if out.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 rapid crashes / gouges on oriented blank, got {} critical errors",
            out.critical_error_count
        )));
    }
    let expected_rot = [req.tilt_rx_deg, req.tilt_ry_deg, req.yaw_rz_deg];
    for i in 0..3 {
        if (out.reloaded_stock_transform.rotate_deg[i] - expected_rot[i]).abs() > 1e-4 {
            return Err(StepError::Assertion(format!(
                "reloaded stock_transform.rotate_deg[{i}] = {} != {}",
                out.reloaded_stock_transform.rotate_deg[i], expected_rot[i]
            )));
        }
        if (out.reloaded_stock_transform.translate_mm[i] - req.translate_mm[i]).abs() > 1e-4 {
            return Err(StepError::Assertion(format!(
                "reloaded stock_transform.translate_mm[{i}] = {} != {}",
                out.reloaded_stock_transform.translate_mm[i], req.translate_mm[i]
            )));
        }
    }
    Ok(())
}

fn then_tilted_stock_promotes_volumetric_clears_and_persists(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .oriented_stock_req
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing oriented_stock_req".to_string()))?;
    let out = world
        .orientation_workholding
        .oriented_stock_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing oriented_stock_out".to_string()))?;
    verify_oriented_stock_outcome(req, out)
}

#[cfg(test)]
mod tests {
    use chip_cam::{SetupModelTransform, StockTransform};

    use super::*;

    #[test]
    fn negative_assertions_reject_broken_orientation_workholding_outcomes() {
        // 1. Rotary fixture verifier rejects missed encroaching collision
        let rot_bad = DriverRotaryFixtureOutcome {
            default_chuck_is_four_jaw: true,
            applied_chuck_kind: RotaryChuckKind::FourJaw,
            applied_jaw_orientation: RotaryJawOrientation::Reverse,
            has_tailstock: true,
            resolved_triangle_count: 100,
            resolved_span_u_mm: 180.0,
            encroaching_fixture_collisions: 0,
            safe_fixture_collisions: 0,
        };
        assert!(verify_rotary_fixture_collisions(&rot_bad).is_err());

        // 2. Opposing clamps verifier rejects same-side clamps (dot > -0.5)
        let smw_bad = DriverSmwAliasClampsOutcome {
            smw_default_pattern: FixtureGridPattern::StaggeredCombined,
            alias_resolved_id: "carvera-z1".to_string(),
            alias_resolved_name: "Makera Z1".to_string(),
            clamp_count: 2,
            clamp_inward_dot: 0.95,
            sim_fixture_collisions: 0,
            sim_rapid_crashes: 0,
        };
        assert!(verify_opposing_clamps_and_clean_sim(&smw_bad).is_err());

        // 3. Per-setup model pose verifier rejects Setup 1 mutation
        let pose_req = DriverPerSetupModelPoseRequest {
            part_size_xyz_mm: [50.0, 30.0, 12.0],
            setup1_axis: [0.0, 0.0, 1.0],
            setup1_angle_deg: 90.0,
            setup1_translate_mm: [0.0; 3],
            setup2_euler_deg: [180.0, 0.0, 0.0],
            setup2_translate_mm: [0.0; 3],
        };
        let pose_bad = DriverPerSetupModelPoseOutcome {
            setup1_model_aabb_size: [30.0, 50.0, 12.0],
            setup2_model_aabb_size: [50.0, 30.0, 12.0],
            setup1_pose_unchanged_after_setup2_edit: false,
            setup1_pose_applied: SetupModelTransform::with_euler_deg([0.0, 0.0, 90.0], [0.0; 3]),
            setup2_pose_applied: SetupModelTransform::with_euler_deg([180.0, 0.0, 0.0], [0.0; 3]),
            carryover_from_setup1: Some("setup_1".to_string()),
            setup1_removed_volume_mm3: 100.0,
            setup2_starting_volume_mm3: 900.0,
            setup2_initial_volume_mm3: 1000.0,
            total_critical_errors: 0,
            pose_restored_after_undo: true,
        };
        assert!(verify_per_setup_model_pose_outcome(&pose_req, &pose_bad).is_err());

        // 4. Oriented stock verifier rejects heightfield instead of tri_dexel
        let stk_req = DriverOrientedStockRequest {
            part_size_xyz_mm: [40.0, 30.0, 12.0],
            tilt_rx_deg: 8.0,
            tilt_ry_deg: 0.0,
            yaw_rz_deg: 15.0,
            translate_mm: [1.0, -1.0, 1.0],
            stock_margin_xy_mm: 12.0,
            stock_margin_top_mm: 6.0,
            stock_margin_bottom_mm: 6.0,
        };
        let stk_bad = DriverOrientedStockOutcome {
            requires_volumetric_sim: true,
            sim_stock_kind: "heightfield".to_string(),
            facing_and_roughing_generated: true,
            removed_volume_mm3: 250.0,
            critical_error_count: 0,
            reloaded_stock_transform: StockTransform::with_euler_deg(
                [8.0, 0.0, 15.0],
                [1.0, -1.0, 1.0],
            ),
        };
        assert!(verify_oriented_stock_outcome(&stk_req, &stk_bad).is_err());
    }
}
