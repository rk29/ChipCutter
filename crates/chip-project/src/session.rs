//! Transactional command-based core session boundary ([`ProjectSession`]) owning a private
//! [`ProjectDocument`] and [`UndoHistory`] (`chip-project`).
//!
//! All migrated Setup & Operation Lifecycle mutations execute exclusively through
//! [`ProjectSession::execute`], enforcing identical validation, unused `G54..=G59` WCS allocation,
//! carryover reference cleanup, Rest Machining dependency invalidation, and atomic Undo/Redo
//! snapshots across desktop GUI, CLI, and MCP.

use chip_cam::{HeightReference, HeightSpec, OperationKind, WorkOffsetSlot};
use chip_tools::{ToolId, ToolLibrary};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    document::ProjectDocument,
    history::UndoHistory,
    mutations::{
        add_setup_in_project, create_adaptive_2d_operation_in_setup,
        create_default_operation_in_setup, delete_operation_in_setup, duplicate_operation_in_setup,
        duplicate_setup_in_project, invalidate_changed_rest_dependents_returning_ids,
        mark_ops_dirty_with_rest_returning_ids, move_operation_to_slot,
        move_setup_to_slot_in_project, remove_setup_in_project,
        set_operation_suppressed_with_report, snapshot_rest_upstream_ids,
    },
    query::{ProjectQuery, QueryContext, QueryError, QueryOutcome, execute_project_query},
};

/// Typed Setup & Operation Lifecycle commands executed transactionally by [`ProjectSession::execute`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProjectCommand {
    /// Appends a new clamping Setup with a unique `setup_<n>` ID and either `work_offset` or the
    /// first unused work offset slot in `G54..=G59`.
    AddSetup {
        name: Option<String>,
        work_offset: Option<WorkOffsetSlot>,
    },
    /// Duplicates `doc.setups[setup_idx]` directly below it with a unique ID, the first unused
    /// `G54..=G59` work offset slot, and all cloned operations marked `Dirty`.
    DuplicateSetup {
        setup_idx: usize,
        name: Option<String>,
    },
    /// Removes `doc.setups[setup_idx]` (rejecting removal of the last remaining setup), clears any
    /// downstream `carryover_from_setup_id` references pointing to it, and marks affected ops `Dirty`.
    RemoveSetup { setup_idx: usize },
    /// Moves `doc.setups[from_idx]` to insertion slot `to_slot` (`0..=setups.len()`), marking
    /// carryover-dependent setups `Dirty` whenever their upstream setup ordering changes.
    ReorderSetup { from_idx: usize, to_slot: usize },
    /// Renames `doc.setups[setup_idx]` to a trimmed non-empty display title without dirtying clean ops.
    RenameSetup { setup_idx: usize, name: String },
    /// Creates a new standard or 2D Adaptive Clearing operation in `doc.setups[setup_idx]`,
    /// auto-embedding the first compatible cutter from `doc.tools` then `tool_library`.
    AddOperation {
        setup_idx: usize,
        kind: OperationKind,
        adaptive_2d: bool,
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_library: Option<ToolLibrary>,
    },
    /// Duplicates `doc.setups[setup_idx].operations[op_idx]` directly below it with a unique ID
    /// and propagates Rest Machining dirty invalidation to downstream dependents.
    DuplicateOperation {
        setup_idx: usize,
        op_idx: usize,
        name: Option<String>,
    },
    /// Removes `doc.setups[setup_idx].operations[op_idx]` and propagates Rest Machining dirty
    /// invalidation to downstream dependents.
    RemoveOperation { setup_idx: usize, op_idx: usize },
    /// Moves `doc.setups[setup_idx].operations[from_idx]` to insertion slot `to_slot`
    /// (`0..=operations.len()`) and propagates Rest Machining dirty invalidation.
    ReorderOperation {
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    },
    /// Updates `suppressed` on `doc.setups[setup_idx].operations[op_idx]` and invalidates the
    /// operation and downstream `FromPrecedingOperations` Rest Machining dependents.
    SetOperationSuppressed {
        setup_idx: usize,
        op_idx: usize,
        suppressed: bool,
    },
    /// Sets `doc.setups[setup_idx].operations[op_idx].heights.bottom` to an explicit WCS Z
    /// elevation (`HeightReference::WcsOrigin`, `z_wcs`), with atomic Undo and Rest Machining
    /// dependency invalidation.
    SetOperationBottomHeightWcs {
        setup_idx: usize,
        op_idx: usize,
        z_wcs: f64,
    },
}

/// Structured post-mutation result returned by [`ProjectSession::execute`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CommandOutcome {
    SetupAdded {
        setup_idx: usize,
        setup_id: String,
        wcs_slot: WorkOffsetSlot,
    },
    SetupDuplicated {
        source_idx: usize,
        setup_idx: usize,
        setup_id: String,
        wcs_slot: WorkOffsetSlot,
    },
    SetupRemoved {
        removed_id: String,
        removed_name: String,
        cleared_carryover_setup_ids: Vec<String>,
        remaining_setups: usize,
    },
    SetupReordered {
        from_idx: usize,
        to_idx: usize,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
    },
    SetupRenamed {
        setup_idx: usize,
        setup_id: String,
        old_name: String,
        new_name: String,
        changed: bool,
    },
    OperationAdded {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        tool_id: Option<ToolId>,
        invalidated_op_ids: Vec<String>,
    },
    OperationDuplicated {
        setup_idx: usize,
        source_idx: usize,
        op_idx: usize,
        op_id: String,
        invalidated_op_ids: Vec<String>,
    },
    OperationRemoved {
        setup_idx: usize,
        removed_id: String,
        removed_name: String,
        remaining_ops: usize,
        invalidated_op_ids: Vec<String>,
    },
    OperationReordered {
        setup_idx: usize,
        from_idx: usize,
        to_idx: usize,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationSuppressedChanged {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        suppressed: bool,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationBottomHeightUpdated {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        old_bottom_height: HeightSpec,
        new_bottom_height: HeightSpec,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
}

/// Validation errors returned by [`ProjectSession::execute`] before any document or history edit.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandError {
    #[error("setup index {setup_idx} out of range (project has {setup_count} setup(s))")]
    SetupOutOfRange {
        setup_idx: usize,
        setup_count: usize,
    },
    #[error(
        "operation index {op_idx} out of range in setup #{setup_idx} (setup has {op_count} operation(s))"
    )]
    OperationOutOfRange {
        setup_idx: usize,
        op_idx: usize,
        op_count: usize,
    },
    #[error("insertion slot {slot} out of range (valid range is 0..={max_slot})")]
    SlotOutOfRange { slot: usize, max_slot: usize },
    #[error("cannot remove the last remaining setup in a project")]
    LastSetupCannotBeRemoved,
    #[error("{entity} name must not be empty")]
    EmptyName { entity: &'static str },
    #[error("coordinate '{field}' must be finite")]
    NonFiniteCoordinate { field: &'static str },
}

/// Single authoritative session owner pairing a private [`ProjectDocument`] with [`UndoHistory`].
///
/// Mutating commands go through [`Self::execute`], which validates every precondition before
/// recording an Undo snapshot or mutating `self.doc`. Unmigrated domains can temporarily use the
/// explicitly named `legacy_*_mut()` bridge methods, which are mechanically ratcheted down across
/// migration phases.
#[derive(Debug, Clone)]
pub struct ProjectSession {
    doc: ProjectDocument,
    history: UndoHistory,
}

impl ProjectSession {
    /// Creates a new session with the default `100`-step [`UndoHistory`].
    pub fn new(doc: ProjectDocument) -> Self {
        Self {
            doc,
            history: UndoHistory::default(),
        }
    }

    /// Creates a new session with a bounded [`UndoHistory`] of `max_depth` steps.
    pub fn with_history_depth(doc: ProjectDocument, max_depth: usize) -> Self {
        Self {
            doc,
            history: UndoHistory::new(max_depth),
        }
    }

    /// Creates a session from an existing [`ProjectDocument`] and [`UndoHistory`].
    pub fn from_parts(doc: ProjectDocument, history: UndoHistory) -> Self {
        Self { doc, history }
    }

    /// Consumes the session and returns the owned [`ProjectDocument`] (e.g., for CLI save/export).
    pub fn into_document(self) -> ProjectDocument {
        self.doc
    }

    /// Atomically replaces the owned [`ProjectDocument`] and clears all Undo/Redo history.
    pub fn replace_document(&mut self, doc: ProjectDocument) {
        self.doc = doc;
        self.history.clear();
    }

    /// Returns a read-only reference to the owned [`ProjectDocument`].
    #[inline]
    pub fn doc(&self) -> &ProjectDocument {
        &self.doc
    }

    /// Executes a typed read-only measurement or inspection [`ProjectQuery`] against the owned
    /// document and caller-supplied transient runtime [`QueryContext`].
    pub fn query(
        &self,
        query: ProjectQuery,
        ctx: &QueryContext<'_>,
    ) -> Result<QueryOutcome, QueryError> {
        execute_project_query(&self.doc, query, ctx)
    }

    /// Returns `true` if at least one Undo snapshot is available.
    #[inline]
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Returns `true` if at least one Redo snapshot is available.
    #[inline]
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Returns the number of snapshots currently on the Undo stack.
    #[inline]
    pub fn undo_len(&self) -> usize {
        self.history.undo_len()
    }

    /// Returns the number of snapshots currently on the Redo stack.
    #[inline]
    pub fn redo_len(&self) -> usize {
        self.history.redo_len()
    }

    /// Returns the human-readable label of the next Undo action, if any.
    #[inline]
    pub fn peek_undo_label(&self) -> Option<&str> {
        self.history.peek_undo_label()
    }

    /// Returns the human-readable label of the next Redo action, if any.
    #[inline]
    pub fn peek_redo_label(&self) -> Option<&str> {
        self.history.peek_redo_label()
    }

    /// Undoes the most recent edit, returning its action label if an Undo entry existed.
    pub fn undo(&mut self) -> Option<String> {
        self.history.undo(&mut self.doc)
    }

    /// Redoes the most recently undone edit, returning its action label if a Redo entry existed.
    pub fn redo(&mut self) -> Option<String> {
        self.history.redo(&mut self.doc)
    }

    /// Clears both the Undo and Redo stacks without modifying the document.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Audited transitional mutable access to [`ProjectDocument`] for domains not yet migrated to
    /// [`ProjectCommand`].
    #[inline]
    pub fn legacy_doc_mut(&mut self) -> &mut ProjectDocument {
        &mut self.doc
    }

    /// Audited transitional mutable access to [`UndoHistory`] for domains not yet migrated to
    /// [`ProjectCommand`].
    #[inline]
    pub fn legacy_history_mut(&mut self) -> &mut UndoHistory {
        &mut self.history
    }

    /// Audited transitional simultaneous mutable access to [`ProjectDocument`] and [`UndoHistory`]
    /// for legacy UI panels that borrow both during the piecewise migration.
    #[inline]
    pub fn legacy_doc_and_history_mut(&mut self) -> (&mut ProjectDocument, &mut UndoHistory) {
        (&mut self.doc, &mut self.history)
    }

    fn validate_setup_idx(&self, setup_idx: usize) -> Result<usize, CommandError> {
        let setup_count = self.doc.setups.len();
        if setup_idx >= setup_count {
            return Err(CommandError::SetupOutOfRange {
                setup_idx,
                setup_count,
            });
        }
        Ok(setup_count)
    }

    fn validate_op_idx(&self, setup_idx: usize, op_idx: usize) -> Result<usize, CommandError> {
        self.validate_setup_idx(setup_idx)?;
        let op_count = self.doc.setups[setup_idx].operations.len();
        if op_idx >= op_count {
            return Err(CommandError::OperationOutOfRange {
                setup_idx,
                op_idx,
                op_count,
            });
        }
        Ok(op_count)
    }

    /// Validates and executes `cmd` atomically against the owned document and Undo history.
    ///
    /// - Failed commands return [`Err`] without modifying `self.doc` or pushing any Undo snapshot.
    /// - No-op commands (reordering to the same slot, renaming to an identical trimmed title, or
    ///   setting `suppressed` to its existing value) return [`Ok`] with `changed: false` and
    ///   record zero Undo snapshots.
    pub fn execute(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError> {
        match cmd {
            ProjectCommand::AddSetup { name, work_offset } => {
                let custom_name = validate_optional_name(name, "setup")?;
                self.history
                    .record_before_edit("Add Setup", None, &self.doc);
                let (setup_idx, _) = add_setup_in_project(&mut self.doc);
                if let Some(n) = custom_name {
                    self.doc.setups[setup_idx].name = n;
                }
                if let Some(slot) = work_offset {
                    self.doc.setups[setup_idx].wcs_slot = slot;
                }
                let s = &self.doc.setups[setup_idx];
                Ok(CommandOutcome::SetupAdded {
                    setup_idx,
                    setup_id: s.id.clone(),
                    wcs_slot: s.wcs_slot,
                })
            }
            ProjectCommand::DuplicateSetup { setup_idx, name } => {
                let setup_count = self.validate_setup_idx(setup_idx)?;
                let custom_name = validate_optional_name(name, "setup")?;
                self.history
                    .record_before_edit("Duplicate Setup", None, &self.doc);
                let new_idx = duplicate_setup_in_project(&mut self.doc, setup_idx).ok_or(
                    CommandError::SetupOutOfRange {
                        setup_idx,
                        setup_count,
                    },
                )?;
                if let Some(n) = custom_name {
                    self.doc.setups[new_idx].name = n;
                }
                let s = &self.doc.setups[new_idx];
                Ok(CommandOutcome::SetupDuplicated {
                    source_idx: setup_idx,
                    setup_idx: new_idx,
                    setup_id: s.id.clone(),
                    wcs_slot: s.wcs_slot,
                })
            }
            ProjectCommand::RemoveSetup { setup_idx } => {
                let setup_count = self.validate_setup_idx(setup_idx)?;
                if setup_count <= 1 {
                    return Err(CommandError::LastSetupCannotBeRemoved);
                }
                self.history
                    .record_before_edit("Delete Setup", None, &self.doc);
                let info = remove_setup_in_project(&mut self.doc, setup_idx)
                    .ok_or(CommandError::LastSetupCannotBeRemoved)?;
                Ok(CommandOutcome::SetupRemoved {
                    removed_id: info.removed_id,
                    removed_name: info.removed_name,
                    cleared_carryover_setup_ids: info.cleared_carryover_setup_ids,
                    remaining_setups: info.remaining_setups,
                })
            }
            ProjectCommand::ReorderSetup { from_idx, to_slot } => {
                let setup_count = self.validate_setup_idx(from_idx)?;
                validate_slot(to_slot, setup_count)?;
                if to_slot == from_idx || to_slot == from_idx + 1 {
                    return Ok(CommandOutcome::SetupReordered {
                        from_idx,
                        to_idx: from_idx,
                        changed: false,
                        invalidated_setup_ids: Vec::new(),
                    });
                }
                self.history
                    .record_before_edit("Reorder Setup", None, &self.doc);
                let (to_idx, invalidated_setup_ids) =
                    move_setup_to_slot_in_project(&mut self.doc, from_idx, to_slot).ok_or(
                        CommandError::SlotOutOfRange {
                            slot: to_slot,
                            max_slot: setup_count,
                        },
                    )?;
                Ok(CommandOutcome::SetupReordered {
                    from_idx,
                    to_idx,
                    changed: true,
                    invalidated_setup_ids,
                })
            }
            ProjectCommand::RenameSetup { setup_idx, name } => {
                self.validate_setup_idx(setup_idx)?;
                let new_name = validate_trimmed_name(&name, "setup")?;
                let old_name = self.doc.setups[setup_idx].name.clone();
                let setup_id = self.doc.setups[setup_idx].id.clone();
                if old_name == new_name {
                    return Ok(CommandOutcome::SetupRenamed {
                        setup_idx,
                        setup_id,
                        old_name,
                        new_name,
                        changed: false,
                    });
                }
                self.history
                    .record_before_edit("Rename Setup", None, &self.doc);
                self.doc.setups[setup_idx].name = new_name.clone();
                Ok(CommandOutcome::SetupRenamed {
                    setup_idx,
                    setup_id,
                    old_name,
                    new_name,
                    changed: true,
                })
            }
            ProjectCommand::AddOperation {
                setup_idx,
                kind,
                adaptive_2d,
                name,
                tool_library,
            } => {
                let setup_count = self.validate_setup_idx(setup_idx)?;
                let custom_name = validate_optional_name(name, "operation")?;
                let label = if adaptive_2d {
                    "Add 2D Adaptive Clearing".to_string()
                } else {
                    format!("Add {}", kind.label())
                };
                self.history.record_before_edit(label, None, &self.doc);
                let fallback_lib = empty_tool_library();
                let lib = tool_library.as_ref().unwrap_or(&fallback_lib);
                let before_rest = snapshot_rest_upstream_ids(&self.doc.setups[setup_idx]);
                let op_idx = if adaptive_2d {
                    create_adaptive_2d_operation_in_setup(&mut self.doc, lib, setup_idx)
                } else {
                    create_default_operation_in_setup(&mut self.doc, lib, setup_idx, kind)
                }
                .ok_or(CommandError::SetupOutOfRange {
                    setup_idx,
                    setup_count,
                })?;
                if let Some(n) = custom_name {
                    self.doc.setups[setup_idx].operations[op_idx].name = n;
                }
                let op_id = self.doc.setups[setup_idx].operations[op_idx].id.clone();
                let tool_id = self.doc.setups[setup_idx].operations[op_idx]
                    .tool_id
                    .clone();
                let setup = &mut self.doc.setups[setup_idx];
                let mut invalidated_op_ids = invalidate_changed_rest_dependents_returning_ids(
                    setup,
                    &before_rest,
                    Some(op_idx),
                );
                for id in mark_ops_dirty_with_rest_returning_ids(setup, &[op_idx]) {
                    if id != op_id && !invalidated_op_ids.contains(&id) {
                        invalidated_op_ids.push(id);
                    }
                }
                Ok(CommandOutcome::OperationAdded {
                    setup_idx,
                    op_idx,
                    op_id,
                    tool_id,
                    invalidated_op_ids,
                })
            }
            ProjectCommand::DuplicateOperation {
                setup_idx,
                op_idx,
                name,
            } => {
                let op_count = self.validate_op_idx(setup_idx, op_idx)?;
                let custom_name = validate_optional_name(name, "operation")?;
                self.history
                    .record_before_edit("Duplicate Operation", None, &self.doc);
                let (new_idx, invalidated_op_ids) =
                    duplicate_operation_in_setup(&mut self.doc.setups[setup_idx], op_idx).ok_or(
                        CommandError::OperationOutOfRange {
                            setup_idx,
                            op_idx,
                            op_count,
                        },
                    )?;
                if let Some(n) = custom_name {
                    self.doc.setups[setup_idx].operations[new_idx].name = n;
                }
                let op_id = self.doc.setups[setup_idx].operations[new_idx].id.clone();
                Ok(CommandOutcome::OperationDuplicated {
                    setup_idx,
                    source_idx: op_idx,
                    op_idx: new_idx,
                    op_id,
                    invalidated_op_ids,
                })
            }
            ProjectCommand::RemoveOperation { setup_idx, op_idx } => {
                let op_count = self.validate_op_idx(setup_idx, op_idx)?;
                let removed_id = self.doc.setups[setup_idx].operations[op_idx].id.clone();
                let removed_name = self.doc.setups[setup_idx].operations[op_idx].name.clone();
                self.history
                    .record_before_edit("Delete Operation", None, &self.doc);
                let invalidated_op_ids =
                    delete_operation_in_setup(&mut self.doc.setups[setup_idx], op_idx).ok_or(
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
                    remaining_ops: self.doc.setups[setup_idx].operations.len(),
                    invalidated_op_ids,
                })
            }
            ProjectCommand::ReorderOperation {
                setup_idx,
                from_idx,
                to_slot,
            } => {
                let op_count = self.validate_op_idx(setup_idx, from_idx)?;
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
                self.history
                    .record_before_edit("Reorder Operation", None, &self.doc);
                let (to_idx, invalidated_op_ids) =
                    move_operation_to_slot(&mut self.doc.setups[setup_idx], from_idx, to_slot)
                        .ok_or(CommandError::SlotOutOfRange {
                            slot: to_slot,
                            max_slot: op_count,
                        })?;
                Ok(CommandOutcome::OperationReordered {
                    setup_idx,
                    from_idx,
                    to_idx,
                    changed: true,
                    invalidated_op_ids,
                })
            }
            ProjectCommand::SetOperationSuppressed {
                setup_idx,
                op_idx,
                suppressed,
            } => {
                let op_count = self.validate_op_idx(setup_idx, op_idx)?;
                let op_id = self.doc.setups[setup_idx].operations[op_idx].id.clone();
                if self.doc.setups[setup_idx].operations[op_idx].suppressed == suppressed {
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
                self.history.record_before_edit(label, None, &self.doc);
                let invalidated_op_ids = set_operation_suppressed_with_report(
                    &mut self.doc.setups[setup_idx],
                    op_idx,
                    suppressed,
                )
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
            ProjectCommand::SetOperationBottomHeightWcs {
                setup_idx,
                op_idx,
                z_wcs,
            } => {
                self.validate_op_idx(setup_idx, op_idx)?;
                if !z_wcs.is_finite() {
                    return Err(CommandError::NonFiniteCoordinate { field: "z_wcs" });
                }
                let op_id = self.doc.setups[setup_idx].operations[op_idx].id.clone();
                let old_bottom_height = self.doc.setups[setup_idx].operations[op_idx]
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
                self.history.record_before_edit(
                    "Set Operation Bottom Z from Measure",
                    None,
                    &self.doc,
                );
                self.doc.setups[setup_idx].operations[op_idx].heights.bottom =
                    new_bottom_height.clone();
                let invalidated_op_ids = mark_ops_dirty_with_rest_returning_ids(
                    &mut self.doc.setups[setup_idx],
                    &[op_idx],
                );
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
        }
    }
}

fn validate_slot(slot: usize, max_slot: usize) -> Result<(), CommandError> {
    if slot > max_slot {
        return Err(CommandError::SlotOutOfRange { slot, max_slot });
    }
    Ok(())
}

fn validate_trimmed_name(raw: &str, entity: &'static str) -> Result<String, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CommandError::EmptyName { entity });
    }
    Ok(trimmed.to_string())
}

fn validate_optional_name(
    raw: Option<String>,
    entity: &'static str,
) -> Result<Option<String>, CommandError> {
    raw.map(|s| validate_trimmed_name(&s, entity)).transpose()
}

fn empty_tool_library() -> ToolLibrary {
    ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: String::new(),
        tools: Vec::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::{CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd, *};
    use chip_cam::{Operation, OperationStatus, RestMachiningMode};
    use chip_tools::{CutterGeometry, Tool};

    fn flat_em(id: &str, number: u32, dia: f64) -> Tool {
        let mut t = ToolLibrary::default()
            .tools
            .into_iter()
            .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
            .expect("starter flat endmill");
        t.id = ToolId(id.into());
        t.tool_number = number;
        t.name = format!("Flat {dia}mm");
        if let CutterGeometry::FlatEndmill {
            diameter_mm,
            shank_diameter_mm,
            ..
        } = &mut t.geometry
        {
            *diameter_mm = dia;
            *shank_diameter_mm = dia;
        }
        t
    }

    fn rest_session() -> ProjectSession {
        let mut doc = ProjectDocument::new("Rest Lifecycle");
        let tool = flat_em("em_6", 1, 6.0);
        doc.ensure_tool_embedded(&tool);
        let mk = |id: &str, rest: RestMachiningMode| {
            let mut op = Operation::new(id, id, OperationKind::Pocket2D);
            op.tool_id = Some(tool.id.clone());
            op.passes.rest_machining.mode = rest;
            op.runtime_status = OperationStatus::Clean;
            op
        };
        doc.setups[0].operations = vec![
            mk("op_rough", RestMachiningMode::Disabled),
            mk(
                "op_rest",
                RestMachiningMode::FromPrecedingOperations {
                    source_op_ids: vec![],
                },
            ),
            mk(
                "op_rest_2",
                RestMachiningMode::FromPrecedingOperations {
                    source_op_ids: vec!["op_rest".into()],
                },
            ),
        ];
        ProjectSession::new(doc)
    }

    fn s_add(name: Option<&str>, work_offset: Option<WorkOffsetSlot>) -> Cmd {
        Cmd::AddSetup {
            name: name.map(Into::into),
            work_offset,
        }
    }
    fn s_dup(setup_idx: usize, name: Option<&str>) -> Cmd {
        Cmd::DuplicateSetup {
            setup_idx,
            name: name.map(Into::into),
        }
    }
    fn op_add(
        kind: OperationKind,
        adaptive_2d: bool,
        name: Option<&str>,
        lib: Option<ToolLibrary>,
    ) -> Cmd {
        Cmd::AddOperation {
            setup_idx: 0,
            kind,
            adaptive_2d,
            name: name.map(Into::into),
            tool_library: lib,
        }
    }

    #[test]
    fn all_ten_commands_happy_path_and_serde_roundtrip() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct CW {
            cmd: Cmd,
        }
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct OW {
            out: Out,
        }

        let cmds = vec![
            s_add(Some("  Op 2 Flip  "), Some(WorkOffsetSlot::G56)),
            s_dup(0, Some("  Op 1 Copy  ")),
            Cmd::RenameSetup {
                setup_idx: 1,
                name: "  Op 1 Renamed  ".into(),
            },
            Cmd::ReorderSetup {
                from_idx: 2,
                to_slot: 0,
            },
            Cmd::RemoveSetup { setup_idx: 0 },
            op_add(
                OperationKind::Facing,
                false,
                Some("  Face Top  "),
                Some(ToolLibrary::default()),
            ),
            op_add(OperationKind::Pocket2D, true, None, None),
            Cmd::DuplicateOperation {
                setup_idx: 0,
                op_idx: 0,
                name: Some("  Face Copy  ".into()),
            },
            Cmd::ReorderOperation {
                setup_idx: 0,
                from_idx: 0,
                to_slot: 3,
            },
            Cmd::SetOperationSuppressed {
                setup_idx: 0,
                op_idx: 0,
                suppressed: true,
            },
            Cmd::RemoveOperation {
                setup_idx: 0,
                op_idx: 0,
            },
        ];
        let mut s = ProjectSession::new(ProjectDocument::new("Happy Path"));
        let mut outs = Vec::new();
        for c in &cmds {
            let txt = toml::to_string(&CW { cmd: c.clone() }).unwrap();
            assert_eq!(toml::from_str::<CW>(&txt).unwrap().cmd, *c);
            let o = s.execute(c.clone()).unwrap();
            let otxt = toml::to_string(&OW { out: o.clone() }).unwrap();
            assert_eq!(toml::from_str::<OW>(&otxt).unwrap().out, o);
            outs.push(o);
        }
        assert!(matches!(
            outs[0],
            Out::SetupAdded {
                setup_idx: 1,
                wcs_slot: WorkOffsetSlot::G56,
                ..
            }
        ));
        assert!(matches!(
            outs[1],
            Out::SetupDuplicated {
                source_idx: 0,
                setup_idx: 1,
                wcs_slot: WorkOffsetSlot::G55,
                ..
            }
        ));
        assert!(
            matches!(&outs[2], Out::SetupRenamed { old_name, new_name, changed: true, .. } if old_name == "Op 1 Copy" && new_name == "Op 1 Renamed")
        );
        assert!(matches!(
            outs[3],
            Out::SetupReordered {
                from_idx: 2,
                to_idx: 0,
                changed: true,
                ..
            }
        ));
        assert!(matches!(
            outs[4],
            Out::SetupRemoved {
                remaining_setups: 2,
                ..
            }
        ));
        assert!(matches!(
            outs[5],
            Out::OperationAdded {
                op_idx: 0,
                tool_id: Some(_),
                ..
            }
        ));
        assert!(matches!(
            outs[6],
            Out::OperationAdded {
                op_idx: 1,
                tool_id: Some(_),
                ..
            }
        ));
        assert!(matches!(
            outs[7],
            Out::OperationDuplicated {
                source_idx: 0,
                op_idx: 1,
                ..
            }
        ));
        assert!(matches!(
            outs[8],
            Out::OperationReordered {
                from_idx: 0,
                to_idx: 2,
                changed: true,
                ..
            }
        ));
        assert!(matches!(
            outs[9],
            Out::OperationSuppressedChanged {
                suppressed: true,
                changed: true,
                ..
            }
        ));
        assert!(matches!(
            outs[10],
            Out::OperationRemoved {
                remaining_ops: 2,
                ..
            }
        ));

        let no_lib = toml::to_string(&CW {
            cmd: op_add(OperationKind::Facing, false, None, None),
        })
        .unwrap();
        assert!(!no_lib.contains("tool_library"));
    }

    #[test]
    fn sequential_add_and_duplicate_setup_allocate_unused_wcs_slots_without_collision() {
        let mut s = ProjectSession::new(ProjectDocument::new("WCS"));
        let next_slot = |s: &mut ProjectSession| match s.execute(s_add(None, None)).unwrap() {
            Out::SetupAdded { wcs_slot, .. } => wcs_slot,
            other => panic!("{other:?}"),
        };
        assert_eq!(s.doc().setups[0].wcs_slot, WorkOffsetSlot::G54);
        assert_eq!(next_slot(&mut s), WorkOffsetSlot::G55);
        assert!(matches!(
            s.execute(s_dup(0, None)).unwrap(),
            Out::SetupDuplicated {
                setup_idx: 1,
                wcs_slot: WorkOffsetSlot::G56,
                ..
            }
        ));
        s.execute(Cmd::RemoveSetup { setup_idx: 2 }).unwrap(); // frees G55
        assert_eq!(next_slot(&mut s), WorkOffsetSlot::G55);
        assert!(matches!(
            s.execute(s_add(Some("Plate"), Some(WorkOffsetSlot::G58)))
                .unwrap(),
            Out::SetupAdded {
                wcs_slot: WorkOffsetSlot::G58,
                ..
            }
        ));
        assert_eq!(next_slot(&mut s), WorkOffsetSlot::G57);
        assert_eq!(next_slot(&mut s), WorkOffsetSlot::G59);
        assert_eq!(next_slot(&mut s), WorkOffsetSlot::G59);
    }

    #[test]
    fn duplicate_setup_marks_cloned_ops_dirty_and_rejects_errors_atomically() {
        let mut doc = ProjectDocument::new("Dup");
        let mut op = Operation::new("op_1", "Face", OperationKind::Facing);
        op.runtime_status = OperationStatus::Clean;
        doc.setups[0].operations.push(op);
        let mut s = ProjectSession::new(doc);
        let before = s.doc().clone();

        assert_eq!(
            s.execute(s_dup(3, None)),
            Err(ErrKind::SetupOutOfRange {
                setup_idx: 3,
                setup_count: 1
            })
        );
        assert_eq!(
            s.execute(s_dup(0, Some("   "))),
            Err(ErrKind::EmptyName { entity: "setup" })
        );
        assert_eq!(s.undo_len(), 0);
        assert_eq!(s.doc().setups, before.setups);

        let out = s.execute(s_dup(0, Some("Flip Copy"))).unwrap();
        assert!(matches!(
            out,
            Out::SetupDuplicated {
                source_idx: 0,
                setup_idx: 1,
                wcs_slot: WorkOffsetSlot::G55,
                ..
            }
        ));
        assert_eq!(
            s.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
        assert_eq!(
            s.doc().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );
    }

    #[test]
    fn remove_setup_clears_carryover_dirties_downstream_and_guards_last_setup() {
        let mut s = ProjectSession::new(ProjectDocument::new("Carryover"));
        s.execute(s_add(Some("Op 2"), None)).unwrap();
        let (s1_id, s1_name) = (s.doc().setups[0].id.clone(), s.doc().setups[0].name.clone());
        let s2_id = s.doc().setups[1].id.clone();
        {
            let doc = s.legacy_doc_mut();
            doc.setups[1].carryover_from_setup_id = Some(s1_id.clone());
            let mut op = Operation::new("op_s2", "Face", OperationKind::Facing);
            op.runtime_status = OperationStatus::Clean;
            doc.setups[1].operations.push(op);
        }
        s.clear_history();

        let removed = s.execute(Cmd::RemoveSetup { setup_idx: 0 }).unwrap();
        assert_eq!(
            removed,
            Out::SetupRemoved {
                removed_id: s1_id,
                removed_name: s1_name,
                cleared_carryover_setup_ids: vec![s2_id],
                remaining_setups: 1
            }
        );
        assert_eq!(s.doc().setups[0].carryover_from_setup_id, None);
        assert_eq!(
            s.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        let before = s.doc().clone();
        let err = s.execute(Cmd::RemoveSetup { setup_idx: 0 }).unwrap_err();
        assert_eq!(err, ErrKind::LastSetupCannotBeRemoved);
        assert_eq!(
            err.to_string(),
            "cannot remove the last remaining setup in a project"
        );
        assert_eq!(
            s.execute(Cmd::RemoveSetup { setup_idx: 5 }),
            Err(ErrKind::SetupOutOfRange {
                setup_idx: 5,
                setup_count: 1
            })
        );
        assert_eq!(s.undo_len(), 1);
        assert_eq!(s.doc().setups, before.setups);
    }

    #[test]
    fn reorder_setup_dirties_carryover_dependents_preserves_independent_and_skips_noop_undo() {
        let mut s = ProjectSession::new(ProjectDocument::new("Reorder"));
        s.execute(s_add(Some("Op 2"), None)).unwrap();
        s.execute(s_add(Some("Op 3"), None)).unwrap();
        let (s1_id, s2_id) = (s.doc().setups[0].id.clone(), s.doc().setups[1].id.clone());
        {
            let doc = s.legacy_doc_mut();
            doc.setups[1].carryover_from_setup_id = Some(s1_id);
            for (i, st) in doc.setups.iter_mut().enumerate() {
                let mut op = Operation::new(format!("op_{i}"), "Face", OperationKind::Facing);
                op.runtime_status = OperationStatus::Clean;
                st.operations.push(op);
            }
        }
        s.clear_history();

        for noop_slot in [1, 2] {
            let r = s
                .execute(Cmd::ReorderSetup {
                    from_idx: 1,
                    to_slot: noop_slot,
                })
                .unwrap();
            assert_eq!(
                r,
                Out::SetupReordered {
                    from_idx: 1,
                    to_idx: 1,
                    changed: false,
                    invalidated_setup_ids: vec![]
                }
            );
            assert_eq!(s.undo_len(), 0);
        }
        assert_eq!(
            s.execute(Cmd::ReorderSetup {
                from_idx: 0,
                to_slot: 4
            }),
            Err(ErrKind::SlotOutOfRange {
                slot: 4,
                max_slot: 3
            })
        );
        assert_eq!(s.undo_len(), 0);

        let moved = s
            .execute(Cmd::ReorderSetup {
                from_idx: 1,
                to_slot: 0,
            })
            .unwrap();
        assert_eq!(
            moved,
            Out::SetupReordered {
                from_idx: 1,
                to_idx: 0,
                changed: true,
                invalidated_setup_ids: vec![s2_id]
            }
        );
        assert_eq!(
            s.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            s.doc().setups[1].operations[0].runtime_status,
            OperationStatus::Clean
        );
        assert_eq!(
            s.doc().setups[2].operations[0].runtime_status,
            OperationStatus::Clean
        );
    }

    #[test]
    fn rename_setup_trims_validates_skips_noop_and_preserves_clean_ops() {
        let mut doc = ProjectDocument::new("Rename");
        let mut op = Operation::new("op_clean", "Face", OperationKind::Facing);
        op.runtime_status = OperationStatus::Clean;
        doc.setups[0].operations.push(op);
        let mut s = ProjectSession::new(doc);

        for bad in ["", "  \t\n "] {
            let err = s
                .execute(Cmd::RenameSetup {
                    setup_idx: 0,
                    name: bad.into(),
                })
                .unwrap_err();
            assert_eq!(err, ErrKind::EmptyName { entity: "setup" });
            assert_eq!(err.to_string(), "setup name must not be empty");
            assert_eq!(s.undo_len(), 0);
        }
        let cur = s.doc().setups[0].name.clone();
        assert!(matches!(
            s.execute(Cmd::RenameSetup {
                setup_idx: 0,
                name: format!("  {cur}  ")
            })
            .unwrap(),
            Out::SetupRenamed { changed: false, .. }
        ));
        assert_eq!(s.undo_len(), 0);

        let res = s
            .execute(Cmd::RenameSetup {
                setup_idx: 0,
                name: "  Op 1 - Vise Datum  ".into(),
            })
            .unwrap();
        assert_eq!(
            res,
            Out::SetupRenamed {
                setup_idx: 0,
                setup_id: "setup_1".into(),
                old_name: cur,
                new_name: "Op 1 - Vise Datum".into(),
                changed: true
            }
        );
        assert_eq!(
            s.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
        assert_eq!(s.undo_len(), 1);
    }

    #[test]
    fn add_operation_embeds_compatible_tool_prefers_doc_tools_and_supports_adaptive_2d() {
        let mut s = ProjectSession::new(ProjectDocument::new("Add Op"));
        let lib = ToolLibrary {
            schema_version: 1,
            name: "Shop".into(),
            tools: vec![flat_em("lib_em_8", 2, 8.0)],
        };

        let err = s
            .execute(op_add(
                OperationKind::Facing,
                false,
                Some("   "),
                Some(lib.clone()),
            ))
            .unwrap_err();
        assert_eq!(
            err,
            ErrKind::EmptyName {
                entity: "operation"
            }
        );
        assert_eq!(err.to_string(), "operation name must not be empty");
        assert!(s.undo_len() == 0 && s.doc().tools.is_empty());

        let o1 = s
            .execute(op_add(
                OperationKind::Facing,
                false,
                Some("  Face Stock  "),
                Some(lib),
            ))
            .unwrap();
        assert!(
            matches!(&o1, Out::OperationAdded { op_idx: 0, tool_id: Some(t), invalidated_op_ids, .. } if t.0 == "lib_em_8" && invalidated_op_ids.is_empty())
        );
        assert!(s.doc().tools.len() == 1 && s.doc().setups[0].operations[0].preset_id.is_some());
        assert_eq!(s.doc().setups[0].operations[0].name, "Face Stock");

        let alt = ToolLibrary {
            schema_version: 1,
            name: "Alt".into(),
            tools: vec![flat_em("alt_em_12", 5, 12.0)],
        };
        let o2 = s
            .execute(op_add(OperationKind::Facing, true, None, Some(alt)))
            .unwrap();
        assert!(
            matches!(&o2, Out::OperationAdded { op_idx: 1, tool_id: Some(t), .. } if t.0 == "lib_em_8")
        );
        let op2 = &s.doc().setups[0].operations[1];
        assert!(op2.kind == OperationKind::Pocket2D && op2.is_adaptive_2d());
        assert_eq!(s.peek_undo_label(), Some("Add 2D Adaptive Clearing"));
    }

    #[test]
    fn operation_lifecycle_commands_propagate_rest_invalidation_and_guard_bounds() {
        let rest_ids = vec!["op_rest".to_string(), "op_rest_2".to_string()];

        let mut ds = rest_session();
        let d_out = ds
            .execute(Cmd::DuplicateOperation {
                setup_idx: 0,
                op_idx: 0,
                name: None,
            })
            .unwrap();
        assert!(
            matches!(&d_out, Out::OperationDuplicated { source_idx: 0, op_idx: 1, invalidated_op_ids, .. } if invalidated_op_ids == &rest_ids)
        );
        assert_eq!(
            ds.doc().setups[0].operations[2].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            ds.doc().setups[0].operations[3].runtime_status,
            OperationStatus::Dirty
        );

        let mut rs = rest_session();
        let r_out = rs
            .execute(Cmd::RemoveOperation {
                setup_idx: 0,
                op_idx: 0,
            })
            .unwrap();
        assert_eq!(
            r_out,
            Out::OperationRemoved {
                setup_idx: 0,
                removed_id: "op_rough".into(),
                removed_name: "op_rough".into(),
                remaining_ops: 2,
                invalidated_op_ids: rest_ids.clone()
            }
        );
        assert!(
            rs.doc().setups[0]
                .operations
                .iter()
                .all(|o| o.runtime_status == OperationStatus::Dirty)
        );

        let mut ms = rest_session();
        assert_eq!(
            ms.execute(Cmd::ReorderOperation {
                setup_idx: 0,
                from_idx: 0,
                to_slot: 1
            })
            .unwrap(),
            Out::OperationReordered {
                setup_idx: 0,
                from_idx: 0,
                to_idx: 0,
                changed: false,
                invalidated_op_ids: vec![]
            }
        );
        assert_eq!(ms.undo_len(), 0);
        assert_eq!(
            ms.execute(Cmd::ReorderOperation {
                setup_idx: 0,
                from_idx: 0,
                to_slot: 2
            })
            .unwrap(),
            Out::OperationReordered {
                setup_idx: 0,
                from_idx: 0,
                to_idx: 1,
                changed: true,
                invalidated_op_ids: rest_ids
            }
        );
        assert_eq!(
            ms.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            ms.doc().setups[0].operations[1].runtime_status,
            OperationStatus::Clean
        );
        assert_eq!(
            ms.doc().setups[0].operations[2].runtime_status,
            OperationStatus::Dirty
        );

        let mut ss = rest_session();
        assert_eq!(
            ss.execute(Cmd::SetOperationSuppressed {
                setup_idx: 0,
                op_idx: 0,
                suppressed: false
            })
            .unwrap(),
            Out::OperationSuppressedChanged {
                setup_idx: 0,
                op_idx: 0,
                op_id: "op_rough".into(),
                suppressed: false,
                changed: false,
                invalidated_op_ids: vec![]
            }
        );
        assert_eq!(ss.undo_len(), 0);
        let all_ids = vec![
            "op_rough".to_string(),
            "op_rest".to_string(),
            "op_rest_2".to_string(),
        ];
        assert_eq!(
            ss.execute(Cmd::SetOperationSuppressed {
                setup_idx: 0,
                op_idx: 0,
                suppressed: true
            })
            .unwrap(),
            Out::OperationSuppressedChanged {
                setup_idx: 0,
                op_idx: 0,
                op_id: "op_rough".into(),
                suppressed: true,
                changed: true,
                invalidated_op_ids: all_ids.clone()
            }
        );
        assert!(
            ss.doc().setups[0]
                .operations
                .iter()
                .all(|o| o.runtime_status == OperationStatus::Dirty)
        );
        for op in &mut ss.legacy_doc_mut().setups[0].operations {
            op.runtime_status = OperationStatus::Clean;
        }
        assert_eq!(
            ss.execute(Cmd::SetOperationSuppressed {
                setup_idx: 0,
                op_idx: 0,
                suppressed: false
            })
            .unwrap(),
            Out::OperationSuppressedChanged {
                setup_idx: 0,
                op_idx: 0,
                op_id: "op_rough".into(),
                suppressed: false,
                changed: true,
                invalidated_op_ids: all_ids
            }
        );

        let (hist_before, doc_before) = (ss.undo_len(), ss.doc().clone());
        assert_eq!(
            ss.execute(Cmd::RemoveOperation {
                setup_idx: 0,
                op_idx: 9
            }),
            Err(ErrKind::OperationOutOfRange {
                setup_idx: 0,
                op_idx: 9,
                op_count: 3
            })
        );
        assert_eq!(
            ss.execute(Cmd::ReorderOperation {
                setup_idx: 0,
                from_idx: 0,
                to_slot: 9
            }),
            Err(ErrKind::SlotOutOfRange {
                slot: 9,
                max_slot: 3
            })
        );
        assert_eq!(
            ss.execute(Cmd::SetOperationSuppressed {
                setup_idx: 4,
                op_idx: 0,
                suppressed: true
            }),
            Err(ErrKind::SetupOutOfRange {
                setup_idx: 4,
                setup_count: 1
            })
        );
        assert!(ss.undo_len() == hist_before && ss.doc().setups == doc_before.setups);
    }

    #[test]
    fn undo_and_redo_roundtrips_for_every_mutating_command_and_branching_edit() {
        let mut s = ProjectSession::with_history_depth(ProjectDocument::new("Undo/Redo"), 50);
        let steps: Vec<(Cmd, &str)> = vec![
            (s_add(Some("Op 2"), None), "Add Setup"),
            (s_dup(0, None), "Duplicate Setup"),
            (
                Cmd::RenameSetup {
                    setup_idx: 1,
                    name: "Renamed Copy".into(),
                },
                "Rename Setup",
            ),
            (
                Cmd::ReorderSetup {
                    from_idx: 2,
                    to_slot: 0,
                },
                "Reorder Setup",
            ),
            (Cmd::RemoveSetup { setup_idx: 0 }, "Delete Setup"),
            (
                op_add(
                    OperationKind::Facing,
                    false,
                    None,
                    Some(ToolLibrary::default()),
                ),
                "Add Facing",
            ),
            (
                Cmd::DuplicateOperation {
                    setup_idx: 0,
                    op_idx: 0,
                    name: None,
                },
                "Duplicate Operation",
            ),
            (
                Cmd::ReorderOperation {
                    setup_idx: 0,
                    from_idx: 0,
                    to_slot: 2,
                },
                "Reorder Operation",
            ),
            (
                Cmd::SetOperationSuppressed {
                    setup_idx: 0,
                    op_idx: 0,
                    suppressed: true,
                },
                "Suppress Operation",
            ),
            (
                Cmd::RemoveOperation {
                    setup_idx: 0,
                    op_idx: 0,
                },
                "Delete Operation",
            ),
        ];
        for (cmd, lbl) in steps {
            let (before, prev) = (s.doc().clone(), s.undo_len());
            s.execute(cmd).unwrap();
            let after = s.doc().clone();
            assert!(
                s.undo_len() == prev + 1
                    && s.redo_len() == 0
                    && s.peek_undo_label() == Some(lbl)
                    && s.can_undo()
                    && !s.can_redo()
            );
            assert_eq!(s.undo().as_deref(), Some(lbl));
            assert!(
                s.doc().setups == before.setups
                    && s.doc().tools == before.tools
                    && s.undo_len() == prev
                    && s.redo_len() == 1
                    && s.peek_redo_label() == Some(lbl)
            );
            assert_eq!(s.redo().as_deref(), Some(lbl));
            assert!(
                s.doc().setups == after.setups
                    && s.doc().tools == after.tools
                    && s.undo_len() == prev + 1
                    && s.redo_len() == 0
            );
        }
        assert!(s.undo().is_some() && s.redo_len() == 1);
        s.execute(Cmd::RenameSetup {
            setup_idx: 0,
            name: "Branch Edit".into(),
        })
        .unwrap();
        assert!(s.redo_len() == 0 && !s.can_redo());

        s.replace_document(ProjectDocument::new("Fresh Project"));
        assert!(s.undo_len() == 0 && s.redo_len() == 0);
        assert_eq!(s.into_document().project_name, "Fresh Project");
    }

    #[test]
    fn set_operation_bottom_height_wcs_roundtrips_undo_invalidates_rest_and_rejects_non_finite() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct CW {
            cmd: Cmd,
        }
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct OW {
            out: Out,
        }

        let mut s = rest_session();
        let old_h = s.doc().setups[0].operations[0].heights.bottom.clone();

        // Reject NaN / Inf / out-of-range before recording history or mutating doc
        let before = s.doc().clone();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                s.execute(Cmd::SetOperationBottomHeightWcs {
                    setup_idx: 0,
                    op_idx: 0,
                    z_wcs: bad,
                }),
                Err(ErrKind::NonFiniteCoordinate { field: "z_wcs" })
            );
        }
        assert_eq!(
            s.execute(Cmd::SetOperationBottomHeightWcs {
                setup_idx: 0,
                op_idx: 9,
                z_wcs: -5.0,
            }),
            Err(ErrKind::OperationOutOfRange {
                setup_idx: 0,
                op_idx: 9,
                op_count: 3,
            })
        );
        assert_eq!(s.undo_len(), 0);
        assert_eq!(s.doc().setups, before.setups);

        let cmd = Cmd::SetOperationBottomHeightWcs {
            setup_idx: 0,
            op_idx: 0,
            z_wcs: -8.25,
        };
        let txt = toml::to_string(&CW { cmd: cmd.clone() }).unwrap();
        assert_eq!(toml::from_str::<CW>(&txt).unwrap().cmd, cmd);

        let out = s.execute(cmd.clone()).unwrap();
        let otxt = toml::to_string(&OW { out: out.clone() }).unwrap();
        assert_eq!(toml::from_str::<OW>(&otxt).unwrap().out, out);

        assert_eq!(
            out,
            Out::OperationBottomHeightUpdated {
                setup_idx: 0,
                op_idx: 0,
                op_id: "op_rough".into(),
                old_bottom_height: old_h.clone(),
                new_bottom_height: HeightSpec::new(HeightReference::WcsOrigin, -8.25),
                changed: true,
                invalidated_op_ids: vec!["op_rough".into(), "op_rest".into(), "op_rest_2".into(),],
            }
        );
        assert!(
            s.doc().setups[0]
                .operations
                .iter()
                .all(|o| o.runtime_status == OperationStatus::Dirty)
        );
        assert_eq!(s.undo_len(), 1);

        // No-op repeat does not push Undo
        let noop = s.execute(cmd).unwrap();
        assert!(matches!(
            noop,
            Out::OperationBottomHeightUpdated { changed: false, .. }
        ));
        assert_eq!(s.undo_len(), 1);

        // Undo restores exact previous height
        assert_eq!(
            s.undo().as_deref(),
            Some("Set Operation Bottom Z from Measure")
        );
        assert_eq!(s.doc().setups[0].operations[0].heights.bottom, old_h);
        assert!(s.redo().is_some());
        assert_eq!(
            s.doc().setups[0].operations[0].heights.bottom,
            HeightSpec::new(HeightReference::WcsOrigin, -8.25)
        );
    }
}
