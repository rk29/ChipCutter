//! Closed-set [`StepParam`] domain enums for Phase 52 (`p52-m5`) V-Carve arc integrity,
//! single vertical-face open pocketing, and STL/mesh 2.5D feature extraction scenarios.
//!
//! Every enum has `2..=4` cohesive lowercase ASCII `kebab-case` variants and zero unused variants
//! (per `behavior/RULES.md`).

use chip_cam::OperationKind;

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<P52PostDialect>();
    reg.register_param::<P52PostUnits>();
    reg.register_param::<P52ArcFaultKind>();
    reg.register_param::<P52ArcDiagnosticKind>();
    reg.register_param::<P52VerticalWallOpKind>();
    reg.register_param::<P52VerticalWallStrategy>();
    reg.register_param::<P52MeshCamStrategy>();
    reg.register_param::<P52MeshCamCutter>();
}

/// Built-in CNC post-processor dialect exercised by V-Carve arc integrity & `G91.1` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52PostDialect {
    Carvera,
    Grbl,
    LinuxCnc,
}

impl P52PostDialect {
    /// Built-in post profile identifier in `chip-post`.
    #[must_use]
    pub const fn profile_id(self) -> &'static str {
        match self {
            Self::Carvera => "carvera",
            Self::Grbl => "grbl",
            Self::LinuxCnc => "linuxcnc",
        }
    }
}

impl StepParam for P52PostDialect {
    const TYPE_NAME: &'static str = "P52PostDialect";
    const VARIANTS: &'static [&'static str] = &["carvera", "grbl", "linuxcnc"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "carvera" => Some(Self::Carvera),
            "grbl" => Some(Self::Grbl),
            "linuxcnc" => Some(Self::LinuxCnc),
            _ => None,
        }
    }
}

/// Output unit mode (`G21` metric vs. `G20` inch) for V-Carve arc posting scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52PostUnits {
    Metric,
    Inch,
}

impl StepParam for P52PostUnits {
    const TYPE_NAME: &'static str = "P52PostUnits";
    const VARIANTS: &'static [&'static str] = &["metric", "inch"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "metric" => Some(Self::Metric),
            "inch" => Some(Self::Inch),
            _ => None,
        }
    }
}

/// Single-fault unsafe arc geometry injected into an external G-code program for backplot auditing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52ArcFaultKind {
    EndpointRadiusMismatch,
    ExcessiveRadiusSweep,
    CollapsedEndpointArc,
}

impl StepParam for P52ArcFaultKind {
    const TYPE_NAME: &'static str = "P52ArcFaultKind";
    const VARIANTS: &'static [&'static str] = &[
        "endpoint-radius-mismatch",
        "excessive-radius-sweep",
        "collapsed-endpoint-arc",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "endpoint-radius-mismatch" => Some(Self::EndpointRadiusMismatch),
            "excessive-radius-sweep" => Some(Self::ExcessiveRadiusSweep),
            "collapsed-endpoint-arc" => Some(Self::CollapsedEndpointArc),
            _ => None,
        }
    }
}

/// Expected structured arc-geometry warning emitted by `chip-gcode` standalone backplot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52ArcDiagnosticKind {
    ArcRadiusMismatch,
    ArcWraparoundRisk,
    ImplicitFullCircleArc,
}

impl P52ArcDiagnosticKind {
    /// Exact structured diagnostic token emitted by `chip-gcode::arcs`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::ArcRadiusMismatch => "arc-radius-mismatch",
            Self::ArcWraparoundRisk => "arc-wraparound-risk",
            Self::ImplicitFullCircleArc => "implicit-full-circle-arc",
        }
    }
}

impl StepParam for P52ArcDiagnosticKind {
    const TYPE_NAME: &'static str = "P52ArcDiagnosticKind";
    const VARIANTS: &'static [&'static str] = &[
        "arc-radius-mismatch",
        "arc-wraparound-risk",
        "implicit-full-circle-arc",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "arc-radius-mismatch" => Some(Self::ArcRadiusMismatch),
            "arc-wraparound-risk" => Some(Self::ArcWraparoundRisk),
            "implicit-full-circle-arc" => Some(Self::ImplicitFullCircleArc),
            _ => None,
        }
    }
}

/// Pocket/Adaptive operation kind for single vertical-face open pocketing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52VerticalWallOpKind {
    Pocket2D,
    Adaptive2D,
}

impl StepParam for P52VerticalWallOpKind {
    const TYPE_NAME: &'static str = "P52VerticalWallOpKind";
    const VARIANTS: &'static [&'static str] = &["2d-pocket", "2d-adaptive"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "2d-pocket" => Some(Self::Pocket2D),
            "2d-adaptive" => Some(Self::Adaptive2D),
            _ => None,
        }
    }
}

/// Clearing strategy mode applied to single vertical-face open pocketing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52VerticalWallStrategy {
    Contour,
    ZigZag,
    Adaptive,
}

impl StepParam for P52VerticalWallStrategy {
    const TYPE_NAME: &'static str = "P52VerticalWallStrategy";
    const VARIANTS: &'static [&'static str] = &[
        "vertical-wall-contour",
        "vertical-wall-zig-zag",
        "vertical-wall-adaptive",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "vertical-wall-contour" => Some(Self::Contour),
            "vertical-wall-zig-zag" => Some(Self::ZigZag),
            "vertical-wall-adaptive" => Some(Self::Adaptive),
            _ => None,
        }
    }
}

/// 2.5D CAM strategy executed directly on detected STL triangle-mesh features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52MeshCamStrategy {
    Facing,
    Pocket2D,
    Contour2D,
    DrillBore,
}

impl P52MeshCamStrategy {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Facing => OperationKind::Facing,
            Self::Pocket2D => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
            Self::DrillBore => OperationKind::DrillBore,
        }
    }
}

impl StepParam for P52MeshCamStrategy {
    const TYPE_NAME: &'static str = "P52MeshCamStrategy";
    const VARIANTS: &'static [&'static str] = &["facing", "2d-pocket", "2d-contour", "drill-bore"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "facing" => Some(Self::Facing),
            "2d-pocket" => Some(Self::Pocket2D),
            "2d-contour" => Some(Self::Contour2D),
            "drill-bore" => Some(Self::DrillBore),
            _ => None,
        }
    }
}

/// Cutter class paired with a 2.5D CAM operation on an imported prismatic STL mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P52MeshCamCutter {
    FaceMill,
    FlatEndmill,
    TwistDrill,
}

impl StepParam for P52MeshCamCutter {
    const TYPE_NAME: &'static str = "P52MeshCamCutter";
    const VARIANTS: &'static [&'static str] = &["face-mill", "flat-endmill", "twist-drill"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "face-mill" => Some(Self::FaceMill),
            "flat-endmill" => Some(Self::FlatEndmill),
            "twist-drill" => Some(Self::TwistDrill),
            _ => None,
        }
    }
}
