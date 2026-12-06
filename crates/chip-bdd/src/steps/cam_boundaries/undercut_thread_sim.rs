//! Undercut, 3D Deburr, and Thread-Milling Verification BDD steps (Scenarios 19–24)
//! plus the shared machined-part volumetric simulation `When` step.

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    load_mesh_cad_document,
};
use chip_cam::{
    BoxAnchor27, ClEvent, Deburr3DParams, DovetailMode, DovetailParams, FixedBoxXyAlign,
    FixedBoxZAlign, GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec,
    MotionRole, Operation, OperationKind, Setup, SlotUndercutMode, SlotUndercutParams,
    SlotUndercutPreset, StockConfig, StrategyParams, ThreadCutDirection, ThreadFormKind,
    ThreadHandedness, ThreadMillParams, ToolpathBuilder, Undercut3DParams, UndercutEntryMode,
    WcsOriginMode, WorkOffsetSlot, XyArcMove,
};
use chip_fixtures::{sample_machined_plate_step, sample_overhang_flange_step};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{
    CutterGeometry, SpindleDirection, default_starter_tool_library, starter_dovetail_60deg_12mm,
    starter_lollipop_6mm, starter_tslot_12mm,
};

use super::{
    geometry::build_extruded_yz_prism_stl,
    verify::{verify_diagnostics_report_issue, verify_lollipop_neck_clipping_and_open_air},
};
use crate::{
    driver::DriverSimSetupRequest,
    registry::{StepError, StepRegistry},
    steps::common::{
        box_stl_bytes, cached_toolpath, is_cut_or_finish_motion, open_polyline, project_with_model,
        simulate_setup_for_world_with, twist_drill,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with an overhanging flange part and an auto-detected lollipop 3D edge deburring operation with underside back-chamfering enabled",
        given_lollipop_underside_deburr_setup,
    );
    reg.when(
        "I run volumetric 3D stock simulation on the machined part",
        when_run_volumetric_sim_on_machined_part,
    );
    reg.then(
        "the lollipop deburring toolpath machines the underside overhang rims and removes measurable bevel material with zero critical diagnostics",
        then_lollipop_underside_deburr_clean,
    );

    reg.given(
        "a setup with a machined plate part and an auto-detected 3D edge deburring operation configured to exclude vertical walls and smooth fillets",
        given_auto_detect_sharp_edges_deburr_setup,
    );
    reg.then(
        "the auto-detected 3D deburring toolpath cuts only sharp horizontal upper edges at the configured chamfer depth with zero critical diagnostics",
        then_auto_detect_sharp_edges_clean,
    );

    reg.given(
        "a setup with a sloped overhanging underside wall and a 3D lollipop undercut operation configured with positive neck clearance",
        given_lollipop_undercut_neck_clipping_setup,
    );
    reg.then(
        "the 3D lollipop undercut passes preserve neck clearance beneath the overhanging lip, enter and exit in open air, and carve the undercut cavity while leaving the roof intact with zero critical diagnostics",
        then_lollipop_undercut_neck_clipping_verified,
    );

    reg.given(
        "a setup with a machined plate part containing a cylindrical bore drilled to pilot size and followed by internal helical thread milling",
        given_pre_drilled_step_hole_thread_mill_setup,
    );
    reg.then(
        "simulating the pre-drilled helical thread milling sequence reports zero critical, gouge, or flute-reach diagnostics",
        then_pre_drilled_thread_mill_zero_diagnostics,
    );

    reg.given(
        "a setup with solid raw stock testing an un-drilled thread mill plunge and an over-depth thread mill exceeding cutter neck reach",
        given_thread_mill_fault_injection_setup,
    );
    reg.when(
        "I simulate both fault-injected helical thread milling sequences",
        when_simulate_thread_mill_fault_sequences,
    );
    reg.then(
        "plunging a thread mill into solid stock reports a critical unsafe plunge diagnostic",
        then_thread_mill_no_pilot_flags_unsafe_plunge,
    );
    reg.then(
        "threading deeper than cutter neck reach reports a flute-reach diagnostic",
        then_thread_mill_too_deep_flags_flute_reach,
    );

    reg.given(
        "a setup with raw stock containing T-slot and dovetail undercut operations without a preceding entry throat pre-slot",
        given_undercut_missing_preslot_setup,
    );
    reg.then(
        "volumetric stock simulation flags critical neck-reach collisions on both the T-slot and dovetail undercut operations",
        then_undercut_missing_preslot_flags_neck_collisions,
    );
}

// ── Shared Machined-Part Volumetric Simulation `When` Step ───────────────────────────────────────

fn when_run_volumetric_sim_on_machined_part(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let lollipop_len_x = world.cam_boundaries.lollipop_wall_len_x_mm;
    let sim = simulate_setup_for_world_with(
        world,
        setup_idx,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
        |req| {
            req.initial_stock_from_part = true;
            if lollipop_len_x > 0.0 {
                let mid_x = 0.5 * lollipop_len_x;
                req.probe_rays
                    .push((DVec3::new(mid_x, -5.0, 18.0), DVec3::Y));
            }
        },
    )?;
    world.driver_sim_results = vec![sim];
    Ok(())
}

// ── Lollipop Underside Back-Chamfer ──────────────────────────────────────────────────────────────

fn given_lollipop_underside_deburr_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let chamfer_w = world.rng.f64_step("lolli_deburr_w_mm", 0.4, 0.6, 0.1);
    let wall_clr = world.rng.f64_step("lolli_deburr_clr_mm", 0.12, 0.20, 0.04);

    let step = sample_overhang_flange_step()
        .map_err(|e| StepError::Execution(format!("build overhang flange STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "overhang_flange.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load overhang flange STEP: {e}")))?;

    let mut setup = Setup::new("s_lolli_deb", "Lollipop Underside", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(18.0),
        round_increment_mm: None,
    };

    let lolli_6 = starter_lollipop_6mm();
    let mut op = Operation::new(
        "op_deburr_underside",
        "Lollipop Back-Chamfer",
        OperationKind::Deburr3D,
    );
    op.tool_id = Some(lolli_6.id.clone());
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        chamfer_width: ParamLength::from_mm(chamfer_w),
        wall_clearance: ParamLength::from_mm(wall_clr),
        auto_detect_edges: true,
        min_dihedral_angle_deg: 15.0,
        exclude_vertical_edges: true,
        allow_underside_back_chamfer: true,
        ..Deburr3DParams::default()
    }));
    setup.operations.push(op);

    let mut project = project_with_model(
        world,
        "Lollipop Back-Chamfer",
        "overhang_flange.step",
        step.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&lolli_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_lollipop_underside_deburr_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let tp = cached_toolpath(world, 0, 0, "op_deburr_underside")?;
    let underside_cut_count = tp
        .segments_wcs
        .iter()
        .filter(|s| is_cut_or_finish_motion(s) && s.start_wcs.z < 9.0 && s.end_wcs.z < 9.0)
        .count();
    if underside_cut_count < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 lollipop underside back-chamfer cut segments (tip Z < 9 mm), got {underside_cut_count}"
        )));
    }
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Lollipop underside back-chamfer had critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    if sim.removed_volume_mm3 <= 5.0 {
        return Err(StepError::Assertion(format!(
            "Lollipop underside back-chamfer expected removed bevel volume > 5 mm³, got {:.3}",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Auto-Detect Sharp Edges Ignores Smooth Fillets & Vertical Walls ──────────────────────────────

fn given_auto_detect_sharp_edges_deburr_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let chamfer_w = world.rng.f64_step("auto_deb_w_mm", 0.4, 0.6, 0.1);
    let tip_off = world.rng.f64_step("auto_deb_tip_off_mm", 0.6, 0.9, 0.1);

    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build plate STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;

    let mut setup = Setup::new("s_auto_deb", "Auto-Detect Sharp Edges", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve plate setup: {e}")))?;
    let top_z = resolved.model_aabb_wcs.max.z;

    let lib = default_starter_tool_library();
    let chamfer_90 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))?
        .clone();

    let mut op = Operation::new("op_auto_deburr", "Auto Deburr", OperationKind::Deburr3D);
    op.tool_id = Some(chamfer_90.id.clone());
    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        chamfer_width: ParamLength::from_mm(chamfer_w),
        tip_offset: ParamLength::from_mm(tip_off),
        wall_clearance: ParamLength::from_mm(0.15),
        auto_detect_edges: true,
        min_dihedral_angle_deg: 15.0,
        exclude_vertical_edges: true,
        ..Deburr3DParams::default()
    }));
    setup.operations.push(op);

    let mut project = project_with_model(
        world,
        "Auto Sharp Deburr",
        "plate.step",
        step.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&chamfer_90);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.auto_deburr_expected_z_mm = top_z - chamfer_w - tip_off;
    Ok(())
}

fn then_auto_detect_sharp_edges_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_z = world.cam_boundaries.auto_deburr_expected_z_mm;
    let tp = cached_toolpath(world, 0, 0, "op_auto_deburr")?;

    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            cut_count += 1;
            let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
            if dz >= 1e-3 {
                return Err(StepError::Assertion(format!(
                    "expected only horizontal top sharp edges (vertical excluded), got dz={dz:.4}"
                )));
            }
            if (seg.start_wcs.z - expected_z).abs() >= 0.05 {
                return Err(StepError::Assertion(format!(
                    "expected chamfer tip Z ~{expected_z:.3}, got {:.3}",
                    seg.start_wcs.z
                )));
            }
        }
    }
    if cut_count < 20 {
        return Err(StepError::Assertion(format!(
            "expected >= 20 sharp upper edge cut segments, got {cut_count}"
        )));
    }

    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Auto-detected plate Deburr3D had critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── 3D Lollipop Undercut Neck Clipping & Open-Air Entry ──────────────────────────────────────────

fn given_lollipop_undercut_neck_clipping_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let len_x = world.rng.f64_step("lolli_wall_len_x_mm", 52.0, 64.0, 4.0);
    let neck_clr = world.rng.f64_step("lolli_neck_clr_mm", 0.20, 0.35, 0.05);

    let prof_yz = [
        (0.0, 0.0),
        (14.0, 0.0),
        (14.0, 10.0),
        (20.0, 16.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let stl = build_extruded_yz_prism_stl(&prof_yz, 0.0, len_x, (7.0, 10.0));
    let doc = load_mesh_cad_document("overhang_prism.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load overhang prism STL: {e}")))?;

    let mut setup = Setup::new("s_u3d_clip", "3D Undercut Neck Clip", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };

    let lolli_6 = starter_lollipop_6mm();
    let (r_sphere, r_neck) = match lolli_6.geometry {
        CutterGeometry::LollipopEndmill {
            diameter_mm,
            neck_diameter_mm,
            ..
        } => (0.5 * diameter_mm, 0.5 * neck_diameter_mm),
        _ => {
            return Err(StepError::Execution(
                "starter_lollipop_6mm was not a LollipopEndmill".to_string(),
            ));
        }
    };

    let mut op = Operation::new("op_u3d", "3D Lollipop Undercut", OperationKind::Undercut3D);
    op.tool_id = Some(lolli_6.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
        z_stepdown: ParamLength::from_mm(0.35),
        use_cusp_height: false,
        target_cusp: ParamLength::from_mm(0.025),
        min_overhang_angle_deg: 5.0,
        neck_clearance: ParamLength::from_mm(neck_clr),
        stock_to_leave: ParamLength::from_mm(0.0),
        lead_out_distance: ParamLength::from_mm(4.0),
        climb_direction: true,
        ..Undercut3DParams::default()
    }));
    setup.operations.push(op);

    let mut project = project_with_model(
        world,
        "3D Lollipop Neck Clip",
        "overhang_prism.stl",
        &stl,
        setup,
    );
    project.ensure_tool_embedded(&lolli_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.lollipop_wall_len_x_mm = len_x;
    world.cam_boundaries.lollipop_lip_y_mm = 20.0;
    world.cam_boundaries.lollipop_r_sphere_mm = r_sphere;
    world.cam_boundaries.lollipop_r_neck_mm = r_neck;
    world.cam_boundaries.lollipop_neck_clr_mm = neck_clr;
    Ok(())
}

fn then_lollipop_undercut_neck_clipping_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let tp = cached_toolpath(world, 0, 0, "op_u3d")?;
    verify_lollipop_neck_clipping_and_open_air(
        &tp,
        st.lollipop_lip_y_mm,
        st.lollipop_r_sphere_mm,
        st.lollipop_r_neck_mm,
        st.lollipop_neck_clr_mm,
    )?;

    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Undercut3D Lollipop had critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    if sim.removed_volume_mm3 <= 15.0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D Lollipop must carve measurable undercut material (> 15 mm³), got {:.3}",
            sim.removed_volume_mm3
        )));
    }
    if let Some(full) = sim.full_result.as_ref() {
        let td = full
            .as_tridexel()
            .ok_or_else(|| StepError::Assertion("expected volumetric stock result".to_string()))?;
        let y_plane = td.y_plane();
        let mid_x = 0.5 * st.lollipop_wall_len_x_mm;
        let u_mid = ((mid_x - y_plane.origin_u_mm) / y_plane.du_mm)
            .round()
            .clamp(0.0, (y_plane.nu.saturating_sub(1)) as f64) as usize;
        let v_z18 = ((18.0 - y_plane.origin_v_mm) / y_plane.dv_mm)
            .round()
            .clamp(0.0, (y_plane.nv.saturating_sub(1)) as f64) as usize;
        let roof_spans = y_plane.ray_spans(u_mid, v_z18);
        if roof_spans.len() != 1 || roof_spans[0].max_mm <= st.lollipop_lip_y_mm - 0.2 {
            return Err(StepError::Assertion(format!(
                "overhanging roof at Z=18 must stay intact out to Y={:.1}, got spans={roof_spans:?}",
                st.lollipop_lip_y_mm
            )));
        }
    } else {
        let probe = sim.ray_probes.first().ok_or_else(|| {
            StepError::Assertion("missing Y-axis overhanging roof ray probe result".to_string())
        })?;
        if probe.spans.len() != 1 || probe.spans[0].exit_wcs[1] <= st.lollipop_lip_y_mm - 0.2 {
            return Err(StepError::Assertion(format!(
                "overhanging roof at Z=18 must stay intact out to Y={:.1}, got probe={probe:?}",
                st.lollipop_lip_y_mm
            )));
        }
    }
    Ok(())
}

// ── Pre-Drilled STEP Hole + Helical Thread Milling ───────────────────────────────────────────────

fn given_pre_drilled_step_hole_thread_mill_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let thread_depth = world.rng.f64_step("tm_depth_mm", 8.5, 11.5, 1.0);
    let radial_passes = world.rng.u32_range("tm_radial_passes", 1, 2);

    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build plate STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;

    let hole_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Cylinder { radius_mm, .. } if (radius_mm - 4.0).abs() < 0.05)
        })
        .ok_or_else(|| StepError::Execution("missing Ø8mm cylindrical bore in sample plate".to_string()))?;
    let binding = doc
        .bind_face(hole_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind Ø8mm bore face".to_string()))?;
    let hole_sel = vec![GeometrySelectionItem::CylindricalHole { binding }];

    let drill_8 = twist_drill("t_drill_8", 6, 8.0).flute_length(28.0).build();
    let lib = default_starter_tool_library();
    let tm_475 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ThreadMill".to_string()))?
        .clone();

    let mut setup = Setup::new("s_step_tm", "STEP Thread Setup", WorkOffsetSlot::G54);

    let mut op_drill = Operation::new("op_drill_8", "Drill Pilot", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill_8.id.clone());
    op_drill.selections = hole_sel.clone();
    op_drill.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -3.5);

    let mut op_tm = Operation::new("op_tm_m9", "Thread Mill", OperationKind::ThreadMill);
    op_tm.tool_id = Some(tm_475.id.clone());
    op_tm.selections = hole_sel;
    op_tm.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_tm.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -thread_depth);
    op_tm.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
        form: ThreadFormKind::InternalHole,
        handedness: ThreadHandedness::RightHand,
        cut_direction: ThreadCutDirection::Climb,
        standard_preset: None,
        major_diameter: ParamLength::from_mm(9.0),
        pitch: ParamLength::from_mm(1.0),
        pitch_diameter_offset: ParamLength::from_mm(0.0),
        radial_passes,
        spring_passes: 1,
        lead_in_clearance: ParamLength::from_mm(0.5),
        compensate_centerline_feed: true,
        optimize_hole_order: true,
    }));

    setup.operations.push(op_drill);
    setup.operations.push(op_tm);

    let mut project = project_with_model(
        world,
        "STEP Thread Mill",
        "plate.step",
        step.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&drill_8);
    project.ensure_tool_embedded(&tm_475);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_pre_drilled_thread_mill_zero_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "Pre-drilled + thread-milled setup reported critical errors: {:#?}",
            sim.diagnostics
        )));
    }
    let bad_tm = sim.diagnostics.iter().any(|d| {
        d.op_id == "op_tm_m9"
            && matches!(
                d.kind,
                SimIssueKind::FluteLengthExceeded | SimIssueKind::TargetModelGouge
            )
    });
    if bad_tm {
        return Err(StepError::Assertion(format!(
            "Thread mill within neck reach must not report gouge or flute-reach diagnostics: {:#?}",
            sim.diagnostics
        )));
    }
    Ok(())
}

// ── Thread Mill Fault Injection (Missing Pilot & Over-Depth Neck Reach) ──────────────────────────

fn build_internal_helical_thread_tp(
    op_id: &str,
    center: DVec2,
    r_path: f64,
    pitch: f64,
    z_bottom: f64,
    n_turns: u32,
) -> GeneratedToolpath {
    let mut b = ToolpathBuilder::new(op_id);
    b.push_event(ClEvent::SpindleStart {
        rpm: 10_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(center.x, center.y, 8.0));
    b.rapid_to(DVec3::new(center.x, center.y, 2.0));
    b.linear_to(
        DVec3::new(center.x, center.y, z_bottom),
        400.0,
        MotionRole::Plunge,
    );

    let dz_lead = 0.5 * pitch;
    let r_lead = 0.5 * r_path;
    let c_lead = DVec2::new(center.x + r_lead, center.y);
    let z_helix_start = z_bottom + dz_lead;
    b.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(center.x + r_path, center.y, z_helix_start),
        center_xy: c_lead,
        radius_mm: r_lead,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::LeadIn,
    });

    let mut cur_z = z_helix_start;
    for _ in 0..n_turns {
        let quads = [
            (
                DVec2::new(center.x, center.y + r_path),
                cur_z + 0.25 * pitch,
            ),
            (
                DVec2::new(center.x - r_path, center.y),
                cur_z + 0.50 * pitch,
            ),
            (
                DVec2::new(center.x, center.y - r_path),
                cur_z + 0.75 * pitch,
            ),
            (DVec2::new(center.x + r_path, center.y), cur_z + pitch),
        ];
        for (xy, z_end) in quads {
            b.arc_xy_to(XyArcMove {
                end_wcs: DVec3::new(xy.x, xy.y, z_end),
                center_xy: center,
                radius_mm: r_path,
                ccw: true,
                turns: 0,
                feed_mm_min: 400.0,
                role: MotionRole::FinishCut,
            });
        }
        cur_z += pitch;
    }

    b.arc_xy_to(XyArcMove {
        end_wcs: DVec3::new(center.x, center.y, cur_z + dz_lead),
        center_xy: c_lead,
        radius_mm: r_lead,
        ccw: true,
        turns: 0,
        feed_mm_min: 300.0,
        role: MotionRole::LeadOut,
    });
    b.rapid_to(DVec3::new(center.x, center.y, 8.0));
    b.finish()
}

fn given_thread_mill_fault_injection_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_boundaries.tm_fault_no_pilot_z_mm =
        -world.rng.f64_step("tm_no_pilot_depth_mm", 7.0, 9.5, 0.5);
    world.cam_boundaries.tm_fault_too_deep_z_mm =
        -world.rng.f64_step("tm_too_deep_depth_mm", 17.5, 19.5, 0.5);
    world.cam_boundaries.tm_no_pilot_sims.clear();
    world.cam_boundaries.tm_too_deep_sims.clear();
    Ok(())
}

fn when_simulate_thread_mill_fault_sequences(world: &mut BddWorld) -> Result<(), StepError> {
    let lib = default_starter_tool_library();
    let tm_475 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter ThreadMill".to_string()))?;
    let pilot_drill = twist_drill("t_pilot_68", 6, 6.8).flute_length(26.0).build();
    let doc = CadDocument::empty();

    let make_fault_setup = || {
        let mut setup = Setup::new("setup_1", "Thread Fault Stock", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(30.0),
            depth_y: ParamLength::from_mm(30.0),
            height_z: ParamLength::from_mm(22.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(0.0),
            },
        };
        setup
    };

    let mut proj_no_pilot = ProjectDocument::new("Thread Mill No Pilot Fault");
    proj_no_pilot.ensure_tool_embedded(&tm_475);
    let mut setup_np = make_fault_setup();
    let mut op_np = Operation::new(
        "op_no_pilot",
        "Un-Drilled Thread Plunge",
        OperationKind::ThreadMill,
    );
    op_np.tool_id = Some(tm_475.id.clone());
    op_np.feed_overrides.spindle_rpm = Some(10_000.0);
    setup_np.operations = vec![op_np];
    proj_no_pilot.setups = vec![setup_np];

    let mut proj_too_deep = ProjectDocument::new("Thread Mill Too Deep Fault");
    proj_too_deep.ensure_tool_embedded(&pilot_drill);
    proj_too_deep.ensure_tool_embedded(&tm_475);
    let mut setup_td = make_fault_setup();
    let mut op_drill = Operation::new(
        "op_deep_pilot",
        "Deep Pilot Drill",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(pilot_drill.id.clone());
    op_drill.feed_overrides.spindle_rpm = Some(3_500.0);
    let mut op_td = Operation::new(
        "op_too_deep",
        "Over-Reach Thread Mill",
        OperationKind::ThreadMill,
    );
    op_td.tool_id = Some(tm_475.id.clone());
    op_td.feed_overrides.spindle_rpm = Some(10_000.0);
    setup_td.operations = vec![op_drill, op_td];
    proj_too_deep.setups = vec![setup_td];

    let tp_no_pilot = build_internal_helical_thread_tp(
        "op_no_pilot",
        DVec2::ZERO,
        1.625,
        1.25,
        world.cam_boundaries.tm_fault_no_pilot_z_mm,
        4,
    );

    let mut b_deep_drill = ToolpathBuilder::new("op_deep_pilot");
    b_deep_drill.rapid_to(DVec3::new(0.0, 0.0, 8.0));
    b_deep_drill.linear_to(DVec3::new(0.0, 0.0, -25.0), 300.0, MotionRole::Plunge);
    b_deep_drill.rapid_to(DVec3::new(0.0, 0.0, 8.0));
    let tp_deep_drill = b_deep_drill.finish();

    let tp_too_deep = build_internal_helical_thread_tp(
        "op_too_deep",
        DVec2::ZERO,
        1.625,
        1.25,
        world.cam_boundaries.tm_fault_too_deep_z_mm,
        2,
    );

    let cl_no_pilot = vec![("op_no_pilot".to_string(), tp_no_pilot)];
    let cl_too_deep = vec![
        ("op_deep_pilot".to_string(), tp_deep_drill),
        ("op_too_deep".to_string(), tp_too_deep),
    ];

    let mut no_pilot_sims = Vec::new();
    let mut too_deep_sims = Vec::new();

    for (label, engine) in [
        ("Heightmap", SimEngineKind::Heightmap),
        ("TriDexel", SimEngineKind::TriDexel),
    ] {
        let mut req_np = DriverSimSetupRequest::new(
            &proj_no_pilot,
            0,
            &doc,
            1,
            &world.toolpath_cache,
            None,
            SimResolution::Standard,
            engine,
            SimVerificationConfig::default(),
        );
        req_np.cl_override = Some(&cl_no_pilot);
        let sim_no_pilot = world.driver.simulate_setup(req_np)?;

        let mut req_td = DriverSimSetupRequest::new(
            &proj_too_deep,
            0,
            &doc,
            1,
            &world.toolpath_cache,
            None,
            SimResolution::Standard,
            engine,
            SimVerificationConfig::default(),
        );
        req_td.cl_override = Some(&cl_too_deep);
        let sim_too_deep = world.driver.simulate_setup(req_td)?;

        no_pilot_sims.push((label, sim_no_pilot));
        too_deep_sims.push((label, sim_too_deep));
    }
    world.mark_driver_exercised();

    world.cam_boundaries.tm_no_pilot_sims = no_pilot_sims;
    world.cam_boundaries.tm_too_deep_sims = too_deep_sims;
    Ok(())
}

fn then_thread_mill_no_pilot_flags_unsafe_plunge(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_boundaries.tm_no_pilot_sims.is_empty() {
        return Err(StepError::MissingState("tm_no_pilot_sims".to_string()));
    }
    for (label, sim) in &world.cam_boundaries.tm_no_pilot_sims {
        verify_diagnostics_report_issue(
            &sim.diagnostics,
            SimIssueKind::UnsafeVerticalPlunge,
            Some(SimSeverity::CriticalError),
            Some("op_no_pilot"),
            label,
        )?;
    }
    Ok(())
}

fn then_thread_mill_too_deep_flags_flute_reach(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_boundaries.tm_too_deep_sims.is_empty() {
        return Err(StepError::MissingState("tm_too_deep_sims".to_string()));
    }
    for (label, sim) in &world.cam_boundaries.tm_too_deep_sims {
        verify_diagnostics_report_issue(
            &sim.diagnostics,
            SimIssueKind::FluteLengthExceeded,
            None,
            Some("op_too_deep"),
            label,
        )?;
    }
    Ok(())
}

// ── Missing Entry Throat Pre-Slot Triggers T-Slot & Dovetail Neck Collisions ─────────────────────

fn given_undercut_missing_preslot_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("nopre_lx_mm", 68.0, 84.0, 4.0);
    let ly = world.rng.f64_step("nopre_ly_mm", 60.0, 72.0, 4.0);
    let lz = world.rng.f64_step("nopre_lz_mm", 22.0, 28.0, 2.0);
    let half_x = 0.5 * lx;

    let stl = box_stl_bytes(-half_x, -0.5 * ly, -lz, half_x, 0.5 * ly, 0.0);
    let doc = load_mesh_cad_document(
        "solid_undercut_block.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load solid block STL: {e}")))?;

    let mut setup = Setup::new("s_nopre", "Missing Pre-Slot Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(lx),
        depth_y: ParamLength::from_mm(ly),
        height_z: ParamLength::from_mm(lz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut sk = SketchLayer::new("sk_nopre", "Undercut Centerlines", &setup.id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup.id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_tslot".to_string(),
        name: "T-Slot Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, -14.0),
            DVec2::new(half_x, -14.0),
        ])),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_dovetail".to_string(),
        name: "Dovetail Centerline".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, 14.0),
            DVec2::new(half_x, 14.0),
        ])),
    });
    sk.rebuild_regions(None);

    let tslot_tool = starter_tslot_12mm();
    let dovetail_tool = starter_dovetail_60deg_12mm();

    let mut op_tslot = Operation::new(
        "op_tslot_no_preslot",
        "T-Slot Without Pre-Slot",
        OperationKind::SlotUndercut,
    );
    op_tslot.tool_id = Some(tslot_tool.id.clone());
    op_tslot
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk.id.clone(),
            entity_id: "e_tslot".to_string(),
            reverse: false,
            side_flip: false,
        });
    op_tslot.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_tslot.heights.bottom = HeightSpec::new(HeightReference::StockTop, -13.0);
    op_tslot.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
        mode: SlotUndercutMode::TSlot,
        preset: SlotUndercutPreset::Custom,
        slot_width: ParamLength::from_mm(14.0),
        throat_width: ParamLength::from_mm(9.0),
        slot_height: ParamLength::from_mm(5.0),
        radial_stepover: ParamLength::from_mm(1.5),
        axial_stepdown: ParamLength::from_mm(3.0),
        finish_allowance: ParamLength::from_mm(0.0),
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        ..Default::default()
    }));

    let mut op_dove = Operation::new(
        "op_dovetail_no_preslot",
        "Dovetail Without Pre-Slot",
        OperationKind::Dovetail,
    );
    op_dove.tool_id = Some(dovetail_tool.id.clone());
    op_dove
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk.id.clone(),
            entity_id: "e_dovetail".to_string(),
            reverse: false,
            side_flip: false,
        });
    op_dove.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_dove.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
    op_dove.strategy = Some(StrategyParams::Dovetail(DovetailParams {
        mode: DovetailMode::InternalSlot,
        top_throat_width: ParamLength::from_mm(9.0),
        dovetail_depth: ParamLength::from_mm(4.5),
        side_angle_deg: 60.0,
        radial_stepover: ParamLength::from_mm(0.8),
        finish_allowance: ParamLength::from_mm(0.0),
        spring_pass: false,
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        climb_direction: true,
    }));

    setup.operations.push(op_tslot);
    setup.operations.push(op_dove);

    let mut project = project_with_model(
        world,
        "Missing Pre-Slot Fault",
        "solid_undercut_block.stl",
        &stl,
        setup,
    );
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tslot_tool);
    project.ensure_tool_embedded(&dovetail_tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_undercut_missing_preslot_flags_neck_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if !sim.has_critical_errors() {
        return Err(StepError::Assertion(
            "omitting entry throat pre-slot must trigger critical neck collision diagnostics"
                .to_string(),
        ));
    }
    verify_diagnostics_report_issue(
        &sim.diagnostics,
        SimIssueKind::FluteLengthExceeded,
        Some(SimSeverity::CriticalError),
        Some("op_tslot_no_preslot"),
        "T-Slot missing pre-slot",
    )?;
    verify_diagnostics_report_issue(
        &sim.diagnostics,
        SimIssueKind::FluteLengthExceeded,
        Some(SimSeverity::CriticalError),
        Some("op_dovetail_no_preslot"),
        "Dovetail missing pre-slot",
    )?;
    Ok(())
}
