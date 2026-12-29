//! Phase 60 Track 3A (`p60-m3-a`) standalone MCP parity & canonical DTO tests:
//! - `workholding_add(action="update")` -> `ProjectCommand::UpdateFixture`
//! - `ImportedModel` canonical `1.0 mm` clearance default
//! - `advisor_check` `setup` & `op` scope filters
//! - `build_gcode` multi-setup Tri-Dexel carryover chain, `Auto` backend, custom-post provenance
//!   warning, canonical `build_gcode_file_stem`, and canonical `BuildSummaryJson`
//! - Canonical `chip_project::reports::*` serde deserialization across `generate`, `ClExportBundle`,
//!   `simulate`, `advisor_fix`, `verify_gcode`, and `build_gcode`
//! - Locked `56` core tool count & schema parity

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, McpDispatchOutcome, McpServer, core_tool_definitions,
};
use chip_project::reports::{
    AdvisorFixReportJson, BuildSummaryJson, ClExportBundle, GenerateReportJson,
    ProjectSimReportJson, VerifyGcodeReportJson, build_gcode_file_stem,
};
use serde_json::{Value, json};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_mcp_p60_{prefix}_{}_{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn new_rw_server(cfg_dir: PathBuf) -> McpServer<HeadlessMcpBackend> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(cfg_dir),
        allow_write: true,
    })
    .unwrap();
    let mut srv = McpServer::new(backend);
    let _ = srv.handle_request(
        serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "p60-test", "version": "1.0" }
            }
        }))
        .unwrap(),
    );
    srv
}

fn call_tool(srv: &mut McpServer<HeadlessMcpBackend>, name: &str, args: Value) -> (bool, Value) {
    let req = serde_json::from_value(json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": { "name": name, "arguments": args }
    }))
    .unwrap();
    match srv.handle_request(req) {
        McpDispatchOutcome::Response(resp) => {
            let result = resp.result.expect("json-rpc ok result");
            let is_err = result["isError"].as_bool().unwrap_or(false);
            let text = result["content"][0]["text"].as_str().unwrap_or("");
            let parsed = serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!(text));
            (is_err, parsed)
        }
        McpDispatchOutcome::NotificationAccepted => panic!("unexpected notification"),
    }
}

#[test]
fn p60_m3_a_locked_tool_count_and_schema_defaults() {
    let defs = core_tool_definitions();
    assert_eq!(
        defs.len(),
        56,
        "locked standalone MCP core tool count is 56"
    );

    let wh_add = defs
        .iter()
        .find(|d| d.name == "workholding_add")
        .expect("workholding_add tool");
    let actions = wh_add.input_schema["properties"]["action"]["enum"]
        .as_array()
        .expect("action enum");
    assert!(
        actions.iter().any(|v| v == "update"),
        "workholding_add action enum must include 'update': {actions:?}"
    );
    assert!(wh_add.input_schema["properties"]["new_id"].is_object());

    let sim = defs
        .iter()
        .find(|d| d.name == "simulate")
        .expect("simulate tool");
    let sim_backend_desc = sim.input_schema["properties"]["backend"]["description"]
        .as_str()
        .unwrap_or("");
    assert!(
        sim_backend_desc.contains("auto"),
        "simulate backend schema description must default to auto: {sim_backend_desc}"
    );

    let build = defs
        .iter()
        .find(|d| d.name == "build_gcode")
        .expect("build_gcode tool");
    let build_backend_desc = build.input_schema["properties"]["backend"]["description"]
        .as_str()
        .unwrap_or("");
    assert!(
        build_backend_desc.contains("auto"),
        "build_gcode backend schema description must default to auto: {build_backend_desc}"
    );
}

#[test]
fn p60_m3_a_workholding_update_fixture_and_imported_model_1mm_clearance() {
    let tmp = TempDirGuard::new("workholding_update");
    let mut srv = new_rw_server(tmp.0.join("cfg"));

    let (err, _) = call_tool(
        &mut srv,
        "project_new",
        json!({ "name": "Fixture Update Test" }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "setup_set_stock",
        json!({ "mode": "fixed_box", "width_x": 80.0, "depth_y": 60.0, "height_z": 20.0 }),
    );
    assert!(!err);

    // 1. Add a vise and update it via action="update" (ProjectCommand::UpdateFixture)
    let (err, added) = call_tool(
        &mut srv,
        "workholding_add",
        json!({ "kind": "vise", "id": "vise_a", "name": "Kurt Vise" }),
    );
    assert!(!err, "add vise failed: {added}");
    assert_eq!(added["fixture_id"], "vise_a");

    // No-op update must report changed=false and push 0 Undo
    let undo_before_noop = srv.backend().state().session.undo_len();
    let (err, noop) = call_tool(
        &mut srv,
        "workholding_add",
        json!({ "action": "update", "fixture": "vise_a" }),
    );
    assert!(!err, "noop update failed: {noop}");
    assert_eq!(noop["changed"], json!(false));
    assert_eq!(srv.backend().state().session.undo_len(), undo_before_noop);

    // Real update changes ID, name, enabled, margin_mm, and clamp_axis
    let (err, updated) = call_tool(
        &mut srv,
        "workholding_add",
        json!({
            "action": "update",
            "fixture": "vise_a",
            "new_id": "vise_renamed",
            "name": "Primary Shop Vise",
            "enabled": false,
            "margin_mm": 2.5,
            "clamp_axis": "x"
        }),
    );
    assert!(!err, "update vise failed: {updated}");
    assert_eq!(updated["action"], "update");
    assert_eq!(updated["changed"], json!(true));
    assert_eq!(updated["fixture_id"], "vise_renamed");
    assert_eq!(updated["fixture_name"], "Primary Shop Vise");
    assert_eq!(updated["enabled"], json!(false));
    assert!((updated["collision_margin_mm"].as_f64().unwrap() - 2.5).abs() < 1e-6);

    // Blank name must be rejected
    let (err, _) = call_tool(
        &mut srv,
        "workholding_add",
        json!({ "action": "update", "fixture": "vise_renamed", "name": "   " }),
    );
    assert!(err, "blank fixture name update must fail");

    // 2. ImportedModel fixture defaults to canonical 1.0 mm clearance (FixtureBody::default_imported_model)
    let step_path = tmp.0.join("fixture_block.step");
    let step_text = chip_fixtures::sample_multi_feature_bracket_step(false).unwrap();
    std::fs::write(&step_path, step_text.as_bytes()).unwrap();
    let (err, model_added) = call_tool(
        &mut srv,
        "project_models",
        json!({
            "action": "add",
            "path": step_path.display().to_string(),
            "role": "fixture"
        }),
    );
    assert!(!err, "project_models add failed: {model_added}");
    let jig_model_id = model_added["id"]
        .as_str()
        .or_else(|| model_added["model_id"].as_str())
        .expect("project_models add returns model id")
        .to_string();

    let (err, imp_fix) = call_tool(
        &mut srv,
        "workholding_add",
        json!({ "kind": "model", "model_id": jig_model_id, "id": "fix_jig" }),
    );
    assert!(!err, "add imported model fixture failed: {imp_fix}");
    let f = srv.backend().state().project().setups[0]
        .fixtures
        .iter()
        .find(|f| f.id == "fix_jig")
        .expect("fix_jig present");
    assert!(
        (f.clearance_margin.value_mm - 1.0).abs() < 1e-9,
        "ImportedModel must default to canonical 1.0 mm clearance, got {}",
        f.clearance_margin.value_mm
    );

    // Update imported model pose via action="update"
    let (err, upd_imp) = call_tool(
        &mut srv,
        "workholding_add",
        json!({
            "action": "update",
            "fixture_id": "fix_jig",
            "offset_wcs_mm": [5.0, -3.0, 2.0],
            "rotate_deg": [0.0, 0.0, 45.0]
        }),
    );
    assert!(!err, "update imported model fixture failed: {upd_imp}");
    assert_eq!(upd_imp["changed"], json!(true));
    let f_after = srv.backend().state().project().setups[0]
        .fixtures
        .iter()
        .find(|f| f.id == "fix_jig")
        .unwrap();
    match &f_after.kind {
        chip_cam::FixtureKind::ImportedModel {
            offset_wcs,
            rotate_deg,
            ..
        } => {
            assert!((offset_wcs[0].value_mm - 5.0).abs() < 1e-6);
            assert!((offset_wcs[1].value_mm - (-3.0)).abs() < 1e-6);
            assert!((offset_wcs[2].value_mm - 2.0).abs() < 1e-6);
            assert!((rotate_deg[2] - 45.0).abs() < 1e-6);
        }
        other => panic!("expected ImportedModel, got {other:?}"),
    }
}

#[test]
fn p60_m3_a_advisor_check_filters_and_canonical_advisor_fix_dto() {
    let tmp = TempDirGuard::new("advisor_filters");
    let mut srv = new_rw_server(tmp.0.join("cfg"));

    let (err, _) = call_tool(
        &mut srv,
        "project_new",
        json!({ "name": "Advisor Scope Test", "machine_id": "carvera-air", "material_id": "al-6061" }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "setup_set_stock",
        json!({ "mode": "fixed_box", "width_x": 80.0, "depth_y": 60.0, "height_z": 20.0 }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "op_add",
        json!({ "strategy": "facing", "id": "op_safe", "name": "Safe Face" }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "op_add",
        json!({
            "strategy": "pocket_2d",
            "id": "op_bad",
            "name": "Extreme Pocket",
            "rpm": 99999.0,
            "feed": 25000.0,
            "stepdown": "50.0"
        }),
    );
    assert!(!err);

    // 1. Unfiltered strict check fails due to op_bad
    let (err, full) = call_tool(&mut srv, "advisor_check", json!({ "strict": true }));
    assert!(!err, "advisor_check full failed: {full}");
    assert_eq!(full["passed"], json!(false));
    assert!(full["critical_count"].as_u64().unwrap() >= 1);

    // 2. Filtered to op_safe passes under strict mode and includes only op_safe
    let (err, safe_only) = call_tool(
        &mut srv,
        "advisor_check",
        json!({ "setup": "0", "op": "op_safe", "strict": true }),
    );
    assert!(!err, "advisor_check op_safe failed: {safe_only}");
    assert_eq!(safe_only["passed"], json!(true));
    assert_eq!(safe_only["critical_count"], json!(0));
    let filtered_ops = safe_only["report"]["setups"][0]["operations"]
        .as_array()
        .unwrap();
    assert_eq!(filtered_ops.len(), 1);
    assert_eq!(filtered_ops[0]["op_id"], "op_safe");

    // 3. Unknown setup/op filter returns an error
    let (err, _) = call_tool(
        &mut srv,
        "advisor_check",
        json!({ "setup": "nonexistent_setup" }),
    );
    assert!(err, "unknown setup filter must fail");
    let (err, _) = call_tool(&mut srv, "advisor_check", json!({ "op": "nonexistent_op" }));
    assert!(err, "unknown op filter must fail");

    // 4. advisor_fix emits canonical AdvisorFixReportJson
    let (err, fix_val) = call_tool(
        &mut srv,
        "advisor_fix",
        json!({ "op": "op_bad", "all": true }),
    );
    assert!(!err, "advisor_fix failed: {fix_val}");
    let fix_dto: AdvisorFixReportJson =
        serde_json::from_value(fix_val.clone()).expect("deserialize AdvisorFixReportJson");
    assert_eq!(fix_dto.project_name, "Advisor Scope Test");
    assert!(fix_dto.applied_count >= 1);
    assert!(fix_dto.before_report.is_some());
    assert!(fix_dto.after_report.is_some());
    let first_fix = &fix_val["applied_fixes"][0];
    assert!(first_fix["finding_title"].is_string());
    assert!(first_fix["finding_severity"].is_string());
    assert!(first_fix["fix_label"].is_string());
    assert!(first_fix["setup_name"].is_string());
    assert!(first_fix["op_name"].is_string());
    assert!(
        first_fix.get("finding").is_none() && first_fix.get("fix").is_none(),
        "canonical AppliedFixRecordJson must not emit legacy finding/fix keys: {first_fix}"
    );
}

#[test]
fn p60_m3_a_canonical_generate_cl_bundle_simulate_verify_and_carryover_build_gcode() {
    let tmp = TempDirGuard::new("canonical_pipeline");
    let proj_dir = tmp.0.join("proj");
    let posts_dir = proj_dir.join("posts");
    std::fs::create_dir_all(&posts_dir).unwrap();

    // Place a custom post profile inside <project_dir>/posts/ so PostProfileSource::ProjectOrBundle
    // provenance warning triggers in build_gcode.
    let mut custom_post = chip_post::builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "grbl")
        .expect("grbl builtin");
    custom_post.id = "custom_shop_grbl".to_string();
    custom_post.name = "Custom Shop GRBL".to_string();
    let custom_post_toml = custom_post.to_toml_string().unwrap();
    std::fs::write(
        posts_dir.join("custom_shop_grbl.post.toml"),
        custom_post_toml,
    )
    .unwrap();

    let mut srv = new_rw_server(tmp.0.join("cfg"));
    let (err, _) = call_tool(
        &mut srv,
        "project_new",
        json!({ "name": "Bracket", "machine_id": "carvera-air", "material_id": "al-6061" }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "setup_set_stock",
        json!({ "mode": "fixed_box", "width_x": 60.0, "depth_y": 40.0, "height_z": 20.0 }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "op_add",
        json!({
            "setup": "0",
            "strategy": "facing",
            "id": "op_face_top",
            "top": "stock_top",
            "bottom": "stock_top-2",
            "stepdown": "1.0"
        }),
    );
    assert!(!err);

    // Add Setup 2 with carryover from Setup 1 and custom project-local post profile
    let setup1_id = srv.backend().state().project().setups[0].id.clone();
    let setup1_name = srv.backend().state().project().setups[0].name.clone();
    let (err, s2) = call_tool(
        &mut srv,
        "setup_manage",
        json!({ "action": "add", "name": "Setup 2 Flip" }),
    );
    assert!(!err, "add setup 2 failed: {s2}");
    let setup2_id = s2["id"].as_str().unwrap().to_string();
    let (err, _) = call_tool(
        &mut srv,
        "setup_set_stock",
        json!({ "setup": setup2_id, "mode": "fixed_box", "width_x": 60.0, "depth_y": 40.0, "height_z": 20.0 }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "setup_manage",
        json!({
            "action": "set_carryover",
            "setup": setup2_id,
            "carryover_from_setup_id": setup1_id
        }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "op_add",
        json!({
            "setup": setup2_id,
            "strategy": "facing",
            "id": "op_face_step2",
            "top": "stock_top-2",
            "bottom": "stock_top-3",
            "stepdown": "1.0"
        }),
    );
    assert!(!err);

    // Save project into proj_dir so project_dir resolves <project_dir>/posts/custom_shop_grbl.post.toml
    let proj_path = proj_dir.join("carryover.chip.toml");
    let (err, _) = call_tool(
        &mut srv,
        "project_save",
        json!({ "output_path": proj_path.display().to_string() }),
    );
    assert!(!err);

    // 1. Canonical generate + ClExportBundle
    let cl_path = proj_dir.join("cl_bundle.json");
    let (err, gen_val) = call_tool(
        &mut srv,
        "generate",
        json!({ "emit_cl_path": cl_path.display().to_string() }),
    );
    assert!(!err, "generate failed: {gen_val}");
    let gen_dto: GenerateReportJson =
        serde_json::from_value(gen_val.clone()).expect("deserialize GenerateReportJson");
    assert!(gen_dto.passed);
    assert_eq!(gen_dto.generated_count, 2);
    assert_eq!(gen_dto.operations.len(), 2);
    assert_eq!(gen_dto.executed_op_ids.len(), 2);
    assert!(!gen_dto.setup_summaries.is_empty());
    assert!(
        gen_val["operations"][0].get("est_time_sec").is_none(),
        "canonical GenerateOpSummaryJson uses total_est_time_sec, not est_time_sec"
    );

    let cl_text = std::fs::read_to_string(&cl_path).unwrap();
    let cl_bundle: ClExportBundle =
        serde_json::from_str(&cl_text).expect("deserialize ClExportBundle");
    assert_eq!(
        cl_bundle.schema_version,
        ClExportBundle::CURRENT_SCHEMA_VERSION
    );
    assert_eq!(cl_bundle.setups.len(), 2);
    let key1 = ClExportBundle::op_key(&setup1_id, "op_face_top");
    let key2 = ClExportBundle::op_key(&setup2_id, "op_face_step2");
    assert!(cl_bundle.operations.contains_key(&key1));
    assert!(cl_bundle.operations.contains_key(&key2));
    assert!(!cl_bundle.operations[&key1].setup_name.is_empty());
    assert!(!cl_bundle.operations[&key1].op_name.is_empty());
    assert!(!cl_bundle.operations[&key1].op_kind.is_empty());

    // 2. Canonical simulate (default Auto backend, all_setups=true)
    let (err, sim_val) = call_tool(&mut srv, "simulate", json!({ "all_setups": true }));
    assert!(!err, "simulate failed: {sim_val}");
    let sim_dto: ProjectSimReportJson =
        serde_json::from_value(sim_val).expect("deserialize ProjectSimReportJson");
    assert!(sim_dto.passed);
    assert!(sim_dto.all_setups);
    assert_eq!(sim_dto.setups.len(), 2);
    assert!(!sim_dto.setups[0].backend.adapter_name.is_empty());
    assert!(!sim_dto.setups[0].total_time_hms.is_empty());
    assert_eq!(
        sim_dto.setups[1].carried_over_from_setup.as_deref(),
        Some(setup1_name.as_str())
    );

    // 3. build_gcode with multi-setup carryover chain + custom post provenance warning
    let out_dir = proj_dir.join("gcode_out");
    let (err, built_val) = call_tool(
        &mut srv,
        "build_gcode",
        json!({
            "output_dir": out_dir.display().to_string(),
            "post": "custom_shop_grbl",
            "allow_warnings": true
        }),
    );
    assert!(!err, "build_gcode failed: {built_val}");
    let built_dto: BuildSummaryJson =
        serde_json::from_value(built_val.clone()).expect("deserialize BuildSummaryJson");
    assert_eq!(built_dto.file_count, 2);
    assert_eq!(built_dto.files.len(), 2);
    assert_eq!(built_dto.simulation.len(), 2);
    // Setup 2 MUST have simulated on carried-over stock from Setup 1 (not raw stock!)
    assert_eq!(
        built_dto.simulation[1].carried_over_from_setup.as_deref(),
        Some(setup1_name.as_str()),
        "build_gcode must run multi-setup carryover chain"
    );
    assert!(
        built_dto.simulation[1].starting_stock_volume_mm3
            < built_dto.simulation[1].initial_stock_volume_mm3,
        "setup 2 starting volume ({}) must be strictly less than raw stock volume ({}) after setup 1 carryover",
        built_dto.simulation[1].starting_stock_volume_mm3,
        built_dto.simulation[1].initial_stock_volume_mm3
    );
    // Custom project-local post must emit provenance warning
    assert!(
        built_dto
            .warnings
            .iter()
            .any(|w| w.contains("custom_shop_grbl") && w.contains("project/bundle")),
        "expected custom-post provenance warning, got: {:?}",
        built_dto.warnings
    );
    // Canonical build_gcode_file_stem + single byte_count (no byte_len)
    let expected_stem_1 = build_gcode_file_stem("Bracket", &setup1_id).to_ascii_lowercase();
    assert!(
        built_dto.files[0]
            .filename
            .to_ascii_lowercase()
            .starts_with(&expected_stem_1),
        "expected filename starting with '{expected_stem_1}', got '{}'",
        built_dto.files[0].filename
    );
    assert!(built_val["files"][0].get("byte_len").is_none());
    assert!(built_dto.files[0].byte_count > 0);
    assert_eq!(built_dto.files[0].post_profile_id, "custom_shop_grbl");

    // build_summary.json on disk must also deserialize cleanly into BuildSummaryJson
    let on_disk: BuildSummaryJson =
        serde_json::from_str(&std::fs::read_to_string(out_dir.join("build_summary.json")).unwrap())
            .expect("disk build_summary.json must deserialize into BuildSummaryJson");
    assert_eq!(on_disk, built_dto);

    // 4. Canonical verify_gcode DTO (default Auto backend; T99 triggers fallback tool warning)
    let (err, vg_val) = call_tool(
        &mut srv,
        "verify_gcode",
        json!({
            "gcode_text": "G90 G21 G17\nT99 M6\nS12000 M3\nG0 X0 Y0 Z10\nG1 Z-1 F300\nG1 X20 F800\nG0 Z10\nM5\nM30\n"
        }),
    );
    assert!(!err, "verify_gcode failed: {vg_val}");
    let vg_dto: VerifyGcodeReportJson =
        serde_json::from_value(vg_val).expect("deserialize VerifyGcodeReportJson");
    assert!(vg_dto.passed);
    assert!(!vg_dto.strict);
    assert!(!vg_dto.passed_strict);
    assert_eq!(vg_dto.fallback_warning_count, 1);
    assert!(
        vg_dto
            .backend
            .as_ref()
            .is_some_and(|b| !b.adapter_name.is_empty())
    );
}
