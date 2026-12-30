//! Closed-set [`StepParam`] domain enums for triangle-mesh codec syntax & archive safety,
//! extended G-code dialects & diagnostics, simulation timeline playback, shaped-cutter finish
//! heatmaps, oriented/cylindrical stock geometries, full-matrix stock caliper probes, and
//! stock preview shading modes.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<MeshSyntaxFixtureKind>();
    reg.register_param::<TextMeshSyntaxFault>();
    reg.register_param::<MeshBinaryAndBoundsFault>();
    reg.register_param::<ThreeMfArchiveSafetyFault>();
    reg.register_param::<GcodeArcDiagnosticFault>();
    reg.register_param::<GcodeCannedCycleFault>();
    reg.register_param::<GcodeLexerFault>();
    reg.register_param::<GcodeExtendedProgramKind>();
    reg.register_param::<GcodeHeaderAndPlaneProgram>();
    reg.register_param::<GcodeExtendedFault>();
    reg.register_param::<GcodeModalFault>();
    reg.register_param::<SimPlaybackActionKind>();
    reg.register_param::<FinishHeatmapCutterKind>();
    reg.register_param::<StockGeometryBlankKind>();
    reg.register_param::<StockCaliperMatrixProbe>();
    reg.register_param::<StockCaliperMatrixFault>();
    reg.register_param::<StockPreviewShadingKind>();
}

define_step_param! {
    /// Positive mesh codec syntax variant fixture (`OBJ`, `ASCII STL`, `Binary STL`, `3MF`).
    pub enum MeshSyntaxFixtureKind {
        ObjBomNamedCm => "obj-bom-named-cm",
        AsciiStlUnnamedQuad => "ascii-stl-unnamed-quad",
        SolidPrefixedBinaryStl => "solid-prefixed-binary-stl",
        ThreeMfCustomRelsNamespaced => "threemf-custom-rels-namespaced",
    }

    /// Single-fault text mesh (`OBJ` / `ASCII STL`) syntax or encoding defect.
    pub enum TextMeshSyntaxFault {
        ObjInvalidUtf8 => "obj-invalid-utf8",
        ObjInvalidVertexY => "obj-invalid-vertex-y",
        ObjInvalidVertexZ => "obj-invalid-vertex-z",
        ObjNonIntegerFaceIndex => "obj-non-integer-face-index",
        ObjZeroFaceIndex => "obj-zero-face-index",
        ObjFacelessVertices => "obj-faceless-vertices",
        AsciiStlNonUtf8 => "ascii-stl-non-utf8",
        AsciiStlInvalidYFloat => "ascii-stl-invalid-y-float",
    }

    /// Single-fault binary STL, empty-file, non-finite vertex, or 3MF matrix length defect.
    pub enum MeshBinaryAndBoundsFault {
        EmptyStl => "empty-stl",
        TruncatedBinaryStlHeader => "truncated-binary-stl-header",
        TruncatedBinaryStlBody => "truncated-binary-stl-body",
        NanBinaryStlVertex => "nan-binary-stl-vertex",
        NanAsciiStlVertex => "nan-ascii-stl-vertex",
        EmptyObj => "empty-obj",
        NanObjVertex => "nan-obj-vertex",
        ThreeMfBadTransformCount => "threemf-bad-transform-count",
    }

    /// Single-fault hostile or malformed `3MF` archive safety defect.
    pub enum ThreeMfArchiveSafetyFault {
        ZipBombSize => "threemf-zip-bomb-size",
        DagTriangleCap => "threemf-dag-triangle-cap",
        AbsoluteEntryPath => "threemf-absolute-entry-path",
        CurDirEntryPath => "threemf-curdir-entry-path",
        BrokenComponentRef => "threemf-broken-component-ref",
        MissingComponentObjectId => "threemf-missing-component-objectid",
        InvalidTransformFloat => "threemf-invalid-transform-float",
        InvalidItemObjectId => "threemf-invalid-item-objectid",
    }

    /// Single-fault G-code arc error or safety warning case.
    pub enum GcodeArcDiagnosticFault {
        ConflictingRAndIjk => "conflicting-r-and-ijk",
        MissingRAndIjk => "missing-r-and-ijk",
        ZeroArcRadius => "zero-arc-radius",
        RadiusMismatchError => "radius-mismatch-error",
        RadiusMismatchWarning => "radius-mismatch-warning",
        HugeRWraparoundWarning => "huge-r-wraparound-warning",
        ImplicitFullCircleWarn => "implicit-full-circle-warn",
        InvalidPTurns => "invalid-p-turns",
    }

    /// Single-fault G-code canned drilling cycle error case.
    pub enum GcodeCannedCycleFault {
        MissingZDepth => "missing-z-depth",
        MissingRPlane => "missing-r-plane",
        InvalidLRepeat => "invalid-l-repeat",
        ExcessiveLRepeat => "excessive-l-repeat",
        ExcessivePeckCount => "excessive-peck-count",
        NegativeG82Dwell => "negative-g82-dwell",
        CannedCycleInG93 => "canned-cycle-in-g93",
        CannedCycleZeroFeed => "canned-cycle-zero-feed",
    }

    /// Single-fault G-code lexer or macro/subroutine error case.
    pub enum GcodeLexerFault {
        MacroVariable => "macro-variable",
        BracketExpression => "bracket-expression",
        NamedOsub => "named-osub",
        NumericOsub => "numeric-osub",
        UnexpectedChar => "unexpected-char",
        MissingWordValue => "missing-word-value",
        TrailingSignNoDigits => "trailing-sign-no-digits",
        SignedNonFinite => "signed-non-finite",
    }

    /// Positive extended G-code dialect, header, or modal feature program.
    pub enum GcodeExtendedProgramKind {
        ExtendedCannedCycles => "extended-canned-cycles",
        TapeAndNestedComments => "tape-and-nested-comments",
        StandaloneToolSpecHeader => "standalone-tool-spec-header",
        FusionStockAndTaper => "fusion-stock-and-taper",
        BAxisRotaryHeader => "b-axis-rotary-header",
        CAxisRotaryHeader => "c-axis-rotary-header",
        ExtendedModalCodes => "extended-modal-codes",
    }

    /// Positive G-code program exercising ChipCutter headers, XZ/YZ planes, canned-cycle cancels,
    /// and block-delete/line-number syntax.
    pub enum GcodeHeaderAndPlaneProgram {
        ChipcutterFullHeader => "chipcutter-full-header",
        ChipcutterInchBoxHeader => "chipcutter-inch-box-header",
        XzAndYzPlaneArcs => "xz-and-yz-plane-arcs",
        CannedCycleMotionCancel => "canned-cycle-motion-cancel",
        BlockDeleteAndLineNumbers => "block-delete-and-line-numbers",
    }

    /// Single-fault extended G-code arc clamp, multi-turn P-word, or G/M code normalization fault.
    pub enum GcodeExtendedFault {
        ZeroRRadius => "zero-r-radius",
        ShortRClampWarning => "short-r-clamp-warning",
        FractionalPTurns => "fractional-p-turns",
        ExcessivePTurns => "excessive-p-turns",
        InvalidGmDecimal => "invalid-gm-decimal",
        OutOfRangeGmCode => "out-of-range-gm-code",
    }

    /// Single-fault G-code modal feedrate, comment, or unrecognized code diagnostic.
    pub enum GcodeModalFault {
        G93MissingF => "g93-missing-f",
        G93ZeroF => "g93-zero-f",
        NegativeFeedrate => "negative-feedrate",
        StrayCloseParen => "stray-close-paren",
        UnknownMCode => "unknown-m-code",
        UnknownWordChar => "unknown-word-char",
    }

    /// Interactive simulation timeline playback or checkpoint-restore action.
    pub enum SimPlaybackActionKind {
        ScrubToolChangeLift => "scrub-tool-change-lift",
        ScrubToolChangeLower => "scrub-tool-change-lower",
        ScrubDwell => "scrub-dwell",
        StepForward => "step-forward",
        StepBackward => "step-backward",
        JumpNextOperation => "jump-next-operation",
        RestoreEarlierCheckpoint => "restore-earlier-checkpoint",
        GpuLruCheckpointScrub => "gpu-lru-checkpoint-scrub",
    }

    /// Specialty cutter shape verified under surface finish-estimate heatmap analysis.
    pub enum FinishHeatmapCutterKind {
        TaperedBall => "tapered-ball",
        BullNose => "bull-nose",
        Lollipop => "lollipop",
        Chamfer => "chamfer",
    }

    /// Oriented or axis-aligned cylindrical/box raw stock blank geometry.
    pub enum StockGeometryBlankKind {
        OrientedBox => "oriented-box",
        OrientedCylinder => "oriented-cylinder",
        CylinderX => "cylinder-x",
        CylinderY => "cylinder-y",
        CylinderZ => "cylinder-z",
    }

    /// Positive or clean-miss stock caliper probe in the multi-engine caliper matrix.
    pub enum StockCaliperMatrixProbe {
        PointHit => "point-hit",
        PointMiss => "point-miss",
        ObliqueRayHit => "oblique-ray-hit",
        RotaryRayHit => "rotary-ray-hit",
        GrooveHit => "groove-hit",
        XAxisRayHit => "x-axis-ray-hit",
        YAxisRayHit => "y-axis-ray-hit",
        RayMiss => "ray-miss",
    }

    /// Invalid or engine-unsupported stock caliper probe rejection case.
    pub enum StockCaliperMatrixFault {
        GrooveOnCylindrical => "groove-on-cylindrical",
        RotaryZonesOnHeightfield => "rotary-zones-on-heightfield",
        RotaryZonesOnTridexel => "rotary-zones-on-tridexel",
        GrooveZeroLength => "groove-zero-length",
        GrooveMissStock => "groove-miss-stock",
        RotaryZonesEmpty => "rotary-zones-empty",
        RotaryZonesInverted => "rotary-zones-inverted",
    }

    /// Stock visual preview shading mode verified across all three simulation engines.
    pub enum StockPreviewShadingKind {
        Metallic => "metallic",
        ErrorHeatmap => "error-heatmap",
        SmoothPreview => "smooth-preview",
        FinishHeatmap => "finish-heatmap",
    }
}
