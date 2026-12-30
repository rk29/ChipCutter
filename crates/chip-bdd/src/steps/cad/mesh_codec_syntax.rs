//! Triangle mesh codec syntax variant and archive safety BDD steps
//! (`behavior/cad/mesh_codec_syntax_and_safety.feature`).
//!
//! Exercises `chip-mesh-io` (`obj.rs`, `stl.rs`, `threemf.rs`, `lib.rs`) strictly through
//! `world.driver.import_mesh` across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`).

use std::fmt::Write as _;

use chip_cad::{CadDocument, CadError};

use super::{mesh_edge_cases::verify_mesh_import_error_class, state::CAD_BOUND_TOL_MM};
use crate::{
    builders::geometry::{box_stl_bytes, build_stored_zip_bytes},
    registry::{StepError, StepRegistry},
    steps::params::{
        MeshBinaryAndBoundsFault, MeshImportErrorClass, MeshSyntaxFixtureKind, TextMeshSyntaxFault,
        ThreeMfArchiveSafetyFault,
    },
    template::StepArgs,
    world::BddWorld,
};

/// Scenario state for `behavior/cad/mesh_codec_syntax_and_safety.feature`.
#[derive(Debug, Default)]
pub struct MeshCodecSyntaxState {
    pub pending_positive_file: Option<(String, Vec<u8>)>,
    pub imported_doc: Option<CadDocument>,
    pub pending_fault_file: Option<(String, Vec<u8>)>,
    pub last_fault_error: Option<CadError>,
}

impl MeshCodecSyntaxState {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.last_fault_error.is_some() {
            return None;
        }
        Some(Self {
            pending_positive_file: self.pending_positive_file.clone(),
            imported_doc: self.imported_doc.clone(),
            pending_fault_file: self.pending_fault_file.clone(),
            last_fault_error: None,
        })
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "a centimeter OBJ box mesh file of size {w_cm:VarNum} by {d_cm:VarNum} by {h_cm:VarNum} cm with BOM, named object, and inline comments on disk",
        given_cm_obj_bom_named_comments,
    );
    reg.given_template(
        "an unnamed quad-facet ASCII STL box mesh file of size {w:VarNum} by {d:VarNum} by {h:VarNum} mm with UTF-8 BOM on disk",
        given_unnamed_quad_ascii_stl_bom,
    );
    reg.given_template(
        "a binary STL box mesh file of size {w:VarNum} by {d:VarNum} by {h:VarNum} mm whose header starts with solid on disk",
        given_solid_prefixed_binary_stl,
    );
    reg.given_template(
        "a namespaced single-quoted 3MF box archive of size {w:VarNum} by {d:VarNum} by {h:VarNum} mm with custom relationships and XML comments on disk",
        given_namespaced_single_quoted_3mf,
    );
    reg.when_param(
        "I import the {kind:MeshSyntaxFixtureKind} mesh syntax fixture",
        when_import_syntax_fixture,
    );
    reg.then_template(
        "the imported syntax mesh has bounding dimensions {w:VarNum} by {d:VarNum} by {h:VarNum} mm within geometric tolerance",
        then_syntax_mesh_bounds_match,
    );
    reg.then_template(
        "the imported syntax mesh reports at least {min:usize} triangles",
        then_syntax_mesh_min_triangles,
    );

    reg.given_param(
        "a text mesh file on disk containing the {fault:TextMeshSyntaxFault} syntax fault",
        given_text_mesh_syntax_fault,
    );
    reg.when_param(
        "I attempt to import the {fault:TextMeshSyntaxFault} text mesh syntax fault file",
        when_attempt_import_text_syntax_fault,
    );
    reg.given_param(
        "a 3MF archive on disk containing the {fault:ThreeMfArchiveSafetyFault} archive safety fault",
        given_threemf_safety_fault,
    );
    reg.when_param(
        "I attempt to import the {fault:ThreeMfArchiveSafetyFault} 3MF archive safety fault file",
        when_attempt_import_threemf_safety_fault,
    );
    reg.given_param(
        "a mesh file on disk containing the {fault:MeshBinaryAndBoundsFault} binary or bounds fault",
        given_binary_and_bounds_fault,
    );
    reg.when_param(
        "I attempt to import the {fault:MeshBinaryAndBoundsFault} binary or bounds fault file",
        when_attempt_import_binary_and_bounds_fault,
    );
    reg.then_param(
        "importing the syntax fault mesh fails with {error_class:MeshImportErrorClass}",
        then_syntax_fault_fails_with_class,
    );
}

// ── Positive mesh syntax fixture builders ────────────────────────────────────────────────────────

fn encode_cm_obj_bom_named(size_cm: [f64; 3]) -> Vec<u8> {
    let [sx, sy, sz] = size_cm;
    format!(
        "\u{feff}# unit = bogus_unknown_unit\n\
         # unit = cm\n\
         \n\
         o\n\
         o BracketBody # named object\n\
         o SecondObjectIgnored\n\
         g SecondaryGroup\n\
         # comment-only line\n\
         usemtl aluminum\n\
         s off\n\
         v 0.0 0.0 0.0 # v1\n\
         v {sx:.6} 0.0 0.0 # v2\n\
         v {sx:.6} {sy:.6} 0.0\n\
         v 0.0 {sy:.6} 0.0\n\
         v 0.0 0.0 {sz:.6}\n\
         v {sx:.6} 0.0 {sz:.6}\n\
         v {sx:.6} {sy:.6} {sz:.6}\n\
         v 0.0 {sy:.6} {sz:.6}\n\
         f 1 2 # degenerate 2-vertex face ignored\n\
         f 1 4 3 2 # bottom quad\n\
         f 5 6 7 8 # top quad\n\
         f 1 2 6 5\n\
         f 4 8 7 3\n\
         f 1 5 8 4\n\
         f 2 3 7 6\n"
    )
    .into_bytes()
}

fn encode_unnamed_quad_ascii_stl(size_mm: [f64; 3]) -> Vec<u8> {
    let [sx, sy, sz] = size_mm;
    let quads: [([f64; 3], [[f64; 3]; 4]); 6] = [
        (
            [0.0, 0.0, -1.0],
            [
                [0.0, 0.0, 0.0],
                [0.0, sy, 0.0],
                [sx, sy, 0.0],
                [sx, 0.0, 0.0],
            ],
        ),
        (
            [0.0, 0.0, 1.0],
            [[0.0, 0.0, sz], [sx, 0.0, sz], [sx, sy, sz], [0.0, sy, sz]],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [0.0, 0.0, 0.0],
                [sx, 0.0, 0.0],
                [sx, 0.0, sz],
                [0.0, 0.0, sz],
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [[0.0, sy, 0.0], [0.0, sy, sz], [sx, sy, sz], [sx, sy, 0.0]],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, sz],
                [0.0, sy, sz],
                [0.0, sy, 0.0],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [[sx, 0.0, 0.0], [sx, sy, 0.0], [sx, sy, sz], [sx, 0.0, sz]],
        ),
    ];
    let mut out = String::from("\u{feff}  SOLID\n\n");
    for (n, quad) in quads {
        let _ = writeln!(out, "  FACET normal {:.6} {:.6} {:.6}", n[0], n[1], n[2]);
        out.push_str("    OUTER LOOP\n");
        for v in quad {
            let _ = writeln!(out, "      VERTEX {:.6} {:.6} {:.6}", v[0], v[1], v[2]);
        }
        out.push_str("    ENDLOOP\n  ENDFACET\n");
    }
    out.push_str("ENDSOLID\nSOLID SecondNamedSolid\nENDSOLID\nSOLID ThirdIgnored\nENDSOLID\n");
    out.into_bytes()
}

fn encode_namespaced_single_quoted_3mf(size_mm: [f64; 3]) -> Vec<u8> {
    let [sx, sy, sz] = size_mm;
    let rels_xml = "<?xml version='1.0' encoding='UTF-8'?>\n\
        <!DOCTYPE Relationships>\n\
        <!-- custom relationship pointing to non-default model path -->\n\
        <r:Relationships xmlns:r='http://schemas.openxmlformats.org/package/2006/relationships'>\n\
          <r:Relationship Target='/Metadata/thumb.png' Id='rel0' Type='http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail'></r:Relationship>\n\
          <r:Relationship Id='rel_notarget' Type='http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel'/>\n\
          <r:Relationship Target='/CustomModels/part.model' Id='rel1' Type='http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel'/>\n\
        </r:Relationships>";
    let model_xml = format!(
        "<?xml version='1.0' encoding='UTF-8'?>\n\
         <!-- namespaced 3MF model with single-quoted attributes -->\n\
         <m:model unit='millimeter' xmlns:m='http://schemas.microsoft.com/3dmanufacturing/core/2015/02'>\n\
           <m:vertex x='0' y='0' z='0'/>\n\
           <m:triangle v1='0' v2='0' v3='0'/>\n\
           <m:component objectid='1'/>\n\
           <m:resources>\n\
             <m:object id='9' type='other'/>\n\
             <m:object id='1' name='CustomBracket' type='model'>\n\
               <m:mesh>\n\
                 <m:vertices>\n\
                   <m:vertex x='0' y='0' z='0'/>\n\
                   <m:vertex x='{sx:.6}' y='0' z='0'/>\n\
                   <m:vertex x='{sx:.6}' y='{sy:.6}' z='0'/>\n\
                   <m:vertex x='0' y='{sy:.6}' z='0'/>\n\
                   <m:vertex x='0' y='0' z='{sz:.6}'/>\n\
                   <m:vertex x='{sx:.6}' y='0' z='{sz:.6}'/>\n\
                   <m:vertex x='{sx:.6}' y='{sy:.6}' z='{sz:.6}'/>\n\
                   <m:vertex x='0' y='{sy:.6}' z='{sz:.6}'/>\n\
                 </m:vertices>\n\
                 <m:triangles>\n\
                   <m:triangle v1='0' v2='3' v3='2'/><m:triangle v1='0' v2='2' v3='1'/>\n\
                   <m:triangle v1='4' v2='5' v3='6'/><m:triangle v1='4' v2='6' v3='7'/>\n\
                   <m:triangle v1='0' v2='1' v3='5'/><m:triangle v1='0' v2='5' v3='4'/>\n\
                   <m:triangle v1='3' v2='7' v3='6'/><m:triangle v1='3' v2='6' v3='2'/>\n\
                   <m:triangle v1='0' v2='4' v3='7'/><m:triangle v1='0' v2='7' v3='3'/>\n\
                   <m:triangle v1='1' v2='2' v3='6'/><m:triangle v1='1' v2='6' v3='5'/>\n\
                 </m:triangles>\n\
               </m:mesh>\n\
             </m:object>\n\
             <m:object id='2' name='SecondaryWrapper' type='model'>\n\
               <m:components><m:component objectid='1'/></m:components>\n\
             </m:object>\n\
           </m:resources>\n\
           <m:build><m:item objectid='1'/><m:item objectid='2'/></m:build>\n\
         </m:model>"
    );
    build_stored_zip_bytes(&[
        ("_rels/.rels", rels_xml.as_bytes()),
        ("CustomModels/part.model", model_xml.as_bytes()),
    ])
}

/// Builds a compact valid ZIP container whose single entry declares a 200 MiB uncompressed size
/// (compressed method 8 / deflate) so `chip-mesh-io` rejects it immediately via
/// `total_uncompressed > MAX_MESH_UNPACK_BYTES` without allocating 128 MiB of RAM.
fn build_declared_zip_bomb_3mf() -> Vec<u8> {
    let mut zip = build_stored_zip_bytes(&[("3D/3dmodel.model", b"<model/>")]);
    let fake_uncompressed: u32 = 200 * 1024 * 1024;
    // Patch local file header uncompressed size (offset 22..26).
    if zip.len() >= 26 && &zip[0..4] == b"PK\x03\x04" {
        zip[22..26].copy_from_slice(&fake_uncompressed.to_le_bytes());
    }
    // Patch central directory header uncompressed size (signature PK\x01\x02, +24..+28).
    if let Some(cd_pos) = zip.windows(4).position(|w| w == b"PK\x01\x02")
        && cd_pos + 28 <= zip.len()
    {
        zip[cd_pos + 24..cd_pos + 28].copy_from_slice(&fake_uncompressed.to_le_bytes());
    }
    zip
}

fn build_dag_triangle_cap_3mf() -> Vec<u8> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter"><resources>"#,
    );
    xml.push_str(
        r#"<object id="1" type="model"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles>"#,
    );
    for _ in 0..200 {
        xml.push_str(r#"<triangle v1="0" v2="1" v3="2"/>"#);
    }
    xml.push_str("</triangles></mesh></object>");
    for lvl in 2..=17 {
        let prev = lvl - 1;
        let _ = write!(
            xml,
            r#"<object id="{lvl}" type="model"><components><component objectid="{prev}"/><component objectid="{prev}"/></components></object>"#
        );
    }
    xml.push_str(r#"</resources><build><item objectid="17"/></build></model>"#);
    build_stored_zip_bytes(&[("3D/3dmodel.model", xml.as_bytes())])
}

fn wrap_3mf_xml(xml: &str) -> Vec<u8> {
    build_stored_zip_bytes(&[("3D/3dmodel.model", xml.as_bytes())])
}

// ── Step handlers ────────────────────────────────────────────────────────────────────────────────

fn given_cm_obj_bom_named_comments(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dims = [
        args.var_num("w_cm")?,
        args.var_num("d_cm")?,
        args.var_num("h_cm")?,
    ];
    let bytes = encode_cm_obj_bom_named(dims);
    world.cad_state.codec_syntax.pending_positive_file =
        Some(("cm_bom_named.obj".to_string(), bytes));
    world.cad_state.codec_syntax.imported_doc = None;
    Ok(())
}

fn given_unnamed_quad_ascii_stl_bom(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dims = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let bytes = encode_unnamed_quad_ascii_stl(dims);
    world.cad_state.codec_syntax.pending_positive_file =
        Some(("unnamed_quad_bom.stl".to_string(), bytes));
    world.cad_state.codec_syntax.imported_doc = None;
    Ok(())
}

fn given_solid_prefixed_binary_stl(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let w = args.var_num("w")?;
    let d = args.var_num("d")?;
    let h = args.var_num("h")?;
    let mut bytes = box_stl_bytes(0.0, 0.0, 0.0, w, d, h);
    let prefix = b"solid binary_stl_disambiguated";
    bytes[..prefix.len()].copy_from_slice(prefix);
    world.cad_state.codec_syntax.pending_positive_file =
        Some(("solid_prefixed_binary.stl".to_string(), bytes));
    world.cad_state.codec_syntax.imported_doc = None;
    Ok(())
}

fn given_namespaced_single_quoted_3mf(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dims = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let bytes = encode_namespaced_single_quoted_3mf(dims);
    world.cad_state.codec_syntax.pending_positive_file =
        Some(("namespaced_single_quote.3mf".to_string(), bytes));
    world.cad_state.codec_syntax.imported_doc = None;
    Ok(())
}

fn when_import_syntax_fixture(
    world: &mut BddWorld,
    _kind: MeshSyntaxFixtureKind,
) -> Result<(), StepError> {
    let (file_name, bytes) = require_state!(
        world.cad_state.codec_syntax.pending_positive_file.clone(),
        "pending_positive_file"
    );
    let doc = require_exec_ok!(
        world.driver.import_mesh(&file_name, &bytes, None)?,
        "import mesh syntax fixture '{file_name}' failed"
    );
    world.mark_driver_exercised();
    world.set_primary_model_bytes(&file_name, bytes);
    world.cad_doc = Some(doc.clone());
    world.cad_state.codec_syntax.imported_doc = Some(doc);
    Ok(())
}

/// Verifies imported mesh inspection report dimensions match `expected_mm` within `tol_mm`.
pub fn verify_syntax_mesh_bounds(
    size_mm: [f64; 3],
    expected_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    for (axis, (actual, exp)) in ["X", "Y", "Z"]
        .into_iter()
        .zip(size_mm.into_iter().zip(expected_mm))
    {
        ensure_approx_eq!(actual, exp, tol_mm, "syntax mesh {axis} bound");
    }
    Ok(())
}

define_capture_verifiers! {
    /// Verifies imported mesh triangle count is at least `min_tris`.
    pub fn verify_syntax_mesh_triangle_count(tri_count: usize, min_tris: usize) =>
        tri_count >= min_tris,
        "expected at least {min_tris} imported mesh triangles, got {tri_count}";
}

fn then_syntax_mesh_bounds_match(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let rep = require_ok!(
        world.query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?,
        "query_cad_inspection for syntax mesh failed"
    );
    world.record_observation(
        "syntax_mesh_bounds_mm",
        format!(
            "{:.3} x {:.3} x {:.3}",
            rep.size_mm[0], rep.size_mm[1], rep.size_mm[2]
        ),
    );
    verify_syntax_mesh_bounds(rep.size_mm, expected, CAD_BOUND_TOL_MM)
}

fn then_syntax_mesh_min_triangles(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min_tris = args.usize("min")?;
    let rep = require_ok!(
        world.query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?,
        "query_cad_inspection for syntax mesh triangle count failed"
    );
    let ms = require_step!(
        rep.mesh_summary.as_ref(),
        "syntax mesh inspection missing mesh_summary"
    );
    world.record_observation("syntax_mesh_triangles", ms.triangle_count.to_string());
    verify_syntax_mesh_triangle_count(ms.triangle_count, min_tris)
}

fn build_text_mesh_syntax_fault_payload(fault: TextMeshSyntaxFault) -> (String, Vec<u8>) {
    match fault {
        TextMeshSyntaxFault::ObjInvalidUtf8 => (
            "invalid_utf8.obj".to_string(),
            vec![0xFF, 0xFE, b'v', b' ', b'0', b' ', b'0', b' ', b'0', b'\n'],
        ),
        TextMeshSyntaxFault::ObjInvalidVertexY => (
            "invalid_vertex_y.obj".to_string(),
            b"v 0.0 not_y 0.0\nv 10 0 0\nv 0 10 0\nf 1 2 3\n".to_vec(),
        ),
        TextMeshSyntaxFault::ObjInvalidVertexZ => (
            "invalid_vertex_z.obj".to_string(),
            b"v 0.0 0.0 not_z\nv 10 0 0\nv 0 10 0\nf 1 2 3\n".to_vec(),
        ),
        TextMeshSyntaxFault::ObjNonIntegerFaceIndex => (
            "non_int_face.obj".to_string(),
            b"v 0 0 0\nv 10 0 0\nv 0 10 0\nf 1 abc 3\n".to_vec(),
        ),
        TextMeshSyntaxFault::ObjZeroFaceIndex => (
            "zero_face_index.obj".to_string(),
            b"v 0 0 0\nv 10 0 0\nv 0 10 0\nf 0 1 2\n".to_vec(),
        ),
        TextMeshSyntaxFault::ObjFacelessVertices => (
            "faceless.obj".to_string(),
            b"o EmptyPart\nv 0 0 0\nv 10 0 0\nv 0 10 0\n".to_vec(),
        ),
        TextMeshSyntaxFault::AsciiStlNonUtf8 => {
            // Keep first 4096 bytes valid ASCII STL so `looks_like_ascii_stl` passes, then append
            // invalid UTF-8 bytes so `parse_ascii_stl` hits its UTF-8 validation error branch.
            let mut bytes = String::from("solid late_bad_utf8\n");
            while bytes.len() < 4200 {
                bytes.push_str(
                    "  facet normal 0 0 1\n    outer loop\n      vertex 0 0 0\n      vertex 1 0 0\n      vertex 0 1 0\n    endloop\n  endfacet\n",
                );
            }
            let mut raw = bytes.into_bytes();
            raw.extend_from_slice(&[0xFF, 0xFE, 0xFD, b'\n']);
            ("non_utf8_ascii.stl".to_string(), raw)
        }
        TextMeshSyntaxFault::AsciiStlInvalidYFloat => (
            "invalid_ascii_y.stl".to_string(),
            b"solid bad_y\nfacet normal 0 0 1\nouter loop\nvertex 0.0 not_a_y 0.0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid bad_y\n"
                .to_vec(),
        ),
    }
}

fn build_threemf_safety_fault_payload(fault: ThreeMfArchiveSafetyFault) -> (String, Vec<u8>) {
    match fault {
        ThreeMfArchiveSafetyFault::ZipBombSize => {
            ("zip_bomb.3mf".to_string(), build_declared_zip_bomb_3mf())
        }
        ThreeMfArchiveSafetyFault::DagTriangleCap => {
            ("dag_cap.3mf".to_string(), build_dag_triangle_cap_3mf())
        }
        ThreeMfArchiveSafetyFault::AbsoluteEntryPath => (
            "absolute_path.3mf".to_string(),
            build_stored_zip_bytes(&[("/3D/3dmodel.model", b"<model/>")]),
        ),
        ThreeMfArchiveSafetyFault::CurDirEntryPath => (
            "curdir_path.3mf".to_string(),
            build_stored_zip_bytes(&[("./3D/3dmodel.model", b"<model/>")]),
        ),
        ThreeMfArchiveSafetyFault::BrokenComponentRef => (
            "broken_comp_ref.3mf".to_string(),
            wrap_3mf_xml(
                r#"<model><resources><object id="1"><components><component objectid="999"/></components></object></resources><build><item objectid="1"/></build></model>"#,
            ),
        ),
        ThreeMfArchiveSafetyFault::MissingComponentObjectId => (
            "missing_comp_oid.3mf".to_string(),
            wrap_3mf_xml(
                r#"<model><resources><object id="1"><components><component transform="1 0 0 0 1 0 0 0 1 0 0 0"/></components></object></resources></model>"#,
            ),
        ),
        ThreeMfArchiveSafetyFault::InvalidTransformFloat => (
            "invalid_xf_float.3mf".to_string(),
            wrap_3mf_xml(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 bad 0 0"/></build></model>"#,
            ),
        ),
        ThreeMfArchiveSafetyFault::InvalidItemObjectId => (
            "invalid_item_oid.3mf".to_string(),
            wrap_3mf_xml(r#"<model><resources/><build><item objectid="abc"/></build></model>"#),
        ),
    }
}

fn given_text_mesh_syntax_fault(
    world: &mut BddWorld,
    fault: TextMeshSyntaxFault,
) -> Result<(), StepError> {
    world.cad_state.codec_syntax.pending_fault_file =
        Some(build_text_mesh_syntax_fault_payload(fault));
    world.cad_state.codec_syntax.last_fault_error = None;
    Ok(())
}

fn given_threemf_safety_fault(
    world: &mut BddWorld,
    fault: ThreeMfArchiveSafetyFault,
) -> Result<(), StepError> {
    world.cad_state.codec_syntax.pending_fault_file =
        Some(build_threemf_safety_fault_payload(fault));
    world.cad_state.codec_syntax.last_fault_error = None;
    Ok(())
}

fn attempt_import_pending_fault(world: &mut BddWorld) -> Result<(), StepError> {
    let (file_name, bytes) = require_state!(
        world.cad_state.codec_syntax.pending_fault_file.clone(),
        "pending_fault_file"
    );
    let outcome = world.driver.import_mesh(&file_name, &bytes, None)?;
    world.mark_driver_exercised();
    world.cad_state.codec_syntax.last_fault_error = outcome.err();
    Ok(())
}

fn when_attempt_import_text_syntax_fault(
    world: &mut BddWorld,
    _fault: TextMeshSyntaxFault,
) -> Result<(), StepError> {
    attempt_import_pending_fault(world)
}

fn when_attempt_import_threemf_safety_fault(
    world: &mut BddWorld,
    _fault: ThreeMfArchiveSafetyFault,
) -> Result<(), StepError> {
    attempt_import_pending_fault(world)
}

fn build_binary_and_bounds_fault_payload(fault: MeshBinaryAndBoundsFault) -> (String, Vec<u8>) {
    match fault {
        MeshBinaryAndBoundsFault::EmptyStl => ("empty_mesh.stl".to_string(), Vec::new()),
        MeshBinaryAndBoundsFault::TruncatedBinaryStlHeader => {
            ("trunc_hdr.stl".to_string(), b"   ".to_vec())
        }
        MeshBinaryAndBoundsFault::TruncatedBinaryStlBody => (
            "trunc_body.stl".to_string(),
            b"solid incomplete_ascii\nfacet normal 0 0 1\n".to_vec(),
        ),
        MeshBinaryAndBoundsFault::NanBinaryStlVertex => {
            let mut buf = box_stl_bytes(0.0, 0.0, 0.0, 10.0, 10.0, 10.0);
            // Offset 84 (header+count) + 12 (normal) + 4 (Y f32) = 100 -> first vertex Y f32 = NaN.
            buf[100..104].copy_from_slice(&f32::NAN.to_le_bytes());
            ("nan_bin.stl".to_string(), buf)
        }
        MeshBinaryAndBoundsFault::NanAsciiStlVertex => (
            "nan_ascii.stl".to_string(),
            b"solid nan_part\nfacet normal 0 0 1\nouter loop\nvertex 0 NaN 0\nvertex 10 0 0\nvertex 0 10 0\nendloop\nendfacet\nendsolid\n".to_vec(),
        ),
        MeshBinaryAndBoundsFault::EmptyObj => ("empty_mesh.obj".to_string(), Vec::new()),
        MeshBinaryAndBoundsFault::NanObjVertex => (
            "nan_vert.obj".to_string(),
            b"v 0 NaN 0\nv 10 0 0\nv 0 10 0\nf 1 2 3\n".to_vec(),
        ),
        MeshBinaryAndBoundsFault::ThreeMfBadTransformCount => (
            "bad_xf_count.3mf".to_string(),
            wrap_3mf_xml(
                r#"<model unit="unknown_unit"><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 NaN 0 0"/></build></model>"#,
            ),
        ),
    }
}

fn given_binary_and_bounds_fault(
    world: &mut BddWorld,
    fault: MeshBinaryAndBoundsFault,
) -> Result<(), StepError> {
    world.cad_state.codec_syntax.pending_fault_file =
        Some(build_binary_and_bounds_fault_payload(fault));
    world.cad_state.codec_syntax.last_fault_error = None;
    Ok(())
}

fn when_attempt_import_binary_and_bounds_fault(
    world: &mut BddWorld,
    _fault: MeshBinaryAndBoundsFault,
) -> Result<(), StepError> {
    attempt_import_pending_fault(world)
}

fn then_syntax_fault_fails_with_class(
    world: &mut BddWorld,
    error_class: MeshImportErrorClass,
) -> Result<(), StepError> {
    verify_mesh_import_error_class(
        error_class,
        world.cad_state.codec_syntax.last_fault_error.as_ref(),
    )
}
