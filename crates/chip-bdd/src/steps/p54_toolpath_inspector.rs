//! Phase 54 (`p54-m6`) Toolpath Geometry, Kinematics, & Clearance Inspector step bindings for
//! `behavior/cam/toolpath_geometry_and_clearance_inspector.feature`, plus shared driver-routed
//! `query_toolpath_inspection_ok` / `query_toolpath_summary_ok` helpers reused across migrated
//! 2D, 3D, boundary, keep-out, and P52 step modules.
//!
//! Every `Then` verifier routes exclusively through `world.query_with_driver(...)`
//! (`query_toolpath_inspection` / `query_toolpath_summary` / `query_setup_inspection`) and logs
//! concrete observed values to `world.value_log`.

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, DetectedEntryMode, EntryStrategy, FeedOptimizationConfig, FixtureBody,
    FixtureKind, GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind,
    PocketBoundaryMode, PocketStrategyKind, RotaryAxialBoundaryMode, RotaryAxisKind,
    RotaryDriveMode, RotaryPatternMode, Setup, StockAxis, StockConfig, StrategyParams,
    ToolpathInspectionReport, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{ModelEntry, SetupToolpathSummaryReport, compute_sha256_hex};

use crate::{
    builders::{
        geometry::{build_pocketed_plate_step, make_rect_sketch},
        tools::flat_endmill,
        world_context::{
            ContextSetupKind, ContextStockPreset, add_contextual_setup, attach_model_archetype,
        },
    },
    context::{ModelArchetype, ModelFeatures, ModelFormat},
    registry::{StepError, StepRegistry},
    steps::{
        common::sketch_layer_all,
        p54_quant_stats::{QuantCmp, assert_quant_metric},
    },
    template::{StepArgs, StepParam},
    world::BddWorld,
};

// ── Local Phase 54 Toolpath Inspector StepParam Enums ────────────────────────────────────────────

/// Pocket entry mode variants exercised in `toolpath_geometry_and_clearance_inspector.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54ToolpathEntryMode {
    HelicalRamp,
    OpenAirEntry,
}

impl P54ToolpathEntryMode {
    /// Expected [`DetectedEntryMode`] in [`ToolpathInspectionReport::detected_entry_modes`].
    #[must_use]
    pub const fn expected_detected_mode(self) -> DetectedEntryMode {
        match self {
            Self::HelicalRamp => DetectedEntryMode::HelicalRamp,
            Self::OpenAirEntry => DetectedEntryMode::OpenAir,
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::HelicalRamp => "helical-ramp",
            Self::OpenAirEntry => "open-air-entry",
        }
    }
}

impl StepParam for P54ToolpathEntryMode {
    const TYPE_NAME: &'static str = "P54ToolpathEntryMode";
    const VARIANTS: &'static [&'static str] = &["helical-ramp", "open-air-entry"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "helical-ramp" => Some(Self::HelicalRamp),
            "open-air-entry" => Some(Self::OpenAirEntry),
            _ => None,
        }
    }
}

/// Single-fault invalid toolpath inspection query class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54ToolpathInspectFault {
    UngeneratedOperation,
    OutOfRangeOperationIndex,
}

impl P54ToolpathInspectFault {
    /// Expected canonical [`chip_project::QueryError::error_code`] slug.
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UngeneratedOperation => "ungenerated-operation",
            Self::OutOfRangeOperationIndex => "out-of-range-operation-index",
        }
    }
}

impl StepParam for P54ToolpathInspectFault {
    const TYPE_NAME: &'static str = "P54ToolpathInspectFault";
    const VARIANTS: &'static [&'static str] =
        &["ungenerated-operation", "out-of-range-operation-index"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "ungenerated-operation" => Some(Self::UngeneratedOperation),
            "out-of-range-operation-index" => Some(Self::OutOfRangeOperationIndex),
            _ => None,
        }
    }
}

// ── Shared Driver-Routed Query Helpers (Reused Across Migrated Step Modules) ─────────────────────

/// Executes `BddDriver::query_toolpath_inspection` and unwraps domain errors into [`StepError`],
/// storing the latest report on `world.p54.last_toolpath_inspection` and recording summary
/// telemetry to `world.value_log`.
pub(crate) fn query_toolpath_inspection_ok(
    world: &mut BddWorld,
    setup_idx: usize,
    op_idx: usize,
    include_clearances: bool,
) -> Result<ToolpathInspectionReport, StepError> {
    let outcome = world.query_with_driver(|drv, env| {
        drv.query_toolpath_inspection(env, setup_idx, op_idx, include_clearances)
    })?;
    let rep = outcome.map_err(|e| {
        StepError::Assertion(format!(
            "query_toolpath_inspection(setup={setup_idx}, op={op_idx}) returned error [{}]: {e}",
            e.error_code()
        ))
    })?;
    world.record_observation(
        format!("toolpath[{setup_idx}:{op_idx}].summary"),
        format!(
            "passes={} segs={} cut_mm={:.2} z_levels={}",
            rep.summary.pass_count,
            rep.summary.segment_count,
            rep.summary.cutting_distance_mm,
            rep.distinct_z_level_count
        ),
    );
    world.p54.last_toolpath_inspection = Some(rep.clone());
    Ok(rep)
}

/// Executes `BddDriver::query_toolpath_summary` and unwraps domain errors into [`StepError`].
pub(crate) fn query_toolpath_summary_ok(
    world: &mut BddWorld,
    setup_idx: usize,
    op_idx: Option<usize>,
) -> Result<SetupToolpathSummaryReport, StepError> {
    let outcome =
        world.query_with_driver(|drv, env| drv.query_toolpath_summary(env, setup_idx, op_idx))?;
    let rep = outcome.map_err(|e| {
        StepError::Assertion(format!(
            "query_toolpath_summary(setup={setup_idx}, op={op_idx:?}) returned error [{}]: {e}",
            e.error_code()
        ))
    })?;
    world.p54.last_toolpath_summary = Some(rep.clone());
    Ok(rep)
}

/// Registers all Toolpath Geometry, Kinematics, & Clearance Inspector steps and local params.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P54ToolpathEntryMode>();
    reg.register_param::<P54ToolpathInspectFault>();

    // Given models, setups, and operations
    reg.given(
        "a prismatic-pocket-block 3D model",
        given_prismatic_pocket_block_model,
    );
    reg.given_template(
        "a 2d-pocket operation with a flat-endmill cutter using maximum stepdown {stepdown:VarNum} mm",
        given_2d_pocket_with_max_stepdown,
    );
    reg.given_param(
        "a pocket-entry-test 3D model for {entry_mode:P54ToolpathEntryMode}",
        given_pocket_entry_test_model,
    );
    reg.given_param(
        "a 2d-pocket operation configured for {entry_mode:P54ToolpathEntryMode} with a flat-endmill cutter",
        given_2d_pocket_for_entry_mode,
    );
    reg.given(
        "a 3-axis setup with rectangular-box stock and toe clamps",
        given_3axis_setup_with_box_stock_and_toe_clamps,
    );
    reg.given_template(
        "a keep-out region with clearance margin {margin:VarNum} mm",
        given_keepout_region_with_margin,
    );
    reg.given(
        "a facing operation with a flat-endmill cutter avoiding fixtures and keep-out regions",
        given_facing_op_avoiding_fixtures_and_keepout,
    );
    reg.given(
        "a 2d-pocket operation with a flat-endmill cutter and engagement-aware feedrate optimization enabled",
        given_2d_pocket_with_feed_opt,
    );
    reg.given(
        "a 4-axis rotary setup with cylindrical stock and a rotary chuck fixture",
        given_4axis_rotary_setup_with_chuck,
    );
    reg.given(
        "a rotary-indexed operation with a flat-endmill cutter",
        given_rotary_indexed_op_flat_endmill,
    );

    // When inspection queries
    reg.when(
        "I inspect the generated toolpath for the active operation",
        when_inspect_active_op_toolpath,
    );
    reg.when_param(
        "I submit an invalid {fault:P54ToolpathInspectFault} toolpath inspection query",
        when_submit_invalid_toolpath_inspect_query,
    );

    // Then quantitative & classification assertions
    reg.then_template(
        "I expect that toolpath distinct Z-level count is >= {min:usize}",
        then_toolpath_z_level_count_ge,
    );
    reg.then_template(
        "I expect that toolpath maximum stepdown is <= {bound:VarNum} mm",
        then_toolpath_max_stepdown_le,
    );
    reg.then_template(
        "I expect that toolpath pass count is >= {min:usize}",
        then_toolpath_pass_count_ge,
    );
    reg.then_template(
        "I expect that toolpath cutting distance is > {bound:VarNum} mm",
        then_toolpath_cutting_distance_gt,
    );
    reg.then_param(
        "the inspected toolpath reports {entry_mode:P54ToolpathEntryMode} entry classification",
        then_toolpath_reports_entry_mode,
    );
    reg.then_template(
        "I expect that toolpath minimum fixture clearance is >= {bound:VarNum} mm",
        then_toolpath_min_fixture_clearance_ge,
    );
    reg.then_template(
        "I expect that toolpath minimum keep-out clearance is >= {bound:VarNum} mm",
        then_toolpath_min_keepout_clearance_ge,
    );
    reg.then(
        "I expect that toolpath minimum rapid retract Z clears the clamp top height",
        then_toolpath_min_rapid_retract_clears_clamp,
    );
    reg.then_template(
        "I expect that toolpath tab marker count is >= {min:usize}",
        then_toolpath_tab_marker_count_ge,
    );
    reg.then_template(
        "I expect that toolpath tab ramp center error is <= {bound:VarNum} mm",
        then_toolpath_tab_ramp_err_le,
    );
    reg.then_template(
        "I expect that toolpath minimum tab bridge Z is >= {bound:VarNum} mm",
        then_toolpath_min_tab_bridge_z_ge,
    );
    reg.then_template(
        "I expect that toolpath climb cutting share is >= {bound:VarNum} %",
        then_toolpath_climb_share_ge,
    );
    reg.then(
        "I expect that toolpath minimum cutting feedrate is < toolpath maximum cutting feedrate",
        then_toolpath_min_feed_lt_max_feed,
    );
    reg.then_template(
        "I expect that toolpath corner slowdown count is >= {min:usize}",
        then_toolpath_corner_slowdown_count_ge,
    );
    reg.then_template(
        "I expect that toolpath rotary angular span is > {bound:VarNum} degrees",
        then_toolpath_rotary_span_gt,
    );
    reg.then_template(
        "I expect that toolpath minimum chuck clearance is > {bound:VarNum} mm",
        then_toolpath_min_chuck_clearance_gt,
    );
    reg.then_param(
        "the toolpath inspection query is rejected with a {fault:P54ToolpathInspectFault} error",
        then_toolpath_inspect_query_rejected,
    );
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn build_and_load_prismatic_pocket_block(
    world: &mut BddWorld,
    lx: f64,
    ly: f64,
    lz: f64,
    margin: f64,
    pocket_depth: f64,
) -> Result<(), StepError> {
    world.reset_contextual_project();
    let file_name = "prismatic_pocket_block.step";
    let step = build_pocketed_plate_step(lx, ly, lz, margin, pocket_depth)?;
    let bytes = step.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load prismatic pocket block STEP: {e}")))?;

    let sha = compute_sha256_hex(&bytes);
    let project = world.ensure_contextual_project();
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

    world.set_primary_model_bytes(file_name, bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_prismatic_pocket".to_string());
    world.cursor.model_features = Some(features);
    Ok(())
}

fn given_prismatic_pocket_block_model(world: &mut BddWorld) -> Result<(), StepError> {
    build_and_load_prismatic_pocket_block(world, 64.0, 50.0, 18.0, 10.0, 8.0)
}

fn find_pocket_floor_binding(
    doc: &chip_cad::CadDocument,
    expected_floor_z: f64,
) -> Result<chip_cad::SelectionBinding, StepError> {
    let face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && (origin_mm.z - expected_floor_z).abs() < 0.25
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "missing pocket floor planar face near Z={expected_floor_z:.2}"
            ))
        })?;
    doc.bind_face(face.id)
        .ok_or_else(|| StepError::Execution("failed to bind pocket floor planar face".into()))
}

fn configure_zero_allowance_top_center_setup(
    world: &mut BddWorld,
    setup_idx: usize,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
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
    Ok(())
}

fn given_2d_pocket_with_max_stepdown(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let max_stepdown = args.var_num("stepdown")?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let pocket_floor_z = features
        .pocket_floor_z_mm
        .ok_or_else(|| StepError::MissingState("pocket_floor_z_mm".into()))?;
    let pocket_depth = features
        .pocket_depth_mm
        .ok_or_else(|| StepError::MissingState("pocket_depth_mm".into()))?;

    configure_zero_allowance_top_center_setup(world, setup_idx)?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let floor_binding = find_pocket_floor_binding(doc, pocket_floor_z)?;

    let tool = flat_endmill("p54_tp_pkt_flat", 1, 6.0)
        .flute_length(24.0)
        .stickout(32.0)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_p54_pkt_{}", op_idx + 1),
        "2D Pocket Stepdown Inspect",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: floor_binding,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, -pocket_depth);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.treat_outer_boundary_as_open = false;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.5);
    }
    setup.operations.push(op);
    world.cursor.active_op_idx = Some(op_idx);
    world.record_observation("pocket.max_stepdown_mm", format!("{max_stepdown:.3}"));
    Ok(())
}

fn given_pocket_entry_test_model(
    world: &mut BddWorld,
    entry_mode: P54ToolpathEntryMode,
) -> Result<(), StepError> {
    match entry_mode {
        P54ToolpathEntryMode::HelicalRamp => {
            build_and_load_prismatic_pocket_block(world, 60.0, 48.0, 16.0, 10.0, 6.0)
        }
        P54ToolpathEntryMode::OpenAirEntry => {
            attach_model_archetype(world, ModelArchetype::UChannelBracket)?;
            let u_spec = world
                .cursor
                .model_features
                .as_ref()
                .and_then(|f| f.u_channel_spec)
                .ok_or_else(|| StepError::MissingState("u_channel_spec".into()))?;
            let floor_z = u_spec[3];
            let total_z = u_spec[4];
            if let Some(f) = world.cursor.model_features.as_mut() {
                f.pocket_floor_z_mm = Some(floor_z);
                f.pocket_depth_mm = Some(total_z - floor_z);
            }
            Ok(())
        }
    }
}

fn given_2d_pocket_for_entry_mode(
    world: &mut BddWorld,
    entry_mode: P54ToolpathEntryMode,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let floor_z = features
        .pocket_floor_z_mm
        .ok_or_else(|| StepError::MissingState("pocket_floor_z_mm".into()))?;
    let pocket_depth = features
        .pocket_depth_mm
        .ok_or_else(|| StepError::MissingState("pocket_depth_mm".into()))?;

    configure_zero_allowance_top_center_setup(world, setup_idx)?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let floor_binding = find_pocket_floor_binding(doc, floor_z)?;

    let tool = flat_endmill("p54_entry_flat", 1, 6.0)
        .flute_length(24.0)
        .stickout(32.0)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_entry_{}", op_idx + 1),
        format!("2D Pocket Entry ({})", entry_mode.slug()),
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: floor_binding,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, -pocket_depth);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(3.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.5);
        match entry_mode {
            P54ToolpathEntryMode::HelicalRamp => {
                p.treat_outer_boundary_as_open = false;
            }
            P54ToolpathEntryMode::OpenAirEntry => {
                p.treat_outer_boundary_as_open = false;
                p.open_edge_overhang = ParamLength::from_mm(4.0);
            }
        }
    }
    setup.operations.push(op);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_3axis_setup_with_box_stock_and_toe_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = add_contextual_setup(
        world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::RectangularBox,
        None,
    )?;
    let features = world.cursor.require_model_features()?.clone();
    let half_x = 0.5 * features.size_mm.x;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let setup = &mut project.setups[setup_idx];
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
        sheet_thickness_z: ParamLength::from_mm(0.0),
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    let mut clamp = FixtureBody::default_toe_clamp(
        "p54_clamp_east",
        "East Toe Clamp",
        DVec2::new(half_x, 0.0),
        0.0,
    );
    if let FixtureKind::ToeClamp {
        nose_overhang,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *nose_overhang = ParamLength::from_mm(8.0);
        *strap_height = ParamLength::from_mm(6.0);
        *stud_height_above_strap = ParamLength::from_mm(4.0);
    }
    setup.fixtures.push(clamp);
    Ok(())
}

fn given_keepout_region_with_margin(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let margin = args.var_num("margin")?;
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let half_x = 0.5 * features.size_mm.x;
    let half_y = 0.5 * features.size_mm.y;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let setup_id = project.setups[setup_idx].id.clone();

    // Place a rectangular keep-out zone on the west side (away from the east clamp)
    let ko_w = (features.size_mm.x * 0.22).clamp(8.0, 14.0);
    let ko_h = (features.size_mm.y * 0.35).clamp(10.0, 18.0);
    let ko_x = -half_x + 2.0;
    let ko_y = -0.5 * ko_h;
    let _ = half_y;

    let sk_ko = make_rect_sketch(
        "sk_p54_keepout",
        "P54 Keep-Out Region",
        &setup_id,
        ko_x,
        ko_y,
        ko_w,
        ko_h,
    );
    project.sketches.push(sk_ko);

    world.record_observation("keepout.clearance_margin_mm", format!("{margin:.3}"));
    Ok(())
}

fn given_facing_op_avoiding_fixtures_and_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let avoid_margin = world.vars.get_f64("avoid_margin").unwrap_or(3.0);

    let tool = flat_endmill("p54_face_avoid_flat", 1, 6.0)
        .flute_length(24.0)
        .stickout(36.0)
        .overall_length(64.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_p54_face_avoid_{}", op_idx + 1),
        "Facing Avoiding Fixtures & Keep-Out",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, 18.0);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 15.0);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.5);
    op.avoid.avoid_all_fixtures = true;
    op.avoid.radial_clearance = ParamLength::from_mm(avoid_margin);
    op.avoid.selections.push(sketch_layer_all("sk_p54_keepout"));
    setup.operations.push(op);

    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_2d_pocket_with_feed_opt(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let pocket_floor_z = features
        .pocket_floor_z_mm
        .ok_or_else(|| StepError::MissingState("pocket_floor_z_mm".into()))?;
    let pocket_depth = features
        .pocket_depth_mm
        .ok_or_else(|| StepError::MissingState("pocket_depth_mm".into()))?;

    configure_zero_allowance_top_center_setup(world, setup_idx)?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".into()))?;
    let floor_binding = find_pocket_floor_binding(doc, pocket_floor_z)?;

    let tool = flat_endmill("p54_feedopt_flat", 1, 6.0)
        .flute_length(24.0)
        .stickout(32.0)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_p54_feedopt_{}", op_idx + 1),
        "2D Pocket Climb & Feed Opt",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: floor_binding,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, -pocket_depth.min(4.0));
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.passes.feed_optimization = FeedOptimizationConfig {
        enabled: true,
        corner_slowdown: true,
        min_feed_fraction: 0.45,
        corner_angle_threshold_deg: 25.0,
        slowdown_distance: ParamLength::from_mm(4.0),
        internal_arc_scaling: true,
        chip_thinning_boost: false,
        max_thinning_multiplier: 1.5,
    };
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.treat_outer_boundary_as_open = false;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.5);
    }
    setup.operations.push(op);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_4axis_rotary_setup_with_chuck(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let part_len_x = features
        .rotary_stub_bar_spec
        .map_or(features.size_mm.x, |s| s[0]);
    let stub_len_x = features.rotary_stub_bar_spec.map_or(18.0, |s| s[3]);
    let stock_r = features.outer_radius_mm.unwrap_or(14.0);
    let stock_len = part_len_x + 2.0 * stub_len_x;

    let project = world.ensure_contextual_project();
    let setup_idx = project.setups.len();
    let mut setup = Setup::new(
        format!("setup_{}", setup_idx + 1),
        format!("4-Axis Rotary Chuck Setup {}", setup_idx + 1),
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * stock_r),
        length: ParamLength::from_mm(stock_len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(12.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    project.setups.push(setup);
    world.set_active_setup(setup_idx);
    Ok(())
}

fn given_rotary_indexed_op_flat_endmill(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let half_part_x = 0.5
        * features
            .rotary_stub_bar_spec
            .map_or(features.size_mm.x, |s| s[0]);

    let tool = flat_endmill("p54_rot_inspect_flat", 1, 6.0)
        .flute_length(24.0)
        .stickout(32.0)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[setup_idx];
    let op_idx = setup.operations.len();
    let mut op = Operation::new(
        format!("op_rot_idx_{}", op_idx + 1),
        "Rotary Axial Indexed Surfacing",
        OperationKind::Rotary2Linear,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.stepover = ParamLength::from_mm(4.0);
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
        p.axial_boundary.explicit_u_start = ParamLength::from_mm(-half_part_x + 4.0);
        p.axial_boundary.explicit_u_end = ParamLength::from_mm(half_part_x - 4.0);
        p.axial_boundary.start_angle_deg = 0.0;
        p.axial_boundary.end_angle_deg = 180.0;
    }
    setup.operations.push(op);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

// ── When Actions ─────────────────────────────────────────────────────────────────────────────────

fn when_inspect_active_op_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cursor.active_op_idx.unwrap_or(0);
    let outcome = world.query_with_driver(|drv, env| {
        drv.query_toolpath_inspection(env, setup_idx, op_idx, true)
    })?;
    match outcome {
        Ok(rep) => {
            world.record_observation(
                "toolpath_inspect.summary",
                format!(
                    "passes={} z_levels={} cut_mm={:.2} entries={:?} climb={:.1}% slowdowns={} rot_span={:.1}deg",
                    rep.summary.pass_count,
                    rep.distinct_z_level_count,
                    rep.summary.cutting_distance_mm,
                    rep.detected_entry_modes,
                    rep.climb_cutting_share_pct,
                    rep.corner_slowdown_count,
                    rep.rotary_angular_span_deg,
                ),
            );
            world.p54.last_toolpath_inspection = Some(rep);
            world.p54.last_query_error = None;
            Ok(())
        }
        Err(err) => Err(StepError::Assertion(format!(
            "toolpath inspection for setup {setup_idx} op {op_idx} failed [{}]: {err}",
            err.error_code()
        ))),
    }
}

fn when_submit_invalid_toolpath_inspect_query(
    world: &mut BddWorld,
    fault: P54ToolpathInspectFault,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = match fault {
        P54ToolpathInspectFault::UngeneratedOperation => world.cursor.active_op_idx.unwrap_or(0),
        P54ToolpathInspectFault::OutOfRangeOperationIndex => 99,
    };
    let outcome = world.query_with_driver(|drv, env| {
        drv.query_toolpath_inspection(env, setup_idx, op_idx, false)
    })?;
    match outcome {
        Ok(rep) => {
            world.p54.last_toolpath_inspection = Some(rep);
            world.p54.last_query_error = None;
        }
        Err(qerr) => {
            world.record_observation("toolpath_inspect.rejected_code", qerr.error_code());
            world.p54.last_query_error = Some(qerr);
        }
    }
    Ok(())
}

// ── Then Verifiers ───────────────────────────────────────────────────────────────────────────────

fn last_inspection(world: &BddWorld) -> Result<&ToolpathInspectionReport, StepError> {
    world
        .p54
        .last_toolpath_inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p54.last_toolpath_inspection".into()))
}

fn then_toolpath_z_level_count_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let observed = last_inspection(world)?.distinct_z_level_count;
    assert_quant_metric(
        world,
        "toolpath.distinct_z_level_count",
        observed as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_toolpath_max_stepdown_le(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let max_sd = last_inspection(world)?.max_stepdown_mm.ok_or_else(|| {
        StepError::Assertion("missing max_stepdown_mm in ToolpathInspectionReport".into())
    })?;
    assert_quant_metric(
        world,
        "toolpath.max_stepdown_mm",
        max_sd,
        QuantCmp::Le,
        bound,
        "mm",
    )
}

fn then_toolpath_pass_count_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let observed = last_inspection(world)?.summary.pass_count;
    assert_quant_metric(
        world,
        "toolpath.pass_count",
        observed as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_toolpath_cutting_distance_gt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let observed = last_inspection(world)?.summary.cutting_distance_mm;
    assert_quant_metric(
        world,
        "toolpath.cutting_distance_mm",
        observed,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_toolpath_reports_entry_mode(
    world: &mut BddWorld,
    entry_mode: P54ToolpathEntryMode,
) -> Result<(), StepError> {
    let expected = entry_mode.expected_detected_mode();
    let modes = last_inspection(world)?.detected_entry_modes.clone();
    world.record_observation("toolpath.detected_entry_modes", format!("{modes:?}"));
    if !modes.contains(&expected) {
        return Err(StepError::Assertion(format!(
            "expected detected_entry_modes to contain {expected:?}, got {modes:?}"
        )));
    }
    Ok(())
}

fn then_toolpath_min_fixture_clearance_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = last_inspection(world)?;
    let clr = rep
        .min_fixture_clearance_xy_mm
        .or(rep.min_fixture_clearance_3d_mm)
        .ok_or_else(|| {
            StepError::Assertion(
                "missing min_fixture_clearance_xy_mm/3d_mm in ToolpathInspectionReport".into(),
            )
        })?;
    assert_quant_metric(
        world,
        "toolpath.min_fixture_clearance_mm",
        clr,
        QuantCmp::Ge,
        bound,
        "mm",
    )
}

fn then_toolpath_min_keepout_clearance_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let clr = last_inspection(world)?
        .min_keepout_clearance_xy_mm
        .ok_or_else(|| {
            StepError::Assertion(
                "missing min_keepout_clearance_xy_mm in ToolpathInspectionReport".into(),
            )
        })?;
    assert_quant_metric(
        world,
        "toolpath.min_keepout_clearance_xy_mm",
        clr,
        QuantCmp::Ge,
        bound,
        "mm",
    )
}

fn then_toolpath_min_rapid_retract_clears_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = last_inspection(world)?.clone();
    let setup_rep = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_setup_inspection failed [{}]: {e}",
                e.error_code()
            ))
        })?;
    let clamp_top_z = setup_rep
        .fixtures
        .iter()
        .filter_map(|f| f.aabb_max_wcs.map(|a| a[2]))
        .fold(f64::NEG_INFINITY, f64::max);
    if !clamp_top_z.is_finite() {
        return Err(StepError::Assertion(
            "expected at least one resolved clamp fixture in SetupInspectionReport".into(),
        ));
    }
    let rapid_z = rep
        .min_retract_z_wcs
        .or(rep.min_rapid_z_wcs)
        .ok_or_else(|| {
            StepError::Assertion(
                "missing min_retract_z_wcs/min_rapid_z_wcs in ToolpathInspectionReport".into(),
            )
        })?;
    world.record_observation("clamp.top_z_wcs", format!("{clamp_top_z:.3}"));
    assert_quant_metric(
        world,
        "toolpath.min_rapid_retract_z_wcs",
        rapid_z,
        QuantCmp::Gt,
        clamp_top_z,
        "mm",
    )
}

fn then_toolpath_tab_marker_count_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let count = last_inspection(world)?.summary.tab_marker_count;
    assert_quant_metric(
        world,
        "toolpath.tab_marker_count",
        count as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_toolpath_tab_ramp_err_le(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let err = last_inspection(world)?
        .tab_marker_vs_ramp_center_err_mm
        .ok_or_else(|| {
            StepError::Assertion(
                "missing tab_marker_vs_ramp_center_err_mm in ToolpathInspectionReport".into(),
            )
        })?;
    assert_quant_metric(
        world,
        "toolpath.tab_marker_vs_ramp_center_err_mm",
        err,
        QuantCmp::Le,
        bound,
        "mm",
    )
}

fn then_toolpath_min_tab_bridge_z_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let rep = last_inspection(world)?;
    let bridge_h = rep.min_tab_bridge_height_mm.ok_or_else(|| {
        StepError::Assertion("missing min_tab_bridge_height_mm in ToolpathInspectionReport".into())
    })?;
    if let Some(z_wcs) = rep.min_tab_bridge_z_wcs {
        world.record_observation("toolpath.min_tab_bridge_z_wcs", format!("{z_wcs:.3}"));
    }
    assert_quant_metric(
        world,
        "toolpath.min_tab_bridge_height_mm",
        bridge_h,
        QuantCmp::Ge,
        bound,
        "mm",
    )
}

fn then_toolpath_climb_share_ge(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let share = last_inspection(world)?.climb_cutting_share_pct;
    assert_quant_metric(
        world,
        "toolpath.climb_cutting_share_pct",
        share,
        QuantCmp::Ge,
        bound,
        "%",
    )
}

fn then_toolpath_min_feed_lt_max_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = last_inspection(world)?;
    let min_f = rep.feed_min_mm_min;
    let max_f = rep.feed_max_mm_min;
    assert_quant_metric(
        world,
        "toolpath.feed_min_mm_min",
        min_f,
        QuantCmp::Lt,
        max_f,
        "mm/min",
    )
}

fn then_toolpath_corner_slowdown_count_ge(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min = args.usize("min")?;
    let count = last_inspection(world)?.corner_slowdown_count;
    assert_quant_metric(
        world,
        "toolpath.corner_slowdown_count",
        count as f64,
        QuantCmp::Ge,
        min as f64,
        "",
    )
}

fn then_toolpath_rotary_span_gt(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let span = last_inspection(world)?.rotary_angular_span_deg;
    assert_quant_metric(
        world,
        "toolpath.rotary_angular_span_deg",
        span,
        QuantCmp::Gt,
        bound,
        "deg",
    )
}

fn then_toolpath_min_chuck_clearance_gt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let bound = args.var_num("bound")?;
    let clr = last_inspection(world)?
        .min_chuck_clearance_mm
        .ok_or_else(|| {
            StepError::Assertion(
                "missing min_chuck_clearance_mm in ToolpathInspectionReport".into(),
            )
        })?;
    assert_quant_metric(
        world,
        "toolpath.min_chuck_clearance_mm",
        clr,
        QuantCmp::Gt,
        bound,
        "mm",
    )
}

fn then_toolpath_inspect_query_rejected(
    world: &mut BddWorld,
    fault: P54ToolpathInspectFault,
) -> Result<(), StepError> {
    let expected = fault.expected_error_code();
    let (actual, detail) = {
        let err = world.p54.last_query_error.as_ref().ok_or_else(|| {
            StepError::Assertion(format!(
                "expected toolpath inspection rejection `{expected}`, but query succeeded"
            ))
        })?;
        (err.error_code(), err.to_string())
    };
    world.record_observation("toolpath_inspect.error_code", actual);
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected toolpath inspection error code `{expected}`, got `{actual}` ({detail})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen_ctx::GenCtx;

    fn sample_empty_report() -> ToolpathInspectionReport {
        ToolpathInspectionReport {
            summary: chip_cam::ToolpathSummaryReport {
                op_id: "op_1".into(),
                op_name: "Op".into(),
                op_kind: OperationKind::Pocket2D,
                pass_count: 1,
                segment_count: 1,
                rapid_move_count: 0,
                linear_move_count: 1,
                arc_move_count: 0,
                drill_cycle_count: 0,
                plunge_move_count: 0,
                ramp_move_count: 0,
                lead_in_move_count: 0,
                cut_move_count: 1,
                finish_cut_move_count: 0,
                lead_out_move_count: 0,
                tab_ramp_move_count: 0,
                link_transition_move_count: 0,
                cutting_distance_mm: 0.0,
                rapid_distance_mm: 0.0,
                est_cutting_time_sec: 0.0,
                est_rapid_time_sec: 0.0,
                total_est_time_sec: 0.0,
                min_feed_mm_min: 1000.0,
                max_feed_mm_min: 1000.0,
                tab_marker_count: 0,
                tab_markers_wcs: Vec::new(),
                rapid_lifts_inserted: 0,
                max_lifted_z_wcs: 0.0,
                bounds_min_wcs: [0.0; 3],
                bounds_max_wcs: [0.0; 3],
                warnings: Vec::new(),
            },
            cutting_bounds_min_wcs: [0.0; 3],
            cutting_bounds_max_wcs: [0.0; 3],
            rapid_bounds_min_wcs: [0.0; 3],
            rapid_bounds_max_wcs: [0.0; 3],
            min_rapid_z_wcs: None,
            max_rapid_z_wcs: None,
            min_retract_z_wcs: None,
            rotary_angle_min_deg: None,
            rotary_angle_max_deg: None,
            rotary_angular_span_deg: 0.0,
            rotary_r_min_mm: None,
            rotary_r_max_mm: None,
            rotary_u_min_mm: None,
            rotary_u_max_mm: None,
            stock_max_outside_xy_mm: 0.0,
            stock_min_margin_xy_mm: 0.0,
            distinct_z_levels_wcs: Vec::new(),
            distinct_z_level_count: 1,
            min_stepdown_mm: None,
            max_stepdown_mm: None,
            stepdown_uniform: true,
            min_stepover_mm: None,
            max_stepover_mm: None,
            median_stepover_mm: None,
            theoretical_cusp_mm: None,
            detected_entry_modes: Vec::new(),
            helical_pitch_mm: None,
            helical_orbit_radius_mm: None,
            tab_marker_vs_ramp_center_err_mm: None,
            min_tab_bridge_z_wcs: None,
            min_tab_bridge_height_mm: None,
            min_fixture_clearance_3d_mm: None,
            min_fixture_clearance_xy_mm: None,
            min_fixture_clearance_z_mm: None,
            min_rapid_over_fixture_z_clearance_mm: None,
            min_keepout_clearance_xy_mm: None,
            min_chuck_clearance_mm: None,
            min_tailstock_clearance_mm: None,
            min_island_clearance_xy_mm: None,
            min_wall_clearance_xy_mm: None,
            min_relieved_neck_clearance_mm: None,
            climb_cutting_share_pct: 50.0,
            conventional_cutting_share_pct: 50.0,
            feed_min_mm_min: 1000.0,
            feed_median_mm_min: 1000.0,
            feed_max_mm_min: 1000.0,
            corner_slowdown_count: 0,
            drill_cycle_kinds: Vec::new(),
            max_drill_tip_breakthrough_mm: None,
            cutter_comp_left_count: 0,
            cutter_comp_right_count: 0,
            arc_xy_count: 0,
            arc_xz_count: 0,
            arc_yz_count: 0,
            vcarve_corner_ramp_angle_deg: None,
            longest_horizontal_rapid_wcs: None,
        }
    }

    #[test]
    fn negative_toolpath_inspector_verifiers_reject_defective_reports() {
        let mut world = BddWorld::new(GenCtx::new(1));
        // Missing report must fail
        assert!(then_toolpath_min_feed_lt_max_feed(&mut world).is_err());
        assert!(
            then_toolpath_reports_entry_mode(&mut world, P54ToolpathEntryMode::HelicalRamp)
                .is_err()
        );
        assert!(
            then_toolpath_inspect_query_rejected(
                &mut world,
                P54ToolpathInspectFault::UngeneratedOperation
            )
            .is_err()
        );

        // Defective report (equal feeds, missing entry mode, wrong error code) must fail
        world.p54.last_toolpath_inspection = Some(sample_empty_report());
        assert!(then_toolpath_min_feed_lt_max_feed(&mut world).is_err());
        assert!(
            then_toolpath_reports_entry_mode(&mut world, P54ToolpathEntryMode::HelicalRamp)
                .is_err()
        );
        assert!(
            then_toolpath_reports_entry_mode(&mut world, P54ToolpathEntryMode::OpenAirEntry)
                .is_err()
        );
        world.p54.last_query_error = Some(chip_project::QueryError::OperationOutOfRange {
            setup_idx: 0,
            op_idx: 9,
            op_count: 1,
        });
        assert!(
            then_toolpath_inspect_query_rejected(
                &mut world,
                P54ToolpathInspectFault::UngeneratedOperation
            )
            .is_err()
        );
    }
}
