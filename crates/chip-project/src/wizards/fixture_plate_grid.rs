//! Flip-invariant grid search, stock coverage, auto bolt-down clamp placement, and localized
//! facing window geometry for the Milestone 108 Fixture-Plate Dowel Flip Wizard.

use chip_cam::{
    FixtureGridHoleKind, FixtureGridPattern, FixturePlatePreset, GridCoord, StockConfig,
    grid_coord_to_xy_mm, hole_kind_at,
};
use chip_geom2d::RegionSet2D;
use chip_math::{Aabb2, Aabb3, DVec2, ParamLength};

use super::{FlipAxis, FlipJigPinCount};

#[derive(Debug, Clone, Copy)]
pub(super) struct PlateSpec {
    pub(super) preset: FixturePlatePreset,
    pub(super) pitch_mm: f64,
    pub(super) pattern: FixtureGridPattern,
    pub(super) width_x_mm: f64,
    pub(super) depth_y_mm: f64,
    pub(super) thickness_mm: f64,
    pub(super) threaded_hole_dia_mm: f64,
    pub(super) dowel_hole_dia_mm: f64,
    pub(super) pin_edge_r: f64,
    pub(super) max_pin_col: i32,
    pub(super) max_pin_row: i32,
    pub(super) max_clamp_col: i32,
    pub(super) max_clamp_row: i32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ClampDims {
    pub(super) strap_length: f64,
    pub(super) strap_width: f64,
    pub(super) strap_height: f64,
    pub(super) nose_overhang: f64,
    pub(super) bolt_diameter: f64,
    pub(super) bolt_head_height: f64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PlacedClampCandidate {
    pub(super) grid: GridCoord,
    pub(super) bolt_xy_centered: DVec2,
    pub(super) yaw_deg: f64,
    pub(super) min_part_clearance_mm: f64,
    pub(super) outside_stock: bool,
    pub(super) dist_to_stock_edge_mm: f64,
}

/// Reflects an integer fixture-plate [`GridCoord`] across `flip_axis` under a `180°` workpiece
/// flip, accounting for `+½ pitch` X offset on odd rows of staggered grid patterns.
#[inline]
pub const fn mirror_grid_coord(
    pattern: FixtureGridPattern,
    flip_axis: FlipAxis,
    coord: GridCoord,
) -> GridCoord {
    match flip_axis {
        FlipAxis::XAxis => GridCoord::new(coord.col, -coord.row),
        FlipAxis::YAxis => {
            if pattern.is_staggered() && coord.row.rem_euclid(2) != 0 {
                GridCoord::new(-coord.col - 1, coord.row)
            } else {
                GridCoord::new(-coord.col, coord.row)
            }
        }
    }
}

#[inline]
fn coord_in_plate_bounds(plate: &PlateSpec, coord: GridCoord, edge_r: f64) -> bool {
    let local = grid_coord_to_xy_mm(DVec2::ZERO, plate.pitch_mm, plate.pattern, coord);
    local.x.abs() + edge_r <= 0.5 * plate.width_x_mm + 1e-6
        && local.y.abs() + edge_r <= 0.5 * plate.depth_y_mm + 1e-6
}

/// Mirrors a clamp yaw angle (`deg`, `0° = +X`, `90° = +Y`) across `axis`.
#[inline]
pub(super) fn mirror_yaw_deg(yaw_deg: f64, axis: FlipAxis) -> f64 {
    let raw = match axis {
        FlipAxis::XAxis => (-yaw_deg).rem_euclid(360.0),
        FlipAxis::YAxis => (180.0 - yaw_deg).rem_euclid(360.0),
    };
    if raw.abs() <= 1e-9 || (raw - 360.0).abs() <= 1e-9 {
        0.0
    } else {
        raw
    }
}

/// Checks if `coord` under `pattern` is a valid reamed dowel or combined hole.
#[inline]
pub const fn is_valid_dowel_hole(pattern: FixtureGridPattern, coord: GridCoord) -> bool {
    matches!(
        hole_kind_at(pattern, coord),
        FixtureGridHoleKind::ReamedDowel | FixtureGridHoleKind::CombinedThreadedAndDowel
    )
}

pub(super) fn clamp_dimensions_for_plate(plate: &PlateSpec) -> ClampDims {
    let bolt_dia = (plate.threaded_hole_dia_mm * 1.5).max(4.0);
    if plate.pitch_mm <= 12.0 {
        ClampDims {
            strap_length: 20.0,
            strap_width: 10.0,
            strap_height: 6.0,
            nose_overhang: 11.0,
            bolt_diameter: bolt_dia,
            bolt_head_height: 4.0,
        }
    } else {
        ClampDims {
            strap_length: 32.0,
            strap_width: 16.0,
            strap_height: 10.0,
            nose_overhang: 18.0,
            bolt_diameter: bolt_dia,
            bolt_head_height: 6.0,
        }
    }
}

/// Searches all valid flip-invariant dowel pin layouts sorted by compact footprint.
pub(super) fn search_flip_invariant_pin_layouts(
    plate: &PlateSpec,
    part_sil: &RegionSet2D,
    center_ref: DVec2,
    req_pin_dist: f64,
    flip_axis: FlipAxis,
    pin_count: FlipJigPinCount,
) -> Vec<(Vec<GridCoord>, f64)> {
    let valid_dowel_slot = |coord: GridCoord| -> bool {
        if !coord_in_plate_bounds(plate, coord, plate.pin_edge_r) {
            return false;
        }
        let mirrored = mirror_grid_coord(plate.pattern, flip_axis, coord);
        if !coord_in_plate_bounds(plate, mirrored, plate.pin_edge_r) {
            return false;
        }
        if !hole_kind_at(plate.pattern, coord).accepts_dowel_pin()
            || !hole_kind_at(plate.pattern, mirrored).accepts_dowel_pin()
        {
            return false;
        }
        let pt = grid_coord_to_xy_mm(center_ref, plate.pitch_mm, plate.pattern, coord);
        !part_sil.contains_point(pt) && part_sil.min_distance_to_boundary(pt) >= req_pin_dist - 1e-6
    };

    let staggered = plate.pattern.is_staggered();
    let row_step = if staggered {
        0.5 * plate.pitch_mm
    } else {
        plate.pitch_mm
    };

    match pin_count {
        FlipJigPinCount::TwoOnAxis => {
            let mut out = Vec::new();
            match flip_axis {
                FlipAxis::XAxis => {
                    for c in 1..=plate.max_pin_col {
                        let p_neg = GridCoord::new(-c, 0);
                        let p_pos = GridCoord::new(c, 0);
                        if valid_dowel_slot(p_neg) && valid_dowel_slot(p_pos) {
                            let spacing = f64::from(2 * c) * plate.pitch_mm;
                            out.push((vec![p_neg, p_pos], spacing));
                        }
                    }
                }
                FlipAxis::YAxis => {
                    // On staggered grids, only even rows have `x = 0.0` at `col = 0` (odd rows
                    // are shifted to `x = +pitch/2`), so on-axis Y pins must sit on even rows.
                    let row_start = if staggered { 2 } else { 1 };
                    let row_stride = if staggered { 2 } else { 1 };
                    let mut r = row_start;
                    while r <= plate.max_pin_row {
                        let p_neg = GridCoord::new(0, -r);
                        let p_pos = GridCoord::new(0, r);
                        if valid_dowel_slot(p_neg) && valid_dowel_slot(p_pos) {
                            let spacing = f64::from(2 * r) * row_step;
                            out.push((vec![p_neg, p_pos], spacing));
                        }
                        r += row_stride;
                    }
                }
            }
            out
        }
        FlipJigPinCount::FourSymmetric => {
            let mut scored: Vec<(f64, i32, i32, Vec<GridCoord>, f64)> = Vec::new();
            for r in 1..=plate.max_pin_row {
                if staggered && r.rem_euclid(2) != 0 {
                    // Odd staggered rows: `c_pos = c >= 0` sits at `+(c + 0.5) * pitch` and its
                    // Y-axis mirror `c_neg = -c - 1` sits at `-(c + 0.5) * pitch`.
                    for c in 0..=plate.max_pin_col {
                        let c_neg = -c - 1;
                        let coords = [
                            GridCoord::new(c_neg, -r),
                            GridCoord::new(c_neg, r),
                            GridCoord::new(c, -r),
                            GridCoord::new(c, r),
                        ];
                        if coords.iter().all(|&coord| valid_dowel_slot(coord)) {
                            let half_x = (f64::from(c) + 0.5) * plate.pitch_mm;
                            let half_y = f64::from(r) * row_step;
                            let area_score = (half_x + 10.0) * (half_y + 10.0);
                            let spacing = match flip_axis {
                                FlipAxis::XAxis => 2.0 * half_x,
                                FlipAxis::YAxis => 2.0 * half_y,
                            };
                            scored.push((area_score, c + r, c, coords.to_vec(), spacing));
                        }
                    }
                } else {
                    for c in 1..=plate.max_pin_col {
                        let coords = [
                            GridCoord::new(-c, -r),
                            GridCoord::new(-c, r),
                            GridCoord::new(c, -r),
                            GridCoord::new(c, r),
                        ];
                        if coords.iter().all(|&coord| valid_dowel_slot(coord)) {
                            let half_x = f64::from(c) * plate.pitch_mm;
                            let half_y = f64::from(r) * row_step;
                            let area_score = (half_x + 10.0) * (half_y + 10.0);
                            let spacing = match flip_axis {
                                FlipAxis::XAxis => 2.0 * half_x,
                                FlipAxis::YAxis => 2.0 * half_y,
                            };
                            scored.push((area_score, c + r, c, coords.to_vec(), spacing));
                        }
                    }
                }
            }
            scored.sort_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            scored
                .into_iter()
                .map(|(_, _, _, coords, spacing)| (coords, spacing))
                .collect()
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_stock_coverage_raw(
    stock: &StockConfig,
    model_aabb: &Aabb3,
    stock_aabb: &Aabb3,
    center_ref: DVec2,
    pin_coords: &[GridCoord],
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    pin_wall_margin: f64,
) -> (Option<StockConfig>, Aabb2) {
    let mut pins_aabb = Aabb2::EMPTY;
    for &coord in pin_coords {
        let p = grid_coord_to_xy_mm(center_ref, pitch_mm, pattern, coord);
        pins_aabb.extend_point(p - DVec2::splat(pin_wall_margin));
        pins_aabb.extend_point(p + DVec2::splat(pin_wall_margin));
    }

    let cur_neg_x = (model_aabb.min.x - stock_aabb.min.x).max(0.0);
    let cur_pos_x = (stock_aabb.max.x - model_aabb.max.x).max(0.0);
    let cur_neg_y = (model_aabb.min.y - stock_aabb.min.y).max(0.0);
    let cur_pos_y = (stock_aabb.max.y - model_aabb.max.y).max(0.0);
    let cur_top_z = (stock_aabb.max.z - model_aabb.max.z).max(0.0);
    let cur_bot_z = (model_aabb.min.z - stock_aabb.min.z).max(0.0);

    let sym_x = cur_neg_x
        .max(cur_pos_x)
        .max(model_aabb.min.x - pins_aabb.min.x)
        .max(pins_aabb.max.x - model_aabb.max.x);
    let sym_y = cur_neg_y
        .max(cur_pos_y)
        .max(model_aabb.min.y - pins_aabb.min.y)
        .max(pins_aabb.max.y - model_aabb.max.y);

    let already_covers = pins_aabb.min.x >= stock_aabb.min.x - 1e-4
        && pins_aabb.max.x <= stock_aabb.max.x + 1e-4
        && pins_aabb.min.y >= stock_aabb.min.y - 1e-4
        && pins_aabb.max.y <= stock_aabb.max.y + 1e-4;
    let already_centered = (stock_aabb.center().x - center_ref.x).abs() <= 1e-4
        && (stock_aabb.center().y - center_ref.y).abs() <= 1e-4;

    if already_covers && already_centered {
        let cur_2d = Aabb2 {
            min: DVec2::new(stock_aabb.min.x, stock_aabb.min.y),
            max: DVec2::new(stock_aabb.max.x, stock_aabb.max.y),
        };
        return (None, cur_2d);
    }

    let sheet_z = match stock {
        StockConfig::RelativeBox {
            sheet_thickness_z, ..
        } => sheet_thickness_z.clone(),
        _ => ParamLength::from_mm(stock_aabb.size().z.max(1.0)),
    };

    let expanded = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(sym_x),
        side_neg_x: ParamLength::from_mm(sym_x),
        side_pos_y: ParamLength::from_mm(sym_y),
        side_neg_y: ParamLength::from_mm(sym_y),
        symmetric_xy: (sym_x - sym_y).abs() <= 1e-6,
        top_offset_z: ParamLength::from_mm(cur_top_z),
        bottom_offset_z: ParamLength::from_mm(cur_bot_z),
        sheet_thickness_z: sheet_z,
        round_increment_mm: None,
    };

    let eff_2d = Aabb2 {
        min: DVec2::new(model_aabb.min.x - sym_x, model_aabb.min.y - sym_y),
        max: DVec2::new(model_aabb.max.x + sym_x, model_aabb.max.y + sym_y),
    };
    (Some(expanded), eff_2d)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn place_plate_clamps(
    plate: &PlateSpec,
    dims: &ClampDims,
    part_sil: &RegionSet2D,
    center_ref: DVec2,
    stock_aabb_raw: Aabb2,
    pin_coords: &[GridCoord],
    pin_keepout_r: f64,
    min_part_clearance: f64,
    flip_axis: FlipAxis,
    clamp_count: u8,
) -> Option<Vec<PlacedClampCandidate>> {
    if clamp_count == 0 {
        return Some(Vec::new());
    }

    let pin_xys: Vec<DVec2> = pin_coords
        .iter()
        .map(|&c| grid_coord_to_xy_mm(center_ref, plate.pitch_mm, plate.pattern, c))
        .collect();
    let stock_half = 0.5 * stock_aabb_raw.size();
    let bolt_edge_margin = 0.5 * plate.threaded_hole_dia_mm;
    let min_clamp_col = if plate.pattern.is_staggered() {
        -plate.max_clamp_col - 1
    } else {
        -plate.max_clamp_col
    };

    let mut pool: Vec<PlacedClampCandidate> = Vec::new();
    for row in -plate.max_clamp_row..=plate.max_clamp_row {
        for col in min_clamp_col..=plate.max_clamp_col {
            let coord = GridCoord::new(col, row);
            if pin_coords.contains(&coord) {
                continue;
            }
            if !coord_in_plate_bounds(plate, coord, bolt_edge_margin) {
                continue;
            }
            let mirrored = mirror_grid_coord(plate.pattern, flip_axis, coord);
            if !coord_in_plate_bounds(plate, mirrored, bolt_edge_margin) {
                continue;
            }
            if !hole_kind_at(plate.pattern, coord).accepts_clamp_bolt()
                || !hole_kind_at(plate.pattern, mirrored).accepts_clamp_bolt()
            {
                continue;
            }

            let bolt_centered =
                grid_coord_to_xy_mm(DVec2::ZERO, plate.pitch_mm, plate.pattern, coord);
            if bolt_centered.length_squared() <= 1e-6 {
                continue;
            }
            let bolt_raw = center_ref + bolt_centered;

            let yaw_deg = compute_inward_clamp_yaw_deg(bolt_centered, stock_half);
            let Some(part_clr) = evaluate_clamp_clearance(
                bolt_raw,
                yaw_deg,
                dims,
                part_sil,
                min_part_clearance,
                &pin_xys,
                pin_keepout_r,
            ) else {
                continue;
            };

            let outside_stock = bolt_centered.x.abs() >= stock_half.x + bolt_edge_margin - 1e-6
                || bolt_centered.y.abs() >= stock_half.y + bolt_edge_margin - 1e-6;
            let dx_edge = (bolt_centered.x.abs() - stock_half.x).max(0.0);
            let dy_edge = (bolt_centered.y.abs() - stock_half.y).max(0.0);
            let dist_to_stock_edge = if outside_stock {
                (dx_edge * dx_edge + dy_edge * dy_edge).sqrt()
            } else {
                (stock_half.x - bolt_centered.x.abs()).min(stock_half.y - bolt_centered.y.abs())
            };

            pool.push(PlacedClampCandidate {
                grid: coord,
                bolt_xy_centered: bolt_centered,
                yaw_deg,
                min_part_clearance_mm: part_clr,
                outside_stock,
                dist_to_stock_edge_mm: dist_to_stock_edge,
            });
        }
    }

    let outside_pool: Vec<PlacedClampCandidate> =
        pool.iter().copied().filter(|c| c.outside_stock).collect();

    select_balanced_clamps(&outside_pool, plate.pattern, clamp_count, flip_axis, dims)
        .or_else(|| select_balanced_clamps(&pool, plate.pattern, clamp_count, flip_axis, dims))
}

fn compute_inward_clamp_yaw_deg(bolt_centered: DVec2, stock_half: DVec2) -> f64 {
    let ax = bolt_centered.x.abs();
    let ay = bolt_centered.y.abs();
    if ax > stock_half.x && ay <= stock_half.y + 1e-6 {
        if bolt_centered.x < 0.0 { 0.0 } else { 180.0 }
    } else if ay > stock_half.y && ax <= stock_half.x + 1e-6 {
        if bolt_centered.y < 0.0 { 90.0 } else { 270.0 }
    } else {
        let deg = (-bolt_centered.y).atan2(-bolt_centered.x).to_degrees();
        let norm = deg.rem_euclid(360.0);
        if norm.abs() <= 1e-9 || (norm - 360.0).abs() <= 1e-9 {
            0.0
        } else {
            norm
        }
    }
}

fn evaluate_clamp_clearance(
    bolt_raw: DVec2,
    yaw_deg: f64,
    dims: &ClampDims,
    part_sil: &RegionSet2D,
    min_part_clearance: f64,
    pin_xys: &[DVec2],
    pin_keepout_r: f64,
) -> Option<f64> {
    let yaw_rad = yaw_deg.to_radians();
    let (s, c) = yaw_rad.sin_cos();
    let u_dir = DVec2::new(c, s);
    let v_dir = DVec2::new(-s, c);

    let u_back = -(dims.strap_length - dims.nose_overhang);
    let u_front = dims.nose_overhang;
    let half_w = 0.5 * dims.strap_width;
    let strap_center_u = 0.5 * (u_back + u_front);
    let strap_center = bolt_raw + u_dir * strap_center_u;
    let half_l = 0.5 * dims.strap_length;
    let bolt_r = 0.5 * dims.bolt_diameter;

    for &pin_xy in pin_xys {
        if bolt_raw.distance(pin_xy) < bolt_r + pin_keepout_r {
            return None;
        }
        let rel = pin_xy - strap_center;
        let du = (rel.dot(u_dir).abs() - half_l).max(0.0);
        let dv = (rel.dot(v_dir).abs() - half_w).max(0.0);
        if (du * du + dv * dv).sqrt() < pin_keepout_r {
            return None;
        }
    }

    let mut min_dist = f64::INFINITY;
    let sample_uv = [
        (u_front, 0.0),
        (u_front, -half_w),
        (u_front, half_w),
        (0.5 * u_front, -half_w),
        (0.5 * u_front, half_w),
        (0.0, -half_w),
        (0.0, half_w),
        (u_back, -half_w),
        (u_back, half_w),
        (u_back, 0.0),
        (strap_center_u, 0.0),
    ];
    for (u, v) in sample_uv {
        let pt = bolt_raw + u_dir * u + v_dir * v;
        if part_sil.contains_point(pt) {
            return None;
        }
        let d = part_sil.min_distance_to_boundary(pt);
        if d < min_part_clearance - 1e-6 {
            return None;
        }
        min_dist = min_dist.min(d);
    }
    if part_sil.contains_point(bolt_raw) {
        return None;
    }
    let bolt_dist = part_sil.min_distance_to_boundary(bolt_raw) - bolt_r;
    if bolt_dist < min_part_clearance - 1e-6 {
        return None;
    }
    min_dist = min_dist.min(bolt_dist);

    Some(min_dist)
}

fn clamps_are_mutually_clear(
    a: &PlacedClampCandidate,
    b: &PlacedClampCandidate,
    dims: &ClampDims,
) -> bool {
    if a.grid == b.grid {
        return false;
    }
    let min_sep = dims.strap_width.max(dims.bolt_diameter) + 2.0;
    a.bolt_xy_centered.distance(b.bolt_xy_centered) >= min_sep
}

#[inline]
fn clamp_inward_dir(yaw_deg: f64) -> DVec2 {
    let rad = yaw_deg.to_radians();
    DVec2::new(rad.cos(), rad.sin())
}

/// Returns `true` when two clamps push inward from genuinely opposing ends or sides of the stock
/// (`u_a · u_b < -0.5`, i.e., `> 120°` apart), preventing same-end double clamping.
#[inline]
fn clamps_are_opposing(a: &PlacedClampCandidate, b: &PlacedClampCandidate) -> bool {
    clamp_inward_dir(a.yaw_deg).dot(clamp_inward_dir(b.yaw_deg)) < -0.5
}

fn score_opposing_clamp_pair(a: &PlacedClampCandidate, b: &PlacedClampCandidate) -> f64 {
    let u_a = clamp_inward_dir(a.yaw_deg);
    let u_b = clamp_inward_dir(b.yaw_deg);
    let clamp_axis = (u_a - u_b).normalize_or_zero();
    let perp_axis = DVec2::new(-clamp_axis.y, clamp_axis.x);
    let lateral_offset =
        0.5 * (a.bolt_xy_centered.dot(perp_axis).abs() + b.bolt_xy_centered.dot(perp_axis).abs());
    let midpoint_offset = (0.5 * (a.bolt_xy_centered + b.bolt_xy_centered)).length();
    a.dist_to_stock_edge_mm
        + b.dist_to_stock_edge_mm
        + 0.15 * lateral_offset
        + 0.25 * midpoint_offset
}

fn consider_opposing_pair(
    best_pair: &mut Option<(f64, Vec<PlacedClampCandidate>)>,
    a: PlacedClampCandidate,
    b: PlacedClampCandidate,
    dims: &ClampDims,
) {
    if !clamps_are_mutually_clear(&a, &b, dims) || !clamps_are_opposing(&a, &b) {
        return;
    }
    let score = score_opposing_clamp_pair(&a, &b);
    let ordered = if a.grid <= b.grid {
        vec![a, b]
    } else {
        vec![b, a]
    };
    let is_better = match best_pair {
        None => true,
        Some((bs, best_ord)) => {
            score < *bs - 1e-6
                || ((score - *bs).abs() <= 1e-6
                    && (ordered[0].grid, ordered[1].grid) < (best_ord[0].grid, best_ord[1].grid))
        }
    };
    if is_better {
        *best_pair = Some((score, ordered));
    }
}

fn select_balanced_clamps(
    pool: &[PlacedClampCandidate],
    pattern: FixtureGridPattern,
    clamp_count: u8,
    flip_axis: FlipAxis,
    dims: &ClampDims,
) -> Option<Vec<PlacedClampCandidate>> {
    if pool.len() < usize::from(clamp_count) {
        return None;
    }
    let lookup = |coord: GridCoord| -> Option<PlacedClampCandidate> {
        pool.iter().copied().find(|c| c.grid == coord)
    };

    if clamp_count == 2 {
        // Evaluate BOTH flip-axis mirrored opposing pairs AND 180° point-reflected opposing pairs,
        // strictly requiring opposing inward clamp directions (`u_a · u_b < -0.5`) so 2-clamp
        // layouts always hold the workpiece from opposite ends or opposite sides.
        let mut best_pair: Option<(f64, Vec<PlacedClampCandidate>)> = None;

        for &a in pool {
            // 1. Flip-axis mirrored opposing pair (e.g. -Y vs +Y sides for FlipAxis::XAxis)
            let b_mirror = mirror_grid_coord(pattern, flip_axis, a.grid);
            if b_mirror != a.grid
                && let Some(b) = lookup(b_mirror)
            {
                consider_opposing_pair(&mut best_pair, a, b, dims);
            }
            // 2. 180° point-reflected opposing pair (e.g. -X vs +X ends or opposing corners)
            let b_point = mirror_grid_coord(
                pattern,
                FlipAxis::YAxis,
                mirror_grid_coord(pattern, FlipAxis::XAxis, a.grid),
            );
            if b_point != a.grid
                && b_point != b_mirror
                && let Some(b) = lookup(b_point)
            {
                consider_opposing_pair(&mut best_pair, a, b, dims);
            }
        }
        if let Some((_, pair)) = best_pair {
            return Some(pair);
        }

        // 3. General opposing fallback when an asymmetric part blocks exact symmetric mirrors
        for i in 0..pool.len() {
            for j in (i + 1)..pool.len() {
                consider_opposing_pair(&mut best_pair, pool[i], pool[j], dims);
            }
        }
        if let Some((_, pair)) = best_pair {
            return Some(pair);
        }
    }

    if clamp_count == 4 {
        let mut best_quad: Option<(f64, Vec<PlacedClampCandidate>)> = None;
        for &a in pool {
            if a.bolt_xy_centered.x <= 1e-6 || a.bolt_xy_centered.y <= 1e-6 {
                continue;
            }
            let c_pos_neg = mirror_grid_coord(pattern, FlipAxis::XAxis, a.grid);
            let c_neg_pos = mirror_grid_coord(pattern, FlipAxis::YAxis, a.grid);
            let c_neg_neg = mirror_grid_coord(pattern, FlipAxis::YAxis, c_pos_neg);
            if let (Some(q0), Some(q1), Some(q2), Some(q3)) = (
                lookup(c_neg_neg),
                lookup(c_neg_pos),
                lookup(c_pos_neg),
                lookup(a.grid),
            ) {
                let quad = [q0, q1, q2, q3];
                let all_clear = (0..4).all(|i| {
                    ((i + 1)..4).all(|j| clamps_are_mutually_clear(&quad[i], &quad[j], dims))
                });
                if all_clear {
                    let score = quad.iter().map(|q| q.dist_to_stock_edge_mm).sum::<f64>();
                    if best_quad.as_ref().is_none_or(|(bs, _)| score < *bs - 1e-6) {
                        best_quad = Some((score, quad.to_vec()));
                    }
                }
            }
        }

        let mut x_pairs: Vec<(f64, PlacedClampCandidate, PlacedClampCandidate)> = Vec::new();
        let mut y_pairs: Vec<(f64, PlacedClampCandidate, PlacedClampCandidate)> = Vec::new();
        for &a in pool {
            if a.bolt_xy_centered.x > 1e-6
                && a.bolt_xy_centered.y.abs() <= 1e-6
                && let Some(b) = lookup(mirror_grid_coord(pattern, FlipAxis::YAxis, a.grid))
                && clamps_are_mutually_clear(&a, &b, dims)
            {
                x_pairs.push((a.dist_to_stock_edge_mm + b.dist_to_stock_edge_mm, b, a));
            }
            if a.bolt_xy_centered.y > 1e-6
                && a.bolt_xy_centered.x.abs() <= 1e-6
                && let Some(b) = lookup(mirror_grid_coord(pattern, FlipAxis::XAxis, a.grid))
                && clamps_are_mutually_clear(&a, &b, dims)
            {
                y_pairs.push((a.dist_to_stock_edge_mm + b.dist_to_stock_edge_mm, b, a));
            }
        }
        for &(sx, x0, x1) in &x_pairs {
            for &(sy, y0, y1) in &y_pairs {
                let quad = [x0, x1, y0, y1];
                let all_clear = (0..4).all(|i| {
                    ((i + 1)..4).all(|j| clamps_are_mutually_clear(&quad[i], &quad[j], dims))
                });
                if all_clear {
                    let score = sx + sy;
                    if best_quad.as_ref().is_none_or(|(bs, _)| score < *bs - 1e-6) {
                        best_quad = Some((score, quad.to_vec()));
                    }
                }
            }
        }
        if let Some((_, quad)) = best_quad {
            return Some(quad);
        }
    }

    let mut sorted = pool.to_vec();
    sorted.sort_by(|a, b| {
        a.dist_to_stock_edge_mm
            .total_cmp(&b.dist_to_stock_edge_mm)
            .then_with(|| a.grid.cmp(&b.grid))
    });
    let mut chosen: Vec<PlacedClampCandidate> = Vec::with_capacity(usize::from(clamp_count));
    chosen.push(sorted[0]);
    while chosen.len() < usize::from(clamp_count) {
        let next = sorted
            .iter()
            .filter(|cand| {
                chosen
                    .iter()
                    .all(|c| clamps_are_mutually_clear(c, cand, dims))
            })
            .max_by(|a, b| {
                let min_d_a = chosen
                    .iter()
                    .map(|c| c.bolt_xy_centered.distance(a.bolt_xy_centered))
                    .fold(f64::INFINITY, f64::min);
                let min_d_b = chosen
                    .iter()
                    .map(|c| c.bolt_xy_centered.distance(b.bolt_xy_centered))
                    .fold(f64::INFINITY, f64::min);
                let score_a = min_d_a - 0.5 * a.dist_to_stock_edge_mm;
                let score_b = min_d_b - 0.5 * b.dist_to_stock_edge_mm;
                score_a
                    .total_cmp(&score_b)
                    .then_with(|| b.grid.cmp(&a.grid))
            })?;
        chosen.push(*next);
    }
    Some(chosen)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_facing_window_raw(
    part_aabb: Aabb2,
    stock_aabb: Aabb2,
    center_ref: DVec2,
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    pin_coords: &[GridCoord],
    pin_r: f64,
    clamps: &[PlacedClampCandidate],
    dims: &ClampDims,
    milling_tool_r: f64,
) -> Aabb2 {
    let desired_margin = (milling_tool_r + 1.5).min(6.0);
    let mut min_x = (part_aabb.min.x - desired_margin).max(stock_aabb.min.x);
    let mut max_x = (part_aabb.max.x + desired_margin).min(stock_aabb.max.x);
    let mut min_y = (part_aabb.min.y - desired_margin).max(stock_aabb.min.y);
    let mut max_y = (part_aabb.max.y + desired_margin).min(stock_aabb.max.y);

    let pad = milling_tool_r + 2.0;
    let mut obstacles: Vec<Aabb2> = Vec::with_capacity(pin_coords.len() + clamps.len());
    for &coord in pin_coords {
        let p = grid_coord_to_xy_mm(center_ref, pitch_mm, pattern, coord);
        let r = pin_r + pad;
        obstacles.push(Aabb2 {
            min: p - DVec2::splat(r),
            max: p + DVec2::splat(r),
        });
    }
    for cl in clamps {
        let bolt_raw = center_ref + cl.bolt_xy_centered;
        let yaw_rad = cl.yaw_deg.to_radians();
        let (s, c) = yaw_rad.sin_cos();
        let u_dir = DVec2::new(c, s);
        let v_dir = DVec2::new(-s, c);
        let u_back = -(dims.strap_length - dims.nose_overhang);
        let u_front = dims.nose_overhang;
        let hw = 0.5 * dims.strap_width;
        let mut obs = Aabb2::EMPTY;
        for (u, v) in [(u_back, -hw), (u_back, hw), (u_front, -hw), (u_front, hw)] {
            obs.extend_point(bolt_raw + u_dir * u + v_dir * v);
        }
        let br = 0.5 * dims.bolt_diameter;
        obs.extend_point(bolt_raw - DVec2::splat(br));
        obs.extend_point(bolt_raw + DVec2::splat(br));
        obs.min -= DVec2::splat(pad);
        obs.max += DVec2::splat(pad);
        obstacles.push(obs);
    }

    let part_floor_margin = 0.5;
    for obs in obstacles {
        let overlaps_y = obs.max.y > min_y && obs.min.y < max_y;
        let overlaps_x = obs.max.x > min_x && obs.min.x < max_x;
        if overlaps_y && overlaps_x {
            let obs_c = obs.center();
            let part_c = part_aabb.center();
            let dx = obs_c.x - part_c.x;
            let dy = obs_c.y - part_c.y;
            if dx.abs() >= dy.abs() {
                if dx < 0.0 {
                    min_x = min_x.max(obs.max.x.min(part_aabb.min.x - part_floor_margin));
                } else {
                    max_x = max_x.min(obs.min.x.max(part_aabb.max.x + part_floor_margin));
                }
            } else if dy < 0.0 {
                min_y = min_y.max(obs.max.y.min(part_aabb.min.y - part_floor_margin));
            } else {
                max_y = max_y.min(obs.min.y.max(part_aabb.max.y + part_floor_margin));
            }
        }
    }

    Aabb2 {
        min: DVec2::new(min_x.min(part_aabb.min.x), min_y.min(part_aabb.min.y)),
        max: DVec2::new(max_x.max(part_aabb.max.x), max_y.max(part_aabb.max.y)),
    }
}
