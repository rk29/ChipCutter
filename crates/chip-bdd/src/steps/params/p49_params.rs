//! Closed-set [`StepParam`] domain enums for Phase 49 tapered cutter geometry, Fusion 360 import,
//! and CPU/GPU groove-width stock simulation scenarios.
//!
//! Every enum has `>= 2` cohesive lowercase ASCII `kebab-case` variants and zero unused variants
//! (per `behavior/RULES.md`).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<TaperedBallFault>();
    reg.register_param::<FusionTaperedCutterKind>();
    reg.register_param::<ImportedTaperedKind>();
    reg.register_param::<TaperedGrooveCutter>();
    reg.register_param::<TaperedSimMode>();
}

/// Single-fault validation defect for authoring an invalid tapered ball-nose cutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaperedBallFault {
    ZeroTipDiameter,
    TaperAngleOutOfRange,
    TipWiderThanShank,
}

impl StepParam for TaperedBallFault {
    const TYPE_NAME: &'static str = "TaperedBallFault";
    const VARIANTS: &'static [&'static str] = &[
        "zero-tip-diameter",
        "taper-angle-out-of-range",
        "tip-wider-than-shank",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-tip-diameter" => Some(Self::ZeroTipDiameter),
            "taper-angle-out-of-range" => Some(Self::TaperAngleOutOfRange),
            "tip-wider-than-shank" => Some(Self::TipWiderThanShank),
            _ => None,
        }
    }
}

/// Fusion 360 tapered/engraving cutter kind imported in Phase 49 import parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FusionTaperedCutterKind {
    TaperedBallNose,
    EngravingVBit,
}

impl StepParam for FusionTaperedCutterKind {
    const TYPE_NAME: &'static str = "FusionTaperedCutterKind";
    const VARIANTS: &'static [&'static str] = &["tapered-ball-nose", "engraving-v-bit"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tapered-ball-nose" => Some(Self::TaperedBallNose),
            "engraving-v-bit" => Some(Self::EngravingVBit),
            _ => None,
        }
    }
}

/// Expected ChipCutter cutter kind after importing a Fusion 360 tapered or engraving cutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportedTaperedKind {
    TaperedBallNose,
    ChamferMill,
}

impl StepParam for ImportedTaperedKind {
    const TYPE_NAME: &'static str = "ImportedTaperedKind";
    const VARIANTS: &'static [&'static str] = &["tapered-ball-nose", "chamfer-mill"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tapered-ball-nose" => Some(Self::TaperedBallNose),
            "chamfer-mill" => Some(Self::ChamferMill),
            _ => None,
        }
    }
}

/// Tapered cutter profile used in CPU/GPU single-slot groove-width stock simulation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaperedGrooveCutter {
    NarrowVBit,
    TaperedBallNose,
}

impl StepParam for TaperedGrooveCutter {
    const TYPE_NAME: &'static str = "TaperedGrooveCutter";
    const VARIANTS: &'static [&'static str] = &["narrow-v-bit", "tapered-ball-nose"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "narrow-v-bit" => Some(Self::NarrowVBit),
            "tapered-ball-nose" => Some(Self::TaperedBallNose),
            _ => None,
        }
    }
}

/// Stock simulation mode verified for CPU/GPU remaining-stock volume parity in tapered-cutter tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaperedSimMode {
    TopDown25d,
    Volumetric3d,
}

impl StepParam for TaperedSimMode {
    const TYPE_NAME: &'static str = "TaperedSimMode";
    const VARIANTS: &'static [&'static str] = &["top-down-25d", "volumetric-3d"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "top-down-25d" => Some(Self::TopDown25d),
            "volumetric-3d" => Some(Self::Volumetric3d),
            _ => None,
        }
    }
}
