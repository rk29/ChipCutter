use chip_cam::{DEFAULT_AVOID_CLEARANCE_MM, GeometrySelectionItem, Operation, SharedAvoidRegion};
use chip_math::EvalContext;
use chip_project::ProjectDocument;
use chip_sketch::SketchLayer;

use crate::{
    panels::{GeometryPickTarget, ViewportPickMode},
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, COMBO_COL_WIDTH, InspectorForm, callout_banner, inline_banner,
        inspector_grid, removable_list_row, section_card, toggle_chip, viewport_pick_toggle,
    },
};

/// Deferred project-level avoid mutations executed atomically after rendering the `[Geometry]` card
/// (so idle frames never clone `ProjectDocument`).
pub enum AvoidCardAction {
    PromoteLocalToShared {
        name: String,
    },
    CreateNewShared,
    ToggleLinkOnOp {
        target_op_idx: usize,
        shared_id: String,
    },
    SetLinkForAllSetupOps {
        shared_id: String,
        link: bool,
    },
    DetachToLocal {
        shared_id: String,
    },
}

/// Read-only Setup context snapshot needed by [`show_avoid_regions_card`] without borrowing `ProjectDocument`.
pub struct AvoidCardSetupView {
    pub setup_fixtures: Vec<(String, String, bool)>,
    pub setup_ops: Vec<(usize, String, Vec<String>)>,
    pub shared_usage_counts: Vec<(String, usize)>,
}

impl AvoidCardSetupView {
    pub fn from_project(project: &ProjectDocument, setup_idx: usize) -> Self {
        let setup_fixtures = project
            .setups
            .get(setup_idx)
            .map(|s| {
                s.fixtures
                    .iter()
                    .map(|f| (f.id.clone(), f.name.clone(), f.enabled))
                    .collect()
            })
            .unwrap_or_default();
        let setup_ops = project
            .setups
            .get(setup_idx)
            .map(|s| {
                s.operations
                    .iter()
                    .enumerate()
                    .map(|(i, o)| (i, o.name.clone(), o.avoid.shared_region_ids.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let shared_usage_counts = project
            .avoid_regions
            .iter()
            .map(|r| (r.id.clone(), project.avoid_region_usage_count(&r.id)))
            .collect();
        Self {
            setup_fixtures,
            setup_ops,
            shared_usage_counts,
        }
    }

    fn usage_count(&self, shared_id: &str) -> usize {
        self.shared_usage_counts
            .iter()
            .find(|(id, _)| id == shared_id)
            .map_or(0, |(_, c)| *c)
    }
}

/// Read-only fixture group slice passed to [`edit_shared_avoid_region_body`].
pub(crate) struct SharedAvoidFixtureGroup<'a> {
    pub setup_label: Option<&'a str>,
    pub fixtures: &'a [(String, String, bool)],
}

/// Configuration for [`edit_shared_avoid_region_body`], shared between the standalone
/// Keep-Out Region Inspector and the inline shared-region editor inside Operation -> Geometry.
pub(crate) struct SharedAvoidEditorCfg<'a> {
    pub id_salt: egui::Id,
    pub eval_ctx: &'a EvalContext,
    pub sketches: &'a [SketchLayer],
    pub fixture_groups: &'a [SharedAvoidFixtureGroup<'a>],
    pub show_suppressed_toggle: bool,
    pub pick_3d_region: Option<(usize, &'a mut ViewportPickMode)>,
    pub use_section_cards: bool,
}

/// Renders the shared editing UI for a [`SharedAvoidRegion`] (General & Clearance Overrides,
/// Keep-Out Geometry + 2D Sketch chips + removable selections list, and Setup Fixture chips).
///
/// Returns an undo action label whenever any field of `sr` was mutated.
pub(crate) fn edit_shared_avoid_region_body(
    ui: &mut egui::Ui,
    sr: &mut SharedAvoidRegion,
    pre_name: &str,
    mut cfg: SharedAvoidEditorCfg<'_>,
) -> Option<&'static str> {
    let tok = ThemeTokens::from_ui(ui);
    let mut mutated: Option<&'static str> = None;

    let render_general = |ui: &mut egui::Ui,
                          sr: &mut SharedAvoidRegion,
                          mutated: &mut Option<&'static str>| {
        inspector_grid(ui, cfg.id_salt.with("general_grid"), |ui| {
            let mut f = InspectorForm::new(ui, cfg.id_salt.with("general_form"), cfg.eval_ctx);
            f.set_tip("Display name for this reusable shared keep-out region")
                .row(
                    if cfg.use_section_cards {
                        "Name"
                    } else {
                        "Region Name"
                    },
                    |ui| {
                        let edit_id = cfg.id_salt.with(("name_edit", &sr.id));
                        let draft_id = cfg.id_salt.with(("name_draft", &sr.id));
                        let had_focus = ui.ctx().memory(|m| m.has_focus(edit_id));
                        let mut name_draft = if had_focus {
                            ui.ctx()
                                .data_mut(|d| d.get_temp::<String>(draft_id))
                                .unwrap_or_else(|| sr.name.clone())
                        } else {
                            sr.name.clone()
                        };
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut name_draft)
                                .id(edit_id)
                                .desired_width(COMBO_COL_WIDTH),
                        );
                        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let enter = (resp.has_focus() || resp.lost_focus())
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if resp.lost_focus() && esc {
                            name_draft = pre_name.to_string();
                        } else if (resp.lost_focus() || enter) && name_draft != pre_name {
                            let trimmed = name_draft.trim().to_string();
                            if trimmed.is_empty() {
                                name_draft = pre_name.to_string();
                            } else {
                                sr.name = trimmed.clone();
                                name_draft = trimmed;
                                *mutated = Some("Rename Shared Keep-Out Region");
                            }
                        }
                        ui.ctx().data_mut(|d| d.insert_temp(draft_id, name_draft));
                    },
                );

            if cfg.show_suppressed_toggle {
                f.set_tip(
                    "Temporarily disable this keep-out region across all linked operations without unlinking it",
                )
                .check(
                    "Suppressed",
                    &mut sr.suppressed,
                    "Suppress region",
                    "Toggle Shared Keep-Out Suppress",
                );
            }

            f.set_tip(
                "Optional radial clearance override (unchecked inherits each operation's Radial Clearance)",
            )
            .override_length_row(
                if cfg.use_section_cards {
                    "Radial Clearance"
                } else {
                    "Radial Override"
                },
                &mut sr.radial_clearance,
                DEFAULT_AVOID_CLEARANCE_MM,
                "Inherit from op",
                "Edit Shared Keep-Out Radial Clearance",
            );

            f.set_tip(
                "Optional axial clearance override (unchecked inherits each operation's Axial Clearance)",
            )
            .override_length_row(
                if cfg.use_section_cards {
                    "Axial Clearance"
                } else {
                    "Axial Override"
                },
                &mut sr.axial_clearance,
                DEFAULT_AVOID_CLEARANCE_MM,
                "Inherit from op",
                "Edit Shared Keep-Out Axial Clearance",
            );

            if let Some(lbl) = f.take_undo_label() {
                *mutated = Some(lbl);
            }
        });
    };

    let render_fixtures = |ui: &mut egui::Ui,
                           sr: &mut SharedAvoidRegion,
                           mutated: &mut Option<&'static str>| {
        if cfg.fixture_groups.is_empty() || cfg.fixture_groups.iter().all(|g| g.fixtures.is_empty())
        {
            if cfg.use_section_cards {
                ui.weak(
                    "No workholding fixtures configured on any Setup yet. Add fixtures in a Setup's Fixtures tab.",
                );
            }
            return;
        }
        if !cfg.use_section_cards {
            ui.add_space(4.0);
            ui.weak("Shared Fixtures:");
        }
        let show_group_headers = cfg.fixture_groups.len() > 1;
        for grp in cfg.fixture_groups {
            if show_group_headers && let Some(lbl) = grp.setup_label {
                ui.colored_label(tok.text_secondary, lbl);
            }
            ui.horizontal_wrapped(|ui| {
                for (fid, fname, enabled) in grp.fixtures {
                    let linked = sr.fixture_ids.contains(fid);
                    let tip = format!(
                        "Include or exclude fixture '{fname}' in this shared keep-out region"
                    );
                    let tone = if *enabled {
                        BadgeTone::Error
                    } else {
                        BadgeTone::Neutral
                    };
                    if toggle_chip(ui, linked, fname, tone, Some(&tip)).clicked() {
                        if linked {
                            sr.fixture_ids.retain(|x| x != fid);
                        } else {
                            sr.fixture_ids.push(fid.clone());
                        }
                        *mutated = Some("Toggle Shared Keep-Out Fixture");
                    }
                }
            });
        }
    };

    let render_geometry = |ui: &mut egui::Ui,
                           sr: &mut SharedAvoidRegion,
                           pick_3d: &mut Option<(usize, &mut ViewportPickMode)>,
                           mutated: &mut Option<&'static str>| {
        if let Some((region_idx, pick_mode)) = pick_3d.as_mut() {
            ui.horizontal_wrapped(|ui| {
                    viewport_pick_toggle(
                        ui,
                        pick_mode,
                        ViewportPickMode::PickKeepOutGeometry {
                            region_idx: *region_idx,
                        },
                        "Pick 3D Avoid Geometry…",
                        "Picking 3D Avoid Geometry…",
                        "Click planar faces, closed loops, holes, or 2D sketches in the 3D viewport to add/remove keep-out geometry",
                    );
                    if !sr.selections.is_empty()
                        && ui
                            .small_button("Clear")
                            .on_hover_text(
                                "Remove all 3D and 2D sketch selections from this keep-out region",
                            )
                            .clicked()
                    {
                        sr.selections.clear();
                        *mutated = Some("Clear Shared Keep-Out Selections");
                    }
                });
        }

        if !cfg.sketches.is_empty() {
            ui.add_space(4.0);
            show_sketch_avoid_quick_add(ui, cfg.sketches, &mut sr.selections, &mut || {
                *mutated = Some("Update Shared Keep-Out Sketch");
            });
        }

        if sr.selections.is_empty() {
            ui.add_space(4.0);
            if cfg.use_section_cards {
                inline_banner(
                    ui,
                    BannerKind::Info,
                    "No 3D or 2D sketch keep-out selections yet. Click 'Pick 3D Avoid Geometry…' or a 2D Sketch chip above.",
                );
            } else {
                ui.weak(
                        "Click 3D faces, closed loops, holes, or sketch buttons above to add keep-out geometry to this shared region.",
                    );
            }
        } else {
            ui.add_space(4.0);
            let mut rm_idx: Option<usize> = None;
            for (i, item) in sr.selections.iter().enumerate() {
                let lbl = item.short_label();
                if removable_list_row(ui, &lbl, Some(&lbl), |_| {}) {
                    rm_idx = Some(i);
                }
            }
            if let Some(ri) = rm_idx {
                sr.selections.remove(ri);
                *mutated = Some("Remove Shared Keep-Out Selection");
            }
        }
    };

    if cfg.use_section_cards {
        section_card(
            ui,
            cfg.id_salt.with("general_card"),
            "General & Clearances",
            true,
            |ui| render_general(ui, sr, &mut mutated),
        );
        let sel_count = sr.selections.len();
        section_card(
            ui,
            cfg.id_salt.with("geom_card"),
            &format!("Keep-Out Geometry ({sel_count})"),
            true,
            |ui| render_geometry(ui, sr, &mut cfg.pick_3d_region, &mut mutated),
        );
        let fix_count = sr.fixture_ids.len();
        section_card(
            ui,
            cfg.id_salt.with("fixtures_card"),
            &format!("Setup Fixtures ({fix_count})"),
            true,
            |ui| render_fixtures(ui, sr, &mut mutated),
        );
    } else {
        render_general(ui, sr, &mut mutated);
        render_fixtures(ui, sr, &mut mutated);
        render_geometry(ui, sr, &mut cfg.pick_3d_region, &mut mutated);
    }

    mutated
}

pub struct AvoidCardCtx<'a> {
    pub op: &'a mut Operation,
    pub shared_regions: &'a mut [SharedAvoidRegion],
    pub sketches: &'a [SketchLayer],
    pub setup_view: &'a AvoidCardSetupView,
    pub setup_idx: usize,
    pub op_idx: usize,
    pub eval_ctx: &'a EvalContext,
    pub pick_mode: &'a mut ViewportPickMode,
    pub pick_target: &'a mut GeometryPickTarget,
    pub editing_shared_avoid_id: &'a mut Option<String>,
    pub mutated_label: &'a mut Option<&'static str>,
    pub shared_mutated_label: &'a mut Option<(&'static str, String)>,
    pub deferred_action: &'a mut Option<AvoidCardAction>,
}

pub fn show_avoid_regions_card(ui: &mut egui::Ui, ctx: AvoidCardCtx<'_>) {
    let AvoidCardCtx {
        op,
        shared_regions,
        sketches,
        setup_view,
        setup_idx,
        op_idx,
        eval_ctx,
        pick_mode,
        pick_target,
        editing_shared_avoid_id,
        mutated_label,
        shared_mutated_label,
        deferred_action,
    } = ctx;

    // Clear stale editing ID if deleted externally (e.g. from CAM Browser or Undo)
    if let Some(eid) = editing_shared_avoid_id.as_deref()
        && !shared_regions.iter().any(|r| r.id == eid)
    {
        *editing_shared_avoid_id = None;
    }

    let active_count = op.avoid.shared_region_ids.len()
        + op.avoid.selections.len()
        + op.avoid.fixture_ids.len()
        + usize::from(op.avoid.avoid_all_fixtures);
    let avoid_default_open = !op.avoid.is_empty() || editing_shared_avoid_id.is_some();
    let card_title = if active_count > 0 {
        format!("Avoid / Keep-Out Regions ({active_count})")
    } else {
        "Avoid / Keep-Out Regions".to_string()
    };

    let tok = ThemeTokens::from_ui(ui);

    section_card(
        ui,
        ("geom_avoid_card", setup_idx, op_idx, avoid_default_open),
        &card_title,
        avoid_default_open,
        |ui| {
            // 1. Active Shared Region Edit Banner (when editing a linked shared region)
            let editing_idx = editing_shared_avoid_id
                .as_deref()
                .and_then(|eid| shared_regions.iter().position(|r| r.id == eid));
            if let Some(s_idx) = editing_idx {
                let s_id = shared_regions[s_idx].id.clone();
                let s_name_snapshot = shared_regions[s_idx].name.clone();
                let usage = setup_view.usage_count(&s_id);
                let mut exit_edit = false;

                callout_banner(ui, BannerKind::Error, None, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            tok.error_fg,
                            egui::RichText::new(format!(
                                "Editing Shared Region: {} — linked to {} operation(s)",
                                s_name_snapshot, usage
                            ))
                            .strong()
                            .small(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("Done")
                                .on_hover_text("Finish editing this shared keep-out region")
                                .clicked()
                            {
                                exit_edit = true;
                            }
                        });
                    });

                    ui.add_space(4.0);
                    let sr = &mut shared_regions[s_idx];
                    let fix_groups = [SharedAvoidFixtureGroup {
                        setup_label: None,
                        fixtures: &setup_view.setup_fixtures,
                    }];
                    if let Some(lbl) = edit_shared_avoid_region_body(
                        ui,
                        sr,
                        &s_name_snapshot,
                        SharedAvoidEditorCfg {
                            id_salt: ui.make_persistent_id((
                                "geom_shared_edit",
                                setup_idx,
                                op_idx,
                                &s_id,
                            )),
                            eval_ctx,
                            sketches,
                            fixture_groups: &fix_groups,
                            show_suppressed_toggle: false,
                            pick_3d_region: None,
                            use_section_cards: false,
                        },
                    ) {
                        *shared_mutated_label = Some((lbl, s_id.clone()));
                    }
                });
                ui.add_space(5.0);

                if exit_edit {
                    *editing_shared_avoid_id = None;
                    *pick_target = GeometryPickTarget::CuttingArea;
                }
            }

            // 2. Shared Keep-Out Regions (`ProjectDocument::avoid_regions`)
            let save_prompt_open_id =
                ui.make_persistent_id(("avoid_save_shared_open", setup_idx, op_idx));
            let save_prompt_name_id =
                ui.make_persistent_id(("avoid_save_shared_name", setup_idx, op_idx));
            let mut save_prompt_open = ui
                .data_mut(|d| d.get_temp::<bool>(save_prompt_open_id))
                .unwrap_or(false);
            let mut save_prompt_name = ui
                .data_mut(|d| d.get_temp::<String>(save_prompt_name_id))
                .unwrap_or_default();

            let has_local_promotable =
                !op.avoid.selections.is_empty() || !op.avoid.fixture_ids.is_empty();

            ui.horizontal_wrapped(|ui| {
                ui.strong("Shared Regions");
                if ui
                    .small_button("+ New Shared")
                    .on_hover_text(
                        "Create a new reusable named Keep-Out region and link it to this operation",
                    )
                    .clicked()
                {
                    *deferred_action = Some(AvoidCardAction::CreateNewShared);
                }
                if has_local_promotable
                    && ui
                        .small_button("Save Local as Shared…")
                        .on_hover_text(
                            "Promote this operation's local keep-out selections & fixtures into a named shared region reusable across operations",
                        )
                        .clicked()
                {
                    save_prompt_open = true;
                    if save_prompt_name.trim().is_empty() {
                        save_prompt_name = format!("Keep-Out {}", shared_regions.len() + 1);
                    }
                }
            });

            if save_prompt_open {
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut save_prompt_name)
                            .desired_width(140.0)
                            .hint_text("Clamp Zone A"),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.small_button("Save").clicked() || enter)
                        && !save_prompt_name.trim().is_empty()
                    {
                        *deferred_action = Some(AvoidCardAction::PromoteLocalToShared {
                            name: save_prompt_name.trim().to_string(),
                        });
                        save_prompt_open = false;
                        save_prompt_name.clear();
                    }
                    if ui.small_button("Cancel").clicked() {
                        save_prompt_open = false;
                    }
                });
            }
            ui.data_mut(|d| {
                d.insert_temp(save_prompt_open_id, save_prompt_open);
                d.insert_temp(save_prompt_name_id, save_prompt_name);
            });

            if !shared_regions.is_empty() {
                ui.add_space(2.0);
                // Toggleable 1-click chips for every project SharedAvoidRegion
                ui.horizontal_wrapped(|ui| {
                    for sr in shared_regions.iter() {
                        let linked = op.avoid.shared_region_ids.contains(&sr.id);
                        let item_count = sr.selections.len() + sr.fixture_ids.len();
                        let chip_txt = if sr.suppressed {
                            format!("{} ({item_count}) [off]", sr.name)
                        } else {
                            format!("{} ({item_count})", sr.name)
                        };
                        let tone = if sr.suppressed {
                            BadgeTone::Neutral
                        } else {
                            BadgeTone::Error
                        };
                        let tip = if sr.suppressed {
                            format!(
                                "'{}' is currently suppressed in the CAM Browser (click to link/unlink)",
                                sr.name
                            )
                        } else if linked {
                            format!("Linked to '{}' — click to unlink from this operation", sr.name)
                        } else {
                            format!("Click to link shared keep-out '{}' to this operation", sr.name)
                        };
                        if toggle_chip(ui, linked, &chip_txt, tone, Some(&tip)).clicked() {
                            *deferred_action = Some(AvoidCardAction::ToggleLinkOnOp {
                                target_op_idx: op_idx,
                                shared_id: sr.id.clone(),
                            });
                        }
                    }
                });

                // Inline actions for every linked shared region
                let linked_ids: Vec<String> = op.avoid.shared_region_ids.clone();
                for sid in &linked_ids {
                    if let Some(sr) = shared_regions.iter().find(|r| r.id == *sid) {
                        let is_editing = editing_shared_avoid_id.as_deref() == Some(sr.id.as_str());
                        let sr_id = sr.id.clone();
                        let sr_name = sr.name.clone();
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.colored_label(tok.text_secondary, format!("• {sr_name}:"));
                            if toggle_chip(
                                ui,
                                is_editing,
                                "Edit",
                                BadgeTone::Accent,
                                Some(
                                    "Edit this shared keep-out region directly (routes viewport picking & sketch + Avoid into it)",
                                ),
                            )
                            .clicked()
                            {
                                if is_editing {
                                    *editing_shared_avoid_id = None;
                                    *pick_target = GeometryPickTarget::CuttingArea;
                                } else {
                                    *editing_shared_avoid_id = Some(sr_id.clone());
                                    *pick_target = GeometryPickTarget::AvoidKeepOut;
                                    if *pick_mode == ViewportPickMode::InspectEntity {
                                        *pick_mode =
                                            ViewportPickMode::OpPlanarFaces { setup_idx, op_idx };
                                    }
                                }
                            }
                            if ui
                                .small_button("Detach to Local")
                                .on_hover_text(
                                    "Copy this shared region's selections & fixtures into local Avoid and unlink the shared ID",
                                )
                                .clicked()
                            {
                                if is_editing {
                                    *editing_shared_avoid_id = None;
                                }
                                *deferred_action = Some(AvoidCardAction::DetachToLocal {
                                    shared_id: sr_id.clone(),
                                });
                            }
                            ui.menu_button("Apply to Setup Ops…", |ui| {
                                ui.strong(format!("Link '{sr_name}' to Operations"));
                                ui.separator();
                                for (target_idx, target_name, target_ids) in &setup_view.setup_ops {
                                    let mut has_link = target_ids.contains(&sr_id);
                                    if ui
                                        .checkbox(
                                            &mut has_link,
                                            format!("{}. {target_name}", target_idx + 1),
                                        )
                                        .changed()
                                    {
                                        *deferred_action = Some(AvoidCardAction::ToggleLinkOnOp {
                                            target_op_idx: *target_idx,
                                            shared_id: sr_id.clone(),
                                        });
                                    }
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui.small_button("Link All").clicked() {
                                        *deferred_action =
                                            Some(AvoidCardAction::SetLinkForAllSetupOps {
                                                shared_id: sr_id.clone(),
                                                link: true,
                                            });
                                        ui.close();
                                    }
                                    if ui.small_button("Unlink All").clicked() {
                                        *deferred_action =
                                            Some(AvoidCardAction::SetLinkForAllSetupOps {
                                                shared_id: sr_id.clone(),
                                                link: false,
                                            });
                                        ui.close();
                                    }
                                });
                            })
                            .response
                            .on_hover_text(
                                "Link or unlink this shared keep-out region across multiple operations in the current Setup",
                            );
                        });
                    }
                }
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            // 3. Fixture Keep-Outs
            let enabled_fixture_count = setup_view
                .setup_fixtures
                .iter()
                .filter(|(_, _, en)| *en)
                .count();
            let fix_badge = if enabled_fixture_count == 1 {
                "(1 fixture in Setup)".to_string()
            } else {
                format!("({enabled_fixture_count} fixtures in Setup)")
            };
            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(&mut op.avoid.avoid_all_fixtures, "Avoid All Setup Fixtures")
                    .on_hover_text(
                        "Automatically subtract all enabled Setup workholding fixtures overlapping this operation's Z band",
                    )
                    .changed()
                {
                    *mutated_label = Some("Toggle Avoid All Setup Fixtures");
                }
                ui.weak(fix_badge);
            });

            if !op.avoid.avoid_all_fixtures && !setup_view.setup_fixtures.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (fid, fname, enabled) in &setup_view.setup_fixtures {
                        let selected = op.avoid.fixture_ids.contains(fid);
                        let tone = if *enabled {
                            BadgeTone::Error
                        } else {
                            BadgeTone::Neutral
                        };
                        let tip = format!(
                            "Exclude fixture '{fname}' from this operation's cutting toolpath"
                        );
                        if toggle_chip(ui, selected, fname, tone, Some(&tip)).clicked() {
                            if selected {
                                op.avoid.fixture_ids.retain(|x| x != fid);
                            } else {
                                op.avoid.fixture_ids.push(fid.clone());
                            }
                            *mutated_label = Some("Toggle Keep-Out Fixture");
                        }
                    }
                });
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            // 4. Local Geometry & Sketch Keep-Outs
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "Local Keep-Out Geometry ({})",
                    op.avoid.selections.len()
                ));
                let is_avoid_picking = *pick_target == GeometryPickTarget::AvoidKeepOut
                    && editing_shared_avoid_id.is_none();
                let pick_btn_lbl = if is_avoid_picking {
                    "Picking 3D Avoid…"
                } else {
                    "Pick 3D Avoid"
                };
                if toggle_chip(
                    ui,
                    is_avoid_picking,
                    pick_btn_lbl,
                    BadgeTone::Error,
                    Some(
                        "Switch 3D viewport picking to add/remove local Avoid / Keep-Out geometry",
                    ),
                )
                .clicked()
                {
                    *editing_shared_avoid_id = None;
                    if is_avoid_picking {
                        *pick_target = GeometryPickTarget::CuttingArea;
                    } else {
                        *pick_target = GeometryPickTarget::AvoidKeepOut;
                        if *pick_mode == ViewportPickMode::InspectEntity {
                            *pick_mode = ViewportPickMode::OpPlanarFaces { setup_idx, op_idx };
                        }
                    }
                }
                if !op.avoid.selections.is_empty()
                    && ui
                        .small_button("Clear Local Avoid")
                        .on_hover_text(
                            "Remove all local keep-out geometry selections from this operation",
                        )
                        .clicked()
                {
                    op.avoid.selections.clear();
                    *mutated_label = Some("Clear Local Avoid Selections");
                }
            });

            // Compact + Avoid quick-add chips for 2D Sketch layers/entities (routed to local when not editing shared)
            if !sketches.is_empty() && editing_shared_avoid_id.is_none() {
                ui.add_space(2.0);
                show_sketch_avoid_quick_add(ui, sketches, &mut op.avoid.selections, &mut || {
                    *mutated_label = Some("Update Local Avoid Sketch");
                });
            }

            if !op.avoid.selections.is_empty() {
                ui.add_space(3.0);
                let mut remove_idx: Option<usize> = None;
                for (idx, item) in op.avoid.selections.iter().enumerate() {
                    let lbl = item.short_label();
                    if removable_list_row(ui, &lbl, Some(&lbl), |_| {}) {
                        remove_idx = Some(idx);
                    }
                }
                if let Some(ri) = remove_idx {
                    op.avoid.selections.remove(ri);
                    *mutated_label = Some("Remove Local Avoid Selection");
                }
            } else if op.avoid.is_empty() {
                ui.add_space(2.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    "No keep-out regions active. Enable fixture avoidance, link a shared region, or pick 3D/sketch keep-outs above.",
                );
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            // 5. Clearances (`Radial Clearance` & `Axial Clearance`)
            let show_axial = op.kind.is_rotary_native()
                || op.avoid.references_fixtures(shared_regions)
                || !setup_view.setup_fixtures.is_empty()
                || (op.avoid.axial_clearance.value_mm - DEFAULT_AVOID_CLEARANCE_MM).abs() > 1e-6;

            inspector_grid(ui, ("geom_avoid_clr_grid", setup_idx, op_idx), |ui| {
                let mut f =
                    InspectorForm::new(ui, ("geom_avoid_clr_form", setup_idx, op_idx), eval_ctx);
                f.set_tip(
                    "Extra XY radial safety buffer added around Avoid / Keep-Out boundaries (tool_r + Radial Clearance)",
                )
                .len(
                    "Radial Clearance",
                    &mut op.avoid.radial_clearance,
                    "Edit Avoid Radial Clearance",
                );
                if show_axial {
                    f.set_tip(
                        "Extra Z / axial safety buffer for Z-band fixture overlap and 4th-axis rotary axial keep-out bands",
                    )
                    .len(
                        "Axial Clearance",
                        &mut op.avoid.axial_clearance,
                        "Edit Avoid Axial Clearance",
                    );
                }
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });
        },
    );
}

pub(crate) fn show_sketch_avoid_quick_add(
    ui: &mut egui::Ui,
    sketches: &[SketchLayer],
    target_selections: &mut Vec<GeometrySelectionItem>,
    on_mutated: &mut impl FnMut(),
) {
    ui.horizontal_wrapped(|ui| {
        ui.weak("Sketch:");
        const MAX_ENTITIES: usize = 6;
        for sk in sketches {
            let all_item = GeometrySelectionItem::SketchLayerAll {
                sketch_id: sk.id.clone(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            };
            let has_all = target_selections.contains(&all_item);
            let layer_lbl = if has_all {
                sk.name.clone()
            } else {
                format!("+ {}", sk.name)
            };
            let layer_tip = format!(
                "Toggle entire 2D sketch layer '{}' as a keep-out region",
                sk.name
            );
            if toggle_chip(ui, has_all, &layer_lbl, BadgeTone::Error, Some(&layer_tip)).clicked() {
                if has_all {
                    target_selections.retain(|s| s != &all_item);
                } else {
                    target_selections.push(all_item);
                }
                on_mutated();
            }

            for (e_idx, ent) in sk
                .entities
                .iter()
                .filter(|e| !e.is_construction)
                .take(MAX_ENTITIES)
                .enumerate()
            {
                let short_name = if ent.name.trim().is_empty() {
                    format!("{} {}", ent.entity.kind_label(), e_idx + 1)
                } else {
                    ent.name.trim().to_string()
                };
                let existing_pos = target_selections.iter().position(|s| {
                    matches!(
                        s,
                        GeometrySelectionItem::SketchEntity {
                            sketch_id,
                            entity_id,
                            ..
                        } if sketch_id == &sk.id && entity_id == &ent.id
                    )
                });
                let active = existing_pos.is_some();
                let chip = if active {
                    short_name.clone()
                } else {
                    format!("+ {short_name}")
                };
                let ent_tip = format!(
                    "Toggle sketch entity '{short_name}' from '{}' as a keep-out region",
                    sk.name
                );
                if toggle_chip(ui, active, &chip, BadgeTone::Error, Some(&ent_tip)).clicked() {
                    if let Some(pos) = existing_pos {
                        target_selections.remove(pos);
                    } else {
                        target_selections.push(GeometrySelectionItem::SketchEntity {
                            sketch_id: sk.id.clone(),
                            entity_id: ent.id.clone(),
                            reverse: false,
                            side_flip: false,
                        });
                    }
                    on_mutated();
                }
            }
        }
    });
}
