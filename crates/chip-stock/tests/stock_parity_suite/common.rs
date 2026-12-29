use chip_math::{DVec3, DisplayUnit};
use chip_stock::{
    RadialCutterProfile, StockVerifyTolerances, SweepChord, SweepMotion, SweepToolSpec,
};
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

pub fn make_tool_and_spec(
    id: &str,
    stickout_mm: f64,
    geometry: CutterGeometry,
) -> (Tool, SweepToolSpec) {
    let is_flat_endmill = matches!(geometry, CutterGeometry::FlatEndmill { .. });
    let tool = Tool {
        id: ToolId(id.to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: id.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm: stickout_mm,
        geometry,
        presets: Vec::new(),
    };
    let spec = SweepToolSpec {
        profile: RadialCutterProfile::from_tool(&tool),
        is_flat_endmill,
    };
    (tool, spec)
}

pub fn make_tool(id: &str, stickout_mm: f64, geometry: CutterGeometry) -> SweepToolSpec {
    make_tool_and_spec(id, stickout_mm, geometry).1
}

pub fn linear_chord(p0: DVec3, p1: DVec3, profile_idx: usize) -> SweepChord {
    SweepChord {
        motion: SweepMotion::Linear {
            p0,
            p1,
            rotary_deg_0: 0.0,
            rotary_deg_1: 0.0,
        },
        op_idx: 0,
        is_rapid: false,
        profile_idx,
        verify_tol: StockVerifyTolerances::default(),
    }
}
