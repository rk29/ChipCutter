//! Interactive 3D Translate / Rotate gizmo for per-part Setup placement (`p42-m3`).
//!
//! Renders camera-scaled X (red), Y (green), Z (blue) translation arrows, an XY planar drag
//! square, and X/Y/Z rotation rings anchored at the selected part's posed centroid. Supports
//! pure-`f64` raycast handle picking, linear/angular snapping, and zero-clone transient drag
//! preview (a single atomic Undo snapshot is recorded on drag release).

use chip_cad::PartKey;
use chip_cam::SetupModelTransform;
use chip_math::{DVec3, Ray3};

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

/// Interactive handle on the 3D part transform gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoHandle {
    TranslateX,
    TranslateY,
    TranslateZ,
    TranslateXY,
    RotateX,
    RotateY,
    RotateZ,
}

impl GizmoHandle {
    pub const fn axis_vec(self) -> DVec3 {
        match self {
            Self::TranslateX | Self::RotateX => DVec3::X,
            Self::TranslateY | Self::RotateY => DVec3::Y,
            Self::TranslateZ | Self::RotateZ | Self::TranslateXY => DVec3::Z,
        }
    }

    pub const fn is_rotation(self) -> bool {
        matches!(self, Self::RotateX | Self::RotateY | Self::RotateZ)
    }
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
}

/// Persistent UI/controller state for the interactive 3D part transform gizmo.
#[derive(Debug, Clone)]
pub struct PartTransformGizmoState {
    pub enabled: bool,
    pub mode: PartGizmoMode,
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
}

/// Render descriptor passed to [`crate::viewport::ViewportRenderer`] via [`crate::viewport::HighlightState`].
#[derive(Debug, Clone, PartialEq)]
pub struct PartTransformGizmoVisual {
    pub pivot_world: DVec3,
    pub mode: PartGizmoMode,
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

/// Intersects `ray` with the plane `(plane_origin, plane_normal)`.
fn ray_plane_intersection(ray: &Ray3, plane_origin: DVec3, plane_normal: DVec3) -> Option<DVec3> {
    let denom = ray.dir.dot(plane_normal);
    if denom.abs() < 1e-8 {
        return None;
    }
    let t = (plane_origin - ray.origin).dot(plane_normal) / denom;
    if t <= 0.0 || !t.is_finite() {
        return None;
    }
    Some(ray.origin + ray.dir * t)
}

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
            // 1. Check XY planar drag square first (`[0.18..0.46] * arm_len` in +X/+Y)
            let sq_min = arm_len_mm * 0.16;
            let sq_max = arm_len_mm * 0.48;
            if let Some(hit) = ray_plane_intersection(ray, pivot_world, DVec3::Z) {
                let rel = hit - pivot_world;
                if rel.x >= sq_min && rel.x <= sq_max && rel.y >= sq_min && rel.y <= sq_max {
                    let dist = (hit - ray.origin).length();
                    best = Some((dist * 0.001, GizmoHandle::TranslateXY));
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
    match handle {
        GizmoHandle::TranslateX | GizmoHandle::TranslateY | GizmoHandle::TranslateZ => {
            let axis = handle.axis_vec();
            let (Some((s0, _)), Some((s1, _))) = (
                closest_point_param_on_line(start_ray, pivot_world, axis),
                closest_point_param_on_line(cur_ray, pivot_world, axis),
            ) else {
                return start_pose;
            };
            let delta = snap_value(s1 - s0, snap_linear_mm);
            let mut next = start_pose;
            let shift = axis * delta;
            next.translate_mm[0] += shift.x;
            next.translate_mm[1] += shift.y;
            next.translate_mm[2] += shift.z;
            next
        }
        GizmoHandle::TranslateXY => {
            let (Some(p0), Some(p1)) = (
                ray_plane_intersection(start_ray, pivot_world, DVec3::Z),
                ray_plane_intersection(cur_ray, pivot_world, DVec3::Z),
            ) else {
                return start_pose;
            };
            let dx = snap_value(p1.x - p0.x, snap_linear_mm);
            let dy = snap_value(p1.y - p0.y, snap_linear_mm);
            let mut next = start_pose;
            next.translate_mm[0] += dx;
            next.translate_mm[1] += dy;
            next
        }
        GizmoHandle::RotateX | GizmoHandle::RotateY | GizmoHandle::RotateZ => {
            let axis = handle.axis_vec();
            let (Some(p0), Some(p1)) = (
                ray_plane_intersection(start_ray, pivot_world, axis),
                ray_plane_intersection(cur_ray, pivot_world, axis),
            ) else {
                return start_pose;
            };
            let v0 = (p0 - pivot_world).normalize_or_zero();
            let v1 = (p1 - pivot_world).normalize_or_zero();
            if v0.length_squared() < 1e-8 || v1.length_squared() < 1e-8 {
                return start_pose;
            }
            let sin_a = v0.cross(v1).dot(axis);
            let cos_a = v0.dot(v1).clamp(-1.0, 1.0);
            let raw_deg = sin_a.atan2(cos_a).to_degrees();
            let snapped_deg = snap_value(raw_deg, snap_angle_deg);
            start_pose
                .rotated_axis_angle_deg(axis, snapped_deg, pivot_world)
                .unwrap_or(start_pose)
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

            // XY planar drag square
            let (xy_col, xy_width) = color_for(GizmoHandle::TranslateXY, [0.95, 0.78, 0.22, 0.95]);
            let s0 = arm * 0.18;
            let s1 = arm * 0.46;
            let c00 = p + DVec3::new(s0, s0, 0.0);
            let c10 = p + DVec3::new(s1, s0, 0.0);
            let c11 = p + DVec3::new(s1, s1, 0.0);
            let c01 = p + DVec3::new(s0, s1, 0.0);
            let fill = [xy_col[0], xy_col[1], xy_col[2], 0.28];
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
                    color: xy_col,
                    width_px: xy_width * 0.75,
                });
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
}
