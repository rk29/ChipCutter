//! Closed-set [`StepParam`] domain enums for Phase 54 Quantitative Simulation Metrology &
//! Interactive Simulated Stock Caliper scenarios (`p54-m5`).

use crate::{registry::StepRegistry, template::StepParam};

/// Registers all Phase 54 Wave 3 parameter types.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P54SimMetrologyFault>();
    reg.register_param::<P54StockCaliperFault>();
}

/// Single-fault invalid simulation metrology query class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54SimMetrologyFault {
    UnsimulatedSetup,
    OutOfRangeSetupIndex,
}

impl P54SimMetrologyFault {
    /// Expected canonical [`chip_project::QueryError::error_code`] slug.
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UnsimulatedSetup => "unsimulated-setup",
            Self::OutOfRangeSetupIndex => "out-of-range-setup-index",
        }
    }
}

impl StepParam for P54SimMetrologyFault {
    const TYPE_NAME: &'static str = "P54SimMetrologyFault";
    const VARIANTS: &'static [&'static str] = &["unsimulated-setup", "out-of-range-setup-index"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unsimulated-setup" => Some(Self::UnsimulatedSetup),
            "out-of-range-setup-index" => Some(Self::OutOfRangeSetupIndex),
            _ => None,
        }
    }
}

/// Single-fault invalid simulated-stock caliper query class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P54StockCaliperFault {
    UnsimulatedSetup,
    ZeroLengthRay,
    OutOfRangeSetupIndex,
}

impl P54StockCaliperFault {
    /// Expected canonical [`chip_project::QueryError::error_code`] slug.
    #[must_use]
    pub const fn expected_error_code(self) -> &'static str {
        match self {
            Self::UnsimulatedSetup => "unsimulated-setup",
            Self::ZeroLengthRay => "zero-length-ray",
            Self::OutOfRangeSetupIndex => "out-of-range-setup-index",
        }
    }
}

impl StepParam for P54StockCaliperFault {
    const TYPE_NAME: &'static str = "P54StockCaliperFault";
    const VARIANTS: &'static [&'static str] = &[
        "unsimulated-setup",
        "zero-length-ray",
        "out-of-range-setup-index",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unsimulated-setup" => Some(Self::UnsimulatedSetup),
            "zero-length-ray" => Some(Self::ZeroLengthRay),
            "out-of-range-setup-index" => Some(Self::OutOfRangeSetupIndex),
            _ => None,
        }
    }
}
