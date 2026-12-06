//! BDD steps for `behavior/cad/step_units_and_face_measurement.feature` (S8–S10).

use chip_cad::{
    CadDocument, CadKernel, MeasurementResult, MonstertruckKernel, StepUnitKind, SurfaceKind,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, MM_PER_INCH};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{Face, Point3, Solid, Vector3, Wire, builder};

use super::{
    import::build_parametric_plate_step,
    state::{DIHEDRAL_ANGLE_TOL_DEG, INCH_STEP_BOUND_TOL_MM, PARALLEL_GAP_TOL_MM},
};
use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── behavior/cad/step_units_and_face_measurement.feature ─────────────────────────────────
    reg.given(
        "an imperial inch STEP model with generated part dimensions",
        given_imperial_inch_step_model,
    );
    reg.when(
        "I import the imperial STEP model",
        when_import_imperial_step_model,
    );
    reg.then(
        "the imported model is recognized as inch units and its converted millimeter bounds match the generated dimensions within geometric tolerance",
        then_verify_imperial_inch_bounds,
    );

    reg.given(
        "an imported STEP model containing parallel planar faces separated by a generated gap",
        given_step_with_parallel_planar_faces,
    );
    reg.when(
        "I measure the pair of parallel planar faces with the measurement tool",
        when_measure_parallel_planar_faces,
    );
    reg.then(
        "the reported parallel gap matches the generated face separation within measurement tolerance",
        then_verify_parallel_planar_gap,
    );

    reg.given(
        "two planar faces meeting at a generated acute angle",
        given_two_angled_planar_faces,
    );
    reg.when(
        "I measure the pair of angled planar faces with the measurement tool",
        when_measure_angled_planar_faces,
    );
    reg.then(
        "the reported dihedral angle and supplementary angle match the generated angle within measurement tolerance",
        then_verify_angled_planar_dihedral,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S8, S9, S10: Imperial Inch STEP Conversion & Planar Face Measurement
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Verifies an imported STEP document was recognized as inches and converted to expected mm bounds.
pub fn verify_imperial_inch_bounds(
    doc: &CadDocument,
    expected_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    if doc.detected_unit != StepUnitKind::Inch {
        return Err(StepError::Assertion(format!(
            "expected StepUnitKind::Inch, got {:?}",
            doc.detected_unit
        )));
    }
    let sz = doc.aabb_mm.size();
    let dx = (sz.x - expected_mm[0]).abs();
    let dy = (sz.y - expected_mm[1]).abs();
    let dz = (sz.z - expected_mm[2]).abs();
    if dx > tol_mm || dy > tol_mm || dz > tol_mm {
        return Err(StepError::Assertion(format!(
            "converted imperial bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm (tol {tol_mm} mm)",
            sz.x, sz.y, sz.z, expected_mm[0], expected_mm[1], expected_mm[2]
        )));
    }
    Ok(())
}

/// Verifies a `MeasurementResult` is `ParallelPlanes` matching `expected_gap_mm` within `tol_mm`.
pub fn verify_parallel_plane_gap(
    result: &MeasurementResult,
    expected_gap_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match result {
        MeasurementResult::ParallelPlanes {
            perpendicular_gap_mm,
            delta_z_wcs,
            is_horizontal,
            ..
        } => {
            if !*is_horizontal {
                return Err(StepError::Assertion(
                    "expected horizontal parallel planar faces".to_string(),
                ));
            }
            if (*perpendicular_gap_mm - expected_gap_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "parallel gap {perpendicular_gap_mm:.6} mm differs from expected {expected_gap_mm:.6} mm (tol {tol_mm})"
                )));
            }
            if (delta_z_wcs.abs() - expected_gap_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "parallel delta_z_wcs {delta_z_wcs:.6} mm differs from expected ±{expected_gap_mm:.6} mm"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected MeasurementResult::ParallelPlanes, got {other:?}"
        ))),
    }
}

/// Verifies a `MeasurementResult` is `AngledPlanes` matching `expected_acute_deg` within `tol_deg`.
pub fn verify_angled_planes_dihedral(
    result: &MeasurementResult,
    expected_acute_deg: f64,
    tol_deg: f64,
) -> Result<(), StepError> {
    let expected_supp = 180.0 - expected_acute_deg;
    match result {
        MeasurementResult::AngledPlanes {
            acute_angle_deg,
            supplementary_angle_deg,
            intersection_dir_wcs,
            ..
        } => {
            if (*acute_angle_deg - expected_acute_deg).abs() > tol_deg {
                return Err(StepError::Assertion(format!(
                    "acute dihedral angle {acute_angle_deg:.6}° differs from expected {expected_acute_deg:.6}°"
                )));
            }
            if (*supplementary_angle_deg - expected_supp).abs() > tol_deg {
                return Err(StepError::Assertion(format!(
                    "supplementary angle {supplementary_angle_deg:.6}° differs from expected {expected_supp:.6}°"
                )));
            }
            if intersection_dir_wcs.y.abs() <= 0.999_999 {
                return Err(StepError::Assertion(format!(
                    "expected plane intersection direction along Y axis, got {intersection_dir_wcs:?}"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected MeasurementResult::AngledPlanes, got {other:?}"
        ))),
    }
}

fn rewrite_step_length_unit_to_inch(step_text: &str) -> Result<String, StepError> {
    let needle = "( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );";
    if !step_text.contains(needle) {
        return Err(StepError::Execution(
            "generated STEP text did not contain expected SI millimeter LENGTH_UNIT declaration"
                .to_string(),
        ));
    }
    let replacement = "( CONVERSION_BASED_UNIT('INCH', #9900) LENGTH_UNIT() NAMED_UNIT(#9901) );\n\
#9900 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4), #9902);\n\
#9901 = DIMENSIONAL_EXPONENTS(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);\n\
#9902 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );";
    Ok(step_text.replacen(needle, replacement, 1))
}

fn given_imperial_inch_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    let lx_in = world.rng.f64_step("inch_part_lx", 1.5, 4.5, 0.25);
    let ly_in = world.rng.f64_step("inch_part_ly", 1.0, 3.5, 0.25);
    let lz_in = world.rng.f64_step("inch_part_lz", 0.375, 1.25, 0.125);
    let raw_step = build_parametric_plate_step(
        "imperial_part.step",
        [lx_in, ly_in, lz_in],
        0.0,
        &[(0.5 * lx_in, 0.5 * ly_in, 0.1875)],
        &[],
        false,
    )?;
    let inch_step = rewrite_step_length_unit_to_inch(&raw_step)?;
    world.cad_state.inch_step_text = Some(inch_step);
    world.cad_state.inch_expected_mm = [
        lx_in * MM_PER_INCH,
        ly_in * MM_PER_INCH,
        lz_in * MM_PER_INCH,
    ];
    Ok(())
}

fn when_import_imperial_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step_bytes = world
        .cad_state
        .inch_step_text
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing imperial STEP text".to_string()))?
        .as_bytes()
        .to_vec();
    let doc = world
        .driver
        .import_step("imperial_part.step", &step_bytes)?;
    world.mark_driver_exercised();
    world.cad_doc = Some(doc);
    Ok(())
}

fn then_verify_imperial_inch_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing imported CAD doc".to_string()))?;
    verify_imperial_inch_bounds(
        doc,
        world.cad_state.inch_expected_mm,
        INCH_STEP_BOUND_TOL_MM,
    )
}

fn given_step_with_parallel_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("par_lx_mm", 70.0, 100.0, 5.0);
    let ly = world.rng.f64_step("par_ly_mm", 55.0, 80.0, 5.0);
    let lz = world.rng.f64_step("par_lz_mm", 18.0, 26.0, 2.0);
    let gap_mm = world.rng.f64_step("par_gap_mm", 4.0, 11.0, 0.5);
    let step = build_parametric_plate_step(
        "parallel_faces.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[(0.5 * lx, 0.5 * ly, 10.0, 4.0, gap_mm)],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "parallel_faces.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load parallel STEP failed: {e}")))?;

    let z_top = lz;
    let z_floor = lz - gap_mm;
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_top).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("top planar face not found".to_string()))?
        .id;
    let floor_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_floor).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("counterbore floor planar face not found".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("parallel_faces.step", step.into_bytes());
    world.cad_state.parallel_gap_expected_mm = gap_mm;
    world.cad_state.parallel_faces = Some((top_face, floor_face));
    Ok(())
}

fn when_measure_parallel_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing CAD doc".to_string()))?;
    let (top_id, floor_id) = world
        .cad_state
        .parallel_faces
        .ok_or_else(|| StepError::Execution("missing parallel face IDs".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let res = world
        .driver
        .measure_face_pair(doc, model_ref, top_id, floor_id)?;
    world.mark_driver_exercised();
    world.cad_state.parallel_result = Some(res);
    Ok(())
}

fn then_verify_parallel_planar_gap(world: &mut BddWorld) -> Result<(), StepError> {
    let res =
        world.cad_state.parallel_result.as_ref().ok_or_else(|| {
            StepError::Execution("missing parallel measurement result".to_string())
        })?;
    verify_parallel_plane_gap(
        res,
        world.cad_state.parallel_gap_expected_mm,
        PARALLEL_GAP_TOL_MM,
    )
}

fn build_beveled_block_step(
    base_x: f64,
    depth_y: f64,
    height_z: f64,
    acute_deg: f64,
) -> Result<String, StepError> {
    let rad = acute_deg.to_radians();
    let bevel_len = 5.0;
    let bevel_run = bevel_len * rad.cos();
    let bevel_drop = bevel_len * rad.sin();

    // Closed pentagon in XZ plane (y = 0), extruded along +Y so top face has normal +Z
    // and beveled face has normal (+sin(rad), 0, +cos(rad)), giving dihedral angle == acute_deg!
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(base_x, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(base_x, 0.0, height_z - bevel_drop));
    let p3 = builder::vertex(Point3::new(base_x - bevel_run, 0.0, height_z));
    let p4 = builder::vertex(Point3::new(0.0, 0.0, height_z));
    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        builder::line(&p3, &p4),
        builder::line(&p4, &p0),
    ]
    .into();
    let front_face: Face = builder::try_attach_plane(vec![wire])
        .map_err(|e| StepError::Execution(format!("beveled front face: {e}")))?;
    let solid: Solid = builder::extrude(&front_face, Vector3::new(0.0, depth_y, 0.0));
    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: "beveled_block.step".to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

fn given_two_angled_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let acute_deg = world.rng.f64_step("bevel_acute_deg", 15.0, 75.0, 5.0);
    let plane_z = world.rng.f64_step("bevel_plane_z_mm", 8.0, 28.0, 2.0);
    let step = build_beveled_block_step(40.0, 30.0, plane_z, acute_deg)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "beveled_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load beveled STEP failed: {e}")))?;

    let horiz_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.z.abs() > 0.999 && (f.aabb_mm.max.z - plane_z).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("horizontal top planar face not found".to_string()))?
        .id;
    let bevel_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.x.abs() > 0.1 && normal.z.abs() > 0.1
            )
        })
        .ok_or_else(|| StepError::Execution("beveled planar face not found".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("beveled_block.step", step.into_bytes());
    world.cad_state.angled_expected_deg = acute_deg;
    world.cad_state.angled_faces = Some((horiz_face, bevel_face));
    Ok(())
}

fn when_measure_angled_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing beveled CAD doc".to_string()))?;
    let (fa, fb) = world
        .cad_state
        .angled_faces
        .ok_or_else(|| StepError::Execution("missing angled planar face IDs".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let res = world.driver.measure_face_pair(doc, model_ref, fa, fb)?;
    world.mark_driver_exercised();
    world.cad_state.angled_result = Some(res);
    Ok(())
}

fn then_verify_angled_planar_dihedral(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .cad_state
        .angled_result
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing angled measurement result".to_string()))?;
    verify_angled_planes_dihedral(
        res,
        world.cad_state.angled_expected_deg,
        DIHEDRAL_ANGLE_TOL_DEG,
    )
}

#[cfg(test)]
mod tests {
    use chip_cad::{CadDocument, FaceId, MeasureSnapTarget, StepUnitKind, measure_pair};
    use chip_math::{Aabb3, DVec3};

    use super::*;

    #[test]
    fn negative_planar_measurement_verifiers_reject_wrong_gap_and_angle() {
        let p_top = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(1),
            point_wcs: DVec3::new(0.0, 0.0, 10.0),
            normal_wcs: DVec3::Z,
            z_wcs: 10.0,
            area_mm2: 100.0,
        };
        let p_bot = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(2),
            point_wcs: DVec3::new(0.0, 0.0, 2.0),
            normal_wcs: DVec3::Z,
            z_wcs: 2.0,
            area_mm2: 100.0,
        };
        let wrong_gap = measure_pair(&p_top, &p_bot);
        assert!(matches!(
            verify_parallel_plane_gap(&wrong_gap, 10.0, PARALLEL_GAP_TOL_MM),
            Err(StepError::Assertion(_))
        ));

        let rad30 = 30.0_f64.to_radians();
        let p_bevel = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(3),
            point_wcs: DVec3::new(10.0, 0.0, 8.0),
            normal_wcs: DVec3::new(rad30.sin(), 0.0, rad30.cos()).normalize(),
            z_wcs: 8.0,
            area_mm2: 50.0,
        };
        let wrong_angle = measure_pair(&p_top, &p_bevel);
        assert!(matches!(
            verify_angled_planes_dihedral(&wrong_angle, 45.0, DIHEDRAL_ANGLE_TOL_DEG),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_imperial_step_verifier_rejects_mismatched_unit() {
        let mut doc = CadDocument::empty();
        doc.detected_unit = StepUnitKind::Millimeter;
        doc.aabb_mm = Aabb3::new(DVec3::ZERO, DVec3::new(50.8, 25.4, 12.7));
        assert!(matches!(
            verify_imperial_inch_bounds(&doc, [50.8, 25.4, 12.7], INCH_STEP_BOUND_TOL_MM),
            Err(StepError::Assertion(_))
        ));
    }
}
