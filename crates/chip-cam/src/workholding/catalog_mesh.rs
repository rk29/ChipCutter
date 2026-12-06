use chip_bvh::TriMesh3D;
use chip_geom2d::RegionSet2D;
use chip_math::{DVec2, DVec3};

use crate::{stock::ResolvedStockGeometry, wcs::CamError};

use super::{
    catalog_model::{
        Block123Layout, ParallelsSpec, SetupBlock123Spec, VBlockAxis, VBlockSeatMode, VBlockSpec,
    },
    mesh_gen::{
        MeshBuilder, region_from_oriented_rect, region_from_rect, validate_finite,
        validate_non_negative, validate_positive,
    },
    model::{FixtureZRef, ViseClampAxis},
};

/// Generates watertight outward-oriented `TriMesh3D` and exact 2D XY `RegionSet2D` keep-out
/// footprint for [`super::model::FixtureKind::VBlock`].
pub(super) fn build_vblock_geometry(
    fixture_name: &str,
    stock: &ResolvedStockGeometry,
    spec: &VBlockSpec,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    let stock_aabb = stock.aabb_wcs();
    if (spec.seat_mode == VBlockSeatMode::AutoSeatStock || spec.z_ref != FixtureZRef::WcsOrigin)
        && !stock_aabb.is_valid()
    {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: "cannot resolve VBlock without valid stock bounds".to_string(),
        });
    }

    let v_angle_deg = validate_finite(fixture_name, "v_angle_deg", spec.v_angle_deg)?;
    if !(30.0..=150.0).contains(&v_angle_deg) {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!(
                "v_angle_deg ({v_angle_deg:.2} deg) must lie within [30.0, 150.0] degrees"
            ),
        });
    }

    let block_w = validate_positive(fixture_name, "block_width", spec.block_width.value_mm)?;
    let block_l = validate_positive(fixture_name, "block_length", spec.block_length.value_mm)?;
    let block_h = validate_positive(fixture_name, "block_height", spec.block_height.value_mm)?;
    let groove_d = validate_positive(fixture_name, "groove_depth", spec.groove_depth.value_mm)?;
    if groove_d >= block_h - 1.0 {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!(
                "groove_depth ({groove_d:.2} mm) must be strictly less than block_height - 1.0 mm ({:.2} mm)",
                block_h - 1.0
            ),
        });
    }

    let alpha = 0.5 * v_angle_deg.to_radians();
    let v_mouth = groove_d * alpha.tan();
    if 2.0 * v_mouth >= block_w - 0.5 {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!(
                "V-groove mouth width ({:.2} mm) exceeds usable block_width ({:.2} mm); widen block_width or reduce groove_depth/v_angle_deg",
                2.0 * v_mouth,
                block_w
            ),
        });
    }

    if spec.pair_count == 0 || spec.pair_count > 2 {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: format!("pair_count ({}) must be 1 or 2", spec.pair_count),
        });
    }
    let pair_spacing =
        validate_non_negative(fixture_name, "pair_spacing", spec.pair_spacing.value_mm)?;
    let off_x = validate_finite(
        fixture_name,
        "center_offset_xy[0]",
        spec.center_offset_xy[0].value_mm,
    )?;
    let off_y = validate_finite(
        fixture_name,
        "center_offset_xy[1]",
        spec.center_offset_xy[1].value_mm,
    )?;
    let _ = validate_finite(fixture_name, "z_offset", spec.z_offset.value_mm)?;

    let seating = spec.resolve_seating(stock);
    let z_bot = seating.block_bottom_z_wcs_mm;
    let z_top = seating.block_top_z_wcs_mm;
    let z_vertex = seating.v_vertex_z_wcs_mm;

    let stock_c = if stock_aabb.is_valid() {
        stock_aabb.center()
    } else {
        DVec3::ZERO
    };
    let cx = stock_c.x + off_x;
    let cy = stock_c.y + off_y;

    let (origin, e_a, e_b, e_c, u_center, stock_u_span) = match spec.axis {
        VBlockAxis::X => (
            DVec3::new(0.0, cy, 0.0),
            DVec3::Y,
            DVec3::Z,
            DVec3::X,
            cx,
            if stock_aabb.is_valid() {
                stock_aabb.size().x
            } else {
                block_l
            },
        ),
        VBlockAxis::Y => (
            DVec3::new(cx, 0.0, 0.0),
            DVec3::NEG_X,
            DVec3::Z,
            DVec3::Y,
            cy,
            if stock_aabb.is_valid() {
                stock_aabb.size().y
            } else {
                block_l
            },
        ),
    };

    let block_u_centers: Vec<f64> = if spec.pair_count == 2 {
        let eff_spacing = if pair_spacing > 1e-4 {
            pair_spacing.max(block_l + 0.5)
        } else {
            (stock_u_span - block_l).max(block_l + 10.0)
        };
        vec![u_center - 0.5 * eff_spacing, u_center + 0.5 * eff_spacing]
    } else {
        vec![u_center]
    };

    // CCW 7-vertex V-block cross-section in `(e_a, e_b)` = `(transverse, z)`.
    let half_w = 0.5 * block_w;
    let profile: [(f64, f64); 7] = [
        (-half_w, z_bot),
        (half_w, z_bot),
        (half_w, z_top),
        (v_mouth, z_top),
        (0.0, z_vertex),
        (-v_mouth, z_top),
        (-half_w, z_top),
    ];

    let mut mb = MeshBuilder::new();
    let mut fp_sets: Vec<RegionSet2D> = Vec::new();

    let push_rect_fp = |fp_sets: &mut Vec<RegionSet2D>, u0: f64, u1: f64, v_half: f64| {
        let (x0, x1, y0, y1) = match spec.axis {
            VBlockAxis::X => (u0, u1, cy - v_half, cy + v_half),
            VBlockAxis::Y => (cx - v_half, cx + v_half, u0, u1),
        };
        fp_sets.push(region_from_rect(x0, y0, x1, y1));
    };

    // Optional overhead bridge clamp parameters validated up front
    let bridge_cfg = if spec.include_bridge_clamp {
        let bw = validate_positive(fixture_name, "bridge_width", spec.bridge_width.value_mm)?;
        let bt = validate_positive(
            fixture_name,
            "bridge_thickness",
            spec.bridge_thickness.value_mm,
        )?;
        let clr = validate_non_negative(
            fixture_name,
            "clamp_clearance_above_stock",
            spec.clamp_clearance_above_stock.value_mm,
        )?;
        let screw_dia = validate_non_negative(
            fixture_name,
            "clamp_screw_diameter",
            spec.clamp_screw_diameter.value_mm,
        )?;
        let screw_h = validate_non_negative(
            fixture_name,
            "clamp_screw_height",
            spec.clamp_screw_height.value_mm,
        )?;
        Some((bw, bt, clr, screw_dia, screw_h))
    } else {
        None
    };

    let z_stock_top = if stock_aabb.is_valid() {
        stock_aabb.max.z
    } else {
        z_top
    };

    for &u_blk in &block_u_centers {
        let u_min = u_blk - 0.5 * block_l;
        let u_max = u_blk + 0.5 * block_l;
        mb.push_extruded_frame_profile(&profile, origin, e_a, e_b, e_c, u_min, u_max, 1);
        push_rect_fp(&mut fp_sets, u_min, u_max, half_w);

        if let Some((bw, bt, clr, screw_dia, screw_h)) = bridge_cfg {
            let z_bridge_bot = (z_stock_top + clr).max(z_top + 1.0);
            let z_bridge_top = z_bridge_bot + bt;
            let leg_t = (0.8 * bt).clamp(4.0, 12.0);
            let z_leg_bot = (z_bot + 0.25 * block_h).min(z_top - 2.0);
            let bu0 = u_blk - 0.5 * bw;
            let bu1 = u_blk + 0.5 * bw;
            let outer_half_v = half_w + leg_t;

            // Left & right yoke legs + overhead bridge bar in right-handed frame `(e_c, e_a, e_b)`.
            mb.push_frame_box(
                origin,
                e_c,
                e_a,
                e_b,
                bu0,
                bu1,
                -outer_half_v,
                -half_w,
                z_leg_bot,
                z_bridge_bot,
                2,
            );
            mb.push_frame_box(
                origin,
                e_c,
                e_a,
                e_b,
                bu0,
                bu1,
                half_w,
                outer_half_v,
                z_leg_bot,
                z_bridge_bot,
                2,
            );
            mb.push_frame_box(
                origin,
                e_c,
                e_a,
                e_b,
                bu0,
                bu1,
                -outer_half_v,
                outer_half_v,
                z_bridge_bot,
                z_bridge_top,
                2,
            );
            push_rect_fp(&mut fp_sets, bu0, bu1, outer_half_v);

            if screw_dia > 1e-4 {
                let screw_xy = match spec.axis {
                    VBlockAxis::X => DVec2::new(u_blk, cy),
                    VBlockAxis::Y => DVec2::new(cx, u_blk),
                };
                let screw_r = 0.5 * screw_dia;
                if z_bridge_bot > z_stock_top + 0.2 {
                    mb.push_cylinder_z(screw_xy, z_stock_top, z_bridge_bot, screw_r, 24, 3);
                }
                if screw_h > 1e-4 {
                    mb.push_cylinder_z(
                        screw_xy,
                        z_bridge_top,
                        z_bridge_top + screw_h,
                        screw_r,
                        24,
                        3,
                    );
                }
            }
        }
    }

    Ok((mb.finish(), RegionSet2D::union_many(&mut fp_sets)))
}

/// Generates watertight outward-oriented `TriMesh3D` and exact 2D XY `RegionSet2D` keep-out
/// footprint for [`super::model::FixtureKind::ParallelsPair`].
pub(super) fn build_parallels_pair_geometry(
    fixture_name: &str,
    stock: &ResolvedStockGeometry,
    spec: &ParallelsSpec,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    let stock_aabb = stock.aabb_wcs();
    if (spec.auto_space_to_stock || spec.z_top_ref != FixtureZRef::WcsOrigin)
        && !stock_aabb.is_valid()
    {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: "cannot resolve ParallelsPair without valid stock bounds".to_string(),
        });
    }

    let bar_w = validate_positive(fixture_name, "parallel_width", spec.parallel_width.value_mm)?;
    let bar_h = validate_positive(
        fixture_name,
        "parallel_height",
        spec.parallel_height.value_mm,
    )?;
    let bar_l = validate_positive(
        fixture_name,
        "parallel_length",
        spec.parallel_length.value_mm,
    )?;
    let z_off = validate_finite(fixture_name, "z_offset", spec.z_offset.value_mm)?;
    let along_off = validate_finite(
        fixture_name,
        "center_offset_along_bar",
        spec.center_offset_along_bar.value_mm,
    )?;

    let stock_c = if stock_aabb.is_valid() {
        stock_aabb.center()
    } else {
        DVec3::ZERO
    };
    let (clamp_center, clamp_span, along_center) = match spec.clamp_axis {
        ViseClampAxis::Y => {
            let span = if spec.auto_space_to_stock {
                (stock_aabb.max.y - stock_aabb.min.y).max(0.0)
            } else {
                validate_positive(
                    fixture_name,
                    "explicit_spacing",
                    spec.explicit_spacing.value_mm,
                )?
            };
            (stock_c.y, span, stock_c.x + along_off)
        }
        ViseClampAxis::X => {
            let span = if spec.auto_space_to_stock {
                (stock_aabb.max.x - stock_aabb.min.x).max(0.0)
            } else {
                validate_positive(
                    fixture_name,
                    "explicit_spacing",
                    spec.explicit_spacing.value_mm,
                )?
            };
            (stock_c.x, span, stock_c.y + along_off)
        }
    };

    if clamp_span <= 1e-4 {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: "parallels outer spacing must be > 0".to_string(),
        });
    }

    let u_min = clamp_center - 0.5 * clamp_span;
    let u_max = clamp_center + 0.5 * clamp_span;
    let along_min = along_center - 0.5 * bar_l;
    let along_max = along_center + 0.5 * bar_l;
    let z_top = spec.z_top_ref.resolve_z_wcs(&stock_aabb) + z_off;
    let z_bot = z_top - bar_h;

    let to_wcs = |u: f64, v: f64, z: f64| -> DVec3 {
        match spec.clamp_axis {
            ViseClampAxis::Y => DVec3::new(v, u, z),
            ViseClampAxis::X => DVec3::new(u, v, z),
        }
    };
    let rect_fp = |u0: f64, u1: f64, v0: f64, v1: f64| -> RegionSet2D {
        let (x0, x1, y0, y1) = match spec.clamp_axis {
            ViseClampAxis::Y => (v0.min(v1), v0.max(v1), u0.min(u1), u0.max(u1)),
            ViseClampAxis::X => (u0.min(u1), u0.max(u1), v0.min(v1), v0.max(v1)),
        };
        region_from_rect(x0, y0, x1, y1)
    };

    let mut mb = MeshBuilder::new();
    let mut fp_sets: Vec<RegionSet2D> = Vec::new();

    if 2.0 * bar_w < clamp_span - 1e-4 {
        // Two separate non-overlapping parallel bars leaving an open central through-cut channel.
        mb.push_aabb_box(
            to_wcs(u_min, along_min, z_bot),
            to_wcs(u_min + bar_w, along_max, z_top),
            1,
        );
        fp_sets.push(rect_fp(u_min, u_min + bar_w, along_min, along_max));

        mb.push_aabb_box(
            to_wcs(u_max - bar_w, along_min, z_bot),
            to_wcs(u_max, along_max, z_top),
            2,
        );
        fp_sets.push(rect_fp(u_max - bar_w, u_max, along_min, along_max));
    } else {
        // Degenerate overlap case: emit a single merged watertight block spanning `[u_min, u_max]`.
        mb.push_aabb_box(
            to_wcs(u_min, along_min, z_bot),
            to_wcs(u_max, along_max, z_top),
            1,
        );
        fp_sets.push(rect_fp(u_min, u_max, along_min, along_max));
    }

    Ok((mb.finish(), RegionSet2D::union_many(&mut fp_sets)))
}

/// Generates watertight outward-oriented `TriMesh3D` and exact 2D XY `RegionSet2D` keep-out
/// footprint for [`super::model::FixtureKind::SetupBlock123`].
pub(super) fn build_setup_block_123_geometry(
    fixture_name: &str,
    stock: &ResolvedStockGeometry,
    spec: &SetupBlock123Spec,
) -> Result<(TriMesh3D, RegionSet2D), CamError> {
    let stock_aabb = stock.aabb_wcs();
    if spec.z_ref != FixtureZRef::WcsOrigin && !stock_aabb.is_valid() {
        return Err(CamError::InvalidFixture {
            fixture_name: fixture_name.to_string(),
            reason: "cannot resolve SetupBlock123 without valid stock bounds".to_string(),
        });
    }

    let ax = validate_finite(fixture_name, "anchor_xy[0]", spec.anchor_xy[0].value_mm)?;
    let ay = validate_finite(fixture_name, "anchor_xy[1]", spec.anchor_xy[1].value_mm)?;
    let z_off = validate_finite(fixture_name, "z_offset", spec.z_offset.value_mm)?;
    let yaw_rad = validate_finite(fixture_name, "yaw_deg", spec.yaw_deg)?.to_radians();

    let [dx, dy, dz] = spec.block_dimensions_mm();
    let size = DVec3::new(dx, dy, dz);
    let z_datum = spec.z_ref.resolve_z_wcs(&stock_aabb) + z_off;

    let stock_c = if stock_aabb.is_valid() {
        stock_aabb.center()
    } else {
        DVec3::ZERO
    };

    let mut mb = MeshBuilder::new();
    let mut fp_sets: Vec<RegionSet2D> = Vec::new();

    match spec.layout {
        Block123Layout::Single => {
            let center_xy = DVec2::new(ax, ay);
            let center = DVec3::new(center_xy.x, center_xy.y, z_datum - 0.5 * dz);
            mb.push_oriented_box(center, size, yaw_rad, 1);
            fp_sets.push(region_from_oriented_rect(center_xy, dx, dy, yaw_rad));
        }
        Block123Layout::RiserPair => {
            let spacing =
                validate_positive(fixture_name, "pair_spacing", spec.pair_spacing.value_mm)?;
            let (s, c) = yaw_rad.sin_cos();
            let local_y_axis = DVec2::new(-s, c);
            let mid_xy = DVec2::new(stock_c.x + ax, stock_c.y + ay);
            let cz = z_datum - 0.5 * dz;
            for (idx, sign) in [-1.0_f64, 1.0_f64].into_iter().enumerate() {
                let c_xy = mid_xy + local_y_axis * (0.5 * sign * spacing);
                mb.push_oriented_box(
                    DVec3::new(c_xy.x, c_xy.y, cz),
                    size,
                    yaw_rad,
                    idx as u32 + 1,
                );
                fp_sets.push(region_from_oriented_rect(c_xy, dx, dy, yaw_rad));
            }
        }
        Block123Layout::EndStop => {
            let center_xy = if ax.abs() <= 1e-9 && ay.abs() <= 1e-9 && stock_aabb.is_valid() {
                let (s, c) = yaw_rad.sin_cos();
                let half_span_x = 0.5 * (dx * c.abs() + dy * s.abs());
                DVec2::new(stock_aabb.min.x - half_span_x, stock_c.y)
            } else {
                DVec2::new(ax, ay)
            };
            // EndStop rests with its bottom face at `z_datum` and rises vertically alongside stock.
            let center = DVec3::new(center_xy.x, center_xy.y, z_datum + 0.5 * dz);
            mb.push_oriented_box(center, size, yaw_rad, 1);
            fp_sets.push(region_from_oriented_rect(center_xy, dx, dy, yaw_rad));
        }
    }

    Ok((mb.finish(), RegionSet2D::union_many(&mut fp_sets)))
}
