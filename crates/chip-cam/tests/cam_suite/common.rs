#![allow(dead_code)]

use std::sync::atomic::AtomicBool;

use chip_cad::CadDocument;
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath, MotionRole, Operation, OperationGenRequest,
    ResolvedSetup, SegmentMotion3D, StockConfig, ToolpathSegment3D, UpstreamSweptInput,
    generate_operation_toolpath_with_rest,
};
use chip_math::{Aabb3, DVec3, DisplayUnit, ParamLength};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
};
use chip_sketch::SketchLayer;
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

pub fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

pub fn assert_first_plunge_in_free_air(
    tp: &GeneratedToolpath,
    stock_aabb: Aabb3,
    tool_r: f64,
    label: &str,
) {
    let first_plunge = tp
        .segments_wcs
        .iter()
        .find(|s| seg_role(s) == Some(MotionRole::Plunge))
        .unwrap_or_else(|| panic!("{label}: expected at least one Plunge segment"));
    let px = first_plunge.end_wcs.x;
    let py = first_plunge.end_wcs.y;
    let outside_x = px < stock_aabb.min.x - tool_r + 0.15 || px > stock_aabb.max.x + tool_r - 0.15;
    let outside_y = py < stock_aabb.min.y - tool_r + 0.15 || py > stock_aabb.max.y + tool_r - 0.15;
    assert!(
        outside_x || outside_y,
        "{label}: first plunge ({px:.2}, {py:.2}) must enter from free air outside stock [{:.1}..{:.1}] x [{:.1}..{:.1}] + R={tool_r:.1}",
        stock_aabb.min.x,
        stock_aabb.max.x,
        stock_aabb.min.y,
        stock_aabb.max.y
    );
}

pub fn encode_test_stl(tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

pub fn push_box_tris(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
) {
    let v = [
        DVec3::new(x0, y0, z0),
        DVec3::new(x1, y0, z0),
        DVec3::new(x1, y1, z0),
        DVec3::new(x0, y1, z0),
        DVec3::new(x0, y0, z1),
        DVec3::new(x1, y0, z1),
        DVec3::new(x1, y1, z1),
        DVec3::new(x0, y1, z1),
    ];
    let quads = [
        [0, 3, 2, 1], // -Z
        [4, 5, 6, 7], // +Z
        [0, 1, 5, 4], // -Y
        [2, 3, 7, 6], // +Y
        [0, 4, 7, 3], // -X
        [1, 2, 6, 5], // +X
    ];
    for [a, b, c, d] in quads {
        tris.push([v[a], v[b], v[c]]);
        tris.push([v[a], v[c], v[d]]);
    }
}

pub fn make_ball_tool(
    id: &str,
    tool_number: u32,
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
        name: format!("{diameter_mm:.1}mm 2FL Carbide Ball Endmill"),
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
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061_3d_finish",
            name: "Aluminum 6061 - 3D Finish",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.020,
            default_stepdown_mm: 0.8,
            default_stepover_mm: 0.5,
            coolant_override: Some(CoolantMode::Mist),
        })],
    }
}

#[allow(clippy::too_many_arguments)]
pub fn make_flat_tool(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    flute_length_mm: f64,
    shank_diameter_mm: f64,
    stickout_length_mm: f64,
    overall_length_mm: f64,
    surface_speed_m_min: f64,
    chipload_mm_tooth: f64,
    default_stepdown_mm: f64,
    default_stepover_mm: f64,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.1}mm Flat Endmill"),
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
            shank_diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al 6061",
            material: "Al 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min,
            chipload_mm_tooth,
            default_stepdown_mm,
            default_stepover_mm,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

pub fn gen_op(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
) -> GeneratedToolpath {
    gen_op_simple(doc, &[], setup, op, tool, true)
}

pub fn gen_op_simple(
    doc: &CadDocument,
    sketches: &[SketchLayer],
    setup: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
) -> GeneratedToolpath {
    let cancel = AtomicBool::new(false);
    generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc,
        sketches,
        setup,
        op,
        tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: is_first,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap()
}

pub fn gen_op_with_rest(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
    upstream_rest: &[UpstreamSweptInput],
) -> GeneratedToolpath {
    let cancel = AtomicBool::new(false);
    generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc,
        sketches: &[],
        setup,
        op,
        tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: is_first,
        upstream_rest,
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap()
}

pub fn run_sim_simple(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    ops: &[SimOperationInput<'_>],
    engine: SimEngineKind,
    resolution: SimResolution,
    backend_choice: SimComputeBackendChoice,
) -> SetupSimulationResult {
    let input = SetupSimulationInput {
        kinematics: MachineKinematicsConfig::default(),
        resolution,
        verify_config: SimVerificationConfig::default(),
        engine,
        backend_choice,
        ..SetupSimulationInput::new(doc, setup, ops)
    };
    run_setup_simulation(&input).unwrap()
}

pub fn rel_box_stock(xy: f64, top_z: f64, bot_z: f64) -> StockConfig {
    StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy),
        side_neg_x: ParamLength::from_mm(xy),
        side_pos_y: ParamLength::from_mm(xy),
        side_neg_y: ParamLength::from_mm(xy),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_z),
        bottom_offset_z: ParamLength::from_mm(bot_z),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    }
}

pub fn fixed_box_stock(
    width_x: f64,
    depth_y: f64,
    height_z: f64,
    xy_align: FixedBoxXyAlign,
    z_align: FixedBoxZAlign,
) -> StockConfig {
    StockConfig::FixedBox {
        width_x: ParamLength::from_mm(width_x),
        depth_y: ParamLength::from_mm(depth_y),
        height_z: ParamLength::from_mm(height_z),
        xy_align,
        z_align,
    }
}
