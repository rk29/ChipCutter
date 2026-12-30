//! Deterministic negative-assertion unit tests for every Phase 55 (`p55-m5`) `Then` verifier.

use chip_cam::{
    Contour2DParams, GeometrySelectionItem, ManualTabAnchor, Operation, OperationKind,
    OperationStatus, RotaryDriveMode, Setup, SharedAvoidRegion, StockAxis, StockConfig,
    StrategyParams, TabPlacementMode, WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};
use chip_tools::{AUTO_MATERIAL_PRESET_ID, ToolId, derive_preset_for_material};

use super::sample_project;
use crate::{
    driver::cam_config_commands_types::{
        OperationConfigSnapshot, P55KeepOutFaultObs, P55OpFaultObs, P55SetupFaultObs,
        SetupConfigSnapshot, snapshot_keepout_list,
    },
    steps::{
        cam_config_command_parity::{keepout::*, op_config::*, setup_config::*},
        params::{KeepOutFault, OpConfigFault, SetupConfigFault},
    },
};

#[test]
fn d1_stock_and_rotary_and_post_verifiers_reject_defects() {
    let mut proj = sample_project("P55 Negative Test");
    proj.setups[0].stock = StockConfig::RelativeCylinder {
        axis: StockAxis::X,
        radial_offset: ParamLength::from_mm(2.5),
        top_offset: ParamLength::from_mm(3.5),
        bottom_offset: ParamLength::from_mm(0.0),
    };
    assert!(verify_rel_cyl_radial(&proj, 0, 2.5).is_ok());
    assert!(verify_rel_cyl_radial(&proj, 0, 3.0).is_err());
    assert!(verify_rel_cyl_axial(&proj, 0, 3.5).is_ok());
    assert!(verify_rel_cyl_axial(&proj, 0, 2.5).is_err());
    assert!(verify_rel_box_top_allowance(&proj, 0, 3.5).is_err());
    assert!(verify_rel_box_side_allowances(&proj, 0, 2.5).is_err());

    proj.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    assert!(verify_rel_box_top_allowance(&proj, 0, 1.5).is_ok());
    assert!(verify_rel_box_top_allowance(&proj, 0, 2.0).is_err());
    assert!(verify_rel_box_side_allowances(&proj, 0, 4.0).is_ok());
    assert!(verify_rel_box_side_allowances(&proj, 0, 3.0).is_err());
    assert!(verify_rel_cyl_radial(&proj, 0, 4.0).is_err());

    proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    proj.setups[0].rotary.chuck_diameter = ParamLength::from_mm(70.0);
    proj.setups[0].rotary.clearance_radial_offset = ParamLength::from_mm(8.0);
    assert!(verify_rotary_simultaneous(&proj, 0).is_ok());
    assert!(verify_rotary_chuck_diameter(&proj, 0, 70.0).is_ok());
    assert!(verify_rotary_chuck_diameter(&proj, 0, 65.0).is_err());
    assert!(verify_rotary_clearance_offset(&proj, 0, 8.0).is_ok());
    assert!(verify_rotary_clearance_offset(&proj, 0, 6.0).is_err());
    proj.setups[0].rotary.mode = RotaryDriveMode::Indexed3Plus1;
    assert!(verify_rotary_simultaneous(&proj, 0).is_err());

    proj.setups[0].post_profile = "linuxcnc".into();
    assert!(verify_setup_post_profile(&proj, 0, "linuxcnc").is_ok());
    assert!(verify_setup_post_profile(&proj, 0, "grbl").is_err());

    assert!(verify_setup_ops_dirty(&proj, 0, "upstream").is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_setup_ops_dirty(&proj, 0, "upstream").is_err());
}

#[test]
fn d1_setup_fault_verifiers_reject_missing_or_wrong_errors_and_mutation() {
    let mut proj = sample_project("P55 Negative Test");
    let before = SetupConfigSnapshot::from_setup(&proj.setups[0]);
    let ok = P55SetupFaultObs {
        fault: SetupConfigFault::BlankPostProfile,
        rejected: true,
        error_message: "post profile must not be empty".into(),
        before: before.clone(),
        after: before,
    };
    assert_rejects_mutations!(
        fields: ok,
        |o| verify_setup_fault_rejected(o, SetupConfigFault::BlankPostProfile),
        [rejected = false, error_message = "unrelated failure".into()]
    );
    proj.setups[0].post_profile = "mutated".into();
    assert_rejects_mutations!(
        fields: ok,
        verify_setup_config_unchanged,
        [after = SetupConfigSnapshot::from_setup(&proj.setups[0])]
    );
}

#[test]
fn d3_keepout_verifiers_reject_defects() {
    let mut proj = sample_project("P55 Negative Test");
    let mut s2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    let mut clean_op = Operation::new("op_s2", "Face 2", OperationKind::Facing);
    clean_op.runtime_status = OperationStatus::Clean;
    s2.operations.push(clean_op);
    proj.setups.push(s2);

    let sel = GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_1".into(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    };
    let mut ko = SharedAvoidRegion::new("ko_1", "Keep-Out 1");
    ko.radial_clearance = Some(ParamLength::from_mm(3.0));
    ko.axial_clearance = Some(ParamLength::from_mm(1.5));
    ko.selections.push(sel.clone());
    proj.avoid_regions.push(ko);

    assert!(verify_keepout_count(&proj, 1).is_ok());
    assert!(verify_keepout_count(&proj, 2).is_err());
    assert!(verify_keepout_radial_clearance(&proj, "ko_1", 3.0).is_ok());
    assert!(verify_keepout_radial_clearance(&proj, "ko_1", 2.0).is_err());
    assert!(verify_keepout_axial_clearance(&proj, "ko_1", 1.5).is_ok());
    assert!(verify_keepout_axial_clearance(&proj, "ko_1", 3.0).is_err());

    assert!(verify_op_dirty(&proj, 0, 0, "rough").is_ok());
    assert!(verify_setup_ops_clean(&proj, 1, "unrelated").is_ok());
    proj.setups[1].operations[0].runtime_status = OperationStatus::Dirty;
    assert!(verify_setup_ops_clean(&proj, 1, "unrelated").is_err());

    assert!(verify_every_setup_op_links_keepout(&proj, 0, "ko_1").is_err());
    assert!(verify_op_keepout_link(&proj, 0, 0, "ko_1", false).is_ok());
    assert!(verify_op_keepout_link(&proj, 0, 0, "ko_1", true).is_err());
    proj.setups[0].operations[0]
        .avoid
        .shared_region_ids
        .push("ko_1".into());
    assert!(verify_every_setup_op_links_keepout(&proj, 0, "ko_1").is_ok());
    assert!(verify_op_keepout_link(&proj, 0, 0, "ko_1", true).is_ok());

    assert!(verify_op_no_local_keepout(&proj, 0, 0).is_ok());
    assert!(verify_op_holds_local_keepout(&proj, 0, 0, std::slice::from_ref(&sel)).is_err());
    proj.setups[0].operations[0]
        .avoid
        .selections
        .push(sel.clone());
    assert!(verify_op_no_local_keepout(&proj, 0, 0).is_err());
    assert!(verify_op_holds_local_keepout(&proj, 0, 0, &[sel]).is_ok());

    let before = snapshot_keepout_list(&proj);
    let ok = P55KeepOutFaultObs {
        fault: KeepOutFault::NegativeKeepOutClearance,
        rejected: true,
        error_message: "radial clearance must not be negative".into(),
        before: before.clone(),
        after: before,
    };
    assert_rejects_mutations!(fields: ok, |o| verify_keepout_fault_rejected(o, KeepOutFault::NegativeKeepOutClearance), [rejected = false]);
    assert_rejects_mutations!(ok, verify_keepout_list_unchanged, [|o| o.after.clear()]);
}

#[test]
fn d2_operation_config_tabs_advisor_and_preset_verifiers_reject_defects() {
    let mut proj = sample_project("P55 Negative Test");
    let tid = proj.tools[0].id.clone();

    proj.setups[0].operations[0].passes.max_stepdown = ParamLength::from_mm(2.25);
    assert!(verify_op_stepdown(&proj, 0, 0, 2.25).is_ok());
    assert!(verify_op_stepdown(&proj, 0, 0, 1.5).is_err());

    assert!(verify_op_uses_embedded_tool(&proj, 0, 0, &tid).is_ok());
    assert!(verify_op_uses_embedded_tool(&proj, 0, 0, &ToolId("other".into())).is_err());

    proj.setups[0].operations[0].preset_id = Some("wrong_preset".into());
    assert!(verify_op_preset_matches_material(&proj, 0, 0).is_err());

    assert!(verify_op_holds_sketch_selection(&proj, 0, 0, "sk_alt").is_err());
    proj.setups[0].operations[0]
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_alt".into(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    assert!(verify_op_holds_sketch_selection(&proj, 0, 0, "sk_alt").is_ok());
    assert!(verify_op_holds_sketch_selection(&proj, 0, 0, "sk_other").is_err());

    let mut contour = Operation::new("op_c", "Contour", OperationKind::Contour2D);
    let mut cp = Contour2DParams::default();
    cp.tabs.enabled = true;
    cp.tabs.placement = TabPlacementMode::Manual;
    cp.tabs.manual_anchors.push(ManualTabAnchor {
        contour_index: 0,
        s_norm: 0.42,
        world_point_mm: DVec3::new(10.0, 0.0, -2.0),
    });
    contour.strategy = Some(StrategyParams::Contour2D(cp));
    proj.setups[0].operations.push(contour);
    assert!(verify_manual_holding_tab(&proj, 0, 1, 1, 0.42).is_ok());
    assert!(verify_manual_holding_tab(&proj, 0, 1, 1, 0.75).is_err());
    assert!(verify_manual_holding_tab(&proj, 0, 1, 2, 0.42).is_err());

    let before = OperationConfigSnapshot::from_operation(&proj.setups[0].operations[0]);
    assert!(verify_active_op_received_advisor_fix(&proj, 0, 0, &before, 0).is_err());
    assert!(verify_active_op_received_advisor_fix(&proj, 0, 0, &before, 1).is_err());
    proj.setups[0].operations[0].passes.max_stepdown = ParamLength::from_mm(1.2);
    assert!(verify_active_op_received_advisor_fix(&proj, 0, 0, &before, 1).is_ok());

    proj.setups[0].operations[1].suppressed = true;
    let sup_before = OperationConfigSnapshot::from_operation(&proj.setups[0].operations[1]);
    assert!(verify_suppressed_op_unchanged(&proj, 0, 1, &sup_before).is_ok());
    proj.setups[0].operations[1].passes.max_stepdown = ParamLength::from_mm(0.5);
    assert!(verify_suppressed_op_unchanged(&proj, 0, 1, &sup_before).is_err());

    let mat = proj.effective_workpiece_material();
    let mut concrete = derive_preset_for_material(&proj.tools[0], &mat, Some(24_000.0));
    concrete.id = "derived_al6061".into();
    proj.tools[0].presets.push(concrete);
    proj.setups[0].operations[0].preset_id = Some("derived_al6061".into());
    assert!(verify_embedded_cutter_stores_concrete_preset(&proj, 0, 0, "derived_al6061").is_ok());
    assert!(
        verify_embedded_cutter_stores_concrete_preset(&proj, 0, 0, AUTO_MATERIAL_PRESET_ID)
            .is_err()
    );
    assert!(verify_op_selects_saved_preset(&proj, 0, 0, "derived_al6061").is_ok());
    assert!(verify_op_selects_saved_preset(&proj, 0, 0, "missing_preset").is_err());

    assert!(verify_op_feed_overrides_cleared(&proj, 0, 0).is_ok());
    proj.setups[0].operations[0].feed_overrides.spindle_rpm = Some(12_000.0);
    assert!(verify_op_feed_overrides_cleared(&proj, 0, 0).is_err());

    let snap = OperationConfigSnapshot::from_operation(&proj.setups[0].operations[0]);
    let ok_fault = P55OpFaultObs {
        fault: OpConfigFault::IncompatibleCutterKind,
        rejected: true,
        error_message: "cutter kind is incompatible with Pocket2D".into(),
        before_op: snap.clone(),
        after_op: snap,
        before_op_count: 2,
        after_op_count: 2,
    };
    assert_rejects_mutations!(fields: ok_fault, |o| verify_op_fault_rejected(o, OpConfigFault::IncompatibleCutterKind), [rejected = false]);
    assert_rejects_mutations!(fields: ok_fault, verify_op_config_unchanged, [after_op_count = 3]);
}
