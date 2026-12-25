//! Built-in showcase sample project builders demonstrating:
//! 1. [`build_vertical_wall_bar_rounding_project`] (`vertical-wall-bar-rounding`):
//!    Open 2D pocketing from single vertical faces (convex cylindrical bar-end rounding with
//!    `2D Adaptive` and vertical planar shoulder clearing with `2D Pocket` Contour Parallel).
//! 2. [`build_stl_prismatic_25d_project`] (`stl-prismatic-25d`):
//!    Pure-Rust STL/mesh 2.5D feature extraction driving `Facing`, `2D Adaptive` pocket clearing,
//!    `DrillBore` peck drilling, `HelicalBore` boring, and exact arc-preserving `Contour2D` with
//!    holding tabs directly on a watertight binary `.stl` with zero STEP B-Rep bodies.

use chip_cad::{CadDocument, ModelTransform, SurfaceKind};
use chip_cam::{
    AdaptiveClearingParams, ContourCompensation, DrillCycleKind, GeometrySelectionItem,
    HeightReference, HeightSpec, HoldingTabsConfig, HoleMachiningMode, Operation, OperationKind,
    PocketStrategyKind, StockConfig, StrategyParams, TabPlacementMode, TabProfileKind,
};
use chip_math::ParamLength;
use chip_project::{ModelEntry, ProjectDocument};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CutterGeometry, ProjectMaterialSelection, Tool,
    default_starter_tool_library,
};

use crate::best_preset_id_for_material;

fn find_tool_or_starter<F>(available_tools: &[Tool], pred: F, label: &str) -> Result<Tool, String>
where
    F: Fn(&Tool) -> bool,
{
    available_tools
        .iter()
        .find(|t| pred(t))
        .cloned()
        .or_else(|| {
            default_starter_tool_library()
                .tools
                .into_iter()
                .find(|t| pred(t))
        })
        .ok_or_else(|| format!("starter tool library missing {label}"))
}

fn resolve_flat_6mm(available_tools: &[Tool]) -> Result<Tool, String> {
    find_tool_or_starter(
        available_tools,
        |t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. } if (diameter_mm - 6.0).abs() < 0.1
            )
        },
        "6mm flat endmill",
    )
}

fn resolve_drill_6mm(available_tools: &[Tool]) -> Result<Tool, String> {
    find_tool_or_starter(
        available_tools,
        |t| {
            matches!(
                t.geometry,
                CutterGeometry::TwistDrill { diameter_mm, .. } if (diameter_mm - 6.0).abs() < 0.1
            )
        },
        "6mm drill",
    )
}

fn resolve_facemill(available_tools: &[Tool]) -> Result<Tool, String> {
    find_tool_or_starter(
        available_tools,
        |t| matches!(t.geometry, CutterGeometry::FaceMill { .. }),
        "face mill",
    )
}

fn relative_box_stock(side_mm: f64, top_mm: f64, bottom_mm: f64) -> StockConfig {
    StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(side_mm),
        side_neg_x: ParamLength::from_mm(side_mm),
        side_pos_y: ParamLength::from_mm(side_mm),
        side_neg_y: ParamLength::from_mm(side_mm),
        top_offset_z: ParamLength::from_mm(top_mm),
        bottom_offset_z: ParamLength::from_mm(bottom_mm),
        sheet_thickness_z: ParamLength::from_mm(0.0),
        round_increment_mm: None,
    }
}

/// Builds the **`vertical-wall-bar-rounding`** showcase project:
/// an `80 × 30 × 14 mm` 6061-T6 aluminum stepped rounded-end bar machined from saw-cut rectangular
/// bar stock using ONLY single vertical face selections:
/// - **Op 1 (`2D Adaptive`):** selects ONLY the single convex vertical cylindrical `+X` end face
///   (`R = 15 mm`, `Z ∈ [0, 14]`), automatically partitioning the XY stock half-space, entering
///   from free air, and tangentially overrunning both bar edges for zero corner cusps.
/// - **Op 2 (`2D Pocket`, Contour Parallel):** selects ONLY the single vertical planar `-X`
///   shoulder face (`X = 18 mm`, `Z ∈ [8, 14]`), clearing the `18 × 30 × 6 mm` air-side step
///   cleanly down to the shelf without gouging the bar.
pub fn build_vertical_wall_bar_rounding_project(
    doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> Result<ProjectDocument, String> {
    let flat_6mm = resolve_flat_6mm(available_tools)?;

    let mut proj = ProjectDocument::new("Vertical-Face Bar Rounding & Open Step");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    let mat = proj.effective_workpiece_material();

    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    }];
    proj.ensure_tool_embedded(&flat_6mm);

    // Exact 80 x 30 x 14 mm saw-cut rectangular bar stock matching the part bounding box.
    proj.setups[0].name = "Setup 1 (G54 — Rectangular Bar Stock)".to_string();
    proj.setups[0].stock = relative_box_stock(0.0, 0.0, 0.0);

    // Locate the single convex vertical cylindrical +X end face (R = 15 mm)
    let cyl_end_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    axis_dir,
                    radius_mm,
                    is_internal: false,
                    ..
                } if axis_dir.z.abs() > 0.99 && (radius_mm - 15.0).abs() < 0.2
            )
        })
        .ok_or_else(|| {
            "vertical-wall bar STEP missing R15 convex cylindrical end face".to_string()
        })?;
    let cyl_binding = doc
        .bind_face(cyl_end_face.id)
        .ok_or_else(|| "failed to bind R15 convex cylindrical end face".to_string())?;

    // Locate the single vertical planar shoulder face at X = 18.0 (normal -X, Z in [8..14])
    let shoulder_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.x < -0.99 && (origin_mm.x - 18.0).abs() < 0.1
            )
        })
        .ok_or_else(|| "vertical-wall bar STEP missing X=18 vertical shoulder face".to_string())?;
    let shoulder_binding = doc
        .bind_face(shoulder_face.id)
        .ok_or_else(|| "failed to bind X=18 vertical shoulder face".to_string())?;

    // Op 1: 2D Adaptive Open Pocket from the single convex cylindrical vertical end face
    let mut op_round_end = Operation::new_adaptive_2d(
        "op_round_bar_end",
        "Round +X Bar End (Single Convex Cylindrical Face)",
    );
    op_round_end.tool_id = Some(flat_6mm.id.clone());
    op_round_end.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
    op_round_end.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: cyl_binding,
    }];
    op_round_end.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_round_end.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_round_end.passes.multiple_depths = true;
    op_round_end.passes.max_stepdown = ParamLength::from_mm(3.5);
    op_round_end.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_round_end.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op_round_end.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(1.2),
            ..AdaptiveClearingParams::default()
        });
    }

    // Op 2: 2D Pocket (Contour Parallel) from the single vertical planar shoulder face
    let mut op_step_shoulder = Operation::new(
        "op_step_shoulder",
        "Clear -X Step Shoulder (Single Vertical Planar Face)",
        OperationKind::Pocket2D,
    );
    op_step_shoulder.tool_id = Some(flat_6mm.id.clone());
    op_step_shoulder.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
    op_step_shoulder.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: shoulder_binding,
    }];
    op_step_shoulder.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_step_shoulder.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_step_shoulder.passes.multiple_depths = true;
    op_step_shoulder.passes.max_stepdown = ParamLength::from_mm(2.0);
    op_step_shoulder.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_step_shoulder.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op_step_shoulder.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.7);
    }

    proj.setups[0].operations = vec![op_round_end, op_step_shoulder];
    Ok(proj)
}

/// Builds the **`stl-prismatic-25d`** showcase project:
/// a `96 × 60 × 14 mm` watertight binary `.stl` rounded-end mounting bracket (zero STEP B-Rep
/// bodies!) whose flat Z-planes, internal cylindrical holes, external rounded end, and exact
/// arc-preserving outer silhouette are extracted automatically by `chip-cad` and machined with
/// five fast 2.5D operations:
/// - **Op 1 (`Facing`):** skim `1.0 mm` top stock allowance down to the extracted flat STL deck.
/// - **Op 2 (`2D Adaptive`):** clear the recessed `30 × 36 × 6 mm` rectangular pocket selecting the
///   auto-detected flat Z-plane floor at `Z = 8.0 mm`.
/// - **Op 3 (`DrillBore` Deep Peck):** drill `2× Ø6.0 mm` auto-detected internal STL through-holes.
/// - **Op 4 (`DrillBore` Helical Bore):** helically bore the `Ø12.0 mm` auto-detected internal STL
///   pivot bore with inner-arc feed compensation and a floor cleanup pass.
/// - **Op 5 (`Contour2D` + Holding Tabs):** profile the exact arc-preserving STL outer silhouette
///   (`3` straight walls + `R30 mm` rounded nose emitting true `G2`/`G3` arcs) with `4` triangular
///   holding tabs.
pub fn build_stl_prismatic_25d_project(
    doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> Result<ProjectDocument, String> {
    let facemill = resolve_facemill(available_tools)?;
    let flat_6mm = resolve_flat_6mm(available_tools)?;
    let drill_6mm = resolve_drill_6mm(available_tools)?;

    let mut proj = ProjectDocument::new("Prismatic STL Bracket (2.5D Feature Extraction)");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    let mat = proj.effective_workpiece_material();

    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    }];
    proj.ensure_tool_embedded(&facemill);
    proj.ensure_tool_embedded(&flat_6mm);
    proj.ensure_tool_embedded(&drill_6mm);

    proj.setups[0].name = "Setup 1 (G54 — Prismatic STL 2.5D)".to_string();
    proj.setups[0].stock = relative_box_stock(3.0, 1.0, 0.0);

    // 1. Auto-detected recessed pocket floor plane (Z = 8.0 mm, normal +Z)
    let pocket_floor = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && (origin_mm.z - 8.0).abs() < 0.15
            )
        })
        .ok_or_else(|| {
            "STL prismatic bracket missing extracted Z=8 pocket floor face".to_string()
        })?;
    let pocket_binding = doc
        .bind_face(pocket_floor.id)
        .ok_or_else(|| "failed to bind extracted STL pocket floor face".to_string())?;

    // 2. Auto-detected 2x Ø6.0 mm (R = 3.0 mm) internal cylindrical mounting through-holes
    let mut holes_6mm = Vec::new();
    for face in &doc.faces {
        if let SurfaceKind::Cylinder {
            axis_dir,
            radius_mm,
            is_internal: true,
            ..
        } = face.surface
            && axis_dir.z.abs() > 0.99
            && (radius_mm - 3.0).abs() < 0.15
            && let Some(binding) = doc.bind_face(face.id)
        {
            holes_6mm.push(GeometrySelectionItem::CylindricalHole { binding });
        }
    }
    if holes_6mm.len() != 2 {
        return Err(format!(
            "STL prismatic bracket expected 2 extracted Ø6mm internal holes, found {}",
            holes_6mm.len()
        ));
    }

    // 3. Auto-detected 1x Ø12.0 mm (R = 6.0 mm) internal cylindrical pivot through-bore
    let mut bore_12mm = Vec::new();
    for face in &doc.faces {
        if let SurfaceKind::Cylinder {
            axis_dir,
            radius_mm,
            is_internal: true,
            ..
        } = face.surface
            && axis_dir.z.abs() > 0.99
            && (radius_mm - 6.0).abs() < 0.15
            && let Some(binding) = doc.bind_face(face.id)
        {
            bore_12mm.push(GeometrySelectionItem::CylindricalHole { binding });
        }
    }
    if bore_12mm.len() != 1 {
        return Err(format!(
            "STL prismatic bracket expected 1 extracted Ø12mm internal bore, found {}",
            bore_12mm.len()
        ));
    }

    // Op 1: Facing top deck (1.0 mm stock allowance -> ModelTop)
    let mut op_face = Operation::new(
        "op_face_stl_top",
        "Face Top Deck (STL Z-Plane)",
        OperationKind::Facing,
    );
    op_face.tool_id = Some(facemill.id.clone());
    op_face.preset_id = best_preset_id_for_material(&facemill, &mat);
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_face.passes.multiple_depths = true;
    op_face.passes.max_stepdown = ParamLength::from_mm(0.5);

    // Op 2: 2D Adaptive clearing on the auto-detected STL recessed pocket floor (Z = 8 mm)
    let mut op_pocket = Operation::new_adaptive_2d(
        "op_pocket_stl_cavity",
        "Pocket Recessed Cavity (STL Floor Plane)",
    );
    op_pocket.tool_id = Some(flat_6mm.id.clone());
    op_pocket.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
    op_pocket.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: pocket_binding,
    }];
    op_pocket.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_pocket.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_pocket.passes.multiple_depths = true;
    op_pocket.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_pocket.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_pocket.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op_pocket.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(1.2),
            ..AdaptiveClearingParams::default()
        });
    }

    // Op 3: Drill 2x Ø6.0 mm auto-detected internal STL through-holes
    let mut op_drill = Operation::new(
        "op_drill_stl_mount_holes",
        "Drill 2x Ø6mm Mounting Holes (STL Cylinders)",
        OperationKind::DrillBore,
    );
    op_drill.tool_id = Some(drill_6mm.id.clone());
    op_drill.preset_id = best_preset_id_for_material(&drill_6mm, &mat);
    op_drill.selections = holes_6mm;
    op_drill.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_drill.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::DrillBore(p) = op_drill.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::DeepPeck;
        p.peck_depth = ParamLength::from_mm(3.0);
        p.tip_breakthrough = true;
        p.breakthrough_extra = ParamLength::from_mm(0.5);
    }

    // Op 4: Helical Bore Ø12.0 mm auto-detected internal STL pivot bore
    let mut op_bore = Operation::new(
        "op_bore_stl_pivot",
        "Helical Bore Ø12mm Pivot Hole (STL Cylinder)",
        OperationKind::DrillBore,
    );
    op_bore.tool_id = Some(flat_6mm.id.clone());
    op_bore.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
    op_bore.selections = bore_12mm;
    op_bore.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_bore.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::DrillBore(p) = op_bore.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_pitch_per_rev = Some(ParamLength::from_mm(1.0));
        p.tip_breakthrough = false;
        p.bore_inner_arc_feed_comp = true;
        p.bore_finish_pass = true;
    }

    // Op 5: 2D Contour + Holding Tabs on the exact arc-preserving STL outer silhouette
    let mut op_contour = Operation::new(
        "op_contour_stl_outer",
        "Outer Silhouette + Tabs (Arc-Preserving STL)",
        OperationKind::Contour2D,
    );
    op_contour.tool_id = Some(flat_6mm.id.clone());
    op_contour.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
    op_contour.selections = vec![GeometrySelectionItem::PartOuterSilhouettes {
        part_keys: Vec::new(),
    }];
    op_contour.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_contour.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_contour.passes.multiple_depths = true;
    op_contour.passes.max_stepdown = ParamLength::from_mm(2.0);
    op_contour.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_contour.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Contour2D(c) = op_contour.strategy_mut() {
        c.compensation = ContourCompensation::LeftClimb;
        c.tabs = HoldingTabsConfig {
            enabled: true,
            placement: TabPlacementMode::Automatic {
                count: 4,
                by_spacing: false,
                target_spacing: ParamLength::from_mm(50.0),
            },
            manual_anchors: Vec::new(),
            profile: TabProfileKind::Triangular {
                ramp_angle_deg: 25.0,
            },
            width: ParamLength::from_mm(8.0),
            height: ParamLength::from_mm(2.5),
            shared_tabs: false,
            shared_tab_max_gap_mm: None,
        };
    }

    proj.setups[0].operations = vec![op_face, op_pocket, op_drill, op_bore, op_contour];
    Ok(proj)
}
