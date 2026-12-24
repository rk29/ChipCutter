//! Pure-Rust cylindrical hole and boss fitting for triangle mesh feature extraction.
//!
//! Uses smooth-adjacent coplanar patch clustering in the `[1.5°, 38°]` dihedral band,
//! tangent flat-wall exclusion (so rounded-end bars separate cleanly from flat side walls),
//! 3×3 symmetric Jacobi normal-covariance eigendecomposition for axis recovery, cardinal axis
//! snapping (`0.15°`), and Kåsa algebraic initialization followed by 3-iteration Gauss-Newton
//! geometric circle refinement.

use std::collections::{HashMap, HashSet, VecDeque};

use chip_math::DVec3;

use crate::mesh::TriangleMeshBody;

use super::features::{CoplanarPatch, MeshAdjacency};

/// Minimum dihedral angle (degrees) between adjacent coplanar strips considered curved.
pub(crate) const SMOOTH_MIN_DEG: f64 = 1.5;
/// Maximum dihedral angle (degrees) between adjacent strips belonging to the same smooth cylinder.
pub(crate) const SMOOTH_MAX_DEG: f64 = 38.0;
/// Cardinal axis snapping tolerance (`0.15°`).
pub(crate) const CARDINAL_SNAP_DEG: f64 = 0.15;

/// Minimum angular sweep (degrees) required to classify a curved strip cluster as a cylinder.
const MIN_CYLINDER_SWEEP_DEG: f64 = 35.0;
/// Minimum radius (mm) accepted for an analytic cylinder feature.
const MIN_CYLINDER_RADIUS_MM: f64 = 0.25;
/// Maximum radius (mm) accepted for an analytic cylinder feature.
const MAX_CYLINDER_RADIUS_MM: f64 = 5_000.0;
/// Minimum axial height (mm) accepted for a cylinder feature.
const MIN_CYLINDER_HEIGHT_MM: f64 = 0.10;

/// Result of a 2D circle fit `(center_x, center_y, radius, rms_err, max_err)`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CircleFit2D {
    pub cx: f64,
    pub cy: f64,
    pub radius: f64,
    pub rms_err: f64,
    pub max_err: f64,
}

/// Validated cylindrical feature fitted to a cluster of coplanar strips.
#[derive(Debug, Clone)]
pub(crate) struct FittedCylinder {
    pub patch_indices: Vec<usize>,
    pub axis_origin_mm: DVec3,
    pub axis_dir: DVec3,
    pub radius_mm: f64,
    pub is_internal: bool,
    pub z_min_mm: f64,
    pub z_max_mm: f64,
}

/// Snaps `dir` to an exact cardinal axis (`±X`, `±Y`, `±Z`) if within `tol_deg` degrees.
pub(crate) fn snap_cardinal_direction(dir: DVec3, tol_deg: f64) -> DVec3 {
    let u = dir.normalize_or_zero();
    if u.length_squared() < 0.5 {
        return DVec3::Z;
    }
    let min_cos = tol_deg.to_radians().cos();
    for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
        let dot = u.dot(axis);
        if dot.abs() >= min_cos {
            return if dot >= 0.0 { axis } else { -axis };
        }
    }
    u
}

/// Canonicalizes an undirected axis sign deterministically (positive dominant component).
pub(crate) fn canonicalize_axis_sign(dir: DVec3) -> DVec3 {
    let u = dir.normalize_or_zero();
    if u.length_squared() < 0.5 {
        return DVec3::Z;
    }
    let ax = u.x.abs();
    let ay = u.y.abs();
    let az = u.z.abs();
    if az >= ax && az >= ay {
        if u.z < 0.0 { -u } else { u }
    } else if ay >= ax {
        if u.y < 0.0 { -u } else { u }
    } else if u.x < 0.0 {
        -u
    } else {
        u
    }
}

/// Builds a deterministic right-handed orthonormal basis `(e1, e2)` perpendicular to unit `axis`.
pub(crate) fn orthonormal_basis_from_axis(axis: DVec3) -> (DVec3, DVec3) {
    let u = axis.normalize_or_zero();
    let ref_v = if u.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
    let e1 = ref_v.cross(u).normalize_or_zero();
    let e2 = u.cross(e1).normalize_or_zero();
    (e1, e2)
}

/// Solves a 3×3 linear system `a * x = b` via Gaussian elimination with partial pivoting.
pub(crate) fn solve_3x3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let mut pivot_row = col;
        let mut pivot_val = a[col][col].abs();
        for (row, rdata) in a.iter().enumerate().skip(col + 1) {
            let v = rdata[col].abs();
            if v > pivot_val {
                pivot_val = v;
                pivot_row = row;
            }
        }
        if !pivot_val.is_finite() || pivot_val < 1e-18 {
            return None;
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
            b.swap(col, pivot_row);
        }
        let inv_piv = 1.0 / a[col][col];
        for row in (col + 1)..3 {
            let factor = a[row][col] * inv_piv;
            a[row][col] = 0.0;
            for k in (col + 1)..3 {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }

    let mut x = [0.0_f64; 3];
    for i in (0..3).rev() {
        let mut sum = b[i];
        for j in (i + 1)..3 {
            sum -= a[i][j] * x[j];
        }
        let diag = a[i][i];
        if !diag.is_finite() || diag.abs() < 1e-18 {
            return None;
        }
        x[i] = sum / diag;
    }
    if x.iter().all(|v| v.is_finite()) {
        Some(x)
    } else {
        None
    }
}

/// Pure-Rust 3×3 symmetric Jacobi eigendecomposition.
///
/// Returns `(eigenvalues, eigenvectors)` sorted in ascending order of eigenvalue (`λ0 <= λ1 <= λ2`).
pub(crate) fn symmetric_jacobi_3x3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [DVec3; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    for _ in 0..30 {
        let mut max_off = 0.0_f64;
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let apq = a[p][q];
            max_off = max_off.max(apq.abs());
            if apq.abs() <= 1e-15 {
                continue;
            }
            let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 {
                1.0 / (tau + (1.0 + tau * tau).sqrt())
            } else {
                -1.0 / (-tau + (1.0 + tau * tau).sqrt())
            };
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;

            let app = a[p][p];
            let aqq = a[q][q];
            a[p][p] = app - t * apq;
            a[q][q] = aqq + t * apq;
            a[p][q] = 0.0;
            a[q][p] = 0.0;

            for r in 0..3 {
                if r != p && r != q {
                    let arp = a[r][p];
                    let arq = a[r][q];
                    a[r][p] = c * arp - s * arq;
                    a[p][r] = a[r][p];
                    a[r][q] = s * arp + c * arq;
                    a[q][r] = a[r][q];
                }
            }
            for row in &mut v {
                let vrp = row[p];
                let vrq = row[q];
                row[p] = c * vrp - s * vrq;
                row[q] = s * vrp + c * vrq;
            }
        }
        if max_off <= 1e-14 {
            break;
        }
    }

    let mut pairs = [
        (a[0][0], DVec3::new(v[0][0], v[1][0], v[2][0])),
        (a[1][1], DVec3::new(v[0][1], v[1][1], v[2][1])),
        (a[2][2], DVec3::new(v[0][2], v[1][2], v[2][2])),
    ];
    pairs.sort_by(|lhs, rhs| lhs.0.total_cmp(&rhs.0));

    (
        [pairs[0].0, pairs[1].0, pairs[2].0],
        [
            pairs[0].1.normalize_or_zero(),
            pairs[1].1.normalize_or_zero(),
            pairs[2].1.normalize_or_zero(),
        ],
    )
}

/// Fits a 2D circle to `pts` using Kåsa algebraic initialization followed by 3 iterations of
/// Gauss-Newton nonlinear geometric refinement.
pub(crate) fn fit_circle_2d(pts: &[(f64, f64)]) -> Option<CircleFit2D> {
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len() as f64;
    let mut mx = 0.0_f64;
    let mut my = 0.0_f64;
    for &(x, y) in pts {
        mx += x;
        my += y;
    }
    mx /= n;
    my /= n;

    // 1. Kåsa algebraic fit in mean-centered coordinates:
    //    minimize Σ (px^2 + py^2 - 2*a*px - 2*b*py - c)^2
    let mut s_xx = 0.0_f64;
    let mut s_xy = 0.0_f64;
    let mut s_yy = 0.0_f64;
    let mut s_x = 0.0_f64;
    let mut s_y = 0.0_f64;
    let mut b0 = 0.0_f64;
    let mut b1 = 0.0_f64;
    let mut b2 = 0.0_f64;

    for &(x, y) in pts {
        let px = x - mx;
        let py = y - my;
        let r2 = px * px + py * py;
        s_xx += px * px;
        s_xy += px * py;
        s_yy += py * py;
        s_x += px;
        s_y += py;
        b0 += px * r2;
        b1 += py * r2;
        b2 += r2;
    }

    let kasa_m = [[s_xx, s_xy, s_x], [s_xy, s_yy, s_y], [s_x, s_y, n]];
    let sol = solve_3x3(kasa_m, [b0, b1, b2])?;
    let mut cx = 0.5 * sol[0];
    let mut cy = 0.5 * sol[1];
    let r_sq = cx * cx + cy * cy + sol[2];
    if !r_sq.is_finite() || r_sq <= 1e-12 {
        return None;
    }
    let mut radius = r_sq.sqrt();

    // 2. Three iterations of Gauss-Newton geometric refinement on Σ (d_i - r)^2
    for _ in 0..3 {
        let mut h = [[0.0_f64; 3]; 3];
        let mut g = [0.0_f64; 3];
        for &(x, y) in pts {
            let px = x - mx;
            let py = y - my;
            let dx = px - cx;
            let dy = py - cy;
            let d = dx.hypot(dy);
            if d < 1e-12 {
                continue;
            }
            let res = d - radius;
            let j = [-dx / d, -dy / d, -1.0];
            for r_idx in 0..3 {
                g[r_idx] += j[r_idx] * res;
                for c_idx in 0..3 {
                    h[r_idx][c_idx] += j[r_idx] * j[c_idx];
                }
            }
        }
        // Tiny diagonal damping prevents singularity on near-collinear subsets
        h[0][0] += 1e-12;
        h[1][1] += 1e-12;
        h[2][2] += 1e-12;
        let Some(delta) = solve_3x3(h, [-g[0], -g[1], -g[2]]) else {
            break;
        };
        if !delta[0].is_finite() || !delta[1].is_finite() || !delta[2].is_finite() {
            break;
        }
        cx += delta[0];
        cy += delta[1];
        radius += delta[2];
        if !radius.is_finite() || radius <= 1e-6 {
            return None;
        }
        if delta[0].hypot(delta[1]).hypot(delta[2]) < 1e-10 {
            break;
        }
    }

    let mut sum_sq = 0.0_f64;
    let mut max_err = 0.0_f64;
    for &(x, y) in pts {
        let px = x - mx;
        let py = y - my;
        let err = ((px - cx).hypot(py - cy) - radius).abs();
        sum_sq += err * err;
        if err > max_err {
            max_err = err;
        }
    }

    Some(CircleFit2D {
        cx: cx + mx,
        cy: cy + my,
        radius,
        rms_err: (sum_sq / n).sqrt(),
        max_err,
    })
}

/// Shared boundary metadata between two adjacent coplanar patches.
#[derive(Debug, Clone)]
struct PatchEdgeInfo {
    neighbor: usize,
    dihedral_rad: f64,
    ridge_dir: DVec3,
    ridge_ref: DVec3,
    shared_len: f64,
}

/// Detects cylindrical holes and bosses from Stage-2 coplanar patches, excluding tangent flat walls.
pub(crate) fn detect_cylindrical_patches(
    mesh: &TriangleMeshBody,
    adj: &MeshAdjacency,
    patches: &[CoplanarPatch],
    tri_patch: &[usize],
) -> Vec<FittedCylinder> {
    if patches.len() < 3 {
        return Vec::new();
    }

    let min_rad = SMOOTH_MIN_DEG.to_radians();
    let max_rad = SMOOTH_MAX_DEG.to_radians();

    // 1. Build patch-to-patch shared boundary descriptors for smooth neighbors (`[1.5°, 38°]`).
    let smooth_adj = build_smooth_patch_adjacency(mesh, adj, patches, tri_patch, min_rad, max_rad);

    // 2. Compute each patch's width perpendicular to each smooth ridge edge and apply Layer A
    //    tangent flat-wall gate so flat side walls (e.g. rounded bar or filleted pocket) do not
    //    bridge separate cylindrical arcs or bias cylinder clustering.
    let mut allowed_adj: Vec<Vec<usize>> = vec![Vec::new(); patches.len()];
    let mut patch_edge_widths: Vec<HashMap<usize, f64>> = vec![HashMap::new(); patches.len()];

    for (pi, edges) in smooth_adj.iter().enumerate() {
        for e in edges {
            let w = compute_patch_width_from_ridge(mesh, &patches[pi], e.ridge_ref, e.ridge_dir);
            patch_edge_widths[pi].insert(e.neighbor, w);
        }
    }

    for (pi, edges) in smooth_adj.iter().enumerate() {
        for e in edges {
            let qi = e.neighbor;
            if qi <= pi {
                continue;
            }
            let w_p = patch_edge_widths[pi].get(&qi).copied().unwrap_or(0.0);
            let w_q = patch_edge_widths[qi].get(&pi).copied().unwrap_or(0.0);
            if is_tangent_flat_wall_jump(pi, w_p, qi, w_q, &smooth_adj, &patch_edge_widths) {
                continue;
            }
            allowed_adj[pi].push(qi);
            allowed_adj[qi].push(pi);
        }
    }
    for nbrs in &mut allowed_adj {
        nbrs.sort_unstable();
        nbrs.dedup();
    }

    // 3. Connected-component clustering over smooth non-flat-wall edges, then fit & validate.
    let mut visited = vec![false; patches.len()];
    let mut claimed = vec![false; patches.len()];
    let mut cylinders: Vec<FittedCylinder> = Vec::new();

    for seed in 0..patches.len() {
        if visited[seed] || allowed_adj[seed].is_empty() {
            continue;
        }
        let mut component = Vec::new();
        let mut queue = VecDeque::new();
        visited[seed] = true;
        queue.push_back(seed);
        while let Some(cur) = queue.pop_front() {
            component.push(cur);
            for &nbr in &allowed_adj[cur] {
                if !visited[nbr] {
                    visited[nbr] = true;
                    queue.push_back(nbr);
                }
            }
        }
        component.sort_unstable();
        if component.len() < 3 {
            continue;
        }

        if let Some(mut cyl) = fit_cylinder_to_patch_cluster(mesh, patches, &component) {
            for &pi in &cyl.patch_indices {
                claimed[pi] = true;
            }
            // Post-fit tiny-sliver absorption: reclaim any narrow seam sliver adjacent to this
            // cylinder whose vertices all sit tightly on the fitted cylinder surface.
            absorb_adjacent_cylinder_slivers(mesh, patches, &smooth_adj, &mut claimed, &mut cyl);
            cylinders.push(cyl);
        }
    }

    cylinders
}

/// Builds smooth patch adjacency (`min_rad <= dihedral <= max_rad`) with longest-ridge direction.
fn build_smooth_patch_adjacency(
    mesh: &TriangleMeshBody,
    adj: &MeshAdjacency,
    patches: &[CoplanarPatch],
    tri_patch: &[usize],
    min_rad: f64,
    max_rad: f64,
) -> Vec<Vec<PatchEdgeInfo>> {
    // Accumulate shared boundary edge vectors per unordered patch pair `(p_lo, p_hi)`.
    struct PairAccum {
        len_sum: f64,
        best_seg_len: f64,
        best_dir: DVec3,
        best_ref: DVec3,
    }
    let mut pair_map: HashMap<(usize, usize), PairAccum> = HashMap::new();

    for (ti, tri) in mesh.triangles.iter().enumerate() {
        let p_a = tri_patch[ti];
        let verts = tri.indices;
        let edges = [
            (verts[0], verts[1]),
            (verts[1], verts[2]),
            (verts[2], verts[0]),
        ];
        for (e_idx, (u, v)) in edges.into_iter().enumerate() {
            let Some(nbr_ti) = adj.tri_neighbors[ti][e_idx] else {
                continue;
            };
            if nbr_ti <= ti {
                continue;
            }
            let p_b = tri_patch[nbr_ti];
            if p_a == p_b {
                continue;
            }
            let key = if p_a < p_b { (p_a, p_b) } else { (p_b, p_a) };
            let pu = mesh.vertices_mm[u as usize];
            let pv = mesh.vertices_mm[v as usize];
            let seg = pv - pu;
            let seg_len = seg.length();
            if seg_len <= 1e-9 {
                continue;
            }
            let entry = pair_map.entry(key).or_insert(PairAccum {
                len_sum: 0.0,
                best_seg_len: 0.0,
                best_dir: DVec3::Z,
                best_ref: pu,
            });
            entry.len_sum += seg_len;
            if seg_len > entry.best_seg_len {
                entry.best_seg_len = seg_len;
                entry.best_dir = seg / seg_len;
                entry.best_ref = pu;
            }
        }
    }

    let mut out: Vec<Vec<PatchEdgeInfo>> = vec![Vec::new(); patches.len()];
    let mut sorted_pairs: Vec<((usize, usize), PairAccum)> = pair_map.into_iter().collect();
    sorted_pairs.sort_by_key(|(k, _)| *k);

    for ((p_lo, p_hi), acc) in sorted_pairs {
        let cos_d = patches[p_lo]
            .normal
            .dot(patches[p_hi].normal)
            .clamp(-1.0, 1.0);
        let dihedral = cos_d.acos();
        if dihedral < min_rad || dihedral > max_rad {
            continue;
        }
        out[p_lo].push(PatchEdgeInfo {
            neighbor: p_hi,
            dihedral_rad: dihedral,
            ridge_dir: acc.best_dir,
            ridge_ref: acc.best_ref,
            shared_len: acc.len_sum,
        });
        out[p_hi].push(PatchEdgeInfo {
            neighbor: p_lo,
            dihedral_rad: dihedral,
            ridge_dir: acc.best_dir,
            ridge_ref: acc.best_ref,
            shared_len: acc.len_sum,
        });
    }

    out
}

/// Computes maximum perpendicular width of `patch` away from the shared ridge line in `patch`'s plane.
fn compute_patch_width_from_ridge(
    mesh: &TriangleMeshBody,
    patch: &CoplanarPatch,
    ridge_ref: DVec3,
    ridge_dir: DVec3,
) -> f64 {
    let perp = patch.normal.cross(ridge_dir).normalize_or_zero();
    if perp.length_squared() < 0.25 {
        return patch.aabb.diagonal();
    }
    let mut max_w = 0.0_f64;
    for &ti in &patch.triangles {
        for &vi in &mesh.triangles[ti].indices {
            let p = mesh.vertices_mm[vi as usize];
            let d = (p - ridge_ref).dot(perp).abs();
            if d > max_w {
                max_w = d;
            }
        }
    }
    max_w
}

/// Layer-A tangent flat-wall exclusion: returns `true` when one side of the smooth edge is a
/// wide flat wall attached tangentially to a narrow curved cylinder strip.
fn is_tangent_flat_wall_jump(
    pi: usize,
    w_p: f64,
    qi: usize,
    w_q: f64,
    smooth_adj: &[Vec<PatchEdgeInfo>],
    widths: &[HashMap<usize, f64>],
) -> bool {
    let (narrow_idx, w_narrow, w_wide) = if w_p >= w_q {
        (qi, w_q, w_p)
    } else {
        (pi, w_p, w_q)
    };
    let wide_idx = if narrow_idx == qi { pi } else { qi };

    if w_narrow <= 1e-6 || w_wide <= 0.5 {
        return false;
    }
    let ratio = w_wide / w_narrow;
    if ratio <= 2.2 {
        return false;
    }
    if ratio > 3.5 {
        return true;
    }

    // For moderate jumps `(2.2, 3.5]`, confirm that the narrower patch belongs to a sequence of
    // similarly-sized strips (proving `wide_idx` is a sudden flat-wall transition, not a seam sliver).
    let narrow_has_peer = smooth_adj[narrow_idx].iter().any(|e| {
        if e.neighbor == wide_idx {
            return false;
        }
        let w_peer = widths[e.neighbor].get(&narrow_idx).copied().unwrap_or(0.0);
        w_peer > 1e-6 && (w_peer / w_narrow).max(w_narrow / w_peer) <= 2.0
    });
    if narrow_has_peer {
        return true;
    }

    // Also compare implied local radii across the shared ridge: at a flat-to-cylinder tangent
    // junction, dihedral `α ≈ β / 2` while `w_wide > w_narrow`, so `(w_wide / α) / (w_narrow / β)`
    // jumps dramatically.
    let shared_alpha = smooth_adj[narrow_idx]
        .iter()
        .find(|e| e.neighbor == wide_idx)
        .map_or(0.0, |e| e.dihedral_rad);
    let peer_beta = smooth_adj[narrow_idx]
        .iter()
        .filter(|e| e.neighbor != wide_idx && e.shared_len > 1e-4)
        .map(|e| e.dihedral_rad)
        .fold(0.0_f64, f64::max);
    if shared_alpha > 1e-4 && peer_beta > 1e-4 {
        let r_wide = w_wide / shared_alpha;
        let r_narrow = w_narrow / peer_beta;
        if r_wide > 3.0 * r_narrow {
            return true;
        }
    }

    false
}

/// Fits and validates a cylinder to `initial_patches` with Layer-B outlier pruning & refit.
fn fit_cylinder_to_patch_cluster(
    mesh: &TriangleMeshBody,
    patches: &[CoplanarPatch],
    initial_patches: &[usize],
) -> Option<FittedCylinder> {
    let mut active: Vec<usize> = initial_patches.to_vec();

    for attempt in 0..3 {
        if active.len() < 3 {
            return None;
        }
        let axis_dir = estimate_cylinder_axis(patches, &active)?;
        let (e1, e2) = orthonormal_basis_from_axis(axis_dir);

        // Collect unique welded vertices for circle fit and axial bounds
        let mut vert_set: HashSet<u32> = HashSet::new();
        let mut pts_2d: Vec<(f64, f64)> = Vec::new();
        let mut z_min = f64::INFINITY;
        let mut z_max = f64::NEG_INFINITY;

        for &pi in &active {
            for &ti in &patches[pi].triangles {
                for &vi in &mesh.triangles[ti].indices {
                    if vert_set.insert(vi) {
                        let p = mesh.vertices_mm[vi as usize];
                        pts_2d.push((p.dot(e1), p.dot(e2)));
                        let z = p.dot(axis_dir);
                        z_min = z_min.min(z);
                        z_max = z_max.max(z);
                    }
                }
            }
        }

        if !z_min.is_finite() || !z_max.is_finite() || (z_max - z_min) < MIN_CYLINDER_HEIGHT_MM {
            return None;
        }

        let fit = fit_circle_2d(&pts_2d)?;
        if fit.radius < MIN_CYLINDER_RADIUS_MM || fit.radius > MAX_CYLINDER_RADIUS_MM {
            return None;
        }

        let max_tol = (0.015 * fit.radius).clamp(0.03, 0.15);
        let rms_tol = (0.005 * fit.radius).clamp(0.01, 0.05);
        let max_axial_normal = 4.5_f64.to_radians().sin();
        let min_radial_align = 24.0_f64.to_radians().cos();

        let axis_origin_mm = e1 * fit.cx + e2 * fit.cy + axis_dir * (0.5 * (z_min + z_max));

        // Evaluate per-patch radial error & normal alignment (Layer-B flat-wall/outlier pruning).
        let mut outliers: Vec<usize> = Vec::new();
        for &pi in &active {
            let p = &patches[pi];
            if p.normal.dot(axis_dir).abs() > max_axial_normal {
                outliers.push(pi);
                continue;
            }
            let r_vec =
                (p.origin - axis_origin_mm) - axis_dir * (p.origin - axis_origin_mm).dot(axis_dir);
            let r_hat = r_vec.normalize_or_zero();
            if r_hat.length_squared() < 0.5 || p.normal.dot(r_hat).abs() < min_radial_align {
                outliers.push(pi);
                continue;
            }
            let mut p_max_err = 0.0_f64;
            for &ti in &p.triangles {
                for &vi in &mesh.triangles[ti].indices {
                    let v = mesh.vertices_mm[vi as usize];
                    let err = ((v.dot(e1) - fit.cx).hypot(v.dot(e2) - fit.cy) - fit.radius).abs();
                    if err > p_max_err {
                        p_max_err = err;
                    }
                }
            }
            if p_max_err > max_tol {
                outliers.push(pi);
            }
        }

        if !outliers.is_empty() {
            if attempt < 2 && active.len() - outliers.len() >= 3 {
                let out_set: HashSet<usize> = outliers.into_iter().collect();
                active.retain(|pi| !out_set.contains(pi));
                continue;
            }
            return None;
        }

        if fit.max_err > max_tol || fit.rms_err > rms_tol {
            return None;
        }

        // Verify angular sweep around cylinder axis >= 35°
        let sweep_rad = compute_angular_sweep_rad(&pts_2d, fit.cx, fit.cy);
        if sweep_rad < MIN_CYLINDER_SWEEP_DEG.to_radians() {
            return None;
        }

        // Classify internal (bore) vs external (boss/fillet) with >= 90% area sign agreement
        let mut pos_area = 0.0_f64;
        let mut neg_area = 0.0_f64;
        for &pi in &active {
            for &ti in &patches[pi].triangles {
                let tri = &mesh.triangles[ti];
                let v0 = mesh.vertices_mm[tri.indices[0] as usize];
                let v1 = mesh.vertices_mm[tri.indices[1] as usize];
                let v2 = mesh.vertices_mm[tri.indices[2] as usize];
                let area = 0.5 * (v1 - v0).cross(v2 - v0).length();
                let c = (v0 + v1 + v2) / 3.0;
                let rel = c - axis_origin_mm;
                let radial = rel - axis_dir * rel.dot(axis_dir);
                let r_hat = radial.normalize_or_zero();
                if r_hat.length_squared() < 0.5 {
                    continue;
                }
                if tri.normal.dot(r_hat) >= 0.0 {
                    pos_area += area;
                } else {
                    neg_area += area;
                }
            }
        }
        let total_area = pos_area + neg_area;
        if total_area <= 1e-9 || pos_area.max(neg_area) / total_area < 0.90 {
            return None;
        }
        let is_internal = neg_area > pos_area;

        return Some(FittedCylinder {
            patch_indices: active,
            axis_origin_mm,
            axis_dir,
            radius_mm: fit.radius,
            is_internal,
            z_min_mm: z_min,
            z_max_mm: z_max,
        });
    }

    None
}

/// Estimates cylinder axis direction via 3×3 symmetric Jacobi eigendecomposition of the clamped
/// area-weighted normal-covariance matrix, followed by `0.15°` cardinal axis snapping.
fn estimate_cylinder_axis(patches: &[CoplanarPatch], active: &[usize]) -> Option<DVec3> {
    if active.len() < 3 {
        return None;
    }
    let mut areas: Vec<f64> = active.iter().map(|&pi| patches[pi].area).collect();
    areas.sort_by(f64::total_cmp);
    let median_area = areas[areas.len() / 2].max(1e-6);
    let cap_area = median_area * 2.5;

    let mut cov = [[0.0_f64; 3]; 3];
    for &pi in active {
        let p = &patches[pi];
        let w = p.area.clamp(1e-6, cap_area);
        let n = [p.normal.x, p.normal.y, p.normal.z];
        for r in 0..3 {
            for c in 0..3 {
                cov[r][c] += w * n[r] * n[c];
            }
        }
    }

    let (evals, evecs) = symmetric_jacobi_3x3(cov);
    let trace = evals[0] + evals[1] + evals[2];
    if !trace.is_finite() || trace <= 1e-12 {
        return None;
    }

    // For a cylinder, normals are orthogonal to the axis (λ0 ≈ 0) and span a non-zero arc (λ1 > 0).
    if evals[0] / trace > 0.008 || evals[1] / trace < 0.005 {
        return None;
    }

    let raw_axis = canonicalize_axis_sign(evecs[0]);
    Some(canonicalize_axis_sign(snap_cardinal_direction(
        raw_axis,
        CARDINAL_SNAP_DEG,
    )))
}

/// Computes the total angular span `[0, 2π]` of projected 2D vertices around `(cx, cy)`.
fn compute_angular_sweep_rad(pts_2d: &[(f64, f64)], cx: f64, cy: f64) -> f64 {
    if pts_2d.len() < 2 {
        return 0.0;
    }
    let mut angles: Vec<f64> = pts_2d
        .iter()
        .map(|&(x, y)| (y - cy).atan2(x - cx))
        .collect();
    angles.sort_by(f64::total_cmp);

    let mut max_gap = 0.0_f64;
    for w in angles.windows(2) {
        let gap = w[1] - w[0];
        if gap > max_gap {
            max_gap = gap;
        }
    }
    if let (Some(&first), Some(&last)) = (angles.first(), angles.last()) {
        let wrap_gap = (first + std::f64::consts::TAU) - last;
        if wrap_gap > max_gap {
            max_gap = wrap_gap;
        }
    }
    (std::f64::consts::TAU - max_gap).clamp(0.0, std::f64::consts::TAU)
}

/// Absorbs narrow seam slivers adjacent to a validated cylinder whose vertices and normals match
/// the fitted cylinder within strict tolerance (without ever absorbing tangent flat walls).
fn absorb_adjacent_cylinder_slivers(
    mesh: &TriangleMeshBody,
    patches: &[CoplanarPatch],
    smooth_adj: &[Vec<PatchEdgeInfo>],
    claimed: &mut [bool],
    cyl: &mut FittedCylinder,
) {
    let (e1, e2) = orthonormal_basis_from_axis(cyl.axis_dir);
    let cx = cyl.axis_origin_mm.dot(e1);
    let cy = cyl.axis_origin_mm.dot(e2);
    let max_tol = (0.015 * cyl.radius_mm).clamp(0.03, 0.15);
    let max_axial_n = 4.5_f64.to_radians().sin();
    let min_rad_align = 20.0_f64.to_radians().cos();

    let mut frontier: Vec<usize> = cyl.patch_indices.clone();
    while let Some(cur) = frontier.pop() {
        for e in &smooth_adj[cur] {
            let nbr = e.neighbor;
            if claimed[nbr] {
                continue;
            }
            let p = &patches[nbr];
            if p.normal.dot(cyl.axis_dir).abs() > max_axial_n {
                continue;
            }
            let rel = p.origin - cyl.axis_origin_mm;
            let r_hat = (rel - cyl.axis_dir * rel.dot(cyl.axis_dir)).normalize_or_zero();
            if r_hat.length_squared() < 0.5 {
                continue;
            }
            let n_dot_r = p.normal.dot(r_hat);
            let sign_ok = if cyl.is_internal {
                n_dot_r <= -min_rad_align
            } else {
                n_dot_r >= min_rad_align
            };
            if !sign_ok {
                continue;
            }
            let mut all_on_cyl = true;
            for &ti in &p.triangles {
                for &vi in &mesh.triangles[ti].indices {
                    let v = mesh.vertices_mm[vi as usize];
                    let z = v.dot(cyl.axis_dir);
                    if z < cyl.z_min_mm - 0.05 || z > cyl.z_max_mm + 0.05 {
                        all_on_cyl = false;
                        break;
                    }
                    let err = ((v.dot(e1) - cx).hypot(v.dot(e2) - cy) - cyl.radius_mm).abs();
                    if err > max_tol {
                        all_on_cyl = false;
                        break;
                    }
                }
                if !all_on_cyl {
                    break;
                }
            }
            if all_on_cyl {
                claimed[nbr] = true;
                cyl.patch_indices.push(nbr);
                frontier.push(nbr);
            }
        }
    }
    cyl.patch_indices.sort_unstable();
}
