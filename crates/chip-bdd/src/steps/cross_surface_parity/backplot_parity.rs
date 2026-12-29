//! G-code header round-trip & standalone backplot parity BDD steps.

use std::collections::BTreeMap;

use chip_cam::{
    BoxAnchor27, Deburr3DParams, DovetailMode, DovetailParams, FixedBoxXyAlign, FixedBoxZAlign,
    FixtureBody, FixtureKind, FixturePlatePin, FixturePlatePreset, GeometrySelectionItem,
    GridCoord, HeightReference, HeightSpec, Operation, OperationKind, PinWcsZDatum, Pocket2DParams,
    SlotUndercutMode, SlotUndercutParams, StockAxis, StockConfig, StrategyParams,
    ThreadCutDirection, ThreadFormKind, ThreadHandedness, ThreadMillParams, UndercutEntryMode,
    WcsOriginMode,
};
use chip_cl::header_schema::HEADER_KEY_WCS_ZERO;
use chip_math::{DVec2, DisplayUnit, MM_PER_INCH, ParamLength};
use chip_post::{PostOutputFile, PostUnits, clone_post_profile, resolve_post_profile};
use chip_project::BackplotStockSpec;
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    builders::geometry::{open_polyline, rect_ccw_polyline},
    driver::{BackplotRunObservation, DriverBackplotRequest},
    registry::StepError,
    steps::params::SpecialtyCutterKind,
    template::StepArgs,
    world::BddWorld,
};

use super::{attach_plate_project, attach_pure_2d_project, make_flat_tool_with_preset};

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 2: Canonical G-Code Structured Header Schema & Lossless Backplot Round-Trips
// ════════════════════════════════════════════════════════════════════════════════════════════════

pub(super) fn given_3axis_setup_with_specialty_cutter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cutter: SpecialtyCutterKind = args.param("cutter")?;
    let dia = args.var_num("dia")?;
    if matches!(cutter, SpecialtyCutterKind::LollipopCutter) {
        let _ = attach_plate_project(world, "P50 Header Roundtrip")?;
    } else {
        attach_pure_2d_project(world, "P50 Header Roundtrip");
    }

    let kind = cutter.to_cutter_kind();
    let geometry = CutterGeometry::default_for_kind(kind, dia);
    let stickout = geometry.default_stickout_length_mm();
    let mut tool = Tool {
        id: ToolId("p50_spec_tool".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("T1 {:.2}mm {}", dia, kind.label()),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: stickout,
        geometry,
        presets: Vec::new(),
    };
    let preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "p50_spec_al",
        name: "Aluminum",
        material: "Aluminum 6061",
        diameter_mm: dia,
        flutes: 3,
        surface_speed_m_min: 120.0,
        chipload_mm_tooth: 0.02,
        default_stepdown_mm: 1.5,
        default_stepover_mm: dia * 0.35,
        coolant_override: Some(CoolantMode::Flood),
    });
    tool.presets.push(preset);

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);
    let setup = &mut project.setups[active_setup_idx];
    setup.stock = match cutter {
        SpecialtyCutterKind::ThreadMill => StockConfig::FixedCylinder {
            axis: StockAxis::Z,
            diameter: ParamLength::from_mm(dia + 8.0),
            length: ParamLength::from_mm(20.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        },
        SpecialtyCutterKind::SlotMill | SpecialtyCutterKind::DovetailCutter => {
            StockConfig::FixedBox {
                width_x: ParamLength::from_mm(40.0),
                depth_y: ParamLength::from_mm(40.0),
                height_z: ParamLength::from_mm(20.0),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::CenterZ,
            }
        }
        SpecialtyCutterKind::LollipopCutter => StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        },
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    drop(project);
    world.cross_surface_parity.specialty_cutter = Some(cutter);
    world.record_observation("specialty_cutter_kind", kind.label());
    world.record_observation("specialty_cutter_dia_mm", format!("{dia:.4}"));
    Ok(())
}

pub(super) fn given_compatible_specialty_op_generated(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cutter = world
        .cross_surface_parity
        .specialty_cutter
        .ok_or_else(|| StepError::MissingState("p50.specialty_cutter".to_string()))?;

    {
        let active_setup_idx = world.active_setup_idx;
        let mut project = world.edit_project_doc()?;
        let tool = project
            .tool(&ToolId("p50_spec_tool".to_string()))
            .cloned()
            .ok_or_else(|| StepError::MissingState("p50_spec_tool".to_string()))?;
        let dia = tool.geometry.cutting_diameter_mm();
        let setup_id = project.setups[active_setup_idx].id.clone();

        let op = match cutter {
            SpecialtyCutterKind::ThreadMill => {
                let mut sk = SketchLayer::new("sk_p50_tm", "Thread Boss", setup_id.clone());
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk.entities.push(SketchEntityEntry {
                    id: "ent_tm_circle".to_string(),
                    name: "Boss Circle".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(dia + 8.0),
                    ),
                });
                sk.rebuild_regions(None);
                let reg_id = sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
                    StepError::Execution("thread mill sketch region missing".into())
                })?;
                project.sketches.push(sk);

                let pitch = match tool.geometry {
                    CutterGeometry::ThreadMill { pitch_mm, .. } => pitch_mm,
                    _ => 1.5,
                };
                let mut op =
                    Operation::new("op_p50_tm", "Thread Mill Pass", OperationKind::ThreadMill);
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.selections = vec![GeometrySelectionItem::SketchRegion {
                    sketch_id: "sk_p50_tm".to_string(),
                    region_id: reg_id,
                }];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(pitch * 3.0));
                op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
                    form: ThreadFormKind::ExternalBoss,
                    handedness: ThreadHandedness::RightHand,
                    cut_direction: ThreadCutDirection::Climb,
                    major_diameter: ParamLength::from_mm(dia + 8.0),
                    pitch: ParamLength::from_mm(pitch),
                    ..ThreadMillParams::default()
                }));
                op
            }
            SpecialtyCutterKind::LollipopCutter => {
                let mut op = Operation::new(
                    "op_p50_lolli",
                    "3D Deburr Lollipop",
                    OperationKind::Deburr3D,
                );
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams::default()));
                op
            }
            SpecialtyCutterKind::SlotMill => {
                let (neck_d, cut_h) = match tool.geometry {
                    CutterGeometry::SlotMill {
                        neck_diameter_mm,
                        cutting_thickness_mm,
                        ..
                    } => (neck_diameter_mm, cutting_thickness_mm),
                    _ => (dia * 0.5, 2.0),
                };
                let throat_w = (neck_d + 3.0).max(5.0);
                let bottom_z = -(cut_h + 4.0);

                // Pre-clear the central throat channel with T2 flat endmill so CLI pre-post
                // stock verification confirms zero neck rubs while T1 remains the SlotMill.
                let clear_dia = (throat_w * 0.45).clamp(2.0, 4.0);
                let clear_tool = make_flat_tool_with_preset("p50_throat_clear", 2, clear_dia, 28.0);
                project.ensure_tool_embedded(&clear_tool);

                let mut sk_clr =
                    SketchLayer::new("sk_p50_slot_clr", "Throat Channel", setup_id.clone());
                sk_clr.anchor = SketchAnchor::SetupXy {
                    setup_id: setup_id.clone(),
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk_clr.entities.push(SketchEntityEntry {
                    id: "ent_slot_clr".to_string(),
                    name: "Throat Rect".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(rect_ccw_polyline(
                        -26.0,
                        -0.5 * throat_w,
                        26.0,
                        0.5 * throat_w,
                    )),
                });
                sk_clr.rebuild_regions(None);
                let clr_reg = sk_clr
                    .regions
                    .first()
                    .map(|r| r.id.clone())
                    .ok_or_else(|| StepError::Execution("slot throat region missing".into()))?;
                project.sketches.push(sk_clr);

                let mut clr_op =
                    Operation::new("op_p50_slot_clr", "Clear Throat", OperationKind::Pocket2D);
                clr_op.tool_id = Some(clear_tool.id);
                clr_op.preset_id = Some("p50_al".to_string());
                clr_op.selections = vec![GeometrySelectionItem::SketchRegion {
                    sketch_id: "sk_p50_slot_clr".to_string(),
                    region_id: clr_reg,
                }];
                clr_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                clr_op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.5);
                clr_op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
                project.setups[active_setup_idx].operations.push(clr_op);

                let mut sk = SketchLayer::new("sk_p50_slot", "Slot Path", setup_id.clone());
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk.entities.push(SketchEntityEntry {
                    id: "ent_slot_axis".to_string(),
                    name: "Slot Axis".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(open_polyline(&[
                        DVec2::new(-36.0, 0.0),
                        DVec2::new(36.0, 0.0),
                    ])),
                });
                project.sketches.push(sk);

                let mut op =
                    Operation::new("op_p50_slot", "Slot Undercut", OperationKind::SlotUndercut);
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.selections = vec![GeometrySelectionItem::SketchEntity {
                    sketch_id: "sk_p50_slot".to_string(),
                    entity_id: "ent_slot_axis".to_string(),
                    reverse: false,
                    side_flip: false,
                }];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
                op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
                    mode: SlotUndercutMode::TSlot,
                    throat_width: ParamLength::from_mm(throat_w),
                    slot_width: ParamLength::from_mm(dia + 2.0),
                    slot_height: ParamLength::from_mm(cut_h + 1.0),
                    entry_mode: UndercutEntryMode::OpenEnd,
                    ..SlotUndercutParams::default()
                }));
                op
            }
            SpecialtyCutterKind::DovetailCutter => {
                let cut_h = match tool.geometry {
                    CutterGeometry::DovetailCutter {
                        cutting_height_mm, ..
                    } => cutting_height_mm,
                    _ => 4.0,
                };
                let target_depth = (cut_h * 0.75).max(1.0);
                let throat_w = dia + 4.0;
                let bottom_z = -(target_depth + 1.5);

                // Pre-clear the central throat channel with T2 flat endmill so CLI pre-post
                // stock verification confirms zero neck rubs while T1 remains the DovetailCutter.
                let clear_dia = (throat_w * 0.4).clamp(3.0, 6.0);
                let clear_tool = make_flat_tool_with_preset("p50_dove_clear", 2, clear_dia, 28.0);
                project.ensure_tool_embedded(&clear_tool);

                let mut sk_clr =
                    SketchLayer::new("sk_p50_dove_clr", "Dovetail Throat", setup_id.clone());
                sk_clr.anchor = SketchAnchor::SetupXy {
                    setup_id: setup_id.clone(),
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk_clr.entities.push(SketchEntityEntry {
                    id: "ent_dove_clr".to_string(),
                    name: "Dovetail Throat Rect".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(rect_ccw_polyline(
                        -26.0,
                        -0.5 * throat_w,
                        26.0,
                        0.5 * throat_w,
                    )),
                });
                sk_clr.rebuild_regions(None);
                let clr_reg = sk_clr
                    .regions
                    .first()
                    .map(|r| r.id.clone())
                    .ok_or_else(|| StepError::Execution("dovetail throat region missing".into()))?;
                project.sketches.push(sk_clr);

                let mut clr_op =
                    Operation::new("op_p50_dove_clr", "Clear Throat", OperationKind::Pocket2D);
                clr_op.tool_id = Some(clear_tool.id);
                clr_op.preset_id = Some("p50_al".to_string());
                clr_op.selections = vec![GeometrySelectionItem::SketchRegion {
                    sketch_id: "sk_p50_dove_clr".to_string(),
                    region_id: clr_reg,
                }];
                clr_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                clr_op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.5);
                clr_op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
                project.setups[active_setup_idx].operations.push(clr_op);

                let mut sk = SketchLayer::new("sk_p50_dove", "Dovetail Path", setup_id.clone());
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk.entities.push(SketchEntityEntry {
                    id: "ent_dove_axis".to_string(),
                    name: "Dovetail Axis".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(open_polyline(&[
                        DVec2::new(-36.0, 0.0),
                        DVec2::new(36.0, 0.0),
                    ])),
                });
                project.sketches.push(sk);

                let mut op =
                    Operation::new("op_p50_dove", "Dovetail Slot", OperationKind::Dovetail);
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.selections = vec![GeometrySelectionItem::SketchEntity {
                    sketch_id: "sk_p50_dove".to_string(),
                    entity_id: "ent_dove_axis".to_string(),
                    reverse: false,
                    side_flip: false,
                }];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
                op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                    mode: DovetailMode::InternalSlot,
                    top_throat_width: ParamLength::from_mm(throat_w),
                    dovetail_depth: ParamLength::from_mm(target_depth),
                    entry_mode: UndercutEntryMode::OpenEnd,
                    ..DovetailParams::default()
                }));
                op
            }
        };
        project.setups[active_setup_idx].operations.push(op);
    }

    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "specialty cutter toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

pub(super) fn when_run_backplot_on_posted_program(world: &mut BddWorld) -> Result<(), StepError> {
    let posted = world
        .posted_files
        .iter()
        .find(|f| f.tool_numbers.contains(&1))
        .or_else(|| world.posted_files.first())
        .ok_or_else(|| StepError::MissingState("posted G-code file".to_string()))?
        .clone();
    let empty_overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: &posted.filename,
            gcode_text: &posted.content,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: BackplotStockSpec::default(),
            machine_id: None,
            target_stl_bytes: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    if let Some(detail) = obs.resolved_tool_details.values().next() {
        world.record_observation("backplot_tool_kind", &detail.kind);
        world.record_observation("backplot_tool_dia_mm", format!("{:.4}", detail.diameter_mm));
    }
    world.record_observation(
        "backplot_stock_size_mm",
        format!(
            "{:.3}x{:.3}x{:.3}",
            obs.stock_size_mm[0], obs.stock_size_mm[1], obs.stock_size_mm[2]
        ),
    );
    world.record_observation(
        "backplot_wcs_origin_hint",
        format!("{:?}", obs.header_wcs_origin_hint),
    );
    world.cross_surface_parity.posted_backplot_obs = Some(obs);
    Ok(())
}

/// Verifies the primary resolved backplot tool has cutter kind matching `expected`.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_cutter_kind(
    obs: &BackplotRunObservation,
    expected: SpecialtyCutterKind,
) -> Result<(), StepError> {
    let detail = obs
        .resolved_tool_details
        .get(&1)
        .or_else(|| obs.resolved_tool_details.values().next())
        .ok_or_else(|| StepError::Assertion("backplot resolved zero tools".to_string()))?;
    let expected_label = expected.to_cutter_kind().label();
    if detail.kind != expected_label {
        return Err(StepError::Assertion(format!(
            "expected resolved backplot cutter kind '{expected_label}', got '{}'",
            detail.kind
        )));
    }
    Ok(())
}

/// Verifies the primary resolved backplot tool cutting diameter matches `expected_dia_mm` within 0.01 mm.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_cutter_diameter(
    obs: &BackplotRunObservation,
    expected_dia_mm: f64,
) -> Result<(), StepError> {
    let detail = obs
        .resolved_tool_details
        .get(&1)
        .or_else(|| obs.resolved_tool_details.values().next())
        .ok_or_else(|| StepError::Assertion("backplot resolved zero tools".to_string()))?;
    if !detail.diameter_mm.is_finite() || (detail.diameter_mm - expected_dia_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "resolved backplot cutter diameter {:.4} mm deviates from expected {expected_dia_mm:.4} mm (> 0.01 mm)",
            detail.diameter_mm
        )));
    }
    Ok(())
}

pub(super) fn then_backplot_cutter_has_kind(
    world: &mut BddWorld,
    cutter: SpecialtyCutterKind,
) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_cutter_kind(obs, cutter)
}

pub(super) fn then_backplot_cutter_has_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let obs = world
        .cross_surface_parity
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_cutter_diameter(obs, dia)
}

pub(super) fn given_3axis_setup_with_inch_stock(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stock_x_in = args.var_num("stock_x_in")?;
    let stock_y_in = args.var_num("stock_y_in")?;
    attach_pure_2d_project(world, "P50 Inch Header Roundtrip");

    let tool = make_flat_tool_with_preset("p50_inch_flat6", 1, 6.0, 24.0);
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.display_units = DisplayUnit::Inch;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x_in * MM_PER_INCH),
        depth_y: ParamLength::from_mm(stock_y_in * MM_PER_INCH),
        height_z: ParamLength::from_mm(0.75 * MM_PER_INCH),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    drop(project);
    world.record_observation(
        "inch_stock_x_mm",
        format!("{:.4}", stock_x_in * MM_PER_INCH),
    );
    world.record_observation(
        "inch_stock_y_mm",
        format!("{:.4}", stock_y_in * MM_PER_INCH),
    );
    Ok(())
}

pub(super) fn given_inch_post_profile_with_generated_toolpaths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let base = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl post profile: {e}")))?;
    let mut inch_profile = clone_post_profile(&base, "p50_grbl_inch", "P50 GRBL Inch")
        .map_err(|e| StepError::Execution(format!("clone inch post profile: {e}")))?;
    inch_profile.units = PostUnits::Inch;
    inch_profile.coord_decimals = 4;

    // Setup default Safe Z planes resolve to StockTop + 10.0 mm (clearance) and StockTop + 5.0 mm
    // (retract), emitted in inches (`0.3937 in`, `0.1969 in`) in the posted header.
    let clearance_z_mm = 10.0;
    let retract_z_mm = 5.0;
    world.cross_surface_parity.inch_post_profile = Some(inch_profile);
    world.cross_surface_parity.expected_safe_clearance_z_mm = Some(clearance_z_mm);
    world.cross_surface_parity.expected_safe_retract_z_mm = Some(retract_z_mm);

    {
        let active_setup_idx = world.active_setup_idx;
        let mut project = world.edit_project_doc()?;
        let setup_id = project.setups[active_setup_idx].id.clone();
        let mut sk = SketchLayer::new("sk_p50_inch_pkt", "Inch Pocket", setup_id.clone());
        sk.anchor = SketchAnchor::SetupXy {
            setup_id,
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        sk.entities.push(SketchEntityEntry {
            id: "ent_inch_rect".to_string(),
            name: "Inch Pocket".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_polyline(rect_ccw_polyline(-12.0, -10.0, 12.0, 10.0)),
        });
        sk.rebuild_regions(None);
        let reg_id = sk
            .regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::Execution("inch pocket sketch region missing".into()))?;
        project.sketches.push(sk);

        let mut op = Operation::new("op_p50_inch_pkt", "Inch Pocket", OperationKind::Pocket2D);
        op.tool_id = Some(ToolId("p50_inch_flat6".to_string()));
        op.preset_id = Some("p50_al".to_string());
        op.selections = vec![GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_p50_inch_pkt".to_string(),
            region_id: reg_id,
        }];
        op.heights.clearance = HeightSpec::new(HeightReference::StockTop, clearance_z_mm);
        op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z_mm);
        op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
        project.setups[active_setup_idx].operations.push(op);
    }

    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "inch program toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

/// Verifies extracted stock width and depth match `stock_x_in` / `stock_y_in` (converted once to mm)
/// within `0.01 mm` (catching any 25.4x double-scaling defect). Exposed publicly for negative tests.
pub fn verify_backplot_inch_stock_dims(
    obs: &BackplotRunObservation,
    stock_x_in: f64,
    stock_y_in: f64,
) -> Result<(), StepError> {
    let exp_x_mm = stock_x_in * MM_PER_INCH;
    let exp_y_mm = stock_y_in * MM_PER_INCH;
    let act_x = obs.stock_size_mm[0];
    let act_y = obs.stock_size_mm[1];
    if !act_x.is_finite() || (act_x - exp_x_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot inch stock width {act_x:.4} mm deviates from expected {exp_x_mm:.4} mm ({stock_x_in:.4} in)"
        )));
    }
    if !act_y.is_finite() || (act_y - exp_y_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot inch stock depth {act_y:.4} mm deviates from expected {exp_y_mm:.4} mm ({stock_y_in:.4} in)"
        )));
    }
    Ok(())
}

/// Verifies extracted safe clearance & retract Z heights match expected canonical `mm` values
/// within `0.01 mm` (catching any inch double-scaling). Exposed publicly for negative tests.
pub fn verify_backplot_inch_safe_z(
    obs: &BackplotRunObservation,
    expected_clearance_mm: f64,
    expected_retract_mm: f64,
) -> Result<(), StepError> {
    let actual_clr = obs.header_safe_clearance_z_mm.ok_or_else(|| {
        StepError::Assertion(
            "backplot did not extract safe_clearance_z_mm from posted header".into(),
        )
    })?;
    let actual_ret = obs.header_safe_retract_z_mm.ok_or_else(|| {
        StepError::Assertion("backplot did not extract safe_retract_z_mm from posted header".into())
    })?;
    if !actual_clr.is_finite() || (actual_clr - expected_clearance_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot safe clearance Z {actual_clr:.4} mm deviates from expected {expected_clearance_mm:.4} mm"
        )));
    }
    if !actual_ret.is_finite() || (actual_ret - expected_retract_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot safe retract Z {actual_ret:.4} mm deviates from expected {expected_retract_mm:.4} mm"
        )));
    }
    Ok(())
}

pub(super) fn then_backplot_extracts_inch_stock_dims(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stock_x_in = args.var_num("stock_x_in")?;
    let stock_y_in = args.var_num("stock_y_in")?;
    let obs = world
        .cross_surface_parity
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_inch_stock_dims(obs, stock_x_in, stock_y_in)
}

pub(super) fn then_backplot_extracts_inch_safe_z(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    let exp_clr = world
        .cross_surface_parity
        .expected_safe_clearance_z_mm
        .ok_or_else(|| StepError::MissingState("p50.expected_safe_clearance_z_mm".to_string()))?;
    let exp_ret = world
        .cross_surface_parity
        .expected_safe_retract_z_mm
        .ok_or_else(|| StepError::MissingState("p50.expected_safe_retract_z_mm".to_string()))?;
    verify_backplot_inch_safe_z(obs, exp_clr, exp_ret)
}

pub(super) fn given_3axis_setup_with_plate_and_datum_pin(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Datum Pin Header")?;
    let tool = make_flat_tool_with_preset("p50_pin_flat6", 1, 6.0, 24.0);
    let pin_name = "Datum Dowel Pin A".to_string();

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    let mut plate = FixtureBody::default_fixture_plate(
        "p50_plate_fix",
        "Modular Fixture Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    let pin_id = "p50_datum_pin_1".to_string();
    if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
        pins.push(FixturePlatePin {
            id: pin_id.clone(),
            name: pin_name.clone(),
            grid: GridCoord { col: 0, row: 0 },
            diameter: ParamLength::from_mm(6.0),
            protrusion: ParamLength::from_mm(12.0),
            is_reference_datum: true,
        });
    }
    setup.fixtures.push(plate);
    setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "p50_plate_fix".to_string(),
        pin_id,
        z_datum: PinWcsZDatum::StockTop,
    };
    drop(project);
    world.cross_surface_parity.expected_datum_pin_name = Some(pin_name);
    Ok(())
}

pub(super) fn given_2d_pocket_with_generated_toolpaths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    {
        let active_setup_idx = world.active_setup_idx;
        let mut project = world.edit_project_doc()?;
        let setup_id = project.setups[active_setup_idx].id.clone();
        let mut sk = SketchLayer::new("sk_p50_pin_pkt", "Datum Pocket", setup_id.clone());
        sk.anchor = SketchAnchor::SetupXy {
            setup_id,
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        sk.entities.push(SketchEntityEntry {
            id: "ent_pin_rect".to_string(),
            name: "Datum Pocket Rect".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_polyline(rect_ccw_polyline(-12.0, -10.0, 12.0, 10.0)),
        });
        sk.rebuild_regions(None);
        let reg_id = sk
            .regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::Execution("datum pocket sketch region missing".into()))?;
        project.sketches.push(sk);

        let mut op = Operation::new("op_p50_pin_pkt", "Datum Pocket", OperationKind::Pocket2D);
        op.tool_id = Some(ToolId("p50_pin_flat6".to_string()));
        op.preset_id = Some("p50_al".to_string());
        op.selections = vec![GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_p50_pin_pkt".to_string(),
            region_id: reg_id,
        }];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
        project.setups[active_setup_idx].operations.push(op);
    }

    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "datum-pin pocket toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

/// Verifies posted G-code contains exactly 1 `"WCS Zero:"` header comment line (catching duplicate
/// datum-pin WCS header emission). Exposed publicly for negative unit testing.
pub fn verify_single_wcs_zero_header_line(files: &[PostOutputFile]) -> Result<(), StepError> {
    let file = files
        .first()
        .ok_or_else(|| StepError::Assertion("no posted G-code file present".to_string()))?;
    let wcs_lines: Vec<&str> = file
        .content
        .lines()
        .filter(|l| l.contains(HEADER_KEY_WCS_ZERO))
        .collect();
    if wcs_lines.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected exactly 1 '{}' header line, found {}: {:?}",
            HEADER_KEY_WCS_ZERO,
            wcs_lines.len(),
            wcs_lines
        )));
    }
    Ok(())
}

/// Verifies standalone backplot preserved the datum-pin `"WCS Zero:"` header description.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_preserves_datum_pin_wcs(
    obs: &BackplotRunObservation,
    expected_pin_name: &str,
) -> Result<(), StepError> {
    let hint = obs.header_wcs_origin_hint.as_deref().ok_or_else(|| {
        StepError::Assertion("backplot did not preserve WCS Zero header description".to_string())
    })?;
    let low = hint.to_ascii_lowercase();
    if !hint.contains(expected_pin_name) && !low.contains("pin") && !low.contains("datum") {
        return Err(StepError::Assertion(format!(
            "backplot WCS Zero header '{hint}' did not preserve datum pin '{expected_pin_name}'"
        )));
    }
    Ok(())
}

pub(super) fn then_posted_header_has_single_wcs_zero_line(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_single_wcs_zero_header_line(&world.posted_files)
}

pub(super) fn then_backplot_preserves_datum_pin_wcs_zero(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .cross_surface_parity
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    let pin_name = world
        .cross_surface_parity
        .expected_datum_pin_name
        .as_deref()
        .unwrap_or("Datum Dowel Pin");
    verify_backplot_preserves_datum_pin_wcs(obs, pin_name)
}
