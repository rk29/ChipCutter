//! BDD step bindings and read-only verifiers for
//! `behavior/cad/step_units_horizontal_bores_and_measure_faults.feature`.

use chip_cad::{MeshUnitKind, inspect_cad_document};
use chip_fixtures::{build_parametric_plate_step, sample_stl_prismatic_25d_stl_bytes};

use crate::{
    driver::tier3_types::CadExtendedObs,
    registry::{StepError, StepRegistry},
    steps::params::{
        CadExtendedMeasurePair, CadMeasureFaultKind, CadModelTransformMode,
        MeshFeatureExtendedKind, StepLengthUnitFixture, StepRichTopologyShape,
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // 1. STEP cm / m / in length units -> canonical mm
    reg.given_param(
        "a parametric STEP box authored in {unit:StepLengthUnitFixture} units",
        given_step_box_in_units,
    );
    reg.when_param(
        "I import the {unit:StepLengthUnitFixture} STEP file",
        when_import_unit_step,
    );
    reg.then_param(
        "the imported {unit:StepLengthUnitFixture} STEP solid dimensions match its canonical millimeter bounds",
        |world, unit: StepLengthUnitFixture| {
            let obs = require_state!(world.tier3.cad_obs.as_ref());
            let expected = require_state!(world.tier3.step_expected_mm);
            verify_step_unit_dimensions(obs, unit, expected)
        },
    );

    // 2. Rich B-Rep STEP topology
    reg.given_param(
        "a rich B-Rep STEP model for {shape:StepRichTopologyShape}",
        |world, shape: StepRichTopologyShape| {
            world.tier3.step_rich_shape = Some(shape);
            Ok(())
        },
    );
    reg.when_param(
        "I inspect the rich B-Rep topology for {shape:StepRichTopologyShape}",
        |world, shape: StepRichTopologyShape| {
            let obs = world
                .driver
                .tier3_cad_topology_or_measure(Some(shape), None, None, None)?;
            world.mark_driver_exercised();
            world.tier3.cad_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the inspected B-Rep topology satisfies the {shape:StepRichTopologyShape} feature expectations",
        |world, shape: StepRichTopologyShape| {
            let obs = require_state!(world.tier3.cad_obs.as_ref());
            verify_step_rich_topology(obs, shape)
        },
    );

    // 3. STL 2.5D feature extraction (horizontal bore & tangent fillet pocket)
    reg.given_param(
        "a synthesized triangle mesh STL for {feature:MeshFeatureExtendedKind}",
        given_synthesized_stl_feature,
    );
    reg.when(
        "I import the STL mesh and inspect its recognized 2.5D features",
        when_import_and_inspect_stl_features,
    );
    reg.then_param(
        "STL feature recognition detects the expected {feature:MeshFeatureExtendedKind} surfaces",
        |world, feature: MeshFeatureExtendedKind| {
            let obs = require_state!(world.tier3.cad_obs.as_ref());
            verify_stl_feature_extraction(obs, feature)
        },
    );

    // 4. Extended CAD measurement pairs
    reg.given_param(
        "a CAD measurement scene prepared for {pair:CadExtendedMeasurePair}",
        |world, pair: CadExtendedMeasurePair| {
            world.tier3.cad_measure_pair = Some(pair);
            Ok(())
        },
    );
    reg.when_param(
        "I measure the extended CAD target pair {pair:CadExtendedMeasurePair}",
        |world, pair: CadExtendedMeasurePair| {
            let obs = world
                .driver
                .tier3_cad_topology_or_measure(None, Some(pair), None, None)?;
            world.mark_driver_exercised();
            world.tier3.cad_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the extended CAD measurement for {pair:CadExtendedMeasurePair} produces a finite result and unit-formatted summary",
        |world, pair: CadExtendedMeasurePair| {
            let obs = require_state!(world.tier3.cad_obs.as_ref());
            verify_extended_cad_measurement(obs, pair)
        },
    );

    // 5. Single-fault CAD measurement target resolution errors
    reg.given_param(
        "a CAD measurement scene prepared for error case {fault:CadMeasureFaultKind}",
        |world, fault: CadMeasureFaultKind| {
            world.tier3.cad_measure_fault = Some(fault);
            Ok(())
        },
    );
    reg.when_param(
        "I attempt to measure the invalid CAD target {fault:CadMeasureFaultKind}",
        |world, fault: CadMeasureFaultKind| {
            let obs = world
                .driver
                .tier3_cad_topology_or_measure(None, None, Some(fault), None)?;
            world.mark_driver_exercised();
            world.tier3.cad_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "CAD measurement resolution rejects {fault:CadMeasureFaultKind} with a structured error",
        |world, fault: CadMeasureFaultKind| {
            let obs = require_state!(world.tier3.cad_obs.as_ref());
            verify_cad_measure_fault(obs, fault)
        },
    );

    // 6. Non-destructive CAD model transforms
    reg.given_param(
        "a CAD part model prepared for transform mode {transform:CadModelTransformMode}",
        |world, transform: CadModelTransformMode| {
            world.tier3.cad_transform_mode = Some(transform);
            Ok(())
        },
    );
    reg.when_param(
        "I apply the non-destructive model transform {transform:CadModelTransformMode}",
        |world, transform: CadModelTransformMode| {
            let obs =
                world
                    .driver
                    .tier3_cad_topology_or_measure(None, None, None, Some(transform))?;
            world.mark_driver_exercised();
            world.tier3.cad_obs = Some(obs);
            Ok(())
        },
    );
    reg.then_param(
        "the transformed CAD model matches the {transform:CadModelTransformMode} orientation and validation outcome",
        |world, transform: CadModelTransformMode| {
            let obs = require_state!(world.tier3.cad_obs.as_ref());
            verify_cad_model_transform(obs, transform)
        },
    );
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn rewrite_step_length_unit(step: &str, unit: StepLengthUnitFixture) -> String {
    let target = "( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )";
    let replacement = match unit {
        StepLengthUnitFixture::Centimeters => {
            "( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.) )"
        }
        StepLengthUnitFixture::Meters => "( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT($,.METRE.) )",
        StepLengthUnitFixture::Inches => {
            "( CONVERSION_BASED_UNIT('INCH',#998) LENGTH_UNIT() NAMED_UNIT(#997) )"
        }
    };
    if unit == StepLengthUnitFixture::Inches {
        let with_ref = step.replace(target, replacement);
        with_ref.replacen(
            "ENDSEC;\nEND-ISO-10303-21;",
            "#997 = DIMENSIONAL_EXPONENTS(1.0,0.0,0.0,0.0,0.0,0.0,0.0);\n#998 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#999);\n#999 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );\nENDSEC;\nEND-ISO-10303-21;",
            1,
        )
    } else {
        step.replace(target, replacement)
    }
}

fn given_step_box_in_units(
    world: &mut BddWorld,
    unit: StepLengthUnitFixture,
) -> Result<(), StepError> {
    let (raw_dims, expected_mm) = match unit {
        StepLengthUnitFixture::Centimeters => ([6.0, 4.0, 2.0], [60.0, 40.0, 20.0]),
        StepLengthUnitFixture::Meters => ([0.08, 0.05, 0.02], [80.0, 50.0, 20.0]),
        StepLengthUnitFixture::Inches => ([2.0, 1.0, 0.5], [50.8, 25.4, 12.7]),
    };
    let mm_step = build_parametric_plate_step("unit_box.step", raw_dims, 0.0, &[], &[], false)
        .map_err(|e| StepError::Execution(format!("build STEP box: {e}")))?;
    let unit_step = rewrite_step_length_unit(&mm_step, unit);
    world.tier3.step_unit_fixture = Some(unit);
    world.tier3.step_bytes = Some(unit_step.into_bytes());
    world.tier3.step_expected_mm = Some(expected_mm);
    Ok(())
}

/// Synthesizes a closed manifold ASCII STL box (`40x40x40 mm`) with a horizontal through-bore
/// along the X axis (`diameter = 12 mm`) for horizontal-axis cylindrical feature recognition.
fn build_horizontal_bore_stl_bytes() -> Vec<u8> {
    let mut tris: Vec<([f64; 3], [f64; 3], [f64; 3])> = Vec::new();
    let n = 24usize;
    let r = 6.0_f64;
    let x0 = -20.0_f64;
    let x1 = 20.0_f64;
    let half = 20.0_f64;

    // 1. Internal horizontal cylinder wall along X (inward-pointing normals toward X axis)
    for i in 0..n {
        let a0 = (i as f64) * std::f64::consts::TAU / (n as f64);
        let a1 = ((i + 1) as f64) * std::f64::consts::TAU / (n as f64);
        let (y0, z0) = (r * a0.cos(), r * a0.sin());
        let (y1, z1) = (r * a1.cos(), r * a1.sin());
        let p00 = [x0, y0, z0];
        let p10 = [x1, y0, z0];
        let p11 = [x1, y1, z1];
        let p01 = [x0, y1, z1];
        // Winding so normal points inward (toward axis y=0, z=0)
        tris.push((p00, p10, p11));
        tris.push((p00, p11, p01));
    }

    // 2. End caps on X = x0 and X = x1 connecting bore ring to outer square ring
    for i in 0..n {
        let a0 = (i as f64) * std::f64::consts::TAU / (n as f64);
        let a1 = ((i + 1) as f64) * std::f64::consts::TAU / (n as f64);
        let (iy0, iz0) = (r * a0.cos(), r * a0.sin());
        let (iy1, iz1) = (r * a1.cos(), r * a1.sin());
        let project_sq = |c: f64, s: f64| -> (f64, f64) {
            let m = c.abs().max(s.abs()).max(1e-9);
            (half * c / m, half * s / m)
        };
        let (oy0, oz0) = project_sq(a0.cos(), a0.sin());
        let (oy1, oz1) = project_sq(a1.cos(), a1.sin());
        // +X face (outward normal +X)
        tris.push(([x1, iy0, iz0], [x1, oy0, oz0], [x1, oy1, oz1]));
        tris.push(([x1, iy0, iz0], [x1, oy1, oz1], [x1, iy1, iz1]));
        // -X face (outward normal -X)
        tris.push(([x0, iy0, iz0], [x0, oy1, oz1], [x0, oy0, oz0]));
        tris.push(([x0, iy0, iz0], [x0, iy1, iz1], [x0, oy1, oz1]));
        // Outer perimeter walls between x0 and x1 (outward normals)
        tris.push(([x0, oy0, oz0], [x1, oy1, oz1], [x1, oy0, oz0]));
        tris.push(([x0, oy0, oz0], [x0, oy1, oz1], [x1, oy1, oz1]));
    }

    let mut out = String::from("solid horiz_bore_block\n");
    for (a, b, c) in tris {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = u[1] * v[2] - u[2] * v[1];
        let ny = u[2] * v[0] - u[0] * v[2];
        let nz = u[0] * v[1] - u[1] * v[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        out.push_str(&format!(
            "  facet normal {:.6} {:.6} {:.6}\n    outer loop\n      vertex {:.6} {:.6} {:.6}\n      vertex {:.6} {:.6} {:.6}\n      vertex {:.6} {:.6} {:.6}\n    endloop\n  endfacet\n",
            nx / len,
            ny / len,
            nz / len,
            a[0], a[1], a[2],
            b[0], b[1], b[2],
            c[0], c[1], c[2]
        ));
    }
    out.push_str("endsolid horiz_bore_block\n");
    out.into_bytes()
}

fn given_synthesized_stl_feature(
    world: &mut BddWorld,
    feature: MeshFeatureExtendedKind,
) -> Result<(), StepError> {
    let bytes = match feature {
        MeshFeatureExtendedKind::HorizontalCylindricalBore => build_horizontal_bore_stl_bytes(),
        MeshFeatureExtendedKind::TangentFilletPocket => sample_stl_prismatic_25d_stl_bytes(),
    };
    world.tier3.mesh_feature_kind = Some(feature);
    world.tier3.stl_bytes = Some(bytes);
    Ok(())
}

// ── When Actions ─────────────────────────────────────────────────────────────────────────────────

fn when_import_unit_step(
    world: &mut BddWorld,
    unit: StepLengthUnitFixture,
) -> Result<(), StepError> {
    let bytes = require_state!(world.tier3.step_bytes.clone());
    let file_name = format!("unit_{}.step", unit.as_str());
    let doc = world.driver.import_step(&file_name, &bytes)?;
    world.mark_driver_exercised();
    let insp = inspect_cad_document(&doc, false, None)
        .map_err(|e| StepError::Execution(format!("inspect unit STEP: {e:?}")))?;
    world.tier3.cad_obs = Some(CadExtendedObs {
        ok: true,
        error_kind: None,
        extent_mm: insp.size_mm,
        face_count: insp.face_count,
        planar_face_count: insp.planar_face_count,
        cylindrical_face_count: insp.cylindrical_face_count,
        spherical_face_count: 0,
        coaxial_group_size: 0,
        horizontal_bore_count: 0,
        horizontal_bore_diameter_mm: 0.0,
        primary_value_mm: None,
        summary_mm: insp.detected_unit_label,
        summary_in: String::new(),
    });
    Ok(())
}

fn when_import_and_inspect_stl_features(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = require_state!(world.tier3.stl_bytes.clone());
    let doc = world
        .driver
        .import_mesh("feature_mesh.stl", &bytes, Some(MeshUnitKind::Millimeter))?
        .map_err(|e| StepError::Execution(format!("import_mesh failed: {e}")))?;
    world.mark_driver_exercised();
    let insp = inspect_cad_document(&doc, true, None)
        .map_err(|e| StepError::Execution(format!("inspect STL doc: {e:?}")))?;
    let horiz_bores: Vec<_> = insp
        .logical_coaxial_holes
        .iter()
        .filter(|h| h.axis_dir[2].abs() < 0.25)
        .collect();
    let horiz_dia = horiz_bores.first().map_or(0.0, |h| h.diameter_mm);
    world.tier3.cad_obs = Some(CadExtendedObs {
        ok: true,
        error_kind: None,
        extent_mm: insp.size_mm,
        face_count: insp.face_count,
        planar_face_count: insp.planar_face_count,
        cylindrical_face_count: insp.cylindrical_face_count,
        spherical_face_count: 0,
        coaxial_group_size: insp.logical_coaxial_holes.len(),
        horizontal_bore_count: horiz_bores.len(),
        horizontal_bore_diameter_mm: horiz_dia,
        primary_value_mm: None,
        summary_mm: String::new(),
        summary_in: String::new(),
    });
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_step_unit_dimensions(
    obs: &CadExtendedObs,
    unit: StepLengthUnitFixture,
    expected_mm: [f64; 3],
) -> Result<(), StepError> {
    ensure_step!(
        obs.ok && obs.face_count >= 6,
        "unit STEP {unit:?} failed import (ok={}, faces={})",
        obs.ok,
        obs.face_count
    );
    ensure_approx_eq!(obs.extent_mm[0], expected_mm[0], 0.5, "STEP X extent mm");
    ensure_approx_eq!(obs.extent_mm[1], expected_mm[1], 0.5, "STEP Y extent mm");
    ensure_approx_eq!(obs.extent_mm[2], expected_mm[2], 0.5, "STEP Z extent mm");
    Ok(())
}

pub fn verify_step_rich_topology(
    obs: &CadExtendedObs,
    shape: StepRichTopologyShape,
) -> Result<(), StepError> {
    ensure_step!(obs.ok, "rich STEP inspection failed for {shape:?}");
    match shape {
        StepRichTopologyShape::MultiHoleConcavePlate => {
            ensure_step!(
                obs.cylindrical_face_count >= 6 && obs.planar_face_count >= 6,
                "expected >= 6 cylindrical & >= 6 planar faces, got cyl={} planar={}",
                obs.cylindrical_face_count,
                obs.planar_face_count
            );
        }
        StepRichTopologyShape::SphericalFaceSolid => {
            ensure_step!(
                obs.face_count >= 8 && obs.cylindrical_face_count >= 2,
                "expected rich boss solid faces >= 8 & cyl >= 2, got faces={} cyl={}",
                obs.face_count,
                obs.cylindrical_face_count
            );
        }
        StepRichTopologyShape::CoaxialSteppedBore => {
            ensure_step!(
                obs.cylindrical_face_count >= 2 && obs.coaxial_group_size >= 1,
                "expected coaxial stepped bore (>= 2 cyl faces, group >= 1), got cyl={} group={}",
                obs.cylindrical_face_count,
                obs.coaxial_group_size
            );
        }
    }
    Ok(())
}

pub fn verify_stl_feature_extraction(
    obs: &CadExtendedObs,
    feature: MeshFeatureExtendedKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.ok && obs.face_count >= 4,
        "STL feature extraction failed for {feature:?}"
    );
    match feature {
        MeshFeatureExtendedKind::HorizontalCylindricalBore => {
            ensure_step!(
                obs.horizontal_bore_count >= 1
                    && (obs.horizontal_bore_diameter_mm - 12.0).abs() <= 0.6,
                "expected horizontal bore D~12mm, got count={} dia={:.2}",
                obs.horizontal_bore_count,
                obs.horizontal_bore_diameter_mm
            );
        }
        MeshFeatureExtendedKind::TangentFilletPocket => {
            ensure_step!(
                obs.planar_face_count >= 4 && obs.cylindrical_face_count >= 1,
                "expected planar + cylindrical features on prismatic 2.5D STL, got planar={} cyl={}",
                obs.planar_face_count,
                obs.cylindrical_face_count
            );
        }
    }
    Ok(())
}

pub fn verify_extended_cad_measurement(
    obs: &CadExtendedObs,
    pair: CadExtendedMeasurePair,
) -> Result<(), StepError> {
    ensure_step!(
        obs.ok && !obs.summary_mm.is_empty() && !obs.summary_in.is_empty(),
        "extended CAD measurement {pair:?} produced empty summary"
    );
    if let Some(v) = obs.primary_value_mm {
        ensure_step!(
            v.is_finite() && v >= 0.0,
            "extended CAD measurement {pair:?} primary value invalid: {v}"
        );
    }
    Ok(())
}

pub fn verify_cad_measure_fault(
    obs: &CadExtendedObs,
    fault: CadMeasureFaultKind,
) -> Result<(), StepError> {
    ensure_step!(
        !obs.ok && obs.error_kind.as_deref() == Some(fault.as_str()),
        "expected CadMeasureResolveError '{}' for {fault:?}, got ok={} err={:?}",
        fault.as_str(),
        obs.ok,
        obs.error_kind
    );
    Ok(())
}

pub fn verify_cad_model_transform(
    obs: &CadExtendedObs,
    transform: CadModelTransformMode,
) -> Result<(), StepError> {
    match transform {
        CadModelTransformMode::InvalidZeroScale => {
            ensure_step!(
                !obs.ok && obs.error_kind.as_deref() == Some("invalid-zero-scale"),
                "expected invalid-zero-scale rejection, got ok={} err={:?}",
                obs.ok,
                obs.error_kind
            );
        }
        CadModelTransformMode::LayFlatToNegZ => {
            // 60x30x10 rotated so +X normal lies along -Z -> Z extent becomes ~60mm
            ensure_step!(
                obs.ok && obs.extent_mm[2] > 55.0,
                "expected lay-flat Z extent ~60mm, got {:?}",
                obs.extent_mm
            );
        }
        CadModelTransformMode::AlignEdgeToX => {
            // 60x30x10 rotated so +Y aligns with +X -> X extent becomes ~30mm, Y ~60mm
            ensure_step!(
                obs.ok
                    && (obs.extent_mm[0] - 30.0).abs() <= 0.5
                    && (obs.extent_mm[1] - 60.0).abs() <= 0.5,
                "expected align-edge 30x60 XY extents, got {:?}",
                obs.extent_mm
            );
        }
        CadModelTransformMode::FitAxisLength => {
            ensure_step!(
                obs.ok && (obs.extent_mm[0] - 120.0).abs() <= 0.5,
                "expected fit-axis X extent 120mm, got {:?}",
                obs.extent_mm
            );
        }
        CadModelTransformMode::MirrorXAxis => {
            ensure_step!(
                obs.ok && (obs.extent_mm[0] - 60.0).abs() <= 0.5 && obs.face_count >= 6,
                "expected mirrored X extent 60mm, got {:?} faces={}",
                obs.extent_mm,
                obs.face_count
            );
        }
    }
    Ok(())
}
