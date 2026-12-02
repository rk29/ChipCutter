//! Unit-aware numeric `DragValue` and optional text primitives for plain `f64` / `Option<String>`
//! fields (`Millimeter` / `Inch` canonical conversion, finiteness guards, and clamping).

use std::fmt::Debug;
use std::hash::Hash;

use chip_math::DisplayUnit;
use egui::Ui;

#[inline]
fn ordered_bounds(a: f64, b: f64) -> (f64, f64) {
    if a <= b { (a, b) } else { (b, a) }
}

fn add_drag_value(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    dv: egui::DragValue<'_>,
    width: f32,
) -> bool {
    ui.push_id(id_salt, |ui| {
        if width > 0.0 {
            ui.add_sized([width, ui.spacing().interact_size.y], dv)
                .changed()
        } else {
            ui.add(dv).changed()
        }
    })
    .inner
}

/// Unit-aware plain `f64` length drag widget stored canonically in millimeters.
///
/// Displays and edits in `unit` (`" mm"` with up to 3 decimals, or `" in"` with up to 4 decimals),
/// guards against non-finite values, clamps to `[min_mm, max_mm]`, and returns `true` if modified.
#[allow(clippy::too_many_arguments)]
pub fn drag_length_mm(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    value_mm: &mut f64,
    unit: DisplayUnit,
    min_mm: f64,
    max_mm: f64,
    speed_mm: f64,
    width: f32,
) -> bool {
    let (lo_mm, hi_mm) = ordered_bounds(min_mm, max_mm);
    let cur_mm = if value_mm.is_finite() {
        value_mm.clamp(lo_mm, hi_mm)
    } else {
        lo_mm
    };
    let mut disp = unit.from_mm(cur_mm);
    let lo_disp = unit.from_mm(lo_mm);
    let hi_disp = unit.from_mm(hi_mm);
    let speed_disp = unit.from_mm(speed_mm.abs()).max(1e-6);
    let max_decimals = match unit {
        DisplayUnit::Millimeter => 3,
        DisplayUnit::Inch => 4,
    };
    let suffix = match unit {
        DisplayUnit::Millimeter => " mm",
        DisplayUnit::Inch => " in",
    };

    let dv = egui::DragValue::new(&mut disp)
        .range(lo_disp..=hi_disp)
        .speed(speed_disp)
        .max_decimals(max_decimals)
        .suffix(suffix);

    if add_drag_value(ui, id_salt, dv, width) && disp.is_finite() {
        let next_mm = unit.to_mm(disp).clamp(lo_mm, hi_mm);
        if (next_mm - *value_mm).abs() > 1e-12 || !value_mm.is_finite() {
            *value_mm = next_mm;
            return true;
        }
    }
    false
}

/// Unit-aware plain `f64` feedrate drag widget stored canonically in `mm/min`.
///
/// Displays and edits in `unit` (`" mm/min"` or `" in/min"`), clamps to
/// `[min_mm_min, max_mm_min]`, and returns `true` if modified.
pub fn drag_feed_mm_min(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    feed_mm_min: &mut f64,
    unit: DisplayUnit,
    min_mm_min: f64,
    max_mm_min: f64,
    width: f32,
) -> bool {
    let (lo_mm, hi_mm) = ordered_bounds(min_mm_min, max_mm_min);
    let cur_mm = if feed_mm_min.is_finite() {
        feed_mm_min.clamp(lo_mm, hi_mm)
    } else {
        lo_mm
    };
    let mut disp = unit.feed_from_mm_min(cur_mm);
    let lo_disp = unit.feed_from_mm_min(lo_mm);
    let hi_disp = unit.feed_from_mm_min(hi_mm);
    let speed_disp = unit.feed_from_mm_min(5.0).max(0.05);
    let max_decimals = match unit {
        DisplayUnit::Millimeter => 1,
        DisplayUnit::Inch => 2,
    };
    let suffix = match unit {
        DisplayUnit::Millimeter => " mm/min",
        DisplayUnit::Inch => " in/min",
    };

    let dv = egui::DragValue::new(&mut disp)
        .range(lo_disp..=hi_disp)
        .speed(speed_disp)
        .max_decimals(max_decimals)
        .suffix(suffix);

    if add_drag_value(ui, id_salt, dv, width) && disp.is_finite() {
        let next_mm = unit.feed_to_mm_min(disp).clamp(lo_mm, hi_mm);
        if (next_mm - *feed_mm_min).abs() > 1e-12 || !feed_mm_min.is_finite() {
            *feed_mm_min = next_mm;
            return true;
        }
    }
    false
}

/// Unit-aware plain `f64` planar area drag widget stored canonically in `mm²`.
///
/// Converts using squared unit scaling (`DisplayUnit::area_from_mm2` / `area_to_mm2`), formats
/// with `" mm²"` or `" in²"`, clamps to `[min_mm2, max_mm2]`, and returns `true` if modified.
pub fn drag_area_mm2(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    area_mm2: &mut f64,
    unit: DisplayUnit,
    min_mm2: f64,
    max_mm2: f64,
    width: f32,
) -> bool {
    let (lo_mm2, hi_mm2) = ordered_bounds(min_mm2, max_mm2);
    let cur_mm2 = if area_mm2.is_finite() {
        area_mm2.clamp(lo_mm2, hi_mm2)
    } else {
        lo_mm2
    };
    let mut disp = unit.area_from_mm2(cur_mm2);
    let lo_disp = unit.area_from_mm2(lo_mm2);
    let hi_disp = unit.area_from_mm2(hi_mm2);
    let speed_disp = match unit {
        DisplayUnit::Millimeter => 1.0,
        DisplayUnit::Inch => 0.005,
    };
    let max_decimals = match unit {
        DisplayUnit::Millimeter => 2,
        DisplayUnit::Inch => 4,
    };
    let suffix = match unit {
        DisplayUnit::Millimeter => " mm²",
        DisplayUnit::Inch => " in²",
    };

    let dv = egui::DragValue::new(&mut disp)
        .range(lo_disp..=hi_disp)
        .speed(speed_disp)
        .max_decimals(max_decimals)
        .suffix(suffix);

    if add_drag_value(ui, id_salt, dv, width) && disp.is_finite() {
        let next_mm2 = unit.area_to_mm2(disp).clamp(lo_mm2, hi_mm2);
        if (next_mm2 - *area_mm2).abs() > 1e-12 || !area_mm2.is_finite() {
            *area_mm2 = next_mm2;
            return true;
        }
    }
    false
}

/// Plain `f64` angular drag widget in degrees (`"°"` suffix), clamped to `[min_deg, max_deg]`.
pub fn drag_angle_deg(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    angle_deg: &mut f64,
    min_deg: f64,
    max_deg: f64,
    speed_deg: f64,
    width: f32,
) -> bool {
    let (lo, hi) = ordered_bounds(min_deg, max_deg);
    let mut disp = if angle_deg.is_finite() {
        angle_deg.clamp(lo, hi)
    } else {
        lo
    };

    let dv = egui::DragValue::new(&mut disp)
        .range(lo..=hi)
        .speed(speed_deg.abs().max(1e-4))
        .max_decimals(2)
        .suffix("°");

    if add_drag_value(ui, id_salt, dv, width) && disp.is_finite() {
        let next = disp.clamp(lo, hi);
        if (next - *angle_deg).abs() > 1e-12 || !angle_deg.is_finite() {
            *angle_deg = next;
            return true;
        }
    }
    false
}

/// Angular drag widget paired with quick `-90°` and `+90°` step buttons.
pub fn drag_angle_deg_with_step90(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    angle_deg: &mut f64,
    min_deg: f64,
    max_deg: f64,
    width: f32,
) -> bool {
    let (lo, hi) = ordered_bounds(min_deg, max_deg);
    let mut changed = false;
    ui.push_id(id_salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if drag_angle_deg(ui, "deg", angle_deg, lo, hi, 1.0, width) {
                changed = true;
            }
            if ui
                .small_button("-90°")
                .on_hover_text("Rotate -90 degrees")
                .clicked()
            {
                let cur = if angle_deg.is_finite() {
                    *angle_deg
                } else {
                    0.0
                };
                let next = (cur - 90.0).clamp(lo, hi);
                if (next - *angle_deg).abs() > 1e-12 {
                    *angle_deg = next;
                    changed = true;
                }
            }
            if ui
                .small_button("+90°")
                .on_hover_text("Rotate +90 degrees")
                .clicked()
            {
                let cur = if angle_deg.is_finite() {
                    *angle_deg
                } else {
                    0.0
                };
                let next = (cur + 90.0).clamp(lo, hi);
                if (next - *angle_deg).abs() > 1e-12 {
                    *angle_deg = next;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Single-line optional text editor that collapses empty or whitespace-only input to `None`.
pub fn optional_text_edit(ui: &mut Ui, value: &mut Option<String>, hint: &str, width: f32) -> bool {
    let mut buf = value.clone().unwrap_or_default();
    let resp = ui.add(
        egui::TextEdit::singleline(&mut buf)
            .hint_text(hint)
            .desired_width(width),
    );
    if resp.changed() {
        let next = if buf.trim().is_empty() {
            None
        } else {
            Some(buf)
        };
        if next != *value {
            *value = next;
            return true;
        }
    } else if resp.lost_focus()
        && let Some(cur) = value.as_ref()
    {
        let trimmed = cur.trim();
        if trimmed.is_empty() {
            *value = None;
            return true;
        } else if trimmed.len() != cur.len() {
            *value = Some(trimmed.to_string());
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn numeric_drags_render_in_mm_and_inch_without_panic_and_preserve_values() {
        let ctx = egui::Context::default();
        for unit in [DisplayUnit::Millimeter, DisplayUnit::Inch] {
            let mut len_mm = 25.4;
            let mut feed_mm_min = 1270.0;
            let mut area_mm2 = 645.16;
            let mut angle_deg = 45.0;
            let mut opt_text = Some("Carbide".to_string());

            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    assert!(!drag_length_mm(
                        ui,
                        ("len", unit as u8),
                        &mut len_mm,
                        unit,
                        0.0,
                        100.0,
                        0.5,
                        80.0,
                    ));
                    assert!(!drag_feed_mm_min(
                        ui,
                        ("feed", unit as u8),
                        &mut feed_mm_min,
                        unit,
                        1.0,
                        10_000.0,
                        80.0,
                    ));
                    assert!(!drag_area_mm2(
                        ui,
                        ("area", unit as u8),
                        &mut area_mm2,
                        unit,
                        0.0,
                        10_000.0,
                        80.0,
                    ));
                    assert!(!drag_angle_deg(
                        ui,
                        ("ang", unit as u8),
                        &mut angle_deg,
                        -360.0,
                        360.0,
                        1.0,
                        72.0,
                    ));
                    assert!(!drag_angle_deg_with_step90(
                        ui,
                        ("ang90", unit as u8),
                        &mut angle_deg,
                        -360.0,
                        360.0,
                        72.0,
                    ));
                    assert!(!optional_text_edit(ui, &mut opt_text, "Vendor", 120.0));
                });
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            assert!((len_mm - 25.4).abs() < 1e-9);
            assert!((feed_mm_min - 1270.0).abs() < 1e-9);
            assert!((area_mm2 - 645.16).abs() < 1e-9);
            assert!((angle_deg - 45.0).abs() < 1e-9);
            assert_eq!(opt_text.as_deref(), Some("Carbide"));
        }
    }

    #[test]
    fn drag_length_mm_converts_and_clamps_in_inch_and_mm_on_keyboard_commit() {
        for (unit, typed_text, expected_mm) in [
            (DisplayUnit::Inch, "2", 50.8),
            (DisplayUnit::Inch, "99", 100.0), // clamped to max_mm = 100
            (DisplayUnit::Millimeter, "12.5", 12.5),
            (DisplayUnit::Millimeter, "-5", 0.0), // clamped to min_mm = 0
        ] {
            let ctx = egui::Context::default();
            let mut val_mm = 25.4;
            let mut widget_rect = Rect::NOTHING;

            // Frame 1: render to locate tight widget rect
            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        drag_length_mm(ui, "len_edit", &mut val_mm, unit, 0.0, 100.0, 0.5, 90.0);
                        widget_rect = ui.min_rect();
                    });
                });
            });
            out.textures_delta.clear();

            // Frame 2: click to enter keyboard edit mode
            let center = widget_rect.center();
            let click_events = vec![
                Event::PointerMoved(center),
                Event::PointerButton {
                    pos: center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: center,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ];
            let mut out = ctx.run_ui(headless_input(click_events), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        drag_length_mm(ui, "len_edit", &mut val_mm, unit, 0.0, 100.0, 0.5, 90.0);
                    });
                });
            });
            out.textures_delta.clear();

            // Frame 3: replace text & press Enter
            let type_events = vec![
                Event::Text(typed_text.to_string()),
                Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ];
            let mut changed = false;
            let mut out = ctx.run_ui(headless_input(type_events), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        changed = drag_length_mm(
                            ui,
                            "len_edit",
                            &mut val_mm,
                            unit,
                            0.0,
                            100.0,
                            0.5,
                            90.0,
                        );
                    });
                });
            });
            out.textures_delta.clear();

            assert!(changed, "expected change for {unit:?} input '{typed_text}'");
            assert!(
                (val_mm - expected_mm).abs() < 1e-4,
                "expected {expected_mm} mm for {unit:?} '{typed_text}', got {val_mm}"
            );
        }
    }

    #[test]
    fn drag_feed_and_area_convert_and_clamp_in_inch_and_mm() {
        for (unit, feed_in, expected_feed_mm, area_in, expected_area_mm2) in [
            (DisplayUnit::Inch, "10", 254.0, "1", 645.16),
            (DisplayUnit::Inch, "500", 5000.0, "100", 2000.0), // clamped to max
            (DisplayUnit::Millimeter, "800", 800.0, "250", 250.0),
        ] {
            let ctx = egui::Context::default();
            let mut feed = 100.0;
            let mut area = 100.0;
            let mut feed_rect = Rect::NOTHING;
            let mut area_rect = Rect::NOTHING;

            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        drag_feed_mm_min(ui, "feed_k", &mut feed, unit, 10.0, 5000.0, 90.0);
                        feed_rect = ui.min_rect();
                    });
                    ui.horizontal(|ui| {
                        drag_area_mm2(ui, "area_k", &mut area, unit, 1.0, 2000.0, 90.0);
                        area_rect = ui.min_rect();
                    });
                });
            });
            out.textures_delta.clear();

            // Edit feed
            let feed_center = feed_rect.center();
            let mut out = ctx.run_ui(
                headless_input(vec![
                    Event::PointerMoved(feed_center),
                    Event::PointerButton {
                        pos: feed_center,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                    Event::PointerButton {
                        pos: feed_center,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ]),
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            drag_feed_mm_min(ui, "feed_k", &mut feed, unit, 10.0, 5000.0, 90.0);
                        });
                        ui.horizontal(|ui| {
                            drag_area_mm2(ui, "area_k", &mut area, unit, 1.0, 2000.0, 90.0);
                        });
                    });
                },
            );
            out.textures_delta.clear();

            let mut out = ctx.run_ui(
                headless_input(vec![
                    Event::Text(feed_in.to_string()),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ]),
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            drag_feed_mm_min(ui, "feed_k", &mut feed, unit, 10.0, 5000.0, 90.0);
                        });
                        ui.horizontal(|ui| {
                            drag_area_mm2(ui, "area_k", &mut area, unit, 1.0, 2000.0, 90.0);
                        });
                    });
                },
            );
            out.textures_delta.clear();
            assert!(
                (feed - expected_feed_mm).abs() < 1e-2,
                "feed mismatch for {unit:?}: got {feed}, expected {expected_feed_mm}"
            );

            // Edit area
            let area_center = area_rect.center();
            let mut out = ctx.run_ui(
                headless_input(vec![
                    Event::PointerMoved(area_center),
                    Event::PointerButton {
                        pos: area_center,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                    Event::PointerButton {
                        pos: area_center,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ]),
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            drag_feed_mm_min(ui, "feed_k", &mut feed, unit, 10.0, 5000.0, 90.0);
                        });
                        ui.horizontal(|ui| {
                            drag_area_mm2(ui, "area_k", &mut area, unit, 1.0, 2000.0, 90.0);
                        });
                    });
                },
            );
            out.textures_delta.clear();

            let mut out = ctx.run_ui(
                headless_input(vec![
                    Event::Text(area_in.to_string()),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ]),
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            drag_feed_mm_min(ui, "feed_k", &mut feed, unit, 10.0, 5000.0, 90.0);
                        });
                        ui.horizontal(|ui| {
                            drag_area_mm2(ui, "area_k", &mut area, unit, 1.0, 2000.0, 90.0);
                        });
                    });
                },
            );
            out.textures_delta.clear();
            assert!(
                (area - expected_area_mm2).abs() < 0.1,
                "area mismatch for {unit:?}: got {area}, expected {expected_area_mm2}"
            );
        }
    }

    #[test]
    fn drag_angle_step90_clamps_and_optional_text_collapses_empty_to_none() {
        let ctx = egui::Context::default();
        let mut angle = 300.0;
        let mut tight_row = Rect::NOTHING;

        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    drag_angle_deg_with_step90(ui, "step90", &mut angle, -360.0, 360.0, 60.0);
                    tight_row = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();

        // Rightmost button in the tight horizontal row is "+90°"
        let plus_pos = Pos2::new(tight_row.right() - 14.0, tight_row.center().y);
        let click = vec![
            Event::PointerMoved(plus_pos),
            Event::PointerButton {
                pos: plus_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: plus_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ];
        let mut changed = false;
        let mut out = ctx.run_ui(headless_input(click), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    changed =
                        drag_angle_deg_with_step90(ui, "step90", &mut angle, -360.0, 360.0, 60.0);
                });
            });
        });
        out.textures_delta.clear();
        assert!(changed);
        assert!((angle - 360.0).abs() < 1e-9);

        // Optional text edit collapsing whitespace to None
        let mut opt = Some("abc".to_string());
        let mut edit_rect = Rect::NOTHING;
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    optional_text_edit(ui, &mut opt, "Optional", 120.0);
                    edit_rect = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();

        // Click, select all, replace with spaces -> None
        let edit_pos = edit_rect.center();
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(edit_pos),
                Event::PointerButton {
                    pos: edit_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: edit_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        optional_text_edit(ui, &mut opt, "Optional", 120.0);
                    });
                });
            },
        );
        out.textures_delta.clear();

        let mut text_changed = false;
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                Event::Text("   ".to_string()),
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        text_changed = optional_text_edit(ui, &mut opt, "Optional", 120.0);
                    });
                });
            },
        );
        out.textures_delta.clear();
        assert!(text_changed);
        assert_eq!(opt, None);
    }
}
