use chip_cam::{
    AxisAnchor, BoxAnchor27, FixtureBody, FixtureKind, ResolvedSetup, RotaryAxisKind,
    RotaryDirection, RotaryDriveMode, RotaryFixturePreset, RotaryUnwindMode, Setup, StockConfig,
    WcsOriginMode,
};
use chip_math::{DisplayUnit, EvalContext, ParamLength};

use crate::widgets::{
    BannerKind, COMBO_COL_WIDTH, InspectorForm, inline_banner, inspector_grid, section_card,
    static_card,
};

use super::fixtures_tab::next_fixture_id;

#[allow(clippy::too_many_arguments)]
pub(super) fn show_rotary_tab(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    setup_idx: usize,
    active_machine_id: &str,
    eval_ctx: &EvalContext,
    display_unit: DisplayUnit,
    resolved: Option<Result<&ResolvedSetup, &str>>,
    selected_fixture_idx: &mut Option<usize>,
    show_fixtures: &mut bool,
    mutated_label: &mut Option<&'static str>,
) {
    let prev_rot_sync = (
        setup.rotary.axis,
        setup.rotary.chuck_end_positive,
        setup.rotary.center_offset_wcs.clone(),
        setup.rotary.chuck_diameter.clone(),
        setup.rotary.chuck_length.clone(),
    );

    section_card(
        ui,
        ("setup_rotary_kinematics", setup_idx),
        "4th-Axis Rotary Kinematics",
        true,
        |ui| {
            inspector_grid(ui, ("setup_rotary_grid", setup_idx), |ui| {
                let mut f = InspectorForm::new(ui, ("setup_rotary_form", setup_idx), eval_ctx);
                f.set_tip(
                    "Select 3-axis (disabled), 2-linear + rotary (Z+X/Z+Y), indexed 3+1, or full simultaneous 4-axis",
                )
                .combo(
                    "Rotary Mode",
                    &mut setup.rotary.mode,
                    &RotaryDriveMode::ALL,
                    RotaryDriveMode::label,
                    "Change Rotary Drive Mode",
                );

                if setup.rotary.is_enabled() {
                    f.set_tip("Principal Setup WCS axis aligned with the rotary chuck centerline")
                        .combo(
                            "Rotary Axis",
                            &mut setup.rotary.axis,
                            &RotaryAxisKind::ALL,
                            RotaryAxisKind::label,
                            "Change Rotary Axis",
                        );

                    f.set_tip("Positive rotation polarity around the rotary axis")
                        .combo(
                            "Direction",
                            &mut setup.rotary.direction,
                            &RotaryDirection::ALL,
                            RotaryDirection::label,
                            "Change Rotary Polarity",
                        );

                    f.set_tip("Rotary axis address word emitted by 4-axis post-processors")
                        .row("G-Code Letter", |ui| {
                            let cur_letter = setup.rotary.effective_axis_letter();
                            let prev = setup.rotary.axis_letter_override;
                            egui::ComboBox::from_id_salt(("rot_letter_cb", setup_idx))
                                .width(COMBO_COL_WIDTH)
                                .truncate()
                                .selected_text(format!("{cur_letter}-Axis"))
                                .show_ui(ui, |ui| {
                                    let def = setup.rotary.axis.default_letter();
                                    ui.selectable_value(
                                        &mut setup.rotary.axis_letter_override,
                                        None,
                                        format!("Auto ({def})"),
                                    )
                                    .on_hover_text(
                                        "Use the standard ISO axis letter for the chosen rotary axis",
                                    );
                                    for c in ['A', 'B', 'C'] {
                                        ui.selectable_value(
                                            &mut setup.rotary.axis_letter_override,
                                            Some(c),
                                            format!("{c}-Axis"),
                                        )
                                        .on_hover_text(format!(
                                            "Always emit {c} rotary coordinates in G-code"
                                        ));
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Select rotary axis word (A, B, or C) emitted in posted G-code",
                                );
                            if setup.rotary.axis_letter_override != prev {
                                *mutated_label = Some("Change Rotary Axis Letter");
                            }
                        });

                    f.set_tip(
                        "Angular rollover policy for multi-turn spirals vs. shortest-path indexing",
                    )
                    .combo(
                        "Unwind Mode",
                        &mut setup.rotary.unwind_mode,
                        &RotaryUnwindMode::ALL,
                        RotaryUnwindMode::label,
                        "Change Rotary Unwind Mode",
                    );
                }

                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });
        },
    );

    if !setup.rotary.is_enabled() {
        ui.add_space(4.0);
        inline_banner(
            ui,
            BannerKind::Info,
            "Enable 4th-Axis Rotary above to configure A/B/C centerline kinematics, chuck clearance, polar stock simulation, and 4-axis G-code output.",
        );
        return;
    }

    ui.add_space(5.0);
    let (off0_lbl, off1_lbl) = setup.rotary.axis.offset_axis_labels();
    let off_center_mm = resolved.and_then(Result::ok).and_then(|rs| {
        let aabb = if rs.stock.aabb_wcs().is_valid() {
            rs.stock.aabb_wcs()
        } else if rs.model_aabb_wcs.is_valid() {
            rs.model_aabb_wcs
        } else {
            return None;
        };
        let c = aabb.center();
        let (cv, cw) = match setup.rotary.axis {
            RotaryAxisKind::XAxis => (c.y, c.z),
            RotaryAxisKind::YAxis => (c.x, c.z),
            RotaryAxisKind::ZAxis => (c.x, c.y),
        };
        let rv = setup.rotary.center_offset_wcs[0].value_mm;
        let rw = setup.rotary.center_offset_wcs[1].value_mm;
        Some((cv - rv).hypot(cw - rw))
    });
    section_card(
        ui,
        ("setup_rotary_chuck_card", setup_idx),
        "Centerline, Clearance & Chuck",
        true,
        |ui| {
            if let Some(dist_mm) = off_center_mm
                && dist_mm > 0.05
            {
                inline_banner(
                    ui,
                    BannerKind::Warn,
                    format!(
                        "Stock/model is off the rotary centerline by {} -- click 'Center WCS on Rotary Axis' below to align.",
                        display_unit.format_length(dist_mm),
                    ),
                );
                ui.add_space(4.0);
            }
            inspector_grid(ui, ("setup_rotary_chuck_grid", setup_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("setup_rotary_chuck_form", setup_idx), eval_ctx);
                f.set_tip("Rotary centerline offset in Setup WCS").len(
                    off0_lbl,
                    &mut setup.rotary.center_offset_wcs[0],
                    "Edit Rotary Center Offset",
                );
                f.set_tip("Rotary centerline offset in Setup WCS").len(
                    off1_lbl,
                    &mut setup.rotary.center_offset_wcs[1],
                    "Edit Rotary Center Offset",
                );
                f.set_tip("Radial clearance margin outside cylindrical stock outer radius")
                    .len(
                        "Clearance Margin",
                        &mut setup.rotary.clearance_radial_offset,
                        "Edit Rotary Clearance Offset",
                    );
                f.set_tip("Outer diameter of rotary chuck body / jaws").len(
                    "Chuck Diameter",
                    &mut setup.rotary.chuck_diameter,
                    "Edit Rotary Chuck Diameter",
                );
                f.set_tip("Axial length of rotary chuck body extending past stock end")
                    .len(
                        "Chuck Length",
                        &mut setup.rotary.chuck_length,
                        "Edit Rotary Chuck Length",
                    );
                let prev_end = setup.rotary.chuck_end_positive;
                f.set_tip("Place rotary chuck at the negative or positive end of the stock axis")
                    .row("Chuck Side", |ui| {
                        ui.selectable_value(&mut setup.rotary.chuck_end_positive, false, "-End")
                            .on_hover_text(
                                "Place the rotary chuck at the negative end of the bar stock",
                            );
                        ui.selectable_value(&mut setup.rotary.chuck_end_positive, true, "+End")
                            .on_hover_text(
                                "Place the rotary chuck at the positive end of the bar stock",
                            );
                    });
                if setup.rotary.chuck_end_positive != prev_end {
                    f.mark_changed("Flip Rotary Chuck End");
                }
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });

            if prev_rot_sync.0 != setup.rotary.axis
                || prev_rot_sync.1 != setup.rotary.chuck_end_positive
                || prev_rot_sync.2 != setup.rotary.center_offset_wcs
                || prev_rot_sync.3 != setup.rotary.chuck_diameter
                || prev_rot_sync.4 != setup.rotary.chuck_length
            {
                setup.sync_rotary_fixtures_from_rotary();
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Center WCS on Rotary Axis")
                    .on_hover_text(
                        "Center the two transverse WCS axes on the stock/model centerline and zero transverse WCS & rotary centerline offsets",
                    )
                    .clicked()
                {
                    let axis = setup.rotary.axis;
                    let center_transverse = |anchor: &mut BoxAnchor27| match axis {
                        RotaryAxisKind::XAxis => {
                            anchor.y = AxisAnchor::Center;
                            anchor.z = AxisAnchor::Center;
                        }
                        RotaryAxisKind::YAxis => {
                            anchor.x = AxisAnchor::Center;
                            anchor.z = AxisAnchor::Center;
                        }
                        RotaryAxisKind::ZAxis => {
                            anchor.x = AxisAnchor::Center;
                            anchor.y = AxisAnchor::Center;
                        }
                    };
                    match &mut setup.wcs.origin {
                        WcsOriginMode::StockBoxPoint { anchor }
                        | WcsOriginMode::ModelBoxPoint { anchor } => {
                            center_transverse(anchor);
                        }
                        WcsOriginMode::SelectedCadFeature { .. }
                        | WcsOriginMode::FixtureDatumPin { .. } => {
                            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                                anchor: BoxAnchor27 {
                                    x: AxisAnchor::Center,
                                    y: AxisAnchor::Center,
                                    z: AxisAnchor::Center,
                                },
                            };
                        }
                    }
                    match axis {
                        RotaryAxisKind::XAxis => {
                            setup.wcs.additional_offset_wcs[1] = ParamLength::from_mm(0.0);
                            setup.wcs.additional_offset_wcs[2] = ParamLength::from_mm(0.0);
                        }
                        RotaryAxisKind::YAxis => {
                            setup.wcs.additional_offset_wcs[0] = ParamLength::from_mm(0.0);
                            setup.wcs.additional_offset_wcs[2] = ParamLength::from_mm(0.0);
                        }
                        RotaryAxisKind::ZAxis => {
                            setup.wcs.additional_offset_wcs[0] = ParamLength::from_mm(0.0);
                            setup.wcs.additional_offset_wcs[1] = ParamLength::from_mm(0.0);
                        }
                    }
                    setup.rotary.center_offset_wcs =
                        [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)];
                    setup.sync_rotary_fixtures_from_rotary();
                    *mutated_label = Some("Center WCS on Rotary Axis");
                }

                if ui
                    .button("Align Cylindrical Stock to Rotary Axis")
                    .on_hover_text(
                        "Switch Setup stock to a Relative Cylinder concentric with the configured rotary axis and WCS center",
                    )
                    .clicked()
                {
                    setup.stock = StockConfig::RelativeCylinder {
                        axis: setup.rotary.axis.to_stock_axis(),
                        radial_offset: ParamLength::from_mm(2.0),
                        top_offset: ParamLength::from_mm(2.0),
                        bottom_offset: ParamLength::from_mm(2.0),
                    };
                    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27 {
                            x: AxisAnchor::Center,
                            y: AxisAnchor::Center,
                            z: AxisAnchor::Center,
                        },
                    };
                    *mutated_label = Some("Align Cylindrical Stock to Rotary Axis");
                }

                let default_preset = RotaryFixturePreset::default_for_machine_id(active_machine_id);
                if ui
                    .button("Add 4th-Axis Rotary Fixture...")
                    .on_hover_text(format!(
                        "Add a {} 3D workholding collision fixture synced to this Setup's rotary axis and chuck end",
                        default_preset.label()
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
                        default_preset.short_name().to_string()
                    } else {
                        format!("{} {count}", default_preset.short_name())
                    };
                    let mut body = FixtureBody::default_rotary_module(id, name, default_preset);
                    if let FixtureKind::RotaryModule(rot) = &mut body.kind {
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
                }
            });
        },
    );

    if let Some(Ok(rs)) = resolved
        && let Some(rot) = rs.rotary
    {
        let ax_char = match rot.axis {
            RotaryAxisKind::XAxis => 'X',
            RotaryAxisKind::YAxis => 'Y',
            RotaryAxisKind::ZAxis => 'Z',
        };
        ui.add_space(5.0);
        static_card(ui, Some("Resolved Rotary Envelope"), |ui| {
            ui.monospace(format!(
                "Axis:      {}-Axis ({})",
                rot.axis_letter,
                rot.axis.label()
            ));
            ui.monospace(format!(
                "Stock R:   {}   Clearance R: {}",
                display_unit.format_length(rot.stock_outer_radius_mm),
                display_unit.format_length(rot.clearance_radius_mm)
            ));
            ui.monospace(format!(
                "Axial {ax_char}:   {} .. {}",
                display_unit.format_length(rot.stock_u_min),
                display_unit.format_length(rot.stock_u_max)
            ));
            ui.monospace(format!(
                "Chuck:     {} .. {} (Dia {})",
                display_unit.format_length(rot.chuck_u_min),
                display_unit.format_length(rot.chuck_u_max),
                display_unit.format_length(2.0 * rot.chuck_radius_mm)
            ));
        });
    }
}
