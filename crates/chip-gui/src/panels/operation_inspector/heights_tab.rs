use chip_cam::{
    ChamferTraceMode, HeightReference, Operation, OperationKind, ResolvedHeights, ResolvedSetup,
    StrategyParams,
};
use chip_math::{DisplayUnit, EvalContext};

use crate::widgets::{
    BannerKind, HeightClearanceDiagramData, INPUT_COL_WIDTH, InspectorForm, edit_param_length,
    inline_banner, inspector_grid, section_card, show_height_clearance_diagram, static_card,
};

pub struct HeightsTabCtx<'a> {
    pub op: &'a mut Operation,
    pub setup_idx: usize,
    pub op_idx: usize,
    pub display_unit: DisplayUnit,
    pub eval_ctx: &'a EvalContext,
    pub resolved_setup: Option<&'a ResolvedSetup>,
    pub inf_top: f64,
    pub inf_bot: f64,
    pub show_z_planes: &'a mut bool,
    pub mutated_label: &'a mut Option<&'static str>,
}

/// Returns a concise contextual explanation banner for strategies with specialized height semantics.
pub fn heights_contextual_notice(op: &Operation) -> Option<&'static str> {
    match op.kind {
        OperationKind::VCarve => Some(
            "V-Carve Bottom Height is governed by Flat Depth in [Passes]; only Top Height sets the carving surface plane.",
        ),
        OperationKind::ChamferTrace => match op.resolved_strategy() {
            StrategyParams::ChamferTrace(p) if p.mode == ChamferTraceMode::EdgeChamfer => Some(
                "Edge Chamfer Z depth is derived automatically from the selected chamfer edge + Tip Offset in [Passes].",
            ),
            _ => None,
        },
        OperationKind::Rotary2Linear | OperationKind::Rotary4AxisSim => Some(
            "4th-Axis Rotary Top Height and Bottom Height map directly to Outer Radius (R_max) and Core Floor Radius (R_min) measured from the rotary centerline.",
        ),
        _ => None,
    }
}

pub fn show_heights_tab(ui: &mut egui::Ui, ctx: HeightsTabCtx<'_>) {
    let HeightsTabCtx {
        op,
        setup_idx,
        op_idx,
        display_unit,
        eval_ctx,
        resolved_setup,
        inf_top,
        inf_bot,
        show_z_planes,
        mutated_label,
    } = ctx;

    if let Some(notice) = heights_contextual_notice(op) {
        inline_banner(ui, BannerKind::Info, notice);
        ui.add_space(6.0);
    }

    let resolved_heights_preview = resolved_setup.map(|rs| {
        let mut h_eval = op.heights.clone();
        h_eval.reevaluate(eval_ctx);
        let top_ref = h_eval.top.reference;
        let top_offset_mm = h_eval.top.offset.value_mm;
        let res = ResolvedHeights::resolve(
            &h_eval,
            &rs.model_aabb_wcs,
            &rs.stock.aabb_wcs(),
            rs.clearance_z_wcs,
            rs.retract_z_wcs,
            inf_top,
            inf_bot,
        );
        (top_ref, top_offset_mm, res)
    });

    let rotary_radii: Option<(f64, f64)> = if op.kind.is_rotary_native()
        && let Some(rot) = resolved_setup.and_then(|rs| rs.rotary)
        && let Some((top_ref, top_offset_mm, Ok(rh))) = &resolved_heights_preview
    {
        Some(rot.resolve_radial_bounds(*top_ref, *top_offset_mm, rh.top_z_wcs, rh.bottom_z_wcs))
    } else {
        None
    };

    // Procedural Diagram 1: Z-Height Clearance Stack (or 4th-Axis Rotary Radial Clearance Stack).
    let diagram_data = if op.kind.is_rotary_native() {
        let rot = resolved_setup.and_then(|rs| rs.rotary);
        let (r_top, r_bot) = rotary_radii.unwrap_or((15.0, 5.0));
        let stock_r = rot.map_or(r_top, |r| r.stock_outer_radius_mm.max(r_top));
        let (r_clr, r_ret, r_feed, valid) = match &resolved_heights_preview {
            Some((_, _, Ok(rh))) => {
                let clr = rot.map_or(rh.clearance_z_wcs.max(r_top + 6.0), |r| {
                    r.clearance_radius_mm.max(rh.clearance_z_wcs)
                });
                let ret = rot.map_or(rh.retract_z_wcs.max(r_top + 3.0), |r| {
                    r.clearance_radius_mm.min(clr).max(r_top + 2.0)
                });
                let feed = (r_top + 1.5).min(ret);
                (clr, ret, feed, r_top >= r_bot)
            }
            Some((_, _, Err(_))) => (stock_r + 8.0, stock_r + 4.0, r_top + 1.5, false),
            None => (stock_r + 8.0, stock_r + 4.0, r_top + 1.5, true),
        };
        HeightClearanceDiagramData::Rotary {
            r_clearance_mm: r_clr,
            r_retract_mm: r_ret,
            r_feed_mm: r_feed,
            r_top_mm: r_top,
            r_bottom_mm: r_bot,
            stock_outer_r_mm: stock_r,
            valid,
            display_unit,
        }
    } else {
        let (stock_min_z, stock_max_z, model_min_z, model_max_z) = resolved_setup
            .map(|rs| {
                let sa = rs.stock.aabb_wcs();
                (
                    sa.min.z,
                    sa.max.z,
                    rs.model_aabb_wcs.min.z,
                    rs.model_aabb_wcs.max.z,
                )
            })
            .unwrap_or((0.0, inf_top.max(16.0), 0.0, inf_top.max(15.0)));
        let (clr, ret, feed, top, bot, valid) = match &resolved_heights_preview {
            Some((_, _, Ok(rh))) => (
                rh.clearance_z_wcs,
                rh.retract_z_wcs,
                rh.feed_z_wcs,
                rh.top_z_wcs,
                rh.bottom_z_wcs,
                true,
            ),
            Some((_, _, Err(_))) => (
                stock_max_z + 10.0,
                stock_max_z + 5.0,
                stock_max_z + 2.0,
                inf_top,
                inf_bot,
                false,
            ),
            None => (
                stock_max_z + 10.0,
                stock_max_z + 5.0,
                stock_max_z + 2.0,
                inf_top,
                inf_bot,
                true,
            ),
        };
        HeightClearanceDiagramData::Planar {
            clearance_z_mm: clr,
            retract_z_mm: ret,
            feed_z_mm: feed,
            top_z_mm: top,
            bottom_z_mm: bot,
            stock_min_z_mm: stock_min_z,
            stock_max_z_mm: stock_max_z,
            model_min_z_mm: model_min_z,
            model_max_z_mm: model_max_z,
            valid,
            display_unit,
        }
    };
    let _ = show_height_clearance_diagram(ui, diagram_data);

    let planes = [
        (
            "Clearance",
            "Highest safe Z plane used for initial/final XY rapids above clamps and stock",
            0usize,
        ),
        (
            "Retract",
            "Intermediate rapid retract Z plane between cutting regions",
            1usize,
        ),
        (
            "Feed",
            "Z height where tool transitions from rapid G0 plunge to controlled feedrate",
            2usize,
        ),
        (
            "Top",
            "Upper Z surface where material cutting begins",
            3usize,
        ),
        (
            "Bottom",
            "Final target cut floor Z height (must be <= Top Height)",
            4usize,
        ),
    ];

    section_card(
        ui,
        ("heights_planes_card", setup_idx, op_idx),
        "Z-Height Planes & Offsets",
        true,
        |ui| {
            inspector_grid(ui, ("heights_planes_grid", setup_idx, op_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("heights_planes_form", setup_idx, op_idx), eval_ctx);
                f.set_tip("Render translucent Z-height reference planes in the 3D viewport")
                    .row("3D Preview", |ui| {
                        ui.checkbox(show_z_planes, "Show Z-Planes")
                            .on_hover_text("Render translucent color-coded Clearance, Retract, Feed, Top, and Bottom Z planes in the 3D viewport");
                    });

                for (name, tip, which) in planes {
                    let spec = match which {
                        0 => &mut op.heights.clearance,
                        1 => &mut op.heights.retract,
                        2 => &mut op.heights.feed,
                        3 => &mut op.heights.top,
                        _ => &mut op.heights.bottom,
                    };
                    let ref_lbl = format!("{name} Ref");
                    let off_lbl = format!("{name} Offset");
                    f.set_tip(tip).combo(
                        &ref_lbl,
                        &mut spec.reference,
                        &HeightReference::OPERATION_REFS,
                        HeightReference::label,
                        "Change Operation Height Reference",
                    );
                    if f.set_tip("Signed Z offset added to the selected height reference datum")
                        .row(&off_lbl, |ui| {
                            let changed = edit_param_length(
                                ui,
                                ("op_h_off", setup_idx, op_idx, which),
                                &mut spec.offset,
                                eval_ctx,
                                INPUT_COL_WIDTH,
                            );
                            if let Some((r_max, r_min)) = rotary_radii {
                                if which == 3 {
                                    ui.weak(format!(
                                        "R_max = {}",
                                        display_unit.format_length(r_max)
                                    ));
                                } else if which == 4 {
                                    ui.weak(format!(
                                        "R_min = {}",
                                        display_unit.format_length(r_min)
                                    ));
                                }
                            }
                            changed
                        })
                    {
                        f.mark_changed("Edit Operation Height Offset");
                    }
                }
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });
        },
    );

    if let Some((_, _, res)) = resolved_heights_preview {
        static_card(ui, Some("Resolved WCS Z Hierarchy"), |ui| match res {
            Ok(rh) => {
                inline_banner(
                    ui,
                    BannerKind::Clean,
                    "Z-Height Hierarchy Valid (Clearance ≥ Retract ≥ Feed ≥ Top ≥ Bottom)",
                );
                ui.add_space(4.0);
                inspector_grid(ui, ("heights_resolved_grid", setup_idx, op_idx), |ui| {
                    let mut f = InspectorForm::new(
                        ui,
                        ("heights_resolved_form", setup_idx, op_idx),
                        eval_ctx,
                    );
                    for (idx, (lbl, val)) in [
                        ("Clearance Z", rh.clearance_z_wcs),
                        ("Retract Z", rh.retract_z_wcs),
                        ("Feed Z", rh.feed_z_wcs),
                        ("Top Z", rh.top_z_wcs),
                        ("Bottom Z", rh.bottom_z_wcs),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        f.row(lbl, |ui| {
                            ui.strong(display_unit.format_length(val));
                            if let Some((r_max, r_min)) = rotary_radii {
                                if idx == 3 {
                                    ui.weak(format!(
                                        "  (Outer Radius R_max = {})",
                                        display_unit.format_length(r_max)
                                    ));
                                } else if idx == 4 {
                                    ui.weak(format!(
                                        "  (Core Floor Radius R_min = {})",
                                        display_unit.format_length(r_min)
                                    ));
                                }
                            }
                        });
                    }
                });
            }
            Err(err) => {
                inline_banner(ui, BannerKind::Error, err.to_string());
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{
        ResolvedStockGeometry, RotaryAxisKind, RotaryConfig, RotaryDriveMode,
        resolve_rotary_window_for_preview,
    };
    use chip_math::{Aabb3, DVec2, DVec3, ParamLength, RigidFrame3};

    use super::*;

    fn make_square_bar_resolved_setup(bar_width_mm: f64) -> ResolvedSetup {
        let half = 0.5 * bar_width_mm;
        let box_stock = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
            DVec3::new(-40.0, -half, -half),
            DVec3::new(40.0, half, half),
        ));
        let cfg = RotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis: RotaryAxisKind::XAxis,
            ..RotaryConfig::default()
        };
        let rot = cfg
            .resolve(&box_stock, &EvalContext::default())
            .expect("square bar rotary config resolves");
        ResolvedSetup {
            frame: RigidFrame3::IDENTITY,
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: Aabb3::new(
                DVec3::new(-30.0, -(half - 2.0), -(half - 2.0)),
                DVec3::new(30.0, half - 2.0, half - 2.0),
            ),
            stock: box_stock,
            clearance_z_wcs: rot.clearance_radius_mm + 5.0,
            retract_z_wcs: rot.clearance_radius_mm,
            fixture_plate_wcs_shift_xy_mm: DVec2::ZERO,
            probed_pin_datum: None,
            rotary: Some(rot),
        }
    }

    fn collect_heights_tab_texts(
        op: &mut Operation,
        rs: &ResolvedSetup,
        frames: usize,
    ) -> (Vec<String>, Vec<Vec<(String, egui::Rect)>>) {
        let ctx = egui::Context::default();
        let eval_ctx = EvalContext::default();
        let mut show_z_planes = false;
        let mut mutated = None;
        let mut all_frames = Vec::new();
        let mut last_texts = Vec::new();
        for frame_idx in 0..frames {
            let mut rects = Vec::new();
            let mut texts = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 900.0),
                    )),
                    time: Some(frame_idx as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        show_heights_tab(
                            ui,
                            HeightsTabCtx {
                                op,
                                setup_idx: 0,
                                op_idx: 0,
                                display_unit: DisplayUnit::Millimeter,
                                eval_ctx: &eval_ctx,
                                resolved_setup: Some(rs),
                                inf_top: rs.model_aabb_wcs.max.z,
                                inf_bot: rs.model_aabb_wcs.min.z,
                                show_z_planes: &mut show_z_planes,
                                mutated_label: &mut mutated,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            for clipped in &out.shapes {
                if let egui::epaint::Shape::Text(t) = &clipped.shape {
                    let text = t.galley.text().to_string();
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    texts.push(text.clone());
                    rects.push((text, rect));
                }
            }
            last_texts = texts;
            all_frames.push(rects);
        }
        (last_texts, all_frames)
    }

    #[test]
    fn heights_contextual_notices_cover_vcarve_edge_chamfer_and_rotary() {
        let vcarve = Operation::new("vc", "V-Carve", OperationKind::VCarve);
        let vc_msg = heights_contextual_notice(&vcarve).expect("VCarve must show contextual note");
        assert!(vc_msg.contains("Flat Depth"));

        let mut chamfer = Operation::new("ch", "Chamfer", OperationKind::ChamferTrace);
        let ch_msg =
            heights_contextual_notice(&chamfer).expect("EdgeChamfer must show contextual note");
        assert!(ch_msg.contains("Tip Offset"));

        if let StrategyParams::ChamferTrace(p) = chamfer.strategy_mut() {
            p.mode = ChamferTraceMode::CurveTrace;
        }
        assert!(
            heights_contextual_notice(&chamfer).is_none(),
            "CurveTrace uses standard heights and should not show EdgeChamfer banner"
        );

        for kind in [OperationKind::Rotary2Linear, OperationKind::Rotary4AxisSim] {
            let op = Operation::new("rot", "Rotary", kind);
            let msg = heights_contextual_notice(&op).expect("Rotary op must show radial hint");
            assert!(msg.contains("R_max") && msg.contains("R_min"));
        }

        let pocket = Operation::new("pkt", "Pocket", OperationKind::Pocket2D);
        assert!(heights_contextual_notice(&pocket).is_none());
    }

    #[test]
    fn heights_tab_displays_circumscribed_corner_radius_on_square_rotary_bar() {
        // 20 x 20 mm square bar -> half = 10 mm, circumscribed corner radius = 10 * sqrt(2) ~= 14.142 mm
        let rs = make_square_bar_resolved_setup(20.0);
        let expected_r_max = 10.0 * std::f64::consts::SQRT_2;

        let mut op = Operation::new("rot_fin", "Rotary Finish", OperationKind::Rotary4AxisSim);
        op.heights.top.reference = HeightReference::StockTop;
        op.heights.top.offset = ParamLength::from_mm(0.0);
        op.heights.bottom.reference = HeightReference::WcsOrigin;
        op.heights.bottom.offset = ParamLength::from_mm(3.0);

        let eval_ctx = EvalContext::default();
        let rh = ResolvedHeights::resolve(
            &op.heights,
            &rs.model_aabb_wcs,
            &rs.stock.aabb_wcs(),
            rs.clearance_z_wcs,
            rs.retract_z_wcs,
            rs.model_aabb_wcs.max.z,
            rs.model_aabb_wcs.min.z,
        )
        .expect("resolved heights");
        let win = resolve_rotary_window_for_preview(
            &op,
            &rs,
            None,
            None,
            None,
            None,
            Some(&rh),
            &eval_ctx,
        )
        .expect("rotary window ok")
        .expect("rotary window present");
        assert!((win.r_ceiling - expected_r_max).abs() < 1e-9);
        assert!((win.r_floor - 3.0).abs() < 1e-9);

        let expected_r_max_str = DisplayUnit::Millimeter.format_length(win.r_ceiling);
        let (texts, frames) = collect_heights_tab_texts(&mut op, &rs, 10);
        assert!(
            texts
                .iter()
                .any(|s| s.contains(&format!("R_max = {expected_r_max_str}"))),
            "Heights tab must display circumscribed R_max = {expected_r_max_str}, got: {texts:?}"
        );
        assert!(
            !texts.iter().any(|s| s.contains("R_max = 10.00")),
            "Heights tab must NOT display flat half-width 10.00 mm on 20x20 square stock"
        );

        // 10-frame layout stability check (<= 1.0 px drift after warm-up frame)
        let baseline = &frames[1];
        for (f_idx, rects) in frames.iter().enumerate().skip(2) {
            assert_eq!(
                rects.len(),
                baseline.len(),
                "frame {f_idx} label count drifted"
            );
            for ((l0, r0), (l1, r1)) in baseline.iter().zip(rects.iter()) {
                assert_eq!(l0, l1);
                let dx = (r0.min.x - r1.min.x).abs();
                let dy = (r0.min.y - r1.min.y).abs();
                assert!(
                    dx <= 1.0 && dy <= 1.0,
                    "label '{l0}' drifted by ({dx}, {dy}) px on frame {f_idx}"
                );
            }
        }

        // Positive StockTop offset (+2.0 mm) stays clamped to circumscribed outer radius
        op.heights.top.offset = ParamLength::from_mm(2.0);
        let (pos_texts, _) = collect_heights_tab_texts(&mut op, &rs, 2);
        assert!(
            pos_texts
                .iter()
                .any(|s| s.contains(&format!("R_max = {expected_r_max_str}"))),
            "positive StockTop offset must clamp R_max to {expected_r_max_str}, got: {pos_texts:?}"
        );

        // Negative StockTop offset (-2.0 mm) reduces from circumscribed radius (14.142 - 2.0 = 12.142)
        op.heights.top.offset = ParamLength::from_mm(-2.0);
        let neg_str = DisplayUnit::Millimeter.format_length(expected_r_max - 2.0);
        let (neg_texts, _) = collect_heights_tab_texts(&mut op, &rs, 2);
        assert!(
            neg_texts
                .iter()
                .any(|s| s.contains(&format!("R_max = {neg_str}"))),
            "negative StockTop offset must display R_max = {neg_str}, got: {neg_texts:?}"
        );

        // ModelTop / Absolute height references use explicit Z - center_z
        op.heights.top.reference = HeightReference::ModelTop;
        op.heights.top.offset = ParamLength::from_mm(0.0);
        let model_str = DisplayUnit::Millimeter.format_length(rs.model_aabb_wcs.max.z);
        let (model_texts, _) = collect_heights_tab_texts(&mut op, &rs, 2);
        assert!(
            model_texts
                .iter()
                .any(|s| s.contains(&format!("R_max = {model_str}"))),
            "ModelTop must display R_max = {model_str}, got: {model_texts:?}"
        );

        op.heights.top.reference = HeightReference::WcsOrigin;
        op.heights.top.offset = ParamLength::from_mm(11.5);
        let abs_str = DisplayUnit::Millimeter.format_length(11.5);
        let (abs_texts, _) = collect_heights_tab_texts(&mut op, &rs, 2);
        assert!(
            abs_texts
                .iter()
                .any(|s| s.contains(&format!("R_max = {abs_str}"))),
            "WcsOrigin top height must display R_max = {abs_str}, got: {abs_texts:?}"
        );
    }
}
