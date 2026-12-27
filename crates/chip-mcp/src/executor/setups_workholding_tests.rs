//! Unit tests for D4 workholding/wizard and D5 placement/arrange/align MCP handlers.

use std::collections::BTreeSet;

use super::*;
use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    Operation, OperationKind, OperationStatus, PinWcsZDatum, RestMachiningMode, Setup,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_project::{ModelEntry, ModelRole};

fn make_session_with_bracket() -> (ProjectSession, LoadedCadAssets) {
    let step_text =
        chip_fixtures::sample_multi_feature_bracket_step(false).expect("bracket sample step");
    let cad = MonstertruckKernel
        .load_step_bytes("part_a.step", step_text.as_bytes(), 0.05)
        .expect("load bracket step");

    let mut doc = ProjectDocument::new("Workholding & Placement MCP Unit Test");
    for t in chip_tools::default_starter_tool_library().tools {
        doc.ensure_tool_embedded(&t);
    }
    doc.models
        .push(ModelEntry::new("part_a", "part_a.step", ""));

    let mut op_rough = Operation::new("op_rough", "Rough", OperationKind::Pocket2D);
    op_rough.runtime_status = OperationStatus::Clean;
    let mut op_rest = Operation::new("op_rest", "Rest", OperationKind::Pocket2D);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op_rest.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op_rough);
    doc.setups[0].operations.push(op_rest);

    // Downstream carryover setup
    let mut s2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op_s2 = Operation::new("op_s2", "Op S2", OperationKind::Facing);
    op_s2.runtime_status = OperationStatus::Clean;
    s2.operations.push(op_s2);
    doc.setups.push(s2);

    let mut assets = LoadedCadAssets::default();
    assets.set_part("part_a", cad);
    (ProjectSession::new(doc), assets)
}

#[test]
fn plate_clamp_preserves_distinct_bolt_diameter_and_strap_height() {
    let (mut session, assets) = make_session_with_bracket();

    let plate = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "kind": "plate", "plate_preset": "smw_metric" }),
    )
    .expect("add plate");
    let plate_id = plate["fixture_id"].as_str().unwrap().to_string();

    let clamp = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "plate_clamp",
            "fixture_id": plate_id,
            "grid": [0, 0],
            "bolt_diameter_mm": 6.0,
            "strap_height_mm": 14.0
        }),
    )
    .expect("add plate_clamp");
    assert!((clamp["bolt_diameter_mm"].as_f64().unwrap() - 6.0).abs() < 1e-6);
    assert!((clamp["strap_height_mm"].as_f64().unwrap() - 14.0).abs() < 1e-6);

    let FixtureKind::FixturePlate { clamps, .. } = &session.doc().setups[0].fixtures[0].kind else {
        panic!("expected fixture plate");
    };
    assert_eq!(clamps.len(), 1);
    assert!((clamps[0].bolt_diameter.value_mm - 6.0).abs() < 1e-6);
    assert!((clamps[0].strap_height.value_mm - 14.0).abs() < 1e-6);

    // Omitting bolt_diameter_mm while specifying strap_height_mm=16.0 must keep plate's default
    // M6 socket-head bolt diameter (9.0 mm = 1.5 * 6.0), NOT strap_height_mm (16.0 * 1.5 = 24.0)!
    let clamp2 = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "plate_clamp",
            "fixture_id": plate_id,
            "grid": [2, 0],
            "strap_height_mm": 16.0
        }),
    )
    .expect("add second plate_clamp");
    assert!((clamp2["bolt_diameter_mm"].as_f64().unwrap() - 9.0).abs() < 1e-6);
    assert!((clamp2["strap_height_mm"].as_f64().unwrap() - 16.0).abs() < 1e-6);
}

#[test]
fn model_fixture_unique_ids_after_deletion_and_carryover_dirtying() {
    let (mut session, assets) = make_session_with_bracket();
    session
        .execute(ProjectCommand::AddModel {
            entry: ModelEntry {
                role: ModelRole::Fixture,
                ..ModelEntry::new("jig_mesh", "jig.stl", "")
            },
            explicit_id: Some("jig_mesh".to_string()),
            insert_at: None,
            upsert: false,
            record_undo: false,
            undo_label: None,
        })
        .expect("add jig fixture model");

    let f1 = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "kind": "model", "model_id": "jig_mesh" }),
    )
    .expect("add model fixture 1");
    let f2 = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "kind": "model", "model_id": "jig_mesh" }),
    )
    .expect("add model fixture 2");
    assert_ne!(f1["fixture_id"], f2["fixture_id"]);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Remove first fixture, then add another: ID must NOT collide with f2!
    let _ = tool_workholding_remove(
        &mut session,
        &json!({ "fixture": f1["fixture_id"].as_str().unwrap() }),
    )
    .expect("remove f1");
    let f3 = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "kind": "model", "model_id": "jig_mesh" }),
    )
    .expect("add model fixture 3");
    let ids: BTreeSet<&str> = session.doc().setups[0]
        .fixtures
        .iter()
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(ids.len(), 2, "fixture IDs must stay unique after deletion");
    assert_ne!(f2["fixture_id"], f3["fixture_id"]);
}

#[test]
fn workholding_remove_prunes_refs_resets_datum_pin_and_supports_undo() {
    let (mut session, assets) = make_session_with_bracket();

    let plate = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "kind": "plate", "plate_preset": "smw_metric" }),
    )
    .expect("add plate");
    let plate_id = plate["fixture_id"].as_str().unwrap().to_string();
    let pin = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "pin",
            "fixture_id": plate_id,
            "grid": [1, 0],
            "is_reference_datum": true
        }),
    )
    .expect("add pin");
    let pin_id = pin["pin_id"].as_str().unwrap().to_string();

    // Bind op avoid fixture_ids, shared keep-out region, and WCS FixtureDatumPin, then mark Clean
    {
        let mut updated_op = session.doc().setups[0].operations[0].clone();
        updated_op.avoid.fixture_ids.push(plate_id.clone());
        session
            .execute(ProjectCommand::UpdateOperationConfig {
                setup_idx: 0,
                op_idx: 0,
                operation: Box::new(updated_op),
                embed_tools: Vec::new(),
                undo_label: None,
            })
            .expect("attach fixture avoid to op");
        session
            .execute(ProjectCommand::AddSharedKeepOut {
                id: Some("ko_plate".to_string()),
                name: Some("Plate Keepout".to_string()),
                selections: Vec::new(),
                fixture_ids: vec![plate_id.clone()],
                radial_clearance: None,
                axial_clearance: None,
                suppressed: false,
                insert_at: None,
                link_to_op: Some((0, 0)),
            })
            .expect("add shared keepout referencing plate");
        let mut wcs = session.doc().setups[0].wcs.clone();
        wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: plate_id.clone(),
            pin_id: pin_id.clone(),
            z_datum: PinWcsZDatum::StockTop,
        };
        session
            .execute(ProjectCommand::ConfigureSetupWcs {
                setup_idx: 0,
                wcs_slot: None,
                wcs: Some(Box::new(wcs)),
                heights: None,
                emit_probe_datum_macro: None,
            })
            .expect("set WCS to FixtureDatumPin");
        let counts: Vec<usize> = session
            .doc()
            .setups
            .iter()
            .map(|s| s.operations.len())
            .collect();
        for (si, op_count) in counts.into_iter().enumerate() {
            for oi in 0..op_count {
                session.set_operation_runtime_status(si, oi, OperationStatus::Clean);
            }
        }
    }
    let undo_before = session.undo_len();

    // 1. Remove plate pin first -> resets WCS datum pin + marks setup & carryover dirty!
    let rem_pin = tool_workholding_remove(
        &mut session,
        &json!({ "fixture": plate_id, "hardware_id": pin_id }),
    )
    .expect("remove plate pin");
    assert_eq!(rem_pin["cleared_wcs_pin_datum"], json!(true));
    assert!(!matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin { .. }
    ));
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(session.undo_len(), undo_before + 1);

    // Undo restores both pin and FixtureDatumPin WCS origin!
    assert!(session.undo().is_some());
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin { .. }
    ));

    // 2. Remove the entire fixture plate -> prunes op + keep-out + WCS refs & marks Rest + carryover dirty!
    let rem_fix = tool_workholding_remove(&mut session, &json!({ "fixture": plate_id }))
        .expect("remove fixture plate");
    assert_eq!(rem_fix["cleared_wcs_pin_datum"], json!(true));
    assert!(session.doc().setups[0].fixtures.is_empty());
    assert!(
        session.doc().setups[0].operations[0]
            .avoid
            .fixture_ids
            .is_empty()
    );
    assert!(session.doc().avoid_regions[0].fixture_ids.is_empty());
    assert!(!matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin { .. }
    ));
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Undo restores fixture plate, keep-out ref, and WCS datum pin!
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].fixtures.len(), 1);
    assert_eq!(session.doc().avoid_regions[0].fixture_ids, vec![plate_id]);
}

#[test]
fn invalid_plate_slot_rejects_with_zero_mutation_and_zero_undo() {
    let (mut session, assets) = make_session_with_bracket();
    // Alternating checkerboard plate: (0,0) is Threaded-only, (1,0) is ReamedDowel-only!
    let plate = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "kind": "plate", "plate_preset": "smw_imperial" }),
    )
    .expect("add alternating plate");
    let plate_id = plate["fixture_id"].as_str().unwrap().to_string();
    let undo_after_plate = session.undo_len();

    // Wrong hole kind: (0,0) on alternating plate is threaded-only, not dowel!
    let err_pin_kind = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "pin",
            "fixture_id": plate_id,
            "grid": [0, 0],
            "snap_to_nearest_valid": false
        }),
    );
    assert!(err_pin_kind.is_err());
    assert_eq!(session.undo_len(), undo_after_plate);

    // Wrong hole kind: (1,0) on alternating plate is dowel-only, not threaded!
    let err_clamp_kind = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "plate_clamp",
            "fixture_id": plate_id,
            "grid": [1, 0],
            "snap_to_nearest_valid": false
        }),
    );
    assert!(err_clamp_kind.is_err());
    assert_eq!(session.undo_len(), undo_after_plate);

    // Valid pin at (1,0), then duplicate occupancy at (1,0) rejected with zero Undo!
    let pin1 = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "pin",
            "fixture_id": plate_id,
            "pin_id": "pin_ref",
            "grid": [1, 0],
            "snap_to_nearest_valid": false
        }),
    )
    .expect("valid dowel pin at (1,0)");
    assert_eq!(pin1["pin_id"], json!("pin_ref"));
    let undo_after_pin1 = session.undo_len();

    let err_dup_slot = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "pin",
            "fixture_id": plate_id,
            "grid": [1, 0],
            "snap_to_nearest_valid": false
        }),
    );
    assert!(err_dup_slot.is_err());
    assert_eq!(session.undo_len(), undo_after_pin1);

    // Duplicate hardware ID rejected with zero Undo!
    let err_dup_id = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "pin",
            "fixture_id": plate_id,
            "pin_id": "pin_ref",
            "grid": [-1, 0],
            "snap_to_nearest_valid": false
        }),
    );
    assert!(err_dup_id.is_err());
    assert_eq!(session.undo_len(), undo_after_pin1);

    let FixtureKind::FixturePlate { pins, clamps, .. } = &session.doc().setups[0].fixtures[0].kind
    else {
        panic!("expected fixture plate");
    };
    assert_eq!(pins.len(), 1);
    assert!(clamps.is_empty());
}

#[test]
fn repeated_workholding_wizard_allocates_unique_ids_and_assigns_tools() {
    let (mut session, assets) = make_session_with_bracket();
    let ctx = McpSessionContext::default();

    let w1 = tool_workholding_wizard(
        &mut session,
        &assets,
        &ctx,
        &json!({ "wizard": "flip_jig", "flip_axis": "x" }),
    )
    .expect("first flip_jig wizard");
    let w2 = tool_workholding_wizard(
        &mut session,
        &assets,
        &ctx,
        &json!({ "wizard": "flip_jig", "flip_axis": "x" }),
    )
    .expect("second flip_jig wizard");

    assert_ne!(w1["created_setup_id"], w2["created_setup_id"]);
    assert_ne!(w1["pin_sketch_id"], w2["pin_sketch_id"]);

    let setup_ids: BTreeSet<&str> = session.doc().setups.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(setup_ids.len(), session.doc().setups.len());
    let sketch_ids: BTreeSet<&str> = session
        .doc()
        .sketches
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(sketch_ids.len(), session.doc().sketches.len());

    let created_op_ids: Vec<&str> = w1["created_op_ids"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        !created_op_ids.is_empty(),
        "flip_jig wizard must create dowel-pin operation(s)"
    );
    for op_id in created_op_ids {
        let op = session
            .doc()
            .setups
            .iter()
            .flat_map(|s| s.operations.iter())
            .find(|o| o.id == op_id)
            .expect("created wizard op present in project");
        assert!(
            op.tool_id.is_some(),
            "wizard op '{op_id}' must have an auto-picked compatible cutter"
        );
    }
}

#[test]
fn setup_set_part_pose_mirrored_aabb_and_carryover_dirtying() {
    let (mut session, assets) = make_session_with_bracket();
    let cad = assets.part_cads.get("part_a").unwrap();

    let res = tool_setup_set_part_pose(
        &mut session,
        &assets,
        &json!({
            "part": "part_a",
            "mirror_x": true,
            "translate_mm": [25.0, 10.0, 5.0],
            "center_xy": true,
            "drop_z0": true
        }),
    )
    .expect("mirrored part pose");
    assert_eq!(res["placement"]["mirror_x"], json!(true));
    let pl = &session.doc().setups[0].part_placements[0];
    let expected_aabb = pl
        .transform
        .posed_aabb_for_doc_mirrored(cad, &[], true, false);
    assert!(
        expected_aabb.center().x.abs() < 1e-4,
        "center_xy must center mirrored X"
    );
    assert!(
        expected_aabb.center().y.abs() < 1e-4,
        "center_xy must center mirrored Y"
    );
    assert!(
        expected_aabb.min.z.abs() < 1e-4,
        "drop_z0 must drop mirrored bottom to Z=0"
    );
    assert!((res["posed_aabb_min_mm"][0].as_f64().unwrap() - expected_aabb.min.x).abs() < 1e-6);
    assert!((res["posed_aabb_max_mm"][0].as_f64().unwrap() - expected_aabb.max.x).abs() < 1e-6);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(session.undo_len(), 1);
}

#[test]
fn setup_arrange_align_and_model_pose_validation_and_undo() {
    let (mut session, mut assets) = make_session_with_bracket();
    let cad2 = assets.part_cads.get("part_a").unwrap().clone();
    session
        .execute(ProjectCommand::AddModel {
            entry: ModelEntry::new("part_b", "part_b.step", ""),
            explicit_id: Some("part_b".to_string()),
            insert_at: None,
            upsert: false,
            record_undo: false,
            undo_label: None,
        })
        .expect("add part_b model");
    assets.set_part("part_b", cad2);

    // Negative arrange gap fails with 0 Undo
    assert!(
        tool_setup_arrange_parts(
            &mut session,
            &assets,
            &json!({ "mode": "linear_x", "gap_mm": -3.0 })
        )
        .is_err()
    );
    assert_eq!(session.undo_len(), 0);

    // Valid arrange pushes 1 Undo and supports Undo
    let arr = tool_setup_arrange_parts(
        &mut session,
        &assets,
        &json!({ "mode": "linear_x", "gap_mm": 10.0 }),
    )
    .expect("arrange parts");
    assert_eq!(arr["arranged_parts"].as_array().unwrap().len(), 2);
    assert_eq!(session.undo_len(), 1);

    // Valid align pushes 1 Undo
    let aln = tool_setup_align_parts(
        &mut session,
        &assets,
        &json!({ "align": "center_y", "parts": ["part_a", "part_b"] }),
    )
    .expect("align parts");
    assert_eq!(aln["aligned_parts"].as_array().unwrap().len(), 2);
    assert_eq!(session.undo_len(), 2);

    // Model pose translation pushes 1 Undo and supports Undo
    let mp = tool_setup_set_model_pose(
        &mut session,
        &assets,
        &json!({ "translate_mm": [12.0, -5.0, 0.0] }),
    )
    .expect("model pose");
    assert_eq!(
        mp["model_transform"]["translate_mm"],
        json!([12.0, -5.0, 0.0])
    );
    assert_eq!(session.undo_len(), 3);
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].model_transform.translate_mm,
        [0.0; 3]
    );
}

#[test]
fn workholding_duplicate_reorder_and_rotary_chuck_sync() {
    let (mut session, assets) = make_session_with_bracket();

    let _ = tool_workholding_add(
        &mut session,
        &assets,
        &json!({
            "kind": "rotary",
            "chuck_diameter_mm": 74.0,
            "chuck_length_mm": 52.0
        }),
    )
    .expect("add rotary");
    assert!((session.doc().setups[0].rotary.chuck_diameter.value_mm - 74.0).abs() < 1e-6);
    assert!((session.doc().setups[0].rotary.chuck_length.value_mm - 52.0).abs() < 1e-6);

    let _ =
        tool_workholding_add(&mut session, &assets, &json!({ "kind": "vise" })).expect("add vise");
    let dup = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "action": "duplicate", "fixture_index": 0 }),
    )
    .expect("duplicate fixture 0");
    assert_eq!(dup["fixture_idx"], json!(1));
    assert_eq!(session.doc().setups[0].fixtures.len(), 3);

    let last_id = session.doc().setups[0].fixtures[2].id.clone();
    let reo = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "action": "reorder", "fixture": last_id, "to_slot": 0 }),
    )
    .expect("reorder fixture");
    assert_eq!(reo["to_idx"], json!(0));
    assert_eq!(session.doc().setups[0].fixtures[0].id, last_id);

    // Out-of-range reorder slot rejected with zero Undo change
    let undo_before = session.undo_len();
    let err_slot = tool_workholding_add(
        &mut session,
        &assets,
        &json!({ "action": "reorder", "fixture_index": 0, "to_slot": 99 }),
    );
    assert!(err_slot.is_err());
    assert_eq!(session.undo_len(), undo_before);
}
