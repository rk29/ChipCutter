//! Tool B6 — Extended CAD Topology Inspection, Single-or-Pair Entity Measurement, and
//! Measured Operation Bottom Height (`SetOperationBottomHeightWcs` + Undo) BDD steps.

use chip_cad::{
    CadKernel, CadMeasureTargetSpec, MeasureSnapTarget, MeasurementResult, MonstertruckKernel,
};
use chip_cam::{HeightReference, HeightSpec};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2};
use chip_project::{ModelEntry, compute_sha256_hex};

use super::{P54CadMeasureEntityKind, P54CadMeasureFault};
use crate::{
    builders::geometry::{build_parametric_plate_step, build_pocketed_plate_step},
    context::{ModelArchetype, ModelFeatures, ModelFormat},
    driver::p54_types::{SetOperationBottomHeightRequest, SetupInspectionReport},
    registry::{StepError, StepRegistry},
    steps::p54_quant_stats::{QuantCmp, assert_quant_between, assert_quant_metric},
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "a parametric-block 3D model of dimensions {w:VarNum} by {d:VarNum} by {h:VarNum} mm",
        given_parametric_block_model,
    );
    reg.given(
        "a bored-flange-and-curved-sleeve 3D model",
        given_bored_flange_and_curved_sleeve_model,
    );
    reg.given(
        "a prismatic-with-cylindrical-hole 3D model",
        given_prismatic_with_cylindrical_hole_model,
    );
    reg.given_template(
        "a stepped-block 3D model with vertex offset {span_x:VarNum} mm in X and {span_z:VarNum} mm in Z",
        given_stepped_block_with_vertex_offset,
    );
    reg.given(
        "a prismatic-pocket-block 3D model",
        given_prismatic_pocket_block_model,
    );
    reg.given(
        "the measured pocket floor face height has been applied to the active operation bottom height",
        given_measured_pocket_floor_applied,
    );

    reg.when(
        "I inspect the imported 3D model summary",
        when_inspect_imported_3d_model_summary,
    );
    reg.when(
        "I inspect the 3D model surface topology",
        when_inspect_3d_model_surface_topology,
    );
    reg.when_param(
        "I measure a single {entity_kind:P54CadMeasureEntityKind} entity on the 3D model",
        when_measure_single_cad_entity,
    );
    reg.when(
        "I measure between the two reference vertices on the 3D model",
        when_measure_between_two_reference_vertices,
    );
    reg.when(
        "I apply the measured pocket floor face height to the active operation bottom height",
        when_apply_measured_pocket_floor_bottom_height,
    );
    reg.when_param(
        "I submit an invalid {fault:P54CadMeasureFault} CAD entity measurement query",
        when_submit_invalid_cad_measure_query,
    );

    reg.then_template(
        "I expect that model size X is between {low:VarNum} and {high:VarNum} mm",
        then_model_size_x_between,
    );
    reg.then_template(
        "I expect that model size Y is between {low:VarNum} and {high:VarNum} mm",
        then_model_size_y_between,
    );
    reg.then_template(
        "I expect that model size Z is between {low:VarNum} and {high:VarNum} mm",
        then_model_size_z_between,
    );
    reg.then_template(
        "I expect that model planar face count is >= {min:usize}",
        then_model_planar_face_count_ge,
    );
    reg.then(
        "every inspected surface face reports an outward surface normal",
        then_every_surface_face_outward_normal,
    );
    reg.then_template(
        "I expect that top planar deck inner hole loop count is >= {min:usize}",
        then_top_planar_deck_inner_hole_loop_count_ge,
    );
    reg.then(
        "the curved periodic sleeve reports a closed periodic surface boundary",
        then_curved_periodic_sleeve_closed_boundary,
    );
    reg.then_param(
        "the single-entity measurement reports exact {entity_kind:P54CadMeasureEntityKind} dimensions in work coordinates",
        then_single_entity_measurement_exact,
    );
    reg.then_template(
        "I expect that measured vertex delta X is between {low:VarNum} and {high:VarNum} mm",
        then_measured_vertex_delta_x_between,
    );
    reg.then_template(
        "I expect that measured vertex delta Z is between {low:VarNum} and {high:VarNum} mm",
        then_measured_vertex_delta_z_between,
    );
    reg.then_template(
        "the active operation bottom height matches the measured pocket floor height within {tol:VarNum} mm",
        then_active_op_bottom_height_matches_measured,
    );
    reg.then_template(
        "the active operation bottom height matches its previous bottom height within {tol:VarNum} mm",
        then_active_op_bottom_height_matches_previous,
    );
    reg.then_param(
        "the CAD entity measurement query is rejected with a {fault:P54CadMeasureFault} error",
        then_cad_measure_query_rejected,
    );
}

fn install_step_model(
    world: &mut BddWorld,
    model_id: &str,
    file_name: &str,
    step_text: String,
    archetype: Option<ModelArchetype>,
) -> Result<ModelFeatures, StepError> {
    world.reset_contextual_project();
    let bytes = step_text.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load {file_name}: {e}")))?;
    let sha = compute_sha256_hex(&bytes);
    let project = world.ensure_contextual_project();
    project
        .models
        .push(ModelEntry::new(model_id, file_name, &sha));

    let features = ModelFeatures::from_bounds(
        archetype,
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some(model_id.to_string());
    world.cursor.model_features = Some(features.clone());
    world.p54.last_cad_inspection = None;
    world.p54.last_cad_measure = None;
    world.p54.last_query_error = None;
    world.p54.previous_op_bottom_height_mm = None;
    world.p54.measured_target_z_wcs_mm = None;
    Ok(features)
}

fn given_parametric_block_model(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let w = args.var_num("w")?;
    let d = args.var_num("d")?;
    let h = args.var_num("h")?;
    let step =
        build_parametric_plate_step("p54_param_block.step", [w, d, h], 0.0, &[], &[], false)?;
    let _ = install_step_model(
        world,
        "model_p54_param_block",
        "p54_param_block.step",
        step,
        Some(ModelArchetype::PrismaticBlock),
    )?;
    Ok(())
}

fn given_bored_flange_and_curved_sleeve_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step = build_parametric_plate_step(
        "p54_bored_flange_sleeve.step",
        [64.0, 52.0, 14.0],
        0.0,
        &[(32.0, 26.0, 7.0)],
        &[],
        false,
    )?;
    let _ = install_step_model(
        world,
        "model_p54_bored_flange",
        "p54_bored_flange_sleeve.step",
        step,
        Some(ModelArchetype::ThroughHolePlate),
    )?;
    Ok(())
}

fn given_prismatic_with_cylindrical_hole_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step = build_parametric_plate_step(
        "p54_prismatic_hole.step",
        [60.0, 44.0, 14.0],
        0.0,
        &[(30.0, 22.0, 5.0)],
        &[],
        false,
    )?;
    let _ = install_step_model(
        world,
        "model_p54_prismatic_hole",
        "p54_prismatic_hole.step",
        step,
        Some(ModelArchetype::ThroughHolePlate),
    )?;
    Ok(())
}

fn given_stepped_block_with_vertex_offset(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let span_x = args.var_num("span_x")?;
    let span_z = args.var_num("span_z")?;
    let step = build_parametric_plate_step(
        "p54_stepped_block.step",
        [span_x, 32.0, span_z],
        0.0,
        &[],
        &[],
        false,
    )?;
    let _ = install_step_model(
        world,
        "model_p54_stepped_block",
        "p54_stepped_block.step",
        step,
        Some(ModelArchetype::PrismaticBlock),
    )?;
    Ok(())
}

fn given_prismatic_pocket_block_model(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = 60.0;
    let ly = 48.0;
    let lz = 16.0;
    let margin = 10.0;
    let pocket_depth = 6.0;
    let step = build_pocketed_plate_step(lx, ly, lz, margin, pocket_depth)?;
    let mut features = install_step_model(
        world,
        "model_p54_pocket_block",
        "p54_pocket_block.step",
        step,
        Some(ModelArchetype::PocketedPlate),
    )?;
    features.pocket_margin_mm = Some(margin);
    features.pocket_floor_z_mm = Some(lz - pocket_depth);
    features.pocket_depth_mm = Some(pocket_depth);
    features.pocket_bounds_xy = Some((
        DVec2::new(margin, margin),
        DVec2::new(lx - margin, ly - margin),
    ));
    world.cursor.model_features = Some(features);
    Ok(())
}

fn when_inspect_imported_3d_model_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("query_cad_inspection failed: {e}")))?;
    world.record_observation(
        "cad.size_mm",
        format!(
            "{:.3} x {:.3} x {:.3}",
            rep.size_mm[0], rep.size_mm[1], rep.size_mm[2]
        ),
    );
    world.record_observation("cad.planar_faces", rep.planar_face_count.to_string());
    world.p54.last_cad_inspection = Some(rep);
    Ok(())
}

fn when_inspect_3d_model_surface_topology(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
        .map_err(|e| StepError::Assertion(format!("query_cad_inspection(topology) failed: {e}")))?;
    world.record_observation(
        "cad.all_face_normals_outward",
        rep.all_face_normals_outward.to_string(),
    );
    world.p54.last_cad_inspection = Some(rep);
    Ok(())
}

fn when_measure_single_cad_entity(
    world: &mut BddWorld,
    entity_kind: P54CadMeasureEntityKind,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let target = match entity_kind {
        P54CadMeasureEntityKind::PlanarFace => {
            let insp = world
                .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
                .map_err(|e| StepError::Assertion(format!("query_cad_inspection failed: {e}")))?;
            let fid = insp
                .faces_topology
                .as_ref()
                .and_then(|tf| {
                    tf.iter()
                        .find(|f| f.surface_kind == "plane" && f.normal_or_axis[2] > 0.99)
                })
                .map(|f| f.face_id)
                .ok_or_else(|| StepError::Execution("missing top planar face".to_string()))?;
            CadMeasureTargetSpec::PlanarFace { face_id: fid }
        }
        P54CadMeasureEntityKind::LinearEdge => {
            let doc = world
                .cad_doc
                .as_ref()
                .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
            let eid = doc
                .edges
                .iter()
                .find(|e| matches!(e.curve, chip_cad::CurveKind::Line { .. }) && e.length_mm > 1.0)
                .map(|e| e.id.0)
                .ok_or_else(|| StepError::Execution("missing linear edge".to_string()))?;
            CadMeasureTargetSpec::Edge { edge_id: eid }
        }
        P54CadMeasureEntityKind::CircularEdge => {
            let doc = world
                .cad_doc
                .as_ref()
                .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
            let eid = doc
                .edges
                .iter()
                .find(|e| matches!(e.curve, chip_cad::CurveKind::CircleArc { .. }))
                .map(|e| e.id.0)
                .ok_or_else(|| StepError::Execution("missing circular edge".to_string()))?;
            CadMeasureTargetSpec::Edge { edge_id: eid }
        }
        P54CadMeasureEntityKind::ModelVertex => CadMeasureTargetSpec::Vertex { vertex_idx: 0 },
    };

    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_measure(env, Some(setup_idx), target, None))?
        .map_err(|e| {
            StepError::Assertion(format!("single-entity query_cad_measure failed: {e}"))
        })?;
    world.record_observation("cad_measure.single_summary", &rep.summary_mm);
    world.p54.last_cad_measure = Some(rep);
    Ok(())
}

fn when_measure_between_two_reference_vertices(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let (v_min_idx, v_max_idx) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let topo = chip_cad::TopologyGraph::build(doc);
        let lo = topo
            .vertices_mm
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.x + a.y + a.z).total_cmp(&(b.x + b.y + b.z)))
            .map(|(i, _)| i)
            .ok_or_else(|| StepError::Execution("no welded vertices in stepped block".into()))?;
        let hi = topo
            .vertices_mm
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| (a.x + a.z - a.y).total_cmp(&(b.x + b.z - b.y)))
            .map(|(i, _)| i)
            .ok_or_else(|| StepError::Execution("no opposite vertex in stepped block".into()))?;
        (lo, hi)
    };
    let rep = world
        .query_with_driver(|drv, env| {
            drv.query_cad_measure(
                env,
                Some(setup_idx),
                CadMeasureTargetSpec::Vertex {
                    vertex_idx: v_min_idx,
                },
                Some(CadMeasureTargetSpec::Vertex {
                    vertex_idx: v_max_idx,
                }),
            )
        })?
        .map_err(|e| StepError::Assertion(format!("vertex-pair query_cad_measure failed: {e}")))?;
    if let Some(d) = rep.delta_wcs {
        world.record_observation(
            "cad_measure.vertex_delta_wcs",
            format!("({:.3}, {:.3}, {:.3})", d[0], d[1], d[2]),
        );
    }
    world.p54.last_cad_measure = Some(rep);
    Ok(())
}

fn resolve_height_spec_wcs(spec: &HeightSpec, setup: &SetupInspectionReport) -> f64 {
    let base = match spec.reference {
        HeightReference::WcsOrigin => 0.0,
        HeightReference::StockTop => setup.stock_aabb_max_wcs[2],
        HeightReference::StockBottom => setup.stock_aabb_min_wcs[2],
        HeightReference::ModelTop | HeightReference::OperationTop => setup.model_aabb_max_wcs[2],
        HeightReference::ModelBottom | HeightReference::FromSelection => {
            setup.model_aabb_min_wcs[2]
        }
        HeightReference::SetupClearance => setup.clearance_z_wcs,
        HeightReference::SetupRetract => setup.retract_z_wcs,
    };
    base + spec.offset.value_mm
}

fn apply_measured_pocket_floor_helper(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cursor.active_op_idx.unwrap_or(0);

    let cad_insp = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
        .map_err(|e| StepError::Assertion(format!("query_cad_inspection failed: {e}")))?;
    let topo = cad_insp.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion("pocket block inspection missing faces_topology".to_string())
    })?;
    let z_lo = cad_insp.aabb_min_mm[2] + 0.5;
    let z_hi = cad_insp.aabb_max_mm[2] - 0.5;
    let pocket_floor_face_id = topo
        .iter()
        .find(|f| {
            f.surface_kind == "plane"
                && f.normal_or_axis[2] > 0.99
                && f.aabb_max_mm[2] > z_lo
                && f.aabb_max_mm[2] < z_hi
        })
        .map(|f| f.face_id)
        .ok_or_else(|| StepError::Execution("missing pocket floor planar face".to_string()))?;

    let meas = world
        .query_with_driver(|drv, env| {
            drv.query_cad_measure(
                env,
                Some(setup_idx),
                CadMeasureTargetSpec::PlanarFace {
                    face_id: pocket_floor_face_id,
                },
                None,
            )
        })?
        .map_err(|e| StepError::Assertion(format!("measure pocket floor face failed: {e}")))?;
    let measured_z_wcs = meas.suggested_bottom_z_wcs.unwrap_or(meas.anchor_a_wcs[2]);

    let setup_insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;

    let prev_z_wcs = {
        let proj = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let op = proj
            .setups
            .get_mut(setup_idx)
            .and_then(|s| s.operations.get_mut(op_idx))
            .ok_or_else(|| StepError::MissingState("active operation".to_string()))?;
        let cur = resolve_height_spec_wcs(&op.heights.bottom, &setup_insp);
        if (cur - measured_z_wcs).abs() < 0.5 {
            // Ensure a clearly distinct prior bottom height so apply + Undo are visibly falsifiable.
            let distinct_z = measured_z_wcs - 4.0;
            op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, distinct_z);
            distinct_z
        } else {
            cur
        }
    };

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world.cad_doc.as_ref();
    let res = world.driver.apply_measured_operation_bottom_height(
        &mut project,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        SetOperationBottomHeightRequest {
            setup_idx,
            op_idx,
            z_wcs: measured_z_wcs,
        },
    );
    world.project = Some(project);
    world.mark_driver_exercised();
    let outcome = res?.map_err(|e| {
        StepError::Assertion(format!(
            "apply_measured_operation_bottom_height failed: {e}"
        ))
    })?;
    world.record_observation("op_bottom_z.previous_wcs_mm", format!("{prev_z_wcs:.4}"));
    world.record_observation(
        "op_bottom_z.measured_wcs_mm",
        format!("{measured_z_wcs:.4}"),
    );
    world.record_observation("op_bottom_z.command_outcome", format!("{outcome:?}"));
    world.p54.previous_op_bottom_height_mm = Some(prev_z_wcs);
    world.p54.measured_target_z_wcs_mm = Some(measured_z_wcs);
    Ok(())
}

fn when_apply_measured_pocket_floor_bottom_height(world: &mut BddWorld) -> Result<(), StepError> {
    apply_measured_pocket_floor_helper(world)
}

fn given_measured_pocket_floor_applied(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    apply_measured_pocket_floor_helper(world)
}

fn when_submit_invalid_cad_measure_query(
    world: &mut BddWorld,
    fault: P54CadMeasureFault,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let target = match fault {
        P54CadMeasureFault::UnknownFaceId => CadMeasureTargetSpec::Face { face_id: 99_999 },
        P54CadMeasureFault::UnknownEdgeId => CadMeasureTargetSpec::Edge { edge_id: 99_999 },
    };
    let outcome = world
        .query_with_driver(|drv, env| drv.query_cad_measure(env, Some(setup_idx), target, None))?;
    match outcome {
        Ok(rep) => {
            world.p54.last_cad_measure = Some(rep);
            world.p54.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("cad_measure.rejected_error_code", qerr.error_code());
            world.p54.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

fn then_model_size_axis_between(
    world: &mut BddWorld,
    args: &StepArgs,
    axis: usize,
    label: &str,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let val = world
        .p54
        .last_cad_inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_cad_inspection".to_string()))?
        .size_mm[axis];
    assert_quant_between(world, label, val, low, high, "mm")
}

fn then_model_size_x_between(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    then_model_size_axis_between(world, args, 0, "cad.size_x_mm")
}

fn then_model_size_y_between(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    then_model_size_axis_between(world, args, 1, "cad.size_y_mm")
}

fn then_model_size_z_between(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    then_model_size_axis_between(world, args, 2, "cad.size_z_mm")
}

fn then_model_planar_face_count_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let actual = world
        .p54
        .last_cad_inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_cad_inspection".to_string()))?
        .planar_face_count;
    assert_quant_metric(
        world,
        "cad.planar_face_count",
        actual as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

pub(super) fn then_every_surface_face_outward_normal(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (all_ok, face_count, bad_faces) = {
        let rep = world
            .p54
            .last_cad_inspection
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p54.last_cad_inspection".to_string()))?;
        let topo = rep.faces_topology.as_ref().ok_or_else(|| {
            StepError::Assertion("surface topology inspection missing faces_topology".to_string())
        })?;
        let bad: Vec<u32> = topo
            .iter()
            .filter(|f| !f.outward_normal_ok)
            .map(|f| f.face_id)
            .collect();
        (rep.all_face_normals_outward, topo.len(), bad)
    };
    world.record_observation("cad.outward_normals_faces", face_count.to_string());
    if !all_ok || face_count == 0 || !bad_faces.is_empty() {
        return Err(StepError::Assertion(format!(
            "surface topology outward normal check failed (all_ok={all_ok}, faces={face_count}, bad={bad_faces:?})"
        )));
    }
    Ok(())
}

fn then_top_planar_deck_inner_hole_loop_count_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let loops = {
        let rep = world
            .p54
            .last_cad_inspection
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p54.last_cad_inspection".to_string()))?;
        let topo = rep.faces_topology.as_ref().ok_or_else(|| {
            StepError::Assertion("surface topology inspection missing faces_topology".to_string())
        })?;
        topo.iter()
            .filter(|f| f.surface_kind == "plane" && f.normal_or_axis[2] > 0.99)
            .max_by(|a, b| a.aabb_max_mm[2].total_cmp(&b.aabb_max_mm[2]))
            .map(|f| f.inner_loop_count)
            .ok_or_else(|| {
                StepError::Assertion("missing top planar deck face in topology report".to_string())
            })?
    };
    assert_quant_metric(
        world,
        "cad.top_deck_inner_hole_loops",
        loops as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

pub(super) fn then_curved_periodic_sleeve_closed_boundary(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (periodic_count, all_closed) = {
        let rep = world
            .p54
            .last_cad_inspection
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p54.last_cad_inspection".to_string()))?;
        let topo = rep.faces_topology.as_ref().ok_or_else(|| {
            StepError::Assertion("surface topology inspection missing faces_topology".to_string())
        })?;
        let periodic: Vec<_> = topo.iter().filter(|f| f.is_periodic_surface).collect();
        (
            periodic.len(),
            !periodic.is_empty() && periodic.iter().all(|f| f.periodic_seam_closed),
        )
    };
    world.record_observation("cad.periodic_surfaces", periodic_count.to_string());
    if !all_closed {
        return Err(StepError::Assertion(format!(
            "expected >= 1 closed periodic curved surface boundary, found count={periodic_count}, all_closed={all_closed}"
        )));
    }
    Ok(())
}

fn then_single_entity_measurement_exact(
    world: &mut BddWorld,
    entity_kind: P54CadMeasureEntityKind,
) -> Result<(), StepError> {
    let rep = world
        .p54
        .last_cad_measure
        .clone()
        .ok_or_else(|| StepError::MissingState("p54.last_cad_measure".to_string()))?;
    world.record_observation("cad_measure.verified_summary", &rep.summary_mm);
    let MeasurementResult::SingleEntity { target, .. } = &rep.result else {
        return Err(StepError::Assertion(format!(
            "expected SingleEntity measurement result, got {:?}",
            rep.result
        )));
    };
    match (entity_kind, target) {
        (
            P54CadMeasureEntityKind::PlanarFace,
            MeasureSnapTarget::BRepPlanarFace {
                point_wcs,
                normal_wcs,
                area_mm2,
                ..
            },
        ) => {
            if !point_wcs.is_finite() || normal_wcs.length() < 0.99 || *area_mm2 <= 0.0 {
                return Err(StepError::Assertion(format!(
                    "invalid planar-face WCS measurement: point={point_wcs:?}, normal={normal_wcs:?}, area={area_mm2}"
                )));
            }
            Ok(())
        }
        (
            P54CadMeasureEntityKind::LinearEdge,
            MeasureSnapTarget::BRepEdge {
                length_mm,
                arc_radius_mm: None,
                ..
            },
        ) => {
            if !length_mm.is_finite() || *length_mm <= 0.0 {
                return Err(StepError::Assertion(format!(
                    "invalid linear-edge measurement length: {length_mm}"
                )));
            }
            Ok(())
        }
        (
            P54CadMeasureEntityKind::CircularEdge,
            MeasureSnapTarget::BRepEdge {
                arc_radius_mm: Some(r),
                ..
            },
        ) => {
            if !r.is_finite() || (*r - 5.0).abs() > 0.05 {
                return Err(StepError::Assertion(format!(
                    "circular-edge radius {r:.4} mm does not match expected 5.0 mm"
                )));
            }
            Ok(())
        }
        (P54CadMeasureEntityKind::ModelVertex, MeasureSnapTarget::BRepVertex { pos_wcs }) => {
            if !pos_wcs.is_finite() {
                return Err(StepError::Assertion(format!(
                    "invalid model-vertex WCS position: {pos_wcs:?}"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "single-entity measurement kind mismatch: expected {entity_kind:?}, got {other:?}"
        ))),
    }
}

fn then_measured_vertex_delta_axis_between(
    world: &mut BddWorld,
    args: &StepArgs,
    axis: usize,
    label: &str,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let delta = world
        .p54
        .last_cad_measure
        .as_ref()
        .and_then(|r| r.delta_wcs)
        .ok_or_else(|| StepError::Assertion("vertex-pair measurement missing delta_wcs".into()))?
        [axis]
        .abs();
    assert_quant_between(world, label, delta, low, high, "mm")
}

fn then_measured_vertex_delta_x_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    then_measured_vertex_delta_axis_between(world, args, 0, "cad_measure.vertex_dx_mm")
}

fn then_measured_vertex_delta_z_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    then_measured_vertex_delta_axis_between(world, args, 2, "cad_measure.vertex_dz_mm")
}

fn resolve_active_op_bottom_z_wcs(world: &mut BddWorld) -> Result<f64, StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cursor.active_op_idx.unwrap_or(0);
    let setup_insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let spec = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.heights.bottom.clone())
        .ok_or_else(|| StepError::MissingState("active operation bottom height".to_string()))?;
    Ok(resolve_height_spec_wcs(&spec, &setup_insp))
}

fn then_active_op_bottom_height_matches_measured(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tol = args.var_num("tol")?;
    let expected = world
        .p54
        .measured_target_z_wcs_mm
        .ok_or_else(|| StepError::MissingState("p54.measured_target_z_wcs_mm".to_string()))?;
    let actual = resolve_active_op_bottom_z_wcs(world)?;
    assert_quant_between(
        world,
        "op.bottom_height_wcs_mm",
        actual,
        expected - tol,
        expected + tol,
        "mm",
    )
}

fn then_active_op_bottom_height_matches_previous(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tol = args.var_num("tol")?;
    let expected = world
        .p54
        .previous_op_bottom_height_mm
        .ok_or_else(|| StepError::MissingState("p54.previous_op_bottom_height_mm".to_string()))?;
    let actual = resolve_active_op_bottom_z_wcs(world)?;
    assert_quant_between(
        world,
        "op.restored_bottom_height_wcs_mm",
        actual,
        expected - tol,
        expected + tol,
        "mm",
    )
}

pub(super) fn then_cad_measure_query_rejected(
    world: &mut BddWorld,
    fault: P54CadMeasureFault,
) -> Result<(), StepError> {
    let expected = fault.expected_error_code();
    let (actual, detail) = {
        let err = world.p54.last_query_error.as_ref().ok_or_else(|| {
            StepError::Assertion(format!(
                "expected CAD measurement rejection `{expected}`, but query succeeded"
            ))
        })?;
        (err.error_code(), err.to_string())
    };
    world.record_observation("cad_measure.error_code", actual);
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected CAD measurement error code `{expected}`, got `{actual}` ({detail})"
        )));
    }
    Ok(())
}
