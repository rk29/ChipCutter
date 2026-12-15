//! Project Browser selection & inspector focus, drag-and-drop reordering with strict cross-section
//! rejection, Undo/Redo document history, parametric formula expression input & unit conversion,
//! interactive machine-switch tool swap, and 3D viewport picking BDD steps.

use std::sync::Arc;

use chip_cad::{FaceId, SurfaceKind};
use chip_cam::{
    FixtureBody, GeometrySelectionItem, Operation, OperationKind, OperationStatus,
    RestMachiningMode, Setup, SharedAvoidRegion, WorkOffsetSlot,
};
use chip_gui::{
    ExpressionInput,
    panels::{
        GeometryPickTarget, InspectorFocus, ViewportPickMode,
        browser::{
            DragSection, DraggedTreeItem, move_avoid_region_to_slot, move_fixture_to_slot,
            move_operation_to_slot, move_setup_to_slot, move_sketch_to_slot,
            resolve_drop_slot_for_section,
        },
        machine_tool_swap::MachineToolSwapModalState,
    },
    theme::AppTheme,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{
    DVec3, DisplayUnit, EvalContext, MM_PER_INCH, ParamLength, Ray3, evaluate_length_mm,
};
use chip_project::{
    MachineToolSwapPlan, MachineToolSwapSummary, ModelEntry, ProjectDocument, ToolSwapChoice,
    ToolpathCache, UndoHistory, compute_sha256_hex,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, ToolId, default_starter_tool_library};
use egui::{Pos2, Rect};

use super::state::{BrowserGeneratedNames, BrowserSelectObservation, DragReorderObservations};
use crate::{
    builders::gui_harness::{
        HeadlessBrowserSession, click_primary, find_text_rect, find_text_rect_containing,
        new_headless_app, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        params::{FormulaInputKind, HistoryAction, ViewportPickRole},
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // File 6: browser_tree_and_reordering.feature
    reg.when(
        "I select each item row in the Project Browser",
        when_select_each_item_row_in_browser,
    );
    reg.then(
        "each browser selection focuses the corresponding inspector panel and displays its controls",
        then_verify_browser_selection_focuses_inspectors,
    );

    reg.when(
        "I reorder items within their own sections in the Project Browser",
        when_reorder_within_sections,
    );
    reg.when(
        "I attempt cross-section drops between unrelated Project Browser sections",
        when_attempt_cross_section_drops,
    );
    reg.then(
        "same-section drag-and-drop reordering updates item order and preserves selection focus",
        then_verify_same_section_reordering,
    );
    reg.then(
        "every cross-section drop in the Project Browser is rejected",
        then_verify_cross_section_drops_rejected,
    );

    // Shared canonical Undo/Redo history step
    reg.when_param(
        "I invoke {action:HistoryAction}",
        when_invoke_history_action,
    );

    // File 7: undo_redo_document_history.feature
    reg.given(
        "an open project with Undo/Redo document history",
        given_project_with_undo_history,
    );
    reg.when(
        "I perform sequential project edits to the open project",
        when_perform_sequential_project_edits,
    );
    reg.when(
        "I apply a new branching edit to the project",
        when_apply_branching_project_edit,
    );
    reg.then(
        "the new branching edit clears the remaining Redo history",
        then_verify_branching_edit_clears_redo,
    );

    // File 8: expression_input_and_units.feature
    reg.given(
        "a formula expression input configured with generated cutting tool and stock variables",
        given_expression_input_with_scoped_vars,
    );
    reg.when_param(
        "I enter {kind:FormulaInputKind} into the input",
        when_enter_formula_input,
    );
    reg.then(
        "the valid mixed-unit and variable expressions evaluate to exact lengths",
        then_verify_valid_expressions_evaluated,
    );
    reg.then(
        "the invalid formula expression reports an error without corrupting the stored value",
        then_verify_invalid_expression_safe,
    );

    // File 9: machine_switch_tool_swap.feature
    reg.given(
        "a project with operations using cutting tools from a source machine profile and a different target machine profile",
        given_project_for_machine_switch_tool_swap,
    );
    reg.when(
        "I initiate a target machine switch to review proposed tool replacements",
        when_initiate_machine_switch_tool_swap,
    );
    reg.when(
        "I confirm the proposed machine switch and tool replacements",
        when_confirm_machine_switch_tool_swap,
    );
    reg.then(
        "compatible tool replacements are proposed for every affected cutting tool",
        then_verify_tool_swap_proposals,
    );
    reg.then(
        "the affected operations switch to the target machine tools and require regeneration",
        then_verify_tool_swap_applied_and_dirty,
    );
    reg.then(
        "unused replaced cutting tools are pruned from the project",
        then_verify_tool_swap_pruned_unused,
    );

    // File 10: viewport_picking_and_camera.feature
    reg.given(
        "an open CAD model with planar faces and cylindrical through-holes in the 3D viewport",
        given_open_cad_model_in_3d_viewport,
    );
    reg.when_param(
        "I pick a planar face and a cylindrical bore in the 3D viewport for {role:ViewportPickRole} targets",
        when_pick_face_and_bore_for_targets,
    );
    reg.then_param(
        "the {role:ViewportPickRole} target viewport picks bind the exact targeted planar face and cylindrical bore",
        then_verify_viewport_picks_for_role,
    );
}

fn when_enter_formula_input(world: &mut BddWorld, kind: FormulaInputKind) -> Result<(), StepError> {
    match kind {
        FormulaInputKind::ValidMixedUnitAndVariables => when_enter_valid_expressions(world),
        FormulaInputKind::InvalidExpression => when_enter_invalid_expression(world),
        FormulaInputKind::TrigAndAngleFormulas => {
            super::formula_functions_p45::when_enter_trig_and_angle_formulas(world)
        }
        FormulaInputKind::MinMaxSqrtAbsFormulas => {
            super::formula_functions_p45::when_enter_min_max_sqrt_abs_formulas(world)
        }
        FormulaInputKind::ImperialDefaultUnitFormulas => {
            super::formula_functions_p45::when_enter_imperial_default_formulas(world)
        }
        FormulaInputKind::InvalidMathDiagnosticFormulas => {
            super::formula_functions_p45::when_enter_invalid_math_diagnostic_formulas(world)
        }
    }
}

fn when_pick_face_and_bore_for_targets(
    world: &mut BddWorld,
    role: ViewportPickRole,
) -> Result<(), StepError> {
    match role {
        ViewportPickRole::Cutting => when_pick_face_and_bore_for_cutting_targets(world),
        ViewportPickRole::KeepOut => when_pick_face_and_bore_for_keepout_targets(world),
    }
}

fn then_verify_viewport_picks_for_role(
    world: &mut BddWorld,
    role: ViewportPickRole,
) -> Result<(), StepError> {
    match role {
        ViewportPickRole::Cutting => then_verify_cutting_viewport_picks(world),
        ViewportPickRole::KeepOut => then_verify_keepout_viewport_picks(world),
    }
}

// ── Shared headless egui helpers ────────────────────────────────────────────────────────────────

// ── Project Browser selection -> inspector focus ─────────────────────────────────────────────────

pub(super) fn given_rich_project_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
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

    world.project = Some(project);
    world.gui_state.browser_names = names;
    Ok(())
}

fn when_select_each_item_row_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let names = world.gui_state.browser_names.clone();
    let mut h = HeadlessBrowserSession::new()
        .with_screen_size(380.0, 960.0)
        .with_time_step(0.1);

    let shapes = h.step_browser(project, Vec::new());
    // Expand Project Tools folder so tool row is visible
    let tools_hdr = find_text_rect_containing(&shapes, "Project Tools (").ok_or_else(|| {
        StepError::Execution("Project Tools folder not rendered in browser".to_string())
    })?;
    let _ = h.step_browser(
        project,
        click_primary(Pos2::new(tools_hdr.left() - 26.5, tools_hdr.center().y)),
    );
    let shapes = h.step_browser(project, Vec::new());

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
        let _ = h.step_browser(project, click_primary(rect.center()));
        let actual_focus = h.focus;
        let inspector_texts = h.render_focused_inspector(project);
        observations.push(BrowserSelectObservation {
            label: needle,
            expected_focus,
            actual_focus,
            expected_inspector_text: expected_inspector_text.to_string(),
            inspector_texts,
        });
    }

    world.gui_state.browser_observations = observations;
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

fn then_verify_browser_selection_focuses_inspectors(world: &mut BddWorld) -> Result<(), StepError> {
    verify_browser_selection_observations(&world.gui_state.browser_observations)
}

// ── Drag-and-drop reordering & cross-section rejection ───────────────────────────────────────────

pub(super) fn given_project_with_multiple_reorderable_sections(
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

    world.project = Some(project);
    Ok(())
}

fn when_reorder_within_sections(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut obs = DragReorderObservations::default();

    // 1. Reorder Setup: move setup_3 (idx 2) before setup_2 (slot 1) -> focus follows setup_2 to idx 2
    let mut active_setup = 1usize;
    let mut setup_focus = InspectorFocus::Setup { setup_idx: 1 };
    let _ = move_setup_to_slot(project, 2, 1, &mut active_setup, &mut setup_focus);
    obs.setup_order_after = project.setups.iter().map(|s| s.id.clone()).collect();
    obs.expected_setup_order = vec![
        "setup_1".to_string(),
        "setup_3".to_string(),
        "setup_2".to_string(),
    ];
    obs.setup_focus_after = Some(setup_focus);
    obs.expected_setup_focus = Some(InspectorFocus::Setup { setup_idx: 2 });
    obs.carryover_op_dirty =
        project.setups[2].operations[0].runtime_status == OperationStatus::Dirty;

    // 2. Reorder Operations in Setup 0: move op_2 (idx 1) after op_3 (slot 3) -> Rest op becomes Dirty
    let _ = move_operation_to_slot(&mut project.setups[0], 1, 3);
    obs.op_order_after = project.setups[0]
        .operations
        .iter()
        .map(|o| o.id.clone())
        .collect();
    obs.expected_op_order = vec!["op_1".to_string(), "op_3".to_string(), "op_2".to_string()];
    obs.rest_op_dirty = project.setups[0].operations[1].runtime_status == OperationStatus::Dirty;

    // 3. Reorder Sketches: move sk_1 (idx 0) to end (slot 2) -> focus tracks sk_1 to idx 1
    let mut sk_focus = InspectorFocus::Sketch { sketch_idx: 0 };
    let _ = move_sketch_to_slot(project, 0, 2, &mut sk_focus);
    obs.sketch_order_after = project.sketches.iter().map(|s| s.id.clone()).collect();
    obs.expected_sketch_order = vec!["sk_2".to_string(), "sk_1".to_string()];
    obs.sketch_focus_after = Some(sk_focus);

    // 4. Reorder Keep-Out Regions: move avoid_2 (idx 1) to front (slot 0) -> focus tracks avoid_2 to idx 0
    let mut av_focus = InspectorFocus::KeepOutRegion { region_idx: 1 };
    let _ = move_avoid_region_to_slot(project, 1, 0, &mut av_focus);
    obs.avoid_order_after = project.avoid_regions.iter().map(|a| a.id.clone()).collect();
    obs.expected_avoid_order = vec!["avoid_2".to_string(), "avoid_1".to_string()];
    obs.avoid_focus_after = Some(av_focus);

    // 5. Reorder Fixtures: move fix_1 (idx 0) to end (slot 2) -> selection tracks fix_1 to idx 1
    let mut sel_fix = Some(0usize);
    let _ = move_fixture_to_slot(project, 0, 0, 2, &mut sel_fix);
    obs.fixture_order_after = project.setups[0]
        .fixtures
        .iter()
        .map(|f| f.id.clone())
        .collect();
    obs.expected_fixture_order = vec!["fix_2".to_string(), "fix_1".to_string()];
    obs.fixture_sel_after = sel_fix;

    world.gui_state.drag_obs = obs;
    Ok(())
}

fn when_attempt_cross_section_drops(world: &mut BddWorld) -> Result<(), StepError> {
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
pub fn verify_same_section_reorder_observations(
    obs: &DragReorderObservations,
) -> Result<(), StepError> {
    if obs.setup_order_after != obs.expected_setup_order {
        return Err(StepError::Assertion(format!(
            "setup order {:?} != expected {:?}",
            obs.setup_order_after, obs.expected_setup_order
        )));
    }
    if obs.setup_focus_after != obs.expected_setup_focus {
        return Err(StepError::Assertion(format!(
            "setup focus {:?} != expected {:?}",
            obs.setup_focus_after, obs.expected_setup_focus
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
    if obs.sketch_order_after != obs.expected_sketch_order
        || obs.sketch_focus_after != Some(InspectorFocus::Sketch { sketch_idx: 1 })
    {
        return Err(StepError::Assertion(format!(
            "sketch reorder failed (order={:?}, focus={:?})",
            obs.sketch_order_after, obs.sketch_focus_after
        )));
    }
    if obs.avoid_order_after != obs.expected_avoid_order
        || obs.avoid_focus_after != Some(InspectorFocus::KeepOutRegion { region_idx: 0 })
    {
        return Err(StepError::Assertion(format!(
            "keep-out region reorder failed (order={:?}, focus={:?})",
            obs.avoid_order_after, obs.avoid_focus_after
        )));
    }
    if obs.fixture_order_after != obs.expected_fixture_order || obs.fixture_sel_after != Some(1) {
        return Err(StepError::Assertion(format!(
            "fixture reorder failed (order={:?}, sel={:?})",
            obs.fixture_order_after, obs.fixture_sel_after
        )));
    }
    Ok(())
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

fn then_verify_same_section_reordering(world: &mut BddWorld) -> Result<(), StepError> {
    verify_same_section_reorder_observations(&world.gui_state.drag_obs)
}

fn then_verify_cross_section_drops_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    verify_cross_section_drops_rejected(&world.gui_state.drag_obs)
}

// ── Undo/Redo document history ───────────────────────────────────────────────────────────────────

fn given_project_with_undo_history(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_undo_history")?;
    let suffix = world.rng.u32_range("undo_job_suffix", 100, 999);
    let project = ProjectDocument::new(format!("Undo History Job {suffix}"));
    world.gui_state.history = Some(UndoHistory::new(32));
    world.gui_state.history_snaps = vec![project.clone()];
    world.gui_state.history_checks.clear();
    world.project = Some(project);
    Ok(())
}

fn when_perform_sequential_project_edits(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix_a = world.rng.u32_range("undo_edit_a", 10, 99);
    let suffix_b = world.rng.u32_range("undo_edit_b", 100, 199);
    let suffix_c = world.rng.u32_range("undo_edit_c", 200, 299);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let history = world
        .gui_state
        .history
        .as_mut()
        .ok_or_else(|| StepError::MissingState("history".to_string()))?;

    // Edit 1: add a sketch
    history.record_before_edit("Add Sketch", None, project);
    project.sketches.push(SketchLayer::new(
        "sk_u1",
        format!("Sketch {suffix_a}"),
        "setup_1",
    ));
    world.gui_state.history_snaps.push(project.clone());

    // Edit 2: add an operation
    history.record_before_edit("Add Operation", None, project);
    project.setups[0].operations.push(Operation::new(
        "op_u2",
        format!("Facing {suffix_b}"),
        OperationKind::Facing,
    ));
    world.gui_state.history_snaps.push(project.clone());

    // Edit 3: add a second setup
    history.record_before_edit("Add Setup", None, project);
    project.setups.push(Setup::new(
        "setup_u3",
        format!("Setup 2 {suffix_c}"),
        WorkOffsetSlot::G55,
    ));
    world.gui_state.history_snaps.push(project.clone());
    Ok(())
}

fn when_invoke_history_action(
    world: &mut BddWorld,
    action: HistoryAction,
) -> Result<(), StepError> {
    match action {
        HistoryAction::Undo => when_invoke_undo(world),
        HistoryAction::Redo => when_redo_undone_project_edit(world),
    }
}

fn when_invoke_undo(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = super::inspectors_modals::try_invoke_p44_m6_undo(world) {
        return res;
    }
    if world.gui_state.rename_capture.is_some() || world.gui_state.menu_capture.is_some() {
        return super::browser_controls::when_invoke_undo_in_browser(world);
    }
    if world.materials.pre_apply_project.is_some() {
        return crate::steps::materials::when_invoke_undo_to_restore_prior_cutting_preset(world);
    }
    if let Some(res) = crate::steps::orientation_workholding::try_undo_setup2_pose(world) {
        return res;
    }
    if world.gui_state.vp_measure.is_some() {
        return super::session_and_viewport::when_undo_measured_bottom_height(world);
    }
    if world.gui_state.swap_history.is_some() {
        return when_undo_machine_switch_tool_swap(world);
    }
    when_undo_recent_project_edits(world)
}

fn when_undo_recent_project_edits(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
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

    // Undo Edit 3 -> must equal snap_2
    let u3 = history.undo(project);
    world.gui_state.history_checks.push((
        "undo edit 3 label".to_string(),
        u3.as_deref() == Some("Add Setup"),
    ));
    world
        .gui_state
        .history_checks
        .push(("undo edit 3 state".to_string(), *project == *snap_2));

    // Undo Edit 2 -> must equal snap_1
    let u2 = history.undo(project);
    world.gui_state.history_checks.push((
        "undo edit 2 label".to_string(),
        u2.as_deref() == Some("Add Operation"),
    ));
    world
        .gui_state
        .history_checks
        .push(("undo edit 2 state".to_string(), *project == *snap_1));
    Ok(())
}

fn when_redo_undone_project_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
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
    let r2 = history.redo(project);
    world.gui_state.history_checks.push((
        "redo edit 2 label".to_string(),
        r2.as_deref() == Some("Add Operation"),
    ));
    world
        .gui_state
        .history_checks
        .push(("redo edit 2 state".to_string(), *project == *snap_2));
    world.gui_state.history_checks.push((
        "redo edit 3 still pending before branch".to_string(),
        history.can_redo() && history.peek_redo_label() == Some("Add Setup"),
    ));
    Ok(())
}

fn when_apply_branching_project_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix_branch = world.rng.u32_range("undo_edit_branch", 200, 299);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let history = world
        .gui_state
        .history
        .as_mut()
        .ok_or_else(|| StepError::MissingState("history".to_string()))?;
    if world.gui_state.history_snaps.len() < 3 {
        return Err(StepError::MissingState("history_snaps".to_string()));
    }
    let snap_0 = world.gui_state.history_snaps[0].clone();
    let snap_2 = world.gui_state.history_snaps[2].clone();

    // New branching edit from snap_2 -> MUST clear remaining redo stack!
    history.record_before_edit("Rename Project Branch", None, project);
    project.project_name = format!("Branched Job {suffix_branch}");
    let can_redo_after = history.can_redo();
    let redo_lbl_after = history.peek_redo_label().map(str::to_string);

    // Undoing the branching edit restores snap_2; undoing twice more restores snap_0!
    let _ = history.undo(project);
    let restored_snap_2 = *project == snap_2;
    let _ = history.undo(project);
    let _ = history.undo(project);
    let restored_snap_0 = *project == snap_0 && !history.can_undo();

    world
        .gui_state
        .history_checks
        .push(("undo all to initial snapshot".to_string(), restored_snap_0));
    world.gui_state.history_can_redo_after_branch = can_redo_after;
    world.gui_state.history_redo_label_after_branch = redo_lbl_after;
    world.gui_state.history_undo_branch_restored = restored_snap_2;
    Ok(())
}

/// Verifies Undo/Redo state restoration across edits and branch undo.
pub fn verify_undo_redo_state_checks(
    checks: &[(String, bool)],
    undo_branch_restored: bool,
) -> Result<(), StepError> {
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

pub(crate) fn then_verify_undo_redo_state_restoration(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_undo_redo_state_checks(
        &world.gui_state.history_checks,
        world.gui_state.history_undo_branch_restored,
    )
}

fn then_verify_branching_edit_clears_redo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_branch_clears_redo_stack(
        world.gui_state.history_can_redo_after_branch,
        world.gui_state.history_redo_label_after_branch.as_deref(),
    )
}

// ── Formula expression input & unit conversion ───────────────────────────────────────────────────

fn given_expression_input_with_scoped_vars(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_expression_input_with_scoped_vars")?;
    let tool_d_mm = world.rng.f64_step("expr_tool_d_mm", 3.0, 12.0, 1.0);
    let stock_z_mm = world.rng.f64_step("expr_stock_z_mm", 10.0, 30.0, 2.0);
    let inch_num = *world
        .rng
        .pick("expr_inch_numerator", &[1u32, 3u32, 5u32])
        .ok_or_else(|| StepError::Execution("pick inch fraction".to_string()))?;
    let thou_val = world.rng.u32_range("expr_thou_offset", 5, 25);
    let factor = world.rng.f64_step("expr_tool_factor", 0.25, 0.55, 0.05);
    let bad_expr = *world
        .rng
        .pick(
            "expr_invalid_syntax",
            &["tool_d * +", "unknown_shop_var + 2mm", "(1/4 in"],
        )
        .ok_or_else(|| StepError::Execution("pick invalid expression".to_string()))?;

    let ctx = EvalContext::new(DisplayUnit::Millimeter)
        .with_var("tool_d", tool_d_mm)
        .with_var("tool_r", tool_d_mm * 0.5)
        .with_var("stock_z", stock_z_mm);

    let mixed_formula = format!("{inch_num}/8 in + {thou_val} thou");
    let mixed_expected = (f64::from(inch_num) / 8.0) * MM_PER_INCH + f64::from(thou_val) * 0.0254;
    let var_formula = format!("tool_d * {factor:.2} + stock_z * 0.1");
    let var_expected = tool_d_mm * factor + stock_z_mm * 0.1;

    world.gui_state.expr_eval_ctx = Some(ctx);
    world.gui_state.expr_egui_ctx = Some(egui::Context::default());
    world.gui_state.expr_widget = Some(ExpressionInput::new(5.0, None));
    world.gui_state.expr_time = 1.0;
    world.gui_state.expr_mixed_formula = mixed_formula;
    world.gui_state.expr_mixed_expected_mm = mixed_expected;
    world.gui_state.expr_var_formula = var_formula;
    world.gui_state.expr_var_expected_mm = var_expected;
    world.gui_state.expr_invalid_formula = bad_expr.to_string();
    Ok(())
}

pub(super) fn drive_expr_input_submit(
    ctx: &egui::Context,
    input: &mut ExpressionInput,
    eval_ctx: &EvalContext,
    time: &mut f64,
    text_to_enter: &str,
) -> Result<(), StepError> {
    let screen_size = egui::vec2(420.0, 120.0);
    let mut field_center: Option<Pos2> = None;

    // Frame 1: render widget to find its text box center
    *time += 0.1;
    let _ = pump_ui_frame(ctx, screen_size, *time, Vec::new(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let start = ui.cursor().min;
            let _ = input.show(ui, "bdd_expr_field", eval_ctx);
            field_center = Some(Pos2::new(start.x + 40.0, start.y + 10.0));
        });
    });
    let click_pos = field_center.ok_or_else(|| {
        StepError::Execution("failed to locate expression input widget".to_string())
    })?;

    // Frame 2: click text box to focus
    *time += 0.1;
    let _ = pump_ui_frame(ctx, screen_size, *time, click_primary(click_pos), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let _ = input.show(ui, "bdd_expr_field", eval_ctx);
        });
    });

    // Frame 3: select all, type formula, and press Enter to commit
    *time += 0.1;
    let _ = pump_ui_frame(
        ctx,
        screen_size,
        *time,
        vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Text(text_to_enter.to_string()),
            egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = input.show(ui, "bdd_expr_field", eval_ctx);
            });
        },
    );

    // Frame 4: click outside to ensure focus is released cleanly
    *time += 0.1;
    let _ = pump_ui_frame(
        ctx,
        screen_size,
        *time,
        click_primary(Pos2::new(390.0, 100.0)),
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = input.show(ui, "bdd_expr_field", eval_ctx);
            });
        },
    );
    Ok(())
}

fn when_enter_valid_expressions(world: &mut BddWorld) -> Result<(), StepError> {
    let eval_ctx = world
        .gui_state
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let egui_ctx = world
        .gui_state
        .expr_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_egui_ctx".to_string()))?;
    let mixed_formula = world.gui_state.expr_mixed_formula.clone();
    let var_formula = world.gui_state.expr_var_formula.clone();
    let mut time = world.gui_state.expr_time;

    let widget = world
        .gui_state
        .expr_widget
        .as_mut()
        .ok_or_else(|| StepError::MissingState("expr_widget".to_string()))?;

    // 1. Mixed-unit formula
    drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &mixed_formula)?;
    let mixed_actual = widget.value_mm();

    // 2. Variable formula
    drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &var_formula)?;
    let var_actual = widget.value_mm();

    world.gui_state.expr_time = time;
    world.gui_state.expr_mixed_actual_mm = mixed_actual;
    world.gui_state.expr_var_actual_mm = var_actual;
    Ok(())
}

fn when_enter_invalid_expression(world: &mut BddWorld) -> Result<(), StepError> {
    let eval_ctx = world
        .gui_state
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let egui_ctx = world
        .gui_state
        .expr_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_egui_ctx".to_string()))?;
    let invalid_formula = world.gui_state.expr_invalid_formula.clone();
    let mut time = world.gui_state.expr_time;

    // Invalid formula -> evaluate_length_mm returns Err AND widget keeps previous valid value
    let invalid_eval_failed = evaluate_length_mm(&invalid_formula, &eval_ctx).is_err()
        && ParamLength::parse(&invalid_formula, &eval_ctx).is_err();

    let widget = world
        .gui_state
        .expr_widget
        .as_mut()
        .ok_or_else(|| StepError::MissingState("expr_widget".to_string()))?;
    drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &invalid_formula)?;
    let value_after = widget.value_mm();
    let text_after = widget.param.expr.clone();

    world.gui_state.expr_time = time;
    world.gui_state.expr_invalid_eval_failed = invalid_eval_failed;
    world.gui_state.expr_value_after_invalid_mm = value_after;
    world.gui_state.expr_text_after_invalid = text_after;
    Ok(())
}

/// Input snapshot verified by [`verify_expression_eval_and_error_safety`].
#[cfg(test)]
pub struct ExpressionEvalCheck<'a> {
    pub mixed_actual_mm: f64,
    pub mixed_expected_mm: f64,
    pub var_actual_mm: f64,
    pub var_expected_mm: f64,
    pub invalid_eval_failed: bool,
    pub after_invalid_mm: f64,
    pub after_invalid_expr: Option<&'a str>,
    pub expected_preserved_expr: &'a str,
}

/// Verifies mixed-unit and variable formula evaluation accuracy.
pub fn verify_valid_expression_evaluations(
    mixed_actual_mm: f64,
    mixed_expected_mm: f64,
    var_actual_mm: f64,
    var_expected_mm: f64,
) -> Result<(), StepError> {
    if (mixed_actual_mm - mixed_expected_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "mixed-unit expression evaluated to {mixed_actual_mm:.6} mm, expected {mixed_expected_mm:.6} mm"
        )));
    }
    if (var_actual_mm - var_expected_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "variable expression evaluated to {var_actual_mm:.6} mm, expected {var_expected_mm:.6} mm"
        )));
    }
    Ok(())
}

/// Verifies invalid syntax produces an evaluation error without corrupting stored value/expr.
pub fn verify_invalid_expression_preserves_value(
    invalid_eval_failed: bool,
    after_invalid_mm: f64,
    after_invalid_expr: Option<&str>,
    expected_preserved_mm: f64,
    expected_preserved_expr: &str,
) -> Result<(), StepError> {
    if !invalid_eval_failed {
        return Err(StepError::Assertion(
            "invalid formula expression did not produce an evaluation error".to_string(),
        ));
    }
    if (after_invalid_mm - expected_preserved_mm).abs() > 1e-4
        || after_invalid_expr != Some(expected_preserved_expr)
    {
        return Err(StepError::Assertion(format!(
            "invalid formula corrupted stored value/expr: got ({after_invalid_mm:.6} mm, {after_invalid_expr:?}), expected ({expected_preserved_mm:.6} mm, Some({expected_preserved_expr:?}))"
        )));
    }
    Ok(())
}

/// Verifies mixed-unit and variable formula evaluation accuracy plus error safety on invalid syntax.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_expression_eval_and_error_safety(
    check: &ExpressionEvalCheck<'_>,
) -> Result<(), StepError> {
    verify_valid_expression_evaluations(
        check.mixed_actual_mm,
        check.mixed_expected_mm,
        check.var_actual_mm,
        check.var_expected_mm,
    )?;
    verify_invalid_expression_preserves_value(
        check.invalid_eval_failed,
        check.after_invalid_mm,
        check.after_invalid_expr,
        check.var_expected_mm,
        check.expected_preserved_expr,
    )
}

fn then_verify_valid_expressions_evaluated(world: &mut BddWorld) -> Result<(), StepError> {
    verify_valid_expression_evaluations(
        world.gui_state.expr_mixed_actual_mm,
        world.gui_state.expr_mixed_expected_mm,
        world.gui_state.expr_var_actual_mm,
        world.gui_state.expr_var_expected_mm,
    )
}

fn then_verify_invalid_expression_safe(world: &mut BddWorld) -> Result<(), StepError> {
    verify_invalid_expression_preserves_value(
        world.gui_state.expr_invalid_eval_failed,
        world.gui_state.expr_value_after_invalid_mm,
        world.gui_state.expr_text_after_invalid.as_deref(),
        world.gui_state.expr_var_expected_mm,
        &world.gui_state.expr_var_formula,
    )
}

// ── Machine switch tool swap ─────────────────────────────────────────────────────────────────────

fn given_project_for_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_for_machine_switch_tool_swap")?;
    let builtins = builtin_machine_definitions();
    let generic_like: Vec<_> = builtins
        .iter()
        .filter(|m| m.id == "generic" || m.id == "milo-1.5" || m.id == "milo-2.0")
        .cloned()
        .collect();
    let makera_like: Vec<_> = builtins
        .iter()
        .filter(|m| m.id.starts_with("carvera"))
        .cloned()
        .collect();

    let flip_dir = world.rng.bool_choice("swap_direction_makera_to_generic");
    let (src_pool, dst_pool) = if flip_dir {
        (&makera_like, &generic_like)
    } else {
        (&generic_like, &makera_like)
    };
    let src_idx = world
        .rng
        .usize_range("swap_source_machine_idx", 0, src_pool.len() - 1);
    let dst_idx = world
        .rng
        .usize_range("swap_target_machine_idx", 0, dst_pool.len() - 1);
    let source_machine = src_pool[src_idx].clone();
    let target_machine = dst_pool[dst_idx].clone();
    world
        .rng
        .record_param("swap_source_machine_id", &source_machine.id);
    world
        .rng
        .record_param("swap_target_machine_id", &target_machine.id);

    let mut project = ProjectDocument::new("Machine Switch Tool Swap Project");
    project.machine_id = Some(source_machine.id.clone());

    let flat = source_machine
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("source machine missing FlatEndmill".to_string()))?;
    let ball = source_machine
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("source machine missing BallEndmill".to_string()))?;
    project.ensure_tool_embedded(&flat);
    project.ensure_tool_embedded(&ball);

    let mut op1 = Operation::new("op_1_flat", "Pocket Rough", OperationKind::Pocket2D);
    op1.tool_id = Some(flat.id.clone());
    op1.runtime_status = OperationStatus::Clean;
    let mut op2 = Operation::new("op_2_ball", "3D Ball Finish", OperationKind::Parallel3D);
    op2.tool_id = Some(ball.id.clone());
    op2.runtime_status = OperationStatus::Clean;
    project.setups[0].operations = vec![op1, op2];

    world.gui_state.swap_original_tool_ids = vec![flat.id, ball.id];
    world.gui_state.swap_source_machine = Some(source_machine);
    world.gui_state.swap_target_machine = Some(target_machine);
    world.project = Some(project);
    world.cam_2d.expected_undo_check = Some(then_verify_tool_swap_undo_restored);
    Ok(())
}

fn when_initiate_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let source_machine = world
        .gui_state
        .swap_source_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("swap_source_machine".to_string()))?;
    let target_machine = world
        .gui_state
        .swap_target_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("swap_target_machine".to_string()))?;

    let plan = project.plan_machine_tool_swap(&target_machine);
    let mut modal = MachineToolSwapModalState::default();
    modal.open_for_plan(
        source_machine.name.clone(),
        target_machine,
        plan.clone(),
        true,
    );

    let ctx = egui::Context::default();
    let screen_size = egui::vec2(1024.0, 768.0);
    let mut time = 1.0_f64;

    // Warmup frames so anchored egui::Window finishes computing centered layout
    let mut confirm_rect = None;
    for _ in 0..3 {
        time += 0.1;
        let shapes = pump_ui_frame(&ctx, screen_size, time, Vec::new(), |ui| {
            let _ = modal.show(ui.ctx(), AppTheme::Dark);
        });
        confirm_rect = find_text_rect_containing(&shapes, "Switch Machine & Swap Tools");
        if confirm_rect.is_some() {
            break;
        }
    }
    let confirm_rect = confirm_rect.ok_or_else(|| {
        StepError::Execution(
            "Switch Machine & Swap Tools button not rendered in swap modal".to_string(),
        )
    })?;

    world.gui_state.swap_plan = Some(plan);
    world.gui_state.swap_modal = Some(modal);
    world.gui_state.swap_egui_ctx = Some(ctx);
    world.gui_state.swap_time = time;
    world.gui_state.swap_confirm_rect = Some(confirm_rect);
    Ok(())
}

fn when_confirm_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let ctx = world
        .gui_state
        .swap_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("swap_egui_ctx".to_string()))?;
    let confirm_rect = world
        .gui_state
        .swap_confirm_rect
        .ok_or_else(|| StepError::MissingState("swap_confirm_rect".to_string()))?;
    let modal = world
        .gui_state
        .swap_modal
        .as_mut()
        .ok_or_else(|| StepError::MissingState("swap_modal".to_string()))?;

    let screen_size = egui::vec2(1024.0, 768.0);
    let time = world.gui_state.swap_time + 0.1;
    let mut commit_opt = None;
    let _ = pump_ui_frame(
        &ctx,
        screen_size,
        time,
        click_primary(confirm_rect.center()),
        |ui| {
            commit_opt = modal.show(ui.ctx(), AppTheme::Dark);
        },
    );

    let commit = commit_opt.ok_or_else(|| {
        StepError::Execution("clicking confirm in MachineToolSwapModal did not commit".to_string())
    })?;

    let mut history = UndoHistory::default();
    history.record_before_edit("Switch Machine & Swap Tools", None, project);
    let summary = project.apply_machine_tool_swap(
        &commit.target_machine,
        commit.sync_setups,
        &commit.choices,
        commit.prune_replaced_unused,
    );

    world.gui_state.swap_time = time;
    world.gui_state.swap_post_machine_id = project.machine_id.clone();
    world.gui_state.swap_post_op_tool_ids = project.setups[0]
        .operations
        .iter()
        .map(|o| o.tool_id.clone())
        .collect();
    world.gui_state.swap_post_ops_all_dirty = project.setups[0]
        .operations
        .iter()
        .all(|o| o.runtime_status == OperationStatus::Dirty);
    world.gui_state.swap_post_remaining_tool_ids =
        project.tools.iter().map(|t| t.id.clone()).collect();
    world.gui_state.swap_history = Some(history);
    world.gui_state.swap_commit = Some(commit);
    world.gui_state.swap_summary = Some(summary);
    Ok(())
}

fn when_undo_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let history = world
        .gui_state
        .swap_history
        .as_mut()
        .ok_or_else(|| StepError::MissingState("swap_history".to_string()))?;

    let _ = history.undo(project);
    world.gui_state.swap_after_undo_machine_id = project.machine_id.clone();
    world.gui_state.swap_after_undo_op_tool_ids = project.setups[0]
        .operations
        .iter()
        .map(|o| o.tool_id.clone())
        .collect();
    Ok(())
}

fn verify_tool_swap_proposals(
    target_machine: &MachineDefinition,
    plan: &MachineToolSwapPlan,
) -> Result<(), StepError> {
    if plan.entries.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one non-matching tool swap proposal when switching between distinct machine libraries"
                .to_string(),
        ));
    }
    for entry in &plan.entries {
        match &entry.suggested {
            ToolSwapChoice::ReplaceWith(cand) => {
                if std::mem::discriminant(&cand.geometry)
                    != std::mem::discriminant(&entry.current_tool.geometry)
                {
                    return Err(StepError::Assertion(format!(
                        "proposed replacement '{}' has mismatched cutter kind for '{}'",
                        cand.name, entry.current_tool.name
                    )));
                }
            }
            ToolSwapChoice::KeepExisting => {
                return Err(StepError::Assertion(format!(
                    "expected a compatible replacement proposal for '{}' on '{}', got KeepExisting",
                    entry.current_tool.name, target_machine.name
                )));
            }
        }
    }
    Ok(())
}

fn verify_tool_swap_applied_and_dirty(
    target_machine: &MachineDefinition,
    summary: &MachineToolSwapSummary,
    post_machine_id: Option<&str>,
    post_op_tool_ids: &[Option<ToolId>],
    post_ops_all_dirty: bool,
) -> Result<(), StepError> {
    if post_machine_id != Some(target_machine.id.as_str()) {
        return Err(StepError::Assertion(format!(
            "project machine_id {:?} != target '{}'",
            post_machine_id, target_machine.id
        )));
    }
    if summary.replaced_tool_count == 0 || summary.updated_operation_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected tool swap to replace tools and update operations, got {summary:?}"
        )));
    }
    for tid_opt in post_op_tool_ids {
        let tid = tid_opt
            .as_ref()
            .ok_or_else(|| StepError::Assertion("operation lost tool_id after swap".to_string()))?;
        if target_machine.tool(tid).is_none() {
            return Err(StepError::Assertion(format!(
                "swapped operation tool '{tid}' does not belong to target machine '{}'",
                target_machine.id
            )));
        }
    }
    if !post_ops_all_dirty {
        return Err(StepError::Assertion(
            "swapped operations were not marked out-of-date (Dirty)".to_string(),
        ));
    }
    Ok(())
}

fn verify_tool_swap_pruned_unused(
    original_tool_ids: &[ToolId],
    post_op_tool_ids: &[Option<ToolId>],
    post_remaining_tools: &[ToolId],
) -> Result<(), StepError> {
    for old_id in original_tool_ids {
        if !post_op_tool_ids.iter().any(|t| t.as_ref() == Some(old_id))
            && post_remaining_tools.contains(old_id)
        {
            return Err(StepError::Assertion(format!(
                "replaced unused tool '{old_id}' was not pruned from project tools"
            )));
        }
    }
    Ok(())
}

fn verify_tool_swap_undo_restored(
    source_machine: &MachineDefinition,
    original_tool_ids: &[ToolId],
    after_undo_machine_id: Option<&str>,
    after_undo_op_tool_ids: &[Option<ToolId>],
) -> Result<(), StepError> {
    if after_undo_machine_id != Some(source_machine.id.as_str()) {
        return Err(StepError::Assertion(format!(
            "Undo did not restore source machine '{}' (got {:?})",
            source_machine.id, after_undo_machine_id
        )));
    }
    let expected_orig_opts: Vec<Option<ToolId>> =
        original_tool_ids.iter().cloned().map(Some).collect();
    if after_undo_op_tool_ids != expected_orig_opts.as_slice() {
        return Err(StepError::Assertion(format!(
            "Undo did not restore original operation tools: got {after_undo_op_tool_ids:?}, expected {expected_orig_opts:?}"
        )));
    }
    Ok(())
}

fn then_verify_tool_swap_proposals(world: &mut BddWorld) -> Result<(), StepError> {
    let dst = world
        .gui_state
        .swap_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_target_machine".to_string()))?;
    let plan = world
        .gui_state
        .swap_plan
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_plan".to_string()))?;
    verify_tool_swap_proposals(dst, plan)
}

fn then_verify_tool_swap_applied_and_dirty(world: &mut BddWorld) -> Result<(), StepError> {
    let dst = world
        .gui_state
        .swap_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_target_machine".to_string()))?;
    let summary = world
        .gui_state
        .swap_summary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_summary".to_string()))?;
    verify_tool_swap_applied_and_dirty(
        dst,
        summary,
        world.gui_state.swap_post_machine_id.as_deref(),
        &world.gui_state.swap_post_op_tool_ids,
        world.gui_state.swap_post_ops_all_dirty,
    )
}

fn then_verify_tool_swap_pruned_unused(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_swap_pruned_unused(
        &world.gui_state.swap_original_tool_ids,
        &world.gui_state.swap_post_op_tool_ids,
        &world.gui_state.swap_post_remaining_tool_ids,
    )
}

fn then_verify_tool_swap_undo_restored(world: &mut BddWorld) -> Result<(), StepError> {
    let src = world
        .gui_state
        .swap_source_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("swap_source_machine".to_string()))?;
    verify_tool_swap_undo_restored(
        src,
        &world.gui_state.swap_original_tool_ids,
        world.gui_state.swap_after_undo_machine_id.as_deref(),
        &world.gui_state.swap_after_undo_op_tool_ids,
    )
}

// ── 3D Viewport picking for cutting & keep-out targets ───────────────────────────────────────────

fn given_open_cad_model_in_3d_viewport(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_cad_model_in_3d_viewport")?;
    let lx = world.rng.f64_step("pick_plate_x_mm", 72.0, 96.0, 4.0);
    let ly = world.rng.f64_step("pick_plate_y_mm", 56.0, 76.0, 4.0);
    let lz = world.rng.f64_step("pick_plate_z_mm", 12.0, 18.0, 2.0);
    let hole_r = world.rng.f64_step("pick_hole_r_mm", 4.0, 6.0, 0.5);
    let target_hole_idx = world.rng.usize_range("pick_target_hole_idx", 0, 1);

    let holes = vec![(lx * 0.42, ly * 0.5, hole_r), (lx * 0.72, ly * 0.5, hole_r)];
    let clear_xy = (lx * 0.14, ly * 0.22);

    let step =
        build_parametric_plate_step("bdd_vp_pick.step", [lx, ly, lz], 0.0, &holes, &[], false)?;
    let doc = Arc::new(crate::steps::common::load_step_doc(
        "bdd_vp_pick.step",
        step.as_bytes(),
    )?);
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Viewport Picking Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_vp_pick.step", &sha));
    project
        .avoid_regions
        .push(SharedAvoidRegion::new("avoid_1", "Bore Keep-Out"));
    project.setups[0].operations = vec![
        Operation::new("op_pocket", "Pocket Target", OperationKind::Pocket2D),
        Operation::new("op_drill", "Drill Target", OperationKind::DrillBore),
    ];

    let (_egui_ctx, mut app) = new_headless_app();
    app.install_headless_scene(project, Arc::clone(&doc), 1, ToolpathCache::new(16), 0);
    app.sync_viewport_scene_state();

    world.cad_doc = Some((*doc).clone());
    world.gui_state.vp_app = Some(app);
    world.gui_state.vp_plate_dims = [lx, ly, lz];
    world.gui_state.vp_target_hole_xyr = holes[target_hole_idx];
    world.gui_state.vp_clear_planar_xy = clear_xy;
    Ok(())
}

fn viewport_pick_rays(world: &BddWorld) -> Result<(Ray3, Ray3), StepError> {
    let [_, _, lz] = world.gui_state.vp_plate_dims;
    let (px, py) = world.gui_state.vp_clear_planar_xy;
    let (hx, hy, hr) = world.gui_state.vp_target_hole_xyr;

    let planar_ray = Ray3::new(DVec3::new(px, py, lz + 40.0), DVec3::NEG_Z)
        .ok_or_else(|| StepError::Execution("invalid planar pick ray".to_string()))?;

    // Angled ray entering the open top of the through-hole and hitting the internal cylindrical wall
    // at 90° (+Y side, well clear of the 0°/180° vertical seam edges) at mid-depth.
    let bore_origin = DVec3::new(hx, hy, lz + lz * 0.5);
    let bore_wall_pt = DVec3::new(hx, hy + hr, lz * 0.5);
    let bore_ray = Ray3::new(bore_origin, (bore_wall_pt - bore_origin).normalize())
        .ok_or_else(|| StepError::Execution("invalid bore pick ray".to_string()))?;
    Ok((planar_ray, bore_ray))
}

fn when_pick_face_and_bore_for_cutting_targets(world: &mut BddWorld) -> Result<(), StepError> {
    let (planar_ray, bore_ray) = viewport_pick_rays(world)?;
    let app = world
        .gui_state
        .vp_app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("vp_app".to_string()))?;
    let mm_per_px = 0.08;

    // 1. Cutting target: planar face on op 0 (Pocket2D)
    app.set_headless_pick_state(
        ViewportPickMode::OpPlanarFaces {
            setup_idx: 0,
            op_idx: 0,
        },
        GeometryPickTarget::CuttingArea,
    );
    let _ = app.pick_viewport_ray_click(&planar_ray, mm_per_px);

    // 2. Cutting target: cylindrical bore on op 1 (DrillBore)
    app.set_headless_pick_state(
        ViewportPickMode::OpCylindricalHoles {
            setup_idx: 0,
            op_idx: 1,
        },
        GeometryPickTarget::CuttingArea,
    );
    let _ = app.pick_viewport_ray_click(&bore_ray, mm_per_px);

    let proj = app.project();
    world.gui_state.vp_picked_cut_face =
        proj.setups[0].operations[0]
            .selections
            .first()
            .and_then(|s| match s {
                GeometrySelectionItem::PlanarFace { binding } => Some(FaceId(binding.last_index)),
                _ => None,
            });
    world.gui_state.vp_picked_cut_bore =
        proj.setups[0].operations[1]
            .selections
            .first()
            .and_then(|s| match s {
                GeometrySelectionItem::CylindricalHole { binding } => {
                    Some(FaceId(binding.last_index))
                }
                _ => None,
            });
    Ok(())
}

fn when_pick_face_and_bore_for_keepout_targets(world: &mut BddWorld) -> Result<(), StepError> {
    let (planar_ray, bore_ray) = viewport_pick_rays(world)?;
    let app = world
        .gui_state
        .vp_app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("vp_app".to_string()))?;
    let mm_per_px = 0.08;

    // 3. Keep-out target (operation local avoid): planar face on op 0
    app.set_headless_pick_state(
        ViewportPickMode::OpPlanarFaces {
            setup_idx: 0,
            op_idx: 0,
        },
        GeometryPickTarget::AvoidKeepOut,
    );
    let _ = app.pick_viewport_ray_click(&planar_ray, mm_per_px);

    // 4. Keep-out target (shared keep-out region 0): cylindrical bore
    app.set_headless_pick_state(
        ViewportPickMode::PickKeepOutGeometry { region_idx: 0 },
        GeometryPickTarget::CuttingArea,
    );
    let _ = app.pick_viewport_ray_click(&bore_ray, mm_per_px);

    let proj = app.project();
    world.gui_state.vp_picked_op_avoid_face = proj.setups[0].operations[0]
        .avoid
        .selections
        .first()
        .and_then(|s| match s {
            GeometrySelectionItem::PlanarFace { binding } => Some(FaceId(binding.last_index)),
            _ => None,
        });
    world.gui_state.vp_picked_shared_avoid_bore = proj.avoid_regions[0]
        .selections
        .first()
        .and_then(|s| match s {
            GeometrySelectionItem::CylindricalHole { binding } => Some(FaceId(binding.last_index)),
            _ => None,
        });
    Ok(())
}

fn verify_viewport_pair_pick_bindings(
    doc: &chip_cad::CadDocument,
    expected_top_z: f64,
    expected_hole_xyr: (f64, f64, f64),
    planar_label: &str,
    planar_face: Option<FaceId>,
    bore_label: &str,
    bore_face: Option<FaceId>,
) -> Result<(), StepError> {
    let fid = planar_face.ok_or_else(|| {
        StepError::Assertion(format!("{planar_label}: no planar face binding recorded"))
    })?;
    let face = doc.face(fid).ok_or_else(|| {
        StepError::Assertion(format!(
            "{planar_label}: FaceId({}) not found in CAD doc",
            fid.0
        ))
    })?;
    match face.surface {
        SurfaceKind::Plane { origin_mm, normal }
            if (origin_mm.z - expected_top_z).abs() < 0.05 && normal.z.abs() > 0.99 => {}
        other => {
            return Err(StepError::Assertion(format!(
                "{planar_label}: picked Face #{} is {other:?}, expected horizontal top plane at Z={expected_top_z:.2}",
                fid.0
            )));
        }
    }

    let (hx, hy, hr) = expected_hole_xyr;
    let bfid = bore_face.ok_or_else(|| {
        StepError::Assertion(format!(
            "{bore_label}: no cylindrical bore binding recorded"
        ))
    })?;
    let bface = doc.face(bfid).ok_or_else(|| {
        StepError::Assertion(format!(
            "{bore_label}: FaceId({}) not found in CAD doc",
            bfid.0
        ))
    })?;
    match bface.surface {
        SurfaceKind::Cylinder {
            axis_origin_mm,
            radius_mm,
            is_internal: true,
            ..
        } if (axis_origin_mm.x - hx).abs() < 0.1
            && (axis_origin_mm.y - hy).abs() < 0.1
            && (radius_mm - hr).abs() < 0.05 =>
        {
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "{bore_label}: picked Face #{} is {other:?}, expected internal cylindrical bore at ({hx:.2}, {hy:.2}) R={hr:.2}",
            bfid.0
        ))),
    }
}

/// Verifies picked CAD faces and cylindrical bores match exact top plane Z and target bore center/radius.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_viewport_pick_bindings(
    doc: &chip_cad::CadDocument,
    expected_top_z: f64,
    expected_hole_xyr: (f64, f64, f64),
    cut_face: Option<FaceId>,
    cut_bore: Option<FaceId>,
    op_avoid_face: Option<FaceId>,
    shared_avoid_bore: Option<FaceId>,
) -> Result<(), StepError> {
    verify_viewport_pair_pick_bindings(
        doc,
        expected_top_z,
        expected_hole_xyr,
        "cutting planar face",
        cut_face,
        "cutting cylindrical bore",
        cut_bore,
    )?;
    verify_viewport_pair_pick_bindings(
        doc,
        expected_top_z,
        expected_hole_xyr,
        "operation keep-out planar face",
        op_avoid_face,
        "shared keep-out cylindrical bore",
        shared_avoid_bore,
    )
}

fn then_verify_cutting_viewport_picks(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    verify_viewport_pair_pick_bindings(
        doc,
        world.gui_state.vp_plate_dims[2],
        world.gui_state.vp_target_hole_xyr,
        "cutting planar face",
        world.gui_state.vp_picked_cut_face,
        "cutting cylindrical bore",
        world.gui_state.vp_picked_cut_bore,
    )
}

fn then_verify_keepout_viewport_picks(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    verify_viewport_pair_pick_bindings(
        doc,
        world.gui_state.vp_plate_dims[2],
        world.gui_state.vp_target_hole_xyr,
        "operation keep-out planar face",
        world.gui_state.vp_picked_op_avoid_face,
        "shared keep-out cylindrical bore",
        world.gui_state.vp_picked_shared_avoid_bore,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_browser_selection_and_drag_reorder_assertions_reject_regressions() {
        let wrong_focus = vec![BrowserSelectObservation {
            label: "Sketch 1".to_string(),
            expected_focus: InspectorFocus::Sketch { sketch_idx: 0 },
            actual_focus: InspectorFocus::Project,
            expected_inspector_text: "2D Sketch Layer".to_string(),
            inspector_texts: vec!["2D Sketch Layer".to_string()],
        }];
        assert!(matches!(
            verify_browser_selection_observations(&wrong_focus),
            Err(StepError::Assertion(_))
        ));

        let bad_drag = DragReorderObservations {
            setup_order_after: vec!["setup_1".to_string()],
            expected_setup_order: vec!["setup_1".to_string()],
            setup_focus_after: Some(InspectorFocus::Setup { setup_idx: 0 }),
            expected_setup_focus: Some(InspectorFocus::Setup { setup_idx: 0 }),
            carryover_op_dirty: true,
            op_order_after: vec!["op_1".to_string()],
            expected_op_order: vec!["op_1".to_string()],
            rest_op_dirty: true,
            sketch_order_after: vec!["sk_2".to_string(), "sk_1".to_string()],
            expected_sketch_order: vec!["sk_2".to_string(), "sk_1".to_string()],
            sketch_focus_after: Some(InspectorFocus::Sketch { sketch_idx: 1 }),
            avoid_order_after: vec!["avoid_2".to_string(), "avoid_1".to_string()],
            expected_avoid_order: vec!["avoid_2".to_string(), "avoid_1".to_string()],
            avoid_focus_after: Some(InspectorFocus::KeepOutRegion { region_idx: 0 }),
            fixture_order_after: vec!["fix_2".to_string(), "fix_1".to_string()],
            expected_fixture_order: vec!["fix_2".to_string(), "fix_1".to_string()],
            fixture_sel_after: Some(1),
            cross_section_slots: vec![("Operation -> Fixtures", Some(0))],
        };
        assert!(matches!(
            verify_drag_reorder_observations(&bad_drag),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_history_expression_swap_and_picking_assertions_reject_defects() {
        assert!(matches!(
            verify_undo_redo_history(&[("ok".to_string(), true)], true, Some("Stale"), true),
            Err(StepError::Assertion(_))
        ));

        assert!(matches!(
            verify_expression_eval_and_error_safety(&ExpressionEvalCheck {
                mixed_actual_mm: 6.35,
                mixed_expected_mm: 6.35,
                var_actual_mm: 2.5,
                var_expected_mm: 2.5,
                invalid_eval_failed: true,
                after_invalid_mm: 0.0, // corrupted value after invalid syntax!
                after_invalid_expr: None,
                expected_preserved_expr: "tool_d * 0.4",
            }),
            Err(StepError::Assertion(_))
        ));

        let empty_doc = chip_cad::CadDocument::empty();
        assert!(matches!(
            verify_viewport_pick_bindings(
                &empty_doc,
                12.0,
                (30.0, 25.0, 4.0),
                None,
                None,
                None,
                None
            ),
            Err(StepError::Assertion(_))
        ));
    }
}
