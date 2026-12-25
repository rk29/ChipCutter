//! Exact `f64` B-Rep and mesh geometry measurement kernel (`chip-cad`).
//!
//! Derives measurements directly from exact `f64` [`CadDocument`] B-Rep curves/surfaces,
//! falling back to `f64`-promoted mesh vertices/planes only when no B-Rep target is hit
//! (per `AGENTS.md` §2).

use chip_math::{COINCIDENCE_TOL_MM, DVec3, DisplayUnit, RigidFrame3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    CadDocument, CurveKind, EdgeId, FaceId, PickTarget, SurfaceKind, TopologyGraph,
    expand_coaxial_hole_faces, picking::PickHit,
};

const PARALLEL_COS_TOL: f64 = 1.0 - 1e-7;
const PARALLEL_AXIS_COS_TOL: f64 = 0.9993908270190958; // cos(2 deg)
const HORIZONTAL_NORMAL_Z_TOL: f64 = 1.0 - 1e-4;

/// Exact `f64` geometric anchor snapped in active **Setup WCS** coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MeasureSnapTarget {
    BRepVertex {
        pos_wcs: DVec3,
    },
    BRepEdge {
        edge_id: EdgeId,
        midpoint_wcs: DVec3,
        length_mm: f64,
        arc_radius_mm: Option<f64>,
        arc_center_wcs: Option<DVec3>,
    },
    BRepPlanarFace {
        face_id: FaceId,
        point_wcs: DVec3,
        normal_wcs: DVec3,
        z_wcs: f64,
        area_mm2: f64,
    },
    BRepCylindricalFace {
        face_id: FaceId,
        axis_origin_wcs: DVec3,
        axis_dir_wcs: DVec3,
        diameter_mm: f64,
        depth_mm: f64,
        is_internal: bool,
        top_z_wcs: f64,
        bottom_z_wcs: f64,
    },
    SketchPoint {
        sketch_id: String,
        pos_wcs: DVec3,
    },
    SketchCircle {
        sketch_id: String,
        center_wcs: DVec3,
        diameter_mm: f64,
    },
    MeshPoint {
        pos_wcs: DVec3,
        normal_wcs: DVec3,
    },
}

impl MeasureSnapTarget {
    /// Canonical 3D anchor position in active Setup WCS millimeters.
    pub fn anchor_wcs(&self) -> DVec3 {
        match self {
            Self::BRepVertex { pos_wcs }
            | Self::SketchPoint { pos_wcs, .. }
            | Self::MeshPoint { pos_wcs, .. } => *pos_wcs,
            Self::BRepEdge {
                midpoint_wcs,
                arc_center_wcs,
                ..
            } => arc_center_wcs.unwrap_or(*midpoint_wcs),
            Self::BRepPlanarFace { point_wcs, .. } => *point_wcs,
            Self::BRepCylindricalFace {
                axis_origin_wcs, ..
            } => *axis_origin_wcs,
            Self::SketchCircle { center_wcs, .. } => *center_wcs,
        }
    }

    /// Plain-ASCII concise label suitable for `egui` badges and measurement cards.
    pub fn short_label(&self) -> String {
        match self {
            Self::BRepVertex { .. } => "Vertex".to_string(),
            Self::BRepEdge {
                edge_id,
                arc_radius_mm: Some(_),
                ..
            } => format!("Arc Edge #{}", edge_id.0),
            Self::BRepEdge { edge_id, .. } => format!("Edge #{}", edge_id.0),
            Self::BRepPlanarFace { face_id, .. } => format!("Planar Face #{}", face_id.0),
            Self::BRepCylindricalFace {
                face_id,
                is_internal: true,
                ..
            } => format!("Hole Face #{}", face_id.0),
            Self::BRepCylindricalFace {
                face_id,
                is_internal: false,
                ..
            } => format!("Cylinder Face #{}", face_id.0),
            Self::SketchPoint { .. } => "Sketch Point".to_string(),
            Self::SketchCircle { .. } => "Sketch Circle".to_string(),
            Self::MeshPoint { .. } => "Mesh Point".to_string(),
        }
    }

    /// Suggested WCS Z height if the user applies this anchor to an Operation's Bottom Z.
    pub fn suggested_bottom_z_wcs(&self) -> Option<f64> {
        let z = match self {
            Self::BRepPlanarFace { z_wcs, .. } => *z_wcs,
            Self::BRepCylindricalFace { bottom_z_wcs, .. } => *bottom_z_wcs,
            Self::BRepVertex { pos_wcs }
            | Self::SketchPoint { pos_wcs, .. }
            | Self::MeshPoint { pos_wcs, .. } => pos_wcs.z,
            Self::BRepEdge { midpoint_wcs, .. } => midpoint_wcs.z,
            Self::SketchCircle { center_wcs, .. } => center_wcs.z,
        };
        z.is_finite().then_some(z)
    }
}

/// Exact `f64` inspection or two-entity measurement result in active Setup WCS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MeasurementResult {
    SingleEntity {
        target: MeasureSnapTarget,
        anchor_wcs: DVec3,
        primary_value_mm: Option<f64>,
    },
    PointToPoint {
        p1_wcs: DVec3,
        p2_wcs: DVec3,
        distance_3d_mm: f64,
        delta_wcs: DVec3,
        distance_xy_mm: f64,
    },
    ParallelPlanes {
        p1_wcs: DVec3,
        p2_wcs: DVec3,
        leader_p1_wcs: DVec3,
        leader_p2_wcs: DVec3,
        normal_wcs: DVec3,
        perpendicular_gap_mm: f64,
        distance_3d_mm: f64,
        delta_z_wcs: f64,
        is_horizontal: bool,
    },
    AngledPlanes {
        p1_wcs: DVec3,
        p2_wcs: DVec3,
        normal1_wcs: DVec3,
        normal2_wcs: DVec3,
        acute_angle_deg: f64,
        supplementary_angle_deg: f64,
        intersection_dir_wcs: DVec3,
    },
    CylinderToCylinder {
        c1_wcs: DVec3,
        c2_wcs: DVec3,
        diameter1_mm: f64,
        diameter2_mm: f64,
        center_distance_3d_mm: f64,
        center_distance_xy_mm: f64,
        perpendicular_pitch_mm: Option<f64>,
        delta_wcs: DVec3,
        /// Minimum wall thickness between parallel bores/bosses (`perp_pitch - r1 - r2`),
        /// or radial wall `|r1 - r2|` when coaxial. `None` if axes are skewed.
        min_wall_thickness_mm: Option<f64>,
        parallel_axes: bool,
    },
    PointToPlane {
        point_wcs: DVec3,
        plane_point_wcs: DVec3,
        plane_normal_wcs: DVec3,
        projected_on_plane_wcs: DVec3,
        signed_distance_mm: f64,
        abs_distance_mm: f64,
        delta_z_wcs: f64,
    },
}

impl MeasurementResult {
    /// Returns the pair of WCS endpoints for rendering the 3D dimension leader line.
    pub fn leader_endpoints_wcs(&self) -> Option<(DVec3, DVec3)> {
        match self {
            Self::SingleEntity { .. } => None,
            Self::PointToPoint { p1_wcs, p2_wcs, .. }
            | Self::AngledPlanes { p1_wcs, p2_wcs, .. } => Some((*p1_wcs, *p2_wcs)),
            Self::ParallelPlanes {
                leader_p1_wcs,
                leader_p2_wcs,
                ..
            } => Some((*leader_p1_wcs, *leader_p2_wcs)),
            Self::CylinderToCylinder { c1_wcs, c2_wcs, .. } => Some((*c1_wcs, *c2_wcs)),
            Self::PointToPlane {
                point_wcs,
                projected_on_plane_wcs,
                ..
            } => Some((*point_wcs, *projected_on_plane_wcs)),
        }
    }

    /// Plain-ASCII single-line summary formatted in `unit` for clipboard Copy.
    pub fn format_copy_text(&self, unit: DisplayUnit) -> String {
        match self {
            Self::SingleEntity { target, .. } => match target {
                MeasureSnapTarget::BRepVertex { pos_wcs }
                | MeasureSnapTarget::SketchPoint { pos_wcs, .. }
                | MeasureSnapTarget::MeshPoint { pos_wcs, .. } => format!(
                    "{}: X={} Y={} Z={}",
                    target.short_label(),
                    unit.format_length(pos_wcs.x),
                    unit.format_length(pos_wcs.y),
                    unit.format_length(pos_wcs.z),
                ),
                MeasureSnapTarget::BRepEdge {
                    length_mm,
                    arc_radius_mm: Some(r),
                    ..
                } => format!(
                    "{}: R={} Dia={} Len={}",
                    target.short_label(),
                    unit.format_length(*r),
                    unit.format_length(2.0 * *r),
                    unit.format_length(*length_mm),
                ),
                MeasureSnapTarget::BRepEdge { length_mm, .. } => {
                    format!(
                        "{}: Len={}",
                        target.short_label(),
                        unit.format_length(*length_mm)
                    )
                }
                MeasureSnapTarget::BRepPlanarFace {
                    z_wcs, area_mm2, ..
                } => format!(
                    "{}: Z={} Area={:.3} mm^2",
                    target.short_label(),
                    unit.format_length(*z_wcs),
                    area_mm2,
                ),
                MeasureSnapTarget::BRepCylindricalFace {
                    diameter_mm,
                    depth_mm,
                    top_z_wcs,
                    bottom_z_wcs,
                    ..
                } => format!(
                    "{}: Dia={} R={} Depth={} Z=[{}, {}]",
                    target.short_label(),
                    unit.format_length(*diameter_mm),
                    unit.format_length(0.5 * *diameter_mm),
                    unit.format_length(*depth_mm),
                    unit.format_length(*bottom_z_wcs),
                    unit.format_length(*top_z_wcs),
                ),
                MeasureSnapTarget::SketchCircle {
                    center_wcs,
                    diameter_mm,
                    ..
                } => format!(
                    "Sketch Circle: Dia={} R={} Center=({}, {}, {})",
                    unit.format_length(*diameter_mm),
                    unit.format_length(0.5 * *diameter_mm),
                    unit.format_length(center_wcs.x),
                    unit.format_length(center_wcs.y),
                    unit.format_length(center_wcs.z),
                ),
            },
            Self::PointToPoint {
                distance_3d_mm,
                delta_wcs,
                distance_xy_mm,
                ..
            } => format!(
                "Dist={} XY={} dX={} dY={} dZ={}",
                unit.format_length(*distance_3d_mm),
                unit.format_length(*distance_xy_mm),
                unit.format_length(delta_wcs.x),
                unit.format_length(delta_wcs.y),
                unit.format_length(delta_wcs.z),
            ),
            Self::ParallelPlanes {
                perpendicular_gap_mm,
                delta_z_wcs,
                distance_3d_mm,
                ..
            } => format!(
                "Gap={} dZ={} Dist3D={}",
                unit.format_length(*perpendicular_gap_mm),
                unit.format_length(*delta_z_wcs),
                unit.format_length(*distance_3d_mm),
            ),
            Self::AngledPlanes {
                acute_angle_deg,
                supplementary_angle_deg,
                ..
            } => format!(
                "Angle={:.3} deg (supp {:.3} deg)",
                acute_angle_deg, supplementary_angle_deg,
            ),
            Self::CylinderToCylinder {
                diameter1_mm,
                diameter2_mm,
                center_distance_3d_mm,
                center_distance_xy_mm,
                min_wall_thickness_mm,
                ..
            } => {
                let wall = min_wall_thickness_mm
                    .map(|w| format!(" Wall={}", unit.format_length(w)))
                    .unwrap_or_default();
                format!(
                    "PitchXY={} Pitch3D={} Dia1={} Dia2={}{}",
                    unit.format_length(*center_distance_xy_mm),
                    unit.format_length(*center_distance_3d_mm),
                    unit.format_length(*diameter1_mm),
                    unit.format_length(*diameter2_mm),
                    wall,
                )
            }
            Self::PointToPlane {
                abs_distance_mm,
                signed_distance_mm,
                delta_z_wcs,
                ..
            } => format!(
                "PerpDist={} Signed={} dZ={}",
                unit.format_length(*abs_distance_mm),
                unit.format_length(*signed_distance_mm),
                unit.format_length(*delta_z_wcs),
            ),
        }
    }
}

/// Inspects a single snapped geometric entity in exact `f64` Setup WCS.
pub fn measure_single(target: &MeasureSnapTarget) -> MeasurementResult {
    let primary_value_mm = match target {
        MeasureSnapTarget::BRepVertex { .. }
        | MeasureSnapTarget::SketchPoint { .. }
        | MeasureSnapTarget::MeshPoint { .. } => None,
        MeasureSnapTarget::BRepEdge {
            length_mm,
            arc_radius_mm,
            ..
        } => Some(arc_radius_mm.unwrap_or(*length_mm)),
        MeasureSnapTarget::BRepPlanarFace { z_wcs, .. } => Some(*z_wcs),
        MeasureSnapTarget::BRepCylindricalFace { diameter_mm, .. }
        | MeasureSnapTarget::SketchCircle { diameter_mm, .. } => Some(*diameter_mm),
    };
    MeasurementResult::SingleEntity {
        target: target.clone(),
        anchor_wcs: target.anchor_wcs(),
        primary_value_mm,
    }
}

/// Computes the exact `f64` geometric measurement between two snapped entities in active Setup WCS.
pub fn measure_pair(first: &MeasureSnapTarget, second: &MeasureSnapTarget) -> MeasurementResult {
    // 1. Plane-to-Plane (Parallel gap vs Angled dihedral)
    if let (
        MeasureSnapTarget::BRepPlanarFace {
            point_wcs: p1,
            normal_wcs: n1_raw,
            ..
        },
        MeasureSnapTarget::BRepPlanarFace {
            point_wcs: p2,
            normal_wcs: n2_raw,
            ..
        },
    ) = (first, second)
    {
        let n1 = safe_unit(*n1_raw, DVec3::Z);
        let n2 = safe_unit(*n2_raw, DVec3::Z);
        let cos_raw = n1.dot(n2).clamp(-1.0, 1.0);
        let abs_cos = cos_raw.abs();
        if abs_cos >= PARALLEL_COS_TOL {
            let signed_gap = (*p2 - *p1).dot(n1);
            let perpendicular_gap_mm = signed_gap.abs();
            let leader_p1_wcs = *p1;
            let leader_p2_wcs = *p1 + n1 * signed_gap;
            return MeasurementResult::ParallelPlanes {
                p1_wcs: *p1,
                p2_wcs: *p2,
                leader_p1_wcs,
                leader_p2_wcs,
                normal_wcs: n1,
                perpendicular_gap_mm,
                distance_3d_mm: (*p2 - *p1).length(),
                delta_z_wcs: p2.z - p1.z,
                is_horizontal: n1.z.abs() >= HORIZONTAL_NORMAL_Z_TOL,
            };
        }
        let acute_angle_deg = abs_cos.acos().to_degrees();
        let supplementary_angle_deg = 180.0 - acute_angle_deg;
        let intersection_dir_wcs = n1.cross(n2).normalize_or_zero();
        return MeasurementResult::AngledPlanes {
            p1_wcs: *p1,
            p2_wcs: *p2,
            normal1_wcs: n1,
            normal2_wcs: n2,
            acute_angle_deg,
            supplementary_angle_deg,
            intersection_dir_wcs,
        };
    }

    // 2. Cylinder/Circle-to-Cylinder/Circle (center pitch + min wall thickness)
    if let (Some((c1, a1, d1)), Some((c2, a2, d2))) =
        (extract_cylinder_like(first), extract_cylinder_like(second))
    {
        let u1 = safe_unit(a1, DVec3::Z);
        let u2 = safe_unit(a2, DVec3::Z);
        let delta = c2 - c1;
        let center_distance_3d_mm = delta.length();
        let center_distance_xy_mm = (delta.x * delta.x + delta.y * delta.y).sqrt();
        let parallel_axes = u1.dot(u2).abs() >= PARALLEL_AXIS_COS_TOL;
        let (perpendicular_pitch_mm, min_wall_thickness_mm) = if parallel_axes {
            let perp = delta - u1 * delta.dot(u1);
            let perp_dist = perp.length();
            let r1 = 0.5 * d1;
            let r2 = 0.5 * d2;
            let wall = if perp_dist <= COINCIDENCE_TOL_MM {
                (r1 - r2).abs()
            } else {
                perp_dist - r1 - r2
            };
            (Some(perp_dist), Some(wall))
        } else {
            (None, None)
        };
        return MeasurementResult::CylinderToCylinder {
            c1_wcs: c1,
            c2_wcs: c2,
            diameter1_mm: d1,
            diameter2_mm: d2,
            center_distance_3d_mm,
            center_distance_xy_mm,
            perpendicular_pitch_mm,
            delta_wcs: delta,
            min_wall_thickness_mm,
            parallel_axes,
        };
    }

    // 3. Point-to-Plane (either ordering)
    if let MeasureSnapTarget::BRepPlanarFace {
        point_wcs: plane_pt,
        normal_wcs: plane_n_raw,
        ..
    } = first
    {
        return measure_point_to_plane(second.anchor_wcs(), *plane_pt, *plane_n_raw);
    }
    if let MeasureSnapTarget::BRepPlanarFace {
        point_wcs: plane_pt,
        normal_wcs: plane_n_raw,
        ..
    } = second
    {
        return measure_point_to_plane(first.anchor_wcs(), *plane_pt, *plane_n_raw);
    }

    // 4. General Point-to-Point
    let p1_wcs = first.anchor_wcs();
    let p2_wcs = second.anchor_wcs();
    let delta_wcs = p2_wcs - p1_wcs;
    let distance_3d_mm = delta_wcs.length();
    let distance_xy_mm = (delta_wcs.x * delta_wcs.x + delta_wcs.y * delta_wcs.y).sqrt();
    MeasurementResult::PointToPoint {
        p1_wcs,
        p2_wcs,
        distance_3d_mm,
        delta_wcs,
        distance_xy_mm,
    }
}

fn measure_point_to_plane(
    point_wcs: DVec3,
    plane_point_wcs: DVec3,
    plane_normal_raw: DVec3,
) -> MeasurementResult {
    let n = safe_unit(plane_normal_raw, DVec3::Z);
    let signed_distance_mm = (point_wcs - plane_point_wcs).dot(n);
    let projected_on_plane_wcs = point_wcs - n * signed_distance_mm;
    MeasurementResult::PointToPlane {
        point_wcs,
        plane_point_wcs,
        plane_normal_wcs: n,
        projected_on_plane_wcs,
        signed_distance_mm,
        abs_distance_mm: signed_distance_mm.abs(),
        delta_z_wcs: point_wcs.z - plane_point_wcs.z,
    }
}

fn extract_cylinder_like(target: &MeasureSnapTarget) -> Option<(DVec3, DVec3, f64)> {
    match target {
        MeasureSnapTarget::BRepCylindricalFace {
            axis_origin_wcs,
            axis_dir_wcs,
            diameter_mm,
            ..
        } => Some((*axis_origin_wcs, *axis_dir_wcs, *diameter_mm)),
        MeasureSnapTarget::SketchCircle {
            center_wcs,
            diameter_mm,
            ..
        } => Some((*center_wcs, DVec3::Z, *diameter_mm)),
        MeasureSnapTarget::BRepEdge {
            arc_radius_mm: Some(r),
            arc_center_wcs: Some(c),
            ..
        } => Some((*c, DVec3::Z, 2.0 * *r)),
        _ => None,
    }
}

/// Converts a B-Rep viewport [`PickHit`] into an exact `f64` [`MeasureSnapTarget`] in active
/// Setup WCS coordinates, snapping to exact B-Rep vertices within `snap_radius_mm` when close.
pub fn snap_brep_pick_to_measure_target(
    doc: &CadDocument,
    topo: &TopologyGraph,
    setup_frame: &RigidFrame3,
    hit: &PickHit,
    snap_radius_mm: f64,
) -> Option<MeasureSnapTarget> {
    let snap_r = snap_radius_mm.max(0.0);
    match &hit.target {
        PickTarget::Edge(edge_id)
        | PickTarget::Loop {
            seed_edge: edge_id, ..
        } => snap_brep_edge_to_measure_target(doc, setup_frame, *edge_id, hit.point_mm, snap_r),
        PickTarget::Face(face_id) => {
            snap_brep_face_to_measure_target(doc, topo, setup_frame, *face_id, hit.point_mm, snap_r)
        }
    }
}

/// Builds an exact [`MeasureSnapTarget`] for a B-Rep edge (snapping to endpoints if within `snap_radius_mm`).
pub fn snap_brep_edge_to_measure_target(
    doc: &CadDocument,
    setup_frame: &RigidFrame3,
    edge_id: EdgeId,
    hit_point_world: DVec3,
    snap_radius_mm: f64,
) -> Option<MeasureSnapTarget> {
    let edge = doc.edge(edge_id)?;
    match edge.curve {
        CurveKind::Line { start_mm, end_mm } => {
            if snap_radius_mm > 0.0 {
                let ds = hit_point_world.distance(start_mm);
                let de = hit_point_world.distance(end_mm);
                if ds <= snap_radius_mm && ds <= de {
                    return Some(MeasureSnapTarget::BRepVertex {
                        pos_wcs: setup_frame.world_to_local_point(start_mm),
                    });
                }
                if de <= snap_radius_mm {
                    return Some(MeasureSnapTarget::BRepVertex {
                        pos_wcs: setup_frame.world_to_local_point(end_mm),
                    });
                }
            }
            let mid_world = 0.5 * (start_mm + end_mm);
            Some(MeasureSnapTarget::BRepEdge {
                edge_id,
                midpoint_wcs: setup_frame.world_to_local_point(mid_world),
                length_mm: start_mm.distance(end_mm),
                arc_radius_mm: None,
                arc_center_wcs: None,
            })
        }
        CurveKind::CircleArc {
            center_mm,
            radius_mm,
            start_mm,
            end_mm,
            is_full_circle,
            ..
        } => {
            if !is_full_circle && snap_radius_mm > 0.0 {
                let ds = hit_point_world.distance(start_mm);
                let de = hit_point_world.distance(end_mm);
                if ds <= snap_radius_mm && ds <= de {
                    return Some(MeasureSnapTarget::BRepVertex {
                        pos_wcs: setup_frame.world_to_local_point(start_mm),
                    });
                }
                if de <= snap_radius_mm {
                    return Some(MeasureSnapTarget::BRepVertex {
                        pos_wcs: setup_frame.world_to_local_point(end_mm),
                    });
                }
            }
            let mid_world = edge_polyline_midpoint(doc, edge_id).unwrap_or(center_mm);
            Some(MeasureSnapTarget::BRepEdge {
                edge_id,
                midpoint_wcs: setup_frame.world_to_local_point(mid_world),
                length_mm: edge.length_mm,
                arc_radius_mm: Some(radius_mm),
                arc_center_wcs: Some(setup_frame.world_to_local_point(center_mm)),
            })
        }
        CurveKind::EllipseArc | CurveKind::OtherNurbs => {
            let mid_world =
                edge_polyline_midpoint(doc, edge_id).unwrap_or(edge.signature.centroid_mm);
            Some(MeasureSnapTarget::BRepEdge {
                edge_id,
                midpoint_wcs: setup_frame.world_to_local_point(mid_world),
                length_mm: edge.length_mm,
                arc_radius_mm: None,
                arc_center_wcs: None,
            })
        }
    }
}

/// Builds an exact [`MeasureSnapTarget`] for a B-Rep face (planar or cylindrical), optionally
/// snapping to a nearby topological vertex within `snap_radius_mm`.
pub fn snap_brep_face_to_measure_target(
    doc: &CadDocument,
    topo: &TopologyGraph,
    setup_frame: &RigidFrame3,
    face_id: FaceId,
    hit_point_world: DVec3,
    snap_radius_mm: f64,
) -> Option<MeasureSnapTarget> {
    let face = doc.face(face_id)?;

    // Vertex snap check on the picked face's boundary loops
    if snap_radius_mm > 0.0
        && let Some(v_world) =
            nearest_face_vertex(doc, topo, face_id, hit_point_world, snap_radius_mm)
    {
        return Some(MeasureSnapTarget::BRepVertex {
            pos_wcs: setup_frame.world_to_local_point(v_world),
        });
    }

    match face.surface {
        SurfaceKind::Plane { origin_mm, normal } => {
            let n_world = safe_unit(normal, setup_frame.z_axis);
            // Project pick point onto the exact analytic plane (never rely on tessellation Z!)
            let exact_pt_world =
                hit_point_world - n_world * (hit_point_world - origin_mm).dot(n_world);
            let point_wcs = setup_frame.world_to_local_point(exact_pt_world);
            let normal_wcs = safe_unit(setup_frame.world_to_local_dir(n_world), DVec3::Z);
            Some(MeasureSnapTarget::BRepPlanarFace {
                face_id,
                point_wcs,
                normal_wcs,
                z_wcs: point_wcs.z,
                area_mm2: face.area_mm2,
            })
        }
        SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            radius_mm,
            is_internal,
        } => {
            let mut axis_world = safe_unit(axis_dir, setup_frame.z_axis);
            if axis_world.dot(setup_frame.z_axis) < 0.0 {
                axis_world = -axis_world;
            }
            let group = if is_internal {
                expand_coaxial_hole_faces(doc, face_id)
            } else {
                vec![face_id]
            };

            let (min_ax, max_ax, min_z_wcs, max_z_wcs) =
                cylinder_group_axial_extents(doc, &group, axis_world, setup_frame);
            let depth_mm = if max_ax.is_finite() && min_ax.is_finite() {
                (max_ax - min_ax).max(0.0)
            } else {
                0.0
            };
            // Place canonical axis anchor at the upper rim along `axis_world` so coaxial/same-plane
            // holes measure exact center-to-center pitch in both 2D XY and 3D!
            let anchor_world = if max_ax.is_finite() {
                axis_origin_mm + axis_world * (max_ax - axis_origin_mm.dot(axis_world))
            } else {
                axis_origin_mm
            };
            let axis_origin_wcs = setup_frame.world_to_local_point(anchor_world);
            let axis_dir_wcs = safe_unit(setup_frame.world_to_local_dir(axis_world), DVec3::Z);
            let top_z_wcs = if max_z_wcs.is_finite() {
                max_z_wcs
            } else {
                axis_origin_wcs.z
            };
            let bottom_z_wcs = if min_z_wcs.is_finite() {
                min_z_wcs
            } else {
                axis_origin_wcs.z - depth_mm
            };

            Some(MeasureSnapTarget::BRepCylindricalFace {
                face_id,
                axis_origin_wcs,
                axis_dir_wcs,
                diameter_mm: 2.0 * radius_mm,
                depth_mm,
                is_internal,
                top_z_wcs,
                bottom_z_wcs,
            })
        }
        SurfaceKind::Cone { .. } | SurfaceKind::Torus { .. } | SurfaceKind::OtherNurbs => {
            let normal_wcs = safe_unit(
                setup_frame.world_to_local_dir(face.signature.normal_or_axis),
                DVec3::Z,
            );
            Some(MeasureSnapTarget::MeshPoint {
                pos_wcs: setup_frame.world_to_local_point(hit_point_world),
                normal_wcs,
            })
        }
    }
}

/// Promotes a triangle-mesh ray hit (`STL`/`OBJ`/`3MF`) to a `MeasureSnapTarget::MeshPoint` in Setup WCS.
pub fn snap_mesh_hit_to_measure_target(
    point_world: DVec3,
    normal_world: DVec3,
    setup_frame: &RigidFrame3,
) -> MeasureSnapTarget {
    MeasureSnapTarget::MeshPoint {
        pos_wcs: setup_frame.world_to_local_point(point_world),
        normal_wcs: safe_unit(setup_frame.world_to_local_dir(normal_world), DVec3::Z),
    }
}

fn edge_polyline_midpoint(doc: &CadDocument, edge_id: EdgeId) -> Option<DVec3> {
    let ep = doc
        .render_mesh
        .edge_polylines
        .iter()
        .find(|p| p.edge_id == edge_id)?;
    let n = ep.points_mm.len();
    if n == 0 {
        return None;
    }
    if n == 1 {
        return Some(ep.points_mm[0]);
    }
    let total_len: f64 = ep.points_mm.windows(2).map(|w| w[0].distance(w[1])).sum();
    if total_len <= 1e-12 {
        return Some(ep.points_mm[n / 2]);
    }
    let half = 0.5 * total_len;
    let mut accum = 0.0;
    for w in ep.points_mm.windows(2) {
        let seg = w[0].distance(w[1]);
        if accum + seg >= half && seg > 1e-12 {
            let t = ((half - accum) / seg).clamp(0.0, 1.0);
            return Some(w[0].lerp(w[1], t));
        }
        accum += seg;
    }
    ep.points_mm.last().copied()
}

fn nearest_face_vertex(
    doc: &CadDocument,
    topo: &TopologyGraph,
    face_id: FaceId,
    hit_world: DVec3,
    snap_radius_mm: f64,
) -> Option<DVec3> {
    let face = doc.face(face_id)?;
    let mut best: Option<(f64, DVec3)> = None;
    let loop_ids = face
        .outer_loop
        .into_iter()
        .chain(face.inner_loops.iter().copied());
    for lid in loop_ids {
        let Some(lp) = doc.brep_loop(lid) else {
            continue;
        };
        for u in &lp.edges {
            if let Some(ep) = topo.endpoint_info(u.edge_id)
                && !ep.is_closed
            {
                for v in [ep.start_pos_mm, ep.end_pos_mm] {
                    let d = hit_world.distance(v);
                    if d <= snap_radius_mm && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, v));
                    }
                }
            }
        }
    }
    best.map(|(_, v)| v)
}

fn cylinder_group_axial_extents(
    doc: &CadDocument,
    group: &[FaceId],
    axis_world: DVec3,
    setup_frame: &RigidFrame3,
) -> (f64, f64, f64, f64) {
    let mut min_ax = f64::INFINITY;
    let mut max_ax = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;

    for &fid in group {
        let Some(face) = doc.face(fid) else {
            continue;
        };
        let loop_ids = face
            .outer_loop
            .into_iter()
            .chain(face.inner_loops.iter().copied());
        for lid in loop_ids {
            let Some(lp) = doc.brep_loop(lid) else {
                continue;
            };
            for u in &lp.edges {
                let Some(edge) = doc.edge(u.edge_id) else {
                    continue;
                };
                match edge.curve {
                    CurveKind::Line { start_mm, end_mm } => {
                        for p in [start_mm, end_mm] {
                            let ax = p.dot(axis_world);
                            min_ax = min_ax.min(ax);
                            max_ax = max_ax.max(ax);
                            let z = setup_frame.world_to_local_point(p).z;
                            min_z = min_z.min(z);
                            max_z = max_z.max(z);
                        }
                    }
                    CurveKind::CircleArc {
                        center_mm,
                        start_mm,
                        end_mm,
                        ..
                    } => {
                        for p in [center_mm, start_mm, end_mm] {
                            let ax = p.dot(axis_world);
                            min_ax = min_ax.min(ax);
                            max_ax = max_ax.max(ax);
                            let z = setup_frame.world_to_local_point(p).z;
                            min_z = min_z.min(z);
                            max_z = max_z.max(z);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if !min_ax.is_finite() || !max_ax.is_finite() {
        for tri in &doc.render_mesh.pick_triangles {
            if group.contains(&tri.face_id) {
                for p in [tri.v0_mm, tri.v1_mm, tri.v2_mm] {
                    let ax = p.dot(axis_world);
                    min_ax = min_ax.min(ax);
                    max_ax = max_ax.max(ax);
                    let z = setup_frame.world_to_local_point(p).z;
                    min_z = min_z.min(z);
                    max_z = max_z.max(z);
                }
            }
        }
    }

    (min_ax, max_ax, min_z, max_z)
}

/// Typed target specification for single-entity or two-entity CAD measurement queries
/// (`ProjectQuery::MeasureCad`, CLI `measure`, MCP `measure`, and GUI Measure mode).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CadMeasureTargetSpec {
    /// Any B-Rep face by `FaceId` (planar, cylindrical, conical, toroidal, or NURBS).
    Face { face_id: u32 },
    /// Explicitly require a planar B-Rep face by `FaceId`.
    PlanarFace { face_id: u32 },
    /// Explicitly require a cylindrical B-Rep face (hole/boss) by `FaceId`.
    CylindricalFace { face_id: u32 },
    /// Any B-Rep linear, circular, or freeform edge by `EdgeId`.
    Edge { edge_id: u32 },
    /// Welded B-Rep vertex by index inside [`TopologyGraph::vertices_mm`].
    Vertex { vertex_idx: usize },
    /// Sketch entity by sketch ID and 0-based entity index (resolved in `chip-project`).
    SketchEntity {
        sketch_id: String,
        entity_idx: usize,
    },
    /// Explicit 2D/3D sketch point already expressed in Setup WCS.
    SketchPoint {
        sketch_id: String,
        point_wcs: [f64; 3],
    },
    /// Explicit sketch circle already expressed in Setup WCS.
    SketchCircle {
        sketch_id: String,
        center_wcs: [f64; 3],
        diameter_mm: f64,
    },
    /// Triangle-mesh surface point in CAD world space (transformed into Setup WCS).
    MeshPoint {
        point_world: [f64; 3],
        normal_world: [f64; 3],
    },
    /// Direct 3D point already in Setup WCS coordinates.
    PointWcs { point_wcs: [f64; 3] },
}

/// Errors produced while resolving a [`CadMeasureTargetSpec`] against a [`CadDocument`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CadMeasureResolveError {
    #[error("CAD face #{face_id} not found")]
    FaceNotFound { face_id: u32 },
    #[error("CAD face #{face_id} is not planar")]
    FaceNotPlanar { face_id: u32 },
    #[error("CAD face #{face_id} is not cylindrical")]
    FaceNotCylindrical { face_id: u32 },
    #[error("CAD edge #{edge_id} not found")]
    EdgeNotFound { edge_id: u32 },
    #[error("CAD vertex #{vertex_idx} out of range (model has {vertex_count} welded vertices)")]
    VertexNotFound {
        vertex_idx: usize,
        vertex_count: usize,
    },
    #[error("sketch entity target must be resolved through ProjectSession::query")]
    UnresolvedSketchTarget { sketch_id: String },
    #[error("measurement target coordinates must be finite")]
    NonFiniteCoordinates,
}

/// Unified serializable CAD single-entity or pair measurement report (Part A1 + Tool B6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CadMeasurementReport {
    pub target_a: MeasureSnapTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_b: Option<MeasureSnapTarget>,
    pub result: MeasurementResult,
    pub anchor_a_wcs: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_b_wcs: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_value_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_3d_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_xy_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_wcs: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perpendicular_gap_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acute_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplementary_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_wall_thickness_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_bottom_z_wcs: Option<f64>,
    pub summary_mm: String,
}

/// Resolves a [`CadMeasureTargetSpec`] against `doc`, `topo`, and `setup_frame` into an exact
/// `f64` [`MeasureSnapTarget`] in Setup WCS.
pub fn resolve_cad_measure_target(
    doc: &CadDocument,
    topo: &TopologyGraph,
    setup_frame: &RigidFrame3,
    spec: &CadMeasureTargetSpec,
) -> Result<MeasureSnapTarget, CadMeasureResolveError> {
    match spec {
        CadMeasureTargetSpec::Face { face_id } => {
            let fid = FaceId(*face_id);
            let face = doc
                .face(fid)
                .ok_or(CadMeasureResolveError::FaceNotFound { face_id: *face_id })?;
            let hit_world = match face.surface {
                SurfaceKind::Plane { origin_mm, .. } => origin_mm,
                _ => face.signature.centroid_mm,
            };
            snap_brep_face_to_measure_target(doc, topo, setup_frame, fid, hit_world, 0.0)
                .ok_or(CadMeasureResolveError::FaceNotFound { face_id: *face_id })
        }
        CadMeasureTargetSpec::PlanarFace { face_id } => {
            let fid = FaceId(*face_id);
            let face = doc
                .face(fid)
                .ok_or(CadMeasureResolveError::FaceNotFound { face_id: *face_id })?;
            let SurfaceKind::Plane { origin_mm, .. } = face.surface else {
                return Err(CadMeasureResolveError::FaceNotPlanar { face_id: *face_id });
            };
            snap_brep_face_to_measure_target(doc, topo, setup_frame, fid, origin_mm, 0.0)
                .ok_or(CadMeasureResolveError::FaceNotFound { face_id: *face_id })
        }
        CadMeasureTargetSpec::CylindricalFace { face_id } => {
            let fid = FaceId(*face_id);
            let face = doc
                .face(fid)
                .ok_or(CadMeasureResolveError::FaceNotFound { face_id: *face_id })?;
            if !matches!(face.surface, SurfaceKind::Cylinder { .. }) {
                return Err(CadMeasureResolveError::FaceNotCylindrical { face_id: *face_id });
            }
            snap_brep_face_to_measure_target(
                doc,
                topo,
                setup_frame,
                fid,
                face.signature.centroid_mm,
                0.0,
            )
            .ok_or(CadMeasureResolveError::FaceNotFound { face_id: *face_id })
        }
        CadMeasureTargetSpec::Edge { edge_id } => {
            let eid = EdgeId(*edge_id);
            let edge = doc
                .edge(eid)
                .ok_or(CadMeasureResolveError::EdgeNotFound { edge_id: *edge_id })?;
            snap_brep_edge_to_measure_target(doc, setup_frame, eid, edge.signature.centroid_mm, 0.0)
                .ok_or(CadMeasureResolveError::EdgeNotFound { edge_id: *edge_id })
        }
        CadMeasureTargetSpec::Vertex { vertex_idx } => {
            let Some(&v_world) = topo.vertices_mm.get(*vertex_idx) else {
                return Err(CadMeasureResolveError::VertexNotFound {
                    vertex_idx: *vertex_idx,
                    vertex_count: topo.vertices_mm.len(),
                });
            };
            Ok(MeasureSnapTarget::BRepVertex {
                pos_wcs: setup_frame.world_to_local_point(v_world),
            })
        }
        CadMeasureTargetSpec::SketchEntity { sketch_id, .. } => {
            Err(CadMeasureResolveError::UnresolvedSketchTarget {
                sketch_id: sketch_id.clone(),
            })
        }
        CadMeasureTargetSpec::SketchPoint {
            sketch_id,
            point_wcs,
        } => {
            let p = DVec3::from_array(*point_wcs);
            if !p.is_finite() {
                return Err(CadMeasureResolveError::NonFiniteCoordinates);
            }
            Ok(MeasureSnapTarget::SketchPoint {
                sketch_id: sketch_id.clone(),
                pos_wcs: p,
            })
        }
        CadMeasureTargetSpec::SketchCircle {
            sketch_id,
            center_wcs,
            diameter_mm,
        } => {
            let c = DVec3::from_array(*center_wcs);
            if !c.is_finite() || !diameter_mm.is_finite() || *diameter_mm <= 0.0 {
                return Err(CadMeasureResolveError::NonFiniteCoordinates);
            }
            Ok(MeasureSnapTarget::SketchCircle {
                sketch_id: sketch_id.clone(),
                center_wcs: c,
                diameter_mm: *diameter_mm,
            })
        }
        CadMeasureTargetSpec::MeshPoint {
            point_world,
            normal_world,
        } => {
            let p = DVec3::from_array(*point_world);
            let n = DVec3::from_array(*normal_world);
            if !p.is_finite() || !n.is_finite() {
                return Err(CadMeasureResolveError::NonFiniteCoordinates);
            }
            Ok(snap_mesh_hit_to_measure_target(p, n, setup_frame))
        }
        CadMeasureTargetSpec::PointWcs { point_wcs } => {
            let p = DVec3::from_array(*point_wcs);
            if !p.is_finite() {
                return Err(CadMeasureResolveError::NonFiniteCoordinates);
            }
            Ok(MeasureSnapTarget::BRepVertex { pos_wcs: p })
        }
    }
}

/// Builds a unified [`CadMeasurementReport`] from one or two resolved [`MeasureSnapTarget`]s.
pub fn build_cad_measurement_report(
    target_a: MeasureSnapTarget,
    target_b: Option<MeasureSnapTarget>,
) -> CadMeasurementReport {
    let result = match &target_b {
        Some(tb) => measure_pair(&target_a, tb),
        None => measure_single(&target_a),
    };
    let anchor_a = target_a.anchor_wcs();
    let anchor_b = target_b.as_ref().map(MeasureSnapTarget::anchor_wcs);
    let suggested_bottom_z_wcs = target_b
        .as_ref()
        .and_then(MeasureSnapTarget::suggested_bottom_z_wcs)
        .or_else(|| target_a.suggested_bottom_z_wcs());
    let summary_mm = result.format_copy_text(DisplayUnit::Millimeter);

    let mut primary_value_mm = None;
    let mut distance_3d_mm = None;
    let mut distance_xy_mm = None;
    let mut delta_wcs = None;
    let mut perpendicular_gap_mm = None;
    let mut acute_angle_deg = None;
    let mut supplementary_angle_deg = None;
    let mut min_wall_thickness_mm = None;

    match &result {
        MeasurementResult::SingleEntity {
            primary_value_mm: pv,
            ..
        } => {
            primary_value_mm = *pv;
        }
        MeasurementResult::PointToPoint {
            distance_3d_mm: d3,
            delta_wcs: d,
            distance_xy_mm: dxy,
            ..
        } => {
            distance_3d_mm = Some(*d3);
            distance_xy_mm = Some(*dxy);
            delta_wcs = Some([d.x, d.y, d.z]);
            primary_value_mm = Some(*d3);
        }
        MeasurementResult::ParallelPlanes {
            p1_wcs,
            p2_wcs,
            perpendicular_gap_mm: gap,
            distance_3d_mm: d3,
            ..
        } => {
            let d = *p2_wcs - *p1_wcs;
            distance_3d_mm = Some(*d3);
            distance_xy_mm = Some(d.x.hypot(d.y));
            delta_wcs = Some([d.x, d.y, d.z]);
            perpendicular_gap_mm = Some(*gap);
            primary_value_mm = Some(*gap);
        }
        MeasurementResult::AngledPlanes {
            acute_angle_deg: ac,
            supplementary_angle_deg: sup,
            ..
        } => {
            acute_angle_deg = Some(*ac);
            supplementary_angle_deg = Some(*sup);
        }
        MeasurementResult::CylinderToCylinder {
            center_distance_3d_mm,
            center_distance_xy_mm,
            perpendicular_pitch_mm,
            delta_wcs: d,
            min_wall_thickness_mm: wall,
            ..
        } => {
            distance_3d_mm = Some(*center_distance_3d_mm);
            distance_xy_mm = Some(*center_distance_xy_mm);
            delta_wcs = Some([d.x, d.y, d.z]);
            perpendicular_gap_mm = *perpendicular_pitch_mm;
            min_wall_thickness_mm = *wall;
            primary_value_mm = Some(*center_distance_xy_mm);
        }
        MeasurementResult::PointToPlane {
            point_wcs,
            plane_point_wcs,
            abs_distance_mm,
            ..
        } => {
            let d = *point_wcs - *plane_point_wcs;
            distance_3d_mm = Some(d.length());
            distance_xy_mm = Some(d.x.hypot(d.y));
            delta_wcs = Some([d.x, d.y, d.z]);
            perpendicular_gap_mm = Some(*abs_distance_mm);
            primary_value_mm = Some(*abs_distance_mm);
        }
    }

    CadMeasurementReport {
        target_a,
        target_b,
        result,
        anchor_a_wcs: [anchor_a.x, anchor_a.y, anchor_a.z],
        anchor_b_wcs: anchor_b.map(|b| [b.x, b.y, b.z]),
        primary_value_mm,
        distance_3d_mm,
        distance_xy_mm,
        delta_wcs,
        perpendicular_gap_mm,
        acute_angle_deg,
        supplementary_angle_deg,
        min_wall_thickness_mm,
        suggested_bottom_z_wcs,
        summary_mm,
    }
}

#[inline]
fn safe_unit(v: DVec3, fallback: DVec3) -> DVec3 {
    let n = v.normalize_or_zero();
    if n.length_squared() > 0.5 {
        n
    } else {
        fallback
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_fixtures::sample_multi_feature_bracket_step;
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, RigidFrame3, approx_eq};

    use super::*;
    use crate::{CadKernel, MonstertruckKernel, find_same_diameter_holes};

    #[test]
    fn exact_f64_brep_bracket_measures_same_diameter_hole_depths() {
        let step = sample_multi_feature_bracket_step(false).unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let topo = TopologyGraph::build(&doc);
        let frame = RigidFrame3::from_z_and_x_hint(
            doc.aabb_mm.min,
            DVec3::Z,
            Some(DVec3::X),
            false,
            false,
            0,
        )
        .unwrap();

        // Same-diameter hole discovery (`find_same_diameter_holes`) + exact `depth_mm`
        let r3_seed = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Cylinder {
                        radius_mm,
                        is_internal: true,
                        ..
                    } if approx_eq(radius_mm, 3.0, 1e-3)
                )
            })
            .unwrap()
            .id;

        let hole_faces = find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3);
        let mut unique_holes = Vec::new();
        for fid in hole_faces {
            let t = snap_brep_face_to_measure_target(
                &doc,
                &topo,
                &frame,
                fid,
                doc.face(fid).unwrap().signature.centroid_mm,
                0.0,
            )
            .unwrap();
            let c = t.anchor_wcs();
            if !unique_holes
                .iter()
                .any(|u: &MeasureSnapTarget| u.anchor_wcs().distance(c) < 0.1)
            {
                unique_holes.push(t);
            }
        }
        assert_eq!(unique_holes.len(), 4);

        match measure_single(&unique_holes[0]) {
            MeasurementResult::SingleEntity {
                target:
                    MeasureSnapTarget::BRepCylindricalFace {
                        diameter_mm,
                        depth_mm,
                        ..
                    },
                ..
            } => {
                assert!(
                    (diameter_mm - 6.0).abs() < 1e-6,
                    "expected exact 6.0 mm hole diameter, got {diameter_mm}"
                );
                assert!(
                    (depth_mm - 20.0).abs() < 1e-4,
                    "expected 20.0 mm through-hole depth, got {depth_mm}"
                );
            }
            other => panic!("expected SingleEntity cylindrical hole, got {other:?}"),
        }
    }

    #[test]
    fn exact_point_to_plane_signed_distance_measurement() {
        let horiz = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(1),
            point_wcs: DVec3::new(10.0, 10.0, 20.0),
            normal_wcs: DVec3::Z,
            z_wcs: 20.0,
            area_mm2: 100.0,
        };
        let vtx = MeasureSnapTarget::BRepVertex {
            pos_wcs: DVec3::new(10.0, 10.0, 12.5),
        };
        match measure_pair(&vtx, &horiz) {
            MeasurementResult::PointToPlane {
                signed_distance_mm,
                abs_distance_mm,
                ..
            } => {
                assert!((signed_distance_mm + 7.5).abs() < 1e-9);
                assert!((abs_distance_mm - 7.5).abs() < 1e-9);
            }
            other => panic!("expected PointToPlane, got {other:?}"),
        }
    }

    #[test]
    fn resolves_single_and_pair_specs_for_face_edge_vertex_and_rejects_unknown_ids() {
        let step = sample_multi_feature_bracket_step(false).unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let topo = TopologyGraph::build(&doc);
        let frame = RigidFrame3::IDENTITY;

        let planar_fid = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
            .unwrap()
            .id
            .0;
        let line_eid = doc
            .edges
            .iter()
            .find(|e| matches!(e.curve, CurveKind::Line { .. }))
            .unwrap()
            .id
            .0;
        let arc_eid = doc
            .edges
            .iter()
            .find(|e| matches!(e.curve, CurveKind::CircleArc { .. }))
            .unwrap()
            .id
            .0;

        let f_snap = resolve_cad_measure_target(
            &doc,
            &topo,
            &frame,
            &CadMeasureTargetSpec::PlanarFace {
                face_id: planar_fid,
            },
        )
        .unwrap();
        assert!(matches!(f_snap, MeasureSnapTarget::BRepPlanarFace { .. }));

        let l_snap = resolve_cad_measure_target(
            &doc,
            &topo,
            &frame,
            &CadMeasureTargetSpec::Edge { edge_id: line_eid },
        )
        .unwrap();
        assert!(matches!(
            l_snap,
            MeasureSnapTarget::BRepEdge {
                arc_radius_mm: None,
                ..
            }
        ));

        let a_snap = resolve_cad_measure_target(
            &doc,
            &topo,
            &frame,
            &CadMeasureTargetSpec::Edge { edge_id: arc_eid },
        )
        .unwrap();
        assert!(matches!(
            a_snap,
            MeasureSnapTarget::BRepEdge {
                arc_radius_mm: Some(_),
                ..
            }
        ));

        let v0 = resolve_cad_measure_target(
            &doc,
            &topo,
            &frame,
            &CadMeasureTargetSpec::Vertex { vertex_idx: 0 },
        )
        .unwrap();
        let v1 = resolve_cad_measure_target(
            &doc,
            &topo,
            &frame,
            &CadMeasureTargetSpec::Vertex { vertex_idx: 1 },
        )
        .unwrap();
        let pair = build_cad_measurement_report(v0, Some(v1));
        assert!(pair.distance_3d_mm.unwrap() >= 0.0);
        assert!(pair.delta_wcs.is_some());

        assert!(matches!(
            resolve_cad_measure_target(
                &doc,
                &topo,
                &frame,
                &CadMeasureTargetSpec::Face { face_id: 999_999 }
            ),
            Err(CadMeasureResolveError::FaceNotFound { face_id: 999_999 })
        ));
        assert!(matches!(
            resolve_cad_measure_target(
                &doc,
                &topo,
                &frame,
                &CadMeasureTargetSpec::Edge { edge_id: 999_999 }
            ),
            Err(CadMeasureResolveError::EdgeNotFound { edge_id: 999_999 })
        ));
        assert!(matches!(
            resolve_cad_measure_target(
                &doc,
                &topo,
                &frame,
                &CadMeasureTargetSpec::Vertex {
                    vertex_idx: 999_999
                }
            ),
            Err(CadMeasureResolveError::VertexNotFound { .. })
        ));
    }
}
