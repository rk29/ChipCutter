//! Closed-set [`StepParam`] domain enums for Phase 56 Workholding, Fixture Plate Hardware,
//! Wizards, Part Placements, Patterns, and Sheet Nesting Command Parity
//! (`workholding_fixture_command_parity.feature`,
//! `fixture_plate_and_wizard_command_parity.feature`,
//! `part_placement_and_nesting_command_parity.feature`).

use crate::{registry::StepRegistry, template::StepParam};

/// Registers all Phase 56 Workholding & Placement command parity parameter types.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P56WorkholdingFixtureFault>();
    reg.register_param::<P56WorkholdingWizardKind>();
    reg.register_param::<P56PlateHardwareFault>();
    reg.register_param::<P56PlacementFault>();
}

/// Single-fault invalid workholding fixture request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P56WorkholdingFixtureFault {
    OutOfRangeFixtureIndex,
    DuplicateFixtureId,
    OutOfRangeReorderSlot,
    BlankFixtureName,
}

impl StepParam for P56WorkholdingFixtureFault {
    const TYPE_NAME: &'static str = "P56WorkholdingFixtureFault";
    const VARIANTS: &'static [&'static str] = &[
        "out-of-range-fixture-index",
        "duplicate-fixture-id",
        "out-of-range-reorder-slot",
        "blank-fixture-name",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "out-of-range-fixture-index" => Some(Self::OutOfRangeFixtureIndex),
            "duplicate-fixture-id" => Some(Self::DuplicateFixtureId),
            "out-of-range-reorder-slot" => Some(Self::OutOfRangeReorderSlot),
            "blank-fixture-name" => Some(Self::BlankFixtureName),
            _ => None,
        }
    }
}

/// Workholding wizard workflow verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P56WorkholdingWizardKind {
    TwoSidedFlipJig,
    SoftJaws,
    FixturePlateWorkflow,
}

impl StepParam for P56WorkholdingWizardKind {
    const TYPE_NAME: &'static str = "P56WorkholdingWizardKind";
    const VARIANTS: &'static [&'static str] =
        &["two-sided-flip-jig", "soft-jaws", "fixture-plate-workflow"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "two-sided-flip-jig" => Some(Self::TwoSidedFlipJig),
            "soft-jaws" => Some(Self::SoftJaws),
            "fixture-plate-workflow" => Some(Self::FixturePlateWorkflow),
            _ => None,
        }
    }
}

/// Single-fault invalid fixture plate hardware request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P56PlateHardwareFault {
    OutOfBoundsPlateSlot,
    WrongPlateHoleKind,
    DuplicateHardwareId,
    UnknownHardwareId,
}

impl StepParam for P56PlateHardwareFault {
    const TYPE_NAME: &'static str = "P56PlateHardwareFault";
    const VARIANTS: &'static [&'static str] = &[
        "out-of-bounds-plate-slot",
        "wrong-plate-hole-kind",
        "duplicate-hardware-id",
        "unknown-hardware-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "out-of-bounds-plate-slot" => Some(Self::OutOfBoundsPlateSlot),
            "wrong-plate-hole-kind" => Some(Self::WrongPlateHoleKind),
            "duplicate-hardware-id" => Some(Self::DuplicateHardwareId),
            "unknown-hardware-id" => Some(Self::UnknownHardwareId),
            _ => None,
        }
    }
}

/// Single-fault invalid part placement, pattern, or sheet nesting request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P56PlacementFault {
    NonFinitePartPose,
    NegativeArrangeSpacing,
    UnknownPatternId,
    OversizedSheetNestPart,
}

impl StepParam for P56PlacementFault {
    const TYPE_NAME: &'static str = "P56PlacementFault";
    const VARIANTS: &'static [&'static str] = &[
        "non-finite-part-pose",
        "negative-arrange-spacing",
        "unknown-pattern-id",
        "oversized-sheet-nest-part",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "non-finite-part-pose" => Some(Self::NonFinitePartPose),
            "negative-arrange-spacing" => Some(Self::NegativeArrangeSpacing),
            "unknown-pattern-id" => Some(Self::UnknownPatternId),
            "oversized-sheet-nest-part" => Some(Self::OversizedSheetNestPart),
            _ => None,
        }
    }
}
