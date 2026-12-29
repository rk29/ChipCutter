//! STEP import geometric integrity and associative CAD reload rebinding BDD steps.

use std::sync::atomic::AtomicBool;

#[cfg(test)]
use chip_cad::CadDocument;
use chip_cad::{FaceId, SurfaceKind, group_coaxial_holes};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot,
    generate_operation_toolpath,
};
use chip_math::{DVec2, DVec3, DisplayUnit};
use chip_project::{ModelEntry, OperationReloadOutcome, ProjectDocument, compute_sha256_hex};
use chip_tools::{CoolantMode, CuttingPreset, SurfaceSpeedPresetSpec, Tool};

use crate::{
    builders::{geometry::build_parametric_plate_step, tools::twist_drill},
    registry::{StepError, StepRegistry},
    steps::params::{
        ImportCadMeshAssetKind, ImportVectorToolAssetKind, OperationFlagStatus, StepRevisionChange,
    },
    world::{BddWorld, ReloadRebindState, StepIntegrityState},
};

/// Geometric Z-bound tolerance for STEP import verification (`<= 0.005 mm`).
pub const STEP_Z_BOUND_TOL_MM: f64 = 0.005;
/// Stray-vertex margin outside generated part bounds (`<= 0.02 mm`).
pub const STEP_STRAY_BOUND_TOL_MM: f64 = 0.02;

pub fn register(reg: &mut StepRegistry) {
    // STEP import geometric integrity + unified asset import template
    reg.given(
        "a STEP model containing cylindrical through-holes and cylindrical counterbores with generated dimensions",
        given_step_model_with_holes_and_counterbores,
    );
    reg.when_param(
        "I import the {asset:ImportCadMeshAssetKind}",
        when_import_cad_mesh_asset,
    );
    reg.when_param(
        "I import the {asset:ImportVectorToolAssetKind}",
        when_import_vector_tool_asset,
    );
    reg.then(
        "every cylindrical bore and counterbore is closed without stray surface artifacts extending outside the generated part bounds",
        then_cylindrical_bores_and_counterbores_clean,
    );

    // Associative CAD reload rebinding & post-reload hole status
    reg.given(
        "a project referencing an initial STEP model with a generated hole operation bound to a cylindrical bore",
        given_project_with_initial_step_and_hole_op,
    );
    reg.when_param(
        "I reload a revised STEP model with {change:StepRevisionChange}",
        when_reload_revised_step_model,
    );
    reg.then(
        "the hole operation automatically rebinds to the moved bore in the revised model",
        then_hole_op_rebound_to_moved_bore,
    );
    reg.then_param(
        "the hole operation is flagged as {status:OperationFlagStatus}",
        then_hole_op_flagged_status,
    );
}

fn when_import_cad_mesh_asset(
    world: &mut BddWorld,
    asset: ImportCadMeshAssetKind,
) -> Result<(), StepError> {
    match asset {
        ImportCadMeshAssetKind::StepModel => when_import_step_model(world),
        ImportCadMeshAssetKind::MultiBodyStep | ImportCadMeshAssetKind::StepAssembly => {
            super::multi_body_step::when_import_multi_body_or_assembly_step(world)
        }
        ImportCadMeshAssetKind::TriangleMeshInchOverride => {
            super::mesh_and_transforms::when_import_triangle_mesh_inch_override(world)
        }
        ImportCadMeshAssetKind::ThreeMfNativeUnits => {
            super::mesh_formats::when_import_3mf_native_units(world)
        }
        ImportCadMeshAssetKind::ThreeMfMultiObject => {
            super::mesh_formats::when_import_3mf_multi_object(world)
        }
        ImportCadMeshAssetKind::ObjNgonMesh => {
            super::mesh_formats::when_import_obj_ngon_mesh(world)
        }
    }
}

fn when_import_vector_tool_asset(
    world: &mut BddWorld,
    asset: ImportVectorToolAssetKind,
) -> Result<(), StepError> {
    match asset {
        ImportVectorToolAssetKind::DxfInchOverride => {
            crate::steps::sketches::when_import_dxf_with_inch_override(world)
        }
        ImportVectorToolAssetKind::SvgWithDpiScale => {
            crate::steps::sketches::when_import_svg_with_dpi(world)
        }
        ImportVectorToolAssetKind::DxfArcsSplinesBlocks => {
            crate::steps::sketches_vector_and_fonts::when_import_dxf_arcs_splines_blocks(world)
        }
        ImportVectorToolAssetKind::SvgNestedTransforms => {
            crate::steps::sketches_vector_and_fonts::when_import_svg_nested_transforms(world)
        }
        ImportVectorToolAssetKind::Fusion360ToolLibrary => {
            crate::steps::cam_2d::when_import_fusion_library(world)
        }
        ImportVectorToolAssetKind::Fusion360JsonLibrary => {
            crate::steps::project_bundles_and_imports::when_import_fusion_json_library(world)
        }
    }
}

fn when_reload_revised_step_model(
    world: &mut BddWorld,
    change: StepRevisionChange,
) -> Result<(), StepError> {
    match change {
        StepRevisionChange::MovedBore => when_reload_revised_step_with_moved_bore(world),
        StepRevisionChange::RemovedBore => {
            super::mesh_and_transforms::when_reload_revised_step_with_removed_bore(world)
        }
        StepRevisionChange::ShiftedTopPlanarFaceHeight => {
            crate::steps::sketches::when_reload_step_with_changed_top_height(world)
        }
        StepRevisionChange::ShiftedLoopEdge => {
            super::mesh_formats::when_reload_revised_step_with_shifted_loop_edge(world)
        }
        StepRevisionChange::RemovedEdgeLoop => {
            super::step_topology::when_reload_revised_step_removed_edge_loop(world)
        }
        StepRevisionChange::AmbiguousFaceRematch => {
            super::step_topology::when_reload_revised_step_ambiguous_face_rematch(world)
        }
    }
}

fn then_hole_op_flagged_status(
    world: &mut BddWorld,
    status: OperationFlagStatus,
) -> Result<(), StepError> {
    match status {
        OperationFlagStatus::OutOfDateNeedsRegen => then_hole_op_flagged_out_of_date(world),
        OperationFlagStatus::NeedsReselection => {
            super::mesh_and_transforms::then_hole_op_flagged_needs_reselection(world)
        }
    }
}

fn given_step_model_with_holes_and_counterbores(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("plate_length_x_mm", 80.0, 120.0, 2.0);
    let ly = world.rng.f64_step("plate_width_y_mm", 60.0, 90.0, 2.0);
    let lz = world.rng.f64_step("plate_height_z_mm", 12.0, 22.0, 1.0);
    let z_base = world.rng.f64_step("plate_z_base_mm", 0.0, 4.0, 0.5);

    let through_count = world.rng.usize_range("through_hole_count", 2, 3);
    let thru_dia = world
        .rng
        .f64_step("through_hole_diameter_mm", 5.0, 9.0, 0.5);
    let thru_r = 0.5 * thru_dia;

    let cb_count = world.rng.usize_range("counterbore_count", 1, 2);
    let cb_dia = world
        .rng
        .f64_step("counterbore_diameter_mm", 11.0, 16.0, 0.5);
    let cb_r = 0.5 * cb_dia;
    let pilot_dia = world
        .rng
        .f64_step("counterbore_pilot_diameter_mm", 4.5, 7.0, 0.5);
    let pilot_r = 0.5 * pilot_dia;
    let cb_depth = world
        .rng
        .f64_step("counterbore_depth_mm", 3.5, (lz * 0.45).max(4.0), 0.5);

    // Place through-holes on the lower-Y row and counterbores on the upper-Y row with generous clearance.
    let mut through_holes = Vec::with_capacity(through_count);
    for i in 0..through_count {
        let frac = (i as f64 + 1.0) / (through_count as f64 + 1.0);
        let cx = lx * frac;
        let cy = ly * 0.27;
        through_holes.push((cx, cy, thru_r));
    }

    let mut counterbores = Vec::with_capacity(cb_count);
    for i in 0..cb_count {
        let frac = (i as f64 + 1.0) / (cb_count as f64 + 1.0);
        let cx = lx * frac;
        let cy = ly * 0.72;
        counterbores.push((cx, cy, cb_r, pilot_r, cb_depth));
    }

    let step_text = build_parametric_plate_step(
        "bdd_integrity_plate.step",
        [lx, ly, lz],
        z_base,
        &through_holes,
        &counterbores,
        false,
    )?;

    world.step_integrity = Some(StepIntegrityState {
        step_text,
        length_x_mm: lx,
        width_y_mm: ly,
        height_z_mm: lz,
        z_base_mm: z_base,
        through_holes,
        counterbores,
    });
    world.cam_2d.expected_model_bounds_check = Some(then_imported_bbox_matches_vertical_bounds);
    Ok(())
}

fn when_import_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cad_state.inch_step_text.is_some() {
        return super::units_measure::when_import_imperial_step_model(world);
    }
    when_import_step_model_into_project(world)
}

fn when_import_step_model_into_project(world: &mut BddWorld) -> Result<(), StepError> {
    let step_bytes = world
        .step_integrity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("step_integrity".to_string()))?
        .step_text
        .as_bytes()
        .to_vec();

    let doc = world
        .driver
        .import_step("bdd_integrity_plate.step", &step_bytes)?;
    world.mark_driver_exercised();

    let sha = compute_sha256_hex(&step_bytes);
    let mut project = ProjectDocument::new("STEP Integrity Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_integrity_plate.step", &sha));

    world.cad_doc = Some(doc);
    world.install_project(project);
    world.set_primary_model_bytes("bdd_integrity_plate.step", step_bytes);
    world.cad_revision = 1;
    Ok(())
}

/// Verifies `doc.aabb_mm` vertical bounds `[min.z, max.z]` match `[expected_z_min, expected_z_max]`
/// within `tol_mm`. Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_step_vertical_bounds(
    doc: &CadDocument,
    expected_z_min: f64,
    expected_z_max: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if !doc.aabb_mm.is_valid() {
        return Err(StepError::Assertion(
            "imported CAD document has invalid/empty bounding box".to_string(),
        ));
    }
    let min_err = (doc.aabb_mm.min.z - expected_z_min).abs();
    let max_err = (doc.aabb_mm.max.z - expected_z_max).abs();
    if min_err > tol_mm || max_err > tol_mm {
        return Err(StepError::Assertion(format!(
            "imported Z bounds [{:.5}, {:.5}] differ from generated [{:.5}, {:.5}] (errs {:.5}/{:.5} mm > tol {:.5} mm)",
            doc.aabb_mm.min.z,
            doc.aabb_mm.max.z,
            expected_z_min,
            expected_z_max,
            min_err,
            max_err,
            tol_mm
        )));
    }
    Ok(())
}

/// Verifies every expected cylindrical bore & counterbore is recognized as a closed coaxial cylinder
/// and that no tessellated surface vertex strays outside `[0..lx] x [0..ly] x [z_base..z_base+lz]`.
#[cfg(test)]
pub fn verify_step_bores_and_no_stray_artifacts(
    doc: &CadDocument,
    state: &StepIntegrityState,
    stray_tol_mm: f64,
) -> Result<(), StepError> {
    if doc.render_mesh.vertices.is_empty() {
        return Err(StepError::Assertion(
            "imported STEP render mesh has zero vertices".to_string(),
        ));
    }

    let z_min = state.z_base_mm;
    let z_max = state.z_base_mm + state.height_z_mm;

    for (idx, v) in doc.render_mesh.vertices.iter().enumerate() {
        let x = f64::from(v.position_mm[0]);
        let y = f64::from(v.position_mm[1]);
        let z = f64::from(v.position_mm[2]);
        if !x.is_finite()
            || !y.is_finite()
            || !z.is_finite()
            || x < -stray_tol_mm
            || x > state.length_x_mm + stray_tol_mm
            || y < -stray_tol_mm
            || y > state.width_y_mm + stray_tol_mm
            || z < z_min - stray_tol_mm
            || z > z_max + stray_tol_mm
        {
            return Err(StepError::Assertion(format!(
                "stray tessellation vertex #{idx} at ({x:.4}, {y:.4}, {z:.4}) lies outside part bounds [0..{:.2}] x [0..{:.2}] x [{z_min:.2}..{z_max:.2}]",
                state.length_x_mm, state.width_y_mm
            )));
        }
    }

    let cyl_ids: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .map(|f| f.id)
        .collect();
    let holes = group_coaxial_holes(doc, &cyl_ids, DVec3::Z);
    // Expected coaxial cylinder groups: each through-hole + each counterbore (outer + pilot coaxial bores)
    for &(cx, cy, r) in &state.through_holes {
        let matched = holes.iter().any(|h| {
            let d_xy = DVec2::new(h.axis_origin_mm.x - cx, h.axis_origin_mm.y - cy).length();
            d_xy <= 0.15 && (h.radius_mm - r).abs() <= 0.05 && !h.faces.is_empty()
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "missing closed cylindrical through-hole at ({cx:.2}, {cy:.2}) R={r:.2} mm"
            )));
        }
        verify_bore_wall_360_coverage(doc, cx, cy, r, z_min, z_max)?;
    }

    for &(cx, cy, r_cb, r_pilot, cb_depth) in &state.counterbores {
        let z_floor = z_max - cb_depth;
        let matched_cb = holes.iter().any(|h| {
            let d_xy = DVec2::new(h.axis_origin_mm.x - cx, h.axis_origin_mm.y - cy).length();
            d_xy <= 0.15 && (h.radius_mm - r_cb).abs() <= 0.05 && !h.faces.is_empty()
        });
        let matched_pilot = holes.iter().any(|h| {
            let d_xy = DVec2::new(h.axis_origin_mm.x - cx, h.axis_origin_mm.y - cy).length();
            d_xy <= 0.15 && (h.radius_mm - r_pilot).abs() <= 0.05 && !h.faces.is_empty()
        });
        if !matched_cb || !matched_pilot {
            return Err(StepError::Assertion(format!(
                "missing closed counterbore at ({cx:.2}, {cy:.2}) cb_R={r_cb:.2}/pilot_R={r_pilot:.2} (matched_cb={matched_cb}, matched_pilot={matched_pilot})"
            )));
        }
        verify_bore_wall_360_coverage(doc, cx, cy, r_cb, z_floor, z_max)?;
        verify_bore_wall_360_coverage(doc, cx, cy, r_pilot, z_min, z_floor)?;
    }

    Ok(())
}

/// Checks that cylindrical wall tessellation around `(cx, cy)` of radius `r` covers all 4 angular
/// quadrants (proving closed 360° bore closure without missing half-cylinder arcs).
#[cfg(test)]
fn verify_bore_wall_360_coverage(
    doc: &CadDocument,
    cx: f64,
    cy: f64,
    r: f64,
    z_lo: f64,
    z_hi: f64,
) -> Result<(), StepError> {
    let mut quadrants = [false; 4];
    for face in &doc.faces {
        if let SurfaceKind::Cylinder {
            axis_origin_mm,
            radius_mm,
            ..
        } = face.surface
        {
            let d_xy = DVec2::new(axis_origin_mm.x - cx, axis_origin_mm.y - cy).length();
            if d_xy <= 0.15
                && (radius_mm - r).abs() <= 0.05
                && face.aabb_mm.min.z >= z_lo - 0.1
                && face.aabb_mm.max.z <= z_hi + 0.1
            {
                let fid = face.id.0;
                for v in doc.render_mesh.vertices.iter().filter(|v| v.face_id == fid) {
                    let dx = f64::from(v.position_mm[0]) - cx;
                    let dy = f64::from(v.position_mm[1]) - cy;
                    let ang = dy.atan2(dx).rem_euclid(std::f64::consts::TAU);
                    let q = ((ang / std::f64::consts::FRAC_PI_2).floor() as usize).min(3);
                    quadrants[q] = true;
                }
            }
        }
    }
    if !quadrants.iter().all(|&q| q) {
        return Err(StepError::Assertion(format!(
            "cylindrical bore at ({cx:.2}, {cy:.2}) R={r:.2} is not closed across all 4 quadrants: {quadrants:?}"
        )));
    }
    Ok(())
}

fn then_imported_bbox_matches_vertical_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let (expected_z_min, expected_z_max) = {
        let st = world
            .step_integrity
            .as_ref()
            .ok_or_else(|| StepError::MissingState("step_integrity".to_string()))?;
        (st.z_base_mm, st.z_base_mm + st.height_z_mm)
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("STEP query_cad_inspection failed: {e}")))?;
    world.record_observation(
        "step_import.z_range_mm",
        format!("[{:.5}, {:.5}]", rep.z_range_mm[0], rep.z_range_mm[1]),
    );
    let min_err = (rep.z_range_mm[0] - expected_z_min).abs();
    let max_err = (rep.z_range_mm[1] - expected_z_max).abs();
    if min_err > STEP_Z_BOUND_TOL_MM || max_err > STEP_Z_BOUND_TOL_MM {
        return Err(StepError::Assertion(format!(
            "imported Z bounds [{:.5}, {:.5}] differ from generated [{expected_z_min:.5}, {expected_z_max:.5}] (errs {min_err:.5}/{max_err:.5} mm > tol {STEP_Z_BOUND_TOL_MM:.5} mm)",
            rep.z_range_mm[0], rep.z_range_mm[1]
        )));
    }
    Ok(())
}

fn then_cylindrical_bores_and_counterbores_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .step_integrity
        .clone()
        .ok_or_else(|| StepError::MissingState("step_integrity".to_string()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
        .map_err(|e| {
            StepError::Assertion(format!("STEP topology query_cad_inspection failed: {e}"))
        })?;
    world.record_observation(
        "step_import.logical_holes",
        rep.logical_coaxial_holes.len().to_string(),
    );
    world.record_observation(
        "step_import.all_normals_outward",
        rep.all_face_normals_outward.to_string(),
    );
    let z_min = st.z_base_mm;
    let z_max = st.z_base_mm + st.height_z_mm;
    if rep.aabb_min_mm[0] < -STEP_STRAY_BOUND_TOL_MM
        || rep.aabb_max_mm[0] > st.length_x_mm + STEP_STRAY_BOUND_TOL_MM
        || rep.aabb_min_mm[1] < -STEP_STRAY_BOUND_TOL_MM
        || rep.aabb_max_mm[1] > st.width_y_mm + STEP_STRAY_BOUND_TOL_MM
        || rep.aabb_min_mm[2] < z_min - STEP_STRAY_BOUND_TOL_MM
        || rep.aabb_max_mm[2] > z_max + STEP_STRAY_BOUND_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "imported STEP bounds {:?}..{:?} extend outside generated part bounds [0..{:.2}] x [0..{:.2}] x [{z_min:.2}..{z_max:.2}]",
            rep.aabb_min_mm, rep.aabb_max_mm, st.length_x_mm, st.width_y_mm
        )));
    }
    if !rep.all_face_normals_outward {
        return Err(StepError::Assertion(
            "imported STEP model reported non-outward face normals".to_string(),
        ));
    }
    for &(cx, cy, r) in &st.through_holes {
        let matched = rep.logical_coaxial_holes.iter().any(|h| {
            let d_xy = DVec2::new(h.axis_origin_mm[0] - cx, h.axis_origin_mm[1] - cy).length();
            d_xy <= 0.15 && (h.radius_mm - r).abs() <= 0.05 && !h.face_ids.is_empty()
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "missing closed cylindrical through-hole at ({cx:.2}, {cy:.2}) R={r:.2} mm"
            )));
        }
    }
    for &(cx, cy, r_cb, r_pilot, _cb_depth) in &st.counterbores {
        let matched_cb = rep.logical_coaxial_holes.iter().any(|h| {
            let d_xy = DVec2::new(h.axis_origin_mm[0] - cx, h.axis_origin_mm[1] - cy).length();
            d_xy <= 0.15 && (h.radius_mm - r_cb).abs() <= 0.05 && !h.face_ids.is_empty()
        });
        let matched_pilot = rep.logical_coaxial_holes.iter().any(|h| {
            let d_xy = DVec2::new(h.axis_origin_mm[0] - cx, h.axis_origin_mm[1] - cy).length();
            d_xy <= 0.15 && (h.radius_mm - r_pilot).abs() <= 0.05 && !h.face_ids.is_empty()
        });
        if !matched_cb || !matched_pilot {
            return Err(StepError::Assertion(format!(
                "missing closed counterbore at ({cx:.2}, {cy:.2}) cb_R={r_cb:.2}/pilot_R={r_pilot:.2} (matched_cb={matched_cb}, matched_pilot={matched_pilot})"
            )));
        }
    }
    if let Some(topo) = &rep.faces_topology {
        for f in topo {
            if f.is_periodic_surface && !f.periodic_seam_closed {
                return Err(StepError::Assertion(format!(
                    "cylindrical bore face #{} has open periodic seam",
                    f.face_id
                )));
            }
        }
    }
    Ok(())
}

// ── Associative CAD reload rebinding ─────────────────────────────────────────────────────────────

fn make_bdd_drill_tool(dia_mm: f64) -> Tool {
    twist_drill("bdd_drill", 1, dia_mm)
        .name(format!("{dia_mm:.1}mm Carbide Drill"))
        .coolant(CoolantMode::Flood)
        .flute_length(28.0)
        .stickout(30.0)
        .overall_length(60.0)
        .with_preset(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_drill_preset",
            name: "Al 6061 Drill",
            material: "Aluminum 6061",
            diameter_mm: dia_mm,
            flutes: 2,
            surface_speed_m_min: 100.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 3.0,
            default_stepover_mm: dia_mm * 0.5,
            coolant_override: None,
        }))
        .build()
}

fn given_project_with_initial_step_and_hole_op(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("reload_plate_x_mm", 85.0, 115.0, 2.0);
    let ly = world.rng.f64_step("reload_plate_y_mm", 65.0, 85.0, 2.0);
    let lz = world.rng.f64_step("reload_plate_z_mm", 14.0, 20.0, 1.0);

    // Distinct diameter target bore so rematching is unambiguous against secondary mounting holes.
    let target_dia = world
        .rng
        .f64_step("target_bore_diameter_mm", 10.0, 14.0, 1.0);
    let target_r = 0.5 * target_dia;
    let old_cx = world.rng.f64_step("target_bore_old_x_mm", 28.0, 44.0, 1.0);
    let old_cy = world.rng.f64_step("target_bore_old_y_mm", 24.0, 42.0, 1.0);

    // Generate shift strictly inside `rematch_face`'s max_hole_shift_mm = (3.2 * r).clamp(6.0, 22.0)
    let dx = world.rng.f64_step("target_bore_shift_dx_mm", 1.5, 4.0, 0.5);
    let dy = world
        .rng
        .f64_step("target_bore_shift_dy_mm", -3.0, 3.0, 0.5);
    let new_cx = old_cx + dx;
    let new_cy = old_cy + dy;

    let other_holes = vec![(lx - 14.0, 14.0, 3.0), (lx - 14.0, ly - 14.0, 3.0)];
    let mut v1_holes = vec![(old_cx, old_cy, target_r)];
    v1_holes.extend(other_holes.iter().copied());

    let step_v1 = build_parametric_plate_step(
        "bdd_reload_v1.step",
        [lx, ly, lz],
        0.0,
        &v1_holes,
        &[],
        false,
    )?;
    let doc_v1 = crate::steps::common::load_step_doc("bdd_reload_v1.step", step_v1.as_bytes())?;

    let cyl_ids_v1: Vec<FaceId> = doc_v1
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .map(|f| f.id)
        .collect();
    let holes_v1 = group_coaxial_holes(&doc_v1, &cyl_ids_v1, DVec3::Z);
    let target_hole = holes_v1
        .iter()
        .find(|h| {
            DVec2::new(h.axis_origin_mm.x - old_cx, h.axis_origin_mm.y - old_cy).length() <= 0.2
                && (h.radius_mm - target_r).abs() <= 0.1
        })
        .ok_or_else(|| {
            StepError::Execution("could not locate generated target bore in Rev 1 STEP".to_string())
        })?;
    let binding = doc_v1.bind_face(target_hole.primary_face).ok_or_else(|| {
        StepError::Execution("failed to bind target cylindrical bore face in Rev 1".to_string())
    })?;

    let sha_v1 = compute_sha256_hex(step_v1.as_bytes());
    let mut project = ProjectDocument::new("Associative Reload Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_reload_v1.step", &sha_v1));

    let drill = make_bdd_drill_tool(target_dia.min(10.0));
    project.ensure_tool_embedded(&drill);

    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    let mut hole_op = Operation::new("op_hole_1", "Drill Target Bore", OperationKind::DrillBore);
    hole_op.tool_id = Some(drill.id.clone());
    hole_op.preset_id = drill.presets.first().map(|p| p.id.clone());
    hole_op
        .selections
        .push(GeometrySelectionItem::CylindricalHole { binding });

    // Generate the Rev 1 toolpath so the operation begins in a Clean state before reload!
    let resolved_v1 = setup
        .resolve_immutable(&doc_v1, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve Rev 1 setup: {e}")))?;
    let tp_v1 = generate_operation_toolpath(
        &doc_v1,
        &resolved_v1,
        &hole_op,
        &drill,
        DisplayUnit::Millimeter,
        true,
        &AtomicBool::new(false),
    )
    .map_err(|e| StepError::Execution(format!("generate Rev 1 hole toolpath: {e}")))?;
    let op_id = hole_op.id.clone();
    hole_op.runtime_status = OperationStatus::Clean;
    setup.operations.push(hole_op);
    project.setups = vec![setup];

    let mut direct_tps = std::collections::BTreeMap::new();
    direct_tps.insert(op_id, std::sync::Arc::new(tp_v1));
    let qctx = chip_project::QueryContext::empty()
        .with_primary_cad(&doc_v1)
        .with_direct_toolpaths(&direct_tps);
    let seg_count = match chip_project::ProjectSession::new(project.clone()).query(
        chip_project::ProjectQuery::InspectToolpathSummary {
            setup_idx: 0,
            op_idx: Some(0),
        },
        &qctx,
    ) {
        Ok(chip_project::QueryOutcome::ToolpathSummary(rep)) => {
            rep.operations.first().map_or(0, |o| o.segment_count)
        }
        Ok(_) => 0,
        Err(e) => {
            return Err(StepError::Execution(format!(
                "inspect Rev 1 hole toolpath summary: {e}"
            )));
        }
    };
    if seg_count == 0 {
        return Err(StepError::Execution(
            "Rev 1 hole operation generated zero segments".to_string(),
        ));
    }

    world.install_project(project);
    world.cad_doc = Some(doc_v1);
    world.set_primary_model_bytes("bdd_reload_v1.step", step_v1.into_bytes());
    world.cad_revision = 1;
    world.reload_rebind = Some(ReloadRebindState {
        plate_length_x_mm: lx,
        plate_width_y_mm: ly,
        plate_height_z_mm: lz,
        target_bore_new_xy: DVec2::new(new_cx, new_cy),
        target_bore_radius_mm: target_r,
        other_holes_xyr: other_holes,
        op_id: "op_hole_1".to_string(),
        reload_report: None,
    });
    Ok(())
}

fn when_reload_revised_step_with_moved_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .reload_rebind
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_rebind".to_string()))?
        .clone();

    let mut v2_holes = vec![(
        st.target_bore_new_xy.x,
        st.target_bore_new_xy.y,
        st.target_bore_radius_mm,
    )];
    v2_holes.extend(st.other_holes_xyr.iter().copied());

    // Permute shell face order in Rev 2 so FaceId indices genuinely shift, exercising true signature rebinding!
    let step_v2 = build_parametric_plate_step(
        "bdd_reload_v2.step",
        [
            st.plate_length_x_mm,
            st.plate_width_y_mm,
            st.plate_height_z_mm,
        ],
        0.0,
        &v2_holes,
        &[],
        true,
    )?;

    let (v1_name, v1_bytes) = world
        .primary_model_bytes
        .clone()
        .unwrap_or_else(|| ("bdd_reload_v1.step".to_string(), Vec::new()));
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let outcome = world.driver.reload_step(
        &mut project,
        &v1_name,
        &v1_bytes,
        "bdd_reload_v2.step",
        step_v2.as_bytes(),
        false,
    )?;
    world.mark_driver_exercised();

    if let Some(m) = project.models.first_mut() {
        m.path = "bdd_reload_v2.step".to_string();
    }
    world.install_project(project);
    world.cad_doc = Some(outcome.cad_doc);
    world.model_files.clear();
    world.set_primary_model_bytes("bdd_reload_v2.step", step_v2.into_bytes());
    world.cad_revision = world.cad_revision.saturating_add(1);
    if let Some(slot) = world.reload_rebind.as_mut() {
        slot.reload_report = Some(outcome.report);
    }
    Ok(())
}

fn then_hole_op_rebound_to_moved_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let (rebound_face_id, target_xy, target_r) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let st = world
            .reload_rebind
            .as_ref()
            .ok_or_else(|| StepError::MissingState("reload_rebind".to_string()))?;
        let report = st
            .reload_report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("reload_report".to_string()))?;

        if report.needs_repick_count != 0 {
            return Err(StepError::Assertion(format!(
                "expected zero NeedsRepick outcomes on moved bore within range, got {} ({:?})",
                report.needs_repick_count, report.operation_outcomes
            )));
        }
        let rebound_outcome = report.operation_outcomes.iter().any(
            |o| matches!(o, OperationReloadOutcome::ReboundDirty { op_id, .. } if op_id == &st.op_id),
        );
        if !rebound_outcome {
            return Err(StepError::Assertion(format!(
                "reload report did not record ReboundDirty for '{}': {:?}",
                st.op_id, report.operation_outcomes
            )));
        }

        let op = project
            .setups
            .first()
            .and_then(|s| s.operations.iter().find(|o| o.id == st.op_id))
            .ok_or_else(|| StepError::MissingState(format!("operation '{}'", st.op_id)))?;
        let binding = op
            .selections
            .iter()
            .find_map(|sel| match sel {
                GeometrySelectionItem::CylindricalHole { binding } => Some(binding),
                _ => None,
            })
            .ok_or_else(|| {
                StepError::Assertion(
                    "hole operation lost its CylindricalHole selection".to_string(),
                )
            })?;
        (
            binding.last_index,
            st.target_bore_new_xy,
            st.target_bore_radius_mm,
        )
    };

    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| {
            StepError::Assertion(format!("reloaded STEP query_cad_inspection failed: {e}"))
        })?;
    let hole = rep
        .logical_coaxial_holes
        .iter()
        .find(|h| h.face_ids.contains(&rebound_face_id))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "rebound FaceId({rebound_face_id}) does not match any cylindrical bore in revised STEP model"
            ))
        })?;
    world.record_observation(
        "reload.rebound_bore_xy",
        format!(
            "({:.3}, {:.3}) R={:.3}",
            hole.axis_origin_mm[0], hole.axis_origin_mm[1], hole.radius_mm
        ),
    );
    let err_xy = DVec2::new(
        hole.axis_origin_mm[0] - target_xy.x,
        hole.axis_origin_mm[1] - target_xy.y,
    )
    .length();
    if err_xy > 0.05 || (hole.radius_mm - target_r).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "rebound bore center ({:.3}, {:.3}) R={:.3} does not match moved bore ({:.3}, {:.3}) R={target_r:.3}",
            hole.axis_origin_mm[0],
            hole.axis_origin_mm[1],
            hole.radius_mm,
            target_xy.x,
            target_xy.y
        )));
    }
    Ok(())
}

fn then_hole_op_flagged_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .reload_rebind
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_rebind".to_string()))?;
    let op = project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == st.op_id))
        .ok_or_else(|| StepError::MissingState(format!("operation '{}'", st.op_id)))?;

    if op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "expected operation '{}' runtime_status == Dirty after CAD reload, got {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}
