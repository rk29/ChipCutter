//! BDD steps for `behavior/sketches/drawing_group_scaling_and_transform.feature`.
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
    steps::params::{InvalidGroupScaleKind, SketchFitMode},
    template::StepArgs,
    world::BddWorld,
};

const SKETCH_TOL: f64 = 0.05;

pub fn register(reg: &mut StepRegistry) {
    // Scenario 1: Uniform group scaling around group center
    reg.given(
        "a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours and inner circles",
        given_pure2d_multishape_with_circles,
    );
    reg.when_template(
        "I scale the drawing group uniformly around its group center by factor {scale:VarNum}",
        when_scale_group_uniformly,
    );
    reg.then_template(
        "all shapes in the drawing scale by factor {scale:VarNum} around the group center with preserved relative hole-to-outline spacing",
        then_verify_uniform_group_scale,
    );
    reg.then_template(
        "the scaled drawing regenerates at least {min_regions:usize} closed machinable carving regions",
        then_verify_regions_regenerated,
    );

    // Scenario Outline 2: Fit overall width or height while preserving aspect ratio
    reg.given(
        "a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours",
        given_pure2d_multishape_disjoint,
    );
    reg.when_template(
        "I apply {fit_mode:SketchFitMode} to target {target:VarNum} mm on the drawing group",
        when_fit_single_axis,
    );
    reg.then_template(
        "the fitted drawing matches {fit_mode:SketchFitMode} of {target:VarNum} mm",
        then_verify_single_axis_fit_dimension,
    );
    reg.then(
        "the fitted drawing preserves its original aspect ratio",
        then_verify_fitted_drawing_aspect_ratio,
    );

    // Scenarios 3a/3b/3c: Translate, center at origin, and rotate sketch layer
    reg.given(
        "a pure-2D sketch containing an imported multi-shape vector drawing on its own sketch layer",
        given_pure2d_multishape_disjoint,
    );
    reg.when_template(
        "I translate the sketch layer by {dx:VarNum} mm in X and {dy:VarNum} mm in Y",
        when_translate_layer,
    );
    reg.then_template(
        "every shape on the sketch layer shifts by {dx:VarNum} mm in X and {dy:VarNum} mm in Y with preserved inter-shape spacing",
        then_verify_layer_translated,
    );
    reg.when(
        "I center the sketch layer at the origin",
        when_center_layer_at_origin,
    );
    reg.then(
        "the centered sketch layer has its bounding center at the origin with preserved inter-shape spacing",
        then_verify_layer_centered_at_origin,
    );
    reg.when_template(
        "I rotate the sketch layer by {angle:VarNum} degrees",
        when_rotate_layer,
    );
    reg.then_template(
        "every shape on the sketch layer rotates together by {angle:VarNum} degrees with preserved inter-shape spacing",
        then_verify_layer_rotated,
    );

    // Scenario 4: Import 2D vector drawing with scale, centering, and rotation
    reg.given(
        "a DXF or SVG multi-shape vector drawing on disk",
        given_multishape_svg_on_disk,
    );
    reg.when_template(
        "I import the vector drawing with scale {scale:VarNum}, origin centering, and rotation {angle:VarNum} degrees",
        when_import_2d_with_transform,
    );
    reg.then_template(
        "the imported sketch reflects scale {scale:VarNum}, origin centering, and rotation {angle:VarNum} degrees with intact machinable regions",
        then_verify_imported_transformed_sketch,
    );

    // Scenario Outline 5: Reject zero or negative group scale factor
    reg.when_param(
        "I attempt to scale the drawing group by a {invalid_scale:InvalidGroupScaleKind} factor",
        when_attempt_invalid_scale,
    );
    reg.then(
        "the group scale request fails with a non-positive-scale error and the existing sketch geometry remains unchanged",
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

fn sketch_inspection_to_p46_report(
    rep: &crate::driver::p54_types::SketchInspectionReport,
) -> P46SketchTransformReport {
    let entity_centers = rep
        .entities
        .iter()
        .map(|e| {
            e.center_xy.unwrap_or([
                0.5 * (e.aabb_min_xy[0] + e.aabb_max_xy[0]),
                0.5 * (e.aabb_min_xy[1] + e.aabb_max_xy[1]),
            ])
        })
        .collect();
    let circle_radii = rep.entities.iter().filter_map(|e| e.radius_mm).collect();
    P46SketchTransformReport {
        sketch_id: rep.sketch_id.clone(),
        entity_count: rep.entity_count,
        region_count: rep.closed_region_count,
        bbox_min_mm: rep.aabb_min_xy,
        bbox_max_mm: rep.aabb_max_xy,
        entity_centers,
        circle_radii,
    }
}

fn query_p46_sketch_report(
    world: &mut BddWorld,
    sketch_id: &str,
) -> Result<P46SketchTransformReport, StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_sketch_inspection(env, sketch_id, None, None))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "query_sketch_inspection('{sketch_id}') failed: {e}"
            ))
        })?;
    Ok(sketch_inspection_to_p46_report(&rep))
}

fn inspect_pre_sketch(world: &mut BddWorld) -> Result<P46SketchTransformReport, StepError> {
    query_p46_sketch_report(world, "sketch_1")
}

fn when_scale_group_uniformly(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    world.p46.sketch_scale_factor = scale;
    let pre = inspect_pre_sketch(world)?;
    world.p46.sketch_pre_report = Some(pre);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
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
    world.record_observation(
        "scaled_bbox_mm",
        format!(
            "{:.3}x{:.3}",
            rep.bbox_max_mm[0] - rep.bbox_min_mm[0],
            rep.bbox_max_mm[1] - rep.bbox_min_mm[1]
        ),
    );
    world.record_observation("scaled_regions", rep.region_count.to_string());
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

fn then_verify_uniform_group_scale(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    let pre = world
        .p46
        .sketch_pre_report
        .clone()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    let post = query_p46_sketch_report(world, "sketch_1")?;
    verify_uniform_group_scale(&pre, &post, scale)
}

#[cfg(test)]
pub(crate) fn verify_regions_regenerated(post: &P46SketchTransformReport) -> Result<(), StepError> {
    verify_min_regions_regenerated(post, 1)
}

pub(crate) fn verify_min_regions_regenerated(
    post: &P46SketchTransformReport,
    min_regions: usize,
) -> Result<(), StepError> {
    if post.region_count < min_regions {
        return Err(StepError::Assertion(format!(
            "expected at least {min_regions} regenerated closed machinable carving region(s), got {}",
            post.region_count
        )));
    }
    Ok(())
}

fn then_verify_regions_regenerated(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min_regions = args.usize("min_regions")?;
    let sketch_id = world
        .p46
        .sketch_post_report
        .as_ref()
        .map_or_else(|| "sketch_1".to_string(), |r| r.sketch_id.clone());
    let post = query_p46_sketch_report(world, &sketch_id)?;
    verify_min_regions_regenerated(&post, min_regions)
}

fn when_fit_single_axis(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fit_mode = args.param::<SketchFitMode>("fit_mode")?;
    let target = args.var_num("target")?;
    let pre = inspect_pre_sketch(world)?;
    let w = pre.bbox_max_mm[0] - pre.bbox_min_mm[0];
    let h = pre.bbox_max_mm[1] - pre.bbox_min_mm[1];
    world.p46.sketch_aspect_ratio_pre = w / h.max(1e-6);
    world.p46.sketch_pre_report = Some(pre);

    let (fit_w, fit_h) = match fit_mode {
        SketchFitMode::FitWidth => {
            world.p46.sketch_fit_width_mm = target;
            (Some(target), None)
        }
        SketchFitMode::FitHeight => {
            world.p46.sketch_fit_height_mm = target;
            (None, Some(target))
        }
    };

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: fit_w,
            fit_height_mm: fit_h,
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution(
            "expected Sketch outcome for fit".into(),
        ));
    };
    world.record_observation(
        "fitted_bbox_mm",
        format!(
            "{:.3}x{:.3}",
            rep.bbox_max_mm[0] - rep.bbox_min_mm[0],
            rep.bbox_max_mm[1] - rep.bbox_min_mm[1]
        ),
    );
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

/// Verifies a single-axis (`fit-width` or `fit-height`) group fit matches `target_mm` and preserves
/// `expected_aspect`.
pub(crate) fn verify_single_axis_fit_dimension(
    post: &P46SketchTransformReport,
    mode: SketchFitMode,
    target_mm: f64,
) -> Result<(), StepError> {
    let w = post.bbox_max_mm[0] - post.bbox_min_mm[0];
    let h = post.bbox_max_mm[1] - post.bbox_min_mm[1];
    match mode {
        SketchFitMode::FitWidth => {
            if (w - target_mm).abs() > SKETCH_TOL {
                return Err(StepError::Assertion(format!(
                    "fitted width {w:.3} != expected {target_mm:.3}"
                )));
            }
        }
        SketchFitMode::FitHeight => {
            if (h - target_mm).abs() > SKETCH_TOL {
                return Err(StepError::Assertion(format!(
                    "fitted height {h:.3} != expected {target_mm:.3}"
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn verify_fitted_drawing_aspect_ratio(
    post: &P46SketchTransformReport,
    expected_aspect: f64,
) -> Result<(), StepError> {
    let w = post.bbox_max_mm[0] - post.bbox_min_mm[0];
    let h = post.bbox_max_mm[1] - post.bbox_min_mm[1];
    let aspect = w / h.max(1e-6);
    if (aspect - expected_aspect).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "fitted drawing aspect ratio drifted: {aspect:.4} != {expected_aspect:.4}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_single_axis_fit(
    post: &P46SketchTransformReport,
    mode: SketchFitMode,
    target_mm: f64,
    expected_aspect: f64,
) -> Result<(), StepError> {
    verify_single_axis_fit_dimension(post, mode, target_mm)?;
    verify_fitted_drawing_aspect_ratio(post, expected_aspect)
}

#[cfg(test)]
pub(crate) fn verify_fitted_dimension_and_aspect(
    fit_w_post: &P46SketchTransformReport,
    fit_h_post: &P46SketchTransformReport,
    target_width_mm: f64,
    target_height_mm: f64,
    expected_aspect: f64,
) -> Result<(), StepError> {
    verify_single_axis_fit(
        fit_w_post,
        SketchFitMode::FitWidth,
        target_width_mm,
        expected_aspect,
    )?;
    verify_single_axis_fit(
        fit_h_post,
        SketchFitMode::FitHeight,
        target_height_mm,
        expected_aspect,
    )
}

fn then_verify_single_axis_fit_dimension(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let mode = args.param::<SketchFitMode>("fit_mode")?;
    let target = args.var_num("target")?;
    let post = query_p46_sketch_report(world, "sketch_1")?;
    verify_single_axis_fit_dimension(&post, mode, target)
}

fn then_verify_fitted_drawing_aspect_ratio(world: &mut BddWorld) -> Result<(), StepError> {
    let aspect = world.p46.sketch_aspect_ratio_pre;
    let post = query_p46_sketch_report(world, "sketch_1")?;
    verify_fitted_drawing_aspect_ratio(&post, aspect)
}

fn when_translate_layer(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let dy = args.var_num("dy")?;
    world.p46.sketch_dx_mm = dx;
    world.p46.sketch_dy_mm = dy;
    let pre = inspect_pre_sketch(world)?;
    world.p46.sketch_pre_report = Some(pre);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: 0.0,
            translate_mm: (dx, dy),
            center_at_origin: false,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    world.record_observation(
        "translated_center_mm",
        format!(
            "({:.3}, {:.3})",
            (rep.bbox_min_mm[0] + rep.bbox_max_mm[0]) * 0.5,
            (rep.bbox_min_mm[1] + rep.bbox_max_mm[1]) * 0.5
        ),
    );
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_layer_translated(
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
    dx_mm: f64,
    dy_mm: f64,
) -> Result<(), StepError> {
    if post.entity_count < 2 || post.region_count == 0 {
        return Err(StepError::Assertion(
            "expected multi-shape entities and regions intact after translate".into(),
        ));
    }
    let pre_cx = (pre.bbox_min_mm[0] + pre.bbox_max_mm[0]) * 0.5;
    let pre_cy = (pre.bbox_min_mm[1] + pre.bbox_max_mm[1]) * 0.5;
    let post_cx = (post.bbox_min_mm[0] + post.bbox_max_mm[0]) * 0.5;
    let post_cy = (post.bbox_min_mm[1] + post.bbox_max_mm[1]) * 0.5;
    if ((post_cx - pre_cx) - dx_mm).abs() > SKETCH_TOL
        || ((post_cy - pre_cy) - dy_mm).abs() > SKETCH_TOL
    {
        return Err(StepError::Assertion(format!(
            "translated center delta ({:.3}, {:.3}) != expected ({dx_mm:.3}, {dy_mm:.3})",
            post_cx - pre_cx,
            post_cy - pre_cy
        )));
    }
    if pre.entity_centers.len() >= 2 && post.entity_centers.len() == pre.entity_centers.len() {
        let dv_pre =
            DVec2::from_array(pre.entity_centers[1]) - DVec2::from_array(pre.entity_centers[0]);
        let dv_post =
            DVec2::from_array(post.entity_centers[1]) - DVec2::from_array(post.entity_centers[0]);
        if (dv_post - dv_pre).length() > SKETCH_TOL {
            return Err(StepError::Assertion(format!(
                "inter-shape vector changed during translate: pre={dv_pre:?}, post={dv_post:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_layer_translated(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let dy = args.var_num("dy")?;
    let pre = world
        .p46
        .sketch_pre_report
        .clone()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    let post = query_p46_sketch_report(world, "sketch_1")?;
    verify_layer_translated(&pre, &post, dx, dy)
}

fn when_center_layer_at_origin(world: &mut BddWorld) -> Result<(), StepError> {
    let pre = inspect_pre_sketch(world)?;
    world.p46.sketch_pre_report = Some(pre);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: 0.0,
            translate_mm: (0.0, 0.0),
            center_at_origin: true,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    world.record_observation(
        "centered_center_mm",
        format!(
            "({:.3}, {:.3})",
            (rep.bbox_min_mm[0] + rep.bbox_max_mm[0]) * 0.5,
            (rep.bbox_min_mm[1] + rep.bbox_max_mm[1]) * 0.5
        ),
    );
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_layer_centered_at_origin(
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
) -> Result<(), StepError> {
    let cx = (post.bbox_min_mm[0] + post.bbox_max_mm[0]) * 0.5;
    let cy = (post.bbox_min_mm[1] + post.bbox_max_mm[1]) * 0.5;
    if cx.abs() > SKETCH_TOL || cy.abs() > SKETCH_TOL {
        return Err(StepError::Assertion(format!(
            "centered sketch center ({cx:.3}, {cy:.3}) != (0, 0)"
        )));
    }
    if post.entity_count < 2 || post.region_count == 0 {
        return Err(StepError::Assertion(
            "expected multi-shape entities and regions intact after centering".into(),
        ));
    }
    if pre.entity_centers.len() >= 2 && post.entity_centers.len() == pre.entity_centers.len() {
        let dv_pre =
            DVec2::from_array(pre.entity_centers[1]) - DVec2::from_array(pre.entity_centers[0]);
        let dv_post =
            DVec2::from_array(post.entity_centers[1]) - DVec2::from_array(post.entity_centers[0]);
        if (dv_post - dv_pre).length() > SKETCH_TOL {
            return Err(StepError::Assertion(format!(
                "inter-shape vector changed during center-at-origin: pre={dv_pre:?}, post={dv_post:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_layer_centered_at_origin(world: &mut BddWorld) -> Result<(), StepError> {
    let pre = world
        .p46
        .sketch_pre_report
        .clone()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    let post = query_p46_sketch_report(world, "sketch_1")?;
    verify_layer_centered_at_origin(&pre, &post)
}

fn when_rotate_layer(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let rot = args.var_num("angle")?;
    world.p46.sketch_rot_deg = rot;
    let pre = inspect_pre_sketch(world)?;
    world.p46.sketch_pre_report = Some(pre);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::TransformSketch(P46SketchTransformReq {
            sketch_id: "sketch_1".into(),
            scale_xy: (1.0, 1.0),
            fit_width_mm: None,
            fit_height_mm: None,
            rotation_deg: rot,
            translate_mm: (0.0, 0.0),
            center_at_origin: false,
            anchor_origin: false,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Sketch(rep) = out else {
        return Err(StepError::Execution("expected Sketch outcome".into()));
    };
    world.record_observation(
        "rotated_bbox_mm",
        format!(
            "{:.3}x{:.3}",
            rep.bbox_max_mm[0] - rep.bbox_min_mm[0],
            rep.bbox_max_mm[1] - rep.bbox_min_mm[1]
        ),
    );
    world.p46.sketch_post_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_layer_rotated(
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
    rot_deg: f64,
) -> Result<(), StepError> {
    if post.entity_count < 2 || post.region_count == 0 {
        return Err(StepError::Assertion(
            "expected multi-shape entities and regions intact after rotation".into(),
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

#[cfg(test)]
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
    verify_layer_rotated(pre, post, rot_deg)
}

fn then_verify_layer_rotated(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let rot = args.var_num("angle")?;
    let pre = world
        .p46
        .sketch_pre_report
        .clone()
        .ok_or_else(|| StepError::MissingState("pre sketch report".into()))?;
    let post = query_p46_sketch_report(world, "sketch_1")?;
    verify_layer_rotated(&pre, &post, rot)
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

fn when_import_2d_with_transform(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    let rot = args.var_num("angle")?;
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
    world.record_observation(
        "imported_bbox_mm",
        format!(
            "{:.3}x{:.3}",
            rep.bbox_max_mm[0] - rep.bbox_min_mm[0],
            rep.bbox_max_mm[1] - rep.bbox_min_mm[1]
        ),
    );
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

fn then_verify_imported_transformed_sketch(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    let rot = args.var_num("angle")?;
    let post = world
        .p46
        .sketch_post_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("post sketch report".into()))?;
    verify_imported_transformed_sketch(post, scale, rot)
}

fn when_attempt_invalid_scale(
    world: &mut BddWorld,
    invalid_scale: InvalidGroupScaleKind,
) -> Result<(), StepError> {
    let pre = inspect_pre_sketch(world)?;
    world.p46.sketch_pre_report = Some(pre);

    let bad_scale = match invalid_scale {
        InvalidGroupScaleKind::ZeroScale => 0.0,
        InvalidGroupScaleKind::NegativeScale => -1.5,
    };
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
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
        Ok(_) => Err(StepError::Assertion(format!(
            "{invalid_scale:?} ({bad_scale}) scale factor was unexpectedly accepted"
        ))),
    }
}

pub(crate) fn verify_invalid_scale_rejected(
    err: Option<&str>,
    pre: &P46SketchTransformReport,
    post: &P46SketchTransformReport,
) -> Result<(), StepError> {
    let Some(msg) = err else {
        return Err(StepError::Assertion(
            "expected non-positive scale error for invalid scale factor".into(),
        ));
    };
    let low = msg.to_ascii_lowercase();
    if msg.trim().is_empty()
        || (!low.contains("scale")
            && !low.contains("positive")
            && !low.contains("zero")
            && !low.contains("invalid"))
    {
        return Err(StepError::Assertion(format!(
            "unexpected non-positive-scale error message: '{msg}'"
        )));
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
