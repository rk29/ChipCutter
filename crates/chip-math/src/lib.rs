//! Canonical `f64` millimeter math, units, inline expression evaluation,
//! orthonormal `SE(3)` coordinate frames, 2D line/arc curves, and 3D spatial ray primitives.

pub(crate) mod contour;
pub(crate) mod expr;
pub(crate) mod frame;
pub(crate) mod geom2d;
pub(crate) mod geom3d;
pub(crate) mod units;

pub use contour::trace_binary_grid_contours;
pub use expr::{EvalContext, ExprError, MAX_EXPR_DEPTH, ParamLength, evaluate_length_mm};
pub use frame::{FrameError, RigidFrame3};
pub use geom2d::{Aabb2, ArcPolyline2D, ArcSegment2D, closest_point_on_segment_2d};
pub use geom3d::{
    Aabb3, Ray3, SegmentHit, circumcircle_3d, rotation_matrix_to_xyz_euler_deg,
    simplify_3d_polyline_rdp,
};
pub use glam::{DAffine2, DMat2, DMat3, DMat4, DQuat, DVec2, DVec3, DVec4};
pub use units::{
    ANALYTIC_CLASSIFY_TOL_MM, COINCIDENCE_TOL_MM, DEFAULT_ARC_FIT_TOL_MM,
    DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, METERS_PER_FOOT, MM_PER_INCH, approx_eq,
    format_cycle_time_hms,
};
