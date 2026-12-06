//! Domain-specific geometry builders, tool fixtures, and clearance helpers for
//! fixture/keep-out avoidance and reach inspection BDD scenarios.

use chip_cad::{CadDocument, CadKernel, FaceId, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, GeneratedToolpath, ResolvedSetup, SegmentMotion3D, Setup, StockConfig,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use monstertruck_modeling::{Face, Point3, Solid, Vector3, Wire, builder};

use crate::{builders::geometry::serialize_solid_step_bytes, registry::StepError};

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
