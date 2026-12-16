//! `p45-r2` CLI driver implementations for `posts`, `machines`, `generate`, `inspect`, `measure`,
//! `advisor`, `reach`, and `verify-gcode` subcommands
//! (`cli_project_pipeline_and_profiles.feature` Scenarios 10–11).

use std::collections::BTreeMap;

use chip_cad::{SurfaceKind, encode_binary_stl};
use chip_math::DVec3;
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
            CliR2PipelineAdvisorReachVerifyPart, CliR2PipelineGenInspectPart,
            CliR2ProfileDomainRecord,
        },
    },
    registry::StepError,
    steps::params::CliProfileDomain,
};

fn tiny_mesh_stl() -> Vec<u8> {
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(0.0, 0.0, 0.0), p(20.0, 15.0, 0.0), p(20.0, 0.0, 0.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 15.0, 0.0), p(20.0, 15.0, 0.0)],
        [p(0.0, 0.0, 8.0), p(20.0, 0.0, 8.0), p(20.0, 15.0, 8.0)],
        [p(0.0, 0.0, 8.0), p(20.0, 15.0, 8.0), p(0.0, 15.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(20.0, 0.0, 0.0), p(20.0, 0.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(20.0, 0.0, 8.0), p(0.0, 0.0, 8.0)],
        [p(0.0, 15.0, 0.0), p(20.0, 15.0, 8.0), p(20.0, 15.0, 0.0)],
        [p(0.0, 15.0, 0.0), p(0.0, 15.0, 8.0), p(20.0, 15.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 0.0, 8.0), p(0.0, 15.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 15.0, 8.0), p(0.0, 15.0, 0.0)],
        [p(20.0, 0.0, 0.0), p(20.0, 15.0, 8.0), p(20.0, 0.0, 8.0)],
        [p(20.0, 0.0, 0.0), p(20.0, 15.0, 0.0), p(20.0, 15.0, 8.0)],
    ];
    encode_binary_stl("r2_inspect_mesh", &tris)
}

impl CliDriver {
    pub(super) fn r2_profile_manage(
        &mut self,
        domain: CliProfileDomain,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ProfileDomainRecord, StepError> {
        let (dir, _proj_path) = self.write_project_and_models(
            "bdd_r2_profiles",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();

        match domain {
            CliProfileDomain::PostProcessor => {
                // list-posts alias + posts list/inspect (human + json, including 4-axis post)
                let h_alias = run_cli_ok(&["list-posts"], "list-posts alias")?;
                let h_list = run_cli_ok(
                    &["posts", "list", "--config-dir", &cfg],
                    "posts list (human)",
                )?;
                let j_list: Value = run_cli_json(
                    &["posts", "list", "--config-dir", &cfg, "--json"],
                    "posts list (json)",
                )?;
                let h_insp_4ax = run_cli_ok(
                    &["posts", "inspect", "grblhal_4axis", "--config-dir", &cfg],
                    "posts inspect 4-axis (human)",
                )?;

                // clone (human + json)
                let h_clone = run_cli_ok(
                    &[
                        "posts",
                        "clone",
                        "grbl",
                        "my_r2_post",
                        "--name",
                        "My R2 GRBL",
                        "--config-dir",
                        &cfg,
                    ],
                    "posts clone (human)",
                )?;
                let j_clone: Value = run_cli_json(
                    &[
                        "posts",
                        "clone",
                        "linuxcnc",
                        "my_r2_post_j",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "posts clone (json)",
                )?;

                // export (human + json)
                let exp1 = dir.join("my_r2_post.post.toml");
                let exp2 = dir.join("my_r2_post_j.post.toml");
                let e1_s = exp1.to_string_lossy().into_owned();
                let e2_s = exp2.to_string_lossy().into_owned();
                let h_exp = run_cli_ok(
                    &[
                        "posts",
                        "export",
                        "my_r2_post",
                        "-o",
                        &e1_s,
                        "--config-dir",
                        &cfg,
                    ],
                    "posts export (human)",
                )?;
                let j_exp: Value = run_cli_json(
                    &[
                        "posts",
                        "export",
                        "my_r2_post_j",
                        "-o",
                        &e2_s,
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "posts export (json)",
                )?;

                // inspect explicit .post.toml file path
                let _h_insp_file =
                    run_cli_ok(&["posts", "inspect", &e1_s], "posts inspect file path")?;

                // edit every single flag on my_r2_post (human + json)
                let h_edit = run_cli_ok(
                    &[
                        "posts",
                        "edit",
                        "my_r2_post",
                        "--from-file",
                        &e1_s,
                        "--name",
                        "Edited R2 Post",
                        "--description",
                        "Custom dialect",
                        "--extension",
                        ".ngc",
                        "--units",
                        "in",
                        "--coord-decimals",
                        "4",
                        "--feed-decimals",
                        "1",
                        "--comment-style",
                        "semicolon",
                        "--arc-mode",
                        "absolute_ijk",
                        "--tool-change-mode",
                        "split_files_by_tool",
                        "--expand-drill-cycles",
                        "true",
                        "--rapid-rate",
                        "4500",
                        "--accel",
                        "400",
                        "--tool-change-time",
                        "12",
                        "--max-line-length",
                        "80",
                        "--config-dir",
                        &cfg,
                    ],
                    "posts edit all flags (human)",
                )?;
                let j_edit: Value = run_cli_json(
                    &[
                        "posts",
                        "edit",
                        "my_r2_post",
                        "--units",
                        "mm",
                        "--comment-style",
                        "parentheses",
                        "--arc-mode",
                        "radius",
                        "--tool-change-mode",
                        "ignore_if_single_tool",
                        "--max-line-length",
                        "0",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "posts edit second round (json)",
                )?;
                let _h_edit3 = run_cli_ok(
                    &[
                        "posts",
                        "edit",
                        "my_r2_post",
                        "--arc-mode",
                        "incremental_ijk",
                        "--tool-change-mode",
                        "m6",
                        "--config-dir",
                        &cfg,
                    ],
                    "posts edit m6 + incremental_ijk",
                )?;

                // delete custom posts (human + json) then re-import (human + json)
                let h_del = run_cli_ok(
                    &["posts", "delete", "my_r2_post", "--config-dir", &cfg],
                    "posts delete (human)",
                )?;
                let j_del: Value = run_cli_json(
                    &[
                        "posts",
                        "delete",
                        "my_r2_post_j",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "posts delete (json)",
                )?;
                let h_imp = run_cli_ok(
                    &["posts", "import", &e1_s, "--config-dir", &cfg],
                    "posts import (human)",
                )?;
                let j_imp: Value = run_cli_json(
                    &["posts", "import", &e2_s, "--config-dir", &cfg, "--json"],
                    "posts import (json)",
                )?;

                // Built-in protection + invalid flag errors
                let bi_ed = expect_cli_err(
                    &[
                        "posts",
                        "edit",
                        "grbl",
                        "--name",
                        "Hacked",
                        "--config-dir",
                        &cfg,
                    ],
                    "posts edit builtin rejected",
                )?;
                let bi_del = expect_cli_err(
                    &["posts", "delete", "grbl", "--config-dir", &cfg],
                    "posts delete builtin rejected",
                )?;
                let bad_flags: &[(&str, &[&str])] = &[
                    (
                        "bad units",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--units",
                            "cubit",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad comment-style",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--comment-style",
                            "hash",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad arc-mode",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--arc-mode",
                            "spline",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad tc-mode",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--tool-change-mode",
                            "auto",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad rapid-rate",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--rapid-rate",
                            "0",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad accel",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--accel",
                            "-1",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad tc-time",
                        &[
                            "posts",
                            "edit",
                            "my_r2_post",
                            "--tool-change-time",
                            "-1",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                ];
                let mut inv = 0usize;
                for (lbl, argv) in bad_flags {
                    if expect_cli_err(argv, lbl)? {
                        inv += 1;
                    }
                }

                Ok(CliR2ProfileDomainRecord {
                    domain: domain.as_str().to_string(),
                    list_and_inspect_human_json_ok: is_human_text(&h_alias.stdout)
                        && is_human_text(&h_list.stdout)
                        && is_human_text(&h_insp_4ax.stdout)
                        && j_list.as_array().is_some_and(|a| !a.is_empty()),
                    cloned_ok: is_human_text(&h_clone.stdout)
                        && j_clone["action"].as_str() == Some("clone"),
                    edited_all_fields_ok: is_human_text(&h_edit.stdout)
                        && j_edit["action"].as_str() == Some("edit"),
                    exported_and_imported_ok: is_human_text(&h_exp.stdout)
                        && j_exp["action"].as_str() == Some("export")
                        && is_human_text(&h_imp.stdout)
                        && j_imp["action"].as_str() == Some("import"),
                    deleted_ok: is_human_text(&h_del.stdout)
                        && j_del["action"].as_str() == Some("delete"),
                    builtin_edit_and_delete_rejected: bi_ed && bi_del,
                    invalid_flag_inputs_rejected: inv,
                })
            }
            CliProfileDomain::MachineDefinition => {
                let h_list = run_cli_ok(
                    &["machines", "list", "--config-dir", &cfg],
                    "machines list (human)",
                )?;
                let j_list: Value = run_cli_json(
                    &["machines", "list", "--config-dir", &cfg, "--json"],
                    "machines list (json)",
                )?;
                let h_insp = run_cli_ok(
                    &["machines", "inspect", "carvera-air", "--config-dir", &cfg],
                    "machines inspect carvera-air (human)",
                )?;
                let j_insp: Value = run_cli_json(
                    &[
                        "machines",
                        "inspect",
                        "generic",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "machines inspect generic (json)",
                )?;

                let h_clone = run_cli_ok(
                    &[
                        "machines",
                        "clone",
                        "carvera-air",
                        "my-r2-mill",
                        "--name",
                        "My R2 Mill",
                        "--config-dir",
                        &cfg,
                    ],
                    "machines clone (human)",
                )?;
                let j_clone: Value = run_cli_json(
                    &[
                        "machines",
                        "clone",
                        "generic",
                        "my-r2-mill-j",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "machines clone (json)",
                )?;

                let exp1 = dir.join("my_r2_mill.machine.toml");
                let exp2 = dir.join("my_r2_mill_j.machine.toml");
                let e1_s = exp1.to_string_lossy().into_owned();
                let e2_s = exp2.to_string_lossy().into_owned();
                let h_exp = run_cli_ok(
                    &[
                        "machines",
                        "export",
                        "my-r2-mill",
                        "-o",
                        &e1_s,
                        "--config-dir",
                        &cfg,
                    ],
                    "machines export (human)",
                )?;
                let j_exp: Value = run_cli_json(
                    &[
                        "machines",
                        "export",
                        "my-r2-mill-j",
                        "-o",
                        &e2_s,
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "machines export (json)",
                )?;

                // Edit every single flag (human + json)
                let h_edit = run_cli_ok(
                    &[
                        "machines",
                        "edit",
                        "my-r2-mill",
                        "--from-file",
                        &e1_s,
                        "--name",
                        "Edited R2 Mill",
                        "--manufacturer",
                        "ShopWorks",
                        "--description",
                        "Custom tuned mill",
                        "--travel-x",
                        "320",
                        "--travel-y",
                        "220",
                        "--travel-z",
                        "120",
                        "--min-rpm",
                        "2000",
                        "--max-rpm",
                        "18000",
                        "--power-watts",
                        "800",
                        "--default-post",
                        "grbl",
                        "--max-rapid-xy",
                        "4000",
                        "--max-rapid-z",
                        "2000",
                        "--max-cut-xy",
                        "2500",
                        "--max-cut-z",
                        "1000",
                        "--accel",
                        "350",
                        "--config-dir",
                        &cfg,
                    ],
                    "machines edit all flags (human)",
                )?;
                let j_edit: Value = run_cli_json(
                    &[
                        "machines",
                        "edit",
                        "my-r2-mill",
                        "--travel-x",
                        "350",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "machines edit (json)",
                )?;

                // Delete (human + json) then re-import (human + json)
                let h_del = run_cli_ok(
                    &["machines", "delete", "my-r2-mill", "--config-dir", &cfg],
                    "machines delete (human)",
                )?;
                let j_del: Value = run_cli_json(
                    &[
                        "machines",
                        "delete",
                        "my-r2-mill-j",
                        "--config-dir",
                        &cfg,
                        "--json",
                    ],
                    "machines delete (json)",
                )?;
                let h_imp = run_cli_ok(
                    &[
                        "machines",
                        "import",
                        &e1_s,
                        "--id",
                        "my-r2-mill-imp",
                        "--config-dir",
                        &cfg,
                    ],
                    "machines import (human)",
                )?;
                let j_imp: Value = run_cli_json(
                    &["machines", "import", &e2_s, "--config-dir", &cfg, "--json"],
                    "machines import (json)",
                )?;

                let bi_ed = expect_cli_err(
                    &[
                        "machines",
                        "edit",
                        "generic",
                        "--name",
                        "Hacked",
                        "--config-dir",
                        &cfg,
                    ],
                    "machines edit builtin rejected",
                )?;
                let bi_del = expect_cli_err(
                    &["machines", "delete", "generic", "--config-dir", &cfg],
                    "machines delete builtin rejected",
                )?;
                let bad_flags: &[(&str, &[&str])] = &[
                    (
                        "bad travel-x",
                        &[
                            "machines",
                            "edit",
                            "my-r2-mill-imp",
                            "--travel-x",
                            "0",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad max-rpm",
                        &[
                            "machines",
                            "edit",
                            "my-r2-mill-imp",
                            "--max-rpm",
                            "-10",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad power",
                        &[
                            "machines",
                            "edit",
                            "my-r2-mill-imp",
                            "--power-watts",
                            "0",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                    (
                        "bad accel",
                        &[
                            "machines",
                            "edit",
                            "my-r2-mill-imp",
                            "--accel",
                            "0",
                            "--config-dir",
                            &cfg,
                        ],
                    ),
                ];
                let mut inv = 0usize;
                for (lbl, argv) in bad_flags {
                    if expect_cli_err(argv, lbl)? {
                        inv += 1;
                    }
                }

                Ok(CliR2ProfileDomainRecord {
                    domain: domain.as_str().to_string(),
                    list_and_inspect_human_json_ok: is_human_text(&h_list.stdout)
                        && is_human_text(&h_insp.stdout)
                        && j_list.as_array().is_some_and(|a| !a.is_empty())
                        && j_insp["id"].as_str() == Some("generic"),
                    cloned_ok: is_human_text(&h_clone.stdout)
                        && j_clone["action"].as_str() == Some("clone"),
                    edited_all_fields_ok: is_human_text(&h_edit.stdout)
                        && j_edit["action"].as_str() == Some("edit"),
                    exported_and_imported_ok: is_human_text(&h_exp.stdout)
                        && j_exp["action"].as_str() == Some("export")
                        && is_human_text(&h_imp.stdout)
                        && j_imp["action"].as_str() == Some("import"),
                    deleted_ok: is_human_text(&h_del.stdout)
                        && j_del["action"].as_str() == Some("delete"),
                    builtin_edit_and_delete_rejected: bi_ed && bi_del,
                    invalid_flag_inputs_rejected: inv,
                })
            }
        }
    }

    pub(super) fn r2_pipeline_gen_inspect(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PipelineGenInspectPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_gen_insp",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let op_id = project.setups[0]
            .operations
            .first()
            .map(|o| o.id.clone())
            .unwrap_or_else(|| "op_1".to_string());

        // Add a second suppressed operation so `generate` reports both ok and skipped/suppressed ops
        let _add2 = run_cli_ok(
            &[
                "op",
                "add",
                &p,
                "--setup",
                "0",
                "--strategy",
                "facing",
                "--id",
                "op_sup_r2",
            ],
            "add second op for suppress test",
        )?;
        let _sup2 = run_cli_ok(
            &["op", "suppress", &p, "--op", "op_sup_r2"],
            "suppress second op",
        )?;

        // Generate all (human -> prints [OK] and [SKIP] suppressed) + filtered with --emit-cl (json + human)
        let h_gen_all = run_cli_ok(&["generate", &p], "generate all with suppressed (human)")?;
        let cl_path = dir.join("cl_out").join("toolpaths.cl.json");
        let cl_s = cl_path.to_string_lossy().into_owned();
        let j_gen_filt: Value = run_cli_json(
            &[
                "generate",
                &p,
                "--setup",
                "0",
                "--op",
                &op_id,
                "--emit-cl",
                &cl_s,
                "--json",
            ],
            "generate filtered + emit-cl (json)",
        )?;
        let cl_text = std::fs::read_to_string(&cl_path)
            .map_err(|e| StepError::Assertion(format!("read emitted CL bundle: {e}")))?;
        let cl_val: Value = serde_json::from_str(&cl_text)
            .map_err(|e| StepError::Assertion(format!("parse emitted CL JSON: {e}")))?;

        // Generate error paths (emit_generate_error in both JSON & human)
        let missing_p = dir.join("nope.chip.toml").to_string_lossy().into_owned();
        let gen_errs: &[(&str, &[&str])] = &[
            ("missing project json", &["generate", &missing_p, "--json"]),
            ("missing project human", &["generate", &missing_p]),
            (
                "bad setup filter json",
                &["generate", &p, "--setup", "no_such_s", "--json"],
            ),
            (
                "bad op filter human",
                &["generate", &p, "--op", "no_such_op"],
            ),
        ];
        let mut gen_err_count = 0usize;
        for (lbl, argv) in gen_errs {
            if expect_cli_err(argv, lbl)? {
                gen_err_count += 1;
            }
        }

        // Inspect STEP (in + json), STL mesh (human + json), and SVG vector (human + json)
        let step_rel = project
            .primary_part_model()
            .map(|m| m.path.clone())
            .unwrap_or_else(|| "part.step".to_string());
        let step_s = dir.join(&step_rel).to_string_lossy().into_owned();
        let h_insp_in = run_cli_ok(
            &["inspect", &step_s, "--units", "in"],
            "inspect step --units in",
        )?;
        let j_insp_step: Value =
            run_cli_json(&["inspect", &step_s, "--json"], "inspect step --json")?;

        let mesh_path = TempWorkspacePool::write_file(&dir, "insp.stl", &tiny_mesh_stl())?;
        let mesh_s = mesh_path.to_string_lossy().into_owned();
        let h_insp_stl = run_cli_ok(
            &["inspect", &mesh_s, "--mesh-units", "mm"],
            "inspect stl (human)",
        )?;
        let j_insp_stl: Value =
            run_cli_json(&["inspect", &mesh_s, "--json"], "inspect stl (json)")?;

        let svg_bytes = b"<svg xmlns='http://www.w3.org/2000/svg' width='50mm' height='30mm' viewBox='0 0 50 30'><rect x='2' y='2' width='40' height='20'/><circle cx='22' cy='12' r='4'/></svg>";
        let svg_path = TempWorkspacePool::write_file(&dir, "insp.svg", svg_bytes)?;
        let svg_s = svg_path.to_string_lossy().into_owned();
        let h_insp_svg = run_cli_ok(&["inspect", &svg_s], "inspect svg (human)")?;
        let j_insp_svg: Value = run_cli_json(&["inspect", &svg_s, "--json"], "inspect svg (json)")?;

        // Measure faces & inch units on project & STEP
        let primary = project
            .primary_part_model()
            .ok_or_else(|| StepError::Execution("missing primary model".to_string()))?;
        let cad = chip_project::load_model_entry_cad_doc_from_project(Some(&dir), primary)
            .map_err(|e| StepError::Execution(format!("load CAD for measure: {e}")))?;
        let planes: Vec<u32> = cad
            .faces
            .iter()
            .filter(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
            .map(|f| f.id.0)
            .collect();
        let mut measure_ok = false;
        if planes.len() >= 2 {
            let pair = format!("{},{}", planes[0], planes[1]);
            let hm_f = run_cli_ok(
                &[
                    "measure", &p, "--setup", "0", "--faces", &pair, "--units", "in",
                ],
                "measure project --faces --units in (human)",
            )?;
            let jm_f: Value = run_cli_json(
                &["measure", &p, "--setup", "0", "--faces", &pair, "--json"],
                "measure project --faces (json)",
            )?;
            measure_ok = is_human_text(&hm_f.stdout) && jm_f["measurement"].is_object();
        }
        let _bad_units = expect_cli_err(
            &["measure", &step_s, "--entities", "--units", "furlong"],
            "measure bad units",
        )?;

        let after = reload_project(&proj_path, "after r2 gen/inspect")?;
        *project = after;

        Ok(CliR2PipelineGenInspectPart {
            filtered_generate_passed: j_gen_filt["passed"].as_bool() == Some(true),
            emitted_cl_bundle_valid: cl_val["schema_version"].as_u64() == Some(1)
                && cl_val["operations"]
                    .as_object()
                    .is_some_and(|m| !m.is_empty()),
            suppressed_op_reported: h_gen_all.stdout.contains("suppressed")
                || h_gen_all.stdout.contains("SKIP"),
            generate_filter_errors_rejected: gen_err_count,
            inspect_step_mesh_vector_ok: is_human_text(&h_insp_in.stdout)
                && j_insp_step["kind"].as_str() == Some("step")
                && is_human_text(&h_insp_stl.stdout)
                && j_insp_stl["kind"].as_str() == Some("mesh")
                && is_human_text(&h_insp_svg.stdout)
                && j_insp_svg["kind"].as_str() == Some("vector_2d"),
            measure_faces_and_units_ok: measure_ok,
        })
    }

    pub(super) fn r2_pipeline_advisor_reach_verify(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PipelineAdvisorReachVerifyPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_adv_reach_vg",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let op_id = project.setups[0]
            .operations
            .first()
            .map(|o| o.id.clone())
            .unwrap_or_else(|| "op_1".to_string());
        let tool_id = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .unwrap_or_else(|| "T1".to_string());

        // Make cutting parameters deliberately aggressive (exceeding carvera-air RPM/spindle power) so advisor flags Critical and fixes it!
        let _agg = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--op",
                &op_id,
                "--rpm",
                "45000",
                "--feed",
                "6000",
                "--stepdown",
                "10",
            ],
            "make op aggressive for advisor",
        )?;

        // advisor check --strict on aggressive op (both human and json should fail!)
        let adv_strict_h = run_cli(&[
            "advisor",
            "check",
            &p,
            "--machine",
            "carvera-air",
            "--setup",
            "0",
            "--op",
            &op_id,
            "--strict",
        ]);
        let adv_strict_j = run_cli(&[
            "advisor",
            "check",
            &p,
            "--machine",
            "carvera-air",
            "--strict",
            "--json",
        ]);
        let adv_strict_failed = !adv_strict_h.success()
            && !adv_strict_j.success()
            && is_human_text(&adv_strict_h.stdout);

        // advisor fix --all (human to copy 1, json to copy 2)
        let fix_out_h = dir.join("fixed_h.chip.toml");
        let fix_out_j = dir.join("fixed_j.chip.toml");
        let foh_s = fix_out_h.to_string_lossy().into_owned();
        let foj_s = fix_out_j.to_string_lossy().into_owned();
        let h_fix = run_cli_ok(
            &[
                "advisor",
                "fix",
                &p,
                "--machine",
                "carvera-air",
                "--setup",
                "0",
                "--op",
                &op_id,
                "--all",
                "-o",
                &foh_s,
            ],
            "advisor fix (human)",
        )?;
        let j_fix: Value = run_cli_json(
            &[
                "advisor",
                "fix",
                &p,
                "--machine",
                "carvera-air",
                "--all",
                "-o",
                &foj_s,
                "--json",
            ],
            "advisor fix (json)",
        )?;
        let applied_count = j_fix["applied_count"].as_u64().unwrap_or(0) as usize;

        // reach: add an oversized large-diameter short-flute tool so reach reports real issues in human & json!
        let _big_t = run_cli_ok(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "flat",
                "--id",
                "t_huge_short",
                "--diameter",
                "25",
                "--flute-length",
                "4",
                "--overall-length",
                "30",
                "--stickout",
                "6",
            ],
            "add oversized short tool for reach",
        )?;
        let h_reach_t = run_cli_ok(
            &["reach", &p, "--setup", "0", "--tool", "t_huge_short"],
            "reach --tool (human)",
        )?;
        let j_reach_op: Value = run_cli_json(
            &["reach", &p, "--setup", "0", "--op", &op_id, "--json"],
            "reach --op (json)",
        )?;
        let h_reach_def = run_cli_ok(&["reach", &p], "reach default tool (human)")?;
        let _h_reach_tnum = run_cli_ok(
            &["reach", &p, "--tool", &tool_id],
            "reach --tool project tool",
        )?;

        // verify-gcode: box, bounds, cyl (x/y/z), tool specs (ball/drill/chamfer + kv attrs), tool-library (.toml + .json), human warnings & errors
        let valid_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z15\nG0 X-15 Y0 Z5\nG1 Z-1 F300\nG1 X15 Y0 F900\nG0 Z15\nM5\nM30\n";
        let rotary_warn_nc = "G21 G90 G17\nT99 M6\nS12000 M3\nG0 X0 Y0 Z25 A0\nG1 Z18 F300\nG1 X10 A90 F600\nG0 Z25\nM5\nM30\n";
        let crash_nc =
            "G21 G90 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z10\nG0 X0 Y0 Z-4\nG0 Z10\nM5\nM30\n";

        let nc_valid = TempWorkspacePool::write_file(&dir, "vg_valid.nc", valid_nc.as_bytes())?;
        let nc_rot = TempWorkspacePool::write_file(&dir, "vg_rot.nc", rotary_warn_nc.as_bytes())?;
        let nc_crash = TempWorkspacePool::write_file(&dir, "vg_crash.nc", crash_nc.as_bytes())?;
        let ncv_s = nc_valid.to_string_lossy().into_owned();
        let ncr_s = nc_rot.to_string_lossy().into_owned();
        let ncc_s = nc_crash.to_string_lossy().into_owned();

        // Save a TOML tool library + Fusion JSON library for --tool-library
        let lib_path = dir.join("vg.tools.toml");
        let lib = chip_tools::ToolLibrary {
            name: "VG Lib".to_string(),
            tools: project.tools.clone(),
            ..Default::default()
        };
        lib.save_to_path(&lib_path)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let lib_s = lib_path.to_string_lossy().into_owned();
        let fusion_lib_json = r#"{"data":[{"description":"Fusion 6mm Flat","type":"flat end mill","unit":"millimeters","geometry":{"DC":6.0,"LCF":18.0,"OAL":55.0,"LB":24.0,"SFDM":6.0,"NOF":3},"post-process":{"number":1}}]}"#;
        let fusion_lib_path =
            TempWorkspacePool::write_file(&dir, "vg_fusion.json", fusion_lib_json.as_bytes())?;
        let fusion_lib_s = fusion_lib_path.to_string_lossy().into_owned();
        let parse_warn_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z15\nG2 X10 Y0 Z15\nG1 Z-1 F300\nG0 Z15\nM5\nM30\n";
        let nc_parse_warn =
            TempWorkspacePool::write_file(&dir, "vg_pwarn.nc", parse_warn_nc.as_bytes())?;
        let ncpw_s = nc_parse_warn.to_string_lossy().into_owned();

        let _h_vg_fusion = run_cli_ok(
            &[
                "verify-gcode",
                &ncv_s,
                "--stock-box",
                "60,60,15,0",
                "--tool-library",
                &fusion_lib_s,
                "--backend",
                "cpu",
            ],
            "verify-gcode with Fusion .json --tool-library (human)",
        )?;
        let _vg_pwarn_out = run_cli(&[
            "verify-gcode",
            &ncpw_s,
            "--stock-box",
            "60,60,15,0",
            "--tool",
            "T1=flat:6",
            "--backend",
            "cpu",
        ]);

        let stl_export = dir.join("vg_out.stl").to_string_lossy().into_owned();
        let h_vg_box = run_cli_ok(
            &[
                "verify-gcode",
                &ncv_s,
                "--stock-box",
                "60,60,15,0",
                "--tool",
                "T1=ball:6:flute=15:stickout=25:shank=6:cr=0.5:name=Ball6",
                "--tool",
                "T2=drill:5",
                "--tool",
                "T3=chamfer:6",
                "--tool-library",
                &lib_s,
                "--machine",
                "generic",
                "--gouge-tol",
                "0.1",
                "--rapid-tol",
                "0.1",
                "--export-stock-stl",
                &stl_export,
                "--backend",
                "cpu",
            ],
            "verify-gcode stock-box + tool specs + stl (human)",
        )?;
        let j_vg_bounds: Value = run_cli_json(
            &[
                "verify-gcode",
                &ncv_s,
                "--stock-bounds",
                "-30,-30,-15,30,30,0",
                "--tool",
                "T1=flat:6",
                "--backend",
                "cpu",
                "--json",
            ],
            "verify-gcode stock-bounds (json)",
        )?;
        let h_vg_cyl = run_cli_ok(
            &[
                "verify-gcode",
                &ncr_s,
                "--stock-cyl",
                "40,80,x",
                "--backend",
                "cpu",
            ],
            "verify-gcode stock-cyl + rotary + fallback warning (human)",
        )?;
        let vg_crash_h = run_cli(&[
            "verify-gcode",
            &ncc_s,
            "--stock-box",
            "40,40,10,0",
            "--tool",
            "T1=flat:6",
            "--strict",
            "--backend",
            "cpu",
        ]);
        let crash_human_failed = !vg_crash_h.success() && is_human_text(&vg_crash_h.stdout);

        // Negative validation error paths across advisor, reach, verify-gcode
        let errs: &[(&str, &[&str])] = &[
            (
                "advisor bad setup filter",
                &["advisor", "check", &p, "--setup", "no_such_s"],
            ),
            (
                "advisor bad op filter",
                &["advisor", "check", &p, "--op", "no_such_op"],
            ),
            (
                "reach bad setup filter",
                &["reach", &p, "--setup", "no_such_s"],
            ),
            (
                "reach bad tool filter",
                &["reach", &p, "--tool", "no_such_t"],
            ),
            ("reach bad op filter", &["reach", &p, "--op", "no_such_op"]),
            (
                "vg bad stock-box",
                &["verify-gcode", &ncv_s, "--stock-box", "10,20"],
            ),
            (
                "vg bad stock-bounds",
                &["verify-gcode", &ncv_s, "--stock-bounds", "0,0,0"],
            ),
            (
                "vg bad stock-cyl axis",
                &["verify-gcode", &ncv_s, "--stock-cyl", "40,80,w"],
            ),
            (
                "vg bad tool attr",
                &["verify-gcode", &ncv_s, "--tool", "T1=flat:6,bogus=1"],
            ),
            (
                "vg bad gouge-tol",
                &["verify-gcode", &ncv_s, "--gouge-tol", "0"],
            ),
            (
                "vg bad rapid-tol",
                &["verify-gcode", &ncv_s, "--rapid-tol", "-1"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 advisor/reach/vg")?;
        *project = after;

        Ok(CliR2PipelineAdvisorReachVerifyPart {
            advisor_check_strict_failed_on_aggressive: adv_strict_failed,
            advisor_fix_applied_count: applied_count,
            advisor_fix_human_and_json_ok: is_human_text(&h_fix.stdout)
                && j_fix["applied_count"].is_u64(),
            reach_tool_op_default_ok: h_reach_t.success()
                && h_reach_def.success()
                && j_reach_op["tool_diameter_mm"]
                    .as_f64()
                    .is_some_and(|d| d > 0.0),
            reach_human_and_json_ok: is_human_text(&h_reach_t.stdout)
                && is_human_text(&h_reach_def.stdout)
                && j_reach_op["setup_id"].is_string(),
            verify_gcode_box_bounds_cyl_ok: h_vg_box.success()
                && j_vg_bounds["passed"].as_bool() == Some(true)
                && h_vg_cyl.success(),
            verify_gcode_tool_specs_and_lib_ok: h_vg_box
                .stdout
                .contains("Exported final stock STL"),
            verify_gcode_human_warnings_and_errors_ok: is_human_text(&h_vg_cyl.stdout)
                && crash_human_failed,
            invalid_pipeline_inputs_rejected: rejected,
        })
    }
}
