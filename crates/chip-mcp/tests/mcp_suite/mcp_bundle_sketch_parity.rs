//! Integration tests verifying all 28 `p44-m1` MCP schema & structured-JSON response parity updates.

use chip_cad::MeasurementResult;
use serde_json::{Value, json};

use super::common::{TempDirGuard, call_tool, call_tool_ok, new_rw_server};

#[test]
fn p44_parity_tools_calc_posts_machines_and_fusion_import() {
    let tmp = TempDirGuard::new("tools_profiles");
    let cfg = tmp.0.join("cfg");
    let mut srv = new_rw_server(cfg);

    // 1. tools_calc: feed_mm_min + max_thinning_mult + lead/ramp/plunge
    let calc = call_tool_ok(
        &mut srv,
        "tools_calc",
        json!({
            "diameter_mm": 6.0,
            "flutes": 3,
            "surface_speed_m_min": 180.0,
            "feed_mm_min": 1200.0,
            "ae_mm": 0.3,
            "max_thinning_mult": 1.8
        }),
    );
    assert!((calc["feed_mm_min"].as_f64().unwrap() - 1200.0).abs() < 1e-6);
    assert!(calc["chipload_mm"].as_f64().unwrap() > 0.0);
    assert!(calc["lead_feed_mm_min"].as_f64().unwrap() > 0.0);
    let thin = &calc["chip_thinning"];
    assert_eq!(thin["thinning_active"], true);
    assert!((thin["max_thinning_mult"].as_f64().unwrap() - 1.8).abs() < 1e-6);
    assert!(thin["applied_multiplier"].as_f64().unwrap() <= 1.8001);

    // 2. posts_manage(clone + edit coord_decimals)
    call_tool_ok(
        &mut srv,
        "posts_manage",
        json!({ "action": "clone", "id": "grbl", "new_id": "custom_grbl_p44", "name": "Custom GRBL" }),
    );
    let edited_post = call_tool_ok(
        &mut srv,
        "posts_manage",
        json!({ "action": "edit", "id": "custom_grbl_p44", "coord_decimals": 4 }),
    );
    assert_eq!(edited_post["coord_decimals"], 4);
    let insp_post = call_tool_ok(
        &mut srv,
        "posts_manage",
        json!({ "action": "inspect", "id": "custom_grbl_p44" }),
    );
    assert_eq!(insp_post["coord_decimals"], 4);

    // 3. machines_manage(clone + edit travel_x_mm)
    call_tool_ok(
        &mut srv,
        "machines_manage",
        json!({ "action": "clone", "id": "generic", "new_id": "custom_mach_p44", "name": "Custom Mach" }),
    );
    let edited_mach = call_tool_ok(
        &mut srv,
        "machines_manage",
        json!({ "action": "edit", "id": "custom_mach_p44", "travel_x_mm": 450.0 }),
    );
    assert!((edited_mach["travel_mm"][0].as_f64().unwrap() - 450.0).abs() < 1e-6);

    // 4. tools_manage(import_fusion) emits warnings[] and imported_tools[]
    let fusion_json = json!({
        "data": [{
            "guid": "p44-tool-1",
            "type": "flat end mill",
            "description": "6mm 3F Flat",
            "unit": "millimeters",
            "geometry": { "DC": 6.0, "LCF": 18.0, "OAL": 50.0, "SFDM": 6.0, "NOF": 3 },
            "post-process": { "number": 11 }
        }]
    });
    let fusion_path = tmp.0.join("fusion.json");
    std::fs::write(&fusion_path, serde_json::to_string(&fusion_json).unwrap()).unwrap();
    let imported = call_tool_ok(
        &mut srv,
        "tools_manage",
        json!({ "action": "import_fusion", "fusion_path": fusion_path.display().to_string() }),
    );
    assert_eq!(imported["imported_count"], 1);
    assert!(imported["warnings"].is_array());
    assert_eq!(imported["imported_tools"].as_array().unwrap().len(), 1);
}

#[test]
fn p44_parity_measure_reach_reload_sketch_and_setup_pose_stock() {
    let tmp = TempDirGuard::new("cad_setup_sketch");
    let mut srv = new_rw_server(tmp.0.join("cfg"));

    // Load machined-plate sample (has planar faces, bores, and operations)
    call_tool_ok(
        &mut srv,
        "samples_manage",
        json!({ "action": "load", "slug": "machined-plate" }),
    );

    // 1. measure structured JSON deserializes cleanly to MeasurementResult
    let entities = call_tool_ok(&mut srv, "measure", json!({ "mode": "entities" }));
    let holes = entities["logical_holes"].as_array().unwrap();
    assert!(!holes.is_empty());
    let bore_face = holes[0]["representative_face_id"].as_u64().unwrap();
    let bore_res = call_tool_ok(
        &mut srv,
        "measure",
        json!({ "mode": "bore", "face_a": bore_face }),
    );
    let parsed_meas: MeasurementResult = serde_json::from_value(bore_res["measurement"].clone())
        .expect("structured MeasurementResult");
    assert!(matches!(
        parsed_meas,
        MeasurementResult::SingleEntity { .. }
    ));

    // 2. reach_analyze emits tool lengths and issue_counts
    let reach = call_tool_ok(&mut srv, "reach_analyze", json!({}));
    assert!(reach["tool_flute_length_mm"].as_f64().unwrap() > 0.0);
    assert!(reach["tool_stickout_length_mm"].as_f64().unwrap() > 0.0);
    assert!(reach["issue_counts"]["total"].is_u64());

    // 3. setup_inspect emits wcs_frame; setup_set_model_pose supports rot_axis+rot_angle_deg;
    //    setup_set_stock supports optional mode + stock_translate_mm
    let insp = call_tool_ok(&mut srv, "setup_inspect", json!({}));
    assert!(insp["wcs_frame"]["origin_mm"].is_array());
    assert!(insp["resolved"]["wcs_frame"]["z_axis"].is_array());

    call_tool_ok(
        &mut srv,
        "setup_set_model_pose",
        json!({ "rot_axis": [0.0, 0.0, 1.0], "rot_angle_deg": 90.0, "translate_mm": [1.0, 2.0, 0.0] }),
    );
    let stock_tr = call_tool_ok(
        &mut srv,
        "setup_set_stock",
        json!({ "stock_translate_mm": [0.5, -0.5, 0.0] }),
    );
    assert_eq!(
        stock_tr["stock_transform"]["translate_mm"],
        json!([0.5, -0.5, 0.0])
    );

    // Reset pose/stock
    let _ = call_tool(&mut srv, "setup_set_model_pose", json!({ "reset": true }));
    let _ = call_tool(
        &mut srv,
        "setup_set_stock",
        json!({ "stock_translate_mm": [0.0, 0.0, 0.0] }),
    );

    // 4. op_edit emits invalidated_op_ids[]
    let ops = call_tool_ok(&mut srv, "op_list", json!({}));
    let first_op_id = ops["operations"][0]["id"].as_str().unwrap().to_string();
    let edited = call_tool_ok(
        &mut srv,
        "op_edit",
        json!({ "op": first_op_id, "stepdown": "1.5" }),
    );
    let inv = edited["invalidated_op_ids"].as_array().unwrap();
    assert!(inv.iter().any(|v| v.as_str() == Some(first_op_id.as_str())));

    // 5. sketch_manage ParamLength expression strings + hershey_mono/h_align/v_align
    call_tool_ok(
        &mut srv,
        "sketch_manage",
        json!({ "action": "create", "id": "sk_expr", "name": "Expr Sketch" }),
    );
    call_tool_ok(
        &mut srv,
        "sketch_manage",
        json!({
            "action": "add_rect",
            "sketch": "sk_expr",
            "sub_layer": "PERIMETER",
            "anchor": "center",
            "x": "stock_x / 2",
            "y": "stock_y / 2",
            "width": "stock_x - 4",
            "height": "stock_y - 4"
        }),
    );
    call_tool_ok(
        &mut srv,
        "sketch_manage",
        json!({
            "action": "add_text",
            "sketch": "sk_expr",
            "text": "P44",
            "font": "hershey_mono",
            "h_align": "center",
            "v_align": "middle",
            "height": 8.0
        }),
    );

    // 6. workholding_add plate/pin/plate_clamp + setup_set_wcs fixture_pin + probed_pin_datum
    let plate = call_tool_ok(
        &mut srv,
        "workholding_add",
        json!({ "kind": "plate", "plate_preset": "smw_metric" }),
    );
    let plate_id = plate["fixture_id"].as_str().unwrap().to_string();
    let pin = call_tool_ok(
        &mut srv,
        "workholding_add",
        json!({
            "kind": "pin",
            "fixture_id": plate_id,
            "grid": [0, 0],
            "diameter_mm": 6.0,
            "protrusion_mm": 6.0,
            "is_reference_datum": true,
            "snap_to_nearest_valid": true
        }),
    );
    let pin_id = pin["pin_id"].as_str().unwrap().to_string();
    let wcs_res = call_tool_ok(
        &mut srv,
        "setup_set_wcs",
        json!({
            "origin_mode": "fixture_pin",
            "fixture_id": plate_id,
            "pin_id": pin_id,
            "z_datum": "top_of_part",
            "emit_probe_datum_macro": true
        }),
    );
    assert_eq!(wcs_res["emit_probe_datum_macro"], true);
    assert!(wcs_res["probed_pin_datum"].is_object());
}

#[test]
fn p44_parity_simulate_build_gcode_and_cad_import_2d() {
    let tmp = TempDirGuard::new("sim_build_2d");
    let mut srv = new_rw_server(tmp.0.join("cfg"));

    // 1. cad_import_2d with svg_dpi emits canvas_size_mm
    let svg_path = tmp.0.join("plate.svg");
    std::fs::write(
        &svg_path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48" viewBox="0 0 96 48"><rect x="4" y="4" width="88" height="40"/></svg>"#,
    )
    .unwrap();
    let svg_res = call_tool_ok(
        &mut srv,
        "cad_import_2d",
        json!({ "path": svg_path.display().to_string(), "svg_dpi": 96.0, "new_project": true }),
    );
    assert!((svg_res["canvas_size_mm"][0].as_f64().unwrap() - 25.4).abs() < 0.2);

    // 2. simulate with smooth_preview, probe_rays, tolerance_mm, and build_gcode metadata
    call_tool_ok(
        &mut srv,
        "samples_manage",
        json!({ "action": "load", "slug": "machined-plate" }),
    );
    let sim = call_tool_ok(
        &mut srv,
        "simulate",
        json!({
            "engine": "heightmap",
            "tolerance_mm": 0.1,
            "smooth_preview": true,
            "probe_rays": [{ "origin": [0.0, 0.0, 50.0], "dir": [0.0, 0.0, -1.0] }]
        }),
    );
    let s0 = &sim["setups"][0];
    assert_eq!(s0["stock_kind"], "heightfield");
    assert!(s0["error_report"].is_object());
    assert!(
        s0["smooth_preview"]["metrology_invariant"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(s0["ray_probes"].as_array().unwrap().len(), 1);
    assert!(s0["starting_stock_volume_mm3"].as_f64().unwrap() > 0.0);

    let out_dir = tmp.0.join("gcode_out");
    let built = call_tool_ok(
        &mut srv,
        "build_gcode",
        json!({ "output_dir": out_dir.display().to_string(), "allow_warnings": true }),
    );
    let f0 = &built["files"][0];
    assert!(f0["tool_numbers"].is_array());
    assert!(f0["operation_names"].is_array());
    assert!(f0["est_time_sec"].is_number());
    assert!(f0["max_line_chars"].is_u64());
    assert!(f0["byte_count"].is_u64());
    assert!(
        f0.get("byte_len").is_none(),
        "canonical BuildFileSummaryJson must not emit duplicate byte_len"
    );
    assert!(f0.get("warnings").is_none_or(Value::is_array));
    let summary: chip_project::reports::BuildSummaryJson =
        serde_json::from_value(built).expect("build_gcode must match canonical BuildSummaryJson");
    assert_eq!(summary.file_count, summary.files.len());
    assert!(!summary.simulation.is_empty());
}

#[test]
fn p46_m2_cad_import_2d_and_sketch_manage_transform() {
    let tmp = TempDirGuard::new("p46_m2_sketch_mcp");
    let mut srv = new_rw_server(tmp.0.join("cfg"));

    let svg_path = tmp.0.join("group.svg");
    std::fs::write(
        &svg_path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50"><rect x="10" y="10" width="80" height="30"/><circle cx="50" cy="25" r="5"/></svg>"#,
    )
    .unwrap();

    // 1. cad_import_2d with fit_width_mm + center_origin + rotation_deg
    let imp = call_tool_ok(
        &mut srv,
        "cad_import_2d",
        json!({
            "path": svg_path.display().to_string(),
            "new_project": true,
            "fit_width_mm": 160.0,
            "center_origin": true,
            "rotation_deg": 90.0
        }),
    );
    let sk_id = imp["sketch_id"].as_str().unwrap().to_string();
    assert!((imp["bounding_box_2d"]["width_mm"].as_f64().unwrap() - 60.0).abs() < 0.5);
    assert!((imp["bounding_box_2d"]["height_mm"].as_f64().unwrap() - 160.0).abs() < 0.5);

    // 2. sketch_manage(action: "inspect") includes bounding_box_2d
    let insp = call_tool_ok(
        &mut srv,
        "sketch_manage",
        json!({ "action": "inspect", "sketch": sk_id }),
    );
    assert!(insp["bounding_box_2d"]["width_mm"].as_f64().is_some());

    // 3. sketch_manage(action: "transform") scales, translates, and rebuilds regions
    let xf = call_tool_ok(
        &mut srv,
        "sketch_manage",
        json!({
            "action": "transform",
            "sketch": sk_id,
            "scale": 0.5,
            "dx_mm": 12.0,
            "dy_mm": -4.0,
            "anchor": "group_center",
            "center_origin": true
        }),
    );
    assert!((xf["bounding_box_2d"]["width_mm"].as_f64().unwrap() - 30.0).abs() < 0.5);
    assert!((xf["bounding_box_2d"]["height_mm"].as_f64().unwrap() - 80.0).abs() < 0.5);

    // 4. Invalid scale rejections
    let (err_zero, _) = call_tool(
        &mut srv,
        "sketch_manage",
        json!({ "action": "transform", "sketch": sk_id, "scale": 0.0 }),
    );
    assert!(err_zero, "scale=0.0 must be rejected");

    let (err_neg, _) = call_tool(
        &mut srv,
        "sketch_manage",
        json!({ "action": "transform", "sketch": sk_id, "scale": -2.0 }),
    );
    assert!(err_neg, "scale=-2.0 must be rejected");
}
