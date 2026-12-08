//! Domain-specific procedural binary STL geometry builders for overhang and undercut BDD
//! scenarios not yet migrated to [`crate::builders::model_archetypes`].

use chip_math::DVec3;

use crate::steps::common::{encode_binary_stl, push_box_tris};

pub(super) fn build_extruded_yz_prism_stl(
    prof_yz: &[(f64, f64)],
    x0: f64,
    x1: f64,
    cap_yz: (f64, f64),
) -> Vec<u8> {
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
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

pub(super) fn build_overhanging_t_flange_stl(roof_top_z: f64) -> Vec<u8> {
    let mut tris = Vec::new();
    push_box_tris(&mut tris, -22.0, -16.0, 0.0, 22.0, 16.0, 2.0);
    push_box_tris(&mut tris, -4.0, -4.0, 2.0, 4.0, 4.0, 10.0);
    push_box_tris(&mut tris, -12.0, -8.0, 10.0, 12.0, 8.0, roof_top_z);
    encode_binary_stl(&tris)
}

pub(super) fn build_stepped_overhanging_bridge_stl(bridge_half_y: f64) -> Vec<u8> {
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
    encode_binary_stl(&tris)
}
