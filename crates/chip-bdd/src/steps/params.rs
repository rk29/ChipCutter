//! Closed-set [`StepParam`] domain enums for zero-edit parameterized BDD step templates
//! (`Rule 1` & `Rule 4`).
//!
//! Every enum implements [`StepParam`] explicitly with a finite, verified `VARIANTS` table so both
//! `StepRegistry::validate_templates()` and static tooling (`scripts/update_progression.py`) can
//! extract and validate every token deterministically.

use crate::{registry::StepRegistry, template::StepParam};

/// Registers every closed-set [`StepParam`] domain enum on `reg`.
pub fn register_all(reg: &mut StepRegistry) {
    reg.register_param::<CriticalSimDiagnostic>();
    reg.register_param::<ValidationSeverity>();
    reg.register_param::<SimMode>();
    reg.register_param::<EnableDisable>();
    reg.register_param::<ViewportPickRole>();
    reg.register_param::<ProfileKind>();
    reg.register_param::<HoldingTabShape>();
    reg.register_param::<DowelPinZDatum>();
    reg.register_param::<BrowserDupTarget>();
    reg.register_param::<InchImportAsset>();
    reg.register_param::<MachinePowerTier>();
    reg.register_param::<InvalidCarryoverRef>();
    reg.register_param::<SuppressionOutput>();
    reg.register_param::<PostRejectReason>();
    reg.register_param::<AutomationServerMode>();
    reg.register_param::<BrowserOpKind>();
    reg.register_param::<UndoRestoreScope>();
    reg.register_param::<WorkholdingStockCase>();
    reg.register_param::<SketchAnchorFace>();
    reg.register_param::<ToolChangePostTarget>();
    reg.register_param::<FormulaInputKind>();
    reg.register_param::<ThroughHoleFillBehavior>();
}

// ── 1. CriticalSimDiagnostic ─────────────────────────────────────────────────────────────────────

/// Critical stock simulation diagnostic kind asserted in simulation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriticalSimDiagnostic {
    FixtureCollision,
    RapidCrash,
    TargetPartGouge,
    ToolHolderCollision,
}

impl StepParam for CriticalSimDiagnostic {
    const TYPE_NAME: &'static str = "CriticalSimDiagnostic";
    const VARIANTS: &'static [&'static str] = &[
        "fixture collision",
        "rapid crash",
        "target-part gouge",
        "tool holder collision",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fixture collision" => Some(Self::FixtureCollision),
            "rapid crash" => Some(Self::RapidCrash),
            "target-part gouge" => Some(Self::TargetPartGouge),
            "tool holder collision" => Some(Self::ToolHolderCollision),
            _ => None,
        }
    }
}

// ── 2. ValidationSeverity ────────────────────────────────────────────────────────────────────────

/// Project validation diagnostic severity asserted in validation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverity {
    Error,
    Warning,
}

impl StepParam for ValidationSeverity {
    const TYPE_NAME: &'static str = "ValidationSeverity";
    const VARIANTS: &'static [&'static str] = &["error", "warning"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error" => Some(Self::Error),
            "warning" => Some(Self::Warning),
            _ => None,
        }
    }
}

// ── 3. SimMode ───────────────────────────────────────────────────────────────────────────────────

/// Specialized stock simulation execution mode (`volumetric 3D` vs `4th-axis rotary`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimMode {
    Volumetric3d,
    Rotary4thAxis,
}

impl StepParam for SimMode {
    const TYPE_NAME: &'static str = "SimMode";
    const VARIANTS: &'static [&'static str] = &["volumetric 3D", "4th-axis rotary"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "volumetric 3D" => Some(Self::Volumetric3d),
            "4th-axis rotary" => Some(Self::Rotary4thAxis),
            _ => None,
        }
    }
}

// ── 4. EnableDisable ─────────────────────────────────────────────────────────────────────────────

/// Binary feature toggle verb (`disable` vs `enable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnableDisable {
    Disable,
    Enable,
}

impl StepParam for EnableDisable {
    const TYPE_NAME: &'static str = "EnableDisable";
    const VARIANTS: &'static [&'static str] = &["disable", "enable"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "disable" => Some(Self::Disable),
            "enable" => Some(Self::Enable),
            _ => None,
        }
    }
}

// ── 5 & 6. ViewportPickRole ──────────────────────────────────────────────────────────────────────

/// Target role for 3D viewport CAD geometry picking (`cutting` vs `keep-out`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportPickRole {
    Cutting,
    KeepOut,
}

impl StepParam for ViewportPickRole {
    const TYPE_NAME: &'static str = "ViewportPickRole";
    const VARIANTS: &'static [&'static str] = &["cutting", "keep-out"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cutting" => Some(Self::Cutting),
            "keep-out" => Some(Self::KeepOut),
            _ => None,
        }
    }
}

// ── 7. ProfileKind ───────────────────────────────────────────────────────────────────────────────

/// Built-in read-only profile category (`machine` vs `post-processor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileKind {
    Machine,
    PostProcessor,
}

impl StepParam for ProfileKind {
    const TYPE_NAME: &'static str = "ProfileKind";
    const VARIANTS: &'static [&'static str] = &["machine", "post-processor"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "machine" => Some(Self::Machine),
            "post-processor" => Some(Self::PostProcessor),
            _ => None,
        }
    }
}

// ── 8. HoldingTabShape ───────────────────────────────────────────────────────────────────────────

/// Holding tab profile shape (`rectangular` vs `triangular`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldingTabShape {
    Rectangular,
    Triangular,
}

impl StepParam for HoldingTabShape {
    const TYPE_NAME: &'static str = "HoldingTabShape";
    const VARIANTS: &'static [&'static str] = &["rectangular", "triangular"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangular" => Some(Self::Rectangular),
            "triangular" => Some(Self::Triangular),
            _ => None,
        }
    }
}

// ── 9. DowelPinZDatum ────────────────────────────────────────────────────────────────────────────

/// Top Z datum surface when anchoring WCS to a modular fixture-plate reference dowel pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DowelPinZDatum {
    Plate,
    Stock,
}

impl StepParam for DowelPinZDatum {
    const TYPE_NAME: &'static str = "DowelPinZDatum";
    const VARIANTS: &'static [&'static str] = &["plate", "stock"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "plate" => Some(Self::Plate),
            "stock" => Some(Self::Stock),
            _ => None,
        }
    }
}

// ── 10. BrowserDupTarget ─────────────────────────────────────────────────────────────────────────

/// Project Browser tree item duplicated via its context menu (`fixture` vs `setup`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserDupTarget {
    Fixture,
    Setup,
}

impl StepParam for BrowserDupTarget {
    const TYPE_NAME: &'static str = "BrowserDupTarget";
    const VARIANTS: &'static [&'static str] = &["fixture", "setup"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fixture" => Some(Self::Fixture),
            "setup" => Some(Self::Setup),
            _ => None,
        }
    }
}

// ── 11. InchImportAsset ──────────────────────────────────────────────────────────────────────────

/// External geometry asset imported with an inch unit override (`DXF drawing` vs `triangle mesh`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InchImportAsset {
    DxfDrawing,
    TriangleMesh,
}

impl StepParam for InchImportAsset {
    const TYPE_NAME: &'static str = "InchImportAsset";
    const VARIANTS: &'static [&'static str] = &["DXF drawing", "triangle mesh"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "DXF drawing" => Some(Self::DxfDrawing),
            "triangle mesh" => Some(Self::TriangleMesh),
            _ => None,
        }
    }
}

// ── 12. MachinePowerTier ─────────────────────────────────────────────────────────────────────────

/// Machine spindle-power profile tier compared by the Machinability Advisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachinePowerTier {
    HigherPowerMill,
    LowerPowerMachine,
}

impl StepParam for MachinePowerTier {
    const TYPE_NAME: &'static str = "MachinePowerTier";
    const VARIANTS: &'static [&'static str] = &["higher-power mill", "lower-power machine"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "higher-power mill" => Some(Self::HigherPowerMill),
            "lower-power machine" => Some(Self::LowerPowerMachine),
            _ => None,
        }
    }
}

// ── 13. InvalidCarryoverRef ──────────────────────────────────────────────────────────────────────

/// Invalid setup stock carryover reference direction (`a later` vs `the same`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidCarryoverRef {
    Later,
    Same,
}

impl StepParam for InvalidCarryoverRef {
    const TYPE_NAME: &'static str = "InvalidCarryoverRef";
    const VARIANTS: &'static [&'static str] = &["a later", "the same"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "a later" => Some(Self::Later),
            "the same" => Some(Self::Same),
            _ => None,
        }
    }
}

// ── 14. SuppressionOutput ────────────────────────────────────────────────────────────────────────

/// Downstream artifact from which a suppressed operation must be excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppressionOutput {
    GeneratedToolpaths,
    PostedGcode,
}

impl StepParam for SuppressionOutput {
    const TYPE_NAME: &'static str = "SuppressionOutput";
    const VARIANTS: &'static [&'static str] = &["generated toolpaths", "posted G-code"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "generated toolpaths" => Some(Self::GeneratedToolpaths),
            "posted G-code" => Some(Self::PostedGcode),
            _ => None,
        }
    }
}

// ── 15. PostRejectReason ─────────────────────────────────────────────────────────────────────────

/// Unsafe or empty post-processing condition that must be rejected with a clear error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostRejectReason {
    EmptySetup,
    UnsafeInjectedControlChars,
}

impl StepParam for PostRejectReason {
    const TYPE_NAME: &'static str = "PostRejectReason";
    const VARIANTS: &'static [&'static str] =
        &["empty setup", "unsafe injected control characters"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty setup" => Some(Self::EmptySetup),
            "unsafe injected control characters" => Some(Self::UnsafeInjectedControlChars),
            _ => None,
        }
    }
}

// ── 16. AutomationServerMode ─────────────────────────────────────────────────────────────────────

/// Embedded desktop MCP automation server binding/auth configuration mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationServerMode {
    Local,
    AuthenticatedNetwork,
}

impl StepParam for AutomationServerMode {
    const TYPE_NAME: &'static str = "AutomationServerMode";
    const VARIANTS: &'static [&'static str] = &["local", "authenticated network"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "local" => Some(Self::Local),
            "authenticated network" => Some(Self::AuthenticatedNetwork),
            _ => None,
        }
    }
}

// ── 17. BrowserOpKind ────────────────────────────────────────────────────────────────────────────

/// Operation initial state in Project Browser interaction scenarios (`hidden` vs `named`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserOpKind {
    Hidden,
    Named,
}

impl StepParam for BrowserOpKind {
    const TYPE_NAME: &'static str = "BrowserOpKind";
    const VARIANTS: &'static [&'static str] = &["hidden", "named"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "hidden" => Some(Self::Hidden),
            "named" => Some(Self::Named),
            _ => None,
        }
    }
}

// ── 18. UndoRestoreScope ─────────────────────────────────────────────────────────────────────────

/// Target state verified after invoking Undo (`cutting preset` vs `project state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoRestoreScope {
    CuttingPreset,
    ProjectState,
}

impl StepParam for UndoRestoreScope {
    const TYPE_NAME: &'static str = "UndoRestoreScope";
    const VARIANTS: &'static [&'static str] = &["cutting preset", "project state"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cutting preset" => Some(Self::CuttingPreset),
            "project state" => Some(Self::ProjectState),
            _ => None,
        }
    }
}

// ── 19. WorkholdingStockCase ─────────────────────────────────────────────────────────────────────

/// Expanded workholding raw-stock & operation setup configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingStockCase {
    CylindricalStockAndOp,
    WithinLowProfileViseCapacity,
    WiderThanLowProfileViseCapacity,
    CentralThroughCutOp,
    RawStockAndOpAcrossStock,
}

impl StepParam for WorkholdingStockCase {
    const TYPE_NAME: &'static str = "WorkholdingStockCase";
    const VARIANTS: &'static [&'static str] = &[
        "cylindrical raw stock and a machining operation across the stock",
        "raw stock within the low-profile vise jaw capacity and a machining operation",
        "raw stock wider than the low-profile vise maximum jaw opening",
        "raw stock and a central through-cut machining operation",
        "raw stock and a machining operation across the stock",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cylindrical raw stock and a machining operation across the stock" => {
                Some(Self::CylindricalStockAndOp)
            }
            "raw stock within the low-profile vise jaw capacity and a machining operation" => {
                Some(Self::WithinLowProfileViseCapacity)
            }
            "raw stock wider than the low-profile vise maximum jaw opening" => {
                Some(Self::WiderThanLowProfileViseCapacity)
            }
            "raw stock and a central through-cut machining operation" => {
                Some(Self::CentralThroughCutOp)
            }
            "raw stock and a machining operation across the stock" => {
                Some(Self::RawStockAndOpAcrossStock)
            }
            _ => None,
        }
    }
}

// ── 20. SketchAnchorFace ─────────────────────────────────────────────────────────────────────────

/// Planar CAD face to which a 3D face-anchored 2D sketch is bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchAnchorFace {
    TopPlanarFace,
    SidePlanarFacePerpendicularToSpindle,
}

impl StepParam for SketchAnchorFace {
    const TYPE_NAME: &'static str = "SketchAnchorFace";
    const VARIANTS: &'static [&'static str] = &[
        "its top planar face",
        "a side planar face perpendicular to the setup spindle axis",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "its top planar face" => Some(Self::TopPlanarFace),
            "a side planar face perpendicular to the setup spindle axis" => {
                Some(Self::SidePlanarFacePerpendicularToSpindle)
            }
            _ => None,
        }
    }
}

// ── 21. ToolChangePostTarget ─────────────────────────────────────────────────────────────────────

/// Multi-tool posting target profile (`ATC-capable machine` vs `split-by-tool post-processor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolChangePostTarget {
    AtcCapableMachine,
    SplitByToolPostProcessor,
}

impl StepParam for ToolChangePostTarget {
    const TYPE_NAME: &'static str = "ToolChangePostTarget";
    const VARIANTS: &'static [&'static str] =
        &["an ATC-capable machine", "a split-by-tool post-processor"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "an ATC-capable machine" => Some(Self::AtcCapableMachine),
            "a split-by-tool post-processor" => Some(Self::SplitByToolPostProcessor),
            _ => None,
        }
    }
}

// ── 22. FormulaInputKind ─────────────────────────────────────────────────────────────────────────

/// Formula expression input test case (`valid mixed-unit and variable` vs `invalid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaInputKind {
    ValidMixedUnitAndVariables,
    InvalidExpression,
}

impl StepParam for FormulaInputKind {
    const TYPE_NAME: &'static str = "FormulaInputKind";
    const VARIANTS: &'static [&'static str] = &[
        "valid mixed-unit and variable formula expressions",
        "an invalid formula expression",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "valid mixed-unit and variable formula expressions" => {
                Some(Self::ValidMixedUnitAndVariables)
            }
            "an invalid formula expression" => Some(Self::InvalidExpression),
            _ => None,
        }
    }
}

// ── 23. ThroughHoleFillBehavior ──────────────────────────────────────────────────────────────────

/// Expected 3D model-silhouette through-hole machining behavior around a central through-hole void.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThroughHoleFillBehavior {
    FilledMachinesInside,
    UnfilledSkips,
}

impl StepParam for ThroughHoleFillBehavior {
    const TYPE_NAME: &'static str = "ThroughHoleFillBehavior";
    const VARIANTS: &'static [&'static str] = &[
        "filling through-holes machines inside",
        "keeping through-holes unfilled skips",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "filling through-holes machines inside" => Some(Self::FilledMachinesInside),
            "keeping through-holes unfilled skips" => Some(Self::UnfilledSkips),
            _ => None,
        }
    }
}
