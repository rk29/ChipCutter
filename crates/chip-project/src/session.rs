//! Transactional command-based core session boundary ([`ProjectSession`]) owning a private
//! [`ProjectDocument`] and [`UndoHistory`] (`chip-project`).
//!
//! All migrated Setup Lifecycle, Operation Lifecycle, Setup Configuration (`D1`), Keep-Out Region
//! (`D3`), Operation Configuration / Advisor (`D2`), Workholding / Wizards (`D4`), and Part
//! Placement / Pattern / Sheet Nesting (`D5`) mutations execute exclusively through
//! [`ProjectSession::execute`] / [`ProjectSession::execute_with_context`], enforcing identical
//! validation, invalidation, and atomic Undo/Redo snapshots across desktop GUI, CLI, and MCP.

use crate::{
    commands::execute_project_command,
    document::ProjectDocument,
    history::UndoHistory,
    query::{ProjectQuery, QueryContext, QueryError, QueryOutcome, execute_project_query},
};

pub use crate::commands::{
    CommandError, CommandOutcome, LayFlatTarget, ModelPosePatch, PartPosePatch, ProjectCommand,
    SelectionEditMode, SelectionTarget, SketchEntityInsert, SwapToolChoice,
};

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

    /// Validates and executes `cmd` atomically against the owned document and Undo history using
    /// an empty [`QueryContext`].
    ///
    /// - Failed commands return [`Err`] without modifying `self.doc` or pushing any Undo snapshot.
    /// - True no-op commands return [`Ok`] with `changed: false` and record zero Undo snapshots.
    pub fn execute(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError> {
        self.execute_with_context(cmd, &QueryContext::empty())
    }

    /// Validates and executes `cmd` atomically against the owned document, Undo history, and
    /// caller-supplied borrowed runtime [`QueryContext`] (e.g., loaded `CadDocument`s for
    /// workholding wizards, part placement grounding, patterns, and 2D sheet nesting).
    ///
    /// Keeping runtime CAD assets in `ctx` allows [`ProjectCommand`] to remain 100% serializable
    /// without embedding heavy geometry blobs.
    pub fn execute_with_context(
        &mut self,
        cmd: ProjectCommand,
        ctx: &QueryContext<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        execute_project_command(&mut self.doc, &mut self.history, cmd, ctx)
    }
}
