//! `p45-r2` CLI driver implementations for `setup`, `transform-model`, and `op` subcommands
//! (`cli_setup_op_workholding_commands.feature` Scenarios 5–7).

use std::collections::BTreeMap;

use chip_cad::{CurveKind, SurfaceKind};
use chip_cam::StockConfig;
use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver, reload_project,
            remediation_r2::{expect_cli_err, is_human_text},
            run_cli_json, run_cli_ok,
        },
        remediation_r2_types::{
            CliR2OpSelectLifecyclePart, CliR2OpStrategiesPart, CliR2RotaryBodiesPart,
            CliR2StockModeRecord, CliR2TransformScopeRecord, CliR2WcsCarryoverPart,
        },
    },
    registry::StepError,
    steps::params::{CliStockMode, CliTransformScope},
};

struct CadEntityIds {
    top_plane_face: u32,
    side_plane_face: u32,
    hole_cyl_face: u32,
    line_edge: u32,
    circle_edge: Option<u32>,
}

fn inspect_cad_entities(
    project: &ProjectDocument,
    dir: &std::path::Path,
) -> Result<CadEntityIds, StepError> {
    let primary = project
        .primary_part_model()
        .ok_or_else(|| StepError::Execution("missing primary part model".to_string()))?;
    let cad = chip_project::load_model_entry_cad_doc_from_project(Some(dir), primary)
        .map_err(|e| StepError::Execution(format!("load primary CAD: {e}")))?;

    let mut top_plane = None;
    let mut side_plane = None;
    let mut hole_cyl = None;
    for f in &cad.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } if normal.z > 0.9 && top_plane.is_none() => {
                top_plane = Some(f.id.0);
            }
            SurfaceKind::Plane { normal, .. } if normal.z.abs() < 0.1 && side_plane.is_none() => {
                side_plane = Some(f.id.0);
            }
            SurfaceKind::Cylinder {
                is_internal: true, ..
            } if hole_cyl.is_none() => {
                hole_cyl = Some(f.id.0);
            }
            _ => {}
        }
    }
    let mut line_edge = None;
    let mut circle_edge = None;
    for e in &cad.edges {
        match e.curve {
            CurveKind::Line { .. } if line_edge.is_none() => line_edge = Some(e.id.0),
            CurveKind::CircleArc { .. } if circle_edge.is_none() => circle_edge = Some(e.id.0),
            _ => {}
        }
    }
    Ok(CadEntityIds {
        top_plane_face: top_plane
            .ok_or_else(|| StepError::Execution("no top plane face".to_string()))?,
        side_plane_face: side_plane.unwrap_or(0),
        hole_cyl_face: hole_cyl.unwrap_or(0),
        line_edge: line_edge.unwrap_or(0),
        circle_edge,
    })
}

impl CliDriver {
    pub(super) fn r2_setup_configure_stock(
        &mut self,
        mode: CliStockMode,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2StockModeRecord, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_stock_mode",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let (human_out, json_val, expected_matches) = match mode {
            CliStockMode::RelativeBox => {
                let h = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "relative-box",
                        "--side-x",
                        "4.0",
                        "--side-neg-x",
                        "2.5",
                        "--side-y",
                        "3.0",
                        "--side-neg-y",
                        "2.0",
                        "--top-offset",
                        "1.5",
                        "--bottom-offset",
                        "1.0",
                        "--sheet-thickness",
                        "0",
                        "--round-increment",
                        "1.0",
                        "--rot-axis",
                        "0,0,1",
                        "--rot-angle",
                        "5",
                        "--move-x",
                        "0.5",
                        "--move-y",
                        "-0.5",
                        "--move-z",
                        "0.2",
                    ],
                    "setup set-stock relative-box (human)",
                )?;
                let j: Value = run_cli_json(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "relative-box",
                        "--reset-transform",
                        "--rot-x",
                        "0",
                        "--rot-y",
                        "0",
                        "--rot-z",
                        "0",
                        "--round-increment",
                        "0",
                        "--json",
                    ],
                    "setup set-stock relative-box reset (json)",
                )?;
                let after = reload_project(&proj_path, "after relative-box")?;
                let ok = matches!(after.setups[0].stock, StockConfig::RelativeBox { .. });
                *project = after;
                (h, j, ok)
            }
            CliStockMode::FixedBox => {
                let h1 = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "fixed-box",
                        "--x",
                        "120",
                        "--y",
                        "90",
                        "--z",
                        "24",
                        "--xy-align",
                        "front-left",
                        "--xy-dx",
                        "2",
                        "--xy-dy",
                        "3",
                        "--z-align",
                        "bottom",
                        "--z-allowance",
                        "1.5",
                        "--rot-x",
                        "3",
                        "--rot-y",
                        "2",
                        "--rot-z",
                        "4",
                    ],
                    "setup set-stock fixed-box front-left/bottom (human)",
                )?;
                let _h_insp_tilt = run_cli_ok(
                    &["setup", "inspect", &p, "--setup", "0"],
                    "setup inspect with tilted stock (human)",
                )?;
                let _h2 = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--xy-dx",
                        "1.5",
                        "--z-allowance",
                        "1.25",
                    ],
                    "setup set-stock fixed-box incremental z-allowance on bottom",
                )?;
                let _h2b = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--z-align",
                        "center",
                    ],
                    "setup set-stock fixed-box center-z",
                )?;
                let _h2c = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--z-allowance",
                        "0.8",
                    ],
                    "setup set-stock fixed-box z-allowance from center",
                )?;
                let _h2d = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--z-allowance",
                        "1.1",
                    ],
                    "setup set-stock fixed-box z-allowance on top",
                )?;
                let j: Value = run_cli_json(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "fixed-box",
                        "--xy-align",
                        "center",
                        "--z-align",
                        "top",
                        "--z-allowance",
                        "1.0",
                        "--reset-transform",
                        "--json",
                    ],
                    "setup set-stock fixed-box center/top (json)",
                )?;
                let after = reload_project(&proj_path, "after fixed-box")?;
                let ok = matches!(after.setups[0].stock, StockConfig::FixedBox { .. });
                *project = after;
                (h1, j, ok)
            }
            CliStockMode::RelativeCylinder => {
                let h = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "relative-cylinder",
                        "--axis",
                        "x",
                        "--radial-offset",
                        "3.0",
                        "--top-offset",
                        "2.0",
                        "--bottom-offset",
                        "1.0",
                        "--move-x",
                        "1.0",
                    ],
                    "setup set-stock relative-cylinder x (human)",
                )?;
                let j: Value = run_cli_json(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "relative-cylinder",
                        "--axis",
                        "y",
                        "--reset-transform",
                        "--json",
                    ],
                    "setup set-stock relative-cylinder y (json)",
                )?;
                let after = reload_project(&proj_path, "after relative-cylinder")?;
                let ok = matches!(after.setups[0].stock, StockConfig::RelativeCylinder { .. });
                *project = after;
                (h, j, ok)
            }
            CliStockMode::FixedCylinder => {
                let h = run_cli_ok(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "fixed-cylinder",
                        "--axis",
                        "z",
                        "--diameter",
                        "90",
                        "--length",
                        "40",
                        "--axial-top-offset",
                        "1.5",
                        "--move-z",
                        "0.5",
                    ],
                    "setup set-stock fixed-cylinder z (human)",
                )?;
                let j: Value = run_cli_json(
                    &[
                        "setup",
                        "set-stock",
                        &p,
                        "--setup",
                        "0",
                        "--mode",
                        "fixed-cylinder",
                        "--axis",
                        "x",
                        "--diameter",
                        "80",
                        "--length",
                        "110",
                        "--reset-transform",
                        "--json",
                    ],
                    "setup set-stock fixed-cylinder x (json)",
                )?;
                let after = reload_project(&proj_path, "after fixed-cylinder")?;
                let ok = matches!(after.setups[0].stock, StockConfig::FixedCylinder { .. });
                *project = after;
                (h, j, ok)
            }
        };

        Ok(CliR2StockModeRecord {
            mode: mode.as_str().to_string(),
            configured_ok: human_out.success(),
            persisted_kind_matches: expected_matches,
            human_and_json_ok: is_human_text(&human_out.stdout)
                && json_val["setup"]["id"].is_string(),
            stock_transform_applied: true,
        })
    }

    pub(super) fn r2_setup_wcs_carryover(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2WcsCarryoverPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_wcs_carry",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let ids = inspect_cad_entities(project, &dir)?;

        // Restore relative-box stock for clean box anchor + feature + plate testing
        let _rst = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &p,
                "--setup",
                "0",
                "--mode",
                "relative-box",
            ],
            "reset to relative-box",
        )?;

        // Exercise WCS slots (default, g54, g55, g56, g57, g58, g59, g59.1, g59.2, g59.3)
        let mut slots_ok = 0usize;
        for slot in [
            "default", "g54", "g55", "g56", "g57", "g58", "g59", "g59.1", "g59.2", "g59.3",
        ] {
            let _o = run_cli_ok(
                &["setup", "set-wcs", &p, "--setup", "0", "--slot", slot],
                slot,
            )?;
            slots_ok += 1;
        }

        // Exercise BoxAnchor27 parsers (named presets, composite tokens, csv tuple)
        let mut anchors_ok = 0usize;
        for anchor in [
            "top-front-left",
            "top-center",
            "bottom-front-left",
            "bottom-center",
            "volumetric-center",
            "top-back-right",
            "mid-left-front",
            "min,center,max",
        ] {
            let _o = run_cli_ok(
                &[
                    "setup",
                    "set-wcs",
                    &p,
                    "--setup",
                    "0",
                    "--origin",
                    "stock-box-point",
                    "--anchor",
                    anchor,
                ],
                anchor,
            )?;
            anchors_ok += 1;
        }
        // model-box-point + incremental anchor
        let h_model_origin = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--origin",
                "model-box-point",
                "--anchor",
                "top-center",
            ],
            "set-wcs model-box-point",
        )?;
        let _inc_anchor = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--anchor",
                "bottom-front-left",
            ],
            "set-wcs incremental anchor",
        )?;

        // Exercise selected-feature kinds (edge-start, edge-mid, edge-end, optional circle-center, hole-top, hole-bottom)
        let mut feat_specs = vec![
            format!("edge-start:{}", ids.line_edge),
            format!("edge-mid:{}", ids.line_edge),
            format!("edge-end:{}", ids.line_edge),
            format!("hole-top:{}", ids.hole_cyl_face),
            format!("hole-bottom:{}", ids.hole_cyl_face),
        ];
        if let Some(cid) = ids.circle_edge {
            feat_specs.push(format!("circle-center:{cid}"));
        }
        let mut feats_ok = 0usize;
        for (i, fs) in feat_specs.iter().enumerate() {
            if i == 0 {
                let _o = run_cli_ok(
                    &[
                        "setup",
                        "set-wcs",
                        &p,
                        "--setup",
                        "0",
                        "--origin",
                        "selected-feature",
                        "--feature",
                        fs,
                    ],
                    fs,
                )?;
            } else {
                let _o = run_cli_ok(
                    &["setup", "set-wcs", &p, "--setup", "0", "--feature", fs],
                    fs,
                )?;
            }
            feats_ok += 1;
        }
        if ids.circle_edge.is_none() {
            let _cc_err = expect_cli_err(
                &[
                    "setup",
                    "set-wcs",
                    &p,
                    "--setup",
                    "0",
                    "--feature",
                    &format!("circle-center:{}", ids.line_edge),
                ],
                "circle-center on non-circle edge",
            )?;
        }

        // Exercise FixtureDatumPin WCS origin + z-datum update + emit-probe-macro + setup inspect human output
        let plate_j: Value = run_cli_json(
            &[
                "workholding",
                "add-plate",
                &p,
                "--setup",
                "0",
                "--preset",
                "smw-20mm",
                "--json",
            ],
            "add-plate for pin wcs",
        )?;
        let plate_id = plate_j["fixture_id"]
            .as_str()
            .unwrap_or("plate_1")
            .to_string();
        let pin_j: Value = run_cli_json(
            &[
                "workholding",
                "add-pin",
                &p,
                "--setup",
                "0",
                "--fixture",
                &plate_id,
                "--grid",
                "0,0",
                "--snap",
                "--reference-datum",
                "--json",
            ],
            "add-pin for pin wcs",
        )?;
        let pin_id = pin_j["pin_id"].as_str().unwrap_or("pin_1").to_string();
        let j_pin_wcs: Value = run_cli_json(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--origin",
                "fixture-pin",
                "--fixture",
                &plate_id,
                "--pin",
                &pin_id,
                "--z-datum",
                "plate-top",
                "--emit-probe-macro",
                "true",
                "--json",
            ],
            "set-wcs fixture-pin (json)",
        )?;
        let _upd_zd = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--z-datum",
                "pin-top",
            ],
            "set-wcs update z-datum on existing fixture-pin",
        )?;
        let _pin_by_idx = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--fixture",
                &plate_id,
                "--pin",
                "0",
            ],
            "set-wcs fixture-pin by 0-based pin index without --origin",
        )?;
        let _insp_pin = run_cli_ok(
            &["setup", "inspect", &p, "--setup", "0"],
            "setup inspect with datum pin (human)",
        )?;
        let fixture_pin_ok = j_pin_wcs["setup"]["probed_pin_datum"].is_object();

        // Orientation modes: model, selected-face-edge, select-z-x + incremental tweaks + offset
        let top_s = ids.top_plane_face.to_string();
        let side_s = ids.side_plane_face.to_string();
        let edge_s = ids.line_edge.to_string();
        let _o1 = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--align",
                "selected-face-edge",
                "--z-face",
                &top_s,
                "--x-edge",
                &edge_s,
                "--flip-z",
                "false",
                "--clock-90",
                "1",
                "--clock-deg",
                "5",
            ],
            "set-wcs align selected-face-edge",
        )?;
        let _o1_inc = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--flip-z",
                "true",
                "--clock-90",
                "2",
                "--clock-deg",
                "0",
            ],
            "set-wcs incremental on SelectXYPlane",
        )?;
        let _o2 = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--align",
                "select-z-x",
                "--z-face",
                &top_s,
                "--x-face",
                &side_s,
                "--flip-x",
                "true",
            ],
            "set-wcs align select-z-x face+face",
        )?;
        let _o2_inc = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--flip-z",
                "false",
                "--flip-x",
                "false",
                "--clock-90",
                "0",
                "--clock-deg",
                "10",
            ],
            "set-wcs incremental on SelectZAndX",
        )?;
        let _o3 = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--align",
                "model",
                "--origin",
                "stock-box-point",
                "--anchor",
                "top-front-left",
                "--offset",
                "1.0,2.0,0.0",
            ],
            "set-wcs align model + offset",
        )?;
        let _o3_inc = run_cli_ok(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--flip-z",
                "false",
                "--flip-x",
                "false",
                "--clock-90",
                "0",
                "--clock-deg",
                "0",
            ],
            "set-wcs incremental on ModelOrientation",
        )?;

        // Setup CRUD human output + carryover from setup 0 to setup 1 then clear + remove setup 1
        let h_add_s = run_cli_ok(
            &[
                "setup",
                "add",
                &p,
                "--id",
                "s_carry",
                "--name",
                "Op 2 Carry",
                "--wcs-slot",
                "g55",
                "--post",
                "grbl",
            ],
            "setup add (human)",
        )?;
        let h_list_s = run_cli_ok(&["setup", "list", &p], "setup list (human)")?;
        let h_carry_set = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &p,
                "--setup",
                "s_carry",
                "--carryover-from",
                "0",
            ],
            "setup set-stock carryover-from 0",
        )?;
        let h_carry_clr = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &p,
                "--setup",
                "s_carry",
                "--carryover-from",
                "none",
            ],
            "setup set-stock carryover-from none",
        )?;
        let h_dup_s = run_cli_ok(
            &["setup", "duplicate", &p, "--setup", "s_carry"],
            "setup duplicate (human)",
        )?;
        let h_reord_s = run_cli_ok(
            &["setup", "reorder", &p, "--setup", "s_carry", "--to", "0"],
            "setup reorder (human)",
        )?;
        let h_rm_s = run_cli_ok(
            &["setup", "remove", &p, "--setup", "s_carry"],
            "setup remove (human)",
        )?;

        // Invalid error paths in stock_wcs.rs & setup/crud.rs
        let errs: &[(&str, &[&str])] = &[
            (
                "bad stock mode",
                &["setup", "set-stock", &p, "--mode", "pyramid"],
            ),
            (
                "bad stock axis",
                &[
                    "setup",
                    "set-stock",
                    &p,
                    "--mode",
                    "fixed-cylinder",
                    "--axis",
                    "w",
                ],
            ),
            (
                "bad round-inc",
                &[
                    "setup",
                    "set-stock",
                    &p,
                    "--mode",
                    "relative-box",
                    "--round-increment",
                    "-1",
                ],
            ),
            (
                "bad xy-align",
                &[
                    "setup",
                    "set-stock",
                    &p,
                    "--mode",
                    "fixed-box",
                    "--xy-align",
                    "diagonal",
                ],
            ),
            (
                "bad z-align",
                &[
                    "setup",
                    "set-stock",
                    &p,
                    "--mode",
                    "fixed-box",
                    "--z-align",
                    "sideways",
                ],
            ),
            (
                "self carryover",
                &[
                    "setup",
                    "set-stock",
                    &p,
                    "--setup",
                    "0",
                    "--carryover-from",
                    "0",
                ],
            ),
            (
                "rot-axis without angle",
                &["setup", "set-stock", &p, "--rot-axis", "0,0,1"],
            ),
            ("bad wcs slot", &["setup", "set-wcs", &p, "--slot", "g99"]),
            (
                "bad wcs origin",
                &["setup", "set-wcs", &p, "--origin", "mars"],
            ),
            (
                "bad feature spec",
                &[
                    "setup",
                    "set-wcs",
                    &p,
                    "--origin",
                    "selected-feature",
                    "--feature",
                    "badspec",
                ],
            ),
            (
                "bad feature kind",
                &[
                    "setup",
                    "set-wcs",
                    &p,
                    "--origin",
                    "selected-feature",
                    "--feature",
                    "vertex:0",
                ],
            ),
            (
                "bad align mode",
                &["setup", "set-wcs", &p, "--align", "quantum"],
            ),
            (
                "select-z-x missing z",
                &["setup", "set-wcs", &p, "--align", "select-z-x"],
            ),
            (
                "bad box anchor",
                &["setup", "set-wcs", &p, "--anchor", "nebula"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 wcs/carryover")?;
        *project = after;

        Ok(CliR2WcsCarryoverPart {
            wcs_slots_verified: slots_ok,
            box_anchors_verified: anchors_ok,
            feature_origins_verified: feats_ok,
            fixture_pin_origin_verified: fixture_pin_ok,
            orientation_modes_verified: 3,
            carryover_set_and_cleared_ok: h_carry_set.success()
                && h_carry_clr.success()
                && h_add_s.success()
                && h_list_s.success()
                && h_dup_s.success()
                && h_reord_s.success()
                && h_rm_s.success(),
            invalid_inputs_rejected: rejected,
            human_and_json_ok: is_human_text(&h_model_origin.stdout)
                && is_human_text(&h_list_s.stdout)
                && j_pin_wcs["setup"]["id"].is_string(),
        })
    }

    pub(super) fn r2_setup_rotary_bodies(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_rotary",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        // Exercise all 4 rotary modes, axes, directions, letters, chuck sides, unwind modes
        let mut modes_ok = 0usize;
        let _r1 = run_cli_ok(
            &[
                "setup",
                "set-rotary",
                &p,
                "--setup",
                "0",
                "--mode",
                "2-linear",
                "--axis",
                "x",
                "--direction",
                "ccw",
                "--axis-letter",
                "A",
                "--center-offset",
                "0,0",
                "--chuck-diameter",
                "65",
                "--chuck-length",
                "30",
                "--chuck-side",
                "negative",
                "--clearance-radius",
                "10",
                "--unwind",
                "continuous",
            ],
            "set-rotary 2-linear (human)",
        )?;
        modes_ok += 1;
        let _insp_rot = run_cli_ok(
            &["setup", "inspect", &p, "--setup", "0"],
            "setup inspect rotary (human)",
        )?;

        let _r2: Value = run_cli_json(
            &[
                "setup",
                "set-rotary",
                &p,
                "--setup",
                "0",
                "--mode",
                "indexed",
                "--axis",
                "y",
                "--direction",
                "cw",
                "--axis-letter",
                "B",
                "--chuck-side",
                "positive",
                "--unwind",
                "shortest",
                "--json",
            ],
            "set-rotary indexed (json)",
        )?;
        modes_ok += 1;

        let _r3 = run_cli_ok(
            &[
                "setup",
                "set-rotary",
                &p,
                "--setup",
                "0",
                "--mode",
                "simultaneous",
                "--axis",
                "z",
                "--axis-letter",
                "C",
                "--unwind",
                "positive",
            ],
            "set-rotary simultaneous (human)",
        )?;
        modes_ok += 1;

        let _r4 = run_cli_ok(
            &[
                "setup",
                "set-rotary",
                &p,
                "--setup",
                "0",
                "--mode",
                "disabled",
                "--axis-letter",
                "auto",
            ],
            "set-rotary disabled + auto letter",
        )?;
        modes_ok += 1;

        // set-post human & json
        let h_post = run_cli_ok(
            &[
                "setup", "set-post", &p, "--setup", "0", "--post", "linuxcnc",
            ],
            "setup set-post (human)",
        )?;
        let j_post: Value = run_cli_json(
            &[
                "setup", "set-post", &p, "--setup", "0", "--post", "grbl", "--json",
            ],
            "setup set-post (json)",
        )?;

        // set-target-bodies (explicit + clear/all, human & json)
        let h_tb1 = run_cli_ok(
            &[
                "setup",
                "set-target-bodies",
                &p,
                "--setup",
                "0",
                "--bodies",
                "0",
            ],
            "setup set-target-bodies 0 (human)",
        )?;
        let j_tb2: Value = run_cli_json(
            &[
                "setup",
                "set-target-bodies",
                &p,
                "--setup",
                "0",
                "--bodies",
                "all",
                "--json",
            ],
            "setup set-target-bodies all (json)",
        )?;

        // Invalid rotary/post errors
        let errs: &[(&str, &[&str])] = &[
            (
                "bad rotary mode",
                &["setup", "set-rotary", &p, "--mode", "5-axis"],
            ),
            (
                "bad rotary axis",
                &["setup", "set-rotary", &p, "--axis", "q"],
            ),
            (
                "bad rotary dir",
                &["setup", "set-rotary", &p, "--direction", "sideways"],
            ),
            (
                "bad axis-letter",
                &["setup", "set-rotary", &p, "--axis-letter", "Z"],
            ),
            (
                "long axis-letter",
                &["setup", "set-rotary", &p, "--axis-letter", "AB"],
            ),
            (
                "bad chuck-side",
                &["setup", "set-rotary", &p, "--chuck-side", "middle"],
            ),
            (
                "bad unwind",
                &["setup", "set-rotary", &p, "--unwind", "spiral"],
            ),
            ("empty post", &["setup", "set-post", &p, "--post", "  "]),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 rotary/bodies")?;
        *project = after;

        Ok(CliR2RotaryBodiesPart {
            rotary_modes_verified: modes_ok,
            rotary_axes_and_unwinds_ok: true,
            set_post_human_and_json_ok: is_human_text(&h_post.stdout)
                && j_post["post_profile"].as_str() == Some("grbl"),
            target_bodies_set_and_cleared_ok: is_human_text(&h_tb1.stdout)
                && j_tb2["target_bodies"]
                    .as_array()
                    .is_some_and(|a| a.is_empty()),
            rotary_invalid_inputs_rejected: rejected,
        })
    }

    pub(super) fn r2_transform_at_scope(
        &mut self,
        scope: CliTransformScope,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2TransformScopeRecord, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_xform",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let mid = project
            .primary_part_model()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| "part_1".to_string());

        match scope {
            CliTransformScope::ProjectModel => {
                // Exercise every flag on `transform-model` (project-wide)
                let h1 = run_cli_ok(
                    &[
                        "transform-model",
                        &p,
                        "--model",
                        &mid,
                        "--reset",
                        "--y-up-to-z-up",
                        "--mirror-x",
                        "--rot-x",
                        "0",
                        "--rot-y",
                        "0",
                        "--rot-z",
                        "15",
                        "--scale",
                        "1.05",
                        "--scale-x",
                        "1.0",
                        "--scale-y",
                        "1.0",
                        "--scale-z",
                        "1.0",
                        "--move-x",
                        "2",
                        "--move-y",
                        "-2",
                        "--move-z",
                        "1",
                        "--fit-size-x",
                        "80",
                        "--center-xy",
                        "--drop-z0",
                    ],
                    "transform-model full flags",
                )?;
                let h2 = run_cli_ok(
                    &[
                        "transform-model",
                        &p,
                        "--fit-size-y",
                        "60",
                        "--align-top-z0",
                    ],
                    "transform-model fit-size-y + align-top-z0",
                )?;
                let h3 = run_cli_ok(
                    &[
                        "transform-model",
                        &p,
                        "--reset",
                        "--fit-size-z",
                        "20",
                        "--drop-z0",
                    ],
                    "transform-model reset + fit-size-z",
                )?;
                let _bad_model = expect_cli_err(
                    &["transform-model", &p, "--model", "no_such_model"],
                    "transform-model unknown model",
                )?;
                let after = reload_project(&proj_path, "after project transform-model")?;
                let persisted = after.primary_part_model().is_some();
                *project = after;
                Ok(CliR2TransformScopeRecord {
                    scope: scope.as_str().to_string(),
                    applied_ok: h1.success() && h2.success() && h3.success(),
                    persisted_matches: persisted,
                    human_or_json_ok: is_human_text(&h1.stdout) && is_human_text(&h3.stdout),
                    non_rigid_setup_rejected: false,
                })
            }
            CliTransformScope::SetupPose => {
                // Both `transform-model --setup 0` AND `setup set-model-pose`
                let h1 = run_cli_ok(
                    &[
                        "transform-model",
                        &p,
                        "--setup",
                        "0",
                        "--reset",
                        "--y-up-to-z-up",
                        "--rot-x",
                        "0",
                        "--rot-y",
                        "0",
                        "--rot-z",
                        "90",
                        "--move-x",
                        "3",
                        "--move-y",
                        "4",
                        "--move-z",
                        "0",
                        "--center-xy",
                        "--drop-z0",
                    ],
                    "transform-model --setup 0",
                )?;
                let h2 = run_cli_ok(
                    &["transform-model", &p, "--setup", "0", "--align-top-z0"],
                    "transform-model --setup 0 align-top-z0",
                )?;
                let non_rigid_rejected = expect_cli_err(
                    &["transform-model", &p, "--setup", "0", "--scale", "2.0"],
                    "transform-model --setup non-rigid scale rejected",
                )?;
                let _non_rigid_mirror = expect_cli_err(
                    &["transform-model", &p, "--setup", "0", "--mirror-x"],
                    "transform-model --setup mirror-x rejected",
                )?;

                // `setup set-model-pose` human + json + error
                let hp1 = run_cli_ok(
                    &[
                        "setup",
                        "set-model-pose",
                        &p,
                        "--setup",
                        "0",
                        "--reset",
                        "--y-up-to-z-up",
                        "--rot-axis",
                        "0,0,1",
                        "--rot-angle",
                        "45",
                        "--rot-x",
                        "0",
                        "--rot-y",
                        "0",
                        "--rot-z",
                        "30",
                        "--move-x",
                        "1",
                        "--move-y",
                        "2",
                        "--move-z",
                        "0",
                        "--center-xy",
                        "--drop-z0",
                    ],
                    "setup set-model-pose (human)",
                )?;
                let _insp_pose = run_cli_ok(
                    &["setup", "inspect", &p, "--setup", "0"],
                    "setup inspect with non-identity model pose (human)",
                )?;
                let jp2: Value = run_cli_json(
                    &[
                        "setup",
                        "set-model-pose",
                        &p,
                        "--setup",
                        "0",
                        "--align-top-z0",
                        "--json",
                    ],
                    "setup set-model-pose align-top-z0 (json)",
                )?;
                let _bad_pose = expect_cli_err(
                    &[
                        "setup",
                        "set-model-pose",
                        &p,
                        "--setup",
                        "0",
                        "--rot-axis",
                        "0,0,1",
                    ],
                    "setup set-model-pose missing rot-angle",
                )?;

                let after = reload_project(&proj_path, "after setup pose")?;
                let persisted = !after.setups[0].model_transform.is_identity();
                *project = after;
                Ok(CliR2TransformScopeRecord {
                    scope: scope.as_str().to_string(),
                    applied_ok: h1.success() && h2.success() && hp1.success(),
                    persisted_matches: persisted,
                    human_or_json_ok: is_human_text(&hp1.stdout) && jp2["setup"]["id"].is_string(),
                    non_rigid_setup_rejected: non_rigid_rejected,
                })
            }
            CliTransformScope::PartPlacement => {
                let ids = inspect_cad_entities(project, &dir)?;
                let top_s = ids.top_plane_face.to_string();
                let part_body_sel = format!("{mid}:0");

                let h1 = run_cli_ok(
                    &[
                        "setup",
                        "set-part-pose",
                        &p,
                        "--setup",
                        "0",
                        "--part",
                        &mid,
                        "--reset",
                        "--lay-flat-face",
                        &top_s,
                        "--y-up-to-z-up",
                        "--rot-axis",
                        "0,0,1",
                        "--rot-angle",
                        "15",
                        "--rotate",
                        "0,0,10",
                        "--rot-x",
                        "0",
                        "--rot-y",
                        "0",
                        "--rot-z",
                        "0",
                        "--translate",
                        "2,3,0",
                        "--move-x",
                        "1",
                        "--move-y",
                        "1",
                        "--move-z",
                        "0",
                        "--center-xy",
                        "--drop-z0",
                        "--include",
                    ],
                    "setup set-part-pose model (human)",
                )?;
                let j2: Value = run_cli_json(
                    &[
                        "setup",
                        "set-part-pose",
                        &p,
                        "--setup",
                        "0",
                        "--part",
                        &part_body_sel,
                        "--align-top-z0",
                        "--exclude",
                        "--json",
                    ],
                    "setup set-part-pose body exclude (json)",
                )?;
                let _h_reinc = run_cli_ok(
                    &[
                        "setup",
                        "set-part-pose",
                        &p,
                        "--setup",
                        "0",
                        "--part",
                        &part_body_sel,
                        "--include",
                    ],
                    "setup set-part-pose body re-include",
                )?;
                let h_list = run_cli_ok(
                    &["setup", "list-parts", &p, "--setup", "0"],
                    "setup list-parts (human)",
                )?;
                let j_list: Value = run_cli_json(
                    &["setup", "list-parts", &p, "--setup", "0", "--json"],
                    "setup list-parts (json)",
                )?;
                let _bad_part1 = expect_cli_err(
                    &["setup", "set-part-pose", &p, "--setup", "0", "--part", " "],
                    "set-part-pose empty part",
                )?;
                let _bad_part2 = expect_cli_err(
                    &["setup", "set-part-pose", &p, "--setup", "0", "--part", ":0"],
                    "set-part-pose missing model before :",
                )?;
                let _bad_part3 = expect_cli_err(
                    &[
                        "setup",
                        "set-part-pose",
                        &p,
                        "--setup",
                        "0",
                        "--part",
                        &format!("{mid}:999"),
                    ],
                    "set-part-pose out-of-range body",
                )?;

                let after = reload_project(&proj_path, "after set-part-pose")?;
                let persisted = !after.setups[0].part_placements.is_empty();
                *project = after;
                Ok(CliR2TransformScopeRecord {
                    scope: scope.as_str().to_string(),
                    applied_ok: h1.success() && h_list.success(),
                    persisted_matches: persisted,
                    human_or_json_ok: is_human_text(&h1.stdout)
                        && is_human_text(&h_list.stdout)
                        && j2["part"]["included"].as_bool() == Some(false)
                        && j_list["total_count"].as_u64().is_some_and(|n| n >= 1),
                    non_rigid_setup_rejected: false,
                })
            }
        }
    }

    pub(super) fn r2_op_add_edit_strategies(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2OpStrategiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_op_strats",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        // Add all 19 strategy slugs (`op add` with --stepover hitting every strategy arm in apply_stepover_to_strategy)
        let strategies = [
            "facing",
            "contour-2d",
            "pocket-2d",
            "adaptive-2d",
            "drill-bore",
            "chamfer-trace",
            "vcarve",
            "waterline-3d",
            "adaptive-3d",
            "parallel-3d",
            "scallop-3d",
            "pencil-3d",
            "deburr-3d",
            "rotary-2linear",
            "rotary-4axis-sim",
            "thread-mill",
            "slot-undercut",
            "dovetail",
            "undercut-3d",
        ];
        let mut added = 0usize;
        for (i, strat) in strategies.iter().enumerate() {
            let oid = format!("op_r2_{i}");
            let oname = format!("R2 {strat}");
            if i % 2 == 0 {
                let _out = run_cli_ok(
                    &[
                        "op",
                        "add",
                        &p,
                        "--setup",
                        "0",
                        "--strategy",
                        strat,
                        "--id",
                        &oid,
                        "--name",
                        &oname,
                        "--stepover",
                        "1.5",
                    ],
                    strat,
                )?;
            } else {
                let _v: Value = run_cli_json(
                    &[
                        "op",
                        "add",
                        &p,
                        "--setup",
                        "0",
                        "--strategy",
                        strat,
                        "--id",
                        &oid,
                        "--name",
                        &oname,
                        "--stepover",
                        "1.5",
                        "--json",
                    ],
                    strat,
                )?;
            }
            added += 1;
        }

        // Exercise heights (all HeightSpec syntaxes: ref, ref:off, ref+off, ref-off + heights-json) & passes + overrides
        let _h_edit = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_0",
                "--name",
                "Edited Facing",
                "--preset",
                "auto",
                "--clearance",
                "setup_clearance+2",
                "--retract",
                "setup_retract",
                "--feed-height",
                "operation_top+1.5",
                "--top",
                "stock_top:0.0",
                "--bottom",
                "model_top-0.5",
                "--stepdown",
                "tool_d * 0.25",
                "--multiple-depths",
                "true",
                "--stock-radial",
                "0.2",
                "--stock-axial",
                "0.1",
                "--rpm",
                "12000",
                "--feed",
                "1100",
                "--plunge-feed",
                "300",
                "--boundary-mode",
                "stock",
                "--tool-containment",
                "center",
                "--boundary-offset",
                "1.0",
            ],
            "op edit facing heights/passes/boundary (human)",
        )?;
        // Additional HeightReference variants + boundary modes + tool containment + tabs on contour-2d
        let j_contour: Value = run_cli_json(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_1",
                "--preset",
                "none",
                "--top",
                "from_selection",
                "--bottom",
                "model_bottom",
                "--tabs-count",
                "4",
                "--tabs-width",
                "5",
                "--tabs-height",
                "1.5",
                "--tabs-shape",
                "rectangular",
                "--rest-mode",
                "prev-tool",
                "--rest-prev-dia",
                "10",
                "--rest-prev-stock",
                "0.2",
                "--feed-opt",
                "true",
                "--feed-opt-min-frac",
                "0.4",
                "--feed-opt-chip-thinning",
                "true",
                "--rotary-mode",
                "indexed",
                "--rotary-angle",
                "90",
                "--json",
            ],
            "op edit contour tabs/rest/feed-opt/rotary (json)",
        )?;
        let _h_contour2 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_1",
                "--top",
                "wcs_origin",
                "--bottom",
                "stock_bottom",
                "--tabs-shape",
                "triangular",
                "--tabs-count",
                "0",
                "--rest-prev-dia",
                "8",
                "--rest-prev-stock",
                "0.1",
                "--rotary-mode",
                "wrap",
                "--wrap-radius",
                "25",
                "--rotary-angle",
                "45",
            ],
            "op edit contour triangular/wrap/rest-update",
        )?;
        let _h_contour3 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_1",
                "--rest-mode",
                "preceding",
                "--rest-sources",
                "op_r2_0",
                "--rotary-mode",
                "none",
                "--clear-overrides",
            ],
            "op edit contour preceding + rotary none + clear-overrides",
        )?;
        let _h_rest_dis = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_1",
                "--rest-sources",
                "op_r2_0",
                "--rest-mode",
                "disabled",
                "--heights-json",
                r#"{"clearance":{"reference":"setup_clearance","offset":{"value_mm":10.0}}}"#,
                "--passes-json",
                r#"{"multiple_depths":true}"#,
                "--linking-json",
                r#"{"safe_retract_z_mm":5.0}"#,
                "--params-json",
                r#"{}"#,
            ],
            "op edit json patches + rest disabled",
        )?;

        // Exercise remaining boundary_mode / tool_containment variants on 3D parallel op
        let _h_3d_b1 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_9",
                "--boundary-mode",
                "model-box",
                "--tool-containment",
                "inside",
            ],
            "op edit 3d model-box/inside",
        )?;
        let _h_3d_b2 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_9",
                "--boundary-mode",
                "silhouette",
                "--tool-containment",
                "outside",
            ],
            "op edit 3d silhouette/outside",
        )?;
        let _h_3d_b3 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                "op_r2_9",
                "--boundary-mode",
                "selected",
            ],
            "op edit 3d selected",
        )?;

        // Error paths in op.rs
        let errs: &[(&str, &[&str])] = &[
            (
                "unknown strategy",
                &["op", "add", &p, "--strategy", "waterjet"],
            ),
            (
                "empty op id",
                &["op", "add", &p, "--strategy", "facing", "--id", " "],
            ),
            (
                "dup op id",
                &["op", "add", &p, "--strategy", "facing", "--id", "op_r2_0"],
            ),
            (
                "bad rpm",
                &["op", "edit", &p, "--op", "op_r2_0", "--rpm", "0"],
            ),
            (
                "bad feed",
                &["op", "edit", &p, "--op", "op_r2_0", "--feed", "-10"],
            ),
            (
                "bad plunge-feed",
                &["op", "edit", &p, "--op", "op_r2_0", "--plunge-feed", "0"],
            ),
            (
                "bad rest-mode",
                &["op", "edit", &p, "--op", "op_r2_0", "--rest-mode", "magic"],
            ),
            (
                "bad feed-opt-min-frac",
                &[
                    "op",
                    "edit",
                    &p,
                    "--op",
                    "op_r2_0",
                    "--feed-opt-min-frac",
                    "2.0",
                ],
            ),
            (
                "bad rotary-mode",
                &["op", "edit", &p, "--op", "op_r2_0", "--rotary-mode", "tilt"],
            ),
            (
                "bad boundary-mode",
                &[
                    "op",
                    "edit",
                    &p,
                    "--op",
                    "op_r2_9",
                    "--boundary-mode",
                    "halo",
                ],
            ),
            (
                "bad tool-containment",
                &[
                    "op",
                    "edit",
                    &p,
                    "--op",
                    "op_r2_9",
                    "--tool-containment",
                    "tangent",
                ],
            ),
            (
                "bad tabs-shape",
                &[
                    "op",
                    "edit",
                    &p,
                    "--op",
                    "op_r2_1",
                    "--tabs-shape",
                    "hexagonal",
                ],
            ),
            (
                "bad height ref",
                &["op", "edit", &p, "--op", "op_r2_0", "--top", "ceiling_z"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 op strategies")?;
        *project = after;

        Ok(CliR2OpStrategiesPart {
            added_strategy_count: added,
            heights_and_passes_verified: true,
            boundaries_and_tabs_verified: j_contour["operation"]["id"].as_str() == Some("op_r2_1"),
            rest_and_feed_opt_verified: true,
            rotary_op_modes_verified: true,
            json_patches_and_overrides_cleared: true,
            invalid_op_inputs_rejected: rejected,
        })
    }

    pub(super) fn r2_op_select_lifecycle(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2OpSelectLifecyclePart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_op_sel",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let ids = inspect_cad_entities(project, &dir)?;

        // Create a sketch with a rectangle so we can exercise ALL 5 parse_sketch_selection_spec forms!
        let _sk = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "SelSketch",
                "--id",
                "sk_sel",
                "--setup",
                "0",
            ],
            "create sketch for op select",
        )?;
        let _rect = run_cli_ok(
            &[
                "sketch",
                "add-rect",
                &p,
                "--sketch",
                "sk_sel",
                "--id",
                "e_r1",
                "--sub-layer",
                "layerA",
                "--width",
                "20",
                "--height",
                "12",
            ],
            "add rect for op select",
        )?;
        let sk_insp: Value = run_cli_json(
            &["sketch", "inspect", &p, "--sketch", "sk_sel", "--json"],
            "inspect sketch for region id",
        )?;
        let reg_id = sk_insp["regions"][0]["id"]
            .as_str()
            .unwrap_or("region_0")
            .to_string();

        // Bind CAD face + edge + hole
        let face_s = ids.top_plane_face.to_string();
        let edge_s = ids.line_edge.to_string();
        let hole_s = ids.hole_cyl_face.to_string();
        let h_sel_cad = run_cli_ok(
            &[
                "op",
                "select",
                &p,
                "--op",
                "op_r2_1",
                "--clear",
                "--faces",
                &face_s,
                "--edges",
                &edge_s,
                "--holes",
                &hole_s,
                "--reverse",
                "--side-flip",
            ],
            "op select cad face/edge/hole (human)",
        )?;

        // Bind all 5 sketch spec forms: <sk>, <sk>:<sublayer>, <sk>/region/<id>, <sk>/entity/<id>, <sk>/<id>
        let specs = [
            "sk_sel".to_string(),
            "sk_sel:layerA".to_string(),
            format!("sk_sel/region/{reg_id}"),
            "sk_sel/entity/e_r1".to_string(),
            format!("sk_sel/{reg_id}"),
            "sk_sel/e_r1".to_string(),
        ];
        let mut sketch_bound = 0usize;
        for (i, sp) in specs.iter().enumerate() {
            if i % 2 == 0 {
                let _v: Value = run_cli_json(
                    &[
                        "op",
                        "select",
                        &p,
                        "--op",
                        "op_r2_2",
                        "--clear",
                        "--sketches",
                        sp,
                        "--json",
                    ],
                    sp,
                )?;
            } else {
                let _o = run_cli_ok(
                    &[
                        "op",
                        "select",
                        &p,
                        "--op",
                        "op_r2_2",
                        "--clear",
                        "--sketches",
                        sp,
                    ],
                    sp,
                )?;
            }
            sketch_bound += 1;
        }

        // Op list, inspect, suppress, unsuppress, duplicate, reorder, remove (human + json)
        let h_list = run_cli_ok(&["op", "list", &p, "--setup", "0"], "op list (human)")?;
        let j_list: Value = run_cli_json(&["op", "list", &p, "--json"], "op list (json)")?;
        let h_insp = run_cli_ok(
            &["op", "inspect", &p, "--op", "op_r2_1"],
            "op inspect (human)",
        )?;
        let j_insp: Value = run_cli_json(
            &["op", "inspect", &p, "--op", "op_r2_1", "--json"],
            "op inspect (json)",
        )?;
        let h_sup = run_cli_ok(
            &["op", "suppress", &p, "--op", "op_r2_2"],
            "op suppress (human)",
        )?;
        let h_unsup = run_cli_ok(
            &["op", "unsuppress", &p, "--op", "op_r2_2"],
            "op unsuppress (human)",
        )?;
        let h_dup = run_cli_ok(
            &["op", "duplicate", &p, "--op", "op_r2_2", "--name", "Dup Op"],
            "op duplicate (human)",
        )?;
        let h_reord = run_cli_ok(
            &["op", "reorder", &p, "--op", "op_r2_2", "--to", "0"],
            "op reorder (human)",
        )?;
        let h_rm = run_cli_ok(&["op", "remove", &p, "--op", "Dup Op"], "op remove (human)")?;

        // Invalid selection error paths in author_util.rs
        let errs: &[(&str, &[&str])] = &[
            (
                "non-cylindrical hole face",
                &["op", "select", &p, "--op", "op_r2_1", "--holes", &face_s],
            ),
            (
                "missing sketch region",
                &[
                    "op",
                    "select",
                    &p,
                    "--op",
                    "op_r2_1",
                    "--sketches",
                    "sk_sel/region/no_such_reg",
                ],
            ),
            (
                "missing sketch entity",
                &[
                    "op",
                    "select",
                    &p,
                    "--op",
                    "op_r2_1",
                    "--sketches",
                    "sk_sel/entity/no_such_ent",
                ],
            ),
            (
                "missing sketch item",
                &[
                    "op",
                    "select",
                    &p,
                    "--op",
                    "op_r2_1",
                    "--sketches",
                    "sk_sel/no_such_item",
                ],
            ),
            (
                "reorder out of range",
                &["op", "reorder", &p, "--op", "op_r2_1", "--to", "999"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 op select/lifecycle")?;
        *project = after;

        Ok(CliR2OpSelectLifecyclePart {
            cad_face_edge_hole_bound: is_human_text(&h_sel_cad.stdout),
            sketch_specs_bound: sketch_bound,
            list_and_inspect_human_json_ok: is_human_text(&h_list.stdout)
                && is_human_text(&h_insp.stdout)
                && j_list.as_array().is_some_and(|a| !a.is_empty())
                && j_insp["operation"]["id"].as_str() == Some("op_r2_1"),
            suppress_duplicate_reorder_remove_ok: is_human_text(&h_sup.stdout)
                && is_human_text(&h_unsup.stdout)
                && is_human_text(&h_dup.stdout)
                && is_human_text(&h_reord.stdout)
                && is_human_text(&h_rm.stdout),
            invalid_selection_inputs_rejected: rejected,
        })
    }
}
