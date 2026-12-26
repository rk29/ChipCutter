//! WCS orientation & origin BDD steps (Domain 3, Scenarios 1 & 2).

use chip_cad::SelectionBinding;
#[cfg(test)]
use chip_cam::ResolvedSetup;
use chip_cam::{BoxAnchor27, StockConfig, WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode};
use chip_math::{Aabb3, DVec3, ParamLength};
use chip_project::{ProjectCommand, ProjectSession};

use super::helpers::verify_validation_report_has_error_matching;
use crate::{
    builders::project::build_plate_project_and_doc_named,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── WCS orientation & origin ───────────────────────────────────────────────────────────────
    reg.when(
        "I anchor the setup work coordinate system to a stock box point with a generated XYZ offset",
        when_anchor_wcs_to_stock_box_with_offset,
    );
    reg.then(
        "the resolved work coordinate system places the anchored stock point shifted by the generated offset at the origin",
        then_wcs_places_shifted_anchor_at_origin,
    );
    reg.then(
        "the resolved part bounds match the generated model dimensions relative to the shifted work coordinate system",
        then_part_bounds_match_generated_dims_in_wcs,
    );

    reg.when(
        "I configure the setup work coordinate system to reference a 3D CAD feature",
        when_configure_3d_cad_feature_wcs_on_pure_2d,
    );
}

// ── WCS Orientation & Origin ─────────────────────────────────────────────────────────────────────

pub(super) fn given_3d_part_in_raw_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("wcs_part_x_mm", 40.0, 90.0, 2.0);
    let ly = world.rng.f64_step("wcs_part_y_mm", 32.0, 72.0, 2.0);
    let lz = world.rng.f64_step("wcs_part_z_mm", 10.0, 22.0, 1.0);
    let side_px = world.rng.f64_step("wcs_stock_pos_x_mm", 1.5, 5.0, 0.5);
    let side_nx = world.rng.f64_step("wcs_stock_neg_x_mm", 1.5, 5.0, 0.5);
    let side_py = world.rng.f64_step("wcs_stock_pos_y_mm", 1.5, 5.0, 0.5);
    let side_ny = world.rng.f64_step("wcs_stock_neg_y_mm", 1.5, 5.0, 0.5);
    let top_z = world.rng.f64_step("wcs_stock_top_z_mm", 0.5, 3.0, 0.5);
    let bot_z = world.rng.f64_step("wcs_stock_bot_z_mm", 0.5, 3.0, 0.5);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "WCS & Stock Setup Project",
        "bdd_wcs_part.step",
        lx,
        ly,
        lz,
    )?;
    project.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_px),
        side_neg_x: ParamLength::from_mm(side_nx),
        side_pos_y: ParamLength::from_mm(side_py),
        side_neg_y: ParamLength::from_mm(side_ny),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(top_z),
        bottom_offset_z: ParamLength::from_mm(bot_z),
        sheet_thickness_z: ParamLength::from_mm(lz + top_z + bot_z),
        round_increment_mm: None,
    };
    let baseline = project.setups[0]
        .resolve_with_sketches(&doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("baseline setup resolve: {e}")))?;

    world.install_project(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_wcs_part.step", step_bytes);
    world.setups_state.part_size_xyz_mm = [lx, ly, lz];
    world.setups_state.wcs_margins_xy_z = [side_nx, side_px, side_ny, side_py, bot_z, top_z];
    world.setups_state.baseline_resolved_setup = Some(baseline);
    Ok(())
}

fn when_anchor_wcs_to_stock_box_with_offset(world: &mut BddWorld) -> Result<(), StepError> {
    let anchors = BoxAnchor27::all_27();
    let anchor = world
        .rng
        .pick("wcs_stock_box_anchor", &anchors)
        .copied()
        .ok_or_else(|| StepError::Execution("empty BoxAnchor27 list".to_string()))?;
    let off_x = world.rng.f64_step("wcs_offset_x_mm", -12.0, 12.0, 0.5);
    let off_y = world.rng.f64_step("wcs_offset_y_mm", -12.0, 12.0, 0.5);
    let off_z = world.rng.f64_step("wcs_offset_z_mm", -6.0, 6.0, 0.5);

    let project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut wcs = project.setups[0].wcs.clone();
    wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
    wcs.additional_offset_wcs = [
        ParamLength::from_mm(off_x),
        ParamLength::from_mm(off_y),
        ParamLength::from_mm(off_z),
    ];
    let mut session = ProjectSession::new(project);
    session
        .execute(ProjectCommand::ConfigureSetupWcs {
            setup_idx: 0,
            wcs_slot: None,
            wcs: Some(Box::new(wcs)),
            heights: None,
            emit_probe_datum_macro: None,
        })
        .map_err(|e| StepError::Execution(format!("ConfigureSetupWcs failed: {e}")))?;
    let project = session.into_document();

    let resolved = world.driver.resolve_setup(&project, 0, doc, model_ref)?;
    world.mark_driver_exercised();

    world.install_project(project);
    world.setups_state.wcs_anchor = Some(anchor);
    world.setups_state.wcs_extra_offset_mm = DVec3::new(off_x, off_y, off_z);
    world.setups_state.resolved_setup = Some(resolved);
    Ok(())
}

/// Verifies that `anchor.eval_on_aabb(stock_aabb_wcs) + extra_offset_wcs == (0, 0, 0)`.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_wcs_shifted_anchor_at_origin(
    resolved: &ResolvedSetup,
    anchor: BoxAnchor27,
    extra_offset_mm: DVec3,
) -> Result<(), StepError> {
    let stock_aabb = resolved.stock.aabb_wcs();
    let anchored_pt_in_wcs = anchor.eval_on_aabb(&stock_aabb);
    let shifted_pt = anchored_pt_in_wcs + extra_offset_mm;
    let err = shifted_pt.length();
    if err > 1e-4 {
        return Err(StepError::Assertion(format!(
            "anchored stock box point ({:.4}, {:.4}, {:.4}) + offset ({:.4}, {:.4}, {:.4}) = ({:.4}, {:.4}, {:.4}), expected (0, 0, 0) (err={err:.6} mm)",
            anchored_pt_in_wcs.x,
            anchored_pt_in_wcs.y,
            anchored_pt_in_wcs.z,
            extra_offset_mm.x,
            extra_offset_mm.y,
            extra_offset_mm.z,
            shifted_pt.x,
            shifted_pt.y,
            shifted_pt.z,
        )));
    }
    let origin_roundtrip = resolved
        .frame
        .world_to_local_point(resolved.frame.origin_mm);
    if origin_roundtrip.length() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "frame origin round-trip failed: got {origin_roundtrip:?}"
        )));
    }
    Ok(())
}

fn then_wcs_places_shifted_anchor_at_origin(world: &mut BddWorld) -> Result<(), StepError> {
    let anchor = world
        .setups_state
        .wcs_anchor
        .ok_or_else(|| StepError::MissingState("wcs_anchor".to_string()))?;
    let extra_offset = world.setups_state.wcs_extra_offset_mm;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let frame = chip_math::RigidFrame3 {
        origin_mm: DVec3::from_array(insp.wcs_origin_world_mm),
        x_axis: DVec3::from_array(insp.wcs_x_axis),
        y_axis: DVec3::from_array(insp.wcs_y_axis),
        z_axis: DVec3::from_array(insp.wcs_z_axis),
    };
    if !frame.is_orthonormal_right_handed(1e-6) {
        return Err(StepError::Assertion(
            "resolved WCS frame is not orthonormal right-handed".to_string(),
        ));
    }
    let stock_aabb = Aabb3::new(
        DVec3::from_array(insp.stock_aabb_min_wcs),
        DVec3::from_array(insp.stock_aabb_max_wcs),
    );
    let anchor_in_wcs = anchor.eval_on_aabb(&stock_aabb);
    let expected_anchor_wcs = -extra_offset;
    let err = (anchor_in_wcs - expected_anchor_wcs).length();
    if err > 1e-3 {
        return Err(StepError::Assertion(format!(
            "shifted stock anchor {anchor:?} landed at {anchor_in_wcs:?} instead of {expected_anchor_wcs:?} (err={err:.6} mm)"
        )));
    }
    Ok(())
}

fn then_part_bounds_match_generated_dims_in_wcs(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("query_setup_inspection failed: {e}")))?;
    let [lx, ly, lz] = world.setups_state.part_size_xyz_mm;
    let [nx, px, ny, py, bz, tz] = world.setups_state.wcs_margins_xy_z;
    let part_sz = DVec3::from_array(insp.model_size_mm);
    let expected_part = DVec3::new(lx, ly, lz);
    if (part_sz - expected_part).abs().max_element() > 5e-2 {
        return Err(StepError::Assertion(format!(
            "resolved model size {part_sz:?} does not match generated {expected_part:?}"
        )));
    }
    let stock_min = DVec3::from_array(insp.stock_aabb_min_wcs);
    let stock_max = DVec3::from_array(insp.stock_aabb_max_wcs);
    let model_min = DVec3::from_array(insp.model_aabb_min_wcs);
    let model_max = DVec3::from_array(insp.model_aabb_max_wcs);
    let actual_margins = [
        model_min.x - stock_min.x,
        stock_max.x - model_max.x,
        model_min.y - stock_min.y,
        stock_max.y - model_max.y,
        model_min.z - stock_min.z,
        stock_max.z - model_max.z,
    ];
    let expected_margins = [nx, px, ny, py, bz, tz];
    for (idx, (act, exp)) in actual_margins
        .iter()
        .zip(expected_margins.iter())
        .enumerate()
    {
        if (act - exp).abs() > 5e-2 {
            return Err(StepError::Assertion(format!(
                "stock-to-part margin #{idx} mismatch: got {act:.4} mm, expected {exp:.4} mm"
            )));
        }
    }
    Ok(())
}

fn when_configure_3d_cad_feature_wcs_on_pure_2d(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error = Some(then_validation_fails_with_wcs_error);
    let use_origin_mode = world.rng.bool_choice("pure2d_test_origin_feature_mode");
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let dummy_binding = SelectionBinding {
        model_id: None,
        body_id: chip_cad::BodyId(0),
        last_index: 0,
        signature: chip_cad::GeometricSignature {
            kind: chip_cad::EntitySignatureKind::PlanarFace,
            normal_or_axis: DVec3::Z,
            centroid_mm: DVec3::ZERO,
            characteristic_measure: 100.0,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 1.0)),
        },
    };

    if use_origin_mode {
        project.setups[0].wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeStart(dummy_binding),
        };
    } else {
        project.setups[0].wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: chip_cam::WcsAxisRef::FaceAxis(dummy_binding.clone()),
            x_ref: Some(chip_cam::WcsAxisRef::EdgeDirection(dummy_binding)),
            flip_z: false,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
    }
    Ok(())
}

pub(super) fn then_validation_fails_with_wcs_error(world: &mut BddWorld) -> Result<(), StepError> {
    let insp_res = world.query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?;
    if !matches!(
        insp_res,
        Err(crate::driver::p54_types::QueryError::SetupResolutionFailed { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "expected query_setup_inspection to return SetupResolutionFailed for pure-2D 3D-CAD-feature WCS, got {insp_res:?}"
        )));
    }

    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["pure-2d", "wcs", "3d"],
        "pure-2D 3D-CAD-feature WCS",
    )
}
