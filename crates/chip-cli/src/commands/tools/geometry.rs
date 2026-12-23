//! Cutter geometry construction and in-place field editing for `tools add` / `tools edit`.

use chip_tools::{CutterGeometry, CutterKind};

use super::args::{ToolsAddArgs, ToolsEditArgs};

pub(super) fn build_cutter_geometry(
    args: &ToolsAddArgs,
) -> Result<(CutterGeometry, &'static str), String> {
    let kind = CutterKind::from_slug(&args.tool_type)?;
    let d = args.diameter;
    let base_d = if kind == CutterKind::TaperedBallEndmill {
        args.tip_diameter.unwrap_or(d)
    } else {
        d
    };
    let mut geom = CutterGeometry::default_for_kind(kind, base_d);

    match &mut geom {
        CutterGeometry::FlatEndmill {
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::BallEndmill {
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*flute_length_mm * 2.5).max(50.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::BullNoseEndmill {
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*flute_length_mm * 2.5).max(50.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.taper_angle {
                *taper_angle_deg = v;
            }
            let (_, z_tan) =
                CutterGeometry::tapered_ball_tangent_point_mm(*tip_diameter_mm, *taper_angle_deg);
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            } else {
                *flute_length_mm = flute_length_mm.max(z_tan + 0.5);
            }
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*flute_length_mm * 2.5).max(38.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::ChamferMill {
            tip_diameter_mm,
            included_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.tip_diameter {
                *tip_diameter_mm = v;
            }
            if let Some(v) = args.included_angle {
                *included_angle_deg = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*flute_length_mm * 3.0).max(50.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::TwistDrill {
            point_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.point_angle {
                *point_angle_deg = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*flute_length_mm * 1.6).max(60.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            // Keep canonical 2-flute drill default when CLI `--flutes` stays at its 3-flute default.
            if args.flutes != 3 {
                *flutes = args.flutes;
            }
        }
        CutterGeometry::FaceMill {
            outside_diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.outside_diameter {
                *outside_diameter_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            }
            if let Some(v) = args.overall_length {
                *overall_length_mm = v;
            } else {
                *overall_length_mm = overall_length_mm.max(*flute_length_mm);
            }
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::ThreadMill {
            neck_diameter_mm,
            neck_length_mm,
            pitch_mm,
            teeth_count,
            thread_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.pitch {
                *pitch_mm = v;
            }
            if let Some(v) = args.teeth_count {
                *teeth_count = v;
            }
            if let Some(v) = args.thread_angle {
                *thread_angle_deg = v;
            }
            if let Some(v) = args.neck_diameter {
                *neck_diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            } else if args.pitch.is_some() || args.teeth_count.is_some() {
                *flute_length_mm = *pitch_mm * f64::from(*teeth_count);
            }
            *neck_length_mm = args.neck_length.unwrap_or_else(|| {
                (*flute_length_mm * 3.0)
                    .max(16.0)
                    .max(*flute_length_mm + 1.0)
            });
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*neck_length_mm * 2.5).max(50.0).max(*neck_length_mm + 4.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::LollipopEndmill {
            diameter_mm,
            neck_diameter_mm,
            neck_length_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.neck_diameter {
                *neck_diameter_mm = v;
            }
            if let Some(v) = args.flute_length {
                *flute_length_mm = v;
            } else if args.neck_diameter.is_some() {
                *flute_length_mm =
                    CutterGeometry::lollipop_sphere_height_mm(*diameter_mm, *neck_diameter_mm);
            }
            *neck_length_mm = args
                .neck_length
                .unwrap_or_else(|| (*diameter_mm * 3.0).max(18.0).max(*flute_length_mm + 1.0));
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*neck_length_mm * 2.5).max(55.0).max(*neck_length_mm + 4.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::SlotMill {
            cutting_thickness_mm,
            corner_radius_mm,
            neck_diameter_mm,
            neck_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = args.cutting_thickness.or(args.flute_length) {
                *cutting_thickness_mm = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.neck_diameter {
                *neck_diameter_mm = v;
            }
            *neck_length_mm = args.neck_length.unwrap_or_else(|| {
                (*cutting_thickness_mm * 4.0)
                    .max(16.0)
                    .max(*cutting_thickness_mm + 1.0)
            });
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*neck_length_mm * 2.5).max(55.0).max(*neck_length_mm + 4.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            }
            *flutes = args.flutes;
        }
        CutterGeometry::DovetailCutter {
            diameter_mm,
            side_angle_deg,
            cutting_height_mm,
            corner_radius_mm,
            neck_diameter_mm,
            neck_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = args.cutting_height.or(args.flute_length) {
                *cutting_height_mm = v;
            }
            if let Some(v) = args.side_angle {
                *side_angle_deg = v;
            }
            if let Some(v) = args.corner_radius {
                *corner_radius_mm = v;
            }
            if let Some(v) = args.neck_diameter {
                *neck_diameter_mm = v;
            } else if args.cutting_height.is_some()
                || args.flute_length.is_some()
                || args.side_angle.is_some()
                || args.corner_radius.is_some()
            {
                let top_d = CutterGeometry::dovetail_top_diameter_mm(
                    *diameter_mm,
                    *side_angle_deg,
                    *cutting_height_mm,
                    *corner_radius_mm,
                );
                *neck_diameter_mm = (0.85 * top_d).max(0.0);
            }
            *neck_length_mm = args.neck_length.unwrap_or_else(|| {
                (*cutting_height_mm * 3.0)
                    .max(16.0)
                    .max(*cutting_height_mm + 1.0)
            });
            *overall_length_mm = args
                .overall_length
                .unwrap_or_else(|| (*neck_length_mm * 2.5).max(55.0).max(*neck_length_mm + 4.0));
            if let Some(v) = args.shank_diameter {
                *shank_diameter_mm = v;
            } else {
                *shank_diameter_mm = neck_diameter_mm.max(6.0);
            }
            *flutes = args.flutes;
        }
    }

    Ok((geom, kind.id_prefix()))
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use chip_math::DisplayUnit;
    use chip_tools::{CoolantMode, SpindleDirection, Tool, ToolId};

    fn default_add_args(tool_type: &str, diameter: f64) -> ToolsAddArgs {
        ToolsAddArgs {
            project: None,
            config_dir: None,
            id: None,
            number: None,
            name: None,
            vendor: None,
            product_id: None,
            units: "mm".to_string(),
            spindle: "cw".to_string(),
            coolant: "flood".to_string(),
            tool_type: tool_type.to_string(),
            diameter,
            flutes: 3,
            flute_length: None,
            overall_length: None,
            shank_diameter: None,
            stickout: None,
            corner_radius: None,
            tip_diameter: None,
            included_angle: None,
            taper_angle: None,
            point_angle: None,
            outside_diameter: None,
            neck_diameter: None,
            neck_length: None,
            pitch: None,
            teeth_count: None,
            thread_angle: None,
            cutting_thickness: None,
            side_angle: None,
            cutting_height: None,
            tool_json: None,
            output: None,
            json: false,
        }
    }

    #[test]
    fn cli_build_cutter_geometry_matches_canonical_defaults_and_rejects_unknown() {
        for (slug, expected_kind) in [
            ("flat", CutterKind::FlatEndmill),
            ("bull-nose", CutterKind::BullNoseEndmill),
            ("ball", CutterKind::BallEndmill),
            ("tapered-ball", CutterKind::TaperedBallEndmill),
            ("chamfer", CutterKind::ChamferMill),
            ("twist-drill", CutterKind::TwistDrill),
            ("face-mill", CutterKind::FaceMill),
            ("thread-mill", CutterKind::ThreadMill),
            ("lollipop-cutter", CutterKind::LollipopEndmill),
            ("slot-mill", CutterKind::SlotMill),
            ("dovetail-cutter", CutterKind::DovetailCutter),
        ] {
            let (geom, _) = build_cutter_geometry(&default_add_args(slug, 8.0)).unwrap();
            assert_eq!(geom.kind(), expected_kind);
            let tool = Tool {
                id: ToolId(format!("cli_{slug}")),
                tool_number: 1,
                length_offset_number: 1,
                diameter_offset_number: 1,
                name: slug.to_string(),
                vendor: None,
                product_id: None,
                native_unit: DisplayUnit::Millimeter,
                spindle_direction: SpindleDirection::Cw,
                default_coolant: CoolantMode::Flood,
                stickout_length_mm: geom.default_stickout_length_mm(),
                geometry: geom.clone(),
                presets: Vec::new(),
            };
            tool.validate().unwrap();
            if let CutterGeometry::LollipopEndmill {
                diameter_mm,
                neck_diameter_mm,
                flute_length_mm,
                ..
            } = geom
            {
                let h = CutterGeometry::lollipop_sphere_height_mm(diameter_mm, neck_diameter_mm);
                assert!((flute_length_mm - h).abs() < 1e-12);
            }
            if let CutterGeometry::TwistDrill {
                flutes,
                point_angle_deg,
                ..
            } = geom
            {
                assert_eq!(flutes, 2);
                assert!((point_angle_deg - 118.0).abs() < 1e-12);
            }
            if let CutterGeometry::FaceMill {
                cutting_diameter_mm,
                outside_diameter_mm,
                ..
            } = geom
            {
                assert!((outside_diameter_mm - (cutting_diameter_mm + 2.0)).abs() < 1e-12);
            }
        }

        // Micro bull-nose at 0.15 mm remains strictly < D/2 and valid
        let (micro_bn, _) = build_cutter_geometry(&default_add_args("bull-nose", 0.15)).unwrap();
        match micro_bn {
            CutterGeometry::BullNoseEndmill {
                diameter_mm,
                corner_radius_mm,
                ..
            } => {
                assert!(corner_radius_mm > 0.0 && corner_radius_mm < 0.5 * diameter_mm);
            }
            other => panic!("expected BullNoseEndmill, got {other:?}"),
        }

        assert!(build_cutter_geometry(&default_add_args("bogus-cutter", 6.0)).is_err());
    }
}
