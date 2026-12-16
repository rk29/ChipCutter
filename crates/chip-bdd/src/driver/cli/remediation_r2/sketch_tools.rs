//! `p45-r2` CLI driver implementations for `sketch` and `tools` subcommands
//! (`cli_sketch_and_tool_commands.feature`).

use std::collections::{BTreeMap, BTreeSet};

use chip_cad::SurfaceKind;
use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        TempWorkspacePool,
        cli::{
            CliDriver, reload_project,
            remediation_r2::{expect_cli_err, is_human_text},
            run_cli, run_cli_json, run_cli_ok,
        },
        remediation_r2_types::{
            CliR2CalcMatchFusionPart, CliR2PresetsPart, CliR2SketchEditExtractPart,
            CliR2SketchEntitiesPart, CliR2SketchErrorsCapture, CliR2SketchLayersPart,
            CliR2ToolGeometriesCapture,
        },
    },
    registry::StepError,
};

fn find_top_and_side_planar_faces(
    project: &ProjectDocument,
    dir: &std::path::Path,
) -> Result<(u32, u32), StepError> {
    let primary = project
        .primary_part_model()
        .ok_or_else(|| StepError::Execution("project missing primary part model".to_string()))?;
    let cad = chip_project::load_model_entry_cad_doc_from_project(Some(dir), primary)
        .map_err(|e| StepError::Execution(format!("load primary CAD doc: {e}")))?;
    let mut top_face = None;
    let mut side_face = None;
    for f in &cad.faces {
        if let SurfaceKind::Plane { normal, .. } = f.surface {
            if normal.z > 0.9 && top_face.is_none() {
                top_face = Some(f.id.0);
            } else if normal.z.abs() < 0.1 && side_face.is_none() {
                side_face = Some(f.id.0);
            }
        }
    }
    Ok((
        top_face.ok_or_else(|| StepError::Execution("no +Z planar face found".to_string()))?,
        side_face.ok_or_else(|| {
            StepError::Execution("no vertical side planar face found".to_string())
        })?,
    ))
}

impl CliDriver {
    pub(super) fn r2_sketch_create_layers(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchLayersPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_create",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let (top_fid, _) = find_top_and_side_planar_faces(project, &dir)?;
        let top_fid_s = top_fid.to_string();

        // Create setup-xy sketches across all 4 plane-ref modes (mix of human and --json)
        let h1 = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "Primary Setup Sketch",
                "--id",
                "sk_xy_main",
                "--setup",
                "0",
                "--anchor",
                "setup-xy",
                "--plane-ref",
                "stock-top",
                "--z-offset",
                "0.5",
                "--cut-depth",
                "5.0",
            ],
            "sketch create stock-top (human)",
        )?;
        let j2: Value = run_cli_json(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "Model Top Sketch",
                "--setup",
                "0",
                "--anchor",
                "setup-xy",
                "--plane-ref",
                "model-top",
                "--json",
            ],
            "sketch create model-top (json)",
        )?;
        let h3 = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "Stock Bottom Sketch",
                "--setup",
                "0",
                "--anchor",
                "setup-xy",
                "--plane-ref",
                "stock-bottom",
            ],
            "sketch create stock-bottom",
        )?;
        let h4 = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "WCS Origin Sketch",
                "--setup",
                "0",
                "--anchor",
                "setup-xy",
                "--plane-ref",
                "wcs-origin",
            ],
            "sketch create wcs-origin",
        )?;

        // Planar-face sketches with both origin modes
        let jf1: Value = run_cli_json(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "Top Face Centroid",
                "--id",
                "sk_face_top",
                "--setup",
                "0",
                "--anchor",
                "planar-face",
                "--face",
                &top_fid_s,
                "--origin-mode",
                "face-centroid",
                "--clock-deg",
                "15",
                "--json",
            ],
            "sketch create planar-face centroid (json)",
        )?;
        let hf2 = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "Top Face Projected",
                "--setup",
                "0",
                "--anchor",
                "planar-face",
                "--face",
                &top_fid_s,
                "--origin-mode",
                "setup-wcs-projected",
            ],
            "sketch create planar-face wcs-projected",
        )?;

        let after = reload_project(&proj_path, "after r2 sketch create")?;
        *project = after;

        Ok(CliR2SketchLayersPart {
            setup_xy_sketch_id: "sk_xy_main".to_string(),
            planar_face_sketch_id: jf1["id"].as_str().unwrap_or_default().to_string(),
            plane_refs_created: 4,
            human_output_non_empty: is_human_text(&h1.stdout)
                && is_human_text(&h3.stdout)
                && is_human_text(&h4.stdout)
                && is_human_text(&hf2.stdout),
            json_output_valid: j2["id"].is_string()
                && jf1["anchor"].as_str() == Some("planar-face"),
        })
    }

    pub(super) fn r2_sketch_add_entities(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchEntitiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_ents",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let sk = "sk_xy_main";
        let mut kinds = BTreeSet::new();

        // Rectangles (center human + front-left json)
        let hr = run_cli_ok(
            &[
                "sketch",
                "add-rect",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_rect_c",
                "--name",
                "Center Rect",
                "--sub-layer",
                "pockets",
                "--anchor",
                "center",
                "--x",
                "0",
                "--y",
                "0",
                "--width",
                "36",
                "--height",
                "24",
                "--corner-radius",
                "2",
                "--rotation",
                "0",
            ],
            "sketch add-rect center (human)",
        )?;
        let jr: Value = run_cli_json(
            &[
                "sketch",
                "add-rect",
                &p,
                "--sketch",
                sk,
                "--anchor",
                "front-left",
                "--x",
                "-4",
                "--y",
                "-4",
                "--width",
                "8",
                "--height",
                "8",
                "--json",
            ],
            "sketch add-rect front-left (json)",
        )?;
        kinds.insert("rectangle".to_string());

        // Circle (human + json)
        let hc = run_cli_ok(
            &[
                "sketch",
                "add-circle",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_circle_1",
                "--x",
                "12",
                "--y",
                "0",
                "--diameter",
                "6",
                "--sub-layer",
                "holes",
            ],
            "sketch add-circle (human)",
        )?;
        let jc: Value = run_cli_json(
            &[
                "sketch",
                "add-circle",
                &p,
                "--sketch",
                sk,
                "--x",
                "-12",
                "--y",
                "0",
                "--diameter",
                "5",
                "--json",
            ],
            "sketch add-circle (json)",
        )?;
        kinds.insert("circle".to_string());

        // Slot (center-to-center human + overall-length json)
        let hs = run_cli_ok(
            &[
                "sketch",
                "add-slot",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_slot_1",
                "--mode",
                "center-to-center",
                "--x",
                "0",
                "--y",
                "18",
                "--length",
                "14",
                "--width",
                "5",
                "--angle",
                "0",
            ],
            "sketch add-slot c2c (human)",
        )?;
        let js: Value = run_cli_json(
            &[
                "sketch",
                "add-slot",
                &p,
                "--sketch",
                sk,
                "--mode",
                "overall-length",
                "--x",
                "0",
                "--y",
                "-18",
                "--length",
                "18",
                "--width",
                "5",
                "--json",
            ],
            "sketch add-slot overall (json)",
        )?;
        kinds.insert("slot".to_string());

        // Polygon (across-flats, circumscribed, inscribed)
        let hp = run_cli_ok(
            &[
                "sketch",
                "add-polygon",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_poly_1",
                "--x",
                "24",
                "--y",
                "16",
                "--sides",
                "6",
                "--sizing",
                "across-flats",
                "--diameter",
                "10",
                "--corner-radius",
                "0.5",
                "--rotation",
                "15",
            ],
            "sketch add-polygon across-flats (human)",
        )?;
        let jp: Value = run_cli_json(
            &[
                "sketch",
                "add-polygon",
                &p,
                "--sketch",
                sk,
                "--x",
                "-24",
                "--y",
                "16",
                "--sides",
                "5",
                "--sizing",
                "circumscribed",
                "--diameter",
                "10",
                "--json",
            ],
            "sketch add-polygon circumscribed (json)",
        )?;
        let hp2 = run_cli_ok(
            &[
                "sketch",
                "add-polygon",
                &p,
                "--sketch",
                sk,
                "--x",
                "-24",
                "--y",
                "-16",
                "--sides",
                "4",
                "--sizing",
                "inscribed",
                "--diameter",
                "8",
            ],
            "sketch add-polygon inscribed",
        )?;
        kinds.insert("polygon".to_string());

        // Polyline (--points --closed human + --polyline-json json)
        let hpl = run_cli_ok(
            &[
                "sketch",
                "add-polyline",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_poly_pts",
                "--points",
                "20,-10;30,-10;30,-20;20,-20",
                "--closed",
                "--translate-x",
                "1",
                "--translate-y",
                "1",
                "--scale",
                "1.0",
                "--rotation",
                "0",
            ],
            "sketch add-polyline points (human)",
        )?;
        let poly_json = serde_json::json!({
            "segments": [
                {"Line": {"start": [-30.0, -5.0], "end": [-22.0, -5.0]}},
                {"Line": {"start": [-22.0, -5.0], "end": [-22.0, 5.0]}}
            ],
            "closed": false
        })
        .to_string();
        let jpl: Value = run_cli_json(
            &[
                "sketch",
                "add-polyline",
                &p,
                "--sketch",
                sk,
                "--polyline-json",
                &poly_json,
                "--json",
            ],
            "sketch add-polyline json",
        )?;
        kinds.insert("polyline".to_string());

        // Bolt circle (human + json)
        let hbc = run_cli_ok(
            &[
                "sketch",
                "add-bolt-circle",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_bolts_1",
                "--x",
                "0",
                "--y",
                "0",
                "--bcd",
                "28",
                "--hole-diameter",
                "3.2",
                "--count",
                "4",
                "--start-angle",
                "45",
            ],
            "sketch add-bolt-circle (human)",
        )?;
        let jbc: Value = run_cli_json(
            &[
                "sketch",
                "add-bolt-circle",
                &p,
                "--sketch",
                sk,
                "--x",
                "0",
                "--y",
                "0",
                "--bcd",
                "16",
                "--hole-diameter",
                "2.5",
                "--count",
                "3",
                "--json",
            ],
            "sketch add-bolt-circle (json)",
        )?;
        kinds.insert("bolt-circle".to_string());

        // Text (outline + hershey simplex/duplex/mono/script + alignments + mirror-x)
        let ht1 = run_cli_ok(
            &[
                "sketch",
                "add-text",
                &p,
                "--sketch",
                sk,
                "--id",
                "e_text_1",
                "--text",
                "CNC",
                "--font",
                "outline",
                "--height",
                "6",
                "--h-align",
                "left",
                "--v-align",
                "baseline",
                "--spacing",
                "0.2",
                "--mirror-x",
            ],
            "sketch add-text outline (human)",
        )?;
        let jt2: Value = run_cli_json(
            &[
                "sketch",
                "add-text",
                &p,
                "--sketch",
                sk,
                "--text",
                "A1",
                "--font",
                "hershey-simplex",
                "--height",
                "5",
                "--h-align",
                "center",
                "--v-align",
                "middle",
                "--json",
            ],
            "sketch add-text hershey-simplex (json)",
        )?;
        let ht3 = run_cli_ok(
            &[
                "sketch",
                "add-text",
                &p,
                "--sketch",
                sk,
                "--text",
                "B2",
                "--font",
                "hershey-duplex",
                "--height",
                "5",
                "--h-align",
                "right",
                "--v-align",
                "top",
            ],
            "sketch add-text hershey-duplex",
        )?;
        let ht4 = run_cli_ok(
            &[
                "sketch",
                "add-text",
                &p,
                "--sketch",
                sk,
                "--text",
                "C3",
                "--font",
                "hershey-mono",
                "--height",
                "5",
            ],
            "sketch add-text hershey-mono",
        )?;
        let ht5 = run_cli_ok(
            &[
                "sketch",
                "add-text",
                &p,
                "--sketch",
                sk,
                "--text",
                "D4",
                "--font",
                "hershey-script",
                "--height",
                "5",
            ],
            "sketch add-text hershey-script",
        )?;
        kinds.insert("text".to_string());

        let insp: Value = run_cli_json(
            &["sketch", "inspect", &p, "--sketch", sk, "--json"],
            "sketch inspect after adds (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 sketch add entities")?;
        *project = after;

        let human_ok = is_human_text(&hr.stdout)
            && is_human_text(&hc.stdout)
            && is_human_text(&hs.stdout)
            && is_human_text(&hp.stdout)
            && is_human_text(&hp2.stdout)
            && is_human_text(&hpl.stdout)
            && is_human_text(&hbc.stdout)
            && is_human_text(&ht1.stdout)
            && is_human_text(&ht3.stdout)
            && is_human_text(&ht4.stdout)
            && is_human_text(&ht5.stdout);
        let json_ok = jr["entity_id"].is_string()
            && jc["entity_id"].is_string()
            && js["entity_id"].is_string()
            && jp["entity_id"].is_string()
            && jpl["entity_id"].is_string()
            && jbc["entity_id"].is_string()
            && jt2["entity_id"].is_string();

        Ok(CliR2SketchEntitiesPart {
            added_entity_kinds: kinds,
            entity_count: insp["entity_count"].as_u64().unwrap_or(0) as usize,
            region_count: insp["region_count"].as_u64().unwrap_or(0) as usize,
            hole_count: insp["hole_count"].as_u64().unwrap_or(0) as usize,
            human_and_json_ok: human_ok && json_ok,
        })
    }

    pub(super) fn r2_sketch_edit_inspect_extract(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchEditExtractPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_edit",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let sk = "sk_xy_main";

        // Move every entity kind (Rectangle, Circle, Slot, Polygon, Polyline, BoltCircle, Text)
        let hm1 = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_rect_c",
                "--dx",
                "1.5",
                "--dy",
                "-1.0",
            ],
            "sketch move-entity rect (human)",
        )?;
        let jm2: Value = run_cli_json(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_circle_1",
                "--to-x",
                "13",
                "--to-y",
                "1",
                "--json",
            ],
            "sketch move-entity circle (json)",
        )?;
        let hm3 = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_slot_1",
                "--dx",
                "0.5",
            ],
            "sketch move-entity slot",
        )?;
        let hm4 = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_poly_1",
                "--dy",
                "0.5",
            ],
            "sketch move-entity polygon",
        )?;
        let hm5 = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_poly_pts",
                "--dx",
                "0.5",
            ],
            "sketch move-entity polyline",
        )?;
        let hm6 = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_bolts_1",
                "--dx",
                "0.2",
            ],
            "sketch move-entity bolt-circle",
        )?;
        let hm7 = run_cli_ok(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_text_1",
                "--dx",
                "1.0",
                "--to-slot",
                "0",
            ],
            "sketch move-entity text + reorder",
        )?;

        // Set construction true (json) then false (human)
        let jc_on: Value = run_cli_json(
            &[
                "sketch",
                "set-construction",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_poly_1",
                "--value",
                "true",
                "--json",
            ],
            "sketch set-construction true (json)",
        )?;
        let hc_off = run_cli_ok(
            &[
                "sketch",
                "set-construction",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_poly_1",
                "--value",
                "false",
            ],
            "sketch set-construction false (human)",
        )?;

        // Remove entities (human + json)
        let h_rm = run_cli_ok(
            &[
                "sketch",
                "remove-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_poly_pts",
            ],
            "sketch remove-entity (human)",
        )?;
        let j_rm: Value = run_cli_json(
            &[
                "sketch",
                "remove-entity",
                &p,
                "--sketch",
                sk,
                "--entity",
                "e_slot_1",
                "--json",
            ],
            "sketch remove-entity (json)",
        )?;

        // Rebuild single (json) and all (human)
        let j_reb: Value = run_cli_json(
            &["sketch", "rebuild", &p, "--sketch", sk, "--json"],
            "sketch rebuild single (json)",
        )?;
        let h_reb = run_cli_ok(&["sketch", "rebuild", &p], "sketch rebuild all (human)")?;

        // List & inspect (both human and json)
        let h_list = run_cli_ok(&["sketch", "list", &p], "sketch list (human)")?;
        let j_list: Value = run_cli_json(&["sketch", "list", &p, "--json"], "sketch list (json)")?;
        let h_insp = run_cli_ok(
            &["sketch", "inspect", &p, "--sketch", sk],
            "sketch inspect (human)",
        )?;
        let j_insp: Value = run_cli_json(
            &["sketch", "inspect", &p, "--sketch", sk, "--json"],
            "sketch inspect (json)",
        )?;

        // Extract features (human + json)
        let h_ext = run_cli_ok(
            &[
                "sketch",
                "extract-features",
                &p,
                "--sketch",
                sk,
                "--setup",
                "0",
            ],
            "sketch extract-features (human)",
        )?;
        let j_ext: Value = run_cli_json(
            &[
                "sketch",
                "extract-features",
                &p,
                "--sketch",
                sk,
                "--setup",
                "0",
                "--json",
            ],
            "sketch extract-features (json)",
        )?;

        let after = reload_project(&proj_path, "after r2 sketch edit/extract")?;
        *project = after;

        Ok(CliR2SketchEditExtractPart {
            moved_entity_kinds: 7,
            reordered_entity_ok: is_human_text(&hm1.stdout)
                && jm2["entity_id"].as_str() == Some("e_circle_1")
                && is_human_text(&hm3.stdout)
                && is_human_text(&hm4.stdout)
                && is_human_text(&hm5.stdout)
                && is_human_text(&hm6.stdout)
                && is_human_text(&hm7.stdout)
                && hm7.stdout.contains("#0"),
            construction_toggled_ok: jc_on["is_construction"].as_bool() == Some(true)
                && is_human_text(&hc_off.stdout),
            removed_entity_ok: is_human_text(&h_rm.stdout)
                && j_rm["removed_entity_id"].as_str() == Some("e_slot_1"),
            rebuilt_single_and_all_ok: j_reb["sketches"].as_array().is_some_and(|a| a.len() == 1)
                && is_human_text(&h_reb.stdout),
            list_human_and_json_ok: is_human_text(&h_list.stdout)
                && j_list.as_array().is_some_and(|a| !a.is_empty()),
            inspect_human_and_json_ok: is_human_text(&h_insp.stdout)
                && j_insp["id"].as_str() == Some(sk),
            extracted_feature_count: j_ext["feature_count"].as_u64().unwrap_or(0) as usize,
            extract_human_and_json_ok: is_human_text(&h_ext.stdout)
                && j_ext["aligned"].as_bool() == Some(true),
        })
    }

    pub(super) fn r2_sketch_invalid_and_misaligned(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchErrorsCapture, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_err",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let (_, side_fid) = find_top_and_side_planar_faces(project, &dir)?;
        let side_fid_s = side_fid.to_string();

        // Create a valid sketch + a side-face misaligned sketch
        let _ok1 = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "ValidBase",
                "--id",
                "sk_v",
                "--setup",
                "0",
            ],
            "sketch create base",
        )?;
        let _ok2 = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "SideFace",
                "--id",
                "sk_side",
                "--setup",
                "0",
                "--anchor",
                "planar-face",
                "--face",
                &side_fid_s,
            ],
            "sketch create side face",
        )?;
        let _ok3 = run_cli_ok(
            &[
                "sketch", "add-rect", &p, "--sketch", "sk_side", "--width", "10", "--height", "8",
            ],
            "sketch add-rect to side face",
        )?;

        let mut rejected = 0usize;
        let mut all_msgs = true;
        let cases: &[(&str, &[&str])] = &[
            (
                "empty id",
                &[
                    "sketch", "create", &p, "--name", "E", "--id", " ", "--setup", "0",
                ],
            ),
            (
                "dup id",
                &[
                    "sketch", "create", &p, "--name", "D", "--id", "sk_v", "--setup", "0",
                ],
            ),
            (
                "bad anchor",
                &[
                    "sketch", "create", &p, "--name", "B", "--setup", "0", "--anchor", "bogus",
                ],
            ),
            (
                "bad plane-ref",
                &[
                    "sketch",
                    "create",
                    &p,
                    "--name",
                    "P",
                    "--setup",
                    "0",
                    "--plane-ref",
                    "bogus",
                ],
            ),
            (
                "missing face",
                &[
                    "sketch",
                    "create",
                    &p,
                    "--name",
                    "F",
                    "--setup",
                    "0",
                    "--anchor",
                    "planar-face",
                ],
            ),
            (
                "bad origin-mode",
                &[
                    "sketch",
                    "create",
                    &p,
                    "--name",
                    "O",
                    "--setup",
                    "0",
                    "--anchor",
                    "planar-face",
                    "--face",
                    &side_fid_s,
                    "--origin-mode",
                    "bogus",
                ],
            ),
            (
                "bad rect anchor",
                &[
                    "sketch", "add-rect", &p, "--sketch", "sk_v", "--anchor", "bogus", "--width",
                    "5", "--height", "5",
                ],
            ),
            (
                "bad slot mode",
                &[
                    "sketch", "add-slot", &p, "--sketch", "sk_v", "--mode", "bogus", "--length",
                    "10", "--width", "4",
                ],
            ),
            (
                "sides < 3",
                &[
                    "sketch",
                    "add-polygon",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--sides",
                    "2",
                    "--diameter",
                    "10",
                ],
            ),
            (
                "bad polygon sizing",
                &[
                    "sketch",
                    "add-polygon",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--sizing",
                    "bogus",
                    "--diameter",
                    "10",
                ],
            ),
            (
                "polyline missing pts",
                &["sketch", "add-polyline", &p, "--sketch", "sk_v"],
            ),
            (
                "polyline bad pt",
                &[
                    "sketch",
                    "add-polyline",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--points",
                    "bad_point",
                ],
            ),
            (
                "bolt count 0",
                &[
                    "sketch",
                    "add-bolt-circle",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--bcd",
                    "20",
                    "--hole-diameter",
                    "3",
                    "--count",
                    "0",
                ],
            ),
            (
                "bad font",
                &[
                    "sketch", "add-text", &p, "--sketch", "sk_v", "--text", "X", "--font", "bogus",
                ],
            ),
            (
                "bad h-align",
                &[
                    "sketch",
                    "add-text",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--text",
                    "X",
                    "--h-align",
                    "bogus",
                ],
            ),
            (
                "bad v-align",
                &[
                    "sketch",
                    "add-text",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--text",
                    "X",
                    "--v-align",
                    "bogus",
                ],
            ),
            (
                "missing entity",
                &[
                    "sketch",
                    "remove-entity",
                    &p,
                    "--sketch",
                    "sk_v",
                    "--entity",
                    "no_such_ent",
                ],
            ),
            (
                "missing sketch",
                &["sketch", "inspect", &p, "--sketch", "no_such_sk"],
            ),
        ];
        for (lbl, argv) in cases {
            let has_msg = expect_cli_err(argv, lbl)?;
            rejected += 1;
            all_msgs &= has_msg;
        }

        // Misaligned extract-features in JSON and human mode
        let mis_json = run_cli(&[
            "sketch",
            "extract-features",
            &p,
            "--sketch",
            "sk_side",
            "--setup",
            "0",
            "--json",
        ]);
        let mis_json_val: Value = serde_json::from_str(&mis_json.stdout).map_err(|e| {
            StepError::Assertion(format!(
                "misaligned extract-features --json should emit JSON error payload: {e}\nstdout={}",
                mis_json.stdout
            ))
        })?;
        let misaligned_json_flagged = !mis_json.success()
            && mis_json_val["aligned"].as_bool() == Some(false)
            && mis_json_val["error_kind"].as_str() == Some("sketch_not_aligned_with_setup_z");

        let misaligned_human_failed = expect_cli_err(
            &[
                "sketch",
                "extract-features",
                &p,
                "--sketch",
                "sk_side",
                "--setup",
                "0",
            ],
            "sketch extract-features misaligned (human)",
        )?;

        Ok(CliR2SketchErrorsCapture {
            rejected_error_cases: rejected,
            expected_error_cases: cases.len(),
            misaligned_json_flagged,
            misaligned_human_failed,
            all_messages_non_empty: all_msgs,
        })
    }

    pub(super) fn r2_tools_all_geometries(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ToolGeometriesCapture, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_tools_geom",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let p = proj_path.to_string_lossy().into_owned();
        let cfg = cfg_dir.to_string_lossy().into_owned();

        let mut added = BTreeSet::new();
        let mut human_ok = true;
        let mut json_ok = true;

        // Add ALL 10 cutter geometry types with distinct optional flags
        let specs: &[(&str, &str, &[&str], bool)] = &[
            (
                "flat",
                "t_flat_r2",
                &[
                    "--diameter",
                    "6",
                    "--flutes",
                    "3",
                    "--spindle",
                    "cw",
                    "--coolant",
                    "flood",
                ],
                false,
            ),
            (
                "bull-nose",
                "t_bull_r2",
                &[
                    "--diameter",
                    "8",
                    "--corner-radius",
                    "1.0",
                    "--flutes",
                    "4",
                    "--coolant",
                    "mist",
                ],
                true,
            ),
            (
                "ball",
                "t_ball_r2",
                &["--diameter", "6", "--flutes", "2", "--coolant", "air-blast"],
                false,
            ),
            (
                "chamfer",
                "t_cham_r2",
                &[
                    "--diameter",
                    "10",
                    "--tip-diameter",
                    "0.4",
                    "--included-angle",
                    "90",
                    "--flutes",
                    "2",
                ],
                true,
            ),
            (
                "drill",
                "t_drill_r2",
                &["--diameter", "5", "--point-angle", "135", "--flutes", "2"],
                false,
            ),
            (
                "face-mill",
                "t_face_r2",
                &[
                    "--diameter",
                    "32",
                    "--outside-diameter",
                    "36",
                    "--corner-radius",
                    "0.8",
                    "--flutes",
                    "4",
                ],
                true,
            ),
            (
                "thread-mill",
                "t_thr_r2",
                &[
                    "--diameter",
                    "6",
                    "--pitch",
                    "1.0",
                    "--teeth-count",
                    "3",
                    "--thread-angle",
                    "60",
                    "--neck-diameter",
                    "3.2",
                    "--neck-length",
                    "18",
                ],
                false,
            ),
            (
                "lollipop",
                "t_lolli_r2",
                &[
                    "--diameter",
                    "8",
                    "--neck-diameter",
                    "4.0",
                    "--neck-length",
                    "20",
                    "--flutes",
                    "4",
                ],
                true,
            ),
            (
                "slot-mill",
                "t_slot_r2",
                &[
                    "--diameter",
                    "12",
                    "--cutting-thickness",
                    "3.0",
                    "--corner-radius",
                    "0.2",
                    "--neck-diameter",
                    "5.5",
                ],
                false,
            ),
            (
                "dovetail",
                "t_dove_r2",
                &[
                    "--diameter",
                    "12",
                    "--side-angle",
                    "60",
                    "--cutting-height",
                    "5.0",
                    "--corner-radius",
                    "0.2",
                ],
                true,
            ),
        ];

        for (kind, id, extra, use_json) in specs {
            let mut argv = vec!["tools", "add", "--project", &p, "--type", kind, "--id", id];
            argv.extend_from_slice(extra);
            if *use_json {
                argv.push("--json");
                let v: Value = run_cli_json(&argv, kind)?;
                json_ok &= v["tool"]["id"].as_str() == Some(*id);
            } else {
                let out = run_cli_ok(&argv, kind)?;
                human_ok &= is_human_text(&out.stdout);
            }
            added.insert((*kind).to_string());
        }

        // Edit across all 6 match arms of apply_geometry_edits
        let edit_targets: &[(&str, &str, &str, bool, bool)] = &[
            ("t_flat_r2", "7.5", "10", false, false),
            ("t_bull_r2", "7.5", "10", true, true),
            ("t_cham_r2", "10.0", "8", false, false),
            ("t_face_r2", "30.0", "8", true, true),
            ("t_slot_r2", "12.0", "3.5", true, false),
            ("t_dove_r2", "14.0", "4.0", true, true),
        ];
        let mut edited_groups = 0usize;
        for (id, dia, fl, has_cr, use_json) in edit_targets {
            let mut argv = vec![
                "tools",
                "edit",
                id,
                "--project",
                &p,
                "--name",
                "Edited Cutter",
                "--diameter",
                dia,
                "--flute-length",
                fl,
                "--overall-length",
                "58",
                "--shank-diameter",
                "6.0",
                "--flutes",
                "4",
                "--stickout",
                "24",
                "--vendor",
                "ShopCarbide",
                "--product-id",
                "SC-100",
                "--spindle",
                "ccw",
                "--coolant",
                "disabled",
            ];
            if *has_cr {
                argv.extend_from_slice(&["--corner-radius", "0.3"]);
            }
            if *use_json {
                argv.push("--json");
                let v: Value = run_cli_json(&argv, id)?;
                json_ok &= v["tool"]["id"].as_str() == Some(*id);
            } else {
                let out = run_cli_ok(&argv, id)?;
                human_ok &= is_human_text(&out.stdout);
            }
            edited_groups += 1;
        }

        // Clear vendor/product-id & exercise --tool-json patch + inspect human
        let h_ed_clear = run_cli_ok(
            &[
                "tools",
                "edit",
                "t_flat_r2",
                "--project",
                &p,
                "--vendor",
                "",
                "--product-id",
                "",
                "--tool-json",
                r#"{"stickout_length_mm":26.0}"#,
            ],
            "tools edit clear vendor + tool-json",
        )?;
        human_ok &= is_human_text(&h_ed_clear.stdout);

        let h_insp = run_cli_ok(
            &["tools", "inspect", "t_flat_r2", "--project", &p],
            "tools inspect project (human)",
        )?;
        human_ok &= is_human_text(&h_insp.stdout);

        // Global tool library CRUD via --config-dir + --machine + --preferred-only + duplicate/remove/prune/sync human
        let g_add = run_cli_ok(
            &[
                "tools",
                "add",
                "--config-dir",
                &cfg,
                "--type",
                "flat",
                "--id",
                "g_flat_1",
                "--diameter",
                "4",
                "--units",
                "in",
            ],
            "tools add global (human)",
        )?;
        let g_list_pref: Value = run_cli_json(
            &[
                "tools",
                "list",
                "--config-dir",
                &cfg,
                "--machine",
                "carvera-air",
                "--preferred-only",
                "--json",
            ],
            "tools list global preferred-only (json)",
        )?;
        let g_insp = run_cli_ok(
            &["tools", "inspect", "g_flat_1", "--config-dir", &cfg],
            "tools inspect global (human)",
        )?;
        let g_dup = run_cli_ok(
            &["tools", "duplicate", "g_flat_1", "--config-dir", &cfg],
            "tools duplicate global (human)",
        )?;
        let g_rm = run_cli_ok(
            &["tools", "remove", "g_flat_1", "--config-dir", &cfg],
            "tools remove global (human)",
        )?;
        let p_sync = run_cli_ok(
            &[
                "tools",
                "sync-from-machine",
                "--project",
                &p,
                "--machine",
                "generic",
                "--prune-unused",
            ],
            "tools sync-from-machine --prune-unused (human)",
        )?;
        let p_prune = run_cli_ok(
            &["tools", "prune-unused", "--project", &p],
            "tools prune-unused (human)",
        )?;
        human_ok &= is_human_text(&g_add.stdout)
            && is_human_text(&g_insp.stdout)
            && is_human_text(&g_dup.stdout)
            && is_human_text(&g_rm.stdout)
            && is_human_text(&p_sync.stdout)
            && is_human_text(&p_prune.stdout);

        let invalid_type_rejected = expect_cli_err(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "laser-beam",
                "--diameter",
                "6",
            ],
            "tools add invalid type",
        )?;
        let _dup_setup = run_cli_ok(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "flat",
                "--id",
                "dup_guard_t",
                "--diameter",
                "6",
            ],
            "tools add dup_guard_t",
        )?;
        let duplicate_id_rejected = expect_cli_err(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "flat",
                "--id",
                "dup_guard_t",
                "--diameter",
                "6",
            ],
            "tools add duplicate id",
        )?;
        let _bad_spindle = expect_cli_err(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "flat",
                "--diameter",
                "6",
                "--spindle",
                "sideways",
            ],
            "tools add bad spindle",
        )?;
        let _bad_coolant = expect_cli_err(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "flat",
                "--diameter",
                "6",
                "--coolant",
                "lava",
            ],
            "tools add bad coolant",
        )?;

        let after = reload_project(&proj_path, "after r2 tools geometries")?;
        *project = after;

        Ok(CliR2ToolGeometriesCapture {
            added_geometry_types: added,
            edited_geometry_groups: edited_groups,
            global_library_crud_ok: g_add.success() && g_dup.success() && g_rm.success(),
            preferred_filter_ok: g_list_pref["preferred_count"]
                .as_u64()
                .is_some_and(|n| n > 0),
            human_and_json_outputs_ok: human_ok && json_ok,
            invalid_type_rejected,
            duplicate_id_rejected,
        })
    }

    pub(super) fn r2_tools_presets(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PresetsPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_presets",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let p = proj_path.to_string_lossy().into_owned();
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| {
                StepError::Execution("project has no tool for preset test".to_string())
            })?;

        // Manual preset with --rpm + --feed + --coolant + --optimal-load (human)
        let hm1 = run_cli_ok(
            &[
                "tools",
                "preset",
                "add",
                "--tool",
                &tid,
                "--project",
                &p,
                "--material",
                "Shop Aluminum",
                "--name",
                "Roughing Shop Al",
                "--rpm",
                "12000",
                "--feed",
                "1400",
                "--stepdown",
                "1.5",
                "--stepover",
                "2.0",
                "--optimal-load",
                "0.9",
                "--coolant",
                "mist",
            ],
            "preset add manual rpm+feed (human)",
        )?;
        // Manual preset with --sfm + --chipload + --material-id (json)
        let jm2: Value = run_cli_json(
            &[
                "tools",
                "preset",
                "add",
                "--tool",
                &tid,
                "--project",
                &p,
                "--material-id",
                "aluminum-6061-t6",
                "--id",
                "al_manual_sfm",
                "--sfm",
                "200",
                "--chipload",
                "0.035",
                "--json",
            ],
            "preset add manual sfm+chipload (json)",
        )?;
        // Derived preset with --derive + --material-id + --machine (human)
        let hd1 = run_cli_ok(
            &[
                "tools",
                "preset",
                "add",
                "--tool",
                &tid,
                "--project",
                &p,
                "--derive",
                "--material-id",
                "brass-c360",
                "--machine",
                "carvera-air",
                "--config-dir",
                &cfg,
            ],
            "preset add derive machine (human)",
        )?;
        // Derived preset with --derive + --material name + speed/feed overrides (json)
        let jd2: Value = run_cli_json(
            &[
                "tools",
                "preset",
                "add",
                "--tool",
                &tid,
                "--project",
                &p,
                "--derive",
                "--material",
                "aluminum-6061-t6",
                "--id",
                "al_derived_ovr",
                "--name",
                "Derived Override",
                "--rpm",
                "11000",
                "--feed",
                "1200",
                "--stepdown",
                "1.2",
                "--stepover",
                "1.8",
                "--optimal-load",
                "0.8",
                "--coolant",
                "flood",
                "--json",
            ],
            "preset add derive override (json)",
        )?;
        // Overwrite existing preset id
        let h_ovr = run_cli_ok(
            &[
                "tools",
                "preset",
                "add",
                "--tool",
                &tid,
                "--project",
                &p,
                "--material-id",
                "aluminum-6061-t6",
                "--id",
                "al_manual_sfm",
                "--rpm",
                "10500",
                "--chipload",
                "0.03",
            ],
            "preset add overwrite existing",
        )?;
        // Delete preset (human + json)
        let h_del = run_cli_ok(
            &[
                "tools",
                "preset",
                "delete",
                "--tool",
                &tid,
                "--preset",
                "al_manual_sfm",
                "--project",
                &p,
            ],
            "preset delete (human)",
        )?;
        let j_del: Value = run_cli_json(
            &[
                "tools",
                "preset",
                "delete",
                "--tool",
                &tid,
                "--preset",
                "al_derived_ovr",
                "--project",
                &p,
                "--json",
            ],
            "preset delete (json)",
        )?;

        // Validation error paths
        let err_cases: &[(&str, &[&str])] = &[
            (
                "unknown material-id",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--material-id",
                    "unobtainium-99",
                ],
            ),
            (
                "empty material",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--material",
                    "  ",
                ],
            ),
            (
                "derive unknown mat",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--derive",
                    "--material",
                    "unobtainium",
                ],
            ),
            (
                "derive missing mat",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--derive",
                ],
            ),
            (
                "no material",
                &["tools", "preset", "add", "--tool", &tid, "--project", &p],
            ),
            (
                "bad stepdown",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--material",
                    "Al",
                    "--name",
                    "X",
                    "--stepdown",
                    "0",
                ],
            ),
            (
                "both sfm and rpm",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--material",
                    "Al",
                    "--name",
                    "X",
                    "--sfm",
                    "150",
                    "--rpm",
                    "10000",
                ],
            ),
            (
                "both chipload and feed",
                &[
                    "tools",
                    "preset",
                    "add",
                    "--tool",
                    &tid,
                    "--project",
                    &p,
                    "--material",
                    "Al",
                    "--name",
                    "X",
                    "--chipload",
                    "0.03",
                    "--feed",
                    "900",
                ],
            ),
            (
                "delete missing preset",
                &[
                    "tools",
                    "preset",
                    "delete",
                    "--tool",
                    &tid,
                    "--preset",
                    "no_such_preset",
                    "--project",
                    &p,
                ],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in err_cases {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 tools presets")?;
        *project = after;

        Ok(CliR2PresetsPart {
            manual_presets_saved: 2,
            derived_presets_saved: 2,
            preset_overwritten_ok: is_human_text(&h_ovr.stdout),
            preset_deleted_ok: is_human_text(&h_del.stdout)
                && j_del["deleted_preset_id"].as_str() == Some("al_derived_ovr"),
            human_and_json_ok: is_human_text(&hm1.stdout)
                && is_human_text(&hd1.stdout)
                && jm2["preset"]["id"].as_str() == Some("al_manual_sfm")
                && jd2["preset"]["id"].as_str() == Some("al_derived_ovr"),
            rejected_invalid_cases: rejected,
        })
    }

    pub(super) fn r2_tools_calc_match_fusion(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2CalcMatchFusionPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_calc_fusion",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let p = proj_path.to_string_lossy().into_owned();
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::Execution("project has no tool".to_string()))?;

        // tools calc: sfm+chipload+ae active (json), rpm+feed+ae inactive (human), default chipload
        let jc_thin: Value = run_cli_json(
            &[
                "tools",
                "calc",
                "--diameter",
                "6",
                "--flutes",
                "3",
                "--sfm",
                "180",
                "--chipload",
                "0.03",
                "--ae",
                "0.6",
                "--max-thinning-mult",
                "2.0",
                "--json",
            ],
            "tools calc sfm+chipload thinning active (json)",
        )?;
        let hc_thick = run_cli_ok(
            &[
                "tools",
                "calc",
                "--diameter",
                "6",
                "--flutes",
                "3",
                "--rpm",
                "10000",
                "--feed",
                "900",
                "--ae",
                "4.0",
            ],
            "tools calc rpm+feed thinning inactive (human)",
        )?;
        let jc_thick: Value = run_cli_json(
            &[
                "tools",
                "calc",
                "--diameter",
                "6",
                "--flutes",
                "3",
                "--rpm",
                "10000",
                "--feed",
                "900",
                "--ae",
                "4.0",
                "--json",
            ],
            "tools calc rpm+feed thinning inactive (json)",
        )?;
        let hc_def = run_cli_ok(
            &[
                "tools",
                "calc",
                "--diameter",
                "6",
                "--flutes",
                "2",
                "--sfm",
                "150",
            ],
            "tools calc default chipload (human)",
        )?;

        let calc_errs: &[(&str, &[&str])] = &[
            (
                "dia <= 0",
                &["tools", "calc", "--diameter", "0", "--rpm", "10000"],
            ),
            (
                "flutes 0",
                &[
                    "tools",
                    "calc",
                    "--diameter",
                    "6",
                    "--flutes",
                    "0",
                    "--rpm",
                    "10000",
                ],
            ),
            ("no speed", &["tools", "calc", "--diameter", "6"]),
            (
                "both speed",
                &[
                    "tools",
                    "calc",
                    "--diameter",
                    "6",
                    "--sfm",
                    "150",
                    "--rpm",
                    "10000",
                ],
            ),
            (
                "both feed",
                &[
                    "tools",
                    "calc",
                    "--diameter",
                    "6",
                    "--rpm",
                    "10000",
                    "--chipload",
                    "0.02",
                    "--feed",
                    "600",
                ],
            ),
            (
                "bad ae",
                &[
                    "tools",
                    "calc",
                    "--diameter",
                    "6",
                    "--rpm",
                    "10000",
                    "--ae",
                    "0",
                ],
            ),
            (
                "bad max mult",
                &[
                    "tools",
                    "calc",
                    "--diameter",
                    "6",
                    "--rpm",
                    "10000",
                    "--ae",
                    "1",
                    "--max-thinning-mult",
                    "0.5",
                ],
            ),
        ];
        let mut calc_err_count = 0usize;
        for (lbl, argv) in calc_errs {
            if expect_cli_err(argv, lbl)? {
                calc_err_count += 1;
            }
        }

        // tools match-preset: project (human + json), global --machine, custom material + --derive-if-mismatch
        let hm_proj = run_cli_ok(
            &[
                "tools",
                "match-preset",
                "--tool",
                &tid,
                "--project",
                &p,
                "--material",
                "aluminum-6061-t6",
                "--derive-if-mismatch",
            ],
            "tools match-preset project (human)",
        )?;
        let jm_custom: Value = run_cli_json(
            &[
                "tools",
                "match-preset",
                "--tool",
                &tid,
                "--project",
                &p,
                "--material",
                "Shop Exotic Alloy",
                "--derive-if-mismatch",
                "--json",
            ],
            "tools match-preset custom derive-if-mismatch (json)",
        )?;
        let hm_glob = run_cli_ok(
            &[
                "tools",
                "match-preset",
                "--tool",
                "1",
                "--machine",
                "carvera-air",
                "--config-dir",
                &cfg,
                "--material",
                "mild-steel-1018",
                "--derive-if-mismatch",
            ],
            "tools match-preset global machine (human)",
        )?;

        // tools import-fusion: write valid Fusion 360 JSON library and import via CLI
        let fusion_json = serde_json::json!({
            "data": [
                {
                    "guid": "r2-tool-1",
                    "type": "flat end mill",
                    "unit": "millimeters",
                    "description": "6mm 3F Carbide Flat",
                    "geometry": { "DC": 6.0, "LCF": 18.0, "OAL": 57.0, "SFDM": 6.0, "NOF": 3 },
                    "post-process": { "number": 11 },
                    "start-values": {
                        "presets": [{
                            "name": "Aluminum Roughing",
                            "n": 14000.0,
                            "v_f": 1200.0,
                            "v_f_plunge": 350.0,
                            "stepdown": 2.0,
                            "stepover": 2.4
                        }]
                    }
                },
                {
                    "guid": "r2-tool-2",
                    "type": "ball end mill",
                    "unit": "millimeters",
                    "description": "4mm 2F Ball",
                    "geometry": { "DC": 4.0, "LCF": 12.0, "OAL": 50.0, "SFDM": 4.0, "NOF": 2 },
                    "post-process": { "number": 12 },
                    "start-values": {
                        "presets": [{
                            "name": "Aluminum Finishing",
                            "n": 16000.0,
                            "v_f": 960.0,
                            "v_f_plunge": 250.0,
                            "stepdown": 0.5,
                            "stepover": 0.4
                        }]
                    }
                }
            ]
        });
        let fusion_in = TempWorkspacePool::write_file(
            &dir,
            "shop_fusion.json",
            fusion_json.to_string().as_bytes(),
        )?;
        let fusion_out = dir.join("imported_shop.tools.toml");
        let fi_in_s = fusion_in.to_string_lossy().into_owned();
        let fi_out_s = fusion_out.to_string_lossy().into_owned();
        let h_fusion = run_cli_ok(
            &[
                "tools",
                "import-fusion",
                &fi_in_s,
                "-o",
                &fi_out_s,
                "--name",
                "Imported Shop",
            ],
            "tools import-fusion",
        )?;
        let imported_lib = chip_tools::ToolLibrary::load_from_path(&fusion_out)
            .map_err(|e| StepError::Assertion(format!("load imported fusion lib: {e}")))?;
        let preset_sum: usize = imported_lib.tools.iter().map(|t| t.presets.len()).sum();

        Ok(CliR2CalcMatchFusionPart {
            calc_sfm_chipload_ok: jc_thin["spindle_rpm"].as_f64().is_some_and(|r| r > 9000.0)
                && jc_thin["cutting_feed_mm_min"]
                    .as_f64()
                    .is_some_and(|f| f > 800.0),
            calc_rpm_feed_ok: jc_thick["spindle_rpm"]
                .as_f64()
                .is_some_and(|r| (r - 10000.0).abs() < 1.0)
                && jc_thick["chipload_mm_tooth"]
                    .as_f64()
                    .is_some_and(|fz| (fz - 0.03).abs() < 1e-4),
            calc_thinning_active_boosted: jc_thin["radial_thinning"]["thinning_active"].as_bool()
                == Some(true)
                && jc_thin["radial_thinning"]["applied_multiplier"]
                    .as_f64()
                    .is_some_and(|m| m > 1.05),
            calc_thinning_inactive_unity: jc_thick["radial_thinning"]["thinning_active"].as_bool()
                == Some(false)
                && jc_thick["radial_thinning"]["applied_multiplier"]
                    .as_f64()
                    .is_some_and(|m| (m - 1.0).abs() < 1e-6),
            calc_human_and_json_ok: is_human_text(&hc_thick.stdout)
                && is_human_text(&hc_def.stdout)
                && is_human_text(&h_fusion.stdout),
            calc_errors_rejected: calc_err_count,
            match_preset_project_and_global_ok: is_human_text(&hm_proj.stdout)
                && is_human_text(&hm_glob.stdout),
            match_preset_derived_fallback_ok: jm_custom["derived_preset"].is_object()
                || jm_custom["matched_preset"].is_object(),
            fusion_imported_tool_count: imported_lib.tools.len(),
            fusion_imported_preset_count: preset_sum,
        })
    }
}
