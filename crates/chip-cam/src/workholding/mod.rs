//! 3D Workholding fixtures, vises, toe/strap clamps, spoilboards, keep-out zones, and imported
//! fixture solids (`chip-cam`).
//!
//! All geometry is computed in exact `f64` millimeters in Setup WCS coordinates, producing
//! watertight [`TriMesh3D`] meshes with [`chip_bvh::FlatBvh`] spatial indexes and exact 2D XY
//! [`RegionSet2D`] keep-out footprints—strictly UI-agnostic with zero `egui`/`wgpu` dependencies.

mod catalog_mesh;
mod catalog_model;
mod mesh_gen;
mod model;
mod plate_grid;
#[cfg(test)]
mod tests_catalog;

pub use catalog_model::{
    Block123Layout, Block123Orientation, Block123Standard, InceptionJawMode,
    ParallelsElevationSummary, ParallelsPreset, ParallelsSpec, SetupBlock123Spec, VBlockAxis,
    VBlockSeatMode, VBlockSeatingSummary, VBlockSpec, VBlockStockProfile, VisePreset,
    VisePresetDims,
};

#[cfg(test)]
pub use mesh_gen::resolve_fixture_body;
pub use mesh_gen::{
    resolve_fixture_body_for_stock, resolve_fixture_body_with_plate_shift, resolve_setup_fixtures,
    resolve_setup_fixtures_parametric,
};
pub use model::{
    FixtureBody, FixtureGridHoleKind, FixtureGridPattern, FixtureKind, FixturePlateClamp,
    FixturePlateGridOverlay, FixturePlatePin, FixturePlatePreset, FixtureZRef, GridCoord,
    ResolvedFixtureSolid, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation,
    RotaryModulePlacement, RotaryModuleSpec, RotaryPresetDims, ViseClampAxis, ViseFixedSide,
};
pub use plate_grid::{
    FixturePlateSlotIssue, FixturePlateSlotIssueKind, grid_coord_to_xy_mm, hole_kind_at,
    nearest_grid_coord_of_kind, validate_fixture_plate_slots,
};
#[cfg(test)]
pub use plate_grid::{enumerate_plate_grid_holes, snap_xy_to_grid};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::HashMap;

    use chip_bvh::TriMesh3D;
    use chip_cad::{
        CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document,
    };
    use chip_fixtures::{sample_machined_plate_step, sample_sculpted_dome_stl_bytes};
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength, approx_eq};

    use super::*;
    use crate::{
        setup::{ResolvedSetup, Setup},
        stock::{FixedBoxXyAlign, FixedBoxZAlign, StockConfig},
        wcs::{BoxAnchor27, CamError, WcsOriginMode, WorkOffsetSlot},
    };

    /// Asserts that `mesh` is a strictly watertight, manifold, consistently outward-oriented solid:
    /// every undirected edge has exactly 2 opposite half-edges, and signed volume > 0.
    pub(super) fn assert_watertight_outward_solid(mesh: &TriMesh3D, label: &str) {
        assert!(!mesh.is_empty(), "{label}: mesh is empty");
        let mut half_edges: HashMap<(u32, u32), usize> = HashMap::new();
        let mut undir_edges: HashMap<(u32, u32), usize> = HashMap::new();
        let mut signed_vol6 = 0.0_f64;

        for tri in &mesh.triangles {
            let [i0, i1, i2] = tri.indices;
            let v0 = mesh.vertices[i0 as usize];
            let v1 = mesh.vertices[i1 as usize];
            let v2 = mesh.vertices[i2 as usize];
            signed_vol6 += v0.dot(v1.cross(v2));

            for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
                *half_edges.entry((a, b)).or_insert(0) += 1;
                let key = if a < b { (a, b) } else { (b, a) };
                *undir_edges.entry(key).or_insert(0) += 1;
            }
        }

        for (&(a, b), &count) in &undir_edges {
            assert_eq!(
                count, 2,
                "{label}: edge ({a}, {b}) has incident count {count} (expected 2 for watertight manifold)"
            );
            assert_eq!(
                half_edges.get(&(a, b)).copied().unwrap_or(0),
                1,
                "{label}: half-edge ({a}->{b}) orientation mismatch"
            );
            assert_eq!(
                half_edges.get(&(b, a)).copied().unwrap_or(0),
                1,
                "{label}: half-edge ({b}->{a}) orientation mismatch"
            );
        }

        assert!(
            signed_vol6 > 1e-3,
            "{label}: expected positive outward signed volume, got {}",
            signed_vol6 / 6.0
        );
    }

    pub(super) fn make_box_setup(wx: f64, wy: f64, wz: f64) -> (Setup, ResolvedSetup) {
        let mut setup = Setup::new("s1", "Test Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(wx),
            depth_y: ParamLength::from_mm(wy),
            height_z: ParamLength::from_mm(wz),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let resolved = setup
            .resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter)
            .unwrap();
        // Stock spans X: [-wx/2, wx/2], Y: [-wy/2, wy/2], Z: [-wz, 0]
        (setup, resolved)
    }

    #[test]
    fn vise_jaws_flat_stepped_and_parallels_are_watertight_with_exact_bounds_and_raycasts() {
        let (mut setup, resolved) = make_box_setup(120.0, 100.0, 20.0);

        // 1. Flat jaws + parallels (Y clamp axis)
        let vise_flat = FixtureBody::default_vise("fix_vise_1", "4in Kurt Vise");
        setup.fixtures = vec![vise_flat];
        let solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_eq!(solids.len(), 1);
        let s = &solids[0];
        assert_watertight_outward_solid(&s.mesh_wcs, "flat vise + parallels");
        // X: [-50, 50], Y: [-50 - 18, 50 + 18] = [-68, 68], Z: [-20 + 5 - 38, -20 + 5] = [-53, -15]
        assert!(approx_eq(s.aabb_wcs.min.x, -50.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.max.x, 50.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.min.y, -68.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.max.y, 68.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.min.z, -53.0, 1e-6));
        assert!(approx_eq(s.aabb_wcs.max.z, -15.0, 1e-6));

        // Downward ray onto +Y jaw top at (0, 59, 10) hits at z = -15.0 (t = 25.0)
        let hit_jaw = s
            .mesh_wcs
            .raycast(DVec3::new(0.0, 59.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_jaw.point.z, -15.0, 1e-9));
        // Downward ray onto parallel inside +Y jaw at (0, 48.5, 10) hits at stock bottom z = -20.0
        let hit_par = s
            .mesh_wcs
            .raycast(DVec3::new(0.0, 48.5, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_par.point.z, -20.0, 1e-9));
        // Downward ray through open vise center (0, 0, 10) misses completely
        assert!(
            s.mesh_wcs
                .raycast(DVec3::new(0.0, 0.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
                .is_none()
        );
        assert!(s.footprint_2d.contains_point(DVec2::new(0.0, 59.0)));
        assert!(!s.footprint_2d.contains_point(DVec2::new(0.0, 0.0)));

        // 2. Stepped soft jaws (X clamp axis, with step shelf & no parallels, plus expression jaw_width)
        let mut stepped = FixtureBody::default_vise("fix_vise_2", "Stepped Soft Jaws");
        if let FixtureKind::ViseJaws {
            clamp_axis,
            jaw_width,
            step_shelf_depth,
            step_shelf_height,
            include_parallels,
            ..
        } = &mut stepped.kind
        {
            *clamp_axis = ViseClampAxis::X;
            *jaw_width = ParamLength {
                value_mm: 50.0,
                expr: Some("stock_y + 20 mm".to_string()),
            };
            *step_shelf_depth = ParamLength::from_mm(4.0);
            *step_shelf_height = ParamLength::from_mm(6.0);
            *include_parallels = false;
        }
        setup.fixtures = vec![stepped];
        let solids_step =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        let ss = &solids_step[0];
        assert_watertight_outward_solid(&ss.mesh_wcs, "stepped soft jaws X-axis");
        // Jaw width evaluated from `stock_y + 20 mm` = 120 mm -> Y in [-60, 60]
        assert!(approx_eq(ss.aabb_wcs.min.y, -60.0, 1e-6));
        assert!(approx_eq(ss.aabb_wcs.max.y, 60.0, 1e-6));
        // X spans [-60 - 18, 60 + 18] = [-78, 78]
        assert!(approx_eq(ss.aabb_wcs.min.x, -78.0, 1e-6));
        assert!(approx_eq(ss.aabb_wcs.max.x, 78.0, 1e-6));
        // Ray on step shelf at (58, 0, 10) hits at stock bottom z = -20.0!
        let hit_shelf = ss
            .mesh_wcs
            .raycast(DVec3::new(58.0, 0.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_shelf.point.z, -20.0, 1e-9));
    }

    #[test]
    fn toe_clamp_rotated_cardinals_is_watertight_and_catches_stud_tower() {
        let (mut setup, resolved) = make_box_setup(120.0, 100.0, 20.0);

        for (idx, (anchor, yaw_deg)) in [
            (DVec2::new(60.0, 0.0), 0.0),
            (DVec2::new(0.0, 50.0), 90.0),
            (DVec2::new(-60.0, 0.0), 180.0),
            (DVec2::new(0.0, -50.0), 270.0),
        ]
        .into_iter()
        .enumerate()
        {
            let clamp = FixtureBody::default_toe_clamp(
                format!("clamp_{idx}"),
                format!("Clamp {yaw_deg}°"),
                anchor,
                yaw_deg,
            );
            setup.fixtures = vec![clamp];
            let solids =
                resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter)
                    .unwrap();
            let s = &solids[0];
            assert_watertight_outward_solid(&s.mesh_wcs, &format!("toe clamp {yaw_deg}°"));

            // Z spans from stock bottom (-20) up to strap (10) + stud (12) = +22.0 mm!
            assert!(approx_eq(s.aabb_wcs.min.z, -20.0, 1e-6));
            assert!(approx_eq(s.aabb_wcs.max.z, 22.0, 1e-6));

            // Ray descending directly over the stud tower catches z = +22.0 mm (above strap z = +10.0 mm!)
            let dir = DVec2::new(yaw_deg.to_radians().cos(), yaw_deg.to_radians().sin());
            let stud_u = 0.45 * (45.0 - 6.0);
            let stud_xy = anchor + dir * stud_u;
            let hit_stud = s
                .mesh_wcs
                .raycast(
                    DVec3::new(stud_xy.x, stud_xy.y, 40.0),
                    DVec3::NEG_Z,
                    f64::INFINITY,
                )
                .unwrap();
            assert!(
                approx_eq(hit_stud.point.z, 22.0, 1e-6),
                "yaw={yaw_deg}: expected stud top z=22.0, got {}",
                hit_stud.point.z
            );
            assert!(s.footprint_2d.contains_point(stud_xy));
        }
    }

    #[test]
    fn spoilboard_box_cylinder_and_imported_step_stl_resolve_cleanly() {
        let (mut setup, resolved) = make_box_setup(120.0, 100.0, 20.0);

        let sb = FixtureBody::default_spoilboard("sb_1", "MDF Spoilboard");
        let mut bx = FixtureBody::default_box_keepout(
            "bx_1",
            "Rotated Stop Block",
            DVec3::new(-75.0, 0.0, -5.0),
        );
        if let FixtureKind::BoxKeepOut { yaw_deg, .. } = &mut bx.kind {
            *yaw_deg = 45.0;
        }
        let cyl = FixtureBody::default_cylinder_keepout(
            "cyl_1",
            "Dowel Pin",
            DVec2::new(70.0, 20.0),
            -20.0,
            15.0,
        );
        let mut imp_step = FixtureBody::default_imported_model("imp_1", "STEP Fixture", "fix_step");
        if let FixtureKind::ImportedModel {
            offset_wcs,
            rotate_deg,
            ..
        } = &mut imp_step.kind
        {
            *offset_wcs = [
                ParamLength::from_mm(100.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(-20.0),
            ];
            *rotate_deg = [0.0, 0.0, 90.0];
        }
        let imp_stl = FixtureBody::default_imported_model("imp_2", "STL Fixture", "fix_stl");

        let step_txt = sample_machined_plate_step().unwrap();
        let step_doc = MonstertruckKernel
            .load_step_bytes(
                "fixture_plate.step",
                step_txt.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();
        let stl_bytes = sample_sculpted_dome_stl_bytes();
        let stl_doc = load_mesh_cad_document(
            "fixture_dome.stl",
            &stl_bytes,
            &MeshImportOptions::default(),
        )
        .unwrap();

        let mut docs: HashMap<&str, CadDocument> = HashMap::new();
        docs.insert("fix_step", step_doc);
        docs.insert("fix_stl", stl_doc);

        setup.fixtures = vec![sb, bx, cyl, imp_step, imp_stl];
        let solids = resolve_setup_fixtures(&setup, &resolved, DisplayUnit::Millimeter, |id| {
            docs.get(id)
        })
        .unwrap();
        assert_eq!(solids.len(), 5);

        // Spoilboard (stock X: [-60, 60] + 25 margin = [-85, 85])
        assert_watertight_outward_solid(&solids[0].mesh_wcs, "spoilboard");
        assert!(approx_eq(solids[0].aabb_wcs.min.x, -85.0, 1e-6));
        assert!(approx_eq(solids[0].aabb_wcs.max.x, 85.0, 1e-6));
        assert!(approx_eq(solids[0].aabb_wcs.max.z, -20.0, 1e-6));
        assert!(approx_eq(solids[0].aabb_wcs.min.z, -38.0, 1e-6));
        assert!(approx_eq(solids[0].allowed_overcut_mm, 0.5, 1e-9));

        // BoxKeepOut (rotated 45°)
        assert_watertight_outward_solid(&solids[1].mesh_wcs, "rotated box keep-out");
        let diag_half = 25.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(approx_eq(solids[1].aabb_wcs.min.x, -75.0 - diag_half, 1e-6));
        assert!(approx_eq(solids[1].aabb_wcs.max.x, -75.0 + diag_half, 1e-6));
        assert!(
            solids[1]
                .footprint_2d
                .contains_point(DVec2::new(-75.0, 0.0))
        );

        // CylinderKeepOut
        assert_watertight_outward_solid(&solids[2].mesh_wcs, "cylinder keep-out");
        assert!(approx_eq(solids[2].aabb_wcs.min.z, -20.0, 1e-6));
        assert!(approx_eq(solids[2].aabb_wcs.max.z, 15.0, 1e-6));
        assert!(
            solids[2]
                .footprint_2d
                .contains_point(DVec2::new(70.0, 20.0))
        );
        assert!(
            !solids[2]
                .footprint_2d
                .contains_point(DVec2::new(80.0, 20.0))
        );

        // Imported STEP & STL fixtures
        assert!(solids[3].mesh_wcs.len() >= 12);
        assert!(solids[3].aabb_wcs.is_valid());
        assert!(!solids[3].footprint_2d.is_empty());
        assert!(solids[4].mesh_wcs.len() >= 100);
        assert!(solids[4].aabb_wcs.is_valid());
        assert!(!solids[4].footprint_2d.is_empty());
    }

    #[test]
    fn rejects_invalid_fixture_dimensions_and_missing_models() {
        let (mut setup, resolved) = make_box_setup(120.0, 100.0, 20.0);

        let mut neg_margin = FixtureBody::default_spoilboard("s1", "Bad Margin");
        neg_margin.clearance_margin = ParamLength::from_mm(-1.0);
        setup.fixtures = vec![neg_margin];
        assert!(matches!(
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter),
            Err(CamError::InvalidFixture { .. })
        ));

        let bad_cyl =
            FixtureBody::default_cylinder_keepout("c1", "Bad Cyl", DVec2::ZERO, 10.0, 5.0);
        setup.fixtures = vec![bad_cyl];
        assert!(matches!(
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter),
            Err(CamError::InvalidFixture { .. })
        ));

        let missing_imp = FixtureBody::default_imported_model("m1", "Missing", "nonexistent");
        setup.fixtures = vec![missing_imp];
        assert!(matches!(
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter),
            Err(CamError::InvalidFixture { .. })
        ));

        // Disabled invalid fixture is skipped cleanly
        setup.fixtures[0].enabled = false;
        let skipped =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert!(skipped.is_empty());
    }

    #[test]
    fn fixture_plate_grid_math_and_snapping_across_all_six_presets() {
        for preset in FixturePlatePreset::ALL {
            let body = FixtureBody::default_fixture_plate(
                format!("plate_{preset:?}"),
                preset.short_name(),
                preset,
            );
            let FixtureKind::FixturePlate {
                grid_pitch,
                plate_width_x,
                plate_depth_y,
                hole_pattern,
                threaded_hole_dia,
                dowel_hole_dia,
                ..
            } = &body.kind
            else {
                panic!("expected FixturePlate");
            };
            let pitch = grid_pitch.value_mm;
            assert!(approx_eq(pitch, preset.default_pitch_mm(), 1e-9));
            assert_eq!(*hole_pattern, preset.default_pattern());
            assert_eq!(body.kind.short_badge(), "Plate");
            assert!(approx_eq(body.allowed_overcut.value_mm, 0.0, 1e-9));

            let origin = DVec2::new(10.0, -5.0);
            for coord in [
                GridCoord::new(0, 0),
                GridCoord::new(1, 0),
                GridCoord::new(-2, 3),
                GridCoord::new(3, -1),
            ] {
                let xy = grid_coord_to_xy_mm(origin, pitch, *hole_pattern, coord);
                let expected_x = if hole_pattern.is_staggered() {
                    let x_off = if coord.row.rem_euclid(2) != 0 {
                        0.5
                    } else {
                        0.0
                    };
                    origin.x + (f64::from(coord.col) + x_off) * pitch
                } else {
                    origin.x + f64::from(coord.col) * pitch
                };
                let expected_y = if hole_pattern.is_staggered() {
                    origin.y + f64::from(coord.row) * (0.5 * pitch)
                } else {
                    origin.y + f64::from(coord.row) * pitch
                };
                assert!(approx_eq(xy.x, expected_x, 1e-9));
                assert!(approx_eq(xy.y, expected_y, 1e-9));
                // Snapping near the grid point rounds back to the exact slot
                let perturb = if hole_pattern.is_staggered() {
                    DVec2::new(0.20 * pitch, -0.15 * pitch)
                } else {
                    DVec2::new(0.35 * pitch, -0.30 * pitch)
                };
                let perturbed = xy + perturb;
                assert_eq!(
                    snap_xy_to_grid(origin, pitch, *hole_pattern, perturbed),
                    coord
                );
            }

            let holes = enumerate_plate_grid_holes(
                origin,
                pitch,
                *hole_pattern,
                plate_width_x.value_mm,
                plate_depth_y.value_mm,
                threaded_hole_dia.value_mm,
                dowel_hole_dia.value_mm,
            );
            assert!(!holes.is_empty());
            assert!(holes.iter().any(|h| h.kind.accepts_clamp_bolt()));
            assert!(holes.iter().any(|h| h.kind.accepts_dowel_pin()));

            // Nearest dowel near origin `(0, 0)`
            let bounds_half = DVec2::new(
                0.5 * plate_width_x.value_mm - 0.5 * dowel_hole_dia.value_mm,
                0.5 * plate_depth_y.value_mm - 0.5 * dowel_hole_dia.value_mm,
            );
            let near_dowel = nearest_grid_coord_of_kind(
                origin,
                pitch,
                *hole_pattern,
                origin + DVec2::new(0.2 * pitch, 0.0),
                FixtureGridHoleKind::ReamedDowel,
                bounds_half,
            )
            .unwrap();
            let expected_dowel = if *hole_pattern == FixtureGridPattern::StaggeredCombined {
                GridCoord::new(0, 0)
            } else {
                GridCoord::new(1, 0)
            };
            assert_eq!(near_dowel, expected_dowel);
            assert!(hole_kind_at(*hole_pattern, near_dowel).accepts_dowel_pin());

            let near_thread = nearest_grid_coord_of_kind(
                origin,
                pitch,
                *hole_pattern,
                origin + DVec2::new(0.2 * pitch, 0.0),
                FixtureGridHoleKind::Threaded,
                bounds_half,
            )
            .unwrap();
            assert_eq!(near_thread, GridCoord::new(0, 0));
            assert!(hole_kind_at(*hole_pattern, near_thread).accepts_clamp_bolt());
        }

        // Verify parity across all five patterns
        assert_eq!(
            hole_kind_at(
                FixtureGridPattern::AlternatingCheckerboard,
                GridCoord::new(-1, -1)
            ),
            FixtureGridHoleKind::Threaded
        );
        assert_eq!(
            hole_kind_at(
                FixtureGridPattern::AlternatingCheckerboard,
                GridCoord::new(-1, 0)
            ),
            FixtureGridHoleKind::ReamedDowel
        );
        assert_eq!(
            hole_kind_at(
                FixtureGridPattern::AllCombinedThreadedAndDowel,
                GridCoord::new(3, -2)
            ),
            FixtureGridHoleKind::CombinedThreadedAndDowel
        );
        assert_eq!(
            hole_kind_at(FixtureGridPattern::RowsAlternating, GridCoord::new(5, 0)),
            FixtureGridHoleKind::Threaded
        );
        assert_eq!(
            hole_kind_at(FixtureGridPattern::RowsAlternating, GridCoord::new(5, -1)),
            FixtureGridHoleKind::ReamedDowel
        );
        assert_eq!(
            hole_kind_at(FixtureGridPattern::StaggeredCombined, GridCoord::new(0, 1)),
            FixtureGridHoleKind::CombinedThreadedAndDowel
        );
        assert_eq!(
            hole_kind_at(
                FixtureGridPattern::StaggeredRowsAlternating,
                GridCoord::new(5, 0)
            ),
            FixtureGridHoleKind::Threaded
        );
        assert_eq!(
            hole_kind_at(
                FixtureGridPattern::StaggeredRowsAlternating,
                GridCoord::new(5, -1)
            ),
            FixtureGridHoleKind::ReamedDowel
        );
    }

    #[test]
    fn fixture_plate_slot_validation_flags_incompatible_duplicate_and_oob_slots() {
        let pins = vec![
            // Valid reamed dowel slot (1, 0)
            FixturePlatePin::new("p1", "Datum Pin", GridCoord::new(1, 0), 6.0, 10.0, true),
            // Error: pin on threaded-only slot (0, 0)
            FixturePlatePin::new("p2", "Bad Hole Pin", GridCoord::new(0, 0), 6.0, 10.0, false),
            // Error: duplicate slot (1, 0)
            FixturePlatePin::new("p3", "Dup Pin", GridCoord::new(1, 0), 6.0, 10.0, false),
            // Warning: out-of-plate slot (25, 0) on a 300 mm plate (half_x = 150 mm, 25*20 = 500 mm)
            FixturePlatePin::new("p4", "OOB Pin", GridCoord::new(25, 0), 6.0, 10.0, false),
        ];
        let clamps = vec![
            // Valid threaded slot (2, 0)
            FixturePlateClamp::default_at("c1", "Valid Clamp", GridCoord::new(2, 0), 180.0, 6.0),
            // Error: clamp on reamed-only slot (3, 0)
            FixturePlateClamp::default_at("c2", "Bad Hole Clamp", GridCoord::new(3, 0), 0.0, 6.0),
            // Error: duplicate slot (2, 0)
            FixturePlateClamp::default_at("c3", "Dup Clamp", GridCoord::new(2, 0), 90.0, 6.0),
        ];

        let issues = validate_fixture_plate_slots(
            20.0,
            FixtureGridPattern::AlternatingCheckerboard,
            300.0,
            200.0,
            6.0,
            6.0,
            &pins,
            &clamps,
        );

        assert!(issues.iter().any(|i| {
            i.hardware_id == "p2"
                && i.kind == FixturePlateSlotIssueKind::PinOnNonReamedHole
                && i.is_error()
        }));
        assert!(issues.iter().any(|i| {
            i.hardware_id == "p3"
                && i.kind == FixturePlateSlotIssueKind::DuplicateSlotOccupancy
                && i.is_error()
        }));
        assert!(issues.iter().any(|i| {
            i.hardware_id == "p4"
                && i.kind == FixturePlateSlotIssueKind::OutOfPlateBounds
                && !i.is_error()
        }));
        assert!(issues.iter().any(|i| {
            i.hardware_id == "c2"
                && i.kind == FixturePlateSlotIssueKind::ClampOnNonThreadedHole
                && i.is_error()
        }));
        assert!(issues.iter().any(|i| {
            i.hardware_id == "c3"
                && i.kind == FixturePlateSlotIssueKind::DuplicateSlotOccupancy
                && i.is_error()
        }));
    }

    #[test]
    fn fixture_plate_with_pins_and_clamps_is_watertight_with_lean_bvh_and_overlay() {
        let (mut setup, resolved) = make_box_setup(100.0, 80.0, 20.0);
        // Stock spans X: [-50, 50], Y: [-40, 40], Z: [-20, 0]
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_smw",
            "SMW 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
            // Two reamed dowel pins protruding 12 mm above plate top (Z = -20 .. -8)
            pins.push(FixturePlatePin::new(
                "pin_1",
                "Datum Pin",
                GridCoord::new(-3, 0),
                6.0,
                12.0,
                true,
            ));
            pins.push(FixturePlatePin::new(
                "pin_2",
                "Align Pin",
                GridCoord::new(3, 0),
                6.0,
                12.0,
                false,
            ));
            // Two bolt-down clamps (default StockTop = 0):
            // stud shaft Z = -20 .. 0, strap Z = 0 .. 10, bolt head Z = 10 .. 16
            // On StaggeredCombined (row_step = 10 mm), (0, -6) = (0, -60) and (0, 6) = (0, +60).
            clamps.push(FixturePlateClamp::default_at(
                "clamp_1",
                "Front Clamp",
                GridCoord::new(0, -6),
                90.0,
                6.0,
            ));
            clamps.push(FixturePlateClamp::default_at(
                "clamp_2",
                "Rear Clamp",
                GridCoord::new(0, 6),
                270.0,
                6.0,
            ));
        }
        setup.fixtures = vec![plate];

        let solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_eq!(solids.len(), 1);
        let sol = &solids[0];

        assert_watertight_outward_solid(&sol.mesh_wcs, "SMW plate + 2 pins + 2 clamps");
        assert!(!sol.is_spoilboard);
        assert!(approx_eq(sol.allowed_overcut_mm, 0.0, 1e-9));

        // Plate slab: X [-150, 150], Y [-100, 100], Z [-32.7, -20.0];
        // default StockTop clamps reach Z = 0 + 10 (strap) + 6 (bolt head) = +16.0
        assert!(approx_eq(sol.aabb_wcs.min.x, -150.0, 1e-6));
        assert!(approx_eq(sol.aabb_wcs.max.x, 150.0, 1e-6));
        assert!(approx_eq(sol.aabb_wcs.min.y, -100.0, 1e-6));
        assert!(approx_eq(sol.aabb_wcs.max.y, 100.0, 1e-6));
        assert!(approx_eq(sol.aabb_wcs.min.z, -32.7, 1e-6));
        assert!(approx_eq(sol.aabb_wcs.max.z, 16.0, 1e-6));

        // Overlay carries full grid holes while collision TriMesh3D stays lean (no hole cylinders!)
        let overlay = sol
            .plate_grid_overlay
            .as_ref()
            .expect("plate_grid_overlay populated");
        assert!(approx_eq(overlay.z_top_wcs, -20.0, 1e-9));
        assert!(overlay.holes.len() > 100);
        // 1 box (12 tris) + 2 pins (2 * 96) + 2 straps (2 * 12) + 2 stud shafts (2 * 96) + 2 bolt heads (2 * 96) = 612 tris
        assert!(
            sol.mesh_wcs.len() < 800,
            "BVH mesh should remain lean without grid hole cylinders (got {} tris)",
            sol.mesh_wcs.len()
        );

        // Downward ray onto pin_1 at (-60, 0) hits Z = -8.0
        let hit_pin = sol
            .mesh_wcs
            .raycast(DVec3::new(-60.0, 0.0, 30.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_pin.point.z, -8.0, 1e-6));

        // Downward ray onto clamp_1 bolt head at (0, -60) hits Z = +16.0
        let hit_bolt = sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, -60.0, 30.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_bolt.point.z, 16.0, 1e-6));

        // Downward ray onto clamp_1 strap nose at (0, -48) hits Z = +10.0
        let hit_strap = sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, -48.0, 30.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_strap.point.z, 10.0, 1e-6));

        // Downward ray onto open plate surface at (0, 0) hits Z = -20.0
        let hit_slab = sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, 0.0, 30.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_slab.point.z, -20.0, 1e-6));

        // Footprint_2d covers raised pins & clamps without blocking open center of plate
        assert!(sol.footprint_2d.contains_point(DVec2::new(-60.0, 0.0)));
        assert!(sol.footprint_2d.contains_point(DVec2::new(0.0, -60.0)));
        assert!(!sol.footprint_2d.contains_point(DVec2::new(0.0, 0.0)));
    }

    #[test]
    fn fixture_plate_collision_checking_rapid_lifting_and_z_slab_2d_avoid_projection() {
        use crate::{
            AvoidRegionConfig, MotionRole, SegmentMotion3D, ToolAssemblyProfile, ToolpathBuilder,
            ToolpathSegment3D,
            avoid_regions::{AvoidRegionInput, resolve_avoid_region_2d},
            check_segments_fixture_collisions_par, route_toolpath_around_fixtures,
        };
        use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

        let (mut setup, resolved) = make_box_setup(100.0, 80.0, 20.0);
        // Stock Z: [-20, 0]; plate top at Z = -20.0
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_1",
            "SMW 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
            // Pin at (-60, 0): Z = -20 .. -10 (protrusion 10 mm)
            pins.push(FixturePlatePin::new(
                "pin_1",
                "Left Pin",
                GridCoord::new(-3, 0),
                6.0,
                10.0,
                true,
            ));
            // Flush plate-mounted clamp (`StockBottom`) at (0, -60) pointing +Y:
            // strap Z = -20 .. -10, bolt head Z = -10 .. -2 (top = -2 mm)
            let mut clamp = FixturePlateClamp::default_at(
                "clamp_1",
                "Front Clamp",
                GridCoord::new(0, -6),
                90.0,
                6.0,
            );
            clamp.z_reference = FixtureZRef::StockBottom;
            clamp.bolt_head_height = ParamLength::from_mm(8.0);
            clamps.push(clamp);
        }
        setup.fixtures = vec![plate];
        let fixtures =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();

        let tool = Tool {
            id: ToolId("t_6mm".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "6mm Flat Endmill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            presets: Vec::new(),
        };
        let profile = ToolAssemblyProfile::from_tool(&tool);

        // 1. Parallel collision check catches:
        //    (a) Flute contact against raised dowel pin at (-60, 0, -14)
        //    (b) Flute contact against clamp bolt head at (0, -60, -5)
        //    (c) Cutting plunge below plate top into aluminum plate slab at (0, 0, -21)
        //    (d) Safe cut above plate & away from pins/clamps at (20, 20, -15) -> NO collision!
        let make_cut = |start: DVec3, end: DVec3| ToolpathSegment3D {
            start_wcs: start,
            end_wcs: end,
            motion: SegmentMotion3D::Linear {
                feed_mm_min: 800.0,
                role: MotionRole::Cut,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        };
        let segs = vec![
            (
                0usize,
                0usize,
                make_cut(DVec3::new(-80.0, 0.0, -14.0), DVec3::new(-40.0, 0.0, -14.0)),
            ),
            (
                1,
                0,
                make_cut(
                    DVec3::new(-20.0, -60.0, -5.0),
                    DVec3::new(20.0, -60.0, -5.0),
                ),
            ),
            (
                2,
                0,
                make_cut(DVec3::new(-10.0, 0.0, -21.0), DVec3::new(10.0, 0.0, -21.0)),
            ),
            (
                3,
                0,
                make_cut(DVec3::new(15.0, 20.0, -15.0), DVec3::new(35.0, 20.0, -15.0)),
            ),
        ];
        let hits = check_segments_fixture_collisions_par(&segs, &[profile], &fixtures, false);
        let hit_spans: Vec<usize> = hits.iter().map(|(idx, _)| *idx).collect();
        assert_eq!(hit_spans, vec![0, 1, 2]);

        // 2. Automatic rapid routing lifts G0 rapid cleanly over clamp bolt head (top Z = -2.0)
        let mut tb = ToolpathBuilder::new("op_plate");
        tb.rapid_to(DVec3::new(-20.0, -60.0, -6.0));
        tb.rapid_to(DVec3::new(20.0, -60.0, -6.0));
        let mut tp = tb.finish();
        let summary =
            route_toolpath_around_fixtures(&mut tp, &tool, &resolved, &fixtures, true, None);
        assert!(summary.rapid_lifts_inserted >= 1);
        assert!(summary.max_lifted_z_wcs > -2.0 + 1.0);
        // After routing, zero rapid segments collide with the fixture plate!
        let routed_items: Vec<(usize, usize, ToolpathSegment3D)> = tp
            .segments_wcs
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, s)| (i, 0, s))
            .collect();
        let post_hits =
            check_segments_fixture_collisions_par(&routed_items, &[profile], &fixtures, false);
        assert!(
            post_hits.is_empty(),
            "expected zero post-routing hits, got {post_hits:?}"
        );

        // 3. Z-slab 2D avoid projection (`resolve_avoid_region_2d`):
        let avoid_cfg = AvoidRegionConfig {
            avoid_all_fixtures: true,
            axial_clearance: ParamLength::from_mm(0.5),
            radial_clearance: ParamLength::from_mm(0.5),
            ..Default::default()
        };
        let empty_doc = CadDocument::empty();

        // 3a. Upper pass above both pin (-10) and clamp (-2): Z in [-0.5, 0.0] -> empty!
        let upper = resolve_avoid_region_2d(&AvoidRegionInput {
            doc: &empty_doc,
            sketches: &[],
            setup: &resolved,
            avoid: &avoid_cfg,
            shared_regions: &[],
            fixtures: &fixtures,
            tool: Some(&tool),
            tool_radius_mm: 3.0,
            z_bottom_wcs: -0.5,
            z_top_wcs: 0.0,
            display_unit: DisplayUnit::Millimeter,
        });
        assert!(
            upper.is_empty(),
            "upper cutting band above pins/clamps should have empty avoid region"
        );

        // 3b. Mid pass overlapping clamp bolt head (-10..-2) but above pin top (-10): Z in [-6.0, 0.0]
        let mid = resolve_avoid_region_2d(&AvoidRegionInput {
            doc: &empty_doc,
            sketches: &[],
            setup: &resolved,
            avoid: &avoid_cfg,
            shared_regions: &[],
            fixtures: &fixtures,
            tool: Some(&tool),
            tool_radius_mm: 3.0,
            z_bottom_wcs: -6.0,
            z_top_wcs: 0.0,
            display_unit: DisplayUnit::Millimeter,
        });
        assert!(mid.nominal_region.contains_point(DVec2::new(0.0, -60.0)));
        assert!(!mid.nominal_region.contains_point(DVec2::new(-60.0, 0.0)));
        assert!(!mid.nominal_region.contains_point(DVec2::new(0.0, 0.0)));

        // 3c. Full-depth pass down to stock bottom == plate top (Z = -20.0):
        //     BOTH pin and clamp MUST be avoided, while open plate area (0, 0) MUST NOT be blocked!
        let full_depth = resolve_avoid_region_2d(&AvoidRegionInput {
            doc: &empty_doc,
            sketches: &[],
            setup: &resolved,
            avoid: &avoid_cfg,
            shared_regions: &[],
            fixtures: &fixtures,
            tool: Some(&tool),
            tool_radius_mm: 3.0,
            z_bottom_wcs: -20.0,
            z_top_wcs: 0.0,
            display_unit: DisplayUnit::Millimeter,
        });
        assert!(
            full_depth
                .nominal_region
                .contains_point(DVec2::new(-60.0, 0.0))
        );
        assert!(
            full_depth
                .nominal_region
                .contains_point(DVec2::new(0.0, -60.0))
        );
        assert!(
            !full_depth
                .nominal_region
                .contains_point(DVec2::new(0.0, 0.0)),
            "plate slab beneath stock_z_min must NOT block open XY cuts at or above z_top!"
        );
        assert!(
            !full_depth
                .effective_region
                .contains_point(DVec2::new(0.0, 0.0)),
            "effective avoid region must stay open away from raised pins and clamps!"
        );

        // 3d. Overcut pass plunging below plate top (Z = -22.0): plate slab IS projected!
        let plunge_into_plate = resolve_avoid_region_2d(&AvoidRegionInput {
            doc: &empty_doc,
            sketches: &[],
            setup: &resolved,
            avoid: &avoid_cfg,
            shared_regions: &[],
            fixtures: &fixtures,
            tool: Some(&tool),
            tool_radius_mm: 3.0,
            z_bottom_wcs: -22.0,
            z_top_wcs: -18.0,
            display_unit: DisplayUnit::Millimeter,
        });
        assert!(
            plunge_into_plate
                .nominal_region
                .contains_point(DVec2::new(0.0, 0.0)),
            "cutting below plate z_top must avoid the plate slab itself"
        );
    }

    #[test]
    fn tall_stock_plate_clamp_z_elevation_avoid_collision_and_rapid_lifting() {
        use crate::{
            AvoidRegionConfig, MotionRole, SegmentMotion3D, ToolAssemblyProfile, ToolpathBuilder,
            ToolpathSegment3D,
            avoid_regions::{AvoidRegionInput, resolve_avoid_region_2d},
            check_segments_fixture_collisions_par, route_toolpath_around_fixtures,
        };
        use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

        // Tall 25 mm billet: Z in [-25, 0], plate_top = -25.0 mm
        let (mut setup, resolved) = make_box_setup(100.0, 80.0, 25.0);
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_tall",
            "SMW 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        if let FixtureKind::FixturePlate { clamps, .. } = &mut plate.kind {
            let mut clamp = FixturePlateClamp::default_at(
                "clamp_top",
                "Stock-Top Clamp",
                GridCoord::new(0, -6), // bolt at (0, -60) on StaggeredCombined, strap nose extends toward +Y (-42)
                90.0,
                6.0, // bolt_diameter = 9.0 mm (radius 4.5 mm)
            );
            assert_eq!(clamp.z_reference, FixtureZRef::StockTop);
            clamp.strap_height = ParamLength::from_mm(10.0);
            clamp.bolt_head_height = ParamLength::from_mm(5.0);
            clamps.push(clamp);
        }
        setup.fixtures = vec![plate.clone()];

        let fixtures =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_eq!(fixtures.len(), 1);
        let sol = &fixtures[0];

        // 1. Default StockTop clamp builds a watertight manifold mesh:
        //    strap Z in [0, 10], stud shaft Z in [-25, 0], bolt head Z in [10, 15], max.z == 15.0
        assert_watertight_outward_solid(&sol.mesh_wcs, "tall stock default StockTop plate clamp");
        assert!(approx_eq(sol.aabb_wcs.max.z, 15.0, 1e-6));
        assert!(approx_eq(sol.aabb_wcs.min.z, -37.7, 1e-6));

        let hit_bolt_head = sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, -60.0, 30.0), DVec3::NEG_Z, f64::INFINITY)
            .expect("ray onto bolt head must hit");
        assert!(approx_eq(hit_bolt_head.point.z, 15.0, 1e-6));

        let hit_strap = sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, -48.0, 30.0), DVec3::NEG_Z, f64::INFINITY)
            .expect("ray onto clamp strap must hit");
        assert!(approx_eq(hit_strap.point.z, 10.0, 1e-6));

        // Horizontal ray at Z = -12.5 mm strikes the stud shaft grounding the strap to the plate
        let hit_stud_shaft = sol
            .mesh_wcs
            .raycast(DVec3::new(-20.0, -60.0, -12.5), DVec3::X, f64::INFINITY)
            .expect("horizontal ray at mid-stock Z must strike vertical bolt/stud shaft");
        assert!(approx_eq(hit_stud_shaft.point.x, -4.5, 0.1));

        let tool = Tool {
            id: ToolId("t_6mm".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "6mm Flat Endmill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
            presets: Vec::new(),
        };
        let profile = ToolAssemblyProfile::from_tool(&tool);

        // 2. Upper facing pass at Z = -1.0 mm projects the stock-top clamp into its 2D keep-out region!
        let avoid_cfg = AvoidRegionConfig {
            avoid_all_fixtures: true,
            axial_clearance: ParamLength::from_mm(0.5),
            radial_clearance: ParamLength::from_mm(0.5),
            ..Default::default()
        };
        let empty_doc = CadDocument::empty();
        let upper_facing = resolve_avoid_region_2d(&AvoidRegionInput {
            doc: &empty_doc,
            sketches: &[],
            setup: &resolved,
            avoid: &avoid_cfg,
            shared_regions: &[],
            fixtures: &fixtures,
            tool: Some(&tool),
            tool_radius_mm: 3.0,
            z_bottom_wcs: -1.0,
            z_top_wcs: 0.0,
            display_unit: DisplayUnit::Millimeter,
        });
        assert!(
            !upper_facing.is_empty(),
            "upper facing pass at Z = -1 mm must avoid StockTop plate clamp"
        );
        assert!(
            upper_facing
                .nominal_region
                .contains_point(DVec2::new(0.0, -60.0)),
            "upper facing avoid region must cover clamp bolt XY"
        );
        assert!(
            upper_facing
                .nominal_region
                .contains_point(DVec2::new(0.0, -48.0)),
            "upper facing avoid region must cover clamp strap nose XY"
        );
        assert!(
            !upper_facing
                .nominal_region
                .contains_point(DVec2::new(0.0, 0.0)),
            "open stock center must remain clear"
        );

        // 3. Parallel collision check flags FixtureCollision crossing the strap above stock top at Z = +4 mm
        let make_cut = |start: DVec3, end: DVec3| ToolpathSegment3D {
            start_wcs: start,
            end_wcs: end,
            motion: SegmentMotion3D::Linear {
                feed_mm_min: 800.0,
                role: MotionRole::Cut,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        };
        let segs = vec![
            (
                0usize,
                0usize,
                make_cut(DVec3::new(-20.0, -48.0, 4.0), DVec3::new(20.0, -48.0, 4.0)),
            ),
            (
                1,
                0,
                make_cut(
                    DVec3::new(-20.0, -60.0, -12.0),
                    DVec3::new(20.0, -60.0, -12.0),
                ),
            ),
            (
                2,
                0,
                make_cut(DVec3::new(10.0, 20.0, -1.0), DVec3::new(30.0, 20.0, -1.0)),
            ),
        ];
        let hits = check_segments_fixture_collisions_par(&segs, &[profile], &fixtures, false);
        let hit_indices: Vec<usize> = hits.iter().map(|(idx, _)| *idx).collect();
        assert_eq!(hit_indices, vec![0, 1]);

        // 4. Rapid routing lifts a G0 rapid crossing the clamp cleanly above 15.0 + clearance_margin_mm
        let mut tb = ToolpathBuilder::new("op_tall_rapid");
        tb.rapid_to(DVec3::new(-25.0, -60.0, 5.0));
        tb.rapid_to(DVec3::new(25.0, -60.0, 5.0));
        let mut tp = tb.finish();
        let summary =
            route_toolpath_around_fixtures(&mut tp, &tool, &resolved, &fixtures, true, None);
        assert!(summary.rapid_lifts_inserted >= 1);
        assert!(
            summary.max_lifted_z_wcs > 15.0 + sol.clearance_margin_mm - 1e-6,
            "expected rapid lift > {}, got {}",
            15.0 + sol.clearance_margin_mm,
            summary.max_lifted_z_wcs
        );
        let routed_items: Vec<(usize, usize, ToolpathSegment3D)> = tp
            .segments_wcs
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, s)| (i, 0, s))
            .collect();
        let post_hits =
            check_segments_fixture_collisions_par(&routed_items, &[profile], &fixtures, false);
        assert!(
            post_hits.is_empty(),
            "expected zero post-routing collisions, got {post_hits:?}"
        );

        // 5. StockBottom mode places a flush plate-mounted clamp at Z in [-25, -10] cleanly
        if let FixtureKind::FixturePlate { clamps, .. } = &mut plate.kind {
            clamps[0].z_reference = FixtureZRef::StockBottom;
        }
        setup.fixtures = vec![plate];
        let flush_fixtures =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        let flush_sol = &flush_fixtures[0];
        assert_watertight_outward_solid(&flush_sol.mesh_wcs, "tall stock StockBottom flush clamp");
        assert!(approx_eq(flush_sol.aabb_wcs.max.z, -10.0, 1e-6));
        let hit_flush_bolt = flush_sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, -60.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .expect("ray onto flush clamp bolt head must hit");
        assert!(approx_eq(hit_flush_bolt.point.z, -10.0, 1e-6));
        let hit_flush_strap = flush_sol
            .mesh_wcs
            .raycast(DVec3::new(0.0, -48.0, 10.0), DVec3::NEG_Z, f64::INFINITY)
            .expect("ray onto flush clamp strap must hit");
        assert!(approx_eq(hit_flush_strap.point.z, -15.0, 1e-6));
        // Upper facing pass at Z = -1 mm is completely clear of a flush clamp topping out at Z = -10 mm
        let upper_flush = resolve_avoid_region_2d(&AvoidRegionInput {
            doc: &empty_doc,
            sketches: &[],
            setup: &resolved,
            avoid: &avoid_cfg,
            shared_regions: &[],
            fixtures: &flush_fixtures,
            tool: Some(&tool),
            tool_radius_mm: 3.0,
            z_bottom_wcs: -1.0,
            z_top_wcs: 0.0,
            display_unit: DisplayUnit::Millimeter,
        });
        assert!(
            upper_flush.is_empty(),
            "upper facing pass at Z = -1 mm should be clear of StockBottom flush clamp at Z = -10 mm"
        );
    }

    #[test]
    fn fixture_datum_pin_wcs_resolves_all_four_z_datums_and_aligns_3d_pin_at_origin() {
        use crate::wcs::{PinWcsZDatum, describe_wcs_origin, describe_wcs_origin_with_fixtures};

        let step_txt = sample_machined_plate_step().unwrap();
        let step_doc = MonstertruckKernel
            .load_step_bytes(
                "machined_plate.step",
                step_txt.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .unwrap();

        let make_plate = |z_offset_mm: f64| -> FixtureBody {
            let mut plate = FixtureBody::default_fixture_plate(
                "plate_1",
                "SMW 20mm Plate",
                FixturePlatePreset::SmwMetric20mm,
            );
            if let FixtureKind::FixturePlate {
                origin_xy_wcs,
                z_offset,
                pins,
                ..
            } = &mut plate.kind
            {
                // Non-zero plate offset relative to stock center to exercise full offset math
                *origin_xy_wcs = [ParamLength::from_mm(5.0), ParamLength::from_mm(-3.0)];
                *z_offset = ParamLength::from_mm(z_offset_mm);
                pins.push(FixturePlatePin::new(
                    "pin_ref",
                    "Pin A",
                    GridCoord::new(-3, 4),
                    6.0,
                    12.0,
                    true,
                ));
                pins.push(FixturePlatePin::new(
                    "pin_sec",
                    "Pin B",
                    GridCoord::new(1, 4),
                    6.0,
                    12.0,
                    false,
                ));
            }
            plate
        };

        // Test both 3D STEP model and Pure-2D FixedBox across all 4 PinWcsZDatum modes!
        for (mode_label, doc_ref, use_fixed_box) in [
            ("3D STEP", &step_doc, false),
            ("Pure-2D FixedBox", &CadDocument::empty(), true),
        ] {
            for z_datum in PinWcsZDatum::ALL {
                let z_offset_mm = -2.0; // Distinct PlateTop vs StockBottom!
                let mut setup = Setup::new("s_pin", "Probed Pin Setup", WorkOffsetSlot::G54);
                if use_fixed_box {
                    setup.stock = StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(100.0),
                        depth_y: ParamLength::from_mm(80.0),
                        height_z: ParamLength::from_mm(20.0),
                        xy_align: FixedBoxXyAlign::CenterXy,
                        z_align: FixedBoxZAlign::CenterZ,
                    };
                }
                setup.fixtures = vec![make_plate(z_offset_mm)];
                setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                    fixture_id: "plate_1".to_string(),
                    pin_id: "pin_ref".to_string(),
                    z_datum,
                };

                let resolved = setup
                    .resolve_immutable(doc_ref, DisplayUnit::Millimeter)
                    .unwrap();
                let stock_aabb = resolved.stock.aabb_wcs();
                let datum = resolved
                    .probed_pin_datum
                    .as_ref()
                    .expect("probed_pin_datum must be populated");

                assert!(datum.wcs_anchored_to_pin);
                assert_eq!(datum.fixture_id, "plate_1");
                assert_eq!(datum.pin_id, "pin_ref");
                assert_eq!(datum.pin_name, "Pin A");
                assert_eq!(datum.grid_coord, GridCoord::new(-3, 4));
                assert_eq!(datum.z_datum, z_datum);
                assert!(approx_eq(datum.pin_xy_wcs_mm[0], 0.0, 1e-9));
                assert!(approx_eq(datum.pin_xy_wcs_mm[1], 0.0, 1e-9));
                assert!(approx_eq(datum.wcs_origin_from_pin_xy_mm[0], 0.0, 1e-9));
                assert!(approx_eq(datum.wcs_origin_from_pin_xy_mm[1], 0.0, 1e-9));

                // Plate origin offset is (5, -3) from stock center; pin_ref is at (-3*20, 2*20) = (-60, 40) from plate origin.
                // So pin is at (-55, +37) from stock center -> stock center is at (+55, -37) from pin!
                assert!(approx_eq(datum.stock_center_from_pin_xy_mm[0], 55.0, 1e-6));
                assert!(approx_eq(datum.stock_center_from_pin_xy_mm[1], -37.0, 1e-6));
                assert!(approx_eq(stock_aabb.center().x, 55.0, 1e-6));
                assert!(approx_eq(stock_aabb.center().y, -37.0, 1e-6));

                // Secondary pin B is at (+1, +2) -> delta = (+4*20, 0) = (+80, 0), dist=80, angle=0 deg
                assert_eq!(datum.secondary_pins.len(), 1);
                let sec = &datum.secondary_pins[0];
                assert_eq!(sec.pin_id, "pin_sec");
                assert!(approx_eq(sec.delta_from_primary_xy_mm[0], 80.0, 1e-6));
                assert!(approx_eq(sec.delta_from_primary_xy_mm[1], 0.0, 1e-6));
                assert!(approx_eq(sec.distance_from_primary_mm, 80.0, 1e-6));
                assert!(approx_eq(sec.angle_from_primary_deg, 0.0, 1e-6));

                // Resolve 3D fixture plate and assert the actual 3D pin cylinder sits at EXACT (0.0, 0.0)!
                let solids =
                    resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter)
                        .unwrap();
                assert_eq!(solids.len(), 1);
                let sol = &solids[0];
                let overlay = sol.plate_grid_overlay.as_ref().unwrap();

                let expected_plate_top = stock_aabb.min.z + z_offset_mm;
                let expected_pin_top = expected_plate_top + 12.0;
                match z_datum {
                    PinWcsZDatum::StockTop => {
                        assert!(
                            approx_eq(stock_aabb.max.z, 0.0, 1e-6),
                            "{mode_label}/{z_datum:?}: expected stock_max_z=0, got {}",
                            stock_aabb.max.z
                        );
                    }
                    PinWcsZDatum::PlateTop => {
                        assert!(
                            approx_eq(overlay.z_top_wcs, 0.0, 1e-6),
                            "{mode_label}/{z_datum:?}: expected plate_top=0, got {}",
                            overlay.z_top_wcs
                        );
                        assert!(approx_eq(stock_aabb.min.z, -z_offset_mm, 1e-6));
                    }
                    PinWcsZDatum::PinTop => {
                        assert!(
                            approx_eq(expected_pin_top, 0.0, 1e-6),
                            "{mode_label}/{z_datum:?}: expected pin_top=0, got {expected_pin_top}"
                        );
                        assert!(approx_eq(overlay.z_top_wcs, -12.0, 1e-6));
                    }
                    PinWcsZDatum::StockBottom => {
                        assert!(
                            approx_eq(stock_aabb.min.z, 0.0, 1e-6),
                            "{mode_label}/{z_datum:?}: expected stock_min_z=0, got {}",
                            stock_aabb.min.z
                        );
                        assert!(approx_eq(overlay.z_top_wcs, z_offset_mm, 1e-6));
                    }
                }

                // Downward ray at exact (0.0, 0.0) hits the top cap of the reference dowel pin!
                let hit_origin = sol
                    .mesh_wcs
                    .raycast(DVec3::new(0.0, 0.0, 50.0), DVec3::NEG_Z, f64::INFINITY)
                    .expect("ray at (0,0) must strike reference pin top");
                assert!(
                    approx_eq(hit_origin.point.z, expected_pin_top, 1e-6),
                    "{mode_label}/{z_datum:?}: ray at (0,0) hit z={}, expected pin top {expected_pin_top}",
                    hit_origin.point.z
                );
                // Just outside pin radius (r = 3.0 mm) at (4.5, 0.0) hits plate slab top, confirming pin is centered at (0, 0)!
                let hit_outside = sol
                    .mesh_wcs
                    .raycast(DVec3::new(4.5, 0.0, 50.0), DVec3::NEG_Z, f64::INFINITY)
                    .expect("ray beside pin must strike plate surface");
                assert!(approx_eq(hit_outside.point.z, expected_plate_top, 1e-6));
                assert!(sol.footprint_2d.contains_point(DVec2::ZERO));
                assert!(!sol.footprint_2d.contains_point(DVec2::new(4.5, 0.0)));

                // Overlay grid hole for (-3, 4) must sit at exact (0.0, 0.0)!
                let ref_hole = overlay
                    .holes
                    .iter()
                    .find(|h| h.coord == GridCoord::new(-3, 4))
                    .expect("reference grid hole present in overlay");
                assert!(approx_eq(ref_hole.xy_wcs.x, 0.0, 1e-9));
                assert!(approx_eq(ref_hole.xy_wcs.y, 0.0, 1e-9));

                // Description helpers include pin name + grid coord when fixtures are passed, clean fallback otherwise
                let rich_desc = describe_wcs_origin_with_fixtures(&setup.wcs, &setup.fixtures);
                assert!(rich_desc.contains("Pin A"));
                assert!(rich_desc.contains("col=-3, row=4"));
                assert!(rich_desc.contains(z_datum.label()));
                let fallback_desc = describe_wcs_origin(&setup.wcs);
                assert!(fallback_desc.contains("pin_ref"));
                assert!(fallback_desc.contains(z_datum.label()));
            }
        }
    }

    #[test]
    fn non_anchored_reference_datum_pin_computes_offsets_and_additional_offset_stays_coherent() {
        use crate::wcs::PinWcsZDatum;

        // 1. Non-anchored StockBoxPoint setup with an enabled FixturePlate marking `is_reference_datum = true`
        let mut setup = Setup::new("s_off", "Offset Readout Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(100.0),
            depth_y: ParamLength::from_mm(80.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_off",
            "SMW 20mm Plate",
            FixturePlatePreset::SmwMetric20mm,
        );
        if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
            pins.push(FixturePlatePin::new(
                "pin_a",
                "Left Ref Pin",
                GridCoord::new(-3, 0), // (-60, 0) in WCS
                6.0,
                10.0,
                true,
            ));
            pins.push(FixturePlatePin::new(
                "pin_b",
                "Upper Pin",
                GridCoord::new(-3, 6), // (-60, 60) on StaggeredCombined -> +60 mm in +Y (90 deg) from pin_a
                6.0,
                10.0,
                false,
            ));
        }
        setup.fixtures = vec![plate];

        let resolved = setup
            .resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter)
            .unwrap();
        let datum = resolved
            .probed_pin_datum
            .as_ref()
            .expect("non-anchored reference pin populates probed_pin_datum");
        assert!(!datum.wcs_anchored_to_pin);
        assert!(approx_eq(datum.pin_xy_wcs_mm[0], -60.0, 1e-9));
        assert!(approx_eq(datum.pin_xy_wcs_mm[1], 0.0, 1e-9));
        assert!(approx_eq(datum.wcs_origin_from_pin_xy_mm[0], 60.0, 1e-9));
        assert!(approx_eq(datum.wcs_origin_from_pin_xy_mm[1], 0.0, 1e-9));
        assert!(approx_eq(datum.part_center_from_pin_xy_mm[0], 60.0, 1e-9));
        assert!(approx_eq(datum.stock_center_from_pin_xy_mm[0], 60.0, 1e-9));
        assert_eq!(datum.secondary_pins.len(), 1);
        assert!(approx_eq(
            datum.secondary_pins[0].distance_from_primary_mm,
            60.0,
            1e-9
        ));
        assert!(approx_eq(
            datum.secondary_pins[0].angle_from_primary_deg,
            90.0,
            1e-9
        ));

        // 2. FixtureDatumPin with non-zero additional_offset_wcs shifts both summary and 3D pin coherently
        setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_off".to_string(),
            pin_id: "pin_a".to_string(),
            z_datum: PinWcsZDatum::StockTop,
        };
        setup.wcs.additional_offset_wcs = [
            ParamLength::from_mm(10.0),
            ParamLength::from_mm(-5.0),
            ParamLength::from_mm(0.0),
        ];
        let shifted = setup
            .resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter)
            .unwrap();
        let s_datum = shifted.probed_pin_datum.as_ref().unwrap();
        assert!(s_datum.wcs_anchored_to_pin);
        assert!(approx_eq(s_datum.pin_xy_wcs_mm[0], -10.0, 1e-9));
        assert!(approx_eq(s_datum.pin_xy_wcs_mm[1], 5.0, 1e-9));
        assert!(approx_eq(s_datum.wcs_origin_from_pin_xy_mm[0], 10.0, 1e-9));
        assert!(approx_eq(s_datum.wcs_origin_from_pin_xy_mm[1], -5.0, 1e-9));
        let solids =
            resolve_setup_fixtures_parametric(&setup, &shifted, DisplayUnit::Millimeter).unwrap();
        let hit_shifted = solids[0]
            .mesh_wcs
            .raycast(DVec3::new(-10.0, 5.0, 20.0), DVec3::NEG_Z, f64::INFINITY)
            .unwrap();
        assert!(approx_eq(hit_shifted.point.z, -10.0, 1e-6));

        // 3. Invalid/missing/disabled references fail explicitly instead of falling back to (0,0,0)
        setup.fixtures[0].enabled = false;
        assert!(matches!(
            setup.resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter),
            Err(CamError::InvalidFixtureDatumPin { .. })
        ));
        setup.fixtures[0].enabled = true;
        setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_off".to_string(),
            pin_id: "no_such_pin".to_string(),
            z_datum: PinWcsZDatum::StockTop,
        };
        assert!(matches!(
            setup.resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter),
            Err(CamError::InvalidFixtureDatumPin { .. })
        ));
    }

    #[test]
    fn staggered_row_carvera_air_grid_voronoi_snapping_validation_and_odd_row_wcs() {
        let origin = DVec2::ZERO;
        let pitch = 20.0;
        let pat = FixtureGridPattern::StaggeredCombined;

        // 1. Exact staggered coordinates:
        //    Row 0: (0, 0), (20, 0)
        //    Row 1: (10, 10), (30, 10)
        //    Row 2: (0, 20), (20, 20)
        //    Row -1: (-10, -10) at (-1, -1) and (+10, -10) at (0, -1)
        let expected_coords = [
            (GridCoord::new(0, 0), DVec2::new(0.0, 0.0)),
            (GridCoord::new(1, 0), DVec2::new(20.0, 0.0)),
            (GridCoord::new(0, 1), DVec2::new(10.0, 10.0)),
            (GridCoord::new(1, 1), DVec2::new(30.0, 10.0)),
            (GridCoord::new(0, 2), DVec2::new(0.0, 20.0)),
            (GridCoord::new(1, 2), DVec2::new(20.0, 20.0)),
            (GridCoord::new(-1, 1), DVec2::new(-10.0, 10.0)),
            (GridCoord::new(-1, -1), DVec2::new(-10.0, -10.0)),
            (GridCoord::new(0, -1), DVec2::new(10.0, -10.0)),
        ];
        for (coord, expected_xy) in expected_coords {
            let xy = grid_coord_to_xy_mm(origin, pitch, pat, coord);
            assert!(
                approx_eq(xy.x, expected_xy.x, 1e-9) && approx_eq(xy.y, expected_xy.y, 1e-9),
                "coord {coord:?}: expected {expected_xy:?}, got {xy:?}"
            );
            assert_eq!(snap_xy_to_grid(origin, pitch, pat, expected_xy), coord);
        }

        // 2. Exact Voronoi snapping between even (0, 0) = (0, 0) and odd (0, 1) = (10, 10):
        //    Midpoint is (5, 5); points closer to (10, 10) snap to (0, 1), closer to (0, 0) snap to (0, 0).
        assert_eq!(
            snap_xy_to_grid(origin, pitch, pat, DVec2::new(4.0, 4.0)),
            GridCoord::new(0, 0)
        );
        assert_eq!(
            snap_xy_to_grid(origin, pitch, pat, DVec2::new(6.0, 6.0)),
            GridCoord::new(0, 1)
        );
        assert_eq!(
            snap_xy_to_grid(origin, pitch, pat, DVec2::new(10.0, 6.0)),
            GridCoord::new(0, 1)
        );
        assert_eq!(
            snap_xy_to_grid(origin, pitch, pat, DVec2::new(-9.0, 9.0)),
            GridCoord::new(-1, 1)
        );
        // Exact Voronoi tie at (5, 5): distance to (0, 0) == distance to (0, 1), lexicographic picks (0, 0)
        assert_eq!(
            snap_xy_to_grid(origin, pitch, pat, DVec2::new(5.0, 5.0)),
            GridCoord::new(0, 0)
        );

        // 3. SMW Carvera Air 20mm preset dimensions (306 x 222 x 17.8 mm), hole enumeration & slot validation
        let mut plate = FixtureBody::default_fixture_plate(
            "plate_carvera",
            FixturePlatePreset::SmwCarveraAir20mm.short_name(),
            FixturePlatePreset::SmwCarveraAir20mm,
        );
        let FixtureKind::FixturePlate {
            preset,
            hole_pattern,
            grid_pitch,
            plate_width_x,
            plate_depth_y,
            plate_thickness,
            threaded_hole_dia,
            dowel_hole_dia,
            pins,
            ..
        } = &mut plate.kind
        else {
            panic!("expected FixturePlate");
        };
        assert_eq!(*preset, FixturePlatePreset::SmwCarveraAir20mm);
        assert_eq!(*hole_pattern, FixtureGridPattern::StaggeredCombined);
        assert!(approx_eq(grid_pitch.value_mm, 20.0, 1e-9));
        assert!(approx_eq(plate_width_x.value_mm, 306.0, 1e-9));
        assert!(approx_eq(plate_depth_y.value_mm, 222.0, 1e-9));
        assert!(approx_eq(plate_thickness.value_mm, 17.8, 1e-9));

        let holes = enumerate_plate_grid_holes(
            DVec2::ZERO,
            grid_pitch.value_mm,
            *hole_pattern,
            plate_width_x.value_mm,
            plate_depth_y.value_mm,
            threaded_hole_dia.value_mm,
            dowel_hole_dia.value_mm,
        );
        // Even rows: 11 rows (-10..=10 step 2) x 15 cols (-7..=7) = 165
        // Odd rows:  10 rows (-9..=9 step 2)  x 16 cols (-8..=7) = 160 -> total 325 holes
        assert_eq!(holes.len(), 325);
        assert!(
            holes
                .iter()
                .all(|h| h.kind == FixtureGridHoleKind::CombinedThreadedAndDowel)
        );
        // Verify symmetric edge holes on odd row 1: (-8, 1) -> (-150, 10) and (7, 1) -> (+150, 10)
        assert!(holes.iter().any(|h| {
            h.coord == GridCoord::new(-8, 1)
                && approx_eq(h.xy_wcs.x, -150.0, 1e-9)
                && approx_eq(h.xy_wcs.y, 10.0, 1e-9)
        }));
        assert!(holes.iter().any(|h| {
            h.coord == GridCoord::new(7, 1)
                && approx_eq(h.xy_wcs.x, 150.0, 1e-9)
                && approx_eq(h.xy_wcs.y, 10.0, 1e-9)
        }));

        // Slot validation on StaggeredCombined: both even and odd rows accept pins & clamps cleanly
        let combined_pins = vec![
            FixturePlatePin::new("p_odd", "Odd Row Pin", GridCoord::new(0, 1), 6.0, 8.0, true),
            FixturePlatePin::new(
                "p_edge",
                "Neg Edge Odd Pin",
                GridCoord::new(-8, 1),
                6.0,
                8.0,
                false,
            ),
        ];
        let combined_clamps = vec![FixturePlateClamp::default_at(
            "c_even",
            "Even Clamp",
            GridCoord::new(2, 0),
            180.0,
            6.0,
        )];
        assert!(
            validate_fixture_plate_slots(
                20.0,
                FixtureGridPattern::StaggeredCombined,
                306.0,
                222.0,
                6.0,
                6.0,
                &combined_pins,
                &combined_clamps,
            )
            .is_empty()
        );

        // Slot validation on StaggeredRowsAlternating: even row = Threaded, odd row = ReamedDowel
        let bad_alt_pins = vec![FixturePlatePin::new(
            "p_even_bad",
            "Pin On Even Row",
            GridCoord::new(0, 0),
            6.0,
            8.0,
            true,
        )];
        let bad_alt_clamps = vec![FixturePlateClamp::default_at(
            "c_odd_bad",
            "Clamp On Odd Row",
            GridCoord::new(0, 1),
            180.0,
            6.0,
        )];
        let alt_issues = validate_fixture_plate_slots(
            20.0,
            FixtureGridPattern::StaggeredRowsAlternating,
            306.0,
            222.0,
            6.0,
            6.0,
            &bad_alt_pins,
            &bad_alt_clamps,
        );
        assert!(alt_issues.iter().any(|i| {
            i.hardware_id == "p_even_bad" && i.kind == FixturePlateSlotIssueKind::PinOnNonReamedHole
        }));
        assert!(alt_issues.iter().any(|i| {
            i.hardware_id == "c_odd_bad"
                && i.kind == FixturePlateSlotIssueKind::ClampOnNonThreadedHole
        }));

        // 4. Probed-pin WCS anchored on an odd staggered row (0, 1) = (10, 10) mm shifts to (0, 0)!
        pins.push(FixturePlatePin::new(
            "pin_odd_datum",
            "Odd Row Datum Pin",
            GridCoord::new(0, 1), // (+10, +10) relative to plate origin
            6.0,
            10.0,
            true,
        ));
        pins.push(FixturePlatePin::new(
            "pin_even_ref",
            "Even Row Pin",
            GridCoord::new(1, 0), // (+20, 0) relative to plate origin -> (+10, -10) from primary
            6.0,
            10.0,
            false,
        ));

        let mut setup = Setup::new("s_staggered", "Carvera Air Setup", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(100.0),
            depth_y: ParamLength::from_mm(80.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.fixtures = vec![plate];
        setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_carvera".to_string(),
            pin_id: "pin_odd_datum".to_string(),
            z_datum: crate::PinWcsZDatum::PlateTop,
        };

        let resolved = setup
            .resolve_immutable(&CadDocument::empty(), DisplayUnit::Millimeter)
            .unwrap();
        let datum = resolved
            .probed_pin_datum
            .as_ref()
            .expect("probed pin datum populated for staggered plate");
        assert!(datum.wcs_anchored_to_pin);
        assert!(approx_eq(datum.pin_xy_wcs_mm[0], 0.0, 1e-9));
        assert!(approx_eq(datum.pin_xy_wcs_mm[1], 0.0, 1e-9));
        // Stock center was (0, 0), pin was at (+10, +10), so stock center is now (-10, -10) in WCS
        assert!(approx_eq(datum.stock_center_from_pin_xy_mm[0], -10.0, 1e-9));
        assert!(approx_eq(datum.stock_center_from_pin_xy_mm[1], -10.0, 1e-9));
        // Secondary pin at (1, 0) = (+20, 0) sits at (+10, -10) from primary pin (0, 1) = (+10, +10)
        assert_eq!(datum.secondary_pins.len(), 1);
        assert!(approx_eq(
            datum.secondary_pins[0].delta_from_primary_xy_mm[0],
            10.0,
            1e-9
        ));
        assert!(approx_eq(
            datum.secondary_pins[0].delta_from_primary_xy_mm[1],
            -10.0,
            1e-9
        ));
        // 3D resolved pin solid sits right at (0, 0) with top at Z = +10.0 (PlateTop = 0, protrusion = 10)
        let solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        let hit = solids[0]
            .mesh_wcs
            .raycast(DVec3::new(0.0, 0.0, 20.0), DVec3::NEG_Z, f64::INFINITY)
            .expect("raycast hits odd-row datum pin shifted to WCS origin (0, 0)");
        assert!(approx_eq(hit.point.z, 10.0, 1e-6));
    }

    #[test]
    fn smw_metric_20mm_defaults_to_staggered_combined_and_accepts_both_pins_and_clamps() {
        assert_eq!(
            FixturePlatePreset::SmwMetric20mm.default_pattern(),
            FixtureGridPattern::StaggeredCombined
        );
        let fresh = FixtureBody::default_fixture_plate(
            "plate_smw20",
            FixturePlatePreset::SmwMetric20mm.short_name(),
            FixturePlatePreset::SmwMetric20mm,
        );
        match &fresh.kind {
            FixtureKind::FixturePlate {
                preset,
                hole_pattern,
                ..
            } => {
                assert_eq!(*preset, FixturePlatePreset::SmwMetric20mm);
                assert_eq!(*hole_pattern, FixtureGridPattern::StaggeredCombined);
                for coord in [
                    GridCoord::new(0, 0),
                    GridCoord::new(1, 0),
                    GridCoord::new(0, 1),
                    GridCoord::new(-1, 1),
                ] {
                    let hk = hole_kind_at(*hole_pattern, coord);
                    assert!(hk.accepts_dowel_pin());
                    assert!(hk.accepts_clamp_bolt());
                }
            }
            other => panic!("expected FixturePlate, got {other:?}"),
        }
    }

    #[test]
    fn rotary_module_presets_chucks_orientations_axes_are_watertight_and_trigger_rule6_and_rapid_lift()
     {
        use crate::{
            MotionRole, RotaryAxisKind, SegmentMotion3D, ToolAssemblyProfile, ToolpathBuilder,
            ToolpathSegment3D, check_segments_fixture_collisions_par,
            route_toolpath_around_fixtures,
        };
        use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

        let (mut setup, resolved) = make_box_setup(100.0, 40.0, 40.0);
        // Stock spans X: [-50, 50], Y: [-20, 20], Z: [-40, 0]

        // 1. Default presets: CarveraAir4thAxis & MakeraZ14thAxis default to FourJaw + Reverse
        for preset in [
            RotaryFixturePreset::CarveraAir4thAxis,
            RotaryFixturePreset::MakeraZ14thAxis,
        ] {
            let body = FixtureBody::default_rotary_module("rot_def", preset.short_name(), preset);
            assert_eq!(body.kind.short_badge(), "Rotary");
            match &body.kind {
                FixtureKind::RotaryModule(rot) => {
                    assert_eq!(rot.chuck_kind, RotaryChuckKind::FourJaw);
                    assert_eq!(rot.jaw_orientation, RotaryJawOrientation::Reverse);
                    assert!(approx_eq(rot.chuck_diameter.value_mm, 50.0, 1e-6));
                }
                other => panic!("expected RotaryModule, got {other:?}"),
            }
        }

        // 2. Watertight manifold check across all presets, chuck kinds, jaw orientations, axes, and sides
        for preset in RotaryFixturePreset::ALL {
            for chuck_kind in RotaryChuckKind::ALL {
                for jaw_orientation in RotaryJawOrientation::ALL {
                    for axis in RotaryAxisKind::ALL {
                        for chuck_end_positive in [false, true] {
                            let mut body = FixtureBody::default_rotary_module(
                                "rot_test",
                                preset.short_name(),
                                preset,
                            );
                            if let FixtureKind::RotaryModule(rot) = &mut body.kind {
                                rot.axis = axis;
                                rot.chuck_end_positive = chuck_end_positive;
                                rot.chuck_kind = chuck_kind;
                                rot.jaw_orientation = jaw_orientation;
                            }
                            setup.fixtures = vec![body];
                            let solids = resolve_setup_fixtures_parametric(
                                &setup,
                                &resolved,
                                DisplayUnit::Millimeter,
                            )
                            .unwrap();
                            assert_eq!(solids.len(), 1);
                            assert_watertight_outward_solid(
                                &solids[0].mesh_wcs,
                                &format!(
                                    "{preset:?}/{chuck_kind:?}/{jaw_orientation:?}/{axis:?}/pos={chuck_end_positive}"
                                ),
                            );
                            assert!(!solids[0].footprint_2d.is_empty());
                        }
                    }
                }
            }
        }

        // 3. Reverse jaws protrude radially farther than Forward jaws; 4-jaw has more triangles than 3-jaw
        let mut rot_rev = FixtureBody::default_rotary_module(
            "rot_rev",
            "Carvera Air Reverse",
            RotaryFixturePreset::CarveraAir4thAxis,
        );
        if let FixtureKind::RotaryModule(rot) = &mut rot_rev.kind {
            rot.include_tailstock = false;
            rot.include_base_plate = false;
            rot.headstock_height = ParamLength::from_mm(40.0);
            rot.headstock_width = ParamLength::from_mm(40.0);
        }
        let mut rot_fwd = rot_rev.clone();
        if let FixtureKind::RotaryModule(rot) = &mut rot_fwd.kind {
            rot.jaw_orientation = RotaryJawOrientation::Forward;
        }
        let mut rot_3jaw = rot_rev.clone();
        if let FixtureKind::RotaryModule(rot) = &mut rot_3jaw.kind {
            rot.chuck_kind = RotaryChuckKind::ThreeJaw;
        }
        setup.fixtures = vec![rot_rev, rot_fwd, rot_3jaw];
        let cmp =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        // Reverse 4-jaw extends to chuck_r (25) + jaw_radial_step (6) = 31 mm, Forward stays at 25 mm
        assert!(
            cmp[0].aabb_wcs.max.z > cmp[1].aabb_wcs.max.z + 4.0,
            "Reverse jaw max Z ({:.2}) should exceed Forward jaw max Z ({:.2})",
            cmp[0].aabb_wcs.max.z,
            cmp[1].aabb_wcs.max.z
        );
        assert!(
            cmp[0].mesh_wcs.len() > cmp[2].mesh_wcs.len(),
            "4-jaw chuck ({} tris) should have more triangles than 3-jaw chuck ({} tris)",
            cmp[0].mesh_wcs.len(),
            cmp[2].mesh_wcs.len()
        );

        // 4. Rule 6 FixtureCollision & auto_avoid_fixtures_on_rapids on Carvera Air 4th-Axis + tailstock
        let rot_full = FixtureBody::default_rotary_module(
            "rot_air",
            "Carvera Air 4th-Axis",
            RotaryFixturePreset::CarveraAir4thAxis,
        );

        setup.fixtures = vec![rot_full];
        let fixtures =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        let tool = Tool {
            id: ToolId("t_3mm".to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "3.175mm Flat Endmill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::AirBlast,
            stickout_length_mm: 24.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm: 3.175,
                flute_length_mm: 12.0,
                overall_length_mm: 40.0,
                shank_diameter_mm: 3.175,
                flutes: 1,
            },
            presets: Vec::new(),
        };
        let profile = ToolAssemblyProfile::from_tool(&tool);
        let make_cut = |start: DVec3, end: DVec3| ToolpathSegment3D {
            start_wcs: start,
            end_wcs: end,
            motion: SegmentMotion3D::Linear {
                feed_mm_min: 600.0,
                role: MotionRole::Cut,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        };
        // Chuck face sits at X = -50 (jaws reach X = -36), headstock X in [-132, -70],
        // tailstock cone/housing X in [+50, +110]; open stock center X in [-25, +35], Z = 25 is clear.
        let segs = vec![
            (
                0usize,
                0usize,
                make_cut(
                    DVec3::new(-60.0, -10.0, 10.0),
                    DVec3::new(-60.0, 10.0, 10.0),
                ), // Hits chuck body
            ),
            (
                1,
                0,
                make_cut(DVec3::new(80.0, -10.0, 10.0), DVec3::new(80.0, 10.0, 10.0)), // Hits tailstock
            ),
            (
                2,
                0,
                make_cut(DVec3::new(-10.0, 0.0, 20.0), DVec3::new(20.0, 0.0, 20.0)), // Open machining zone -> clear
            ),
        ];
        let hits = check_segments_fixture_collisions_par(&segs, &[profile], &fixtures, false);
        let hit_indices: Vec<usize> = hits.iter().map(|(i, _)| *i).collect();
        assert_eq!(hit_indices, vec![0, 1]);

        // Rapid routing lifts G0 move crossing headstock (Y in [-41, +41]) cleanly above headstock top!
        let head_top_z = fixtures[0].aabb_wcs.max.z;
        let mut tb = ToolpathBuilder::new("op_rotary_rapid");
        tb.rapid_to(DVec3::new(-100.0, -60.0, 10.0));
        tb.rapid_to(DVec3::new(-100.0, 60.0, 10.0));
        let mut tp = tb.finish();
        let summary =
            route_toolpath_around_fixtures(&mut tp, &tool, &resolved, &fixtures, true, None);
        assert!(summary.rapid_lifts_inserted >= 1);
        assert!(summary.max_lifted_z_wcs > head_top_z);
        let routed_items: Vec<(usize, usize, ToolpathSegment3D)> = tp
            .segments_wcs
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, s)| (i, 0, s))
            .collect();
        let post_hits =
            check_segments_fixture_collisions_par(&routed_items, &[profile], &fixtures, false);
        assert!(
            post_hits.is_empty(),
            "expected zero post-routing rotary fixture hits, got {post_hits:?}"
        );
    }

    #[test]
    fn phase34_rotary_module_auto_opening_jaws_sync_and_axial_toolpath_guard() {
        use crate::{
            AxisAnchor, HeightReference, RotaryAxisKind, RotaryDriveMode,
            params::RotaryAxialBoundaryConfig,
            rotary::{RotaryWindowInput, resolve_rotary_window, rotary_chuck_guard_u},
            stock::FixedBoxAxisAlign,
            surface3d::SurfaceMesh3D,
        };

        // Replicate CrankShaft3 geometry: 55 x 36 x 36 model inside 80 x 40 x 40 stock
        // centered in Y/Z with 12.5 mm -X stub -> stock X in [-12.5, +67.5], Y/Z in [-20, +20].
        let mut doc = CadDocument::empty();
        let mut verts = Vec::with_capacity(8);
        for x in [0.0, 55.0] {
            for y in [-18.0, 18.0] {
                for z in [-18.0, 18.0] {
                    verts.push(DVec3::new(x, y, z));
                }
            }
        }
        let model_aabb =
            chip_math::Aabb3::new(DVec3::new(0.0, -18.0, -18.0), DVec3::new(55.0, 18.0, 18.0));
        doc.aabb_mm = model_aabb;
        doc.meshes.push(chip_cad::TriangleMeshBody {
            id: chip_cad::BodyId(0),
            name: "crankshaft_proxy".to_string(),
            format: chip_cad::MeshFormat::StlBinary,
            detected_unit: Some(chip_cad::MeshUnitKind::Millimeter),
            applied_unit: chip_cad::MeshUnitKind::Millimeter,
            vertices_mm: verts,
            triangles: Vec::new(),
            aabb_mm: model_aabb,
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

        let mut setup = Setup::new("s_crank", "Crankshaft Rotary", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Min,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            },
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(40.0),
            xy_align: FixedBoxXyAlign::PerAxis {
                x: FixedBoxAxisAlign::OffsetFromMin {
                    offset: ParamLength::from_mm(12.5),
                },
                y: FixedBoxAxisAlign::Center,
            },
            z_align: FixedBoxZAlign::CenterZ,
        };
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.chuck_end_positive = false;
        setup.rotary.chuck_diameter = ParamLength::from_mm(65.0);
        setup.rotary.chuck_length = ParamLength::from_mm(25.0);

        let rot_fix = FixtureBody::default_rotary_module(
            "rot_air",
            "Carvera Air 4th-Axis",
            RotaryFixturePreset::CarveraAir4thAxis,
        );
        setup.fixtures = vec![rot_fix];

        // 1. Bidirectional sync: fixture -> setup.rotary, then setup.rotary -> fixture
        assert!(setup.sync_rotary_from_fixture(0));
        assert!(approx_eq(setup.rotary.chuck_diameter.value_mm, 50.0, 1e-6));
        assert!(approx_eq(setup.rotary.chuck_length.value_mm, 20.0, 1e-6));

        setup.rotary.center_offset_wcs = [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)];
        assert!(!setup.sync_rotary_fixtures_from_rotary());
        setup.rotary.chuck_diameter = ParamLength::from_mm(52.0);
        assert!(setup.sync_rotary_fixtures_from_rotary());
        if let FixtureKind::RotaryModule(spec) = &mut setup.fixtures[0].kind {
            assert!(approx_eq(spec.chuck_diameter.value_mm, 52.0, 1e-6));
            spec.chuck_diameter = ParamLength::from_mm(50.0);
        }
        assert!(setup.sync_rotary_from_fixture(0));

        // 2. Placement & radial jaw auto-opening on 40x40x80 blank:
        //    stock_u_min = -12.5, stock_grip_depth = 10.0 -> jaw_tip_u = -2.5 (clear of part at X=0!),
        //    chuck_face_u = -16.5, tailstock_tip_u = +67.5, r_grip = 20.1 mm (zero interpenetration!).
        let resolved = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();
        let placement = match &setup.fixtures[0].kind {
            FixtureKind::RotaryModule(spec) => spec.resolve_placement(&resolved.stock),
            _ => panic!("expected RotaryModule"),
        };
        assert!(approx_eq(placement.jaw_tip_u_mm, -2.5, 1e-6));
        assert!(approx_eq(placement.chuck_face_u_mm, -16.5, 1e-6));
        assert_eq!(placement.tailstock_tip_u_mm, Some(67.5));
        assert!(approx_eq(placement.required_grip_radius_mm, 20.0, 1e-6));
        assert!(placement.stock_radial_clearance_ok);

        let solids =
            resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter).unwrap();
        assert_eq!(solids.len(), 1);
        assert_watertight_outward_solid(&solids[0].mesh_wcs, "auto-opening 4-jaw rotary module");

        // Cast outward rays at X = -9.5 (inside jaw span [-16.5, -2.5]) along +Y, -Y, +Z, -Z:
        // every jaw's inner face must sit at exact r = 20.1 mm (outside the 20.0 mm stock surface!).
        for dir in [DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z] {
            let hit = solids[0]
                .mesh_wcs
                .raycast(DVec3::new(-9.5, 0.0, 0.0), dir, 100.0)
                .expect("outward ray inside jaw span should hit jaw inner gripping face");
            assert!(
                approx_eq(hit.t, 20.1, 1e-5),
                "jaw inner face along {dir:?} should be at r = 20.1 mm (zero stock interpenetration), got {:.4}",
                hit.t
            );
        }

        // Cast outward rays at X = 0.0 (start of crankshaft part): MUST miss jaws completely!
        for dir in [DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z] {
            let hit = solids[0]
                .mesh_wcs
                .raycast(DVec3::new(0.0, 0.0, 0.0), dir, 35.0);
            assert!(
                hit.is_none(),
                "jaws must not reach part start at X = 0.0 (got hit along {dir:?} at t = {:?})",
                hit.map(|h| h.t)
            );
        }

        // 3. Rotary toolpath axial guard enforces BOTH jaw_tip_u (-2.5) and tailstock_tip_u (+67.5)
        let rot = resolved.rotary.expect("rotary resolved");
        assert!(approx_eq(rot.chuck_u_max, -2.5, 1e-6));
        assert!(approx_eq(rot.chuck_u_min, -36.5, 1e-6));
        assert_eq!(rot.tailstock_tip_u_mm, Some(67.5));

        let tool_d = 3.175;
        let expected_chuck_guard = -2.5 + 0.5 * tool_d + 0.5;
        let expected_tail_guard = 67.5 - 0.5 * tool_d - 0.5;
        assert!(approx_eq(
            rotary_chuck_guard_u(&rot, tool_d),
            expected_chuck_guard,
            1e-6
        ));

        let mesh = SurfaceMesh3D::from_raw_triangles(&[[
            DVec3::new(0.0, -18.0, -18.0),
            DVec3::new(55.0, 18.0, 18.0),
            DVec3::new(55.0, -18.0, 18.0),
        ]]);
        let boundary = RotaryAxialBoundaryConfig {
            axial_boundary_mode: crate::RotaryAxialBoundaryMode::StockBounds,
            axial_containment: crate::ToolContainmentMode::ToolCenterOnBoundary,
            ..RotaryAxialBoundaryConfig::default()
        };
        let win = resolve_rotary_window(&RotaryWindowInput {
            rot: &rot,
            frame: &resolved.frame,
            doc: Some(&doc),
            base_mesh: &mesh,
            selections: &[],
            extracted_selection: None,
            boundary: &boundary,
            tool_diameter_mm: tool_d,
            top_height_ref: HeightReference::StockTop,
            top_offset_mm: 0.0,
            top_z_wcs: 20.0,
            bottom_z_wcs: 0.0,
            op_name: "Crankshaft Rotary",
        })
        .unwrap();
        assert!(win.clamped_by_chuck);
        assert!(win.clamped_by_tailstock);
        assert!(approx_eq(win.u_start, expected_chuck_guard, 1e-6));
        assert!(approx_eq(win.u_end, expected_tail_guard, 1e-6));

        // Without RotaryModule fixture, legacy chuck_u_max == stock_u_min (-12.5) and tailstock == None
        setup.fixtures.clear();
        let resolved_no_fix = setup
            .resolve_immutable(&doc, DisplayUnit::Millimeter)
            .unwrap();
        let rot_legacy = resolved_no_fix.rotary.unwrap();
        assert!(approx_eq(rot_legacy.chuck_u_max, -12.5, 1e-6));
        assert_eq!(rot_legacy.tailstock_tip_u_mm, None);
    }
}
