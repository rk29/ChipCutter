//! Closed-set [`StepParam`] domain enums for Project Properties, Tool Library, Presets,
//! Machine Swap, and 2D Sketch Command Parity
//! (`project_properties_and_machine_swap_command_parity.feature`,
//! `project_tool_library_command_parity.feature`,
//! `sketch_authoring_and_transform_command_parity.feature`).

use crate::{registry::StepRegistry, template::StepParam};

/// Registers all Project/Tool and 2D Sketch command parity parameter types.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P57ProjectPropertyFault>();
    reg.register_param::<P57ToolLibraryFault>();
    reg.register_param::<P57SketchAuthoringFault>();
}

/// Single-fault invalid project property or machine swap request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P57ProjectPropertyFault {
    BlankProjectName,
    UnknownMachineProfile,
    UnknownDisplayUnit,
    InvalidSwapTargetMachine,
    UnknownSwapReplacementCutter,
}

impl StepParam for P57ProjectPropertyFault {
    const TYPE_NAME: &'static str = "P57ProjectPropertyFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-project-name",
        "unknown-machine-profile",
        "unknown-display-unit",
        "invalid-swap-target-machine",
        "unknown-swap-replacement-cutter",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-project-name" => Some(Self::BlankProjectName),
            "unknown-machine-profile" => Some(Self::UnknownMachineProfile),
            "unknown-display-unit" => Some(Self::UnknownDisplayUnit),
            "invalid-swap-target-machine" => Some(Self::InvalidSwapTargetMachine),
            "unknown-swap-replacement-cutter" => Some(Self::UnknownSwapReplacementCutter),
            _ => None,
        }
    }
}

/// Single-fault invalid embedded project tool library request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P57ToolLibraryFault {
    DuplicateCutterId,
    InvalidCutterGeometry,
    ReferencedPrimaryCutterWithoutForce,
    ReferencedVCarveClearingCutterWithoutForce,
    UnknownCutterId,
}

impl StepParam for P57ToolLibraryFault {
    const TYPE_NAME: &'static str = "P57ToolLibraryFault";
    const VARIANTS: &'static [&'static str] = &[
        "duplicate-cutter-id",
        "invalid-cutter-geometry",
        "referenced-primary-cutter-without-force",
        "referenced-vcarve-clearing-cutter-without-force",
        "unknown-cutter-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "duplicate-cutter-id" => Some(Self::DuplicateCutterId),
            "invalid-cutter-geometry" => Some(Self::InvalidCutterGeometry),
            "referenced-primary-cutter-without-force" => {
                Some(Self::ReferencedPrimaryCutterWithoutForce)
            }
            "referenced-vcarve-clearing-cutter-without-force" => {
                Some(Self::ReferencedVCarveClearingCutterWithoutForce)
            }
            "unknown-cutter-id" => Some(Self::UnknownCutterId),
            _ => None,
        }
    }
}

/// Single-fault invalid 2D sketch authoring or transform request verified across surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P57SketchAuthoringFault {
    BlankSketchName,
    DuplicateEntityId,
    NonFiniteMoveOffset,
    ZeroLayerScaleFactor,
    OutOfRangeSketchIndex,
}

impl StepParam for P57SketchAuthoringFault {
    const TYPE_NAME: &'static str = "P57SketchAuthoringFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-sketch-name",
        "duplicate-entity-id",
        "non-finite-move-offset",
        "zero-layer-scale-factor",
        "out-of-range-sketch-index",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-sketch-name" => Some(Self::BlankSketchName),
            "duplicate-entity-id" => Some(Self::DuplicateEntityId),
            "non-finite-move-offset" => Some(Self::NonFiniteMoveOffset),
            "zero-layer-scale-factor" => Some(Self::ZeroLayerScaleFactor),
            "out-of-range-sketch-index" => Some(Self::OutOfRangeSketchIndex),
            _ => None,
        }
    }
}
