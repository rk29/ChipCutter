//! Driver-agnostic project property, machine swap, embedded tool library, and 2D sketch
//! builders & summary helpers shared across all 4 drivers.

use chip_cad::{CadDocument, FaceId};
use chip_cam::cad_binding_to_sketch_face;
use chip_machines::{MachineDefinition, resolve_machine_definition_in};
use chip_math::ParamLength;
use chip_project::{ProjectCommand, ProjectDocument, compute_sha256_hex};
use chip_sketch::{
    DxfImportOptions, FaceSketchOriginMode, SketchAnchor, SketchEntity, SketchEntityEntry,
    SketchFontSource, SketchLayer, SketchTextSpec, SketchTransform2D, SketchTransformAnchor,
    VectorImportUnits, import_dxf_bytes,
};
use chip_tools::{
    CuttingPreset, ProjectMaterialSelection, SurfaceSpeedPresetSpec, Tool,
    resolve_workpiece_material,
};

use crate::{driver::part_placement_types::P46SketchTransformReport, registry::StepError};

/// Resolves a built-in machine definition by ID.
pub(crate) fn resolve_builtin_machine(machine_id: &str) -> Result<MachineDefinition, StepError> {
    resolve_machine_definition_in(machine_id, None, None)
        .map_err(|e| StepError::Execution(format!("resolve machine '{machine_id}': {e}")))
}

/// Resolves a sketch index strictly by sketch ID.
pub(crate) fn find_sketch_idx(
    project: &ProjectDocument,
    sketch_id: &str,
) -> Result<usize, StepError> {
    project
        .sketches
        .iter()
        .position(|s| s.id == sketch_id)
        .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))
}

/// Builds a valid flat-endmill [`Tool`] for project tool library parity tests.
#[must_use]
pub(crate) fn build_project_flat_endmill(project: &ProjectDocument, diameter_mm: f64) -> Tool {
    let next_num = project
        .tools
        .iter()
        .map(|t| t.tool_number)
        .max()
        .unwrap_or(0)
        + 1;
    let flute_len = (diameter_mm * 3.0).max(10.0);
    crate::builders::tools::flat_endmill(&format!("p57_flat_t{next_num:02}"), next_num, diameter_mm)
        .name(format!("{diameter_mm:.2}mm Flat Endmill"))
        .flutes(3)
        .flute_length(flute_len)
        .overall_length((flute_len * 2.5).max(50.0))
        .stickout(flute_len + 4.0)
        .without_presets()
        .build()
}

/// Builds a validated [`CuttingPreset`] matching `rpm` and `feed_mm_min` on `tool`.
#[must_use]
pub(crate) fn build_project_cutting_preset(
    tool: &Tool,
    preset_id: &str,
    material_id: &str,
    rpm: f64,
    feed_mm_min: f64,
) -> CuttingPreset {
    let dia = tool.geometry.cutting_diameter_mm().max(1.0);
    let flutes = tool.geometry.flutes().max(1);
    let vc_m_min = (std::f64::consts::PI * dia * rpm) / 1000.0;
    let chipload = feed_mm_min / (rpm * f64::from(flutes));
    let mat_sel = ProjectMaterialSelection::builtin(material_id);
    let mat_label = resolve_workpiece_material(Some(&mat_sel)).name.to_string();
    let mut preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: preset_id,
        name: &format!("{mat_label} Preset"),
        material: &mat_label,
        diameter_mm: dia,
        flutes,
        surface_speed_m_min: vc_m_min,
        chipload_mm_tooth: chipload,
        default_stepdown_mm: (dia * 0.5).clamp(0.5, 4.0),
        default_stepover_mm: (dia * 0.4).clamp(0.5, 4.0),
        coolant_override: None,
    });
    preset.material_id = Some(material_id.to_string());
    preset.spindle_rpm = rpm;
    preset.cutting_feed_mm_min = feed_mm_min;
    preset
}

/// Builds a `SketchAnchor::PlanarFace` anchored to `target_face_id` on `cad_doc`.
pub(crate) fn build_planar_face_anchor(
    setup_id: &str,
    cad_doc: &CadDocument,
    target_face_id: u32,
) -> Result<SketchAnchor, StepError> {
    let binding = cad_doc.bind_face(FaceId(target_face_id)).ok_or_else(|| {
        StepError::Execution(format!("planar face #{target_face_id} not found in CAD"))
    })?;
    Ok(SketchAnchor::PlanarFace {
        setup_id: setup_id.to_string(),
        face_binding: cad_binding_to_sketch_face(&binding),
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    })
}

/// Imports DXF bytes into a fresh `SketchLayer` and returns an `AddSketch` command with initial scale.
pub(crate) fn build_scaled_dxf_add_sketch_cmd(
    setup_id: &str,
    dxf_bytes: &[u8],
    scale_factor: f64,
) -> Result<ProjectCommand, StepError> {
    let rep = import_dxf_bytes(
        dxf_bytes,
        &DxfImportOptions {
            sketch_id: String::new(),
            setup_id: setup_id.to_string(),
            units: VectorImportUnits::Millimeters,
            ..DxfImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("import DXF bytes: {e}")))?;
    let mut sketch = rep.sketch;
    sketch.id.clear();
    if sketch.name.trim().is_empty() {
        sketch.name = "Imported 2D Vector".to_string();
    }
    let transform = SketchTransform2D {
        scale_xy: (scale_factor, scale_factor),
        fit_width_mm: None,
        fit_height_mm: None,
        rotation_deg: 0.0,
        translate_mm: (0.0, 0.0),
        center_at_origin: false,
        anchor: SketchTransformAnchor::GroupCenter,
    };
    Ok(ProjectCommand::AddSketch {
        sketch: Box::new(sketch),
        initial_transform: Some(transform),
        undo_label: Some("Import 2D Vector".to_string()),
    })
}

/// Builds a custom-font outline text [`SketchEntityEntry`] referencing `font_path`.
#[must_use]
pub(crate) fn build_custom_font_text_entry(
    font_path: String,
    font_bytes: &[u8],
    cap_height_mm: f64,
) -> SketchEntityEntry {
    let sha256 = compute_sha256_hex(font_bytes);
    let spec = SketchTextSpec {
        content: "CAM".to_string(),
        font: SketchFontSource::CustomFile {
            path: font_path,
            sha256,
            face_index: 0,
        },
        cap_height: ParamLength::from_mm(cap_height_mm),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        ..SketchTextSpec::default()
    };
    SketchEntityEntry {
        id: String::new(),
        name: "Custom Font Text".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(spec),
    }
}

/// Summarizes a [`SketchLayer`]'s 2D bounding box, entity centers, and circle radii for
/// cross-surface transform verification.
#[must_use]
pub(crate) fn summarize_sketch(sk: &SketchLayer) -> P46SketchTransformReport {
    let (bbox_min_mm, bbox_max_mm) = sk.bounding_box_2d().map_or(([0.0, 0.0], [0.0, 0.0]), |bb| {
        ([bb.min.x, bb.min.y], [bb.max.x, bb.max.y])
    });
    let mut entity_centers = Vec::with_capacity(sk.entities.len());
    let mut circle_radii = Vec::new();
    for entry in &sk.entities {
        let c = match &entry.entity {
            SketchEntity::Circle {
                center_x,
                center_y,
                diameter,
                ..
            } => {
                circle_radii.push(diameter.value_mm * 0.5);
                [center_x.value_mm, center_y.value_mm]
            }
            SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => {
                [x.value_mm, y.value_mm]
            }
            SketchEntity::RegularPolygon {
                center_x, center_y, ..
            } => [center_x.value_mm, center_y.value_mm],
            SketchEntity::Text(t) => {
                let o = t.origin_mm();
                [o.x, o.y]
            }
            SketchEntity::PointPattern(pp) => {
                let holes = pp.evaluate_holes();
                if holes.is_empty() {
                    [0.0, 0.0]
                } else {
                    let sum = holes
                        .iter()
                        .fold(chip_math::DVec2::ZERO, |a, h| a + h.center_xy);
                    [sum.x / holes.len() as f64, sum.y / holes.len() as f64]
                }
            }
            SketchEntity::Polyline {
                polyline,
                translate_x,
                translate_y,
                ..
            } => {
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for seg in &polyline.segments {
                    for pt in [seg.start(), seg.end()] {
                        min_x = min_x.min(pt.x);
                        min_y = min_y.min(pt.y);
                        max_x = max_x.max(pt.x);
                        max_y = max_y.max(pt.y);
                    }
                }
                if min_x.is_finite() {
                    [
                        (min_x + max_x) * 0.5 + translate_x.value_mm,
                        (min_y + max_y) * 0.5 + translate_y.value_mm,
                    ]
                } else {
                    [translate_x.value_mm, translate_y.value_mm]
                }
            }
        };
        entity_centers.push(c);
    }
    P46SketchTransformReport {
        sketch_id: sk.id.clone(),
        bbox_min_mm,
        bbox_max_mm,
        entity_count: sk.entities.len(),
        region_count: sk.regions.len(),
        entity_centers,
        circle_radii,
    }
}
