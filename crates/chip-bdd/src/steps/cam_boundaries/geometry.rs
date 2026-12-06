//! Domain-specific procedural binary STL geometry builders for boundary, overhang,
//! and undercut BDD scenarios.

use chip_math::DVec3;

use crate::steps::common::{encode_binary_stl, push_box_tris};

pub(super) fn build_circular_dome_boss_stl(radius_mm: f64, base_h: f64) -> Vec<u8> {
    let n_theta = 72usize;
    let n_phi = 18usize;
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let center_bot = DVec3::new(0.0, 0.0, 0.0);
    for i in 0..n_theta {
        let a0 = std::f64::consts::TAU * (i as f64) / (n_theta as f64);
        let a1 = std::f64::consts::TAU * ((i + 1) as f64) / (n_theta as f64);
        let p0 = DVec3::new(radius_mm * a0.cos(), radius_mm * a0.sin(), 0.0);
        let p1 = DVec3::new(radius_mm * a1.cos(), radius_mm * a1.sin(), 0.0);
        tris.push([center_bot, p1, p0]);
        let q0 = DVec3::new(p0.x, p0.y, base_h);
        let q1 = DVec3::new(p1.x, p1.y, base_h);
        tris.push([p0, p1, q1]);
        tris.push([p0, q1, q0]);
    }
    for ip in 0..n_phi {
        let phi0 = std::f64::consts::FRAC_PI_2 * (ip as f64) / (n_phi as f64);
        let phi1 = std::f64::consts::FRAC_PI_2 * ((ip + 1) as f64) / (n_phi as f64);
        let r0 = radius_mm * phi0.cos();
        let z0 = base_h + radius_mm * phi0.sin();
        let r1 = radius_mm * phi1.cos();
        let z1 = base_h + radius_mm * phi1.sin();
        for it in 0..n_theta {
            let a0 = std::f64::consts::TAU * (it as f64) / (n_theta as f64);
            let a1 = std::f64::consts::TAU * ((it + 1) as f64) / (n_theta as f64);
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

pub(super) fn build_hollow_ring_stl(r_outer: f64, r_inner: f64, height: f64) -> Vec<u8> {
    let segs = 48usize;
    let mut tris = Vec::new();
    for i in 0..segs {
        let a0 = (i as f64 / segs as f64) * std::f64::consts::TAU;
        let a1 = ((i + 1) as f64 / segs as f64) * std::f64::consts::TAU;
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

pub(super) fn build_wavy_concave_bar_stl(
    half_x: f64,
    y_end: f64,
    bay_depth: f64,
    height: f64,
) -> Vec<u8> {
    let steps = 40usize;
    let y_at = |x: f64| -> f64 {
        let u = (x / half_x).clamp(-1.0, 1.0);
        let c = (0.5 * std::f64::consts::PI * u).cos();
        (y_end - bay_depth * c * c).max(2.0)
    };
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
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
