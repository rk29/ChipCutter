#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_tools::{
    AnalyticCutterEnvelope, CutterGeometry, Tool, ToolAssemblyEnvelope, ToolAssemblyPart,
    builtin_workpiece_materials, default_starter_tool_library, derive_preset_for_material,
};

#[test]
fn derive_preset_for_material_invariants_across_all_builtin_materials_and_starter_tools() {
    let materials = builtin_workpiece_materials();
    let starter = default_starter_tool_library();
    assert!(
        !materials.is_empty(),
        "expected built-in workpiece materials"
    );
    assert!(!starter.tools.is_empty(), "expected starter tools");

    let max_rpm = 24_000.0;
    for mat in &materials {
        for tool in &starter.tools {
            let capped = derive_preset_for_material(tool, mat, Some(max_rpm));
            assert_eq!(
                capped.material_id.as_deref(),
                Some(mat.id.as_str()),
                "derived preset must bind to material {}",
                mat.id
            );
            assert!(
                capped.spindle_rpm.is_finite()
                    && capped.spindle_rpm > 0.0
                    && capped.spindle_rpm <= max_rpm + 1e-6,
                "invalid spindle_rpm {} for tool {} in {}",
                capped.spindle_rpm,
                tool.name,
                mat.id
            );
            assert!(
                capped.cutting_feed_mm_min.is_finite() && capped.cutting_feed_mm_min > 0.0,
                "invalid cutting_feed_mm_min for tool {} in {}",
                tool.name,
                mat.id
            );
            assert!(
                capped.lead_feed_mm_min.is_finite()
                    && capped.lead_feed_mm_min > 0.0
                    && capped.lead_feed_mm_min <= capped.cutting_feed_mm_min + 1e-6,
                "lead_feed must be positive and <= cutting_feed for tool {} in {}",
                tool.name,
                mat.id
            );
            assert!(
                capped.ramp_feed_mm_min.is_finite()
                    && capped.ramp_feed_mm_min > 0.0
                    && capped.ramp_feed_mm_min <= capped.cutting_feed_mm_min + 1e-6,
                "ramp_feed must be positive and <= cutting_feed for tool {} in {}",
                tool.name,
                mat.id
            );
            assert!(
                capped.plunge_feed_mm_min.is_finite()
                    && capped.plunge_feed_mm_min > 0.0
                    && capped.plunge_feed_mm_min <= capped.cutting_feed_mm_min + 1e-6,
                "plunge_feed must be positive and <= cutting_feed for tool {} in {}",
                tool.name,
                mat.id
            );
            assert!(
                capped.chipload_mm_tooth.is_finite() && capped.chipload_mm_tooth > 0.0,
                "invalid chipload for tool {} in {}",
                tool.name,
                mat.id
            );
            assert!(
                capped.default_stepdown_mm.is_finite() && capped.default_stepdown_mm > 0.0,
                "invalid stepdown for tool {} in {}",
                tool.name,
                mat.id
            );
            assert!(
                capped.default_stepover_mm.is_finite() && capped.default_stepover_mm > 0.0,
                "invalid stepover for tool {} in {}",
                tool.name,
                mat.id
            );

            let uncapped = derive_preset_for_material(tool, mat, None);
            assert!(
                uncapped.spindle_rpm >= capped.spindle_rpm - 1e-6,
                "uncapped RPM ({}) should be >= capped RPM ({}) for tool {} in {}",
                uncapped.spindle_rpm,
                capped.spindle_rpm,
                tool.name,
                mat.id
            );
        }
    }
}

#[test]
fn analytic_cutter_envelope_invariants_across_starter_tools() {
    let starter = default_starter_tool_library();
    let radial_allow = 0.2;
    let axial_allow = 0.1;
    let shrink = 0.1;

    for tool in &starter.tools {
        let env = AnalyticCutterEnvelope::from_geometry(&tool.geometry);
        let expanded_radial = env.with_stock_allowance(radial_allow, 0.0);
        let expanded_both = env.with_stock_allowance(radial_allow, axial_allow);
        let shrunk = env.with_radial_shrink(shrink);

        let tip_h = env.tip_profile_height_mm();
        assert!(
            tip_h.is_finite() && tip_h >= 0.0 && tip_h <= tool.geometry.flute_length_mm() + 1e-6,
            "tip_profile_height_mm ({tip_h}) out of bounds for {}",
            tool.name
        );

        let cut_r = match tool.geometry {
            CutterGeometry::FaceMill {
                cutting_diameter_mm,
                outside_diameter_mm,
                ..
            } => cutting_diameter_mm.max(outside_diameter_mm) * 0.5,
            _ => tool.geometry.cutting_diameter_mm() * 0.5,
        };
        assert!(
            cut_r.is_finite() && cut_r > 0.0,
            "positive cutting radius expected for {}",
            tool.name
        );

        // Negative or NaN dz must return None.
        assert_eq!(env.radius_at_dz(-1.0), None);
        assert_eq!(env.radius_at_dz(f64::NAN), None);

        // Positive finite radii at mid-flute and monotonic tip heights.
        let mid_flute_dz = (tip_h + 0.5 * (tool.geometry.flute_length_mm() - tip_h))
            .min(tool.geometry.flute_length_mm() * 0.5)
            .max(tip_h.min(tool.geometry.flute_length_mm() - 1e-3));
        if let Some(r_mid) = env.cutting_radius_at_dz(mid_flute_dz) {
            assert!(
                r_mid.is_finite() && r_mid >= 0.0 && r_mid <= cut_r + 1e-6,
                "mid-flute cutting radius {r_mid} invalid for {}",
                tool.name
            );
            if let Some(r_exp) = expanded_radial.cutting_radius_at_dz(mid_flute_dz) {
                assert!(
                    r_exp >= r_mid + radial_allow - 1e-5,
                    "radial stock allowance did not expand radius for {}: base={r_mid}, exp={r_exp}",
                    tool.name
                );
            }
            if let Some(r_both) = expanded_both.cutting_radius_at_dz(mid_flute_dz + axial_allow) {
                assert!(
                    r_both.is_finite() && r_both >= r_mid - 1e-5,
                    "combined stock allowance radius unexpectedly shrank for {}: base={r_mid}, exp={r_both}",
                    tool.name
                );
            }
            if r_mid > shrink + 1e-4
                && let Some(r_shrunk) = shrunk.cutting_radius_at_dz(mid_flute_dz)
            {
                assert!(
                    r_shrunk <= r_mid - shrink + 1e-5,
                    "radial shrink did not contract radius for {}: base={r_mid}, shrunk={r_shrunk}",
                    tool.name
                );
            }
        }

        // Tip profile dz(r) must be monotonically non-decreasing with r across [0, cut_r].
        let mut prev_dz: Option<f64> = None;
        for step in 0..=8 {
            let r = cut_r * (f64::from(step) / 8.0);
            if let Some(dz) = env.profile_dz_at_radius(r) {
                assert!(
                    dz.is_finite() && dz >= -1e-9,
                    "invalid profile_dz_at_radius({r})={dz} for {}",
                    tool.name
                );
                if let Some(prev) = prev_dz {
                    assert!(
                        dz + 1e-6 >= prev,
                        "non-monotonic profile_dz_at_radius for {} at r={r}: {dz} < {prev}",
                        tool.name
                    );
                }
                prev_dz = Some(dz);
            }
            if let Some((z_lo, z_hi)) = env.cutting_z_interval_at_radius(r) {
                assert!(
                    z_lo.is_finite() && z_hi.is_finite() && z_hi + 1e-6 >= z_lo,
                    "invalid cutting_z_interval_at_radius({r})=({z_lo}, {z_hi}) for {}",
                    tool.name
                );
            }
        }

        // Conical slope check for tapered / angled tip geometries.
        match tool.geometry {
            CutterGeometry::ChamferMill { .. } | CutterGeometry::TwistDrill { .. } => {
                let cot = env.conical_slope_cot();
                assert!(
                    cot.is_some_and(|c| c.is_finite() && c > 0.0),
                    "expected finite positive conical_slope_cot for {}",
                    tool.name
                );
            }
            _ => {}
        }

        // Assembly radius along shank must be finite and positive.
        for dz in [0.0, 1.0, 5.0, 18.0] {
            if let Some(r) = env.assembly_radius_at_dz(dz) {
                assert!(
                    r.is_finite() && r >= 0.0,
                    "invalid assembly_radius_at_dz({dz})={r} for {}",
                    tool.name
                );
            }
        }
    }
}

#[test]
fn tool_assembly_envelope_part_attribution_and_holder_transition() {
    let starter = default_starter_tool_library();
    for tool in &starter.tools {
        verify_tool_assembly_invariants(tool);
    }

    // Also verify a tool whose shank is strictly wider than its cutting diameter so
    // Flute -> Shank -> Holder part attribution transitions are all explicitly exercised.
    let mut stepped_shank = starter.tools[0].clone();
    stepped_shank.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: 2.0,
        flute_length_mm: 6.0,
        shank_diameter_mm: 6.0,
        overall_length_mm: 50.0,
        flutes: 2,
    };
    stepped_shank.stickout_length_mm = 20.0;
    verify_tool_assembly_invariants(&stepped_shank);

    let asm = ToolAssemblyEnvelope::from_tool(&stepped_shank);
    let (_, part_flute) = asm.min_dz_and_part_for_radius(0.5).unwrap();
    assert_eq!(part_flute, ToolAssemblyPart::Flute);

    let (dz_shank, part_shank) = asm.min_dz_and_part_for_radius(2.0).unwrap();
    assert_eq!(part_shank, ToolAssemblyPart::Shank);
    assert!((dz_shank - 6.0).abs() <= 1e-6);

    let holder_r = (asm.shank_radius_mm() + asm.holder_nut_radius_mm) * 0.5;
    if holder_r > asm.shank_radius_mm() + 1e-3 {
        let (dz_holder, part_holder) = asm.min_dz_and_part_for_radius(holder_r).unwrap();
        assert_eq!(part_holder, ToolAssemblyPart::Holder);
        assert!(dz_holder + 1e-6 >= stepped_shank.stickout_length_mm);
    }
}

fn verify_tool_assembly_invariants(tool: &Tool) {
    let asm = ToolAssemblyEnvelope::from_tool(tool);
    assert_eq!(asm.radius_at_dz(-0.5), None);
    assert_eq!(asm.radius_at_dz(f64::NAN), None);
    assert_eq!(asm.min_dz_and_part_for_radius(-0.1), None);
    assert_eq!(asm.min_dz_and_part_for_radius(f64::NAN), None);

    // At stickout and above, radius_at_dz matches holder_radius_at_dz.
    let stickout = tool.stickout_length_mm.max(tool.geometry.flute_length_mm());
    for dz in [stickout, stickout + 10.0, stickout + 40.0] {
        let r = asm.radius_at_dz(dz).expect("holder dz should yield radius");
        let expected = asm.holder_radius_at_dz(dz);
        assert!(
            r.is_finite() && r > 0.0 && (r - expected).abs() <= 1e-9,
            "holder radius mismatch at dz={dz} for {}: got {r}, expected {expected}",
            tool.name
        );
    }

    // Within cutting radius, attribution must be Flute with non-negative finite dz.
    let r_flute = (tool.geometry.cutting_diameter_mm() * 0.25).max(1e-3);
    let (dz_flute, part_flute) = asm
        .min_dz_and_part_for_radius(r_flute)
        .expect("cutting radius should map to Flute");
    assert_eq!(
        part_flute,
        ToolAssemblyPart::Flute,
        "expected Flute part at r={r_flute} for {}",
        tool.name
    );
    assert!(dz_flute.is_finite() && dz_flute >= 0.0);

    // Beyond max_assembly_radius_mm(), no part can reach that radius.
    assert_eq!(
        asm.min_dz_and_part_for_radius(asm.max_assembly_radius_mm() + 5.0),
        None,
        "radius beyond max_assembly_radius_mm must return None for {}",
        tool.name
    );
}
