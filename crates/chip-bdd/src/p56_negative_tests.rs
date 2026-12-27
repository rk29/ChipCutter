//! Deterministic negative-assertion unit tests for every Phase 56 (`p56-m5`) `Then` verifier.
//!
//! Proves that every new verification helper fails deterministically on mismatched chuck length,
//! fixture counts, duplicate fixture IDs, dangling op or keep-out fixture references, missed
//! dirty invalidation, stale locating-pin WCS origin, wrong duplicate insertion order or reorder
//! position, mismatched plate clamp bolt diameter or strap height, wrong locating-pin grid slot,
//! duplicate setup/sketch IDs, unassigned or incompatible wizard cutters, non-mirrored placement
//! or mismatched mirrored AABB, wrong setup model pose, overlapping arranged parts, unaligned
//! min-Y parts, incomplete 4-quadrant mirror orientations, surviving sheet-nest summaries,
//! out-of-sheet nested copies, missing error rejection, or mutated state after rejection.

use std::collections::BTreeMap;

use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset,
    GrainDirectionRule, GridCoord, Operation, OperationKind, OperationStatus, PartPatternSpec,
    PartSelector, PinWcsZDatum, Setup, SetupModelTransform, SetupPartPlacement, SharedAvoidRegion,
    SheetNestQuantity, SheetNestSpec, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_project::ProjectDocument;
use chip_sketch::SketchLayer;
use chip_tools::{CutterGeometry, default_starter_tool_library};

use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::p56_types::{
        P56FixtureFaultObs, P56PlacementFaultObs, P56PlateFaultObs, PlateHardwareSnapshot,
    },
    steps::{
        p56_command_parity::{
            placement_and_nesting::{
                verify_4_mirrored_quadrant_instances, verify_arranged_parts_gap,
                verify_mirrored_part_bounds, verify_nested_placements_inside_sheet,
                verify_part_mirrored_shift, verify_parts_share_min_y,
                verify_placement_fault_rejected, verify_placements_unchanged,
                verify_setup_model_pose_xy, verify_setup_pattern_count,
                verify_setup_placement_count, verify_sheet_nest_summary_presence,
            },
            plate_and_wizards::{
                verify_plate_clamp_bolt_diameter, verify_plate_clamp_count,
                verify_plate_clamp_strap_height, verify_plate_fault_rejected,
                verify_plate_hardware_unchanged, verify_plate_pin_count, verify_plate_pin_grid,
                verify_project_at_least_setups, verify_unique_setup_and_sketch_ids,
                verify_wcs_references_pin, verify_wizard_ops_have_compatible_cutters,
            },
            workholding::{
                verify_duplicated_fixture_sits_after_first, verify_fixture_appears_first,
                verify_fixture_fault_rejected, verify_fixture_list_unchanged, verify_op_dirty,
                verify_op_has_no_dangling_fixture_ref, verify_rotary_chuck_length,
                verify_setup_fixture_count, verify_setup_fixtures_distinct_ids,
                verify_shared_keepout_no_dangling_fixture_ref,
                verify_shared_keepout_references_fixture, verify_wcs_reverted_to_stock_box,
            },
        },
        params::{P56PlacementFault, P56PlateHardwareFault, P56WorkholdingFixtureFault},
    },
};

fn base_project() -> ProjectDocument {
    let mut proj = ProjectDocument::new("P56 Negative Test");
    let Some(flat) = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    else {
        panic!("starter flat endmill missing");
    };
    let Some(drill) = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
    else {
        panic!("starter drill missing");
    };
    let flat_id = flat.id.clone();
    proj.tools.push(flat);
    proj.tools.push(drill);
    let mut op = Operation::new("op_1", "Rough", OperationKind::Pocket2D);
    op.tool_id = Some(flat_id);
    op.runtime_status = OperationStatus::Dirty;
    proj.setups[0].operations.push(op);
    proj
}

#[test]
fn d4_workholding_fixture_verifiers_reject_defects() {
    let mut proj = base_project();
    proj.setups[0].rotary.chuck_length = ParamLength::from_mm(48.0);
    assert!(verify_rotary_chuck_length(&proj, 0, 48.0).is_ok());
    assert!(verify_rotary_chuck_length(&proj, 0, 52.0).is_err());

    proj.setups[0]
        .fixtures
        .push(FixtureBody::default_vise("fix_1", "Vise 1"));
    proj.setups[0]
        .fixtures
        .push(FixtureBody::default_vise("fix_1_dup", "Vise 1 (Copy)"));
    assert!(verify_setup_fixture_count(&proj, 0, 2).is_ok());
    assert!(verify_setup_fixture_count(&proj, 0, 1).is_err());
    assert!(verify_setup_fixtures_distinct_ids(&proj, 0, 2).is_ok());
    assert!(verify_duplicated_fixture_sits_after_first(&proj, 0, "fix_1", "fix_1_dup").is_ok());
    assert!(verify_duplicated_fixture_sits_after_first(&proj, 0, "fix_1", "wrong_id").is_err());
    assert!(verify_fixture_appears_first(&proj, 0, "fix_1").is_ok());
    assert!(verify_fixture_appears_first(&proj, 0, "fix_1_dup").is_err());

    proj.setups[0].fixtures[1].id = "fix_1".to_string();
    assert!(verify_setup_fixtures_distinct_ids(&proj, 0, 2).is_err());

    assert!(verify_op_dirty(&proj, 0, 0, "roughing").is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_op_dirty(&proj, 0, 0, "roughing").is_err());

    proj.setups[0].operations[0]
        .avoid
        .fixture_ids
        .push("removed_vise".to_string());
    assert!(verify_op_has_no_dangling_fixture_ref(&proj, 0, 0, "removed_vise").is_err());
    proj.setups[0].operations[0].avoid.fixture_ids.clear();
    assert!(verify_op_has_no_dangling_fixture_ref(&proj, 0, 0, "removed_vise").is_ok());

    let mut ko = SharedAvoidRegion::new("ko_1", "Guard");
    ko.fixture_ids.push("fix_1".to_string());
    proj.avoid_regions.push(ko);
    assert!(verify_shared_keepout_references_fixture(&proj, "ko_1", "fix_1").is_ok());
    assert!(verify_shared_keepout_references_fixture(&proj, "ko_1", "missing").is_err());
    assert!(verify_shared_keepout_no_dangling_fixture_ref(&proj, "ko_1", "fix_1").is_err());
    assert!(verify_shared_keepout_no_dangling_fixture_ref(&proj, "ko_1", "removed_vise").is_ok());

    assert!(verify_wcs_reverted_to_stock_box(&proj, 0).is_ok());
    proj.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_1".to_string(),
        pin_id: "pin_1".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    assert!(verify_wcs_reverted_to_stock_box(&proj, 0).is_err());

    let before = proj.setups[0].fixtures.clone();
    let ok = P56FixtureFaultObs {
        fault: P56WorkholdingFixtureFault::BlankFixtureName,
        rejected: true,
        error_message: "fixture name must not be empty".to_string(),
        before: before.clone(),
        after: before,
    };
    assert!(
        verify_fixture_fault_rejected(&ok, P56WorkholdingFixtureFault::BlankFixtureName).is_ok()
    );
    assert!(verify_fixture_list_unchanged(&ok).is_ok());
    let mut bad = ok.clone();
    bad.rejected = false;
    assert!(
        verify_fixture_fault_rejected(&bad, P56WorkholdingFixtureFault::BlankFixtureName).is_err()
    );
    let mut mutated = ok;
    mutated.after.pop();
    assert!(verify_fixture_list_unchanged(&mutated).is_err());
}

#[test]
fn d4_plate_hardware_and_wizard_verifiers_reject_defects() {
    let mut proj = base_project();
    let mut plate =
        FixtureBody::default_fixture_plate("plate_1", "Plate 1", FixturePlatePreset::SmwMetric20mm);
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Pin 1",
            GridCoord::new(3, 4),
            6.0,
            10.0,
            true,
        ));
        let mut clamp =
            FixturePlateClamp::default_at("c_1", "Clamp 1", GridCoord::new(0, 0), 0.0, 6.0);
        clamp.bolt_diameter = ParamLength::from_mm(6.0);
        clamp.strap_height = ParamLength::from_mm(14.0);
        clamps.push(clamp);
    }
    proj.setups[0].fixtures.push(plate);

    assert!(verify_plate_clamp_count(&proj, 0, 0, 1).is_ok());
    assert!(verify_plate_clamp_count(&proj, 0, 0, 0).is_err());
    assert!(verify_plate_clamp_bolt_diameter(&proj, 0, 0, 0, 6.0).is_ok());
    assert!(verify_plate_clamp_bolt_diameter(&proj, 0, 0, 0, 14.0).is_err());
    assert!(verify_plate_clamp_strap_height(&proj, 0, 0, 0, 14.0).is_ok());
    assert!(verify_plate_clamp_strap_height(&proj, 0, 0, 0, 6.0).is_err());
    assert!(verify_plate_pin_grid(&proj, 0, 0, 0, 3, 4).is_ok());
    assert!(verify_plate_pin_grid(&proj, 0, 0, 0, 4, 3).is_err());
    assert!(verify_plate_pin_count(&proj, 0, 0, 1).is_ok());
    assert!(verify_plate_pin_count(&proj, 0, 0, 0).is_err());

    proj.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_1".to_string(),
        pin_id: "pin_1".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    assert!(verify_wcs_references_pin(&proj, 0, "plate_1", "pin_1").is_ok());
    assert!(verify_wcs_references_pin(&proj, 0, "plate_1", "pin_2").is_err());

    assert!(verify_unique_setup_and_sketch_ids(&proj).is_ok());
    proj.sketches
        .push(SketchLayer::new("sk_1", "S1", "setup_1"));
    proj.sketches
        .push(SketchLayer::new("sk_1", "S1 dup", "setup_1"));
    assert!(verify_unique_setup_and_sketch_ids(&proj).is_err());
    proj.sketches.pop();

    assert!(verify_wizard_ops_have_compatible_cutters(&proj, &["op_1".to_string()]).is_ok());
    assert!(verify_wizard_ops_have_compatible_cutters(&proj, &[]).is_err());
    // Assigning a twist drill to Pocket2D must fail compatibility verifier.
    let drill_id = proj.tools[1].id.clone();
    proj.setups[0].operations[0].tool_id = Some(drill_id);
    assert!(verify_wizard_ops_have_compatible_cutters(&proj, &["op_1".to_string()]).is_err());

    assert!(verify_project_at_least_setups(&proj, 1).is_ok());
    assert!(verify_project_at_least_setups(&proj, 3).is_err());
    proj.setups
        .push(Setup::new("setup_2", "S2", WorkOffsetSlot::G55));
    proj.setups
        .push(Setup::new("setup_3", "S3", WorkOffsetSlot::G56));
    assert!(verify_project_at_least_setups(&proj, 3).is_ok());

    let snap = PlateHardwareSnapshot::from_project(&proj, 0, 0);
    let ok = P56PlateFaultObs {
        fault: P56PlateHardwareFault::UnknownHardwareId,
        rejected: true,
        error_message: "plate hardware not found".to_string(),
        before: snap.clone(),
        after: snap,
    };
    assert!(verify_plate_fault_rejected(&ok, P56PlateHardwareFault::UnknownHardwareId).is_ok());
    assert!(verify_plate_hardware_unchanged(&ok).is_ok());
    let mut bad = ok.clone();
    bad.error_message = "something unrelated".to_string();
    assert!(verify_plate_fault_rejected(&bad, P56PlateHardwareFault::UnknownHardwareId).is_err());
    let mut mutated = ok;
    mutated.after.pins.clear();
    assert!(verify_plate_hardware_unchanged(&mutated).is_err());
}

#[test]
fn d5_placement_pattern_and_nesting_verifiers_reject_defects() {
    let mut proj = base_project();
    let Ok(step_str) =
        build_parametric_plate_step("p56_neg.step", [40.0, 25.0, 10.0], 0.0, &[], &[], false)
    else {
        panic!("plate step generation failed");
    };
    let Ok(doc) = chip_cad::load_model_bytes_cad_doc("p56_neg.step", step_str.as_bytes(), None)
    else {
        panic!("plate step load failed");
    };
    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), doc.clone());
    part_cads.insert("model_2".to_string(), doc.clone());

    let mut pl1 = SetupPartPlacement::new("model_1");
    pl1.mirror_x = true;
    pl1.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [10.0, 15.0, 0.0]);
    let expected_bb = pl1.posed_aabb_for_doc(&doc, &[]);
    proj.setups[0].part_placements = vec![pl1.clone()];

    assert!(verify_part_mirrored_shift(&proj, 0, 10.0, 15.0).is_ok());
    assert!(verify_part_mirrored_shift(&proj, 0, 12.0, 15.0).is_err());
    let obs_min = [expected_bb.min.x, expected_bb.min.y, expected_bb.min.z];
    let obs_max = [expected_bb.max.x, expected_bb.max.y, expected_bb.max.z];
    assert!(
        verify_mirrored_part_bounds(&proj, 0, &part_cads, Some(obs_min), Some(obs_max)).is_ok()
    );
    assert!(
        verify_mirrored_part_bounds(
            &proj,
            0,
            &part_cads,
            Some([obs_min[0] + 5.0, obs_min[1], obs_min[2]]),
            Some(obs_max)
        )
        .is_err()
    );

    proj.setups[0].model_transform =
        SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [8.0, 12.0, 0.0]);
    assert!(verify_setup_model_pose_xy(&proj, 0, 8.0, 12.0).is_ok());
    assert!(verify_setup_model_pose_xy(&proj, 0, 12.0, 8.0).is_err());

    let mut p_a = SetupPartPlacement::new("model_1");
    p_a.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [5.0, 5.0, 0.0]);
    let mut p_b = SetupPartPlacement::new("model_2");
    p_b.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [55.0, 5.0, 0.0]);
    proj.setups[0].part_placements = vec![p_a.clone(), p_b.clone()];
    assert!(verify_arranged_parts_gap(&proj, 0, &part_cads, 10.0).is_ok());
    assert!(verify_arranged_parts_gap(&proj, 0, &part_cads, 20.0).is_err());
    assert!(verify_parts_share_min_y(&proj, 0, &part_cads).is_ok());
    proj.setups[0].part_placements[1].transform.translate_mm[1] = 20.0;
    assert!(verify_parts_share_min_y(&proj, 0, &part_cads).is_err());

    let make_q = |mx: bool, my: bool, id: Option<&str>| {
        let mut p = SetupPartPlacement::new("model_1");
        p.mirror_x = mx;
        p.mirror_y = my;
        p.instance_id = id.map(str::to_string);
        p
    };
    proj.setups[0].part_placements = vec![
        make_q(false, false, None),
        make_q(true, false, Some("mx")),
        make_q(false, true, Some("my")),
        make_q(true, true, Some("mxy")),
    ];
    assert!(verify_4_mirrored_quadrant_instances(&proj, 0).is_ok());
    proj.setups[0].part_placements[3].mirror_y = false;
    assert!(verify_4_mirrored_quadrant_instances(&proj, 0).is_err());

    assert!(verify_setup_pattern_count(&proj, 0, 0).is_ok());
    proj.setups[0].part_patterns.push(PartPatternSpec::Mirror {
        pattern_id: "p1".to_string(),
        source: PartSelector::whole_model("model_1"),
        plane: chip_cam::MirrorPlane::Yz,
        offset_mm: -2.0,
        keep_original: true,
    });
    assert!(verify_setup_pattern_count(&proj, 0, 0).is_err());

    assert!(verify_sheet_nest_summary_presence(&proj, 0, false).is_ok());
    assert!(verify_sheet_nest_summary_presence(&proj, 0, true).is_err());
    proj.setups[0].sheet_nest = Some(SheetNestSpec {
        sheet_width_mm: 200.0,
        sheet_height_mm: 100.0,
        border_margin_mm: 5.0,
        part_spacing_mm: 6.0,
        tool_diameter_mm: None,
        grain_rule: GrainDirectionRule::Locked0,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![SheetNestQuantity {
            part: PartSelector::whole_model("model_1"),
            quantity: 2,
        }],
    });
    assert!(verify_sheet_nest_summary_presence(&proj, 0, true).is_ok());
    assert!(verify_sheet_nest_summary_presence(&proj, 0, false).is_err());

    proj.setups[0].part_placements = vec![p_a, p_b];
    assert!(verify_nested_placements_inside_sheet(&proj, 0, &part_cads, 2, 200.0, 100.0).is_ok());
    assert!(verify_nested_placements_inside_sheet(&proj, 0, &part_cads, 2, 60.0, 100.0).is_err());
    assert!(verify_setup_placement_count(&proj, 0, 2).is_ok());
    assert!(verify_setup_placement_count(&proj, 0, 1).is_err());

    let before = proj.setups[0].part_placements.clone();
    let ok = P56PlacementFaultObs {
        fault: P56PlacementFault::UnknownPatternId,
        rejected: true,
        error_message: "pattern 'missing' not found".to_string(),
        before: before.clone(),
        after: before,
    };
    assert!(verify_placement_fault_rejected(&ok, P56PlacementFault::UnknownPatternId).is_ok());
    assert!(verify_placements_unchanged(&ok).is_ok());
    let mut bad = ok.clone();
    bad.rejected = false;
    assert!(verify_placement_fault_rejected(&bad, P56PlacementFault::UnknownPatternId).is_err());
    let mut mutated = ok;
    mutated.after.pop();
    assert!(verify_placements_unchanged(&mutated).is_err());
}
