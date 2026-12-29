//! Project Browser selection, drag-and-drop reordering, and Undo/Redo document history steps.

use chip_cam::{
    FixtureBody, Operation, OperationKind, OperationStatus, RestMachiningMode, Setup,
    SharedAvoidRegion, WorkOffsetSlot,
};
use chip_gui::panels::{
    InspectorFocus,
    browser::{
        DragSection, DraggedTreeItem, move_avoid_region_to_slot, move_fixture_to_slot,
        move_setup_to_slot, move_sketch_to_slot, resolve_drop_slot_for_section,
    },
};
use chip_math::ParamLength;
use chip_project::{ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, UndoHistory};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::default_starter_tool_library;
use egui::{Pos2, Rect};

use crate::{
    builders::gui_harness::{
        HeadlessBrowserSession, click_primary, find_text_rect, find_text_rect_containing,
    },
    registry::StepError,
    steps::{
        gui::state::{BrowserGeneratedNames, BrowserSelectObservation, DragReorderObservations},
        params::HistoryAction,
    },
    world::BddWorld,
};

use super::expr_swap_pick::when_undo_machine_switch_tool_swap;

// ── Project Browser selection -> inspector focus ─────────────────────────────────────────────────

pub(in crate::steps::gui) fn given_rich_project_in_browser(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_rich_project_in_browser")?;
    let suffix = world.rng.u32_range("browser_sel_suffix", 100, 999);
    let circle_dia = world.rng.f64_step("browser_sel_circle_mm", 12.0, 28.0, 4.0);

    let names = BrowserGeneratedNames {
        project_name: format!("Shop Manifold {suffix}"),
        model_filename: format!("part_{suffix}.step"),
        sketch_name: format!("Bolt Pattern {suffix}"),
        avoid_name: format!("Clamp Zone {suffix}"),
        setup_name: format!("Setup Top {suffix}"),
        fixture_name: format!("Vise Fixture {suffix}"),
        op_name: format!("Pocket Pass {suffix}"),
    };

    let mut project = ProjectDocument::new(&names.project_name);
    project.models.push(ModelEntry::new(
        "m_part",
        format!("parts/{}", names.model_filename),
        "sha_part",
    ));

    let mut sk = SketchLayer::new("sk_1", &names.sketch_name, "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_1".to_string(),
        name: "Bore Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(circle_dia),
        ),
    });
    project.sketches.push(sk);

    project
        .avoid_regions
        .push(SharedAvoidRegion::new("avoid_1", &names.avoid_name));

    let starter = default_starter_tool_library();
    if let Some(t) = starter.tools.first() {
        project.ensure_tool_embedded(t);
    }

    project.setups[0].name = names.setup_name.clone();
    project.setups[0]
        .fixtures
        .push(FixtureBody::default_vise("fix_1", &names.fixture_name));
    let mut op = Operation::new("op_1", &names.op_name, OperationKind::Pocket2D);
    op.tool_id = project.tools.first().map(|t| t.id.clone());
    project.setups[0].operations.push(op);

    world.install_project(project);
    world.gui_state.browser_names = names;
    Ok(())
}

pub(super) fn when_select_each_item_row_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, history) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let names = world.gui_state.browser_names.clone();
    let res = (|| -> Result<Vec<BrowserSelectObservation>, StepError> {
        let mut h = HeadlessBrowserSession::new()
            .with_screen_size(380.0, 960.0)
            .with_time_step(0.1);

        let shapes = h.step_browser(&mut project, Vec::new());
        // Expand Project Tools folder so tool row is visible
        let tools_hdr = find_text_rect_containing(&shapes, "Project Tools (").ok_or_else(|| {
            StepError::Execution("Project Tools folder not rendered in browser".to_string())
        })?;
        let _ = h.step_browser(
            &mut project,
            click_primary(Pos2::new(tools_hdr.left() - 26.5, tools_hdr.center().y)),
        );
        let shapes = h.step_browser(&mut project, Vec::new());

        let tool_prefix = project
            .tools
            .first()
            .map(|t| format!("T{} -", t.tool_number))
            .ok_or_else(|| StepError::MissingState("embedded project tool".to_string()))?;

        let targets: Vec<(String, bool, InspectorFocus, &str)> = vec![
            (
                names.project_name.clone(),
                false,
                InspectorFocus::Project,
                "Project Properties",
            ),
            (
                names.model_filename.clone(),
                false,
                InspectorFocus::Model { model_idx: 0 },
                "model",
            ),
            (
                names.sketch_name.clone(),
                false,
                InspectorFocus::Sketch { sketch_idx: 0 },
                "2D Sketch Layer",
            ),
            (
                names.avoid_name.clone(),
                false,
                InspectorFocus::KeepOutRegion { region_idx: 0 },
                "Keep-Out Region",
            ),
            (
                tool_prefix,
                true,
                InspectorFocus::ProjectTool { tool_idx: 0 },
                "Cutter Profile",
            ),
            (
                names.setup_name.clone(),
                false,
                InspectorFocus::Setup { setup_idx: 0 },
                "Setup Name",
            ),
            (
                names.fixture_name.clone(),
                false,
                InspectorFocus::Setup { setup_idx: 0 },
                "Selected Fixture Settings",
            ),
            (
                format!("1. {}", names.op_name),
                false,
                InspectorFocus::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                },
                "Cutting Area / Machining Boundary",
            ),
        ];

        let mut observations = Vec::with_capacity(targets.len());
        for (needle, substring_match, expected_focus, expected_inspector_text) in targets {
            let rect = if substring_match {
                find_text_rect_containing(&shapes, &needle)
            } else {
                find_text_rect(&shapes, &needle)
            }
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "browser item row '{needle}' was not rendered in Project Browser"
                ))
            })?;
            let _ = h.step_browser(&mut project, click_primary(rect.center()));
            let actual_focus = h.focus;
            let inspector_texts = h.render_focused_inspector(&mut project);
            observations.push(BrowserSelectObservation {
                label: needle,
                expected_focus,
                actual_focus,
                expected_inspector_text: expected_inspector_text.to_string(),
                inspector_texts,
            });
        }
        Ok(observations)
    })();
    world.restore_project_parts(project, history);
    world.gui_state.browser_observations = res?;
    Ok(())
}

/// Verifies every clicked Project Browser item activated its expected [`InspectorFocus`] and
/// rendered expected inspector controls. Exposed publicly for negative unit testing.
pub fn verify_browser_selection_observations(
    observations: &[BrowserSelectObservation],
) -> Result<(), StepError> {
    if observations.is_empty() {
        return Err(StepError::Assertion(
            "no browser selection observations were recorded".to_string(),
        ));
    }
    for obs in observations {
        if obs.actual_focus != obs.expected_focus {
            return Err(StepError::Assertion(format!(
                "clicking browser row '{}' produced focus {:?}, expected {:?}",
                obs.label, obs.actual_focus, obs.expected_focus
            )));
        }
        let has_expected_ui = obs
            .inspector_texts
            .iter()
            .any(|t| t.contains(&obs.expected_inspector_text));
        if !has_expected_ui {
            return Err(StepError::Assertion(format!(
                "inspector panel for '{}' missing expected control text '{}' (rendered: {:?})",
                obs.label,
                obs.expected_inspector_text,
                obs.inspector_texts.iter().take(12).collect::<Vec<_>>()
            )));
        }
    }
    Ok(())
}

pub(super) fn then_verify_browser_selection_focuses_inspectors(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_browser_selection_observations(&world.gui_state.browser_observations)
}

// ── Drag-and-drop reordering & cross-section rejection ───────────────────────────────────────────

pub(in crate::steps::gui) fn given_project_with_multiple_reorderable_sections(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_project_with_multiple_reorderable_sections")?;
    let suffix = world.rng.u32_range("drag_suffix", 100, 999);
    let mut project = ProjectDocument::new(format!("Drag Reorder Job {suffix}"));

    // 3 Setups (Setup 2 carries over from Setup 1)
    let mut s1 = Setup::new("setup_1", format!("Setup 1 {suffix}"), WorkOffsetSlot::G54);
    let mut op1 = Operation::new("op_1", "Rough 1", OperationKind::Pocket2D);
    op1.runtime_status = OperationStatus::Clean;
    let mut op2 = Operation::new("op_2", "Rough 2", OperationKind::Pocket2D);
    op2.runtime_status = OperationStatus::Clean;
    let mut op3 = Operation::new("op_3", "Rest Finish", OperationKind::Contour2D);
    op3.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op3.runtime_status = OperationStatus::Clean;
    s1.operations = vec![op1, op2, op3];
    s1.fixtures = vec![
        FixtureBody::default_vise("fix_1", "Vise A"),
        FixtureBody::default_spoilboard("fix_2", "Spoilboard B"),
    ];

    let mut s2 = Setup::new("setup_2", format!("Setup 2 {suffix}"), WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut s2_op = Operation::new("s2_op1", "Flipped Finish", OperationKind::Contour2D);
    s2_op.runtime_status = OperationStatus::Clean;
    s2.operations.push(s2_op);

    let s3 = Setup::new("setup_3", format!("Setup 3 {suffix}"), WorkOffsetSlot::G56);
    project.setups = vec![s1, s2, s3];

    project.sketches = vec![
        SketchLayer::new("sk_1", "Sketch Alpha", "setup_1"),
        SketchLayer::new("sk_2", "Sketch Beta", "setup_1"),
    ];
    project.avoid_regions = vec![
        SharedAvoidRegion::new("avoid_1", "Clamp North"),
        SharedAvoidRegion::new("avoid_2", "Clamp South"),
    ];

    world.install_project(project);
    Ok(())
}

pub(super) fn when_reorder_within_sections(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc_in, history) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut doc_session = ProjectSession::from_parts(doc_in, history);
    let mut obs = DragReorderObservations::default();

    // 1. Reorder Setup: move setup_3 (idx 2) before setup_2 (slot 1) -> focus follows setup_2 to idx 2
    let mut active_setup = 1usize;
    let mut setup_focus = InspectorFocus::Setup { setup_idx: 1 };
    if move_setup_to_slot(&mut doc_session, 2, 1, &mut active_setup, &mut setup_focus).is_none() {
        world.install_session(doc_session);
        return Err(StepError::Execution(
            "move_setup_to_slot(2 -> slot 1) returned None".to_string(),
        ));
    }
    obs.setup_order_after = doc_session
        .doc()
        .setups
        .iter()
        .map(|s| s.id.clone())
        .collect();
    obs.expected_setup_order = vec![
        "setup_1".to_string(),
        "setup_3".to_string(),
        "setup_2".to_string(),
    ];
    obs.setup_focus_after = Some(setup_focus);
    obs.expected_setup_focus = Some(InspectorFocus::Setup { setup_idx: 2 });
    obs.carryover_op_dirty =
        doc_session.doc().setups[2].operations[0].runtime_status == OperationStatus::Dirty;

    // 2. Reorder Operations in Setup 0: move op_2 (idx 1) after op_3 (slot 3) -> Rest op becomes Dirty
    let op_reorder_res = doc_session.execute(ProjectCommand::ReorderOperation {
        setup_idx: 0,
        from_idx: 1,
        to_slot: 3,
    });
    if let Err(e) = op_reorder_res {
        world.install_session(doc_session);
        return Err(StepError::Execution(format!(
            "ReorderOperation failed: {e}"
        )));
    }
    obs.op_order_after = doc_session.doc().setups[0]
        .operations
        .iter()
        .map(|o| o.id.clone())
        .collect();
    obs.expected_op_order = vec!["op_1".to_string(), "op_3".to_string(), "op_2".to_string()];
    obs.rest_op_dirty =
        doc_session.doc().setups[0].operations[1].runtime_status == OperationStatus::Dirty;

    // 3. Reorder Sketches: move sk_1 (idx 0) to end (slot 2) -> focus tracks sk_1 to idx 1
    let mut sk_focus = InspectorFocus::Sketch { sketch_idx: 0 };
    let _ = move_sketch_to_slot(&mut doc_session, 0, 2, &mut sk_focus);
    obs.sketch_order_after = doc_session
        .doc()
        .sketches
        .iter()
        .map(|s| s.id.clone())
        .collect();
    obs.expected_sketch_order = vec!["sk_2".to_string(), "sk_1".to_string()];
    obs.sketch_focus_after = Some(sk_focus);

    // 4. Reorder Keep-Out Regions: move avoid_2 (idx 1) to front (slot 0) -> focus tracks avoid_2 to idx 0
    let mut av_focus = InspectorFocus::KeepOutRegion { region_idx: 1 };
    let _ = move_avoid_region_to_slot(&mut doc_session, 1, 0, &mut av_focus);
    obs.avoid_order_after = doc_session
        .doc()
        .avoid_regions
        .iter()
        .map(|a| a.id.clone())
        .collect();
    obs.expected_avoid_order = vec!["avoid_2".to_string(), "avoid_1".to_string()];
    obs.avoid_focus_after = Some(av_focus);

    // 5. Reorder Fixtures: move fix_1 (idx 0) to end (slot 2) -> selection tracks fix_1 to idx 1
    let mut sel_fix = Some(0usize);
    let _ = move_fixture_to_slot(&mut doc_session, 0, 0, 2, &mut sel_fix);
    obs.fixture_order_after = doc_session.doc().setups[0]
        .fixtures
        .iter()
        .map(|f| f.id.clone())
        .collect();
    obs.expected_fixture_order = vec!["fix_2".to_string(), "fix_1".to_string()];
    obs.fixture_sel_after = sel_fix;

    world.install_session(doc_session);
    world.gui_state.drag_obs = obs;
    Ok(())
}

pub(super) fn when_attempt_cross_section_drops(world: &mut BddWorld) -> Result<(), StepError> {
    // Attempt cross-section drops via resolve_drop_slot_for_section (MUST all return None!)
    let row_h = world.rng.f64_step("drag_row_height_px", 20.0, 28.0, 2.0) as f32;
    let rects = vec![
        Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(220.0, row_h)),
        Rect::from_min_size(Pos2::new(0.0, row_h + 1.0), egui::vec2(220.0, row_h)),
    ];
    let probe_pos = Pos2::new(60.0, row_h * 0.4);

    world.gui_state.drag_obs.cross_section_slots = vec![
        (
            "Operation(Setup 0) -> Operation(Setup 1)",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Operations { setup_idx: 0 },
                    item_idx: 0,
                },
                DragSection::Operations { setup_idx: 1 },
                &rects,
                probe_pos,
            ),
        ),
        (
            "Operation -> Fixtures",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Operations { setup_idx: 0 },
                    item_idx: 0,
                },
                DragSection::Fixtures { setup_idx: 0 },
                &rects,
                probe_pos,
            ),
        ),
        (
            "Sketch -> Keep-Out Regions",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Sketches,
                    item_idx: 0,
                },
                DragSection::AvoidRegions,
                &rects,
                probe_pos,
            ),
        ),
        (
            "Setup -> Sketches",
            resolve_drop_slot_for_section(
                DraggedTreeItem {
                    section: DragSection::Setups,
                    item_idx: 0,
                },
                DragSection::Sketches,
                &rects,
                probe_pos,
            ),
        ),
    ];
    Ok(())
}

/// Verifies same-section reordering results and focus preservation.
pub fn verify_same_section_reorder_order(obs: &DragReorderObservations) -> Result<(), StepError> {
    if obs.setup_order_after != obs.expected_setup_order {
        return Err(StepError::Assertion(format!(
            "setup order {:?} != expected {:?}",
            obs.setup_order_after, obs.expected_setup_order
        )));
    }
    if !obs.carryover_op_dirty {
        return Err(StepError::Assertion(
            "carryover-dependent setup operation was not marked out-of-date after setup reorder"
                .to_string(),
        ));
    }
    if obs.op_order_after != obs.expected_op_order || !obs.rest_op_dirty {
        return Err(StepError::Assertion(format!(
            "operation reorder failed (order={:?}, rest_dirty={})",
            obs.op_order_after, obs.rest_op_dirty
        )));
    }
    if obs.sketch_order_after != obs.expected_sketch_order {
        return Err(StepError::Assertion(format!(
            "sketch reorder order mismatch: {:?} != {:?}",
            obs.sketch_order_after, obs.expected_sketch_order
        )));
    }
    if obs.avoid_order_after != obs.expected_avoid_order {
        return Err(StepError::Assertion(format!(
            "keep-out region reorder order mismatch: {:?} != {:?}",
            obs.avoid_order_after, obs.expected_avoid_order
        )));
    }
    if obs.fixture_order_after != obs.expected_fixture_order {
        return Err(StepError::Assertion(format!(
            "fixture reorder order mismatch: {:?} != {:?}",
            obs.fixture_order_after, obs.expected_fixture_order
        )));
    }
    Ok(())
}

pub fn verify_same_section_reorder_focus(obs: &DragReorderObservations) -> Result<(), StepError> {
    if obs.setup_focus_after != obs.expected_setup_focus {
        return Err(StepError::Assertion(format!(
            "setup focus {:?} != expected {:?}",
            obs.setup_focus_after, obs.expected_setup_focus
        )));
    }
    if obs.sketch_focus_after != Some(InspectorFocus::Sketch { sketch_idx: 1 }) {
        return Err(StepError::Assertion(format!(
            "sketch reorder focus mismatch: {:?}",
            obs.sketch_focus_after
        )));
    }
    if obs.avoid_focus_after != Some(InspectorFocus::KeepOutRegion { region_idx: 0 }) {
        return Err(StepError::Assertion(format!(
            "keep-out region reorder focus mismatch: {:?}",
            obs.avoid_focus_after
        )));
    }
    if obs.fixture_sel_after != Some(1) {
        return Err(StepError::Assertion(format!(
            "fixture reorder selection mismatch: {:?}",
            obs.fixture_sel_after
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_same_section_reorder_observations(
    obs: &DragReorderObservations,
) -> Result<(), StepError> {
    verify_same_section_reorder_order(obs)?;
    verify_same_section_reorder_focus(obs)
}

/// Verifies every cross-section drop attempt was rejected (`None`).
pub fn verify_cross_section_drops_rejected(obs: &DragReorderObservations) -> Result<(), StepError> {
    if obs.cross_section_slots.is_empty() {
        return Err(StepError::Assertion(
            "no cross-section drop checks recorded".to_string(),
        ));
    }
    for (label, slot) in &obs.cross_section_slots {
        if slot.is_some() {
            return Err(StepError::Assertion(format!(
                "cross-section drop '{label}' must be rejected (None), got {slot:?}"
            )));
        }
    }
    Ok(())
}

/// Verifies same-section reordering results, focus preservation, and cross-section drop rejection.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_drag_reorder_observations(obs: &DragReorderObservations) -> Result<(), StepError> {
    verify_same_section_reorder_observations(obs)?;
    verify_cross_section_drops_rejected(obs)
}

pub(super) fn then_verify_same_section_reorder_order(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_same_section_reorder_order(&world.gui_state.drag_obs)
}

pub(super) fn then_verify_same_section_reorder_focus(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_same_section_reorder_focus(&world.gui_state.drag_obs)
}

pub(super) fn then_verify_cross_section_drops_rejected(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_cross_section_drops_rejected(&world.gui_state.drag_obs)
}

// ── Undo/Redo document history ───────────────────────────────────────────────────────────────────

pub(super) fn given_project_with_undo_history(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_undo_history")?;
    let suffix = world.rng.u32_range("undo_job_suffix", 100, 999);
    let project = ProjectDocument::new(format!("Undo History Job {suffix}"));
    world.gui_state.history = Some(UndoHistory::new(32));
    world.gui_state.history_snaps = vec![project.clone()];
    world.gui_state.history_checks.clear();
    world.install_project(project);
    Ok(())
}

pub(super) fn given_sequential_edits_applied_and_undone(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    when_perform_sequential_project_edits(world)?;
    when_undo_recent_project_edits(world)
}

pub(super) fn given_sequential_edits_undone_and_redone(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    given_sequential_edits_applied_and_undone(world)?;
    when_redo_undone_project_edit(world)
}

pub(super) fn given_branching_edit_applied(world: &mut BddWorld) -> Result<(), StepError> {
    when_apply_branching_project_edit(world)
}

pub(super) fn when_perform_sequential_project_edits(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix_a = world.rng.u32_range("undo_edit_a", 10, 99);
    let suffix_b = world.rng.u32_range("undo_edit_b", 100, 199);
    let suffix_c = world.rng.u32_range("undo_edit_c", 200, 299);
    let (mut project, proj_hist) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let res = (|| -> Result<(), StepError> {
        let history = world
            .gui_state
            .history
            .as_mut()
            .ok_or_else(|| StepError::MissingState("history".to_string()))?;

        // Edit 1: add a sketch
        history.record_before_edit("Add Sketch", None, &project);
        project.sketches.push(SketchLayer::new(
            "sk_u1",
            format!("Sketch {suffix_a}"),
            "setup_1",
        ));
        world.gui_state.history_snaps.push(project.clone());

        // Edit 2: add an operation
        history.record_before_edit("Add Operation", None, &project);
        project.setups[0].operations.push(Operation::new(
            "op_u2",
            format!("Facing {suffix_b}"),
            OperationKind::Facing,
        ));
        world.gui_state.history_snaps.push(project.clone());

        // Edit 3: add a second setup
        history.record_before_edit("Add Setup", None, &project);
        project.setups.push(Setup::new(
            "setup_u3",
            format!("Setup 2 {suffix_c}"),
            WorkOffsetSlot::G55,
        ));
        world.gui_state.history_snaps.push(project.clone());
        Ok(())
    })();
    world.restore_project_parts(project, proj_hist);
    res
}

pub(super) fn when_invoke_history_action(
    world: &mut BddWorld,
    action: HistoryAction,
) -> Result<(), StepError> {
    match action {
        HistoryAction::Undo => when_invoke_undo(world),
        HistoryAction::Redo => when_redo_undone_project_edit(world),
    }
}

fn when_invoke_undo(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(hook) = world.gui_state.inspectors_modals.undo_hook {
        return hook(world);
    }
    if world.gui_state.rename_capture.is_some() || world.gui_state.menu_capture.is_some() {
        return super::super::browser_controls::when_invoke_undo_in_browser(world);
    }
    if world.materials.pre_apply_project.is_some() {
        return crate::steps::materials::when_invoke_undo_to_restore_prior_cutting_preset(world);
    }
    if world.cursor.pending_undo_target == Some(crate::context::UndoTarget::Setup2ModelPose) {
        return crate::steps::orientation_workholding::undo_setup2_model_pose(world);
    }
    if world.gui_state.vp_measure.is_some() {
        return super::super::session_and_viewport::when_undo_measured_bottom_height(world);
    }
    if world.gui_state.swap_history.is_some() {
        return when_undo_machine_switch_tool_swap(world);
    }
    when_undo_recent_project_edits(world)
}

fn when_undo_recent_project_edits(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, proj_hist) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let res = (|| -> Result<(), StepError> {
        let history = world
            .gui_state
            .history
            .as_mut()
            .ok_or_else(|| StepError::MissingState("history".to_string()))?;
        if world.gui_state.history_snaps.len() < 4 {
            return Err(StepError::MissingState("history_snaps".to_string()));
        }
        let snap_1 = &world.gui_state.history_snaps[1];
        let snap_2 = &world.gui_state.history_snaps[2];

        if history.peek_undo_label() == Some("Rename Project Branch") {
            let label = history.undo(&mut project);
            world.gui_state.history_undo_branch_restored =
                label.as_deref() == Some("Rename Project Branch") && project == *snap_2;
            return Ok(());
        }

        // Undo Edit 3 -> must equal snap_2
        let u3 = history.undo(&mut project);
        world.gui_state.history_checks.push((
            "undo edit 3 label".to_string(),
            u3.as_deref() == Some("Add Setup"),
        ));
        world
            .gui_state
            .history_checks
            .push(("undo edit 3 state".to_string(), project == *snap_2));

        // Undo Edit 2 -> must equal snap_1
        let u2 = history.undo(&mut project);
        world.gui_state.history_checks.push((
            "undo edit 2 label".to_string(),
            u2.as_deref() == Some("Add Operation"),
        ));
        world
            .gui_state
            .history_checks
            .push(("undo edit 2 state".to_string(), project == *snap_1));
        Ok(())
    })();
    world.restore_project_parts(project, proj_hist);
    res
}

fn when_redo_undone_project_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, proj_hist) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let res = (|| -> Result<(), StepError> {
        let history = world
            .gui_state
            .history
            .as_mut()
            .ok_or_else(|| StepError::MissingState("history".to_string()))?;
        if world.gui_state.history_snaps.len() < 3 {
            return Err(StepError::MissingState("history_snaps".to_string()));
        }
        let snap_2 = &world.gui_state.history_snaps[2];

        // Redo Edit 2 -> must equal snap_2 (while Edit 3 remains on redo stack!)
        let r2 = history.redo(&mut project);
        world.gui_state.history_checks.push((
            "redo edit 2 label".to_string(),
            r2.as_deref() == Some("Add Operation"),
        ));
        world
            .gui_state
            .history_checks
            .push(("redo edit 2 state".to_string(), project == *snap_2));
        world.gui_state.history_checks.push((
            "redo edit 3 still pending before branch".to_string(),
            history.can_redo() && history.peek_redo_label() == Some("Add Setup"),
        ));
        Ok(())
    })();
    world.restore_project_parts(project, proj_hist);
    res
}

pub(super) fn when_apply_branching_project_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix_branch = world.rng.u32_range("undo_edit_branch", 200, 299);
    let (mut project, proj_hist) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let res = (|| -> Result<(), StepError> {
        let history = world
            .gui_state
            .history
            .as_mut()
            .ok_or_else(|| StepError::MissingState("history".to_string()))?;
        if world.gui_state.history_snaps.len() < 3 {
            return Err(StepError::MissingState("history_snaps".to_string()));
        }

        // New branching edit from snap_2 -> MUST clear remaining redo stack and stay at branched state!
        history.record_before_edit("Rename Project Branch", None, &project);
        project.project_name = format!("Branched Job {suffix_branch}");
        world.gui_state.history_can_redo_after_branch = history.can_redo();
        world.gui_state.history_redo_label_after_branch =
            history.peek_redo_label().map(str::to_string);
        Ok(())
    })();
    world.restore_project_parts(project, proj_hist);
    res
}

/// Verifies the current project document matches an expected snapshot.
pub fn verify_current_project_matches_snapshot(
    current: &ProjectDocument,
    expected: &ProjectDocument,
    context: &str,
) -> Result<(), StepError> {
    if current != expected {
        return Err(StepError::Assertion(format!(
            "current project state does not match expected {context} snapshot"
        )));
    }
    Ok(())
}

/// Verifies the remaining undone edit stays available on the current redo stack.
pub fn verify_redo_stack_pending(
    can_redo: bool,
    peek_label: Option<&str>,
    expected_label: &str,
) -> Result<(), StepError> {
    if !can_redo || peek_label != Some(expected_label) {
        return Err(StepError::Assertion(format!(
            "expected redo stack to retain '{expected_label}', got can_redo={can_redo} label={peek_label:?}"
        )));
    }
    Ok(())
}

/// Verifies Undo/Redo state restoration checks (without requiring a branching edit).
#[cfg(test)]
pub fn verify_undo_redo_sequence_checks(checks: &[(String, bool)]) -> Result<(), StepError> {
    if checks.is_empty() {
        return Err(StepError::Assertion(
            "no undo/redo checks recorded".to_string(),
        ));
    }
    for (label, ok) in checks {
        if !ok {
            return Err(StepError::Assertion(format!(
                "Undo/Redo check failed: {label}"
            )));
        }
    }
    Ok(())
}

/// Verifies Undo/Redo state restoration across edits and branch undo.
#[cfg(test)]
pub fn verify_undo_redo_state_checks(
    checks: &[(String, bool)],
    undo_branch_restored: bool,
) -> Result<(), StepError> {
    verify_undo_redo_sequence_checks(checks)?;
    if !undo_branch_restored {
        return Err(StepError::Assertion(
            "undoing the branching edit did not restore the pre-branch project state".to_string(),
        ));
    }
    Ok(())
}

/// Verifies a branching edit cleared any remaining Redo stack.
pub fn verify_branch_clears_redo_stack(
    can_redo_after_branch: bool,
    redo_label_after_branch: Option<&str>,
) -> Result<(), StepError> {
    if can_redo_after_branch || redo_label_after_branch.is_some() {
        return Err(StepError::Assertion(format!(
            "branching edit did not clear Redo stack (can_redo={can_redo_after_branch}, label={redo_label_after_branch:?})"
        )));
    }
    Ok(())
}

/// Verifies Undo/Redo state restoration and Redo-stack clearing after a branching edit.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_undo_redo_history(
    checks: &[(String, bool)],
    can_redo_after_branch: bool,
    redo_label_after_branch: Option<&str>,
    undo_branch_restored: bool,
) -> Result<(), StepError> {
    verify_undo_redo_state_checks(checks, undo_branch_restored)?;
    verify_branch_clears_redo_stack(can_redo_after_branch, redo_label_after_branch)
}

pub(super) fn then_verify_current_project_matches_pre_edit(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let current = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .gui_state
        .history_snaps
        .get(1)
        .ok_or_else(|| StepError::MissingState("history_snaps[1]".to_string()))?;
    verify_current_project_matches_snapshot(current, expected, "pre-edit")
}

pub(super) fn then_verify_current_project_matches_reapplied_edit(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let current = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .gui_state
        .history_snaps
        .get(2)
        .ok_or_else(|| StepError::MissingState("history_snaps[2]".to_string()))?;
    verify_current_project_matches_snapshot(current, expected, "re-applied edit")
}

pub(super) fn then_verify_remaining_undone_edit_on_redo_stack(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let history = world
        .gui_state
        .history
        .as_ref()
        .ok_or_else(|| StepError::MissingState("history".to_string()))?;
    verify_redo_stack_pending(history.can_redo(), history.peek_redo_label(), "Add Setup")
}

pub(super) fn then_verify_branching_edit_clears_redo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let history = world
        .gui_state
        .history
        .as_ref()
        .ok_or_else(|| StepError::MissingState("history".to_string()))?;
    verify_branch_clears_redo_stack(history.can_redo(), history.peek_redo_label())
}

pub(super) fn then_verify_current_project_matches_pre_branch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let current = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .gui_state
        .history_snaps
        .get(2)
        .ok_or_else(|| StepError::MissingState("history_snaps[2]".to_string()))?;
    verify_current_project_matches_snapshot(current, expected, "pre-branch")
}
