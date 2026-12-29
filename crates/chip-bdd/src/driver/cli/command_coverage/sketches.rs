//! Focused CLI driver helpers for `sketch` subcommands (`cli_sketch_and_tool_commands.feature`).

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver,
            command_coverage::{
                expect_cli_err, inspect_cad_entities, is_human_text, run_reject_batch,
            },
            reload_project, run_cli, run_cli_json, run_cli_ok,
        },
        cli_command_coverage_types::{
            CliR2RejectBatchOutcome, CliR2SketchEditOutcome, CliR2SketchExtractOutcome,
            CliR2SketchMisalignedOutcome, CliR2SketchPrimitivesOutcome,
        },
    },
    registry::StepError,
};

impl CliDriver {
    pub(super) fn r2_sketch_create_setup_xy(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchPrimitivesOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_create",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let _create = run_cli_ok(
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
                "--cut-depth",
                "5.0",
            ],
            "sketch create setup-xy",
        )?;
        *project = reload_project(&proj_path, "after r2 sketch create")?;

        Ok(CliR2SketchPrimitivesOutcome {
            sketch_id: "sk_xy_main".to_string(),
            entity_count: 0,
            region_count: 0,
            hole_count: 0,
            json_valid: true,
        })
    }

    pub(super) fn r2_sketch_author_primitives(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchPrimitivesOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_prim",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let _rect = run_cli_ok(
            &[
                "sketch",
                "add-rect",
                &p,
                "--sketch",
                "sk_xy_main",
                "--id",
                "e_rect_c",
                "--width",
                "36",
                "--height",
                "24",
            ],
            "sketch add-rect",
        )?;
        let _circle = run_cli_ok(
            &[
                "sketch",
                "add-circle",
                &p,
                "--sketch",
                "sk_xy_main",
                "--id",
                "e_circle_1",
                "--x",
                "8",
                "--y",
                "0",
                "--diameter",
                "6",
            ],
            "sketch add-circle",
        )?;
        let _bolts = run_cli_ok(
            &[
                "sketch",
                "add-bolt-circle",
                &p,
                "--sketch",
                "sk_xy_main",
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
            ],
            "sketch add-bolt-circle",
        )?;
        let insp: Value = run_cli_json(
            &["sketch", "inspect", &p, "--sketch", "sk_xy_main", "--json"],
            "sketch inspect (json)",
        )?;
        *project = reload_project(&proj_path, "after r2 sketch primitives")?;

        Ok(CliR2SketchPrimitivesOutcome {
            sketch_id: insp["id"].as_str().unwrap_or_default().to_string(),
            entity_count: insp["entity_count"].as_u64().unwrap_or(0) as usize,
            region_count: insp["region_count"].as_u64().unwrap_or(0) as usize,
            hole_count: insp["hole_count"].as_u64().unwrap_or(0) as usize,
            json_valid: insp["id"].as_str() == Some("sk_xy_main"),
        })
    }

    pub(super) fn r2_sketch_move_entity(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchEditOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_move",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_move: Value = run_cli_json(
            &[
                "sketch",
                "move-entity",
                &p,
                "--sketch",
                "sk_edit",
                "--entity",
                "e_rect_1",
                "--dx",
                "2.5",
                "--dy",
                "-1.0",
                "--json",
            ],
            "sketch move-entity (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 sketch move")?;
        let position_updated = after
            .sketches
            .iter()
            .find(|s| s.id == "sk_edit")
            .and_then(|s| s.entities.iter().find(|e| e.id == "e_rect_1"))
            .is_some_and(|e| match &e.entity {
                chip_sketch::SketchEntity::Rectangle { x, y, .. } => {
                    (x.value_mm - 2.5).abs() < 1e-6 && (y.value_mm + 1.0).abs() < 1e-6
                }
                _ => false,
            });
        *project = after;
        Ok(CliR2SketchEditOutcome {
            moved_entity_id: j_move["entity_id"].as_str().unwrap_or_default().to_string(),
            position_updated,
            ..Default::default()
        })
    }

    pub(super) fn r2_sketch_set_construction(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchEditOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_con",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_con: Value = run_cli_json(
            &[
                "sketch",
                "set-construction",
                &p,
                "--sketch",
                "sk_edit",
                "--entity",
                "e_rect_1",
                "--value",
                "true",
                "--json",
            ],
            "sketch set-construction (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 sketch set-construction")?;
        let persisted = after
            .sketches
            .iter()
            .find(|s| s.id == "sk_edit")
            .and_then(|s| s.entities.iter().find(|e| e.id == "e_rect_1"))
            .is_some_and(|e| e.is_construction);
        *project = after;
        Ok(CliR2SketchEditOutcome {
            construction_toggled: j_con["is_construction"].as_bool() == Some(true) && persisted,
            ..Default::default()
        })
    }

    pub(super) fn r2_sketch_remove_entity(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchEditOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_rm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_rm: Value = run_cli_json(
            &[
                "sketch",
                "remove-entity",
                &p,
                "--sketch",
                "sk_edit",
                "--entity",
                "e_rect_1",
                "--json",
            ],
            "sketch remove-entity (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 sketch remove-entity")?;
        let entity_absent = after
            .sketches
            .iter()
            .find(|s| s.id == "sk_edit")
            .is_some_and(|s| s.entities.iter().all(|e| e.id != "e_rect_1"));
        *project = after;
        Ok(CliR2SketchEditOutcome {
            removed_entity_id: j_rm["removed_entity_id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            entity_absent,
            ..Default::default()
        })
    }

    pub(super) fn r2_sketch_extract_aligned(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchExtractOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_ext",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let _create = run_cli_ok(
            &[
                "sketch",
                "create",
                &p,
                "--name",
                "Aligned Sketch",
                "--id",
                "sk_aligned",
                "--setup",
                "0",
                "--cut-depth",
                "4.0",
            ],
            "sketch create aligned",
        )?;
        let _add = run_cli_ok(
            &[
                "sketch",
                "add-rect",
                &p,
                "--sketch",
                "sk_aligned",
                "--width",
                "30",
                "--height",
                "20",
            ],
            "sketch add-rect aligned",
        )?;
        let h_ext = run_cli_ok(
            &[
                "sketch",
                "extract-features",
                &p,
                "--sketch",
                "sk_aligned",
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
                "sk_aligned",
                "--setup",
                "0",
                "--json",
            ],
            "sketch extract-features (json)",
        )?;
        *project = reload_project(&proj_path, "after r2 sketch extract")?;

        Ok(CliR2SketchExtractOutcome {
            aligned: j_ext["aligned"].as_bool() == Some(true),
            extracted_feature_count: j_ext["feature_count"].as_u64().unwrap_or(0) as usize,
            human_output_non_empty: is_human_text(&h_ext.stdout),
        })
    }

    pub(super) fn r2_sketch_reject_invalid_params(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_inv",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let _base = run_cli_ok(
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
            "sketch create base for invalid tests",
        )?;
        run_reject_batch(&[
            (
                "polygon sides < 3",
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
                "bolt-circle count 0",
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
                "missing sketch inspect",
                &["sketch", "inspect", &p, "--sketch", "no_such_sk"],
            ),
        ])
    }

    pub(super) fn r2_sketch_reject_misaligned(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SketchMisalignedOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sk_mis",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let ids = inspect_cad_entities(project, &dir)?;
        let side_fid_s = ids.side_plane_face.to_string();

        let _create = run_cli_ok(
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
        let _add = run_cli_ok(
            &[
                "sketch", "add-rect", &p, "--sketch", "sk_side", "--width", "10", "--height", "8",
            ],
            "sketch add-rect side face",
        )?;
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
        let val: Value = serde_json::from_str(&mis_json.stdout).map_err(|e| {
            StepError::Assertion(format!(
                "misaligned extract-features --json parse error: {e}\nstdout={}",
                mis_json.stdout
            ))
        })?;
        let human_failed = expect_cli_err(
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

        Ok(CliR2SketchMisalignedOutcome {
            exited_nonzero: !mis_json.success(),
            aligned_flag: val["aligned"].as_bool(),
            error_kind: val["error_kind"].as_str().unwrap_or_default().to_string(),
            human_failed,
        })
    }
}
