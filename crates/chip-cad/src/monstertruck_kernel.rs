use std::{collections::HashMap, time::Instant};

use chip_math::{ANALYTIC_CLASSIFY_TOL_MM, Aabb3, COINCIDENCE_TOL_MM, DVec3, RigidFrame3};
use monstertruck_io::step::load::{
    ShellHolder, Table,
    step_geometry::{
        BoundedCurve, Conic3D, Curve3D, ElementarySurface, ParametricCurve, ParametricSurface,
        ParametricSurface3D, Point3, SquareMatrix, Surface, Transform, Vector3,
    },
};
use monstertruck_meshing::prelude::*;
use rayon::prelude::*;

use crate::{
    compose::{
        transform_aabb_rigid, transform_curve_rigid, transform_signature_rigid,
        transform_surface_rigid,
    },
    kernel::{CadError, CadKernel},
    model::{
        BRepEdge, BRepFace, BRepLoop, BodyId, CadDocument, CurveKind, EdgeId, EdgePolyline,
        EntitySignatureKind, FaceId, FaceTriangle, GeometricSignature, LoopId, OrientedEdgeUse,
        RenderMesh, RenderVertex, SolidBody, StepLoadDiagnostics, StepUnitKind, SurfaceKind,
    },
    step_assembly::{ShellOccurrence, resolve_step_shell_occurrences},
    step_periodic::{
        sanitize_step_axis2_placements, tessellate_step_shell, trim_bounded_step_edges,
    },
};

/// Maximum number of STEP shells extracted concurrently per bounded-memory batch.
const MAX_BATCH_SHELLS: usize = 16;
/// Maximum total STEP faces allowed across concurrently extracted shells in a single batch.
///
/// Small shells pack up to `MAX_BATCH_SHELLS` concurrently while giant multi-thousand-face
/// shells run solo (still parallelizing across their own edges and faces internally via `rayon`)
/// so multiple multi-thousand-face shells never pile up in RAM simultaneously.
const MAX_BATCH_FACES: usize = 4_000;
/// STEP face count threshold at or below which the requested chord tolerance is used unchanged.
const ADAPTIVE_TOL_FACE_THRESHOLD: usize = 2_500;
/// Upper cap (`mm`) on complexity-scaled viewport tessellation chord tolerance.
const MAX_ADAPTIVE_CHORD_TOL_MM: f64 = 0.50;

/// Partitions an ordered slice of shell face counts into contiguous index ranges (`start..end`)
/// respecting both `max_shells` and `max_faces` budgets while preserving deterministic order.
pub(crate) fn partition_shell_batches(
    shell_face_counts: &[usize],
    max_shells: usize,
    max_faces: usize,
) -> Vec<std::ops::Range<usize>> {
    let max_shells = max_shells.max(1);
    let mut batches = Vec::new();
    let mut start = 0usize;
    let mut current_faces = 0usize;

    for (idx, &faces) in shell_face_counts.iter().enumerate() {
        let current_len = idx - start;
        if current_len > 0
            && (current_len >= max_shells || current_faces.saturating_add(faces) > max_faces)
        {
            batches.push(start..idx);
            start = idx;
            current_faces = 0;
        }
        current_faces = current_faces.saturating_add(faces);
    }

    if start < shell_face_counts.len() {
        batches.push(start..shell_face_counts.len());
    }

    batches
}

/// Computes the effective viewport tessellation chord tolerance (`mm`) for a STEP file with
/// `step_face_count` faces.
///
/// Normal CAM parts (`<= 2,500` faces) preserve `requested_tol_mm` verbatim (clamped to `>= 1e-3`).
/// Massive multi-thousand-face assemblies scale viewport tessellation tolerance smoothly upward
/// (capped at `0.50 mm`, never tightening below `requested_tol_mm`) while keeping exact `f64`
/// analytic B-Rep surfaces and curves completely unaffected.
pub(crate) fn effective_step_chord_tol_mm(requested_tol_mm: f64, step_face_count: usize) -> f64 {
    let base = requested_tol_mm.max(1e-3);
    if step_face_count <= ADAPTIVE_TOL_FACE_THRESHOLD {
        return base;
    }
    let scale = (step_face_count as f64 / ADAPTIVE_TOL_FACE_THRESHOLD as f64).sqrt();
    base.max((base * scale * 2.5).min(MAX_ADAPTIVE_CHORD_TOL_MM))
}

/// Local-indexed extraction output for a single STEP shell prior to deterministic global merging.
#[derive(Clone)]
struct ExtractedShell {
    body_idx: usize,
    step_shell_id: u64,
    step_entity_id: u64,
    display_name: Option<String>,
    occurrence_key: Option<String>,
    edges: Vec<BRepEdge>,
    faces: Vec<BRepFace>,
    loops: Vec<BRepLoop>,
    render_vertices: Vec<RenderVertex>,
    render_indices: Vec<u32>,
    pick_triangles: Vec<FaceTriangle>,
    edge_polylines: Vec<EdgePolyline>,
    body_aabb: Aabb3,
    topology_loss_count: usize,
    dropped_tessellation_faces: usize,
}

/// Pure-Rust ISO 10303-21 STEP kernel powered by `monstertruck`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MonstertruckKernel;

impl CadKernel for MonstertruckKernel {
    fn load_step_bytes(
        &self,
        source_name: &str,
        step_bytes: &[u8],
        chord_tol_mm: f64,
    ) -> Result<CadDocument, CadError> {
        if step_bytes.is_empty() {
            return Err(CadError::EmptyInput);
        }

        let t_total = Instant::now();
        let detected_unit = detect_step_length_unit(step_bytes);
        let unit_scale = detected_unit.scale_to_mm();
        let tol_mm = chord_tol_mm.max(1e-3);

        let t_parse = Instant::now();
        let mut table =
            Table::from_step_bytes(step_bytes).map_err(|e| CadError::StepParse(e.to_string()))?;
        let parse_ms = t_parse.elapsed().as_secs_f64() * 1000.0;

        let t_sanitize = Instant::now();
        sanitize_step_axis2_placements(&mut table);
        let sanitize_ms = t_sanitize.elapsed().as_secs_f64() * 1000.0;

        if table.shell.is_empty() {
            return Err(CadError::NoGeometry);
        }

        // Resolve STEP assembly (`NAUO` + `ITEM_DEFINED_TRANSFORMATION`) or deterministic sorted
        // shell occurrences so BodyId / FaceId / LoopId / EdgeId assignment is 100% deterministic.
        let occurrences = resolve_step_shell_occurrences(&table, unit_scale);
        let step_shell_count = occurrences.len();
        let step_face_count = table.face_surface.len();
        let step_edge_count = table.edge_curve.len();
        let entity_refusals = table.entity_report.total();
        let effective_tol_mm = effective_step_chord_tol_mm(tol_mm, step_face_count);
        let tol_file_units = (effective_tol_mm / unit_scale).max(1e-5);
        let use_fast_planar_for_all = step_face_count > ADAPTIVE_TOL_FACE_THRESHOLD;

        let mut shells_ms = 0.0_f64;
        let merge_ms: f64;

        let (
            bodies,
            faces,
            loops,
            edges,
            render_mesh,
            doc_aabb,
            topology_loss_count,
            dropped_tessellation_faces,
        ) = if let [single_occ] = occurrences.as_slice()
            && single_occ.rigid_transform_mm == RigidFrame3::IDENTITY
            && let Some(step_shell) = table.shell.get(&single_occ.step_shell_id)
        {
            // Single-shell zero-copy fast path: move extracted arenas directly into CadDocument.
            let t_shells = Instant::now();
            let shell = extract_single_shell(
                0,
                single_occ.step_shell_id,
                step_shell,
                &table,
                unit_scale,
                tol_file_units,
                use_fast_planar_for_all,
            )?;
            shells_ms = t_shells.elapsed().as_secs_f64() * 1000.0;

            let t_merge = Instant::now();
            let body_face_ids: Vec<FaceId> =
                (0..shell.faces.len()).map(|i| FaceId(i as u32)).collect();
            let body_edge_ids: Vec<EdgeId> =
                (0..shell.edges.len()).map(|i| EdgeId(i as u32)).collect();
            let doc_aabb = Aabb3::EMPTY.union(&shell.body_aabb);
            let body = SolidBody {
                id: BodyId(shell.body_idx as u32),
                name: format_solid_body_name(
                    single_occ.display_name.as_deref(),
                    shell.body_idx,
                    shell.step_shell_id,
                ),
                step_entity_id: Some(single_occ.step_entity_id),
                occurrence_key: Some(single_occ.occurrence_key.clone()),
                faces: body_face_ids,
                edges: body_edge_ids,
                aabb_mm: shell.body_aabb,
            };
            let render_mesh = RenderMesh {
                vertices: shell.render_vertices,
                indices: shell.render_indices,
                pick_triangles: shell.pick_triangles,
                edge_polylines: shell.edge_polylines,
            };
            merge_ms = t_merge.elapsed().as_secs_f64() * 1000.0;
            (
                vec![body],
                shell.faces,
                shell.loops,
                shell.edges,
                render_mesh,
                doc_aabb,
                shell.topology_loss_count,
                shell.dropped_tessellation_faces,
            )
        } else {
            // Collect unique shell IDs to tessellate each shared CLOSED_SHELL exactly ONCE.
            let mut unique_shell_ids: Vec<u64> = Vec::new();
            let mut use_counts: HashMap<u64, usize> = HashMap::new();
            for occ in &occurrences {
                if table.shell.contains_key(&occ.step_shell_id) {
                    let c = use_counts.entry(occ.step_shell_id).or_insert(0);
                    if *c == 0 {
                        unique_shell_ids.push(occ.step_shell_id);
                    }
                    *c += 1;
                }
            }

            let unique_shells: Vec<(u64, &ShellHolder)> = unique_shell_ids
                .iter()
                .filter_map(|&sid| table.shell.get(&sid).map(|sh| (sid, sh)))
                .collect();
            let shell_face_counts: Vec<usize> = unique_shells
                .iter()
                .map(|(_, step_shell)| step_shell.cfs_faces.len())
                .collect();
            let batches =
                partition_shell_batches(&shell_face_counts, MAX_BATCH_SHELLS, MAX_BATCH_FACES);

            let mut extracted_by_shell: HashMap<u64, ExtractedShell> =
                HashMap::with_capacity(unique_shells.len());
            for range in batches {
                let chunk = &unique_shells[range];
                let t_chunk = Instant::now();
                let batch_extracted = chunk
                    .par_iter()
                    .map(|&(step_shell_id, step_shell)| {
                        extract_single_shell(
                            0,
                            step_shell_id,
                            step_shell,
                            &table,
                            unit_scale,
                            tol_file_units,
                            use_fast_planar_for_all,
                        )
                    })
                    .collect::<Result<Vec<ExtractedShell>, CadError>>()?;
                shells_ms += t_chunk.elapsed().as_secs_f64() * 1000.0;

                for ex in batch_extracted {
                    extracted_by_shell.insert(ex.step_shell_id, ex);
                }
            }

            let t_merge = Instant::now();
            let mut acc = ShellMergeAccumulator::with_shell_capacity(occurrences.len());
            for (body_idx, occ) in occurrences.into_iter().enumerate() {
                let remaining = use_counts.get_mut(&occ.step_shell_id).map(|c| {
                    *c = c.saturating_sub(1);
                    *c
                });
                let shell_opt = if remaining == Some(0) {
                    extracted_by_shell.remove(&occ.step_shell_id)
                } else {
                    extracted_by_shell.get(&occ.step_shell_id).cloned()
                };
                let Some(mut shell) = shell_opt else {
                    continue;
                };
                materialize_shell_occurrence(&mut shell, body_idx, &occ);
                acc.append_shell(shell);
            }
            merge_ms = t_merge.elapsed().as_secs_f64() * 1000.0;

            (
                acc.bodies,
                acc.faces,
                acc.loops,
                acc.edges,
                acc.render_mesh,
                acc.doc_aabb,
                acc.topology_loss_count,
                acc.dropped_tessellation_faces,
            )
        };

        // Free the parsed STEP table immediately before returning (and before CadPicker / TopologyGraph build).
        drop(table);

        if render_mesh.indices.is_empty() {
            return Err(CadError::EmptyTessellation);
        }

        let load_diagnostics = StepLoadDiagnostics {
            requested_chord_tol_mm: tol_mm,
            effective_chord_tol_mm: effective_tol_mm,
            total_step_faces: step_face_count,
            refused_step_entities: entity_refusals,
            topology_loss_count,
            dropped_tessellation_faces,
        };

        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
        tracing::debug!(
            source = source_name,
            parse_ms = format_args!("{parse_ms:.2}"),
            sanitize_ms = format_args!("{sanitize_ms:.2}"),
            shells_ms = format_args!("{shells_ms:.2}"),
            merge_ms = format_args!("{merge_ms:.2}"),
            total_ms = format_args!("{total_ms:.2}"),
            effective_tol_mm = format_args!("{effective_tol_mm:.4}"),
            step_shells = step_shell_count,
            step_faces = step_face_count,
            step_edges = step_edge_count,
            refused_step_entities = entity_refusals,
            topology_loss_count,
            dropped_tessellation_faces,
            bodies = bodies.len(),
            faces = faces.len(),
            edges = edges.len(),
            triangles = render_mesh.pick_triangles.len(),
            "loaded STEP document"
        );

        Ok(CadDocument {
            source_name: source_name.to_string(),
            detected_unit,
            bodies,
            meshes: Vec::new(),
            faces,
            loops,
            edges,
            aabb_mm: doc_aabb,
            render_mesh,
            load_diagnostics: Some(load_diagnostics),
            composed_provenance: None,
        })
    }
}

/// Converts, trims, tessellates, and extracts B-Rep topology & viewport meshes for a
/// single STEP shell using local 0-based indices (`FaceId`, `LoopId`, `EdgeId`, render
/// vertex indices) so multiple shells can execute in parallel with zero contention.
fn extract_single_shell(
    body_idx: usize,
    step_shell_id: u64,
    step_shell: &ShellHolder,
    table: &Table,
    unit_scale: f64,
    tol_file_units: f64,
    use_fast_planar_for_all: bool,
) -> Result<ExtractedShell, CadError> {
    let body_id = BodyId(body_idx as u32);
    let (mut trimmed, shell_report) = table
        .to_compressed_trimmed_shell_reported(step_shell)
        .map_err(|e| CadError::TopologyConversion {
            shell_id: step_shell_id,
            detail: e.to_string(),
        })?;
    let topology_loss_count = shell_report.total_lost();

    trim_bounded_step_edges(&mut trimmed, unit_scale);
    let meshed = tessellate_step_shell(&trimmed, tol_file_units, use_fast_planar_for_all);

    let mut edges = Vec::with_capacity(trimmed.edges.len());
    let mut edge_polylines = Vec::with_capacity(trimmed.edges.len());
    for (local_e_idx, comp_edge) in trimmed.edges.iter().enumerate() {
        let edge_id = EdgeId(local_e_idx as u32);

        let poly_pts: Vec<DVec3> = meshed
            .edges
            .get(local_e_idx)
            .map(|me| {
                me.curve
                    .iter()
                    .map(|pt| pt_to_dvec3(*pt) * unit_scale)
                    .collect()
            })
            .unwrap_or_default();

        let curve_kind = classify_curve_3d(&comp_edge.curve, unit_scale);
        let length_mm = polyline_length(&poly_pts);
        let edge_aabb = Aabb3::from_points(poly_pts.iter().copied());
        let sig = build_edge_signature(&curve_kind, &poly_pts, length_mm, edge_aabb);

        if !poly_pts.is_empty() {
            edge_polylines.push(EdgePolyline {
                edge_id,
                points_mm: poly_pts,
            });
        }

        edges.push(BRepEdge {
            id: edge_id,
            body_id,
            curve: curve_kind,
            length_mm,
            aabb_mm: edge_aabb,
            adjacent_faces: Vec::new(),
            loops: Vec::new(),
            signature: sig,
        });
    }

    let mut shell_est_verts = 0usize;
    let mut shell_est_tris = 0usize;
    for mf in &meshed.faces {
        if let Some(poly) = mf.surface.as_ref() {
            shell_est_verts += poly.positions().len();
            shell_est_tris += poly.faces().triangle_iter().len();
        }
    }

    let mut faces = Vec::with_capacity(trimmed.faces.len());
    let mut loops = Vec::new();
    let mut render_vertices = Vec::with_capacity(shell_est_verts);
    let mut render_indices = Vec::with_capacity(shell_est_tris * 3);
    let mut pick_triangles = Vec::with_capacity(shell_est_tris);

    let mut meshed_faces = meshed.faces.into_iter();
    let mut face_vert_map: std::collections::HashMap<(usize, usize), u32> =
        std::collections::HashMap::new();
    let mut body_aabb = Aabb3::EMPTY;
    let mut dropped_tessellation_faces = 0usize;

    for (local_f_idx, comp_face) in trimmed.faces.iter().enumerate() {
        let face_id = FaceId(local_f_idx as u32);
        let meshed_surface = meshed_faces.next().and_then(|f| f.surface);

        // Extract tessellated polygon mesh for this specific face without cloning.
        let mut face_aabb = Aabb3::EMPTY;
        let mut face_area_mm2 = 0.0_f64;
        let mut weighted_centroid = DVec3::ZERO;
        let mut exact_samples: Vec<(DVec3, DVec3)> = Vec::new();
        let mut face_tri_count = 0usize;

        if let Some(mut poly) = meshed_surface {
            if !comp_face.orientation {
                poly.invert();
            }
            let positions = poly.positions();
            let normals = poly.normals();
            face_vert_map.clear();
            face_vert_map.reserve(positions.len());

            for tri in poly.faces().triangle_iter() {
                face_tri_count += 1;
                let p0 = pt_to_dvec3(positions[tri[0].pos]) * unit_scale;
                let p1 = pt_to_dvec3(positions[tri[1].pos]) * unit_scale;
                let p2 = pt_to_dvec3(positions[tri[2].pos]) * unit_scale;

                face_aabb.extend_point(p0);
                face_aabb.extend_point(p1);
                face_aabb.extend_point(p2);

                let cross = (p1 - p0).cross(p2 - p0);
                let tri_area = 0.5 * cross.length();
                face_area_mm2 += tri_area;
                weighted_centroid += (p0 + p1 + p2) * (tri_area / 3.0);

                let fallback_n = cross.try_normalize().unwrap_or(DVec3::Z);
                let resolve_n = |nor_opt: Option<usize>| -> (DVec3, Option<usize>) {
                    if let Some(idx) = nor_opt
                        && let Some(v) = normals.as_slice().get(idx).copied()
                        && let Some(unit) = vec_to_dvec3(v).try_normalize()
                    {
                        (unit, Some(idx))
                    } else {
                        (fallback_n, None)
                    }
                };
                let (n0, n0_idx) = resolve_n(tri[0].nor);
                let (n1, n1_idx) = resolve_n(tri[1].nor);
                let (n2, n2_idx) = resolve_n(tri[2].nor);

                if exact_samples.len() < 48 {
                    exact_samples.push((p0, n0));
                    exact_samples.push((p1, n1));
                    exact_samples.push((p2, n2));
                }

                let mut push_vert =
                    |pos_idx: usize, nor_idx: Option<usize>, p: DVec3, n: DVec3| -> u32 {
                        if let Some(ni) = nor_idx {
                            *face_vert_map.entry((pos_idx, ni)).or_insert_with(|| {
                                let idx = render_vertices.len() as u32;
                                render_vertices.push(RenderVertex {
                                    position_mm: [p.x as f32, p.y as f32, p.z as f32],
                                    normal: [n.x as f32, n.y as f32, n.z as f32],
                                    face_id: face_id.0,
                                });
                                idx
                            })
                        } else {
                            let idx = render_vertices.len() as u32;
                            render_vertices.push(RenderVertex {
                                position_mm: [p.x as f32, p.y as f32, p.z as f32],
                                normal: [n.x as f32, n.y as f32, n.z as f32],
                                face_id: face_id.0,
                            });
                            idx
                        }
                    };
                let i0 = push_vert(tri[0].pos, n0_idx, p0, n0);
                let i1 = push_vert(tri[1].pos, n1_idx, p1, n1);
                let i2 = push_vert(tri[2].pos, n2_idx, p2, n2);
                render_indices.extend_from_slice(&[i0, i1, i2]);

                pick_triangles.push(FaceTriangle {
                    face_id,
                    v0_mm: p0,
                    v1_mm: p1,
                    v2_mm: p2,
                });
            }
        }
        if face_tri_count == 0 {
            dropped_tessellation_faces += 1;
        }

        let centroid_mm = if face_area_mm2 > 1e-12 {
            weighted_centroid / face_area_mm2
        } else {
            face_aabb.center()
        };

        let surface_kind = classify_surface(
            &comp_face.surface,
            comp_face.orientation,
            unit_scale,
            centroid_mm,
            &exact_samples,
        );

        // Extract outer & inner boundary loops; identify outer loop by largest bounding box diagonal.
        let mut wire_loop_ids = Vec::with_capacity(comp_face.boundaries.len());
        let mut max_diag = -1.0_f64;
        let mut outer_idx = 0_usize;

        let mut pending_loops = Vec::with_capacity(comp_face.boundaries.len());
        for (w_idx, wire) in comp_face.boundaries.iter().enumerate() {
            let mut loop_aabb = Aabb3::EMPTY;
            let mut loop_len = 0.0_f64;
            let mut uses = Vec::with_capacity(wire.len());

            for edge_use in wire {
                let local_edge_idx = edge_use.index;
                let edge_id = EdgeId(local_edge_idx as u32);
                uses.push(OrientedEdgeUse {
                    edge_id,
                    forward: edge_use.orientation,
                });
                if let Some(edge_rec) = edges.get(local_edge_idx) {
                    loop_aabb = loop_aabb.union(&edge_rec.aabb_mm);
                    loop_len += edge_rec.length_mm;
                }
            }
            let diag = loop_aabb.diagonal();
            if diag > max_diag {
                max_diag = diag;
                outer_idx = w_idx;
            }
            pending_loops.push((uses, loop_aabb, loop_len));
        }

        let normal_hint = match surface_kind {
            SurfaceKind::Plane { normal, .. } => normal,
            SurfaceKind::Cylinder { axis_dir, .. } => axis_dir,
            SurfaceKind::Cone { axis_dir, .. } => axis_dir,
            SurfaceKind::Torus { axis_dir, .. } => axis_dir,
            SurfaceKind::OtherNurbs => DVec3::Z,
        };

        for (w_idx, (uses, loop_aabb, loop_len)) in pending_loops.into_iter().enumerate() {
            let loop_id = LoopId(loops.len() as u32);
            let is_outer = w_idx == outer_idx;
            for u in &uses {
                if let Some(edge_rec) = edges.get_mut(u.edge_id.0 as usize) {
                    if !edge_rec.adjacent_faces.contains(&face_id) {
                        edge_rec.adjacent_faces.push(face_id);
                    }
                    if !edge_rec.loops.contains(&loop_id) {
                        edge_rec.loops.push(loop_id);
                    }
                }
            }
            loops.push(BRepLoop {
                id: loop_id,
                face_id,
                is_outer,
                edges: uses,
                signature: GeometricSignature {
                    kind: EntitySignatureKind::EdgeLoop,
                    normal_or_axis: normal_hint,
                    centroid_mm: loop_aabb.center(),
                    characteristic_measure: loop_len,
                    aabb_mm: loop_aabb,
                },
            });
            wire_loop_ids.push((loop_id, is_outer));
        }

        let outer_loop = wire_loop_ids
            .iter()
            .find(|(_, is_out)| *is_out)
            .map(|(id, _)| *id);
        let inner_loops = wire_loop_ids
            .into_iter()
            .filter(|(_, is_out)| !*is_out)
            .map(|(id, _)| id)
            .collect();

        body_aabb = body_aabb.union(&face_aabb);
        let face_sig = build_face_signature(&surface_kind, centroid_mm, face_area_mm2, face_aabb);

        faces.push(BRepFace {
            id: face_id,
            body_id,
            surface: surface_kind,
            area_mm2: face_area_mm2,
            aabb_mm: face_aabb,
            outer_loop,
            inner_loops,
            signature: face_sig,
        });
    }

    Ok(ExtractedShell {
        body_idx,
        step_shell_id,
        step_entity_id: step_shell_id,
        display_name: None,
        occurrence_key: None,
        edges,
        faces,
        loops,
        render_vertices,
        render_indices,
        pick_triangles,
        edge_polylines,
        body_aabb,
        topology_loss_count,
        dropped_tessellation_faces,
    })
}

/// Assigns occurrence metadata (`body_idx`, `step_entity_id`, `display_name`, `occurrence_key`)
/// and applies `occ.rigid_transform_mm` in exact `f64` millimeters when non-identity.
fn materialize_shell_occurrence(
    shell: &mut ExtractedShell,
    body_idx: usize,
    occ: &ShellOccurrence,
) {
    let body_id = BodyId(body_idx as u32);
    shell.body_idx = body_idx;
    shell.step_entity_id = occ.step_entity_id;
    shell.display_name = occ.display_name.clone();
    shell.occurrence_key = Some(occ.occurrence_key.clone());

    for f in &mut shell.faces {
        f.body_id = body_id;
    }
    for e in &mut shell.edges {
        e.body_id = body_id;
    }

    let xf = occ.rigid_transform_mm;
    if xf == RigidFrame3::IDENTITY {
        return;
    }

    for v in &mut shell.render_vertices {
        let p = xf.local_to_world_point(DVec3::new(
            f64::from(v.position_mm[0]),
            f64::from(v.position_mm[1]),
            f64::from(v.position_mm[2]),
        ));
        let n = xf
            .local_to_world_dir(DVec3::new(
                f64::from(v.normal[0]),
                f64::from(v.normal[1]),
                f64::from(v.normal[2]),
            ))
            .normalize_or_zero();
        v.position_mm = [p.x as f32, p.y as f32, p.z as f32];
        v.normal = [n.x as f32, n.y as f32, n.z as f32];
    }

    let mut face_aabbs: HashMap<FaceId, Aabb3> = HashMap::new();
    for t in &mut shell.pick_triangles {
        t.v0_mm = xf.local_to_world_point(t.v0_mm);
        t.v1_mm = xf.local_to_world_point(t.v1_mm);
        t.v2_mm = xf.local_to_world_point(t.v2_mm);
        let entry = face_aabbs.entry(t.face_id).or_insert(Aabb3::EMPTY);
        entry.extend_point(t.v0_mm);
        entry.extend_point(t.v1_mm);
        entry.extend_point(t.v2_mm);
    }

    let mut edge_aabbs: HashMap<EdgeId, Aabb3> = HashMap::new();
    for ep in &mut shell.edge_polylines {
        let entry = edge_aabbs.entry(ep.edge_id).or_insert(Aabb3::EMPTY);
        for p in &mut ep.points_mm {
            *p = xf.local_to_world_point(*p);
            entry.extend_point(*p);
        }
    }

    for e in &mut shell.edges {
        e.curve = transform_curve_rigid(e.curve, &xf);
        e.aabb_mm = edge_aabbs
            .get(&e.id)
            .copied()
            .filter(|b| b.is_valid())
            .unwrap_or_else(|| transform_aabb_rigid(e.aabb_mm, &xf));
        e.signature = transform_signature_rigid(&e.signature, &xf, e.aabb_mm);
    }

    for lp in &mut shell.loops {
        let mut lp_aabb = Aabb3::EMPTY;
        for u in &lp.edges {
            if let Some(e) = shell.edges.get(u.edge_id.0 as usize) {
                lp_aabb = lp_aabb.union(&e.aabb_mm);
            }
        }
        if !lp_aabb.is_valid() {
            lp_aabb = transform_aabb_rigid(lp.signature.aabb_mm, &xf);
        }
        lp.signature = transform_signature_rigid(&lp.signature, &xf, lp_aabb);
    }

    let mut body_aabb = Aabb3::EMPTY;
    for f in &mut shell.faces {
        f.surface = transform_surface_rigid(f.surface, &xf);
        f.aabb_mm = face_aabbs
            .get(&f.id)
            .copied()
            .filter(|b| b.is_valid())
            .unwrap_or_else(|| transform_aabb_rigid(f.aabb_mm, &xf));
        f.signature = transform_signature_rigid(&f.signature, &xf, f.aabb_mm);
        body_aabb = body_aabb.union(&f.aabb_mm);
    }
    shell.body_aabb = if body_aabb.is_valid() {
        body_aabb
    } else {
        transform_aabb_rigid(shell.body_aabb, &xf)
    };
}

/// Incremental deterministic accumulator that appends locally-indexed [`ExtractedShell`]s
/// directly into unified document arenas as each bounded parallel batch completes.
struct ShellMergeAccumulator {
    bodies: Vec<SolidBody>,
    faces: Vec<BRepFace>,
    loops: Vec<BRepLoop>,
    edges: Vec<BRepEdge>,
    render_mesh: RenderMesh,
    doc_aabb: Aabb3,
    topology_loss_count: usize,
    dropped_tessellation_faces: usize,
}

impl ShellMergeAccumulator {
    fn with_shell_capacity(shell_count: usize) -> Self {
        Self {
            bodies: Vec::with_capacity(shell_count),
            faces: Vec::new(),
            loops: Vec::new(),
            edges: Vec::new(),
            render_mesh: RenderMesh::default(),
            doc_aabb: Aabb3::EMPTY,
            topology_loss_count: 0,
            dropped_tessellation_faces: 0,
        }
    }

    fn append_shell(&mut self, shell: ExtractedShell) {
        let base_edge_offset = self.edges.len() as u32;
        let base_face_offset = self.faces.len() as u32;
        let base_loop_offset = self.loops.len() as u32;
        let base_vert_offset = self.render_mesh.vertices.len() as u32;

        let body_edge_ids: Vec<EdgeId> = (0..shell.edges.len())
            .map(|i| EdgeId(base_edge_offset + i as u32))
            .collect();
        let body_face_ids: Vec<FaceId> = (0..shell.faces.len())
            .map(|i| FaceId(base_face_offset + i as u32))
            .collect();

        self.edges.reserve(shell.edges.len());
        for mut edge in shell.edges {
            edge.id.0 += base_edge_offset;
            for fid in &mut edge.adjacent_faces {
                fid.0 += base_face_offset;
            }
            for lid in &mut edge.loops {
                lid.0 += base_loop_offset;
            }
            self.edges.push(edge);
        }

        self.render_mesh
            .edge_polylines
            .reserve(shell.edge_polylines.len());
        for mut poly in shell.edge_polylines {
            poly.edge_id.0 += base_edge_offset;
            self.render_mesh.edge_polylines.push(poly);
        }

        self.loops.reserve(shell.loops.len());
        for mut lp in shell.loops {
            lp.id.0 += base_loop_offset;
            lp.face_id.0 += base_face_offset;
            for u in &mut lp.edges {
                u.edge_id.0 += base_edge_offset;
            }
            self.loops.push(lp);
        }

        self.faces.reserve(shell.faces.len());
        for mut face in shell.faces {
            face.id.0 += base_face_offset;
            if let Some(ref mut lid) = face.outer_loop {
                lid.0 += base_loop_offset;
            }
            for lid in &mut face.inner_loops {
                lid.0 += base_loop_offset;
            }
            self.faces.push(face);
        }

        self.render_mesh
            .vertices
            .reserve(shell.render_vertices.len());
        for mut v in shell.render_vertices {
            v.face_id += base_face_offset;
            self.render_mesh.vertices.push(v);
        }
        self.render_mesh.indices.reserve(shell.render_indices.len());
        for idx in shell.render_indices {
            self.render_mesh.indices.push(idx + base_vert_offset);
        }
        self.render_mesh
            .pick_triangles
            .reserve(shell.pick_triangles.len());
        for mut tri in shell.pick_triangles {
            tri.face_id.0 += base_face_offset;
            self.render_mesh.pick_triangles.push(tri);
        }

        self.doc_aabb = self.doc_aabb.union(&shell.body_aabb);
        self.topology_loss_count += shell.topology_loss_count;
        self.dropped_tessellation_faces += shell.dropped_tessellation_faces;
        self.bodies.push(SolidBody {
            id: BodyId(shell.body_idx as u32),
            name: format_solid_body_name(
                shell.display_name.as_deref(),
                shell.body_idx,
                shell.step_shell_id,
            ),
            step_entity_id: Some(shell.step_entity_id),
            occurrence_key: shell.occurrence_key,
            faces: body_face_ids,
            edges: body_edge_ids,
            aabb_mm: shell.body_aabb,
        });
    }
}

fn format_solid_body_name(
    display_name: Option<&str>,
    body_idx: usize,
    step_shell_id: u64,
) -> String {
    match display_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(label) if label.contains('#') => label.to_string(),
        Some(label) => format!("{label} (#{step_shell_id})"),
        None => format!("Solid Body {} (#{})", body_idx + 1, step_shell_id),
    }
}

/// Scans ISO 10303-21 STEP text for `CONVERSION_BASED_UNIT('INCH'...)` or `SI_UNIT(<prefix>, .METRE.)`.
fn detect_step_length_unit(step_bytes: &[u8]) -> StepUnitKind {
    let ascii_upper: String = step_bytes
        .iter()
        .take(256 * 1024)
        .map(|&b| (b as char).to_ascii_uppercase())
        .collect();

    if ascii_upper.contains("CONVERSION_BASED_UNIT") && ascii_upper.contains("'INCH'") {
        return StepUnitKind::Inch;
    }
    if let Some(pos) = ascii_upper.find(".METRE.") {
        let start = pos.saturating_sub(48);
        let window = &ascii_upper[start..pos];
        if window.contains(".MILLI.") {
            return StepUnitKind::Millimeter;
        }
        if window.contains(".CENTI.") {
            return StepUnitKind::Centimeter;
        }
        if window.contains("SI_UNIT($,") || window.contains("SI_UNIT( $,") {
            return StepUnitKind::Meter;
        }
    }
    StepUnitKind::Millimeter
}

#[inline]
fn pt_to_dvec3(p: Point3) -> DVec3 {
    DVec3::new(p.x, p.y, p.z)
}

#[inline]
fn vec_to_dvec3(v: Vector3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

fn polyline_length(pts: &[DVec3]) -> f64 {
    pts.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Recognizes analytic `Line` and `CircleArc` curves within `ANALYTIC_CLASSIFY_TOL_MM`,
/// even when represented as `SurfaceCurve`s or rational degree-2 B-splines/NURBS.
fn classify_curve_3d(curve: &Curve3D, unit_scale: f64) -> CurveKind {
    // Fast path 1: explicit STEP `LINE` (0 parametric evaluations)
    if let Curve3D::Line(line) = curve {
        let start_mm = pt_to_dvec3(line.0) * unit_scale;
        let end_mm = pt_to_dvec3(line.1) * unit_scale;
        if start_mm.is_finite()
            && end_mm.is_finite()
            && (end_mm - start_mm).length() > COINCIDENCE_TOL_MM
        {
            return CurveKind::Line { start_mm, end_mm };
        }
        return CurveKind::OtherNurbs;
    }

    // Fast path 2: explicit STEP `CIRCLE` (represented as equal-radius orthogonal `Conic3D::Ellipse`)
    if let Curve3D::Conic(Conic3D::Ellipse(ellipse)) = curve {
        let (t0, t1) = ellipse.range_tuple();
        let sweep = (t1 - t0).abs();
        if !t0.is_finite() || !t1.is_finite() || sweep < 1e-12 {
            return CurveKind::OtherNurbs;
        }
        let mat = ellipse.transform();
        let is_affine = (mat[0][3].abs() + mat[1][3].abs() + mat[2][3].abs()) < 1e-12
            && (mat[3][3] - 1.0).abs() < 1e-12;
        if is_affine && sweep <= std::f64::consts::TAU + 1e-6 {
            let center_mm =
                pt_to_dvec3(mat.transform_point(Point3::new(0.0, 0.0, 0.0))) * unit_scale;
            let axis_x_mm =
                vec_to_dvec3(mat.transform_vector(Vector3::new(1.0, 0.0, 0.0))) * unit_scale;
            let axis_y_mm =
                vec_to_dvec3(mat.transform_vector(Vector3::new(0.0, 1.0, 0.0))) * unit_scale;
            let rx = axis_x_mm.length();
            let ry = axis_y_mm.length();
            let radius_mm = 0.5 * (rx + ry);
            let axis_dot = axis_x_mm.dot(axis_y_mm).abs();
            let is_circular = center_mm.is_finite()
                && rx.is_finite()
                && ry.is_finite()
                && radius_mm > COINCIDENCE_TOL_MM
                && radius_mm < 1e7
                && (rx - ry).abs() <= ANALYTIC_CLASSIFY_TOL_MM
                && axis_dot <= ANALYTIC_CLASSIFY_TOL_MM * radius_mm
                && axis_dot <= 1e-6 * rx * ry;
            if is_circular {
                // Keep exact line-first parity for microscopic slivers whose sagitta is within tolerance.
                let sagitta_large_enough = sweep >= std::f64::consts::PI
                    || radius_mm * (1.0 - (0.5 * sweep).cos()) > ANALYTIC_CLASSIFY_TOL_MM * 2.0;
                let orient_sign = if ellipse.orientation() {
                    (t1 - t0).signum()
                } else {
                    -(t1 - t0).signum()
                };
                if sagitta_large_enough
                    && let Some(oriented_normal) =
                        (axis_x_mm.cross(axis_y_mm) * orient_sign).try_normalize()
                {
                    let (u_start, u_end) = if ellipse.orientation() {
                        (t0, t1)
                    } else {
                        (t1, t0)
                    };
                    let start_mm =
                        center_mm + axis_x_mm * u_start.cos() + axis_y_mm * u_start.sin();
                    let end_mm = center_mm + axis_x_mm * u_end.cos() + axis_y_mm * u_end.sin();
                    let is_full_circle = start_mm.distance(end_mm) <= COINCIDENCE_TOL_MM;
                    return CurveKind::CircleArc {
                        center_mm,
                        normal: oriented_normal,
                        radius_mm,
                        start_mm,
                        end_mm,
                        is_full_circle,
                    };
                }
            }
        }
    }

    let (t0, t1) = curve.range_tuple();
    if !t0.is_finite() || !t1.is_finite() || (t1 - t0).abs() < 1e-12 {
        return CurveKind::OtherNurbs;
    }

    const SAMPLES: usize = 17;
    let mut pts = [DVec3::ZERO; SAMPLES];
    for (i, slot) in pts.iter_mut().enumerate() {
        let u = i as f64 / (SAMPLES - 1) as f64;
        let t = t0 + (t1 - t0) * u;
        *slot = pt_to_dvec3(curve.subs(t)) * unit_scale;
    }

    let start_mm = pts[0];
    let end_mm = pts[SAMPLES - 1];
    let chord = end_mm - start_mm;
    let chord_len = chord.length();

    // 1. Line test (only if endpoints aren't closed onto each other)
    if chord_len > COINCIDENCE_TOL_MM {
        let dir = chord / chord_len;
        let is_line = pts[1..SAMPLES - 1].iter().all(|&p| {
            let v = p - start_mm;
            let perp = v - dir * v.dot(dir);
            perp.length() <= ANALYTIC_CLASSIFY_TOL_MM
        });
        if is_line {
            return CurveKind::Line { start_mm, end_mm };
        }
    }

    // 2. Circle / Circular Arc test via 3 well-separated sample points
    let p_a = pts[0];
    let p_b = pts[5];
    let p_c = pts[11];
    if let Some((center_mm, normal, radius_mm)) = chip_math::circumcircle_3d(p_a, p_b, p_c)
        && radius_mm > COINCIDENCE_TOL_MM
        && radius_mm < 1e7
    {
        let all_on_circle = pts.iter().all(|&p| {
            let rel = p - center_mm;
            let plane_err = rel.dot(normal).abs();
            let rad_err = (rel.length() - radius_mm).abs();
            plane_err <= ANALYTIC_CLASSIFY_TOL_MM * 5.0 && rad_err <= ANALYTIC_CLASSIFY_TOL_MM * 5.0
        });
        if all_on_circle {
            let is_full_circle = start_mm.distance(end_mm) <= COINCIDENCE_TOL_MM;
            // Orient normal consistently with curve traversal `(p_a - center) x (p_b - center)`
            let oriented_normal = ((p_a - center_mm).cross(p_b - center_mm))
                .try_normalize()
                .unwrap_or(normal);
            return CurveKind::CircleArc {
                center_mm,
                normal: oriented_normal,
                radius_mm,
                start_mm,
                end_mm,
                is_full_circle,
            };
        }
    }

    CurveKind::OtherNurbs
}

/// Classifies a B-Rep surface into `Plane`, `Cylinder` (with internal hole vs external boss flag!),
/// `Cone`, `Torus`, or `OtherNurbs`.
fn classify_surface(
    surface: &Surface,
    face_orientation: bool,
    unit_scale: f64,
    centroid_mm: DVec3,
    samples: &[(DVec3, DVec3)],
) -> SurfaceKind {
    let orient_sign = if face_orientation { 1.0 } else { -1.0 };

    // 1. Fast paths for explicit STEP elementary surfaces (O(1), avoiding O(N²) sample fitting)
    match surface {
        Surface::ElementarySurface(ElementarySurface::Plane(plane)) => {
            let n = vec_to_dvec3(plane.normal()) * orient_sign;
            if let Some(normal) = n.try_normalize() {
                return SurfaceKind::Plane {
                    origin_mm: centroid_mm,
                    normal,
                };
            }
        }
        Surface::ElementarySurface(ElementarySurface::CylindricalSurface(cyl)) => {
            let rev = cyl.entity();
            let mat = cyl.transform();
            let det = mat.determinant();
            let axis_pt_mm = pt_to_dvec3(mat.transform_point(rev.origin())) * unit_scale;
            if det.is_finite()
                && det.abs() > 1e-12
                && axis_pt_mm.is_finite()
                && let Some(raw_axis) =
                    vec_to_dvec3(mat.transform_vector(rev.axis())).try_normalize()
            {
                let axis_dir = canonicalize_axis_dir(raw_axis);
                let p_surf_mm = pt_to_dvec3(cyl.evaluate(0.0, 0.0)) * unit_scale;
                let rel = p_surf_mm - axis_pt_mm;
                let radial = rel - axis_dir * rel.dot(axis_dir);
                let radius_mm = radial.length();
                if (COINCIDENCE_TOL_MM..=1e7).contains(&radius_mm) {
                    let n_surf = vec_to_dvec3(cyl.normal(0.0, 0.0)) * orient_sign;
                    if n_surf.is_finite() {
                        let is_internal = n_surf.dot(radial) < 0.0;
                        let axis_origin_mm = if centroid_mm.is_finite() {
                            axis_pt_mm + axis_dir * (centroid_mm - axis_pt_mm).dot(axis_dir)
                        } else {
                            axis_pt_mm
                        };
                        return SurfaceKind::Cylinder {
                            axis_origin_mm,
                            axis_dir,
                            radius_mm,
                            is_internal,
                        };
                    }
                }
            }
        }
        Surface::ElementarySurface(ElementarySurface::ConicalSurface(cone)) => {
            let mat = cone.transform();
            let axis_dir = DVec3::new(mat[2][0], mat[2][1], mat[2][2])
                .try_normalize()
                .unwrap_or(DVec3::Z);
            let apex_mm = DVec3::new(mat[3][0], mat[3][1], mat[3][2]) * unit_scale;
            return SurfaceKind::Cone {
                apex_mm,
                axis_dir,
                half_angle_rad: std::f64::consts::FRAC_PI_4,
            };
        }
        Surface::ElementarySurface(ElementarySurface::ToroidalSurface(torus)) => {
            let mat = torus.transform();
            let axis_dir = DVec3::new(mat[2][0], mat[2][1], mat[2][2])
                .try_normalize()
                .unwrap_or(DVec3::Z);
            let center_mm = DVec3::new(mat[3][0], mat[3][1], mat[3][2]) * unit_scale;
            let inner = torus.entity();
            return SurfaceKind::Torus {
                center_mm,
                axis_dir,
                major_radius_mm: inner.large_radius() * unit_scale,
                minor_radius_mm: inner.small_radius() * unit_scale,
            };
        }
        _ => {}
    }

    // 2. Sample-based fallback for non-elementary surfaces (B-spline, NURBS, Extruded, Revolved)
    //    or degenerate elementary placements.
    if samples.len() >= 3 {
        // Analytic Plane test over exact surface-evaluated trimmed vertices & normals
        let (p0, n0) = samples[0];
        let is_planar = samples.iter().all(|&(p, n)| {
            n.dot(n0) >= 1.0 - 1e-6 && (p - p0).dot(n0).abs() <= ANALYTIC_CLASSIFY_TOL_MM * 10.0
        });
        if is_planar {
            return SurfaceKind::Plane {
                origin_mm: centroid_mm,
                normal: n0,
            };
        }

        // Analytic Cylinder test (handles ExtrusionSurface of arcs and NURBS cylinders)
        if let Some(cyl) = try_fit_cylinder(samples) {
            return cyl;
        }
    }

    SurfaceKind::OtherNurbs
}

/// Parameterization-independent 3D cylinder recognizer.
///
/// On a cylinder of radius `R` and unit axis `A`:
/// - Every outward normal `n_i` is perpendicular to `A` (`n_i · A == 0`).
/// - For an **internal hole** (outward solid normal points *inward* toward axis), `p_i + R * n_i`
///   collapses onto the axis line!
/// - For an **external boss/fillet** (outward solid normal points *away* from axis), `p_i - R * n_i`
///   collapses onto the axis line!
fn try_fit_cylinder(samples: &[(DVec3, DVec3)]) -> Option<SurfaceKind> {
    // Find a pair of normals with maximal cross product to determine cylinder axis A
    let mut best_cross = DVec3::ZERO;
    let mut best_len_sq = 0.0_f64;
    for i in 0..samples.len() {
        for j in (i + 1)..samples.len() {
            let c = samples[i].1.cross(samples[j].1);
            let lsq = c.length_squared();
            if lsq > best_len_sq {
                best_len_sq = lsq;
                best_cross = c;
            }
        }
    }
    if best_len_sq < 1e-6 {
        return None;
    }
    let axis_dir = canonicalize_axis_dir(best_cross / best_len_sq.sqrt());

    // All normals must be orthogonal to `axis_dir`
    if samples.iter().any(|&(_, n)| n.dot(axis_dir).abs() > 1e-4) {
        return None;
    }

    // Project points & normals onto the 2D plane orthogonal to `axis_dir`:
    // Solve `q_i = p_perp_i + signed_r * n_i ≈ c_perp` via least squares over `signed_r`:
    // For pairs (0, i): `(p_perp_i - p_perp_0) + signed_r * (n_i - n_0) = 0`
    // => `signed_r = - sum((dp · dn)) / sum((dn · dn))`
    let project_perp = |v: DVec3| v - axis_dir * v.dot(axis_dir);
    let p0 = project_perp(samples[0].0);
    let n0 = project_perp(samples[0].1);

    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for &(pi, ni) in &samples[1..] {
        let dp = project_perp(pi) - p0;
        let dn = project_perp(ni) - n0;
        num -= dp.dot(dn);
        den += dn.dot(dn);
    }
    if den < 1e-8 {
        return None;
    }
    let signed_r = num / den;
    let radius_mm = signed_r.abs();
    if !(COINCIDENCE_TOL_MM..=1e7).contains(&radius_mm) {
        return None;
    }

    // Compute mean axis point in 3D (projected onto centroid height along axis)
    let mut axis_perp_sum = DVec3::ZERO;
    let mut axial_t_sum = 0.0_f64;
    for &(pi, ni) in samples {
        axis_perp_sum += project_perp(pi) + project_perp(ni) * signed_r;
        axial_t_sum += pi.dot(axis_dir);
    }
    let inv_len = 1.0 / (samples.len() as f64);
    let axis_perp = axis_perp_sum * inv_len;
    let mean_t = axial_t_sum * inv_len;

    let max_scatter = samples
        .iter()
        .map(|&(pi, ni)| {
            let cand = project_perp(pi) + project_perp(ni) * signed_r;
            cand.distance(axis_perp)
        })
        .fold(0.0_f64, f64::max);

    if max_scatter > ANALYTIC_CLASSIFY_TOL_MM * 10.0 {
        return None;
    }

    let axis_origin_mm = axis_perp + axis_dir * mean_t;
    let is_internal = signed_r > 0.0;

    Some(SurfaceKind::Cylinder {
        axis_origin_mm,
        axis_dir,
        radius_mm,
        is_internal,
    })
}

/// Canonicalizes an unsigned axis direction (+Z preferred, then +X, then +Y) for deterministic signatures.
fn canonicalize_axis_dir(axis_dir: DVec3) -> DVec3 {
    if axis_dir.z < -1e-6
        || (axis_dir.z.abs() <= 1e-6 && axis_dir.x < -1e-6)
        || (axis_dir.z.abs() <= 1e-6 && axis_dir.x.abs() <= 1e-6 && axis_dir.y < 0.0)
    {
        -axis_dir
    } else {
        axis_dir
    }
}

fn build_face_signature(
    surface: &SurfaceKind,
    centroid_mm: DVec3,
    area_mm2: f64,
    aabb_mm: Aabb3,
) -> GeometricSignature {
    match *surface {
        SurfaceKind::Plane { normal, .. } => GeometricSignature {
            kind: EntitySignatureKind::PlanarFace,
            normal_or_axis: normal,
            centroid_mm,
            characteristic_measure: area_mm2,
            aabb_mm,
        },
        SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            radius_mm,
            is_internal,
        } => {
            let u = axis_dir.normalize_or_zero();
            let axis_mid_mm = axis_origin_mm + u * (centroid_mm - axis_origin_mm).dot(u);
            GeometricSignature {
                kind: if is_internal {
                    EntitySignatureKind::InternalCylinderFace
                } else {
                    EntitySignatureKind::ExternalCylinderFace
                },
                normal_or_axis: axis_dir,
                centroid_mm: axis_mid_mm,
                characteristic_measure: radius_mm,
                aabb_mm,
            }
        }
        SurfaceKind::Cone { axis_dir, .. } => GeometricSignature {
            kind: EntitySignatureKind::ConicalFace,
            normal_or_axis: axis_dir,
            centroid_mm,
            characteristic_measure: area_mm2,
            aabb_mm,
        },
        SurfaceKind::Torus {
            axis_dir,
            minor_radius_mm,
            ..
        } => GeometricSignature {
            kind: EntitySignatureKind::OtherFace,
            normal_or_axis: axis_dir,
            centroid_mm,
            characteristic_measure: minor_radius_mm,
            aabb_mm,
        },
        SurfaceKind::OtherNurbs => GeometricSignature {
            kind: EntitySignatureKind::OtherFace,
            normal_or_axis: DVec3::Z,
            centroid_mm,
            characteristic_measure: area_mm2,
            aabb_mm,
        },
    }
}

fn build_edge_signature(
    curve: &CurveKind,
    poly_pts: &[DVec3],
    length_mm: f64,
    aabb_mm: Aabb3,
) -> GeometricSignature {
    let centroid_mm = if poly_pts.is_empty() {
        aabb_mm.center()
    } else {
        poly_pts.iter().copied().sum::<DVec3>() / (poly_pts.len() as f64)
    };

    match *curve {
        CurveKind::Line { start_mm, end_mm } => {
            let dir = (end_mm - start_mm).try_normalize().unwrap_or(DVec3::X);
            GeometricSignature {
                kind: EntitySignatureKind::LineEdge,
                normal_or_axis: dir,
                centroid_mm,
                characteristic_measure: length_mm,
                aabb_mm,
            }
        }
        CurveKind::CircleArc {
            normal, radius_mm, ..
        } => GeometricSignature {
            kind: EntitySignatureKind::CircleEdge,
            normal_or_axis: normal,
            centroid_mm,
            characteristic_measure: radius_mm,
            aabb_mm,
        },
        CurveKind::EllipseArc | CurveKind::OtherNurbs => GeometricSignature {
            kind: EntitySignatureKind::OtherEdge,
            normal_or_axis: DVec3::Z,
            centroid_mm,
            characteristic_measure: length_mm,
            aabb_mm,
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    use monstertruck_io::step::load::step_geometry::{
        Invertible, Line, Matrix4, Processor, RevolutionSurface, TrimmedCurve, UnitCircle,
    };

    use super::*;

    #[test]
    fn classify_curve_3d_fast_paths_handle_lines_circles_inverted_arcs_and_ellipses() {
        // 1. Explicit Line fast path with unit scaling (inches -> mm)
        let line = Curve3D::Line(Line(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0)));
        match classify_curve_3d(&line, 25.4) {
            CurveKind::Line { start_mm, end_mm } => {
                assert!((start_mm - DVec3::ZERO).length() < 1e-12);
                assert!((end_mm - DVec3::new(25.4, 0.0, 0.0)).length() < 1e-12);
            }
            other => panic!("expected Line, got {other:?}"),
        }

        // 2. Degenerate zero-length Line -> OtherNurbs
        let degen_line =
            Curve3D::Line(Line(Point3::new(1.0, 2.0, 3.0), Point3::new(1.0, 2.0, 3.0)));
        assert!(matches!(
            classify_curve_3d(&degen_line, 1.0),
            CurveKind::OtherNurbs
        ));

        // 3. Explicit circular Conic3D::Ellipse (forward & inverted orientation)
        let mat =
            Matrix4::from_translation(Vector3::new(10.0, 20.0, 5.0)) * Matrix4::from_scale(8.0);
        let mut fwd_arc = Processor::new(TrimmedCurve::new(UnitCircle::<Point3>::new(), (0.0, PI)));
        fwd_arc.transform_by(mat);
        let mut rev_arc = fwd_arc;
        rev_arc.invert();

        match classify_curve_3d(&Curve3D::Conic(Conic3D::Ellipse(fwd_arc)), 1.0) {
            CurveKind::CircleArc {
                center_mm,
                normal,
                radius_mm,
                start_mm,
                end_mm,
                is_full_circle,
            } => {
                assert!((center_mm - DVec3::new(10.0, 20.0, 5.0)).length() < 1e-9);
                assert!((normal - DVec3::Z).length() < 1e-9);
                assert!((radius_mm - 8.0).abs() < 1e-9);
                assert!((start_mm - DVec3::new(18.0, 20.0, 5.0)).length() < 1e-9);
                assert!((end_mm - DVec3::new(2.0, 20.0, 5.0)).length() < 1e-9);
                assert!(!is_full_circle);
            }
            other => panic!("expected CircleArc, got {other:?}"),
        }

        match classify_curve_3d(&Curve3D::Conic(Conic3D::Ellipse(rev_arc)), 1.0) {
            CurveKind::CircleArc {
                normal,
                start_mm,
                end_mm,
                is_full_circle,
                ..
            } => {
                assert!(
                    (normal - DVec3::NEG_Z).length() < 1e-9,
                    "inverted arc normal should flip to -Z, got {normal:?}"
                );
                assert!((start_mm - DVec3::new(2.0, 20.0, 5.0)).length() < 1e-9);
                assert!((end_mm - DVec3::new(18.0, 20.0, 5.0)).length() < 1e-9);
                assert!(!is_full_circle);
            }
            other => panic!("expected inverted CircleArc, got {other:?}"),
        }

        // 4. Full 360° circle
        let mut full_circle =
            Processor::new(TrimmedCurve::new(UnitCircle::<Point3>::new(), (0.0, TAU)));
        full_circle.transform_by(mat);
        match classify_curve_3d(&Curve3D::Conic(Conic3D::Ellipse(full_circle)), 1.0) {
            CurveKind::CircleArc {
                radius_mm,
                is_full_circle,
                ..
            } => {
                assert!((radius_mm - 8.0).abs() < 1e-9);
                assert!(is_full_circle);
            }
            other => panic!("expected full CircleArc, got {other:?}"),
        }

        // 5. True non-circular ellipse falls through and stays OtherNurbs
        let ell_mat = Matrix4::from_nonuniform_scale(10.0, 4.0, 4.0);
        let mut true_ellipse = Processor::new(TrimmedCurve::new(
            UnitCircle::<Point3>::new(),
            (0.0, FRAC_PI_2),
        ));
        true_ellipse.transform_by(ell_mat);
        assert!(matches!(
            classify_curve_3d(&Curve3D::Conic(Conic3D::Ellipse(true_ellipse)), 1.0),
            CurveKind::OtherNurbs
        ));
    }

    #[test]
    fn classify_surface_fast_paths_cylindrical_internal_and_external_without_samples() {
        let center = Point3::new(5.0, -3.0, 0.0);
        let z = Vector3::new(0.0, 0.0, 1.0);
        let p = Point3::new(5.0 + 4.0, -3.0, 0.0);
        // Same construction as STEP CylindricalSurface in monstertruck-io (inverted RevolutionSurface -> outward radial normal)
        let mut cyl = Processor::new(RevolutionSurface::by_revolution(Line(p, p + z), center, z));
        cyl.invert();
        let surface = Surface::ElementarySurface(ElementarySurface::CylindricalSurface(cyl));

        // With empty samples slice, explicit CylindricalSurface fast path still resolves exact cylinder!
        let centroid = DVec3::new(5.0, -3.0, 10.0);
        match classify_surface(&surface, true, 1.0, centroid, &[]) {
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal,
            } => {
                assert!((axis_origin_mm - centroid).length() < 1e-9);
                assert!((axis_dir - DVec3::Z).length() < 1e-9);
                assert!((radius_mm - 4.0).abs() < 1e-9);
                assert!(
                    !is_internal,
                    "face_orientation=true should be external boss"
                );
            }
            other => panic!("expected external Cylinder, got {other:?}"),
        }

        match classify_surface(&surface, false, 1.0, centroid, &[]) {
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal,
                ..
            } => {
                assert!((radius_mm - 4.0).abs() < 1e-9);
                assert!(
                    is_internal,
                    "face_orientation=false should be internal hole"
                );
            }
            other => panic!("expected internal Cylinder, got {other:?}"),
        }
    }

    #[test]
    fn effective_step_chord_tol_mm_preserves_normal_parts_scales_monotonically_and_never_tightens()
    {
        // 1. Exact preservation at or below threshold (with 1e-3 floor)
        assert_eq!(effective_step_chord_tol_mm(0.02, 0), 0.02);
        assert_eq!(effective_step_chord_tol_mm(0.02, 120), 0.02);
        assert_eq!(
            effective_step_chord_tol_mm(0.02, ADAPTIVE_TOL_FACE_THRESHOLD),
            0.02
        );
        assert_eq!(effective_step_chord_tol_mm(0.0, 100), 1e-3);

        // 2. Smooth monotonic scaling above threshold up to MAX_ADAPTIVE_CHORD_TOL_MM
        let t_2501 = effective_step_chord_tol_mm(0.02, ADAPTIVE_TOL_FACE_THRESHOLD + 1);
        let t_10k = effective_step_chord_tol_mm(0.02, 10_000);
        let t_50k = effective_step_chord_tol_mm(0.02, 50_000);
        let t_135k = effective_step_chord_tol_mm(0.02, 135_000);
        let t_250k = effective_step_chord_tol_mm(0.02, 250_000);
        let t_1m = effective_step_chord_tol_mm(0.02, 1_000_000);

        assert!(t_2501 > 0.02);
        assert!(t_10k > t_2501);
        assert!((t_10k - 0.10).abs() < 1e-9, "got {t_10k}");
        assert!(t_50k > t_10k);
        assert!(t_135k > t_50k && t_135k < MAX_ADAPTIVE_CHORD_TOL_MM);
        assert!((t_250k - MAX_ADAPTIVE_CHORD_TOL_MM).abs() < 1e-9);
        assert!((t_1m - MAX_ADAPTIVE_CHORD_TOL_MM).abs() < 1e-9);

        // 3. Never tighten below requested_tol_mm even when requested > MAX_ADAPTIVE_CHORD_TOL_MM
        assert_eq!(effective_step_chord_tol_mm(0.75, 100), 0.75);
        assert_eq!(effective_step_chord_tol_mm(0.75, 10_000), 0.75);
        assert_eq!(effective_step_chord_tol_mm(1.25, 200_000), 1.25);
    }

    #[test]
    fn partition_shell_batches_packs_small_shells_and_isolates_giant_shells_deterministically() {
        // Empty input produces no batches.
        assert!(partition_shell_batches(&[], MAX_BATCH_SHELLS, MAX_BATCH_FACES).is_empty());

        // 40 small shells (50 faces each -> 800 faces per 16-shell batch) pack cleanly up to 16.
        let small = vec![50usize; 40];
        assert_eq!(
            partition_shell_batches(&small, MAX_BATCH_SHELLS, MAX_BATCH_FACES),
            vec![0..16, 16..32, 32..40]
        );

        // Mixed sizes: small shells pack together while >= MAX_BATCH_FACES shells run solo.
        let mixed = [
            100, 200, 300,    // 600 <= 4000 -> batch 0..3
            5_500,  // > 4000 -> solo batch 3..4
            14_245, // > 4000 -> solo batch 4..5
            2_000, 2_000, // exact 4000 -> batch 5..7
            1, 150,   // 151 -> batch 7..9
            4_000, // exact budget, but 151+4000 > 4000 -> solo batch 9..10
            10,    // batch 10..11
        ];
        let batches = partition_shell_batches(&mixed, MAX_BATCH_SHELLS, MAX_BATCH_FACES);
        assert_eq!(batches, vec![0..3, 3..4, 4..5, 5..7, 7..9, 9..10, 10..11]);

        // Verify exact contiguous coverage of 0..mixed.len() in deterministic order.
        let flat: Vec<usize> = batches.into_iter().flatten().collect();
        let expected: Vec<usize> = (0..mixed.len()).collect();
        assert_eq!(flat, expected);
    }
}
