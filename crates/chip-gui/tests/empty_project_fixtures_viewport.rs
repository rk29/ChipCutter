#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Headless GUI + 3D viewport verification that:
//! 1. Workholding fixtures resolve and render immediately in the 3D viewport on a brand-new empty
//!    project with zero loaded CAD models and zero 2D sketches (bottom-up fixture-plate -> vise ->
//!    parallels -> 1-2-3 block authoring workflow).
//! 2. 1-2-3 Setup Blocks default to `Block123Layout::Single` (individual single block) and render
//!    as a single 12-triangle watertight solid.

use chip_cam::{
    Block123Layout, FixtureBody, FixturePlatePreset, InceptionJawMode, ParallelsPreset,
    ParallelsSpec, SetupBlock123Spec, StockConfig, VisePreset,
};
use chip_gui::{app::ChipCutterApp, camera::CadCamera};
use chip_math::ParamLength;

#[test]
fn empty_project_without_model_renders_fixtures_immediately_in_viewport() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    assert!(app.project().models.is_empty());
    assert!(app.project().sketches.is_empty());

    // Brand-new empty project (0 models, 0 sketches, 0 fixtures): nothing to frame yet.
    app.sync_viewport_scene_state();
    assert_eq!(app.viewport_fixture_geometry_counts(), (0, 0, 0));
    assert!(!app.viewport_has_stock_visual());
    assert!(app.compute_active_workspace_bounds_world().is_none());

    let default_cam_target = CadCamera::default().target_mm;
    let default_cam_dist = CadCamera::default().distance_mm;

    // 1. Start from the bottom: add an SMW Metric 20mm Fixture Plate with zero models loaded.
    app.add_fixture_headless(
        0,
        FixtureBody::default_fixture_plate(
            "plate_1",
            "SMW Metric 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        ),
    )
    .expect("add fixture plate");
    app.sync_viewport_scene_state();

    // First fixture on a model-less project must auto-frame the camera cleanly.
    assert!(
        (app.camera().target_mm - default_cam_target).length() > 1.0
            || (app.camera().distance_mm - default_cam_dist).abs() > 1.0,
        "adding the first fixture on an empty project should frame the fixture in the viewport"
    );
    assert!(
        !app.viewport_has_stock_visual(),
        "default RelativeBox should not show a phantom stock envelope before a model or fixed stock exists"
    );

    // 2. Stack an Inception Low Profile Vise, Matched Parallels, and an individual 1-2-3 Block.
    app.add_vise_preset_headless(
        0,
        VisePreset::InceptionLowProfile,
        InceptionJawMode::StepSmooth3mm,
    )
    .expect("add inception vise");
    app.add_parallels_headless(0, ParallelsSpec::from_preset(ParallelsPreset::Thin3mm))
        .expect("add parallels");
    let block_spec = SetupBlock123Spec::default();
    assert_eq!(
        block_spec.layout,
        Block123Layout::Single,
        "1-2-3 setup blocks must default to Block123Layout::Single"
    );
    app.add_block123_headless(0, block_spec)
        .expect("add single 1-2-3 block");

    // Refresh frame geometry cache and viewport scene state with ZERO models and ZERO sketches.
    let diags = app.resolved_fixture_mesh_diagnostics();
    assert_eq!(
        diags.len(),
        4,
        "all 4 fixtures must resolve with zero models loaded: {diags:?}"
    );
    for (id, vcount, tcount, watertight) in &diags {
        assert!(
            *vcount > 0 && *tcount > 0,
            "fixture '{id}' produced empty mesh"
        );
        assert!(*watertight, "fixture '{id}' mesh must be closed watertight");
    }
    // Single 1-2-3 block has exactly 12 triangles (1 prism, not a 24-triangle pair).
    assert_eq!(
        diags[3].2, 12,
        "default single 1-2-3 block must emit 12 triangles, got {:?}",
        diags[3]
    );

    app.sync_viewport_scene_state();
    let (fix_count, shaded_verts, shaded_tris) = app.viewport_fixture_geometry_counts();
    assert_eq!(fix_count, 4);
    assert!(shaded_verts > 0 && shaded_tris > 0);

    // Workspace bounds must exist and encompass the 300 x 250 mm SMW fixture plate + hardware.
    let bounds = app
        .compute_active_workspace_bounds_world()
        .expect("workspace bounds must be Some when fixtures exist without a model");
    let sz = bounds.size();
    assert!(
        sz.x >= 299.0 && sz.y >= 249.0 && sz.z >= 30.0,
        "workspace bounds should encompass the fixture plate & stacked fixtures, got {sz:?}"
    );

    // Offscreen wgpu viewport render with doc = None must visibly draw fixture pixels!
    app.reset_and_fit_isometric_workspace_camera();
    let rgba_with_fixtures = app
        .render_viewport_offscreen_rgba_headless(256, 192, Some(true))
        .expect("headless wgpu render with fixtures");
    let rgba_without_fixtures = app
        .render_viewport_offscreen_rgba_headless(256, 192, Some(false))
        .expect("headless wgpu render without fixtures");
    let (pix_with, _) = rgba_with_fixtures.as_chunks::<4>();
    let (pix_without, _) = rgba_without_fixtures.as_chunks::<4>();
    let changed_pixels = pix_with
        .iter()
        .zip(pix_without.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed_pixels > 500,
        "expected visible 3D fixture pixels rendered with zero models loaded, only {changed_pixels} pixels differed"
    );

    // Switching to explicit FixedBox stock before loading a model should also display stock.
    app.set_setup_stock_headless(
        0,
        StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
            z_align: chip_cam::FixedBoxZAlign::CenterZ,
        },
    )
    .expect("fixed box stock should apply");
    app.sync_viewport_scene_state();
    assert!(
        app.viewport_has_stock_visual(),
        "explicit FixedBox stock should render in the viewport even before a model is loaded"
    );
}
