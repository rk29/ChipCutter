use chip_stock::SimColoredVertex;
use chip_tools::{ProfileZone, Tool, ToolAssemblyEnvelope};

/// Canonical arc subdivision count used when revolving curved cutter profiles into 3D meshes.
pub const CANONICAL_TOOL_MESH_ARC_SEGMENTS: usize = 24;

/// Revolved 3D triangle mesh for a [`Tool`] (`tip = (0, 0, 0)`, axis = `+Z` in Setup WCS).
#[derive(Debug, Clone, Default)]
pub struct SimToolMesh {
    pub vertices: Vec<SimColoredVertex>,
    pub indices: Vec<u32>,
}

/// Builds a 3D surface-of-revolution mesh for `tool` (`tip = (0, 0, 0)`, spindle up = `+Z`)
/// directly from canonical [`chip_tools::ToolAssemblyEnvelope::revolved_assembly_profile`].
///
/// Distinct colors distinguish:
/// 1. **Cutting Flutes / V-Tooth Band** (`ProfileZone::Cutting`)
/// 2. **Relieved Neck** (`ProfileZone::Neck`)
/// 3. **Non-Cutting Shank** (`ProfileZone::Shank`)
/// 4. **Collet Nut, Holder Cone & Upper Body** (`ProfileZone::Holder`, flat step at `stickout_length_mm`)
pub fn build_cutter_assembly_mesh(
    tool: &Tool,
    radial_slices: u32,
    crash_highlight: bool,
) -> SimToolMesh {
    let asm = ToolAssemblyEnvelope::from_tool(tool);
    let slices = radial_slices.clamp(12, 96) as usize;

    let (flute_color, neck_color, shank_color, holder_color) = if crash_highlight {
        (
            [0.98, 0.20, 0.22, 1.0],
            [0.95, 0.28, 0.23, 1.0],
            [0.92, 0.34, 0.24, 1.0],
            [0.78, 0.16, 0.18, 1.0],
        )
    } else {
        (
            [0.94, 0.75, 0.24, 1.0], // TiAlN / ZrN gold cutting flutes
            [0.75, 0.79, 0.85, 1.0], // Relieved cylindrical neck
            [0.68, 0.73, 0.79, 1.0], // Ground carbide shank
            [0.24, 0.27, 0.32, 1.0], // Anodized collet nut / holder
        )
    };

    let stations = asm.revolved_assembly_profile(CANONICAL_TOOL_MESH_ARC_SEGMENTS);

    let mut mesh = SimToolMesh::default();
    let mut start = 0usize;
    while start < stations.len() {
        let zone = stations[start].zone;
        let mut end = start + 1;
        while end < stations.len() && stations[end].zone == zone {
            end += 1;
        }
        let color = match zone {
            ProfileZone::Cutting => flute_color,
            ProfileZone::Neck => neck_color,
            ProfileZone::Shank => shank_color,
            ProfileZone::Holder => holder_color,
        };
        let pts: Vec<(f64, f64)> = stations[start..end]
            .iter()
            .map(|st| (st.r_mm, st.z_mm))
            .collect();
        append_revolved_strip(&mut mesh, &pts, slices, color);
        start = end;
    }
    mesh
}

fn append_revolved_strip(
    mesh: &mut SimToolMesh,
    pts: &[(f64, f64)],
    slices: usize,
    color_rgba: [f32; 4],
) {
    for seg in pts.windows(2) {
        let (r0, z0) = seg[0];
        let (r1, z1) = seg[1];
        let dr = r1 - r0;
        let dz = z1 - z0;
        let seg_len = dr.hypot(dz);
        if seg_len <= 1e-6 {
            continue;
        }
        // Outward normal in `(r, z)` meridional plane for curve walking bottom -> top: `(dz, -dr) / len`
        let nr = (dz / seg_len) as f32;
        let nz = (-dr / seg_len) as f32;

        let base_idx = mesh.vertices.len() as u32;
        for s in 0..=slices {
            let theta = std::f64::consts::TAU * (s as f64 / slices as f64);
            let (sin_t, cos_t) = theta.sin_cos();
            let c = cos_t as f32;
            let si = sin_t as f32;
            let n = [nr * c, nr * si, nz];

            mesh.vertices.push(SimColoredVertex {
                pos_mm: [(r0 * cos_t) as f32, (r0 * sin_t) as f32, z0 as f32],
                normal: n,
                color_rgba,
            });
            mesh.vertices.push(SimColoredVertex {
                pos_mm: [(r1 * cos_t) as f32, (r1 * sin_t) as f32, z1 as f32],
                normal: n,
                color_rgba,
            });
        }

        for s in 0..(slices as u32) {
            let i0 = base_idx + 2 * s;
            let i1 = i0 + 1;
            let i2 = i0 + 2;
            let i3 = i0 + 3;
            if r0 > 1e-5 {
                mesh.indices.extend_from_slice(&[i0, i2, i1]);
            }
            if r1 > 1e-5 {
                mesh.indices.extend_from_slice(&[i1, i2, i3]);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::{DisplayUnit, approx_eq};
    use chip_stock::RadialCutterProfile;
    use chip_tools::{
        CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId, default_starter_tool_library,
        starter_undercut_tools,
    };

    use super::*;

    #[test]
    fn starter_library_revolved_cutter_meshes_are_non_empty_and_indexed() {
        let lib = default_starter_tool_library();
        assert_eq!(lib.tools.len(), 10);
        for t in &lib.tools {
            let mesh = build_cutter_assembly_mesh(t, 24, false);
            assert!(!mesh.vertices.is_empty());
            assert_eq!(mesh.indices.len() % 3, 0);
        }
    }

    #[test]
    fn thread_mill_single_point_and_multi_form_revolved_meshes_match_profile() {
        let lib = default_starter_tool_library();
        let sp_tool = &lib.tools[8]; // T9: Ø4.75mm single-point 60° thread mill
        let sp = RadialCutterProfile::from_tool(sp_tool);

        let mf_tool = Tool {
            id: ToolId("tm_multiform".to_string()),
            tool_number: 11,
            length_offset_number: 11,
            diameter_offset_number: 11,
            name: "6mm Multi-Form M8x1.25 Thread Mill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::ThreadMill {
                diameter_mm: 6.0,
                pitch_mm: 1.25,
                teeth_count: 4,
                thread_angle_deg: 60.0,
                flute_length_mm: 5.0,
                neck_diameter_mm: 3.6,
                neck_length_mm: 18.0,
                overall_length_mm: 58.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            presets: Vec::new(),
        };
        let mf = RadialCutterProfile::from_tool(&mf_tool);

        for (tool, prof, expected_crests) in [(sp_tool, sp, 1usize), (&mf_tool, mf, 4usize)] {
            for crash_hl in [false, true] {
                let mesh = build_cutter_assembly_mesh(tool, 32, crash_hl);
                assert!(!mesh.vertices.is_empty());
                assert_eq!(mesh.indices.len() % 3, 0);
                for &idx in &mesh.indices {
                    assert!((idx as usize) < mesh.vertices.len());
                }

                let mut max_r_flute = 0.0_f64;
                let mut max_r_neck = 0.0_f64;
                let mut max_r_shank = 0.0_f64;
                let mut crest_z_levels: Vec<i32> = Vec::new();

                for v in &mesh.vertices {
                    let n_len = (f64::from(v.normal[0]).powi(2)
                        + f64::from(v.normal[1]).powi(2)
                        + f64::from(v.normal[2]).powi(2))
                    .sqrt();
                    assert!(
                        (n_len - 1.0).abs() < 1e-3,
                        "vertex normal must be unit length, got {n_len}"
                    );
                    let r = f64::from(v.pos_mm[0]).hypot(f64::from(v.pos_mm[1]));
                    let z = f64::from(v.pos_mm[2]);
                    if (0.0..=prof.flute_length_mm + 1e-4).contains(&z) {
                        max_r_flute = max_r_flute.max(r);
                        if (r - prof.cutting_radius_mm).abs() < 1e-3 {
                            let z_bucket = (z * 100.0).round() as i32;
                            if !crest_z_levels.contains(&z_bucket) {
                                crest_z_levels.push(z_bucket);
                            }
                        }
                    } else if (z - prof.neck_length_mm).abs() < 1e-3 {
                        max_r_neck = max_r_neck.max(r);
                    } else if (z - prof.stickout_length_mm).abs() < 1e-3
                        && r <= prof.shank_radius_mm + 1e-3
                    {
                        max_r_shank = max_r_shank.max(r);
                    }
                }

                assert!(
                    approx_eq(max_r_flute, prof.cutting_radius_mm, 1e-3),
                    "flute band max radius {max_r_flute} != {}",
                    prof.cutting_radius_mm
                );
                assert!(
                    approx_eq(max_r_neck, prof.neck_radius_mm, 1e-3),
                    "relieved neck max radius {max_r_neck} != {}",
                    prof.neck_radius_mm
                );
                assert!(
                    max_r_neck < max_r_flute - 0.5,
                    "relieved neck ({max_r_neck}) must be visibly narrower than tooth crest ({max_r_flute})"
                );
                assert!(
                    approx_eq(max_r_shank, prof.shank_radius_mm, 1e-3),
                    "shank max radius {max_r_shank} != {}",
                    prof.shank_radius_mm
                );
                assert_eq!(
                    crest_z_levels.len(),
                    expected_crests,
                    "expected {expected_crests} distinct V-tooth crest rings, got {crest_z_levels:?}"
                );
            }
        }
    }

    fn make_test_tool(id: &str, name: &str, stickout: f64, geometry: CutterGeometry) -> Tool {
        Tool {
            id: ToolId(id.to_string()),
            tool_number: 27,
            length_offset_number: 27,
            diameter_offset_number: 27,
            name: name.to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: stickout,
            geometry,
            presets: Vec::new(),
        }
    }

    #[test]
    fn all_eleven_cutter_geometry_variants_match_analytic_envelope_within_0_01_mm() {
        use chip_tools::AnalyticCutterEnvelope;

        let mut all_eleven = default_starter_tool_library().tools;
        all_eleven.extend(starter_undercut_tools());

        // Carvera T27: 20 deg V-engraving bit with 0.1 mm flat tip
        let vbit_20 = make_test_tool(
            "carvera_t27",
            "T27 20deg 0.1mm V-Bit",
            20.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 3.175,
                tip_diameter_mm: 0.1,
                included_angle_deg: 20.0,
                flute_length_mm: 12.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 3.175,
                flutes: 1,
            },
        );
        // Flute-capped 20 deg V-bit (flute_length_mm = 3.0 mm -> max cutting radius ~0.579 mm)
        let vbit_20_capped = make_test_tool(
            "vbit_20_capped",
            "20deg 0.1mm Short-Flute V-Bit",
            18.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 3.175,
                tip_diameter_mm: 0.1,
                included_angle_deg: 20.0,
                flute_length_mm: 3.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 3.175,
                flutes: 1,
            },
        );
        // Carvera T28: 5 deg per side, R0.5 mm (1.0 mm tip) tapered ball-nose endmill
        let tapered_ball_5 = make_test_tool(
            "carvera_t28",
            "T28 R0.5 5deg Tapered Ball",
            22.0,
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: 1.0,
                taper_angle_deg: 5.0,
                flute_length_mm: 15.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 3.175,
                flutes: 2,
            },
        );
        all_eleven.push(vbit_20.clone());
        all_eleven.push(vbit_20_capped.clone());
        all_eleven.push(tapered_ball_5.clone());

        let cutting_color = [0.94_f32, 0.75, 0.24, 1.0];
        let mut seen_kinds = std::collections::BTreeSet::new();
        for tool in &all_eleven {
            seen_kinds.insert(tool.geometry.kind_label());
            let env = AnalyticCutterEnvelope::from_geometry(&tool.geometry);
            let mesh = build_cutter_assembly_mesh(tool, 24, false);
            assert!(
                !mesh.vertices.is_empty() && !mesh.indices.is_empty(),
                "mesh for '{}' must be non-empty",
                tool.name
            );
            assert_eq!(mesh.indices.len() % 3, 0);
            for &idx in &mesh.indices {
                assert!((idx as usize) < mesh.vertices.len());
            }

            let mut max_r = 0.0_f32;
            let mut min_z = f32::INFINITY;
            let mut max_z = f32::NEG_INFINITY;
            let mut max_cutting_z = 0.0_f64;
            let mut cutting_pts: Vec<(f64, f64)> = Vec::new();
            for v in &mesh.vertices {
                assert!(v.pos_mm.iter().all(|c| c.is_finite()));
                let nlen = (v.normal[0] * v.normal[0]
                    + v.normal[1] * v.normal[1]
                    + v.normal[2] * v.normal[2])
                    .sqrt();
                assert!(
                    (nlen - 1.0).abs() < 1e-3,
                    "non-unit normal on '{}': len={nlen}",
                    tool.name
                );
                let r = v.pos_mm[0].hypot(v.pos_mm[1]);
                if r > 0.25 {
                    let radial_dot = (v.pos_mm[0] * v.normal[0] + v.pos_mm[1] * v.normal[1]) / r;
                    assert!(
                        radial_dot >= -0.05,
                        "inward normal on '{}' at pos={:?}, n={:?}",
                        tool.name,
                        v.pos_mm,
                        v.normal
                    );
                }
                if v.color_rgba == cutting_color {
                    let rf = f64::from(r);
                    let zf = f64::from(v.pos_mm[2]);
                    max_cutting_z = max_cutting_z.max(zf);
                    cutting_pts.push((rf, zf));
                }
                max_r = max_r.max(r);
                min_z = min_z.min(v.pos_mm[2]);
                max_z = max_z.max(v.pos_mm[2]);
            }
            assert!(min_z.abs() < 1e-3, "tip of '{}' must sit at Z=0", tool.name);
            assert!(max_z > tool.stickout_length_mm as f32 + 20.0);
            assert!(max_r >= (0.5 * tool.geometry.cutting_diameter_mm()) as f32 - 0.1);
            assert!(
                !cutting_pts.is_empty(),
                "'{}' must emit cutting-zone vertices",
                tool.name
            );

            // Verify every interior cutting vertex `(r, z)` matches AnalyticCutterEnvelope within <= 0.01 mm
            // and boundary cap vertices never exceed the analytic radius (zero mushroom flanges).
            let mut max_r_at_zero = 0.0_f64;
            let mut max_r_at_top = 0.0_f64;
            let flute_max_z = env.flute_length_mm();
            for &(r, z) in &cutting_pts {
                assert!(
                    z >= -1e-5 && z <= flute_max_z + 1e-5,
                    "'{}': cutting vertex z={z:.6} outside analytic cutting head [0, {flute_max_z:.6}]",
                    tool.name
                );
                let z_clamped = z.clamp(0.0, flute_max_z);
                let expected = env.cutting_radius_at_dz(z_clamped).unwrap_or_else(|| {
                    panic!(
                        "'{}': cutting vertex z={z_clamped:.4} missing from analytic envelope [0, {flute_max_z:.4}]",
                        tool.name
                    )
                });
                if z <= 1e-4 {
                    max_r_at_zero = max_r_at_zero.max(r);
                    assert!(
                        r <= expected + 0.01,
                        "'{}': z=0 vertex r={r:.4} exceeds analytic {expected:.4}",
                        tool.name
                    );
                } else if z >= max_cutting_z - 1e-4 {
                    max_r_at_top = max_r_at_top.max(r);
                    assert!(
                        r <= expected + 0.01,
                        "'{}': top vertex r={r:.4} exceeds analytic {expected:.4}",
                        tool.name
                    );
                } else {
                    assert!(
                        (r - expected).abs() <= 0.01,
                        "'{}': 3D mesh cutting vertex at z={z:.4} has r={r:.4}, expected {expected:.4} (err={:.4} mm)",
                        tool.name,
                        (r - expected).abs()
                    );
                }
            }
            let expected_zero = env.cutting_radius_at_dz(0.0).unwrap();
            assert!(
                (max_r_at_zero - expected_zero).abs() <= 0.01,
                "'{}': z=0 max r={max_r_at_zero:.4} != analytic {expected_zero:.4}",
                tool.name
            );
            let expected_top = env
                .cutting_radius_at_dz(max_cutting_z.min(flute_max_z))
                .unwrap();
            assert!(
                (max_r_at_top - expected_top).abs() <= 0.01,
                "'{}': top z={max_cutting_z:.4} max r={max_r_at_top:.4} != analytic {expected_top:.4}",
                tool.name
            );
        }
        assert_eq!(
            seen_kinds.len(),
            11,
            "expected all 11 CutterGeometry variants covered, got {seen_kinds:?}"
        );

        // Exact (r_tip, 0) corner on 20 deg V-bit and flute-capped 0.579 mm upper radius
        let mesh_v20 = build_cutter_assembly_mesh(&vbit_20, 24, false);
        assert!(
            mesh_v20.vertices.iter().any(|v| {
                v.color_rgba == cutting_color
                    && v.pos_mm[2].abs() < 1e-4
                    && (f64::from(v.pos_mm[0]).hypot(f64::from(v.pos_mm[1])) - 0.05).abs() < 1e-4
            }),
            "20 deg 0.1 mm-tip V-bit mesh must contain exact (r_tip=0.05, z=0) corner vertex"
        );
        let mesh_capped = build_cutter_assembly_mesh(&vbit_20_capped, 24, false);
        let capped_max_r = mesh_capped
            .vertices
            .iter()
            .filter(|v| v.color_rgba == cutting_color)
            .map(|v| f64::from(v.pos_mm[0]).hypot(f64::from(v.pos_mm[1])))
            .fold(0.0_f64, f64::max);
        let expected_capped_r = 0.05 + 3.0 * 10.0_f64.to_radians().tan();
        assert!(
            (capped_max_r - expected_capped_r).abs() < 1e-3,
            "flute-capped 20 deg V-bit max cutting radius {capped_max_r:.4} != {expected_capped_r:.4} mm"
        );

        // Exact (r_tan, z_tan) tangent join vertex on 5 deg tapered ball nose
        let (r_tan, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(1.0, 5.0);
        let mesh_tb = build_cutter_assembly_mesh(&tapered_ball_5, 24, false);
        assert!(
            mesh_tb.vertices.iter().any(|v| {
                v.color_rgba == cutting_color
                    && (f64::from(v.pos_mm[2]) - z_tan).abs() < 1e-4
                    && (f64::from(v.pos_mm[0]).hypot(f64::from(v.pos_mm[1])) - r_tan).abs() < 1e-4
            }),
            "5 deg tapered ball mesh must contain exact tangent join vertex (r_tan={r_tan:.4}, z_tan={z_tan:.4})"
        );
    }

    #[test]
    fn revolved_mesh_holder_has_flat_stickout_step_and_matches_assembly_envelope_within_0_01_mm() {
        let holder_color = [0.24_f32, 0.27, 0.32, 1.0];
        let mut catalog = default_starter_tool_library().tools;
        catalog.extend(starter_undercut_tools());

        for tool in &catalog {
            let asm = ToolAssemblyEnvelope::from_tool(tool);
            let mesh = build_cutter_assembly_mesh(tool, 32, false);
            let stickout_z = asm.holder.stickout_length_mm;
            let nut_r = asm.holder.nut_radius_mm;
            let body_r = asm.holder.body_radius_mm;
            let cone_z0 = asm.holder.cone_z0_mm;
            let cone_z1 = asm.holder.cone_z1_mm;
            let top_z = asm.holder.visual_body_top_z_mm;

            // Exact flat step at z = stickout_z: mesh MUST reach full nut_r at stickout_z
            // with zero phantom 6 mm collet chamfer gap.
            let max_r_at_stickout = mesh
                .vertices
                .iter()
                .filter(|v| {
                    v.color_rgba == holder_color
                        && (f64::from(v.pos_mm[2]) - stickout_z).abs() < 1e-3
                })
                .map(|v| f64::from(v.pos_mm[0]).hypot(f64::from(v.pos_mm[1])))
                .fold(0.0_f64, f64::max);
            assert!(
                (max_r_at_stickout - nut_r).abs() <= 0.01,
                "'{}': at z=stickout ({stickout_z:.2}), 3D mesh holder max r={max_r_at_stickout:.4} != nut_r={nut_r:.4}",
                tool.name
            );

            // Sample outer radius along the entire assembly: flutes, neck, shank, nut, cone, upper body
            let sample_mesh_outer_r = |z: f64| -> Option<f64> {
                let mut best: Option<f64> = None;
                for tri in mesh.indices.as_chunks::<3>().0 {
                    let vs = [
                        &mesh.vertices[tri[0] as usize],
                        &mesh.vertices[tri[1] as usize],
                        &mesh.vertices[tri[2] as usize],
                    ];
                    for (ia, ib) in [(0, 1), (1, 2), (2, 0)] {
                        let a = vs[ia];
                        let b = vs[ib];
                        let za = f64::from(a.pos_mm[2]);
                        let zb = f64::from(b.pos_mm[2]);
                        if z < za.min(zb) - 1e-4 || z > za.max(zb) + 1e-4 {
                            continue;
                        }
                        let r = if (zb - za).abs() <= 1e-6 {
                            f64::from(a.pos_mm[0])
                                .hypot(f64::from(a.pos_mm[1]))
                                .max(f64::from(b.pos_mm[0]).hypot(f64::from(b.pos_mm[1])))
                        } else {
                            let t = ((z - za) / (zb - za)).clamp(0.0, 1.0);
                            let x = f64::from(a.pos_mm[0])
                                + t * (f64::from(b.pos_mm[0]) - f64::from(a.pos_mm[0]));
                            let y = f64::from(a.pos_mm[1])
                                + t * (f64::from(b.pos_mm[1]) - f64::from(a.pos_mm[1]));
                            x.hypot(y)
                        };
                        best = Some(best.map_or(r, |prev| prev.max(r)));
                    }
                }
                best
            };

            let holder_probes = [
                stickout_z + 0.1,
                stickout_z + 3.0,
                stickout_z + 9.0,
                cone_z0,
                0.5 * (cone_z0 + cone_z1),
                cone_z1,
                top_z - 0.5,
            ];
            for z in holder_probes {
                let expected = asm.radius_at_dz(z).unwrap();
                let actual = sample_mesh_outer_r(z).unwrap();
                assert!(
                    (actual - expected).abs() <= 0.01,
                    "'{}': 3D mesh holder radius at z={z:.2} is {actual:.4}, expected {expected:.4}",
                    tool.name
                );
            }
            assert!(
                (sample_mesh_outer_r(cone_z1 + 5.0).unwrap() - body_r).abs() <= 0.01,
                "'{}': upper holder body must match body_r={body_r:.4}",
                tool.name
            );
        }
    }
}
