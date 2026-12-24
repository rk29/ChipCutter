//! Procedural STEP B-Rep and watertight binary STL geometry builders for Phase 52 BDD scenarios
//! (vertical-face open pocketing and STL 2.5D feature extraction & CAM synergy).

use std::{
    f64::consts::{PI, TAU},
    fmt::Write as _,
};

use chip_cad::encode_binary_stl;
use chip_math::DVec3;

struct StepWriter {
    s: String,
    next_id: usize,
}

impl StepWriter {
    fn new(name: &str) -> Self {
        let mut s = String::with_capacity(4096);
        let _ = writeln!(s, "ISO-10303-21;");
        let _ = writeln!(s, "HEADER;");
        let _ = writeln!(s, "FILE_DESCRIPTION(('p52 bdd solid'),'2;1');");
        let _ = writeln!(s, "FILE_NAME('{name}','2026-01-01',(''),(''),'','','');");
        let _ = writeln!(s, "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));");
        let _ = writeln!(s, "ENDSEC;");
        let _ = writeln!(s, "DATA;");
        Self { s, next_id: 1 }
    }

    fn emit(&mut self, body: &str) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let _ = writeln!(self.s, "#{id} = {body};");
        id
    }

    fn header_preamble(&mut self, name: &str) -> (usize, usize, usize) {
        let app_ctx = self.emit("APPLICATION_CONTEXT('automotive_design')");
        let prod_ctx = self.emit(&format!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
        let prod = self.emit(&format!("PRODUCT('{name}','{name}','',(#{prod_ctx}))"));
        let pdf = self.emit(&format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
        let pdc = self.emit(&format!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"
        ));
        let pd = self.emit(&format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
        let pds = self.emit(&format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
        let lu = self.emit("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )");
        let au = self.emit("( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )");
        let su = self.emit("( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )");
        let unc = self.emit(&format!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#{lu},'distance_accuracy_value','')"
        ));
        let rep_ctx = self.emit(&format!(
            "( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc})) GLOBAL_UNIT_ASSIGNED_CONTEXT((#{lu},#{au},#{su})) REPRESENTATION_CONTEXT('Context3D','3D') )"
        ));
        let origin = self.emit("CARTESIAN_POINT('',(0.,0.,0.))");
        let dir_z = self.emit("DIRECTION('',(0.,0.,1.))");
        let dir_x = self.emit("DIRECTION('',(1.,0.,0.))");
        let world_ax = self.emit(&format!(
            "AXIS2_PLACEMENT_3D('',#{origin},#{dir_z},#{dir_x})"
        ));
        (pds, rep_ctx, world_ax)
    }

    fn line_edge(&mut self, va: usize, vb: usize, p0_id: usize, d: DVec3) -> usize {
        let u = d.normalize();
        let dir = self.emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            u.x, u.y, u.z
        ));
        let vec_id = self.emit(&format!("VECTOR('',#{dir},1.0)"));
        let line_id = self.emit(&format!("LINE('',#{p0_id},#{vec_id})"));
        self.emit(&format!("EDGE_CURVE('',#{va},#{vb},#{line_id},.T.)"))
    }

    #[allow(clippy::too_many_arguments)]
    fn arc_edge(
        &mut self,
        va: usize,
        vb: usize,
        cx: f64,
        cy: f64,
        z: f64,
        r: f64,
        ccw: bool,
    ) -> usize {
        let cp = self.emit(&format!("CARTESIAN_POINT('',({cx:.6},{cy:.6},{z:.6}))"));
        let ax_z = self.emit(if ccw {
            "DIRECTION('',(0.,0.,1.))"
        } else {
            "DIRECTION('',(0.,0.,-1.))"
        });
        let ax_x = self.emit("DIRECTION('',(1.,0.,0.))");
        let ax = self.emit(&format!("AXIS2_PLACEMENT_3D('',#{cp},#{ax_z},#{ax_x})"));
        let circ = self.emit(&format!("CIRCLE('',#{ax},{r:.6})"));
        self.emit(&format!("EDGE_CURVE('',#{va},#{vb},#{circ},.T.)"))
    }

    fn plane_surface(&mut self, origin_p: DVec3, normal: DVec3, ref_dir: DVec3) -> usize {
        let n_u = normal.normalize();
        let r_u = ref_dir.normalize();
        let p_id = self.emit(&format!(
            "CARTESIAN_POINT('',({:.6},{:.6},{:.6}))",
            origin_p.x, origin_p.y, origin_p.z
        ));
        let n_id = self.emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            n_u.x, n_u.y, n_u.z
        ));
        let r_id = self.emit(&format!(
            "DIRECTION('',({:.12},{:.12},{:.12}))",
            r_u.x, r_u.y, r_u.z
        ));
        let ax = self.emit(&format!("AXIS2_PLACEMENT_3D('',#{p_id},#{n_id},#{r_id})"));
        self.emit(&format!("PLANE('',#{ax})"))
    }

    fn face_with_surface(
        &mut self,
        surf_id: usize,
        same_sense: bool,
        oriented_edges: &[(usize, bool)],
    ) -> usize {
        let mut oe_ids = Vec::with_capacity(oriented_edges.len());
        for &(eid, fwd) in oriented_edges {
            let flag = if fwd { ".T." } else { ".F." };
            let oe = self.emit(&format!("ORIENTED_EDGE('',*,*,#{eid},{flag})"));
            oe_ids.push(format!("#{oe}"));
        }
        let eloop = self.emit(&format!("EDGE_LOOP('',({}))", oe_ids.join(",")));
        let fbound = self.emit(&format!("FACE_OUTER_BOUND('',#{eloop},.T.)"));
        let ss = if same_sense { ".T." } else { ".F." };
        self.emit(&format!("ADVANCED_FACE('',(#{fbound}),#{surf_id},{ss})"))
    }

    fn finish_solid(
        mut self,
        name: &str,
        pds: usize,
        rep_ctx: usize,
        world_ax: usize,
        face_ids: &[usize],
    ) -> String {
        let face_list: Vec<String> = face_ids.iter().map(|id| format!("#{id}")).collect();
        let shell = self.emit(&format!("CLOSED_SHELL('',({}))", face_list.join(",")));
        let solid = self.emit(&format!("MANIFOLD_SOLID_BREP('{name}',#{shell})"));
        let rep = self.emit(&format!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',(#{world_ax},#{solid}),#{rep_ctx})"
        ));
        let _ = self.emit(&format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{rep})"));
        let _ = writeln!(self.s, "ENDSEC;");
        let _ = writeln!(self.s, "END-ISO-10303-21;");
        self.s
    }
}

enum StepXyEdge {
    Line,
    Arc { cx: f64, cy: f64, r: f64, ccw: bool },
}

fn build_extruded_xz_profile_step(
    name: &str,
    profile_xz: &[(f64, f64)],
    y0: f64,
    y1: f64,
) -> String {
    let mut w = StepWriter::new(name);
    let (pds, rep_ctx, world_ax) = w.header_preamble(name);

    let n = profile_xz.len();
    let mut cp_front = Vec::with_capacity(n);
    let mut cp_back = Vec::with_capacity(n);
    let mut v_front = Vec::with_capacity(n);
    let mut v_back = Vec::with_capacity(n);
    for &(x, z) in profile_xz {
        let pf = w.emit(&format!("CARTESIAN_POINT('',({x:.6},{y0:.6},{z:.6}))"));
        let pb = w.emit(&format!("CARTESIAN_POINT('',({x:.6},{y1:.6},{z:.6}))"));
        cp_front.push(pf);
        cp_back.push(pb);
        v_front.push(w.emit(&format!("VERTEX_POINT('',#{pf})")));
        v_back.push(w.emit(&format!("VERTEX_POINT('',#{pb})")));
    }

    let mut e_front = Vec::with_capacity(n);
    let mut e_back = Vec::with_capacity(n);
    let mut e_long = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (xi, zi) = profile_xz[i];
        let (xj, zj) = profile_xz[j];
        let d_prof = DVec3::new(xj - xi, 0.0, zj - zi);
        e_front.push(w.line_edge(v_front[i], v_front[j], cp_front[i], d_prof));
        e_back.push(w.line_edge(v_back[i], v_back[j], cp_back[i], d_prof));
        e_long.push(w.line_edge(
            v_front[i],
            v_back[i],
            cp_front[i],
            DVec3::new(0.0, y1 - y0, 0.0),
        ));
    }

    let mut face_ids = Vec::with_capacity(n + 2);
    let front_pl = w.plane_surface(DVec3::new(0.0, y0, 0.0), DVec3::NEG_Y, DVec3::X);
    let front_oe: Vec<(usize, bool)> = (0..n).map(|i| (e_front[i], true)).collect();
    face_ids.push(w.face_with_surface(front_pl, true, &front_oe));

    let back_pl = w.plane_surface(DVec3::new(0.0, y1, 0.0), DVec3::Y, DVec3::X);
    let back_oe: Vec<(usize, bool)> = (0..n).rev().map(|i| (e_back[i], false)).collect();
    face_ids.push(w.face_with_surface(back_pl, true, &back_oe));

    for i in 0..n {
        let j = (i + 1) % n;
        let (xi, zi) = profile_xz[i];
        let (xj, zj) = profile_xz[j];
        let dx = xj - xi;
        let dz = zj - zi;
        let out_n = DVec3::new(dz, 0.0, -dx).normalize();
        let oe = [
            (e_front[i], false),
            (e_long[i], true),
            (e_back[i], true),
            (e_long[j], false),
        ];
        let pl = w.plane_surface(DVec3::new(xi, y0, zi), out_n, DVec3::Y);
        face_ids.push(w.face_with_surface(pl, true, &oe));
    }

    w.finish_solid(name, pds, rep_ctx, world_ax, &face_ids)
}

fn build_extruded_xy_step(
    name: &str,
    verts: &[(f64, f64)],
    edges: &[StepXyEdge],
    z0: f64,
    z1: f64,
) -> String {
    let mut w = StepWriter::new(name);
    let (pds, rep_ctx, world_ax) = w.header_preamble(name);

    let n = verts.len().min(edges.len());
    let mut cp_bot = Vec::with_capacity(n);
    let mut cp_top = Vec::with_capacity(n);
    let mut v_bot = Vec::with_capacity(n);
    let mut v_top = Vec::with_capacity(n);
    for &(x, y) in &verts[..n] {
        let pb = w.emit(&format!("CARTESIAN_POINT('',({x:.6},{y:.6},{z0:.6}))"));
        let pt = w.emit(&format!("CARTESIAN_POINT('',({x:.6},{y:.6},{z1:.6}))"));
        cp_bot.push(pb);
        cp_top.push(pt);
        v_bot.push(w.emit(&format!("VERTEX_POINT('',#{pb})")));
        v_top.push(w.emit(&format!("VERTEX_POINT('',#{pt})")));
    }

    let mut e_bot = Vec::with_capacity(n);
    let mut e_top = Vec::with_capacity(n);
    let mut e_vert = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let (xi, yi) = verts[i];
        let (xj, yj) = verts[j];
        match edges[i] {
            StepXyEdge::Line => {
                let d = DVec3::new(xj - xi, yj - yi, 0.0);
                e_bot.push(w.line_edge(v_bot[i], v_bot[j], cp_bot[i], d));
                e_top.push(w.line_edge(v_top[i], v_top[j], cp_top[i], d));
            }
            StepXyEdge::Arc { cx, cy, r, ccw } => {
                e_bot.push(w.arc_edge(v_bot[i], v_bot[j], cx, cy, z0, r, ccw));
                e_top.push(w.arc_edge(v_top[i], v_top[j], cx, cy, z1, r, ccw));
            }
        }
        e_vert.push(w.line_edge(v_bot[i], v_top[i], cp_bot[i], DVec3::new(0.0, 0.0, z1 - z0)));
    }

    let mut face_ids = Vec::with_capacity(n + 2);
    let pl_bot = w.plane_surface(DVec3::new(0.0, 0.0, z0), DVec3::NEG_Z, DVec3::X);
    let bot_oe: Vec<(usize, bool)> = (0..n).rev().map(|i| (e_bot[i], false)).collect();
    face_ids.push(w.face_with_surface(pl_bot, true, &bot_oe));

    let pl_top = w.plane_surface(DVec3::new(0.0, 0.0, z1), DVec3::Z, DVec3::X);
    let top_oe: Vec<(usize, bool)> = (0..n).map(|i| (e_top[i], true)).collect();
    face_ids.push(w.face_with_surface(pl_top, true, &top_oe));

    for i in 0..n {
        let j = (i + 1) % n;
        let (xi, yi) = verts[i];
        let (xj, yj) = verts[j];
        let oe = [
            (e_bot[i], true),
            (e_vert[j], true),
            (e_top[i], false),
            (e_vert[i], false),
        ];
        match edges[i] {
            StepXyEdge::Line => {
                let dx = xj - xi;
                let dy = yj - yi;
                let out_n = DVec3::new(dy, -dx, 0.0).normalize();
                let pl = w.plane_surface(DVec3::new(xi, yi, z0), out_n, DVec3::Z);
                face_ids.push(w.face_with_surface(pl, true, &oe));
            }
            StepXyEdge::Arc { cx, cy, r, ccw } => {
                let cp = w.emit(&format!("CARTESIAN_POINT('',({cx:.6},{cy:.6},{z0:.6}))"));
                let ax_z = w.emit("DIRECTION('',(0.,0.,1.))");
                let ax_x = w.emit("DIRECTION('',(1.,0.,0.))");
                let ax = w.emit(&format!("AXIS2_PLACEMENT_3D('',#{cp},#{ax_z},#{ax_x})"));
                let cyl = w.emit(&format!("CYLINDRICAL_SURFACE('',#{ax},{r:.6})"));
                face_ids.push(w.face_with_surface(cyl, ccw, &oe));
            }
        }
    }

    w.finish_solid(name, pds, rep_ctx, world_ax, &face_ids)
}

/// STEP solid: vertical step block with lower shelf `[0..38] x [-20..20] x [0..10]` and upper
/// vertical planar wall at `X = 20`, `Z in [10..20]`, outward normal `+X`.
#[must_use]
pub fn build_vertical_step_block_step(overhang_mm: f64) -> String {
    let base_x = 20.0 + overhang_mm;
    let step_xz = [
        (0.0, 0.0),
        (base_x, 0.0),
        (base_x, 10.0),
        (20.0, 10.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    build_extruded_xz_profile_step("vertical_step_block.step", &step_xz, -20.0, 20.0)
}

/// STEP solid: rounded-end rectangular bar (`X in [0..40], Y in [-15..15], Z in [0..12]` plus
/// convex semicircular vertical end centered at `(40, 0), R = 15`, tip at `X = 55`).
#[must_use]
pub fn build_rounded_end_bar_step() -> String {
    let verts = [(0.0, -15.0), (40.0, -15.0), (40.0, 15.0), (0.0, 15.0)];
    let edges = [
        StepXyEdge::Line,
        StepXyEdge::Arc {
            cx: 40.0,
            cy: 0.0,
            r: 15.0,
            ccw: true,
        },
        StepXyEdge::Line,
        StepXyEdge::Line,
    ];
    build_extruded_xy_step("rounded_end_bar.step", &verts, &edges, 0.0, 12.0)
}

/// STEP solid: rectangular block `[0..50] x [-25..25] x [0..12]` with an open concave semicircular
/// notch (`R = 10` centered at `(50, 0)`) on its `+X` wall.
#[must_use]
pub fn build_open_cylindrical_notch_step() -> String {
    let verts = [
        (0.0, -25.0),
        (50.0, -25.0),
        (50.0, -10.0),
        (50.0, 10.0),
        (50.0, 25.0),
        (0.0, 25.0),
    ];
    let edges = [
        StepXyEdge::Line,
        StepXyEdge::Line,
        StepXyEdge::Arc {
            cx: 50.0,
            cy: 0.0,
            r: 10.0,
            ccw: false,
        },
        StepXyEdge::Line,
        StepXyEdge::Line,
        StepXyEdge::Line,
    ];
    build_extruded_xy_step("open_cylindrical_notch.step", &verts, &edges, 0.0, 12.0)
}

/// STEP solid: 45-degree sloped chamfer block `(0,0) -> (30,0) -> (30,10) -> (20,20) -> (0,20)`
/// extruded over `Y in [-15..15]`.
#[must_use]
pub fn build_sloped_chamfer_block_step() -> String {
    let sloped_xz = [
        (0.0, 0.0),
        (30.0, 0.0),
        (30.0, 10.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    build_extruded_xz_profile_step("sloped_chamfer_block.step", &sloped_xz, -15.0, 15.0)
}

// ── Watertight Binary STL Mesh Builders ──────────────────────────────────────────────────────────

fn push_quad(tris: &mut Vec<[DVec3; 3]>, a: DVec3, b: DVec3, c: DVec3, d: DVec3) {
    tris.push([a, b, c]);
    tris.push([a, c, d]);
}

#[allow(clippy::too_many_arguments)]
fn push_rect_with_circle_ring(
    tris: &mut Vec<[DVec3; 3]>,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z: f64,
    cx: f64,
    cy: f64,
    r: f64,
    n_seg: usize,
    up: bool,
) {
    let q = n_seg / 4;
    let ring: Vec<DVec3> = (0..n_seg)
        .map(|i| {
            let theta = (i as f64) * TAU / (n_seg as f64);
            DVec3::new(cx + r * theta.cos(), cy + r * theta.sin(), z)
        })
        .collect();
    let corners = [
        DVec3::new(x1, y1, z),
        DVec3::new(x0, y1, z),
        DVec3::new(x0, y0, z),
        DVec3::new(x1, y0, z),
    ];
    let mut emit = |a: DVec3, b: DVec3, c: DVec3| {
        if up {
            tris.push([a, b, c]);
        } else {
            tris.push([a, c, b]);
        }
    };
    for qi in 0..4 {
        let corner = corners[qi];
        let next_corner = corners[(qi + 1) % 4];
        let start_i = qi * q;
        for step in 0..q {
            emit(
                corner,
                ring[(start_i + step + 1) % n_seg],
                ring[start_i + step],
            );
        }
        emit(corner, next_corner, ring[(start_i + q) % n_seg]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_cylinder_wall(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z_bot: f64,
    z_top: f64,
    n_seg: usize,
    is_internal: bool,
) {
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let b0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_bot);
        let b1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_bot);
        let u0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z_top);
        let u1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z_top);
        if is_internal {
            push_quad(tris, b0, u0, u1, b1);
        } else {
            push_quad(tris, b0, b1, u1, u0);
        }
    }
}

fn push_circle_cap(
    tris: &mut Vec<[DVec3; 3]>,
    cx: f64,
    cy: f64,
    r: f64,
    z: f64,
    n_seg: usize,
    up: bool,
) {
    let center = DVec3::new(cx, cy, z);
    for i in 0..n_seg {
        let t0 = (i as f64) * TAU / (n_seg as f64);
        let t1 = ((i + 1) % n_seg) as f64 * TAU / (n_seg as f64);
        let p0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), z);
        let p1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), z);
        if up {
            tris.push([center, p0, p1]);
        } else {
            tris.push([center, p1, p0]);
        }
    }
}

/// Watertight prismatic binary STL plate `[0..120] x [0..44] x [0..16]` with:
/// - Flat bottom (`Z = 0`) and flat top deck (`Z = 16`)
/// - Recessed pocket `[8..32] x [8..36]` with floor at `Z = 10`
/// - Internal cylindrical through-hole of diameter `bore_dia_mm` at `(60, 22)` (`Z in [0..16]`)
/// - External cylindrical boss of diameter `boss_dia_mm` at `(100, 22)` (`Z in [16..24]`)
#[must_use]
pub fn build_prismatic_feature_inspection_stl(bore_dia_mm: f64, boss_dia_mm: f64) -> Vec<u8> {
    let mut tris = Vec::new();
    let n = 48usize;
    let h = 16.0;
    let y_max = 44.0;

    // Column 1 [0..40] x [0..44]: bottom Z=0, top deck Z=16 with pocket [8..32] x [8..36] at Z=10
    push_quad(
        &mut tris,
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, y_max, 0.0),
        DVec3::new(40.0, y_max, 0.0),
        DVec3::new(40.0, 0.0, 0.0),
    );
    let po0 = DVec3::new(0.0, 0.0, h);
    let po1 = DVec3::new(40.0, 0.0, h);
    let po2 = DVec3::new(40.0, y_max, h);
    let po3 = DVec3::new(0.0, y_max, h);
    let pi0 = DVec3::new(8.0, 8.0, h);
    let pi1 = DVec3::new(32.0, 8.0, h);
    let pi2 = DVec3::new(32.0, 36.0, h);
    let pi3 = DVec3::new(8.0, 36.0, h);
    push_quad(&mut tris, po0, po1, pi1, pi0);
    push_quad(&mut tris, po1, po2, pi2, pi1);
    push_quad(&mut tris, po2, po3, pi3, pi2);
    push_quad(&mut tris, po3, po0, pi0, pi3);

    let pf0 = DVec3::new(8.0, 8.0, 10.0);
    let pf1 = DVec3::new(32.0, 8.0, 10.0);
    let pf2 = DVec3::new(32.0, 36.0, 10.0);
    let pf3 = DVec3::new(8.0, 36.0, 10.0);
    push_quad(&mut tris, pf0, pf1, pf2, pf3);
    push_quad(&mut tris, pf0, pi0, pi1, pf1);
    push_quad(&mut tris, pf1, pi1, pi2, pf2);
    push_quad(&mut tris, pf2, pi2, pi3, pf3);
    push_quad(&mut tris, pf3, pi3, pi0, pf0);

    // Column 2 [40..80] x [0..44]: internal cylindrical through-hole D = bore_dia_mm at (60, 22)
    let r_bore = 0.5 * bore_dia_mm;
    push_rect_with_circle_ring(
        &mut tris, 40.0, 80.0, 0.0, y_max, h, 60.0, 22.0, r_bore, n, true,
    );
    push_rect_with_circle_ring(
        &mut tris, 40.0, 80.0, 0.0, y_max, 0.0, 60.0, 22.0, r_bore, n, false,
    );
    push_cylinder_wall(&mut tris, 60.0, 22.0, r_bore, 0.0, h, n, true);

    // Column 3 [80..120] x [0..44]: external cylindrical boss D = boss_dia_mm at (100, 22), Z=[16..24]
    let r_boss = 0.5 * boss_dia_mm;
    push_rect_with_circle_ring(
        &mut tris, 80.0, 120.0, 0.0, y_max, h, 100.0, 22.0, r_boss, n, true,
    );
    push_cylinder_wall(&mut tris, 100.0, 22.0, r_boss, h, 24.0, n, false);
    push_circle_cap(&mut tris, 100.0, 22.0, r_boss, 24.0, n, true);
    push_quad(
        &mut tris,
        DVec3::new(80.0, 0.0, 0.0),
        DVec3::new(80.0, y_max, 0.0),
        DVec3::new(120.0, y_max, 0.0),
        DVec3::new(120.0, 0.0, 0.0),
    );

    // Outer perimeter walls (conforming across X = 40 and X = 80)
    for (xa, xb) in [(0.0, 40.0), (40.0, 80.0), (80.0, 120.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, h),
            DVec3::new(xa, 0.0, h),
        );
    }
    for (xa, xb) in [(120.0, 80.0), (80.0, 40.0), (40.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, y_max, 0.0),
            DVec3::new(xb, y_max, 0.0),
            DVec3::new(xb, y_max, h),
            DVec3::new(xa, y_max, h),
        );
    }
    push_quad(
        &mut tris,
        DVec3::new(0.0, y_max, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, h),
        DVec3::new(0.0, y_max, h),
    );
    push_quad(
        &mut tris,
        DVec3::new(120.0, 0.0, 0.0),
        DVec3::new(120.0, y_max, 0.0),
        DVec3::new(120.0, y_max, h),
        DVec3::new(120.0, 0.0, h),
    );

    encode_binary_stl("prismatic_inspection", &tris)
}

/// Watertight prismatic STL plate `[0..60] x [0..36] x [0..16]` sized so a 90-degree rotated
/// 2-column pattern spaced `45..65 mm` along X has zero overlap:
/// - Top flat deck at `Z = 16`, bottom at `Z = 0`
/// - Rectangular pocket `[6..26] x [6..30]` with floor at `Z = 10`
/// - Through-hole `D = 8.0 mm` at `(46, 9)` (`Z in [0..16]`)
/// - Blind hole `D = 6.0 mm` at `(46, 27)` (`Z in [4..16]`)
#[must_use]
pub fn build_prismatic_pocket_and_holes_stl() -> Vec<u8> {
    let mut tris = Vec::new();
    let n = 48usize;
    let h = 16.0;

    // Left column [0..32] x [0..36] (east edge split at y=18 to conform with right sub-cells)
    let b0 = DVec3::new(0.0, 0.0, 0.0);
    let b1 = DVec3::new(32.0, 0.0, 0.0);
    let bmid = DVec3::new(32.0, 18.0, 0.0);
    let b2 = DVec3::new(32.0, 36.0, 0.0);
    let b3 = DVec3::new(0.0, 36.0, 0.0);
    tris.push([b0, b3, bmid]);
    tris.push([b0, bmid, b1]);
    tris.push([b3, b2, bmid]);

    let po0 = DVec3::new(0.0, 0.0, h);
    let po1 = DVec3::new(32.0, 0.0, h);
    let pomid = DVec3::new(32.0, 18.0, h);
    let po2 = DVec3::new(32.0, 36.0, h);
    let po3 = DVec3::new(0.0, 36.0, h);
    let pi0 = DVec3::new(6.0, 6.0, h);
    let pi1 = DVec3::new(26.0, 6.0, h);
    let pi2 = DVec3::new(26.0, 30.0, h);
    let pi3 = DVec3::new(6.0, 30.0, h);
    push_quad(&mut tris, po0, po1, pi1, pi0);
    tris.push([po1, pomid, pi1]);
    tris.push([pomid, pi2, pi1]);
    tris.push([pomid, po2, pi2]);
    push_quad(&mut tris, po2, po3, pi3, pi2);
    push_quad(&mut tris, po3, po0, pi0, pi3);

    let pf0 = DVec3::new(6.0, 6.0, 10.0);
    let pf1 = DVec3::new(26.0, 6.0, 10.0);
    let pf2 = DVec3::new(26.0, 30.0, 10.0);
    let pf3 = DVec3::new(6.0, 30.0, 10.0);
    push_quad(&mut tris, pf0, pf1, pf2, pf3);
    push_quad(&mut tris, pf0, pi0, pi1, pf1);
    push_quad(&mut tris, pf1, pi1, pi2, pf2);
    push_quad(&mut tris, pf2, pi2, pi3, pf3);
    push_quad(&mut tris, pf3, pi3, pi0, pf0);

    // Right south cell [32..60] x [0..18]: through-hole D=8.0 at (46, 9)
    push_rect_with_circle_ring(&mut tris, 32.0, 60.0, 0.0, 18.0, h, 46.0, 9.0, 4.0, n, true);
    push_rect_with_circle_ring(
        &mut tris, 32.0, 60.0, 0.0, 18.0, 0.0, 46.0, 9.0, 4.0, n, false,
    );
    push_cylinder_wall(&mut tris, 46.0, 9.0, 4.0, 0.0, h, n, true);

    // Right north cell [32..60] x [18..36]: blind hole D=6.0 at (46, 27), Z=[4..16]
    push_rect_with_circle_ring(
        &mut tris, 32.0, 60.0, 18.0, 36.0, h, 46.0, 27.0, 3.0, n, true,
    );
    push_cylinder_wall(&mut tris, 46.0, 27.0, 3.0, 4.0, h, n, true);
    push_circle_cap(&mut tris, 46.0, 27.0, 3.0, 4.0, n, true);
    push_quad(
        &mut tris,
        DVec3::new(32.0, 18.0, 0.0),
        DVec3::new(32.0, 36.0, 0.0),
        DVec3::new(60.0, 36.0, 0.0),
        DVec3::new(60.0, 18.0, 0.0),
    );

    // Outer perimeter walls (conforming at X=32 and Y=18)
    for (xa, xb) in [(0.0, 32.0), (32.0, 60.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, h),
            DVec3::new(xa, 0.0, h),
        );
    }
    for (xa, xb) in [(60.0, 32.0), (32.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 36.0, 0.0),
            DVec3::new(xb, 36.0, 0.0),
            DVec3::new(xb, 36.0, h),
            DVec3::new(xa, 36.0, h),
        );
    }
    push_quad(
        &mut tris,
        DVec3::new(0.0, 36.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, h),
        DVec3::new(0.0, 36.0, h),
    );
    for (ya, yb) in [(0.0, 18.0), (18.0, 36.0)] {
        push_quad(
            &mut tris,
            DVec3::new(60.0, ya, 0.0),
            DVec3::new(60.0, yb, 0.0),
            DVec3::new(60.0, yb, h),
            DVec3::new(60.0, ya, h),
        );
    }

    encode_binary_stl("prismatic_pocket_and_holes", &tris)
}

/// Watertight rounded-end rectangular bar STL (`[0..40] x [0..30] x [0..12]` plus convex `R = 15`
/// cylindrical end centered at `(40, 15)`).
#[must_use]
pub fn build_rounded_end_bar_stl() -> Vec<u8> {
    let mut tris = Vec::new();
    let bar_len = 40.0;
    let radius = 15.0;
    let width = 2.0 * radius;
    let cy = radius;
    let height = 12.0;
    let n_arc = 36usize;

    let arc_pts = |z: f64| -> Vec<DVec3> {
        (0..=n_arc)
            .map(|i| {
                let theta = -0.5 * PI + (i as f64) * PI / (n_arc as f64);
                DVec3::new(bar_len + radius * theta.cos(), cy + radius * theta.sin(), z)
            })
            .collect()
    };
    let bot_arc = arc_pts(0.0);
    let top_arc = arc_pts(height);

    let top_c = DVec3::new(bar_len, cy, height);
    let tl = DVec3::new(0.0, width, height);
    let bl = DVec3::new(0.0, 0.0, height);
    tris.push([bl, top_arc[0], top_c]);
    tris.push([bl, top_c, tl]);
    tris.push([tl, top_c, top_arc[n_arc]]);
    for i in 0..n_arc {
        tris.push([top_c, top_arc[i], top_arc[i + 1]]);
    }

    let bot_c = DVec3::new(bar_len, cy, 0.0);
    let btl = DVec3::new(0.0, width, 0.0);
    let bbl = DVec3::new(0.0, 0.0, 0.0);
    tris.push([bbl, bot_c, bot_arc[0]]);
    tris.push([bbl, btl, bot_c]);
    tris.push([btl, bot_arc[n_arc], bot_c]);
    for i in 0..n_arc {
        tris.push([bot_c, bot_arc[i + 1], bot_arc[i]]);
    }

    push_quad(&mut tris, bbl, bot_arc[0], top_arc[0], bl);
    push_quad(&mut tris, bot_arc[n_arc], btl, tl, top_arc[n_arc]);
    push_quad(&mut tris, btl, bbl, bl, tl);

    for i in 0..n_arc {
        push_quad(
            &mut tris,
            bot_arc[i],
            bot_arc[i + 1],
            top_arc[i + 1],
            top_arc[i],
        );
    }
    encode_binary_stl("rounded_end_bar", &tris)
}
