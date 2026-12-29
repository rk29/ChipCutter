//! Focused CLI driver helpers for `tools` subcommands (`cli_sketch_and_tool_commands.feature`).

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        TempWorkspacePool,
        cli::{
            CliDriver,
            command_coverage::{is_human_text, run_reject_batch},
            reload_project, run_cli_json, run_cli_ok,
        },
        cli_command_coverage_types::{
            CliR2CalcThinningOutcome, CliR2FusionImportOutcome, CliR2MatchPresetOutcome,
            CliR2PresetsCrudOutcome, CliR2RejectBatchOutcome, CliR2ToolsGlobalCrudOutcome,
            CliR2ToolsProjectEditOutcome,
        },
    },
    registry::StepError,
};

impl CliDriver {
    pub(super) fn r2_tools_project_add_dovetail(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ToolsProjectEditOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_tools_add",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let j_dove: Value = run_cli_json(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "dovetail",
                "--id",
                "t_dove_r2",
                "--diameter",
                "12",
                "--side-angle",
                "60",
                "--cutting-height",
                "5.0",
                "--json",
            ],
            "tools add dovetail (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 tools add dovetail")?;
        let mut added_tool_ids = Vec::new();
        if let Some(id) = j_dove["tool"]["id"].as_str()
            && after.tools.iter().any(|t| t.id.0 == id)
        {
            added_tool_ids.push(id.to_string());
        }
        *project = after;
        Ok(CliR2ToolsProjectEditOutcome {
            added_tool_ids,
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_project_edit_flat(
        &mut self,
        diameter_mm: f64,
        flutes: u32,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ToolsProjectEditOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_tools_edit",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let dia_s = format!("{diameter_mm:.3}");
        let flutes_s = flutes.to_string();
        let j_edit: Value = run_cli_json(
            &[
                "tools",
                "edit",
                "t_flat_r2",
                "--project",
                &p,
                "--diameter",
                &dia_s,
                "--flutes",
                &flutes_s,
                "--spindle",
                "ccw",
                "--coolant",
                "mist",
                "--json",
            ],
            "tools edit flat (json)",
        )?;
        let h_insp = run_cli_ok(
            &["tools", "inspect", "t_flat_r2", "--project", &p],
            "tools inspect flat (human)",
        )?;
        let after = reload_project(&proj_path, "after r2 tools project edit")?;
        let edited_tool = after.tools.iter().find(|t| t.id.0 == "t_flat_r2");
        let (persisted_diameter_mm, persisted_flutes) = edited_tool
            .map(|t| {
                let flutes = match t.geometry {
                    chip_tools::CutterGeometry::FlatEndmill { flutes, .. } => flutes,
                    _ => 0,
                };
                (t.geometry.cutting_diameter_mm(), flutes)
            })
            .unwrap_or((0.0, 0));
        *project = after;
        Ok(CliR2ToolsProjectEditOutcome {
            edited_tool_id: j_edit["tool"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            persisted_diameter_mm,
            persisted_flutes,
            inspect_human_non_empty: is_human_text(&h_insp.stdout),
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_global_seed_flat(&mut self) -> Result<(), StepError> {
        let dir = self.alloc_workspace("bdd_r2_tools_glob_seed")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();
        let _ = run_cli_ok(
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
            ],
            "seed tools add global",
        )?;
        self.r2_seed_dir = Some(dir);
        Ok(())
    }

    pub(super) fn r2_tools_global_add(&mut self) -> Result<CliR2ToolsGlobalCrudOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_r2_tools_glob_add")?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let cfg = cfg_dir.to_string_lossy().into_owned();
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
            ],
            "tools add global",
        )?;
        let g_list: Value = run_cli_json(
            &["tools", "list", "--config-dir", &cfg, "--json"],
            "tools list global (json)",
        )?;
        let tool_listed = g_list["tools"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|t| t["id"].as_str() == Some("g_flat_1")));
        Ok(CliR2ToolsGlobalCrudOutcome {
            tool_listed,
            human_output_non_empty: is_human_text(&g_add.stdout),
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_global_list_preferred(
        &mut self,
    ) -> Result<CliR2ToolsGlobalCrudOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded global tool dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let g_list: Value = run_cli_json(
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
        Ok(CliR2ToolsGlobalCrudOutcome {
            preferred_count: g_list["preferred_count"].as_u64().unwrap_or(0) as usize,
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_global_duplicate(
        &mut self,
    ) -> Result<CliR2ToolsGlobalCrudOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded global tool dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let g_dup: Value = run_cli_json(
            &[
                "tools",
                "duplicate",
                "g_flat_1",
                "--config-dir",
                &cfg,
                "--json",
            ],
            "tools duplicate global (json)",
        )?;
        let dup_id = g_dup["tool"]["id"]
            .as_str()
            .or_else(|| g_dup["duplicated_tool_id"].as_str())
            .or_else(|| g_dup["id"].as_str())
            .unwrap_or_default()
            .to_string();
        let g_list: Value = run_cli_json(
            &["tools", "list", "--config-dir", &cfg, "--json"],
            "tools list global after dup (json)",
        )?;
        let tool_listed = !dup_id.is_empty()
            && g_list["tools"].as_array().is_some_and(|arr| {
                arr.iter()
                    .any(|t| t["id"].as_str() == Some(dup_id.as_str()))
            });
        Ok(CliR2ToolsGlobalCrudOutcome {
            duplicate_succeeded: tool_listed,
            tool_listed,
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_global_remove(
        &mut self,
    ) -> Result<CliR2ToolsGlobalCrudOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded global tool dir".to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        let g_rm = run_cli_ok(
            &["tools", "remove", "g_flat_1", "--config-dir", &cfg],
            "tools remove global",
        )?;
        let g_list: Value = run_cli_json(
            &["tools", "list", "--config-dir", &cfg, "--json"],
            "tools list global after remove (json)",
        )?;
        let tool_absent = g_list["tools"]
            .as_array()
            .is_some_and(|arr| arr.iter().all(|t| t["id"].as_str() != Some("g_flat_1")));
        Ok(CliR2ToolsGlobalCrudOutcome {
            remove_succeeded: g_rm.success(),
            tool_absent,
            human_output_non_empty: is_human_text(&g_rm.stdout),
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_reject_invalid_and_dup(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_tools_inv",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let _seed = run_cli_ok(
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
        run_reject_batch(&[
            (
                "unknown cutter type",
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
            ),
            (
                "duplicate tool id",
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
            ),
        ])
    }

    pub(super) fn r2_tools_preset_add_manual(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PresetsCrudOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_pr_man",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::Execution("project has no tool".to_string()))?;

        let j_man: Value = run_cli_json(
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
            "preset add manual (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 preset add manual")?;
        let preset_present = after
            .tools
            .iter()
            .find(|t| t.id.0 == tid)
            .is_some_and(|t| t.presets.iter().any(|pr| pr.id == "al_manual_sfm"));
        *project = after;
        Ok(CliR2PresetsCrudOutcome {
            manual_preset_id: j_man["preset"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            preset_present,
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_preset_add_derived(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PresetsCrudOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_pr_der",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::Execution("project has no tool".to_string()))?;

        let j_der: Value = run_cli_json(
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
                "--rpm",
                "11000",
                "--feed",
                "1200",
                "--json",
            ],
            "preset add derived (json)",
        )?;
        let after = reload_project(&proj_path, "after r2 preset add derived")?;
        let preset_present = after
            .tools
            .iter()
            .find(|t| t.id.0 == tid)
            .is_some_and(|t| t.presets.iter().any(|pr| pr.id == "al_derived_ovr"));
        *project = after;
        Ok(CliR2PresetsCrudOutcome {
            derived_preset_id: j_der["preset"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            preset_present,
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_preset_overwrite_manual(
        &mut self,
        rpm: u32,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PresetsCrudOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_pr_ovr",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::Execution("project has no tool".to_string()))?;
        let rpm_s = rpm.to_string();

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
                &rpm_s,
                "--chipload",
                "0.03",
            ],
            "preset overwrite existing",
        )?;
        let after = reload_project(&proj_path, "after r2 preset overwrite")?;
        let persisted_rpm = after
            .tools
            .iter()
            .find(|t| t.id.0 == tid)
            .and_then(|t| t.presets.iter().find(|pr| pr.id == "al_manual_sfm"))
            .map_or(0.0, |pr| pr.spindle_rpm);
        *project = after;
        Ok(CliR2PresetsCrudOutcome {
            manual_preset_id: "al_manual_sfm".to_string(),
            persisted_rpm,
            overwrite_succeeded: is_human_text(&h_ovr.stdout),
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_preset_delete_derived(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2PresetsCrudOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_pr_del",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::Execution("project has no tool".to_string()))?;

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
        let after = reload_project(&proj_path, "after r2 preset delete")?;
        let preset_absent = after
            .tools
            .iter()
            .find(|t| t.id.0 == tid)
            .is_some_and(|t| t.presets.iter().all(|pr| pr.id != "al_derived_ovr"));
        *project = after;
        Ok(CliR2PresetsCrudOutcome {
            deleted_preset_id: j_del["deleted_preset_id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            preset_absent,
            ..Default::default()
        })
    }

    pub(super) fn r2_tools_calc_radial_chip_thinning(
        &mut self,
    ) -> Result<CliR2CalcThinningOutcome, StepError> {
        let j_narrow: Value = run_cli_json(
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
            "tools calc narrow ae (json)",
        )?;
        let j_wide: Value = run_cli_json(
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
            "tools calc wide ae (json)",
        )?;

        Ok(CliR2CalcThinningOutcome {
            narrow_rpm: j_narrow["spindle_rpm"].as_f64().unwrap_or(0.0),
            narrow_feed_mm_min: j_narrow["cutting_feed_mm_min"].as_f64().unwrap_or(0.0),
            narrow_thinning_active: j_narrow["radial_thinning"]["thinning_active"].as_bool()
                == Some(true),
            narrow_multiplier: j_narrow["radial_thinning"]["applied_multiplier"]
                .as_f64()
                .unwrap_or(0.0),
            wide_thinning_active: j_wide["radial_thinning"]["thinning_active"].as_bool()
                == Some(true),
            wide_multiplier: j_wide["radial_thinning"]["applied_multiplier"]
                .as_f64()
                .unwrap_or(0.0),
        })
    }

    pub(super) fn r2_tools_calc_reject_invalid(
        &mut self,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        run_reject_batch(&[
            (
                "diameter <= 0",
                &["tools", "calc", "--diameter", "0", "--rpm", "10000"],
            ),
            (
                "both sfm and rpm",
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
                "ae <= 0",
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
        ])
    }

    pub(super) fn r2_tools_match_preset_material(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2MatchPresetOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_match",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::Execution("project has no tool".to_string()))?;

        let h_proj = run_cli_ok(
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
        let j_exotic: Value = run_cli_json(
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
            "tools match-preset exotic (json)",
        )?;

        Ok(CliR2MatchPresetOutcome {
            human_match_non_empty: is_human_text(&h_proj.stdout),
            resolved_preset_present: j_exotic["derived_preset"].is_object()
                || j_exotic["matched_preset"].is_object(),
        })
    }

    pub(super) fn r2_tools_import_fusion_library(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2FusionImportOutcome, StepError> {
        let (dir, _proj_path) = self.write_project_and_models(
            "bdd_r2_fusion",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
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
        let lib = chip_tools::ToolLibrary::load_from_path(&fusion_out)
            .map_err(|e| StepError::Assertion(format!("load imported fusion lib: {e}")))?;
        let preset_sum: usize = lib.tools.iter().map(|t| t.presets.len()).sum();

        Ok(CliR2FusionImportOutcome {
            imported_tool_count: lib.tools.len(),
            imported_preset_count: preset_sum,
            human_output_non_empty: is_human_text(&h_fusion.stdout),
        })
    }
}
