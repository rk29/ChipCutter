#![allow(dead_code)]

use std::sync::atomic::AtomicBool;

use chip_cad::{CadDocument, MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath, Operation, OperationGenRequest,
    ResolvedFixtureSolid, ResolvedSetup, StockConfig, UpstreamSweptInput,
    generate_operation_toolpath_with_rest,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, Tool, ToolId,
    default_starter_tool_library,
};

pub fn sim_op<'a>(
    op_id: &'a str,
    op_name: &'a str,
    tool: &'a Tool,
    fallback_spindle_rpm: f64,
    toolpath: &'a GeneratedToolpath,
) -> SimOperationInput<'a> {
    SimOperationInput {
        op_id,
        op_name,
        tool,
        fallback_spindle_rpm,
        toolpath,
        intentional_edge_break_mm: 0.0,
        source_provenance: None,
    }
}

pub fn sim_std_cpu(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    operations: &[SimOperationInput<'_>],
    engine: SimEngineKind,
) -> SetupSimulationResult {
    run_sim(
        doc,
        setup,
        operations,
        SimResolution::Standard,
        engine,
        SimComputeBackendChoice::Cpu,
    )
}

pub fn run_sim(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    operations: &[SimOperationInput<'_>],
    resolution: SimResolution,
    engine: SimEngineKind,
    backend_choice: SimComputeBackendChoice,
) -> SetupSimulationResult {
    run_setup_simulation(&SetupSimulationInput {
        resolution,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        engine,
        backend_choice,
        ..SetupSimulationInput::new(doc, setup, operations)
    })
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
pub fn run_sim_with_fixtures(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    fixtures: &[ResolvedFixtureSolid],
    operations: &[SimOperationInput<'_>],
    resolution: SimResolution,
    kinematics: MachineKinematicsConfig,
    verify_config: SimVerificationConfig,
    engine: SimEngineKind,
    backend_choice: SimComputeBackendChoice,
) -> SetupSimulationResult {
    run_setup_simulation(&SetupSimulationInput {
        fixtures,
        resolution,
        kinematics,
        verify_config,
        engine,
        backend_choice,
        ..SetupSimulationInput::new(doc, setup, operations)
    })
    .unwrap()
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

pub fn make_test_tool(
    id: &str,
    tool_number: u32,
    name: &str,
    default_coolant: CoolantMode,
    stickout_length_mm: f64,
    geometry: CutterGeometry,
    presets: Vec<CuttingPreset>,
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
        default_coolant,
        stickout_length_mm,
        geometry,
        presets,
    }
}

pub fn gen_op_simple(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
) -> GeneratedToolpath {
    gen_op_with_rest(doc, setup, op, tool, is_first, &[])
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

pub fn build_binary_stl(tris: &[([f32; 3], [f32; 3], [f32; 3])]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(84 + tris.len() * 50);
    buf.extend_from_slice(&[0u8; 80]);
    buf.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &(v0, v1, v2) in tris {
        let ux = v1[0] - v0[0];
        let uy = v1[1] - v0[1];
        let uz = v1[2] - v0[2];
        let vx = v2[0] - v0[0];
        let vy = v2[1] - v0[1];
        let vz = v2[2] - v0[2];
        let nx = uy * vz - uz * vy;
        let ny = uz * vx - ux * vz;
        let nz = ux * vy - uy * vx;
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        for c in [nx / len, ny / len, nz / len] {
            buf.extend_from_slice(&c.to_le_bytes());
        }
        for v in [v0, v1, v2] {
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        buf.extend_from_slice(&0u16.to_le_bytes());
    }
    buf
}

pub fn loft_rings_and_caps_to_cad(
    name: &str,
    rings: &[Vec<[f32; 3]>],
    c0: [f32; 3],
    c1: [f32; 3],
) -> CadDocument {
    let n_seg = rings[0].len();
    let mut tris = Vec::new();
    for s in 0..(rings.len() - 1) {
        let ra = &rings[s];
        let rb = &rings[s + 1];
        for i in 0..n_seg {
            let j = (i + 1) % n_seg;
            tris.push((ra[i], ra[j], rb[j]));
            tris.push((ra[i], rb[j], rb[i]));
        }
    }
    let r_first = &rings[0];
    let r_last = &rings[rings.len() - 1];
    for i in 0..n_seg {
        let j = (i + 1) % n_seg;
        tris.push((c0, r_first[j], r_first[i]));
        tris.push((c1, r_last[i], r_last[j]));
    }
    let stl = build_binary_stl(&tris);
    load_mesh_cad_document(name, &stl, &MeshImportOptions::default())
        .unwrap_or_else(|e| panic!("load programmatic {name} STL: {e}"))
}

pub fn make_flat_3175_tool(
    id: &str,
    name: &str,
    tool_number: Option<u32>,
    stickout_mm: Option<f64>,
) -> Tool {
    let lib = default_starter_tool_library();
    let mut t = lib
        .tools
        .iter()
        .find(|tool| {
            matches!(
                tool.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. } if diameter_mm < 4.0
            )
        })
        .or_else(|| {
            lib.tools
                .iter()
                .find(|tool| matches!(tool.geometry, CutterGeometry::FlatEndmill { .. }))
        })
        .expect("flat endmill in starter library")
        .clone();
    t.id = ToolId(id.to_string());
    t.name = name.to_string();
    if let Some(n) = tool_number {
        t.tool_number = n;
    }
    if let Some(s) = stickout_mm {
        t.stickout_length_mm = s;
    }
    t.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: 3.175,
        flute_length_mm: 24.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 3.175,
        flutes: 3,
    };
    t
}
