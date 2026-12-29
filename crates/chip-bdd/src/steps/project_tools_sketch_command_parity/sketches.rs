//! D6 2D Sketch Authoring, Typography, Vector Import, and Layer Transform command parity BDD
//! steps (`behavior/sketches/sketch_authoring_and_transform_command_parity.feature`).

use std::collections::HashSet;

use chip_cad::{FaceId, SurfaceKind};
use chip_cam::{GeometrySelectionItem, OperationKind, OperationStatus, Setup, WorkOffsetSlot};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry,
    SketchFontSource, SketchLayer,
};
use chip_tools::default_starter_tool_library;

use crate::{
    driver::project_tools_sketch_commands_types::{
        P57SketchFaultObs, ProjectToolsSketchCommandOutcome, ProjectToolsSketchCommandRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{
        common::fixed_box_stock,
        params::SketchAuthoringFault,
        project_tools_sketch_command_parity::project_properties::{
            sync_shared_op_cursors, verify_op_dirty,
        },
    },
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 0.05;
const SIMPLE_BOX_DXF_SIDE_MM: f64 = 20.0;

/// Registers all D6 2D Sketch Authoring, Typography, Vector Import, & Transform parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "a pure-2D project with two parametric sketches",
        given_pure2d_with_two_sketches,
    );
    reg.given(
        "the first sketch layer has been removed from the project",
        given_first_sketch_removed,
    );
    reg.given(
        "a pure-2D project with an existing sketch layer",
        given_pure2d_with_existing_sketch,
    );
    reg.given(
        "a pure-2D project with a sketch layer and a custom font loaded",
        given_pure2d_with_sketch_and_custom_font,
    );
    reg.given(
        "a 2d-pocket operation referencing the sketch layer",
        given_pocket_op_referencing_sketch_layer,
    );
    reg.given(
        "a 2D sketch containing a circle entity",
        given_sketch_containing_circle,
    );
    reg.given(
        "a 2d-pocket operation with a larger-flat-endmill cutter referencing the sketch",
        given_pocket_op_larger_flat_referencing_sketch,
    );
    reg.given(
        "a 2d-contour operation referencing the face-anchored sketch",
        given_contour_op_referencing_sketch_layer,
    );
    reg.given(
        "a pure-2D project with a visible sketch layer",
        given_pure2d_with_existing_sketch,
    );
    reg.given(
        "a 2d-contour operation referencing the sketch layer",
        given_contour_op_referencing_sketch_layer,
    );
    reg.given(
        "a pure-2D project with a sketch containing two circles",
        given_pure2d_with_two_circles_sketch,
    );
    reg.given(
        "a pure-2D project with a parametric sketch layer",
        given_pure2d_with_existing_sketch,
    );
    reg.given(
        "a pure-2D project with a sketch containing a named circle entity",
        given_pure2d_with_named_circle_sketch,
    );
    reg.given(
        "the sketch layer has been hidden",
        given_sketch_layer_hidden,
    );

    // When
    reg.when(
        "I add a new empty sketch layer to the active setup",
        when_add_empty_sketch_layer,
    );
    reg.when_template(
        "I import a 2D vector drawing into a new sketch layer scaled by {scale:VarNum}",
        when_import_2d_vector_scaled,
    );
    reg.when_template(
        "I add custom font outline text of cap height {cap_height:VarNum} mm to the sketch layer",
        when_add_custom_font_text,
    );
    reg.when_template(
        "I move the sketch circle by {dx:VarNum} mm in X and {dy:VarNum} mm in Y",
        when_move_sketch_circle,
    );
    reg.when(
        "I rebind the sketch layer anchor to an alternate planar face on the part",
        when_rebind_sketch_to_alternate_face,
    );
    reg.when("I hide the sketch layer", when_hide_sketch_layer);
    reg.when_template(
        "I apply a 2D sketch layer transform scaling by {scale:VarNum} and translating by {dx:VarNum} mm in X",
        when_transform_sketch_scale_and_shift_x,
    );
    reg.when(
        "I rebuild all sketch layers in the project",
        when_rebuild_all_sketches,
    );
    reg.when_param(
        "I submit an invalid {fault:SketchAuthoringFault} sketch authoring request",
        when_submit_invalid_sketch_fault,
    );

    // Then
    reg.then_template(
        "the project contains {count:usize} sketch layers with distinct identifiers",
        then_project_contains_n_distinct_sketches,
    );
    reg.then_template(
        "the imported sketch layer reports at least {min:usize} closed machinable region scaled by {scale:VarNum}",
        then_imported_sketch_has_scaled_regions,
    );
    reg.then(
        "the sketch layer reports closed lettering regions built from the custom font",
        then_sketch_has_custom_font_lettering_regions,
    );
    reg.then(
        "the pocket operation is flagged out of date",
        then_pocket_op_flagged_out_of_date,
    );
    reg.then_template(
        "the sketch circle center shifts by {dx:VarNum} mm in X and {dy:VarNum} mm in Y",
        then_sketch_circle_center_shifted,
    );
    reg.then(
        "the sketch layer reports the updated planar face anchor",
        then_sketch_reports_updated_planar_face_anchor,
    );
    reg.then(
        "the sketch layer is marked hidden",
        then_sketch_marked_hidden,
    );
    reg.then(
        "the contour operation remains up to date",
        then_contour_op_remains_clean,
    );
    reg.then_template(
        "the sketch entity spacing scales by {scale:VarNum}",
        then_sketch_entity_spacing_scaled,
    );
    reg.then_template(
        "the sketch centroid shifts by {dx:VarNum} mm in X",
        then_sketch_centroid_shifted_x,
    );
    reg.then(
        "the parametric sketch reports evaluated closed regions",
        then_parametric_sketch_has_closed_regions,
    );
    reg.then_param(
        "the sketch authoring request is rejected with a {fault:SketchAuthoringFault} error",
        then_sketch_fault_rejected,
    );
    reg.then(
        "the project sketch layers remain unchanged",
        then_project_sketches_unchanged,
    );
    reg.then(
        "the sketch layer is marked visible",
        then_sketch_marked_visible,
    );
}

fn init_pure2d_base(world: &mut BddWorld, title: &str) {
    world.reset_contextual_project();
    let mut project = ProjectDocument::new(title);
    let mut setup = Setup::new("setup_1", "Pure-2D Setup", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(160.0, 120.0, 12.0);
    project.setups = vec![setup];
    project.display_units = DisplayUnit::Millimeter;
    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.set_active_setup(0);
}

fn make_rect_sketch(id: &str, name: &str, setup_id: &str, w: f64, h: f64) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: format!("ent_{id}_rect"),
        name: format!("{name} Rect"),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(w),
            height: ParamLength::from_mm(h),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk
}

fn build_simple_closed_box_dxf(side: f64) -> Vec<u8> {
    let h = side * 0.5;
    let dxf = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLWPOLYLINE\n8\nOUTER\n90\n4\n70\n1\n\
         10\n{nh:.4}\n20\n{nh:.4}\n\
         10\n{ph:.4}\n20\n{nh:.4}\n\
         10\n{ph:.4}\n20\n{ph:.4}\n\
         10\n{nh:.4}\n20\n{ph:.4}\n\
         0\nENDSEC\n0\nEOF\n",
        nh = -h,
        ph = h,
    );
    dxf.into_bytes()
}

fn circle_center(entity: &SketchEntity) -> Option<[f64; 2]> {
    match entity {
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            if let Some(legacy) = center_xy {
                Some([legacy.x, legacy.y])
            } else {
                Some([center_x.value_mm, center_y.value_mm])
            }
        }
        _ => None,
    }
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_pure2d_with_two_sketches(world: &mut BddWorld) -> Result<(), StepError> {
    init_pure2d_base(world, "P57 Two Sketches");
    for (id, name) in [("sketch_1", "Sketch 1"), ("sketch_2", "Sketch 2")] {
        let sk = make_rect_sketch(id, name, "setup_1", 30.0, 20.0);
        let _ = world.execute_project_command_with_context(ProjectCommand::AddSketch {
            sketch: Box::new(sk),
            initial_transform: None,
            undo_label: None,
        })?;
    }
    Ok(())
}

fn given_first_sketch_removed(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = world.execute_project_command(ProjectCommand::RemoveSketch { sketch_idx: 0 })?;
    Ok(())
}

fn given_pure2d_with_existing_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    init_pure2d_base(world, "P57 Existing Sketch");
    let sk = make_rect_sketch("sketch_1", "Base Sketch", "setup_1", 40.0, 24.0);
    let _ = world.execute_project_command_with_context(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    Ok(())
}

fn given_pure2d_with_sketch_and_custom_font(world: &mut BddWorld) -> Result<(), StepError> {
    given_pure2d_with_existing_sketch(world)?;
    world.project_tools_sketch_commands.custom_font_file_name =
        Some("p57_custom_sans.ttf".to_string());
    world.project_tools_sketch_commands.custom_font_bytes =
        Some(BUILTIN_DEJAVU_SANS_BOLD_TTF.to_vec());
    Ok(())
}

fn given_pocket_op_referencing_sketch_layer(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sketch_id = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("sketch layer".to_string()))?;
    let out = world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx,
        kind: OperationKind::Pocket2D,
        adaptive_2d: false,
        name: Some("Sketch Pocket".to_string()),
        tool_library: Some(default_starter_tool_library()),
        explicit_id: Some("op_sketch_pocket".to_string()),
        tool_id: None,
    })?;
    let CommandOutcome::OperationAdded { op_idx, .. } = out else {
        return Err(StepError::Execution(format!(
            "unexpected AddOperation(Pocket2D) outcome: {out:?}"
        )));
    };
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: chip_project::SelectionTarget::Machining,
        mode: chip_project::SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
    })?;
    if let Some(mut op) = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .cloned()
    {
        op.heights.top = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, 0.0);
        op.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, -4.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.8);
        let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(op),
            undo_label: None,
            embed_tools: Vec::new(),
        })?;
    }
    world.cam_config_commands.rough_op_idx = Some(op_idx);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_sketch_containing_circle(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let mut sk = SketchLayer::new("sketch_circle_1", "Circle Sketch", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_circle_1".to_string(),
        name: "Circle 1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(5.0),
            center_y: ParamLength::from_mm(3.0),
            center_xy: None,
            diameter: ParamLength::from_mm(22.0),
        },
    });
    let _ = world.execute_project_command_with_context(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    world.project_tools_sketch_commands.circle_center_before_xy = Some([5.0, 3.0]);
    Ok(())
}

fn given_pocket_op_larger_flat_referencing_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sketch_id = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("circle sketch".to_string()))?;
    let starter = default_starter_tool_library();
    let larger_flat = starter
        .tools
        .iter()
        .filter(|t| matches!(t.geometry, chip_tools::CutterGeometry::FlatEndmill { .. }))
        .max_by(|a, b| {
            a.geometry
                .cutting_diameter_mm()
                .total_cmp(&b.geometry.cutting_diameter_mm())
        })
        .cloned()
        .ok_or_else(|| StepError::Execution("starter larger flat endmill missing".to_string()))?;
    let out = world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx,
        kind: OperationKind::Pocket2D,
        adaptive_2d: false,
        name: Some("Sketch Roughing Pocket".to_string()),
        tool_library: Some(starter),
        explicit_id: Some("op_sketch_rough".to_string()),
        tool_id: Some(larger_flat.id),
    })?;
    let CommandOutcome::OperationAdded { op_idx, .. } = out else {
        return Err(StepError::Execution(format!(
            "unexpected AddOperation outcome: {out:?}"
        )));
    };
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: chip_project::SelectionTarget::Machining,
        mode: chip_project::SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
    })?;
    if let Some(mut op) = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .cloned()
    {
        op.heights.top = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, 0.0);
        op.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, -4.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.8);
        let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(op),
            undo_label: None,
            embed_tools: Vec::new(),
        })?;
    }
    world.cam_config_commands.rough_op_idx = Some(op_idx);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_contour_op_referencing_sketch_layer(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sketch_id = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("sketch layer".to_string()))?;
    let out = world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx,
        kind: OperationKind::Contour2D,
        adaptive_2d: false,
        name: Some("Sketch Contour".to_string()),
        tool_library: Some(default_starter_tool_library()),
        explicit_id: Some("op_sketch_contour".to_string()),
        tool_id: None,
    })?;
    let CommandOutcome::OperationAdded { op_idx, .. } = out else {
        return Err(StepError::Execution(format!(
            "unexpected AddOperation(Contour2D) outcome: {out:?}"
        )));
    };
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: chip_project::SelectionTarget::Machining,
        mode: chip_project::SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
    })?;
    world.cam_config_commands.contour_op_idx = Some(op_idx);
    world.cursor.active_op_idx = Some(op_idx);
    Ok(())
}

fn given_pure2d_with_two_circles_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    init_pure2d_base(world, "P57 Two Circles Transform");
    let mut sk = SketchLayer::new("sketch_two_circles", "Two Circles", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_c1".to_string(),
        name: "Circle Left".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(-10.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(10.0),
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_c2".to_string(),
        name: "Circle Right".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(10.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(10.0),
        },
    });
    let _ = world.execute_project_command_with_context(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    world
        .project_tools_sketch_commands
        .two_circles_spacing_before_mm = Some(20.0);
    world
        .project_tools_sketch_commands
        .two_circles_centroid_before_xy = Some([0.0, 0.0]);
    Ok(())
}

fn given_pure2d_with_named_circle_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    init_pure2d_base(world, "P57 Named Circle Faults");
    let mut sk = SketchLayer::new("sketch_fault_1", "Fault Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_named_circle".to_string(),
        name: "Named Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(12.0),
        },
    });
    let _ = world.execute_project_command_with_context(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    Ok(())
}

fn given_sketch_layer_hidden(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SetSketchVisibility {
            sketch_idx: 0,
            visible: false,
        },
    )?;
    world.project_tools_sketch_commands.has_pending_undo = true;
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_add_empty_sketch_layer(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::AddEmptySketch {
            setup_id,
            name: "Fresh Empty Sketch".to_string(),
        },
    )?;
    Ok(())
}

fn when_import_2d_vector_scaled(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(world.active_setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let dxf_bytes = build_simple_closed_box_dxf(SIMPLE_BOX_DXF_SIDE_MM);
    world
        .project_tools_sketch_commands
        .imported_baseline_area_mm2 = Some(SIMPLE_BOX_DXF_SIDE_MM * SIMPLE_BOX_DXF_SIDE_MM);
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::Import2dVectorScaled {
            setup_id,
            dxf_bytes,
            scale_factor: scale,
        },
    )?;
    Ok(())
}

fn when_add_custom_font_text(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let cap_height_mm = args.var_num("cap_height")?;
    let font_file_name = world
        .project_tools_sketch_commands
        .custom_font_file_name
        .clone()
        .unwrap_or_else(|| "p57_custom_sans.ttf".to_string());
    let font_bytes = world
        .project_tools_sketch_commands
        .custom_font_bytes
        .clone()
        .unwrap_or_else(|| BUILTIN_DEJAVU_SANS_BOLD_TTF.to_vec());
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::AddCustomFontText {
            sketch_idx: 0,
            font_file_name,
            font_bytes,
            cap_height_mm,
        },
    )?;
    Ok(())
}

fn when_move_sketch_circle(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let dx_mm = args.var_num("dx")?;
    let dy_mm = args.var_num("dy")?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::MoveSketchCircle {
            sketch_idx: 0,
            entity_idx: 0,
            dx_mm,
            dy_mm,
        },
    )?;
    Ok(())
}

fn when_rebind_sketch_to_alternate_face(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let current_face = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .and_then(|s| match &s.anchor {
            SketchAnchor::PlanarFace { face_binding, .. } => Some(face_binding.last_face_index),
            _ => None,
        });
    let cad = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let target_face_id = cad
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { .. }) && Some(f.id.0) != current_face)
        .map(|f| f.id.0)
        .ok_or_else(|| StepError::Execution("no alternate planar face in CAD".to_string()))?;
    world.project_tools_sketch_commands.initial_face_id = current_face;
    world.project_tools_sketch_commands.alternate_face_id = Some(target_face_id);
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::RebindSketchPlanarFace {
            sketch_idx: 0,
            target_face_id,
        },
    )?;
    Ok(())
}

fn when_hide_sketch_layer(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SetSketchVisibility {
            sketch_idx: 0,
            visible: false,
        },
    )?;
    Ok(())
}

fn when_transform_sketch_scale_and_shift_x(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let scale_factor = args.var_num("scale")?;
    let shift_x_mm = args.var_num("dx")?;
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::TransformSketchLayer {
            sketch_idx: 0,
            scale_factor,
            shift_x_mm,
        },
    )?;
    Ok(())
}

fn when_rebuild_all_sketches(world: &mut BddWorld) -> Result<(), StepError> {
    sync_shared_op_cursors(world);
    let _ = world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::RebuildAllSketches,
    )?;
    Ok(())
}

fn when_submit_invalid_sketch_fault(
    world: &mut BddWorld,
    fault: SketchAuthoringFault,
) -> Result<(), StepError> {
    let existing_entity_id = world
        .project_doc()
        .and_then(|p| p.sketches.first())
        .and_then(|s| s.entities.first())
        .map(|e| e.id.clone())
        .unwrap_or_else(|| "ent_named_circle".to_string());
    match world.dispatch_project_tools_sketch_command(
        ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
            sketch_idx: 0,
            existing_entity_id,
            fault,
        },
    )? {
        ProjectToolsSketchCommandOutcome::SketchFault(obs) => {
            world.record_observation("p57_sketch_fault_rejected", obs.rejected.to_string());
            world.record_observation("p57_sketch_fault_msg", obs.error_message.clone());
            world.project_tools_sketch_commands.last_sketch_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SubmitInvalidSketchFault outcome: {other:?}"
        ))),
    }
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_project_contains_n_distinct_sketches(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_distinct_sketch_count(proj, expected)
}

fn then_imported_sketch_has_scaled_regions(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min_regions = args.usize("min")?;
    let scale = args.var_num("scale")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let baseline_area = world
        .project_tools_sketch_commands
        .imported_baseline_area_mm2
        .unwrap_or(SIMPLE_BOX_DXF_SIDE_MM * SIMPLE_BOX_DXF_SIDE_MM);
    let imported_idx = proj.sketches.len().saturating_sub(1);
    verify_imported_sketch_scaled_regions(proj, imported_idx, min_regions, baseline_area, scale)
}

fn then_sketch_has_custom_font_lettering_regions(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_sketch_custom_font_regions(proj, 0)
}

fn then_pocket_op_flagged_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let op_idx = world.cam_config_commands.rough_op_idx.unwrap_or(0);
    verify_op_dirty(proj, 0, op_idx, "pocket")
}

fn then_sketch_circle_center_shifted(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let dy = args.var_num("dy")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let before = world
        .project_tools_sketch_commands
        .circle_center_before_xy
        .ok_or_else(|| StepError::MissingState("circle_center_before_xy".to_string()))?;
    verify_sketch_circle_shifted(proj, 0, 0, before, dx, dy)
}

fn then_sketch_reports_updated_planar_face_anchor(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let target = world
        .project_tools_sketch_commands
        .alternate_face_id
        .ok_or_else(|| StepError::MissingState("alternate_face_id".to_string()))?;
    verify_sketch_face_anchor(proj, 0, FaceId(target))
}

fn then_sketch_marked_hidden(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_sketch_visibility(proj, 0, false)
}

fn then_contour_op_remains_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let op_idx = world.cam_config_commands.contour_op_idx.unwrap_or(0);
    verify_op_clean(proj, 0, op_idx, "contour")
}

fn then_sketch_entity_spacing_scaled(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let before_spacing = world
        .project_tools_sketch_commands
        .two_circles_spacing_before_mm
        .ok_or_else(|| StepError::MissingState("two_circles_spacing_before_mm".to_string()))?;
    verify_two_circle_spacing_scaled(proj, 0, before_spacing, scale)
}

fn then_sketch_centroid_shifted_x(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let before = world
        .project_tools_sketch_commands
        .two_circles_centroid_before_xy
        .ok_or_else(|| StepError::MissingState("two_circles_centroid_before_xy".to_string()))?;
    verify_two_circle_centroid_shifted_x(proj, 0, before[0], dx)
}

fn then_parametric_sketch_has_closed_regions(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_sketch_has_closed_regions(proj, 0, 1)
}

fn then_sketch_fault_rejected(
    world: &mut BddWorld,
    fault: SketchAuthoringFault,
) -> Result<(), StepError> {
    let obs = world
        .project_tools_sketch_commands
        .last_sketch_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_sketch_fault".to_string()))?;
    verify_sketch_fault_rejected(obs, fault)
}

fn then_project_sketches_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_tools_sketch_commands
        .last_sketch_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_sketch_fault".to_string()))?;
    verify_sketches_unchanged(obs)
}

fn then_sketch_marked_visible(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_sketch_visibility(proj, 0, true)
}

// ── Public Falsifiable Verifiers (tested by `p57_negative_tests.rs`) ─────────────────────────────

/// Verifies `project.sketches.len() == expected` and every sketch has a distinct non-empty ID.
pub fn verify_distinct_sketch_count(
    project: &ProjectDocument,
    expected: usize,
) -> Result<(), StepError> {
    if project.sketches.len() != expected {
        return Err(StepError::Assertion(format!(
            "expected {expected} sketch layer(s), found {}",
            project.sketches.len()
        )));
    }
    let mut seen = HashSet::new();
    for sk in &project.sketches {
        if sk.id.trim().is_empty() || !seen.insert(sk.id.clone()) {
            return Err(StepError::Assertion(format!(
                "duplicate or blank sketch identifier '{}' across {:?}",
                sk.id,
                project.sketches.iter().map(|s| &s.id).collect::<Vec<_>>()
            )));
        }
    }
    Ok(())
}

/// Verifies `project.sketches[sketch_idx]` has at least `min_regions` closed regions whose total
/// area scales by `scale^2` relative to `baseline_area_mm2`.
pub fn verify_imported_sketch_scaled_regions(
    project: &ProjectDocument,
    sketch_idx: usize,
    min_regions: usize,
    baseline_area_mm2: f64,
    scale: f64,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    if sk.regions.len() < min_regions {
        return Err(StepError::Assertion(format!(
            "imported sketch '{}' reported {} closed region(s), expected >= {min_regions}",
            sk.id,
            sk.regions.len()
        )));
    }
    let expected_area = baseline_area_mm2 * scale * scale;
    let actual_area: f64 = sk.regions.iter().map(|r| r.area_mm2.abs()).sum();
    if (actual_area - expected_area).abs() > expected_area * 0.05 + 0.5 {
        return Err(StepError::Assertion(format!(
            "imported sketch '{}' region area {actual_area:.2} mm^2 does not match expected {expected_area:.2} mm^2 (scale {scale:.3})",
            sk.id
        )));
    }
    Ok(())
}

/// Verifies `project.sketches[sketch_idx]` contains a `CustomFile` text entity and built closed
/// lettering regions beyond the initial base rectangle.
pub fn verify_sketch_custom_font_regions(
    project: &ProjectDocument,
    sketch_idx: usize,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    let has_custom_text = sk.entities.iter().any(|e| {
        matches!(
            &e.entity,
            SketchEntity::Text(t) if matches!(t.font, SketchFontSource::CustomFile { .. })
        )
    });
    if !has_custom_text {
        return Err(StepError::Assertion(format!(
            "sketch '{}' does not contain a CustomFile text entity",
            sk.id
        )));
    }
    // Base sketch had 1 rectangle region; adding "CAM" custom font outline text must yield >= 4
    // closed regions (1 base rect + 3 letters).
    if sk.regions.len() < 4 {
        return Err(StepError::Assertion(format!(
            "sketch '{}' reported only {} closed region(s) after custom font text; custom font regions were dropped",
            sk.id,
            sk.regions.len()
        )));
    }
    Ok(())
}

/// Verifies circle `(sketch_idx, entity_idx)` center shifted by `(dx, dy)` and normalized legacy
/// `center_xy` to `None`.
pub fn verify_sketch_circle_shifted(
    project: &ProjectDocument,
    sketch_idx: usize,
    entity_idx: usize,
    before_xy: [f64; 2],
    dx: f64,
    dy: f64,
) -> Result<(), StepError> {
    let ent = project
        .sketches
        .get(sketch_idx)
        .and_then(|s| s.entities.get(entity_idx))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "missing circle entity ({sketch_idx}, {entity_idx})"
            ))
        })?;
    let SketchEntity::Circle {
        center_x,
        center_y,
        center_xy,
        ..
    } = &ent.entity
    else {
        return Err(StepError::Assertion(
            "expected Circle entity at target index".to_string(),
        ));
    };
    if center_xy.is_some() {
        return Err(StepError::Assertion(
            "legacy Circle::center_xy was not normalized to None after MoveSketchEntity"
                .to_string(),
        ));
    }
    let exp_x = before_xy[0] + dx;
    let exp_y = before_xy[1] + dy;
    if (center_x.value_mm - exp_x).abs() > TOL_MM || (center_y.value_mm - exp_y).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "circle center ({:.3}, {:.3}) != expected ({exp_x:.3}, {exp_y:.3})",
            center_x.value_mm, center_y.value_mm
        )));
    }
    Ok(())
}

/// Verifies `project.sketches[sketch_idx].anchor` is `PlanarFace` bound to `expected_face`.
pub fn verify_sketch_face_anchor(
    project: &ProjectDocument,
    sketch_idx: usize,
    expected_face: FaceId,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    match &sk.anchor {
        SketchAnchor::PlanarFace { face_binding, .. } => {
            if face_binding.last_face_index != expected_face.0 {
                return Err(StepError::Assertion(format!(
                    "sketch '{}' face anchor #{} != expected #{}",
                    sk.id, face_binding.last_face_index, expected_face.0
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "sketch '{}' expected PlanarFace anchor #{}, found {other:?}",
            sk.id, expected_face.0
        ))),
    }
}

/// Verifies `project.sketches[sketch_idx].visible == expected_visible`.
pub fn verify_sketch_visibility(
    project: &ProjectDocument,
    sketch_idx: usize,
    expected_visible: bool,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    if sk.visible != expected_visible {
        return Err(StepError::Assertion(format!(
            "sketch '{}' visibility {} != expected {expected_visible}",
            sk.id, sk.visible
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].operations[op_idx].runtime_status == OperationStatus::Clean`.
pub fn verify_op_clean(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| {
            StepError::Assertion(format!("missing {label} op ({setup_idx}, {op_idx})"))
        })?;
    if !matches!(op.runtime_status, OperationStatus::Clean) {
        return Err(StepError::Assertion(format!(
            "{label} operation '{}' expected Clean (up to date), found {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

/// Verifies center-to-center distance between the first two circles in `sketch_idx` scaled by `scale`.
pub fn verify_two_circle_spacing_scaled(
    project: &ProjectDocument,
    sketch_idx: usize,
    before_spacing_mm: f64,
    scale: f64,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    if sk.entities.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 circle entities".to_string(),
        ));
    }
    let c0 = circle_center(&sk.entities[0].entity)
        .ok_or_else(|| StepError::Assertion("entity 0 is not a circle".to_string()))?;
    let c1 = circle_center(&sk.entities[1].entity)
        .ok_or_else(|| StepError::Assertion("entity 1 is not a circle".to_string()))?;
    let actual_spacing = ((c1[0] - c0[0]).powi(2) + (c1[1] - c0[1]).powi(2)).sqrt();
    let expected = before_spacing_mm * scale;
    if (actual_spacing - expected).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "circle spacing {actual_spacing:.3} mm != expected {expected:.3} mm (scale {scale:.3})"
        )));
    }
    Ok(())
}

/// Verifies the X centroid of the first two circles shifted by `dx`.
pub fn verify_two_circle_centroid_shifted_x(
    project: &ProjectDocument,
    sketch_idx: usize,
    before_centroid_x: f64,
    dx: f64,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    if sk.entities.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 circle entities".to_string(),
        ));
    }
    let c0 = circle_center(&sk.entities[0].entity)
        .ok_or_else(|| StepError::Assertion("entity 0 is not a circle".to_string()))?;
    let c1 = circle_center(&sk.entities[1].entity)
        .ok_or_else(|| StepError::Assertion("entity 1 is not a circle".to_string()))?;
    let centroid_x = 0.5 * (c0[0] + c1[0]);
    let expected_x = before_centroid_x + dx;
    if (centroid_x - expected_x).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "sketch centroid X {centroid_x:.3} mm != expected {expected_x:.3} mm"
        )));
    }
    Ok(())
}

/// Verifies `project.sketches[sketch_idx].regions.len() >= min_regions`.
pub fn verify_sketch_has_closed_regions(
    project: &ProjectDocument,
    sketch_idx: usize,
    min_regions: usize,
) -> Result<(), StepError> {
    let sk = project
        .sketches
        .get(sketch_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing sketch #{sketch_idx}")))?;
    if sk.regions.len() < min_regions {
        return Err(StepError::Assertion(format!(
            "sketch '{}' reported {} evaluated closed region(s), expected >= {min_regions}",
            sk.id,
            sk.regions.len()
        )));
    }
    Ok(())
}

/// Verifies an invalid 2D sketch authoring fault was rejected with a matching reason.
pub fn verify_sketch_fault_rejected(
    obs: &P57SketchFaultObs,
    expected: SketchAuthoringFault,
) -> Result<(), StepError> {
    if obs.fault != expected {
        return Err(StepError::Assertion(format!(
            "recorded fault {:?} != expected {expected:?}",
            obs.fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected:?} sketch request was NOT rejected: {}",
            obs.error_message
        )));
    }
    let lower = obs.error_message.to_ascii_lowercase();
    let ok = match expected {
        SketchAuthoringFault::BlankSketchName => {
            lower.contains("empty") || lower.contains("blank") || lower.contains("name")
        }
        SketchAuthoringFault::DuplicateEntityId => {
            lower.contains("duplicate") || lower.contains("already exists")
        }
        SketchAuthoringFault::NonFiniteMoveOffset => {
            lower.contains("finite")
                || lower.contains("nan")
                || lower.contains("number")
                || lower.contains("numeric")
                || lower.contains("invalid")
        }
        SketchAuthoringFault::ZeroLayerScaleFactor => {
            lower.contains("scale")
                || lower.contains("positive")
                || lower.contains("zero")
                || lower.contains("non-zero")
        }
        SketchAuthoringFault::OutOfRangeSketchIndex => {
            lower.contains("out of range")
                || lower.contains("not found")
                || lower.contains("sketch")
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "sketch fault rejection message '{}' did not match expected {expected:?}",
            obs.error_message
        )));
    }
    Ok(())
}

/// Verifies `obs.before_sketches == obs.after_sketches` after a rejected sketch fault.
pub fn verify_sketches_unchanged(obs: &P57SketchFaultObs) -> Result<(), StepError> {
    if obs.before_sketches != obs.after_sketches {
        return Err(StepError::Assertion(format!(
            "project sketch layers mutated after rejected {:?} fault ({} -> {} sketches)",
            obs.fault,
            obs.before_sketches.len(),
            obs.after_sketches.len()
        )));
    }
    Ok(())
}
