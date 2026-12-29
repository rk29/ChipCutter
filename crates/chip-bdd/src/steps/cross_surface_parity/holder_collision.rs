//! Tool-holder envelope parity BDD steps (CPU/GPU 6-backend + oriented 3+1).

use chip_cam::{
    BoxAnchor27, Contour2DParams, ContourCompensation, FixedBoxXyAlign, FixedBoxZAlign,
    GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind,
    OperationRotaryMode, RotaryAxisKind, RotaryDriveMode, StockAxis, StockConfig, StrategyParams,
    WcsOriginMode,
};
use chip_math::{DVec2, ParamLength};
use chip_sim::{SimIssueKind, SimSeverity};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::ToolId;

use crate::{
    builders::geometry::open_polyline,
    driver::DriverSimResult,
    registry::StepError,
    steps::params::{HolderBaseSimMode, HolderSimMode},
    template::StepArgs,
    world::BddWorld,
};

use super::{attach_pure_2d_project, make_flat_tool_with_preset};

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 1: Unified Tool Holder Envelope Parity
// ════════════════════════════════════════════════════════════════════════════════════════════════

pub(super) fn given_tall_walled_pocket_model(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let wall_height = args.var_num("wall_height")?;
    attach_pure_2d_project(world, "P50 Holder Cone Parity");
    world
        .cross_surface_parity
        .holder_wall_height_above_stickout_mm = Some(wall_height);
    world.cross_surface_parity.holder_stickout_mm = Some(20.0);
    world.record_observation(
        "holder_wall_height_above_stickout_mm",
        format!("{wall_height:.3}"),
    );
    Ok(())
}

pub(super) fn given_setup_for_holder_sim_mode(
    world: &mut BddWorld,
    mode: HolderBaseSimMode,
) -> Result<(), StepError> {
    let wall_height = world
        .cross_surface_parity
        .holder_wall_height_above_stickout_mm
        .unwrap_or(24.0);
    let stickout = world
        .cross_surface_parity
        .holder_stickout_mm
        .unwrap_or(20.0);
    let total_wall_z = stickout + wall_height; // 42..46 mm above tool tip

    let tool = make_flat_tool_with_preset("p50_holder_flat6", 1, 6.0, stickout);
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations.clear();

    match mode {
        HolderBaseSimMode::TopDown25d | HolderBaseSimMode::Volumetric3d => {
            // Tall rectangular stock wall spans X in [0..22.4], Y in [-15..15], Z in [-5..total_wall_z].
            // With WCS origin at StockBoxPoint TOP_FRONT_LEFT (Wait: TOP_CENTER places stock in
            // X in [-11.2, +11.2], Z in [-total_wall_z-5, 0]).
            // We place WCS at StockBoxPoint(MIN_X, CENTER_Y, MAX_Z) so stock occupies
            // X in [0.0, 22.4], Y in [-15.0, 15.0], Z in [-(total_wall_z + 5.0), 0.0]!
            // Then a cutting pass at X = -12.6 mm, Z = -total_wall_z sits strictly 12.6 mm outside
            // the stock wall (> nut_radius 12.0 mm!) while the upper holder cone (R >= 13.2 mm at
            // dz = total_wall_z = 42..46 mm) encroaches into the wall at X = 0.0!
            setup.rotary.mode = RotaryDriveMode::Disabled3Axis;
            setup.stock = StockConfig::FixedBox {
                width_x: ParamLength::from_mm(22.4),
                depth_y: ParamLength::from_mm(30.0),
                height_z: ParamLength::from_mm(total_wall_z + 5.0),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::CenterZ,
            };
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27 {
                    x: chip_cam::AxisAnchor::Min,
                    y: chip_cam::AxisAnchor::Center,
                    z: chip_cam::AxisAnchor::Max,
                },
            };
        }
        HolderBaseSimMode::RotaryCylindrical => {
            // Cylindrical stock along X with outer radius R = total_wall_z (42..46 mm) and length 30 mm.
            // With WCS at StockBoxPoint(MIN_X, CENTER_Y, CENTER_Z), cylinder spans X in [0, 30],
            // centered on Y=0, Z=0 with radius R = total_wall_z!
            // A pass at X = -12.6 mm, Y = 0, Z = 0 has radial distance 12.6 mm from the cylinder
            // end face (> nut_radius 12.0 mm) while the cylinder top at Z = +R = total_wall_z hits
            // the upper holder cone (R_cone >= 13.2 mm > 12.6 mm)!
            setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
            setup.rotary.axis = RotaryAxisKind::XAxis;
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(2.0 * total_wall_z),
                length: ParamLength::from_mm(30.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27 {
                    x: chip_cam::AxisAnchor::Min,
                    y: chip_cam::AxisAnchor::Center,
                    z: chip_cam::AxisAnchor::Center,
                },
            };
        }
    }
    Ok(())
}

pub(super) fn given_operation_encroaching_upper_holder_cone(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let wall_height = world
        .cross_surface_parity
        .holder_wall_height_above_stickout_mm
        .unwrap_or(24.0);
    let stickout = world
        .cross_surface_parity
        .holder_stickout_mm
        .unwrap_or(20.0);
    let total_wall_z = stickout + wall_height;

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup_id = project.setups[active_setup_idx].id.clone();
    let is_rotary = project.setups[active_setup_idx].rotary.is_enabled();

    let (line_pts, cut_z_from_wcs) = if is_rotary {
        // Rotary cylindrical: cylinder sits at X in [0..30], center Y=0, Z=0, radius = total_wall_z.
        // Pass at X = -12.6 mm, Y in [-3..3], Z = 0.0 mm puts upper cone into the cylinder end face.
        (vec![DVec2::new(-12.6, -2.0), DVec2::new(-12.6, 2.0)], 0.0)
    } else {
        // 3-axis wall: stock sits at X in [0..22.4], Y in [-15..15], Z in [-(total_wall_z+5)..0].
        // Pass at X = -12.6 mm, Y in [-4..4], Z = -total_wall_z puts upper cone into the X=0 wall.
        (
            vec![DVec2::new(-12.6, -4.0), DVec2::new(-12.6, 4.0)],
            -total_wall_z,
        )
    };

    let mut sk = SketchLayer::new("sk_p50_holder_cone", "Holder Cone Path", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::WcsOrigin,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_holder_line".to_string(),
        name: "Cone Pass".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&line_pts)),
    });
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_p50_holder_cone",
        "Upper Holder Cone Pass",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(ToolId("p50_holder_flat6".to_string()));
    op.preset_id = Some("p50_al".to_string());
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p50_holder_cone".to_string(),
        entity_id: "ent_holder_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, 10.0);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.heights.feed = HeightSpec::new(HeightReference::WcsOrigin, cut_z_from_wcs + 2.0);
    op.heights.top = HeightSpec::new(HeightReference::WcsOrigin, cut_z_from_wcs + 0.5);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, cut_z_from_wcs);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
        compensation: ContourCompensation::CenterOff,
        ..Contour2DParams::default()
    }));
    project.setups[active_setup_idx].operations.push(op);
    Ok(())
}

pub(super) fn given_4th_axis_indexed_setup_with_overhead_obstruction(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let extra_height = args.var_num("extra_height")?;
    let stickout = 20.0_f64;
    attach_pure_2d_project(world, "P50 Indexed 3+1 Unbounded Holder");
    world.cross_surface_parity.indexed_extra_height_mm = Some(extra_height);
    world.cross_surface_parity.holder_stickout_mm = Some(stickout);
    world.record_observation("indexed_extra_height_mm", format!("{extra_height:.3}"));

    let tool = make_flat_tool_with_preset("p50_idx_flat6", 1, 6.0, stickout);
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    project.ensure_tool_embedded(&tool);

    // Indexed 4th-axis setup rotated A = 37 deg (non-cardinal -> exercises oriented Tri-Dexel!).
    // In workpiece WCS, the spindle axis points along rotate(+Z, -37 deg around X) = (0, sin 37°, cos 37°).
    // At axial distance `h = stickout + extra_height` (65..85 mm above tip), the spindle centerline
    // passes through `(0, h * sin 37°, h * cos 37°)`.
    // We place a FixedBox stock block covering X in [13.2, 26.0] (strictly > nut_r = 12.0 mm,
    // strictly < body_r = 15.0 mm!), Y in [cy - 6, cy + 6], Z in [cz - 6, cz + 6] by aligning
    // WCS origin relative to the stock center!
    let rot_rad = 37.0_f64.to_radians();
    let h = stickout + extra_height;
    let cy = h * rot_rad.sin();
    let cz = h * rot_rad.cos();

    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    // Box stock spans X in [0..14], Y in [-8..8], Z in [-8..8] around stock center, then WCS origin
    // is offset so in WCS the stock box sits at X in [13.2..27.2], Y in [cy-8..cy+8], Z in [cz-8..cz+8].
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(14.0),
        depth_y: ParamLength::from_mm(16.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    // Shift WCS origin by (-20.2, -cy, -cz) relative to stock center -> stock center is at (+20.2, +cy, +cz) in WCS!
    // Thus stock X spans [20.2 - 7.0, 20.2 + 7.0] = [13.2, 27.2] mm!
    setup.wcs.additional_offset_wcs = [
        ParamLength::from_mm(-20.2),
        ParamLength::from_mm(-cy),
        ParamLength::from_mm(-cz),
    ];
    Ok(())
}

pub(super) fn given_indexed_3plus1_holder_body_operation(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup_id = project.setups[active_setup_idx].id.clone();

    let mut sk = SketchLayer::new("sk_p50_idx_body", "Indexed Body Pass", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::WcsOrigin,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_idx_line".to_string(),
        name: "Indexed Pass".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(0.0, -1.0),
            DVec2::new(0.0, 1.0),
        ])),
    });
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_p50_idx_holder",
        "Indexed 3+1 Holder Body Pass",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(ToolId("p50_idx_flat6".to_string()));
    op.preset_id = Some("p50_al".to_string());
    op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 37.0 };
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p50_idx_body".to_string(),
        entity_id: "ent_idx_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.clearance = HeightSpec::new(HeightReference::WcsOrigin, 15.0);
    op.heights.retract = HeightSpec::new(HeightReference::WcsOrigin, 8.0);
    op.heights.feed = HeightSpec::new(HeightReference::WcsOrigin, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::WcsOrigin, 0.5);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
        compensation: ContourCompensation::CenterOff,
        ..Contour2DParams::default()
    }));
    project.setups[active_setup_idx].operations.push(op);
    Ok(())
}

/// Verifies `sim` contains at least one `CriticalError` `HolderCollision` diagnostic with
/// positive finite excess penetration. Exposed publicly for negative unit testing.
pub fn verify_sim_reports_critical_holder_collision(
    sim: Option<&DriverSimResult>,
    mode: HolderSimMode,
) -> Result<(), StepError> {
    let sim =
        sim.ok_or_else(|| StepError::MissingState(format!("simulation result for {mode:?}")))?;
    let found = sim.diagnostics.iter().any(|d| {
        d.kind == SimIssueKind::HolderCollision
            && d.severity == SimSeverity::CriticalError
            && d.max_excess_mm.is_finite()
            && d.max_excess_mm > 0.0
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "{mode:?} stock simulation did not report a critical HolderCollision diagnostic (diagnostics: {:?})",
            sim.diagnostics
        )));
    }
    Ok(())
}

pub(super) fn then_holder_sim_reports_critical_holder_collision(
    world: &mut BddWorld,
    mode: HolderSimMode,
) -> Result<(), StepError> {
    let sim = match mode {
        HolderSimMode::TopDown25d => world.simulation.p44_m4.last_heightmap_setup_sim.as_ref(),
        HolderSimMode::GpuTopDown25d => world.simulation.p44_m4.gpu_heightfield_sim.as_ref(),
        HolderSimMode::Volumetric3d => world.simulation.p44_m4.cpu_volumetric_sim.as_ref(),
        HolderSimMode::GpuVolumetric3d => world.simulation.p44_m4.gpu_volumetric_sim.as_ref(),
        HolderSimMode::RotaryCylindrical => world.simulation.p44_m4.cpu_rotary_sim.as_ref(),
        HolderSimMode::GpuRotaryCylindrical => world.simulation.p44_m4.gpu_rotary_sim.as_ref(),
    };
    verify_sim_reports_critical_holder_collision(sim, mode)
}
