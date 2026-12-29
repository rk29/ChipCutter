#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, Operation, OperationGenRequest, SegmentMotion3D, Setup, StockConfig,
    WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath_with_rest,
};
use chip_fixtures::sample_cam_torture_block_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DisplayUnit, ParamLength, approx_eq};
use chip_tools::{CutterGeometry, Tool};

mod prismatic_25d;
mod rotary_and_undercut;
mod surface_3d;

pub(crate) fn point_to_seg2d_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let l2 = ab.length_squared();
    if l2 <= 1e-18 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Asserts that no `RapidMove` plunges below `min_safe_rapid_z` (except vertical chip-break/peck
/// retracts/resumes strictly coaxial with a hole center).
pub(crate) fn assert_no_plunge_rapids(
    tp: &chip_cam::GeneratedToolpath,
    min_safe_rapid_z: f64,
    allowed_hole_shafts: &[(DVec2, f64)],
) {
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) && seg.end_wcs.z < min_safe_rapid_z - 1e-3 {
            let end_xy = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
            let start_xy = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
            let in_drilled_shaft = start_xy.distance(end_xy) <= 1e-4
                && allowed_hole_shafts
                    .iter()
                    .any(|&(c, min_z)| end_xy.distance(c) <= 1e-3 && seg.end_wcs.z >= min_z - 1e-3);
            assert!(
                in_drilled_shaft,
                "UNSAFE G0 RAPID below feed/retract plane ({min_safe_rapid_z:.3} mm): {:?} -> {:?}",
                seg.start_wcs, seg.end_wcs
            );
        }
    }
}

pub(crate) fn torture_block_setup() -> (chip_cad::CadDocument, Setup, chip_cam::ResolvedSetup) {
    let step = sample_cam_torture_block_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes(
            "torture_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();

    // Anchor WCS at Model Bottom-Front-Left (0, 0, 0) so WCS coordinates match exact CAD coordinates:
    // Model Z ∈ [0..22], Stock Top Z = 23.0 mm (1 mm top facing stock), Stock XY = [-1..101] x [-1..81].
    let mut setup = Setup::new("setup_1", "Torture Block Op 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(1.0),
        side_neg_x: ParamLength::from_mm(1.0),
        side_pos_y: ParamLength::from_mm(1.0),
        side_neg_y: ParamLength::from_mm(1.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    (doc, setup, resolved)
}

pub(crate) fn find_upward_plane_z(
    doc: &chip_cad::CadDocument,
    z: f64,
    min_area: f64,
) -> chip_cad::FaceId {
    doc.faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, z, 1e-2) && f.area_mm2 >= min_area
            )
        })
        .unwrap()
        .id
}

pub(crate) fn gen_op_simple(
    doc: &chip_cad::CadDocument,
    resolved: &chip_cam::ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
) -> chip_cam::GeneratedToolpath {
    let cancel = AtomicBool::new(false);
    generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc,
        sketches: &[],
        setup: resolved,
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

pub(crate) struct FlatToolSpec<'a> {
    id: &'a str,
    tool_number: u32,
    diameter_mm: f64,
    flute_length_mm: f64,
    stickout_length_mm: f64,
    stepdown_mm: f64,
    stepover_mm: f64,
    surface_speed_m_min: f64,
    chipload_mm_tooth: f64,
}

pub(crate) fn make_flat_endmill(spec: FlatToolSpec<'_>) -> Tool {
    use chip_tools::{
        CoolantMode, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, ToolId,
    };
    Tool {
        id: ToolId(spec.id.to_string()),
        tool_number: spec.tool_number,
        length_offset_number: spec.tool_number,
        diameter_offset_number: spec.tool_number,
        name: format!("{}mm 3FL Flat", spec.diameter_mm),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: spec.stickout_length_mm,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: spec.diameter_mm,
            flute_length_mm: spec.flute_length_mm,
            overall_length_mm: spec.stickout_length_mm + 30.0,
            shank_diameter_mm: spec.diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al 6061",
            material: "Al 6061",
            diameter_mm: spec.diameter_mm,
            flutes: 3,
            surface_speed_m_min: spec.surface_speed_m_min,
            chipload_mm_tooth: spec.chipload_mm_tooth,
            default_stepdown_mm: spec.stepdown_mm,
            default_stepover_mm: spec.stepover_mm,
            coolant_override: None,
        })],
    }
}

pub(crate) fn make_rough_10mm_tool() -> Tool {
    make_flat_endmill(FlatToolSpec {
        id: "t10_rough",
        tool_number: 10,
        diameter_mm: 10.0,
        flute_length_mm: 22.0,
        stickout_length_mm: 28.0,
        stepdown_mm: 10.0,
        stepover_mm: 2.0,
        surface_speed_m_min: 260.0,
        chipload_mm_tooth: 0.05,
    })
}

pub(crate) fn make_rest_3mm_tool() -> Tool {
    make_flat_endmill(FlatToolSpec {
        id: "t8_rest_3mm",
        tool_number: 8,
        diameter_mm: 3.0,
        flute_length_mm: 12.0,
        stickout_length_mm: 18.0,
        stepdown_mm: 4.5,
        stepover_mm: 0.6,
        surface_speed_m_min: 200.0,
        chipload_mm_tooth: 0.02,
    })
}
