#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-end `chip-sim` stock-simulation verification for 2D true-shape sheet nesting +
//! `GeometrySelectionItem::PartOuterSilhouettes` + `Contour2D` shared holding tabs.
//!
//! Verifies against `chip-sim`'s heightmap stock oracle:
//! 1. Zero `G0` rapid-into-stock collisions,
//! 2. Zero target B-Rep / mesh part gouges beyond tolerance,
//! 3. Every shared holding bridge between adjacent nested parts genuinely remains uncut material
//!    (`heightmap_z >= tab_top_z - tol`), while cut channels away from tabs reach `bottom_z`.

use std::collections::BTreeMap;

use chip_cad::{
    BodyId, CadDocument, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, TriangleMeshBody,
};
use chip_cam::{
    ContourCompensation, GeometrySelectionItem, GrainDirectionRule, HeightReference, HeightSpec,
    HoldingTabsConfig, Operation, OperationKind, PartSelector, Setup, SheetNestQuantity,
    SheetNestSpec, StrategyParams, TabPlacementMode, TabProfileKind, WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec2, DVec3, ParamLength};
use chip_project::{
    CommandOutcome, ModelEntry, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SetupSimRequest, ToolpathCache, generate_project_blocking_with_parts,
    simulate_project_setup_with_parts,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_tools::{CutterGeometry, Tool, ToolId, default_starter_tool_library};

fn make_plate_cad(name: &str, w: f64, d: f64, h: f64) -> CadDocument {
    let vertices_mm = vec![
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(w, 0.0, 0.0),
        DVec3::new(w, d, 0.0),
        DVec3::new(0.0, d, 0.0),
        DVec3::new(0.0, 0.0, h),
        DVec3::new(w, 0.0, h),
        DVec3::new(w, d, h),
        DVec3::new(0.0, d, h),
    ];
    let tris = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let triangles = tris
        .into_iter()
        .map(|indices| {
            let a = vertices_mm[indices[0] as usize];
            let b = vertices_mm[indices[1] as usize];
            let c = vertices_mm[indices[2] as usize];
            MeshTriangle {
                indices,
                normal: (b - a).cross(c - a).normalize_or_zero(),
                aabb: Aabb3::from_points([a, b, c]),
            }
        })
        .collect();
    let mesh = TriangleMeshBody {
        id: BodyId(0),
        name: name.to_string(),
        format: MeshFormat::StlAscii,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm,
        triangles,
        aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(w, d, h)),
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 12,
            valid_triangle_count: 12,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: w * d * h,
        },
    };
    CadDocument::from_mesh(format!("{name}.stl"), mesh)
}

fn find_6mm_flat_endmill() -> Tool {
    default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { diameter_mm, .. } if (diameter_mm - 6.0).abs() < 0.1
            )
        })
        .expect("starter library includes a 6mm flat endmill")
}

fn run_nested_shared_tabs_sim_check(profile: TabProfileKind, label: &str) {
    let mut proj = ProjectDocument::new("nested-shared-tabs-sim");
    let tool = find_6mm_flat_endmill();
    let tool_id: ToolId = tool.id.clone();
    proj.ensure_tool_embedded(&tool);

    proj.models
        .push(ModelEntry::new("plate", "plate.stl", "a".repeat(64)));

    let mut setup = Setup::new("setup_1", "Nested Sheet", WorkOffsetSlot::G54);
    let mut op = Operation::new("op_profile", "Outer Contour", OperationKind::Contour2D);
    op.tool_id = Some(tool_id);
    op.selections = vec![GeometrySelectionItem::PartOuterSilhouettes {
        part_keys: Vec::new(),
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(4.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);

    let tab_width_mm = 6.0;
    let tab_height_mm = 2.5;
    if let StrategyParams::Contour2D(c) = op.strategy_mut() {
        c.compensation = ContourCompensation::LeftClimb;
        c.tabs = HoldingTabsConfig {
            enabled: true,
            placement: TabPlacementMode::Automatic {
                count: 4,
                by_spacing: false,
                target_spacing: ParamLength::from_mm(60.0),
            },
            manual_anchors: Vec::new(),
            profile,
            width: ParamLength::from_mm(tab_width_mm),
            height: ParamLength::from_mm(tab_height_mm),
            shared_tabs: true,
            shared_tab_max_gap_mm: None,
        };
    }
    setup.operations.push(op);
    proj.setups = vec![setup];

    let mut part_cads = BTreeMap::new();
    part_cads.insert(
        "plate".to_string(),
        make_plate_cad("Plate", 40.0, 40.0, 8.0),
    );

    // Nest 2 adjacent 40x40x8 plates onto a fixed sheet with gap = tool_d + 1.0 = 7.0 mm!
    let nest_spec = SheetNestSpec {
        sheet_width_mm: 120.0,
        sheet_height_mm: 70.0,
        border_margin_mm: 10.0,
        part_spacing_mm: 7.0,
        tool_diameter_mm: Some(6.0),
        grain_rule: GrainDirectionRule::Locked0,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![SheetNestQuantity {
            part: PartSelector::whole_model("plate"),
            quantity: 2,
        }],
    };

    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let nest_report = match session
        .execute_with_context(
            ProjectCommand::NestSetupSheet {
                setup_idx: 0,
                spec: Box::new(nest_spec),
            },
            &ctx,
        )
        .unwrap()
    {
        CommandOutcome::SetupSheetNested { report, .. } => report,
        other => panic!("expected SetupSheetNested, got {other:?}"),
    };
    let mut proj = session.into_document();
    assert_eq!(
        nest_report.placed_count, 2,
        "{label}: both plates must nest"
    );
    assert!(
        !nest_report.shared_tab_pairs.is_empty(),
        "{label}: adjacent nested plates at 7mm gap must be reported in shared_tab_pairs"
    );

    let mut cache = ToolpathCache::new(16);
    let gen_rep = generate_project_blocking_with_parts(&mut proj, &part_cads, None, &mut cache, 1);
    assert!(
        gen_rep.is_ok(),
        "{label}: generation failed with errors {:?}",
        gen_rep.errors
    );
    let (_, tp) = cache
        .get_for_operation(&proj, 0, 0, 1)
        .expect("cached contour toolpath");

    let shared_markers: Vec<_> = tp
        .tab_markers_wcs
        .iter()
        .filter(|m| m.is_shared_bridge)
        .collect();
    assert!(
        !shared_markers.is_empty(),
        "{label}: expected at least 1 TabMarker3D with is_shared_bridge = true (all markers: {:?})",
        tp.tab_markers_wcs
    );

    // Run chip-sim heightmap stock oracle!
    let empty_doc = CadDocument::empty();
    let mut sim_req = SetupSimRequest::new(&proj, 0, &empty_doc, 1, &cache);
    sim_req.engine = SimEngineKind::Heightmap;
    sim_req.backend_choice = SimComputeBackendChoice::Cpu;
    sim_req.resolution = SimResolution::Fine;
    sim_req.verify_config = SimVerificationConfig {
        gouge_tol_mm: 0.15,
        ..SimVerificationConfig::default()
    };
    let sim = simulate_project_setup_with_parts(&sim_req, &part_cads)
        .expect("chip-sim heightmap simulation succeeds");

    // 1. Zero G0 rapid-into-stock collisions & zero target part gouges beyond tolerance!
    assert_eq!(
        sim.critical_error_count(),
        0,
        "{label}: detected critical simulation diagnostics (G0 rapid crash / gouge / fixture): {:?}",
        sim.diagnostics
    );
    assert!(
        sim.passed(),
        "{label}: simulation failed: {:?}",
        sim.diagnostics
    );
    if let Some(ref err_rep) = sim.error_report {
        assert!(
            err_rep.max_gouge_mm <= 0.15,
            "{label}: target part gouge {:.4} mm exceeded 0.15 mm tolerance",
            err_rep.max_gouge_mm
        );
    }

    // 3. Every shared holding bridge between the adjacent nested parts genuinely remains uncut
    //    material in the simulated heightmap stock, while cut channels away from tabs reach bottom_z!
    let tool_r = 3.0;
    for (idx, m) in shared_markers.iter().enumerate() {
        let bottom_z = m.center_wcs.z;
        let expected_top_z = bottom_z + m.height_mm;
        let center_z = sim
            .final_stock
            .sample_stock_z(m.center_wcs.x, m.center_wcs.y)
            .expect("shared bridge center inside simulated stock bounds");
        let min_intact_z = match profile {
            TabProfileKind::Rectangular => expected_top_z - 0.15,
            TabProfileKind::Triangular { .. } => bottom_z + m.height_mm * 0.75,
        };
        assert!(
            center_z >= min_intact_z,
            "{label}: shared bridge #{idx} at ({:.2}, {:.2}) was severed! stock Z={center_z:.3} < min_intact_z={min_intact_z:.3} (expected tab_top_z={expected_top_z:.3})",
            m.center_wcs.x,
            m.center_wcs.y
        );

        // Verify cut channel along the gap away from the shared bridge reaches bottom_z cleanly!
        let tan = m.tangent_xy.normalize_or_zero();
        let shift = tan * (m.width_mm + tool_r + 3.0);
        let away_pos = DVec2::new(m.center_wcs.x, m.center_wcs.y) + shift;
        let away_neg = DVec2::new(m.center_wcs.x, m.center_wcs.y) - shift;
        // Note: `sample_stock_z` returns `None` when a through-cut removes all stock material down
        // to `bottom_z`, so `None` maps directly to `bottom_z`.
        let away_pos_z = sim
            .final_stock
            .sample_stock_z(away_pos.x, away_pos.y)
            .unwrap_or(bottom_z);
        let away_neg_z = sim
            .final_stock
            .sample_stock_z(away_neg.x, away_neg.y)
            .unwrap_or(bottom_z);
        let away_z = away_pos_z.min(away_neg_z);
        assert!(
            away_z <= bottom_z + 0.15,
            "{label}: cut channel away from shared bridge #{idx} did not reach bottom_z={bottom_z:.3} (got away_z={away_z:.3})"
        );
        assert!(
            center_z > away_z + 1.0,
            "{label}: shared bridge #{idx} (Z={center_z:.3}) must stand cleanly above adjacent cut channel (Z={away_z:.3})"
        );
    }
}

#[test]
fn chip_sim_verifies_intact_rectangular_and_triangular_shared_holding_bridges() {
    run_nested_shared_tabs_sim_check(TabProfileKind::Rectangular, "rectangular-shared-tabs");
    run_nested_shared_tabs_sim_check(
        TabProfileKind::Triangular {
            ramp_angle_deg: 25.0,
        },
        "triangular-shared-tabs",
    );
}
