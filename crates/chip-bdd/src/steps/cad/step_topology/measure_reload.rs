//! Extended pair measurement, Y-up/mirror transforms, and associative STEP reload warning BDD steps.

#[cfg(test)]
use chip_cad::CadDocument;
use chip_cad::{
    CurveKind, EdgeId, MeasurementResult, ModelTransform, OrientedEdgeUse, SurfaceKind,
};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, SharedAvoidRegion,
    WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::DVec3;
use chip_project::{CadReloadReport, ModelEntry, ProjectDocument, compute_sha256_hex};

#[cfg(test)]
use crate::steps::cad::mesh_formats::verify_mesh_bounds_size;
use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::DriverExtendedPairMeasureOutcome,
    registry::{StepError, StepRegistry},
    steps::{
        cad::{
            mesh_formats::cad_doc_to_binary_stl_bytes,
            state::{CAD_BOUND_TOL_MM, CAD_MEASURE_TOL_MM},
        },
        params::{ExtendedCadMeasureMetric, ModelTransformAction, ReloadWarningChange},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Extended pair measurement & copyable readout
    reg.given(
        "an imported STEP model containing parallel cylindrical bores and stepped coaxial bores with generated dimensions",
        given_step_with_parallel_and_coaxial_bores,
    );
    reg.then_param(
        "the measurement tool reports the exact generated {metric:ExtendedCadMeasureMetric} within tolerance",
        then_extended_measurement_reports_metric,
    );
    reg.then(
        "the measurement tool produces a formatted copyable readout matching the measured values",
        then_measurement_produces_copyable_readout,
    );

    // Y-up -> Z-up & mirror transforms (single-action outline)
    reg.when_param(
        "I apply the {action:ModelTransformAction} model transform",
        when_apply_model_transform_action,
    );
    reg.then_param(
        "the {action:ModelTransformAction} transformed model preserves its expected bounds and outward surface orientation",
        then_single_model_transform_verified,
    );

    // Associative STEP reload warnings (single-change outline)
    reg.given(
        "a project referencing an initial STEP model with operations bound to an edge loop and a planar face",
        given_project_with_loop_and_face_ops,
    );
    reg.then_param(
        "associative CAD reload flags the {change:ReloadWarningChange} operation as needing re-selection with a diagnostic warning",
        then_reload_warning_change_verified,
    );
}

// ── Extended Pair Measurement & Copyable Readout ─────────────────────────────────────────────────

fn given_step_with_parallel_and_coaxial_bores(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_meas_lx_mm", 72.0, 104.0, 4.0);
    let ly = world.rng.f64_step("p45_meas_ly_mm", 52.0, 80.0, 4.0);
    let lz = world.rng.f64_step("p45_meas_lz_mm", 14.0, 22.0, 2.0);
    let cb_r = world.rng.f64_step("p45_meas_cb_r_mm", 7.0, 10.0, 1.0);
    let pilot_r = world.rng.f64_step("p45_meas_pilot_r_mm", 3.0, 5.0, 0.5);
    let cb_depth = 6.0;

    let step = build_parametric_plate_step(
        "extended_measure.step",
        [lx, ly, lz],
        0.0,
        &[(20.0, 20.0, 4.0)],
        &[(0.5 * lx, 0.5 * ly, cb_r, pilot_r, cb_depth)],
        false,
    )?;
    let doc = crate::steps::common::load_step_doc("extended_measure.step", step.as_bytes())?;

    let top_lines: Vec<(EdgeId, DVec3, DVec3)> = doc
        .edges
        .iter()
        .filter_map(|e| match e.curve {
            CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - lz).abs() < 0.05 && (end_mm.z - lz).abs() < 0.05 =>
            {
                Some((e.id, start_mm, end_mm))
            }
            _ => None,
        })
        .collect();
    let (v1_edge, v1_hint) = top_lines
        .iter()
        .min_by(|a, b| (a.1.x + a.1.y).total_cmp(&(b.1.x + b.1.y)))
        .map(|&(id, s, _)| (id, s))
        .ok_or_else(|| StepError::Execution("missing front-left top line edge".to_string()))?;
    let (v2_edge, v2_hint) = top_lines
        .iter()
        .max_by(|a, b| (a.2.x + a.2.y).total_cmp(&(b.2.x + b.2.y)))
        .map(|&(id, _, e)| (id, e))
        .ok_or_else(|| StepError::Execution("missing back-right top line edge".to_string()))?;

    let bot_plane = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z < -0.99 && origin_mm.z.abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing bottom Z=0 plane face".to_string()))?
        .id;
    let cb_cx = 0.5 * lx;
    let cb_cy = 0.5 * ly;
    let coax1 = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { axis_origin_mm, radius_mm, is_internal: true, .. }
                if (radius_mm - cb_r).abs() < 0.05
                    && (axis_origin_mm.x - cb_cx).abs() < 0.1
                    && (axis_origin_mm.y - cb_cy).abs() < 0.1
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore outer cylinder".to_string()))?
        .id;
    let coax2 = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { axis_origin_mm, radius_mm, is_internal: true, .. }
                if (radius_mm - pilot_r).abs() < 0.05
                    && (axis_origin_mm.x - cb_cx).abs() < 0.1
                    && (axis_origin_mm.y - cb_cy).abs() < 0.1
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore pilot cylinder".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("extended_measure.step", step.into_bytes());
    let st = &mut world.cad_state.p45_m3;
    st.ext_pair_active = true;
    st.ext_pair_v1_edge = Some(v1_edge);
    st.ext_pair_v1_hint = v1_hint;
    st.ext_pair_v2_edge = Some(v2_edge);
    st.ext_pair_v2_hint = v2_hint;
    st.ext_pair_plane_face = Some(bot_plane);
    st.ext_pair_coax1 = Some(coax1);
    st.ext_pair_coax2 = Some(coax2);
    st.ext_pair_expected_v2v_mm = v1_hint.distance(v2_hint);
    st.ext_pair_expected_p2p_mm = lz;
    st.ext_pair_expected_radial_wall_mm = (cb_r - pilot_r).abs();
    st.ext_pair_outcome = None;
    Ok(())
}

pub(crate) fn when_measure_extended_pair_targets(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let st = &world.cad_state.p45_m3;
    let v1_edge = st
        .ext_pair_v1_edge
        .ok_or_else(|| StepError::MissingState("ext_pair_v1_edge".to_string()))?;
    let v2_edge = st
        .ext_pair_v2_edge
        .ok_or_else(|| StepError::MissingState("ext_pair_v2_edge".to_string()))?;
    let plane_face = st
        .ext_pair_plane_face
        .ok_or_else(|| StepError::MissingState("ext_pair_plane_face".to_string()))?;
    let coax1 = st
        .ext_pair_coax1
        .ok_or_else(|| StepError::MissingState("ext_pair_coax1".to_string()))?;
    let coax2 = st
        .ext_pair_coax2
        .ok_or_else(|| StepError::MissingState("ext_pair_coax2".to_string()))?;

    let out = world.driver.measure_extended_pair_targets(
        &doc,
        model_ref,
        v1_edge,
        st.ext_pair_v1_hint,
        v2_edge,
        st.ext_pair_v2_hint,
        plane_face,
        coax1,
        coax2,
    )?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.ext_pair_outcome = Some(out);
    Ok(())
}

/// Verifies `vertex-to-vertex`, `point-to-plane`, or `coaxial-bore-alignment` measurement accuracy.
pub fn verify_extended_pair_metric(
    out: &DriverExtendedPairMeasureOutcome,
    metric: ExtendedCadMeasureMetric,
    expected_val_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match metric {
        ExtendedCadMeasureMetric::VertexToVertexDistance => match out.vertex_to_vertex {
            MeasurementResult::PointToPoint { distance_3d_mm, .. } => {
                if (distance_3d_mm - expected_val_mm).abs() > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "vertex-to-vertex distance {distance_3d_mm:.4} mm != expected {expected_val_mm:.4} mm"
                    )));
                }
                Ok(())
            }
            ref other => Err(StepError::Assertion(format!(
                "expected PointToPoint for vertex-to-vertex, got {other:?}"
            ))),
        },
        ExtendedCadMeasureMetric::PointToPlaneDistance => match out.point_to_plane {
            MeasurementResult::PointToPlane {
                abs_distance_mm, ..
            } => {
                if (abs_distance_mm - expected_val_mm).abs() > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "point-to-plane distance {abs_distance_mm:.4} mm != expected {expected_val_mm:.4} mm"
                    )));
                }
                Ok(())
            }
            ref other => Err(StepError::Assertion(format!(
                "expected PointToPlane for point-to-plane, got {other:?}"
            ))),
        },
        ExtendedCadMeasureMetric::CoaxialBoreAlignment => match out.coaxial_bore_alignment {
            MeasurementResult::CylinderToCylinder {
                parallel_axes,
                perpendicular_pitch_mm: Some(pitch),
                min_wall_thickness_mm: Some(wall),
                ..
            } => {
                if !parallel_axes || pitch > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "coaxial bores not aligned: parallel_axes={parallel_axes}, pitch={pitch:.5} mm"
                    )));
                }
                if (wall - expected_val_mm).abs() > tol_mm {
                    return Err(StepError::Assertion(format!(
                        "coaxial radial step wall {wall:.4} mm != expected {expected_val_mm:.4} mm"
                    )));
                }
                Ok(())
            }
            ref other => Err(StepError::Assertion(format!(
                "expected CylinderToCylinder for coaxial bore alignment, got {other:?}"
            ))),
        },
    }
}

fn then_extended_measurement_reports_metric(
    world: &mut BddWorld,
    metric: ExtendedCadMeasureMetric,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let out = st
        .ext_pair_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_pair_outcome".to_string()))?;
    let expected = match metric {
        ExtendedCadMeasureMetric::VertexToVertexDistance => st.ext_pair_expected_v2v_mm,
        ExtendedCadMeasureMetric::PointToPlaneDistance => st.ext_pair_expected_p2p_mm,
        ExtendedCadMeasureMetric::CoaxialBoreAlignment => st.ext_pair_expected_radial_wall_mm,
    };
    verify_extended_pair_metric(out, metric, expected, CAD_MEASURE_TOL_MM)
}

/// Verifies formatted copyable readouts (`mm` and `in`) include expected prefixes and values.
pub fn verify_copyable_measurement_readout(
    out: &DriverExtendedPairMeasureOutcome,
) -> Result<(), StepError> {
    if !out.copy_text_v2v_mm.contains("Dist=") || !out.copy_text_v2v_mm.contains("mm") {
        return Err(StepError::Assertion(format!(
            "vertex-to-vertex copyable readout malformed: '{}'",
            out.copy_text_v2v_mm
        )));
    }
    if !out.copy_text_p2p_mm.contains("PerpDist=") || !out.copy_text_p2p_mm.contains("mm") {
        return Err(StepError::Assertion(format!(
            "point-to-plane copyable readout malformed: '{}'",
            out.copy_text_p2p_mm
        )));
    }
    if !out.copy_text_coax_mm.contains("PitchXY=") || !out.copy_text_coax_mm.contains("Wall=") {
        return Err(StepError::Assertion(format!(
            "coaxial bore copyable readout malformed: '{}'",
            out.copy_text_coax_mm
        )));
    }
    if !out.copy_text_v2v_in.contains("Dist=") || !out.copy_text_v2v_in.contains("in") {
        return Err(StepError::Assertion(format!(
            "inch copyable readout malformed: '{}'",
            out.copy_text_v2v_in
        )));
    }
    Ok(())
}

fn then_measurement_produces_copyable_readout(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .cad_state
        .p45_m3
        .ext_pair_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_pair_outcome".to_string()))?;
    verify_copyable_measurement_readout(out)
}

// ── Y-Up -> Z-Up & Mirror Transforms ─────────────────────────────────────────────────────────────

fn when_apply_model_transform_action(
    world: &mut BddWorld,
    action: ModelTransformAction,
) -> Result<(), StepError> {
    let model_path = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?
        .temp_file
        .path
        .clone();
    let xf = match action {
        ModelTransformAction::ConvertYUpToZUp => ModelTransform::y_up_to_z_up(),
        ModelTransformAction::MirrorAcrossYzPlane => ModelTransform::mirror_across_yz(),
    };
    let doc = world
        .driver
        .transform_model(&model_path, &xf)?
        .map_err(|e| StepError::Execution(format!("transform_model({action:?}) failed: {e}")))?;
    world.mark_driver_exercised();
    match action {
        ModelTransformAction::ConvertYUpToZUp => {
            world.cad_state.p45_m3.yup_transformed_doc = Some(doc);
        }
        ModelTransformAction::MirrorAcrossYzPlane => {
            world.cad_state.p45_m3.mirrored_transformed_doc = Some(doc);
        }
    }
    Ok(())
}

/// Verifies outward surface orientation (positive divergence-theorem signed volume AND outward
/// planar normals) on a transformed or mirrored [`CadDocument`].
#[cfg(test)]
pub fn verify_mirrored_outward_orientation(doc: &CadDocument) -> Result<(), StepError> {
    if doc.render_mesh.pick_triangles.is_empty() {
        return Err(StepError::Assertion(
            "mirrored model has zero triangles".to_string(),
        ));
    }
    let signed_vol: f64 = doc
        .render_mesh
        .pick_triangles
        .iter()
        .map(|t| t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0)
        .sum();
    if signed_vol <= 1.0 {
        return Err(StepError::Assertion(format!(
            "mirrored model has non-positive signed volume ({signed_vol:.3} mm^3); winding is inverted!"
        )));
    }
    for face in &doc.faces {
        if let SurfaceKind::Plane { normal, .. } = face.surface {
            let tri = doc
                .render_mesh
                .pick_triangles
                .iter()
                .find(|t| t.face_id == face.id);
            if let Some(t) = tri {
                let tn = (t.v1_mm - t.v0_mm)
                    .cross(t.v2_mm - t.v0_mm)
                    .normalize_or_zero();
                if tn.dot(normal) < 0.95 {
                    return Err(StepError::Assertion(format!(
                        "mirrored face {:?} plane normal {normal:?} disagrees with triangle normal {tn:?}",
                        face.id
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Verifies a single [`ModelTransformAction`] transformed document's bounds and outward orientation.
#[cfg(test)]
pub fn verify_single_model_transform_action(
    action: ModelTransformAction,
    doc: &CadDocument,
    orig_size: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    let [lx, ly, lz] = orig_size;
    match action {
        ModelTransformAction::ConvertYUpToZUp => {
            verify_mesh_bounds_size(doc, [lx, lz, ly], tol_mm, "Y-up -> Z-up model")?;
            verify_mirrored_outward_orientation(doc)
        }
        ModelTransformAction::MirrorAcrossYzPlane => {
            verify_mesh_bounds_size(doc, [lx, ly, lz], tol_mm, "mirrored YZ model")?;
            if (doc.aabb_mm.min.x + lx).abs() > tol_mm || doc.aabb_mm.max.x.abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "mirrored X bounds [{:.3}, {:.3}] != expected [{:.3}, 0.000]",
                    doc.aabb_mm.min.x, doc.aabb_mm.max.x, -lx
                )));
            }
            verify_mirrored_outward_orientation(doc)
        }
    }
}

/// Legacy combined Y-up + mirrored bounds verifier retained for unit test coverage.
#[cfg(test)]
pub fn verify_yup_and_mirrored_bounds(
    yup_doc: &CadDocument,
    mirrored_doc: &CadDocument,
    orig_size: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    let [lx, ly, lz] = orig_size;
    verify_mesh_bounds_size(yup_doc, [lx, lz, ly], tol_mm, "Y-up -> Z-up model")?;
    verify_mesh_bounds_size(mirrored_doc, [lx, ly, lz], tol_mm, "mirrored YZ model")?;
    if (mirrored_doc.aabb_mm.min.x + lx).abs() > tol_mm || mirrored_doc.aabb_mm.max.x.abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "mirrored X bounds [{:.3}, {:.3}] != expected [{:.3}, 0.000]",
            mirrored_doc.aabb_mm.min.x, mirrored_doc.aabb_mm.max.x, -lx
        )));
    }
    Ok(())
}

fn then_single_model_transform_verified(
    world: &mut BddWorld,
    action: ModelTransformAction,
) -> Result<(), StepError> {
    let (orig_size, doc) = {
        let mt = world
            .cad_state
            .model_transform
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?;
        let st = &world.cad_state.p45_m3;
        let doc = match action {
            ModelTransformAction::ConvertYUpToZUp => st
                .yup_transformed_doc
                .clone()
                .ok_or_else(|| StepError::MissingState("yup_transformed_doc".to_string()))?,
            ModelTransformAction::MirrorAcrossYzPlane => st
                .mirrored_transformed_doc
                .clone()
                .ok_or_else(|| StepError::MissingState("mirrored_transformed_doc".to_string()))?,
        };
        (mt.size_mm, doc)
    };
    let stl_bytes = cad_doc_to_binary_stl_bytes(&doc);
    let files = std::collections::BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: None,
        cad_doc: Some(&doc),
        primary_model_bytes: Some(("transformed_model.stl", &stl_bytes)),
        model_files: &files,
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
        .map_err(|e| StepError::Assertion(format!("transform query_cad_inspection failed: {e}")))?;
    world.mark_driver_exercised();
    let [lx, ly, lz] = orig_size;
    let expected = match action {
        ModelTransformAction::ConvertYUpToZUp => [lx, lz, ly],
        ModelTransformAction::MirrorAcrossYzPlane => [lx, ly, lz],
    };
    let sz = rep.size_mm;
    world.record_observation(
        "model_transform.size_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    world.record_observation(
        "model_transform.all_normals_outward",
        rep.all_face_normals_outward.to_string(),
    );
    if (sz[0] - expected[0]).abs() > CAD_BOUND_TOL_MM
        || (sz[1] - expected[1]).abs() > CAD_BOUND_TOL_MM
        || (sz[2] - expected[2]).abs() > CAD_BOUND_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "{action:?} bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm",
            sz[0], sz[1], sz[2], expected[0], expected[1], expected[2]
        )));
    }
    if matches!(action, ModelTransformAction::MirrorAcrossYzPlane)
        && ((rep.aabb_min_mm[0] + lx).abs() > CAD_BOUND_TOL_MM
            || rep.aabb_max_mm[0].abs() > CAD_BOUND_TOL_MM)
    {
        return Err(StepError::Assertion(format!(
            "mirrored X bounds [{:.3}, {:.3}] != expected [{:.3}, 0.000]",
            rep.aabb_min_mm[0], rep.aabb_max_mm[0], -lx
        )));
    }
    if !rep.all_face_normals_outward
        || rep
            .mesh_summary
            .as_ref()
            .is_some_and(|ms| ms.signed_volume_mm3 <= 1.0)
    {
        return Err(StepError::Assertion(format!(
            "{action:?} transformed model reported inverted face normals"
        )));
    }
    Ok(())
}

// ── Missing Edge Loop & Ambiguous Face Rematch Reload Warnings ───────────────────────────────────

fn given_project_with_loop_and_face_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_rel_lx_mm", 92.0, 116.0, 4.0);
    let ly = world.rng.f64_step("p45_rel_ly_mm", 64.0, 84.0, 4.0);
    let lz = world.rng.f64_step("p45_rel_lz_mm", 14.0, 20.0, 2.0);
    let cb_r = world.rng.f64_step("p45_rel_cb_r_mm", 7.0, 9.0, 1.0);
    let pilot_r = 3.5;
    let cb_depth = 6.0;

    let step_v1 = build_parametric_plate_step(
        "reload_warn_v1.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[(0.5 * lx, 0.5 * ly, cb_r, pilot_r, cb_depth)],
        false,
    )?;
    let v1_bytes = step_v1.into_bytes();
    let doc_v1 = crate::steps::common::load_step_doc("reload_warn_v1.step", &v1_bytes)?;

    let top_face = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - lz).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing top face in Rev 1".to_string()))?;
    let inner_loop_id = *top_face
        .inner_loops
        .first()
        .ok_or_else(|| StepError::Execution("missing counterbore inner loop on top face".into()))?;
    let loop_binding = doc_v1
        .bind_loop(inner_loop_id)
        .ok_or_else(|| StepError::Execution("failed to bind counterbore inner loop".into()))?;

    let z_floor = lz - cb_depth;
    let floor_face = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_floor).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore floor face in Rev 1".into()))?;
    let face_binding = doc_v1
        .bind_face(floor_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind counterbore floor face".into()))?;

    let sha = compute_sha256_hex(&v1_bytes);
    let mut project = ProjectDocument::new("Reload Warnings Project");
    project
        .models
        .push(ModelEntry::new("model_1", "reload_warn_v1.step", &sha));
    let tool = flat_endmill("t_flat_6", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    let top_face_binding = doc_v1
        .bind_face(top_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind top planar face for WCS".into()))?;
    let top_x_edge_binding = doc_v1
        .edges
        .iter()
        .find(|e| {
            matches!(
                e.curve,
                CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - lz).abs() < 0.05
                    && (end_mm.z - lz).abs() < 0.05
                    && (start_mm.y - end_mm.y).abs() < 0.05
            )
        })
        .and_then(|e| doc_v1.bind_edge(e.id));
    setup.wcs.orientation = WcsOrientationMode::SelectXYPlane {
        face_ref: top_face_binding,
        flip_z: false,
        x_edge_ref: top_x_edge_binding,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    if let Some(bore_binding) = doc_v1
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { radius_mm, is_internal: true, .. }
                if (radius_mm - cb_r).abs() < 0.05
            )
        })
        .and_then(|f| doc_v1.bind_face(f.id))
    {
        setup.wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::HoleAxisCenter {
                hole_face: bore_binding,
                top_rim: true,
            },
        };
    }

    let mut op_loop = Operation::new(
        "op_loop_bound",
        "Deburr Counterbore Loop",
        OperationKind::Deburr3D,
    );
    op_loop.tool_id = Some(tool.id.clone());
    op_loop.selections.push(GeometrySelectionItem::ClosedLoop {
        binding: loop_binding,
        reverse: false,
        side_flip: false,
    });
    op_loop.runtime_status = OperationStatus::Clean;

    let mut op_face = Operation::new(
        "op_face_bound",
        "Finish Counterbore Floor",
        OperationKind::Pocket2D,
    );
    op_face.tool_id = Some(tool.id.clone());
    op_face.selections.push(GeometrySelectionItem::PlanarFace {
        binding: face_binding.clone(),
    });
    op_face.runtime_status = OperationStatus::Clean;

    let mut shared_avoid = SharedAvoidRegion::new("avoid_reload_face", "Reload Bound Keepout");
    shared_avoid
        .selections
        .push(GeometrySelectionItem::PlanarFace {
            binding: face_binding,
        });
    project.avoid_regions.push(shared_avoid);
    if let (Some(body), Some(edge_bind)) = (
        doc_v1.bodies.first(),
        doc_v1
            .edges
            .iter()
            .find(|e| {
                matches!(
                    e.curve,
                    CurveKind::CircleArc { radius_mm, .. }
                    if (radius_mm - cb_r).abs() < 0.05
                )
            })
            .and_then(|e| doc_v1.bind_edge(e.id).map(|b| (e.id, b))),
    ) {
        let mut op_edge = Operation::new(
            "op_edge_bound",
            "Deburr Top Edge Chain",
            OperationKind::Deburr3D,
        );
        op_edge.tool_id = Some(tool.id.clone());
        op_edge.selections.push(GeometrySelectionItem::OpenChain {
            body_id: body.id,
            start_edge: edge_bind.1.clone(),
            end_edge: edge_bind.1,
            resolved_edges: vec![OrientedEdgeUse {
                edge_id: edge_bind.0,
                forward: true,
            }],
            reverse: false,
            side_flip: false,
        });
        op_edge.runtime_status = OperationStatus::Clean;
        setup.operations.push(op_edge);
    }

    setup.operations.push(op_loop);
    setup.operations.push(op_face);

    let mut setup2 = Setup::new("setup_2", "Setup 2 Axis WCS", WorkOffsetSlot::G55);
    if let (Some(tf_bind), Some(edge_bind)) = (
        doc_v1.bind_face(top_face.id),
        doc_v1
            .edges
            .iter()
            .find(|e| {
                matches!(
                    e.curve,
                    CurveKind::Line { start_mm, end_mm }
                    if (start_mm.z - lz).abs() < 0.05
                        && (end_mm.z - lz).abs() < 0.05
                        && (start_mm.y - end_mm.y).abs() < 0.05
                )
            })
            .and_then(|e| doc_v1.bind_edge(e.id)),
    ) {
        setup2.wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: WcsAxisRef::FaceAxis(tf_bind),
            x_ref: Some(WcsAxisRef::EdgeDirection(edge_bind.clone())),
            flip_z: false,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        setup2.wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeMidpoint(edge_bind),
        };
    }
    project.setups = vec![setup, setup2];

    world.cad_doc = Some(doc_v1);
    world.install_project(project.clone());
    world.set_primary_model_bytes("reload_warn_v1.step", v1_bytes.clone());
    let st = &mut world.cad_state.p45_m3;
    st.reload_warn_plate_size = [lx, ly, lz];
    st.reload_warn_cb_r = cb_r;
    st.reload_warn_pilot_r = pilot_r;
    st.reload_warn_cb_depth = cb_depth;
    st.reload_warn_v1_bytes = v1_bytes;
    st.reload_warn_base_project = Some(project);
    st.reload_missing_loop_report = None;
    st.reload_missing_loop_project = None;
    st.reload_ambig_face_report = None;
    st.reload_ambig_face_project = None;
    Ok(())
}

pub(crate) fn when_reload_revised_step_removed_edge_loop(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let size = st.reload_warn_plate_size;
    let v1_bytes = st.reload_warn_v1_bytes.clone();
    let mut project = st
        .reload_warn_base_project
        .clone()
        .ok_or_else(|| StepError::MissingState("reload_warn_base_project".to_string()))?;

    let step_v2 =
        build_parametric_plate_step("reload_removed_loop_v2.step", size, 0.0, &[], &[], true)?;
    let outcome = world.driver.reload_step(
        &mut project,
        "reload_warn_v1.step",
        &v1_bytes,
        "reload_removed_loop_v2.step",
        step_v2.as_bytes(),
        true,
    )?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.reload_missing_loop_report = Some(outcome.report);
    world.cad_state.p45_m3.reload_missing_loop_project = Some(project);
    Ok(())
}

pub(crate) fn when_reload_revised_step_ambiguous_face_rematch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    let [lx, ly, lz] = st.reload_warn_plate_size;
    let cb_r = st.reload_warn_cb_r;
    let pilot_r = st.reload_warn_pilot_r;
    let cb_depth = st.reload_warn_cb_depth;
    let v1_bytes = st.reload_warn_v1_bytes.clone();
    let mut project = st
        .reload_warn_base_project
        .clone()
        .ok_or_else(|| StepError::MissingState("reload_warn_base_project".to_string()))?;

    let dx = (cb_r + 3.0).min(0.22 * lx);
    let step_v2 = build_parametric_plate_step(
        "reload_ambig_face_v2.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[
            (0.5 * lx - dx, 0.5 * ly, cb_r, pilot_r, cb_depth),
            (0.5 * lx + dx, 0.5 * ly, cb_r, pilot_r, cb_depth),
        ],
        true,
    )?;
    let outcome = world.driver.reload_step(
        &mut project,
        "reload_warn_v1.step",
        &v1_bytes,
        "reload_ambig_face_v2.step",
        step_v2.as_bytes(),
        true,
    )?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.reload_ambig_face_report = Some(outcome.report);
    world.cad_state.p45_m3.reload_ambig_face_project = Some(project);
    Ok(())
}

/// Verifies a single reload warning change (`removed-edge-loop` or `ambiguous-face-rematch`).
pub fn verify_reload_warning_change(
    change: ReloadWarningChange,
    report: &CadReloadReport,
    project: &ProjectDocument,
) -> Result<(), StepError> {
    if report.needs_repick_count == 0 {
        return Err(StepError::Assertion(format!(
            "{change:?} reload must report needs_repick_count >= 1"
        )));
    }
    match change {
        ReloadWarningChange::RemovedEdgeLoop => {
            let loop_op = project
                .setups
                .first()
                .and_then(|s| s.operations.iter().find(|o| o.id == "op_loop_bound"))
                .ok_or_else(|| StepError::MissingState("op_loop_bound".to_string()))?;
            match &loop_op.runtime_status {
                OperationStatus::NeedsRepick { message } if !message.trim().is_empty() => Ok(()),
                other => Err(StepError::Assertion(format!(
                    "expected op_loop_bound to be flagged NeedsRepick with warning, got {other:?}"
                ))),
            }
        }
        ReloadWarningChange::AmbiguousFaceRematch => {
            let face_op = project
                .setups
                .first()
                .and_then(|s| s.operations.iter().find(|o| o.id == "op_face_bound"))
                .ok_or_else(|| StepError::MissingState("op_face_bound".to_string()))?;
            match &face_op.runtime_status {
                OperationStatus::NeedsRepick { message }
                    if message.to_ascii_lowercase().contains("ambiguous") =>
                {
                    Ok(())
                }
                other => Err(StepError::Assertion(format!(
                    "expected op_face_bound to be flagged NeedsRepick with ambiguity warning, got {other:?}"
                ))),
            }
        }
    }
}

/// Legacy combined reload warning verifier retained for unit test coverage.
#[cfg(test)]
pub fn verify_reload_missing_loop_and_ambiguous_face_warnings(
    missing_report: &CadReloadReport,
    missing_project: &ProjectDocument,
    ambig_report: &CadReloadReport,
    ambig_project: &ProjectDocument,
) -> Result<(), StepError> {
    verify_reload_warning_change(
        ReloadWarningChange::RemovedEdgeLoop,
        missing_report,
        missing_project,
    )?;
    verify_reload_warning_change(
        ReloadWarningChange::AmbiguousFaceRematch,
        ambig_report,
        ambig_project,
    )
}

fn then_reload_warning_change_verified(
    world: &mut BddWorld,
    change: ReloadWarningChange,
) -> Result<(), StepError> {
    let st = &world.cad_state.p45_m3;
    match change {
        ReloadWarningChange::RemovedEdgeLoop => {
            let rep = st
                .reload_missing_loop_report
                .as_ref()
                .ok_or_else(|| StepError::MissingState("reload_missing_loop_report".to_string()))?;
            let proj = st.reload_missing_loop_project.as_ref().ok_or_else(|| {
                StepError::MissingState("reload_missing_loop_project".to_string())
            })?;
            verify_reload_warning_change(change, rep, proj)
        }
        ReloadWarningChange::AmbiguousFaceRematch => {
            let rep = st
                .reload_ambig_face_report
                .as_ref()
                .ok_or_else(|| StepError::MissingState("reload_ambig_face_report".to_string()))?;
            let proj = st
                .reload_ambig_face_project
                .as_ref()
                .ok_or_else(|| StepError::MissingState("reload_ambig_face_project".to_string()))?;
            verify_reload_warning_change(change, rep, proj)
        }
    }
}
