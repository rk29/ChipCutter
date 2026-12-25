use chip_cam::{
    FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, ResolvedSetup, ResolvedStockGeometry,
    Setup, StockAxis, StockConfig, StockModeKind, StockTransform, WcsOriginMode,
};
use chip_math::{DisplayUnit, EvalContext, ParamLength};

use crate::{
    panels::{AlignEdgeTarget, ViewportPickMode},
    theme::ThemeTokens,
    widgets::{
        BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, InspectorForm, OrientationPanelEdit,
        OrientationPanelParams, OrientationPickButtons, drag_length_mm, grid_row, inline_banner,
        inspector_grid, render_orientation_panel, section_card,
    },
};

#[inline]
fn round_4dp(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let r = (v * 1e4).round() * 1e-4;
    if r.abs() <= 1e-9 { 0.0 } else { r }
}

fn seed_fixed_box_margin_mm(
    resolved: Option<&ResolvedSetup>,
    stock_transform: &StockTransform,
    axis_idx: usize,
    stock_dim_mm: f64,
    from_max: bool,
) -> f64 {
    let Some(rs) = resolved else {
        return 0.0;
    };
    if !rs.model_aabb_wcs.is_valid() {
        return 0.0;
    }
    let sa = rs.stock.aabb_wcs();
    let ma = rs.model_aabb_wcs;
    let raw = if rs.stock.is_axis_aligned() && stock_transform.is_identity() && sa.is_valid() {
        match (axis_idx, from_max) {
            (0, false) => ma.min.x - sa.min.x,
            (0, true) => sa.max.x - ma.max.x,
            (1, false) => ma.min.y - sa.min.y,
            (1, true) => sa.max.y - ma.max.y,
            (2, false) => ma.min.z - sa.min.z,
            _ => sa.max.z - ma.max.z,
        }
    } else {
        let model_dim = match axis_idx {
            0 => ma.size().x,
            1 => ma.size().y,
            _ => ma.size().z,
        };
        0.5 * (stock_dim_mm - model_dim)
    };
    round_4dp(raw.max(0.0))
}

#[derive(Clone, Copy)]
pub(super) struct StockTabView<'a> {
    pub(super) setup_idx: usize,
    pub(super) is_pure_2d: bool,
    pub(super) eval_ctx: &'a EvalContext,
    pub(super) display_unit: DisplayUnit,
    pub(super) resolved: Option<Result<&'a ResolvedSetup, &'a str>>,
    pub(super) preceding_setups: &'a [(String, String, bool)],
}

pub(super) fn show_stock_tab(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    view: StockTabView<'_>,
    pick_mode: &mut ViewportPickMode,
    mutated_label: &mut Option<&'static str>,
) {
    let idx = view.setup_idx;
    if idx > 0 && !view.preceding_setups.is_empty() {
        section_card(
            ui,
            ("stock_carryover_card", idx),
            "Stock Carryover",
            true,
            |ui| {
                render_stock_carryover_body(ui, setup, view, mutated_label);
            },
        );
    }
    section_card(
        ui,
        ("stock_geom_card", idx),
        "Stock Geometry & Dimensions",
        true,
        |ui| {
            render_stock_geom_body(ui, setup, view, mutated_label);
        },
    );
    section_card(
        ui,
        ("stock_offsets_card", idx),
        "Stock Offsets",
        true,
        |ui| {
            render_stock_offsets_body(ui, setup, view, mutated_label);
        },
    );
    section_card(
        ui,
        ("stock_orient_card", idx),
        "Stock Orientation & Placement",
        !setup.stock_transform.is_identity(),
        |ui| {
            render_stock_orientation_body(ui, setup, view, pick_mode, mutated_label);
        },
    );
}

fn render_stock_orientation_body(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    view: StockTabView<'_>,
    pick_mode: &mut ViewportPickMode,
    mutated_label: &mut Option<&'static str>,
) {
    let setup_idx = view.setup_idx;
    if setup.stock_transform.has_xy_tilt() {
        inline_banner(
            ui,
            BannerKind::Info,
            "Tilted stock automatically uses volumetric Tri-Dexel simulation for accurate sloped-blank verification.",
        );
        ui.add_space(4.0);
    }

    let has_extra_shift = setup
        .stock_transform
        .translate_mm
        .iter()
        .any(|v| v.abs() > 1e-6);
    if has_extra_shift {
        inline_banner(
            ui,
            BannerKind::Warn,
            "Extra stock shift active -- offsets above are shifted by this translation.",
        );
        ui.add_space(3.0);
        if ui
            .small_button("Clear Shift")
            .on_hover_text(
                "Reset extra stock translation to [0, 0, 0] while keeping any stock rotation",
            )
            .clicked()
        {
            setup.stock_transform.translate_mm = [0.0; 3];
            *mutated_label = Some("Clear Setup Stock Shift");
        }
        ui.add_space(4.0);
    }

    let edit = render_orientation_panel(
        ui,
        ("setup_stock_pose_panel", setup_idx),
        OrientationPanelParams {
            rotate_deg: setup.stock_transform.rotate_deg,
            translate_mm: setup.stock_transform.translate_mm,
            display_unit: view.display_unit,
            is_identity: setup.stock_transform.is_identity(),
            show_translation: has_extra_shift,
            reset_label: "Reset Stock Orientation & Placement",
            reset_tooltip: "Restore raw stock orientation and placement to Setup WCS alignment",
            pick_buttons: Some(OrientationPickButtons {
                face_mode: ViewportPickMode::PickStockAlignFace { setup_idx },
                face_label: "Pick Face -> +Z...",
                face_active_label: "Picking Stock +Z Face...",
                face_tooltip: "Click any planar STEP face or mesh triangle to orient stock +Z along its normal",
                edge_x_mode: ViewportPickMode::PickStockAlignEdge {
                    setup_idx,
                    target_axis: AlignEdgeTarget::PosX,
                },
                edge_x_label: "Pick Edge -> +X...",
                edge_x_active_label: "Picking Stock +X Edge...",
                edge_x_tooltip: "Click a straight 3D edge to clock stock +X along that edge direction",
                edge_y_mode: Some(ViewportPickMode::PickStockAlignEdge {
                    setup_idx,
                    target_axis: AlignEdgeTarget::PosY,
                }),
                edge_y_label: "Pick Edge -> +Y...",
                edge_y_active_label: "Picking Stock +Y Edge...",
                edge_y_tooltip: "Click a straight 3D edge to clock stock +Y along that edge direction",
                enabled: !view.is_pure_2d,
            }),
        },
        Some(pick_mode),
    );

    match edit {
        OrientationPanelEdit::None => {}
        OrientationPanelEdit::ApplyAxisAngle { axis, angle_deg } => {
            if let Ok(next) = setup
                .stock_transform
                .rotated_axis_angle_deg(axis, angle_deg)
            {
                setup.stock_transform = next;
                *mutated_label = Some("Rotate Setup Stock");
            }
        }
        OrientationPanelEdit::EulerChanged { rotate_deg } => {
            let next =
                StockTransform::with_euler_deg(rotate_deg, setup.stock_transform.translate_mm);
            if next.validate().is_ok() {
                setup.stock_transform = next;
                *mutated_label = Some("Edit Setup Stock Rotation");
            }
        }
        OrientationPanelEdit::TranslateChanged { translate_mm } => {
            let next =
                StockTransform::with_euler_deg(setup.stock_transform.rotate_deg, translate_mm);
            if next.validate().is_ok() {
                setup.stock_transform = next;
                *mutated_label = Some("Edit Setup Stock Placement");
            }
        }
        OrientationPanelEdit::Reset => {
            setup.stock_transform = StockTransform::IDENTITY;
            *mutated_label = Some("Reset Setup Stock Transform");
        }
    }
}

fn render_stock_carryover_body(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    view: StockTabView<'_>,
    mutated_label: &mut Option<&'static str>,
) {
    let selected_label = match setup.carryover_from_setup_id.as_deref() {
        None => "Independent Raw Stock".to_string(),
        Some(src_id) => view
            .preceding_setups
            .iter()
            .find(|(id, _, _)| id == src_id)
            .map_or_else(
                || format!("Carry Over From: {src_id} (missing)"),
                |(_, name, _)| format!("Carry Over From: {name}"),
            ),
    };

    inspector_grid(ui, ("stock_carryover_grid", view.setup_idx), |ui| {
        grid_row(
            ui,
            "Stock Source",
            Some(
                "Choose whether this Setup starts from an independent raw blank or carries over the exact machined 3D Tri-Dexel stock from a preceding Setup",
            ),
            |ui| {
                egui::ComboBox::from_id_salt(("stock_carryover_cb", view.setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut setup.carryover_from_setup_id,
                                None,
                                "Independent Raw Stock",
                            )
                            .on_hover_text(
                                "Start this Setup from a fresh raw stock blank defined below",
                            )
                            .changed()
                        {
                            *mutated_label = Some("Disable Stock Carryover");
                        }
                        for (sid, sname, _) in view.preceding_setups {
                            if ui
                                .selectable_value(
                                    &mut setup.carryover_from_setup_id,
                                    Some(sid.clone()),
                                    format!("Carry Over From: {sname}"),
                                )
                                .on_hover_text(format!(
                                    "Transfer the exact machined volumetric Tri-Dexel solid from '{sname}' into this Setup's WCS for rest-aware Op-2 roughing and continuous simulation"
                                ))
                                .changed()
                            {
                                *mutated_label = Some("Change Stock Carryover Source");
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Carry over remaining machined stock from an earlier Setup for multi-sided / flip-part machining (G54 -> G55)",
                    );
            },
        );
    });

    if let Some(src_id) = setup.carryover_from_setup_id.as_deref() {
        ui.add_space(4.0);
        if let Some((_, sname, all_clean)) =
            view.preceding_setups.iter().find(|(id, _, _)| id == src_id)
        {
            if *all_clean {
                inline_banner(
                    ui,
                    BannerKind::Info,
                    format!(
                        "Carryover active from '{sname}' (up-to-date). Rest-aware Op-2 toolpaths & simulation start from '{sname}' remaining 3D stock; Tri-Dexel preserves underside cavities while Heightmap projects top Z."
                    ),
                );
            } else {
                inline_banner(
                    ui,
                    BannerKind::Warn,
                    format!(
                        "Upstream setup '{sname}' has ungenerated or dirty toolpaths — press Ctrl+G to regenerate before simulating."
                    ),
                );
            }
        } else {
            inline_banner(
                ui,
                BannerKind::Error,
                format!("Carryover source setup '{src_id}' was not found among preceding setups."),
            );
        }
    }
}

fn render_stock_geom_body(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    view: StockTabView<'_>,
    mutated_label: &mut Option<&'static str>,
) {
    let StockTabView {
        setup_idx,
        is_pure_2d,
        eval_ctx,
        display_unit,
        resolved,
        ..
    } = view;

    let rotary_axis = setup
        .rotary
        .is_enabled()
        .then(|| setup.rotary.axis.to_stock_axis());
    let resolved_ok = resolved.and_then(Result::ok);
    inspector_grid(ui, ("stock_geom_grid", setup_idx), |ui| {
        let mut f = InspectorForm::new(ui, ("stock_geom_form", setup_idx), eval_ctx);
        f.set_tip("Raw stock blank shape and sizing mode")
            .row("Stock Mode", |ui| {
                render_stock_mode_combo(
                    ui,
                    setup_idx,
                    resolved_ok,
                    rotary_axis,
                    is_pure_2d,
                    &mut setup.stock,
                    mutated_label,
                );
            });

        match &mut setup.stock {
            StockConfig::RelativeBox {
                sheet_thickness_z,
                round_increment_mm,
                ..
            } => {
                if is_pure_2d {
                    f.set_tip("Nominal flat stock Z thickness for Pure-2D sketch jobs")
                        .len(
                            "Sheet Thickness (Z)",
                            sheet_thickness_z,
                            "Edit Pure-2D Sheet Thickness",
                        );
                }
                let mut round_on = round_increment_mm.is_some();
                f.set_tip(
                    "Round computed stock blank dimensions up to a standard saw-cut increment",
                )
                .row("Round Saw Blank", |ui| {
                    if ui
                        .checkbox(&mut round_on, "Round up")
                        .on_hover_text(
                            "Round computed stock blank dimensions up to the nearest saw-cut step",
                        )
                        .changed()
                    {
                        *round_increment_mm = round_on.then_some(5.0);
                        *mutated_label = Some("Toggle Stock Rounding");
                    }
                    if let Some(inc_mm) = round_increment_mm
                        && drag_length_mm(
                            ui,
                            ("stk_round_inc", setup_idx),
                            inc_mm,
                            display_unit,
                            0.1,
                            250.0,
                            0.5,
                            INPUT_COL_WIDTH,
                        )
                    {
                        *mutated_label = Some("Edit Stock Rounding Increment");
                    }
                });
            }
            StockConfig::FixedBox {
                width_x,
                depth_y,
                height_z,
                ..
            } => {
                f.set_tip("Total fixed-size stock blank dimension in Setup WCS")
                    .len("Width (WCS X)", width_x, "Edit Fixed Stock Width");
                f.set_tip("Total fixed-size stock blank dimension in Setup WCS")
                    .len("Depth (WCS Y)", depth_y, "Edit Fixed Stock Depth");
                f.set_tip("Total fixed-size stock blank dimension in Setup WCS")
                    .len("Height (WCS Z)", height_z, "Edit Fixed Stock Height");
            }
            StockConfig::RelativeCylinder { axis, .. } => {
                f.set_tip("Principal WCS axis of round bar stock").combo(
                    "Bar Axis",
                    axis,
                    &StockAxis::ALL,
                    StockAxis::label,
                    "Change Cylinder Stock Axis",
                );
            }
            StockConfig::FixedCylinder {
                axis,
                diameter,
                length,
                ..
            } => {
                f.set_tip("Principal WCS axis of round bar stock").combo(
                    "Bar Axis",
                    axis,
                    &StockAxis::ALL,
                    StockAxis::label,
                    "Change Cylinder Stock Axis",
                );
                f.set_tip("Outer diameter of cylindrical bar stock").len(
                    "Bar Diameter",
                    diameter,
                    "Edit Cylinder Diameter",
                );
                f.set_tip("Total axial length of cylindrical bar stock")
                    .len("Bar Length", length, "Edit Cylinder Length");
            }
        }
        if let Some(lbl) = f.take_undo_label() {
            *mutated_label = Some(lbl);
        }
    });

    if let Some(Ok(rs)) = resolved {
        let fmt = |v| display_unit.format_length(v);
        let sa = rs.stock.aabb_wcs();
        let has_3d_model = !is_pure_2d && rs.model_aabb_wcs.is_valid();
        let mut lines = Vec::new();
        if has_3d_model {
            let m = rs.model_aabb_wcs.size();
            lines.push(format!("Model: {} x {} x {}", fmt(m.x), fmt(m.y), fmt(m.z)));
        }
        match rs.stock {
            ResolvedStockGeometry::Box {
                local_half_extents_mm: h,
                ..
            } => {
                lines.push(format!(
                    "Stock: {} x {} x {}",
                    fmt(2.0 * h.x),
                    fmt(2.0 * h.y),
                    fmt(2.0 * h.z),
                ));
            }
            ResolvedStockGeometry::Cylinder {
                axis,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                ..
            } => {
                let ax = match axis {
                    StockAxis::X => "X",
                    StockAxis::Y => "Y",
                    StockAxis::Z => "Z",
                };
                lines.push(format!(
                    "Stock: Dia {} x Len {} ({ax} axis)",
                    fmt(2.0 * radius_mm),
                    fmt((max_axial_mm - min_axial_mm).abs()),
                ));
            }
        }
        if has_3d_model && sa.is_valid() {
            let ma = rs.model_aabb_wcs;
            let neg_x = ma.min.x - sa.min.x;
            let pos_x = sa.max.x - ma.max.x;
            lines.push(format!(
                "WCS X: {} .. {} (stub -X {}, +X {})",
                fmt(sa.min.x),
                fmt(sa.max.x),
                fmt(neg_x),
                fmt(pos_x),
            ));
        }
        if !rs.stock.is_axis_aligned() && sa.is_valid() {
            let s = sa.size();
            lines.push(format!(
                "WCS AABB: {} x {} x {}",
                fmt(s.x),
                fmt(s.y),
                fmt(s.z),
            ));
        }
        ui.add_space(5.0);
        inline_banner(ui, BannerKind::Info, lines.join("\n"));
    }
}

fn render_stock_mode_combo(
    ui: &mut egui::Ui,
    setup_idx: usize,
    resolved: Option<&ResolvedSetup>,
    rotary_axis: Option<StockAxis>,
    is_pure_2d: bool,
    stock: &mut StockConfig,
    mutated_label: &mut Option<&'static str>,
) {
    let cur_mode = stock.mode_kind();
    egui::ComboBox::from_id_salt(("stock_mode_cb", setup_idx))
        .width(COMBO_COL_WIDTH)
        .truncate()
        .selected_text(stock.kind_label())
        .show_ui(ui, |ui| {
            let is_rbox = cur_mode == StockModeKind::RelativeBox;
            if ui
                .selectable_label(is_rbox, "Relative Box Stock")
                .on_hover_text("Size rectangular stock automatically from the model bounding box plus margins")
                .clicked()
                && !is_rbox
            {
                *stock = stock.converted_to_mode(
                    StockModeKind::RelativeBox,
                    resolved,
                    rotary_axis,
                    is_pure_2d,
                );
                *mutated_label = Some("Change Stock Mode to Relative Box");
            }
            let is_fbox = cur_mode == StockModeKind::FixedBox;
            if ui
                .selectable_label(is_fbox, "Fixed-Size Box Stock")
                .on_hover_text("Specify exact rectangular raw stock width, depth, and height")
                .clicked()
                && !is_fbox
            {
                *stock = stock.converted_to_mode(
                    StockModeKind::FixedBox,
                    resolved,
                    rotary_axis,
                    is_pure_2d,
                );
                *mutated_label = Some("Change Stock Mode to Fixed Box");
            }
            let is_rcyl = cur_mode == StockModeKind::RelativeCylinder;
            if ui
                .selectable_label(is_rcyl, "Relative Cylindrical Stock")
                .on_hover_text("Size round bar stock automatically from the model diameter/length plus margins")
                .clicked()
                && !is_rcyl
            {
                *stock = stock.converted_to_mode(
                    StockModeKind::RelativeCylinder,
                    resolved,
                    rotary_axis,
                    is_pure_2d,
                );
                *mutated_label = Some("Change Stock Mode to Relative Cylinder");
            }
            let is_fcyl = cur_mode == StockModeKind::FixedCylinder;
            if ui
                .selectable_label(is_fcyl, "Fixed Cylindrical Stock")
                .on_hover_text("Specify exact round bar stock diameter and length")
                .clicked()
                && !is_fcyl
            {
                *stock = stock.converted_to_mode(
                    StockModeKind::FixedCylinder,
                    resolved,
                    rotary_axis,
                    is_pure_2d,
                );
                *mutated_label = Some("Change Stock Mode to Fixed Cylinder");
            }
        })
        .response
        .on_hover_text("Choose raw stock blank shape and sizing mode (relative or fixed box/cylinder)");
}

fn render_stock_offsets_body(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    view: StockTabView<'_>,
    mutated_label: &mut Option<&'static str>,
) {
    let setup_idx = view.setup_idx;
    inspector_grid(ui, ("stock_offsets_grid", setup_idx), |ui| {
        let mut f = InspectorForm::new(ui, ("stock_offsets_form", setup_idx), view.eval_ctx);
        match &mut setup.stock {
            StockConfig::RelativeBox {
                side_pos_x,
                side_neg_x,
                side_pos_y,
                side_neg_y,
                symmetric_xy,
                top_offset_z,
                bottom_offset_z,
                ..
            } => {
                if f.set_tip("Apply identical side stock on ±X and ±Y").check(
                    "Symmetric XY",
                    symmetric_xy,
                    "Mirror ±X / ±Y",
                    "Toggle Symmetric Stock Margins",
                ) && *symmetric_xy
                {
                    *side_neg_x = side_pos_x.clone();
                    *side_neg_y = side_pos_y.clone();
                }
                let px_lbl = if *symmetric_xy {
                    "Side X Margin (±X)"
                } else {
                    "Side +X Margin"
                };
                if f.set_tip("Extra raw side stock outside model XY bounds")
                    .len(px_lbl, side_pos_x, "Edit Stock Side Margin")
                    && *symmetric_xy
                {
                    *side_neg_x = side_pos_x.clone();
                }
                if !*symmetric_xy {
                    f.set_tip("Extra raw side stock outside model XY bounds")
                        .len("Side -X Margin", side_neg_x, "Edit Stock -X Margin");
                }
                let py_lbl = if *symmetric_xy {
                    "Side Y Margin (±Y)"
                } else {
                    "Side +Y Margin"
                };
                if f.set_tip("Extra raw side stock outside model XY bounds")
                    .len(py_lbl, side_pos_y, "Edit Stock Y Margin")
                    && *symmetric_xy
                {
                    *side_neg_y = side_pos_y.clone();
                }
                if !*symmetric_xy {
                    f.set_tip("Extra raw side stock outside model XY bounds")
                        .len("Side -Y Margin", side_neg_y, "Edit Stock -Y Margin");
                }
                f.set_tip("Facing stock allowance above model top (+Z)")
                    .len("Top Allowance (+Z)", top_offset_z, "Edit Stock Top Offset");
                f.set_tip("Vise, chuck, or sacrificial tab stock below model bottom (-Z)")
                    .len(
                        "Bottom Holding (-Z)",
                        bottom_offset_z,
                        "Edit Stock Bottom Offset",
                    );
            }
            StockConfig::FixedBox {
                width_x,
                depth_y,
                height_z,
                xy_align,
                z_align,
            } => {
                if view.is_pure_2d {
                    let muted = ThemeTokens::from_ui(f.ui()).text_muted;
                    f.row("Pure-2D Anchor", |ui| {
                        ui.label(
                            egui::RichText::new(
                                "Anchored to Setup WCS Origin (sketch (0, 0) = WCS (0, 0); stock stays fixed when editing sketches).",
                            )
                            .small()
                            .color(muted),
                        );
                    });
                } else {
                    let resolved_ok = view.resolved.and_then(Result::ok);
                    let stock_tf = &setup.stock_transform;
                    let (mut x_align, mut y_align) = xy_align.to_per_axis();
                    let mut xy_dirty = false;

                    // X Alignment
                    let x_label = match x_align {
                        FixedBoxAxisAlign::Center => "Center X",
                        FixedBoxAxisAlign::OffsetFromMin { .. } => "Offset from -X",
                        FixedBoxAxisAlign::OffsetFromMax { .. } => "Offset from +X",
                    };
                    let mut x_mode_changed = false;
                    f.set_tip(
                        "Control how the model is placed along X inside the fixed-size box stock",
                    )
                    .row("X Alignment", |ui| {
                        egui::ComboBox::from_id_salt(("fbox_x_align_cb", setup_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(x_label)
                            .show_ui(ui, |ui| {
                                let is_c = matches!(x_align, FixedBoxAxisAlign::Center);
                                if ui
                                    .selectable_label(is_c, "Center X")
                                    .on_hover_text(
                                        "Center the model symmetrically along X inside the fixed stock blank",
                                    )
                                    .clicked()
                                    && !is_c
                                {
                                    x_align = FixedBoxAxisAlign::Center;
                                    x_mode_changed = true;
                                }
                                let is_min =
                                    matches!(x_align, FixedBoxAxisAlign::OffsetFromMin { .. });
                                if ui
                                    .selectable_label(is_min, "Offset from -X")
                                    .on_hover_text(
                                        "Leave an explicit allowance from the -X stock face to model -X",
                                    )
                                    .clicked()
                                    && !is_min
                                {
                                    let seeded = seed_fixed_box_margin_mm(
                                        resolved_ok,
                                        stock_tf,
                                        0,
                                        width_x.value_mm,
                                        false,
                                    );
                                    x_align = FixedBoxAxisAlign::OffsetFromMin {
                                        offset: ParamLength::from_mm(seeded),
                                    };
                                    x_mode_changed = true;
                                }
                                let is_max =
                                    matches!(x_align, FixedBoxAxisAlign::OffsetFromMax { .. });
                                if ui
                                    .selectable_label(is_max, "Offset from +X")
                                    .on_hover_text(
                                        "Leave an explicit allowance from model +X to the +X stock face",
                                    )
                                    .clicked()
                                    && !is_max
                                {
                                    let seeded = seed_fixed_box_margin_mm(
                                        resolved_ok,
                                        stock_tf,
                                        0,
                                        width_x.value_mm,
                                        true,
                                    );
                                    x_align = FixedBoxAxisAlign::OffsetFromMax {
                                        offset: ParamLength::from_mm(seeded),
                                    };
                                    x_mode_changed = true;
                                }
                            })
                            .response
                            .on_hover_text("Select X alignment of model inside fixed-size box stock");
                    });
                    if x_mode_changed {
                        xy_dirty = true;
                        f.mark_changed("Change Fixed Stock X Alignment");
                    }
                    match &mut x_align {
                        FixedBoxAxisAlign::Center => {}
                        FixedBoxAxisAlign::OffsetFromMin { offset } => {
                            if f.set_tip("Allowance from fixed stock -X face to model -X")
                                .len("Left Allowance (-X)", offset, "Edit Fixed Stock X Offset")
                            {
                                xy_dirty = true;
                            }
                        }
                        FixedBoxAxisAlign::OffsetFromMax { offset } => {
                            if f.set_tip("Allowance from model +X to fixed stock +X face")
                                .len("Right Allowance (+X)", offset, "Edit Fixed Stock X Offset")
                            {
                                xy_dirty = true;
                            }
                        }
                    }

                    // Y Alignment
                    let y_label = match y_align {
                        FixedBoxAxisAlign::Center => "Center Y",
                        FixedBoxAxisAlign::OffsetFromMin { .. } => "Offset from -Y",
                        FixedBoxAxisAlign::OffsetFromMax { .. } => "Offset from +Y",
                    };
                    let mut y_mode_changed = false;
                    f.set_tip(
                        "Control how the model is placed along Y inside the fixed-size box stock",
                    )
                    .row("Y Alignment", |ui| {
                        egui::ComboBox::from_id_salt(("fbox_y_align_cb", setup_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(y_label)
                            .show_ui(ui, |ui| {
                                let is_c = matches!(y_align, FixedBoxAxisAlign::Center);
                                if ui
                                    .selectable_label(is_c, "Center Y")
                                    .on_hover_text(
                                        "Center the model symmetrically along Y inside the fixed stock blank",
                                    )
                                    .clicked()
                                    && !is_c
                                {
                                    y_align = FixedBoxAxisAlign::Center;
                                    y_mode_changed = true;
                                }
                                let is_min =
                                    matches!(y_align, FixedBoxAxisAlign::OffsetFromMin { .. });
                                if ui
                                    .selectable_label(is_min, "Offset from -Y")
                                    .on_hover_text(
                                        "Leave an explicit allowance from the -Y stock face to model -Y",
                                    )
                                    .clicked()
                                    && !is_min
                                {
                                    let seeded = seed_fixed_box_margin_mm(
                                        resolved_ok,
                                        stock_tf,
                                        1,
                                        depth_y.value_mm,
                                        false,
                                    );
                                    y_align = FixedBoxAxisAlign::OffsetFromMin {
                                        offset: ParamLength::from_mm(seeded),
                                    };
                                    y_mode_changed = true;
                                }
                                let is_max =
                                    matches!(y_align, FixedBoxAxisAlign::OffsetFromMax { .. });
                                if ui
                                    .selectable_label(is_max, "Offset from +Y")
                                    .on_hover_text(
                                        "Leave an explicit allowance from model +Y to the +Y stock face",
                                    )
                                    .clicked()
                                    && !is_max
                                {
                                    let seeded = seed_fixed_box_margin_mm(
                                        resolved_ok,
                                        stock_tf,
                                        1,
                                        depth_y.value_mm,
                                        true,
                                    );
                                    y_align = FixedBoxAxisAlign::OffsetFromMax {
                                        offset: ParamLength::from_mm(seeded),
                                    };
                                    y_mode_changed = true;
                                }
                            })
                            .response
                            .on_hover_text("Select Y alignment of model inside fixed-size box stock");
                    });
                    if y_mode_changed {
                        xy_dirty = true;
                        f.mark_changed("Change Fixed Stock Y Alignment");
                    }
                    match &mut y_align {
                        FixedBoxAxisAlign::Center => {}
                        FixedBoxAxisAlign::OffsetFromMin { offset } => {
                            if f.set_tip("Allowance from fixed stock -Y face to model -Y")
                                .len("Front Allowance (-Y)", offset, "Edit Fixed Stock Y Offset")
                            {
                                xy_dirty = true;
                            }
                        }
                        FixedBoxAxisAlign::OffsetFromMax { offset } => {
                            if f.set_tip("Allowance from model +Y to fixed stock +Y face")
                                .len("Back Allowance (+Y)", offset, "Edit Fixed Stock Y Offset")
                            {
                                xy_dirty = true;
                            }
                        }
                    }

                    if xy_dirty {
                        *xy_align = FixedBoxXyAlign::from_per_axis(x_align, y_align);
                    }

                    // Z Alignment
                    let z_label = match z_align {
                        FixedBoxZAlign::CenterZ => "Center Z",
                        FixedBoxZAlign::OffsetFromTop { .. } => "Offset from Top (+Z)",
                        FixedBoxZAlign::OffsetFromBottom { .. } => "Offset from Bottom (-Z)",
                    };
                    let mut z_changed = false;
                    f.set_tip(
                        "Control how the model is placed vertically in Z inside the fixed-size box stock (use Center Z for rectangular rotary bar stock)",
                    )
                    .row("Z Alignment", |ui| {
                        egui::ComboBox::from_id_salt(("fbox_z_align_cb", setup_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(z_label)
                            .show_ui(ui, |ui| {
                                let is_center = matches!(z_align, FixedBoxZAlign::CenterZ);
                                if ui
                                    .selectable_label(is_center, "Center Z")
                                    .on_hover_text(
                                        "Center the model symmetrically along Z inside the fixed box stock (recommended for 4th-axis rectangular bar stock)",
                                    )
                                    .clicked()
                                    && !is_center
                                {
                                    *z_align = FixedBoxZAlign::CenterZ;
                                    z_changed = true;
                                }
                                let is_top =
                                    matches!(z_align, FixedBoxZAlign::OffsetFromTop { .. });
                                if ui
                                    .selectable_label(is_top, "Offset from Top (+Z)")
                                    .on_hover_text(
                                        "Place stock top above model top by the specified Top Allowance",
                                    )
                                    .clicked()
                                    && !is_top
                                {
                                    let seeded = seed_fixed_box_margin_mm(
                                        resolved_ok,
                                        stock_tf,
                                        2,
                                        height_z.value_mm,
                                        true,
                                    );
                                    *z_align = FixedBoxZAlign::OffsetFromTop {
                                        top_allowance: ParamLength::from_mm(seeded),
                                    };
                                    z_changed = true;
                                }
                                let is_bot =
                                    matches!(z_align, FixedBoxZAlign::OffsetFromBottom { .. });
                                if ui
                                    .selectable_label(is_bot, "Offset from Bottom (-Z)")
                                    .on_hover_text(
                                        "Place stock bottom below model bottom by the specified Bottom Allowance",
                                    )
                                    .clicked()
                                    && !is_bot
                                {
                                    let seeded = seed_fixed_box_margin_mm(
                                        resolved_ok,
                                        stock_tf,
                                        2,
                                        height_z.value_mm,
                                        false,
                                    );
                                    *z_align = FixedBoxZAlign::OffsetFromBottom {
                                        bottom_allowance: ParamLength::from_mm(seeded),
                                    };
                                    z_changed = true;
                                }
                            })
                            .response
                            .on_hover_text("Select Z alignment of model inside fixed-size box stock");
                    });
                    if z_changed {
                        f.mark_changed("Change Fixed Stock Z Alignment");
                    }
                    match z_align {
                        FixedBoxZAlign::OffsetFromTop { top_allowance } => {
                            f.set_tip("Distance from fixed stock top down to model top")
                                .len(
                                    "Top Allowance (+Z)",
                                    top_allowance,
                                    "Edit Fixed Stock Top Allowance",
                                );
                        }
                        FixedBoxZAlign::OffsetFromBottom { bottom_allowance } => {
                            f.set_tip("Distance from fixed stock bottom up to model bottom")
                                .len(
                                    "Bottom Allowance (-Z)",
                                    bottom_allowance,
                                    "Edit Fixed Stock Bottom Allowance",
                                );
                        }
                        FixedBoxZAlign::CenterZ => {}
                    }
                }
            }
            StockConfig::RelativeCylinder {
                axis,
                radial_offset,
                top_offset,
                bottom_offset,
            } => {
                let (pos_lbl, neg_lbl, pos_tip, neg_tip) = match *axis {
                    StockAxis::X => (
                        "End Margin (+X)",
                        "Chuck Margin (-X)",
                        "Axial facing allowance on the +X end of the bar stock",
                        "Axial chuck or holding stub allowance on the -X end of the bar stock",
                    ),
                    StockAxis::Y => (
                        "End Margin (+Y)",
                        "Chuck Margin (-Y)",
                        "Axial facing allowance on the +Y end of the bar stock",
                        "Axial chuck or holding stub allowance on the -Y end of the bar stock",
                    ),
                    StockAxis::Z => (
                        "Top Margin (+Z)",
                        "Bottom Chuck (-Z)",
                        "Axial facing stock allowance above model top (+Z)",
                        "Vise, chuck, or sacrificial tab stock below model bottom (-Z)",
                    ),
                };
                f.set_tip("Extra radial stock outside part bounding radius")
                    .len(
                        "Radial Margin",
                        radial_offset,
                        "Edit Cylinder Radial Offset",
                    );
                f.set_tip(pos_tip)
                    .len(pos_lbl, top_offset, "Edit Cylinder Top Offset");
                f.set_tip(neg_tip)
                    .len(neg_lbl, bottom_offset, "Edit Cylinder Bottom Offset");
            }
            StockConfig::FixedCylinder {
                axis,
                axial_top_offset,
                ..
            } => {
                let (pos_lbl, pos_tip) = match *axis {
                    StockAxis::X => (
                        "Facing Offset (+X)",
                        "Axial facing allowance on the +X end of the bar stock",
                    ),
                    StockAxis::Y => (
                        "Facing Offset (+Y)",
                        "Axial facing allowance on the +Y end of the bar stock",
                    ),
                    StockAxis::Z => (
                        "Top Facing Offset (+Z)",
                        "Axial facing allowance above model top (+Z)",
                    ),
                };
                f.set_tip(pos_tip)
                    .len(pos_lbl, axial_top_offset, "Edit Cylinder Top Offset");
            }
        }
        if let Some(lbl) = f.take_undo_label() {
            *mutated_label = Some(lbl);
        }
    });

    if matches!(setup.wcs.origin, WcsOriginMode::StockBoxPoint { .. }) {
        let tok = ThemeTokens::from_ui(ui);
        ui.add_space(4.0);
        ui.colored_label(
            tok.text_muted,
            "Note: WCS (0,0,0) is anchored to Stock Box and moves with the stock datum.",
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{BodyId, CadDocument, SolidBody};
    use chip_cam::{
        FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, Operation, OperationKind,
        OperationStatus, ResolvedSetup, ResolvedStockGeometry, RotaryAxisKind, RotaryDriveMode,
        StockAxis, StockConfig, StockTransform, WcsOriginMode,
    };
    use chip_math::{Aabb3, DVec3, ParamLength};
    use chip_project::{ProjectDocument, UndoHistory};

    use crate::panels::{
        SetupTab, ViewportPickMode,
        setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
    };

    fn dummy_3d_cad_doc(size: DVec3) -> CadDocument {
        let mut doc = CadDocument::empty();
        let aabb = Aabb3::new(DVec3::ZERO, size);
        doc.bodies.push(SolidBody {
            id: BodyId(0),
            name: "Part".to_string(),
            step_entity_id: None,
            occurrence_key: None,
            faces: Vec::new(),
            edges: Vec::new(),
            aabb_mm: aabb,
        });
        doc.aabb_mm = aabb;
        doc
    }

    fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            visit(&cs.shape, out);
        }
    }

    fn find_text_center(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_center(s, needle)),
            _ => None,
        }
    }

    fn click_at(pt: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pt),
            egui::Event::PointerButton {
                pos: pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    fn run_stock_tab_frame_with_cad(
        ctx: &egui::Context,
        project: &mut ProjectDocument,
        history: &mut UndoHistory,
        cad_doc: Option<&CadDocument>,
        resolved: Option<&ResolvedSetup>,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut tab = SetupTab::Stock;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut m_changed = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_sj = false;
        let mut open_post: Option<String> = None;
        let mut doc_session = chip_project::ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(history),
        );
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440.0, 1400.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session: &mut doc_session,
                            setup_idx: 0,
                            project_dir: None,
                            cad_doc,
                            resolved: resolved.map(Ok),
                            resolved_fixtures: &[],
                            fixture_safety: FixtureSafetySummary::default(),
                            tab: &mut tab,
                            pick_mode: &mut pick_mode,
                            selected_fixture_idx: &mut sel_fix,
                            show_fixtures: &mut show_fix,
                            show_27pt_dots: &mut show_27,
                            show_z_planes: &mut show_z,
                            machines: &[],
                            open_machine_manager: &mut open_mm,
                            open_post_inspector: &mut open_post,
                            machine_changed: &mut m_changed,
                            switch_machine_id: &mut sw_mid,
                            import_fixture_requested: &mut imp_fix,
                            open_flip_jig_wizard: &mut open_fj,
                            open_fixture_plate_wizard: &mut false,
                            open_soft_jaw_wizard: &mut open_sj,
                            multi_part: None,
                        },
                    );
                });
            },
        );
        let (s_doc, s_hist) = doc_session.legacy_doc_and_history_mut();
        std::mem::swap(project, s_doc);
        std::mem::swap(history, s_hist);
        out.textures_delta.clear();
        out.shapes
    }

    fn run_stock_tab_frame(
        ctx: &egui::Context,
        project: &mut ProjectDocument,
        history: &mut UndoHistory,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        run_stock_tab_frame_with_cad(ctx, project, history, None, None, events)
    }

    #[test]
    fn m86_fixed_box_xy_z_alignment_controls_and_rotary_center_z_default() {
        let doc = dummy_3d_cad_doc(DVec3::new(60.0, 40.0, 15.0));

        // 1. Standard 3-axis Setup: switching Stock Mode to Fixed-Size Box Stock defaults z_align to OffsetFromTop
        let ctx3 = egui::Context::default();
        let mut proj3 = ProjectDocument::new("fixed_box_3axis");
        let mut op = Operation::new("op1", "Face", OperationKind::Facing);
        op.runtime_status = OperationStatus::Clean;
        proj3.setups[0].operations = vec![op];
        let mut hist3 = UndoHistory::default();

        let _ =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let s1 =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let mode_pt = s1
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Relative Box Stock"))
            .expect("Stock Mode combo must show Relative Box Stock");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(mode_pt),
        );
        let s_open =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let fbox_pt = s_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Fixed-Size Box Stock"))
            .expect("Fixed-Size Box Stock option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(fbox_pt),
        );
        assert!(matches!(
            proj3.setups[0].stock,
            StockConfig::FixedBox {
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::OffsetFromTop { .. },
                ..
            }
        ));
        assert_eq!(
            proj3.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert!(hist3.can_undo());

        // 2. Switch X Alignment from Center X -> Offset from -X (keeping Y Center!) and verify Left Allowance (-X) renders
        let _ =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let s_fb =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let x_pt = s_fb
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Center X"))
            .expect("X Alignment combo must render Center X");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(x_pt),
        );
        let s_x_open =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let xmin_pt = s_x_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Offset from -X"))
            .expect("Offset from -X option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(xmin_pt),
        );
        assert!(matches!(
            proj3.setups[0].stock,
            StockConfig::FixedBox {
                xy_align: FixedBoxXyAlign::PerAxis {
                    x: FixedBoxAxisAlign::OffsetFromMin { .. },
                    y: FixedBoxAxisAlign::Center,
                },
                ..
            }
        ));
        let _ =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let s_after_x =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let mut t_x = Vec::new();
        collect_texts(&s_after_x, &mut t_x);
        let j_x = t_x.join("\n");
        assert!(
            j_x.contains("Left Allowance (-X)") && j_x.contains("Center Y"),
            "Per-axis X offset must display Left Allowance (-X) while Y remains Center Y; got:\n{j_x}"
        );

        // 3. Switch Z Alignment from Offset from Top (+Z) -> Offset from Bottom (-Z) -> Center Z
        let z_pt = s_after_x
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Offset from Top (+Z)"))
            .expect("Z Alignment combo must render Offset from Top (+Z)");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(z_pt),
        );
        let s_z_open =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let bot_pt = s_z_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Offset from Bottom (-Z)"))
            .expect("Offset from Bottom (-Z) option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(bot_pt),
        );
        assert!(matches!(
            proj3.setups[0].stock,
            StockConfig::FixedBox {
                z_align: FixedBoxZAlign::OffsetFromBottom { .. },
                ..
            }
        ));
        let _ =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let s_bot =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let mut t_bot = Vec::new();
        collect_texts(&s_bot, &mut t_bot);
        assert!(
            t_bot.join("\n").contains("Bottom Allowance (-Z)"),
            "OffsetFromBottom must display Bottom Allowance (-Z)"
        );

        let z_pt2 = s_bot
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Offset from Bottom (-Z)"))
            .expect("Z Alignment combo must render Offset from Bottom (-Z)");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(z_pt2),
        );
        let s_z_open2 =
            run_stock_tab_frame_with_cad(&ctx3, &mut proj3, &mut hist3, Some(&doc), None, vec![]);
        let cz_pt = s_z_open2
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Center Z"))
            .expect("Center Z option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx3,
            &mut proj3,
            &mut hist3,
            Some(&doc),
            None,
            click_at(cz_pt),
        );
        assert!(matches!(
            proj3.setups[0].stock,
            StockConfig::FixedBox {
                z_align: FixedBoxZAlign::CenterZ,
                ..
            }
        ));

        // Undo reverts Z Alignment back to OffsetFromBottom
        assert!(hist3.undo(&mut proj3).is_some());
        assert!(matches!(
            proj3.setups[0].stock,
            StockConfig::FixedBox {
                z_align: FixedBoxZAlign::OffsetFromBottom { .. },
                ..
            }
        ));

        // 4. Rotary-enabled Setup: switching Stock Mode to Fixed-Size Box Stock auto-defaults z_align to CenterZ!
        let ctx_rot = egui::Context::default();
        let mut proj_rot = ProjectDocument::new("fixed_box_rotary");
        proj_rot.setups[0].rotary.mode = RotaryDriveMode::Indexed3Plus1;
        proj_rot.setups[0].stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(2.0),
            side_neg_x: ParamLength::from_mm(2.0),
            side_pos_y: ParamLength::from_mm(2.0),
            side_neg_y: ParamLength::from_mm(2.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(1.0),
            bottom_offset_z: ParamLength::from_mm(1.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        };
        let mut hist_rot = UndoHistory::default();
        let _ = run_stock_tab_frame_with_cad(
            &ctx_rot,
            &mut proj_rot,
            &mut hist_rot,
            Some(&doc),
            None,
            vec![],
        );
        let sr1 = run_stock_tab_frame_with_cad(
            &ctx_rot,
            &mut proj_rot,
            &mut hist_rot,
            Some(&doc),
            None,
            vec![],
        );
        let rmode_pt = sr1
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Relative Box Stock"))
            .expect("Rotary Stock Mode combo must show Relative Box Stock");
        let _ = run_stock_tab_frame_with_cad(
            &ctx_rot,
            &mut proj_rot,
            &mut hist_rot,
            Some(&doc),
            None,
            click_at(rmode_pt),
        );
        let sr_open = run_stock_tab_frame_with_cad(
            &ctx_rot,
            &mut proj_rot,
            &mut hist_rot,
            Some(&doc),
            None,
            vec![],
        );
        let rfbox_pt = sr_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Fixed-Size Box Stock"))
            .expect("Fixed-Size Box Stock option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx_rot,
            &mut proj_rot,
            &mut hist_rot,
            Some(&doc),
            None,
            click_at(rfbox_pt),
        );
        assert!(
            matches!(
                proj_rot.setups[0].stock,
                StockConfig::FixedBox {
                    z_align: FixedBoxZAlign::CenterZ,
                    ..
                }
            ),
            "rotary-enabled Setup switching to FixedBox must auto-default z_align to CenterZ; got {:?}",
            proj_rot.setups[0].stock
        );
    }

    #[test]
    fn phase34_stock_mode_switch_preserves_dimensions_axis_and_margins() {
        use chip_cad::{CadKernel, MonstertruckKernel};
        use chip_fixtures::sample_machined_plate_step;

        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), 0.05)
            .unwrap();
        let mut proj = ProjectDocument::new("stock_mode_preserve");
        proj.setups[0].stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(4.0),
            side_neg_x: ParamLength::from_mm(12.0),
            side_pos_y: ParamLength::from_mm(3.0),
            side_neg_y: ParamLength::from_mm(3.0),
            symmetric_xy: false,
            top_offset_z: ParamLength::from_mm(2.0),
            bottom_offset_z: ParamLength::from_mm(5.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        };
        let rs0 = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let orig_sz = rs0.stock.aabb_wcs().size();

        let ctx = egui::Context::default();
        let mut hist = UndoHistory::default();

        // 1. Switch RelativeBox -> FixedBox via UI combo: exact dimensions & asymmetric X margin survive
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            vec![],
        );
        let s1 = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            vec![],
        );
        let mut banner_texts = Vec::new();
        collect_texts(&s1, &mut banner_texts);
        let banner_joined = banner_texts.join("\n");
        assert!(
            banner_joined.contains("Stock:") && banner_joined.contains("WCS X:"),
            "Stock summary banner must display physical Stock dims and WCS X stub span; got:\n{banner_joined}"
        );
        assert!(
            !banner_joined.contains("WCS AABB:"),
            "Axis-aligned stock banner must not append WCS AABB; got:\n{banner_joined}"
        );

        let mode_pt = s1
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Relative Box Stock"))
            .expect("Stock Mode combo must show Relative Box Stock");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            click_at(mode_pt),
        );
        let s_open = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            vec![],
        );
        let fbox_pt = s_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Fixed-Size Box Stock"))
            .expect("Fixed-Size Box Stock option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            click_at(fbox_pt),
        );
        match &proj.setups[0].stock {
            StockConfig::FixedBox {
                width_x,
                depth_y,
                height_z,
                xy_align,
                z_align,
            } => {
                assert!(
                    (width_x.value_mm - orig_sz.x).abs() < 1e-3,
                    "width_x must preserve {} mm (not reset to 100); got {}",
                    orig_sz.x,
                    width_x.value_mm
                );
                assert!((depth_y.value_mm - orig_sz.y).abs() < 1e-3);
                assert!((height_z.value_mm - orig_sz.z).abs() < 1e-3);
                assert!(matches!(
                    xy_align,
                    FixedBoxXyAlign::PerAxis {
                        x: FixedBoxAxisAlign::OffsetFromMin { offset },
                        y: FixedBoxAxisAlign::Center,
                    } if (offset.value_mm - 12.0).abs() < 1e-3
                ));
                assert!(matches!(
                    z_align,
                    FixedBoxZAlign::OffsetFromTop { top_allowance }
                    if (top_allowance.value_mm - 2.0).abs() < 1e-3
                ));
            }
            other => panic!("expected FixedBox, got {other:?}"),
        }

        // 2. Switch FixedBox -> RelativeBox: margins round-trip!
        let rs1 = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs1),
            vec![],
        );
        let s2 = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs1),
            vec![],
        );
        let fb_pt = s2
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Fixed-Size Box Stock"))
            .expect("Stock Mode combo must show Fixed-Size Box Stock");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs1),
            click_at(fb_pt),
        );
        let s2_open = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs1),
            vec![],
        );
        let rb_pt = s2_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Relative Box Stock"))
            .expect("Relative Box Stock option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs1),
            click_at(rb_pt),
        );
        match &proj.setups[0].stock {
            StockConfig::RelativeBox {
                side_pos_x,
                side_neg_x,
                top_offset_z,
                bottom_offset_z,
                ..
            } => {
                assert!((side_pos_x.value_mm - 4.0).abs() < 1e-3);
                assert!((side_neg_x.value_mm - 12.0).abs() < 1e-3);
                assert!((top_offset_z.value_mm - 2.0).abs() < 1e-3);
                assert!((bottom_offset_z.value_mm - 5.0).abs() < 1e-3);
            }
            other => panic!("expected RelativeBox, got {other:?}"),
        }

        // 3. RelativeCylinder (X axis, rotary enabled) -> FixedCylinder preserves X axis & Dia/Len,
        //    and dynamic cylinder labels use +X / -X instead of hardcoded +Z / -Z!
        proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        proj.setups[0].rotary.axis = RotaryAxisKind::XAxis;
        proj.setups[0].stock = StockConfig::RelativeCylinder {
            axis: StockAxis::X,
            radial_offset: ParamLength::from_mm(4.0),
            top_offset: ParamLength::from_mm(3.0),
            bottom_offset: ParamLength::from_mm(9.0),
        };
        let rs_cyl = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_cyl),
            vec![],
        );
        let s_cyl = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_cyl),
            vec![],
        );
        let mut cyl_texts = Vec::new();
        collect_texts(&s_cyl, &mut cyl_texts);
        let cyl_joined = cyl_texts.join("\n");
        assert!(
            cyl_joined.contains("End Margin (+X)") && cyl_joined.contains("Chuck Margin (-X)"),
            "X-axis RelativeCylinder must use dynamic +X / -X offset labels; got:\n{cyl_joined}"
        );
        assert!(
            cyl_joined.contains("Dia ") && cyl_joined.contains("(X axis)"),
            "Cylinder banner must show Dia x Len (X axis); got:\n{cyl_joined}"
        );

        let rc_pt = s_cyl
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Relative Cylindrical Stock"))
            .expect("Relative Cylindrical Stock combo label must render");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_cyl),
            click_at(rc_pt),
        );
        let s_cyl_open = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_cyl),
            vec![],
        );
        let fc_pt = s_cyl_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Fixed Cylindrical Stock"))
            .expect("Fixed Cylindrical Stock option must be painted");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_cyl),
            click_at(fc_pt),
        );
        match &proj.setups[0].stock {
            StockConfig::FixedCylinder {
                axis,
                diameter,
                length,
                axial_top_offset,
            } => {
                assert_eq!(
                    *axis,
                    StockAxis::X,
                    "cylinder axis must survive mode switch"
                );
                let (exp_dia, exp_len) = match rs_cyl.stock {
                    ResolvedStockGeometry::Cylinder {
                        radius_mm,
                        min_axial_mm,
                        max_axial_mm,
                        ..
                    } => (2.0 * radius_mm, (max_axial_mm - min_axial_mm).abs()),
                    _ => panic!("expected resolved cylinder"),
                };
                assert!((diameter.value_mm - exp_dia).abs() < 1e-3);
                assert!((length.value_mm - exp_len).abs() < 1e-3);
                assert!((axial_top_offset.value_mm - 3.0).abs() < 1e-3);
            }
            other => panic!("expected FixedCylinder, got {other:?}"),
        }

        // 4. Rotated stock appends WCS AABB line in banner; Pure-2D FixedBox hides X/Y/Z alignment controls
        proj.setups[0].stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(140.0),
            depth_y: ParamLength::from_mm(100.0),
            height_z: ParamLength::from_mm(30.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        proj.setups[0].stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 25.0], [0.0; 3]);
        let rs_rot = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_rot),
            vec![],
        );
        let s_rot = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_rot),
            vec![],
        );
        let mut rot_texts = Vec::new();
        collect_texts(&s_rot, &mut rot_texts);
        let rot_joined = rot_texts.join("\n");
        assert!(
            rot_joined.contains("WCS AABB:"),
            "Rotated stock banner must append WCS AABB; got:\n{rot_joined}"
        );
        assert!(
            rot_joined.contains("WCS (0,0,0) is anchored to Stock Box"),
            "StockBoxPoint WCS must show subtle Stock Offsets WCS hint; got:\n{rot_joined}"
        );

        // Pure-2D FixedBox hides X/Y/Z alignment combos and shows only Pure-2D Anchor notice
        let s_2d = run_stock_tab_frame_with_cad(&ctx, &mut proj, &mut hist, None, None, vec![]);
        let mut t_2d = Vec::new();
        collect_texts(&s_2d, &mut t_2d);
        let j_2d = t_2d.join("\n");
        assert!(j_2d.contains("Pure-2D Anchor"));
        assert!(
            !j_2d.contains("X Alignment")
                && !j_2d.contains("Y Alignment")
                && !j_2d.contains("Z Alignment"),
            "Pure-2D FixedBox must not render ignored X/Y/Z alignment controls; got:\n{j_2d}"
        );
    }

    #[test]
    fn phase34_fixed_box_per_axis_alignment_and_stock_orientation_clear_shift() {
        use chip_cad::{CadKernel, MonstertruckKernel};
        use chip_fixtures::sample_machined_plate_step;

        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), 0.05)
            .unwrap();
        let mut proj = ProjectDocument::new("fbox_per_axis_and_shift");
        let ms = doc.aabb_mm.size();
        // Fixed stock strictly larger than model by 20 mm in X, 16 mm in Y, 10 mm in Z -> 10/8/5 mm margins when centered!
        proj.setups[0].stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(ms.x + 20.0),
            depth_y: ParamLength::from_mm(ms.y + 16.0),
            height_z: ParamLength::from_mm(ms.z + 10.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        // Non-zero rotation ONLY (zero translation) -> Stock Orientation expands, Move X/Y/Z must be HIDDEN!
        proj.setups[0].stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 15.0], [0.0; 3]);
        proj.setups[0].wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: chip_cam::BoxAnchor27::TOP_FRONT_LEFT,
        };

        let ctx = egui::Context::default();
        let mut hist = UndoHistory::default();

        // 1. Verify Move X/Y/Z hidden when translate_mm == [0, 0, 0]
        let rs0 = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            vec![],
        );
        let s0 = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs0),
            vec![],
        );
        let mut t0 = Vec::new();
        collect_texts(&s0, &mut t0);
        let j0 = t0.join("\n");
        assert!(
            !j0.contains("Move X") && !j0.contains("Move Y") && !j0.contains("Move Z"),
            "Move X/Y/Z must be hidden on [Stock] when stock_transform.translate_mm is zero; got:\n{j0}"
        );
        assert!(
            !j0.contains("Clear Shift"),
            "Clear Shift must not appear when translate_mm is zero"
        );

        // 2. Set non-zero translate_mm -> Move X/Y/Z, warning banner, and Clear Shift appear; clicking Clear Shift zeros translate_mm while keeping rotate_deg!
        proj.setups[0].stock_transform =
            StockTransform::with_euler_deg([0.0, 0.0, 15.0], [7.5, -2.0, 0.0]);
        let rs_shift = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_shift),
            vec![],
        );
        let s_shift = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_shift),
            vec![],
        );
        let mut t_sh = Vec::new();
        collect_texts(&s_shift, &mut t_sh);
        let j_sh = t_sh.join("\n");
        assert!(
            j_sh.contains("Move X") && j_sh.contains("Extra stock shift active"),
            "Non-zero stock translation must reveal Move X/Y/Z and warning banner; got:\n{j_sh}"
        );
        let clear_pt = s_shift
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Clear Shift"))
            .expect("Clear Shift button must render when stock translation is non-zero");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_shift),
            click_at(clear_pt),
        );
        assert_eq!(proj.setups[0].stock_transform.translate_mm, [0.0; 3]);
        assert!(
            (proj.setups[0].stock_transform.rotate_deg[2] - 15.0).abs() < 1e-6,
            "Clear Shift must preserve stock rotation"
        );

        // 3. Reset rotation to identity and switch X Alignment from Center X -> Offset from -X:
        //    offset must be seeded from actual current margin (10.0 mm, NOT hardcoded 5.0 mm!)
        proj.setups[0].stock_transform = StockTransform::IDENTITY;
        let rs_id = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_id),
            vec![],
        );
        let s_id = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_id),
            vec![],
        );
        let x_cb = s_id
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Center X"))
            .expect("Center X combo must render");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_id),
            click_at(x_cb),
        );
        let s_xopen = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_id),
            vec![],
        );
        let xmin_opt = s_xopen
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Offset from -X"))
            .expect("Offset from -X option must render");
        let _ = run_stock_tab_frame_with_cad(
            &ctx,
            &mut proj,
            &mut hist,
            Some(&doc),
            Some(&rs_id),
            click_at(xmin_opt),
        );
        match &proj.setups[0].stock {
            StockConfig::FixedBox {
                xy_align:
                    FixedBoxXyAlign::PerAxis {
                        x: FixedBoxAxisAlign::OffsetFromMin { offset },
                        y: FixedBoxAxisAlign::Center,
                    },
                z_align: FixedBoxZAlign::CenterZ,
                ..
            } => {
                assert!(
                    (offset.value_mm - 10.0).abs() < 1e-3,
                    "X offset must be seeded from actual current 10.0 mm margin; got {}",
                    offset.value_mm
                );
            }
            other => {
                panic!("expected PerAxis(OffsetFromMin(10.0), Center) + CenterZ, got {other:?}")
            }
        }
    }

    #[test]
    fn m88_stock_rounding_increment_preserves_custom_and_converts_units() {
        let ctx = egui::Context::default();
        let mut proj = ProjectDocument::new("round_inc_test");
        proj.display_units = chip_math::DisplayUnit::Inch;
        if let StockConfig::RelativeBox {
            round_increment_mm, ..
        } = &mut proj.setups[0].stock
        {
            *round_increment_mm = Some(6.35);
        }
        let mut hist = UndoHistory::default();

        // 1. Rendering in Inch mode preserves custom 6.35 mm (0.25 in) without overwriting to 5.0 mm
        let _ = run_stock_tab_frame(&ctx, &mut proj, &mut hist, Vec::new());
        let s1 = run_stock_tab_frame(&ctx, &mut proj, &mut hist, Vec::new());
        if let StockConfig::RelativeBox {
            round_increment_mm, ..
        } = &proj.setups[0].stock
        {
            assert_eq!(*round_increment_mm, Some(6.35));
        } else {
            panic!("expected RelativeBox");
        }
        let mut texts = Vec::new();
        collect_texts(&s1, &mut texts);
        let joined = texts.join("\n");
        assert!(
            texts.iter().any(|t| t == "0.25") && texts.iter().any(|t| t.trim() == "in"),
            "Inch mode must display 6.35 mm as 0.25 in; got:\n{joined}"
        );

        // 2. Edit the DragValue in Inch mode: click to enter edit mode, then type "0.5" + Enter -> 12.7 mm
        let dv_pt = s1
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "0.25"))
            .expect("Rounding increment DragValue must display '0.25'");
        let _ = run_stock_tab_frame(&ctx, &mut proj, &mut hist, click_at(dv_pt));
        let edit_events = vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Text("0.5".to_string()),
            egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = run_stock_tab_frame(&ctx, &mut proj, &mut hist, edit_events);
        let _ = run_stock_tab_frame(&ctx, &mut proj, &mut hist, Vec::new());
        if let StockConfig::RelativeBox {
            round_increment_mm, ..
        } = &proj.setups[0].stock
        {
            let v = round_increment_mm.expect("round increment must remain Some");
            assert!(
                (v - 12.7).abs() < 1e-6,
                "0.5 in must convert to 12.7 mm; got {v}"
            );
        } else {
            panic!("expected RelativeBox");
        }

        // 3. Uncheck "Round up" -> None, re-check -> defaults to 5.0 mm, Undo reverts cleanly
        let s2 = run_stock_tab_frame(&ctx, &mut proj, &mut hist, Vec::new());
        let cb_pt = s2
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Round up"))
            .expect("Round Saw Blank row must render 'Round up' checkbox");
        let _ = run_stock_tab_frame(&ctx, &mut proj, &mut hist, click_at(cb_pt));
        assert!(matches!(
            proj.setups[0].stock,
            StockConfig::RelativeBox {
                round_increment_mm: None,
                ..
            }
        ));
        let _ = run_stock_tab_frame(&ctx, &mut proj, &mut hist, click_at(cb_pt));
        assert!(matches!(
            proj.setups[0].stock,
            StockConfig::RelativeBox {
                round_increment_mm: Some(v),
                ..
            } if (v - 5.0).abs() < 1e-6
        ));
        assert!(hist.undo(&mut proj).is_some());
        assert!(matches!(
            proj.setups[0].stock,
            StockConfig::RelativeBox {
                round_increment_mm: None,
                ..
            }
        ));
    }
}
