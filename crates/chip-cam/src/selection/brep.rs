use std::collections::{HashMap, HashSet};

use chip_cad::{
    BRepFace, BodyId, CadDocument, CurveKind, EdgeId, FaceId, LoopId, OrientedEdgeUse, PartKey,
    SelectionBinding, SurfaceKind, group_coaxial_holes,
};
use chip_geom2d::{PocketRegion2D, simplify_rdp_2d};
use chip_math::{Aabb3, ArcPolyline2D, ArcSegment2D, DVec2, DVec3, RigidFrame3};

use crate::{
    setup::ResolvedSetup,
    surface3d::{SurfaceMesh3D, project_surface_z_slab_xy},
    wcs::CamError,
};

use super::{ChainDirectionArrow3D, ExtractedFeature25D, build_chain_arrow};

pub(super) struct BRepExtractAccum<'a> {
    pub(super) doc: &'a CadDocument,
    pub(super) setup: &'a ResolvedSetup,
    pub(super) stock_top_z: f64,
    pub(super) model_top_z: f64,
    pub(super) wcs_origin_proj: f64,
    pub(super) features: &'a mut Vec<ExtractedFeature25D>,
    pub(super) highlight_faces: &'a mut Vec<FaceId>,
    pub(super) highlight_edges: &'a mut Vec<EdgeId>,
    pub(super) direction_arrows: &'a mut Vec<ChainDirectionArrow3D>,
    pub(super) top_candidates: &'a mut Vec<f64>,
    pub(super) bottom_candidates: &'a mut Vec<f64>,
    pub(super) raw_hole_faces: &'a mut Vec<FaceId>,
    pub(super) primary_hole_diameter_mm: &'a mut Option<f64>,
}

pub(super) fn extract_planar_face(
    acc: &mut BRepExtractAccum<'_>,
    binding: &SelectionBinding,
) -> Result<(), CamError> {
    let fids = acc.doc.resolve_face_bindings_all(binding);
    if fids.is_empty() {
        return Err(CamError::MissingSelectedEntity {
            index: binding.last_index,
        });
    }
    for fid in fids {
        extract_single_planar_face(acc, fid, binding.last_index)?;
    }
    Ok(())
}

fn extract_single_planar_face(
    acc: &mut BRepExtractAccum<'_>,
    fid: FaceId,
    binding_index: u32,
) -> Result<(), CamError> {
    let doc = acc.doc;
    let setup = acc.setup;
    let stock_top_z = acc.stock_top_z;
    let wcs_origin_proj = acc.wcs_origin_proj;
    let highlight_faces = &mut *acc.highlight_faces;
    let top_candidates = &mut *acc.top_candidates;
    let bottom_candidates = &mut *acc.bottom_candidates;
    let features = &mut *acc.features;
    let face = doc.face(fid).ok_or(CamError::MissingSelectedEntity {
        index: binding_index,
    })?;

    // Check horizontal planar face first; otherwise check modeled angled chamfer face!
    let horizontal_plane = match face.surface {
        SurfaceKind::Plane { origin_mm, normal } => {
            let n_wcs = setup.frame.world_to_local_dir(normal.normalize_or_zero());
            if n_wcs.z.abs() >= 0.999 {
                Some(origin_mm)
            } else {
                None
            }
        }
        _ => None,
    };

    if let Some(origin_mm) = horizontal_plane {
        let face_z_wcs = setup.frame.world_to_local_point(origin_mm).z;
        let cls = classify_planar_face_loops(doc, fid, setup.frame.z_axis);
        let mut outer_edge_ids = Vec::new();
        let (outer_boundary_wcs, open_outer_segments) = match face.outer_loop {
            Some(lid) => {
                if let Some(lp) = doc.brep_loop(lid) {
                    outer_edge_ids.extend(lp.edges.iter().map(|u| u.edge_id));
                }
                let (p, flags, _, _) = project_loop_to_wcs_xy_with_open_flags(
                    doc,
                    &setup.frame,
                    lid,
                    Some(&cls.open_outer_edges),
                )?;
                (p, flags)
            }
            None => (ArcPolyline2D::default(), Vec::new()),
        };
        let mut inner_islands_wcs = Vec::with_capacity(face.inner_loops.len());
        let mut raised_islands_wcs = Vec::new();
        for &ilid in &face.inner_loops {
            let poly = project_loop_to_wcs_xy(doc, &setup.frame, ilid)?.0;
            if cls.raised_inner_loops.contains(&ilid) {
                raised_islands_wcs.push(poly.clone());
            }
            inner_islands_wcs.push(poly);
        }

        // Pocket Top Z inference: highest adjacent wall top Z in WCS (or Stock Top if open)
        let inferred_top = highest_adjacent_wall_top(doc, fid, setup.frame.z_axis)
            .map(|world_proj| world_proj - wcs_origin_proj)
            .unwrap_or(stock_top_z);

        let adjacent_lower_floor_z_wcs = if outer_edge_ids.is_empty() {
            None
        } else {
            highest_adjacent_lower_floor_proj(
                doc,
                &outer_edge_ids,
                face_z_wcs + wcs_origin_proj,
                setup.frame.z_axis,
            )
            .map(|p| p - wcs_origin_proj)
        };

        if !highlight_faces.contains(&fid) {
            highlight_faces.push(fid);
        }
        top_candidates.push(inferred_top);
        bottom_candidates.push(face_z_wcs);
        features.push(ExtractedFeature25D::PlanarFace {
            source_face_id: Some(fid),
            outer_boundary_wcs,
            open_outer_segments,
            inner_islands_wcs,
            raised_islands_wcs,
            face_z_wcs,
            inferred_top_z_wcs: inferred_top,
            adjacent_lower_floor_z_wcs,
            area_mm2: face.area_mm2,
        });
    } else if let Some(strip) = extract_modeled_chamfer_strip(doc, fid, setup.frame.z_axis) {
        let top_z_wcs = strip.top_proj_mm - wcs_origin_proj;
        let bottom_z_wcs = strip.bottom_proj_mm - wcs_origin_proj;
        let upper_closed = is_oriented_uses_closed(doc, &strip.upper_edges);
        let lower_closed = is_oriented_uses_closed(doc, &strip.lower_edges);
        let upper_polyline_wcs = if strip.upper_edges.is_empty() {
            ArcPolyline2D::default()
        } else {
            project_oriented_edges_to_wcs_xy(doc, &setup.frame, &strip.upper_edges, upper_closed)?.0
        };
        let lower_polyline_wcs = if strip.lower_edges.is_empty() {
            ArcPolyline2D::default()
        } else {
            project_oriented_edges_to_wcs_xy(doc, &setup.frame, &strip.lower_edges, lower_closed)?.0
        };
        let mut edge_ids = Vec::new();
        for u in strip.upper_edges.iter().chain(strip.lower_edges.iter()) {
            if !edge_ids.contains(&u.edge_id) {
                edge_ids.push(u.edge_id);
            }
        }
        let outward_normal_xy_wcs = match face.surface {
            SurfaceKind::Plane { normal, .. } => {
                let n_wcs = setup.frame.world_to_local_dir(normal.normalize_or_zero());
                let xy = DVec2::new(n_wcs.x, n_wcs.y).normalize_or_zero();
                if xy.length_squared() > 1e-12 {
                    Some(xy)
                } else {
                    None
                }
            }
            _ => None,
        };
        let adjacent_lower_floor_z_wcs = if edge_ids.is_empty() {
            None
        } else {
            highest_adjacent_lower_floor_proj(
                doc,
                &edge_ids,
                top_z_wcs + wcs_origin_proj,
                setup.frame.z_axis,
            )
            .map(|p| p - wcs_origin_proj)
        };
        if !highlight_faces.contains(&fid) {
            highlight_faces.push(fid);
        }
        top_candidates.push(top_z_wcs);
        bottom_candidates.push(bottom_z_wcs);
        features.push(ExtractedFeature25D::ModeledChamfer {
            source_face_id: Some(fid),
            upper_polyline_wcs,
            lower_polyline_wcs,
            radial_width_mm: strip.radial_width_mm,
            axial_drop_mm: strip.axial_drop_mm,
            bevel_half_angle_rad: strip.bevel_half_angle_rad,
            top_z_wcs,
            bottom_z_wcs,
            outward_normal_xy_wcs,
            adjacent_lower_floor_z_wcs,
            edge_ids,
        });
    } else {
        let cos_z = match face.surface {
            SurfaceKind::Plane { normal, .. } => setup
                .frame
                .world_to_local_dir(normal.normalize_or_zero())
                .z
                .abs(),
            _ => 0.0,
        };
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: fid.0,
            cos_z,
        });
    }

    Ok(())
}

pub(super) fn extract_closed_loop(
    acc: &mut BRepExtractAccum<'_>,
    binding: &SelectionBinding,
    reverse: bool,
    side_flip: bool,
) -> Result<(), CamError> {
    let lids = acc.doc.resolve_loop_bindings_all(binding);
    if lids.is_empty() {
        return Err(CamError::MissingSelectedEntity {
            index: binding.last_index,
        });
    }
    for lid in lids {
        extract_single_closed_loop(acc, lid, binding.last_index, reverse, side_flip)?;
    }
    Ok(())
}

fn extract_single_closed_loop(
    acc: &mut BRepExtractAccum<'_>,
    lid: LoopId,
    binding_index: u32,
    reverse: bool,
    side_flip: bool,
) -> Result<(), CamError> {
    let doc = acc.doc;
    let setup = acc.setup;
    let stock_top_z = acc.stock_top_z;
    let model_top_z = acc.model_top_z;
    let wcs_origin_proj = acc.wcs_origin_proj;
    let highlight_edges = &mut *acc.highlight_edges;
    let direction_arrows = &mut *acc.direction_arrows;
    let top_candidates = &mut *acc.top_candidates;
    let bottom_candidates = &mut *acc.bottom_candidates;
    let features = &mut *acc.features;
    let reverse = &reverse;
    let side_flip = &side_flip;
    let lp = doc.brep_loop(lid).ok_or(CamError::MissingSelectedEntity {
        index: binding_index,
    })?;
    let mut source_edge_ids = Vec::with_capacity(lp.edges.len());
    for u in &lp.edges {
        source_edge_ids.push(u.edge_id);
        if !highlight_edges.contains(&u.edge_id) {
            highlight_edges.push(u.edge_id);
        }
    }
    let (mut poly, min_z, max_z) = project_loop_to_wcs_xy(doc, &setup.frame, lid)?;
    // Normalize closed loop winding relative to solid material in WCS XY before applying `reverse`:
    // - Outer face loops and raised boss base loops wind CW (`want_ccw = false`) so `LeftClimb`
    //   offsets outward into open air (Climb Milling around the exterior).
    // - Internal pocket/hole cutout loops wind CCW (`want_ccw = true`) so `LeftClimb`
    //   offsets inward into the cutout!
    if poly.closed && poly.signed_area().abs() > 1e-6 {
        let want_ccw = if lp.is_outer {
            false
        } else {
            let cls = classify_planar_face_loops(doc, lp.face_id, setup.frame.z_axis);
            !cls.raised_inner_loops.contains(&lid)
        };
        poly = poly.ensure_orientation(want_ccw);
    }
    if *reverse {
        poly = poly.reverse();
    }
    if let Some(arrow) = build_chain_arrow(&poly, 0.5 * (min_z + max_z), *side_flip, &setup.frame) {
        direction_arrows.push(arrow);
    }

    let adjacent_lower_floor_z_wcs = if source_edge_ids.is_empty() {
        None
    } else {
        highest_adjacent_lower_floor_proj(
            doc,
            &source_edge_ids,
            max_z + wcs_origin_proj,
            setup.frame.z_axis,
        )
        .map(|p| p - wcs_origin_proj)
    };

    let top_z = if min_z < model_top_z - 1e-4 {
        model_top_z
    } else {
        stock_top_z
    };
    top_candidates.push(top_z);
    bottom_candidates.push(min_z);
    features.push(ExtractedFeature25D::Contour {
        polyline_wcs: poly,
        min_z_wcs: min_z,
        max_z_wcs: max_z,
        reverse: *reverse,
        side_flip: *side_flip,
        source_edge_ids,
        adjacent_lower_floor_z_wcs,
    });

    Ok(())
}

pub(super) fn extract_open_chain(
    acc: &mut BRepExtractAccum<'_>,
    start_edge: &SelectionBinding,
    resolved_edges: &[OrientedEdgeUse],
    reverse: bool,
    side_flip: bool,
) -> Result<(), CamError> {
    let doc = acc.doc;
    let setup = acc.setup;
    let stock_top_z = acc.stock_top_z;
    let model_top_z = acc.model_top_z;
    let wcs_origin_proj = acc.wcs_origin_proj;
    let highlight_edges = &mut *acc.highlight_edges;
    let direction_arrows = &mut *acc.direction_arrows;
    let top_candidates = &mut *acc.top_candidates;
    let bottom_candidates = &mut *acc.bottom_candidates;
    let features = &mut *acc.features;
    let reverse = &reverse;
    let side_flip = &side_flip;
    if resolved_edges.is_empty() {
        return Err(CamError::MissingSelectedEntity {
            index: start_edge.last_index,
        });
    }
    let mapped_edges = doc
        .resolve_open_chain_edges(start_edge, resolved_edges)
        .ok_or(CamError::MissingSelectedEntity {
            index: start_edge.last_index,
        })?;
    let mut source_edge_ids = Vec::with_capacity(mapped_edges.len());
    for u in &mapped_edges {
        source_edge_ids.push(u.edge_id);
        if !highlight_edges.contains(&u.edge_id) {
            highlight_edges.push(u.edge_id);
        }
    }
    let (mut poly, min_z, max_z) =
        project_oriented_edges_to_wcs_xy(doc, &setup.frame, &mapped_edges, false)?;
    if *reverse {
        poly = poly.reverse();
    }
    if let Some(arrow) = build_chain_arrow(&poly, 0.5 * (min_z + max_z), *side_flip, &setup.frame) {
        direction_arrows.push(arrow);
    }

    let adjacent_lower_floor_z_wcs = if source_edge_ids.is_empty() {
        None
    } else {
        highest_adjacent_lower_floor_proj(
            doc,
            &source_edge_ids,
            max_z + wcs_origin_proj,
            setup.frame.z_axis,
        )
        .map(|p| p - wcs_origin_proj)
    };

    let top_z = if min_z < model_top_z - 1e-4 {
        model_top_z
    } else {
        stock_top_z
    };
    top_candidates.push(top_z);
    bottom_candidates.push(min_z);
    features.push(ExtractedFeature25D::Contour {
        polyline_wcs: poly,
        min_z_wcs: min_z,
        max_z_wcs: max_z,
        reverse: *reverse,
        side_flip: *side_flip,
        source_edge_ids,
        adjacent_lower_floor_z_wcs,
    });

    Ok(())
}

pub(super) fn collect_cylindrical_hole(
    acc: &mut BRepExtractAccum<'_>,
    binding: &SelectionBinding,
) -> Result<(), CamError> {
    let doc = acc.doc;
    let setup = acc.setup;
    let raw_hole_faces = &mut *acc.raw_hole_faces;
    let fids = doc.resolve_face_bindings_all(binding);
    if fids.is_empty() {
        return Err(CamError::MissingSelectedEntity {
            index: binding.last_index,
        });
    }
    for fid in fids {
        let face = doc.face(fid).ok_or(CamError::MissingSelectedEntity {
            index: binding.last_index,
        })?;
        let SurfaceKind::Cylinder {
            axis_dir,
            is_internal: true,
            ..
        } = face.surface
        else {
            return Err(CamError::HoleNotAlignedWithWcsZ {
                face_id: fid.0,
                cos_z: 0.0,
            });
        };
        let axis_wcs = setup.frame.world_to_local_dir(axis_dir.normalize_or_zero());
        if axis_wcs.z.abs() < 0.999 {
            return Err(CamError::HoleNotAlignedWithWcsZ {
                face_id: fid.0,
                cos_z: axis_wcs.z.abs(),
            });
        }
        raw_hole_faces.push(fid);
    }

    Ok(())
}

pub(super) fn finalize_cylindrical_holes(acc: &mut BRepExtractAccum<'_>) {
    let doc = acc.doc;
    let setup = acc.setup;
    let wcs_origin_proj = acc.wcs_origin_proj;
    let raw_hole_faces = &*acc.raw_hole_faces;
    let highlight_faces = &mut *acc.highlight_faces;
    let top_candidates = &mut *acc.top_candidates;
    let bottom_candidates = &mut *acc.bottom_candidates;
    let features = &mut *acc.features;
    let primary_hole_diameter_mm = &mut *acc.primary_hole_diameter_mm;
    // Group coaxial half-cylinder hole faces so split STEP holes produce 1 logical Hole25D!
    if !raw_hole_faces.is_empty() {
        let grouped = group_coaxial_holes(doc, raw_hole_faces, setup.frame.z_axis);
        for h in grouped {
            for &gfid in &h.faces {
                if !highlight_faces.contains(&gfid) {
                    highlight_faces.push(gfid);
                }
            }
            let c_wcs = setup.frame.world_to_local_point(h.axis_origin_mm);
            let top_z_wcs = h.span.top_proj_mm - wcs_origin_proj;
            let bottom_z_wcs = h.span.bottom_proj_mm - wcs_origin_proj;
            let diameter_mm = 2.0 * h.radius_mm;
            if primary_hole_diameter_mm.is_none() {
                *primary_hole_diameter_mm = Some(diameter_mm);
            }
            top_candidates.push(top_z_wcs);
            bottom_candidates.push(bottom_z_wcs);
            features.push(ExtractedFeature25D::CylindricalHole {
                primary_face: Some(h.primary_face),
                coaxial_faces: h.faces,
                center_wcs: DVec2::new(c_wcs.x, c_wcs.y),
                diameter_mm,
                top_z_wcs,
                bottom_z_wcs,
                is_through_hole: h.span.is_through_hole,
            });
        }
    }
}

fn is_oriented_uses_closed(doc: &CadDocument, uses: &[OrientedEdgeUse]) -> bool {
    if uses.is_empty() {
        return false;
    }
    if uses.len() == 1
        && let Some(e) = doc.edge(uses[0].edge_id)
        && matches!(
            e.curve,
            CurveKind::CircleArc {
                is_full_circle: true,
                ..
            }
        )
    {
        return true;
    }
    let endpoint = |u: OrientedEdgeUse, start: bool| -> Option<DVec3> {
        let ep = doc
            .render_mesh
            .edge_polylines
            .iter()
            .find(|ep| ep.edge_id == u.edge_id)?;
        if start == u.forward {
            ep.points_mm.first().copied()
        } else {
            ep.points_mm.last().copied()
        }
    };
    match (
        uses.first().and_then(|&u| endpoint(u, true)),
        uses.last().and_then(|&u| endpoint(u, false)),
    ) {
        (Some(p0), Some(p1)) => p0.distance(p1) <= 1e-3,
        _ => false,
    }
}

fn project_loop_to_wcs_xy(
    doc: &CadDocument,
    frame: &RigidFrame3,
    loop_id: LoopId,
) -> Result<(ArcPolyline2D, f64, f64), CamError> {
    let (poly, _, min_z, max_z) =
        project_loop_to_wcs_xy_with_open_flags(doc, frame, loop_id, None)?;
    Ok((poly, min_z, max_z))
}

fn project_loop_to_wcs_xy_with_open_flags(
    doc: &CadDocument,
    frame: &RigidFrame3,
    loop_id: LoopId,
    open_edges: Option<&HashSet<EdgeId>>,
) -> Result<(ArcPolyline2D, Vec<bool>, f64, f64), CamError> {
    let lp = doc
        .brep_loop(loop_id)
        .ok_or(CamError::MissingSelectedEntity { index: loop_id.0 })?;
    project_oriented_edges_with_flags(doc, frame, &lp.edges, true, open_edges)
}

fn project_oriented_edges_to_wcs_xy(
    doc: &CadDocument,
    frame: &RigidFrame3,
    uses: &[OrientedEdgeUse],
    closed: bool,
) -> Result<(ArcPolyline2D, f64, f64), CamError> {
    let (poly, _, min_z, max_z) =
        project_oriented_edges_with_flags(doc, frame, uses, closed, None)?;
    Ok((poly, min_z, max_z))
}

fn project_oriented_edges_with_flags(
    doc: &CadDocument,
    frame: &RigidFrame3,
    uses: &[OrientedEdgeUse],
    closed: bool,
    open_edges: Option<&HashSet<EdgeId>>,
) -> Result<(ArcPolyline2D, Vec<bool>, f64, f64), CamError> {
    let mut segments = Vec::with_capacity(uses.len());
    let mut open_flags = Vec::with_capacity(uses.len());
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;

    for u in uses {
        let is_open = open_edges.is_some_and(|s| s.contains(&u.edge_id));
        let edge = doc
            .edge(u.edge_id)
            .ok_or(CamError::MissingSelectedEntity { index: u.edge_id.0 })?;

        // Check discretized polyline endpoints to determine whether `CurveKind` direction matches
        // the mesh/trimmed edge's intrinsic orientation!
        let poly_pts = doc
            .render_mesh
            .edge_polylines
            .iter()
            .find(|ep| ep.edge_id == u.edge_id)
            .map(|ep| ep.points_mm.as_slice());

        match edge.curve {
            CurveKind::Line { start_mm, end_mm } => {
                let mut p_start = start_mm;
                let mut p_end = end_mm;
                if let Some(pts) = poly_pts
                    && let Some(&first) = pts.first()
                    && first.distance(end_mm) < first.distance(start_mm)
                {
                    std::mem::swap(&mut p_start, &mut p_end);
                }
                if !u.forward {
                    std::mem::swap(&mut p_start, &mut p_end);
                }
                let s_wcs = frame.world_to_local_point(p_start);
                let e_wcs = frame.world_to_local_point(p_end);
                min_z = min_z.min(s_wcs.z).min(e_wcs.z);
                max_z = max_z.max(s_wcs.z).max(e_wcs.z);
                let s2 = DVec2::new(s_wcs.x, s_wcs.y);
                let e2 = DVec2::new(e_wcs.x, e_wcs.y);
                if s2.distance(e2) > 1e-6 {
                    segments.push(ArcSegment2D::Line { start: s2, end: e2 });
                }
            }
            CurveKind::CircleArc {
                center_mm,
                normal,
                radius_mm,
                start_mm,
                end_mm,
                is_full_circle,
            } => {
                let n_wcs = frame.world_to_local_dir(normal.normalize_or_zero());
                if n_wcs.z.abs() >= 0.999 {
                    // True horizontal circular arc in WCS XY -> preserve exact `ArcSegment2D::Arc`!
                    let c_wcs = frame.world_to_local_point(center_mm);
                    min_z = min_z.min(c_wcs.z);
                    max_z = max_z.max(c_wcs.z);
                    let c2 = DVec2::new(c_wcs.x, c_wcs.y);

                    let intrinsic_ccw = determine_arc_ccw_in_wcs(c2, n_wcs.z, poly_pts, frame);
                    let ccw = if u.forward {
                        intrinsic_ccw
                    } else {
                        !intrinsic_ccw
                    };

                    if is_full_circle {
                        // Split full 360° circle into two exact 180° semicircles so start != end!
                        let s_wcs = frame.world_to_local_point(start_mm);
                        let mut p0 = DVec2::new(s_wcs.x, s_wcs.y);
                        if (p0 - c2).length() < 1e-6 {
                            p0 = c2 + DVec2::new(radius_mm, 0.0);
                        } else {
                            p0 = c2 + (p0 - c2).normalize() * radius_mm;
                        }
                        let p_opp = c2 - (p0 - c2);
                        segments.push(ArcSegment2D::Arc {
                            start: p0,
                            end: p_opp,
                            center: c2,
                            radius: radius_mm,
                            ccw,
                        });
                        segments.push(ArcSegment2D::Arc {
                            start: p_opp,
                            end: p0,
                            center: c2,
                            radius: radius_mm,
                            ccw,
                        });
                    } else {
                        let (mut raw_s, mut raw_e) = (start_mm, end_mm);
                        if let Some(pts) = poly_pts
                            && let (Some(&first), Some(&last)) = (pts.first(), pts.last())
                            && first.distance(end_mm) < first.distance(start_mm)
                        {
                            raw_s = last;
                            raw_e = first;
                            std::mem::swap(&mut raw_s, &mut raw_e);
                        } else if let Some(pts) = poly_pts
                            && let (Some(&first), Some(&last)) = (pts.first(), pts.last())
                        {
                            raw_s = first;
                            raw_e = last;
                        }
                        if !u.forward {
                            std::mem::swap(&mut raw_s, &mut raw_e);
                        }
                        let s_wcs = frame.world_to_local_point(raw_s);
                        let e_wcs = frame.world_to_local_point(raw_e);
                        min_z = min_z.min(s_wcs.z).min(e_wcs.z);
                        max_z = max_z.max(s_wcs.z).max(e_wcs.z);
                        segments.push(ArcSegment2D::Arc {
                            start: DVec2::new(s_wcs.x, s_wcs.y),
                            end: DVec2::new(e_wcs.x, e_wcs.y),
                            center: c2,
                            radius: radius_mm,
                            ccw,
                        });
                    }
                } else if let Some(pts) = poly_pts {
                    append_discretized_edge(
                        pts,
                        u.forward,
                        frame,
                        &mut segments,
                        &mut min_z,
                        &mut max_z,
                    );
                }
            }
            CurveKind::EllipseArc | CurveKind::OtherNurbs => {
                if let Some(pts) = poly_pts {
                    append_discretized_edge(
                        pts,
                        u.forward,
                        frame,
                        &mut segments,
                        &mut min_z,
                        &mut max_z,
                    );
                }
            }
        }
        open_flags.resize(segments.len(), is_open);
    }

    if !min_z.is_finite() {
        min_z = 0.0;
        max_z = 0.0;
    }

    Ok((ArcPolyline2D { segments, closed }, open_flags, min_z, max_z))
}

fn determine_arc_ccw_in_wcs(
    center_xy: DVec2,
    normal_z: f64,
    poly_pts: Option<&[DVec3]>,
    frame: &RigidFrame3,
) -> bool {
    if let Some(pts) = poly_pts
        && pts.len() >= 2
    {
        let p0 = frame.world_to_local_point(pts[0]);
        let p1 = frame.world_to_local_point(pts[1]);
        let r0 = DVec2::new(p0.x, p0.y) - center_xy;
        let step = DVec2::new(p1.x - p0.x, p1.y - p0.y);
        let cross_z = r0.x * step.y - r0.y * step.x;
        if cross_z.abs() > 1e-9 {
            return cross_z > 0.0;
        }
    }
    normal_z > 0.0
}

fn append_discretized_edge(
    pts_world: &[DVec3],
    forward: bool,
    frame: &RigidFrame3,
    segments: &mut Vec<ArcSegment2D>,
    min_z: &mut f64,
    max_z: &mut f64,
) {
    let iter: Box<dyn Iterator<Item = &DVec3>> = if forward {
        Box::new(pts_world.iter())
    } else {
        Box::new(pts_world.iter().rev())
    };
    let projected: Vec<DVec3> = iter.map(|&p| frame.world_to_local_point(p)).collect();
    for p in &projected {
        *min_z = min_z.min(p.z);
        *max_z = max_z.max(p.z);
    }
    for w in projected.windows(2) {
        let s2 = DVec2::new(w[0].x, w[0].y);
        let e2 = DVec2::new(w[1].x, w[1].y);
        if s2.distance(e2) > 1e-6 {
            segments.push(ArcSegment2D::Line { start: s2, end: e2 });
        }
    }
}

/// Pre-indexes `doc.render_mesh.pick_triangles` vertex triples by [`FaceId`] for the distinct
/// faces adjacent to `floor`.
fn collect_adjacent_face_triangles(
    doc: &CadDocument,
    floor: &BRepFace,
) -> HashMap<FaceId, Vec<[DVec3; 3]>> {
    let mut adj_ids = HashSet::new();
    for loop_id in floor.outer_loop.iter().chain(floor.inner_loops.iter()) {
        if let Some(lp) = doc.brep_loop(*loop_id) {
            for u in &lp.edges {
                if let Some(edge) = doc.edge(u.edge_id) {
                    for &adj_fid in &edge.adjacent_faces {
                        if adj_fid != floor.id {
                            adj_ids.insert(adj_fid);
                        }
                    }
                }
            }
        }
    }

    let mut by_face: HashMap<FaceId, Vec<[DVec3; 3]>> = HashMap::with_capacity(adj_ids.len());
    for tri in &doc.render_mesh.pick_triangles {
        if adj_ids.contains(&tri.face_id) {
            by_face
                .entry(tri.face_id)
                .or_default()
                .push([tri.v0_mm, tri.v1_mm, tri.v2_mm]);
        }
    }
    by_face
}

/// Samples strictly interior points and unit tangents `(p_sample, t_hat)` along `edge_id`,
/// avoiding edge endpoints where an adjacent U/L face arm can meet a corner vertex.
fn sample_edge_interior_points(doc: &CadDocument, edge_id: EdgeId) -> Vec<(DVec3, DVec3)> {
    let mut samples = Vec::new();
    if let Some(ep) = doc
        .render_mesh
        .edge_polylines
        .iter()
        .find(|ep| ep.edge_id == edge_id)
    {
        let segs: Vec<(DVec3, DVec3)> = ep
            .points_mm
            .windows(2)
            .filter_map(|w| {
                let a = w[0];
                let b = w[1];
                if a.distance_squared(b) > 1e-12 {
                    Some((a, b))
                } else {
                    None
                }
            })
            .collect();
        if segs.len() == 1 {
            let (p0, p1) = segs[0];
            let t_hat = (p1 - p0).normalize_or_zero();
            for t in [0.25_f64, 0.5, 0.75] {
                samples.push((p0.lerp(p1, t), t_hat));
            }
            return samples;
        } else if segs.len() > 1 {
            let n = segs.len();
            if n <= 5 {
                for &(a, b) in &segs {
                    samples.push((0.5 * (a + b), (b - a).normalize_or_zero()));
                }
            } else {
                let count = 5usize;
                for k in 0..count {
                    let idx =
                        ((((k + 1) as f64) / ((count + 1) as f64)) * (n as f64)).floor() as usize;
                    let (a, b) = segs[idx.min(n - 1)];
                    samples.push((0.5 * (a + b), (b - a).normalize_or_zero()));
                }
            }
            return samples;
        }
    }

    if let Some(edge) = doc.edge(edge_id)
        && let CurveKind::Line { start_mm, end_mm } = edge.curve
        && start_mm.distance_squared(end_mm) > 1e-12
    {
        let t_hat = (end_mm - start_mm).normalize_or_zero();
        for t in [0.25_f64, 0.5, 0.75] {
            samples.push((start_mm.lerp(end_mm, t), t_hat));
        }
    }

    samples
}

/// Checks whether adjacent face `adj_tris` rises **locally along `edge_id`** above `floor_proj`
/// along `up`.
///
/// Testing strictly interior edge samples against incident triangles (`dist <= min_dist + 1e-3`,
/// `min_dist <= 0.25 mm`) distinguishes local rising walls (vertical, drafted, overhung, and
/// tangent fillets) from U/L-shaped end faces that drop downward along the shared edge even when
/// distant arms of the same face extend above the floor.
fn adjacent_face_rises_along_edge(
    doc: &CadDocument,
    edge_id: EdgeId,
    adj_tris: &[[DVec3; 3]],
    up: DVec3,
    floor_proj: f64,
) -> bool {
    if adj_tris.is_empty() {
        return false;
    }

    let global_fallback = || -> bool {
        let mut adj_max = f64::NEG_INFINITY;
        for tri in adj_tris {
            for v in *tri {
                adj_max = adj_max.max(v.dot(up));
            }
        }
        adj_max.is_finite() && adj_max > floor_proj + 1e-2
    };

    let samples = sample_edge_interior_points(doc, edge_id);
    if samples.is_empty() {
        return global_fallback();
    }

    let mut any_incident = false;
    let mut candidates: Vec<(f64, DVec3)> = Vec::new();

    for (p_sample, t_hat) in samples {
        candidates.clear();
        let mut min_dist = f64::INFINITY;

        for &[v0, v1, v2] in adj_tris {
            let e1 = v1 - v0;
            let e2 = v2 - v0;
            if e1.cross(e2).length_squared() <= 1e-12 {
                continue;
            }
            let centroid = (v0 + v1 + v2) / 3.0;
            if t_hat.length_squared() > 0.5 {
                let rel = centroid - p_sample;
                let perp = rel - t_hat * rel.dot(t_hat);
                if perp.length_squared() <= 1e-12 {
                    continue;
                }
            }
            let cp = chip_bvh::closest_point_on_triangle(p_sample, v0, v1, v2).0;
            let dist = p_sample.distance(cp);
            if dist < min_dist {
                min_dist = dist;
            }
            candidates.push((dist, centroid));
        }

        if min_dist.is_finite() && min_dist <= 0.25 {
            any_incident = true;
            let dist_thresh = min_dist + 1e-3;
            for &(dist, centroid) in &candidates {
                if dist <= dist_thresh && centroid.dot(up) > floor_proj + 1e-4 {
                    return true;
                }
            }
        }
    }

    if any_incident {
        false
    } else {
        global_fallback()
    }
}

/// Finds the highest projection (`p · spindle_up_world`) among side walls directly adjacent to
/// a planar floor face (used for automatic Pocket `Top Height` inference).
pub fn highest_adjacent_wall_top(
    doc: &CadDocument,
    floor_face_id: FaceId,
    spindle_up_world: DVec3,
) -> Option<f64> {
    let floor = doc.face(floor_face_id)?;
    let up = spindle_up_world.normalize_or_zero();
    if up.length_squared() < 0.5 {
        return None;
    }

    let floor_proj = match floor.surface {
        SurfaceKind::Plane { origin_mm, .. } => origin_mm.dot(up),
        _ => floor.aabb_mm.center().dot(up),
    };

    let adj_tris_by_face = collect_adjacent_face_triangles(doc, floor);
    let mut max_wall_top: Option<f64> = None;

    for loop_id in floor.outer_loop.iter().chain(floor.inner_loops.iter()) {
        let Some(lp) = doc.brep_loop(*loop_id) else {
            continue;
        };
        for use_rec in &lp.edges {
            let Some(edge) = doc.edge(use_rec.edge_id) else {
                continue;
            };
            for &adj_fid in &edge.adjacent_faces {
                if adj_fid == floor_face_id {
                    continue;
                }
                let Some(adj_tris) = adj_tris_by_face.get(&adj_fid) else {
                    continue;
                };
                if !adjacent_face_rises_along_edge(doc, use_rec.edge_id, adj_tris, up, floor_proj) {
                    continue;
                }
                // Compute exact max projection of this locally rising adjacent wall along `up`
                let mut adj_max = f64::NEG_INFINITY;
                for tri in adj_tris {
                    for v in *tri {
                        adj_max = adj_max.max(v.dot(up));
                    }
                }
                if adj_max.is_finite() && adj_max > floor_proj + 1e-3 {
                    max_wall_top = Some(max_wall_top.map_or(adj_max, |cur| cur.max(adj_max)));
                }
            }
        }
    }

    max_wall_top
}

/// Topological wall/air/island classification for a planar pocket or step floor face (`05-operations.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanarFaceLoopClassification {
    /// Outer loop edges whose neighboring face drops downward/away (open to air/stock) rather than rising into a wall.
    pub open_outer_edges: HashSet<EdgeId>,
    /// Inner loops that bound a raised island/boss (`adj_max_proj > floor_proj`), as opposed to downward holes.
    pub raised_inner_loops: HashSet<LoopId>,
}

/// Classifies outer-loop open-air edges and inner-loop raised bosses vs. downward holes on `floor_face_id`.
pub fn classify_planar_face_loops(
    doc: &CadDocument,
    floor_face_id: FaceId,
    spindle_up_world: DVec3,
) -> PlanarFaceLoopClassification {
    let mut out = PlanarFaceLoopClassification::default();
    let Some(floor) = doc.face(floor_face_id) else {
        return out;
    };
    let up = spindle_up_world.normalize_or_zero();
    if up.length_squared() < 0.5 {
        return out;
    }

    let floor_proj = match floor.surface {
        SurfaceKind::Plane { origin_mm, .. } => origin_mm.dot(up),
        _ => floor.aabb_mm.center().dot(up),
    };

    let adj_tris_by_face = collect_adjacent_face_triangles(doc, floor);
    let edge_has_rising_wall = |edge_id: EdgeId, adj_fid: FaceId| -> bool {
        adj_tris_by_face.get(&adj_fid).is_some_and(|adj_tris| {
            adjacent_face_rises_along_edge(doc, edge_id, adj_tris, up, floor_proj)
        })
    };

    if let Some(outer_lid) = floor.outer_loop
        && let Some(lp) = doc.brep_loop(outer_lid)
    {
        for u in &lp.edges {
            let Some(edge) = doc.edge(u.edge_id) else {
                continue;
            };
            let has_rising_wall = edge
                .adjacent_faces
                .iter()
                .copied()
                .filter(|&fid| fid != floor_face_id)
                .any(|adj_fid| edge_has_rising_wall(u.edge_id, adj_fid));
            if !has_rising_wall {
                out.open_outer_edges.insert(u.edge_id);
            }
        }
    }

    for &ilid in &floor.inner_loops {
        let Some(lp) = doc.brep_loop(ilid) else {
            continue;
        };
        let has_rising_island_wall = lp.edges.iter().any(|u| {
            doc.edge(u.edge_id).is_some_and(|edge| {
                edge.adjacent_faces
                    .iter()
                    .copied()
                    .filter(|&fid| fid != floor_face_id)
                    .any(|adj_fid| edge_has_rising_wall(u.edge_id, adj_fid))
            })
        });
        if has_rising_island_wall {
            out.raised_inner_loops.insert(ilid);
        }
    }

    out
}

/// Extracted geometry for an angled B-Rep chamfer/bevel face (`05-operations.md` §5A).
#[derive(Debug, Clone, PartialEq)]
pub struct ModeledChamferStrip {
    pub chamfer_face_id: FaceId,
    pub upper_edges: Vec<OrientedEdgeUse>,
    pub lower_edges: Vec<OrientedEdgeUse>,
    pub radial_width_mm: f64,
    pub axial_drop_mm: f64,
    /// Angle `θ` measured from spindle `+Z` axis to the chamfer face surface (`π/4` for a `45°` chamfer).
    pub bevel_half_angle_rad: f64,
    pub top_proj_mm: f64,
    pub bottom_proj_mm: f64,
}

/// Extracts upper/lower rim edges, chamfer width `w`, and bevel angle `θ` from a modeled angled planar/conical face.
pub fn extract_modeled_chamfer_strip(
    doc: &CadDocument,
    chamfer_face_id: FaceId,
    spindle_up_world: DVec3,
) -> Option<ModeledChamferStrip> {
    let face = doc.face(chamfer_face_id)?;
    let up = spindle_up_world.normalize_or_zero();
    if up.length_squared() < 0.5 {
        return None;
    }

    // Determine bevel half-angle from vertical (`θ`):
    // For an upward-tilted planar bevel with outward unit normal `n`, `cos_up = n · up ∈ (0.05, 0.995)`,
    // and the surface tangent makes angle `θ = arcsin(n · up)` with spindle vertical (`cos_up = sin(45°) = 0.707` -> `θ = 45°`).
    let bevel_half_angle_rad = match face.surface {
        SurfaceKind::Plane { normal, .. } => {
            let cos_up = normal.normalize_or_zero().dot(up).abs();
            if !(0.05..=0.995).contains(&cos_up) {
                return None;
            }
            cos_up.asin()
        }
        SurfaceKind::Cone {
            axis_dir,
            half_angle_rad,
            ..
        } => {
            if axis_dir.normalize_or_zero().dot(up).abs() < 0.999 {
                return None;
            }
            let ha = half_angle_rad.abs();
            if !(0.05..=1.52).contains(&ha) {
                return None;
            }
            ha
        }
        _ => return None,
    };

    let mut min_proj = f64::INFINITY;
    let mut max_proj = f64::NEG_INFINITY;
    for tri in &doc.render_mesh.pick_triangles {
        if tri.face_id == chamfer_face_id {
            for v in [tri.v0_mm, tri.v1_mm, tri.v2_mm] {
                let pr = v.dot(up);
                min_proj = min_proj.min(pr);
                max_proj = max_proj.max(pr);
            }
        }
    }
    let axial_drop_mm = max_proj - min_proj;
    if !axial_drop_mm.is_finite() || axial_drop_mm <= 1e-3 {
        return None;
    }

    let radial_width_mm = axial_drop_mm * bevel_half_angle_rad.tan();
    let band = (0.12 * axial_drop_mm).max(0.05);
    let mut upper_edges = Vec::new();
    let mut lower_edges = Vec::new();

    for lid in face.outer_loop.iter().chain(face.inner_loops.iter()) {
        let Some(lp) = doc.brep_loop(*lid) else {
            continue;
        };
        for u in &lp.edges {
            if doc.edge(u.edge_id).is_none() {
                continue;
            }
            // Check whether this edge sits entirely along the upper rim or lower rim
            let mut e_min = f64::INFINITY;
            let mut e_max = f64::NEG_INFINITY;
            if let Some(ep) = doc
                .render_mesh
                .edge_polylines
                .iter()
                .find(|ep| ep.edge_id == u.edge_id)
            {
                for &pt in &ep.points_mm {
                    let pr = pt.dot(up);
                    e_min = e_min.min(pr);
                    e_max = e_max.max(pr);
                }
            }
            if !e_min.is_finite() {
                continue;
            }
            if (e_min - max_proj).abs() <= band && (e_max - max_proj).abs() <= band {
                upper_edges.push(*u);
            } else if (e_min - min_proj).abs() <= band && (e_max - min_proj).abs() <= band {
                lower_edges.push(*u);
            }
        }
    }

    if upper_edges.is_empty() && lower_edges.is_empty() {
        return None;
    }

    Some(ModeledChamferStrip {
        chamfer_face_id,
        upper_edges,
        lower_edges,
        radial_width_mm,
        axial_drop_mm,
        bevel_half_angle_rad,
        top_proj_mm: max_proj,
        bottom_proj_mm: min_proj,
    })
}

/// Finds the highest upward-facing horizontal step floor directly below any vertical/angled wall
/// bordering `chamfer_edges` (`proj < ref_top_proj_mm - 1e-2`), used to guard against `tip_offset` floor gouges.
pub fn highest_adjacent_lower_floor_proj(
    doc: &CadDocument,
    chamfer_edges: &[EdgeId],
    ref_top_proj_mm: f64,
    spindle_up_world: DVec3,
) -> Option<f64> {
    let up = spindle_up_world.normalize_or_zero();
    if up.length_squared() < 0.5 {
        return None;
    }

    // Collect side walls directly touching `chamfer_edges`
    let mut side_wall_faces = HashSet::new();
    for &eid in chamfer_edges {
        if let Some(edge) = doc.edge(eid) {
            for &fid in &edge.adjacent_faces {
                if let Some(face) = doc.face(fid) {
                    let is_top_cap = matches!(
                        face.surface,
                        SurfaceKind::Plane { origin_mm, normal }
                        if normal.normalize_or_zero().dot(up).abs() > 0.99
                            && (origin_mm.dot(up) - ref_top_proj_mm).abs() <= 0.05
                    );
                    if !is_top_cap {
                        side_wall_faces.insert(fid);
                    }
                }
            }
        }
    }

    // Check every edge of those side walls for an upward-pointing horizontal floor (`n · up > 0.98`)
    let mut highest_floor: Option<f64> = None;
    for wall_fid in side_wall_faces {
        let Some(wall) = doc.face(wall_fid) else {
            continue;
        };
        for lid in wall.outer_loop.iter().chain(wall.inner_loops.iter()) {
            let Some(lp) = doc.brep_loop(*lid) else {
                continue;
            };
            for u in &lp.edges {
                let Some(edge) = doc.edge(u.edge_id) else {
                    continue;
                };
                for &adj_fid in &edge.adjacent_faces {
                    if adj_fid == wall_fid {
                        continue;
                    }
                    if let Some(adj_face) = doc.face(adj_fid)
                        && let SurfaceKind::Plane { origin_mm, normal } = adj_face.surface
                    {
                        let cos_up = normal.normalize_or_zero().dot(up);
                        let f_proj = origin_mm.dot(up);
                        if cos_up > 0.98 && f_proj < ref_top_proj_mm - 0.05 {
                            highest_floor =
                                Some(highest_floor.map_or(f_proj, |cur| cur.max(f_proj)));
                        }
                    }
                }
            }
        }
    }

    highest_floor
}

fn part_key_matches_filter(actual: &PartKey, filter: &PartKey) -> bool {
    if actual.model_id != filter.model_id {
        return false;
    }
    if let Some(req_body) = filter.body_index
        && actual.body_index != Some(req_body)
    {
        return false;
    }
    if let Some(ref req_inst) = filter.instance_id
        && actual.instance_id.as_deref() != Some(req_inst.as_str())
    {
        return false;
    }
    true
}

fn body_matches_part_keys(doc: &CadDocument, body_id: BodyId, part_keys: &[PartKey]) -> bool {
    if part_keys.is_empty() {
        return true;
    }
    if let Some(prov) = doc.composed_provenance.as_deref() {
        if let Some(actual) = prov.body_to_part.get(&body_id) {
            return part_keys.iter().any(|f| part_key_matches_filter(actual, f));
        }
        return false;
    }
    part_keys
        .iter()
        .any(|f| f.body_index.is_none_or(|bi| bi == body_id.0))
}

fn try_extract_exact_brep_outer_silhouette(
    doc: &CadDocument,
    body_id: BodyId,
    frame: &RigidFrame3,
    body_bounds_wcs: Aabb3,
    unique_xy_wcs: &[DVec2],
) -> Option<(ArcPolyline2D, Vec<EdgeId>)> {
    let candidate_faces: Vec<FaceId> =
        if let Some(body) = doc.bodies.iter().find(|b| b.id == body_id) {
            body.faces.clone()
        } else {
            doc.faces
                .iter()
                .filter(|f| f.body_id == body_id)
                .map(|f| f.id)
                .collect()
        };
    if candidate_faces.is_empty() {
        return None;
    }
    let b = body_bounds_wcs;
    let mut best: Option<(f64, f64, ArcPolyline2D, Vec<EdgeId>)> = None;

    for fid in candidate_faces {
        let Some(face) = doc.face(fid) else {
            continue;
        };
        let SurfaceKind::Plane { origin_mm, normal } = face.surface else {
            continue;
        };
        let n_wcs = frame.world_to_local_dir(normal.normalize_or_zero());
        if n_wcs.z.abs() < 0.999 {
            continue;
        }
        let Some(outer_lid) = face.outer_loop else {
            continue;
        };
        let Ok((poly, _, _)) = project_loop_to_wcs_xy(doc, frame, outer_lid) else {
            continue;
        };
        if !poly.closed {
            continue;
        }
        let area = poly.signed_area().abs();
        if area <= 1e-4 {
            continue;
        }
        let paabb = poly.exact_aabb();
        if !paabb.is_valid() {
            continue;
        }
        let aabb_tol = 0.05;
        if (paabb.min.x - b.min.x).abs() > aabb_tol
            || (paabb.max.x - b.max.x).abs() > aabb_tol
            || (paabb.min.y - b.min.y).abs() > aabb_tol
            || (paabb.max.y - b.max.y).abs() > aabb_tol
        {
            continue;
        }
        let region = PocketRegion2D::new(poly.ensure_orientation(true), Vec::new());
        let encloses_all = unique_xy_wcs
            .iter()
            .all(|&p| region.contains_interior_point(p) || region.min_boundary_distance(p) <= 0.08);
        if !encloses_all {
            continue;
        }
        let face_z = frame.world_to_local_point(origin_mm).z;
        let edge_ids: Vec<EdgeId> = doc
            .brep_loop(outer_lid)
            .map(|lp| lp.edges.iter().map(|u| u.edge_id).collect())
            .unwrap_or_default();
        let better = best.as_ref().is_none_or(|(best_area, best_z, _, _)| {
            area > *best_area + 1e-3 || ((area - *best_area).abs() <= 1e-3 && face_z < *best_z)
        });
        if better {
            best = Some((area, face_z, poly, edge_ids));
        }
    }

    best.map(|(_, _, poly, edge_ids)| (poly.ensure_orientation(false), edge_ids))
}

/// Fast `O(bodies)` WCS Z-bound query for [`GeometrySelectionItem::PartOuterSilhouettes`] used by
/// machinability analysis when only cut depth (not full 2D contour extraction) is required.
pub(crate) fn part_outer_silhouettes_z_bounds_wcs(
    doc: &CadDocument,
    setup: &ResolvedSetup,
    part_keys: &[PartKey],
) -> Option<(f64, f64)> {
    if !doc.has_3d_geometry() {
        return None;
    }
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    let mut extend_aabb_z = |aabb: Aabb3| {
        if !aabb.is_valid() {
            return;
        }
        for x in [aabb.min.x, aabb.max.x] {
            for y in [aabb.min.y, aabb.max.y] {
                for z in [aabb.min.z, aabb.max.z] {
                    let zw = setup.frame.world_to_local_point(DVec3::new(x, y, z)).z;
                    min_z = min_z.min(zw);
                    max_z = max_z.max(zw);
                }
            }
        }
    };
    for b in &doc.bodies {
        if body_matches_part_keys(doc, b.id, part_keys) {
            extend_aabb_z(b.aabb_mm);
        }
    }
    for m in &doc.meshes {
        if body_matches_part_keys(doc, m.id, part_keys) {
            extend_aabb_z(m.aabb_mm);
        }
    }
    (min_z.is_finite() && max_z.is_finite()).then_some((min_z, max_z))
}

fn simplify_linear_closed_poly(poly: &ArcPolyline2D) -> ArcPolyline2D {
    if !poly.closed
        || poly.segments.len() < 4
        || poly
            .segments
            .iter()
            .any(|s| matches!(s, ArcSegment2D::Arc { .. }))
    {
        return poly.clone();
    }
    let pts: Vec<DVec2> = poly.segments.iter().map(|s| s.start()).collect();
    let simp = simplify_rdp_2d(&pts, true, 0.01);
    if simp.len() < 3 {
        return poly.clone();
    }
    let mut segs = Vec::with_capacity(simp.len());
    for i in 0..simp.len() {
        let a = simp[i];
        let b = simp[(i + 1) % simp.len()];
        if a.distance(b) > 1e-5 {
            segs.push(ArcSegment2D::Line { start: a, end: b });
        }
    }
    if segs.len() >= 3 {
        ArcPolyline2D {
            segments: segs,
            closed: true,
        }
    } else {
        poly.clone()
    }
}

pub(super) fn extract_part_outer_silhouettes(
    acc: &mut BRepExtractAccum<'_>,
    part_keys: &[PartKey],
) -> Result<(), CamError> {
    let doc = acc.doc;
    let setup = acc.setup;
    if !doc.has_3d_geometry() {
        return Ok(());
    }

    let mut body_ids: Vec<BodyId> = Vec::with_capacity(doc.bodies.len() + doc.meshes.len());
    for b in &doc.bodies {
        if body_matches_part_keys(doc, b.id, part_keys) && !body_ids.contains(&b.id) {
            body_ids.push(b.id);
        }
    }
    for m in &doc.meshes {
        if body_matches_part_keys(doc, m.id, part_keys) && !body_ids.contains(&m.id) {
            body_ids.push(m.id);
        }
    }
    if body_ids.is_empty() {
        return Ok(());
    }

    // Collect per-body WCS bounds and deduplicated 2D XY vertices (`0.1 um` grid) in a single
    // pass so exact B-Rep outer-silhouette extraction skips building per-body 3D BVHs and avoids
    // redundant point-in-polygon tests over duplicated/vertical-extrusion triangle vertices.
    struct BodyWcsSummary {
        bounds: Aabb3,
        seen_xy: HashSet<(i64, i64)>,
        unique_xy: Vec<DVec2>,
    }
    let mut summaries: HashMap<BodyId, BodyWcsSummary> = HashMap::with_capacity(body_ids.len());
    for &bid in &body_ids {
        summaries.insert(
            bid,
            BodyWcsSummary {
                bounds: Aabb3::EMPTY,
                seen_xy: HashSet::new(),
                unique_xy: Vec::new(),
            },
        );
    }
    let quant_xy = |p: DVec3| -> (i64, i64) {
        (
            (p.x * 10_000.0).round() as i64,
            (p.y * 10_000.0).round() as i64,
        )
    };

    for m in &doc.meshes {
        if let Some(sum) = summaries.get_mut(&m.id)
            && !m.triangles.is_empty()
        {
            for &v in &m.vertices_mm {
                let p = setup.frame.world_to_local_point(v);
                sum.bounds.extend_point(p);
                if sum.seen_xy.insert(quant_xy(p)) {
                    sum.unique_xy.push(DVec2::new(p.x, p.y));
                }
            }
        }
    }

    if !doc.render_mesh.pick_triangles.is_empty() {
        let mut face_to_body: HashMap<FaceId, BodyId> = HashMap::with_capacity(doc.faces.len());
        for f in &doc.faces {
            if summaries.contains_key(&f.body_id) {
                face_to_body.insert(f.id, f.body_id);
            }
        }
        for tri in &doc.render_mesh.pick_triangles {
            let Some(&bid) = face_to_body.get(&tri.face_id) else {
                continue;
            };
            if let Some(sum) = summaries.get_mut(&bid) {
                for v in [tri.v0_mm, tri.v1_mm, tri.v2_mm] {
                    let p = setup.frame.world_to_local_point(v);
                    sum.bounds.extend_point(p);
                    if sum.seen_xy.insert(quant_xy(p)) {
                        sum.unique_xy.push(DVec2::new(p.x, p.y));
                    }
                }
            }
        }
    }

    for body_id in body_ids {
        let Some(sum) = summaries.get(&body_id) else {
            continue;
        };
        if !sum.bounds.is_valid() {
            continue;
        }
        let min_z = sum.bounds.min.z;
        let max_z = sum.bounds.max.z;
        let top_z = if min_z < acc.model_top_z - 1e-4 {
            acc.model_top_z
        } else {
            acc.stock_top_z
        };

        if let Some((poly_cw, edge_ids)) = try_extract_exact_brep_outer_silhouette(
            doc,
            body_id,
            &setup.frame,
            sum.bounds,
            &sum.unique_xy,
        ) {
            for &eid in &edge_ids {
                if !acc.highlight_edges.contains(&eid) {
                    acc.highlight_edges.push(eid);
                }
            }
            if let Some(arrow) =
                build_chain_arrow(&poly_cw, 0.5 * (min_z + max_z), false, &setup.frame)
            {
                acc.direction_arrows.push(arrow);
            }
            acc.top_candidates.push(top_z);
            acc.bottom_candidates.push(min_z);
            acc.features.push(ExtractedFeature25D::Contour {
                polyline_wcs: poly_cw,
                min_z_wcs: min_z,
                max_z_wcs: max_z,
                reverse: false,
                side_flip: false,
                source_edge_ids: edge_ids,
                adjacent_lower_floor_z_wcs: None,
            });
            continue;
        }

        // Fallback for non-prismatic 3D solids or STL/OBJ/3MF meshes: build per-body surface mesh
        // only when no exact horizontal B-Rep face spans the full XY silhouette.
        let surf = SurfaceMesh3D::from_cad_document(doc, &[body_id], &setup.frame);
        if surf.triangles.is_empty() || !surf.bounds.is_valid() {
            continue;
        }
        let span_xy = (surf.bounds.max.x - surf.bounds.min.x)
            .max(surf.bounds.max.y - surf.bounds.min.y)
            .max(1.0);
        let cell_mm = (span_xy * 0.005).clamp(0.1, 0.25);
        let projected = project_surface_z_slab_xy(&surf, min_z, max_z, cell_mm);
        for reg in projected.regions {
            let simplified = simplify_linear_closed_poly(&reg.outer_ccw);
            let poly_cw = simplified.ensure_orientation(false);
            if !poly_cw.closed || poly_cw.segments.is_empty() {
                continue;
            }
            if let Some(arrow) =
                build_chain_arrow(&poly_cw, 0.5 * (min_z + max_z), false, &setup.frame)
            {
                acc.direction_arrows.push(arrow);
            }
            acc.top_candidates.push(top_z);
            acc.bottom_candidates.push(min_z);
            acc.features.push(ExtractedFeature25D::Contour {
                polyline_wcs: poly_cw,
                min_z_wcs: min_z,
                max_z_wcs: max_z,
                reverse: false,
                side_flip: false,
                source_edge_ids: Vec::new(),
                adjacent_lower_floor_z_wcs: None,
            });
        }
    }

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
    use chip_fixtures::{
        sample_cam_torture_block_step, sample_multi_feature_bracket_step,
        sample_threaded_manifold_step, tutorial_chamfer_engrave_block_step,
    };
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec3, approx_eq};

    use super::*;

    #[test]
    fn brep_spindle_feature_helpers_classify_walls_steps_islands_chamfers_and_floors() {
        // 1. Multi-feature bracket adjacent wall top Z = 20.0 mm above Z = 12.0 mm pocket floor
        let bracket_step = sample_multi_feature_bracket_step(false).unwrap();
        let bracket_doc = MonstertruckKernel
            .load_step_bytes(
                "multi_bracket.step",
                bracket_step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        let z12_floor = bracket_doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2)
                )
            })
            .unwrap()
            .id;
        let wall_top = highest_adjacent_wall_top(&bracket_doc, z12_floor, DVec3::Z).unwrap();
        assert!(approx_eq(wall_top, 20.0, 0.05));

        // 2. Torture block open step, raised island, modeled 45° x 2.0 mm chamfer, and lower floor
        let torture_step = sample_cam_torture_block_step().unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes(
                "torture_block.step",
                torture_step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        let step_floor = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, 14.0, 1e-2)
                )
            })
            .unwrap()
            .id;
        let step_cls = classify_planar_face_loops(&doc, step_floor, DVec3::Z);
        assert_eq!(step_cls.open_outer_edges.len(), 3);
        assert!(step_cls.raised_inner_loops.is_empty());

        let island_pkt_floor = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2)
                )
            })
            .unwrap()
            .id;
        let pkt_cls = classify_planar_face_loops(&doc, island_pkt_floor, DVec3::Z);
        assert!(pkt_cls.open_outer_edges.is_empty());
        assert_eq!(pkt_cls.raised_inner_loops.len(), 1);

        let chamfer_face = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { normal, .. }
                    if approx_eq(normal.z, std::f64::consts::FRAC_1_SQRT_2, 1e-2)
                )
            })
            .unwrap()
            .id;
        let strip = extract_modeled_chamfer_strip(&doc, chamfer_face, DVec3::Z).unwrap();
        assert!(approx_eq(
            strip.bevel_half_angle_rad,
            std::f64::consts::FRAC_PI_4,
            1e-2
        ));
        assert!(approx_eq(strip.axial_drop_mm, 2.0, 2e-2));
        assert!(approx_eq(strip.radial_width_mm, 2.0, 2e-2));
        assert!(!strip.upper_edges.is_empty());
        assert!(!strip.lower_edges.is_empty());

        let step_top_edge = doc
            .edges
            .iter()
            .find(|e| {
                approx_eq(e.aabb_mm.min.z, 20.0, 1e-2)
                    && approx_eq(e.aabb_mm.max.z, 20.0, 1e-2)
                    && approx_eq(e.aabb_mm.min.x, 76.0, 1e-2)
                    && approx_eq(e.aabb_mm.max.x, 76.0, 1e-2)
            })
            .unwrap()
            .id;
        let lower_floor =
            highest_adjacent_lower_floor_proj(&doc, &[step_top_edge], 20.0, DVec3::Z).unwrap();
        assert!(approx_eq(lower_floor, 14.0, 2e-2));

        // 3. Tutorial chamfer block 45° x 1.5 mm front bevel
        let ch_step = tutorial_chamfer_engrave_block_step().unwrap();
        let ch_doc = MonstertruckKernel
            .load_step_bytes(
                "06-chamfer-engrave-block.step",
                ch_step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        let bevel_face = ch_doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { normal, .. }
                    if normal.z > 0.65 && normal.z < 0.76
                )
            })
            .unwrap()
            .id;
        let ch_strip = extract_modeled_chamfer_strip(&ch_doc, bevel_face, DVec3::Z).unwrap();
        assert!(approx_eq(
            ch_strip.bevel_half_angle_rad,
            std::f64::consts::FRAC_PI_4,
            1e-2
        ));
        assert!(approx_eq(ch_strip.radial_width_mm, 1.5, 2e-2));
        assert!(approx_eq(ch_strip.axial_drop_mm, 1.5, 2e-2));

        // 4. Threaded manifold deck at Z = 12 mm has 4 open outer edges + 1 raised Ø12 mm boss
        let man_step = sample_threaded_manifold_step().unwrap();
        let man_doc = MonstertruckKernel
            .load_step_bytes(
                "18-threaded-manifold.step",
                man_step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        let deck_z12 = man_doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2)
                )
            })
            .unwrap()
            .id;
        let deck_cls = classify_planar_face_loops(&man_doc, deck_z12, DVec3::Z);
        assert_eq!(deck_cls.open_outer_edges.len(), 4);
        assert_eq!(deck_cls.raised_inner_loops.len(), 1);
    }

    /// Emits a closed manifold AP214 STEP solid obtained by extruding a CCW `(y, z)` polygon along
    /// `+X` over `[0.0, x_len]`, producing single `n`-edge planar end faces at `X = 0` and `X = x_len`.
    fn build_extruded_yz_profile_step(name: &str, profile_yz: &[(f64, f64)], x_len: f64) -> String {
        use std::fmt::Write as _;

        let n = profile_yz.len();
        let mut s = String::new();
        let _ = writeln!(s, "ISO-10303-21;");
        let _ = writeln!(s, "HEADER;");
        let _ = writeln!(s, "FILE_DESCRIPTION(('ChipCutter U-channel test'),'2;1');");
        let _ = writeln!(
            s,
            "FILE_NAME('{name}','2026-12-09T00:00:00',(''),(''),'ChipCutter','ChipCutter','');"
        );
        let _ = writeln!(
            s,
            "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));"
        );
        let _ = writeln!(s, "ENDSEC;");
        let _ = writeln!(s, "DATA;");

        let mut next_id = 1usize;
        let mut emit = |line: &str| -> usize {
            let id = next_id;
            next_id += 1;
            let _ = writeln!(s, "#{id}={line};");
            id
        };

        let app_ctx = emit("APPLICATION_CONTEXT('automotive design')");
        let _ = emit(&format!(
            "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app_ctx})"
        ));
        let prod_ctx = emit(&format!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
        let def_ctx = emit(&format!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"
        ));
        let len_u = emit("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
        let ang_u = emit("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
        let sol_u = emit("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
        let unc = emit(&format!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5),#{len_u},'distance_accuracy_value','')"
        ));
        let rep_ctx = emit(&format!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{len_u},#{ang_u},#{sol_u}))REPRESENTATION_CONTEXT('Context','3D'))"
        ));
        let origin = emit("CARTESIAN_POINT('',(0.0,0.0,0.0))");
        let dir_x = emit("DIRECTION('',(1.0,0.0,0.0))");
        let dir_z = emit("DIRECTION('',(0.0,0.0,1.0))");
        let world_ax = emit(&format!(
            "AXIS2_PLACEMENT_3D('',#{origin},#{dir_z},#{dir_x})"
        ));
        let prod = emit(&format!("PRODUCT('{name}','{name}','',(#{prod_ctx}))"));
        let pdf = emit(&format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
        let pd = emit(&format!(
            "PRODUCT_DEFINITION('design','',#{pdf},#{def_ctx})"
        ));
        let pds = emit(&format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));

        let mut cp_front = Vec::with_capacity(n);
        let mut cp_back = Vec::with_capacity(n);
        let mut v_front = Vec::with_capacity(n);
        let mut v_back = Vec::with_capacity(n);
        for &(y, z) in profile_yz {
            let pf = emit(&format!("CARTESIAN_POINT('',(0.0,{y:.6},{z:.6}))"));
            let pb = emit(&format!("CARTESIAN_POINT('',({x_len:.6},{y:.6},{z:.6}))"));
            cp_front.push(pf);
            cp_back.push(pb);
            v_front.push(emit(&format!("VERTEX_POINT('',#{pf})")));
            v_back.push(emit(&format!("VERTEX_POINT('',#{pb})")));
        }

        let mut make_line_edge = |v0: usize, v1: usize, p0_id: usize, d: DVec3| -> usize {
            let u = d.normalize();
            let dir = emit(&format!(
                "DIRECTION('',({:.12},{:.12},{:.12}))",
                u.x, u.y, u.z
            ));
            let vec_id = emit(&format!("VECTOR('',#{dir},1.0)"));
            let line_id = emit(&format!("LINE('',#{p0_id},#{vec_id})"));
            emit(&format!("EDGE_CURVE('',#{v0},#{v1},#{line_id},.T.)"))
        };

        let mut e_front = Vec::with_capacity(n);
        let mut e_back = Vec::with_capacity(n);
        let mut e_long = Vec::with_capacity(n);
        for i in 0..n {
            let j = (i + 1) % n;
            let (yi, zi) = profile_yz[i];
            let (yj, zj) = profile_yz[j];
            let d_prof = DVec3::new(0.0, yj - yi, zj - zi);
            e_front.push(make_line_edge(v_front[i], v_front[j], cp_front[i], d_prof));
            e_back.push(make_line_edge(v_back[i], v_back[j], cp_back[i], d_prof));
            e_long.push(make_line_edge(
                v_front[i],
                v_back[i],
                cp_front[i],
                DVec3::new(x_len, 0.0, 0.0),
            ));
        }

        let mut make_face = |origin_p: DVec3,
                             normal: DVec3,
                             ref_dir: DVec3,
                             oriented_edges: &[(usize, bool)]|
         -> usize {
            let n_u = normal.normalize();
            let r_u = ref_dir.normalize();
            let p_id = emit(&format!(
                "CARTESIAN_POINT('',({:.6},{:.6},{:.6}))",
                origin_p.x, origin_p.y, origin_p.z
            ));
            let n_id = emit(&format!(
                "DIRECTION('',({:.12},{:.12},{:.12}))",
                n_u.x, n_u.y, n_u.z
            ));
            let r_id = emit(&format!(
                "DIRECTION('',({:.12},{:.12},{:.12}))",
                r_u.x, r_u.y, r_u.z
            ));
            let ax = emit(&format!("AXIS2_PLACEMENT_3D('',#{p_id},#{n_id},#{r_id})"));
            let pl = emit(&format!("PLANE('',#{ax})"));
            let mut oe_ids = Vec::with_capacity(oriented_edges.len());
            for &(eid, fwd) in oriented_edges {
                let flag = if fwd { ".T." } else { ".F." };
                oe_ids.push(format!(
                    "#{}",
                    emit(&format!("ORIENTED_EDGE('',*,*,#{eid},{flag})"))
                ));
            }
            let eloop = emit(&format!("EDGE_LOOP('',({}))", oe_ids.join(",")));
            let fbound = emit(&format!("FACE_OUTER_BOUND('',#{eloop},.T.)"));
            emit(&format!("ADVANCED_FACE('',(#{fbound}),#{pl},.T.)"))
        };

        let mut face_ids = Vec::with_capacity(n + 2);
        // Front U-shaped end face at X = 0 (outward normal -X)
        let front_oe: Vec<(usize, bool)> = (0..n).rev().map(|i| (e_front[i], false)).collect();
        face_ids.push(make_face(
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::NEG_X,
            DVec3::Y,
            &front_oe,
        ));
        // Back U-shaped end face at X = x_len (outward normal +X)
        let back_oe: Vec<(usize, bool)> = (0..n).map(|i| (e_back[i], true)).collect();
        face_ids.push(make_face(
            DVec3::new(x_len, 0.0, 0.0),
            DVec3::X,
            DVec3::Y,
            &back_oe,
        ));
        // Rectangular side faces around the profile
        for i in 0..n {
            let j = (i + 1) % n;
            let (yi, zi) = profile_yz[i];
            let (yj, zj) = profile_yz[j];
            let dy = yj - yi;
            let dz = zj - zi;
            let out_n = DVec3::new(0.0, dz, -dy).normalize();
            let oe = [
                (e_front[i], true),
                (e_long[j], true),
                (e_back[i], false),
                (e_long[i], false),
            ];
            face_ids.push(make_face(DVec3::new(0.0, yi, zi), out_n, DVec3::X, &oe));
        }

        let face_list: Vec<String> = face_ids.iter().map(|id| format!("#{id}")).collect();
        let shell = emit(&format!("CLOSED_SHELL('',({}))", face_list.join(",")));
        let solid = emit(&format!("MANIFOLD_SOLID_BREP('{name}',#{shell})"));
        let rep = emit(&format!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',(#{world_ax},#{solid}),#{rep_ctx})"
        ));
        let _ = emit(&format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{rep})"));
        let _ = writeln!(s, "ENDSEC;");
        let _ = writeln!(s, "END-ISO-10303-21;");
        s
    }

    #[test]
    fn u_channel_single_end_faces_classify_only_open_ends_and_ignore_dropping_u_arms() {
        // 20 x 30 x 20 mm block with a 20 mm wide open U-channel (Y in [5, 25], Z in [8, 20]),
        // matching TestBlock2.step topology: single 8-edge U-shaped planar end faces at X = 0 and
        // X = 20 that span Z = [0, 20] globally while dropping downward along the Z = 8 channel floor.
        let u_profile_yz = [
            (0.0, 0.0),
            (30.0, 0.0),
            (30.0, 20.0),
            (25.0, 20.0),
            (25.0, 8.0),
            (5.0, 8.0),
            (5.0, 20.0),
            (0.0, 20.0),
        ];
        let step = build_extruded_yz_profile_step("u_channel.step", &u_profile_yz, 20.0);
        let doc = MonstertruckKernel
            .load_step_bytes("u_channel.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();

        // Confirm the STEP solid truly has single 8-edge U-shaped planar end faces spanning Z=[0, 20]
        let u_end_faces: Vec<FaceId> = doc
            .faces
            .iter()
            .filter(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { normal, .. } if normal.x.abs() > 0.99
                ) && approx_eq(f.aabb_mm.min.z, 0.0, 1e-2)
                    && approx_eq(f.aabb_mm.max.z, 20.0, 1e-2)
            })
            .map(|f| f.id)
            .collect();
        assert_eq!(u_end_faces.len(), 2);
        for &ufid in &u_end_faces {
            let outer_lid = doc.face(ufid).unwrap().outer_loop.unwrap();
            assert_eq!(doc.brep_loop(outer_lid).unwrap().edges.len(), 8);
        }

        // Select the Z = 8.0 mm U-channel pocket floor
        let floor_id = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, 8.0, 1e-2)
                )
            })
            .unwrap()
            .id;

        let cls = classify_planar_face_loops(&doc, floor_id, DVec3::Z);
        assert_eq!(
            cls.open_outer_edges.len(),
            2,
            "U-channel floor must classify ONLY the 2 open ends as open (got {:?})",
            cls.open_outer_edges
        );
        assert!(cls.raised_inner_loops.is_empty());

        // Verify the 2 open edges are specifically X = 0 and X = 20, while Y = 5 and Y = 25 remain closed
        let floor_outer = doc
            .brep_loop(doc.face(floor_id).unwrap().outer_loop.unwrap())
            .unwrap();
        assert_eq!(floor_outer.edges.len(), 4);
        for u in &floor_outer.edges {
            let e = doc.edge(u.edge_id).unwrap();
            let is_end_edge = approx_eq(e.aabb_mm.min.x, e.aabb_mm.max.x, 1e-2)
                && (approx_eq(e.aabb_mm.min.x, 0.0, 1e-2)
                    || approx_eq(e.aabb_mm.min.x, 20.0, 1e-2));
            assert_eq!(
                cls.open_outer_edges.contains(&u.edge_id),
                is_end_edge,
                "edge {:?} (aabb {:?}) open classification mismatch",
                u.edge_id,
                e.aabb_mm
            );
        }

        // With the 2 rising side walls present, highest_adjacent_wall_top reports their true top Z = 20.0
        let wall_top = highest_adjacent_wall_top(&doc, floor_id, DVec3::Z).unwrap();
        assert!(approx_eq(wall_top, 20.0, 0.05));

        // Remove the 2 rising side-wall face adjacencies from a cloned doc so the Z = 8 floor ONLY
        // borders the two dropping 8-edge U-shaped end faces (whose distant arms still reach Z = 20):
        // highest_adjacent_wall_top must ignore those dropping U-end faces and return None!
        let mut doc_only_u_ends = doc.clone();
        for edge in &mut doc_only_u_ends.edges {
            edge.adjacent_faces
                .retain(|fid| *fid == floor_id || u_end_faces.contains(fid));
        }
        assert_eq!(
            highest_adjacent_wall_top(&doc_only_u_ends, floor_id, DVec3::Z),
            None,
            "highest_adjacent_wall_top must ignore dropping U-shaped end faces when no rising walls exist"
        );
    }

    #[test]
    fn exact_outer_silhouette_fast_path_preserves_arcs_on_segmented_stl_without_solid_bodies() {
        use std::f64::consts::PI;

        use chip_cad::{MeshImportOptions, encode_binary_stl, load_mesh_cad_document};
        use chip_math::DVec3;

        // Build a watertight rounded-end STL bar (`[0..60] × [0..20] × [0..12]` + `R = 10` end cap)
        let bar_len = 60.0_f64;
        let radius = 10.0_f64;
        let height = 12.0_f64;
        let n_seg = 32usize;
        let arc = |z: f64| -> Vec<DVec3> {
            (0..=n_seg)
                .map(|i| {
                    let th = -0.5 * PI + (i as f64) * PI / (n_seg as f64);
                    DVec3::new(bar_len + radius * th.cos(), radius + radius * th.sin(), z)
                })
                .collect()
        };
        let bot_arc = arc(0.0);
        let top_arc = arc(height);
        let mut tris: Vec<[DVec3; 3]> = Vec::new();
        let top_c = DVec3::new(bar_len, radius, height);
        let bot_c = DVec3::new(bar_len, radius, 0.0);
        let tl = DVec3::new(0.0, 2.0 * radius, height);
        let bl = DVec3::new(0.0, 0.0, height);
        let b_tl = DVec3::new(0.0, 2.0 * radius, 0.0);
        let b_bl = DVec3::new(0.0, 0.0, 0.0);
        tris.push([bl, top_arc[0], top_c]);
        tris.push([bl, top_c, tl]);
        tris.push([tl, top_c, top_arc[n_seg]]);
        for i in 0..n_seg {
            tris.push([top_c, top_arc[i], top_arc[i + 1]]);
        }
        tris.push([b_bl, bot_c, bot_arc[0]]);
        tris.push([b_bl, b_tl, bot_c]);
        tris.push([b_tl, bot_arc[n_seg], bot_c]);
        for i in 0..n_seg {
            tris.push([bot_c, bot_arc[i + 1], bot_arc[i]]);
        }
        for (a, b, c, d) in [
            (b_tl, b_bl, bl, tl),
            (b_bl, bot_arc[0], top_arc[0], bl),
            (bot_arc[n_seg], b_tl, tl, top_arc[n_seg]),
        ] {
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
        for i in 0..n_seg {
            tris.push([bot_arc[i], bot_arc[i + 1], top_arc[i + 1]]);
            tris.push([bot_arc[i], top_arc[i + 1], top_arc[i]]);
        }

        let stl = encode_binary_stl("rounded_bar_silhouette", &tris);
        let doc =
            load_mesh_cad_document("rounded_bar.stl", &stl, &MeshImportOptions::default()).unwrap();
        assert!(doc.bodies.is_empty());
        assert_eq!(doc.meshes.len(), 1);

        let unique_xy: Vec<DVec2> = doc.meshes[0]
            .vertices_mm
            .iter()
            .map(|v| DVec2::new(v.x, v.y))
            .collect();
        let (poly_cw, edge_ids) = try_extract_exact_brep_outer_silhouette(
            &doc,
            doc.meshes[0].id,
            &RigidFrame3::IDENTITY,
            doc.aabb_mm,
            &unique_xy,
        )
        .expect("segmented prismatic STL must hit exact arc-preserving outer-silhouette fast path");

        assert!(poly_cw.closed);
        assert_eq!(edge_ids.len(), 4, "3 lines + 1 exact 180° arc");
        let arc_segs: Vec<_> = poly_cw
            .segments
            .iter()
            .filter(|s| matches!(s, ArcSegment2D::Arc { .. }))
            .collect();
        assert_eq!(
            arc_segs.len(),
            1,
            "outer silhouette must preserve exact arc"
        );
        if let ArcSegment2D::Arc { radius: r, .. } = arc_segs[0] {
            assert!(approx_eq(*r, 10.0, 0.05));
        }
    }
}
