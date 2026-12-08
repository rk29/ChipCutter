//! Deterministic procedural 3D model archetype generators driven by [`GenCtx`].
//!
//! Each archetype constructs a watertight STL mesh or exact ISO 10303-21 STEP solid using
//! canonical helpers from [`crate::builders::geometry`] and `chip_fixtures`, returning a parsed
//! [`CadDocument`], raw disk bytes, and structured [`ModelFeatures`] metadata so downstream
//! contextual builders and `Then` assertions auto-size from exact generated dimensions.

#![allow(dead_code)] // Wired into contextual step bindings in p40-m2; exercised by context_tests in p40-m1.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document,
};
use chip_fixtures::{sample_machined_plate_step, tutorial_adaptive_pocket_step};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3};

use crate::{
    builders::geometry::{build_block_step_and_doc_named, encode_binary_stl, push_box_tris},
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
