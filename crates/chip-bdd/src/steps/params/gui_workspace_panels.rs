//! Closed-set `StepParam` enums for desktop GUI workspace panels, inspectors, modals, overlays, and viewport capture.

use crate::registry::StepRegistry;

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

define_step_param! {
    /// Project Browser context menu action eligible for standalone Undo verification.
    pub enum BrowserCtxUndoAction {
        KeepOutSuppress => "keepout-suppress",
        DuplicateSetup => "duplicate-setup",
        DuplicateFixture => "duplicate-fixture",
        ToolSync => "tool-sync",
    }

    /// Supported desktop 3D viewport mouse navigation presets.
    pub enum MouseNavPresetParam {
        Fusion360 => "fusion-360",
        SolidWorks => "solidworks",
        FreeCadBlender => "freecad-blender",
    }

    /// Interactive 2D sketch primitive shapes drawn in the desktop sketch editor.
    pub enum InteractiveSketchShapeParam {
        Rectangle => "rectangle",
        Circle => "circle",
        Slot => "slot",
        Polygon => "polygon",
        BoltCircle => "bolt-circle",
    }

    /// Setup Inspector section targeted by a desktop configuration edit scenario.
    pub enum SetupInspectorTabParam {
        Stock => "stock",
        Heights => "heights",
        FixturePlate => "fixture-plate",
        Rotary => "rotary",
        PartPlacement => "part-placement",
    }

    /// Geometry import dialog format (`mesh` or `vector`).
    pub enum ImportDialogFormatParam {
        Mesh => "mesh",
        Vector => "vector",
    }

    /// Bottom workspace pane exercised in desktop GUI scenarios.
    pub enum BottomWorkspacePaneParam {
        SimulationTimeline => "simulation-timeline",
        GCodePreview => "gcode-preview",
        DiagnosticsLog => "diagnostics-log",
    }

    /// Interactive 3D viewport overlay exercised in desktop GUI scenarios.
    pub enum ViewportOverlayKindParam {
        Wcs27pt => "wcs-27pt",
        ViewCubeTop => "viewcube-top",
        ReachLegend => "reach-legend",
    }

    /// 2.5D and specialty Operation Inspector Passes strategy row.
    pub enum OpPasses25dStrategyParam {
        Facing => "facing",
        Pocket2d => "pocket-2d",
        Contour2d => "contour-2d",
        DrillBore => "drill-bore",
        ThreadMill => "thread-mill",
        ChamferTrace => "chamfer-trace",
        VCarve => "v-carve",
        SlotUndercut => "slot-undercut",
        Dovetail => "dovetail",
    }

    /// Non-setup Project Browser node category exercised via right-click context menus.
    pub enum BrowserNodeMenuCategoryParam {
        ProjectRoot => "project-root",
        Model => "model",
        SketchEntity => "sketch-entity",
        Sketch => "sketch",
        KeepOut => "keepout",
        Tools => "tools",
    }

    /// Setup-hierarchy Project Browser node category exercised via right-click context menus.
    pub enum BrowserSetupMenuCategoryParam {
        SetupsAndAdd => "setups-and-add",
        Operation => "operation",
        Fixture => "fixture",
    }

    /// Application Settings modal section group exercised in desktop GUI scenarios.
    pub enum SettingsSectionGroupParam {
        GeneralAndViewport => "general-and-viewport",
        SimulationAndMachine => "simulation-and-machine",
        McpServer => "mcp-server",
    }

    /// Corrupt or missing input category exercised by asynchronous desktop loader error scenarios.
    pub enum AsyncCorruptAssetParam {
        MissingStep => "missing-step",
        CorruptMesh => "corrupt-mesh",
        MalformedProject => "malformed-project",
        InvalidBuiltinUri => "invalid-builtin-uri",
    }

    /// Operation Inspector specialty card category exercised in desktop GUI scenarios.
    pub enum SpecialtyInspectorCardParam {
        IndexedRotary => "indexed-rotary",
        FeedOptimization => "feed-optimization",
        AvoidKeepOut => "avoid-keepout",
        SlotUndercut => "slot-undercut",
        Dovetail => "dovetail",
        Deburr3d => "deburr-3d",
    }

    /// Interactive modal options dialog family exercised in closing desktop UI coverage.
    pub enum ModalOptionsParam {
        SoftJaw => "soft-jaw",
        FixturePlate => "fixture-plate",
        VectorImport => "vector-import",
    }

    /// 3D Waterline stepdown mode exercised by Operation Inspector parity scenarios.
    pub enum WaterlineStepdownModeParam {
        Adaptive => "adaptive",
        Fixed => "fixed",
    }

    /// 2D Pocket wall-finishing toggle state exercised by Operation Inspector parity scenarios.
    pub enum WallFinishToggleParam {
        Enabled => "enabled",
        Disabled => "disabled",
    }

    /// Individual 3D transform handle dragged with snapping in viewport gizmo scenarios.
    pub enum GizmoDragHandleParam {
        AxialX => "axial-x",
        PlanarXz => "planar-xz",
        PlanarYz => "planar-yz",
    }

    /// Closed-set 3D viewport visual scene captured offscreen via `wgpu` (`p45-m6`).
    pub enum ViewportCaptureScene {
        PartStockAndFixtures => "part-stock-and-fixtures",
        ToolpathsCutterAndSimulatedStock => "toolpaths-cutter-and-simulated-stock",
        BoundariesKeepoutsReachAndMeasure => "boundaries-keepouts-reach-and-measure",
        TransformWcsRotaryAndSketchGuides => "transform-wcs-rotary-and-sketch-guides",
    }

    /// Closed-set raw stock blank sizing mode selectable in the Setup Inspector Stock tab.
    pub enum RawStockModeChoice {
        RelativeBox => "relative-box",
        FixedBox => "fixed-box",
        RelativeCylinder => "relative-cylinder",
        FixedCylinder => "fixed-cylinder",
    }

    /// Closed-set WCS X0 Y0 Z0 origin anchor source selectable in the Setup Inspector WCS tab.
    pub enum WcsOriginSourceChoice {
        StockBox => "stock-box",
        ModelBox => "model-box",
        CadFeature => "cad-feature",
        FixtureDatumPin => "fixture-datum-pin",
    }

    /// Closed-set scope filter pills in the Tool Library dialog.
    pub enum ToolLibraryScopeChoice {
        All => "all-tools",
        Preferred => "preferred-tools",
        Custom => "custom-tools",
    }

    /// Closed-set simulation machined-stock heatmap shading mode (`p45-r4`).
    pub enum SimHeatmapVisualMode {
        ErrorDeviation => "error-deviation",
        CuttingSpeed => "cutting-speed",
        SurfaceFinish => "surface-finish",
    }
}
