//! Closed-set [`StepParam`] domain enums for sketch scaling/pivots/DXF blocks/healing/typography,
//! STEP units/rich topology/STL feature extraction/CAD measurement/model transforms, and real-widget
//! desktop GUI picking modes, keyboard shortcuts, Escape cascade, and simulation controls.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<SketchPivotMode>();
    reg.register_param::<SketchTransformFault>();
    reg.register_param::<DxfExtendedFixtureKind>();
    reg.register_param::<SketchTypographyAndPrimitiveKind>();
    reg.register_param::<StepLengthUnitFixture>();
    reg.register_param::<StepRichTopologyShape>();
    reg.register_param::<MeshFeatureExtendedKind>();
    reg.register_param::<CadExtendedMeasurePair>();
    reg.register_param::<CadMeasureFaultKind>();
    reg.register_param::<CadModelTransformMode>();
    reg.register_param::<GuiViewportPickScenario>();
    reg.register_param::<GuiGlobalShortcutAction>();
    reg.register_param::<GuiViewportHotkeyAction>();
    reg.register_param::<GuiEscapeCascadeLayer>();
    reg.register_param::<GuiSimDisplayToggle>();
}

define_step_param! {
    /// Pivot anchor mode for 2D sketch group transforms.
    pub enum SketchPivotMode {
        Origin => "origin",
        GroupCenter => "group-center",
        CustomPoint => "custom-point",
    }

    /// Single-fault 2D sketch group transform error cases.
    pub enum SketchTransformFault {
        EmptyLayer => "empty-layer",
        InvalidZeroScale => "invalid-zero-scale",
        ConflictingFitDimensions => "conflicting-fit-dimensions",
        InvalidFitDimension => "invalid-fit-dimension",
        ZeroExtentForFit => "zero-extent-for-fit",
        UnsupportedNonUniformScale => "unsupported-non-uniform-scale",
    }

    /// Extended DXF vector import fixtures covering INSERT blocks, layers, OCS, NURBS, units, and healing.
    pub enum DxfExtendedFixtureKind {
        RotatedInsertBlock => "rotated-insert-block",
        ArrayedInsertBlock => "arrayed-insert-block",
        NonUniformScaledInsert => "non-uniform-scaled-insert",
        SelectiveLayerFilter => "selective-layer-filter",
        MirroredOcsArc => "mirrored-ocs-arc",
        Over180DegArcAndNurbs => "over-180-deg-arc-and-nurbs",
        ImperialAndCmUnits => "imperial-and-cm-units",
        DuplicateAndOpenChainHeal => "duplicate-and-open-chain-heal",
    }

    /// Extended sketch typography and parametric primitive cases.
    pub enum SketchTypographyAndPrimitiveKind {
        KernedWeldedTtf => "kerned-welded-ttf",
        MirroredTtf => "mirrored-ttf",
        HersheySerifText => "hershey-serif-text",
        RoundedRectangleAndSlot => "rounded-rectangle-and-slot",
        InscribedAndCircumscribedPoly => "inscribed-and-circumscribed-poly",
    }

    /// STEP file length unit fixtures converted into canonical millimeters.
    pub enum StepLengthUnitFixture {
        Centimeters => "centimeters",
        Meters => "meters",
        Inches => "inches",
    }

    /// Rich B-Rep STEP topology models for multi-hole, spherical, and coaxial bore extraction.
    pub enum StepRichTopologyShape {
        MultiHoleConcavePlate => "multi-hole-concave-plate",
        SphericalFaceSolid => "spherical-face-solid",
        CoaxialSteppedBore => "coaxial-stepped-bore",
    }

    /// Synthesized STL 2.5D feature recognition fixtures.
    pub enum MeshFeatureExtendedKind {
        HorizontalCylindricalBore => "horizontal-cylindrical-bore",
        TangentFilletPocket => "tangent-fillet-pocket",
    }

    /// Extended CAD entity measurement target pairs.
    pub enum CadExtendedMeasurePair {
        SkewCylinders => "skew-cylinders",
        FaceToAxis => "face-to-axis",
        FaceToEdge => "face-to-edge",
        EdgeToEdge => "edge-to-edge",
        SketchPoint => "sketch-point",
    }

    /// Single-fault CAD measurement target resolution error cases.
    pub enum CadMeasureFaultKind {
        FaceNotFound => "face-not-found",
        FaceNotPlanar => "face-not-planar",
        FaceNotCylindrical => "face-not-cylindrical",
        EdgeNotFound => "edge-not-found",
        VertexOutOfRange => "vertex-out-of-range",
        UnresolvedSketchTarget => "unresolved-sketch-target",
    }

    /// Non-destructive CAD model orientation, scaling, mirror, and validation error modes.
    pub enum CadModelTransformMode {
        LayFlatToNegZ => "lay-flat-to-neg-z",
        AlignEdgeToX => "align-edge-to-x",
        FitAxisLength => "fit-axis-length",
        MirrorXAxis => "mirror-x-axis",
        InvalidZeroScale => "invalid-zero-scale",
    }

    /// Real-widget desktop GUI interactive viewport picking modes.
    pub enum GuiViewportPickScenario {
        StockAlignFace => "stock-align-face",
        StockAlignEdge => "stock-align-edge",
        WcsZAxis => "wcs-z-axis",
        WcsOriginFeature => "wcs-origin-feature",
        SketchHostFace => "sketch-host-face",
        KeepoutFaceToggle => "keepout-face-toggle",
        HoldingTabAnchor => "holding-tab-anchor",
        EmptyViewportMissClick => "empty-viewport-miss-click",
    }

    /// Global desktop keyboard shortcuts driven via real `egui::Event::Key` / `Event::Text`.
    pub enum GuiGlobalShortcutAction {
        CtrlKPalette => "ctrl-k-palette",
        CtrlCommaSettings => "ctrl-comma-settings",
        F1Cheatsheet => "f1-cheatsheet",
        QuestionWelcomeCheatsheet => "question-welcome-cheatsheet",
        CtrlTNewTab => "ctrl-t-new-tab",
        CtrlWCloseTab => "ctrl-w-close-tab",
        CtrlTabCycleTabs => "ctrl-tab-cycle-tabs",
        CtrlGGenerateDirty => "ctrl-g-generate-dirty",
    }

    /// Desktop viewport single-key hotkeys driven via real `egui::Event::Key`.
    #[allow(clippy::enum_variant_names)]
    pub enum GuiViewportHotkeyAction {
        KeyMMeasure => "key-m-measure",
        KeyPProjection => "key-p-projection",
        KeyFFitScene => "key-f-fit-scene",
        KeyGTranslateGizmo => "key-g-translate-gizmo",
        KeyRRotateGizmo => "key-r-rotate-gizmo",
    }

    /// Active desktop interaction layers unwound by pressing `Escape`.
    pub enum GuiEscapeCascadeLayer {
        SketchRubberband => "sketch-rubberband",
        ActivePickMode => "active-pick-mode",
        GizmoActiveDrag => "gizmo-active-drag",
        GizmoEnabled => "gizmo-enabled",
    }

    /// Simulation panel display toggles clicked via rendered `egui` checkboxes/buttons.
    pub enum GuiSimDisplayToggle {
        ShowSimulation => "show-simulation",
        RemainingStock => "remaining-stock",
        StockByOperation => "stock-by-operation",
        StockSurfaceFinish => "stock-surface-finish",
        ShowCutterAssembly => "show-cutter-assembly",
        TrailUpToCutter => "trail-up-to-cutter",
    }
}
