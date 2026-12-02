//! Dedicated right-panel **Keep-Out Region Inspector** (`InspectorFocus::KeepOutRegion`) for
//! editing reusable project-level [`SharedAvoidRegion`]s directly from the Project Tree.

use chip_cam::SharedAvoidRegion;
use chip_math::EvalContext;
use chip_project::{ProjectDocument, UndoHistory};

use crate::{
    panels::{
        InspectorFocus, ViewportPickMode,
        operation_inspector::avoid_card::{
            SharedAvoidEditorCfg, SharedAvoidFixtureGroup, edit_shared_avoid_region_body,
            mark_shared_avoid_dependents_dirty, set_shared_avoid_for_all_setup_ops,
            toggle_shared_avoid_link,
        },
    },
    theme::ThemeTokens,
    widgets::{
        active_pick_banner, empty_inspector_notice, inspector_scroll_area, section_card,
        static_card,
    },
};

/// Context passed into [`show_keepout_inspector`].
pub struct KeepOutInspectorCtx<'a> {
    pub project: &'a mut ProjectDocument,
    pub region_idx: usize,
    pub active_setup_idx: usize,
    pub history: &'a mut UndoHistory,
    pub eval_ctx: &'a EvalContext,
    pub pick_mode: &'a mut ViewportPickMode,
    pub editing_shared_avoid_id: &'a mut Option<String>,
    pub focus: &'a mut InspectorFocus,
}

/// High-level action emitted by [`show_keepout_inspector`].
#[derive(Debug, Clone)]
pub enum KeepOutInspectorAction {
    InvalidateFrameCache,
    Log(String),
}

struct SetupFixturesSnapshot {
    setup_label: String,
    fixtures: Vec<(String, String, bool)>,
}

struct SetupOpsSnapshot {
    setup_idx: usize,
    setup_name: String,
    ops: Vec<(usize, String, bool)>,
}

enum DeferredKeepOutAction {
    ToggleOpLink { setup_idx: usize, op_idx: usize },
    SetAllSetupOps { setup_idx: usize, link: bool },
    DeleteRegion,
}

/// Renders the dedicated right-panel **Keep-Out Region Inspector**.
pub fn show_keepout_inspector(
    ui: &mut egui::Ui,
    ctx: KeepOutInspectorCtx<'_>,
) -> Option<KeepOutInspectorAction> {
    let KeepOutInspectorCtx {
        project,
        region_idx,
        active_setup_idx,
        history,
        eval_ctx,
        pick_mode,
        editing_shared_avoid_id,
        focus,
    } = ctx;

    if region_idx >= project.avoid_regions.len() {
        empty_inspector_notice(ui, "No Keep-Out Region selected.");
        return None;
    }

    let tok = ThemeTokens::from_ui(ui);
    let region_id = project.avoid_regions[region_idx].id.clone();
    let usage_count = project.avoid_region_usage_count(&region_id);
    *editing_shared_avoid_id = Some(region_id.clone());

    // Capture lightweight snapshot of only this region (never cloning the whole document on idle frames!)
    let pre_region: SharedAvoidRegion = project.avoid_regions[region_idx].clone();
    let mut mutated_label: Option<&'static str> = None;
    let mut deferred: Option<DeferredKeepOutAction> = None;
    let mut emitted: Option<KeepOutInspectorAction> = None;

    // Collect read-only snapshots of Setup fixtures & operations to avoid conflicting borrows
    let setup_fixtures: Vec<SetupFixturesSnapshot> = project
        .setups
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.fixtures.is_empty())
        .map(|(si, s)| {
            let setup_label = if si == active_setup_idx {
                format!("{} (Active)", s.name)
            } else {
                s.name.clone()
            };
            let fixtures = s
                .fixtures
                .iter()
                .map(|f| (f.id.clone(), f.name.clone(), f.enabled))
                .collect();
            SetupFixturesSnapshot {
                setup_label,
                fixtures,
            }
        })
        .collect();
    let setups_ops: Vec<SetupOpsSnapshot> = project
        .setups
        .iter()
        .enumerate()
        .map(|(si, s)| {
            let ops = s
                .operations
                .iter()
                .enumerate()
                .map(|(oi, op)| {
                    let linked = op
                        .avoid
                        .shared_region_ids
                        .iter()
                        .any(|rid| rid == &region_id);
                    (oi, op.name.clone(), linked)
                })
                .collect();
            SetupOpsSnapshot {
                setup_idx: si,
                setup_name: s.name.clone(),
                ops,
            }
        })
        .collect();

    static_card(ui, None, |ui| {
        ui.horizontal(|ui| {
            ui.strong("Keep-Out Region");
            let usage_lbl = if usage_count == 1 {
                "1 linked op".to_string()
            } else {
                format!("{usage_count} linked ops")
            };
            ui.colored_label(tok.text_muted, usage_lbl);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("Delete")
                    .on_hover_text(
                        "Delete this shared keep-out region and unlink all referencing operations",
                    )
                    .clicked()
                {
                    deferred = Some(DeferredKeepOutAction::DeleteRegion);
                }
            });
        });
    });

    inspector_scroll_area(ui, ("keepout_inspector_scroll", region_idx), |ui| {
        active_pick_banner(ui, pick_mode, |m| {
            matches!(
                m,
                ViewportPickMode::PickKeepOutGeometry { region_idx: r } if *r == region_idx
            )
        });

        let fixture_groups: Vec<SharedAvoidFixtureGroup<'_>> = setup_fixtures
            .iter()
            .map(|sf| SharedAvoidFixtureGroup {
                setup_label: Some(sf.setup_label.as_str()),
                fixtures: &sf.fixtures,
            })
            .collect();
        let sketches = &project.sketches;
        let sr = &mut project.avoid_regions[region_idx];
        if let Some(lbl) = edit_shared_avoid_region_body(
            ui,
            sr,
            &pre_region.name,
            SharedAvoidEditorCfg {
                id_salt: ui.make_persistent_id(("keepout_shared_edit", region_idx)),
                eval_ctx,
                sketches,
                fixture_groups: &fixture_groups,
                show_suppressed_toggle: true,
                pick_3d_region: Some((region_idx, pick_mode)),
                use_section_cards: true,
            },
        ) {
            mutated_label = Some(lbl);
        }

        // 4. Linked Operations across all Setups
        section_card(
            ui,
            ("keepout_linked_ops_card", region_idx),
            &format!("Linked Operations ({usage_count})"),
            true,
            |ui| {
                let total_ops: usize = setups_ops.iter().map(|s| s.ops.len()).sum();
                if total_ops == 0 {
                    ui.weak(
                        "No operations in this project yet. Add an operation to a Setup to link this keep-out region.",
                    );
                } else {
                    for so in &setups_ops {
                        if so.ops.is_empty() {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.strong(&so.setup_name);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button("Unlink All")
                                        .on_hover_text(
                                            "Unlink this keep-out region from every operation in this Setup",
                                        )
                                        .clicked()
                                    {
                                        deferred =
                                            Some(DeferredKeepOutAction::SetAllSetupOps {
                                                setup_idx: so.setup_idx,
                                                link: false,
                                            });
                                    }
                                    if ui
                                        .small_button("Link All")
                                        .on_hover_text(
                                            "Link this keep-out region to every operation in this Setup",
                                        )
                                        .clicked()
                                    {
                                        deferred =
                                            Some(DeferredKeepOutAction::SetAllSetupOps {
                                                setup_idx: so.setup_idx,
                                                link: true,
                                            });
                                    }
                                },
                            );
                        });
                        for (oi, op_name, linked) in &so.ops {
                            let mut is_linked = *linked;
                            if ui
                                .checkbox(&mut is_linked, format!("{}. {op_name}", oi + 1))
                                .on_hover_text(format!(
                                    "Link or unlink keep-out region on '{op_name}'"
                                ))
                                .changed()
                            {
                                deferred = Some(DeferredKeepOutAction::ToggleOpLink {
                                    setup_idx: so.setup_idx,
                                    op_idx: *oi,
                                });
                            }
                        }
                        ui.add_space(4.0);
                    }
                }
            },
        );
    });

    // Commit atomic Undo + dependent dirty propagation for direct region edits
    if let Some(undo_lbl) = mutated_label {
        let updated = project.avoid_regions[region_idx].clone();
        project.avoid_regions[region_idx] = pre_region;
        history.record_before_edit(undo_lbl, None, project);
        project.avoid_regions[region_idx] = updated;
        mark_shared_avoid_dependents_dirty(project, &region_id);
        emitted = Some(KeepOutInspectorAction::InvalidateFrameCache);
    }

    // Apply deferred cross-operation mutations cleanly
    if let Some(act) = deferred {
        match act {
            DeferredKeepOutAction::ToggleOpLink { setup_idx, op_idx } => {
                if toggle_shared_avoid_link(project, history, setup_idx, op_idx, &region_id) {
                    emitted = Some(KeepOutInspectorAction::InvalidateFrameCache);
                }
            }
            DeferredKeepOutAction::SetAllSetupOps { setup_idx, link } => {
                if set_shared_avoid_for_all_setup_ops(project, history, setup_idx, &region_id, link)
                {
                    emitted = Some(KeepOutInspectorAction::InvalidateFrameCache);
                }
            }
            DeferredKeepOutAction::DeleteRegion => {
                history.record_before_edit("Delete Shared Keep-Out Region", None, project);
                mark_shared_avoid_dependents_dirty(project, &region_id);
                let deleted_name = project.avoid_regions[region_idx].name.clone();
                if project.remove_avoid_region(&region_id) {
                    *editing_shared_avoid_id = None;
                    if matches!(*pick_mode, ViewportPickMode::PickKeepOutGeometry { .. }) {
                        *pick_mode = ViewportPickMode::InspectEntity;
                    }
                    *focus = if !project.avoid_regions.is_empty() {
                        InspectorFocus::KeepOutRegion {
                            region_idx: region_idx.min(project.avoid_regions.len() - 1),
                        }
                    } else {
                        InspectorFocus::Setup {
                            setup_idx: active_setup_idx.min(project.setups.len().saturating_sub(1)),
                        }
                    };
                    emitted = Some(KeepOutInspectorAction::Log(format!(
                        "Deleted shared keep-out region '{deleted_name}' and unlinked referencing operations."
                    )));
                }
            }
        }
    }

    emitted
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{
        BoundaryPreviewCache, BoundaryPreviewOverlay, GeometrySelectionItem, Operation,
        OperationKind, SharedAvoidPreviewInput, SharedAvoidRegion,
    };
    use chip_math::{DisplayUnit, ParamLength};
    use chip_project::ProjectDocument;
    use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

    #[test]
    fn shared_avoid_region_produces_live_3d_keepout_overlay() {
        let mut project = ProjectDocument::new("Keep-Out Overlay Test");
        let mut sk = SketchLayer::new("sk_1", "Clamp Footprint", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "ent_1".to_string(),
            name: "Clamp Circle".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(16.0),
            ),
        });
        sk.rebuild_regions(None);
        project.sketches.push(sk);

        let mut sr = SharedAvoidRegion::new("avoid_1", "Clamp Zone");
        sr.selections.push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_1".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
        project.avoid_regions.push(sr);
        project.setups[0].operations.push(Operation::new(
            "op_1",
            "Pocket",
            OperationKind::Pocket2D,
        ));

        let empty_doc = chip_cad::CadDocument::empty();
        let rs = project.setups[0]
            .resolve_with_sketches(&empty_doc, &project.sketches, DisplayUnit::Millimeter)
            .expect("setup resolves");
        let mut cache = BoundaryPreviewCache::default();
        let overlay = cache
            .get_or_compute_shared_avoid(&SharedAvoidPreviewInput {
                region_idx: 0,
                cad_rev: 0,
                frame_geo_sig: 1,
                display_unit: DisplayUnit::Millimeter,
                doc: Some(&empty_doc),
                sketches: &project.sketches,
                resolved_setup: &rs,
                resolved_fixtures: &[],
                shared_region: &project.avoid_regions[0],
            })
            .expect("selected Keep-Out Region must produce live coral/red 3D preview overlay");

        match overlay.as_ref() {
            BoundaryPreviewOverlay::Planar2D {
                avoid_nominal_region,
                avoid_effective_region,
                ..
            } => {
                assert!(
                    !avoid_nominal_region.is_empty(),
                    "nominal keep-out footprint must be populated"
                );
                assert!(
                    !avoid_effective_region.is_empty(),
                    "effective clearance-inflated keep-out footprint must be populated"
                );
            }
            other => panic!("expected Planar2D keep-out overlay, got {other:?}"),
        }
    }
}
