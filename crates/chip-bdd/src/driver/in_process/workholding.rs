//! Workholding fixtures, flip-jig & soft-jaw wizards, modular fixture plates, and probed pin WCS
//! in-process actions plus shared plate-inspection helpers.

use chip_cad::CadDocument;
use chip_cam::{
    Block123Layout, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlateSlotIssue, GridCoord, InceptionJawMode, ParallelsSpec, PinWcsZDatum,
    SetupBlock123Spec, VBlockSpec, VisePreset, WcsOriginMode, validate_fixture_plate_slots,
};
use chip_math::DVec2;
use chip_project::{
    CommandOutcome, FixturePlateWorkflowConfig, FlipJigConfig, ModelEntry, ProjectCommand,
    ProjectDocument, ProjectSession, ProjectValidationReport, QueryContext, SoftJawConfig,
    build_soft_jaw_plan, build_two_sided_flip_jig, compute_sha256_hex, validate_project,
};

use crate::{
    driver::{
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverFlipJigOutcome,
        DriverPlateFlipOutcome, DriverProbedPinDatum, DriverSoftJawOutcome,
        in_process::InProcessDriver,
    },
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn add_workholding_fixtures_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        let fix_sha = compute_sha256_hex(b"fixture_tombstone_geometry_placeholder");
        project.models.push(ModelEntry::new_fixture(
            fixture_model_id,
            "tombstone_fixture.step",
            &fix_sha,
        ));

        let setup = &mut project.setups[0];
        setup
            .fixtures
            .push(FixtureBody::default_vise("fix_vise", "Shop Vise"));
        setup.fixtures.push(FixtureBody::default_toe_clamp(
            "fix_clamp",
            "Outer Toe Clamp",
            clamp_xy,
            0.0,
        ));
        setup.fixtures.push(FixtureBody::default_spoilboard(
            "fix_spoilboard",
            "Sacrificial Spoilboard",
        ));
        setup.fixtures.push(FixtureBody::default_imported_model(
            "fix_imported",
            "Imported Tombstone",
            fixture_model_id,
        ));

        Ok(validate_project(project, None, Some(cad_doc)))
    }

    pub(super) fn run_flip_jig_wizard_impl(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        let plan = build_two_sided_flip_jig(
            cad_doc,
            &project.setups[0],
            &project.sketches,
            project.display_units,
            config,
        )
        .map_err(|e| StepError::Execution(format!("build_two_sided_flip_jig failed: {e}")))?;

        Ok(DriverFlipJigOutcome {
            pin_centers_setup1_wcs: plan.pin_centers_setup1_wcs.clone(),
            flip_axis: plan.flip_axis,
            flip_centerline_mm: plan.flip_centerline_mm,
            min_part_clearance_mm: plan.min_part_clearance_mm,
            max_symmetry_error_mm: plan.max_symmetry_error_mm,
            pin_sketch_entity_count: plan.pin_sketch.entities.len(),
            setup2_flip: plan.setup2_flip.clone(),
            plan: Some(plan),
        })
    }

    pub(super) fn run_soft_jaw_wizard_impl(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        let plan = build_soft_jaw_plan(
            cad_doc,
            &project.setups[0],
            &project.sketches,
            project.display_units,
            config,
        )
        .map_err(|e| StepError::Execution(format!("build_soft_jaw_plan failed: {e}")))?;

        Ok(DriverSoftJawOutcome {
            machining_setup: plan.machining_setup.clone(),
            pocket_sketch: plan.pocket_sketch.clone(),
            has_both_pockets: !plan.fixed_pocket_2d.is_empty()
                && !plan.movable_pocket_2d.is_empty(),
            fixed_jaw_stl: plan.fixed_jaw_stl.clone(),
            movable_jaw_stl: plan.movable_jaw_stl.clone(),
            fixed_jaw_triangle_count: plan.fixed_jaw_triangle_count,
            movable_jaw_triangle_count: plan.movable_jaw_triangle_count,
            plan: Some(plan),
        })
    }

    pub(super) fn add_fixture_plate_with_hardware_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let f_idx = match session.execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(FixtureBody::default_fixture_plate(
                String::new(),
                req.preset.short_name().to_string(),
                req.preset,
            )),
            register_fixture_model: None,
            undo_label: None,
        }) {
            Ok(CommandOutcome::FixtureAdded { fixture_idx, .. }) => fixture_idx,
            Ok(other) => {
                let (doc, history) = session.into_parts();
                *project = doc;
                self.undo_history = history;
                return Err(StepError::Execution(format!(
                    "unexpected AddFixture outcome: {other:?}"
                )));
            }
            Err(e) => {
                let (doc, history) = session.into_parts();
                *project = doc;
                self.undo_history = history;
                return Err(StepError::Execution(format!(
                    "failed to add fixture plate to setup {setup_idx}: {e}"
                )));
            }
        };

        // Test incompatible slot rejection on an isolated scratch session without polluting `project`
        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            let mut scratch = ProjectSession::new(session.doc().clone());
            scratch
                .execute(ProjectCommand::AddPlateDowelPin {
                    setup_idx,
                    fixture_idx: f_idx,
                    pin: FixturePlatePin::new("", "Invalid Slot Pin", bad_grid, 6.0, 6.0, false),
                    snap_to_nearest_valid: false,
                })
                .is_err()
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            let mut scratch = ProjectSession::new(session.doc().clone());
            scratch
                .execute(ProjectCommand::AddPlateClamp {
                    setup_idx,
                    fixture_idx: f_idx,
                    clamp: FixturePlateClamp::default_at(
                        "",
                        "Invalid Slot Clamp",
                        bad_grid,
                        0.0,
                        6.0,
                    ),
                    snap_to_nearest_valid: false,
                })
                .is_err()
        } else {
            false
        };

        for pin in &req.pins {
            if let Err(e) = session.execute(ProjectCommand::AddPlateDowelPin {
                setup_idx,
                fixture_idx: f_idx,
                pin: pin.clone(),
                snap_to_nearest_valid: req.snap_to_nearest_valid,
            }) {
                let (doc, history) = session.into_parts();
                *project = doc;
                self.undo_history = history;
                return Err(StepError::Execution(format!(
                    "failed to add dowel pin '{}': {e}",
                    pin.name
                )));
            }
        }
        for clamp in &req.clamps {
            if let Err(e) = session.execute(ProjectCommand::AddPlateClamp {
                setup_idx,
                fixture_idx: f_idx,
                clamp: clamp.clone(),
                snap_to_nearest_valid: req.snap_to_nearest_valid,
            }) {
                let (doc, history) = session.into_parts();
                *project = doc;
                self.undo_history = history;
                return Err(StepError::Execution(format!(
                    "failed to add plate clamp '{}': {e}",
                    clamp.name
                )));
            }
        }

        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;

        let validation_report = validate_project(project, None, Some(cad_doc));
        build_fixture_plate_summary(
            project,
            setup_idx,
            f_idx,
            invalid_pin_rejected,
            invalid_clamp_rejected,
            validation_report,
        )
    }

    pub(super) fn set_probed_pin_wcs_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError> {
        let setup = project
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin {
            setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                fixture_id: fixture_id.to_string(),
                pin_id: pin_id.to_string(),
                z_datum,
            };
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
        setup.emit_probe_datum_macro = emit_probe_datum_macro;

        let qctx = chip_project::QueryContext::empty().with_primary_cad(cad_doc);
        let insp = match chip_project::ProjectSession::new(project.clone())
            .query(
                chip_project::ProjectQuery::InspectSetup { setup_idx },
                &qctx,
            )
            .map_err(|e| StepError::Execution(format!("resolve setup #{setup_idx}: {e}")))?
        {
            chip_project::QueryOutcome::SetupInspection(rep) => rep,
            _ => {
                return Err(StepError::Execution(
                    "unexpected QueryOutcome for InspectSetup".to_string(),
                ));
            }
        };
        let datum = insp.probed_pin_datum.ok_or_else(|| {
            StepError::Assertion("setup inspection missing probed_pin_datum summary".to_string())
        })?;
        Ok(DriverProbedPinDatum {
            datum,
            emit_probe_datum_macro: project.setups[setup_idx].emit_probe_datum_macro,
        })
    }

    pub(super) fn run_fixture_plate_flip_wizard_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let ctx = QueryContext::empty().with_primary_cad(cad_doc);
        let res = session.execute_with_context(
            ProjectCommand::ApplyFixturePlateWizard {
                setup_idx,
                config: Box::new(config.clone()),
            },
            &ctx,
        );
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        let (
            report,
            grid_pitch_mm,
            pin_spacing_mm,
            max_flip_alignment_error_mm,
            pin_grid_coords,
            setup2_pin_grid_coords,
            clamp_grid_coords,
        ) = match res.map_err(|e| StepError::Execution(format!("ApplyFixturePlateWizard: {e}")))? {
            CommandOutcome::FixturePlateWizardApplied {
                report,
                grid_pitch_mm,
                pin_spacing_mm,
                max_flip_alignment_error_mm,
                pin_grid_coords,
                setup2_pin_grid_coords,
                clamp_grid_coords,
                ..
            } => (
                report,
                grid_pitch_mm,
                pin_spacing_mm,
                max_flip_alignment_error_mm,
                pin_grid_coords
                    .into_iter()
                    .map(|[c, r]| GridCoord::new(c, r))
                    .collect(),
                setup2_pin_grid_coords
                    .into_iter()
                    .map(|[c, r]| GridCoord::new(c, r))
                    .collect(),
                clamp_grid_coords
                    .into_iter()
                    .map(|[c, r]| GridCoord::new(c, r))
                    .collect(),
            ),
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected ApplyFixturePlateWizard outcome: {other:?}"
                )));
            }
        };

        Ok(DriverPlateFlipOutcome {
            preset: config.plate_preset,
            grid_pitch_mm,
            pin_spacing_mm,
            max_flip_alignment_error_mm,
            pin_grid_coords,
            setup2_pin_grid_coords,
            clamp_grid_coords,
            vise_prep_setup_idx: report.vise_prep_setup_idx,
            setup1_idx: report.setup1_idx,
            setup2_idx: report.setup2_idx,
            probed_pin_wcs: config.anchor_wcs_to_reference_pin,
            emit_probe_macro: config.emit_probe_datum_macro,
        })
    }

    pub(super) fn add_vise_preset_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(FixtureBody::default_vise_preset(
                String::new(),
                preset.short_name().to_string(),
                preset,
                jaw_mode,
            )),
            register_fixture_model: None,
            undo_label: None,
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::FixtureAdded { fixture_idx, .. }) => Ok(fixture_idx),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "failed to add vise preset to setup #{setup_idx}: {e}"
            ))),
        }
    }

    pub(super) fn add_vblock_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        let mut body = FixtureBody::default_vblock(String::new(), "Precision V-Block".to_string());
        body.kind = FixtureKind::VBlock(Box::new(spec.clone()));
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: None,
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::FixtureAdded { fixture_idx, .. }) => Ok(fixture_idx),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "failed to add V-block to setup #{setup_idx}: {e}"
            ))),
        }
    }

    pub(super) fn add_parallels_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        let mut body = FixtureBody::default_parallels_pair(
            String::new(),
            spec.preset.short_name().to_string(),
            spec.preset,
        );
        body.kind = FixtureKind::ParallelsPair(Box::new(spec.clone()));
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: None,
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::FixtureAdded { fixture_idx, .. }) => Ok(fixture_idx),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "failed to add parallels to setup #{setup_idx}: {e}"
            ))),
        }
    }

    pub(super) fn add_block123_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError> {
        let base = if spec.layout == Block123Layout::RiserPair {
            "1-2-3 Setup Blocks"
        } else {
            "1-2-3 Setup Block"
        };
        let mut body = FixtureBody::default_setup_block_123(String::new(), base.to_string());
        body.kind = FixtureKind::SetupBlock123(Box::new(spec.clone()));
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: None,
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::FixtureAdded { fixture_idx, .. }) => Ok(fixture_idx),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "failed to add 1-2-3 block to setup #{setup_idx}: {e}"
            ))),
        }
    }
}

pub(crate) fn extract_plate_slot_issues(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
) -> Vec<FixturePlateSlotIssue> {
    let Some(fixture) = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
    else {
        return Vec::new();
    };
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Vec::new();
    };
    validate_fixture_plate_slots(
        grid_pitch.value_mm,
        *hole_pattern,
        plate_width_x.value_mm,
        plate_depth_y.value_mm,
        threaded_hole_dia.value_mm,
        dowel_hole_dia.value_mm,
        pins,
        clamps,
    )
}

pub(crate) fn build_fixture_plate_summary(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    invalid_pin_rejected: bool,
    invalid_clamp_rejected: bool,
    validation_report: ProjectValidationReport,
) -> Result<DriverFixturePlateSummary, StepError> {
    let fixture = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| {
            StepError::MissingState(format!("fixture #{fixture_idx} on setup #{setup_idx}"))
        })?;
    let FixtureKind::FixturePlate {
        preset,
        grid_pitch,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Err(StepError::Assertion(format!(
            "fixture '{}' is not a FixturePlate",
            fixture.id
        )));
    };
    let slot_issues = extract_plate_slot_issues(project, setup_idx, fixture_idx);
    Ok(DriverFixturePlateSummary {
        fixture_id: fixture.id.clone(),
        fixture_idx,
        preset: *preset,
        grid_pitch_mm: grid_pitch.value_mm,
        pin_ids: pins.iter().map(|p| p.id.clone()).collect(),
        pin_grids: pins.iter().map(|p| p.grid).collect(),
        clamp_grids: clamps.iter().map(|c| c.bolt_grid).collect(),
        invalid_pin_rejected,
        invalid_clamp_rejected,
        slot_issues,
        validation_report,
    })
}

pub(crate) fn extract_plate_pin_and_clamp_grids(
    project: &ProjectDocument,
    setup_idx: usize,
) -> (Vec<GridCoord>, Vec<GridCoord>, f64) {
    let Some(setup) = project.setups.get(setup_idx) else {
        return (Vec::new(), Vec::new(), 0.0);
    };
    for f in &setup.fixtures {
        if let FixtureKind::FixturePlate {
            grid_pitch,
            pins,
            clamps,
            ..
        } = &f.kind
        {
            return (
                pins.iter().map(|p| p.grid).collect(),
                clamps.iter().map(|c| c.bolt_grid).collect(),
                grid_pitch.value_mm,
            );
        }
    }
    (Vec::new(), Vec::new(), 0.0)
}
