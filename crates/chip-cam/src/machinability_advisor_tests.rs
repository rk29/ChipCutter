#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CutterGeometry, ProjectMaterialSelection,
    SpindleDirection, ToolId, resolve_workpiece_material,
};

use crate::{HeightReference, HeightSpec, Setup, StockConfig, WorkOffsetSlot};

use super::*;

fn test_setup_with_box_stock(w: f64, d: f64, h: f64) -> Setup {
    let mut setup = Setup::new("setup_1", "Op 1", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(w),
        depth_y: ParamLength::from_mm(d),
        height_z: ParamLength::from_mm(h),
        xy_align: crate::FixedBoxXyAlign::CenterXy,
        z_align: crate::FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    setup
}

#[test]
fn bartrim_facing_failure_is_critical_and_tuned_parameters_drop_to_ok() {
    let machine = builtin_carvera_air_machine();
    let al6063 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6063_T5_ID,
    )));
    let t2 = machine.tools.iter().find(|t| t.tool_number == 2).unwrap();

    let mut setup = test_setup_with_box_stock(80.0, 25.0, 20.2);

    // Failure case: ap = 4.04 mm x ae = 0.50 mm on Ø3.175 x 25 mm LOC 1FL (28 mm stickout)
    let mut op_bad = Operation::new(
        "op_face_bad",
        "BarTrim Face (Aggressive)",
        OperationKind::Facing,
    );
    op_bad.tool_id = Some(t2.id.clone());
    op_bad.preset_id = Some("carvera_al6061_deep".to_string());
    op_bad.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_bad.heights.bottom = HeightSpec::new(HeightReference::StockTop, -8.08);
    op_bad.passes.multiple_depths = true;
    op_bad.passes.max_stepdown = ParamLength::from_mm(4.04);
    if let StrategyParams::Facing(p) = op_bad.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.50);
    }

    // Tuned safe case: ap = 2.02 mm x ae = 0.30 mm
    let mut op_safe = op_bad.clone();
    op_safe.id = "op_face_safe".to_string();
    op_safe.name = "BarTrim Face (Tuned)".to_string();
    op_safe.passes.max_stepdown = ParamLength::from_mm(2.02);
    if let StrategyParams::Facing(p) = op_safe.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.30);
    }

    setup.operations = vec![op_bad, op_safe];
    let report = analyze_setup_machinability(
        &setup,
        &machine.tools,
        &al6063,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );

    let r_bad = &report.operations[0];
    let r_safe = &report.operations[1];
    assert_eq!(
        r_bad.severity,
        MachinabilitySeverity::Critical,
        "4.04 x 0.50 BarTrim facing must be Critical, got {:?}",
        r_bad.findings
    );
    assert!(
        r_bad
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::ToolDeflectionSnap
                && f.severity == MachinabilitySeverity::Critical)
    );

    assert_eq!(
        r_safe.severity,
        MachinabilitySeverity::Ok,
        "2.02 x 0.30 tuned BarTrim facing must drop cleanly to Ok, got {:?}",
        r_safe.findings
    );

    // Applying the 1-click suggested fix to `op_bad` must reduce severity cleanly!
    let mut op_fixed = setup.operations[0].clone();
    let fix = r_bad
        .findings
        .iter()
        .find_map(|f| f.suggested_fix.clone())
        .expect("critical deflection finding must provide a 1-click fix");
    assert!(apply_machinability_fix(&mut op_fixed, &fix));
    let mut setup_fixed = test_setup_with_box_stock(80.0, 25.0, 20.2);
    setup_fixed.operations.push(op_fixed);
    let rep_fixed = analyze_setup_machinability(
        &setup_fixed,
        &machine.tools,
        &al6063,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert_eq!(
        rep_fixed.operations[0].severity,
        MachinabilitySeverity::Ok,
        "1-click fix must resolve BarTrim facing snap hazard, got {:?}",
        rep_fixed.operations[0].findings
    );
}

#[test]
fn spindle_stall_open_air_plunge_and_thin_chip_rubbing_checks() {
    let z1 = builtin_carvera_z1_machine();
    let milo = builtin_milo_1_5_machine();
    let al6061 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6061_T6_ID,
    )));
    let al6063 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6063_T5_ID,
    )));

    let em6 = Tool {
        id: ToolId("em6_3fl".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Ø6mm 3FL Carbide Flat".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 20.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 16.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    };

    // Heavy Ø6 mm full-width slotting: stalls Carvera Z1 (150 W), passes Milo (1.5 kW)
    let mut op_slot = Operation::new("op_slot", "Heavy Slot", OperationKind::Contour2D);
    op_slot.tool_id = Some(em6.id.clone());
    op_slot.feed_overrides.spindle_rpm = Some(12_000.0);
    op_slot.feed_overrides.cutting_feed_mm_min = Some(800.0);
    op_slot.feed_overrides.plunge_feed_mm_min = Some(350.0);
    op_slot.passes.max_stepdown = ParamLength::from_mm(3.0);

    let mut setup = test_setup_with_box_stock(100.0, 100.0, 20.0);
    setup.operations = vec![op_slot.clone()];

    let rep_z1 = analyze_setup_machinability(
        &setup,
        std::slice::from_ref(&em6),
        &al6061,
        &z1,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    let rep_milo = analyze_setup_machinability(
        &setup,
        std::slice::from_ref(&em6),
        &al6061,
        &milo,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert!(
        rep_z1.operations[0]
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::SpindlePowerStall
                && f.severity == MachinabilitySeverity::Critical),
        "150W Carvera Z1 must trigger Critical spindle stall: {:?}",
        rep_z1.operations[0].findings
    );
    assert!(
        !rep_milo.operations[0]
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::SpindlePowerStall),
        "1.5kW Milo must not warn on spindle power: {:?}",
        rep_milo.operations[0].findings
    );

    // Open-air plunge Info advisory fires ONLY when open_chain_extension > 0 at slow plunge feed
    let mut op_closed = Operation::new("op_closed", "Closed Profile", OperationKind::Contour2D);
    op_closed.tool_id = Some(em6.id.clone());
    op_closed.feed_overrides.spindle_rpm = Some(12_000.0);
    op_closed.feed_overrides.cutting_feed_mm_min = Some(800.0);
    op_closed.feed_overrides.plunge_feed_mm_min = Some(100.0);
    op_closed.passes.max_stepdown = ParamLength::from_mm(1.0);

    let mut op_open = op_closed.clone();
    op_open.id = "op_open".to_string();
    op_open.name = "Open Chain Edge".to_string();
    if let StrategyParams::Contour2D(p) = op_open.strategy_mut() {
        p.open_chain_extension = ParamLength::from_mm(3.0);
    }

    setup.operations = vec![op_closed, op_open];
    let rep_plunge = analyze_setup_machinability(
        &setup,
        std::slice::from_ref(&em6),
        &al6061,
        &milo,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert!(
        !rep_plunge.operations[0]
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::SlowOpenAirPlunge)
    );
    assert!(
        rep_plunge.operations[1]
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::SlowOpenAirPlunge
                && f.severity == MachinabilitySeverity::Info)
    );

    // Thin-chip rubbing & dry 6063 chip-welding warning
    let mut op_rub = Operation::new("op_rub", "Too-Light Rubbing Cut", OperationKind::Facing);
    op_rub.tool_id = Some(em6.id.clone());
    op_rub.feed_overrides.spindle_rpm = Some(15_000.0);
    op_rub.feed_overrides.cutting_feed_mm_min = Some(400.0); // fz = 0.0089 mm/tooth
    op_rub.passes.max_stepdown = ParamLength::from_mm(0.5);
    if let StrategyParams::Facing(p) = op_rub.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.25); // severe thinning -> h_max ~ 0.0035 < h_min 0.010!
    }
    setup.operations = vec![op_rub];
    let rep_rub = analyze_setup_machinability(
        &setup,
        &[em6],
        &al6063,
        &milo,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert!(
        rep_rub.operations[0]
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::ThinChipRubbingWeld
                && f.severity == MachinabilitySeverity::Warning)
    );
}

fn test_rotary_box_setup(w: f64, d: f64, h: f64) -> Setup {
    let mut setup = Setup::new("setup_rot", "Rotary Op", WorkOffsetSlot::G54);
    setup.wcs.origin = crate::WcsOriginMode::StockBoxPoint {
        anchor: crate::BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(w),
        depth_y: ParamLength::from_mm(d),
        height_z: ParamLength::from_mm(h),
        xy_align: crate::FixedBoxXyAlign::CenterXy,
        z_align: crate::FixedBoxZAlign::CenterZ,
    };
    setup.rotary.mode = crate::RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = crate::RotaryAxisKind::XAxis;
    setup
}

#[test]
fn rotary_total_depth_is_radial_never_full_diameter() {
    let machine = builtin_carvera_air_machine();
    let al6061 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6061_T6_ID,
    )));
    let tool = machine.tools.iter().find(|t| t.tool_number == 2).unwrap();

    // 60 x 40 x 40 mm box blank centered on X axis -> R_outer = hypot(20, 20) = 28.28427 mm
    let r_corner = 20.0_f64.hypot(20.0);

    // 1. Default StockTop -> ModelBottom (z = -20 mm -> r_floor = 0 mm): radial depth = R_corner
    let mut op_full = Operation::new("op_rot_full", "Rotary Rough", OperationKind::Rotary2Linear);
    op_full.tool_id = Some(tool.id.clone());
    op_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_full.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_full.passes.multiple_depths = true;
    op_full.passes.max_stepdown = ParamLength::from_mm(0.65);

    // 2. StockTop -> explicit radial floor R = 8 mm: radial depth = R_corner - 8 mm
    let mut op_collar = op_full.clone();
    op_collar.id = "op_rot_collar".to_string();
    op_collar.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 8.0);

    // 3. Explicit radial top R = 18 mm -> floor R = 8 mm: radial depth = 10 mm
    let mut op_band = op_full.clone();
    op_band.id = "op_rot_band".to_string();
    op_band.heights.top = HeightSpec::new(HeightReference::WcsOrigin, 18.0);
    op_band.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 8.0);

    let mut setup = test_rotary_box_setup(60.0, 40.0, 40.0);
    setup.operations = vec![op_full, op_collar, op_band];
    let report = analyze_setup_machinability(
        &setup,
        &machine.tools,
        &al6061,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );

    assert!(
        (report.operations[0].total_cut_depth_mm - r_corner).abs() < 1e-3,
        "rotary box StockTop->ModelBottom must resolve radial corner depth {r_corner:.3} mm (not 40 mm diameter), got {:.3} mm",
        report.operations[0].total_cut_depth_mm
    );
    assert!(
        (report.operations[1].total_cut_depth_mm - (r_corner - 8.0)).abs() < 1e-3,
        "rotary StockTop->R=8 must resolve {:.3} mm, got {:.3} mm",
        r_corner - 8.0,
        report.operations[1].total_cut_depth_mm
    );
    assert!(
        (report.operations[2].total_cut_depth_mm - 10.0).abs() < 1e-3,
        "rotary R=18->R=8 must resolve 10.0 mm, got {:.3} mm",
        report.operations[2].total_cut_depth_mm
    );

    // 4. Cylindrical blank D = 40 mm (R = 20 mm): StockTop -> StockBottom must be 20 mm radius, not 40 mm diameter
    let mut cyl_setup = Setup::new("setup_cyl", "Cyl Rotary", WorkOffsetSlot::G54);
    cyl_setup.wcs.origin = crate::WcsOriginMode::StockBoxPoint {
        anchor: crate::BoxAnchor27::VOLUMETRIC_CENTER,
    };
    cyl_setup.stock = StockConfig::FixedCylinder {
        axis: crate::StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(60.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    cyl_setup.rotary.mode = crate::RotaryDriveMode::Simultaneous4Axis;
    cyl_setup.rotary.axis = crate::RotaryAxisKind::XAxis;
    let mut op_cyl = Operation::new("op_cyl", "Cyl Rough", OperationKind::Rotary4AxisSim);
    op_cyl.tool_id = Some(tool.id.clone());
    op_cyl.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_cyl.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
    cyl_setup.operations = vec![op_cyl];
    let cyl_rep = analyze_setup_machinability(
        &cyl_setup,
        &machine.tools,
        &al6061,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert!(
        (cyl_rep.operations[0].total_cut_depth_mm - 20.0).abs() < 1e-3,
        "cylindrical rotary StockTop->StockBottom must resolve 20.0 mm radius (not 40 mm diameter), got {:.3} mm",
        cyl_rep.operations[0].total_cut_depth_mm
    );
}

#[test]
fn rotary_finishing_after_roughing_clears_false_critical_while_standalone_alerts_and_fixes() {
    let machine = builtin_carvera_air_machine();
    let al6061 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6061_T6_ID,
    )));

    let flat_rough = Tool {
        id: ToolId("rot_rough_flat".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Ø3.175mm 2FL Carbide Flat".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 22.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 3.175,
            flute_length_mm: 16.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
        presets: Vec::new(),
    };
    let ball_finish = Tool {
        id: ToolId("rot_fin_ball".to_string()),
        tool_number: 2,
        length_offset_number: 2,
        diameter_offset_number: 2,
        name: "Ø3.175mm 2FL Carbide Ball".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::BallEndmill {
            diameter_mm: 3.175,
            flute_length_mm: 25.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
        presets: Vec::new(),
    };
    let tools = vec![flat_rough.clone(), ball_finish.clone()];

    let mut op_rough = Operation::new(
        "op_rot_rough",
        "4th-Axis Rough",
        OperationKind::Rotary2Linear,
    );
    op_rough.tool_id = Some(flat_rough.id.clone());
    op_rough.feed_overrides.spindle_rpm = Some(13_000.0);
    op_rough.feed_overrides.cutting_feed_mm_min = Some(500.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(0.65);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.40);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.40);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.60);
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::StockBounds;
    }

    let mut op_finish = Operation::new(
        "op_rot_finish",
        "Simultaneous 4-Axis Finish",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.tool_id = Some(ball_finish.id.clone());
    op_finish.feed_overrides.spindle_rpm = Some(13_000.0);
    op_finish.feed_overrides.cutting_feed_mm_min = Some(800.0);
    op_finish.passes.multiple_depths = false;
    op_finish.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_finish.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.80);
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::StockBounds;
    }

    // 1. Sequence [Rough -> Single-Depth Finish]: Op 2 sees residual 0.40 + 0.15 = 0.55 mm, NOT 28.28 mm!
    let mut seq_setup = test_rotary_box_setup(60.0, 40.0, 40.0);
    seq_setup.operations = vec![op_rough.clone(), op_finish.clone()];
    let seq_rep = analyze_setup_machinability(
        &seq_setup,
        &tools,
        &al6061,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    let fin_rep = &seq_rep.operations[1];
    assert!(
        (fin_rep.axial_depth_mm - 0.55).abs() < 1e-3,
        "rotary finish following 0.40 mm roughing allowance should use ~0.55 mm effective ap, got {:.3} mm",
        fin_rep.axial_depth_mm
    );
    assert!(
        !fin_rep
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::ToolDeflectionSnap
                && f.severity == MachinabilitySeverity::Critical),
        "rotary finish after roughing must not emit false Critical tool-snap alert: {:?}",
        fin_rep.findings
    );

    // 2. Partial axial roughing window [-30, 0] does NOT cover finish [-30, +30] -> still alerts Critical!
    let mut op_partial_rough = op_rough.clone();
    if let StrategyParams::Rotary2Linear(p) = op_partial_rough.strategy_mut() {
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
        p.axial_boundary.explicit_u_start = ParamLength::from_mm(-30.0);
        p.axial_boundary.explicit_u_end = ParamLength::from_mm(0.0);
    }
    let mut partial_setup = test_rotary_box_setup(60.0, 40.0, 40.0);
    partial_setup.operations = vec![op_partial_rough, op_finish.clone()];
    let partial_rep = analyze_setup_machinability(
        &partial_setup,
        &tools,
        &al6061,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert_eq!(
        partial_rep.operations[1].severity,
        MachinabilitySeverity::Critical,
        "uncovered axial region must still alert Critical on single-depth finish"
    );

    // 3. Standalone single-depth rotary op (no roughing): MUST alert Critical & 1-click fix enables multiple_depths
    let mut solo_setup = test_rotary_box_setup(60.0, 40.0, 40.0);
    solo_setup.operations = vec![op_finish.clone()];
    let solo_rep = analyze_setup_machinability(
        &solo_setup,
        &tools,
        &al6061,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    let r_solo = &solo_rep.operations[0];
    assert!(
        (r_solo.axial_depth_mm - 20.0_f64.hypot(20.0)).abs() < 1e-3,
        "standalone single-depth rotary op should evaluate full radial depth, got {:.3} mm",
        r_solo.axial_depth_mm
    );
    assert_eq!(
        r_solo.severity,
        MachinabilitySeverity::Critical,
        "standalone single-depth rotary op on virgin box stock must trigger Critical alert: {:?}",
        r_solo.findings
    );
    let fix = r_solo
        .findings
        .iter()
        .find(|f| f.kind == MachinabilityCheckKind::ToolDeflectionSnap)
        .and_then(|f| f.suggested_fix.clone())
        .expect("standalone rotary deflection alert must offer SetMaxStepdown fix");
    assert!(matches!(fix, MachinabilityFix::SetMaxStepdown { .. }));

    let mut op_fixed = op_finish;
    assert!(!op_fixed.passes.multiple_depths);
    assert!(apply_machinability_fix(&mut op_fixed, &fix));
    assert!(
        op_fixed.passes.multiple_depths,
        "SetMaxStepdown fix must enable multiple_depths = true"
    );

    let mut fixed_setup = test_rotary_box_setup(60.0, 40.0, 40.0);
    fixed_setup.operations = vec![op_fixed];
    let fixed_rep = analyze_setup_machinability(
        &fixed_setup,
        &tools,
        &al6061,
        &machine,
        None,
        &[],
        DisplayUnit::Millimeter,
    );
    assert!(
        !fixed_rep.operations[0]
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::ToolDeflectionSnap),
        "1-click SetMaxStepdown fix must clear deflection alert on standalone rotary op, got {:?}",
        fixed_rep.operations[0].findings
    );
}

#[test]
fn preset_material_mismatch_emits_warning_fix_and_respects_overrides_and_non_mismatches() {
    use chip_tools::{
        ALUMINUM_7075_T6_ID, BRASS_C360_ID, CuttingPreset, MACHINABLE_WAX_ID,
        SurfaceSpeedPresetSpec,
    };

    let milo = builtin_milo_1_5_machine();
    let al6061 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6061_T6_ID,
    )));
    let al7075 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_7075_T6_ID,
    )));
    let brass = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(BRASS_C360_ID)));
    let wax =
        resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(MACHINABLE_WAX_ID)));

    let al_preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "al6061_rough",
        name: "Aluminum 6061 Rough",
        material: "Aluminum 6061-T6",
        diameter_mm: 6.0,
        flutes: 3,
        surface_speed_m_min: 200.0,
        chipload_mm_tooth: 0.035,
        default_stepdown_mm: 1.5,
        default_stepover_mm: 2.0,
        coolant_override: Some(CoolantMode::AirBlast),
    })
    .with_material_id(ALUMINUM_6061_T6_ID);

    let brass_preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "brass_c360_rough",
        name: "Brass C360 Rough",
        material: "Brass C360",
        diameter_mm: 6.0,
        flutes: 3,
        surface_speed_m_min: 140.0,
        chipload_mm_tooth: 0.030,
        default_stepdown_mm: 1.2,
        default_stepover_mm: 2.0,
        coolant_override: Some(CoolantMode::AirBlast),
    })
    .with_material_id(BRASS_C360_ID);

    let tool = Tool {
        id: ToolId("t_mismatch_test".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "Ø6mm 3FL Flat".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 20.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 16.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: vec![al_preset, brass_preset],
    };

    let make_op = |preset_id: &str| {
        let mut op = Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = Some(preset_id.to_string());
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(1.0);
        op
    };

    let analyze = |op: &Operation, mat: &WorkpieceMaterialProfile| {
        let mut setup = test_setup_with_box_stock(100.0, 100.0, 20.0);
        setup.operations = vec![op.clone()];
        analyze_setup_machinability(
            &setup,
            std::slice::from_ref(&tool),
            mat,
            &milo,
            None,
            &[],
            DisplayUnit::Millimeter,
        )
        .operations
        .remove(0)
    };

    // 1. Exact, FamilyFallback, and AUTO_MATERIAL_PRESET_ID must NOT emit mismatch warning
    for (label, op, mat) in [
        ("Exact", make_op("al6061_rough"), &al6061),
        ("FamilyFallback", make_op("al6061_rough"), &al7075),
        ("AutoDerived", make_op(AUTO_MATERIAL_PRESET_ID), &wax),
    ] {
        let rep = analyze(&op, mat);
        assert!(
            !rep.findings
                .iter()
                .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch),
            "{label} must not emit PresetMaterialMismatch: {:?}",
            rep.findings
        );
    }

    // 2. Mismatched preset when tool HAS a matching preset -> offers authored preset fix
    let mut op_brass = make_op("al6061_rough");
    let rep_brass = analyze(&op_brass, &brass);
    let finding_brass = rep_brass
        .findings
        .iter()
        .find(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
        .expect("aluminum preset on brass project must emit PresetMaterialMismatch");
    assert_eq!(finding_brass.severity, MachinabilitySeverity::Warning);
    let fix_brass = finding_brass
        .suggested_fix
        .clone()
        .expect("PresetMaterialMismatch must attach SetPresetId fix");
    assert!(
        matches!(
            &fix_brass,
            MachinabilityFix::SetPresetId { preset_id, .. } if preset_id == "brass_c360_rough"
        ),
        "expected fix to switch to brass_c360_rough, got {fix_brass:?}"
    );
    assert!(apply_machinability_fix(&mut op_brass, &fix_brass));
    assert_eq!(op_brass.preset_id.as_deref(), Some("brass_c360_rough"));
    let rep_brass_fixed = analyze(&op_brass, &brass);
    assert!(
        !rep_brass_fixed
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch),
        "applying SetPresetId fix must clear PresetMaterialMismatch"
    );

    // 3. Mismatched preset when tool has NO matching preset -> offers AUTO_MATERIAL_PRESET_ID
    let mut op_wax = make_op("al6061_rough");
    let rep_wax = analyze(&op_wax, &wax);
    let finding_wax = rep_wax
        .findings
        .iter()
        .find(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
        .expect("aluminum preset on machinable wax project must emit PresetMaterialMismatch");
    let fix_wax = finding_wax
        .suggested_fix
        .clone()
        .expect("mismatch without authored match must offer AUTO_MATERIAL_PRESET_ID fix");
    assert!(
        matches!(
            &fix_wax,
            MachinabilityFix::SetPresetId { preset_id, .. } if preset_id == AUTO_MATERIAL_PRESET_ID
        ),
        "expected fix to switch to AUTO_MATERIAL_PRESET_ID, got {fix_wax:?}"
    );
    assert!(apply_machinability_fix(&mut op_wax, &fix_wax));
    assert_eq!(op_wax.preset_id.as_deref(), Some(AUTO_MATERIAL_PRESET_ID));
    let rep_wax_fixed = analyze(&op_wax, &wax);
    assert!(
        !rep_wax_fixed
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch),
        "switching to AUTO_MATERIAL_PRESET_ID must clear PresetMaterialMismatch"
    );

    // 4. Manual RPM + cutting feed override suppresses mismatch warning; partial override does NOT
    let mut op_partial_override = make_op("al6061_rough");
    op_partial_override.feed_overrides.spindle_rpm = Some(10_000.0);
    let rep_partial = analyze(&op_partial_override, &wax);
    assert!(
        rep_partial
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch),
        "RPM-only override without cutting feed override must still emit PresetMaterialMismatch"
    );

    let mut op_full_override = op_partial_override;
    op_full_override.feed_overrides.cutting_feed_mm_min = Some(1_200.0);
    let rep_full = analyze(&op_full_override, &wax);
    assert!(
        !rep_full
            .findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch),
        "explicit manual RPM + cutting feed overrides must suppress PresetMaterialMismatch"
    );
}

#[test]
fn facing_with_empty_selections_infers_stock_top_to_model_top_depth() {
    let machine = chip_machines::builtin_generic_machine();
    let al6061 = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        ALUMINUM_6061_T6_ID,
    )));
    let fm = machine
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FaceMill { .. }))
        .unwrap();

    // 20 mm tall model with 1.0 mm top stock allowance -> Facing cuts 1.0 mm, NOT 21.0 mm!
    let mut setup = Setup::new("setup_1", "Top Op", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(21.0),
        round_increment_mm: None,
    };
    let mut cad = CadDocument::empty();
    cad.aabb_mm = chip_math::Aabb3 {
        min: chip_math::DVec3::new(0.0, 0.0, 0.0),
        max: chip_math::DVec3::new(100.0, 80.0, 20.0),
    };
    let resolved = setup.resolve(&cad, DisplayUnit::Millimeter).unwrap();

    let mut op = Operation::new("op_face", "Face Stock Top", OperationKind::Facing);
    op.tool_id = Some(fm.id.clone());
    op.preset_id = fm.presets.first().map(|p| p.id.clone());
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(0.5);

    let ctx = OperationMachinabilityContext {
        setup_id: &setup.id,
        setup_name: &setup.name,
        resolved_setup: Some(&resolved),
        cad_doc: Some(&cad),
        sketches: &[],
        material: &al6061,
        machine: &machine,
        display_unit: DisplayUnit::Millimeter,
        preceding_rotary_allowance_mm: None,
    };
    let rep = analyze_operation_machinability(&op, Some(fm), &ctx);
    let mrr = rep.metrics.as_ref().expect("metrics").mrr_cm3_min;
    assert!(
        (mrr - 9.36).abs() < 1.0,
        "expected ~9.36 cm^3/min MRR for 0.5 mm facing pass across 1.0 mm top allowance, got {mrr:.2}"
    );
    assert!(
        !rep.findings
            .iter()
            .any(|f| f.kind == MachinabilityCheckKind::SpindlePowerStall),
        "0.5 mm decking pass must not falsely trigger SpindlePowerStall: {:?}",
        rep.findings
    );

    // Even with a large max_stepdown (default tool_d * 0.5 = 19 mm), inferred Facing depth must be
    // clamped to stock_top - model_top (1.0 mm -> ~18.7 cm^3/min), NOT stock_top - model_bottom!
    op.passes.max_stepdown = ParamLength::from_mm(19.0);
    let rep_full_top = analyze_operation_machinability(&op, Some(fm), &ctx);
    let mrr_top = rep_full_top.metrics.as_ref().expect("metrics").mrr_cm3_min;
    assert!(
        (mrr_top - 18.72).abs() < 1.5,
        "expected ~18.72 cm^3/min MRR for 1.0 mm top allowance (not full billet height), got {mrr_top:.2}"
    );
}

#[test]
fn operation_report_warning_or_critical_helpers_ignore_info_and_ok_and_pick_highest() {
    let mut rep = OperationMachinabilityReport {
        setup_id: "s1".to_string(),
        setup_name: "Setup 1".to_string(),
        op_id: "op1".to_string(),
        op_name: "Pocket".to_string(),
        op_kind: OperationKind::Pocket2D,
        tool_id: None,
        tool_name: None,
        suppressed: false,
        severity: MachinabilitySeverity::Ok,
        axial_depth_mm: 2.0,
        radial_engagement_mm: 2.0,
        total_cut_depth_mm: 4.0,
        metrics: None,
        findings: vec![MachinabilityFinding {
            severity: MachinabilitySeverity::Info,
            kind: MachinabilityCheckKind::SlowOpenAirPlunge,
            title: "Slow plunge".to_string(),
            detail: "info only".to_string(),
            suggested_fix: None,
        }],
    };
    assert_eq!(rep.warning_or_critical_count(), 0);
    assert!(rep.highest_warning_or_critical().is_none());

    rep.findings.push(MachinabilityFinding {
        severity: MachinabilitySeverity::Warning,
        kind: MachinabilityCheckKind::ThinChipRubbingWeld,
        title: "Thin chip warning".to_string(),
        detail: "warning detail".to_string(),
        suggested_fix: None,
    });
    assert_eq!(rep.warning_or_critical_count(), 1);
    assert_eq!(
        rep.highest_warning_or_critical().unwrap().title,
        "Thin chip warning"
    );

    rep.findings.push(MachinabilityFinding {
        severity: MachinabilitySeverity::Critical,
        kind: MachinabilityCheckKind::ToolDeflectionSnap,
        title: "Tool snap critical".to_string(),
        detail: "critical detail".to_string(),
        suggested_fix: None,
    });
    assert_eq!(rep.warning_or_critical_count(), 2);
    let top = rep.highest_warning_or_critical().unwrap();
    assert_eq!(top.severity, MachinabilitySeverity::Critical);
    assert_eq!(top.title, "Tool snap critical");
}
