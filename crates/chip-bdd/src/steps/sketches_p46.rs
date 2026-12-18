//! Phase 46 (`p46-m5`) BDD steps for `behavior/sketches/drawing_group_scaling_and_transform.feature`.
//!
//! Routes 100% through `world.driver.p46_execute(...)` (parity across `InProcess`, `CLI`, `GUI`, `MCP`).

use std::path::PathBuf;

use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    driver::p46_types::{
        P46CoreOutcome, P46CoreRequest, P46Import2dTransformReq, P46SketchTransformReport,
        P46SketchTransformReq,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

const SKETCH_TOL: f64 = 0.05;

pub fn register(reg: &mut StepRegistry) {
    // Scenario 1
    reg.given(
        "a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours and inner circles",
        given_pure2d_multishape_with_circles,
    );
    reg.when(
        "I scale the drawing group uniformly around its group center by a generated positive factor",
        when_scale_group_uniformly,
    );
    reg.then(
        "all shapes in the drawing scale uniformly around the group center with preserved relative hole-to-outline spacing",
        then_verify_uniform_group_scale,
    );
    reg.then(
        "the machinable carving regions regenerate cleanly for the scaled drawing",
        then_verify_regions_regenerated,
    );

    // Scenario 2
    reg.given(
        "a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours",
        given_pure2d_multishape_disjoint,
    );
    reg.when(
        "I fit the drawing group to a generated target overall width and then to a generated target overall height",
        when_fit_width_then_height,
    );
    reg.then(
        "the fitted drawing matches the requested overall dimension while preserving its aspect ratio",
        then_verify_fitted_dimension_and_aspect,
    );

    // Scenario 3
    reg.given(
        "a pure-2D sketch containing an imported multi-shape vector drawing on its own sketch layer",
        given_pure2d_multishape_disjoint,
    );
    reg.when(
        "I translate the sketch layer, center it at the origin, and rotate the entire layer together",
        when_translate_center_rotate_layer,
    );
    reg.then(
        "every shape on the sketch layer moves, centers at the origin, and rotates together as a single object",
        then_verify_layer_translated_centered_rotated,
    );

    // Scenario 4
    reg.given(
        "a DXF or SVG multi-shape vector drawing on disk",
        given_multishape_svg_on_disk,
    );
    reg.when(
        "I import the vector drawing with uniform group scaling, origin centering, and rotation enabled",
        when_import_2d_with_transform,
    );
    reg.then(
        "the imported sketch reflects the requested scale, origin centering, and rotation with intact machinable regions",
        then_verify_imported_transformed_sketch,
    );

    // Scenario 5
    reg.when(
        "I attempt to scale the drawing group by a zero or negative scale factor",
        when_attempt_invalid_scale,
    );
    reg.then(
        "the invalid group scale factor is rejected with a clear error and the existing sketch geometry remains unchanged",
        then_verify_invalid_scale_rejected,
    );
}

pub(crate) fn build_multishape_svg_bytes() -> Vec<u8> {
    br#"<svg xmlns="http://www.w3.org/2000/svg" width="120mm" height="60mm" viewBox="0 0 120 60">
  <rect x="10" y="10" width="60" height="40" fill="none" stroke="black"/>
  <circle cx="40" cy="30" r="6" fill="none" stroke="black"/>
  <rect x="80" y="10" width="30" height="30" fill="none" stroke="black"/>
</svg>"#
        .to_vec()
}

pub(crate) fn write_temp_multishape_svg(world: &mut BddWorld) -> Result<PathBuf, StepError> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("chip_bdd_p46_svg_{}_{ts}", std::process::id()));
    std::fs::create_dir_all(&dir)
        .map_err(|e| StepError::Execution(format!("create svg temp dir: {e}")))?;
    let path = dir.join("multishape_p46.svg");
    std::fs::write(&path, build_multishape_svg_bytes())
        .map_err(|e| StepError::Execution(format!("write svg temp file: {e}")))?;
    world.p46.temp_dir_paths.push(dir);
    Ok(path)
}

fn build_pure2d_multishape_project(with_circle: bool) -> ProjectDocument {
    let mut project = ProjectDocument::new_pure_2d_sheet(
        "Pure2D Group Scale",
        12.0,
        DisplayUnit::Millimeter,
        &[],
    );
    let mut sk = SketchLayer::new("sketch_1", "Imported Drawing", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".into(),
        name: "rect_1".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: Default::default(),
            x: ParamLength::from_mm(40.0),
            y: ParamLength::from_mm(30.0),
            width: ParamLength::from_mm(60.0),
            height: ParamLength::from_mm(40.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    if with_circle {
        sk.entities.push(SketchEntityEntry {
            id: "circle_1".into(),
            name: "circle_1".into(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Circle {
                center_x: ParamLength::from_mm(40.0),
                center_y: ParamLength::from_mm(30.0),
                center_xy: None,
                diameter: ParamLength::from_mm(12.0),
            },
        });
    }
    sk.entities.push(SketchEntityEntry {
        id: "rect_2".into(),
        name: "rect_2".into(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: Default::default(),
            x: ParamLength::from_mm(95.0),
            y: ParamLength::from_mm(25.0),
            width: ParamLength::from_mm(30.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);
    project
}

fn given_pure2d_multishape_with_circles(world: &mut BddWorld) -> Result<(), StepError> {
    world.project = Some(build_pure2d_multishape_project(true));
    Ok(())
}

fn given_pure2d_multishape_disjoint(world: &mut BddWorld) -> Result<(), StepError> {
    world.project = Some(build_pure2d_multishape_project(false));
    Ok(())
}

fn when_scale_group_uniformly(world: &mut BddWorld) -> Result<(), StepError> {
    let scale = world.rng.f64_step("p46_sketch_scale", 1.5, 2.5, 0.5);
    world.p46.sketch_scale_factor = scale;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSketch {
            sketch_id: "sketch_1".into(),
        },
    )?;
    if let P46CoreOutcome::Sketch(rep) = pre {
        world.p46.sketch_pre_report = Some(rep);
    }

    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (scale, scale),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_uniform_group_scale(
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
    scale: f64,
) -> Result<(), StepError> {
    let pre_w = pre.bbox_max_mm[0] - pre.bbox_min_mm[0];
    let pre_h = pre.bbox_max_mm[1] - pre.bbox_min_mm[1];
    let post_w = post.bbox_max_mm[0] - post.bbox_min_mm[0];
    let post_h = post.bbox_max_mm[1] - post.bbox_min_mm[1];
    if (post_w - pre_w * scale).abs() > SKETCH_TOL || (post_h - pre_h * scale).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "scaled bbox ({post_w:.3}x{post_h:.3}) != expected ({:.3}x{:.3})",
            pre_w * scale,
            pre_h * scale
        )));
    }
    let pre_cx = (pre.bbox_min_mm[0] + pre.bbox_max_mm[0]) * 0.5;
    let pre_cy = (pre.bbox_min_mm[1] + pre.bbox_max_mm[1]) * 0.5;
    let post_cx = (post.bbox_min_mm[0] + post.bbox_max_mm[0]) * 0.5;
    let post_cy = (post.bbox_min_mm[1] + post.bbox_max_mm[1]) * 0.5;
    if (post_cx - pre_cx).abs() > SKETCH_TOL || (post_cy - pre_cy).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "group center shifted during group-center scale: ({pre_cx:.3},{pre_cy:.3}) -> ({post_cx:.3},{post_cy:.3})"
        )));
    }
    if pre.circle_radii.is_empty() || post.circle_radii.is_empty() {
        return Err(StepError::Assertion("missing circle radius check".into()));
    }
    if (post.circle_radii[0] - pre.circle_radii[0] * scale).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "circle radius {:.3} != expected {:.3}",
            post.circle_radii[0],
            pre.circle_radii[0] * scale
        )));
    }
    if pre.entity_centers.len() < 2 || pre.entity_centers.len() != post.entity_centers.len() {
        return Err(StepError::Assertion(format!(
            "entity center count mismatch: pre={}, post={}",
            pre.entity_centers.len(),
            post.entity_centers.len()
        )));
    }
    for (idx, (pc, qc)) in pre
        .entity_centers
        .iter()
        .zip(post.entity_centers.iter())
        .enumerate()
    {
        let exp_x = pre_cx + (pc[0] - pre_cx) * scale;
        let exp_y = pre_cy + (pc[1] - pre_cy) * scale;
        if (qc[0] - exp_x).abs() > SKETCH_TOL || (qc[1] - exp_y).abs() > SKETCH_TOL {
            return Err(StepError::Assertion(format!(
                "entity {idx} relative center drifted during group scale: got ({:.3},{:.3}), expected ({exp_x:.3},{exp_y:.3})",
                qc[0], qc[1]
            )));
        }
    }
    // Verify relative pairwise hole-to-outline spacing ratios are preserved across all entities.
    for i in 0..pre.entity_centers.len() {
        for j in (i + 1)..pre.entity_centers.len() {
            let pre_d = DVec2::from_array(pre.entity_centers[i])
                .distance(DVec2::from_array(pre.entity_centers[j]));
            if pre_d > 1e-4 {
                let post_d = DVec2::from_array(post.entity_centers[i])
                    .distance(DVec2::from_array(post.entity_centers[j]));
                let pre_ratio = pre_d / pre_w.max(1e-6);
                let post_ratio = post_d / post_w.max(1e-6);
                if (post_ratio - pre_ratio).abs() > 0.01 {
                    return Err(StepError::Assertion(format!(
                        "relative hole-to-outline spacing ratio between entities {i} and {j} drifted: pre={pre_ratio:.4}, post={post_ratio:.4}"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn then_verify_uniform_group_scale(world: &mut BddWorld) -> Result<(), StepError> {
    let pre = world
        .p46
        .sketch_pre_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    let post = world
        .p46
        .sketch_post_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("post sketch report".into()))?;
    verify_uniform_group_scale(pre, post, world.p46.sketch_scale_factor)
}

pub(crate) fn verify_regions_regenerated(post: &P46SketchTransformReport) -> Result<(), StepError> {
    if post.region_count == 0 {
        return Err(StepError::Assertion(
            "expected regenerated machinable carving regions (> 0)".into(),
        ));
    }
    Ok(())
}

fn then_verify_regions_regenerated(world: &mut BddWorld) -> Result<(), StepError> {
    let post = world
        .p46
        .sketch_post_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("post sketch report".into()))?;
    verify_regions_regenerated(post)
}

fn when_fit_width_then_height(world: &mut BddWorld) -> Result<(), StepError> {
    let fit_w = world.rng.f64_step("p46_fit_w", 120.0, 200.0, 20.0);
    let fit_h = world.rng.f64_step("p46_fit_h", 50.0, 90.0, 10.0);
    world.p46.sketch_fit_width_mm = fit_w;
    world.p46.sketch_fit_height_mm = fit_h;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSketch {
            sketch_id: "sketch_1".into(),
        },
    )?;
    if let P46CoreOutcome::Sketch(rep) = pre {
        let w = rep.bbox_max_mm[0] - rep.bbox_min_mm[0];
        let h = rep.bbox_max_mm[1] - rep.bbox_min_mm[1];
        world.p46.sketch_aspect_ratio_pre = w / h.max(1e-6);
        world.p46.sketch_pre_report = Some(rep);
    }

    let out_w = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: Some(fit_w),
            fit_height_mm: None,
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor_origin: false,
        }),
    )?;
    let P46CoreOutcome::Sketch(rep_w) = out_w else {
        return Err(StepError::Execution(
            "expected Sketch outcome for fit_width".into(),
        ));
    };
    world.p46.sketch_fit_width_report = Some(rep_w);

    let out_h = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: None,
            fit_height_mm: Some(fit_h),
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep_h) = out_h else {
        return Err(StepError::Execution(
            "expected Sketch outcome for fit_height".into(),
        ));
    };
    world.p46.sketch_post_report = Some(rep_h);
    Ok(())
}

pub(crate) fn verify_fitted_dimension_and_aspect(
    fit_w_post: &P46SketchTransformReport,
    fit_h_post: &P46SketchTransformReport,
    target_width_mm: f64,
    target_height_mm: f64,
    expected_aspect: f64,
) -> Result<(), StepError> {
    let ww = fit_w_post.bbox_max_mm[0] - fit_w_post.bbox_min_mm[0];
    let wh = fit_w_post.bbox_max_mm[1] - fit_w_post.bbox_min_mm[1];
    if (ww - target_width_mm).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "fitted width {ww:.3} != expected {target_width_mm:.3}"
        )));
    }
    let aspect_w = ww / wh.max(1e-6);
    if (aspect_w - expected_aspect).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "fit-width aspect ratio drifted: {aspect_w:.4} != {expected_aspect:.4}"
        )));
    }

    let hw = fit_h_post.bbox_max_mm[0] - fit_h_post.bbox_min_mm[0];
    let hh = fit_h_post.bbox_max_mm[1] - fit_h_post.bbox_min_mm[1];
    if (hh - target_height_mm).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "fitted height {hh:.3} != expected {target_height_mm:.3}"
        )));
    }
    let aspect_h = hw / hh.max(1e-6);
    if (aspect_h - expected_aspect).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "fit-height aspect ratio drifted: {aspect_h:.4} != {expected_aspect:.4}"
        )));
    }
    Ok(())
}

fn then_verify_fitted_dimension_and_aspect(world: &mut BddWorld) -> Result<(), StepError> {
    let fit_w_post = world
        .p46
        .sketch_fit_width_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fit_width sketch report".into()))?;
    let fit_h_post = world
        .p46
        .sketch_post_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fit_height sketch report".into()))?;
    verify_fitted_dimension_and_aspect(
        fit_w_post,
        fit_h_post,
        world.p46.sketch_fit_width_mm,
        world.p46.sketch_fit_height_mm,
        world.p46.sketch_aspect_ratio_pre,
    )
}

fn when_translate_center_rotate_layer(world: &mut BddWorld) -> Result<(), StepError> {
    let dx = world.rng.f64_step("p46_layer_dx", 10.0, 30.0, 5.0);
    let dy = world.rng.f64_step("p46_layer_dy", 5.0, 20.0, 5.0);
    let rot = world.rng.f64_step("p46_layer_rot", 15.0, 45.0, 15.0);
    world.p46.sketch_dx_mm = dx;
    world.p46.sketch_dy_mm = dy;
    world.p46.sketch_rot_deg = rot;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSketch {
            sketch_id: "sketch_1".into(),
        },
    )?;
    if let P46CoreOutcome::Sketch(pre_rep) = pre {
        world.p46.sketch_pre_report = Some(pre_rep);
    }

    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: rot,
            translate_mm: (dx, dy),
            center_at_origin: true,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_layer_translated_centered_rotated(
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
    dx_mm: f64,
    dy_mm: f64,
    rot_deg: f64,
) -> Result<(), StepError> {
    let cx = (post.bbox_min_mm[0] + post.bbox_max_mm[0]) * 0.5;
    let cy = (post.bbox_min_mm[1] + post.bbox_max_mm[1]) * 0.5;
    if (cx - dx_mm).abs() > SKETCH_TOL || (cy - dy_mm).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "layer center ({cx:.3},{cy:.3}) != expected ({dx_mm:.3},{dy_mm:.3})"
        )));
    }
    if post.entity_count < 2 || post.region_count == 0 {
        return Err(StepError::Assertion(
            "expected multi-shape entities and regions intact".into(),
        ));
    }
    let pre_w = pre.bbox_max_mm[0] - pre.bbox_min_mm[0];
    let pre_h = pre.bbox_max_mm[1] - pre.bbox_min_mm[1];
    let post_w = post.bbox_max_mm[0] - post.bbox_min_mm[0];
    let post_h = post.bbox_max_mm[1] - post.bbox_min_mm[1];
    if rot_deg.abs() > 1.0
        && (rot_deg.rem_euclid(180.0)).abs() > 1.0
        && (post_w - pre_w).abs() < 0.5
        && (post_h - pre_h).abs() < 0.5
    {
        return Err(StepError::Assertion(format!(
            "rotation by {rot_deg:.1} deg did not alter non-square bbox: pre=({pre_w:.2}x{pre_h:.2}), post=({post_w:.2}x{post_h:.2})"
        )));
    }
    if pre.entity_centers.len() >= 2 && post.entity_centers.len() == pre.entity_centers.len() {
        let dv_pre =
            DVec2::from_array(pre.entity_centers[1]) - DVec2::from_array(pre.entity_centers[0]);
        let (s, c) = rot_deg.to_radians().sin_cos();
        let exp_dv = DVec2::new(dv_pre.x * c - dv_pre.y * s, dv_pre.x * s + dv_pre.y * c);
        let dv_post =
            DVec2::from_array(post.entity_centers[1]) - DVec2::from_array(post.entity_centers[0]);
        if (dv_post - exp_dv).length() > SKETCH_TOL * 2.0 {
            return Err(StepError::Assertion(format!(
                "inter-entity vector did not rotate together by {rot_deg:.1} deg: got {dv_post:?}, expected {exp_dv:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_layer_translated_centered_rotated(world: &mut BddWorld) -> Result<(), StepError> {
    let pre = world
        .p46
        .sketch_pre_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    let post = world
        .p46
        .sketch_post_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("post sketch report".into()))?;
    verify_layer_translated_centered_rotated(
        pre,
        post,
        world.p46.sketch_dx_mm,
        world.p46.sketch_dy_mm,
        world.p46.sketch_rot_deg,
    )
}

fn given_multishape_svg_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let path = write_temp_multishape_svg(world)?;
    world.p46.vector_file_path = Some(path);
    world.project = Some(ProjectDocument::new_pure_2d_sheet(
        "Import 2D Group Scale",
        12.0,
        DisplayUnit::Millimeter,
        &[],
    ));
    Ok(())
}

fn when_import_2d_with_transform(world: &mut BddWorld) -> Result<(), StepError> {
    let scale = world.rng.f64_step("p46_imp_scale", 1.5, 2.5, 0.5);
    let rot = world.rng.f64_step("p46_imp_rot", 15.0, 45.0, 15.0);
    world.p46.sketch_scale_factor = scale;
    world.p46.sketch_rot_deg = rot;
    let file_path = world
        .p46
        .vector_file_path
        .clone()
        .ok_or_else(|| StepError::MissingState("vector_file_path".into()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::Import2dTransformed(P46Import2dTransformReq {
            file_path,
            setup_id: "setup_1".into(),
            scale: Some(scale),
            fit_width_mm: None,
            fit_height_mm: None,
            center_at_origin: true,
            rotation_deg: rot,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_imported_transformed_sketch(
    post: &P46SketchTransformReport,
    scale: f64,
    rot_deg: f64,
) -> Result<(), StepError> {
    let cx = (post.bbox_min_mm[0] + post.bbox_max_mm[0]) * 0.5;
    let cy = (post.bbox_min_mm[1] + post.bbox_max_mm[1]) * 0.5;
    if cx.abs() > SKETCH_TOL || cy.abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "imported centered sketch center ({cx:.3},{cy:.3}) != (0,0)"
        )));
    }
    if post.entity_count < 2 || post.region_count == 0 {
        return Err(StepError::Assertion(
            "expected imported entities and regions".into(),
        ));
    }
    if !post.circle_radii.is_empty() && (post.circle_radii[0] - 6.0 * scale).abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "imported circle radius {:?} does not reflect scale {scale:.2} (expected {:.3})",
            post.circle_radii,
            6.0 * scale
        )));
    }
    let post_w = post.bbox_max_mm[0] - post.bbox_min_mm[0];
    let post_h = post.bbox_max_mm[1] - post.bbox_min_mm[1];
    let rad = rot_deg.to_radians();
    let exp_w = (100.0 * rad.cos().abs() + 30.0 * rad.sin().abs()) * scale;
    let exp_h = (100.0 * rad.sin().abs() + 40.0 * rad.cos().abs()) * scale;
    if (post_w - exp_w).abs() > 0.5 || (post_h - exp_h).abs() > 0.5 {
        return Err(StepError::Assertion(format!(
            "imported bbox ({post_w:.2}x{post_h:.2}) does not reflect scale={scale:.2} and rot={rot_deg:.1} deg (expected {exp_w:.2}x{exp_h:.2})"
        )));
    }
    Ok(())
}

fn then_verify_imported_transformed_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let post = world
        .p46
        .sketch_post_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("post sketch report".into()))?;
    verify_imported_transformed_sketch(
        post,
        world.p46.sketch_scale_factor,
        world.p46.sketch_rot_deg,
    )
}

fn when_attempt_invalid_scale(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSketch {
            sketch_id: "sketch_1".into(),
        },
    )?;
    if let P46CoreOutcome::Sketch(rep) = pre {
        world.p46.sketch_pre_report = Some(rep);
    }

    let bad_scale = if world.rng.usize_range("p46_bad_scale_neg", 0, 1) == 1 {
        -1.5
    } else {
        0.0
    };
    let res = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (bad_scale, bad_scale),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor_origin: false,
        }),
    );
    world.mark_driver_exercised();
    match res {
        Err(e) => {
            world.p46.sketch_error_msg = Some(e.to_string());
            Ok(())
        }
        Ok(_) => Err(StepError::Assertion(
            "zero/negative scale factor was unexpectedly accepted".into(),
        )),
    }
}

pub(crate) fn verify_invalid_scale_rejected(
    err: Option<&str>,
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
) -> Result<(), StepError> {
    let Some(msg) = err else {
        return Err(StepError::Assertion(
            "expected clear error for invalid scale factor".into(),
        ));
    };
    if msg.trim().is_empty() {
        return Err(StepError::Assertion("error message was empty".into()));
    }
    if pre != post {
        return Err(StepError::Assertion(
            "sketch geometry changed despite rejected scale factor".into(),
        ));
    }
    Ok(())
}

fn then_verify_invalid_scale_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let post = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSketch {
            sketch_id: "sketch_1".into(),
        },
    )?;
    let P46CoreOutcome::Sketch(post_rep) = post else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    let pre_rep = world
        .p46
        .sketch_pre_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    verify_invalid_scale_rejected(world.p46.sketch_error_msg.as_deref(), pre_rep, &post_rep)
}
