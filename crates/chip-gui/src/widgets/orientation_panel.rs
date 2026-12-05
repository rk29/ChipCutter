//! Shared rigid 3D orientation & placement Inspector widget (`08-ui-viewport.md`, M131).
//!
//! Used by both Setup Inspector **Model Orientation & Placement (This Setup)** (`wcs_tab.rs` /
//! `model_inspector.rs`) and **Stock Orientation & Placement** (`stock_tab.rs`) so both surfaces
//! share an identical two-column `inspector_grid` vocabulary, plain ASCII labels (zero exotic
//! Unicode glyphs), and zero frame-to-frame layout creep.

use std::fmt::Debug;
use std::hash::Hash;

use chip_math::{DVec3, DisplayUnit};
use egui::Ui;

use crate::{
    panels::ViewportPickMode,
    widgets::{
        COMBO_COL_WIDTH, INPUT_COL_WIDTH, drag_length_mm, grid_row, inspector_grid,
        viewport_pick_toggle,
    },
};

/// Principal or custom 3D rotation axis selected in the arbitrary axis/angle row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrientationAxisChoice {
    #[default]
    X,
    Y,
    Z,
    Custom,
}

impl OrientationAxisChoice {
    pub const ALL: [Self; 4] = [Self::X, Self::Y, Self::Z, Self::Custom];

    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "X Axis [1, 0, 0]",
            Self::Y => "Y Axis [0, 1, 0]",
            Self::Z => "Z Axis [0, 0, 1]",
            Self::Custom => "Custom [ax, ay, az]",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Custom => "Custom",
        }
    }

    pub fn resolve_axis(self, custom_axis: [f64; 3]) -> Option<DVec3> {
        let v = match self {
            Self::X => DVec3::X,
            Self::Y => DVec3::Y,
            Self::Z => DVec3::Z,
            Self::Custom => DVec3::from_array(custom_axis),
        };
        if v.is_finite() && v.length_squared() > 1e-12 {
            Some(v.normalize())
        } else {
            None
        }
    }
}

/// Persisted UI-local state for the arbitrary axis + angle controls (stored in `egui` temp memory).
#[derive(Debug, Clone, Copy, PartialEq)]
struct AxisAngleUiState {
    axis_choice: OrientationAxisChoice,
    custom_axis: [f64; 3],
    angle_deg: f64,
}

impl Default for AxisAngleUiState {
    fn default() -> Self {
        Self {
            axis_choice: OrientationAxisChoice::X,
            custom_axis: [0.0, 0.0, 1.0],
            angle_deg: 90.0,
        }
    }
}

/// Optional interactive 3D viewport pick-mode buttons rendered at the top of the orientation panel.
#[derive(Debug, Clone, Copy)]
pub struct OrientationPickButtons<'a> {
    pub face_mode: ViewportPickMode,
    pub face_label: &'a str,
    pub face_active_label: &'a str,
    pub face_tooltip: &'a str,
    pub edge_x_mode: ViewportPickMode,
    pub edge_x_label: &'a str,
    pub edge_x_active_label: &'a str,
    pub edge_x_tooltip: &'a str,
    pub edge_y_mode: Option<ViewportPickMode>,
    pub edge_y_label: &'a str,
    pub edge_y_active_label: &'a str,
    pub edge_y_tooltip: &'a str,
    pub enabled: bool,
}

/// User edit emitted by [`render_orientation_panel`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OrientationPanelEdit {
    /// No edit occurred on this frame.
    None,
    /// User clicked `Apply` or a `-90` / `+90` / `180` quick-step button for the selected axis.
    ApplyAxisAngle { axis: DVec3, angle_deg: f64 },
    /// User edited one of the direct Euler `Rotate X` / `Rotate Y` / `Rotate Z` fields.
    EulerChanged { rotate_deg: [f64; 3] },
    /// User edited one of the explicit `Move X` / `Move Y` / `Move Z` translation fields.
    TranslateChanged { translate_mm: [f64; 3] },
    /// User clicked the Reset button.
    Reset,
}

/// Configuration for [`render_orientation_panel`].
pub struct OrientationPanelParams<'a> {
    pub rotate_deg: [f64; 3],
    pub translate_mm: [f64; 3],
    pub display_unit: DisplayUnit,
    pub is_identity: bool,
    /// When `false`, hides the `Move X` / `Move Y` / `Move Z` rows (used by Stock Orientation
    /// when `translate_mm` is zero so `Stock Offsets` remains the single positioning surface).
    pub show_translation: bool,
    pub reset_label: &'a str,
    pub reset_tooltip: &'a str,
    pub pick_buttons: Option<OrientationPickButtons<'a>>,
}

/// Plain-ASCII degree drag widget (avoids non-ASCII glyphs) clamped to `[-360.0, 360.0]`.
fn drag_deg_ascii(ui: &mut Ui, id_salt: impl Hash + Debug, val: &mut f64, speed: f64) -> bool {
    let mut disp = if val.is_finite() {
        val.clamp(-360.0, 360.0)
    } else {
        0.0
    };
    let changed = ui
        .push_id(id_salt, |ui| {
            ui.add_sized(
                [INPUT_COL_WIDTH, ui.spacing().interact_size.y],
                egui::DragValue::new(&mut disp)
                    .range(-360.0..=360.0)
                    .speed(speed.abs().max(1e-4))
                    .max_decimals(2)
                    .suffix(" deg"),
            )
            .changed()
        })
        .inner;
    if changed && disp.is_finite() {
        let next = disp.clamp(-360.0, 360.0);
        if (next - *val).abs() > 1e-12 || !val.is_finite() {
            *val = next;
            return true;
        }
    }
    false
}

/// Renders the shared two-column rigid orientation & placement widget inside an already-open
/// `section_card` (or any parent `Ui`).
///
/// Uses plain ASCII labels only (zero exotic Unicode glyphs) and bounded widths inside
/// `inspector_grid` so frame-to-frame layout stays strictly drift-free.
pub fn render_orientation_panel(
    ui: &mut Ui,
    id_salt: impl Hash + Debug + Copy,
    params: OrientationPanelParams<'_>,
    pick_mode: Option<&mut ViewportPickMode>,
) -> OrientationPanelEdit {
    let mut edit = OrientationPanelEdit::None;

    // Optional interactive 3D viewport face/edge pick toggles.
    if let (Some(picks), Some(pm)) = (params.pick_buttons, pick_mode) {
        ui.add_enabled_ui(picks.enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                viewport_pick_toggle(
                    ui,
                    pm,
                    picks.face_mode,
                    picks.face_label,
                    picks.face_active_label,
                    picks.face_tooltip,
                );
                viewport_pick_toggle(
                    ui,
                    pm,
                    picks.edge_x_mode,
                    picks.edge_x_label,
                    picks.edge_x_active_label,
                    picks.edge_x_tooltip,
                );
                if let Some(edge_y_mode) = picks.edge_y_mode {
                    viewport_pick_toggle(
                        ui,
                        pm,
                        edge_y_mode,
                        picks.edge_y_label,
                        picks.edge_y_active_label,
                        picks.edge_y_tooltip,
                    );
                }
            });
        });
        ui.add_space(4.0);
    }

    let state_id = ui.make_persistent_id((id_salt, "axis_angle_state"));
    let mut aa_state = ui
        .data_mut(|d| d.get_temp::<AxisAngleUiState>(state_id))
        .unwrap_or_default();

    let mut euler = params.rotate_deg;
    let mut translate = params.translate_mm;
    let mut euler_changed = false;
    let mut translate_changed = false;

    inspector_grid(ui, (id_salt, "orient_panel_grid"), |ui| {
        // 1. Arbitrary rotation axis selector
        grid_row(
            ui,
            "Rotation Axis",
            Some(
                "Choose a principal axis (X, Y, Z) or enter a custom 3D direction vector [ax, ay, az]",
            ),
            |ui| {
                egui::ComboBox::from_id_salt((id_salt, "axis_choice_cb"))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(aa_state.axis_choice.label())
                    .show_ui(ui, |ui| {
                        for choice in OrientationAxisChoice::ALL {
                            ui.selectable_value(&mut aa_state.axis_choice, choice, choice.label());
                        }
                    })
                    .response
                    .on_hover_text("Axis used by Apply Rotation and -90 / +90 / 180 quick buttons");
            },
        );

        // 1b. Custom 3D axis inputs when Custom is selected
        if aa_state.axis_choice == OrientationAxisChoice::Custom {
            grid_row(
                ui,
                "Custom Axis",
                Some("Non-zero 3D rotation direction vector [ax, ay, az]"),
                |ui| {
                    for (idx, pfx) in [(0, "X:"), (1, "Y:"), (2, "Z:")] {
                        let mut c = if aa_state.custom_axis[idx].is_finite() {
                            aa_state.custom_axis[idx]
                        } else {
                            0.0
                        };
                        let resp = ui.push_id((id_salt, "custom_ax", idx), |ui| {
                            ui.add_sized(
                                [46.0, ui.spacing().interact_size.y],
                                egui::DragValue::new(&mut c)
                                    .range(-100.0..=100.0)
                                    .speed(0.05)
                                    .max_decimals(3)
                                    .prefix(pfx),
                            )
                        });
                        if resp.inner.changed() && c.is_finite() {
                            aa_state.custom_axis[idx] = c;
                        }
                    }
                },
            );
        }

        let resolved_axis = aa_state.axis_choice.resolve_axis(aa_state.custom_axis);
        let axis_valid = resolved_axis.is_some();
        let axis_short = aa_state.axis_choice.short_label();

        // 2. Arbitrary angle input + Apply button
        grid_row(
            ui,
            "Axis Angle",
            Some("Incremental rotation angle around the selected axis (supports negative angles)"),
            |ui| {
                let _ = drag_deg_ascii(
                    ui,
                    (id_salt, "axis_angle_deg"),
                    &mut aa_state.angle_deg,
                    1.0,
                );
                let apply_tip = if axis_valid {
                    format!(
                        "Rotate by {:.2} deg around {} axis without gimbal lock",
                        aa_state.angle_deg, axis_short
                    )
                } else {
                    "Enter a non-zero custom axis vector [ax, ay, az]".to_string()
                };
                if ui
                    .add_enabled(
                        axis_valid && aa_state.angle_deg.is_finite(),
                        egui::Button::new("Apply").small(),
                    )
                    .on_hover_text(apply_tip)
                    .clicked()
                    && let Some(axis) = resolved_axis
                {
                    edit = OrientationPanelEdit::ApplyAxisAngle {
                        axis,
                        angle_deg: aa_state.angle_deg,
                    };
                }
            },
        );

        // 3. Quick-increment rotation chips (-90 / +90 / 180)
        grid_row(
            ui,
            "Quick Rotate",
            Some("Apply an exact -90, +90, or 180 deg rotation around the selected axis"),
            |ui| {
                ui.add_enabled_ui(axis_valid, |ui| {
                    for (lbl, delta_deg) in [("-90", -90.0), ("+90", 90.0), ("180", 180.0)] {
                        if ui
                            .small_button(lbl)
                            .on_hover_text(format!("Rotate {lbl} deg around {axis_short} axis"))
                            .clicked()
                            && let Some(axis) = resolved_axis
                        {
                            edit = OrientationPanelEdit::ApplyAxisAngle {
                                axis,
                                angle_deg: delta_deg,
                            };
                        }
                    }
                });
            },
        );

        // 4. Direct Euler Rx / Ry / Rz
        for (axis_idx, lbl) in [(0, "Rotate X"), (1, "Rotate Y"), (2, "Rotate Z")] {
            grid_row(
                ui,
                lbl,
                Some("Direct intrinsic XYZ Euler rotation angle in degrees (Rz * Ry * Rx)"),
                |ui| {
                    if drag_deg_ascii(ui, (id_salt, "euler", axis_idx), &mut euler[axis_idx], 0.5) {
                        euler_changed = true;
                    }
                },
            );
        }

        // 5. Explicit Move X / Y / Z (optional)
        if params.show_translation {
            for (axis_idx, lbl) in [(0, "Move X"), (1, "Move Y"), (2, "Move Z")] {
                grid_row(
                    ui,
                    lbl,
                    Some("Explicit linear translation offset in active display units"),
                    |ui| {
                        if drag_length_mm(
                            ui,
                            (id_salt, "move", axis_idx),
                            &mut translate[axis_idx],
                            params.display_unit,
                            -100_000.0,
                            100_000.0,
                            0.5,
                            INPUT_COL_WIDTH,
                        ) {
                            translate_changed = true;
                        }
                    },
                );
            }
        }
    });

    ui.data_mut(|d| d.insert_temp(state_id, aa_state));

    ui.add_space(4.0);
    if ui
        .add_enabled(
            !params.is_identity,
            egui::Button::new(params.reset_label).small(),
        )
        .on_hover_text(params.reset_tooltip)
        .clicked()
    {
        edit = OrientationPanelEdit::Reset;
    }

    if matches!(edit, OrientationPanelEdit::None) {
        if euler_changed {
            edit = OrientationPanelEdit::EulerChanged { rotate_deg: euler };
        } else if translate_changed {
            edit = OrientationPanelEdit::TranslateChanged {
                translate_mm: translate,
            };
        }
    }

    edit
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn find_text_center(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_center(s, needle)),
            _ => None,
        }
    }

    fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, out);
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

    #[test]
    fn orientation_panel_quick_rotate_reset_and_zero_exotic_unicode() {
        const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
        let ctx = egui::Context::default();
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let run = |events: Vec<egui::Event>,
                   rotate_deg: [f64; 3],
                   translate_mm: [f64; 3],
                   is_identity: bool,
                   pm: &mut ViewportPickMode| {
            let mut edit = OrientationPanelEdit::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(380.0, 520.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        edit = render_orientation_panel(
                            ui,
                            "test_orient_panel",
                            OrientationPanelParams {
                                rotate_deg,
                                translate_mm,
                                display_unit: DisplayUnit::Millimeter,
                                is_identity,
                                show_translation: true,
                                reset_label: "Reset Orientation & Placement",
                                reset_tooltip: "Reset to identity",
                                pick_buttons: Some(OrientationPickButtons {
                                    face_mode: ViewportPickMode::PickSetupLayFlatFace {
                                        setup_idx: 0,
                                    },
                                    face_label: "Lay Flat on Face...",
                                    face_active_label: "Picking Face...",
                                    face_tooltip: "Pick face",
                                    edge_x_mode: ViewportPickMode::PickSetupAlignEdge {
                                        setup_idx: 0,
                                        target_axis: crate::panels::AlignEdgeTarget::PosX,
                                    },
                                    edge_x_label: "Align Edge -> +X...",
                                    edge_x_active_label: "Picking +X Edge...",
                                    edge_x_tooltip: "Pick edge",
                                    edge_y_mode: None,
                                    edge_y_label: "",
                                    edge_y_active_label: "",
                                    edge_y_tooltip: "",
                                    enabled: true,
                                }),
                            },
                            Some(pm),
                        );
                    });
                },
            );
            out.textures_delta.clear();
            (out.shapes, edit)
        };

        // Prime layout and check ASCII-only glyphs.
        let _ = run(vec![], [0.0; 3], [0.0; 3], true, &mut pick_mode);
        let (shapes, _) = run(
            vec![],
            [15.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            false,
            &mut pick_mode,
        );
        let mut texts = Vec::new();
        collect_texts(&shapes, &mut texts);
        for txt in &texts {
            for ch in BANNED {
                assert!(
                    !txt.contains(ch),
                    "orientation_panel rendered banned glyph '{ch}' in '{txt}'"
                );
            }
        }

        // Click +90 quick rotate -> emits ApplyAxisAngle(+90 around default X axis).
        let plus90 = shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "+90"))
            .expect("+90 button must render");
        let (_, edit) = run(
            click_at(plus90),
            [15.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            false,
            &mut pick_mode,
        );
        assert_eq!(
            edit,
            OrientationPanelEdit::ApplyAxisAngle {
                axis: DVec3::X,
                angle_deg: 90.0
            }
        );

        // Click Reset -> emits Reset.
        let reset_pt = shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Reset Orientation & Placement"))
            .expect("Reset button must render");
        let (_, edit_reset) = run(
            click_at(reset_pt),
            [15.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            false,
            &mut pick_mode,
        );
        assert_eq!(edit_reset, OrientationPanelEdit::Reset);
    }
}
