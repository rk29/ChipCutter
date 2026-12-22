//! Cutter geometry construction and in-place field editing for `tools add` / `tools edit`.

use chip_tools::CutterGeometry;

use super::args::{ToolsAddArgs, ToolsEditArgs};

pub(super) fn build_cutter_geometry(
    args: &ToolsAddArgs,
) -> Result<(CutterGeometry, &'static str), String> {
    let d = args.diameter;
    let flutes = args.flutes;
    let shank = args.shank_diameter.unwrap_or(d);
    let kind_slug = args.tool_type.trim().to_ascii_lowercase().replace('_', "-");
    let geom = match kind_slug.as_str() {
        "flat" | "flat-endmill" | "endmill" => {
            let fl = args.flute_length.unwrap_or((d * 3.0).max(8.0));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(50.0));
            (
                CutterGeometry::FlatEndmill {
                    diameter_mm: d,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "flat",
            )
        }
        "bull-nose" | "bullnose" | "bull-nose-endmill" => {
            let fl = args.flute_length.unwrap_or((d * 3.0).max(8.0));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(50.0));
            let cr = args.corner_radius.unwrap_or((d * 0.1).min(d * 0.4));
            (
                CutterGeometry::BullNoseEndmill {
                    diameter_mm: d,
                    corner_radius_mm: cr,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "bull",
            )
        }
        "ball" | "ball-endmill" => {
            let fl = args.flute_length.unwrap_or((d * 3.0).max(8.0));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(50.0));
            (
                CutterGeometry::BallEndmill {
                    diameter_mm: d,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "ball",
            )
        }
        "tapered-ball" | "tapered-ball-endmill" | "tapered-ball-nose" => {
            let tip = args.tip_diameter.unwrap_or(d);
            let taper = args.taper_angle.unwrap_or(5.0);
            let (_, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(tip, taper);
            let fl = args
                .flute_length
                .unwrap_or_else(|| (tip * 15.0).clamp(12.0, 25.0).max(z_tan + 0.5));
            let oal = args.overall_length.unwrap_or((fl * 2.5).max(38.0));
            let tb_shank = args.shank_diameter.unwrap_or_else(|| tip.max(3.175));
            (
                CutterGeometry::TaperedBallEndmill {
                    tip_diameter_mm: tip,
                    taper_angle_deg: taper,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: tb_shank,
                    flutes,
                },
                "tapered_ball",
            )
        }
        "chamfer" | "chamfer-mill" | "vbit" | "spot" => {
            let fl = args.flute_length.unwrap_or((d * 1.5).max(6.0));
            let oal = args.overall_length.unwrap_or((fl * 3.0).max(50.0));
            (
                CutterGeometry::ChamferMill {
                    diameter_mm: d,
                    tip_diameter_mm: args.tip_diameter.unwrap_or(0.2),
                    included_angle_deg: args.included_angle.unwrap_or(90.0),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "chamfer",
            )
        }
        "drill" | "twist-drill" => {
            let fl = args.flute_length.unwrap_or((d * 6.0).max(20.0));
            let oal = args.overall_length.unwrap_or((fl * 1.6).max(60.0));
            (
                CutterGeometry::TwistDrill {
                    diameter_mm: d,
                    point_angle_deg: args.point_angle.unwrap_or(118.0),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes: args.flutes.max(2),
                },
                "drill",
            )
        }
        "face-mill" | "facemill" | "face" => {
            let fl = args.flute_length.unwrap_or(8.0);
            let oal = args.overall_length.unwrap_or(45.0);
            (
                CutterGeometry::FaceMill {
                    cutting_diameter_mm: d,
                    outside_diameter_mm: args.outside_diameter.unwrap_or(d + 2.0),
                    corner_radius_mm: args.corner_radius.unwrap_or(0.4),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: args.shank_diameter.unwrap_or(12.0),
                    flutes,
                },
                "face",
            )
        }
        "thread-mill" | "threadmill" | "thread" => {
            let pitch = args.pitch.unwrap_or(1.25);
            let teeth = args.teeth_count.unwrap_or(1);
            let fl = args.flute_length.unwrap_or(pitch * (teeth as f64));
            let nl = args.neck_length.unwrap_or((fl * 3.0).max(16.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(50.0));
            let nd = args.neck_diameter.unwrap_or(d * 0.55);
            (
                CutterGeometry::ThreadMill {
                    diameter_mm: d,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    pitch_mm: pitch,
                    teeth_count: teeth,
                    thread_angle_deg: args.thread_angle.unwrap_or(60.0),
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "thread",
            )
        }
        "lollipop" | "lollipop-endmill" => {
            let fl = args.flute_length.unwrap_or(d * 0.9);
            let nl = args.neck_length.unwrap_or((d * 3.0).max(18.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(55.0));
            let nd = args.neck_diameter.unwrap_or(d * 0.55);
            (
                CutterGeometry::LollipopEndmill {
                    diameter_mm: d,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    flute_length_mm: fl,
                    overall_length_mm: oal,
                    shank_diameter_mm: shank,
                    flutes,
                },
                "lollipop",
            )
        }
        "slot-mill" | "slotmill" | "tslot" | "t-slot" => {
            let ct = args.cutting_thickness.or(args.flute_length).unwrap_or(3.0);
            let nl = args.neck_length.unwrap_or((ct * 4.0).max(16.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(55.0));
            let nd = args.neck_diameter.unwrap_or(d * 0.45);
            (
                CutterGeometry::SlotMill {
                    diameter_mm: d,
                    cutting_thickness_mm: ct,
                    corner_radius_mm: args.corner_radius.unwrap_or(0.0),
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    overall_length_mm: oal,
                    shank_diameter_mm: args.shank_diameter.unwrap_or(nd.max(6.0)),
                    flutes,
                },
                "slot",
            )
        }
        "dovetail" | "dovetail-cutter" => {
            let ch = args.cutting_height.or(args.flute_length).unwrap_or(5.0);
            let side = args.side_angle.unwrap_or(60.0);
            let cr = args.corner_radius.unwrap_or(0.0);
            let top_d = CutterGeometry::dovetail_top_diameter_mm(d, side, ch, cr);
            let nd = args.neck_diameter.unwrap_or((top_d * 0.85).max(1.0));
            let nl = args.neck_length.unwrap_or((ch * 3.0).max(16.0));
            let oal = args.overall_length.unwrap_or((nl * 2.5).max(55.0));
            (
                CutterGeometry::DovetailCutter {
                    diameter_mm: d,
                    side_angle_deg: side,
                    cutting_height_mm: ch,
                    corner_radius_mm: cr,
                    neck_diameter_mm: nd,
                    neck_length_mm: nl,
                    overall_length_mm: oal,
                    shank_diameter_mm: args.shank_diameter.unwrap_or(nd.max(6.0)),
                    flutes,
                },
                "dovetail",
            )
        }
        other => {
            return Err(format!(
                "unknown --type '{other}'; expected flat, bull-nose, ball, tapered-ball, chamfer, drill, face-mill, thread-mill, lollipop, slot-mill, or dovetail"
            ));
        }
    };
    Ok(geom)
}

pub(super) fn apply_geometry_edits(geom: &mut CutterGeometry, args: &ToolsEditArgs) {
    match geom {
        CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        }
        | CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.tip_diameter.or(args.diameter) {
                *tip_diameter_mm = v;
            }
            if let Some(v) = args.taper_angle {
                *taper_angle_deg = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::BullNoseEndmill {
            diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::ChamferMill {
            diameter_mm,
            tip_diameter_mm,
            included_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.tip_diameter {
                *tip_diameter_mm = v;
            }
            if let Some(v) = args.included_angle {
                *included_angle_deg = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::TwistDrill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::ThreadMill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::LollipopEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::FaceMill {
            cutting_diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *cutting_diameter_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *cutting_thickness_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
        CutterGeometry::DovetailCutter {
            diameter_mm,
            cutting_height_mm,
            corner_radius_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.diameter {
                *diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *cutting_height_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            if let Some(v) = args.flutes {
                *flutes = v;
            }
        }
    }
}
