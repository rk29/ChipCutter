//! Focused headless UI & viewport coverage helpers invoked by the Phase 44 GUI BDD scenarios
//! (`inspectors_and_modals.feature` and `workspace_shortcuts_and_gizmos.feature`) to exercise
//! every Setup/Stock/WCS/Fixture mode, every CutterGeometry editor variant, machining-boundary
//! viewport previews, viewport picking modes, top-level menus, and Project Browser context menus.

use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, GridCoord, InceptionJawMode, MachiningBoundaryMode, Operation,
    OperationKind, PinWcsZDatum, RotaryAxisKind, RotaryConfig, RotaryDriveMode,
    RotaryFixturePreset, StockAxis, StockConfig, StockModeKind, StockTransform, StrategyParams,
    ToolContainmentMode, VCarveInlayMode, WcsOriginMode,
};
use chip_gui::{
    WorkspacePane,
    app::{ChipCutterApp, headless_api::HeadlessSimOptions},
    panels::{
        AlignEdgeTarget, FixturePlaceKind, InspectorFocus, OperationTab, SetupTab,
        SketchAuthorTool, ViewportPickMode, settings::SettingsSection,
        simulation::SimStockDisplayMode,
    },
    theme::AppTheme,
};
use chip_math::{DVec2, DVec3, ParamLength};
use chip_tools::CutterGeometry;
use egui::{Modifiers, Pos2};

use super::make_tool;
use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect, find_text_rect_containing,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame,
    },
    registry::StepError,
};

fn click_secondary(pos: Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

/// Exercises every Stock mode, WCS mode (including `FixtureDatumPin` + probed-pin callout +
/// multi-body `target_bodies`), oriented `StockTransform`, and every FixtureBody editor variant
/// inside `SetupInspector`, then restores the setup cleanly.
pub(in crate::steps::gui) fn exercise_all_setup_variants_in_inspector(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
) -> Result<(), StepError> {
    let saved_setup = app.project().setups[0].clone();
    let saved_tab = app.setup_tab();

    // 1. Stock tab variants: asymmetric RelativeBox + rounding, FixedBox, RelativeCylinder, FixedCylinder, oriented StockTransform
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);
    let stock_variants = [
        StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(4.0),
            side_neg_x: ParamLength::from_mm(6.0),
            side_pos_y: ParamLength::from_mm(5.0),
            side_neg_y: ParamLength::from_mm(3.0),
            symmetric_xy: false,
            top_offset_z: ParamLength::from_mm(2.0),
            bottom_offset_z: ParamLength::from_mm(3.0),
            sheet_thickness_z: ParamLength::from_mm(15.0),
            round_increment_mm: Some(5.0),
        },
        StockConfig::FixedBox {
            width_x: ParamLength::from_mm(120.0),
            depth_y: ParamLength::from_mm(90.0),
            height_z: ParamLength::from_mm(25.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(1.5),
            },
        },
        StockConfig::RelativeCylinder {
            axis: StockAxis::X,
            radial_offset: ParamLength::from_mm(3.0),
            top_offset: ParamLength::from_mm(2.0),
            bottom_offset: ParamLength::from_mm(2.0),
        },
        StockConfig::FixedCylinder {
            axis: StockAxis::Z,
            diameter: ParamLength::from_mm(60.0),
            length: ParamLength::from_mm(40.0),
            axial_top_offset: ParamLength::from_mm(2.0),
        },
    ];
    for (idx, stock) in stock_variants.into_iter().enumerate() {
        app.project_mut().setups[0].stock = stock.clone();
        // Exercise `StockConfig::converted_to_mode` across all 4×4 mode conversions (box <-> cylinder,
        // relative <-> fixed, with & without resolved setup / rotary axis / pure-2D flag).
        let resolved_opt = app.resolve_active_setup_headless().ok();
        for target in [
            StockModeKind::RelativeBox,
            StockModeKind::FixedBox,
            StockModeKind::RelativeCylinder,
            StockModeKind::FixedCylinder,
        ] {
            let _ =
                stock.converted_to_mode(target, resolved_opt.as_ref(), Some(StockAxis::X), false);
            let _ = stock.converted_to_mode(target, None, None, true);
        }
        // Also exercise `ResolvedStockGeometry::ray_intersect_wcs` & `ray_intersect_oriented_cylinder`
        if let Some(ref rs) = resolved_opt {
            let origin = DVec3::new(0.0, 0.0, 100.0);
            let _ = rs.stock.ray_intersect_wcs(origin, DVec3::NEG_Z);
            let _ = rs
                .stock
                .ray_intersect_wcs(DVec3::new(100.0, 0.0, 0.0), DVec3::NEG_X);
            let _ = rs
                .stock
                .ray_intersect_wcs(DVec3::new(500.0, 500.0, 500.0), DVec3::Z);
        }
        app.project_mut().setups[0].stock_transform = if idx == 1 {
            StockTransform {
                rotate_deg: [15.0, -10.0, 25.0],
                translate_mm: [2.0, -1.5, 0.5],
            }
        } else {
            StockTransform::IDENTITY
        };
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            &format!("setup_stock_variant_{idx}"),
            egui::vec2(480.0, 2400.0),
            ft,
            2,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
    }

    // 2. Fixtures tab: populate every FixtureBody kind (Vise, LowProfile, ToeClamp, Spoilboard,
    //    BoxKeepOut, CylinderKeepOut, FixturePlate with pins & clamps, RotaryModule, VBlock, Parallels, Block123)
    let mut plate = FixtureBody::default_fixture_plate(
        "cov_plate",
        "SMW Fixture Plate",
        FixturePlatePreset::default(),
    );
    if let chip_cam::FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "cov_pin_a",
            "Datum Pin A",
            GridCoord { col: 1, row: 1 },
            6.0,
            10.0,
            true,
        ));
        clamps.push(FixturePlateClamp::default_at(
            "cov_clamp_1",
            "Edge Clamp 1",
            GridCoord { col: 3, row: 1 },
            0.0,
            20.0,
        ));
    }
    app.project_mut().setups[0].fixtures = vec![
        FixtureBody::default_vise("cov_vise", "Generic Vise"),
        FixtureBody::default_inception_low_profile_vise(
            "cov_lp_vise",
            "Low Profile Vise",
            InceptionJawMode::default(),
        ),
        FixtureBody::default_toe_clamp("cov_toe", "Toe Clamp", DVec2::new(35.0, 0.0), 0.0),
        FixtureBody::default_spoilboard("cov_spoil", "MDF Spoilboard"),
        FixtureBody::default_box_keepout("cov_box_ko", "Box KeepOut", DVec3::new(0.0, 40.0, 5.0)),
        FixtureBody::default_cylinder_keepout(
            "cov_cyl_ko",
            "Bolt KeepOut",
            DVec2::new(-30.0, 0.0),
            0.0,
            18.0,
        ),
        plate,
        FixtureBody::default_rotary_module(
            "cov_rotary",
            "Carvera Air 4th Axis",
            RotaryFixturePreset::default(),
        ),
        FixtureBody::default_vblock("cov_vblock", "90 deg V-Block"),
        FixtureBody::default_parallels("cov_par", "Matched Parallels"),
        FixtureBody::default_block_123("cov_123", "1-2-3 Block"),
    ];
    app.set_setup_tab(SetupTab::Fixtures);
    for fix_idx in 0..app.project().setups[0].fixtures.len() {
        app.set_selected_fixture_idx(Some(fix_idx));
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            &format!("setup_fixture_kind_{fix_idx}"),
            egui::vec2(480.0, 2600.0),
            ft,
            1,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
    }

    // 3. WCS tab variants: StockBoxPoint, ModelBoxPoint, FixtureDatumPin (with probed pin callout!),
    //    plus target_bodies selector
    app.set_setup_tab(SetupTab::Wcs);
    app.project_mut().setups[0].emit_probe_datum_macro = true;
    app.project_mut().setups[0].target_bodies = vec![chip_cad::BodyId(0)];
    let wcs_variants = [
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        },
        WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        },
        WcsOriginMode::FixtureDatumPin {
            fixture_id: "cov_plate".to_string(),
            pin_id: "cov_pin_a".to_string(),
            z_datum: PinWcsZDatum::StockTop,
        },
        WcsOriginMode::FixtureDatumPin {
            fixture_id: "cov_plate".to_string(),
            pin_id: "cov_pin_a".to_string(),
            z_datum: PinWcsZDatum::PlateTop,
        },
    ];
    for (idx, origin) in wcs_variants.into_iter().enumerate() {
        app.project_mut().setups[0].wcs.origin = origin;
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            &format!("setup_wcs_variant_{idx}"),
            egui::vec2(480.0, 2600.0),
            ft,
            2,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
    }

    // 4. Render offscreen viewport once with fixture plate + probed pin datum active!
    let _ = app.render_viewport_offscreen_rgba_headless(192, 128, None);

    // Restore original setup & tab cleanly so downstream assertions remain exact.
    app.project_mut().setups[0] = saved_setup;
    app.set_setup_tab(saved_tab);
    app.set_selected_fixture_idx(Some(1));
    Ok(())
}

/// Temporarily cycles every `CutterGeometry` variant inside the open `ToolLibraryModal` so
/// `panels/tool_library/geometry_editor.rs` renders all 10 cutter types cleanly.
pub(in crate::steps::gui) fn exercise_all_cutter_geometries_in_tool_library(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
) -> Result<(), StepError> {
    let saved_tools = app.global_tools().tools.clone();
    let saved_idx = app.tool_library_modal_mut().selected_tool_idx;

    let extra_geoms: &[(&str, CutterGeometry)] = &[
        (
            "cov_bull",
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 6.0,
                corner_radius_mm: 1.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "cov_ball",
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        (
            "cov_chamfer",
            CutterGeometry::ChamferMill {
                diameter_mm: 8.0,
                tip_diameter_mm: 0.5,
                included_angle_deg: 90.0,
                flute_length_mm: 10.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 8.0,
                flutes: 2,
            },
        ),
        (
            "cov_drill",
            CutterGeometry::TwistDrill {
                diameter_mm: 5.0,
                point_angle_deg: 118.0,
                flute_length_mm: 40.0,
                overall_length_mm: 75.0,
                shank_diameter_mm: 5.0,
                flutes: 2,
            },
        ),
        (
            "cov_face",
            CutterGeometry::FaceMill {
                cutting_diameter_mm: 32.0,
                outside_diameter_mm: 34.0,
                corner_radius_mm: 0.8,
                flute_length_mm: 10.0,
                overall_length_mm: 45.0,
                shank_diameter_mm: 12.0,
                flutes: 4,
            },
        ),
        (
            "cov_thread",
            CutterGeometry::ThreadMill {
                diameter_mm: 4.8,
                neck_diameter_mm: 3.2,
                neck_length_mm: 16.0,
                pitch_mm: 1.0,
                teeth_count: 3,
                thread_angle_deg: 60.0,
                flute_length_mm: 3.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "cov_lollipop",
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 16.0,
                flute_length_mm: 6.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "cov_slot",
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 3.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 6.0,
                neck_length_mm: 18.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 8.0,
                flutes: 4,
            },
        ),
        (
            "cov_dovetail",
            CutterGeometry::DovetailCutter {
                diameter_mm: 12.0,
                side_angle_deg: 60.0,
                cutting_height_mm: 5.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 6.0,
                neck_length_mm: 16.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 8.0,
                flutes: 4,
            },
        ),
    ];

    let base_len = app.global_tools().tools.len();
    for (i, (id, geom)) in extra_geoms.iter().enumerate() {
        app.global_tools_mut()
            .tools
            .push(make_tool(id, (50 + i) as u32, id, 28.0, geom.clone()));
    }
    for i in 0..extra_geoms.len() {
        app.tool_library_modal_mut().selected_tool_idx = base_len + i;
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            &format!("tool_geom_editor_{i}"),
            egui::vec2(1280.0, 900.0),
            ft,
            1,
            |ui| app.render_headless_modals_frame(ui.ctx()),
        )?;
    }

    app.global_tools_mut().tools = saved_tools;
    app.tool_library_modal_mut().selected_tool_idx = saved_idx;
    Ok(())
}

/// Renders active operation Geometry tabs (`cutting_area_cards.rs`) and offscreen viewport frames
/// (`chip-cam/src/boundary_preview.rs` + `chip-gui/src/viewport/gizmos/boundary.rs`), and drives
/// viewport pick clicks across key `ViewportPickMode` variants (`app/viewport_controller/picking.rs`).
pub(in crate::steps::gui) fn exercise_boundary_previews_and_viewport_picking(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
) -> Result<(), StepError> {
    let saved_project = app.project().clone();
    let saved_focus = app.inspector_focus();
    let saved_op_tab = app.operation_tab();

    // Build boundary-rich 3D & rotary operations so both cutting_area_cards.rs and
    // boundary_preview.rs / gizmos/boundary.rs execute across every MachiningBoundaryMode.
    let modes = [
        (
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolCenterOnBoundary,
            true,
        ),
        (
            MachiningBoundaryMode::ModelBoundingBox,
            ToolContainmentMode::ToolInsideBoundary,
            false,
        ),
        (
            MachiningBoundaryMode::StockBox,
            ToolContainmentMode::ToolOutsideBoundary,
            false,
        ),
        (
            MachiningBoundaryMode::SelectedRegions,
            ToolContainmentMode::ToolCenterOnBoundary,
            false,
        ),
    ];

    app.project_mut().setups[0].operations.clear();
    for (idx, &(mode, containment, fill_holes)) in modes.iter().enumerate() {
        let mut op = Operation::new(
            format!("cov_bnd_{idx}"),
            format!("Boundary Preview {idx}"),
            OperationKind::Adaptive3D,
        );
        if let StrategyParams::Adaptive3D(ref mut p) = *op.strategy_mut() {
            p.boundary.boundary_mode = mode;
            p.boundary.tool_containment = containment;
            p.boundary.boundary_offset = ParamLength::from_mm(2.0);
            p.boundary.silhouette_fill_holes = fill_holes;
        }
        op.avoid.avoid_all_fixtures = true;
        app.project_mut().setups[0].operations.push(op);
    }
    let mut rot_op = Operation::new(
        "cov_rot_bnd",
        "Rotary Boundary",
        OperationKind::Rotary2Linear,
    );
    rot_op.avoid.avoid_all_fixtures = true;
    app.project_mut().setups[0].operations.push(rot_op);
    app.project_mut().setups[0].rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::XAxis,
        ..RotaryConfig::default()
    };

    for op_idx in 0..app.project().setups[0].operations.len() {
        app.set_inspector_focus(InspectorFocus::Operation {
            setup_idx: 0,
            op_idx,
        });
        app.set_operation_tab(OperationTab::Geometry);
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            &format!("cov_op_geom_card_{op_idx}"),
            egui::vec2(480.0, 2200.0),
            ft,
            1,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        let _ = app.render_viewport_offscreen_rgba_headless(192, 128, None);
    }

    // Exercise viewport pick clicks across orientation, WCS, op geometry, keep-out, and measure modes
    // on BOTH the current mesh AND a real B-Rep STEP plate with a bore so picking.rs hits actual
    // planar faces, straight edges, and cylindrical holes!
    let step_path = std::env::temp_dir().join(format!(
        "chip_bdd_p44_pick_plate_{}.step",
        std::process::id()
    ));
    let mut pick_app = ChipCutterApp::new_headless(ctx);
    if let Ok(step_txt) = crate::builders::geometry::build_parametric_plate_step(
        "pick_plate.step",
        [60.0, 40.0, 12.0],
        0.0,
        &[(30.0, 20.0, 6.0)],
        &[],
        false,
    ) && std::fs::write(&step_path, step_txt.as_bytes()).is_ok()
    {
        let _ = pick_app.import_step_headless(&step_path);
        let _ = std::fs::remove_file(&step_path);
        pick_app.project_mut().setups[0]
            .operations
            .push(Operation::new(
                "pick_op_0",
                "Pick Op",
                OperationKind::Pocket2D,
            ));
        pick_app
            .project_mut()
            .avoid_regions
            .push(chip_cam::SharedAvoidRegion::new(
                "pick_ko_0",
                "Pick KeepOut",
            ));
        pick_app.reset_and_fit_isometric_workspace_camera();
    }
    let screen = egui::vec2(1024.0, 720.0);
    let probe_points = [
        Pos2::new(512.0, 360.0),
        Pos2::new(480.0, 340.0),
        Pos2::new(545.0, 375.0),
    ];
    let pick_modes = [
        ViewportPickMode::InspectEntity,
        ViewportPickMode::SetupWcsZ { setup_idx: 0 },
        ViewportPickMode::SetupWcsX { setup_idx: 0 },
        ViewportPickMode::SetupWcsXyPlane { setup_idx: 0 },
        ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: 0 },
        ViewportPickMode::SetupWcsOriginFeature { setup_idx: 0 },
        ViewportPickMode::OpPlanarFaces {
            setup_idx: 0,
            op_idx: 0,
        },
        ViewportPickMode::OpClosedLoops {
            setup_idx: 0,
            op_idx: 0,
        },
        ViewportPickMode::OpOpenChain {
            setup_idx: 0,
            op_idx: 0,
            start_edge: None,
        },
        ViewportPickMode::OpCylindricalHoles {
            setup_idx: 0,
            op_idx: 0,
        },
        ViewportPickMode::PickSetupLayFlatFace { setup_idx: 0 },
        ViewportPickMode::PickSetupAlignEdge {
            setup_idx: 0,
            target_axis: AlignEdgeTarget::PosX,
        },
        ViewportPickMode::PickSetupAlignEdge {
            setup_idx: 0,
            target_axis: AlignEdgeTarget::PosY,
        },
        ViewportPickMode::PickStockAlignFace { setup_idx: 0 },
        ViewportPickMode::PickStockAlignEdge {
            setup_idx: 0,
            target_axis: AlignEdgeTarget::PosX,
        },
        ViewportPickMode::PickKeepOutGeometry { region_idx: 0 },
        ViewportPickMode::PlaceFixtureClamp {
            setup_idx: 0,
            kind: FixturePlaceKind::ToeClamp,
        },
        ViewportPickMode::PlaceFixtureClamp {
            setup_idx: 0,
            kind: FixturePlaceKind::CylinderKeepOut,
        },
        ViewportPickMode::Measure,
    ];
    for (idx, mode) in pick_modes.into_iter().enumerate() {
        let pt = probe_points[idx % probe_points.len()];
        pick_app.set_pick_mode(mode);
        *ft += 0.05;
        let shapes = pump_ui_frame(ctx, screen, *ft, click_primary(pt), |ui| {
            pick_app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        });
        let _ = assert_no_exotic_glyphs(&shapes, "viewport_pick_mode_click")?;
    }
    // Second Measure click + offscreen render exercises `emit_measure_visuals`!
    pick_app.set_pick_mode(ViewportPickMode::Measure);
    *ft += 0.05;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(Pos2::new(490.0, 350.0)),
        |ui| {
            pick_app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        },
    );
    let _ = pick_app.render_viewport_offscreen_rgba_headless(192, 128, None);

    // Exercise SketchAuthor picking + `pick_sketch_layer_2d` on an active sketch
    let mut sk = chip_sketch::SketchLayer::new("pick_sk_0", "Pick Sketch", "setup_1");
    sk.entities.push(chip_sketch::SketchEntityEntry {
        id: "pick_rect_0".to_string(),
        name: "Pick Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: chip_sketch::SketchEntity::Rectangle {
            anchor: chip_sketch::RectAnchorMode::Center,
            x: ParamLength::from_mm(30.0),
            y: ParamLength::from_mm(20.0),
            width: ParamLength::from_mm(24.0),
            height: ParamLength::from_mm(16.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let _ = chip_sketch::pick_sketch_layer_2d(&sk, DVec2::new(30.0, 28.0), 3.0, false);
    let _ = chip_sketch::pick_sketch_layer_2d(&sk, DVec2::new(30.0, 20.0), 3.0, true);
    let _ = chip_sketch::pick_sketch_layer_2d(&sk, DVec2::new(999.0, 999.0), 3.0, false);
    pick_app.project_mut().sketches.push(sk);
    pick_app.set_pick_mode(ViewportPickMode::SketchAuthor {
        sketch_idx: 0,
        tool: SketchAuthorTool::Rectangle,
    });
    *ft += 0.05;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(Pos2::new(512.0, 360.0)),
        |ui| {
            pick_app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        },
    );
    pick_app.set_pick_mode(ViewportPickMode::InspectEntity);

    // Render `InspectorFocus::CadEntity`, `Project`, `Model`, `Sketch`, `KeepOutRegion`, `ProjectTool`
    for focus in [
        InspectorFocus::CadEntity,
        InspectorFocus::Project,
        InspectorFocus::Model { model_idx: 0 },
        InspectorFocus::Sketch { sketch_idx: 0 },
        InspectorFocus::KeepOutRegion { region_idx: 0 },
    ] {
        pick_app.set_inspector_focus(focus);
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            &format!("cov_focus_{focus:?}"),
            egui::vec2(480.0, 1800.0),
            ft,
            1,
            |ui| pick_app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
    }

    // Exercise multi-body STEP `render_target_bodies_body` & `render_orientation_panel` + `extract_body`
    let mb_path = std::env::temp_dir().join(format!(
        "chip_bdd_p44_multibody_gui_{}.step",
        std::process::id()
    ));
    let mb_txt = crate::builders::geometry::build_parametric_multi_body_step(
        "multibody_gui.step",
        &[
            ("BodyA", [0.0, 0.0, 0.0], [24.0, 20.0, 10.0]),
            ("BodyB", [35.0, 0.0, 0.0], [20.0, 16.0, 8.0]),
        ],
    );
    if std::fs::write(&mb_path, mb_txt.as_bytes()).is_ok() {
        if let Ok(mb_doc) = pick_app.import_step_headless(&mb_path) {
            for b in &mb_doc.bodies {
                let _ = mb_doc.extract_body(b.id);
            }
            pick_app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            pick_app.set_setup_tab(SetupTab::Wcs);
            let _ = pump_panel_and_assert_ascii_glyphs(
                ctx,
                "cov_multibody_target_bodies",
                egui::vec2(480.0, 2600.0),
                ft,
                2,
                |ui| pick_app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            )?;
        }
        let _ = std::fs::remove_file(&mb_path);
    }

    // Also run a fast Tri-Dexel GPU simulation on `pick_app` and render offscreen viewport so
    // `SimGpuStockRenderer::prepare_tridexel` & `build_tridexel_overflow_gpu_buffers` execute!
    let mut face_op = Operation::new("cov_td_face", "TD Face", OperationKind::Facing);
    let t_flat = make_tool(
        "cov_td_t1",
        1,
        "6mm Flat",
        26.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
    );
    pick_app.project_mut().ensure_tool_embedded(&t_flat);
    face_op.tool_id = Some(t_flat.id.clone());
    pick_app.project_mut().setups[0].operations = vec![face_op];
    let td_opts = HeadlessSimOptions {
        engine: chip_sim::SimEngineKind::TriDexel,
        resolution: chip_sim::SimResolution::Standard,
        backend_choice: chip_sim::SimComputeBackendChoice::Gpu,
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock_from_part: false,
        tolerance_mm: None,
        cl_override: None,
        auto_generate_if_needed: true,
    };
    if pick_app
        .simulate_setup_with_options_headless(ctx, 0, &td_opts, std::time::Duration::from_secs(20))
        .is_ok()
    {
        for mode in [
            SimStockDisplayMode::ByOperation,
            SimStockDisplayMode::ErrorHeatmap,
        ] {
            pick_app.set_sim_stock_display_mode_headless(mode);
            let _ = pick_app.render_viewport_offscreen_rgba_headless(192, 128, None);
        }
        let _ = pump_panel_and_assert_ascii_glyphs(
            ctx,
            "cov_tridexel_sim_pane",
            egui::vec2(960.0, 320.0),
            ft,
            2,
            |ui| pick_app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
        )?;
    }

    // Exercise Settings modal across Dark & Light themes and Network (0.0.0.0) without/with token
    pick_app.open_settings_modal(SettingsSection::McpServer);
    pick_app.prefs_mut().mcp_bind_host = "0.0.0.0".to_string();
    pick_app.prefs_mut().mcp_auth_token = None;
    for theme in [AppTheme::Dark, AppTheme::Light] {
        pick_app.prefs_mut().theme = theme;
        for sec in [
            SettingsSection::General,
            SettingsSection::Viewport,
            SettingsSection::Simulation,
            SettingsSection::McpServer,
        ] {
            pick_app.set_settings_modal_section(sec);
            let _ = pump_panel_and_assert_ascii_glyphs(
                ctx,
                &format!("cov_settings_{theme:?}_{sec:?}"),
                egui::vec2(1280.0, 900.0),
                ft,
                1,
                |ui| pick_app.render_headless_modals_frame(ui.ctx()),
            )?;
        }
    }
    pick_app.close_all_modals();

    // Also render all 5 OperationInspector tabs across diverse 2.5D/3D/Rotary/Undercut op kinds!
    for op_kind in [
        OperationKind::Facing,
        OperationKind::Pocket2D,
        OperationKind::Contour2D,
        OperationKind::DrillBore,
        OperationKind::ThreadMill,
        OperationKind::VCarve,
        OperationKind::Adaptive3D,
        OperationKind::Waterline3D,
        OperationKind::Parallel3D,
        OperationKind::Scallop3D,
        OperationKind::Deburr3D,
        OperationKind::SlotUndercut,
        OperationKind::Dovetail,
        OperationKind::Undercut3D,
        OperationKind::Rotary2Linear,
        OperationKind::Rotary4AxisSim,
    ] {
        let mut op = Operation::new("cov_tab_op", "Cov Op", op_kind);
        if let StrategyParams::Pocket2D(ref mut p) = *op.strategy_mut() {
            p.finish_wall_pass = true;
        }
        if let StrategyParams::Waterline3D(ref mut p) = *op.strategy_mut() {
            p.adaptive_stepdown = false;
        }
        op.passes.even_stepdowns = true;
        if let StrategyParams::Contour2D(ref mut p) = *op.strategy_mut() {
            p.tabs.enabled = true;
        }
        if let StrategyParams::VCarve(ref mut p) = *op.strategy_mut() {
            p.flat_depth = Some(ParamLength::from_mm(2.5));
            p.clearing_tool_id = Some(chip_tools::ToolId("cov_td_t1".to_string()));
            p.inlay_mode = VCarveInlayMode::MalePlug {
                start_depth: ParamLength::from_mm(2.0),
                glue_gap_bottom: ParamLength::from_mm(0.5),
                border_margin: ParamLength::from_mm(3.0),
                auto_mirror_x: true,
            };
        }
        if op_kind == OperationKind::Pocket2D || op_kind == OperationKind::VCarve {
            op.tool_id = Some(chip_tools::ToolId("cov_td_t1".to_string()));
            op.preset_id = Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string());
        }
        pick_app.project_mut().setups[0].operations = vec![op];
        pick_app.set_inspector_focus(InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0,
        });
        for tab in [
            OperationTab::Tool,
            OperationTab::Geometry,
            OperationTab::Heights,
            OperationTab::Passes,
            OperationTab::Linking,
        ] {
            pick_app.set_operation_tab(tab);
            let _ = pump_panel_and_assert_ascii_glyphs(
                ctx,
                &format!("cov_all_op_{op_kind:?}_{tab:?}"),
                egui::vec2(480.0, 2200.0),
                ft,
                1,
                |ui| pick_app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            )?;
        }
    }

    // Restore original project & focus cleanly.
    *app.project_mut() = saved_project;
    app.set_inspector_focus(saved_focus);
    app.set_operation_tab(saved_op_tab);
    Ok(())
}

/// Renders top menus (clicking each menu header), full docked workspace panes, and Project Browser
/// right-click context menus (`app/menus.rs`, `app/pane_behavior.rs`, `panels/browser/context_menus.rs`).
pub(in crate::steps::gui) fn exercise_menus_browser_context_menus_and_panes(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
) -> Result<(), StepError> {
    let screen = egui::vec2(1280.0, 860.0);

    // 1. Open each top-level menu bar dropdown by clicking its header
    *ft += 0.05;
    let bar_shapes = pump_ui_frame(ctx, screen, *ft, Vec::new(), |ui| {
        app.render_headless_top_bars(ui);
    });
    for menu_label in [
        "File",
        "Edit",
        "View",
        "Setup",
        "Operation",
        "Tools",
        "Simulate",
        "Help",
    ] {
        if let Some(rect) = find_text_rect(&bar_shapes, menu_label) {
            *ft += 0.05;
            let shapes = pump_ui_frame(ctx, screen, *ft, click_primary(rect.center()), |ui| {
                app.render_headless_top_bars(ui);
            });
            let _ = assert_no_exotic_glyphs(&shapes, &format!("top_menu_{menu_label}"))?;
            // Pump one follow-up frame so the opened popup menu renders its items
            *ft += 0.05;
            let popup = pump_ui_frame(ctx, screen, *ft, Vec::new(), |ui| {
                app.render_headless_top_bars(ui);
            });
            let _ = assert_no_exotic_glyphs(&popup, &format!("top_menu_open_{menu_label}"))?;
        }
    }

    // 2. Render full docked workspace frame (exercises pane_behavior.rs across active tiles)
    *ft += 0.05;
    let ws_shapes = pump_ui_frame(ctx, screen, *ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let _ = assert_no_exotic_glyphs(&ws_shapes, "full_workspace_frame")?;

    // 3. Render Project Browser and trigger right-click context menus on folders & items
    let browser_screen = egui::vec2(380.0, 1400.0);
    *ft += 0.05;
    let b_shapes = pump_ui_frame(ctx, browser_screen, *ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    for needle in [
        "Models",
        "Sketches",
        "Keep-Out",
        "Project Tools",
        "Setup",
        "Fixtures",
        "Pocket",
    ] {
        if let Some(rect) = find_text_rect_containing(&b_shapes, needle) {
            *ft += 0.05;
            let _ = pump_ui_frame(
                ctx,
                browser_screen,
                *ft,
                click_primary(rect.center()),
                |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
                },
            );
            *ft += 0.05;
            let _ = pump_ui_frame(
                ctx,
                browser_screen,
                *ft,
                click_secondary(rect.center()),
                |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
                },
            );
            *ft += 0.05;
            let ctx_shapes = pump_ui_frame(ctx, browser_screen, *ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
            });
            let _ = assert_no_exotic_glyphs(&ctx_shapes, &format!("browser_ctx_{needle}"))?;
        }
    }

    Ok(())
}

/// Renders offscreen simulated stock viewport frames across display modes (`Metallic`, `ByOperation`,
/// `ErrorHeatmap`, `CuttingSpeedHeatmap`, `FinishEstimateHeatmap`) to exercise `GpuStockRenderHandle`
/// and `chip-stock/src/gpu/snapshot.rs`.
pub(in crate::steps::gui) fn exercise_sim_viewport_display_modes(app: &mut ChipCutterApp) {
    let saved_mode = app.sim_stock_display_mode();
    for mode in [
        SimStockDisplayMode::Metallic,
        SimStockDisplayMode::ByOperation,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
    ] {
        app.set_sim_stock_display_mode_headless(mode);
        let _ = app.render_viewport_offscreen_rgba_headless(192, 128, None);
    }
    app.set_sim_stock_display_mode_headless(saved_mode);
}
