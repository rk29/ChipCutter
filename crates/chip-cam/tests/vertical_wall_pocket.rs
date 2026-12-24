#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{fmt::Write as _, sync::atomic::AtomicBool};

use chip_cad::{CadDocument, CadKernel, FaceId, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    AdaptiveClearingParams, AxisAnchor, BoxAnchor27, CamError, ExtractedFeature25D,
    FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec,
    MotionRole, Operation, OperationGenRequest, OperationKind, PocketBoundaryMode, PocketPassOrder,
    PocketStrategyKind, ResolvedSetup, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    ToolpathSegment3D, WcsOriginMode, WorkOffsetSlot, extract_selection_features,
    generate_operation_toolpath_with_rest,
};
use chip_math::{Aabb3, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec3, DisplayUnit, ParamLength};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
    SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

fn make_flat_endmill(diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(format!("vw_flat_{diameter_mm:.1}")),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("{diameter_mm:.1}mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 28.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 20.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al",
            name: "Al",
            material: "Al",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 5.0,
            default_stepover_mm: diameter_mm * 0.45,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn seg_role(seg: &ToolpathSegment3D) -> Option<MotionRole> {
    match seg.motion {
        SegmentMotion3D::Rapid => None,
        SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => Some(role),
    }
}

fn assert_first_plunge_in_free_air_outside_stock(
    tp: &chip_cam::GeneratedToolpath,
    stock_aabb: Aabb3,
    tool_r: f64,
    label: &str,
) {
    let first_plunge = tp
        .segments_wcs
        .iter()
        .find(|s| seg_role(s) == Some(MotionRole::Plunge))
        .unwrap_or_else(|| panic!("{label}: expected at least one Plunge segment"));
    let px = first_plunge.end_wcs.x;
    let py = first_plunge.end_wcs.y;
    let outside_x = px < stock_aabb.min.x - tool_r + 0.15 || px > stock_aabb.max.x + tool_r - 0.15;
    let outside_y = py < stock_aabb.min.y - tool_r + 0.15 || py > stock_aabb.max.y + tool_r - 0.15;
    assert!(
        outside_x || outside_y,
        "{label}: first plunge ({px:.2}, {py:.2}) must enter from free air outside stock [{:.1}..{:.1}] x [{:.1}..{:.1}] + R={tool_r:.1}",
        stock_aabb.min.x,
        stock_aabb.max.x,
        stock_aabb.min.y,
        stock_aabb.max.y
    );
}

fn run_sim_oracle(
    doc: &CadDocument,
    resolved: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    tp: &chip_cam::GeneratedToolpath,
    engine: SimEngineKind,
    label: &str,
) -> chip_sim::SetupSimulationResult {
    let sim_ops = vec![SimOperationInput::from_operation(op, tool, tp)];
    let sim = run_setup_simulation(&SetupSimulationInput {
        doc,
        setup: resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &sim_ops,
        kinematics: MachineKinematicsConfig::default(),
        resolution: SimResolution::Standard,
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        engine,
        backend_choice: SimComputeBackendChoice::Cpu,
        ..SetupSimulationInput::new(doc, resolved, &[])
    })
    .unwrap();
    assert_eq!(
        sim.critical_error_count(),
        0,
        "{label} ({engine:?}): expected zero G0 crashes / target B-Rep gouges, got: {:#?}",
        sim.diagnostics
    );
    sim
}

struct StepWriter {
    s: String,
    next_id: usize,
}

impl StepWriter {
    fn new(name: &str) -> Self {
        let mut s = String::with_capacity(8192);
        let _ = writeln!(s, "ISO-10303-21;");
        let _ = writeln!(s, "HEADER;");
        let _ = writeln!(s, "FILE_DESCRIPTION(('vertical wall oracle'),'2;1');");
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

/// STEP writer for a closed solid extruded along Y from a CCW `(x, z)` profile.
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

/// Segment type for building real STEP Z-extruded solids with exact `PLANE` and `CYLINDRICAL_SURFACE` faces!
enum StepXyEdge {
    Line,
    /// Circular arc from vertex `i` to vertex `(i+1)%n`.
    /// `ccw = true` -> convex external cylinder (`same_sense = .T.`);
    /// `ccw = false` -> concave internal cylinder (`same_sense = .F.`).
    Arc {
        cx: f64,
        cy: f64,
        r: f64,
        ccw: bool,
    },
}

/// Generates a real ISO 10303-21 STEP solid by extruding a closed CCW XY profile (with optional
/// exact convex/concave circular arc edges) along `Z ∈ [z0, z1]`.
fn build_extruded_xy_step(
    name: &str,
    verts: &[(f64, f64)],
    edges: &[StepXyEdge],
    z0: f64,
    z1: f64,
) -> String {
    assert_eq!(verts.len(), edges.len());
    let mut w = StepWriter::new(name);
    let (pds, rep_ctx, world_ax) = w.header_preamble(name);

    let n = verts.len();
    let mut cp_bot = Vec::with_capacity(n);
    let mut cp_top = Vec::with_capacity(n);
    let mut v_bot = Vec::with_capacity(n);
    let mut v_top = Vec::with_capacity(n);
    for &(x, y) in verts {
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

/// Builds a real STEP rounded-end rectangular bar (`x ∈ [0, 40], y ∈ [-15, 15], z ∈ [0, 12]`
/// plus convex semicircular end at `(40, 0), R = 15`, tip at `x = 55`).
fn load_rounded_end_bar_step() -> (CadDocument, FaceId) {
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
    let step = build_extruded_xy_step("rounded_end_bar.step", &verts, &edges, 0.0, 12.0);
    let doc = MonstertruckKernel
        .load_step_bytes(
            "rounded_end_bar.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let cyl_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: false,
                    ..
                }
            )
        })
        .expect("rounded bar STEP must contain convex cylindrical end face")
        .id;
    (doc, cyl_fid)
}

/// Builds a real STEP block with an open concave semicircular notch cut into its `+X` wall
/// (`[0, 50] x [-25, 25] x [0, 12]` minus `disk((50, 0), R=10)`).
fn load_open_cylindrical_notch_step() -> (CadDocument, FaceId) {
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
        // Concave semicircular indentation (`(50, -10)` CW through `(40, 0)` to `(50, +10)`)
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
    let step = build_extruded_xy_step("open_notch.step", &verts, &edges, 0.0, 12.0);
    let doc = MonstertruckKernel
        .load_step_bytes(
            "open_notch.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let notch_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .expect("open notch STEP must contain concave internal cylindrical face")
        .id;
    (doc, notch_fid)
}

#[test]
fn sim_oracle_vertical_planar_overhang_clears_air_side_zero_gouges() {
    let step_xz = [
        (0.0, 0.0),
        (32.0, 0.0),
        (32.0, 10.0),
        (20.0, 10.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let step = build_extruded_xz_profile_step("step_block.step", &step_xz, -20.0, 20.0);
    let doc = MonstertruckKernel
        .load_step_bytes(
            "step_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let wall_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.x > 0.99 && (origin_mm.x - 20.0).abs() < 0.05
            )
        })
        .unwrap()
        .id;

    let mut setup = Setup::new("s_step", "Step Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(32.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let tool = make_flat_endmill(6.0);

    let mut op = Operation::new(
        "op_step_vw",
        "Vertical Planar Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(wall_fid).unwrap(),
    });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(5.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::Auto;
        p.stepover = ParamLength::from_mm(2.5);
        p.finish_wall_pass = true;
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();

    assert_first_plunge_in_free_air_outside_stock(
        &tp,
        resolved.stock.aabb_wcs(),
        3.0,
        "planar_overhang",
    );

    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let sim = run_sim_oracle(&doc, &resolved, &op, &tool, &tp, engine, "planar_overhang");
        for (x, y) in [
            (21.0, 0.0),
            (26.0, -15.0),
            (26.0, 0.0),
            (26.0, 15.0),
            (31.0, 0.0),
        ] {
            let z = sim.final_stock.sample_stock_z(x, y).unwrap();
            assert!(
                (z - 10.0).abs() <= 0.2,
                "planar_overhang ({engine:?}): air-side ({x}, {y}) expected Z=10.0, got {z:.3}"
            );
        }
        for (x, y) in [(5.0, 0.0), (18.0, -15.0), (18.0, 15.0)] {
            let z = sim.final_stock.sample_stock_z(x, y).unwrap();
            assert!(
                z >= 19.85,
                "planar_overhang ({engine:?}): solid step ({x}, {y}) gouged! Z={z:.3}"
            );
        }
    }
}

#[test]
fn sim_oracle_convex_bar_end_rounding_all_strategies_flush_and_oversized() {
    let (doc, cyl_fid) = load_rounded_end_bar_step();
    let binding = doc.bind_face(cyl_fid).unwrap();
    let tool = make_flat_endmill(6.0);

    let stock_cases = [("flush", 55.0, 30.0), ("oversized", 63.0, 38.0)];
    let strategy_cases: [(&str, PocketStrategyKind); 3] = [
        ("ContourParallel", PocketStrategyKind::ContourParallel),
        (
            "ZigZag",
            PocketStrategyKind::ZigZag {
                pass_angle_deg: 0.0,
            },
        ),
        (
            "Adaptive2D",
            PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                optimal_load: ParamLength::from_mm(1.8),
                ..AdaptiveClearingParams::default()
            }),
        ),
    ];

    for (stock_lbl, sx, sy) in stock_cases {
        let mut setup = Setup::new("s_bar", "Bar Setup", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Min,
                y: AxisAnchor::Center,
                z: AxisAnchor::Min,
            },
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(sx),
            depth_y: ParamLength::from_mm(sy),
            height_z: ParamLength::from_mm(12.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromBottom {
                bottom_allowance: ParamLength::from_mm(0.0),
            },
        };
        let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();

        let summary = extract_selection_features(
            &doc,
            &resolved,
            &[GeometrySelectionItem::PlanarFace {
                binding: binding.clone(),
            }],
        )
        .unwrap();
        match &summary.features[0] {
            ExtractedFeature25D::VerticalWall {
                wall_curve_wcs,
                is_convex_arc,
                ..
            } => {
                assert!(*is_convex_arc);
                assert!(
                    wall_curve_wcs
                        .segments
                        .iter()
                        .all(|s| matches!(s, ArcSegment2D::Arc { ccw: false, .. })),
                    "bar end must preserve exact CW ArcSegment2D::Arc segments"
                );
            }
            other => panic!("expected VerticalWall, got {other:?}"),
        }

        for (strat_lbl, strat_kind) in &strategy_cases {
            let case_lbl = format!("bar_end_{stock_lbl}_{strat_lbl}");
            let mut op = Operation::new(&case_lbl, &case_lbl, OperationKind::Pocket2D);
            op.tool_id = Some(tool.id.clone());
            op.preset_id = Some("al".to_string());
            op.selections.push(GeometrySelectionItem::PlanarFace {
                binding: binding.clone(),
            });
            op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(6.0);
            op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
            op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.boundary_mode = PocketBoundaryMode::SelectedPockets;
                p.strategy = strat_kind.clone();
                p.pass_order = PocketPassOrder::Auto;
                p.stepover = ParamLength::from_mm(2.4);
                p.finish_wall_pass = true;
            }

            let cancel = AtomicBool::new(false);
            let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
                doc: &doc,
                sketches: &[],
                setup: &resolved,
                op: &op,
                tool: &tool,
                clearing_tool: None,
                display_unit: DisplayUnit::Millimeter,
                is_first_tool_in_setup: true,
                upstream_rest: &[],
                carryover_stock: None,
                fixtures: &[],
                shared_avoid_regions: &[],
                cancel: &cancel,
            })
            .unwrap();

            assert_first_plunge_in_free_air_outside_stock(
                &tp,
                resolved.stock.aabb_wcs(),
                3.0,
                &case_lbl,
            );

            let engines: &[SimEngineKind] = if stock_lbl == "flush" {
                &[SimEngineKind::Heightmap, SimEngineKind::TriDexel]
            } else {
                &[SimEngineKind::Heightmap]
            };
            for &engine in engines {
                let sim = run_sim_oracle(&doc, &resolved, &op, &tool, &tp, engine, &case_lbl);

                // Both rectangular bar-end corners past arc tangency must be completely cleared
                // with zero residual corner cusps (arc center `(40, 0)`, `R = 15`).
                for (x, y) in [
                    (53.5, 13.5),
                    (53.5, -13.5),
                    (48.0, 14.2),
                    (48.0, -14.2),
                    (43.5, 14.8),
                    (43.5, -14.8),
                ] {
                    let z = sim.final_stock.sample_stock_z(x, y).unwrap_or(0.0);
                    assert!(
                        z <= 0.25,
                        "{case_lbl} ({engine:?}): residual corner cusp at ({x:.1}, {y:.1}): Z={z:.3}"
                    );
                }

                // Rounded bar interior must remain intact at `Z = 12.0`!
                for (x, y) in [
                    (10.0, 0.0),
                    (40.0, 0.0),
                    (52.0, 0.0),
                    (40.0, 12.0),
                    (40.0, -12.0),
                ] {
                    let z = sim.final_stock.sample_stock_z(x, y).unwrap();
                    assert!(
                        z >= 11.85,
                        "{case_lbl} ({engine:?}): bar interior gouged at ({x:.1}, {y:.1}): Z={z:.3}"
                    );
                }
            }
        }
    }
}

#[test]
fn sim_oracle_concave_cylindrical_notch_enters_from_free_air_and_clears_cavity() {
    let (doc, notch_fid) = load_open_cylindrical_notch_step();
    let mut setup = Setup::new("s_notch", "Notch Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(50.0),
        depth_y: ParamLength::from_mm(50.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let binding = doc.bind_face(notch_fid).unwrap();

    let summary = extract_selection_features(
        &doc,
        &resolved,
        &[GeometrySelectionItem::PlanarFace {
            binding: binding.clone(),
        }],
    )
    .unwrap();
    match &summary.features[0] {
        ExtractedFeature25D::VerticalWall {
            wall_curve_wcs,
            is_convex_arc,
            ..
        } => {
            assert!(!is_convex_arc);
            assert!(
                wall_curve_wcs
                    .segments
                    .iter()
                    .all(|s| matches!(s, ArcSegment2D::Arc { ccw: true, .. })),
                "concave notch must preserve exact CCW ArcSegment2D::Arc segments"
            );
        }
        other => panic!("expected VerticalWall, got {other:?}"),
    }

    let tool = make_flat_endmill(6.0);
    let mut op = Operation::new("op_notch", "Concave Notch Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(6.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::Auto;
        p.stepover = ParamLength::from_mm(2.4);
        p.finish_wall_pass = true;
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();

    assert_first_plunge_in_free_air_outside_stock(
        &tp,
        resolved.stock.aabb_wcs(),
        3.0,
        "concave_notch",
    );

    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let sim = run_sim_oracle(&doc, &resolved, &op, &tool, &tp, engine, "concave_notch");
        for (x, y) in [(42.5, 0.0), (46.0, 0.0), (48.0, 6.0), (48.0, -6.0)] {
            let z = sim.final_stock.sample_stock_z(x, y).unwrap_or(0.0);
            assert!(
                z <= 0.25,
                "concave_notch ({engine:?}): notch interior ({x}, {y}) expected cleared to Z=0, got {z:.3}"
            );
        }
        for (x, y) in [(25.0, 0.0), (45.0, 18.0), (45.0, -18.0)] {
            let z = sim.final_stock.sample_stock_z(x, y).unwrap();
            assert!(
                z >= 11.85,
                "concave_notch ({engine:?}): surrounding block ({x}, {y}) gouged! Z={z:.3}"
            );
        }
    }
}

#[test]
fn sim_oracle_multi_face_l_wall_chain_and_adjacent_wall_anti_gouge() {
    // L-shaped solid `[0,40]^2 \ [16,40]x[0,24]` extruded over `z ∈ [0, 12]`:
    // Two interior vertical walls meet at `(16, 24)`:
    // - wall A at `x = 16, y ∈ [0, 24]` facing `+X`
    // - wall B at `y = 24, x ∈ [16, 40]` facing `-Y`
    let l_verts = [
        (0.0, 0.0),
        (16.0, 0.0),
        (16.0, 24.0),
        (40.0, 24.0),
        (40.0, 40.0),
        (0.0, 40.0),
    ];
    let l_edges = [
        StepXyEdge::Line,
        StepXyEdge::Line,
        StepXyEdge::Line,
        StepXyEdge::Line,
        StepXyEdge::Line,
        StepXyEdge::Line,
    ];
    let step = build_extruded_xy_step("l_wall.step", &l_verts, &l_edges, 0.0, 12.0);
    let doc = MonstertruckKernel
        .load_step_bytes("l_wall.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    let wall_a = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.x > 0.99 && (origin_mm.x - 16.0).abs() < 0.05
            )
        })
        .unwrap()
        .id;
    let wall_b = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.y < -0.99 && (origin_mm.y - 24.0).abs() < 0.05
            )
        })
        .unwrap()
        .id;

    let mut setup = Setup::new("s_lwall", "L-Wall Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(40.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let tool = make_flat_endmill(6.0);
    let cancel = AtomicBool::new(false);

    // Case 1: Select BOTH vertical walls (`wall_a` + `wall_b`) -> stitched L-chain!
    let mut op_l = Operation::new("op_lchain", "L-Wall Chain", OperationKind::Pocket2D);
    op_l.tool_id = Some(tool.id.clone());
    op_l.preset_id = Some("al".to_string());
    op_l.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(wall_a).unwrap(),
    });
    op_l.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(wall_b).unwrap(),
    });
    op_l.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_l.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op_l.passes.multiple_depths = true;
    op_l.passes.max_stepdown = ParamLength::from_mm(6.0);
    op_l.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_l.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op_l.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.5);
        p.finish_wall_pass = true;
    }

    let tp_l = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_l,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert_first_plunge_in_free_air_outside_stock(
        &tp_l,
        resolved.stock.aabb_wcs(),
        3.0,
        "l_wall_chain",
    );
    let sim_l = run_sim_oracle(
        &doc,
        &resolved,
        &op_l,
        &tool,
        &tp_l,
        SimEngineKind::Heightmap,
        "l_wall_chain",
    );
    for (x, y) in [(28.0, 12.0), (36.0, 4.0), (22.0, 18.0)] {
        let z = sim_l.final_stock.sample_stock_z(x, y).unwrap_or(0.0);
        assert!(
            z <= 0.25,
            "l_wall_chain: open quadrant ({x}, {y}) expected cleared to Z=0, got {z:.3}"
        );
    }
    for (x, y) in [(8.0, 12.0), (28.0, 32.0)] {
        let z = sim_l.final_stock.sample_stock_z(x, y).unwrap();
        assert!(
            z >= 11.85,
            "l_wall_chain: solid L-body ({x}, {y}) gouged! Z={z:.3}"
        );
    }

    // Case 2: Select ONLY `wall_a` (`x = 16`); automatic part Z-slab anti-gouge MUST protect the
    // unselected perpendicular wall at `y >= 24`!
    let mut op_single = op_l;
    op_single.id = "op_adj_guard".to_string();
    op_single.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(wall_a).unwrap(),
    }];
    let tp_s = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op_single,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    let sim_s = run_sim_oracle(
        &doc,
        &resolved,
        &op_single,
        &tool,
        &tp_s,
        SimEngineKind::Heightmap,
        "adjacent_wall_anti_gouge",
    );
    let z_open = sim_s.final_stock.sample_stock_z(28.0, 12.0).unwrap_or(0.0);
    assert!(
        z_open <= 0.25,
        "adjacent_wall_anti_gouge: open quadrant expected cleared, got Z={z_open:.3}"
    );
    let z_guard = sim_s.final_stock.sample_stock_z(28.0, 32.0).unwrap();
    assert!(
        z_guard >= 11.85,
        "adjacent_wall_anti_gouge: unselected perpendicular wall gouged! Z={z_guard:.3}"
    );
}

#[test]
fn sim_oracle_vertical_extruded_nurbs_wall_clears_air_side_zero_gouges() {
    // Reclassify the vertical curved cylindrical wall of the rounded bar as `SurfaceKind::OtherNurbs`
    // to exercise the exact NURBS vertical-wall extraction & open-pocket clearing path end-to-end!
    let (mut doc, wall_fid) = load_rounded_end_bar_step();
    doc.faces[wall_fid.0 as usize].surface = SurfaceKind::OtherNurbs;

    let mut setup = Setup::new("s_nurbs", "NURBS Wall Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Min,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(55.0),
        depth_y: ParamLength::from_mm(30.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let binding = doc.bind_face(wall_fid).unwrap();
    let summary = extract_selection_features(
        &doc,
        &resolved,
        &[GeometrySelectionItem::PlanarFace {
            binding: binding.clone(),
        }],
    )
    .unwrap();
    assert!(matches!(
        summary.features[0],
        ExtractedFeature25D::VerticalWall { .. }
    ));

    let tool = make_flat_endmill(6.0);
    let mut op = Operation::new("op_nurbs", "Vertical NURBS Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.heights.top = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(6.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(2.4);
        p.finish_wall_pass = true;
    }

    let cancel = AtomicBool::new(false);
    let tp = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap();
    assert_first_plunge_in_free_air_outside_stock(
        &tp,
        resolved.stock.aabb_wcs(),
        3.0,
        "vertical_nurbs",
    );

    let sim = run_sim_oracle(
        &doc,
        &resolved,
        &op,
        &tool,
        &tp,
        SimEngineKind::Heightmap,
        "vertical_nurbs",
    );
    for (x, y) in [(53.5, 13.5), (53.5, -13.5)] {
        let z = sim.final_stock.sample_stock_z(x, y).unwrap_or(0.0);
        assert!(
            z <= 0.25,
            "vertical_nurbs: air-side corner ({x}, {y}) expected cleared, got Z={z:.3}"
        );
    }
    let z_bar = sim.final_stock.sample_stock_z(40.0, 0.0).unwrap();
    assert!(
        z_bar >= 11.85,
        "vertical_nurbs: solid bar gouged! Z={z_bar:.3}"
    );
}

#[test]
fn negative_sloped_and_tilted_faces_fail_with_unsupported_pocket_face_orientation() {
    // 1. 45° sloped planar chamfer face
    let sloped_xz = [
        (0.0, 0.0),
        (30.0, 0.0),
        (30.0, 10.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let step = build_extruded_xz_profile_step("sloped_block.step", &sloped_xz, -15.0, 15.0);
    let doc = MonstertruckKernel
        .load_step_bytes(
            "sloped_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .unwrap();
    let sloped_fid = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. }
                if normal.z.abs() > 0.5 && normal.z.abs() < 0.85
            )
        })
        .unwrap()
        .id;

    let mut setup = Setup::new("s_slope", "Slope Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup.resolve(&doc, DisplayUnit::Millimeter).unwrap();
    let tool = make_flat_endmill(6.0);
    let cancel = AtomicBool::new(false);

    let mut op = Operation::new("op_slope", "Sloped Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al".to_string());
    op.selections.push(GeometrySelectionItem::PlanarFace {
        binding: doc.bind_face(sloped_fid).unwrap(),
    });

    let err = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc,
        sketches: &[],
        setup: &resolved,
        op: &op,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .expect_err("sloped 45° face must fail Pocket2D");
    assert!(matches!(
        err,
        CamError::UnsupportedPocketFaceOrientation { .. }
    ));

    // 2. Tilted cylinder (axis 45° from Z) must also fail with `UnsupportedPocketFaceOrientation`.
    let (mut doc_tilted, cyl_fid) = load_rounded_end_bar_step();
    if let SurfaceKind::Cylinder { axis_dir, .. } =
        &mut doc_tilted.faces[cyl_fid.0 as usize].surface
    {
        *axis_dir = DVec3::new(1.0, 0.0, 1.0).normalize();
    }
    let resolved_t = setup.resolve(&doc_tilted, DisplayUnit::Millimeter).unwrap();
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: doc_tilted.bind_face(cyl_fid).unwrap(),
    }];
    let err_t = generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc: &doc_tilted,
        sketches: &[],
        setup: &resolved_t,
        op: &op,
        tool: &tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .expect_err("tilted cylinder must fail Pocket2D");
    assert!(matches!(
        err_t,
        CamError::UnsupportedPocketFaceOrientation { .. }
    ));
}
