//! Closed-set [`StepParam`] domain enums for Phase 45 Milestone `p45-m6`
//! (3D viewport snapshot capture & visual guide rendering).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ViewportCaptureScene>();
}

// ── ViewportCaptureScene ─────────────────────────────────────────────────────────────────────────

/// Closed-set 3D viewport visual scene captured offscreen via `wgpu` (`p45-m6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewportCaptureScene {
    PartStockAndFixtures,
    ToolpathsCutterAndSimulatedStock,
    BoundariesKeepoutsReachAndMeasure,
    TransformWcsRotaryAndSketchGuides,
}

impl StepParam for ViewportCaptureScene {
    const TYPE_NAME: &'static str = "ViewportCaptureScene";
    const VARIANTS: &'static [&'static str] = &[
        "part-stock-and-fixtures",
        "toolpaths-cutter-and-simulated-stock",
        "boundaries-keepouts-reach-and-measure",
        "transform-wcs-rotary-and-sketch-guides",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "part-stock-and-fixtures" => Some(Self::PartStockAndFixtures),
            "toolpaths-cutter-and-simulated-stock" => Some(Self::ToolpathsCutterAndSimulatedStock),
            "boundaries-keepouts-reach-and-measure" => {
                Some(Self::BoundariesKeepoutsReachAndMeasure)
            }
            "transform-wcs-rotary-and-sketch-guides" => {
                Some(Self::TransformWcsRotaryAndSketchGuides)
            }
            _ => None,
        }
    }
}
