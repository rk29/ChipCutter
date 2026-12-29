//! Built-in showcase sample project builders demonstrating 2D true-shape sheet nesting,
//! parametric part patterning (`Mirror`, `Rectangular2D`, `Polar2D`), and shared holding-tab
//! bridges across multi-instance setups:
//!
//! 1. [`build_sheet_nesting_shared_tabs_project`] (`sheet-nesting-shared-tabs`)
//! 2. [`build_mirrored_pair_brackets_project`] (`mirrored-pair-brackets`)
//! 3. [`build_batch_rectangular_array_project`] (`batch-rectangular-array`)
//! 4. [`build_polar_radial_array_project`] (`polar-radial-array`)

use std::collections::BTreeMap;

use chip_cad::{CadDocument, ModelTransform, SurfaceKind, load_model_bytes_cad_doc};
use chip_cam::{
    ContourCompensation, GeometrySelectionItem, GrainDirectionRule, HeightReference, HeightSpec,
    HoldingTabsConfig, MirrorPlane, Operation, OperationKind, PartPatternSpec, PartSelector,
    SheetNestQuantity, SheetNestSpec, StockConfig, StrategyParams, TabPlacementMode,
    TabProfileKind,
};
use chip_fixtures::{format_builtin_sample_uri, sample_nested_tapered_rib_step_bytes};
use chip_math::ParamLength;
use chip_project::{
    ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, QueryContext, compute_sha256_hex,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CutterGeometry, HARDWOOD_PLYWOOD_ID, ProjectMaterialSelection, Tool,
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

/// Collects deterministic part-local `GeometrySelectionItem::PlanarFace` bindings for every upward
/// planar pocket floor sitting at `z_floor_mm` on `model_id` (which automatically expand across
/// every patterned/mirrored/nested instance of `model_id` during Setup extraction!).
fn collect_pocket_floor_selections(
    part_doc: &CadDocument,
    model_id: &str,
    z_floor_mm: f64,
) -> Vec<GeometrySelectionItem> {
    let mut out = Vec::new();
    for face in &part_doc.faces {
        if let SurfaceKind::Plane { origin_mm, normal } = face.surface
            && normal.z > 0.99
            && (origin_mm.z - z_floor_mm).abs() < 0.05
            && let Some(binding) = part_doc.bind_face_for_model(Some(model_id), face.id)
        {
            out.push(GeometrySelectionItem::PlanarFace { binding });
        }
    }
    out
}

/// Collects deterministic part-local `GeometrySelectionItem::CylindricalHole` bindings for every
/// vertical internal cylindrical hole of radius `radius_mm` on `model_id` (which automatically
/// expand across every patterned/mirrored/nested instance of `model_id` during Setup extraction!).
fn collect_vertical_hole_selections(
    part_doc: &CadDocument,
    model_id: &str,
    radius_mm: f64,
) -> Vec<GeometrySelectionItem> {
    let mut out = Vec::new();
    for face in &part_doc.faces {
        if let SurfaceKind::Cylinder {
            axis_dir,
            radius_mm: r,
            is_internal: true,
            ..
        } = face.surface
            && axis_dir.z.abs() > 0.99
            && (r - radius_mm).abs() < 0.05
            && let Some(binding) = part_doc.bind_face_for_model(Some(model_id), face.id)
        {
            out.push(GeometrySelectionItem::CylindricalHole { binding });
        }
    }
    out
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

struct ContourTabSpec {
    stepdown_mm: f64,
    tab_count: u32,
    tab_width_mm: f64,
    tab_height_mm: f64,
    shared_tabs: bool,
}

fn build_contour_with_tabs_op(
    id: &str,
    name: &str,
    flat_6mm: &Tool,
    mat: &chip_tools::WorkpieceMaterialProfile,
    spec: ContourTabSpec,
) -> Operation {
    let mut op = Operation::new(id, name, OperationKind::Contour2D);
    op.tool_id = Some(flat_6mm.id.clone());
    op.preset_id = best_preset_id_for_material(flat_6mm, mat);
    op.selections = vec![GeometrySelectionItem::PartOuterSilhouettes {
        part_keys: Vec::new(),
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(spec.stepdown_mm);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Contour2D(c) = op.strategy_mut() {
        c.compensation = ContourCompensation::LeftClimb;
        c.tabs = HoldingTabsConfig {
            enabled: true,
            placement: TabPlacementMode::Automatic {
                count: spec.tab_count,
                by_spacing: false,
                target_spacing: ParamLength::from_mm(50.0),
            },
            manual_anchors: Vec::new(),
            profile: TabProfileKind::Rectangular,
            width: ParamLength::from_mm(spec.tab_width_mm),
            height: ParamLength::from_mm(spec.tab_height_mm),
            shared_tabs: spec.shared_tabs,
            shared_tab_max_gap_mm: None,
        };
    }
    op
}

/// Builds the **`sheet-nesting-shared-tabs`** showcase sample:
/// 2D true-shape plywood sheet nesting (`2×` asymmetric L-gussets + `3×` tapered ribs) with
/// `GrainParallel0Or180` grain lock, synchronized `12 mm` Baltic Birch sheet stock, mounting hole
/// drilling, gusset lightening pockets, and `Contour2D` (`PartOuterSilhouettes`) shared holding
/// bridges connecting neighboring nested parts.
pub fn build_sheet_nesting_shared_tabs_project(
    gusset_doc: &CadDocument,
    gusset_model_path: String,
    gusset_sha256_hex: &str,
    available_tools: &[Tool],
) -> Result<ProjectDocument, String> {
    let mut proj = ProjectDocument::new("Nested Plywood Gusset & Rib Sheet");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(HARDWOOD_PLYWOOD_ID));

    let rib_bytes = sample_nested_tapered_rib_step_bytes().map_err(|e| e.to_string())?;
    let rib_sha = compute_sha256_hex(&rib_bytes);
    let rib_uri = format_builtin_sample_uri("sheet-nesting-shared-tabs", "sheet_tapered_rib.step");
    let rib_doc =
        load_model_bytes_cad_doc("sheet_tapered_rib.step", &rib_bytes, None).map_err(|e| {
            format!(
                "failed to load companion sheet_tapered_rib.step for sheet-nesting-shared-tabs: {e}"
            )
        })?;

    proj.models = vec![
        ModelEntry {
            id: "model_1".to_string(),
            path: gusset_model_path,
            sha256: gusset_sha256_hex.to_string(),
            role: Default::default(),
            unit_override: None,
            transform: ModelTransform::IDENTITY,
        },
        ModelEntry {
            id: "model_2".to_string(),
            path: rib_uri,
            sha256: rib_sha,
            role: Default::default(),
            unit_override: None,
            transform: ModelTransform::IDENTITY,
        },
    ];

    let flat_6mm = resolve_flat_6mm(available_tools)?;
    let drill_6mm = resolve_drill_6mm(available_tools)?;
    proj.ensure_tool_embedded(&flat_6mm);
    proj.ensure_tool_embedded(&drill_6mm);

    proj.setups[0].name = "Setup 1 — 12mm Baltic Birch Nested Sheet".to_string();

    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), gusset_doc.clone());
    part_cads.insert("model_2".to_string(), rib_doc.clone());

    let nest_spec = SheetNestSpec {
        sheet_width_mm: 220.0,
        sheet_height_mm: 106.0,
        border_margin_mm: 10.0,
        part_spacing_mm: 7.0,
        tool_diameter_mm: Some(6.0),
        grain_rule: GrainDirectionRule::GrainParallel0Or180,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![
            SheetNestQuantity {
                part: PartSelector::whole_model("model_1"),
                quantity: 2,
            },
            SheetNestQuantity {
                part: PartSelector::whole_model("model_2"),
                quantity: 3,
            },
        ],
    };

    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let _nest_outcome = session
        .execute_with_context(
            ProjectCommand::NestSetupSheet {
                setup_idx: 0,
                spec: Box::new(nest_spec),
            },
            &ctx,
        )
        .map_err(|e| format!("sheet-nesting-shared-tabs NestSetupSheet failed: {e}"))?;
    let mut proj = session.into_document();

    let mat = proj.effective_workpiece_material();

    // Op 1: Drill all 10x Ø6.3mm M6 clearance holes across both gussets (2×2) and all 3 ribs (3×2)
    let mut hole_sels = collect_vertical_hole_selections(gusset_doc, "model_1", 3.15);
    hole_sels.extend(collect_vertical_hole_selections(&rib_doc, "model_2", 3.15));
    if !hole_sels.is_empty() {
        let mut op_drill = Operation::new(
            "op_1_drill_holes",
            "10x Ø6mm Mounting Holes (All Nested Parts)",
            OperationKind::DrillBore,
        );
        op_drill.tool_id = Some(drill_6mm.id.clone());
        op_drill.preset_id = best_preset_id_for_material(&drill_6mm, &mat);
        op_drill.selections = hole_sels;
        proj.setups[0].operations.push(op_drill);
    }

    // Op 2: Pocket lightening recesses on both nested L-gussets (floor at Z = 6.0 mm)
    let pocket_sels = collect_pocket_floor_selections(gusset_doc, "model_1", 6.0);
    if !pocket_sels.is_empty() {
        let mut op_pkt = Operation::new(
            "op_2_gusset_pockets",
            "Gusset Lightening Pockets (2x)",
            OperationKind::Pocket2D,
        );
        op_pkt.tool_id = Some(flat_6mm.id.clone());
        op_pkt.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
        op_pkt.selections = pocket_sels;
        op_pkt.passes.multiple_depths = true;
        op_pkt.passes.max_stepdown = ParamLength::from_mm(3.0);
        op_pkt.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op_pkt.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        proj.setups[0].operations.push(op_pkt);
    }

    // Op 3: Outer silhouette cutout with shared holding bridges between neighboring parts
    let op_contour = build_contour_with_tabs_op(
        "op_3_nested_contour",
        "Outer Silhouettes + Shared Holding Tabs",
        &flat_6mm,
        &mat,
        ContourTabSpec {
            stepdown_mm: 4.0,
            tab_count: 3,
            tab_width_mm: 6.0,
            tab_height_mm: 2.5,
            shared_tabs: true,
        },
    );
    proj.setups[0].operations.push(op_contour);

    Ok(proj)
}

/// Builds the **`mirrored-pair-brackets`** showcase sample:
/// 6061-T6 aluminum handed mounting bracket mirrored across the YZ plane (`x = -3.5 mm`) into a
/// Left/Right opposite-handed pair separated by a `7.0 mm` channel for shared holding bridges.
pub fn build_mirrored_pair_brackets_project(
    bracket_doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> Result<ProjectDocument, String> {
    let mut proj = ProjectDocument::new("Left/Right Mirrored Bracket Pair");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    }];

    let facemill = resolve_facemill(available_tools)?;
    let flat_6mm = resolve_flat_6mm(available_tools)?;
    let drill_6mm = resolve_drill_6mm(available_tools)?;
    proj.ensure_tool_embedded(&facemill);
    proj.ensure_tool_embedded(&flat_6mm);
    proj.ensure_tool_embedded(&drill_6mm);

    proj.setups[0].name = "Setup 1 — L/R Mirrored Brackets (6061-T6)".to_string();
    proj.setups[0].stock = relative_box_stock(8.0, 1.0, 0.0);

    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), bracket_doc.clone());

    let mirror_spec = PartPatternSpec::Mirror {
        pattern_id: "pat_mirror_lr".to_string(),
        source: PartSelector::whole_model("model_1"),
        plane: MirrorPlane::Yz,
        offset_mm: -3.5,
        keep_original: true,
    };
    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let _rep = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: vec![mirror_spec],
                undo_label: None,
            },
            &ctx,
        )
        .map_err(|e| format!("mirrored-pair-brackets ApplyPartPattern failed: {e}"))?;
    let mut proj = session.into_document();

    let mat = proj.effective_workpiece_material();

    // Op 1: Face top stock across both L/R brackets
    let mut op_face = Operation::new("op_1_face", "Face Plate Top (1.0mm)", OperationKind::Facing);
    op_face.tool_id = Some(facemill.id.clone());
    op_face.preset_id = best_preset_id_for_material(&facemill, &mat);
    op_face.passes.multiple_depths = true;
    op_face.passes.max_stepdown = ParamLength::from_mm(0.5);
    proj.setups[0].operations.push(op_face);

    // Op 2: Pocket both L/R bracket recesses (proving B-Rep binding on mirrored det=-1 solid)
    let pocket_sels = collect_pocket_floor_selections(bracket_doc, "model_1", 7.0);
    if !pocket_sels.is_empty() {
        let mut op_pkt = Operation::new(
            "op_2_pockets",
            "Lightening Pockets (L/R Pair)",
            OperationKind::Pocket2D,
        );
        op_pkt.tool_id = Some(flat_6mm.id.clone());
        op_pkt.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
        op_pkt.selections = pocket_sels;
        op_pkt.passes.multiple_depths = true;
        op_pkt.passes.max_stepdown = ParamLength::from_mm(2.5);
        op_pkt.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op_pkt.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        proj.setups[0].operations.push(op_pkt);
    }

    // Op 3: Drill all 4x Ø6.3mm mounting holes across both brackets
    let hole_sels = collect_vertical_hole_selections(bracket_doc, "model_1", 3.15);
    if !hole_sels.is_empty() {
        let mut op_drill = Operation::new(
            "op_3_drill",
            "4x Ø6mm Mounting Holes (L/R Pair)",
            OperationKind::DrillBore,
        );
        op_drill.tool_id = Some(drill_6mm.id.clone());
        op_drill.preset_id = best_preset_id_for_material(&drill_6mm, &mat);
        op_drill.selections = hole_sels;
        proj.setups[0].operations.push(op_drill);
    }

    // Op 4: Outer silhouette cutout with shared holding bridge across the 7mm spine channel
    let op_contour = build_contour_with_tabs_op(
        "op_4_contour_shared_tabs",
        "Outer Profiles + Shared Bridge Tabs",
        &flat_6mm,
        &mat,
        ContourTabSpec {
            stepdown_mm: 3.0,
            tab_count: 4,
            tab_width_mm: 6.0,
            tab_height_mm: 2.0,
            shared_tabs: true,
        },
    );
    proj.setups[0].operations.push(op_contour);

    Ok(proj)
}

/// Builds the **`batch-rectangular-array`** showcase sample:
/// 6-up (`3 × 2`) rectangular batch array of `44 × 32 × 10 mm` 6061-T6 clamp plates spaced on
/// `51 × 39 mm` pitch (`7.0 mm` channel gap) with Facing, batch pocketing, 12× hole drilling, and
/// `Contour2D` shared holding bridges linking adjacent rows and columns.
pub fn build_batch_rectangular_array_project(
    clamp_doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> Result<ProjectDocument, String> {
    let mut proj = ProjectDocument::new("Multi-Up Batch Plate (3×2 Rectangular Array)");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    }];

    let facemill = resolve_facemill(available_tools)?;
    let flat_6mm = resolve_flat_6mm(available_tools)?;
    let drill_6mm = resolve_drill_6mm(available_tools)?;
    proj.ensure_tool_embedded(&facemill);
    proj.ensure_tool_embedded(&flat_6mm);
    proj.ensure_tool_embedded(&drill_6mm);

    proj.setups[0].name = "Setup 1 — 6-Up Batch Plate (3×2 Array)".to_string();
    proj.setups[0].stock = relative_box_stock(8.0, 1.0, 0.0);

    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), clamp_doc.clone());

    let rect_spec = PartPatternSpec::Rectangular2D {
        pattern_id: "pat_rect_3x2".to_string(),
        source: PartSelector::whole_model("model_1"),
        count_x: 3,
        count_y: 2,
        spacing_x_mm: 51.0,
        spacing_y_mm: 39.0,
        alternating_mirror_x: false,
    };
    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let _rep = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: vec![rect_spec],
                undo_label: None,
            },
            &ctx,
        )
        .map_err(|e| format!("batch-rectangular-array ApplyPartPattern failed: {e}"))?;
    let mut proj = session.into_document();

    let mat = proj.effective_workpiece_material();

    // Op 1: Face entire 6-up batch billet
    let mut op_face = Operation::new("op_1_face", "Face 6-Up Batch Billet", OperationKind::Facing);
    op_face.tool_id = Some(facemill.id.clone());
    op_face.preset_id = best_preset_id_for_material(&facemill, &mat);
    op_face.passes.multiple_depths = true;
    op_face.passes.max_stepdown = ParamLength::from_mm(0.5);
    proj.setups[0].operations.push(op_face);

    // Op 2: Pocket all 6 center recesses (floor at Z = 5.5 mm)
    let pocket_sels = collect_pocket_floor_selections(clamp_doc, "model_1", 5.5);
    if !pocket_sels.is_empty() {
        let mut op_pkt = Operation::new(
            "op_2_pockets",
            "6x Center Pockets (Batch)",
            OperationKind::Pocket2D,
        );
        op_pkt.tool_id = Some(flat_6mm.id.clone());
        op_pkt.preset_id = best_preset_id_for_material(&flat_6mm, &mat);
        op_pkt.selections = pocket_sels;
        op_pkt.passes.multiple_depths = true;
        op_pkt.passes.max_stepdown = ParamLength::from_mm(2.25);
        op_pkt.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op_pkt.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        proj.setups[0].operations.push(op_pkt);
    }

    // Op 3: Drill all 12x Ø6.3mm mounting holes across the 6 plates
    let hole_sels = collect_vertical_hole_selections(clamp_doc, "model_1", 3.15);
    if !hole_sels.is_empty() {
        let mut op_drill = Operation::new(
            "op_3_drill",
            "12x Ø6mm Mounting Holes (Batch)",
            OperationKind::DrillBore,
        );
        op_drill.tool_id = Some(drill_6mm.id.clone());
        op_drill.preset_id = best_preset_id_for_material(&drill_6mm, &mat);
        op_drill.selections = hole_sels;
        proj.setups[0].operations.push(op_drill);
    }

    // Op 4: Outer silhouette cutout with shared holding bridges linking adjacent rows/columns
    let op_contour = build_contour_with_tabs_op(
        "op_4_contour_shared_tabs",
        "6x Outer Contours + Shared Bridges",
        &flat_6mm,
        &mat,
        ContourTabSpec {
            stepdown_mm: 2.5,
            tab_count: 4,
            tab_width_mm: 6.0,
            tab_height_mm: 2.0,
            shared_tabs: true,
        },
    );
    proj.setups[0].operations.push(op_contour);

    Ok(proj)
}

/// Builds the **`polar-radial-array`** showcase sample:
/// 6-up (`60°` polar array, `rotate_instances = true`) radial clamp lugs machined from a single
/// 6061-T6 aluminum plate with Facing, Ø88 mm bolt-circle drilling, and radial `Contour2D`
/// (`PartOuterSilhouettes`) profiling with holding tabs.
pub fn build_polar_radial_array_project(
    lug_doc: &CadDocument,
    model_path: String,
    sha256_hex: &str,
    available_tools: &[Tool],
) -> Result<ProjectDocument, String> {
    let mut proj = ProjectDocument::new("Radial Clamp Lugs (6× Polar Array)");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    proj.models = vec![ModelEntry {
        id: "model_1".to_string(),
        path: model_path,
        sha256: sha256_hex.to_string(),
        role: Default::default(),
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    }];

    let facemill = resolve_facemill(available_tools)?;
    let flat_6mm = resolve_flat_6mm(available_tools)?;
    let drill_6mm = resolve_drill_6mm(available_tools)?;
    proj.ensure_tool_embedded(&facemill);
    proj.ensure_tool_embedded(&flat_6mm);
    proj.ensure_tool_embedded(&drill_6mm);

    proj.setups[0].name = "Setup 1 — 6× Polar Radial Clamp Lugs".to_string();
    proj.setups[0].stock = relative_box_stock(8.0, 1.0, 0.0);

    let mut part_cads = BTreeMap::new();
    part_cads.insert("model_1".to_string(), lug_doc.clone());

    let polar_spec = PartPatternSpec::Polar2D {
        pattern_id: "pat_polar_6x".to_string(),
        source: PartSelector::whole_model("model_1"),
        count: 6,
        center_xy_mm: [0.0, 0.0],
        radius_mm: 41.0,
        start_angle_deg: 0.0,
        sweep_deg: 360.0,
        rotate_instances: true,
    };
    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let _rep = session
        .execute_with_context(
            ProjectCommand::ApplyPartPattern {
                setup_idx: 0,
                specs: vec![polar_spec],
                undo_label: None,
            },
            &ctx,
        )
        .map_err(|e| format!("polar-radial-array ApplyPartPattern failed: {e}"))?;
    let mut proj = session.into_document();

    let mat = proj.effective_workpiece_material();

    // Op 1: Face top of square plate blank
    let mut op_face = Operation::new("op_1_face", "Face Plate Top (1.0mm)", OperationKind::Facing);
    op_face.tool_id = Some(facemill.id.clone());
    op_face.preset_id = best_preset_id_for_material(&facemill, &mat);
    op_face.passes.multiple_depths = true;
    op_face.passes.max_stepdown = ParamLength::from_mm(0.5);
    proj.setups[0].operations.push(op_face);

    // Op 2: Drill 6x Ø6.3mm holes on Ø88mm bolt circle
    let hole_sels = collect_vertical_hole_selections(lug_doc, "model_1", 3.15);
    if !hole_sels.is_empty() {
        let mut op_drill = Operation::new(
            "op_2_bolt_circle",
            "6x Ø6mm Radial Bolt Circle",
            OperationKind::DrillBore,
        );
        op_drill.tool_id = Some(drill_6mm.id.clone());
        op_drill.preset_id = best_preset_id_for_material(&drill_6mm, &mat);
        op_drill.selections = hole_sels;
        proj.setups[0].operations.push(op_drill);
    }

    // Op 3: Outer radial lug contours + holding tabs
    let op_contour = build_contour_with_tabs_op(
        "op_3_radial_contours",
        "6x Radial Lug Contours + Holding Tabs",
        &flat_6mm,
        &mat,
        ContourTabSpec {
            stepdown_mm: 2.5,
            tab_count: 3,
            tab_width_mm: 6.0,
            tab_height_mm: 2.0,
            shared_tabs: false,
        },
    );
    proj.setups[0].operations.push(op_contour);

    Ok(proj)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chip_project::{ProjectSession, ToolpathCache, load_project_part_cads};

    use crate::{SampleBuildContext, SampleId};

    fn build_and_generate(id: SampleId) -> (chip_project::ProjectDocument, ToolpathCache) {
        let spec = id.spec();
        let bytes = id
            .generate_asset_bytes()
            .unwrap()
            .expect("STEP bytes for nesting/pattern showcase sample");
        let sha = compute_sha256_hex(&bytes);
        let doc = load_model_bytes_cad_doc(spec.default_filename, &bytes, None).unwrap();
        let tools = default_starter_tool_library().tools;
        let proj = id
            .build_project(&SampleBuildContext {
                doc: Some(&doc),
                topo: None,
                asset_path: None,
                sha256_hex: &sha,
                available_tools: &tools,
                empty_project: false,
            })
            .unwrap();
        let part_cads = load_project_part_cads(&proj, None).unwrap();
        let mut cache = ToolpathCache::new(32);
        let mut session = ProjectSession::new(proj);
        let rep = session.generate_blocking_with_parts(&part_cads, None, &mut cache, 1);
        let proj = session.into_document();
        assert!(
            rep.is_ok(),
            "sample '{}' generation failed: {:?}",
            spec.canonical_slug,
            rep.errors
        );
        (proj, cache)
    }

    #[test]
    fn sheet_nesting_shared_tabs_nests_5_parts_and_emits_shared_bridges() {
        let (proj, cache) = build_and_generate(SampleId::SheetNestingSharedTabs);
        let setup = &proj.setups[0];
        assert!(
            setup.sheet_nest.is_some(),
            "sheet-nesting-shared-tabs must populate setup.sheet_nest"
        );
        assert_eq!(setup.part_placements.len(), 5, "2 gussets + 3 ribs = 5");
        assert_eq!(setup.operations.len(), 3);
        let (_, tp) = cache
            .get_for_operation(&proj, 0, 2, 1)
            .expect("contour toolpath cached");
        let shared_count = tp
            .tab_markers_wcs
            .iter()
            .filter(|m| m.is_shared_bridge)
            .count();
        assert!(
            shared_count > 0,
            "sheet-nesting-shared-tabs must emit > 0 shared-bridge TabMarker3D entries (all markers: {})",
            tp.tab_markers_wcs.len()
        );
    }

    #[test]
    fn mirrored_pair_brackets_has_mirrored_instance_and_shared_bridges() {
        let (proj, cache) = build_and_generate(SampleId::MirroredPairBrackets);
        let setup = &proj.setups[0];
        assert_eq!(setup.part_placements.len(), 2);
        assert_eq!(
            setup.part_placements.iter().filter(|p| p.mirror_x).count(),
            1
        );
        assert_eq!(setup.operations.len(), 4);
        assert_eq!(
            setup.operations[1].selections.len(),
            1,
            "part-local pocket binding expands to both L & R instances"
        );
        assert_eq!(
            setup.operations[2].selections.len(),
            16,
            "2 holes (8 split cylinder arc faces each = 16 local bindings) expand to all 4 L & R holes"
        );
        let (_, tp_pkt) = cache
            .get_for_operation(&proj, 0, 1, 1)
            .expect("pocket toolpath cached");
        assert!(
            tp_pkt.stats.cutting_distance_mm > 100.0,
            "pocket toolpath must machine both L & R pockets"
        );
        let (_, tp_drill) = cache
            .get_for_operation(&proj, 0, 2, 1)
            .expect("drill toolpath cached");
        assert!(
            tp_drill.stats.cutting_distance_mm > 30.0,
            "drill toolpath must drill all 4 L & R holes"
        );
        let (_, tp) = cache
            .get_for_operation(&proj, 0, 3, 1)
            .expect("contour toolpath cached");
        let shared_count = tp
            .tab_markers_wcs
            .iter()
            .filter(|m| m.is_shared_bridge)
            .count();
        assert!(
            shared_count > 0,
            "mirrored-pair-brackets must emit > 0 shared-bridge TabMarker3D entries"
        );
    }

    #[test]
    fn batch_rectangular_array_has_6_instances_and_shared_bridges() {
        let (proj, cache) = build_and_generate(SampleId::BatchRectangularArray);
        let setup = &proj.setups[0];
        assert_eq!(setup.part_placements.len(), 6);
        assert_eq!(setup.operations.len(), 4);
        assert_eq!(setup.operations[1].selections.len(), 1);
        assert_eq!(setup.operations[2].selections.len(), 16);
        let (_, tp) = cache
            .get_for_operation(&proj, 0, 3, 1)
            .expect("contour toolpath cached");
        let shared_count = tp
            .tab_markers_wcs
            .iter()
            .filter(|m| m.is_shared_bridge)
            .count();
        assert!(
            shared_count > 0,
            "batch-rectangular-array must emit > 0 shared-bridge TabMarker3D entries"
        );
    }

    #[test]
    fn polar_radial_array_has_6_rotated_instances_and_bolt_circle() {
        let (proj, cache) = build_and_generate(SampleId::PolarRadialArray);
        let setup = &proj.setups[0];
        assert_eq!(setup.part_placements.len(), 6);
        assert!(matches!(
            setup.part_patterns.first(),
            Some(PartPatternSpec::Polar2D {
                count: 6,
                rotate_instances: true,
                ..
            })
        ));
        assert_eq!(setup.operations.len(), 3);
        assert_eq!(setup.operations[1].selections.len(), 8);
        let (_, tp) = cache
            .get_for_operation(&proj, 0, 2, 1)
            .expect("contour toolpath cached");
        assert!(
            tp.tab_markers_wcs.len() >= 6,
            "polar-radial-array must emit holding tabs across all 6 lugs"
        );
    }
}
