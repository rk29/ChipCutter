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
    reg.register_param::<SetupWcsInspectorAction>();
    reg.register_param::<SetupFixtureCrudAction>();
    reg.register_param::<FixturePlateInspectorAction>();
    reg.register_param::<MultiPartPlacementAction>();
    reg.register_param::<OpToolTabAction>();
    reg.register_param::<OpGeometryTabAction>();
    reg.register_param::<ToolLibraryFilterAction>();
    reg.register_param::<ToolLibraryPresetGuardAction>();
    reg.register_param::<BrowserNonSetupItemAction>();
    reg.register_param::<BrowserSetupItemAction>();
    reg.register_param::<SimTimelineControlAction>();
    reg.register_param::<MachineManagerDialogAction>();
    reg.register_param::<ToolLibraryModalAction>();
    reg.register_param::<ProfileModalKind>();
    reg.register_param::<ProfileModalAction>();
    reg.register_param::<ProfileDocTabKind>();
    reg.register_param::<WorkspaceDocTabKind>();
    reg.register_param::<DirtyTabCloseChoice>();
    reg.register_param::<PostDivergenceModalAction>();
    reg.register_param::<PostRefSourceModeParam>();
    reg.register_param::<BackplotStockModeParam>();
    reg.register_param::<BackplotComputeBackendParam>();
    reg.register_param::<BackplotParserOptionParam>();
    reg.register_param::<BackplotDisplayUnitParam>();
    reg.register_param::<BackplotShortcutActionParam>();
    reg.register_param::<OpInspectorTabParam>();
    reg.register_param::<OpInspectorDiagramKind>();
    reg.register_param::<OpInspectorSectionKind>();
    reg.register_param::<ProfileMenuTargetParam>();
    reg.register_param::<ForkedMachineApplyChoiceParam>();
    reg.register_param::<ToolLibrarySourceParam>();
    reg.register_param::<ToolLibraryCloseChoiceParam>();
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

    /// Setup Inspector WCS orientation, target bodies, and legacy-pose action.
    pub enum SetupWcsInspectorAction {
        ResetTargetBodies => "reset-target-bodies",
        MigrateLegacyPose => "migrate-legacy-pose",
        ClearLegacyPose => "clear-legacy-pose",
        ApplyQuickPosePresets => "apply-quick-pose-presets",
        SwitchG55ModelXyz => "switch-g55-model-xyz",
        ConfigureSelectZx => "configure-select-zx",
        ConfigureSelectXyFineRot => "configure-select-xy-fine-rot",
        ResetFineRot => "reset-fine-rot",
    }

    /// Setup Inspector fixture CRUD, visibility, rotary, or heights tab action.
    pub enum SetupFixtureCrudAction {
        ToggleDisplayAndAvoidance => "toggle-display-and-avoidance",
        DuplicateFixture => "duplicate-fixture",
        DeleteDuplicatedFixture => "delete-duplicated-fixture",
        AlignRotaryTab => "align-rotary-tab",
        InspectHeightsTab => "inspect-heights-tab",
    }

    /// Modular fixture plate configuration, pin, or clamp action in Setup Inspector.
    pub enum FixturePlateInspectorAction {
        ConfigurePresetsAndGrid => "configure-presets-and-grid",
        MountPinsAndDatum => "mount-pins-and-datum",
        SnapInvalidPin => "snap-invalid-pin",
        DeletePin2 => "delete-pin-2",
        MountRotateSnapClamps => "mount-rotate-snap-clamps",
        DeleteClamp2 => "delete-clamp-2",
    }

    /// Multi-part placement exclusion, arrangement, gizmo, or preset action in Setup Inspector.
    pub enum MultiPartPlacementAction {
        ExcludeBeta => "exclude-beta",
        ReincludeBeta => "reinclude-beta",
        ArrangeXy => "arrange-xy",
        GizmoMove => "gizmo-move",
        GizmoRotate => "gizmo-rotate",
        GizmoOff => "gizmo-off",
        ApplyOrientationPresets => "apply-orientation-presets",
        ResetPlacement => "reset-placement",
    }

    /// Operation Inspector Tool tab assignment, preset, or feed-override action.
    pub enum OpToolTabAction {
        InspectEmpty => "inspect-empty",
        SelectIncompatible => "select-incompatible",
        AssignCompatible => "assign-compatible",
        SelectMismatchedPreset => "select-mismatched-preset",
        UseDerivedPreset => "use-derived-preset",
        SaveDerivedPreset => "save-derived-preset",
        EditCoupledFeeds => "edit-coupled-feeds",
        ResetOverrides => "reset-overrides",
    }

    /// Operation Inspector Geometry tab boundary, selection, or keep-out action.
    pub enum OpGeometryTabAction {
        Cycle3dBoundaries => "cycle-3d-boundaries",
        CycleRotaryWindow => "cycle-rotary-window",
        Configure2dQuickAdd => "configure-2d-quick-add",
        ClearSelections => "clear-selections",
        CreateSharedKeepout => "create-shared-keepout",
        EnableAvoidAllFixtures => "enable-avoid-all-fixtures",
        DetachSharedKeepout => "detach-shared-keepout",
    }

    /// Tool Library dialog search, machine-scope, clone, or duplicate action.
    pub enum ToolLibraryFilterAction {
        SearchUnmatched => "search-unmatched",
        ClearSearchFilter => "clear-search-filter",
        SwitchMachineScope => "switch-machine-scope",
        CloneBuiltin => "clone-builtin",
        DuplicateSelected => "duplicate-selected",
    }

    /// Tool Library dialog material-preset or in-use delete-guard action.
    pub enum ToolLibraryPresetGuardAction {
        EditMaterialPresets => "edit-material-presets",
        DeleteMaterialPreset => "delete-material-preset",
        CancelInUseDelete => "cancel-in-use-delete",
        ConfirmInUseDelete => "confirm-in-use-delete",
    }

    /// Non-setup Project Browser single-item context menu action.
    pub enum BrowserNonSetupItemAction {
        DeleteSketchEntity => "delete-sketch-entity",
        ShowSketch => "show-sketch",
        DeleteDuplicatedSketch => "delete-duplicated-sketch",
        UnsuppressKeepout => "unsuppress-keepout",
        DeleteDuplicatedKeepout => "delete-duplicated-keepout",
    }

    /// Setup-hierarchy Project Browser single-item context menu action.
    pub enum BrowserSetupItemAction {
        DeleteDuplicatedSetup => "delete-duplicated-setup",
        ShowUnsuppressOperation => "show-unsuppress-operation",
        DeleteDuplicatedOperation => "delete-duplicated-operation",
        UnsuppressFixture => "unsuppress-fixture",
        DeleteDuplicatedFixture => "delete-duplicated-fixture",
    }

    /// Simulation timeline playback, stepping, and scrubbing control action.
    pub enum SimTimelineControlAction {
        JumpEnd => "jump-end",
        StepForward => "step-forward",
        StepBackward => "step-backward",
        NextOpAndTool => "next-op-and-tool",
        Play => "play",
        Pause => "pause",
        ScrubDist => "scrub-dist",
        ScrubTime => "scrub-time",
    }

    /// Machine Manager dialog custom-profile CRUD action.
    pub enum MachineManagerDialogAction {
        CloneBuiltin => "clone-builtin",
        EditAndApply => "edit-and-apply",
        DeleteCustom => "delete-custom",
    }

    /// Tool Library modal CRUD, import, and project-embed action.
    pub enum ToolLibraryModalAction {
        CreateCutter => "create-cutter",
        EditBallGeometry => "edit-ball-geometry",
        AddPreset => "add-preset",
        CloneCutter => "clone-cutter",
        DeleteCutter => "delete-cutter",
        ImportFusion => "import-fusion",
        EmbedCutter => "embed-cutter",
    }

    /// Profile inspector modal domain (Machine Manager vs. Post-Processor Profile).
    pub enum ProfileModalKind {
        Machine => "machine",
        PostProcessor => "post-processor",
    }

    /// Profile inspector modal CRUD or built-in read-only guard action.
    pub enum ProfileModalAction {
        DeleteBuiltin => "delete-builtin",
        CloneCustom => "clone-custom",
        EditCustom => "edit-custom",
        DeleteCustom => "delete-custom",
    }

    /// First-class profile document tab kind (`machine-definition` vs `post-processor`).
    pub enum ProfileDocTabKind {
        MachineDefinition => "machine-definition",
        PostProcessor => "post-processor",
    }

    /// Unsaved dirty document tab close prompt choice (`cancel` vs `discard`).
    pub enum DirtyTabCloseChoice {
        Cancel => "cancel",
        Discard => "discard",
    }

    /// Post-switch preamble/postamble divergence modal resolution choice.
    pub enum PostDivergenceModalAction {
        OverwriteWithNewPost => "overwrite-with-new-post",
        KeepCustomGcode => "keep-custom-gcode",
        Cancel => "cancel",
    }

    /// Explicit post-processor reference source mode in Machine Definition tabs.
    pub enum PostRefSourceModeParam {
        LibraryPreset => "library-preset",
        ExternalFile => "external-file",
    }

    /// Document kind badge shown on workspace tabs (`machine-definition`, `post-processor`, `gcode-backplot`).
    pub enum WorkspaceDocTabKind {
        MachineDefinition => "machine-definition",
        PostProcessor => "post-processor",
        GCodeBackplot => "gcode-backplot",
    }

    /// Explicit stock mode configured in the dedicated Backplot Inspector.
    pub enum BackplotStockModeParam {
        BoxMinMax => "box-min-max",
        Centered => "centered",
    }

    /// Compute backend selection in the dedicated Backplot Inspector.
    pub enum BackplotComputeBackendParam {
        Auto => "auto",
        Cpu => "cpu",
        Gpu => "gpu",
    }

    /// Parser & Units option configured in the dedicated Backplot Inspector.
    pub enum BackplotParserOptionParam {
        UnitsFallbackInch => "units-fallback-inch",
        ArcIjkAbsolute => "arc-ijk-absolute",
        BlockDeleteEnabled => "block-delete-enabled",
    }

    /// Display unit checked on numeric controls in the dedicated Backplot Inspector.
    pub enum BackplotDisplayUnitParam {
        Millimeter => "millimeter",
        Inch => "inch",
    }

    /// Keyboard shortcut exercised inside an active dedicated Backplot tab.
    pub enum BackplotShortcutActionParam {
        SpaceTogglePlayback => "space-toggle-playback",
        EscapeClearSearch => "escape-clear-search",
    }

    /// Operation Inspector tab slug (`tool`, `geometry`, `heights`, `passes`, `linking`).
    pub enum OpInspectorTabParam {
        Tool => "tool",
        Geometry => "geometry",
        Heights => "heights",
        Passes => "passes",
        Linking => "linking",
    }

    /// Procedural parameter diagram kind rendered inside the Operation Inspector (`p64-m4`).
    pub enum OpInspectorDiagramKind {
        ZHeightClearanceStack => "z-height-clearance-stack",
        RotaryRadialClearanceStack => "rotary-radial-clearance-stack",
        CutEngagementStepdown => "cut-engagement-stepdown",
        SpindleLoadDeflectionBars => "spindle-load-deflection-bars",
        EntryLeadInSchematic => "entry-lead-in-schematic",
    }

    /// Progressive disclosure secondary card section kind in the Operation Inspector (`p64-m4`).
    pub enum OpInspectorSectionKind {
        AdvancedFeeds => "advanced-feeds",
        RestMachining => "rest-machining",
        RotaryIndexing => "rotary-indexing",
        HoldingTabs => "holding-tabs",
        ToolpathClearanceInspector => "toolpath-clearance-inspector",
    }

    /// Profile manager menu target opened from `Setup -> Machine Manager` or `Post -> Post-Processor`.
    pub enum ProfileMenuTargetParam {
        CurrentMachine => "current-machine",
        BuiltinMachine => "builtin-machine",
        LoadMachineFile => "load-machine-file",
        CurrentPost => "current-post",
        BuiltinPost => "builtin-post",
        LoadPostFile => "load-post-file",
    }

    /// Confirmation dialog resolution when saving a forked built-in machine definition.
    pub enum ForkedMachineApplyChoiceParam {
        ApplyToListedSetups => "apply-to-listed-setups",
        KeepCurrentMachine => "keep-current-machine",
    }

    /// Source kind opened into a first-class `[T]` Tool Library workspace document tab (`p64-m7`).
    pub enum ToolLibrarySourceParam {
        ProjectTools => "project-tools",
        GlobalUserTools => "global-user-tools",
        BuiltInStarter => "builtin-starter",
        PortableToolsFile => "portable-tools-file",
    }

    /// Dirty close prompt resolution for an unsaved `[T]` Tool Library document tab (`p64-m7`).
    pub enum ToolLibraryCloseChoiceParam {
        Cancel => "cancel",
        Discard => "discard",
        Save => "save",
    }
}
