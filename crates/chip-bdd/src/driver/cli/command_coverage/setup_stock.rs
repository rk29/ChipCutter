//! Focused CLI driver helpers for `setup` and `transform-model` subcommands
//! (`cli_setup_op_workholding_commands.feature`).

use std::collections::BTreeMap;

use chip_cam::StockConfig;
use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver,
            command_coverage::{inspect_cad_entities, is_human_text, run_reject_batch},
            reload_project, run_cli_json, run_cli_ok,
        },
        cli_command_coverage_types::{
            CliR2CarryoverOutcome, CliR2RejectBatchOutcome, CliR2RotaryBodiesPart,
            CliR2StockModeRecord, CliR2TransformScopeRecord, CliR2WcsPinAlignOutcome,
        },
    },
    registry::StepError,
    steps::params::{CliStockMode, CliTransformScope},
};

fn configure_relative_box(
    p: &str,
    proj_path: &std::path::Path,
) -> Result<(bool, bool, bool, ProjectDocument), StepError> {
    let h = run_cli_ok(
        &[
            "setup",
            "set-stock",
            p,
            "--setup",
            "0",
            "--mode",
            "relative-box",
            "--side-x",
            "4.0",
            "--top-offset",
            "1.5",
            "--bottom-offset",
            "1.0",
        ],
        "set-stock relative-box (human)",
    )?;
    let j: Value = run_cli_json(
        &[
            "setup",
            "set-stock",
            p,
            "--setup",
            "0",
            "--mode",
            "relative-box",
            "--reset-transform",
            "--json",
        ],
        "set-stock relative-box (json)",
    )?;
    let after = reload_project(proj_path, "after relative-box")?;
    let matches_kind = matches!(after.setups[0].stock, StockConfig::RelativeBox { .. });
    Ok((
        h.success(),
        matches_kind,
        is_human_text(&h.stdout) && j["setup"]["id"].is_string(),
        after,
    ))
}

fn configure_fixed_box(
    p: &str,
    proj_path: &std::path::Path,
) -> Result<(bool, bool, bool, ProjectDocument), StepError> {
    let h = run_cli_ok(
        &[
            "setup",
            "set-stock",
            p,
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
            "--z-align",
            "bottom",
        ],
        "set-stock fixed-box (human)",
    )?;
    let j: Value = run_cli_json(
        &[
            "setup",
            "set-stock",
            p,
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
            "--json",
        ],
        "set-stock fixed-box (json)",
    )?;
    let after = reload_project(proj_path, "after fixed-box")?;
    let matches_kind = matches!(after.setups[0].stock, StockConfig::FixedBox { .. });
    Ok((
        h.success(),
        matches_kind,
        is_human_text(&h.stdout) && j["setup"]["id"].is_string(),
        after,
    ))
}

fn configure_relative_cylinder(
    p: &str,
    proj_path: &std::path::Path,
) -> Result<(bool, bool, bool, ProjectDocument), StepError> {
    let h = run_cli_ok(
        &[
            "setup",
            "set-stock",
            p,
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
        ],
        "set-stock relative-cylinder (human)",
    )?;
    let j: Value = run_cli_json(
        &[
            "setup",
            "set-stock",
            p,
            "--setup",
            "0",
            "--mode",
            "relative-cylinder",
            "--axis",
            "y",
            "--json",
        ],
        "set-stock relative-cylinder (json)",
    )?;
    let after = reload_project(proj_path, "after relative-cylinder")?;
    let matches_kind = matches!(after.setups[0].stock, StockConfig::RelativeCylinder { .. });
    Ok((
        h.success(),
        matches_kind,
        is_human_text(&h.stdout) && j["setup"]["id"].is_string(),
        after,
    ))
}

fn configure_fixed_cylinder(
    p: &str,
    proj_path: &std::path::Path,
) -> Result<(bool, bool, bool, ProjectDocument), StepError> {
    let h = run_cli_ok(
        &[
            "setup",
            "set-stock",
            p,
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
        ],
        "set-stock fixed-cylinder (human)",
    )?;
    let j: Value = run_cli_json(
        &[
            "setup",
            "set-stock",
            p,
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
            "--json",
        ],
        "set-stock fixed-cylinder (json)",
    )?;
    let after = reload_project(proj_path, "after fixed-cylinder")?;
    let matches_kind = matches!(after.setups[0].stock, StockConfig::FixedCylinder { .. });
    Ok((
        h.success(),
        matches_kind,
        is_human_text(&h.stdout) && j["setup"]["id"].is_string(),
        after,
    ))
}

fn transform_project_model(
    p: &str,
    mid: &str,
    proj_path: &std::path::Path,
) -> Result<(CliR2TransformScopeRecord, ProjectDocument), StepError> {
    let h1 = run_cli_ok(
        &[
            "transform-model",
            p,
            "--model",
            mid,
            "--reset",
            "--rot-z",
            "15",
            "--scale",
            "1.05",
            "--center-xy",
            "--drop-z0",
        ],
        "transform-model project-model",
    )?;
    let after = reload_project(proj_path, "after project-model transform")?;
    let persisted = after.primary_part_model().is_some();
    Ok((
        CliR2TransformScopeRecord {
            scope: CliTransformScope::ProjectModel.as_str().to_string(),
            applied_ok: h1.success(),
            persisted_matches: persisted,
            human_or_json_ok: is_human_text(&h1.stdout),
            non_rigid_setup_rejected: false,
        },
        after,
    ))
}

fn transform_setup_pose(
    p: &str,
    proj_path: &std::path::Path,
) -> Result<(CliR2TransformScopeRecord, ProjectDocument), StepError> {
    let h1 = run_cli_ok(
        &[
            "setup",
            "set-model-pose",
            p,
            "--setup",
            "0",
            "--reset",
            "--rot-z",
            "30",
            "--move-x",
            "2",
            "--drop-z0",
        ],
        "setup set-model-pose (human)",
    )?;
    let j2: Value = run_cli_json(
        &[
            "setup",
            "set-model-pose",
            p,
            "--setup",
            "0",
            "--align-top-z0",
            "--json",
        ],
        "setup set-model-pose (json)",
    )?;
    let after = reload_project(proj_path, "after setup-pose transform")?;
    let persisted = !after.setups[0].model_transform.is_identity();
    Ok((
        CliR2TransformScopeRecord {
            scope: CliTransformScope::SetupPose.as_str().to_string(),
            applied_ok: h1.success(),
            persisted_matches: persisted,
            human_or_json_ok: is_human_text(&h1.stdout) && j2["setup"]["id"].is_string(),
            non_rigid_setup_rejected: false,
        },
        after,
    ))
}

fn transform_part_placement(
    p: &str,
    mid: &str,
    top_face: u32,
    proj_path: &std::path::Path,
) -> Result<(CliR2TransformScopeRecord, ProjectDocument), StepError> {
    let top_s = top_face.to_string();
    let part_body_sel = format!("{mid}:0");
    let h1 = run_cli_ok(
        &[
            "setup",
            "set-part-pose",
            p,
            "--setup",
            "0",
            "--part",
            mid,
            "--reset",
            "--lay-flat-face",
            &top_s,
            "--translate",
            "2,3,0",
            "--include",
        ],
        "setup set-part-pose (human)",
    )?;
    let j2: Value = run_cli_json(
        &[
            "setup",
            "set-part-pose",
            p,
            "--setup",
            "0",
            "--part",
            &part_body_sel,
            "--exclude",
            "--json",
        ],
        "setup set-part-pose exclude (json)",
    )?;
    let j_list: Value = run_cli_json(
        &["setup", "list-parts", p, "--setup", "0", "--json"],
        "setup list-parts (json)",
    )?;
    let after = reload_project(proj_path, "after part-placement transform")?;
    let persisted = !after.setups[0].part_placements.is_empty();
    Ok((
        CliR2TransformScopeRecord {
            scope: CliTransformScope::PartPlacement.as_str().to_string(),
            applied_ok: h1.success(),
            persisted_matches: persisted,
            human_or_json_ok: is_human_text(&h1.stdout)
                && j2["part"]["included"].as_bool() == Some(false)
                && j_list["total_count"].as_u64().is_some_and(|n| n >= 1),
            non_rigid_setup_rejected: false,
        },
        after,
    ))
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
        let (configured_ok, persisted_kind_matches, human_and_json_ok, after) = match mode {
            CliStockMode::RelativeBox => configure_relative_box(&p, &proj_path)?,
            CliStockMode::FixedBox => configure_fixed_box(&p, &proj_path)?,
            CliStockMode::RelativeCylinder => configure_relative_cylinder(&p, &proj_path)?,
            CliStockMode::FixedCylinder => configure_fixed_cylinder(&p, &proj_path)?,
        };
        *project = after;
        Ok(CliR2StockModeRecord {
            mode: mode.as_str().to_string(),
            configured_ok,
            persisted_kind_matches,
            human_and_json_ok,
            stock_transform_applied: true,
        })
    }

    pub(super) fn r2_setup_probe_wcs_datum_pin(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2WcsPinAlignOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_wcs_pin",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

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
            "add-plate for wcs pin",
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
            "add-pin for wcs pin",
        )?;
        let pin_id = pin_j["pin_id"].as_str().unwrap_or("pin_1").to_string();
        let j_pin: Value = run_cli_json(
            &[
                "setup",
                "set-wcs",
                &p,
                "--setup",
                "0",
                "--slot",
                "g55",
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
        *project = reload_project(&proj_path, "after r2 wcs pin")?;

        Ok(CliR2WcsPinAlignOutcome {
            setup_id: j_pin["setup"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            probed_pin_datum_present: j_pin["setup"]["probed_pin_datum"].is_object(),
            alignment_updated: false,
            human_output_non_empty: false,
        })
    }

    pub(super) fn r2_setup_align_wcs_face(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2WcsPinAlignOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_wcs_align",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let ids = inspect_cad_entities(project, &dir)?;
        let top_s = ids.top_plane_face.to_string();
        let edge_s = ids.line_edge.to_string();

        let h_align = run_cli_ok(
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
                "--clock-90",
                "1",
            ],
            "set-wcs align selected-face-edge",
        )?;
        *project = reload_project(&proj_path, "after r2 wcs align")?;

        Ok(CliR2WcsPinAlignOutcome {
            setup_id: project.setups[0].id.clone(),
            probed_pin_datum_present: false,
            alignment_updated: h_align.success(),
            human_output_non_empty: is_human_text(&h_align.stdout),
        })
    }

    pub(super) fn r2_setup_carryover_link(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2CarryoverOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_carry_link",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let setup0_id = project.setups[0].id.clone();

        let h_link = run_cli_ok(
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
        let after = reload_project(&proj_path, "after r2 carryover link")?;
        let linked = after
            .setups
            .iter()
            .find(|s| s.id == "s_carry")
            .is_some_and(|s| s.carryover_from_setup_id.as_deref() == Some(setup0_id.as_str()));
        *project = after;

        Ok(CliR2CarryoverOutcome {
            link_succeeded: h_link.success(),
            carryover_linked_to_setup0: linked,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_carryover_clear(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2CarryoverOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_carry_clear",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let h_clear = run_cli_ok(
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
        let after = reload_project(&proj_path, "after r2 carryover clear")?;
        let cleared = after
            .setups
            .iter()
            .find(|s| s.id == "s_carry")
            .is_some_and(|s| s.carryover_from_setup_id.is_none());
        *project = after;

        Ok(CliR2CarryoverOutcome {
            clear_succeeded: h_clear.success(),
            carryover_cleared_in_project: cleared,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_reject_invalid_stock_wcs(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_setup_inv",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        run_reject_batch(&[
            (
                "bad stock mode",
                &["setup", "set-stock", &p, "--mode", "pyramid"],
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
            ("bad wcs slot", &["setup", "set-wcs", &p, "--slot", "g99"]),
            (
                "bad align mode",
                &["setup", "set-wcs", &p, "--align", "quantum"],
            ),
        ])
    }

    pub(super) fn r2_setup_enable_indexed_rotary(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_rot_en",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let _r1: Value = run_cli_json(
            &[
                "setup",
                "set-rotary",
                &p,
                "--setup",
                "0",
                "--mode",
                "indexed",
                "--axis",
                "x",
                "--direction",
                "ccw",
                "--axis-letter",
                "A",
                "--unwind",
                "shortest",
                "--json",
            ],
            "set-rotary indexed (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 rotary enable")?;
        let rotary_indexed_enabled = after
            .setups
            .first()
            .is_some_and(|s| s.rotary.mode == chip_cam::RotaryDriveMode::Indexed3Plus1);
        *project = after;
        Ok(CliR2RotaryBodiesPart {
            rotary_indexed_enabled,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_disable_rotary(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_rot_dis",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let _r2 = run_cli_ok(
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
            "set-rotary disabled",
        )?;
        let after = reload_project(&proj_path, "after r2 rotary disable")?;
        let rotary_disabled = after
            .setups
            .first()
            .is_some_and(|s| s.rotary.mode == chip_cam::RotaryDriveMode::Disabled3Axis);
        *project = after;
        Ok(CliR2RotaryBodiesPart {
            rotary_disabled,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_set_post_grbl(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_set_post",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_post: Value = run_cli_json(
            &[
                "setup", "set-post", &p, "--setup", "0", "--post", "grbl", "--json",
            ],
            "setup set-post grbl (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 setup set-post")?;
        let ok = j_post["post_profile"].as_str() == Some("grbl")
            && after
                .setups
                .first()
                .is_some_and(|s| s.post_profile == "grbl");
        *project = after;
        Ok(CliR2RotaryBodiesPart {
            set_post_human_and_json_ok: ok,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_restrict_target_bodies(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_tb_set",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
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
            "setup set-target-bodies 0",
        )?;
        let after = reload_project(&proj_path, "after r2 set-target-bodies 0")?;
        let target_bodies_restricted_to_0 = is_human_text(&h_tb1.stdout)
            && after
                .setups
                .first()
                .is_some_and(|s| s.target_bodies == vec![chip_cad::BodyId(0)]);
        *project = after;
        Ok(CliR2RotaryBodiesPart {
            target_bodies_restricted_to_0,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_clear_target_bodies(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_tb_clr",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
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
        let after = reload_project(&proj_path, "after r2 set-target-bodies all")?;
        let target_bodies_empty = j_tb2["target_bodies"]
            .as_array()
            .is_some_and(|a| a.is_empty())
            && after
                .setups
                .first()
                .is_some_and(|s| s.target_bodies.is_empty());
        *project = after;
        Ok(CliR2RotaryBodiesPart {
            target_bodies_empty,
            ..Default::default()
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

        let (rec, after) = match scope {
            CliTransformScope::ProjectModel => transform_project_model(&p, &mid, &proj_path)?,
            CliTransformScope::SetupPose => transform_setup_pose(&p, &proj_path)?,
            CliTransformScope::PartPlacement => {
                let ids = inspect_cad_entities(project, &dir)?;
                transform_part_placement(&p, &mid, ids.top_plane_face, &proj_path)?
            }
        };
        *project = after;
        Ok(rec)
    }

    pub(super) fn r2_transform_reject_non_rigid(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_xform_inv",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        run_reject_batch(&[
            (
                "non-rigid scale on --setup",
                &["transform-model", &p, "--setup", "0", "--scale", "2.0"],
            ),
            (
                "mirror-x on --setup",
                &["transform-model", &p, "--setup", "0", "--mirror-x"],
            ),
        ])
    }
}
