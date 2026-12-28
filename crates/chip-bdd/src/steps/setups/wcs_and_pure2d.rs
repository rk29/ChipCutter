//! BDD steps for `behavior/setups/wcs_alignment_and_pure2d_stock.feature`.

use chip_cad::{CadDocument, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, Setup, StockConfig, WcsAxisRef,
    WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec2, DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use super::state::TILTED_WCS_BOUND_TOL_MM;
use crate::{
    builders::geometry::build_tilted_stepped_plate_step,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── behavior/setups/wcs_alignment_and_pure2d_stock.feature ───────────────────────────────
    reg.given(
        "a tilted 3D STEP model with generated part dimensions and a relative box stock with generated allowances",
        given_tilted_step_and_relative_stock,
    );
    reg.when(
        "I align the setup WCS to the primary planar face and longest edge at stock top center",
        when_align_wcs_to_tilted_face_and_edge,
    );
    reg.then(
        "the resolved work coordinate system is orthonormal and right-handed",
        then_verify_tilted_wcs_orthonormal,
    );
    reg.then(
        "the resolved setup recovers the exact part dimensions and stock allowances",
        then_verify_tilted_wcs_bounds_and_allowances,
    );

    reg.given(
        "a resolved pure-2D fixed-box setup with a circle at generated coordinates",
        given_resolved_pure2d_circle_sketch,
    );
    reg.when(
        "I move the circle to new generated sketch coordinates and re-resolve the pure-2D setup",
        when_move_pure2d_circle_and_reresolve,
    );
    reg.then(
        "the raw stock bounds and work coordinate system origin remain completely stationary",
        then_verify_pure2d_stock_bounds_stationary,
    );
    reg.then(
        "the sketch coordinates map one-to-one into the work coordinate system before and after the edit",
        then_verify_pure2d_sketch_mapping_one_to_one,
    );
}

// ── Tilted CAD WCS Alignment & Pure-2D Fixed-Box Stock Stability ─────────────────────────────────

fn given_tilted_step_and_relative_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("tilted_lx_mm", 75.0, 110.0, 5.0);
    let ly = world.rng.f64_step("tilted_ly_mm", 50.0, 70.0, 5.0);
    let lz = world.rng.f64_step("tilted_lz_mm", 14.0, 24.0, 2.0);
    let tilt_x_deg = world.rng.f64_step("tilt_x_deg", 15.0, 45.0, 5.0);
    let tilt_z_deg = world.rng.f64_step("tilt_z_deg", 10.0, 40.0, 5.0);
    let side_xy = world.rng.f64_step("stock_side_xy_mm", 1.0, 4.0, 0.5);
    let top_z = world.rng.f64_step("stock_top_z_mm", 0.5, 2.5, 0.5);
    let bottom_z = world.rng.f64_step("stock_bottom_z_mm", 0.0, 2.0, 0.5);

    let step = build_tilted_stepped_plate_step([lx, ly, lz], tilt_x_deg, tilt_z_deg)?;
    let doc = crate::steps::common::load_step_doc("tilted_part.step", step.as_bytes())?;

    let mut setup = Setup::new("setup_tilted", "Tilted Alignment", WorkOffsetSlot::G54);
    setup.stock = crate::steps::common::relative_box_stock_z(side_xy, top_z, bottom_z, lz);

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("tilted_part.step", step.into_bytes());
    world.setups_state.tilted_expected_dims_mm = [lx, ly, lz];
    world.setups_state.tilted_allowances_mm = [side_xy, top_z, bottom_z];
    world.setups_state.tilted_setup = Some(setup);
    Ok(())
}

fn when_align_wcs_to_tilted_face_and_edge(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing tilted CAD doc".to_string()))?;
    let mut setup = world
        .setups_state
        .tilted_setup
        .clone()
        .ok_or_else(|| StepError::Execution("missing tilted setup".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let bottom_face = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
        .max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
        .ok_or_else(|| StepError::Execution("no planar face found".to_string()))?;
    let outer_loop_id = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom face missing outer loop".to_string()))?;
    let outer_loop = doc
        .brep_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("outer loop missing".to_string()))?;
    let longest_edge = outer_loop
        .edges
        .iter()
        .filter_map(|u| doc.edge(u.edge_id))
        .max_by(|a, b| a.length_mm.total_cmp(&b.length_mm))
        .ok_or_else(|| StepError::Execution("bottom face missing edges".to_string()))?;

    let face_binding = doc
        .bind_face(bottom_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind bottom face".to_string()))?;
    let edge_binding = doc
        .bind_edge(longest_edge.id)
        .ok_or_else(|| StepError::Execution("failed to bind longest edge".to_string()))?;

    setup.wcs.orientation = WcsOrientationMode::SelectZAndX {
        z_ref: WcsAxisRef::FaceAxis(face_binding),
        flip_z: true,
        x_ref: Some(WcsAxisRef::EdgeDirection(edge_binding)),
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut proj = ProjectDocument::new("Tilted Alignment Project");
    if let Some((name, bytes)) = model_ref {
        proj.models.push(ModelEntry::new(
            "tilted_part",
            name,
            compute_sha256_hex(bytes),
        ));
    }
    proj.setups = vec![setup.clone()];

    world.install_project(proj);
    let resolved = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("tilted setup inspect failed: {e}")))?;
    world.setups_state.tilted_setup = Some(setup);
    world.setups_state.tilted_resolved = Some(resolved);
    Ok(())
}

fn then_verify_tilted_wcs_orthonormal(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let frame = chip_math::RigidFrame3 {
        origin_mm: DVec3::from_array(insp.wcs_origin_world_mm),
        x_axis: DVec3::from_array(insp.wcs_x_axis),
        y_axis: DVec3::from_array(insp.wcs_y_axis),
        z_axis: DVec3::from_array(insp.wcs_z_axis),
    };
    if !frame.is_orthonormal_right_handed(1e-6) {
        return Err(StepError::Assertion(
            "resolved WCS frame is not orthonormal right-handed".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_tilted_wcs_bounds_and_allowances(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let [lx, ly, lz] = world.setups_state.tilted_expected_dims_mm;
    let [_, top_z, bottom_z] = world.setups_state.tilted_allowances_mm;
    let tol = TILTED_WCS_BOUND_TOL_MM;
    let m_sz = insp.model_size_mm;
    let xy_ok = ((m_sz[0] - lx).abs() < tol && (m_sz[1] - ly).abs() < tol)
        || ((m_sz[0] - ly).abs() < tol && (m_sz[1] - lx).abs() < tol);
    if !xy_ok || (m_sz[2] - lz).abs() > tol {
        return Err(StepError::Assertion(format!(
            "WCS-aligned part bounds ({:.3}, {:.3}, {:.3}) mm differ from generated ({lx:.3}, {ly:.3}, {lz:.3}) mm",
            m_sz[0], m_sz[1], m_sz[2]
        )));
    }
    if insp.stock_aabb_max_wcs[2].abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "stock top Z must be 0.0 mm at Stock Top Center, got {:.6}",
            insp.stock_aabb_max_wcs[2]
        )));
    }
    if (insp.model_aabb_max_wcs[2] + top_z).abs() > tol {
        return Err(StepError::Assertion(format!(
            "model top Z must equal -{top_z:.3} mm, got {:.3}",
            insp.model_aabb_max_wcs[2]
        )));
    }
    let expected_stock_bot = -(lz + top_z + bottom_z);
    if (insp.stock_aabb_min_wcs[2] - expected_stock_bot).abs() > tol {
        return Err(StepError::Assertion(format!(
            "stock bottom Z must equal {expected_stock_bot:.3} mm, got {:.3}",
            insp.stock_aabb_min_wcs[2]
        )));
    }
    let scx = 0.5 * (insp.stock_aabb_min_wcs[0] + insp.stock_aabb_max_wcs[0]);
    let scy = 0.5 * (insp.stock_aabb_min_wcs[1] + insp.stock_aabb_max_wcs[1]);
    if scx.abs() > 1e-4 || scy.abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "stock XY center must be (0, 0), got ({scx:.6}, {scy:.6})"
        )));
    }
    Ok(())
}

fn given_resolved_pure2d_circle_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    given_pure2d_fixed_box_and_sketch(world)?;
    when_resolve_pure2d_before_edit(world)
}

fn when_move_pure2d_circle_and_reresolve(world: &mut BddWorld) -> Result<(), StepError> {
    when_move_pure2d_sketch_circle(world)?;
    when_resolve_pure2d_after_edit(world)
}

fn given_pure2d_fixed_box_and_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let w = world.rng.f64_step("p2d_stock_w_mm", 20.0, 60.0, 5.0);
    let d = world.rng.f64_step("p2d_stock_d_mm", 80.0, 160.0, 10.0);
    let h = world.rng.f64_step("p2d_stock_h_mm", 10.0, 30.0, 2.0);
    let dy_align = world.rng.f64_step("p2d_align_dy_mm", 2.0, 10.0, 1.0);
    let x1 = world
        .rng
        .f64_step("p2d_hole1_x_mm", -0.25 * w, 0.25 * w, 0.5);
    let y1 = world
        .rng
        .f64_step("p2d_hole1_y_mm", -(d - 10.0), -20.0, 5.0);
    let dia = world.rng.f64_step("p2d_hole_dia_mm", 4.0, 8.0, 1.0);

    let mut setup = Setup::new("setup_1", "Pure-2D Bar Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Max,
            z: AxisAnchor::Max,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(w),
        depth_y: ParamLength::from_mm(d),
        height_z: ParamLength::from_mm(h),
        xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
            dx: ParamLength::from_mm(0.0),
            dy: ParamLength::from_mm(dy_align),
        },
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut sk = SketchLayer::new("sketch_1", "Through Holes", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "hole_1".to_string(),
        name: "Mounting Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(x1),
            ParamLength::from_mm(y1),
            ParamLength::from_mm(dia),
        ),
    });
    sk.rebuild_regions(None);

    world.setups_state.pure2d_stock_dims_mm = [w, d, h];
    world.setups_state.pure2d_initial_xy = DVec2::new(x1, y1);
    world.setups_state.pure2d_setup = Some(setup);
    world.setups_state.pure2d_sketch = Some(sk);
    Ok(())
}

fn when_resolve_pure2d_before_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let x1 = world.setups_state.pure2d_initial_xy.x;
    let y1 = world.setups_state.pure2d_initial_xy.y;
    let setup = world
        .setups_state
        .pure2d_setup
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d setup".to_string()))?;
    let sk = world
        .setups_state
        .pure2d_sketch
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d sketch".to_string()))?;

    let doc = CadDocument::empty();
    let mut proj1 = ProjectDocument::new("Pure-2D Bar Project");
    proj1.setups = vec![setup];
    proj1.sketches = vec![sk.clone()];
    world.install_project(proj1.clone());
    world.cad_doc = Some(doc.clone());
    let rs1 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("pure2d setup inspect 1 failed: {e}")))?;
    let readout1 = chip_project::ProjectSession::new(proj1)
        .extract_setup_sketch_regions(
            0,
            &sk.id,
            &chip_project::QueryContext::empty().with_primary_cad(&doc),
        )
        .map_err(|e| StepError::Execution(format!("extract pure2d sketch frame 1: {e}")))?;
    let hole1_wcs = readout1.setup_wcs_frame.world_to_local_point(
        readout1
            .sketch_world_frame
            .local_to_world_point(DVec3::new(x1, y1, 0.0)),
    );

    world.setups_state.pure2d_first_resolved = Some(rs1);
    world.setups_state.pure2d_first_hole_wcs = Some(hole1_wcs);
    Ok(())
}

fn when_move_pure2d_sketch_circle(world: &mut BddWorld) -> Result<(), StepError> {
    let [w, d, _] = world.setups_state.pure2d_stock_dims_mm;
    let x2 = world.rng.f64_step("p2d_hole2_x_mm", 1.5, 0.35 * w, 0.5);
    let y2 = world.rng.f64_step("p2d_hole2_y_mm", -(0.7 * d), -12.0, 2.0);

    let sk = world
        .setups_state
        .pure2d_sketch
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing pure2d sketch".to_string()))?;
    let ent = sk
        .entities
        .first_mut()
        .ok_or_else(|| StepError::Execution("missing sketch circle entity".to_string()))?;
    ent.entity = SketchEntity::new_circle(
        ParamLength::from_mm(x2),
        ParamLength::from_mm(y2),
        ParamLength::from_mm(5.0),
    );
    sk.rebuild_regions(None);
    world.setups_state.pure2d_moved_xy = DVec2::new(x2, y2);
    Ok(())
}

fn when_resolve_pure2d_after_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let moved = world.setups_state.pure2d_moved_xy;
    let setup = world
        .setups_state
        .pure2d_setup
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d setup".to_string()))?;
    let sk = world
        .setups_state
        .pure2d_sketch
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d sketch".to_string()))?;

    let doc = CadDocument::empty();
    let mut proj2 = ProjectDocument::new("Pure-2D Bar Project");
    proj2.setups = vec![setup];
    proj2.sketches = vec![sk.clone()];
    world.install_project(proj2.clone());
    world.cad_doc = Some(doc.clone());
    let rs2 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("pure2d setup inspect 2 failed: {e}")))?;
    let readout2 = chip_project::ProjectSession::new(proj2)
        .extract_setup_sketch_regions(
            0,
            &sk.id,
            &chip_project::QueryContext::empty().with_primary_cad(&doc),
        )
        .map_err(|e| StepError::Execution(format!("extract pure2d sketch frame 2: {e}")))?;
    let hole2_wcs = readout2.setup_wcs_frame.world_to_local_point(
        readout2
            .sketch_world_frame
            .local_to_world_point(DVec3::new(moved.x, moved.y, 0.0)),
    );

    world.setups_state.pure2d_second_resolved = Some(rs2);
    world.setups_state.pure2d_second_hole_wcs = Some(hole2_wcs);
    Ok(())
}

fn then_verify_pure2d_stock_bounds_stationary(world: &mut BddWorld) -> Result<(), StepError> {
    let [w, d, h] = world.setups_state.pure2d_stock_dims_mm;
    let rs1 = world
        .setups_state
        .pure2d_first_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rs1".to_string()))?
        .clone();
    let insp2 = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("pure-2d query_setup_inspection failed: {e}")))?;

    let expected_aabb = Aabb3::new(DVec3::new(-0.5 * w, -d, -h), DVec3::new(0.5 * w, 0.0, 0.0));
    let aabb1 = Aabb3::new(
        DVec3::from_array(rs1.stock_aabb_min_wcs),
        DVec3::from_array(rs1.stock_aabb_max_wcs),
    );
    let aabb2 = Aabb3::new(
        DVec3::from_array(insp2.stock_aabb_min_wcs),
        DVec3::from_array(insp2.stock_aabb_max_wcs),
    );
    let origin1 = DVec3::from_array(rs1.wcs_origin_world_mm);
    let origin2 = DVec3::from_array(insp2.wcs_origin_world_mm);
    if aabb1.min.distance(expected_aabb.min) > 1e-6 || aabb1.max.distance(expected_aabb.max) > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "initial Pure-2D stock AABB {aabb1:?} does not match expected {expected_aabb:?}"
        )));
    }
    if origin1.distance(origin2) > 1e-6
        || aabb1.min.distance(aabb2.min) > 1e-6
        || aabb1.max.distance(aabb2.max) > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "Pure-2D fixed-box stock or WCS origin shifted after sketch edit: origin1={origin1:?}, origin2={origin2:?}, aabb1={aabb1:?}, aabb2={aabb2:?}",
        )));
    }
    Ok(())
}

fn then_verify_pure2d_sketch_mapping_one_to_one(world: &mut BddWorld) -> Result<(), StepError> {
    let hole1_expected = world.setups_state.pure2d_initial_xy;
    let hole1_wcs = world
        .setups_state
        .pure2d_first_hole_wcs
        .ok_or_else(|| StepError::Execution("missing hole1_wcs".to_string()))?;
    let hole2_expected = world.setups_state.pure2d_moved_xy;
    let hole2_wcs = world
        .setups_state
        .pure2d_second_hole_wcs
        .ok_or_else(|| StepError::Execution("missing hole2_wcs".to_string()))?;

    if (hole1_wcs.x - hole1_expected.x).abs() > 1e-6
        || (hole1_wcs.y - hole1_expected.y).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "initial sketch point {hole1_expected:?} did not map 1:1 to WCS; got {hole1_wcs:?}"
        )));
    }
    if (hole2_wcs.x - hole2_expected.x).abs() > 1e-6
        || (hole2_wcs.y - hole2_expected.y).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "moved sketch point {hole2_expected:?} did not map 1:1 to WCS; got {hole2_wcs:?}"
        )));
    }
    Ok(())
}
