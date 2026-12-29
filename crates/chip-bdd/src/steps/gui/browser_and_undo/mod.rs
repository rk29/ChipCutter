//! Project Browser selection & inspector focus, drag-and-drop reordering with strict cross-section
//! rejection, Undo/Redo document history, parametric formula expression input & unit conversion,
//! interactive machine-switch tool swap, and 3D viewport picking BDD steps.

mod expr_swap_pick;
mod reorder_and_history;

use expr_swap_pick::*;
use reorder_and_history::*;

pub(super) use expr_swap_pick::drive_expr_input_submit;
pub(super) use reorder_and_history::{
    given_project_with_multiple_reorderable_sections, given_rich_project_in_browser,
};

use crate::{
    registry::{StepError, StepRegistry},
    steps::params::{FormulaInputKind, ViewportPickRole},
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
        "same-section drag-and-drop reordering updates item order",
        then_verify_same_section_reorder_order,
    );
    reg.then(
        "same-section drag-and-drop reordering preserves selection focus",
        then_verify_same_section_reorder_focus,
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
    reg.given(
        "sequential project edits have been applied to the open project",
        when_perform_sequential_project_edits,
    );
    reg.given(
        "sequential project edits have been applied and undone on the open project",
        given_sequential_edits_applied_and_undone,
    );
    reg.given(
        "sequential project edits have been applied, undone, and partially redone",
        given_sequential_edits_undone_and_redone,
    );
    reg.given(
        "a new branching edit has been applied to the project",
        given_branching_edit_applied,
    );
    reg.when(
        "I apply a new branching edit to the project",
        when_apply_branching_project_edit,
    );
    reg.then(
        "the current project state matches the prior pre-edit snapshot",
        then_verify_current_project_matches_pre_edit,
    );
    reg.then(
        "the current project state matches the re-applied edit snapshot",
        then_verify_current_project_matches_reapplied_edit,
    );
    reg.then(
        "the remaining undone edit stays available on the redo stack",
        then_verify_remaining_undone_edit_on_redo_stack,
    );
    reg.then(
        "the new branching edit clears the remaining Redo history",
        then_verify_branching_edit_clears_redo,
    );
    reg.then(
        "the current project state matches the pre-branch snapshot",
        then_verify_current_project_matches_pre_branch,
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
    reg.given(
        "a target machine switch and proposed tool replacements have been confirmed",
        given_confirmed_machine_switch_tool_swap,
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
    reg.then(
        "undo restores the source machine profile and original operation tools",
        then_verify_tool_swap_undo_restored,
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
            super::formula_functions::when_enter_trig_and_angle_formulas(world)
        }
        FormulaInputKind::MinMaxSqrtAbsFormulas => {
            super::formula_functions::when_enter_min_max_sqrt_abs_formulas(world)
        }
        FormulaInputKind::ImperialDefaultUnitFormulas => {
            super::formula_functions::when_enter_imperial_default_formulas(world)
        }
        FormulaInputKind::InvalidMathDiagnosticFormulas => {
            super::formula_functions::when_enter_invalid_math_diagnostic_formulas(world)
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

#[cfg(test)]
mod tests {
    use chip_gui::panels::InspectorFocus;

    use super::*;
    use crate::steps::gui::state::{BrowserSelectObservation, DragReorderObservations};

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
                after_invalid_mm: 0.0,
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
                None,
            ),
            Err(StepError::Assertion(_))
        ));
    }
}
