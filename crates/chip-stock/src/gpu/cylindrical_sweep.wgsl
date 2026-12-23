// Tiled 16x16 4th-Axis Polar Cylindrical WGSL Compute Sweeper
// Mirrors `crates/chip-stock/src/cylindrical/sweep.rs` across all 7 cutter geometries,
// exact cylinder-ray interval + 10-step bisection, off-centerline simultaneous 4-axis moves,
// and atomic Rules 1-4 verification.

const SHAPE_FLAT: u32 = 0u;
const SHAPE_BULLNOSE: u32 = 1u;
const SHAPE_BALL: u32 = 2u;
const SHAPE_CONICAL: u32 = 3u;
const SHAPE_FACE: u32 = 4u;
const SHAPE_THREADMILL: u32 = 5u;
const SHAPE_LOLLIPOP: u32 = 6u;
const SHAPE_SLOTMILL: u32 = 7u;
const SHAPE_DOVETAIL: u32 = 8u;
const SHAPE_TAPERED_BALL: u32 = 9u;

const POSE_FLAG_RAPID: u32 = 1u;
const POSE_FLAG_VERIFY: u32 = 2u;
const POSE_FLAG_CHECK_HOLDER: u32 = 4u;

const SLOT_RAPID: u32 = 0u;
const SLOT_GOUGE: u32 = 8u;
const SLOT_FLUTE: u32 = 16u;
const SLOT_HOLDER: u32 = 32u;
const WORD_MUTATED: u32 = 40u;

struct CylindricalUniforms {
    e1_and_u_min: vec4<f32>,
    e2_and_du: vec4<f32>,
    u_vec_and_dtheta: vec4<f32>,
    dims: vec4<u32>,
    params: vec4<f32>,
}

struct GpuToolProfile {
    shape_kind: u32,
    flags: u32,
    teeth_count: u32,
    _pad0: u32,
    cutting_radius_mm: f32,
    shank_radius_mm: f32,
    holder_radius_mm: f32,
    flute_length_mm: f32,
    effective_reach_mm: f32,
    stickout_length_mm: f32,
    neck_radius_mm: f32,
    neck_length_mm: f32,
    param0: f32,
    param1: f32,
    param2: f32,
    param3: f32,
    holder_body_radius_mm: f32,
    holder_cone_z0_mm: f32,
    holder_cone_z1_mm: f32,
    _pad1: f32,
}

struct GpuRotaryPose {
    tip_and_rapid_tol: vec4<f32>,
    spindle_and_gouge_tol: vec4<f32>,
    info: vec4<u32>,
}

struct GpuViolationAccum {
    words: array<atomic<u32>, 44>,
}

struct RayInterval {
    valid: bool,
    lo: f32,
    hi: f32,
}

@group(0) @binding(0) var<uniform> u: CylindricalUniforms;
@group(0) @binding(1) var<storage, read_write> r_stock: array<f32>;
@group(0) @binding(2) var<storage, read> r_target: array<f32>;
@group(0) @binding(3) var<storage, read_write> last_op_idx: array<u32>;
@group(0) @binding(4) var<storage, read> profiles: array<GpuToolProfile>;
@group(0) @binding(5) var<storage, read> poses: array<GpuRotaryPose>;
@group(0) @binding(6) var<storage, read> tile_data: array<u32>;
@group(0) @binding(7) var<storage, read_write> violations: GpuViolationAccum;

fn record_violation(slot_base: u32, depth: f32, pose_idx: u32) {
    if (depth <= 0.0) {
        return;
    }
    let depth_bits = bitcast<u32>(depth);
    atomicStore(&violations.words[slot_base], 1u);
    atomicMax(&violations.words[slot_base + 5u], 0xFFFFFFFFu - pose_idx);
    let prev = atomicMax(&violations.words[slot_base + 1u], depth_bits);
    if (depth_bits > prev) {
        atomicStore(&violations.words[slot_base + 2u], pose_idx);
        atomicStore(&violations.words[slot_base + 3u], pose_idx);
        atomicStore(&violations.words[slot_base + 4u], 0u);
    }
}

fn eval_profile_dz(prof: GpuToolProfile, r_mm: f32) -> f32 {
    if (r_mm < 0.0 || r_mm > prof.cutting_radius_mm + 1e-5) {
        return -1.0;
    }
    let r = min(r_mm, prof.cutting_radius_mm);
    var dz: f32 = 0.0;
    switch (prof.shape_kind) {
        case SHAPE_FLAT: {
            dz = 0.0;
        }
        case SHAPE_BULLNOSE: {
            let flat_r = prof.param0;
            let corner_r = prof.param1;
            if (r > flat_r && corner_r > 1e-6) {
                let dr = min(r - flat_r, corner_r);
                dz = corner_r - sqrt(max(corner_r * corner_r - dr * dr, 0.0));
            }
        }
        case SHAPE_BALL: {
            let rad = prof.cutting_radius_mm;
            let rc = min(r, rad);
            dz = rad - sqrt(max(rad * rad - rc * rc, 0.0));
        }
        case SHAPE_CONICAL: {
            let tip_r = prof.param0;
            let tan_half = max(prof.param1, 1e-6);
            if (r > tip_r) {
                dz = min((r - tip_r) / tan_half, prof.flute_length_mm);
            }
        }
        case SHAPE_TAPERED_BALL: {
            let r_ball = prof.param0;
            let tan_a = max(prof.param1, 1e-6);
            let z_tan = prof.param2;
            let r_tan = prof.param3;
            if (r <= r_tan) {
                let rc = min(r, r_ball);
                dz = min(r_ball - sqrt(max((r_ball - rc) * (r_ball + rc), 0.0)), prof.flute_length_mm);
            } else {
                dz = min(z_tan + (r - r_tan) / tan_a, prof.flute_length_mm);
            }
        }
        case SHAPE_FACE: {
            let flat_r = prof.param0;
            let corner_r = prof.param1;
            let bottom_r = prof.param2;
            if (r <= flat_r) {
                dz = 0.0;
            } else if (r <= bottom_r) {
                if (corner_r > 1e-6) {
                    let dr = min(r - flat_r, corner_r);
                    dz = corner_r - sqrt(max(corner_r * corner_r - dr * dr, 0.0));
                }
            } else {
                dz = corner_r + (r - bottom_r);
            }
        }
        case SHAPE_THREADMILL: {
            if (r > prof.neck_radius_mm) {
                let z_start = prof.param1;
                let tooth_step = prof.param2;
                let tan_half = prof.param3;
                let z_first_crest = z_start + 0.5 * tooth_step;
                dz = max(z_first_crest - max(prof.cutting_radius_mm - r, 0.0) * tan_half, 0.0);
            }
        }
        case SHAPE_LOLLIPOP: {
            let flat_r = prof.param1;
            let sphere_r = select(prof.cutting_radius_mm, prof.param2, prof.param2 > 1e-6);
            if (r > flat_r) {
                let dr = min(r - flat_r, sphere_r);
                dz = sphere_r - sqrt(max((sphere_r - dr) * (sphere_r + dr), 0.0));
            }
        }
        case SHAPE_SLOTMILL: {
            let corner_r = prof.param1;
            let flat_r = prof.param2;
            if (r > flat_r && corner_r > 1e-6) {
                let dr = min(r - flat_r, corner_r);
                dz = corner_r - sqrt(max((corner_r - dr) * (corner_r + dr), 0.0));
            }
        }
        case SHAPE_DOVETAIL: {
            let corner_r = prof.param2;
            let r_c = max(prof.cutting_radius_mm - corner_r, 0.0);
            if (r > r_c && corner_r > 1e-6) {
                let dr = min(r - r_c, corner_r);
                dz = corner_r - sqrt(max((corner_r - dr) * (corner_r + dr), 0.0));
            }
        }
        default: {
            dz = 0.0;
        }
    }
    return dz;
}

fn solve_cylinder_ray_interval(
    a: f32,
    b: f32,
    c: f32,
    radius: f32,
) -> RayInterval {
    let c_eff = c - radius * radius;
    if (a <= 1e-10) {
        if (c_eff <= 0.0) {
            return RayInterval(true, 0.0, 1e6);
        }
        return RayInterval(false, 0.0, 0.0);
    }
    let disc = b * b - a * c_eff;
    if (disc < 0.0) {
        return RayInterval(false, 0.0, 0.0);
    }
    let sd = sqrt(disc);
    return RayInterval(true, (-b - sd) / a, (-b + sd) / a);
}

fn holder_min_dz_for_radius(prof: GpuToolProfile, r_eff: f32) -> f32 {
    if (r_eff < 0.0 || r_eff > prof.holder_body_radius_mm + 1e-5) {
        return -1.0;
    }
    if (r_eff <= prof.holder_radius_mm + 1e-5) {
        return prof.stickout_length_mm;
    }
    let dr = max(prof.holder_body_radius_mm - prof.holder_radius_mm, 1e-6);
    let frac = clamp((r_eff - prof.holder_radius_mm) / dr, 0.0, 1.0);
    return prof.holder_cone_z0_mm + frac * (prof.holder_cone_z1_mm - prof.holder_cone_z0_mm);
}

fn solve_oriented_holder_cyl(
    a: f32,
    b: f32,
    c: f32,
    h0: f32,
    d_dot_s: f32,
    radius: f32,
    h_lo: f32,
    h_hi: f32,
) -> RayInterval {
    let miss = RayInterval(false, 0.0, 0.0);
    if (radius <= 1e-6 || h_hi <= h_lo + 1e-6) {
        return miss;
    }
    var w_lo: f32 = -1e6;
    var w_hi: f32 = 1e6;
    let c_eff = c - radius * radius;
    if (a <= 1e-10) {
        if (c_eff > 0.0) {
            return miss;
        }
    } else {
        let disc = b * b - a * c_eff;
        if (disc < 0.0) {
            return miss;
        }
        let sd = sqrt(disc);
        w_lo = (-b - sd) / a;
        w_hi = (-b + sd) / a;
    }
    if (abs(d_dot_s) <= 1e-10) {
        if (h0 < h_lo || (h_hi < 1e8 && h0 > h_hi)) {
            return miss;
        }
    } else if (h_hi >= 1e8) {
        let t0 = (h_lo - h0) / d_dot_s;
        if (d_dot_s > 0.0) {
            w_lo = max(w_lo, t0);
        } else {
            w_hi = min(w_hi, t0);
        }
    } else {
        let t0 = (h_lo - h0) / d_dot_s;
        let t1 = (h_hi - h0) / d_dot_s;
        w_lo = max(w_lo, min(t0, t1));
        w_hi = min(w_hi, max(t0, t1));
    }
    if (w_hi > w_lo + 1e-5) {
        return RayInterval(true, w_lo, w_hi);
    }
    return miss;
}

fn solve_oriented_holder_cone(
    a: f32,
    b: f32,
    c: f32,
    h0: f32,
    d_dot_s: f32,
    r0: f32,
    r1: f32,
    h_lo: f32,
    h_hi: f32,
) -> RayInterval {
    let miss = RayInterval(false, 0.0, 0.0);
    if (r0 <= 1e-6 || r1 <= 1e-6 || h_hi <= h_lo + 1e-6) {
        return miss;
    }
    let m = (r1 - r0) / (h_hi - h_lo);
    if (abs(d_dot_s) <= 1e-10) {
        if (h0 < h_lo || h0 > h_hi) {
            return miss;
        }
        let r_const = max(r0 + m * (h0 - h_lo), 0.0);
        return solve_oriented_holder_cyl(a, b, c, h0, d_dot_s, r_const, h_lo, h_hi);
    }
    let t0 = (h_lo - h0) / d_dot_s;
    let t1 = (h_hi - h0) / d_dot_s;
    let s_lo = min(t0, t1);
    let s_hi = max(t0, t1);
    if (s_hi <= s_lo + 1e-6) {
        return miss;
    }
    let r_at_0 = r0 + m * (h0 - h_lo);
    let dr_dw = m * d_dot_s;
    let qa = a - dr_dw * dr_dw;
    let qb = b - r_at_0 * dr_dw;
    let qc = c - r_at_0 * r_at_0;
    var w_lo = s_lo;
    var w_hi = s_hi;
    if (qa > 1e-10) {
        let disc = qb * qb - qa * qc;
        if (disc < 0.0) {
            return miss;
        }
        let sd = sqrt(disc);
        w_lo = max(s_lo, (-qb - sd) / qa);
        w_hi = min(s_hi, (-qb + sd) / qa);
    } else if (qa < -1e-10) {
        let disc = qb * qb - qa * qc;
        if (disc > 0.0) {
            let sd = sqrt(disc);
            let root_lo = (-qb + sd) / qa;
            let root_hi = (-qb - sd) / qa;
            if (dr_dw > 0.0) {
                w_lo = max(s_lo, root_hi);
            } else {
                w_hi = min(s_hi, root_lo);
            }
        }
    } else if (qb > 1e-10) {
        w_hi = min(s_hi, -qc / (2.0 * qb));
    } else if (qb < -1e-10) {
        w_lo = max(s_lo, -qc / (2.0 * qb));
    } else if (qc > 0.0) {
        return miss;
    }
    if (w_hi > w_lo + 1e-5) {
        return RayInterval(true, w_lo, w_hi);
    }
    return miss;
}

fn holder_axial_pen_at(
    r: f32,
    a: f32,
    b: f32,
    c: f32,
    h0: f32,
    d_dot_s: f32,
    prof: GpuToolProfile,
) -> f32 {
    let rho = sqrt(max(a * r * r + 2.0 * b * r + c, 0.0));
    let min_dz = holder_min_dz_for_radius(prof, rho);
    if (min_dz < 0.0) {
        return 0.0;
    }
    return (h0 + r * d_dot_s) - min_dz;
}

fn eval_cylindrical_holder_excess(
    a: f32,
    b: f32,
    c: f32,
    h0: f32,
    d_dot_s: f32,
    r_cur: f32,
    prof: GpuToolProfile,
) -> f32 {
    var total_rad_ov: f32 = 0.0;
    var max_axial_pen: f32 = 0.0;
    for (var z: u32 = 0u; z < 3u; z = z + 1u) {
        var iv: RayInterval;
        if (z == 0u) {
            iv = solve_oriented_holder_cyl(
                a, b, c, h0, d_dot_s,
                prof.holder_radius_mm, prof.stickout_length_mm, prof.holder_cone_z0_mm,
            );
        } else if (z == 1u) {
            iv = solve_oriented_holder_cone(
                a, b, c, h0, d_dot_s,
                prof.holder_radius_mm, prof.holder_body_radius_mm,
                prof.holder_cone_z0_mm, prof.holder_cone_z1_mm,
            );
        } else {
            iv = solve_oriented_holder_cyl(
                a, b, c, h0, d_dot_s,
                prof.holder_body_radius_mm, prof.holder_cone_z1_mm, 1e9,
            );
        }
        if (iv.valid) {
            let lo = max(iv.lo, 0.0);
            let hi = min(iv.hi, r_cur);
            if (hi > lo + 1e-5) {
                total_rad_ov = total_rad_ov + (hi - lo);
                let mid = 0.5 * (lo + hi);
                max_axial_pen = max(max_axial_pen, holder_axial_pen_at(lo, a, b, c, h0, d_dot_s, prof));
                max_axial_pen = max(max_axial_pen, holder_axial_pen_at(mid, a, b, c, h0, d_dot_s, prof));
                max_axial_pen = max(max_axial_pen, holder_axial_pen_at(hi, a, b, c, h0, d_dot_s, prof));
            }
        }
    }
    return min(total_rad_ov, max_axial_pen);
}

fn eval_clearance(
    r: f32,
    v0: vec3<f32>,
    d_rad: vec3<f32>,
    spindle: vec3<f32>,
    prof: GpuToolProfile,
    r_cut: f32,
) -> f32 {
    let p_rel = v0 + d_rad * r;
    let h = dot(p_rel, spindle);
    let perp = p_rel - spindle * h;
    let rho = min(length(perp), r_cut);
    let env_dz = eval_profile_dz(prof, rho);
    if (env_dz < 0.0) {
        return -1e30;
    }
    return h - env_dz;
}

@compute @workgroup_size(16, 16, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let it = gid.x;
    let iu = gid.y;
    let nu = u.dims.x;
    let ntheta = u.dims.y;
    if (iu >= nu || it >= ntheta) {
        return;
    }

    let tiles_theta = u.dims.z;
    let num_tiles = u.dims.w;
    let tile_id = wid.y * tiles_theta + wid.x;
    let start = tile_data[tile_id];
    let end = tile_data[tile_id + 1u];
    if (start >= end) {
        return;
    }

    let idx = iu * ntheta + it;
    var r_cur = r_stock[idx];
    if (r_cur <= 1e-4) {
        return;
    }
    var op_tag = last_op_idx[idx];
    let r_tgt = r_target[idx];
    var cell_mutated = false;

    let e1 = u.e1_and_u_min.xyz;
    let u_min = u.e1_and_u_min.w;
    let e2 = u.e2_and_du.xyz;
    let du = u.e2_and_du.w;
    let u_vec = u.u_vec_and_dtheta.xyz;
    let dtheta = u.u_vec_and_dtheta.w;
    let u_center = u.params.x;
    let pol = u.params.y;

    let u_coord = u_min + (f32(iu) + 0.5) * du;
    let axis_pt_rel = u_vec * (u_coord - u_center);
    let theta = f32(it) * dtheta;
    let d_rad = e1 * cos(theta) + e2 * (sin(theta) * pol);

    let list_base = num_tiles + 1u;

    for (var k: u32 = start; k < end; k = k + 1u) {
        if (r_cur <= 1e-4) {
            break;
        }
        let p_idx = tile_data[list_base + k];
        let pose = poses[p_idx];
        let prof = profiles[pose.info.y];
        let flags = pose.info.z;
        let verify = (flags & POSE_FLAG_VERIFY) != 0u;
        let is_rapid = (flags & POSE_FLAG_RAPID) != 0u;
        let pose_index = pose.info.w;

        let tip_part_rel = pose.tip_and_rapid_tol.xyz;
        let spindle = pose.spindle_and_gouge_tol.xyz;

        let v0 = axis_pt_rel - tip_part_rel;
        let h0 = dot(v0, spindle);
        let d_dot_s = dot(d_rad, spindle);

        // Cancellation-free orthogonal projections for quadratic cylinder intersection
        let v0_perp = v0 - spindle * h0;
        let d_perp = d_rad - spindle * d_dot_s;
        let a = max(dot(d_perp, d_perp), 0.0);
        let b = dot(v0_perp, d_perp);
        let c = max(dot(v0_perp, v0_perp), 0.0);

        let r_cut = max(prof.cutting_radius_mm, 0.05);

        // Rule 4: Full collet nut + tapered holder cone + 1.25x upper body collision
        if (verify && (flags & POSE_FLAG_CHECK_HOLDER) != 0u) {
            let excess = eval_cylindrical_holder_excess(a, b, c, h0, d_dot_s, r_cur, prof);
            if (excess > 0.05) {
                record_violation(SLOT_HOLDER, excess, pose_index);
            }
        }

        // Cutter cylinder interval
        let c_int = solve_cylinder_ray_interval(a, b, c, r_cut);
        if (!c_int.valid || c_int.hi <= 0.0 || c_int.lo >= r_cur || c_int.hi < r_cur - 1e-4) {
            continue;
        }
        let r_enter = min(r_cur, c_int.hi);
        let r_exit = max(c_int.lo, 0.0);
        if (r_enter <= r_exit + 1e-6) {
            continue;
        }

        let c_enter = eval_clearance(r_enter, v0, d_rad, spindle, prof, r_cut);
        if (c_enter <= 1e-5) {
            continue;
        }

        let c_exit = eval_clearance(r_exit, v0, d_rad, spindle, prof, r_cut);
        var r_new: f32;
        if (c_exit >= 0.0) {
            r_new = r_exit;
        } else if (prof.shape_kind == SHAPE_FLAT && d_dot_s > 1e-6) {
            r_new = clamp(-h0 / d_dot_s, r_exit, r_enter);
        } else {
            var lo = r_exit;
            if (prof.shape_kind != SHAPE_BALL
                && prof.shape_kind != SHAPE_TAPERED_BALL
                && prof.shape_kind != SHAPE_LOLLIPOP
                && d_dot_s > 1e-6) {
                lo = min(max(r_exit, -h0 / d_dot_s), r_enter);
            }
            var hi = r_enter;
            for (var iter: u32 = 0u; iter < 11u; iter = iter + 1u) {
                let mid = 0.5 * (lo + hi);
                if (eval_clearance(mid, v0, d_rad, spindle, prof, r_cut) >= 0.0) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            r_new = hi;
        }

        if (r_new < r_cur - 1e-5) {
            if (verify) {
                let cut_depth = r_cur - r_new;
                if (cut_depth > 0.02) {
                    let h_enter = h0 + r_enter * d_dot_s;
                    if (h_enter > prof.effective_reach_mm + 0.05) {
                        record_violation(SLOT_FLUTE, h_enter - prof.effective_reach_mm, pose_index);
                    }
                }
                if (is_rapid && cut_depth > pose.tip_and_rapid_tol.w) {
                    record_violation(SLOT_RAPID, cut_depth, pose_index);
                }
                if (r_tgt >= 0.0 && r_new < r_tgt - pose.spindle_and_gouge_tol.w) {
                    record_violation(SLOT_GOUGE, r_tgt - r_new, pose_index);
                }
            }

            r_cur = max(r_new, 0.0);
            op_tag = pose.info.x;
            cell_mutated = true;
        }
    }

    if (cell_mutated) {
        r_stock[idx] = r_cur;
        last_op_idx[idx] = op_tag;
        atomicStore(&violations.words[WORD_MUTATED], 1u);
    }
}
