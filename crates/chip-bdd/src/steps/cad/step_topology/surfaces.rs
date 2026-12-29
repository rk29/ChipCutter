//! STEP curved surface, multi-hole planar plate, nested SRRWT assembly, and stepped holed
//! cylinder BDD step handlers and verifiers.

use std::{collections::BTreeMap, f64::consts::PI};

use chip_cad::CadDocument;
#[cfg(test)]
use chip_cad::SurfaceKind;
use chip_cam::{BoxAnchor27, Setup, WcsOriginMode, WorkOffsetSlot};
use chip_math::DVec3;
#[cfg(test)]
use chip_math::{Aabb3, DVec2};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

use super::builders::{
    build_nested_srrwt_assembly_step, build_parametric_stepped_holed_cylinder_step,
    build_spherical_dome_step,
};
#[cfg(test)]
use crate::steps::cad::mesh_formats::verify_mesh_bounds_size;
use crate::{
    builders::geometry::build_parametric_plate_step,
    registry::{StepError, StepRegistry},
    steps::{
        cad::state::CAD_BOUND_TOL_MM,
        params::{CurvedStepKind, StepSurfaceAssetKind},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Curved STEP surface outline (`freeform-curved-step`, `spherical-dome-step`)
    reg.given_param(
        "a {asset:CurvedStepKind} file on disk with generated dimensions",
        given_curved_step_file,
    );
    reg.when_param(
        "I import the {asset:StepSurfaceAssetKind}",
        when_import_step_surface_asset,
    );
    reg.then_param(
        "the imported {asset:CurvedStepKind} model preserves its curved surface geometry and bounding dimensions within geometric tolerance",
        then_single_curved_step_model_verified,
    );

    // Multi-hole planar plate STEP
    reg.given(
        "a STEP planar plate file on disk containing multiple internal through-holes at generated positions",
        given_multi_hole_planar_plate_step,
    );
    reg.then(
        "every internal through-hole opening on the planar face is preserved as an uncovered inner loop",
        then_every_internal_hole_opening_preserved,
    );

    // Nested transformed STEP assembly
    reg.given(
        "a nested STEP assembly file on disk with multi-level component placement transforms",
        given_nested_transformed_step_assembly,
    );
    reg.then(
        "every nested assembly component resolves to its expected transformed location",
        then_nested_assembly_components_resolved,
    );

    // Stepped periodic cylinder with radial cutout window
    reg.given(
        "a STEP stepped cylinder file on disk containing a radial cutout window at generated dimensions",
        given_stepped_holed_cylinder_step,
    );
    reg.then(
        "the stepped cylinder preserves its expected net cylindrical surface area and cutout opening",
        then_stepped_cylinder_preserves_area_and_cutout,
    );
}

fn given_curved_step_file(world: &mut BddWorld, asset: CurvedStepKind) -> Result<(), StepError> {
    match asset {
        CurvedStepKind::FreeformCurvedStep => {
            let freeform_step = chip_fixtures::sample_periodic_helical_sweep_step();
            let st = &mut world.cad_state.p45_m3;
            st.freeform_step_bytes = freeform_step.into_bytes();
            st.freeform_expected_size_mm = [30.8, 16.0, 40.0];
            st.imported_freeform = None;
        }
        CurvedStepKind::SphericalDomeStep => {
            let r_sphere = world.rng.f64_step("p45_sphere_r_mm", 14.0, 26.0, 2.0);
            let (sphere_step, sphere_size) = build_spherical_dome_step(r_sphere, 78.0);
            let st = &mut world.cad_state.p45_m3;
            st.sphere_step_bytes = sphere_step.into_bytes();
            st.sphere_expected_size_mm = sphere_size;
            st.imported_sphere = None;
        }
    }
    Ok(())
}

fn when_import_step_surface_asset(
    world: &mut BddWorld,
    asset: StepSurfaceAssetKind,
) -> Result<(), StepError> {
    match asset {
        StepSurfaceAssetKind::FreeformCurvedStep => {
            let bytes = world.cad_state.p45_m3.freeform_step_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("freeform_step_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_step("freeform_bspline_solid.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3.imported_freeform = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::SphericalDomeStep => {
            let bytes = world.cad_state.p45_m3.sphere_step_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("sphere_step_bytes".to_string()));
            }
            let doc = world.driver.import_step("spherical_dome.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_state.p45_m3.imported_sphere = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::MultiHolePlateStep => {
            let bytes = world.cad_state.p45_m3.multi_hole_step_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("multi_hole_step_bytes".to_string()));
            }
            let doc = world.driver.import_step("multi_hole_plate.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3.imported_multi_hole = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::NestedTransformedStepAssembly => {
            let bytes = world.cad_state.p45_m3.nested_asm_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("nested_asm_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_step("nested_srrwt_assembly.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3.imported_nested_asm = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::SteppedHoledCylinderStep => {
            let bytes = world.cad_state.p45_m3.stepped_cyl_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("stepped_cyl_bytes".to_string()));
            }
            let doc = world.driver.import_step("stepped_holed_cyl.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3.imported_stepped_cyl = Some(doc);
            Ok(())
        }
        StepSurfaceAssetKind::HighKnotBsplineStep => {
            let bytes = world.cad_state.p45_m3_extra.high_knot_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("high_knot_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_step("high_knot_bspline_wave.step", &bytes)?;
            world.mark_driver_exercised();
            world.cad_doc = Some(doc.clone());
            world.cad_state.p45_m3_extra.imported_high_knot = Some(doc);
            Ok(())
        }
    }
}

/// Verifies a single curved STEP model (`freeform-curved-step` or `spherical-dome-step`).
#[cfg(test)]
pub fn verify_single_curved_step_model(
    asset: CurvedStepKind,
    doc: &CadDocument,
    expected_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    match asset {
        CurvedStepKind::FreeformCurvedStep => {
            let f_sz = doc.aabb_mm.size();
            if (f_sz.z - expected_mm[2]).abs() > tol_mm
                || doc.aabb_mm.min.z < -tol_mm
                || doc.aabb_mm.max.z > expected_mm[2] + tol_mm
            {
                return Err(StepError::Assertion(format!(
                    "freeform periodic B-spline STEP Z bounds [{:.3}, {:.3}] (span {:.3} mm) != expected [0, {:.3}]",
                    doc.aabb_mm.min.z, doc.aabb_mm.max.z, f_sz.z, expected_mm[2]
                )));
            }
            let nurbs_face = doc
                .faces
                .iter()
                .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs) && f.area_mm2 > 1_000.0)
                .ok_or_else(|| {
                    StepError::Assertion(
                        "freeform periodic B-spline STEP missing full NURBS sweep face (area > 1000 mm^2)"
                            .to_string(),
                    )
                })?;
            if nurbs_face.aabb_mm.min.z < -tol_mm
                || nurbs_face.aabb_mm.max.z > expected_mm[2] + tol_mm
            {
                return Err(StepError::Assertion(format!(
                    "freeform NURBS face Z bounds [{:.3}, {:.3}] exceed trimmed [0, {:.3}]",
                    nurbs_face.aabb_mm.min.z, nurbs_face.aabb_mm.max.z, expected_mm[2]
                )));
            }
            let signed_vol: f64 = doc
                .render_mesh
                .pick_triangles
                .iter()
                .map(|t| t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0)
                .sum();
            let expected_vol = PI * 16.0 * expected_mm[2];
            if (signed_vol - expected_vol).abs() / expected_vol > 0.04 {
                return Err(StepError::Assertion(format!(
                    "freeform helical sweep signed volume {signed_vol:.2} mm^3 != expected {expected_vol:.2} mm^3"
                )));
            }
            Ok(())
        }
        CurvedStepKind::SphericalDomeStep => {
            verify_mesh_bounds_size(doc, expected_mm, tol_mm, "spherical dome STEP")?;
            let has_curved_dome = doc
                .faces
                .iter()
                .any(|f| !matches!(f.surface, SurfaceKind::Plane { .. }) && f.area_mm2 > 10.0);
            if !has_curved_dome {
                return Err(StepError::Assertion(
                    "spherical dome STEP missing curved spherical dome face with positive area"
                        .to_string(),
                ));
            }
            Ok(())
        }
    }
}

/// Legacy combined curved STEP verifier retained for unit test coverage.
#[cfg(test)]
pub fn verify_curved_step_models(
    freeform: &CadDocument,
    expected_freeform_mm: [f64; 3],
    sphere: &CadDocument,
    expected_sphere_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    verify_single_curved_step_model(
        CurvedStepKind::FreeformCurvedStep,
        freeform,
        expected_freeform_mm,
        tol_mm,
    )?;
    verify_single_curved_step_model(
        CurvedStepKind::SphericalDomeStep,
        sphere,
        expected_sphere_mm,
        tol_mm,
    )
}

fn inspect_surface_step_with_topology(
    world: &mut BddWorld,
    file_name: &str,
    bytes: &[u8],
    doc: &CadDocument,
) -> Result<crate::driver::measurement_queries_types::CadModelInspectionReport, StepError> {
    let empty_files = BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: None,
        cad_doc: Some(doc),
        primary_model_bytes: Some((file_name, bytes)),
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep = world
        .driver
        .query_cad_inspection(&env, None, true, None)?
        .map_err(|e| {
            StepError::Assertion(format!("query_cad_inspection('{file_name}') failed: {e}"))
        })?;
    world.mark_driver_exercised();
    Ok(rep)
}

fn then_single_curved_step_model_verified(
    world: &mut BddWorld,
    asset: CurvedStepKind,
) -> Result<(), StepError> {
    let (fname, bytes, doc, expected) = {
        let st = &world.cad_state.p45_m3;
        match asset {
            CurvedStepKind::FreeformCurvedStep => (
                "freeform_bspline_solid.step",
                st.freeform_step_bytes.clone(),
                st.imported_freeform
                    .clone()
                    .ok_or_else(|| StepError::MissingState("imported_freeform".to_string()))?,
                st.freeform_expected_size_mm,
            ),
            CurvedStepKind::SphericalDomeStep => (
                "spherical_dome.step",
                st.sphere_step_bytes.clone(),
                st.imported_sphere
                    .clone()
                    .ok_or_else(|| StepError::MissingState("imported_sphere".to_string()))?,
                st.sphere_expected_size_mm,
            ),
        }
    };
    let rep = inspect_surface_step_with_topology(world, fname, &bytes, &doc)?;
    let topo = rep.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion(format!("{fname}: inspection missing faces_topology"))
    })?;
    let tol_mm = 0.25;
    world.record_observation(
        "curved_step.size_mm",
        format!(
            "{:.3} x {:.3} x {:.3}",
            rep.size_mm[0], rep.size_mm[1], rep.size_mm[2]
        ),
    );
    match asset {
        CurvedStepKind::FreeformCurvedStep => {
            if (rep.size_mm[2] - expected[2]).abs() > tol_mm
                || rep.z_range_mm[0] < -tol_mm
                || rep.z_range_mm[1] > expected[2] + tol_mm
            {
                return Err(StepError::Assertion(format!(
                    "freeform periodic B-spline STEP Z bounds [{:.3}, {:.3}] (span {:.3} mm) != expected [0, {:.3}]",
                    rep.z_range_mm[0], rep.z_range_mm[1], rep.size_mm[2], expected[2]
                )));
            }
            let nurbs_face = topo
                .iter()
                .find(|f| f.surface_kind == "nurbs" && f.area_mm2 > 1_000.0)
                .ok_or_else(|| {
                    StepError::Assertion(
                        "freeform periodic B-spline STEP missing full NURBS sweep face (area > 1000 mm^2)"
                            .to_string(),
                    )
                })?;
            if nurbs_face.aabb_min_mm[2] < -tol_mm
                || nurbs_face.aabb_max_mm[2] > expected[2] + tol_mm
            {
                return Err(StepError::Assertion(format!(
                    "freeform NURBS face Z bounds [{:.3}, {:.3}] exceed trimmed [0, {:.3}]",
                    nurbs_face.aabb_min_mm[2], nurbs_face.aabb_max_mm[2], expected[2]
                )));
            }
            if !rep.all_face_normals_outward {
                return Err(StepError::Assertion(
                    "freeform periodic B-spline STEP reported inward-facing normals".to_string(),
                ));
            }
            Ok(())
        }
        CurvedStepKind::SphericalDomeStep => {
            let sz = rep.size_mm;
            if (sz[0] - expected[0]).abs() > tol_mm
                || (sz[1] - expected[1]).abs() > tol_mm
                || (sz[2] - expected[2]).abs() > tol_mm
            {
                return Err(StepError::Assertion(format!(
                    "spherical dome STEP bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
                    sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
                )));
            }
            let has_curved_dome = topo
                .iter()
                .any(|f| f.surface_kind != "plane" && f.area_mm2 > 10.0);
            if !has_curved_dome {
                return Err(StepError::Assertion(
                    "spherical dome STEP missing curved spherical dome face with positive area"
                        .to_string(),
                ));
            }
            Ok(())
        }
    }
}

// ── Multi-Hole Planar Plate STEP ─────────────────────────────────────────────────────────────────

fn given_multi_hole_planar_plate_step(world: &mut BddWorld) -> Result<(), StepError> {
    let cols = world.rng.usize_range("p45_mh_cols", 3, 4);
    let rows = world.rng.usize_range("p45_mh_rows", 3, 4);
    let pitch_x = world.rng.f64_step("p45_mh_pitch_x_mm", 20.0, 26.0, 2.0);
    let pitch_y = world.rng.f64_step("p45_mh_pitch_y_mm", 20.0, 26.0, 2.0);
    let hole_r = world.rng.f64_step("p45_mh_r_mm", 3.0, 5.0, 0.5);
    let lz = world.rng.f64_step("p45_mh_lz_mm", 8.0, 14.0, 2.0);

    let margin = hole_r + 10.0;
    let lx = 2.0 * margin + (cols.saturating_sub(1) as f64) * pitch_x;
    let ly = 2.0 * margin + (rows.saturating_sub(1) as f64) * pitch_y;
    let mut holes = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let cx = margin + (c as f64) * pitch_x;
            let cy = margin + (r as f64) * pitch_y;
            holes.push((cx, cy, hole_r));
        }
    }

    let step = build_parametric_plate_step(
        "multi_hole_plate.step",
        [lx, ly, lz],
        0.0,
        &holes,
        &[],
        false,
    )?;

    let st = &mut world.cad_state.p45_m3;
    st.multi_hole_step_bytes = step.into_bytes();
    st.multi_hole_plate_size_mm = [lx, ly, lz];
    st.multi_hole_centers_r = holes;
    st.imported_multi_hole = None;
    world.cam_2d.expected_model_bounds_check = Some(then_multi_hole_plate_bounds_match);
    Ok(())
}

fn then_multi_hole_plate_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected) = {
        let st = &world.cad_state.p45_m3;
        (
            st.multi_hole_step_bytes.clone(),
            st.imported_multi_hole
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_multi_hole".to_string()))?,
            st.multi_hole_plate_size_mm,
        )
    };
    let rep = inspect_surface_step_with_topology(world, "multi_hole_plate.step", &bytes, &doc)?;
    let sz = rep.size_mm;
    if (sz[0] - expected[0]).abs() > CAD_BOUND_TOL_MM
        || (sz[1] - expected[1]).abs() > CAD_BOUND_TOL_MM
        || (sz[2] - expected[2]).abs() > CAD_BOUND_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "multi-hole planar plate STEP bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
            sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
        )));
    }
    Ok(())
}

#[cfg(test)]
fn point_in_tri_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let s1 = (b - a).perp_dot(p - a);
    let s2 = (c - b).perp_dot(p - b);
    let s3 = (a - c).perp_dot(p - c);
    let has_neg = s1 < -1e-6 || s2 < -1e-6 || s3 < -1e-6;
    let has_pos = s1 > 1e-6 || s2 > 1e-6 || s3 > 1e-6;
    !(has_neg && has_pos)
}

/// Verifies every internal hole opening on the top planar face exists as an inner loop and is NOT
/// covered by any tessellated planar triangle.
#[cfg(test)]
pub fn verify_multi_hole_planar_openings(
    doc: &CadDocument,
    expected_holes: &[(f64, f64, f64)],
    plate_z: f64,
) -> Result<(), StepError> {
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - plate_z).abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Assertion("multi-hole plate missing top planar face".to_string())
        })?;
    if top_face.inner_loops.len() != expected_holes.len() {
        return Err(StepError::Assertion(format!(
            "top planar face expected {} inner hole loop(s), got {}",
            expected_holes.len(),
            top_face.inner_loops.len()
        )));
    }
    let top_tris: Vec<_> = doc
        .render_mesh
        .pick_triangles
        .iter()
        .filter(|t| t.face_id == top_face.id)
        .collect();
    if top_tris.is_empty() {
        return Err(StepError::Assertion(
            "top planar face has 0 tessellated triangles".to_string(),
        ));
    }
    for &(cx, cy, _r) in expected_holes {
        let p = DVec2::new(cx, cy);
        for tri in &top_tris {
            if point_in_tri_2d(
                p,
                DVec2::new(tri.v0_mm.x, tri.v0_mm.y),
                DVec2::new(tri.v1_mm.x, tri.v1_mm.y),
                DVec2::new(tri.v2_mm.x, tri.v2_mm.y),
            ) {
                return Err(StepError::Assertion(format!(
                    "planar triangle covers internal through-hole opening at ({cx:.2}, {cy:.2})"
                )));
            }
        }
    }
    Ok(())
}

fn then_every_internal_hole_opening_preserved(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected_hole_count, plate_z, expected_plate_area) = {
        let st = &world.cad_state.p45_m3;
        let full_rect = st.multi_hole_plate_size_mm[0] * st.multi_hole_plate_size_mm[1];
        let holes_area: f64 = st
            .multi_hole_centers_r
            .iter()
            .map(|&(_, _, r)| PI * r * r)
            .sum();
        (
            st.multi_hole_step_bytes.clone(),
            st.imported_multi_hole
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_multi_hole".to_string()))?,
            st.multi_hole_centers_r.len(),
            st.multi_hole_plate_size_mm[2],
            full_rect - holes_area,
        )
    };
    let rep = inspect_surface_step_with_topology(world, "multi_hole_plate.step", &bytes, &doc)?;
    let topo = rep.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion("multi-hole plate inspection missing faces_topology".to_string())
    })?;
    let top_face = topo
        .iter()
        .find(|f| {
            f.surface_kind == "plane"
                && f.normal_or_axis[2] > 0.99
                && (f.aabb_max_mm[2] - plate_z).abs() < 0.05
        })
        .ok_or_else(|| {
            StepError::Assertion("multi-hole plate missing top planar face".to_string())
        })?;
    world.record_observation(
        "multi_hole.top_inner_loops",
        top_face.inner_loop_count.to_string(),
    );
    world.record_observation(
        "multi_hole.top_area_mm2",
        format!("{:.2}", top_face.area_mm2),
    );
    if top_face.inner_loop_count != expected_hole_count {
        return Err(StepError::Assertion(format!(
            "top planar face expected {expected_hole_count} inner hole loop(s), got {}",
            top_face.inner_loop_count
        )));
    }
    if rep.logical_coaxial_holes.len() != expected_hole_count {
        return Err(StepError::Assertion(format!(
            "multi-hole plate expected {expected_hole_count} coaxial hole(s), got {}",
            rep.logical_coaxial_holes.len()
        )));
    }
    let rel_area_err =
        (top_face.area_mm2 - expected_plate_area).abs() / expected_plate_area.max(1.0);
    if rel_area_err > 0.03 {
        return Err(StepError::Assertion(format!(
            "top planar face net area {:.2} mm^2 differs from expected uncovered area {expected_plate_area:.2} mm^2 (rel err {:.2}%)",
            top_face.area_mm2,
            rel_area_err * 100.0
        )));
    }
    Ok(())
}

// ── Nested Transformed STEP Assembly ─────────────────────────────────────────────────────────────

fn given_nested_transformed_step_assembly(world: &mut BddWorld) -> Result<(), StepError> {
    let bx = world.rng.f64_step("p45_asm_bx_mm", 12.0, 20.0, 2.0);
    let by = world.rng.f64_step("p45_asm_by_mm", 8.0, 14.0, 2.0);
    let bz = world.rng.f64_step("p45_asm_bz_mm", 6.0, 12.0, 2.0);
    let sx = world.rng.f64_step("p45_asm_sx_mm", 25.0, 45.0, 5.0);
    let sy = world.rng.f64_step("p45_asm_sy_mm", 15.0, 35.0, 5.0);
    let sz = world.rng.f64_step("p45_asm_sz_mm", 4.0, 12.0, 2.0);
    let lx = world.rng.f64_step("p45_asm_lx_mm", 30.0, 50.0, 5.0);
    let ly = world.rng.f64_step("p45_asm_ly_mm", 10.0, 24.0, 2.0);
    let lz = world.rng.f64_step("p45_asm_lz_mm", 4.0, 10.0, 2.0);

    let (step, combined, body_aabbs) =
        build_nested_srrwt_assembly_step([bx, by, bz], [sx, sy, sz], [lx, ly, lz]);

    let st = &mut world.cad_state.p45_m3;
    st.nested_asm_bytes = step.into_bytes();
    st.nested_asm_expected_aabb = Some(combined);
    st.nested_asm_expected_body_aabbs = body_aabbs;
    st.imported_nested_asm = None;
    world.cam_2d.expected_model_bounds_check = Some(then_nested_assembly_bounds_match);
    Ok(())
}

fn then_nested_assembly_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected) = {
        let st = &world.cad_state.p45_m3;
        (
            st.nested_asm_bytes.clone(),
            st.imported_nested_asm
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_nested_asm".to_string()))?,
            st.nested_asm_expected_aabb
                .ok_or_else(|| StepError::MissingState("nested_asm_expected_aabb".to_string()))?,
        )
    };
    let rep =
        inspect_surface_step_with_topology(world, "nested_srrwt_assembly.step", &bytes, &doc)?;
    let exp_sz = expected.size();
    let sz = rep.size_mm;
    if (sz[0] - exp_sz.x).abs() > CAD_BOUND_TOL_MM
        || (sz[1] - exp_sz.y).abs() > CAD_BOUND_TOL_MM
        || (sz[2] - exp_sz.z).abs() > CAD_BOUND_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "nested SRRWT assembly bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
            sz[0], sz[1], sz[2], exp_sz.x, exp_sz.y, exp_sz.z
        )));
    }
    Ok(())
}

/// Verifies every resolved solid body in `doc` matches its expected multi-level transformed AABB.
#[cfg(test)]
pub fn verify_nested_assembly_body_aabbs(
    doc: &CadDocument,
    expected_aabbs: &[Aabb3],
    tol_mm: f64,
) -> Result<(), StepError> {
    if doc.bodies.len() != expected_aabbs.len() {
        return Err(StepError::Assertion(format!(
            "nested STEP assembly expected {} bodies, got {}",
            expected_aabbs.len(),
            doc.bodies.len()
        )));
    }
    for (idx, exp) in expected_aabbs.iter().enumerate() {
        let matched = doc.bodies.iter().any(|b| {
            (b.aabb_mm.min - exp.min).abs().max_element() <= tol_mm
                && (b.aabb_mm.max - exp.max).abs().max_element() <= tol_mm
        });
        if !matched {
            let actuals: Vec<_> = doc.bodies.iter().map(|b| b.aabb_mm).collect();
            return Err(StepError::Assertion(format!(
                "nested assembly component #{idx} expected AABB {exp:?} not found in bodies {actuals:?}"
            )));
        }
    }
    Ok(())
}

fn then_nested_assembly_components_resolved(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected_aabbs) = {
        let st = &world.cad_state.p45_m3;
        (
            st.nested_asm_bytes.clone(),
            st.imported_nested_asm
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_nested_asm".to_string()))?,
            st.nested_asm_expected_body_aabbs.clone(),
        )
    };
    let mut proj = ProjectDocument::new("Nested Assembly Multi-Body Clearances");
    proj.models.push(ModelEntry::new(
        "m_nested",
        "nested_srrwt_assembly.step",
        compute_sha256_hex(&bytes),
    ));
    let mut setup = Setup::new("setup_1", "Assembly Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    proj.setups = vec![setup];
    let mut files = BTreeMap::new();
    files.insert("nested_srrwt_assembly.step".to_string(), bytes);
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: Some(&proj),
        cad_doc: Some(&doc),
        primary_model_bytes: None,
        model_files: &files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let setup_insp = world.driver.query_setup_inspection(&env, 0)?.map_err(|e| {
        StepError::Assertion(format!(
            "nested assembly query_setup_inspection failed: {e}"
        ))
    })?;
    let clr = world.driver.query_setup_clearances(&env, 0)?.map_err(|e| {
        StepError::Assertion(format!(
            "nested assembly query_setup_clearances failed: {e}"
        ))
    })?;
    world.mark_driver_exercised();
    world.record_observation(
        "nested_asm.placed_instances",
        clr.placed_instance_count.to_string(),
    );
    if clr.instances.len() != expected_aabbs.len() {
        return Err(StepError::Assertion(format!(
            "nested STEP assembly expected {} bodies, got {}",
            expected_aabbs.len(),
            clr.instances.len()
        )));
    }
    let wcs_origin = DVec3::from_array(setup_insp.wcs_origin_world_mm);
    for (idx, exp) in expected_aabbs.iter().enumerate() {
        let matched = clr.instances.iter().any(|inst| {
            let min_world = wcs_origin + DVec3::from_array(inst.aabb_min_wcs);
            let max_world = wcs_origin + DVec3::from_array(inst.aabb_max_wcs);
            (min_world - exp.min).abs().max_element() <= CAD_BOUND_TOL_MM
                && (max_world - exp.max).abs().max_element() <= CAD_BOUND_TOL_MM
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "nested assembly component #{idx} expected AABB {exp:?} not found in clearance instances {:?}",
                clr.instances
            )));
        }
    }
    Ok(())
}

// ── Stepped Periodic Cylinder With Radial Cutout Window ──────────────────────────────────────────

fn given_stepped_holed_cylinder_step(world: &mut BddWorld) -> Result<(), StepError> {
    let r = world.rng.f64_step("p45_scyl_r_mm", 9.0, 15.0, 1.0);
    let z_hi = world.rng.f64_step("p45_scyl_zhi_mm", 10.0, 16.0, 2.0);
    let z_lo = (z_hi - 4.0).max(6.0);
    let z_win_lo = 2.0;
    let z_win_hi = (z_lo - 1.0).max(4.0);

    let (step, size_mm, expected_area_mm2) =
        build_parametric_stepped_holed_cylinder_step(r, z_hi, z_lo, z_win_lo, z_win_hi);

    let st = &mut world.cad_state.p45_m3;
    st.stepped_cyl_bytes = step.into_bytes();
    st.stepped_cyl_expected_size_mm = size_mm;
    st.stepped_cyl_expected_area_mm2 = expected_area_mm2;
    st.imported_stepped_cyl = None;
    world.cam_2d.expected_model_bounds_check = Some(then_stepped_cyl_bounds_match);
    Ok(())
}

fn then_stepped_cyl_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected) = {
        let st = &world.cad_state.p45_m3;
        (
            st.stepped_cyl_bytes.clone(),
            st.imported_stepped_cyl
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_stepped_cyl".to_string()))?,
            st.stepped_cyl_expected_size_mm,
        )
    };
    let rep = inspect_surface_step_with_topology(world, "stepped_holed_cyl.step", &bytes, &doc)?;
    let sz = rep.size_mm;
    if (sz[0] - expected[0]).abs() > 0.15
        || (sz[1] - expected[1]).abs() > 0.15
        || (sz[2] - expected[2]).abs() > 0.15
    {
        return Err(StepError::Assertion(format!(
            "stepped holed cylinder STEP bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
            sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
        )));
    }
    Ok(())
}

/// Verifies the imported stepped periodic cylinder preserves strict `[0, z_hi]` Z bounds and net area.
#[cfg(test)]
pub fn verify_stepped_holed_cylinder_area(
    doc: &CadDocument,
    expected_z_hi: f64,
    expected_net_area_mm2: f64,
) -> Result<(), StepError> {
    let cyl_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .ok_or_else(|| {
            StepError::Assertion("stepped holed cylinder missing Cylinder face".to_string())
        })?;
    if cyl_face.aabb_mm.min.z.abs() > 0.05 || (cyl_face.aabb_mm.max.z - expected_z_hi).abs() > 0.05
    {
        return Err(StepError::Assertion(format!(
            "stepped cylinder Z bounds [{:.4}, {:.4}] != expected [0.0, {expected_z_hi:.4}]",
            cyl_face.aabb_mm.min.z, cyl_face.aabb_mm.max.z
        )));
    }
    let rel_err =
        (cyl_face.area_mm2 - expected_net_area_mm2).abs() / expected_net_area_mm2.max(1.0);
    if rel_err > 0.03 {
        return Err(StepError::Assertion(format!(
            "stepped cylinder net area {:.2} mm^2 != expected {expected_net_area_mm2:.2} mm^2 (rel err {:.2}%)",
            cyl_face.area_mm2,
            rel_err * 100.0
        )));
    }
    Ok(())
}

fn then_stepped_cylinder_preserves_area_and_cutout(world: &mut BddWorld) -> Result<(), StepError> {
    let (bytes, doc, expected_z_hi, expected_net_area_mm2) = {
        let st = &world.cad_state.p45_m3;
        (
            st.stepped_cyl_bytes.clone(),
            st.imported_stepped_cyl
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_stepped_cyl".to_string()))?,
            st.stepped_cyl_expected_size_mm[2],
            st.stepped_cyl_expected_area_mm2,
        )
    };
    let rep = inspect_surface_step_with_topology(world, "stepped_holed_cyl.step", &bytes, &doc)?;
    let topo = rep.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion("stepped holed cylinder inspection missing faces_topology".to_string())
    })?;
    let cyl_face = topo
        .iter()
        .find(|f| f.surface_kind == "cylinder")
        .ok_or_else(|| {
            StepError::Assertion("stepped holed cylinder missing cylinder face".to_string())
        })?;
    world.record_observation("stepped_cyl.area_mm2", format!("{:.2}", cyl_face.area_mm2));
    if cyl_face.aabb_min_mm[2].abs() > 0.05
        || (cyl_face.aabb_max_mm[2] - expected_z_hi).abs() > 0.05
    {
        return Err(StepError::Assertion(format!(
            "stepped cylinder Z bounds [{:.4}, {:.4}] != expected [0.0, {expected_z_hi:.4}]",
            cyl_face.aabb_min_mm[2], cyl_face.aabb_max_mm[2]
        )));
    }
    let rel_err =
        (cyl_face.area_mm2 - expected_net_area_mm2).abs() / expected_net_area_mm2.max(1.0);
    if rel_err > 0.03 {
        return Err(StepError::Assertion(format!(
            "stepped cylinder net area {:.2} mm^2 != expected {expected_net_area_mm2:.2} mm^2 (rel err {:.2}%)",
            cyl_face.area_mm2,
            rel_err * 100.0
        )));
    }
    Ok(())
}
