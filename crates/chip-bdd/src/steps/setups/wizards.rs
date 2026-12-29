//! Workholding automation wizard (Flip-Jig & Auto Soft-Jaw) BDD steps.

use std::collections::HashMap;

use chip_cam::{BoxAnchor27, ViseClampAxis, WcsOrientationMode, WcsOriginMode};
use chip_math::{DVec2, DVec3};
use chip_project::{
    FlipAxis, FlipJigConfig, FlipJigPinCount, SoftJawBoltPattern, SoftJawConfig, SoftJawOutputMode,
};

use crate::{
    builders::project::build_plate_project_and_doc_named,
    registry::{StepError, StepRegistry},
    steps::{
        fixture_plate::when_run_plate_flip_wizard,
        orientation_workholding::when_run_modular_plate_flip_wizard_two_clamps,
        params::SetupWorkholdingWizardKind,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Shared canonical base setup & workholding automation wizards ───────────────────────────
    reg.given(
        "a setup with a 3D part model",
        given_setup_with_3d_part_model,
    );
    reg.given_param(
        "the {wizard:SetupWorkholdingWizardKind} wizard has been executed",
        when_run_workholding_wizard,
    );
    reg.when_param(
        "I run the {wizard:SetupWorkholdingWizardKind} wizard",
        when_run_workholding_wizard,
    );
    reg.then(
        "the generated dowel registration holes lie outside the part silhouette and remain invariant under a 180-degree flip",
        then_flip_jig_pins_outside_part_and_flip_invariant,
    );
    reg.then(
        "the wizard creates a paired 180-degree flipped setup with stock carryover and matching dowel keep-out bodies",
        then_flip_jig_creates_paired_carryover_setup,
    );

    reg.then(
        "the wizard creates a machinable soft-jaw setup with clamping pocket geometry and machining operations",
        then_soft_jaw_creates_machinable_setup,
    );
    reg.then(
        "the generated fixed and movable 3D-printable jaw meshes are valid closed triangle meshes",
        then_soft_jaw_stls_are_closed_meshes,
    );
}

fn when_run_workholding_wizard(
    world: &mut BddWorld,
    wizard: SetupWorkholdingWizardKind,
) -> Result<(), StepError> {
    match wizard {
        SetupWorkholdingWizardKind::FlipJig => when_run_flip_jig_wizard(world),
        SetupWorkholdingWizardKind::AutoSoftJaw => when_run_soft_jaw_wizard(world),
        SetupWorkholdingWizardKind::ModularFixturePlateFlip => {
            when_run_modular_plate_flip_wizard_two_clamps(world)
        }
        SetupWorkholdingWizardKind::ViseToFixturePlateDowelFlip => {
            when_run_plate_flip_wizard(world)
        }
    }
}

// ── Workholding Automation Wizards ───────────────────────────────────────────────────────────────

fn given_setup_with_3d_part_model(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("flip_part_x_mm", 44.0, 72.0, 2.0);
    let ly = world.rng.f64_step("flip_part_y_mm", 34.0, 56.0, 2.0);
    let lz = world.rng.f64_step("flip_part_z_mm", 10.0, 18.0, 1.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "Flip-Jig Wizard Project",
        "bdd_flip_jig_part.step",
        lx,
        ly,
        lz,
    )?;
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    world.install_project(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_flip_jig_part.step", step_bytes);
    world.setups_state.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_run_flip_jig_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let flip_axis = world
        .rng
        .pick("flip_jig_axis", &FlipAxis::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty FlipAxis::ALL".to_string()))?;
    let pin_count = world
        .rng
        .pick("flip_jig_pin_count", &FlipJigPinCount::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty FlipJigPinCount::ALL".to_string()))?;
    let pin_dia = world
        .rng
        .pick("flip_jig_pin_dia_mm", &[4.0_f64, 6.0, 8.0])
        .copied()
        .ok_or_else(|| StepError::Execution("empty pin diameter choices".to_string()))?;
    let edge_margin = world.rng.f64_step("flip_jig_edge_margin_mm", 4.0, 8.0, 1.0);
    let poka_yoke = if world.rng.bool_choice("flip_jig_use_poka_yoke") {
        world.rng.f64_step("flip_jig_poka_yoke_mm", 2.0, 6.0, 1.0)
    } else {
        0.0
    };

    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let config = FlipJigConfig {
        flip_axis,
        pin_diameter_mm: pin_dia,
        pin_count,
        edge_margin_mm: edge_margin,
        poka_yoke_offset_mm: poka_yoke,
        expand_stock_if_needed: true,
        include_spoilboard_setup: true,
        ..FlipJigConfig::default()
    };

    let outcome = world
        .driver
        .run_flip_jig_wizard(&project, doc, model_ref, &config)?;
    world.mark_driver_exercised();

    // Attach Setup 2 onto the active project so `query_setup_clearances(1)` inspects the real
    // generated flip-jig dowel keep-out bodies across all 4 drivers.
    world.with_project_setup(|proj_mut| {
        proj_mut.setups.push(outcome.setup2_flip.clone());
    });
    world.setups_state.flip_jig_config = Some(config);
    world.setups_state.flip_jig_outcome = Some(outcome);
    Ok(())
}

/// Independently verifies that `pins` are strictly invariant under reflection across
/// `flip_centerline_mm` along `flip_axis`.
/// Exposed publicly for negative unit tests.
pub fn verify_pins_flip_invariant(
    pins: &[DVec2],
    flip_axis: FlipAxis,
    flip_centerline_mm: f64,
) -> Result<(), StepError> {
    if pins.is_empty() {
        return Err(StepError::Assertion(
            "flip-jig pin list is empty".to_string(),
        ));
    }
    for (idx, &p) in pins.iter().enumerate() {
        let mirrored = match flip_axis {
            FlipAxis::XAxis => DVec2::new(p.x, 2.0 * flip_centerline_mm - p.y),
            FlipAxis::YAxis => DVec2::new(2.0 * flip_centerline_mm - p.x, p.y),
        };
        let min_dist = pins
            .iter()
            .map(|&q| (q - mirrored).length())
            .fold(f64::INFINITY, f64::min);
        if min_dist > 1e-6 {
            return Err(StepError::Assertion(format!(
                "pin #{idx} at ({:.3}, {:.3}) mirrored to ({:.3}, {:.3}) has no symmetric mate (nearest={min_dist:.6} mm)",
                p.x, p.y, mirrored.x, mirrored.y
            )));
        }
    }
    Ok(())
}

fn then_flip_jig_pins_outside_part_and_flip_invariant(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (
        expected_pin_count,
        edge_margin_mm,
        pin_centers,
        flip_axis,
        flip_centerline_mm,
        min_part_clearance_mm,
        max_symmetry_error_mm,
        pin_sketch_entity_count,
    ) = {
        let config = world
            .setups_state
            .flip_jig_config
            .as_ref()
            .ok_or_else(|| StepError::MissingState("flip_jig_config".to_string()))?;
        let outcome = world
            .setups_state
            .flip_jig_outcome
            .as_ref()
            .ok_or_else(|| StepError::MissingState("flip_jig_outcome".to_string()))?;
        (
            config.pin_count.count(),
            config.edge_margin_mm,
            outcome.pin_centers_setup1_wcs.clone(),
            outcome.flip_axis,
            outcome.flip_centerline_mm,
            outcome.min_part_clearance_mm,
            outcome.max_symmetry_error_mm,
            outcome.pin_sketch_entity_count,
        )
    };

    if pin_centers.len() != expected_pin_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_pin_count} registration pins, got {}",
            pin_centers.len()
        )));
    }
    if min_part_clearance_mm < edge_margin_mm - 1e-2 {
        return Err(StepError::Assertion(format!(
            "pin part clearance {min_part_clearance_mm:.4} mm < requested edge_margin {edge_margin_mm:.4} mm"
        )));
    }
    if max_symmetry_error_mm > 1e-6 {
        return Err(StepError::Assertion(format!(
            "plan reported symmetry error {max_symmetry_error_mm:.6} mm > 1e-6 mm"
        )));
    }
    verify_pins_flip_invariant(&pin_centers, flip_axis, flip_centerline_mm)?;
    if pin_sketch_entity_count != expected_pin_count {
        return Err(StepError::Assertion(format!(
            "pin sketch entity count {pin_sketch_entity_count} != expected {expected_pin_count}"
        )));
    }

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 1))?
        .map_err(|e| StepError::Assertion(format!("flip-jig Setup 2 clearances failed: {e}")))?;
    let fj_ro = clr.flip_jig_dowel_readouts.first().ok_or_else(|| {
        StepError::Assertion(
            "SetupClearanceReport for Setup 2 missing flip_jig_dowel_readouts".into(),
        )
    })?;
    world.record_observation(
        "flip_jig.dowel_clearance_and_symmetry_mm",
        format!(
            "pins={}, clr={:.3}, sym_err={:.6}",
            fj_ro.pin_count, fj_ro.min_dowel_to_part_clearance_mm, fj_ro.symmetry_error_mm
        ),
    );
    if fj_ro.pin_count != expected_pin_count {
        return Err(StepError::Assertion(format!(
            "clearance report reported {} dowel pins, expected {expected_pin_count}",
            fj_ro.pin_count
        )));
    }
    if fj_ro.min_dowel_to_part_clearance_mm < edge_margin_mm - 0.1 {
        return Err(StepError::Assertion(format!(
            "clearance report dowel-to-part clearance {:.3} mm < edge margin {edge_margin_mm:.3} mm",
            fj_ro.min_dowel_to_part_clearance_mm
        )));
    }
    if fj_ro.symmetry_error_mm > 1e-3 {
        return Err(StepError::Assertion(format!(
            "clearance report flip-jig dowel symmetry error {:.6} mm > 1e-3 mm",
            fj_ro.symmetry_error_mm
        )));
    }
    Ok(())
}

fn then_flip_jig_creates_paired_carryover_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup1_id, expected_pin_count, s2) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let config = world
            .setups_state
            .flip_jig_config
            .as_ref()
            .ok_or_else(|| StepError::MissingState("flip_jig_config".to_string()))?;
        let outcome = world
            .setups_state
            .flip_jig_outcome
            .as_ref()
            .ok_or_else(|| StepError::MissingState("flip_jig_outcome".to_string()))?;
        (
            project.setups[0].id.clone(),
            config.pin_count.count(),
            outcome.setup2_flip.clone(),
        )
    };

    if s2.carryover_from_setup_id.as_deref() != Some(setup1_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "Setup 2 carryover_from_setup_id {:?} != Some({setup1_id:?})",
            s2.carryover_from_setup_id
        )));
    }
    match s2.wcs.orientation {
        WcsOrientationMode::ModelOrientation { flip_z: true, .. } => {}
        ref other => {
            return Err(StepError::Assertion(format!(
                "Setup 2 WCS orientation is not flipped 180 degrees (flip_z=true): {other:?}"
            )));
        }
    }
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 1))?
        .map_err(|e| StepError::Assertion(format!("flip-jig Setup 2 clearances failed: {e}")))?;
    let fj_ro = clr.flip_jig_dowel_readouts.first().ok_or_else(|| {
        StepError::Assertion("Setup 2 clearance report missing flip_jig_dowel_readouts".into())
    })?;
    if fj_ro.pin_count != expected_pin_count {
        return Err(StepError::Assertion(format!(
            "Setup 2 expected {expected_pin_count} dowel keep-out bodies, got {}",
            fj_ro.pin_count
        )));
    }
    Ok(())
}

fn when_run_soft_jaw_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, _lz] = world.setups_state.part_size_xyz_mm;
    let clamp_axis = world
        .rng
        .pick("softjaw_clamp_axis", &ViseClampAxis::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty ViseClampAxis::ALL".to_string()))?;
    let jaw_width = lx.max(ly) + world.rng.f64_step("softjaw_extra_w_mm", 30.0, 50.0, 2.0);
    let jaw_depth = world.rng.f64_step("softjaw_depth_mm", 22.0, 30.0, 2.0);
    let jaw_height = world.rng.f64_step("softjaw_height_mm", 28.0, 40.0, 2.0);
    let jaw_gap = world.rng.f64_step("softjaw_gap_mm", 4.0, 10.0, 1.0);
    let grip_depth = world.rng.f64_step("softjaw_grip_depth_mm", 3.0, 6.0, 0.5);
    let part_clearance = world.rng.f64_step("softjaw_clearance_mm", 0.05, 0.25, 0.05);
    let corner_relief = world
        .rng
        .f64_step("softjaw_corner_relief_mm", 1.0, 2.0, 0.5);

    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let config = SoftJawConfig {
        clamp_axis,
        jaw_width_mm: jaw_width,
        jaw_depth_mm: jaw_depth,
        jaw_height_mm: jaw_height,
        jaw_gap_mm: jaw_gap,
        grip_depth_mm: grip_depth,
        part_clearance_mm: part_clearance,
        corner_relief_radius_mm: corner_relief,
        mounting_bolt_pattern: SoftJawBoltPattern::Milo4Inch,
        output_mode: SoftJawOutputMode::Both,
        ..SoftJawConfig::default()
    };

    let outcome = world
        .driver
        .run_soft_jaw_wizard(&project, doc, model_ref, &config)?;
    world.mark_driver_exercised();

    world.setups_state.soft_jaw_config = Some(config);
    world.setups_state.soft_jaw_outcome = Some(outcome);
    Ok(())
}

fn then_soft_jaw_creates_machinable_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .setups_state
        .soft_jaw_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("soft_jaw_outcome".to_string()))?;

    let sj_setup = outcome.machining_setup.as_ref().ok_or_else(|| {
        StepError::Assertion("SoftJawPlan produced no machining_setup".to_string())
    })?;
    let sj_sketch = outcome
        .pocket_sketch
        .as_ref()
        .ok_or_else(|| StepError::Assertion("SoftJawPlan produced no pocket_sketch".to_string()))?;

    if sj_setup.operations.is_empty() {
        return Err(StepError::Assertion(
            "soft-jaw machining setup contains zero operations".to_string(),
        ));
    }
    if sj_sketch.entities.is_empty() {
        return Err(StepError::Assertion(
            "soft-jaw pocket sketch contains zero entities".to_string(),
        ));
    }
    if !outcome.has_both_pockets {
        return Err(StepError::Assertion(
            "expected non-empty clamping pockets in both fixed and movable jaws".to_string(),
        ));
    }
    Ok(())
}

/// Validates that `stl_bytes` is a valid binary STL encoding a closed 2-manifold triangle mesh
/// with positive enclosed volume (every directed half-edge has exactly one opposing twin).
/// Exposed publicly for negative unit tests.
pub fn verify_closed_binary_stl_mesh(
    label: &str,
    stl_bytes: &[u8],
    expected_tri_count: usize,
) -> Result<(), StepError> {
    if stl_bytes.len() < 84 {
        return Err(StepError::Assertion(format!(
            "{label} STL buffer too short ({} bytes < 84)",
            stl_bytes.len()
        )));
    }
    let header_tris =
        u32::from_le_bytes([stl_bytes[80], stl_bytes[81], stl_bytes[82], stl_bytes[83]]) as usize;
    if header_tris == 0 || header_tris != expected_tri_count {
        return Err(StepError::Assertion(format!(
            "{label} STL triangle count mismatch: header={header_tris}, expected={expected_tri_count}"
        )));
    }
    let expected_len = 84 + header_tris * 50;
    if stl_bytes.len() != expected_len {
        return Err(StepError::Assertion(format!(
            "{label} STL byte length {} != expected {expected_len}",
            stl_bytes.len()
        )));
    }

    let read_f32 = |off: usize| -> f64 {
        f64::from(f32::from_le_bytes([
            stl_bytes[off],
            stl_bytes[off + 1],
            stl_bytes[off + 2],
            stl_bytes[off + 3],
        ]))
    };
    type QuantVertex = (i64, i64, i64);
    let quantize = |p: DVec3| -> QuantVertex {
        (
            (p.x * 1e4).round() as i64,
            (p.y * 1e4).round() as i64,
            (p.z * 1e4).round() as i64,
        )
    };

    let mut directed_edges: HashMap<(QuantVertex, QuantVertex), usize> =
        HashMap::with_capacity(header_tris * 3);
    let mut signed_vol6 = 0.0_f64;

    for t in 0..header_tris {
        let base = 84 + t * 50;
        let v0 = DVec3::new(
            read_f32(base + 12),
            read_f32(base + 16),
            read_f32(base + 20),
        );
        let v1 = DVec3::new(
            read_f32(base + 24),
            read_f32(base + 28),
            read_f32(base + 32),
        );
        let v2 = DVec3::new(
            read_f32(base + 36),
            read_f32(base + 40),
            read_f32(base + 44),
        );
        if !v0.is_finite() || !v1.is_finite() || !v2.is_finite() {
            return Err(StepError::Assertion(format!(
                "{label} STL triangle #{t} contains non-finite vertex"
            )));
        }
        signed_vol6 += v0.dot(v1.cross(v2));

        let q0 = quantize(v0);
        let q1 = quantize(v1);
        let q2 = quantize(v2);
        if q0 == q1 || q1 == q2 || q2 == q0 {
            continue;
        }
        for (a, b) in [(q0, q1), (q1, q2), (q2, q0)] {
            *directed_edges.entry((a, b)).or_insert(0) += 1;
        }
    }

    let mut open_edges = 0usize;
    for (&(a, b), &count) in &directed_edges {
        let twin_count = directed_edges.get(&(b, a)).copied().unwrap_or(0);
        if count != twin_count {
            open_edges += 1;
        }
    }
    if open_edges > 0 {
        return Err(StepError::Assertion(format!(
            "{label} STL mesh is not closed: found {open_edges} unmatched directed half-edges"
        )));
    }
    let volume_mm3 = signed_vol6 / 6.0;
    if volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "{label} STL mesh enclosed volume is non-positive ({volume_mm3:.3} mm³)"
        )));
    }
    Ok(())
}

fn then_soft_jaw_stls_are_closed_meshes(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .setups_state
        .soft_jaw_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("soft_jaw_outcome".to_string()))?;

    let fixed = outcome
        .fixed_jaw_stl
        .as_deref()
        .ok_or_else(|| StepError::Assertion("SoftJawPlan missing fixed_jaw_stl".to_string()))?;
    let movable = outcome
        .movable_jaw_stl
        .as_deref()
        .ok_or_else(|| StepError::Assertion("SoftJawPlan missing movable_jaw_stl".to_string()))?;

    verify_closed_binary_stl_mesh("fixed soft jaw", fixed, outcome.fixed_jaw_triangle_count)?;
    verify_closed_binary_stl_mesh(
        "movable soft jaw",
        movable,
        outcome.movable_jaw_triangle_count,
    )?;
    Ok(())
}
