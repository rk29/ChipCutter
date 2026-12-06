use chip_cam::{
    FixtureBody, FixtureKind, FixtureZRef, ResolvedFixtureSolid, ResolvedSetup, RotaryAxisKind,
    RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, Setup, ViseClampAxis,
    ViseFixedSide,
};
use chip_math::{DVec2, DVec3, DisplayUnit, EvalContext, ParamLength};
use chip_project::ModelEntry;

use crate::{
    panels::{FixturePlaceKind, ViewportPickMode, setup_inspector::FixtureSafetySummary},
    theme::ThemeTokens,
    widgets::{
        BannerKind, COMBO_COL_WIDTH, CrudRowAction, INPUT_COL_WIDTH, InspectorForm,
        drag_angle_deg_with_step90, inline_banner, inspector_grid, section_card,
        selectable_crud_row, static_card, viewport_pick_toggle,
    },
};

use super::{
    fixture_plate_editor::{show_add_fixture_plate_menu, show_fixture_plate_inspector_cards},
    fixtures_catalog_editors::{
        show_add_catalog_fixture_buttons, show_add_vise_menu, show_block123_editor_rows,
        show_catalog_fixture_readout_card, show_parallels_editor_rows, show_vblock_editor_rows,
        show_vise_capacity_banner, show_vise_preset_rows,
    },
};

pub(super) struct FixturesTabCtx<'a> {
    pub(super) setup: &'a mut Setup,
    pub(super) setup_idx: usize,
    pub(super) fixture_models: &'a [ModelEntry],
    pub(super) eval_ctx: &'a EvalContext,
    pub(super) display_unit: DisplayUnit,
    pub(super) resolved: Option<Result<&'a ResolvedSetup, &'a str>>,
    pub(super) resolved_fixtures: &'a [ResolvedFixtureSolid],
    pub(super) fixture_safety: FixtureSafetySummary,
    pub(super) selected_fixture_idx: &'a mut Option<usize>,
    pub(super) show_fixtures: &'a mut bool,
    pub(super) pick_mode: &'a mut ViewportPickMode,
    pub(super) import_fixture_requested: &'a mut bool,
    pub(super) open_flip_jig_wizard: &'a mut bool,
    pub(super) open_fixture_plate_wizard: &'a mut bool,
    pub(super) open_soft_jaw_wizard: &'a mut bool,
    pub(super) mutated_label: &'a mut Option<&'static str>,
}

pub(super) fn offset_duplicated_fixture(copy: &mut FixtureBody) {
    if let FixtureKind::ToeClamp { anchor_xy, .. } = &mut copy.kind {
        anchor_xy[1] = ParamLength::from_mm(anchor_xy[1].value_mm + 20.0);
    } else if let FixtureKind::BoxKeepOut { center_wcs, .. } = &mut copy.kind {
        center_wcs[1] = ParamLength::from_mm(center_wcs[1].value_mm + 20.0);
    } else if let FixtureKind::CylinderKeepOut { center_xy_wcs, .. } = &mut copy.kind {
        center_xy_wcs[1] = ParamLength::from_mm(center_xy_wcs[1].value_mm + 20.0);
    } else if let FixtureKind::SetupBlock123(spec) = &mut copy.kind {
        let [dx, dy, _] = spec.block_dimensions_mm();
        let (s, c) = spec.yaw_deg.to_radians().sin_cos();
        let span_x = dx * c.abs() + dy * s.abs();
        spec.anchor_xy[0] = ParamLength::from_mm(spec.anchor_xy[0].value_mm + span_x + 10.0);
    }
}

pub(super) fn next_fixture_id(setup: &Setup, prefix: &str) -> String {
    let mut n = setup.fixtures.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !setup.fixtures.iter().any(|f| f.id == cand) {
            return cand;
        }
        n += 1;
    }
}

pub(super) fn show_fixtures_tab(ui: &mut egui::Ui, ctx: FixturesTabCtx<'_>) {
    let FixturesTabCtx {
        setup,
        setup_idx,
        fixture_models,
        eval_ctx,
        display_unit,
        resolved,
        resolved_fixtures,
        fixture_safety,
        selected_fixture_idx,
        show_fixtures,
        pick_mode,
        import_fixture_requested,
        open_flip_jig_wizard,
        open_fixture_plate_wizard,
        open_soft_jaw_wizard,
        mutated_label,
    } = ctx;

    // Clamp selection index safely if fixtures were deleted or undone
    if let Some(sel) = *selected_fixture_idx
        && sel >= setup.fixtures.len()
    {
        *selected_fixture_idx = setup.fixtures.len().checked_sub(1);
    }
    if selected_fixture_idx.is_none() && !setup.fixtures.is_empty() {
        *selected_fixture_idx = Some(0);
    }

    let stock_aabb = resolved.and_then(Result::ok).map(|rs| rs.stock.aabb_wcs());

    // 1. Workholding Visibility, Rapid Safety, & Quick-Add Action Bar
    section_card(
        ui,
        ("setup_fixtures_controls", setup_idx),
        "Workholding & Rapid Safety",
        true,
        |ui| {
            inspector_grid(ui, ("setup_fixtures_hdr_grid", setup_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("setup_fixtures_hdr_form", setup_idx), eval_ctx);
                f.set_tip(
                    "Show translucent 3D vises, clamps, spoilboards, and keep-outs in viewport",
                )
                .row("3D Fixtures", |ui| {
                    ui.checkbox(show_fixtures, "Show in viewport").on_hover_text(
                        "Toggle translucent 3D workholding hardware shading and silhouette edges in the viewport",
                    );
                });
                f.set_tip(
                    "Automatically route G0 rapid links safely over enabled fixtures + clearance margin",
                )
                .check(
                    "Rapid Safety",
                    &mut setup.auto_avoid_fixtures_on_rapids,
                    "Auto-avoid on rapids",
                    "Toggle Fixture Rapid Avoidance",
                );
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });

            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                show_add_vise_menu(
                    ui,
                    setup,
                    selected_fixture_idx,
                    show_fixtures,
                    mutated_label,
                );
                show_add_catalog_fixture_buttons(
                    ui,
                    setup,
                    selected_fixture_idx,
                    show_fixtures,
                    mutated_label,
                );

                if ui
                    .small_button("+ Toe Clamp")
                    .on_hover_text(
                        "Add a parametric toe / strap clamp with heel riser and T-slot stud tower on the stock edge",
                    )
                    .clicked()
                {
                    let id = next_fixture_id(setup, "clamp");
                    let n = setup
                        .fixtures
                        .iter()
                        .filter(|f| matches!(f.kind, FixtureKind::ToeClamp { .. }))
                        .count()
                        + 1;
                    let (anchor, yaw) = match stock_aabb {
                        Some(b) if b.is_valid() => {
                            let c = b.center();
                            match (n - 1) % 4 {
                                0 => (DVec2::new(b.max.x, c.y), 0.0),
                                1 => (DVec2::new(b.min.x, c.y), 180.0),
                                2 => (DVec2::new(c.x, b.max.y), 90.0),
                                _ => (DVec2::new(c.x, b.min.y), 270.0),
                            }
                        }
                        _ => (DVec2::new(40.0, 0.0), 0.0),
                    };
                    setup.fixtures.push(FixtureBody::default_toe_clamp(
                        id,
                        format!("Toe Clamp {n}"),
                        anchor,
                        yaw,
                    ));
                    *selected_fixture_idx = Some(setup.fixtures.len() - 1);
                    *show_fixtures = true;
                    *mutated_label = Some("Add Toe Clamp Fixture");
                }

                if ui
                    .small_button("+ Spoilboard")
                    .on_hover_text(
                        "Add a sacrificial MDF or aluminum tooling-plate spoilboard beneath the stock bottom",
                    )
                    .clicked()
                {
                    let id = next_fixture_id(setup, "spoilboard");
                    setup
                        .fixtures
                        .push(FixtureBody::default_spoilboard(id, "MDF Spoilboard"));
                    *selected_fixture_idx = Some(setup.fixtures.len() - 1);
                    *show_fixtures = true;
                    *mutated_label = Some("Add Spoilboard Fixture");
                }

                show_add_fixture_plate_menu(
                    ui,
                    setup,
                    selected_fixture_idx,
                    show_fixtures,
                    mutated_label,
                );

                ui.menu_button("+ Rotary Module", |ui| {
                    for preset in RotaryFixturePreset::ALL {
                        if ui
                            .button(preset.label())
                            .on_hover_text(format!(
                                "Add a built-in {} 4th-axis rotary workholding assembly to this Setup",
                                preset.short_name()
                            ))
                            .clicked()
                        {
                            let id = next_fixture_id(setup, "rotary");
                            let count = setup
                                .fixtures
                                .iter()
                                .filter(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
                                .count()
                                + 1;
                            let name = if count == 1 {
                                preset.short_name().to_string()
                            } else {
                                format!("{} {count}", preset.short_name())
                            };
                            let mut body = FixtureBody::default_rotary_module(id, name, preset);
                            if setup.rotary.is_enabled()
                                && let FixtureKind::RotaryModule(rot) = &mut body.kind
                            {
                                rot.axis = setup.rotary.axis;
                                rot.chuck_end_positive = setup.rotary.chuck_end_positive;
                                rot.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
                            }
                            setup.fixtures.push(body);
                            let new_idx = setup.fixtures.len() - 1;
                            setup.sync_rotary_from_fixture(new_idx);
                            *selected_fixture_idx = Some(new_idx);
                            *show_fixtures = true;
                            *mutated_label = Some("Add 4th-Axis Rotary Fixture");
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text(
                    "Add a built-in 4th-axis rotary module fixture (Carvera Air, Makera Z1, or Custom) with 3-jaw or 4-jaw chuck and optional tailstock",
                );

                if ui
                    .small_button("+ Keep-Out")
                    .on_hover_text("Add a rectangular 3D box keep-out obstacle zone in Setup WCS")
                    .clicked()
                {
                    let id = next_fixture_id(setup, "keepout");
                    let n = setup
                        .fixtures
                        .iter()
                        .filter(|f| {
                            matches!(
                                f.kind,
                                FixtureKind::BoxKeepOut { .. }
                                    | FixtureKind::CylinderKeepOut { .. }
                            )
                        })
                        .count()
                        + 1;
                    let center = match stock_aabb {
                        Some(b) if b.is_valid() => {
                            DVec3::new(b.max.x + 20.0, b.center().y, b.center().z)
                        }
                        _ => DVec3::new(50.0, 0.0, 0.0),
                    };
                    setup.fixtures.push(FixtureBody::default_box_keepout(
                        id,
                        format!("Keep-Out Box {n}"),
                        center,
                    ));
                    *selected_fixture_idx = Some(setup.fixtures.len() - 1);
                    *show_fixtures = true;
                    *mutated_label = Some("Add Box Keep-Out");
                }

                if ui
                    .small_button("+ Cylinder")
                    .on_hover_text(
                        "Add a vertical cylindrical keep-out pillar (dowel pin, bolt head, or cam clamp)",
                    )
                    .clicked()
                {
                    let id = next_fixture_id(setup, "pin");
                    let n = setup
                        .fixtures
                        .iter()
                        .filter(|f| matches!(f.kind, FixtureKind::CylinderKeepOut { .. }))
                        .count()
                        + 1;
                    let (xy, zb, zt) = match stock_aabb {
                        Some(b) if b.is_valid() => (
                            DVec2::new(b.min.x - 12.0, b.max.y + 12.0),
                            b.min.z,
                            b.max.z + 10.0,
                        ),
                        _ => (DVec2::new(-30.0, 30.0), -15.0, 10.0),
                    };
                    setup.fixtures.push(FixtureBody::default_cylinder_keepout(
                        id,
                        format!("Keep-Out Pin {n}"),
                        xy,
                        zb,
                        zt,
                    ));
                    *selected_fixture_idx = Some(setup.fixtures.len() - 1);
                    *show_fixtures = true;
                    *mutated_label = Some("Add Cylinder Keep-Out");
                }

                if ui
                    .small_button("+ Import Fixture…")
                    .on_hover_text(
                        "Import an external 3D STEP, STL, OBJ, or 3MF vise/clamp model as a non-machined fixture solid",
                    )
                    .clicked()
                {
                    *import_fixture_requested = true;
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let clamp_target = ViewportPickMode::PlaceFixtureClamp {
                    setup_idx,
                    kind: FixturePlaceKind::ToeClamp,
                };
                if viewport_pick_toggle(
                    ui,
                    pick_mode,
                    clamp_target,
                    "Place Clamp in Viewport…",
                    "Placing Clamp…",
                    "Click directly on a stock edge, corner, or spoilboard in the 3D viewport to drop & auto-orient a Toe Clamp",
                ) {
                    *show_fixtures = true;
                }
                let cyl_target = ViewportPickMode::PlaceFixtureClamp {
                    setup_idx,
                    kind: FixturePlaceKind::CylinderKeepOut,
                };
                if viewport_pick_toggle(
                    ui,
                    pick_mode,
                    cyl_target,
                    "Place Pin in Viewport…",
                    "Placing Pin…",
                    "Click directly in the 3D viewport to drop a vertical Cylinder Keep-Out pin or bolt head",
                ) {
                    *show_fixtures = true;
                }
                if ui
                    .small_button("Flip-Jig Wizard…")
                    .on_hover_text(
                        "Launch the Two-Sided Flip-Jig Dowel-Pin Wizard to generate symmetric registration pins, Op-1 pin holes, and a paired 180° Op-2 Setup",
                    )
                    .clicked()
                {
                    *open_flip_jig_wizard = true;
                }
                if ui
                    .small_button("Fixture-Plate Wizard…")
                    .on_hover_text(
                        "Launch the Vise-to-Fixture-Plate Dowel Flip Wizard for SMW/custom modular tooling plates with grid-snapped pins, clamps, and probed-pin WCS",
                    )
                    .clicked()
                {
                    *open_fixture_plate_wizard = true;
                }
                if ui
                    .small_button("Auto Soft-Jaw Wizard…")
                    .on_hover_text(
                        "Launch the Auto Soft-Jaw Generator Wizard to create contoured CNC soft-jaw machining ops and/or 3D-printable .stl jaws",
                    )
                    .clicked()
                {
                    *open_soft_jaw_wizard = true;
                }
            });
        },
    );

    ui.add_space(5.0);

    if setup.fixtures.is_empty() {
        inline_banner(
            ui,
            BannerKind::Info,
            "No workholding fixtures configured on this Setup yet. Use + Vise, + Toe Clamp, + Spoilboard, + Keep-Out, or Place Clamp in Viewport… above.",
        );
        return;
    }

    let enabled_count = setup.fixtures.iter().filter(|f| f.enabled).count();
    if fixture_safety.colliding_fixture_count > 0 {
        inline_banner(
            ui,
            BannerKind::Error,
            format!(
                "Fixture collision detected on {} fixture body(s) — colliding hardware highlighted crimson in viewport. Inspect Diagnostics & Log to jump to the collision.",
                fixture_safety.colliding_fixture_count
            ),
        );
        ui.add_space(5.0);
    } else if setup.auto_avoid_fixtures_on_rapids && fixture_safety.rapid_lifts_inserted > 0 {
        let sign = if fixture_safety.max_lifted_z_wcs >= 0.0 {
            "+"
        } else {
            ""
        };
        inline_banner(
            ui,
            BannerKind::Info,
            format!(
                "Auto-Avoid Rapids enabled — {} rapid jump(s) lifted cleanly over fixtures (max Z = {}{})",
                fixture_safety.rapid_lifts_inserted,
                sign,
                display_unit.format_length(fixture_safety.max_lifted_z_wcs),
            ),
        );
        ui.add_space(5.0);
    } else if setup.auto_avoid_fixtures_on_rapids && enabled_count > 0 {
        inline_banner(
            ui,
            BannerKind::Info,
            "Auto-Avoid Rapids enabled — rapid links clear enabled fixtures automatically on toolpath regeneration (Ctrl+G).",
        );
        ui.add_space(5.0);
    } else if !setup.auto_avoid_fixtures_on_rapids && enabled_count > 0 {
        inline_banner(
            ui,
            BannerKind::Warn,
            "Auto-Avoid Rapids disabled — G0 rapid links will NOT lift automatically over fixtures; run Simulation to check for collisions.",
        );
        ui.add_space(5.0);
    }

    // 2. Compact Fixture Bodies List
    let last_scrolled_id = ui.make_persistent_id(("setup_fixture_last_scrolled", setup_idx));
    let last_scrolled: Option<Option<usize>> = ui
        .ctx()
        .data_mut(|d| d.get_temp::<Option<usize>>(last_scrolled_id));
    let should_scroll_selected = last_scrolled != Some(*selected_fixture_idx);
    if should_scroll_selected {
        ui.ctx()
            .data_mut(|d| d.insert_temp::<Option<usize>>(last_scrolled_id, *selected_fixture_idx));
    }
    let mut dup_idx: Option<usize> = None;
    let mut del_idx: Option<usize> = None;
    section_card(
        ui,
        ("setup_fixtures_list", setup_idx),
        "Fixture Bodies",
        true,
        |ui| {
            for (f_idx, fix) in setup.fixtures.iter_mut().enumerate() {
                let is_sel = *selected_fixture_idx == Some(f_idx);
                let row_lbl = format!("{} [{}]", fix.name, fix.kind.short_badge());
                let row_out = ui.scope(|ui| {
                    match selectable_crud_row(ui, is_sel, &row_lbl, Some(&mut fix.enabled), true) {
                        CrudRowAction::ToggledEnabled => {
                            *mutated_label = Some("Toggle Fixture Enabled");
                        }
                        CrudRowAction::Select => {
                            *selected_fixture_idx = Some(f_idx);
                            ui.ctx().data_mut(|d| {
                                d.insert_temp::<Option<usize>>(last_scrolled_id, Some(f_idx));
                            });
                        }
                        CrudRowAction::Duplicate => dup_idx = Some(f_idx),
                        CrudRowAction::Delete => del_idx = Some(f_idx),
                        CrudRowAction::None => {}
                    }
                });
                if should_scroll_selected && *selected_fixture_idx == Some(f_idx) {
                    row_out.response.scroll_to_me(Some(egui::Align::Center));
                }
            }
        },
    );

    if let Some(idx) = del_idx
        && idx < setup.fixtures.len()
    {
        setup.fixtures.remove(idx);
        *selected_fixture_idx = if setup.fixtures.is_empty() {
            None
        } else {
            Some(idx.min(setup.fixtures.len() - 1))
        };
        *mutated_label = Some("Delete Workholding Fixture");
        return;
    }
    if let Some(idx) = dup_idx
        && let Some(orig) = setup.fixtures.get(idx).cloned()
    {
        let mut copy = orig;
        copy.id = next_fixture_id(setup, "fixture");
        copy.name = format!("{} Copy", copy.name);
        offset_duplicated_fixture(&mut copy);
        setup.fixtures.push(copy);
        *selected_fixture_idx = Some(setup.fixtures.len() - 1);
        *mutated_label = Some("Duplicate Workholding Fixture");
    }

    let Some(sel_idx) = *selected_fixture_idx else {
        return;
    };
    let rotary_enabled = setup.rotary.is_enabled();
    let resolved_ok = resolved.and_then(Result::ok);
    let mut sync_rotary_after_edit = false;
    let Some(fix) = setup.fixtures.get_mut(sel_idx) else {
        return;
    };

    ui.add_space(5.0);

    // 3. Selected Fixture General Properties
    section_card(
        ui,
        ("setup_fixture_general", setup_idx, sel_idx),
        "Selected Fixture Settings",
        true,
        |ui| {
            inspector_grid(ui, ("setup_fix_gen_grid", setup_idx, sel_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("setup_fix_gen_form", setup_idx, sel_idx), eval_ctx);
                f.set_tip("Human-readable workholding fixture name")
                    .row("Name", |ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut fix.name)
                                .desired_width(COMBO_COL_WIDTH),
                        );
                        if resp.lost_focus() {
                            *mutated_label = Some("Rename Workholding Fixture");
                        }
                    });
                f.set_tip("Workholding fixture primitive or imported solid category")
                    .mono_row("Type", fix.kind.label());
                f.set_tip(
                    "Safety halo (mm/in) added around fixture for rapid avoidance & crash checks",
                )
                .len(
                    "Clearance Margin",
                    &mut fix.clearance_margin,
                    "Edit Fixture Clearance Margin",
                );
                f.set_tip(
                    "Permitted sacrificial cut depth (e.g. 0.5 mm on an MDF spoilboard; 0.0 for vises/clamps)",
                )
                .len(
                    "Allowed Overcut",
                    &mut fix.allowed_overcut,
                    "Edit Fixture Allowed Overcut",
                );
                f.set_tip(
                    "Optional RGBA viewport color override (uses fixture type default when unset)",
                )
                .row("Color", |ui| {
                    let mut rgba = fix.effective_color_rgba();
                    if ui
                        .color_edit_button_rgba_unmultiplied(&mut rgba)
                        .on_hover_text(
                            "Customize translucent 3D viewport RGBA color for this fixture",
                        )
                        .changed()
                    {
                        fix.color_rgba = Some(rgba);
                        *mutated_label = Some("Edit Fixture Color");
                    }
                    if fix.color_rgba.is_some() {
                        if ui
                            .small_button("Reset")
                            .on_hover_text("Reset fixture color back to its default type color")
                            .clicked()
                        {
                            fix.color_rgba = None;
                            *mutated_label = Some("Reset Fixture Color");
                        }
                    } else {
                        ui.weak("Default");
                    }
                });
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });
        },
    );

    ui.add_space(5.0);

    // 4. Kind-Specific Parametric Geometry Card (strict 2-column inspector_grid)
    if matches!(fix.kind, FixtureKind::FixturePlate { .. }) {
        show_fixture_plate_inspector_cards(ui, setup_idx, sel_idx, fix, eval_ctx, mutated_label);
    } else {
        let kind_title = fix.kind.label();
        section_card(
            ui,
            ("setup_fixture_geom", setup_idx, sel_idx),
            kind_title,
            true,
            |ui| {
                show_vise_capacity_banner(ui, &fix.kind, resolved_ok, display_unit);
                if let FixtureKind::RotaryModule(rot) = &fix.kind {
                    if rotary_enabled {
                        let tok = ThemeTokens::from_ui(ui);
                        ui.colored_label(
                            tok.text_muted,
                            "Synced with Setup 4th Axis (axis, chuck side, centerline, chuck diameter & length).",
                        );
                        ui.add_space(3.0);
                    }
                    if let Some(rs) = resolved_ok {
                        let placement = rot.resolve_placement(&rs.stock);
                        if !placement.stock_radial_clearance_ok {
                            inline_banner(
                                ui,
                                BannerKind::Warn,
                                format!(
                                    "Stock radius {} exceeds chuck jaw capacity {} -- try Reverse jaws or a larger chuck.",
                                    display_unit.format_length(placement.required_grip_radius_mm),
                                    display_unit.format_length(placement.max_jaw_grip_radius_mm),
                                ),
                            );
                            ui.add_space(4.0);
                        }
                    }
                }
                inspector_grid(ui, ("setup_fix_geom_grid", setup_idx, sel_idx), |ui| {
                    let mut f = InspectorForm::new(
                        ui,
                        ("setup_fix_geom_form", setup_idx, sel_idx),
                        eval_ctx,
                    );
                    let mut apply_vise_preset_change = None;
                    match &mut fix.kind {
                        FixtureKind::ViseJaws {
                            clamp_axis,
                            jaw_width,
                            jaw_thickness,
                            jaw_height,
                            grip_depth,
                            step_shelf_depth,
                            step_shelf_height,
                            include_parallels,
                            parallel_thickness,
                            center_offset_along_jaw,
                            fixed_jaw_side,
                            preset,
                            jaw_mode,
                            include_vise_body,
                            body_length,
                            body_height,
                            max_jaw_opening,
                        } => {
                            apply_vise_preset_change = show_vise_preset_rows(
                                &mut f,
                                preset,
                                jaw_mode,
                                include_vise_body,
                                body_length,
                                body_height,
                                max_jaw_opening,
                            );
                            f.set_tip("WCS axis along which the vise jaws close on the stock")
                                .combo(
                                    "Clamp Axis",
                                    clamp_axis,
                                    &ViseClampAxis::ALL,
                                    ViseClampAxis::label,
                                    "Change Vise Clamp Axis",
                                );
                            let axis = *clamp_axis;
                            f.set_tip("Which side of the vise holds the stationary fixed jaw")
                                .combo(
                                    "Fixed Jaw",
                                    fixed_jaw_side,
                                    &ViseFixedSide::ALL,
                                    |s| s.label(axis),
                                    "Change Vise Fixed Jaw Side",
                                );
                            f.set_tip(
                                "Width of vise jaw plates (expressions like stock_x + 20 mm supported)",
                            )
                            .len("Jaw Width", jaw_width, "Edit Vise Jaw Width");
                            f.set_tip("Front-to-back thickness of each jaw plate").len(
                                "Jaw Thickness",
                                jaw_thickness,
                                "Edit Vise Jaw Thickness",
                            );
                            f.set_tip("Total vertical height of vise jaw plates").len(
                                "Jaw Height",
                                jaw_height,
                                "Edit Vise Jaw Height",
                            );
                            f.set_tip("Height of stock bottom held upward inside the jaws")
                                .len("Grip Depth", grip_depth, "Edit Vise Grip Depth");
                            f.set_tip(
                                "Optional inward stepped soft-jaw shelf depth beneath stock (0 = flat jaw)",
                            )
                            .len(
                                "Step Shelf Depth",
                                step_shelf_depth,
                                "Edit Vise Step Shelf Depth",
                            );
                            f.set_tip(
                                "Vertical thickness of stepped soft-jaw shelf below stock bottom",
                            )
                            .len(
                                "Step Shelf Height",
                                step_shelf_height,
                                "Edit Vise Step Shelf Height",
                            );
                            f.set_tip(
                                "Include a pair of machinist parallels supporting the stock bottom inside the jaws",
                            )
                            .check(
                                "Parallels",
                                include_parallels,
                                "Include under-stock parallels",
                                "Toggle Vise Parallels",
                            );
                            if *include_parallels {
                                f.set_tip("Thickness of each machinist parallel bar").len(
                                    "Parallel Thick.",
                                    parallel_thickness,
                                    "Edit Vise Parallel Thickness",
                                );
                            }
                            f.set_tip(
                                "Shift vise jaws left/right along jaw length relative to stock center",
                            )
                            .len(
                                "Jaw Slide Offset",
                                center_offset_along_jaw,
                                "Edit Vise Slide Offset",
                            );
                        }
                        FixtureKind::ToeClamp {
                            anchor_xy,
                            z_reference,
                            z_offset,
                            yaw_deg,
                            strap_length,
                            strap_width,
                            strap_height,
                            nose_overhang,
                            stud_diameter,
                            stud_height_above_strap,
                        } => {
                            f.set_tip("Clamp nose contact X coordinate in Setup WCS")
                                .len("Anchor X", &mut anchor_xy[0], "Edit Clamp Anchor X");
                            f.set_tip("Clamp nose contact Y coordinate in Setup WCS")
                                .len("Anchor Y", &mut anchor_xy[1], "Edit Clamp Anchor Y");
                            f.set_tip("Setup Z plane datum anchoring this fixture vertically")
                                .combo(
                                    "Z Datum",
                                    z_reference,
                                    &FixtureZRef::ALL,
                                    FixtureZRef::label,
                                    "Change Clamp Z Datum",
                                );
                            f.set_tip("Signed Z offset from clamp contact datum").len(
                                "Z Offset",
                                z_offset,
                                "Edit Clamp Z Offset",
                            );
                            if f.set_tip(
                                "Approach direction (deg) along which the clamp body extends outward away from the part",
                            )
                            .row("Outward Yaw", |ui| {
                                drag_angle_deg_with_step90(
                                    ui,
                                    ("tc_yaw", setup_idx, sel_idx),
                                    yaw_deg,
                                    -360.0,
                                    360.0,
                                    INPUT_COL_WIDTH - 12.0,
                                )
                            }) {
                                f.mark_changed("Edit Clamp Yaw Angle");
                            }
                            f.set_tip("Total length of the clamping strap bar").len(
                                "Strap Length",
                                strap_length,
                                "Edit Clamp Strap Length",
                            );
                            f.set_tip("Width of the clamping strap bar").len(
                                "Strap Width",
                                strap_width,
                                "Edit Clamp Strap Width",
                            );
                            f.set_tip("Thickness of the clamping strap bar above contact Z")
                                .len("Strap Height", strap_height, "Edit Clamp Strap Height");
                            f.set_tip(
                                "Distance the clamp nose overlaps inward onto the stock edge",
                            )
                            .len(
                                "Nose Overhang",
                                nose_overhang,
                                "Edit Clamp Nose Overhang",
                            );
                            f.set_tip(
                                "Diameter of the T-slot clamping bolt/stud (0 disables stud tower)",
                            )
                            .len(
                                "Stud Diameter",
                                stud_diameter,
                                "Edit Clamp Stud Diameter",
                            );
                            f.set_tip("Protrusion height of clamping stud + nut above strap top")
                                .len(
                                    "Stud Height",
                                    stud_height_above_strap,
                                    "Edit Clamp Stud Height",
                                );
                        }
                        FixtureKind::Spoilboard {
                            z_top_ref,
                            z_offset,
                            thickness,
                            margin_xy,
                        } => {
                            f.set_tip("Setup Z plane datum anchoring this fixture vertically")
                                .combo(
                                    "Top Z Datum",
                                    z_top_ref,
                                    &FixtureZRef::ALL,
                                    FixtureZRef::label,
                                    "Change Spoilboard Z Datum",
                                );
                            f.set_tip("Signed Z offset applied to spoilboard top face")
                                .len("Z Offset", z_offset, "Edit Spoilboard Z Offset");
                            f.set_tip("Vertical slab thickness of MDF / tooling plate")
                                .len("Thickness", thickness, "Edit Spoilboard Thickness");
                            f.set_tip("Overhang distance extending outward past stock XY bounds")
                                .len("XY Margin", margin_xy, "Edit Spoilboard XY Margin");
                        }
                        FixtureKind::BoxKeepOut {
                            center_wcs,
                            size_wcs,
                            yaw_deg,
                        } => {
                            f.set_tip("Keep-out box center X in Setup WCS").len(
                                "Center X",
                                &mut center_wcs[0],
                                "Edit Keep-Out Center X",
                            );
                            f.set_tip("Keep-out box center Y in Setup WCS").len(
                                "Center Y",
                                &mut center_wcs[1],
                                "Edit Keep-Out Center Y",
                            );
                            f.set_tip("Keep-out box center Z in Setup WCS").len(
                                "Center Z",
                                &mut center_wcs[2],
                                "Edit Keep-Out Center Z",
                            );
                            f.set_tip("Keep-out box X width").len(
                                "Size X",
                                &mut size_wcs[0],
                                "Edit Keep-Out Size X",
                            );
                            f.set_tip("Keep-out box Y depth").len(
                                "Size Y",
                                &mut size_wcs[1],
                                "Edit Keep-Out Size Y",
                            );
                            f.set_tip("Keep-out box Z height").len(
                                "Size Z",
                                &mut size_wcs[2],
                                "Edit Keep-Out Size Z",
                            );
                            f.set_tip("Rotation of keep-out box around Setup WCS Z axis (deg)")
                                .angle_deg(
                                    "Yaw Rotation",
                                    yaw_deg,
                                    -360.0,
                                    360.0,
                                    1.0,
                                    "Edit Keep-Out Yaw",
                                );
                        }
                        FixtureKind::CylinderKeepOut {
                            center_xy_wcs,
                            z_bottom,
                            z_top,
                            diameter,
                        } => {
                            f.set_tip("Cylinder center X in Setup WCS").len(
                                "Center X",
                                &mut center_xy_wcs[0],
                                "Edit Cylinder Center X",
                            );
                            f.set_tip("Cylinder center Y in Setup WCS").len(
                                "Center Y",
                                &mut center_xy_wcs[1],
                                "Edit Cylinder Center Y",
                            );
                            f.set_tip("Cylinder base Z height in Setup WCS").len(
                                "Bottom Z",
                                z_bottom,
                                "Edit Cylinder Bottom Z",
                            );
                            f.set_tip("Cylinder top Z height in Setup WCS").len(
                                "Top Z",
                                z_top,
                                "Edit Cylinder Top Z",
                            );
                            f.set_tip("Outer diameter of cylindrical keep-out pillar")
                                .len("Diameter", diameter, "Edit Cylinder Diameter");
                        }
                        FixtureKind::ImportedModel {
                            model_id,
                            offset_wcs,
                            rotate_deg,
                        } => {
                            let prev = model_id.clone();
                            f.set_tip("Imported STEP/STL/OBJ/3MF model with role = fixture")
                                .row("Fixture Model", |ui| {
                                    let sel_txt = fixture_models
                                        .iter()
                                        .find(|m| &m.id == model_id)
                                        .map_or(model_id.as_str(), |m| m.path.as_str());
                                    egui::ComboBox::from_id_salt((
                                        "imp_fix_mid",
                                        setup_idx,
                                        sel_idx,
                                    ))
                                    .width(COMBO_COL_WIDTH)
                                    .truncate()
                                    .selected_text(sel_txt)
                                    .show_ui(ui, |ui| {
                                        for fm in fixture_models {
                                            ui.selectable_value(
                                                model_id,
                                                fm.id.clone(),
                                                format!("{} ({})", fm.id, fm.path),
                                            )
                                            .on_hover_text(format!(
                                                "Bind fixture solid to imported file '{}'",
                                                fm.path
                                            ));
                                        }
                                    })
                                    .response
                                    .on_hover_text("Select imported 3D fixture model asset");
                                });
                            if *model_id != prev {
                                f.mark_changed("Change Imported Fixture Model");
                            }
                            f.set_tip("WCS X translation applied to imported fixture solid")
                                .len(
                                    "Offset X",
                                    &mut offset_wcs[0],
                                    "Edit Imported Fixture Offset X",
                                );
                            f.set_tip("WCS Y translation applied to imported fixture solid")
                                .len(
                                    "Offset Y",
                                    &mut offset_wcs[1],
                                    "Edit Imported Fixture Offset Y",
                                );
                            f.set_tip("WCS Z translation applied to imported fixture solid")
                                .len(
                                    "Offset Z",
                                    &mut offset_wcs[2],
                                    "Edit Imported Fixture Offset Z",
                                );
                            for (ax_idx, ax_lbl) in
                                [(0, "Rotate X"), (1, "Rotate Y"), (2, "Rotate Z")]
                            {
                                f.set_tip(
                                    "Euler rotation (deg) applied to imported fixture solid in Setup WCS",
                                )
                                .angle_deg(
                                    ax_lbl,
                                    &mut rotate_deg[ax_idx],
                                    -360.0,
                                    360.0,
                                    1.0,
                                    "Rotate Imported Fixture",
                                );
                            }
                        }
                        FixtureKind::FixturePlate { .. } => {}
                        FixtureKind::RotaryModule(rot) => {
                            let prev_rot_sync = (
                                rot.axis,
                                rot.chuck_end_positive,
                                rot.center_offset_wcs.clone(),
                                rot.chuck_diameter.clone(),
                                rot.chuck_length.clone(),
                            );
                            let prev_preset = rot.preset;
                            f.set_tip("Built-in 4th-axis rotary module preset envelope")
                                .combo(
                                    "Rotary Preset",
                                    &mut rot.preset,
                                    &RotaryFixturePreset::ALL,
                                    RotaryFixturePreset::label,
                                    "Change Rotary Fixture Preset",
                                );
                            let preset_changed = rot.preset != prev_preset;
                            let new_preset = rot.preset;

                            f.set_tip("Principal Setup WCS axis aligned with the rotary chuck")
                                .combo(
                                    "Rotary Axis",
                                    &mut rot.axis,
                                    &RotaryAxisKind::ALL,
                                    RotaryAxisKind::label,
                                    "Change Rotary Fixture Axis",
                                );

                            let ax_char = match rot.axis {
                                RotaryAxisKind::XAxis => 'X',
                                RotaryAxisKind::YAxis => 'Y',
                                RotaryAxisKind::ZAxis => 'Z',
                            };

                            let prev_end = rot.chuck_end_positive;
                            f.set_tip("Place headstock and chuck at the -End or +End of the stock")
                                .row("Chuck Side", |ui| {
                                    ui.selectable_value(&mut rot.chuck_end_positive, false, "-End")
                                        .on_hover_text(
                                            "Place headstock & chuck at the negative stock end",
                                        );
                                    ui.selectable_value(&mut rot.chuck_end_positive, true, "+End")
                                        .on_hover_text(
                                            "Place headstock & chuck at the positive stock end",
                                        );
                                });
                            if rot.chuck_end_positive != prev_end {
                                f.mark_changed("Flip Rotary Fixture Chuck Side");
                            }

                            f.set_tip("Select 3-jaw (120 deg) or 4-jaw (90 deg) chuck geometry")
                                .combo(
                                    "Chuck Type",
                                    &mut rot.chuck_kind,
                                    &RotaryChuckKind::ALL,
                                    RotaryChuckKind::label,
                                    "Change Rotary Chuck Type",
                                );

                            f.set_tip(
                                "Select forward inward-stepped jaws (small stock) or reverse outward-stepped jaws (large stock)",
                            )
                            .combo(
                                "Jaw Orientation",
                                &mut rot.jaw_orientation,
                                &RotaryJawOrientation::ALL,
                                RotaryJawOrientation::label,
                                "Change Rotary Jaw Orientation",
                            );

                            f.set_tip(
                                "Depth of raw stock blank gripped axially inside the chuck jaws",
                            )
                            .len(
                                "Stock Grip Depth",
                                &mut rot.stock_grip_depth,
                                "Edit Rotary Stock Grip Depth",
                            );

                            let chuck_off_lbl = format!("Chuck Offset ({ax_char})");
                            f.set_tip(
                                "Stock-relative axial shift of the chuck & jaws along the rotary axis",
                            )
                            .len(
                                &chuck_off_lbl,
                                &mut rot.chuck_axial_offset,
                                "Edit Rotary Chuck Axial Offset",
                            );

                            let mut reset_chuck_override = false;
                            if let Some(u_val) = rot.chuck_face_u.as_mut() {
                                let legacy_lbl = format!("Legacy Chuck Face ({ax_char})");
                                f.set_tip(
                                    "Legacy absolute WCS coordinate override for chuck face (reset to use Stock Grip Depth + Chuck Offset)",
                                )
                                .len(
                                    &legacy_lbl,
                                    u_val,
                                    "Edit Rotary Chuck Face Position",
                                );
                                f.row("Chuck Mode", |ui| {
                                    if ui
                                        .small_button("Reset to Stock-Relative")
                                        .on_hover_text(
                                            "Clear legacy absolute chuck face override and clamp automatically via Stock Grip Depth",
                                        )
                                        .clicked()
                                    {
                                        reset_chuck_override = true;
                                    }
                                });
                            }
                            if reset_chuck_override {
                                rot.chuck_face_u = None;
                                f.mark_changed("Reset Chuck to Stock-Relative");
                            }

                            let (off0_lbl, off1_lbl) = rot.axis.offset_axis_labels();
                            f.set_tip("Rotary centerline offset in Setup WCS").len(
                                off0_lbl,
                                &mut rot.center_offset_wcs[0],
                                "Edit Rotary Fixture Center Offset",
                            );
                            f.set_tip("Rotary centerline offset in Setup WCS").len(
                                off1_lbl,
                                &mut rot.center_offset_wcs[1],
                                "Edit Rotary Fixture Center Offset",
                            );

                            f.set_tip("Outer diameter of cylindrical chuck body").len(
                                "Chuck Diameter",
                                &mut rot.chuck_diameter,
                                "Edit Rotary Chuck Diameter",
                            );
                            f.set_tip("Axial length of chuck body behind chuck face")
                                .len(
                                    "Chuck Length",
                                    &mut rot.chuck_length,
                                    "Edit Rotary Chuck Length",
                                );
                            f.set_tip("Axial protrusion of jaws forward from chuck face")
                                .len(
                                    "Jaw Protrusion",
                                    &mut rot.jaw_protrusion,
                                    "Edit Rotary Jaw Protrusion",
                                );
                            f.set_tip("Radial step height of forward/reverse stepped jaws")
                                .len(
                                    "Jaw Radial Step",
                                    &mut rot.jaw_radial_step,
                                    "Edit Rotary Jaw Radial Step",
                                );
                            f.set_tip("Axial length of rotary headstock housing").len(
                                "Headstock Length",
                                &mut rot.headstock_length,
                                "Edit Rotary Headstock Length",
                            );
                            f.set_tip("Transverse width of rotary headstock housing")
                                .len(
                                    "Headstock Width",
                                    &mut rot.headstock_width,
                                    "Edit Rotary Headstock Width",
                                );
                            f.set_tip("Total vertical height of rotary headstock housing")
                                .len(
                                    "Headstock Height",
                                    &mut rot.headstock_height,
                                    "Edit Rotary Headstock Height",
                                );

                            f.set_tip(
                                "Include opposite-end tailstock housing and live-center cone",
                            )
                            .check(
                                "Tailstock",
                                &mut rot.include_tailstock,
                                "Include live-center tailstock",
                                "Toggle Rotary Tailstock",
                            );
                            if rot.include_tailstock {
                                let tail_off_lbl = format!("Tailstock Offset ({ax_char})");
                                f.set_tip(
                                    "Stock-relative axial shift of the tailstock live-center tip along the rotary axis",
                                )
                                .len(
                                    &tail_off_lbl,
                                    &mut rot.tailstock_axial_offset,
                                    "Edit Rotary Tailstock Axial Offset",
                                );
                                let mut reset_tail_override = false;
                                if let Some(u_val) = rot.tailstock_u_offset.as_mut() {
                                    let legacy_tail_lbl =
                                        format!("Legacy Tailstock Tip ({ax_char})");
                                    f.set_tip(
                                        "Legacy absolute WCS coordinate override for tailstock tip (reset to auto-align to stock end)",
                                    )
                                    .len(
                                        &legacy_tail_lbl,
                                        u_val,
                                        "Edit Rotary Tailstock Tip Position",
                                    );
                                    f.row("Tailstock Mode", |ui| {
                                        if ui
                                            .small_button("Reset to Stock-Relative")
                                            .on_hover_text(
                                                "Clear legacy absolute tailstock override and auto-align to the opposite stock end",
                                            )
                                            .clicked()
                                        {
                                            reset_tail_override = true;
                                        }
                                    });
                                }
                                if reset_tail_override {
                                    rot.tailstock_u_offset = None;
                                    f.mark_changed("Reset Tailstock to Stock-Relative");
                                }
                                f.set_tip("Axial length of tailstock housing").len(
                                    "Tailstock Length",
                                    &mut rot.tailstock_length,
                                    "Edit Rotary Tailstock Length",
                                );
                                f.set_tip("Transverse width of tailstock housing").len(
                                    "Tailstock Width",
                                    &mut rot.tailstock_width,
                                    "Edit Rotary Tailstock Width",
                                );
                                f.set_tip("Vertical height of tailstock housing").len(
                                    "Tailstock Height",
                                    &mut rot.tailstock_height,
                                    "Edit Rotary Tailstock Height",
                                );
                                f.set_tip("Axial length of tapered live-center cone").len(
                                    "Live Center Len.",
                                    &mut rot.center_cone_length,
                                    "Edit Rotary Live Center Length",
                                );
                            }

                            f.set_tip(
                                "Include mounting base plate beneath headstock and tailstock",
                            )
                            .check(
                                "Base Plate",
                                &mut rot.include_base_plate,
                                "Include mounting base plate",
                                "Toggle Rotary Base Plate",
                            );
                            if rot.include_base_plate {
                                f.set_tip("Vertical thickness of rotary mounting base plate")
                                    .len(
                                        "Base Thickness",
                                        &mut rot.base_plate_thickness,
                                        "Edit Rotary Base Thickness",
                                    );
                                f.set_tip("Transverse width of rotary mounting base plate")
                                    .len(
                                        "Base Width",
                                        &mut rot.base_plate_width,
                                        "Edit Rotary Base Width",
                                    );
                            }

                            if preset_changed {
                                rot.apply_preset(new_preset);
                            }

                            if prev_rot_sync.0 != rot.axis
                                || prev_rot_sync.1 != rot.chuck_end_positive
                                || prev_rot_sync.2 != rot.center_offset_wcs
                                || prev_rot_sync.3 != rot.chuck_diameter
                                || prev_rot_sync.4 != rot.chuck_length
                            {
                                sync_rotary_after_edit = true;
                            }
                        }
                        FixtureKind::VBlock(spec) => {
                            show_vblock_editor_rows(&mut f, spec, setup_idx, sel_idx);
                        }
                        FixtureKind::ParallelsPair(spec) => {
                            show_parallels_editor_rows(&mut f, spec);
                        }
                        FixtureKind::SetupBlock123(spec) => {
                            show_block123_editor_rows(
                                &mut f,
                                spec,
                                setup_idx,
                                sel_idx,
                                display_unit,
                            );
                        }
                    }
                    if let Some((new_preset, new_jaw_mode)) = apply_vise_preset_change {
                        fix.kind.apply_vise_preset(new_preset, new_jaw_mode);
                    }
                    if let Some(lbl) = f.take_undo_label() {
                        *mutated_label = Some(lbl);
                    }
                });
            },
        );
    }

    let fix_id = fix.id.clone();
    if sync_rotary_after_edit {
        setup.sync_rotary_from_fixture(sel_idx);
    }

    if let Some(sel_fix) = setup.fixtures.get(sel_idx) {
        show_catalog_fixture_readout_card(ui, &sel_fix.kind, resolved_ok, display_unit);
    }

    // 4b. Actionable Resolved Rotary Placement Callout (axis-aware Chuck Face / Jaw Tips / Tailstock / Safe Cut Span)
    if let Some(rs) = resolved_ok
        && let Some(FixtureKind::RotaryModule(rot)) = setup.fixtures.get(sel_idx).map(|f| &f.kind)
    {
        let placement = rot.resolve_placement(&rs.stock);
        let sa = rs.stock.aabb_wcs();
        let (ax_char, stock_u_min, stock_u_max) = match rot.axis {
            RotaryAxisKind::XAxis => ('X', sa.min.x, sa.max.x),
            RotaryAxisKind::YAxis => ('Y', sa.min.y, sa.max.y),
            RotaryAxisKind::ZAxis => ('Z', sa.min.z, sa.max.z),
        };
        let (safe_lo, safe_hi) = if rot.chuck_end_positive {
            (
                placement.tailstock_tip_u_mm.unwrap_or(stock_u_min),
                placement.jaw_tip_u_mm,
            )
        } else {
            (
                placement.jaw_tip_u_mm,
                placement.tailstock_tip_u_mm.unwrap_or(stock_u_max),
            )
        };
        let fmt = |v| display_unit.format_length(v);
        ui.add_space(5.0);
        static_card(ui, Some("Resolved Rotary Placement"), |ui| {
            ui.monospace(format!(
                "Chuck Face ({ax_char}):    {}",
                fmt(placement.chuck_face_u_mm),
            ));
            ui.monospace(format!(
                "Jaw Tips ({ax_char}):      {}",
                fmt(placement.jaw_tip_u_mm),
            ));
            if let Some(tail_u) = placement.tailstock_tip_u_mm {
                ui.monospace(format!("Tailstock Tip ({ax_char}): {}", fmt(tail_u)));
            }
            ui.monospace(format!(
                "Safe Cut Span ({ax_char}): {} .. {} (len {})",
                fmt(safe_lo),
                fmt(safe_hi),
                fmt((safe_hi - safe_lo).max(0.0)),
            ));
            ui.monospace(format!(
                "Grip Radius:       {} / {} max",
                fmt(placement.required_grip_radius_mm),
                fmt(placement.max_jaw_grip_radius_mm),
            ));
        });
    }

    // 5. Resolved WCS Bounding Box & Collision Mesh Summary
    if let Some(sol) = resolved_fixtures.iter().find(|s| s.fixture_id == fix_id) {
        ui.add_space(5.0);
        let fmt = |v| display_unit.format_length(v);
        let b = sol.aabb_wcs;
        static_card(ui, Some("Resolved WCS Bounds"), |ui| {
            ui.monospace(format!("X: {} .. {}", fmt(b.min.x), fmt(b.max.x)));
            ui.monospace(format!("Y: {} .. {}", fmt(b.min.y), fmt(b.max.y)));
            ui.monospace(format!("Z: {} .. {}", fmt(b.min.z), fmt(b.max.z)));
            ui.monospace(format!(
                "Mesh: {} tris · Margin: {} · Overcut: {}",
                sol.mesh_wcs.len(),
                fmt(sol.clearance_margin_mm),
                fmt(sol.allowed_overcut_mm)
            ));
        });
    }
}
