//! In-process simulation timeline playback transitions, cancellation checks, GPU LRU
//! checkpoint scrubbing, and stock preview shading mesh verification.

use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;

use chip_project::{SetupSimRequest, resolve_setup_kinematics, simulate_project_setup};
use chip_sim::{
    SetupSimulationResult, SimMeshOptions, SimStockColorMode, SimStockMesh, evaluate_smooth_preview,
};
use chip_stock::{
    GpuCheckpointCache, GpuSimContext, SimStockBackend as _, SimulatedStock, WgpuComputeBackend,
};

use crate::{
    driver::{
        DriverSimSetupRequest,
        in_process::InProcessDriver,
        sim_playback_types::{
            SimCancelObservation, SimPlaybackObservation, SimPreviewShadingObservation,
        },
    },
    registry::StepError,
    steps::params::{SimPlaybackActionKind, StockPreviewShadingKind},
};

fn count_distinct_quantized_colors(mesh: &SimStockMesh) -> usize {
    let mut set = BTreeSet::new();
    for v in &mesh.vertices {
        let key = [
            (v.color_rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (v.color_rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (v.color_rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ];
        set.insert(key);
    }
    set.len()
}

pub(crate) fn execute_playback_action_on_sim(
    sim: &SetupSimulationResult,
    action: SimPlaybackActionKind,
) -> Result<SimPlaybackObservation, StepError> {
    let tl = &sim.timeline;
    let total_t = tl.total_time_sec;
    let init_vol = sim.reconstruct_stock_at_time(0.0).compute_volume_mm3();
    let final_vol = sim.remaining_stock_volume_mm3;
    let second_op_start_sec = tl.operations.get(1).map_or(total_t, |op| op.start_time_sec);
    let next_tc_sec = tl.next_tool_change_time(0.0);

    let (
        prev_seg_idx,
        snap,
        baseline_tip_z_wcs,
        restored_volume_mm3,
        gpu_checkpoint_hits,
        gpu_checkpoint_cached,
        gpu_mid_volume_mm3,
    ) = match action {
        SimPlaybackActionKind::ScrubToolChangeLift
        | SimPlaybackActionKind::ScrubToolChangeLower => {
            let tc_start = tl.tool_change_times_sec.first().copied().ok_or_else(|| {
                StepError::Assertion("timeline has no M6 tool-change window".to_string())
            })?;
            let tc_dur = tl.kinematics.tool_change_time_sec.max(1.0);
            let op0_end_seg = tl
                .operations
                .first()
                .map(|o| o.end_global_seg.saturating_sub(1))
                .unwrap_or(0);
            let base_z = tl
                .motion_spans
                .get(op0_end_seg)
                .map_or(0.0, |s| s.segment.end_wcs.z);
            let frac = if action == SimPlaybackActionKind::ScrubToolChangeLift {
                0.25
            } else {
                0.75
            };
            let t = tc_start + tc_dur * frac;
            let s = tl.sample_at_time(t).ok_or_else(|| {
                StepError::Assertion(format!("sample_at_time({t:.3}) returned None"))
            })?;
            (op0_end_seg, s, base_z, final_vol, 0, 0, final_vol)
        }
        SimPlaybackActionKind::ScrubDwell => {
            let op0 = tl
                .operations
                .first()
                .ok_or_else(|| StepError::Assertion("timeline has no operation 0".to_string()))?;
            let prev_span = tl
                .motion_spans
                .get(op0.end_global_seg.saturating_sub(1))
                .ok_or_else(|| {
                    StepError::Assertion("timeline missing op0 last span".to_string())
                })?;
            let next_span = tl.motion_spans.get(op0.end_global_seg).ok_or_else(|| {
                StepError::Assertion("timeline missing op1 first span".to_string())
            })?;
            let t = 0.5 * (prev_span.t_end_sec + next_span.t_start_sec);
            let s = tl.sample_at_time(t).ok_or_else(|| {
                StepError::Assertion(format!("sample_at_time({t:.3}) in G4 dwell returned None"))
            })?;
            (
                prev_span.global_seg_idx,
                s,
                prev_span.segment.end_wcs.z,
                final_vol,
                0,
                0,
                final_vol,
            )
        }
        SimPlaybackActionKind::StepForward => {
            let start_seg = 0usize;
            let next_t = tl.step_segment_time(start_seg, 1);
            let s = tl.sample_at_time(next_t).ok_or_else(|| {
                StepError::Assertion("sample_at_time after step_forward returned None".to_string())
            })?;
            (start_seg, s, 0.0, final_vol, 0, 0, final_vol)
        }
        SimPlaybackActionKind::StepBackward => {
            let _ = tl.step_segment_time(0, -1);
            let mid_seg = (tl.motion_spans.len() / 2).max(2);
            let back_t = tl.step_segment_time(mid_seg, -1);
            let s = tl.sample_at_time(back_t).ok_or_else(|| {
                StepError::Assertion("sample_at_time after step_backward returned None".to_string())
            })?;
            (mid_seg, s, 0.0, final_vol, 0, 0, final_vol)
        }
        SimPlaybackActionKind::JumpNextOperation => {
            let jump_t = tl.next_operation_time(0.0);
            let s = tl.sample_at_time(jump_t).ok_or_else(|| {
                StepError::Assertion(
                    "sample_at_time at next_operation_time returned None".to_string(),
                )
            })?;
            (0, s, 0.0, final_vol, 0, 0, final_vol)
        }
        SimPlaybackActionKind::RestoreEarlierCheckpoint => {
            let mut work = sim.final_stock.clone();
            let mut cursor = None;
            let _ = sim.sync_stock_to_time(&mut work, &mut cursor, total_t);
            let early_t = total_t * 0.35;
            let _ = sim.sync_stock_to_time(&mut work, &mut cursor, early_t);
            let vol = work.compute_volume_mm3();
            // Exercise same-segment forward micro-scrub and cross-checkpoint forward jump.
            let _ = sim.sync_stock_to_time(&mut work, &mut cursor, (early_t + 1e-4).min(total_t));
            let _ = sim.sync_stock_to_time(&mut work, &mut cursor, total_t * 0.85);
            let s = tl.sample_at_time(early_t).ok_or_else(|| {
                StepError::Assertion("sample_at_time at early_t returned None".to_string())
            })?;
            (tl.motion_spans.len(), s, 0.0, vol, 0, 0, vol)
        }
        SimPlaybackActionKind::GpuLruCheckpointScrub => {
            let ctx = GpuSimContext::shared_headless().ok_or_else(|| {
                StepError::Execution(
                    "GPU compute context unavailable for LRU checkpoint scrub".to_string(),
                )
            })?;
            let raw_stock = sim.reconstruct_stock_at_time(0.0);
            let mut backend =
                WgpuComputeBackend::new(ctx, raw_stock, sim.target_tridexel_stock.clone());
            let mut cache = GpuCheckpointCache::default();
            let mut cursor = None;
            let t_mid = total_t * 0.45;
            let t_late = total_t * 0.90;
            let _ = sim.sync_gpu_backend_to_time(&mut backend, &mut cache, &mut cursor, t_late);
            let _ = sim.sync_gpu_backend_to_time(&mut backend, &mut cache, &mut cursor, t_mid);
            let mid_vol = backend.compute_volume_mm3();
            let _ = sim.sync_gpu_backend_to_time(&mut backend, &mut cache, &mut cursor, t_late);
            let _ = sim.sync_gpu_backend_to_time(&mut backend, &mut cache, &mut cursor, t_mid);
            let hits = cache.hit_count() as u64;
            let cached = cache.len();
            let s = tl.sample_at_time(t_mid).ok_or_else(|| {
                StepError::Assertion("sample_at_time at t_mid returned None".to_string())
            })?;
            (0, s, 0.0, mid_vol, hits, cached, mid_vol)
        }
    };

    let _ = tl.sample_at_distance(0.0);
    let _ = tl.sample_at_distance(tl.total_distance_mm + 10.0);
    let _ = tl.next_tool_change_time(total_t);
    let dist_snap = tl
        .sample_at_distance(tl.total_distance_mm * 0.5)
        .ok_or_else(|| {
            StepError::Assertion("sample_at_distance(0.5 * total) returned None".to_string())
        })?;

    Ok(SimPlaybackObservation {
        motion_code: snap.motion_code.to_string(),
        time_sec: snap.time_sec,
        total_time_sec: total_t,
        global_seg_idx: snap.global_seg_idx,
        prev_seg_idx,
        op_idx: snap.op_idx,
        op_name: snap.op_name,
        second_op_start_sec,
        next_tool_change_sec: next_tc_sec,
        tool_number: snap.tool_number,
        tip_pos_wcs: snap.tip_pos_wcs,
        baseline_tip_z_wcs,
        commanded_feed_mm_min: snap.commanded_feed_mm_min,
        tool_change_from_tool: snap.tool_change.as_ref().map(|tc| tc.from_tool_number),
        tool_change_to_tool: snap.tool_change.as_ref().map(|tc| tc.to_tool_number),
        tool_change_progress_t: snap.tool_change.as_ref().map(|tc| tc.progress_t),
        distance_sample_time_sec: dist_snap.time_sec,
        restored_volume_mm3,
        final_volume_mm3: final_vol,
        initial_volume_mm3: init_vol,
        gpu_checkpoint_hits,
        gpu_checkpoint_cached,
        gpu_mid_volume_mm3,
    })
}

pub(crate) fn build_preview_shading_observation(
    sim: &SetupSimulationResult,
    shading: StockPreviewShadingKind,
) -> SimPreviewShadingObservation {
    let stock_kind = match sim.final_stock {
        SimulatedStock::Heightfield(_) => "heightfield",
        SimulatedStock::TriDexel(_) => "tri_dexel",
        SimulatedStock::Cylindrical(_) => "cylindrical",
    }
    .to_string();

    match shading {
        StockPreviewShadingKind::SmoothPreview => {
            let rep = evaluate_smooth_preview(sim, 0.05);
            SimPreviewShadingObservation {
                stock_kind,
                vertex_count: rep.smoothed_vertex_count,
                triangle_count: rep.smoothed_triangle_count,
                non_flat_quad_count: rep.smoothed_non_flat_quad_count,
                distinct_color_count: 1,
                volume_before_mm3: rep.volume_before_mm3,
                volume_after_mm3: rep.volume_after_mm3,
                volume_delta_mm3: rep.volume_delta_mm3,
                metrology_invariant: rep.metrology_invariant,
            }
        }
        StockPreviewShadingKind::Metallic
        | StockPreviewShadingKind::ErrorHeatmap
        | StockPreviewShadingKind::FinishHeatmap => {
            let vol_before = sim.final_stock.compute_volume_mm3();
            let color_mode = match shading {
                StockPreviewShadingKind::Metallic => SimStockColorMode::Metallic,
                StockPreviewShadingKind::ErrorHeatmap => SimStockColorMode::ErrorHeatmap {
                    tolerance_mm: 0.05,
                    max_scale_mm: 1.0,
                },
                StockPreviewShadingKind::FinishHeatmap => {
                    SimStockColorMode::FinishEstimateHeatmap {
                        target_cusp_um: 5.0,
                        max_cusp_um: 25.0,
                    }
                }
                StockPreviewShadingKind::SmoothPreview => unreachable!(),
            };
            let material =
                chip_project::ProjectDocument::new("preview").effective_workpiece_material();
            let (mesh, _) = sim.extract_stock_mesh_with_surface_analysis(
                &sim.final_stock,
                SimMeshOptions::new(color_mode, false),
                &material,
                None,
            );
            let vol_after = sim.final_stock.compute_volume_mm3();
            let delta = (vol_after - vol_before).abs();
            SimPreviewShadingObservation {
                stock_kind,
                vertex_count: mesh.vertices.len(),
                triangle_count: mesh.indices.len() / 3,
                non_flat_quad_count: 0,
                distinct_color_count: count_distinct_quantized_colors(&mesh),
                volume_before_mm3: vol_before,
                volume_after_mm3: vol_after,
                volume_delta_mm3: delta,
                metrology_invariant: delta <= 1e-9,
            }
        }
    }
}

impl InProcessDriver {
    pub(super) fn run_sim_playback_action_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        action: SimPlaybackActionKind,
    ) -> Result<SimPlaybackObservation, StepError> {
        let setup_id = req.project.setups.get(req.setup_idx).map(|s| s.id.clone());
        let sim = if let Some(ref sid) = setup_id
            && let Some(cached) = self.p54_sim_results.get(sid)
        {
            cached.clone()
        } else {
            let res = self.simulate_setup_impl(req)?;
            res.full_result.ok_or_else(|| {
                StepError::Execution("in-process sim missing full_result".to_string())
            })?
        };
        execute_playback_action_on_sim(&sim, action)
    }

    pub(crate) fn run_cancelled_simulation_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<SimCancelObservation, StepError> {
        let prior_setup_count = req.project.setups.len();
        let prior_op_count = req
            .project
            .setups
            .get(req.setup_idx)
            .map_or(0, |s| s.operations.len());

        let cancel = AtomicBool::new(true);
        let mut sim_req = SetupSimRequest::new(
            req.project,
            req.setup_idx,
            req.cad_doc,
            req.cad_revision,
            req.cache,
        );
        sim_req.resolution = req.resolution.unwrap_or(chip_sim::SimResolution::Standard);
        sim_req.engine = req.engine.unwrap_or(chip_sim::SimEngineKind::Heightmap);
        sim_req.backend_choice = req
            .backend_choice
            .unwrap_or(chip_sim::SimComputeBackendChoice::Cpu);
        sim_req.kinematics = resolve_setup_kinematics(req.project, req.setup_idx, None);
        sim_req.cancel = Some(&cancel);

        match simulate_project_setup(&sim_req) {
            Err(err) => Ok(SimCancelObservation {
                cancelled: err.to_ascii_lowercase().contains("cancel"),
                error_message: err,
                prior_setup_count,
                prior_op_count,
            }),
            Ok(_) => Ok(SimCancelObservation {
                cancelled: false,
                error_message: "simulation unexpectedly completed despite cancel flag".to_string(),
                prior_setup_count,
                prior_op_count,
            }),
        }
    }

    pub(super) fn generate_stock_preview_mesh_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        shading: StockPreviewShadingKind,
    ) -> Result<SimPreviewShadingObservation, StepError> {
        let setup_id = req.project.setups.get(req.setup_idx).map(|s| s.id.clone());
        let sim = if let Some(ref sid) = setup_id
            && let Some(cached) = self.p54_sim_results.get(sid)
        {
            cached.clone()
        } else {
            let res = self.simulate_setup_impl(req)?;
            res.full_result.ok_or_else(|| {
                StepError::Execution("in-process preview sim missing full_result".to_string())
            })?
        };
        Ok(build_preview_shading_observation(&sim, shading))
    }
}
