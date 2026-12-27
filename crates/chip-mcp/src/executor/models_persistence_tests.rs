//! Comprehensive MCP D8/D9 unit tests (`project_new`, `project_save`, `project_models`,
//! `cad_import_mesh`, `bundle_manage`, and filtered `generate` via `GenerationScope`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cad::{CadKernel, MeshUnitKind, ModelTransform, MonstertruckKernel};
use chip_cam::{FixedBoxZAlign, FixtureKind, OperationStatus, RotaryDriveMode, StockConfig};
use chip_project::{ModelRole, ProjectDocument, compute_sha256_hex, resolve_model_path};
use chip_sketch::{BUILTIN_DEJAVU_SANS_BOLD_TTF, SketchEntity, SketchFontSource};
use serde_json::{Value, json};

use crate::{
    catalog::core_tool_definitions,
    executor::{McpSessionExecutor, McpSessionState},
};

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chip_mcp_d8d9_{prefix}_{}_{}",
            std::process::id(),
            id
        ));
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

fn call_tool(state: &mut McpSessionState, name: &str, args: Value) -> (Value, bool) {
    let res = McpSessionExecutor::execute_tool_in_session_with_sim(
        &mut state.session,
        &mut state.assets,
        &mut state.toolpath_cache,
        &mut state.sim_results,
        &mut state.context,
        &mut state._chipz_temp_guard,
        name,
        args,
    )
    .expect("tool dispatch succeeds");
    let text = res
        .content
        .first()
        .and_then(|c| match c {
            crate::protocol::ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or("{}");
    let val = serde_json::from_str(text).unwrap_or_else(|_| json!({ "error": text }));
    (val, res.is_error)
}

fn mark_all_clean(state: &mut McpSessionState) {
    let counts: Vec<usize> = state
        .project()
        .setups
        .iter()
        .map(|s| s.operations.len())
        .collect();
    for (si, op_count) in counts.into_iter().enumerate() {
        for oi in 0..op_count {
            state
                .session
                .set_operation_runtime_status(si, oi, OperationStatus::Clean);
        }
    }
}

fn simple_box_stl_ascii() -> String {
    // 20x20x10 mm watertight box centered in XY, Z in [0, 10]
    let v = [
        [-10.0, -10.0, 0.0],
        [10.0, -10.0, 0.0],
        [10.0, 10.0, 0.0],
        [-10.0, 10.0, 0.0],
        [-10.0, -10.0, 10.0],
        [10.0, -10.0, 10.0],
        [10.0, 10.0, 10.0],
        [-10.0, 10.0, 10.0],
    ];
    let tris: &[(usize, usize, usize, [f64; 3])] = &[
        (0, 2, 1, [0.0, 0.0, -1.0]),
        (0, 3, 2, [0.0, 0.0, -1.0]),
        (4, 5, 6, [0.0, 0.0, 1.0]),
        (4, 6, 7, [0.0, 0.0, 1.0]),
        (0, 1, 5, [0.0, -1.0, 0.0]),
        (0, 5, 4, [0.0, -1.0, 0.0]),
        (2, 3, 7, [0.0, 1.0, 0.0]),
        (2, 7, 6, [0.0, 1.0, 0.0]),
        (0, 4, 7, [-1.0, 0.0, 0.0]),
        (0, 7, 3, [-1.0, 0.0, 0.0]),
        (1, 2, 6, [1.0, 0.0, 0.0]),
        (1, 6, 5, [1.0, 0.0, 0.0]),
    ];
    let mut s = String::from("solid box\n");
    for &(a, b, c, n) in tris {
        s.push_str(&format!(
            "  facet normal {} {} {}\n    outer loop\n      vertex {} {} {}\n      vertex {} {} {}\n      vertex {} {} {}\n    endloop\n  endfacet\n",
            n[0], n[1], n[2],
            v[a][0], v[a][1], v[a][2],
            v[b][0], v[b][1], v[b][2],
            v[c][0], v[c][1], v[c][2],
        ));
    }
    s.push_str("endsolid box\n");
    s
}

#[test]
fn core_mcp_catalog_preserves_exact_56_tool_count() {
    assert_eq!(
        core_tool_definitions().len(),
        56,
        "core MCP catalog must remain strictly 56 tools"
    );
}

#[test]
fn mcp_project_new_applies_rotary_defaults_preserves_z_align_and_rejects_invalid_inputs() {
    let mut state = McpSessionState::new(true, None);

    // 1. Blank project name rejected
    let (err_val, is_err) = call_tool(&mut state, "project_new", json!({ "name": "   " }));
    assert!(is_err, "blank project name must fail: {err_val}");

    // 2. Unknown machine rejected
    let (err_val, is_err) = call_tool(
        &mut state,
        "project_new",
        json!({ "name": "Valid Name", "machine": "definitely-not-a-machine" }),
    );
    assert!(is_err, "unknown machine must fail: {err_val}");

    // 3. 4-axis rotary machine with cylindrical stock applies rotary post profile & chuck dims
    let (rot_val, is_err) = call_tool(
        &mut state,
        "project_new",
        json!({
            "name": "Rotary Shaft Job",
            "machine": "carvera",
            "stock_diameter": 32.0,
            "stock_length": 90.0
        }),
    );
    assert!(!is_err, "rotary project_new failed: {rot_val}");
    let proj = state.project();
    assert_eq!(proj.effective_machine_id(), "carvera");
    let setup0 = &proj.setups[0];
    assert_eq!(setup0.rotary.mode, RotaryDriveMode::Indexed3Plus1);
    assert!(
        setup0.post_profile.contains("rotary")
            || setup0.post_profile.contains("4axis")
            || setup0.post_profile.contains("carvera"),
        "expected rotary-capable post profile, got {}",
        setup0.post_profile
    );
    let carvera = chip_machines::resolve_machine_definition("carvera", None).unwrap();
    let expected_chuck = carvera.rotary.as_ref().unwrap().chuck_diameter_mm;
    assert!((setup0.rotary.chuck_diameter.value_mm - expected_chuck).abs() < 1e-6);
    assert!(matches!(setup0.stock, StockConfig::FixedCylinder { .. }));

    // 4. 3-axis FixedBox honors default top-aligned Z policy (NOT forced CenterZ!)
    let (box_val, is_err) = call_tool(
        &mut state,
        "project_new",
        json!({
            "name": "Box Job",
            "machine": "generic",
            "stock_x": 100.0,
            "stock_y": 60.0,
            "stock_z": 20.0
        }),
    );
    assert!(!is_err, "box project_new failed: {box_val}");
    match &state.project().setups[0].stock {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            z_align,
            ..
        } => {
            assert!((width_x.value_mm - 100.0).abs() < 1e-9);
            assert!((depth_y.value_mm - 60.0).abs() < 1e-9);
            assert!((height_z.value_mm - 20.0).abs() < 1e-9);
            assert!(
                matches!(z_align, FixedBoxZAlign::OffsetFromTop { .. }),
                "default fixed-box Z align must be OffsetFromTop, not forced CenterZ: {z_align:?}"
            );
        }
        other => panic!("expected FixedBox stock, got {other:?}"),
    }

    // 5. Explicit z_align="center" is honored when requested
    let (center_val, is_err) = call_tool(
        &mut state,
        "project_new",
        json!({
            "name": "Centered Box",
            "stock_x": 80.0,
            "stock_y": 50.0,
            "stock_z": 16.0,
            "z_align": "center"
        }),
    );
    assert!(!is_err, "centered project_new failed: {center_val}");
    assert!(matches!(
        state.project().setups[0].stock,
        StockConfig::FixedBox {
            z_align: FixedBoxZAlign::CenterZ,
            ..
        }
    ));
}

#[test]
fn mcp_project_save_cross_dir_normalizes_models_sketches_fonts_sorts_tools_and_keeps_undo() {
    let tmp = TempTestDir::new("save_as");
    let dir_a = tmp.path().join("dir_a");
    let dir_b = tmp.path().join("dir_b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();

    let step_path = dir_a.join("part.step");
    let step_text = chip_fixtures::sample_machined_plate_step().unwrap();
    std::fs::write(&step_path, step_text.as_bytes()).unwrap();

    let svg_path = dir_a.join("logo.svg");
    std::fs::write(
        &svg_path,
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20mm\" height=\"20mm\" viewBox=\"0 0 20 20\"><rect x=\"2\" y=\"2\" width=\"16\" height=\"16\"/></svg>",
    )
    .unwrap();

    let font_path = dir_a.join("custom.ttf");
    std::fs::write(&font_path, BUILTIN_DEJAVU_SANS_BOLD_TTF).unwrap();

    let proj_a = dir_a.join("job_a.chip.toml");
    let proj_b = dir_b.join("job_b.chip.toml");

    let mut state = McpSessionState::new(true, None);
    let (v, is_err) = call_tool(
        &mut state,
        "project_new",
        json!({ "name": "SaveAs Test", "output_path": proj_a.display().to_string() }),
    );
    assert!(!is_err, "project_new failed: {v}");

    let (v, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "add", "path": step_path.display().to_string() }),
    );
    assert!(!is_err, "add model failed: {v}");

    let (v, is_err) = call_tool(
        &mut state,
        "cad_import_2d",
        json!({ "path": svg_path.display().to_string(), "sketch_name": "Vector Layer" }),
    );
    assert!(!is_err, "cad_import_2d failed: {v}");

    let (v, is_err) = call_tool(
        &mut state,
        "sketch_manage",
        json!({
            "action": "add_text",
            "sketch": "0",
            "text": "HI",
            "font": format!("@{}", font_path.display()),
            "height": 8.0
        }),
    );
    assert!(!is_err, "add_text custom font failed: {v}");

    // Rename setup, then Save As to sibling directory dir_b
    let orig_setup_name = state.project().setups[0].name.clone();
    let (v, is_err) = call_tool(
        &mut state,
        "setup_manage",
        json!({ "action": "rename", "setup": "0", "name": "Renamed Before Save" }),
    );
    assert!(!is_err, "rename setup failed: {v}");
    let undo_before_save = state.session.undo_len();

    let (v, is_err) = call_tool(
        &mut state,
        "project_save",
        json!({ "output_path": proj_b.display().to_string() }),
    );
    assert!(!is_err, "project_save failed: {v}");
    assert_eq!(
        state.session.undo_len(),
        undo_before_save,
        "Save As must not push an Undo step"
    );

    // Reload saved manifest from dir_b and verify all three asset paths resolve cleanly!
    let saved_doc = ProjectDocument::load_from_path(&proj_b).unwrap();
    assert_eq!(
        saved_doc.schema_version,
        ProjectDocument::CURRENT_SCHEMA_VERSION
    );
    let resolved_model = resolve_model_path(Some(&dir_b), &saved_doc.models[0].path);
    assert!(
        resolved_model.exists(),
        "normalized model path '{}' did not resolve from dir_b",
        saved_doc.models[0].path
    );
    let sk_asset = saved_doc.sketches[0].source_asset.as_ref().unwrap();
    let resolved_svg = resolve_model_path(Some(&dir_b), &sk_asset.path);
    assert!(
        resolved_svg.exists(),
        "normalized sketch asset '{}' did not resolve from dir_b",
        sk_asset.path
    );
    let font_stored = saved_doc.sketches[0]
        .entities
        .iter()
        .find_map(|e| match &e.entity {
            SketchEntity::Text(t) => match &t.font {
                SketchFontSource::CustomFile { path, .. } => Some(path.as_str()),
                _ => None,
            },
            _ => None,
        })
        .expect("custom font entity present");
    let resolved_font = resolve_model_path(Some(&dir_b), font_stored);
    assert!(
        resolved_font.exists(),
        "normalized custom font '{}' did not resolve from dir_b",
        font_stored
    );

    // Embedded tools must be deterministically sorted
    let tool_keys: Vec<(u32, &str)> = saved_doc
        .tools
        .iter()
        .map(|t| (t.tool_number, t.id.0.as_str()))
        .collect();
    let mut sorted_keys = tool_keys.clone();
    sorted_keys.sort();
    assert_eq!(
        tool_keys, sorted_keys,
        "tools must be sorted deterministically"
    );

    // Undo after Save As reverses the preceding setup rename directly
    assert!(state.session.undo().is_some());
    assert_eq!(state.project().setups[0].name, orig_setup_name);
}

#[test]
fn mcp_project_models_crud_update_transform_reload_and_mesh_import_parity() {
    let tmp = TempTestDir::new("models_crud");
    let step_v1 = tmp.path().join("plate_v1.step");
    let step_v2_compat = tmp.path().join("plate_v2.step");
    let stl_path = tmp.path().join("block.stl");

    let plate_bytes = chip_fixtures::sample_machined_plate_step().unwrap();
    std::fs::write(&step_v1, plate_bytes.as_bytes()).unwrap();
    std::fs::write(&step_v2_compat, plate_bytes.as_bytes()).unwrap();
    std::fs::write(&stl_path, simple_box_stl_ascii().as_bytes()).unwrap();

    let mut state = McpSessionState::new(true, None);
    let (v, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "add", "path": step_v1.display().to_string(), "model_id": "primary" }),
    );
    assert!(!is_err, "add primary failed: {v}");

    // Duplicate explicit ID rejected without mutating or pushing Undo
    let undo_before = state.session.undo_len();
    let (dup_err, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "add", "path": step_v1.display().to_string(), "model_id": "primary" }),
    );
    assert!(is_err, "duplicate model_id must fail: {dup_err}");
    assert_eq!(state.session.undo_len(), undo_before);

    // Add second setup with carryover + ops in both setups
    let s0_id = state.project().setups[0].id.clone();
    let (s1, is_err) = call_tool(
        &mut state,
        "setup_manage",
        json!({ "action": "add", "name": "Op 2" }),
    );
    assert!(!is_err);
    let s1_id = s1["id"].as_str().unwrap().to_string();
    let (_, is_err) = call_tool(
        &mut state,
        "setup_manage",
        json!({ "action": "set_carryover", "setup": s1_id, "carryover_from_setup_id": s0_id }),
    );
    assert!(!is_err);
    let (_, is_err) = call_tool(
        &mut state,
        "op_add",
        json!({ "setup": "0", "strategy": "facing", "id": "op_s0" }),
    );
    assert!(!is_err);
    let (_, is_err) = call_tool(
        &mut state,
        "op_add",
        json!({ "setup": "1", "strategy": "facing", "id": "op_s1" }),
    );
    assert!(!is_err);

    // Add two auto-ID models, remove first, add another -> collision-free ID & carryover dirty!
    let (m_a, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "add", "path": stl_path.display().to_string() }),
    );
    assert!(!is_err, "add auto 1 failed: {m_a}");
    let id_a = m_a["model_id"].as_str().unwrap().to_string();
    let (m_b, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "add", "path": stl_path.display().to_string() }),
    );
    assert!(!is_err, "add auto 2 failed: {m_b}");
    let id_b = m_b["model_id"].as_str().unwrap().to_string();
    assert_ne!(id_a, id_b);

    // Attach placement, imported-model fixture, and pattern to `id_a`, then remove `id_a`!
    let (_, is_err) = call_tool(
        &mut state,
        "setup_set_part_pose",
        json!({ "setup": "0", "model_id": id_a, "translate_mm": [20.0, 0.0, 0.0] }),
    );
    assert!(!is_err);
    let (_, is_err) = call_tool(
        &mut state,
        "workholding_add",
        json!({ "setup": "0", "kind": "model", "model_id": id_a }),
    );
    assert!(!is_err);
    let (pat_res, is_err) = call_tool(
        &mut state,
        "setup_pattern_parts",
        json!({
            "setup": "0",
            "mode": "rect",
            "source_part": id_a,
            "count_x": 2,
            "count_y": 1,
            "spacing_x_mm": 30.0,
            "spacing_y_mm": 30.0
        }),
    );
    assert!(!is_err, "setup_pattern_parts failed: {pat_res}");
    mark_all_clean(&mut state);

    let (rem, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "remove", "model_id": id_a }),
    );
    assert!(!is_err, "remove model failed: {rem}");
    assert!(rem["removed_placements"].as_u64().unwrap() >= 1);
    assert_eq!(rem["removed_fixtures"], json!(1));
    assert_eq!(rem["removed_patterns"], json!(1));
    assert!(
        state.project().setups[0]
            .part_placements
            .iter()
            .all(|p| p.model_id != id_a)
    );
    assert!(state.project().setups[0].fixtures.iter().all(
        |f| !matches!(&f.kind, FixtureKind::ImportedModel { model_id, .. } if model_id == &id_a)
    ));
    assert!(
        state.project().setups[0]
            .part_patterns
            .iter()
            .all(|p| p.source().model_id != id_a)
    );
    assert_eq!(
        state.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        state.project().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Next auto-added model must NOT collide with `id_b` and must dirty carryover ops
    mark_all_clean(&mut state);
    let (m_c, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "add", "path": stl_path.display().to_string() }),
    );
    assert!(!is_err, "add post-delete model failed: {m_c}");
    assert_ne!(m_c["model_id"], json!(id_b));
    assert_eq!(
        state.project().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Update metadata: no-op preserves Clean ops & records 0 Undo; real change dirties ops
    mark_all_clean(&mut state);
    let undo_before_noop = state.session.undo_len();
    let (noop_u, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "update", "model_id": id_b, "role": "part" }),
    );
    assert!(!is_err, "no-op update failed: {noop_u}");
    assert_eq!(noop_u["changed"], json!(false));
    assert_eq!(state.session.undo_len(), undo_before_noop);
    assert_eq!(
        state.project().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    let (real_u, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "update", "model_id": id_b, "role": "fixture", "unit_override": "in" }),
    );
    assert!(!is_err, "metadata update failed: {real_u}");
    assert_eq!(real_u["changed"], json!(true));
    let updated_entry = state.project().model_by_id(&id_b).unwrap();
    assert_eq!(updated_entry.role, ModelRole::Fixture);
    assert_eq!(updated_entry.unit_override, Some(MeshUnitKind::Inch));
    assert_eq!(
        state.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Transform validation: zero/non-finite scale & out-of-range model_idx rejected cleanly
    let (bad_xf, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "transform", "model_id": "primary", "scale": 0.0 }),
    );
    assert!(is_err, "zero scale must fail: {bad_xf}");
    let (bad_idx, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "transform", "model_idx": 99, "translate_mm": [1.0, 2.0, 3.0] }),
    );
    assert!(is_err, "out-of-range model_idx must fail: {bad_idx}");
    mark_all_clean(&mut state);
    let (ok_xf, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "transform", "model_id": "primary", "translate_mm": [5.0, 10.0, 0.0] }),
    );
    assert!(!is_err, "valid transform failed: {ok_xf}");
    assert_eq!(
        state
            .project()
            .model_by_id("primary")
            .unwrap()
            .transform
            .translate_mm,
        [5.0, 10.0, 0.0]
    );
    assert_eq!(
        state.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    // Reset back to identity for reload test
    let (_, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({ "action": "transform", "model_id": "primary", "reset": true }),
    );
    assert!(!is_err);
    assert_eq!(
        state.project().model_by_id("primary").unwrap().transform,
        ModelTransform::IDENTITY
    );

    // Reload: bind a planar face on a pocket op, test compatible reload vs strict incompatible rejection
    let plate_cad = MonstertruckKernel
        .load_step_bytes("plate_v1.step", plate_bytes.as_bytes(), 0.05)
        .unwrap();
    let pocket_face = plate_cad
        .faces
        .iter()
        .find(|f| matches!(f.surface, chip_cad::SurfaceKind::Plane { .. }))
        .unwrap()
        .id
        .0;
    let (_, is_err) = call_tool(
        &mut state,
        "op_add",
        json!({ "setup": "0", "strategy": "pocket_2d", "id": "op_pocket" }),
    );
    assert!(!is_err);
    let (_, is_err) = call_tool(
        &mut state,
        "op_select",
        json!({ "setup": "0", "op": "op_pocket", "faces": [pocket_face] }),
    );
    assert!(!is_err);
    mark_all_clean(&mut state);

    // Compatible reload succeeds and dirties bound op
    let (rel_ok, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({
            "action": "reload",
            "model_id": "primary",
            "path": step_v2_compat.display().to_string(),
            "allow_needs_repick": false
        }),
    );
    assert!(!is_err, "compatible reload failed: {rel_ok}");
    assert_eq!(
        rel_ok["new_sha256"],
        json!(compute_sha256_hex(plate_bytes.as_bytes()))
    );
    assert_eq!(rel_ok["needs_repick_count"], json!(0));
    assert_eq!(
        state.project().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );

    // Incompatible reload with allow_needs_repick=false rejects with ZERO mutation and ZERO Undo
    mark_all_clean(&mut state);
    let sha_before = state
        .project()
        .model_by_id("primary")
        .unwrap()
        .sha256
        .clone();
    let undo_before_rel = state.session.undo_len();
    let (rel_rej, is_err) = call_tool(
        &mut state,
        "project_models",
        json!({
            "action": "reload",
            "model_id": "primary",
            "path": stl_path.display().to_string(),
            "allow_needs_repick": false
        }),
    );
    assert!(
        is_err,
        "incompatible reload with allow_needs_repick=false must be rejected: {rel_rej}"
    );
    assert_eq!(
        state.project().model_by_id("primary").unwrap().sha256,
        sha_before
    );
    assert_eq!(state.session.undo_len(), undo_before_rel);
    assert_eq!(
        state.project().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );

    // cad_import_mesh: replace_project=false allocates collision-free ID & dirties ops
    mark_all_clean(&mut state);
    let count_before_mesh = state.project().models.len();
    let (mesh_add, is_err) = call_tool(
        &mut state,
        "cad_import_mesh",
        json!({ "path": stl_path.display().to_string(), "replace_project": false }),
    );
    assert!(!is_err, "cad_import_mesh append failed: {mesh_add}");
    assert_eq!(state.project().models.len(), count_before_mesh + 1);
    assert_eq!(
        state.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // cad_import_mesh: replace_project=true replaces cleanly and resets Undo history
    let (mesh_rep, is_err) = call_tool(
        &mut state,
        "cad_import_mesh",
        json!({
            "path": stl_path.display().to_string(),
            "name": "Fresh Mesh Job",
            "replace_project": true
        }),
    );
    assert!(!is_err, "cad_import_mesh replace failed: {mesh_rep}");
    assert_eq!(state.project().project_name, "Fresh Mesh Job");
    assert_eq!(state.project().models.len(), 1);
    assert_eq!(state.session.undo_len(), 0);
}

#[test]
fn mcp_generate_filtered_by_op_uses_generation_scope_without_mutating_unrelated_ops() {
    let mut state = McpSessionState::new(true, None);
    let (v, is_err) = call_tool(
        &mut state,
        "project_new",
        json!({
            "name": "Filtered Gen Test",
            "pure_2d": true,
            "stock_x": 100.0,
            "stock_y": 80.0,
            "stock_z": 12.0
        }),
    );
    assert!(!is_err, "project_new failed: {v}");
    let (_, is_err) = call_tool(
        &mut state,
        "sketch_manage",
        json!({ "action": "create", "id": "sk_1", "name": "Pocket Sketch" }),
    );
    assert!(!is_err);
    let (_, is_err) = call_tool(
        &mut state,
        "sketch_manage",
        json!({
            "action": "add_rect",
            "sketch": "sk_1",
            "id": "e_pocket",
            "x": 50.0,
            "y": 40.0,
            "width": 40.0,
            "height": 30.0
        }),
    );
    assert!(!is_err);

    // Pick a larger and smaller flat endmill from embedded starter tools
    let mut flats: Vec<(f64, String)> = state
        .project()
        .tools
        .iter()
        .filter(|t| matches!(t.geometry, chip_tools::CutterGeometry::FlatEndmill { .. }))
        .map(|t| (t.geometry.cutting_diameter_mm(), t.id.0.clone()))
        .collect();
    flats.sort_by(|a, b| b.0.total_cmp(&a.0));
    let rough_tool = flats[0].1.clone();
    let rest_tool = flats.last().unwrap().1.clone();

    // Roughing pocket, Rest pocket, and unrelated Facing op
    let (v, is_err) = call_tool(
        &mut state,
        "op_add",
        json!({
            "strategy": "pocket_2d",
            "id": "op_rough",
            "tool": rough_tool,
            "preset": "auto",
            "top": "stock_top",
            "bottom": "stock_top-3",
            "stepdown": "1.5",
            "multiple_depths": true
        }),
    );
    assert!(!is_err, "op_rough add failed: {v}");
    let (_, is_err) = call_tool(
        &mut state,
        "op_select",
        json!({ "op": "op_rough", "sketches": ["sk_1/entity/e_pocket"] }),
    );
    assert!(!is_err);

    let (v, is_err) = call_tool(
        &mut state,
        "op_add",
        json!({
            "strategy": "pocket_2d",
            "id": "op_rest",
            "tool": rest_tool,
            "preset": "auto",
            "top": "stock_top",
            "bottom": "stock_top-3",
            "stepdown": "1.5",
            "multiple_depths": true
        }),
    );
    assert!(!is_err, "op_rest add failed: {v}");
    let (_, is_err) = call_tool(
        &mut state,
        "op_edit",
        json!({ "op": "op_rest", "rest_mode": "preceding" }),
    );
    assert!(!is_err);
    let (_, is_err) = call_tool(
        &mut state,
        "op_select",
        json!({ "op": "op_rest", "sketches": ["sk_1/entity/e_pocket"] }),
    );
    assert!(!is_err);

    let (v, is_err) = call_tool(
        &mut state,
        "op_add",
        json!({
            "strategy": "facing",
            "id": "op_unrelated_face",
            "tool": rough_tool,
            "preset": "auto",
            "top": "stock_top",
            "bottom": "stock_top-0.5"
        }),
    );
    assert!(!is_err, "op_unrelated_face add failed: {v}");

    // Unknown op_id must be rejected cleanly
    let (bad_gen, is_err) = call_tool(&mut state, "generate", json!({ "op_id": "does_not_exist" }));
    assert!(is_err, "unknown op_id must fail: {bad_gen}");

    // Filtered generation targeting only op_rest generates op_rough + op_rest and leaves
    // op_unrelated_face unsuppressed and Dirty without a cached toolpath!
    let (gen_res, is_err) = call_tool(&mut state, "generate", json!({ "op_id": "op_rest" }));
    assert!(!is_err, "filtered generate failed: {gen_res}");
    assert_eq!(
        gen_res["passed"],
        json!(true),
        "filtered generate failed: {gen_res}"
    );
    assert_eq!(gen_res["generated_count"], json!(2), "gen_res={gen_res}");

    let ops = &state.project().setups[0].operations;
    assert_eq!(ops[0].runtime_status, OperationStatus::Clean);
    assert_eq!(ops[1].runtime_status, OperationStatus::Clean);
    assert!(
        !ops[2].suppressed,
        "unrelated op must never have suppressed toggled"
    );
    assert_eq!(
        ops[2].runtime_status,
        OperationStatus::Dirty,
        "unrelated op must remain Dirty"
    );
    assert!(
        state
            .toolpath_cache
            .get_for_operation(state.project(), 0, 2, state.assets.cad_revision)
            .is_none(),
        "unrelated op must not have a generated toolpath"
    );
}
