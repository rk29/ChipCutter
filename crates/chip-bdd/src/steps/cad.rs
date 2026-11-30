//! CAD & STEP geometry BDD steps (Scenarios 1 & 2).

use std::sync::atomic::AtomicBool;

use chip_cad::{
    CadDocument, CadKernel, FaceId, MonstertruckKernel, SurfaceKind, TopologyGraph,
    group_coaxial_holes,
};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot,
    generate_operation_toolpath,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit};
use chip_project::{
    ModelEntry, OperationReloadOutcome, ProjectDocument, compute_sha256_hex,
    rebind_project_to_reloaded_cad,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{
    Face, Point3, Shell, Solid, Vector3, Wire,
    builder::{self, SweepAngle},
};

use crate::{
    registry::{StepError, StepRegistry},
    world::{BddWorld, ReloadRebindState, StepIntegrityState},
};

/// Geometric Z-bound tolerance for STEP import verification (`<= 0.005 mm`).
pub const STEP_Z_BOUND_TOL_MM: f64 = 0.005;
/// Stray-vertex margin outside generated part bounds (`<= 0.02 mm`).
pub const STEP_STRAY_BOUND_TOL_MM: f64 = 0.02;

pub fn register(reg: &mut StepRegistry) {
    // Scenario 1: STEP import geometric integrity
    reg.given(
        "a STEP model containing cylindrical through-holes and cylindrical counterbores with generated dimensions",
        given_step_model_with_holes_and_counterbores,
    );
    reg.when(
        "I import the STEP model into a project",
        when_import_step_model_into_project,
    );
    reg.then(
        "the imported model bounding box matches the generated model's exact vertical bounds within geometric tolerance",
        then_imported_bbox_matches_vertical_bounds,
    );
    reg.then(
        "every cylindrical bore and counterbore is closed without stray surface artifacts extending outside the generated part bounds",
        then_cylindrical_bores_and_counterbores_clean,
    );

    // Scenario 2: Associative CAD reload rebinding
    reg.given(
        "a project referencing an initial STEP model with a generated hole operation bound to a cylindrical bore",
        given_project_with_initial_step_and_hole_op,
    );
    reg.when(
        "I reload a revised STEP model in which that bore is moved within rebinding range",
        when_reload_revised_step_with_moved_bore,
    );
    reg.then(
        "the hole operation automatically rebinds to the moved bore in the revised model",
        then_hole_op_rebound_to_moved_bore,
    );
    reg.then(
        "the hole operation is flagged as out of date and needing regeneration",
        then_hole_op_flagged_out_of_date,
    );
}

/// Procedurally builds a manifold ISO 10303-21 STEP solid plate
/// `[0..size_xyz[0]] x [0..size_xyz[1]] x [z_base..z_base+size_xyz[2]]`
/// containing exact cylindrical through-holes and stepped cylindrical counterbores.
pub fn build_parametric_plate_step(
    file_name: &str,
    size_xyz: [f64; 3],
    z_base: f64,
    through_holes: &[(f64, f64, f64)],
    counterbores: &[(f64, f64, f64, f64, f64)],
    permute_shell_order: bool,
) -> Result<String, StepError> {
    let [lx, ly, lz] = size_xyz;
    let z_top = z_base + lz;

    let v0 = builder::vertex(Point3::new(0.0, 0.0, z_base));
    let v1 = builder::vertex(Point3::new(lx, 0.0, z_base));
    let v2 = builder::vertex(Point3::new(lx, ly, z_base));
    let v3 = builder::vertex(Point3::new(0.0, ly, z_base));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();

    let mut bottom_wires = vec![outer_wire];
    for &(cx, cy, r) in through_holes {
        let seed = builder::vertex(Point3::new(cx + r, cy, z_base));
        let wire_ccw: Wire = builder::revolve(
            &seed,
            Point3::new(cx, cy, z_base),
            Vector3::unit_z(),
            SweepAngle::Closed,
            2,
        );
        bottom_wires.push(wire_ccw.inverse());
    }

    // Build stepped through-counterbore plugs separately so `base_solid` only extrudes outer +
    // through-hole walls (zero duplicate faces!), while bottom & top caps share exact half-edges
    // with the pilot and counterbore cavities.
    let mut cb_shell_faces: Vec<Face> = Vec::new();
    let mut cb_bottom_hole_wires: Vec<Wire> = Vec::new();
    let mut cb_top_mouth_wires: Vec<Wire> = Vec::new();

    for &(cx, cy, r_cb, r_pilot, cb_depth) in counterbores {
        let z_floor = z_top - cb_depth;

        // 1. Pilot through-bore cylinder from z_base -> z_floor
        let pilot_seed = builder::vertex(Point3::new(cx + r_pilot, cy, z_base));
        let pilot_wire_bot: Wire = builder::revolve(
            &pilot_seed,
            Point3::new(cx, cy, z_base),
            Vector3::unit_z(),
            SweepAngle::Closed,
            2,
        );
        let pilot_bot_cap = builder::try_attach_plane(vec![pilot_wire_bot])
            .map_err(|e| StepError::Execution(format!("pilot bottom plane: {e}")))?;
        let pilot_plug = builder::extrude(&pilot_bot_cap, Vector3::new(0.0, 0.0, z_floor - z_base));
        let mut pilot_faces: Vec<Face> = pilot_plug
            .into_boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing pilot plug shell".to_string()))?
            .into_iter()
            .collect();
        let pilot_top_cap = pilot_faces
            .pop()
            .ok_or_else(|| StepError::Execution("empty pilot plug".to_string()))?;
        let pilot_bot_face = pilot_faces.remove(0);

        let pilot_bot_wire = pilot_bot_face
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing pilot bottom wire".to_string()))?;
        // `pilot_bot_face` is oriented outward (-Z), so its boundary wire winds CW when viewed from +Z.
        // `old_bottom_face` is ALSO oriented outward (-Z), so an inner hole wire on `old_bottom_face`
        // must wind OPPOSITE to `pilot_bot_wire` -> `pilot_bot_wire.inverse()`!
        cb_bottom_hole_wires.push(pilot_bot_wire.inverse());

        let pilot_top_wire = pilot_top_cap
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing pilot top wire".to_string()))?;

        // Push inverted pilot cylindrical walls (normals point inward into bore)
        for wall in pilot_faces {
            cb_shell_faces.push(wall.inverse());
        }

        // 2. Counterbore annular shelf at z_floor + upper counterbore wall z_floor -> z_top
        let cb_seed = builder::vertex(Point3::new(cx + r_cb, cy, z_floor));
        let cb_wire_floor: Wire = builder::revolve(
            &cb_seed,
            Point3::new(cx, cy, z_floor),
            Vector3::unit_z(),
            SweepAngle::Closed,
            2,
        );
        let cb_annulus =
            builder::try_attach_plane(vec![cb_wire_floor, pilot_top_wire.inverse()])
                .map_err(|e| StepError::Execution(format!("counterbore annulus plane: {e}")))?;
        let shared_cb_wire_floor = cb_annulus.boundaries()[0].clone();
        cb_shell_faces.push(cb_annulus);

        let cb_disk = builder::try_attach_plane(vec![shared_cb_wire_floor])
            .map_err(|e| StepError::Execution(format!("counterbore disk plane: {e}")))?;
        let cb_plug = builder::extrude(&cb_disk, Vector3::new(0.0, 0.0, cb_depth));
        let mut cb_faces: Vec<Face> = cb_plug
            .into_boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing counterbore plug shell".to_string()))?
            .into_iter()
            .collect();
        let cb_top_cap = cb_faces
            .pop()
            .ok_or_else(|| StepError::Execution("empty counterbore plug".to_string()))?;
        // Skip cb_faces[0] (solid bottom cap at z_floor — replaced by cb_annulus!)
        for wall in cb_faces.into_iter().skip(1) {
            cb_shell_faces.push(wall.inverse());
        }
        let cb_mouth = cb_top_cap
            .boundaries()
            .into_iter()
            .next()
            .ok_or_else(|| StepError::Execution("missing counterbore top wire".to_string()))?;
        cb_top_mouth_wires.push(cb_mouth.inverse());
    }

    let base_face = builder::try_attach_plane(bottom_wires)
        .map_err(|e| StepError::Execution(format!("base plate plane: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, lz));
    let mut base_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing extruded base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top_face = base_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty extruded base shell".to_string()))?;
    let old_bottom_face = base_faces.remove(0);

    let new_bottom_face = if cb_bottom_hole_wires.is_empty() {
        old_bottom_face
    } else {
        let mut bot_wires = old_bottom_face.boundaries();
        bot_wires.extend(cb_bottom_hole_wires);
        builder::try_attach_plane(bot_wires).map_err(|e| {
            StepError::Execution(format!("bottom plate plane with counterbores: {e}"))
        })?
    };

    let mut top_wires = old_top_face.boundaries();
    top_wires.extend(cb_top_mouth_wires);
    let new_top_face = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("top plate plane: {e}")))?;

    let mut all_faces = Vec::with_capacity(base_faces.len() + cb_shell_faces.len() + 2);
    if permute_shell_order {
        all_faces.push(new_top_face);
        all_faces.extend(cb_shell_faces);
        all_faces.extend(base_faces.into_iter().rev());
        all_faces.push(new_bottom_face);
    } else {
        all_faces.push(new_bottom_face);
        all_faces.extend(base_faces);
        all_faces.extend(cb_shell_faces);
        all_faces.push(new_top_face);
    }

    let shell: Shell = all_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold parametric plate solid: {e}")))?;

    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: file_name.to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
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
    Ok(())
}

fn when_import_step_model_into_project(world: &mut BddWorld) -> Result<(), StepError> {
    let step_bytes = world
        .step_integrity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("step_integrity".to_string()))?
        .step_text
        .as_bytes()
        .to_vec();

    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_integrity_plate.step",
            &step_bytes,
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("STEP import failed: {e}")))?;

    let sha = compute_sha256_hex(&step_bytes);
    let mut project = ProjectDocument::new("STEP Integrity Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_integrity_plate.step", &sha));

    world.cad_doc = Some(doc);
    world.project = Some(project);
    world.cad_revision = 1;
    Ok(())
}

/// Verifies `doc.aabb_mm` vertical bounds `[min.z, max.z]` match `[expected_z_min, expected_z_max]`
/// within `tol_mm`. Exposed publicly for negative unit testing.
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
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let st = world
        .step_integrity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("step_integrity".to_string()))?;
    verify_step_vertical_bounds(
        doc,
        st.z_base_mm,
        st.z_base_mm + st.height_z_mm,
        STEP_Z_BOUND_TOL_MM,
    )
}

fn then_cylindrical_bores_and_counterbores_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let st = world
        .step_integrity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("step_integrity".to_string()))?;
    verify_step_bores_and_no_stray_artifacts(doc, st, STEP_STRAY_BOUND_TOL_MM)
}

// ── Scenario 2: Associative CAD reload rebinding ─────────────────────────────────────────────────

fn make_bdd_drill_tool(dia_mm: f64) -> Tool {
    Tool {
        id: ToolId("bdd_drill".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("{dia_mm:.1}mm Carbide Drill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm: dia_mm,
            flute_length_mm: 28.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: dia_mm,
            point_angle_deg: 118.0,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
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
        })],
    }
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
    let doc_v1 = MonstertruckKernel
        .load_step_bytes(
            "bdd_reload_v1.step",
            step_v1.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load Rev 1 STEP: {e}")))?;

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
    if tp_v1.segments_wcs.is_empty() {
        return Err(StepError::Execution(
            "Rev 1 hole operation generated zero segments".to_string(),
        ));
    }
    hole_op.runtime_status = OperationStatus::Clean;
    setup.operations.push(hole_op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc_v1);
    world.cad_revision = 1;
    world.reload_rebind = Some(ReloadRebindState {
        plate_length_x_mm: lx,
        plate_width_y_mm: ly,
        plate_height_z_mm: lz,
        target_bore_old_xy: DVec2::new(old_cx, old_cy),
        target_bore_new_xy: DVec2::new(new_cx, new_cy),
        target_bore_radius_mm: target_r,
        other_holes_xyr: other_holes,
        op_id: "op_hole_1".to_string(),
        initial_bound_face: target_hole.primary_face,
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
    let doc_v2 = MonstertruckKernel
        .load_step_bytes(
            "bdd_reload_v2.step",
            step_v2.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load Rev 2 STEP: {e}")))?;
    let topo_v2 = TopologyGraph::build(&doc_v2);
    let sha_v2 = compute_sha256_hex(step_v2.as_bytes());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let report = rebind_project_to_reloaded_cad(
        project,
        0,
        &doc_v2,
        &topo_v2,
        &sha_v2,
        Some("bdd_reload_v2.step".to_string()),
    );

    world.cad_doc = Some(doc_v2);
    world.cad_revision = world.cad_revision.saturating_add(1);
    if let Some(slot) = world.reload_rebind.as_mut() {
        slot.reload_report = Some(report);
    }
    Ok(())
}

fn then_hole_op_rebound_to_moved_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc_v2 = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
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
            StepError::Assertion("hole operation lost its CylindricalHole selection".to_string())
        })?;

    let rebound_face = doc_v2.face(FaceId(binding.last_index)).ok_or_else(|| {
        StepError::Assertion(format!(
            "rebound FaceId({}) does not exist in revised STEP model",
            binding.last_index
        ))
    })?;

    let (axis_origin_mm, radius_mm) = match rebound_face.surface {
        SurfaceKind::Cylinder {
            axis_origin_mm,
            radius_mm,
            ..
        } => (axis_origin_mm, radius_mm),
        other => {
            return Err(StepError::Assertion(format!(
                "rebound face is not a cylinder: {other:?}"
            )));
        }
    };

    let err_xy = DVec2::new(
        axis_origin_mm.x - st.target_bore_new_xy.x,
        axis_origin_mm.y - st.target_bore_new_xy.y,
    )
    .length();
    if err_xy > 0.05 || (radius_mm - st.target_bore_radius_mm).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "rebound bore center ({:.3}, {:.3}) R={:.3} does not match moved bore ({:.3}, {:.3}) R={:.3}",
            axis_origin_mm.x,
            axis_origin_mm.y,
            radius_mm,
            st.target_bore_new_xy.x,
            st.target_bore_new_xy.y,
            st.target_bore_radius_mm
        )));
    }

    Ok(())
}

fn then_hole_op_flagged_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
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
