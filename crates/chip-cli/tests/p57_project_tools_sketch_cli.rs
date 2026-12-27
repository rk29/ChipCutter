#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Phase 57 (`p57-m3`) CLI integration tests verifying D7 (Project Properties, Tool Library,
//! Material Presets, & Machine Swap) and D6 (2D Sketches, Typography, Vector Import, & Sketch
//! Transforms) command adoption and cross-surface bug fixes.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cam::{
    GeometrySelectionItem, OperationStatus, RestMachiningMode, RotaryDriveMode, StrategyParams,
    VCarveParams,
};
use chip_cli::run_from_args;
use chip_machines::{builtin_carvera_air_machine, builtin_carvera_machine};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    compute_operation_input_hash,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, CuttingPreset, SurfaceSpeedPresetSpec, Tool, ToolId};
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_p57_m3_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn run_ok(args: &[&str]) -> String {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("chipcutter");
    full.extend_from_slice(args);
    let out = run_from_args(full);
    assert_eq!(
        out.exit_code,
        0,
        "command `chipcutter {}` failed (exit={}):\nSTDOUT:\n{}\nSTDERR:\n{}",
        args.join(" "),
        out.exit_code,
        out.stdout,
        out.stderr
    );
    out.stdout
}

fn run_fail(args: &[&str]) -> String {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("chipcutter");
    full.extend_from_slice(args);
    let out = run_from_args(full);
    assert_ne!(
        out.exit_code,
        0,
        "expected `chipcutter {}` to fail, but it succeeded:\nSTDOUT:\n{}",
        args.join(" "),
        out.stdout
    );
    format!("{}\n{}", out.stdout, out.stderr)
}

fn run_json(args: &[&str]) -> Value {
    let stdout = run_ok(args);
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON from `chipcutter {}`: {e}\nRAW:\n{stdout}",
            args.join(" ")
        )
    })
}

fn sample_svg_rect() -> &'static str {
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
  <rect x="0" y="0" width="40" height="20" />
</svg>"#
}

fn workspace_ttf_font_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../chip-sketch/assets/DejaVuSans-Bold.ttf")
        .canonicalize()
        .expect("DejaVuSans-Bold.ttf test fixture must exist")
}

#[test]
fn p57_m3_d7_project_set_properties_units_sketch_reeval_and_rotary_preservation() {
    let dir = fresh_temp_dir("d7_props");
    let proj_path = dir.join("props.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "D7 Props Test",
        "--units",
        "mm",
        "--pure-2d",
        "--stock-x",
        "120",
        "--stock-y",
        "80",
        "--stock-z",
        "12",
        "--json",
    ]);

    // Add a second setup carrying over from setup_1 and a sketch with a display-unit expression.
    run_json(&["setup", "add", p, "--name", "Setup 2", "--json"]);
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_2",
        "--carryover-from",
        "setup_1",
        "--json",
    ]);
    run_json(&[
        "sketch", "create", p, "--name", "Panel", "--setup", "setup_1", "--json",
    ]);
    run_json(&[
        "sketch", "add-rect", p, "--sketch", "sketch_1", "--id", "r_expr", "--width", "2",
        "--height", "1", "--json",
    ]);
    // Set an explicit unitless expression `"2"` on the rectangle width so changing display units
    // from mm -> in re-evaluates 2 -> 50.8 mm.
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        if let SketchEntity::Rectangle { width, .. } = &mut doc.sketches[0].entities[0].entity {
            *width = ParamLength {
                value_mm: 2.0,
                expr: Some("2".to_string()),
            };
        }
        doc.save_to_path(&proj_path).unwrap();
    }

    // Add sketch-driven op + downstream Rest op in setup_1 and carryover op in setup_2.
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_sk",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_sk",
        "--sketches",
        "sketch_1",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_rest",
        "--rest-mode",
        "preceding",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_rest",
        "--sketches",
        "sketch_1",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_2",
        "--strategy",
        "facing",
        "--id",
        "op_carry",
        "--json",
    ]);

    let before_doc = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(matches!(
        before_doc.setups[0].operations[1]
            .passes
            .rest_machining
            .mode,
        RestMachiningMode::FromPrecedingOperations { .. }
    ));
    let op_sk_hash_before = compute_operation_input_hash(&before_doc, 0, 0, 0).unwrap();
    let op_rest_hash_before = compute_operation_input_hash(&before_doc, 0, 1, 0).unwrap();

    // 1. Blank --name is rejected and leaves file unchanged.
    let before_bytes = std::fs::read(&proj_path).unwrap();
    let _ = run_fail(&["project", "set-properties", p, "--name", "   "]);
    assert_eq!(std::fs::read(&proj_path).unwrap(), before_bytes);

    // 2. Switching `--units in` re-evaluates parametric sketch expressions (`2` -> 50.8 mm) and
    // invalidates sketch-driven op + Rest op hashes!
    run_json(&["project", "set-properties", p, "--units", "in", "--json"]);
    let after_units = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_units.display_units, DisplayUnit::Inch);
    if let SketchEntity::Rectangle { width, .. } = &after_units.sketches[0].entities[0].entity {
        assert!(
            (width.value_mm - 50.8).abs() < 1e-6,
            "expected expression '2' in inch mode to re-evaluate to 50.8 mm, got {}",
            width.value_mm
        );
    } else {
        panic!("expected Rectangle entity");
    }
    assert_ne!(
        compute_operation_input_hash(&after_units, 0, 0, 0).unwrap(),
        op_sk_hash_before,
        "sketch-dependent op hash must change after --units re-evaluates sketch expression"
    );
    assert_ne!(
        compute_operation_input_hash(&after_units, 0, 1, 0).unwrap(),
        op_rest_hash_before,
        "downstream Rest op hash must change after --units re-evaluates sketch expression"
    );

    // 3. Switching to a rotary-capable machine with `--sync-setups` preserves 4-axis rotary post
    // and syncs rotary chuck dims.
    let carvera = builtin_carvera_machine();
    let rot_defaults = carvera.rotary.as_ref().expect("carvera rotary defaults");
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        doc.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        doc.setups[0].rotary.chuck_diameter = ParamLength::from_mm(99.0);
        doc.setups[0].rotary.chuck_length = ParamLength::from_mm(88.0);
        doc.setups[0].post_profile = "grbl-4axis".to_string();
        doc.save_to_path(&proj_path).unwrap();
    }

    run_json(&[
        "project",
        "set-properties",
        p,
        "--machine",
        &carvera.id,
        "--sync-setups",
        "--json",
    ]);
    let after_rot = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_rot.effective_machine_id(), carvera.id);
    assert_eq!(
        Some(after_rot.setups[0].post_profile.as_str()),
        rot_defaults.default_post_profile_4axis.as_deref(),
        "4-axis rotary setup must keep rotary post profile on --sync-setups"
    );
    assert!(
        (after_rot.setups[0].rotary.chuck_diameter.value_mm - rot_defaults.chuck_diameter_mm).abs()
            < 1e-6,
        "rotary chuck diameter must sync to machine defaults"
    );
    assert!(
        (after_rot.setups[0].rotary.chuck_length.value_mm - rot_defaults.chuck_length_mm).abs()
            < 1e-6,
        "rotary chuck length must sync to machine defaults"
    );
}

#[test]
fn p57_m3_d7_swap_machine_and_tools_vcarve_clearing_protection_and_rest_carryover_dirtying() {
    let dir = fresh_temp_dir("d7_tools_vcarve");
    let proj_path = dir.join("vcarve_tools.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "D7 Tools VCarve Test",
        "--pure-2d",
        "--stock-x",
        "100",
        "--stock-y",
        "100",
        "--stock-z",
        "12",
        "--json",
    ]);
    run_json(&["setup", "add", p, "--name", "Setup 2", "--json"]);
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_2",
        "--carryover-from",
        "setup_1",
        "--json",
    ]);
    run_json(&[
        "sketch", "create", p, "--name", "Sign", "--setup", "setup_1", "--json",
    ]);
    run_json(&[
        "sketch", "add-rect", p, "--sketch", "sketch_1", "--id", "sign_box", "--width", "40",
        "--height", "20", "--json",
    ]);

    // Add a V-bit, a dedicated clearing flat endmill, a pocket flat endmill, and an unused idle tool via CLI.
    run_json(&[
        "tools",
        "add",
        "--project",
        p,
        "--id",
        "vbit_90",
        "--type",
        "chamfer",
        "--diameter",
        "12.0",
        "--included-angle",
        "90",
        "--tip-diameter",
        "0.2",
        "--flutes",
        "2",
        "--json",
    ]);
    run_json(&[
        "tools",
        "add",
        "--project",
        p,
        "--id",
        "clear_flat_6",
        "--type",
        "flat",
        "--diameter",
        "6.0",
        "--flutes",
        "3",
        "--json",
    ]);
    run_json(&[
        "tools",
        "add",
        "--project",
        p,
        "--id",
        "pocket_flat_3",
        "--type",
        "flat",
        "--diameter",
        "3.0",
        "--flutes",
        "2",
        "--json",
    ]);
    run_json(&[
        "tools",
        "add",
        "--project",
        p,
        "--id",
        "idle_spare_tool",
        "--type",
        "flat",
        "--diameter",
        "4.0",
        "--flutes",
        "2",
        "--json",
    ]);

    // Add V-Carve op (primary=vbit_90, clearing=clear_flat_6), downstream Rest op, and Setup 2 carryover op.
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "v-carve",
        "--tool",
        "vbit_90",
        "--id",
        "op_vcarve",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_vcarve",
        "--sketches",
        "sketch_1",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--tool",
        "pocket_flat_3",
        "--id",
        "op_rest_after_vc",
        "--rest-mode",
        "preceding",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_rest_after_vc",
        "--sketches",
        "sketch_1",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_2",
        "--strategy",
        "facing",
        "--id",
        "op_setup2_carry",
        "--json",
    ]);

    // Bind clearing_tool_id = clear_flat_6 on V-Carve and add a preset to clear_flat_6.
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        doc.setups[0].operations[0].strategy = Some(StrategyParams::VCarve(VCarveParams {
            clearing_tool_id: Some(ToolId("clear_flat_6".to_string())),
            clearing_preset_id: Some("alu_clear".to_string()),
            ..VCarveParams::default()
        }));
        let preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "alu_clear",
            name: "Alu Clear",
            material: "Aluminum 6061-T6",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 200.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 2.0,
            default_stepover_mm: 2.4,
            coolant_override: None,
        });
        let ct = doc
            .tools
            .iter_mut()
            .find(|t| t.id.0 == "clear_flat_6")
            .unwrap();
        ct.presets.push(preset);
        doc.save_to_path(&proj_path).unwrap();
    }

    // 1. `tools prune-unused` removes idle tools while SPARING active V-Carve clearing tool!
    let pruned = run_json(&["tools", "prune-unused", "--project", p, "--json"]);
    assert!(
        pruned["pruned_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("idle_spare_tool")),
        "idle_spare_tool must be pruned"
    );
    let after_prune = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(
        after_prune.tool(&ToolId("clear_flat_6".into())).is_some(),
        "active V-Carve clearing_tool_id must be spared by prune-unused"
    );
    assert!(after_prune.tool(&ToolId("vbit_90".into())).is_some());

    // 2. `tools remove` without `--force` MUST reject removing active V-Carve clearing tool!
    let before_rm = std::fs::read(&proj_path).unwrap();
    let _ = run_fail(&["tools", "remove", "clear_flat_6", "--project", p]);
    assert_eq!(
        std::fs::read(&proj_path).unwrap(),
        before_rm,
        "rejected tools remove must not modify project file"
    );

    // 3. `tools preset add` & `tools edit` & `tools preset delete` on clearing tool mutate cleanly
    // and invalidate V-Carve + Rest op input hashes!
    let doc_before_preset = ProjectDocument::load_from_path(&proj_path).unwrap();
    let vc_hash_before = compute_operation_input_hash(&doc_before_preset, 0, 0, 0).unwrap();
    run_json(&[
        "tools",
        "preset",
        "add",
        "--project",
        p,
        "--tool",
        "clear_flat_6",
        "--id",
        "alu_clear",
        "--name",
        "Alu Clear Fast",
        "--material",
        "Aluminum 6061-T6",
        "--sfm",
        "240",
        "--chipload",
        "0.04",
        "--json",
    ]);
    let doc_after_preset = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_ne!(
        compute_operation_input_hash(&doc_after_preset, 0, 0, 0).unwrap(),
        vc_hash_before,
        "updating clearing tool preset must invalidate V-Carve operation input hash"
    );

    let vc_hash_before_edit = compute_operation_input_hash(&doc_after_preset, 0, 0, 0).unwrap();
    run_json(&[
        "tools",
        "edit",
        "clear_flat_6",
        "--project",
        p,
        "--stickout",
        "26.0",
        "--json",
    ]);
    let doc_after_edit = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(
        (doc_after_edit
            .tool(&ToolId("clear_flat_6".into()))
            .unwrap()
            .stickout_length_mm
            - 26.0)
            .abs()
            < 1e-6
    );
    assert_ne!(
        compute_operation_input_hash(&doc_after_edit, 0, 0, 0).unwrap(),
        vc_hash_before_edit,
        "editing clearing tool stickout must invalidate V-Carve operation input hash"
    );

    // `tools preset delete` clears dangling clearing_preset_id on the V-Carve op!
    run_json(&[
        "tools",
        "preset",
        "delete",
        "--project",
        p,
        "--tool",
        "clear_flat_6",
        "--preset",
        "alu_clear",
        "--json",
    ]);
    let doc_after_pdel = ProjectDocument::load_from_path(&proj_path).unwrap();
    if let Some(StrategyParams::VCarve(vp)) = &doc_after_pdel.setups[0].operations[0].strategy {
        assert!(
            vp.clearing_preset_id.is_none(),
            "deleting referenced preset must clear dangling clearing_preset_id"
        );
    }

    // 4. `project swap-machine --prune-unused` remaps primary + clearing tools & spares active clearing tool!
    let carvera_air = builtin_carvera_air_machine();
    let swap_out = run_json(&[
        "project",
        "swap-machine",
        p,
        "--machine",
        &carvera_air.id,
        "--prune-unused",
        "--json",
    ]);
    assert_eq!(swap_out["target_machine_id"], carvera_air.id);
    let after_swap = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_swap.effective_machine_id(), carvera_air.id);
    let active_clearing = after_swap.setups[0].operations[0]
        .clearing_tool_id()
        .cloned()
        .expect("clearing tool must remain assigned after swap-machine");
    assert!(
        after_swap.tool(&active_clearing).is_some(),
        "clearing tool '{}' must remain in doc.tools after swap-machine --prune-unused",
        active_clearing.0
    );

    // 5. Verify `RemoveProjectTool { force: true }` dirties V-Carve + downstream Rest + carryover
    // AND verify CLI `tools remove --force` detaches clearing_tool_id on disk!
    {
        let mut mem_doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        for s in &mut mem_doc.setups {
            for op in &mut s.operations {
                op.runtime_status = OperationStatus::Clean;
            }
        }
        let mut session = ProjectSession::new(mem_doc);
        let outcome = session
            .execute_with_context(
                ProjectCommand::RemoveProjectTool {
                    tool_id: active_clearing.clone(),
                    force: true,
                },
                &QueryContext::empty(),
            )
            .unwrap();
        match outcome {
            CommandOutcome::ProjectToolRemoved {
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => {
                assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
                assert!(invalidated_op_ids.contains(&"op_rest_after_vc".to_string()));
                assert!(invalidated_setup_ids.contains(&"setup_2".to_string()));
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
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
    }

    run_json(&[
        "tools",
        "remove",
        &active_clearing.0,
        "--project",
        p,
        "--force",
        "--json",
    ]);
    let after_force_rm = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(after_force_rm.tool(&active_clearing).is_none());
    assert!(
        after_force_rm.setups[0].operations[0]
            .clearing_tool_id()
            .is_none(),
        "tools remove --force must detach clearing_tool_id"
    );

    // 6. `tools duplicate` adds a clean copy without changing unrelated op input hashes.
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        let seed_tool = Tool {
            id: ToolId("seed_em_8".into()),
            tool_number: 10,
            length_offset_number: 10,
            diameter_offset_number: 10,
            name: "8mm Flat".into(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: chip_tools::SpindleDirection::Cw,
            default_coolant: chip_tools::CoolantMode::Flood,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: 8.0,
                flutes: 3,
                flute_length_mm: 20.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 8.0,
            },
            presets: Vec::new(),
        };
        doc.tools.push(seed_tool);
        doc.save_to_path(&proj_path).unwrap();
    }
    let before_dup = ProjectDocument::load_from_path(&proj_path).unwrap();
    let hash_before_dup = compute_operation_input_hash(&before_dup, 0, 0, 0).unwrap();
    let dup = run_json(&["tools", "duplicate", "seed_em_8", "--project", p, "--json"]);
    assert_ne!(dup["tool"]["id"].as_str().unwrap(), "seed_em_8");
    let after_dup = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(
        compute_operation_input_hash(&after_dup, 0, 0, 0).unwrap(),
        hash_before_dup,
        "tools duplicate must leave unrelated operation input hashes untouched"
    );
}

#[test]
fn p57_m3_d6_collision_free_ids_custom_ttf_circle_norm_zero_scale_and_rebuild_dirtying() {
    let dir = fresh_temp_dir("d6_sketches");
    let proj_path = dir.join("sketches.chip.toml");
    let p = proj_path.to_str().unwrap();
    let svg_path = dir.join("box.svg");
    std::fs::write(&svg_path, sample_svg_rect()).unwrap();
    let svg = svg_path.to_str().unwrap();

    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "D6 Sketch Test",
        "--pure-2d",
        "--stock-x",
        "120",
        "--stock-y",
        "80",
        "--stock-z",
        "10",
        "--json",
    ]);
    run_json(&["setup", "add", p, "--name", "Setup 2", "--json"]);
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_2",
        "--carryover-from",
        "setup_1",
        "--json",
    ]);

    // 1. Collision-free sketch IDs after deleting sketch_1 (leaving sketch_2 with len == 1).
    let s1 = run_json(&[
        "sketch", "create", p, "--name", "First", "--setup", "setup_1", "--json",
    ]);
    let s2 = run_json(&[
        "sketch", "create", p, "--name", "Second", "--setup", "setup_1", "--json",
    ]);
    assert_eq!(s1["id"], "sketch_1");
    assert_eq!(s2["id"], "sketch_2");
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        doc.sketches.retain(|s| s.id != "sketch_1");
        assert_eq!(doc.sketches.len(), 1);
        assert_eq!(doc.sketches[0].id, "sketch_2");
        doc.save_to_path(&proj_path).unwrap();
    }

    // Now `import-2d --project` (top-level), `sketch import-2d`, and `sketch create` MUST NEVER collide with `sketch_2`!
    run_ok(&["import-2d", svg, "--project", p, "-o", p]);
    let after_top_imp = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_top_imp.sketches.len(), 2);
    assert_ne!(
        after_top_imp.sketches[0].id, after_top_imp.sketches[1].id,
        "top-level import-2d --project must allocate collision-free sketch ID after deletion"
    );

    let sub_imp = run_json(&["sketch", "import-2d", p, "--input", svg, "--json"]);
    let sub_imp_id = sub_imp["sketch_id"].as_str().unwrap().to_string();
    assert_ne!(sub_imp_id, "sketch_2");

    let s_new = run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "After Del",
        "--setup",
        "setup_1",
        "--json",
    ]);
    let s_new_id = s_new["id"].as_str().unwrap().to_string();
    assert_ne!(s_new_id, "sketch_2");
    assert_ne!(s_new_id, sub_imp_id);

    // 2. Collision-free entity IDs after removing the first entity.
    let e1 = run_json(&[
        "sketch", "add-rect", p, "--sketch", &s_new_id, "--width", "20", "--height", "10", "--json",
    ]);
    let e2 = run_json(&[
        "sketch", "add-rect", p, "--sketch", &s_new_id, "--width", "12", "--height", "8", "--json",
    ]);
    let e1_id = e1["entity_id"].as_str().unwrap().to_string();
    let e2_id = e2["entity_id"].as_str().unwrap().to_string();
    run_json(&[
        "sketch",
        "remove-entity",
        p,
        "--sketch",
        &s_new_id,
        "--entity",
        &e1_id,
        "--json",
    ]);
    let e3 = run_json(&[
        "sketch", "add-rect", p, "--sketch", &s_new_id, "--width", "15", "--height", "15", "--json",
    ]);
    assert_ne!(
        e3["entity_id"].as_str().unwrap(),
        e2_id,
        "adding entity after deletion must never collide with surviving entity ID"
    );

    // 3. `sketch add-text --font @<custom.ttf>` preserves custom TTF font regions!
    let ttf_path = workspace_ttf_font_path();
    let font_arg = format!("@{}", ttf_path.display());
    let txt_sk = run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "Custom Font Text",
        "--setup",
        "setup_1",
        "--json",
    ]);
    let txt_sk_id = txt_sk["id"].as_str().unwrap().to_string();
    let added_txt = run_json(&[
        "sketch",
        "add-text",
        p,
        "--sketch",
        &txt_sk_id,
        "--id",
        "custom_ttf_label",
        "--font",
        &font_arg,
        "--text",
        "O",
        "--height",
        "16",
        "--json",
    ]);
    assert!(
        added_txt["region_count"].as_u64().unwrap() >= 1,
        "custom .ttf font text must produce non-empty closed regions"
    );

    // 4. `sketch move-entity` normalizes legacy `Circle::center_xy`, preserves custom .ttf
    // regions, and invalidates dependent op + Rest op hashes!
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_txt_pocket",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_txt_pocket",
        "--sketches",
        &txt_sk_id,
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_txt_rest",
        "--rest-mode",
        "preceding",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_txt_rest",
        "--sketches",
        &txt_sk_id,
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_2",
        "--strategy",
        "facing",
        "--id",
        "op_txt_carry",
        "--json",
    ]);

    // Inject a legacy M7 Circle entry with `center_xy = [10.0, 20.0]` directly into the saved
    // `.chip.toml` manifest (`center_xy` is `skip_serializing`, read only from legacy manifests).
    run_json(&[
        "sketch",
        "add-circle",
        p,
        "--sketch",
        &txt_sk_id,
        "--id",
        "legacy_circ",
        "--x",
        "0",
        "--y",
        "0",
        "--diameter",
        "8",
        "--json",
    ]);
    {
        let raw_toml = std::fs::read_to_string(&proj_path).unwrap();
        let marker = "id = \"legacy_circ\"";
        let pos = raw_toml.find(marker).expect("legacy_circ entry in TOML");
        let type_pos = raw_toml[pos..]
            .find("type = \"circle\"")
            .expect("circle table in TOML")
            + pos;
        let line_end = raw_toml[type_pos..]
            .find('\n')
            .map_or(raw_toml.len(), |n| type_pos + n + 1);
        let mut patched = String::with_capacity(raw_toml.len() + 32);
        patched.push_str(&raw_toml[..line_end]);
        patched.push_str("center_xy = [10.0, 20.0]\n");
        patched.push_str(&raw_toml[line_end..]);
        std::fs::write(&proj_path, patched).unwrap();
    }

    let doc_before_move = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(matches!(
        doc_before_move.setups[0].operations[0].selections[0],
        GeometrySelectionItem::SketchLayerAll { .. }
    ));
    let pre_circ = doc_before_move
        .sketch(&txt_sk_id)
        .unwrap()
        .entities
        .iter()
        .find(|e| e.id == "legacy_circ")
        .unwrap();
    assert!(
        matches!(
            pre_circ.entity,
            SketchEntity::Circle {
                ref center_x,
                ref center_y,
                center_xy: None,
                ..
            } if (center_x.value_mm - 10.0).abs() < 1e-6 && (center_y.value_mm - 20.0).abs() < 1e-6
        ),
        "legacy center_xy = [10.0, 20.0] must load to (10, 20) before move-entity"
    );
    let op_hash_before_move = compute_operation_input_hash(&doc_before_move, 0, 0, 0).unwrap();

    run_json(&[
        "sketch",
        "move-entity",
        p,
        "--sketch",
        &txt_sk_id,
        "--entity",
        "legacy_circ",
        "--dx",
        "5.0",
        "--dy",
        "-3.0",
        "--json",
    ]);
    let after_move = ProjectDocument::load_from_path(&proj_path).unwrap();
    let moved_sk = after_move.sketch(&txt_sk_id).unwrap();
    let moved_circ = moved_sk
        .entities
        .iter()
        .find(|e| e.id == "legacy_circ")
        .unwrap();
    match &moved_circ.entity {
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            assert!(
                center_xy.is_none(),
                "move-entity must normalize legacy Circle::center_xy to None"
            );
            assert!((center_x.value_mm - 15.0).abs() < 1e-6);
            assert!((center_y.value_mm - 17.0).abs() < 1e-6);
        }
        other => panic!("expected Circle, got {other:?}"),
    }
    assert!(
        moved_sk.regions.len() >= 2,
        "move-entity must preserve custom .ttf text regions alongside circle region"
    );
    assert_ne!(
        compute_operation_input_hash(&after_move, 0, 0, 0).unwrap(),
        op_hash_before_move,
        "move-entity must invalidate sketch-dependent op input hash"
    );

    // 5. `sketch transform --scale 0` is rejected cleanly and leaves `.chip.toml` byte-identical.
    let before_zero_scale = std::fs::read(&proj_path).unwrap();
    let _ = run_fail(&[
        "sketch",
        "transform",
        p,
        "--sketch",
        &txt_sk_id,
        "--scale",
        "0",
    ]);
    assert_eq!(
        std::fs::read(&proj_path).unwrap(),
        before_zero_scale,
        "zero-scale transform rejection must leave .chip.toml unchanged"
    );

    // 6. `sketch rebuild` WITHOUT `--sketch` rebuilds all sketches (preserving custom TTF regions)
    // AND dirties dependent ops + Rest + carryover!
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        let mut extra = SketchLayer::new("extra_sk", "Extra", "setup_1");
        extra.entities.push(SketchEntityEntry {
            id: "r_extra".into(),
            name: "Extra Rect".into(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(10.0),
                height: ParamLength::from_mm(10.0),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
            },
        });
        doc.sketches.push(extra);
        doc.save_to_path(&proj_path).unwrap();
    }

    // Verify in-memory dirtying semantics of `RebuildSketches { sketch_idx: None }` on this doc:
    {
        let mut mem_doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        let fonts = mem_doc.load_custom_fonts(proj_path.parent());
        for s in &mut mem_doc.setups {
            for op in &mut s.operations {
                op.runtime_status = OperationStatus::Clean;
            }
        }
        let mut session = ProjectSession::new(mem_doc);
        let outcome = session
            .execute_with_context(
                ProjectCommand::RebuildSketches {
                    sketch_idx: None,
                    undo_label: None,
                },
                &QueryContext::empty().with_custom_fonts(&fonts),
            )
            .unwrap();
        match outcome {
            CommandOutcome::SketchesRebuilt {
                rebuilt_sketch_ids,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => {
                assert!(rebuilt_sketch_ids.len() >= 2);
                assert!(invalidated_op_ids.contains(&"op_txt_pocket".to_string()));
                assert!(invalidated_op_ids.contains(&"op_txt_rest".to_string()));
                assert!(invalidated_setup_ids.contains(&"setup_2".to_string()));
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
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
    }

    let rebuilt = run_json(&["sketch", "rebuild", p, "--json"]);
    assert!(rebuilt["sketches"].as_array().unwrap().len() >= 2);
    let after_rebuild = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(
        after_rebuild.sketch(&txt_sk_id).unwrap().regions.len() >= 2,
        "sketch rebuild without --sketch must preserve custom .ttf font regions"
    );
    assert!(
        !after_rebuild.sketch("extra_sk").unwrap().regions.is_empty(),
        "sketch rebuild without --sketch must rebuild newly added sketches too"
    );
}
