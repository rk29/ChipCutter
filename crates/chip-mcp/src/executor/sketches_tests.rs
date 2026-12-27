//! Comprehensive MCP D6 unit tests (`cad_import_2d` append mode & `sketch_manage`) covering
//! custom `.ttf` font preservation across all sketch mutations, collision-free sketch & entity
//! IDs after deletion, legacy `Circle::center_xy` normalization on `move_entity`, 3D face rebind
//! dirtying vs. clean visibility toggle with Undo, zero-scale transform rejection with zero Undo,
//! single & all-sketch `rebuild` dirtying, and Rest + carryover invalidation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("chip_mcp_{prefix}_{}_{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    Contour2DParams, GeometrySelectionItem, Operation, OperationKind, OperationStatus,
    RestMachiningMode, Setup, StrategyParams, WorkOffsetSlot,
};
use chip_math::{DVec2, ParamLength};
use chip_project::{
    ProjectCommand, ProjectDocument, ProjectSession, SketchEntityInsert, ToolpathCache,
};
use chip_sketch::{BUILTIN_DEJAVU_SANS_BOLD_TTF, SketchAnchor, SketchEntity, SketchEntityEntry};
use serde_json::{Value, json};

use super::{LoadedCadAssets, McpSessionContext, McpSessionExecutor};
use crate::protocol::ContentBlock;

fn exec_tool(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    ctx: &mut McpSessionContext,
    name: &str,
    args: Value,
) -> (Value, bool) {
    let mut cache = ToolpathCache::new(64);
    let mut guard = None;
    let res = McpSessionExecutor::execute_tool_in_session(
        session, assets, &mut cache, ctx, &mut guard, name, args,
    )
    .expect("protocol-level MCP call should succeed");
    let text = match res.content.first() {
        Some(ContentBlock::Text { text }) => text.clone(),
        _ => String::new(),
    };
    let parsed = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    (parsed, res.is_error)
}

fn make_wide_advance_ttf() -> Vec<u8> {
    let mut bytes = BUILTIN_DEJAVU_SANS_BOLD_TTF.to_vec();
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut hhea_off = None;
    let mut hmtx_off = None;
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        let tag = &bytes[rec..rec + 4];
        let off = u32::from_be_bytes([
            bytes[rec + 8],
            bytes[rec + 9],
            bytes[rec + 10],
            bytes[rec + 11],
        ]) as usize;
        if tag == b"hhea" {
            hhea_off = Some(off);
        } else if tag == b"hmtx" {
            hmtx_off = Some(off);
        }
    }
    let hhea = hhea_off.expect("hhea table present");
    let hmtx = hmtx_off.expect("hmtx table present");
    let num_hmetrics = u16::from_be_bytes([bytes[hhea + 34], bytes[hhea + 35]]) as usize;
    for i in 0..num_hmetrics {
        let adv_off = hmtx + i * 4;
        let adv = u16::from_be_bytes([bytes[adv_off], bytes[adv_off + 1]]);
        let widened = adv.saturating_mul(2);
        bytes[adv_off..adv_off + 2].copy_from_slice(&widened.to_be_bytes());
    }
    bytes
}

fn write_minimal_rect_dxf(dir: &std::path::Path, filename: &str) -> PathBuf {
    let dxf = "\
0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n\
10\n0.0\n20\n0.0\n\
10\n20.0\n20\n0.0\n\
10\n20.0\n20\n10.0\n\
10\n0.0\n20\n10.0\n\
0\nENDSEC\n0\nEOF\n";
    let p = dir.join(filename);
    std::fs::write(&p, dxf).unwrap();
    p
}

fn make_sketch_carryover_session() -> (ProjectSession, LoadedCadAssets, McpSessionContext) {
    let mut doc = ProjectDocument::new("D6 Sketch Parity");
    let mut op1 = Operation::new("op_sk_1", "Sketch Op 1", OperationKind::Contour2D);
    op1.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sketch_1".to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op1.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
    op1.runtime_status = OperationStatus::Clean;

    let mut op2 = Operation::new("op_rest_2", "Rest Followup", OperationKind::Pocket2D);
    op2.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op2.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op1, op2];

    let mut s2 = Setup::new("setup_2", "Carryover Setup", WorkOffsetSlot::G55);
    s2.carryover_from_setup_id = Some(doc.setups[0].id.clone());
    let mut op3 = Operation::new("op_co_3", "Carryover Op", OperationKind::Facing);
    op3.runtime_status = OperationStatus::Clean;
    s2.operations = vec![op3];
    doc.setups.push(s2);

    let session = ProjectSession::new(doc);
    let assets = LoadedCadAssets::default();
    let ctx = McpSessionContext {
        allow_write: true,
        ..Default::default()
    };
    (session, assets, ctx)
}

#[test]
fn cad_import_2d_append_allocates_collision_free_ids_scales_atomically_and_supports_undo() {
    let tmp = TempTestDir::new("sketches_mcp");
    let dxf_path = write_minimal_rect_dxf(tmp.path(), "rect_20x10.dxf");

    let mut session = ProjectSession::new(ProjectDocument::new("Import 2D Parity"));
    let mut assets = LoadedCadAssets::default();
    let mut ctx = McpSessionContext {
        allow_write: true,
        ..Default::default()
    };

    // Create sketch_1 & sketch_2, then remove sketch_1 so len == 1 while "sketch_2" exists
    let (s1, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "create", "name": "First" }),
    );
    assert!(!is_err, "create 1 failed: {s1}");
    let (s2, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "create", "name": "Second" }),
    );
    assert!(!is_err, "create 2 failed: {s2}");
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "remove_sketch", "sketch": s1["created_sketch_id"] }),
    );
    assert!(!is_err);

    // Zero scale must fail cleanly with zero Undo
    let undo_before_bad = session.undo_len();
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "cad_import_2d",
        json!({
            "path": dxf_path.display().to_string(),
            "new_project": false,
            "scale": 0.0
        }),
    );
    assert!(is_err, "zero scale on cad_import_2d must fail");
    assert_eq!(session.undo_len(), undo_before_bad);

    // Append DXF with 2x scale: must allocate collision-free ID (NOT "sketch_2"!) and scale 40x20 mm
    let (imp, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "cad_import_2d",
        json!({
            "path": dxf_path.display().to_string(),
            "new_project": false,
            "scale": 2.0
        }),
    );
    assert!(!is_err, "cad_import_2d append failed: {imp}");
    let imported_id = imp["sketch_id"].as_str().unwrap();
    assert_ne!(
        imported_id,
        s2["created_sketch_id"].as_str().unwrap(),
        "imported sketch ID must never collide with existing sketch_2 after deletion"
    );
    let w = imp["bounding_box_2d"]["width_mm"].as_f64().unwrap();
    let h = imp["bounding_box_2d"]["height_mm"].as_f64().unwrap();
    assert!((w - 40.0).abs() < 0.1, "expected 40mm width, got {w}");
    assert!((h - 20.0).abs() < 0.1, "expected 20mm height, got {h}");

    // Undo cleanly removes the imported sketch
    assert!(session.undo().is_some());
    assert_eq!(session.doc().sketches.len(), 1);
}

#[test]
fn sketch_manage_preserves_custom_ttf_font_regions_across_all_mutations() {
    let tmp = TempTestDir::new("sketches_mcp");
    let font_path = tmp.path().join("wide_custom.ttf");
    std::fs::write(&font_path, make_wide_advance_ttf()).unwrap();

    let mut session = ProjectSession::new(ProjectDocument::new("Custom Font Parity"));
    let mut assets = LoadedCadAssets::default();
    let mut ctx = McpSessionContext {
        allow_write: true,
        project_dir: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };

    // Baseline width using BuiltinSansBold for "AB"
    let (s_ref, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "create", "name": "Builtin Ref" }),
    );
    assert!(!is_err);
    let ref_id = s_ref["created_sketch_id"].as_str().unwrap().to_string();
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "add_text", "sketch": ref_id, "text": "AB", "height": 10.0 }),
    );
    assert!(!is_err);
    let builtin_width = session.doc().sketches[0]
        .bounding_box_2d()
        .unwrap()
        .size()
        .x;

    // Sketch using the 2x-wide custom .ttf font
    let (s_cust, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "create", "name": "Custom TTF" }),
    );
    assert!(!is_err);
    let sk_id = s_cust["created_sketch_id"].as_str().unwrap().to_string();
    let (txt_res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({
            "action": "add_text",
            "sketch": sk_id,
            "id": "txt_brand",
            "text": "AB",
            "height": 10.0,
            "font": format!("@{}", font_path.display())
        }),
    );
    assert!(!is_err, "add_text custom font failed: {txt_res}");
    assert!(txt_res["region_count"].as_u64().unwrap() >= 2);

    let region_span_x = |doc: &ProjectDocument| -> f64 {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        for reg in &doc.sketches[1].regions {
            for seg in &reg.outer_ccw.segments {
                let p = seg.start();
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
            }
        }
        max_x - min_x
    };

    let custom_w_initial = region_span_x(session.doc());
    assert!(
        custom_w_initial > builtin_width * 1.35,
        "expected custom wide font ({custom_w_initial:.2}) to be significantly wider than builtin ({builtin_width:.2})"
    );

    // Add a helper rect, toggle it to construction, remove it, and rebuild —
    // custom font regions must stay wide (never silently degraded by rebuild_regions(None)!)
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "add_rect", "sketch": sk_id, "id": "helper_rect", "width": 5.0, "height": 5.0 }),
    );
    assert!(!is_err);
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({
            "action": "set_construction",
            "sketch": sk_id,
            "entity": "helper_rect",
            "is_construction": true
        }),
    );
    assert!(!is_err);
    assert!(
        (region_span_x(session.doc()) - custom_w_initial).abs() < 0.05,
        "set_construction must preserve custom .ttf font regions"
    );

    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "remove_entity", "sketch": sk_id, "entity": "helper_rect" }),
    );
    assert!(!is_err);
    assert!(
        (region_span_x(session.doc()) - custom_w_initial).abs() < 0.05,
        "remove_entity must preserve custom .ttf font regions"
    );

    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "rebuild", "sketch": sk_id }),
    );
    assert!(!is_err);
    assert!(
        (region_span_x(session.doc()) - custom_w_initial).abs() < 0.05,
        "rebuild must preserve custom .ttf font regions"
    );
}

#[test]
fn sketch_manage_move_entity_normalizes_legacy_circle_rejects_nonfinite_and_avoids_id_collisions() {
    let (mut session, mut assets, mut ctx) = make_sketch_carryover_session();

    let (sk, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "create", "id": "sketch_1", "name": "Main Sketch" }),
    );
    assert!(!is_err, "create sketch_1 failed: {sk}");

    // Insert a legacy Circle with center_xy = Some((10, 20)) and stale center_x/center_y = 0
    let legacy_circle = SketchEntityEntry {
        id: "circle_legacy".to_string(),
        name: "Legacy Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: Some(DVec2::new(10.0, 20.0)),
            diameter: ParamLength::from_mm(8.0),
        },
    };
    session
        .execute(ProjectCommand::AddSketchEntity {
            sketch_idx: 0,
            entity: SketchEntityInsert::Entry {
                entry: Box::new(legacy_circle),
            },
            undo_label: None,
        })
        .unwrap();
    // Reset ops Clean to verify dirty propagation on move_entity
    let setup_op_counts: Vec<usize> = session
        .doc()
        .setups
        .iter()
        .map(|s| s.operations.len())
        .collect();
    for (si, op_count) in setup_op_counts.into_iter().enumerate() {
        for oi in 0..op_count {
            session.set_operation_runtime_status(si, oi, OperationStatus::Clean);
        }
    }

    // Non-finite delta rejected with zero mutation & zero Undo
    let undo_before_bad = session.undo_len();
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({
            "action": "move_entity",
            "sketch": "sketch_1",
            "entity": "circle_legacy",
            "dx": "NaN",
            "dy": 1.0
        }),
    );
    assert!(is_err, "non-finite dx must be rejected");
    assert_eq!(session.undo_len(), undo_before_bad);

    // Valid move_entity normalizes legacy center_xy -> None and shifts (10,20) + (5,-3) = (15,17)
    let (moved, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({
            "action": "move_entity",
            "sketch": "sketch_1",
            "entity": "circle_legacy",
            "dx": 5.0,
            "dy": -3.0
        }),
    );
    assert!(!is_err, "move_entity failed: {moved}");
    if let SketchEntity::Circle {
        center_x,
        center_y,
        center_xy,
        ..
    } = &session.doc().sketches[0].entities[0].entity
    {
        assert_eq!(*center_xy, None, "legacy center_xy must be cleared");
        assert!((center_x.value_mm - 15.0).abs() < 1e-9);
        assert!((center_y.value_mm - 17.0).abs() < 1e-9);
    } else {
        panic!("expected Circle entity");
    }
    // Dependent op, downstream Rest op, and Setup 2 carryover op must all be Dirty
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

    // Undo restores Clean ops and legacy circle
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Collision-free entity IDs after deletion
    let (r1, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "add_rect", "sketch": "sketch_1", "width": 10.0, "height": 10.0 }),
    );
    assert!(!is_err);
    let (r2, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "add_rect", "sketch": "sketch_1", "width": 12.0, "height": 12.0 }),
    );
    assert!(!is_err);
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "remove_entity", "sketch": "sketch_1", "entity": r1["entity_id"] }),
    );
    assert!(!is_err);
    let (r3, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "add_rect", "sketch": "sketch_1", "width": 14.0, "height": 14.0 }),
    );
    assert!(!is_err, "post-delete add_rect must not collide: {r3}");
    assert_ne!(r3["entity_id"], r2["entity_id"]);
}

#[test]
fn sketch_manage_visibility_keeps_clean_ops_rebind_and_transform_dirty_and_zero_scale_rejects() {
    let (mut session, mut assets, mut ctx) = make_sketch_carryover_session();
    let step_text = chip_fixtures::sample_multi_feature_bracket_step(false).unwrap();
    let cad = MonstertruckKernel
        .load_step_bytes("part_a.step", step_text.as_bytes(), 0.05)
        .unwrap();
    let planar_face_id = cad
        .faces
        .iter()
        .find(|f| matches!(f.surface, chip_cad::SurfaceKind::Plane { .. }))
        .map(|f| f.id.0)
        .expect("bracket step has planar face");
    assets.set_part("part_a", cad);
    session
        .execute(ProjectCommand::AddModel {
            entry: chip_project::ModelEntry::new("part_a", "part_a.step", ""),
            explicit_id: Some("part_a".to_string()),
            insert_at: None,
            upsert: false,
            record_undo: false,
            undo_label: None,
        })
        .unwrap();

    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "create", "id": "sketch_1", "name": "Face Sketch" }),
    );
    assert!(!is_err);
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "add_rect", "sketch": "sketch_1", "width": 20.0, "height": 10.0 }),
    );
    assert!(!is_err);
    let setup_op_counts: Vec<usize> = session
        .doc()
        .setups
        .iter()
        .map(|s| s.operations.len())
        .collect();
    for (si, op_count) in setup_op_counts.into_iter().enumerate() {
        for oi in 0..op_count {
            session.set_operation_runtime_status(si, oi, OperationStatus::Clean);
        }
    }

    // 1. Visibility toggle records Undo while keeping clean dependent ops Clean!
    let undo_before_vis = session.undo_len();
    let (vis_res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "set_visibility", "sketch": "sketch_1", "visible": false }),
    );
    assert!(!is_err, "set_visibility failed: {vis_res}");
    assert!(!session.doc().sketches[0].visible);
    assert_eq!(session.undo_len(), undo_before_vis + 1);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean,
        "visibility toggle must preserve clean dependent ops"
    );
    assert!(session.undo().is_some());
    assert!(session.doc().sketches[0].visible);

    // 2. 3D face rebind updates anchor to PlanarFace and dirties dependent ops + Rest + carryover
    let (rebound, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({
            "action": "rebind_face",
            "sketch": "sketch_1",
            "face_id": planar_face_id
        }),
    );
    assert!(!is_err, "rebind_face failed: {rebound}");
    assert!(matches!(
        session.doc().sketches[0].anchor,
        SketchAnchor::PlanarFace { .. }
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
    assert!(session.undo().is_some());
    assert!(matches!(
        session.doc().sketches[0].anchor,
        SketchAnchor::SetupXy { .. }
    ));
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 3. transform_layer zero-scale rejected with zero Undo; valid scale dirties ops & undoes
    let undo_before_zero = session.undo_len();
    let (_, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "transform_layer", "sketch": "sketch_1", "scale": 0.0 }),
    );
    assert!(is_err, "zero-scale transform_layer must fail");
    assert_eq!(session.undo_len(), undo_before_zero);

    let (xform_res, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "transform_layer", "sketch": "sketch_1", "scale": 2.0 }),
    );
    assert!(!is_err, "valid transform_layer failed: {xform_res}");
    assert!((xform_res["bounding_box_2d"]["width_mm"].as_f64().unwrap() - 40.0).abs() < 0.1);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 4. rebuild (all sketches, without 'sketch' arg) dirties dependent ops + Rest + carryover
    let (rebuilt, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "rebuild" }),
    );
    assert!(!is_err, "all-sketch rebuild failed: {rebuilt}");
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // 5. duplicate_sketch, reorder_sketch, duplicate_entity, reorder_entity round-trip + Undo
    let (dup_sk, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "duplicate_sketch", "sketch": "sketch_1" }),
    );
    assert!(!is_err, "duplicate_sketch failed: {dup_sk}");
    assert_eq!(session.doc().sketches.len(), 2);
    let dup_id = dup_sk["new_sketch_id"].as_str().unwrap().to_string();

    let (reord_sk, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "reorder_sketch", "sketch": dup_id, "to_index": 0 }),
    );
    assert!(!is_err, "reorder_sketch failed: {reord_sk}");
    assert_eq!(session.doc().sketches[0].id, dup_id);
    assert!(session.undo().is_some());
    assert_eq!(session.doc().sketches[0].id, "sketch_1");

    let first_ent_id = session.doc().sketches[0].entities[0].id.clone();
    let (dup_ent, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({ "action": "duplicate_entity", "sketch": "sketch_1", "entity": first_ent_id }),
    );
    assert!(!is_err, "duplicate_entity failed: {dup_ent}");
    assert_eq!(session.doc().sketches[0].entities.len(), 2);
    let dup_ent_id = dup_ent["new_entity_id"].as_str().unwrap().to_string();

    let (reord_ent, is_err) = exec_tool(
        &mut session,
        &mut assets,
        &mut ctx,
        "sketch_manage",
        json!({
            "action": "reorder_entity",
            "sketch": "sketch_1",
            "entity": dup_ent_id,
            "to_index": 0
        }),
    );
    assert!(!is_err, "reorder_entity failed: {reord_ent}");
    assert_eq!(session.doc().sketches[0].entities[0].id, dup_ent_id);
    assert!(session.undo().is_some());
    assert_eq!(session.doc().sketches[0].entities[0].id, first_ent_id);
}
