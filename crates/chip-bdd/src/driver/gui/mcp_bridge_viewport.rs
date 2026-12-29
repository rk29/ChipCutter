//! Headless Offscreen `wgpu` 3D Viewport & Gizmo Rendering driver helpers.
//!
//! Shared by [`super::GuiDriver`] and [`crate::driver::InProcessDriver`]; `CliDriver` and
//! `McpDriver` inherit `BddDriver`'s `NotApplicableToDriver` defaults.
//! (Live Desktop GUI–MCP Bridge workflows now live in [`crate::workflows::mcp_bridge`].)

use std::{collections::HashSet, time::Duration};

use chip_cad::PartKey;
use chip_cam::TabMarker3D;
use chip_demos::SampleId;
use chip_gui::{
    PartGizmoMode,
    app::ChipCutterApp,
    panels::{InspectorFocus, OperationTab, SetupTab},
};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, ParamLength};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    driver::{GuiViewportCaptureAudit, GuiViewportRenderStats},
    registry::StepError,
    steps::params::ViewportCaptureScene,
};

const OFFSCREEN_WIDTH: u32 = 320;
const OFFSCREEN_HEIGHT: u32 = 240;

// ── Lever B: Headless Offscreen wgpu 3D Viewport & All 7 Gizmos ──────────────────────────────────

/// Decodes a rendered PNG + RGBA buffer and computes non-background coverage, color diversity,
/// and optional baseline pixel delta. Exposed publicly for negative unit tests.
pub fn analyze_offscreen_render_stats(
    rgba: &[u8],
    png_bytes: &[u8],
    width: u32,
    height: u32,
    baseline_rgba: Option<&[u8]>,
) -> Result<GuiViewportRenderStats, StepError> {
    if png_bytes.len() < 8 {
        return Err(StepError::Assertion(
            "offscreen viewport PNG buffer is empty or truncated".to_string(),
        ));
    }
    let decoded = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
        .map_err(|e| StepError::Assertion(format!("invalid PNG output: {e}")))?
        .to_rgba8();
    let (decoded_width, decoded_height) = decoded.dimensions();
    let expected_len = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected_len || decoded.as_raw().len() != expected_len {
        return Err(StepError::Assertion(format!(
            "offscreen RGBA/PNG size mismatch: expected {width}x{height} ({expected_len} bytes), decoded {decoded_width}x{decoded_height}"
        )));
    }

    let w = width as usize;
    let h = height as usize;
    let total_pixels = w * h;
    // Reference top-left and bottom-left pixels to account for studio vertical background gradient.
    let top_bg = [rgba[0], rgba[1], rgba[2]];
    let bot_off = (h.saturating_sub(1) * w) * 4;
    let bot_bg = [rgba[bot_off], rgba[bot_off + 1], rgba[bot_off + 2]];

    let mut non_background_pixels = 0usize;
    let mut quantized: HashSet<(u8, u8, u8)> = HashSet::new();
    let mut diff_pixels_vs_baseline = 0usize;
    let mut abs_rgb_delta_sum = 0u64;

    for y in 0..h {
        let t = if h > 1 {
            y as f32 / (h - 1) as f32
        } else {
            0.0
        };
        let bg_r = (f32::from(top_bg[0]) * (1.0 - t) + f32::from(bot_bg[0]) * t) as i32;
        let bg_g = (f32::from(top_bg[1]) * (1.0 - t) + f32::from(bot_bg[1]) * t) as i32;
        let bg_b = (f32::from(top_bg[2]) * (1.0 - t) + f32::from(bot_bg[2]) * t) as i32;

        for x in 0..w {
            let idx = (y * w + x) * 4;
            let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
            quantized.insert((r >> 4, g >> 4, b >> 4));

            let bg_dist = (i32::from(r) - bg_r).abs()
                + (i32::from(g) - bg_g).abs()
                + (i32::from(b) - bg_b).abs();
            if bg_dist > 14 {
                non_background_pixels += 1;
            }

            if let Some(base) = baseline_rgba
                && base.len() == expected_len
            {
                let delta = (i32::from(r) - i32::from(base[idx])).abs()
                    + (i32::from(g) - i32::from(base[idx + 1])).abs()
                    + (i32::from(b) - i32::from(base[idx + 2])).abs();
                abs_rgb_delta_sum += delta as u64;
                if delta > 12 {
                    diff_pixels_vs_baseline += 1;
                }
            }
        }
    }

    let mean_abs_rgb_delta_vs_baseline = if baseline_rgba.is_some() && total_pixels > 0 {
        abs_rgb_delta_sum as f64 / (total_pixels as f64 * 3.0)
    } else {
        0.0
    };

    Ok(GuiViewportRenderStats {
        width,
        height,
        png_byte_len: png_bytes.len(),
        decoded_width,
        decoded_height,
        total_pixels,
        non_background_pixels,
        distinct_quantized_colors: quantized.len(),
        diff_pixels_vs_baseline,
        mean_abs_rgb_delta_vs_baseline,
    })
}

pub(crate) fn gui_viewport_prepare_scene_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    scene: ViewportCaptureScene,
) -> Result<(), StepError> {
    match scene {
        ViewportCaptureScene::PartStockAndFixtures => {
            app.load_catalog_sample_headless(ctx, SampleId::FixturePlateDowelFlip)
                .map_err(|e| {
                    StepError::Execution(format!("load FixturePlateDowelFlip sample: {e}"))
                })?;
            app.set_active_setup_idx(0);
            app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            app.set_setup_tab(SetupTab::Fixtures);
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
        ViewportCaptureScene::ToolpathsCutterAndSimulatedStock => {
            app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
                .map_err(|e| StepError::Execution(format!("load MachinedPlate sample: {e}")))?;
            // Attach shared headless GpuSimContext when Lavapipe/Vulkan compute is available so
            // `sim_gpu_render` direct GPU stock rendering is exercised cleanly on the same device.
            let has_gpu = app.attach_shared_headless_gpu_sim_ctx();
            let gen_outcome = app
                .generate_filtered_and_wait_headless(ctx, None, None, Duration::from_secs(120))
                .map_err(|e| StepError::Execution(format!("headless generate failed: {e}")))?;
            if gen_outcome.generated.is_empty() || !gen_outcome.errors.is_empty() {
                return Err(StepError::Execution(format!(
                    "expected clean generated toolpaths, got {} generated / {} errors",
                    gen_outcome.generated.len(),
                    gen_outcome.errors.len()
                )));
            }
            app.apply_sim_settings_headless(
                Some(SimEngineKind::TriDexel),
                Some(if has_gpu {
                    SimComputeBackendChoice::Auto
                } else {
                    SimComputeBackendChoice::Cpu
                }),
                Some(SimResolution::Standard),
            );
            let _sim = app
                .simulate_setup_headless(
                    ctx,
                    0,
                    SimVerificationConfig::default(),
                    false,
                    None,
                    None,
                    Duration::from_secs(120),
                )
                .map_err(|e| StepError::Execution(format!("headless simulation failed: {e}")))?;
            if !app.scrub_sim_progress_headless(0.45) {
                return Err(StepError::Execution(
                    "failed to scrub completed simulation to midpoint".to_string(),
                ));
            }
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(true),
                Some(true),
                Some(false),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
        ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure => {
            app.load_catalog_sample_headless(ctx, SampleId::KeepOutClamps)
                .map_err(|e| StepError::Execution(format!("load KeepOutClamps sample: {e}")))?;
            app.set_active_setup_idx(0);
            if app.project().setups.is_empty() || app.project().setups[0].operations.is_empty() {
                return Err(StepError::Execution(
                    "KeepOutClamps sample missing setup or operation".to_string(),
                ));
            }
            app.set_inspector_focus(InspectorFocus::Operation {
                setup_idx: 0,
                op_idx: 0,
            });
            app.set_operation_tab(OperationTab::Geometry);

            // Run real reach analysis using the active operation's tool (or first project tool).
            let tool = app.project().setups[0].operations[0]
                .tool_id
                .as_ref()
                .and_then(|tid| app.project().tool(tid).cloned())
                .or_else(|| app.project().tools.first().cloned())
                .ok_or_else(|| {
                    StepError::Execution("missing tool for reach analysis".to_string())
                })?;
            let _reach = app
                .run_reach_analysis_headless(0, &tool)
                .map_err(|e| StepError::Execution(format!("run_reach_analysis_headless: {e}")))?;
            app.set_show_reach_heatmap(true);

            // Activate a real face-to-face measurement between two distinct B-Rep faces.
            let face_ids: Vec<chip_cad::FaceId> = app
                .effective_cad_doc_and_rev()
                .map(|(doc, _)| doc.faces.iter().map(|f| f.id).collect())
                .unwrap_or_default();
            if face_ids.len() < 2 {
                return Err(StepError::Execution(
                    "expected >= 2 B-Rep faces for viewport measurement".to_string(),
                ));
            }
            let face_a = face_ids[0];
            let face_b = face_ids[face_ids.len() / 2];
            let _meas = app
                .activate_measure_face_pair_headless(face_a, face_b)
                .map_err(|e| StepError::Execution(format!("activate measure face pair: {e}")))?;

            // Add a live holding-tab marker preview at the setup stock perimeter.
            let resolved = app
                .resolve_active_setup_headless()
                .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
            let stock_bb = resolved.stock.aabb_wcs();
            app.set_preview_tab_marker_headless(Some(TabMarker3D {
                contour_index: 0,
                s_norm: 0.5,
                center_wcs: DVec3::new(
                    0.5 * (stock_bb.min.x + stock_bb.max.x),
                    stock_bb.min.y + 4.0,
                    stock_bb.min.z,
                ),
                tangent_xy: DVec2::X,
                width_mm: 6.0,
                height_mm: 2.5,
                is_triangular: false,
                is_shared_bridge: false,
            }));

            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(true),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
        ViewportCaptureScene::TransformWcsRotaryAndSketchGuides => {
            app.load_catalog_sample_headless(ctx, SampleId::RotaryCrankshaftFixture)
                .map_err(|e| {
                    StepError::Execution(format!("load RotaryCrankshaftFixture sample: {e}"))
                })?;
            app.set_active_setup_idx(0);

            let setup_id = app
                .project()
                .setups
                .first()
                .map(|s| s.id.clone())
                .ok_or_else(|| StepError::Execution("missing rotary setup".to_string()))?;
            let primary_model_id = app
                .project()
                .primary_part_model()
                .map(|m| m.id.clone())
                .ok_or_else(|| StepError::Execution("missing rotary part model".to_string()))?;

            // Author a visible 2D sketch with rectangle (lines + arc corners), circle, and arc polyline.
            let mut sketch = SketchLayer::new("sk_vp_guides", "Guide Sketch", &setup_id);
            sketch.entities.push(SketchEntityEntry {
                id: "ent_rect".to_string(),
                name: "Guide Frame".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    anchor: RectAnchorMode::Center,
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(44.0),
                    height: ParamLength::from_mm(26.0),
                    corner_radius: ParamLength::from_mm(4.0),
                    rotation_deg: 0.0,
                },
            });
            sketch.entities.push(SketchEntityEntry {
                id: "ent_circle".to_string(),
                name: "Guide Bore".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(10.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(12.0),
                ),
            });
            let arc_poly = ArcPolyline2D {
                segments: vec![
                    ArcSegment2D::Line {
                        start: DVec2::new(-18.0, -8.0),
                        end: DVec2::new(0.0, -8.0),
                    },
                    ArcSegment2D::from_bulge(
                        DVec2::new(0.0, -8.0),
                        DVec2::new(14.0, 6.0),
                        0.414_213_56,
                    ),
                ],
                closed: false,
            };
            sketch.entities.push(SketchEntityEntry {
                id: "ent_arc".to_string(),
                name: "Guide Arc".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(arc_poly),
            });
            sketch.rebuild_regions(None);
            let _sk_idx = app.add_sketch_headless(sketch);

            // Focus setup + select part + activate Part Transform Gizmo.
            app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            app.set_setup_tab(SetupTab::Wcs);
            app.set_selected_setup_part(Some(PartKey::whole_model(primary_model_id)));
            app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
    }
    Ok(())
}

pub(crate) fn gui_viewport_capture_scene_impl(
    app: &mut ChipCutterApp,
    _ctx: &egui::Context,
    scene: ViewportCaptureScene,
) -> Result<GuiViewportCaptureAudit, StepError> {
    match scene {
        ViewportCaptureScene::PartStockAndFixtures => {
            // Baseline: part + WCS triad only (stock & fixtures hidden).
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Full scene: part + raw stock + WCS triad + enabled fixtures + probed pin datum.
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            let (full_rgba, full_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &full_rgba,
                &full_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;
            let (fixture_count, _, fixture_triangle_count) = app.viewport_fixture_geometry_counts();

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                has_stock_visual: app.viewport_has_stock_visual(),
                fixture_count,
                fixture_triangle_count,
                has_probed_pin_datum: app.highlight().probed_pin_datum.is_some(),
                ..Default::default()
            })
        }
        ViewportCaptureScene::ToolpathsCutterAndSimulatedStock => {
            // Baseline: part only (simulation & toolpaths hidden).
            app.sim_panel_mut().show_simulation = false;
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Full scene: generated toolpaths + animated 3D cutter assembly + simulated stock.
            app.sim_panel_mut().show_simulation = true;
            app.sim_panel_mut().show_machined_stock = true;
            app.sim_panel_mut().show_cutter_assembly = true;
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(true),
                Some(true),
                Some(false),
            );
            let _ = app.scrub_sim_progress_headless(0.45);
            let (full_rgba, full_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &full_rgba,
                &full_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            let used_gpu_direct_stock = app.is_gpu_direct_stock_active();
            let hl = app.highlight();

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                toolpath_entry_count: hl.toolpaths.len(),
                has_sim_stock_source: hl.sim_stock_source.is_some(),
                used_gpu_direct_stock,
                has_sim_cutter_mesh: hl.sim_tool_mesh.is_some(),
                ..Default::default()
            })
        }
        ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure => {
            // Capture active overlays first while reach, measure, boundary preview, and tab marker are set.
            let saved_tab = app.highlight().preview_tab_marker_wcs;
            let face_ids: Vec<chip_cad::FaceId> = app
                .effective_cad_doc_and_rev()
                .map(|(doc, _)| doc.faces.iter().map(|f| f.id).collect())
                .unwrap_or_default();

            // Baseline: part-only (no boundary preview, no reach heatmap, no measure, no tab marker).
            app.set_inspector_focus(InspectorFocus::Project);
            app.set_show_reach_heatmap(false);
            app.clear_measure_mode_headless();
            app.set_preview_tab_marker_headless(None);
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Restore full overlay scene: boundary preview + keep-out + reach heatmap + measurement + tab marker.
            app.set_inspector_focus(InspectorFocus::Operation {
                setup_idx: 0,
                op_idx: 0,
            });
            app.set_operation_tab(OperationTab::Geometry);
            app.set_show_reach_heatmap(true);
            if face_ids.len() >= 2 {
                let _ = app
                    .activate_measure_face_pair_headless(face_ids[0], face_ids[face_ids.len() / 2]);
            }
            app.set_preview_tab_marker_headless(saved_tab);
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(true),
            );
            let (full_rgba, full_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &full_rgba,
                &full_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            let has_boundary_preview = app.highlight().boundary_preview.is_some();
            let has_keepout_regions = !app.project().avoid_regions.is_empty();
            let has_reach_analysis = app.highlight().reach_analysis.is_some();
            let has_measure_state = app.highlight().measure_state.is_some();
            let has_tab_marker = app.highlight().preview_tab_marker_wcs.is_some();

            // Secondary capture: Operation Heights Z-planes overlay (`emit_z_planes_visuals`).
            app.set_operation_tab(OperationTab::Heights);
            let (zp_rgba, zp_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let secondary = analyze_offscreen_render_stats(
                &zp_rgba,
                &zp_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                secondary: Some(secondary),
                has_boundary_preview,
                has_keepout_regions,
                has_reach_analysis,
                has_measure_state,
                has_tab_marker,
                ..Default::default()
            })
        }
        ViewportCaptureScene::TransformWcsRotaryAndSketchGuides => {
            let sketch_idx = app.project().sketches.len().saturating_sub(1);

            // Unguided baseline: hide part gizmo, hide sketch, hide stock & fixtures.
            app.set_part_gizmo_mode_headless(false, PartGizmoMode::Translate);
            if !app.project().sketches.is_empty() {
                app.set_sketch_visibility_headless(sketch_idx, false)
                    .map_err(StepError::Execution)?;
            }
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Guided primary capture: Part Transform Gizmo (Translate arrows) + WCS triad + rotary axis + 2D sketch.
            if !app.project().sketches.is_empty() {
                app.set_sketch_visibility_headless(sketch_idx, true)
                    .map_err(StepError::Execution)?;
            }
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
            let (tr_rgba, tr_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &tr_rgba,
                &tr_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            let has_part_transform_gizmo = app.highlight().part_transform_gizmo.is_some();
            let has_rotary_gizmo = app.highlight().rotary.is_some();
            let sketch_visual_count = app.highlight().sketch_visuals.len();

            // Guided secondary capture: Part Transform Gizmo (Rotate rings) exercising rotate-handle emission.
            app.set_part_gizmo_mode_headless(true, PartGizmoMode::Rotate);
            let (rot_rgba, rot_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let secondary = analyze_offscreen_render_stats(
                &rot_rgba,
                &rot_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                secondary: Some(secondary),
                has_part_transform_gizmo,
                has_rotary_gizmo,
                sketch_visual_count,
                ..Default::default()
            })
        }
    }
}
