//! Pure-STL GPU BVH rasterization, GPU LRU checkpoint cache scrubbing, B-axis and 45-degree
//! oriented Tri-Dexel rotary simulation, stacked double-T-slot multi-span undercuts, and
//! multi-engine stock preview shading (`Metallic`, `ErrorHeatmap`, `SmoothPreview`) BDD steps
//! (`behavior/simulation/rotary_tridexel_and_preview_modes.feature`).

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, MotionRole,
    Operation, OperationKind, RotaryAxisKind, RotaryConfig, RotaryDriveMode, Setup,
    SlotUndercutMode, SlotUndercutParams, SlotUndercutPreset, StockAxis, StockConfig,
    StockTransform, StrategyParams, ToolpathBuilder, UndercutEntryMode, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_math::{DVec2, DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sim::{
    SimComputeBackendChoice, SimDiagnostic, SimEngineKind, SimIssueKind, SimResolution,
    SimSeverity, SimVerificationConfig, StockCaliperProbe, StockCaliperReport,
};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::{box_stl_bytes, build_parametric_plate_step, open_polyline},
        tools::{flat_endmill, slot_mill},
    },
    driver::{
        DriverGenerateRequest, DriverSimSetupRequest,
        sim_playback_types::{SimPlaybackObservation, SimPreviewShadingObservation},
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::{fixed_box_stock, load_step_doc, relative_box_stock_z},
        params::{SimResolutionTier, StockPreviewShadingKind, UserSimEngine},
    },
    world::BddWorld,
};

/// Scenario state for `behavior/simulation/rotary_tridexel_and_preview_modes.feature`.
#[derive(Debug, Clone, Default)]
pub struct RotaryTridexelAndPreviewState {
    pub last_preview_obs: Option<SimPreviewShadingObservation>,
    pub stacked_ray_wing_y_mm: f64,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a pure-stl box 3D model with a facing pocket pass",
        given_pure_stl_box_facing_project,
    );
    reg.given(
        "a GPU volumetric multi-operation simulation timeline",
        given_gpu_volumetric_timeline_project,
    );
    reg.then(
        "GPU LRU checkpoint scrubbing records cache hits and monotonic stock volume restoration",
        then_slot!(simulation.playback.last_playback => verify_gpu_lru_checkpoint_scrub),
    );

    reg.given(
        "a B-axis rotary cylinder project around the Y axis",
        given_b_axis_rotary_project,
    );
    reg.given(
        "an oriented 45-degree Tri-Dexel rotary cylinder project",
        given_oriented_45_tridexel_rotary_project,
    );

    reg.given(
        "a stacked double-T-slot undercut project simulated in volumetric-3d",
        given_stacked_double_tslot_simulated,
    );
    reg.when(
        "I cast a vertical caliper ray through the stacked double-T-slot overhang",
        when_cast_vertical_ray_stacked_tslot,
    );
    reg.then_template(
        "the stacked double-T-slot caliper ray reports at least {min_cav:usize} internal air cavities",
        then_stacked_ray_min_cavities,
    );
    reg.given(
        "a GPU volumetric 3D rapid-and-gouge fault project",
        given_gpu_volumetric_rapid_and_gouge_project,
    );
    reg.then(
        "stock simulation reports both rapid-into-stock and target-model-gouge critical diagnostics",
        then_reports_rapid_and_gouge_critical,
    );
    reg.given(
        "an oriented 45-degree Tri-Dexel relieved-neck gouge project",
        given_oriented_45_relieved_neck_gouge_project,
    );
    reg.then(
        "stock simulation reports oriented rotary target-gouge and relieved-neck diagnostics",
        then_reports_oriented_rotary_gouge_and_neck,
    );

    reg.given_param(
        "a simulated {engine:UserSimEngine} stock preview project",
        given_simulated_stock_preview_project,
    );
    reg.when_param(
        "I generate the {shading:StockPreviewShadingKind} stock preview mesh",
        when_generate_stock_preview_mesh,
    );
    reg.then_param(
        "the {shading:StockPreviewShadingKind} stock preview mesh has positive triangles and invariant stock volume",
        then_stock_preview_mesh_verified,
    );
}

// ── Pure-STL GPU BVH rasterization ───────────────────────────────────────────────────────────────

fn given_pure_stl_box_facing_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let stl_bytes = box_stl_bytes(0.0, 0.0, 0.0, 40.0, 32.0, 12.0);
    // Load raw pure-triangle mesh (`extract_features: false`) so `doc.faces.is_empty() == true`
    // and `chip-sim` dispatches GPU BVH target rasterization (`rasterize_tridexel_target_mesh`
    // and `rasterize_heightfield_target_mesh`) directly through `chip-stock::gpu::bvh`!
    let doc = load_mesh_cad_document(
        "pure_stl_block.stl",
        &stl_bytes,
        &MeshImportOptions {
            extract_features: false,
            ..Default::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("load pure STL block failed: {e}")))?;
    let sha = compute_sha256_hex(&stl_bytes);

    let tool = flat_endmill("t_stl_bvh", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Pure STL GPU BVH");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_stl_box", "pure_stl_block.stl", &sha));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_stl_bvh", "STL BVH Setup", WorkOffsetSlot::G54);
    setup.stock = relative_box_stock_z(2.0, 2.0, 0.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new("op_stl_face", "Face STL", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Stock top is Z=0, STL part top is Z=-2.0 -> skim at Z=-1.5 mm leaves zero gouges!
    let mut tb = ToolpathBuilder::new("op_stl_face");
    tb.rapid_to(DVec3::new(-18.0, -12.0, 10.0));
    tb.linear_to(DVec3::new(-18.0, -12.0, -1.5), 300.0, MotionRole::Plunge);
    for row in 0..5 {
        let y = -12.0 + (row as f64) * 6.0;
        let x_end = if row % 2 == 0 { 18.0 } else { -18.0 };
        tb.linear_to(DVec3::new(x_end, y, -1.5), 800.0, MotionRole::Cut);
    }
    tb.rapid_to(DVec3::new(18.0, 12.0, 10.0));

    world.install_project(project);
    world.set_primary_model_bytes("pure_stl_block.stl", stl_bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_config.resolution_tier = Some(SimResolutionTier::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![("op_stl_face".to_string(), tb.finish())]);
    Ok(())
}

// ── GPU LRU checkpoint scrubbing ─────────────────────────────────────────────────────────────────

fn given_gpu_volumetric_timeline_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let t1 = flat_endmill("t_gpu_lru_1", 1, 8.0).build();
    let t2 = flat_endmill("t_gpu_lru_2", 2, 4.0).build();

    let mut project = ProjectDocument::new("GPU LRU Checkpoint Scrub");
    project.setups.clear();
    project.tools.push(t1);
    project.tools.push(t2);

    let mut setup = Setup::new("setup_gpu_lru", "GPU LRU Setup", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(48.0, 40.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op1 = Operation::new("op_lru_1", "Rough Face", OperationKind::Facing);
    op1.tool_id = Some(chip_tools::ToolId("t_gpu_lru_1".to_string()));
    let mut op2 = Operation::new("op_lru_2", "Pocket Step", OperationKind::Pocket2D);
    op2.tool_id = Some(chip_tools::ToolId("t_gpu_lru_2".to_string()));
    setup.operations.push(op1);
    setup.operations.push(op2);
    project.setups.push(setup);

    let mut tb1 = ToolpathBuilder::new("op_lru_1");
    tb1.rapid_to(DVec3::new(-18.0, -14.0, 10.0));
    tb1.linear_to(DVec3::new(-18.0, -14.0, -2.5), 300.0, MotionRole::Plunge);
    for row in 0..5 {
        let y = -14.0 + (row as f64) * 7.0;
        let x_end = if row % 2 == 0 { 18.0 } else { -18.0 };
        tb1.linear_to(DVec3::new(x_end, y, -2.5), 800.0, MotionRole::Cut);
    }
    tb1.rapid_to(DVec3::new(18.0, 14.0, 10.0));

    let mut tb2 = ToolpathBuilder::new("op_lru_2");
    tb2.rapid_to(DVec3::new(-10.0, -8.0, 10.0));
    tb2.linear_to(DVec3::new(-10.0, -8.0, -6.0), 250.0, MotionRole::Plunge);
    for row in 0..5 {
        let y = -8.0 + (row as f64) * 4.0;
        let x_end = if row % 2 == 0 { 10.0 } else { -10.0 };
        tb2.linear_to(DVec3::new(x_end, y, -6.0), 600.0, MotionRole::Cut);
    }
    tb2.rapid_to(DVec3::new(10.0, 8.0, 10.0));

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::TriDexel);
    world.cursor.sim_config.backend = Some(SimComputeBackendChoice::Gpu);
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![
        ("op_lru_1".to_string(), tb1.finish()),
        ("op_lru_2".to_string(), tb2.finish()),
    ]);
    Ok(())
}

define_multi_verifiers! {
    /// Verifies GPU LRU checkpoint scrub recorded >= 1 VRAM cache hit and monotonic mid volume.
    pub fn verify_gpu_lru_checkpoint_scrub(obs: &SimPlaybackObservation) {
        obs.gpu_checkpoint_cached >= 1 =>
            "expected >= 1 cached GPU checkpoint in LRU cache, got {}",
            obs.gpu_checkpoint_cached;
        obs.gpu_checkpoint_hits >= 1 =>
            "expected >= 1 GPU LRU checkpoint cache hit on repeated scrub, got {}",
            obs.gpu_checkpoint_hits;
        obs.gpu_mid_volume_mm3.is_finite()
            && obs.gpu_mid_volume_mm3 > obs.final_volume_mm3
            && obs.gpu_mid_volume_mm3 < obs.initial_volume_mm3 =>
            "expected GPU mid-scrub volume ({:.1}) strictly inside (final={:.1}, initial={:.1})",
            obs.gpu_mid_volume_mm3, obs.final_volume_mm3, obs.initial_volume_mm3;
    }
}

// ── B-axis (Y) rotary & 45° oriented Tri-Dexel rotary ────────────────────────────────────────────

fn given_b_axis_rotary_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text =
        build_parametric_plate_step("b_axis_part.step", [16.0, 38.0, 16.0], 0.0, &[], &[], false)?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("b_axis_part.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_b_axis", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("B-Axis Y Rotary");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_b_axis", "b_axis_part.step", &sha));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_b_axis", "B-Axis Setup", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(30.0),
        length: ParamLength::from_mm(44.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::YAxis,
        axis_letter_override: Some('B'),
        clearance_radial_offset: ParamLength::from_mm(10.0),
        chuck_length: ParamLength::from_mm(0.0),
        ..Default::default()
    };
    let mut op = Operation::new("op_b_axis", "B-Axis Rotary Cut", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Cut along Y at Z = 12.5 mm (outer stock R = 15 mm, target half-height = 8 mm -> zero gouge!)
    let mut tb = ToolpathBuilder::new("op_b_axis");
    tb.rapid_to(DVec3::new(0.0, -14.0, 24.0));
    tb.linear_to(DVec3::new(0.0, -14.0, 12.5), 300.0, MotionRole::Plunge);
    tb.rotary_linear_to(
        DVec3::new(0.0, 14.0, 12.5),
        180.0,
        600.0,
        13.0,
        MotionRole::Cut,
    );
    tb.rapid_to(DVec3::new(0.0, 14.0, 24.0));

    world.install_project(project);
    world.set_primary_model_bytes("b_axis_part.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_plan.cl_override = Some(vec![("op_b_axis".to_string(), tb.finish())]);
    Ok(())
}

fn given_oriented_45_tridexel_rotary_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text =
        build_parametric_plate_step("rot_td_45.step", [36.0, 14.0, 14.0], 0.0, &[], &[], false)?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("rot_td_45.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_rot_td_45", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Oriented 45 Tri-Dexel Rotary");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_rot_td45", "rot_td_45.step", &sha));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_rot_td45", "Tri-Dexel Rotary 45", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(30.0),
        length: ParamLength::from_mm(42.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::XAxis,
        axis_letter_override: Some('A'),
        clearance_radial_offset: ParamLength::from_mm(10.0),
        chuck_length: ParamLength::from_mm(0.0),
        ..Default::default()
    };
    let mut op = Operation::new("op_rot_td45", "Rotary 45 Flat", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Index to A = 45° and machine a flat facet across the cylindrical stock on Tri-Dexel (CPU + GPU).
    let mut tb = ToolpathBuilder::new("op_rot_td45");
    tb.rotary_index_to(45.0, true, None);
    tb.rapid_to(DVec3::new(-14.0, 0.0, 22.0));
    tb.linear_to(DVec3::new(-14.0, 0.0, 12.0), 300.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(14.0, 0.0, 12.0), 700.0, MotionRole::Cut);
    tb.rotary_linear_to(
        DVec3::new(-14.0, 0.0, 12.0),
        270.0,
        600.0,
        12.5,
        MotionRole::Cut,
    );
    tb.rapid_to(DVec3::new(-14.0, 0.0, 22.0));

    world.install_project(project);
    world.set_primary_model_bytes("rot_td_45.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![("op_rot_td45".to_string(), tb.finish())]);
    Ok(())
}

// ── Stacked double-T-slot multi-span dexel undercut ──────────────────────────────────────────────

fn given_stacked_double_tslot_simulated(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let tool = slot_mill("t_double_slot", 1, 14.0, 2.5, 4.0, 22.0);
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Stacked Double T-Slot");
    project.setups.clear();
    project.tools.push(tool);

    let mut sk = SketchLayer::new(
        "sk_double_tslot",
        "Double T-Slot Line",
        "setup_double_tslot",
    );
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_double_tslot".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_double_tslot".to_string(),
        name: "Through T-Slot Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-22.0, 0.0),
            DVec2::new(22.0, 0.0),
        ])),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_double_tslot",
        "Double T-Slot Setup",
        WorkOffsetSlot::G54,
    );
    setup.stock = fixed_box_stock(44.0, 40.0, 22.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    // Two real OpenEnd T-slot undercut operations at Z in [-7..-4] and Z in [-15..-12], leaving
    // three solid Z spans (`[0..-4]`, `[-7..-12]`, `[-15..-22]`) and two stacked air cavities
    // along the undercut wing (`y = 5.5 mm`) across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`).
    for (op_id, op_name, bottom_z) in [
        ("op_double_tslot_top", "Upper T-Slot", -7.0),
        ("op_double_tslot_bot", "Lower T-Slot", -15.0),
    ] {
        let mut op = Operation::new(op_id, op_name, OperationKind::SlotUndercut);
        op.tool_id = Some(tool_id.clone());
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_double_tslot".to_string(),
            entity_id: "ent_double_tslot".to_string(),
            reverse: false,
            side_flip: false,
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
        op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
            mode: SlotUndercutMode::TSlot,
            preset: SlotUndercutPreset::Custom,
            slot_width: ParamLength::from_mm(16.0),
            throat_width: ParamLength::from_mm(7.0),
            slot_height: ParamLength::from_mm(3.0),
            radial_stepover: ParamLength::from_mm(2.0),
            axial_stepdown: ParamLength::from_mm(2.0),
            finish_allowance: ParamLength::from_mm(0.0),
            entry_mode: UndercutEntryMode::OpenEnd,
            entry_extension: ParamLength::from_mm(8.0),
            ..Default::default()
        }));
        setup.operations.push(op);
    }
    project.setups.push(setup);

    let cad_doc = chip_cad::CadDocument::empty();
    world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: &cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: None,
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    })?;

    let mut req = DriverSimSetupRequest::new(
        &project,
        0,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        None,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req.backend_choice = Some(SimComputeBackendChoice::Cpu);
    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();

    world.install_project(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.driver_sim_results.push(sim);
    world.simulation.rotary_preview.stacked_ray_wing_y_mm = 5.5;
    Ok(())
}

fn when_cast_vertical_ray_stacked_tslot(world: &mut BddWorld) -> Result<(), StepError> {
    let wing_y = world.simulation.rotary_preview.stacked_ray_wing_y_mm;
    let setup_idx = world.active_setup_idx;
    let probe = StockCaliperProbe::Ray {
        origin_wcs: [0.0, wing_y, 10.0],
        dir_wcs: [0.0, 0.0, -1.0],
    };
    let report = require_ok!(
        world.query_with_driver(|drv, env| drv.probe_simulated_stock(env, setup_idx, probe))?,
        "stacked double-T-slot caliper ray probe failed"
    );
    world.measurement_queries.last_stock_caliper = Some(report);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies ray probe detected at least `min_cav` distinct internal air cavities.
    pub fn verify_stacked_ray_cavities(report: &StockCaliperReport, min_cav: usize) =>
        matches!(report, StockCaliperReport::Ray(r) if r.cavities.len() >= min_cav),
        "expected >= {min_cav} internal air cavities on stacked double-T-slot ray, got {report:?}";
}

fn then_stacked_ray_min_cavities(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    let min_cav = args.usize("min_cav")?;
    let report = require_state!(world.measurement_queries.last_stock_caliper.as_ref());
    verify_stacked_ray_cavities(report, min_cav)
}

// ── GPU volumetric violation batch & oriented 45° relieved-neck rotary fault ─────────────────────

fn given_gpu_volumetric_rapid_and_gouge_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "gpu_fault_plate.step",
        [36.0, 30.0, 12.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("gpu_fault_plate.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_gpu_fault", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("GPU Rapid and Gouge Fault");
    project.setups.clear();
    project.models.push(ModelEntry::new(
        "model_gpu_fault",
        "gpu_fault_plate.step",
        &sha,
    ));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_gpu_fault", "GPU Fault Setup", WorkOffsetSlot::G54);
    setup.stock = relative_box_stock_z(3.0, 1.5, 0.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new("op_gpu_fault", "GPU Rapid Gouge", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // 1. Rapid directly into stock at Z = -1.0 mm (triggers RapidIntoStock on GPU).
    // 2. Plunge & cut through target plate at Z = -4.5 mm (triggers TargetModelGouge on GPU).
    let mut tb = ToolpathBuilder::new("op_gpu_fault");
    tb.rapid_to(DVec3::new(-14.0, -6.0, 10.0));
    tb.rapid_to(DVec3::new(-14.0, -6.0, -1.0));
    tb.rapid_to(DVec3::new(-4.0, -6.0, -1.0));
    tb.linear_to(DVec3::new(-4.0, 0.0, -4.5), 300.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(10.0, 0.0, -4.5), 700.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(10.0, 0.0, 10.0));

    world.install_project(project);
    world.set_primary_model_bytes("gpu_fault_plate.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![("op_gpu_fault".to_string(), tb.finish())]);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies `diagnostics` contains both critical `RapidIntoStock` and `TargetModelGouge`.
    pub fn verify_rapid_and_gouge_critical(diagnostics: &[SimDiagnostic]) =>
        diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::RapidIntoStock && d.severity == SimSeverity::CriticalError
        }) && diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::TargetModelGouge && d.severity == SimSeverity::CriticalError
        }),
        "expected both critical RapidIntoStock and TargetModelGouge, got {:?}",
        diagnostics
            .iter()
            .map(|d| (d.kind, d.severity, d.max_excess_mm))
            .collect::<Vec<_>>();
}

fn then_reports_rapid_and_gouge_critical(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    verify_rapid_and_gouge_critical(&sim.diagnostics)
}

fn given_oriented_45_relieved_neck_gouge_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "rot_neck_gouge.step",
        [34.0, 14.0, 14.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("rot_neck_gouge.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    // Relieved-neck T-slot cutter (head D=12, head H=3, neck D=5, neck L=12, stickout=26).
    let tool = slot_mill("t_rot_neck", 1, 12.0, 3.0, 5.0, 26.0);
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Oriented 45 Relieved-Neck Gouge");
    project.setups.clear();
    project.models.push(ModelEntry::new(
        "model_rot_neck",
        "rot_neck_gouge.step",
        &sha,
    ));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_rot_neck", "Rotary Neck Setup", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(32.0),
        length: ParamLength::from_mm(42.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::XAxis,
        axis_letter_override: Some('A'),
        clearance_radial_offset: ParamLength::from_mm(10.0),
        chuck_length: ParamLength::from_mm(0.0),
        ..Default::default()
    };
    let mut op = Operation::new(
        "op_rot_neck",
        "Oriented Rotary Neck Cut",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Index to A = 45° and drive the T-slot cutter deep (Z = 4.0 mm, below target bar & burying
    // the relieved neck in upper uncut cylinder stock at R = 16 mm!).
    let mut tb = ToolpathBuilder::new("op_rot_neck");
    tb.rotary_index_to(45.0, true, None);
    tb.rapid_to(DVec3::new(-24.0, 0.0, 22.0));
    tb.linear_to(DVec3::new(-24.0, 0.0, 4.0), 300.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(14.0, 0.0, 4.0), 600.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(14.0, 0.0, 22.0));

    world.install_project(project);
    world.set_primary_model_bytes("rot_neck_gouge.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(vec![("op_rot_neck".to_string(), tb.finish())]);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies oriented 45° Tri-Dexel rotary detected a critical `TargetModelGouge` and
    /// neck/flute interference diagnostic.
    pub fn verify_oriented_rotary_gouge_and_neck(diagnostics: &[SimDiagnostic]) =>
        diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::TargetModelGouge && d.severity == SimSeverity::CriticalError
        }) && diagnostics.iter().any(|d| {
            matches!(
                d.kind,
                SimIssueKind::FluteLengthExceeded | SimIssueKind::HolderCollision
            )
        }),
        "expected oriented rotary TargetModelGouge + FluteLengthExceeded/HolderCollision, got {:?}",
        diagnostics
            .iter()
            .map(|d| (d.kind, d.severity, d.max_excess_mm))
            .collect::<Vec<_>>();
}

fn then_reports_oriented_rotary_gouge_and_neck(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    verify_oriented_rotary_gouge_and_neck(&sim.diagnostics)
}

// ── Stock preview shading modes across all 3 engines ─────────────────────────────────────────────

fn given_simulated_stock_preview_project(
    world: &mut BddWorld,
    engine: UserSimEngine,
) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "preview_part.step",
        [36.0, 30.0, 12.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("preview_part.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_prev_flat", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Stock Preview Modes");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_prev", "preview_part.step", &sha));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_prev", "Preview Setup", WorkOffsetSlot::G54);
    let cl = if engine == UserSimEngine::Rotary4Axis {
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(32.0),
            length: ParamLength::from_mm(42.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            },
        };
        setup.rotary = RotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis: RotaryAxisKind::XAxis,
            axis_letter_override: Some('A'),
            clearance_radial_offset: ParamLength::from_mm(10.0),
            chuck_length: ParamLength::from_mm(0.0),
            ..Default::default()
        };
        let mut op = Operation::new("op_prev_rot", "Preview Rotary", OperationKind::Facing);
        op.tool_id = Some(tool_id);
        setup.operations.push(op);

        let mut tb = ToolpathBuilder::new("op_prev_rot");
        tb.rapid_to(DVec3::new(-12.0, 0.0, 22.0));
        tb.linear_to(DVec3::new(-12.0, 0.0, 13.0), 300.0, MotionRole::Plunge);
        tb.rotary_linear_to(
            DVec3::new(12.0, 0.0, 13.0),
            360.0,
            600.0,
            13.0,
            MotionRole::Cut,
        );
        tb.rapid_to(DVec3::new(12.0, 0.0, 22.0));
        vec![("op_prev_rot".to_string(), tb.finish())]
    } else {
        setup.stock = relative_box_stock_z(2.0, 2.0, 0.0, 14.0);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let mut op = Operation::new("op_prev_face", "Preview Face", OperationKind::Facing);
        op.tool_id = Some(tool_id);
        setup.operations.push(op);

        let mut tb = ToolpathBuilder::new("op_prev_face");
        tb.rapid_to(DVec3::new(-16.0, -10.0, 10.0));
        tb.linear_to(DVec3::new(-16.0, -10.0, -1.5), 300.0, MotionRole::Plunge);
        for row in 0..4 {
            let y = -10.0 + (row as f64) * 6.5;
            let x_end = if row % 2 == 0 { 16.0 } else { -16.0 };
            tb.linear_to(DVec3::new(x_end, y, -1.5), 700.0, MotionRole::Cut);
        }
        tb.rapid_to(DVec3::new(-16.0, 9.5, 10.0));
        vec![("op_prev_face".to_string(), tb.finish())]
    };
    project.setups.push(setup);

    world.install_project(project);
    world.set_primary_model_bytes("preview_part.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(engine.to_sim_engine_kind());
    world.cursor.sim_config.backend = Some(SimComputeBackendChoice::Cpu);
    world.cursor.sim_config.resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.cl_override = Some(cl);
    world.simulation.rotary_preview.last_preview_obs = None;
    Ok(())
}

fn when_generate_stock_preview_mesh(
    world: &mut BddWorld,
    shading: StockPreviewShadingKind,
) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let cad_doc = require_state!(world.cad_doc.as_ref()).clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::with_defaults(
        &project,
        world.active_setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
    );
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);
    crate::builders::world_context::apply_user_sim_config_to_request(
        &world.cursor.sim_config,
        &mut req,
    );

    let obs = world.driver.generate_stock_preview_mesh(req, shading)?;
    world.mark_driver_exercised();
    world.simulation.rotary_preview.last_preview_obs = Some(obs);
    Ok(())
}

define_multi_verifiers! {
    /// Verifies preview mesh generated positive vertices/triangles and preserved stock volume.
    pub fn verify_stock_preview_shading_obs(obs: &SimPreviewShadingObservation) {
        obs.vertex_count > 0 && obs.triangle_count > 0 =>
            "expected positive preview mesh geometry, got verts={} tris={}",
            obs.vertex_count, obs.triangle_count;
        obs.distinct_color_count >= 1 =>
            "expected >= 1 distinct mesh color, got {}", obs.distinct_color_count;
        obs.metrology_invariant && obs.volume_delta_mm3 <= 1e-6 =>
            "expected metrology-invariant preview mesh, got invariant={} delta={}",
            obs.metrology_invariant, obs.volume_delta_mm3;
    }
}

fn then_stock_preview_mesh_verified(
    world: &mut BddWorld,
    _shading: StockPreviewShadingKind,
) -> Result<(), StepError> {
    let obs = require_state!(world.simulation.rotary_preview.last_preview_obs.as_ref());
    verify_stock_preview_shading_obs(obs)
}
