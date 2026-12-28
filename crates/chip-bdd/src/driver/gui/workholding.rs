//! Workholding fixtures, flip-jig & soft-jaw wizards, modular fixture plates, and probed pin WCS
//! headless GUI actions.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlateSlotIssueKind,
    GridCoord, InceptionJawMode, ParallelsSpec, PinWcsZDatum, Setup, SetupBlock123Spec, VBlockSpec,
    VisePreset, grid_coord_to_xy_mm,
};
use chip_math::{DVec2, DVec3};
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, ModelEntry, ProjectDocument,
    ProjectValidationReport, SoftJawConfig, ToolpathCache, compute_sha256_hex,
};

use crate::{
    driver::{
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverFlipJigOutcome,
        DriverPlateFlipOutcome, DriverProbedPinDatum, DriverSoftJawOutcome,
        gui::GuiDriver,
        in_process::{
            build_fixture_plate_summary, extract_plate_pin_and_clamp_grids,
            extract_plate_slot_issues,
        },
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn add_workholding_fixtures_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), 0);

        let fix_sha = compute_sha256_hex(b"fixture_tombstone_geometry_placeholder");
        self.app
            .add_fixture_model_headless(ModelEntry::new_fixture(
                fixture_model_id,
                "tombstone_fixture.step",
                &fix_sha,
            ))
            .map_err(StepError::Execution)?;

        for fixture in [
            FixtureBody::default_vise("fix_vise", "Shop Vise"),
            FixtureBody::default_toe_clamp("fix_clamp", "Outer Toe Clamp", clamp_xy, 0.0),
            FixtureBody::default_spoilboard("fix_spoilboard", "Sacrificial Spoilboard"),
            FixtureBody::default_imported_model(
                "fix_imported",
                "Imported Tombstone",
                fixture_model_id,
            ),
        ] {
            self.app
                .add_fixture_headless(0, fixture)
                .map_err(StepError::Execution)?;
        }

        *project = self.app.project().clone();
        Ok(self.app.validate_active_project_headless(None, None))
    }

    pub(super) fn run_flip_jig_wizard_impl(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        _part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), 0);
        let plan = self
            .app
            .run_flip_jig_wizard_headless(config.clone())
            .map_err(|e| StepError::Execution(format!("GUI flip-jig wizard failed: {e}")))?;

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
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), 0);
        let plan = self
            .app
            .run_soft_jaw_wizard_headless(config.clone())
            .map_err(|e| StepError::Execution(format!("GUI soft-jaw wizard failed: {e}")))?;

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
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let f_idx = self
            .app
            .add_fixture_plate_headless(setup_idx, req.preset)
            .map_err(StepError::Execution)?;

        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            match self.app.add_plate_pin_headless(
                setup_idx,
                f_idx,
                FixturePlatePin::new("", "Invalid Slot Pin", bad_grid, 6.0, 6.0, false),
                false,
            ) {
                Err(_) => true,
                Ok(_) => {
                    let issues = extract_plate_slot_issues(self.app.project(), setup_idx, f_idx);
                    let val = self.app.validate_active_project_headless(None, None);
                    let rejected = issues
                        .iter()
                        .any(|i| i.kind == FixturePlateSlotIssueKind::PinOnNonReamedHole)
                        && val.error_count() > 0;
                    let _ = self.app.undo_headless();
                    rejected
                }
            }
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            match self.app.add_plate_clamp_headless(
                setup_idx,
                f_idx,
                FixturePlateClamp::default_at("", "Invalid Slot Clamp", bad_grid, 0.0, 6.0),
                false,
            ) {
                Err(_) => true,
                Ok(_) => {
                    let issues = extract_plate_slot_issues(self.app.project(), setup_idx, f_idx);
                    let val = self.app.validate_active_project_headless(None, None);
                    let rejected = issues
                        .iter()
                        .any(|i| i.kind == FixturePlateSlotIssueKind::ClampOnNonThreadedHole)
                        && val.error_count() > 0;
                    let _ = self.app.undo_headless();
                    rejected
                }
            }
        } else {
            false
        };

        for pin in &req.pins {
            self.app
                .add_plate_pin_headless(setup_idx, f_idx, pin.clone(), req.snap_to_nearest_valid)
                .map_err(StepError::Execution)?;
        }
        for clamp in &req.clamps {
            self.app
                .add_plate_clamp_headless(
                    setup_idx,
                    f_idx,
                    clamp.clone(),
                    req.snap_to_nearest_valid,
                )
                .map_err(StepError::Execution)?;
        }

        let validation_report = self.app.validate_active_project_headless(None, None);
        *project = self.app.project().clone();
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
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin {
            self.app
                .set_probed_pin_wcs_headless(
                    setup_idx,
                    fixture_id,
                    pin_id,
                    z_datum,
                    emit_probe_datum_macro,
                )
                .map_err(StepError::Execution)?;
        } else {
            self.app
                .set_emit_probe_datum_macro_headless(setup_idx, emit_probe_datum_macro)
                .map_err(StepError::Execution)?;
        }
        let insp = self
            .app
            .observe_setup_inspection_headless(setup_idx)
            .map_err(|e| StepError::Execution(format!("GUI inspect setup #{setup_idx}: {e}")))?;
        *project = self.app.project().clone();
        let datum = insp.probed_pin_datum.ok_or_else(|| {
            StepError::Assertion(
                "GUI setup inspection missing probed_pin_datum summary".to_string(),
            )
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
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let report = self
            .app
            .run_fixture_plate_wizard_headless(config.clone())
            .map_err(|e| {
                StepError::Execution(format!("GUI fixture-plate flip wizard failed: {e}"))
            })?;
        *project = self.app.project().clone();

        let (pin_grid_coords, clamp_grid_coords, grid_pitch_mm) =
            extract_plate_pin_and_clamp_grids(project, report.setup1_idx);
        let (setup2_pin_grid_coords, _, _) =
            extract_plate_pin_and_clamp_grids(project, report.setup2_idx);
        let pin_spacing_mm =
            compute_flip_axis_pin_spacing_mm(&pin_grid_coords, config.flip_axis, grid_pitch_mm);

        // Compute actual world-space alignment residual between Setup 1 and Setup 2 dowel pins
        let max_flip_alignment_error_mm = compute_setup_pair_pin_alignment_error_mm(
            project,
            cad_doc,
            report.setup1_idx,
            report.setup2_idx,
        )?;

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
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let f_idx = self
            .app
            .add_vise_preset_headless(setup_idx, preset, jaw_mode)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(f_idx)
    }

    pub(super) fn add_vblock_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let f_idx = self
            .app
            .add_vblock_headless(setup_idx, spec.clone())
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(f_idx)
    }

    pub(super) fn add_parallels_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let f_idx = self
            .app
            .add_parallels_headless(setup_idx, spec.clone())
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(f_idx)
    }

    pub(super) fn add_block123_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError> {
        self.install_scene_for_driver(project, cad_doc, 1, &ToolpathCache::new(16), setup_idx);
        let f_idx = self
            .app
            .add_block123_headless(setup_idx, spec.clone())
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(f_idx)
    }
}

fn compute_flip_axis_pin_spacing_mm(
    coords: &[GridCoord],
    flip_axis: FlipAxis,
    pitch_mm: f64,
) -> f64 {
    if coords.len() < 2 {
        return 0.0;
    }
    let vals = coords.iter().map(|c| match flip_axis {
        FlipAxis::XAxis => c.col,
        FlipAxis::YAxis => c.row,
    });
    let min_v = vals.clone().min().unwrap_or(0);
    let max_v = vals.max().unwrap_or(0);
    ((max_v - min_v) as f64) * pitch_mm
}

fn compute_setup_pair_pin_alignment_error_mm(
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    setup1_idx: usize,
    setup2_idx: usize,
) -> Result<f64, StepError> {
    let session = chip_project::ProjectSession::new(project.clone());
    let qctx = chip_project::QueryContext::empty().with_primary_cad(cad_doc);
    let inspect =
        |idx: usize, label: &str| -> Result<chip_project::SetupInspectionReport, StepError> {
            match session
                .query(
                    chip_project::ProjectQuery::InspectSetup { setup_idx: idx },
                    &qctx,
                )
                .map_err(|e| {
                    StepError::Execution(format!("resolve {label} for alignment check: {e}"))
                })? {
                chip_project::QueryOutcome::SetupInspection(rep) => Ok(rep),
                _ => Err(StepError::Execution(format!(
                    "unexpected QueryOutcome for {label}"
                ))),
            }
        };
    let s1 = &project.setups[setup1_idx];
    let s2 = &project.setups[setup2_idx];
    let r1 = inspect(setup1_idx, "setup1")?;
    let r2 = inspect(setup2_idx, "setup2")?;

    let plate_pins_world = |setup: &Setup,
                            rep: &chip_project::SetupInspectionReport|
     -> Vec<DVec3> {
        let shift = rep.fixture_plate_wcs_shift_xy_mm.unwrap_or([0.0, 0.0]);
        let frame = chip_math::RigidFrame3 {
            origin_mm: DVec3::from_array(rep.wcs_origin_world_mm),
            x_axis: DVec3::from_array(rep.wcs_x_axis),
            y_axis: DVec3::from_array(rep.wcs_y_axis),
            z_axis: DVec3::from_array(rep.wcs_z_axis),
        };
        let mut pts = Vec::new();
        for f in &setup.fixtures {
            if let FixtureKind::FixturePlate {
                hole_pattern,
                grid_pitch,
                origin_xy_wcs,
                pins,
                ..
            } = &f.kind
            {
                let origin = DVec2::new(
                    origin_xy_wcs[0].value_mm + shift[0],
                    origin_xy_wcs[1].value_mm + shift[1],
                );
                for pin in pins {
                    let xy =
                        grid_coord_to_xy_mm(origin, grid_pitch.value_mm, *hole_pattern, pin.grid);
                    pts.push(frame.local_to_world_point(DVec3::new(xy.x, xy.y, 0.0)));
                }
            }
        }
        pts
    };

    let w1 = plate_pins_world(s1, &r1);
    let w2 = plate_pins_world(s2, &r2);
    if w1.is_empty() || w1.len() != w2.len() {
        return Err(StepError::Assertion(format!(
            "pin count mismatch between Setup 1 ({}) and Setup 2 ({})",
            w1.len(),
            w2.len()
        )));
    }
    let r1_frame = chip_math::RigidFrame3 {
        origin_mm: DVec3::from_array(r1.wcs_origin_world_mm),
        x_axis: DVec3::from_array(r1.wcs_x_axis),
        y_axis: DVec3::from_array(r1.wcs_y_axis),
        z_axis: DVec3::from_array(r1.wcs_z_axis),
    };
    let mut max_err = 0.0_f64;
    for p1 in &w1 {
        // Compare XY projection in Setup 1's WCS frame against nearest Setup 2 pin world point
        let p1_l = r1_frame.world_to_local_point(*p1);
        let best = w2
            .iter()
            .map(|p2| {
                let p2_l = r1_frame.world_to_local_point(*p2);
                ((p1_l.x - p2_l.x).powi(2) + (p1_l.y - p2_l.y).powi(2)).sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        max_err = max_err.max(best);
    }
    Ok(max_err)
}
