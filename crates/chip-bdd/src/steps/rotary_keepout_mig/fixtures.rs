//! Domain-specific geometry builders, tool fixtures, and toolpath/driver helpers
//! for rotary, keep-out, reach, and advisor BDD scenarios.

use chip_cad::{CadDocument, CadKernel, FaceId, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, GeneratedToolpath, GeometrySelectionItem, ResolvedSetup, SegmentMotion3D, Setup,
    StockConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec3, DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};
use monstertruck_modeling::{Face, Point3, Solid, Vector3, Wire, builder};

use crate::{
    driver::{DriverSimResult, DriverSimSetupRequest},
    registry::StepError,
    steps::common::{encode_binary_stl, serialize_solid_step_bytes},
    world::BddWorld,
};

/// Builds a relieved-neck (`LollipopEndmill`) cutter for deep-pocket reach testing.
pub(super) fn make_relieved_neck_tool(
    d_mm: f64,
    neck_d_mm: f64,
    flute_mm: f64,
    neck_len_mm: f64,
    stickout_mm: f64,
) -> Tool {
    Tool {
        id: ToolId("relieved_neck".to_string()),
        tool_number: 2,
        length_offset_number: 2,
        diameter_offset_number: 2,
        name: "Relieved Neck Cutter".to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: stickout_mm,
        geometry: CutterGeometry::LollipopEndmill {
            diameter_mm: d_mm,
            neck_diameter_mm: neck_d_mm,
            neck_length_mm: neck_len_mm,
            flute_length_mm: flute_mm,
            overall_length_mm: stickout_mm + 20.0,
            shank_diameter_mm: d_mm,
            flutes: 3,
        },
        presets: Vec::new(),
    }
}

/// Builds watertight binary STL bytes for a 2-lobed rotary shaft along the X axis.
pub(super) fn build_rotary_lobe_stl_bytes(x0: f64, x1: f64, r_base: f64, r_amp: f64) -> Vec<u8> {
    let nx = 20usize;
    let nt = 36usize;
    let mut tris: Vec<[DVec3; 3]> = Vec::new();

    let pt = |ix: usize, it: usize| -> DVec3 {
        let u = ix as f64 / nx as f64;
        let x = x0 + u * (x1 - x0);
        let th = (it % nt) as f64 * (std::f64::consts::TAU / nt as f64);
        let r = r_base + r_amp * (0.5 + 0.5 * (2.0 * th).cos());
        DVec3::new(x, r * th.cos(), r * th.sin())
    };

    for ix in 0..nx {
        for it in 0..nt {
            let p00 = pt(ix, it);
            let p10 = pt(ix + 1, it);
            let p11 = pt(ix + 1, it + 1);
            let p01 = pt(ix, it + 1);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }
    let c0 = DVec3::new(x0, 0.0, 0.0);
    let c1 = DVec3::new(x1, 0.0, 0.0);
    for it in 0..nt {
        tris.push([c0, pt(0, it + 1), pt(0, it)]);
        tris.push([c1, pt(nx, it), pt(nx, it + 1)]);
    }

    encode_binary_stl(&tris)
}

/// Builds a real manifold STEP L-plate of height `pocket_depth_mm` whose single concave interior
/// corner is a 90° vertical cylindrical fillet of radius `fillet_r_mm`, with zero sharp interior
/// corners and zero narrow opposing walls.
pub(super) fn build_filleted_l_plate_step(
    file_name: &str,
    fillet_r_mm: f64,
    pocket_depth_mm: f64,
) -> Result<(CadDocument, Vec<u8>, FaceId), StepError> {
    let r = fillet_r_mm;
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(40.0, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(40.0, 20.0, 0.0));
    let p3 = builder::vertex(Point3::new(20.0 + r, 20.0, 0.0));
    let p4 = builder::vertex(Point3::new(20.0, 20.0 + r, 0.0));
    let p5 = builder::vertex(Point3::new(20.0, 40.0, 0.0));
    let p6 = builder::vertex(Point3::new(0.0, 40.0, 0.0));

    let arc_mid = Point3::new(
        20.0 + r * (1.0 - inv_sqrt2),
        20.0 + r * (1.0 - inv_sqrt2),
        0.0,
    );
    let fillet_arc = builder::circle_arc(&p3, &p4, arc_mid);

    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        fillet_arc,
        builder::line(&p4, &p5),
        builder::line(&p5, &p6),
        builder::line(&p6, &p0),
    ]
    .into();
    let bottom_face: Face = builder::try_attach_plane(vec![wire])
        .map_err(|e| StepError::Execution(format!("attach L-plate bottom face: {e}")))?;
    let solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, pocket_depth_mm));
    let step_bytes = serialize_solid_step_bytes(solid, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load filleted L-plate STEP: {e}")))?;
    let fillet_face_id = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - fillet_r_mm).abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "filleted L-plate STEP missing concave R{fillet_r_mm:.2} cylinder face"
            ))
        })?
        .id;
    Ok((doc, step_bytes, fillet_face_id))
}

/// Creates a zero-margin `RelativeBox` setup anchored at `TOP_CENTER` and resolves it against `doc`.
pub(super) fn zero_margin_setup(doc: &CadDocument) -> Result<(Setup, ResolvedSetup), StepError> {
    let mut setup = Setup::new("setup_1", "Op 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let rs = setup
        .resolve(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve reach setup: {e}")))?;
    Ok((setup, rs))
}

/// Counts non-rapid segments that sample within `min_clearance_mm` of rectangle `[rx0, ry0, rx1, ry1]`.
pub(super) fn count_cutting_samples_within_rect_clearance(
    tp: &GeneratedToolpath,
    rect: [f64; 4],
    min_clearance_mm: f64,
) -> usize {
    let [rx0, ry0, rx1, ry1] = rect;
    let mut hits = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.25).ceil() as usize).clamp(2, 64);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            let dx = (rx0 - p.x).max(0.0).max(p.x - rx1);
            let dy = (ry0 - p.y).max(0.0).max(p.y - ry1);
            if dx.hypot(dy) < min_clearance_mm {
                hits += 1;
                break;
            }
        }
    }
    hits
}

/// Shorthand for a `GeometrySelectionItem::SketchLayerAll` referencing `sketch_id`.
pub(super) fn sketch_layer_all(sketch_id: &str) -> GeometrySelectionItem {
    GeometrySelectionItem::SketchLayerAll {
        sketch_id: sketch_id.to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    }
}

/// Runs [`crate::driver::BddDriver::simulate_setup`] on a caller-owned single-setup project
/// at `cad_revision = 1` with standard resolution and default verification config, marking
/// the driver exercised.
pub(super) fn simulate_project_setup(
    world: &mut BddWorld,
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    cache: &ToolpathCache,
    model_bytes: Option<(&str, &[u8])>,
    engine: SimEngineKind,
) -> Result<DriverSimResult, StepError> {
    let sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
        project,
        0,
        cad_doc,
        1,
        cache,
        model_bytes,
        SimResolution::Standard,
        engine,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();
    Ok(sim)
}
