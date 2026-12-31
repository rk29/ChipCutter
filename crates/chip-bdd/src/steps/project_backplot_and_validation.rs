//! BDD step bindings and read-only verifiers for
//! `behavior/project/backplot_header_inference_and_validation_faults.feature`.

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureGridPattern, FixtureKind, FixturePlatePin, FixturePlatePreset, FixtureZRef,
    GridCoord, Operation, OperationKind, RestMachiningMode, RotaryDriveMode, Setup, StockAxis,
    StockConfig, StrategyParams, VCarveParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::build_parametric_plate_step;
use chip_machines::{builtin_carvera_machine, builtin_generic_machine};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    BackplotStockSource, BackplotStockSpec, BackplotToolSource, DiagnosticSeverity, ModelEntry,
    ModelRole, ProjectDocument, compute_sha256_hex,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{CutterGeometry, CutterKind, Tool, ToolId, ToolLibrary};

use crate::{
    builders::{
        project::fixed_box_stock,
        tools::{ball_endmill, flat_endmill},
    },
    driver::{
        BackplotRunObservation, DriverBackplotRequest,
        tier3_types::{LibraryDriftObs, SingleFaultValidationObs},
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::load_step_doc,
        params::{
            BackplotHeaderStockMode, BackplotSpecialtyCutter, BackplotStandardCutter,
            LibraryDriftCutterKind, MachineRotaryDriftKind, ProjectOpValidationFault,
            ProjectSetupValidationFault,
        },
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // 1. Backplot header inference (standard cutters, specialty cutters, stock/rotary modes)
    reg.given_param(
        "an external G-code program with a {cutter:BackplotStandardCutter} header tool comment",
        given_backplot_standard_cutter_gcode,
    );
    reg.given_param(
        "an external G-code program with a specialty {cutter:BackplotSpecialtyCutter} header tool comment",
        given_backplot_specialty_cutter_gcode,
    );
    reg.given_param(
        "an external G-code program configured with header stock mode {mode:BackplotHeaderStockMode}",
        given_backplot_stock_mode_gcode,
    );
    reg.when(
        "I run standalone G-code backplot on the header-annotated program",
        when_run_header_backplot,
    );
    reg.then_param(
        "standalone backplot resolves the {cutter:BackplotStandardCutter} cutter geometry from header comments",
        |world, cutter: BackplotStandardCutter| {
            let obs = require_state!(world.tier3.backplot_obs.as_ref());
            verify_backplot_standard_cutter(obs, cutter)
        },
    );
    reg.then_param(
        "standalone backplot resolves the specialty {cutter:BackplotSpecialtyCutter} cutter geometry from header comments",
        |world, cutter: BackplotSpecialtyCutter| {
            let obs = require_state!(world.tier3.backplot_obs.as_ref());
            verify_backplot_specialty_cutter(obs, cutter)
        },
    );
    reg.then(
        "standalone backplot reports zero fallback tool warnings",
        then_slot!(tier3.backplot_obs => verify_backplot_zero_fallback_warnings),
    );
    reg.then_param(
        "standalone backplot resolves stock and rotary bounds matching {mode:BackplotHeaderStockMode}",
        |world, mode: BackplotHeaderStockMode| {
            let obs = require_state!(world.tier3.backplot_obs.as_ref());
            verify_backplot_stock_mode(obs, mode)
        },
    );

    // 2. Single-fault project setup & operation validation diagnostics
    reg.given_param(
        "a project containing the single setup fault {fault:ProjectSetupValidationFault}",
        given_project_setup_fault,
    );
    reg.given_param(
        "a project containing the single operation fault {fault:ProjectOpValidationFault}",
        given_project_op_fault,
    );
    reg.when(
        "I validate the single-fault project on disk",
        when_validate_single_fault_project_on_disk,
    );
    reg.then_param(
        "project validation reports the {fault:ProjectSetupValidationFault} setup diagnostic",
        |world, fault: ProjectSetupValidationFault| {
            let obs = require_state!(world.tier3.validation_obs.as_ref());
            verify_project_setup_fault(obs, fault)
        },
    );
    reg.then_param(
        "project validation reports the {fault:ProjectOpValidationFault} operation diagnostic",
        |world, fault: ProjectOpValidationFault| {
            let obs = require_state!(world.tier3.validation_obs.as_ref());
            verify_project_op_fault(obs, fault)
        },
    );

    // 3. Machine library drift (8 specialty cutters + 5 4th-axis / setup drift cases)
    reg.given_param(
        "a loaded project whose embedded {cutter:LibraryDriftCutterKind} differs from the global tool library",
        given_library_drift_cutter,
    );
    reg.given_param(
        "a loaded project configured for machine drift case {drift:MachineRotaryDriftKind}",
        given_library_drift_machine_case,
    );
    reg.when(
        "I run machine library drift detection on the loaded project",
        when_detect_library_drift,
    );
    reg.then_param(
        "library drift detection reports the modified geometry field on {cutter:LibraryDriftCutterKind}",
        |world, cutter: LibraryDriftCutterKind| {
            let obs = require_state!(world.tier3.drift_obs.as_ref());
            verify_library_drift_cutter(obs, cutter)
        },
    );
    reg.then_param(
        "library drift detection reports the {drift:MachineRotaryDriftKind} drift entry",
        |world, drift: MachineRotaryDriftKind| {
            let obs = require_state!(world.tier3.drift_obs.as_ref());
            verify_library_drift_machine_case(obs, drift)
        },
    );
}

// ── Given Builders ───────────────────────────────────────────────────────────────────────────────

fn wrap_tool_header_gcode(tool_comment: &str) -> String {
    format!(
        "(Generated by ChipCutter)\n\
         (Stock: 60.0 x 60.0 x 15.0 mm)\n\
         (WCS Origin: Stock Top Center)\n\
         {tool_comment}\n\
         G90 G21 G17\n\
         T1 M6\n\
         S12000 M3\n\
         G0 X-10.0 Y0.0 Z10.0\n\
         G1 Z-2.0 F300\n\
         G1 X10.0 F900\n\
         G0 Z10.0\n\
         M5\n\
         M30\n"
    )
}

fn given_backplot_standard_cutter_gcode(
    world: &mut BddWorld,
    cutter: BackplotStandardCutter,
) -> Result<(), StepError> {
    let comment = match cutter {
        BackplotStandardCutter::FlatEndmill => "(T1  D=6.000mm FL=18.0mm - Flat Endmill)",
        BackplotStandardCutter::BallEndmill => "(T1  D=6.000mm FL=18.0mm - Ball Endmill)",
        BackplotStandardCutter::BullNose => {
            "(T1  D=8.000mm CR=1.000mm FL=20.0mm - Bull Nose Endmill)"
        }
        BackplotStandardCutter::TaperedBall => {
            "(T1  D=1.000mm TA=5.0deg FL=20.0mm - Tapered Ball Endmill)"
        }
        BackplotStandardCutter::ChamferMill => {
            "(T1  D=6.000mm ANG=90.0deg TIP=0.500mm - Chamfer Mill)"
        }
        BackplotStandardCutter::TwistDrill => "(T1  D=5.000mm ANG=118.0deg - Twist Drill)",
    };
    world.tier3.backplot_gcode = Some(wrap_tool_header_gcode(comment));
    world.tier3.backplot_std_cutter = Some(cutter);
    world.tier3.backplot_spec_cutter = None;
    world.tier3.backplot_stock_mode = None;
    Ok(())
}

fn given_backplot_specialty_cutter_gcode(
    world: &mut BddWorld,
    cutter: BackplotSpecialtyCutter,
) -> Result<(), StepError> {
    let comment = match cutter {
        BackplotSpecialtyCutter::FaceMill => "(T1  D=32.000mm CR=0.4mm FL=8.0mm - Face Mill)",
        BackplotSpecialtyCutter::ThreadMill => "(T1  D=6.000mm ND=3.5mm P=1.25mm - Thread Mill)",
        BackplotSpecialtyCutter::LollipopEndmill => {
            "(T1  D=6.000mm ND=3.0mm FL=5.0mm - Lollipop Endmill)"
        }
        BackplotSpecialtyCutter::SlotMill => "(T1  D=12.000mm ND=5.0mm FL=3.0mm - Slot Mill)",
        BackplotSpecialtyCutter::DovetailCutter => {
            "(T1  D=12.000mm ND=5.0mm ANG=60.0deg FL=4.5mm - Dovetail Cutter)"
        }
    };
    world.tier3.backplot_gcode = Some(wrap_tool_header_gcode(comment));
    world.tier3.backplot_std_cutter = None;
    world.tier3.backplot_spec_cutter = Some(cutter);
    world.tier3.backplot_stock_mode = None;
    Ok(())
}

fn given_backplot_stock_mode_gcode(
    world: &mut BddWorld,
    mode: BackplotHeaderStockMode,
) -> Result<(), StepError> {
    let gcode = match mode {
        BackplotHeaderStockMode::TopCenter => "\
(Stock: X=80.0mm Y=50.0mm Z=16.0mm)
(WCS Origin: Stock Top Center)
(T1  D=6.000mm - Flat Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X-10 Y0 Z10
G1 Z-2 F300
G1 X10 F800
G0 Z10
M30
"
        .to_string(),
        BackplotHeaderStockMode::TopFrontLeft => "\
(Stock: X=80.0mm Y=50.0mm Z=16.0mm)
(WCS Origin: Stock Top Front-Left)
(T1  D=6.000mm - Flat Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X10 Y10 Z10
G1 Z-2 F300
G1 X40 F800
G0 Z10
M30
"
        .to_string(),
        BackplotHeaderStockMode::BottomBackRight => "\
(Stock: X=80.0mm Y=50.0mm Z=16.0mm)
(WCS Origin: Stock Bottom Back-Right)
(T1  D=6.000mm - Flat Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X-20 Y-15 Z22
G1 Z14 F300
G1 X-50 F800
G0 Z22
M30
"
        .to_string(),
        BackplotHeaderStockMode::FusionOffsetBlock => "\
(STOCK/BLOCK,70.0,40.0,12.0,35.0,20.0,12.0)
(T1  D=6.000mm - Flat Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X-10 Y0 Z10
G1 Z-2 F300
G1 X10 F800
G0 Z10
M30
"
        .to_string(),
        BackplotHeaderStockMode::CylinderXHeader => "\
(Stock: Cyl(X) D=30.0mm L=60.0mm)
(Rotary 4th-Axis: A-Axis (X) | Clearance R=24.0mm)
(T1  D=6.000mm - Flat Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X0 Y0 Z25 A0
G1 Z13 F300
G1 X20 A90 F600
G0 Z25
M30
"
        .to_string(),
        BackplotHeaderStockMode::BAxisAutofit => "\
(T1  D=4.000mm - Ball Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X0 Y0 Z22 B0
G1 Z12 F300
G1 Y20 B90 F600
G0 Z22
M30
"
        .to_string(),
        BackplotHeaderStockMode::CAxisAutofit => "\
(T1  D=4.000mm - Ball Endmill)
G90 G21 G17
T1 M6
S12000 M3
G0 X12 Y0 Z20 C0
G1 Z5 F300
G1 X12 Y0 Z-5 C90 F600
G0 Z20
M30
"
        .to_string(),
    };
    world.tier3.backplot_gcode = Some(gcode);
    world.tier3.backplot_std_cutter = None;
    world.tier3.backplot_spec_cutter = None;
    world.tier3.backplot_stock_mode = Some(mode);
    Ok(())
}

fn given_project_setup_fault(
    world: &mut BddWorld,
    fault: ProjectSetupValidationFault,
) -> Result<(), StepError> {
    let mut project = ProjectDocument::new("Setup Fault Project");
    project.setups.clear();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 50.0, 12.0, 0.0);
    let mut disk_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut cad_opt: Option<CadDocument> = None;

    match fault {
        ProjectSetupValidationFault::UnknownMachineFallback => {
            project.machine_id = Some("nonexistent-shop-machine-xyz".to_string());
        }
        ProjectSetupValidationFault::ModifiedModelDigest => {
            let step_a =
                build_parametric_plate_step("part.step", [50.0, 40.0, 10.0], 0.0, &[], &[], false)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
            let modified = format!("{step_a}\n/* modified */\n");
            let orig_sha = compute_sha256_hex(step_a.as_bytes());
            cad_opt = Some(load_step_doc("part.step", step_a.as_bytes())?);
            disk_files.push(("part.step".to_string(), modified.into_bytes()));
            project.models.push(ModelEntry {
                id: "m1".to_string(),
                path: "part.step".to_string(),
                sha256: orig_sha,
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
        }
        ProjectSetupValidationFault::MissingModelFile => {
            project.models.push(ModelEntry {
                id: "m_missing".to_string(),
                path: "missing_part_file.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
        }
        ProjectSetupValidationFault::CarryoverSelfReference => {
            setup.carryover_from_setup_id = Some("s1".to_string());
        }
        ProjectSetupValidationFault::CarryoverMissingSource => {
            setup.carryover_from_setup_id = Some("setup_does_not_exist".to_string());
        }
        ProjectSetupValidationFault::CarryoverForwardOrder => {
            setup.carryover_from_setup_id = Some("s2".to_string());
            let mut setup2 = Setup::new("s2", "Setup 2", WorkOffsetSlot::G55);
            setup2.stock = fixed_box_stock(60.0, 50.0, 12.0, 0.0);
            project.setups.push(setup);
            project.setups.push(setup2);
            world.install_project(project);
            world.cad_doc = cad_opt;
            world.tier3.validation_project_dir_files = disk_files;
            world.tier3.setup_fault = Some(fault);
            world.tier3.op_fault = None;
            return Ok(());
        }
        ProjectSetupValidationFault::DatumPinMissingFixture => {
            setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                fixture_id: "missing_plate_id".to_string(),
                pin_id: "pin_1".to_string(),
                z_datum: chip_cam::PinWcsZDatum::StockTop,
            };
        }
        ProjectSetupValidationFault::DatumPinMissingPin => {
            let plate = FixtureBody {
                id: "plate_1".to_string(),
                name: "Fixture Plate".to_string(),
                enabled: true,
                clearance_margin: ParamLength::from_mm(2.0),
                allowed_overcut: ParamLength::from_mm(0.0),
                color_rgba: None,
                kind: FixtureKind::FixturePlate {
                    preset: FixturePlatePreset::Custom,
                    z_top_ref: FixtureZRef::StockBottom,
                    hole_pattern: FixtureGridPattern::AlternatingCheckerboard,
                    grid_pitch: ParamLength::from_mm(25.0),
                    origin_xy_wcs: [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)],
                    z_offset: ParamLength::from_mm(0.0),
                    plate_width_x: ParamLength::from_mm(200.0),
                    plate_depth_y: ParamLength::from_mm(150.0),
                    plate_thickness: ParamLength::from_mm(12.0),
                    threaded_hole_dia: ParamLength::from_mm(6.0),
                    dowel_hole_dia: ParamLength::from_mm(6.0),
                    pins: vec![FixturePlatePin::new(
                        "pin_existing",
                        "Pin A",
                        GridCoord { col: 0, row: 0 },
                        6.0,
                        10.0,
                        true,
                    )],
                    clamps: Vec::new(),
                },
            };
            setup.fixtures.push(plate);
            setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                fixture_id: "plate_1".to_string(),
                pin_id: "pin_missing".to_string(),
                z_datum: chip_cam::PinWcsZDatum::StockTop,
            };
        }
    }

    project.setups.push(setup);
    world.install_project(project);
    world.cad_doc = cad_opt;
    world.tier3.validation_project_dir_files = disk_files;
    world.tier3.setup_fault = Some(fault);
    world.tier3.op_fault = None;
    Ok(())
}

fn given_project_op_fault(
    world: &mut BddWorld,
    fault: ProjectOpValidationFault,
) -> Result<(), StepError> {
    let mut project = ProjectDocument::new("Op Fault Project");
    project.setups.clear();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(60.0, 50.0, 12.0, 0.0);
    let t_flat = flat_endmill("t_flat_v", 1, 6.0).stickout(24.0).build();
    let t_ball = ball_endmill("t_ball_v", 2, 6.0).build();
    project.tools.push(t_flat.clone());
    project.tools.push(t_ball.clone());
    let mut cad_opt: Option<CadDocument> = None;

    match fault {
        ProjectOpValidationFault::RotaryClearanceTooSmall => {
            setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            setup.rotary.clearance_radial_offset = ParamLength::from_mm(-20.0);
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(30.0),
                length: ParamLength::from_mm(60.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
        }
        ProjectOpValidationFault::RotaryWith3AxisPost => {
            setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
            setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
            setup.post_profile = "grbl".to_string();
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(30.0),
                length: ParamLength::from_mm(60.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
        }
        ProjectOpValidationFault::PartRoleImportedFixture => {
            let step = build_parametric_plate_step(
                "part_as_fix.step",
                [40.0, 30.0, 10.0],
                0.0,
                &[],
                &[],
                false,
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            cad_opt = Some(load_step_doc("part_as_fix.step", step.as_bytes())?);
            world.set_primary_model_bytes("part_as_fix.step", step.into_bytes());
            project.models.push(ModelEntry {
                id: "m_part_role".to_string(),
                path: "part_as_fix.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::IDENTITY,
            });
            setup.fixtures.push(FixtureBody {
                id: "fix_imp".to_string(),
                name: "Imported Clamp".to_string(),
                enabled: true,
                clearance_margin: ParamLength::from_mm(2.0),
                allowed_overcut: ParamLength::from_mm(0.0),
                color_rgba: None,
                kind: FixtureKind::ImportedModel {
                    model_id: "m_part_role".to_string(),
                    offset_wcs: [
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                    ],
                    rotate_deg: [0.0, 0.0, 0.0],
                },
            });
        }
        ProjectOpValidationFault::SafeRapidZExceedsTravel => {
            setup.auto_avoid_fixtures_on_rapids = true;
            setup.fixtures.push(FixtureBody {
                id: "tall_clamp".to_string(),
                name: "Tall Clamp".to_string(),
                enabled: true,
                clearance_margin: ParamLength::from_mm(10.0),
                allowed_overcut: ParamLength::from_mm(0.0),
                color_rgba: None,
                kind: FixtureKind::ToeClamp {
                    anchor_xy: [ParamLength::from_mm(20.0), ParamLength::from_mm(0.0)],
                    z_reference: FixtureZRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                    yaw_deg: 0.0,
                    strap_length: ParamLength::from_mm(30.0),
                    strap_width: ParamLength::from_mm(15.0),
                    strap_height: ParamLength::from_mm(260.0),
                    nose_overhang: ParamLength::from_mm(12.0),
                    stud_diameter: ParamLength::from_mm(8.0),
                    stud_height_above_strap: ParamLength::from_mm(20.0),
                },
            });
        }
        ProjectOpValidationFault::RestOpNoPreceding => {
            let mut op = Operation::new("op_rest", "Rest Op", OperationKind::Pocket2D);
            op.tool_id = Some(t_flat.id.clone());
            op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
                source_op_ids: vec!["missing_prev".to_string()],
            };
            setup.operations.push(op);
        }
        ProjectOpValidationFault::MissingKeepoutFixture => {
            let mut op = Operation::new("op_ko", "Keepout Op", OperationKind::Facing);
            op.tool_id = Some(t_flat.id.clone());
            op.avoid.fixture_ids.push("missing_fixture_99".to_string());
            setup.operations.push(op);
        }
        ProjectOpValidationFault::IncompatibleClearingTool => {
            let t_vbit = Tool {
                id: ToolId("t_vbit_v".to_string()),
                tool_number: 3,
                length_offset_number: 3,
                diameter_offset_number: 3,
                name: "90 deg VBit".to_string(),
                vendor: None,
                product_id: None,
                native_unit: DisplayUnit::Millimeter,
                spindle_direction: chip_tools::SpindleDirection::Cw,
                default_coolant: chip_tools::CoolantMode::Disabled,
                stickout_length_mm: 24.0,
                geometry: CutterGeometry::default_for_kind(CutterKind::ChamferMill, 6.0),
                presets: Vec::new(),
            };
            project.tools.push(t_vbit.clone());
            let mut op = Operation::new("op_vc", "VCarve Clear", OperationKind::VCarve);
            op.tool_id = Some(t_vbit.id.clone());
            op.strategy = Some(StrategyParams::VCarve(VCarveParams {
                flat_depth: Some(ParamLength::from_mm(2.0)),
                clearing_tool_id: Some(t_ball.id.clone()),
                ..VCarveParams::default()
            }));
            setup.operations.push(op);
        }
        ProjectOpValidationFault::Surface3DOnPure2D => {
            let mut op = Operation::new("op_3d_2d", "Parallel 3D", OperationKind::Parallel3D);
            op.tool_id = Some(t_ball.id.clone());
            setup.operations.push(op);
        }
    }

    project.setups.push(setup);
    world.install_project(project);
    world.cad_doc = cad_opt;
    world.tier3.validation_project_dir_files.clear();
    world.tier3.setup_fault = None;
    world.tier3.op_fault = Some(fault);
    Ok(())
}

fn make_tool_with_geom(id: &str, geom: CutterGeometry) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("Tool {id}"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Disabled,
        stickout_length_mm: geom.default_stickout_length_mm().max(24.0),
        geometry: geom,
        presets: Vec::new(),
    }
}

fn given_library_drift_cutter(
    world: &mut BddWorld,
    cutter: LibraryDriftCutterKind,
) -> Result<(), StepError> {
    let kind = match cutter {
        LibraryDriftCutterKind::BullNose => CutterKind::BullNoseEndmill,
        LibraryDriftCutterKind::TaperedBall => CutterKind::TaperedBallEndmill,
        LibraryDriftCutterKind::ChamferMill => CutterKind::ChamferMill,
        LibraryDriftCutterKind::FaceMill => CutterKind::FaceMill,
        LibraryDriftCutterKind::ThreadMill => CutterKind::ThreadMill,
        LibraryDriftCutterKind::LollipopEndmill => CutterKind::LollipopEndmill,
        LibraryDriftCutterKind::SlotMill => CutterKind::SlotMill,
        LibraryDriftCutterKind::DovetailCutter => CutterKind::DovetailCutter,
    };
    let base_geom = CutterGeometry::default_for_kind(kind, 10.0);
    let mut mod_geom = base_geom.clone();
    match &mut mod_geom {
        CutterGeometry::BullNoseEndmill {
            corner_radius_mm, ..
        } => *corner_radius_mm += 0.5,
        CutterGeometry::TaperedBallEndmill {
            taper_angle_deg, ..
        } => *taper_angle_deg += 2.0,
        CutterGeometry::ChamferMill {
            included_angle_deg, ..
        } => *included_angle_deg = 60.0,
        CutterGeometry::FaceMill {
            outside_diameter_mm,
            ..
        } => *outside_diameter_mm += 4.0,
        CutterGeometry::ThreadMill { pitch_mm, .. } => *pitch_mm += 0.25,
        CutterGeometry::LollipopEndmill {
            neck_diameter_mm, ..
        } => *neck_diameter_mm -= 0.5,
        CutterGeometry::SlotMill {
            cutting_thickness_mm,
            ..
        } => *cutting_thickness_mm += 0.5,
        CutterGeometry::DovetailCutter { side_angle_deg, .. } => *side_angle_deg = 45.0,
        _ => {}
    }

    let proj_tool = make_tool_with_geom("drift_t1", base_geom);
    let glob_tool = make_tool_with_geom("drift_t1", mod_geom);
    let machine = builtin_generic_machine();
    let mut proj = ProjectDocument::new("Drift Cutter Project");
    proj.machine_id = Some(machine.id.clone());
    proj.tools = vec![proj_tool];
    let lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "Global".to_string(),
        tools: vec![glob_tool],
    };

    world.tier3.drift_cutter = Some(cutter);
    world.tier3.drift_rotary_kind = None;
    world.tier3.drift_project = Some(proj);
    world.tier3.drift_global_lib = Some(lib);
    world.tier3.drift_machine = Some(machine);
    Ok(())
}

fn given_library_drift_machine_case(
    world: &mut BddWorld,
    drift: MachineRotaryDriftKind,
) -> Result<(), StepError> {
    let mut machine = builtin_carvera_machine();
    machine.id = "shop-rotary-drift".to_string();
    machine.is_builtin = false;
    let mut proj = ProjectDocument::new("Machine Drift Project");
    proj.setups.clear();
    proj.machine_id = Some(machine.id.clone());
    let mut setup = Setup::new("s1", "Rotary Setup", WorkOffsetSlot::G54);
    setup.post_profile = "carvera_4axis".to_string();
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    let mut lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "Global".to_string(),
        tools: Vec::new(),
    };

    match drift {
        MachineRotaryDriftKind::RotaryPostProfile => {
            setup.post_profile = "grbl".to_string();
        }
        MachineRotaryDriftKind::RotaryChuckDiameter => {
            if let Some(rot) = machine.rotary.as_mut() {
                rot.chuck_diameter_mm = 75.0;
            }
            setup.rotary.chuck_diameter = ParamLength::from_mm(55.0);
        }
        MachineRotaryDriftKind::RotaryChuckLength => {
            if let Some(rot) = machine.rotary.as_mut() {
                rot.chuck_length_mm = 50.0;
            }
            setup.rotary.chuck_length = ParamLength::from_mm(35.0);
        }
        MachineRotaryDriftKind::RotaryOn3AxisMachine => {
            machine.rotary = None;
        }
        MachineRotaryDriftKind::ToolKindMismatch => {
            setup.rotary.mode = RotaryDriveMode::Disabled3Axis;
            setup.post_profile = machine.default_post_profile.clone();
            proj.tools
                .push(flat_endmill("drift_kind_t1", 1, 6.0).build());
            lib.tools
                .push(ball_endmill("drift_kind_t1", 1, 6.0).build());
        }
    }

    proj.setups.push(setup);
    world.tier3.drift_cutter = None;
    world.tier3.drift_rotary_kind = Some(drift);
    world.tier3.drift_project = Some(proj);
    world.tier3.drift_global_lib = Some(lib);
    world.tier3.drift_machine = Some(machine);
    Ok(())
}

// ── When Actions ─────────────────────────────────────────────────────────────────────────────────

fn when_run_header_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode = require_state!(world.tier3.backplot_gcode.clone());
    let overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "tier3_header_backplot",
            gcode_text: &gcode,
            tool_overrides: &overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: BackplotStockSpec::default(),
            machine_id: None,
            target_stl_bytes: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    world.tier3.backplot_obs = Some(obs);
    Ok(())
}

fn when_validate_single_fault_project_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world.require_project()?.clone();
    let cad = world.cad_doc.clone();
    let disk_files = world.tier3.validation_project_dir_files.clone();
    let tmp_dir = if !disk_files.is_empty()
        || world.tier3.setup_fault == Some(ProjectSetupValidationFault::MissingModelFile)
    {
        let dir = std::env::temp_dir().join(format!(
            "chipbdd_t3_val_{}_{}",
            std::process::id(),
            world.rng.usize_range("t3_val_dir", 1, 999_999)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| StepError::Execution(format!("create val dir: {e}")))?;
        for (rel, bytes) in &disk_files {
            std::fs::write(dir.join(rel), bytes)
                .map_err(|e| StepError::Execution(format!("write val file '{rel}': {e}")))?;
        }
        Some(dir)
    } else {
        None
    };

    let model_ref = if tmp_dir.is_none() {
        world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
    } else {
        None
    };
    let rep =
        world
            .driver
            .validate_project(&project, tmp_dir.as_deref(), cad.as_ref(), model_ref, None);
    if let Some(ref d) = tmp_dir {
        let _ = std::fs::remove_dir_all(d);
    }
    let rep = rep?;
    world.mark_driver_exercised();
    let messages = rep
        .diagnostics
        .iter()
        .map(|d| (d.severity == DiagnosticSeverity::Error, d.message.clone()))
        .collect();
    world.tier3.validation_obs = Some(SingleFaultValidationObs {
        error_count: rep.error_count(),
        warning_count: rep.warning_count(),
        messages,
    });
    Ok(())
}

fn when_detect_library_drift(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = require_state!(world.tier3.drift_project.clone());
    let lib = require_state!(world.tier3.drift_global_lib.clone());
    let mach = world.tier3.drift_machine.clone();
    let obs = world
        .driver
        .tier3_detect_library_drift(&proj, &lib, mach.as_ref())?;
    world.mark_driver_exercised();
    world.tier3.drift_obs = Some(obs);
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_backplot_standard_cutter(
    obs: &BackplotRunObservation,
    cutter: BackplotStandardCutter,
) -> Result<(), StepError> {
    let detail = require_step!(
        obs.resolved_tool_details.get(&1),
        "T1 missing in backplot resolved_tool_details"
    );
    ensure_step!(
        detail.source == BackplotToolSource::HeaderComment,
        "expected T1 resolved from HeaderComment, got {:?}",
        detail.source
    );
    let expected = match cutter {
        BackplotStandardCutter::FlatEndmill => "flat",
        BackplotStandardCutter::BallEndmill => "ball",
        BackplotStandardCutter::BullNose => "bull",
        BackplotStandardCutter::TaperedBall => "tapered",
        BackplotStandardCutter::ChamferMill => "chamfer",
        BackplotStandardCutter::TwistDrill => "drill",
    };
    ensure_step!(
        detail.kind.to_ascii_lowercase().contains(expected),
        "expected backplot cutter kind containing '{expected}' for {cutter:?}, got '{}'",
        detail.kind
    );
    Ok(())
}

pub fn verify_backplot_specialty_cutter(
    obs: &BackplotRunObservation,
    cutter: BackplotSpecialtyCutter,
) -> Result<(), StepError> {
    let detail = require_step!(
        obs.resolved_tool_details.get(&1),
        "T1 missing in backplot resolved_tool_details"
    );
    ensure_step!(
        detail.source == BackplotToolSource::HeaderComment,
        "expected T1 resolved from HeaderComment, got {:?}",
        detail.source
    );
    let expected = match cutter {
        BackplotSpecialtyCutter::FaceMill => "face",
        BackplotSpecialtyCutter::ThreadMill => "thread",
        BackplotSpecialtyCutter::LollipopEndmill => "lollipop",
        BackplotSpecialtyCutter::SlotMill => "slot",
        BackplotSpecialtyCutter::DovetailCutter => "dovetail",
    };
    ensure_step!(
        detail.kind.to_ascii_lowercase().contains(expected),
        "expected specialty backplot cutter kind containing '{expected}' for {cutter:?}, got '{}'",
        detail.kind
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_backplot_zero_fallback_warnings(obs: &BackplotRunObservation) =>
        obs.resolved_tools.values().all(|(src, _)| *src != BackplotToolSource::FallbackDefault),
        "expected zero fallback tool resolutions, got {:?}",
        obs.resolved_tools;
}

pub fn verify_backplot_stock_mode(
    obs: &BackplotRunObservation,
    mode: BackplotHeaderStockMode,
) -> Result<(), StepError> {
    match mode {
        BackplotHeaderStockMode::TopCenter
        | BackplotHeaderStockMode::TopFrontLeft
        | BackplotHeaderStockMode::BottomBackRight => {
            ensure_step!(
                obs.stock_source == BackplotStockSource::HeaderComment
                    && (obs.stock_size_mm[0] - 80.0).abs() <= 0.5
                    && (obs.stock_size_mm[1] - 50.0).abs() <= 0.5,
                "expected 80x50 header box stock for {mode:?}, got source={:?} size={:?}",
                obs.stock_source,
                obs.stock_size_mm
            );
        }
        BackplotHeaderStockMode::FusionOffsetBlock => {
            ensure_step!(
                obs.stock_source == BackplotStockSource::HeaderComment
                    && (obs.stock_size_mm[0] - 70.0).abs() <= 0.5
                    && (obs.stock_size_mm[1] - 40.0).abs() <= 0.5,
                "expected 70x40 Fusion STOCK/BLOCK, got source={:?} size={:?}",
                obs.stock_source,
                obs.stock_size_mm
            );
        }
        BackplotHeaderStockMode::CylinderXHeader => {
            ensure_step!(
                obs.stock_source == BackplotStockSource::HeaderComment
                    && obs.stock_kind.to_ascii_lowercase().contains("cyl")
                    && obs.stock_rotary_axis == Some('A'),
                "expected cylinder header stock with A rotary axis, got kind='{}' axis={:?}",
                obs.stock_kind,
                obs.stock_rotary_axis
            );
        }
        BackplotHeaderStockMode::BAxisAutofit => {
            ensure_step!(
                obs.stock_source == BackplotStockSource::AutoFitFromToolpath
                    && obs.detected_rotary_axis == Some('B')
                    && obs.stock_kind.to_ascii_lowercase().contains("cyl"),
                "expected B-axis autofit cylinder stock, got src={:?} axis={:?} kind='{}'",
                obs.stock_source,
                obs.detected_rotary_axis,
                obs.stock_kind
            );
        }
        BackplotHeaderStockMode::CAxisAutofit => {
            ensure_step!(
                obs.stock_source == BackplotStockSource::AutoFitFromToolpath
                    && obs.detected_rotary_axis == Some('C')
                    && obs.stock_kind.to_ascii_lowercase().contains("cyl"),
                "expected C-axis autofit cylinder stock, got src={:?} axis={:?} kind='{}'",
                obs.stock_source,
                obs.detected_rotary_axis,
                obs.stock_kind
            );
        }
    }
    Ok(())
}

pub fn verify_project_setup_fault(
    obs: &SingleFaultValidationObs,
    fault: ProjectSetupValidationFault,
) -> Result<(), StepError> {
    let (expect_err, needle) = match fault {
        ProjectSetupValidationFault::UnknownMachineFallback => (false, "unknown machine_id"),
        ProjectSetupValidationFault::ModifiedModelDigest => (false, "sha-256 changed"),
        ProjectSetupValidationFault::MissingModelFile => (true, "cannot read model file"),
        ProjectSetupValidationFault::CarryoverSelfReference => (true, "self-reference"),
        ProjectSetupValidationFault::CarryoverMissingSource => (true, "does not exist"),
        ProjectSetupValidationFault::CarryoverForwardOrder => (true, "must precede"),
        ProjectSetupValidationFault::DatumPinMissingFixture => (true, "missing fixture_id"),
        ProjectSetupValidationFault::DatumPinMissingPin => (true, "missing pin_id"),
    };
    ensure_step!(
        obs.messages
            .iter()
            .any(|(is_err, msg)| *is_err == expect_err && msg.to_ascii_lowercase().contains(needle)),
        "expected severity_err={expect_err} containing '{needle}' for {fault:?}, got {:?}",
        obs.messages
    );
    Ok(())
}

pub fn verify_project_op_fault(
    obs: &SingleFaultValidationObs,
    fault: ProjectOpValidationFault,
) -> Result<(), StepError> {
    let (expect_err, needle) = match fault {
        ProjectOpValidationFault::RotaryClearanceTooSmall => (true, "rotary clearance radius"),
        ProjectOpValidationFault::RotaryWith3AxisPost => (false, "3-axis only"),
        ProjectOpValidationFault::PartRoleImportedFixture => (false, "role 'part'"),
        ProjectOpValidationFault::SafeRapidZExceedsTravel => (false, "safe-rapid clearance"),
        ProjectOpValidationFault::RestOpNoPreceding => (true, "preceding operation"),
        ProjectOpValidationFault::MissingKeepoutFixture => (true, "missing fixture_id"),
        ProjectOpValidationFault::IncompatibleClearingTool => (true, "flat endmill"),
        ProjectOpValidationFault::Surface3DOnPure2D => (true, "require a loaded 3d"),
    };
    ensure_step!(
        obs.messages
            .iter()
            .any(|(is_err, msg)| *is_err == expect_err && msg.to_ascii_lowercase().contains(needle)),
        "expected severity_err={expect_err} containing '{needle}' for {fault:?}, got {:?}",
        obs.messages
    );
    Ok(())
}

pub fn verify_library_drift_cutter(
    obs: &LibraryDriftObs,
    cutter: LibraryDriftCutterKind,
) -> Result<(), StepError> {
    let expected_field = match cutter {
        LibraryDriftCutterKind::BullNose => "corner_radius_mm",
        LibraryDriftCutterKind::TaperedBall => "taper_angle_deg",
        LibraryDriftCutterKind::ChamferMill => "included_angle_deg",
        LibraryDriftCutterKind::FaceMill => "outside_diameter_mm",
        LibraryDriftCutterKind::ThreadMill => "pitch_mm",
        LibraryDriftCutterKind::LollipopEndmill => "neck_diameter_mm",
        LibraryDriftCutterKind::SlotMill => "cutting_thickness_mm",
        LibraryDriftCutterKind::DovetailCutter => "side_angle_deg",
    };
    ensure_step!(
        obs.report
            .tool_drifts
            .iter()
            .any(|d| d.changed_fields.iter().any(|f| f == expected_field)),
        "expected tool drift field '{expected_field}' for {cutter:?}, got {:?}",
        obs.report.tool_drifts
    );
    Ok(())
}

pub fn verify_library_drift_machine_case(
    obs: &LibraryDriftObs,
    drift: MachineRotaryDriftKind,
) -> Result<(), StepError> {
    match drift {
        MachineRotaryDriftKind::ToolKindMismatch => ensure_step!(
            obs.report
                .tool_drifts
                .iter()
                .any(|d| d.changed_fields.iter().any(|f| f == "geometry.kind")),
            "expected geometry.kind tool drift, got {:?}",
            obs.report.tool_drifts
        ),
        _ => {
            let expected = match drift {
                MachineRotaryDriftKind::RotaryPostProfile => "post_profile",
                MachineRotaryDriftKind::RotaryChuckDiameter => "chuck_diameter_mm",
                MachineRotaryDriftKind::RotaryChuckLength => "chuck_length_mm",
                MachineRotaryDriftKind::RotaryOn3AxisMachine => "rotary",
                MachineRotaryDriftKind::ToolKindMismatch => unreachable!(),
            };
            ensure_step!(
                obs.report
                    .machine_field_drifts
                    .iter()
                    .any(|d| d.field.contains(expected)),
                "expected machine drift field containing '{expected}' for {drift:?}, got {:?}",
                obs.report.machine_field_drifts
            );
        }
    }
    Ok(())
}
