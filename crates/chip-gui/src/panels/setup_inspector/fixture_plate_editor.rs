//! Dedicated Setup Inspector UI for [`FixtureKind::FixturePlate`] (`chip-gui`, Milestone 109):
//! quick-add preset menu, grid/slab parameter editor, grid-snapped Dowel Pins table, and
//! Bolt-Down Clamps table with live slot validation badges.

use chip_cam::{
    FixtureBody, FixtureGridHoleKind, FixtureGridPattern, FixtureKind, FixturePlateClamp,
    FixturePlatePin, FixturePlatePreset, FixturePlateSlotIssue, FixtureZRef, GridCoord, Setup,
    grid_coord_to_xy_mm, hole_kind_at, nearest_grid_coord_of_kind, validate_fixture_plate_slots,
};
use chip_math::{DVec2, EvalContext, ParamLength};
use chip_project::ProjectCommand;

use crate::widgets::{
    BadgeTone, BannerKind, COMBO_COL_WIDTH, IconKind, InspectorForm, badge_pill,
    drag_angle_deg_with_step90, edit_param_length, inline_banner, inspector_grid, section_card,
    small_icon_button,
};

/// Renders the `+ Fixture Plate` quick-add dropdown menu offering all standard SMW & custom presets.
pub(super) fn show_add_fixture_plate_menu(
    ui: &mut egui::Ui,
    setup: &Setup,
    setup_idx: usize,
    pending_cmds: &mut Vec<ProjectCommand>,
) {
    ui.menu_button("+ Fixture Plate", |ui| {
        for preset in FixturePlatePreset::ALL {
            if ui
                .button(preset.label())
                .on_hover_text(format!(
                    "Add a {} modular tooling plate to this Setup",
                    preset.short_name()
                ))
                .clicked()
            {
                let count = setup
                    .fixtures
                    .iter()
                    .filter(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
                    .count()
                    + 1;
                let name = if count == 1 {
                    preset.short_name().to_string()
                } else {
                    format!("{} {count}", preset.short_name())
                };
                let body = FixtureBody::default_fixture_plate(String::new(), name, preset);
                pending_cmds.push(ProjectCommand::AddFixture {
                    setup_idx,
                    fixture: Box::new(body),
                    register_fixture_model: None,
                    undo_label: Some("Add Fixture Plate".to_string()),
                });
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(
        "Add a parametric modular fixture plate (SMW 20 mm, SMW Carvera Air 20 mm, SMW 1/2\", SMW 1\", SMW Micro 10 mm, or Custom)",
    );
}

fn next_plate_hw_id(
    pins: &[FixturePlatePin],
    clamps: &[FixturePlateClamp],
    prefix: &str,
) -> String {
    let mut n = pins.len() + clamps.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !pins.iter().any(|p| p.id == cand) && !clamps.iter().any(|c| c.id == cand) {
            return cand;
        }
        n += 1;
    }
}

fn find_free_slot(
    pattern: FixtureGridPattern,
    pitch_mm: f64,
    plate_size_xy: DVec2,
    hole_dia_mm: f64,
    required: FixtureGridHoleKind,
    occupied: &[GridCoord],
    start_hint: GridCoord,
) -> GridCoord {
    let r = 0.5 * hole_dia_mm.max(0.0);
    let safe_pitch = pitch_mm.max(1e-3);
    let row_step = if pattern.is_staggered() {
        0.5 * safe_pitch
    } else {
        safe_pitch
    };
    let half_x = (0.5 * plate_size_xy.x - r).max(0.0);
    let half_y = (0.5 * plate_size_xy.y - r).max(0.0);
    let max_col = ((half_x + 1e-6) / safe_pitch).floor() as i32;
    let max_row = ((half_y + 1e-6) / row_step).floor() as i32;
    for radius in 0..=(max_col.max(max_row).max(4)) {
        for dr in -radius..=radius {
            for dc in -radius..=radius {
                if dc.abs().max(dr.abs()) != radius {
                    continue;
                }
                let c = GridCoord::new(start_hint.col + dc, start_hint.row + dr);
                let local = grid_coord_to_xy_mm(DVec2::ZERO, safe_pitch, pattern, c);
                if local.x.abs() > half_x + 1e-6 || local.y.abs() > half_y + 1e-6 {
                    continue;
                }
                if hole_kind_at(pattern, c).satisfies(required) && !occupied.contains(&c) {
                    return c;
                }
            }
        }
    }
    let bounds_half = DVec2::new(half_x, half_y);
    nearest_grid_coord_of_kind(
        DVec2::ZERO,
        safe_pitch,
        pattern,
        grid_coord_to_xy_mm(DVec2::ZERO, safe_pitch, pattern, start_hint),
        required,
        bounds_half,
    )
    .unwrap_or(start_hint)
}

fn snap_coord_in_plate(
    pattern: FixtureGridPattern,
    pitch_mm: f64,
    width_x_mm: f64,
    depth_y_mm: f64,
    hole_dia_mm: f64,
    coord: GridCoord,
    required: FixtureGridHoleKind,
) -> GridCoord {
    let r = 0.5 * hole_dia_mm.max(0.0);
    let bounds_half = DVec2::new(
        (0.5 * width_x_mm - r).max(0.0),
        (0.5 * depth_y_mm - r).max(0.0),
    );
    let xy = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, coord);
    nearest_grid_coord_of_kind(DVec2::ZERO, pitch_mm, pattern, xy, required, bounds_half)
        .unwrap_or(coord)
}

/// Renders the complete parametric geometry, Dowel Pins table, and Bolt-Down Clamps table
/// for a selected [`FixtureKind::FixturePlate`].
pub(super) fn show_fixture_plate_inspector_cards(
    ui: &mut egui::Ui,
    setup_idx: usize,
    sel_idx: usize,
    fix: &mut FixtureBody,
    eval_ctx: &EvalContext,
    mutated_label: &mut Option<&'static str>,
    pending_cmds: &mut Vec<ProjectCommand>,
) {
    let FixtureKind::FixturePlate {
        preset,
        z_top_ref,
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        z_offset,
        plate_width_x,
        plate_depth_y,
        plate_thickness,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
    } = &mut fix.kind
    else {
        return;
    };

    // 4a. Plate Grid & Slab Geometry Card
    section_card(
        ui,
        ("setup_fixture_geom", setup_idx, sel_idx),
        "Modular Fixture Plate",
        true,
        |ui| {
            inspector_grid(ui, ("setup_fix_plate_grid", setup_idx, sel_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("setup_fix_plate_form", setup_idx, sel_idx), eval_ctx);
                let prev_preset = *preset;
                f.set_tip(
                    "Standard SMW metric/imperial/micro modular fixture plate catalog preset",
                )
                .row("Preset", |ui| {
                    egui::ComboBox::from_id_salt(("fp_preset_cb", setup_idx, sel_idx))
                        .width(COMBO_COL_WIDTH)
                        .truncate()
                        .selected_text(preset.short_name())
                        .show_ui(ui, |ui| {
                            for p in FixturePlatePreset::ALL {
                                ui.selectable_value(preset, p, p.label())
                                    .on_hover_text(p.label());
                            }
                        })
                        .response
                        .on_hover_text("Select a modular fixture plate catalog standard");
                });
                if *preset != prev_preset {
                    if *preset != FixturePlatePreset::Custom {
                        let (w, d, t) = preset.default_slab_dims_mm();
                        let (td, dd) = preset.default_hole_diameters_mm();
                        *hole_pattern = preset.default_pattern();
                        *grid_pitch = ParamLength::from_mm(preset.default_pitch_mm());
                        *plate_width_x = ParamLength::from_mm(w);
                        *plate_depth_y = ParamLength::from_mm(d);
                        *plate_thickness = ParamLength::from_mm(t);
                        *threaded_hole_dia = ParamLength::from_mm(td);
                        *dowel_hole_dia = ParamLength::from_mm(dd);
                    }
                    f.mark_changed("Change Fixture Plate Preset");
                }

                f.set_tip(
                    "Mapping of integer (col, row) coordinates to threaded vs. reamed dowel holes",
                )
                .combo(
                    "Hole Pattern",
                    hole_pattern,
                    &FixtureGridPattern::ALL,
                    FixtureGridPattern::label,
                    "Change Fixture Plate Hole Pattern",
                );
                f.set_tip("Center-to-center hole spacing on the modular plate")
                    .len("Grid Pitch", grid_pitch, "Edit Fixture Plate Pitch");
                f.set_tip("Setup Z plane datum anchoring this fixture vertically")
                    .combo(
                        "Top Z Ref",
                        z_top_ref,
                        &FixtureZRef::ALL,
                        FixtureZRef::label,
                        "Change Fixture Plate Z Datum",
                    );
                f.set_tip("Signed vertical offset applied to plate top face")
                    .len("Top Z Offset", z_offset, "Edit Fixture Plate Z Offset");
                f.set_tip("Plate grid (0, 0) X offset in Setup WCS").len(
                    "Origin X",
                    &mut origin_xy_wcs[0],
                    "Edit Fixture Plate Origin X",
                );
                f.set_tip("Plate grid (0, 0) Y offset in Setup WCS").len(
                    "Origin Y",
                    &mut origin_xy_wcs[1],
                    "Edit Fixture Plate Origin Y",
                );
                f.set_tip("Plate slab X dimension").len(
                    "Width X",
                    plate_width_x,
                    "Edit Fixture Plate Width",
                );
                f.set_tip("Plate slab Y dimension").len(
                    "Depth Y",
                    plate_depth_y,
                    "Edit Fixture Plate Depth",
                );
                f.set_tip("Plate slab thickness below Top Z").len(
                    "Thickness",
                    plate_thickness,
                    "Edit Fixture Plate Thickness",
                );
                f.set_tip("Nominal diameter of threaded clamping bolt holes")
                    .len(
                        "Threaded Hole Ø",
                        threaded_hole_dia,
                        "Edit Plate Threaded Hole Diameter",
                    );
                f.set_tip("Nominal diameter of precision reamed dowel pin holes")
                    .len(
                        "Dowel Hole Ø",
                        dowel_hole_dia,
                        "Edit Plate Dowel Hole Diameter",
                    );
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });
        },
    );

    let pitch_mm = grid_pitch.value_mm.max(1e-3);
    let width_x_mm = plate_width_x.value_mm.max(1.0);
    let depth_y_mm = plate_depth_y.value_mm.max(1.0);
    let threaded_dia_mm = threaded_hole_dia.value_mm;
    let dowel_dia_mm = dowel_hole_dia.value_mm;
    let pat = *hole_pattern;

    let slot_issues = validate_fixture_plate_slots(
        pitch_mm,
        pat,
        width_x_mm,
        depth_y_mm,
        threaded_dia_mm,
        dowel_dia_mm,
        pins,
        clamps,
    );
    let err_count = slot_issues.iter().filter(|i| i.is_error()).count();
    let warn_count = slot_issues.len().saturating_sub(err_count);

    if let Some(first_err) = slot_issues.iter().find(|i| i.is_error()) {
        ui.add_space(4.0);
        inline_banner(
            ui,
            BannerKind::Error,
            format!(
                "{err_count} plate grid slot error(s): {}",
                first_err.message
            ),
        );
    } else if let Some(first_warn) = slot_issues.first() {
        ui.add_space(4.0);
        inline_banner(
            ui,
            BannerKind::Warn,
            format!("{warn_count} plate grid warning(s): {}", first_warn.message),
        );
    }

    // 4b. Grid-Snapped Dowel Pins Table
    ui.add_space(5.0);
    let pin_title = format!("Dowel Pins ({})", pins.len());
    section_card(
        ui,
        ("setup_fixture_plate_pins", setup_idx, sel_idx),
        &pin_title,
        true,
        |ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button("+ Pin")
                    .on_hover_text(
                        "Add a grid-snapped locating dowel pin on the nearest free reamed dowel hole",
                    )
                    .clicked()
                {
                    let mut occupied: Vec<GridCoord> = pins.iter().map(|p| p.grid).collect();
                    occupied.extend(clamps.iter().map(|c| c.bolt_grid));
                    let hint = GridCoord::new(1, 0);
                    let coord = find_free_slot(
                        pat,
                        pitch_mm,
                        DVec2::new(width_x_mm, depth_y_mm),
                        dowel_dia_mm,
                        FixtureGridHoleKind::ReamedDowel,
                        &occupied,
                        hint,
                    );
                    let id = next_plate_hw_id(pins, clamps, "pin");
                    let name = format!("Pin {}", pins.len() + 1);
                    let is_ref = !pins.iter().any(|p| p.is_reference_datum);
                    let prot = if *preset == FixturePlatePreset::SmwMicro10mm {
                        4.0
                    } else {
                        6.0
                    };
                    pending_cmds.push(ProjectCommand::AddPlateDowelPin {
                        setup_idx,
                        fixture_idx: sel_idx,
                        pin: FixturePlatePin::new(
                            id,
                            name,
                            coord,
                            dowel_dia_mm.max(1.0),
                            prot,
                            is_ref,
                        ),
                        snap_to_nearest_valid: true,
                    });
                }
                ui.weak("Reamed dowel holes only");
            });

            if pins.is_empty() {
                ui.add_space(2.0);
                ui.weak("No dowel pins mounted on this plate yet.");
            } else {
                ui.add_space(4.0);
                let mut del_pin_id: Option<String> = None;

                for (p_idx, pin) in pins.iter_mut().enumerate() {
                    let orig_pin = pin.clone();
                    let mut pin_edited = false;
                    let mut pin_snapped = false;
                    let pin_issue: Option<&FixturePlateSlotIssue> = slot_issues
                        .iter()
                        .find(|i| i.hardware_id == pin.id && i.is_error())
                        .or_else(|| slot_issues.iter().find(|i| i.hardware_id == pin.id));

                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            let name_resp = ui
                                .add(egui::TextEdit::singleline(&mut pin.name).desired_width(105.0))
                                .on_hover_text("Display name for this dowel pin");
                            if name_resp.lost_focus() {
                                pin_edited = true;
                            }

                            if ui
                                .radio(pin.is_reference_datum, "Ref Datum")
                                .on_hover_text(
                                    "Mark this pin as the primary probed reference datum pin (unique per plate)",
                                )
                                .clicked()
                                && !pin.is_reference_datum
                            {
                                pin.is_reference_datum = true;
                                pin_edited = true;
                            }

                            render_slot_status_badge(ui, pin_issue);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if small_icon_button(
                                        ui,
                                        IconKind::Trash,
                                        "Delete this dowel pin",
                                    )
                                    .clicked()
                                    {
                                        del_pin_id = Some(pin.id.clone());
                                    }
                                },
                            );
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Grid:");
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pin.grid.col)
                                        .prefix("col ")
                                        .speed(0.1),
                                )
                                .on_hover_text("Integer X grid column index")
                                .changed()
                            {
                                pin_edited = true;
                            }
                            if ui
                                .add(
                                    egui::DragValue::new(&mut pin.grid.row)
                                        .prefix("row ")
                                        .speed(0.1),
                                )
                                .on_hover_text("Integer Y grid row index")
                                .changed()
                            {
                                pin_edited = true;
                            }
                            if ui
                                .small_button("Snap")
                                .on_hover_text(
                                    "Snap (col, row) to the nearest valid in-bounds reamed dowel hole",
                                )
                                .clicked()
                            {
                                let snapped = snap_coord_in_plate(
                                    pat,
                                    pitch_mm,
                                    width_x_mm,
                                    depth_y_mm,
                                    dowel_dia_mm.max(pin.diameter.value_mm),
                                    pin.grid,
                                    FixtureGridHoleKind::ReamedDowel,
                                );
                                if snapped != pin.grid {
                                    pin.grid = snapped;
                                    pin_edited = true;
                                    pin_snapped = true;
                                }
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Ø:");
                            if edit_param_length(
                                ui,
                                ("fp_pin_dia", setup_idx, sel_idx, p_idx),
                                &mut pin.diameter,
                                eval_ctx,
                                68.0,
                            ) {
                                pin_edited = true;
                            }
                            ui.label("Prot:");
                            if edit_param_length(
                                ui,
                                ("fp_pin_prot", setup_idx, sel_idx, p_idx),
                                &mut pin.protrusion,
                                eval_ctx,
                                68.0,
                            ) {
                                pin_edited = true;
                            }
                        });
                    });

                    if pin_edited && *pin != orig_pin && del_pin_id.is_none() {
                        pending_cmds.push(ProjectCommand::UpdatePlateDowelPin {
                            setup_idx,
                            fixture_idx: sel_idx,
                            pin_idx: p_idx,
                            pin: pin.clone(),
                            snap_to_nearest_valid: pin_snapped,
                        });
                    }
                }

                if let Some(hw_id) = del_pin_id {
                    pending_cmds.push(ProjectCommand::RemovePlateHardware {
                        setup_idx,
                        fixture_idx: sel_idx,
                        hardware_id: hw_id,
                    });
                }
            }
        },
    );

    // 4c. Grid-Snapped Bolt-Down Clamps Table
    ui.add_space(5.0);
    let clamp_title = format!("Bolt-Down Clamps ({})", clamps.len());
    section_card(
        ui,
        ("setup_fixture_plate_clamps", setup_idx, sel_idx),
        &clamp_title,
        true,
        |ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button("+ Clamp")
                    .on_hover_text(
                        "Add a grid-snapped low-profile bolt-down clamp on the nearest free threaded hole",
                    )
                    .clicked()
                {
                    let mut occupied: Vec<GridCoord> = pins.iter().map(|p| p.grid).collect();
                    occupied.extend(clamps.iter().map(|c| c.bolt_grid));
                    let hint = GridCoord::new(0, 0);
                    let coord = find_free_slot(
                        pat,
                        pitch_mm,
                        DVec2::new(width_x_mm, depth_y_mm),
                        threaded_dia_mm,
                        FixtureGridHoleKind::Threaded,
                        &occupied,
                        hint,
                    );
                    let id = next_plate_hw_id(pins, clamps, "clamp");
                    let name = format!("Clamp {}", clamps.len() + 1);
                    let yaw = (clamps.len() as f64 * 90.0) % 360.0;
                    pending_cmds.push(ProjectCommand::AddPlateClamp {
                        setup_idx,
                        fixture_idx: sel_idx,
                        clamp: FixturePlateClamp::default_at(
                            id,
                            name,
                            coord,
                            yaw,
                            threaded_dia_mm.max(3.0),
                        ),
                        snap_to_nearest_valid: true,
                    });
                }
                ui.weak("Threaded holes only");
            });

            if clamps.is_empty() {
                ui.add_space(2.0);
                ui.weak("No bolt-down clamps mounted on this plate yet.");
            } else {
                ui.add_space(4.0);
                let mut del_clamp_id: Option<String> = None;

                for (c_idx, clamp) in clamps.iter_mut().enumerate() {
                    let orig_clamp = clamp.clone();
                    let mut clamp_edited = false;
                    let mut clamp_snapped = false;
                    let clamp_issue: Option<&FixturePlateSlotIssue> = slot_issues
                        .iter()
                        .find(|i| i.hardware_id == clamp.id && i.is_error())
                        .or_else(|| slot_issues.iter().find(|i| i.hardware_id == clamp.id));

                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            let name_resp = ui
                                .add(
                                    egui::TextEdit::singleline(&mut clamp.name)
                                        .desired_width(115.0),
                                )
                                .on_hover_text("Display name for this bolt-down clamp");
                            if name_resp.lost_focus() {
                                clamp_edited = true;
                            }

                            render_slot_status_badge(ui, clamp_issue);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if small_icon_button(
                                        ui,
                                        IconKind::Trash,
                                        "Delete this bolt-down clamp",
                                    )
                                    .clicked()
                                    {
                                        del_clamp_id = Some(clamp.id.clone());
                                    }
                                },
                            );
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Bolt:");
                            if ui
                                .add(
                                    egui::DragValue::new(&mut clamp.bolt_grid.col)
                                        .prefix("col ")
                                        .speed(0.1),
                                )
                                .on_hover_text("Integer X threaded grid column index")
                                .changed()
                            {
                                clamp_edited = true;
                            }
                            if ui
                                .add(
                                    egui::DragValue::new(&mut clamp.bolt_grid.row)
                                        .prefix("row ")
                                        .speed(0.1),
                                )
                                .on_hover_text("Integer Y threaded grid row index")
                                .changed()
                            {
                                clamp_edited = true;
                            }
                            if ui
                                .small_button("Snap")
                                .on_hover_text(
                                    "Snap bolt (col, row) to the nearest valid in-bounds threaded hole",
                                )
                                .clicked()
                            {
                                let snapped = snap_coord_in_plate(
                                    pat,
                                    pitch_mm,
                                    width_x_mm,
                                    depth_y_mm,
                                    threaded_dia_mm,
                                    clamp.bolt_grid,
                                    FixtureGridHoleKind::Threaded,
                                );
                                if snapped != clamp.bolt_grid {
                                    clamp.bolt_grid = snapped;
                                    clamp_edited = true;
                                    clamp_snapped = true;
                                }
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Yaw:");
                            if drag_angle_deg_with_step90(
                                ui,
                                ("fp_cl_yaw", setup_idx, sel_idx, c_idx),
                                &mut clamp.yaw_deg,
                                -360.0,
                                360.0,
                                60.0,
                            ) {
                                clamp_edited = true;
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Z Ref:");
                            let prev_z_ref = clamp.z_reference;
                            egui::ComboBox::from_id_salt(("fp_cl_zref", setup_idx, sel_idx, c_idx))
                                .width(116.0)
                                .truncate()
                                .selected_text(clamp.z_reference.label())
                                .show_ui(ui, |ui| {
                                    for r in FixtureZRef::ALL {
                                        ui.selectable_value(&mut clamp.z_reference, r, r.label())
                                            .on_hover_text(format!(
                                                "Seat clamp strap underside at {}",
                                                r.label()
                                            ));
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Vertical Z datum plane where the clamp strap underside seats",
                                );
                            if clamp.z_reference != prev_z_ref {
                                clamp_edited = true;
                            }
                            ui.label("Z Off:");
                            if edit_param_length(
                                ui,
                                ("fp_cl_zoff", setup_idx, sel_idx, c_idx),
                                &mut clamp.z_offset,
                                eval_ctx,
                                56.0,
                            ) {
                                clamp_edited = true;
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("L:");
                            if edit_param_length(
                                ui,
                                ("fp_cl_l", setup_idx, sel_idx, c_idx),
                                &mut clamp.strap_length,
                                eval_ctx,
                                52.0,
                            ) {
                                clamp_edited = true;
                            }
                            ui.label("W:");
                            if edit_param_length(
                                ui,
                                ("fp_cl_w", setup_idx, sel_idx, c_idx),
                                &mut clamp.strap_width,
                                eval_ctx,
                                52.0,
                            ) {
                                clamp_edited = true;
                            }
                            ui.label("H:");
                            if edit_param_length(
                                ui,
                                ("fp_cl_h", setup_idx, sel_idx, c_idx),
                                &mut clamp.strap_height,
                                eval_ctx,
                                52.0,
                            ) {
                                clamp_edited = true;
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Nose:");
                            if edit_param_length(
                                ui,
                                ("fp_cl_n", setup_idx, sel_idx, c_idx),
                                &mut clamp.nose_overhang,
                                eval_ctx,
                                60.0,
                            ) {
                                clamp_edited = true;
                            }
                        });
                    });

                    if clamp_edited && *clamp != orig_clamp && del_clamp_id.is_none() {
                        pending_cmds.push(ProjectCommand::UpdatePlateClamp {
                            setup_idx,
                            fixture_idx: sel_idx,
                            clamp_idx: c_idx,
                            clamp: clamp.clone(),
                            snap_to_nearest_valid: clamp_snapped,
                        });
                    }
                }

                if let Some(hw_id) = del_clamp_id {
                    pending_cmds.push(ProjectCommand::RemovePlateHardware {
                        setup_idx,
                        fixture_idx: sel_idx,
                        hardware_id: hw_id,
                    });
                }
            }
        },
    );
}

fn render_slot_status_badge(ui: &mut egui::Ui, issue: Option<&FixturePlateSlotIssue>) {
    match issue {
        None => {
            badge_pill(ui, "OK", BadgeTone::Clean)
                .on_hover_text("Valid grid hole type, unique occupancy, and inside plate bounds");
        }
        Some(iss) if iss.is_error() => {
            badge_pill(ui, "ERR", BadgeTone::Error).on_hover_text(&iss.message);
        }
        Some(iss) => {
            badge_pill(ui, "WARN", BadgeTone::Dirty).on_hover_text(&iss.message);
        }
    }
}
