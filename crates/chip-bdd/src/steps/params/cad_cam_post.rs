//! Closed-set [`StepParam`] domain enums for CAD, Sketches, Tools, Materials, CAM, Project,
//! Validation, and Post-Processing BDD step templates.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ValidationOutcome>();
    reg.register_param::<EnableDisable>();
    reg.register_param::<ProfileKind>();
    reg.register_param::<ImportCadMeshAssetKind>();
    reg.register_param::<ImportVectorToolAssetKind>();
    reg.register_param::<MachinePowerTier>();
    reg.register_param::<SuppressionOutput>();
    reg.register_param::<PostRejectReason>();
    reg.register_param::<SketchAnchorFace>();
    reg.register_param::<ToolReachFinding>();
    reg.register_param::<MaterialMatchScope>();
    reg.register_param::<SpindleStallOutcome>();
    reg.register_param::<AdvisorHazardOutcome>();
    reg.register_param::<ThreadMillFault>();
    reg.register_param::<UncoveredMaterialScope>();
    reg.register_param::<StepRevisionChange>();
    reg.register_param::<OperationFlagStatus>();
    reg.register_param::<PostDialect>();
    reg.register_param::<RotaryUnwindChoice>();
    reg.register_param::<ThreadMillArcMode>();
    reg.register_param::<InchDrillMode>();
    reg.register_param::<InchDrillOutput>();
    reg.register_param::<TypographyStyle>();
    reg.register_param::<CadMeasurementMetric>();
    reg.register_param::<SketchPrimitiveKind>();
    reg.register_param::<SketchFitMode>();
    reg.register_param::<InvalidGroupScaleKind>();
    reg.register_param::<VectorParseErrorKind>();
    reg.register_param::<FusionArchiveFault>();
    reg.register_param::<FusionArchiveErrorKind>();
    reg.register_param::<SampleCategoryKind>();
    reg.register_param::<MeshEdgeAssetKind>();
    reg.register_param::<MeshErrorFixture>();
    reg.register_param::<HersheyFontChoice>();
    reg.register_param::<SketchSnapTarget>();
    reg.register_param::<SketchPickEntityKind>();
    reg.register_param::<VectorErrorFixture>();
    reg.register_param::<UndercutPresetKind>();
    reg.register_param::<ChipzUnpackFault>();
    reg.register_param::<ChipzPackFault>();
    reg.register_param::<StepSurfaceAssetKind>();
    reg.register_param::<CadPickFilter>();
    reg.register_param::<TopologyExpansionRule>();
    reg.register_param::<ExtendedCadMeasureMetric>();
    reg.register_param::<ModelTransformAction>();
    reg.register_param::<ProjectValidationFault>();
    reg.register_param::<MachineLimitViolation>();
    reg.register_param::<PortableBundleFault>();
    reg.register_param::<PortableBundleErrorKind>();
    reg.register_param::<InvalidProjectFileFault>();
    reg.register_param::<ProjectOpenErrorKind>();
    reg.register_param::<BackplotStockShape>();
    reg.register_param::<FixtureAssetValidationFault>();
    reg.register_param::<ValidationSeverityKind>();
    reg.register_param::<MeshImportErrorClass>();
    reg.register_param::<ExtendedMeshAssetKind>();
    reg.register_param::<MeshArchiveFault>();
    reg.register_param::<MeshArchiveErrorKind>();
    reg.register_param::<InvalidModelScaleKind>();
    reg.register_param::<EntityMeasureMetric>();
    reg.register_param::<InvalidStepFixture>();
    reg.register_param::<StepImportErrorClass>();
    reg.register_param::<CurvedStepKind>();
    reg.register_param::<ReloadWarningChange>();
    reg.register_param::<FeaturedStepTransformKind>();
    reg.register_param::<ExtendedGallerySample>();
    reg.register_param::<BuiltinUriFault>();
    reg.register_param::<PostArcEmissionMode>();
    reg.register_param::<PreambleDivergencePolicy>();
    reg.register_param::<AmbiguousProfileRefSurface>();
    reg.register_param::<ProfileRefBoundaryFault>();
    reg.register_param::<MissingExternalProfileKind>();
}

define_step_param! {
    /// Project validation diagnostic outcome asserted across validation scenarios.
    pub enum ValidationOutcome {
        ZeroErrors => "zero-errors",
        ValidationWarning => "validation-warning",
    }

    /// Binary feature toggle state (`disabled` vs `enabled`).
    pub enum EnableDisable {
        Disable => "disabled",
        Enable => "enabled",
    }

    /// Built-in read-only profile category (`machine` vs `post-processor`).
    pub enum ProfileKind {
        Machine => "machine",
        PostProcessor => "post-processor",
    }

    /// External 3D CAD (STEP) or triangle mesh (STL/OBJ/3MF) asset imported in import scenarios.
    pub enum ImportCadMeshAssetKind {
        StepModel => "step-model",
        MultiBodyStep => "multi-body-step",
        StepAssembly => "step-assembly",
        TriangleMeshInchOverride => "triangle-mesh-inch-override",
        ThreeMfNativeUnits => "3mf-native-units",
        ThreeMfMultiObject => "3mf-multi-object",
        ObjNgonMesh => "obj-ngon-mesh",
    }

    /// External 2D vector drawing (DXF/SVG) or tool library (Fusion 360) asset imported in scenarios.
    pub enum ImportVectorToolAssetKind {
        DxfInchOverride => "dxf-inch-override",
        SvgWithDpiScale => "svg-with-dpi-scale",
        DxfArcsSplinesBlocks => "dxf-arcs-splines-blocks",
        SvgNestedTransforms => "svg-nested-transforms",
        Fusion360ToolLibrary => "fusion-360-tool-library",
        Fusion360JsonLibrary => "fusion-360-json-library",
    }

    /// Machine spindle-power profile tier compared by the Machinability Advisor.
    pub enum MachinePowerTier {
        HigherPowerMill => "higher-power-mill",
        LowerPowerMachine => "lower-power-machine",
    }

    /// Downstream artifact from which a suppressed operation must be excluded.
    pub enum SuppressionOutput {
        GeneratedToolpaths => "generated-toolpaths",
        PostedGcode => "posted-gcode",
    }

    /// Unsafe or empty post-processing condition that must be rejected with a clear error.
    pub enum PostRejectReason {
        EmptySetup => "empty-setup",
        UnsafeInjectedControlChars => "unsafe-control-characters",
        ExtendedWcsUnsupported => "extended-wcs-unsupported",
    }

    /// Planar CAD face to which a 3D face-anchored 2D sketch is bound.
    pub enum SketchAnchorFace {
        TopPlanarFace => "top-planar-face",
        SidePlanarFacePerpendicularToSpindle => "side-planar-face-perpendicular-to-spindle",
    }

    /// Tool reach inspection finding asserted in reach-advisor scenarios.
    pub enum ToolReachFinding {
        ZeroIssues => "zero-reach-issues",
        CriticalStickoutError => "critical-stickout-error",
        FluteLengthWarning => "flute-length-warning",
        TightCornerWarning => "tight-corner-warning",
        TightCornersAndBlockedHole => "tight-corners-and-blocked-hole",
    }

    /// Material matching scope evaluated against starter tool library presets.
    pub enum MaterialMatchScope {
        ExactBuiltinMaterials => "exact-builtin-materials",
        RelatedAlloyFallback => "related-alloy-fallback",
    }

    /// Expected Machinability Advisor spindle-power stall outcome for a machine power tier.
    pub enum SpindleStallOutcome {
        FlagsCriticalStall => "flags-critical-spindle-stall",
        ReportsNoStall => "reports-no-spindle-stall",
    }

    /// Expected Machinability Advisor critical hazard finding outcome.
    pub enum AdvisorHazardOutcome {
        CriticalCuttingHazard => "critical-cutting-hazard",
        ZeroCriticalHazards => "zero-critical-hazards",
    }

    /// Injected helical thread milling fault verified in volumetric stock simulation.
    pub enum ThreadMillFault {
        UnDrilledPlungeIntoSolidStock => "un-drilled-plunge-into-solid-stock",
        OverDepthExceedingNeckReach => "over-depth-exceeding-neck-reach",
    }

    /// Workpiece material scope lacking an authored cutting preset on the assigned cutter.
    pub enum UncoveredMaterialScope {
        Target => "target",
        Active => "active",
    }

    /// Geometric revision introduced when reloading a STEP model for associative rebinding.
    pub enum StepRevisionChange {
        MovedBore => "moved-cylindrical-bore",
        RemovedBore => "removed-cylindrical-bore",
        ShiftedTopPlanarFaceHeight => "shifted-top-planar-face-height",
        ShiftedLoopEdge => "shifted-loop-edge",
        RemovedEdgeLoop => "removed-edge-loop",
        AmbiguousFaceRematch => "ambiguous-face-rematch",
    }

    /// Post-reload operation status flag asserted after associative STEP revision reload.
    pub enum OperationFlagStatus {
        OutOfDateNeedsRegen => "out-of-date-needs-regen",
        NeedsReselection => "needs-reselection",
    }

    /// Controller G-code dialect verified for probed-pin offset headers and opt-in probe macros.
    pub enum PostDialect {
        Grbl => "grbl",
        LinuxCnc => "linuxcnc",
        Carvera => "carvera",
        Carvera4Axis => "carvera-4-axis",
    }
}

impl PostDialect {
    /// Returns the built-in post-processor profile ID corresponding to this dialect.
    #[must_use]
    pub const fn profile_id(self) -> &'static str {
        match self {
            Self::Grbl => "grbl",
            Self::LinuxCnc => "linuxcnc",
            Self::Carvera => "carvera",
            Self::Carvera4Axis => "carvera_4axis",
        }
    }
}

define_step_param! {
    /// Explicit 4-axis rotary unwind mode configured on a rotary setup (`M9`).
    pub enum RotaryUnwindChoice {
        Continuous => "continuous",
        Modulo0To360 => "modulo-0-to-360",
        WrapShortestPath => "wrap-shortest-path",
    }
}

impl RotaryUnwindChoice {
    /// Maps this step parameter to the domain [`chip_cam::RotaryUnwindMode`].
    #[must_use]
    pub const fn to_unwind_mode(self) -> chip_cam::RotaryUnwindMode {
        match self {
            Self::Continuous => chip_cam::RotaryUnwindMode::ContinuousMultiTurn,
            Self::Modulo0To360 => chip_cam::RotaryUnwindMode::Modulo0To360,
            Self::WrapShortestPath => chip_cam::RotaryUnwindMode::WrapShortestPath,
        }
    }
}

define_step_param! {
    /// Thread milling post-processor helical arc emission mode.
    pub enum ThreadMillArcMode {
        NativeHelical => "native-helical",
        ArcSplitting => "arc-splitting",
    }

    /// Inch-unit peck-drilling post-processor cycle mode.
    pub enum InchDrillMode {
        Native => "native",
        Expanded => "expanded",
    }

    /// Expected inch-unit peck-drilling G-code emission behavior.
    pub enum InchDrillOutput {
        CannedCyclesAtScaledCoords => "canned-cycles-at-scaled-inch-coords",
        ExpandedLinearPeckMoves => "expanded-linear-peck-moves",
    }

    /// CAM typography geometry style placed into a 2D sketch.
    pub enum TypographyStyle {
        Outline => "outline",
        SingleLineEngraving => "single-line-engraving",
    }

    /// Geometric quantity reported by the CAD measurement tool.
    pub enum CadMeasurementMetric {
        BoreDiameter => "bore-diameter",
        BoreCenterSpacing => "bore-center-spacing",
        ParallelFaceGap => "parallel-face-gap",
        DihedralAngle => "dihedral-angle",
        EdgeLength => "edge-length",
        BoreToFace => "bore-to-face",
        MeshHitDistance => "mesh-hit-distance",
    }

    /// Parametric 2D sketch primitive authored in extended sketch authoring scenarios.
    pub enum SketchPrimitiveKind {
        Slot => "slot",
        RegularPolygon => "regular-polygon",
        ArcPolyline => "arc-polyline",
        LinearHoleGrid => "linear-hole-grid",
    }

    /// Overall dimension axis targeted when fitting a 2D drawing group while preserving aspect ratio.
    pub enum SketchFitMode {
        FitWidth => "fit-width",
        FitHeight => "fit-height",
    }

    /// Non-positive group scale factor kind rejected by 2D sketch group transforms.
    pub enum InvalidGroupScaleKind {
        ZeroScale => "zero-scale",
        NegativeScale => "negative-scale",
    }

    /// Format-specific 2D vector parse error expected when rejecting an invalid DXF or SVG file.
    pub enum VectorParseErrorKind {
        DxfParseError => "dxf-parse-error",
        SvgParseError => "svg-parse-error",
    }

    /// Single invalid Fusion 360 tool archive prepared on disk for negative import testing.
    pub enum FusionArchiveFault {
        MalformedArchive => "malformed-archive",
        PathTraversalArchive => "path-traversal-archive",
    }

    /// Concrete Fusion 360 tool archive rejection error class.
    pub enum FusionArchiveErrorKind {
        ArchiveParseError => "archive-parse-error",
        UnsafeArchivePathError => "unsafe-archive-path-error",
    }

    /// Built-in sample catalog family opened in sample-coverage scenarios (`H11`).
    pub enum SampleCategoryKind {
        Milling2d => "2d-milling",
        Surfacing3d => "3d-surfacing",
        Rotary4Axis => "4-axis-rotary",
        VcarveInlay => "vcarve-inlay",
        WorkholdingWizards => "workholding-wizards",
    }

    /// Triangle mesh format edge-case asset imported in `mesh_format_edge_cases.feature`.
    pub enum MeshEdgeAssetKind {
        AsciiStlBlock => "ascii-stl-block",
        BinaryStlSolidHeader => "binary-stl-solid-header",
        ObjUnitCommentRelative => "obj-unit-comment-relative",
        ThreeMfMirroredNestedAssembly => "3mf-mirrored-nested-assembly",
        MinimalThreeMfMeterFallback => "minimal-3mf-meter-fallback",
    }

    /// Single malformed or unsafe triangle mesh file tested in mesh rejection scenarios.
    pub enum MeshErrorFixture {
        TruncatedBinaryStl => "truncated-binary-stl",
        UnsafePath3mf => "unsafe-path-3mf",
        EmptyMeshFile => "empty-mesh-file",
        CorruptObjFaceIndex => "corrupt-obj-face-index",
        NonFiniteBinaryStl => "non-finite-binary-stl",
        MalformedAsciiStlVertex => "malformed-ascii-stl-vertex",
        InvalidAsciiStlFloat => "invalid-ascii-stl-float",
        NonFiniteAsciiStlVertex => "non-finite-ascii-stl-vertex",
        EmptyAsciiStlFacets => "empty-ascii-stl-facets",
        MalformedObjVertex => "malformed-obj-vertex",
        NonFiniteObjVertex => "non-finite-obj-vertex",
        UnsupportedMeshExtension => "unsupported-mesh-extension",
        Corrupt3mfZip => "corrupt-3mf-zip",
        MissingModel3mf => "missing-model-3mf",
        Invalid3mfTransform => "invalid-3mf-transform",
        CyclicComponent3mf => "cyclic-component-3mf",
        Missing3mfObjectRef => "missing-3mf-object-ref",
        OutOfBounds3mfTriangle => "out-of-bounds-3mf-triangle",
        EmptyTriangles3mf => "empty-triangles-3mf",
        Malformed3mfVertexXml => "malformed-3mf-vertex-xml",
        Invalid3mfVertexFloat => "invalid-3mf-vertex-float",
        NonFinite3mfVertex => "non-finite-3mf-vertex",
        Missing3mfTriangleAttr => "missing-3mf-triangle-attr",
        Invalid3mfTriangleIndex => "invalid-3mf-triangle-index",
        Missing3mfObjectId => "missing-3mf-object-id",
        Invalid3mfObjectId => "invalid-3mf-object-id",
        NonUtf83mfModel => "non-utf8-3mf-model",
        BackslashUnsafe3mf => "backslash-unsafe-3mf",
    }

    /// Built-in single-line Hershey engraving font family (`chip_sketch::HersheyFontKind`).
    pub enum HersheyFontChoice {
        SimplexSans => "simplex-sans",
        DuplexRoman => "duplex-roman",
        Monospace => "monospace",
        Script => "script",
    }
}

impl HersheyFontChoice {
    /// Maps this step token to [`chip_sketch::HersheyFontKind`].
    #[must_use]
    pub const fn to_font_kind(self) -> chip_sketch::HersheyFontKind {
        match self {
            Self::SimplexSans => chip_sketch::HersheyFontKind::SimplexSans,
            Self::DuplexRoman => chip_sketch::HersheyFontKind::DuplexRoman,
            Self::Monospace => chip_sketch::HersheyFontKind::Mono,
            Self::Script => chip_sketch::HersheyFontKind::Script,
        }
    }
}

define_step_param! {
    /// 2D sketch snapping geometric target exercised by `snap_sketch_point_2d`.
    pub enum SketchSnapTarget {
        Grid => "grid",
        Origin => "origin",
        Endpoint => "endpoint",
        Midpoint => "midpoint",
        Center => "center",
        Quadrant => "quadrant",
    }

    /// 2D sketch entity kind targeted during interactive 2D sketch picking.
    pub enum SketchPickEntityKind {
        Line => "line",
        Arc => "arc",
        Circle => "circle",
        Rectangle => "rectangle",
        Text => "text",
    }

    /// Single empty or malformed 2D vector drawing fixture rejected during import.
    pub enum VectorErrorFixture {
        MalformedDxfFile => "malformed-dxf-file",
        MalformedSvgFile => "malformed-svg-file",
        EmptyDxfFile => "empty-dxf-file",
        MalformedSvgXml => "malformed-svg-xml",
    }

    /// Standard metric groove preset family applied to a slot-undercut operation.
    pub enum UndercutPresetKind {
        StandardMetricTSlot => "standard-metric-t-slot",
        StandardMetricKeyway => "standard-metric-keyway",
    }

    /// Single invalid portable `.chipz` archive fault rejected during bundle unpacking (`M2`).
    pub enum ChipzUnpackFault {
        OversizedArchive => "chipz-oversized-archive",
        MissingManifest => "chipz-missing-manifest",
        ChecksumMismatch => "chipz-checksum-mismatch",
    }

    /// Single unsafe or incomplete project fault rejected during `.chipz` bundle packing (`M2`).
    pub enum ChipzPackFault {
        ExternalAsset => "chipz-external-asset",
        MissingModel => "chipz-missing-model",
    }

    /// Curved surface, multi-hole planar, stepped holed cylinder, and nested assembly STEP assets (`p45-m3`).
    pub enum StepSurfaceAssetKind {
        FreeformCurvedStep => "freeform-curved-step",
        SphericalDomeStep => "spherical-dome-step",
        MultiHolePlateStep => "multi-hole-plate-step",
        NestedTransformedStepAssembly => "nested-transformed-step-assembly",
        SteppedHoledCylinderStep => "stepped-holed-cylinder-step",
        HighKnotBsplineStep => "high-knot-bspline-step",
    }

    /// Filtered 3D viewport picking mode corresponding to [`chip_cad::PickFilter`].
    pub enum CadPickFilter {
        FacesOnly => "faces-only",
        EdgesOnly => "edges-only",
        EdgeLoops => "edge-loops",
        CylindricalHolesOnly => "cylindrical-holes-only",
    }
}

impl CadPickFilter {
    /// Converts this step token into [`chip_cad::PickFilter`].
    #[must_use]
    pub const fn to_pick_filter(self) -> chip_cad::PickFilter {
        match self {
            Self::FacesOnly => chip_cad::PickFilter::FacesOnly,
            Self::EdgesOnly => chip_cad::PickFilter::EdgesOnly,
            Self::EdgeLoops => chip_cad::PickFilter::EdgeLoops,
            Self::CylindricalHolesOnly => chip_cad::PickFilter::CylindricalHolesOnly,
        }
    }
}

define_step_param! {
    /// Connected-feature selection expansion rule in [`chip_cad::topology`].
    pub enum TopologyExpansionRule {
        OpenEdgeChain => "open-edge-chain",
        CoplanarFaces => "coplanar-faces",
        MatchingDiameterHoles => "matching-diameter-holes",
        CoaxialBores => "coaxial-bores",
    }

    /// Extended two-entity measurement metric verified alongside copyable readout (`p45-m3`).
    pub enum ExtendedCadMeasureMetric {
        VertexToVertexDistance => "vertex-to-vertex-distance",
        PointToPlaneDistance => "point-to-plane-distance",
        CoaxialBoreAlignment => "coaxial-bore-alignment",
    }

    /// Non-destructive orientation or reflection preset applied to a CAD model (`p45-m3`).
    pub enum ModelTransformAction {
        ConvertYUpToZUp => "convert-y-up-to-z-up",
        MirrorAcrossYzPlane => "mirror-across-yz-plane",
    }

    /// Individual invalid project configuration rule verified by project validation (`p45-m3`).
    pub enum ProjectValidationFault {
        MissingToolReference => "missing-tool-reference",
        ZeroSpindleSpeed => "zero-spindle-speed",
        ExcludedTargetBody => "excluded-target-body",
        RotaryOpOn3AxisMachine => "rotary-op-on-3-axis-machine",
    }

    /// Single-fault machine-limit violation verified independently by project validation.
    pub enum MachineLimitViolation {
        SpindleRpmExceedsMax => "spindle-rpm-exceeds-max",
        FeedrateExceedsMax => "feedrate-exceeds-max",
        RotaryOpOn3AxisMachine => "rotary-op-on-3-axis-machine",
        ZeroRotaryClearance => "zero-rotary-clearance",
    }

    /// Single-fault `.chipz` archive fixture kind.
    pub enum PortableBundleFault {
        CorruptedChipzBundle => "corrupted-chipz-bundle",
        PathTraversalChipzBundle => "path-traversal-chipz-bundle",
    }

    /// Concrete unpack error class asserted for malformed or unsafe `.chipz` bundles.
    pub enum PortableBundleErrorKind {
        ArchiveCorrupt => "archive-corrupt",
        UnsafeArchivePath => "unsafe-archive-path",
    }

    /// Single-fault `.chip.toml` project file fixture kind.
    pub enum InvalidProjectFileFault {
        CorruptedProjectToml => "corrupted-project-toml",
        UnsupportedFutureSchema => "unsupported-future-schema",
    }

    /// Concrete project-open error class asserted for invalid `.chip.toml` files.
    pub enum ProjectOpenErrorKind {
        TomlParseError => "toml-parse-error",
        UnsupportedSchemaVersion => "unsupported-schema-version",
    }

    /// Explicit stock shape bound to standalone G-code backplot.
    pub enum BackplotStockShape {
        ExplicitBox => "explicit-box",
        ExplicitCylinder => "explicit-cylinder",
    }

    /// Single-fault workholding fixture or project asset validation fault.
    pub enum FixtureAssetValidationFault {
        InvalidVBlock => "invalid-v-block",
        InvalidParallels => "invalid-parallels",
        Invalid123Block => "invalid-1-2-3-block",
        MissingImportedFixture => "missing-imported-fixture",
        NegativeSharedKeepout => "negative-shared-keepout",
        UnregisteredSketchAsset => "unregistered-sketch-asset",
    }

    /// Validation diagnostic severity asserted in single-fault validation outlines.
    pub enum ValidationSeverityKind {
        Error => "error",
        Warning => "warning",
    }

    /// Concrete error class returned when rejecting an invalid STL, OBJ, or 3MF mesh fixture.
    pub enum MeshImportErrorClass {
        MeshParseError => "mesh-parse-error",
        UnsafeArchivePath => "unsafe-archive-path",
        ArchiveTooLarge => "archive-too-large",
        EmptyInput => "empty-input",
        UnsupportedMeshFormat => "unsupported-mesh-format",
    }

    /// Extended 3MF/OBJ mesh format asset kind.
    pub enum ExtendedMeshAssetKind {
        ThreeMfNativeUnits => "3mf-native-units",
        ThreeMfMultiObject => "3mf-multi-object",
        ObjNgonMesh => "obj-ngon-mesh",
    }

    /// Malformed or path-traversal triangle mesh archive fixture kind.
    pub enum MeshArchiveFault {
        CorruptMeshArchive => "corrupt-mesh-archive",
        PathTraversalMeshArchive => "path-traversal-mesh-archive",
    }

    /// Concrete rejection error class for corrupt or path-traversal triangle mesh archives.
    pub enum MeshArchiveErrorKind {
        ArchiveParseError => "archive-parse-error",
        UnsafeArchivePathError => "unsafe-archive-path-error",
    }

    /// Invalid non-positive model scale factor category.
    pub enum InvalidModelScaleKind {
        ZeroScale => "zero-scale",
        NegativeScale => "negative-scale",
    }

    /// Extended single-target entity measurement metric (`edge-length`, `bore-to-face`, `mesh-hit-distance`).
    pub enum EntityMeasureMetric {
        EdgeLength => "edge-length",
        BoreToFace => "bore-to-face",
        MeshHitDistance => "mesh-hit-distance",
    }

    /// Invalid STEP file fixture kind.
    pub enum InvalidStepFixture {
        EmptyStepFile => "empty-step-file",
        MalformedStepFile => "malformed-step-file",
    }

    /// Concrete STEP import rejection error class.
    pub enum StepImportErrorClass {
        EmptyInput => "empty-input",
        StepParseError => "step-parse-error",
    }

    /// Curved STEP surface asset kind (`freeform-curved-step` vs `spherical-dome-step`).
    pub enum CurvedStepKind {
        FreeformCurvedStep => "freeform-curved-step",
        SphericalDomeStep => "spherical-dome-step",
    }

    /// Associative STEP reload warning change (`removed-edge-loop` vs `ambiguous-face-rematch`).
    pub enum ReloadWarningChange {
        RemovedEdgeLoop => "removed-edge-loop",
        AmbiguousFaceRematch => "ambiguous-face-rematch",
    }

    /// Featured STEP plate transform kind (`fit-axis-scale`, `non-uniform-scale`, `yz-mirror`).
    pub enum FeaturedStepTransformKind {
        FitAxisScale => "fit-axis-scale",
        NonUniformScale => "non-uniform-scale",
        YzMirror => "yz-mirror",
    }

    /// Extended Welcome Gallery built-in sample project exercised for validation and toolpath generation.
    pub enum ExtendedGallerySample {
        SheetNestingSharedTabs => "sheet-nesting-shared-tabs",
        MirroredPairBrackets => "mirrored-pair-brackets",
        BatchRectangularArray => "batch-rectangular-array",
        PolarRadialArray => "polar-radial-array",
        VerticalWallBarRounding => "vertical-wall-bar-rounding",
        StlPrismatic25d => "stl-prismatic-25d",
        MultiFeatureBracketTilted => "multi-feature-bracket-tilted",
    }

    /// Malformed, traversal, multi-segment, or unregistered `builtin://sample/...` URI security fault.
    pub enum BuiltinUriFault {
        Malformed => "malformed-builtin-uri",
        PathTraversal => "path-traversal-builtin-uri",
        MultiSlash => "multi-slash-builtin-uri",
        UnregisteredSample => "unregistered-builtin-sample-uri",
    }

    /// Post-processor circular and helical arc emission mode.
    pub enum PostArcEmissionMode {
        AbsoluteIjkG901 => "absolute-ijk-g90-1",
        RadiusRFormat => "radius-r-format",
        LinearizedChordsNoArcs => "linearized-chords-no-arcs",
        PlanarArcsNoHelix => "planar-arcs-no-helix",
    }

    /// Divergence resolution policy when switching a custom machine's default post-processor.
    pub enum PreambleDivergencePolicy {
        Keep => "keep",
        Overwrite => "overwrite",
    }

    /// Surface where specifying both a preset ID and an external profile file must be rejected.
    pub enum AmbiguousProfileRefSurface {
        ProjectMachineToml => "project-machine-toml",
        SetupPostToml => "setup-post-toml",
        MachineDefaultPostToml => "machine-default-post-toml",
        MachineRotaryPostToml => "machine-rotary-post-toml",
        CliMutuallyExclusive => "cli-mutually-exclusive",
        McpMutuallyExclusive => "mcp-mutually-exclusive",
    }

    /// Invalid profile reference fault crossing the preset ID vs file path boundary.
    pub enum ProfileRefBoundaryFault {
        PathInPresetId => "path-in-preset-id",
        WrongExtensionInPostFile => "wrong-extension-in-post-file",
        WrongExtensionInMachineFile => "wrong-extension-in-machine-file",
        ParentTraversalInFileRef => "parent-traversal-in-file-ref",
    }

    /// Kind of external profile file that is missing on disk.
    pub enum MissingExternalProfileKind {
        MachineFile => "machine-file",
        PostFile => "post-file",
    }
}
