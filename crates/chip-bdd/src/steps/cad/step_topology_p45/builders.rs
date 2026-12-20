//! Parametric ISO-10303-21 STEP geometry builders for curved surfaces, stepped cylinders, and
//! nested SRRWT assemblies.

use std::f64::consts::{FRAC_PI_3, TAU};

use chip_math::{Aabb3, DVec3, RigidFrame3};

pub(crate) fn wrap_step_brep(name: &str, desc: &str, entities: &str) -> String {
    format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('{desc}'),'2;1');
FILE_NAME('{name}.step','2026-12-15T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('{name}','{name}','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('{name}',#16);
{entities}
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

/// Builds a STEP stepped cylindrical shell with an interior 60° radial cutout window.
pub(super) fn build_parametric_stepped_holed_cylinder_step(
    r_mm: f64,
    z_hi: f64,
    z_lo: f64,
    z_win_lo: f64,
    z_win_hi: f64,
) -> (String, [f64; 3], f64) {
    let x_win = 0.5 * r_mm;
    let y_win = 0.5 * 3.0_f64.sqrt() * r_mm;
    let entities = format!(
        "\
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21,#22,#23),#40,.F.);
#21 = FACE_BOUND('',#24,.T.);
#22 = FACE_BOUND('',#25,.T.);
#23 = FACE_BOUND('',#26,.T.);
#24 = EDGE_LOOP('',(#100));
#25 = EDGE_LOOP('',(#101,#102,#103,#104));
#26 = EDGE_LOOP('',(#105,#106,#107,#108));
#100 = ORIENTED_EDGE('',*,*,#30,.T.);
#101 = ORIENTED_EDGE('',*,*,#31,.T.);
#102 = ORIENTED_EDGE('',*,*,#32,.T.);
#103 = ORIENTED_EDGE('',*,*,#33,.T.);
#104 = ORIENTED_EDGE('',*,*,#34,.T.);
#105 = ORIENTED_EDGE('',*,*,#35,.T.);
#106 = ORIENTED_EDGE('',*,*,#36,.T.);
#107 = ORIENTED_EDGE('',*,*,#37,.F.);
#108 = ORIENTED_EDGE('',*,*,#38,.F.);
#30 = EDGE_CURVE('',#50,#50,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#53,#62,.T.);
#33 = EDGE_CURVE('',#53,#54,#63,.T.);
#34 = EDGE_CURVE('',#54,#51,#64,.T.);
#35 = EDGE_CURVE('',#55,#56,#65,.T.);
#36 = EDGE_CURVE('',#56,#57,#66,.T.);
#37 = EDGE_CURVE('',#58,#57,#67,.T.);
#38 = EDGE_CURVE('',#55,#58,#68,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,{r_mm:.6});
#41 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#42 = CARTESIAN_POINT('',(0.,0.,-5.));
#50 = VERTEX_POINT('',#200);
#51 = VERTEX_POINT('',#201);
#52 = VERTEX_POINT('',#202);
#53 = VERTEX_POINT('',#203);
#54 = VERTEX_POINT('',#204);
#55 = VERTEX_POINT('',#205);
#56 = VERTEX_POINT('',#206);
#57 = VERTEX_POINT('',#207);
#58 = VERTEX_POINT('',#208);
#200 = CARTESIAN_POINT('',({r_mm:.6},0.,0.));
#201 = CARTESIAN_POINT('',({r_mm:.6},0.,{z_hi:.6}));
#202 = CARTESIAN_POINT('',(-{r_mm:.6},0.,{z_hi:.6}));
#203 = CARTESIAN_POINT('',(-{r_mm:.6},0.,{z_lo:.6}));
#204 = CARTESIAN_POINT('',({r_mm:.6},0.,{z_lo:.6}));
#205 = CARTESIAN_POINT('',({x_win:.9},{y_win:.9},{z_win_lo:.6}));
#206 = CARTESIAN_POINT('',(-{x_win:.9},{y_win:.9},{z_win_lo:.6}));
#207 = CARTESIAN_POINT('',(-{x_win:.9},{y_win:.9},{z_win_hi:.6}));
#208 = CARTESIAN_POINT('',({x_win:.9},{y_win:.9},{z_win_hi:.6}));
#60 = CIRCLE('',#210,{r_mm:.6});
#210 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#61 = CIRCLE('',#211,{r_mm:.6});
#211 = AXIS2_PLACEMENT_3D('',#212,#13,#14);
#212 = CARTESIAN_POINT('',(0.,0.,{z_hi:.6}));
#62 = LINE('',#202,#213);
#213 = VECTOR('',#214,1.);
#214 = DIRECTION('',(0.,0.,-1.));
#63 = CIRCLE('',#215,{r_mm:.6});
#215 = AXIS2_PLACEMENT_3D('',#216,#13,#14);
#216 = CARTESIAN_POINT('',(0.,0.,{z_lo:.6}));
#64 = LINE('',#204,#217);
#217 = VECTOR('',#13,1.);
#65 = CIRCLE('',#218,{r_mm:.6});
#218 = AXIS2_PLACEMENT_3D('',#219,#13,#14);
#219 = CARTESIAN_POINT('',(0.,0.,{z_win_lo:.6}));
#66 = LINE('',#206,#217);
#67 = CIRCLE('',#220,{r_mm:.6});
#220 = AXIS2_PLACEMENT_3D('',#221,#13,#14);
#221 = CARTESIAN_POINT('',(0.,0.,{z_win_hi:.6}));
#68 = LINE('',#205,#217);
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.T.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#30,.T.);
#84 = PLANE('',#210);"
    );
    let expected_area_mm2 =
        TAU * r_mm * 0.5 * (z_hi + z_lo) - (FRAC_PI_3 * r_mm) * (z_win_hi - z_win_lo);
    (
        wrap_step_brep(
            "SteppedHoledCyl",
            "Non-Planar Periodic Cylinder With Cutout Window",
            &entities,
        ),
        [2.0 * r_mm, 2.0 * r_mm, z_hi],
        expected_area_mm2,
    )
}

/// Builds a watertight spherical dome STEP solid (`SPHERICAL_SURFACE` capped by top and bottom planes).
pub(super) fn build_spherical_dome_step(r_mm: f64, phi_top_deg: f64) -> (String, [f64; 3]) {
    let phi = phi_top_deg.to_radians();
    let r_top = r_mm * phi.cos();
    let z_top = r_mm * phi.sin();
    let entities = format!(
        "\
#16 = CLOSED_SHELL('',(#20,#21,#22));
#30 = DIRECTION('',(0.,0.,-1.));
#31 = DIRECTION('',(0.,1.,0.));
#32 = DIRECTION('',(0.,-1.,0.));
#33 = CARTESIAN_POINT('',(0.,0.,{z_top:.6}));
#34 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#35 = AXIS2_PLACEMENT_3D('',#33,#13,#14);
#36 = AXIS2_PLACEMENT_3D('',#12,#30,#14);
#37 = AXIS2_PLACEMENT_3D('',#12,#32,#14);
#40 = SPHERICAL_SURFACE('',#34,{r_mm:.6});
#41 = PLANE('',#35);
#42 = PLANE('',#36);
#50 = CARTESIAN_POINT('',({r_mm:.6},0.,0.));
#51 = CARTESIAN_POINT('',({r_top:.6},0.,{z_top:.6}));
#52 = VERTEX_POINT('',#50);
#53 = VERTEX_POINT('',#51);
#60 = CIRCLE('',#34,{r_mm:.6});
#61 = CIRCLE('',#35,{r_top:.6});
#62 = CIRCLE('',#37,{r_mm:.6});
#70 = EDGE_CURVE('',#52,#52,#60,.T.);
#71 = EDGE_CURVE('',#53,#53,#61,.T.);
#72 = EDGE_CURVE('',#52,#53,#62,.T.);
#80 = ORIENTED_EDGE('',*,*,#70,.T.);
#81 = ORIENTED_EDGE('',*,*,#72,.T.);
#82 = ORIENTED_EDGE('',*,*,#71,.F.);
#83 = ORIENTED_EDGE('',*,*,#72,.F.);
#84 = EDGE_LOOP('',(#80,#81,#82,#83));
#85 = FACE_OUTER_BOUND('',#84,.T.);
#20 = ADVANCED_FACE('SphericalDome',(#85),#40,.T.);
#90 = ORIENTED_EDGE('',*,*,#71,.T.);
#91 = EDGE_LOOP('',(#90));
#92 = FACE_OUTER_BOUND('',#91,.T.);
#21 = ADVANCED_FACE('TopCap',(#92),#41,.T.);
#93 = ORIENTED_EDGE('',*,*,#70,.F.);
#94 = EDGE_LOOP('',(#93));
#95 = FACE_OUTER_BOUND('',#94,.T.);
#22 = ADVANCED_FACE('BottomCap',(#95),#42,.T.);"
    );
    (
        wrap_step_brep("SphericalDome", "Analytic Spherical Dome Solid", &entities),
        [2.0 * r_mm, 2.0 * r_mm, z_top],
    )
}

/// Builds a 3-level nested ISO-10303-21 STEP assembly (`RootAssembly` -> `SubAssembly` -> `LeafBlock` × 2).
pub(super) fn build_nested_srrwt_assembly_step(
    block_size: [f64; 3],
    sub_tx: [f64; 3],
    leaf_b_tx: [f64; 3],
) -> (String, Aabb3, Vec<Aabb3>) {
    let [bx, by, bz] = block_size;
    let [sx, sy, sz] = sub_tx;
    let [lx, ly, lz] = leaf_b_tx;

    let step = format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('3-Level Nested SRRWT STEP Assembly'),'2;1');
FILE_NAME('nested_srrwt_assembly.step','2026-12-15T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = PRODUCT_CONTEXT('',#2,'mechanical');
#4 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');

#10 = PRODUCT('RootAssy','RootAssy','',(#3));
#11 = PRODUCT_DEFINITION_FORMATION('','',#10);
#12 = PRODUCT_DEFINITION('design','',#11,#4);
#13 = PRODUCT_DEFINITION_SHAPE('','',#12);
#14 = SHAPE_DEFINITION_REPRESENTATION(#13,#15);
#15 = SHAPE_REPRESENTATION('RootAssy',(#16,#17),#900);
#16 = AXIS2_PLACEMENT_3D('root_origin',#20,#21,#22);
#17 = AXIS2_PLACEMENT_3D('sub_target',#23,#21,#24);
#20 = CARTESIAN_POINT('',(0.,0.,0.));
#21 = DIRECTION('',(0.,0.,1.));
#22 = DIRECTION('',(1.,0.,0.));
#23 = CARTESIAN_POINT('',({sx:.6},{sy:.6},{sz:.6}));
#24 = DIRECTION('',(0.,1.,0.));

#30 = PRODUCT('SubAssy','SubAssy','',(#3));
#31 = PRODUCT_DEFINITION_FORMATION('','',#30);
#32 = PRODUCT_DEFINITION('design','',#31,#4);
#33 = PRODUCT_DEFINITION_SHAPE('','',#32);
#34 = SHAPE_DEFINITION_REPRESENTATION(#33,#35);
#35 = SHAPE_REPRESENTATION('SubAssy',(#36,#37,#38),#900);
#36 = AXIS2_PLACEMENT_3D('sub_origin',#20,#21,#22);
#37 = AXIS2_PLACEMENT_3D('leaf_a_target',#20,#21,#22);
#38 = AXIS2_PLACEMENT_3D('leaf_b_target',#39,#21,#22);
#39 = CARTESIAN_POINT('',({lx:.6},{ly:.6},{lz:.6}));

#50 = PRODUCT('LeafPart','LeafPart','',(#3));
#51 = PRODUCT_DEFINITION_FORMATION('','',#50);
#52 = PRODUCT_DEFINITION('design','',#51,#4);
#53 = PRODUCT_DEFINITION_SHAPE('','',#52);
#54 = SHAPE_DEFINITION_REPRESENTATION(#53,#55);
#55 = ADVANCED_BREP_SHAPE_REPRESENTATION('LeafRep',(#56,#57),#900);
#56 = AXIS2_PLACEMENT_3D('leaf_origin',#20,#21,#22);
#57 = MANIFOLD_SOLID_BREP('LeafSolid',#200);

#60 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Sub_Inst','',#12,#32,$);
#61 = PRODUCT_DEFINITION_SHAPE('','',#60);
#62 = ITEM_DEFINED_TRANSFORMATION('','',#36,#17);
#63 = ( REPRESENTATION_RELATIONSHIP('','',#35,#15) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#62) SHAPE_REPRESENTATION_RELATIONSHIP() );
#64 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#63,#61);

#70 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Leaf_A','',#32,#52,$);
#71 = PRODUCT_DEFINITION_SHAPE('','',#70);
#72 = ITEM_DEFINED_TRANSFORMATION('','',#56,#37);
#73 = ( REPRESENTATION_RELATIONSHIP('','',#55,#35) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#72) SHAPE_REPRESENTATION_RELATIONSHIP() );
#74 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#73,#71);

#80 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('3','Leaf_B','',#32,#52,$);
#81 = PRODUCT_DEFINITION_SHAPE('','',#80);
#82 = ITEM_DEFINED_TRANSFORMATION('','',#38,#56);
#83 = ( REPRESENTATION_RELATIONSHIP('','',#35,#55) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#82) SHAPE_REPRESENTATION_RELATIONSHIP() );
#84 = CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#83,#81);

#101 = DIRECTION('',(0.,0.,-1.));
#102 = DIRECTION('',(-1.,0.,0.));
#103 = DIRECTION('',(0.,-1.,0.));
#104 = VECTOR('',#22,1.);
#105 = VECTOR('',#24,1.);
#106 = VECTOR('',#21,1.);
#107 = VECTOR('',#102,1.);
#108 = VECTOR('',#103,1.);

#110 = CARTESIAN_POINT('',(0.,0.,0.));
#111 = CARTESIAN_POINT('',({bx:.6},0.,0.));
#112 = CARTESIAN_POINT('',({bx:.6},{by:.6},0.));
#113 = CARTESIAN_POINT('',(0.,{by:.6},0.));
#114 = CARTESIAN_POINT('',(0.,0.,{bz:.6}));
#115 = CARTESIAN_POINT('',({bx:.6},0.,{bz:.6}));
#116 = CARTESIAN_POINT('',({bx:.6},{by:.6},{bz:.6}));
#117 = CARTESIAN_POINT('',(0.,{by:.6},{bz:.6}));
#120 = VERTEX_POINT('',#110); #121 = VERTEX_POINT('',#111); #122 = VERTEX_POINT('',#112); #123 = VERTEX_POINT('',#113);
#124 = VERTEX_POINT('',#114); #125 = VERTEX_POINT('',#115); #126 = VERTEX_POINT('',#116); #127 = VERTEX_POINT('',#117);

#130 = LINE('',#110,#104); #140 = EDGE_CURVE('',#120,#121,#130,.T.);
#131 = LINE('',#111,#105); #141 = EDGE_CURVE('',#121,#122,#131,.T.);
#132 = LINE('',#112,#107); #142 = EDGE_CURVE('',#122,#123,#132,.T.);
#133 = LINE('',#113,#108); #143 = EDGE_CURVE('',#123,#120,#133,.T.);
#134 = LINE('',#114,#104); #144 = EDGE_CURVE('',#124,#125,#134,.T.);
#135 = LINE('',#115,#105); #145 = EDGE_CURVE('',#125,#126,#135,.T.);
#136 = LINE('',#116,#107); #146 = EDGE_CURVE('',#126,#127,#136,.T.);
#137 = LINE('',#117,#108); #147 = EDGE_CURVE('',#127,#124,#137,.T.);
#138 = LINE('',#110,#106); #148 = EDGE_CURVE('',#120,#124,#138,.T.);
#139 = LINE('',#111,#106); #149 = EDGE_CURVE('',#121,#125,#139,.T.);
#150 = LINE('',#112,#106); #151 = EDGE_CURVE('',#122,#126,#150,.T.);
#152 = LINE('',#113,#106); #153 = EDGE_CURVE('',#123,#127,#152,.T.);

#200 = CLOSED_SHELL('',(#210,#220,#230,#240,#250,#260));
#211 = AXIS2_PLACEMENT_3D('',#110,#101,#22); #212 = PLANE('',#211);
#213 = ORIENTED_EDGE('',*,*,#143,.F.); #214 = ORIENTED_EDGE('',*,*,#142,.F.);
#215 = ORIENTED_EDGE('',*,*,#141,.F.); #216 = ORIENTED_EDGE('',*,*,#140,.F.);
#217 = EDGE_LOOP('',(#213,#214,#215,#216)); #218 = FACE_OUTER_BOUND('',#217,.T.);
#210 = ADVANCED_FACE('',(#218),#212,.T.);

#221 = AXIS2_PLACEMENT_3D('',#114,#21,#22); #222 = PLANE('',#221);
#223 = ORIENTED_EDGE('',*,*,#144,.T.); #224 = ORIENTED_EDGE('',*,*,#145,.T.);
#225 = ORIENTED_EDGE('',*,*,#146,.T.); #226 = ORIENTED_EDGE('',*,*,#147,.T.);
#227 = EDGE_LOOP('',(#223,#224,#225,#226)); #228 = FACE_OUTER_BOUND('',#227,.T.);
#220 = ADVANCED_FACE('',(#228),#222,.T.);

#231 = AXIS2_PLACEMENT_3D('',#110,#103,#22); #232 = PLANE('',#231);
#233 = ORIENTED_EDGE('',*,*,#140,.T.); #234 = ORIENTED_EDGE('',*,*,#149,.T.);
#235 = ORIENTED_EDGE('',*,*,#144,.F.); #236 = ORIENTED_EDGE('',*,*,#148,.F.);
#237 = EDGE_LOOP('',(#233,#234,#235,#236)); #238 = FACE_OUTER_BOUND('',#237,.T.);
#230 = ADVANCED_FACE('',(#238),#232,.T.);

#241 = AXIS2_PLACEMENT_3D('',#111,#22,#24); #242 = PLANE('',#241);
#243 = ORIENTED_EDGE('',*,*,#141,.T.); #244 = ORIENTED_EDGE('',*,*,#151,.T.);
#245 = ORIENTED_EDGE('',*,*,#145,.F.); #246 = ORIENTED_EDGE('',*,*,#149,.F.);
#247 = EDGE_LOOP('',(#243,#244,#245,#246)); #248 = FACE_OUTER_BOUND('',#247,.T.);
#240 = ADVANCED_FACE('',(#248),#242,.T.);

#251 = AXIS2_PLACEMENT_3D('',#112,#24,#102); #252 = PLANE('',#251);
#253 = ORIENTED_EDGE('',*,*,#142,.T.); #254 = ORIENTED_EDGE('',*,*,#153,.T.);
#255 = ORIENTED_EDGE('',*,*,#146,.F.); #256 = ORIENTED_EDGE('',*,*,#151,.F.);
#257 = EDGE_LOOP('',(#253,#254,#255,#256)); #258 = FACE_OUTER_BOUND('',#257,.T.);
#250 = ADVANCED_FACE('',(#258),#252,.T.);

#261 = AXIS2_PLACEMENT_3D('',#113,#102,#103); #262 = PLANE('',#261);
#263 = ORIENTED_EDGE('',*,*,#143,.T.); #264 = ORIENTED_EDGE('',*,*,#148,.T.);
#265 = ORIENTED_EDGE('',*,*,#147,.F.); #266 = ORIENTED_EDGE('',*,*,#153,.F.);
#267 = EDGE_LOOP('',(#263,#264,#265,#266)); #268 = FACE_OUTER_BOUND('',#267,.T.);
#260 = ADVANCED_FACE('',(#268),#262,.T.);

#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
"
    );

    let sub_frame = RigidFrame3 {
        origin_mm: DVec3::new(sx, sy, sz),
        x_axis: DVec3::Y,
        y_axis: DVec3::NEG_X,
        z_axis: DVec3::Z,
    };
    let box_aabb_under = |local_offset: DVec3| -> Aabb3 {
        let mut aabb = Aabb3::EMPTY;
        for &x in &[0.0, bx] {
            for &y in &[0.0, by] {
                for &z in &[0.0, bz] {
                    let p_sub = DVec3::new(x, y, z) + local_offset;
                    aabb.extend_point(sub_frame.local_to_world_point(p_sub));
                }
            }
        }
        aabb
    };
    let aabb_a = box_aabb_under(DVec3::ZERO);
    let aabb_b = box_aabb_under(DVec3::new(lx, ly, lz));
    let combined = aabb_a.union(&aabb_b);
    (step, combined, vec![aabb_a, aabb_b])
}
