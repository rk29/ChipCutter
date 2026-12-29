//! Closed-set `StepParam` enums for desktop GUI workspace panels, inspectors, modals, overlays, and viewport capture.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<BrowserCtxUndoAction>();
    reg.register_param::<MouseNavPresetParam>();
    reg.register_param::<InteractiveSketchShapeParam>();
    reg.register_param::<SetupInspectorTabParam>();
    reg.register_param::<ImportDialogFormatParam>();
    reg.register_param::<BottomWorkspacePaneParam>();
    reg.register_param::<ViewportOverlayKindParam>();
    reg.register_param::<OpPasses25dStrategyParam>();
    reg.register_param::<BrowserNodeMenuCategoryParam>();
    reg.register_param::<BrowserSetupMenuCategoryParam>();
    reg.register_param::<SettingsSectionGroupParam>();
    reg.register_param::<AsyncCorruptAssetParam>();
    reg.register_param::<SpecialtyInspectorCardParam>();
    reg.register_param::<ModalOptionsParam>();
    reg.register_param::<WaterlineStepdownModeParam>();
    reg.register_param::<WallFinishToggleParam>();
    reg.register_param::<GizmoDragHandleParam>();
    reg.register_param::<ViewportCaptureScene>();
    reg.register_param::<RawStockModeChoice>();
    reg.register_param::<WcsOriginSourceChoice>();
    reg.register_param::<ToolLibraryScopeChoice>();
    reg.register_param::<SimHeatmapVisualMode>();
}

/// Project Browser context menu action eligible for standalone Undo verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserCtxUndoAction {
    KeepOutSuppress,
    DuplicateSetup,
    DuplicateFixture,
    ToolSync,
}

impl StepParam for BrowserCtxUndoAction {
    const TYPE_NAME: &'static str = "BrowserCtxUndoAction";
    const VARIANTS: &'static [&'static str] = &[
        "keepout-suppress",
        "duplicate-setup",
        "duplicate-fixture",
        "tool-sync",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "keepout-suppress" => Some(Self::KeepOutSuppress),
            "duplicate-setup" => Some(Self::DuplicateSetup),
            "duplicate-fixture" => Some(Self::DuplicateFixture),
            "tool-sync" => Some(Self::ToolSync),
            _ => None,
        }
    }
}

/// Supported desktop 3D viewport mouse navigation presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseNavPresetParam {
    Fusion360,
    SolidWorks,
    FreeCadBlender,
}

impl StepParam for MouseNavPresetParam {
    const TYPE_NAME: &'static str = "MouseNavPresetParam";
    const VARIANTS: &'static [&'static str] = &["fusion-360", "solidworks", "freecad-blender"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fusion-360" => Some(Self::Fusion360),
            "solidworks" => Some(Self::SolidWorks),
            "freecad-blender" => Some(Self::FreeCadBlender),
            _ => None,
        }
    }
}

/// Interactive 2D sketch primitive shapes drawn in the desktop sketch editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractiveSketchShapeParam {
    Rectangle,
    Circle,
    Slot,
    Polygon,
    BoltCircle,
}

impl StepParam for InteractiveSketchShapeParam {
    const TYPE_NAME: &'static str = "InteractiveSketchShapeParam";
    const VARIANTS: &'static [&'static str] =
        &["rectangle", "circle", "slot", "polygon", "bolt-circle"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangle" => Some(Self::Rectangle),
            "circle" => Some(Self::Circle),
            "slot" => Some(Self::Slot),
            "polygon" => Some(Self::Polygon),
            "bolt-circle" => Some(Self::BoltCircle),
            _ => None,
        }
    }
}

/// Setup Inspector section targeted by a desktop configuration edit scenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupInspectorTabParam {
    Stock,
    Heights,
    FixturePlate,
    Rotary,
    PartPlacement,
}

impl StepParam for SetupInspectorTabParam {
    const TYPE_NAME: &'static str = "SetupInspectorTabParam";
    const VARIANTS: &'static [&'static str] = &[
        "stock",
        "heights",
        "fixture-plate",
        "rotary",
        "part-placement",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock" => Some(Self::Stock),
            "heights" => Some(Self::Heights),
            "fixture-plate" => Some(Self::FixturePlate),
            "rotary" => Some(Self::Rotary),
            "part-placement" => Some(Self::PartPlacement),
            _ => None,
        }
    }
}

/// Geometry import dialog format (`mesh` or `vector`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportDialogFormatParam {
    Mesh,
    Vector,
}

impl StepParam for ImportDialogFormatParam {
    const TYPE_NAME: &'static str = "ImportDialogFormatParam";
    const VARIANTS: &'static [&'static str] = &["mesh", "vector"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "mesh" => Some(Self::Mesh),
            "vector" => Some(Self::Vector),
            _ => None,
        }
    }
}

/// Bottom workspace pane exercised in desktop GUI scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomWorkspacePaneParam {
    SimulationTimeline,
    GCodePreview,
    DiagnosticsLog,
}

impl StepParam for BottomWorkspacePaneParam {
    const TYPE_NAME: &'static str = "BottomWorkspacePaneParam";
    const VARIANTS: &'static [&'static str] =
        &["simulation-timeline", "gcode-preview", "diagnostics-log"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "simulation-timeline" => Some(Self::SimulationTimeline),
            "gcode-preview" => Some(Self::GCodePreview),
            "diagnostics-log" => Some(Self::DiagnosticsLog),
            _ => None,
        }
    }
}

/// Interactive 3D viewport overlay exercised in desktop GUI scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportOverlayKindParam {
    Wcs27pt,
    ViewCubeTop,
    ReachLegend,
}

impl StepParam for ViewportOverlayKindParam {
    const TYPE_NAME: &'static str = "ViewportOverlayKindParam";
    const VARIANTS: &'static [&'static str] = &["wcs-27pt", "viewcube-top", "reach-legend"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "wcs-27pt" => Some(Self::Wcs27pt),
            "viewcube-top" => Some(Self::ViewCubeTop),
            "reach-legend" => Some(Self::ReachLegend),
            _ => None,
        }
    }
}

/// 2.5D and specialty Operation Inspector Passes strategy row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpPasses25dStrategyParam {
    Facing,
    Pocket2d,
    Contour2d,
    DrillBore,
    ThreadMill,
    ChamferTrace,
    VCarve,
    SlotUndercut,
    Dovetail,
}

impl StepParam for OpPasses25dStrategyParam {
    const TYPE_NAME: &'static str = "OpPasses25dStrategyParam";
    const VARIANTS: &'static [&'static str] = &[
        "facing",
        "pocket-2d",
        "contour-2d",
        "drill-bore",
        "thread-mill",
        "chamfer-trace",
        "v-carve",
        "slot-undercut",
        "dovetail",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "facing" => Some(Self::Facing),
            "pocket-2d" => Some(Self::Pocket2d),
            "contour-2d" => Some(Self::Contour2d),
            "drill-bore" => Some(Self::DrillBore),
            "thread-mill" => Some(Self::ThreadMill),
            "chamfer-trace" => Some(Self::ChamferTrace),
            "v-carve" => Some(Self::VCarve),
            "slot-undercut" => Some(Self::SlotUndercut),
            "dovetail" => Some(Self::Dovetail),
            _ => None,
        }
    }
}

/// Non-setup Project Browser node category exercised via right-click context menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserNodeMenuCategoryParam {
    ProjectRoot,
    Model,
    SketchEntity,
    Sketch,
    KeepOut,
    Tools,
}

impl StepParam for BrowserNodeMenuCategoryParam {
    const TYPE_NAME: &'static str = "BrowserNodeMenuCategoryParam";
    const VARIANTS: &'static [&'static str] = &[
        "project-root",
        "model",
        "sketch-entity",
        "sketch",
        "keepout",
        "tools",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "project-root" => Some(Self::ProjectRoot),
            "model" => Some(Self::Model),
            "sketch-entity" => Some(Self::SketchEntity),
            "sketch" => Some(Self::Sketch),
            "keepout" => Some(Self::KeepOut),
            "tools" => Some(Self::Tools),
            _ => None,
        }
    }
}

/// Setup-hierarchy Project Browser node category exercised via right-click context menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserSetupMenuCategoryParam {
    SetupsAndAdd,
    Operation,
    Fixture,
}

impl StepParam for BrowserSetupMenuCategoryParam {
    const TYPE_NAME: &'static str = "BrowserSetupMenuCategoryParam";
    const VARIANTS: &'static [&'static str] = &["setups-and-add", "operation", "fixture"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "setups-and-add" => Some(Self::SetupsAndAdd),
            "operation" => Some(Self::Operation),
            "fixture" => Some(Self::Fixture),
            _ => None,
        }
    }
}

/// Application Settings modal section group exercised in desktop GUI scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSectionGroupParam {
    GeneralAndViewport,
    SimulationAndMachine,
    McpServer,
}

impl StepParam for SettingsSectionGroupParam {
    const TYPE_NAME: &'static str = "SettingsSectionGroupParam";
    const VARIANTS: &'static [&'static str] = &[
        "general-and-viewport",
        "simulation-and-machine",
        "mcp-server",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "general-and-viewport" => Some(Self::GeneralAndViewport),
            "simulation-and-machine" => Some(Self::SimulationAndMachine),
            "mcp-server" => Some(Self::McpServer),
            _ => None,
        }
    }
}

/// Corrupt or missing input category exercised by asynchronous desktop loader error scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsyncCorruptAssetParam {
    MissingStep,
    CorruptMesh,
    MalformedProject,
    InvalidBuiltinUri,
}

impl StepParam for AsyncCorruptAssetParam {
    const TYPE_NAME: &'static str = "AsyncCorruptAssetParam";
    const VARIANTS: &'static [&'static str] = &[
        "missing-step",
        "corrupt-mesh",
        "malformed-project",
        "invalid-builtin-uri",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "missing-step" => Some(Self::MissingStep),
            "corrupt-mesh" => Some(Self::CorruptMesh),
            "malformed-project" => Some(Self::MalformedProject),
            "invalid-builtin-uri" => Some(Self::InvalidBuiltinUri),
            _ => None,
        }
    }
}

/// Operation Inspector specialty card category exercised in desktop GUI scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialtyInspectorCardParam {
    IndexedRotary,
    FeedOptimization,
    AvoidKeepOut,
    SlotUndercut,
    Dovetail,
    Deburr3d,
}

impl StepParam for SpecialtyInspectorCardParam {
    const TYPE_NAME: &'static str = "SpecialtyInspectorCardParam";
    const VARIANTS: &'static [&'static str] = &[
        "indexed-rotary",
        "feed-optimization",
        "avoid-keepout",
        "slot-undercut",
        "dovetail",
        "deburr-3d",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "indexed-rotary" => Some(Self::IndexedRotary),
            "feed-optimization" => Some(Self::FeedOptimization),
            "avoid-keepout" => Some(Self::AvoidKeepOut),
            "slot-undercut" => Some(Self::SlotUndercut),
            "dovetail" => Some(Self::Dovetail),
            "deburr-3d" => Some(Self::Deburr3d),
            _ => None,
        }
    }
}

/// Interactive modal options dialog family exercised in closing desktop UI coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalOptionsParam {
    SoftJaw,
    FixturePlate,
    VectorImport,
}

impl StepParam for ModalOptionsParam {
    const TYPE_NAME: &'static str = "ModalOptionsParam";
    const VARIANTS: &'static [&'static str] = &["soft-jaw", "fixture-plate", "vector-import"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "soft-jaw" => Some(Self::SoftJaw),
            "fixture-plate" => Some(Self::FixturePlate),
            "vector-import" => Some(Self::VectorImport),
            _ => None,
        }
    }
}

/// 3D Waterline stepdown mode exercised by Operation Inspector parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterlineStepdownModeParam {
    Adaptive,
    Fixed,
}

impl StepParam for WaterlineStepdownModeParam {
    const TYPE_NAME: &'static str = "WaterlineStepdownModeParam";
    const VARIANTS: &'static [&'static str] = &["adaptive", "fixed"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "adaptive" => Some(Self::Adaptive),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }
}

/// 2D Pocket wall-finishing toggle state exercised by Operation Inspector parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallFinishToggleParam {
    Enabled,
    Disabled,
}

impl StepParam for WallFinishToggleParam {
    const TYPE_NAME: &'static str = "WallFinishToggleParam";
    const VARIANTS: &'static [&'static str] = &["enabled", "disabled"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "enabled" => Some(Self::Enabled),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// Individual 3D transform handle dragged with snapping in viewport gizmo scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoDragHandleParam {
    AxialX,
    PlanarXz,
    PlanarYz,
}

impl StepParam for GizmoDragHandleParam {
    const TYPE_NAME: &'static str = "GizmoDragHandleParam";
    const VARIANTS: &'static [&'static str] = &["axial-x", "planar-xz", "planar-yz"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "axial-x" => Some(Self::AxialX),
            "planar-xz" => Some(Self::PlanarXz),
            "planar-yz" => Some(Self::PlanarYz),
            _ => None,
        }
    }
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

// ── RawStockModeChoice ───────────────────────────────────────────────────────────────────────────

/// Closed-set raw stock blank sizing mode selectable in the Setup Inspector Stock tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RawStockModeChoice {
    RelativeBox,
    FixedBox,
    RelativeCylinder,
    FixedCylinder,
}

impl StepParam for RawStockModeChoice {
    const TYPE_NAME: &'static str = "RawStockModeChoice";
    const VARIANTS: &'static [&'static str] = &[
        "relative-box",
        "fixed-box",
        "relative-cylinder",
        "fixed-cylinder",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "relative-box" => Some(Self::RelativeBox),
            "fixed-box" => Some(Self::FixedBox),
            "relative-cylinder" => Some(Self::RelativeCylinder),
            "fixed-cylinder" => Some(Self::FixedCylinder),
            _ => None,
        }
    }
}

// ── WcsOriginSourceChoice ────────────────────────────────────────────────────────────────────────

/// Closed-set WCS X0 Y0 Z0 origin anchor source selectable in the Setup Inspector WCS tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WcsOriginSourceChoice {
    StockBox,
    ModelBox,
    CadFeature,
    FixtureDatumPin,
}

impl StepParam for WcsOriginSourceChoice {
    const TYPE_NAME: &'static str = "WcsOriginSourceChoice";
    const VARIANTS: &'static [&'static str] =
        &["stock-box", "model-box", "cad-feature", "fixture-datum-pin"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-box" => Some(Self::StockBox),
            "model-box" => Some(Self::ModelBox),
            "cad-feature" => Some(Self::CadFeature),
            "fixture-datum-pin" => Some(Self::FixtureDatumPin),
            _ => None,
        }
    }
}

// ── ToolLibraryScopeChoice ───────────────────────────────────────────────────────────────────────

/// Closed-set scope filter pills in the Tool Library dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolLibraryScopeChoice {
    All,
    Preferred,
    Custom,
}

impl StepParam for ToolLibraryScopeChoice {
    const TYPE_NAME: &'static str = "ToolLibraryScopeChoice";
    const VARIANTS: &'static [&'static str] = &["all-tools", "preferred-tools", "custom-tools"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "all-tools" => Some(Self::All),
            "preferred-tools" => Some(Self::Preferred),
            "custom-tools" => Some(Self::Custom),
            _ => None,
        }
    }
}

// ── SimHeatmapVisualMode ─────────────────────────────────────────────────────────────────────────

/// Closed-set simulation machined-stock heatmap shading mode (`p45-r4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimHeatmapVisualMode {
    ErrorDeviation,
    CuttingSpeed,
    SurfaceFinish,
}

impl StepParam for SimHeatmapVisualMode {
    const TYPE_NAME: &'static str = "SimHeatmapVisualMode";
    const VARIANTS: &'static [&'static str] =
        &["error-deviation", "cutting-speed", "surface-finish"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error-deviation" => Some(Self::ErrorDeviation),
            "cutting-speed" => Some(Self::CuttingSpeed),
            "surface-finish" => Some(Self::SurfaceFinish),
            _ => None,
        }
    }
}
