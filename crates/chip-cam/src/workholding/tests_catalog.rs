#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::CadDocument;
    use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength, approx_eq};

    use crate::{
        setup::{ResolvedSetup, Setup},
        stock::{StockAxis, StockConfig},
        wcs::{BoxAnchor27, CamError, WcsOriginMode, WorkOffsetSlot},
        workholding::{
            Block123Layout, Block123Orientation, Block123Standard, FixtureBody, FixtureKind,
            InceptionJawMode, ParallelsPreset, ParallelsSpec, SetupBlock123Spec, VBlockAxis,
            VBlockSeatMode, VBlockStockProfile, ViseClampAxis, VisePreset,
            resolve_setup_fixtures_parametric,
            tests::{assert_watertight_outward_solid, make_box_setup},
        },
    };

    fn make_cylinder_setup(axis: StockAxis, diameter: f64, length: f64) -> (Setup, ResolvedSetup) {
        let mut setup = Setup::new("s_cyl", "Cylindrical Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedCylinder {
            axis,
            diameter: ParamLength::from_mm(diameter),
            length: ParamLength::from_mm(length),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let resolved = setup
            .resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter)
            .unwrap();
        (setup, resolved)
    }

    #[test]
    fn inception_low_profile_vise_both_jaw_modes_and_axes_are_watertight_with_exact_envelope() {
        // Stock: 80 x 60 x 20 mm (within 128 mm max jaw opening), Z in [-20, 0]
        let (mut setup, resolved) = make_box_setup(80.0, 60.0, 20.0);

        // 1. Smooth 3 mm reversible step jaws along Y clamp axis
        let vise_step = FixtureBody::default_inception_low_profile_vise(
            "fix_inc_step",
            "Inception Low Profile Vise (Step)",
            InceptionJawMode::StepSmooth3mm,
        );
        setup.fixtures = vec![vise_step];
        let solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_eq!(solids.len(), 1);
        let s = &solids[0];
        assert_watertight_outward_solid(&s.mesh_wcs, "inception low profile vise step 3mm");

        // Exact envelope: X = [-37.5, +37.5] (75 mm jaw width),
        // Y = [-105, +105] (210 mm body length),
        // Z = [-52, -17] (35 mm total body+jaw height: 15 mm base + 20 mm jaws, grip 3 mm above -20)
        assert!(approx_eq(s.aabb_wcs.size().x, 75.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.size().y, 210.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.size().z, 35.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.max.z, -17.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.min.z, -52.0, 1e-6));

        // Ray onto +Y jaw top at (0, 37, 10) hits at z = -17.0
        let hit_jaw = s
            .mesh_wcs
            .raycast(DVec3::new(0.0, 37.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_jaw.point.z, -17.0, 1e-9));
        // Ray onto 3 mm step shelf at (0, 28.5, 10) hits stock bottom z = -20.0
        let hit_shelf = s
            .mesh_wcs
            .raycast(DVec3::new(0.0, 28.5, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_shelf.point.z, -20.0, 1e-9));
        // Ray through open jaw throat at (0, 0, 10) hits vise base bed top at z = -37.0
        let hit_base = s
            .mesh_wcs
            .raycast(DVec3::new(0.0, 0.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_base.point.z, -37.0, 1e-9));
        assert!(s.footprint_2d.contains_point(DVec2::new(0.0, 90.0)));

        // 2. Serrated flush jaws along X clamp axis
        let mut vise_serr = FixtureBody::default_inception_low_profile_vise(
            "fix_inc_serr",
            "Inception Low Profile Vise (Serrated)",
            InceptionJawMode::Serrated,
        );
        if let FixtureKind::ViseJaws { clamp_axis, .. } = &mut vise_serr.kind {
            *clamp_axis = ViseClampAxis::X;
        }
        setup.fixtures = vec![vise_serr];
        let solids_x =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        let sx = &solids_x[0];
        assert_watertight_outward_solid(&sx.mesh_wcs, "inception low profile vise serrated X");
        assert!(approx_eq(sx.aabb_wcs.size().x, 210.0, 1e-6));
        assert!(approx_eq(sx.aabb_wcs.size().y, 75.0, 1e-6));
        assert!(approx_eq(sx.aabb_wcs.size().z, 35.0, 1e-6));
        // Grip depth = 6.0 mm -> jaw top at -20 + 6 = -14.0
        assert!(approx_eq(sx.aabb_wcs.max.z, -14.0, 1e-6));

        // 3. Metadata check
        assert_eq!(
            VisePreset::InceptionLowProfile.mounting_grid_range_mm(),
            Some((75.0, 100.0))
        );
        assert_eq!(VisePreset::Generic.mounting_grid_range_mm(), None);
    }

    #[test]
    fn apply_vise_preset_switches_cleanly_between_generic_and_inception_modes() {
        let mut vise = FixtureBody::default_vise("fix_switch", "Switchable Vise");
        vise.kind.apply_vise_preset(
            VisePreset::InceptionLowProfile,
            InceptionJawMode::StepSmooth3mm,
        );
        match &vise.kind {
            FixtureKind::ViseJaws {
                preset,
                jaw_mode,
                include_vise_body,
                jaw_width,
                jaw_height,
                body_length,
                body_height,
                max_jaw_opening,
                step_shelf_depth,
                step_shelf_height,
                grip_depth,
                ..
            } => {
                assert_eq!(*preset, VisePreset::InceptionLowProfile);
                assert_eq!(*jaw_mode, InceptionJawMode::StepSmooth3mm);
                assert!(*include_vise_body);
                assert!(approx_eq(jaw_width.value_mm, 75.0, 1e-6));
                assert!(approx_eq(jaw_height.value_mm, 20.0, 1e-6));
                assert!(approx_eq(body_length.value_mm, 210.0, 1e-6));
                assert!(approx_eq(body_height.value_mm, 35.0, 1e-6));
                assert!(approx_eq(max_jaw_opening.value_mm, 128.0, 1e-6));
                assert!(approx_eq(step_shelf_depth.value_mm, 3.0, 1e-6));
                assert!(approx_eq(step_shelf_height.value_mm, 3.0, 1e-6));
                assert!(approx_eq(grip_depth.value_mm, 3.0, 1e-6));
            }
            other => panic!("expected ViseJaws, got {other:?}"),
        }

        vise.kind
            .apply_vise_preset(VisePreset::Generic, InceptionJawMode::Serrated);
        match &vise.kind {
            FixtureKind::ViseJaws {
                preset,
                include_vise_body,
                jaw_width,
                max_jaw_opening,
                ..
            } => {
                assert_eq!(*preset, VisePreset::Generic);
                assert!(!*include_vise_body);
                assert!(approx_eq(jaw_width.value_mm, 100.0, 1e-6));
                assert!(approx_eq(max_jaw_opening.value_mm, 0.0, 1e-6));
            }
            other => panic!("expected ViseJaws, got {other:?}"),
        }
    }

    #[test]
    fn vblock_round_bar_seating_angles_pair_and_bridge_clamp_are_watertight_and_exact() {
        // Ø30 mm (R = 15 mm) round bar along X, length 120 mm -> center Z = -15.0, stock Z in [-30, 0]
        let (mut setup, resolved) = make_cylinder_setup(StockAxis::X, 30.0, 120.0);

        for angle_deg in [60.0_f64, 90.0, 120.0] {
            let mut vb = FixtureBody::default_vblock("fix_vb", "V-Block");
            if let FixtureKind::VBlock(spec) = &mut vb.kind {
                spec.v_angle_deg = angle_deg;
                spec.block_width = ParamLength::from_mm(100.0);
                spec.groove_depth = ParamLength::from_mm(24.0);
                spec.block_height = ParamLength::from_mm(48.0);
                spec.include_bridge_clamp = true;

                let seating = spec.resolve_seating(&resolved.stock);
                assert!(seating.contacts_v_walls);
                let expected_hc = 15.0 / (0.5 * angle_deg.to_radians()).sin();
                assert!(
                    approx_eq(seating.stock_center_above_vertex_mm, expected_hc, 1e-6),
                    "angle={angle_deg}: got {}, expected {expected_hc}",
                    seating.stock_center_above_vertex_mm
                );
                assert!(approx_eq(
                    seating.v_vertex_z_wcs_mm,
                    -15.0 - expected_hc,
                    1e-6
                ));
            }
            setup.fixtures = vec![vb];
            let solids =
                resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter)
                    .unwrap();
            let s = &solids[0];
            assert_watertight_outward_solid(&s.mesh_wcs, &format!("vblock {angle_deg} deg"));

            // Downward ray inside open V-groove away from bridge clamp (at x = 22 mm, y = 0) hits exact V-vertex!
            let hit_v = s
                .mesh_wcs
                .raycast(DVec3::new(22.0, 0.0, 50.0), DVec3::NEG_Z, f64::INFINITY)
                .unwrap();
            let expected_vertex_z = -15.0 - 15.0 / (0.5 * angle_deg.to_radians()).sin();
            assert!(
                approx_eq(hit_v.point.z, expected_vertex_z, 1e-6),
                "angle={angle_deg}: ray hit z={}, expected {expected_vertex_z}",
                hit_v.point.z
            );

            // Downward ray at (x = 0, y = 0, z = 100) hits top of clamping screw tower above stock top (z = 0)!
            let hit_screw = s
                .mesh_wcs
                .raycast(DVec3::new(0.0, 0.0, 100.0), DVec3::NEG_Z, f64::INFINITY)
                .unwrap();
            // z_stock_top (0) + clearance (8) + bridge_thickness (10) + screw_height (14) = +32.0
            assert!(approx_eq(hit_screw.point.z, 32.0, 1e-6));
        }

        // Shallow groove lip-seating regime (R = 15 mm in shallow 60 deg groove -> rests on top lips)
        let mut vb_shallow = FixtureBody::default_vblock("fix_vb_shallow", "Shallow V-Block");
        if let FixtureKind::VBlock(spec) = &mut vb_shallow.kind {
            spec.v_angle_deg = 60.0;
            spec.groove_depth = ParamLength::from_mm(10.0);
            let seating = spec.resolve_seating(&resolved.stock);
            assert!(!seating.contacts_v_walls);
            let v_mouth = 10.0 * (30.0_f64.to_radians()).tan();
            let expected_top = -15.0 - (15.0_f64 * 15.0 - v_mouth * v_mouth).sqrt();
            assert!(approx_eq(seating.block_top_z_wcs_mm, expected_top, 1e-6));
        }

        // Matched V-block pair along Y axis + SquareOnDiamond + ExplicitZ
        let (mut setup_y, resolved_y) = make_box_setup(30.0, 140.0, 30.0);
        let mut vb_pair = FixtureBody::default_vblock("fix_vb_pair", "V-Block Pair");
        if let FixtureKind::VBlock(spec) = &mut vb_pair.kind {
            spec.axis = VBlockAxis::Y;
            spec.pair_count = 2;
            spec.pair_spacing = ParamLength::from_mm(90.0);
            spec.block_length = ParamLength::from_mm(40.0);
            spec.stock_profile = VBlockStockProfile::SquareOnDiamond;
            spec.include_bridge_clamp = true;
        }
        setup_y.fixtures = vec![vb_pair];
        let sol_pair =
            resolve_setup_fixtures_parametric(&setup_y, &resolved_y, DisplayUnit::Millimeter)
                .unwrap();
        assert_watertight_outward_solid(&sol_pair[0].mesh_wcs, "vblock pair Y square-on-diamond");
        // Clear space between the two V-blocks at y = 0 -> ray misses!
        assert!(
            sol_pair[0]
                .mesh_wcs
                .raycast(DVec3::new(0.0, 0.0, 50.0), DVec3::NEG_Z, f64::INFINITY)
                .is_none()
        );

        // ExplicitZ mode
        let mut vb_exp = FixtureBody::default_vblock("fix_vb_exp", "V-Block ExplicitZ");
        if let FixtureKind::VBlock(spec) = &mut vb_exp.kind {
            spec.seat_mode = VBlockSeatMode::ExplicitZ;
            spec.z_offset = ParamLength::from_mm(5.0);
        }
        setup_y.fixtures = vec![vb_exp];
        let sol_exp =
            resolve_setup_fixtures_parametric(&setup_y, &resolved_y, DisplayUnit::Millimeter)
                .unwrap();
        assert_watertight_outward_solid(&sol_exp[0].mesh_wcs, "vblock explicit Z");
        assert!(approx_eq(sol_exp[0].aabb_wcs.max.z, -25.0, 1e-6));

        // Invalid V-angle rejected explicitly
        let mut vb_bad = FixtureBody::default_vblock("fix_vb_bad", "Bad V-Block");
        if let FixtureKind::VBlock(spec) = &mut vb_bad.kind {
            spec.v_angle_deg = 20.0;
        }
        setup_y.fixtures = vec![vb_bad];
        let err = resolve_setup_fixtures_parametric(&setup_y, &resolved_y, DisplayUnit::Millimeter)
            .unwrap_err();
        assert!(matches!(err, CamError::InvalidFixture { .. }));
    }

    #[test]
    fn machinist_parallels_all_presets_elevate_stock_with_open_central_channel() {
        let (mut setup, resolved) = make_box_setup(100.0, 60.0, 15.0);

        for preset in [
            ParallelsPreset::ThinEighthInch,
            ParallelsPreset::Thin3mm,
            ParallelsPreset::HeavyQuarterInch,
            ParallelsPreset::Heavy6mm,
        ] {
            let par = FixtureBody::default_parallels_pair("fix_par", preset.short_name(), preset);
            let (exp_w, exp_h, exp_l) = preset.default_dims_mm();
            if let FixtureKind::ParallelsPair(spec) = &par.kind {
                let sum = spec.resolved_elevation_summary(&resolved.stock);
                assert!(approx_eq(sum.stock_bottom_z_wcs_mm, -15.0, 1e-6));
                assert!(approx_eq(sum.bed_z_wcs_mm, -15.0 - exp_h, 1e-6));
                assert!(approx_eq(sum.outer_span_mm, 60.0, 1e-6));
                assert!(approx_eq(
                    sum.clear_channel_width_mm,
                    60.0 - 2.0 * exp_w,
                    1e-6
                ));
                assert!(approx_eq(sum.through_cut_clearance_mm, exp_h, 1e-6));
            }
            setup.fixtures = vec![par];
            let solids =
                resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter)
                    .unwrap();
            let s = &solids[0];
            assert_watertight_outward_solid(&s.mesh_wcs, preset.short_name());
            assert!(approx_eq(s.aabb_wcs.size().x, exp_l, 1e-6));
            assert!(approx_eq(s.aabb_wcs.size().y, 60.0, 1e-6));
            assert!(approx_eq(s.aabb_wcs.size().z, exp_h, 1e-6));
            assert!(approx_eq(s.aabb_wcs.max.z, -15.0, 1e-6));

            // Open central through-cut channel at (0, 0) misses completely
            assert!(
                s.mesh_wcs
                    .raycast(DVec3::new(0.0, 0.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
                    .is_none()
            );
            assert!(!s.footprint_2d.contains_point(DVec2::ZERO));

            // Ray onto +Y parallel bar hits exact stock bottom (-15.0)
            let hit = s
                .mesh_wcs
                .raycast(
                    DVec3::new(0.0, 30.0 - 0.5 * exp_w, 10.0),
                    DVec3::NEG_Z,
                    f64::INFINITY,
                )
                .unwrap();
            assert!(approx_eq(hit.point.z, -15.0, 1e-6));
            assert!(
                s.footprint_2d
                    .contains_point(DVec2::new(0.0, 30.0 - 0.5 * exp_w))
            );
        }

        // Canonical default preset is metric Thin3mm (3 x 24 x 150 mm)
        assert_eq!(ParallelsPreset::default(), ParallelsPreset::Thin3mm);
        let default_spec = ParallelsSpec::default();
        assert_eq!(default_spec.preset, ParallelsPreset::Thin3mm);
        assert!(approx_eq(default_spec.parallel_width.value_mm, 3.0, 1e-6));
        assert!(approx_eq(default_spec.parallel_height.value_mm, 24.0, 1e-6));
        assert!(approx_eq(
            default_spec.parallel_length.value_mm,
            150.0,
            1e-6
        ));

        // X clamp axis with explicit spacing
        let mut spec_x = ParallelsSpec::from_preset(ParallelsPreset::Thin3mm);
        spec_x.clamp_axis = ViseClampAxis::X;
        spec_x.auto_space_to_stock = false;
        spec_x.explicit_spacing = ParamLength::from_mm(80.0);
        let par_x = FixtureBody {
            kind: FixtureKind::ParallelsPair(Box::new(spec_x)),
            ..FixtureBody::default_parallels("fix_par_x", "X Parallels")
        };
        setup.fixtures = vec![par_x];
        let sol_x =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_watertight_outward_solid(&sol_x[0].mesh_wcs, "parallels X explicit");
        assert!(approx_eq(sol_x[0].aabb_wcs.size().x, 80.0, 1e-6));
    }

    #[test]
    fn setup_blocks_123_all_standards_orientations_and_layouts_are_watertight_with_exact_heights() {
        let (mut setup, resolved) = make_box_setup(100.0, 80.0, 20.0);

        for standard in Block123Standard::ALL {
            for orientation in Block123Orientation::ALL {
                for layout in Block123Layout::ALL {
                    let mut spec = SetupBlock123Spec {
                        standard,
                        orientation,
                        layout,
                        ..SetupBlock123Spec::default()
                    };
                    if layout == Block123Layout::Single {
                        spec.yaw_deg = 30.0;
                    }
                    let expected_h = orientation.height_mm(standard);
                    let fix = FixtureBody {
                        kind: FixtureKind::SetupBlock123(Box::new(spec)),
                        ..FixtureBody::default_setup_block_123("fix_123", "1-2-3 Block")
                    };
                    setup.fixtures = vec![fix];
                    let solids = resolve_setup_fixtures_parametric(
                        &setup,
                        &resolved,
                        DisplayUnit::Millimeter,
                    )
                    .unwrap();
                    let s = &solids[0];
                    assert_watertight_outward_solid(
                        &s.mesh_wcs,
                        &format!("123 {:?} {:?} {:?}", standard, orientation, layout),
                    );
                    assert!(approx_eq(s.aabb_wcs.size().z, expected_h, 1e-6));

                    match layout {
                        Block123Layout::RiserPair | Block123Layout::Single => {
                            // Top sits at StockBottom (-20.0)
                            assert!(approx_eq(s.aabb_wcs.max.z, -20.0, 1e-6));
                            assert!(approx_eq(s.aabb_wcs.min.z, -20.0 - expected_h, 1e-6));
                        }
                        Block123Layout::EndStop => {
                            // Bottom sits at StockBottom (-20.0), rises upward alongside -X stock edge (-50.0)
                            assert!(approx_eq(s.aabb_wcs.min.z, -20.0, 1e-6));
                            assert!(approx_eq(s.aabb_wcs.max.z, -20.0 + expected_h, 1e-6));
                            assert!(approx_eq(s.aabb_wcs.max.x, -50.0, 1e-6));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn setup_block_123_defaults_to_single_individual_block() {
        assert_eq!(Block123Layout::default(), Block123Layout::Single);
        let default_spec = SetupBlock123Spec::default();
        assert_eq!(default_spec.layout, Block123Layout::Single);

        let (mut setup, resolved) = make_box_setup(100.0, 80.0, 20.0);
        setup.fixtures = vec![FixtureBody::default_setup_block_123(
            "b123_single",
            "1-2-3 Setup Block",
        )];
        let single_solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_eq!(single_solids.len(), 1);
        assert_watertight_outward_solid(&single_solids[0].mesh_wcs, "default single 123");
        // Single rectangular prism = 12 triangles (vs. 24 triangles for RiserPair).
        assert_eq!(single_solids[0].mesh_wcs.len(), 12);

        // Explicit RiserPair still creates 2 matched blocks (24 triangles).
        let pair_fix = FixtureBody {
            kind: FixtureKind::SetupBlock123(Box::new(SetupBlock123Spec {
                layout: Block123Layout::RiserPair,
                ..SetupBlock123Spec::default()
            })),
            ..FixtureBody::default_setup_block_123("b123_pair", "1-2-3 Setup Blocks")
        };
        setup.fixtures = vec![pair_fix];
        let pair_solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_watertight_outward_solid(&pair_solids[0].mesh_wcs, "explicit riser pair 123");
        assert_eq!(pair_solids[0].mesh_wcs.len(), 24);
    }
}
