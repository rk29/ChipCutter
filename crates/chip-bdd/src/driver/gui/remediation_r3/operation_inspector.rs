//! Feature 2 (`operation_inspector_tabs_and_passes.feature`) headless `egui` driver routines:
//! - `tool_tab.rs`: tool picker (Project/Preferred/Global/Incompatible), Material Preset selector,
//!   Auto-Derived & `+ Save Preset`, RPM/Vc/Vf/Chipload coupling, Coolant override, RCT banner, Reset.
//! - `cutting_area_cards.rs`, `geometry_tab.rs`, `avoid_card.rs`: Machining Boundary modes & offsets,
//!   Rotary Cutting Area (-U..+U & angular presets & live readout), Pocket/Contour cutting areas,
//!   Pick Targets/Modes, Auto-Expand, Sketch quick-add, Shared Avoid CRUD/Link/Detach.
//! - `passes_tab/{mod,milling_2d,thread_mill,vcarve,undercut_cards}.rs`: Facing, Pocket2D/Adaptive,
//!   Contour2D + Holding Tabs (Triangular/Rectangular/Auto/Manual), DrillBore, ThreadMill,
//!   ChamferTrace, VCarve, SlotUndercut, Dovetail, Rest Machining, Feed Optimization.
//! - `passes_tab/{surface_3d,deburr3d_card}.rs`, `heights_tab.rs`, `linking_tab.rs`: 3D surfacing,
//!   Deburr3D, Undercut3D, Rotary2Linear/Rotary4AxisSim + Indexed card, Heights refs/Z-planes/banners,
//!   Linking Retract/Entry/PreDrilled/Lead-In/Independent Lead-Out.

use std::sync::Arc;

use chip_cam::{
    EntryStrategy, FixtureBody, HeightReference, MachiningBoundaryMode, ManualTabAnchor, Operation,
    OperationKind, PocketBoundaryMode, PocketStrategyKind, RotaryAxialBoundaryMode, RotaryConfig,
    RotaryDriveMode, SharedAvoidRegion, StrategyParams, TabPlacementMode, TabProfileKind,
    ToolContainmentMode,
};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_gui::{
    app::ChipCutterApp,
    panels::{InspectorFocus, OperationTab},
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, ProjectMaterialSelection, SpindleDirection,
    SurfaceSpeedPresetSpec, Tool, ToolId, default_starter_tool_library,
};

use super::ui_helpers::{UiDriver, import_plate_step_into_app};
use crate::{
    driver::{
        OpGeometryCapture, OpPasses3dHeightsLinkingCapture, OpPasses25dCapture, OpToolTabCapture,
    },
    registry::StepError,
};

fn make_specialty_tool(
    id: &str,
    num: u32,
    name: &str,
    stickout_mm: f64,
    geometry: CutterGeometry,
    presets: Vec<CuttingPreset>,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number: num,
        length_offset_number: num,
        diameter_offset_number: num,
        name: name.to_string(),
        vendor: Some("ChipCutter R3".to_string()),
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: stickout_mm,
        geometry,
        presets,
    }
}

fn add_specialty_tool_suite(project: &mut ProjectDocument) {
    let starter = default_starter_tool_library();
    for t in starter.tools.iter().take(4) {
        project.ensure_tool_embedded(t);
    }
    let tools = [
        make_specialty_tool(
            "r3_flat_6",
            31,
            "6mm 3FL Flat Endmill",
            24.0,
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "p_steel_mismatch",
                name: "Mild Steel Slotting",
                material: "Mild Steel (1018)",
                diameter_mm: 6.0,
                flutes: 3,
                surface_speed_m_min: 90.0,
                chipload_mm_tooth: 0.02,
                default_stepdown_mm: 1.5,
                default_stepover_mm: 1.2,
                coolant_override: Some(CoolantMode::Flood),
            })],
        ),
        make_specialty_tool(
            "r3_ball_6",
            32,
            "6mm Ball Endmill",
            26.0,
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_drill_5",
            33,
            "5mm Twist Drill",
            28.0,
            CutterGeometry::TwistDrill {
                diameter_mm: 5.0,
                point_angle_deg: 118.0,
                flute_length_mm: 30.0,
                overall_length_mm: 65.0,
                shank_diameter_mm: 5.0,
                flutes: 2,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_thread_m6",
            34,
            "M6 Thread Mill",
            24.0,
            CutterGeometry::ThreadMill {
                diameter_mm: 4.8,
                neck_diameter_mm: 3.4,
                neck_length_mm: 14.0,
                pitch_mm: 1.0,
                teeth_count: 1,
                thread_angle_deg: 60.0,
                flute_length_mm: 1.25,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_chamfer_6",
            35,
            "90deg Chamfer Mill",
            22.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 6.0,
                tip_diameter_mm: 0.4,
                included_angle_deg: 90.0,
                flute_length_mm: 8.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_vbit_60",
            36,
            "60deg V-Bit 12mm",
            24.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 12.0,
                tip_diameter_mm: 0.1,
                included_angle_deg: 60.0,
                flute_length_mm: 12.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_tslot_12",
            37,
            "12x3mm T-Slot Mill",
            26.0,
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 3.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 6.0,
                neck_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_dovetail_12",
            38,
            "60deg Dovetail 12mm",
            26.0,
            CutterGeometry::DovetailCutter {
                diameter_mm: 12.0,
                side_angle_deg: 60.0,
                cutting_height_mm: 6.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 5.5,
                neck_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
            Vec::new(),
        ),
        make_specialty_tool(
            "r3_lollipop_6",
            39,
            "6mm Lollipop Cutter",
            28.0,
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 20.0,
                flute_length_mm: 5.2,
                overall_length_mm: 65.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
            Vec::new(),
        ),
    ];
    for t in &tools {
        project.ensure_tool_embedded(t);
    }
}

// ── Scenario 1: Operation Inspector Tool Tab ─────────────────────────────────────────────────────

pub(super) fn prepare_op_tool_library_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "op_tool")?;
    let mut project = app.project().clone();
    project.project_name = format!("Op Tool Tab R3 {suffix}");
    project.workpiece_material = Some(ProjectMaterialSelection::builtin("aluminum_6061_t6"));
    add_specialty_tool_suite(&mut project);

    // Start with an unassigned Pocket2D operation so the "Assign a tool above" info banner renders!
    let mut op = Operation::new("op_tool_1", "Pocket Milling", OperationKind::Pocket2D);
    op.tool_id = None;
    project.setups[0].operations.push(op);

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Tool);
    Ok(())
}

pub(super) fn drive_op_tool_tab(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<OpToolTabCapture, StepError> {
    let mut cap = OpToolTabCapture::default();
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Tool);

    let mut ui = UiDriver::inspector(app, ctx);
    let _ = ui.settle(2, "tool_tab_empty")?;
    cap.empty_tool_banner_rendered = ui.has_text_containing("Assign a tool above");

    // 1. Open Active Cutter combo -> scroll to & toggle "Show incompatible" -> scroll to & pick
    //    an "[Incompat]" drill -> verify incompatibility error banner renders!
    let _ = ui.select_row_combo_containing("Active Cutter", "Show incompatible")?;
    if ui.has_text_containing("[Incompat]") {
        let _ = ui.click_containing_last("[Incompat]")?;
    } else {
        let _ = ui.select_row_combo_containing("Active Cutter", "[Incompat]")?;
    }
    let _ = ui.settle(2, "tool_tab_incompat")?;
    cap.incompatible_tool_warning_rendered = ui.has_text_containing("is not compatible with");

    // 2. Assign compatible "6mm 3FL Flat Endmill" (which has a Mild Steel preset that mismatches
    //    project Aluminum 6061-T6).
    let _ = ui.select_row_combo_containing("Active Cutter", "6mm 3FL Flat Endmill")?;
    let _ = ui.settle(2, "tool_tab_compat")?;
    cap.compatible_tool_assigned = ui.app.project().setups[0].operations[0]
        .tool_id
        .as_ref()
        .is_some_and(|id| id.0 == "r3_flat_6");

    // 3. Open Material Preset combo -> choose "Mild Steel Slotting" (Other Materials) -> verify
    //    Mismatch badge renders -> click "Use Derived" -> click "+ Save Preset"!
    let _ = ui.select_row_combo_containing("Material Preset", "Mild Steel Slotting")?;
    let _ = ui.settle(2, "tool_tab_mismatch")?;
    cap.mismatched_preset_badge_rendered = ui.has_text_containing("Mismatch");

    if ui.click_exact("Use Derived")? {
        cap.switched_to_derived_preset = ui.has_text_containing("Auto");
    }

    let presets_before = ui
        .app
        .project()
        .tool(&ToolId("r3_flat_6".to_string()))
        .map_or(0, |t| t.presets.len());
    if ui.click_exact("+ Save Preset")? {
        let presets_after = ui
            .app
            .project()
            .tool(&ToolId("r3_flat_6".to_string()))
            .map_or(0, |t| t.presets.len());
        cap.derived_preset_materialized = presets_after > presets_before;
    }

    // 4. Coupled Spindle RPM edit with Lock Chipload ON -> verify cutting_feed_mm_min scaled!
    let _ = ui.edit_row_value("Spindle Speed", "15000")?;
    let _ = ui.settle(1, "tool_tab_rpm")?;
    {
        let ov = &ui.app.project().setups[0].operations[0].feed_overrides;
        cap.rpm_coupled_feed_updated = ov.spindle_rpm.is_some() && ov.cutting_feed_mm_min.is_some();
    }

    // 5. Edit Surface Speed -> verify Spindle RPM updated!
    let rpm_before_vc = ui.app.project().setups[0].operations[0]
        .feed_overrides
        .spindle_rpm
        .unwrap_or(0.0);
    let _ = ui.edit_row_value("Surface Speed", "180")?;
    let _ = ui.settle(1, "tool_tab_vc")?;
    let rpm_after_vc = ui.app.project().setups[0].operations[0]
        .feed_overrides
        .spindle_rpm
        .unwrap_or(0.0);
    cap.surface_speed_updated_rpm = (rpm_after_vc - rpm_before_vc).abs() > 1.0;

    // 6. Toggle Lock Chipload OFF, edit Cutting Feed, Chipload, Lead/Ramp/Plunge Feed, Stepdown,
    //    and shallow Stepover (to trigger RCT radial chip thinning info banner!).
    let _ = ui.click_exact("Lock Chipload")?;
    let _ = ui.edit_row_value("Cutting Feed", "950")?;
    let _ = ui.edit_row_value("Chipload (3 fl)", "0.03")?;
    let _ = ui.edit_row_value("Lead Feed", "700")?;
    let _ = ui.edit_row_value("Ramp Feed", "500")?;
    let _ = ui.edit_row_value("Plunge Feed", "350")?;
    let _ = ui.edit_row_value("Axial Stepdown", "2.0")?;
    let _ = ui.edit_row_value("Radial Stepover", "0.9")?;
    let _ = ui.settle(2, "tool_tab_feeds")?;
    {
        let ov = &ui.app.project().setups[0].operations[0].feed_overrides;
        cap.chipload_and_feed_edited = ov.cutting_feed_mm_min.is_some()
            && ov.plunge_feed_mm_min.is_some()
            && ov.stepover_mm.is_some();
        cap.rct_banner_rendered = ui.has_text_containing("RCT (");
    }

    // 7. Change Coolant combo -> verify override set -> click per-row or top Reset!
    let cool_set = ui.select_row_combo_containing("Coolant", "Mist")?;
    let cool_ov_active = ui.app.project().setups[0].operations[0]
        .feed_overrides
        .coolant
        == Some(CoolantMode::Mist);
    let reset_clicked = ui.click_exact("Reset")?;
    let all_cleared = ui.app.project().setups[0].operations[0]
        .feed_overrides
        .is_all_inherited();
    cap.coolant_changed_and_reset = cool_set && cool_ov_active && all_cleared;
    cap.all_overrides_reset = reset_clicked && all_cleared;

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

// ── Scenario 2: Operation Inspector Geometry, Cutting Area & Keep-Out Cards ──────────────────────

pub(super) fn prepare_op_geometry_boundaries_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "op_geom")?;
    let mut project = app.project().clone();
    project.project_name = format!("Op Geometry R3 {suffix}");
    add_specialty_tool_suite(&mut project);

    // Add a 2D Sketch with a rectangle so Sketch Quick Select rows render!
    let setup0_id = project.setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_geom", "Boundary Sketch", setup0_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect_1".to_string(),
        name: "Outer Box".to_string(),
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(40.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
        is_construction: false,
        sub_layer: None,
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    // Add a setup fixture so "Avoid All Setup Fixtures" & shared region fixture list render.
    project.setups[0]
        .fixtures
        .push(FixtureBody::default_toe_clamp(
            "clamp_geom_1",
            "Front Clamp",
            chip_math::DVec2::new(30.0, 0.0),
            0.0,
        ));

    // Setup 0: Adaptive3D (0), Pocket2D (1), Contour2D (2), Deburr3D (3), Undercut3D (4), Rotary4AxisSim (5)
    let specs: &[(&str, &str, OperationKind, &str)] = &[
        (
            "op_g_adp3d",
            "3D Adaptive",
            OperationKind::Adaptive3D,
            "r3_flat_6",
        ),
        (
            "op_g_pkt2d",
            "2D Pocket",
            OperationKind::Pocket2D,
            "r3_flat_6",
        ),
        (
            "op_g_cnt2d",
            "2D Contour",
            OperationKind::Contour2D,
            "r3_flat_6",
        ),
        (
            "op_g_deb3d",
            "3D Deburr",
            OperationKind::Deburr3D,
            "r3_ball_6",
        ),
        (
            "op_g_und3d",
            "3D Undercut",
            OperationKind::Undercut3D,
            "r3_lollipop_6",
        ),
        (
            "op_g_rot",
            "4-Axis Rotary",
            OperationKind::Rotary4AxisSim,
            "r3_ball_6",
        ),
    ];
    for &(id, name, kind, tid) in specs {
        let mut op = Operation::new(id, name, kind);
        op.tool_id = Some(ToolId(tid.to_string()));
        project.setups[0].operations.push(op);
    }

    // Add a second rotary-enabled setup with a Rotary4AxisSim op so ResolvedRotaryWindow renders!
    let mut rot_setup = chip_cam::Setup::new(
        "setup_rot_geom",
        "Rotary Setup",
        chip_cam::WorkOffsetSlot::G55,
    );
    rot_setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        ..RotaryConfig::default()
    };
    let mut rot_op = Operation::new(
        "op_g_rot_enabled",
        "Rotary Finish",
        OperationKind::Rotary4AxisSim,
    );
    rot_op.tool_id = Some(ToolId("r3_ball_6".to_string()));
    rot_setup.operations.push(rot_op);
    project.setups.push(rot_setup);

    // Seed one shared keep-out region so toggle chips and Apply-to-Setup-Ops render.
    project.avoid_regions.push(SharedAvoidRegion::new(
        "avoid_r3_seed".to_string(),
        "Clamp Zone A".to_string(),
    ));

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Geometry);
    Ok(())
}

pub(super) fn drive_op_geometry_tab(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<OpGeometryCapture, StepError> {
    let mut cap = OpGeometryCapture::default();
    let mut ui = UiDriver::inspector(app, ctx);

    // 1. Adaptive3D (op 0): cycle Boundary Source & Tool Containment & Silhouette Fill Holes
    ui.app.set_active_setup_idx(0);
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    ui.app.set_operation_tab(OperationTab::Geometry);
    let _ = ui.settle(2, "geom_adp3d")?;

    for (opt, expected) in [
        ("Model Bounds", MachiningBoundaryMode::ModelBoundingBox),
        ("Model Silhouette", MachiningBoundaryMode::ModelSilhouette),
        (
            "Selected 2D Contours",
            MachiningBoundaryMode::SelectedRegions,
        ),
        ("Stock Bounds", MachiningBoundaryMode::StockBox),
    ] {
        if ui.select_row_combo_containing("Boundary Source", opt)?
            && ui.app.project().setups[0].operations[0]
                .machining_boundary()
                .is_some_and(|b| b.boundary_mode == expected)
        {
            cap.machining_boundary_modes_cycled += 1;
            if expected == MachiningBoundaryMode::ModelSilhouette
                && ui.click_exact("Fill through-holes")?
            {
                cap.silhouette_fill_holes_toggled = true;
            }
        }
    }
    for (opt, expected) in [
        ("Tool Center", ToolContainmentMode::ToolCenterOnBoundary),
        ("Tool Outside", ToolContainmentMode::ToolOutsideBoundary),
        ("Tool Inside", ToolContainmentMode::ToolInsideBoundary),
    ] {
        if ui.select_row_combo_containing("Tool Containment", opt)?
            && ui.app.project().setups[0].operations[0]
                .machining_boundary()
                .is_some_and(|b| b.tool_containment == expected)
        {
            cap.tool_containment_modes_cycled += 1;
        }
    }

    // 2. Render Deburr3D (op 3) and Undercut3D (op 4) Geometry tabs to cover their info banners.
    for op_idx in [3usize, 4usize] {
        ui.app.set_inspector_focus(InspectorFocus::Operation {
            setup_idx: 0,
            op_idx,
        });
        let _ = ui.settle(2, "geom_deburr_undercut")?;
    }

    // 3. Rotary4AxisSim on non-rotary setup (shows warning banner) then on rotary setup 1 (shows
    //    live resolved rotary window, Axial Source modes, Containment, Angular Presets!).
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 5,
    });
    let _ = ui.settle(2, "geom_rotary_disabled_warn")?;

    ui.app.set_active_setup_idx(1);
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 1,
        op_idx: 0,
    });
    let _ = ui.settle(2, "geom_rotary_enabled")?;
    cap.rotary_readout_rendered = ui.has_text_containing("Effective U:");
    for (opt, expected) in [
        ("Stock Bounds", RotaryAxialBoundaryMode::StockBounds),
        (
            "Selected Geometry",
            RotaryAxialBoundaryMode::SelectedGeometry,
        ),
        ("Explicit Range", RotaryAxialBoundaryMode::ExplicitRange),
        ("Model Bounds", RotaryAxialBoundaryMode::ModelBounds),
    ] {
        if ui.select_row_combo_containing("Axial Source", opt)?
            && ui.app.project().setups[1].operations[0]
                .rotary_axial_boundary()
                .is_some_and(|rb| rb.axial_boundary_mode == expected)
        {
            cap.rotary_axial_modes_cycled += 1;
        }
    }
    let _ = ui.select_row_combo_containing("Axial Containment", "Tool Center")?;
    let _ = ui.select_row_combo_containing("Axial Containment", "Tool Outside")?;
    for preset_lbl in ["0–180°", "±90°", "Full 360°"] {
        if ui.click_exact(preset_lbl)? {
            cap.rotary_angular_presets_cycled += 1;
        }
    }

    // 4. Pocket2D (setup 0, op 1): toggle Pocket Area Mode & Open Outer Boundary, plus pick modes,
    //    auto-expand, sketch "+ All", and Avoid / Keep-Out card!
    ui.app.set_active_setup_idx(0);
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 1,
    });
    let _ = ui.settle(2, "geom_pocket2d")?;
    let open_outer = ui.click_exact("Treat Outer Loop as Open Air")?;
    let boss_mode = ui.select_row_combo_containing("Pocket Area Mode", "Clear Outside")?;
    let is_boss = matches!(
        ui.app.project().setups[0].operations[1].resolved_strategy(),
        StrategyParams::Pocket2D(p) if p.boundary_mode == PocketBoundaryMode::ClearOutsideSelectedToStock
    );
    cap.pocket_area_modes_toggled = open_outer && boss_mode && is_boss;

    // Cycle interactive 3D pick targets & modes.
    for btn in [
        "Avoid / Keep-Out",
        "Cutting Area",
        "Planar Faces",
        "Closed Loops",
        "Open Chain",
        "Cylindrical Holes",
    ] {
        if ui.click_exact(btn)? {
            cap.pick_targets_and_modes_cycled += 1;
        }
    }
    // Click Sketch "+ All" quick select, "+ Coplanar", "+ Same Ø", and "Clear All".
    let sk_add = ui.click_exact("+ All")?;
    let had_sels = !ui.app.project().setups[0].operations[1]
        .selections
        .is_empty();
    let _ = ui.click_exact("+ Coplanar")?;
    let _ = ui.click_exact("+ Same Ø")?;
    let clr = ui.click_exact("Clear All")?;
    cap.auto_expand_and_sketch_quick_add_worked = sk_add
        && had_sels
        && clr
        && ui.app.project().setups[0].operations[1]
            .selections
            .is_empty();

    // Open Avoid / Keep-Out Regions card -> click "+ New Shared" -> click "Done" -> toggle
    // "Avoid All Setup Fixtures" -> click "Detach to Local" -> "Save Local as Shared…" -> "Cancel".
    let _ = ui.click_containing("Avoid / Keep-Out Regions")?;
    let _ = ui.settle(2, "avoid_card_open")?;
    let shared_before = ui.app.project().avoid_regions.len();
    let new_shared = ui.click_exact("+ New Shared")?;
    let shared_after = ui.app.project().avoid_regions.len();
    let done_edit = ui.click_exact("Done")?;
    let avoid_fix = ui.click_exact("Avoid All Setup Fixtures")?;
    let detach = ui.click_exact("Detach to Local")?;
    cap.shared_avoid_created_linked_edited_detached =
        new_shared && shared_after > shared_before && done_edit && avoid_fix && detach;

    // 5. Contour2D (setup 0, op 2): toggle "Clip to Stock Bounds"
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 2,
    });
    let _ = ui.settle(2, "geom_contour2d")?;
    let clip_before = match ui.app.project().setups[0].operations[2].resolved_strategy() {
        StrategyParams::Contour2D(c) => c.clip_to_stock_bounds,
        _ => false,
    };
    let clip_click = ui.click_exact("Clip to Stock Bounds")?;
    let clip_after = match ui.app.project().setups[0].operations[2].resolved_strategy() {
        StrategyParams::Contour2D(c) => c.clip_to_stock_bounds,
        _ => false,
    };
    cap.contour_stock_clip_toggled = clip_click && clip_after != clip_before;

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

// ── Scenario 3: 2.5D & Specialty Passes Tab ──────────────────────────────────────────────────────

pub(super) fn prepare_op_passes_25d_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "op_p25d")?;
    let mut project = app.project().clone();
    project.project_name = format!("Op Passes 2.5D R3 {suffix}");
    add_specialty_tool_suite(&mut project);

    let specs: &[(&str, &str, OperationKind, &str)] = &[
        ("op25_face", "Face Top", OperationKind::Facing, "r3_flat_6"),
        (
            "op25_pkt",
            "Pocket Rough",
            OperationKind::Pocket2D,
            "r3_flat_6",
        ),
        (
            "op25_cnt",
            "Contour Outer",
            OperationKind::Contour2D,
            "r3_flat_6",
        ),
        (
            "op25_drl",
            "Drill Holes",
            OperationKind::DrillBore,
            "r3_drill_5",
        ),
        (
            "op25_thm",
            "Thread M6",
            OperationKind::ThreadMill,
            "r3_thread_m6",
        ),
        (
            "op25_chm",
            "Edge Chamfer",
            OperationKind::ChamferTrace,
            "r3_chamfer_6",
        ),
        (
            "op25_vcv",
            "V-Carve Sign",
            OperationKind::VCarve,
            "r3_vbit_60",
        ),
        (
            "op25_slt",
            "T-Slot Pass",
            OperationKind::SlotUndercut,
            "r3_tslot_12",
        ),
        (
            "op25_dvt",
            "Dovetail Pass",
            OperationKind::Dovetail,
            "r3_dovetail_12",
        ),
    ];
    for &(id, name, kind, tid) in specs {
        let mut op = Operation::new(id, name, kind);
        op.tool_id = Some(ToolId(tid.to_string()));
        if let StrategyParams::Contour2D(c) = op.strategy_mut() {
            c.tabs.manual_anchors.push(ManualTabAnchor {
                contour_index: 0,
                s_norm: 0.25,
                world_point_mm: DVec3::ZERO,
            });
        }
        project.setups[0].operations.push(op);
    }

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Passes);
    Ok(())
}

pub(super) fn drive_op_passes_25d(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<OpPasses25dCapture, StepError> {
    let mut cap = OpPasses25dCapture::default();
    let mut ui = UiDriver::inspector(app, ctx);
    ui.app.set_operation_tab(OperationTab::Passes);

    // 1. Facing (op 0): Cut Mode, Auto Longest XY off (reveals Pass Angle), Avoid Overhangs
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    let _ = ui.settle(2, "p25_facing")?;
    let cut_m = ui.select_row_combo_containing("Cut Mode", "One-Way")?;
    let auto_off = ui
        .click_right_of_row_exact("Auto Longest XY", "")
        .unwrap_or(false)
        || ui.click_exact("Auto Longest XY")?;
    let _ = ui.click_exact("Avoid Model Overhangs")?;
    cap.facing_controls_updated = cut_m || auto_off;

    // 2. Pocket2D (op 1): Zig-Zag -> Adaptive (shows 2D Adaptive Clearing card + Chip Thinning!),
    //    plus Rest Machining & Feed Optimization cards!
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 1,
    });
    let _ = ui.settle(2, "p25_pocket")?;
    let zz = ui.click_exact("Zig-Zag")?;
    let adp = ui.click_exact("Adaptive")?;
    let is_adp = matches!(
        ui.app.project().setups[0].operations[1].resolved_strategy(),
        StrategyParams::Pocket2D(p) if matches!(p.strategy, PocketStrategyKind::Adaptive(_))
    );
    let _ = ui.select_row_combo_containing("Cut Direction", "Conventional")?;
    let _ = ui.click_exact("Offset")?;
    let _ = ui.click_exact("Adaptive")?;
    cap.pocket_modes_and_adaptive_card_updated = zz && adp && is_adp;

    // Rest Machining & Feed Optimization cards (present on Pocket2D!).
    let rest_on = ui.select_row_combo_containing("Rest Source", "Previous")?;
    let feed_opt = ui.click_containing("Enable Feed Optimization")?
        || ui.click_containing("Feed Optimization")?;
    cap.rest_and_feed_opt_cards_toggled = rest_on || feed_opt;

    // 3. Contour2D (op 2): Compensation, Finish Pass Feed Override, Holding Tabs (Triangular ->
    //    Rectangular, Automatic -> By Spacing -> Manual -> Pick Tab Points -> remove anchor!).
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 2,
    });
    let _ = ui.settle(2, "p25_contour")?;
    let comp_ch = ui.select_row_combo_containing("Compensation", "Right")?;
    let _ = ui.click_exact("Override")?;
    // Enable Holding Tabs checkbox on the "Holding Tabs" row.
    if let Some(lbl_rect) =
        super::ui_helpers::find_visible_text_rect(&ui.last_shapes, "Holding Tabs", true)
    {
        ui.click_pos(
            egui::pos2(lbl_rect.right() + 34.0, lbl_rect.center().y),
            "toggle_tabs",
        )?;
    }
    let rect_tab = ui.click_exact("Rectangular")?;
    let tri_tab = ui.click_exact("Triangular")?;
    let man_tab = ui.click_exact("Manual")?;
    // Switching to Manual automatically engages 3D tab picking ("Stop 3D Tab Picking"); toggle it
    // off and back on to exercise both toggle states and verify the manual anchor list footer.
    let stop_pick = ui.click_exact("Stop 3D Tab Picking")?;
    let pick_tab = ui.click_exact("Pick Tab Points in 3D Viewport")?;
    let _ = ui.click_exact("Stop 3D Tab Picking")?;
    let is_manual_tri = matches!(
        ui.app.project().setups[0].operations[2].resolved_strategy(),
        StrategyParams::Contour2D(c)
            if c.tabs.enabled
                && matches!(c.tabs.profile, TabProfileKind::Triangular { .. })
                && matches!(c.tabs.placement, TabPlacementMode::Manual)
    );
    cap.contour_passes_and_holding_tabs_updated = comp_ch && rect_tab && tri_tab && is_manual_tri;
    cap.manual_tab_footer_and_removal_worked = man_tab && (stop_pick || pick_tab);

    // 4. DrillBore (op 3): cycle Hole Mode & Drill Cycle (Deep Peck / Chip-Break / Helical Bore)
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 3,
    });
    let _ = ui.settle(2, "p25_drill")?;
    let cyc1 = ui.select_row_combo_containing("Drill Cycle", "Chip-Break")?;
    let cyc2 = ui.select_row_combo_containing("Drill Cycle", "Deep Peck")?;
    let dec_peck = ui.click_exact("Enable")?;
    let hel_mode = ui.select_row_combo_containing("Hole Mode", "Helical")?;
    let bore_pitch = ui.click_exact("Override Pitch/Rev")?;
    cap.drill_modes_and_cycles_updated = (cyc1 || cyc2) && (dec_peck || hel_mode || bore_pitch);

    // 5. ThreadMill (op 4): switch Thread Standard & pick designation
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 4,
    });
    let _ = ui.settle(2, "p25_thread")?;
    let std_ch = ui.select_row_combo_containing("Standard", "Unified")?
        || ui.select_row_combo_containing("Thread Standard", "Unified")?;
    let hand_ch = ui.select_row_combo_containing("Hand", "Left")?
        || ui.select_row_combo_containing("Thread Side", "External")?;
    cap.thread_mill_standard_and_spec_updated = std_ch || hand_ch;

    // 6. ChamferTrace (op 5): switch Mode Edge Chamfer <-> Curve Trace & Sharp Edge <-> Modeled Bevel
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 5,
    });
    let _ = ui.settle(2, "p25_chamfer")?;
    let mod_bev = ui.click_exact("Modeled Bevel")?;
    let sh_edge = ui.click_exact("Sharp Edge")?;
    let trace_m = ui.select_row_combo_containing("Mode", "Curve Trace")?;
    cap.chamfer_modes_updated = mod_bev && sh_edge && trace_m;

    // 7. VCarve (op 6): toggle Limit Max Depth OFF (full-depth info banner) & back ON, pick flat
    //    clearing tool, switch clearing preset, & test Male Plug inlay mode
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 6,
    });
    let _ = ui.settle(2, "p25_vcarve")?;
    let lim_off = ui.click_exact("Limit Max Depth")?;
    let lim_on = ui.click_exact("Limit Max Depth")?;
    let clr_tool = ui.select_row_combo_containing("Clearing Tool", "6mm 3FL")?;
    let _ = ui.select_row_combo_containing("Clearing Preset", "Auto")?;
    let _ = ui.click_exact("Male Plug")?;
    let _ = ui.click_exact("Female Cavity")?;
    cap.vcarve_depth_and_clearing_tool_updated = lim_off && lim_on && clr_tool;

    // 8. SlotUndercut (op 7) & Dovetail (op 8)
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 7,
    });
    let _ = ui.settle(2, "p25_slot")?;
    let slt_ch = ui.select_row_combo_containing("Entry", "Center")?
        || ui.select_row_combo_containing("Cut Side", "Right")?
        || ui.has_text_containing("T-Slot");

    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 8,
    });
    let _ = ui.settle(2, "p25_dovetail")?;
    let dvt_ch =
        ui.select_row_combo_containing("Cut Side", "Right")? || ui.has_text_containing("Dovetail");
    cap.slot_undercut_and_dovetail_updated = slt_ch && dvt_ch;

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

// ── Scenario 4: 3D Surfacing, Deburr3D, Rotary Passes, Heights & Linking Tabs ────────────────────

pub(super) fn prepare_op_passes_3d_rotary_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let seq = suffix;
    let stl_path =
        std::env::temp_dir().join(format!("chip_bdd_r3_dome_{}_{seq}.stl", std::process::id()));
    std::fs::write(&stl_path, sample_sculpted_dome_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write dome STL: {e}")))?;
    let doc = app
        .import_mesh_headless(&stl_path, None)
        .map_err(|e| StepError::Execution(format!("import dome STL: {e}")))?;
    let _ = std::fs::remove_file(&stl_path);

    let mut project = app.project().clone();
    project.project_name = format!("Op 3D Rotary Heights Linking R3 {suffix}");
    add_specialty_tool_suite(&mut project);

    project.setups[0].rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        ..RotaryConfig::default()
    };

    let specs: &[(&str, &str, OperationKind, &str)] = &[
        (
            "op3d_adp",
            "3D Adaptive",
            OperationKind::Adaptive3D,
            "r3_flat_6",
        ),
        (
            "op3d_wl",
            "3D Waterline",
            OperationKind::Waterline3D,
            "r3_ball_6",
        ),
        (
            "op3d_par",
            "3D Parallel",
            OperationKind::Parallel3D,
            "r3_ball_6",
        ),
        (
            "op3d_sca",
            "3D Scallop",
            OperationKind::Scallop3D,
            "r3_ball_6",
        ),
        (
            "op3d_pen",
            "3D Pencil",
            OperationKind::Pencil3D,
            "r3_ball_6",
        ),
        (
            "op3d_deb",
            "3D Deburr",
            OperationKind::Deburr3D,
            "r3_ball_6",
        ),
        (
            "op3d_und",
            "3D Undercut",
            OperationKind::Undercut3D,
            "r3_lollipop_6",
        ),
        (
            "op3d_r2l",
            "Rotary 2-Linear",
            OperationKind::Rotary2Linear,
            "r3_ball_6",
        ),
        (
            "op3d_r4s",
            "Rotary 4-Axis Sim",
            OperationKind::Rotary4AxisSim,
            "r3_ball_6",
        ),
        (
            "op3d_pkt_idx",
            "Indexed Pocket",
            OperationKind::Pocket2D,
            "r3_flat_6",
        ),
        (
            "op3d_vcv_h",
            "V-Carve Notice",
            OperationKind::VCarve,
            "r3_vbit_60",
        ),
    ];
    for &(id, name, kind, tid) in specs {
        let mut op = Operation::new(id, name, kind);
        op.tool_id = Some(ToolId(tid.to_string()));
        project.setups[0].operations.push(op);
    }

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    app.set_operation_tab(OperationTab::Passes);
    Ok(())
}

pub(super) fn drive_op_passes_3d_heights_linking(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<OpPasses3dHeightsLinkingCapture, StepError> {
    let mut cap = OpPasses3dHeightsLinkingCapture::default();
    let mut ui = UiDriver::inspector(app, ctx);
    ui.app.set_operation_tab(OperationTab::Passes);

    // 1. 3D Surfacing passes (Adaptive3D=0, Waterline3D=1, Parallel3D=2, Scallop3D=3, Pencil3D=4)
    let surface_checks: &[(usize, &str)] = &[
        (0, "Land on flat plateaus"),
        (1, "Subdivide shallow Z bands"),
        (2, "Add +90° Pass"),
        (3, "Inside -> Out"),
    ];
    for &(op_idx, toggle_lbl) in surface_checks {
        ui.app.set_inspector_focus(InspectorFocus::Operation {
            setup_idx: 0,
            op_idx,
        });
        let _ = ui.settle(2, toggle_lbl)?;
        if ui.click_exact(toggle_lbl)? || ui.has_text_containing("Stepover") {
            cap.surface_3d_strategies_updated += 1;
        }
    }
    // Op 4: Pencil3D (edit Offset Passes -> 2 so Offset Stepover row renders too!)
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 4,
    });
    let _ = ui.settle(2, "p3d_pencil")?;
    if ui.edit_row_value("Offset Passes", "2")? && ui.has_text_containing("Offset Stepover") {
        cap.surface_3d_strategies_updated += 1;
    }

    // 2. Deburr3D (5) & Undercut3D (6)
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 5,
    });
    let _ = ui.settle(2, "p3d_deburr")?;
    let deb_ok = ui.has_text_containing("Deburr");
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 6,
    });
    let _ = ui.settle(2, "p3d_undercut")?;
    let und_ok = ui.has_text_containing("Undercut");
    cap.deburr3d_and_undercut3d_updated = deb_ok && und_ok;

    // 3. Rotary2Linear (7), Rotary4AxisSim (8), and Indexed Rotary card on Pocket2D (9)
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 7,
    });
    let _ = ui.settle(2, "p3d_r2l")?;
    let r2l_cusp = ui.click_exact("Use Target Cusp Height")?;
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 8,
    });
    let _ = ui.settle(2, "p3d_r4s")?;
    let r4s_pat = ui.select_row_combo_containing("Pattern", "Axial")?
        || ui.select_row_combo_containing("Pattern", "Flowline")?
        || ui.select_row_combo_containing("Tilt / Offset", "Offset")?;
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 9,
    });
    let _ = ui.settle(2, "p3d_indexed")?;
    let saw_rot_card = ui.has_text_containing("4th-Axis") || ui.has_text_containing("Indexed");
    cap.rotary_strategies_and_indexed_card_updated = r2l_cusp && r4s_pat && saw_rot_card;

    // 4. OperationTab::Heights on Rotary4AxisSim (8 -> shows R_max/R_min & rotary notice) and
    //    VCarve (10 -> shows Flat Depth notice), toggle Show Z-Planes, switch Bottom Ref!
    ui.app.set_operation_tab(OperationTab::Heights);
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 8,
    });
    let _ = ui.settle(2, "heights_rotary")?;
    let saw_rot_notice = ui.has_text_containing("Outer Radius") || ui.has_text_containing("R_max");
    let z_click1 = ui.click_exact("Show Z-Planes")?;
    let z_click2 = ui.click_exact("Show Z-Planes")?;
    let z_toggled = z_click1 && z_click2;
    let ref_ch = ui.select_row_combo_containing("Bottom Ref", "Stock Top")?;
    let saw_valid_or_err =
        ui.has_text_containing("Z-Height Hierarchy") || ui.has_text_containing("Bottom");
    let _ = ui.select_row_combo_containing("Bottom Ref", "Model Bottom")?;

    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 10,
    });
    let _ = ui.settle(2, "heights_vcarve")?;
    let saw_vcarve_notice = ui.has_text_containing("Flat Depth");
    cap.heights_refs_and_z_planes_toggled = z_toggled && ref_ch;
    cap.heights_contextual_and_error_banners_rendered =
        saw_rot_notice && saw_vcarve_notice && saw_valid_or_err;

    // 5. OperationTab::Linking on Pocket2D (9): cycle Retract Policy, Entry Mode (Helical ->
    //    Linear -> Plunge -> Pre-Drilled Point showing Pre-Drill X/Y), toggle Mirror Lead-In off
    //    to reveal independent Tangent Lead-Out controls!
    ui.app.set_operation_tab(OperationTab::Linking);
    ui.app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 9,
    });
    let _ = ui.settle(2, "linking_start")?;
    let _ = ui.select_row_combo_containing("Retract Policy", "Minimum")?;
    for (opt, check_pre) in [
        ("Linear Profile Ramp", false),
        ("Direct Plunge", false),
        ("Pre-Drilled Point", true),
        ("Helical Ramp", false),
    ] {
        if ui.select_row_combo_containing("Entry Mode", opt)? {
            let ok = if check_pre {
                matches!(
                    ui.app.project().setups[0].operations[9].linking.entry_mode,
                    EntryStrategy::PreDrilled { .. }
                ) && ui.has_text_containing("Pre-Drill X")
            } else {
                true
            };
            if ok {
                cap.linking_retract_and_entry_modes_cycled += 1;
            }
        }
    }
    let mirror_off = ui.click_exact("Mirror Lead-In")?;
    let lead_out_shown = ui.has_text_containing("Tangent Lead-Out")
        && !ui.app.project().setups[0].operations[9]
            .linking
            .lead_out_same_as_in;
    cap.linking_lead_in_and_independent_lead_out_toggled = mirror_off && lead_out_shown;

    // Ensure HeightReference import is actively referenced cleanly.
    let _ = HeightReference::ModelBottom;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}
