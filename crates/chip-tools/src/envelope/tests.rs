#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_math::approx_eq;

use super::*;

#[test]
fn analytic_cutter_envelope_is_exact_across_all_seven_geometries() {
    // 1. FlatEndmill
    let flat_g = CutterGeometry::FlatEndmill {
        diameter_mm: 6.0,
        flute_length_mm: 18.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 6.0,
        flutes: 3,
    };
    let flat = AnalyticCutterEnvelope::from_geometry(&flat_g);
    assert!(approx_eq(flat.cutting_radius_mm(), 3.0, 1e-9));
    assert!(approx_eq(flat.effective_reach_mm(), 18.0, 1e-9));
    assert!(flat.conical_slope_cot().is_none());
    assert!(approx_eq(
        flat.profile_dz_at_radius(0.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        flat.profile_dz_at_radius(3.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(flat.profile_dz_at_radius(3.01).is_none());
    assert!(approx_eq(flat.radius_at_dz(0.0).unwrap(), 3.0, 1e-9));
    assert!(approx_eq(flat.radius_at_dz(10.0).unwrap(), 3.0, 1e-9));
    assert!(flat.radius_at_dz(-0.1).is_none());

    // 2. BullNoseEndmill (D=10, R=2 -> flat=3, corner=2)
    let bull_g = CutterGeometry::BullNoseEndmill {
        diameter_mm: 10.0,
        corner_radius_mm: 2.0,
        flute_length_mm: 20.0,
        overall_length_mm: 60.0,
        shank_diameter_mm: 10.0,
        flutes: 4,
    };
    let bull = AnalyticCutterEnvelope::from_geometry(&bull_g);
    assert!(approx_eq(
        bull.profile_dz_at_radius(0.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        bull.profile_dz_at_radius(3.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        bull.profile_dz_at_radius(5.0).unwrap(),
        2.0,
        1e-9
    ));
    let dz_mid = bull.profile_dz_at_radius(4.0).unwrap();
    assert!(approx_eq(dz_mid, 2.0 - 3.0_f64.sqrt(), 1e-9));
    assert!(approx_eq(bull.radius_at_dz(dz_mid).unwrap(), 4.0, 1e-9));
    assert!(approx_eq(bull.radius_at_dz(2.0).unwrap(), 5.0, 1e-9));
    assert!(approx_eq(bull.radius_at_dz(5.0).unwrap(), 5.0, 1e-9));

    // 3. BallEndmill (D=6 -> R=3)
    let ball_g = CutterGeometry::BallEndmill {
        diameter_mm: 6.0,
        flute_length_mm: 18.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 6.0,
        flutes: 2,
    };
    let ball = AnalyticCutterEnvelope::from_geometry(&ball_g);
    assert!(approx_eq(
        ball.profile_dz_at_radius(0.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        ball.profile_dz_at_radius(3.0).unwrap(),
        3.0,
        1e-9
    ));
    let ball_dz = ball.profile_dz_at_radius(1.5).unwrap();
    assert!(approx_eq(ball_dz, 3.0 - (9.0 - 2.25_f64).sqrt(), 1e-9));
    assert!(approx_eq(ball.radius_at_dz(ball_dz).unwrap(), 1.5, 1e-9));

    // 4. ChamferMill (D=6, tip=0.2 -> r_tip=0.1, 90° -> tan(45°)=1, cot=1)
    let cham_g = CutterGeometry::ChamferMill {
        diameter_mm: 6.0,
        tip_diameter_mm: 0.2,
        included_angle_deg: 90.0,
        flute_length_mm: 10.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 6.0,
        flutes: 2,
    };
    let cham = AnalyticCutterEnvelope::from_geometry(&cham_g);
    assert!(approx_eq(cham.conical_slope_cot().unwrap(), 1.0, 1e-9));
    assert!(approx_eq(
        cham.profile_dz_at_radius(0.05).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        cham.profile_dz_at_radius(1.1).unwrap(),
        1.0,
        1e-9
    ));
    assert!(approx_eq(cham.radius_at_dz(1.0).unwrap(), 1.1, 1e-9));
    assert!(approx_eq(cham.radius_at_dz(5.0).unwrap(), 3.0, 1e-9));

    // 5. TwistDrill (D=6, 118° -> half=59°)
    let drill_g = CutterGeometry::TwistDrill {
        diameter_mm: 6.0,
        point_angle_deg: 118.0,
        flute_length_mm: 30.0,
        overall_length_mm: 70.0,
        shank_diameter_mm: 6.0,
        flutes: 2,
    };
    let drill = AnalyticCutterEnvelope::from_geometry(&drill_g);
    let expected_cot = 1.0 / 59.0_f64.to_radians().tan();
    assert!(approx_eq(
        drill.conical_slope_cot().unwrap(),
        expected_cot,
        1e-9
    ));
    assert!(approx_eq(
        drill.profile_dz_at_radius(3.0).unwrap(),
        3.0 * expected_cot,
        1e-9
    ));
    assert!(approx_eq(
        drill.radius_at_dz(1.0 * expected_cot).unwrap(),
        1.0,
        1e-9
    ));

    // 6. FaceMill (cutting D=38 -> bottom_r=19, outside D=40 -> outer_r=20, corner R=0.8)
    let face_g = CutterGeometry::FaceMill {
        cutting_diameter_mm: 38.0,
        outside_diameter_mm: 40.0,
        corner_radius_mm: 0.8,
        flute_length_mm: 10.0,
        overall_length_mm: 45.0,
        shank_diameter_mm: 12.0,
        flutes: 4,
    };
    let face = AnalyticCutterEnvelope::from_geometry(&face_g);
    assert!(approx_eq(face.cutting_radius_mm(), 20.0, 1e-9));
    assert!(approx_eq(
        face.profile_dz_at_radius(10.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        face.profile_dz_at_radius(19.0).unwrap(),
        0.8,
        1e-9
    ));
    assert!(approx_eq(
        face.profile_dz_at_radius(19.5).unwrap(),
        1.3,
        1e-9
    ));
    assert!(approx_eq(face.radius_at_dz(1.3).unwrap(), 19.5, 1e-9));
    assert!(approx_eq(face.radius_at_dz(5.0).unwrap(), 20.0, 1e-9));
}

#[test]
fn tapered_ball_envelope_tangent_continuity_inversion_and_dilation_are_exact() {
    // 5° tapered ball nose, Ø1.0 mm tip (R = 0.5 mm), 15 mm LOC, 3.175 mm shank
    let tb_g = CutterGeometry::TaperedBallEndmill {
        tip_diameter_mm: 1.0,
        taper_angle_deg: 5.0,
        flute_length_mm: 15.0,
        overall_length_mm: 38.0,
        shank_diameter_mm: 3.175,
        flutes: 2,
    };
    let env = AnalyticCutterEnvelope::from_geometry(&tb_g);
    let alpha = 5.0_f64.to_radians();
    let (r_tan, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(1.0, 5.0);
    assert!(approx_eq(r_tan, 0.5 * alpha.cos(), 1e-12));
    assert!(approx_eq(z_tan, 0.5 * (1.0 - alpha.sin()), 1e-12));

    // Cone reaches 3.175/2 = 1.5875 mm before 15 mm LOC
    assert!(approx_eq(env.cutting_radius_mm(), 1.5875, 1e-12));
    assert!(approx_eq(
        env.conical_slope_cot().unwrap(),
        1.0 / alpha.tan(),
        1e-9
    ));
    let z_cone_top = z_tan + (1.5875 - r_tan) / alpha.tan();
    assert!(approx_eq(env.tip_profile_height_mm(), z_cone_top, 1e-9));

    // Exact round-trip inversion across hemisphere, tangency point, mid-cone, and cone-top
    for dz in [0.0, 0.1, 0.25, z_tan, 1.0, 4.0, 8.0, z_cone_top] {
        let r = env.cutting_radius_at_dz(dz).unwrap();
        let dz_back = env.profile_dz_at_radius(r).unwrap();
        assert!(
            (dz_back - dz).abs() < 1e-9,
            "round-trip dz mismatch at dz={dz}: r={r}, dz_back={dz_back}"
        );
    }
    // Cylindrical band between z_cone_top and flute_length_mm holds constant radius 1.5875 mm
    assert!(approx_eq(
        env.cutting_radius_at_dz(14.5).unwrap(),
        1.5875,
        1e-12
    ));
    assert!(env.cutting_radius_at_dz(15.5).is_none());

    // Exact C^1 derivative continuity at (r_tan, z_tan): dz/dr == cot(alpha) from both sides
    let eps = 1e-8;
    let dz_left = (env.profile_dz_at_radius(r_tan).unwrap()
        - env.profile_dz_at_radius(r_tan - eps).unwrap())
        / eps;
    let dz_right = (env.profile_dz_at_radius(r_tan + eps).unwrap()
        - env.profile_dz_at_radius(r_tan).unwrap())
        / eps;
    let cot_a = 1.0 / alpha.tan();
    assert!(
        (dz_left - cot_a).abs() < 1e-3,
        "left slope {dz_left} != cot(5°) {cot_a}"
    );
    assert!(
        (dz_right - cot_a).abs() < 1e-5,
        "right slope {dz_right} != cot(5°) {cot_a}"
    );

    // Flute-capped tapered ball (shallow 2° taper, 10 mm LOC -> upper radius < shank)
    let narrow_tb = CutterGeometry::TaperedBallEndmill {
        tip_diameter_mm: 1.0,
        taper_angle_deg: 2.0,
        flute_length_mm: 10.0,
        overall_length_mm: 38.0,
        shank_diameter_mm: 3.175,
        flutes: 2,
    };
    let narrow_env = AnalyticCutterEnvelope::from_geometry(&narrow_tb);
    let expected_top_d = CutterGeometry::tapered_ball_top_diameter_mm(1.0, 2.0, 10.0, 3.175);
    assert!(expected_top_d > 1.0 && expected_top_d < 3.175);
    assert!(approx_eq(
        narrow_env.cutting_radius_mm(),
        0.5 * expected_top_d,
        1e-9
    ));
    assert!(approx_eq(
        narrow_env
            .profile_dz_at_radius(0.5 * expected_top_d)
            .unwrap(),
        10.0,
        1e-9
    ));

    // Horizontal Minkowski disk dilation by sr = 0.25 mm preserves dz(0) = 0 and C^1 tangency
    let dil = env.with_stock_allowance(0.25, 0.1);
    assert!(approx_eq(dil.cutting_radius_mm(), 1.5875 + 0.25, 1e-9));
    assert!(approx_eq(dil.profile_dz_at_radius(0.0).unwrap(), 0.0, 1e-9));
    assert!(approx_eq(
        dil.profile_dz_at_radius(0.25).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        dil.profile_dz_at_radius(0.25 + r_tan).unwrap(),
        z_tan,
        1e-9
    ));
    assert!(approx_eq(
        dil.cutting_radius_at_dz(z_tan).unwrap(),
        0.25 + r_tan,
        1e-9
    ));
    assert!(approx_eq(
        dil.cutting_radius_at_dz(4.0).unwrap(),
        env.cutting_radius_at_dz(4.0).unwrap() + 0.25,
        1e-9
    ));

    // Radial shrink reduces radius consistently without exceeding flute_length_mm
    let shrunk = dil.with_radial_shrink(0.25);
    assert!(approx_eq(shrunk.cutting_radius_mm(), 1.5875, 1e-9));
    assert!(approx_eq(
        shrunk.profile_dz_at_radius(r_tan).unwrap(),
        z_tan,
        1e-9
    ));

    // Effective contact diameter on hemisphere vs conical flank
    assert!(approx_eq(
        env.effective_contact_diameter_mm(1.0, 0.0),
        0.0,
        1e-12
    ));
    assert!(approx_eq(
        env.effective_contact_diameter_mm(alpha.sin(), z_tan),
        2.0 * r_tan,
        1e-9
    ));
    assert!(approx_eq(
        env.effective_contact_diameter_mm(0.5, 4.0),
        2.0 * env.cutting_radius_at_dz(4.0).unwrap(),
        1e-9
    ));
}

#[test]
fn conical_envelope_reconciles_upper_radius_with_flute_length() {
    // 20° engraving bit with short 4.0 mm flute length cannot reach 3.175 mm nominal diameter
    let short_v = CutterGeometry::ChamferMill {
        diameter_mm: 3.175,
        tip_diameter_mm: 0.1,
        included_angle_deg: 20.0,
        flute_length_mm: 4.0,
        overall_length_mm: 38.0,
        shank_diameter_mm: 3.175,
        flutes: 1,
    };
    let env = AnalyticCutterEnvelope::from_geometry(&short_v);
    let expected_r_upper = 0.05 + 4.0 * 10.0_f64.to_radians().tan();
    assert!(expected_r_upper < 1.5875);
    assert!(approx_eq(env.cutting_radius_mm(), expected_r_upper, 1e-9));
    assert!(approx_eq(
        short_v.max_cutting_diameter_mm(),
        2.0 * expected_r_upper,
        1e-9
    ));
    assert!(approx_eq(
        env.profile_dz_at_radius(expected_r_upper).unwrap(),
        4.0,
        1e-9
    ));
    assert!(env.profile_dz_at_radius(1.5).is_none());
    for dz in [0.0, 0.5, 1.5, 3.0, 4.0] {
        let r = env.cutting_radius_at_dz(dz).unwrap();
        let dz_back = env.profile_dz_at_radius(r).unwrap();
        assert!((dz_back - dz).abs() < 1e-9);
    }
}

#[test]
fn revolved_profile_matches_analytic_envelope_across_all_11_cutter_types() {
    let z_lolli = CutterGeometry::lollipop_sphere_height_mm(6.0, 3.0);
    let cutters: Vec<(&str, CutterGeometry)> = vec![
        (
            "FlatEndmill",
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "BullNoseEndmill",
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 10.0,
                corner_radius_mm: 2.0,
                flute_length_mm: 20.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 10.0,
                flutes: 4,
            },
        ),
        (
            "BallEndmill",
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        (
            "TaperedBallEndmill",
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 1.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                overall_length_mm: 38.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            },
        ),
        (
            "ChamferMill",
            CutterGeometry::ChamferMill {
                diameter_mm: 3.175,
                tip_diameter_mm: 0.1,
                included_angle_deg: 20.0,
                flute_length_mm: 8.75,
                overall_length_mm: 38.0,
                shank_diameter_mm: 3.175,
                flutes: 1,
            },
        ),
        (
            "TwistDrill",
            CutterGeometry::TwistDrill {
                diameter_mm: 6.0,
                point_angle_deg: 118.0,
                flute_length_mm: 30.0,
                overall_length_mm: 70.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        (
            "FaceMill",
            CutterGeometry::FaceMill {
                cutting_diameter_mm: 38.0,
                outside_diameter_mm: 40.0,
                corner_radius_mm: 0.8,
                flute_length_mm: 10.0,
                overall_length_mm: 45.0,
                shank_diameter_mm: 12.0,
                flutes: 4,
            },
        ),
        (
            "ThreadMill",
            CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.6,
                neck_length_mm: 18.0,
                pitch_mm: 1.25,
                teeth_count: 4,
                thread_angle_deg: 60.0,
                flute_length_mm: 5.0,
                overall_length_mm: 57.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "LollipopEndmill",
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 18.0,
                flute_length_mm: z_lolli,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        (
            "SlotMill",
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 4.0,
                corner_radius_mm: 0.5,
                neck_diameter_mm: 5.0,
                neck_length_mm: 18.0,
                overall_length_mm: 58.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        (
            "DovetailCutter",
            CutterGeometry::DovetailCutter {
                diameter_mm: 12.0,
                side_angle_deg: 60.0,
                cutting_height_mm: 5.0,
                corner_radius_mm: 0.4,
                neck_diameter_mm: 5.0,
                neck_length_mm: 18.0,
                overall_length_mm: 58.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
    ];

    for (label, geom) in &cutters {
        let env = AnalyticCutterEnvelope::from_geometry(geom);
        for extent in [
            ProfileExtent::OverallLength,
            ProfileExtent::Stickout {
                stickout_length_mm: (env.effective_reach_mm() + 6.0).min(env.overall_length_mm()),
            },
        ] {
            let stations = env.revolved_profile(extent, 16);
            assert!(
                stations.len() >= 3,
                "{label}: profile must have at least 3 stations"
            );
            assert!(approx_eq(stations[0].r_mm, 0.0, 1e-9), "{label}: start r");
            assert!(approx_eq(stations[0].z_mm, 0.0, 1e-9), "{label}: start z");
            assert_eq!(stations[0].zone, ProfileZone::Cutting);

            let mut prev_z = 0.0_f64;
            for st in &stations {
                assert!(
                    st.r_mm.is_finite() && st.r_mm >= 0.0,
                    "{label}: negative or non-finite r={}",
                    st.r_mm
                );
                assert!(
                    st.z_mm.is_finite() && st.z_mm >= prev_z - 1e-9,
                    "{label}: non-monotonic z={} < {prev_z}",
                    st.z_mm
                );
                prev_z = st.z_mm;

                if st.zone == ProfileZone::Cutting && st.z_mm > 1e-6 {
                    // Check every interior cutting-zone station against cutting_radius_at_dz,
                    // allowing horizontal step-in shoulders at flute_length_mm for relieved necks.
                    let is_top_step_in = env.has_relieved_neck()
                        && (st.z_mm - env.flute_length_mm()).abs() < 1e-6
                        && (st.r_mm - env.neck_radius_mm()).abs() < 1e-6;
                    if !is_top_step_in {
                        let expected_r = env.cutting_radius_at_dz(st.z_mm).unwrap();
                        assert!(
                            (st.r_mm - expected_r).abs() < 1e-6,
                            "{label}: cutting station ({}, {}) != cutting_radius_at_dz ({expected_r})",
                            st.r_mm,
                            st.z_mm
                        );
                    }
                }
            }
        }
    }

    // Verify exact (r_tip, 0) corner presence and zero mushroom flange on 20° ChamferMill
    let v20 = AnalyticCutterEnvelope::from_geometry(&cutters[4].1);
    let v20_prof = v20.revolved_profile(ProfileExtent::OverallLength, 16);
    assert!(
        v20_prof.iter().any(|s| s.zone == ProfileZone::Cutting
            && approx_eq(s.r_mm, 0.05, 1e-9)
            && approx_eq(s.z_mm, 0.0, 1e-9)),
        "20° ChamferMill profile must contain exact (r_tip=0.05, 0) flat-tip corner"
    );
    assert!(
        v20_prof.iter().all(|s| s.r_mm <= 1.5875 + 1e-9),
        "20° ChamferMill profile must never flare beyond shank radius"
    );

    // Verify exact (r_tan, z_tan) tangent join presence on 5° TaperedBallEndmill
    let tb5 = AnalyticCutterEnvelope::from_geometry(&cutters[3].1);
    let (r_tan, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(1.0, 5.0);
    let tb5_prof = tb5.revolved_profile(ProfileExtent::OverallLength, 16);
    assert!(
        tb5_prof.iter().any(|s| s.zone == ProfileZone::Cutting
            && approx_eq(s.r_mm, r_tan, 1e-9)
            && approx_eq(s.z_mm, z_tan, 1e-9)),
        "5° TaperedBallEndmill profile must contain exact (r_tan, z_tan) tangency vertex"
    );
}

#[test]
fn minkowski_stock_allowance_dilates_ball_bullnose_flat_and_conical_exact() {
    // Ball(R=3) ⊕ Disk(sr=0.5) = BullNose(flat=0.5, corner=3.0) with dz(0.5) = 0, dz(3.5) = 3.0!
    let ball_g = CutterGeometry::BallEndmill {
        diameter_mm: 6.0,
        flute_length_mm: 18.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 6.0,
        flutes: 2,
    };
    let dilated = AnalyticCutterEnvelope::from_geometry(&ball_g).with_stock_allowance(0.5, 0.25);
    assert!(approx_eq(dilated.cutting_radius_mm(), 3.5, 1e-9));
    assert!(approx_eq(dilated.stock_radial_mm(), 0.5, 1e-9));
    assert!(approx_eq(dilated.stock_axial_mm(), 0.25, 1e-9));
    assert!(matches!(
        dilated.shape(),
        CutterEnvelopeShape::BullNose {
            flat_radius_mm,
            corner_radius_mm
        } if approx_eq(flat_radius_mm, 0.5, 1e-9) && approx_eq(corner_radius_mm, 3.0, 1e-9)
    ));
    assert!(approx_eq(
        dilated.profile_dz_at_radius(0.0).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        dilated.profile_dz_at_radius(0.5).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        dilated.profile_dz_at_radius(3.5).unwrap(),
        3.0,
        1e-9
    ));
    assert!(approx_eq(dilated.radius_at_dz(0.0).unwrap(), 0.5, 1e-9));
    assert!(approx_eq(dilated.radius_at_dz(3.0).unwrap(), 3.5, 1e-9));

    // Conical(r_tip=0, r_upper=4, 60°) ⊕ Disk(sr=0.4) -> tip=0.4, upper=4.4
    let vbit_g = CutterGeometry::ChamferMill {
        diameter_mm: 8.0,
        tip_diameter_mm: 0.0,
        included_angle_deg: 60.0,
        flute_length_mm: 12.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 8.0,
        flutes: 2,
    };
    let v_dil = AnalyticCutterEnvelope::from_geometry(&vbit_g).with_stock_allowance(0.4, 0.1);
    assert!(approx_eq(v_dil.cutting_radius_mm(), 4.4, 1e-9));
    assert!(approx_eq(
        v_dil.profile_dz_at_radius(0.4).unwrap(),
        0.0,
        1e-9
    ));
    assert!(approx_eq(
        v_dil.profile_dz_at_radius(1.4).unwrap(),
        3.0_f64.sqrt(),
        1e-9
    ));
    assert!(approx_eq(
        v_dil.radius_at_dz(3.0_f64.sqrt()).unwrap(),
        1.4,
        1e-9
    ));
}

#[test]
fn thread_mill_single_point_and_multiform_non_monotonic_queries_are_exact() {
    // Single-point Ø4.75mm, neck Ø2.85mm, neck_len=16, flute=1.2, 60°
    let sp_g = CutterGeometry::ThreadMill {
        diameter_mm: 4.75,
        neck_diameter_mm: 2.85,
        neck_length_mm: 16.0,
        pitch_mm: 1.0,
        teeth_count: 1,
        thread_angle_deg: 60.0,
        flute_length_mm: 1.2,
        overall_length_mm: 50.0,
        shank_diameter_mm: 6.0,
        flutes: 3,
    };
    let sp = AnalyticCutterEnvelope::from_geometry(&sp_g);
    assert!(sp.is_thread_mill());
    assert!(approx_eq(sp.effective_reach_mm(), 16.0, 1e-9));
    assert!(approx_eq(sp.neck_radius_mm(), 1.425, 1e-9));
    assert!(approx_eq(
        sp.thread_mill_tooth_radius_at_z(0.6),
        2.375,
        1e-9
    ));
    assert!(approx_eq(sp.cutter_radius_at_z(0.6).unwrap(), 2.375, 1e-9));
    assert!(approx_eq(sp.cutter_radius_at_z(8.0).unwrap(), 1.425, 1e-9));
    assert!(approx_eq(sp.cutter_radius_at_z(20.0).unwrap(), 3.0, 1e-9));
    assert!(sp.cutter_radius_at_z_within(25.0, 22.0).is_none());

    // Axial intervals at r <= neck_radius -> full core `(0, 16.0)`
    let core_iv = sp.thread_mill_axial_intervals_at_radius(1.2);
    assert_eq!(core_iv.len(), 1);
    assert!(approx_eq(core_iv[0].0, 0.0, 1e-9));
    assert!(approx_eq(core_iv[0].1, 16.0, 1e-9));

    // Axial intervals in tooth annulus -> 1 centered V-tooth band
    let tooth_iv = sp.thread_mill_axial_intervals_at_radius(2.0);
    assert_eq!(tooth_iv.len(), 1);
    assert!(tooth_iv[0].0 > 0.0 && tooth_iv[0].1 < 1.2);
    assert!(sp.thread_mill_axial_intervals_at_radius(2.5).is_empty());

    // Multi-form 4-tooth M8x1.25 (D=6.0, neck=3.6, flute=5.0, pitch=1.25, teeth=4)
    let mf_g = CutterGeometry::ThreadMill {
        diameter_mm: 6.0,
        neck_diameter_mm: 3.6,
        neck_length_mm: 18.0,
        pitch_mm: 1.25,
        teeth_count: 4,
        thread_angle_deg: 60.0,
        flute_length_mm: 5.0,
        overall_length_mm: 57.0,
        shank_diameter_mm: 6.0,
        flutes: 3,
    };
    let mf = AnalyticCutterEnvelope::from_geometry(&mf_g);
    for k in 0..4 {
        let z_crest = (k as f64 + 0.5) * 1.25;
        assert!(approx_eq(
            mf.thread_mill_tooth_radius_at_z(z_crest),
            3.0,
            1e-9
        ));
    }
    let mf_intervals = mf.thread_mill_axial_intervals_at_radius(2.5);
    assert_eq!(mf_intervals.len(), 4);
    for (k, &(lo, hi)) in mf_intervals.iter().enumerate() {
        let expected_mid = (k as f64 + 0.5) * 1.25;
        assert!(approx_eq(0.5 * (lo + hi), expected_mid, 1e-9));
        assert!(hi > lo);
    }
}

#[test]
fn lollipop_slot_and_dovetail_envelopes_and_minkowski_dilation_are_exact() {
    // 1. LollipopEndmill (D=6 -> R=3, neck=3 -> r_neck=1.5, z_join = 3 + sqrt(6.75))
    let z_join_expected = 3.0 + (6.75_f64).sqrt();
    let lolli_g = CutterGeometry::LollipopEndmill {
        diameter_mm: 6.0,
        neck_diameter_mm: 3.0,
        neck_length_mm: 18.0,
        flute_length_mm: z_join_expected,
        overall_length_mm: 55.0,
        shank_diameter_mm: 6.0,
        flutes: 4,
    };
    let lolli = AnalyticCutterEnvelope::from_geometry(&lolli_g);
    assert!(lolli.has_relieved_neck());
    assert!(lolli.has_bounded_undercut_head());
    assert!(!lolli.is_thread_mill());
    assert!(approx_eq(lolli.cutting_radius_mm(), 3.0, 1e-9));
    assert!(approx_eq(lolli.neck_radius_mm(), 1.5, 1e-9));
    assert!(approx_eq(lolli.effective_reach_mm(), 18.0, 1e-9));
    assert!(approx_eq(
        lolli.cutting_radius_at_dz(3.0).unwrap(),
        3.0,
        1e-9
    ));
    assert!(approx_eq(
        lolli.cutting_radius_at_dz(5.0).unwrap(),
        5.0_f64.sqrt(),
        1e-9
    ));
    assert!(lolli.cutting_radius_at_dz(z_join_expected + 0.5).is_none());
    assert!(approx_eq(
        lolli.assembly_radius_at_dz(10.0).unwrap(),
        1.5,
        1e-9
    ));
    assert!(approx_eq(
        lolli.assembly_radius_at_dz(22.0).unwrap(),
        3.0,
        1e-9
    ));
    let (lo0, hi0) = lolli.cutting_z_interval_at_radius(0.0).unwrap();
    assert!(approx_eq(lo0, 0.0, 1e-9));
    assert!(approx_eq(hi0, z_join_expected, 1e-9));
    let (lo2, hi2) = lolli.cutting_z_interval_at_radius(2.0).unwrap();
    assert!(approx_eq(lo2, 3.0 - 5.0_f64.sqrt(), 1e-9));
    assert!(approx_eq(hi2, 3.0 + 5.0_f64.sqrt(), 1e-9));
    let (lo3, hi3) = lolli.cutting_z_interval_at_radius(3.0).unwrap();
    assert!(approx_eq(lo3, 3.0, 1e-9));
    assert!(approx_eq(hi3, 3.0, 1e-9));
    assert!(lolli.cutting_z_interval_at_radius(3.01).is_none());
    let lolli_dil = lolli.with_stock_allowance(0.5, 0.1);
    assert!(approx_eq(lolli_dil.cutting_radius_mm(), 3.5, 1e-9));
    assert!(approx_eq(lolli_dil.neck_radius_mm(), 2.0, 1e-9));
    assert!(approx_eq(
        lolli_dil.cutting_radius_at_dz(0.0).unwrap(),
        0.5,
        1e-9
    ));
    assert!(approx_eq(
        lolli_dil.cutting_radius_at_dz(3.0).unwrap(),
        3.5,
        1e-9
    ));
    assert!(approx_eq(
        lolli_dil.cutting_z_interval_at_radius(0.5).unwrap().0,
        0.0,
        1e-9
    ));

    // 2. SlotMill (D=12 -> R=6, H=4, rc=0.5 -> flat_r=5.5, neck=5 -> r_neck=2.5)
    let slot_g = CutterGeometry::SlotMill {
        diameter_mm: 12.0,
        cutting_thickness_mm: 4.0,
        corner_radius_mm: 0.5,
        neck_diameter_mm: 5.0,
        neck_length_mm: 18.0,
        overall_length_mm: 58.0,
        shank_diameter_mm: 6.0,
        flutes: 4,
    };
    let slot = AnalyticCutterEnvelope::from_geometry(&slot_g);
    assert!(slot.has_relieved_neck());
    assert!(slot.has_bounded_undercut_head());
    assert!(approx_eq(
        slot.cutting_radius_at_dz(2.0).unwrap(),
        6.0,
        1e-9
    ));
    assert!(approx_eq(
        slot.cutting_radius_at_dz(0.0).unwrap(),
        5.5,
        1e-9
    ));
    assert!(approx_eq(
        slot.cutting_radius_at_dz(4.0).unwrap(),
        5.5,
        1e-9
    ));
    assert!(slot.cutting_radius_at_dz(4.5).is_none());
    assert!(approx_eq(
        slot.assembly_radius_at_dz(10.0).unwrap(),
        2.5,
        1e-9
    ));
    assert!(approx_eq(
        slot.assembly_radius_at_dz(22.0).unwrap(),
        3.0,
        1e-9
    ));
    let (slo, shi) = slot.cutting_z_interval_at_radius(4.0).unwrap();
    assert!(approx_eq(slo, 0.0, 1e-9));
    assert!(approx_eq(shi, 4.0, 1e-9));
    let (slo_rim, shi_rim) = slot.cutting_z_interval_at_radius(6.0).unwrap();
    assert!(approx_eq(slo_rim, 0.5, 1e-9));
    assert!(approx_eq(shi_rim, 3.5, 1e-9));
    let slot_dil = slot.with_stock_allowance(0.25, 0.0);
    assert!(approx_eq(slot_dil.cutting_radius_mm(), 6.25, 1e-9));
    assert!(approx_eq(
        slot_dil.cutting_radius_at_dz(0.0).unwrap(),
        5.75,
        1e-9
    ));

    // 3. DovetailCutter (D_bot=12 -> R_bot=6, 60°, H=5, rc=0 -> R_top = 6 - 5/sqrt(3))
    let dove_g = CutterGeometry::DovetailCutter {
        diameter_mm: 12.0,
        side_angle_deg: 60.0,
        cutting_height_mm: 5.0,
        corner_radius_mm: 0.0,
        neck_diameter_mm: 5.5,
        neck_length_mm: 18.0,
        overall_length_mm: 58.0,
        shank_diameter_mm: 6.0,
        flutes: 4,
    };
    let dove = AnalyticCutterEnvelope::from_geometry(&dove_g);
    let tan60 = 3.0_f64.sqrt();
    let expected_r_top = 6.0 - 5.0 / tan60;
    assert!(dove.has_relieved_neck());
    assert!(dove.has_bounded_undercut_head());
    assert!(approx_eq(
        dove.cutting_radius_at_dz(0.0).unwrap(),
        6.0,
        1e-9
    ));
    assert!(approx_eq(
        dove.cutting_radius_at_dz(2.5).unwrap(),
        6.0 - 2.5 / tan60,
        1e-9
    ));
    assert!(approx_eq(
        dove.cutting_radius_at_dz(5.0).unwrap(),
        expected_r_top,
        1e-9
    ));
    assert!(dove.cutting_radius_at_dz(5.2).is_none());
    assert!(approx_eq(
        dove.assembly_radius_at_dz(10.0).unwrap(),
        2.75,
        1e-9
    ));
    assert!(approx_eq(
        dove.assembly_radius_at_dz(22.0).unwrap(),
        3.0,
        1e-9
    ));
    let (dlo, dhi) = dove.cutting_z_interval_at_radius(4.5).unwrap();
    assert!(approx_eq(dlo, 0.0, 1e-9));
    assert!(approx_eq(dhi, 1.5 * tan60, 1e-9));
    let (dlo_core, dhi_core) = dove.cutting_z_interval_at_radius(2.0).unwrap();
    assert!(approx_eq(dlo_core, 0.0, 1e-9));
    assert!(approx_eq(dhi_core, 5.0, 1e-9));
    let dove_dil = dove.with_stock_allowance(0.5, 0.0);
    assert!(approx_eq(dove_dil.cutting_radius_mm(), 6.5, 1e-9));
    assert!(approx_eq(
        dove_dil.cutting_radius_at_dz(5.0).unwrap(),
        expected_r_top + 0.5,
        1e-9
    ));
}

#[test]
fn effective_contact_diameter_covers_all_envelope_shapes_and_boundaries() {
    // Ball Ø10 mm (R = 5): 0 at flat center-tip, R at 30°, 2R at vertical wall
    let ball = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::BallEndmill {
        diameter_mm: 10.0,
        flute_length_mm: 20.0,
        overall_length_mm: 60.0,
        shank_diameter_mm: 10.0,
        flutes: 2,
    });
    assert!(approx_eq(
        ball.effective_contact_diameter_mm(1.0, 0.0),
        0.0,
        1e-12
    ));
    assert!(approx_eq(
        ball.effective_contact_diameter_mm(-1.0, 0.0),
        0.0,
        1e-12
    ));
    assert!(approx_eq(
        ball.effective_contact_diameter_mm(30.0_f64.to_radians().cos(), 0.5),
        5.0,
        1e-9
    ));
    assert!(approx_eq(
        ball.effective_contact_diameter_mm(0.0, 5.0),
        10.0,
        1e-9
    ));

    // BullNose Ø10 mm, corner R = 2 mm (r_flat = 3 mm): 6 mm flat bottom, 10 mm vertical wall
    let bull = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::BullNoseEndmill {
        diameter_mm: 10.0,
        corner_radius_mm: 2.0,
        flute_length_mm: 20.0,
        overall_length_mm: 60.0,
        shank_diameter_mm: 10.0,
        flutes: 4,
    });
    assert!(approx_eq(
        bull.effective_contact_diameter_mm(1.0, 0.0),
        6.0,
        1e-9
    ));
    assert!(approx_eq(
        bull.effective_contact_diameter_mm(30.0_f64.to_radians().cos(), 0.3),
        8.0,
        1e-9
    ));
    assert!(approx_eq(
        bull.effective_contact_diameter_mm(0.0, 2.0),
        10.0,
        1e-9
    ));

    // Conical / Chamfer 90° included (half angle 45°, tan = 1): tip D = 1 mm, upper D = 10 mm
    let cham = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::ChamferMill {
        diameter_mm: 10.0,
        tip_diameter_mm: 1.0,
        included_angle_deg: 90.0,
        flute_length_mm: 8.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 10.0,
        flutes: 2,
    });
    assert!(approx_eq(
        cham.effective_contact_diameter_mm(0.7, 0.0),
        1.0,
        1e-9
    ));
    assert!(approx_eq(
        cham.effective_contact_diameter_mm(0.7, 2.0),
        5.0,
        1e-9
    ));
    assert!(approx_eq(
        cham.effective_contact_diameter_mm(0.7, 20.0),
        10.0,
        1e-9
    ));

    // Lollipop Ø8 mm: symmetric across lower & upper hemispheres (`|cos(theta)|`)
    let lolli = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::LollipopEndmill {
        diameter_mm: 8.0,
        neck_diameter_mm: 3.0,
        flute_length_mm: 8.0,
        neck_length_mm: 20.0,
        overall_length_mm: 60.0,
        shank_diameter_mm: 6.0,
        flutes: 3,
    });
    assert!(approx_eq(
        lolli.effective_contact_diameter_mm(1.0, 0.0),
        0.0,
        1e-12
    ));
    assert!(approx_eq(
        lolli.effective_contact_diameter_mm(-0.5, 6.0),
        8.0 * 0.75_f64.sqrt(),
        1e-9
    ));
    assert!(approx_eq(
        lolli.effective_contact_diameter_mm(0.0, 4.0),
        8.0,
        1e-9
    ));

    // Flat, Face, SlotMill, ThreadMill -> outer cutting diameter
    let flat = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::FlatEndmill {
        diameter_mm: 6.0,
        flute_length_mm: 18.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 6.0,
        flutes: 3,
    });
    assert!(approx_eq(
        flat.effective_contact_diameter_mm(1.0, 0.0),
        6.0,
        1e-9
    ));

    let face = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::FaceMill {
        cutting_diameter_mm: 40.0,
        outside_diameter_mm: 44.0,
        corner_radius_mm: 0.8,
        flute_length_mm: 10.0,
        overall_length_mm: 45.0,
        shank_diameter_mm: 20.0,
        flutes: 5,
    });
    assert!(approx_eq(
        face.effective_contact_diameter_mm(1.0, 0.0),
        44.0,
        1e-9
    ));

    let slot = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::SlotMill {
        diameter_mm: 12.0,
        cutting_thickness_mm: 4.0,
        corner_radius_mm: 0.2,
        neck_diameter_mm: 5.0,
        neck_length_mm: 18.0,
        overall_length_mm: 55.0,
        shank_diameter_mm: 6.0,
        flutes: 4,
    });
    assert!(approx_eq(
        slot.effective_contact_diameter_mm(0.0, 2.0),
        12.0,
        1e-9
    ));

    let thread = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::ThreadMill {
        diameter_mm: 8.0,
        neck_diameter_mm: 4.5,
        neck_length_mm: 20.0,
        pitch_mm: 1.5,
        teeth_count: 3,
        thread_angle_deg: 60.0,
        flute_length_mm: 5.0,
        overall_length_mm: 55.0,
        shank_diameter_mm: 8.0,
        flutes: 3,
    });
    assert!(approx_eq(
        thread.effective_contact_diameter_mm(0.0, 2.5),
        8.0,
        1e-9
    ));

    // Dovetail Ø12 mm, 60°, H = 5 mm: tapers along flank when 0 < dz <= H
    let dove = AnalyticCutterEnvelope::from_geometry(&CutterGeometry::DovetailCutter {
        diameter_mm: 12.0,
        side_angle_deg: 60.0,
        cutting_height_mm: 5.0,
        corner_radius_mm: 0.0,
        neck_diameter_mm: 5.5,
        neck_length_mm: 18.0,
        overall_length_mm: 58.0,
        shank_diameter_mm: 6.0,
        flutes: 4,
    });
    let tan60 = 3.0_f64.sqrt();
    assert!(approx_eq(
        dove.effective_contact_diameter_mm(1.0, 0.0),
        12.0,
        1e-9
    ));
    assert!(approx_eq(
        dove.effective_contact_diameter_mm(0.5, 2.5),
        2.0 * (6.0 - 2.5 / tan60),
        1e-9
    ));
    assert!(approx_eq(
        dove.effective_contact_diameter_mm(0.5, 5.0),
        2.0 * (6.0 - 5.0 / tan60),
        1e-9
    ));
}
