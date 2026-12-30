//! `CliDriver` implementations exercising real `chipcutter` CLI commands
//! (`workholding add-model|remove|flip-jig|soft-jaws|plate-flip-wizard|add-pin`,
//! `setup set-part-pose|set-model-pose|arrange-parts|align-parts|pattern-parts|nest-sheet`) over
//! scoped temp workspaces.

use std::collections::BTreeMap;

use chip_project::ProjectDocument;

use super::{CliDriver, reload_project, run_cli_ok};
use crate::{
    driver::{
        DriverKind,
        json_dto_shared::collect_new_op_ids,
        load_part_cads_from_files, not_applicable,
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

impl CliDriver {
    fn run_cli_p56_reload(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        label: &str,
        build_args: impl FnOnce(&str) -> Vec<String>,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_models(prefix, project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_args(&proj_arg);
        let _ = run_cli_ok(&owned, label)?;
        *project = reload_project(&proj_path, label)?;
        Ok(())
    }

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
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p56_add_mod",
                    project,
                    model_files,
                    "workholding add-model",
                    |dir, p| {
                        let m = dir.join(&fixture_file_name).to_string_lossy().to_string();
                        cli_args!["workholding", "add-model", p, &m, "--setup", &sid, "--json"]
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::RemoveFixture {
                setup_idx,
                fixture_idx,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p56_rm_fix",
                    project,
                    model_files,
                    "workholding remove",
                    |_, p| cli_args!("workholding" "remove" p "--setup" sid "--id" fid "--json"),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault } => {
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
                let sid = project.setups[setup_idx].id.clone();
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p56_fix_fault",
                    project,
                    model_files,
                    |_, p| match fault {
                        WorkholdingFixtureFault::OutOfRangeFixtureIndex => {
                            cli_args!["workholding", "remove", p, "--setup", &sid, "--id", "999"]
                        }
                        WorkholdingFixtureFault::BlankFixtureName => {
                            cli_args!("workholding" "add-vise" p "--setup" sid "--name" "   ")
                        }
                        _ => unreachable!(),
                    },
                )?;
                let after = snapshot_setup_fixtures(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::FixtureFault(
                    P56FixtureFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
            WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
                setup_idx,
                wizard_kind,
            } => {
                let before_doc = project.clone();
                let sid = project.setups[setup_idx].id.clone();
                self.run_cli_p56_reload(
                    "bdd_cli_p56_wiz",
                    project,
                    model_files,
                    "workholding wizard",
                    |p| match wizard_kind {
                        WorkholdingWizardKind::FlipJig => {
                            cli_args!["workholding", "flip-jig", p, "--setup", &sid, "--json"]
                        }
                        WorkholdingWizardKind::SoftJaw => cli_args!("workholding" "soft-jaws" p "--setup" sid "--add-setup" "--json"),
                        WorkholdingWizardKind::FixturePlate => cli_args!("workholding" "plate-flip-wizard" p "--setup" sid "--json"),
                    },
                )?;
                let created_op_ids = collect_new_op_ids(&before_doc, project);
                Ok(WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids })
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
                setup_idx,
                fixture_idx,
                fault,
            } => {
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
                let sid = project.setups[setup_idx].id.clone();
                let fid = project.setups[setup_idx].fixtures[fixture_idx].id.clone();
                let grid = match fault {
                    PlateHardwareFault::OutOfBoundsPlateSlot => "99,99",
                    PlateHardwareFault::WrongPlateHoleKind => "2,0",
                    _ => unreachable!(),
                };
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p56_plate_fault",
                    project,
                    model_files,
                    |_, p| {
                        cli_args!("workholding" "add-pin" p "--setup" sid "--fixture" fid "--grid" grid)
                    },
                )?;
                let after = PlateHardwareSnapshot::from_project(project, setup_idx, fixture_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlateFault(
                    P56PlateFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
            WorkholdingPlacementCommandRequest::SetMirroredPartPlacement {
                setup_idx,
                model_id,
                shift_x_mm,
                shift_y_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let tr = format!("{shift_x_mm:.6},{shift_y_mm:.6},0.0");
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p56_part_pose",
                    project,
                    model_files,
                    "setup set-part-pose",
                    |_, p| {
                        cli_args!("setup" "set-part-pose" p "--setup" sid "--part" model_id "--mirror-x" "--translate" tr "--json")
                    },
                )?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let (min_mm, max_mm) = project.setups[setup_idx]
                    .part_placements
                    .iter()
                    .find(|p| p.model_id == model_id)
                    .and_then(|pl| {
                        part_cads.get(&model_id).map(|doc| {
                            let bb = pl.posed_aabb_for_doc(doc, &[]);
                            (
                                [bb.min.x, bb.min.y, bb.min.z],
                                [bb.max.x, bb.max.y, bb.max.z],
                            )
                        })
                    })
                    .map_or((None, None), |(mn, mx)| (Some(mn), Some(mx)));
                Ok(WorkholdingPlacementCommandOutcome::MirroredPartPlaced {
                    posed_aabb_min_mm: min_mm,
                    posed_aabb_max_mm: max_mm,
                })
            }
            WorkholdingPlacementCommandRequest::SetSetupModelPoseTranslation {
                setup_idx,
                pose_x_mm,
                pose_y_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let (px, py) = (format!("{pose_x_mm:.6}"), format!("{pose_y_mm:.6}"));
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p56_mod_pose",
                    project,
                    model_files,
                    "setup set-model-pose",
                    |_, p| {
                        cli_args!("setup" "set-model-pose" p "--setup" sid "--move-x" px "--move-y" py "--json")
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
                setup_idx,
                gap_mm,
                max_row_width_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let (gap, mw) = (format!("{gap_mm:.6}"), format!("{max_row_width_mm:.6}"));
                self.run_cli_p56_reload(
                    "bdd_cli_p56_arr",
                    project,
                    model_files,
                    "setup arrange-parts",
                    |p| {
                        cli_args!("setup" "arrange-parts" p "--setup" sid "--mode" "grid-xy" "--gap" gap "--max-row-width" mw "--json")
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx } => {
                let sid = project.setups[setup_idx].id.clone();
                self.run_cli_p56_reload(
                    "bdd_cli_p56_align",
                    project,
                    model_files,
                    "setup align-parts",
                    |p| {
                        cli_args!("setup" "align-parts" p "--setup" sid "--align" "center-y" "--json")
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
                setup_idx,
                model_id,
                mirror_gap_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let off = format!("{:.6}", -0.5 * mirror_gap_mm);
                self.run_cli_p56_reload(
                    "bdd_cli_p56_mxy",
                    project,
                    model_files,
                    "setup pattern-parts mirror-xy",
                    |p| {
                        cli_args!("setup" "pattern-parts" p "--setup" sid "--mode" "mirror-xy" "--source-part" model_id "--offset" off "--json")
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx } => {
                let sid = project.setups[setup_idx].id.clone();
                self.run_cli_p56_reload(
                    "bdd_cli_p56_clr",
                    project,
                    model_files,
                    "setup pattern-parts --clear",
                    |p| cli_args!("setup" "pattern-parts" p "--setup" sid "--clear" "--json"),
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::NestSheetCopies {
                setup_idx,
                model_id,
                copy_count,
                gap_mm,
                sheet_width_mm,
                sheet_height_mm,
            } => {
                let sid = project.setups[setup_idx].id.clone();
                let (sw, sh, gap, qty) = (
                    format!("{sheet_width_mm:.6}"),
                    format!("{sheet_height_mm:.6}"),
                    format!("{gap_mm:.6}"),
                    format!("{model_id}={copy_count}"),
                );
                self.run_cli_p56_reload(
                    "bdd_cli_p56_nest",
                    project,
                    model_files,
                    "setup nest-sheet",
                    |p| {
                        cli_args!("setup" "nest-sheet" p "--setup" sid "--sheet-width" sw "--sheet-height" sh "--margin" "5.0" "--part-spacing" gap "--qty" qty "--sync-stock" "--json")
                    },
                )?;
                Ok(WorkholdingPlacementCommandOutcome::Done)
            }
            WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
                setup_idx,
                model_id,
                fault,
            } => {
                let before = snapshot_setup_placements(project, setup_idx);
                let sid = project.setups[setup_idx].id.clone();
                let qty_arg = format!("{model_id}=1");
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p56_pl_fault",
                    project,
                    model_files,
                    |_, p| match fault {
                        PlacementFault::NonFinitePartPose => cli_args!("setup" "set-part-pose" p "--setup" sid "--part" model_id "--translate" "NaN,0,0"),
                        PlacementFault::NegativeArrangeSpacing => cli_args!("setup" "arrange-parts" p "--setup" sid "--mode" "grid-xy" "--gap" "-5.0" "--max-row-width" "200.0"),
                        PlacementFault::UnknownPatternId => cli_args!("setup" "pattern-parts" p "--setup" sid "--clear" "--pattern-id" "nonexistent_pattern_999"),
                        PlacementFault::OversizedSheetNestPart => cli_args!("setup" "nest-sheet" p "--setup" sid "--sheet-width" "10.0" "--sheet-height" "10.0" "--margin" "2.0" "--part-spacing" "2.0" "--qty" qty_arg),
                    },
                )?;
                let after = snapshot_setup_placements(project, setup_idx);
                Ok(WorkholdingPlacementCommandOutcome::PlacementFault(
                    P56PlacementFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }
        }
    }
}
