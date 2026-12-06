//! WCS orientation & origin BDD steps (Domain 3, Scenarios 1 & 2).

use chip_cad::{CadDocument, SelectionBinding};
use chip_cam::{
    BoxAnchor27, CamError, ResolvedSetup, StockConfig, WcsFeaturePointRef, WcsOrientationMode,
    WcsOriginMode,
};
use chip_math::{Aabb3, DVec3, DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::default_starter_tool_library;

use super::helpers::verify_validation_report_has_error_matching;
use crate::{
    builders::{geometry::rect_ccw_polyline, project::build_plate_project_and_doc_named},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── WCS orientation & origin ───────────────────────────────────────────────────────────────
    reg.given(
        "a 3D part model placed inside raw stock with generated dimensions",
        given_3d_part_in_raw_stock,
    );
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

    reg.given(
        "a pure-2D project with no 3D CAD model",
        given_pure_2d_project_without_3d_model,
    );
    reg.when(
        "I configure the setup work coordinate system to reference a 3D CAD feature and validate the project",
        when_configure_3d_cad_feature_wcs_on_pure_2d_and_validate,
    );
    reg.then(
        "project validation fails with a clear work coordinate system error",
        then_validation_fails_with_wcs_error,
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

    world.project = Some(project);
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

    let mut project = world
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

    let setup = &mut project.setups[0];
    setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
    setup.wcs.additional_offset_wcs = [
        ParamLength::from_mm(off_x),
        ParamLength::from_mm(off_y),
        ParamLength::from_mm(off_z),
    ];

    let resolved = world.driver.resolve_setup(&project, 0, doc, model_ref)?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.wcs_anchor = Some(anchor);
    world.setups_state.wcs_extra_offset_mm = DVec3::new(off_x, off_y, off_z);
    world.setups_state.resolved_setup = Some(resolved);
    Ok(())
}

/// Verifies that `anchor.eval_on_aabb(stock_aabb_wcs) + extra_offset_wcs == (0, 0, 0)`.
/// Exposed publicly for negative unit tests.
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
    let resolved = world
        .setups_state
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    let anchor = world
        .setups_state
        .wcs_anchor
        .ok_or_else(|| StepError::MissingState("wcs_anchor".to_string()))?;
    verify_wcs_shifted_anchor_at_origin(resolved, anchor, world.setups_state.wcs_extra_offset_mm)
}

fn then_part_bounds_match_generated_dims_in_wcs(world: &mut BddWorld) -> Result<(), StepError> {
    let resolved = world
        .setups_state
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    let [lx, ly, lz] = world.setups_state.part_size_xyz_mm;
    let [nx, px, ny, py, bz, tz] = world.setups_state.wcs_margins_xy_z;
    let part_sz = resolved.model_aabb_wcs.size();
    let expected_part = DVec3::new(lx, ly, lz);
    if (part_sz - expected_part).abs().max_element() > 5e-2 {
        return Err(StepError::Assertion(format!(
            "resolved model size {part_sz:?} does not match generated {expected_part:?}"
        )));
    }
    let stock_aabb = resolved.stock.aabb_wcs();
    let model_aabb = resolved.model_aabb_wcs;
    let actual_margins = [
        model_aabb.min.x - stock_aabb.min.x,
        stock_aabb.max.x - model_aabb.max.x,
        model_aabb.min.y - stock_aabb.min.y,
        stock_aabb.max.y - model_aabb.max.y,
        model_aabb.min.z - stock_aabb.min.z,
        stock_aabb.max.z - model_aabb.max.z,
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

fn given_pure_2d_project_without_3d_model(world: &mut BddWorld) -> Result<(), StepError> {
    let sheet_z = world.rng.f64_step("pure2d_sheet_z_mm", 6.0, 18.0, 1.0);
    let rect_w = world.rng.f64_step("pure2d_rect_w_mm", 40.0, 80.0, 2.0);
    let rect_h = world.rng.f64_step("pure2d_rect_h_mm", 30.0, 60.0, 2.0);
    let starter = default_starter_tool_library();
    let mut project = ProjectDocument::new_pure_2d_sheet(
        "Pure-2D WCS Validation Project",
        sheet_z,
        DisplayUnit::Millimeter,
        &starter.tools,
    );
    let mut sk = SketchLayer::new("sk_2d", "2D Layout", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "e_rect".to_string(),
        name: "Outer Profile".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(0.0, 0.0, rect_w, rect_h)),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    Ok(())
}

fn when_configure_3d_cad_feature_wcs_on_pure_2d_and_validate(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let use_origin_mode = world.rng.bool_choice("pure2d_test_origin_feature_mode");
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let dummy_binding = SelectionBinding {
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

    // Also verify direct Setup::resolve returns CamError::Pure2dRequiresBoxWcs
    let empty_doc = CadDocument::empty();
    let direct_res = project.setups[0].resolve_with_sketches(
        &empty_doc,
        &project.sketches,
        project.display_units,
    );
    if !matches!(direct_res, Err(CamError::Pure2dRequiresBoxWcs)) {
        return Err(StepError::Assertion(format!(
            "expected Setup::resolve_with_sketches to return Pure2dRequiresBoxWcs, got {direct_res:?}"
        )));
    }

    let proj_clone = project.clone();
    let report = world
        .driver
        .validate_project(&proj_clone, None, None, None, None)?;
    world.mark_driver_exercised();
    world
        .setups_state
        .validation_reports
        .push(("pure_2d_wcs".to_string(), report));
    Ok(())
}

fn then_validation_fails_with_wcs_error(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, report) = world
        .setups_state
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["pure-2d", "wcs", "3d"],
        "pure-2D 3D-CAD-feature WCS",
    )
}
