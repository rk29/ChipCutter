//! Interactive 3D Translate / Rotate gizmo for per-part Setup placement (`p42-m3`, `p46-m3`).
//!
//! Renders camera-scaled X (red), Y (green), Z (blue) translation arrows, XY/XZ/YZ planar drag
//! squares, and X/Y/Z rotation rings anchored at the configured [`PartGizmoPivotMode`]. Supports
//! pure-`f64` raycast handle picking, linear/angular snapping, and zero-clone transient drag
//! preview (a single atomic Undo snapshot is recorded on drag release).

use chip_cad::PartKey;
use chip_cam::SetupModelTransform;
use chip_math::{Aabb3, DVec3, Ray3};

use crate::{
    camera::CadCamera,
    viewport::{
        gpu_types::{EdgeInstanceGpu, OverlayVertexGpu},
        highlight::dvec3_f32,
    },
};

/// Active manipulation mode for the 3D part transform gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PartGizmoMode {
    #[default]
    Translate,
    Rotate,
}

impl PartGizmoMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Translate => "Move (G)",
            Self::Rotate => "Rotate (R)",
        }
    }
}

/// Pivot anchor mode for the 3D part transform gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PartGizmoPivotMode {
    #[default]
    PartCenter,
    BottomCenter,
    WcsOrigin,
}

impl PartGizmoPivotMode {
    pub const ALL: [Self; 3] = [Self::PartCenter, Self::BottomCenter, Self::WcsOrigin];

    pub const fn label(self) -> &'static str {
        match self {
            Self::PartCenter => "Part Center",
            Self::BottomCenter => "Bottom Center",
            Self::WcsOrigin => "WCS Origin",
        }
    }
}

/// Computes the world-space gizmo pivot anchor for the given `mode`, posed part AABB, and pose.
#[must_use]
pub fn compute_gizmo_pivot_world(
    mode: PartGizmoPivotMode,
    posed_aabb: &Aabb3,
    pose: &SetupModelTransform,
) -> DVec3 {
    match mode {
        PartGizmoPivotMode::WcsOrigin => DVec3::ZERO,
        PartGizmoPivotMode::PartCenter => {
            if posed_aabb.is_valid() {
                posed_aabb.center()
            } else {
                DVec3::from_array(pose.translate_mm)
            }
        }
        PartGizmoPivotMode::BottomCenter => {
            if posed_aabb.is_valid() {
                let c = posed_aabb.center();
                DVec3::new(c.x, c.y, posed_aabb.min.z)
            } else {
                DVec3::from_array(pose.translate_mm)
            }
        }
    }
}

/// Interactive handle on the 3D part transform gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoHandle {
    TranslateX,
    TranslateY,
    TranslateZ,
    TranslateXY,
    TranslateXZ,
    TranslateYZ,
    RotateX,
    RotateY,
    RotateZ,
}

impl GizmoHandle {
    pub const fn axis_vec(self) -> DVec3 {
        match self {
            Self::TranslateX | Self::RotateX | Self::TranslateYZ => DVec3::X,
            Self::TranslateY | Self::RotateY | Self::TranslateXZ => DVec3::Y,
            Self::TranslateZ | Self::RotateZ | Self::TranslateXY => DVec3::Z,
        }
    }

    pub const fn is_rotation(self) -> bool {
        matches!(self, Self::RotateX | Self::RotateY | Self::RotateZ)
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::TranslateX => "Move X",
            Self::TranslateY => "Move Y",
            Self::TranslateZ => "Move Z",
            Self::TranslateXY => "Move XY",
            Self::TranslateXZ => "Move XZ",
            Self::TranslateYZ => "Move YZ",
            Self::RotateX => "Rotate X",
            Self::RotateY => "Rotate Y",
            Self::RotateZ => "Rotate Z",
        }
    }
}

/// Live numeric drag delta summary for the 3D viewport HUD overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GizmoDragDelta {
    Translate {
        handle: GizmoHandle,
        delta_mm: [f64; 3],
        pivot_mode: PartGizmoPivotMode,
    },
    Rotate {
        handle: GizmoHandle,
        angle_deg: f64,
        pivot_mode: PartGizmoPivotMode,
    },
}

/// Active pointer drag session on a part transform gizmo handle.
#[derive(Debug, Clone)]
pub struct PartGizmoDrag {
    pub setup_idx: usize,
    pub part_key: PartKey,
    pub handle: GizmoHandle,
    pub pivot_world: DVec3,
    pub start_pose: SetupModelTransform,
    pub start_ray: Ray3,
    pub current_pose: SetupModelTransform,
    pub drag_angle_deg: f64,
}

/// Persistent UI/controller state for the interactive 3D part transform gizmo.
#[derive(Debug, Clone)]
pub struct PartTransformGizmoState {
    pub enabled: bool,
    pub mode: PartGizmoMode,
    pub pivot_mode: PartGizmoPivotMode,
    pub snap_enabled: bool,
    pub snap_linear_mm: f64,
    pub snap_angle_deg: f64,
    pub hovered_handle: Option<GizmoHandle>,
    pub active_drag: Option<PartGizmoDrag>,
}

impl Default for PartTransformGizmoState {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: PartGizmoMode::Translate,
            pivot_mode: PartGizmoPivotMode::PartCenter,
            snap_enabled: true,
            snap_linear_mm: 1.0,
            snap_angle_deg: 5.0,
            hovered_handle: None,
            active_drag: None,
        }
    }
}

impl PartTransformGizmoState {
    /// Returns the transient drag preview pose for `(setup_idx, part_key)` if a drag is active.
    pub fn preview_pose_for(
        &self,
        setup_idx: usize,
        part_key: &PartKey,
    ) -> Option<SetupModelTransform> {
        let drag = self.active_drag.as_ref()?;
        if drag.setup_idx == setup_idx && drag.part_key == *part_key {
            Some(drag.current_pose)
        } else {
            None
        }
    }

    /// Returns the live numeric drag delta for the viewport HUD overlay, if a drag is active.
    #[must_use]
    pub fn active_drag_delta(&self) -> Option<GizmoDragDelta> {
        let drag = self.active_drag.as_ref()?;
        if drag.handle.is_rotation() {
            Some(GizmoDragDelta::Rotate {
                handle: drag.handle,
                angle_deg: drag.drag_angle_deg,
                pivot_mode: self.pivot_mode,
            })
        } else {
            let s = drag.start_pose.translate_mm;
            let c = drag.current_pose.translate_mm;
            Some(GizmoDragDelta::Translate {
                handle: drag.handle,
                delta_mm: [c[0] - s[0], c[1] - s[1], c[2] - s[2]],
                pivot_mode: self.pivot_mode,
            })
        }
    }
}

/// Render descriptor passed to [`crate::viewport::ViewportRenderer`] via [`crate::viewport::HighlightState`].
#[derive(Debug, Clone, PartialEq)]
pub struct PartTransformGizmoVisual {
    pub pivot_world: DVec3,
    pub mode: PartGizmoMode,
    pub pivot_mode: PartGizmoPivotMode,
    pub hovered: Option<GizmoHandle>,
    pub active: Option<GizmoHandle>,
}

/// Computes a camera-distance-scaled gizmo arm length (`mm`) so handles stay comfortably sized
/// regardless of zoom level.
#[must_use]
pub fn gizmo_arm_length_mm(camera: &CadCamera, pivot_world: DVec3) -> f64 {
    let dist = (camera.eye_position() - pivot_world).length();
    if !dist.is_finite() || dist <= 1e-3 {
        25.0
    } else {
        (dist * 0.14).clamp(6.0, 260.0)
    }
}

/// Closest parameter `s` along line `origin + s * dir` to `ray` (returns `None` when nearly parallel).
fn closest_point_param_on_line(
    ray: &Ray3,
    line_origin: DVec3,
    line_dir: DVec3,
) -> Option<(f64, f64)> {
    let u = ray.dir;
    let v = line_dir;
    let w0 = ray.origin - line_origin;
    let a = u.dot(u);
    let b = u.dot(v);
    let c = v.dot(v);
    let d = u.dot(w0);
    let e = v.dot(w0);
    let denom = a * c - b * b;
    if denom.abs() < 1e-10 {
        return None;
    }
    let t_ray = (b * e - c * d) / denom;
    let s_line = (a * e - b * d) / denom;
    if t_ray <= 0.0 || !t_ray.is_finite() || !s_line.is_finite() {
        return None;
    }
    let p_ray = ray.origin + u * t_ray;
    let p_line = line_origin + v * s_line;
    Some((s_line, (p_ray - p_line).length()))
}

/// Minimum `|cos(theta)|` between ray direction and planar handle normal (~4.6 deg) so
/// grazing-angle views cannot trigger multi-kilometer teleports on planar picks or drags.
const PLANAR_GRAZING_COS_MIN: f64 = 0.08;

/// Intersects `ray` with the plane `(plane_origin, plane_normal)`, rejecting rays shallower than
/// `min_cos` (`|dot(unit_ray_dir, plane_normal)| < min_cos`).
fn ray_plane_intersection_min_cos(
    ray: &Ray3,
    plane_origin: DVec3,
    plane_normal: DVec3,
    min_cos: f64,
) -> Option<DVec3> {
    let dir_len = ray.dir.length();
    if !dir_len.is_finite() || dir_len <= 1e-12 {
        return None;
    }
    let denom = ray.dir.dot(plane_normal);
    let cos_angle = (denom / dir_len).abs();
    if !cos_angle.is_finite() || cos_angle < min_cos {
        return None;
    }
    let t = (plane_origin - ray.origin).dot(plane_normal) / denom;
    if t <= 0.0 || !t.is_finite() {
        return None;
    }
    let hit = ray.origin + ray.dir * t;
    hit.is_finite().then_some(hit)
}

/// Intersects `ray` with the plane `(plane_origin, plane_normal)`.
fn ray_plane_intersection(ray: &Ray3, plane_origin: DVec3, plane_normal: DVec3) -> Option<DVec3> {
    ray_plane_intersection_min_cos(ray, plane_origin, plane_normal, 1e-8)
}

/// Maximum sane single-drag displacement (`mm`) relative to camera distance from `pivot_world`.
fn max_drag_displacement_mm(pivot_world: DVec3, start_ray: &Ray3, cur_ray: &Ray3) -> Option<f64> {
    let cam_dist = pivot_world
        .distance(cur_ray.origin)
        .max(pivot_world.distance(start_ray.origin));
    if !cam_dist.is_finite() {
        return None;
    }
    Some((cam_dist * 10.0).max(5_000.0))
}

/// Descriptor for a planar translation square (`TranslateXY`, `TranslateXZ`, `TranslateYZ`).
struct PlanarHandleSpec {
    handle: GizmoHandle,
    normal: DVec3,
    u_axis: DVec3,
    v_axis: DVec3,
    color: [f32; 4],
}

const PLANAR_HANDLES: [PlanarHandleSpec; 3] = [
    PlanarHandleSpec {
        handle: GizmoHandle::TranslateXY,
        normal: DVec3::Z,
        u_axis: DVec3::X,
        v_axis: DVec3::Y,
        color: [0.95, 0.78, 0.22, 0.95],
    },
    PlanarHandleSpec {
        handle: GizmoHandle::TranslateXZ,
        normal: DVec3::Y,
        u_axis: DVec3::X,
        v_axis: DVec3::Z,
        color: [0.24, 0.84, 0.62, 0.95],
    },
    PlanarHandleSpec {
        handle: GizmoHandle::TranslateYZ,
        normal: DVec3::X,
        u_axis: DVec3::Y,
        v_axis: DVec3::Z,
        color: [0.92, 0.44, 0.76, 0.95],
    },
];

/// Picks the closest gizmo handle hit by `ray` at `pivot_world` with `arm_len_mm`.
#[must_use]
pub fn pick_part_gizmo_handle(
    ray: &Ray3,
    pivot_world: DVec3,
    arm_len_mm: f64,
    mode: PartGizmoMode,
) -> Option<GizmoHandle> {
    let mut best: Option<(f64, GizmoHandle)> = None;
    let pick_tol = (arm_len_mm * 0.14).max(1.0);

    match mode {
        PartGizmoMode::Translate => {
            // 1. Check XY / XZ / YZ planar drag squares first (`[0.16..0.48] * arm_len`)
            let sq_min = arm_len_mm * 0.16;
            let sq_max = arm_len_mm * 0.48;
            for spec in &PLANAR_HANDLES {
                if let Some(hit) = ray_plane_intersection_min_cos(
                    ray,
                    pivot_world,
                    spec.normal,
                    PLANAR_GRAZING_COS_MIN,
                ) {
                    let rel = hit - pivot_world;
                    let u = rel.dot(spec.u_axis);
                    let v = rel.dot(spec.v_axis);
                    if u >= sq_min && u <= sq_max && v >= sq_min && v <= sq_max {
                        let score = (hit - ray.origin).length() * 0.001;
                        if best.is_none_or(|(b, _)| score < b) {
                            best = Some((score, spec.handle));
                        }
                    }
                }
            }
            // 2. Check X/Y/Z axis arrows
            for (handle, axis) in [
                (GizmoHandle::TranslateX, DVec3::X),
                (GizmoHandle::TranslateY, DVec3::Y),
                (GizmoHandle::TranslateZ, DVec3::Z),
            ] {
                if let Some((s, dist_to_line)) = closest_point_param_on_line(ray, pivot_world, axis)
                    && s >= arm_len_mm * 0.08
                    && s <= arm_len_mm * 1.18
                    && dist_to_line <= pick_tol
                {
                    let score = dist_to_line;
                    if best.is_none_or(|(b, _)| score < b) {
                        best = Some((score, handle));
                    }
                }
            }
        }
        PartGizmoMode::Rotate => {
            let radius = arm_len_mm * 0.85;
            let ring_tol = (arm_len_mm * 0.15).max(1.2);
            for (handle, normal) in [
                (GizmoHandle::RotateX, DVec3::X),
                (GizmoHandle::RotateY, DVec3::Y),
                (GizmoHandle::RotateZ, DVec3::Z),
            ] {
                if let Some(hit) = ray_plane_intersection(ray, pivot_world, normal) {
                    let r = (hit - pivot_world).length();
                    let err = (r - radius).abs();
                    if err <= ring_tol && best.is_none_or(|(b, _)| err < b) {
                        best = Some((err, handle));
                    }
                }
            }
        }
    }

    best.map(|(_, h)| h)
}

fn snap_value(val: f64, step: Option<f64>) -> f64 {
    match step {
        Some(s) if s.is_finite() && s > 1e-6 => (val / s).round() * s,
        _ => val,
    }
}

/// Evaluates the updated [`SetupModelTransform`] during an interactive 3D gizmo drag.
#[cfg(test)]
#[must_use]
pub fn evaluate_gizmo_drag(
    start_pose: SetupModelTransform,
    pivot_world: DVec3,
    handle: GizmoHandle,
    start_ray: &Ray3,
    cur_ray: &Ray3,
    snap_linear_mm: Option<f64>,
    snap_angle_deg: Option<f64>,
) -> SetupModelTransform {
    evaluate_gizmo_drag_with_delta(
        start_pose,
        pivot_world,
        handle,
        start_ray,
        cur_ray,
        snap_linear_mm,
        snap_angle_deg,
    )
    .0
}

/// Evaluates the updated [`SetupModelTransform`] and snapped rotation angle (`deg`, `0.0` for
/// translation handles) during an interactive 3D gizmo drag.
#[must_use]
pub fn evaluate_gizmo_drag_with_delta(
    start_pose: SetupModelTransform,
    pivot_world: DVec3,
    handle: GizmoHandle,
    start_ray: &Ray3,
    cur_ray: &Ray3,
    snap_linear_mm: Option<f64>,
    snap_angle_deg: Option<f64>,
) -> (SetupModelTransform, f64) {
    match handle {
        GizmoHandle::TranslateX | GizmoHandle::TranslateY | GizmoHandle::TranslateZ => {
            let axis = handle.axis_vec();
            let (Some((s0, _)), Some((s1, _)), Some(max_disp)) = (
                closest_point_param_on_line(start_ray, pivot_world, axis),
                closest_point_param_on_line(cur_ray, pivot_world, axis),
                max_drag_displacement_mm(pivot_world, start_ray, cur_ray),
            ) else {
                return (start_pose, 0.0);
            };
            let raw_delta = s1 - s0;
            if !raw_delta.is_finite() {
                return (start_pose, 0.0);
            }
            let clamped = raw_delta.clamp(-max_disp, max_disp);
            let delta = snap_value(clamped, snap_linear_mm).clamp(-max_disp, max_disp);
            let mut next = start_pose;
            let shift = axis * delta;
            next.translate_mm[0] += shift.x;
            next.translate_mm[1] += shift.y;
            next.translate_mm[2] += shift.z;
            (next, 0.0)
        }
        GizmoHandle::TranslateXY | GizmoHandle::TranslateXZ | GizmoHandle::TranslateYZ => {
            let Some(spec) = PLANAR_HANDLES.iter().find(|s| s.handle == handle) else {
                return (start_pose, 0.0);
            };
            let (Some(p0), Some(p1), Some(max_disp)) = (
                ray_plane_intersection_min_cos(
                    start_ray,
                    pivot_world,
                    spec.normal,
                    PLANAR_GRAZING_COS_MIN,
                ),
                ray_plane_intersection_min_cos(
                    cur_ray,
                    pivot_world,
                    spec.normal,
                    PLANAR_GRAZING_COS_MIN,
                ),
                max_drag_displacement_mm(pivot_world, start_ray, cur_ray),
            ) else {
                return (start_pose, 0.0);
            };
            let d = p1 - p0;
            if !d.is_finite() {
                return (start_pose, 0.0);
            }
            let d_len = d.length();
            let clamped_d = if d_len > max_disp {
                d * (max_disp / d_len)
            } else {
                d
            };
            let du = snap_value(clamped_d.dot(spec.u_axis), snap_linear_mm);
            let dv = snap_value(clamped_d.dot(spec.v_axis), snap_linear_mm);
            let mut shift = spec.u_axis * du + spec.v_axis * dv;
            let shift_len = shift.length();
            if shift_len > max_disp {
                shift *= max_disp / shift_len;
            }
            let mut next = start_pose;
            next.translate_mm[0] += shift.x;
            next.translate_mm[1] += shift.y;
            next.translate_mm[2] += shift.z;
            (next, 0.0)
        }
        GizmoHandle::RotateX | GizmoHandle::RotateY | GizmoHandle::RotateZ => {
            let axis = handle.axis_vec();
            let (Some(p0), Some(p1)) = (
                ray_plane_intersection(start_ray, pivot_world, axis),
                ray_plane_intersection(cur_ray, pivot_world, axis),
            ) else {
                return (start_pose, 0.0);
            };
            let v0 = (p0 - pivot_world).normalize_or_zero();
            let v1 = (p1 - pivot_world).normalize_or_zero();
            if v0.length_squared() < 1e-8 || v1.length_squared() < 1e-8 {
                return (start_pose, 0.0);
            }
            let sin_a = v0.cross(v1).dot(axis);
            let cos_a = v0.dot(v1).clamp(-1.0, 1.0);
            let raw_deg = sin_a.atan2(cos_a).to_degrees();
            let snapped_deg = snap_value(raw_deg, snap_angle_deg);
            match start_pose.rotated_axis_angle_deg(axis, snapped_deg, pivot_world) {
                Ok(next) => (next, snapped_deg),
                Err(_) => (start_pose, 0.0),
            }
        }
    }
}

/// Emits GPU edge and translucent triangle geometry for the 3D part transform gizmo.
pub(crate) fn emit_part_transform_gizmo_visuals(
    vis: &PartTransformGizmoVisual,
    camera: &CadCamera,
    overlay_tris: &mut Vec<OverlayVertexGpu>,
    edges: &mut Vec<EdgeInstanceGpu>,
) {
    let arm = gizmo_arm_length_mm(camera, vis.pivot_world);
    let p = vis.pivot_world;

    let color_for = |h: GizmoHandle, base: [f32; 4]| -> ([f32; 4], f32) {
        if vis.active == Some(h) {
            ([1.0, 0.92, 0.22, 1.0], 4.2)
        } else if vis.hovered == Some(h) {
            (
                [
                    (base[0] + 0.25).min(1.0),
                    (base[1] + 0.25).min(1.0),
                    (base[2] + 0.25).min(1.0),
                    1.0,
                ],
                3.8,
            )
        } else {
            (base, 2.8)
        }
    };

    match vis.mode {
        PartGizmoMode::Translate => {
            for (handle, axis, u_perp, v_perp, base_rgb) in [
                (
                    GizmoHandle::TranslateX,
                    DVec3::X,
                    DVec3::Y,
                    DVec3::Z,
                    [0.92, 0.26, 0.24, 1.0],
                ),
                (
                    GizmoHandle::TranslateY,
                    DVec3::Y,
                    DVec3::Z,
                    DVec3::X,
                    [0.24, 0.84, 0.36, 1.0],
                ),
                (
                    GizmoHandle::TranslateZ,
                    DVec3::Z,
                    DVec3::X,
                    DVec3::Y,
                    [0.26, 0.58, 0.96, 1.0],
                ),
            ] {
                let (col, width_px) = color_for(handle, base_rgb);
                let tip = p + axis * arm;
                edges.push(EdgeInstanceGpu {
                    p0_mm: dvec3_f32(p),
                    p1_mm: dvec3_f32(tip),
                    color: col,
                    width_px,
                });
                // Simple 4-sided pyramid arrowhead
                let head_base = p + axis * (arm * 0.80);
                let head_r = arm * 0.08;
                let ring = [
                    head_base + u_perp * head_r,
                    head_base + v_perp * head_r,
                    head_base - u_perp * head_r,
                    head_base - v_perp * head_r,
                ];
                let fill_col = [col[0], col[1], col[2], 0.90];
                for i in 0..4 {
                    let a = ring[i];
                    let b = ring[(i + 1) % 4];
                    overlay_tris.push(OverlayVertexGpu {
                        pos_mm: dvec3_f32(tip),
                        color: fill_col,
                    });
                    overlay_tris.push(OverlayVertexGpu {
                        pos_mm: dvec3_f32(a),
                        color: fill_col,
                    });
                    overlay_tris.push(OverlayVertexGpu {
                        pos_mm: dvec3_f32(b),
                        color: fill_col,
                    });
                }
            }

            // XY / XZ / YZ planar drag squares
            let s0 = arm * 0.18;
            let s1 = arm * 0.46;
            for spec in &PLANAR_HANDLES {
                let (pl_col, pl_width) = color_for(spec.handle, spec.color);
                let c00 = p + spec.u_axis * s0 + spec.v_axis * s0;
                let c10 = p + spec.u_axis * s1 + spec.v_axis * s0;
                let c11 = p + spec.u_axis * s1 + spec.v_axis * s1;
                let c01 = p + spec.u_axis * s0 + spec.v_axis * s1;
                let fill = [pl_col[0], pl_col[1], pl_col[2], 0.28];
                for tri in [[c00, c10, c11], [c00, c11, c01]] {
                    for v in tri {
                        overlay_tris.push(OverlayVertexGpu {
                            pos_mm: dvec3_f32(v),
                            color: fill,
                        });
                    }
                }
                for (a, b) in [(c00, c10), (c10, c11), (c11, c01), (c01, c00)] {
                    edges.push(EdgeInstanceGpu {
                        p0_mm: dvec3_f32(a),
                        p1_mm: dvec3_f32(b),
                        color: pl_col,
                        width_px: pl_width * 0.75,
                    });
                }
            }
        }
        PartGizmoMode::Rotate => {
            let radius = arm * 0.85;
            let segs = 48usize;
            for (handle, u_dir, v_dir, base_rgb) in [
                (
                    GizmoHandle::RotateX,
                    DVec3::Y,
                    DVec3::Z,
                    [0.92, 0.26, 0.24, 1.0],
                ),
                (
                    GizmoHandle::RotateY,
                    DVec3::Z,
                    DVec3::X,
                    [0.24, 0.84, 0.36, 1.0],
                ),
                (
                    GizmoHandle::RotateZ,
                    DVec3::X,
                    DVec3::Y,
                    [0.26, 0.58, 0.96, 1.0],
                ),
            ] {
                let (col, width_px) = color_for(handle, base_rgb);
                for i in 0..segs {
                    let a0 = (i as f64 / segs as f64) * std::f64::consts::TAU;
                    let a1 = ((i + 1) as f64 / segs as f64) * std::f64::consts::TAU;
                    let p0 = p + (u_dir * a0.cos() + v_dir * a0.sin()) * radius;
                    let p1 = p + (u_dir * a1.cos() + v_dir * a1.sin()) * radius;
                    edges.push(EdgeInstanceGpu {
                        p0_mm: dvec3_f32(p0),
                        p1_mm: dvec3_f32(p1),
                        color: col,
                        width_px,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gizmo_pick_and_translate_drag_snap_cleanly() {
        let pivot = DVec3::new(10.0, 20.0, 5.0);
        let arm = 30.0;
        let ray_x = Ray3 {
            origin: DVec3::new(25.0, 20.0, 100.0),
            dir: DVec3::NEG_Z,
        };
        assert_eq!(
            pick_part_gizmo_handle(&ray_x, pivot, arm, PartGizmoMode::Translate),
            Some(GizmoHandle::TranslateX)
        );
        let ray_x_end = Ray3 {
            origin: DVec3::new(37.4, 20.0, 100.0),
            dir: DVec3::NEG_Z,
        };
        let moved = evaluate_gizmo_drag(
            SetupModelTransform::IDENTITY,
            pivot,
            GizmoHandle::TranslateX,
            &ray_x,
            &ray_x_end,
            Some(1.0),
            None,
        );
        assert!((moved.translate_mm[0] - 12.0).abs() < 1e-9);
        assert!(moved.translate_mm[1].abs() < 1e-9);
    }

    #[test]
    fn gizmo_pick_xy_plane_and_rotate_z_ring() {
        let pivot = DVec3::ZERO;
        let arm = 40.0;
        let ray_xy = Ray3 {
            origin: DVec3::new(12.0, 12.0, 80.0),
            dir: DVec3::NEG_Z,
        };
        assert_eq!(
            pick_part_gizmo_handle(&ray_xy, pivot, arm, PartGizmoMode::Translate),
            Some(GizmoHandle::TranslateXY)
        );

        let r = arm * 0.85;
        let ray_rz0 = Ray3 {
            origin: DVec3::new(r, 0.0, 80.0),
            dir: DVec3::NEG_Z,
        };
        assert_eq!(
            pick_part_gizmo_handle(&ray_rz0, pivot, arm, PartGizmoMode::Rotate),
            Some(GizmoHandle::RotateZ)
        );
        let ray_rz1 = Ray3 {
            origin: DVec3::new(0.0, r, 80.0),
            dir: DVec3::NEG_Z,
        };
        let rotated = evaluate_gizmo_drag(
            SetupModelTransform::IDENTITY,
            pivot,
            GizmoHandle::RotateZ,
            &ray_rz0,
            &ray_rz1,
            None,
            Some(5.0),
        );
        assert!((rotated.rotate_deg[2] - 90.0).abs() < 1e-6);
    }

    #[test]
    fn gizmo_pick_and_drag_xz_and_yz_planar_handles() {
        let pivot = DVec3::ZERO;
        let arm = 40.0;
        // XZ planar handle sits at +X/+Z with Y = 0
        let ray_xz0 = Ray3 {
            origin: DVec3::new(12.0, -80.0, 12.0),
            dir: DVec3::Y,
        };
        assert_eq!(
            pick_part_gizmo_handle(&ray_xz0, pivot, arm, PartGizmoMode::Translate),
            Some(GizmoHandle::TranslateXZ)
        );
        let ray_xz1 = Ray3 {
            origin: DVec3::new(17.2, -80.0, 14.8),
            dir: DVec3::Y,
        };
        let moved_xz = evaluate_gizmo_drag(
            SetupModelTransform::IDENTITY,
            pivot,
            GizmoHandle::TranslateXZ,
            &ray_xz0,
            &ray_xz1,
            Some(1.0),
            None,
        );
        assert!((moved_xz.translate_mm[0] - 5.0).abs() < 1e-9);
        assert!(moved_xz.translate_mm[1].abs() < 1e-9);
        assert!((moved_xz.translate_mm[2] - 3.0).abs() < 1e-9);

        // YZ planar handle sits at +Y/+Z with X = 0
        let ray_yz0 = Ray3 {
            origin: DVec3::new(80.0, 12.0, 12.0),
            dir: DVec3::NEG_X,
        };
        assert_eq!(
            pick_part_gizmo_handle(&ray_yz0, pivot, arm, PartGizmoMode::Translate),
            Some(GizmoHandle::TranslateYZ)
        );
        let ray_yz1 = Ray3 {
            origin: DVec3::new(80.0, 16.4, 9.2),
            dir: DVec3::NEG_X,
        };
        let moved_yz = evaluate_gizmo_drag(
            SetupModelTransform::IDENTITY,
            pivot,
            GizmoHandle::TranslateYZ,
            &ray_yz0,
            &ray_yz1,
            Some(1.0),
            None,
        );
        assert!(moved_yz.translate_mm[0].abs() < 1e-9);
        assert!((moved_yz.translate_mm[1] - 4.0).abs() < 1e-9);
        assert!((moved_yz.translate_mm[2] - (-3.0)).abs() < 1e-9);
    }

    #[test]
    fn gizmo_pivot_modes_and_drag_delta_work() {
        let aabb = Aabb3::new(DVec3::new(10.0, 20.0, 4.0), DVec3::new(30.0, 40.0, 24.0));
        let pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [10.0, 20.0, 4.0]);

        assert_eq!(
            compute_gizmo_pivot_world(PartGizmoPivotMode::PartCenter, &aabb, &pose),
            DVec3::new(20.0, 30.0, 14.0)
        );
        assert_eq!(
            compute_gizmo_pivot_world(PartGizmoPivotMode::BottomCenter, &aabb, &pose),
            DVec3::new(20.0, 30.0, 4.0)
        );
        assert_eq!(
            compute_gizmo_pivot_world(PartGizmoPivotMode::WcsOrigin, &aabb, &pose),
            DVec3::ZERO
        );

        let mut state = PartTransformGizmoState {
            enabled: true,
            pivot_mode: PartGizmoPivotMode::BottomCenter,
            ..Default::default()
        };
        state.active_drag = Some(PartGizmoDrag {
            setup_idx: 0,
            part_key: PartKey::whole_model("p"),
            handle: GizmoHandle::TranslateXY,
            pivot_world: DVec3::new(20.0, 30.0, 4.0),
            start_pose: pose,
            start_ray: Ray3 {
                origin: DVec3::ZERO,
                dir: DVec3::NEG_Z,
            },
            current_pose: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [15.0, 18.0, 4.0]),
            drag_angle_deg: 0.0,
        });
        assert_eq!(
            state.active_drag_delta(),
            Some(GizmoDragDelta::Translate {
                handle: GizmoHandle::TranslateXY,
                delta_mm: [5.0, -2.0, 0.0],
                pivot_mode: PartGizmoPivotMode::BottomCenter,
            })
        );
    }

    #[test]
    fn gizmo_visuals_emit_all_three_planar_handles() {
        let cam = CadCamera::default();
        let vis = PartTransformGizmoVisual {
            pivot_world: DVec3::ZERO,
            mode: PartGizmoMode::Translate,
            pivot_mode: PartGizmoPivotMode::PartCenter,
            hovered: Some(GizmoHandle::TranslateXZ),
            active: None,
        };
        let mut tris = Vec::new();
        let mut edges = Vec::new();
        emit_part_transform_gizmo_visuals(&vis, &cam, &mut tris, &mut edges);
        // 3 arrows * 4 tris (12) + 3 planar quads * 2 tris (6) = 18 tris => 54 vertices
        assert_eq!(tris.len(), 54);
        // 3 arrow shafts + 3 planar quads * 4 edges = 15 edges
        assert_eq!(edges.len(), 15);
    }

    #[test]
    fn grazing_angle_planar_pick_returns_none_and_drag_does_not_teleport() {
        let pivot = DVec3::ZERO;
        let arm = 40.0;
        // Aim a ray at (12, 12, 0) (center of XY square) at a 1-degree grazing angle to XY plane.
        let target = DVec3::new(12.0, 12.0, 0.0);
        let grazing_dir = DVec3::new(1.0, 0.0, -0.015).normalize();
        assert!(grazing_dir.dot(DVec3::Z).abs() < PLANAR_GRAZING_COS_MIN);
        let grazing_ray_xy = Ray3 {
            origin: target - grazing_dir * 200.0,
            dir: grazing_dir,
        };
        assert_ne!(
            pick_part_gizmo_handle(&grazing_ray_xy, pivot, arm, PartGizmoMode::Translate),
            Some(GizmoHandle::TranslateXY),
            "grazing-angle ray must not pick XY planar handle"
        );

        // Same for XZ planar handle (normal = +Y) at 1-degree grazing angle.
        let xz_target = DVec3::new(12.0, 0.0, 12.0);
        let grazing_dir_xz = DVec3::new(1.0, 0.015, 0.0).normalize();
        let grazing_ray_xz = Ray3 {
            origin: xz_target - grazing_dir_xz * 200.0,
            dir: grazing_dir_xz,
        };
        assert_ne!(
            pick_part_gizmo_handle(&grazing_ray_xz, pivot, arm, PartGizmoMode::Translate),
            Some(GizmoHandle::TranslateXZ),
            "grazing-angle ray must not pick XZ planar handle"
        );

        // Dragging from a steep ray into a grazing ray preserves start_pose cleanly without NaN or teleport.
        let steep_start = Ray3 {
            origin: DVec3::new(12.0, 12.0, 100.0),
            dir: DVec3::NEG_Z,
        };
        let start_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [5.0, -3.0, 2.0]);
        let dragged = evaluate_gizmo_drag(
            start_pose,
            pivot,
            GizmoHandle::TranslateXY,
            &steep_start,
            &grazing_ray_xy,
            None,
            None,
        );
        assert_eq!(dragged, start_pose);
        assert!(dragged.translate_mm.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn extreme_perspective_axial_and_planar_drags_clamp_displacement() {
        let pivot = DVec3::ZERO;
        let start_pose = SetupModelTransform::IDENTITY;
        let cam_origin = DVec3::new(0.0, 0.0, 100.0);
        let max_disp = (pivot.distance(cam_origin) * 10.0).max(5_000.0);

        // 1. Planar drag where cur_ray barely clears PLANAR_GRAZING_COS_MIN (0.085) from 1000mm away
        //    would project ~11,700mm, exceeding max_disp = 10,000mm.
        let far_origin = DVec3::new(0.0, 0.0, 1_000.0);
        let far_max = (pivot.distance(far_origin) * 10.0).max(5_000.0);
        let start_ray = Ray3 {
            origin: far_origin,
            dir: DVec3::NEG_Z,
        };
        let shallow_cur = Ray3 {
            origin: far_origin,
            dir: DVec3::new(0.996, 0.0, -0.085).normalize(),
        };
        let moved_planar = evaluate_gizmo_drag(
            start_pose,
            pivot,
            GizmoHandle::TranslateXY,
            &start_ray,
            &shallow_cur,
            None,
            None,
        );
        let disp_planar = DVec3::from_array(moved_planar.translate_mm).length();
        assert!(
            disp_planar <= far_max + 1e-6 && disp_planar.is_finite(),
            "planar drag displacement {disp_planar} exceeded clamp {far_max}"
        );
        assert!(
            (disp_planar - far_max).abs() < 1e-3,
            "expected clamped displacement near {far_max}, got {disp_planar}"
        );

        // 2. Axial drag with nearly-parallel ray along +X from z=100mm -> clamped to max_disp (5,000mm).
        let start_x = Ray3 {
            origin: cam_origin,
            dir: DVec3::NEG_Z,
        };
        let extreme_x = Ray3 {
            origin: cam_origin,
            dir: DVec3::new(1.0, 0.0, -1e-4).normalize(),
        };
        let moved_axial = evaluate_gizmo_drag(
            start_pose,
            pivot,
            GizmoHandle::TranslateX,
            &start_x,
            &extreme_x,
            None,
            None,
        );
        assert!(moved_axial.translate_mm.iter().all(|v| v.is_finite()));
        assert!(
            moved_axial.translate_mm[0].abs() <= max_disp + 1e-6,
            "axial drag displacement {} exceeded clamp {max_disp}",
            moved_axial.translate_mm[0]
        );
    }
}
