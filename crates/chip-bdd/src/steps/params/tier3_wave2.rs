//! Cohesive `<= 8`-variant `StepParam` enums for Tier 3 Wave 2 reach analysis, vertical-wall
//! chaining, resolved stock/raycast, boundary previews, project patterns/libraries, CLI/MCP
//! tool/WCS/workholding edits, and desktop GUI expressions/panels/viewport tools.

use crate::registry::StepRegistry;

// ── 1. CAM Kernel, Reach, Avoidance, Patterns, & Libraries ───────────────────────────────────────

define_step_param! {
    /// Machinability reach analysis scenarios (`<= 8` variants).
    pub enum ReachAnalysisCase {
        ShortStickoutDeepPocket => "short-stickout-deep-pocket",
        TightCornerOversizedMill => "tight-corner-oversized-mill",
        LongReachTaperedBall => "long-reach-tapered-ball",
        TwistDrillHoleFit => "twist-drill-hole-fit",
        RotaryShaftReach => "rotary-shaft-reach",
    }
}

define_step_param! {
    /// Advanced vertical-wall, boundary clipping, rotary helical flowline, deburr, and 3D workflows.
    pub enum AdvancedCamGeometryCase {
        VerticalWallPocketChain => "vertical-wall-pocket-chain",
        ContourExactBoundaryClip => "contour-exact-boundary-clip",
        RotarySimHelicalFlowline => "rotary-sim-helical-flowline",
        DeburrExplicitEdgeChains => "deburr-explicit-edge-chains",
        MultiHoleThreadMill2Opt => "multi-hole-thread-mill-2opt",
        OverhangGuardedWaterline => "overhang-guarded-waterline",
        IslandRestStockPocket => "island-rest-stock-pocket",
    }
}

define_step_param! {
    /// Resolved stock conversions and WCS ray-intersection cases.
    pub enum StockConversionRaycastCase {
        RelBoxToAllModes => "rel-box-to-all-modes",
        FixedCylToAllModes => "fixed-cyl-to-all-modes",
        RayIntersectBoxAndCyl => "ray-intersect-box-and-cyl",
        RayIntersectTiltedStock => "ray-intersect-tilted-stock",
        RotaryStockRadiusProbe => "rotary-stock-radius-probe",
    }
}

define_step_param! {
    /// Boundary previews, avoid-region 2D/axial bands, and fixture rapid lift routing.
    pub enum BoundaryAvoidRoutingCase {
        FacingAndPocketPreview => "facing-and-pocket-preview",
        SurfaceAndRotaryPreview => "surface-and-rotary-preview",
        AvoidRegion2DAndFixtures => "avoid-region-2d-and-fixtures",
        AvoidAxialBandsRotary => "avoid-axial-bands-rotary",
        FixtureRapidLiftRouting => "fixture-rapid-lift-routing",
    }
}

define_step_param! {
    /// Project command workflows (patterns, material presets, machine swap, fixture plate, reload).
    pub enum ProjectCommandWorkflowCase {
        RectangularAndPolarPatterns => "rectangular-and-polar-patterns",
        MirrorPartPattern => "mirror-part-pattern",
        MaterialPresetsAndToolSwap => "material-presets-and-tool-swap",
        FixturePlateWorkflowPlan => "fixture-plate-workflow-plan",
        AssociativeCadReloadRebind => "associative-cad-reload-rebind",
    }
}

define_step_param! {
    /// Library command sessions, rich Fusion specialty imports, and multibody STEP topology cases.
    pub enum LibraryAndKernelCase {
        ToolLibraryCloneAndPreset => "tool-library-clone-and-preset",
        MachineLibraryCloneAndTools => "machine-library-clone-and-tools",
        RichFusionSpecialtyCutters => "rich-fusion-specialty-cutters",
        MultibodyTopologySubset => "multibody-topology-subset",
        ConcaveNotchedStepEarcut => "concave-notched-step-earcut",
    }
}

// ── 2. CLI & MCP Surface Tool, Setup WCS, Sketch, & Workholding Edits ───────────────────────────

define_step_param! {
    /// Primary cutter geometries edited through CLI `tools edit` and MCP `tools_manage(update)`.
    pub enum SurfaceCutterEditKind {
        FlatEndmill => "flat-endmill",
        BullNose => "bull-nose",
        TaperedBall => "tapered-ball",
        ChamferMill => "chamfer-mill",
        TwistDrill => "twist-drill",
        FaceMill => "face-mill",
        ThreadMill => "thread-mill",
        LollipopEndmill => "lollipop-endmill",
    }
}

define_step_param! {
    /// Undercut cutter geometries edited through CLI `tools edit` and MCP `tools_manage(update)`.
    pub enum SurfaceUndercutCutterEditKind {
        SlotMill => "slot-mill",
        DovetailCutter => "dovetail-cutter",
    }
}

define_step_param! {
    /// CLI/MCP Setup WCS orientation/origin modes and sketch entity move workflows.
    pub enum SurfaceWcsOrSketchEditMode {
        WcsModelBoxAnchor => "wcs-model-box-anchor",
        WcsSelectZXFlipped => "wcs-select-z-x-flipped",
        WcsXyPlaneClocked => "wcs-xy-plane-clocked",
        WcsCadFeatureOrigin => "wcs-cad-feature-origin",
        WcsFixtureDatumPin => "wcs-fixture-datum-pin",
        SketchMoveDeltaAndAbs => "sketch-move-delta-and-abs",
    }
}

define_step_param! {
    /// CLI/MCP workholding CRUD and operation rich-parameter edit workflows.
    pub enum SurfaceWorkholdingOrOpAction {
        WorkholdingViseAndClamp => "workholding-vise-and-clamp",
        WorkholdingFixturePlate => "workholding-fixture-plate",
        WorkholdingRotaryModule => "workholding-rotary-module",
        WorkholdingRemoveFixture => "workholding-remove-fixture",
        OpConfigureRichParams => "op-configure-rich-params",
    }
}

// ── 3. Desktop GUI Expressions, Palette, Picking, Overlays, Panels, & Focus ─────────────────────

define_step_param! {
    /// Real keyboard interactions on the `ExpressionInput` widget (`DriverKind::Gui` only).
    pub enum GuiExprInputInteraction {
        EvaluateUnitFormula => "evaluate-unit-formula",
        AutocompletePopupAccept => "autocomplete-popup-accept",
        ShiftAndCtrlNudge => "shift-and-ctrl-nudge",
        InvalidSyntaxError => "invalid-syntax-error",
        EscapeCancelEdit => "escape-cancel-edit",
    }
}

define_step_param! {
    /// Command Palette search & dispatch actions (`DriverKind::Gui` only).
    pub enum GuiPaletteSearchAction {
        ViewTopAndFront => "view-top-and-front",
        ToggleTheme => "toggle-theme",
        OpenToolLibrary => "open-tool-library",
        OpenMachineManager => "open-machine-manager",
        OpenPostManager => "open-post-manager",
        OpenSettings => "open-settings",
    }
}

define_step_param! {
    /// Extended 3D viewport pick workflows (`DriverKind::Gui` only).
    #[allow(clippy::enum_variant_names)]
    pub enum GuiExtendedPickWorkflow {
        OpPlanarFacesPick => "op-planar-faces-pick",
        OpClosedLoopsPick => "op-closed-loops-pick",
        OpOpenChainPick => "op-open-chain-pick",
        OpHolesPick => "op-holes-pick",
        OpBottomHeightPick => "op-bottom-height-pick",
        SetupWcsXyPlanePick => "setup-wcs-xy-plane-pick",
        SetupLayFlatFacePick => "setup-lay-flat-face-pick",
        SetupAlignEdgePick => "setup-align-edge-pick",
    }
}

define_step_param! {
    /// Viewport measure, reach heatmap, stock caliper overlay, and gizmos (`DriverKind::Gui` only).
    pub enum GuiViewportOverlayWorkflow {
        MeasureTwoTargetsAndZ => "measure-two-targets-and-z",
        ReachHeatmapOverlay => "reach-heatmap-overlay",
        StockCaliperProbeCard => "stock-caliper-probe-card",
        SketchAndRotaryGizmos => "sketch-and-rotary-gizmos",
    }
}

define_step_param! {
    /// Desktop modal and workspace panel real-widget interaction suites (`DriverKind::Gui` only).
    pub enum GuiDesktopPanelInteraction {
        ToolLibraryAndCaliper => "tool-library-and-caliper",
        MachineManagerCloneEdit => "machine-manager-clone-edit",
        SettingsMcpSection => "settings-mcp-section",
        GcodePreviewPanel => "gcode-preview-panel",
        BackplotInspectorPanel => "backplot-inspector-panel",
        KeepOutRegionInspector => "keep-out-region-inspector",
        ProjectPropertiesModal => "project-properties-modal",
        SetupFixturesTab => "setup-fixtures-tab",
    }
}

define_step_param! {
    /// Embedded GUI MCP focus item targets (`DriverKind::Gui` only).
    #[allow(clippy::enum_variant_names)]
    pub enum GuiFocusTargetKind {
        SetupItem => "setup-item",
        OpItem => "op-item",
        ToolItem => "tool-item",
        SketchItem => "sketch-item",
        FixtureItem => "fixture-item",
        ModelItem => "model-item",
        AvoidItem => "avoid-item",
    }
}

pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<ReachAnalysisCase>();
    reg.register_param::<AdvancedCamGeometryCase>();
    reg.register_param::<StockConversionRaycastCase>();
    reg.register_param::<BoundaryAvoidRoutingCase>();
    reg.register_param::<ProjectCommandWorkflowCase>();
    reg.register_param::<LibraryAndKernelCase>();
    reg.register_param::<SurfaceCutterEditKind>();
    reg.register_param::<SurfaceUndercutCutterEditKind>();
    reg.register_param::<SurfaceWcsOrSketchEditMode>();
    reg.register_param::<SurfaceWorkholdingOrOpAction>();
    reg.register_param::<GuiExprInputInteraction>();
    reg.register_param::<GuiPaletteSearchAction>();
    reg.register_param::<GuiExtendedPickWorkflow>();
    reg.register_param::<GuiViewportOverlayWorkflow>();
    reg.register_param::<GuiDesktopPanelInteraction>();
    reg.register_param::<GuiFocusTargetKind>();
}
