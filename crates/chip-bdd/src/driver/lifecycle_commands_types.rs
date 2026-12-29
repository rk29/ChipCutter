//! Driver-neutral request, outcome, and world-state DTOs for Phase 53 Setup & Operation Lifecycle
//! cross-surface parity scenarios (`p53-m5`).

use chip_cam::WorkOffsetSlot;
use chip_project::ProjectDocument;

use crate::steps::params::{OpLifecycleChange, SetupLifecycleFault};

/// Snapshot of a project's setup list identity & work offsets used to prove rejected requests
/// leave the project completely unchanged.
pub type SetupSummarySnapshot = Vec<(String, String, WorkOffsetSlot)>;

/// Captures `(id, name, wcs_slot)` for every setup in `project`.
#[must_use]
pub fn snapshot_setup_list(project: &ProjectDocument) -> SetupSummarySnapshot {
    project
        .setups
        .iter()
        .map(|s| (s.id.clone(), s.name.clone(), s.wcs_slot))
        .collect()
}

/// Observation returned after submitting an invalid single-fault setup lifecycle request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P53FaultRejectionObs {
    pub fault: SetupLifecycleFault,
    pub rejected: bool,
    pub error_message: String,
    pub setups_before: SetupSummarySnapshot,
    pub setups_after: SetupSummarySnapshot,
}

/// Cross-driver Setup & Operation Lifecycle request dispatched through
/// [`crate::driver::BddDriver::lifecycle_command_execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleCommandRequest {
    AddSetup,
    DuplicateSetup {
        setup_idx: usize,
    },
    RemoveSetup {
        setup_idx: usize,
    },
    RenameSetup {
        setup_idx: usize,
        new_name: String,
    },
    ApplyUpstreamOpLifecycle {
        setup_idx: usize,
        upstream_op_idx: usize,
        rest_op_idx: usize,
        change: OpLifecycleChange,
    },
    SubmitInvalidSetupFault {
        fault: SetupLifecycleFault,
    },
    Undo,
}

/// Cross-driver outcome returned by [`crate::driver::BddDriver::lifecycle_command_execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleCommandOutcome {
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
        remaining_setups: usize,
    },
    SetupRenamed {
        setup_idx: usize,
        new_name: String,
    },
    UpstreamOpChanged {
        change: OpLifecycleChange,
        rest_op_id: String,
    },
    InvalidSetupRejected(P53FaultRejectionObs),
    Undone {
        label: Option<String>,
    },
}

/// Pure-data Phase 53 lifecycle parity state stored on [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct LifecycleCommandsState {
    pub duplicated_setup_idx: Option<usize>,
    pub expected_setup_title: Option<String>,
    pub rest_op_id: Option<String>,
    pub facing_op_id: Option<String>,
    pub fault_rejection: Option<P53FaultRejectionObs>,
    pub last_undo_label: Option<String>,
}
