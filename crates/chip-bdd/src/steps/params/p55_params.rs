//! Closed-set [`StepParam`] domain enums for Phase 55 Core CAM Editing Command Parity
//! (`setup_configuration_command_parity.feature`, `keepout_region_command_parity.feature`,
//! `operation_config_and_advisor_command_parity.feature`).

use crate::{registry::StepRegistry, template::StepParam};

/// Registers all Phase 55 Core CAM command parity parameter types.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P55SetupConfigChange>();
    reg.register_param::<P55SetupConfigFault>();
    reg.register_param::<P55KeepOutChange>();
    reg.register_param::<P55KeepOutFault>();
    reg.register_param::<P55OpConfigFault>();
}

/// Upstream setup configuration edit verified for transitive carryover invalidation across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P55SetupConfigChange {
    StockAllowance,
    WorkOrigin,
    RotaryConfiguration,
    TargetBodies,
}

impl StepParam for P55SetupConfigChange {
    const TYPE_NAME: &'static str = "P55SetupConfigChange";
    const VARIANTS: &'static [&'static str] = &[
        "stock-allowance",
        "work-origin",
        "rotary-configuration",
        "target-bodies",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-allowance" => Some(Self::StockAllowance),
            "work-origin" => Some(Self::WorkOrigin),
            "rotary-configuration" => Some(Self::RotaryConfiguration),
            "target-bodies" => Some(Self::TargetBodies),
            _ => None,
        }
    }
}

/// Single-fault invalid setup configuration request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P55SetupConfigFault {
    SelfCarryoverLink,
    CyclicCarryoverLink,
    MissingFixturePinOrigin,
    BlankPostProfile,
    NonFiniteStockTransform,
}

impl StepParam for P55SetupConfigFault {
    const TYPE_NAME: &'static str = "P55SetupConfigFault";
    const VARIANTS: &'static [&'static str] = &[
        "self-carryover-link",
        "cyclic-carryover-link",
        "missing-fixture-pin-origin",
        "blank-post-profile",
        "non-finite-stock-transform",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "self-carryover-link" => Some(Self::SelfCarryoverLink),
            "cyclic-carryover-link" => Some(Self::CyclicCarryoverLink),
            "missing-fixture-pin-origin" => Some(Self::MissingFixturePinOrigin),
            "blank-post-profile" => Some(Self::BlankPostProfile),
            "non-finite-stock-transform" => Some(Self::NonFiniteStockTransform),
            _ => None,
        }
    }
}

/// Shared keep-out mutation verified for scoped Rest Machining invalidation across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P55KeepOutChange {
    ClearanceUpdate,
    SuppressionToggle,
    UnlinkFromOperation,
    RemoveSharedRegion,
}

impl StepParam for P55KeepOutChange {
    const TYPE_NAME: &'static str = "P55KeepOutChange";
    const VARIANTS: &'static [&'static str] = &[
        "clearance-update",
        "suppression-toggle",
        "unlink-from-operation",
        "remove-shared-region",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "clearance-update" => Some(Self::ClearanceUpdate),
            "suppression-toggle" => Some(Self::SuppressionToggle),
            "unlink-from-operation" => Some(Self::UnlinkFromOperation),
            "remove-shared-region" => Some(Self::RemoveSharedRegion),
            _ => None,
        }
    }
}

/// Single-fault invalid shared keep-out request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P55KeepOutFault {
    DuplicateKeepOutId,
    UnknownKeepOutId,
    NegativeKeepOutClearance,
}

impl StepParam for P55KeepOutFault {
    const TYPE_NAME: &'static str = "P55KeepOutFault";
    const VARIANTS: &'static [&'static str] = &[
        "duplicate-keepout-id",
        "unknown-keepout-id",
        "negative-keepout-clearance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "duplicate-keepout-id" => Some(Self::DuplicateKeepOutId),
            "unknown-keepout-id" => Some(Self::UnknownKeepOutId),
            "negative-keepout-clearance" => Some(Self::NegativeKeepOutClearance),
            _ => None,
        }
    }
}

/// Single-fault invalid operation configuration request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P55OpConfigFault {
    IncompatibleCutterKind,
    DuplicateOperationId,
    OutOfRangeOperationIndex,
    NonFiniteFeedrateOverride,
    BlankOperationName,
}

impl StepParam for P55OpConfigFault {
    const TYPE_NAME: &'static str = "P55OpConfigFault";
    const VARIANTS: &'static [&'static str] = &[
        "incompatible-cutter-kind",
        "duplicate-operation-id",
        "out-of-range-operation-index",
        "non-finite-feedrate-override",
        "blank-operation-name",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "incompatible-cutter-kind" => Some(Self::IncompatibleCutterKind),
            "duplicate-operation-id" => Some(Self::DuplicateOperationId),
            "out-of-range-operation-index" => Some(Self::OutOfRangeOperationIndex),
            "non-finite-feedrate-override" => Some(Self::NonFiniteFeedrateOverride),
            "blank-operation-name" => Some(Self::BlankOperationName),
            _ => None,
        }
    }
}
