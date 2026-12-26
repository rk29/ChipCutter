//! Deterministic negative-assertion unit tests for every Phase 55 (`p55-m5`) `Then` verifier.
//!
//! Proves that every new verification helper fails deterministically on mismatched stock
//! allowances, rotary drive mode / chuck / clearance drift, missed carryover or Rest Machining
//! invalidation, wrong post profile, keep-out clearance/link/local-geometry defects, clobbered
//! unrelated op status, over-dirtied unrelated setups, missing tool embedding or material preset
//! match, wrong machining selections or manual holding tabs, mutated suppressed operations,
//! un-cleared feed overrides, missing error rejection, or mutated state after rejection.

use chip_cam::{
    Contour2DParams, GeometrySelectionItem, ManualTabAnchor, Operation, OperationKind,
    OperationStatus, RotaryDriveMode, Setup, SharedAvoidRegion, StockAxis, StockConfig,
    StrategyParams, TabPlacementMode, WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};
use chip_project::ProjectDocument;
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, CutterGeometry, ToolId, default_starter_tool_library,
    derive_preset_for_material,
};

use crate::{
    driver::p55_types::{
        OperationConfigSnapshot, P55KeepOutFaultObs, P55OpFaultObs, P55SetupFaultObs,
        SetupConfigSnapshot, snapshot_keepout_list,
    },
    steps::{
        p55_command_parity::{
            keepout::{
                verify_every_setup_op_links_keepout, verify_keepout_axial_clearance,
                verify_keepout_count, verify_keepout_fault_rejected, verify_keepout_list_unchanged,
                verify_keepout_radial_clearance, verify_op_dirty, verify_op_holds_local_keepout,
                verify_op_keepout_link, verify_op_no_local_keepout, verify_setup_ops_clean,
            },
            op_config::{
                verify_active_op_received_advisor_fix,
                verify_embedded_cutter_stores_concrete_preset, verify_manual_holding_tab,
                verify_op_config_unchanged, verify_op_fault_rejected,
                verify_op_feed_overrides_cleared, verify_op_holds_sketch_selection,
                verify_op_preset_matches_material, verify_op_selects_saved_preset,
                verify_op_stepdown, verify_op_uses_embedded_tool, verify_suppressed_op_unchanged,
            },
            setup_config::{
                verify_rel_box_side_allowances, verify_rel_box_top_allowance, verify_rel_cyl_axial,
                verify_rel_cyl_radial, verify_rotary_chuck_diameter,
                verify_rotary_clearance_offset, verify_rotary_simultaneous,
                verify_setup_config_unchanged, verify_setup_fault_rejected, verify_setup_ops_dirty,
                verify_setup_post_profile,
            },
        },
        params::{P55KeepOutFault, P55OpConfigFault, P55SetupConfigFault},
    },
};

fn sample_project() -> ProjectDocument {
    let mut proj = ProjectDocument::new("P55 Negative Test");
    let Some(flat) = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    else {
        panic!("starter flat endmill missing");
    };
    let tid = flat.id.clone();
    proj.tools.push(flat);
    let mut op = Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D);
    op.tool_id = Some(tid);
    op.runtime_status = OperationStatus::Dirty;
    proj.setups[0].operations.push(op);
    proj
}

#[test]
fn d1_stock_and_rotary_and_post_verifiers_reject_defects() {
    let mut proj = sample_project();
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

    proj.setups[0].post_profile = "linuxcnc".to_string();
    assert!(verify_setup_post_profile(&proj, 0, "linuxcnc").is_ok());
    assert!(verify_setup_post_profile(&proj, 0, "grbl").is_err());

    assert!(verify_setup_ops_dirty(&proj, 0, "upstream").is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_setup_ops_dirty(&proj, 0, "upstream").is_err());
}

#[test]
fn d1_setup_fault_verifiers_reject_missing_or_wrong_errors_and_mutation() {
    let mut proj = sample_project();
    let before = SetupConfigSnapshot::from_setup(&proj.setups[0]);
    let ok = P55SetupFaultObs {
        fault: P55SetupConfigFault::BlankPostProfile,
        rejected: true,
        error_message: "post profile must not be empty".to_string(),
        before: before.clone(),
        after: before.clone(),
    };
    assert!(verify_setup_fault_rejected(&ok, P55SetupConfigFault::BlankPostProfile).is_ok());
    assert!(verify_setup_config_unchanged(&ok).is_ok());

    let not_rej = P55SetupFaultObs {
        rejected: false,
        ..ok.clone()
    };
    assert!(verify_setup_fault_rejected(&not_rej, P55SetupConfigFault::BlankPostProfile).is_err());

    let wrong_msg = P55SetupFaultObs {
        error_message: "unrelated failure".to_string(),
        ..ok.clone()
    };
    assert!(
        verify_setup_fault_rejected(&wrong_msg, P55SetupConfigFault::BlankPostProfile).is_err()
    );

    proj.setups[0].post_profile = "mutated".to_string();
    let mutated = P55SetupFaultObs {
        after: SetupConfigSnapshot::from_setup(&proj.setups[0]),
        ..ok
    };
    assert!(verify_setup_config_unchanged(&mutated).is_err());
}

#[test]
fn d3_keepout_verifiers_reject_defects() {
    let mut proj = sample_project();
    let mut s2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    let mut clean_op = Operation::new("op_s2", "Face 2", OperationKind::Facing);
    clean_op.runtime_status = OperationStatus::Clean;
    s2.operations.push(clean_op);
    proj.setups.push(s2);

    let sel = GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_1".to_string(),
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
        .push("ko_1".to_string());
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
        fault: P55KeepOutFault::NegativeKeepOutClearance,
        rejected: true,
        error_message: "radial clearance must not be negative".to_string(),
        before: before.clone(),
        after: before,
    };
    assert!(verify_keepout_fault_rejected(&ok, P55KeepOutFault::NegativeKeepOutClearance).is_ok());
    assert!(verify_keepout_list_unchanged(&ok).is_ok());
    let mut bad_after = ok.after.clone();
    bad_after.clear();
    let mutated = P55KeepOutFaultObs {
        after: bad_after,
        ..ok.clone()
    };
    assert!(verify_keepout_list_unchanged(&mutated).is_err());
    let not_rej = P55KeepOutFaultObs {
        rejected: false,
        ..ok
    };
    assert!(
        verify_keepout_fault_rejected(&not_rej, P55KeepOutFault::NegativeKeepOutClearance).is_err()
    );
}

#[test]
fn d2_operation_config_tabs_advisor_and_preset_verifiers_reject_defects() {
    let mut proj = sample_project();
    let tid = proj.tools[0].id.clone();

    proj.setups[0].operations[0].passes.max_stepdown = ParamLength::from_mm(2.25);
    assert!(verify_op_stepdown(&proj, 0, 0, 2.25).is_ok());
    assert!(verify_op_stepdown(&proj, 0, 0, 1.5).is_err());

    assert!(verify_op_uses_embedded_tool(&proj, 0, 0, &tid).is_ok());
    assert!(verify_op_uses_embedded_tool(&proj, 0, 0, &ToolId("other".to_string())).is_err());

    // Preset matching verifier rejects wrong/missing preset
    proj.setups[0].operations[0].preset_id = Some("wrong_preset".to_string());
    assert!(verify_op_preset_matches_material(&proj, 0, 0).is_err());

    // Selection verifier rejects missing or wrong sketch ID
    assert!(verify_op_holds_sketch_selection(&proj, 0, 0, "sk_alt").is_err());
    proj.setups[0].operations[0]
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_alt".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    assert!(verify_op_holds_sketch_selection(&proj, 0, 0, "sk_alt").is_ok());
    assert!(verify_op_holds_sketch_selection(&proj, 0, 0, "sk_other").is_err());

    // Manual holding tab verifier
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

    // Advisor fix & suppressed-op protection verifiers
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

    // Concrete derived preset & feed overrides verifiers
    let mat = proj.effective_workpiece_material();
    let mut concrete = derive_preset_for_material(&proj.tools[0], &mat, Some(24_000.0));
    concrete.id = "derived_al6061".to_string();
    proj.tools[0].presets.push(concrete);
    proj.setups[0].operations[0].preset_id = Some("derived_al6061".to_string());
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

    // D2 fault rejection & immutability verifiers
    let snap = OperationConfigSnapshot::from_operation(&proj.setups[0].operations[0]);
    let ok_fault = P55OpFaultObs {
        fault: P55OpConfigFault::IncompatibleCutterKind,
        rejected: true,
        error_message: "cutter kind is incompatible with Pocket2D".to_string(),
        before_op: snap.clone(),
        after_op: snap,
        before_op_count: 2,
        after_op_count: 2,
    };
    assert!(verify_op_fault_rejected(&ok_fault, P55OpConfigFault::IncompatibleCutterKind).is_ok());
    assert!(verify_op_config_unchanged(&ok_fault).is_ok());
    let mutated_count = P55OpFaultObs {
        after_op_count: 3,
        ..ok_fault.clone()
    };
    assert!(verify_op_config_unchanged(&mutated_count).is_err());
    let not_rej = P55OpFaultObs {
        rejected: false,
        ..ok_fault
    };
    assert!(verify_op_fault_rejected(&not_rej, P55OpConfigFault::IncompatibleCutterKind).is_err());
}
