#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Milestone 108 — Vise-to-Fixture-Plate Dowel Flip Wizard unit & full 3-setup E2E tests.

use std::collections::HashSet;

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    CamError, FixtureGridHoleKind, FixtureGridPattern, FixtureKind, FixturePlatePreset,
    PinWcsZDatum, SegmentMotion3D, Setup, StockConfig, WcsOriginMode, WorkOffsetSlot,
    grid_coord_to_xy_mm, hole_kind_at, resolve_setup_fixtures_parametric,
    validate_fixture_plate_slots,
};
use chip_fixtures::sample_two_sided_vise_part_stl_bytes;
use chip_math::{DVec2, DisplayUnit, ParamLength, approx_eq};
use chip_project::{
    AllSetupsSimRequest, CommandOutcome, FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount,
    ProjectCommand, ProjectDocument, ProjectSession, QueryContext, ToolpathCache,
    build_fixture_plate_workflow, extract_part_silhouette_2d, generate_project_blocking,
    is_valid_dowel_hole, mirror_grid_coord, simulate_all_setups, validate_project,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{CutterGeometry, default_starter_tool_library};

fn load_two_sided_part_cad() -> chip_cad::CadDocument {
    let stl_bytes = sample_two_sided_vise_part_stl_bytes();
    load_mesh_cad_document(
        "two_sided_plate_part.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .unwrap()
}

fn starter_plate_tools() -> Vec<chip_tools::Tool> {
    let starter = default_starter_tool_library();
    let mut tools = Vec::new();
    for t in starter.tools {
        if matches!(
            t.geometry,
            CutterGeometry::FlatEndmill { .. } | CutterGeometry::TwistDrill { .. }
        ) {
            tools.push(t);
        }
    }
    tools
}

fn make_rough_stock_setup1() -> Setup {
    let mut s1 = Setup::new("setup_1", "Setup 1 — Top Side", WorkOffsetSlot::G54);
    s1.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(4.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    s1
}

/// 1. Flip-invariance proof test across all 4 built-in presets × both flip axes × both pin counts.
#[test]
fn flip_invariance_matrix_across_all_four_presets_axes_and_pin_counts() {
    let cad_doc = load_two_sided_part_cad();
    let tools = starter_plate_tools();
    let setup1 = make_rough_stock_setup1();
    let resolved1_raw = setup1
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .unwrap();
    let part_sil = extract_part_silhouette_2d(&cad_doc, &setup1, &resolved1_raw, None).unwrap();
    let center_ref = DVec2::new(
        resolved1_raw.model_aabb_wcs.center().x,
        resolved1_raw.model_aabb_wcs.center().y,
    );

    let presets = [
        FixturePlatePreset::SmwMetric20mm,
        FixturePlatePreset::SmwCarveraAir20mm,
        FixturePlatePreset::SmwImperialHalfInch,
        FixturePlatePreset::SmwImperialOneInch,
        FixturePlatePreset::SmwMicro10mm,
    ];

    for preset in presets {
        for axis in FlipAxis::ALL {
            for pin_count in FlipJigPinCount::ALL {
                let mut cfg = FixturePlateWorkflowConfig::for_preset(preset);
                cfg.flip_axis = axis;
                cfg.pin_count = pin_count;
                // Keep micro 10 mm plate compact enough for the 64 × 44 mm test part
                if preset == FixturePlatePreset::SmwMicro10mm {
                    cfg.pin_clearance_from_part_mm = 3.0;
                    cfg.clamp_count = 2;
                }

                let plan = build_fixture_plate_workflow(
                    &cad_doc,
                    &setup1,
                    &[],
                    &tools,
                    DisplayUnit::Millimeter,
                    &cfg,
                )
                .unwrap_or_else(|e| {
                    panic!("preset={preset:?} axis={axis:?} pin_count={pin_count:?} failed: {e}")
                });

                assert_eq!(plan.pin_grid_coords.len(), pin_count.count());
                assert_eq!(plan.setup2_pin_grid_coords.len(), pin_count.count());

                // Exact N × grid_pitch spacing (rectangular >= 2 pitches; staggered odd rows >= 1 pitch)
                let n_pitches = (plan.pin_spacing_mm / plan.grid_pitch_mm).round();
                let min_n_pitches = if plan.hole_pattern.is_staggered() {
                    1.0
                } else {
                    2.0
                };
                assert!(
                    n_pitches >= min_n_pitches,
                    "preset={preset:?} axis={axis:?} pin_count={pin_count:?}: expected n_pitches >= {min_n_pitches}, got {n_pitches}"
                );
                assert!(
                    approx_eq(plan.pin_spacing_mm, n_pitches * plan.grid_pitch_mm, 1e-9),
                    "preset={preset:?}: pin_spacing={} is not integer multiple of pitch {}",
                    plan.pin_spacing_mm,
                    plan.grid_pitch_mm
                );

                // Every Setup 1 & mirrored Setup 2 pin lands on a valid ReamedDowel/Combined hole
                // and maps onto the exact same physical pin set under 180° flip!
                let s1_set: HashSet<_> = plan.pin_grid_coords.iter().copied().collect();
                let s2_set: HashSet<_> = plan.setup2_pin_grid_coords.iter().copied().collect();
                assert_eq!(
                    s1_set, s2_set,
                    "preset={preset:?} axis={axis:?} pin_count={pin_count:?}: mirrored pin set must equal Setup 1 pin set"
                );

                let pin_r = 0.5 * plan.pin_hole_diameter_mm;
                for (&c1, &c2) in plan
                    .pin_grid_coords
                    .iter()
                    .zip(plan.setup2_pin_grid_coords.iter())
                {
                    assert_eq!(c2, mirror_grid_coord(plan.hole_pattern, axis, c1));
                    assert!(
                        is_valid_dowel_hole(plan.hole_pattern, c1),
                        "Setup 1 pin {c1:?} invalid on {preset:?}"
                    );
                    assert!(
                        is_valid_dowel_hole(plan.hole_pattern, c2),
                        "Setup 2 pin {c2:?} invalid on {preset:?}"
                    );

                    // Zero silhouette intrusion with required clearance
                    let pt =
                        grid_coord_to_xy_mm(center_ref, plan.grid_pitch_mm, plan.hole_pattern, c1);
                    assert!(!part_sil.contains_point(pt));
                    assert!(
                        part_sil.min_distance_to_boundary(pt) - pin_r
                            >= cfg.pin_clearance_from_part_mm - 1e-5
                    );
                }

                // World-space Setup 1 <-> Setup 2 alignment residual < 1e-9 mm
                assert!(
                    plan.max_flip_alignment_error_mm < 1e-9,
                    "preset={preset:?} axis={axis:?} pin_count={pin_count:?}: align_err={:.3e}",
                    plan.max_flip_alignment_error_mm
                );

                // Zero slot validation issues on BOTH Setup 1 and Setup 2 fixture plates
                for plate_fix in [
                    &plan.setup1_plate_fixture,
                    &plan.setup2_flip_setup.fixtures[0],
                ] {
                    if let FixtureKind::FixturePlate {
                        hole_pattern,
                        grid_pitch,
                        plate_width_x,
                        plate_depth_y,
                        threaded_hole_dia,
                        dowel_hole_dia,
                        pins,
                        clamps,
                        ..
                    } = &plate_fix.kind
                    {
                        let issues = validate_fixture_plate_slots(
                            grid_pitch.value_mm,
                            *hole_pattern,
                            plate_width_x.value_mm,
                            plate_depth_y.value_mm,
                            threaded_hole_dia.value_mm,
                            dowel_hole_dia.value_mm,
                            pins,
                            clamps,
                        );
                        assert!(
                            issues.is_empty(),
                            "preset={preset:?} axis={axis:?} pin_count={pin_count:?}: unexpected slot issues: {issues:?}"
                        );
                        assert!(pins[0].is_reference_datum);
                        assert_eq!(pins.iter().filter(|p| p.is_reference_datum).count(), 1);
                    } else {
                        panic!("expected FixturePlate");
                    }
                }
            }
        }
    }

    // Also verify StaggeredRowsAlternating (even rows threaded, odd rows reamed dowel) with
    // FourSymmetric across both X and Y flip axes!
    for axis in FlipAxis::ALL {
        let mut cfg = FixturePlateWorkflowConfig::for_preset(FixturePlatePreset::SmwCarveraAir20mm);
        cfg.hole_pattern = Some(FixtureGridPattern::StaggeredRowsAlternating);
        cfg.flip_axis = axis;
        cfg.pin_count = FlipJigPinCount::FourSymmetric;
        cfg.clamp_count = 2;

        let plan = build_fixture_plate_workflow(
            &cad_doc,
            &setup1,
            &[],
            &tools,
            DisplayUnit::Millimeter,
            &cfg,
        )
        .unwrap_or_else(|e| panic!("StaggeredRowsAlternating axis={axis:?} failed: {e}"));

        assert_eq!(
            plan.hole_pattern,
            FixtureGridPattern::StaggeredRowsAlternating
        );
        assert_eq!(plan.pin_grid_coords.len(), 4);
        assert!(plan.max_flip_alignment_error_mm < 1e-9);
        let s1_set: HashSet<_> = plan.pin_grid_coords.iter().copied().collect();
        let s2_set: HashSet<_> = plan.setup2_pin_grid_coords.iter().copied().collect();
        assert_eq!(s1_set, s2_set);
        for (&c1, &c2) in plan
            .pin_grid_coords
            .iter()
            .zip(plan.setup2_pin_grid_coords.iter())
        {
            assert_eq!(c2, mirror_grid_coord(plan.hole_pattern, axis, c1));
            assert_eq!(
                hole_kind_at(plan.hole_pattern, c1),
                FixtureGridHoleKind::ReamedDowel
            );
            assert_eq!(
                hole_kind_at(plan.hole_pattern, c2),
                FixtureGridHoleKind::ReamedDowel
            );
        }
        for &cl in &plan.clamp_grid_coords {
            assert_eq!(
                hole_kind_at(plan.hole_pattern, cl),
                FixtureGridHoleKind::Threaded
            );
        }
    }
}

/// 2. Clamp placement test: valid threaded/combined holes, zero pin collision, clear of silhouette,
///    and inward orientation across 2-clamp & 4-clamp configurations.
#[test]
fn clamp_placement_uses_valid_threaded_holes_avoids_pins_and_clears_part_silhouette() {
    let cad_doc = load_two_sided_part_cad();
    let tools = starter_plate_tools();
    let setup1 = make_rough_stock_setup1();

    for preset in [
        FixturePlatePreset::SmwMetric20mm,
        FixturePlatePreset::SmwCarveraAir20mm,
        FixturePlatePreset::SmwImperialHalfInch,
        FixturePlatePreset::SmwImperialOneInch,
    ] {
        for clamp_count in [2u8, 4u8] {
            for axis in FlipAxis::ALL {
                for pin_count in FlipJigPinCount::ALL {
                    let mut cfg = FixturePlateWorkflowConfig::for_preset(preset);
                    cfg.flip_axis = axis;
                    cfg.pin_count = pin_count;
                    cfg.clamp_count = clamp_count;

                    let plan = build_fixture_plate_workflow(
                        &cad_doc,
                        &setup1,
                        &[],
                        &tools,
                        DisplayUnit::Millimeter,
                        &cfg,
                    )
                    .unwrap_or_else(|e| {
                        panic!(
                            "preset={preset:?} clamps={clamp_count} axis={axis:?} pins={pin_count:?}: {e}"
                        )
                    });

                    assert_eq!(plan.clamp_grid_coords.len(), usize::from(clamp_count));
                    assert_eq!(
                        plan.setup2_clamp_grid_coords.len(),
                        usize::from(clamp_count)
                    );
                    assert!(
                        plan.min_clamp_part_clearance_mm >= 5.0,
                        "preset={preset:?} clamps={clamp_count}: min clamp clearance {:.2} mm < 5.0 mm",
                        plan.min_clamp_part_clearance_mm
                    );

                    let pin_set: HashSet<_> = plan.pin_grid_coords.iter().copied().collect();
                    let mut seen_clamps = HashSet::new();
                    for (&c1, &c2) in plan
                        .clamp_grid_coords
                        .iter()
                        .zip(plan.setup2_clamp_grid_coords.iter())
                    {
                        assert!(seen_clamps.insert(c1), "duplicate clamp grid slot {c1:?}");
                        assert!(
                            !pin_set.contains(&c1),
                            "clamp {c1:?} collides with pin slot"
                        );
                        assert_eq!(c2, mirror_grid_coord(plan.hole_pattern, axis, c1));
                        assert!(matches!(
                            hole_kind_at(plan.hole_pattern, c1),
                            FixtureGridHoleKind::Threaded
                                | FixtureGridHoleKind::CombinedThreadedAndDowel
                        ));
                        assert!(matches!(
                            hole_kind_at(plan.hole_pattern, c2),
                            FixtureGridHoleKind::Threaded
                                | FixtureGridHoleKind::CombinedThreadedAndDowel
                        ));
                    }

                    // Verify clamp yaw points inward toward plate center, AND for 2-clamp layouts
                    // clamps always sit on genuinely opposing ends or opposing sides (`u_0 · u_1 < -0.5`).
                    for plate_fix in [
                        &plan.setup1_plate_fixture,
                        &plan.setup2_flip_setup.fixtures[0],
                    ] {
                        if let FixtureKind::FixturePlate { clamps, .. } = &plate_fix.kind {
                            for cl in clamps {
                                let bolt_dir = grid_coord_to_xy_mm(
                                    DVec2::ZERO,
                                    plan.grid_pitch_mm,
                                    plan.hole_pattern,
                                    cl.bolt_grid,
                                );
                                let yaw_rad = cl.yaw_deg.to_radians();
                                let nose_dir = DVec2::new(yaw_rad.cos(), yaw_rad.sin());
                                assert!(
                                    nose_dir.dot(-bolt_dir) > 0.0,
                                    "clamp {} at {:?} yaw={:.1}° should point inward toward stock",
                                    cl.id,
                                    cl.bolt_grid,
                                    cl.yaw_deg
                                );
                            }
                            if clamp_count == 2 {
                                assert_eq!(clamps.len(), 2);
                                let u0 = DVec2::new(
                                    clamps[0].yaw_deg.to_radians().cos(),
                                    clamps[0].yaw_deg.to_radians().sin(),
                                );
                                let u1 = DVec2::new(
                                    clamps[1].yaw_deg.to_radians().cos(),
                                    clamps[1].yaw_deg.to_radians().sin(),
                                );
                                let dot = u0.dot(u1);
                                assert!(
                                    dot < -0.5,
                                    "preset={preset:?} axis={axis:?} pins={pin_count:?}: 2-clamp layout on '{}' must place clamps on opposite ends/sides (u0·u1 = {dot:.3}, yaws = [{:.1}°, {:.1}°], grids = [{:?}, {:?}])",
                                    plate_fix.name,
                                    clamps[0].yaw_deg,
                                    clamps[1].yaw_deg,
                                    clamps[0].bolt_grid,
                                    clamps[1].bolt_grid,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// 3. Input validation & missing-tool warning diagnostics.
#[test]
fn validates_bore_depth_clamp_count_plate_size_and_warns_when_pin_tool_missing() {
    let cad_doc = load_two_sided_part_cad();
    let tools = starter_plate_tools();
    let setup1 = make_rough_stock_setup1();

    // Bore depth < protrusion + 0.5 mm -> error
    let bad_bore = FixturePlateWorkflowConfig {
        pin_protrusion_mm: 6.0,
        pin_bore_depth_mm: 6.2,
        ..FixturePlateWorkflowConfig::default()
    };
    assert!(matches!(
        build_fixture_plate_workflow(&cad_doc, &setup1, &[], &tools, DisplayUnit::Millimeter, &bad_bore),
        Err(CamError::InvalidFixture { reason, .. }) if reason.contains("pin_bore_depth_mm")
    ));

    // Odd clamp count -> error
    let bad_clamps = FixturePlateWorkflowConfig {
        clamp_count: 3,
        ..FixturePlateWorkflowConfig::default()
    };
    assert!(matches!(
        build_fixture_plate_workflow(&cad_doc, &setup1, &[], &tools, DisplayUnit::Millimeter, &bad_clamps),
        Err(CamError::InvalidFixture { reason, .. }) if reason.contains("clamp_count")
    ));

    // Plate too small for part + pins -> descriptive error
    let tiny_plate = FixturePlateWorkflowConfig {
        plate_preset: FixturePlatePreset::Custom,
        plate_width_x_mm: Some(50.0),
        plate_depth_y_mm: Some(50.0),
        ..FixturePlateWorkflowConfig::default()
    };
    assert!(matches!(
        build_fixture_plate_workflow(&cad_doc, &setup1, &[], &tools, DisplayUnit::Millimeter, &tiny_plate),
        Err(CamError::InvalidFixture { reason, .. }) if reason.contains("too small")
    ));

    // Empty tool library -> succeeds gracefully with clear warning about missing pin/milling tools
    let plan_no_tools = build_fixture_plate_workflow(
        &cad_doc,
        &setup1,
        &[],
        &[],
        DisplayUnit::Millimeter,
        &FixturePlateWorkflowConfig::default(),
    )
    .unwrap();
    assert!(
        plan_no_tools
            .warnings
            .iter()
            .any(|w| w.contains("No compatible twist drill"))
    );
    assert!(
        plan_no_tools
            .warnings
            .iter()
            .any(|w| w.contains("No Flat Endmill"))
    );
}

/// 4. Full 3-setup end-to-end CAM + Tri-Dexel carryover simulation test:
///    Vise Prep (Setup 0) -> Fixture Plate Top-Side with probed-pin WCS + localized facing +
///    tabbed perimeter contour (Setup 1) -> 180° Flipped Plate with hat-removal facing (Setup 2).
#[test]
fn full_three_setup_e2e_cam_and_tridexel_carryover_simulation() {
    let cad_doc = load_two_sided_part_cad();
    let tools = starter_plate_tools();

    let mut proj = ProjectDocument::new("M108 Fixture Plate E2E");
    proj.display_units = DisplayUnit::Millimeter;
    proj.tools = tools.clone();
    proj.setups = vec![make_rough_stock_setup1()];

    let cfg = FixturePlateWorkflowConfig {
        plate_preset: FixturePlatePreset::SmwMetric20mm,
        flip_axis: FlipAxis::XAxis,
        pin_count: FlipJigPinCount::TwoOnAxis,
        pin_diameter_mm: 6.0,
        pin_protrusion_mm: 6.0,
        pin_bore_depth_mm: 8.0,
        pin_clearance_from_part_mm: 6.0,
        clamp_count: 2,
        include_vise_prep_setup: true,
        anchor_wcs_to_reference_pin: true,
        z_datum: PinWcsZDatum::PlateTop,
        emit_probe_datum_macro: true,
        include_localized_facing: true,
        include_perimeter_tabs: true,
        include_setup2_hat_facing: true,
        tab_count: 4,
        tab_width_mm: 6.0,
        tab_height_mm: 2.0,
        ..FixturePlateWorkflowConfig::default()
    };

    let _plan = build_fixture_plate_workflow(
        &cad_doc,
        &proj.setups[0],
        &proj.sketches,
        &proj.tools,
        DisplayUnit::Millimeter,
        &cfg,
    )
    .unwrap();

    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let report = match session
        .execute_with_context(
            ProjectCommand::ApplyFixturePlateWizard {
                setup_idx: 0,
                config: Box::new(cfg.clone()),
            },
            &ctx,
        )
        .unwrap()
    {
        CommandOutcome::FixturePlateWizardApplied { report, .. } => report,
        other => panic!("expected FixturePlateWizardApplied, got {other:?}"),
    };
    let mut proj = session.into_document();
    assert_eq!(report.vise_prep_setup_idx, Some(0));
    assert_eq!(report.setup1_idx, 1);
    assert_eq!(report.setup2_idx, 2);
    assert_eq!(proj.setups.len(), 3);
    assert_eq!(proj.setups[0].carryover_from_setup_id, None);
    assert_eq!(
        proj.setups[1].carryover_from_setup_id.as_deref(),
        Some(proj.setups[0].id.as_str())
    );
    assert_eq!(
        proj.setups[2].carryover_from_setup_id.as_deref(),
        Some(proj.setups[1].id.as_str())
    );
    assert!(matches!(
        proj.setups[1].wcs.origin,
        WcsOriginMode::FixtureDatumPin {
            z_datum: PinWcsZDatum::PlateTop,
            ..
        }
    ));
    assert!(matches!(
        proj.setups[2].wcs.origin,
        WcsOriginMode::FixtureDatumPin {
            z_datum: PinWcsZDatum::PlateTop,
            ..
        }
    ));

    // Deterministic schema_version = 3 TOML round-trip
    assert_eq!(proj.schema_version, 3);
    let toml_text = proj.to_toml_string().unwrap();
    let reparsed = ProjectDocument::from_toml_str(&toml_text).unwrap();
    assert_eq!(reparsed.schema_version, 3);
    assert_eq!(reparsed.to_toml_string().unwrap(), toml_text);

    // Project validation passes with 0 errors
    let val = validate_project(&proj, None, Some(&cad_doc));
    assert_eq!(
        val.error_count(),
        0,
        "M108 3-setup validation errors: {:#?}",
        val.diagnostics
    );

    // Generate all toolpaths across all 3 setups (4 operations total)
    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "M108 3-setup generation errors: {:#?}",
        batch.errors
    );
    assert_eq!(batch.generated.len(), 4);

    // Explicitly verify Setup 1 WCS alignment: localized Facing covers part center in
    // FixtureDatumPin WCS AND avoids all fixture-plate pins & clamps!
    let resolved_s1 = proj.setups[1]
        .resolve_with_sketches(&cad_doc, &proj.sketches, DisplayUnit::Millimeter)
        .unwrap();
    let s1_fixtures =
        resolve_setup_fixtures_parametric(&proj.setups[1], &resolved_s1, DisplayUnit::Millimeter)
            .unwrap();
    let plate1_fp = &s1_fixtures[0].footprint_2d;

    let (_, face_tp) = cache
        .get_for_operation(&proj, 1, 0, 1)
        .expect("Setup 1 localized facing toolpath cached");
    let mut face_min_x = f64::INFINITY;
    let mut face_max_x = f64::NEG_INFINITY;
    let mut face_min_y = f64::INFINITY;
    let mut face_max_y = f64::NEG_INFINITY;
    for seg in &face_tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        for pt in [seg.start_wcs, seg.end_wcs] {
            let xy = DVec2::new(pt.x, pt.y);
            face_min_x = face_min_x.min(xy.x);
            face_max_x = face_max_x.max(xy.x);
            face_min_y = face_min_y.min(xy.y);
            face_max_y = face_max_y.max(xy.y);
            assert!(
                !plate1_fp.contains_point(xy),
                "localized facing cut point {xy:?} intruded into fixture-plate pin/clamp footprint"
            );
        }
    }
    let part_ctr_s1 = resolved_s1.model_aabb_wcs.center();
    assert!(
        face_min_x < part_ctr_s1.x
            && face_max_x > part_ctr_s1.x
            && face_min_y < part_ctr_s1.y
            && face_max_y > part_ctr_s1.y,
        "localized facing window [{face_min_x:.1}..{face_max_x:.1}] × [{face_min_y:.1}..{face_max_y:.1}] did not cover Setup 1 part center ({:.1}, {:.1}) under FixtureDatumPin WCS!",
        part_ctr_s1.x,
        part_ctr_s1.y
    );

    // Verify Setup 1 perimeter Contour2D emitted 4 holding tab markers
    let (_, contour_tp) = cache
        .get_for_operation(&proj, 1, 1, 1)
        .expect("Setup 1 tabbed perimeter contour toolpath cached");
    assert_eq!(contour_tp.tab_markers_wcs.len(), 4);

    // Run full 3-setup Tri-Dexel carryover simulation
    let sims = simulate_all_setups(&AllSetupsSimRequest {
        project: &proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: Default::default(),
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 3);

    for (idx, sim) in sims.iter().enumerate() {
        let counts = sim.diagnostic_counts();
        assert_eq!(
            counts.fixture_collision, 0,
            "Setup {idx} had FixtureCollision(s): {:#?}",
            sim.diagnostics
        );
        assert_eq!(
            counts.rapid_into_stock, 0,
            "Setup {idx} had RapidIntoStock crash(es): {:#?}",
            sim.diagnostics
        );
        assert!(
            counts.passed(),
            "Setup {idx} had critical simulation error(s): {:#?}",
            sim.diagnostics
        );
    }

    // Setup 1: localized facing faced top down to ModelTop, AND holding tabs remain intact!
    let s1_final_stock = &sims[1].final_stock;
    let part_top_z_s1 = resolved_s1.model_aabb_wcs.max.z;
    let part_bot_z_s1 = resolved_s1.model_aabb_wcs.min.z;
    let sampled_top_s1 = s1_final_stock
        .sample_stock_z(part_ctr_s1.x, part_ctr_s1.y)
        .expect("stock present at Setup 1 part center");
    assert!(
        (sampled_top_s1 - part_top_z_s1).abs() <= 0.25,
        "expected Setup 1 localized facing to machine part top to {part_top_z_s1:.2} mm, got {sampled_top_s1:.2} mm"
    );

    let mut intact_tabs = 0usize;
    for tab in &contour_tp.tab_markers_wcs {
        if let Some(z_at_tab) = s1_final_stock.sample_stock_z(tab.center_wcs.x, tab.center_wcs.y)
            && z_at_tab >= part_bot_z_s1 + cfg.tab_height_mm - 0.35
        {
            intact_tabs += 1;
        }
    }
    assert_eq!(
        intact_tabs, 4,
        "expected all 4 holding tabs to remain intact above ModelBottom + tab_height in Setup 1 Tri-Dexel stock"
    );

    // Setup 2: Tri-Dexel carryover wired from Setup 1, and bottom-side hat removed cleanly!
    assert_eq!(
        sims[2].carried_over_from_setup.as_deref(),
        Some(proj.setups[1].name.as_str())
    );
    let s2_t0_vol = sims[2].reconstruct_stock_at_time(0.0).compute_volume_mm3();
    assert!(
        (s2_t0_vol - sims[1].remaining_stock_volume_mm3).abs() < 2.0,
        "Setup 2 carryover initial vol ({s2_t0_vol:.1}) != Setup 1 remaining vol ({:.1})",
        sims[1].remaining_stock_volume_mm3
    );
    assert!(
        sims[2].remaining_stock_volume_mm3 < s2_t0_vol - 500.0,
        "Setup 2 hat-removal facing did not remove significant stock volume"
    );

    let resolved_s2 = proj.setups[2]
        .resolve_with_sketches(&cad_doc, &proj.sketches, DisplayUnit::Millimeter)
        .unwrap();
    let s2_final_stock = &sims[2].final_stock;
    let part_ctr_s2 = resolved_s2.model_aabb_wcs.center();
    let sampled_top_s2 = s2_final_stock
        .sample_stock_z(part_ctr_s2.x, part_ctr_s2.y)
        .expect("stock present at Setup 2 part center");
    assert!(
        (sampled_top_s2 - resolved_s2.model_aabb_wcs.max.z).abs() <= 0.25,
        "expected Setup 2 hat removal to face part bottom cleanly to {:.2} mm, got {sampled_top_s2:.2} mm",
        resolved_s2.model_aabb_wcs.max.z
    );
}

/// 5. 2-setup workflow (`include_vise_prep_setup = false`, `anchor_wcs_to_reference_pin = false`,
///    4 pins + 4 clamps, `YAxis` flip) validates, generates, and simulates cleanly.
#[test]
fn two_setup_non_pinned_wcs_four_pin_four_clamp_workflow_e2e() {
    let cad_doc = load_two_sided_part_cad();
    let tools = starter_plate_tools();

    let mut proj = ProjectDocument::new("M108 4-Pin 4-Clamp Stock WCS");
    proj.tools = tools;
    proj.setups = vec![make_rough_stock_setup1()];

    let cfg = FixturePlateWorkflowConfig {
        plate_preset: FixturePlatePreset::SmwMetric20mm,
        flip_axis: FlipAxis::YAxis,
        pin_count: FlipJigPinCount::FourSymmetric,
        clamp_count: 4,
        include_vise_prep_setup: false,
        anchor_wcs_to_reference_pin: false,
        z_datum: PinWcsZDatum::StockTop,
        include_localized_facing: true,
        include_perimeter_tabs: true,
        include_setup2_hat_facing: true,
        ..FixturePlateWorkflowConfig::default()
    };

    let plan = build_fixture_plate_workflow(
        &cad_doc,
        &proj.setups[0],
        &proj.sketches,
        &proj.tools,
        DisplayUnit::Millimeter,
        &cfg,
    )
    .unwrap();
    assert!(plan.vise_prep_setup.is_none());
    assert_eq!(plan.pin_grid_coords.len(), 4);
    assert_eq!(plan.clamp_grid_coords.len(), 4);

    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let report = match session
        .execute_with_context(
            ProjectCommand::ApplyFixturePlateWizard {
                setup_idx: 0,
                config: Box::new(cfg.clone()),
            },
            &ctx,
        )
        .unwrap()
    {
        CommandOutcome::FixturePlateWizardApplied { report, .. } => report,
        other => panic!("expected FixturePlateWizardApplied, got {other:?}"),
    };
    let mut proj = session.into_document();
    assert_eq!(report.vise_prep_setup_idx, None);
    assert_eq!(report.setup1_idx, 0);
    assert_eq!(report.setup2_idx, 1);
    assert_eq!(proj.setups.len(), 2);

    // Pin 1 still populates probed_pin_datum summary with wcs_anchored_to_pin == false
    let res1 = proj.setups[0]
        .resolve_with_sketches(&cad_doc, &proj.sketches, DisplayUnit::Millimeter)
        .unwrap();
    let datum1 = res1
        .probed_pin_datum
        .as_ref()
        .expect("Pin 1 reference datum summary populated");
    assert!(!datum1.wcs_anchored_to_pin);
    assert_eq!(datum1.secondary_pins.len(), 3);

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert_eq!(
        val.error_count(),
        0,
        "validation errors: {:#?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(batch.is_ok(), "generation errors: {:#?}", batch.errors);

    let sims = simulate_all_setups(&AllSetupsSimRequest {
        project: &proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: Default::default(),
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 2);
    for (idx, sim) in sims.iter().enumerate() {
        assert!(
            !sim.has_critical_errors(),
            "2-setup non-pinned WCS Setup {idx} had critical errors: {:#?}",
            sim.diagnostics
        );
    }
}

/// 6. SMW Carvera Air 20 mm (`306 × 222 × 17.8 mm`, `StaggeredCombined`) 3-setup vise-to-plate
///    flip E2E test verifying zero fixture/clamp/pin collisions across Setup 0, Setup 1, and Setup 2.
#[test]
fn smw_carvera_air_staggered_three_setup_vise_to_plate_flip_e2e_zero_collisions() {
    let cad_doc = load_two_sided_part_cad();
    let tools = starter_plate_tools();

    let mut proj = ProjectDocument::new("SMW Carvera Air 20mm Staggered 3-Setup Flip");
    proj.tools = tools;
    proj.setups = vec![make_rough_stock_setup1()];

    let mut cfg = FixturePlateWorkflowConfig::for_preset(FixturePlatePreset::SmwCarveraAir20mm);
    cfg.flip_axis = FlipAxis::XAxis;
    cfg.pin_count = FlipJigPinCount::FourSymmetric;
    cfg.clamp_count = 2;
    cfg.include_vise_prep_setup = true;
    cfg.anchor_wcs_to_reference_pin = true;
    cfg.z_datum = PinWcsZDatum::PlateTop;
    cfg.include_localized_facing = true;
    cfg.include_perimeter_tabs = true;
    cfg.include_setup2_hat_facing = true;

    let plan = build_fixture_plate_workflow(
        &cad_doc,
        &proj.setups[0],
        &proj.sketches,
        &proj.tools,
        DisplayUnit::Millimeter,
        &cfg,
    )
    .expect("SMW Carvera Air staggered 3-setup workflow must plan cleanly");

    assert_eq!(plan.hole_pattern, FixtureGridPattern::StaggeredCombined);
    assert!(approx_eq(plan.grid_pitch_mm, 20.0, 1e-9));
    assert!(plan.max_flip_alignment_error_mm < 1e-9);
    assert!(plan.vise_prep_setup.is_some());
    assert_eq!(plan.pin_grid_coords.len(), 4);
    assert_eq!(plan.clamp_grid_coords.len(), 2);

    let mut session = ProjectSession::new(proj);
    let ctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let report = match session
        .execute_with_context(
            ProjectCommand::ApplyFixturePlateWizard {
                setup_idx: 0,
                config: Box::new(cfg.clone()),
            },
            &ctx,
        )
        .unwrap()
    {
        CommandOutcome::FixturePlateWizardApplied { report, .. } => report,
        other => panic!("expected FixturePlateWizardApplied, got {other:?}"),
    };
    let mut proj = session.into_document();
    assert_eq!(report.vise_prep_setup_idx, Some(0));
    assert_eq!(report.setup1_idx, 1);
    assert_eq!(report.setup2_idx, 2);
    assert_eq!(proj.setups.len(), 3);

    // Verify Carvera Air slab dimensions and staggered pattern persisted on both plate setups
    for setup_idx in [1usize, 2usize] {
        let FixtureKind::FixturePlate {
            preset,
            hole_pattern,
            plate_width_x,
            plate_depth_y,
            plate_thickness,
            ..
        } = &proj.setups[setup_idx].fixtures[0].kind
        else {
            panic!("expected FixturePlate on setup {setup_idx}");
        };
        assert_eq!(*preset, FixturePlatePreset::SmwCarveraAir20mm);
        assert_eq!(*hole_pattern, FixtureGridPattern::StaggeredCombined);
        assert!(approx_eq(plate_width_x.value_mm, 306.0, 1e-9));
        assert!(approx_eq(plate_depth_y.value_mm, 222.0, 1e-9));
        assert!(approx_eq(plate_thickness.value_mm, 17.8, 1e-9));
    }

    let val = validate_project(&proj, None, Some(&cad_doc));
    assert_eq!(
        val.error_count(),
        0,
        "Carvera Air 3-setup validation errors: {:#?}",
        val.diagnostics
    );

    let mut cache = ToolpathCache::new(32);
    let batch = generate_project_blocking(&mut proj, &cad_doc, &mut cache, 1);
    assert!(
        batch.is_ok(),
        "Carvera Air 3-setup generation errors: {:#?}",
        batch.errors
    );

    let sims = simulate_all_setups(&AllSetupsSimRequest {
        project: &proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: Default::default(),
        evaluate_surface_finish: false,
        cancel: None,
        progress: None,
    })
    .unwrap();
    assert_eq!(sims.len(), 3);
    for (idx, sim) in sims.iter().enumerate() {
        let counts = sim.diagnostic_counts();
        assert_eq!(
            counts.fixture_collision, 0,
            "Carvera Air Setup {idx} had FixtureCollision(s): {:#?}",
            sim.diagnostics
        );
        assert_eq!(
            counts.rapid_into_stock, 0,
            "Carvera Air Setup {idx} had RapidIntoStock crash(es): {:#?}",
            sim.diagnostics
        );
        assert!(
            counts.passed(),
            "Carvera Air Setup {idx} ({}) had critical errors: {:#?}",
            proj.setups[idx].name,
            sim.diagnostics
        );
    }
}
