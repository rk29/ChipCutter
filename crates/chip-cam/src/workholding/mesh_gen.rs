use std::f64::consts::TAU;

use chip_bvh::TriMesh3D;
use chip_cad::CadDocument;
use chip_geom2d::{PocketRegion2D, RegionSet2D, region_from_convex_hull_2d};
use chip_math::{
    Aabb3, ArcPolyline2D, ArcSegment2D, DMat3, DVec2, DVec3, DisplayUnit, EvalContext,
};

use crate::{
    rotary::RotaryAxisKind,
    setup::{ResolvedSetup, Setup},
    stock::ResolvedStockGeometry,
    wcs::CamError,
};

use super::{
    catalog_mesh::{
        build_parallels_pair_geometry, build_setup_block_123_geometry, build_vblock_geometry,
    },
    model::{
        FixtureBody, FixtureGridPattern, FixtureKind, FixturePlateClamp, FixturePlateGridOverlay,
        FixturePlatePin, FixturePlatePreset, FixtureZRef, ResolvedFixtureSolid, RotaryChuckKind,
        RotaryJawOrientation, RotaryModulePlacement, ViseClampAxis, ViseFixedSide,
        jaw_stock_radial_extent_mm, rotary_module_frame,
    },
    plate_grid::{enumerate_plate_grid_holes, grid_coord_to_xy_mm},
};

/// Resolves all enabled fixtures on `setup` into exact `f64` Setup-WCS [`ResolvedFixtureSolid`]s.
///
/// `lookup_model` resolves `FixtureKind::ImportedModel { model_id, .. }` references to their
/// loaded [`CadDocument`]s (ignoring disabled fixtures).
pub fn resolve_setup_fixtures<'a, F>(
    setup: &Setup,
    resolved: &ResolvedSetup,
    display_unit: DisplayUnit,
    mut lookup_model: F,
) -> Result<Vec<ResolvedFixtureSolid>, CamError>
where
    F: FnMut(&str) -> Option<&'a CadDocument>,
{
    if setup.fixtures.is_empty() {
        return Ok(Vec::new());
    }
    let eval_ctx = resolved.eval_context(display_unit);
    let plate_shift_xy = resolved.fixture_plate_wcs_shift_xy_mm;
    let mut out = Vec::with_capacity(setup.fixtures.len());
    for fixture in &setup.fixtures {
        if !fixture.enabled {
            continue;
        }
        out.push(resolve_fixture_body_for_stock(
            fixture,
            &resolved.stock,
            &eval_ctx,
            plate_shift_xy,
            &mut lookup_model,
        )?);
    }
    Ok(out)
}

/// Convenience wrapper for setups containing only parametric fixtures (no `ImportedModel` lookup).
pub fn resolve_setup_fixtures_parametric(
    setup: &Setup,
    resolved: &ResolvedSetup,
    display_unit: DisplayUnit,
) -> Result<Vec<ResolvedFixtureSolid>, CamError> {
    resolve_setup_fixtures(setup, resolved, display_unit, |_| None)
}

/// Resolves a single [`FixtureBody`] into an exact `f64` Setup-WCS [`ResolvedFixtureSolid`].
#[cfg(test)]
pub fn resolve_fixture_body<'a, F>(
    fixture: &FixtureBody,
    stock_aabb: &Aabb3,
    eval_ctx: &EvalContext,
    lookup_model: &mut F,
) -> Result<ResolvedFixtureSolid, CamError>
where
    F: FnMut(&str) -> Option<&'a CadDocument>,
{
    resolve_fixture_body_with_plate_shift(fixture, stock_aabb, eval_ctx, DVec2::ZERO, lookup_model)
}

/// Resolves a single [`FixtureBody`] into an exact `f64` Setup-WCS [`ResolvedFixtureSolid`],
/// applying `plate_wcs_shift_xy` (`ResolvedSetup::fixture_plate_wcs_shift_xy_mm`) to
/// [`FixtureKind::FixturePlate`] grid origins so probed datum pins align coherently in WCS.
pub fn resolve_fixture_body_with_plate_shift<'a, F>(
    fixture: &FixtureBody,
    stock_aabb: &Aabb3,
    eval_ctx: &EvalContext,
    plate_wcs_shift_xy: DVec2,
    lookup_model: &mut F,
) -> Result<ResolvedFixtureSolid, CamError>
where
    F: FnMut(&str) -> Option<&'a CadDocument>,
{
    let stock = ResolvedStockGeometry::axis_aligned_box(*stock_aabb);
    resolve_fixture_body_for_stock(fixture, &stock, eval_ctx, plate_wcs_shift_xy, lookup_model)
}

/// Resolves a single [`FixtureBody`] against exact [`ResolvedStockGeometry`] (preserving exact
/// cylindrical and oriented-box stock radii for auto-opening rotary chuck jaws) while applying
/// `plate_wcs_shift_xy` to [`FixtureKind::FixturePlate`] grid origins.
pub fn resolve_fixture_body_for_stock<'a, F>(
    fixture: &FixtureBody,
    stock: &ResolvedStockGeometry,
    eval_ctx: &EvalContext,
    plate_wcs_shift_xy: DVec2,
    lookup_model: &mut F,
) -> Result<ResolvedFixtureSolid, CamError>
where
    F: FnMut(&str) -> Option<&'a CadDocument>,
{
    let stock_aabb = &stock.aabb_wcs();
    let mut eval_fix = fixture.clone();
    eval_fix.reevaluate(eval_ctx);

    let fname = eval_fix.name.as_str();
    let clearance_margin_mm = validate_non_negative(
        fname,
        "clearance_margin",
        eval_fix.clearance_margin.value_mm,
    )?;
    let allowed_overcut_mm =
        validate_non_negative(fname, "allowed_overcut", eval_fix.allowed_overcut.value_mm)?;

    let mut plate_grid_overlay: Option<FixturePlateGridOverlay> = None;
    let (mesh_wcs, footprint_2d) = match &eval_fix.kind {
        FixtureKind::ViseJaws {
            clamp_axis,
            jaw_width,
            jaw_thickness,
            jaw_height,
            grip_depth,
            step_shelf_depth,
            step_shelf_height,
            include_parallels,
            parallel_thickness,
            center_offset_along_jaw,
            fixed_jaw_side,
            include_vise_body,
            body_length,
            body_height,
            ..
        } => build_vise_jaws_geometry(
            fname,
            stock_aabb,
            ViseBuildParams {
                clamp_axis: *clamp_axis,
                jaw_width: validate_positive(fname, "jaw_width", jaw_width.value_mm)?,
                jaw_thickness: validate_positive(fname, "jaw_thickness", jaw_thickness.value_mm)?,
                jaw_height: validate_positive(fname, "jaw_height", jaw_height.value_mm)?,
                grip_depth: validate_positive(fname, "grip_depth", grip_depth.value_mm)?,
                step_shelf_depth: validate_non_negative(
                    fname,
                    "step_shelf_depth",
                    step_shelf_depth.value_mm,
                )?,
                step_shelf_height: validate_non_negative(
                    fname,
                    "step_shelf_height",
                    step_shelf_height.value_mm,
                )?,
                include_parallels: *include_parallels,
                parallel_thickness: validate_non_negative(
                    fname,
                    "parallel_thickness",
                    parallel_thickness.value_mm,
                )?,
                center_offset_along_jaw: validate_finite(
                    fname,
                    "center_offset_along_jaw",
                    center_offset_along_jaw.value_mm,
                )?,
                fixed_jaw_side: *fixed_jaw_side,
                include_vise_body: *include_vise_body,
                body_length: validate_non_negative(fname, "body_length", body_length.value_mm)?,
                body_height: validate_non_negative(fname, "body_height", body_height.value_mm)?,
            },
        )?,
        FixtureKind::ToeClamp {
            anchor_xy,
            z_reference,
            z_offset,
            yaw_deg,
            strap_length,
            strap_width,
            strap_height,
            nose_overhang,
            stud_diameter,
            stud_height_above_strap,
        } => build_toe_clamp_geometry(
            fname,
            stock_aabb,
            ToeClampBuildParams {
                anchor_xy: DVec2::new(
                    validate_finite(fname, "anchor_xy[0]", anchor_xy[0].value_mm)?,
                    validate_finite(fname, "anchor_xy[1]", anchor_xy[1].value_mm)?,
                ),
                z_contact: z_reference.resolve_z_wcs(stock_aabb)
                    + validate_finite(fname, "z_offset", z_offset.value_mm)?,
                yaw_rad: validate_finite(fname, "yaw_deg", *yaw_deg)?.to_radians(),
                strap_length: validate_positive(fname, "strap_length", strap_length.value_mm)?,
                strap_width: validate_positive(fname, "strap_width", strap_width.value_mm)?,
                strap_height: validate_positive(fname, "strap_height", strap_height.value_mm)?,
                nose_overhang: validate_non_negative(
                    fname,
                    "nose_overhang",
                    nose_overhang.value_mm,
                )?,
                stud_diameter: validate_non_negative(
                    fname,
                    "stud_diameter",
                    stud_diameter.value_mm,
                )?,
                stud_height_above_strap: validate_non_negative(
                    fname,
                    "stud_height_above_strap",
                    stud_height_above_strap.value_mm,
                )?,
            },
        )?,
        FixtureKind::Spoilboard {
            z_top_ref,
            z_offset,
            thickness,
            margin_xy,
        } => build_spoilboard_geometry(
            fname,
            stock_aabb,
            z_top_ref.resolve_z_wcs(stock_aabb)
                + validate_finite(fname, "z_offset", z_offset.value_mm)?,
            validate_positive(fname, "thickness", thickness.value_mm)?,
            validate_non_negative(fname, "margin_xy", margin_xy.value_mm)?,
        )?,
        FixtureKind::BoxKeepOut {
            center_wcs,
            size_wcs,
            yaw_deg,
        } => build_box_keepout_geometry(
            DVec3::new(
                validate_finite(fname, "center_wcs[0]", center_wcs[0].value_mm)?,
                validate_finite(fname, "center_wcs[1]", center_wcs[1].value_mm)?,
                validate_finite(fname, "center_wcs[2]", center_wcs[2].value_mm)?,
            ),
            DVec3::new(
                validate_positive(fname, "size_wcs[0]", size_wcs[0].value_mm)?,
                validate_positive(fname, "size_wcs[1]", size_wcs[1].value_mm)?,
                validate_positive(fname, "size_wcs[2]", size_wcs[2].value_mm)?,
            ),
            validate_finite(fname, "yaw_deg", *yaw_deg)?.to_radians(),
        ),
        FixtureKind::CylinderKeepOut {
            center_xy_wcs,
            z_bottom,
            z_top,
            diameter,
        } => {
            let cx = validate_finite(fname, "center_xy_wcs[0]", center_xy_wcs[0].value_mm)?;
            let cy = validate_finite(fname, "center_xy_wcs[1]", center_xy_wcs[1].value_mm)?;
            let zb = validate_finite(fname, "z_bottom", z_bottom.value_mm)?;
            let zt = validate_finite(fname, "z_top", z_top.value_mm)?;
            if zt <= zb + 1e-6 {
                return Err(CamError::InvalidFixture {
                    fixture_name: fname.to_string(),
                    reason: format!(
                        "cylinder z_top ({zt:.3} mm) must exceed z_bottom ({zb:.3} mm)"
                    ),
                });
            }
            let dia = validate_positive(fname, "diameter", diameter.value_mm)?;
            build_cylinder_keepout_geometry(DVec2::new(cx, cy), zb, zt, dia)
        }
        FixtureKind::ImportedModel {
            model_id,
            offset_wcs,
            rotate_deg,
        } => {
            let off = DVec3::new(
                validate_finite(fname, "offset_wcs[0]", offset_wcs[0].value_mm)?,
                validate_finite(fname, "offset_wcs[1]", offset_wcs[1].value_mm)?,
                validate_finite(fname, "offset_wcs[2]", offset_wcs[2].value_mm)?,
            );
            let rot = [
                validate_finite(fname, "rotate_deg[0]", rotate_deg[0])?,
                validate_finite(fname, "rotate_deg[1]", rotate_deg[1])?,
                validate_finite(fname, "rotate_deg[2]", rotate_deg[2])?,
            ];
            let Some(cad_doc) = lookup_model(model_id.as_str()) else {
                return Err(CamError::InvalidFixture {
                    fixture_name: fname.to_string(),
                    reason: format!("referenced fixture model_id '{model_id}' is not loaded"),
                });
            };
            build_imported_model_geometry(fname, cad_doc, off, rot)?
        }
        FixtureKind::FixturePlate {
            preset,
            z_top_ref,
            hole_pattern,
            grid_pitch,
            origin_xy_wcs,
            z_offset,
            plate_width_x,
            plate_depth_y,
            plate_thickness,
            threaded_hole_dia,
            dowel_hole_dia,
            pins,
            clamps,
        } => {
            if (*z_top_ref != FixtureZRef::WcsOrigin
                || clamps
                    .iter()
                    .any(|c| c.z_reference != FixtureZRef::WcsOrigin))
                && !stock_aabb.is_valid()
            {
                return Err(CamError::InvalidFixture {
                    fixture_name: fname.to_string(),
                    reason: "cannot resolve FixturePlate without valid stock bounds".to_string(),
                });
            }
            let z_top = z_top_ref.resolve_z_wcs(stock_aabb)
                + validate_finite(fname, "z_offset", z_offset.value_mm)?;
            let (mesh, fp, overlay) = build_fixture_plate_geometry(
                fname,
                FixturePlateBuildParams {
                    preset: *preset,
                    grid_pitch: validate_positive(fname, "grid_pitch", grid_pitch.value_mm)?,
                    origin_xy: DVec2::new(
                        validate_finite(fname, "origin_xy_wcs[0]", origin_xy_wcs[0].value_mm)?
                            + plate_wcs_shift_xy.x,
                        validate_finite(fname, "origin_xy_wcs[1]", origin_xy_wcs[1].value_mm)?
                            + plate_wcs_shift_xy.y,
                    ),
                    z_top,
                    stock_aabb: *stock_aabb,
                    plate_width_x: validate_positive(
                        fname,
                        "plate_width_x",
                        plate_width_x.value_mm,
                    )?,
                    plate_depth_y: validate_positive(
                        fname,
                        "plate_depth_y",
                        plate_depth_y.value_mm,
                    )?,
                    plate_thickness: validate_positive(
                        fname,
                        "plate_thickness",
                        plate_thickness.value_mm,
                    )?,
                    hole_pattern: *hole_pattern,
                    threaded_hole_dia: validate_positive(
                        fname,
                        "threaded_hole_dia",
                        threaded_hole_dia.value_mm,
                    )?,
                    dowel_hole_dia: validate_positive(
                        fname,
                        "dowel_hole_dia",
                        dowel_hole_dia.value_mm,
                    )?,
                },
                pins,
                clamps,
            )?;
            plate_grid_overlay = Some(overlay);
            (mesh, fp)
        }
        FixtureKind::RotaryModule(rot) => {
            let _ =
                validate_non_negative(fname, "stock_grip_depth", rot.stock_grip_depth.value_mm)?;
            let _ = validate_finite(fname, "chuck_axial_offset", rot.chuck_axial_offset.value_mm)?;
            let _ = validate_finite(
                fname,
                "tailstock_axial_offset",
                rot.tailstock_axial_offset.value_mm,
            )?;
            if let Some(v) = &rot.chuck_face_u {
                let _ = validate_finite(fname, "chuck_face_u", v.value_mm)?;
            }
            if let Some(v) = &rot.tailstock_u_offset {
                let _ = validate_finite(fname, "tailstock_u_offset", v.value_mm)?;
            }
            let center_offset_wcs = [
                validate_finite(
                    fname,
                    "center_offset_wcs[0]",
                    rot.center_offset_wcs[0].value_mm,
                )?,
                validate_finite(
                    fname,
                    "center_offset_wcs[1]",
                    rot.center_offset_wcs[1].value_mm,
                )?,
            ];
            let placement = rot.resolve_placement(stock);
            build_rotary_module_mesh(
                fname,
                stock,
                placement,
                RotaryModuleBuildParams {
                    axis: rot.axis,
                    chuck_end_positive: rot.chuck_end_positive,
                    center_offset_wcs,
                    headstock_length: validate_positive(
                        fname,
                        "headstock_length",
                        rot.headstock_length.value_mm,
                    )?,
                    headstock_width: validate_positive(
                        fname,
                        "headstock_width",
                        rot.headstock_width.value_mm,
                    )?,
                    headstock_height: validate_positive(
                        fname,
                        "headstock_height",
                        rot.headstock_height.value_mm,
                    )?,
                    chuck_kind: rot.chuck_kind,
                    jaw_orientation: rot.jaw_orientation,
                    chuck_diameter: validate_positive(
                        fname,
                        "chuck_diameter",
                        rot.chuck_diameter.value_mm,
                    )?,
                    chuck_length: validate_positive(
                        fname,
                        "chuck_length",
                        rot.chuck_length.value_mm,
                    )?,
                    jaw_protrusion: validate_non_negative(
                        fname,
                        "jaw_protrusion",
                        rot.jaw_protrusion.value_mm,
                    )?,
                    jaw_radial_step: validate_non_negative(
                        fname,
                        "jaw_radial_step",
                        rot.jaw_radial_step.value_mm,
                    )?,
                    include_tailstock: rot.include_tailstock,
                    tailstock_length: validate_positive(
                        fname,
                        "tailstock_length",
                        rot.tailstock_length.value_mm,
                    )?,
                    tailstock_width: validate_positive(
                        fname,
                        "tailstock_width",
                        rot.tailstock_width.value_mm,
                    )?,
                    tailstock_height: validate_positive(
                        fname,
                        "tailstock_height",
                        rot.tailstock_height.value_mm,
                    )?,
                    center_cone_length: validate_non_negative(
                        fname,
                        "center_cone_length",
                        rot.center_cone_length.value_mm,
                    )?,
                    include_base_plate: rot.include_base_plate,
                    base_plate_thickness: validate_positive(
                        fname,
                        "base_plate_thickness",
                        rot.base_plate_thickness.value_mm,
                    )?,
                    base_plate_width: validate_positive(
                        fname,
                        "base_plate_width",
                        rot.base_plate_width.value_mm,
                    )?,
                },
            )?
        }
        FixtureKind::VBlock(spec) => build_vblock_geometry(fname, stock, spec)?,
        FixtureKind::ParallelsPair(spec) => build_parallels_pair_geometry(fname, stock, spec)?,
        FixtureKind::SetupBlock123(spec) => build_setup_block_123_geometry(fname, stock, spec)?,
    };

    if mesh_wcs.is_empty() || !mesh_wcs.bounds().is_valid() {
        return Err(CamError::InvalidFixture {
            fixture_name: fname.to_string(),
            reason: "resolved fixture solid contains no valid triangles".to_string(),
        });
    }

    let color_rgba = eval_fix.effective_color_rgba();
    let is_spoilboard = matches!(eval_fix.kind, FixtureKind::Spoilboard { .. });
    let aabb_wcs = mesh_wcs.bounds();
    Ok(ResolvedFixtureSolid {
        fixture_id: eval_fix.id,
        name: eval_fix.name,
        mesh_wcs,
        aabb_wcs,
        footprint_2d,
        clearance_margin_mm,
        allowed_overcut_mm,
        is_spoilboard,
        color_rgba,
        plate_grid_overlay,
    })
}

pub(super) fn validate_finite(
    fixture_name: &str,
    field: &'static str,
    v: f64,
) -> Result<f64, CamError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!("field '{field}' must be finite (got {v})"),
        })
    }
}

pub(super) fn validate_positive(
    fixture_name: &str,
    field: &'static str,
    v: f64,
) -> Result<f64, CamError> {
    if v.is_finite() && v > 1e-6 {
        Ok(v)
    } else {
        Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!("field '{field}' must be finite and > 0 (got {v:.4} mm)"),
        })
    }
}

pub(super) fn validate_non_negative(
    fixture_name: &str,
    field: &'static str,
    v: f64,
) -> Result<f64, CamError> {
    if v.is_finite() && v >= -1e-9 {
        Ok(v.max(0.0))
    } else {
        Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!("field '{field}' must be finite and >= 0 (got {v:.4} mm)"),
        })
    }
}

struct ViseBuildParams {
    clamp_axis: ViseClampAxis,
    jaw_width: f64,
    jaw_thickness: f64,
    jaw_height: f64,
    grip_depth: f64,
    step_shelf_depth: f64,
    step_shelf_height: f64,
    include_parallels: bool,
    parallel_thickness: f64,
    center_offset_along_jaw: f64,
    fixed_jaw_side: ViseFixedSide,
    include_vise_body: bool,
    body_length: f64,
    body_height: f64,
}

fn build_vise_jaws_geometry(
    fixture_name: &str,
    stock_aabb: &Aabb3,
    p: ViseBuildParams,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    if !stock_aabb.is_valid() {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: "cannot resolve ViseJaws without valid stock bounds".to_string(),
        });
    }
    if p.jaw_height <= p.grip_depth + 0.05 {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!(
                "jaw_height ({:.2} mm) must exceed grip_depth ({:.2} mm)",
                p.jaw_height, p.grip_depth
            ),
        });
    }

    let stock_c = stock_aabb.center();
    let (clamp_min, clamp_max, along_center) = match p.clamp_axis {
        ViseClampAxis::Y => (
            stock_aabb.min.y,
            stock_aabb.max.y,
            stock_c.x + p.center_offset_along_jaw,
        ),
        ViseClampAxis::X => (
            stock_aabb.min.x,
            stock_aabb.max.x,
            stock_c.y + p.center_offset_along_jaw,
        ),
    };
    let clamp_span = (clamp_max - clamp_min).max(0.0);
    let along_min = along_center - 0.5 * p.jaw_width;
    let along_max = along_center + 0.5 * p.jaw_width;

    let z_stock_bot = stock_aabb.min.z;
    let z_jaw_top = z_stock_bot + p.grip_depth;
    let z_jaw_bot = z_jaw_top - p.jaw_height;

    let has_shelf = p.step_shelf_depth > 1e-4 && p.step_shelf_height > 1e-4;
    let shelf_d = if has_shelf {
        p.step_shelf_depth.min(0.45 * clamp_span)
    } else {
        0.0
    };
    let shelf_bot_z = if has_shelf {
        (z_stock_bot - p.step_shelf_height).max(z_jaw_bot)
    } else {
        z_stock_bot
    };

    let mut mb = MeshBuilder::new();
    let mut fp_sets: Vec<RegionSet2D> = Vec::new();

    // Helper: map `(clamp_coord, along_coord, z)` -> Setup WCS `DVec3`
    let to_wcs = |u_clamp: f64, v_along: f64, z: f64| -> DVec3 {
        match p.clamp_axis {
            ViseClampAxis::Y => DVec3::new(v_along, u_clamp, z),
            ViseClampAxis::X => DVec3::new(u_clamp, v_along, z),
        }
    };
    let rect_fp = |u0: f64, u1: f64, v0: f64, v1: f64| -> RegionSet2D {
        let (x0, x1, y0, y1) = match p.clamp_axis {
            ViseClampAxis::Y => (v0.min(v1), v0.max(v1), u0.min(u1), u0.max(u1)),
            ViseClampAxis::X => (u0.min(u1), u0.max(u1), v0.min(v1), v0.max(v1)),
        };
        region_from_rect(x0, y0, x1, y1)
    };

    // Build Positive (+side) and Negative (-side) jaws
    for (is_pos, face_edge, outward_sign) in
        [(true, clamp_max, 1.0_f64), (false, clamp_min, -1.0_f64)]
    {
        let is_fixed = (is_pos && p.fixed_jaw_side == ViseFixedSide::Positive)
            || (!is_pos && p.fixed_jaw_side == ViseFixedSide::Negative);
        let face_id = if is_fixed { 1 } else { 2 };

        let u_inner = face_edge;
        let u_outer = face_edge + outward_sign * p.jaw_thickness;

        if has_shelf && shelf_d > 1e-4 {
            // Watertight single-solid stepped jaw extruded along `along_min..along_max`.
            // 2D cross-section in `(r, z)` where `r = 0` at `u_inner`, `+` outward, `-` inward:
            let profile_rz: Vec<(f64, f64)> = if shelf_bot_z > z_jaw_bot + 1e-5 {
                vec![
                    (0.0, z_jaw_bot),
                    (p.jaw_thickness, z_jaw_bot),
                    (p.jaw_thickness, z_jaw_top),
                    (0.0, z_jaw_top),
                    (0.0, z_stock_bot),
                    (-shelf_d, z_stock_bot),
                    (-shelf_d, shelf_bot_z),
                    (0.0, shelf_bot_z),
                ]
            } else {
                vec![
                    (-shelf_d, z_jaw_bot),
                    (p.jaw_thickness, z_jaw_bot),
                    (p.jaw_thickness, z_jaw_top),
                    (0.0, z_jaw_top),
                    (0.0, z_stock_bot),
                    (-shelf_d, z_stock_bot),
                ]
            };
            mb.push_extruded_jaw_profile(
                &profile_rz,
                face_edge,
                outward_sign,
                along_min,
                along_max,
                p.clamp_axis,
                face_id,
            );
            let u_shelf = face_edge - outward_sign * shelf_d;
            fp_sets.push(rect_fp(u_shelf, u_outer, along_min, along_max));
        } else {
            let p_min = to_wcs(u_inner.min(u_outer), along_min, z_jaw_bot);
            let p_max = to_wcs(u_inner.max(u_outer), along_max, z_jaw_top);
            mb.push_aabb_box(p_min, p_max, face_id);
            fp_sets.push(rect_fp(u_inner, u_outer, along_min, along_max));
        }

        // Optional machinist parallels tucked under the stock bottom against each jaw face
        if p.include_parallels && p.parallel_thickness > 1e-4 && z_stock_bot > z_jaw_bot + 0.5 {
            let par_top_z = if has_shelf && shelf_d > 1e-4 {
                shelf_bot_z
            } else {
                z_stock_bot
            };
            if par_top_z > z_jaw_bot + 0.5 {
                let par_t = p.parallel_thickness.min(0.45 * clamp_span);
                let par_u0 = face_edge;
                let par_u1 = face_edge - outward_sign * par_t;
                let p_min = to_wcs(par_u0.min(par_u1), along_min, z_jaw_bot);
                let p_max = to_wcs(par_u0.max(par_u1), along_max, par_top_z);
                mb.push_aabb_box(p_min, p_max, 3);
                fp_sets.push(rect_fp(par_u0, par_u1, along_min, along_max));
            }
        }
    }

    // Optional low-profile vise base body seated cleanly beneath the fixed and movable jaws.
    if p.include_vise_body {
        let base_thickness = if p.body_height > p.jaw_height + 1e-4 {
            p.body_height - p.jaw_height
        } else {
            15.0
        };
        let eff_body_len = p.body_length.max(clamp_span + 2.0 * p.jaw_thickness);
        let clamp_center = 0.5 * (clamp_min + clamp_max);
        let u_body_min = clamp_center - 0.5 * eff_body_len;
        let u_body_max = clamp_center + 0.5 * eff_body_len;
        let z_base_top = z_jaw_bot;
        let z_base_bot = z_jaw_bot - base_thickness;
        mb.push_aabb_box(
            to_wcs(u_body_min, along_min, z_base_bot),
            to_wcs(u_body_max, along_max, z_base_top),
            4,
        );
        fp_sets.push(rect_fp(u_body_min, u_body_max, along_min, along_max));
    }

    Ok((mb.finish(), RegionSet2D::union_many(&mut fp_sets)))
}

struct ToeClampBuildParams {
    anchor_xy: DVec2,
    z_contact: f64,
    yaw_rad: f64,
    strap_length: f64,
    strap_width: f64,
    strap_height: f64,
    nose_overhang: f64,
    stud_diameter: f64,
    stud_height_above_strap: f64,
}

fn build_toe_clamp_geometry(
    fixture_name: &str,
    stock_aabb: &Aabb3,
    p: ToeClampBuildParams,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    if p.nose_overhang >= p.strap_length - 1e-4 {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!(
                "nose_overhang ({:.2} mm) must be smaller than strap_length ({:.2} mm)",
                p.nose_overhang, p.strap_length
            ),
        });
    }

    let (sin_y, cos_y) = p.yaw_rad.sin_cos();
    let u_dir = DVec2::new(cos_y, sin_y); // Outward along clamp strap away from stock
    let v_dir = DVec2::new(-sin_y, cos_y);

    let u_front = -p.nose_overhang;
    let u_back = p.strap_length - p.nose_overhang;
    let half_w = 0.5 * p.strap_width;

    let mut mb = MeshBuilder::new();
    let mut fp_sets = Vec::new();

    // 1. Strap bar body (u in [u_front, u_back], v in [-half_w, half_w], z in [z_contact, z_contact + strap_height])
    let strap_center_u = 0.5 * (u_front + u_back);
    let strap_center_xy = p.anchor_xy + u_dir * strap_center_u;
    mb.push_oriented_box(
        DVec3::new(
            strap_center_xy.x,
            strap_center_xy.y,
            p.z_contact + 0.5 * p.strap_height,
        ),
        DVec3::new(p.strap_length, p.strap_width, p.strap_height),
        p.yaw_rad,
        1,
    );
    fp_sets.push(region_from_oriented_rect(
        strap_center_xy,
        p.strap_length,
        p.strap_width,
        p.yaw_rad,
    ));

    // 2. Heel / step-block riser supporting rear end of strap down to stock bottom
    let riser_bot_z = if stock_aabb.is_valid() {
        stock_aabb.min.z
    } else {
        p.z_contact - 15.0
    };
    if p.z_contact > riser_bot_z + 0.5 {
        let heel_len = (p.strap_length * 0.30).clamp(4.0, 18.0).min(u_back);
        if heel_len > 0.5 {
            let heel_u_center = u_back - 0.5 * heel_len;
            let heel_xy = p.anchor_xy + u_dir * heel_u_center;
            let heel_h = p.z_contact - riser_bot_z;
            mb.push_oriented_box(
                DVec3::new(heel_xy.x, heel_xy.y, riser_bot_z + 0.5 * heel_h),
                DVec3::new(heel_len, p.strap_width, heel_h),
                p.yaw_rad,
                2,
            );
        }
    }

    // 3. Clamping T-slot stud + nut tower protruding above strap top
    if p.stud_diameter > 1e-4 && p.stud_height_above_strap > 1e-4 {
        let stud_r = 0.5 * p.stud_diameter;
        let stud_u = (0.45 * u_back).clamp(stud_r.min(0.5 * u_back), (u_back - stud_r).max(0.0));
        let stud_xy = p.anchor_xy + u_dir * stud_u;
        let z0 = p.z_contact + p.strap_height;
        let z1 = z0 + p.stud_height_above_strap;
        mb.push_cylinder_z(stud_xy, z0, z1, stud_r, 24, 3);
        fp_sets.push(RegionSet2D::from_circle(stud_xy, stud_r));
    }

    let _ = (v_dir, half_w);
    Ok((mb.finish(), RegionSet2D::union_many(&mut fp_sets)))
}

fn build_spoilboard_geometry(
    fixture_name: &str,
    stock_aabb: &Aabb3,
    z_top: f64,
    thickness: f64,
    margin_xy: f64,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    if !stock_aabb.is_valid() {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: "cannot resolve Spoilboard without valid stock bounds".to_string(),
        });
    }
    let min = DVec3::new(
        stock_aabb.min.x - margin_xy,
        stock_aabb.min.y - margin_xy,
        z_top - thickness,
    );
    let max = DVec3::new(
        stock_aabb.max.x + margin_xy,
        stock_aabb.max.y + margin_xy,
        z_top,
    );
    let mut mb = MeshBuilder::new();
    mb.push_aabb_box(min, max, 1);
    let fp = region_from_rect(min.x, min.y, max.x, max.y);
    Ok((mb.finish(), fp))
}

struct FixturePlateBuildParams {
    preset: FixturePlatePreset,
    grid_pitch: f64,
    origin_xy: DVec2,
    z_top: f64,
    stock_aabb: Aabb3,
    plate_width_x: f64,
    plate_depth_y: f64,
    plate_thickness: f64,
    hole_pattern: FixtureGridPattern,
    threaded_hole_dia: f64,
    dowel_hole_dia: f64,
}

fn build_fixture_plate_geometry(
    fixture_name: &str,
    p: FixturePlateBuildParams,
    pins: &[FixturePlatePin],
    clamps: &[FixturePlateClamp],
) -> Result<(TriMesh3D, RegionSet2D, FixturePlateGridOverlay), CamError> {
    let half_x = 0.5 * p.plate_width_x;
    let half_y = 0.5 * p.plate_depth_y;
    let slab_min = DVec3::new(
        p.origin_xy.x - half_x,
        p.origin_xy.y - half_y,
        p.z_top - p.plate_thickness,
    );
    let slab_max = DVec3::new(p.origin_xy.x + half_x, p.origin_xy.y + half_y, p.z_top);

    let mut mb = MeshBuilder::new();
    mb.push_aabb_box(slab_min, slab_max, 1);

    let mut raised_fp_sets: Vec<RegionSet2D> = Vec::with_capacity(pins.len() + clamps.len() * 2);

    for pin in pins {
        let dia = validate_positive(fixture_name, "pin.diameter", pin.diameter.value_mm)?;
        let protrusion =
            validate_positive(fixture_name, "pin.protrusion", pin.protrusion.value_mm)?;
        let pin_xy = grid_coord_to_xy_mm(p.origin_xy, p.grid_pitch, p.hole_pattern, pin.grid);
        let radius = 0.5 * dia;
        mb.push_cylinder_z(pin_xy, p.z_top, p.z_top + protrusion, radius, 24, 2);
        raised_fp_sets.push(RegionSet2D::from_circle(pin_xy, radius));
    }

    for clamp in clamps {
        let yaw_rad = validate_finite(fixture_name, "clamp.yaw_deg", clamp.yaw_deg)?.to_radians();
        let strap_length = validate_positive(
            fixture_name,
            "clamp.strap_length",
            clamp.strap_length.value_mm,
        )?;
        let strap_width = validate_positive(
            fixture_name,
            "clamp.strap_width",
            clamp.strap_width.value_mm,
        )?;
        let strap_height = validate_positive(
            fixture_name,
            "clamp.strap_height",
            clamp.strap_height.value_mm,
        )?;
        let nose_overhang = validate_non_negative(
            fixture_name,
            "clamp.nose_overhang",
            clamp.nose_overhang.value_mm,
        )?;
        if nose_overhang > strap_length + 1e-4 {
            return Err(CamError::InvalidFixture {
                fixture_name: fixture_name.to_string(),
                reason: format!(
                    "clamp '{}' nose_overhang ({nose_overhang:.2} mm) cannot exceed strap_length ({strap_length:.2} mm)",
                    clamp.name
                ),
            });
        }
        let bolt_diameter = validate_non_negative(
            fixture_name,
            "clamp.bolt_diameter",
            clamp.bolt_diameter.value_mm,
        )?;
        let bolt_head_height = validate_non_negative(
            fixture_name,
            "clamp.bolt_head_height",
            clamp.bolt_head_height.value_mm,
        )?;
        let z_offset = validate_finite(fixture_name, "clamp.z_offset", clamp.z_offset.value_mm)?;
        let z_contact = clamp.z_reference.resolve_z_wcs(&p.stock_aabb) + z_offset;

        let bolt_xy =
            grid_coord_to_xy_mm(p.origin_xy, p.grid_pitch, p.hole_pattern, clamp.bolt_grid);
        let (sin_y, cos_y) = yaw_rad.sin_cos();
        let u_dir = DVec2::new(cos_y, sin_y);

        // Strap spans `u in [-(strap_length - nose_overhang), +nose_overhang]` so bolt at `u = 0`
        // is always contained within the strap body, seated flush on `z_contact`.
        let strap_center_u = nose_overhang - 0.5 * strap_length;
        let strap_center_xy = bolt_xy + u_dir * strap_center_u;
        mb.push_oriented_box(
            DVec3::new(
                strap_center_xy.x,
                strap_center_xy.y,
                z_contact + 0.5 * strap_height,
            ),
            DVec3::new(strap_length, strap_width, strap_height),
            yaw_rad,
            3,
        );
        raised_fp_sets.push(region_from_oriented_rect(
            strap_center_xy,
            strap_length,
            strap_width,
            yaw_rad,
        ));

        if bolt_diameter > 1e-4 {
            let bolt_r = 0.5 * bolt_diameter;
            let mut pushed_bolt = false;
            // Vertical bolt / stud shaft grounding elevated clamps to the fixture plate surface.
            if z_contact > p.z_top + 1e-4 {
                mb.push_cylinder_z(bolt_xy, p.z_top, z_contact, bolt_r, 24, 4);
                pushed_bolt = true;
            }
            // Bolt head / nut cap seated cleanly on top of the clamp strap (non-overlapping manifold).
            if bolt_head_height > 1e-4 {
                let z0 = z_contact + strap_height;
                let z1 = z0 + bolt_head_height;
                mb.push_cylinder_z(bolt_xy, z0, z1, bolt_r, 24, 4);
                pushed_bolt = true;
            }
            if pushed_bolt {
                raised_fp_sets.push(RegionSet2D::from_circle(bolt_xy, bolt_r));
            }
        }
    }

    let footprint = if raised_fp_sets.is_empty() {
        region_from_rect(slab_min.x, slab_min.y, slab_max.x, slab_max.y)
    } else {
        RegionSet2D::union_many(&mut raised_fp_sets)
    };

    let holes = enumerate_plate_grid_holes(
        p.origin_xy,
        p.grid_pitch,
        p.hole_pattern,
        p.plate_width_x,
        p.plate_depth_y,
        p.threaded_hole_dia,
        p.dowel_hole_dia,
    );
    let overlay = FixturePlateGridOverlay {
        preset: p.preset,
        origin_xy_wcs: p.origin_xy,
        z_top_wcs: p.z_top,
        plate_width_x_mm: p.plate_width_x,
        plate_depth_y_mm: p.plate_depth_y,
        grid_pitch_mm: p.grid_pitch,
        hole_pattern: p.hole_pattern,
        threaded_hole_dia_mm: p.threaded_hole_dia,
        dowel_hole_dia_mm: p.dowel_hole_dia,
        holes,
    };

    Ok((mb.finish(), footprint, overlay))
}

fn build_box_keepout_geometry(
    center_wcs: DVec3,
    size_wcs: DVec3,
    yaw_rad: f64,
) -> (TriMesh3D, RegionSet2D) {
    let mut mb = MeshBuilder::new();
    mb.push_oriented_box(center_wcs, size_wcs, yaw_rad, 1);
    let fp = region_from_oriented_rect(
        DVec2::new(center_wcs.x, center_wcs.y),
        size_wcs.x,
        size_wcs.y,
        yaw_rad,
    );
    (mb.finish(), fp)
}

fn build_cylinder_keepout_geometry(
    center_xy: DVec2,
    z_bottom: f64,
    z_top: f64,
    diameter: f64,
) -> (TriMesh3D, RegionSet2D) {
    let radius = 0.5 * diameter;
    let mut mb = MeshBuilder::new();
    mb.push_cylinder_z(center_xy, z_bottom, z_top, radius, 32, 1);
    let fp = RegionSet2D::from_circle(center_xy, radius);
    (mb.finish(), fp)
}

struct RotaryModuleBuildParams {
    axis: RotaryAxisKind,
    chuck_end_positive: bool,
    center_offset_wcs: [f64; 2],
    headstock_length: f64,
    headstock_width: f64,
    headstock_height: f64,
    chuck_kind: RotaryChuckKind,
    jaw_orientation: RotaryJawOrientation,
    chuck_diameter: f64,
    chuck_length: f64,
    jaw_protrusion: f64,
    jaw_radial_step: f64,
    include_tailstock: bool,
    tailstock_length: f64,
    tailstock_width: f64,
    tailstock_height: f64,
    center_cone_length: f64,
    include_base_plate: bool,
    base_plate_thickness: f64,
    base_plate_width: f64,
}

fn push_component_xy_footprint(
    vertices: &[DVec3],
    start_idx: usize,
    fp_sets: &mut Vec<RegionSet2D>,
) {
    let pts: Vec<DVec2> = vertices[start_idx..]
        .iter()
        .filter(|v| v.is_finite())
        .map(|v| DVec2::new(v.x, v.y))
        .collect();
    if let Some(reg) = region_from_convex_hull_2d(&pts)
        && !reg.is_empty()
    {
        fp_sets.push(reg);
    }
}

/// Builds a strictly watertight, closed-manifold 3D collision mesh and exact 2D XY keep-out
/// footprint for a [`FixtureKind::RotaryModule`] assembly (headstock housing, cylindrical chuck,
/// auto-opening 3-jaw at `120 deg` or 4-jaw at `90 deg` stepped jaws in forward/reverse
/// orientation clamping the exterior of `stock` with `0.1 mm` clearance, optional live-center
/// tailstock, and optional mounting base plate).
fn build_rotary_module_mesh(
    _fixture_name: &str,
    stock: &ResolvedStockGeometry,
    placement: RotaryModulePlacement,
    p: RotaryModuleBuildParams,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    let (origin, e_u, e_v, e_w) = rotary_module_frame(p.axis, p.center_offset_wcs);

    // `+dir_sign` moves outward from the workpiece into the chuck body & headstock housing.
    let dir_sign = if p.chuck_end_positive { 1.0 } else { -1.0 };
    let chuck_face_u = placement.chuck_face_u_mm;
    let chuck_back_u = chuck_face_u + dir_sign * p.chuck_length;
    let headstock_back_u = chuck_back_u + dir_sign * p.headstock_length;

    let chuck_r = 0.5 * p.chuck_diameter;
    // Centerline sits at 58% of headstock height above the mounting base so the chuck clears the base plate.
    let w_base = -(0.58 * p.headstock_height);
    let w_head_top = w_base + p.headstock_height;

    let mut mb = MeshBuilder::new();
    let mut fp_sets: Vec<RegionSet2D> = Vec::new();

    // 1. Headstock housing block (face_id = 1)
    let v_start = mb.vertices.len();
    mb.push_frame_box(
        origin,
        e_u,
        e_v,
        e_w,
        chuck_back_u.min(headstock_back_u),
        chuck_back_u.max(headstock_back_u),
        -0.5 * p.headstock_width,
        0.5 * p.headstock_width,
        w_base,
        w_head_top,
        1,
    );
    push_component_xy_footprint(&mb.vertices, v_start, &mut fp_sets);

    // 2. Cylindrical chuck body (face_id = 2)
    let v_start = mb.vertices.len();
    mb.push_frame_cylinder(
        origin,
        e_u,
        e_v,
        e_w,
        chuck_face_u.min(chuck_back_u),
        chuck_face_u.max(chuck_back_u),
        chuck_r,
        32,
        2,
    );
    push_component_xy_footprint(&mb.vertices, v_start, &mut fp_sets);

    // 3. Stepped radial chuck jaws auto-opening to clamp outside `stock` (+0.1 mm visual clearance):
    //    3 jaws @ 120 deg (`ThreeJaw`) or 4 jaws @ 90 deg (`FourJaw`).
    if p.jaw_protrusion > 1e-4 {
        let jaw_count = p.chuck_kind.jaw_count();
        let jaw_width = (p.chuck_diameter * 0.22).clamp(6.0, 18.0);
        let half_jw = 0.5 * jaw_width;
        let jaw_len = p.jaw_protrusion;
        let jaw_mid = 0.5 * jaw_len;
        let jaw_radial_thickness = p.jaw_radial_step.max(3.0);

        // Unit vector pointing FROM chuck face TOWARD workpiece
        let e_ax = if dir_sign > 0.0 { -e_u } else { e_u };
        let jaw_origin = origin + e_u * chuck_face_u;

        for k in 0..jaw_count {
            let th = TAU * (k as f64) / (jaw_count as f64);
            let (s, c) = th.sin_cos();
            let e_r = e_v * c + e_w * s;
            // Choose `e_tan` so `(e_ax, e_r, e_tan)` is strictly right-handed (`e_ax x e_r = e_tan`).
            let e_tan = e_ax.cross(e_r);

            let r_stock_k = jaw_stock_radial_extent_mm(stock, p.axis, origin, e_u, e_v, e_w, th);
            let r_grip = r_stock_k + 0.1;

            // Build strictly simple CCW 2D stepped jaw profile in `(u_local, r)` where `u_local = 0`
            // sits on `chuck_face_u` and `u_local = jaw_len` reaches `placement.jaw_tip_u_mm`.
            let jaw_profile_ur: Vec<(f64, f64)> = match p.jaw_orientation {
                RotaryJawOrientation::Forward => {
                    let r_outer_base = chuck_r.max(r_grip + jaw_radial_thickness + 2.0);
                    let step = p
                        .jaw_radial_step
                        .min((r_outer_base - r_grip - 2.0).max(0.0));
                    if step > 1e-3 {
                        let r_outer_tip = r_outer_base - step;
                        vec![
                            (0.0, r_grip),
                            (jaw_len, r_grip),
                            (jaw_len, r_outer_tip),
                            (jaw_mid, r_outer_tip),
                            (jaw_mid, r_outer_base),
                            (0.0, r_outer_base),
                        ]
                    } else {
                        vec![
                            (0.0, r_grip),
                            (jaw_len, r_grip),
                            (jaw_len, r_outer_base),
                            (0.0, r_outer_base),
                        ]
                    }
                }
                RotaryJawOrientation::Reverse => {
                    let r_outer_base = chuck_r.max(r_grip + 3.0);
                    let step = p.jaw_radial_step.min(chuck_r * 0.65);
                    if step > 1e-3 {
                        let r_outer_tip = r_outer_base + step;
                        vec![
                            (0.0, r_grip),
                            (jaw_len, r_grip),
                            (jaw_len, r_outer_tip),
                            (jaw_mid, r_outer_tip),
                            (jaw_mid, r_outer_base),
                            (0.0, r_outer_base),
                        ]
                    } else {
                        vec![
                            (0.0, r_grip),
                            (jaw_len, r_grip),
                            (jaw_len, r_outer_base),
                            (0.0, r_outer_base),
                        ]
                    }
                }
            };

            let v_start = mb.vertices.len();
            mb.push_extruded_frame_profile(
                &jaw_profile_ur,
                jaw_origin,
                e_ax,
                e_r,
                e_tan,
                -half_jw,
                half_jw,
                3,
            );
            push_component_xy_footprint(&mb.vertices, v_start, &mut fp_sets);
        }
    }

    // 4. Optional opposite-end tailstock housing + live-center tapered cone (face_id = 4, 5)
    let mut base_u_min = chuck_face_u.min(headstock_back_u);
    let mut base_u_max = chuck_face_u.max(headstock_back_u);
    if p.include_tailstock
        && let Some(tail_tip_u) = placement.tailstock_tip_u_mm
    {
        // Tailstock extends away from the stock in the `-dir_sign` direction.
        let tail_face_u = tail_tip_u - dir_sign * p.center_cone_length;
        let tail_back_u = tail_face_u - dir_sign * p.tailstock_length;

        if p.center_cone_length > 1e-4 {
            let cone_r = (0.18 * p.chuck_diameter).clamp(4.0, 12.0);
            let v_start = mb.vertices.len();
            mb.push_frame_cone(
                origin,
                e_u,
                e_v,
                e_w,
                tail_face_u,
                tail_tip_u,
                cone_r,
                24,
                4,
            );
            push_component_xy_footprint(&mb.vertices, v_start, &mut fp_sets);
        }

        let v_start = mb.vertices.len();
        mb.push_frame_box(
            origin,
            e_u,
            e_v,
            e_w,
            tail_face_u.min(tail_back_u),
            tail_face_u.max(tail_back_u),
            -0.5 * p.tailstock_width,
            0.5 * p.tailstock_width,
            w_base,
            w_base + p.tailstock_height,
            5,
        );
        push_component_xy_footprint(&mb.vertices, v_start, &mut fp_sets);

        base_u_min = base_u_min.min(tail_face_u.min(tail_back_u));
        base_u_max = base_u_max.max(tail_face_u.max(tail_back_u));
    }

    // 5. Optional mounting base plate slab underneath headstock (& spanning to tailstock when enabled)
    if p.include_base_plate {
        mb.push_frame_box(
            origin,
            e_u,
            e_v,
            e_w,
            base_u_min,
            base_u_max,
            -0.5 * p.base_plate_width,
            0.5 * p.base_plate_width,
            w_base - p.base_plate_thickness,
            w_base,
            6,
        );
    }

    let footprint = if fp_sets.is_empty() {
        let b = TriMesh3D::from_indexed_with_faces(mb.vertices.clone(), &mb.indexed_faces).bounds();
        region_from_rect(b.min.x, b.min.y, b.max.x, b.max.y)
    } else {
        RegionSet2D::union_many(&mut fp_sets)
    };

    Ok((mb.finish(), footprint))
}

fn build_imported_model_geometry(
    fixture_name: &str,
    cad_doc: &CadDocument,
    offset_wcs: DVec3,
    rotate_deg: [f64; 3],
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    let rot_mat = DMat3::from_rotation_z(rotate_deg[2].to_radians())
        * DMat3::from_rotation_y(rotate_deg[1].to_radians())
        * DMat3::from_rotation_x(rotate_deg[0].to_radians());
    let xform = |p: DVec3| rot_mat * p + offset_wcs;

    let mut vertices: Vec<DVec3> = Vec::new();
    let mut indexed_faces: Vec<([u32; 3], u32)> = Vec::new();

    if !cad_doc.meshes.is_empty() {
        for (m_idx, mesh_body) in cad_doc.meshes.iter().enumerate() {
            let Ok(base) = u32::try_from(vertices.len()) else {
                break;
            };
            vertices.reserve(mesh_body.vertices_mm.len());
            for &v in &mesh_body.vertices_mm {
                vertices.push(xform(v));
            }
            indexed_faces.reserve(mesh_body.triangles.len());
            for tri in &mesh_body.triangles {
                indexed_faces.push((
                    [
                        base + tri.indices[0],
                        base + tri.indices[1],
                        base + tri.indices[2],
                    ],
                    (m_idx + 1) as u32,
                ));
            }
        }
    } else if !cad_doc.render_mesh.indices.is_empty() {
        let rm = &cad_doc.render_mesh;
        vertices.reserve(rm.vertices.len());
        for v in &rm.vertices {
            let p = DVec3::new(
                f64::from(v.position_mm[0]),
                f64::from(v.position_mm[1]),
                f64::from(v.position_mm[2]),
            );
            vertices.push(xform(p));
        }
        indexed_faces.reserve(rm.indices.len() / 3);
        for &[i0, i1, i2] in rm.indices.as_chunks::<3>().0 {
            let fid = rm.vertices.get(i0 as usize).map_or(0, |v| v.face_id);
            indexed_faces.push(([i0, i1, i2], fid));
        }
    }

    if indexed_faces.is_empty() {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!(
                "imported fixture model '{}' contains no triangles",
                cad_doc.source_name
            ),
        });
    }

    let pts_2d: Vec<DVec2> = vertices
        .iter()
        .filter(|v| v.is_finite())
        .map(|v| DVec2::new(v.x, v.y))
        .collect();
    let mesh = TriMesh3D::from_indexed_with_faces(vertices, &indexed_faces);
    let footprint = region_from_convex_hull_2d(&pts_2d).unwrap_or_else(|| {
        let b = mesh.bounds();
        region_from_rect(b.min.x, b.min.y, b.max.x, b.max.y)
    });
    Ok((mesh, footprint))
}

// ============================================================================
// Exact Watertight Parametric Mesh Builder
// ============================================================================

pub(super) struct MeshBuilder {
    vertices: Vec<DVec3>,
    indexed_faces: Vec<([u32; 3], u32)>,
}

impl MeshBuilder {
    pub(super) fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indexed_faces: Vec::new(),
        }
    }

    pub(super) fn push_aabb_box(&mut self, min: DVec3, max: DVec3, face_id: u32) {
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let corners = [
            DVec3::new(min.x, min.y, min.z), // 0
            DVec3::new(max.x, min.y, min.z), // 1
            DVec3::new(max.x, max.y, min.z), // 2
            DVec3::new(min.x, max.y, min.z), // 3
            DVec3::new(min.x, min.y, max.z), // 4
            DVec3::new(max.x, min.y, max.z), // 5
            DVec3::new(max.x, max.y, max.z), // 6
            DVec3::new(min.x, max.y, max.z), // 7
        ];
        self.vertices.extend_from_slice(&corners);
        // Strictly outward-facing CCW winding
        let tris: [[u32; 3]; 12] = [
            // Bottom (-Z)
            [0, 2, 1],
            [0, 3, 2],
            // Top (+Z)
            [4, 5, 6],
            [4, 6, 7],
            // Front (-Y)
            [0, 1, 5],
            [0, 5, 4],
            // Back (+Y)
            [3, 7, 6],
            [3, 6, 2],
            // Left (-X)
            [0, 4, 7],
            [0, 7, 3],
            // Right (+X)
            [1, 2, 6],
            [1, 6, 5],
        ];
        for [a, b, c] in tris {
            self.indexed_faces
                .push(([base + a, base + b, base + c], face_id));
        }
    }

    pub(super) fn push_oriented_box(
        &mut self,
        center: DVec3,
        size: DVec3,
        yaw_rad: f64,
        face_id: u32,
    ) {
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let (s, c) = yaw_rad.sin_cos();
        let hx = 0.5 * size.x;
        let hy = 0.5 * size.y;
        let hz = 0.5 * size.z;
        let local = [
            DVec3::new(-hx, -hy, -hz),
            DVec3::new(hx, -hy, -hz),
            DVec3::new(hx, hy, -hz),
            DVec3::new(-hx, hy, -hz),
            DVec3::new(-hx, -hy, hz),
            DVec3::new(hx, -hy, hz),
            DVec3::new(hx, hy, hz),
            DVec3::new(-hx, hy, hz),
        ];
        for lp in local {
            let wp = DVec3::new(
                center.x + lp.x * c - lp.y * s,
                center.y + lp.x * s + lp.y * c,
                center.z + lp.z,
            );
            self.vertices.push(wp);
        }
        let tris: [[u32; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        for [a, b, c] in tris {
            self.indexed_faces
                .push(([base + a, base + b, base + c], face_id));
        }
    }

    /// Extrudes a simple CCW 2D cross-section polygon `profile_rz` (in `(r, z)` where
    /// `u_clamp = face_edge + outward_sign * r`) along `along_min..along_max` into a 100%
    /// watertight manifold mesh with strictly outward normals.
    #[allow(clippy::too_many_arguments)]
    fn push_extruded_jaw_profile(
        &mut self,
        profile_rz: &[(f64, f64)],
        face_edge: f64,
        outward_sign: f64,
        along_min: f64,
        along_max: f64,
        clamp_axis: ViseClampAxis,
        face_id: u32,
    ) {
        let n = profile_rz.len();
        if n < 3 {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let to_wcs = |r: f64, z: f64, v_along: f64| -> DVec3 {
            let u = face_edge + outward_sign * r;
            match clamp_axis {
                ViseClampAxis::Y => DVec3::new(v_along, u, z),
                ViseClampAxis::X => DVec3::new(u, v_along, z),
            }
        };

        // Determine orientation parity of the mapping `(r, z, v_along) -> (x, y, z)`:
        // - For `ViseClampAxis::Y`: e_r = (0, s, 0), e_z = (0, 0, 1), e_v = (1, 0, 0) -> det = +s.
        // - For `ViseClampAxis::X`: e_r = (s, 0, 0), e_z = (0, 0, 1), e_v = (0, 1, 0) -> det = -s.
        let right_handed = match clamp_axis {
            ViseClampAxis::Y => outward_sign > 0.0,
            ViseClampAxis::X => outward_sign < 0.0,
        };

        // Front ring (`v = along_min`, indices `base..base+n`) and Back ring (`v = along_max`, indices `base+n..base+2n`)
        for &(r, z) in profile_rz {
            self.vertices.push(to_wcs(r, z, along_min));
        }
        for &(r, z) in profile_rz {
            self.vertices.push(to_wcs(r, z, along_max));
        }

        let n_u32 = n as u32;
        // Side quads around extruded perimeter
        for i in 0..n_u32 {
            let j = (i + 1) % n_u32;
            let f0 = base + i;
            let f1 = base + j;
            let b0 = base + n_u32 + i;
            let b1 = base + n_u32 + j;
            if right_handed {
                // Outward normal for CCW `(r, z)` extruded along `+e_v` points along `(e_r_edge) x (+e_v)` -> (f0, f1, b1), (f0, b1, b0)
                self.indexed_faces.push(([f0, f1, b1], face_id));
                self.indexed_faces.push(([f0, b1, b0], face_id));
            } else {
                self.indexed_faces.push(([f0, b1, f1], face_id));
                self.indexed_faces.push(([f0, b0, b1], face_id));
            }
        }

        // End caps via exact ear-clipping triangulation of simple CCW 2D polygon `profile_rz`
        let profile_pts: Vec<DVec2> = profile_rz.iter().map(|&(x, y)| DVec2::new(x, y)).collect();
        let cap_tris = chip_geom2d::ear_clip_ccw_2d(&profile_pts);
        for [i0, i1, i2] in cap_tris {
            let a = i0 as u32;
            let b = i1 as u32;
            let c = i2 as u32;
            if right_handed {
                // Front cap (`along_min`, outward normal `-e_v`) -> CW in `(r, z)`
                self.indexed_faces
                    .push(([base + a, base + c, base + b], face_id));
                // Back cap (`along_max`, outward normal `+e_v`) -> CCW in `(r, z)`
                self.indexed_faces.push((
                    [base + n_u32 + a, base + n_u32 + b, base + n_u32 + c],
                    face_id,
                ));
            } else {
                self.indexed_faces
                    .push(([base + a, base + b, base + c], face_id));
                self.indexed_faces.push((
                    [base + n_u32 + a, base + n_u32 + c, base + n_u32 + b],
                    face_id,
                ));
            }
        }
    }

    pub(super) fn push_cylinder_z(
        &mut self,
        center_xy: DVec2,
        z_min: f64,
        z_max: f64,
        radius: f64,
        segs: usize,
        face_id: u32,
    ) {
        let segs = segs.max(8);
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let n = segs as u32;
        // Bottom ring: base .. base + n
        // Top ring:    base + n .. base + 2*n
        // Bottom ctr:  base + 2*n
        // Top ctr:     base + 2*n + 1
        for k in 0..segs {
            let th = TAU * (k as f64) / (segs as f64);
            let x = center_xy.x + radius * th.cos();
            let y = center_xy.y + radius * th.sin();
            self.vertices.push(DVec3::new(x, y, z_min));
        }
        for k in 0..segs {
            let th = TAU * (k as f64) / (segs as f64);
            let x = center_xy.x + radius * th.cos();
            let y = center_xy.y + radius * th.sin();
            self.vertices.push(DVec3::new(x, y, z_max));
        }
        let c_bot = base + 2 * n;
        let c_top = base + 2 * n + 1;
        self.vertices
            .push(DVec3::new(center_xy.x, center_xy.y, z_min));
        self.vertices
            .push(DVec3::new(center_xy.x, center_xy.y, z_max));

        for k in 0..n {
            let kn = (k + 1) % n;
            let b0 = base + k;
            let b1 = base + kn;
            let t0 = base + n + k;
            let t1 = base + n + kn;
            // Side wall (outward normal)
            self.indexed_faces.push(([b0, b1, t1], face_id));
            self.indexed_faces.push(([b0, t1, t0], face_id));
            // Bottom cap (-Z normal)
            self.indexed_faces.push(([c_bot, b1, b0], face_id));
            // Top cap (+Z normal)
            self.indexed_faces.push(([c_top, t0, t1], face_id));
        }
    }

    /// Pushes an axis-aligned box expressed in a right-handed orthonormal frame `(e_u, e_v, e_w)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_frame_box(
        &mut self,
        origin: DVec3,
        e_u: DVec3,
        e_v: DVec3,
        e_w: DVec3,
        u_min: f64,
        u_max: f64,
        v_min: f64,
        v_max: f64,
        w_min: f64,
        w_max: f64,
        face_id: u32,
    ) {
        if u_max <= u_min + 1e-6 || v_max <= v_min + 1e-6 || w_max <= w_min + 1e-6 {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let p = |u: f64, v: f64, w: f64| origin + e_u * u + e_v * v + e_w * w;
        let corners = [
            p(u_min, v_min, w_min), // 0
            p(u_max, v_min, w_min), // 1
            p(u_max, v_max, w_min), // 2
            p(u_min, v_max, w_min), // 3
            p(u_min, v_min, w_max), // 4
            p(u_max, v_min, w_max), // 5
            p(u_max, v_max, w_max), // 6
            p(u_min, v_max, w_max), // 7
        ];
        self.vertices.extend_from_slice(&corners);
        let tris: [[u32; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        for [a, b, c] in tris {
            self.indexed_faces
                .push(([base + a, base + b, base + c], face_id));
        }
    }

    /// Pushes a watertight closed cylinder aligned along `e_u` from `u_min` to `u_max` in a
    /// right-handed orthonormal frame `(e_u, e_v, e_w)`.
    #[allow(clippy::too_many_arguments)]
    fn push_frame_cylinder(
        &mut self,
        origin: DVec3,
        e_u: DVec3,
        e_v: DVec3,
        e_w: DVec3,
        u_min: f64,
        u_max: f64,
        radius: f64,
        segs: usize,
        face_id: u32,
    ) {
        if u_max <= u_min + 1e-6 || radius <= 1e-6 {
            return;
        }
        let segs = segs.max(8);
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let n = segs as u32;
        for u in [u_min, u_max] {
            for k in 0..segs {
                let th = TAU * (k as f64) / (segs as f64);
                let (s, c) = th.sin_cos();
                self.vertices
                    .push(origin + e_u * u + e_v * (radius * c) + e_w * (radius * s));
            }
        }
        let c_min = base + 2 * n;
        let c_max = base + 2 * n + 1;
        self.vertices.push(origin + e_u * u_min);
        self.vertices.push(origin + e_u * u_max);

        for k in 0..n {
            let kn = (k + 1) % n;
            let b0 = base + k;
            let b1 = base + kn;
            let t0 = base + n + k;
            let t1 = base + n + kn;
            // Side wall (outward radial normal: e_th x e_u = +e_r)
            self.indexed_faces.push(([b0, b1, t1], face_id));
            self.indexed_faces.push(([b0, t1, t0], face_id));
            // End caps (-e_u at u_min, +e_u at u_max)
            self.indexed_faces.push(([c_min, b1, b0], face_id));
            self.indexed_faces.push(([c_max, t0, t1], face_id));
        }
    }

    /// Pushes a watertight closed circular cone aligned along `e_u` from `u_base` (`base_radius`)
    /// tapering to a point at `u_tip` in a right-handed orthonormal frame `(e_u, e_v, e_w)`.
    #[allow(clippy::too_many_arguments)]
    fn push_frame_cone(
        &mut self,
        origin: DVec3,
        e_u: DVec3,
        e_v: DVec3,
        e_w: DVec3,
        u_base: f64,
        u_tip: f64,
        base_radius: f64,
        segs: usize,
        face_id: u32,
    ) {
        if (u_tip - u_base).abs() <= 1e-6 || base_radius <= 1e-6 {
            return;
        }
        let segs = segs.max(8);
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        let n = segs as u32;
        for k in 0..segs {
            let th = TAU * (k as f64) / (segs as f64);
            let (s, c) = th.sin_cos();
            self.vertices
                .push(origin + e_u * u_base + e_v * (base_radius * c) + e_w * (base_radius * s));
        }
        let c_base = base + n;
        let tip = base + n + 1;
        self.vertices.push(origin + e_u * u_base);
        self.vertices.push(origin + e_u * u_tip);

        let tip_positive = u_tip > u_base;
        for k in 0..n {
            let kn = (k + 1) % n;
            let b0 = base + k;
            let b1 = base + kn;
            if tip_positive {
                self.indexed_faces.push(([b0, b1, tip], face_id));
                self.indexed_faces.push(([c_base, b1, b0], face_id));
            } else {
                self.indexed_faces.push(([tip, b1, b0], face_id));
                self.indexed_faces.push(([c_base, b0, b1], face_id));
            }
        }
    }

    /// Extrudes a simple CCW 2D polygon `profile` in the `(e_a, e_b)` plane along `e_c`
    /// from `c_min` to `c_max` where `(e_a, e_b, e_c)` is strictly right-handed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_extruded_frame_profile(
        &mut self,
        profile: &[(f64, f64)],
        origin: DVec3,
        e_a: DVec3,
        e_b: DVec3,
        e_c: DVec3,
        c_min: f64,
        c_max: f64,
        face_id: u32,
    ) {
        let n = profile.len();
        if n < 3 || c_max <= c_min + 1e-6 {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        for &(a, b) in profile {
            self.vertices.push(origin + e_a * a + e_b * b + e_c * c_min);
        }
        for &(a, b) in profile {
            self.vertices.push(origin + e_a * a + e_b * b + e_c * c_max);
        }

        let n_u32 = n as u32;
        for i in 0..n_u32 {
            let j = (i + 1) % n_u32;
            let f0 = base + i;
            let f1 = base + j;
            let b0 = base + n_u32 + i;
            let b1 = base + n_u32 + j;
            self.indexed_faces.push(([f0, f1, b1], face_id));
            self.indexed_faces.push(([f0, b1, b0], face_id));
        }

        let pts: Vec<DVec2> = profile.iter().map(|&(a, b)| DVec2::new(a, b)).collect();
        for [i0, i1, i2] in chip_geom2d::ear_clip_ccw_2d(&pts) {
            let a = i0 as u32;
            let b = i1 as u32;
            let c = i2 as u32;
            // Front cap at c_min (-e_c outward)
            self.indexed_faces
                .push(([base + a, base + c, base + b], face_id));
            // Back cap at c_max (+e_c outward)
            self.indexed_faces.push((
                [base + n_u32 + a, base + n_u32 + b, base + n_u32 + c],
                face_id,
            ));
        }
    }

    pub(super) fn finish(self) -> TriMesh3D {
        TriMesh3D::from_indexed_with_faces(self.vertices, &self.indexed_faces)
    }
}

// ============================================================================
// Exact 2D Keep-Out Footprint Helpers (`RegionSet2D`)
// ============================================================================

pub(super) fn region_from_rect(x0: f64, y0: f64, x1: f64, y1: f64) -> RegionSet2D {
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    if max_x - min_x <= 1e-5 || max_y - min_y <= 1e-5 {
        return RegionSet2D::empty();
    }
    region_from_ccw_ring(&[
        DVec2::new(min_x, min_y),
        DVec2::new(max_x, min_y),
        DVec2::new(max_x, max_y),
        DVec2::new(min_x, max_y),
    ])
}

pub(super) fn region_from_oriented_rect(
    center: DVec2,
    size_x: f64,
    size_y: f64,
    yaw_rad: f64,
) -> RegionSet2D {
    let (s, c) = yaw_rad.sin_cos();
    let hx = 0.5 * size_x;
    let hy = 0.5 * size_y;
    let rot = |lx: f64, ly: f64| DVec2::new(center.x + lx * c - ly * s, center.y + lx * s + ly * c);
    region_from_ccw_ring(&[rot(-hx, -hy), rot(hx, -hy), rot(hx, hy), rot(-hx, hy)])
}

fn region_from_ccw_ring(pts: &[DVec2]) -> RegionSet2D {
    if pts.len() < 3 {
        return RegionSet2D::empty();
    }
    let mut segs = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        if a.distance_squared(b) > 1e-10 {
            segs.push(ArcSegment2D::Line { start: a, end: b });
        }
    }
    if segs.len() < 3 {
        return RegionSet2D::empty();
    }
    let poly = ArcPolyline2D {
        segments: segs,
        closed: true,
    }
    .ensure_orientation(true);
    RegionSet2D::from_single(PocketRegion2D::new(poly, Vec::new()))
}
