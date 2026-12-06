#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::{Setup, WcsOriginMode, WorkOffsetSlot};
use chip_math::{DisplayUnit, approx_eq};

#[test]
fn m130_stock_transform_tilt_validation_and_axis_angle_oracles() {
    assert!(StockTransform::IDENTITY.is_identity());
    assert!(!StockTransform::IDENTITY.has_rotation());
    assert!(!StockTransform::IDENTITY.has_xy_tilt());

    // Pure Z rotation does NOT tilt out of XY plane
    let yaw30 = StockTransform::with_euler_deg([0.0, 0.0, 30.0], [5.0, -3.0, 0.0]);
    assert!(!yaw30.is_identity());
    assert!(yaw30.has_rotation());
    assert!(!yaw30.has_xy_tilt());

    // 180-deg flip around X keeps Z vertical (|R*Z · Z| == 1)
    let flip_x = StockTransform::with_euler_deg([180.0, 0.0, 0.0], [0.0; 3]);
    assert!(!flip_x.has_xy_tilt());

    // Non-trivial X/Y tilt promotes to volumetric Tri-Dexel
    let tilt_xy = StockTransform::with_euler_deg([15.0, 10.0, 25.0], [0.0; 3]);
    assert!(tilt_xy.has_xy_tilt());

    // Axis-angle diagonal rotation composes accurately and detects XY tilt
    let diag = StockTransform::IDENTITY
        .rotated_axis_angle_deg(DVec3::new(1.0, 1.0, 0.0), 20.0)
        .unwrap();
    assert!(diag.has_xy_tilt());
    let r_expected =
        DMat3::from_axis_angle(DVec3::new(1.0, 1.0, 0.0).normalize(), 20.0_f64.to_radians());
    let r_actual = diag.rotation_matrix();
    for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
        assert!((r_actual * axis).distance(r_expected * axis) < 1e-9);
    }

    // Validation rejects NaN/Inf and zero-length axis
    assert!(
        StockTransform::with_euler_deg([f64::NAN, 0.0, 0.0], [0.0; 3])
            .validate()
            .is_err()
    );
    assert!(
        StockTransform::IDENTITY
            .rotated_axis_angle_deg(DVec3::ZERO, 15.0)
            .is_err()
    );

    // Axis alignment helper maps local X to +Y cleanly
    let aligned = StockTransform::IDENTITY
        .from_axis_alignment(DVec3::X, DVec3::Y)
        .unwrap();
    assert!((aligned.rotation_matrix() * DVec3::X).distance(DVec3::Y) < 1e-9);
}

#[test]
fn m130_oriented_stock_aabb_corners_and_2d_footprints_are_exact() {
    // 80 x 40 x 20 mm box centered at origin
    let base_box = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
        DVec3::new(-40.0, -20.0, -10.0),
        DVec3::new(40.0, 20.0, 10.0),
    ));
    assert!(base_box.is_axis_aligned());
    assert_eq!(
        base_box.apply_stock_transform(StockTransform::IDENTITY),
        base_box
    );

    // Rotate 30 deg around Z and translate by (5, -3, 2)
    let xf = StockTransform::with_euler_deg([0.0, 0.0, 30.0], [5.0, -3.0, 2.0]);
    let rot_box = base_box.apply_stock_transform(xf);
    assert!(!rot_box.is_axis_aligned());

    let (s, c) = 30.0_f64.to_radians().sin_cos();
    let expected_w = 80.0 * c + 40.0 * s;
    let expected_h = 80.0 * s + 40.0 * c;
    let sz = rot_box.aabb_wcs().size();
    assert!(approx_eq(sz.x, expected_w, 1e-6));
    assert!(approx_eq(sz.y, expected_h, 1e-6));
    assert!(approx_eq(sz.z, 20.0, 1e-6));
    assert!(
        rot_box
            .aabb_wcs()
            .center()
            .distance(DVec3::new(5.0, -3.0, 2.0))
            < 1e-6
    );

    // 2D XY convex hull footprint has exact area 80 * 40 = 3200 mm^2 (much tighter than AABB!)
    let fp = rot_box.footprint_2d_wcs();
    assert!(
        (fp.total_area_mm2() - 3200.0).abs() < 1e-3,
        "rotated box footprint area should be 3200 mm^2, got {}",
        fp.total_area_mm2()
    );
    assert!(fp.total_area_mm2() < expected_w * expected_h - 500.0);

    // Tilted cylinder analytic AABB matches exact formula extent_i = h*|u_i| + r*sqrt(1 - u_i^2)
    let base_cyl =
        ResolvedStockGeometry::axis_aligned_cylinder(StockAxis::Z, DVec3::ZERO, 15.0, -30.0, 30.0);
    let cyl_xf = StockTransform::with_euler_deg([25.0, 15.0, 0.0], [4.0, -2.0, 1.0]);
    let tilted_cyl = base_cyl.apply_stock_transform(cyl_xf);
    assert!(!tilted_cyl.is_axis_aligned());
    let u = (cyl_xf.rotation_matrix() * DVec3::Z).normalize();
    let exp_ext = DVec3::new(
        30.0 * u.x.abs() + 15.0 * (1.0 - u.x * u.x).max(0.0).sqrt(),
        30.0 * u.y.abs() + 15.0 * (1.0 - u.y * u.y).max(0.0).sqrt(),
        30.0 * u.z.abs() + 15.0 * (1.0 - u.z * u.z).max(0.0).sqrt(),
    );
    assert!(
        (0.5 * tilted_cyl.aabb_wcs().size()).distance(exp_ext) < 1e-6,
        "tilted cylinder AABB mismatch"
    );
    let cyl_fp = tilted_cyl.footprint_2d_wcs();
    assert!(cyl_fp.total_area_mm2() > std::f64::consts::PI * 15.0 * 15.0);
}

#[test]
fn m130_setup_resolve_and_requires_volumetric_sim_honor_stock_transform() {
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: crate::BoxAnchor27::TOP_CENTER,
    };
    assert!(!setup.requires_volumetric_sim(&[]));

    // Pure Z rotation does not require Tri-Dexel promotion
    setup.stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 45.0], [5.0, -3.0, 0.0]);
    assert!(!setup.requires_volumetric_sim(&[]));

    let doc = CadDocument::empty();
    let resolved = setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    assert!(!resolved.stock.is_axis_aligned());
    let expected_diag = (80.0 + 40.0) * std::f64::consts::FRAC_1_SQRT_2;
    assert!(approx_eq(
        resolved.stock.aabb_wcs().size().x,
        expected_diag,
        1e-5
    ));
    assert!(approx_eq(
        resolved.stock.aabb_wcs().size().y,
        expected_diag,
        1e-5
    ));

    // Tilted stock promotes to Tri-Dexel
    setup.stock_transform = StockTransform::with_euler_deg([15.0, 0.0, 0.0], [0.0; 3]);
    assert!(setup.requires_volumetric_sim(&[]));
}

fn make_box_cad_doc(min: DVec3, max: DVec3) -> CadDocument {
    let mut doc = CadDocument::empty();
    let mut verts = Vec::with_capacity(8);
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                verts.push(DVec3::new(x, y, z));
            }
        }
    }
    let aabb = Aabb3::new(min, max);
    doc.aabb_mm = aabb;
    doc.meshes.push(chip_cad::TriangleMeshBody {
        id: BodyId(0),
        name: "test_box".to_string(),
        format: chip_cad::MeshFormat::StlBinary,
        detected_unit: Some(chip_cad::MeshUnitKind::Millimeter),
        applied_unit: chip_cad::MeshUnitKind::Millimeter,
        vertices_mm: verts,
        triangles: Vec::new(),
        aabb_mm: aabb,
        diagnostics: chip_cad::MeshDiagnostics {
            raw_triangle_count: 0,
            valid_triangle_count: 0,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: 0.0,
        },
    });
    doc
}

#[test]
fn phase34_fixed_box_per_axis_alignment_stubs_and_toml_compat() {
    // 55 x 36.2 x 36.2 mm model inside 80 x 40 x 40 mm stock
    let doc = make_box_cad_doc(DVec3::new(0.0, -18.1, -18.1), DVec3::new(55.0, 18.1, 18.1));

    let mut setup = Setup::new("s_crank", "Crankshaft Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: crate::BoxAnchor27 {
            x: crate::AxisAnchor::Min,
            y: crate::AxisAnchor::Center,
            z: crate::AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: FixedBoxXyAlign::PerAxis {
            x: FixedBoxAxisAlign::OffsetFromMin {
                offset: ParamLength::from_mm(20.0),
            },
            y: FixedBoxAxisAlign::Center,
        },
        z_align: FixedBoxZAlign::CenterZ,
    };

    // Works identically across model rotations (0 deg, 90 deg, 180 deg) and arbitrary translations!
    for rx_deg in [0.0, 90.0, 180.0] {
        setup.model_transform =
            crate::SetupModelTransform::with_euler_deg([rx_deg, 0.0, 0.0], [-15.0, 7.0, -3.0]);
        let rs = setup
            .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
            .unwrap();
        let sa = rs.stock.aabb_wcs();
        let ma = rs.model_aabb_wcs;
        // Exact 20 mm -X stub and 5 mm +X stub regardless of model rotation/translation!
        assert!(approx_eq(ma.min.x - sa.min.x, 20.0, 1e-6));
        assert!(approx_eq(sa.max.x - ma.max.x, 5.0, 1e-6));
        assert!(approx_eq(sa.size().x, 80.0, 1e-6));
        assert!(approx_eq(sa.size().y, 40.0, 1e-6));
        assert!(approx_eq(sa.size().z, 40.0, 1e-6));
        // Y and Z centered symmetrically
        assert!(approx_eq(sa.center().y, ma.center().y, 1e-6));
        assert!(approx_eq(sa.center().z, ma.center().z, 1e-6));
    }

    // Also verify 45 deg roll on a 55 x 26 x 26 part (45 deg diagonal 36.77 mm < 40 mm stock)
    let diag_doc = make_box_cad_doc(DVec3::new(0.0, -13.0, -13.0), DVec3::new(55.0, 13.0, 13.0));
    setup.model_transform =
        crate::SetupModelTransform::with_euler_deg([45.0, 0.0, 0.0], [-15.0, 7.0, -3.0]);
    let rs_45 = setup
        .resolve_with_sketches(&diag_doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    assert!(approx_eq(
        rs_45.model_aabb_wcs.min.x - rs_45.stock.aabb_wcs().min.x,
        20.0,
        1e-6
    ));
    assert!(approx_eq(
        rs_45.stock.aabb_wcs().max.x - rs_45.model_aabb_wcs.max.x,
        5.0,
        1e-6
    ));
    assert!(approx_eq(
        rs_45.stock.aabb_wcs().center().y,
        rs_45.model_aabb_wcs.center().y,
        1e-6
    ));

    // OffsetFromMax(5.0) produces the exact same 20 mm -X stub and 5 mm +X stub
    setup.model_transform = crate::SetupModelTransform::IDENTITY;
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: FixedBoxXyAlign::PerAxis {
            x: FixedBoxAxisAlign::OffsetFromMax {
                offset: ParamLength::from_mm(5.0),
            },
            y: FixedBoxAxisAlign::Center,
        },
        z_align: FixedBoxZAlign::CenterZ,
    };
    let rs_max = setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    assert!(approx_eq(
        rs_max.model_aabb_wcs.min.x - rs_max.stock.aabb_wcs().min.x,
        20.0,
        1e-6
    ));
    assert!(approx_eq(
        rs_max.stock.aabb_wcs().max.x - rs_max.model_aabb_wcs.max.x,
        5.0,
        1e-6
    ));

    // to_per_axis / from_per_axis and TOML backward compatibility across all 3 variants
    let fl = FixedBoxXyAlign::OffsetFromFrontLeft {
        dx: ParamLength::from_mm(12.0),
        dy: ParamLength::from_mm(4.0),
    };
    let (px, py) = fl.to_per_axis();
    assert_eq!(
        px,
        FixedBoxAxisAlign::OffsetFromMin {
            offset: ParamLength::from_mm(12.0)
        }
    );
    assert_eq!(
        py,
        FixedBoxAxisAlign::OffsetFromMin {
            offset: ParamLength::from_mm(4.0)
        }
    );
    assert_eq!(
        FixedBoxXyAlign::from_per_axis(FixedBoxAxisAlign::Center, FixedBoxAxisAlign::Center),
        FixedBoxXyAlign::CenterXy
    );
}

#[test]
fn phase34_stock_mode_conversion_preserves_local_dims_axis_and_alignment() {
    let doc = make_box_cad_doc(DVec3::new(0.0, -18.0, -18.0), DVec3::new(55.0, 18.0, 18.0));

    // 1. Asymmetric RelativeBox -> FixedBox -> RelativeBox exact round-trip
    let mut setup = Setup::new("s_conv", "Convert Setup", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(5.0),
        side_neg_x: ParamLength::from_mm(20.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let rs_rb = setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let as_fb = setup.stock.converted_to_mode(
        StockModeKind::FixedBox,
        Some(&rs_rb),
        Some(StockAxis::X),
        false,
    );
    match &as_fb {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            xy_align,
            z_align,
        } => {
            assert!(approx_eq(width_x.value_mm, 80.0, 1e-6));
            assert!(approx_eq(depth_y.value_mm, 40.0, 1e-6));
            assert!(approx_eq(height_z.value_mm, 40.0, 1e-6));
            assert_eq!(
                *xy_align,
                FixedBoxXyAlign::PerAxis {
                    x: FixedBoxAxisAlign::OffsetFromMin {
                        offset: ParamLength::from_mm(20.0),
                    },
                    y: FixedBoxAxisAlign::Center,
                }
            );
            assert_eq!(*z_align, FixedBoxZAlign::CenterZ);
        }
        other => panic!("expected FixedBox, got {other:?}"),
    }

    setup.stock = as_fb.clone();
    let rs_fb = setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let back_rb = setup.stock.converted_to_mode(
        StockModeKind::RelativeBox,
        Some(&rs_fb),
        Some(StockAxis::X),
        false,
    );
    match &back_rb {
        StockConfig::RelativeBox {
            side_pos_x,
            side_neg_x,
            side_pos_y,
            side_neg_y,
            symmetric_xy,
            top_offset_z,
            bottom_offset_z,
            ..
        } => {
            assert!(approx_eq(side_pos_x.value_mm, 5.0, 1e-4));
            assert!(approx_eq(side_neg_x.value_mm, 20.0, 1e-4));
            assert!(approx_eq(side_pos_y.value_mm, 2.0, 1e-4));
            assert!(approx_eq(side_neg_y.value_mm, 2.0, 1e-4));
            assert!(!symmetric_xy);
            assert!(approx_eq(top_offset_z.value_mm, 2.0, 1e-4));
            assert!(approx_eq(bottom_offset_z.value_mm, 2.0, 1e-4));
        }
        other => panic!("expected RelativeBox, got {other:?}"),
    }

    // 2. Rotated FixedBox -> FixedCylinder uses exact LOCAL dims (NOT inflated AABB!)
    let mut rot_setup = Setup::new("s_rot_conv", "Rotated Convert", WorkOffsetSlot::G54);
    rot_setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    rot_setup.stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 45.0], [0.0; 3]);
    let rs_rot = rot_setup
        .resolve_with_sketches(&CadDocument::empty(), &[], DisplayUnit::Millimeter)
        .unwrap();
    // Inflated AABB X is (80+40)/sqrt(2) ≈ 84.85, whereas exact local X is 80.0!
    let as_fcyl = rot_setup.stock.converted_to_mode(
        StockModeKind::FixedCylinder,
        Some(&rs_rot),
        Some(StockAxis::X),
        false,
    );
    match &as_fcyl {
        StockConfig::FixedCylinder {
            axis,
            diameter,
            length,
            ..
        } => {
            assert_eq!(*axis, StockAxis::X);
            assert!(approx_eq(length.value_mm, 80.0, 1e-4));
            assert!(approx_eq(
                diameter.value_mm,
                round_stock_mm(2.0 * 20.0_f64.hypot(20.0)),
                1e-4
            ));
        }
        other => panic!("expected FixedCylinder, got {other:?}"),
    }

    // 3. RelativeCylinder <-> FixedCylinder preserves axis & exact dimensions/margins
    let mut cyl_setup = Setup::new("s_cyl", "Cyl Setup", WorkOffsetSlot::G54);
    cyl_setup.stock = StockConfig::RelativeCylinder {
        axis: StockAxis::X,
        radial_offset: ParamLength::from_mm(4.0),
        top_offset: ParamLength::from_mm(5.0),
        bottom_offset: ParamLength::from_mm(15.0),
    };
    let rs_rcyl = cyl_setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let fc = cyl_setup.stock.converted_to_mode(
        StockModeKind::FixedCylinder,
        Some(&rs_rcyl),
        None,
        false,
    );
    match &fc {
        StockConfig::FixedCylinder {
            axis,
            diameter,
            length,
            axial_top_offset,
        } => {
            assert_eq!(*axis, StockAxis::X);
            let expected_dia = round_stock_mm(2.0 * (0.5 * 36.0_f64.hypot(36.0) + 4.0));
            assert!(approx_eq(diameter.value_mm, expected_dia, 1e-3));
            assert!(approx_eq(length.value_mm, 75.0, 1e-4));
            assert!(approx_eq(axial_top_offset.value_mm, 5.0, 1e-4));
        }
        other => panic!("expected FixedCylinder, got {other:?}"),
    }
    cyl_setup.stock = fc;
    let rs_fc = cyl_setup
        .resolve_with_sketches(&doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let back_rc = cyl_setup.stock.converted_to_mode(
        StockModeKind::RelativeCylinder,
        Some(&rs_fc),
        None,
        false,
    );
    match &back_rc {
        StockConfig::RelativeCylinder {
            axis,
            radial_offset,
            top_offset,
            bottom_offset,
        } => {
            assert_eq!(*axis, StockAxis::X);
            assert!(approx_eq(radial_offset.value_mm, 4.0, 1e-3));
            assert!(approx_eq(top_offset.value_mm, 5.0, 1e-4));
            assert!(approx_eq(bottom_offset.value_mm, 15.0, 1e-4));
        }
        other => panic!("expected RelativeCylinder, got {other:?}"),
    }

    // 4. Pure-2D FixedBox -> RelativeBox copies height_z into sheet_thickness_z; resolved: None uses clean defaults
    let fb_2d = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(200.0),
        depth_y: ParamLength::from_mm(150.0),
        height_z: ParamLength::from_mm(6.35),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let rb_2d = fb_2d.converted_to_mode(StockModeKind::RelativeBox, None, None, true);
    match rb_2d {
        StockConfig::RelativeBox {
            sheet_thickness_z, ..
        } => assert!(approx_eq(sheet_thickness_z.value_mm, 6.35, 1e-4)),
        other => panic!("expected RelativeBox, got {other:?}"),
    }
    let fb_none = StockConfig::default().converted_to_mode(
        StockModeKind::FixedBox,
        None,
        Some(StockAxis::X),
        false,
    );
    assert!(matches!(
        fb_none,
        StockConfig::FixedBox {
            z_align: FixedBoxZAlign::CenterZ,
            ..
        }
    ));
}

#[test]
fn phase34_rotated_stock_local_frame_evaluation_and_obb_wcs_anchor() {
    // 1. 20 x 100 x 20 part inside 120 x 40 x 30 FixedBox rotated 90 deg around Z:
    //    Must succeed without false StockSmallerThanModel and enclose the entire part!
    let part_doc = make_box_cad_doc(DVec3::new(-10.0, -50.0, 0.0), DVec3::new(10.0, 50.0, 20.0));
    let mut setup = Setup::new("s_rot90", "Rotated 90 FixedBox", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: crate::BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(30.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 90.0], [0.0; 3]);
    let rs90 = setup
        .resolve_with_sketches(&part_doc, &[], DisplayUnit::Millimeter)
        .expect("120x40x30 FixedBox rotated 90 deg must enclose 20x100x20 part");
    let sa90 = rs90.stock.aabb_wcs();
    assert!(approx_eq(sa90.size().x, 40.0, 1e-6));
    assert!(approx_eq(sa90.size().y, 120.0, 1e-6));
    assert!(approx_eq(sa90.size().z, 30.0, 1e-6));
    assert!(sa90.min.x <= rs90.model_aabb_wcs.min.x + 1e-6);
    assert!(sa90.max.x >= rs90.model_aabb_wcs.max.x - 1e-6);
    assert!(sa90.min.y <= rs90.model_aabb_wcs.min.y + 1e-6);
    assert!(sa90.max.y >= rs90.model_aabb_wcs.max.y - 1e-6);

    // 2. Rotated RelativeBox: increasing top_offset_z by +5 mm expands strictly along rotated +Z
    //    without moving the opposite (bottom) face!
    let mut rel_setup = Setup::new("s_tilt", "Tilted RelativeBox", WorkOffsetSlot::G54);
    rel_setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: crate::BoxAnchor27::VOLUMETRIC_CENTER,
    };
    rel_setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(3.0),
        side_neg_x: ParamLength::from_mm(3.0),
        side_pos_y: ParamLength::from_mm(3.0),
        side_neg_y: ParamLength::from_mm(3.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    rel_setup.stock_transform = StockTransform::with_euler_deg([30.0, 0.0, 0.0], [0.0; 3]);
    let rs_a = rel_setup
        .resolve_with_sketches(&part_doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let (frame_a, half_a) = (
        rs_a.stock.box_frame_wcs().unwrap(),
        rs_a.stock.box_half_extents().unwrap(),
    );
    let bot_center_a = frame_a.local_to_world_point(DVec3::new(0.0, 0.0, -half_a.z));
    let top_center_a = frame_a.local_to_world_point(DVec3::new(0.0, 0.0, half_a.z));

    if let StockConfig::RelativeBox { top_offset_z, .. } = &mut rel_setup.stock {
        *top_offset_z = ParamLength::from_mm(7.0);
    }
    let rs_b = rel_setup
        .resolve_with_sketches(&part_doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let (frame_b, half_b) = (
        rs_b.stock.box_frame_wcs().unwrap(),
        rs_b.stock.box_half_extents().unwrap(),
    );
    let bot_center_b = frame_b.local_to_world_point(DVec3::new(0.0, 0.0, -half_b.z));
    let top_center_b = frame_b.local_to_world_point(DVec3::new(0.0, 0.0, half_b.z));

    assert!(
        bot_center_a.distance(bot_center_b) < 1e-9,
        "bottom face moved when editing top_offset_z: {bot_center_a:?} -> {bot_center_b:?}"
    );
    let top_delta = top_center_b - top_center_a;
    assert!(
        top_delta.distance(frame_a.z_axis * 5.0) < 1e-9,
        "top face should move +5 mm strictly along rotated +Z, got {top_delta:?}"
    );

    // 3. Rotated StockBoxPoint WCS sits on the actual OBB corner (NOT inflated AABB air!)
    let mut obb_wcs_setup = Setup::new("s_obb_wcs", "OBB WCS", WorkOffsetSlot::G54);
    obb_wcs_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: crate::BoxAnchor27::TOP_FRONT_LEFT,
    };
    obb_wcs_setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(120.0),
        height_z: ParamLength::from_mm(30.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    obb_wcs_setup.stock_transform = StockTransform::with_euler_deg([0.0, 0.0, 45.0], [0.0; 3]);
    let rs_obb = obb_wcs_setup
        .resolve_with_sketches(&part_doc, &[], DisplayUnit::Millimeter)
        .unwrap();
    let obb_corner = crate::BoxAnchor27::TOP_FRONT_LEFT.eval_on_stock(&rs_obb.stock);
    assert!(
        obb_corner.length() < 1e-9,
        "WCS origin (0,0,0) should coincide with actual OBB TOP_FRONT_LEFT corner, got {obb_corner:?}"
    );
    let aabb_corner = crate::BoxAnchor27::TOP_FRONT_LEFT.eval_on_aabb(&rs_obb.stock.aabb_wcs());
    assert!(
        aabb_corner.length() > 10.0,
        "AABB corner should be far from rotated OBB corner in air, got {aabb_corner:?}"
    );
}
