//! Phase 50 (`p50-m6`) `CliDriver` implementations exercising real `chipcutter` CLI subcommands
//! (`project add-model`, `setup list-parts`, `tools add`, `op edit`, `setup set-wcs`,
//! `generate-sample-step`, `workholding add-plate-clamp`).

use std::collections::{BTreeMap, BTreeSet};

use chip_demos::{GALLERY_CATALOG, SAMPLE_CATALOG, SampleCatalog};
use chip_project::ProjectDocument;
use chip_tools::Tool;
use serde::Deserialize;

use super::{CliDriver, TempWorkspacePool, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind,
        cross_surface_parity_types::{
            CrossSurfaceParityOutcome, CrossSurfaceParityRequest, P50ParamRejectOutcome,
            P50SampleCatalogObs, P50SecondPartImportObs, extract_effective_stepover_mm,
        },
        not_applicable,
    },
    registry::StepError,
    steps::params::{DefaultCutterKind, InvalidCamParamKind},
};

#[derive(Debug, Deserialize)]
struct CliToolAddResp {
    tool: Tool,
}

#[derive(Debug, Deserialize)]
struct CliAddModelResp {
    id: String,
}

#[derive(Debug, Deserialize)]
struct CliSetupPartRow {
    model_id: String,
    included: bool,
}

#[derive(Debug, Deserialize)]
struct CliSetupListPartsResp {
    parts: Vec<CliSetupPartRow>,
}

fn materialize_p50_cli_workspace(
    pool: &mut TempWorkspacePool,
    prefix: &str,
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<(std::path::PathBuf, std::path::PathBuf), StepError> {
    let dir = pool.alloc_dir(prefix)?;
    for (rel, bytes) in model_files {
        let _ = TempWorkspacePool::write_file(&dir, rel, bytes)?;
    }
    let proj_path = dir.join("project.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save CLI project: {e}")))?;
    Ok((dir, proj_path))
}

impl CliDriver {
    pub(super) fn p50_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: CrossSurfaceParityRequest,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        match req {
            CrossSurfaceParityRequest::ImportSecondPartModel {
                file_name,
                step_bytes,
            } => self.cli_import_second_part_model(project, model_files, &file_name, &step_bytes),
            CrossSurfaceParityRequest::AddDefaultCutter {
                cutter,
                diameter_mm,
            } => self.cli_add_default_cutter(project, cutter, diameter_mm),
            CrossSurfaceParityRequest::SetOperationStepover {
                setup_idx,
                op_idx,
                strategy: _,
                stepover_mm,
            } => self.cli_set_operation_stepover(
                project,
                model_files,
                setup_idx,
                op_idx,
                stepover_mm,
            ),
            CrossSurfaceParityRequest::SubmitInvalidParam { kind } => {
                self.cli_submit_invalid_param(project, model_files, kind)
            }
            CrossSurfaceParityRequest::QuerySampleCatalogSlugs => {
                self.cli_query_sample_catalog_slugs()
            }
            CrossSurfaceParityRequest::DuplicateBlock123Fixture { .. } => Err(not_applicable(
                DriverKind::Cli,
                "fixture duplication is a desktop GUI / in-process mutation with no CLI duplicate subcommand",
            )),
            CrossSurfaceParityRequest::AddOutOfRangePlateClamp {
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
            } => self.cli_add_out_of_range_plate_clamp(
                project,
                model_files,
                setup_idx,
                fixture_idx,
                strap_length_mm,
                nose_overhang_mm,
            ),
        }
    }

    fn cli_import_second_part_model(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (dir, proj_path) = materialize_p50_cli_workspace(
            &mut self.workspaces,
            "bdd_cli_p50_addm",
            project,
            model_files,
        )?;
        let model2_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let m2_arg = model2_path.to_string_lossy().to_string();

        let add_out = run_cli_ok(
            &[
                "project",
                "add-model",
                &proj_arg,
                &m2_arg,
                "--role",
                "part",
                "--json",
            ],
            "project add-model",
        )?;
        let added: CliAddModelResp = parse_cli_json(&add_out, "project add-model --json")?;

        let list_out = run_cli_ok(
            &["setup", "list-parts", &proj_arg, "--setup", "0", "--json"],
            "setup list-parts",
        )?;
        let listed: CliSetupListPartsResp = parse_cli_json(&list_out, "setup list-parts --json")?;

        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;

        let placement_list_included = listed
            .parts
            .iter()
            .find(|p| p.model_id == added.id)
            .map(|p| p.included);
        let effective_included = placement_list_included;

        Ok(CrossSurfaceParityOutcome::SecondPartImported(
            P50SecondPartImportObs {
                second_model_id: added.id,
                effective_included,
                placement_list_included,
            },
        ))
    }

    fn cli_add_default_cutter(
        &mut self,
        project: &mut ProjectDocument,
        cutter: DefaultCutterKind,
        diameter_mm: f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, proj_path) = materialize_p50_cli_workspace(
            &mut self.workspaces,
            "bdd_cli_p50_tool",
            project,
            &BTreeMap::new(),
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let dia_arg = format!("{diameter_mm:.4}");
        let out = run_cli_ok(
            &[
                "tools",
                "add",
                "--project",
                &proj_arg,
                "--type",
                cutter.cli_mcp_slug(),
                "--diameter",
                &dia_arg,
                "--json",
            ],
            "tools add default cutter",
        )?;
        let resp: CliToolAddResp = parse_cli_json(&out, "tools add --json")?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(CrossSurfaceParityOutcome::DefaultCutterAdded(resp.tool))
    }

    fn cli_set_operation_stepover(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        op_idx: usize,
        stepover_mm: f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, proj_path) = materialize_p50_cli_workspace(
            &mut self.workspaces,
            "bdd_cli_p50_so",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let s_arg = setup_idx.to_string();
        let o_arg = op_idx.to_string();
        let so_arg = format!("{stepover_mm:.4}");
        let _ = run_cli_ok(
            &[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                &s_arg,
                "--op",
                &o_arg,
                "--stepover",
                &so_arg,
                "--json",
            ],
            "op edit --stepover",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState("reloaded operation".into()))?;
        let effective_stepover_mm = extract_effective_stepover_mm(op).ok_or_else(|| {
            StepError::Assertion("missing effective stepover after CLI edit".into())
        })?;
        Ok(CrossSurfaceParityOutcome::OperationStepoverUpdated {
            effective_stepover_mm,
        })
    }

    fn cli_submit_invalid_param(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        kind: InvalidCamParamKind,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, proj_path) = materialize_p50_cli_workspace(
            &mut self.workspaces,
            "bdd_cli_p50_badp",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = match kind {
            InvalidCamParamKind::StockAnchor => run_cli(&[
                "setup",
                "set-wcs",
                &proj_arg,
                "--setup",
                "0",
                "--origin",
                "stock-box-point",
                "--anchor",
                "totally_invalid_anchor",
            ]),
            InvalidCamParamKind::HeightExpression => run_cli(&[
                "op",
                "edit",
                &proj_arg,
                "--setup",
                "0",
                "--op",
                "0",
                "--bottom",
                "not_a_valid_height_ref",
            ]),
            InvalidCamParamKind::CutterKind => run_cli(&[
                "tools",
                "add",
                "--project",
                &proj_arg,
                "--type",
                "bogus_cutter_type",
                "--diameter",
                "6.0",
            ]),
            InvalidCamParamKind::NonPositiveRpm => run_cli(&[
                "op", "edit", &proj_arg, "--setup", "0", "--op", "0", "--rpm", "0",
            ]),
        };
        Ok(CrossSurfaceParityOutcome::InvalidParamRejected(
            P50ParamRejectOutcome {
                kind,
                rejected: !out.success(),
                error_message: format!("{}{}", out.stderr, out.stdout),
            },
        ))
    }

    fn cli_query_sample_catalog_slugs(&mut self) -> Result<CrossSurfaceParityOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("bdd_cli_p50_samples")?;
        let dummy_out = dir.join("probe.step");
        let dummy_arg = dummy_out.to_string_lossy().to_string();

        // Invoke real `generate-sample-step --tutorial` with an unknown token to extract the live
        // CLI `SampleCatalog::tutorial_slugs()` listing, plus resolve a legacy alias on disk.
        let probe = run_cli(&[
            "generate-sample-step",
            &dummy_arg,
            "--tutorial",
            "__p50_slug_probe__",
        ]);
        let combined = format!("{}{}", probe.stderr, probe.stdout);

        let mut drift_errors = Vec::new();
        let mut seen = BTreeSet::new();
        for g in GALLERY_CATALOG {
            let spec = g.id.spec();
            if !seen.insert(spec.canonical_slug) {
                drift_errors.push(format!("duplicate gallery slug '{}'", spec.canonical_slug));
            }
            if !combined.contains(spec.canonical_slug) {
                drift_errors.push(format!(
                    "CLI generate-sample-step tutorial list missing canonical gallery slug '{}'",
                    spec.canonical_slug
                ));
            }
        }

        // Verify a representative legacy alias actually generates via CLI subprocess.
        let mut aliases_checked = 0usize;
        let mut all_aliases_resolved = true;
        if let Some((spec, alias)) = SAMPLE_CATALOG
            .iter()
            .find_map(|s| s.aliases.first().map(|&a| (s, a)))
        {
            let alias_out = dir.join("alias_probe.step");
            let alias_arg = alias_out.to_string_lossy().to_string();
            let res = run_cli(&["generate-sample-step", &alias_arg, "--tutorial", alias]);
            aliases_checked += 1;
            if !res.success() || SampleCatalog::find_by_slug(alias) != Some(spec.id) {
                all_aliases_resolved = false;
                drift_errors.push(format!(
                    "CLI legacy alias '{alias}' failed to resolve to '{}' (stderr: {})",
                    spec.canonical_slug, res.stderr
                ));
            }
        }

        for spec in SAMPLE_CATALOG {
            for &alias in spec.aliases {
                aliases_checked += 1;
                if SampleCatalog::find_by_slug(alias) != Some(spec.id) {
                    all_aliases_resolved = false;
                    drift_errors.push(format!("catalog alias '{alias}' failed lookup"));
                }
            }
        }

        Ok(CrossSurfaceParityOutcome::SampleCatalogQueried(
            P50SampleCatalogObs {
                gallery_count: GALLERY_CATALOG.len(),
                canonical_slug_count: SAMPLE_CATALOG.len(),
                unique_canonical_slugs: seen.len(),
                aliases_checked,
                all_aliases_resolved,
                drift_errors,
            },
        ))
    }

    fn cli_add_out_of_range_plate_clamp(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        strap_length_mm: f64,
        nose_overhang_mm: f64,
    ) -> Result<CrossSurfaceParityOutcome, StepError> {
        let (_dir, proj_path) = materialize_p50_cli_workspace(
            &mut self.workspaces,
            "bdd_cli_p50_clamp",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let s_arg = setup_idx.to_string();
        let f_arg = fixture_idx.to_string();
        let strap_arg = format!("{strap_length_mm:.2},16.0,10.0");
        let nose_arg = format!("{nose_overhang_mm:.2}");

        let _ = run_cli_ok(
            &[
                "workholding",
                "add-plate-clamp",
                &proj_arg,
                "--setup",
                &s_arg,
                "--fixture",
                &f_arg,
                "--grid",
                "0,0",
                "--strap",
                &strap_arg,
                "--nose",
                &nose_arg,
                "--snap",
                "--json",
            ],
            "workholding add-plate-clamp",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let clamp_count = match &project.setups[setup_idx].fixtures[fixture_idx].kind {
            chip_cam::FixtureKind::FixturePlate { clamps, .. } => clamps.len(),
            _ => 0,
        };
        Ok(CrossSurfaceParityOutcome::OutOfRangePlateClampAdded { clamp_count })
    }
}
