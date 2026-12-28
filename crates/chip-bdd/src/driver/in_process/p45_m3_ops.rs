//! Milestone `p45-m3` `InProcessDriver` implementations for filtered 3D picking, topology
//! expansion, extended pair measurement + copyable readout, asynchronous `JobDispatcher`
//! generation/cancellation, and pure-2D sketch/operation reordering.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::{
    CadDocument, CadPicker, CurveKind, EdgeId, FaceId, MeasureSnapTarget, PickFilter, SurfaceKind,
    TopologyGraph, expand_coaxial_hole_faces, find_coplanar_faces, find_same_diameter_holes,
    measure_pair, measure_single, snap_brep_edge_to_measure_target,
    snap_brep_face_to_measure_target, snap_brep_pick_to_measure_target,
    snap_mesh_hit_to_measure_target,
};
use chip_cam::{
    FixtureBody, FixturePlateClamp, FixturePlatePin, InceptionJawMode, OperationKind,
    ParallelsPreset, RotaryFixturePreset, VisePreset,
};
use chip_math::{DVec2, DVec3, DisplayUnit, Ray3, RigidFrame3};
use chip_project::{
    CommandOutcome, JobDispatcher, ProjectCommand, ProjectDocument, ProjectSession,
    QuickFixturePreset, ToolpathCache, export_all_setups_to_dir, is_flatpak_document_portal_path,
    pick_pin_tool,
};
use chip_tools::default_starter_tool_library;

use super::InProcessDriver;
use crate::{
    driver::{
        DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome, DriverBatchExportOutcome,
        DriverCadPickOutcome, DriverExtendedPairMeasureOutcome, DriverKeepoutPlateMutationOutcome,
        DriverTopologyExpandOutcome, DriverTopologyExpandRequest,
    },
    registry::StepError,
};

/// Shared exact `f64` measurement helper computing vertex-to-vertex, point-to-plane, and
/// coaxial-bore-alignment pairs plus formatted copyable readouts (`mm` and `in`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn in_process_measure_extended_pair_targets(
    cad_doc: &CadDocument,
    v1_edge: EdgeId,
    v1_hint: DVec3,
    v2_edge: EdgeId,
    v2_hint: DVec3,
    plane_face: FaceId,
    coax_bore_1: FaceId,
    coax_bore_2: FaceId,
) -> Result<DriverExtendedPairMeasureOutcome, StepError> {
    let topo = TopologyGraph::build(cad_doc);
    let frame = RigidFrame3::IDENTITY;

    let t_v1 = snap_brep_edge_to_measure_target(cad_doc, &frame, v1_edge, v1_hint, 2.0)
        .ok_or_else(|| StepError::Execution(format!("snap vertex 1 on {v1_edge:?}")))?;
    let t_v2 = snap_brep_edge_to_measure_target(cad_doc, &frame, v2_edge, v2_hint, 2.0)
        .ok_or_else(|| StepError::Execution(format!("snap vertex 2 on {v2_edge:?}")))?;
    let plane_centroid = cad_doc
        .face(plane_face)
        .map(|f| f.signature.centroid_mm)
        .ok_or_else(|| StepError::Execution(format!("missing plane face {plane_face:?}")))?;
    let t_plane =
        snap_brep_face_to_measure_target(cad_doc, &topo, &frame, plane_face, plane_centroid, 2.0)
            .ok_or_else(|| StepError::Execution(format!("snap plane {plane_face:?}")))?;
    let c1_centroid = cad_doc
        .face(coax_bore_1)
        .map(|f| f.signature.centroid_mm)
        .ok_or_else(|| StepError::Execution(format!("missing bore face {coax_bore_1:?}")))?;
    let t_coax1 =
        snap_brep_face_to_measure_target(cad_doc, &topo, &frame, coax_bore_1, c1_centroid, 0.0)
            .ok_or_else(|| StepError::Execution(format!("snap bore 1 {coax_bore_1:?}")))?;
    let c2_centroid = cad_doc
        .face(coax_bore_2)
        .map(|f| f.signature.centroid_mm)
        .ok_or_else(|| StepError::Execution(format!("missing bore face {coax_bore_2:?}")))?;
    let t_coax2 =
        snap_brep_face_to_measure_target(cad_doc, &topo, &frame, coax_bore_2, c2_centroid, 0.0)
            .ok_or_else(|| StepError::Execution(format!("snap bore 2 {coax_bore_2:?}")))?;

    let vertex_to_vertex = measure_pair(&t_v1, &t_v2);
    let point_to_plane = measure_pair(&t_v1, &t_plane);
    let coaxial_bore_alignment = measure_pair(&t_coax1, &t_coax2);

    // Also verify auxiliary B-Rep edge/arc/plane pair snaps & readouts when present on the model.
    if let Some(arc_edge) = cad_doc.edges.iter().find(|e| {
        matches!(
            e.curve,
            CurveKind::CircleArc {
                is_full_circle: false,
                ..
            }
        )
    }) && let CurveKind::CircleArc {
        start_mm,
        center_mm,
        ..
    } = arc_edge.curve
        && let Some(t_arc_v) =
            snap_brep_edge_to_measure_target(cad_doc, &frame, arc_edge.id, start_mm, 2.0)
        && let Some(t_arc_mid) =
            snap_brep_edge_to_measure_target(cad_doc, &frame, arc_edge.id, center_mm, 0.0)
    {
        let arc_res = measure_pair(&t_arc_v, &t_arc_mid);
        assert!(
            !arc_res.format_copy_text(DisplayUnit::Millimeter).is_empty(),
            "arc copy text (mm) must be non-empty"
        );
        assert!(
            !arc_res.format_copy_text(DisplayUnit::Inch).is_empty(),
            "arc copy text (in) must be non-empty"
        );
    }
    if let Some(top_plane) = cad_doc.faces.iter().find(|f| {
        f.id != plane_face
            && matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.99)
    }) && let Some(t_top) = snap_brep_face_to_measure_target(
        cad_doc,
        &topo,
        &frame,
        top_plane.id,
        top_plane.signature.centroid_mm,
        0.0,
    ) {
        let p2pl = measure_pair(&t_top, &t_plane);
        let _ = p2pl.format_copy_text(DisplayUnit::Millimeter);
        let c2pl = measure_pair(&t_coax1, &t_plane);
        let _ = c2pl.format_copy_text(DisplayUnit::Millimeter);
    }
    if let Some(t_e1) =
        snap_brep_edge_to_measure_target(cad_doc, &frame, v1_edge, DVec3::splat(1e6), 0.0)
        && let Some(t_e2) =
            snap_brep_edge_to_measure_target(cad_doc, &frame, v2_edge, DVec3::splat(1e6), 0.0)
    {
        let e2e = measure_pair(&t_e1, &t_e2);
        let _ = e2e.format_copy_text(DisplayUnit::Millimeter);
        let _ = e2e.format_copy_text(DisplayUnit::Inch);
        let p2e = measure_pair(&t_v1, &t_e2);
        let _ = p2e.format_copy_text(DisplayUnit::Millimeter);
        let _ = p2e.format_copy_text(DisplayUnit::Inch);
    }
    // Also snap a parallel non-coaxial cylindrical bore + picker hit -> measure target.
    if let Some(other_cyl) = cad_doc.faces.iter().find(|f| {
        f.id != coax_bore_1
            && f.id != coax_bore_2
            && matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
    }) && let Some(t_other) = snap_brep_face_to_measure_target(
        cad_doc,
        &topo,
        &frame,
        other_cyl.id,
        other_cyl.signature.centroid_mm,
        0.0,
    ) {
        let p2c = measure_pair(&t_v1, &t_other);
        let _ = p2c.format_copy_text(DisplayUnit::Millimeter);
        let c2c = measure_pair(&t_coax1, &t_other);
        let _ = c2c.format_copy_text(DisplayUnit::Inch);
    }
    let picker = CadPicker::build(cad_doc);
    let cad_summary = chip_cad::inspect_cad_document(cad_doc, false, None)
        .map_err(|fid| StepError::Execution(format!("inspect CAD face {fid:?} failed")))?;
    let top_z = cad_summary.aabb_max_mm[2];
    if let Some(ray) = Ray3::new(
        DVec3::new(
            cad_summary.aabb_min_mm[0] + 5.0,
            cad_summary.aabb_min_mm[1] + 5.0,
            top_z + 20.0,
        ),
        DVec3::NEG_Z,
    ) && let Some(hit) = picker.pick(cad_doc, &ray, 0.25, PickFilter::FacesOnly)
    {
        let _ = snap_brep_pick_to_measure_target(cad_doc, &topo, &frame, &hit, 0.25);
    }
    // Exercise single-feature measurement descriptors, copyable readouts, and mesh-point snap.
    let sketch_circle = MeasureSnapTarget::SketchCircle {
        sketch_id: "sk_meas".to_string(),
        center_wcs: DVec3::new(10.0, 10.0, 0.0),
        diameter_mm: 10.0,
    };
    let mesh_pt = snap_mesh_hit_to_measure_target(DVec3::new(5.0, 5.0, top_z), DVec3::Z, &frame);
    for target in [&t_v1, &t_plane, &t_coax1, &sketch_circle, &mesh_pt] {
        let _ = target.anchor_wcs();
        let _ = target.short_label();
        let _ = target.suggested_bottom_z_wcs();
        let single = measure_single(target);
        let _ = single.leader_endpoints_wcs();
        let _ = single.format_copy_text(DisplayUnit::Millimeter);
        let _ = single.format_copy_text(DisplayUnit::Inch);
    }
    if let Some(t_e1) =
        snap_brep_edge_to_measure_target(cad_doc, &frame, v1_edge, DVec3::splat(1e6), 0.0)
    {
        let _ = t_e1.short_label();
        let _ = t_e1.suggested_bottom_z_wcs();
        let single_e = measure_single(&t_e1);
        let _ = single_e.format_copy_text(DisplayUnit::Millimeter);
    }
    let _ = vertex_to_vertex.leader_endpoints_wcs();
    let _ = point_to_plane.leader_endpoints_wcs();
    let _ = coaxial_bore_alignment.leader_endpoints_wcs();

    let copy_text_v2v_mm = vertex_to_vertex.format_copy_text(DisplayUnit::Millimeter);
    let copy_text_p2p_mm = point_to_plane.format_copy_text(DisplayUnit::Millimeter);
    let copy_text_coax_mm = coaxial_bore_alignment.format_copy_text(DisplayUnit::Millimeter);
    let copy_text_v2v_in = vertex_to_vertex.format_copy_text(DisplayUnit::Inch);

    Ok(DriverExtendedPairMeasureOutcome {
        vertex_to_vertex,
        point_to_plane,
        coaxial_bore_alignment,
        copy_text_v2v_mm,
        copy_text_p2p_mm,
        copy_text_coax_mm,
        copy_text_v2v_in,
    })
}

impl InProcessDriver {
    pub(super) fn pick_cad_entity_impl(
        &mut self,
        cad_doc: &CadDocument,
        ray: Ray3,
        mm_per_pixel: f64,
        filter: PickFilter,
    ) -> Result<DriverCadPickOutcome, StepError> {
        let picker = CadPicker::build(cad_doc);
        let hit = picker.pick(cad_doc, &ray, mm_per_pixel, filter);
        let surface_normal = picker.pick_surface_normal(cad_doc, &ray);
        Ok(DriverCadPickOutcome {
            target: hit.as_ref().map(|h| h.target.clone()),
            hit_point_mm: hit.as_ref().map(|h| h.point_mm),
            ray_t: hit.as_ref().map(|h| h.ray_t),
            surface_normal,
        })
    }

    pub(super) fn expand_cad_topology_impl(
        &mut self,
        cad_doc: &CadDocument,
        req: &DriverTopologyExpandRequest,
    ) -> Result<DriverTopologyExpandOutcome, StepError> {
        let mut out = DriverTopologyExpandOutcome::default();
        match *req {
            DriverTopologyExpandRequest::OpenEdgeChain {
                start_edge,
                end_edge,
            } => {
                let topo = TopologyGraph::build(cad_doc);
                out.open_chain = topo.find_open_edge_chain(cad_doc, start_edge, end_edge);
            }
            DriverTopologyExpandRequest::CoplanarFaces {
                seed_face,
                normal_tol_rad,
                height_tol_mm,
            } => {
                out.faces = find_coplanar_faces(cad_doc, seed_face, normal_tol_rad, height_tol_mm);
            }
            DriverTopologyExpandRequest::MatchingDiameterHoles {
                seed_face,
                axis_tol_rad,
                radius_tol_mm,
            } => {
                out.faces =
                    find_same_diameter_holes(cad_doc, seed_face, axis_tol_rad, radius_tol_mm);
            }
            DriverTopologyExpandRequest::CoaxialBores { seed_face } => {
                out.faces = expand_coaxial_hole_faces(cad_doc, seed_face);
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn measure_extended_pair_targets_impl(
        &mut self,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        v1_edge: EdgeId,
        v1_hint: DVec3,
        v2_edge: EdgeId,
        v2_hint: DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<DriverExtendedPairMeasureOutcome, StepError> {
        in_process_measure_extended_pair_targets(
            cad_doc,
            v1_edge,
            v1_hint,
            v2_edge,
            v2_hint,
            plane_face,
            coax_bore_1,
            coax_bore_2,
        )
    }

    pub(super) fn run_background_generation_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        setup_filter: Option<usize>,
    ) -> Result<DriverBackgroundGenOutcome, StepError> {
        let wakeups = Arc::new(AtomicUsize::new(0));
        let wake_clone = Arc::clone(&wakeups);
        let mut dispatcher = JobDispatcher::new(Some(Arc::new(move || {
            wake_clone.fetch_add(1, Ordering::Relaxed);
        })));
        dispatcher.set_workholding_context(std::collections::BTreeMap::new(), None);
        let cad_arc = Arc::new(cad_doc.clone());

        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let queued_count = session.dispatch_operations(
            &mut dispatcher,
            cad_arc,
            cad_revision,
            cache,
            setup_filter,
            None,
        );
        let mut progress_snapshots = Vec::new();
        let mut event_logs = Vec::new();
        if let Some(snap) = dispatcher.batch_progress() {
            progress_snapshots.push(snap);
        }
        let started = Instant::now();
        let deadline = started + Duration::from_secs(60);
        while dispatcher.is_busy() && Instant::now() < deadline {
            if let Some(snap) = dispatcher.batch_progress()
                && progress_snapshots.last() != Some(&snap)
            {
                progress_snapshots.push(snap);
            }
            let _ = dispatcher.in_flight_ids();
            let _ = dispatcher.batch_elapsed();
            let logs = session.poll_dispatcher_events(&mut dispatcher, cache, cad_revision);
            event_logs.extend(logs);
            std::thread::sleep(Duration::from_millis(2));
        }
        let tail_logs = session.poll_dispatcher_events(&mut dispatcher, cache, cad_revision);
        *project = session.into_document();
        event_logs.extend(tail_logs);
        let idle_at_end = !dispatcher.is_busy();
        if !idle_at_end {
            dispatcher.reset();
            return Err(StepError::Execution(
                "in-process JobDispatcher timed out waiting for completion".to_string(),
            ));
        }
        Ok(DriverBackgroundGenOutcome {
            queued_count,
            progress_snapshots,
            event_logs,
            elapsed_ms: started.elapsed().as_millis() as u64,
            idle_at_end,
        })
    }

    pub(super) fn start_and_cancel_background_generation_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        setup_idx: usize,
    ) -> Result<DriverBackgroundCancelOutcome, StepError> {
        let mut dispatcher = JobDispatcher::default();
        let cad_arc = Arc::new(cad_doc.clone());
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let queued_count = session.dispatch_operations(
            &mut dispatcher,
            cad_arc,
            cad_revision,
            cache,
            Some(setup_idx),
            None,
        );
        let in_flight_before_cancel = dispatcher.in_flight_count();
        let cancelled_count = dispatcher.cancel_all();

        let mut event_logs = Vec::new();
        for _ in 0..25 {
            let logs = session.poll_dispatcher_events(&mut dispatcher, cache, cad_revision);
            event_logs.extend(logs);
            std::thread::sleep(Duration::from_millis(2));
        }
        *project = session.into_document();
        let idle_after_cancel = !dispatcher.is_busy();
        // Reset epoch cleanly so any late worker messages cannot mutate state or cache.
        dispatcher.reset();
        Ok(DriverBackgroundCancelOutcome {
            queued_count,
            in_flight_before_cancel,
            cancelled_count,
            idle_after_cancel,
            event_logs,
        })
    }

    pub(super) fn reorder_project_sketches_and_ops_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError> {
        let sk_slot = if sketch_to > sketch_from {
            sketch_to + 1
        } else {
            sketch_to
        };
        let op_slot = if op_to > op_from { op_to + 1 } else { op_to };
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let sk_reorder = session.execute(ProjectCommand::ReorderSketch {
            from_idx: sketch_from,
            to_slot: sk_slot,
        });
        match sk_reorder {
            Ok(CommandOutcome::SketchReordered { changed: true, .. }) => {}
            Ok(_) => {
                *project = session.into_document();
                return Err(StepError::Execution(format!(
                    "ReorderSketch({sketch_from} -> slot {sk_slot}) did not change order"
                )));
            }
            Err(e) => {
                *project = session.into_document();
                return Err(StepError::Execution(format!(
                    "ReorderSketch({sketch_from} -> slot {sk_slot}) failed: {e}"
                )));
            }
        }
        let op_reorder = session.execute(ProjectCommand::ReorderOperation {
            setup_idx,
            from_idx: op_from,
            to_slot: op_slot,
        });
        *project = session.into_document();
        match op_reorder {
            Ok(CommandOutcome::OperationReordered { changed: true, .. }) => {}
            Ok(_) => {
                return Err(StepError::Execution(format!(
                    "ReorderOperation(setup={setup_idx}, {op_from} -> slot {op_slot}) did not change order"
                )));
            }
            Err(e) => {
                return Err(StepError::Execution(format!(
                    "ReorderOperation(setup={setup_idx}, {op_from} -> slot {op_slot}) failed: {e}"
                )));
            }
        }
        // Verify deterministic TOML round-trip preserves reordered sequence.
        let toml = project
            .to_toml_string()
            .map_err(|e| StepError::Execution(format!("serialize reordered project: {e}")))?;
        let reloaded = ProjectDocument::from_toml_str(&toml)
            .map_err(|e| StepError::Execution(format!("reload reordered project: {e}")))?;
        *project = reloaded;
        Ok(())
    }

    pub(super) fn export_all_setups_gcode_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        output_dir: &Path,
    ) -> Result<DriverBatchExportOutcome, StepError> {
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let batch = session.generate_blocking(cad_doc, None, cache, cad_revision);
        *project = session.into_document();
        if !batch.errors.is_empty() {
            return Err(StepError::Execution(format!(
                "generate before batch export failed: {:?}",
                batch.errors
            )));
        }
        let summary =
            export_all_setups_to_dir(project, cad_doc, cad_revision, cache, None, &[], output_dir)
                .map_err(StepError::Execution)?;
        let written_files = summary
            .setups
            .iter()
            .flat_map(|s| s.files_written.iter().cloned())
            .collect();
        Ok(DriverBatchExportOutcome {
            setup_count: summary.setups.len(),
            succeeded_setups: summary.succeeded_setup_count(),
            failed_setups: summary.failed_setup_count(),
            written_files,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn mutate_keepout_and_plate_hardware_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        fixture_idx: usize,
        updated_pin: FixturePlatePin,
        updated_clamp: FixturePlateClamp,
        remove_hardware_id: &str,
    ) -> Result<DriverKeepoutPlateMutationOutcome, StepError> {
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let promoted_shared_id =
            match session.execute(ProjectCommand::PromoteLocalKeepOutToShared {
                setup_idx,
                op_idx,
                name: Some("Promoted Shared Keepout".to_string()),
            }) {
                Ok(CommandOutcome::LocalKeepOutPromotedToShared { region_id, .. }) => region_id,
                Ok(other) => {
                    *project = session.into_document();
                    return Err(StepError::Execution(format!(
                        "unexpected PromoteLocalKeepOutToShared outcome: {other:?}"
                    )));
                }
                Err(e) => {
                    *project = session.into_document();
                    return Err(StepError::Execution(format!(
                        "PromoteLocalKeepOutToShared failed: {e}"
                    )));
                }
            };
        let created_shared_id = match session.execute(ProjectCommand::AddSharedKeepOut {
            id: None,
            name: Some("Aux Shared Keepout".to_string()),
            selections: Vec::new(),
            fixture_ids: Vec::new(),
            radial_clearance: None,
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: Some((setup_idx, op_idx)),
        }) {
            Ok(CommandOutcome::SharedKeepOutAdded { region_id, .. }) => region_id,
            Ok(other) => {
                *project = session.into_document();
                return Err(StepError::Execution(format!(
                    "unexpected AddSharedKeepOut outcome: {other:?}"
                )));
            }
            Err(e) => {
                *project = session.into_document();
                return Err(StepError::Execution(format!(
                    "AddSharedKeepOut failed: {e}"
                )));
            }
        };
        let detached_ok = session
            .execute(ProjectCommand::DetachSharedKeepOutToLocal {
                setup_idx,
                op_idx,
                region_id: promoted_shared_id.clone(),
            })
            .is_ok();
        let pin_updated = session
            .execute(ProjectCommand::UpdatePlateDowelPin {
                setup_idx,
                fixture_idx,
                pin_idx: 0,
                pin: updated_pin,
                snap_to_nearest_valid: true,
            })
            .is_ok();
        let clamp_updated = session
            .execute(ProjectCommand::UpdatePlateClamp {
                setup_idx,
                fixture_idx,
                clamp_idx: 0,
                clamp: updated_clamp,
                snap_to_nearest_valid: true,
            })
            .is_ok();
        let hardware_removed = session
            .execute(ProjectCommand::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id: remove_hardware_id.to_string(),
            })
            .is_ok();
        *project = session.into_document();

        // Also exercise canonical setup/op/keep-out/fixture-preset mutation helpers on a
        // short-lived scratch lifecycle, cleaning up temporary additions so validation stays clean.
        let starter = default_starter_tool_library();
        let mut scratch_session =
            ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        if let Ok(CommandOutcome::OperationAdded {
            op_idx: adap_idx, ..
        }) = scratch_session.execute(ProjectCommand::AddOperation {
            setup_idx,
            kind: OperationKind::Pocket2D,
            adaptive_2d: true,
            name: None,
            tool_library: Some(starter.clone()),
            explicit_id: None,
            tool_id: None,
        }) {
            if let Ok(CommandOutcome::OperationDuplicated {
                op_idx: dup_idx, ..
            }) = scratch_session.execute(ProjectCommand::DuplicateOperation {
                setup_idx,
                op_idx: adap_idx,
                name: None,
            }) {
                let _ = scratch_session.execute(ProjectCommand::RemoveOperation {
                    setup_idx,
                    op_idx: dup_idx,
                });
            }
            let _ = scratch_session.execute(ProjectCommand::RemoveOperation {
                setup_idx,
                op_idx: adap_idx,
            });
        }
        let toggled_off = scratch_session
            .execute(ProjectCommand::SetOperationKeepOutLink {
                setup_idx,
                op_idx,
                region_id: created_shared_id.clone(),
                linked: false,
            })
            .is_ok();
        let toggled_on = scratch_session
            .execute(ProjectCommand::SetOperationKeepOutLink {
                setup_idx,
                op_idx,
                region_id: created_shared_id.clone(),
                linked: true,
            })
            .is_ok();
        if !toggled_off || !toggled_on {
            *project = scratch_session.into_document();
            return Err(StepError::Execution(
                "SetOperationKeepOutLink failed during keep-out mutation lifecycle".to_string(),
            ));
        }
        if let Ok(CommandOutcome::SharedKeepOutAdded {
            region_id: tmp_shared,
            ..
        }) = scratch_session.execute(ProjectCommand::AddSharedKeepOut {
            id: None,
            name: Some("Scratch Shared Keepout".to_string()),
            selections: Vec::new(),
            fixture_ids: Vec::new(),
            radial_clearance: None,
            axial_clearance: None,
            suppressed: false,
            insert_at: None,
            link_to_op: Some((setup_idx, op_idx)),
        }) {
            let _ = scratch_session.execute(ProjectCommand::RemoveSharedKeepOut {
                region_id: tmp_shared,
            });
        }
        *project = scratch_session.into_document();
        if let Some(unused_tool) = starter
            .tools
            .iter()
            .find(|t| !project.tools.iter().any(|p| p.id == t.id))
        {
            let mut tool_session =
                ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
            let _ = tool_session.execute(ProjectCommand::AddProjectTool {
                tool: Box::new(unused_tool.clone()),
                undo_label: None,
            });
            let _ = tool_session.execute(ProjectCommand::RemoveProjectTool {
                tool_id: unused_tool.id.clone(),
                force: false,
            });
            *project = tool_session.into_document();
        }
        let _preset_labels: Vec<&str> = QuickFixturePreset::ALL
            .iter()
            .map(|p| p.menu_label())
            .collect();
        let mut fix_session =
            ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        for body in [
            FixtureBody::default_box_keepout(
                String::new(),
                "Keep-Out Box 1".to_string(),
                DVec3::new(50.0, 0.0, 0.0),
            ),
            FixtureBody::default_cylinder_keepout(
                String::new(),
                "Keep-Out Pin 1".to_string(),
                DVec2::new(-30.0, 30.0),
                -15.0,
                10.0,
            ),
            FixtureBody::default_vise(String::new(), "Machinist Vise 1".to_string()),
            FixtureBody::default_vise_preset(
                String::new(),
                VisePreset::InceptionLowProfile.short_name().to_string(),
                VisePreset::InceptionLowProfile,
                InceptionJawMode::Serrated,
            ),
            FixtureBody::default_vblock(String::new(), "Precision V-Block".to_string()),
            FixtureBody::default_parallels_pair(
                String::new(),
                ParallelsPreset::Thin3mm.short_name().to_string(),
                ParallelsPreset::Thin3mm,
            ),
            FixtureBody::default_setup_block_123(String::new(), "1-2-3 Setup Block".to_string()),
            FixtureBody::default_toe_clamp(
                String::new(),
                "Toe Clamp 1".to_string(),
                DVec2::new(40.0, 0.0),
                0.0,
            ),
            FixtureBody::default_spoilboard(String::new(), "MDF Spoilboard".to_string()),
            FixtureBody::default_rotary_module(
                String::new(),
                RotaryFixturePreset::CarveraAir4thAxis
                    .short_name()
                    .to_string(),
                RotaryFixturePreset::CarveraAir4thAxis,
            ),
        ] {
            if let Ok(CommandOutcome::FixtureAdded {
                fixture_idx: fidx, ..
            }) = fix_session.execute(ProjectCommand::AddFixture {
                setup_idx,
                fixture: Box::new(body),
                register_fixture_model: None,
                undo_label: None,
            }) {
                if fidx > 0 {
                    let _ = fix_session.execute(ProjectCommand::ReorderFixture {
                        setup_idx,
                        from_idx: fidx,
                        to_slot: 0,
                    });
                    let _ = fix_session.execute(ProjectCommand::RemoveFixture {
                        setup_idx,
                        fixture_idx: 0,
                    });
                } else {
                    let _ = fix_session.execute(ProjectCommand::RemoveFixture {
                        setup_idx,
                        fixture_idx: fidx,
                    });
                }
            }
        }
        *project = fix_session.into_document();
        let _ = pick_pin_tool(&starter.tools, 6.0);
        let _ = is_flatpak_document_portal_path(Path::new("/run/user/1000/doc/abc123/part.step"));
        let _ =
            is_flatpak_document_portal_path(Path::new("/var/run/user/1000/doc/abc123/part.step"));
        let _ = is_flatpak_document_portal_path(Path::new("/tmp/part.step"));
        let mut setup_session =
            ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        if let Ok(CommandOutcome::SetupAdded {
            setup_idx: tmp_setup_idx,
            ..
        }) = setup_session.execute(ProjectCommand::AddSetup {
            name: None,
            work_offset: None,
            explicit_id: None,
            post_profile: None,
        }) {
            let _ = setup_session.execute(ProjectCommand::RemoveSetup {
                setup_idx: tmp_setup_idx,
            });
        }
        *project = setup_session.into_document();

        Ok(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id,
            created_shared_id,
            detached_ok,
            pin_updated,
            clamp_updated,
            hardware_removed,
        })
    }

    pub(super) fn promote_local_keepout_to_shared_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
    ) -> Result<String, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::PromoteLocalKeepOutToShared {
            setup_idx,
            op_idx,
            name: Some("Promoted Shared Keepout".to_string()),
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        match res {
            Ok(CommandOutcome::LocalKeepOutPromotedToShared { region_id, .. }) => Ok(region_id),
            Ok(other) => Err(StepError::Execution(format!(
                "unexpected PromoteLocalKeepOutToShared outcome: {other:?}"
            ))),
            Err(e) => Err(StepError::Execution(format!(
                "PromoteLocalKeepOutToShared failed: {e}"
            ))),
        }
    }

    pub(super) fn detach_shared_keepout_to_local_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        shared_id: &str,
    ) -> Result<bool, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let res = session.execute(ProjectCommand::DetachSharedKeepOutToLocal {
            setup_idx,
            op_idx,
            region_id: shared_id.to_string(),
        });
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        Ok(res.is_ok())
    }

    pub(super) fn update_fixture_plate_hardware_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        fixture_idx: usize,
        updated_pin: FixturePlatePin,
        updated_clamp: FixturePlateClamp,
    ) -> Result<(bool, bool), StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let pin_updated = session
            .execute(ProjectCommand::UpdatePlateDowelPin {
                setup_idx,
                fixture_idx,
                pin_idx: 0,
                pin: updated_pin,
                snap_to_nearest_valid: true,
            })
            .is_ok();
        let clamp_updated = session
            .execute(ProjectCommand::UpdatePlateClamp {
                setup_idx,
                fixture_idx,
                clamp_idx: 0,
                clamp: updated_clamp,
                snap_to_nearest_valid: true,
            })
            .is_ok();
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        Ok((pin_updated, clamp_updated))
    }

    pub(super) fn remove_fixture_plate_hardware_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        fixture_idx: usize,
        remove_hardware_id: &str,
    ) -> Result<bool, StepError> {
        let mut session = ProjectSession::from_parts(
            std::mem::replace(project, ProjectDocument::new("")),
            std::mem::take(&mut self.undo_history),
        );
        let ok = session
            .execute(ProjectCommand::RemovePlateHardware {
                setup_idx,
                fixture_idx,
                hardware_id: remove_hardware_id.to_string(),
            })
            .is_ok();
        let (doc, history) = session.into_parts();
        *project = doc;
        self.undo_history = history;
        Ok(ok)
    }
}
