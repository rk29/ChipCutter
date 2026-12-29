//! Phase 54 (`p54-m5`) Interactive Simulated Stock Caliper step definitions for
//! `behavior/simulation/interactive_stock_caliper.feature`.
//!
//! Every probing action routes exclusively through `world.driver.probe_simulated_stock(...)`,
//! and every `Then` verifier asserts quantitative bounds recorded to `world.value_log`.

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, ChamferTraceMode, ChamferTraceParams, Contour2DParams, GeometrySelectionItem,
    HeightReference, HeightSpec, Operation, OperationKind, SlotUndercutMode, SlotUndercutParams,
    SlotUndercutPreset, StockConfig, StrategyParams, TabPlacementMode, TabProfileKind,
    UndercutEntryMode, WcsOriginMode,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_sim::{
    SimEngineKind, SimResolution, SimVerificationConfig, StockCaliperProbe, StockCaliperReport,
    chip_stock::RotaryUZoneSpec,
};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::{build_parametric_plate_step, build_pocketed_plate_step, open_polyline},
        tools::{chamfer_mill, flat_endmill, slot_mill},
    },
    context::{ModelArchetype, ModelFeatures, ModelFormat, OpTag},
    driver::{DriverGenerateRequest, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::{
        measurement_quant_stats::{QuantCmp, assert_quant_between, assert_quant_metric},
        params::StockCaliperFault,
    },
    template::StepArgs,
    world::BddWorld,
};

/// Registers all Interactive Simulated Stock Caliper steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Given models & operations
    reg.given_template(
        "a prismatic-pocket-block 3D model with pocket depth {depth:VarNum} mm",
        given_prismatic_pocket_block_with_depth,
    );
    reg.given_template(
        "a t-slot-block 3D model with undercut slot height {height:VarNum} mm",
        given_tslot_block_with_slot_height,
    );
    reg.given(
        "a slot-undercut operation with a t-slot cutter",
        given_slot_undercut_op_with_tslot_cutter,
    );
    reg.given_template(
        "a 2d-contour operation with a flat-endmill cutter and holding tabs of height {height:VarNum} mm",
        given_2d_contour_with_holding_tabs,
    );
    reg.given("a flat-plaque 3D model", given_flat_plaque_model);
    reg.given_template(
        "an engraving operation with a v-bit cutter at depth {depth:VarNum} mm",
        given_engraving_vbit_at_depth,
    );
    reg.given(
        "setup stock simulation has completed",
        given_setup_stock_sim_completed,
    );

    // When stock caliper probes
    reg.when(
        "I probe the simulated stock surface at the pocket floor center",
        when_probe_stock_surface_at_pocket_center,
    );
    reg.when(
        "I cast a vertical caliper ray through the simulated T-slot overhang",
        when_cast_vertical_ray_through_tslot,
    );
    reg.when(
        "I measure holding-tab bridges on the simulated stock",
        when_measure_holding_tab_bridges,
    );
    reg.when(
        "I measure the simulated groove cross-section width",
        when_measure_groove_cross_section,
    );
    reg.when(
        "I measure rotary axial zones on the simulated cylindrical stock",
        when_measure_rotary_axial_zones,
    );
    reg.when_param(
        "I submit an invalid {fault:StockCaliperFault} stock caliper query",
        when_submit_invalid_stock_caliper_query,
    );

    // Then quantitative assertions
    reg.then_template(
        "I expect that probed stock cut depth is between {low:VarNum} and {high:VarNum} mm",
        then_probed_cut_depth_between,
    );
    reg.then_template(
        "I expect that probed stock target deviation is between {low:VarNum} and {high:VarNum} mm",
        then_probed_target_deviation_between,
    );
    reg.then_template(
        "I expect that probed stock solid span count is >= {min:usize}",
        then_probed_span_count_ge,
    );
    reg.then_template(
        "I expect that probed stock undercut cavity height is between {low:VarNum} and {high:VarNum} mm",
        then_probed_undercut_cavity_height_between,
    );
    reg.then_template(
        "I expect that measured tab bridge height is between {low:VarNum} and {high:VarNum} mm",
        then_measured_tab_bridge_height_between,
    );
    reg.then_template(
        "I expect that measured adjacent kerf clearance reaches the stock bottom within {tol:VarNum} mm",
        then_measured_kerf_reaches_bottom_within,
    );
    reg.then(
        "I expect that measured groove top width is > measured groove bottom width",
        then_measured_groove_top_gt_bottom,
    );
    reg.then_template(
        "I expect that measured groove depth is between {low:VarNum} and {high:VarNum} mm",
        then_measured_groove_depth_between,
    );
    reg.then(
        "I expect that measured rotary stub minimum radius is > measured rotary machined maximum radius",
        then_rotary_stub_min_gt_machined_max,
    );
    reg.then_param(
        "the stock caliper query is rejected with a {fault:StockCaliperFault} error",
        then_stock_caliper_query_rejected,
    );
}

// ── Given builders ───────────────────────────────────────────────────────────────────────────────

fn given_prismatic_pocket_block_with_depth(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let pocket_depth = args.var_num("depth")?;
    world.reset_contextual_project();

    let lx = 60.0;
    let ly = 48.0;
    let lz = (pocket_depth + 10.0).max(14.0);
    let margin = 10.0;
    let file_name = "prismatic_pocket_block.step";
    let step = build_pocketed_plate_step(lx, ly, lz, margin, pocket_depth)?;
    let bytes = step.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load prismatic pocket block STEP: {e}")))?;

    let sha = compute_sha256_hex(&bytes);
    let mut project = world.edit_contextual_project();
    project
        .models
        .push(ModelEntry::new("model_prismatic_pocket", file_name, &sha));

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::PocketedPlate),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.pocket_margin_mm = Some(margin);
    features.pocket_floor_z_mm = Some(lz - pocket_depth);
    features.pocket_depth_mm = Some(pocket_depth);
    features.pocket_bounds_xy = Some((
        DVec2::new(margin, margin),
        DVec2::new(lx - margin, ly - margin),
    ));

    drop(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_prismatic_pocket".to_string());
    world.cursor.model_features = Some(features);
    Ok(())
}

fn given_tslot_block_with_slot_height(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let slot_height = args.var_num("height")?;
    world.reset_contextual_project();

    let lx = 50.0;
    let ly = 40.0;
    let lz = 18.0;
    let file_name = "t_slot_block.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load T-slot block STEP: {e}")))?;

    let sha = compute_sha256_hex(&bytes);
    let mut project = world.edit_contextual_project();
    project
        .models
        .push(ModelEntry::new("model_tslot_block", file_name, &sha));

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::OverhangingRoof),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    // Store [slot_width, throat_width, base_floor_h, roof_bot_z, lz] for T-slot probe
    let throat_w = 10.0;
    let slot_w = 16.0;
    let bottom_depth = 5.0 + slot_height;
    let base_h = (lz - bottom_depth).max(3.0);
    let roof_bot_z = base_h + slot_height;
    features.overhang_roof_spec = Some([slot_w, throat_w, base_h, roof_bot_z, lz]);

    drop(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_tslot_block".to_string());
    world.cursor.model_features = Some(features);
    Ok(())
}

fn given_slot_undercut_op_with_tslot_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let [slot_width, throat_width, base_h, roof_bot_z, lz] = features
        .overhang_roof_spec
        .ok_or_else(|| StepError::MissingState("overhang_roof_spec".into()))?;
    let slot_height = (roof_bot_z - base_h).max(1.0);
    let bottom_depth = lz - base_h;
    let head_thickness = (slot_height * 0.65).clamp(1.5, 2.5);
    let tool = slot_mill("p54_tslot_12mm", 2, 12.0, head_thickness, 4.0, 22.0);
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let lx = features.size_mm.x;
    let half_x = 0.5 * lx;

    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup_id = project.setups[setup_idx].id.clone();

    let mut sk = SketchLayer::new("sk_p54_tslot", "T-Slot Centerline", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_tslot_center".to_string(),
        name: "Through T-Slot Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, 0.0),
            DVec2::new(half_x, 0.0),
        ])),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let setup = &mut project.setups[setup_idx];
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_tslot_{}", op_idx + 1),
        "T-Slot Undercut",
        OperationKind::SlotUndercut,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p54_tslot".to_string(),
        entity_id: "e_tslot_center".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bottom_depth);
    op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
        mode: SlotUndercutMode::TSlot,
        preset: SlotUndercutPreset::Custom,
        slot_width: ParamLength::from_mm(slot_width),
        throat_width: ParamLength::from_mm(throat_width),
        slot_height: ParamLength::from_mm(slot_height),
        radial_stepover: ParamLength::from_mm(1.5),
        axial_stepdown: ParamLength::from_mm((head_thickness * 0.85).max(1.0)),
        finish_allowance: ParamLength::from_mm(0.0),
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        ..Default::default()
    }));
    setup.operations.push(op);

    drop(project);
    world.cursor.active_op_idx = Some(op_idx);
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::TriDexel);
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Fine);
    Ok(())
}

fn given_2d_contour_with_holding_tabs(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tab_height = args.var_num("height")?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let tool_d = 6.0;
    let tool = flat_endmill("p54_tab_flat", 1, tool_d)
        .flute_length(24.0)
        .stickout(32.0)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let bot_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z < -0.99))
        .ok_or_else(|| StepError::Execution("missing bottom planar face for contour".into()))?;
    let loop_id = bot_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom planar face has no outer_loop".into()))?;
    let loop_binding = doc
        .bind_loop(loop_id)
        .ok_or_else(|| StepError::Execution("bind outer bottom loop".into()))?;

    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup = &mut project.setups[setup_idx];
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(10.0),
        side_neg_x: ParamLength::from_mm(10.0),
        side_pos_y: ParamLength::from_mm(10.0),
        side_neg_y: ParamLength::from_mm(10.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    drop(project);
    let setup_rep = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| StepError::Execution(format!("resolve setup for contour tabs: {e}")))?;
    let part_bottom_z = setup_rep.model_aabb_min_wcs[2];

    let mut setup = world.edit_setup_doc(setup_idx)?;

    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_tabs_{}", op_idx + 1),
        "Outer Contour With Tabs",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::ClosedLoop {
        binding: loop_binding,
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Contour2D(Contour2DParams { tabs, .. }) = op.strategy_mut() {
        tabs.enabled = true;
        tabs.placement = TabPlacementMode::Automatic {
            count: 4,
            by_spacing: false,
            target_spacing: ParamLength::from_mm(40.0),
        };
        tabs.profile = TabProfileKind::Rectangular;
        tabs.width = ParamLength::from_mm(8.0);
        tabs.height = ParamLength::from_mm(tab_height);
    }
    setup.operations.push(op);

    drop(setup);
    world.cursor.active_op_idx = Some(op_idx);
    world.cursor.tag_op(OpTag::OuterContour, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tab_height_mm = Some(tab_height);
    params.part_bottom_z_wcs = Some(part_bottom_z);
    params.tool_radius_mm = Some(0.5 * tool_d);
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Fine);
    Ok(())
}

fn given_flat_plaque_model(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let lx = 80.0;
    let ly = 50.0;
    let lz = 12.0;
    let file_name = "flat_plaque.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load flat plaque STEP: {e}")))?;

    let sha = compute_sha256_hex(&bytes);
    let mut project = world.edit_contextual_project();
    project
        .models
        .push(ModelEntry::new("model_flat_plaque", file_name, &sha));

    let features = ModelFeatures::from_bounds(
        None,
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    drop(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_flat_plaque".to_string());
    world.cursor.model_features = Some(features);
    Ok(())
}

fn given_engraving_vbit_at_depth(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let groove_depth = args.var_num("depth")?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let tool = chamfer_mill("p54_vbit_90", 3, 12.0, 90.0)
        .stickout(28.0)
        .overall_length(55.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let setup_id = setup.id.clone();

    let mut sk = SketchLayer::new("sk_groove", "Groove Line", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_groove_line".to_string(),
        name: "Center Groove".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-28.0, 0.0),
            DVec2::new(28.0, 0.0),
        ])),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let op_idx = project.setups[setup_idx].operations.len();
    let mut op = Operation::new(
        format!("op_engrave_{}", op_idx + 1),
        "V-Bit Groove Engraving",
        OperationKind::ChamferTrace,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_groove".to_string(),
        entity_id: "ent_groove_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -groove_depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.strategy = Some(StrategyParams::ChamferTrace(ChamferTraceParams {
        mode: ChamferTraceMode::CurveTrace,
        trace_axial_offset: ParamLength::from_mm(0.0),
        ..ChamferTraceParams::default()
    }));
    project.setups[setup_idx].operations.push(op);

    drop(project);
    world.cursor.active_op_idx = Some(op_idx);
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Fine);
    Ok(())
}

fn given_setup_stock_sim_completed(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::new(
        &project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Fine,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);

    let mut sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    world.replace_sim_result(sim.full_result.take());
    world.driver_sim_results = vec![sim];
    Ok(())
}

// ── When stock caliper probes ────────────────────────────────────────────────────────────────────

fn run_stock_probe_and_store(
    world: &mut BddWorld,
    setup_idx: usize,
    probe: StockCaliperProbe,
) -> Result<(), StepError> {
    let outcome =
        world.query_with_driver(|drv, env| drv.probe_simulated_stock(env, setup_idx, probe))?;
    match outcome {
        Ok(rep) => {
            world.measurement_queries.last_stock_caliper = Some(rep);
            world.measurement_queries.last_query_error = None;
            Ok(())
        }
        Err(err) => Err(StepError::Assertion(format!(
            "probe_simulated_stock failed [{}]: {err}",
            err.error_code()
        ))),
    }
}

fn when_probe_stock_surface_at_pocket_center(world: &mut BddWorld) -> Result<(), StepError> {
    let depth = world
        .cursor
        .model_features
        .as_ref()
        .and_then(|f| f.pocket_depth_mm)
        .unwrap_or(3.0);
    run_stock_probe_and_store(
        world,
        world.active_setup_idx,
        StockCaliperProbe::Point {
            point_wcs: [0.0, 0.0, -depth],
        },
    )
}

fn when_cast_vertical_ray_through_tslot(world: &mut BddWorld) -> Result<(), StepError> {
    let [slot_width, throat_width, _base_h, _roof_bot_z, _lz] = world
        .cursor
        .model_features
        .as_ref()
        .and_then(|f| f.overhang_roof_spec)
        .ok_or_else(|| StepError::MissingState("overhang_roof_spec".into()))?;
    let wing_y = 0.25 * (throat_width + slot_width);
    run_stock_probe_and_store(
        world,
        world.active_setup_idx,
        StockCaliperProbe::Ray {
            origin_wcs: [0.0, wing_y, 10.0],
            dir_wcs: [0.0, 0.0, -1.0],
        },
    )
}

fn when_measure_holding_tab_bridges(world: &mut BddWorld) -> Result<(), StepError> {
    run_stock_probe_and_store(world, world.active_setup_idx, StockCaliperProbe::VerifyTabs)
}

fn when_measure_groove_cross_section(world: &mut BddWorld) -> Result<(), StepError> {
    run_stock_probe_and_store(
        world,
        world.active_setup_idx,
        StockCaliperProbe::GrooveSection {
            start_xy_wcs: [0.0, -14.0],
            end_xy_wcs: [0.0, 14.0],
            z_ref_wcs: 0.0,
        },
    )
}

fn when_measure_rotary_axial_zones(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let setup_rep = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| {
            StepError::Execution(format!("query_setup_inspection for rotary zones: {e}"))
        })?;
    let rot = setup_rep
        .rotary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("SetupInspectionReport.rotary".into()))?;
    let model_u_min = setup_rep.model_aabb_min_wcs[0];
    let model_u_max = setup_rep.model_aabb_max_wcs[0];
    let left_stub = model_u_min - rot.stock_u_min;
    let right_stub = rot.stock_u_max - model_u_max;
    let stub_zone = if right_stub >= left_stub {
        RotaryUZoneSpec {
            u_min_mm: model_u_max + 0.45 * right_stub,
            u_max_mm: rot.stock_u_max - 1.0,
        }
    } else {
        RotaryUZoneSpec {
            u_min_mm: rot.stock_u_min + 1.0,
            u_max_mm: model_u_min - 0.45 * left_stub,
        }
    };
    let machined_zone = RotaryUZoneSpec {
        u_min_mm: model_u_min + 4.0,
        u_max_mm: model_u_max - 4.0,
    };
    run_stock_probe_and_store(
        world,
        setup_idx,
        StockCaliperProbe::RotaryUZones {
            zones: vec![stub_zone, machined_zone],
            tolerance_mm: 0.05,
        },
    )
}

fn when_submit_invalid_stock_caliper_query(
    world: &mut BddWorld,
    fault: StockCaliperFault,
) -> Result<(), StepError> {
    if fault == StockCaliperFault::ZeroLengthRay && !world.has_any_simulated_setup() {
        // Zero-length-ray isolates invalid probe geometry on a simulated setup.
        let cad_doc = world
            .cad_doc
            .clone()
            .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
        let model_bytes = world.primary_model_bytes.clone();
        let model_ref = model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let mut project = world
            .take_project_doc()
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let gen_out = world.driver.generate_project(DriverGenerateRequest {
            project: &mut project,
            cad_doc: &cad_doc,
            cad_revision: world.cad_revision,
            cache: &mut world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            setup_filter: None,
            op_filter: None,
        })?;
        world.install_project(project);
        if !gen_out.errors.is_empty() {
            return Err(StepError::Execution(format!(
                "generate before zero-length-ray fault failed: {:?}",
                gen_out.errors
            )));
        }
        given_setup_stock_sim_completed(world)?;
    }

    let (setup_idx, probe) = match fault {
        StockCaliperFault::UnsimulatedSetup => (
            0,
            StockCaliperProbe::Point {
                point_wcs: [0.0, 0.0, 0.0],
            },
        ),
        StockCaliperFault::ZeroLengthRay => (
            0,
            StockCaliperProbe::Ray {
                origin_wcs: [0.0, 0.0, 5.0],
                dir_wcs: [0.0, 0.0, 0.0],
            },
        ),
        StockCaliperFault::OutOfRangeSetupIndex => (
            99,
            StockCaliperProbe::Point {
                point_wcs: [0.0, 0.0, 0.0],
            },
        ),
    };

    let outcome =
        world.query_with_driver(|drv, env| drv.probe_simulated_stock(env, setup_idx, probe))?;
    match outcome {
        Ok(rep) => {
            world.measurement_queries.last_stock_caliper = Some(rep);
            world.measurement_queries.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("stock_caliper.rejected_code", qerr.error_code());
            world.measurement_queries.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

// ── Quantitative Then verifiers ──────────────────────────────────────────────────────────────────

fn then_probed_cut_depth_between(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let cut_depth = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::Point(p)) => p.cut_depth_mm.ok_or_else(|| {
            StepError::Assertion("point stock caliper reported None cut_depth_mm".into())
        })?,
        other => {
            return Err(StepError::Assertion(format!(
                "expected Point stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_between(
        world,
        "caliper.point.cut_depth_mm",
        cut_depth,
        low,
        high,
        "mm",
    )
}

fn then_probed_target_deviation_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let dev = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::Point(p)) => p.target_deviation_mm.ok_or_else(|| {
            StepError::Assertion("point stock caliper reported None target_deviation_mm".into())
        })?,
        other => {
            return Err(StepError::Assertion(format!(
                "expected Point stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_between(
        world,
        "caliper.point.target_deviation_mm",
        dev,
        low,
        high,
        "mm",
    )
}

fn then_probed_span_count_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min_spans: usize = args.usize("min")?;
    let span_count = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::Ray(r)) => r.span_count,
        other => {
            return Err(StepError::Assertion(format!(
                "expected Ray stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_metric(
        world,
        "caliper.ray.span_count",
        span_count as f64,
        QuantCmp::Ge,
        min_spans as f64,
        "",
    )
}

fn then_probed_undercut_cavity_height_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let cavity_h = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::Ray(r)) => r.max_cavity_height_mm.ok_or_else(|| {
            StepError::Assertion("ray caliper reported no internal undercut cavity".into())
        })?,
        other => {
            return Err(StepError::Assertion(format!(
                "expected Ray stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_between(
        world,
        "caliper.ray.max_cavity_height_mm",
        cavity_h,
        low,
        high,
        "mm",
    )
}

fn then_measured_tab_bridge_height_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let (total, mean_h) = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::VerifyTabs(tv)) => (tv.total_tabs, tv.mean_bridge_height_mm),
        other => {
            return Err(StepError::Assertion(format!(
                "expected VerifyTabs stock caliper report, got {other:?}"
            )));
        }
    };
    if total == 0 {
        return Err(StepError::Assertion(
            "VerifyTabs reported 0 tabs to measure".into(),
        ));
    }
    assert_quant_between(
        world,
        "caliper.tabs.mean_bridge_height_mm",
        mean_h,
        low,
        high,
        "mm",
    )
}

fn then_measured_kerf_reaches_bottom_within(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let tol = args.var_num("tol")?;
    let max_clr = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::VerifyTabs(tv)) => tv.max_kerf_bottom_clearance_mm,
        other => {
            return Err(StepError::Assertion(format!(
                "expected VerifyTabs stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_metric(
        world,
        "caliper.tabs.max_kerf_bottom_clearance_mm",
        max_clr,
        QuantCmp::Le,
        tol,
        "mm",
    )
}

fn then_measured_groove_top_gt_bottom(world: &mut BddWorld) -> Result<(), StepError> {
    let (top_w, bot_w) = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::GrooveSection(g)) => (g.top_width_mm, g.bottom_width_mm),
        other => {
            return Err(StepError::Assertion(format!(
                "expected GrooveSection stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_metric(
        world,
        "caliper.groove.top_width_mm",
        top_w,
        QuantCmp::Gt,
        bot_w,
        "mm",
    )
}

fn then_measured_groove_depth_between(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let low = args.var_num("low")?;
    let high = args.var_num("high")?;
    let depth = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::GrooveSection(g)) => g.groove_depth_mm,
        other => {
            return Err(StepError::Assertion(format!(
                "expected GrooveSection stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_between(world, "caliper.groove.depth_mm", depth, low, high, "mm")
}

fn then_rotary_stub_min_gt_machined_max(world: &mut BddWorld) -> Result<(), StepError> {
    let (stub_min_r, machined_max_r) = match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::RotaryUZones(rz)) => {
            if rz.zones.len() < 2 {
                return Err(StepError::Assertion(format!(
                    "expected >= 2 rotary axial zones (stub & machined), got {}",
                    rz.zones.len()
                )));
            }
            (rz.zones[0].min_radius_mm, rz.zones[1].max_radius_mm)
        }
        other => {
            return Err(StepError::Assertion(format!(
                "expected RotaryUZones stock caliper report, got {other:?}"
            )));
        }
    };
    assert_quant_metric(
        world,
        "caliper.rotary.stub_min_radius_mm",
        stub_min_r,
        QuantCmp::Gt,
        machined_max_r,
        "mm",
    )
}

fn then_stock_caliper_query_rejected(
    world: &mut BddWorld,
    fault: StockCaliperFault,
) -> Result<(), StepError> {
    let expected = fault.expected_error_code();
    let (actual, detail) = {
        let err = world
            .measurement_queries
            .last_query_error
            .as_ref()
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "expected stock caliper query rejection `{expected}`, but query succeeded"
                ))
            })?;
        (err.error_code(), err.to_string())
    };
    world.record_observation("stock_caliper.error_code", actual);
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected stock caliper error code `{expected}`, got `{actual}` ({detail})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen_ctx::GenCtx;

    #[test]
    fn stock_caliper_verifiers_fail_on_missing_or_inverted_reports() {
        let mut world = BddWorld::new(GenCtx::new(3));
        assert!(then_measured_groove_top_gt_bottom(&mut world).is_err());
        assert!(then_rotary_stub_min_gt_machined_max(&mut world).is_err());
        assert!(
            then_stock_caliper_query_rejected(&mut world, StockCaliperFault::ZeroLengthRay)
                .is_err()
        );
        world.measurement_queries.last_query_error =
            Some(chip_project::QueryError::SimulationNotAvailable {
                setup_id: "setup_1".into(),
            });
        assert!(
            then_stock_caliper_query_rejected(&mut world, StockCaliperFault::ZeroLengthRay)
                .is_err()
        );
        assert!(
            then_stock_caliper_query_rejected(&mut world, StockCaliperFault::UnsimulatedSetup)
                .is_ok()
        );
    }
}
