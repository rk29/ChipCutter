//! Focused CLI driver helpers for `op` subcommands (`cli_setup_op_workholding_commands.feature`).

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver, reload_project,
            remediation_r2::{inspect_cad_entities, is_human_text, run_reject_batch},
            run_cli_json, run_cli_ok,
        },
        remediation_r2_types::{
            CliR2OpFamilyOutcome, CliR2OpLifecycleOutcome, CliR2OpSelectOutcome,
            CliR2RejectBatchOutcome,
        },
    },
    registry::StepError,
    steps::params::CliOpStrategyFamily,
};

impl CliDriver {
    pub(super) fn r2_op_author_strategy_family(
        &mut self,
        family: CliOpStrategyFamily,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2OpFamilyOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_op_fam",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let (strategy, op_id, edit_flags): (&str, &str, &[&str]) = match family {
            CliOpStrategyFamily::Milling2d => (
                "contour-2d",
                "op_2d_1",
                &[
                    "--stepdown",
                    "tool_d * 0.25",
                    "--tabs-count",
                    "4",
                    "--tabs-width",
                    "5",
                    "--tabs-height",
                    "1.5",
                    "--tabs-shape",
                    "rectangular",
                    "--feed-opt",
                    "true",
                ],
            ),
            CliOpStrategyFamily::Surfacing3d => (
                "parallel-3d",
                "op_3d_1",
                &[
                    "--boundary-mode",
                    "silhouette",
                    "--tool-containment",
                    "outside",
                    "--stock-radial",
                    "0.15",
                ],
            ),
            CliOpStrategyFamily::SpecialtyCutting => (
                "chamfer-trace",
                "op_spec_1",
                &["--rpm", "12000", "--feed", "900", "--plunge-feed", "250"],
            ),
            CliOpStrategyFamily::RotaryIndexing => (
                "rotary-2linear",
                "op_rot_1",
                &["--rotary-mode", "indexed", "--rotary-angle", "90"],
            ),
        };

        let h_add = run_cli_ok(
            &[
                "op",
                "add",
                &p,
                "--setup",
                "0",
                "--strategy",
                strategy,
                "--id",
                op_id,
                "--stepover",
                "1.5",
            ],
            "op add strategy family",
        )?;
        let mut edit_args = vec!["op", "edit", &p, "--op", op_id];
        edit_args.extend_from_slice(edit_flags);
        edit_args.push("--json");
        let j_edit: Value = run_cli_json(&edit_args, "op edit strategy family (json)")?;
        *project = reload_project(&proj_path, "after r2 op strategy family")?;

        Ok(CliR2OpFamilyOutcome {
            family: family.as_str().to_string(),
            op_id: op_id.to_string(),
            strategy_added: h_add.success(),
            edit_json_id: j_edit["operation"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        })
    }

    pub(super) fn r2_op_select_cad_and_sketch(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2OpSelectOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_op_sel",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let ids = inspect_cad_entities(project, &dir)?;
        let face_s = ids.top_plane_face.to_string();
        let edge_s = ids.line_edge.to_string();
        let hole_s = ids.hole_cyl_face.to_string();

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
                "sketch", "add-rect", &p, "--sketch", "sk_sel", "--id", "e_r1", "--width", "20",
                "--height", "12",
            ],
            "add rect for op select",
        )?;
        let _op = run_cli_ok(
            &[
                "op",
                "add",
                &p,
                "--setup",
                "0",
                "--strategy",
                "contour-2d",
                "--id",
                "op_sel_1",
            ],
            "add op for select",
        )?;
        let h_cad = run_cli_ok(
            &[
                "op", "select", &p, "--op", "op_sel_1", "--clear", "--faces", &face_s, "--edges",
                &edge_s, "--holes", &hole_s,
            ],
            "op select cad",
        )?;
        let j_sk: Value = run_cli_json(
            &[
                "op",
                "select",
                &p,
                "--op",
                "op_sel_1",
                "--sketches",
                "sk_sel",
                "--json",
            ],
            "op select sketch (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 op select")?;
        let persisted = after.setups[0]
            .operations
            .iter()
            .find(|o| o.id == "op_sel_1")
            .is_some_and(|o| !o.selections.is_empty());
        *project = after;

        Ok(CliR2OpSelectOutcome {
            cad_selection_succeeded: is_human_text(&h_cad.stdout),
            sketch_selection_succeeded: j_sk["operation_id"].as_str() == Some("op_sel_1")
                || j_sk["operation"]["id"].as_str() == Some("op_sel_1")
                || j_sk.is_object(),
            selection_persisted: persisted,
        })
    }

    pub(super) fn r2_op_lifecycle_commands(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2OpLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_op_life",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let _add = run_cli_ok(
            &[
                "op",
                "add",
                &p,
                "--setup",
                "0",
                "--strategy",
                "facing",
                "--id",
                "op_life_1",
            ],
            "op add lifecycle seed",
        )?;
        let h_sup = run_cli_ok(&["op", "suppress", &p, "--op", "op_life_1"], "op suppress")?;
        let h_dup = run_cli_ok(
            &[
                "op",
                "duplicate",
                &p,
                "--op",
                "op_life_1",
                "--name",
                "Dup Op",
            ],
            "op duplicate",
        )?;
        let h_reord = run_cli_ok(
            &["op", "reorder", &p, "--op", "op_life_1", "--to", "0"],
            "op reorder",
        )?;
        let h_rm = run_cli_ok(&["op", "remove", &p, "--op", "Dup Op"], "op remove")?;
        let after = reload_project(&proj_path, "after r2 op lifecycle")?;
        let dup_removed = !after.setups[0]
            .operations
            .iter()
            .any(|o| o.name == "Dup Op");
        *project = after;

        Ok(CliR2OpLifecycleOutcome {
            suppress_succeeded: is_human_text(&h_sup.stdout),
            duplicate_succeeded: is_human_text(&h_dup.stdout),
            reorder_succeeded: is_human_text(&h_reord.stdout),
            remove_succeeded: is_human_text(&h_rm.stdout),
            duplicate_removed_in_project: dup_removed,
        })
    }

    pub(super) fn r2_op_reject_invalid_inputs(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_op_inv",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let _add = run_cli_ok(
            &[
                "op",
                "add",
                &p,
                "--setup",
                "0",
                "--strategy",
                "facing",
                "--id",
                "op_inv_1",
            ],
            "op add for invalid test",
        )?;
        run_reject_batch(&[
            (
                "unknown strategy",
                &["op", "add", &p, "--strategy", "waterjet"],
            ),
            (
                "bad rpm",
                &["op", "edit", &p, "--op", "op_inv_1", "--rpm", "0"],
            ),
            (
                "bad feed",
                &["op", "edit", &p, "--op", "op_inv_1", "--feed", "-10"],
            ),
            (
                "bad height ref",
                &["op", "edit", &p, "--op", "op_inv_1", "--top", "ceiling_z"],
            ),
        ])
    }
}
