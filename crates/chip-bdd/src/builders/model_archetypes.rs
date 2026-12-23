//! Deterministic procedural 3D model archetype generators driven by [`GenCtx`].
//!
//! Each archetype constructs a watertight STL mesh or exact ISO 10303-21 STEP solid using
//! canonical helpers from [`crate::builders::geometry`] and `chip_fixtures`, returning a parsed
//! [`CadDocument`], raw disk bytes, and structured [`ModelFeatures`] metadata so downstream
//! contextual builders and `Then` assertions auto-size from exact generated dimensions.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use chip_cad::{
    CadDocument, CadKernel, FaceId, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    load_mesh_cad_document,
};
use chip_cam::{ThreadFormKind, compute_thread_minor_diameter_mm};
use chip_fixtures::{
    sample_helical_flute_shaft_stl_bytes, sample_machined_plate_step,
    sample_multi_feature_bracket_step, sample_overhang_flange_step, sample_rotary_shaft_stl_bytes,
    tutorial_adaptive_pocket_step,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3};
use monstertruck_modeling::{Face, Point3, Shell, Solid, Vector3, Wire, builder};

use crate::{
    builders::geometry::{
        build_block_step_and_doc_named, build_box_crankshaft_stl, build_curved_dome_stl,
        build_eccentric_throw_crankshaft_stl, build_parametric_plate_step,
        build_pocketed_plate_step, build_rotary_shaft_stl, encode_binary_stl,
        encode_binary_stl_f32, push_box_tris, push_x_cylinder_tris, serialize_solid_step,
        serialize_solid_step_bytes,
    },
    context::{ModelArchetype, ModelFeatures, ModelFormat, ThroughHoleDescriptor},
    gen_ctx::GenCtx,
    registry::StepError,
};

/// Result of procedurally generating a [`ModelArchetype`] under a seeded [`GenCtx`].
#[derive(Debug)]
pub struct GeneratedArchetype {
    pub doc: CadDocument,
    pub bytes: Vec<u8>,
    pub features: ModelFeatures,
}

/// Generates a deterministic 3D model for `archetype` using `rng`, returning its parsed
/// [`CadDocument`], raw STL/STEP bytes, and exact [`ModelFeatures`] metadata.
pub fn build_model_archetype(
    rng: &mut GenCtx,
    archetype: ModelArchetype,
) -> Result<GeneratedArchetype, StepError> {
    match archetype {
        ModelArchetype::CircularDome => build_circular_dome(rng),
        ModelArchetype::HollowRing => build_hollow_ring(rng),
        ModelArchetype::ConcaveWaisted => build_concave_waisted(rng),
        ModelArchetype::OverhangingWall => build_overhanging_wall(rng),
        ModelArchetype::MachinedPlate => build_machined_plate(),
        ModelArchetype::LShapedRaisedBoss => build_l_shaped_raised_boss(rng),
        ModelArchetype::PocketedPlateWithIsland => build_pocketed_plate_with_island(),
        ModelArchetype::PrismaticBlock => build_prismatic_block(rng, false),
        ModelArchetype::PocketedPlate => build_pocketed_plate(rng),
        ModelArchetype::ThroughHolePlate => build_through_hole_plate(rng),
        ModelArchetype::DeepBorePlate => build_deep_bore_plate(rng),
        ModelArchetype::ThreadedBorePlate => build_threaded_bore_plate(rng),
        ModelArchetype::SteppedBossPlate => build_stepped_boss_plate(rng),
        ModelArchetype::CurvedDome => build_curved_dome(rng),
        ModelArchetype::BossedCurvedPlate => build_bossed_curved_plate(rng),
        ModelArchetype::OverhangingRoof => build_overhanging_roof(rng),
        ModelArchetype::SteppedShelfWall => build_stepped_shelf_wall(rng),
        ModelArchetype::OverhangingTFlange => build_overhanging_t_flange(rng, false),
        ModelArchetype::TallOverhangingTFlange => build_overhanging_t_flange(rng, true),
        ModelArchetype::OverhangingBridge => build_overhanging_bridge(rng),
        ModelArchetype::PrismaticBracket => build_prismatic_bracket(),
        ModelArchetype::OverhangFlange => build_overhang_flange(),
        ModelArchetype::SlopedOverhangingWall => build_sloped_overhanging_wall(rng),
        ModelArchetype::FilletedPocketPlate => build_filleted_pocket_plate(rng, false),
        ModelArchetype::DeepFilletedPocketPlate => build_filleted_pocket_plate(rng, true),
        ModelArchetype::RotaryShaft => build_sample_rotary_shaft(),
        ModelArchetype::HelicalFluteShaft => build_helical_flute_shaft(),
        ModelArchetype::LobedRotaryShaft => build_lobed_rotary_shaft(rng),
        ModelArchetype::RotarySquareBar => build_rotary_square_bar(rng),
        ModelArchetype::BoxCrankshaft => build_box_crankshaft(),
        ModelArchetype::EccentricCrankshaft => build_eccentric_crankshaft(),
        ModelArchetype::EccentricVoidShaft => build_eccentric_void_shaft(rng),
        ModelArchetype::UChannelBracket => build_u_channel_bracket(rng),
        ModelArchetype::StubbedRotaryFlatBar => build_stubbed_rotary_flat_bar(rng),
        ModelArchetype::SteppedSlopedDome => build_stepped_sloped_dome(rng),
        ModelArchetype::ClosedCavityMold => build_closed_cavity_mold(rng),
        ModelArchetype::DualBossPlate => build_dual_boss_plate(rng),
        ModelArchetype::TorusConeFilletHousing => build_torus_cone_fillet_housing(rng),
        ModelArchetype::CylindricalBoss => build_cylindrical_boss(rng),
    }
}

/// Generates a deterministic prismatic rectangular STEP block (`[0..lx] × [0..ly] × [0..lz]`),
/// optionally tall (`deep = true`) for holder-collision / deep-pocket scenarios.
pub fn build_prismatic_block(
    rng: &mut GenCtx,
    deep: bool,
) -> Result<GeneratedArchetype, StepError> {
    let lx = rng.f64_step("block_x_mm", 50.0, 70.0, 2.0);
    let ly = rng.f64_step("block_y_mm", 40.0, 56.0, 2.0);
    let lz = if deep {
        rng.f64_step("block_deep_z_mm", 22.0, 28.0, 2.0)
    } else {
        rng.f64_step("block_z_mm", 12.0, 18.0, 1.0)
    };
    let file_name = ModelArchetype::PrismaticBlock.default_file_name();
    let (step_text, doc) = build_block_step_and_doc_named(file_name, lx, ly, lz)?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::PrismaticBlock),
        file_name,
        ModelFormat::Step,
        DVec3::ZERO,
        DVec3::new(lx, ly, lz),
    );
    Ok(GeneratedArchetype {
        doc,
        bytes: step_text.into_bytes(),
        features,
    })
}

fn build_circular_dome(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let radius = rng.f64_step("dome_radius_mm", 16.0, 22.0, 1.0);
    let base_h = rng.f64_step("dome_base_h_mm", 5.0, 7.0, 1.0);
    let bytes = encode_circular_dome_boss_stl(radius, base_h);
    let file_name = ModelArchetype::CircularDome.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load circular dome STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::CircularDome),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-radius, -radius, 0.0),
        DVec3::new(radius, radius, base_h + radius),
    );
    features.outer_radius_mm = Some(radius);
    features.base_height_mm = Some(base_h);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_hollow_ring(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let r_outer = rng.f64_step("ring_r_outer_mm", 22.0, 26.0, 1.0);
    let r_inner = rng.f64_step("ring_r_inner_mm", 11.0, 13.0, 1.0);
    let height = rng.f64_step("ring_height_mm", 9.0, 12.0, 1.0);
    let bytes = encode_hollow_ring_stl(r_outer, r_inner, height);
    let file_name = ModelArchetype::HollowRing.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load hollow ring STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::HollowRing),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-r_outer, -r_outer, 0.0),
        DVec3::new(r_outer, r_outer, height),
    );
    features.outer_radius_mm = Some(r_outer);
    features.inner_hole_radius_mm = Some(r_inner);
    features.through_holes.push(ThroughHoleDescriptor {
        center_xy: DVec2::ZERO,
        radius_mm: r_inner,
    });

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_concave_waisted(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let half_x = rng.f64_step("wavy_half_x_mm", 25.0, 30.0, 1.0);
    let y_end = rng.f64_step("wavy_y_end_mm", 13.0, 16.0, 1.0);
    let bay_depth = rng.f64_step("wavy_bay_depth_mm", 6.5, 8.0, 0.5);
    let height = rng.f64_step("wavy_height_mm", 9.0, 11.0, 1.0);
    let bytes = encode_wavy_concave_bar_stl(half_x, y_end, bay_depth, height);
    let file_name = ModelArchetype::ConcaveWaisted.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load concave waisted STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::ConcaveWaisted),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-half_x, -y_end, 0.0),
        DVec3::new(half_x, y_end, height),
    );
    features.y_end_mm = Some(y_end);
    features.bay_depth_mm = Some(bay_depth);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_overhanging_wall(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let wall_len = rng.f64_step("u3d_wall_len_mm", 38.0, 44.0, 2.0);
    let prof_yz = [
        (0.0, 0.0),
        (18.0, 0.0),
        (18.0, 11.0),
        (20.0, 16.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let bytes = encode_extruded_yz_prism_stl(&prof_yz, 0.0, wall_len, (10.0, 10.0));
    let file_name = ModelArchetype::OverhangingWall.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load overhanging wall STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::OverhangingWall),
        file_name,
        ModelFormat::Stl,
        DVec3::ZERO,
        DVec3::new(wall_len, 20.0, 20.0),
    );
    features.overhang_z_mm = Some(11.0);
    features.overhang_reach_mm = Some(2.0);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_machined_plate() -> Result<GeneratedArchetype, StepError> {
    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build sample machined plate STEP: {e}")))?;
    let file_name = ModelArchetype::MachinedPlate.default_file_name();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load sample machined plate STEP: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::MachinedPlate),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_l_shaped_raised_boss(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let arm = rng.f64_step("l_arm_mm", 38.0, 44.0, 2.0);
    let deck_z = rng.f64_step("l_deck_z_mm", 9.0, 11.0, 1.0);
    let boss_h = rng.f64_step("l_boss_h_mm", 5.0, 7.0, 1.0);
    let boss_w = rng.f64_step("l_boss_w_mm", 10.0, 14.0, 2.0);
    let boss_top_z = deck_z + boss_h;
    let boss_c = 0.5 * arm;
    let boss_min = boss_c - 0.5 * boss_w;
    let boss_max = boss_c + 0.5 * boss_w;
    let full = 2.0 * arm;

    let mut tris = Vec::with_capacity(36);
    push_box_tris(&mut tris, 0.0, 0.0, 0.0, full, arm, deck_z);
    push_box_tris(&mut tris, 0.0, arm, 0.0, arm, full, deck_z);
    push_box_tris(
        &mut tris, boss_min, boss_min, deck_z, boss_max, boss_max, boss_top_z,
    );
    let bytes = encode_binary_stl(&tris);
    let file_name = ModelArchetype::LShapedRaisedBoss.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load L-shaped boss STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::LShapedRaisedBoss),
        file_name,
        ModelFormat::Stl,
        DVec3::ZERO,
        DVec3::new(full, full, boss_top_z),
    );
    features.l_arm_mm = Some(arm);
    features.deck_z_mm = Some(deck_z);
    features.boss_top_z_mm = Some(boss_top_z);
    features.boss_bounds_xy = Some((
        DVec2::new(boss_min, boss_min),
        DVec2::new(boss_max, boss_max),
    ));

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_pocketed_plate_with_island() -> Result<GeneratedArchetype, StepError> {
    let step = tutorial_adaptive_pocket_step()
        .map_err(|e| StepError::Execution(format!("build adaptive pocket STEP: {e}")))?;
    let file_name = ModelArchetype::PocketedPlateWithIsland.default_file_name();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load adaptive pocket STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::PocketedPlateWithIsland),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    let center = features.center_mm();
    features.island_center_xy = Some(DVec2::new(center.x, center.y));
    features.island_radius_mm = Some(8.0); // Ø16 mm circular island in tutorial_adaptive_pocket_step
    features.pocket_floor_z_mm = Some(10.0);

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_pocketed_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let lx = rng.f64_step("adaptive_plate_x_mm", 90.0, 110.0, 4.0);
    let ly = rng.f64_step("adaptive_plate_y_mm", 74.0, 92.0, 4.0);
    let lz = rng.f64_step("adaptive_plate_z_mm", 14.0, 20.0, 2.0);
    let pkt_margin = rng.f64_step("adaptive_pocket_margin_mm", 7.0, 10.0, 1.0);
    let pkt_depth = rng.f64_step("adaptive_pocket_depth_mm", 4.0, 6.0, 0.5);

    let file_name = ModelArchetype::PocketedPlate.default_file_name();
    let step = build_pocketed_plate_step(lx, ly, lz, pkt_margin, pkt_depth)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load pocketed plate STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::PocketedPlate),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.pocket_margin_mm = Some(pkt_margin);
    features.pocket_floor_z_mm = Some(lz - pkt_depth);
    features.pocket_bounds_xy = Some((
        DVec2::new(pkt_margin, pkt_margin),
        DVec2::new(lx - pkt_margin, ly - pkt_margin),
    ));

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_through_hole_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let lx = rng.f64_step("drill_lx_mm", 64.0, 84.0, 4.0);
    let ly = rng.f64_step("drill_ly_mm", 48.0, 64.0, 4.0);
    let lz = rng.f64_step("drill_lz_mm", 10.0, 18.0, 2.0);
    // Keep hole diameter in [5.0..6.0] mm so `larger-twist-drill` / `larger-flat-endmill` (10 mm)
    // is always strictly oversized when testing undersized-hole rejection.
    let hole_d = rng.f64_step("drill_dia_mm", 5.0, 6.0, 0.5);
    let r = 0.5 * hole_d;
    let holes = [(0.3 * lx, 0.5 * ly, r), (0.7 * lx, 0.5 * ly, r)];
    let file_name = ModelArchetype::ThroughHolePlate.default_file_name();
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &holes, &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load through-hole plate STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::ThroughHolePlate),
        file_name,
        ModelFormat::Step,
        DVec3::ZERO,
        DVec3::new(lx, ly, lz),
    );
    features.through_holes = holes
        .iter()
        .map(|&(cx, cy, hr)| ThroughHoleDescriptor {
            center_xy: DVec2::new(cx, cy),
            radius_mm: hr,
        })
        .collect();

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_deep_bore_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let tool_d = rng.f64_step("bore_tool_d_mm", 4.0, 6.0, 1.0);
    let hole_d = (tool_d * rng.f64_range("bore_dia_ratio", 1.48, 1.72) * 2.0).round() * 0.5;
    let lz = rng.f64_step("bore_depth_mm", 18.0, 26.0, 2.0);
    let lx = 50.0;
    let ly = 50.0;
    let file_name = ModelArchetype::DeepBorePlate.default_file_name();
    let step = build_parametric_plate_step(
        file_name,
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx, 0.5 * ly, 0.5 * hole_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load deep bore plate STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::DeepBorePlate),
        file_name,
        ModelFormat::Step,
        DVec3::ZERO,
        DVec3::new(lx, ly, lz),
    );
    features.through_holes.push(ThroughHoleDescriptor {
        center_xy: DVec2::new(0.5 * lx, 0.5 * ly),
        radius_mm: 0.5 * hole_d,
    });
    features.bore_tool_d_mm = Some(tool_d);

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_threaded_bore_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let &(major_d, pitch, _tool_d) = rng
        .pick(
            "thread_iso_spec",
            &[
                (8.0_f64, 1.25_f64, 4.8_f64),
                (10.0_f64, 1.5_f64, 6.0_f64),
                (12.0_f64, 1.75_f64, 7.2_f64),
            ],
        )
        .ok_or_else(|| StepError::Execution("pick ISO thread spec".to_string()))?;
    let minor_d =
        compute_thread_minor_diameter_mm(ThreadFormKind::InternalHole, major_d, pitch, 60.0);
    let lz = rng.f64_step("thread_plate_z_mm", 12.0, 18.0, 2.0);
    let lx = 56.0;
    let ly = 56.0;
    let file_name = ModelArchetype::ThreadedBorePlate.default_file_name();
    let step = build_parametric_plate_step(
        file_name,
        [lx, ly, lz],
        0.0,
        &[(0.5 * lx, 0.5 * ly, 0.5 * minor_d)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load threaded bore plate STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::ThreadedBorePlate),
        file_name,
        ModelFormat::Step,
        DVec3::ZERO,
        DVec3::new(lx, ly, lz),
    );
    features.through_holes.push(ThroughHoleDescriptor {
        center_xy: DVec2::new(0.5 * lx, 0.5 * ly),
        radius_mm: 0.5 * minor_d,
    });
    features.thread_spec_mm = Some((major_d, minor_d, pitch));

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_stepped_boss_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let base_x = rng.f64_step("chamf_base_x_mm", 64.0, 80.0, 4.0);
    let base_y = rng.f64_step("chamf_base_y_mm", 52.0, 68.0, 4.0);
    let base_h = rng.f64_step("chamf_base_h_mm", 6.0, 10.0, 2.0);
    let margin = rng.f64_step("chamf_margin_mm", 10.0, 14.0, 2.0);
    let boss_h = rng.f64_step("chamf_boss_h_mm", 6.0, 10.0, 1.0);
    let top_z = base_h + boss_h;

    let file_name = ModelArchetype::SteppedBossPlate.default_file_name();
    let step = build_stepped_boss_step_named(file_name, base_x, base_y, base_h, margin, boss_h)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load stepped boss plate STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::SteppedBossPlate),
        file_name,
        ModelFormat::Step,
        DVec3::ZERO,
        DVec3::new(base_x, base_y, top_z),
    );
    features.deck_z_mm = Some(base_h);
    features.boss_top_z_mm = Some(top_z);
    features.boss_bounds_xy = Some((
        DVec2::new(margin, margin),
        DVec2::new(base_x - margin, base_y - margin),
    ));

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_stepped_boss_step_named(
    file_name: &str,
    base_x: f64,
    base_y: f64,
    base_h: f64,
    margin: f64,
    boss_h: f64,
) -> Result<String, StepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(base_x, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(base_x, base_y, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, base_y, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();
    let base_face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("stepped base plane: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, base_h));
    let mut shell_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty base shell".to_string()))?;
    let mut step_wires = old_top.boundaries();

    let b0 = builder::vertex(Point3::new(margin, margin, base_h));
    let b1 = builder::vertex(Point3::new(base_x - margin, margin, base_h));
    let b2 = builder::vertex(Point3::new(base_x - margin, base_y - margin, base_h));
    let b3 = builder::vertex(Point3::new(margin, base_y - margin, base_h));
    let boss_wire: Wire = vec![
        builder::line(&b0, &b1),
        builder::line(&b1, &b2),
        builder::line(&b2, &b3),
        builder::line(&b3, &b0),
    ]
    .into();
    let boss_base = builder::try_attach_plane(vec![boss_wire])
        .map_err(|e| StepError::Execution(format!("boss base plane: {e}")))?;
    let boss_solid = builder::extrude(&boss_base, Vector3::new(0.0, 0.0, boss_h));
    let mut boss_faces: Vec<Face> = boss_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing boss shell".to_string()))?
        .into_iter()
        .collect();
    let boss_bottom = boss_faces.remove(0);
    let boss_footprint_wire = boss_bottom
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing boss footprint wire".to_string()))?;
    step_wires.push(boss_footprint_wire);

    let step_face = builder::try_attach_plane(step_wires)
        .map_err(|e| StepError::Execution(format!("stepped flange face: {e}")))?;
    shell_faces.push(step_face);
    shell_faces.extend(boss_faces);

    let shell: Shell = shell_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold stepped boss solid: {e}")))?;
    serialize_solid_step(solid, file_name)
}

fn build_curved_dome(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let lx = rng.f64_step("dome_x_mm", 44.0, 60.0, 4.0);
    let ly = rng.f64_step("dome_y_mm", 44.0, 60.0, 4.0);
    let base_h = rng.f64_step("dome_base_h_mm", 5.0, 8.0, 1.0);
    let amp = rng.f64_step("dome_amp_mm", 6.0, 10.0, 1.0);

    let bytes = build_curved_dome_stl(lx, ly, base_h, amp, 28);
    let file_name = ModelArchetype::CurvedDome.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load curved dome STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::CurvedDome),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.base_height_mm = Some(base_h);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_bossed_curved_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let lx = rng.f64_step("s1_part_x_mm", 60.0, 76.0, 4.0);
    let ly = rng.f64_step("s1_part_y_mm", 56.0, 72.0, 4.0);
    let base_h = rng.f64_step("s1_base_h_mm", 5.0, 8.0, 1.0);
    let boss_h = rng.f64_step("s1_boss_h_mm", 6.0, 9.0, 1.0);
    let boss_r = rng.f64_step("s1_boss_r_mm", 7.0, 10.0, 1.0);

    let bytes = build_bossed_plate_stl(lx, ly, base_h, boss_r, boss_h, 36);
    let file_name = ModelArchetype::BossedCurvedPlate.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load bossed plate STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::BossedCurvedPlate),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.base_height_mm = Some(base_h);
    features.boss_top_z_mm = Some(base_h + boss_h);
    features.island_radius_mm = Some(boss_r);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_overhanging_roof(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let base_half_x = rng.f64_step("s2_base_half_x_mm", 34.0, 42.0, 2.0);
    let roof_half_x = rng.f64_step("s2_roof_half_x_mm", 18.0, 24.0, 2.0);
    let overhang_wing = rng.f64_step("s2_overhang_wing_mm", 7.0, 10.0, 1.0);
    let stem_half_x = (roof_half_x - overhang_wing).max(6.0);
    let ly = rng.f64_step("s2_part_ly_mm", 28.0, 38.0, 2.0);
    let base_h = rng.f64_step("s2_base_h_mm", 4.0, 6.0, 1.0);
    let cavity_h = rng.f64_step("s2_cavity_h_mm", 7.0, 10.0, 1.0);
    let roof_t = rng.f64_step("s2_roof_t_mm", 4.0, 6.0, 1.0);

    let roof_bot_z = base_h + cavity_h;
    let roof_top_z = roof_bot_z + roof_t;
    let profile = [
        (-base_half_x, 0.0),
        (base_half_x, 0.0),
        (base_half_x, base_h),
        (stem_half_x, base_h),
        (stem_half_x, roof_bot_z),
        (roof_half_x, roof_bot_z),
        (roof_half_x, roof_top_z),
        (-roof_half_x, roof_top_z),
        (-roof_half_x, roof_bot_z),
        (-stem_half_x, roof_bot_z),
        (-stem_half_x, base_h),
        (-base_half_x, base_h),
    ];
    let file_name = ModelArchetype::OverhangingRoof.default_file_name();
    let step = build_extruded_xz_profile_step(&profile, ly, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load overhang roof STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::OverhangingRoof),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.overhang_roof_spec = Some([roof_half_x, stem_half_x, base_h, roof_bot_z, roof_top_z]);

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_stepped_shelf_wall(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let lx = rng.f64_step("s3_part_x_mm", 54.0, 72.0, 4.0);
    let ly = rng.f64_step("s3_part_y_mm", 32.0, 46.0, 2.0);
    let wall_w = rng.f64_step("s3_wall_w_mm", 12.0, 18.0, 2.0);
    let shelf_h = rng.f64_step("s3_shelf_h_mm", 8.0, 12.0, 2.0);
    let wall_extra = rng.f64_step("s3_wall_extra_h_mm", 12.0, 18.0, 2.0);
    let wall_h = shelf_h + wall_extra;

    let profile = [
        (0.0, 0.0),
        (lx, 0.0),
        (lx, shelf_h),
        (wall_w, shelf_h),
        (wall_w, wall_h),
        (0.0, wall_h),
    ];
    let file_name = ModelArchetype::SteppedShelfWall.default_file_name();
    let step = build_extruded_xz_profile_step(&profile, ly, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load stepped shelf wall STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::SteppedShelfWall),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.stepped_wall_spec = Some([wall_w, shelf_h, wall_h]);

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_bossed_plate_stl(
    lx: f64,
    ly: f64,
    base_h: f64,
    boss_r: f64,
    boss_h: f64,
    grid_n: usize,
) -> Vec<u8> {
    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let dx = lx / grid_n as f64;
    let dy = ly / grid_n as f64;
    let top_z = |x: f64, y: f64| -> f64 {
        let r = x.hypot(y);
        if r <= boss_r {
            let u = (r / boss_r).clamp(0.0, 1.0);
            base_h + boss_h * (0.75 + 0.25 * (1.0 - u * u))
        } else {
            base_h
        }
    };

    let mut tris: Vec<[[f32; 3]; 3]> = Vec::with_capacity(grid_n * grid_n * 2 + grid_n * 8 + 2);
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        for ix in 0..grid_n {
            let x0 = -half_x + ix as f64 * dx;
            let x1 = -half_x + (ix + 1) as f64 * dx;
            let p00 = [x0 as f32, y0 as f32, top_z(x0, y0) as f32];
            let p10 = [x1 as f32, y0 as f32, top_z(x1, y0) as f32];
            let p11 = [x1 as f32, y1 as f32, top_z(x1, y1) as f32];
            let p01 = [x0 as f32, y1 as f32, top_z(x0, y1) as f32];
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }
    let b00 = [-half_x as f32, -half_y as f32, 0.0];
    let b10 = [half_x as f32, -half_y as f32, 0.0];
    let b11 = [half_x as f32, half_y as f32, 0.0];
    let b01 = [-half_x as f32, half_y as f32, 0.0];
    tris.push([b00, b11, b10]);
    tris.push([b00, b01, b11]);
    for ix in 0..grid_n {
        let x0 = -half_x + ix as f64 * dx;
        let x1 = -half_x + (ix + 1) as f64 * dx;
        let f0 = [x0 as f32, -half_y as f32, 0.0];
        let f1 = [x1 as f32, -half_y as f32, 0.0];
        let f2 = [x1 as f32, -half_y as f32, top_z(x1, -half_y) as f32];
        let f3 = [x0 as f32, -half_y as f32, top_z(x0, -half_y) as f32];
        tris.push([f0, f2, f1]);
        tris.push([f0, f3, f2]);
        let k0 = [x0 as f32, half_y as f32, 0.0];
        let k1 = [x1 as f32, half_y as f32, 0.0];
        let k2 = [x1 as f32, half_y as f32, top_z(x1, half_y) as f32];
        let k3 = [x0 as f32, half_y as f32, top_z(x0, half_y) as f32];
        tris.push([k0, k1, k2]);
        tris.push([k0, k2, k3]);
    }
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = -half_y + (iy + 1) as f64 * dy;
        let l0 = [-half_x as f32, y0 as f32, 0.0];
        let l1 = [-half_x as f32, y1 as f32, 0.0];
        let l2 = [-half_x as f32, y1 as f32, top_z(-half_x, y1) as f32];
        let l3 = [-half_x as f32, y0 as f32, top_z(-half_x, y0) as f32];
        tris.push([l0, l1, l2]);
        tris.push([l0, l2, l3]);
        let r0 = [half_x as f32, y0 as f32, 0.0];
        let r1 = [half_x as f32, y1 as f32, 0.0];
        let r2 = [half_x as f32, y1 as f32, top_z(half_x, y1) as f32];
        let r3 = [half_x as f32, y0 as f32, top_z(half_x, y0) as f32];
        tris.push([r0, r2, r1]);
        tris.push([r0, r3, r2]);
    }
    encode_binary_stl_f32(&tris)
}

pub(crate) fn build_extruded_xz_profile_step(
    xz_pts: &[(f64, f64)],
    ly: f64,
    filename: &str,
) -> Result<String, StepError> {
    let verts: Vec<_> = xz_pts
        .iter()
        .map(|&(x, z)| builder::vertex(Point3::new(x, 0.0, z)))
        .collect();
    let mut edges = Vec::with_capacity(verts.len());
    for i in 0..verts.len() {
        edges.push(builder::line(&verts[i], &verts[(i + 1) % verts.len()]));
    }
    let profile_wire: Wire = edges.into();
    let front_face = builder::try_attach_plane(vec![profile_wire.inverse()])
        .map_err(|e| StepError::Execution(format!("attach extruded XZ profile plane: {e}")))?;
    let solid = builder::extrude(&front_face, Vector3::new(0.0, ly, 0.0));
    serialize_solid_step(solid, filename)
}

// ── Procedural STL Mesh Encoders ─────────────────────────────────────────────────────────────────

fn encode_circular_dome_boss_stl(radius_mm: f64, base_h: f64) -> Vec<u8> {
    let n_theta = 72usize;
    let n_phi = 18usize;
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let center_bot = DVec3::ZERO;
    for i in 0..n_theta {
        let a0 = TAU * (i as f64) / (n_theta as f64);
        let a1 = TAU * ((i + 1) as f64) / (n_theta as f64);
        let p0 = DVec3::new(radius_mm * a0.cos(), radius_mm * a0.sin(), 0.0);
        let p1 = DVec3::new(radius_mm * a1.cos(), radius_mm * a1.sin(), 0.0);
        tris.push([center_bot, p1, p0]);
        let q0 = DVec3::new(p0.x, p0.y, base_h);
        let q1 = DVec3::new(p1.x, p1.y, base_h);
        tris.push([p0, p1, q1]);
        tris.push([p0, q1, q0]);
    }
    for ip in 0..n_phi {
        let phi0 = FRAC_PI_2 * (ip as f64) / (n_phi as f64);
        let phi1 = FRAC_PI_2 * ((ip + 1) as f64) / (n_phi as f64);
        let r0 = radius_mm * phi0.cos();
        let z0 = base_h + radius_mm * phi0.sin();
        let r1 = radius_mm * phi1.cos();
        let z1 = base_h + radius_mm * phi1.sin();
        for it in 0..n_theta {
            let a0 = TAU * (it as f64) / (n_theta as f64);
            let a1 = TAU * ((it + 1) as f64) / (n_theta as f64);
            let p00 = DVec3::new(r0 * a0.cos(), r0 * a0.sin(), z0);
            let p10 = DVec3::new(r0 * a1.cos(), r0 * a1.sin(), z0);
            let p11 = DVec3::new(r1 * a1.cos(), r1 * a1.sin(), z1);
            let p01 = DVec3::new(r1 * a0.cos(), r1 * a0.sin(), z1);
            if ip + 1 == n_phi {
                let apex = DVec3::new(0.0, 0.0, base_h + radius_mm);
                tris.push([p00, p10, apex]);
            } else {
                tris.push([p00, p10, p11]);
                tris.push([p00, p11, p01]);
            }
        }
    }
    encode_binary_stl(&tris)
}

fn encode_hollow_ring_stl(r_outer: f64, r_inner: f64, height: f64) -> Vec<u8> {
    let segs = 48usize;
    let mut tris = Vec::with_capacity(segs * 8);
    for i in 0..segs {
        let a0 = (i as f64 / segs as f64) * TAU;
        let a1 = ((i + 1) as f64 / segs as f64) * TAU;
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let ob0 = DVec3::new(r_outer * c0, r_outer * s0, 0.0);
        let ob1 = DVec3::new(r_outer * c1, r_outer * s1, 0.0);
        let ot0 = DVec3::new(r_outer * c0, r_outer * s0, height);
        let ot1 = DVec3::new(r_outer * c1, r_outer * s1, height);
        let ib0 = DVec3::new(r_inner * c0, r_inner * s0, 0.0);
        let ib1 = DVec3::new(r_inner * c1, r_inner * s1, 0.0);
        let it0 = DVec3::new(r_inner * c0, r_inner * s0, height);
        let it1 = DVec3::new(r_inner * c1, r_inner * s1, height);
        tris.push([ob0, ob1, ot1]);
        tris.push([ob0, ot1, ot0]);
        tris.push([ib0, it1, ib1]);
        tris.push([ib0, it0, it1]);
        tris.push([it0, ot0, ot1]);
        tris.push([it0, ot1, it1]);
        tris.push([ib0, ob1, ob0]);
        tris.push([ib0, ib1, ob1]);
    }
    encode_binary_stl(&tris)
}

fn encode_wavy_concave_bar_stl(half_x: f64, y_end: f64, bay_depth: f64, height: f64) -> Vec<u8> {
    let steps = 40usize;
    let y_at = |x: f64| -> f64 {
        let u = (x / half_x).clamp(-1.0, 1.0);
        let c = (0.5 * PI * u).cos();
        (y_end - bay_depth * c * c).max(2.0)
    };
    let mut tris: Vec<[DVec3; 3]> = Vec::with_capacity(steps * 8 + 4);
    for i in 0..steps {
        let x0 = -half_x + (2.0 * half_x) * (i as f64 / steps as f64);
        let x1 = -half_x + (2.0 * half_x) * ((i + 1) as f64 / steps as f64);
        let y0 = y_at(x0);
        let y1 = y_at(x1);
        let b0n = DVec3::new(x0, -y0, 0.0);
        let b1n = DVec3::new(x1, -y1, 0.0);
        let b0p = DVec3::new(x0, y0, 0.0);
        let b1p = DVec3::new(x1, y1, 0.0);
        let t0n = DVec3::new(x0, -y0, height);
        let t1n = DVec3::new(x1, -y1, height);
        let t0p = DVec3::new(x0, y0, height);
        let t1p = DVec3::new(x1, y1, height);
        tris.push([t0n, t1n, t1p]);
        tris.push([t0n, t1p, t0p]);
        tris.push([b0n, b1p, b1n]);
        tris.push([b0n, b0p, b1p]);
        tris.push([b0n, b1n, t1n]);
        tris.push([b0n, t1n, t0n]);
        tris.push([b1p, b0p, t0p]);
        tris.push([b1p, t0p, t1p]);
    }
    let y_neg = y_at(-half_x);
    let nb0 = DVec3::new(-half_x, -y_neg, 0.0);
    let nb1 = DVec3::new(-half_x, y_neg, 0.0);
    let nt0 = DVec3::new(-half_x, -y_neg, height);
    let nt1 = DVec3::new(-half_x, y_neg, height);
    tris.push([nb0, nt0, nt1]);
    tris.push([nb0, nt1, nb1]);

    let y_pos = y_at(half_x);
    let pb0 = DVec3::new(half_x, -y_pos, 0.0);
    let pb1 = DVec3::new(half_x, y_pos, 0.0);
    let pt0 = DVec3::new(half_x, -y_pos, height);
    let pt1 = DVec3::new(half_x, y_pos, height);
    tris.push([pb0, pb1, pt1]);
    tris.push([pb0, pt1, pt0]);

    encode_binary_stl(&tris)
}

fn encode_extruded_yz_prism_stl(
    prof_yz: &[(f64, f64)],
    x0: f64,
    x1: f64,
    cap_yz: (f64, f64),
) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::with_capacity(prof_yz.len() * 4);
    let n = prof_yz.len();
    for i in 0..n {
        let (ya, za) = prof_yz[i];
        let (yb, zb) = prof_yz[(i + 1) % n];
        tris.push([
            DVec3::new(x0, ya, za),
            DVec3::new(x0, yb, zb),
            DVec3::new(x1, yb, zb),
        ]);
        tris.push([
            DVec3::new(x0, ya, za),
            DVec3::new(x1, yb, zb),
            DVec3::new(x1, ya, za),
        ]);
    }
    let c0 = DVec3::new(x0, cap_yz.0, cap_yz.1);
    let c1 = DVec3::new(x1, cap_yz.0, cap_yz.1);
    for i in 0..n {
        let (ya, za) = prof_yz[i];
        let (yb, zb) = prof_yz[(i + 1) % n];
        tris.push([c0, DVec3::new(x0, yb, zb), DVec3::new(x0, ya, za)]);
        tris.push([c1, DVec3::new(x1, ya, za), DVec3::new(x1, yb, zb)]);
    }
    encode_binary_stl(&tris)
}

fn build_overhanging_t_flange(
    rng: &mut GenCtx,
    tall: bool,
) -> Result<GeneratedArchetype, StepError> {
    let roof_top_z = if tall {
        rng.f64_step("holder_roof_top_z_mm", 21.0, 23.0, 0.5)
    } else {
        rng.f64_step("shank_roof_top_z_mm", 15.5, 17.5, 0.5)
    };
    let mut tris = Vec::new();
    push_box_tris(&mut tris, -22.0, -16.0, 0.0, 22.0, 16.0, 2.0);
    push_box_tris(&mut tris, -4.0, -4.0, 2.0, 4.0, 4.0, 10.0);
    push_box_tris(&mut tris, -12.0, -8.0, 10.0, 12.0, 8.0, roof_top_z);
    let bytes = encode_binary_stl(&tris);
    let archetype = if tall {
        ModelArchetype::TallOverhangingTFlange
    } else {
        ModelArchetype::OverhangingTFlange
    };
    let file_name = archetype.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load T-flange STL: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(archetype),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-22.0, -16.0, 0.0),
        DVec3::new(22.0, 16.0, roof_top_z),
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_overhanging_bridge(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let bridge_half_y = rng.f64_step("bridge_half_y_mm", 4.5, 5.5, 0.5);
    let mut tris = Vec::new();
    push_box_tris(&mut tris, -24.0, -18.0, 0.0, 24.0, 18.0, 4.0);
    push_box_tris(&mut tris, -24.0, -18.0, 4.0, -18.0, 18.0, 20.0);
    push_box_tris(&mut tris, 18.0, -18.0, 4.0, 24.0, 18.0, 20.0);
    push_box_tris(
        &mut tris,
        -18.0,
        -bridge_half_y,
        14.0,
        18.0,
        bridge_half_y,
        20.0,
    );
    let bytes = encode_binary_stl(&tris);
    let file_name = ModelArchetype::OverhangingBridge.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load bridge STL: {e}")))?;
    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::OverhangingBridge),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-24.0, -18.0, 0.0),
        DVec3::new(24.0, 18.0, 20.0),
    );
    features.bridge_half_y_mm = Some(bridge_half_y);
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_prismatic_bracket() -> Result<GeneratedArchetype, StepError> {
    let step = sample_multi_feature_bracket_step(false)
        .map_err(|e| StepError::Execution(format!("build prismatic bracket STEP: {e}")))?;
    let file_name = ModelArchetype::PrismaticBracket.default_file_name();
    let kernel = MonstertruckKernel;
    let doc = kernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load prismatic bracket STEP: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::PrismaticBracket),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_overhang_flange() -> Result<GeneratedArchetype, StepError> {
    let step = sample_overhang_flange_step()
        .map_err(|e| StepError::Execution(format!("build overhang flange STEP: {e}")))?;
    let file_name = ModelArchetype::OverhangFlange.default_file_name();
    let kernel = MonstertruckKernel;
    let doc = kernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load overhang flange STEP: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::OverhangFlange),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_sloped_overhanging_wall(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let len_x = rng.f64_step("lolli_wall_len_x_mm", 52.0, 64.0, 4.0);
    let prof_yz = [
        (0.0, 0.0),
        (14.0, 0.0),
        (14.0, 10.0),
        (20.0, 16.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let bytes = encode_extruded_yz_prism_stl(&prof_yz, 0.0, len_x, (7.0, 10.0));
    let file_name = ModelArchetype::SlopedOverhangingWall.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load overhang prism STL: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::SlopedOverhangingWall),
        file_name,
        ModelFormat::Stl,
        DVec3::ZERO,
        DVec3::new(len_x, 20.0, 20.0),
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_filleted_pocket_plate(
    rng: &mut GenCtx,
    deep: bool,
) -> Result<GeneratedArchetype, StepError> {
    let (archetype, fillet_r, pocket_depth) = if deep {
        (
            ModelArchetype::DeepFilletedPocketPlate,
            4.0,
            rng.f64_step("deep_pocket_depth_mm", 16.0, 22.0, 2.0),
        )
    } else {
        (
            ModelArchetype::FilletedPocketPlate,
            rng.f64_step("fillet_radius_mm", 1.8, 2.4, 0.2),
            rng.f64_step("pocket_depth_mm", 8.0, 12.0, 1.0),
        )
    };
    let file_name = archetype.default_file_name();
    let (doc, bytes, fillet_face_id) =
        build_filleted_l_plate_step_bytes(file_name, fillet_r, pocket_depth)?;
    let mut features = ModelFeatures::from_bounds(
        Some(archetype),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.fillet_radius_mm = Some(fillet_r);
    features.fillet_face_id = Some(fillet_face_id);
    features.pocket_depth_mm = Some(pocket_depth);
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_filleted_l_plate_step_bytes(
    file_name: &str,
    fillet_r_mm: f64,
    pocket_depth_mm: f64,
) -> Result<(CadDocument, Vec<u8>, FaceId), StepError> {
    let r = fillet_r_mm;
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(40.0, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(40.0, 20.0, 0.0));
    let p3 = builder::vertex(Point3::new(20.0 + r, 20.0, 0.0));
    let p4 = builder::vertex(Point3::new(20.0, 20.0 + r, 0.0));
    let p5 = builder::vertex(Point3::new(20.0, 40.0, 0.0));
    let p6 = builder::vertex(Point3::new(0.0, 40.0, 0.0));

    let arc_mid = Point3::new(
        20.0 + r * (1.0 - inv_sqrt2),
        20.0 + r * (1.0 - inv_sqrt2),
        0.0,
    );
    let fillet_arc = builder::circle_arc(&p3, &p4, arc_mid);
    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        fillet_arc,
        builder::line(&p4, &p5),
        builder::line(&p5, &p6),
        builder::line(&p6, &p0),
    ]
    .into();
    let bottom_face: Face = builder::try_attach_plane(vec![wire])
        .map_err(|e| StepError::Execution(format!("attach L-plate bottom face: {e}")))?;
    let solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, pocket_depth_mm));
    let step_bytes = serialize_solid_step_bytes(solid, file_name)?;
    let kernel = MonstertruckKernel;
    let doc = kernel
        .load_step_bytes(file_name, &step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load filleted L-plate STEP: {e}")))?;
    let fillet_face_id = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - fillet_r_mm).abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "filleted L-plate STEP missing concave R{fillet_r_mm:.2} cylinder face"
            ))
        })?
        .id;
    Ok((doc, step_bytes, fillet_face_id))
}

fn build_sample_rotary_shaft() -> Result<GeneratedArchetype, StepError> {
    let bytes = sample_rotary_shaft_stl_bytes();
    let file_name = ModelArchetype::RotaryShaft.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft STL: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::RotaryShaft),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_helical_flute_shaft() -> Result<GeneratedArchetype, StepError> {
    let bytes = sample_helical_flute_shaft_stl_bytes();
    let file_name = ModelArchetype::HelicalFluteShaft.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load helical flute shaft STL: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::HelicalFluteShaft),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_lobed_rotary_shaft(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let shaft_len = rng.f64_step("s6_shaft_len_mm", 70.0, 90.0, 5.0);
    let base_r = rng.f64_step("s6_shaft_base_r_mm", 9.0, 12.0, 1.0);
    let lobe_amp = rng.f64_step("s6_lobe_amp_mm", 2.0, 3.5, 0.5);
    let bytes = build_rotary_shaft_stl(shaft_len, base_r, lobe_amp, 24, 36);
    let file_name = ModelArchetype::LobedRotaryShaft.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load lobed rotary shaft STL: {e}")))?;
    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::LobedRotaryShaft),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.outer_radius_mm = Some(base_r + lobe_amp);
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_cylindrical_boss(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let shaft_len = rng.f64_step("p49_cyl_boss_len_mm", 44.0, 56.0, 4.0);
    let shoulder_r = rng.f64_step("p49_cyl_boss_shoulder_r_mm", 9.0, 11.0, 1.0);
    let boss_step = rng.f64_step("p49_cyl_boss_step_mm", 2.0, 3.5, 0.5);
    let boss_r = shoulder_r + boss_step;
    let half_l = 0.5 * shaft_len;
    let boss_half_l = 0.25 * shaft_len;
    let nx = 32usize;
    let nt = 36usize;
    let mut tris = Vec::new();
    let radius_at_x = |x: f64| -> f64 {
        let ax = x.abs();
        if ax <= boss_half_l {
            boss_r
        } else if ax <= boss_half_l + 4.0 {
            let t = (ax - boss_half_l) / 4.0;
            boss_r - boss_step * (3.0 * t * t - 2.0 * t * t * t)
        } else {
            shoulder_r
        }
    };
    let ring = |x: f64| -> Vec<DVec3> {
        let r = radius_at_x(x);
        (0..nt)
            .map(|k| {
                let th = std::f64::consts::TAU * (k as f64) / (nt as f64);
                DVec3::new(x, r * th.cos(), r * th.sin())
            })
            .collect()
    };
    let xs: Vec<f64> = (0..=nx)
        .map(|i| -half_l + shaft_len * (i as f64) / (nx as f64))
        .collect();
    let rings: Vec<Vec<DVec3>> = xs.iter().map(|&x| ring(x)).collect();
    for i in 0..nx {
        let r0 = &rings[i];
        let r1 = &rings[i + 1];
        for k in 0..nt {
            let kn = (k + 1) % nt;
            tris.push([r0[k], r1[k], r1[kn]]);
            tris.push([r0[k], r1[kn], r0[kn]]);
        }
    }
    let c0 = DVec3::new(-half_l, 0.0, 0.0);
    let c1 = DVec3::new(half_l, 0.0, 0.0);
    for k in 0..nt {
        let kn = (k + 1) % nt;
        tris.push([c0, rings[0][kn], rings[0][k]]);
        tris.push([c1, rings[nx][k], rings[nx][kn]]);
    }
    let bytes = encode_binary_stl(&tris);
    let file_name = ModelArchetype::CylindricalBoss.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load cylindrical boss STL: {e}")))?;
    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::CylindricalBoss),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.outer_radius_mm = Some(boss_r);
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_rotary_square_bar(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let bar_len = rng.f64_step("s7_bar_len_mm", 44.0, 56.0, 4.0);
    let bar_side = rng.f64_step("s7_bar_side_mm", 14.0, 18.0, 2.0);
    let file_name = ModelArchetype::RotarySquareBar.default_file_name();
    let step_text = build_parametric_plate_step(
        file_name,
        [bar_len, bar_side, bar_side],
        -0.5 * bar_side,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let kernel = MonstertruckKernel;
    let doc = kernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load rotary square bar STEP: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::RotarySquareBar),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_box_crankshaft() -> Result<GeneratedArchetype, StepError> {
    let bytes = build_box_crankshaft_stl();
    let file_name = ModelArchetype::BoxCrankshaft.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load box crankshaft STL: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::BoxCrankshaft),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_eccentric_crankshaft() -> Result<GeneratedArchetype, StepError> {
    let bytes = build_eccentric_throw_crankshaft_stl();
    let file_name = ModelArchetype::EccentricCrankshaft.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load eccentric crankshaft STL: {e}")))?;
    let features = ModelFeatures::from_bounds(
        Some(ModelArchetype::EccentricCrankshaft),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_eccentric_void_shaft(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let pin_y = rng.f64_step("ecc_pin_y_mm", 9.0, 11.0, 1.0);
    let mut ecc_tris = Vec::new();
    push_x_cylinder_tris(&mut ecc_tris, 8.0, 22.0, 0.0, 0.0, 8.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 22.0, 26.0, 0.5 * pin_y, 0.0, 11.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 26.0, 42.0, pin_y, 0.0, 5.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 42.0, 46.0, 0.5 * pin_y, 0.0, 11.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 46.0, 60.0, 0.0, 0.0, 8.0, 36);
    let bytes = chip_cad::encode_binary_stl("bdd_ecc_void", &ecc_tris);
    let file_name = ModelArchetype::EccentricVoidShaft.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load eccentric void shaft STL: {e}")))?;
    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::EccentricVoidShaft),
        file_name,
        ModelFormat::Stl,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.eccentric_pin_y_mm = Some(pin_y);
    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_u_channel_bracket(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let outer_half_x = rng.f64_step("uchan_outer_half_x_mm", 24.0, 30.0, 2.0);
    let wall_t = rng.f64_step("uchan_wall_t_mm", 6.0, 8.0, 1.0);
    let channel_half_x = (outer_half_x - wall_t).max(14.0);
    let ly = rng.f64_step("uchan_len_y_mm", 34.0, 44.0, 2.0);
    let floor_z = rng.f64_step("uchan_floor_z_mm", 5.0, 7.0, 1.0);
    let wall_h = rng.f64_step("uchan_wall_h_mm", 6.0, 8.0, 1.0);
    let total_z = floor_z + wall_h;

    let profile = [
        (-outer_half_x, 0.0),
        (outer_half_x, 0.0),
        (outer_half_x, total_z),
        (channel_half_x, total_z),
        (channel_half_x, floor_z),
        (-channel_half_x, floor_z),
        (-channel_half_x, total_z),
        (-outer_half_x, total_z),
    ];
    let file_name = ModelArchetype::UChannelBracket.default_file_name();
    let step = build_extruded_xz_profile_step(&profile, ly, file_name)?;
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load u-channel bracket STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::UChannelBracket),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.pocket_floor_z_mm = Some(floor_z);
    features.base_height_mm = Some(floor_z);
    features.pocket_depth_mm = Some(wall_h);
    features.u_channel_spec = Some([outer_half_x, channel_half_x, ly, floor_z, total_z]);

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}

fn build_stubbed_rotary_flat_bar(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let part_len_x = rng.f64_step("stub_part_len_mm", 44.0, 52.0, 2.0);
    let part_w_y = rng.f64_step("stub_part_w_mm", 18.0, 22.0, 2.0);
    let stub_len_x = rng.f64_step("stub_end_len_mm", 18.0, 22.0, 2.0);
    let cross_margin_y = rng.f64_step("stub_cross_margin_mm", 5.0, 7.0, 1.0);
    let top_cut_depth_z = rng.f64_step("stub_cut_depth_mm", 3.0, 5.0, 1.0);
    let stock_w_y = part_w_y + 2.0 * cross_margin_y;
    let part_h_z = (stock_w_y - 2.0 * top_cut_depth_z).max(12.0);

    let file_name = ModelArchetype::StubbedRotaryFlatBar.default_file_name();
    let step_text = build_parametric_plate_step(
        file_name,
        [part_len_x, part_w_y, part_h_z],
        -0.5 * part_h_z,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, &bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load stubbed rotary flat bar STEP: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::StubbedRotaryFlatBar),
        file_name,
        ModelFormat::Step,
        doc.aabb_mm.min,
        doc.aabb_mm.max,
    );
    features.rotary_stub_bar_spec = Some([
        part_len_x,
        part_w_y,
        part_h_z,
        stub_len_x,
        cross_margin_y,
        top_cut_depth_z,
    ]);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn build_stepped_sloped_dome(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let r_base = rng.f64_step("ssd_base_r_mm", 22.0, 26.0, 2.0);
    let r_mid = rng.f64_step("ssd_mid_r_mm", 14.0, 16.0, 1.0);
    let r_top = rng.f64_step("ssd_top_r_mm", 6.0, 7.5, 0.5);
    let shelf_h = rng.f64_step("ssd_shelf_h_mm", 3.5, 4.5, 0.5);
    let slope_h = rng.f64_step("ssd_slope_h_mm", 6.5, 7.5, 0.5);
    let total_h = shelf_h + slope_h;

    let bytes = encode_stepped_sloped_dome_stl(r_base, r_mid, r_top, shelf_h, slope_h);
    let file_name = ModelArchetype::SteppedSlopedDome.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load stepped sloped dome STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::SteppedSlopedDome),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-r_base, -r_base, 0.0),
        DVec3::new(r_base, r_base, total_h),
    );
    features.outer_radius_mm = Some(r_base);
    features.base_height_mm = Some(shelf_h);
    features.deck_z_mm = Some(shelf_h);
    features.stepped_dome_spec = Some([r_base, r_mid, r_top, shelf_h, slope_h]);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn encode_stepped_sloped_dome_stl(
    r_base: f64,
    r_mid: f64,
    r_top: f64,
    shelf_h: f64,
    slope_h: f64,
) -> Vec<u8> {
    let n_theta = 72usize;
    let n_slope_rings = 16usize;
    let total_h = shelf_h + slope_h;

    let mut profile: Vec<(f64, f64)> = Vec::with_capacity(3 + n_slope_rings);
    profile.push((r_base, 0.0));
    profile.push((r_base, shelf_h));
    profile.push((r_mid, shelf_h));
    for k in 1..=n_slope_rings {
        let phi = (k as f64 / n_slope_rings as f64) * FRAC_PI_2;
        let r = r_top + (r_mid - r_top) * phi.cos();
        let z = shelf_h + slope_h * phi.sin();
        profile.push((r, z));
    }

    let mut tris: Vec<[DVec3; 3]> = Vec::with_capacity(n_theta * (2 * (profile.len() - 1) + 2));

    let ring_pt = |r: f64, z: f64, idx: usize| -> DVec3 {
        let a = ((idx % n_theta) as f64 / n_theta as f64) * TAU;
        DVec3::new(r * a.cos(), r * a.sin(), z)
    };

    for pair in profile.windows(2) {
        let (r0, z0) = pair[0];
        let (r1, z1) = pair[1];
        for i in 0..n_theta {
            let p00 = ring_pt(r0, z0, i);
            let p10 = ring_pt(r0, z0, i + 1);
            let p11 = ring_pt(r1, z1, i + 1);
            let p01 = ring_pt(r1, z1, i);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    let bot_c = DVec3::ZERO;
    let top_c = DVec3::new(0.0, 0.0, total_h);
    for i in 0..n_theta {
        let b0 = ring_pt(r_base, 0.0, i);
        let b1 = ring_pt(r_base, 0.0, i + 1);
        tris.push([bot_c, b1, b0]);

        let t0 = ring_pt(r_top, total_h, i);
        let t1 = ring_pt(r_top, total_h, i + 1);
        tris.push([top_c, t0, t1]);
    }

    encode_binary_stl(&tris)
}

fn build_closed_cavity_mold(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let outer_hx = rng.f64_step("ccm_outer_hx_mm", 32.0, 36.0, 2.0);
    let outer_hy = rng.f64_step("ccm_outer_hy_mm", 22.0, 26.0, 2.0);
    let rim_w = rng.f64_step("ccm_rim_w_mm", 5.0, 6.0, 0.5);
    let div_hx = rng.f64_step("ccm_div_hx_mm", 2.5, 3.5, 0.5);
    let cav_depth = rng.f64_step("ccm_cav_depth_mm", 5.0, 6.5, 0.5);
    let floor_z = rng.f64_step("ccm_floor_z_mm", 4.0, 5.0, 1.0);
    let total_z = floor_z + cav_depth;
    let inner_hx = outer_hx - rim_w;
    let inner_hy = outer_hy - rim_w;

    let bytes = encode_closed_cavity_mold_stl(
        outer_hx, outer_hy, inner_hx, inner_hy, div_hx, floor_z, total_z,
    );
    let file_name = ModelArchetype::ClosedCavityMold.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load closed cavity mold STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::ClosedCavityMold),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-outer_hx, -outer_hy, 0.0),
        DVec3::new(outer_hx, outer_hy, total_z),
    );
    features.pocket_floor_z_mm = Some(floor_z);
    features.pocket_depth_mm = Some(cav_depth);
    features.closed_cavity_spec = Some([
        outer_hx, outer_hy, inner_hx, inner_hy, div_hx, floor_z, total_z,
    ]);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn encode_closed_cavity_mold_stl(
    outer_hx: f64,
    outer_hy: f64,
    inner_hx: f64,
    inner_hy: f64,
    div_hx: f64,
    floor_z: f64,
    total_z: f64,
) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::with_capacity(128);
    let push_quad =
        |tris: &mut Vec<[DVec3; 3]>, a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| {
            let va = DVec3::from_array(a);
            let vb = DVec3::from_array(b);
            let vc = DVec3::from_array(c);
            let vd = DVec3::from_array(d);
            tris.push([va, vb, vc]);
            tris.push([va, vc, vd]);
        };

    let xs = [-outer_hx, -inner_hx, -div_hx, div_hx, inner_hx, outer_hx];
    let ys = [-outer_hy, -inner_hy, inner_hy, outer_hy];

    // Top rim (+Z), two recessed cavity floors (+Z), and matched bottom face (-Z) with zero T-junctions
    for ix in 0..5 {
        let x0 = xs[ix];
        let x1 = xs[ix + 1];
        for iy in 0..3 {
            let y0 = ys[iy];
            let y1 = ys[iy + 1];
            let z_top = if iy == 1 && (ix == 1 || ix == 3) {
                floor_z
            } else {
                total_z
            };
            push_quad(
                &mut tris,
                [x0, y0, z_top],
                [x1, y0, z_top],
                [x1, y1, z_top],
                [x0, y1, z_top],
            );
            push_quad(
                &mut tris,
                [x0, y1, 0.0],
                [x1, y1, 0.0],
                [x1, y0, 0.0],
                [x0, y0, 0.0],
            );
        }
    }

    // Outer perimeter vertical walls matching the 5x3 grid stops
    for ix in 0..5 {
        let x0 = xs[ix];
        let x1 = xs[ix + 1];
        push_quad(
            &mut tris,
            [x0, -outer_hy, 0.0],
            [x1, -outer_hy, 0.0],
            [x1, -outer_hy, total_z],
            [x0, -outer_hy, total_z],
        );
        push_quad(
            &mut tris,
            [x1, outer_hy, 0.0],
            [x0, outer_hy, 0.0],
            [x0, outer_hy, total_z],
            [x1, outer_hy, total_z],
        );
    }
    for iy in 0..3 {
        let y0 = ys[iy];
        let y1 = ys[iy + 1];
        push_quad(
            &mut tris,
            [outer_hx, y0, 0.0],
            [outer_hx, y1, 0.0],
            [outer_hx, y1, total_z],
            [outer_hx, y0, total_z],
        );
        push_quad(
            &mut tris,
            [-outer_hx, y1, 0.0],
            [-outer_hx, y0, 0.0],
            [-outer_hx, y0, total_z],
            [-outer_hx, y1, total_z],
        );
    }

    // Inner cavity walls for left and right enclosed lobes (normals pointing inward into each cavity)
    for (x_lo, x_hi) in [(-inner_hx, -div_hx), (div_hx, inner_hx)] {
        let y_lo = -inner_hy;
        let y_hi = inner_hy;
        push_quad(
            &mut tris,
            [x_hi, y_lo, floor_z],
            [x_lo, y_lo, floor_z],
            [x_lo, y_lo, total_z],
            [x_hi, y_lo, total_z],
        );
        push_quad(
            &mut tris,
            [x_lo, y_hi, floor_z],
            [x_hi, y_hi, floor_z],
            [x_hi, y_hi, total_z],
            [x_lo, y_hi, total_z],
        );
        push_quad(
            &mut tris,
            [x_lo, y_lo, floor_z],
            [x_lo, y_hi, floor_z],
            [x_lo, y_hi, total_z],
            [x_lo, y_lo, total_z],
        );
        push_quad(
            &mut tris,
            [x_hi, y_hi, floor_z],
            [x_hi, y_lo, floor_z],
            [x_hi, y_lo, total_z],
            [x_hi, y_hi, total_z],
        );
    }

    encode_binary_stl(&tris)
}

fn build_dual_boss_plate(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let boss_hx = rng.f64_step("dbp_boss_hx_mm", 5.0, 7.0, 1.0);
    let boss_hy = rng.f64_step("dbp_boss_hy_mm", 5.0, 7.0, 1.0);
    // Keep boss center separation >= 34 mm (>> 2 * cluster_radius = 24 mm for a Ø6 ball-nose)
    // so ByLevel vs. ByDepthRegion ordering cleanly clusters the two boss stacks separately.
    let sep_half = rng.f64_step("dbp_boss_sep_half_mm", 17.0, 21.0, 2.0);
    let base_h = rng.f64_step("dbp_base_h_mm", 4.0, 6.0, 1.0);
    let boss_h = rng.f64_step("dbp_boss_h_mm", 8.0, 10.0, 1.0);
    let deck_margin = 12.0;
    let plate_hx = sep_half + boss_hx + deck_margin;
    let plate_hy = boss_hy + deck_margin;
    let total_z = base_h + boss_h;

    let bytes = encode_dual_boss_plate_stl(
        plate_hx, plate_hy, sep_half, boss_hx, boss_hy, base_h, total_z,
    );
    let file_name = ModelArchetype::DualBossPlate.default_file_name();
    let doc = load_mesh_cad_document(file_name, &bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load dual-boss plate STL: {e}")))?;

    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::DualBossPlate),
        file_name,
        ModelFormat::Stl,
        DVec3::new(-plate_hx, -plate_hy, 0.0),
        DVec3::new(plate_hx, plate_hy, total_z),
    );
    features.base_height_mm = Some(base_h);
    features.deck_z_mm = Some(base_h);
    features.boss_top_z_mm = Some(total_z);
    features.dual_boss_spec = Some([
        plate_hx, plate_hy, sep_half, boss_hx, boss_hy, base_h, boss_h,
    ]);

    Ok(GeneratedArchetype {
        doc,
        bytes,
        features,
    })
}

fn encode_dual_boss_plate_stl(
    plate_hx: f64,
    plate_hy: f64,
    sep_half: f64,
    boss_hx: f64,
    boss_hy: f64,
    base_h: f64,
    total_z: f64,
) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::with_capacity(128);
    let push_quad =
        |tris: &mut Vec<[DVec3; 3]>, a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| {
            let va = DVec3::from_array(a);
            let vb = DVec3::from_array(b);
            let vc = DVec3::from_array(c);
            let vd = DVec3::from_array(d);
            tris.push([va, vb, vc]);
            tris.push([va, vc, vd]);
        };

    let xs = [
        -plate_hx,
        -(sep_half + boss_hx),
        -(sep_half - boss_hx),
        sep_half - boss_hx,
        sep_half + boss_hx,
        plate_hx,
    ];
    let ys = [-plate_hy, -boss_hy, boss_hy, plate_hy];

    // Watertight 5x3 top deck (+Z), two raised boss caps (+Z), and matched bottom (-Z) with zero T-junctions
    for ix in 0..5 {
        let x0 = xs[ix];
        let x1 = xs[ix + 1];
        for iy in 0..3 {
            let y0 = ys[iy];
            let y1 = ys[iy + 1];
            let z_top = if iy == 1 && (ix == 1 || ix == 3) {
                total_z
            } else {
                base_h
            };
            push_quad(
                &mut tris,
                [x0, y0, z_top],
                [x1, y0, z_top],
                [x1, y1, z_top],
                [x0, y1, z_top],
            );
            push_quad(
                &mut tris,
                [x0, y1, 0.0],
                [x1, y1, 0.0],
                [x1, y0, 0.0],
                [x0, y0, 0.0],
            );
        }
    }

    // Outer perimeter vertical walls matching the 5x3 grid stops (0..base_h)
    for ix in 0..5 {
        let x0 = xs[ix];
        let x1 = xs[ix + 1];
        push_quad(
            &mut tris,
            [x0, -plate_hy, 0.0],
            [x1, -plate_hy, 0.0],
            [x1, -plate_hy, base_h],
            [x0, -plate_hy, base_h],
        );
        push_quad(
            &mut tris,
            [x1, plate_hy, 0.0],
            [x0, plate_hy, 0.0],
            [x0, plate_hy, base_h],
            [x1, plate_hy, base_h],
        );
    }
    for iy in 0..3 {
        let y0 = ys[iy];
        let y1 = ys[iy + 1];
        push_quad(
            &mut tris,
            [plate_hx, y0, 0.0],
            [plate_hx, y1, 0.0],
            [plate_hx, y1, base_h],
            [plate_hx, y0, base_h],
        );
        push_quad(
            &mut tris,
            [-plate_hx, y1, 0.0],
            [-plate_hx, y0, 0.0],
            [-plate_hx, y0, base_h],
            [-plate_hx, y1, base_h],
        );
    }

    // Outward-facing vertical walls for left and right raised bosses (base_h..total_z)
    for (x_lo, x_hi) in [
        (-(sep_half + boss_hx), -(sep_half - boss_hx)),
        (sep_half - boss_hx, sep_half + boss_hx),
    ] {
        let y_lo = -boss_hy;
        let y_hi = boss_hy;
        push_quad(
            &mut tris,
            [x_lo, y_lo, base_h],
            [x_hi, y_lo, base_h],
            [x_hi, y_lo, total_z],
            [x_lo, y_lo, total_z],
        );
        push_quad(
            &mut tris,
            [x_hi, y_hi, base_h],
            [x_lo, y_hi, base_h],
            [x_lo, y_hi, total_z],
            [x_hi, y_hi, total_z],
        );
        push_quad(
            &mut tris,
            [x_hi, y_lo, base_h],
            [x_hi, y_hi, base_h],
            [x_hi, y_hi, total_z],
            [x_hi, y_lo, total_z],
        );
        push_quad(
            &mut tris,
            [x_lo, y_hi, base_h],
            [x_lo, y_lo, base_h],
            [x_lo, y_lo, total_z],
            [x_lo, y_hi, total_z],
        );
    }

    encode_binary_stl(&tris)
}

/// Encodes an exact watertight ISO 10303-21 STEP solid combining a planar base, a periodic
/// conical frustum (`CONICAL_SURFACE`), a periodic toroidal shoulder fillet (`TOROIDAL_SURFACE`),
/// an upper cylindrical boss (`CYLINDRICAL_SURFACE`), and a sharp planar top rim (`PLANE`).
///
/// Setting `reverse_shell_order = true` reverses the `CLOSED_SHELL` face ordering so face, loop,
/// and edge indices permute on reload (exercising `rematch_loop` and `rematch_edge`).
#[must_use]
pub fn encode_torus_cone_fillet_housing_step(
    r_base: f64,
    h_cone: f64,
    r_fillet: f64,
    h_cyl: f64,
    reverse_shell_order: bool,
) -> String {
    let dr_cone = 4.0_f64.min((r_base - r_fillet - 6.0).max(2.0));
    let r_mid = r_base - dr_cone;
    let r_top = r_mid - r_fillet;
    let semi_angle_rad = dr_cone.atan2(h_cone);
    let z0 = 0.0;
    let z1 = h_cone;
    let z2 = h_cone + r_fillet;
    let z3 = z2 + h_cyl;

    let seam_len = (dr_cone * dr_cone + h_cone * h_cone).sqrt();
    let cone_dir_x = -dr_cone / seam_len;
    let cone_dir_z = h_cone / seam_len;

    let shell_faces = if reverse_shell_order {
        "#60,#50,#40,#30,#20"
    } else {
        "#20,#30,#40,#50,#60"
    };

    format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Periodic Conical + Toroidal Fillet Housing'),'2;1');
FILE_NAME('torus_cone_fillet_housing.step','2026-12-13T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('TorusConeFilletHousing','TorusConeFilletHousing','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('',#16);
#16 = CLOSED_SHELL('',({shell_faces}));
#17 = DIRECTION('',(0.,0.,-1.));
#18 = DIRECTION('',(0.,-1.,0.));
#19 = DIRECTION('',({cone_dir_x:.12},0.,{cone_dir_z:.12}));
#100 = VERTEX_POINT('',#101);
#101 = CARTESIAN_POINT('',({r_base:.8},0.,{z0:.8}));
#102 = VERTEX_POINT('',#103);
#103 = CARTESIAN_POINT('',({r_mid:.8},0.,{z1:.8}));
#104 = VERTEX_POINT('',#105);
#105 = CARTESIAN_POINT('',({r_top:.8},0.,{z2:.8}));
#106 = VERTEX_POINT('',#107);
#107 = CARTESIAN_POINT('',({r_top:.8},0.,{z3:.8}));
#110 = AXIS2_PLACEMENT_3D('',#111,#13,#14);
#111 = CARTESIAN_POINT('',(0.,0.,{z0:.8}));
#112 = CIRCLE('',#110,{r_base:.8});
#113 = EDGE_CURVE('',#100,#100,#112,.T.);
#120 = AXIS2_PLACEMENT_3D('',#121,#13,#14);
#121 = CARTESIAN_POINT('',(0.,0.,{z1:.8}));
#122 = CIRCLE('',#120,{r_mid:.8});
#123 = EDGE_CURVE('',#102,#102,#122,.T.);
#130 = AXIS2_PLACEMENT_3D('',#131,#13,#14);
#131 = CARTESIAN_POINT('',(0.,0.,{z2:.8}));
#132 = CIRCLE('',#130,{r_top:.8});
#133 = EDGE_CURVE('',#104,#104,#132,.T.);
#140 = AXIS2_PLACEMENT_3D('',#141,#13,#14);
#141 = CARTESIAN_POINT('',(0.,0.,{z3:.8}));
#142 = CIRCLE('',#140,{r_top:.8});
#143 = EDGE_CURVE('',#106,#106,#142,.T.);
#150 = VECTOR('',#19,1.);
#151 = LINE('',#101,#150);
#152 = EDGE_CURVE('',#100,#102,#151,.T.);
#160 = CARTESIAN_POINT('',({r_top:.8},0.,{z1:.8}));
#161 = AXIS2_PLACEMENT_3D('',#160,#18,#14);
#162 = CIRCLE('',#161,{r_fillet:.8});
#163 = EDGE_CURVE('',#102,#104,#162,.T.);
#170 = VECTOR('',#13,1.);
#171 = LINE('',#105,#170);
#172 = EDGE_CURVE('',#104,#106,#171,.T.);
#20 = ADVANCED_FACE('',(#21),#24,.F.);
#21 = FACE_OUTER_BOUND('',#22,.T.);
#22 = EDGE_LOOP('',(#23));
#23 = ORIENTED_EDGE('',*,*,#113,.F.);
#24 = PLANE('',#110);
#30 = ADVANCED_FACE('',(#31),#38,.T.);
#31 = FACE_OUTER_BOUND('',#32,.T.);
#32 = EDGE_LOOP('',(#33,#34,#35,#36));
#33 = ORIENTED_EDGE('',*,*,#123,.F.);
#34 = ORIENTED_EDGE('',*,*,#152,.F.);
#35 = ORIENTED_EDGE('',*,*,#113,.T.);
#36 = ORIENTED_EDGE('',*,*,#152,.T.);
#37 = AXIS2_PLACEMENT_3D('',#121,#17,#14);
#38 = CONICAL_SURFACE('',#37,{r_mid:.8},{semi_angle_rad:.12});
#40 = ADVANCED_FACE('',(#41),#48,.T.);
#41 = FACE_OUTER_BOUND('',#42,.T.);
#42 = EDGE_LOOP('',(#43,#44,#45,#46));
#43 = ORIENTED_EDGE('',*,*,#123,.T.);
#44 = ORIENTED_EDGE('',*,*,#163,.T.);
#45 = ORIENTED_EDGE('',*,*,#133,.F.);
#46 = ORIENTED_EDGE('',*,*,#163,.F.);
#48 = TOROIDAL_SURFACE('',#120,{r_top:.8},{r_fillet:.8});
#50 = ADVANCED_FACE('',(#51),#58,.T.);
#51 = FACE_OUTER_BOUND('',#52,.T.);
#52 = EDGE_LOOP('',(#53,#54,#55,#56));
#53 = ORIENTED_EDGE('',*,*,#133,.T.);
#54 = ORIENTED_EDGE('',*,*,#172,.T.);
#55 = ORIENTED_EDGE('',*,*,#143,.F.);
#56 = ORIENTED_EDGE('',*,*,#172,.F.);
#58 = CYLINDRICAL_SURFACE('',#130,{r_top:.8});
#60 = ADVANCED_FACE('',(#61),#64,.T.);
#61 = FACE_OUTER_BOUND('',#62,.T.);
#62 = EDGE_LOOP('',(#63));
#63 = ORIENTED_EDGE('',*,*,#143,.T.);
#64 = PLANE('',#140);
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
"
    )
}

fn build_torus_cone_fillet_housing(rng: &mut GenCtx) -> Result<GeneratedArchetype, StepError> {
    let r_base = rng.f64_step("periodic_r_base_mm", 22.0, 26.0, 1.0);
    let h_cone = rng.f64_step("periodic_h_cone_mm", 8.0, 10.0, 1.0);
    let r_fillet = rng.f64_step("periodic_r_fillet_mm", 3.0, 4.0, 0.5);
    let h_cyl = rng.f64_step("periodic_h_cyl_mm", 5.0, 7.0, 1.0);

    let step = encode_torus_cone_fillet_housing_step(r_base, h_cone, r_fillet, h_cyl, false);
    let file_name = ModelArchetype::TorusConeFilletHousing.default_file_name();
    let doc = MonstertruckKernel
        .load_step_bytes(file_name, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load torus-cone-fillet-housing STEP: {e}")))?;

    let total_h = h_cone + r_fillet + h_cyl;
    let mut features = ModelFeatures::from_bounds(
        Some(ModelArchetype::TorusConeFilletHousing),
        file_name,
        ModelFormat::Step,
        DVec3::new(-r_base, -r_base, 0.0),
        DVec3::new(r_base, r_base, total_h),
    );
    features.outer_radius_mm = Some(r_base);
    features.base_height_mm = Some(h_cone);
    features.fillet_radius_mm = Some(r_fillet);

    Ok(GeneratedArchetype {
        doc,
        bytes: step.into_bytes(),
        features,
    })
}
