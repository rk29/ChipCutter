//! Operation Lifecycle command handlers (`AddOperation`, `DuplicateOperation`, `RemoveOperation`,
//! `ReorderOperation`, `SetOperationSuppressed`, `SetOperationBottomHeightWcs`).

use chip_cam::{HeightReference, HeightSpec, Operation, OperationKind};
use chip_tools::{ToolId, ToolLibrary};

use crate::{
    commands::{
        CommandError, CommandOutcome, empty_tool_library, validate_op_idx, validate_optional_id,
        validate_optional_name, validate_setup_idx, validate_slot,
    },
    document::{ProjectDocument, initial_preset_id_for_material},
    history::UndoHistory,
    mutations::{
        create_adaptive_2d_operation_in_setup, create_default_operation_in_setup,
        delete_operation_in_setup, duplicate_operation_in_setup,
        invalidate_changed_rest_dependents_returning_ids, mark_ops_dirty_with_rest_returning_ids,
        move_operation_to_slot, set_operation_suppressed_with_report, snapshot_rest_upstream_ids,
    },
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_add_operation(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    kind: OperationKind,
    adaptive_2d: bool,
    name: Option<String>,
    tool_library: Option<ToolLibrary>,
    explicit_id: Option<String>,
    tool_id: Option<ToolId>,
) -> Result<CommandOutcome, CommandError> {
    let setup_count = validate_setup_idx(doc, setup_idx)?;
    let custom_name = validate_optional_name(name, "operation")?;
    let custom_id = validate_optional_id(explicit_id, "operation")?;
    if let Some(ref id) = custom_id
        && doc.setups[setup_idx].operations.iter().any(|o| o.id == *id)
    {
        return Err(CommandError::DuplicateId {
            entity: "operation",
            id: id.clone(),
        });
    }

    let effective_kind = if adaptive_2d {
        OperationKind::Pocket2D
    } else {
        kind
    };
    let fallback_lib = empty_tool_library();
    let lib = tool_library.as_ref().unwrap_or(&fallback_lib);

    let explicit_tool = if let Some(ref tid) = tool_id {
        let resolved = doc
            .tools
            .iter()
            .chain(lib.tools.iter())
            .find(|t| t.id == *tid)
            .cloned()
            .ok_or_else(|| CommandError::ToolNotFound {
                tool_id: tid.0.clone(),
            })?;
        if !effective_kind.is_compatible_with_tool(&resolved) {
            return Err(CommandError::IncompatibleTool {
                op_kind: effective_kind.label(),
                tool_id: resolved.id.0.clone(),
                tool_name: resolved.name.clone(),
            });
        }
        Some(resolved)
    } else {
        None
    };

    let label = if adaptive_2d {
        "Add 2D Adaptive Clearing".to_string()
    } else {
        format!("Add {}", kind.label())
    };
    history.record_before_edit(label, None, doc);

    let before_rest = snapshot_rest_upstream_ids(&doc.setups[setup_idx]);
    let op_idx = if let Some(tool) = explicit_tool {
        let next_op_num = doc.setups[setup_idx].operations.len() + 1;
        let op_id = custom_id.unwrap_or_else(|| {
            let suffix = if adaptive_2d {
                "adaptive".to_string()
            } else {
                next_op_num.to_string()
            };
            let mut n = next_op_num;
            loop {
                let cand = format!("op_{setup_idx}_{n}_{suffix}");
                if !doc.setups[setup_idx]
                    .operations
                    .iter()
                    .any(|o| o.id == cand)
                {
                    return cand;
                }
                n += 1;
            }
        });
        let op_name = custom_name.unwrap_or_else(|| {
            if adaptive_2d {
                format!("2D Adaptive {next_op_num}")
            } else {
                format!("{} {next_op_num}", kind.default_name())
            }
        });
        let mut op = if adaptive_2d {
            Operation::new_adaptive_2d(op_id, op_name)
        } else {
            Operation::new(op_id, op_name, kind)
        };
        let material = doc.effective_workpiece_material();
        doc.ensure_tool_embedded(&tool);
        op.preset_id = Some(initial_preset_id_for_material(&tool, &material));
        op.tool_id = Some(tool.id);
        doc.setups[setup_idx].operations.push(op);
        doc.setups[setup_idx].operations.len() - 1
    } else {
        let idx = if adaptive_2d {
            create_adaptive_2d_operation_in_setup(doc, lib, setup_idx)
        } else {
            create_default_operation_in_setup(doc, lib, setup_idx, kind)
        }
        .ok_or(CommandError::SetupOutOfRange {
            setup_idx,
            setup_count,
        })?;
        if let Some(id) = custom_id {
            doc.setups[setup_idx].operations[idx].id = id;
        }
        if let Some(n) = custom_name {
            doc.setups[setup_idx].operations[idx].name = n;
        }
        idx
    };

    let op_id = doc.setups[setup_idx].operations[op_idx].id.clone();
    let assigned_tool_id = doc.setups[setup_idx].operations[op_idx].tool_id.clone();
    let setup = &mut doc.setups[setup_idx];
    let mut invalidated_op_ids =
        invalidate_changed_rest_dependents_returning_ids(setup, &before_rest, Some(op_idx));
    for id in mark_ops_dirty_with_rest_returning_ids(setup, &[op_idx]) {
        if id != op_id && !invalidated_op_ids.contains(&id) {
            invalidated_op_ids.push(id);
        }
    }
    Ok(CommandOutcome::OperationAdded {
        setup_idx,
        op_idx,
        op_id,
        tool_id: assigned_tool_id,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_duplicate_operation(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    name: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let op_count = validate_op_idx(doc, setup_idx, op_idx)?;
    let custom_name = validate_optional_name(name, "operation")?;
    history.record_before_edit("Duplicate Operation", None, doc);
    let (new_idx, invalidated_op_ids) =
        duplicate_operation_in_setup(&mut doc.setups[setup_idx], op_idx).ok_or(
            CommandError::OperationOutOfRange {
                setup_idx,
                op_idx,
                op_count,
            },
        )?;
    if let Some(n) = custom_name {
        doc.setups[setup_idx].operations[new_idx].name = n;
    }
    let op_id = doc.setups[setup_idx].operations[new_idx].id.clone();
    Ok(CommandOutcome::OperationDuplicated {
        setup_idx,
        source_idx: op_idx,
        op_idx: new_idx,
        op_id,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_remove_operation(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
) -> Result<CommandOutcome, CommandError> {
    let op_count = validate_op_idx(doc, setup_idx, op_idx)?;
    let removed_id = doc.setups[setup_idx].operations[op_idx].id.clone();
    let removed_name = doc.setups[setup_idx].operations[op_idx].name.clone();
    history.record_before_edit("Delete Operation", None, doc);
    let invalidated_op_ids = delete_operation_in_setup(&mut doc.setups[setup_idx], op_idx).ok_or(
        CommandError::OperationOutOfRange {
            setup_idx,
            op_idx,
            op_count,
        },
    )?;
    Ok(CommandOutcome::OperationRemoved {
        setup_idx,
        removed_id,
        removed_name,
        remaining_ops: doc.setups[setup_idx].operations.len(),
        invalidated_op_ids,
    })
}

pub(crate) fn handle_reorder_operation(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    from_idx: usize,
    to_slot: usize,
) -> Result<CommandOutcome, CommandError> {
    let op_count = validate_op_idx(doc, setup_idx, from_idx)?;
    validate_slot(to_slot, op_count)?;
    if to_slot == from_idx || to_slot == from_idx + 1 {
        return Ok(CommandOutcome::OperationReordered {
            setup_idx,
            from_idx,
            to_idx: from_idx,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }
    history.record_before_edit("Reorder Operation", None, doc);
    let (to_idx, invalidated_op_ids) =
        move_operation_to_slot(&mut doc.setups[setup_idx], from_idx, to_slot).ok_or(
            CommandError::SlotOutOfRange {
                slot: to_slot,
                max_slot: op_count,
            },
        )?;
    Ok(CommandOutcome::OperationReordered {
        setup_idx,
        from_idx,
        to_idx,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_set_operation_suppressed(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    suppressed: bool,
) -> Result<CommandOutcome, CommandError> {
    let op_count = validate_op_idx(doc, setup_idx, op_idx)?;
    let op_id = doc.setups[setup_idx].operations[op_idx].id.clone();
    if doc.setups[setup_idx].operations[op_idx].suppressed == suppressed {
        return Ok(CommandOutcome::OperationSuppressedChanged {
            setup_idx,
            op_idx,
            op_id,
            suppressed,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }
    let label = if suppressed {
        "Suppress Operation"
    } else {
        "Unsuppress Operation"
    };
    history.record_before_edit(label, None, doc);
    let invalidated_op_ids =
        set_operation_suppressed_with_report(&mut doc.setups[setup_idx], op_idx, suppressed)
            .ok_or(CommandError::OperationOutOfRange {
                setup_idx,
                op_idx,
                op_count,
            })?;
    Ok(CommandOutcome::OperationSuppressedChanged {
        setup_idx,
        op_idx,
        op_id,
        suppressed,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_set_operation_bottom_height_wcs(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    z_wcs: f64,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    if !z_wcs.is_finite() {
        return Err(CommandError::NonFiniteCoordinate { field: "z_wcs" });
    }
    let op_id = doc.setups[setup_idx].operations[op_idx].id.clone();
    let old_bottom_height = doc.setups[setup_idx].operations[op_idx]
        .heights
        .bottom
        .clone();
    let new_bottom_height = HeightSpec::new(HeightReference::WcsOrigin, z_wcs);
    if old_bottom_height == new_bottom_height {
        return Ok(CommandOutcome::OperationBottomHeightUpdated {
            setup_idx,
            op_idx,
            op_id,
            old_bottom_height,
            new_bottom_height,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }
    history.record_before_edit("Set Operation Bottom Z from Measure", None, doc);
    doc.setups[setup_idx].operations[op_idx].heights.bottom = new_bottom_height.clone();
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);
    Ok(CommandOutcome::OperationBottomHeightUpdated {
        setup_idx,
        op_idx,
        op_id,
        old_bottom_height,
        new_bottom_height,
        changed: true,
        invalidated_op_ids,
    })
}
