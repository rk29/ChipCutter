#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{CadDocument, MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, Operation, OperationGenRequest, OperationKind,
    RotaryAxisKind, RotaryDriveMode, Setup, StockAxis, StockConfig, StrategyParams, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_fixtures::sample_helical_flute_shaft_stl_bytes;
use chip_math::{DisplayUnit, ParamLength};
use chip_sim::{MachineKinematicsConfig, SimOperationInput, SimulationTimeline};
use chip_tools::{CutterGeometry, default_starter_tool_library};

fn load_rotary_flute_cad() -> CadDocument {
    let stl = sample_helical_flute_shaft_stl_bytes();
    load_mesh_cad_document(
        "helical_flute_shaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .unwrap()
}

fn rotary_setup() -> Setup {
    let mut setup = Setup::new(
        "setup_rot_parity",
        "Rotary Parity Setup",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(42.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    setup
}

fn assert_within_10_pct(label: &str, est_sec: f64, sim_sec: f64) {
    assert!(
        est_sec > 5.0 && sim_sec > 5.0,
        "{label}: expected non-trivial rotary cycle time (>5s), got est={est_sec:.2}s sim={sim_sec:.2}s"
    );
    let rel_err = (est_sec - sim_sec).abs() / sim_sec.max(1e-6);
    assert!(
        rel_err <= 0.10,
        "{label}: GeneratedToolpath est ({est_sec:.2}s) diverged from chip-sim ({sim_sec:.2}s) by {:.1}% (must be <= 10%)",
        rel_err * 100.0
    );
}

#[test]
fn m122_rotary2linear_and_rotary4axis_sim_cycle_time_matches_sim_within_10_pct() {
    let doc = load_rotary_flute_cad();
    let lib = default_starter_tool_library();
    let ball_tool = lib
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::BallEndmill { diameter_mm, .. } if (diameter_mm - 6.0).abs() < 0.5
            )
        })
        .unwrap_or(&lib.tools[0])
        .clone();

    let mut setup = rotary_setup();
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let cancel = AtomicBool::new(false);

    // 1. Rotary2Linear operation
    let mut op_r2l = Operation::new("op_r2l", "Rotary 2-Linear", OperationKind::Rotary2Linear);
    op_r2l.tool_id = Some(ball_tool.id.clone());
    op_r2l.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_r2l.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_r2l.passes.multiple_depths = true;
    op_r2l.passes.max_stepdown = ParamLength::from_mm(4.0);
    if let StrategyParams::Rotary2Linear(p) = op_r2l.strategy_mut() {
        p.stepover = ParamLength::from_mm(4.0);
    }

    // 2. Rotary4AxisSim operation
    let mut op_4ax = Operation::new("op_4ax", "Rotary 4-Axis Sim", OperationKind::Rotary4AxisSim);
    op_4ax.tool_id = Some(ball_tool.id.clone());
    op_4ax.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_4ax.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_4ax.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_4ax.strategy_mut() {
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(6.0);
    }

    let mut prev_est_by_op = [0.0_f64; 2];
    for (rate_idx, &rot_rate_deg_min) in [3_600.0_f64, 900.0_f64].iter().enumerate() {
        let kin = MachineKinematicsConfig {
            max_rotary_rate_deg_min: rot_rate_deg_min,
            tool_change_time_sec: 12.0, // non-zero ATC to verify comparison excludes ATC
            ..MachineKinematicsConfig::default()
        };

        for (op_idx, (tag, op)) in [("Rotary2Linear", &op_r2l), ("Rotary4AxisSim", &op_4ax)]
            .iter()
            .enumerate()
        {
            let req = OperationGenRequest {
                doc: &doc,
                sketches: &[],
                setup: &resolved,
                op,
                tool: &ball_tool,
                clearing_tool: None,
                display_unit: DisplayUnit::Millimeter,
                is_first_tool_in_setup: true,
                upstream_rest: &[],
                carryover_stock: None,
                fixtures: &[],
                shared_avoid_regions: &[],
                cancel: &cancel,
            };
            let tp = req.generate_with_rotary_rate(rot_rate_deg_min).unwrap();
            let sim_in = SimOperationInput::from_operation(op, &ball_tool, &tp);
            let timeline = SimulationTimeline::from_operations(&[sim_in], kin);
            let sim_motion_sec = timeline.total_time_sec - timeline.total_tool_change_time_sec;
            eprintln!(
                "[M122 parity] {tag} @ {rot_rate_deg_min:.0} deg/min: est={:.2}s sim={:.2}s (diff={:+.2}%)",
                tp.stats.total_est_time_sec,
                sim_motion_sec,
                ((tp.stats.total_est_time_sec - sim_motion_sec) / sim_motion_sec) * 100.0
            );
            assert_within_10_pct(
                &format!("{tag} @ {rot_rate_deg_min:.0} deg/min"),
                tp.stats.total_est_time_sec,
                sim_motion_sec,
            );
            if rate_idx == 0 {
                prev_est_by_op[op_idx] = tp.stats.total_est_time_sec;
            } else {
                assert!(
                    tp.stats.total_est_time_sec > prev_est_by_op[op_idx] * 1.5,
                    "{tag}: lowering max_rotary_rate from 3600 to 900 deg/min must substantially increase est_time_sec ({:.2}s vs {:.2}s)",
                    tp.stats.total_est_time_sec,
                    prev_est_by_op[op_idx]
                );
            }
        }
    }
}
