//! Exact analytical `f64` 3-Axis Surface Machining Kernel (`Drop-Cutter` & `Push-Cutter`).
//!
//! Operates in active Setup WCS coordinates over [`SurfaceMesh3D`], built seamlessly from either
//! imported triangle meshes (`STL`/`OBJ`/`3MF`) or tessellated STEP B-Rep solids.

pub mod chords;
pub mod cutter;
pub mod drop_cutter;
pub mod levels;
pub mod linking;
pub mod overhang_guard;
pub mod push_cutter;
pub mod rest_mask;
pub mod slab_projection;

/// Backwards-compatible re-export facade for callers importing `surface3d::finishing::*`.
pub mod finishing {
    pub use super::chords::*;
    pub use super::linking::*;
    pub use super::rest_mask::*;
}

use std::ops::Deref;

use chip_bvh::{ClosestPointHit, FlatBvh, RayHit, Tri3D, TriMesh3D};
use chip_cad::{BodyId, CadDocument, MeshTriangle};
use chip_math::{Aabb3, DVec3, RigidFrame3};

pub use chords::{
    refine_convex_chords_3d, simplify_3d_polyline_gouge_safe, simplify_3d_polyline_rdp,
    stepover_for_cusp_height,
};
pub use cutter::{AssemblyClearanceSpec, SurfaceCutterProfile, SurfaceCutterShape};
pub use drop_cutter::{
    DropCutterDetail, drop_cutter_points_parallel, drop_cutter_z,
    drop_cutter_z_detailed_with_scratch, drop_cutter_z_with_scratch,
};
pub use levels::{
    ResolvedBoundary2D, clip_polyline_to_region, detect_flat_plateaus, rect_region_2d,
    resolve_3d_boundary_config_detailed, resolve_3d_containment_region_detailed,
    sample_surface_slope_deg, stock_xy_region,
};
pub use linking::{
    SurfaceLinkConfig, emit_final_surface_retract, emit_surface_safe_link_with_avoid,
    is_overhang_shadow_transition, split_chains_at_overhang_cliffs,
    suppress_overhang_shadow_residuals,
};
pub use overhang_guard::{
    OverhangGuardReport, check_2d_toolpath_against_overhangs, check_hole_column_overhang,
    clip_2d_contour_outside_overhangs, is_2d_arc_clear_of_avoid, is_2d_segment_clear_of_avoid,
};
#[cfg(test)]
pub use push_cutter::push_cutter_region_z;
pub use push_cutter::{PushCutterField, slice_surface_contours_z};
pub use rest_mask::{
    RestMaskGrid2D, build_3d_rest_mask, compute_morphological_rest_residual, region_aabb_2d,
};
pub use slab_projection::project_surface_z_slab_xy;

/// WCS-space canonical `f64` triangle surface mesh backed zero-copy by a [`chip_bvh::TriMesh3D`].
#[derive(Debug, Clone, Default)]
pub struct SurfaceMesh3D {
    pub mesh: TriMesh3D,
}

impl Deref for SurfaceMesh3D {
    type Target = TriMesh3D;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.mesh
    }
}

impl AsRef<TriMesh3D> for SurfaceMesh3D {
    #[inline]
    fn as_ref(&self) -> &TriMesh3D {
        &self.mesh
    }
}

impl SurfaceMesh3D {
    /// Wraps a canonical [`chip_bvh::TriMesh3D`] as a [`SurfaceMesh3D`] with zero copy or BVH rebuild.
    #[inline]
    pub fn from_tri_mesh(mesh: TriMesh3D) -> Self {
        Self { mesh }
    }

    /// Builds a [`SurfaceMesh3D`] from pre-computed WCS vertices, triangles, and overall bounds.
    pub fn from_indexed_triangles(
        vertices_wcs: Vec<DVec3>,
        triangles: Vec<MeshTriangle>,
        aabb_wcs: Aabb3,
    ) -> Self {
        let aabbs: Vec<Aabb3> = triangles.iter().map(|t| t.aabb).collect();
        let bvh = FlatBvh::build(&aabbs);
        let tri3ds = triangles
            .into_iter()
            .map(|t| Tri3D {
                indices: t.indices,
                face_id: 0,
                normal: t.normal,
                aabb: t.aabb,
            })
            .collect();
        Self {
            mesh: TriMesh3D {
                vertices: vertices_wcs,
                triangles: tri3ds,
                bounds: aabb_wcs,
                bvh,
            },
        }
    }

    /// Builds a unified [`SurfaceMesh3D`] in Setup WCS from all targeted bodies (`doc.meshes`
    /// and/or `doc.render_mesh.pick_triangles` for STEP B-Rep solids).
    pub fn from_cad_document(
        doc: &CadDocument,
        target_bodies: &[BodyId],
        setup_frame: &RigidFrame3,
    ) -> Self {
        Self::from_tri_mesh(doc.build_wcs_tri_mesh(target_bodies, setup_frame))
    }

    /// Builds a minimal [`SurfaceMesh3D`] directly from raw WCS triangles (useful for analytical unit tests).
    pub fn from_raw_triangles(raw_tris: &[[DVec3; 3]]) -> Self {
        Self::from_tri_mesh(TriMesh3D::from_raw_triangles(raw_tris))
    }

    /// Casts an exact `f64` ray against this surface mesh in `O(log N)` front-to-back order.
    #[inline]
    pub fn raycast(&self, origin: DVec3, dir: DVec3, max_t: f64) -> Option<RayHit> {
        self.mesh.raycast(origin, dir, max_t)
    }

    /// Finds the exact `f64` closest point on this surface mesh to `point` in `O(log N)` time.
    #[inline]
    pub fn closest_point(&self, point: DVec3) -> Option<ClosestPointHit> {
        self.mesh.closest_point(point)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{MeshImportOptions, load_mesh_cad_document};
    use chip_fixtures::sample_sculpted_dome_stl_bytes;
    use chip_math::{DVec2, DVec3, DisplayUnit, RigidFrame3, approx_eq};
    use chip_tools::CutterGeometry;

    use crate::{
        BoxAnchor27, RegionSet2D, Setup, WcsOriginMode, WorkOffsetSlot,
        surface3d::{
            SurfaceCutterProfile, SurfaceMesh3D, drop_cutter_points_parallel, drop_cutter_z,
            push_cutter_region_z, slice_surface_contours_z,
        },
    };

    fn make_flat(d: f64) -> CutterGeometry {
        CutterGeometry::FlatEndmill {
            diameter_mm: d,
            flute_length_mm: 24.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: d,
            flutes: 3,
        }
    }

    fn make_ball(d: f64) -> CutterGeometry {
        CutterGeometry::BallEndmill {
            diameter_mm: d,
            flute_length_mm: 24.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: d,
            flutes: 2,
        }
    }

    fn make_bull(d: f64, rc: f64) -> CutterGeometry {
        CutterGeometry::BullNoseEndmill {
            diameter_mm: d,
            corner_radius_mm: rc,
            flute_length_mm: 24.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: d,
            flutes: 3,
        }
    }

    fn make_vbit(d: f64, tip_d: f64, angle_deg: f64) -> CutterGeometry {
        CutterGeometry::ChamferMill {
            diameter_mm: d,
            tip_diameter_mm: tip_d,
            included_angle_deg: angle_deg,
            flute_length_mm: 16.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: d,
            flutes: 2,
        }
    }

    #[test]
    fn drop_cutter_exact_plane_edge_and_vertex_contacts_to_sub_micron() {
        // 45° ramp triangle `z = x` over `[0..20] x [-10..10]`
        let ramp = SurfaceMesh3D::from_raw_triangles(&[
            [
                DVec3::new(0.0, -10.0, 0.0),
                DVec3::new(20.0, -10.0, 20.0),
                DVec3::new(20.0, 10.0, 20.0),
            ],
            [
                DVec3::new(0.0, -10.0, 0.0),
                DVec3::new(20.0, 10.0, 20.0),
                DVec3::new(0.0, 10.0, 0.0),
            ],
        ]);

        let x = 10.0;
        let y = 0.0;

        // 1. Flat Ø6 (R=3): uphill rim touches at x + 3 -> z_tip = 13.0 exact!
        let flat = SurfaceCutterProfile::from_tool_geometry(&make_flat(6.0), 0.0, 0.0);
        let z_flat = drop_cutter_z(&ramp, &flat, x, y, -100.0).unwrap();
        assert!(
            (z_flat - 13.0).abs() < 1e-9,
            "flat on 45° ramp expected 13.0, got {z_flat}"
        );

        // 2. Ball Ø6 (R=3): on 45° ramp (nz = 1/sqrt(2)), z_center = x + R*sqrt(2), so z_tip = x + R*(sqrt(2) - 1)
        let ball = SurfaceCutterProfile::from_tool_geometry(&make_ball(6.0), 0.0, 0.0);
        let expected_ball = x + 3.0 * (2.0_f64.sqrt() - 1.0);
        let z_ball = drop_cutter_z(&ramp, &ball, x, y, -100.0).unwrap();
        assert!(
            (z_ball - expected_ball).abs() < 1e-9,
            "ball on 45° ramp expected {expected_ball}, got {z_ball}"
        );

        // 3. Bull-Nose Ø10, Rc=2 (r_flat=3, rc=2): z_tip = x + r_flat*1 + rc*(sqrt(2) - 1)
        let bull = SurfaceCutterProfile::from_tool_geometry(&make_bull(10.0, 2.0), 0.0, 0.0);
        let expected_bull = x + 3.0 + 2.0 * (2.0_f64.sqrt() - 1.0);
        let z_bull = drop_cutter_z(&ramp, &bull, x, y, -100.0).unwrap();
        assert!(
            (z_bull - expected_bull).abs() < 1e-9,
            "bull-nose on 45° ramp expected {expected_bull}, got {z_bull}"
        );

        // 4. 60° V-Bit (Ø8, tip=0, half_angle=30°, cone slope = cot(30°) = sqrt(3) > 1):
        // Ramp slope (1.0) < cone slope (1.732), so sharp tip contacts ramp directly at `z_tip = 10.0`!
        let v60 = SurfaceCutterProfile::from_tool_geometry(&make_vbit(8.0, 0.0, 60.0), 0.0, 0.0);
        let z_v60 = drop_cutter_z(&ramp, &v60, x, y, -100.0).unwrap();
        assert!(
            (z_v60 - 10.0).abs() < 1e-9,
            "60° V-bit on 45° ramp expected 10.0, got {z_v60}"
        );

        // 5. 120° V-Bit (Ø8, tip=0, half_angle=60°, cone slope = cot(60°) = 1/sqrt(3) < 1):
        // Ramp slope (1.0) > cone slope (0.577), so upper rim `R=4` contacts at `x+4`, `h(4) = 4/sqrt(3)`!
        let v120 = SurfaceCutterProfile::from_tool_geometry(&make_vbit(8.0, 0.0, 120.0), 0.0, 0.0);
        let expected_v120 = (x + 4.0) - 4.0 / 3.0_f64.sqrt();
        let z_v120 = drop_cutter_z(&ramp, &v120, x, y, -100.0).unwrap();
        assert!(
            (z_v120 - expected_v120).abs() < 1e-9,
            "120° V-bit on 45° ramp expected {expected_v120}, got {z_v120}"
        );

        // 6. Pure horizontal ridge edge test at `z = 10` along `(0, 0, 10) -> (10, 0, 10)`
        // Ball R=3 at `(5, 1.5)`: distance to edge `d = 1.5`, exact `z_tip = 10 - (3 - sqrt(9 - 2.25))`!
        let ridge = SurfaceMesh3D::from_raw_triangles(&[[
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(10.0, 0.0, 10.0),
            DVec3::new(5.0, 0.0, 0.0),
        ]]);
        let expected_edge_ball = 10.0 - (3.0 - (9.0 - 2.25_f64).sqrt());
        let z_edge = drop_cutter_z(&ridge, &ball, 5.0, 1.5, -100.0).unwrap();
        assert!(
            (z_edge - expected_edge_ball).abs() < 1e-9,
            "ball on horizontal edge expected {expected_edge_ball}, got {z_edge}"
        );

        // Bull-Nose Ø10, Rc=2 (r_flat=3, rc=2) at `(5, 4.0)`: `d = 4.0 = r_flat + 1.0`,
        // exact `z_tip = 10 - (2 - sqrt(4 - 1)) = 8 + sqrt(3)`!
        let expected_edge_bull = 10.0 - (2.0 - 3.0_f64.sqrt());
        let z_edge_bull = drop_cutter_z(&ridge, &bull, 5.0, 4.0, -100.0).unwrap();
        assert!(
            (z_edge_bull - expected_edge_bull).abs() < 1e-8,
            "bull-nose on horizontal edge expected {expected_edge_bull}, got {z_edge_bull}"
        );

        // 7. Pure single-vertex spike test at `(0, 0, 15)`
        let spike = SurfaceMesh3D::from_raw_triangles(&[[
            DVec3::new(0.0, 0.0, 15.0),
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(0.1, 0.0, 0.0),
        ]]);
        let z_vtx_ball = drop_cutter_z(&spike, &ball, -2.0, 0.0, -100.0).unwrap();
        let expected_vtx = 15.0 - (3.0 - (9.0 - 4.0_f64).sqrt());
        assert!(
            (z_vtx_ball - expected_vtx).abs() < 1e-9,
            "ball on vertex expected {expected_vtx}, got {z_vtx_ball}"
        );
    }

    #[test]
    fn drop_cutter_and_push_cutter_match_analytical_hemispherical_dome_oracle() {
        let stl = sample_sculpted_dome_stl_bytes();
        let doc = load_mesh_cad_document("sculpted_dome.stl", &stl, &MeshImportOptions::default())
            .unwrap();

        // Also verify Setup Stock & 27-point WCS resolution on imported triangle mesh!
        let mut setup = Setup::new("setup_1", "Dome Setup", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
        };
        let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
        let m_sz = resolved.model_aabb_wcs.size();
        assert!(approx_eq(m_sz.x, 70.0, 1e-3));
        assert!(approx_eq(m_sz.y, 70.0, 1e-3));
        assert!(approx_eq(m_sz.z, 33.0, 1e-3));
        assert!(approx_eq(resolved.model_aabb_wcs.min.z, 0.0, 1e-6));
        assert!(approx_eq(resolved.model_aabb_wcs.max.z, 33.0, 1e-3));

        // Build WCS SurfaceMesh3D (dome R = 25.0 centered at (0, 0, 8.0), pedestal top Z = 8.0)
        let surface = SurfaceMesh3D::from_cad_document(&doc, &[], &RigidFrame3::IDENTITY);
        let r_dome = 25.0f64;
        let z_base = 8.0f64;

        // 1. Ball Endmill Ø6 (R = 3.0) across radial stations from apex to pedestal:
        // Exact analytical formula: for r <= R_dome + R_ball on hemisphere,
        // `z_tip = max(z_base, z_base + sqrt((R_dome + R_ball)^2 - r^2) - R_ball)`.
        let r_ball = 3.0f64;
        let ball = SurfaceCutterProfile::from_tool_geometry(&make_ball(6.0), 0.0, 0.0);
        for &(x, y) in &[
            (0.0_f64, 0.0_f64),
            (5.0, 0.0),
            (10.0, 10.0),
            (18.0, 0.0),
            (24.0, 0.0),
            (27.0, 0.0),
            (31.0, 0.0),
        ] {
            let r = x.hypot(y);
            let sphere_z = if r < r_dome + r_ball {
                z_base + ((r_dome + r_ball).powi(2) - r * r).sqrt() - r_ball
            } else {
                z_base
            };
            let expected = sphere_z.max(z_base);
            let actual = drop_cutter_z(&surface, &ball, x, y, 0.0).unwrap();
            assert!(
                (actual - expected).abs() < 0.05,
                "Ball R=3 at ({x}, {y}): expected {expected:.4}, got {actual:.4} (err={:.4})",
                (actual - expected).abs()
            );
        }

        // 2. Ball Endmill with radial stock 0.5 mm + axial stock 0.25 mm
        // Exact analytical contact on sphere: BullNose(flat=0.5, rc=3.0) + axial 0.25!
        let ball_stock = SurfaceCutterProfile::from_tool_geometry(&make_ball(6.0), 0.5, 0.25);
        // At apex (0,0): must be `33.0 + 0.25 = 33.25` (zero spurious axial shift from radial stock!)
        let z_apex_stock = drop_cutter_z(&surface, &ball_stock, 0.0, 0.0, 0.0).unwrap();
        assert!(
            (z_apex_stock - 33.25).abs() < 0.02,
            "Apex with radial=0.5, axial=0.25 expected 33.25, got {z_apex_stock}"
        );
        // On pedestal at (31, 0): must be `8.0 + 0.25 = 8.25`
        let z_ped_stock = drop_cutter_z(&surface, &ball_stock, 31.0, 0.0, 0.0).unwrap();
        assert!((z_ped_stock - 8.25).abs() < 1e-6);

        // 3. Flat Endmill Ø8 (R = 4.0) on hemisphere:
        // Nearest point on disk to origin is at `r_min = max(0, r - R_flat)`, so
        // `z_tip = max(z_base, z_base + sqrt(R_dome^2 - r_min^2))`!
        let r_flat = 4.0f64;
        let flat = SurfaceCutterProfile::from_tool_geometry(&make_flat(8.0), 0.0, 0.0);
        for &(x, y) in &[
            (0.0_f64, 0.0_f64),
            (10.0, 0.0),
            (20.0, 0.0),
            (28.0, 0.0),
            (31.0, 0.0),
        ] {
            let r = x.hypot(y);
            let r_min = (r - r_flat).max(0.0);
            let expected = if r_min < r_dome {
                z_base + (r_dome * r_dome - r_min * r_min).sqrt()
            } else {
                z_base
            };
            let actual = drop_cutter_z(&surface, &flat, x, y, 0.0).unwrap();
            assert!(
                (actual - expected).abs() < 0.05,
                "Flat R=4 at ({x}, {y}): expected {expected:.4}, got {actual:.4}"
            );
        }

        // 4. Parallel batch Drop-Cutter with 2D circular containment boundary (`R = 15 mm`)
        let bounds = RegionSet2D::from_circle(DVec2::ZERO, 15.0);
        let pts = vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(20.0, 0.0), // outside containment!
        ];
        let zs = drop_cutter_points_parallel(&surface, &ball, &pts, 0.0, Some(&bounds));
        assert!(zs[0].is_some());
        assert!(zs[1].is_some());
        assert!(
            zs[2].is_none(),
            "point outside containment must be filtered out"
        );

        // 5. Push-Cutter / Waterline Slice Oracle on dome at Z = 18.0 mm (dz = 10.0 mm above base):
        let z_slice = 18.0f64;
        let raw_contours = slice_surface_contours_z(&surface, z_slice);
        assert_eq!(raw_contours.len(), 1);
        assert!(raw_contours[0].closed);
        let expected_raw_r = (r_dome * r_dome - (z_slice - z_base).powi(2)).sqrt();
        for seg in &raw_contours[0].segments {
            let r_pt = seg.start().length();
            assert!(
                (r_pt - expected_raw_r).abs() < 0.05,
                "raw slice radius expected {expected_raw_r:.4}, got {r_pt:.4}"
            );
        }

        // Flat Endmill R=4 push-cutter region at Z = 18.0: exact radius = expected_raw_r + 4.0
        let push_flat = push_cutter_region_z(&surface, &flat, z_slice);
        assert_eq!(push_flat.regions.len(), 1);
        let expected_flat_r = expected_raw_r + r_flat;
        let flat_area_r = (push_flat.total_area_mm2() / std::f64::consts::PI).sqrt();
        assert!(
            (flat_area_r - expected_flat_r).abs() < 0.06,
            "Flat push-cutter radius expected {expected_flat_r:.4}, got {flat_area_r:.4}"
        );

        // Ball Endmill R=3 push-cutter region at Z = 18.0:
        // Ball center is at Z = 21.0 (`dz = 13.0` above base), exact contact radius = `sqrt(28^2 - 13^2) = 24.7992`!
        let push_ball = push_cutter_region_z(&surface, &ball, z_slice);
        assert_eq!(push_ball.regions.len(), 1);
        let expected_ball_r =
            ((r_dome + r_ball).powi(2) - (z_slice + r_ball - z_base).powi(2)).sqrt();
        let ball_area_r = (push_ball.total_area_mm2() / std::f64::consts::PI).sqrt();
        assert!(
            (ball_area_r - expected_ball_r).abs() < 0.06,
            "Ball push-cutter radius expected {expected_ball_r:.4}, got {ball_area_r:.4}"
        );
    }

    #[test]
    fn push_cutter_field_preserves_overhang_shadow_and_is_monotonic() {
        // Watertight overhanging T-flange: narrow lower stem `[-4..4] x [-4..4] x [0..10]`
        // topped by a wide overhanging roof `[-14..14] x [-8..8] x [10..16]`.
        let mut tris: Vec<[DVec3; 3]> = Vec::new();
        let push_box =
            |tris: &mut Vec<[DVec3; 3]>, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64| {
                let v = [
                    DVec3::new(x0, y0, z0),
                    DVec3::new(x1, y0, z0),
                    DVec3::new(x1, y1, z0),
                    DVec3::new(x0, y1, z0),
                    DVec3::new(x0, y0, z1),
                    DVec3::new(x1, y0, z1),
                    DVec3::new(x1, y1, z1),
                    DVec3::new(x0, y1, z1),
                ];
                let quads = [
                    [0, 3, 2, 1], // bottom (-Z)
                    [4, 5, 6, 7], // top (+Z)
                    [0, 1, 5, 4], // front (-Y)
                    [2, 3, 7, 6], // back (+Y)
                    [0, 4, 7, 3], // left (-X)
                    [1, 2, 6, 5], // right (+X)
                ];
                for [a, b, c, d] in quads {
                    tris.push([v[a], v[b], v[c]]);
                    tris.push([v[a], v[c], v[d]]);
                }
            };
        push_box(&mut tris, -4.0, -4.0, 0.0, 4.0, 4.0, 10.0);
        push_box(&mut tris, -14.0, -8.0, 10.0, 14.0, 8.0, 16.0);
        let surface = SurfaceMesh3D::from_raw_triangles(&tris);

        for cutter in [
            SurfaceCutterProfile::from_tool_geometry(&make_flat(6.0), 0.5, 0.25),
            SurfaceCutterProfile::from_tool_geometry(&make_ball(4.0), 0.5, 0.25),
        ] {
            let field = super::PushCutterField::build(&surface, cutter);
            let avoid_hi = field.avoidance_region_z(13.0);
            let avoid_lo = field.avoidance_region_z(4.0);

            // Points strictly underneath the overhanging flange at Z = 4.0 MUST stay inside `avoid_lo`!
            for pt in [
                DVec2::new(12.0, 0.0),
                DVec2::new(-12.0, 6.0),
                DVec2::new(0.0, 9.0),
                DVec2::new(15.0, 0.0),
            ] {
                assert!(
                    avoid_lo.contains_point(pt),
                    "Overhanging flange shadow at {pt:?} must be avoided at z=4.0"
                );
            }

            // Strict monotonicity: everything avoided at higher Z must also be avoided at lower Z
            let leaked = avoid_hi.difference(&avoid_lo);
            assert!(
                leaked.total_area_mm2() <= 1e-3,
                "PushCutterField must be monotonic across Z levels, leaked area={:.4} mm²",
                leaked.total_area_mm2()
            );

            // Grid-wide agreement with exact drop_cutter_z at z=4.0
            for ix in -18..=18 {
                for iy in -12..=12 {
                    let pt = DVec2::new(ix as f64, iy as f64);
                    if let Some(zd) = drop_cutter_z(&surface, &cutter, pt.x, pt.y, -100.0)
                        && zd > 4.05
                    {
                        assert!(
                            avoid_lo.contains_point(pt),
                            "Missed overhang collision at {pt:?} (drop_cutter_z={zd:.3} > 4.0)"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn tapered_ball_drop_cutter_exact_sphere_cone_steep_wall_edge_and_minkowski() {
        // Carvera T28 5° tapered ball nose: Ø1.0 mm tip (R=0.5), 5° per-side taper, 15 mm LOC, Ø3.175 shank
        let tb_geom = CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 1.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 15.0,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        };
        let tb = SurfaceCutterProfile::from_tool_geometry(&tb_geom, 0.0, 0.0);
        let r_ball = 0.5_f64;
        let alpha = 5.0_f64.to_radians();
        let r_tan = r_ball * alpha.cos();
        let z_tan = r_ball * (1.0 - alpha.sin());
        let r_upper = tb.max_radius_mm();
        assert!(
            r_upper > 1.5 && r_upper <= 1.5875 + 1e-9,
            "tapered ball max_radius_mm must reflect full upper cone radius, got {r_upper}"
        );

        let make_tilted_plane = |angle_deg: f64| -> SurfaceMesh3D {
            let slope = angle_deg.to_radians().tan();
            let x0 = -5.0;
            let x1 = 15.0;
            let z0 = slope * x0;
            let z1 = slope * x1;
            SurfaceMesh3D::from_raw_triangles(&[
                [
                    DVec3::new(x0, -10.0, z0),
                    DVec3::new(x1, -10.0, z1),
                    DVec3::new(x1, 10.0, z1),
                ],
                [
                    DVec3::new(x0, -10.0, z0),
                    DVec3::new(x1, 10.0, z1),
                    DVec3::new(x0, 10.0, z0),
                ],
            ])
        };

        // 1. Flat horizontal plane (`0°`): exact `z_tip == 0.0`
        let flat = make_tilted_plane(0.0);
        let z_flat = drop_cutter_z(&flat, &tb, 5.0, 0.0, -100.0).unwrap();
        assert!(approx_eq(z_flat, 0.0, 1e-9), "flat got {z_flat}");

        // 2. Gentle 30° slope (`< 90° - 5° = 85°`): exact spherical cap contact
        // `z_tip = z_plane(x) + R * (sec(30°) - 1)`
        let ramp30 = make_tilted_plane(30.0);
        let x_q = 5.0;
        let expected_30 =
            x_q * 30.0_f64.to_radians().tan() + r_ball * (1.0 / 30.0_f64.to_radians().cos() - 1.0);
        let z_30 = drop_cutter_z(&ramp30, &tb, x_q, 0.0, -100.0).unwrap();
        assert!(
            (z_30 - expected_30).abs() < 1e-9,
            "30° ramp expected {expected_30}, got {z_30}"
        );

        // 3. Exact tangent 85° slope (`== 90° - 5°`): line contact along cone generator
        let ramp85 = make_tilted_plane(85.0);
        let slope85 = 85.0_f64.to_radians().tan();
        let expected_85 = (x_q + r_tan) * slope85 - z_tan;
        let z_85 = drop_cutter_z(&ramp85, &tb, x_q, 0.0, -100.0).unwrap();
        assert!(
            (z_85 - expected_85).abs() < 1e-7,
            "85° tangent ramp expected {expected_85}, got {z_85}"
        );

        // 4. Steep 88° wall (`> 85°`): upper cone rim `r_upper` governs contact — zero gouge!
        let ramp88 = make_tilted_plane(88.0);
        let slope88 = 88.0_f64.to_radians().tan();
        let h_upper = tb.profile_height_at_radius(r_upper).unwrap();
        let expected_88 = (x_q + r_upper) * slope88 - h_upper;
        let z_88 = drop_cutter_z(&ramp88, &tb, x_q, 0.0, -100.0).unwrap();
        assert!(
            (z_88 - expected_88).abs() < 1e-7,
            "88° steep wall expected {expected_88}, got {z_88}"
        );

        // 5. 90° vertical wall cliff (`x <= 0, z = 10`, vertical face at `x = 0, z ∈ [0..10]`, floor `z = 0`):
        // Tapered flank MUST stand off so `0` wall points are gouged!
        let cliff = SurfaceMesh3D::from_raw_triangles(&[
            // Top plateau `x ∈ [-10..0], z = 10`
            [
                DVec3::new(-10.0, -10.0, 10.0),
                DVec3::new(0.0, -10.0, 10.0),
                DVec3::new(0.0, 10.0, 10.0),
            ],
            [
                DVec3::new(-10.0, -10.0, 10.0),
                DVec3::new(0.0, 10.0, 10.0),
                DVec3::new(-10.0, 10.0, 10.0),
            ],
            // Vertical 90° wall at `x = 0, z ∈ [0..10]`
            [
                DVec3::new(0.0, -10.0, 0.0),
                DVec3::new(0.0, 10.0, 0.0),
                DVec3::new(0.0, 10.0, 10.0),
            ],
            [
                DVec3::new(0.0, -10.0, 0.0),
                DVec3::new(0.0, 10.0, 10.0),
                DVec3::new(0.0, -10.0, 10.0),
            ],
            // Lower floor `x ∈ [0..10], z = 0`
            [
                DVec3::new(0.0, -10.0, 0.0),
                DVec3::new(10.0, -10.0, 0.0),
                DVec3::new(10.0, 10.0, 0.0),
            ],
            [
                DVec3::new(0.0, -10.0, 0.0),
                DVec3::new(10.0, 10.0, 0.0),
                DVec3::new(0.0, 10.0, 0.0),
            ],
        ]);
        for &x_off in &[0.25_f64, 0.45, 0.6, 0.9, 1.2, 1.5, 2.0] {
            let z_tip = drop_cutter_z(&cliff, &tb, x_off, 0.0, -100.0).unwrap();
            let expected_wall = if let Some(h) = tb.profile_height_at_radius(x_off) {
                (10.0 - h).max(0.0)
            } else {
                0.0
            };
            assert!(
                (z_tip - expected_wall).abs() < 1e-9,
                "90° cliff at x={x_off}: expected {expected_wall:.6}, got {z_tip:.6}"
            );
            // Verify ZERO gouge against every sample point along the vertical wall `(0, 0, zw)`
            for k in 0..=20 {
                let zw = 0.5 * (k as f64);
                let dz = zw - z_tip;
                if dz >= 0.0 && dz <= tb.flute_length_mm {
                    let r_cutter = tb.envelope().cutting_radius_at_dz(dz).unwrap();
                    assert!(
                        x_off >= r_cutter - 1e-8,
                        "GOUGE on 90° wall at x={x_off}, zw={zw}: cutter radius {r_cutter} > {x_off}"
                    );
                }
            }
        }
        // Confirm tapered ball stands off significantly higher at `x = 0.8` than a straight Ø1 ball
        let straight_ball = SurfaceCutterProfile::from_tool_geometry(&make_ball(1.0), 0.0, 0.0);
        let z_tb_08 = drop_cutter_z(&cliff, &tb, 0.8, 0.0, -100.0).unwrap();
        let z_sb_08 = drop_cutter_z(&cliff, &straight_ball, 0.8, 0.0, -100.0).unwrap();
        assert!(z_tb_08 > 5.0 && z_sb_08 < 1e-9);

        // 6. Sharp convex sloped edge + horizontal Minkowski radial & axial stock-to-leave dilation
        let ridge = SurfaceMesh3D::from_raw_triangles(&[[
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(10.0, 0.0, 10.0),
            DVec3::new(5.0, 0.0, 0.0),
        ]]);
        let sr = 0.25;
        let sz = 0.15;
        let tb_stock = SurfaceCutterProfile::from_tool_geometry(&tb_geom, sr, sz);
        // On flat plane at z=0: `z_tip == sz` exact (zero axial shift from radial stock!)
        let z_flat_stock = drop_cutter_z(&flat, &tb_stock, 5.0, 0.0, -100.0).unwrap();
        assert!(
            (z_flat_stock - sz).abs() < 1e-9,
            "Minkowski flat expected {sz}, got {z_flat_stock}"
        );
        // On horizontal ridge at y = 0.5 (inside `sr + r_tan`):
        let y_s = 0.5;
        let expected_ridge_sphere = 10.0 - tb_stock.profile_height_at_radius(y_s).unwrap() + sz;
        let z_ridge_s = drop_cutter_z(&ridge, &tb_stock, 5.0, y_s, -100.0).unwrap();
        assert!(
            (z_ridge_s - expected_ridge_sphere).abs() < 1e-8,
            "Minkowski ridge (sphere zone) expected {expected_ridge_sphere}, got {z_ridge_s}"
        );
        // On horizontal ridge at y = 1.1 (on conical flank `> sr + r_tan`):
        let y_c = 1.1;
        let expected_ridge_cone = 10.0 - tb_stock.profile_height_at_radius(y_c).unwrap() + sz;
        let z_ridge_c = drop_cutter_z(&ridge, &tb_stock, 5.0, y_c, -100.0).unwrap();
        assert!(
            (z_ridge_c - expected_ridge_cone).abs() < 1e-8,
            "Minkowski ridge (cone zone) expected {expected_ridge_cone}, got {z_ridge_c}"
        );

        // 7. Cusp stepover uses `ball_radius_mm` in sphere zone and transitions cleanly to cone flank
        let step_small = super::stepover_for_cusp_height(&tb, 0.01, 0.5);
        let expected_step_small = 2.0 * (2.0 * r_ball * 0.01 - 0.01 * 0.01_f64).sqrt();
        assert!(
            (step_small - expected_step_small).abs() < 1e-9,
            "sphere cusp stepover expected {expected_step_small}, got {step_small}"
        );
        let cusp_deep = z_tan + 0.5;
        let step_deep = super::stepover_for_cusp_height(&tb, cusp_deep, 0.5);
        let expected_step_deep = 2.0 * (r_tan + 0.5 * alpha.tan());
        assert!(
            (step_deep - expected_step_deep).abs() < 1e-9,
            "cone cusp stepover expected {expected_step_deep}, got {step_deep}"
        );
    }
}
