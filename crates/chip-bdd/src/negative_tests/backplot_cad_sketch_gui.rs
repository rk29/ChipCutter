//! Deterministic negative unit tests (`assert_rejects_mutations!`) for every Tier 3
//! `chip-project`, `chip-sketch`, `chip-cad`, and `chip-gui` `Then` verifier.

use std::collections::BTreeMap;

use chip_gcode::UnitsFallback;
use chip_project::{
    BackplotStockSource, BackplotToolSource, MachineFieldDriftEntry, MachineLibraryDriftReport,
    ToolDriftEntry,
};
use chip_tools::ToolId;

use crate::{
    driver::{BackplotRunObservation, backplot_shared::BackplotResolvedToolDetail, tier3_types::*},
    steps::{
        cad::step_units_bores_measure_faults::*, gui::viewport_picking_shortcuts_sim::*, params::*,
        project_backplot_and_validation::*, sketches_scaling_dxf_healing::*,
    },
};

fn base_backplot_obs() -> BackplotRunObservation {
    let mut resolved_tools = BTreeMap::new();
    resolved_tools.insert(1, (BackplotToolSource::HeaderComment, 6.0));
    let mut resolved_tool_details = BTreeMap::new();
    resolved_tool_details.insert(
        1,
        BackplotResolvedToolDetail {
            source: BackplotToolSource::HeaderComment,
            kind: "Flat Endmill".into(),
            diameter_mm: 6.0,
            tip_diameter_mm: None,
            included_angle_deg: None,
            taper_angle_deg: None,
        },
    );
    BackplotRunObservation {
        label: "t3".into(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 12,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::HeaderComment,
        stock_kind: "Box".into(),
        stock_size_mm: [80.0, 50.0, 16.0],
        stock_rotary_axis: None,
        header_tool_numbers: vec![1],
        header_tool_diameters_mm: BTreeMap::from([(1, 6.0)]),
        header_wcs_origin_hint: Some("Stock Top Center".into()),
        header_safe_clearance_z_mm: Some(15.0),
        header_safe_retract_z_mm: Some(5.0),
        resolved_tools,
        resolved_tool_details,
        total_time_sec: 10.0,
        cutting_distance_mm: 20.0,
        rapid_distance_mm: 10.0,
        removed_volume_mm3: 100.0,
        critical_error_count: 0,
        warning_count: 0,
        machine_warnings: Vec::new(),
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    }
}

#[test]
fn negative_backplot_validation_and_drift_verifiers() {
    let bp = base_backplot_obs();
    assert_rejects_mutations!(
        bp,
        |o| verify_backplot_standard_cutter(o, BackplotStandardCutter::FlatEndmill),
        [
            |o| o.resolved_tool_details.clear(),
            |o| {
                if let Some(d) = o.resolved_tool_details.get_mut(&1) {
                    d.source = BackplotToolSource::FallbackDefault;
                }
            },
            |o| {
                if let Some(d) = o.resolved_tool_details.get_mut(&1) {
                    d.kind = "Ball Endmill".into();
                }
            },
        ]
    );
    assert_rejects_mutations!(
        bp,
        verify_backplot_zero_fallback_warnings,
        [|o| o
            .resolved_tools
            .insert(1, (BackplotToolSource::FallbackDefault, 6.0))]
    );
    assert_rejects_mutations!(
        bp,
        |o| verify_backplot_stock_mode(o, BackplotHeaderStockMode::TopCenter),
        [
            |o| o.stock_source = BackplotStockSource::AutoFitFromToolpath,
            |o| o.stock_size_mm = [20.0, 20.0, 10.0],
        ]
    );

    let mut bp_spec = bp.clone();
    if let Some(d) = bp_spec.resolved_tool_details.get_mut(&1) {
        d.kind = "Dovetail Cutter".into();
    }
    assert_rejects_mutations!(
        bp_spec,
        |o| verify_backplot_specialty_cutter(o, BackplotSpecialtyCutter::DovetailCutter),
        [
            |o| {
                if let Some(d) = o.resolved_tool_details.get_mut(&1) {
                    d.kind = "Flat Endmill".into();
                }
            },
            |o| o.resolved_tool_details.clear(),
        ]
    );

    let setup_fault = SingleFaultValidationObs {
        error_count: 1,
        warning_count: 0,
        messages: vec![(
            true,
            "Stock carryover cannot reference self-reference".into(),
        )],
    };
    assert_rejects_mutations!(
        setup_fault,
        |o| verify_project_setup_fault(o, ProjectSetupValidationFault::CarryoverSelfReference),
        [
            |o| o.messages[0].0 = false,
            |o| o.messages[0].1 = "unrelated".into(),
        ]
    );

    let op_fault = SingleFaultValidationObs {
        error_count: 0,
        warning_count: 1,
        messages: vec![(false, "selected post profile is 3-axis only".into())],
    };
    assert_rejects_mutations!(
        op_fault,
        |o| verify_project_op_fault(o, ProjectOpValidationFault::RotaryWith3AxisPost),
        [
            |o| o.messages[0].0 = true,
            |o| o.messages[0].1 = "unrelated".into(),
        ]
    );

    let drift = LibraryDriftObs {
        report: MachineLibraryDriftReport {
            machine_id: "m1".into(),
            tool_drifts: vec![ToolDriftEntry {
                tool_id: ToolId("t1".into()),
                tool_name: "TM".into(),
                changed_fields: vec!["pitch_mm".into()],
                details: vec!["pitch_mm changed".into()],
            }],
            machine_field_drifts: vec![MachineFieldDriftEntry {
                field: "setup.s1.rotary.chuck_diameter_mm".into(),
                project_value: "55.0".into(),
                machine_value: "75.0".into(),
            }],
        },
    };
    assert_rejects_mutations!(
        drift,
        |o| verify_library_drift_cutter(o, LibraryDriftCutterKind::ThreadMill),
        [|o| o.report.tool_drifts.clear()]
    );
    assert_rejects_mutations!(
        drift,
        |o| verify_library_drift_machine_case(o, MachineRotaryDriftKind::RotaryChuckDiameter),
        [|o| o.report.machine_field_drifts.clear()]
    );
}

#[test]
fn negative_sketch_cad_and_gui_verifiers() {
    let sk = SketchExtendedObs {
        ok: true,
        error_kind: None,
        before_width_mm: 20.0,
        before_height_mm: 20.0,
        after_width_mm: 30.0,
        after_height_mm: 50.0,
        after_center_xy: [-10.0, 20.0],
        entity_count: 2,
        region_count: 4,
        arc_count: 8,
        available_layers: vec!["PROFILE".into(), "NOTES".into()],
        unit_scale_to_mm: 25.4,
        duplicate_removed_count: 1,
        open_chain_count: 1,
    };
    assert_rejects_mutations!(
        sk,
        |o| verify_non_uniform_scale_bounds(o, 1.5, 2.5),
        [
            |o| o.ok = false,
            |o| o.after_width_mm = 20.0,
            |o| o.after_height_mm = 20.0,
        ]
    );

    let mut piv = sk.clone();
    piv.after_width_mm = 8.0;
    piv.after_height_mm = 16.0;
    assert_rejects_mutations!(
        piv,
        |o| verify_pivot_rotation_bounds(o, SketchPivotMode::Origin),
        [|o| o.after_width_mm = 16.0, |o| o.after_center_xy[0] = 20.0,]
    );

    let mut sk_err = sk.clone();
    sk_err.ok = false;
    sk_err.error_kind = Some("empty-layer".into());
    assert_rejects_mutations!(
        sk_err,
        |o| verify_sketch_transform_fault(o, SketchTransformFault::EmptyLayer),
        [
            |o| o.ok = true,
            |o| o.error_kind = Some("invalid-zero-scale".into()),
        ]
    );
    assert_rejects_mutations!(
        sk,
        |o| verify_dxf_extended_fixture(o, DxfExtendedFixtureKind::ArrayedInsertBlock),
        [|o| o.ok = false, |o| o.region_count = 1]
    );
    assert_rejects_mutations!(
        sk,
        |o| verify_sketch_typography_or_primitive(
            o,
            SketchTypographyAndPrimitiveKind::RoundedRectangleAndSlot
        ),
        [|o| o.region_count = 0, |o| o.arc_count = 0]
    );

    let cad = CadExtendedObs {
        ok: true,
        error_kind: None,
        extent_mm: [60.0, 40.0, 20.0],
        face_count: 12,
        planar_face_count: 6,
        cylindrical_face_count: 6,
        spherical_face_count: 0,
        coaxial_group_size: 2,
        horizontal_bore_count: 1,
        horizontal_bore_diameter_mm: 12.0,
        primary_value_mm: Some(15.0),
        summary_mm: "15.000 mm".into(),
        summary_in: "0.5906 in".into(),
    };
    assert_rejects_mutations!(
        cad,
        |o| verify_step_unit_dimensions(o, StepLengthUnitFixture::Centimeters, [60.0, 40.0, 20.0]),
        [|o| o.ok = false, |o| o.extent_mm[0] = 6.0]
    );
    assert_rejects_mutations!(
        cad,
        |o| verify_step_rich_topology(o, StepRichTopologyShape::MultiHoleConcavePlate),
        [|o| o.cylindrical_face_count = 2]
    );
    assert_rejects_mutations!(
        cad,
        |o| verify_stl_feature_extraction(o, MeshFeatureExtendedKind::HorizontalCylindricalBore),
        [
            |o| o.horizontal_bore_count = 0,
            |o| o.horizontal_bore_diameter_mm = 4.0
        ]
    );
    assert_rejects_mutations!(
        cad,
        |o| verify_extended_cad_measurement(o, CadExtendedMeasurePair::SkewCylinders),
        [|o| o.summary_mm.clear(), |o| o.summary_in.clear()]
    );
    let mut cad_err = cad.clone();
    cad_err.ok = false;
    cad_err.error_kind = Some("face-not-found".into());
    assert_rejects_mutations!(
        cad_err,
        |o| verify_cad_measure_fault(o, CadMeasureFaultKind::FaceNotFound),
        [|o| o.ok = true, |o| o.error_kind = None]
    );
    let mut cad_xf = cad.clone();
    cad_xf.extent_mm = [120.0, 60.0, 20.0];
    assert_rejects_mutations!(
        cad_xf,
        |o| verify_cad_model_transform(o, CadModelTransformMode::FitAxisLength),
        [|o| o.extent_mm[0] = 60.0]
    );

    let gui = GuiInteractiveObs {
        exotic_glyph_violations: 0,
        max_layout_drift_px: 0.0,
        state_changed: true,
        active_pick_mode_label: "InspectEntity".into(),
        summary: "ok".into(),
        before_count: 1,
        after_count: 2,
        before_flag: false,
        after_flag: true,
        speed_multiplier: 5.0,
        current_time_sec: 12.0,
        target_time_sec: 12.0,
    };
    assert_rejects_mutations!(
        gui,
        |o| verify_gui_viewport_pick(o, GuiViewportPickScenario::StockAlignFace),
        [
            |o| o.state_changed = false,
            |o| o.exotic_glyph_violations = 1
        ]
    );
    assert_rejects_mutations!(
        gui,
        |o| verify_gui_global_shortcut(o, GuiGlobalShortcutAction::CtrlKPalette),
        [
            |o| o.state_changed = false,
            |o| o.exotic_glyph_violations = 1
        ]
    );
    assert_rejects_mutations!(
        gui,
        |o| verify_gui_viewport_hotkey(o, GuiViewportHotkeyAction::KeyMMeasure),
        [
            |o| o.state_changed = false,
            |o| o.exotic_glyph_violations = 1
        ]
    );
    assert_rejects_mutations!(
        gui,
        |o| verify_gui_escape_cascade(o, GuiEscapeCascadeLayer::ActivePickMode),
        [
            |o| o.state_changed = false,
            |o| o.exotic_glyph_violations = 1
        ]
    );
    assert_rejects_mutations!(
        gui,
        |o| verify_gui_sim_display_toggle(o, GuiSimDisplayToggle::ShowSimulation),
        [
            |o| o.state_changed = false,
            |o| o.after_flag = o.before_flag,
            |o| o.exotic_glyph_violations = 1,
        ]
    );
    assert_rejects_mutations!(
        fields: gui,
        verify_gui_redo_ctrl_shift_z,
        [after_count = 1, state_changed = false]
    );
    assert_rejects_mutations!(
        fields: gui,
        verify_gui_sim_speed_updated,
        [speed_multiplier = 1.0, exotic_glyph_violations = 1]
    );
    assert_rejects_mutations!(
        fields: gui,
        verify_gui_sim_timestamp_jumped,
        [current_time_sec = 0.0, target_time_sec = 0.0]
    );

    let wave2_obs = crate::driver::tier3_types::CamEngineeringObs {
        passed_contract: true,
        detail: "ok".into(),
        metric_a: 10.0,
        metric_b: 5.0,
        count_a: 3,
        count_b: 2,
    };
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cam_reach_avoid_patterns::verify_reach_analysis_report(
            o,
            crate::steps::params::ReachAnalysisCase::ShortStickoutDeepPocket
        ),
        [|o| o.passed_contract = false]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cam_reach_avoid_patterns::verify_advanced_cam_geometry(
            o,
            crate::steps::params::AdvancedCamGeometryCase::VerticalWallPocketChain
        ),
        [|o| o.passed_contract = false, |o| o.count_a = 0]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cam_reach_avoid_patterns::verify_stock_conversion_raycast(
            o,
            crate::steps::params::StockConversionRaycastCase::RelBoxToAllModes
        ),
        [|o| o.passed_contract = false, |o| o.count_a = 0]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cam_reach_avoid_patterns::verify_boundary_avoid_routing(
            o,
            crate::steps::params::BoundaryAvoidRoutingCase::FacingAndPocketPreview
        ),
        [|o| o.passed_contract = false, |o| o.count_a = 0]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cam_reach_avoid_patterns::verify_project_command_workflow(
            o,
            crate::steps::params::ProjectCommandWorkflowCase::RectangularAndPolarPatterns
        ),
        [|o| o.passed_contract = false]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cam_reach_avoid_patterns::verify_library_and_kernel(
            o,
            crate::steps::params::LibraryAndKernelCase::ToolLibraryCloneAndPreset
        ),
        [|o| o.passed_contract = false, |o| o.count_a = 0]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cli_mcp_surface_edits::verify_surface_cutter_edit(
            o,
            crate::steps::params::SurfaceCutterEditKind::FlatEndmill
        ),
        [|o| o.passed_contract = false, |o| o.metric_a = 0.0]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cli_mcp_surface_edits::verify_surface_undercut_edit(
            o,
            crate::steps::params::SurfaceUndercutCutterEditKind::SlotMill
        ),
        [|o| o.passed_contract = false, |o| o.metric_a = 0.0]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cli_mcp_surface_edits::verify_surface_wcs_or_sketch(
            o,
            crate::steps::params::SurfaceWcsOrSketchEditMode::WcsModelBoxAnchor
        ),
        [|o| o.passed_contract = false]
    );
    assert_rejects_mutations!(
        wave2_obs,
        |o| crate::steps::cli_mcp_surface_edits::verify_surface_workholding_or_op(
            o,
            crate::steps::params::SurfaceWorkholdingOrOpAction::WorkholdingViseAndClamp
        ),
        [|o| o.passed_contract = false]
    );
    assert_rejects_mutations!(
        gui,
        |o| crate::steps::gui::desktop_panels_expressions_tools::verify_gui_desktop_obs(o, "test"),
        [
            |o| o.state_changed = false,
            |o| o.exotic_glyph_violations = 1
        ]
    );
}
