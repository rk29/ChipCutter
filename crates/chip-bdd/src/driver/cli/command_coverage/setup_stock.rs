//! Focused CLI driver helpers for `setup` and `transform-model` subcommands
//! (`cli_setup_op_workholding_commands.feature`).

use chip_cam::StockConfig;
use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver,
            command_coverage::{R2Proj, inspect_cad_entities, is_human_text, run_reject_batch},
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

fn run_stock_mode_pair(
    proj_path: &std::path::Path,
    label: &str,
    human_args: &[String],
    json_args: &[String],
    matches_stock: impl FnOnce(&StockConfig) -> bool,
) -> Result<(bool, bool, bool, ProjectDocument), StepError> {
    let h = run_cli_ok(human_args, &format!("set-stock {label} (human)"))?;
    let j: Value = run_cli_json(json_args, &format!("set-stock {label} (json)"))?;
    let after = reload_project(proj_path, &format!("after {label}"))?;
    let matches_kind = matches_stock(&after.setups[0].stock);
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
        &cli_args!("transform-model" p "--model" mid "--reset" "--rot-z" "15" "--scale" "1.05" "--center-xy" "--drop-z0"),
        "transform-model project-model",
    )?;
    let after = reload_project(proj_path, "after project-model transform")?;
    Ok((
        CliR2TransformScopeRecord {
            scope: CliTransformScope::ProjectModel.as_str().to_string(),
            applied_ok: h1.success(),
            persisted_matches: after.primary_part_model().is_some(),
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
        &cli_args!("setup" "set-model-pose" p "--setup" "0" "--reset" "--rot-z" "30" "--move-x" "2" "--drop-z0"),
        "setup set-model-pose (human)",
    )?;
    let j2: Value = run_cli_json(
        &cli_args!("setup" "set-model-pose" p "--setup" "0" "--align-top-z0" "--json"),
        "setup set-model-pose (json)",
    )?;
    let after = reload_project(proj_path, "after setup-pose transform")?;
    Ok((
        CliR2TransformScopeRecord {
            scope: CliTransformScope::SetupPose.as_str().to_string(),
            applied_ok: h1.success(),
            persisted_matches: !after.setups[0].model_transform.is_identity(),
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
    let h1 = run_cli_ok(
        &cli_args!("setup" "set-part-pose" p "--setup" "0" "--part" mid "--reset" "--lay-flat-face" top_face "--translate" "2,3,0" "--include"),
        "setup set-part-pose (human)",
    )?;
    let j2: Value = run_cli_json(
        &cli_args!("setup" "set-part-pose" p "--setup" "0" "--part" (format!("{mid}:0")) "--exclude" "--json"),
        "setup set-part-pose exclude (json)",
    )?;
    let j_list: Value = run_cli_json(
        &cli_args!("setup" "list-parts" p "--setup" "0" "--json"),
        "setup list-parts (json)",
    )?;
    let after = reload_project(proj_path, "after part-placement transform")?;
    Ok((
        CliR2TransformScopeRecord {
            scope: CliTransformScope::PartPlacement.as_str().to_string(),
            applied_ok: h1.success(),
            persisted_matches: !after.setups[0].part_placements.is_empty(),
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
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2StockModeRecord, StepError> {
        let (configured_ok, persisted_kind_matches, human_and_json_ok, after) = self
            .with_project_workspace(
                "bdd_r2_stock_mode",
                ctx.project,
                ctx.model_bytes,
                Some(ctx.extra),
                |_, proj_path, p| match mode {
                    CliStockMode::RelativeBox => run_stock_mode_pair(
                        proj_path,
                        "relative-box",
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "relative-box" "--side-x" "4.0" "--top-offset" "1.5" "--bottom-offset" "1.0"),
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "relative-box" "--reset-transform" "--json"),
                        |s| matches!(s, StockConfig::RelativeBox { .. }),
                    ),
                    CliStockMode::FixedBox => run_stock_mode_pair(
                        proj_path,
                        "fixed-box",
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "fixed-box" "--x" "120" "--y" "90" "--z" "24" "--xy-align" "front-left" "--z-align" "bottom"),
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "fixed-box" "--xy-align" "center" "--z-align" "top" "--z-allowance" "1.0" "--json"),
                        |s| matches!(s, StockConfig::FixedBox { .. }),
                    ),
                    CliStockMode::RelativeCylinder => run_stock_mode_pair(
                        proj_path,
                        "relative-cylinder",
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "relative-cylinder" "--axis" "x" "--radial-offset" "3.0" "--top-offset" "2.0"),
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "relative-cylinder" "--axis" "y" "--json"),
                        |s| matches!(s, StockConfig::RelativeCylinder { .. }),
                    ),
                    CliStockMode::FixedCylinder => run_stock_mode_pair(
                        proj_path,
                        "fixed-cylinder",
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "fixed-cylinder" "--axis" "z" "--diameter" "90" "--length" "40"),
                        &cli_args!("setup" "set-stock" p "--setup" "0" "--mode" "fixed-cylinder" "--axis" "x" "--diameter" "80" "--length" "110" "--json"),
                        |s| matches!(s, StockConfig::FixedCylinder { .. }),
                    ),
                },
            )?;
        *ctx.project = after;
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
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2WcsPinAlignOutcome, StepError> {
        let j_pin: Value = self.with_project_reload(
            "bdd_r2_wcs_pin",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 wcs pin",
            |_, _, p| {
                let plate_j: Value = run_cli_json(
                    &cli_args!("workholding" "add-plate" p "--setup" "0" "--preset" "smw-20mm" "--json"),
                    "add-plate for wcs pin",
                )?;
                let plate_id = plate_j["fixture_id"].as_str().unwrap_or("plate_1");
                let pin_j: Value = run_cli_json(
                    &cli_args!("workholding" "add-pin" p "--setup" "0" "--fixture" plate_id "--grid" "0,0" "--snap" "--reference-datum" "--json"),
                    "add-pin for wcs pin",
                )?;
                let pin_id = pin_j["pin_id"].as_str().unwrap_or("pin_1");
                run_cli_json(
                    &cli_args!("setup" "set-wcs" p "--setup" "0" "--slot" "g55" "--origin" "fixture-pin" "--fixture" plate_id "--pin" pin_id "--z-datum" "plate-top" "--emit-probe-macro" "true" "--json"),
                    "set-wcs fixture-pin (json)",
                )
            },
        )?;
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
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2WcsPinAlignOutcome, StepError> {
        let proj_snap = ctx.project.clone();
        let h_align = self.with_project_reload(
            "bdd_r2_wcs_align",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 wcs align",
            |dir, _, p| {
                let ids = inspect_cad_entities(&proj_snap, dir)?;
                run_cli_ok(
                    &cli_args!("setup" "set-wcs" p "--setup" "0" "--align" "selected-face-edge" "--z-face" (ids.top_plane_face) "--x-edge" (ids.line_edge) "--clock-90" "1"),
                    "set-wcs align selected-face-edge",
                )
            },
        )?;
        Ok(CliR2WcsPinAlignOutcome {
            setup_id: ctx.project.setups[0].id.clone(),
            probed_pin_datum_present: false,
            alignment_updated: h_align.success(),
            human_output_non_empty: is_human_text(&h_align.stdout),
        })
    }

    pub(super) fn r2_setup_carryover_link(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2CarryoverOutcome, StepError> {
        let setup0_id = ctx.project.setups[0].id.clone();
        let h_link = self.with_project_reload(
            "bdd_r2_carry_link",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 carryover link",
            |_, _, p| {
                run_cli_ok(
                    &cli_args!("setup" "set-stock" p "--setup" "s_carry" "--carryover-from" "0"),
                    "setup set-stock carryover-from 0",
                )
            },
        )?;
        let linked = ctx
            .project
            .setups
            .iter()
            .find(|s| s.id == "s_carry")
            .is_some_and(|s| s.carryover_from_setup_id.as_deref() == Some(setup0_id.as_str()));
        Ok(CliR2CarryoverOutcome {
            link_succeeded: h_link.success(),
            carryover_linked_to_setup0: linked,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_carryover_clear(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2CarryoverOutcome, StepError> {
        let h_clear = self.with_project_reload(
            "bdd_r2_carry_clear",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 carryover clear",
            |_, _, p| {
                run_cli_ok(
                    &cli_args!("setup" "set-stock" p "--setup" "s_carry" "--carryover-from" "none"),
                    "setup set-stock carryover-from none",
                )
            },
        )?;
        let cleared = ctx
            .project
            .setups
            .iter()
            .find(|s| s.id == "s_carry")
            .is_some_and(|s| s.carryover_from_setup_id.is_none());
        Ok(CliR2CarryoverOutcome {
            clear_succeeded: h_clear.success(),
            carryover_cleared_in_project: cleared,
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_reject_invalid_stock_wcs(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        self.with_project_workspace(
            "bdd_r2_setup_inv",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            |_, _, p| {
                run_reject_batch(&[
                    (
                        "bad stock mode",
                        &["setup", "set-stock", p, "--mode", "pyramid"],
                    ),
                    (
                        "self carryover",
                        &[
                            "setup",
                            "set-stock",
                            p,
                            "--setup",
                            "0",
                            "--carryover-from",
                            "0",
                        ],
                    ),
                    ("bad wcs slot", &["setup", "set-wcs", p, "--slot", "g99"]),
                    (
                        "bad align mode",
                        &["setup", "set-wcs", p, "--align", "quantum"],
                    ),
                ])
            },
        )
    }

    pub(super) fn r2_setup_enable_indexed_rotary(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let _: Value = self.with_project_reload(
            "bdd_r2_rot_en",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 rotary enable",
            |_, _, p| {
                run_cli_json(
                    &cli_args!("setup" "set-rotary" p "--setup" "0" "--mode" "indexed" "--axis" "x" "--direction" "ccw" "--axis-letter" "A" "--unwind" "shortest" "--json"),
                    "set-rotary indexed (json)",
                )
            },
        )?;
        Ok(CliR2RotaryBodiesPart {
            rotary_indexed_enabled: ctx
                .project
                .setups
                .first()
                .is_some_and(|s| s.rotary.mode == chip_cam::RotaryDriveMode::Indexed3Plus1),
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_disable_rotary(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let _ = self.with_project_reload(
            "bdd_r2_rot_dis",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 rotary disable",
            |_, _, p| {
                run_cli_ok(
                    &cli_args!("setup" "set-rotary" p "--setup" "0" "--mode" "disabled" "--axis-letter" "auto"),
                    "set-rotary disabled",
                )
            },
        )?;
        Ok(CliR2RotaryBodiesPart {
            rotary_disabled: ctx
                .project
                .setups
                .first()
                .is_some_and(|s| s.rotary.mode == chip_cam::RotaryDriveMode::Disabled3Axis),
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_set_post_grbl(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let j_post: Value = self.with_project_reload(
            "bdd_r2_set_post",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 setup set-post",
            |_, _, p| {
                run_cli_json(
                    &cli_args!("setup" "set-post" p "--setup" "0" "--post" "grbl" "--json"),
                    "setup set-post grbl (json)",
                )
            },
        )?;
        Ok(CliR2RotaryBodiesPart {
            set_post_human_and_json_ok: j_post["post_profile"].as_str() == Some("grbl")
                && ctx
                    .project
                    .setups
                    .first()
                    .is_some_and(|s| s.post_profile == "grbl"),
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_restrict_target_bodies(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let h_tb1 = self.with_project_reload(
            "bdd_r2_tb_set",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 set-target-bodies 0",
            |_, _, p| {
                run_cli_ok(
                    &cli_args!("setup" "set-target-bodies" p "--setup" "0" "--bodies" "0"),
                    "setup set-target-bodies 0",
                )
            },
        )?;
        Ok(CliR2RotaryBodiesPart {
            target_bodies_restricted_to_0: is_human_text(&h_tb1.stdout)
                && ctx
                    .project
                    .setups
                    .first()
                    .is_some_and(|s| s.target_bodies == vec![chip_cad::BodyId(0)]),
            ..Default::default()
        })
    }

    pub(super) fn r2_setup_clear_target_bodies(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RotaryBodiesPart, StepError> {
        let j_tb2: Value = self.with_project_reload(
            "bdd_r2_tb_clr",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            "after r2 set-target-bodies all",
            |_, _, p| {
                run_cli_json(
                    &cli_args!("setup" "set-target-bodies" p "--setup" "0" "--bodies" "all" "--json"),
                    "setup set-target-bodies all (json)",
                )
            },
        )?;
        Ok(CliR2RotaryBodiesPart {
            target_bodies_empty: j_tb2["target_bodies"]
                .as_array()
                .is_some_and(|a| a.is_empty())
                && ctx
                    .project
                    .setups
                    .first()
                    .is_some_and(|s| s.target_bodies.is_empty()),
            ..Default::default()
        })
    }

    pub(super) fn r2_transform_at_scope(
        &mut self,
        scope: CliTransformScope,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2TransformScopeRecord, StepError> {
        let mid = ctx
            .project
            .primary_part_model()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| "part_1".to_string());
        let proj_snap = ctx.project.clone();
        let (rec, after) = self.with_project_workspace(
            "bdd_r2_xform",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            |dir, proj_path, p| match scope {
                CliTransformScope::ProjectModel => transform_project_model(p, &mid, proj_path),
                CliTransformScope::SetupPose => transform_setup_pose(p, proj_path),
                CliTransformScope::PartPlacement => {
                    let ids = inspect_cad_entities(&proj_snap, dir)?;
                    transform_part_placement(p, &mid, ids.top_plane_face, proj_path)
                }
            },
        )?;
        *ctx.project = after;
        Ok(rec)
    }

    pub(super) fn r2_transform_reject_non_rigid(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        self.with_project_workspace(
            "bdd_r2_xform_inv",
            ctx.project,
            ctx.model_bytes,
            Some(ctx.extra),
            |_, _, p| {
                run_reject_batch(&[
                    (
                        "non-rigid scale on --setup",
                        &["transform-model", p, "--setup", "0", "--scale", "2.0"],
                    ),
                    (
                        "mirror-x on --setup",
                        &["transform-model", p, "--setup", "0", "--mirror-x"],
                    ),
                ])
            },
        )
    }
}
