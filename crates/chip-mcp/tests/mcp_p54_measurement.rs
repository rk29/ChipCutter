//! Phase 54 (`p54-m4`) integration tests for MCP measurement tools, per-setup simulation cache
//! & invalidation, Part-A parity, Tools B1–B6, read-only default mode, and negative query faults.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use chip_cad::{CadMeasurementReport, CadModelInspectionReport, encode_binary_stl};
use chip_cam::{ToolpathInspectionReport, ToolpathSummaryReport};
use chip_math::DVec3;
use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, McpDispatchOutcome, McpServer, tool_requires_write,
};
use chip_project::{SetupClearanceReport, SetupInspectionReport};
use chip_sim::{SimulationMetricsReport, StockCaliperReport};
use chip_sketch::SketchInspectionReport;
use chip_tools::ToolProfileReport;
use serde_json::{Value, json};

fn unique_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_p54_m4_{label}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rpc_ok(server: &mut McpServer<HeadlessMcpBackend>, req: Value) -> Value {
    let parsed_req = serde_json::from_value(req.clone()).expect("valid JSON-RPC request");
    match server.handle_request(parsed_req) {
        McpDispatchOutcome::Response(resp) => {
            assert!(
                resp.error.is_none(),
                "unexpected JSON-RPC error: {:?} for req: {req}",
                resp.error
            );
            resp.result.expect("expected JSON-RPC result")
        }
        McpDispatchOutcome::NotificationAccepted => {
            panic!("unexpected notification outcome for req: {req}")
        }
    }
}

fn init_server(backend: HeadlessMcpBackend) -> McpServer<HeadlessMcpBackend> {
    let mut srv = McpServer::new(backend);
    let _ = rpc_ok(
        &mut srv,
        json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        }),
    );
    srv
}

fn call_tool(server: &mut McpServer<HeadlessMcpBackend>, name: &str, args: Value) -> (bool, Value) {
    let res = rpc_ok(
        server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        }),
    );
    let is_err = res["isError"].as_bool().unwrap_or(false);
    let text = res["content"][0]["text"].as_str().unwrap_or("");
    let parsed = serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!(text));
    (is_err, parsed)
}

fn make_box_stl_bytes(dx: f64, dy: f64, dz: f64) -> Vec<u8> {
    let v = [
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(dx, 0.0, 0.0),
        DVec3::new(dx, dy, 0.0),
        DVec3::new(0.0, dy, 0.0),
        DVec3::new(0.0, 0.0, dz),
        DVec3::new(dx, 0.0, dz),
        DVec3::new(dx, dy, dz),
        DVec3::new(0.0, dy, dz),
    ];
    let tris = vec![
        // Bottom (-Z)
        [v[0], v[2], v[1]],
        [v[0], v[3], v[2]],
        // Top (+Z)
        [v[4], v[5], v[6]],
        [v[4], v[6], v[7]],
        // Front (-Y)
        [v[0], v[1], v[5]],
        [v[0], v[5], v[4]],
        // Back (+Y)
        [v[2], v[3], v[7]],
        [v[2], v[7], v[6]],
        // Left (-X)
        [v[0], v[4], v[7]],
        [v[0], v[7], v[3]],
        // Right (+X)
        [v[1], v[2], v[6]],
        [v[1], v[6], v[5]],
    ];
    encode_binary_stl("p54_box", &tris)
}

#[test]
fn p54_new_tools_catalog_schemas_and_read_only_default_mode() {
    let tmp = unique_temp_dir("readonly");
    let cfg_dir = tmp.join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let proj_path = tmp.join("plate_p54.chip.toml");

    // 1. Author a rich project (sample + 2D sketch with 2 circles + vise) in RW session and save.
    {
        let rw_backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir.clone()),
            allow_write: true,
        })
        .unwrap();
        let mut rw = init_server(rw_backend);

        let (err, _) = call_tool(
            &mut rw,
            "samples_manage",
            json!({ "action": "load", "slug": "machined-plate" }),
        );
        assert!(!err);

        let (err, _) = call_tool(
            &mut rw,
            "workholding_add",
            json!({ "kind": "vise", "vise_preset": "generic" }),
        );
        assert!(!err);

        let (err, sk) = call_tool(
            &mut rw,
            "sketch_manage",
            json!({ "action": "create", "id": "sk_p54", "name": "P54 Datum Sketch" }),
        );
        assert!(!err, "create sketch failed: {sk}");
        let (err, _) = call_tool(
            &mut rw,
            "sketch_manage",
            json!({ "action": "add_circle", "sketch": "sk_p54", "x": 10.0, "y": 10.0, "diameter": 8.0 }),
        );
        assert!(!err);
        let (err, _) = call_tool(
            &mut rw,
            "sketch_manage",
            json!({ "action": "add_circle", "sketch": "sk_p54", "x": 30.0, "y": 10.0, "diameter": 6.0 }),
        );
        assert!(!err);

        let (err, saved) = call_tool(
            &mut rw,
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        );
        assert!(!err, "project_save failed: {saved}");
    }

    // 2. Open in default READ-ONLY mode (`allow_write = false`).
    let ro_backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: Some(proj_path),
        config_dir: Some(cfg_dir),
        allow_write: false,
    })
    .unwrap();
    let mut ro = init_server(ro_backend);

    // Verify all 3 new tools appear in tools/list with readOnlyHint=true and tool_requires_write=false.
    let tools_res = rpc_ok(
        &mut ro,
        json!({"jsonrpc": "2.0", "id": 10, "method": "tools/list"}),
    );
    let tools = tools_res["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 56);
    for new_tool in ["toolpath_inspect", "sketch_inspect", "tools_inspect"] {
        let entry = tools
            .iter()
            .find(|t| t["name"] == new_tool)
            .unwrap_or_else(|| panic!("missing new tool '{new_tool}' in tools/list"));
        assert_eq!(
            entry["annotations"]["readOnlyHint"],
            json!(true),
            "'{new_tool}' must advertise readOnlyHint=true"
        );
        assert!(
            !tool_requires_write(new_tool, &json!({})),
            "'{new_tool}' must not require write access"
        );
    }
    assert!(!tool_requires_write(
        "simulate",
        &json!({ "query_only": true })
    ));

    // 3. `cad_inspect` with topology + expand_face succeeds under read-only mode & deserializes.
    let (err, cad_basic) = call_tool(&mut ro, "cad_inspect", json!({ "include_topology": true }));
    assert!(!err, "cad_inspect failed: {cad_basic}");
    let cad_rep: CadModelInspectionReport =
        serde_json::from_value(cad_basic.clone()).expect("deserialize CadModelInspectionReport");
    assert!(cad_rep.has_3d_geometry);
    assert!(cad_rep.planar_face_count >= 6);
    assert!(cad_rep.faces_topology.is_some());
    assert!(cad_basic["detected_unit"].is_string());
    assert!(cad_basic["cone_faces"].is_u64());
    assert!(cad_basic["freeform_faces"].is_u64());
    let first_face_id = cad_rep.faces_topology.as_ref().unwrap()[0].face_id;

    let (err, cad_exp) = call_tool(
        &mut ro,
        "cad_inspect",
        json!({ "include_topology": true, "expand_face": first_face_id }),
    );
    assert!(!err, "cad_inspect expand_face failed: {cad_exp}");
    let cad_exp_rep: CadModelInspectionReport = serde_json::from_value(cad_exp).unwrap();
    assert_eq!(
        cad_exp_rep
            .topology_expansion
            .as_ref()
            .unwrap()
            .seed_face_id,
        first_face_id
    );

    // 4. `setup_inspect` routes through ProjectQuery::InspectSetup & preserves legacy keys.
    let (err, setup_val) = call_tool(&mut ro, "setup_inspect", json!({}));
    assert!(!err, "setup_inspect failed: {setup_val}");
    assert!(setup_val["wcs_frame"]["origin_mm"].is_array());
    assert!(setup_val["resolved"]["clearance_z_wcs"].is_f64());
    let setup_rep: SetupInspectionReport =
        serde_json::from_value(setup_val["setup_inspection"].clone())
            .expect("deserialize SetupInspectionReport");
    assert_eq!(setup_rep.setup_idx, 0);
    assert_eq!(setup_rep.enabled_fixture_count, 1);

    // 5. `measure` CAD single/pair modes (face, edge, edges, vertex, vertices, sketch_pair, mesh_point, targets)
    //    and `layout_clearances`.
    let (err, entities) = call_tool(&mut ro, "measure", json!({ "mode": "entities" }));
    assert!(!err, "measure entities failed: {entities}");
    assert!(entities["welded_vertex_count"].as_u64().unwrap() > 0);
    let bore_face = entities["logical_holes"][0]["representative_face_id"]
        .as_u64()
        .unwrap();

    for (label, args) in [
        ("bore", json!({ "mode": "bore", "face_a": bore_face })),
        ("face", json!({ "mode": "face", "face_a": first_face_id })),
        ("edge", json!({ "mode": "edge", "edge_a": 0 })),
        (
            "edges",
            json!({ "mode": "edges", "edge_a": 0, "edge_b": 1 }),
        ),
        ("vertex", json!({ "mode": "vertex", "vertex_a": 0 })),
        (
            "vertices",
            json!({ "mode": "vertices", "vertex_a": 0, "vertex_b": 1 }),
        ),
        (
            "sketch_pair",
            json!({ "mode": "sketch_pair", "sketch_a": "sk_p54", "entity_a": 0, "entity_b": 1 }),
        ),
        (
            "mesh_point",
            json!({ "mode": "mesh_point", "point_a": [0.0, 0.0, 0.0], "point_b": [10.0, 0.0, 0.0] }),
        ),
    ] {
        let (err, mval) = call_tool(&mut ro, "measure", args);
        assert!(!err, "measure mode='{label}' failed: {mval}");
        let mrep: CadMeasurementReport = serde_json::from_value(mval.clone()).unwrap_or_else(|e| {
            panic!("deserialize CadMeasurementReport for '{label}': {e}\n{mval}")
        });
        assert!(!mrep.summary_mm.is_empty());
        assert!(mval["measurement"].is_object());
    }

    let (err, clr_val) = call_tool(&mut ro, "measure", json!({ "mode": "layout_clearances" }));
    assert!(!err, "measure layout_clearances failed: {clr_val}");
    let clr_rep: SetupClearanceReport =
        serde_json::from_value(clr_val).expect("deserialize SetupClearanceReport");
    assert_eq!(clr_rep.setup_idx, 0);
    assert_eq!(clr_rep.vise_readouts.len(), 1);

    // 6. `sketch_inspect` succeeds under read-only mode & deserializes to SketchInspectionReport.
    let (err, sk_val) = call_tool(
        &mut ro,
        "sketch_inspect",
        json!({ "sketch": "sk_p54", "entity_a": 0, "entity_b": 1 }),
    );
    assert!(!err, "sketch_inspect failed: {sk_val}");
    let sk_rep: SketchInspectionReport =
        serde_json::from_value(sk_val).expect("deserialize SketchInspectionReport");
    assert_eq!(sk_rep.sketch_id, "sk_p54");
    assert_eq!(sk_rep.entity_count, 2);
    assert_eq!(sk_rep.circle_count, 2);
    let pair = sk_rep.pair_distance.as_ref().expect("pair_distance");
    assert!((pair.center_distance_mm - 20.0).abs() < 1e-6);

    // 7. `tools_inspect` succeeds under read-only mode & deserializes to ToolProfileReport.
    let (err, tool_val) = call_tool(
        &mut ro,
        "tools_inspect",
        json!({ "tool": "T1", "probe_dz_mm": [0.0, 2.0, 10.0, 30.0] }),
    );
    assert!(!err, "tools_inspect failed: {tool_val}");
    let tool_rep: ToolProfileReport =
        serde_json::from_value(tool_val).expect("deserialize ToolProfileReport");
    assert_eq!(tool_rep.probes.len(), 4);
    assert!(tool_rep.cutting_diameter_mm > 0.0);

    // 8. `generate` emits canonical Part A4 ToolpathSummaryReport fields under read-only mode.
    let (err, gen_val) = call_tool(&mut ro, "generate", json!({}));
    assert!(!err, "generate failed: {gen_val}");
    let ops = gen_val["operations"].as_array().unwrap();
    assert!(!ops.is_empty());
    let first_op_sum: ToolpathSummaryReport =
        serde_json::from_value(ops[0].clone()).expect("deserialize ToolpathSummaryReport");
    assert!(first_op_sum.segment_count > 0);
    assert!(first_op_sum.pass_count > 0);
    assert!(first_op_sum.max_feed_mm_min > 0.0);
    assert!(ops[0]["tab_markers_wcs"].is_array());
    assert!(ops[0]["rapid_lifts_inserted"].is_u64());
    assert!(ops[0]["bounds_min_wcs"].is_array());
    assert!(ops[0]["bounds_max_wcs"].is_array());

    // 9. `toolpath_inspect` succeeds under read-only mode & deserializes to ToolpathInspectionReport.
    let first_op_id = first_op_sum.op_id.clone();
    let (err, tp_val) = call_tool(
        &mut ro,
        "toolpath_inspect",
        json!({ "op": first_op_id, "include_clearances": true }),
    );
    assert!(!err, "toolpath_inspect failed: {tp_val}");
    let tp_rep: ToolpathInspectionReport =
        serde_json::from_value(tp_val).expect("deserialize ToolpathInspectionReport");
    assert!(tp_rep.distinct_z_level_count >= 1);
    assert!(tp_rep.min_fixture_clearance_3d_mm.is_some());

    // 10. `simulate` populates sim_results cache; `simulate(query_only=true)` and
    //     `measure(source="simulated_stock", ...)` succeed under read-only mode.
    let (err, sim_val) = call_tool(&mut ro, "simulate", json!({ "backend": "cpu" }));
    assert!(!err, "simulate failed: {sim_val}");
    assert_eq!(ro.backend().state().sim_results.len(), 1);

    let (err, q_sim) = call_tool(&mut ro, "simulate", json!({ "query_only": true }));
    assert!(!err, "simulate query_only failed: {q_sim}");
    assert_eq!(q_sim["query_only"], json!(true));
    let sim_metrics: SimulationMetricsReport = serde_json::from_value(q_sim["metrics"].clone())
        .expect("deserialize SimulationMetricsReport");
    assert!(sim_metrics.initial_stock_volume_mm3 > 0.0);
    assert!(sim_metrics.removed_volume_mm3 > 0.0);

    let (err, pt_val) = call_tool(
        &mut ro,
        "measure",
        json!({
            "source": "simulated_stock",
            "probe_kind": "point",
            "point_wcs": [0.0, 0.0, 0.0]
        }),
    );
    assert!(!err, "simulated_stock point probe failed: {pt_val}");
    let pt_rep: StockCaliperReport =
        serde_json::from_value(pt_val).expect("deserialize StockCaliperReport::Point");
    assert!(matches!(pt_rep, StockCaliperReport::Point(_)));

    let (err, ray_val) = call_tool(
        &mut ro,
        "measure",
        json!({
            "source": "simulated_stock",
            "probe_kind": "ray",
            "origin_wcs": [0.0, 0.0, 50.0],
            "dir_wcs": [0.0, 0.0, -1.0]
        }),
    );
    assert!(!err, "simulated_stock ray probe failed: {ray_val}");
    let ray_rep: StockCaliperReport =
        serde_json::from_value(ray_val).expect("deserialize StockCaliperReport::Ray");
    assert!(matches!(ray_rep, StockCaliperReport::Ray(_)));

    let (err, tabs_val) = call_tool(
        &mut ro,
        "measure",
        json!({
            "source": "simulated_stock",
            "probe_kind": "verify_tabs"
        }),
    );
    assert!(!err, "simulated_stock verify_tabs failed: {tabs_val}");
    let tabs_rep: StockCaliperReport =
        serde_json::from_value(tabs_val).expect("deserialize StockCaliperReport::VerifyTabs");
    assert!(matches!(tabs_rep, StockCaliperReport::VerifyTabs(_)));

    let cx = 0.5 * (setup_rep.stock_aabb_min_wcs[0] + setup_rep.stock_aabb_max_wcs[0]);
    let cy = 0.5 * (setup_rep.stock_aabb_min_wcs[1] + setup_rep.stock_aabb_max_wcs[1]);
    let z_top = setup_rep.stock_aabb_max_wcs[2];
    let (err, grv_val) = call_tool(
        &mut ro,
        "measure",
        json!({
            "source": "simulated_stock",
            "probe_kind": "groove_section",
            "start_xy_wcs": [cx - 10.0, cy],
            "end_xy_wcs": [cx + 10.0, cy],
            "z_ref_wcs": z_top
        }),
    );
    assert!(!err, "simulated_stock groove_section failed: {grv_val}");
    let grv_rep: StockCaliperReport =
        serde_json::from_value(grv_val).expect("deserialize StockCaliperReport::GrooveSection");
    assert!(matches!(grv_rep, StockCaliperReport::GrooveSection(_)));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn p54_cad_inspect_mesh_watertight_and_dxf_parity() {
    let tmp = unique_temp_dir("mesh_dxf");
    let stl_path = tmp.join("box.stl");
    std::fs::write(&stl_path, make_box_stl_bytes(20.0, 10.0, 5.0)).unwrap();

    let dxf_path = tmp.join("layers.dxf");
    let dxf_text = "\
0
SECTION
2
ENTITIES
0
CIRCLE
8
OUTER
10
15.0
20
15.0
40
4.0
0
CIRCLE
8
HOLES
10
28.0
20
15.0
40
2.5
0
LWPOLYLINE
8
OUTER
90
4
70
1
10
0.0
20
0.0
10
40.0
20
0.0
10
40.0
20
30.0
10
0.0
20
30.0
0
ENDSEC
0
EOF
";
    std::fs::write(&dxf_path, dxf_text).unwrap();

    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: None,
        allow_write: false,
    })
    .unwrap();
    let mut srv = init_server(backend);

    let (err, stl_val) = call_tool(
        &mut srv,
        "cad_inspect",
        json!({ "path": stl_path.display().to_string() }),
    );
    assert!(!err, "STL cad_inspect failed: {stl_val}");
    assert_eq!(stl_val["is_watertight"], json!(true));
    assert_eq!(stl_val["is_manifold"], json!(true));
    assert!((stl_val["signed_volume_mm3"].as_f64().unwrap() - 1000.0).abs() < 1e-3);
    let stl_rep: CadModelInspectionReport = serde_json::from_value(stl_val).unwrap();
    assert!(stl_rep.mesh_summary.as_ref().unwrap().is_watertight);

    let (err, dxf_val) = call_tool(
        &mut srv,
        "cad_inspect",
        json!({ "path": dxf_path.display().to_string() }),
    );
    assert!(!err, "DXF cad_inspect failed: {dxf_val}");
    assert_eq!(dxf_val["format"], json!("dxf"));
    assert_eq!(dxf_val["circle_count"], json!(2));
    assert_eq!(dxf_val["total_inner_island_count"], json!(1));
    let layers = dxf_val["available_layers"].as_array().unwrap();
    assert!(layers.len() >= 2);
    let sk_rep: SketchInspectionReport =
        serde_json::from_value(dxf_val["sketch_inspection"].clone()).unwrap();
    assert_eq!(sk_rep.circle_count, 2);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn p54_sim_results_cache_invalidation_on_setup_op_carryover_and_project_reset() {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: None,
        allow_write: true,
    })
    .unwrap();
    let mut srv = init_server(backend);

    let (err, _) = call_tool(
        &mut srv,
        "samples_manage",
        json!({ "action": "load", "slug": "two-sided-vise" }),
    );
    assert!(!err);
    assert!(srv.backend().state().project().setups.len() >= 2);
    let setup0_id = srv.backend().state().project().setups[0].id.clone();
    let setup1_id = srv.backend().state().project().setups[1].id.clone();
    let (err, _) = call_tool(
        &mut srv,
        "setup_manage",
        json!({
            "action": "set_carryover",
            "setup": setup1_id,
            "carryover_from_setup_id": setup0_id
        }),
    );
    assert!(!err);

    // Simulate all setups -> populates both setup 0 and setup 1 in sim_results.
    let (err, sim_all) = call_tool(
        &mut srv,
        "simulate",
        json!({ "all_setups": true, "backend": "cpu" }),
    );
    assert!(!err, "simulate all_setups failed: {sim_all}");
    assert!(srv.backend().state().sim_results.contains_key(&setup0_id));
    assert!(srv.backend().state().sim_results.contains_key(&setup1_id));

    // Query-only multi-setup summary succeeds without re-running simulation.
    let (err, q_multi) = call_tool(
        &mut srv,
        "simulate",
        json!({ "query_only": true, "all_setups": true }),
    );
    assert!(!err, "query_only multi_setup failed: {q_multi}");
    assert_eq!(q_multi["multi_setup"]["setup_count"], json!(2));

    // Editing an op in Setup 1 invalidates Setup 1 ONLY (Setup 0 stays cached!).
    let op1_id = srv.backend().state().project().setups[1].operations[0]
        .id
        .clone();
    let (err, _) = call_tool(
        &mut srv,
        "op_edit",
        json!({ "setup": setup1_id, "op": op1_id, "feed": 750.0 }),
    );
    assert!(!err);
    assert!(
        srv.backend().state().sim_results.contains_key(&setup0_id),
        "upstream setup 0 should remain cached when downstream setup 1 is edited"
    );
    assert!(
        !srv.backend().state().sim_results.contains_key(&setup1_id),
        "edited setup 1 must be invalidated"
    );

    // Re-simulate all setups, then edit Setup 0 -> MUST invalidate BOTH Setup 0 and carryover Setup 1!
    let (err, _) = call_tool(
        &mut srv,
        "simulate",
        json!({ "all_setups": true, "backend": "cpu" }),
    );
    assert!(!err);
    let op0_id = srv.backend().state().project().setups[0].operations[0]
        .id
        .clone();
    let (err, _) = call_tool(
        &mut srv,
        "op_edit",
        json!({ "setup": setup0_id, "op": op0_id, "feed": 650.0 }),
    );
    assert!(!err);
    assert!(
        srv.backend().state().sim_results.is_empty(),
        "editing upstream setup 0 must invalidate setup 0 and downstream carryover setup 1"
    );

    // Querying simulated stock after invalidation must fail with unsimulated-setup.
    let (err, stale_probe) = call_tool(
        &mut srv,
        "measure",
        json!({
            "source": "simulated_stock",
            "setup": setup0_id,
            "probe_kind": "point",
            "point_wcs": [0.0, 0.0, 0.0]
        }),
    );
    assert!(err, "stale probe must fail");
    assert!(
        stale_probe.to_string().contains("unsimulated-setup"),
        "expected unsimulated-setup error, got: {stale_probe}"
    );

    // Re-simulate Setup 0, then project_new clears sim_results.
    let (err, _) = call_tool(
        &mut srv,
        "simulate",
        json!({ "setup": setup0_id, "backend": "cpu" }),
    );
    assert!(!err);
    assert!(!srv.backend().state().sim_results.is_empty());
    let (err, _) = call_tool(&mut srv, "project_new", json!({ "name": "Fresh" }));
    assert!(!err);
    assert!(srv.backend().state().sim_results.is_empty());
}

#[test]
fn p54_negative_query_faults_return_crisp_error_codes() {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: None,
        allow_write: true,
    })
    .unwrap();
    let mut srv = init_server(backend);

    let (err, _) = call_tool(
        &mut srv,
        "samples_manage",
        json!({ "action": "load", "slug": "machined-plate" }),
    );
    assert!(!err);

    // Add a sketch for sketch negative tests.
    let (err, _) = call_tool(
        &mut srv,
        "sketch_manage",
        json!({ "action": "create", "id": "sk_neg" }),
    );
    assert!(!err);
    let (err, _) = call_tool(
        &mut srv,
        "sketch_manage",
        json!({ "action": "add_circle", "sketch": "sk_neg", "x": 0.0, "y": 0.0, "diameter": 10.0 }),
    );
    assert!(!err);

    // Find a planar face ID to test incompatible bore measurement.
    let (err, ents) = call_tool(&mut srv, "measure", json!({ "mode": "entities" }));
    assert!(!err);
    let planar_face = ents["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "plane")
        .unwrap()["face_id"]
        .as_u64()
        .unwrap();

    // 1. Out-of-range setup index
    for (tool, args) in [
        ("setup_inspect", json!({ "setup": "99" })),
        (
            "measure",
            json!({ "mode": "layout_clearances", "setup": "99" }),
        ),
        ("toolpath_inspect", json!({ "setup": "99", "op": "0" })),
        ("simulate", json!({ "query_only": true, "setup": "99" })),
    ] {
        let (is_err, payload) = call_tool(&mut srv, tool, args);
        assert!(is_err, "{tool} should reject out-of-range setup");
        assert!(
            payload.to_string().contains("out-of-range-setup-index"),
            "{tool} expected out-of-range-setup-index, got: {payload}"
        );
    }

    // 2. Out-of-range op index
    let (is_err, payload) = call_tool(
        &mut srv,
        "toolpath_inspect",
        json!({ "setup": "0", "op": "99" }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("out-of-range-operation-index"),
        "got: {payload}"
    );

    // 3. Ungenerated operation
    let (is_err, payload) = call_tool(
        &mut srv,
        "toolpath_inspect",
        json!({ "setup": "0", "op": "0" }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("ungenerated-operation"),
        "got: {payload}"
    );

    // 4. Unsimulated setup
    let (is_err, payload) = call_tool(&mut srv, "simulate", json!({ "query_only": true }));
    assert!(is_err);
    assert!(
        payload.to_string().contains("unsimulated-setup"),
        "got: {payload}"
    );

    // 5. Unknown face ID & unknown edge ID & incompatible measure pair
    let (is_err, payload) = call_tool(&mut srv, "cad_inspect", json!({ "expand_face": 999_999 }));
    assert!(is_err);
    assert!(
        payload.to_string().contains("unknown-face-id"),
        "got: {payload}"
    );

    let (is_err, payload) = call_tool(
        &mut srv,
        "measure",
        json!({ "mode": "face", "face_a": 999_999 }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("unknown-face-id"),
        "got: {payload}"
    );

    let (is_err, payload) = call_tool(
        &mut srv,
        "measure",
        json!({ "mode": "edge", "edge_a": 999_999 }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("unknown-edge-id"),
        "got: {payload}"
    );

    let (is_err, payload) = call_tool(
        &mut srv,
        "measure",
        json!({ "mode": "bore", "face_a": planar_face }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("incompatible-measure-pair"),
        "got: {payload}"
    );

    // 6. Sketch not found & out-of-range entity index
    let (is_err, payload) = call_tool(
        &mut srv,
        "sketch_inspect",
        json!({ "sketch": "missing_sketch_xyz" }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("sketch-not-found"),
        "got: {payload}"
    );

    let (is_err, payload) = call_tool(
        &mut srv,
        "sketch_inspect",
        json!({ "sketch": "sk_neg", "entity_a": 0, "entity_b": 42 }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("entity-not-found"),
        "got: {payload}"
    );

    // 7. Unknown tool ID & negative axial height dZ
    let (is_err, payload) = call_tool(
        &mut srv,
        "tools_inspect",
        json!({ "tool": "nonexistent_tool_xyz" }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("unknown-tool-id"),
        "got: {payload}"
    );

    let (is_err, payload) = call_tool(
        &mut srv,
        "tools_inspect",
        json!({ "tool": "T1", "probe_dz_mm": [2.0, -1.5] }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("negative-axial-height"),
        "got: {payload}"
    );

    // 8. Zero-length ray on simulated stock
    let (err, _) = call_tool(&mut srv, "simulate", json!({ "backend": "cpu" }));
    assert!(!err);
    let (is_err, payload) = call_tool(
        &mut srv,
        "measure",
        json!({
            "source": "simulated_stock",
            "probe_kind": "ray",
            "origin_wcs": [0.0, 0.0, 20.0],
            "dir_wcs": [0.0, 0.0, 0.0]
        }),
    );
    assert!(is_err);
    assert!(
        payload.to_string().contains("zero-length-ray"),
        "got: {payload}"
    );
}

#[test]
fn p54_rotary_u_zones_post_sim_caliper_probe() {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: None,
        allow_write: true,
    })
    .unwrap();
    let mut srv = init_server(backend);

    let (err, loaded) = call_tool(
        &mut srv,
        "samples_manage",
        json!({ "action": "load", "slug": "09-rotary-shaft" }),
    );
    assert!(!err, "load rotary sample failed: {loaded}");

    let (err, setup_val) = call_tool(&mut srv, "setup_inspect", json!({}));
    assert!(!err, "rotary setup_inspect failed: {setup_val}");
    let rot_rep: SetupInspectionReport =
        serde_json::from_value(setup_val["setup_inspection"].clone()).unwrap();
    let rot = rot_rep
        .rotary
        .expect("rotary setup must have rotary envelope");
    let u_mid = 0.5 * (rot.stock_u_min + rot.stock_u_max);

    let (err, sim_val) = call_tool(&mut srv, "simulate", json!({ "backend": "cpu" }));
    assert!(!err, "rotary simulate failed: {sim_val}");

    let (err, rz_val) = call_tool(
        &mut srv,
        "measure",
        json!({
            "source": "simulated_stock",
            "probe_kind": "rotary_u_zones",
            "zones": [{ "u_min_mm": u_mid - 10.0, "u_max_mm": u_mid + 10.0 }],
            "tolerance_mm": 0.1
        }),
    );
    assert!(!err, "rotary_u_zones probe failed: {rz_val}");
    let rep: StockCaliperReport =
        serde_json::from_value(rz_val).expect("deserialize StockCaliperReport::RotaryUZones");
    match rep {
        StockCaliperReport::RotaryUZones(r) => {
            assert_eq!(r.zones.len(), 1);
            assert!(r.zones[0].sample_count > 0);
            assert!(r.zones[0].max_radius_mm >= r.zones[0].min_radius_mm);
        }
        other => panic!("expected RotaryUZones report, got {other:?}"),
    }
}
