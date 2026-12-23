//! Deterministic modular fixture plate grid math, snapping, hole enumeration, and slot validation
//! (`chip-cam`).

use std::collections::HashMap;

use chip_geom2d::RegionSet2D;
use chip_math::{Aabb2, DVec2};
use serde::{Deserialize, Serialize};

use super::{
    mesh_gen::region_from_oriented_rect,
    model::{
        FixtureGridHoleKind, FixtureGridPattern, FixturePlateClamp, FixturePlatePin, GridCoord,
    },
};

/// Resolved 2D XY strap and bolt footprint of a [`FixturePlateClamp`] anchored at `bolt_xy`.
///
/// Shared by 3D fixture-plate mesh generation, wizard clamp clearance search, and localized
/// facing window calculation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixturePlateClampFootprint2D {
    pub bolt_xy: DVec2,
    pub yaw_rad: f64,
    pub u_dir: DVec2,
    pub v_dir: DVec2,
    pub u_back: f64,
    pub u_front: f64,
    pub strap_center: DVec2,
    pub half_length: f64,
    pub half_width: f64,
    pub bolt_radius: f64,
}

impl FixturePlateClampFootprint2D {
    /// Constructs a resolved 2D XY footprint from explicit strap/bolt dimensions (`mm`) and yaw (`deg`).
    #[inline]
    pub fn from_params(
        bolt_xy: DVec2,
        yaw_deg: f64,
        strap_length_mm: f64,
        strap_width_mm: f64,
        nose_overhang_mm: f64,
        bolt_diameter_mm: f64,
    ) -> Self {
        let yaw_rad = yaw_deg.to_radians();
        let (s, c) = yaw_rad.sin_cos();
        let u_dir = DVec2::new(c, s);
        let v_dir = DVec2::new(-s, c);
        let u_back = -(strap_length_mm - nose_overhang_mm);
        let u_front = nose_overhang_mm;
        let strap_center_u = 0.5 * (u_back + u_front);
        Self {
            bolt_xy,
            yaw_rad,
            u_dir,
            v_dir,
            u_back,
            u_front,
            strap_center: bolt_xy + u_dir * strap_center_u,
            half_length: 0.5 * strap_length_mm,
            half_width: 0.5 * strap_width_mm,
            bolt_radius: 0.5 * bolt_diameter_mm.max(0.0),
        }
    }

    /// Returns the 4 strap body corner points in Setup XY (`mm`).
    #[inline]
    pub fn strap_corners(&self) -> [DVec2; 4] {
        [
            self.bolt_xy + self.u_dir * self.u_back - self.v_dir * self.half_width,
            self.bolt_xy + self.u_dir * self.u_back + self.v_dir * self.half_width,
            self.bolt_xy + self.u_dir * self.u_front - self.v_dir * self.half_width,
            self.bolt_xy + self.u_dir * self.u_front + self.v_dir * self.half_width,
        ]
    }

    /// Returns the 11 strap perimeter & centerline sample points used for part clearance checks.
    #[inline]
    pub fn clearance_sample_points(&self) -> [DVec2; 11] {
        let hw = self.half_width;
        let strap_center_u = 0.5 * (self.u_back + self.u_front);
        let uv = [
            (self.u_front, 0.0),
            (self.u_front, -hw),
            (self.u_front, hw),
            (0.5 * self.u_front, -hw),
            (0.5 * self.u_front, hw),
            (0.0, -hw),
            (0.0, hw),
            (self.u_back, -hw),
            (self.u_back, hw),
            (self.u_back, 0.0),
            (strap_center_u, 0.0),
        ];
        uv.map(|(u, v)| self.bolt_xy + self.u_dir * u + self.v_dir * v)
    }

    /// Returns the tight XY [`Aabb2`] enclosing both the oriented strap body and bolt head circle.
    #[inline]
    pub fn aabb(&self) -> Aabb2 {
        let mut aabb = Aabb2::EMPTY;
        for pt in self.strap_corners() {
            aabb.extend_point(pt);
        }
        if self.bolt_radius > 0.0 {
            aabb.extend_point(self.bolt_xy - DVec2::splat(self.bolt_radius));
            aabb.extend_point(self.bolt_xy + DVec2::splat(self.bolt_radius));
        }
        aabb
    }

    /// Returns the exact 2D [`RegionSet2D`] footprint covering the oriented strap and bolt head.
    pub fn to_region_set(&self) -> RegionSet2D {
        let strap = region_from_oriented_rect(
            self.strap_center,
            2.0 * self.half_length,
            2.0 * self.half_width,
            self.yaw_rad,
        );
        if self.bolt_radius > 1e-4 {
            let mut sets = vec![
                strap,
                RegionSet2D::from_circle(self.bolt_xy, self.bolt_radius),
            ];
            RegionSet2D::union_many(&mut sets)
        } else {
            strap
        }
    }
}

/// Defensive upper bound on enumerated grid holes so pathological dimensions never OOM.
const MAX_ENUMERATED_PLATE_HOLES: usize = 16_384;

/// Single resolved hole on a modular fixture plate grid (for 3D viewport overlay rendering and
/// wizard slot placement without bloating collision BVH meshes).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FixturePlateGridHole {
    pub coord: GridCoord,
    pub xy_wcs: DVec2,
    pub kind: FixtureGridHoleKind,
    pub diameter_mm: f64,
}

/// Category of grid-slot validation diagnostic on a modular fixture plate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixturePlateSlotIssueKind {
    /// Dowel pin placed on a threaded-only hole (error).
    PinOnNonReamedHole,
    /// Bolt-down clamp placed on a reamed-dowel-only hole (error).
    ClampOnNonThreadedHole,
    /// Two pins/clamps occupy the exact same `(col, row)` grid slot (error).
    DuplicateSlotOccupancy,
    /// Pin or clamp grid coordinate lies outside the plate slab XY footprint (warning).
    OutOfPlateBounds,
}

/// Structured slot validation finding produced by [`validate_fixture_plate_slots`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixturePlateSlotIssue {
    pub kind: FixturePlateSlotIssueKind,
    pub hardware_id: String,
    pub hardware_name: String,
    pub grid: GridCoord,
    pub message: String,
}

impl FixturePlateSlotIssue {
    /// Returns `true` for hard validation errors (incompatible hole kind or duplicate occupancy),
    /// and `false` for non-fatal warnings (out-of-plate coordinates).
    #[inline]
    pub const fn is_error(&self) -> bool {
        matches!(
            self.kind,
            FixturePlateSlotIssueKind::PinOnNonReamedHole
                | FixturePlateSlotIssueKind::ClampOnNonThreadedHole
                | FixturePlateSlotIssueKind::DuplicateSlotOccupancy
        )
    }
}

/// Converts an integer grid coordinate `(col, row)` to exact Setup-WCS XY coordinates (`mm`)
/// under `pattern` (rectangular or `+½ pitch X & Y` staggered rows).
#[inline]
pub fn grid_coord_to_xy_mm(
    origin_xy_mm: DVec2,
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    coord: GridCoord,
) -> DVec2 {
    if pattern.is_staggered() {
        let x_offset = if coord.row.rem_euclid(2) != 0 {
            0.5
        } else {
            0.0
        };
        DVec2::new(
            origin_xy_mm.x + (f64::from(coord.col) + x_offset) * pitch_mm,
            origin_xy_mm.y + f64::from(coord.row) * (0.5 * pitch_mm),
        )
    } else {
        DVec2::new(
            origin_xy_mm.x + f64::from(coord.col) * pitch_mm,
            origin_xy_mm.y + f64::from(coord.row) * pitch_mm,
        )
    }
}

/// Snaps an arbitrary Setup-WCS XY point (`mm`) to the nearest integer [`GridCoord`] under
/// `pattern` (exact Euclidean Voronoi snapping with lexicographic tie-breaking for staggered rows).
#[inline]
pub fn snap_xy_to_grid(
    origin_xy_mm: DVec2,
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    xy_mm: DVec2,
) -> GridCoord {
    if !pitch_mm.is_finite() || pitch_mm <= 1e-9 || !xy_mm.is_finite() || !origin_xy_mm.is_finite()
    {
        return GridCoord::new(0, 0);
    }
    let rel_x = (xy_mm.x - origin_xy_mm.x) / pitch_mm;
    let rel_y = (xy_mm.y - origin_xy_mm.y) / pitch_mm;
    if !pattern.is_staggered() {
        let col = rel_x.round();
        let row = rel_y.round();
        return GridCoord::new(
            col.clamp(f64::from(i32::MIN + 1), f64::from(i32::MAX - 1)) as i32,
            row.clamp(f64::from(i32::MIN + 1), f64::from(i32::MAX - 1)) as i32,
        );
    }

    // Staggered lattice = union of two pitch×pitch orthogonal sublattices:
    // - even rows (row = 2k):     x = ox + c * p,         y = oy + k * p
    // - odd rows  (row = 2k + 1): x = ox + (c + 0.5) * p, y = oy + (k + 0.5) * p
    // Comparing the nearest hole in each sublattice gives the exact Voronoi cell.
    let col_min = f64::from(i32::MIN + 2);
    let col_max = f64::from(i32::MAX - 2);
    let k_min = f64::from(i32::MIN / 2 + 2);
    let k_max = f64::from(i32::MAX / 2 - 2);

    let even_col = rel_x.round().clamp(col_min, col_max) as i32;
    let even_k = rel_y.round().clamp(k_min, k_max) as i32;
    let even_coord = GridCoord::new(even_col, even_k * 2);

    let odd_col = (rel_x - 0.5).round().clamp(col_min, col_max) as i32;
    let odd_k = (rel_y - 0.5).round().clamp(k_min, k_max) as i32;
    let odd_coord = GridCoord::new(odd_col, odd_k * 2 + 1);

    let d2_even =
        grid_coord_to_xy_mm(origin_xy_mm, pitch_mm, pattern, even_coord).distance_squared(xy_mm);
    let d2_odd =
        grid_coord_to_xy_mm(origin_xy_mm, pitch_mm, pattern, odd_coord).distance_squared(xy_mm);
    if d2_odd < d2_even - 1e-9 || ((d2_odd - d2_even).abs() <= 1e-9 && odd_coord < even_coord) {
        odd_coord
    } else {
        even_coord
    }
}

/// Returns the deterministic [`FixtureGridHoleKind`] at `coord` under `pattern`.
#[inline]
pub const fn hole_kind_at(pattern: FixtureGridPattern, coord: GridCoord) -> FixtureGridHoleKind {
    match pattern {
        FixtureGridPattern::AlternatingCheckerboard => {
            if coord.col.wrapping_add(coord.row).rem_euclid(2) == 0 {
                FixtureGridHoleKind::Threaded
            } else {
                FixtureGridHoleKind::ReamedDowel
            }
        }
        FixtureGridPattern::AllCombinedThreadedAndDowel | FixtureGridPattern::StaggeredCombined => {
            FixtureGridHoleKind::CombinedThreadedAndDowel
        }
        FixtureGridPattern::RowsAlternating | FixtureGridPattern::StaggeredRowsAlternating => {
            if coord.row.rem_euclid(2) == 0 {
                FixtureGridHoleKind::Threaded
            } else {
                FixtureGridHoleKind::ReamedDowel
            }
        }
    }
}

/// Finds the nearest grid coordinate within `[-bounds_half_xy.x, +bounds_half_xy.x] ×
/// [-bounds_half_xy.y, +bounds_half_xy.y]` relative to `origin_xy_mm` whose hole kind satisfies
/// `required_kind`.
///
/// Uses deterministic Euclidean distance minimization with `(col, row)` lexicographic tie-breaking.
pub fn nearest_grid_coord_of_kind(
    origin_xy_mm: DVec2,
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    xy_mm: DVec2,
    required_kind: FixtureGridHoleKind,
    bounds_half_xy: DVec2,
) -> Option<GridCoord> {
    if !pitch_mm.is_finite()
        || pitch_mm <= 1e-9
        || !origin_xy_mm.is_finite()
        || !xy_mm.is_finite()
        || !bounds_half_xy.is_finite()
        || bounds_half_xy.x < -1e-6
        || bounds_half_xy.y < -1e-6
    {
        return None;
    }

    let staggered = pattern.is_staggered();
    let row_step = if staggered { 0.5 * pitch_mm } else { pitch_mm };
    let max_col = ((bounds_half_xy.x.max(0.0) + 1e-6) / pitch_mm).floor() as i32;
    let min_col = if staggered { -max_col - 1 } else { -max_col };
    let max_row = ((bounds_half_xy.y.max(0.0) + 1e-6) / row_step).floor() as i32;

    let raw = snap_xy_to_grid(origin_xy_mm, pitch_mm, pattern, xy_mm);
    let base_col = raw.col.clamp(min_col, max_col);
    let base_row = raw.row.clamp(-max_row, max_row);

    let mut best: Option<(f64, GridCoord)> = None;
    let mut consider = |coord: GridCoord| {
        if !hole_kind_at(pattern, coord).satisfies(required_kind) {
            return;
        }
        let local = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, coord);
        if local.x.abs() > bounds_half_xy.x + 1e-6 || local.y.abs() > bounds_half_xy.y + 1e-6 {
            return;
        }
        let pos = origin_xy_mm + local;
        let d2 = pos.distance_squared(xy_mm);
        let is_better = match best {
            None => true,
            Some((best_d2, best_coord)) => {
                d2 < best_d2 - 1e-9 || ((d2 - best_d2).abs() <= 1e-9 && coord < best_coord)
            }
        };
        if is_better {
            best = Some((d2, coord));
        }
    };

    // Every supported pattern has a matching hole within 1-2 grid steps of any cell,
    // so searching a 5x5 neighborhood around the clamped snapped cell finds the global optimum.
    let col_lo = (base_col - 2).max(min_col);
    let col_hi = (base_col + 2).min(max_col);
    let row_lo = (base_row - 2).max(-max_row);
    let row_hi = (base_row + 2).min(max_row);
    for r in row_lo..=row_hi {
        for c in col_lo..=col_hi {
            consider(GridCoord::new(c, r));
        }
    }

    best.map(|(_, coord)| coord)
}

/// Enumerates all grid holes fitting cleanly inside a modular fixture plate slab centered at
/// `origin_xy_mm` with dimensions `plate_width_x_mm × plate_depth_y_mm`.
pub fn enumerate_plate_grid_holes(
    origin_xy_mm: DVec2,
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    plate_width_x_mm: f64,
    plate_depth_y_mm: f64,
    threaded_hole_dia_mm: f64,
    dowel_hole_dia_mm: f64,
) -> Vec<FixturePlateGridHole> {
    if !pitch_mm.is_finite()
        || pitch_mm <= 1e-6
        || !origin_xy_mm.is_finite()
        || !plate_width_x_mm.is_finite()
        || !plate_depth_y_mm.is_finite()
        || plate_width_x_mm <= 1e-6
        || plate_depth_y_mm <= 1e-6
    {
        return Vec::new();
    }

    let half_x = 0.5 * plate_width_x_mm;
    let half_y = 0.5 * plate_depth_y_mm;
    let staggered = pattern.is_staggered();
    let row_step = if staggered { 0.5 * pitch_mm } else { pitch_mm };
    let max_col = ((half_x + 1e-6) / pitch_mm).floor() as i32;
    let min_col = if staggered { -max_col - 1 } else { -max_col };
    let max_row = ((half_y + 1e-6) / row_step).floor() as i32;

    let est_cols = (i64::from(max_col) - i64::from(min_col) + 1).max(0) as usize;
    let est_rows = (2 * i64::from(max_row) + 1).max(0) as usize;
    let est_cap = est_cols
        .saturating_mul(est_rows)
        .min(MAX_ENUMERATED_PLATE_HOLES);
    let mut holes = Vec::with_capacity(est_cap);

    let t_dia = if threaded_hole_dia_mm.is_finite() {
        threaded_hole_dia_mm.max(0.0)
    } else {
        0.0
    };
    let d_dia = if dowel_hole_dia_mm.is_finite() {
        dowel_hole_dia_mm.max(0.0)
    } else {
        0.0
    };

    for row in -max_row..=max_row {
        for col in min_col..=max_col {
            if holes.len() >= MAX_ENUMERATED_PLATE_HOLES {
                return holes;
            }
            let coord = GridCoord::new(col, row);
            let local = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, coord);
            let kind = hole_kind_at(pattern, coord);
            let dia = match kind {
                FixtureGridHoleKind::Threaded => t_dia,
                FixtureGridHoleKind::ReamedDowel => d_dia,
                FixtureGridHoleKind::CombinedThreadedAndDowel => t_dia.max(d_dia),
            };
            let radius = 0.5 * dia;
            if local.x.abs() + radius <= half_x + 1e-6 && local.y.abs() + radius <= half_y + 1e-6 {
                holes.push(FixturePlateGridHole {
                    coord,
                    xy_wcs: origin_xy_mm + local,
                    kind,
                    diameter_mm: dia,
                });
            }
        }
    }

    holes
}

/// Validates all dowel pins and bolt-down clamps mounted on a modular fixture plate.
///
/// Flags:
/// - `PinOnNonReamedHole` (error): dowel pin on a threaded-only grid slot.
/// - `ClampOnNonThreadedHole` (error): clamp bolt on a reamed-dowel-only grid slot.
/// - `DuplicateSlotOccupancy` (error): two pins/clamps sharing the same `(col, row)` coordinate.
/// - `OutOfPlateBounds` (warning): grid coordinate outside the plate's XY footprint.
#[allow(clippy::too_many_arguments)]
pub fn validate_fixture_plate_slots(
    pitch_mm: f64,
    pattern: FixtureGridPattern,
    plate_width_x_mm: f64,
    plate_depth_y_mm: f64,
    threaded_hole_dia_mm: f64,
    dowel_hole_dia_mm: f64,
    pins: &[FixturePlatePin],
    clamps: &[FixturePlateClamp],
) -> Vec<FixturePlateSlotIssue> {
    let mut issues = Vec::new();
    let valid_plate = pitch_mm.is_finite()
        && pitch_mm > 1e-6
        && plate_width_x_mm.is_finite()
        && plate_width_x_mm > 1e-6
        && plate_depth_y_mm.is_finite()
        && plate_depth_y_mm > 1e-6;
    let half_x = 0.5 * plate_width_x_mm;
    let half_y = 0.5 * plate_depth_y_mm;

    let mut occupied: HashMap<GridCoord, (&str, &str)> =
        HashMap::with_capacity(pins.len() + clamps.len());

    for pin in pins {
        let hole_kind = hole_kind_at(pattern, pin.grid);
        if !hole_kind.accepts_dowel_pin() {
            issues.push(FixturePlateSlotIssue {
                kind: FixturePlateSlotIssueKind::PinOnNonReamedHole,
                hardware_id: pin.id.clone(),
                hardware_name: pin.name.clone(),
                grid: pin.grid,
                message: format!(
                    "dowel pin '{}' at grid ({}, {}) sits on a {} hole (requires Reamed Dowel or Combined hole)",
                    pin.name,
                    pin.grid.col,
                    pin.grid.row,
                    hole_kind.label()
                ),
            });
        }

        if valid_plate {
            let local = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, pin.grid);
            let lx = local.x.abs();
            let ly = local.y.abs();
            let hole_r = 0.5 * dowel_hole_dia_mm.max(pin.diameter.value_mm).max(0.0);
            if lx + hole_r > half_x + 1e-6 || ly + hole_r > half_y + 1e-6 {
                issues.push(FixturePlateSlotIssue {
                    kind: FixturePlateSlotIssueKind::OutOfPlateBounds,
                    hardware_id: pin.id.clone(),
                    hardware_name: pin.name.clone(),
                    grid: pin.grid,
                    message: format!(
                        "dowel pin '{}' at grid ({}, {}) lies outside the {:.1} × {:.1} mm plate footprint",
                        pin.name, pin.grid.col, pin.grid.row, plate_width_x_mm, plate_depth_y_mm
                    ),
                });
            }
        }

        if let Some(&(other_id, other_name)) = occupied.get(&pin.grid) {
            issues.push(FixturePlateSlotIssue {
                kind: FixturePlateSlotIssueKind::DuplicateSlotOccupancy,
                hardware_id: pin.id.clone(),
                hardware_name: pin.name.clone(),
                grid: pin.grid,
                message: format!(
                    "dowel pin '{}' duplicates grid slot ({}, {}) already occupied by '{}' ({other_id})",
                    pin.name, pin.grid.col, pin.grid.row, other_name
                ),
            });
        } else {
            occupied.insert(pin.grid, (pin.id.as_str(), pin.name.as_str()));
        }
    }

    for clamp in clamps {
        let hole_kind = hole_kind_at(pattern, clamp.bolt_grid);
        if !hole_kind.accepts_clamp_bolt() {
            issues.push(FixturePlateSlotIssue {
                kind: FixturePlateSlotIssueKind::ClampOnNonThreadedHole,
                hardware_id: clamp.id.clone(),
                hardware_name: clamp.name.clone(),
                grid: clamp.bolt_grid,
                message: format!(
                    "clamp '{}' bolt at grid ({}, {}) sits on a {} hole (requires Threaded or Combined hole)",
                    clamp.name,
                    clamp.bolt_grid.col,
                    clamp.bolt_grid.row,
                    hole_kind.label()
                ),
            });
        }

        if valid_plate {
            let local = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, clamp.bolt_grid);
            let lx = local.x.abs();
            let ly = local.y.abs();
            let hole_r = 0.5 * threaded_hole_dia_mm.max(0.0);
            if lx + hole_r > half_x + 1e-6 || ly + hole_r > half_y + 1e-6 {
                issues.push(FixturePlateSlotIssue {
                    kind: FixturePlateSlotIssueKind::OutOfPlateBounds,
                    hardware_id: clamp.id.clone(),
                    hardware_name: clamp.name.clone(),
                    grid: clamp.bolt_grid,
                    message: format!(
                        "clamp '{}' bolt at grid ({}, {}) lies outside the {:.1} × {:.1} mm plate footprint",
                        clamp.name,
                        clamp.bolt_grid.col,
                        clamp.bolt_grid.row,
                        plate_width_x_mm,
                        plate_depth_y_mm
                    ),
                });
            }
        }

        if let Some(&(other_id, other_name)) = occupied.get(&clamp.bolt_grid) {
            issues.push(FixturePlateSlotIssue {
                kind: FixturePlateSlotIssueKind::DuplicateSlotOccupancy,
                hardware_id: clamp.id.clone(),
                hardware_name: clamp.name.clone(),
                grid: clamp.bolt_grid,
                message: format!(
                    "clamp '{}' duplicates grid slot ({}, {}) already occupied by '{}' ({other_id})",
                    clamp.name, clamp.bolt_grid.col, clamp.bolt_grid.row, other_name
                ),
            });
        } else {
            occupied.insert(clamp.bolt_grid, (clamp.id.as_str(), clamp.name.as_str()));
        }
    }

    issues
}
