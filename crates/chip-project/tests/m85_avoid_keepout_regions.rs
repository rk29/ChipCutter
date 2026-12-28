#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Milestone 85 integration & verification tests:
//! - Backward-compatible TOML round-trip (`ProjectDocument::avoid_regions` & `Operation::avoid`)
//! - Shared keep-out regions linked across multiple operations & setups, clearance overrides, `suppressed`, and removal pruning
//! - `OperationInputHash` cache invalidation on avoid/shared/fixture mutations
//! - Validation diagnostics (`validation.rs`) and associative STEP reload (`reload.rs`)

mod common;

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, SurfaceKind, TopologyGraph};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, GeometrySelectionItem,
    HeightReference, HeightSpec, Operation, OperationKind, OperationStatus, SegmentMotion3D, Setup,
    SharedAvoidRegion, StockConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength};
use chip_project::{
    ProjectCommand, ProjectDocument, ProjectSession, ToolpathCache, compute_operation_input_hash,
    validate_project,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, Tool, ToolId, default_starter_tool_library};

fn flat_tool(id: &str, num: u32, d: f64, flute_len: f64, stickout: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .unwrap()
        .clone();
    t.id = ToolId(id.to_string());
    t.tool_number = num;
    t.length_offset_number = num;
    t.diameter_offset_number = num;
    t.name = format!("Flat Ø{d:.1}mm");
    t.stickout_length_mm = stickout;
    t.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: d,
        flute_length_mm: flute_len,
        overall_length_mm: stickout + 20.0,
        shank_diameter_mm: d,
        flutes: 3,
    };
    t
}

fn make_rect_sketch(
    id: &str,
    name: &str,
    setup_id: &str,
    x_min: f64,
    y_min: f64,
    width: f64,
    height: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: format!("{id}_rect"),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::FrontLeft,
            x: ParamLength::from_mm(x_min),
            y: ParamLength::from_mm(y_min),
            width: ParamLength::from_mm(width),
            height: ParamLength::from_mm(height),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    sk
}

/// Counts non-rapid cutting segments that come strictly closer than `min_clearance_mm` (exact
/// Euclidean distance to the keep-out rectangle `[rx0..rx1] x [ry0..ry1]`, matching circular
/// Minkowski disk dilation `tool_r + radial_clearance`).
fn count_cutting_samples_within_rect_clearance(
    tp: &chip_cam::GeneratedToolpath,
    rx0: f64,
    ry0: f64,
    rx1: f64,
    ry1: f64,
    min_clearance_mm: f64,
) -> usize {
    let mut hits = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.25).ceil() as usize).clamp(2, 64);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            let dx = (rx0 - p.x).max(0.0).max(p.x - rx1);
            let dy = (ry0 - p.y).max(0.0).max(p.y - ry1);
            if dx.hypot(dy) < min_clearance_mm {
                hits += 1;
                break;
            }
        }
    }
    hits
}

/// Checks whether any non-rapid cutting segment enters the axis-aligned rectangle `[x0..x1] x [y0..y1]`.
fn count_cutting_samples_inside_rect(
    tp: &chip_cam::GeneratedToolpath,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> usize {
    count_cutting_samples_within_rect_clearance(tp, x0, y0, x1, y1, 1e-6)
}

#[test]
fn legacy_toml_roundtrip_omits_empty_avoid_and_shared_regions() {
    let mut proj = ProjectDocument::new("Legacy Compat");
    let tool = flat_tool("t1", 1, 6.0, 18.0, 30.0);
    proj.tools.push(tool.clone());
    let mut op = Operation::new("op_1", "Face Top", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    proj.setups[0].operations.push(op);

    let serialized = toml::to_string_pretty(&proj).unwrap();
    assert!(
        !serialized.contains("avoid_regions"),
        "empty avoid_regions must be omitted from .chip.toml"
    );
    assert!(
        !serialized.contains(".avoid]"),
        "empty Operation::avoid must be omitted from .chip.toml:\n{serialized}"
    );

    let reloaded: ProjectDocument = toml::from_str(&serialized).unwrap();
    assert!(reloaded.avoid_regions.is_empty());
    assert!(reloaded.setups[0].operations[0].avoid.is_empty());
    assert_eq!(reloaded, proj);

    // Populated shared avoid region & operation avoid round-trip losslessly
    let mut shared = SharedAvoidRegion::new("avoid_clamp_1", "North Toe Clamp");
    shared.fixture_ids.push("fix_1".to_string());
    shared.radial_clearance = Some(ParamLength::from_mm(1.25));
    shared.axial_clearance = Some(ParamLength::from_mm(0.75));
    proj.avoid_regions.push(shared);

    let op_mut = &mut proj.setups[0].operations[0];
    op_mut
        .avoid
        .shared_region_ids
        .push("avoid_clamp_1".to_string());
    op_mut.avoid.avoid_all_fixtures = true;

    let populated_toml = toml::to_string_pretty(&proj).unwrap();
    assert!(populated_toml.contains("avoid_regions"));
    assert!(populated_toml.contains("avoid_clamp_1"));
    let roundtripped: ProjectDocument = toml::from_str(&populated_toml).unwrap();
    assert_eq!(roundtripped, proj);
}

#[test]
fn shared_avoid_region_cross_setup_linking_suppress_toggle_and_remove_cleanup() {
    let mut project = ProjectDocument::new("Shared Keep-Out Cross-Setup");
    let tool = flat_tool("flat_6", 1, 6.0, 18.0, 30.0);
    project.tools.push(tool.clone());

    let make_setup = |id: &str, name: &str| {
        let mut s = Setup::new(id, name, WorkOffsetSlot::G54);
        s.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        s.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(100.0),
            depth_y: ParamLength::from_mm(80.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        let mut op_face = Operation::new(format!("op_face_{id}"), "Face", OperationKind::Facing);
        op_face.tool_id = Some(tool.id.clone());
        op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
        op_face
            .avoid
            .shared_region_ids
            .push("sh_center".to_string());
        s.operations.push(op_face);
        s
    };

    let sk_shared = make_rect_sketch(
        "sk_avoid_shared",
        "Center Boss",
        "s1",
        -10.0,
        -10.0,
        20.0,
        20.0,
    );
    project.sketches = vec![sk_shared];

    let mut shared = SharedAvoidRegion::new("sh_center", "Center Keep-Out");
    shared
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_avoid_shared".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    project.avoid_regions.push(shared);
    project.setups = vec![make_setup("s1", "Setup 1"), make_setup("s2", "Setup 2")];
    assert_eq!(project.avoid_region_usage_count("sh_center"), 2);

    let cad = CadDocument::empty();
    let mut cache = ToolpathCache::new(16);
    assert!(
        common::run_generate_blocking(&mut project, &cad, &mut cache, 1).is_ok(),
        "cross-setup generation failed"
    );

    // Both Setup 1 and Setup 2 honor the shared keep-out region
    for s_idx in [0, 1] {
        let (_, tp) = cache.get_for_operation(&project, s_idx, 0, 1).unwrap();
        assert_eq!(
            count_cutting_samples_within_rect_clearance(&tp, -10.0, -10.0, 10.0, 10.0, 2.85),
            0,
            "setup {s_idx} cut inside shared keep-out"
        );
    }

    // Suppressing the shared keep-out invalidates both setups' hashes & lets them cut through center
    let h_before: Vec<_> = [0, 1]
        .iter()
        .map(|&s| compute_operation_input_hash(&project, s, 0, 1).unwrap())
        .collect();
    let mut session = ProjectSession::new(project);
    session
        .execute(ProjectCommand::UpdateSharedKeepOut {
            region_id: "sh_center".to_string(),
            name: None,
            selections: None,
            fixture_ids: None,
            radial_clearance: None,
            axial_clearance: None,
            suppressed: Some(true),
        })
        .unwrap();
    let mut project = session.into_document();
    for (s, before) in h_before.iter().enumerate() {
        assert_ne!(
            *before,
            compute_operation_input_hash(&project, s, 0, 1).unwrap()
        );
    }
    common::run_reconcile_statuses(&mut project, &cache, 1, &Default::default());
    assert_eq!(
        project.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        project.setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    assert!(common::run_generate_blocking(&mut project, &cad, &mut cache, 1).is_ok());
    let (_, tp_face2_sup) = cache.get_for_operation(&project, 1, 0, 1).unwrap();
    assert!(count_cutting_samples_inside_rect(&tp_face2_sup, -5.0, -5.0, 5.0, 5.0) > 0);

    // Removing the shared avoid region prunes stale shared_region_ids cleanly across all setups
    let mut session = ProjectSession::new(project);
    session
        .execute(ProjectCommand::RemoveSharedKeepOut {
            region_id: "sh_center".to_string(),
        })
        .unwrap();
    let project = session.into_document();
    assert_eq!(project.avoid_region_usage_count("sh_center"), 0);
    assert!(
        project.setups[0].operations[0]
            .avoid
            .shared_region_ids
            .is_empty()
    );
    assert!(
        project.setups[1].operations[0]
            .avoid
            .shared_region_ids
            .is_empty()
    );
    assert_eq!(
        project.setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
}

#[test]
fn cache_hash_invalidation_and_validation_and_step_reload_for_avoid_regions() {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    let mut project = ProjectDocument::new("Hash & Validation Test");
    project.models.push(chip_project::ModelEntry::new(
        "model_1",
        "bracket.step",
        "sha_v1",
    ));
    let tool = flat_tool("flat_6", 1, 6.0, 18.0, 30.0);
    project.tools.push(tool.clone());
    project.setups[0].wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    project.setups[0]
        .fixtures
        .push(FixtureBody::default_toe_clamp(
            "clamp_1",
            "Clamp 1",
            DVec2::new(85.0, 35.0),
            0.0,
        ));
    let mut op = Operation::new("op_1", "Face", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    project.setups[0].operations.push(op);

    let h0 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();

    // 1. Toggling avoid_all_fixtures changes hash
    project.setups[0].operations[0].avoid.avoid_all_fixtures = true;
    let h1 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    assert_ne!(h0, h1);

    // 2. Moving referenced fixture changes hash
    if let chip_cam::FixtureKind::ToeClamp { anchor_xy, .. } =
        &mut project.setups[0].fixtures[0].kind
    {
        anchor_xy[0] = ParamLength::from_mm(75.0);
    }
    let h2 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    assert_ne!(h1, h2);

    // 3. Adding explicit fixture_ids changes hash
    project.setups[0].operations[0]
        .avoid
        .fixture_ids
        .push("clamp_1".to_string());
    let h3 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    assert_ne!(h2, h3);

    // 4. Adding local selection changes hash
    let top_face = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.99))
        .unwrap();
    let face_sel = GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(top_face.id).unwrap(),
    };
    project.setups[0].operations[0]
        .avoid
        .selections
        .push(face_sel.clone());
    let h4 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    assert_ne!(h3, h4);

    // 5. Linking & editing shared avoid region changes hash
    let mut sh = SharedAvoidRegion::new("sh_1", "Shared 1");
    sh.selections.push(face_sel);
    project.avoid_regions.push(sh);
    project.setups[0].operations[0]
        .avoid
        .shared_region_ids
        .push("sh_1".to_string());
    let h5 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    assert_ne!(h4, h5);

    let mut session = ProjectSession::new(project);
    session
        .execute(ProjectCommand::UpdateSharedKeepOut {
            region_id: "sh_1".to_string(),
            name: None,
            selections: None,
            fixture_ids: None,
            radial_clearance: Some(Some(ParamLength::from_mm(1.5))),
            axial_clearance: None,
            suppressed: None,
        })
        .unwrap();
    let mut project = session.into_document();
    let h6 = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    assert_ne!(h5, h6);

    // 6. Associative STEP reload re-binds BOTH op.avoid.selections and project.avoid_regions[*].selections
    let topo = TopologyGraph::build(&doc);
    // Corrupt last_index slightly to prove GeometricSignature re-matching repairs it!
    if let GeometrySelectionItem::PlanarFace { binding } =
        &mut project.setups[0].operations[0].avoid.selections[0]
    {
        binding.last_index = 9999;
    }
    if let GeometrySelectionItem::PlanarFace { binding } =
        &mut project.avoid_regions[0].selections[0]
    {
        binding.last_index = 9999;
    }
    let reload_rep = common::run_reload_cad(&mut project, 0, &doc, &topo, "sha_v2", None);
    assert_eq!(
        reload_rep.needs_repick_count, 0,
        "reload report: {reload_rep:?}"
    );
    if let GeometrySelectionItem::PlanarFace { binding } =
        &project.setups[0].operations[0].avoid.selections[0]
    {
        assert_eq!(binding.last_index, top_face.id.0);
    }
    if let GeometrySelectionItem::PlanarFace { binding } = &project.avoid_regions[0].selections[0] {
        assert_eq!(binding.last_index, top_face.id.0);
    }

    // 7. Validation catches missing shared region, missing fixture IDs (local & shared), and negative clearances
    let mut bad_proj = project.clone();
    bad_proj.avoid_regions[0].radial_clearance = Some(ParamLength::from_mm(-0.5));
    bad_proj.avoid_regions[0]
        .fixture_ids
        .push("deleted_fix_shared".to_string());
    let bad_op = &mut bad_proj.setups[0].operations[0];
    bad_op
        .avoid
        .shared_region_ids
        .push("missing_shared_id".to_string());
    bad_op
        .avoid
        .fixture_ids
        .push("deleted_fix_local".to_string());
    bad_op.avoid.axial_clearance = ParamLength::from_mm(-1.0);

    let vrep = validate_project(&bad_proj, None, Some(&doc));
    let msgs: Vec<&str> = vrep
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        msgs.iter().any(|m| m.contains("missing_shared_id")),
        "expected missing shared_region_id error: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("deleted_fix_local")),
        "expected missing local fixture_id error: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("deleted_fix_shared")),
        "expected missing shared fixture_id error: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("radial_clearance")),
        "expected negative shared radial_clearance error: {msgs:?}"
    );
    assert!(
        msgs.iter().any(|m| m.contains("axial_clearance")),
        "expected negative op axial_clearance error: {msgs:?}"
    );
}
