mod actions;
mod avoid_section;
mod context_menus;
mod drag_reorder;
mod models_section;
mod setups_section;
mod sketches_section;
mod tools_section;
mod tree_widget;

use chip_cad::CadDocument;
use chip_cam::{OperationStatus, ResolvedSetup};
use chip_machines::MachineDefinition;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext, ToolpathCache,
};
use chip_tools::ToolLibrary;
use egui::Id;

use crate::{
    panels::{InspectorFocus, OperationTab, SetupTab, ViewportPickMode},
    theme::ThemeTokens,
    widgets::IconKind,
};

pub use actions::{
    AddOperationPreset, BrowserAction, QuickFixturePreset, SketchEntityPreset,
    default_pick_mode_for_op, format_compact_cycle_time,
};
pub use drag_reorder::{
    DragSection, DraggedTreeItem, move_avoid_region_to_slot, move_fixture_to_slot,
    move_setup_to_slot, move_sketch_entity_to_slot, move_sketch_to_slot,
    remap_index_after_slot_move, resolve_drop_slot_for_section,
};
pub use tree_widget::{
    TreeNavAction, TreeNavKey, TreeNodeKey, VisibleTreeNode, is_node_open,
    resolve_tree_keyboard_nav, set_node_open,
};

use actions::{add_new_setup, add_sketch_entity_preset, build_quick_fixture_body};
use avoid_section::show_avoid_section;
use context_menus::{
    DeferredBrowserMutations, InlineRenameState, apply_expand_collapse_all,
    show_project_root_context_menu, start_inline_rename_for_key,
};
use models_section::show_models_section;
use setups_section::show_setups_section;
use sketches_section::show_sketches_section;
use tools_section::show_tools_section;
use tree_widget::{TreeRowSpec, poll_tree_nav_key, tree_row};

/// Context references passed to [`show_cam_browser`].
pub struct CamBrowserCtx<'a> {
    pub doc_session: &'a mut ProjectSession,
    pub global_tools: &'a ToolLibrary,
    pub active_machine: Option<&'a MachineDefinition>,
    pub resolved_active_setup: Option<&'a ResolvedSetup>,
    pub toolpath_cache: &'a ToolpathCache,
    pub cad_doc: Option<&'a CadDocument>,
    pub part_cads: &'a std::collections::BTreeMap<String, std::sync::Arc<CadDocument>>,
    pub cad_revision: u64,
    pub active_setup_idx: &'a mut usize,
    pub focus: &'a mut InspectorFocus,
    pub setup_tab: &'a mut SetupTab,
    pub op_tab: &'a mut OperationTab,
    pub pick_mode: &'a mut ViewportPickMode,
    pub hidden_operation_ids: &'a mut std::collections::HashSet<String>,
    pub editing_shared_avoid_id: &'a mut Option<String>,
    pub selected_sketch_entity_idx: &'a mut Option<usize>,
    pub selected_fixture_idx: &'a mut Option<usize>,
    pub selected_setup_part: &'a mut Option<chip_cad::PartKey>,
}

/// Shared per-frame rendering state threaded through browser section modules.
struct TreeRenderState {
    tree_scope: Id,
    drag_state_id: Id,
    tok: ThemeTokens,
    root_key: TreeNodeKey,
    primary_model_idx: usize,
    active_drag: Option<DraggedTreeItem>,
    kbd_focused_key: Option<TreeNodeKey>,
    tree_kbd_active: bool,
    rename_state: Option<InlineRenameState>,
    pending: DeferredBrowserMutations,
    visible_nodes: Vec<VisibleTreeNode>,
    any_row_clicked: bool,
    emitted_action: Option<BrowserAction>,
}

fn node_id_for(scope: Id, key: &TreeNodeKey) -> Id {
    scope.with("tree_node").with(key)
}

fn focus_to_tree_key(
    focus: InspectorFocus,
    setup_tab: SetupTab,
    selected_sketch_entity_idx: Option<usize>,
    selected_fixture_idx: Option<usize>,
    primary_model_idx: usize,
) -> TreeNodeKey {
    match focus {
        InspectorFocus::Project => TreeNodeKey::Project,
        InspectorFocus::CadEntity => TreeNodeKey::Model(primary_model_idx),
        InspectorFocus::Model { model_idx } => TreeNodeKey::Model(model_idx),
        InspectorFocus::Sketch { sketch_idx } => match selected_sketch_entity_idx {
            Some(entity_idx) => TreeNodeKey::SketchEntity {
                sketch_idx,
                entity_idx,
            },
            None => TreeNodeKey::Sketch(sketch_idx),
        },
        InspectorFocus::KeepOutRegion { region_idx } => TreeNodeKey::AvoidRegion(region_idx),
        InspectorFocus::ProjectTool { tool_idx } => TreeNodeKey::Tool(tool_idx),
        InspectorFocus::Setup { setup_idx } => {
            if setup_tab == SetupTab::Fixtures
                && let Some(fixture_idx) = selected_fixture_idx
            {
                TreeNodeKey::Fixture {
                    setup_idx,
                    fixture_idx,
                }
            } else {
                TreeNodeKey::Setup(setup_idx)
            }
        }
        InspectorFocus::Operation { setup_idx, op_idx } => {
            TreeNodeKey::Operation { setup_idx, op_idx }
        }
    }
}

/// Renders the left-hand hierarchical **Project Tree View CAM Browser** (`08-ui-viewport.md`).
pub fn show_cam_browser(ui: &mut egui::Ui, ctx: CamBrowserCtx<'_>) -> Option<BrowserAction> {
    show_cam_browser_with_machinability(ui, ctx, &[])
}

/// Renders the left-hand hierarchical **Project Tree View CAM Browser** using pre-cached
/// per-setup [`chip_cam::SetupMachinabilityReport`] entries when available so idle frames do zero
/// machinability or B-Rep selection recomputation.
pub fn show_cam_browser_with_machinability(
    ui: &mut egui::Ui,
    mut ctx: CamBrowserCtx<'_>,
    cached_setup_machinability: &[Option<std::sync::Arc<chip_cam::SetupMachinabilityReport>>],
) -> Option<BrowserAction> {
    let setup_len = ctx.doc_session.doc().setups.len();
    if setup_len > 0 && *ctx.active_setup_idx >= setup_len {
        *ctx.active_setup_idx = setup_len - 1;
    }

    let tree_scope = ui.make_persistent_id("cam_project_tree");
    let drag_state_id = tree_scope.with("tree_drag_item");
    let nav_focus_id = tree_scope.with("kbd_focus_key");
    let nav_active_id = tree_scope.with("kbd_active");
    let inline_rename_id = tree_scope.with("inline_rename_state");

    let active_drag: Option<DraggedTreeItem> = ui
        .ctx()
        .data_mut(|d| d.get_temp::<DraggedTreeItem>(drag_state_id));
    let primary_model_idx = ctx
        .doc_session
        .doc()
        .primary_part_model_index()
        .unwrap_or(0);
    let kbd_focused_key: Option<TreeNodeKey> = ui
        .ctx()
        .data_mut(|d| d.get_temp::<TreeNodeKey>(nav_focus_id))
        .or_else(|| {
            Some(focus_to_tree_key(
                *ctx.focus,
                *ctx.setup_tab,
                *ctx.selected_sketch_entity_idx,
                *ctx.selected_fixture_idx,
                primary_model_idx,
            ))
        });
    let tree_kbd_active: bool = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(nav_active_id))
        .unwrap_or(false);
    let rename_state: Option<InlineRenameState> = ui
        .ctx()
        .data_mut(|d| d.get_temp::<Option<InlineRenameState>>(inline_rename_id))
        .flatten();

    let mut state = TreeRenderState {
        tree_scope,
        drag_state_id,
        tok: ThemeTokens::from_ui(ui),
        root_key: TreeNodeKey::Project,
        primary_model_idx,
        active_drag,
        kbd_focused_key,
        tree_kbd_active,
        rename_state,
        pending: DeferredBrowserMutations::default(),
        visible_nodes: Vec::with_capacity(32),
        any_row_clicked: false,
        emitted_action: None,
    };

    let scroll_out = egui::ScrollArea::vertical()
        .id_salt("cam_project_tree_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            state.tok = ThemeTokens::from_ui(ui);

            // -----------------------------------------------------------------
            // Root: [Project] <project.project_name>
            // -----------------------------------------------------------------
            let root_key = state.root_key.clone();
            let root_id = node_id_for(state.tree_scope, &root_key);
            let root_selected = *ctx.focus == InspectorFocus::Project;
            let root_out = tree_row(
                ui,
                TreeRowSpec {
                    node_id: root_id,
                    depth: 0,
                    icon: IconKind::Project,
                    icon_color: state.tok.accent,
                    label: &ctx.doc_session.doc().project_name,
                    label_color: state.tok.text_primary,
                    bold: true,
                    strikethrough: false,
                    italic: false,
                    has_children: true,
                    default_open: true,
                    selected: root_selected,
                    keyboard_focused: state.tree_kbd_active
                        && state.kbd_focused_key.as_ref() == Some(&root_key),
                    draggable: false,
                    tooltip: Some(
                        "Click to inspect Project Properties (Right-click for project actions)",
                    ),
                },
                |_ui, _hovered| {},
            );
            state.visible_nodes.push(VisibleTreeNode {
                key: root_key.clone(),
                node_id: root_id,
                parent: None,
                has_children: true,
                is_open: root_out.is_open,
            });
            if root_out.response.clicked() {
                *ctx.focus = InspectorFocus::Project;
                *ctx.pick_mode = ViewportPickMode::InspectEntity;
                state.kbd_focused_key = Some(root_key.clone());
                state.any_row_clicked = true;
            } else if root_out.chevron_toggled {
                state.kbd_focused_key = Some(root_key.clone());
                state.any_row_clicked = true;
            }
            root_out.response.context_menu(|ui| {
                show_project_root_context_menu(ui, &mut state.pending, &mut state.emitted_action);
            });

            if !root_out.is_open {
                return;
            }

            show_models_section(ui, &mut ctx, &mut state);
            show_sketches_section(ui, &mut ctx, &mut state);
            show_avoid_section(ui, &mut ctx, &mut state);
            show_tools_section(ui, &mut ctx, &mut state);
            show_setups_section(ui, &mut ctx, &mut state, cached_setup_machinability);
        });

    let CamBrowserCtx {
        doc_session,
        global_tools,
        cad_doc,
        active_setup_idx,
        focus,
        setup_tab,
        op_tab,
        pick_mode,
        hidden_operation_ids,
        editing_shared_avoid_id,
        selected_sketch_entity_idx,
        selected_fixture_idx,
        ..
    } = ctx;
    let TreeRenderState {
        tree_scope,
        drag_state_id,
        active_drag,
        mut kbd_focused_key,
        mut tree_kbd_active,
        mut rename_state,
        mut pending,
        visible_nodes,
        any_row_clicked,
        mut emitted_action,
        ..
    } = state;

    let tree_rect = scroll_out.inner_rect;
    if any_row_clicked {
        tree_kbd_active = true;
    } else if ui.input(|i| i.pointer.any_click())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        && !tree_rect.contains(pos)
    {
        tree_kbd_active = false;
    }

    // Keyboard tree navigation (Up/Down/Left/Right/F2/Del)
    let can_nav = tree_kbd_active || ui.rect_contains_pointer(tree_rect);
    if can_nav && let Some(nav_key) = poll_tree_nav_key(ui) {
        tree_kbd_active = true;
        let actions = resolve_tree_keyboard_nav(&visible_nodes, kbd_focused_key.as_ref(), nav_key);
        for act in actions {
            match act {
                TreeNavAction::SetOpen { node_id, open } => {
                    set_node_open(ui, node_id, open);
                }
                TreeNavAction::Select(key) => {
                    apply_tree_node_selection(
                        &key,
                        doc_session.doc(),
                        active_setup_idx,
                        focus,
                        setup_tab,
                        op_tab,
                        pick_mode,
                        editing_shared_avoid_id,
                        selected_sketch_entity_idx,
                        selected_fixture_idx,
                    );
                    kbd_focused_key = Some(key);
                }
                TreeNavAction::Rename(key) => {
                    if let Some(st) = start_inline_rename_for_key(&key, doc_session.doc()) {
                        rename_state = Some(st);
                    }
                }
                TreeNavAction::Delete(key) => {
                    let project = doc_session.doc();
                    match key {
                        TreeNodeKey::Operation { setup_idx, op_idx } => {
                            pending.op_delete = Some((setup_idx, op_idx));
                        }
                        TreeNodeKey::Sketch(sk_idx) => {
                            pending.sketch_delete = Some(sk_idx);
                        }
                        TreeNodeKey::SketchEntity {
                            sketch_idx,
                            entity_idx,
                        } => {
                            pending.sketch_entity_delete = Some((sketch_idx, entity_idx));
                        }
                        TreeNodeKey::AvoidRegion(r_idx) if r_idx < project.avoid_regions.len() => {
                            pending.avoid_delete = Some(project.avoid_regions[r_idx].id.clone());
                        }
                        TreeNodeKey::Fixture {
                            setup_idx,
                            fixture_idx,
                        } => {
                            pending.fixture_delete = Some((setup_idx, fixture_idx));
                        }
                        TreeNodeKey::Tool(t_idx) if t_idx < project.tools.len() => {
                            let tid = project.tools[t_idx].id.clone();
                            let in_use = project.tool_usage_map().contains_key(&tid);
                            if !in_use {
                                pending.remove_tool = Some(tid);
                            }
                        }
                        TreeNodeKey::Setup(s_idx) if project.setups.len() > 1 => {
                            pending.setup_delete = Some(s_idx);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // Apply Expand All / Collapse All
    if let Some(expand) = pending.expand_collapse_all {
        apply_expand_collapse_all(ui, tree_scope, doc_session.doc(), expand);
    }

    // Persist temp UI states
    ui.ctx().data_mut(|d| {
        d.insert_temp(inline_rename_id, rename_state);
        if let Some(k) = kbd_focused_key {
            d.insert_temp(nav_focus_id, k);
        }
        d.insert_temp(nav_active_id, tree_kbd_active);
    });

    if active_drag.is_some() && ui.input(|i| i.pointer.any_released()) {
        ui.ctx()
            .data_mut(|d| d.remove::<DraggedTreeItem>(drag_state_id));
    }

    // -------------------------------------------------------------------------
    // Apply deferred mutations cleanly with atomic Undo & Dirty propagation
    // -------------------------------------------------------------------------
    if let Some((key, new_name)) = pending.inline_rename_commit
        && let Some(act) = apply_inline_rename_commit(doc_session, &key, new_name)
    {
        emitted_action = Some(act);
    }

    if pending.add_setup {
        emitted_action = Some(add_new_setup(
            doc_session,
            active_setup_idx,
            focus,
            setup_tab,
            pick_mode,
        ));
    }
    if let Some(s_idx) = pending.setup_duplicate
        && let Ok(CommandOutcome::SetupDuplicated {
            setup_idx: new_idx, ..
        }) = doc_session.execute(ProjectCommand::DuplicateSetup {
            setup_idx: s_idx,
            name: None,
        })
    {
        *active_setup_idx = new_idx;
        *focus = InspectorFocus::Setup { setup_idx: new_idx };
        *pick_mode = ViewportPickMode::InspectEntity;
        emitted_action = Some(BrowserAction::InvalidateFrameCache);
    }
    if let Some((from_s, to_slot)) = pending.setup_move_slot
        && move_setup_to_slot(doc_session, from_s, to_slot, active_setup_idx, focus).is_some()
    {
        emitted_action = Some(BrowserAction::InvalidateFrameCache);
    }
    if let Some((s_idx, op_preset)) = pending.setup_add_op {
        let (kind, adaptive_2d) = match op_preset {
            AddOperationPreset::Adaptive2D => (chip_cam::OperationKind::Pocket2D, true),
            AddOperationPreset::Standard(kind) => (kind, false),
        };
        if let Ok(CommandOutcome::OperationAdded { op_idx: o_idx, .. }) =
            doc_session.execute(ProjectCommand::AddOperation {
                setup_idx: s_idx,
                kind,
                adaptive_2d,
                name: None,
                tool_library: Some(global_tools.clone()),
                explicit_id: None,
                tool_id: None,
            })
        {
            let kind = doc_session.doc().setups[s_idx].operations[o_idx].kind;
            *active_setup_idx = s_idx;
            *focus = InspectorFocus::Operation {
                setup_idx: s_idx,
                op_idx: o_idx,
            };
            *op_tab = if kind == chip_cam::OperationKind::Facing || kind.is_3d_surface() {
                OperationTab::Passes
            } else {
                OperationTab::Geometry
            };
            *pick_mode = default_pick_mode_for_op(s_idx, o_idx, kind, *op_tab);
            set_node_open(
                ui,
                node_id_for(tree_scope, &TreeNodeKey::Setup(s_idx)),
                true,
            );
            set_node_open(
                ui,
                node_id_for(
                    tree_scope,
                    &TreeNodeKey::OperationsFolder { setup_idx: s_idx },
                ),
                true,
            );
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
    }

    // D4 Workholding Fixture mutations routed through `ProjectSession::execute`
    if let Some((s_idx, preset)) = pending.setup_add_fixture
        && let Some(setup) = doc_session.doc().setups.get(s_idx)
    {
        let body = build_quick_fixture_body(setup, preset);
        if let Ok(CommandOutcome::FixtureAdded {
            fixture_idx: f_idx, ..
        }) = doc_session.execute(ProjectCommand::AddFixture {
            setup_idx: s_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: Some(format!("Add {}", preset.menu_label())),
        }) {
            *active_setup_idx = s_idx;
            *focus = InspectorFocus::Setup { setup_idx: s_idx };
            *setup_tab = SetupTab::Fixtures;
            *selected_fixture_idx = Some(f_idx);
            *pick_mode = ViewportPickMode::InspectEntity;
            set_node_open(
                ui,
                node_id_for(tree_scope, &TreeNodeKey::Setup(s_idx)),
                true,
            );
            set_node_open(
                ui,
                node_id_for(
                    tree_scope,
                    &TreeNodeKey::FixturesFolder { setup_idx: s_idx },
                ),
                true,
            );
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
    }

    if let Some((s_idx, f_idx)) = pending.fixture_toggle_enabled
        && let Some(mut updated) = doc_session
            .doc()
            .setups
            .get(s_idx)
            .and_then(|s| s.fixtures.get(f_idx))
            .cloned()
    {
        updated.enabled = !updated.enabled;
        if doc_session
            .execute(ProjectCommand::UpdateFixture {
                setup_idx: s_idx,
                fixture_idx: f_idx,
                fixture: Box::new(updated),
                undo_label: Some("Toggle Fixture Enabled".to_string()),
            })
            .is_ok()
        {
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
    }

    if let Some((s_idx, f_idx)) = pending.fixture_duplicate
        && let Ok(CommandOutcome::FixtureDuplicated { new_idx, .. }) =
            doc_session.execute(ProjectCommand::DuplicateFixture {
                setup_idx: s_idx,
                fixture_idx: f_idx,
            })
    {
        *active_setup_idx = s_idx;
        *focus = InspectorFocus::Setup { setup_idx: s_idx };
        *setup_tab = SetupTab::Fixtures;
        *selected_fixture_idx = Some(new_idx);
        emitted_action = Some(BrowserAction::InvalidateFrameCache);
    }

    if let Some((s_idx, from_f, to_slot)) = pending.fixture_move_slot
        && move_fixture_to_slot(doc_session, s_idx, from_f, to_slot, selected_fixture_idx).is_some()
    {
        emitted_action = Some(BrowserAction::InvalidateFrameCache);
    }

    if let Some((s_idx, f_idx)) = pending.fixture_delete
        && let Ok(CommandOutcome::FixtureRemoved {
            remaining_fixtures, ..
        }) = doc_session.execute(ProjectCommand::RemoveFixture {
            setup_idx: s_idx,
            fixture_idx: f_idx,
        })
    {
        *selected_fixture_idx = if remaining_fixtures > 0 {
            Some(f_idx.min(remaining_fixtures - 1))
        } else {
            None
        };
        emitted_action = Some(BrowserAction::InvalidateFrameCache);
    }

    // D6 (Sketches & Entities) and D7 (Project Tools) commands via `ProjectSession::execute_with_context`.
    {
        let custom_fonts = doc_session.doc().load_custom_fonts(None);
        let mut qctx = QueryContext::empty().with_tool_library(global_tools);
        if let Some(cad) = cad_doc {
            qctx = qctx.with_primary_cad(cad);
        }
        if !custom_fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&custom_fonts);
        }

        if let Some(ti) = pending.sketch_vis_toggle
            && let Some(cur_vis) = doc_session.doc().sketches.get(ti).map(|s| s.visible)
        {
            let _ = doc_session.execute_with_context(
                ProjectCommand::UpdateSketchMetadata {
                    sketch_idx: ti,
                    name: None,
                    visible: Some(!cur_vis),
                    cut_depth_default: None,
                    anchor: None,
                    undo_label: Some("Toggle Sketch Visibility".to_string()),
                    undo_coalesce_key: None,
                },
                &qctx,
            );
        }
        if let Some((sk_idx, preset)) = pending.sketch_add_entity
            && let Some(ent_idx) = add_sketch_entity_preset(doc_session, &qctx, sk_idx, preset)
        {
            *focus = InspectorFocus::Sketch { sketch_idx: sk_idx };
            *selected_sketch_entity_idx = Some(ent_idx);
            *pick_mode = ViewportPickMode::InspectEntity;
            set_node_open(
                ui,
                node_id_for(tree_scope, &TreeNodeKey::Sketch(sk_idx)),
                true,
            );
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
        if let Some(sk_idx) = pending.sketch_duplicate
            && let Ok(CommandOutcome::SketchDuplicated { new_idx, .. }) = doc_session
                .execute_with_context(
                    ProjectCommand::DuplicateSketch { sketch_idx: sk_idx },
                    &qctx,
                )
        {
            *focus = InspectorFocus::Sketch {
                sketch_idx: new_idx,
            };
            *selected_sketch_entity_idx = None;
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
        if let Some((from_sk, to_slot)) = pending.sketch_move_slot {
            let _ = move_sketch_to_slot(doc_session, from_sk, to_slot, focus);
        }
        if let Some(di) = pending.sketch_delete
            && doc_session
                .execute_with_context(ProjectCommand::RemoveSketch { sketch_idx: di }, &qctx)
                .is_ok()
        {
            *selected_sketch_entity_idx = None;
            if matches!(*focus, InspectorFocus::Sketch { .. }) {
                *focus = InspectorFocus::Setup {
                    setup_idx: *active_setup_idx,
                };
            }
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }

        if let Some((sk_idx, ent_idx)) = pending.sketch_entity_toggle_construction
            && let Some(cur_const) = doc_session
                .doc()
                .sketches
                .get(sk_idx)
                .and_then(|s| s.entities.get(ent_idx))
                .map(|e| e.is_construction)
            && doc_session
                .execute_with_context(
                    ProjectCommand::UpdateSketchEntity {
                        sketch_idx: sk_idx,
                        entity_idx: ent_idx,
                        id: None,
                        name: None,
                        sub_layer: None,
                        is_construction: Some(!cur_const),
                        entity: None,
                        undo_label: Some("Toggle Sketch Entity Construction".to_string()),
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )
                .is_ok()
        {
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
        if let Some((sk_idx, ent_idx)) = pending.sketch_entity_duplicate
            && let Ok(CommandOutcome::SketchEntityDuplicated { new_idx, .. }) = doc_session
                .execute_with_context(
                    ProjectCommand::DuplicateSketchEntity {
                        sketch_idx: sk_idx,
                        entity_idx: ent_idx,
                    },
                    &qctx,
                )
        {
            *focus = InspectorFocus::Sketch { sketch_idx: sk_idx };
            *selected_sketch_entity_idx = Some(new_idx);
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
        if let Some((sk_idx, from_e, to_slot)) = pending.sketch_entity_move_slot
            && move_sketch_entity_to_slot(
                doc_session,
                sk_idx,
                from_e,
                to_slot,
                selected_sketch_entity_idx,
            )
            .is_some()
        {
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
        if let Some((sk_idx, ent_idx)) = pending.sketch_entity_delete
            && let Ok(CommandOutcome::SketchEntityRemoved {
                remaining_entities, ..
            }) = doc_session.execute_with_context(
                ProjectCommand::RemoveSketchEntity {
                    sketch_idx: sk_idx,
                    entity_idx: ent_idx,
                },
                &qctx,
            )
        {
            *selected_sketch_entity_idx = if remaining_entities > 0 {
                Some(ent_idx.min(remaining_entities - 1))
            } else {
                None
            };
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }

        if let Some(new_tool) = pending.add_tool {
            let label = new_tool.summary_label();
            let already_present = doc_session.doc().tool(&new_tool.id).is_some();
            let cmd = if already_present {
                ProjectCommand::SyncProjectTools {
                    tools: vec![new_tool],
                    overwrite_existing: false,
                    prune_unused: false,
                    undo_label: Some("Add Project Tool".to_string()),
                }
            } else {
                ProjectCommand::AddProjectTool {
                    tool: Box::new(new_tool),
                    undo_label: Some("Add Project Tool".to_string()),
                }
            };
            if doc_session.execute_with_context(cmd, &qctx).is_ok() {
                emitted_action = Some(BrowserAction::Log(format!(
                    "Added tool to project: {label}."
                )));
            }
        }
        if let Some(sync_id) = pending.sync_tool_from_machine
            && let Some(gt) = global_tools.tool(&sync_id).cloned()
        {
            let lbl = gt.summary_label();
            if doc_session
                .execute_with_context(
                    ProjectCommand::SyncProjectTools {
                        tools: vec![gt],
                        overwrite_existing: true,
                        prune_unused: false,
                        undo_label: Some("Sync Tool from Machine Library".to_string()),
                    },
                    &qctx,
                )
                .is_ok()
            {
                emitted_action = Some(BrowserAction::Log(format!(
                    "Synced project tool from machine library: {lbl}."
                )));
            }
        }
        if let Some(rm_id) = pending.remove_tool
            && let Ok(CommandOutcome::ProjectToolRemoved {
                remaining_tools, ..
            }) = doc_session.execute_with_context(
                ProjectCommand::RemoveProjectTool {
                    tool_id: rm_id.clone(),
                    force: false,
                },
                &qctx,
            )
        {
            if let InspectorFocus::ProjectTool { tool_idx } = *focus {
                *focus = if remaining_tools > 0 {
                    InspectorFocus::ProjectTool {
                        tool_idx: tool_idx.min(remaining_tools - 1),
                    }
                } else {
                    InspectorFocus::Project
                };
            }
            emitted_action = Some(BrowserAction::Log(format!(
                "Removed unused tool '{}' from project.",
                rm_id.0
            )));
        }
        if pending.prune_unused_project_tools
            && let Ok(CommandOutcome::UnusedProjectToolsPruned {
                removed_tool_ids,
                remaining_tools,
            }) = doc_session.execute_with_context(
                ProjectCommand::PruneUnusedProjectTools {
                    undo_label: Some("Remove Unused Project Tools".to_string()),
                },
                &qctx,
            )
            && !removed_tool_ids.is_empty()
        {
            let removed = removed_tool_ids.len();
            if let InspectorFocus::ProjectTool { tool_idx } = *focus {
                *focus = if remaining_tools > 0 {
                    InspectorFocus::ProjectTool {
                        tool_idx: tool_idx.min(remaining_tools - 1),
                    }
                } else {
                    InspectorFocus::Project
                };
            }
            emitted_action = Some(BrowserAction::Log(format!(
                "Removed {removed} unused tool(s) from project."
            )));
        }

        if let Some(vis_op_id) = pending.op_toggle_visibility
            && !hidden_operation_ids.remove(&vis_op_id)
        {
            hidden_operation_ids.insert(vis_op_id);
        }
    }

    if let Some(del_idx) = pending.setup_delete
        && let Ok(CommandOutcome::SetupRemoved {
            remaining_setups, ..
        }) = doc_session.execute(ProjectCommand::RemoveSetup { setup_idx: del_idx })
    {
        *active_setup_idx = (*active_setup_idx).min(remaining_setups.saturating_sub(1));
        *focus = InspectorFocus::Setup {
            setup_idx: *active_setup_idx,
        };
        emitted_action = Some(BrowserAction::InvalidateFrameCache);
    }

    if let Some((s_idx, o_idx)) = pending.op_duplicate
        && let Ok(CommandOutcome::OperationDuplicated {
            op_idx: new_idx, ..
        }) = doc_session.execute(ProjectCommand::DuplicateOperation {
            setup_idx: s_idx,
            op_idx: o_idx,
            name: None,
        })
    {
        *focus = InspectorFocus::Operation {
            setup_idx: s_idx,
            op_idx: new_idx,
        };
    }

    if let Some((s_idx, o_idx, slot)) = pending.op_move_slot
        && let Ok(CommandOutcome::OperationReordered {
            to_idx: dst_idx,
            changed: true,
            ..
        }) = doc_session.execute(ProjectCommand::ReorderOperation {
            setup_idx: s_idx,
            from_idx: o_idx,
            to_slot: slot,
        })
    {
        *focus = InspectorFocus::Operation {
            setup_idx: s_idx,
            op_idx: dst_idx,
        };
    }

    if pending.avoid_add
        && let Ok(CommandOutcome::SharedKeepOutAdded {
            region_idx,
            region_id,
            name,
            ..
        }) = doc_session.execute(ProjectCommand::AddSharedKeepOut {
            id: None,
            name: None,
            selections: Vec::new(),
            fixture_ids: Vec::new(),
            radial_clearance: None,
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        })
    {
        *focus = InspectorFocus::KeepOutRegion { region_idx };
        *editing_shared_avoid_id = Some(region_id);
        *pick_mode = ViewportPickMode::InspectEntity;
        set_node_open(
            ui,
            node_id_for(tree_scope, &TreeNodeKey::AvoidRegionsFolder),
            true,
        );
        emitted_action = Some(BrowserAction::Log(format!(
            "Created shared keep-out region '{name}'."
        )));
    }
    if let Some(r_idx) = pending.avoid_toggle_suppress
        && let Some(sr) = doc_session.doc().avoid_regions.get(r_idx)
    {
        let rid = sr.id.clone();
        let next_suppressed = !sr.suppressed;
        if doc_session
            .execute(ProjectCommand::UpdateSharedKeepOut {
                region_id: rid,
                name: None,
                selections: None,
                fixture_ids: None,
                radial_clearance: None,
                axial_clearance: None,
                suppressed: Some(next_suppressed),
            })
            .is_ok()
        {
            emitted_action = Some(BrowserAction::InvalidateFrameCache);
        }
    }
    if let Some(rid) = pending.avoid_apply_to_active_setup
        && matches!(
            doc_session.execute(ProjectCommand::SetSetupKeepOutForAllOps {
                setup_idx: *active_setup_idx,
                region_id: Some(rid.clone()),
                linked: true,
                avoid_all_fixtures: None,
            }),
            Ok(CommandOutcome::SetupKeepOutAppliedToAllOps {
                changed_op_count,
                ..
            }) if changed_op_count > 0
        )
    {
        emitted_action = Some(BrowserAction::Log(format!(
            "Applied keep-out region '{rid}' to all operations in active Setup."
        )));
    }
    if let Some(r_idx) = pending.avoid_duplicate
        && let Some(src) = doc_session.doc().avoid_regions.get(r_idx).cloned()
    {
        let copy_name = format!("{} (Copy)", src.name);
        if let Ok(CommandOutcome::SharedKeepOutAdded {
            region_idx,
            region_id,
            name,
            ..
        }) = doc_session.execute(ProjectCommand::AddSharedKeepOut {
            id: None,
            name: Some(copy_name),
            selections: src.selections,
            fixture_ids: src.fixture_ids,
            radial_clearance: src.radial_clearance,
            axial_clearance: src.axial_clearance,
            suppressed: src.suppressed,
            insert_at: Some(r_idx + 1),
            link_to_op: None,
        }) {
            *focus = InspectorFocus::KeepOutRegion { region_idx };
            *editing_shared_avoid_id = Some(region_id);
            emitted_action = Some(BrowserAction::Log(format!(
                "Duplicated shared keep-out region as '{name}'."
            )));
        }
    }
    if let Some((from_r, to_slot)) = pending.avoid_move_slot {
        let _ = move_avoid_region_to_slot(doc_session, from_r, to_slot, focus);
    }
    if let Some(del_id) = pending.avoid_delete
        && let Ok(CommandOutcome::SharedKeepOutRemoved {
            remaining_regions, ..
        }) = doc_session.execute(ProjectCommand::RemoveSharedKeepOut {
            region_id: del_id.clone(),
        })
    {
        if editing_shared_avoid_id.as_deref() == Some(del_id.as_str()) {
            *editing_shared_avoid_id = None;
        }
        if let InspectorFocus::KeepOutRegion { region_idx } = *focus {
            *focus = if remaining_regions > 0 {
                InspectorFocus::KeepOutRegion {
                    region_idx: region_idx.min(remaining_regions - 1),
                }
            } else {
                InspectorFocus::Setup {
                    setup_idx: *active_setup_idx,
                }
            };
        }
        emitted_action = Some(BrowserAction::Log(format!(
            "Deleted shared keep-out region '{del_id}' and unlinked referencing operations."
        )));
    }

    if let Some((s_idx, o_idx)) = pending.op_toggle_suppress
        && let Some(op) = doc_session
            .doc()
            .setups
            .get(s_idx)
            .and_then(|s| s.operations.get(o_idx))
    {
        let next_suppressed = !op.suppressed;
        let _ = doc_session.execute(ProjectCommand::SetOperationSuppressed {
            setup_idx: s_idx,
            op_idx: o_idx,
            suppressed: next_suppressed,
        });
    }

    if let Some((s_idx, o_idx)) = pending.op_delete
        && let Ok(CommandOutcome::OperationRemoved { remaining_ops, .. }) =
            doc_session.execute(ProjectCommand::RemoveOperation {
                setup_idx: s_idx,
                op_idx: o_idx,
            })
    {
        *focus = if remaining_ops > 0 {
            InspectorFocus::Operation {
                setup_idx: s_idx,
                op_idx: o_idx.min(remaining_ops - 1),
            }
        } else {
            InspectorFocus::Setup { setup_idx: s_idx }
        };
        *pick_mode = ViewportPickMode::InspectEntity;
    }

    emitted_action
}

fn apply_inline_rename_commit(
    doc_session: &mut ProjectSession,
    key: &TreeNodeKey,
    new_name: String,
) -> Option<BrowserAction> {
    if let TreeNodeKey::Setup(s_idx) = *key {
        return match doc_session.execute(ProjectCommand::RenameSetup {
            setup_idx: s_idx,
            name: new_name,
        }) {
            Ok(_) => None,
            Err(err) => Some(BrowserAction::Log(format!("Rename Setup rejected: {err}"))),
        };
    }
    if let TreeNodeKey::Operation { setup_idx, op_idx } = *key
        && let Some(op) = doc_session
            .doc()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .cloned()
    {
        let mut updated = op;
        updated.name = new_name;
        return match doc_session.execute(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(updated),
            undo_label: Some("Rename Operation".to_string()),
            embed_tools: Vec::new(),
        }) {
            Ok(_) => None,
            Err(err) => Some(BrowserAction::Log(format!(
                "Rename Operation rejected: {err}"
            ))),
        };
    }
    if let TreeNodeKey::AvoidRegion(r_idx) = *key
        && let Some(sr) = doc_session.doc().avoid_regions.get(r_idx)
    {
        let rid = sr.id.clone();
        return match doc_session.execute(ProjectCommand::UpdateSharedKeepOut {
            region_id: rid,
            name: Some(new_name),
            selections: None,
            fixture_ids: None,
            radial_clearance: None,
            axial_clearance: None,
            suppressed: None,
        }) {
            Ok(_) => None,
            Err(err) => Some(BrowserAction::Log(format!(
                "Rename Keep-Out Region rejected: {err}"
            ))),
        };
    }
    match *key {
        TreeNodeKey::Sketch(sk_idx) => {
            if let Err(err) = doc_session.execute(ProjectCommand::UpdateSketchMetadata {
                sketch_idx: sk_idx,
                name: Some(new_name),
                visible: None,
                cut_depth_default: None,
                anchor: None,
                undo_label: Some("Rename Sketch".to_string()),
                undo_coalesce_key: None,
            }) {
                return Some(BrowserAction::Log(format!("Rename Sketch rejected: {err}")));
            }
        }
        TreeNodeKey::SketchEntity {
            sketch_idx,
            entity_idx,
        } => {
            if let Err(err) = doc_session.execute(ProjectCommand::UpdateSketchEntity {
                sketch_idx,
                entity_idx,
                id: None,
                name: Some(new_name),
                sub_layer: None,
                is_construction: None,
                entity: None,
                undo_label: Some("Rename Sketch Entity".to_string()),
                undo_coalesce_key: None,
            }) {
                return Some(BrowserAction::Log(format!(
                    "Rename Sketch Entity rejected: {err}"
                )));
            }
        }
        TreeNodeKey::Fixture {
            setup_idx,
            fixture_idx,
        } => {
            if let Some(mut fixture) = doc_session
                .doc()
                .setups
                .get(setup_idx)
                .and_then(|s| s.fixtures.get(fixture_idx))
                .cloned()
            {
                fixture.name = new_name;
                if let Err(err) = doc_session.execute(ProjectCommand::UpdateFixture {
                    setup_idx,
                    fixture_idx,
                    fixture: Box::new(fixture),
                    undo_label: Some("Rename Fixture".to_string()),
                }) {
                    return Some(BrowserAction::Log(format!(
                        "Rename Fixture rejected: {err}"
                    )));
                }
            }
        }
        _ => {}
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn apply_tree_node_selection(
    key: &TreeNodeKey,
    project: &ProjectDocument,
    active_setup_idx: &mut usize,
    focus: &mut InspectorFocus,
    setup_tab: &mut SetupTab,
    op_tab: &mut OperationTab,
    pick_mode: &mut ViewportPickMode,
    editing_shared_avoid_id: &mut Option<String>,
    selected_sketch_entity_idx: &mut Option<usize>,
    selected_fixture_idx: &mut Option<usize>,
) {
    match *key {
        TreeNodeKey::Project => {
            *focus = InspectorFocus::Project;
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::Model(model_idx) => {
            *focus = InspectorFocus::Model { model_idx };
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::Sketch(sketch_idx) if sketch_idx < project.sketches.len() => {
            *focus = InspectorFocus::Sketch { sketch_idx };
            *selected_sketch_entity_idx = None;
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::SketchEntity {
            sketch_idx,
            entity_idx,
        } if sketch_idx < project.sketches.len()
            && entity_idx < project.sketches[sketch_idx].entities.len() =>
        {
            *focus = InspectorFocus::Sketch { sketch_idx };
            *selected_sketch_entity_idx = Some(entity_idx);
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::AvoidRegion(r_idx) if r_idx < project.avoid_regions.len() => {
            *focus = InspectorFocus::KeepOutRegion { region_idx: r_idx };
            *editing_shared_avoid_id = Some(project.avoid_regions[r_idx].id.clone());
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::Tool(tool_idx) if tool_idx < project.tools.len() => {
            *focus = InspectorFocus::ProjectTool { tool_idx };
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::Setup(setup_idx) if setup_idx < project.setups.len() => {
            *active_setup_idx = setup_idx;
            *focus = InspectorFocus::Setup { setup_idx };
            if *setup_tab == SetupTab::Fixtures {
                *selected_fixture_idx = None;
            }
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::FixturesFolder { setup_idx } if setup_idx < project.setups.len() => {
            *active_setup_idx = setup_idx;
            *focus = InspectorFocus::Setup { setup_idx };
            *setup_tab = SetupTab::Fixtures;
            *selected_fixture_idx = None;
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::Fixture {
            setup_idx,
            fixture_idx,
        } if setup_idx < project.setups.len()
            && fixture_idx < project.setups[setup_idx].fixtures.len() =>
        {
            *active_setup_idx = setup_idx;
            *focus = InspectorFocus::Setup { setup_idx };
            *setup_tab = SetupTab::Fixtures;
            *selected_fixture_idx = Some(fixture_idx);
            *pick_mode = ViewportPickMode::InspectEntity;
        }
        TreeNodeKey::OperationsFolder { setup_idx } if setup_idx < project.setups.len() => {
            *active_setup_idx = setup_idx;
        }
        TreeNodeKey::Operation { setup_idx, op_idx }
            if setup_idx < project.setups.len()
                && op_idx < project.setups[setup_idx].operations.len() =>
        {
            *active_setup_idx = setup_idx;
            *focus = InspectorFocus::Operation { setup_idx, op_idx };
            let op = &project.setups[setup_idx].operations[op_idx];
            if !op.suppressed && matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }) {
                *op_tab = OperationTab::Geometry;
            }
            *pick_mode = default_pick_mode_for_op(setup_idx, op_idx, op.kind, *op_tab);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
