//! Phase 56 (`p56-m5`) `CliDriver` implementations exercising real `chipcutter` CLI commands
//! (`workholding add-model|remove|flip-jig|soft-jaws|plate-flip-wizard|add-pin`,
//! `setup set-part-pose|set-model-pose|arrange-parts|align-parts|pattern-parts|nest-sheet`) over
//! scoped temp workspaces.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::OperationStatus;
use chip_project::ProjectDocument;
use serde::Deserialize;

use super::{CliDriver, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind, load_part_cads_from_files, not_applicable,
        workholding_placement_commands_types::{
            P56FixtureFaultObs, P56PlacementFaultObs, P56PlateFaultObs, PlateHardwareSnapshot,
            WorkholdingPlacementCommandOutcome, WorkholdingPlacementCommandRequest,
            snapshot_setup_fixtures, snapshot_setup_placements,
        },
    },
    registry::StepError,
    steps::params::{
        PlacementFault, PlateHardwareFault, WorkholdingFixtureFault, WorkholdingWizardKind,
    },
};

#[derive(Debug, Deserialize)]
struct CliInvalidationResp {
    #[serde(default)]
    invalidated_setup_ids: Vec<String>,
    #[serde(default)]
    invalidated_op_ids: Vec<String>,
}

fn snapshot_statuses(project: &ProjectDocument) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
}

fn restore_unaffected_statuses(
    reloaded: &mut ProjectDocument,
    prev: &HashMap<(String, String), OperationStatus>,
    dirty_setup_ids: &HashSet<String>,
    dirty_op_ids: &HashSet<String>,
) {
    for setup in &mut reloaded.setups {
        let whole_setup_dirty = dirty_setup_ids.contains(&setup.id);
        for op in &mut setup.operations {
            if whole_setup_dirty || dirty_op_ids.contains(&op.id) {
                op.runtime_status = OperationStatus::Dirty;
            } else if let Some(status) = prev.get(&(setup.id.clone(), op.id.clone())) {
                op.runtime_status = status.clone();
            } else {
                op.runtime_status = OperationStatus::Dirty;
            }
        }
    }
}

fn collect_new_op_ids(before: &ProjectDocument, after: &ProjectDocument) -> Vec<String> {
    let prev_ids: HashSet<String> = before
        .setups
        .iter()
        .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
        .collect();
    after
        .setups
        .iter()
        .flat_map(|s| s.operations.iter().map(|o| o.id.clone()))
        .filter(|id| !prev_ids.contains(id))
        .collect()
}

impl CliDriver {
    pub(super) fn p56_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: WorkholdingPlacementCommandRequest,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        match req {
            WorkholdingPlacementCommandRequest::Undo => Err(not_applicable(
                DriverKind::Cli,
                "standalone CLI invocations are stateless and do not maintain an interactive Undo stack",
            )),
            WorkholdingPlacementCommandRequest::AddRotaryChuckFixture { .. } => {
                Err(not_applicable(
                    DriverKind::Cli,
                    "chipcutter workholding add-rotary uses catalog presets without custom chuck diameter/length overrides",
                ))
            }
            WorkholdingPlacementCommandRequest::DuplicateFixture { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding CLI does not expose a duplicate-fixture subcommand",
            )),
            WorkholdingPlacementCommandRequest::ReorderFixture { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding CLI does not expose a reorder-fixture subcommand",
            )),
            WorkholdingPlacementCommandRequest::AddPlateClamp { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding add-plate-clamp inherits plate bolt diameter without an independent --bolt-diameter override",
            )),
            WorkholdingPlacementCommandRequest::MovePlateLocatingPin { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding CLI does not expose an in-place plate pin edit subcommand",
            )),
            WorkholdingPlacementCommandRequest::RemovePlateHardware { .. } => Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding remove removes whole fixtures rather than individual plate hardware items",
            )),
            WorkholdingPlacementCommandRequest::AddCustomModelFixture {
                setup_idx,
                fixture_file_name,
                ..
            } => self.p56_cli_add_custom_model_fixture(
                project,
                model_files,
                setup_idx,
                &fixture_file_name,
            ),
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => self.p56_cli_remove_fixture(project, model_files, setup_idx, fixture_idx),
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
                self.p56_cli_fixture_fault(project, model_files, setup_idx, fault)
            }
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => self.p56_cli_run_wizard(project, model_files, setup_idx, wizard_kind),
            WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
                setup_idx,
                fixture_idx,
                fault,
            } => self.p56_cli_plate_fault(project, model_files, setup_idx, fixture_idx, fault),
            WorkholdingPlacementCommandRequest::SetMirroredPartPlacement {
                setup_idx,
                model_id,
                shift_x_mm,
                shift_y_mm,
            } => self.p56_cli_mirrored_part_pose(
                project,
                model_files,
                setup_idx,
                &model_id,
                shift_x_mm,
                shift_y_mm,
            ),
            WorkholdingPlacementCommandRequest::SetSetupModelPoseTranslation {
                setup_idx,
                pose_x_mm,
                pose_y_mm,
            } => self.p56_cli_model_pose(project, model_files, setup_idx, pose_x_mm, pose_y_mm),
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => self.p56_cli_arrange_parts(
                project,
                model_files,
                setup_idx,
                gap_mm,
                max_row_width_mm,
            ),
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                self.p56_cli_align_parts(project, model_files, setup_idx)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => self.p56_cli_mirror_xy(project, model_files, setup_idx, &model_id, mirror_gap_mm),
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                self.p56_cli_clear_patterns(project, model_files, setup_idx)
            }
            WorkholdingPlacementCommandRequest::NestSheetCopies {
                setup_idx,
                model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            } => self.p56_cli_nest_sheet(
                project,
                model_files,
                setup_idx,
                &model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            ),
            WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
                setup_idx,
                model_id,
                fault,
            } => self.p56_cli_placement_fault(project, model_files, setup_idx, &model_id, fault),
        }
    }

    fn p56_cli_add_custom_model_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_file_name: &str,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_add_mod", project, None, Some(model_files))?;
        let model_path = dir.as_path().join(fixture_file_name);
        let proj_arg = proj_path.to_string_lossy().to_string();
        let mod_arg = model_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &[
                "workholding",
                "add-model",
                &proj_arg,
                &mod_arg,
                "--setup",
                &setup_id,
                "--json",
            ],
            "workholding add-model",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "workholding add-model --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_remove_fixture(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_rm_fix", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &[
                "workholding",
                "remove",
                &proj_arg,
                "--setup",
                &setup_id,
                "--id",
                &fixture_id,
                "--json",
            ],
            "workholding remove",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "workholding remove --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_fixture_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fault: WorkholdingFixtureFault,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        if matches!(
            fault,
            WorkholdingFixtureFault::DuplicateFixtureId
                | WorkholdingFixtureFault::OutOfRangeReorderSlot
        ) {
            return Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding CLI auto-generates fixture IDs and does not expose fixture reorder",
            ));
        }
        let before = snapshot_setup_fixtures(project, setup_idx);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p56_fix_fault",
            project,
            None,
            Some(model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let args: Vec<String> = match fault {
            WorkholdingFixtureFault::OutOfRangeFixtureIndex => vec![
                "workholding".into(),
                "remove".into(),
                proj_arg,
                "--setup".into(),
                setup_id,
                "--id".into(),
                "999".into(),
            ],
            WorkholdingFixtureFault::BlankFixtureName => vec![
                "workholding".into(),
                "add-vise".into(),
                proj_arg,
                "--setup".into(),
                setup_id,
                "--name".into(),
                "   ".into(),
            ],
            _ => unreachable!(),
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&arg_refs);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = snapshot_setup_fixtures(&reloaded, setup_idx);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::FixtureFault(
            P56FixtureFaultObs {
                fault,
                rejected: out.exit_code != 0,
                error_message: format!("{}{}", out.stderr, out.stdout),
                before,
                after,
            },
        ))
    }

    fn p56_cli_run_wizard(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        wizard_kind: WorkholdingWizardKind,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let before_doc = project.clone();
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_wiz", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let args: Vec<&str> = match wizard_kind {
            WorkholdingWizardKind::FlipJig => vec![
                "workholding",
                "flip-jig",
                &proj_arg,
                "--setup",
                &setup_id,
                "--json",
            ],
            WorkholdingWizardKind::SoftJaw => vec![
                "workholding",
                "soft-jaws",
                &proj_arg,
                "--setup",
                &setup_id,
                "--add-setup",
                "--json",
            ],
            WorkholdingWizardKind::FixturePlate => vec![
                "workholding",
                "plate-flip-wizard",
                &proj_arg,
                "--setup",
                &setup_id,
                "--json",
            ],
        };
        let _ = run_cli_ok(&args, "workholding wizard")?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let created_op_ids = collect_new_op_ids(&before_doc, &reloaded);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids })
    }

    fn p56_cli_plate_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        fixture_idx: usize,
        fault: PlateHardwareFault,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        if matches!(
            fault,
            PlateHardwareFault::DuplicateHardwareId | PlateHardwareFault::UnknownHardwareId
        ) {
            return Err(not_applicable(
                DriverKind::Cli,
                "chipcutter workholding add-pin auto-generates pin IDs and workholding remove does not target individual plate hardware",
            ));
        }
        let before = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
        let setup_id = project.setups[setup_idx].id.clone();
        let fixture_id = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p56_plate_fault",
            project,
            None,
            Some(model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let grid = match fault {
            PlateHardwareFault::OutOfBoundsPlateSlot => "99,99",
            PlateHardwareFault::WrongPlateHoleKind => "2,0",
            _ => unreachable!(),
        };
        let out = run_cli(&[
            "workholding",
            "add-pin",
            &proj_arg,
            "--setup",
            &setup_id,
            "--fixture",
            &fixture_id,
            "--grid",
            grid,
        ]);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = PlateHardwareSnapshot::from_project(&reloaded, setup_idx, fixture_idx);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::PlateFault(
            P56PlateFaultObs {
                fault,
                rejected: out.exit_code != 0,
                error_message: format!("{}{}", out.stderr, out.stdout),
                before,
                after,
            },
        ))
    }

    fn p56_cli_mirrored_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        shift_x_mm: f64,
        shift_y_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p56_part_pose",
            project,
            None,
            Some(model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let tr = format!("{shift_x_mm:.6},{shift_y_mm:.6},0.0");
        let out = run_cli_ok(
            &[
                "setup",
                "set-part-pose",
                &proj_arg,
                "--setup",
                &setup_id,
                "--part",
                model_id,
                "--mirror-x",
                "--translate",
                &tr,
                "--json",
            ],
            "setup set-part-pose",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "setup set-part-pose --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        let part_cads = load_part_cads_from_files(&reloaded, model_files)?;
        let (min_mm, max_mm) = reloaded.setups[setup_idx]
            .part_placements
            .iter()
            .find(|p| p.model_id == model_id)
            .and_then(|pl| {
                part_cads.get(model_id).map(|doc| {
                    let bb = pl.posed_aabb_for_doc(doc, &[]);
                    (
                        [bb.min.x, bb.min.y, bb.min.z],
                        [bb.max.x, bb.max.y, bb.max.z],
                    )
                })
            })
            .map_or((None, None), |(mn, mx)| (Some(mn), Some(mx)));
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::MirroredPartPlaced {
            posed_aabb_min_mm: min_mm,
            posed_aabb_max_mm: max_mm,
        })
    }

    fn p56_cli_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        pose_x_mm: f64,
        pose_y_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p56_mod_pose",
            project,
            None,
            Some(model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let px = format!("{pose_x_mm:.6}");
        let py = format!("{pose_y_mm:.6}");
        let out = run_cli_ok(
            &[
                "setup",
                "set-model-pose",
                &proj_arg,
                "--setup",
                &setup_id,
                "--move-x",
                &px,
                "--move-y",
                &py,
                "--json",
            ],
            "setup set-model-pose",
        )?;
        let inv: CliInvalidationResp = parse_cli_json(&out, "setup set-model-pose --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let ds: HashSet<String> = inv.invalidated_setup_ids.into_iter().collect();
        let do_: HashSet<String> = inv.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &ds, &do_);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_arrange_parts(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        gap_mm: f64,
        max_row_width_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_arr", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let gap_s = format!("{gap_mm:.6}");
        let mw_s = format!("{max_row_width_mm:.6}");
        let _ = run_cli_ok(
            &[
                "setup",
                "arrange-parts",
                &proj_arg,
                "--setup",
                &setup_id,
                "--mode",
                "grid-xy",
                "--gap",
                &gap_s,
                "--max-row-width",
                &mw_s,
                "--json",
            ],
            "setup arrange-parts",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_align_parts(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_align", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let _ = run_cli_ok(
            &[
                "setup",
                "align-parts",
                &proj_arg,
                "--setup",
                &setup_id,
                "--align",
                "center-y",
                "--json",
            ],
            "setup align-parts",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_mirror_xy(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        mirror_gap_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_mxy", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let offset_s = format!("{:.6}", -0.5 * mirror_gap_mm);
        let _ = run_cli_ok(
            &[
                "setup",
                "pattern-parts",
                &proj_arg,
                "--setup",
                &setup_id,
                "--mode",
                "mirror-xy",
                "--source-part",
                model_id,
                "--offset",
                &offset_s,
                "--json",
            ],
            "setup pattern-parts mirror-xy",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_clear_patterns(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_clr", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let _ = run_cli_ok(
            &[
                "setup",
                "pattern-parts",
                &proj_arg,
                "--setup",
                &setup_id,
                "--clear",
                "--json",
            ],
            "setup pattern-parts --clear",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    #[allow(clippy::too_many_arguments)]
    fn p56_cli_nest_sheet(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        copy_count: u32,
        gap_mm: f64,
        sheet_width_mm: f64,
        sheet_height_mm: f64,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p56_nest", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let sw = format!("{sheet_width_mm:.6}");
        let sh = format!("{sheet_height_mm:.6}");
        let gap = format!("{gap_mm:.6}");
        let qty = format!("{model_id}={copy_count}");
        let _ = run_cli_ok(
            &[
                "setup",
                "nest-sheet",
                &proj_arg,
                "--setup",
                &setup_id,
                "--sheet-width",
                &sw,
                "--sheet-height",
                &sh,
                "--margin",
                "5.0",
                "--part-spacing",
                &gap,
                "--qty",
                &qty,
                "--sync-stock",
                "--json",
            ],
            "setup nest-sheet",
        )?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        Ok(WorkholdingPlacementCommandOutcome::Done)
    }

    fn p56_cli_placement_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        model_id: &str,
        fault: PlacementFault,
    ) -> Result<WorkholdingPlacementCommandOutcome, StepError> {
        let before = snapshot_setup_placements(project, setup_idx);
        let setup_id = project.setups[setup_idx].id.clone();
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_p56_pl_fault",
            project,
            None,
            Some(model_files),
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let qty_arg = format!("{model_id}=1");
        let args: Vec<&str> = match fault {
            PlacementFault::NonFinitePartPose => vec![
                "setup",
                "set-part-pose",
                &proj_arg,
                "--setup",
                &setup_id,
                "--part",
                model_id,
                "--translate",
                "NaN,0,0",
            ],
            PlacementFault::NegativeArrangeSpacing => vec![
                "setup",
                "arrange-parts",
                &proj_arg,
                "--setup",
                &setup_id,
                "--mode",
                "grid-xy",
                "--gap",
                "-5.0",
                "--max-row-width",
                "200.0",
            ],
            PlacementFault::UnknownPatternId => vec![
                "setup",
                "pattern-parts",
                &proj_arg,
                "--setup",
                &setup_id,
                "--clear",
                "--pattern-id",
                "nonexistent_pattern_999",
            ],
            PlacementFault::OversizedSheetNestPart => vec![
                "setup",
                "nest-sheet",
                &proj_arg,
                "--setup",
                &setup_id,
                "--sheet-width",
                "10.0",
                "--sheet-height",
                "10.0",
                "--margin",
                "2.0",
                "--part-spacing",
                "2.0",
                "--qty",
                &qty_arg,
            ],
        };
        let out = run_cli(&args);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = snapshot_setup_placements(&reloaded, setup_idx);
        *project = reloaded;
        Ok(WorkholdingPlacementCommandOutcome::PlacementFault(
            P56PlacementFaultObs {
                fault,
                rejected: out.exit_code != 0,
                error_message: format!("{}{}", out.stderr, out.stdout),
                before,
                after,
            },
        ))
    }
}
