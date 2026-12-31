//! Deterministic negative-assertion unit tests for all `Then` verifiers in
//! `crates/chip-bdd/src/steps/gui/operation_inspector_visuals.rs` (`p64-m4`).

use chip_gui::panels::OperationTab;
use egui::{Pos2, Rect, vec2};

use crate::{
    negative_tests::assert_step_param_hygiene,
    steps::{
        gui::operation_inspector_visuals::{
            OperationInspectorVisualsCapture, verify_active_tab_switched_to_tool,
            verify_diagram_dimensions_and_drift, verify_diagram_zero_missing_glyphs,
            verify_inspector_10_frame_drift, verify_section_expanded_with_visible_controls,
            verify_section_starts_collapsed, verify_section_starts_expanded,
            verify_strategy_card_above_depth_passes, verify_summary_strip_rendered_above_tab_bar,
            verify_summary_strip_status_badge, verify_summary_strip_tool_chip_and_telemetry,
        },
        params::{
            OpInspectorDiagramKind, OpInspectorSectionKind, OpInspectorTabParam, WorkspaceThemeKind,
        },
    },
};

fn baseline_capture() -> OperationInspectorVisualsCapture {
    OperationInspectorVisualsCapture {
        frame_time: 2.0,
        active_tab: Some(OperationTab::Passes),
        summary_strip_rect: Some(Rect::from_min_size(
            Pos2::new(12.0, 42.0),
            vec2(320.0, 40.0),
        )),
        tab_bar_rect: Some(Rect::from_min_size(
            Pos2::new(12.0, 90.0),
            vec2(320.0, 22.0),
        )),
        status_badge_text: "Clean".to_string(),
        status_badge_rect: Some(Rect::from_min_size(Pos2::new(16.0, 46.0), vec2(52.0, 20.0))),
        tool_chip_text: "T1 6.0 mm Flat".to_string(),
        tool_chip_rect: Some(Rect::from_min_size(
            Pos2::new(74.0, 46.0),
            vec2(108.0, 20.0),
        )),
        telemetry_line_text: "12000 RPM | 1200 mm/min | Z 15.0->5.0 mm".to_string(),
        telemetry_line_rect: Some(Rect::from_min_size(
            Pos2::new(16.0, 68.0),
            vec2(260.0, 14.0),
        )),
        tab_before_click: Some(OperationTab::Passes),
        tab_after_click: Some(OperationTab::Tool),
        tool_chip_clicked: true,
        inspected_diagram: Some(OpInspectorDiagramKind::ZHeightClearanceStack),
        inspected_theme: Some(WorkspaceThemeKind::Dark),
        diagram_title_seen: true,
        diagram_width_px: 340.0,
        diagram_height_px: 132.0,
        diagram_height_drift_px: 0.0,
        missing_glyph_count: 0,
        frames_measured: 10,
        strategy_card_rect: Some(Rect::from_min_size(
            Pos2::new(20.0, 240.0),
            vec2(160.0, 18.0),
        )),
        depth_passes_card_rect: Some(Rect::from_min_size(
            Pos2::new(20.0, 420.0),
            vec2(220.0, 18.0),
        )),
        inspected_section: Some(OpInspectorSectionKind::RestMachining),
        section_header_visible: true,
        section_body_visible_initially: false,
        section_header_clicked: true,
        section_body_visible_after_expand: true,
        inspector_max_drift_px: 0.2,
    }
}

#[test]
fn operation_inspector_visuals_step_params_satisfy_hygiene() {
    assert_step_param_hygiene::<OpInspectorTabParam>();
    assert_step_param_hygiene::<OpInspectorDiagramKind>();
    assert_step_param_hygiene::<OpInspectorSectionKind>();
}

#[test]
fn summary_strip_and_tool_chip_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        verify_summary_strip_rendered_above_tab_bar,
        [
            |c| c.summary_strip_rect = None,
            |c| c.tab_bar_rect = None,
            |c| c.summary_strip_rect = Some(Rect::from_min_size(
                Pos2::new(12.0, 140.0),
                vec2(320.0, 40.0)
            )),
            |c| c.summary_strip_rect =
                Some(Rect::from_min_size(Pos2::new(12.0, 42.0), vec2(10.0, 4.0))),
        ]
    );

    assert_rejects_mutations!(
        base,
        verify_summary_strip_status_badge,
        [
            |c| c.status_badge_rect = None,
            |c| c.status_badge_text = "Unknown".to_string(),
            |c| c.status_badge_rect = Some(Rect::from_min_size(
                Pos2::new(16.0, 140.0),
                vec2(52.0, 20.0)
            )),
        ]
    );

    assert_rejects_mutations!(
        base,
        verify_summary_strip_tool_chip_and_telemetry,
        [
            |c| c.tool_chip_rect = None,
            |c| c.telemetry_line_rect = None,
            |c| c.tool_chip_text = "BadChip".to_string(),
            |c| c.telemetry_line_text = "12000 RPM only".to_string(),
            |c| c.telemetry_line_text = "1200 mm/min | Z 10->0 mm".to_string(),
        ]
    );

    assert_rejects_mutations!(fields: base, verify_active_tab_switched_to_tool, [
        tool_chip_clicked = false,
        tab_before_click = Some(OperationTab::Tool),
        tab_after_click = Some(OperationTab::Passes),
    ]);
}

#[test]
fn procedural_diagram_and_card_order_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        |c| verify_diagram_dimensions_and_drift(c, OpInspectorDiagramKind::ZHeightClearanceStack),
        [
            |c| c.inspected_diagram = Some(OpInspectorDiagramKind::EntryLeadInSchematic),
            |c| c.diagram_title_seen = false,
            |c| c.frames_measured = 5,
            |c| c.diagram_width_px = 40.0,
            |c| c.diagram_height_px = 20.0,
            |c| c.diagram_height_drift_px = 1.5,
        ]
    );

    assert_rejects_mutations!(
        base,
        |c| verify_diagram_zero_missing_glyphs(c, OpInspectorDiagramKind::ZHeightClearanceStack),
        [
            |c| c.inspected_diagram = Some(OpInspectorDiagramKind::CutEngagementStepdown),
            |c| c.frames_measured = 4,
            |c| c.missing_glyph_count = 1,
        ]
    );

    assert_rejects_mutations!(
        base,
        verify_strategy_card_above_depth_passes,
        [
            |c| c.strategy_card_rect = None,
            |c| c.depth_passes_card_rect = None,
            |c| c.strategy_card_rect = Some(Rect::from_min_size(
                Pos2::new(20.0, 500.0),
                vec2(160.0, 18.0)
            )),
        ]
    );
}

#[test]
fn progressive_disclosure_and_drift_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        |c| verify_section_starts_collapsed(c, OpInspectorSectionKind::RestMachining),
        [
            |c| c.inspected_section = Some(OpInspectorSectionKind::HoldingTabs),
            |c| c.section_header_visible = false,
            |c| c.section_body_visible_initially = true,
        ]
    );

    assert_rejects_mutations!(
        base,
        |c| verify_section_expanded_with_visible_controls(c, OpInspectorSectionKind::RestMachining),
        [
            |c| c.inspected_section = Some(OpInspectorSectionKind::AdvancedFeeds),
            |c| c.section_header_clicked = false,
            |c| c.section_body_visible_initially = true,
            |c| c.section_body_visible_after_expand = false,
        ]
    );

    assert_rejects_mutations!(fields: base, verify_inspector_10_frame_drift, [
        frames_measured = 4,
        inspector_max_drift_px = 1.25,
    ]);

    let mut auto_expanded = base.clone();
    auto_expanded.section_body_visible_initially = true;
    assert_rejects_mutations!(
        auto_expanded,
        |c| verify_section_starts_expanded(c, OpInspectorSectionKind::RestMachining),
        [
            |c| c.inspected_section = Some(OpInspectorSectionKind::RotaryIndexing),
            |c| c.section_header_visible = false,
            |c| c.section_body_visible_initially = false,
        ]
    );
}
