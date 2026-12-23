use chip_math::DisplayUnit;
use chip_tools::{CutterGeometry, ProfileStation, ProfileZone, Tool, ToolAssemblyEnvelope};

use crate::widgets::{INPUT_COL_WIDTH, drag_angle_deg, drag_length_mm, grid_row, inspector_grid};

/// Canonical arc subdivision count used by the 2D Tool Library & Project Tool schematics.
pub const CANONICAL_SCHEMATIC_ARC_SEGMENTS: usize = 24;

pub(super) const TOOL_NUM_W: f32 = INPUT_COL_WIDTH + 28.0;
pub(super) const TOOL_COMBO_W: f32 = INPUT_COL_WIDTH + 96.0;

pub(super) fn show_cutter_geometry_editor(ui: &mut egui::Ui, tool: &mut Tool, unit: DisplayUnit) {
    let cur_label = tool.geometry.kind_label();
    inspector_grid(ui, ("tool_geometry_grid", cur_label), |ui| {
        grid_row(
            ui,
            "Cutter Type",
            Some("Select physical cutter profile geometry"),
            |ui| {
                egui::ComboBox::from_id_salt("cutter_type_switch")
                    .width(TOOL_COMBO_W)
                    .selected_text(cur_label)
                    .show_ui(ui, |ui| {
                        let d = tool.geometry.cutting_diameter_mm();
                        let fl = tool.geometry.flute_length_mm();
                        let oal = tool.geometry.overall_length_mm();
                        let shk = tool.geometry.shank_diameter_mm();
                        let n = tool.geometry.flutes();

                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::FlatEndmill { .. }),
                                "Flat Endmill",
                            )
                            .on_hover_text("Square-corner flat-bottom milling cutter")
                            .clicked()
                        {
                            tool.geometry = CutterGeometry::FlatEndmill {
                                diameter_mm: d,
                                flute_length_mm: fl,
                                overall_length_mm: oal,
                                shank_diameter_mm: shk,
                                flutes: n,
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::BullNoseEndmill { .. }),
                                "Bull-Nose Endmill",
                            )
                            .on_hover_text(
                                "Flat-bottom endmill with a defined corner fillet radius",
                            )
                            .clicked()
                        {
                            tool.geometry = CutterGeometry::BullNoseEndmill {
                                diameter_mm: d,
                                corner_radius_mm: (0.1 * d).max(0.2),
                                flute_length_mm: fl,
                                overall_length_mm: oal,
                                shank_diameter_mm: shk,
                                flutes: n,
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::BallEndmill { .. }),
                                "Ball Endmill",
                            )
                            .on_hover_text("Hemispherical ball-nose cutter for 3D surface finishing")
                            .clicked()
                        {
                            tool.geometry = CutterGeometry::BallEndmill {
                                diameter_mm: d,
                                flute_length_mm: fl,
                                overall_length_mm: oal,
                                shank_diameter_mm: shk,
                                flutes: n,
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::TaperedBallEndmill { .. }),
                                "Tapered Ball Endmill",
                            )
                            .on_hover_text(
                                "Tapered ball-nose endmill with a spherical tip and conical flutes for rigid 3D relief and fine finishing",
                            )
                            .clicked()
                        {
                            let tb_shk = shk.max(3.175);
                            let tb_tip = if d < tb_shk - 0.1 {
                                d.max(0.1)
                            } else {
                                (tb_shk / 3.0).clamp(0.5, 2.0)
                            };
                            let tb_taper = 5.0_f64;
                            let (_, z_tan) =
                                CutterGeometry::tapered_ball_tangent_point_mm(tb_tip, tb_taper);
                            let tb_fl = fl.max(z_tan + 2.0);
                            let tb_oal = oal.max(tb_fl + 15.0);
                            tool.geometry = CutterGeometry::TaperedBallEndmill {
                                tip_diameter_mm: tb_tip,
                                taper_angle_deg: tb_taper,
                                flute_length_mm: tb_fl,
                                overall_length_mm: tb_oal,
                                shank_diameter_mm: tb_shk,
                                flutes: n.clamp(1, 12),
                            };
                            tool.stickout_length_mm = tool.stickout_length_mm.max(tb_fl + 2.0);
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::ChamferMill { .. }),
                                "Chamfer / Spot Mill",
                            )
                            .on_hover_text(
                                "Conical V-bit or chamfer cutter for bevels, spot drilling, and V-carving",
                            )
                            .clicked()
                        {
                            tool.geometry = CutterGeometry::ChamferMill {
                                diameter_mm: d,
                                tip_diameter_mm: 0.2,
                                included_angle_deg: 90.0,
                                flute_length_mm: fl,
                                overall_length_mm: oal,
                                shank_diameter_mm: shk,
                                flutes: n,
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::TwistDrill { .. }),
                                "Twist Drill",
                            )
                            .on_hover_text("Pointed twist drill for axial drilling and peck cycles")
                            .clicked()
                        {
                            tool.geometry = CutterGeometry::TwistDrill {
                                diameter_mm: d,
                                point_angle_deg: 118.0,
                                flute_length_mm: fl,
                                overall_length_mm: oal,
                                shank_diameter_mm: shk,
                                flutes: 2,
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::FaceMill { .. }),
                                "Face / Fly Cutter",
                            )
                            .on_hover_text(
                                "Large-diameter indexable face mill or fly cutter for stock facing",
                            )
                            .clicked()
                        {
                            tool.geometry = CutterGeometry::FaceMill {
                                cutting_diameter_mm: d,
                                outside_diameter_mm: d * 1.05,
                                corner_radius_mm: 0.8,
                                flute_length_mm: fl,
                                overall_length_mm: oal,
                                shank_diameter_mm: shk,
                                flutes: n,
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::ThreadMill { .. }),
                                "Thread Mill",
                            )
                            .on_hover_text(
                                "Relieved-neck single-point or multi-form helical thread mill cutter",
                            )
                            .clicked()
                        {
                            let tm_d = d.max(1.0);
                            let tm_oal = oal.max(25.0);
                            let tm_fl = 1.25_f64.min(0.25 * tm_oal).max(0.5);
                            let tm_neck_len =
                                fl.max(tm_fl + 4.0).min(tm_oal - 4.0).max(tm_fl + 0.5);
                            let tm_neck_d = (0.60 * tm_d).max(0.4).min(tm_d - 0.1);
                            tool.geometry = CutterGeometry::ThreadMill {
                                diameter_mm: tm_d,
                                neck_diameter_mm: tm_neck_d,
                                neck_length_mm: tm_neck_len,
                                pitch_mm: 1.0,
                                teeth_count: 1,
                                thread_angle_deg: 60.0,
                                flute_length_mm: tm_fl,
                                overall_length_mm: tm_oal,
                                shank_diameter_mm: shk.max(tm_neck_d),
                                flutes: n.clamp(1, 12),
                            };
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::LollipopEndmill { .. }),
                                "Lollipop Endmill",
                            )
                            .on_hover_text(
                                "Spherical ball head on a relieved slim neck for 3D underside deburring and concave undercuts",
                            )
                            .clicked()
                        {
                            let lp_d = d.max(2.0);
                            let lp_neck_d = (0.50 * lp_d).max(0.5).min(lp_d - 0.2);
                            let lp_fl = CutterGeometry::lollipop_sphere_height_mm(lp_d, lp_neck_d);
                            let lp_oal = oal.max(lp_fl + 18.0);
                            let lp_neck_len =
                                fl.max(lp_fl + 8.0).min(lp_oal - 4.0).max(lp_fl + 0.5);
                            tool.geometry = CutterGeometry::LollipopEndmill {
                                diameter_mm: lp_d,
                                neck_diameter_mm: lp_neck_d,
                                neck_length_mm: lp_neck_len,
                                flute_length_mm: lp_fl,
                                overall_length_mm: lp_oal,
                                shank_diameter_mm: shk.max(lp_neck_d),
                                flutes: n.clamp(2, 12),
                            };
                            tool.stickout_length_mm = tool.stickout_length_mm.max(lp_neck_len + 2.0);
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::SlotMill { .. }),
                                "Slot / T-Slot Mill",
                            )
                            .on_hover_text(
                                "Horizontal Woodruff / keyway / T-slot disc cutter with relieved cylindrical neck",
                            )
                            .clicked()
                        {
                            let sm_d = d.max(6.0);
                            let sm_thick = (0.33 * sm_d).clamp(1.5, 6.0);
                            let sm_neck_d = (0.42 * sm_d).max(1.5).min(sm_d - 0.5);
                            let sm_oal = oal.max(sm_thick + 22.0);
                            let sm_neck_len =
                                fl.max(sm_thick + 10.0).min(sm_oal - 4.0).max(sm_thick + 0.5);
                            tool.geometry = CutterGeometry::SlotMill {
                                diameter_mm: sm_d,
                                cutting_thickness_mm: sm_thick,
                                corner_radius_mm: (0.05 * sm_thick).min(0.25),
                                neck_diameter_mm: sm_neck_d,
                                neck_length_mm: sm_neck_len,
                                overall_length_mm: sm_oal,
                                shank_diameter_mm: shk.max(sm_neck_d),
                                flutes: n.clamp(2, 12),
                            };
                            tool.stickout_length_mm = tool.stickout_length_mm.max(sm_neck_len + 2.0);
                        }
                        if ui
                            .selectable_label(
                                matches!(tool.geometry, CutterGeometry::DovetailCutter { .. }),
                                "Dovetail Cutter",
                            )
                            .on_hover_text(
                                "Inverted tapered frustum cutter with relieved neck for angled dovetail rails and slots",
                            )
                            .clicked()
                        {
                            let dt_d = d.max(6.0);
                            let dt_angle = 60.0_f64;
                            let dt_h = (0.40 * dt_d).clamp(2.0, 8.0);
                            let dt_rc = (0.04 * dt_h).min(0.2);
                            let dt_top_d = CutterGeometry::dovetail_top_diameter_mm(
                                dt_d, dt_angle, dt_h, dt_rc,
                            )
                            .max(1.0);
                            let dt_neck_d = (0.88 * dt_top_d).max(1.0).min(dt_top_d - 0.05);
                            let dt_oal = oal.max(dt_h + 22.0);
                            let dt_neck_len =
                                fl.max(dt_h + 10.0).min(dt_oal - 4.0).max(dt_h + 0.5);
                            tool.geometry = CutterGeometry::DovetailCutter {
                                diameter_mm: dt_d,
                                side_angle_deg: dt_angle,
                                cutting_height_mm: dt_h,
                                corner_radius_mm: dt_rc,
                                neck_diameter_mm: dt_neck_d,
                                neck_length_mm: dt_neck_len,
                                overall_length_mm: dt_oal,
                                shank_diameter_mm: shk.max(dt_neck_d),
                                flutes: n.clamp(2, 12),
                            };
                            tool.stickout_length_mm = tool.stickout_length_mm.max(dt_neck_len + 2.0);
                        }
                    })
                    .response
                    .on_hover_text("Select physical cutter profile geometry");
            },
        );

        edit_cutter_geometry_fields(ui, &mut tool.geometry, unit);
        edit_mm_grid_row(
            ui,
            "Holder Stickout",
            "Extension length of the cutter protruding below the collet or tool holder nose",
            &mut tool.stickout_length_mm,
            unit,
        );
    });
}

pub(super) fn edit_offset_number_row(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
    value: &mut u32,
) {
    grid_row(ui, label, Some(tooltip), |ui| {
        ui.add_sized(
            [TOOL_NUM_W, 20.0],
            egui::DragValue::new(value).range(1..=999),
        )
        .on_hover_text(tooltip);
    });
}

pub(super) fn edit_mm_grid_row(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
    val_mm: &mut f64,
    unit: DisplayUnit,
) {
    grid_row(ui, label, Some(tooltip), |ui| {
        drag_length_mm(
            ui,
            ("tool_mm", label),
            val_mm,
            unit,
            0.0,
            1_000.0,
            0.05,
            TOOL_NUM_W,
        );
    });
}

fn edit_mm_auto_tip_row(ui: &mut egui::Ui, label: &str, val_mm: &mut f64, unit: DisplayUnit) {
    let tip = format!("Edit {label} in current tool units ({})", unit.suffix());
    edit_mm_grid_row(ui, label, &tip, val_mm, unit);
}

fn edit_flutes_row(ui: &mut egui::Ui, label: &str, tooltip: &str, flutes: &mut u32, max: u32) {
    grid_row(ui, label, Some(tooltip), |ui| {
        ui.add_sized(
            [TOOL_NUM_W, 20.0],
            egui::DragValue::new(flutes).range(1..=max),
        )
        .on_hover_text(tooltip);
    });
}

fn edit_cutter_geometry_fields(ui: &mut egui::Ui, geom: &mut CutterGeometry, unit: DisplayUnit) {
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
            edit_mm_auto_tip_row(ui, "Cutting Diameter", diameter_mm, unit);
            edit_mm_auto_tip_row(ui, "Flute Length", flute_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Overall Length", overall_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Shank Diameter", shank_diameter_mm, unit);
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting flutes on the tool",
                flutes,
                24,
            );
        }
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            edit_mm_grid_row(
                ui,
                "Tip Diameter",
                "Spherical ball-nose tip diameter (2 * R_tip) at the bottom of the tapered cutter",
                tip_diameter_mm,
                unit,
            );
            let ang_tip = "Per-side taper half-angle measured from the spindle axis (valid range 0.5..=44.0 degrees)";
            grid_row(ui, "Taper Angle", Some(ang_tip), |ui| {
                drag_angle_deg(
                    ui,
                    "tapered_ball_angle",
                    taper_angle_deg,
                    0.5,
                    44.0,
                    0.25,
                    TOOL_NUM_W,
                );
            });
            let upper_d = CutterGeometry::tapered_ball_top_diameter_mm(
                *tip_diameter_mm,
                *taper_angle_deg,
                *flute_length_mm,
                *shank_diameter_mm,
            );
            let (_, z_tan) =
                CutterGeometry::tapered_ball_tangent_point_mm(*tip_diameter_mm, *taper_angle_deg);
            let upper_valid = upper_d.is_finite()
                && upper_d > 0.0
                && *tip_diameter_mm <= *shank_diameter_mm + 1e-6
                && *flute_length_mm + 1e-6 >= z_tan;
            let upper_tip = "Derived upper cutting diameter at the top of the tapered flutes, capped by Shank Diameter";
            let tok = crate::theme::ThemeTokens::from_ui(ui);
            let upper_text = if upper_valid {
                unit.format_length(upper_d)
            } else {
                "Invalid".to_string()
            };
            let upper_col = if upper_valid {
                tok.info_fg
            } else {
                tok.error_fg
            };
            grid_row(ui, "Upper Dia (Derived)", Some(upper_tip), |ui| {
                ui.colored_label(upper_col, upper_text)
                    .on_hover_text(upper_tip);
            });
            edit_mm_auto_tip_row(ui, "Flute Length", flute_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Overall Length", overall_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Shank Diameter", shank_diameter_mm, unit);
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting flutes on the tapered ball-nose cutter",
                flutes,
                24,
            );
        }
        CutterGeometry::BullNoseEndmill {
            diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            edit_mm_auto_tip_row(ui, "Cutting Diameter", diameter_mm, unit);
            edit_mm_auto_tip_row(ui, "Corner Radius", corner_radius_mm, unit);
            edit_mm_auto_tip_row(ui, "Flute Length", flute_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Overall Length", overall_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Shank Diameter", shank_diameter_mm, unit);
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting flutes on the bull-nose cutter",
                flutes,
                24,
            );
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
            edit_mm_auto_tip_row(ui, "Cutting Diameter", diameter_mm, unit);
            edit_mm_auto_tip_row(ui, "Tip Diameter", tip_diameter_mm, unit);
            let ang_tip = "Full included cone angle of the chamfer mill or V-engraving bit (e.g., 20, 60, or 90 degrees)";
            grid_row(ui, "Included Angle", Some(ang_tip), |ui| {
                drag_angle_deg(
                    ui,
                    "chamfer_included_angle",
                    included_angle_deg,
                    5.0,
                    170.0,
                    0.5,
                    TOOL_NUM_W,
                );
            });
            edit_mm_auto_tip_row(ui, "Flute Length", flute_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Overall Length", overall_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Shank Diameter", shank_diameter_mm, unit);
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting flutes on the chamfer/V-bit cutter",
                flutes,
                24,
            );
        }
        CutterGeometry::TwistDrill {
            diameter_mm,
            point_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            edit_mm_auto_tip_row(ui, "Drill Diameter", diameter_mm, unit);
            let pt_tip = "Drill tip point angle (commonly 118 or 135 degrees)";
            grid_row(ui, "Point Angle", Some(pt_tip), |ui| {
                drag_angle_deg(
                    ui,
                    "drill_point_angle",
                    point_angle_deg,
                    60.0,
                    160.0,
                    0.5,
                    TOOL_NUM_W,
                );
            });
            edit_mm_auto_tip_row(ui, "Flute Length", flute_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Overall Length", overall_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Shank Diameter", shank_diameter_mm, unit);
            edit_flutes_row(ui, "Flutes", "Number of flutes on the drill bit", flutes, 8);
        }
        CutterGeometry::FaceMill {
            cutting_diameter_mm,
            outside_diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            edit_mm_auto_tip_row(ui, "Cutting Diameter", cutting_diameter_mm, unit);
            edit_mm_auto_tip_row(ui, "Outside Diameter", outside_diameter_mm, unit);
            edit_mm_auto_tip_row(ui, "Insert Corner R", corner_radius_mm, unit);
            edit_mm_auto_tip_row(ui, "Axial Depth", flute_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Overall Length", overall_length_mm, unit);
            edit_mm_auto_tip_row(ui, "Arbor/Shank Dia", shank_diameter_mm, unit);
            edit_flutes_row(
                ui,
                "Inserts / Flutes",
                "Number of carbide inserts or cutting teeth on the face mill",
                flutes,
                16,
            );
        }
        CutterGeometry::ThreadMill {
            diameter_mm,
            neck_diameter_mm,
            neck_length_mm,
            pitch_mm,
            teeth_count,
            thread_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            edit_mm_grid_row(
                ui,
                "Cutting Diameter",
                "Outer crest cutting diameter of the thread mill teeth (must be smaller than internal minor diameter)",
                diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Diameter",
                "Relieved slim neck diameter behind the cutting teeth for deep internal bore clearance",
                neck_diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Length (Reach)",
                "Usable relieved reach from tip to shank taper (maximum thread depth without shank collision)",
                neck_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Cutter Pitch",
                "Nominal thread pitch spacing of the cutter form (multi-form cutters must match target pitch within 0.02 mm)",
                pitch_mm,
                unit,
            );
            let teeth_tip = "Number of axial thread teeth: 1 = Single-Point (cuts any pitch), >1 = Multi-Form (cuts full depth in fewer turns)";
            grid_row(ui, "Teeth Count", Some(teeth_tip), |ui| {
                ui.add_sized(
                    [TOOL_NUM_W, 20.0],
                    egui::DragValue::new(teeth_count).range(1..=32),
                )
                .on_hover_text(teeth_tip);
                let mode_tag = if *teeth_count <= 1 {
                    "(Single-Point)"
                } else {
                    "(Multi-Form)"
                };
                ui.weak(mode_tag).on_hover_text(teeth_tip);
            });
            let ang_tip = "Included thread flank angle (60 deg for ISO Metric and Unified UNC/UNF)";
            grid_row(ui, "Thread Angle", Some(ang_tip), |ui| {
                drag_angle_deg(
                    ui,
                    "thread_flank_angle",
                    thread_angle_deg,
                    29.0,
                    90.0,
                    0.5,
                    TOOL_NUM_W,
                );
            });
            edit_mm_grid_row(
                ui,
                "Flute Length",
                "Axial length of the cutting tooth band at the cutter tip (must be <= Neck Length)",
                flute_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Overall Length",
                "Total overall length (OAL) of the thread mill from tip to shank end",
                overall_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Shank Diameter",
                "Cylindrical collet/holder shank diameter",
                shank_diameter_mm,
                unit,
            );
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of radial cutting flutes around the thread mill circumference",
                flutes,
                12,
            );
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
            edit_mm_grid_row(
                ui,
                "Cutting Diameter",
                "Full spherical cutting head diameter (D) of the lollipop endmill",
                diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Diameter",
                "Relieved cylindrical neck diameter behind the spherical head (must be < Cutting Diameter)",
                neck_diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Length (Reach)",
                "Usable relieved reach from tip to shank taper (must be >= Flute Height and < Overall Length)",
                neck_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Flute Height",
                "Axial height of the spherical cutting head up to the neck join (defaults to R + sqrt(R^2 - r_neck^2))",
                flute_length_mm,
                unit,
            );
            let join_h = CutterGeometry::lollipop_sphere_height_mm(*diameter_mm, *neck_diameter_mm);
            let join_tip =
                "Analytic height where the spherical head intersects the relieved neck cylinder";
            grid_row(ui, "Sphere Join Height", Some(join_tip), |ui| {
                ui.weak(unit.format_length(join_h)).on_hover_text(join_tip);
                if ui
                    .small_button("Sync")
                    .on_hover_text(
                        "Set Flute Height to the exact analytic sphere-to-neck join height",
                    )
                    .clicked()
                {
                    *flute_length_mm = join_h;
                }
            });
            edit_mm_grid_row(
                ui,
                "Overall Length",
                "Total overall length (OAL) of the lollipop endmill from tip to shank end",
                overall_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Shank Diameter",
                "Cylindrical collet/holder shank diameter",
                shank_diameter_mm,
                unit,
            );
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting flutes around the spherical lollipop head",
                flutes,
                12,
            );
        }
        CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm,
            neck_diameter_mm,
            neck_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            edit_mm_grid_row(
                ui,
                "Cutting Diameter",
                "Outer cutting disc diameter (D) of the horizontal T-slot / keyway mill",
                diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Cutting Thickness",
                "Axial disc cutting height / kerf width (H_cut) of the slot cutter",
                cutting_thickness_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Corner Radius",
                "Top and bottom disc edge fillet radius (must be <= 0.5 * Cutting Thickness)",
                corner_radius_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Diameter",
                "Relieved cylindrical neck diameter above the cutting disc (must clear the pre-cut slot)",
                neck_diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Length (Reach)",
                "Usable relieved reach from tip to shank taper (must be >= Cutting Thickness and < Overall Length)",
                neck_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Overall Length",
                "Total overall length (OAL) of the slot mill from tip to shank end",
                overall_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Shank Diameter",
                "Cylindrical collet/holder shank diameter",
                shank_diameter_mm,
                unit,
            );
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting teeth / flutes around the slot disc perimeter",
                flutes,
                16,
            );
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
            edit_mm_grid_row(
                ui,
                "Cutting Diameter",
                "Major bottom cutting diameter (D_bot) at the widest end of the dovetail cutter",
                diameter_mm,
                unit,
            );
            let ang_tip = "Dovetail flank angle measured from the horizontal floor (typically 45° or 60°, valid range 15°..85°)";
            grid_row(ui, "Side Angle", Some(ang_tip), |ui| {
                drag_angle_deg(
                    ui,
                    "dovetail_side_angle",
                    side_angle_deg,
                    15.5,
                    84.5,
                    0.5,
                    TOOL_NUM_W,
                );
            });
            edit_mm_grid_row(
                ui,
                "Cutting Height",
                "Axial height of the inverted conical dovetail flutes (H_cut)",
                cutting_height_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Corner Radius",
                "Optional bottom outer corner radius (must be <= 0.5 * Cutting Height)",
                corner_radius_mm,
                unit,
            );
            let top_d = CutterGeometry::dovetail_top_diameter_mm(
                *diameter_mm,
                *side_angle_deg,
                *cutting_height_mm,
                *corner_radius_mm,
            );
            let top_tip = "Derived minor diameter at the top of the dovetail cutting cone (Neck Diameter must be <= Top Dia)";
            let tok = crate::theme::ThemeTokens::from_ui(ui);
            let top_text = if top_d > 0.0 {
                unit.format_length(top_d)
            } else {
                "Invalid (<= 0)".to_string()
            };
            let top_col = if top_d <= 1e-4 || *neck_diameter_mm > top_d + 1e-6 {
                tok.error_fg
            } else {
                tok.info_fg
            };
            grid_row(ui, "Top Dia (Derived)", Some(top_tip), |ui| {
                ui.colored_label(top_col, top_text).on_hover_text(top_tip);
            });
            edit_mm_grid_row(
                ui,
                "Neck Diameter",
                "Relieved cylindrical neck diameter above the dovetail cone (must be <= derived Top Dia)",
                neck_diameter_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Neck Length (Reach)",
                "Usable relieved reach from tip to shank taper (must be >= Cutting Height and < Overall Length)",
                neck_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Overall Length",
                "Total overall length (OAL) of the dovetail cutter from tip to shank end",
                overall_length_mm,
                unit,
            );
            edit_mm_grid_row(
                ui,
                "Shank Diameter",
                "Cylindrical collet/holder shank diameter",
                shank_diameter_mm,
                unit,
            );
            edit_flutes_row(
                ui,
                "Flutes",
                "Number of cutting flutes around the dovetail cutter",
                flutes,
                12,
            );
        }
    }
}

/// Returns the canonical full-assembly revolved half-profile stations `(r_mm, z_mm, zone)` for
/// `tool` (cutting flutes, relieved neck, exposed shank up to `stickout_length_mm`, plus canonical
/// [`ProfileZone::Holder`] collet nut, tapered cone, and upper body), shared by the 2D schematic
/// renderer and geometric parity tests.
#[must_use]
pub fn canonical_2d_schematic_stations_mm(tool: &Tool) -> Vec<ProfileStation> {
    ToolAssemblyEnvelope::from_tool(tool)
        .revolved_assembly_profile(CANONICAL_SCHEMATIC_ARC_SEGMENTS)
}

/// Groups the canonical 2D revolved profile of `tool` into closed left/right mirrored millimeter
/// silhouettes `Vec<(ProfileZone, Vec<(x_mm, z_mm)>)>` (`tip = (0, 0)`, spindle axis = `+Z`).
#[must_use]
pub fn build_schematic_zone_polygons(tool: &Tool) -> Vec<(ProfileZone, Vec<(f64, f64)>)> {
    let stations = canonical_2d_schematic_stations_mm(tool);
    let mut zones = Vec::new();
    let mut start = 0usize;
    while start < stations.len() {
        let zone = stations[start].zone;
        let mut end = start + 1;
        while end < stations.len() && stations[end].zone == zone {
            end += 1;
        }
        let slice = &stations[start..end];
        if slice.len() >= 2 {
            let mut poly: Vec<(f64, f64)> = Vec::with_capacity(slice.len() * 2);
            let push_unique = |out: &mut Vec<(f64, f64)>, x: f64, z: f64| {
                if out
                    .last()
                    .is_none_or(|&(px, pz)| (x - px).hypot(z - pz) > 1e-7)
                {
                    out.push((x, z));
                }
            };
            for st in slice {
                push_unique(&mut poly, st.r_mm, st.z_mm);
            }
            for st in slice.iter().rev() {
                push_unique(&mut poly, -st.r_mm, st.z_mm);
            }
            if poly.len() >= 2
                && (poly[0].0 - poly[poly.len() - 1].0).hypot(poly[0].1 - poly[poly.len() - 1].1)
                    <= 1e-7
            {
                poly.pop();
            }
            if poly.len() >= 3 {
                zones.push((zone, poly));
            }
        }
        start = end;
    }
    zones
}

fn fmt_schematic_dim(mm: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{mm:.2} mm"),
        DisplayUnit::Inch => format!("{:.3} in", unit.from_mm(mm)),
    }
}

fn schematic_callout_lines(tool: &Tool) -> Vec<String> {
    let u = tool.native_unit;
    let loc = tool.geometry.flute_length_mm();
    let oal = tool.geometry.overall_length_mm();
    let shk = tool.geometry.shank_diameter_mm();
    let stick = tool.stickout_length_mm;
    let mut lines = Vec::with_capacity(7);
    match tool.geometry {
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            ..
        } => {
            let upper = CutterGeometry::tapered_ball_top_diameter_mm(
                tip_diameter_mm,
                taper_angle_deg,
                loc,
                shk,
            );
            lines.push(format!("Tip:   {}", fmt_schematic_dim(tip_diameter_mm, u)));
            lines.push(format!("Upper: {}", fmt_schematic_dim(upper, u)));
            lines.push(format!("Taper: {taper_angle_deg:.1} deg/s"));
            lines.push(format!("LOC:   {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
        CutterGeometry::ChamferMill {
            tip_diameter_mm,
            included_angle_deg,
            ..
        } => {
            let max_d = tool.geometry.max_cutting_diameter_mm();
            lines.push(format!("Tip:   {}", fmt_schematic_dim(tip_diameter_mm, u)));
            lines.push(format!("Upper: {}", fmt_schematic_dim(max_d, u)));
            lines.push(format!("Angle: {included_angle_deg:.1} deg"));
            lines.push(format!("LOC:   {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
        CutterGeometry::TwistDrill {
            diameter_mm,
            point_angle_deg,
            ..
        } => {
            lines.push(format!("Dia:   {}", fmt_schematic_dim(diameter_mm, u)));
            lines.push(format!("Point: {point_angle_deg:.1} deg"));
            lines.push(format!("LOC:   {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
        CutterGeometry::DovetailCutter {
            diameter_mm,
            side_angle_deg,
            neck_diameter_mm,
            ..
        } => {
            lines.push(format!("Dia:   {}", fmt_schematic_dim(diameter_mm, u)));
            lines.push(format!("Angle: {side_angle_deg:.1} deg"));
            lines.push(format!("Neck:  {}", fmt_schematic_dim(neck_diameter_mm, u)));
            lines.push(format!("Hcut:  {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
        CutterGeometry::ThreadMill {
            diameter_mm,
            neck_diameter_mm,
            ..
        }
        | CutterGeometry::LollipopEndmill {
            diameter_mm,
            neck_diameter_mm,
            ..
        }
        | CutterGeometry::SlotMill {
            diameter_mm,
            neck_diameter_mm,
            ..
        } => {
            lines.push(format!("Dia:   {}", fmt_schematic_dim(diameter_mm, u)));
            lines.push(format!("Neck:  {}", fmt_schematic_dim(neck_diameter_mm, u)));
            lines.push(format!("LOC:   {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
        CutterGeometry::BullNoseEndmill {
            diameter_mm,
            corner_radius_mm,
            ..
        }
        | CutterGeometry::FaceMill {
            cutting_diameter_mm: diameter_mm,
            corner_radius_mm,
            ..
        } => {
            lines.push(format!("Dia:   {}", fmt_schematic_dim(diameter_mm, u)));
            if corner_radius_mm > 1e-4 {
                lines.push(format!("CR:    {}", fmt_schematic_dim(corner_radius_mm, u)));
            }
            lines.push(format!("LOC:   {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
        CutterGeometry::FlatEndmill { diameter_mm, .. }
        | CutterGeometry::BallEndmill { diameter_mm, .. } => {
            lines.push(format!("Dia:   {}", fmt_schematic_dim(diameter_mm, u)));
            lines.push(format!("LOC:   {}", fmt_schematic_dim(loc, u)));
            lines.push(format!("OAL:   {}", fmt_schematic_dim(oal, u)));
            lines.push(format!("Shk:   {}", fmt_schematic_dim(shk, u)));
        }
    }
    lines.push(format!("Stick: {}", fmt_schematic_dim(stick, u)));
    lines
}

pub(crate) fn draw_cutter_schematic(ui: &mut egui::Ui, tool: &Tool) {
    let tok = crate::theme::ThemeTokens::from_ui(ui);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(260.0, 128.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        4.0,
        tok.code_bg,
        egui::Stroke::new(1.0, tok.border),
        egui::StrokeKind::Inside,
    );

    let stations = canonical_2d_schematic_stations_mm(tool);
    let zone_polys = build_schematic_zone_polygons(tool);
    if stations.len() < 2 {
        return;
    }

    let max_r_mm = stations
        .iter()
        .map(|s| s.r_mm)
        .fold(0.0_f64, f64::max)
        .max(1e-3);
    let oal_mm = stations
        .iter()
        .map(|s| s.z_mm)
        .fold(0.0_f64, f64::max)
        .max(1e-3);

    // Reserve the left-center column for the isotropic 2D silhouette and the right strip for callouts.
    let cx = rect.left() + 72.0;
    let avail_w = 112.0_f64;
    let avail_h = 108.0_f64;
    let scale = (avail_h / oal_mm)
        .min(avail_w / (2.0 * max_r_mm))
        .clamp(0.05, 50.0);
    let drawn_h = (oal_mm * scale) as f32;
    let tip_y = rect.center().y + 0.5 * drawn_h;
    let top_y = tip_y - drawn_h;

    let map_pt = |x_mm: f64, z_mm: f64| -> egui::Pos2 {
        egui::pos2(cx + (x_mm * scale) as f32, tip_y - (z_mm * scale) as f32)
    };

    // Subtle spindle centerline axis
    painter.line_segment(
        [
            egui::pos2(cx, (top_y - 4.0).max(rect.top() + 3.0)),
            egui::pos2(cx, (tip_y + 4.0).min(rect.bottom() - 3.0)),
        ],
        egui::Stroke::new(0.75, tok.border),
    );

    let flute_fill = egui::Color32::from_rgb(232, 182, 68);
    let flute_edge = egui::Color32::from_rgb(168, 122, 26);
    let neck_fill = egui::Color32::from_rgb(164, 172, 184);
    let neck_edge = egui::Color32::from_rgb(118, 126, 138);
    let shank_fill = egui::Color32::from_rgb(122, 130, 142);
    let shank_edge = egui::Color32::from_rgb(88, 95, 106);
    let holder_fill = egui::Color32::from_rgb(62, 70, 82);
    let holder_edge = egui::Color32::from_rgb(40, 46, 56);

    let zone_style = |zone: ProfileZone| match zone {
        ProfileZone::Cutting => (flute_fill, flute_edge),
        ProfileZone::Neck => (neck_fill, neck_edge),
        ProfileZone::Shank => (shank_fill, shank_edge),
        ProfileZone::Holder => (holder_fill, holder_edge),
    };

    // Fill each contiguous axial station pair as an exact convex horizontal trapezoid/triangle
    // so non-convex silhouettes (multi-tooth thread mills, lollipops, slot mills, dovetails) render cleanly.
    let mut start = 0usize;
    while start < stations.len() {
        let zone = stations[start].zone;
        let mut end = start + 1;
        while end < stations.len() && stations[end].zone == zone {
            end += 1;
        }
        let (fill, _) = zone_style(zone);
        for seg in stations[start..end].windows(2) {
            let s0 = seg[0];
            let s1 = seg[1];
            let y0 = tip_y - (s0.z_mm * scale) as f32;
            let y1 = tip_y - (s1.z_mm * scale) as f32;
            if (y0 - y1).abs() <= 1e-4 {
                continue;
            }
            let r0_px = (s0.r_mm * scale) as f32;
            let r1_px = (s1.r_mm * scale) as f32;
            if r0_px <= 1e-4 && r1_px <= 1e-4 {
                continue;
            }
            let quad = if r0_px <= 1e-4 {
                vec![
                    egui::pos2(cx, y0),
                    egui::pos2(cx + r1_px, y1),
                    egui::pos2(cx - r1_px, y1),
                ]
            } else if r1_px <= 1e-4 {
                vec![
                    egui::pos2(cx - r0_px, y0),
                    egui::pos2(cx + r0_px, y0),
                    egui::pos2(cx, y1),
                ]
            } else {
                vec![
                    egui::pos2(cx - r0_px, y0),
                    egui::pos2(cx + r0_px, y0),
                    egui::pos2(cx + r1_px, y1),
                    egui::pos2(cx - r1_px, y1),
                ]
            };
            painter.add(egui::Shape::convex_polygon(quad, fill, egui::Stroke::NONE));
        }
        start = end;
    }

    // Crisp mirrored outer silhouette outline per zone so fine tips (e.g., 0.1 mm V-bits) stay sharp.
    for (zone, poly) in &zone_polys {
        let (_, edge) = zone_style(*zone);
        let screen_pts: Vec<egui::Pos2> = poly.iter().map(|&(x, z)| map_pt(x, z)).collect();
        painter.add(egui::Shape::closed_line(
            screen_pts,
            egui::Stroke::new(0.95, edge),
        ));
    }

    // Compact dimension callouts along the right side of the preview box.
    let callouts = schematic_callout_lines(tool);
    let font = egui::FontId::monospace(9.5);
    let line_h = 14.0_f32;
    let total_h = (callouts.len() as f32) * line_h;
    let mut text_y = rect.center().y - 0.5 * total_h;
    let text_x = rect.left() + 138.0;
    for line in callouts {
        painter.text(
            egui::pos2(text_x, text_y),
            egui::Align2::LEFT_TOP,
            line,
            font.clone(),
            tok.text_secondary,
        );
        text_y += line_h;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod schematic_holder_tests {
    use chip_tools::{
        ProfileZone, ToolAssemblyEnvelope, default_starter_tool_library, starter_undercut_tools,
    };

    use super::*;

    #[test]
    fn schematic_holder_silhouette_matches_revolved_assembly_profile_within_0_01_mm() {
        let mut catalog = default_starter_tool_library().tools;
        catalog.extend(starter_undercut_tools());

        for tool in &catalog {
            let asm = ToolAssemblyEnvelope::from_tool(tool);
            let expected = asm.revolved_assembly_profile(CANONICAL_SCHEMATIC_ARC_SEGMENTS);
            let actual = canonical_2d_schematic_stations_mm(tool);
            assert_eq!(actual.len(), expected.len());
            for (a, e) in actual.iter().zip(expected.iter()) {
                assert_eq!(a.zone, e.zone);
                assert!(
                    (a.r_mm - e.r_mm).abs() <= 0.01 && (a.z_mm - e.z_mm).abs() <= 0.01,
                    "'{}': schematic station {a:?} diverged from assembly profile {e:?}",
                    tool.name
                );
            }

            let polys = build_schematic_zone_polygons(tool);
            let holder_poly = polys
                .iter()
                .find(|(z, _)| *z == ProfileZone::Holder)
                .map(|(_, p)| p)
                .expect("2D schematic must emit a ProfileZone::Holder polygon");
            let max_x = holder_poly.iter().map(|&(x, _)| x).fold(0.0_f64, f64::max);
            let min_z = holder_poly
                .iter()
                .map(|&(_, z)| z)
                .fold(f64::INFINITY, f64::min);
            assert!(
                (max_x - asm.holder.body_radius_mm).abs() <= 0.01,
                "'{}': 2D holder silhouette max radius {max_x:.4} != body_r {:.4}",
                tool.name,
                asm.holder.body_radius_mm
            );
            assert!(
                (min_z - asm.holder.stickout_length_mm).abs() <= 0.01,
                "'{}': 2D holder silhouette starts at z={min_z:.4} != stickout {:.4}",
                tool.name,
                asm.holder.stickout_length_mm
            );

            let callouts = schematic_callout_lines(tool);
            assert!(
                callouts.iter().any(|line| line.starts_with("Stick:")),
                "'{}': schematic callouts missing Stickout line: {callouts:?}",
                tool.name
            );
        }
    }
}
