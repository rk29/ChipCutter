//! Planar and 3D helical circular arc (`G2`/`G3`) solver across `G17`/`G18`/`G19`.

use chip_cl::{ArcDir, ArcPlane};
use chip_math::{DVec2, DVec3};

use crate::modal::ArcCenterInputMode;

/// Input parameters for resolving a `G2`/`G3` arc block in canonical `f64` millimeters.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ArcBlockInput {
    pub plane: ArcPlane,
    pub dir: ArcDir,
    pub start_wcs: DVec3,
    pub end_wcs: DVec3,
    pub ijk_mode: ArcCenterInputMode,
    pub i_mm: Option<f64>,
    pub j_mm: Option<f64>,
    pub k_mm: Option<f64>,
    pub r_mm: Option<f64>,
    pub p_turns: Option<f64>,
}

/// Validated circular/helical arc ready for emission into `chip_cl::ToolpathBuilder`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ResolvedArc {
    pub plane: ArcPlane,
    pub dir: ArcDir,
    pub center_wcs: DVec3,
    pub radius_mm: f64,
    pub signed_sweep_rad: f64,
    /// Additional full `360°` revolutions beyond the base arc sweep (`0` for standard `<= 360°` arc).
    pub extra_turns: u32,
    /// Non-fatal radius mismatch warning when `0.05 mm < |r_start - r_end| <= 0.5 mm`.
    pub warning: Option<String>,
}

/// Hard error returned when arc parameters are geometrically invalid or ambiguous.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArcSolveError {
    pub message: String,
}

const RADIUS_WARN_TOL_MM: f64 = 0.05;
const RADIUS_ERR_TOL_MM: f64 = 0.5;
const MIN_RADIUS_MM: f64 = 1e-6;
const FULL_CIRCLE_ENDPOINT_TOL_MM: f64 = 1e-4;
const MAX_MULTI_TURNS: u32 = 10_000;

/// Resolves a `G2`/`G3` arc move in either `I`/`J`/`K` center mode or `R` radius mode.
pub(crate) fn solve_arc(input: &ArcBlockInput) -> Result<ResolvedArc, ArcSolveError> {
    if !is_finite_vec3(input.start_wcs) || !is_finite_vec3(input.end_wcs) {
        return Err(ArcSolveError {
            message: "arc start or end coordinate is non-finite".to_string(),
        });
    }

    let extra_turns = parse_p_extra_turns(input.p_turns)?;

    let (has_plane_ijk, raw_u, raw_v) = match input.plane {
        ArcPlane::XY => (
            input.i_mm.is_some() || input.j_mm.is_some(),
            input.i_mm,
            input.j_mm,
        ),
        ArcPlane::XZ => (
            input.i_mm.is_some() || input.k_mm.is_some(),
            input.i_mm,
            input.k_mm,
        ),
        ArcPlane::YZ => (
            input.j_mm.is_some() || input.k_mm.is_some(),
            input.j_mm,
            input.k_mm,
        ),
    };

    if input.r_mm.is_some() && has_plane_ijk {
        return Err(ArcSolveError {
            message: "arc specifies both R radius and I/J/K center offsets on the same block"
                .to_string(),
        });
    }

    let start_2d = project_plane(input.plane, input.start_wcs);
    let end_2d = project_plane(input.plane, input.end_wcs);

    if let Some(r_mm) = input.r_mm {
        solve_r_mode(input, start_2d, end_2d, r_mm, extra_turns)
    } else if has_plane_ijk {
        solve_ijk_mode(input, start_2d, end_2d, raw_u, raw_v, extra_turns)
    } else {
        Err(ArcSolveError {
            message: format!(
                "arc in {} plane is missing both R and center offset words",
                plane_label(input.plane)
            ),
        })
    }
}

fn parse_p_extra_turns(p_turns: Option<f64>) -> Result<u32, ArcSolveError> {
    let Some(p) = p_turns else {
        return Ok(0);
    };
    if !p.is_finite() || p < 1.0 - 1e-6 || (p - p.round()).abs() > 1e-4 {
        return Err(ArcSolveError {
            message: format!("helical arc P turn count ({p}) must be a positive integer >= 1"),
        });
    }
    let turns = p.round() as u64;
    if turns > u64::from(MAX_MULTI_TURNS) {
        return Err(ArcSolveError {
            message: format!(
                "helical arc P turn count ({turns}) exceeds maximum allowed ({MAX_MULTI_TURNS})"
            ),
        });
    }
    Ok((turns as u32).saturating_sub(1))
}

fn solve_ijk_mode(
    input: &ArcBlockInput,
    start_2d: DVec2,
    end_2d: DVec2,
    raw_u: Option<f64>,
    raw_v: Option<f64>,
    extra_turns: u32,
) -> Result<ResolvedArc, ArcSolveError> {
    let center_2d = match input.ijk_mode {
        ArcCenterInputMode::Incremental => DVec2::new(
            start_2d.x + raw_u.unwrap_or(0.0),
            start_2d.y + raw_v.unwrap_or(0.0),
        ),
        ArcCenterInputMode::Absolute => {
            DVec2::new(raw_u.unwrap_or(start_2d.x), raw_v.unwrap_or(start_2d.y))
        }
    };

    if !center_2d.is_finite() {
        return Err(ArcSolveError {
            message: "arc center coordinates are non-finite".to_string(),
        });
    }

    let r_start = start_2d.distance(center_2d);
    let r_end = end_2d.distance(center_2d);

    if !r_start.is_finite()
        || !r_end.is_finite()
        || r_start < MIN_RADIUS_MM
        || r_end < MIN_RADIUS_MM
    {
        return Err(ArcSolveError {
            message: format!(
                "degenerate zero-radius arc (r_start={r_start:.6} mm, r_end={r_end:.6} mm)"
            ),
        });
    }

    let mismatch = (r_start - r_end).abs();
    if mismatch > RADIUS_ERR_TOL_MM {
        return Err(ArcSolveError {
            message: format!(
                "arc radius mismatch exceeds {RADIUS_ERR_TOL_MM:.2} mm tolerance (r_start={r_start:.4} mm, r_end={r_end:.4} mm, delta={mismatch:.4} mm)"
            ),
        });
    }

    let warning = (mismatch > RADIUS_WARN_TOL_MM).then(|| {
        format!(
            "arc endpoint radius mismatch of {mismatch:.4} mm (r_start={r_start:.4} mm, r_end={r_end:.4} mm)"
        )
    });

    let radius_mm = 0.5 * (r_start + r_end);
    let signed_sweep_rad =
        compute_signed_sweep(start_2d, end_2d, center_2d, input.dir, extra_turns);
    let center_wcs = unproject_center(input.plane, center_2d, input.start_wcs);

    Ok(ResolvedArc {
        plane: input.plane,
        dir: input.dir,
        center_wcs,
        radius_mm,
        signed_sweep_rad,
        extra_turns,
        warning,
    })
}

fn solve_r_mode(
    input: &ArcBlockInput,
    start_2d: DVec2,
    end_2d: DVec2,
    r_mm: f64,
    extra_turns: u32,
) -> Result<ResolvedArc, ArcSolveError> {
    if !r_mm.is_finite() || r_mm.abs() < MIN_RADIUS_MM {
        return Err(ArcSolveError {
            message: format!("invalid R-mode arc radius ({r_mm})"),
        });
    }

    let chord = start_2d.distance(end_2d);
    if chord <= 1e-5 {
        return Err(ArcSolveError {
            message: "full 360-degree R-mode arc (start == end) has undefined center geometry; use I/J/K center offsets".to_string(),
        });
    }

    let half_chord = 0.5 * chord;
    let r_abs = r_mm.abs();
    if r_abs < half_chord - RADIUS_WARN_TOL_MM {
        return Err(ArcSolveError {
            message: format!(
                "R-mode arc radius |R|={r_abs:.4} mm is smaller than half chord length ({half_chord:.4} mm)"
            ),
        });
    }

    let warning = if r_abs < half_chord - 0.005 {
        Some(format!(
            "R-mode arc radius |R|={r_abs:.4} mm slightly smaller than half chord ({half_chord:.4} mm); clamped to semicircle"
        ))
    } else {
        None
    };

    let r_eff = r_abs.max(half_chord);
    let h = (r_eff * r_eff - half_chord * half_chord).max(0.0).sqrt();
    let mid = 0.5 * (start_2d + end_2d);
    let dir_u = (end_2d - start_2d) / chord;
    let left_perp = DVec2::new(-dir_u.y, dir_u.x);

    // Minor arc (R > 0): CCW center is on the left of chord; CW center is on the right.
    // Major arc (R < 0): opposite side of chord.
    let want_left = matches!(input.dir, ArcDir::CCW) ^ (r_mm < 0.0);
    let center_2d = if want_left {
        mid + left_perp * h
    } else {
        mid - left_perp * h
    };

    let signed_sweep_rad =
        compute_signed_sweep(start_2d, end_2d, center_2d, input.dir, extra_turns);
    let center_wcs = unproject_center(input.plane, center_2d, input.start_wcs);

    Ok(ResolvedArc {
        plane: input.plane,
        dir: input.dir,
        center_wcs,
        radius_mm: r_eff,
        signed_sweep_rad,
        extra_turns,
        warning,
    })
}

fn compute_signed_sweep(
    start_2d: DVec2,
    end_2d: DVec2,
    center_2d: DVec2,
    dir: ArcDir,
    extra_turns: u32,
) -> f64 {
    let a0 = (start_2d.y - center_2d.y).atan2(start_2d.x - center_2d.x);
    let a1 = (end_2d.y - center_2d.y).atan2(end_2d.x - center_2d.x);
    let ccw = matches!(dir, ArcDir::CCW);

    let mut base = if ccw {
        (a1 - a0).rem_euclid(std::f64::consts::TAU)
    } else {
        (a0 - a1).rem_euclid(std::f64::consts::TAU)
    };

    if base <= 1e-8 && start_2d.distance(end_2d) <= FULL_CIRCLE_ENDPOINT_TOL_MM {
        base = std::f64::consts::TAU;
    }

    let total = base + f64::from(extra_turns) * std::f64::consts::TAU;
    if ccw { total } else { -total }
}

#[inline]
fn project_plane(plane: ArcPlane, p: DVec3) -> DVec2 {
    match plane {
        ArcPlane::XY => DVec2::new(p.x, p.y),
        ArcPlane::XZ => DVec2::new(p.x, p.z),
        ArcPlane::YZ => DVec2::new(p.y, p.z),
    }
}

#[inline]
fn unproject_center(plane: ArcPlane, c: DVec2, start: DVec3) -> DVec3 {
    match plane {
        ArcPlane::XY => DVec3::new(c.x, c.y, start.z),
        ArcPlane::XZ => DVec3::new(c.x, start.y, c.y),
        ArcPlane::YZ => DVec3::new(start.x, c.x, c.y),
    }
}

#[inline]
const fn plane_label(plane: ArcPlane) -> &'static str {
    match plane {
        ArcPlane::XY => "G17 (XY)",
        ArcPlane::XZ => "G18 (XZ)",
        ArcPlane::YZ => "G19 (YZ)",
    }
}

#[inline]
fn is_finite_vec3(v: DVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}
