use chip_cad::CadDocument;
use chip_cam::{
    BoundaryPreviewOverlay, ExtractedSelectionSummary, GeometrySelectionItem,
    MachiningBoundaryMode, Operation, OperationKind, PocketBoundaryMode, ResolvedHeights,
    ResolvedRotaryWindow, ResolvedSetup, RotaryAxialBoundaryMode, StrategyParams, SurfaceMesh3D,
    ToolContainmentMode, resolve_rotary_window_for_preview,
};
use chip_math::{DisplayUnit, EvalContext};
use chip_tools::Tool;

use crate::{
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, InspectorForm, badge_pill, inline_banner, inspector_grid,
        section_card,
    },
};

const CONTAINMENT_ORDER: [ToolContainmentMode; 3] = [
    ToolContainmentMode::ToolInsideBoundary,
    ToolContainmentMode::ToolCenterOnBoundary,
    ToolContainmentMode::ToolOutsideBoundary,
];

fn boundary_source_ui_label(mode: MachiningBoundaryMode) -> &'static str {
    match mode {
        MachiningBoundaryMode::StockBox => "Stock Bounds",
        MachiningBoundaryMode::ModelBoundingBox => "Model Bounds",
        MachiningBoundaryMode::ModelSilhouette => "Model Silhouette",
        MachiningBoundaryMode::SelectedRegions => "Selected 2D Contours",
    }
}

fn rotary_source_ui_label(mode: RotaryAxialBoundaryMode) -> &'static str {
    match mode {
        RotaryAxialBoundaryMode::StockBounds => "Stock Bounds",
        RotaryAxialBoundaryMode::ModelBounds => "Model Bounds",
        RotaryAxialBoundaryMode::SelectedGeometry => "Selected Geometry (-U..+U)",
        RotaryAxialBoundaryMode::ExplicitRange => "Explicit Range",
    }
}

fn rotary_containment_ui_label(mode: ToolContainmentMode) -> &'static str {
    match mode {
        ToolContainmentMode::ToolInsideBoundary => "Tool Inside",
        ToolContainmentMode::ToolCenterOnBoundary => "Tool Center",
        ToolContainmentMode::ToolOutsideBoundary => "Tool Outside",
    }
}

fn pocket_area_ui_label(mode: PocketBoundaryMode) -> &'static str {
    match mode {
        PocketBoundaryMode::SelectedPockets => "Inside Selected Pockets",
        PocketBoundaryMode::ClearOutsideSelectedToStock => "Clear Outside Selected Bosses to Stock",
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_machining_boundary_card(
    ui: &mut egui::Ui,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
    display_unit: DisplayUnit,
    eval_ctx: &EvalContext,
    active_tool: Option<&Tool>,
    boundary_preview: Option<&BoundaryPreviewOverlay>,
    mutated_label: &mut Option<&'static str>,
) {
    let op_kind = op.kind;
    let selections_empty = op.selections.is_empty();
    let Some(boundary) = op.machining_boundary_mut() else {
        return;
    };

    section_card(
        ui,
        ("geom_cutting_area_card", setup_idx, op_idx),
        "Cutting Area / Machining Boundary",
        true,
        |ui| {
            inspector_grid(ui, ("geom_cutting_area_grid", setup_idx, op_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("geom_cutting_area_form", setup_idx, op_idx), eval_ctx);
                f.set_tip(
                    "2D XY region constraining this operation (Stock Bounds, Model Bounds rectangle, projected Model Silhouette, or Selected 2D Contours)",
                )
                .combo(
                    "Boundary Source",
                    &mut boundary.boundary_mode,
                    &MachiningBoundaryMode::ALL,
                    boundary_source_ui_label,
                    "Change Machining Boundary Source",
                );

                if boundary.boundary_mode == MachiningBoundaryMode::ModelBoundingBox {
                    f.set_tip(
                        "Signed offset on the -X side of Model Bounds (+ expands outward toward -X, - insets inward toward +X)",
                    )
                    .len(
                        "-X Offset",
                        &mut boundary.model_bounds_offset_x_neg,
                        "Edit Model Bounds -X Offset",
                    );
                    f.set_tip(
                        "Signed offset on the +X side of Model Bounds (+ expands outward toward +X, - insets inward toward -X)",
                    )
                    .len(
                        "+X Offset",
                        &mut boundary.model_bounds_offset_x_pos,
                        "Edit Model Bounds +X Offset",
                    );
                    f.set_tip(
                        "Signed offset on the -Y side of Model Bounds (+ expands outward toward -Y, - insets inward toward +Y)",
                    )
                    .len(
                        "-Y Offset",
                        &mut boundary.model_bounds_offset_y_neg,
                        "Edit Model Bounds -Y Offset",
                    );
                    f.set_tip(
                        "Signed offset on the +Y side of Model Bounds (+ expands outward toward +Y, - insets inward toward -Y)",
                    )
                    .len(
                        "+Y Offset",
                        &mut boundary.model_bounds_offset_y_pos,
                        "Edit Model Bounds +Y Offset",
                    );
                }

                if boundary.boundary_mode == MachiningBoundaryMode::ModelSilhouette {
                    f.set_tip(
                        "Fill interior through-holes in the projected Model Silhouette so 3D passes machine through voids instead of leaving uncut stock pillars",
                    )
                    .check(
                        "Interior Holes",
                        &mut boundary.silhouette_fill_holes,
                        "Fill through-holes",
                        "Toggle Silhouette Fill Through-Holes",
                    );
                }

                f.set_tip(
                    "Controls whether tool edge stays inside, center rides on, or edge extends outside the nominal boundary",
                )
                .combo(
                    "Tool Containment",
                    &mut boundary.tool_containment,
                    &CONTAINMENT_ORDER,
                    ToolContainmentMode::label,
                    "Change Tool Containment Mode",
                );

                f.set_tip(
                    "Signed XY offset applied to the machining boundary (+ expands outward, - insets inward)",
                )
                .len(
                    "Boundary Offset",
                    &mut boundary.boundary_offset,
                    "Edit Boundary Offset",
                );
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });

            // Live resolved shift / XY span readout
            let tok = ThemeTokens::from_ui(ui);
            let tool_r = active_tool.map(|t| 0.5 * t.geometry.cutting_diameter_mm());
            let shift_str = tool_r.map(|r| {
                let c_shift = match boundary.tool_containment {
                    ToolContainmentMode::ToolInsideBoundary => -r,
                    ToolContainmentMode::ToolCenterOnBoundary => 0.0,
                    ToolContainmentMode::ToolOutsideBoundary => r,
                };
                let net = c_shift + boundary.boundary_offset.value_mm;
                let sign = if net > 1e-6 { "+" } else { "" };
                format!(
                    "Tool-Center Shift: {sign}{} (Ø{})",
                    display_unit.format_length(net),
                    display_unit.format_length(2.0 * r)
                )
            });
            let span_str = if let Some(BoundaryPreviewOverlay::Planar2D { nominal_region, .. }) =
                boundary_preview
                && let Some(aabb) = region_set_aabb(nominal_region)
            {
                let dx = aabb.max.x - aabb.min.x;
                let dy = aabb.max.y - aabb.min.y;
                Some(format!(
                    "XY: {} × {}",
                    display_unit.format_length(dx),
                    display_unit.format_length(dy)
                ))
            } else {
                None
            };
            if shift_str.is_some() || span_str.is_some() {
                ui.add_space(4.0);
                let summary = match (span_str, shift_str) {
                    (Some(a), Some(b)) => format!("{a}  ·  {b}"),
                    (Some(a), None) => a,
                    (None, Some(b)) => b,
                    (None, None) => String::new(),
                };
                ui.colored_label(tok.text_secondary, summary);
            }

            if boundary.boundary_mode == MachiningBoundaryMode::SelectedRegions && selections_empty
            {
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Warn,
                    "Selected 2D Contours is active with no geometry selected. Pick closed 2D contours, planar faces, or sketch regions below.",
                );
            } else if let Some(BoundaryPreviewOverlay::Planar2D { warnings, .. }) = boundary_preview
            {
                for w in warnings {
                    ui.add_space(4.0);
                    inline_banner(ui, BannerKind::Warn, w);
                }
            }

            if op_kind == OperationKind::Deburr3D {
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    "XY Machining Boundary constrains Auto-Detect Edges mode. Pick explicit 3D edge loops, open chains, or faces below to override.",
                );
            } else if op_kind == OperationKind::Undercut3D {
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    "Scans overhanging downward-facing surfaces within the Heights Z-band and XY Machining Boundary while trimming neck/shank collisions.",
                );
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_rotary_cutting_area_card(
    ui: &mut egui::Ui,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
    display_unit: DisplayUnit,
    eval_ctx: &EvalContext,
    cad_doc: Option<&CadDocument>,
    resolved_setup: Option<&ResolvedSetup>,
    active_tool: Option<&Tool>,
    surface_mesh: Option<&SurfaceMesh3D>,
    resolved_heights: Option<&ResolvedHeights>,
    boundary_preview: Option<&BoundaryPreviewOverlay>,
    extracted: Option<&ExtractedSelectionSummary>,
    mutated_label: &mut Option<&'static str>,
) {
    let selections_empty = op.selections.is_empty();
    let mut mode_after = RotaryAxialBoundaryMode::ModelBounds;
    let mut changed_any = false;

    section_card(
        ui,
        ("geom_rotary_cutting_area_card", setup_idx, op_idx),
        "4th-Axis Rotary Cutting Area (-U / +U)",
        true,
        |ui| {
            if let Some(rb) = op.rotary_axial_boundary_mut() {
                inspector_grid(ui, ("geom_rotary_area_grid", setup_idx, op_idx), |ui| {
                    let mut f = InspectorForm::new(
                        ui,
                        ("geom_rotary_area_form", setup_idx, op_idx),
                        eval_ctx,
                    );
                    f.set_tip(
                        "Source determining the nominal -U..+U axial span along the rotary centerline",
                    )
                    .combo(
                        "Axial Source",
                        &mut rb.axial_boundary_mode,
                        &RotaryAxialBoundaryMode::ALL,
                        rotary_source_ui_label,
                        "Change Rotary Axial Boundary Source",
                    );

                    f.set_tip(
                        "Tool Inside keeps full cutter diameter inside -U/+U; Tool Center rides on -U/+U; Tool Outside extends by tool radius for shoulder relief (chuck-safe)",
                    )
                    .combo(
                        "Axial Containment",
                        &mut rb.axial_containment,
                        &CONTAINMENT_ORDER,
                        rotary_containment_ui_label,
                        "Change Rotary Axial Containment",
                    );

                    if rb.axial_boundary_mode == RotaryAxialBoundaryMode::ExplicitRange {
                        f.set_tip("Explicit starting coordinate along the rotary axis (-U end)")
                            .len(
                                "Start U (-U)",
                                &mut rb.explicit_u_start,
                                "Edit Rotary Explicit Start U",
                            );
                        f.set_tip("Explicit ending coordinate along the rotary axis (+U end)")
                            .len(
                                "End U (+U)",
                                &mut rb.explicit_u_end,
                                "Edit Rotary Explicit End U",
                            );
                    }

                    f.set_tip(
                        "Signed axial margin at the -U end: positive (> 0) trims inward, negative (< 0) extends outward for shoulder relief while strictly respecting the rotary chuck keep-out guard",
                    )
                    .len(
                        "Start Margin (-U)",
                        &mut rb.axial_margin_start,
                        "Edit Rotary Start Margin (-U)",
                    );

                    f.set_tip(
                        "Signed axial margin at the +U end: positive (> 0) trims inward, negative (< 0) extends outward for shoulder relief while strictly respecting the rotary chuck keep-out guard",
                    )
                    .len(
                        "End Margin (+U)",
                        &mut rb.axial_margin_end,
                        "Edit Rotary End Margin (+U)",
                    );

                    if f.set_tip(
                        "Starting angular boundary around the 4th rotary axis (0° to 360° = full circumference)",
                    )
                    .angle_deg(
                        "Start Angle (°)",
                        &mut rb.start_angle_deg,
                        -360.0,
                        360.0,
                        2.0,
                        "Edit Rotary Start Angle",
                    ) && rb.end_angle_deg <= rb.start_angle_deg + 1.0
                    {
                        rb.end_angle_deg = rb.start_angle_deg + 1.0;
                    }

                    let min_end = rb.start_angle_deg + 1.0;
                    f.set_tip(
                        "Ending angular boundary around the 4th rotary axis (0° to 360° = full circumference)",
                    )
                    .angle_deg(
                        "End Angle (°)",
                        &mut rb.end_angle_deg,
                        min_end,
                        720.0,
                        2.0,
                        "Edit Rotary End Angle",
                    );

                    if f.set_tip("Quick angular sector presets around the 4th rotary axis")
                        .row("Angular Presets", |ui| {
                            let mut picked = false;
                            for (lbl, s_deg, e_deg) in [
                                ("Full 360°", 0.0_f64, 360.0_f64),
                                ("0–180°", 0.0_f64, 180.0_f64),
                                ("±90°", -90.0_f64, 90.0_f64),
                            ] {
                                let active = (rb.start_angle_deg - s_deg).abs() < 0.05
                                    && (rb.end_angle_deg - e_deg).abs() < 0.05;
                                if ui
                                    .selectable_label(active, lbl)
                                    .on_hover_text(format!(
                                        "Set angular window to {s_deg:.0}°..{e_deg:.0}°"
                                    ))
                                    .clicked()
                                {
                                    rb.start_angle_deg = s_deg;
                                    rb.end_angle_deg = e_deg;
                                    picked = true;
                                }
                            }
                            picked
                        })
                    {
                        f.mark_changed("Apply Rotary Angular Preset");
                    }

                    if let Some(lbl) = f.take_undo_label() {
                        *mutated_label = Some(lbl);
                        changed_any = true;
                    }
                });
                mode_after = rb.axial_boundary_mode;
            }

            // Live resolved rotary window readout (reuse cached overlay unless mutated this frame)
            let resolved_window: Option<Result<ResolvedRotaryWindow, String>> = if !changed_any
                && let Some(BoundaryPreviewOverlay::RotarySector { window, .. }) = boundary_preview
            {
                Some(Ok(window.clone()))
            } else if let Some(rs) = resolved_setup {
                resolve_rotary_window_for_preview(
                    op,
                    rs,
                    cad_doc,
                    surface_mesh,
                    extracted,
                    active_tool,
                    resolved_heights,
                    eval_ctx,
                )
            } else {
                None
            };

            ui.add_space(5.0);
            let tok = ThemeTokens::from_ui(ui);
            match resolved_window {
                Some(Ok(win)) => {
                    let u_span_str = format!(
                        "Effective U: [{:.2}, {:.2}] {} · Chuck Guard: {:.2} {}",
                        display_unit.from_mm(win.u_start),
                        display_unit.from_mm(win.u_end),
                        display_unit.suffix(),
                        display_unit.from_mm(win.chuck_guard_u),
                        display_unit.suffix(),
                    );
                    ui.colored_label(tok.text_primary, u_span_str);
                    ui.colored_label(
                        tok.text_secondary,
                        format!(
                            "Sector: {:.0}°..{:.0}° · R: {:.2}..{:.2} {}",
                            win.start_angle_deg,
                            win.end_angle_deg,
                            display_unit.from_mm(win.r_floor),
                            display_unit.from_mm(win.r_ceiling),
                            display_unit.suffix(),
                        ),
                    );
                    if win.clamped_by_chuck {
                        ui.add_space(4.0);
                        inline_banner(
                            ui,
                            BannerKind::Warn,
                            format!(
                                "Clamped by Rotary Chuck Keep-Out Guard at {} (tool radius + 0.5 mm safety clearance).",
                                display_unit.format_length(win.chuck_guard_u)
                            ),
                        );
                    }
                }
                Some(Err(err)) => {
                    inline_banner(ui, BannerKind::Error, err);
                }
                None => {
                    if resolved_setup.and_then(|rs| rs.rotary).is_none() {
                        inline_banner(
                            ui,
                            BannerKind::Warn,
                            "4th-Axis Rotary is not enabled on the active Setup. Enable it in Setup → Rotary.",
                        );
                    }
                }
            }

            if mode_after == RotaryAxialBoundaryMode::SelectedGeometry && selections_empty {
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Warn,
                    "Selected Geometry (-U..+U) is active with no selections. Pick 3D faces, loops, edges, or sketches below (currently falling back to Model Bounds).",
                );
            }
        },
    );
}

pub(super) fn show_pocket_cutting_area_card(
    ui: &mut egui::Ui,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
    mutated_label: &mut Option<&'static str>,
) {
    let selections_empty = op.selections.is_empty();
    let StrategyParams::Pocket2D(p) = op.strategy_mut() else {
        return;
    };

    section_card(
        ui,
        ("geom_pocket_area_card", setup_idx, op_idx),
        "Cutting Area / Machining Boundary",
        true,
        |ui| {
            inspector_grid(ui, ("geom_pocket_area_grid", setup_idx, op_idx), |ui| {
                let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
                let mut f =
                    InspectorForm::new(ui, ("geom_pocket_area_form", setup_idx, op_idx), &eval_ctx);
                f.set_tip(
                    "Clear inside selected pockets, or treat selected contours/faces as raised bosses and clear outside them to Setup Stock XY bounds",
                )
                .combo(
                    "Pocket Area Mode",
                    &mut p.boundary_mode,
                    &PocketBoundaryMode::ALL,
                    pocket_area_ui_label,
                    "Change Pocket Area Mode",
                );

                if p.boundary_mode == PocketBoundaryMode::SelectedPockets {
                    f.set_tip(
                        "Treat the outer boundary of selected 2D sketches or closed loops as open air so the cutter enters smoothly from outside",
                    )
                    .check(
                        "Open Outer Boundary",
                        &mut p.treat_outer_boundary_as_open,
                        "Treat Outer Loop as Open Air",
                        "Toggle Open Outer Boundary",
                    );
                }
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });

            if p.boundary_mode == PocketBoundaryMode::ClearOutsideSelectedToStock {
                ui.add_space(4.0);
                if selections_empty {
                    inline_banner(
                        ui,
                        BannerKind::Warn,
                        "Select one or more planar faces or closed 2D contours below to leave standing as raised bosses while clearing surrounding stock.",
                    );
                } else {
                    inline_banner(
                        ui,
                        BannerKind::Info,
                        "Clearing stock outside selected bosses out to Setup Stock XY bounds (shown in 3D viewport) with open-air entry.",
                    );
                }
            }
        },
    );
}

pub(super) fn show_contour_cutting_area_card(
    ui: &mut egui::Ui,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
    eval_ctx: &EvalContext,
    mutated_label: &mut Option<&'static str>,
) {
    let has_all_silhouettes = op.selections.iter().any(|s| {
        matches!(
            s,
            GeometrySelectionItem::PartOuterSilhouettes { part_keys } if part_keys.is_empty()
        )
    });
    let mut toggle_silhouettes = false;

    section_card(
        ui,
        ("geom_contour_area_card", setup_idx, op_idx),
        "Cutting Area / Machining Boundary",
        true,
        |ui| {
            if let StrategyParams::Contour2D(p) = op.strategy_mut() {
                inspector_grid(ui, ("geom_contour_area_grid", setup_idx, op_idx), |ui| {
                    let mut f = InspectorForm::new(
                        ui,
                        ("geom_contour_area_form", setup_idx, op_idx),
                        eval_ctx,
                    );
                    f.set_tip(
                        "Trim generated 2D contour passes to remain inside Setup Stock XY bounds",
                    )
                    .check(
                        "Stock Clip",
                        &mut p.clip_to_stock_bounds,
                        "Clip to Stock Bounds",
                        "Toggle Contour Stock Clipping",
                    );
                    f.set_tip("Extend open 2D profile start and end tangentially past stock edges")
                        .len(
                            "Open Chain Extension",
                            &mut p.open_chain_extension,
                            "Edit Open Chain Extension",
                        );
                    if let Some(lbl) = f.take_undo_label() {
                        *mutated_label = Some(lbl);
                    }
                });
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if has_all_silhouettes {
                    badge_pill(ui, "Part Outer Silhouettes Active", BadgeTone::Clean);
                    if ui
                        .small_button("Remove Silhouettes")
                        .on_hover_text(
                            "Remove automatic Part Outer Silhouettes selection from this contour operation",
                        )
                        .clicked()
                    {
                        toggle_silhouettes = true;
                    }
                } else if ui
                    .small_button("+ All Part Outer Silhouettes")
                    .on_hover_text(
                        "Target the outer 2D XY perimeter contour of every included nested or patterned 3D part in this Setup",
                    )
                    .clicked()
                {
                    toggle_silhouettes = true;
                }
            });
        },
    );

    if toggle_silhouettes {
        if has_all_silhouettes {
            op.selections.retain(|s| {
                !matches!(
                    s,
                    GeometrySelectionItem::PartOuterSilhouettes { part_keys } if part_keys.is_empty()
                )
            });
            *mutated_label = Some("Remove Part Outer Silhouettes");
        } else {
            op.selections
                .push(GeometrySelectionItem::PartOuterSilhouettes {
                    part_keys: Vec::new(),
                });
            *mutated_label = Some("Add Part Outer Silhouettes");
        }
    }
}

fn region_set_aabb(region: &chip_cam::RegionSet2D) -> Option<chip_math::Aabb2> {
    region.exact_aabb()
}
