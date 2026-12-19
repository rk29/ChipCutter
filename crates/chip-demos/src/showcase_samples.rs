//! Built-in showcase sample project builders.
//!
//! Covers 7 multi-domain showcase workflows (4th-axis rotary fixtures, multi-setup oriented stock,
//! deep-bore machining, helical overhangs, reach/metrology bosses, and Y-up STL orientation):
//! 1. [`build_rotary_crankshaft_fixture_project`] (`rotary-crankshaft-fixture`)
//! 2. [`build_rotary_b_axis_fixture_project`] (`rotary-b-axis-fixture`)
//! 3. [`build_multi_setup_oriented_stock_project`] (`multi-setup-oriented-stock`)
//! 4. [`build_aluminum_6063_deep_bore_project`] (`aluminum-6063-deep-bore`)
//! 5. [`build_triple_helix_overhang_project`] (`triple-helix-overhang`)
//! 6. [`build_reach_measure_bosses_project`] (`reach-measure-bosses`)
//! 7. [`build_yup_stl_rescue_project`] (`yup-stl-rescue`)

use chip_cad::{
    BodyId, CadDocument, MeshImportOptions, MeshUnitKind, ModelTransform, SurfaceKind,
    load_mesh_cad_document,
};
use chip_cam::{
    BoxAnchor27, ChamferTraceMode, FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody,
    FixtureKind, GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode,
    MachiningBoundaryMode, Operation, OperationKind, OperationRotaryMode, PocketBoundaryMode,
    PocketStrategyKind, RestMachiningConfig, RestMachiningMode, Rotary4AxisPattern,
    RotaryAxialBoundaryMode, RotaryAxisKind, RotaryChuckKind, RotaryDirection, RotaryDriveMode,
    RotaryFixturePreset, RotaryPatternMode, RotaryTiltMode, Setup, SetupModelTransform, StockAxis,
    StockConfig, StockTransform, StrategyParams, ToolContainmentMode, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_fixtures::{sample_step_stop_fixture_stl_bytes, tutorial_yup_bracket_stl_bytes};
use chip_math::{DisplayUnit, ParamLength, approx_eq};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

use crate::best_preset_id_for_material;
use chip_sketch::{
    FaceSketchOriginMode, RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry,
    SketchFaceBinding, SketchLayer, SketchPlaneRef,
};
use chip_tools::{
    ACETAL_DELRIN_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID,
    CoolantMode, CutterGeometry, CuttingPreset, EPOXY_TOOLING_BOARD_ID, MACHINABLE_WAX_ID,
    ProjectMaterialSelection, SpindleDirection, SurfaceSpeedPresetSpec, Tool, ToolId,
};

fn make_o_flute_3175_tool(
    id: &str,
    tool_number: u32,
    name: &str,
    flute_length_mm: f64,
    stickout_length_mm: f64,
    overall_length_mm: f64,
    presets: Vec<CuttingPreset>,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: name.to_string(),
        vendor: Some("Makera (Essential Milling Bit Set - Extended)".to_string()),
        product_id: Some("MAKERA-3175-1FL".to_string()),
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 3.175,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm: 3.175,
            flutes: 1,
        },
        presets,
    }
}

fn make_ball_tool(
    id: &str,
    tool_number: u32,
    name: &str,
    diameter_mm: f64,
    flute_length_mm: f64,
    stickout_length_mm: f64,
    overall_length_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: name.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm,
        geometry: CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![
            CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "default_ball",
                name: "Aluminum 6061 Ball",
                material: "Aluminum 6061-T6",
                diameter_mm,
                flutes: 2,
                surface_speed_m_min: 180.0,
                chipload_mm_tooth: 0.024,
                default_stepdown_mm: 1.5,
                default_stepover_mm: 0.8,
                coolant_override: Some(CoolantMode::AirBlast),
            })
            .with_material_id(ALUMINUM_6061_T6_ID),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn make_flat_tool(
    id: &str,
    tool_number: u32,
    name: &str,
    diameter_mm: f64,
    flute_length_mm: f64,
    stickout_length_mm: f64,
    overall_length_mm: f64,
    material_id: &str,
    material_name: &str,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: name.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![
            CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "default_flat",
                name: material_name,
                material: material_name,
                diameter_mm,
                flutes: 3,
                surface_speed_m_min: 180.0,
                chipload_mm_tooth: 0.030,
                default_stepdown_mm: 2.0,
                default_stepover_mm: diameter_mm * 0.45,
                coolant_override: Some(CoolantMode::AirBlast),
            })
            .with_material_id(material_id),
        ],
    }
}

/// Builds the **`rotary-crankshaft-fixture`** sample project: off-axis box-stock 4th-axis (`A`-axis) crankshaft on
/// **Makera Carvera Air** in **Epoxy / Tooling Board** (`epoxy-tooling-board`) with
/// `Auto (Derived)` presets, `Setup.model_transform` clocking, `FixedBox` per-axis alignment
/// leaving a `-X` chuck holding stub, built-in `CarveraAir4thAxis` 4-jaw `RotaryModule` fixture
/// (`stock_grip_depth = 10 mm` auto-opening jaws + tailstock), circumscribed `StockTop`
/// roughing + off-axis void-probing finishing.
pub fn build_rotary_crankshaft_fixture_project(
    model_path: String,
    sha256_hex: &str,
    _available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Eccentric Crankshaft & 4th-Axis Rotary Fixture");
    proj.display_units = DisplayUnit::Millimeter;
    proj.machine_id = Some("carvera-air".to_string());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(EPOXY_TOOLING_BOARD_ID));
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: Some(MeshUnitKind::Millimeter),
        transform: ModelTransform::IDENTITY,
    }];

    let rough_tool = make_o_flute_3175_tool(
        "carvera_crank_t1_flat",
        1,
        "3.175mm x 24mm 1FL O-Flute Flat (Long Reach)",
        24.0,
        32.0,
        55.0,
        vec![
            CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "carvera_epoxy_crank",
                name: "Epoxy / Tooling Board",
                material: "Epoxy / Tooling Board",
                diameter_mm: 3.175,
                flutes: 1,
                surface_speed_m_min: 120.0,
                chipload_mm_tooth: 0.065,
                default_stepdown_mm: 2.0,
                default_stepover_mm: 1.5,
                coolant_override: Some(CoolantMode::Disabled),
            })
            .with_material_id(EPOXY_TOOLING_BOARD_ID),
        ],
    );
    let finish_tool = make_ball_tool(
        "carvera_crank_t2_ball",
        2,
        "3.175mm x 24mm 2FL Ball Endmill (Long Reach)",
        3.175,
        24.0,
        32.0,
        55.0,
    );
    proj.ensure_tool_embedded(&rough_tool);
    proj.ensure_tool_embedded(&finish_tool);

    let setup = &mut proj.setups[0];
    setup.name = "Setup 1 — Carvera Air 4th-Axis Crankshaft (G54)".to_string();
    setup.post_profile = "carvera_4axis".to_string();
    // Clock the crankshaft 15 deg around X via per-Setup model_transform
    setup.model_transform = SetupModelTransform::with_euler_deg([15.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    // Crankshaft spans X in [-26, +26]. Per-axis X OffsetFromMin(14 mm) places the 80x40x40 mm
    // box blank across X in [-40, +40], creating a clean 14 mm -X chuck stub and +X tailstock stub.
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: FixedBoxXyAlign::PerAxis {
            x: FixedBoxAxisAlign::OffsetFromMin {
                offset: ParamLength::from_mm(14.0),
            },
            y: FixedBoxAxisAlign::Center,
        },
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.direction = RotaryDirection::RightHandCcw;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.auto_avoid_fixtures_on_rapids = true;

    let mut rotary_fix = FixtureBody::default_rotary_module(
        "fix_carvera_air_4th",
        "Carvera Air 4th-Axis (4-Jaw + Tailstock)",
        RotaryFixturePreset::CarveraAir4thAxis,
    );
    if let FixtureKind::RotaryModule(ref mut spec) = rotary_fix.kind {
        spec.axis = RotaryAxisKind::XAxis;
        spec.chuck_kind = RotaryChuckKind::FourJaw;
        spec.stock_grip_depth = ParamLength::from_mm(10.0);
        spec.include_tailstock = true;
    }
    setup.fixtures.push(rotary_fix);

    // Op 1: Box-Stock Circumscribed StockTop Multi-Depth Roughing (Rotary2Linear)
    let mut op_rough = Operation::new(
        "op_1_box_rough",
        "Box-Stock Crankshaft Roughing (2-Linear)",
        OperationKind::Rotary2Linear,
    );
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_rough.passes.even_stepdowns = false;
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.25);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(2.4);
        p.angular_sample_deg = 1.5;
        p.smoothing_tolerance = ParamLength::from_mm(0.02);
    }

    // Op 2: Off-Axis Void-Probing 4-Axis Ball-Nose Finishing (Rotary4AxisSim)
    // Uses HelicalFlowline (axial sweeps stepped around A) + ModelBottom under-axis dipping
    // + ToolCenterOnBoundary so vertical crank web cheeks, eccentric crankpin undersides,
    // and both journal ends at X = ±26 mm finish cleanly without leaving end collars.
    let mut op_finish = Operation::new(
        "op_2_offaxis_finish",
        "Off-Axis Crankshaft Finishing (4-Axis)",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.tool_id = Some(finish_tool.id.clone());
    op_finish.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op_finish.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_finish.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.pattern = Rotary4AxisPattern::HelicalFlowline;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(1.0);
        p.angular_sample_deg = 1.5;
        p.axial_sample_step = ParamLength::from_mm(0.25);
        p.smoothing_tolerance = ParamLength::from_mm(0.012);
    }

    setup.operations = vec![op_rough, op_finish];
    proj
}

/// Builds the **`rotary-b-axis-fixture`** sample project: dedicated `Y`-axis (`B`-axis) 4th-axis rotary milling
/// showcase on **Makera Z1** (`carvera-z1`) in **Machinable Wax** (`machinable-wax`) using
/// `Auto (Derived)` presets, rotating the compact rotary shaft STL onto `Y` via
/// `Setup.model_transform`, clamping it in the built-in `MakeraZ14thAxis` 4-jaw `RotaryModule`
/// fixture aligned along `YAxis`, and emitting verified `B`-word G-code.
pub fn build_rotary_b_axis_fixture_project(
    model_path: String,
    sha256_hex: &str,
    _available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("4th-Axis B-Axis Rotary Fixture (Makera Z1)");
    proj.display_units = DisplayUnit::Millimeter;
    proj.machine_id = Some("carvera-z1".to_string());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(MACHINABLE_WAX_ID));
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: Some(MeshUnitKind::Millimeter),
        transform: ModelTransform::IDENTITY,
    }];

    let ball_tool = make_ball_tool(
        "z1_baxis_t1_ball",
        1,
        "3.175mm x 18mm 2FL Ball Endmill (Wax)",
        3.175,
        18.0,
        26.0,
        45.0,
    );
    let flat_tool = make_o_flute_3175_tool(
        "z1_baxis_t2_flat",
        2,
        "3.175mm x 18mm 1FL O-Flute Flat (Wax)",
        18.0,
        26.0,
        45.0,
        vec![
            CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "z1_wax_flat",
                name: "Machinable Wax",
                material: "Machinable Wax",
                diameter_mm: 3.175,
                flutes: 1,
                surface_speed_m_min: 130.0,
                chipload_mm_tooth: 0.085,
                default_stepdown_mm: 3.0,
                default_stepover_mm: 1.6,
                coolant_override: Some(CoolantMode::Disabled),
            })
            .with_material_id(MACHINABLE_WAX_ID),
        ],
    );
    proj.ensure_tool_embedded(&ball_tool);
    proj.ensure_tool_embedded(&flat_tool);

    let setup_id = proj.setups[0].id.clone();

    // 2D SetupXy sketch window isolating the B-axis wrench-flat span (Y in [-25.0, -6.0])
    let mut sk_flats = SketchLayer::new("sk_baxis_flats", "B-Axis Wrench Flat Window", setup_id);
    sk_flats.entities.push(SketchEntityEntry {
        id: "ent_baxis_flat_win".to_string(),
        name: "B-Axis Flat Window".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(-15.5),
            width: ParamLength::from_mm(34.0),
            height: ParamLength::from_mm(19.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk_flats.rebuild_regions(None);
    proj.sketches.push(sk_flats);

    let setup = &mut proj.setups[0];
    setup.name = "Setup 1 — Makera Z1 B-Axis Rotary (Y-Axis, G54)".to_string();
    setup.post_profile = "carvera_4axis".to_string();
    // Rotate X-aligned shaft STL by +90 deg around Z onto the Y (B) axis!
    setup.model_transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 90.0], [0.0, 0.0, 0.0]);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(42.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::YAxis;
    setup.rotary.direction = RotaryDirection::RightHandCcw;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.auto_avoid_fixtures_on_rapids = true;

    let mut rotary_fix = FixtureBody::default_rotary_module(
        "fix_makera_z1_baxis",
        "Makera Z1 4th-Axis (Y / B-Axis)",
        RotaryFixturePreset::MakeraZ14thAxis,
    );
    if let FixtureKind::RotaryModule(ref mut spec) = rotary_fix.kind {
        spec.axis = RotaryAxisKind::YAxis;
        spec.chuck_kind = RotaryChuckKind::FourJaw;
        spec.stock_grip_depth = ParamLength::from_mm(10.0);
        spec.include_tailstock = true;
    }
    setup.fixtures.push(rotary_fix);

    // Op 1: Continuous Z+Y+B Rotary Spiral Surfacing over collar & 3-lobe cam (Y in [-5, +36])
    let mut op_spiral = Operation::new(
        "op_1_b_axis_spiral",
        "B-Axis Spiral Surfacing (Collar & Cam)",
        OperationKind::Rotary2Linear,
    );
    op_spiral.tool_id = Some(ball_tool.id.clone());
    op_spiral.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Rotary2Linear(p) = op_spiral.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(0.7);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(35.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(4.0);
        p.angular_sample_deg = 2.0;
        p.axial_sample_step = ParamLength::from_mm(0.35);
    }

    // Ops 2..5: Indexed 3+1 Cardinal Wrench Flats at B = 0, 90, 180, 270 deg
    let mut ops = vec![op_spiral];
    for (idx, &angle_deg) in [0.0_f64, 90.0, 180.0, 270.0].iter().enumerate() {
        let mut op_flat = Operation::new(
            format!("op_{}_b_axis_flat_{}", idx + 2, angle_deg as i32),
            format!("B-Axis Indexed Flat (B{angle_deg:.0} deg)"),
            OperationKind::Pocket2D,
        );
        op_flat.tool_id = Some(flat_tool.id.clone());
        op_flat.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op_flat
            .selections
            .push(GeometrySelectionItem::SketchLayerAll {
                sketch_id: "sk_baxis_flats".to_string(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            });
        op_flat.heights.top = HeightSpec::new(HeightReference::StockTop, 0.5);
        op_flat.heights.bottom = HeightSpec::new(HeightReference::StockTop, -6.0);
        op_flat.passes.multiple_depths = true;
        op_flat.passes.max_stepdown = ParamLength::from_mm(2.0);
        op_flat.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        ops.push(op_flat);
    }

    setup.operations = ops;
    proj
}

/// Builds the **`multi-setup-oriented-stock`** sample project: multi-body STEP assembly (`Setup.target_bodies`
/// isolating `BodyId(0)` from companion `BodyId(1)`) on **Milo v1.5** in **Aluminum 6061-T6**
/// with independent Op 1 / Op 2 `Setup.model_transform` (zero `CadDocument` cloning),
/// tilted/rotated `Setup.stock_transform` triggering automatic Tri-Dexel promotion & OBB
/// `StockBoxPoint` WCS, and Op 1 -> Op 2 volumetric Tri-Dexel stock carryover.
pub fn build_multi_setup_oriented_stock_project(
    doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    _available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Multi-Setup Oriented Stock & Body Isolation (G54 -> G55)");
    proj.display_units = DisplayUnit::Millimeter;
    proj.machine_id = Some("milo-1.5".to_string());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    proj.models = vec![ModelEntry::new("model_1", &model_path, sha256_hex)];

    let mut flat_6 = make_flat_tool(
        "milo_oriented_t1_6mm",
        1,
        "6.0mm 3FL Carbide Flat Endmill",
        6.0,
        18.0,
        24.0,
        55.0,
        ALUMINUM_6061_T6_ID,
        "Aluminum 6061-T6",
    );
    flat_6.presets = vec![
        CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "milo_al6061_6mm",
            name: "Milo v1.5 Aluminum 6061-T6",
            material: "Aluminum 6061-T6",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 210.0,
            chipload_mm_tooth: 0.028,
            default_stepdown_mm: 1.5,
            default_stepover_mm: 2.7,
            coolant_override: Some(CoolantMode::AirBlast),
        })
        .with_material_id(ALUMINUM_6061_T6_ID),
    ];
    proj.ensure_tool_embedded(&flat_6);
    let mat = proj.effective_workpiece_material();
    let flat_6_preset = best_preset_id_for_material(&flat_6, &mat);

    // Setup 1 (G54): Body 0 isolated, rotated 15 deg Z, with a tilted 4 deg Y / 15 deg Z sawn blank
    let mut setup1 = Setup::new(
        "setup_1",
        "Setup 1 — Op 1 Tilted Blank & Body 0 (G54)",
        WorkOffsetSlot::G54,
    );
    setup1.post_profile = "grbl".to_string();
    setup1.target_bodies = vec![BodyId(0)];
    setup1.model_transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 15.0], [0.0, 0.0, 0.0]);
    setup1.stock_transform = StockTransform {
        rotate_deg: [0.0, 4.0, 15.0],
        translate_mm: [0.0, 0.0, 0.0],
    };
    setup1.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup1.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(3.0),
        side_neg_x: ParamLength::from_mm(3.0),
        side_pos_y: ParamLength::from_mm(3.0),
        side_neg_y: ParamLength::from_mm(3.0),
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(24.0),
        round_increment_mm: None,
    };

    let mut op1_face = Operation::new(
        "op_1_face_tilted_top",
        "Face Tilted Blank Top",
        OperationKind::Facing,
    );
    op1_face.tool_id = Some(flat_6.id.clone());
    op1_face.preset_id = flat_6_preset.clone();
    op1_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1_face.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op1_face.passes.multiple_depths = true;
    op1_face.passes.max_stepdown = ParamLength::from_mm(1.5);
    setup1.operations.push(op1_face);

    // Find Body 0's pocket floor face (Z = 12 in CAD space, normal +Z)
    let pocket_face = doc
        .faces
        .iter()
        .filter(|f| f.body_id == BodyId(0))
        .find(|f| match f.surface {
            SurfaceKind::Plane { origin_mm, normal } => {
                normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 0.5)
            }
            _ => false,
        });
    if let Some(pf) = pocket_face
        && let Some(bind) = doc.bind_face(pf.id)
    {
        let mut op2_pocket = Operation::new(
            "op_2_housing_pocket",
            "Clear Body 0 Housing Pocket",
            OperationKind::Pocket2D,
        );
        op2_pocket.tool_id = Some(flat_6.id.clone());
        op2_pocket.preset_id = flat_6_preset.clone();
        op2_pocket
            .selections
            .push(GeometrySelectionItem::PlanarFace { binding: bind });
        op2_pocket.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.5);
        op2_pocket.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
        op2_pocket.passes.multiple_depths = true;
        op2_pocket.passes.max_stepdown = ParamLength::from_mm(2.0);
        setup1.operations.push(op2_pocket);
    }

    // Setup 2 (G55): Flip Body 0 180 deg around X via independent Setup.model_transform + carryover!
    let mut setup2 = Setup::new(
        "setup_2",
        "Setup 2 — Op 2 180 deg Flipped Carryover (G55)",
        WorkOffsetSlot::G55,
    );
    setup2.post_profile = "grbl".to_string();
    setup2.target_bodies = vec![BodyId(0)];
    setup2.model_transform =
        SetupModelTransform::with_euler_deg([180.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    setup2.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup2.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(3.0),
        side_neg_x: ParamLength::from_mm(3.0),
        side_pos_y: ParamLength::from_mm(3.0),
        side_neg_y: ParamLength::from_mm(3.0),
        top_offset_z: ParamLength::from_mm(3.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(24.0),
        round_increment_mm: None,
    };

    let mut op3_hat = Operation::new(
        "op_3_face_flipped_hat",
        "Face Underside Hat Stock (Carryover)",
        OperationKind::Facing,
    );
    op3_hat.tool_id = Some(flat_6.id.clone());
    op3_hat.preset_id = flat_6_preset;
    op3_hat.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op3_hat.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op3_hat.passes.multiple_depths = true;
    op3_hat.passes.max_stepdown = ParamLength::from_mm(1.5);
    setup2.operations.push(op3_hat);

    proj.setups = vec![setup1, setup2];
    proj
}

/// Builds the **`aluminum-6063-deep-bore`** sample project: Pure-2D `20 × 20 × 125 mm` **Aluminum 6063-T5 Extrusion**
/// bar-trim and deep `Ø5 × 20 mm` helical through-bore on **Makera Carvera Air** demonstrating
/// the Global Tool Library preferred 1FL O-flute carbide endmill, canonical `material_id` exact
/// preset + `Auto (Derived)` preset, `bore_inner_arc_feed_comp = true`, `bore_chip_clear_depth`,
/// and zero critical Machinability Advisor alerts.
pub fn build_aluminum_6063_deep_bore_project(available_tools: &[Tool]) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Aluminum 6063-T5 Deep Helical Bore & Bar Trim");
    proj.display_units = DisplayUnit::Millimeter;
    proj.machine_id = Some("carvera-air".to_string());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));

    // Prefer Carvera Air's built-in 3.175mm x 25mm LOC 1FL O-flute if present in available_tools;
    // otherwise embed the exact matching tool & canonical aluminum-6063-t5 preset.
    let o_flute = available_tools
        .iter()
        .find(|t| t.id.0 == "carvera_t2_3175mm_25loc_1fl")
        .cloned()
        .unwrap_or_else(|| {
            make_o_flute_3175_tool(
                "carvera_t2_3175mm_25loc_1fl",
                2,
                "3.175mm (1/8\") x 25mm 1FL O-Flute Flat",
                25.0,
                28.0,
                50.0,
                vec![
                    CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                        id: "carvera_al6063_deep",
                        name: "Aluminum 6063-T5 - Deep (Safe)",
                        material: "Aluminum 6063-T5 Extrusion",
                        diameter_mm: 3.175,
                        flutes: 1,
                        surface_speed_m_min: 95.0,
                        chipload_mm_tooth: 0.022,
                        default_stepdown_mm: 0.25,
                        default_stepover_mm: 0.50,
                        coolant_override: Some(CoolantMode::AirBlast),
                    })
                    .with_material_id(ALUMINUM_6063_T5_ID),
                ],
            )
        });
    proj.ensure_tool_embedded(&o_flute);

    let setup_id = proj.setups[0].id.clone();

    // Pure-2D sketch with +X bar-end trim profile and centered Ø5 mm through-bore circle
    let mut sk = SketchLayer::new("sk_6063_bar", "6063-T5 Bar Trim & Ø5 Bore", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_bar_trim".to_string(),
        name: "Bar Perimeter Trim".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(121.0),
            height: ParamLength::from_mm(18.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_deep_bore_5mm".to_string(),
        name: "Deep Ø5mm Through-Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(5.0),
        ),
    });
    sk.rebuild_regions(None);
    proj.sketches.push(sk);

    let setup = &mut proj.setups[0];
    setup.name = "Setup 1 — 20x20x125mm 6063-T5 Bar (G54)".to_string();
    setup.post_profile = "carvera".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(125.0),
        depth_y: ParamLength::from_mm(20.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    // Op 1: Bar-End Trim Contour2D using exact canonical aluminum-6063-t5 preset
    let mut op_trim = Operation::new(
        "op_1_bar_trim",
        "Bar-End Perimeter Trim (6063-T5 Exact Preset)",
        OperationKind::Contour2D,
    );
    op_trim.tool_id = Some(o_flute.id.clone());
    op_trim.preset_id = Some("carvera_al6063_deep".to_string());
    op_trim
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_6063_bar".to_string(),
            entity_id: "ent_bar_trim".to_string(),
            reverse: false,
            side_flip: false,
        });
    op_trim.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_trim.heights.bottom = HeightSpec::new(HeightReference::StockTop, -6.0);
    op_trim.passes.multiple_depths = true;
    op_trim.passes.max_stepdown = ParamLength::from_mm(0.25);
    if let StrategyParams::Contour2D(p) = op_trim.strategy_mut() {
        p.clip_to_stock_bounds = false;
    }

    // Op 2: Deep Ø5 x 20 mm Helical Through-Bore using Auto (Derived) preset + inner-arc feed comp
    let mut op_bore = Operation::new(
        "op_2_deep_helical_bore",
        "Deep Ø5x20mm Helical Bore (Auto Derived)",
        OperationKind::DrillBore,
    );
    op_bore.tool_id = Some(o_flute.id.clone());
    op_bore.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op_bore.feed_overrides.ramp_feed_mm_min = Some(260.0);
    op_bore
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_6063_bar".to_string(),
            entity_id: "ent_deep_bore_5mm".to_string(),
            reverse: false,
            side_flip: false,
        });
    op_bore.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_bore.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -0.5);
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_inner_arc_feed_comp = true;
        p.bore_chip_clear_depth = Some(ParamLength::from_mm(3.0));
        p.bore_pitch_per_rev = Some(ParamLength::from_mm(0.25));
        p.bore_ramp_angle_deg = 2.0;
        p.bore_finish_pass = false;
        p.bore_finish_stepover = ParamLength::from_mm(0.10);
    }

    setup.operations = vec![op_trim, op_bore];
    proj
}

/// Builds the **`triple-helix-overhang`** sample project: wires `sample_triple_helix_loft_stl_bytes()` into the Sample
/// Gallery demonstrating `avoid_model_overhangs = true`, holder/shank clearance, cross-angle
/// `Indexed3Plus1` (`0° / 120° / 240°`) volumetric Tri-Dexel stock carryover roughing, and
/// full-circumference 6-index (`0° / 60° / 120° / 180° / 240° / 300°`) `Waterline3D` ball
/// finishing over overhanging helical blades and an axial retaining shroud undercut.
pub fn build_triple_helix_overhang_project(
    model_path: String,
    sha256_hex: &str,
    _available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Triple-Helix Overhang Loft (Indexed 3+1 & Carryover)");
    proj.display_units = DisplayUnit::Millimeter;
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: Some(MeshUnitKind::Millimeter),
        transform: ModelTransform::IDENTITY,
    }];

    let flat_6 = make_flat_tool(
        "helix_t1_6mm_flat",
        1,
        "6.0mm x 26mm 3FL Flat Endmill",
        6.0,
        26.0,
        34.0,
        60.0,
        ALUMINUM_6061_T6_ID,
        "Aluminum 6061-T6",
    );
    let ball_3 = make_ball_tool(
        "helix_t2_3mm_ball",
        2,
        "3.0mm x 22mm 2FL Ball Endmill",
        3.0,
        22.0,
        28.0,
        55.0,
    );
    proj.ensure_tool_embedded(&flat_6);
    proj.ensure_tool_embedded(&ball_3);

    let setup_id = proj.setups[0].id.clone();

    // Chuck-cleared machining windows in Setup WCS (`StockBoxPoint::VOLUMETRIC_CENTER`):
    // Stock is Ø40 × 62 mm (`X ∈ [-31, +31]`), chuck sits at `X ≤ -31`, holding stub is
    // `X ∈ [-31, -25]`, and the target triple-helix spans `X ∈ [-25, +31]` (left journal
    // `[-25, -18]`, helical blades `[-17, +18]`, shroud `[+19.5, +25]`, right journal `[+25, +31]`).
    // - `ent_helix_win` (`X ∈ [-24.5, +32.0], Y ∈ [-21.5, +21.5]`): full Ø40 roughing envelope
    //   for 3-index `Adaptive3D` (`0° / 120° / 240°`) keeping `T1 (Ø6)` ≥ 3.5 mm clear of the
    //   chuck while cleanly machining both journals and walking past the `+X` free end.
    // - `ent_helix_fin` (`X ∈ [-24.5, +31.2], Y ∈ [-16.0, +16.0]`): full-blade overhang finishing
    //   envelope for 6-index `Waterline3D` (`0°..300°` every `60°`), reaching deep beneath all
    //   three `~41°`-curled helical blade overhangs while protecting the axial shroud lip.
    let mut sk_win = SketchLayer::new("sk_helix_window", "Chuck-Cleared Window", setup_id.clone());
    sk_win.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::WcsOrigin,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk_win.entities.push(SketchEntityEntry {
        id: "ent_helix_win".to_string(),
        name: "Helix Roughing Window".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(3.75),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(56.5),
            height: ParamLength::from_mm(43.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk_win.entities.push(SketchEntityEntry {
        id: "ent_helix_fin".to_string(),
        name: "Helix Finishing Window".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(3.35),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(55.7),
            height: ParamLength::from_mm(32.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk_win.rebuild_regions(None);
    proj.sketches.push(sk_win);

    let setup = &mut proj.setups[0];
    setup.name = "Setup 1 — Triple-Helix Indexed 3+1 (G54)".to_string();
    setup.post_profile = "linuxcnc_4axis".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(62.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.direction = RotaryDirection::RightHandCcw;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    setup.rotary.chuck_length = ParamLength::from_mm(16.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(58.0);

    let mut ops = Vec::with_capacity(9);
    // Ops 1–3: Indexed 3+1 3D Adaptive Roughing at 0° / 120° / 240° with cross-angle Tri-Dexel
    // volumetric rest carryover and strict overhang protection.
    for (idx, angle_deg) in [0.0_f64, 120.0, 240.0].into_iter().enumerate() {
        let mut op = Operation::new(
            format!("op_{}_idx_{}deg", idx + 1, angle_deg as i32),
            format!(
                "3D Adaptive Rough ({} deg, Overhang Guard)",
                angle_deg as i32
            ),
            OperationKind::Adaptive3D,
        );
        op.tool_id = Some(flat_6.id.clone());
        op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_helix_window".to_string(),
            entity_id: "ent_helix_win".to_string(),
            reverse: false,
            side_flip: false,
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, -1.0);
        op.passes.avoid_model_overhangs = true;
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.25);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
        if idx > 0 {
            op.passes.rest_machining = RestMachiningConfig {
                mode: RestMachiningMode::FromPrecedingOperations {
                    source_op_ids: Vec::new(),
                },
                rest_overlap: ParamLength::from_mm(0.25),
                min_rest_thickness: ParamLength::from_mm(0.10),
            };
        }
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
            p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
            p.max_roughing_stepdown = ParamLength::from_mm(5.0);
            p.fine_stepdown = ParamLength::from_mm(0.0);
            p.adaptive.optimal_load = ParamLength::from_mm(2.6);
        }
        ops.push(op);
    }

    // Ops 4–9: Full-circumference 6-index 3D Waterline Ball Finishing (0°..300° every 60°)
    // with overhang guard and adaptive cusp-limited Z slices so all 3 curled helical blades,
    // hub valleys, retaining shroud exterior, and both journals finish clean with 0 gouges.
    for (idx, angle_deg) in [0.0_f64, 60.0, 120.0, 180.0, 240.0, 300.0]
        .into_iter()
        .enumerate()
    {
        let mut op_fin = Operation::new(
            format!("op_{}_waterline_{}deg", idx + 4, angle_deg as i32),
            format!(
                "3D Waterline Finish ({} deg, Overhang Guard)",
                angle_deg as i32
            ),
            OperationKind::Waterline3D,
        );
        op_fin.tool_id = Some(ball_3.id.clone());
        op_fin.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op_fin.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        op_fin.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_helix_window".to_string(),
            entity_id: "ent_helix_fin".to_string(),
            reverse: false,
            side_flip: false,
        });
        op_fin.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_fin.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
        op_fin.passes.avoid_model_overhangs = true;
        op_fin.passes.max_stepdown = ParamLength::from_mm(0.85);
        if let StrategyParams::Waterline3D(p) = op_fin.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
            p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
            p.adaptive_stepdown = true;
            p.min_stepdown = ParamLength::from_mm(0.40);
            p.max_cusp_height = ParamLength::from_mm(0.050);
        }
        ops.push(op_fin);
    }

    setup.operations = ops;
    proj
}

/// Builds the **`reach-measure-bosses`** sample project: STEP inspection & machining block on **Makera Z1**
/// (`carvera-z1`) in **Acetal / Delrin** (`acetal-delrin`) combining:
///
/// - Deliberate tight `R1.5 mm` pocket corners, narrow `3.5 mm` side slot, deep `14 mm` corner
///   pocket, twin `Ø8 / Ø10` bores, and `30°` chamfer face for `Measure (M)` & `Reach / Min-R`,
/// - `Pocket2D` `ClearOutsideSelectedToStock` boss clearing around the proud top boss,
/// - An associative 2D sketch anchored to the stepped STEP deck (`SketchAnchor::PlanarFace`), and
/// - A real imported 3D fixture body (`ModelRole::Fixture` + `FixtureKind::ImportedModel`)
///   preloaded cleanly in both GUI and CLI.
pub fn build_reach_measure_bosses_project(
    doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    _available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Reach, Measure, Boss Clearing & Imported Stop Block");
    proj.display_units = DisplayUnit::Millimeter;
    proj.machine_id = Some("carvera-z1".to_string());
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ACETAL_DELRIN_ID));

    let stop_bytes = sample_step_stop_fixture_stl_bytes();
    let stop_sha = compute_sha256_hex(&stop_bytes);
    proj.models = vec![
        ModelEntry::new("model_1", &model_path, sha256_hex),
        ModelEntry::new_fixture("fixture_stop_1", "31-step-stop-fixture.stl", &stop_sha),
    ];

    let mut flat_6 = make_flat_tool(
        "z1_reach_t1_6mm",
        1,
        "6.0mm 1FL O-Flute Flat (Acetal Rough / Boss)",
        6.0,
        16.0,
        22.0,
        50.0,
        ACETAL_DELRIN_ID,
        "Acetal / Delrin",
    );
    if let CutterGeometry::FlatEndmill { ref mut flutes, .. } = flat_6.geometry {
        *flutes = 1;
    }
    let flat_3 = make_flat_tool(
        "z1_reach_t2_3mm",
        2,
        "3.0mm 3FL Flat Endmill (Corners & Slot)",
        3.0,
        18.0,
        24.0,
        50.0,
        ACETAL_DELRIN_ID,
        "Acetal / Delrin",
    );
    proj.ensure_tool_embedded(&flat_6);
    proj.ensure_tool_embedded(&flat_3);

    let setup_id = proj.setups[0].id.clone();

    let setup = &mut proj.setups[0];
    setup.name = "Setup 1 — Acetal Reach & Boss Block (G54)".to_string();
    setup.post_profile = "carvera".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(24.0),
        round_increment_mm: None,
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    // Position the imported L-stop cleanly outside the -X / -Y stock corner (-47, -34.5) and
    // below the Z_wcs = -6 stepped deck (Z_wcs in [-24, -10]) for zero fixture collisions.
    let mut stop_fix = FixtureBody::default_imported_model(
        "fix_imported_stop",
        "L-Corner Machined Stop Block (STL)",
        "fixture_stop_1",
    );
    if let FixtureKind::ImportedModel {
        ref mut offset_wcs, ..
    } = stop_fix.kind
    {
        *offset_wcs = [
            ParamLength::from_mm(-60.0),
            ParamLength::from_mm(-47.5),
            ParamLength::from_mm(-24.0),
        ];
    }
    setup.fixtures.push(stop_fix);

    // Identify STEP planar faces and cylindrical bores deterministically by Z elevation & size
    let boss_top_face = doc.faces.iter().find(|f| match f.surface {
        SurfaceKind::Plane { origin_mm, normal } => {
            normal.z > 0.99 && approx_eq(origin_mm.z, 22.0, 0.5)
        }
        _ => false,
    });
    let deck_face = doc.faces.iter().find(|f| match f.surface {
        SurfaceKind::Plane { origin_mm, normal } => {
            normal.z > 0.99 && approx_eq(origin_mm.z, 16.0, 0.5) && f.area_mm2 > 1500.0
        }
        _ => false,
    });
    let left_pocket_floor = doc.faces.iter().find(|f| match f.surface {
        SurfaceKind::Plane { origin_mm, normal } => {
            normal.z > 0.99 && approx_eq(origin_mm.z, 9.0, 0.5) && f.area_mm2 > 400.0
        }
        _ => false,
    });
    let narrow_slot_floor = doc.faces.iter().find(|f| match f.surface {
        SurfaceKind::Plane { origin_mm, normal } => {
            normal.z > 0.99
                && approx_eq(origin_mm.z, 9.0, 0.5)
                && f.area_mm2 > 50.0
                && f.area_mm2 < 200.0
        }
        _ => false,
    });

    // Associative 2D sketch anchored directly to the stepped Z = 16.0 STEP planar deck face!
    if let Some(df) = deck_face {
        let mut sk_deck = SketchLayer::new(
            "sk_stepped_deck_datum",
            "Associative Stepped Deck Pad (PlanarFace)",
            setup_id.clone(),
        );
        let centroid = doc
            .bind_face(df.id)
            .map_or_else(|| df.aabb_mm.center(), |b| b.signature.centroid_mm);
        sk_deck.anchor = SketchAnchor::PlanarFace {
            setup_id,
            face_binding: SketchFaceBinding {
                body_id: df.body_id.0,
                last_face_index: df.id.0,
                normal_world: chip_math::DVec3::Z,
                centroid_world_mm: centroid,
                area_mm2: df.area_mm2,
                aabb_mm: df.aabb_mm,
            },
            origin_mode: FaceSketchOriginMode::SetupWcsProjected,
            x_axis_clock_deg: 0.0,
            z_offset: ParamLength::from_mm(0.0),
        };
        sk_deck.entities.push(SketchEntityEntry {
            id: "ent_datum_trace".to_string(),
            name: "Front Deck Inspection Pad".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(-2.0),
                y: ParamLength::from_mm(-20.5),
                width: ParamLength::from_mm(24.0),
                height: ParamLength::from_mm(6.0),
                corner_radius: ParamLength::from_mm(2.0),
                rotation_deg: 0.0,
            },
        });
        sk_deck.rebuild_regions(None);
        proj.sketches.push(sk_deck);
    }

    let mut ops = Vec::with_capacity(5);

    // Op 1: Pocket2D ClearOutsideSelectedToStock clearing around the proud top boss
    if let Some(bf) = boss_top_face
        && let Some(bind) = doc.bind_face(bf.id)
    {
        let mut op_boss = Operation::new(
            "op_1_boss_clear",
            "Clear Outside Top Boss to Stock",
            OperationKind::Pocket2D,
        );
        op_boss.tool_id = Some(flat_6.id.clone());
        op_boss.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op_boss
            .selections
            .push(GeometrySelectionItem::PlanarFace { binding: bind });
        op_boss.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_boss.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -6.0);
        op_boss.passes.multiple_depths = true;
        op_boss.passes.max_stepdown = ParamLength::from_mm(2.0);
        if let StrategyParams::Pocket2D(p) = op_boss.strategy_mut() {
            p.boundary_mode = PocketBoundaryMode::ClearOutsideSelectedToStock;
        }
        ops.push(op_boss);
    }

    // Op 2: 2D Adaptive roughing of the left R1.5 pocket with Ø6 mm (lights up Reach / Min-R!)
    if let Some(lpf) = left_pocket_floor
        && let Some(bind) = doc.bind_face(lpf.id)
    {
        let mut op_rough = Operation::new(
            "op_2_rough_reach",
            "Adaptive Rough Left Pocket (Ø6mm — Reach Check)",
            OperationKind::Pocket2D,
        );
        op_rough.tool_id = Some(flat_6.id.clone());
        op_rough.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op_rough
            .selections
            .push(GeometrySelectionItem::PlanarFace { binding: bind });
        op_rough.heights.top = HeightSpec::new(HeightReference::ModelTop, -5.8);
        op_rough.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
        op_rough.passes.multiple_depths = true;
        op_rough.passes.max_stepdown = ParamLength::from_mm(2.5);
        op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
        if let StrategyParams::Pocket2D(p) = op_rough.strategy_mut() {
            p.strategy = PocketStrategyKind::Adaptive(chip_cam::AdaptiveClearingParams::default());
        }
        ops.push(op_rough);
    }

    // Op 3: Pocket2D Ø3 mm finishing left R1.5 corners + clearing the 3.5 mm narrow slot
    {
        let mut op_slot = Operation::new(
            "op_3_rest_slot",
            "Finish R1.5 Corners & 3.5mm Slot (Ø3mm)",
            OperationKind::Pocket2D,
        );
        op_slot.tool_id = Some(flat_3.id.clone());
        op_slot.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        if let Some(lpf) = left_pocket_floor
            && let Some(bind) = doc.bind_face(lpf.id)
        {
            op_slot
                .selections
                .push(GeometrySelectionItem::PlanarFace { binding: bind });
        }
        if let Some(sf) = narrow_slot_floor
            && let Some(bind) = doc.bind_face(sf.id)
        {
            op_slot
                .selections
                .push(GeometrySelectionItem::PlanarFace { binding: bind });
        }
        op_slot.heights.top = HeightSpec::new(HeightReference::ModelTop, -5.8);
        op_slot.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
        op_slot.passes.multiple_depths = true;
        op_slot.passes.max_stepdown = ParamLength::from_mm(2.0);
        if !op_slot.selections.is_empty() {
            ops.push(op_slot);
        }
    }

    // Op 4: Curve Trace driven by the associative PlanarFace 2D sketch right on the Z = 16 deck
    if !proj.sketches.is_empty() {
        let mut op_trace = Operation::new(
            "op_4_face_sketch_trace",
            "Trace Associative Planar-Face Sketch",
            OperationKind::ChamferTrace,
        );
        op_trace.tool_id = Some(flat_3.id.clone());
        op_trace.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        op_trace
            .selections
            .push(GeometrySelectionItem::SketchEntity {
                sketch_id: "sk_stepped_deck_datum".to_string(),
                entity_id: "ent_datum_trace".to_string(),
                reverse: false,
                side_flip: false,
            });
        op_trace.heights.top = HeightSpec::new(HeightReference::ModelTop, -5.5);
        op_trace.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
        if let StrategyParams::ChamferTrace(p) = op_trace.strategy_mut() {
            p.mode = ChamferTraceMode::CurveTrace;
            p.trace_axial_offset = ParamLength::from_mm(0.0);
        }
        ops.push(op_trace);
    }

    // Op 5: Helical bore the twin Ø8 mm & Ø10 mm measurement bores
    {
        let mut op_bores = Operation::new(
            "op_5_bores",
            "Helical Bore Twin Ø8 / Ø10 Datum Holes",
            OperationKind::DrillBore,
        );
        op_bores.tool_id = Some(flat_6.id.clone());
        op_bores.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        for f in &doc.faces {
            if let SurfaceKind::Cylinder {
                axis_dir,
                radius_mm,
                is_internal: true,
                ..
            } = f.surface
                && axis_dir.z.abs() > 0.99
                && radius_mm >= 3.5
                && let Some(bind) = doc.bind_face(f.id)
            {
                op_bores
                    .selections
                    .push(GeometrySelectionItem::CylindricalHole { binding: bind });
            }
        }
        op_bores.heights.top = HeightSpec::new(HeightReference::ModelTop, -5.8);
        op_bores.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
        if let StrategyParams::DrillBore(p) = op_bores.strategy_mut() {
            p.mode = HoleMachiningMode::HelicalBore;
            p.bore_inner_arc_feed_comp = true;
            p.bore_pitch_per_rev = Some(ParamLength::from_mm(1.2));
            p.bore_finish_pass = false;
            p.tip_breakthrough = false;
        }
        if !op_bores.selections.is_empty() {
            ops.push(op_bores);
        }
    }

    proj.setups[0].operations = ops;
    proj
}

/// Builds the **`yup-stl-rescue`** sample project: promotes `16-orient-stl` (`tutorial_yup_bracket_stl_bytes()`) into
/// a first-class Sample Gallery card demonstrating the clean split between:
///
/// - **Project-level uniform `1.5×` scale** on `ModelEntry.transform.scale`, and
/// - **Per-setup rigid pose** (`Y-Up -> Z-Up (+90° X)` + `Center XY` + `Drop Bottom to Z=0`)
///   on `Setup.model_transform`,
///
/// paired with 3D Adaptive Roughing + 3D Parallel Finishing ready to simulate in one click.
pub fn build_yup_stl_rescue_project(
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> ProjectDocument {
    let mut proj = ProjectDocument::new("Y-Up STL Orientation & 1.5x Scale Rescue");
    proj.display_units = DisplayUnit::Millimeter;
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));

    // Clean transform split: ModelEntry carries ONLY project-level uniform 1.5x scale!
    let project_scale = ModelTransform::IDENTITY.with_uniform_scale(1.5);
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: Some(MeshUnitKind::Millimeter),
        transform: project_scale,
    }];

    // Compute rigid per-Setup Y-Up -> Z-Up (+90 deg X) + Center XY + Drop Bottom to Z=0
    let mut setup_pose = SetupModelTransform::y_up_to_z_up();
    if let Ok(raw_doc) = load_mesh_cad_document(
        "16-yup-bracket.stl",
        &tutorial_yup_bracket_stl_bytes(),
        &MeshImportOptions::default(),
    ) {
        let scaled_doc = raw_doc.transformed(&project_scale);
        let posed_aabb = setup_pose.posed_aabb_for_doc(&scaled_doc, &[]);
        if posed_aabb.is_valid() {
            let c = posed_aabb.center();
            setup_pose.translate_mm = [-c.x, -c.y, -posed_aabb.min.z];
        }
    }

    let flat_6 = available_tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. } if approx_eq(diameter_mm, 6.0, 0.3)
            )
        })
        .cloned()
        .unwrap_or_else(|| {
            make_flat_tool(
                "yup_t1_6mm_flat",
                1,
                "6.0mm 3FL Flat Endmill",
                6.0,
                22.0,
                30.0,
                60.0,
                ALUMINUM_6061_T6_ID,
                "Aluminum 6061-T6",
            )
        });
    let ball_6 = available_tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::BallEndmill { diameter_mm, .. } if approx_eq(diameter_mm, 6.0, 0.3)
            )
        })
        .cloned()
        .unwrap_or_else(|| {
            make_ball_tool(
                "yup_t2_6mm_ball",
                2,
                "6.0mm 2FL Ball Endmill",
                6.0,
                22.0,
                30.0,
                60.0,
            )
        });
    proj.ensure_tool_embedded(&flat_6);
    proj.ensure_tool_embedded(&ball_6);

    let setup = &mut proj.setups[0];
    setup.name = "Setup 1 — Z-Up Rescued STL Boss (G54)".to_string();
    setup.post_profile = "grbl".to_string();
    setup.model_transform = setup_pose;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(3.0),
        side_neg_x: ParamLength::from_mm(3.0),
        side_pos_y: ParamLength::from_mm(3.0),
        side_neg_y: ParamLength::from_mm(3.0),
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(4.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };

    let mut op_rough = Operation::new(
        "op_1_adaptive_3d",
        "3D Adaptive Roughing",
        OperationKind::Adaptive3D,
    );
    op_rough.tool_id = Some(flat_6.id.clone());
    op_rough.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.3);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.25);
    if let StrategyParams::Adaptive3D(p) = op_rough.strategy_mut() {
        p.max_roughing_stepdown = ParamLength::from_mm(6.0);
        p.fine_stepdown = ParamLength::from_mm(3.0);
        p.adaptive.optimal_load = ParamLength::from_mm(2.2);
    }

    let mut op_finish = Operation::new(
        "op_2_parallel_3d",
        "3D Parallel Surface Finish",
        OperationKind::Parallel3D,
    );
    op_finish.tool_id = Some(ball_6.id.clone());
    op_finish.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op_finish.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Parallel3D(p) = op_finish.strategy_mut() {
        p.stepover = ParamLength::from_mm(1.2);
        p.pass_angle_deg = 45.0;
    }

    setup.operations = vec![op_rough, op_finish];
    proj
}
