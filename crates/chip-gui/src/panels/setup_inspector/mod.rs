mod fixture_plate_editor;
mod fixtures_tab;
mod heights_tab;
mod rotary_tab;
mod stock_tab;
mod wcs_tab;

use std::fmt::Debug;
use std::hash::Hash;
use std::path::Path;

use chip_cad::{BodyId, CadDocument};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixtureBody, ResolvedFixtureSolid, ResolvedSetup, RotaryConfig, Setup,
    SetupHeights, SetupModelTransform, StockConfig, StockTransform, WcsConfig, WorkOffsetSlot,
};
use chip_machines::MachineDefinition;
use chip_math::EvalContext;
use chip_post::{PostProfileSource, load_available_post_profiles};
use chip_project::{ModelEntry, ProjectDocument, UndoHistory};

use crate::{
    panels::{SetupTab, ViewportPickMode},
    widgets::{
        BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, active_pick_banner, empty_inspector_notice,
        grid_row, inline_banner, inspector_grid, inspector_scroll_area, inspector_tab_bar,
        section_card, static_card,
    },
};

use self::{
    fixtures_tab::{FixturesTabCtx, show_fixtures_tab},
    heights_tab::{HeightsTabCtx, show_heights_tab},
    rotary_tab::show_rotary_tab,
    stock_tab::{StockTabView, show_stock_tab},
    wcs_tab::{WcsTabCtx, show_wcs_tab},
};

/// Live rapid-avoidance and collision summary shown inside the `[Fixtures]` Setup tab (`M61`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FixtureSafetySummary {
    pub rapid_lifts_inserted: usize,
    pub max_lifted_z_wcs: f64,
    pub colliding_fixture_count: usize,
}

/// Context passed to [`show_setup_inspector`].
pub struct SetupInspectorCtx<'a> {
    pub project: &'a mut ProjectDocument,
    pub setup_idx: usize,
    pub history: &'a mut UndoHistory,
    pub project_dir: Option<&'a Path>,
    pub cad_doc: Option<&'a CadDocument>,
    pub resolved: Option<Result<&'a ResolvedSetup, &'a str>>,
    pub resolved_fixtures: &'a [ResolvedFixtureSolid],
    pub fixture_safety: FixtureSafetySummary,
    pub tab: &'a mut SetupTab,
    pub pick_mode: &'a mut ViewportPickMode,
    pub selected_fixture_idx: &'a mut Option<usize>,
    pub show_fixtures: &'a mut bool,
    pub show_27pt_dots: &'a mut bool,
    pub show_z_planes: &'a mut bool,
    pub machines: &'a [MachineDefinition],
    pub open_machine_manager: &'a mut bool,
    pub open_post_inspector: &'a mut Option<String>,
    pub machine_changed: &'a mut bool,
    pub switch_machine_id: &'a mut Option<String>,
    pub import_fixture_requested: &'a mut bool,
    pub open_flip_jig_wizard: &'a mut bool,
    pub open_fixture_plate_wizard: &'a mut bool,
    pub open_soft_jaw_wizard: &'a mut bool,
}

/// Lightweight pre-edit snapshot of only the Setup's header & WCS/Stock/Fixtures/Post/Heights
/// fields (never cloning `project.tools` or `setup.operations` on idle 60 FPS frames!).
struct SetupParamsSnapshot {
    name: String,
    target_bodies: Vec<BodyId>,
    model_transform: SetupModelTransform,
    wcs_slot: WorkOffsetSlot,
    post_profile: String,
    wcs: WcsConfig,
    stock: StockConfig,
    stock_transform: StockTransform,
    carryover_from_setup_id: Option<String>,
    rotary: RotaryConfig,
    heights: SetupHeights,
    fixtures: Vec<FixtureBody>,
    auto_avoid_fixtures_on_rapids: bool,
    emit_probe_datum_macro: bool,
}

impl SetupParamsSnapshot {
    fn capture(setup: &Setup) -> Self {
        Self {
            name: setup.name.clone(),
            target_bodies: setup.target_bodies.clone(),
            model_transform: setup.model_transform,
            wcs_slot: setup.wcs_slot,
            post_profile: setup.post_profile.clone(),
            wcs: setup.wcs.clone(),
            stock: setup.stock.clone(),
            stock_transform: setup.stock_transform,
            carryover_from_setup_id: setup.carryover_from_setup_id.clone(),
            rotary: setup.rotary.clone(),
            heights: setup.heights.clone(),
            fixtures: setup.fixtures.clone(),
            auto_avoid_fixtures_on_rapids: setup.auto_avoid_fixtures_on_rapids,
            emit_probe_datum_macro: setup.emit_probe_datum_macro,
        }
    }

    fn restore_into(self, setup: &mut Setup) {
        setup.name = self.name;
        setup.target_bodies = self.target_bodies;
        setup.model_transform = self.model_transform;
        setup.wcs_slot = self.wcs_slot;
        setup.post_profile = self.post_profile;
        setup.wcs = self.wcs;
        setup.stock = self.stock;
        setup.stock_transform = self.stock_transform;
        setup.carryover_from_setup_id = self.carryover_from_setup_id;
        setup.rotary = self.rotary;
        setup.heights = self.heights;
        setup.fixtures = self.fixtures;
        setup.auto_avoid_fixtures_on_rapids = self.auto_avoid_fixtures_on_rapids;
        setup.emit_probe_datum_macro = self.emit_probe_datum_macro;
    }
}

/// Renders the tabbed **Setup Inspector** (`[WCS & Post]`, `[Stock]`, `[Fixtures]`, `[4th Axis]`, `[Heights]`).
pub fn show_setup_inspector(ui: &mut egui::Ui, ctx: SetupInspectorCtx<'_>) -> bool {
    let SetupInspectorCtx {
        project,
        setup_idx,
        history,
        project_dir,
        cad_doc,
        resolved,
        resolved_fixtures,
        fixture_safety,
        tab,
        pick_mode,
        selected_fixture_idx,
        show_fixtures,
        show_27pt_dots,
        show_z_planes,
        machines,
        open_machine_manager,
        open_post_inspector,
        machine_changed,
        switch_machine_id,
        import_fixture_requested,
        open_flip_jig_wizard,
        open_fixture_plate_wizard,
        open_soft_jaw_wizard,
    } = ctx;

    if setup_idx >= project.setups.len() {
        empty_inspector_notice(ui, "No Setup selected.");
        return false;
    }

    let display_unit = project.display_units;
    let mut align_camera_requested = false;
    let pre_setup = SetupParamsSnapshot::capture(&project.setups[setup_idx]);
    let mut mutated_label: Option<&'static str> = None;

    static_card(ui, None, |ui| {
        let setup = &mut project.setups[setup_idx];
        inspector_grid(ui, ("setup_hdr_grid", setup_idx), |ui| {
            grid_row(
                ui,
                "Setup Name",
                Some("Clamping setup title emitted in G-code headers"),
                |ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut setup.name).desired_width(INPUT_COL_WIDTH),
                    );
                    if resp.lost_focus() && setup.name != pre_setup.name {
                        mutated_label = Some("Rename Setup");
                    }
                    let tip = "Align viewport camera to this Setup's +Z axis";
                    if ui.small_button("Align Top").on_hover_text(tip).clicked() {
                        align_camera_requested = true;
                    }
                },
            );
            render_work_offset_row(
                ui,
                ("wcs_slot_hdr_cb", setup_idx),
                &mut setup.wcs_slot,
                &mut mutated_label,
            );
        });

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);
        let fix_count = setup.fixtures.len();
        let fix_lbl = if fix_count > 0 {
            format!("Fixtures ({fix_count})")
        } else {
            "Fixtures".to_string()
        };
        inspector_tab_bar(
            ui,
            tab,
            &[
                (SetupTab::Wcs, "WCS & Post"),
                (SetupTab::Stock, "Stock"),
                (SetupTab::Fixtures, fix_lbl.as_str()),
                (SetupTab::Rotary, "4th Axis"),
                (SetupTab::Heights, "Heights"),
            ],
        );
    });

    let eval_ctx = match resolved {
        Some(Ok(rs)) => rs.eval_context(display_unit),
        _ => EvalContext::new(display_unit),
    };

    inspector_scroll_area(
        ui,
        ("setup_inspector_scroll", setup_idx, *tab as u8),
        |ui| {
            if let Some(Err(err_msg)) = &resolved {
                inline_banner(ui, BannerKind::Error, *err_msg);
                ui.add_space(5.0);
            }
            active_pick_banner(ui, pick_mode, |m| is_setup_wcs_pick_mode(*m, setup_idx));

            if *tab == SetupTab::Wcs && !machines.is_empty() {
                let current_mid = project.effective_machine_id().to_string();
                let current_machine = machines
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(&current_mid))
                    .or_else(|| machines.first());
                let mut picked_machine: Option<String> = None;
                let mut apply_defaults_clicked = false;
                section_card(
                    ui,
                    ("setup_machine_card", setup_idx),
                    "Target CNC Machine",
                    true,
                    |ui| {
                        inspector_grid(ui, ("setup_machine_grid", setup_idx), |ui| {
                            grid_row(
                                ui,
                                "Machine",
                                Some(
                                    "Target CNC machine envelope, spindle limits, kinematics, & tool set",
                                ),
                                |ui| {
                                    let label = current_machine
                                        .map_or(current_mid.as_str(), |m| m.name.as_str());
                                    egui::ComboBox::from_id_salt(("setup_machine_cb", setup_idx))
                                    .width(COMBO_COL_WIDTH)
                                    .truncate()
                                    .selected_text(label)
                                    .show_ui(ui, |ui| {
                                        for m in machines {
                                            let tag = if m.is_builtin {
                                                "[Built-In]"
                                            } else {
                                                "[Custom]"
                                            };
                                            if ui
                                                .selectable_label(
                                                    m.id.eq_ignore_ascii_case(&current_mid),
                                                    format!("{} {}", m.name, tag),
                                                )
                                                .clicked()
                                            {
                                                picked_machine = Some(m.id.clone());
                                            }
                                        }
                                    })
                                    .response
                                    .on_hover_text(
                                        "Select target CNC machine profile (travel limits, RPM range, kinematics, and machine tool set)",
                                    );
                                },
                            );
                        });
                        if let Some(m) = current_machine {
                            ui.small(format!(
                                "Travel {:.0}×{:.0}×{:.0} mm | {:.0}–{:.0} RPM | {} tools | Post: {}",
                                m.travel_mm.x_mm,
                                m.travel_mm.y_mm,
                                m.travel_mm.z_mm,
                                m.spindle.min_rpm,
                                m.spindle.max_rpm,
                                m.tools.len(),
                                m.default_post_profile
                            ));
                        }
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("Apply Defaults")
                                .on_hover_text(
                                    "Apply this machine's default post-processor and 4th-axis chuck dimensions to setups",
                                )
                                .clicked()
                            {
                                apply_defaults_clicked = true;
                            }
                            if ui
                                .small_button("Manage Machines…")
                                .on_hover_text(
                                    "Open Machine Manager to inspect, clone, export, or import .machine.toml profiles",
                                )
                                .clicked()
                            {
                                *open_machine_manager = true;
                            }
                        });
                    },
                );

                if let Some(new_mid) = picked_machine {
                    if !new_mid.eq_ignore_ascii_case(&current_mid) {
                        *switch_machine_id = Some(new_mid);
                    }
                } else if apply_defaults_clicked && let Some(m) = current_machine {
                    history.record_before_edit("Apply Machine Defaults", None, project);
                    project.apply_machine_defaults(m, true);
                    *machine_changed = true;
                }
            }

            let fixture_models: Vec<ModelEntry> = if *tab == SetupTab::Fixtures {
                project.fixture_models().cloned().collect()
            } else {
                Vec::new()
            };
            let preceding_setups: Vec<(String, String, bool)> =
                if *tab == SetupTab::Stock && setup_idx > 0 {
                    project.setups[..setup_idx]
                        .iter()
                        .map(|s| {
                            let all_clean = s.operations.iter().all(|o| {
                                o.suppressed || o.runtime_status == chip_cam::OperationStatus::Clean
                            });
                            (s.id.clone(), s.name.clone(), all_clean)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
            let active_machine_id = project.effective_machine_id().to_string();
            let setup = &mut project.setups[setup_idx];
            match *tab {
                SetupTab::Wcs => show_wcs_tab(
                    ui,
                    WcsTabCtx {
                        setup,
                        setup_idx,
                        project_dir,
                        cad_doc,
                        eval_ctx: &eval_ctx,
                        display_unit,
                        resolved,
                        pick_mode,
                        show_27pt_dots,
                        open_post_inspector,
                        mutated_label: &mut mutated_label,
                    },
                ),
                SetupTab::Stock => show_stock_tab(
                    ui,
                    setup,
                    StockTabView {
                        setup_idx,
                        is_pure_2d: cad_doc.is_none(),
                        eval_ctx: &eval_ctx,
                        display_unit,
                        resolved,
                        preceding_setups: &preceding_setups,
                    },
                    pick_mode,
                    &mut mutated_label,
                ),
                SetupTab::Fixtures => show_fixtures_tab(
                    ui,
                    FixturesTabCtx {
                        setup,
                        setup_idx,
                        fixture_models: &fixture_models,
                        eval_ctx: &eval_ctx,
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
                        mutated_label: &mut mutated_label,
                    },
                ),
                SetupTab::Rotary => show_rotary_tab(
                    ui,
                    setup,
                    setup_idx,
                    &active_machine_id,
                    &eval_ctx,
                    display_unit,
                    resolved,
                    selected_fixture_idx,
                    show_fixtures,
                    &mut mutated_label,
                ),
                SetupTab::Heights => show_heights_tab(
                    ui,
                    HeightsTabCtx {
                        setup,
                        setup_idx,
                        eval_ctx: &eval_ctx,
                        display_unit,
                        resolved,
                        show_z_planes,
                        mutated_label: &mut mutated_label,
                    },
                ),
            }
        },
    );

    if let Some(action) = mutated_label {
        let post_only = action == "Change Post Profile" || action == "Rename Setup";
        let pose_or_stock_changed = project.setups[setup_idx].model_transform
            != pre_setup.model_transform
            || project.setups[setup_idx].stock_transform != pre_setup.stock_transform;
        let mut pre_doc = project.clone();
        pre_setup.restore_into(&mut pre_doc.setups[setup_idx]);
        history.record_before_edit(action, None, &pre_doc);
        if !post_only {
            for op in &mut project.setups[setup_idx].operations {
                op.mark_dirty();
            }
            if pose_or_stock_changed {
                let mt = project.setups[setup_idx].model_transform;
                let st = project.setups[setup_idx].stock_transform;
                project.apply_setup_model_transform(setup_idx, mt);
                project.apply_setup_stock_transform(setup_idx, st);
            }
        }
    }

    align_camera_requested
}

pub(super) fn render_work_offset_row(
    ui: &mut egui::Ui,
    id_salt: impl Hash + Debug,
    wcs_slot: &mut WorkOffsetSlot,
    mutated_label: &mut Option<&'static str>,
) {
    grid_row(
        ui,
        "Work Offset",
        Some("Controller work coordinate slot (G54..G59.3)"),
        |ui| {
            egui::ComboBox::from_id_salt(id_salt)
                .width(COMBO_COL_WIDTH)
                .truncate()
                .selected_text(wcs_slot.label())
                .show_ui(ui, |ui| {
                    for slot in WorkOffsetSlot::ALL {
                        if ui
                            .selectable_value(wcs_slot, slot, slot.label())
                            .on_hover_text(format!("Use CNC work offset {}", slot.label()))
                            .changed()
                        {
                            *mutated_label = Some("Change Work Offset Slot");
                        }
                    }
                })
                .response
                .on_hover_text("Select CNC controller work coordinate offset (G54..G59.3)");
        },
    );
}

pub(super) fn is_setup_wcs_pick_mode(mode: ViewportPickMode, setup_idx: usize) -> bool {
    matches!(
        mode,
        ViewportPickMode::SetupWcsZ { setup_idx: s }
            | ViewportPickMode::SetupWcsX { setup_idx: s }
            | ViewportPickMode::SetupWcsXyPlane { setup_idx: s }
            | ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: s }
            | ViewportPickMode::SetupWcsOriginFeature { setup_idx: s }
            | ViewportPickMode::PickSetupLayFlatFace { setup_idx: s }
            | ViewportPickMode::PickSetupAlignEdge { setup_idx: s, .. }
            | ViewportPickMode::PickStockAlignFace { setup_idx: s }
            | ViewportPickMode::PickStockAlignEdge { setup_idx: s, .. }
            if s == setup_idx
    )
}

pub(super) fn render_post_body(
    ui: &mut egui::Ui,
    setup: &mut Setup,
    setup_idx: usize,
    project_dir: Option<&Path>,
    open_post_inspector: &mut Option<String>,
    mutated_label: &mut Option<&'static str>,
) {
    let available_posts = load_available_post_profiles(project_dir);
    let active_prof = available_posts
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile));
    let selected_lbl = match active_prof {
        Some(p) if p.is_builtin => p.name.clone(),
        Some(p) => format!("{} [Custom]", p.name),
        None => post_profile_short_label(&setup.post_profile).to_string(),
    };

    inspector_grid(ui, ("setup_post_grid", setup_idx), |ui| {
        grid_row(
            ui,
            "Post Profile",
            Some("Target CNC controller dialect (.post.toml)"),
            |ui| {
                egui::ComboBox::from_id_salt(("setup_post_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(selected_lbl)
                    .show_ui(ui, |ui| {
                        for prof in &available_posts {
                            let lbl = if prof.is_builtin {
                                format!("{} ({})", prof.name, prof.id)
                            } else {
                                format!("{} ({}) [Custom]", prof.name, prof.id)
                            };
                            let tip = match prof.source {
                                PostProfileSource::BuiltIn => {
                                    "Select this built-in CNC controller post-processor dialect"
                                }
                                PostProfileSource::UserConfig => {
                                    "Select this custom post-processor profile from user configuration"
                                }
                                PostProfileSource::ProjectOrBundle => {
                                    "Select this custom post-processor profile bundled with the project"
                                }
                                PostProfileSource::ExplicitFile => {
                                    "Select this custom post-processor profile loaded from disk"
                                }
                            };
                            if ui
                                .selectable_value(&mut setup.post_profile, prof.id.clone(), lbl)
                                .on_hover_text(tip)
                                .changed()
                            {
                                *mutated_label = Some("Change Post Profile");
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Choose the CNC controller G-code post-processor profile for this Setup (built-in or custom .post.toml)",
                    );
            },
        );
    });

    ui.add_space(3.0);
    if ui
        .small_button("Inspect / Customize Post...")
        .on_hover_text(
            "Open the Post Profile Inspector / Customizer to view built-in dialect settings or clone to a custom .post.toml",
        )
        .clicked()
    {
        *open_post_inspector = Some(setup.post_profile.clone());
    }

    ui.add_space(4.0);
    let active_prof = available_posts
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&setup.post_profile));
    let extended_slot = matches!(
        setup.wcs_slot,
        WorkOffsetSlot::G59_1 | WorkOffsetSlot::G59_2 | WorkOffsetSlot::G59_3
    );
    let blocks_extended_wcs =
        active_prof.map_or(setup.post_profile == "grbl", |p| !p.allow_extended_wcs);
    if extended_slot && blocks_extended_wcs {
        inline_banner(
            ui,
            BannerKind::Warn,
            "Standard GRBL 1.1 only supports G54-G59; switch to grblHAL or LinuxCNC for G59.1-G59.3.",
        );
    } else if let Some(prof) = active_prof
        && prof.source == PostProfileSource::ProjectOrBundle
    {
        inline_banner(
            ui,
            BannerKind::Warn,
            format!(
                "[Custom] Project post profile '{}' loaded from project directory - review G-code before machining.",
                prof.id
            ),
        );
    } else if let Some(prof) = active_prof
        && !prof.is_builtin
        && !prof.description.trim().is_empty()
    {
        inline_banner(
            ui,
            BannerKind::Info,
            format!("[Custom] {}", prof.description.trim()),
        );
    } else {
        inline_banner(
            ui,
            BannerKind::Info,
            post_profile_summary(&setup.post_profile),
        );
    }
}

fn post_profile_short_label(profile_id: &str) -> &str {
    match profile_id {
        "grbl" => "GRBL 1.1 / FluidNC",
        "grblhal_atc" => "grblHAL / FluidNC ATC",
        "linuxcnc" => "LinuxCNC (RS274NGC)",
        other => other,
    }
}

fn post_profile_summary(profile_id: &str) -> &'static str {
    match profile_id {
        "grbl" => {
            "Splits multi-tool jobs into separate .nc files; <=80 chars/line, expanded peck cycles."
        }
        "grblhal_atc" => {
            "Single .nc program with M6 tool-setter macro changes and expanded drill cycles."
        }
        "linuxcnc" => {
            "RS274NGC (.ngc) with T# M6, G43 H# length offsets, G64 blending, and canned cycles."
        }
        _ => "Custom TOML post-processor profile configured for this Setup.",
    }
}

pub(super) fn show_27pt_xy_matrix(ui: &mut egui::Ui, anchor: &mut BoxAnchor27) -> bool {
    let mut changed = false;
    let tok = crate::theme::ThemeTokens::from_ui(ui);
    egui::Grid::new(ui.scope_id().with("box_anchor_3x3_xy"))
        .spacing([4.0, 3.0])
        .min_col_width(24.0)
        .show(ui, |ui| {
            for (row_lbl, y_name, y_code, y_a) in [
                ("Back +Y", "Back (+Y)", "B", AxisAnchor::Max),
                ("Mid Y", "Center Y", "M", AxisAnchor::Center),
                ("Front -Y", "Front (-Y)", "F", AxisAnchor::Min),
            ] {
                ui.colored_label(tok.text_muted, row_lbl);
                for (x_name, x_code, x_a) in [
                    ("Left (-X)", "L", AxisAnchor::Min),
                    ("Center X", "C", AxisAnchor::Center),
                    ("Right (+X)", "R", AxisAnchor::Max),
                ] {
                    let is_sel = anchor.x == x_a && anchor.y == y_a;
                    let cell_lbl = format!("{y_code}{x_code}");
                    let preview_anchor = BoxAnchor27 {
                        x: x_a,
                        y: y_a,
                        z: anchor.z,
                    };
                    if ui
                        .selectable_label(is_sel, cell_lbl)
                        .on_hover_text(format!(
                            "Set XY origin to {y_name}, {x_name} ({})",
                            preview_anchor.label()
                        ))
                        .clicked()
                        && !is_sel
                    {
                        anchor.x = x_a;
                        anchor.y = y_a;
                        changed = true;
                    }
                }
                ui.end_row();
            }
        });
    changed
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::path::Path;

    use chip_cad::{
        BodyId, CadDocument, EntitySignatureKind, GeometricSignature, SelectionBinding, SolidBody,
    };
    use chip_cam::{
        FixtureBody, HeightReference, Operation, OperationKind, OperationStatus, WcsAxisRef,
        WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode,
    };
    use chip_math::{Aabb3, DVec3, ParamLength};
    use chip_project::{ProjectDocument, UndoHistory};

    use crate::panels::{
        SetupTab, ViewportPickMode,
        setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
    };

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

    fn find_text_containing(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_containing(s, needle)),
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

    fn dummy_binding(kind: EntitySignatureKind, idx: u32) -> SelectionBinding {
        SelectionBinding {
            body_id: BodyId(0),
            last_index: idx,
            signature: GeometricSignature {
                kind,
                normal_or_axis: DVec3::Z,
                centroid_mm: DVec3::ZERO,
                characteristic_measure: 10.0,
                aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)),
            },
        }
    }

    fn two_body_cad_doc() -> CadDocument {
        let mut doc = CadDocument::empty();
        doc.bodies.push(SolidBody {
            id: BodyId(0),
            name: "Base Plate".to_string(),
            faces: Vec::new(),
            edges: Vec::new(),
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(50.0, 50.0, 10.0)),
        });
        doc.bodies.push(SolidBody {
            id: BodyId(1),
            name: "Clamp Bracket".to_string(),
            faces: Vec::new(),
            edges: Vec::new(),
            aabb_mm: Aabb3::new(DVec3::new(60.0, 0.0, 0.0), DVec3::new(90.0, 40.0, 12.0)),
        });
        doc.aabb_mm = Aabb3::new(DVec3::ZERO, DVec3::new(90.0, 50.0, 12.0));
        doc
    }

    #[allow(clippy::too_many_arguments)]
    fn run_setup_frame(
        ctx: &egui::Context,
        project: &mut ProjectDocument,
        history: &mut UndoHistory,
        tab: &mut SetupTab,
        pick_mode: &mut ViewportPickMode,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut sel_fix = Some(0);
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post: Option<String> = None;
        let mut m_changed = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_sj = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 1400.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            project,
                            setup_idx: 0,
                            history,
                            project_dir,
                            cad_doc,
                            resolved: None,
                            resolved_fixtures: &[],
                            fixture_safety: FixtureSafetySummary::default(),
                            tab,
                            pick_mode,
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
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
    }

    #[test]
    fn m88_setup_inspector_custom_post_profile_selection_and_badge() {
        let tmp =
            std::env::temp_dir().join(format!("chipcutter_m88_custom_post_{}", std::process::id()));
        let posts_dir = tmp.join("posts");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&posts_dir).unwrap();
        let custom_toml = chip_post::BUILTIN_GRBL_TOML
            .replace("id = \"grbl\"", "id = \"shop_custom_mill\"")
            .replace(
                "name = \"GRBL 1.1 / FluidNC (Split by Tool)\"",
                "name = \"Shop Custom Mill\"",
            );
        std::fs::write(posts_dir.join("shop_custom_mill.post.toml"), custom_toml).unwrap();

        let ctx = egui::Context::default();
        let mut proj = ProjectDocument::new("custom_post_test");
        let mut op = Operation::new("op1", "Face", OperationKind::Facing);
        op.runtime_status = OperationStatus::Clean;
        proj.setups[0].operations = vec![op];
        let mut hist = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            Some(&tmp),
            None,
            Vec::new(),
        );
        let s1 = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            Some(&tmp),
            None,
            Vec::new(),
        );
        let post_cb_pt = s1
            .iter()
            .find_map(|cs| find_text_containing(&cs.shape, "GRBL 1.1"))
            .expect("Post Profile combo must display active GRBL profile");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            Some(&tmp),
            None,
            click_at(post_cb_pt),
        );
        let s_open = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            Some(&tmp),
            None,
            Vec::new(),
        );
        let custom_pt = s_open
            .iter()
            .find_map(|cs| find_text_containing(&cs.shape, "[Custom]"))
            .expect("Custom .post.toml profile must appear with [Custom] badge in Setup Inspector");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            Some(&tmp),
            None,
            click_at(custom_pt),
        );

        assert_eq!(proj.setups[0].post_profile, "shop_custom_mill");
        // Changing post profile is post-only and must not dirty Clean toolpaths
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
        assert!(hist.can_undo());
        assert!(hist.undo(&mut proj).is_some());
        assert_eq!(proj.setups[0].post_profile, "grbl");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn m88_setup_inspector_target_bodies_toggle_and_undo() {
        let doc = two_body_cad_doc();
        let ctx = egui::Context::default();
        let mut proj = ProjectDocument::new("multi_body_test");
        let mut op = Operation::new("op1", "Face", OperationKind::Facing);
        op.runtime_status = OperationStatus::Clean;
        proj.setups[0].operations = vec![op];
        let mut hist = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s1 = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let all_pt = s1
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "All Part Bodies"))
            .expect("Target Bodies card must render 'All Part Bodies' checkbox for 2-body CAD");

        // Uncheck "All Part Bodies" -> explicit mode with both bodies initially selected
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(all_pt),
        );
        assert_eq!(proj.setups[0].target_bodies, vec![BodyId(0), BodyId(1)]);
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s2 = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let body1_pt = s2
            .iter()
            .find_map(|cs| find_text_containing(&cs.shape, "Clamp Bracket"))
            .expect("Explicit mode must show per-body checkbox for Clamp Bracket");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(body1_pt),
        );
        assert_eq!(proj.setups[0].target_bodies, vec![BodyId(0)]);

        // Undo restores [0, 1], second Undo restores [] (All Part Bodies)
        assert!(hist.undo(&mut proj).is_some());
        assert_eq!(proj.setups[0].target_bodies, vec![BodyId(0), BodyId(1)]);
        assert!(hist.undo(&mut proj).is_some());
        assert!(proj.setups[0].target_bodies.is_empty());
    }

    #[test]
    fn m88_wcs_xy_plane_x_edge_z_and_x_clear_and_edge_origin_segments() {
        let doc = two_body_cad_doc();
        let ctx = egui::Context::default();
        let mut proj = ProjectDocument::new("wcs_picking_test");
        let face_bind = dummy_binding(EntitySignatureKind::PlanarFace, 2);
        let edge_bind = dummy_binding(EntitySignatureKind::LineEdge, 7);

        // 1. SelectXYPlane: Pick X Edge activates SetupWcsXyPlaneXEdge; Clear (Auto) clears x_edge_ref with Undo
        proj.setups[0].wcs.orientation = WcsOrientationMode::SelectXYPlane {
            face_ref: face_bind.clone(),
            flip_z: false,
            x_edge_ref: Some(edge_bind.clone()),
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        proj.setups[0].wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeMidpoint(edge_bind.clone()),
        };

        let mut hist = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s1 = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let mut texts = Vec::new();
        collect_texts(&s1, &mut texts);
        assert!(
            texts.iter().any(|t| t == "Edge #7"),
            "SelectXYPlane must render bound x_edge_ref readout Edge #7"
        );

        let pick_x_pt = s1
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Pick X Edge"))
            .expect("SelectXYPlane must show 'Pick X Edge' button");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(pick_x_pt),
        );
        assert_eq!(
            pick_mode,
            ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: 0 }
        );

        // Re-render after pick banner appears (banner shifts content down) and click "Clear (Auto)"
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s_after_pick = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let clear_pt = s_after_pick
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Clear (Auto)"))
            .expect("SelectXYPlane with bound x_edge_ref must show 'Clear (Auto)'");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(clear_pt),
        );
        assert!(matches!(
            proj.setups[0].wcs.orientation,
            WcsOrientationMode::SelectXYPlane {
                x_edge_ref: None,
                ..
            }
        ));
        assert_eq!(pick_mode, ViewportPickMode::InspectEntity);
        assert!(hist.undo(&mut proj).is_some());
        assert!(matches!(
            proj.setups[0].wcs.orientation,
            WcsOrientationMode::SelectXYPlane {
                x_edge_ref: Some(_),
                ..
            }
        ));

        // 2. EdgeStart / EdgeMidpoint / EdgeEnd segmented buttons preserve exact SelectionBinding
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s_edge = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let start_pt = s_edge
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Start"))
            .expect("Edge origin must render 'Start' segment");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(start_pt),
        );
        assert_eq!(
            proj.setups[0].wcs.origin,
            WcsOriginMode::SelectedCadFeature {
                feature: WcsFeaturePointRef::EdgeStart(edge_bind.clone())
            }
        );

        let end_pt = s_edge
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "End"))
            .expect("Edge origin must render 'End' segment");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(end_pt),
        );
        assert_eq!(
            proj.setups[0].wcs.origin,
            WcsOriginMode::SelectedCadFeature {
                feature: WcsFeaturePointRef::EdgeEnd(edge_bind.clone())
            }
        );
        assert!(hist.undo(&mut proj).is_some());
        assert_eq!(
            proj.setups[0].wcs.origin,
            WcsOriginMode::SelectedCadFeature {
                feature: WcsFeaturePointRef::EdgeStart(edge_bind.clone())
            }
        );

        // 3. SelectZAndX: Clear (Auto) button beside x_ref clears to None with Undo
        proj.setups[0].wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: WcsAxisRef::FaceAxis(face_bind),
            flip_z: false,
            x_ref: Some(WcsAxisRef::EdgeDirection(edge_bind)),
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s_zx = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let clear_zx_pt = s_zx
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Clear (Auto)"))
            .expect("SelectZAndX with set x_ref must render 'Clear (Auto)'");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(clear_zx_pt),
        );
        assert!(matches!(
            proj.setups[0].wcs.orientation,
            WcsOrientationMode::SelectZAndX { x_ref: None, .. }
        ));
        assert!(hist.undo(&mut proj).is_some());
        assert!(matches!(
            proj.setups[0].wcs.orientation,
            WcsOrientationMode::SelectZAndX { x_ref: Some(_), .. }
        ));
    }

    #[test]
    fn m88_heights_tab_retract_setup_clearance_and_fixtures_tab_color_reset() {
        // 1. Heights tab: Retract Datum offers Setup Clearance and resolves cleanly
        let ctx = egui::Context::default();
        let mut proj = ProjectDocument::new("heights_fixtures_test");
        proj.setups[0].heights.clearance.reference = HeightReference::StockTop;
        proj.setups[0].heights.clearance.offset = ParamLength::from_mm(12.0);
        proj.setups[0].heights.retract.reference = HeightReference::ModelTop;
        proj.setups[0].heights.retract.offset = ParamLength::from_mm(-3.0);
        let mut hist = UndoHistory::default();
        let mut tab = SetupTab::Heights;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let s_h = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let ret_cb_pt = s_h
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Model Top"))
            .expect("Retract Datum combo must display Model Top");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            click_at(ret_cb_pt),
        );
        let s_h_open = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let sc_pt = s_h_open
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Setup Clearance"))
            .expect("Retract Datum dropdown must include Setup Clearance");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            click_at(sc_pt),
        );
        assert_eq!(
            proj.setups[0].heights.retract.reference,
            HeightReference::SetupClearance
        );
        let aabb = Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(50.0, 50.0, 0.0));
        let (clr_z, ret_z) = proj.setups[0].heights.resolve(&aabb, &aabb).unwrap();
        assert!((clr_z - 12.0).abs() < 1e-6);
        assert!((ret_z - 9.0).abs() < 1e-6);
        assert!(hist.undo(&mut proj).is_some());
        assert_eq!(
            proj.setups[0].heights.retract.reference,
            HeightReference::ModelTop
        );

        // 2. Fixtures tab: color swatch row + Reset button clears color_rgba with Undo
        let mut vise = FixtureBody::default_vise("vise_1", "Machinist Vise 1");
        vise.color_rgba = Some([0.2, 0.75, 0.35, 0.5]);
        proj.setups[0].fixtures.push(vise);
        tab = SetupTab::Fixtures;
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let s_f = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let mut f_texts = Vec::new();
        collect_texts(&s_f, &mut f_texts);
        assert!(
            f_texts.iter().any(|t| t == "Color"),
            "Fixtures tab must render Color row"
        );
        let reset_pt = s_f
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Reset"))
            .expect("Custom fixture color must show 'Reset' button");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            click_at(reset_pt),
        );
        assert_eq!(proj.setups[0].fixtures[0].color_rgba, None);
        assert!(hist.undo(&mut proj).is_some());
        assert_eq!(
            proj.setups[0].fixtures[0].color_rgba,
            Some([0.2, 0.75, 0.35, 0.5])
        );
    }

    #[test]
    fn m109_setup_inspector_fixture_plate_editor_and_probed_pin_wcs_callout() {
        use chip_cad::{CadKernel as _, MonstertruckKernel};
        use chip_cam::{
            FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
            PinWcsZDatum,
        };
        use chip_fixtures::sample_machined_plate_step;
        use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit};

        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let mut proj = ProjectDocument::new("m109_inspector");
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_1",
            "SMW 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
            pins.push(FixturePlatePin::new(
                "pin_1",
                "Datum Pin 1",
                GridCoord::new(-3, 0),
                6.0,
                6.0,
                true,
            ));
            clamps.push(FixturePlateClamp::default_at(
                "clamp_1",
                "Clamp 1",
                GridCoord::new(-4, -2),
                0.0,
                6.0,
            ));
        }
        proj.setups[0].fixtures.push(plate);

        let mut hist = UndoHistory::default();
        let ctx = egui::Context::default();
        let mut pick_mode = ViewportPickMode::InspectEntity;

        // 1. Fixtures tab renders + Fixture Plate, Dowel Pins table, Bolt-Down Clamps table, and + Pin / + Clamp
        let mut tab = SetupTab::Fixtures;
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let s_fix = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let mut fix_texts = Vec::new();
        collect_texts(&s_fix, &mut fix_texts);
        assert!(
            fix_texts.iter().any(|t| t.contains("+ Fixture Plate")),
            "Fixtures tab must render '+ Fixture Plate' menu button"
        );
        assert!(
            fix_texts.iter().any(|t| t.contains("Dowel Pins (1)")),
            "Fixtures tab must render Dowel Pins table for FixturePlate"
        );
        assert!(
            fix_texts.iter().any(|t| t.contains("Bolt-Down Clamps (1)")),
            "Fixtures tab must render Bolt-Down Clamps table for FixturePlate"
        );

        // 2. WCS tab renders live Probed-Pin Datum Callout card in mm & in, and Fixture Datum Pin origin mode
        proj.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_1".to_string(),
            pin_id: "pin_1".to_string(),
            z_datum: PinWcsZDatum::PlateTop,
        };
        proj.setups[0].emit_probe_datum_macro = true;

        for (unit, expected_suffix) in [(DisplayUnit::Millimeter, "mm"), (DisplayUnit::Inch, "in")]
        {
            proj.display_units = unit;
            let resolved = proj.setups[0]
                .resolve_with_sketches(&doc, &proj.sketches, unit)
                .unwrap();
            let mut wcs_tab = SetupTab::Wcs;
            let mut sel_fix = Some(0usize);
            let mut show_fix = true;
            let mut show_27 = true;
            let mut show_z = true;
            let mut open_mm = false;
            let mut open_post: Option<String> = None;
            let mut m_ch = false;
            let mut sw_mid: Option<String> = None;
            let mut imp_fix = false;
            let mut open_fj = false;
            let mut open_fp = false;
            let mut open_sj = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 1400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: &mut proj,
                                setup_idx: 0,
                                history: &mut hist,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(&resolved)),
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut wcs_tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_27,
                                show_z_planes: &mut show_z,
                                machines: &[],
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let mut wcs_texts = Vec::new();
            collect_texts(&out.shapes, &mut wcs_texts);
            assert!(
                wcs_texts.iter().any(|t| t == "Fixture Datum Pin"),
                "WCS tab must show 'Fixture Datum Pin' origin source"
            );
            assert!(
                wcs_texts.iter().any(|t| t == "Emit Probe Macro Header"),
                "WCS tab must render 'Emit Probe Macro Header' checkbox"
            );
            assert!(
                wcs_texts.iter().any(|t| t == "Probed-Pin Datum Callout"),
                "WCS tab must render live 'Probed-Pin Datum Callout' card"
            );
            assert!(
                wcs_texts
                    .iter()
                    .any(|t| { t.contains("WCS Offset from Pin:") && t.contains(expected_suffix) }),
                "Probed-Pin Datum Callout must display WCS Offset in active display unit '{expected_suffix}'"
            );
            assert!(
                wcs_texts.iter().any(|t| {
                    t.contains("Part Center from Pin:") && t.contains(expected_suffix)
                }),
                "Probed-Pin Datum Callout must display Part Center offset in active display unit '{expected_suffix}'"
            );
        }
    }

    #[test]
    fn fixtures_tab_scroll_position_persists_after_releasing_scroll() {
        use chip_cad::{CadKernel as _, MonstertruckKernel};
        use chip_cam::{
            FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
        };
        use chip_fixtures::sample_machined_plate_step;
        use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit};

        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let mut proj = ProjectDocument::new("scroll_regression");
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_1",
            "SMW 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
            pins.push(FixturePlatePin::new(
                "pin_1",
                "Datum Pin 1",
                GridCoord::new(-3, 0),
                6.0,
                6.0,
                true,
            ));
            clamps.push(FixturePlateClamp::default_at(
                "clamp_1",
                "Clamp 1",
                GridCoord::new(-4, -2),
                0.0,
                6.0,
            ));
        }
        proj.setups[0].fixtures.push(plate);
        let resolved = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, DisplayUnit::Millimeter)
            .unwrap();

        let ctx = egui::Context::default();
        let mut hist = UndoHistory::default();
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut tab = SetupTab::Fixtures;
        let mut sel_fix = Some(0usize);
        let mut show_fix = true;
        let mut show_27 = true;
        let mut show_z = true;
        let mut open_mm = false;
        let mut open_post: Option<String> = None;
        let mut m_ch = false;
        let mut sw_mid: Option<String> = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;

        let mut run_frame = |events: Vec<egui::Event>, time: f64| -> f32 {
            let mut scroll_id = egui::Id::NULL;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 420.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        scroll_id = ui.make_persistent_id(egui::IdSalt::new((
                            "setup_inspector_scroll",
                            0usize,
                            tab as u8,
                        )));
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: &mut proj,
                                setup_idx: 0,
                                history: &mut hist,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(&resolved)),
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
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            egui::scroll_area::State::load(&ctx, scroll_id)
                .map(|s| s.clamped_offset().y)
                .unwrap_or(0.0)
        };

        // Prime initial layout frames so the one-shot initial selection scroll completes
        let _ = run_frame(
            vec![egui::Event::PointerMoved(egui::pos2(200.0, 260.0))],
            0.0,
        );
        let _ = run_frame(
            vec![egui::Event::PointerMoved(egui::pos2(200.0, 260.0))],
            0.05,
        );

        // Scroll down with mouse wheel inside the Fixtures tab ScrollArea
        let scrolled_y = run_frame(
            vec![
                egui::Event::PointerMoved(egui::pos2(200.0, 260.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -240.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            0.10,
        );

        // Run several idle frames after releasing scroll — offset must stay down (not snap back to top)
        let mut settled_y = scrolled_y;
        for step in 1..=6 {
            settled_y = run_frame(
                vec![egui::Event::PointerMoved(egui::pos2(200.0, 260.0))],
                0.10 + step as f64 * 0.1,
            );
        }
        assert!(
            settled_y >= 100.0,
            "Fixtures tab ScrollArea snapped back to top after release (scrolled={scrolled_y:.1}, settled={settled_y:.1}); expected >= 100.0"
        );
    }

    #[test]
    fn m128_fixtures_and_rotary_tabs_render_rotary_module_editor_and_quick_add() {
        use chip_cam::{FixtureKind, RotaryDriveMode, RotaryFixturePreset};

        let mut proj = ProjectDocument::new("m128_rotary_ui");
        proj.machine_id = Some("carvera-z1".to_string());
        proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;

        let ctx = egui::Context::default();
        let mut hist = UndoHistory::default();
        let mut pick_mode = ViewportPickMode::InspectEntity;

        // 1. Rotary tab renders "Add 4th-Axis Rotary Fixture..." and adds MakeraZ14thAxis on click
        let mut tab = SetupTab::Rotary;
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let shapes = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let add_btn = shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Add 4th-Axis Rotary Fixture..."))
            .expect("Rotary tab must render 'Add 4th-Axis Rotary Fixture...' button");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            click_at(add_btn),
        );
        assert_eq!(proj.setups[0].fixtures.len(), 1);
        assert!(matches!(
            &proj.setups[0].fixtures[0].kind,
            FixtureKind::RotaryModule(rot) if rot.preset == RotaryFixturePreset::MakeraZ14thAxis
        ));

        // 2. Fixtures tab renders "+ Rotary Module" and the RotaryModule 2-column inspector editor
        tab = SetupTab::Fixtures;
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let fix_shapes = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            Vec::new(),
        );
        let mut texts = Vec::new();
        collect_texts(&fix_shapes, &mut texts);
        for expected in [
            "+ Rotary Module",
            "Rotary Preset",
            "Chuck Type",
            "Jaw Orientation",
            "Headstock Length",
            "Tailstock",
            "Base Plate",
        ] {
            assert!(
                texts.iter().any(|t| t.contains(expected)),
                "Fixtures tab missing '{expected}' in rendered labels"
            );
        }
    }

    #[test]
    fn m131_setup_model_and_stock_orientation_panels_edit_reset_and_undo() {
        use chip_cad::{CadKernel, MonstertruckKernel};
        use chip_cam::{
            Operation, OperationKind, OperationStatus, Setup, SetupModelTransform, StockTransform,
            WorkOffsetSlot,
        };
        use chip_fixtures::sample_machined_plate_step;

        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), 0.05)
            .unwrap();
        let mut proj = ProjectDocument::new("m131_setup_orient");
        let mut op0 = Operation::new("op0", "Face", OperationKind::Facing);
        op0.runtime_status = OperationStatus::Clean;
        proj.setups[0].operations.push(op0);
        let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
        let mut op1 = Operation::new("op1", "Face2", OperationKind::Facing);
        op1.runtime_status = OperationStatus::Clean;
        setup2.operations.push(op1);
        proj.setups.push(setup2);

        let ctx = egui::Context::default();
        let mut hist = UndoHistory::default();
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut tab = SetupTab::Wcs;

        // 1. Setup Inspector [WCS & Post] renders Model Orientation & Placement (This Setup)
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let shapes = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let plus90 = shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "+90"))
            .expect("+90 quick rotate button must render in Setup Model Orientation card");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(plus90),
        );
        assert!(
            !proj.setups[0].model_transform.is_identity(),
            "Setup 1 model_transform must update on +90 click"
        );
        assert!(
            proj.setups[1].model_transform.is_identity(),
            "Setup 2 model_transform must remain untouched"
        );
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            proj.setups[1].operations[0].runtime_status,
            OperationStatus::Clean
        );

        // Undo restores identity
        assert!(hist.undo(&mut proj).is_some());
        assert_eq!(
            proj.setups[0].model_transform,
            SetupModelTransform::IDENTITY
        );

        // 2. Setup Inspector [Stock] auto-expands Stock Orientation & Placement when non-identity
        //    and displays the volumetric Tri-Dexel banner when X/Y tilt is active.
        proj.setups[0].stock_transform =
            StockTransform::with_euler_deg([12.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
        tab = SetupTab::Stock;
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let stock_shapes = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            Vec::new(),
        );
        let mut stock_texts = Vec::new();
        collect_texts(&stock_shapes, &mut stock_texts);
        assert!(
            stock_texts
                .iter()
                .any(|t| t.contains("Stock Orientation & Placement")),
            "Stock tab must render Stock Orientation & Placement card"
        );
        assert!(
            stock_texts
                .iter()
                .any(|t| t.contains("volumetric Tri-Dexel")),
            "Tilted stock must display volumetric Tri-Dexel info banner"
        );

        let reset_btn = stock_shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Reset Stock Orientation & Placement"))
            .expect("Reset Stock Orientation & Placement button must render");
        let _ = run_setup_frame(
            &ctx,
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            None,
            Some(&doc),
            click_at(reset_btn),
        );
        assert_eq!(proj.setups[0].stock_transform, StockTransform::IDENTITY);
        assert!(hist.undo(&mut proj).is_some());
        assert!(proj.setups[0].stock_transform.has_xy_tilt());
    }

    #[test]
    fn m131_setup_inspector_10_frame_layout_stability_and_zero_exotic_unicode() {
        use chip_cad::{CadKernel, MonstertruckKernel};
        use chip_cam::{RotaryDriveMode, RotaryFixturePreset, SetupModelTransform, StockTransform};
        use chip_fixtures::sample_machined_plate_step;
        use chip_project::add_rotary_module_fixture_in_setup;

        use crate::theme::{AppTheme, apply_theme};

        const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), 0.05)
            .unwrap();
        let mut proj = ProjectDocument::new("m131_stability");
        proj.setups[0].model_transform =
            SetupModelTransform::with_euler_deg([15.0, -10.0, 22.5], [4.0, -3.0, 1.5]);
        proj.setups[0].stock_transform =
            StockTransform::with_euler_deg([10.0, 5.0, 15.0], [2.0, -1.0, 0.5]);
        proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        let _ =
            add_rotary_module_fixture_in_setup(&mut proj, 0, RotaryFixturePreset::MakeraZ14thAxis);
        let resolved = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();

        for theme in [AppTheme::Dark, AppTheme::Light] {
            for target_tab in [
                SetupTab::Wcs,
                SetupTab::Stock,
                SetupTab::Fixtures,
                SetupTab::Rotary,
            ] {
                let ctx = egui::Context::default();
                apply_theme(&ctx, theme);
                let mut hist = UndoHistory::default();
                let mut tab = target_tab;
                let mut pick_mode = ViewportPickMode::InspectEntity;
                let mut sel_fix = Some(0);
                let mut show_fix = true;
                let mut show_27 = false;
                let mut show_z = false;
                let mut open_mm = false;
                let mut open_post = None;
                let mut m_ch = false;
                let mut sw_mid = None;
                let mut imp_fix = false;
                let mut open_fj = false;
                let mut open_fp = false;
                let mut open_sj = false;

                let mut settled_size: Option<egui::Vec2> = None;
                for frame in 0..10 {
                    let mut panel_rect = egui::Rect::NOTHING;
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp =
                                egui::Window::new(format!("setup_stability_{}", target_tab as u8))
                                    .default_width(390.0)
                                    .max_width(400.0)
                                    .max_height(880.0)
                                    .show(ui.ctx(), |ui| {
                                        let _ = show_setup_inspector(
                                            ui,
                                            SetupInspectorCtx {
                                                project: &mut proj,
                                                setup_idx: 0,
                                                history: &mut hist,
                                                project_dir: None,
                                                cad_doc: Some(&doc),
                                                resolved: Some(Ok(&resolved)),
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
                                                machine_changed: &mut m_ch,
                                                switch_machine_id: &mut sw_mid,
                                                import_fixture_requested: &mut imp_fix,
                                                open_flip_jig_wizard: &mut open_fj,
                                                open_fixture_plate_wizard: &mut open_fp,
                                                open_soft_jaw_wizard: &mut open_sj,
                                            },
                                        );
                                    });
                            if let Some(ir) = resp {
                                panel_rect = ir.response.rect;
                            }
                        },
                    );
                    out.textures_delta.clear();

                    if frame == 9 {
                        let mut texts = Vec::new();
                        collect_texts(&out.shapes, &mut texts);
                        for txt in &texts {
                            for ch in BANNED {
                                assert!(
                                    !txt.contains(ch),
                                    "Setup tab {target_tab:?} ({theme:?}) rendered banned glyph '{ch}' in '{txt}'"
                                );
                            }
                        }
                    }

                    if frame >= 2 {
                        let sz = panel_rect.size();
                        if let Some(base) = settled_size {
                            assert!(
                                (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                                "Setup tab {target_tab:?} ({theme:?}) drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                                sz.x,
                                sz.y,
                                base.x,
                                base.y
                            );
                        } else {
                            settled_size = Some(sz);
                        }
                    }
                }
            }
        }
    }

    fn find_text_rect(shape: &egui::Shape, needle: &str) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_rect(s, needle)),
            _ => None,
        }
    }

    #[test]
    fn phase34_wcs_27pt_matrix_zero_overlap_and_unambiguous_labels() {
        use chip_cam::{AxisAnchor, BoxAnchor27};

        let ctx = egui::Context::default();
        let doc = two_body_cad_doc();
        let mut proj = ProjectDocument::new("phase34_27pt_overlap");
        proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        };
        let mut hist = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        const MATRIX_LABELS: [&str; 12] = [
            "Back +Y", "Mid Y", "Front -Y", "BL", "BC", "BR", "ML", "MC", "MR", "FL", "FC", "FR",
        ];

        let mut last_shapes = Vec::new();
        for frame in 1..=10 {
            let mut sel_fix = None;
            let mut show_fix = true;
            let mut show_27 = false;
            let mut show_z = false;
            let mut open_mm = false;
            let mut open_post = None;
            let mut m_ch = false;
            let mut sw_mid = None;
            let mut imp_fix = false;
            let mut open_fj = false;
            let mut open_fp = false;
            let mut open_sj = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 1600.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: &mut proj,
                                setup_idx: 0,
                                history: &mut hist,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: None,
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
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();

            // Check strict vertical separation: max_y of every 3x3 matrix cell/label <= min_y of "3D Origin Dots"
            let dots_lbl_rect = out
                .shapes
                .iter()
                .find_map(|cs| find_text_rect(&cs.shape, "3D Origin Dots"))
                .expect("'3D Origin Dots' label must render on frame");
            let dots_cb_rect = out
                .shapes
                .iter()
                .find_map(|cs| find_text_rect(&cs.shape, "Show 27-pt overlay"))
                .expect("'Show 27-pt overlay' checkbox must render on frame");
            let next_row_top = dots_lbl_rect.min.y.min(dots_cb_rect.min.y);

            let mut matrix_max_y = f32::NEG_INFINITY;
            for lbl in MATRIX_LABELS {
                let r = out
                    .shapes
                    .iter()
                    .find_map(|cs| find_text_rect(&cs.shape, lbl))
                    .unwrap_or_else(|| {
                        panic!("3x3 matrix label '{lbl}' must render on frame {frame}")
                    });
                matrix_max_y = matrix_max_y.max(r.max.y);
            }
            assert!(
                matrix_max_y <= next_row_top + 0.5,
                "Frame {frame}: 3x3 XY matrix bottom ({matrix_max_y:.2}) overlapped '3D Origin Dots' top ({next_row_top:.2})"
            );
            last_shapes = out.shapes;
        }

        // Verify muted translation hint in Model Orientation card
        let mut all_texts = Vec::new();
        collect_texts(&last_shapes, &mut all_texts);
        assert!(
            all_texts
                .iter()
                .any(|t| t.contains("Stock -> Stock Offsets") && t.contains("WCS Origin Offset")),
            "Model Orientation card must display muted WCS/stock translation hint"
        );

        // Clicking 'BR' updates anchor to Back (+Y), Right (+X)
        let br_pt = last_shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "BR"))
            .expect("BR button must render");
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_ch = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 1600.0),
                )),
                events: click_at(br_pt),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            project: &mut proj,
                            setup_idx: 0,
                            history: &mut hist,
                            project_dir: None,
                            cad_doc: Some(&doc),
                            resolved: None,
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
                            machine_changed: &mut m_ch,
                            switch_machine_id: &mut sw_mid,
                            import_fixture_requested: &mut imp_fix,
                            open_flip_jig_wizard: &mut open_fj,
                            open_fixture_plate_wizard: &mut open_fp,
                            open_soft_jaw_wizard: &mut open_sj,
                        },
                    );
                });
            },
        );
        assert_eq!(
            proj.setups[0].wcs.origin,
            WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27 {
                    x: AxisAnchor::Max,
                    y: AxisAnchor::Max,
                    z: AxisAnchor::Max,
                }
            }
        );
    }

    #[test]
    fn phase34_rotary_sync_center_wcs_actionable_readouts_and_10frame_stability() {
        use chip_cad::{CadKernel, MonstertruckKernel};
        use chip_cam::{
            AxisAnchor, BoxAnchor27, FixtureKind, RotaryAxisKind, RotaryDriveMode,
            RotaryFixturePreset, RotaryJawOrientation, StockConfig,
        };
        use chip_fixtures::sample_machined_plate_step;
        use chip_project::add_rotary_module_fixture_in_setup;

        use crate::theme::{AppTheme, apply_theme};

        const BANNED: [char; 15] = [
            '✓', '☑', '☐', '▾', '▸', '↳', '↖', '↑', '↗', '←', '•', '→', '↙', '↓', '↘',
        ];

        let step = sample_machined_plate_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("plate.step", step.as_bytes(), 0.05)
            .unwrap();
        let mut proj = ProjectDocument::new("phase34_rotary_sync");
        proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        proj.setups[0].rotary.axis = RotaryAxisKind::XAxis;
        proj.setups[0].rotary.center_offset_wcs =
            [ParamLength::from_mm(4.5), ParamLength::from_mm(-3.0)];
        proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        };
        proj.setups[0].wcs.additional_offset_wcs = [
            ParamLength::from_mm(5.0),
            ParamLength::from_mm(2.0),
            ParamLength::from_mm(-1.5),
        ];
        let f_idx = add_rotary_module_fixture_in_setup(
            &mut proj,
            0,
            RotaryFixturePreset::CarveraAir4thAxis,
        )
        .unwrap();

        let ctx = egui::Context::default();
        let mut hist = UndoHistory::default();
        let mut tab = SetupTab::Rotary;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        // 1. On [4th Axis] tab: off-center warning banner shows; clicking "+End" syncs RotaryModule fixture;
        //    clicking "Center WCS on Rotary Axis" centers Y/Z anchors, zeroes transverse offsets, & syncs fixture!
        let rs0 = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let mut sel_fix_rot = Some(f_idx);
        let mut show_fix_rot = true;
        let mut show_27_rot = false;
        let mut show_z_rot = false;
        let mut open_mm_rot = false;
        let mut open_post_rot = None;
        let mut m_ch_rot = false;
        let mut sw_mid_rot = None;
        let mut imp_fix_rot = false;
        let mut open_fj_rot = false;
        let mut open_fp_rot = false;
        let mut open_sj_rot = false;
        let mut run_rot = |proj: &mut ProjectDocument,
                           hist: &mut UndoHistory,
                           rs: &chip_cam::ResolvedSetup,
                           events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440.0, 1600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: proj,
                                setup_idx: 0,
                                history: hist,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(rs)),
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix_rot,
                                show_fixtures: &mut show_fix_rot,
                                show_27pt_dots: &mut show_27_rot,
                                show_z_planes: &mut show_z_rot,
                                machines: &[],
                                open_machine_manager: &mut open_mm_rot,
                                open_post_inspector: &mut open_post_rot,
                                machine_changed: &mut m_ch_rot,
                                switch_machine_id: &mut sw_mid_rot,
                                import_fixture_requested: &mut imp_fix_rot,
                                open_flip_jig_wizard: &mut open_fj_rot,
                                open_fixture_plate_wizard: &mut open_fp_rot,
                                open_soft_jaw_wizard: &mut open_sj_rot,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            out.shapes
        };

        let _ = run_rot(&mut proj, &mut hist, &rs0, vec![]);
        let s_rot = run_rot(&mut proj, &mut hist, &rs0, vec![]);
        let mut rot_texts = Vec::new();
        collect_texts(&s_rot, &mut rot_texts);
        let rot_joined = rot_texts.join("\n");
        assert!(
            rot_joined.contains("off the rotary centerline"),
            "Off-center rotary setup must show inline warning banner; got:\n{rot_joined}"
        );

        let plus_end_pt = s_rot
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "+End"))
            .expect("+End chuck side toggle must render on [4th Axis]");
        let _ = run_rot(&mut proj, &mut hist, &rs0, click_at(plus_end_pt));
        assert!(proj.setups[0].rotary.chuck_end_positive);
        match &proj.setups[0].fixtures[f_idx].kind {
            FixtureKind::RotaryModule(spec) => {
                assert!(
                    spec.chuck_end_positive,
                    "Editing Chuck Side in [4th Axis] must immediately sync RotaryModule fixture"
                );
            }
            other => panic!("expected RotaryModule, got {other:?}"),
        }

        let center_btn = s_rot
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Center WCS on Rotary Axis"))
            .expect("'Center WCS on Rotary Axis' button must render");
        let _ = run_rot(&mut proj, &mut hist, &rs0, click_at(center_btn));
        drop(run_rot);
        assert_eq!(
            proj.setups[0].wcs.origin,
            WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27 {
                    x: AxisAnchor::Min,
                    y: AxisAnchor::Center,
                    z: AxisAnchor::Center,
                }
            }
        );
        // Axial X additional_offset_wcs[0] preserved (5.0 mm), transverse Y/Z zeroed
        assert!((proj.setups[0].wcs.additional_offset_wcs[0].value_mm - 5.0).abs() < 1e-6);
        assert!(proj.setups[0].wcs.additional_offset_wcs[1].value_mm.abs() < 1e-6);
        assert!(proj.setups[0].wcs.additional_offset_wcs[2].value_mm.abs() < 1e-6);
        assert!(proj.setups[0].rotary.center_offset_wcs[0].value_mm.abs() < 1e-6);
        assert!(proj.setups[0].rotary.center_offset_wcs[1].value_mm.abs() < 1e-6);
        match &proj.setups[0].fixtures[f_idx].kind {
            FixtureKind::RotaryModule(spec) => {
                assert!(spec.center_offset_wcs[0].value_mm.abs() < 1e-6);
                assert!(spec.center_offset_wcs[1].value_mm.abs() < 1e-6);
            }
            other => panic!("expected RotaryModule, got {other:?}"),
        }

        // 2. On [Fixtures] tab: verify Stock Grip Depth, axis-aware Chuck/Tailstock Offset (X),
        //    Resolved Rotary Placement callouts, radial capacity warning, legacy override reset,
        //    and reverse sync (fixture -> Setup.rotary)!
        tab = SetupTab::Fixtures;
        // Make stock larger than forward jaw capacity of 50 mm chuck (max forward R = 22.5 mm)
        proj.setups[0].stock = StockConfig::FixedCylinder {
            axis: chip_cam::StockAxis::X,
            diameter: ParamLength::from_mm(70.0),
            length: ParamLength::from_mm(120.0),
            axial_top_offset: ParamLength::from_mm(2.0),
        };
        if let FixtureKind::RotaryModule(spec) = &mut proj.setups[0].fixtures[f_idx].kind {
            spec.jaw_orientation = RotaryJawOrientation::Forward;
            spec.chuck_face_u = Some(ParamLength::from_mm(50.0));
        }
        let rs_fix = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        let mut sel_fix = Some(f_idx);
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_ch = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let mut run_fix = |proj: &mut ProjectDocument,
                           hist: &mut UndoHistory,
                           rs: &chip_cam::ResolvedSetup,
                           events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440.0, 2200.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: proj,
                                setup_idx: 0,
                                history: hist,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(rs)),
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
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            out.shapes
        };

        let _ = run_fix(&mut proj, &mut hist, &rs_fix, vec![]);
        let s_fix = run_fix(&mut proj, &mut hist, &rs_fix, vec![]);
        let mut fix_texts = Vec::new();
        collect_texts(&s_fix, &mut fix_texts);
        let fix_joined = fix_texts.join("\n");
        assert!(
            fix_joined.contains("Stock Grip Depth")
                && fix_joined.contains("Chuck Offset (X)")
                && fix_joined.contains("Tailstock Offset (X)"),
            "RotaryModule editor must expose Stock Grip Depth and axis-aware X offsets; got:\n{fix_joined}"
        );
        assert!(
            !fix_joined.contains("Chuck Face U") && !fix_joined.contains("Tailstock Tip U"),
            "RotaryModule editor must not expose raw U labels; got:\n{fix_joined}"
        );
        assert!(
            fix_joined.contains("exceeds chuck jaw capacity"),
            "Oversized stock must display radial jaw capacity warning; got:\n{fix_joined}"
        );
        assert!(
            fix_joined.contains("Resolved Rotary Placement")
                && fix_joined.contains("Chuck Face (X):")
                && fix_joined.contains("Jaw Tips (X):")
                && fix_joined.contains("Tailstock Tip (X):")
                && fix_joined.contains("Safe Cut Span (X):"),
            "RotaryModule editor must render axis-aware Resolved Rotary Placement callouts; got:\n{fix_joined}"
        );

        // Click "Reset to Stock-Relative" to clear legacy chuck_face_u
        let reset_rel_pt = s_fix
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Reset to Stock-Relative"))
            .expect("Legacy chuck_face_u must show 'Reset to Stock-Relative' button");
        let _ = run_fix(&mut proj, &mut hist, &rs_fix, click_at(reset_rel_pt));
        match &proj.setups[0].fixtures[f_idx].kind {
            FixtureKind::RotaryModule(spec) => {
                assert!(
                    spec.chuck_face_u.is_none(),
                    "Reset must clear legacy chuck_face_u"
                );
            }
            other => panic!("expected RotaryModule, got {other:?}"),
        }

        // Click "-End" on [Fixtures] -> must reverse-sync Setup.rotary.chuck_end_positive to false!
        let neg_end_pt = s_fix
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "-End"))
            .expect("-End toggle must render in RotaryModule editor");
        let _ = run_fix(&mut proj, &mut hist, &rs_fix, click_at(neg_end_pt));
        assert!(
            !proj.setups[0].rotary.chuck_end_positive,
            "Editing Chuck Side in [Fixtures] must reverse-sync Setup.rotary"
        );

        // 3. 10-frame layout stability (<= 1.0 px drift) + ZERO of all 15 banned glyphs across
        //    [WCS & Post], [Stock], [Fixtures], and [4th Axis] in Dark & Light themes!
        let rs_final = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
            .unwrap();
        for theme in [AppTheme::Dark, AppTheme::Light] {
            for target_tab in [
                SetupTab::Wcs,
                SetupTab::Stock,
                SetupTab::Fixtures,
                SetupTab::Rotary,
            ] {
                let s_ctx = egui::Context::default();
                apply_theme(&s_ctx, theme);
                let mut t_hist = UndoHistory::default();
                let mut cur_tab = target_tab;
                let mut t_pick = ViewportPickMode::InspectEntity;
                let mut t_sel = Some(f_idx);
                let mut t_sfix = true;
                let mut t_27 = false;
                let mut t_z = false;
                let mut t_mm = false;
                let mut t_post = None;
                let mut t_mch = false;
                let mut t_sw = None;
                let mut t_imp = false;
                let mut t_fj = false;
                let mut t_fp = false;
                let mut t_sj = false;
                let mut settled_size: Option<egui::Vec2> = None;

                for frame in 0..10 {
                    let mut panel_rect = egui::Rect::NOTHING;
                    let mut out = s_ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp = egui::Window::new(format!(
                                "phase34_stability_{}",
                                target_tab as u8
                            ))
                            .default_width(390.0)
                            .max_width(400.0)
                            .max_height(880.0)
                            .show(ui.ctx(), |ui| {
                                let _ = show_setup_inspector(
                                    ui,
                                    SetupInspectorCtx {
                                        project: &mut proj,
                                        setup_idx: 0,
                                        history: &mut t_hist,
                                        project_dir: None,
                                        cad_doc: Some(&doc),
                                        resolved: Some(Ok(&rs_final)),
                                        resolved_fixtures: &[],
                                        fixture_safety: FixtureSafetySummary::default(),
                                        tab: &mut cur_tab,
                                        pick_mode: &mut t_pick,
                                        selected_fixture_idx: &mut t_sel,
                                        show_fixtures: &mut t_sfix,
                                        show_27pt_dots: &mut t_27,
                                        show_z_planes: &mut t_z,
                                        machines: &[],
                                        open_machine_manager: &mut t_mm,
                                        open_post_inspector: &mut t_post,
                                        machine_changed: &mut t_mch,
                                        switch_machine_id: &mut t_sw,
                                        import_fixture_requested: &mut t_imp,
                                        open_flip_jig_wizard: &mut t_fj,
                                        open_fixture_plate_wizard: &mut t_fp,
                                        open_soft_jaw_wizard: &mut t_sj,
                                    },
                                );
                            });
                            if let Some(ir) = resp {
                                panel_rect = ir.response.rect;
                            }
                        },
                    );
                    out.textures_delta.clear();

                    if frame == 9 {
                        let mut texts = Vec::new();
                        collect_texts(&out.shapes, &mut texts);
                        for txt in &texts {
                            for ch in BANNED {
                                assert!(
                                    !txt.contains(ch),
                                    "Phase 34 tab {target_tab:?} ({theme:?}) rendered banned glyph '{ch}' in '{txt}'"
                                );
                            }
                        }
                    }

                    if frame >= 2 {
                        let sz = panel_rect.size();
                        if let Some(base) = settled_size {
                            assert!(
                                (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                                "Phase 34 tab {target_tab:?} ({theme:?}) drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                                sz.x,
                                sz.y,
                                base.x,
                                base.y
                            );
                        } else {
                            settled_size = Some(sz);
                        }
                    }
                }
            }
        }
    }
}
