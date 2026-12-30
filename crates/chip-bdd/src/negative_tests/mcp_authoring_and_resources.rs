//! Deterministic negative-assertion unit tests for MCP face-anchored sketch authoring,
//! entity/layer mutations, CAD/toolpath inspection, tool calculator/presets/resources,
//! operation selections/boundaries/rest sources, setup modes, and fixture clamp verifiers.

use super::assert_step_param_hygiene;
use crate::{
    driver::cli_mcp_authoring_types::{
        McpAutoAvoidObs, McpBoundaryTargetObs, McpCadInspectAssetObs, McpCadMeasureObs,
        McpContourTabsOrSilObs, McpFaceAnchoredSketchObs, McpFaceSelectModeObs,
        McpFixtureUpdateObs, McpGlobalToolActionObs, McpLayoutClearancesObs, McpRemovePresetObs,
        McpRestSourceObs, McpSetupModeObs, McpSketchEntityMutationObs, McpSketchFaultObs,
        McpSketchInspectObs, McpSketchLayerMutationObs, McpSpecialtyCutterEditObs,
        McpStaticCatalogResourceObs, McpSyncMachineToolsObs, McpToolProfileProbeObs,
        McpToolpathInspectObs, McpToolsCalcObs, McpToolsMatchPresetObs, McpUpdateClampObs,
    },
    steps::{
        mcp_authoring_and_resources::{
            verify_mcp_auto_avoid_enabled, verify_mcp_boundary_target,
            verify_mcp_cad_inspect_asset, verify_mcp_cad_measure_finite,
            verify_mcp_contour_tabs_persisted, verify_mcp_face_select_mode,
            verify_mcp_face_sketch_origin_mode, verify_mcp_face_sketch_plane_finite,
            verify_mcp_fixture_update, verify_mcp_global_tool_duplicated,
            verify_mcp_global_tools_synced, verify_mcp_layout_clearances,
            verify_mcp_outer_silhouettes_persisted, verify_mcp_remove_preset,
            verify_mcp_rest_source, verify_mcp_setup_mode, verify_mcp_sketch_count_unchanged,
            verify_mcp_sketch_entity_mutation, verify_mcp_sketch_fault_rejected,
            verify_mcp_sketch_inspect_counts, verify_mcp_sketch_inspect_dims,
            verify_mcp_sketch_layer_mutation, verify_mcp_sketch_pair_distance,
            verify_mcp_specialty_cutter_edit, verify_mcp_static_catalog_resource,
            verify_mcp_sync_machine_tools, verify_mcp_tool_profile_probes,
            verify_mcp_toolpath_motion_counts, verify_mcp_toolpath_z_bounds,
            verify_mcp_tools_calc_rpm, verify_mcp_tools_calc_thinning,
            verify_mcp_tools_match_preset, verify_mcp_update_clamp,
        },
        params::{
            CliSpecialtyCutterKind, McpCadInspectTarget, McpCadMeasureTarget,
            McpCatalogResourceUri, McpFaceOriginMode, McpFixtureUpdateKind, McpRestSourceMode,
            McpSelectionEditMode, McpSelectionTargetMode, McpSetupModeKind,
            McpSketchEntityMutation, McpSketchFaultKind, McpSketchLayerMutation,
        },
    },
};

#[test]
fn mcp_authoring_step_param_enums_satisfy_kebab_hygiene() {
    assert_step_param_hygiene::<McpFaceOriginMode>();
    assert_step_param_hygiene::<McpSketchEntityMutation>();
    assert_step_param_hygiene::<McpSketchLayerMutation>();
    assert_step_param_hygiene::<McpSketchFaultKind>();
    assert_step_param_hygiene::<McpCadMeasureTarget>();
    assert_step_param_hygiene::<McpCadInspectTarget>();
    assert_step_param_hygiene::<McpCatalogResourceUri>();
    assert_step_param_hygiene::<McpSelectionEditMode>();
    assert_step_param_hygiene::<McpSelectionTargetMode>();
    assert_step_param_hygiene::<McpRestSourceMode>();
    assert_step_param_hygiene::<McpSetupModeKind>();
    assert_step_param_hygiene::<McpFixtureUpdateKind>();
}

#[test]
fn mcp_sketch_and_face_authoring_verifiers_reject_defects() {
    let base_face = McpFaceAnchoredSketchObs {
        origin_mode: McpFaceOriginMode::FaceCentroid,
        sketch_id: "sk_face_1".to_string(),
        host_face_id: 2,
        plane_origin_wcs: [10.0, 5.0, 0.0],
        plane_normal_wcs: [0.0, 0.0, 1.0],
        expected_origin_mode_persisted: true,
    };
    assert_rejects_mutations!(
        assertion: base_face,
        |o| verify_mcp_face_sketch_origin_mode(o, McpFaceOriginMode::FaceCentroid),
        [
            "wrong origin mode" => |o| o.origin_mode = McpFaceOriginMode::SetupWcsProjected,
            "empty sketch id" => |o| o.sketch_id.clear(),
            "not persisted" => |o| o.expected_origin_mode_persisted = false,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_face,
        verify_mcp_face_sketch_plane_finite,
        [
            "nan origin" => |o| o.plane_origin_wcs[0] = f64::NAN,
            "inf normal" => |o| o.plane_normal_wcs[2] = f64::INFINITY,
            "zero normal" => |o| o.plane_normal_wcs = [0.0, 0.0, 0.0],
        ]
    );

    let base_ent = McpSketchEntityMutationObs {
        mutation: McpSketchEntityMutation::Add,
        entity_count: 3,
        updated_name: Some("Renamed Outer Profile".to_string()),
        first_entity_id: "ent_inner".to_string(),
        second_entity_id: "ent_outer".to_string(),
        original_first_entity_id: "ent_outer".to_string(),
        changed: true,
    };
    assert_rejects_mutations!(
        assertion: base_ent,
        |o| verify_mcp_sketch_entity_mutation(o, McpSketchEntityMutation::Add),
        [
            "wrong mutation" => |o| o.mutation = McpSketchEntityMutation::Duplicate,
            "wrong count" => |o| o.entity_count = 2,
        ]
    );
    let mut ent_upd = base_ent.clone();
    ent_upd.mutation = McpSketchEntityMutation::Update;
    assert_rejects_mutations!(
        assertion: ent_upd,
        |o| verify_mcp_sketch_entity_mutation(o, McpSketchEntityMutation::Update),
        [
            "unchanged" => |o| o.changed = false,
            "wrong name" => |o| o.updated_name = Some("Other".to_string()),
        ]
    );
    let mut ent_reord = base_ent;
    ent_reord.mutation = McpSketchEntityMutation::Reorder;
    assert_rejects_mutations!(
        assertion: ent_reord,
        |o| verify_mcp_sketch_entity_mutation(o, McpSketchEntityMutation::Reorder),
        [
            "unchanged" => |o| o.changed = false,
            "not moved" => |o| o.first_entity_id = o.original_first_entity_id.clone(),
        ]
    );

    let base_layer = McpSketchLayerMutationObs {
        mutation: McpSketchLayerMutation::Update,
        sketch_count: 3,
        first_sketch_id: "sk_beta".to_string(),
        original_first_sketch_id: "sk_alpha".to_string(),
        updated_name: Some("Updated Engraving Layer".to_string()),
        updated_visible: Some(false),
        changed: true,
    };
    assert_rejects_mutations!(
        assertion: base_layer,
        |o| verify_mcp_sketch_layer_mutation(o, McpSketchLayerMutation::Update),
        [
            "still visible" => |o| o.updated_visible = Some(true),
            "wrong name" => |o| o.updated_name = Some("Alpha".to_string()),
            "unchanged" => |o| o.changed = false,
        ]
    );

    let base_insp = McpSketchInspectObs {
        sketch_id: "sk_1".to_string(),
        entity_count: 2,
        closed_region_count: 1,
        bbox_width_mm: 30.0,
        bbox_height_mm: 20.0,
    };
    assert_rejects_mutations!(
        assertion: base_insp,
        verify_mcp_sketch_inspect_counts,
        [
            "wrong entity count" => |o| o.entity_count = 1,
            "zero regions" => |o| o.closed_region_count = 0,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_insp,
        |o| verify_mcp_sketch_inspect_dims(o, 30.0, 20.0),
        [
            "wrong width" => |o| o.bbox_width_mm = 42.0,
            "wrong height" => |o| o.bbox_height_mm = 11.0,
        ]
    );

    let base_fault = McpSketchFaultObs {
        fault: McpSketchFaultKind::InvalidHostFaceId,
        rejected: true,
        error_message: "planar face #999999 not found".to_string(),
        sketch_count_after: 2,
    };
    assert_rejects_mutations!(
        assertion: base_fault,
        |o| verify_mcp_sketch_fault_rejected(o, McpSketchFaultKind::InvalidHostFaceId),
        [
            "not rejected" => |o| o.rejected = false,
            "empty error" => |o| o.error_message.clear(),
            "wrong fault" => |o| o.fault = McpSketchFaultKind::OutOfRangeEntityIndex,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_fault,
        |o| verify_mcp_sketch_count_unchanged(o, 2),
        [
            "count drifted" => |o| o.sketch_count_after = 3,
        ]
    );
}

#[test]
fn mcp_measurement_and_toolpath_verifiers_reject_defects() {
    let base_meas = McpCadMeasureObs {
        target: McpCadMeasureTarget::SketchPair,
        has_measurement_payload: true,
        primary_metric_mm: 32.0,
        distance_mm: Some(32.0),
        metric_label: "Distance: 32.000 mm".to_string(),
    };
    assert_rejects_mutations!(
        assertion: base_meas,
        |o| verify_mcp_cad_measure_finite(o, McpCadMeasureTarget::SketchPair),
        [
            "wrong target" => |o| o.target = McpCadMeasureTarget::Edge,
            "missing payload" => |o| o.has_measurement_payload = false,
            "nan metric" => |o| o.primary_metric_mm = f64::NAN,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_meas,
        |o| verify_mcp_sketch_pair_distance(o, 32.0, 0.05),
        [
            "missing distance" => |o| o.distance_mm = None,
            "wrong pitch" => |o| o.distance_mm = Some(28.0),
        ]
    );

    let base_tp = McpToolpathInspectObs {
        op_id: "op_1".to_string(),
        segment_count: 14,
        rapid_move_count: 4,
        linear_move_count: 10,
        cutting_z_min_wcs: -1.5,
        cutting_z_max_wcs: 0.0,
        clearance_z_wcs: 15.0,
    };
    assert_rejects_mutations!(
        assertion: base_tp,
        verify_mcp_toolpath_motion_counts,
        [
            "empty op_id" => |o| o.op_id.clear(),
            "zero segments" => |o| o.segment_count = 0,
            "zero rapids" => |o| o.rapid_move_count = 0,
            "zero linears" => |o| o.linear_move_count = 0,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_tp,
        verify_mcp_toolpath_z_bounds,
        [
            "nan z min" => |o| o.cutting_z_min_wcs = f64::NAN,
            "inverted z" => |o| { o.cutting_z_min_wcs = 2.0; o.cutting_z_max_wcs = 1.0; },
            "above clearance" => |o| o.cutting_z_max_wcs = 20.0,
        ]
    );
}

#[test]
fn mcp_tool_calc_presets_resources_and_setup_mode_verifiers_reject_defects() {
    let expected_rpm = (180.0 * 1000.0) / (std::f64::consts::PI * 6.0);
    let base_calc = McpToolsCalcObs {
        diameter_mm: 6.0,
        rpm: expected_rpm,
        surface_speed_m_min: 180.0,
        sfm: 590.55,
        chipload_mm: 0.03,
        base_feed_mm_min: 859.4,
        thinning_active: true,
        compensated_feed_mm_min: 1200.0,
        applied_multiplier: 1.396,
    };
    assert_rejects_mutations!(
        assertion: base_calc,
        |o| verify_mcp_tools_calc_rpm(o, 180.0, 6.0),
        [
            "zero rpm" => |o| o.rpm = 0.0,
            "wrong rpm" => |o| o.rpm = 4000.0,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_calc,
        verify_mcp_tools_calc_thinning,
        [
            "inactive thinning" => |o| o.thinning_active = false,
            "no boost" => |o| o.compensated_feed_mm_min = o.base_feed_mm_min,
            "bad multiplier" => |o| o.applied_multiplier = 0.9,
        ]
    );

    let base_match = McpToolsMatchPresetObs {
        tool_id: "t1".to_string(),
        material_id: "aluminum-6061-t6".to_string(),
        derived_rpm: 12000.0,
        derived_feed_mm_min: 1080.0,
        derived_chipload_mm: 0.03,
    };
    assert_rejects_mutations!(
        assertion: base_match,
        verify_mcp_tools_match_preset,
        [
            "empty tool" => |o| o.tool_id.clear(),
            "zero rpm" => |o| o.derived_rpm = 0.0,
            "zero feed" => |o| o.derived_feed_mm_min = 0.0,
            "zero chipload" => |o| o.derived_chipload_mm = 0.0,
        ]
    );

    let base_rm = McpRemovePresetObs {
        tool_id: "t1".to_string(),
        removed_preset_id: "p_custom".to_string(),
        remaining_preset_ids: vec!["p_other".to_string()],
    };
    assert_rejects_mutations!(
        assertion: base_rm,
        verify_mcp_remove_preset,
        [
            "empty removed id" => |o| o.removed_preset_id.clear(),
            "still present" => |o| o.remaining_preset_ids.push("p_custom".to_string()),
        ]
    );

    let base_sync = McpSyncMachineToolsObs {
        machine_id: "milo-1.5".to_string(),
        expected_machine_tool_count: 5,
        total_project_tools: 6,
        added_or_updated_count: 5,
    };
    assert_rejects_mutations!(
        assertion: base_sync,
        verify_mcp_sync_machine_tools,
        [
            "empty machine" => |o| o.machine_id.clear(),
            "too few tools" => |o| o.total_project_tools = 2,
            "zero synced" => |o| o.added_or_updated_count = 0,
        ]
    );

    let base_res = McpStaticCatalogResourceObs {
        resource: McpCatalogResourceUri::Machines,
        uri: "chipcutter://machines".to_string(),
        item_count: 7,
        contains_expected_builtin: true,
    };
    assert_rejects_mutations!(
        assertion: base_res,
        |o| verify_mcp_static_catalog_resource(o, McpCatalogResourceUri::Machines),
        [
            "wrong resource" => |o| o.resource = McpCatalogResourceUri::Materials,
            "zero items" => |o| o.item_count = 0,
            "missing builtin" => |o| o.contains_expected_builtin = false,
        ]
    );

    let base_sel = McpFaceSelectModeObs {
        mode: McpSelectionEditMode::Append,
        selection_count: 2,
        expected_count: 2,
        changed: true,
    };
    assert_rejects_mutations!(
        assertion: base_sel,
        |o| verify_mcp_face_select_mode(o, McpSelectionEditMode::Append),
        [
            "wrong mode" => |o| o.mode = McpSelectionEditMode::Toggle,
            "unchanged" => |o| o.changed = false,
            "wrong count" => |o| o.selection_count = 1,
        ]
    );

    let base_bnd = McpBoundaryTargetObs {
        target: McpSelectionTargetMode::LocalAvoid,
        local_avoid_count: 1,
        machining_count: 0,
        changed: true,
    };
    assert_rejects_mutations!(
        assertion: base_bnd,
        |o| verify_mcp_boundary_target(o, McpSelectionTargetMode::LocalAvoid),
        [
            "wrong target" => |o| o.target = McpSelectionTargetMode::Machining,
            "unchanged" => |o| o.changed = false,
            "zero local avoid" => |o| o.local_avoid_count = 0,
        ]
    );

    let base_rest = McpRestSourceObs {
        mode: McpRestSourceMode::ReferenceTool,
        persisted_is_preceding: false,
        persisted_is_prev_tool: true,
        prev_tool_dia_mm: Some(12.0),
    };
    assert_rejects_mutations!(
        assertion: base_rest,
        |o| verify_mcp_rest_source(o, McpRestSourceMode::ReferenceTool),
        [
            "wrong mode" => |o| o.mode = McpRestSourceMode::Preceding,
            "not prev tool" => |o| o.persisted_is_prev_tool = false,
            "zero dia" => |o| o.prev_tool_dia_mm = Some(0.0),
        ]
    );

    let base_setup = McpSetupModeObs {
        mode: McpSetupModeKind::Indexed3Plus1,
        is_relative_box: false,
        is_indexed_3plus1: true,
        is_fixed_box: false,
        is_relative_cylinder: false,
        changed: true,
    };
    assert_rejects_mutations!(
        assertion: base_setup,
        |o| verify_mcp_setup_mode(o, McpSetupModeKind::Indexed3Plus1),
        [
            "wrong mode" => |o| o.mode = McpSetupModeKind::RelativeBox,
            "not indexed" => |o| o.is_indexed_3plus1 = false,
            "unchanged" => |o| o.changed = false,
        ]
    );

    let base_avoid = McpAutoAvoidObs {
        enabled_in_response: true,
        persisted_enabled: true,
    };
    assert_rejects_mutations!(
        assertion: base_avoid,
        verify_mcp_auto_avoid_enabled,
        [
            "response false" => |o| o.enabled_in_response = false,
            "persisted false" => |o| o.persisted_enabled = false,
        ]
    );

    let base_clamp = McpUpdateClampObs {
        clamp_id: "clamp_1".to_string(),
        grid_col: 2,
        grid_row: 2,
        expected_col: 2,
        expected_row: 2,
        bolt_diameter_mm: 8.0,
        expected_bolt_diameter_mm: 8.0,
        changed: true,
    };
    assert_rejects_mutations!(
        assertion: base_clamp,
        verify_mcp_update_clamp,
        [
            "unchanged" => |o| o.changed = false,
            "empty id" => |o| o.clamp_id.clear(),
            "wrong grid" => |o| o.grid_col = 0,
            "wrong bolt dia" => |o| o.bolt_diameter_mm = 6.0,
        ]
    );

    let base_asset = McpCadInspectAssetObs {
        target: McpCadInspectTarget::Dxf,
        format_label: "dxf".to_string(),
        geometry_count: 1,
    };
    assert_rejects_mutations!(
        assertion: base_asset,
        |o| verify_mcp_cad_inspect_asset(o, McpCadInspectTarget::Dxf),
        [
            "wrong target" => |o| o.target = McpCadInspectTarget::Svg,
            "empty format" => |o| o.format_label.clear(),
            "zero geometry" => |o| o.geometry_count = 0,
        ]
    );

    let base_clr = McpLayoutClearancesObs {
        stock_margin_count: 4,
        all_margins_finite: true,
    };
    assert_rejects_mutations!(
        assertion: base_clr,
        verify_mcp_layout_clearances,
        [
            "zero margins" => |o| o.stock_margin_count = 0,
            "non-finite" => |o| o.all_margins_finite = false,
        ]
    );

    let base_prof = McpToolProfileProbeObs {
        tool_id: "t1".to_string(),
        probe_count: 3,
        max_probed_diameter_mm: 6.0,
    };
    assert_rejects_mutations!(
        assertion: base_prof,
        verify_mcp_tool_profile_probes,
        [
            "empty tool id" => |o| o.tool_id.clear(),
            "too few probes" => |o| o.probe_count = 1,
            "zero dia" => |o| o.max_probed_diameter_mm = 0.0,
        ]
    );

    let base_spec = McpSpecialtyCutterEditObs {
        cutter: CliSpecialtyCutterKind::Dovetail,
        updated_tool_id: "t_dove".to_string(),
        changed: true,
        diameter_or_tip_mm: 12.5,
    };
    assert_rejects_mutations!(
        assertion: base_spec,
        |o| verify_mcp_specialty_cutter_edit(o, CliSpecialtyCutterKind::Dovetail),
        [
            "wrong cutter" => |o| o.cutter = CliSpecialtyCutterKind::Ball,
            "unchanged" => |o| o.changed = false,
            "zero dia" => |o| o.diameter_or_tip_mm = 0.0,
        ]
    );

    let base_glob = McpGlobalToolActionObs {
        duplicated_tool_id: Some("clone_1".to_string()),
        tool_count: 5,
        synced_count: 3,
    };
    assert_rejects_mutations!(
        assertion: base_glob,
        verify_mcp_global_tool_duplicated,
        [
            "missing clone id" => |o| o.duplicated_tool_id = None,
            "zero tools" => |o| o.tool_count = 0,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_glob,
        verify_mcp_global_tools_synced,
        [
            "zero tools" => |o| o.tool_count = 0,
            "zero synced" => |o| o.synced_count = 0,
        ]
    );

    let base_tabs = McpContourTabsOrSilObs {
        tabs_enabled: true,
        shared_tabs_enabled: true,
        has_outer_silhouette: true,
        selection_count: 1,
    };
    assert_rejects_mutations!(
        assertion: base_tabs,
        verify_mcp_contour_tabs_persisted,
        [
            "tabs disabled" => |o| o.tabs_enabled = false,
            "shared disabled" => |o| o.shared_tabs_enabled = false,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_tabs,
        verify_mcp_outer_silhouettes_persisted,
        [
            "no silhouette" => |o| o.has_outer_silhouette = false,
            "zero selections" => |o| o.selection_count = 0,
        ]
    );

    let base_fix = McpFixtureUpdateObs {
        kind: McpFixtureUpdateKind::Clamp,
        fixture_id: "fix_1".to_string(),
        changed: true,
        verified_override: true,
    };
    assert_rejects_mutations!(
        assertion: base_fix,
        |o| verify_mcp_fixture_update(o, McpFixtureUpdateKind::Clamp),
        [
            "wrong kind" => |o| o.kind = McpFixtureUpdateKind::Spoilboard,
            "unchanged" => |o| o.changed = false,
            "unverified" => |o| o.verified_override = false,
        ]
    );
}
