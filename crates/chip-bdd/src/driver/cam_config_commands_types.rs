//! Driver-neutral request, outcome, snapshot, and world-state DTOs for Phase 55 Core CAM Editing
//! Command Parity scenarios (`D1` Setup Config, `D3` Keep-Out Regions, `D2` Operation Config &
//! Advisor Fixes).

use chip_cam::{
    GeometrySelectionItem, Operation, RotaryConfig, Setup, SharedAvoidRegion, StockConfig,
    StockTransform, WcsConfig,
};
use chip_project::ProjectDocument;
use chip_tools::{Tool, ToolId};

use crate::steps::params::{
    KeepOutChange, KeepOutFault, OpConfigFault, SetupConfigChange, SetupConfigFault,
};

/// Snapshot of a setup's configuration fields used to prove rejected D1 requests leave the setup
/// completely unchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupConfigSnapshot {
    pub id: String,
    pub stock: StockConfig,
    pub stock_transform: StockTransform,
    pub wcs: WcsConfig,
    pub rotary: RotaryConfig,
    pub post_profile: String,
    pub carryover_from_setup_id: Option<String>,
    pub target_bodies: Vec<chip_cad::BodyId>,
}

impl SetupConfigSnapshot {
    /// Captures a snapshot of `setup`.
    #[must_use]
    pub fn from_setup(setup: &Setup) -> Self {
        Self {
            id: setup.id.clone(),
            stock: setup.stock.clone(),
            stock_transform: setup.stock_transform,
            wcs: setup.wcs.clone(),
            rotary: setup.rotary.clone(),
            post_profile: setup.post_profile.clone(),
            carryover_from_setup_id: setup.carryover_from_setup_id.clone(),
            target_bodies: setup.target_bodies.clone(),
        }
    }
}

/// Snapshot of an operation's editable fields used to prove rejected D2 requests leave the
/// operation unchanged (and that suppressed operations are untouched by advisor fixes).
#[derive(Debug, Clone, PartialEq)]
pub struct OperationConfigSnapshot {
    pub id: String,
    pub name: String,
    pub tool_id: Option<ToolId>,
    pub preset_id: Option<String>,
    pub max_stepdown_mm: f64,
    pub feed_overrides: chip_cam::OperationFeedOverrides,
    pub suppressed: bool,
    pub strategy_json: String,
}

impl OperationConfigSnapshot {
    /// Captures a snapshot of `op`.
    #[must_use]
    pub fn from_operation(op: &Operation) -> Self {
        Self {
            id: op.id.clone(),
            name: op.name.clone(),
            tool_id: op.tool_id.clone(),
            preset_id: op.preset_id.clone(),
            max_stepdown_mm: op.passes.max_stepdown.value_mm,
            feed_overrides: op.feed_overrides.clone(),
            suppressed: op.suppressed,
            strategy_json: serde_json::to_string(&op.strategy).unwrap_or_default(),
        }
    }
}

/// Observation returned after submitting an invalid single-fault D1 setup configuration request.
#[derive(Debug, Clone, PartialEq)]
pub struct P55SetupFaultObs {
    pub fault: SetupConfigFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: SetupConfigSnapshot,
    pub after: SetupConfigSnapshot,
}

/// Observation returned after submitting an invalid single-fault D3 shared keep-out request.
#[derive(Debug, Clone, PartialEq)]
pub struct P55KeepOutFaultObs {
    pub fault: KeepOutFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: Vec<SharedAvoidRegion>,
    pub after: Vec<SharedAvoidRegion>,
}

/// Observation returned after submitting an invalid single-fault D2 operation config request.
#[derive(Debug, Clone, PartialEq)]
pub struct P55OpFaultObs {
    pub fault: OpConfigFault,
    pub rejected: bool,
    pub error_message: String,
    pub before_op: OperationConfigSnapshot,
    pub after_op: OperationConfigSnapshot,
    pub before_op_count: usize,
    pub after_op_count: usize,
}

/// Captures a cloned snapshot of `project.avoid_regions`.
#[must_use]
pub fn snapshot_keepout_list(project: &ProjectDocument) -> Vec<SharedAvoidRegion> {
    project.avoid_regions.clone()
}

/// Cross-driver Phase 55 Core CAM editing command request dispatched through
/// [`crate::driver::BddDriver::cam_config_command_execute`].
#[derive(Debug, Clone)]
pub enum CamConfigCommandRequest {
    // D1 — Setup Configuration
    ConfigureRelativeCylindricalStock {
        setup_idx: usize,
        radial_allowance_mm: f64,
        axial_allowance_mm: f64,
    },
    UpdateRelativeBoxTopAllowance {
        setup_idx: usize,
        top_allowance_mm: f64,
    },
    ConfigureSimultaneous4AxisRotary {
        setup_idx: usize,
        chuck_diameter_mm: f64,
        clearance_offset_mm: f64,
    },
    ChangeUpstreamSetupConfig {
        setup_idx: usize,
        change: SetupConfigChange,
    },
    AssignSetupPostProfile {
        setup_idx: usize,
        post_profile: String,
    },
    SubmitInvalidSetupConfigFault {
        setup_idx: usize,
        fault: SetupConfigFault,
    },

    // D3 — Keep-Out / Shared Avoid Regions
    CreateSharedKeepOut {
        name: String,
        sketch_id: String,
        radial_clearance_mm: f64,
        axial_clearance_mm: f64,
    },
    ApplySharedKeepOutChange {
        setup_idx: usize,
        rough_op_idx: usize,
        region_id: String,
        change: KeepOutChange,
    },
    ApplySharedKeepOutToAllSetupOps {
        setup_idx: usize,
        region_id: String,
    },
    PromoteLocalKeepOutToShared {
        setup_idx: usize,
        op_idx: usize,
        name: String,
    },
    DetachSharedKeepOutToLocal {
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
    },
    RemoveSharedKeepOut {
        region_id: String,
    },
    SubmitInvalidKeepOutFault {
        existing_region_id: String,
        fault: KeepOutFault,
    },

    // D2 — Operation Config, Tool, Selections, Holding Tabs, Advisor, Derived Preset
    UpdateOpMaxStepdown {
        setup_idx: usize,
        op_idx: usize,
        stepdown_mm: f64,
    },
    UpdateOpStepover {
        setup_idx: usize,
        op_idx: usize,
        stepover_mm: f64,
    },
    AssignCompatibleToolFromGlobalLibrary {
        setup_idx: usize,
        op_idx: usize,
        tool: Tool,
    },
    ReplaceOpMachiningSelection {
        setup_idx: usize,
        op_idx: usize,
        sketch_id: String,
    },
    PlaceManualHoldingTab {
        setup_idx: usize,
        op_idx: usize,
        s_norm: f64,
        world_point_mm: [f64; 3],
    },
    ApplySafeMachinabilityFixes,
    SaveDerivedPresetForOp {
        setup_idx: usize,
        op_idx: usize,
        max_spindle_rpm: Option<f64>,
    },
    SubmitInvalidOpConfigFault {
        setup_idx: usize,
        op_idx: usize,
        fault: OpConfigFault,
    },

    // Shared Undo
    Undo,
}

/// Cross-driver outcome returned by [`crate::driver::BddDriver::cam_config_command_execute`].
#[derive(Debug, Clone)]
pub enum CamConfigCommandOutcome {
    SetupUpdated,
    SetupFaultRejected(Box<P55SetupFaultObs>),
    KeepOutCreated {
        region_id: String,
    },
    KeepOutUpdated,
    KeepOutPromoted {
        region_id: String,
    },
    KeepOutDetached,
    KeepOutFaultRejected(P55KeepOutFaultObs),
    OperationUpdated,
    ToolAssigned {
        tool_id: ToolId,
        preset_id: Option<String>,
    },
    SelectionReplaced {
        selections: Vec<GeometrySelectionItem>,
    },
    ManualTabPlaced,
    AdvisorFixesApplied {
        applied_count: usize,
    },
    DerivedPresetSaved {
        preset_id: String,
    },
    OpFaultRejected(Box<P55OpFaultObs>),
    Undone {
        label: Option<String>,
    },
}

/// Pure-data Phase 55 Core CAM command parity state stored on [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct CamConfigCommandsState {
    pub has_pending_undo: bool,
    pub expected_post_profile: Option<String>,
    pub setup_fault: Option<P55SetupFaultObs>,
    pub keepout_sketch_id: Option<String>,
    pub keepout_region_id: Option<String>,
    pub promoted_region_id: Option<String>,
    pub detached_expected_selections: Vec<GeometrySelectionItem>,
    pub unrelated_setup_idx: Option<usize>,
    pub keepout_fault: Option<P55KeepOutFaultObs>,
    pub facing_op_idx: Option<usize>,
    pub rough_op_idx: Option<usize>,
    pub contour_op_idx: Option<usize>,
    pub assigned_tool_id: Option<ToolId>,
    pub alternate_pocket_sketch_id: Option<String>,
    pub active_rough_before_fix: Option<OperationConfigSnapshot>,
    pub suppressed_contour_before_fix: Option<OperationConfigSnapshot>,
    pub advisor_applied_count: Option<usize>,
    pub derived_preset_id: Option<String>,
    pub op_fault: Option<P55OpFaultObs>,
}
