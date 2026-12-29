//! Sample catalog slug parity, machine travel/RPM limits, 1-2-3 block duplication, and plate clamp bounds BDD steps.

use std::collections::BTreeMap;

use chip_cam::{
    BoxAnchor27, Contour2DParams, ContourCompensation, FixedBoxXyAlign, FixedBoxZAlign,
    FixtureBody, FixtureKind, FixturePlatePreset, GeometrySelectionItem, HeightReference,
    HeightSpec, Operation, OperationKind, StockConfig, StrategyParams, WcsOriginMode,
};
use chip_math::{DVec2, ParamLength};
use chip_project::{BackplotStockSpec, DiagnosticSeverity, ProjectValidationReport};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::geometry::open_polyline,
    driver::{
        BackplotRunObservation, DriverBackplotRequest,
        cross_surface_parity_types::{
            CrossSurfaceParityOutcome, CrossSurfaceParityRequest, P50Block123DupObs,
            P50SampleCatalogObs,
        },
    },
    registry::StepError,
    world::BddWorld,
};

use super::{attach_plate_project, attach_pure_2d_project, make_flat_tool_with_preset};

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 5: Sample Catalog Slugs, Machine Limits, & Workholding Parity
// ════════════════════════════════════════════════════════════════════════════════════════════════

pub(super) fn when_query_sample_catalog_slugs(world: &mut BddWorld) -> Result<(), StepError> {
    world.cross_surface_parity.sample_catalog_obs = None;
    world.ensure_contextual_project();
    let outcome =
        world.dispatch_cross_surface_parity(CrossSurfaceParityRequest::QuerySampleCatalogSlugs)?;
    world.mark_driver_exercised();
    match outcome {
        CrossSurfaceParityOutcome::SampleCatalogQueried(obs) => {
            world.record_observation("sample_gallery_count", obs.gallery_count.to_string());
            world.record_observation("sample_aliases_checked", obs.aliases_checked.to_string());
            world.cross_surface_parity.sample_catalog_obs = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for QuerySampleCatalogSlugs: {other:?}"
        ))),
    }
}

/// Verifies every gallery sample resolves to a unique canonical catalog entry with zero slug drift.
/// Exposed publicly for negative unit testing.
pub fn verify_sample_catalog_zero_slug_drift(obs: &P50SampleCatalogObs) -> Result<(), StepError> {
    if obs.gallery_count == 0 {
        return Err(StepError::Assertion(
            "sample gallery reported zero entries".to_string(),
        ));
    }
    if obs.unique_canonical_slugs != obs.gallery_count {
        return Err(StepError::Assertion(format!(
            "gallery has {} entries but only {} unique canonical slugs",
            obs.gallery_count, obs.unique_canonical_slugs
        )));
    }
    if !obs.all_aliases_resolved {
        return Err(StepError::Assertion(format!(
            "one or more legacy sample aliases failed resolution: {:?}",
            obs.drift_errors
        )));
    }
    if !obs.drift_errors.is_empty() {
        return Err(StepError::Assertion(format!(
            "sample catalog slug drift detected ({}): {}",
            obs.drift_errors.len(),
            obs.drift_errors.join("; ")
        )));
    }
    Ok(())
}

pub(super) fn then_gallery_samples_resolve_with_zero_drift(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .sample_catalog_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.sample_catalog_obs".to_string()))?;
    verify_sample_catalog_zero_slug_drift(obs)
}

pub(super) fn given_setup_exceeding_machine_travel_and_rpm(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let machine = world
        .post_state
        .travel_target_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;
    attach_pure_2d_project(world, "P50 Machine Limits Parity");

    let overspeed_rpm = machine.spindle.max_rpm + 4_000.0;
    let exceed_x_mm = machine.travel_mm.x_mm + 40.0;

    let mut tool = make_flat_tool_with_preset("p50_lim_flat6", 1, 6.0, 24.0);
    if let Some(p) = tool.presets.first_mut() {
        p.spindle_rpm = overspeed_rpm;
    }

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.machine_id = Some(machine.id.clone());
    project.ensure_tool_embedded(&tool);

    let setup_id = project.setups[active_setup_idx].id.clone();
    let setup = &mut project.setups[active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(exceed_x_mm),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let half_span = 0.5 * exceed_x_mm - 4.0;
    let mut sk = SketchLayer::new("sk_p50_lim", "Oversized Travel Line", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_lim_line".to_string(),
        name: "Wide Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_span, 0.0),
            DVec2::new(half_span, 0.0),
        ])),
    });
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_p50_lim",
        "Overspeed Oversized Pass",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("p50_al".to_string());
    op.feed_overrides.spindle_rpm = Some(overspeed_rpm);
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p50_lim".to_string(),
        entity_id: "ent_lim_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
        compensation: ContourCompensation::CenterOff,
        ..Contour2DParams::default()
    }));
    project.setups[active_setup_idx].operations.push(op);

    drop(project);
    world.record_observation("machine_id", &machine.id);
    world.record_observation("exceed_x_mm", format!("{exceed_x_mm:.2}"));
    world.record_observation("overspeed_rpm", format!("{overspeed_rpm:.0}"));
    Ok(())
}

pub(super) fn given_toolpaths_generated_and_posted(world: &mut BddWorld) -> Result<(), StepError> {
    crate::steps::cam::when_generate_toolpaths_for_setup(world)?;
    crate::steps::post::when_post_gcode_for_setup(world)
}

pub(super) fn when_run_backplot_against_same_machine(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let posted = world
        .posted_files
        .first()
        .ok_or_else(|| StepError::MissingState("posted G-code file".to_string()))?
        .clone();
    let machine_id = world
        .post_state
        .travel_target_machine
        .as_ref()
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;
    let empty_overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: &posted.filename,
            gcode_text: &posted.content,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: BackplotStockSpec::default(),
            machine_id: Some(&machine_id),
            target_stl_bytes: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    world.record_observation(
        "backplot_machine_warnings",
        format!("{:?}", obs.machine_warnings),
    );
    world.cross_surface_parity.posted_backplot_obs = Some(obs);
    Ok(())
}

fn has_travel_and_rpm_messages<'a>(msgs: impl Iterator<Item = &'a str>) -> (bool, bool) {
    let mut has_travel = false;
    let mut has_rpm = false;
    for msg in msgs {
        let low = msg.to_ascii_lowercase();
        if low.contains("travel") && (low.contains("x") || low.contains("span")) {
            has_travel = true;
        }
        if low.contains("rpm") || low.contains("spindle") {
            has_rpm = true;
        }
    }
    (has_travel, has_rpm)
}

/// Verifies `report` contains both machine X-travel and spindle-RPM limit warnings.
/// Exposed publicly for negative unit testing.
pub fn verify_project_validation_travel_and_rpm_warnings(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let (has_travel, has_rpm) = has_travel_and_rpm_messages(
        report
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Warning)
            .map(|d| d.message.as_str()),
    );
    if !has_travel || !has_rpm {
        return Err(StepError::Assertion(format!(
            "project validation missing machine limit warnings (has_travel={has_travel}, has_rpm={has_rpm}; diagnostics: {:?})",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies standalone backplot reported matching machine X-travel and spindle-RPM limit warnings.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_travel_and_rpm_warnings(
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    let (has_travel, has_rpm) =
        has_travel_and_rpm_messages(obs.machine_warnings.iter().map(String::as_str));
    if !has_travel || !has_rpm {
        return Err(StepError::Assertion(format!(
            "standalone backplot missing machine limit warnings (has_travel={has_travel}, has_rpm={has_rpm}; warnings: {:?})",
            obs.machine_warnings
        )));
    }
    Ok(())
}

pub(super) fn then_project_validation_reports_travel_and_rpm_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .post_state
        .travel_validation_report
        .as_ref()
        .or(world.cam_2d.validation_report.as_ref())
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_project_validation_travel_and_rpm_warnings(report)
}

pub(super) fn then_backplot_reports_matching_travel_and_rpm_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_travel_and_rpm_warnings(obs)
}

pub(super) fn when_duplicate_block123_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let fixture_idx = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| {
            s.fixtures
                .iter()
                .position(|f| matches!(f.kind, FixtureKind::SetupBlock123 { .. }))
        })
        .ok_or_else(|| StepError::MissingState("setup-blocks-1-2-3 fixture".to_string()))?;
    let outcome = world.dispatch_cross_surface_parity(
        CrossSurfaceParityRequest::DuplicateBlock123Fixture {
            setup_idx,
            fixture_idx,
        },
    )?;
    world.mark_driver_exercised();
    match outcome {
        CrossSurfaceParityOutcome::Block123Duplicated(obs) => {
            world.record_observation("block123_count", obs.block123_count.to_string());
            world.record_observation("block123_delta_x_mm", format!("{:.3}", obs.delta_x_mm));
            world.cross_surface_parity.block123_dup_obs = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for DuplicateBlock123Fixture: {other:?}"
        ))),
    }
}

/// Verifies the setup contains exactly 2 `SetupBlock123` fixtures. Exposed publicly for negative tests.
#[cfg(test)]
pub fn verify_two_block123_fixtures(obs: &P50Block123DupObs) -> Result<(), StepError> {
    if obs.block123_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 setup-blocks-1-2-3 fixtures, found {}",
            obs.block123_count
        )));
    }
    Ok(())
}

/// Verifies the duplicated 1-2-3 setup block is offset along X clear of the original by `>= 10 mm`.
/// Exposed publicly for negative unit testing.
pub fn verify_block123_duplicate_offset_clear(obs: &P50Block123DupObs) -> Result<(), StepError> {
    if !obs.delta_x_mm.is_finite() || obs.delta_x_mm < 10.0 {
        return Err(StepError::Assertion(format!(
            "duplicated 1-2-3 setup block X offset delta {:.3} mm is less than 10.0 mm (orig={:.3}, dup={:.3})",
            obs.delta_x_mm, obs.original_offset_x_mm, obs.duplicate_offset_x_mm
        )));
    }
    Ok(())
}

pub(super) fn then_setup_contains_two_block123_fixtures(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_clearances failed: {e}")))?;
    world.record_observation(
        "p50.block123_count",
        clr.block123_readouts.len().to_string(),
    );
    if clr.block123_readouts.len() != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 setup-blocks-1-2-3 fixtures, found {}",
            clr.block123_readouts.len()
        )));
    }
    Ok(())
}

pub(super) fn then_duplicated_block123_offset_clear_by_10mm(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_clearances failed: {e}")))?;
    let obs = world
        .cross_surface_parity
        .block123_dup_obs
        .clone()
        .ok_or_else(|| StepError::MissingState("p50.block123_dup_obs".into()))?;
    let fix_gap = clr.min_fixture_to_fixture_gap_mm.unwrap_or(0.0);
    world.record_observation("p50.block123_fixture_gap_mm", format!("{fix_gap:.3}"));
    if clr.block123_readouts.len() != 2 || fix_gap < 9.9 {
        return Err(StepError::Assertion(format!(
            "duplicated 1-2-3 block fixture gap {fix_gap:.3} mm < 10.0 mm (count={})",
            clr.block123_readouts.len()
        )));
    }
    verify_block123_duplicate_offset_clear(&obs)
}

pub(super) fn given_3axis_setup_with_modular_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Plate Clamp Overhang")?;
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup = &mut project.setups[active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.fixtures.push(FixtureBody::default_fixture_plate(
        "p50_mod_plate",
        "Modular Fixture Plate",
        FixturePlatePreset::SmwMetric20mm,
    ));
    Ok(())
}

pub(super) fn when_add_out_of_range_plate_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let fixture_idx = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| {
            s.fixtures
                .iter()
                .position(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
        })
        .ok_or_else(|| StepError::MissingState("modular fixture plate".to_string()))?;
    let outcome = world.dispatch_cross_surface_parity(
        CrossSurfaceParityRequest::AddOutOfRangePlateClamp {
            setup_idx,
            fixture_idx,
            strap_length_mm: 30.0,
            nose_overhang_mm: 35.0, // strictly >= strap_length - margin -> out-of-range!
        },
    )?;
    world.mark_driver_exercised();
    match outcome {
        CrossSurfaceParityOutcome::OutOfRangePlateClampAdded { clamp_count } => {
            world.record_observation("plate_clamp_count", clamp_count.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CrossSurfaceParityOutcome for AddOutOfRangePlateClamp: {other:?}"
        ))),
    }
}

/// Verifies `report` contains a `Severity::Error` diagnostic specifically reporting an out-of-range
/// fixture-plate clamp `nose_overhang`. Exposed publicly for negative unit testing.
pub fn verify_validation_clamp_overhang_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && {
            let low = d.message.to_ascii_lowercase();
            low.contains("nose_overhang") || (low.contains("clamp") && low.contains("strap_length"))
        }
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected project validation to report a fixture-clamp-overhang-out-of-range setup error, got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

pub(super) fn then_validation_reports_clamp_overhang_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_clamp_overhang_error(report)
}
