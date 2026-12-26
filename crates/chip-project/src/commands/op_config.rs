//! D2 Operation Configuration, Tool Assignment, Selections, Holding Tabs, Machinability Advisor
//! Fixes, & Derived Material Preset command handlers (`UpdateOperationConfig`,
//! `AssignOperationTool`, `SetOperationSelections`, `SetOperationHoldingTabs`,
//! `ApplyMachinabilityFix`, `MaterializeOperationDerivedPreset`).

use chip_cam::{
    GeometrySelectionItem, MachinabilityFix, ManualTabAnchor, Operation, OperationKind,
    OperationStatus, StrategyParams, TabPlacementMode, ToolOperationClass, apply_machinability_fix,
    cutter_supports_operation,
};
use chip_tools::Tool;

use crate::{
    commands::{
        CommandError, CommandOutcome, SelectionEditMode, SelectionTarget, validate_finite,
        validate_op_idx, validate_trimmed_id, validate_trimmed_name,
    },
    document::{ProjectDocument, initial_preset_id_for_material},
    history::UndoHistory,
    mutations::{
        invalidate_changed_rest_dependents_returning_ids, mark_ops_dirty_with_rest_returning_ids,
        snapshot_rest_upstream_ids,
    },
};

fn validate_positive_feed_override(
    val: Option<f64>,
    field: &'static str,
) -> Result<(), CommandError> {
    if let Some(v) = val {
        if !v.is_finite() {
            return Err(CommandError::InvalidFeedOverride {
                field,
                reason: "must be finite",
            });
        }
        if v <= 0.0 {
            return Err(CommandError::InvalidFeedOverride {
                field,
                reason: "must be positive (> 0)",
            });
        }
    }
    Ok(())
}

fn validate_operation_payload(
    doc: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    op: &Operation,
    embed_tools: &[Tool],
) -> Result<(String, String), CommandError> {
    let trimmed_name = validate_trimmed_name(&op.name, "operation")?;
    let trimmed_id = validate_trimmed_id(&op.id, "operation")?;
    let existing = &doc.setups[setup_idx].operations[op_idx];
    if trimmed_id != existing.id
        && doc.setups[setup_idx]
            .operations
            .iter()
            .enumerate()
            .any(|(i, o)| i != op_idx && o.id == trimmed_id)
    {
        return Err(CommandError::DuplicateId {
            entity: "operation",
            id: trimmed_id,
        });
    }

    // Validate feed overrides
    let ov = &op.feed_overrides;
    validate_positive_feed_override(ov.spindle_rpm, "feed_overrides.spindle_rpm")?;
    validate_positive_feed_override(ov.cutting_feed_mm_min, "feed_overrides.cutting_feed_mm_min")?;
    validate_positive_feed_override(ov.lead_feed_mm_min, "feed_overrides.lead_feed_mm_min")?;
    validate_positive_feed_override(ov.ramp_feed_mm_min, "feed_overrides.ramp_feed_mm_min")?;
    validate_positive_feed_override(ov.plunge_feed_mm_min, "feed_overrides.plunge_feed_mm_min")?;
    validate_positive_feed_override(ov.stepdown_mm, "feed_overrides.stepdown_mm")?;
    validate_positive_feed_override(ov.stepover_mm, "feed_overrides.stepover_mm")?;

    // Validate finite height & passes scalar parameters
    validate_finite(
        op.heights.clearance.offset.value_mm,
        "heights.clearance.offset",
    )?;
    validate_finite(op.heights.retract.offset.value_mm, "heights.retract.offset")?;
    validate_finite(op.heights.feed.offset.value_mm, "heights.feed.offset")?;
    validate_finite(op.heights.top.offset.value_mm, "heights.top.offset")?;
    validate_finite(op.heights.bottom.offset.value_mm, "heights.bottom.offset")?;
    validate_finite(op.passes.max_stepdown.value_mm, "passes.max_stepdown")?;
    validate_finite(
        op.passes.stock_to_leave_radial.value_mm,
        "passes.stock_to_leave_radial",
    )?;
    validate_finite(
        op.passes.stock_to_leave_axial.value_mm,
        "passes.stock_to_leave_axial",
    )?;
    validate_finite(op.passes.tolerance_mm, "passes.tolerance_mm")?;

    // Validate primary cutter compatibility whenever the tool assignment or op kind changes
    if (op.tool_id != existing.tool_id || op.kind != existing.kind)
        && let Some(ref tid) = op.tool_id
        && let Some(tool) = embed_tools
            .iter()
            .chain(doc.tools.iter())
            .find(|t| t.id == *tid)
        && !op.kind.is_compatible_with_tool(tool)
    {
        return Err(CommandError::IncompatibleTool {
            op_kind: op.kind.label(),
            tool_id: tool.id.0.clone(),
            tool_name: tool.name.clone(),
        });
    }

    // Validate V-Carve flat clearing cutter compatibility whenever changed
    if (op.clearing_tool_id() != existing.clearing_tool_id() || op.kind != existing.kind)
        && let Some(ctid) = op.clearing_tool_id()
        && let Some(ctool) = embed_tools
            .iter()
            .chain(doc.tools.iter())
            .find(|t| t.id == *ctid)
        && !cutter_supports_operation(&ctool.geometry, ToolOperationClass::VCarveFlatClearance)
    {
        return Err(CommandError::IncompatibleTool {
            op_kind: "V-Carve flat area clearance",
            tool_id: ctool.id.0.clone(),
            tool_name: ctool.name.clone(),
        });
    }

    Ok((trimmed_id, trimmed_name))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_update_operation_config(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    mut operation: Operation,
    undo_label: Option<String>,
    embed_tools: Vec<Tool>,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let (trimmed_id, trimmed_name) =
        validate_operation_payload(doc, setup_idx, op_idx, &operation, &embed_tools)?;
    operation.id = trimmed_id.clone();
    operation.name = trimmed_name;

    // Compare semantic persisted fields (ignoring transient `runtime_status`)
    let existing = &doc.setups[setup_idx].operations[op_idx];
    operation.runtime_status = existing.runtime_status.clone();
    let has_new_embed_tools = embed_tools.iter().any(|t| doc.tool(&t.id).is_none());
    if operation == *existing && !has_new_embed_tools {
        return Ok(CommandOutcome::OperationConfigUpdated {
            setup_idx,
            op_idx,
            op_id: existing.id.clone(),
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    let rest_topology_changed = existing.passes.rest_machining != operation.passes.rest_machining
        || existing.suppressed != operation.suppressed
        || existing.id != operation.id;
    let before_rest = snapshot_rest_upstream_ids(&doc.setups[setup_idx]);

    let label = undo_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Edit Operation");
    history.record_before_edit(label, None, doc);

    for tool in &embed_tools {
        doc.ensure_tool_embedded(tool);
    }
    doc.setups[setup_idx].operations[op_idx] = operation;

    // Invalidate strictly the edited op + affected Rest Machining dependents without ever
    // touching unrelated operations' `Clean`/`Dirty` status!
    let setup = &mut doc.setups[setup_idx];
    let mut invalidated_op_ids = mark_ops_dirty_with_rest_returning_ids(setup, &[op_idx]);
    if rest_topology_changed {
        for id in invalidate_changed_rest_dependents_returning_ids(setup, &before_rest, None) {
            if !invalidated_op_ids.contains(&id) {
                invalidated_op_ids.push(id);
            }
        }
    }

    Ok(CommandOutcome::OperationConfigUpdated {
        setup_idx,
        op_idx,
        op_id: trimmed_id,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_assign_operation_tool(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    tool: Tool,
    preset_id: Option<String>,
    clear_feed_overrides: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let op_kind = doc.setups[setup_idx].operations[op_idx].kind;
    if !op_kind.is_compatible_with_tool(&tool) {
        return Err(CommandError::IncompatibleTool {
            op_kind: op_kind.label(),
            tool_id: tool.id.0.clone(),
            tool_name: tool.name.clone(),
        });
    }

    let resolved_preset_id = match preset_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(pid) => pid.to_string(),
        None => {
            let material = doc.effective_workpiece_material();
            initial_preset_id_for_material(&tool, &material)
        }
    };

    let op = &doc.setups[setup_idx].operations[op_idx];
    let op_id = op.id.clone();
    let tool_already_embedded = doc.tool(&tool.id).is_some();
    let unchanged = tool_already_embedded
        && op.tool_id.as_ref() == Some(&tool.id)
        && op.preset_id.as_deref() == Some(resolved_preset_id.as_str())
        && (!clear_feed_overrides || op.feed_overrides.is_all_inherited());
    if unchanged {
        return Ok(CommandOutcome::OperationToolAssigned {
            setup_idx,
            op_idx,
            op_id,
            tool_id: tool.id,
            preset_id: resolved_preset_id,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Assign Operation Tool", None, doc);
    doc.ensure_tool_embedded(&tool);
    let op_mut = &mut doc.setups[setup_idx].operations[op_idx];
    op_mut.tool_id = Some(tool.id.clone());
    op_mut.preset_id = Some(resolved_preset_id.clone());
    if clear_feed_overrides {
        op_mut.feed_overrides.clear_all();
    }
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);

    Ok(CommandOutcome::OperationToolAssigned {
        setup_idx,
        op_idx,
        op_id,
        tool_id: tool.id,
        preset_id: resolved_preset_id,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_set_operation_selections(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    target: SelectionTarget,
    mode: SelectionEditMode,
    items: Vec<GeometrySelectionItem>,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let op = &doc.setups[setup_idx].operations[op_idx];
    let op_id = op.id.clone();
    let current = match target {
        SelectionTarget::Machining => &op.selections,
        SelectionTarget::LocalAvoid => &op.avoid.selections,
    };

    let clears_stale_repick = target == SelectionTarget::Machining
        && matches!(op.runtime_status, OperationStatus::NeedsRepick { .. })
        && matches!(mode, SelectionEditMode::Add | SelectionEditMode::Toggle);

    let mut next = if clears_stale_repick {
        Vec::new()
    } else {
        current.clone()
    };

    match mode {
        SelectionEditMode::Clear => next.clear(),
        SelectionEditMode::Replace => {
            next.clear();
            for item in items {
                if !next.contains(&item) {
                    next.push(item);
                }
            }
        }
        SelectionEditMode::Add => {
            for item in items {
                if !next.contains(&item) {
                    next.push(item);
                }
            }
        }
        SelectionEditMode::Toggle => {
            for item in items {
                if let Some(pos) = next.iter().position(|existing| existing == &item) {
                    next.remove(pos);
                } else {
                    next.push(item);
                }
            }
        }
        SelectionEditMode::Remove => {
            next.retain(|existing| !items.contains(existing));
        }
    }

    if next == *current && !clears_stale_repick {
        return Ok(CommandOutcome::OperationSelectionsUpdated {
            setup_idx,
            op_idx,
            op_id,
            selection_count: current.len(),
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = match (target, mode) {
        (SelectionTarget::LocalAvoid, _) => "Edit Local Avoid Selections",
        (SelectionTarget::Machining, SelectionEditMode::Clear) => "Clear Operation Selections",
        _ => "Edit Operation Selections",
    };
    history.record_before_edit(label, None, doc);

    let selection_count = next.len();
    let op_mut = &mut doc.setups[setup_idx].operations[op_idx];
    match target {
        SelectionTarget::Machining => op_mut.selections = next,
        SelectionTarget::LocalAvoid => op_mut.avoid.selections = next,
    }
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);

    Ok(CommandOutcome::OperationSelectionsUpdated {
        setup_idx,
        op_idx,
        op_id,
        selection_count,
        changed: true,
        invalidated_op_ids,
    })
}

fn validate_tab_inputs(
    placement: Option<&TabPlacementMode>,
    manual_anchors: Option<&[ManualTabAnchor]>,
) -> Result<(), CommandError> {
    if let Some(TabPlacementMode::Automatic {
        count,
        by_spacing,
        target_spacing,
    }) = placement
    {
        validate_finite(target_spacing.value_mm, "tabs.target_spacing")?;
        if *by_spacing && target_spacing.value_mm <= 0.0 {
            return Err(CommandError::InvalidTabAnchor {
                index: 0,
                reason: "automatic tab target_spacing must be positive",
            });
        }
        if !*by_spacing && *count == 0 {
            return Err(CommandError::InvalidTabAnchor {
                index: 0,
                reason: "automatic tab count must be at least 1",
            });
        }
    }
    if let Some(anchors) = manual_anchors {
        for (index, a) in anchors.iter().enumerate() {
            if !a.s_norm.is_finite() || !(0.0..=1.0).contains(&a.s_norm) {
                return Err(CommandError::InvalidTabAnchor {
                    index,
                    reason: "s_norm must be finite and within 0.0..=1.0",
                });
            }
            if !a.world_point_mm.is_finite() {
                return Err(CommandError::InvalidTabAnchor {
                    index,
                    reason: "world_point_mm coordinates must be finite",
                });
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_set_operation_holding_tabs(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    enabled: Option<bool>,
    placement: Option<TabPlacementMode>,
    manual_anchors: Option<Vec<ManualTabAnchor>>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let op = &doc.setups[setup_idx].operations[op_idx];
    if op.kind != OperationKind::Contour2D {
        return Err(CommandError::UnsupportedOperationStrategy {
            command: "SetOperationHoldingTabs",
            expected: "2D Contour",
            actual: op.kind.label(),
        });
    }
    let StrategyParams::Contour2D(contour_params) = op.resolved_strategy() else {
        return Err(CommandError::UnsupportedOperationStrategy {
            command: "SetOperationHoldingTabs",
            expected: "2D Contour",
            actual: op.kind.label(),
        });
    };
    if enabled.is_none() && placement.is_none() && manual_anchors.is_none() {
        return Err(CommandError::EmptyUpdate {
            command: "SetOperationHoldingTabs",
        });
    }
    validate_tab_inputs(placement.as_ref(), manual_anchors.as_deref())?;

    let op_id = op.id.clone();
    let cur_tabs = &contour_params.tabs;
    let next_enabled = enabled.unwrap_or(cur_tabs.enabled);
    let next_placement = placement.unwrap_or_else(|| cur_tabs.placement.clone());
    let next_anchors = manual_anchors.unwrap_or_else(|| cur_tabs.manual_anchors.clone());

    let tab_count = match &next_placement {
        TabPlacementMode::Manual => next_anchors.len(),
        TabPlacementMode::Automatic { count, .. } => {
            if next_enabled {
                *count as usize
            } else {
                0
            }
        }
    };

    if next_enabled == cur_tabs.enabled
        && next_placement == cur_tabs.placement
        && next_anchors == cur_tabs.manual_anchors
    {
        return Ok(CommandOutcome::OperationHoldingTabsUpdated {
            setup_idx,
            op_idx,
            op_id,
            tab_count,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Update Holding Tabs");
    history.record_before_edit(label, None, doc);

    if let StrategyParams::Contour2D(p) = doc.setups[setup_idx].operations[op_idx].strategy_mut() {
        p.tabs.enabled = next_enabled;
        p.tabs.placement = next_placement;
        p.tabs.manual_anchors = next_anchors;
    }
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);

    Ok(CommandOutcome::OperationHoldingTabsUpdated {
        setup_idx,
        op_idx,
        op_id,
        tab_count,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_apply_machinability_fix(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    fix: MachinabilityFix,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let op = &doc.setups[setup_idx].operations[op_idx];
    let op_id = op.id.clone();
    if op.suppressed {
        return Err(CommandError::OperationSuppressed {
            setup_idx,
            op_idx,
            op_id,
        });
    }

    let fix_label = fix.label();
    let mut draft = op.clone();
    let applied = apply_machinability_fix(&mut draft, &fix);
    if !applied {
        return Ok(CommandOutcome::MachinabilityFixApplied {
            setup_idx,
            op_idx,
            op_id,
            fix_label,
            applied: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Apply Safe Machinability Fix", None, doc);
    doc.setups[setup_idx].operations[op_idx] = draft;
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);

    Ok(CommandOutcome::MachinabilityFixApplied {
        setup_idx,
        op_idx,
        op_id,
        fix_label,
        applied: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_materialize_operation_derived_preset(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    tool_fallback: Option<Tool>,
    max_spindle_rpm: Option<f64>,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    if let Some(rpm) = max_spindle_rpm
        && (!rpm.is_finite() || rpm <= 0.0)
    {
        return Err(CommandError::NonFiniteCoordinate {
            field: "max_spindle_rpm",
        });
    }

    let op = &doc.setups[setup_idx].operations[op_idx];
    let op_id = op.id.clone();
    let Some(tool_id) = op.tool_id.clone() else {
        return Err(CommandError::MissingOperationTool {
            setup_idx,
            op_idx,
            op_id,
        });
    };

    let needs_fallback = doc.tool(&tool_id).is_none();
    if needs_fallback && !tool_fallback.as_ref().is_some_and(|t| t.id == tool_id) {
        return Err(CommandError::MissingOperationTool {
            setup_idx,
            op_idx,
            op_id,
        });
    }

    history.record_before_edit("Save Derived Material Preset", None, doc);
    if needs_fallback && let Some(fb) = tool_fallback.as_ref() {
        doc.ensure_tool_embedded(fb);
    }
    let preset_id = doc
        .materialize_derived_preset_for_op(setup_idx, op_idx, max_spindle_rpm)
        .ok_or_else(|| CommandError::MissingOperationTool {
            setup_idx,
            op_idx,
            op_id: op_id.clone(),
        })?;
    doc.setups[setup_idx].operations[op_idx]
        .feed_overrides
        .clear_all();
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);

    Ok(CommandOutcome::OperationDerivedPresetMaterialized {
        setup_idx,
        op_idx,
        op_id,
        tool_id,
        preset_id,
        invalidated_op_ids,
    })
}

#[cfg(test)]
#[path = "op_config_tests.rs"]
mod tests;
