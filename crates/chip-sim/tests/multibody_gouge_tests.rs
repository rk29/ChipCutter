#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::{
    BodyId, CadDocument, ComposedPartInput, MeshDiagnostics, MeshFormat, MeshTriangle,
    MeshUnitKind, PartKey, TriangleMeshBody,
};
use chip_cam::{ClEvent, MotionRole, ResolvedSetup, ResolvedStockGeometry, ToolpathBuilder};
use chip_math::{Aabb3, DVec3, RigidFrame3};
use chip_sim::{
    SetupSimulationInput, SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimOperationInput,
    SimResolution, run_setup_simulation,
};
use chip_tools::{CutterGeometry, SpindleDirection, default_starter_tool_library};

fn make_box_mesh(name: &str, min: DVec3, max: DVec3) -> TriangleMeshBody {
    let vertices_mm = vec![
        DVec3::new(min.x, min.y, min.z),
        DVec3::new(max.x, min.y, min.z),
        DVec3::new(max.x, max.y, min.z),
        DVec3::new(min.x, max.y, min.z),
        DVec3::new(min.x, min.y, max.z),
        DVec3::new(max.x, min.y, max.z),
        DVec3::new(max.x, max.y, max.z),
        DVec3::new(min.x, max.y, max.z),
    ];
    let raw_tris: [[u32; 3]; 12] = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [3, 7, 6],
        [3, 6, 2],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ];
    let triangles = raw_tris
        .into_iter()
        .map(|indices| {
            let v0 = vertices_mm[indices[0] as usize];
            let v1 = vertices_mm[indices[1] as usize];
            let v2 = vertices_mm[indices[2] as usize];
            MeshTriangle {
                indices,
                normal: (v1 - v0).cross(v2 - v0).normalize_or_zero(),
                aabb: Aabb3::from_points([v0, v1, v2]),
            }
        })
        .collect();
    let sz = max - min;
    TriangleMeshBody {
        id: BodyId(0),
        name: name.to_string(),
        format: MeshFormat::StlBinary,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm,
        triangles,
        aabb_mm: Aabb3::new(min, max),
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 12,
            valid_triangle_count: 12,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: sz.x * sz.y * sz.z,
        },
    }
}

#[test]
fn multibody_target_gouge_attributes_offending_part_name_across_heightmap_and_tridexel() {
    let doc_a = CadDocument::from_mesh(
        "part_a.stl".to_string(),
        make_box_mesh(
            "Part A",
            DVec3::new(0.0, 0.0, -10.0),
            DVec3::new(30.0, 30.0, 0.0),
        ),
    );
    let doc_b = CadDocument::from_mesh(
        "part_b.stl".to_string(),
        make_box_mesh(
            "Part B",
            DVec3::new(0.0, 0.0, -10.0),
            DVec3::new(30.0, 30.0, 0.0),
        ),
    );

    let composed = CadDocument::compose(&[
        ComposedPartInput {
            key: PartKey::whole_model("model_a"),
            display_name: "Part A".to_string(),
            doc: &doc_a,
            body_filter: None,
            transform: RigidFrame3::IDENTITY,
            mirror_x: false,
            mirror_y: false,
        },
        ComposedPartInput {
            key: PartKey::whole_model("model_b"),
            display_name: "Part B".to_string(),
            doc: &doc_b,
            body_filter: None,
            transform: RigidFrame3::IDENTITY.with_origin(DVec3::new(50.0, 0.0, 0.0)),
            mirror_x: false,
            mirror_y: false,
        },
    ]);

    let stock_aabb = Aabb3::new(DVec3::new(-5.0, -5.0, -10.0), DVec3::new(85.0, 35.0, 2.0));
    let resolved = ResolvedSetup {
        frame: RigidFrame3::IDENTITY,
        model_pose: RigidFrame3::IDENTITY,
        model_aabb_wcs: composed.doc.aabb_mm,
        stock: ResolvedStockGeometry::axis_aligned_box(stock_aabb),
        rotary: None,
        clearance_z_wcs: 15.0,
        retract_z_wcs: 5.0,
        fixture_plate_wcs_shift_xy_mm: chip_math::DVec2::ZERO,
        probed_pin_datum: None,
    };

    let lib = default_starter_tool_library();
    let tool = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { diameter_mm, .. } if (diameter_mm - 6.0).abs() < 0.5))
        .unwrap_or(&lib.tools[0]);

    // Toolpath intentionally cuts straight through the top of "Part B" (X in [55..75], Y=15, Z=-4.0)
    // while never touching "Part A" (X in [0..30])!
    let mut b = ToolpathBuilder::new("op_overcut");
    b.push_event(ClEvent::SpindleStart {
        rpm: 12_000.0,
        direction: SpindleDirection::Cw,
    });
    b.rapid_to(DVec3::new(40.0, 15.0, 15.0));
    b.linear_to(DVec3::new(40.0, 15.0, -4.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(75.0, 15.0, -4.0), 800.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(75.0, 15.0, 15.0));
    let tp = b.finish();

    let op_in = SimOperationInput {
        op_id: "op_overcut",
        op_name: "Overcut Op",
        tool,
        toolpath: &tp,
        intentional_edge_break_mm: 0.0,
        fallback_spindle_rpm: 12_000.0,
        source_provenance: None,
    };

    let ops = [op_in];
    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let input = SetupSimulationInput::new(&composed.doc, &resolved, &ops)
            .with_engine(engine)
            .with_backend_choice(SimComputeBackendChoice::Cpu)
            .with_resolution(SimResolution::Standard);
        let res = run_setup_simulation(&input).unwrap();
        let gouge = res
            .diagnostics
            .iter()
            .find(|d| d.kind == SimIssueKind::TargetModelGouge)
            .unwrap_or_else(|| {
                panic!(
                    "expected TargetModelGouge in {engine:?}, got {:?}",
                    res.diagnostics
                )
            });
        assert_eq!(
            gouge.part_name.as_deref(),
            Some("Part B"),
            "{engine:?} must attribute gouge to 'Part B', got {:?}",
            gouge
        );
        assert!(
            gouge.message.contains("Part B"),
            "{engine:?} message should mention 'Part B': {}",
            gouge.message
        );
        assert!(res.gouged_part_names().any(|n| n == "Part B"));
    }
}
