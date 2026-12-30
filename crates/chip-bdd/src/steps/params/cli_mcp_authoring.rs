//! Closed-set `StepParam` domain enums for MCP authoring/measurement/presets/setup-mode
//! scenarios and CLI human terminal reports, presets, operation controls, and flag options.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<McpFaceOriginMode>();
    reg.register_param::<McpSketchEntityMutation>();
    reg.register_param::<McpSketchLayerMutation>();
    reg.register_param::<McpSketchFaultKind>();
    reg.register_param::<McpCadMeasureTarget>();
    reg.register_param::<McpCadInspectTarget>();
    reg.register_param::<McpCatalogResourceUri>();
    reg.register_param::<McpSelectionEditMode>();
    reg.register_param::<McpSelectionTargetMode>();
    reg.register_param::<McpRestSourceMode>();
    reg.register_param::<McpSetupModeKind>();
    reg.register_param::<McpFixtureUpdateKind>();
    reg.register_param::<CliHumanProjectReportCmd>();
    reg.register_param::<CliHumanProfileReportCmd>();
    reg.register_param::<CliHumanToolReportCmd>();
    reg.register_param::<CliHumanSetupSketchReportCmd>();
    reg.register_param::<CliHumanOpCamReportCmd>();
    reg.register_param::<CliMeasureDisplayUnit>();
    reg.register_param::<CliPresetLibraryScope>();
    reg.register_param::<CliInvalidPresetFault>();
    reg.register_param::<CliOpEditFlagKind>();
    reg.register_param::<CliInspectExpandMode>();
    reg.register_param::<CliSpecialtyCutterKind>();
    reg.register_param::<CliSpecialtyEditKind>();
    reg.register_param::<CliWorkholdingFlagOption>();
    reg.register_param::<CliSketchCreationOption>();
}

define_step_param! {
    /// Planar-face 3D sketch origin placement mode configured via MCP `sketch_manage`.
    pub enum McpFaceOriginMode {
        FaceCentroid => "face-centroid",
        SetupWcsProjected => "setup-wcs-projected",
    }

    /// Single-action sketch entity mutation exercised via MCP `sketch_manage`.
    pub enum McpSketchEntityMutation {
        Add => "add",
        Update => "update",
        Duplicate => "duplicate",
        Reorder => "reorder",
    }

    /// Single-action sketch layer lifecycle mutation exercised via MCP `sketch_manage`.
    pub enum McpSketchLayerMutation {
        Duplicate => "duplicate",
        Reorder => "reorder",
        Update => "update",
    }

    /// Single-fault invalid sketch authoring target rejected by MCP `sketch_manage`.
    pub enum McpSketchFaultKind {
        OutOfRangeEntityIndex => "out-of-range-entity-index",
        OutOfRangeSketchIndex => "out-of-range-sketch-index",
        InvalidHostFaceId => "invalid-host-face-id",
    }

    /// CAD geometry measurement target mode exercised via MCP `measure`.
    pub enum McpCadMeasureTarget {
        Edge => "edge",
        Edges => "edges",
        Vertex => "vertex",
        Vertices => "vertices",
        MeshPoint => "mesh-point",
        SketchPair => "sketch-pair",
    }

    /// External 2D/3D CAD file or project model ID inspected via MCP `cad_inspect`.
    pub enum McpCadInspectTarget {
        Dxf => "dxf",
        Svg => "svg",
        Stl => "stl",
        ProjectModelId => "project-model-id",
    }

    /// Static MCP catalog resource URI queried via `resources/read`.
    pub enum McpCatalogResourceUri {
        Machines => "machines",
        Materials => "materials",
        GlobalTools => "global-tools",
    }

    /// Face selection merge mode exercised via MCP `op_select`.
    pub enum McpSelectionEditMode {
        Append => "append",
        Toggle => "toggle",
    }

    /// Selection target category exercised via MCP `op_select`.
    pub enum McpSelectionTargetMode {
        LocalAvoid => "local-avoid",
        Machining => "machining",
    }

    /// Rest-machining source mode exercised via MCP `op_edit`.
    pub enum McpRestSourceMode {
        Preceding => "preceding",
        ReferenceTool => "reference-tool",
    }

    /// Setup stock or 4th-axis rotary mode exercised via MCP setup configuration tools.
    pub enum McpSetupModeKind {
        RelativeBox => "relative-box",
        Indexed3Plus1 => "indexed-3plus1",
        FixedBox => "fixed-box",
        RelativeCylinder => "relative-cylinder",
    }

    /// Workholding fixture kind updated via MCP `workholding_add(action="update")`.
    pub enum McpFixtureUpdateKind {
        Clamp => "clamp",
        Spoilboard => "spoilboard",
        BoxKeepOut => "box-keepout",
        CylinderKeepOut => "cylinder-keepout",
        FixturePlate => "fixture-plate",
        RotaryModule => "rotary-module",
    }

    /// Human-readable CLI project and model report subcommand (without `--json`).
    pub enum CliHumanProjectReportCmd {
        ProjectInfo => "project-info",
        ModelList => "model-list",
        ModelReload => "model-reload",
        BundlePack => "bundle-pack",
        BundleUnpack => "bundle-unpack",
        ModelTransform => "model-transform",
        SetupPoseTransform => "setup-pose-transform",
    }

    /// Human-readable CLI machine and post profile report subcommand (without `--json`).
    pub enum CliHumanProfileReportCmd {
        MachinesList => "machines-list",
        MachinesInspect => "machines-inspect",
        PostsList => "posts-list",
        PostsInspect => "posts-inspect",
    }

    /// Human-readable CLI tool library report subcommand (without `--json`).
    pub enum CliHumanToolReportCmd {
        List => "tools-list",
        Inspect => "tools-inspect",
        Calc => "tools-calc",
        Match => "tools-match",
        Add => "tools-add",
        Remove => "tools-remove",
    }

    /// Human-readable CLI setup, workholding, keep-out, and sketch report subcommand.
    pub enum CliHumanSetupSketchReportCmd {
        SetupList => "setup-list",
        WorkholdingList => "workholding-list",
        KeepoutList => "keepout-list",
        SketchList => "sketch-list",
        SketchInspect => "sketch-inspect",
        SketchExtract => "sketch-extract",
    }

    /// Human-readable CLI operation, reach, advisor, build, and extended measure report subcommand.
    pub enum CliHumanOpCamReportCmd {
        OpList => "op-list",
        OpInspectToolpath => "op-inspect-toolpath",
        Reach => "reach",
        AdvisorCheck => "advisor-check",
        Build => "build",
        MeasureClearances => "measure-clearances",
        MeasureStockCaliper => "measure-stock-caliper",
        MeasureSketchPair => "measure-sketch-pair",
    }

    /// Display unit passed to `chipcutter measure --units`.
    pub enum CliMeasureDisplayUnit {
        Mm => "mm",
        Inch => "in",
    }

    /// Target tool library scope for `chipcutter tools preset` subcommands.
    pub enum CliPresetLibraryScope {
        Project => "project",
        Global => "global",
    }

    /// Single-fault invalid input rejected by `chipcutter tools preset`.
    pub enum CliInvalidPresetFault {
        MissingMaterial => "missing-material",
        InvalidFeedOrSpeed => "invalid-feed-or-speed",
        UnknownPresetId => "unknown-preset-id",
    }

    /// Flag group exercised via `chipcutter op edit`.
    pub enum CliOpEditFlagKind {
        RestSource => "rest-source",
        MachiningBoundary => "machining-boundary",
        FeedOptimization => "feed-optimization",
    }

    /// Topology expansion preview mode passed to `chipcutter inspect --expand`.
    pub enum CliInspectExpandMode {
        Coplanar => "coplanar",
        TangentChain => "tangent-chain",
        CoaxialHoles => "coaxial-holes",
        PocketWalls => "pocket-walls",
        All => "all",
    }

    /// Specialty cutter geometry class created via `chipcutter tools add --type`.
    pub enum CliSpecialtyCutterKind {
        Ball => "ball",
        BullNose => "bull-nose",
        Chamfer => "chamfer",
        Lollipop => "lollipop",
        Dovetail => "dovetail",
        SlotMill => "slot-mill",
        ThreadMill => "thread-mill",
        TaperedBall => "tapered-ball",
    }

    /// Specialty cutter geometry class updated via `chipcutter tools edit`.
    pub enum CliSpecialtyEditKind {
        Ball => "ball",
        BullNose => "bull-nose",
        Chamfer => "chamfer",
        TaperedBall => "tapered-ball",
    }

    /// Specialized workholding geometry or omission flag exercised via CLI.
    pub enum CliWorkholdingFlagOption {
        NoBasePlate => "no-base-plate",
        NoSpoilboard => "no-spoilboard",
        JawThickness => "jaw-thickness",
        ChuckEnd => "chuck-end",
    }

    /// Specialized sketch creation or edit option exercised via CLI `sketch` subcommands.
    pub enum CliSketchCreationOption {
        FaceAnchor => "face-anchor",
        Polyline => "polyline",
        Text => "text",
        EditFaceAnchor => "edit-face-anchor",
    }
}
