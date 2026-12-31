//! Pure-data scenario state slots for Tier 3 high-ROI core and desktop GUI behavioral suites.

use chip_cam::MachinabilityFix;
use chip_machines::MachineDefinition;
use chip_project::ProjectDocument;
use chip_sketch::SketchLayer;
use chip_tools::{Tool, ToolLibrary};

use crate::{
    driver::{
        BackplotRunObservation,
        tier3_types::{
            AdvisorFixObservation, CadExtendedObs, CamEngineeringObs, DrillMachinabilityObs,
            ExtendedStrategyObs, FusionAndCaliperObs, GuiInteractiveObs, LibraryDriftObs,
            MaterialAndThreadObs, SingleFaultValidationObs, SketchExtendedObs,
            SubstratePhysicsComparison, ToolValidationAndConvertObs,
        },
    },
    steps::params::{
        AdvisorFixKind, BackplotHeaderStockMode, BackplotSpecialtyCutter, BackplotStandardCutter,
        CadExtendedMeasurePair, CadMeasureFaultKind, CadModelTransformMode, CamFeedRotaryStockMode,
        CoreToolValidationFault, CutterConversionTarget, DxfExtendedFixtureKind,
        ExtendedStrategyMode, FusionImportVariant, GuiEscapeCascadeLayer, GuiGlobalShortcutAction,
        GuiSimDisplayToggle, GuiViewportHotkeyAction, GuiViewportPickScenario,
        LibraryDriftCutterKind, MachineRotaryDriftKind, MeshFeatureExtendedKind,
        ProjectOpValidationFault, ProjectSetupValidationFault, SketchPivotMode,
        SketchTransformFault, SketchTypographyAndPrimitiveKind, SpecialtyCaliperCutter,
        SpecialtyToolValidationFault, StepLengthUnitFixture, StepRichTopologyShape,
        StepoverFixStrategy, StrategyRotaryValidationFault, ThreadStandardCase,
        UndercutValidationFault, WorkpieceMaterialFamily,
    },
};

/// Pure-data state shared across Tier 3 high-ROI core and GUI behavioral suites.
#[derive(Debug, Clone, Default)]
pub struct Tier3State {
    // 1. chip-cam: advisor fixes, drill/substrate physics, strategy faults, extended strategies
    pub advisor_fix_kind: Option<AdvisorFixKind>,
    pub advisor_fix_payload: Option<MachinabilityFix>,
    pub advisor_machine: Option<MachineDefinition>,
    pub advisor_fix_obs: Option<AdvisorFixObservation>,
    pub stepover_strategy: Option<StepoverFixStrategy>,
    pub drill_obs: Option<DrillMachinabilityObs>,
    pub substrate_obs: Option<SubstratePhysicsComparison>,
    pub undercut_fault: Option<UndercutValidationFault>,
    pub depth_rotary_fault: Option<StrategyRotaryValidationFault>,
    pub extended_strategy_mode: Option<ExtendedStrategyMode>,
    pub extended_strategy_obs: Option<ExtendedStrategyObs>,
    pub cam_engineering_mode: Option<CamFeedRotaryStockMode>,
    pub cam_engineering_obs: Option<CamEngineeringObs>,

    // 2. chip-project: backplot header inference, single-fault validation, library drift
    pub backplot_gcode: Option<String>,
    pub backplot_std_cutter: Option<BackplotStandardCutter>,
    pub backplot_spec_cutter: Option<BackplotSpecialtyCutter>,
    pub backplot_stock_mode: Option<BackplotHeaderStockMode>,
    pub backplot_obs: Option<BackplotRunObservation>,
    pub setup_fault: Option<ProjectSetupValidationFault>,
    pub op_fault: Option<ProjectOpValidationFault>,
    pub validation_project_dir_files: Vec<(String, Vec<u8>)>,
    pub validation_obs: Option<SingleFaultValidationObs>,
    pub drift_cutter: Option<LibraryDriftCutterKind>,
    pub drift_rotary_kind: Option<MachineRotaryDriftKind>,
    pub drift_project: Option<ProjectDocument>,
    pub drift_global_lib: Option<ToolLibrary>,
    pub drift_machine: Option<MachineDefinition>,
    pub drift_obs: Option<LibraryDriftObs>,

    // 3. chip-tools: validation, conversion, material presets, threads, fusion imports, caliper
    pub core_tool_fault: Option<CoreToolValidationFault>,
    pub spec_tool_fault: Option<SpecialtyToolValidationFault>,
    pub candidate_tool: Option<Tool>,
    pub conversion_target: Option<CutterConversionTarget>,
    pub tool_obs: Option<ToolValidationAndConvertObs>,
    pub material_family: Option<WorkpieceMaterialFamily>,
    pub thread_case: Option<ThreadStandardCase>,
    pub material_thread_obs: Option<MaterialAndThreadObs>,
    pub fusion_variant: Option<FusionImportVariant>,
    pub fusion_payload: Option<(String, Vec<u8>)>,
    pub caliper_cutter: Option<SpecialtyCaliperCutter>,
    pub fusion_caliper_obs: Option<FusionAndCaliperObs>,

    // 4. chip-sketch: non-uniform scaling, pivots, transform faults, DXF blocks/healing, typography
    pub sketch_layer: Option<SketchLayer>,
    pub sketch_pivot_mode: Option<SketchPivotMode>,
    pub sketch_fault: Option<SketchTransformFault>,
    pub dxf_fixture_kind: Option<DxfExtendedFixtureKind>,
    pub sketch_typo_kind: Option<SketchTypographyAndPrimitiveKind>,
    pub sketch_obs: Option<SketchExtendedObs>,

    // 5. chip-cad: STEP units, rich topology, STL features, extended measure & faults, transforms
    pub step_unit_fixture: Option<StepLengthUnitFixture>,
    pub step_bytes: Option<Vec<u8>>,
    pub step_expected_mm: Option<[f64; 3]>,
    pub step_rich_shape: Option<StepRichTopologyShape>,
    pub mesh_feature_kind: Option<MeshFeatureExtendedKind>,
    pub stl_bytes: Option<Vec<u8>>,
    pub cad_measure_pair: Option<CadExtendedMeasurePair>,
    pub cad_measure_fault: Option<CadMeasureFaultKind>,
    pub cad_transform_mode: Option<CadModelTransformMode>,
    pub cad_obs: Option<CadExtendedObs>,

    // 6. chip-gui: real-widget viewport picking, shortcuts, Escape cascade, simulation controls
    pub gui_pick_scenario: Option<GuiViewportPickScenario>,
    pub gui_shortcut_action: Option<GuiGlobalShortcutAction>,
    pub gui_hotkey_action: Option<GuiViewportHotkeyAction>,
    pub gui_escape_layer: Option<GuiEscapeCascadeLayer>,
    pub gui_sim_toggle: Option<GuiSimDisplayToggle>,
    pub gui_obs: Option<GuiInteractiveObs>,

    // 7. Wave 2 high-ROI reach/avoidance/patterns/libraries, CLI/MCP surface edits, & GUI panels
    pub wave2_cam_req: Option<crate::driver::tier3_types::CamKernelWorkflowRequest>,
    pub wave2_surface_req: Option<crate::driver::tier3_types::SurfaceEditRequest>,
    pub wave2_gui_req: Option<crate::driver::tier3_types::GuiDesktopWorkflowRequest>,
}
