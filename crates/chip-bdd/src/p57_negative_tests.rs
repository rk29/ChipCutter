//! Deterministic negative-assertion unit tests for every D7 Project/Tool and D6 2D Sketch
//! command parity `Then` verifier.
//!
//! Proves that every new verification helper fails deterministically on wrong machine profiles,
//! non-4-axis rotary posts, mismatched chuck dimensions, altered custom post overrides, wrong
//! display units, stale inch sketch expressions, wrong workpiece materials, non-matching primary
//! or V-Carve clearing presets, non-target-machine cutters, lingering pruned tools, unsorted
//! project tool libraries, unexpected Clean/Dirty operation statuses, wrong cutter diameter or
//! flute length, wrong V-Carve clearing tool reference, wrong preset RPM/feedrate, duplicate or
//! wrong sketch counts, unscaled imported sketch regions, dropped custom-font text regions,
//! drifted or non-normalized circle centers, wrong planar face anchor, wrong sketch visibility,
//! broken 2D layer transform spacing or centroid shift, missing evaluated regions, missing error
//! rejections, or mutated state after a rejected fault.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::FaceId;
use chip_cam::{
    Operation, OperationKind, OperationStatus, RotaryDriveMode, StrategyParams, VCarveParams,
};
use chip_machines::CARVERA_MACHINE_ID;
use chip_math::{Aabb3, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, FaceSketchOriginMode, RectAnchorMode, SketchAnchor, SketchEntity,
    SketchEntityEntry, SketchFaceBinding, SketchFontSource, SketchLayer, SketchTextSpec,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CutterGeometry, CuttingPreset, ProjectMaterialSelection,
    SurfaceSpeedPresetSpec, ToolId, default_starter_tool_library,
};

use crate::{
    driver::p57_types::{
        P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
        P57ToolLibraryFaultObs,
    },
    steps::{
        p57_command_parity::{
            project_properties::{
                verify_display_units, verify_op_dirty, verify_op_tool_id,
                verify_ops_reference_target_machine_cutters,
                verify_parametric_sketch_evaluated_in_inches, verify_project_machine_id,
                verify_project_property_fault_rejected, verify_project_props_unchanged,
                verify_rotary_setup_chuck_matches_machine, verify_rotary_setup_post_is_4axis,
                verify_roughing_pocket_uses_material_preset, verify_setup_post_profile,
                verify_tool_absent_from_project, verify_vcarve_clearing_uses_material_preset,
                verify_workpiece_material,
            },
            sketches::{
                verify_distinct_sketch_count, verify_imported_sketch_scaled_regions,
                verify_op_clean, verify_sketch_circle_shifted, verify_sketch_custom_font_regions,
                verify_sketch_face_anchor, verify_sketch_fault_rejected,
                verify_sketch_has_closed_regions, verify_sketch_visibility,
                verify_sketches_unchanged, verify_two_circle_centroid_shifted_x,
                verify_two_circle_spacing_scaled,
            },
            tool_library::{
                verify_facing_op_up_to_date, verify_project_tool_diameter,
                verify_project_tool_flute_length, verify_project_tools_sorted,
                verify_tool_library_fault_rejected, verify_tool_library_unchanged,
                verify_tool_present_in_project, verify_tool_preset_rpm_and_feed,
                verify_vcarve_clearing_tool_is, verify_vcarve_op_dirty,
            },
        },
        params::{P57ProjectPropertyFault, P57SketchAuthoringFault, P57ToolLibraryFault},
    },
};

fn base_project() -> ProjectDocument {
    let mut proj = ProjectDocument::new("P57 Negative Test");
    let lib = default_starter_tool_library();
    let flat = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .expect("starter flat endmill");
    let vbit = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .cloned()
        .expect("starter chamfer/v-bit");
    let flat_id = flat.id.clone();
    let vbit_id = vbit.id.clone();
    proj.tools.push(flat);
    proj.tools.push(vbit);
    proj.tools.sort_by(|a, b| {
        a.tool_number
            .cmp(&b.tool_number)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    rough.tool_id = Some(flat_id.clone());
    rough.runtime_status = OperationStatus::Dirty;

    let mut vcarve = Operation::new("op_vcarve", "V-Carve", OperationKind::VCarve);
    vcarve.tool_id = Some(vbit_id);
    vcarve.strategy = Some(StrategyParams::VCarve(VCarveParams {
        clearing_tool_id: Some(flat_id),
        ..VCarveParams::default()
    }));
    vcarve.runtime_status = OperationStatus::Dirty;

    proj.setups[0].operations.push(rough);
    proj.setups[0].operations.push(vcarve);
    proj
}

#[test]
fn d7_project_properties_and_machine_swap_verifiers_reject_defects() {
    let mut proj = base_project();
    proj.machine_id = Some(CARVERA_MACHINE_ID.to_string());
    assert!(verify_project_machine_id(&proj, CARVERA_MACHINE_ID).is_ok());
    assert!(verify_project_machine_id(&proj, "milo-2.0").is_err());

    proj.setups[0].rotary.mode = RotaryDriveMode::Indexed3Plus1;
    proj.setups[0].post_profile = "carvera_4axis".to_string();
    proj.setups[0].rotary.chuck_diameter = ParamLength::from_mm(50.0);
    proj.setups[0].rotary.chuck_length = ParamLength::from_mm(20.0);
    assert!(verify_rotary_setup_post_is_4axis(&proj, 0).is_ok());
    assert!(verify_rotary_setup_chuck_matches_machine(&proj, 0, CARVERA_MACHINE_ID).is_ok());
    proj.setups[0].post_profile = "carvera".to_string();
    assert!(verify_rotary_setup_post_is_4axis(&proj, 0).is_err());
    proj.setups[0].rotary.chuck_diameter = ParamLength::from_mm(65.0);
    assert!(verify_rotary_setup_chuck_matches_machine(&proj, 0, CARVERA_MACHINE_ID).is_err());

    proj.setups[0].post_profile = "linuxcnc".to_string();
    assert!(verify_setup_post_profile(&proj, 0, "linuxcnc").is_ok());
    assert!(verify_setup_post_profile(&proj, 0, "carvera").is_err());

    proj.display_units = DisplayUnit::Inch;
    assert!(verify_display_units(&proj, DisplayUnit::Inch).is_ok());
    assert!(verify_display_units(&proj, DisplayUnit::Millimeter).is_err());

    let mut sk = SketchLayer::new("sk_unit", "Unit Expr", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "e1".to_string(),
        name: "R".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength {
                value_mm: 50.8,
                expr: Some("2".to_string()),
            },
            height: ParamLength {
                value_mm: 25.4,
                expr: Some("1".to_string()),
            },
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    proj.sketches.push(sk);
    assert!(verify_parametric_sketch_evaluated_in_inches(&proj, 0).is_ok());
    if let SketchEntity::Rectangle { ref mut width, .. } = proj.sketches[0].entities[0].entity {
        width.value_mm = 2.0; // stale mm value!
    }
    assert!(verify_parametric_sketch_evaluated_in_inches(&proj, 0).is_err());

    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    assert!(verify_workpiece_material(&proj, ALUMINUM_6061_T6_ID).is_ok());
    assert!(verify_workpiece_material(&proj, "brass-c360").is_err());

    proj.setups[0].operations[0].preset_id = Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string());
    assert!(verify_roughing_pocket_uses_material_preset(&proj, 0, ALUMINUM_6061_T6_ID).is_ok());
    proj.setups[0].operations[0].preset_id = None;
    assert!(verify_roughing_pocket_uses_material_preset(&proj, 0, ALUMINUM_6061_T6_ID).is_err());

    if let Some(StrategyParams::VCarve(ref mut vp)) = proj.setups[0].operations[1].strategy {
        vp.clearing_preset_id = Some(chip_tools::AUTO_MATERIAL_PRESET_ID.to_string());
    }
    assert!(verify_vcarve_clearing_uses_material_preset(&proj, 0, ALUMINUM_6061_T6_ID).is_ok());
    if let Some(StrategyParams::VCarve(ref mut vp)) = proj.setups[0].operations[1].strategy {
        vp.clearing_preset_id = None;
    }
    assert!(verify_vcarve_clearing_uses_material_preset(&proj, 0, ALUMINUM_6061_T6_ID).is_err());

    // Cutters still belong to starter library, not Carvera machine tools -> must fail.
    assert!(verify_ops_reference_target_machine_cutters(&proj, 0, CARVERA_MACHINE_ID).is_err());

    let flat_id = proj.setups[0].operations[0].tool_id.clone().unwrap().0;
    assert!(verify_op_tool_id(&proj, 0, 0, &flat_id).is_ok());
    assert!(verify_op_tool_id(&proj, 0, 0, "wrong_tool_id").is_err());
    assert!(verify_tool_absent_from_project(&proj, "removed_tool_id").is_ok());
    assert!(verify_tool_absent_from_project(&proj, &flat_id).is_err());

    assert!(verify_op_dirty(&proj, 0, 0, "roughing").is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_op_dirty(&proj, 0, 0, "roughing").is_err());

    let snap = P57ProjectPropsSnapshot::from_project(&proj);
    let mut mutated = snap.clone();
    mutated.project_name = "Mutated".to_string();
    let ok_obs = P57ProjectPropertyFaultObs {
        fault: P57ProjectPropertyFault::BlankProjectName,
        rejected: true,
        error_message: "project name cannot be blank".to_string(),
        before: snap.clone(),
        after: snap.clone(),
    };
    assert!(
        verify_project_property_fault_rejected(&ok_obs, P57ProjectPropertyFault::BlankProjectName)
            .is_ok()
    );
    assert!(verify_project_props_unchanged(&ok_obs).is_ok());

    let bad_obs = P57ProjectPropertyFaultObs {
        rejected: false,
        after: mutated,
        ..ok_obs
    };
    assert!(
        verify_project_property_fault_rejected(&bad_obs, P57ProjectPropertyFault::BlankProjectName)
            .is_err()
    );
    assert!(verify_project_props_unchanged(&bad_obs).is_err());
}

#[test]
fn d7_project_tool_library_verifiers_reject_defects() {
    let mut proj = base_project();
    let flat_id = proj.setups[0].operations[0].tool_id.clone().unwrap().0;
    let flat_dia = proj
        .tool(&ToolId(flat_id.clone()))
        .unwrap()
        .geometry
        .cutting_diameter_mm();
    let flat_flute = proj
        .tool(&ToolId(flat_id.clone()))
        .unwrap()
        .geometry
        .flute_length_mm();

    assert!(verify_project_tool_diameter(&proj, &flat_id, flat_dia).is_ok());
    assert!(verify_project_tool_diameter(&proj, &flat_id, flat_dia + 2.0).is_err());
    assert!(verify_project_tool_flute_length(&proj, &flat_id, flat_flute).is_ok());
    assert!(verify_project_tool_flute_length(&proj, &flat_id, flat_flute + 5.0).is_err());

    assert!(verify_project_tools_sorted(&proj).is_ok());
    proj.tools.reverse();
    if proj.tools.len() >= 2 && proj.tools[0].tool_number > proj.tools[1].tool_number {
        assert!(verify_project_tools_sorted(&proj).is_err());
    }
    proj.tools.sort_by(|a, b| {
        a.tool_number
            .cmp(&b.tool_number)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut face = Operation::new("op_face", "Face", OperationKind::Facing);
    face.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations.push(face);
    assert!(verify_facing_op_up_to_date(&proj, 0).is_ok());
    proj.setups[0].operations[2].runtime_status = OperationStatus::Dirty;
    assert!(verify_facing_op_up_to_date(&proj, 0).is_err());

    assert!(verify_vcarve_op_dirty(&proj, 0).is_ok());
    proj.setups[0].operations[1].runtime_status = OperationStatus::Clean;
    assert!(verify_vcarve_op_dirty(&proj, 0).is_err());

    assert!(verify_tool_present_in_project(&proj, &flat_id).is_ok());
    assert!(verify_tool_present_in_project(&proj, "missing_tool").is_err());
    assert!(verify_vcarve_clearing_tool_is(&proj, 0, Some(&flat_id)).is_ok());
    assert!(verify_vcarve_clearing_tool_is(&proj, 0, None).is_err());

    let mut preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "p57_test_preset",
        name: "Test",
        material: "Al 6061",
        diameter_mm: flat_dia,
        flutes: 3,
        surface_speed_m_min: 180.0,
        chipload_mm_tooth: 0.025,
        default_stepdown_mm: 2.0,
        default_stepover_mm: 2.0,
        coolant_override: None,
    });
    preset.spindle_rpm = 14_000.0;
    preset.cutting_feed_mm_min = 850.0;
    proj.tools
        .iter_mut()
        .find(|t| t.id.0 == flat_id)
        .unwrap()
        .presets
        .push(preset);
    assert!(
        verify_tool_preset_rpm_and_feed(&proj, &flat_id, "p57_test_preset", 14_000.0, 850.0)
            .is_ok()
    );
    assert!(
        verify_tool_preset_rpm_and_feed(&proj, &flat_id, "p57_test_preset", 12_000.0, 850.0)
            .is_err()
    );

    let ok_obs = P57ToolLibraryFaultObs {
        fault: P57ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce,
        rejected: true,
        error_message: "tool is in use by V-Carve clearing op; pass force=true".to_string(),
        before_tools: proj.tools.clone(),
        after_tools: proj.tools.clone(),
    };
    assert!(
        verify_tool_library_fault_rejected(
            &ok_obs,
            P57ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce
        )
        .is_ok()
    );
    assert!(verify_tool_library_unchanged(&ok_obs).is_ok());

    let mut mutated_tools = proj.tools.clone();
    mutated_tools.pop();
    let bad_obs = P57ToolLibraryFaultObs {
        rejected: false,
        after_tools: mutated_tools,
        ..ok_obs
    };
    assert!(
        verify_tool_library_fault_rejected(
            &bad_obs,
            P57ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce
        )
        .is_err()
    );
    assert!(verify_tool_library_unchanged(&bad_obs).is_err());
}

#[test]
fn d6_sketch_authoring_and_transform_verifiers_reject_defects() {
    let mut proj = base_project();
    let mut sk1 = SketchLayer::new("sk_1", "Sketch 1", "setup_1");
    sk1.entities.push(SketchEntityEntry {
        id: "e_rect".to_string(),
        name: "Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(30.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk1.rebuild_regions(None);
    let mut sk2 = SketchLayer::new("sk_2", "Sketch 2", "setup_1");
    sk2.entities.push(SketchEntityEntry {
        id: "e_c1".to_string(),
        name: "C1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(-5.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(10.0),
        },
    });
    sk2.entities.push(SketchEntityEntry {
        id: "e_c2".to_string(),
        name: "C2".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(25.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(10.0),
        },
    });
    sk2.rebuild_regions(None);
    proj.sketches.push(sk1);
    proj.sketches.push(sk2);

    assert!(verify_distinct_sketch_count(&proj, 2).is_ok());
    assert!(verify_distinct_sketch_count(&proj, 3).is_err());
    proj.sketches[1].id = "sk_1".to_string();
    assert!(verify_distinct_sketch_count(&proj, 2).is_err());
    proj.sketches[1].id = "sk_2".to_string();

    // 30x30 = 900 mm^2 = 20*20 * 1.5^2
    assert!(verify_imported_sketch_scaled_regions(&proj, 0, 1, 400.0, 1.5).is_ok());
    assert!(verify_imported_sketch_scaled_regions(&proj, 0, 1, 400.0, 2.0).is_err());

    // Custom font text regions check: without CustomFile text it must fail, with built font regions it passes.
    assert!(verify_sketch_custom_font_regions(&proj, 0).is_err());
    let mut fonts = chip_sketch::CustomFontMap::new();
    fonts.insert(
        "test.ttf".to_string(),
        std::sync::Arc::new(BUILTIN_DEJAVU_SANS_BOLD_TTF.to_vec()),
    );
    proj.sketches[0].entities.push(SketchEntityEntry {
        id: "e_txt".to_string(),
        name: "Text".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CAM".to_string(),
            font: SketchFontSource::CustomFile {
                path: "test.ttf".to_string(),
                sha256: String::new(),
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(14.0),
            ..SketchTextSpec::default()
        }),
    });
    // Dropping custom-font lettering regions (leaving only the 1 base rect region) must fail!
    proj.sketches[0].regions.truncate(1);
    assert!(verify_sketch_custom_font_regions(&proj, 0).is_err());
    proj.sketches[0].rebuild_regions(Some(&fonts));
    assert!(verify_sketch_custom_font_regions(&proj, 0).is_ok());

    // Circle shift + legacy center_xy normalization check
    assert!(verify_sketch_circle_shifted(&proj, 1, 0, [-10.0, -3.0], 5.0, 3.0).is_ok());
    assert!(verify_sketch_circle_shifted(&proj, 1, 0, [-10.0, -3.0], 8.0, 3.0).is_err());
    if let SketchEntity::Circle {
        ref mut center_xy, ..
    } = proj.sketches[1].entities[0].entity
    {
        *center_xy = Some(DVec2::new(-5.0, 0.0));
    }
    assert!(verify_sketch_circle_shifted(&proj, 1, 0, [-10.0, -3.0], 5.0, 3.0).is_err());
    if let SketchEntity::Circle {
        ref mut center_xy, ..
    } = proj.sketches[1].entities[0].entity
    {
        *center_xy = None;
    }

    // Two-circle spacing (30 mm = 20 * 1.5) & centroid X (10 mm = 0 + 10)
    assert!(verify_two_circle_spacing_scaled(&proj, 1, 20.0, 1.5).is_ok());
    assert!(verify_two_circle_spacing_scaled(&proj, 1, 20.0, 1.25).is_err());
    assert!(verify_two_circle_centroid_shifted_x(&proj, 1, 0.0, 10.0).is_ok());
    assert!(verify_two_circle_centroid_shifted_x(&proj, 1, 0.0, 5.0).is_err());

    // Planar face anchor check
    proj.sketches[0].anchor = SketchAnchor::PlanarFace {
        setup_id: "setup_1".to_string(),
        face_binding: SketchFaceBinding {
            last_face_index: 7,
            body_id: 0,
            normal_world: DVec3::new(0.0, 0.0, 1.0),
            centroid_world_mm: DVec3::new(0.0, 0.0, 10.0),
            area_mm2: 100.0,
            aabb_mm: Aabb3::new(DVec3::new(0.0, 0.0, 10.0), DVec3::new(10.0, 10.0, 10.0)),
        },
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };
    assert!(verify_sketch_face_anchor(&proj, 0, FaceId(7)).is_ok());
    assert!(verify_sketch_face_anchor(&proj, 0, FaceId(3)).is_err());

    // Visibility & Clean op preservation
    proj.sketches[0].visible = false;
    assert!(verify_sketch_visibility(&proj, 0, false).is_ok());
    assert!(verify_sketch_visibility(&proj, 0, true).is_err());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Clean;
    assert!(verify_op_clean(&proj, 0, 0, "contour").is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Dirty;
    assert!(verify_op_clean(&proj, 0, 0, "contour").is_err());

    assert!(verify_sketch_has_closed_regions(&proj, 1, 1).is_ok());
    proj.sketches[1].regions.clear();
    assert!(verify_sketch_has_closed_regions(&proj, 1, 1).is_err());

    let ok_obs = P57SketchFaultObs {
        fault: P57SketchAuthoringFault::ZeroLayerScaleFactor,
        rejected: true,
        error_message: "scale factor must be positive and non-zero".to_string(),
        before_sketches: proj.sketches.clone(),
        after_sketches: proj.sketches.clone(),
    };
    assert!(
        verify_sketch_fault_rejected(&ok_obs, P57SketchAuthoringFault::ZeroLayerScaleFactor)
            .is_ok()
    );
    assert!(verify_sketches_unchanged(&ok_obs).is_ok());

    let mut mutated_sketches = proj.sketches.clone();
    mutated_sketches.pop();
    let bad_obs = P57SketchFaultObs {
        rejected: false,
        after_sketches: mutated_sketches,
        ..ok_obs
    };
    assert!(
        verify_sketch_fault_rejected(&bad_obs, P57SketchAuthoringFault::ZeroLayerScaleFactor)
            .is_err()
    );
    assert!(verify_sketches_unchanged(&bad_obs).is_err());
}
