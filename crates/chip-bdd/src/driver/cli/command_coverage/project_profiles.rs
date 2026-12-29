//! Focused single-action CLI driver helpers for `project`, `keepout`, `posts`, and `machines`
//! subcommands (`cli_project_pipeline_and_profiles.feature`).

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver,
            command_coverage::{expect_cli_err, is_human_text},
            reload_project, run_cli_json, run_cli_ok,
        },
        cli_command_coverage_types::{
            CliR2KeepoutLifecycleOutcome, CliR2MachineSwapOutcome,
            CliR2ProfileBuiltinRejectOutcome, CliR2ProfileRoundTripOutcome,
            CliR2ProjectLifecycleOutcome,
        },
    },
    registry::StepError,
    steps::params::CliProfileDomain,
};

fn profile_domain_params(
    domain: CliProfileDomain,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    match domain {
        CliProfileDomain::PostProcessor => (
            "posts",
            "grbl",
            "my_r2_post",
            "My R2 GRBL",
            "my_r2_post.post.toml",
        ),
        CliProfileDomain::MachineDefinition => (
            "machines",
            "carvera-air",
            "my-r2-mill",
            "My R2 Mill",
            "my_r2_mill.machine.toml",
        ),
    }
}

fn catalog_lists_profile(domain: CliProfileDomain, cfg: &str, id: &str) -> Result<bool, StepError> {
    let (subcmd, list_key) = match domain {
        CliProfileDomain::PostProcessor => ("posts", "posts"),
        CliProfileDomain::MachineDefinition => ("machines", "machines"),
    };
    let j: Value = run_cli_json(
        &[subcmd, "list", "--config-dir", cfg, "--json"],
        "profile list (json)",
    )?;
    let arr = j[list_key].as_array().or_else(|| j.as_array());
    Ok(arr.is_some_and(|items| items.iter().any(|p| p["id"].as_str() == Some(id))))
}

impl CliDriver {
    pub(super) fn r2_project_new_pure_2d(
        &mut self,
    ) -> Result<CliR2ProjectLifecycleOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_r2_proj_new")?;
        let new_2d = dir.join("new_2d.chip.toml").to_string_lossy().into_owned();
        let j_new: Value = run_cli_json(
            &[
                "project",
                "new",
                &new_2d,
                "--pure-2d",
                "--units",
                "in",
                "--stock-x",
                "200",
                "--stock-y",
                "150",
                "--stock-z",
                "12",
                "--json",
            ],
            "project new pure-2d (json)",
        )?;
        Ok(CliR2ProjectLifecycleOutcome {
            pure_2d: j_new["info"]["pure_2d"].as_bool() == Some(true),
            ..Default::default()
        })
    }

    pub(super) fn r2_project_set_properties_material(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ProjectLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_proj_props",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_props: Value = run_cli_json(
            &[
                "project",
                "set-properties",
                &p,
                "--name",
                "Renamed Job",
                "--units",
                "mm",
                "--material",
                "aluminum-6061-t6",
                "--json",
            ],
            "project set-properties (json)",
        )?;
        *project = reload_project(&proj_path, "after r2 project set-properties")?;
        Ok(CliR2ProjectLifecycleOutcome {
            material_id: j_props["info"]["workpiece_material_id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            ..Default::default()
        })
    }

    pub(super) fn r2_project_canonical_save(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ProjectLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_proj_save",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_save: Value =
            run_cli_json(&["project", "save", &p, "--json"], "project save (json)")?;
        *project = reload_project(&proj_path, "after r2 project save")?;
        Ok(CliR2ProjectLifecycleOutcome {
            schema_version: j_save["schema_version"].as_u64().unwrap_or(0),
            ..Default::default()
        })
    }

    pub(super) fn r2_project_machine_swap_dry_run(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2MachineSwapOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_proj_swap_dry",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let h_dry = run_cli_ok(
            &[
                "project",
                "swap-machine",
                &p,
                "--machine",
                "carvera-air",
                "--dry-run",
            ],
            "project swap-machine dry-run",
        )?;
        Ok(CliR2MachineSwapOutcome {
            dry_run_human_non_empty: is_human_text(&h_dry.stdout),
            ..Default::default()
        })
    }

    pub(super) fn r2_project_machine_swap_apply(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2MachineSwapOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_proj_swap_apply",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_apply: Value = run_cli_json(
            &[
                "project",
                "swap-machine",
                &p,
                "--machine",
                "generic",
                "--json",
            ],
            "project swap-machine apply (json)",
        )?;
        *project = reload_project(&proj_path, "after r2 machine swap")?;
        Ok(CliR2MachineSwapOutcome {
            target_machine_id: j_apply["target_machine_id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            ..Default::default()
        })
    }

    pub(super) fn r2_keepout_add_box(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2KeepoutLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_ko_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_add: Value = run_cli_json(
            &[
                "keepout",
                "add",
                &p,
                "--id",
                "ko_box_1",
                "--name",
                "Clamp Zone",
                "--box",
                "10,10,5,12,12,8",
                "--setup",
                "0",
                "--radial-clearance",
                "2.0",
                "--json",
            ],
            "keepout add (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 keepout add")?;
        let keepout_present = after.avoid_regions.iter().any(|r| r.id == "ko_box_1");
        *project = after;
        Ok(CliR2KeepoutLifecycleOutcome {
            created_keepout_id: j_add["keepout"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            keepout_present,
            ..Default::default()
        })
    }

    pub(super) fn r2_keepout_edit_clearance(
        &mut self,
        radial_clearance_mm: f64,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2KeepoutLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_ko_edit",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let clr_s = format!("{radial_clearance_mm:.3}");
        let _j_ed: Value = run_cli_json(
            &[
                "keepout",
                "edit",
                &p,
                "--id",
                "ko_box_1",
                "--radial-clearance",
                &clr_s,
                "--json",
            ],
            "keepout edit (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 keepout edit")?;
        let radial_clearance_mm = after
            .avoid_regions
            .iter()
            .find(|r| r.id == "ko_box_1")
            .and_then(|r| r.radial_clearance.as_ref())
            .map_or(0.0, |c| c.value_mm);
        *project = after;
        Ok(CliR2KeepoutLifecycleOutcome {
            radial_clearance_mm,
            ..Default::default()
        })
    }

    pub(super) fn r2_keepout_apply_to_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2KeepoutLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_ko_apply",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_app: Value = run_cli_json(
            &[
                "keepout",
                "apply-to-setup",
                &p,
                "--setup",
                "0",
                "--id",
                "ko_box_1",
                "--avoid-all-fixtures",
                "true",
                "--json",
            ],
            "keepout apply-to-setup (json)",
        )?;
        *project = reload_project(&proj_path, "after r2 keepout apply")?;
        Ok(CliR2KeepoutLifecycleOutcome {
            applied_setup_id: j_app["setup_id"].as_str().unwrap_or_default().to_string(),
            ..Default::default()
        })
    }

    pub(super) fn r2_keepout_remove_box(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2KeepoutLifecycleOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_ko_rm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_rm: Value = run_cli_json(
            &["keepout", "remove", &p, "--id", "ko_box_1", "--json"],
            "keepout remove (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 keepout remove")?;
        let keepout_absent = after.avoid_regions.iter().all(|r| r.id != "ko_box_1");
        *project = after;
        Ok(CliR2KeepoutLifecycleOutcome {
            removed_keepout_id: j_rm["removed_id"].as_str().unwrap_or_default().to_string(),
            keepout_absent,
            ..Default::default()
        })
    }

    pub(super) fn r2_profile_seed_cloned(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<(), StepError> {
        let dir = self.alloc_workspace("bdd_r2_prof_seed")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let (subcmd, base_id, custom_id, custom_name, _file) = profile_domain_params(domain);
        let _: Value = run_cli_json(
            &[
                subcmd,
                "clone",
                base_id,
                custom_id,
                "--name",
                custom_name,
                "--config-dir",
                &cfg,
                "--json",
            ],
            "seed profile clone",
        )?;
        self.r2_seed_dir = Some(dir);
        Ok(())
    }

    pub(super) fn r2_profile_seed_exported(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<(), StepError> {
        let dir = self.alloc_workspace("bdd_r2_prof_exp_seed")?;
        let cfg_seed = dir.join("_seed_cfg");
        let cfg_target = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_seed)
            .map_err(|e| StepError::Execution(format!("create cfg_seed: {e}")))?;
        std::fs::create_dir_all(&cfg_target)
            .map_err(|e| StepError::Execution(format!("create cfg_target: {e}")))?;
        let cfg_s = cfg_seed.to_string_lossy().into_owned();
        let (subcmd, base_id, custom_id, custom_name, exp_file) = profile_domain_params(domain);
        let exp_s = dir.join(exp_file).to_string_lossy().into_owned();
        let _: Value = run_cli_json(
            &[
                subcmd,
                "clone",
                base_id,
                custom_id,
                "--name",
                custom_name,
                "--config-dir",
                &cfg_s,
                "--json",
            ],
            "seed profile clone for export",
        )?;
        let _: Value = run_cli_json(
            &[
                subcmd,
                "export",
                custom_id,
                "-o",
                &exp_s,
                "--config-dir",
                &cfg_s,
                "--json",
            ],
            "seed profile export",
        )?;
        self.r2_seed_dir = Some(dir);
        Ok(())
    }

    pub(super) fn r2_profile_custom_clone(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileRoundTripOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_r2_prof_clone")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let (subcmd, base_id, custom_id, custom_name, _file) = profile_domain_params(domain);
        let j_clone: Value = run_cli_json(
            &[
                subcmd,
                "clone",
                base_id,
                custom_id,
                "--name",
                custom_name,
                "--config-dir",
                &cfg,
                "--json",
            ],
            "profile clone (json)",
        )?;
        let profile_listed = catalog_lists_profile(domain, &cfg, custom_id)?;
        Ok(CliR2ProfileRoundTripOutcome {
            domain: domain.as_str().to_string(),
            clone_action: j_clone["action"].as_str().unwrap_or_default().to_string(),
            profile_listed,
            ..Default::default()
        })
    }

    pub(super) fn r2_profile_custom_edit(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileRoundTripOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded profile dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let j_edit: Value = match domain {
            CliProfileDomain::PostProcessor => run_cli_json(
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
                    "--config-dir",
                    &cfg,
                    "--json",
                ],
                "posts edit (json)",
            )?,
            CliProfileDomain::MachineDefinition => run_cli_json(
                &[
                    "machines",
                    "edit",
                    "my-r2-mill",
                    "--travel-x",
                    "350",
                    "--max-rpm",
                    "18000",
                    "--config-dir",
                    &cfg,
                    "--json",
                ],
                "machines edit (json)",
            )?,
        };
        Ok(CliR2ProfileRoundTripOutcome {
            domain: domain.as_str().to_string(),
            edit_action: j_edit["action"].as_str().unwrap_or_default().to_string(),
            ..Default::default()
        })
    }

    pub(super) fn r2_profile_custom_export(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileRoundTripOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded profile dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let (subcmd, _base_id, custom_id, _custom_name, exp_file) = profile_domain_params(domain);
        let exp_path = dir.join(exp_file);
        let exp_s = exp_path.to_string_lossy().into_owned();
        let j_exp: Value = run_cli_json(
            &[
                subcmd,
                "export",
                custom_id,
                "-o",
                &exp_s,
                "--config-dir",
                &cfg,
                "--json",
            ],
            "profile export (json)",
        )?;
        Ok(CliR2ProfileRoundTripOutcome {
            domain: domain.as_str().to_string(),
            export_action: j_exp["action"].as_str().unwrap_or_default().to_string(),
            exported_file_exists: exp_path.is_file(),
            ..Default::default()
        })
    }

    pub(super) fn r2_profile_custom_delete(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileRoundTripOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded profile dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let (subcmd, _base_id, custom_id, _custom_name, _file) = profile_domain_params(domain);
        let j_del: Value = run_cli_json(
            &[subcmd, "delete", custom_id, "--config-dir", &cfg, "--json"],
            "profile delete (json)",
        )?;
        let profile_absent = !catalog_lists_profile(domain, &cfg, custom_id)?;
        Ok(CliR2ProfileRoundTripOutcome {
            domain: domain.as_str().to_string(),
            delete_action: j_del["action"].as_str().unwrap_or_default().to_string(),
            profile_absent,
            ..Default::default()
        })
    }

    pub(super) fn r2_profile_custom_import(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileRoundTripOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded exported profile dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let (subcmd, _base_id, custom_id, _custom_name, exp_file) = profile_domain_params(domain);
        let exp_s = dir.join(exp_file).to_string_lossy().into_owned();
        let j_imp: Value = run_cli_json(
            &[subcmd, "import", &exp_s, "--config-dir", &cfg, "--json"],
            "profile import (json)",
        )?;
        let profile_listed = catalog_lists_profile(domain, &cfg, custom_id)?;
        Ok(CliR2ProfileRoundTripOutcome {
            domain: domain.as_str().to_string(),
            import_action: j_imp["action"].as_str().unwrap_or_default().to_string(),
            profile_listed,
            ..Default::default()
        })
    }

    pub(super) fn r2_profile_reject_builtin_edit(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileBuiltinRejectOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_r2_prof_bi_edit")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let (subcmd, builtin_id) = match domain {
            CliProfileDomain::PostProcessor => ("posts", "grbl"),
            CliProfileDomain::MachineDefinition => ("machines", "generic"),
        };
        let edit_rejected = expect_cli_err(
            &[
                subcmd,
                "edit",
                builtin_id,
                "--name",
                "Hacked",
                "--config-dir",
                &cfg,
            ],
            "edit builtin profile rejected",
        )?;
        Ok(CliR2ProfileBuiltinRejectOutcome {
            domain: domain.as_str().to_string(),
            edit_rejected,
            delete_rejected: false,
        })
    }

    pub(super) fn r2_profile_reject_builtin_delete(
        &mut self,
        domain: CliProfileDomain,
    ) -> Result<CliR2ProfileBuiltinRejectOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_r2_prof_bi_del")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let (subcmd, builtin_id) = match domain {
            CliProfileDomain::PostProcessor => ("posts", "grbl"),
            CliProfileDomain::MachineDefinition => ("machines", "generic"),
        };
        let delete_rejected = expect_cli_err(
            &[subcmd, "delete", builtin_id, "--config-dir", &cfg],
            "delete builtin profile rejected",
        )?;
        Ok(CliR2ProfileBuiltinRejectOutcome {
            domain: domain.as_str().to_string(),
            edit_rejected: false,
            delete_rejected,
        })
    }
}
