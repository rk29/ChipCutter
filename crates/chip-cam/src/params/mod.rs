mod common;
mod deburr3d;
mod milling_2d;
mod rotary;
mod surface_3d;
mod thread_mill;
mod undercut;

pub use common::*;
pub use deburr3d::*;
pub use milling_2d::*;
pub use rotary::*;
pub use surface_3d::*;
pub use thread_mill::*;
pub use undercut::*;

use chip_math::{EvalContext, ParamLength};
use serde::{Deserialize, Serialize};

use crate::operation::OperationKind;

/// Strategy-specific parameter block inside [`crate::operation::Operation`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "strategy_kind", rename_all = "snake_case")]
pub enum StrategyParams {
    Facing(FacingParams),
    #[serde(rename = "contour_2d")]
    Contour2D(Contour2DParams),
    #[serde(rename = "pocket_2d")]
    Pocket2D(Pocket2DParams),
    DrillBore(DrillBoreParams),
    ChamferTrace(ChamferTraceParams),
    #[serde(rename = "vcarve")]
    VCarve(VCarveParams),
    #[serde(rename = "waterline_3d")]
    Waterline3D(Waterline3DParams),
    #[serde(rename = "adaptive_3d")]
    Adaptive3D(Adaptive3DParams),
    #[serde(rename = "parallel_3d")]
    Parallel3D(Parallel3DParams),
    #[serde(rename = "scallop_3d")]
    Scallop3D(Scallop3DParams),
    #[serde(rename = "pencil_3d")]
    Pencil3D(Pencil3DParams),
    #[serde(rename = "rotary_2linear")]
    Rotary2Linear(Rotary2LinearParams),
    #[serde(rename = "rotary_4axis_sim")]
    Rotary4AxisSim(Rotary4AxisSimParams),
    #[serde(rename = "thread_mill")]
    ThreadMill(ThreadMillParams),
    #[serde(rename = "deburr_3d")]
    Deburr3D(Deburr3DParams),
    #[serde(rename = "slot_undercut")]
    SlotUndercut(SlotUndercutParams),
    #[serde(rename = "dovetail")]
    Dovetail(DovetailParams),
    #[serde(rename = "undercut_3d")]
    Undercut3D(Undercut3DParams),
}

impl StrategyParams {
    /// Returns the [`OperationKind`] matching this strategy parameter variant.
    pub const fn kind(&self) -> OperationKind {
        match self {
            Self::Facing(_) => OperationKind::Facing,
            Self::Contour2D(_) => OperationKind::Contour2D,
            Self::Pocket2D(_) => OperationKind::Pocket2D,
            Self::DrillBore(_) => OperationKind::DrillBore,
            Self::ChamferTrace(_) => OperationKind::ChamferTrace,
            Self::VCarve(_) => OperationKind::VCarve,
            Self::Waterline3D(_) => OperationKind::Waterline3D,
            Self::Adaptive3D(_) => OperationKind::Adaptive3D,
            Self::Parallel3D(_) => OperationKind::Parallel3D,
            Self::Scallop3D(_) => OperationKind::Scallop3D,
            Self::Pencil3D(_) => OperationKind::Pencil3D,
            Self::Rotary2Linear(_) => OperationKind::Rotary2Linear,
            Self::Rotary4AxisSim(_) => OperationKind::Rotary4AxisSim,
            Self::ThreadMill(_) => OperationKind::ThreadMill,
            Self::Deburr3D(_) => OperationKind::Deburr3D,
            Self::SlotUndercut(_) => OperationKind::SlotUndercut,
            Self::Dovetail(_) => OperationKind::Dovetail,
            Self::Undercut3D(_) => OperationKind::Undercut3D,
        }
    }

    /// Reads the primary radial stepover / optimal-load parameter for strategies that support it.
    pub fn stepover(&self) -> Option<&ParamLength> {
        match self {
            Self::Facing(p) => Some(&p.stepover),
            Self::Contour2D(p) => Some(&p.roughing_stepover),
            Self::Pocket2D(p) => match &p.strategy {
                PocketStrategyKind::Adaptive(a) => Some(&a.optimal_load),
                _ => Some(&p.stepover),
            },
            Self::Adaptive3D(p) => Some(&p.adaptive.optimal_load),
            Self::Parallel3D(p) => Some(&p.stepover),
            Self::Scallop3D(p) => Some(&p.max_stepover),
            Self::Pencil3D(p) => Some(&p.offset_stepover),
            Self::Rotary2Linear(p) => Some(&p.stepover),
            Self::Rotary4AxisSim(p) => Some(&p.stepover),
            Self::SlotUndercut(p) => Some(&p.radial_stepover),
            Self::Dovetail(p) => Some(&p.radial_stepover),
            Self::DrillBore(_)
            | Self::ChamferTrace(_)
            | Self::VCarve(_)
            | Self::Waterline3D(_)
            | Self::ThreadMill(_)
            | Self::Deburr3D(_)
            | Self::Undercut3D(_) => None,
        }
    }

    /// Updates the canonical radial stepover / optimal-load parameter for all 11 strategies that
    /// support radial stepover (routing `Pocket2D::Adaptive` to `optimal_load` and raster/offset
    /// pockets to `stepover`). Returns a clear error when called on a non-stepover strategy.
    pub fn set_stepover(&mut self, stepover: ParamLength) -> Result<(), String> {
        match self {
            Self::Facing(p) => p.stepover = stepover,
            Self::Contour2D(p) => p.roughing_stepover = stepover,
            Self::Pocket2D(p) => match &mut p.strategy {
                PocketStrategyKind::Adaptive(a) => a.optimal_load = stepover,
                _ => p.stepover = stepover,
            },
            Self::Adaptive3D(p) => p.adaptive.optimal_load = stepover,
            Self::Parallel3D(p) => p.stepover = stepover,
            Self::Scallop3D(p) => p.max_stepover = stepover,
            Self::Pencil3D(p) => p.offset_stepover = stepover,
            Self::Rotary2Linear(p) => p.stepover = stepover,
            Self::Rotary4AxisSim(p) => p.stepover = stepover,
            Self::SlotUndercut(p) => p.radial_stepover = stepover,
            Self::Dovetail(p) => p.radial_stepover = stepover,
            other => {
                return Err(format!(
                    "strategy '{}' does not support a radial stepover parameter",
                    other.kind().label()
                ));
            }
        }
        Ok(())
    }

    pub fn default_for_kind(kind: OperationKind) -> Self {
        match kind {
            OperationKind::Facing => Self::Facing(FacingParams::default()),
            OperationKind::Contour2D => Self::Contour2D(Contour2DParams::default()),
            OperationKind::Pocket2D => Self::Pocket2D(Pocket2DParams::default()),
            OperationKind::DrillBore => Self::DrillBore(DrillBoreParams::default()),
            OperationKind::ChamferTrace => Self::ChamferTrace(ChamferTraceParams::default()),
            OperationKind::VCarve => Self::VCarve(VCarveParams::default()),
            OperationKind::Waterline3D => Self::Waterline3D(Waterline3DParams::default()),
            OperationKind::Adaptive3D => Self::Adaptive3D(Adaptive3DParams::default()),
            OperationKind::Parallel3D => Self::Parallel3D(Parallel3DParams::default()),
            OperationKind::Scallop3D => Self::Scallop3D(Scallop3DParams::default()),
            OperationKind::Pencil3D => Self::Pencil3D(Pencil3DParams::default()),
            OperationKind::Deburr3D => Self::Deburr3D(Deburr3DParams::default()),
            OperationKind::Rotary2Linear => Self::Rotary2Linear(Rotary2LinearParams::default()),
            OperationKind::Rotary4AxisSim => Self::Rotary4AxisSim(Rotary4AxisSimParams::default()),
            OperationKind::ThreadMill => Self::ThreadMill(ThreadMillParams::default()),
            OperationKind::SlotUndercut => Self::SlotUndercut(SlotUndercutParams::default()),
            OperationKind::Dovetail => Self::Dovetail(DovetailParams::default()),
            OperationKind::Undercut3D => Self::Undercut3D(Undercut3DParams::default()),
        }
    }

    pub fn ensure_matches_kind(&mut self, kind: OperationKind) {
        let matches = matches!(
            (kind, &self),
            (OperationKind::Facing, Self::Facing(_))
                | (OperationKind::Contour2D, Self::Contour2D(_))
                | (OperationKind::Pocket2D, Self::Pocket2D(_))
                | (OperationKind::DrillBore, Self::DrillBore(_))
                | (OperationKind::ChamferTrace, Self::ChamferTrace(_))
                | (OperationKind::VCarve, Self::VCarve(_))
                | (OperationKind::Waterline3D, Self::Waterline3D(_))
                | (OperationKind::Adaptive3D, Self::Adaptive3D(_))
                | (OperationKind::Parallel3D, Self::Parallel3D(_))
                | (OperationKind::Scallop3D, Self::Scallop3D(_))
                | (OperationKind::Pencil3D, Self::Pencil3D(_))
                | (OperationKind::Deburr3D, Self::Deburr3D(_))
                | (OperationKind::Rotary2Linear, Self::Rotary2Linear(_))
                | (OperationKind::Rotary4AxisSim, Self::Rotary4AxisSim(_))
                | (OperationKind::ThreadMill, Self::ThreadMill(_))
                | (OperationKind::SlotUndercut, Self::SlotUndercut(_))
                | (OperationKind::Dovetail, Self::Dovetail(_))
                | (OperationKind::Undercut3D, Self::Undercut3D(_))
        );
        if !matches {
            *self = Self::default_for_kind(kind);
        }
    }

    pub fn machining_boundary(&self) -> Option<&MachiningBoundaryConfig> {
        match self {
            Self::Facing(p) => Some(&p.boundary),
            Self::Waterline3D(p) => Some(&p.boundary),
            Self::Adaptive3D(p) => Some(&p.boundary),
            Self::Parallel3D(p) => Some(&p.boundary),
            Self::Scallop3D(p) => Some(&p.boundary),
            Self::Pencil3D(p) => Some(&p.boundary),
            Self::Undercut3D(p) => Some(&p.boundary),
            Self::Deburr3D(p) => Some(&p.boundary),
            _ => None,
        }
    }

    pub fn machining_boundary_mut(&mut self) -> Option<&mut MachiningBoundaryConfig> {
        match self {
            Self::Facing(p) => Some(&mut p.boundary),
            Self::Waterline3D(p) => Some(&mut p.boundary),
            Self::Adaptive3D(p) => Some(&mut p.boundary),
            Self::Parallel3D(p) => Some(&mut p.boundary),
            Self::Scallop3D(p) => Some(&mut p.boundary),
            Self::Pencil3D(p) => Some(&mut p.boundary),
            Self::Undercut3D(p) => Some(&mut p.boundary),
            Self::Deburr3D(p) => Some(&mut p.boundary),
            _ => None,
        }
    }

    pub fn reevaluate(&mut self, ctx: &EvalContext) {
        match self {
            Self::Facing(p) => p.reevaluate(ctx),
            Self::Contour2D(p) => p.reevaluate(ctx),
            Self::Pocket2D(p) => p.reevaluate(ctx),
            Self::DrillBore(p) => p.reevaluate(ctx),
            Self::ChamferTrace(p) => p.reevaluate(ctx),
            Self::VCarve(p) => p.reevaluate(ctx),
            Self::Waterline3D(p) => p.reevaluate(ctx),
            Self::Adaptive3D(p) => p.reevaluate(ctx),
            Self::Parallel3D(p) => p.reevaluate(ctx),
            Self::Scallop3D(p) => p.reevaluate(ctx),
            Self::Pencil3D(p) => p.reevaluate(ctx),
            Self::Deburr3D(p) => p.reevaluate(ctx),
            Self::Rotary2Linear(p) => p.reevaluate(ctx),
            Self::Rotary4AxisSim(p) => p.reevaluate(ctx),
            Self::ThreadMill(p) => p.reevaluate(ctx),
            Self::SlotUndercut(p) => p.reevaluate(ctx),
            Self::Dovetail(p) => p.reevaluate(ctx),
            Self::Undercut3D(p) => p.reevaluate(ctx),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn set_stepover_covers_all_11_stepover_strategies_including_adaptive_and_rejects_non_stepover()
    {
        let req = ParamLength::from_mm(1.23);

        // 1. All 10 standard stepover kinds
        let standard_stepover_kinds = [
            OperationKind::Facing,
            OperationKind::Contour2D,
            OperationKind::Pocket2D,
            OperationKind::Adaptive3D,
            OperationKind::Parallel3D,
            OperationKind::Scallop3D,
            OperationKind::Pencil3D,
            OperationKind::Rotary2Linear,
            OperationKind::Rotary4AxisSim,
            OperationKind::SlotUndercut,
            OperationKind::Dovetail,
        ];
        for kind in standard_stepover_kinds {
            let mut s = StrategyParams::default_for_kind(kind);
            s.set_stepover(req.clone())
                .unwrap_or_else(|e| panic!("set_stepover failed for {kind:?}: {e}"));
            let got = s.stepover().expect("stepover should be readable");
            assert!(
                (got.value_mm - 1.23).abs() < 1e-12,
                "stepover mismatch on {kind:?}: got {}",
                got.value_mm
            );
        }

        // 2. Pocket2D::Adaptive routes specifically to `optimal_load` (NOT `p.stepover`)
        let mut adaptive_2d = StrategyParams::Pocket2D(Pocket2DParams {
            strategy: PocketStrategyKind::Adaptive(AdaptiveClearingParams::default()),
            ..Pocket2DParams::default()
        });
        let orig_pocket_stepover = match &adaptive_2d {
            StrategyParams::Pocket2D(p) => p.stepover.value_mm,
            _ => unreachable!(),
        };
        adaptive_2d
            .set_stepover(ParamLength::from_mm(0.85))
            .unwrap();
        assert!((adaptive_2d.stepover().unwrap().value_mm - 0.85).abs() < 1e-12);
        match &adaptive_2d {
            StrategyParams::Pocket2D(p) => {
                assert!(
                    (p.stepover.value_mm - orig_pocket_stepover).abs() < 1e-12,
                    "Pocket2D::Adaptive should write optimal_load, leaving p.stepover untouched"
                );
                match &p.strategy {
                    PocketStrategyKind::Adaptive(a) => {
                        assert!((a.optimal_load.value_mm - 0.85).abs() < 1e-12);
                    }
                    other => panic!("expected Adaptive pocket strategy, got {other:?}"),
                }
            }
            other => panic!("expected Pocket2D, got {other:?}"),
        }

        // 3. Non-stepover strategies (including DrillBore) return explicit errors
        let non_stepover_kinds = [
            OperationKind::DrillBore,
            OperationKind::ChamferTrace,
            OperationKind::VCarve,
            OperationKind::Waterline3D,
            OperationKind::ThreadMill,
            OperationKind::Deburr3D,
            OperationKind::Undercut3D,
        ];
        for kind in non_stepover_kinds {
            let mut s = StrategyParams::default_for_kind(kind);
            assert!(s.stepover().is_none());
            let err = s.set_stepover(req.clone()).unwrap_err();
            assert!(
                err.contains("does not support a radial stepover"),
                "unexpected error for {kind:?}: {err}"
            );
        }
    }
}
