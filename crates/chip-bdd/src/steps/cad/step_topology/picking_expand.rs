//! Filtered 3D viewport picking and 3D topology selection expansion BDD steps.

#[cfg(test)]
use std::collections::BTreeMap;

#[cfg(test)]
use chip_cad::CadDocument;
use chip_cad::{CadMeasureTargetSpec, CurveKind, FaceId, OrientedEdgeUse, PickTarget, SurfaceKind};
use chip_math::{DVec3, Ray3};

#[cfg(test)]
use crate::driver::DriverCadPickOutcome;
use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::DriverTopologyExpandRequest,
    registry::{StepError, StepRegistry},
    steps::params::{CadPickFilter, TopologyExpansionRule},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.when_param(
        "I pick with the {filter:CadPickFilter} 3D pick filter",
        when_pick_with_3d_filter,
    );
    reg.then_param(
        "the {filter:CadPickFilter} 3D pick returns the matching geometry kind and outward surface normal",
        then_single_filtered_pick_verified,
    );

    reg.given(
        "an imported STEP model with connected open edges, coplanar faces, matching-diameter holes, and coaxial stepped bores",
        given_step_model_for_topology_expansion,
    );
    reg.when_param(
        "I expand the 3D selection by {rule:TopologyExpansionRule}",
        when_expand_3d_selection,
    );
    reg.then_param(
        "the {rule:TopologyExpansionRule} selection expansion collects the exact expected connected features on the part",
        then_single_topology_expansion_verified,
    );
}

fn when_pick_with_3d_filter(world: &mut BddWorld, filter: CadPickFilter) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let sz = doc.aabb_mm.size();
    let z_top = doc.aabb_mm.max.z;

    let (ray, mm_per_px) = match filter {
        CadPickFilter::FacesOnly => {
            let pt = DVec3::new(doc.aabb_mm.min.x + 5.0, doc.aabb_mm.min.y + 5.0, z_top);
            (Ray3::new(pt + DVec3::Z * 40.0, DVec3::NEG_Z), 0.25)
        }
        CadPickFilter::EdgesOnly | CadPickFilter::EdgeLoops => {
            let pt = DVec3::new(doc.aabb_mm.min.x + 0.5 * sz.x, doc.aabb_mm.min.y, z_top);
            (Ray3::new(pt + DVec3::Z * 40.0, DVec3::NEG_Z), 0.25)
        }
        CadPickFilter::CylindricalHolesOnly => {
            let (cyl_face_id, axis_origin_mm, radius_mm, cyl_aabb) = doc
                .faces
                .iter()
                .find_map(|f| match f.surface {
                    SurfaceKind::Cylinder {
                        axis_origin_mm,
                        radius_mm,
                        is_internal: true,
                        ..
                    } => Some((f.id, axis_origin_mm, radius_mm, f.aabb_mm)),
                    _ => None,
                })
                .ok_or_else(|| {
                    StepError::MissingState(
                        "internal cylindrical bore face for picking".to_string(),
                    )
                })?;
            let wall_pt = doc
                .render_mesh
                .pick_triangles
                .iter()
                .find(|t| t.face_id == cyl_face_id)
                .map(|t| (t.v0_mm + t.v1_mm + t.v2_mm) / 3.0)
                .unwrap_or_else(|| {
                    DVec3::new(
                        axis_origin_mm.x + radius_mm,
                        axis_origin_mm.y,
                        0.5 * (cyl_aabb.min.z + cyl_aabb.max.z),
                    )
                });
            let ray_origin = DVec3::new(axis_origin_mm.x, axis_origin_mm.y, z_top + 25.0);
            let dir = (wall_pt - ray_origin).normalize();
            (Ray3::new(ray_origin, dir), 0.25)
        }
    };

    let ray =
        ray.ok_or_else(|| StepError::Execution("failed to build unit pick ray".to_string()))?;
    let outcome = world
        .driver
        .pick_cad_entity(&doc, ray, mm_per_px, filter.to_pick_filter())?;
    world.mark_driver_exercised();
    world.cad_state.p45_m3.expected_top_normal = DVec3::Z;
    world.cad_state.p45_m3.pick_results.insert(filter, outcome);
    Ok(())
}

/// Verifies a single filtered 3D pick returned its matching [`PickTarget`] and outward normal.
#[cfg(test)]
pub fn verify_single_3d_pick(
    doc: &CadDocument,
    filter: CadPickFilter,
    out: &DriverCadPickOutcome,
    expected_top_normal: DVec3,
) -> Result<(), StepError> {
    let target = out.target.as_ref().ok_or_else(|| {
        StepError::Assertion(format!("3D pick filter {filter:?} returned no hit"))
    })?;
    match (filter, target) {
        (CadPickFilter::FacesOnly, PickTarget::Face(fid)) => {
            if doc.face(*fid).is_none() {
                return Err(StepError::Assertion(format!(
                    "FacesOnly hit unknown face {fid:?}"
                )));
            }
            let (_, n) = out.surface_normal.ok_or_else(|| {
                StepError::Assertion("FacesOnly pick missing surface normal".to_string())
            })?;
            if n.dot(expected_top_normal) < 0.99 {
                return Err(StepError::Assertion(format!(
                    "FacesOnly outward normal {n:?} does not match expected {expected_top_normal:?}"
                )));
            }
            Ok(())
        }
        (CadPickFilter::EdgesOnly, PickTarget::Edge(eid)) => {
            if doc.edge(*eid).is_none() {
                return Err(StepError::Assertion(format!(
                    "EdgesOnly hit unknown edge {eid:?}"
                )));
            }
            Ok(())
        }
        (CadPickFilter::EdgeLoops, PickTarget::Loop { edges, .. }) => {
            if edges.len() < 4 {
                return Err(StepError::Assertion(format!(
                    "EdgeLoops pick expected >= 4 perimeter edges, got {}",
                    edges.len()
                )));
            }
            Ok(())
        }
        (CadPickFilter::CylindricalHolesOnly, PickTarget::Face(fid)) => {
            let is_hole = doc.face(*fid).is_some_and(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Cylinder {
                        is_internal: true,
                        ..
                    }
                )
            });
            if !is_hole {
                return Err(StepError::Assertion(format!(
                    "CylindricalHolesOnly hit non-hole face {fid:?}"
                )));
            }
            if out.surface_normal.is_none() {
                return Err(StepError::Assertion(
                    "CylindricalHolesOnly pick missing surface normal".to_string(),
                ));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "filtered 3D pick mismatch: filter/target = {other:?}"
        ))),
    }
}

/// Legacy all-4-filters 3D pick verifier retained for unit test coverage.
#[cfg(test)]
pub fn verify_filtered_3d_picks(
    doc: &CadDocument,
    picks: &BTreeMap<CadPickFilter, DriverCadPickOutcome>,
    expected_top_normal: DVec3,
) -> Result<(), StepError> {
    for filter in [
        CadPickFilter::FacesOnly,
        CadPickFilter::EdgesOnly,
        CadPickFilter::EdgeLoops,
        CadPickFilter::CylindricalHolesOnly,
    ] {
        let out = picks.get(&filter).ok_or_else(|| {
            StepError::Assertion(format!("missing 3D pick result for filter {filter:?}"))
        })?;
        verify_single_3d_pick(doc, filter, out, expected_top_normal)?;
    }
    Ok(())
}

fn then_single_filtered_pick_verified(
    world: &mut BddWorld,
    filter: CadPickFilter,
) -> Result<(), StepError> {
    let (out, expected_top_normal) = {
        let out = world
            .cad_state
            .p45_m3
            .pick_results
            .get(&filter)
            .cloned()
            .ok_or_else(|| {
                StepError::Assertion(format!("missing 3D pick result for filter {filter:?}"))
            })?;
        (out, world.cad_state.p45_m3.expected_top_normal)
    };
    let target = out.target.as_ref().ok_or_else(|| {
        StepError::Assertion(format!("3D pick filter {filter:?} returned no hit"))
    })?;
    match (filter, target) {
        (CadPickFilter::FacesOnly, PickTarget::Face(fid)) => {
            let rep = world
                .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
                .map_err(|e| {
                    StepError::Assertion(format!("FacesOnly query_cad_inspection failed: {e}"))
                })?;
            let found = rep
                .faces_topology
                .as_ref()
                .is_some_and(|tf| tf.iter().any(|f| f.face_id == fid.0 && f.outward_normal_ok));
            if !found {
                return Err(StepError::Assertion(format!(
                    "FacesOnly hit unknown or inverted face {fid:?}"
                )));
            }
            let (_, n) = out.surface_normal.ok_or_else(|| {
                StepError::Assertion("FacesOnly pick missing surface normal".to_string())
            })?;
            world.record_observation("pick.face_normal", format!("{n:?}"));
            if n.dot(expected_top_normal) < 0.99 {
                return Err(StepError::Assertion(format!(
                    "FacesOnly outward normal {n:?} does not match expected {expected_top_normal:?}"
                )));
            }
            Ok(())
        }
        (CadPickFilter::EdgesOnly, PickTarget::Edge(eid)) => {
            let meas = world
                .query_with_driver(|drv, env| {
                    drv.query_cad_measure(
                        env,
                        None,
                        CadMeasureTargetSpec::Edge { edge_id: eid.0 },
                        None,
                    )
                })?
                .map_err(|e| {
                    StepError::Assertion(format!("EdgesOnly hit unknown edge {eid:?}: {e}"))
                })?;
            world.record_observation("pick.edge_summary", &meas.summary_mm);
            Ok(())
        }
        (CadPickFilter::EdgeLoops, PickTarget::Loop { edges, .. }) => {
            world.record_observation("pick.loop_edge_count", edges.len().to_string());
            if edges.len() < 4 {
                return Err(StepError::Assertion(format!(
                    "EdgeLoops pick expected >= 4 perimeter edges, got {}",
                    edges.len()
                )));
            }
            Ok(())
        }
        (CadPickFilter::CylindricalHolesOnly, PickTarget::Face(fid)) => {
            let rep = world
                .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
                .map_err(|e| {
                    StepError::Assertion(format!(
                        "CylindricalHolesOnly query_cad_inspection failed: {e}"
                    ))
                })?;
            let is_hole = rep
                .logical_coaxial_holes
                .iter()
                .any(|h| h.face_ids.contains(&fid.0));
            if !is_hole {
                return Err(StepError::Assertion(format!(
                    "CylindricalHolesOnly hit non-hole face {fid:?}"
                )));
            }
            if out.surface_normal.is_none() {
                return Err(StepError::Assertion(
                    "CylindricalHolesOnly pick missing surface normal".to_string(),
                ));
            }
            world.record_observation("pick.hole_face_id", fid.0.to_string());
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "filtered 3D pick mismatch: filter/target = {other:?}"
        ))),
    }
}

// ── 3D Topology Selection Expansion ──────────────────────────────────────────────────────────────

fn given_step_model_for_topology_expansion(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_topo_lx_mm", 96.0, 120.0, 4.0);
    let ly = world.rng.f64_step("p45_topo_ly_mm", 72.0, 92.0, 4.0);
    let lz = world.rng.f64_step("p45_topo_lz_mm", 16.0, 22.0, 2.0);
    let match_r = world.rng.f64_step("p45_topo_match_r_mm", 3.5, 4.5, 0.5);
    let other_r = match_r + 2.0;
    let cb_r = 7.5;
    let pilot_r = 3.0;
    let cb_depth = 6.0;

    let through_holes = [
        (20.0, 20.0, match_r),
        (lx - 20.0, 20.0, match_r),
        (0.5 * lx, 20.0, other_r),
    ];
    let counterbores = [
        (30.0, ly - 22.0, cb_r, pilot_r, cb_depth),
        (lx - 30.0, ly - 22.0, cb_r, pilot_r, cb_depth),
    ];
    let step = build_parametric_plate_step(
        "topology_expansion.step",
        [lx, ly, lz],
        0.0,
        &through_holes,
        &counterbores,
        false,
    )?;
    let doc = crate::steps::common::load_step_doc("topology_expansion.step", step.as_bytes())?;

    let top_edges: Vec<_> = doc
        .edges
        .iter()
        .filter(|e| {
            matches!(e.curve, CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - lz).abs() < 0.05 && (end_mm.z - lz).abs() < 0.05)
        })
        .collect();
    let e_front = top_edges
        .iter()
        .find(|e| (e.aabb_mm.min.y).abs() < 0.05 && (e.aabb_mm.max.y).abs() < 0.05)
        .ok_or_else(|| StepError::Execution("missing front top edge".to_string()))?
        .id;
    let e_back = top_edges
        .iter()
        .find(|e| (e.aabb_mm.min.y - ly).abs() < 0.05 && (e.aabb_mm.max.y - ly).abs() < 0.05)
        .ok_or_else(|| StepError::Execution("missing back top edge".to_string()))?
        .id;

    let z_floor = lz - cb_depth;
    let floor_faces: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_floor).abs() < 0.05
            )
        })
        .map(|f| f.id)
        .collect();
    let coplanar_seed = *floor_faces
        .first()
        .ok_or_else(|| StepError::Execution("missing counterbore floor face".to_string()))?;

    let same_dia_faces: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { radius_mm, is_internal: true, .. }
                if (radius_mm - match_r).abs() < 0.05
            )
        })
        .map(|f| f.id)
        .collect();
    let same_dia_seed = *same_dia_faces
        .first()
        .ok_or_else(|| StepError::Execution("missing matching-diameter hole face".to_string()))?;

    let coax_seed = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder { axis_origin_mm, radius_mm, is_internal: true, .. }
                if (radius_mm - cb_r).abs() < 0.05 && (axis_origin_mm.x - 30.0).abs() < 0.2
            )
        })
        .ok_or_else(|| StepError::Execution("missing counterbore outer cylinder face".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("topology_expansion.step", step.into_bytes());
    let st = &mut world.cad_state.p45_m3;
    st.topo_chain_start = Some(e_front);
    st.topo_chain_end = Some(e_back);
    st.topo_coplanar_seed = Some(coplanar_seed);
    st.topo_expected_coplanar_count = floor_faces.len();
    st.topo_same_dia_seed = Some(same_dia_seed);
    st.topo_expected_same_dia_hole_count = same_dia_faces.len();
    st.topo_coax_seed = Some(coax_seed);
    st.topo_open_chain_res = None;
    st.topo_coplanar_res.clear();
    st.topo_same_dia_res.clear();
    st.topo_coax_res.clear();
    Ok(())
}

fn when_expand_3d_selection(
    world: &mut BddWorld,
    rule: TopologyExpansionRule,
) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let req = match rule {
        TopologyExpansionRule::OpenEdgeChain => DriverTopologyExpandRequest::OpenEdgeChain {
            start_edge: world
                .cad_state
                .p45_m3
                .topo_chain_start
                .ok_or_else(|| StepError::MissingState("topo_chain_start".to_string()))?,
            end_edge: world
                .cad_state
                .p45_m3
                .topo_chain_end
                .ok_or_else(|| StepError::MissingState("topo_chain_end".to_string()))?,
        },
        TopologyExpansionRule::CoplanarFaces => DriverTopologyExpandRequest::CoplanarFaces {
            seed_face: world
                .cad_state
                .p45_m3
                .topo_coplanar_seed
                .ok_or_else(|| StepError::MissingState("topo_coplanar_seed".to_string()))?,
            normal_tol_rad: 1.0_f64.to_radians(),
            height_tol_mm: 0.05,
        },
        TopologyExpansionRule::MatchingDiameterHoles => {
            DriverTopologyExpandRequest::MatchingDiameterHoles {
                seed_face: world
                    .cad_state
                    .p45_m3
                    .topo_same_dia_seed
                    .ok_or_else(|| StepError::MissingState("topo_same_dia_seed".to_string()))?,
                axis_tol_rad: 1.0_f64.to_radians(),
                radius_tol_mm: 0.05,
            }
        }
        TopologyExpansionRule::CoaxialBores => DriverTopologyExpandRequest::CoaxialBores {
            seed_face: world
                .cad_state
                .p45_m3
                .topo_coax_seed
                .ok_or_else(|| StepError::MissingState("topo_coax_seed".to_string()))?,
        },
    };
    let out = world.driver.expand_cad_topology(&doc, &req)?;
    world.mark_driver_exercised();
    let st = &mut world.cad_state.p45_m3;
    match rule {
        TopologyExpansionRule::OpenEdgeChain => st.topo_open_chain_res = out.open_chain,
        TopologyExpansionRule::CoplanarFaces => st.topo_coplanar_res = out.faces,
        TopologyExpansionRule::MatchingDiameterHoles => st.topo_same_dia_res = out.faces,
        TopologyExpansionRule::CoaxialBores => st.topo_coax_res = out.faces,
    }
    Ok(())
}

/// Verifies a single topology expansion rule collected the expected connected features.
pub fn verify_single_topology_expansion(
    rule: TopologyExpansionRule,
    open_chain: Option<&[OrientedEdgeUse]>,
    faces: &[FaceId],
    expected_count: usize,
) -> Result<(), StepError> {
    match rule {
        TopologyExpansionRule::OpenEdgeChain => {
            let chain = open_chain.ok_or_else(|| {
                StepError::Assertion("open-edge-chain expansion returned None".to_string())
            })?;
            if chain.len() < 3 {
                return Err(StepError::Assertion(format!(
                    "open-edge-chain expected >= 3 connected top perimeter edges, got {}",
                    chain.len()
                )));
            }
            Ok(())
        }
        TopologyExpansionRule::CoplanarFaces => {
            if faces.len() != expected_count || faces.len() < 2 {
                return Err(StepError::Assertion(format!(
                    "coplanar-faces expansion expected {expected_count} (>= 2) coplanar counterbore floors, got {}",
                    faces.len()
                )));
            }
            Ok(())
        }
        TopologyExpansionRule::MatchingDiameterHoles => {
            if faces.len() != expected_count || faces.len() < 2 {
                return Err(StepError::Assertion(format!(
                    "matching-diameter-holes expansion expected {expected_count} (>= 2) matching hole faces, got {}",
                    faces.len()
                )));
            }
            Ok(())
        }
        TopologyExpansionRule::CoaxialBores => {
            if faces.is_empty() {
                return Err(StepError::Assertion(
                    "coaxial-bores expansion returned 0 coaxial faces".to_string(),
                ));
            }
            Ok(())
        }
    }
}

/// Legacy combined topology expansion verifier retained for unit test coverage.
#[cfg(test)]
pub fn verify_topology_expansions(
    open_chain: Option<&[OrientedEdgeUse]>,
    coplanar_faces: &[FaceId],
    expected_coplanar: usize,
    same_dia_holes: &[FaceId],
    expected_same_dia: usize,
    coaxial_faces: &[FaceId],
) -> Result<(), StepError> {
    verify_single_topology_expansion(TopologyExpansionRule::OpenEdgeChain, open_chain, &[], 0)?;
    verify_single_topology_expansion(
        TopologyExpansionRule::CoplanarFaces,
        None,
        coplanar_faces,
        expected_coplanar,
    )?;
    verify_single_topology_expansion(
        TopologyExpansionRule::MatchingDiameterHoles,
        None,
        same_dia_holes,
        expected_same_dia,
    )?;
    verify_single_topology_expansion(TopologyExpansionRule::CoaxialBores, None, coaxial_faces, 0)
}

fn then_single_topology_expansion_verified(
    world: &mut BddWorld,
    rule: TopologyExpansionRule,
) -> Result<(), StepError> {
    match rule {
        TopologyExpansionRule::OpenEdgeChain => {
            let chain = world.cad_state.p45_m3.topo_open_chain_res.clone();
            verify_single_topology_expansion(rule, chain.as_deref(), &[], 0)
        }
        TopologyExpansionRule::CoplanarFaces => {
            let (seed, expected) = {
                let st = &world.cad_state.p45_m3;
                (
                    st.topo_coplanar_seed.map(|f| f.0),
                    st.topo_expected_coplanar_count,
                )
            };
            if let Some(seed_id) = seed {
                let rep = world
                    .query_with_driver(|drv, env| {
                        drv.query_cad_inspection(env, None, false, Some(seed_id))
                    })?
                    .map_err(|e| {
                        StepError::Assertion(format!(
                            "coplanar expansion query_cad_inspection failed: {e}"
                        ))
                    })?;
                let exp_faces = rep
                    .topology_expansion
                    .as_ref()
                    .map_or(0, |te| te.coplanar_faces.len());
                world.record_observation("topo_expand.coplanar_count", exp_faces.to_string());
                if exp_faces != expected || exp_faces < 2 {
                    return Err(StepError::Assertion(format!(
                        "inspected coplanar expansion expected {expected} (>= 2) faces, got {exp_faces}"
                    )));
                }
            }
            let faces = world.cad_state.p45_m3.topo_coplanar_res.clone();
            verify_single_topology_expansion(rule, None, &faces, expected)
        }
        TopologyExpansionRule::MatchingDiameterHoles => {
            let (faces, expected) = {
                let st = &world.cad_state.p45_m3;
                (
                    st.topo_same_dia_res.clone(),
                    st.topo_expected_same_dia_hole_count,
                )
            };
            verify_single_topology_expansion(rule, None, &faces, expected)
        }
        TopologyExpansionRule::CoaxialBores => {
            let seed = world.cad_state.p45_m3.topo_coax_seed.map(|f| f.0);
            if let Some(seed_id) = seed {
                let rep = world
                    .query_with_driver(|drv, env| {
                        drv.query_cad_inspection(env, None, false, Some(seed_id))
                    })?
                    .map_err(|e| {
                        StepError::Assertion(format!(
                            "coaxial expansion query_cad_inspection failed: {e}"
                        ))
                    })?;
                let coax_count = rep
                    .topology_expansion
                    .as_ref()
                    .map_or(0, |te| te.coaxial_hole_faces.len());
                world.record_observation("topo_expand.coaxial_count", coax_count.to_string());
                if coax_count == 0 {
                    return Err(StepError::Assertion(
                        "inspected coaxial expansion returned 0 coaxial faces".to_string(),
                    ));
                }
            }
            let faces = world.cad_state.p45_m3.topo_coax_res.clone();
            verify_single_topology_expansion(rule, None, &faces, 0)
        }
    }
}
