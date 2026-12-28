//! Multi-body STEP, NAUO STEP assembly, independent body placement, and per-model reload BDD
//! steps (`behavior/cad/multi_body_step_parts.feature`, Milestone `p42-m3`).

use std::collections::BTreeMap;

use chip_cad::{CadDocument, PartKey, SurfaceKind};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, SetupModelTransform,
    SetupPartPlacement, StockConfig, WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec2, DVec3};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

use crate::{
    builders::{
        geometry::{
            build_parametric_multi_body_step, build_parametric_nauo_assembly_step,
            build_parametric_plate_step,
        },
        tools::{flat_endmill, twist_drill},
    },
    driver::p54_types::{SetupClearanceReport, SetupInspectionReport},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Geometric tolerance (`mm`) for multi-body STEP and STEP assembly placement assertions.
pub const MULTIBODY_POS_TOL_MM: f64 = 0.05;

/// Expected AABB and name for one generated solid body or assembly instance.
#[derive(Debug, Clone)]
pub struct ExpectedBodySpec {
    pub name: String,
    pub expected_min: DVec3,
    pub expected_max: DVec3,
}

impl ExpectedBodySpec {
    #[must_use]
    pub fn expected_center(&self) -> DVec3 {
        (self.expected_min + self.expected_max) * 0.5
    }

    #[must_use]
    pub fn expected_size(&self) -> DVec3 {
        self.expected_max - self.expected_min
    }
}

/// Scenario state for `behavior/cad/multi_body_step_parts.feature`.
#[derive(Debug, Clone, Default)]
pub struct MultiBodyStepState {
    pub file_name: String,
    pub step_bytes: Vec<u8>,
    pub expected_bodies: Vec<ExpectedBodySpec>,
    pub imported_doc: Option<CadDocument>,
    pub effective_placements: Vec<SetupPartPlacement>,

    // Scenario 3: moving one body inside a multi-body STEP setup
    pub moved_body_index: u32,
    pub sibling_body_index: u32,
    pub prior_sibling_aabb: Option<Aabb3>,
    pub moved_body_prior_aabb: Option<Aabb3>,
    pub moved_body_shift_xy: DVec2,
    pub bound_op_id: String,

    // Scenario 4: reloading one model in a two-model project
    pub part_a_dims: [f64; 3],
    pub part_a_bore_v1_xy: DVec2,
    pub part_a_bore_v2_xy: DVec2,
    pub part_a_bore_radius: f64,
    pub op_a_id: String,
    pub op_b_id: String,
    pub sibling_placement_before: Option<SetupPartPlacement>,
    pub sibling_selections_before: Vec<GeometrySelectionItem>,
    pub reloaded_part_a_doc: Option<CadDocument>,
}

pub fn register(reg: &mut StepRegistry) {
    // Scenario 1: multi-body STEP import
    reg.given(
        "a multi-body STEP file on disk containing distinct solid bodies at generated relative offsets",
        given_multi_body_step_file,
    );
    reg.then(
        "the project exposes each solid body as an independently selectable part model",
        then_project_exposes_each_solid_body,
    );
    reg.then(
        "every imported solid body preserves its initial relative position from the STEP file within geometric tolerance",
        then_imported_bodies_preserve_relative_positions,
    );

    // Scenario 2: NAUO STEP assembly import
    reg.given(
        "a STEP assembly file on disk containing positioned and repeated sub-part instances",
        given_step_assembly_file,
    );
    reg.then(
        "the project creates a distinct selectable part entry for every assembly instance",
        then_project_creates_distinct_assembly_entries,
    );
    reg.then(
        "every imported assembly instance preserves its initial relative orientation and position within geometric tolerance",
        then_imported_assembly_preserves_orientation_and_position,
    );

    // Scenario 3: move one body of multi-body STEP inside a setup
    reg.given(
        "a project with an imported multi-body STEP model and a 3-axis setup",
        given_project_with_multibody_step_and_setup,
    );
    reg.given(
        "a machining operation bound to a feature on one body of the multi-body STEP model",
        given_op_bound_to_multibody_feature,
    );
    reg.when(
        "I reposition the targeted body inside the setup",
        when_reposition_targeted_body,
    );
    reg.then(
        "sibling bodies in the setup remain at their prior positions",
        then_sibling_bodies_remain_at_prior_positions,
    );
    reg.then(
        "the machining operation bound to the moved body aligns its toolpath with the body's new placement",
        then_op_aligns_with_moved_body,
    );

    // Scenario 4: reload one part model without disturbing untouched sibling
    reg.given(
        "a multi-model project containing two part models with setup placements and bound machining operations",
        given_two_model_project_with_placements_and_ops,
    );
    reg.when(
        "I reload a revised part model for the first model with a moved machined feature",
        when_reload_first_model_with_moved_feature,
    );
    reg.then(
        "the operation on the reloaded part model rebinds to the moved feature and is flagged for regeneration",
        then_reloaded_op_rebinds_and_flagged_dirty,
    );
    reg.then(
        "the untouched sibling part model preserves its setup placement and bound operation selections without invalidation",
        then_sibling_model_preserves_placement_and_selections,
    );
}

// ── Scenario 1 & 2: Multi-body STEP & NAUO Assembly Import ───────────────────────────────────────

fn given_multi_body_step_file(world: &mut BddWorld) -> Result<(), StepError> {
    let body_count = world.rng.usize_range("mb_body_count", 2, 3);
    let mut specs = Vec::with_capacity(body_count);
    let mut raw_boxes: Vec<(String, [f64; 3], [f64; 3])> = Vec::with_capacity(body_count);
    let mut cursor_x = 0.0_f64;
    for i in 0..body_count {
        let lx = world.rng.f64_step(&format!("mb_lx_{i}"), 16.0, 28.0, 2.0);
        let ly = world.rng.f64_step(&format!("mb_ly_{i}"), 12.0, 22.0, 2.0);
        let lz = world.rng.f64_step(&format!("mb_lz_{i}"), 6.0, 14.0, 2.0);
        let oy = world.rng.f64_step(&format!("mb_oy_{i}"), -10.0, 16.0, 2.0);
        let oz = world.rng.f64_step(&format!("mb_oz_{i}"), 0.0, 6.0, 2.0);
        let gap = world.rng.f64_step(&format!("mb_gap_{i}"), 12.0, 24.0, 2.0);
        let ox = if i == 0 { 0.0 } else { cursor_x + gap };
        cursor_x = ox + lx;
        let name = format!("SolidBody_{}", i + 1);
        specs.push(ExpectedBodySpec {
            name: name.clone(),
            expected_min: DVec3::new(ox, oy, oz),
            expected_max: DVec3::new(ox + lx, oy + ly, oz + lz),
        });
        raw_boxes.push((name, [ox, oy, oz], [lx, ly, lz]));
    }
    let box_refs: Vec<(&str, [f64; 3], [f64; 3])> = raw_boxes
        .iter()
        .map(|(n, o, s)| (n.as_str(), *o, *s))
        .collect();
    let step_text = build_parametric_multi_body_step("bdd_multi_body.step", &box_refs);
    world.cad_state.multi_body = MultiBodyStepState {
        file_name: "bdd_multi_body.step".to_string(),
        step_bytes: step_text.into_bytes(),
        expected_bodies: specs,
        ..MultiBodyStepState::default()
    };
    Ok(())
}

fn given_step_assembly_file(world: &mut BddWorld) -> Result<(), StepError> {
    // Distinct X != Y so 90-degree Z rotation swaps X and Y extents observably.
    let lx = world.rng.f64_step("assy_lx_mm", 20.0, 32.0, 2.0);
    let ly = world.rng.f64_step("assy_ly_mm", 8.0, 14.0, 2.0);
    let lz = world.rng.f64_step("assy_lz_mm", 6.0, 12.0, 2.0);
    let tx2 = world.rng.f64_step("assy_tx2_mm", 46.0, 72.0, 2.0);
    let ty2 = world.rng.f64_step("assy_ty2_mm", 6.0, 22.0, 2.0);
    let tz2 = world.rng.f64_step("assy_tz2_mm", 0.0, 6.0, 2.0);

    let instances = [
        ("SubPart_A", [0.0, 0.0, 0.0], 0.0),
        ("SubPart_B_Rot90", [tx2, ty2, tz2], 90.0),
    ];
    let step_text =
        build_parametric_nauo_assembly_step("bdd_assembly.step", [lx, ly, lz], &instances);

    // Instance 1 (identity): [0..lx, 0..ly, 0..lz]
    // Instance 2 (+90 deg about +Z then translate (tx2, ty2, tz2)):
    // (x, y, z) -> (-y + tx2, x + ty2, z + tz2) => [tx2 - ly .. tx2, ty2 .. ty2 + lx, tz2 .. tz2 + lz]
    let specs = vec![
        ExpectedBodySpec {
            name: "SubPart_A".to_string(),
            expected_min: DVec3::new(0.0, 0.0, 0.0),
            expected_max: DVec3::new(lx, ly, lz),
        },
        ExpectedBodySpec {
            name: "SubPart_B_Rot90".to_string(),
            expected_min: DVec3::new(tx2 - ly, ty2, tz2),
            expected_max: DVec3::new(tx2, ty2 + lx, tz2 + lz),
        },
    ];

    world.cad_state.multi_body = MultiBodyStepState {
        file_name: "bdd_assembly.step".to_string(),
        step_bytes: step_text.into_bytes(),
        expected_bodies: specs,
        ..MultiBodyStepState::default()
    };
    Ok(())
}

pub(super) fn when_import_multi_body_or_assembly_step(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let file_name = world.cad_state.multi_body.file_name.clone();
    let bytes = world.cad_state.multi_body.step_bytes.clone();
    if file_name.is_empty() || bytes.is_empty() {
        return Err(StepError::MissingState(
            "multi_body STEP file bytes".to_string(),
        ));
    }

    let doc = world.driver.import_step(&file_name, &bytes)?;
    world.mark_driver_exercised();

    let sha = compute_sha256_hex(&bytes);
    let mut project = ProjectDocument::new("Multi-Body STEP Project");
    project
        .models
        .push(ModelEntry::new("model_1", &file_name, &sha));

    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), doc.clone());
    let effective = project.effective_setup_part_placements(0, &part_cads);

    world.cad_state.multi_body.imported_doc = Some(doc.clone());
    world.cad_state.multi_body.effective_placements = effective;
    world.cad_doc = Some(doc);
    world.install_project(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.cad_revision = 1;
    Ok(())
}

fn wcs_point_to_world(p: [f64; 3], insp: &SetupInspectionReport) -> DVec3 {
    let o = DVec3::from_array(insp.wcs_origin_world_mm);
    let x = DVec3::from_array(insp.wcs_x_axis);
    let y = DVec3::from_array(insp.wcs_y_axis);
    let z = DVec3::from_array(insp.wcs_z_axis);
    o + x * p[0] + y * p[1] + z * p[2]
}

fn wcs_aabb_to_world(min_wcs: [f64; 3], max_wcs: [f64; 3], insp: &SetupInspectionReport) -> Aabb3 {
    let mut out = Aabb3::EMPTY;
    for x in [min_wcs[0], max_wcs[0]] {
        for y in [min_wcs[1], max_wcs[1]] {
            for z in [min_wcs[2], max_wcs[2]] {
                out.extend_point(wcs_point_to_world([x, y, z], insp));
            }
        }
    }
    out
}

/// Verifies selectable per-body placement entries via [`SetupClearanceReport`].
pub fn verify_multibody_selectable_entries_report(
    rep: &SetupClearanceReport,
    expected_count: usize,
) -> Result<(), StepError> {
    if rep.placed_instance_count != expected_count || rep.instances.len() != expected_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} independently selectable per-body entries, got count={} instances={}",
            rep.placed_instance_count,
            rep.instances.len()
        )));
    }
    let mut seen_keys = std::collections::BTreeSet::new();
    for (idx, inst) in rep.instances.iter().enumerate() {
        if inst.body_index.is_none() {
            return Err(StepError::Assertion(format!(
                "instance #{idx} ('{}') missing body_index",
                inst.part_key
            )));
        }
        if inst.size_mm[0] <= 1e-4 || inst.size_mm[1] <= 1e-4 || inst.size_mm[2] <= 1e-4 {
            return Err(StepError::Assertion(format!(
                "instance #{idx} ('{}') has degenerate AABB size {:?}",
                inst.part_key, inst.size_mm
            )));
        }
        if !seen_keys.insert(inst.part_key.clone()) {
            return Err(StepError::Assertion(format!(
                "duplicate selectable part_key '{}'",
                inst.part_key
            )));
        }
    }
    Ok(())
}

/// Verifies relative position & orientation bounds of every body/instance via
/// [`SetupClearanceReport`] + [`SetupInspectionReport`].
pub fn verify_multibody_relative_placements_report(
    clr: &SetupClearanceReport,
    insp: &SetupInspectionReport,
    expected: &[ExpectedBodySpec],
    tol_mm: f64,
) -> Result<(), StepError> {
    if clr.instances.len() != expected.len() {
        return Err(StepError::Assertion(format!(
            "body count mismatch: got {}, expected {}",
            clr.instances.len(),
            expected.len()
        )));
    }
    let actual_aabbs: Vec<Aabb3> = clr
        .instances
        .iter()
        .map(|inst| wcs_aabb_to_world(inst.aabb_min_wcs, inst.aabb_max_wcs, insp))
        .collect();
    let mut used = vec![false; actual_aabbs.len()];
    for exp in expected {
        let mut best_match: Option<(usize, f64)> = None;
        for (bi, actual) in actual_aabbs.iter().enumerate() {
            if used[bi] || !actual.is_valid() {
                continue;
            }
            let min_err = (actual.min - exp.expected_min).abs().max_element();
            let max_err = (actual.max - exp.expected_max).abs().max_element();
            let err = min_err.max(max_err);
            if best_match.is_none_or(|(_, best)| err < best) {
                best_match = Some((bi, err));
            }
        }
        let Some((bi, err)) = best_match else {
            return Err(StepError::Assertion(format!(
                "no unmatched solid body found for expected '{}'",
                exp.name
            )));
        };
        if err > tol_mm {
            let actual = actual_aabbs[bi];
            return Err(StepError::Assertion(format!(
                "body '{}' bounds {:?}..{:?} deviate by {:.4} mm > tol {:.4} mm from expected {:?}..{:?}",
                exp.name, actual.min, actual.max, err, tol_mm, exp.expected_min, exp.expected_max
            )));
        }
        used[bi] = true;
    }
    Ok(())
}

/// Public verifier for Scenario 1 & 2 selectable body/instance entries (negative-testable).
#[cfg(test)]
pub fn verify_multibody_selectable_entries(
    doc: &CadDocument,
    effective_placements: &[SetupPartPlacement],
    expected_count: usize,
) -> Result<(), StepError> {
    if doc.bodies.len() != expected_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} distinct solid bodies in imported STEP, got {}",
            doc.bodies.len()
        )));
    }
    let body_entries: Vec<&SetupPartPlacement> = effective_placements
        .iter()
        .filter(|p| p.body_index.is_some())
        .collect();
    if body_entries.len() != expected_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} independently selectable per-body placement entries, got {}",
            body_entries.len()
        )));
    }
    let mut seen_keys = std::collections::BTreeSet::new();
    for (idx, body) in doc.bodies.iter().enumerate() {
        if body.faces.is_empty() {
            return Err(StepError::Assertion(format!(
                "body #{idx} ('{}') has zero B-Rep faces",
                body.name
            )));
        }
        if !body.aabb_mm.is_valid() {
            return Err(StepError::Assertion(format!(
                "body #{idx} ('{}') has invalid AABB",
                body.name
            )));
        }
    }
    for pl in &body_entries {
        if !seen_keys.insert(pl.part_key()) {
            return Err(StepError::Assertion(format!(
                "duplicate selectable PartKey {:?}",
                pl.part_key()
            )));
        }
    }
    Ok(())
}

/// Public verifier for Scenario 1 & 2 relative position & orientation bounds (negative-testable).
#[cfg(test)]
pub fn verify_multibody_relative_placements(
    doc: &CadDocument,
    expected: &[ExpectedBodySpec],
    tol_mm: f64,
) -> Result<(), StepError> {
    if doc.bodies.len() != expected.len() {
        return Err(StepError::Assertion(format!(
            "body count mismatch: got {}, expected {}",
            doc.bodies.len(),
            expected.len()
        )));
    }
    // Match each expected body uniquely by closest AABB center so parser traversal order never causes flakiness.
    let mut used = vec![false; doc.bodies.len()];
    for exp in expected {
        let mut best_match: Option<(usize, f64)> = None;
        for (bi, body) in doc.bodies.iter().enumerate() {
            if used[bi] || !body.aabb_mm.is_valid() {
                continue;
            }
            let min_err = (body.aabb_mm.min - exp.expected_min).abs().max_element();
            let max_err = (body.aabb_mm.max - exp.expected_max).abs().max_element();
            let err = min_err.max(max_err);
            if best_match.is_none_or(|(_, best)| err < best) {
                best_match = Some((bi, err));
            }
        }
        let Some((bi, err)) = best_match else {
            return Err(StepError::Assertion(format!(
                "no unmatched solid body found for expected '{}'",
                exp.name
            )));
        };
        if err > tol_mm {
            let actual = doc.bodies[bi].aabb_mm;
            return Err(StepError::Assertion(format!(
                "body '{}' bounds {:?}..{:?} deviate by {:.4} mm > tol {:.4} mm from expected {:?}..{:?}",
                exp.name, actual.min, actual.max, err, tol_mm, exp.expected_min, exp.expected_max
            )));
        }
        used[bi] = true;
    }
    Ok(())
}

fn then_project_exposes_each_solid_body(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_count = world.cad_state.multi_body.expected_bodies.len();
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("multi-body clearances query failed: {e}")))?;
    world.record_observation(
        "multibody.placed_instance_count",
        format!("{}", clr.placed_instance_count),
    );
    verify_multibody_selectable_entries_report(&clr, expected_count)
}

fn then_imported_bodies_preserve_relative_positions(world: &mut BddWorld) -> Result<(), StepError> {
    let expected = world.cad_state.multi_body.expected_bodies.clone();
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("multi-body clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("multi-body setup inspect failed: {e}")))?;
    verify_multibody_relative_placements_report(&clr, &insp, &expected, MULTIBODY_POS_TOL_MM)
}

fn then_project_creates_distinct_assembly_entries(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_count = world.cad_state.multi_body.expected_bodies.len();
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("assembly clearances query failed: {e}")))?;
    world.record_observation(
        "assembly.placed_instance_count",
        format!("{}", clr.placed_instance_count),
    );
    verify_multibody_selectable_entries_report(&clr, expected_count)
}

fn then_imported_assembly_preserves_orientation_and_position(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let expected = world.cad_state.multi_body.expected_bodies.clone();
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("assembly clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("assembly setup inspect failed: {e}")))?;
    verify_multibody_relative_placements_report(&clr, &insp, &expected, MULTIBODY_POS_TOL_MM)
}

// ── Scenario 3: Moving one body inside a multi-body STEP setup ───────────────────────────────────

fn given_project_with_multibody_step_and_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s3_lx_mm", 22.0, 32.0, 2.0);
    let ly = world.rng.f64_step("s3_ly_mm", 18.0, 26.0, 2.0);
    let lz = world.rng.f64_step("s3_lz_mm", 8.0, 14.0, 2.0);
    let gap = world.rng.f64_step("s3_gap_mm", 24.0, 36.0, 2.0);

    let boxes = [
        ("Body_Target", [0.0, 0.0, 0.0], [lx, ly, lz]),
        ("Body_Sibling", [lx + gap, 0.0, 0.0], [lx, ly, lz]),
    ];
    let step_text = build_parametric_multi_body_step("bdd_two_body_setup.step", &boxes);
    let step_bytes = step_text.into_bytes();

    let doc = world
        .driver
        .import_step("bdd_two_body_setup.step", &step_bytes)?;
    world.mark_driver_exercised();
    if doc.bodies.len() != 2 {
        return Err(StepError::Execution(format!(
            "expected 2 solid bodies in multi-body STEP, got {}",
            doc.bodies.len()
        )));
    }

    let sha = compute_sha256_hex(&step_bytes);
    let mut project = ProjectDocument::new("Multi-Body Setup Reposition");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_two_body_setup.step", &sha));
    let tool = flat_endmill("em_6mm", 1, 6.0).flute_length(18.0).build();
    project.ensure_tool_embedded(&tool);
    project.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: chip_math::ParamLength::from_mm(4.0),
        side_neg_x: chip_math::ParamLength::from_mm(4.0),
        side_pos_y: chip_math::ParamLength::from_mm(4.0),
        side_neg_y: chip_math::ParamLength::from_mm(4.0),
        symmetric_xy: true,
        top_offset_z: chip_math::ParamLength::from_mm(0.0),
        bottom_offset_z: chip_math::ParamLength::from_mm(0.0),
        sheet_thickness_z: chip_math::ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    // Identify body 0 (near X=0) and body 1 (near X=lx+gap)
    let (target_idx, sibling_idx) =
        if doc.bodies[0].aabb_mm.center().x <= doc.bodies[1].aabb_mm.center().x {
            (0_u32, 1_u32)
        } else {
            (1_u32, 0_u32)
        };

    world.cad_state.multi_body = MultiBodyStepState {
        file_name: "bdd_two_body_setup.step".to_string(),
        step_bytes: step_bytes.clone(),
        moved_body_index: target_idx,
        sibling_body_index: sibling_idx,
        moved_body_prior_aabb: Some(doc.bodies[target_idx as usize].aabb_mm),
        prior_sibling_aabb: Some(doc.bodies[sibling_idx as usize].aabb_mm),
        ..MultiBodyStepState::default()
    };
    world.cad_doc = Some(doc);
    world.install_project(project);
    world.set_primary_model_bytes("bdd_two_body_setup.step", step_bytes);
    world.cad_revision = 1;
    Ok(())
}

fn given_op_bound_to_multibody_feature(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let target_body_idx = world.cad_state.multi_body.moved_body_index as usize;
    let target_body = doc
        .bodies
        .get(target_body_idx)
        .ok_or_else(|| StepError::MissingState(format!("body #{target_body_idx}")))?;

    // Pick the top (+Z) planar face of the target body and bind its outer closed loop.
    let top_face = doc
        .faces
        .iter()
        .filter(|f| f.body_id == target_body.id)
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .ok_or_else(|| StepError::Execution("target body missing +Z top planar face".into()))?;
    let outer_loop_id = top_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("target body top face missing outer loop".into()))?;
    let binding = doc
        .bind_loop_for_model(Some("model_1"), outer_loop_id)
        .ok_or_else(|| StepError::Execution("bind outer loop on target body".into()))?;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id = project
        .tools
        .first()
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::MissingState("tool".to_string()))?;

    let mut op = Operation::new(
        "op_body_contour",
        "Target Body Contour",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool_id);
    op.selections.push(GeometrySelectionItem::ClosedLoop {
        binding,
        reverse: false,
        side_flip: false,
    });
    op.passes.max_stepdown = chip_math::ParamLength::from_mm(4.0);
    op.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::ModelTop, -4.0);
    project.setups[0].operations.push(op);
    world.cad_state.multi_body.bound_op_id = "op_body_contour".to_string();
    Ok(())
}

fn when_reposition_targeted_body(world: &mut BddWorld) -> Result<(), StepError> {
    // Move the target body away from the sibling body (negative X + positive Y)
    let dx = -world.rng.f64_step("s3_move_dx_mm", 14.0, 26.0, 2.0);
    let dy = world.rng.f64_step("s3_move_dy_mm", 12.0, 24.0, 2.0);
    let target_bi = world.cad_state.multi_body.moved_body_index;
    let part_key = PartKey::model_body("model_1", target_bi);
    let new_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [dx, dy, 0.0]);

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world.driver.set_setup_part_pose(
        &mut project,
        0,
        &part_key,
        Some(true),
        Some(new_pose),
        &world.model_files,
    )?;
    world.mark_driver_exercised();
    world.cad_state.multi_body.moved_body_shift_xy = DVec2::new(dx, dy);
    world.install_project(project);
    world.cad_revision += 1;
    Ok(())
}

/// Public verifier checking sibling body AABB remained unchanged after target body move (reusable step library).
#[cfg(test)]
pub fn verify_sibling_body_undisturbed(
    composed_doc: &CadDocument,
    sibling_key: &PartKey,
    prior_aabb: &Aabb3,
    tol_mm: f64,
) -> Result<(), StepError> {
    let prov = composed_doc.composed_provenance.as_ref().ok_or_else(|| {
        StepError::Assertion("composed setup CAD missing provenance map".to_string())
    })?;
    let sibling_bid = prov
        .body_to_part
        .iter()
        .find_map(|(&bid, pk)| (pk == sibling_key).then_some(bid))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "sibling body {:?} missing from composed setup CAD",
                sibling_key
            ))
        })?;
    let actual = composed_doc
        .bodies
        .iter()
        .find(|b| b.id == sibling_bid)
        .map(|b| b.aabb_mm)
        .ok_or_else(|| StepError::Assertion("sibling body record missing".to_string()))?;
    let min_err = (actual.min - prior_aabb.min).abs().max_element();
    let max_err = (actual.max - prior_aabb.max).abs().max_element();
    if min_err > tol_mm || max_err > tol_mm {
        return Err(StepError::Assertion(format!(
            "sibling body moved unexpectedly: actual {:?}..{:?}, prior {:?}..{:?}",
            actual.min, actual.max, prior_aabb.min, prior_aabb.max
        )));
    }
    Ok(())
}

/// Public verifier checking moved body's bound operation toolpath centroid aligns with new placement (reusable step library).
pub fn verify_toolpath_aligned_with_moved_body(
    tp_center_world_xy: DVec2,
    expected_new_center_xy: DVec2,
    prior_center_xy: DVec2,
    tol_mm: f64,
) -> Result<(), StepError> {
    let err_new = (tp_center_world_xy - expected_new_center_xy).length();
    let err_old = (tp_center_world_xy - prior_center_xy).length();
    if err_new > tol_mm {
        return Err(StepError::Assertion(format!(
            "toolpath XY center ({:.3}, {:.3}) did not align with moved body center ({:.3}, {:.3}) (err {:.3} mm > tol {:.3} mm; dist from old center {:.3} mm)",
            tp_center_world_xy.x,
            tp_center_world_xy.y,
            expected_new_center_xy.x,
            expected_new_center_xy.y,
            err_new,
            tol_mm,
            err_old
        )));
    }
    if err_old <= tol_mm {
        return Err(StepError::Assertion(format!(
            "toolpath XY center ({:.3}, {:.3}) stayed at old center ({:.3}, {:.3})",
            tp_center_world_xy.x, tp_center_world_xy.y, prior_center_xy.x, prior_center_xy.y
        )));
    }
    Ok(())
}

fn then_sibling_bodies_remain_at_prior_positions(world: &mut BddWorld) -> Result<(), StepError> {
    let prior_aabb = world
        .cad_state
        .multi_body
        .prior_sibling_aabb
        .ok_or_else(|| StepError::MissingState("prior_sibling_aabb".to_string()))?;
    let sibling_bi = world.cad_state.multi_body.sibling_body_index;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("sibling clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("sibling setup inspect failed: {e}")))?;
    let sibling_inst = clr
        .instances
        .iter()
        .find(|inst| inst.body_index == Some(sibling_bi))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "sibling body #{sibling_bi} missing from SetupClearanceReport instances"
            ))
        })?;
    let actual = wcs_aabb_to_world(sibling_inst.aabb_min_wcs, sibling_inst.aabb_max_wcs, &insp);
    let min_err = (actual.min - prior_aabb.min).abs().max_element();
    let max_err = (actual.max - prior_aabb.max).abs().max_element();
    world.record_observation(
        "multibody.sibling_max_drift_mm",
        format!("{:.4}", min_err.max(max_err)),
    );
    if min_err > MULTIBODY_POS_TOL_MM || max_err > MULTIBODY_POS_TOL_MM {
        return Err(StepError::Assertion(format!(
            "sibling body moved unexpectedly: actual {:?}..{:?}, prior {:?}..{:?}",
            actual.min, actual.max, prior_aabb.min, prior_aabb.max
        )));
    }
    Ok(())
}

fn then_op_aligns_with_moved_body(world: &mut BddWorld) -> Result<(), StepError> {
    let (prior_aabb, shift, op_idx) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let prior_aabb = world
            .cad_state
            .multi_body
            .moved_body_prior_aabb
            .ok_or_else(|| StepError::MissingState("moved_body_prior_aabb".to_string()))?;
        let shift = world.cad_state.multi_body.moved_body_shift_xy;
        let op_id = &world.cad_state.multi_body.bound_op_id;
        let op_idx = project.setups[0]
            .operations
            .iter()
            .position(|o| o.id == *op_id)
            .ok_or_else(|| StepError::MissingState(format!("op '{op_id}'")))?;
        (prior_aabb, shift, op_idx)
    };

    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("moved body setup inspect failed: {e}")))?;
    let tp_rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, op_idx, false))?
        .map_err(|e| StepError::Assertion(format!("moved body toolpath inspect failed: {e}")))?;
    if tp_rep.summary.cut_move_count + tp_rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "generated contour toolpath has zero cutting segments".to_string(),
        ));
    }
    let cut_aabb_world = wcs_aabb_to_world(
        tp_rep.cutting_bounds_min_wcs,
        tp_rep.cutting_bounds_max_wcs,
        &insp,
    );
    let tp_center_world = DVec2::new(cut_aabb_world.center().x, cut_aabb_world.center().y);
    let prior_center = DVec2::new(prior_aabb.center().x, prior_aabb.center().y);
    let expected_new_center = prior_center + shift;
    world.record_observation(
        "multibody.moved_op_center_world_xy",
        format!(
            "({:.2}, {:.2}) vs expected ({:.2}, {:.2})",
            tp_center_world.x, tp_center_world.y, expected_new_center.x, expected_new_center.y
        ),
    );

    // Allow 2.0 mm tolerance for lead-in/lead-out asymmetry on the outer contour
    verify_toolpath_aligned_with_moved_body(tp_center_world, expected_new_center, prior_center, 2.0)
}

// ── Scenario 4: Reload one part model in a multi-model project ───────────────────────────────────

fn given_two_model_project_with_placements_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s4_lx_mm", 56.0, 72.0, 2.0);
    let ly = world.rng.f64_step("s4_ly_mm", 44.0, 56.0, 2.0);
    let lz = world.rng.f64_step("s4_lz_mm", 10.0, 16.0, 2.0);
    let bore_r = world.rng.f64_step("s4_bore_r_mm", 3.5, 5.0, 0.5);
    let bore_a_x = lx * 0.42;
    let bore_a_y = ly * 0.45;
    let bore_b_x = lx * 0.55;
    let bore_b_y = ly * 0.52;
    let shift_a_x = world.rng.f64_step("s4_place_a_x", -10.0, 10.0, 2.0);
    let shift_b_x = lx + world.rng.f64_step("s4_place_b_gap", 20.0, 32.0, 2.0);
    let shift_b_y = world.rng.f64_step("s4_place_b_y", -8.0, 12.0, 2.0);

    let step_a = build_parametric_plate_step(
        "part_a_v1.step",
        [lx, ly, lz],
        0.0,
        &[(bore_a_x, bore_a_y, bore_r)],
        &[],
        false,
    )?;
    let step_b = build_parametric_plate_step(
        "part_b.step",
        [lx, ly, lz],
        0.0,
        &[(bore_b_x, bore_b_y, bore_r)],
        &[],
        false,
    )?;
    let bytes_a = step_a.into_bytes();
    let bytes_b = step_b.into_bytes();

    let doc_a = world.driver.import_step("part_a_v1.step", &bytes_a)?;
    let doc_b = world.driver.import_step("part_b.step", &bytes_b)?;
    world.mark_driver_exercised();

    let bore_a_fid = doc_a
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .map(|f| f.id)
        .ok_or_else(|| StepError::Execution("part_a missing internal bore face".into()))?;
    let bore_b_fid = doc_b
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .map(|f| f.id)
        .ok_or_else(|| StepError::Execution("part_b missing internal bore face".into()))?;

    let bind_a = doc_a
        .bind_face_for_model(Some("part_a"), bore_a_fid)
        .ok_or_else(|| StepError::Execution("bind part_a bore".into()))?;
    let bind_b = doc_b
        .bind_face_for_model(Some("part_b"), bore_b_fid)
        .ok_or_else(|| StepError::Execution("bind part_b bore".into()))?;

    let mut project = ProjectDocument::new("Two-Model Selective Reload");
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a_v1.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));

    let drill = twist_drill("drill_bore", 2, bore_r * 2.0)
        .flute_length(lz + 12.0)
        .build();
    let drill_id = drill.id.clone();
    project.ensure_tool_embedded(&drill);

    let place_a = SetupPartPlacement {
        model_id: "part_a".to_string(),
        body_index: None,
        body_name_hint: None,
        included: true,
        transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [shift_a_x, 0.0, 0.0]),
        ..SetupPartPlacement::default()
    };
    let place_b = SetupPartPlacement {
        model_id: "part_b".to_string(),
        body_index: None,
        body_name_hint: None,
        included: true,
        transform: SetupModelTransform::with_euler_deg(
            [0.0, 0.0, 0.0],
            [shift_b_x, shift_b_y, 0.0],
        ),
        ..SetupPartPlacement::default()
    };
    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.part_placements = vec![place_a, place_b.clone()];

    let mut op_a = Operation::new("op_drill_a", "Drill Part A", OperationKind::DrillBore);
    op_a.tool_id = Some(drill_id.clone());
    op_a.selections
        .push(GeometrySelectionItem::CylindricalHole { binding: bind_a });
    op_a.runtime_status = OperationStatus::Clean;

    let mut op_b = Operation::new("op_drill_b", "Drill Part B", OperationKind::DrillBore);
    op_b.tool_id = Some(drill_id);
    op_b.selections
        .push(GeometrySelectionItem::CylindricalHole { binding: bind_b });
    op_b.runtime_status = OperationStatus::Clean;

    let sibling_selections_before = op_b.selections.clone();
    setup.operations = vec![op_a, op_b];
    project.setups = vec![setup];

    world.cad_state.multi_body = MultiBodyStepState {
        part_a_dims: [lx, ly, lz],
        part_a_bore_v1_xy: DVec2::new(bore_a_x, bore_a_y),
        part_a_bore_radius: bore_r,
        op_a_id: "op_drill_a".to_string(),
        op_b_id: "op_drill_b".to_string(),
        sibling_placement_before: Some(place_b),
        sibling_selections_before,
        ..MultiBodyStepState::default()
    };
    world.cad_doc = Some(doc_a);
    world.install_project(project);
    world.set_primary_model_bytes("part_a_v1.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    world.cad_revision = 1;
    Ok(())
}

fn when_reload_first_model_with_moved_feature(world: &mut BddWorld) -> Result<(), StepError> {
    let dims = world.cad_state.multi_body.part_a_dims;
    let v1 = world.cad_state.multi_body.part_a_bore_v1_xy;
    let bore_r = world.cad_state.multi_body.part_a_bore_radius;
    let dx = world.rng.f64_step("s4_bore_move_dx", 3.0, 6.0, 0.5);
    let dy = world.rng.f64_step("s4_bore_move_dy", 2.5, 5.5, 0.5);
    let v2 = DVec2::new(v1.x + dx, v1.y + dy);

    let step_v2 = build_parametric_plate_step(
        "part_a_v2.step",
        dims,
        0.0,
        &[(v2.x, v2.y, bore_r)],
        &[],
        false,
    )?;
    let v2_bytes = step_v2.into_bytes();

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.reload_project_model(
        &mut project,
        "part_a",
        "part_a_v2.step",
        &v2_bytes,
        &world.model_files,
    )?;
    world.mark_driver_exercised();

    world.cad_state.multi_body.part_a_bore_v2_xy = v2;
    world.cad_state.multi_body.reloaded_part_a_doc = Some(outcome.cad_doc.clone());
    world.set_primary_model_bytes("part_a_v2.step", v2_bytes);
    world.cad_doc = Some(outcome.cad_doc);
    world.install_project(project);
    world.cad_revision += 1;
    Ok(())
}

/// Public verifier checking reloaded model's op rebound to moved bore and is Dirty (reusable step library).
pub fn verify_reloaded_model_op_rebound_and_dirty(
    op_a: &Operation,
    reloaded_doc: &CadDocument,
    expected_new_xy: DVec2,
    tol_mm: f64,
) -> Result<(), StepError> {
    if op_a.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "reloaded operation '{}' expected status Dirty, got {:?}",
            op_a.id, op_a.runtime_status
        )));
    }
    let Some(GeometrySelectionItem::CylindricalHole { binding }) = op_a.selections.first() else {
        return Err(StepError::Assertion(format!(
            "reloaded operation '{}' missing CylindricalHole selection",
            op_a.id
        )));
    };
    let face = reloaded_doc
        .face(chip_cad::FaceId(binding.last_index))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "rebound face #{} missing in reloaded model",
                binding.last_index
            ))
        })?;
    let SurfaceKind::Cylinder {
        axis_origin_mm,
        is_internal: true,
        ..
    } = face.surface
    else {
        return Err(StepError::Assertion(
            "rebound face is not an internal cylindrical bore".to_string(),
        ));
    };
    let actual_xy = DVec2::new(axis_origin_mm.x, axis_origin_mm.y);
    let err = (actual_xy - expected_new_xy).length();
    if err > tol_mm {
        return Err(StepError::Assertion(format!(
            "rebound bore XY ({:.3}, {:.3}) differs from moved bore ({:.3}, {:.3}) by {:.4} mm > tol {:.4} mm",
            actual_xy.x, actual_xy.y, expected_new_xy.x, expected_new_xy.y, err, tol_mm
        )));
    }
    Ok(())
}

/// Public verifier checking untouched sibling model preserved placement, selections, and Clean status (reusable step library).
pub fn verify_sibling_model_preserved_on_reload(
    project: &ProjectDocument,
    sibling_model_id: &str,
    expected_placement: &SetupPartPlacement,
    op_b: &Operation,
    expected_selections: &[GeometrySelectionItem],
) -> Result<(), StepError> {
    let actual_pl = project.setups[0]
        .part_placements
        .iter()
        .find(|p| p.model_id == sibling_model_id && p.body_index.is_none())
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "sibling placement for '{sibling_model_id}' missing after reload"
            ))
        })?;
    if actual_pl != expected_placement {
        return Err(StepError::Assertion(format!(
            "sibling placement mutated by reload: got {actual_pl:?}, expected {expected_placement:?}"
        )));
    }
    if op_b.selections != expected_selections {
        return Err(StepError::Assertion(format!(
            "sibling op '{}' selections were altered by reloading another model",
            op_b.id
        )));
    }
    if op_b.runtime_status != OperationStatus::Clean {
        return Err(StepError::Assertion(format!(
            "sibling op '{}' was unexpectedly invalidated (status {:?}, expected Clean)",
            op_b.id, op_b.runtime_status
        )));
    }
    Ok(())
}

fn then_reloaded_op_rebinds_and_flagged_dirty(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = &world.cad_state.multi_body;
    let doc_a = st
        .reloaded_part_a_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_part_a_doc".to_string()))?;
    let op_a = project.setups[0]
        .operations
        .iter()
        .find(|o| o.id == st.op_a_id)
        .ok_or_else(|| StepError::MissingState(st.op_a_id.clone()))?;
    verify_reloaded_model_op_rebound_and_dirty(
        op_a,
        doc_a,
        st.part_a_bore_v2_xy,
        MULTIBODY_POS_TOL_MM,
    )
}

fn then_sibling_model_preserves_placement_and_selections(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = &world.cad_state.multi_body;
    let expected_pl = st
        .sibling_placement_before
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sibling_placement_before".to_string()))?;
    let op_b = project.setups[0]
        .operations
        .iter()
        .find(|o| o.id == st.op_b_id)
        .ok_or_else(|| StepError::MissingState(st.op_b_id.clone()))?;
    verify_sibling_model_preserved_on_reload(
        project,
        "part_b",
        expected_pl,
        op_b,
        &st.sibling_selections_before,
    )
}
