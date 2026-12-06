//! BDD steps for `behavior/setups/wcs_alignment_and_pure2d_stock.feature` (S13–S14).

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, ResolvedSetup, Setup, StockConfig,
    WcsAxisRef, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot, resolve_sketch_world_frame,
};
use chip_math::{Aabb3, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{
    Face, Point3, Rad, Shell, Solid, Vector3, Wire,
    builder::{self, SweepAngle},
};

use super::state::TILTED_WCS_BOUND_TOL_MM;
use crate::{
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
        "I align the setup work coordinate system to the model's primary planar face and longest linear edge with origin at stock top center",
        when_align_wcs_to_tilted_face_and_edge,
    );
    reg.then(
        "the resolved work coordinate system is orthonormal and right-handed and recovers the exact part dimensions and stock allowances",
        then_verify_tilted_wcs_alignment,
    );

    reg.given(
        "a pure-2D project with a fixed-box raw stock and a sketch containing a circle at generated coordinates",
        given_pure2d_fixed_box_and_sketch,
    );
    reg.when(
        "I move the circle to new generated sketch coordinates and re-resolve the setup",
        when_move_pure2d_sketch_circle_and_resolve,
    );
    reg.then(
        "the raw stock bounds and work coordinate system origin remain completely stationary while the sketch coordinates map one-to-one into the work coordinate system",
        then_verify_pure2d_stock_stationary,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S13 & S14: Tilted CAD WCS Alignment & Pure-2D Fixed-Box Stock Stability
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn build_tilted_stepped_plate_step(
    size_xyz: [f64; 3],
    tilt_x_deg: f64,
    tilt_z_deg: f64,
) -> Result<String, StepError> {
    let [lx, ly, lz] = size_xyz;
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(lx, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(lx, ly, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, ly, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();

    // Add a top counterbore cavity so the uncut bottom face is strictly the largest planar face
    // (`area = lx * ly > top_face_area`) with outward normal unambiguously pointing `-Z_part`.
    let cx = 0.5 * lx;
    let cy = 0.5 * ly;
    let r_cb = 8.0_f64.min(0.2 * ly);
    let cb_depth = (0.3 * lz).clamp(2.0, lz - 2.0);
    let z_floor = lz - cb_depth;

    let bottom_face: Face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("tilted bottom face: {e}")))?;
    let base_solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, lz));
    let mut base_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = base_faces
        .pop()
        .ok_or_else(|| StepError::Execution("missing top face".to_string()))?;

    let cb_seed = builder::vertex(Point3::new(cx + r_cb, cy, z_floor));
    let cb_floor_wire: Wire = builder::revolve(
        &cb_seed,
        Point3::new(cx, cy, z_floor),
        Vector3::unit_z(),
        SweepAngle::Closed,
        2,
    );
    let cb_floor_cap = builder::try_attach_plane(vec![cb_floor_wire])
        .map_err(|e| StepError::Execution(format!("cb floor plane: {e}")))?;
    let cb_plug = builder::extrude(&cb_floor_cap, Vector3::new(0.0, 0.0, cb_depth));
    let mut cb_faces: Vec<Face> = cb_plug
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing cb shell".to_string()))?
        .into_iter()
        .collect();
    let cb_top_cap = cb_faces
        .pop()
        .ok_or_else(|| StepError::Execution("missing cb top cap".to_string()))?;
    let cb_mouth_wire = cb_top_cap
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing cb mouth wire".to_string()))?;

    let mut top_wires = old_top.into_boundaries();
    top_wires.push(cb_mouth_wire.inverse());
    let new_top = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("tilted top face with pocket: {e}")))?;

    let mut all_faces = base_faces;
    all_faces.push(new_top);
    for f in cb_faces {
        all_faces.push(f.inverse());
    }
    let shell: Shell = all_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("tilted solid non-manifold: {e}")))?;
    let solid = builder::rotated(
        &solid,
        Point3::new(0.0, 0.0, 0.0),
        Vector3::unit_x(),
        Rad(tilt_x_deg.to_radians()),
    );
    let solid = builder::rotated(
        &solid,
        Point3::new(0.0, 0.0, 0.0),
        Vector3::unit_z(),
        Rad(tilt_z_deg.to_radians()),
    );

    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: "tilted_part.step".to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

/// Verifies a WCS aligned to a tilted STEP model is orthonormal, right-handed, and recovers
/// exact part bounds and stock allowances at `StockBoxPoint::TOP_CENTER`.
pub fn verify_tilted_wcs_alignment(
    resolved: &ResolvedSetup,
    expected_dims_mm: [f64; 3],
    allowances_mm: [f64; 3], // [side_xy, top_z, bottom_z]
    tol_mm: f64,
) -> Result<(), StepError> {
    if !resolved.frame.is_orthonormal_right_handed(1e-12) {
        return Err(StepError::Assertion(
            "resolved WCS frame is not orthonormal right-handed".to_string(),
        ));
    }
    let m_size = resolved.model_aabb_wcs.size();
    let [lx, ly, lz] = expected_dims_mm;
    let xy_ok = ((m_size.x - lx).abs() < tol_mm && (m_size.y - ly).abs() < tol_mm)
        || ((m_size.x - ly).abs() < tol_mm && (m_size.y - lx).abs() < tol_mm);
    if !xy_ok || (m_size.z - lz).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "WCS-aligned part bounds ({:.3}, {:.3}, {:.3}) mm differ from generated ({lx:.3}, {ly:.3}, {lz:.3}) mm",
            m_size.x, m_size.y, m_size.z
        )));
    }
    let [_, top_z, bottom_z] = allowances_mm;
    let s_aabb = resolved.stock.aabb_wcs();
    if s_aabb.max.z.abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "stock top Z must be 0.0 mm at Stock Top Center, got {:.6}",
            s_aabb.max.z
        )));
    }
    if (resolved.model_aabb_wcs.max.z + top_z).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "model top Z must equal -{top_z:.3} mm, got {:.3}",
            resolved.model_aabb_wcs.max.z
        )));
    }
    let expected_stock_bot = -(lz + top_z + bottom_z);
    if (s_aabb.min.z - expected_stock_bot).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "stock bottom Z must equal {expected_stock_bot:.3} mm, got {:.3}",
            s_aabb.min.z
        )));
    }
    if s_aabb.center().x.abs() > 1e-6 || s_aabb.center().y.abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "stock XY center must be (0, 0), got ({:.6}, {:.6})",
            s_aabb.center().x,
            s_aabb.center().y
        )));
    }
    Ok(())
}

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
    let doc = MonstertruckKernel
        .load_step_bytes(
            "tilted_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load tilted STEP failed: {e}")))?;

    let mut setup = Setup::new("setup_tilted", "Tilted Alignment", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_xy),
        side_neg_x: ParamLength::from_mm(side_xy),
        side_pos_y: ParamLength::from_mm(side_xy),
        side_neg_y: ParamLength::from_mm(side_xy),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_z),
        bottom_offset_z: ParamLength::from_mm(bottom_z),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("tilted_part.step", step.into_bytes());
    world.gui_domain_mig.tilted_expected_dims_mm = [lx, ly, lz];
    world.gui_domain_mig.tilted_allowances_mm = [side_xy, top_z, bottom_z];
    world.gui_domain_mig.tilted_setup = Some(setup);
    Ok(())
}

fn when_align_wcs_to_tilted_face_and_edge(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing tilted CAD doc".to_string()))?;
    let mut setup = world
        .gui_domain_mig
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

    let resolved = world.driver.resolve_setup(&proj, 0, doc, model_ref)?;
    world.mark_driver_exercised();
    world.gui_domain_mig.tilted_setup = Some(setup);
    world.gui_domain_mig.tilted_resolved = Some(resolved);
    Ok(())
}

fn then_verify_tilted_wcs_alignment(world: &mut BddWorld) -> Result<(), StepError> {
    let resolved = world
        .gui_domain_mig
        .tilted_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing resolved tilted setup".to_string()))?;
    verify_tilted_wcs_alignment(
        resolved,
        world.gui_domain_mig.tilted_expected_dims_mm,
        world.gui_domain_mig.tilted_allowances_mm,
        TILTED_WCS_BOUND_TOL_MM,
    )
}

/// Verifies pure-2D fixed-box stock and WCS origin stay stationary across sketch edits while
/// mapping sketch coordinates one-to-one into WCS.
pub fn verify_pure2d_stock_stationary(
    stock_dims: [f64; 3],
    rs1: &ResolvedSetup,
    hole1_expected: DVec2,
    hole1_wcs: DVec3,
    rs2: &ResolvedSetup,
    hole2_expected: DVec2,
    hole2_wcs: DVec3,
) -> Result<(), StepError> {
    let [w, d, h] = stock_dims;
    let expected_aabb = Aabb3::new(DVec3::new(-0.5 * w, -d, -h), DVec3::new(0.5 * w, 0.0, 0.0));
    let aabb1 = rs1.stock.aabb_wcs();
    if aabb1.min.distance(expected_aabb.min) > 1e-6 || aabb1.max.distance(expected_aabb.max) > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "initial Pure-2D stock AABB {aabb1:?} does not match expected {expected_aabb:?}"
        )));
    }
    if (hole1_wcs.x - hole1_expected.x).abs() > 1e-6
        || (hole1_wcs.y - hole1_expected.y).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "initial sketch point {hole1_expected:?} did not map 1:1 to WCS; got {hole1_wcs:?}"
        )));
    }
    if rs1.frame.origin_mm != rs2.frame.origin_mm || rs1.stock.aabb_wcs() != rs2.stock.aabb_wcs() {
        return Err(StepError::Assertion(format!(
            "Pure-2D fixed-box stock or WCS origin shifted after sketch edit: origin1={:?}, origin2={:?}, aabb1={:?}, aabb2={:?}",
            rs1.frame.origin_mm,
            rs2.frame.origin_mm,
            rs1.stock.aabb_wcs(),
            rs2.stock.aabb_wcs()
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

    world.gui_domain_mig.pure2d_stock_dims_mm = [w, d, h];
    world.gui_domain_mig.pure2d_initial_xy = DVec2::new(x1, y1);
    world.gui_domain_mig.pure2d_setup = Some(setup);
    world.gui_domain_mig.pure2d_sketch = Some(sk);
    Ok(())
}

fn when_move_pure2d_sketch_circle_and_resolve(world: &mut BddWorld) -> Result<(), StepError> {
    let [w, d, _] = world.gui_domain_mig.pure2d_stock_dims_mm;
    let x1 = world.gui_domain_mig.pure2d_initial_xy.x;
    let y1 = world.gui_domain_mig.pure2d_initial_xy.y;
    let x2 = world.rng.f64_step("p2d_hole2_x_mm", 1.5, 0.35 * w, 0.5);
    let y2 = world.rng.f64_step("p2d_hole2_y_mm", -(0.7 * d), -12.0, 2.0);

    let setup = world
        .gui_domain_mig
        .pure2d_setup
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d setup".to_string()))?;
    let mut sk = world
        .gui_domain_mig
        .pure2d_sketch
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d sketch".to_string()))?;

    let doc = CadDocument::empty();
    let mut proj1 = ProjectDocument::new("Pure-2D Bar Project");
    proj1.setups = vec![setup.clone()];
    proj1.sketches = vec![sk.clone()];
    let rs1 = world.driver.resolve_setup(&proj1, 0, &doc, None)?;
    let sk_frame1 = resolve_sketch_world_frame(false, &sk, &rs1);
    let hole1_wcs = rs1
        .frame
        .world_to_local_point(sk_frame1.local_to_world_point(DVec3::new(x1, y1, 0.0)));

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

    let mut proj2 = ProjectDocument::new("Pure-2D Bar Project");
    proj2.setups = vec![setup];
    proj2.sketches = vec![sk.clone()];
    let rs2 = world.driver.resolve_setup(&proj2, 0, &doc, None)?;
    world.mark_driver_exercised();
    let sk_frame2 = resolve_sketch_world_frame(false, &sk, &rs2);
    let hole2_wcs = rs2
        .frame
        .world_to_local_point(sk_frame2.local_to_world_point(DVec3::new(x2, y2, 0.0)));

    world.gui_domain_mig.pure2d_sketch = Some(sk);
    world.gui_domain_mig.pure2d_first_resolved = Some(rs1);
    world.gui_domain_mig.pure2d_first_hole_wcs = Some(hole1_wcs);
    world.gui_domain_mig.pure2d_moved_xy = DVec2::new(x2, y2);
    world.gui_domain_mig.pure2d_second_resolved = Some(rs2);
    world.gui_domain_mig.pure2d_second_hole_wcs = Some(hole2_wcs);
    Ok(())
}

fn then_verify_pure2d_stock_stationary(world: &mut BddWorld) -> Result<(), StepError> {
    let rs1 = world
        .gui_domain_mig
        .pure2d_first_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rs1".to_string()))?;
    let hole1_wcs = world
        .gui_domain_mig
        .pure2d_first_hole_wcs
        .ok_or_else(|| StepError::Execution("missing hole1_wcs".to_string()))?;
    let rs2 = world
        .gui_domain_mig
        .pure2d_second_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rs2".to_string()))?;
    let hole2_wcs = world
        .gui_domain_mig
        .pure2d_second_hole_wcs
        .ok_or_else(|| StepError::Execution("missing hole2_wcs".to_string()))?;

    verify_pure2d_stock_stationary(
        world.gui_domain_mig.pure2d_stock_dims_mm,
        rs1,
        world.gui_domain_mig.pure2d_initial_xy,
        hole1_wcs,
        rs2,
        world.gui_domain_mig.pure2d_moved_xy,
        hole2_wcs,
    )
}
