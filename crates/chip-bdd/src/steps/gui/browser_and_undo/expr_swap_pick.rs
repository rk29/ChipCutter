//! Parametric formula expression input, machine-switch tool swap, and 3D viewport picking steps.

use std::sync::Arc;

use chip_cad::{FaceId, SurfaceKind};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, SharedAvoidRegion,
};
use chip_gui::{
    ExpressionInput,
    panels::{GeometryPickTarget, ViewportPickMode, machine_tool_swap::MachineToolSwapModalState},
    theme::AppTheme,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{
    DVec3, DisplayUnit, EvalContext, MM_PER_INCH, ParamLength, Ray3, evaluate_length_mm,
};
use chip_project::{
    CommandOutcome, MachineToolSwapPlan, MachineToolSwapSummary, ModelEntry, ProjectCommand,
    ProjectDocument, ProjectSession, SwapToolChoice, ToolSwapChoice, ToolpathCache,
    compute_sha256_hex,
};
use chip_tools::{CutterGeometry, ToolId};
use egui::Pos2;

use crate::{
    builders::gui_harness::{click_primary, find_text_rect_containing, pump_ui_frame},
    registry::StepError,
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

// ── Formula expression input & unit conversion ───────────────────────────────────────────────────

pub(super) fn given_expression_input_with_scoped_vars(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
    world.gui_state.expr_widget = Some(ExpressionInput::new(var_expected, Some(&var_formula)));
    world.gui_state.expr_time = 1.0;
    world.gui_state.expr_mixed_formula = mixed_formula;
    world.gui_state.expr_mixed_expected_mm = mixed_expected;
    world.gui_state.expr_var_formula = var_formula;
    world.gui_state.expr_var_expected_mm = var_expected;
    world.gui_state.expr_invalid_formula = bad_expr.to_string();
    Ok(())
}

pub(in crate::steps::gui) fn drive_expr_input_submit(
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

pub(super) fn when_enter_valid_expressions(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn when_enter_invalid_expression(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn then_verify_valid_expressions_evaluated(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_valid_expression_evaluations(
        world.gui_state.expr_mixed_actual_mm,
        world.gui_state.expr_mixed_expected_mm,
        world.gui_state.expr_var_actual_mm,
        world.gui_state.expr_var_expected_mm,
    )
}

pub(super) fn then_verify_invalid_expression_safe(world: &mut BddWorld) -> Result<(), StepError> {
    verify_invalid_expression_preserves_value(
        world.gui_state.expr_invalid_eval_failed,
        world.gui_state.expr_value_after_invalid_mm,
        world.gui_state.expr_text_after_invalid.as_deref(),
        world.gui_state.expr_var_expected_mm,
        &world.gui_state.expr_var_formula,
    )
}

// ── Machine switch tool swap ─────────────────────────────────────────────────────────────────────

pub(super) fn given_project_for_machine_switch_tool_swap(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
    world.install_project(project);
    world.cam_2d.expected_undo_check = Some(then_verify_tool_swap_undo_restored);
    Ok(())
}

pub(super) fn given_confirmed_machine_switch_tool_swap(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    when_initiate_machine_switch_tool_swap(world)?;
    when_confirm_machine_switch_tool_swap(world)
}

pub(super) fn when_initiate_machine_switch_tool_swap(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project_doc()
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

pub(super) fn when_confirm_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .swap_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("swap_egui_ctx".to_string()))?;
    let confirm_rect = world
        .gui_state
        .swap_confirm_rect
        .ok_or_else(|| StepError::MissingState("swap_confirm_rect".to_string()))?;
    let screen_size = egui::vec2(1024.0, 768.0);
    let time = world.gui_state.swap_time + 0.1;
    let mut commit_opt = None;
    {
        let modal = world
            .gui_state
            .swap_modal
            .as_mut()
            .ok_or_else(|| StepError::MissingState("swap_modal".to_string()))?;
        let _ = pump_ui_frame(
            &ctx,
            screen_size,
            time,
            click_primary(confirm_rect.center()),
            |ui| {
                commit_opt = modal.show(ui.ctx(), AppTheme::Dark);
            },
        );
    }

    let commit = commit_opt.ok_or_else(|| {
        StepError::Execution("clicking confirm in MachineToolSwapModal did not commit".to_string())
    })?;

    let (doc_in, _old_hist) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut session = ProjectSession::new(doc_in);
    let cmd_choices = commit
        .choices
        .iter()
        .map(|(tid, ch)| (tid.clone(), SwapToolChoice::from(ch.clone())))
        .collect();
    let res = session.execute(ProjectCommand::SwapProjectMachine {
        target_machine_id: commit.target_machine.id.clone(),
        target_machine_definition: Some(Box::new(commit.target_machine.clone())),
        sync_setups: commit.sync_setups,
        choices: cmd_choices,
        prune_unused: commit.prune_replaced_unused,
        undo_label: Some("Switch Machine & Swap Tools".to_string()),
    });
    let (project, history) = session.into_parts();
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
    world.install_project(project);
    let summary = match res {
        Ok(CommandOutcome::ProjectMachineSwapped { summary, .. }) => summary,
        Ok(other) => {
            return Err(StepError::Execution(format!(
                "unexpected SwapProjectMachine outcome: {other:?}"
            )));
        }
        Err(e) => {
            return Err(StepError::Execution(format!(
                "SwapProjectMachine failed: {e}"
            )));
        }
    };

    world.gui_state.swap_history = Some(history);
    world.gui_state.swap_commit = Some(commit);
    world.gui_state.swap_summary = Some(summary);
    Ok(())
}

pub(super) fn when_undo_machine_switch_tool_swap(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, proj_hist) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let Some(history) = world.gui_state.swap_history.as_mut() else {
        world.restore_project_parts(project, proj_hist);
        return Err(StepError::MissingState("swap_history".to_string()));
    };

    let _ = history.undo(&mut project);
    world.gui_state.swap_after_undo_machine_id = project.machine_id.clone();
    world.gui_state.swap_after_undo_op_tool_ids = project.setups[0]
        .operations
        .iter()
        .map(|o| o.tool_id.clone())
        .collect();
    world.restore_project_parts(project, proj_hist);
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

pub(super) fn then_verify_tool_swap_proposals(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn then_verify_tool_swap_applied_and_dirty(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

pub(super) fn then_verify_tool_swap_pruned_unused(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_swap_pruned_unused(
        &world.gui_state.swap_original_tool_ids,
        &world.gui_state.swap_post_op_tool_ids,
        &world.gui_state.swap_post_remaining_tool_ids,
    )
}

pub(super) fn then_verify_tool_swap_undo_restored(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn given_open_cad_model_in_3d_viewport(world: &mut BddWorld) -> Result<(), StepError> {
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

    let (_egui_ctx, mut app) = world.open_desktop_session(None)?;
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

pub(super) fn when_pick_face_and_bore_for_cutting_targets(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

pub(super) fn when_pick_face_and_bore_for_keepout_targets(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

pub(super) fn then_verify_cutting_viewport_picks(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn then_verify_keepout_viewport_picks(world: &mut BddWorld) -> Result<(), StepError> {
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
