#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use chip_cad::{
    CadDocument, CadKernel, ComposedPartInput, MonstertruckKernel, PartKey, SurfaceKind,
};
use chip_cam::{
    BoxAnchor27, ExtractedFeature25D, GeometrySelectionItem, Operation, OperationKind,
    Parallel3DParams, Setup, SetupModelTransform, SetupPartPlacement, StockConfig, StrategyParams,
    WcsFeaturePointRef, WcsOriginMode, WorkOffsetSlot, extract_selection_features,
    generate_operation_toolpath,
};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength, approx_eq};
use chip_tools::default_starter_tool_library;

fn find_pocket_floor_face(doc: &CadDocument) -> chip_cad::FaceId {
    doc.faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 12.0, 1e-2) && !f.inner_loops.is_empty()
            )
        })
        .unwrap()
        .id
}

fn find_hole_face(doc: &CadDocument) -> chip_cad::FaceId {
    doc.faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if approx_eq(radius_mm, 5.0, 1e-2)
            )
        })
        .unwrap()
        .id
}

#[test]
fn empty_part_placements_preserves_bit_identical_setup_resolution() {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    let setup = Setup::new("s1", "Op 1", WorkOffsetSlot::G54);
    assert!(setup.part_placements.is_empty());
    let r1 = setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let r2 = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .unwrap();
    assert_eq!(r1, r2);
    assert_eq!(r1.model_pose, chip_math::RigidFrame3::IDENTITY);
}

#[test]
fn moving_part_b_updates_shared_stock_shifts_part_b_ops_and_exclusion_omits_from_3d_surfacing() {
    let step = sample_multi_feature_bracket_step(false).unwrap();
    let doc_a = MonstertruckKernel
        .load_step_bytes("part_a.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let doc_b = MonstertruckKernel
        .load_step_bytes("part_b.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    let floor_a_bind = doc_a
        .bind_face_for_model(Some("model_a"), find_pocket_floor_face(&doc_a))
        .unwrap();
    let floor_b_bind = doc_b
        .bind_face_for_model(Some("model_b"), find_pocket_floor_face(&doc_b))
        .unwrap();
    let hole_b_bind = doc_b
        .bind_face_for_model(Some("model_b"), find_hole_face(&doc_b))
        .unwrap();

    let make_setup = |x_b: f64, include_b: bool| -> (Setup, chip_cad::ComposedCadDocument) {
        let mut setup = Setup::new("s1", "Shared Stock Op", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
        };
        setup.stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(5.0),
            side_neg_x: ParamLength::from_mm(5.0),
            side_pos_y: ParamLength::from_mm(5.0),
            side_neg_y: ParamLength::from_mm(5.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(1.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(10.0),
            round_increment_mm: None,
        };
        let p_a = SetupPartPlacement::new("model_a");
        let mut p_b = SetupPartPlacement::new("model_b");
        p_b.included = include_b;
        p_b.transform = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [x_b, 0.0, 0.0]);
        setup.part_placements = vec![p_a.clone(), p_b.clone()];

        let mut parts = vec![ComposedPartInput {
            key: PartKey::whole_model("model_a"),
            display_name: "Part A".to_string(),
            doc: &doc_a,
            body_filter: None,
            transform: p_a.transform.to_rigid_frame(),
            mirror_x: p_a.mirror_x,
            mirror_y: p_a.mirror_y,
        }];
        if include_b {
            parts.push(ComposedPartInput {
                key: PartKey::whole_model("model_b"),
                display_name: "Part B".to_string(),
                doc: &doc_b,
                body_filter: None,
                transform: p_b.transform.to_rigid_frame(),
                mirror_x: p_b.mirror_x,
                mirror_y: p_b.mirror_y,
            });
        }
        let composed = CadDocument::compose(&parts);
        (setup, composed)
    };

    // Layout 1: Part A at X=0, Part B at X=110
    let (setup1, comp1) = make_setup(110.0, true);
    let res1 = setup1
        .resolve_with_sketches(&comp1.doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let stock_w1 = res1.stock.aabb_wcs().size().x;

    let sum_a1 = extract_selection_features(
        &comp1.doc,
        &res1,
        &[GeometrySelectionItem::PlanarFace {
            binding: floor_a_bind.clone(),
        }],
    )
    .unwrap();
    let sum_b1 = extract_selection_features(
        &comp1.doc,
        &res1,
        &[
            GeometrySelectionItem::PlanarFace {
                binding: floor_b_bind.clone(),
            },
            GeometrySelectionItem::CylindricalHole {
                binding: hole_b_bind.clone(),
            },
        ],
    )
    .unwrap();

    // Layout 2: Move Part B +40 mm in X (from X=110 to X=150)
    let (setup2, comp2) = make_setup(150.0, true);
    let res2 = setup2
        .resolve_with_sketches(&comp2.doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let stock_w2 = res2.stock.aabb_wcs().size().x;

    assert!(
        approx_eq(stock_w2 - stock_w1, 40.0, 1e-3),
        "shared RelativeBox stock X width must grow by +40 mm (w1={stock_w1}, w2={stock_w2})"
    );

    let sum_a2 = extract_selection_features(
        &comp2.doc,
        &res2,
        &[GeometrySelectionItem::PlanarFace {
            binding: floor_a_bind.clone(),
        }],
    )
    .unwrap();
    let sum_b2 = extract_selection_features(
        &comp2.doc,
        &res2,
        &[
            GeometrySelectionItem::PlanarFace {
                binding: floor_b_bind.clone(),
            },
            GeometrySelectionItem::CylindricalHole {
                binding: hole_b_bind.clone(),
            },
        ],
    )
    .unwrap();

    let face_center_x = |feat: &ExtractedFeature25D| match feat {
        ExtractedFeature25D::PlanarFace {
            outer_boundary_wcs, ..
        } => outer_boundary_wcs.exact_aabb().center().x,
        other => panic!("expected PlanarFace, got {other:?}"),
    };
    let hole_center_x = |feat: &ExtractedFeature25D| match feat {
        ExtractedFeature25D::CylindricalHole { center_wcs, .. } => center_wcs.x,
        other => panic!("expected CylindricalHole, got {other:?}"),
    };

    // Part A feature unchanged
    assert!(approx_eq(
        face_center_x(&sum_a1.features[0]),
        face_center_x(&sum_a2.features[0]),
        1e-4
    ));
    // Part B face & hole shifted by exactly +40 mm with zero re-picking!
    assert!(approx_eq(
        face_center_x(&sum_b2.features[0]) - face_center_x(&sum_b1.features[0]),
        40.0,
        1e-4
    ));
    assert!(approx_eq(
        hole_center_x(&sum_b2.features[1]) - hole_center_x(&sum_b1.features[1]),
        40.0,
        1e-4
    ));

    // WCS origin anchored to a hole on Part B resolves cleanly and follows Part B!
    let mut setup_wcs_b = setup2.clone();
    setup_wcs_b.wcs.origin = WcsOriginMode::SelectedCadFeature {
        feature: WcsFeaturePointRef::HoleAxisCenter {
            hole_face: hole_b_bind.clone(),
            top_rim: true,
        },
    };
    let res_wcs_b = setup_wcs_b
        .resolve_with_sketches(&comp2.doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    assert!(res_wcs_b.frame.origin_mm.x > 150.0);

    // Layout 3: Exclude Part B (`included = false`) -> shrinks stock back to Part A only &
    // 3D surfacing (`Parallel3D`) stays strictly within Part A's X bounds!
    let (setup_ex, comp_ex) = make_setup(150.0, false);
    let res_ex = setup_ex
        .resolve_with_sketches(&comp_ex.doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let part_a_w = doc_a.aabb_mm.size().x;
    assert!(approx_eq(
        res_ex.stock.aabb_wcs().size().x,
        part_a_w + 10.0,
        1e-2
    ));

    let lib = default_starter_tool_library();
    let ball_tool = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::BallEndmill { .. }))
        .unwrap();
    let mut op3d = Operation::new("op_3d", "Parallel Finish", OperationKind::Parallel3D);
    op3d.tool_id = Some(ball_tool.id.clone());
    op3d.strategy = Some(StrategyParams::Parallel3D(Parallel3DParams {
        stepover: ParamLength::from_mm(4.0),
        ..Parallel3DParams::default()
    }));

    let cancel = AtomicBool::new(false);
    let tp_ex = generate_operation_toolpath(
        &comp_ex.doc,
        &res_ex,
        &op3d,
        ball_tool,
        DisplayUnit::Millimeter,
        true,
        &cancel,
    )
    .unwrap();
    let max_x_cut = tp_ex
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.x.max(s.end_wcs.x))
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        max_x_cut < part_a_w + 15.0,
        "excluded Part B must not be surfaced by Parallel3D (max_x_cut={max_x_cut})"
    );
}
