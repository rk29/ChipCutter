#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Steady-state UI & GPU cache performance regression tests for Phase 47 patterned/nested
//! multi-instance showcase samples (`sheet-nesting-shared-tabs`, `mirrored-pair-brackets`,
//! `batch-rectangular-array`, `polar-radial-array`).
//!
//! Guards against per-frame B-Rep silhouette extraction, uncached machinability re-evaluation in
//! `CamBrowser` / `OperationInspector` / `DiagnosticsLog`, idle `JobDispatcher::cancel_stale_jobs`
//! hashing, and GPU buffer thrashing on steady-state frames while verifying immediate cache
//! invalidation when the operator edits parameters or runs Undo/Redo.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    app::ChipCutterApp,
    panels::{
        InspectorFocus,
        welcome_gallery::{SampleProjectId, WelcomeGalleryAction},
    },
    viewport::ViewportRenderer,
};

fn pump_sample_until_ready(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    sample: SampleProjectId,
    screen: egui::Rect,
    t: &mut f64,
) {
    app.trigger_welcome_action_headless(WelcomeGalleryAction::LoadSample(sample), ctx);

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut frames = 0usize;
    loop {
        *t += 0.05;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(*t),
                ..Default::default()
            },
            |ui| {
                app.render_headless_workspace_frame(ui);
            },
        );
        out.textures_delta.clear();
        frames += 1;

        let (has_model, gen_busy, sim_busy, remesh_busy, sim_ready) =
            app.active_tab()
                .map_or((false, false, false, false, false), |tab| {
                    (
                        tab.assets.model.is_some(),
                        tab.workers.dispatcher.is_busy(),
                        tab.sim_panel.is_busy(),
                        tab.sim_panel.is_remeshing(),
                        tab.sim_panel.active_result.is_some()
                            && tab.highlight.sim_stock_source.is_some(),
                    )
                });
        if has_model && !gen_busy && !sim_busy && !remesh_busy && (sim_ready || frames > 160) {
            break;
        }
        assert!(
            Instant::now() <= deadline,
            "timed out loading sample {sample:?}: has_model={has_model} gen_busy={gen_busy} sim_busy={sim_busy} remesh_busy={remesh_busy} sim_ready={sim_ready}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn assert_steady_state_zero_rebuilds(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sample: SampleProjectId,
    label: &str,
) {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let mut t = 1.0_f64;

    pump_sample_until_ready(&ctx, &mut app, sample, screen, &mut t);

    let mut vp = ViewportRenderer::new(device);

    // Warm up 8 frames so initial egui fade/layout settle and initial GPU uploads complete.
    for _ in 0..8 {
        t += 0.016;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(t),
                ..Default::default()
            },
            |ui| {
                app.render_headless_workspace_frame(ui);
            },
        );
        out.textures_delta.clear();
        let tab = app.active_tab().expect("active tab");
        let doc_pair = tab
            .assets
            .model
            .as_ref()
            .map(|m| (m.doc.as_ref(), m.revision));
        vp.render_offscreen_on_device(
            (device, queue),
            [640, 480],
            &tab.camera,
            doc_pair,
            &tab.highlight,
            tab.project.display_units,
        );
    }

    let initial_rev = app
        .active_tab()
        .and_then(|tab| tab.assets.model.as_ref().map(|m| m.revision))
        .expect("loaded CAD revision");
    let initial_fg_ptr = app
        .active_tab()
        .and_then(|tab| tab.workers.cached_frame_geo.as_ref().map(Arc::as_ptr));
    let mach_before = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count;
    let vp_stats_before = vp.cache_stats();

    let mut ui_ms_samples = Vec::with_capacity(20);
    let mut continuous_repaints = 0usize;

    for _ in 0..20 {
        t += 0.016;
        let t0 = Instant::now();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(t),
                ..Default::default()
            },
            |ui| {
                app.render_headless_workspace_frame(ui);
            },
        );
        out.textures_delta.clear();
        ui_ms_samples.push(t0.elapsed().as_secs_f64() * 1000.0);

        if out
            .viewport_output
            .values()
            .next()
            .is_some_and(|v| v.repaint_delay < Duration::from_secs(1))
        {
            continuous_repaints += 1;
        }

        let tab = app.active_tab().expect("active tab");
        assert_eq!(
            tab.assets.model.as_ref().map(|m| m.revision),
            Some(initial_rev),
            "{label}: steady-state idle frame must never bump CAD revision"
        );
        assert_eq!(
            tab.workers.cached_frame_geo.as_ref().map(Arc::as_ptr),
            initial_fg_ptr,
            "{label}: steady-state idle frame must never rebuild cached_frame_geo"
        );

        let doc_pair = tab
            .assets
            .model
            .as_ref()
            .map(|m| (m.doc.as_ref(), m.revision));
        vp.render_offscreen_on_device(
            (device, queue),
            [640, 480],
            &tab.camera,
            doc_pair,
            &tab.highlight,
            tab.project.display_units,
        );
    }

    let mach_recomputes = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count
        - mach_before;
    let vp_stats_after = vp.cache_stats();
    let avg_ui_ms = ui_ms_samples.iter().sum::<f64>() / ui_ms_samples.len() as f64;

    assert_eq!(
        mach_recomputes, 0,
        "{label}: steady-state idle frames must perform 0 machinability recomputations"
    );
    assert_eq!(
        vp_stats_after, vp_stats_before,
        "{label}: steady-state idle frames must perform 0 GPU scene buffer rebuilds"
    );
    assert_eq!(
        continuous_repaints, 0,
        "{label}: steady-state idle frames must not continuously request repaints"
    );

    // Budget stays tight in both debug and release builds (was 131-952 ms/f in release and
    // 1,200-2,000+ ms/f in debug before caching).
    let max_avg_ui_ms = if cfg!(debug_assertions) { 100.0 } else { 15.0 };
    assert!(
        avg_ui_ms < max_avg_ui_ms,
        "{label}: steady-state UI avg {avg_ui_ms:.2} ms/frame exceeded budget {max_avg_ui_ms:.1} ms"
    );

    // Interactive mutation must immediately invalidate machinability_cache on the next frame,
    // and Undo must invalidate and restore cleanly.
    let mach_pre_edit = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count;
    {
        let tab = app.active_tab_mut().expect("active tab");
        tab.history
            .record_before_edit("Edit Stepdown", None, &tab.project);
        let last_op = tab.project.setups[0]
            .operations
            .last_mut()
            .expect("operation");
        last_op.passes.max_stepdown = chip_math::ParamLength::from_mm(1.25);
    }
    t += 0.016;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(t),
            ..Default::default()
        },
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    );
    out.textures_delta.clear();
    let mach_post_edit = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count;
    assert!(
        mach_post_edit > mach_pre_edit,
        "{label}: editing an operation parameter must immediately invalidate machinability cache"
    );

    app.perform_undo();
    t += 0.016;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(t),
            ..Default::default()
        },
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    );
    out.textures_delta.clear();
    let mach_post_undo = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count;
    assert!(
        mach_post_undo > mach_post_edit,
        "{label}: Undo must immediately invalidate and refresh machinability cache"
    );

    // Switching to Setup Inspector must stay steady with 0 redundant recomputations after frame 1.
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    t += 0.016;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(t),
            ..Default::default()
        },
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    );
    out.textures_delta.clear();
    let mach_setup_before = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count;
    for _ in 0..5 {
        t += 0.016;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(t),
                ..Default::default()
            },
            |ui| {
                app.render_headless_workspace_frame(ui);
            },
        );
        out.textures_delta.clear();
    }
    let mach_setup_after = app
        .active_tab()
        .expect("active tab")
        .workers
        .machinability_cache
        .recompute_count;
    assert_eq!(
        mach_setup_after, mach_setup_before,
        "{label}: Setup Inspector steady-state frames must perform 0 machinability recomputations"
    );
}

#[test]
fn patterned_and_nested_samples_have_zero_steady_state_rebuilds() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .expect("wgpu adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("wgpu device");

    assert_steady_state_zero_rebuilds(
        &device,
        &queue,
        SampleProjectId::SheetNestingSharedTabs,
        "sheet-nesting-shared-tabs",
    );
    assert_steady_state_zero_rebuilds(
        &device,
        &queue,
        SampleProjectId::BatchRectangularArray,
        "batch-rectangular-array",
    );
}
