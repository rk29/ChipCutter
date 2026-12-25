use std::fmt::Write as _;

use chip_math::DVec3;

use super::SampleStepError;

struct DirectStepWriter {
    s: String,
    next_id: usize,
}

impl DirectStepWriter {
    fn new(file_name: &str) -> Self {
        let mut s = String::with_capacity(8192);
        let _ = writeln!(s, "ISO-10303-21;");
        let _ = writeln!(s, "HEADER;");
        let _ = writeln!(
            s,
            "FILE_DESCRIPTION(('ChipCutter vertical-wall bar sample'),'2;1');"
        );
        let _ = writeln!(
            s,
            "FILE_NAME('{file_name}','2026-11-19T00:00:00',('ChipCutter'),('ChipCutter CAM'),'','ChipCutter','');"
        );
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

    fn point(&mut self, p: DVec3) -> usize {
        self.emit(&format!(
            "CARTESIAN_POINT('',({:.6},{:.6},{:.6}))",
            p.x, p.y, p.z
        ))
    }

    fn vertex(&mut self, pt_id: usize) -> usize {
        self.emit(&format!("VERTEX_POINT('',#{pt_id})"))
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
    fn arc_edge_ccw_z(&mut self, va: usize, vb: usize, cx: f64, cy: f64, z: f64, r: f64) -> usize {
        let cp = self.emit(&format!("CARTESIAN_POINT('',({cx:.6},{cy:.6},{z:.6}))"));
        let ax_z = self.emit("DIRECTION('',(0.,0.,1.))");
        let ax_x = self.emit("DIRECTION('',(1.,0.,0.))");
        let ax = self.emit(&format!("AXIS2_PLACEMENT_3D('',#{cp},#{ax_z},#{ax_x})"));
        let circ = self.emit(&format!("CIRCLE('',#{ax},{r:.6})"));
        self.emit(&format!("EDGE_CURVE('',#{va},#{vb},#{circ},.T.)"))
    }

    fn plane_surface(&mut self, origin_p: DVec3, normal: DVec3, ref_dir: DVec3) -> usize {
        let n_u = normal.normalize();
        let r_u = ref_dir.normalize();
        let p_id = self.point(origin_p);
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

    fn cylinder_surface(&mut self, origin_p: DVec3, r: f64) -> usize {
        let cp = self.point(origin_p);
        let ax_z = self.emit("DIRECTION('',(0.,0.,1.))");
        let ax_x = self.emit("DIRECTION('',(1.,0.,0.))");
        let ax = self.emit(&format!("AXIS2_PLACEMENT_3D('',#{cp},#{ax_z},#{ax_x})"));
        self.emit(&format!("CYLINDRICAL_SURFACE('',#{ax},{r:.6})"))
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

/// Stepped rounded-end aluminum bar (`80 × 30 × 14 mm`, `X ∈ [0, 80]`, `Y ∈ [-15, 15]`,
/// `Z ∈ [0, 14]`) showcasing open 2D pocketing from single vertical faces:
/// - **Right (`+X`) convex cylindrical end face:** tangent `180°` vertical cylinder centered at
///   `(65, 0)` with `R = 15.0 mm` (`Z ∈ [0, 14]`), allowing a single-face `2D Adaptive` open pocket
///   to round off saw-cut rectangular bar stock with free-air entry and zero corner cusps.
/// - **Left (`-X`) vertical planar shoulder face:** crisp `30 × 6 mm` vertical plane at `X = 18.0`,
///   `Z ∈ [8, 14]` (normal `-X`) overlooking the `18 × 30 mm` step shelf at `Z = 8.0`, allowing a
///   single-face `2D Pocket (Contour Parallel)` to clear the open step from free air without
///   gouging the bar.
pub fn sample_vertical_wall_bar_step() -> Result<String, SampleStepError> {
    let mut w = DirectStepWriter::new("vertical_wall_bar_rounding.step");
    let (pds, rep_ctx, world_ax) = w.header_preamble("vertical_wall_bar_rounding");

    // 12 vertices across Z = 0, Z = 8 (step shelf), and Z = 14 (upper deck)
    let p_b0 = w.point(DVec3::new(0.0, -15.0, 0.0));
    let p_b1 = w.point(DVec3::new(65.0, -15.0, 0.0));
    let p_b2 = w.point(DVec3::new(65.0, 15.0, 0.0));
    let p_b3 = w.point(DVec3::new(0.0, 15.0, 0.0));

    let p_s0 = w.point(DVec3::new(0.0, -15.0, 8.0));
    let p_s1 = w.point(DVec3::new(18.0, -15.0, 8.0));
    let p_s2 = w.point(DVec3::new(18.0, 15.0, 8.0));
    let p_s3 = w.point(DVec3::new(0.0, 15.0, 8.0));

    let p_t0 = w.point(DVec3::new(18.0, -15.0, 14.0));
    let p_t1 = w.point(DVec3::new(65.0, -15.0, 14.0));
    let p_t2 = w.point(DVec3::new(65.0, 15.0, 14.0));
    let p_t3 = w.point(DVec3::new(18.0, 15.0, 14.0));

    let v_b0 = w.vertex(p_b0);
    let v_b1 = w.vertex(p_b1);
    let v_b2 = w.vertex(p_b2);
    let v_b3 = w.vertex(p_b3);

    let v_s0 = w.vertex(p_s0);
    let v_s1 = w.vertex(p_s1);
    let v_s2 = w.vertex(p_s2);
    let v_s3 = w.vertex(p_s3);

    let v_t0 = w.vertex(p_t0);
    let v_t1 = w.vertex(p_t1);
    let v_t2 = w.vertex(p_t2);
    let v_t3 = w.vertex(p_t3);

    // Bottom edges (Z = 0)
    let e_b_south = w.line_edge(v_b0, v_b1, p_b0, DVec3::X);
    let e_b_arc = w.arc_edge_ccw_z(v_b1, v_b2, 65.0, 0.0, 0.0, 15.0);
    let e_b_north = w.line_edge(v_b2, v_b3, p_b2, DVec3::NEG_X);
    let e_b_west = w.line_edge(v_b3, v_b0, p_b3, DVec3::NEG_Y);

    // Step shelf edges (Z = 8)
    let e_s_south = w.line_edge(v_s0, v_s1, p_s0, DVec3::X);
    let e_s_east = w.line_edge(v_s1, v_s2, p_s1, DVec3::Y);
    let e_s_north = w.line_edge(v_s2, v_s3, p_s2, DVec3::NEG_X);
    let e_s_west = w.line_edge(v_s3, v_s0, p_s3, DVec3::NEG_Y);

    // Upper top deck edges (Z = 14)
    let e_t_south = w.line_edge(v_t0, v_t1, p_t0, DVec3::X);
    let e_t_arc = w.arc_edge_ccw_z(v_t1, v_t2, 65.0, 0.0, 14.0, 15.0);
    let e_t_north = w.line_edge(v_t2, v_t3, p_t2, DVec3::NEG_X);
    let e_t_west = w.line_edge(v_t3, v_t0, p_t3, DVec3::NEG_Y);

    // Vertical edges (+Z)
    let e_v_sw0 = w.line_edge(v_b0, v_s0, p_b0, DVec3::Z);
    let e_v_nw0 = w.line_edge(v_b3, v_s3, p_b3, DVec3::Z);
    let e_v_sw1 = w.line_edge(v_s1, v_t0, p_s1, DVec3::Z);
    let e_v_nw1 = w.line_edge(v_s2, v_t3, p_s2, DVec3::Z);
    let e_v_se = w.line_edge(v_b1, v_t1, p_b1, DVec3::Z);
    let e_v_ne = w.line_edge(v_b2, v_t2, p_b2, DVec3::Z);

    // 8 manifold faces
    let s_bot = w.plane_surface(DVec3::new(0.0, 0.0, 0.0), DVec3::NEG_Z, DVec3::X);
    let f_bot = w.face_with_surface(
        s_bot,
        true,
        &[
            (e_b_south, false),
            (e_b_west, false),
            (e_b_north, false),
            (e_b_arc, false),
        ],
    );

    let s_shelf = w.plane_surface(DVec3::new(0.0, 0.0, 8.0), DVec3::Z, DVec3::X);
    let f_shelf = w.face_with_surface(
        s_shelf,
        true,
        &[
            (e_s_south, true),
            (e_s_east, true),
            (e_s_north, true),
            (e_s_west, true),
        ],
    );

    let s_top = w.plane_surface(DVec3::new(18.0, 0.0, 14.0), DVec3::Z, DVec3::X);
    let f_top = w.face_with_surface(
        s_top,
        true,
        &[
            (e_t_south, true),
            (e_t_arc, true),
            (e_t_north, true),
            (e_t_west, true),
        ],
    );

    let s_west = w.plane_surface(DVec3::new(0.0, 0.0, 0.0), DVec3::NEG_X, DVec3::Z);
    let f_west = w.face_with_surface(
        s_west,
        true,
        &[
            (e_b_west, true),
            (e_v_sw0, true),
            (e_s_west, false),
            (e_v_nw0, false),
        ],
    );

    let s_shoulder = w.plane_surface(DVec3::new(18.0, 0.0, 8.0), DVec3::NEG_X, DVec3::Z);
    let f_shoulder = w.face_with_surface(
        s_shoulder,
        true,
        &[
            (e_s_east, false),
            (e_v_sw1, true),
            (e_t_west, false),
            (e_v_nw1, false),
        ],
    );

    let s_south = w.plane_surface(DVec3::new(0.0, -15.0, 0.0), DVec3::NEG_Y, DVec3::X);
    let f_south = w.face_with_surface(
        s_south,
        true,
        &[
            (e_b_south, true),
            (e_v_se, true),
            (e_t_south, false),
            (e_v_sw1, false),
            (e_s_south, false),
            (e_v_sw0, false),
        ],
    );

    let s_north = w.plane_surface(DVec3::new(0.0, 15.0, 0.0), DVec3::Y, DVec3::NEG_X);
    let f_north = w.face_with_surface(
        s_north,
        true,
        &[
            (e_b_north, true),
            (e_v_nw0, true),
            (e_s_north, false),
            (e_v_nw1, true),
            (e_t_north, false),
            (e_v_ne, false),
        ],
    );

    let s_cyl = w.cylinder_surface(DVec3::new(65.0, 0.0, 0.0), 15.0);
    let f_cyl = w.face_with_surface(
        s_cyl,
        true,
        &[
            (e_b_arc, true),
            (e_v_ne, true),
            (e_t_arc, false),
            (e_v_se, false),
        ],
    );

    Ok(w.finish_solid(
        "vertical_wall_bar_rounding",
        pds,
        rep_ctx,
        world_ax,
        &[
            f_bot, f_shelf, f_top, f_west, f_shoulder, f_south, f_north, f_cyl,
        ],
    ))
}

/// Byte wrapper around [`sample_vertical_wall_bar_step`].
pub fn sample_vertical_wall_bar_step_bytes() -> Result<Vec<u8>, SampleStepError> {
    Ok(sample_vertical_wall_bar_step()?.into_bytes())
}
