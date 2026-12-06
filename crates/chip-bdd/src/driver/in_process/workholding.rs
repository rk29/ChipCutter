//! Workholding fixtures, flip-jig & soft-jaw wizards, modular fixture plates, and probed pin WCS
//! in-process actions plus shared plate-inspection helpers.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlateSlotIssue,
    FixturePlateSlotIssueKind, GridCoord, InceptionJawMode, ParallelsSpec, PinWcsZDatum,
    SetupBlock123Spec, VBlockSpec, VisePreset, WcsOriginMode, validate_fixture_plate_slots,
};
use chip_math::DVec2;
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, ModelEntry, ProjectDocument,
    ProjectValidationReport, SoftJawConfig, add_block123_fixture_in_setup,
    add_fixture_plate_in_setup, add_parallels_fixture_in_setup, add_plate_clamp,
    add_plate_dowel_pin, add_vblock_fixture_in_setup, add_vise_preset_in_setup,
    apply_fixture_plate_workflow_plan, build_fixture_plate_workflow, build_soft_jaw_plan,
    build_two_sided_flip_jig, compute_sha256_hex, validate_project,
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
        let f_idx =
            add_fixture_plate_in_setup(project, setup_idx, req.preset).ok_or_else(|| {
                StepError::Execution(format!("failed to add fixture plate to setup {setup_idx}"))
            })?;

        // Test incompatible slot rejection on an isolated scratch clone without polluting `project`
        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            let mut scratch = project.clone();
            let _ = add_plate_dowel_pin(
                &mut scratch,
                setup_idx,
                f_idx,
                FixturePlatePin::new("", "Invalid Slot Pin", bad_grid, 6.0, 6.0, false),
                false,
            );
            let issues = extract_plate_slot_issues(&scratch, setup_idx, f_idx);
            let val = validate_project(&scratch, None, Some(cad_doc));
            issues
                .iter()
                .any(|i| i.kind == FixturePlateSlotIssueKind::PinOnNonReamedHole)
                && val.error_count() > 0
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            let mut scratch = project.clone();
            let _ = add_plate_clamp(
                &mut scratch,
                setup_idx,
                f_idx,
                FixturePlateClamp::default_at("", "Invalid Slot Clamp", bad_grid, 0.0, 6.0),
                false,
            );
            let issues = extract_plate_slot_issues(&scratch, setup_idx, f_idx);
            let val = validate_project(&scratch, None, Some(cad_doc));
            issues
                .iter()
                .any(|i| i.kind == FixturePlateSlotIssueKind::ClampOnNonThreadedHole)
                && val.error_count() > 0
        } else {
            false
        };

        for pin in &req.pins {
            add_plate_dowel_pin(
                project,
                setup_idx,
                f_idx,
                pin.clone(),
                req.snap_to_nearest_valid,
            )
            .ok_or_else(|| {
                StepError::Execution(format!("failed to add dowel pin '{}'", pin.name))
            })?;
        }
        for clamp in &req.clamps {
            add_plate_clamp(
                project,
                setup_idx,
                f_idx,
                clamp.clone(),
                req.snap_to_nearest_valid,
            )
            .ok_or_else(|| {
                StepError::Execution(format!("failed to add plate clamp '{}'", clamp.name))
            })?;
        }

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

        let resolved = project.setups[setup_idx]
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve setup #{setup_idx}: {e}")))?;
        let datum = resolved.probed_pin_datum.clone().ok_or_else(|| {
            StepError::Assertion("resolved setup missing probed_pin_datum summary".to_string())
        })?;
        Ok(DriverProbedPinDatum {
            resolved_setup: resolved,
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
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let plan = build_fixture_plate_workflow(
            cad_doc,
            setup,
            &project.sketches,
            &project.tools,
            project.display_units,
            config,
        )
        .map_err(|e| StepError::Execution(format!("build_fixture_plate_workflow failed: {e}")))?;
        let grid_pitch_mm = plan.grid_pitch_mm;
        let pin_spacing_mm = plan.pin_spacing_mm;
        let max_flip_alignment_error_mm = plan.max_flip_alignment_error_mm;
        let pin_grid_coords = plan.pin_grid_coords.clone();
        let setup2_pin_grid_coords = plan.setup2_pin_grid_coords.clone();
        let clamp_grid_coords = plan.clamp_grid_coords.clone();
        let report = apply_fixture_plate_workflow_plan(project, setup_idx, plan)
            .map_err(|e| StepError::Execution(format!("apply_fixture_plate_workflow_plan: {e}")))?;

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
        add_vise_preset_in_setup(project, setup_idx, preset, jaw_mode).ok_or_else(|| {
            StepError::Execution(format!("failed to add vise preset to setup #{setup_idx}"))
        })
    }

    pub(super) fn add_vblock_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        add_vblock_fixture_in_setup(project, setup_idx, spec.clone()).ok_or_else(|| {
            StepError::Execution(format!("failed to add V-block to setup #{setup_idx}"))
        })
    }

    pub(super) fn add_parallels_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        add_parallels_fixture_in_setup(project, setup_idx, spec.clone()).ok_or_else(|| {
            StepError::Execution(format!("failed to add parallels to setup #{setup_idx}"))
        })
    }

    pub(super) fn add_block123_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError> {
        add_block123_fixture_in_setup(project, setup_idx, spec.clone()).ok_or_else(|| {
            StepError::Execution(format!("failed to add 1-2-3 block to setup #{setup_idx}"))
        })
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
