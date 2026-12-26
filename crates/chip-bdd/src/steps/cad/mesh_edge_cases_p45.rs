//! Milestone `p45-m2` honest triangle-mesh edge-case and malformed-mesh rejection BDD steps
//! (`behavior/cad/mesh_format_edge_cases.feature`).
//!
//! Exercises `chip-mesh-io` (`stl.rs`, `obj.rs`, `threemf.rs`, `lib.rs`) strictly through
//! `world.driver.import_mesh` across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`) with zero
//! hidden probes or unasserted discards.

use std::{collections::BTreeMap, fmt::Write as _};

use chip_cad::{CadDocument, CadError, encode_binary_stl};
#[cfg(test)]
use chip_cad::{MeshFormat, MeshUnitKind};
use chip_math::{DVec3, MM_PER_INCH};

#[cfg(test)]
use super::mesh_formats_p44::verify_mesh_bounds_size;
use super::state::CAD_BOUND_TOL_MM;
use crate::{
    builders::geometry::{box_triangles, build_stored_zip_bytes},
    registry::{StepError, StepRegistry},
    steps::params::{MeshEdgeAssetKind, MeshErrorFixture, MeshImportErrorClass},
    template::StepArgs,
    world::BddWorld,
};

/// Scenario state for `behavior/cad/mesh_format_edge_cases.feature`.
#[derive(Debug, Default)]
pub struct MeshEdgeCasesP45State {
    // Scenario 1: ASCII STL + "solid "-prefixed binary STL disambiguation
    pub ascii_stl_bytes: Vec<u8>,
    pub ascii_stl_expected_mm: [f64; 3],
    pub binary_solid_stl_bytes: Vec<u8>,
    pub binary_solid_stl_expected_mm: [f64; 3],
    pub imported_ascii_stl: Option<CadDocument>,
    pub imported_binary_solid_stl: Option<CadDocument>,

    // Scenario 2: OBJ unit header comment + negative relative face indices
    pub obj_rel_bytes: Vec<u8>,
    pub obj_rel_expected_mm: [f64; 3],

    // Scenario 3: Nested 3MF assembly with mirrored component (det < 0)
    pub mirrored_3mf_bytes: Vec<u8>,
    pub mirrored_3mf_expected_size_mm: [f64; 3],
    pub mirrored_3mf_split_x_mm: f64,
    pub mirrored_3mf_mirrored_center_mm: DVec3,

    // Scenario 5: Minimal 3MF without `_rels/.rels` or `<build>` items declaring meter units
    pub minimal_3mf_bytes: Vec<u8>,
    pub minimal_3mf_expected_mm: [f64; 3],

    // Scenarios 4, 6, 7, 8: Malformed / unsafe mesh rejection matrix
    pub pending_error_fixtures: BTreeMap<MeshErrorFixture, (String, Vec<u8>)>,
    pub error_results: BTreeMap<MeshErrorFixture, Option<CadError>>,
    pub last_error_fixture: Option<MeshErrorFixture>,
}

impl MeshEdgeCasesP45State {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if !self.error_results.is_empty() {
            return None;
        }
        Some(Self {
            ascii_stl_bytes: self.ascii_stl_bytes.clone(),
            ascii_stl_expected_mm: self.ascii_stl_expected_mm,
            binary_solid_stl_bytes: self.binary_solid_stl_bytes.clone(),
            binary_solid_stl_expected_mm: self.binary_solid_stl_expected_mm,
            imported_ascii_stl: self.imported_ascii_stl.clone(),
            imported_binary_solid_stl: self.imported_binary_solid_stl.clone(),
            obj_rel_bytes: self.obj_rel_bytes.clone(),
            obj_rel_expected_mm: self.obj_rel_expected_mm,
            mirrored_3mf_bytes: self.mirrored_3mf_bytes.clone(),
            mirrored_3mf_expected_size_mm: self.mirrored_3mf_expected_size_mm,
            mirrored_3mf_split_x_mm: self.mirrored_3mf_split_x_mm,
            mirrored_3mf_mirrored_center_mm: self.mirrored_3mf_mirrored_center_mm,
            minimal_3mf_bytes: self.minimal_3mf_bytes.clone(),
            minimal_3mf_expected_mm: self.minimal_3mf_expected_mm,
            pending_error_fixtures: self.pending_error_fixtures.clone(),
            error_results: BTreeMap::new(),
            last_error_fixture: self.last_error_fixture,
        })
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "an ASCII STL box mesh file of size {w:VarNum} by {d:VarNum} by {h:VarNum} mm on disk",
        given_ascii_stl_box_on_disk,
    );
    reg.given_template(
        "a solid-prefixed binary STL box mesh file of size {w:VarNum} by {d:VarNum} by {h:VarNum} mm on disk",
        given_solid_binary_stl_box_on_disk,
    );
    reg.when_param(
        "I import the {asset:MeshEdgeAssetKind}",
        when_import_mesh_edge_asset,
    );
    reg.then_template(
        "the imported ASCII STL mesh has bounding dimensions {w:VarNum} by {d:VarNum} by {h:VarNum} mm within geometric tolerance",
        then_ascii_stl_matches_bounds,
    );
    reg.then_template(
        "the imported binary STL mesh has bounding dimensions {w:VarNum} by {d:VarNum} by {h:VarNum} mm within geometric tolerance",
        then_binary_stl_matches_bounds,
    );

    reg.given_template(
        "an OBJ mesh file of size {w_in:VarNum} by {d_in:VarNum} by {h_in:VarNum} inches on disk declaring inch unit header comments and negative relative face indices",
        given_obj_unit_comment_and_relative_indices,
    );
    reg.then_template(
        "the imported inch-declared OBJ mesh has bounding dimensions {w:VarNum} by {d:VarNum} by {h:VarNum} mm within geometric tolerance",
        then_obj_rel_bounds_match,
    );

    reg.given(
        "a 3MF assembly file on disk containing nested components with a mirrored component transform",
        given_mirrored_nested_3mf_assembly,
    );
    reg.then(
        "the mirrored 3MF assembly component preserves outward-facing surface orientation",
        then_mirrored_3mf_preserves_outward_orientation,
    );

    reg.given_template(
        "a minimal meter-unit 3MF archive of size {w:VarNum} by {d:VarNum} by {h:VarNum} mm without relationships or build items on disk",
        given_minimal_3mf_meter_fallback_on_disk,
    );
    reg.then_template(
        "the imported meter-unit 3MF mesh has bounding dimensions {w:VarNum} by {d:VarNum} by {h:VarNum} mm within geometric tolerance",
        then_minimal_3mf_bounds_match,
    );

    reg.given_param(
        "{fixture:MeshErrorFixture} on disk",
        given_mesh_error_fixture_on_disk,
    );
    reg.when_param(
        "I attempt to import the {fixture:MeshErrorFixture} invalid mesh file",
        when_attempt_import_single_invalid_mesh_file,
    );
    reg.then_param(
        "importing the invalid mesh fails with {error_class:MeshImportErrorClass}",
        then_invalid_mesh_fails_with_class,
    );
}

// ── Fixture encoders ─────────────────────────────────────────────────────────────────────────────

fn encode_ascii_stl_with_bom(solid_name: &str, size: [f64; 3]) -> Vec<u8> {
    let tris = box_triangles(size);
    // Prefix with UTF-8 BOM, whitespace, and a blank line to exercise `skip_leading_ascii_ws` and `parse_ascii_stl`.
    let mut out = String::from("\u{feff}  solid ");
    out.push_str(solid_name);
    out.push_str("\n\n");
    for tri in &tris {
        let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
        let _ = writeln!(out, "  facet normal {:.6} {:.6} {:.6}", n.x, n.y, n.z);
        out.push_str("    outer loop\n");
        for v in tri {
            let _ = writeln!(out, "      vertex {:.6} {:.6} {:.6}", v.x, v.y, v.z);
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    let _ = writeln!(out, "endsolid {solid_name}");
    out.into_bytes()
}

/// Encodes a box OBJ in inches with `# units: inches`, inline comments, blank lines, `vt`/`vn`
/// records, no `o`/`g` name (filename-stem fallback), and negative relative quad face indices.
fn encode_inch_relative_index_obj(size_in: [f64; 3]) -> Vec<u8> {
    let [sx, sy, sz] = size_in;
    format!(
        "# Exported by ChipCutter BDD\n\
         # units: inches\n\
         \n\
         vt 0.0 0.0\n\
         vn 0.0 0.0 1.0\n\
         v 0.000000 0.000000 0.000000 # origin corner\n\
         v {sx:.6} 0.000000 0.000000\n\
         v {sx:.6} {sy:.6} 0.000000\n\
         v 0.000000 {sy:.6} 0.000000\n\
         v 0.000000 0.000000 {sz:.6}\n\
         v {sx:.6} 0.000000 {sz:.6}\n\
         v {sx:.6} {sy:.6} {sz:.6}\n\
         v 0.000000 {sy:.6} {sz:.6}\n\
         f -8/1/1 -5/1/1 -6/1/1 -7/1/1\n\
         f -4/1/1 -3/1/1 -2/1/1 -1/1/1\n\
         f -8/1/1 -7/1/1 -3/1/1 -4/1/1\n\
         f -5/1/1 -1/1/1 -2/1/1 -6/1/1\n\
         f -8/1/1 -4/1/1 -1/1/1 -5/1/1\n\
         f -7/1/1 -6/1/1 -2/1/1 -3/1/1\n"
    )
    .into_bytes()
}

/// Encodes a minimal 3MF ZIP archive omitting `_rels/.rels` and `<build>` items while declaring
/// `unit="meter"` to exercise fallback `.model` discovery and top-level `<object>` instantiation.
fn encode_minimal_meter_fallback_3mf(size_m: [f64; 3]) -> Vec<u8> {
    let [sx, sy, sz] = size_m;
    let model_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="meter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="{sx:.6}" y="0" z="0"/>
          <vertex x="{sx:.6}" y="{sy:.6}" z="0"/>
          <vertex x="0" y="{sy:.6}" z="0"/>
          <vertex x="0" y="0" z="{sz:.6}"/>
          <vertex x="{sx:.6}" y="0" z="{sz:.6}"/>
          <vertex x="{sx:.6}" y="{sy:.6}" z="{sz:.6}"/>
          <vertex x="0" y="{sy:.6}" z="{sz:.6}"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="3" v3="2"/><triangle v1="0" v2="2" v3="1"/>
          <triangle v1="4" v2="5" v3="6"/><triangle v1="4" v2="6" v3="7"/>
          <triangle v1="0" v2="1" v3="5"/><triangle v1="0" v2="5" v3="4"/>
          <triangle v1="3" v2="7" v3="6"/><triangle v1="3" v2="6" v3="2"/>
          <triangle v1="0" v2="4" v3="7"/><triangle v1="0" v2="7" v3="3"/>
          <triangle v1="1" v2="2" v3="6"/><triangle v1="1" v2="6" v3="5"/>
        </triangles>
      </mesh>
    </object>
  </resources>
  <build/>
</model>"#
    );
    build_stored_zip_bytes(&[("3D/3dmodel.model", model_xml.as_bytes())])
}

/// Encodes a nested 3MF `<components>` assembly with one unmirrored child `[0..bx]` and one
/// X-mirrored child (`det = -1 < 0`) spanning `[mirror_tx - bx .. mirror_tx]`, translated by
/// `build_ty` in `<build>` to exercise `ThreeMfMat::then` and mirrored winding flip.
fn encode_nested_mirrored_3mf_assembly(
    leaf_size: [f64; 3],
    mirror_tx: f64,
    build_ty: f64,
) -> Vec<u8> {
    let [sx, sy, sz] = leaf_size;
    let model_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- Nested 3MF assembly with det < 0 mirrored component transform -->
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" name="leaf_block" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="{sx:.6}" y="0" z="0"/>
          <vertex x="{sx:.6}" y="{sy:.6}" z="0"/>
          <vertex x="0" y="{sy:.6}" z="0"/>
          <vertex x="0" y="0" z="{sz:.6}"/>
          <vertex x="{sx:.6}" y="0" z="{sz:.6}"/>
          <vertex x="{sx:.6}" y="{sy:.6}" z="{sz:.6}"/>
          <vertex x="0" y="{sy:.6}" z="{sz:.6}"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="3" v3="2"/><triangle v1="0" v2="2" v3="1"/>
          <triangle v1="4" v2="5" v3="6"/><triangle v1="4" v2="6" v3="7"/>
          <triangle v1="0" v2="1" v3="5"/><triangle v1="0" v2="5" v3="4"/>
          <triangle v1="3" v2="7" v3="6"/><triangle v1="3" v2="6" v3="2"/>
          <triangle v1="0" v2="4" v3="7"/><triangle v1="0" v2="7" v3="3"/>
          <triangle v1="1" v2="2" v3="6"/><triangle v1="1" v2="6" v3="5"/>
        </triangles>
      </mesh>
    </object>
    <object id="2" name="mirrored_pair_subasm" type="model">
      <components>
        <component objectid="1"/>
        <component objectid="1" transform="-1 0 0 0 1 0 0 0 1 {mirror_tx:.6} 0 0"/>
      </components>
    </object>
  </resources>
  <build>
    <item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 {build_ty:.6} 0"/>
  </build>
</model>"#
    );
    let content_types = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;
    build_stored_zip_bytes(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("3D/3dmodel.model", model_xml.as_bytes()),
    ])
}

// ── Scenario 1: ASCII STL & "solid "-prefixed binary STL disambiguation ──────────────────────────

fn given_ascii_stl_box_on_disk(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let w = args.var_num("w")?;
    let d = args.var_num("d")?;
    let h = args.var_num("h")?;
    let st = &mut world.cad_state.p45_m2;
    st.ascii_stl_bytes = encode_ascii_stl_with_bom("bdd_ascii_block", [w, d, h]);
    st.ascii_stl_expected_mm = [w, d, h];
    st.imported_ascii_stl = None;
    Ok(())
}

fn given_solid_binary_stl_box_on_disk(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let w = args.var_num("w")?;
    let d = args.var_num("d")?;
    let h = args.var_num("h")?;
    let st = &mut world.cad_state.p45_m2;
    // Start the 80-byte binary STL header with `"solid "` to force format disambiguation!
    st.binary_solid_stl_bytes =
        encode_binary_stl("solid misleading_binary_header", &box_triangles([w, d, h]));
    st.binary_solid_stl_expected_mm = [w, d, h];
    st.imported_binary_solid_stl = None;
    Ok(())
}

fn when_import_mesh_edge_asset(
    world: &mut BddWorld,
    asset: MeshEdgeAssetKind,
) -> Result<(), StepError> {
    match asset {
        MeshEdgeAssetKind::AsciiStlBlock => {
            let bytes = world.cad_state.p45_m2.ascii_stl_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("ascii_stl_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_mesh("ascii_block.stl", &bytes, None)?
                .map_err(|e| StepError::Execution(format!("import ASCII STL failed: {e}")))?;
            world.mark_driver_exercised();
            world.cad_state.p45_m2.imported_ascii_stl = Some(doc);
            Ok(())
        }
        MeshEdgeAssetKind::BinaryStlSolidHeader => {
            let bytes = world.cad_state.p45_m2.binary_solid_stl_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState(
                    "binary_solid_stl_bytes".to_string(),
                ));
            }
            let doc = world
                .driver
                .import_mesh("solid_header_binary.stl", &bytes, None)?
                .map_err(|e| {
                    StepError::Execution(format!("import solid-header binary STL failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.cad_state.p45_m2.imported_binary_solid_stl = Some(doc);
            Ok(())
        }
        MeshEdgeAssetKind::ObjUnitCommentRelative => {
            let bytes = world.cad_state.p45_m2.obj_rel_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("obj_rel_bytes".to_string()));
            }
            // Pass `unit_override = None` so `# units: inches` comment governs scaling!
            let doc = world
                .driver
                .import_mesh("relative_inch_block.obj", &bytes, None)?
                .map_err(|e| {
                    StepError::Execution(format!("import unit-comment relative OBJ failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.set_primary_model_bytes("relative_inch_block.obj", bytes);
            world.cad_doc = Some(doc);
            Ok(())
        }
        MeshEdgeAssetKind::ThreeMfMirroredNestedAssembly => {
            let bytes = world.cad_state.p45_m2.mirrored_3mf_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("mirrored_3mf_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_mesh("mirrored_nested_asm.3mf", &bytes, None)?
                .map_err(|e| {
                    StepError::Execution(format!("import mirrored nested 3MF failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.set_primary_model_bytes("mirrored_nested_asm.3mf", bytes);
            world.cad_doc = Some(doc);
            Ok(())
        }
        MeshEdgeAssetKind::MinimalThreeMfMeterFallback => {
            let bytes = world.cad_state.p45_m2.minimal_3mf_bytes.clone();
            if bytes.is_empty() {
                return Err(StepError::MissingState("minimal_3mf_bytes".to_string()));
            }
            let doc = world
                .driver
                .import_mesh("minimal_meter_fallback.3mf", &bytes, None)?
                .map_err(|e| {
                    StepError::Execution(format!("import minimal meter 3MF failed: {e}"))
                })?;
            world.mark_driver_exercised();
            world.set_primary_model_bytes("minimal_meter_fallback.3mf", bytes);
            world.cad_doc = Some(doc);
            Ok(())
        }
    }
}

/// Verifies a single imported STL document matches its expected [`MeshFormat`] and bounds.
#[cfg(test)]
pub fn verify_single_stl_format_and_bounds(
    doc: &CadDocument,
    expected_format: MeshFormat,
    expected_mm: [f64; 3],
    tol_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    let mesh = doc
        .meshes
        .first()
        .ok_or_else(|| StepError::Assertion(format!("{label} import produced zero mesh bodies")))?;
    let expected_label = expected_format.label();
    if mesh.format != expected_format || mesh.format.label() != expected_label {
        return Err(StepError::Assertion(format!(
            "expected {expected_format:?} ('{expected_label}') for {label}, got {:?} ('{}')",
            mesh.format,
            mesh.format.label()
        )));
    }
    verify_mesh_bounds_size(doc, expected_mm, tol_mm, label)
}

/// Verifies both ASCII STL and `"solid "`-header binary STL preserved their format classification
/// and generated bounding dimensions.
#[cfg(test)]
pub fn verify_stl_disambiguation_bounds(
    ascii_doc: &CadDocument,
    ascii_expected_mm: [f64; 3],
    binary_doc: &CadDocument,
    binary_expected_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    verify_single_stl_format_and_bounds(
        ascii_doc,
        MeshFormat::StlAscii,
        ascii_expected_mm,
        tol_mm,
        "ASCII STL",
    )?;
    verify_single_stl_format_and_bounds(
        binary_doc,
        MeshFormat::StlBinary,
        binary_expected_mm,
        tol_mm,
        "solid-header binary STL",
    )
}

fn inspect_mesh_bytes_via_driver(
    world: &mut BddWorld,
    file_name: &str,
    bytes: &[u8],
    doc: &CadDocument,
) -> Result<crate::driver::p54_types::CadModelInspectionReport, StepError> {
    let empty_files = std::collections::BTreeMap::new();
    let env = crate::driver::p54_types::P54QueryEnv {
        project: None,
        cad_doc: Some(doc),
        primary_model_bytes: Some((file_name, bytes)),
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep = world
        .driver
        .query_cad_inspection(&env, None, false, None)?
        .map_err(|e| {
            StepError::Assertion(format!("query_cad_inspection('{file_name}') failed: {e}"))
        })?;
    world.mark_driver_exercised();
    Ok(rep)
}

fn verify_report_size_matches(
    rep: &crate::driver::p54_types::CadModelInspectionReport,
    expected_mm: [f64; 3],
    tol_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    let sz = rep.size_mm;
    if (sz[0] - expected_mm[0]).abs() > tol_mm
        || (sz[1] - expected_mm[1]).abs() > tol_mm
        || (sz[2] - expected_mm[2]).abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "{label}: bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm (tol {tol_mm} mm)",
            sz[0], sz[1], sz[2], expected_mm[0], expected_mm[1], expected_mm[2]
        )));
    }
    Ok(())
}

fn then_ascii_stl_matches_bounds(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let bytes = world.cad_state.p45_m2.ascii_stl_bytes.clone();
    let doc = world
        .cad_state
        .p45_m2
        .imported_ascii_stl
        .clone()
        .ok_or_else(|| StepError::MissingState("imported_ascii_stl".to_string()))?;
    let rep = inspect_mesh_bytes_via_driver(world, "ascii_part.stl", &bytes, &doc)?;
    let ms = rep.mesh_summary.as_ref().ok_or_else(|| {
        StepError::Assertion("ASCII STL inspection missing mesh_summary".to_string())
    })?;
    if ms.triangle_count < 12 {
        return Err(StepError::Assertion(format!(
            "ASCII STL expected >= 12 triangles, got {}",
            ms.triangle_count
        )));
    }
    verify_report_size_matches(&rep, expected, CAD_BOUND_TOL_MM, "ASCII STL")?;
    let sz = rep.size_mm;
    world.record_observation(
        "ascii_stl_bounds_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    Ok(())
}

fn then_binary_stl_matches_bounds(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let bytes = world.cad_state.p45_m2.binary_solid_stl_bytes.clone();
    let doc = world
        .cad_state
        .p45_m2
        .imported_binary_solid_stl
        .clone()
        .ok_or_else(|| StepError::MissingState("imported_binary_solid_stl".to_string()))?;
    let rep = inspect_mesh_bytes_via_driver(world, "solid_header_binary.stl", &bytes, &doc)?;
    let ms = rep.mesh_summary.as_ref().ok_or_else(|| {
        StepError::Assertion("solid-header binary STL inspection missing mesh_summary".to_string())
    })?;
    if ms.triangle_count < 12 {
        return Err(StepError::Assertion(format!(
            "solid-header binary STL expected >= 12 triangles, got {}",
            ms.triangle_count
        )));
    }
    verify_report_size_matches(&rep, expected, CAD_BOUND_TOL_MM, "solid-header binary STL")?;
    let sz = rep.size_mm;
    world.record_observation(
        "binary_stl_bounds_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    Ok(())
}

// ── Scenario 2: OBJ unit comments & negative relative face indices ───────────────────────────────

fn given_obj_unit_comment_and_relative_indices(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let lx_in = args.var_num("w_in")?;
    let ly_in = args.var_num("d_in")?;
    let lz_in = args.var_num("h_in")?;

    let st = &mut world.cad_state.p45_m2;
    st.obj_rel_bytes = encode_inch_relative_index_obj([lx_in, ly_in, lz_in]);
    st.obj_rel_expected_mm = [
        lx_in * MM_PER_INCH,
        ly_in * MM_PER_INCH,
        lz_in * MM_PER_INCH,
    ];
    Ok(())
}

/// Verifies OBJ imported via `# units: inches` and negative relative indices scaled to mm.
#[cfg(test)]
pub fn verify_obj_unit_comment_relative_bounds(
    doc: &CadDocument,
    expected_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    let mesh = doc.meshes.first().ok_or_else(|| {
        StepError::Assertion("relative-index OBJ import produced zero mesh bodies".to_string())
    })?;
    if mesh.format != MeshFormat::Obj || mesh.format.label() != "Wavefront OBJ" {
        return Err(StepError::Assertion(format!(
            "expected MeshFormat::Obj ('Wavefront OBJ'), got {:?} ('{}')",
            mesh.format,
            mesh.format.label()
        )));
    }
    if mesh.applied_unit != MeshUnitKind::Inch {
        return Err(StepError::Assertion(format!(
            "expected OBJ `# units: inches` to apply MeshUnitKind::Inch, got {:?}",
            mesh.applied_unit
        )));
    }
    if mesh.triangles.len() < 12 {
        return Err(StepError::Assertion(format!(
            "expected >= 12 triangles from 6 negative-index OBJ quads, got {}",
            mesh.triangles.len()
        )));
    }
    verify_mesh_bounds_size(doc, expected_mm, tol_mm, "OBJ inch relative-index")
}

fn then_obj_rel_bounds_match(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("OBJ query_cad_inspection failed: {e}")))?;
    let ms = rep.mesh_summary.as_ref().ok_or_else(|| {
        StepError::Assertion("relative-index OBJ inspection missing mesh_summary".to_string())
    })?;
    if !ms.applied_unit.to_ascii_lowercase().contains("inch") {
        return Err(StepError::Assertion(format!(
            "expected OBJ `# units: inches` to apply Inch unit, got '{}'",
            ms.applied_unit
        )));
    }
    if ms.triangle_count < 12 {
        return Err(StepError::Assertion(format!(
            "expected >= 12 triangles from 6 negative-index OBJ quads, got {}",
            ms.triangle_count
        )));
    }
    verify_report_size_matches(&rep, expected, CAD_BOUND_TOL_MM, "OBJ inch relative-index")?;
    let sz = rep.size_mm;
    world.record_observation(
        "obj_inch_bounds_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    Ok(())
}

// ── Scenario 3: Nested 3MF assembly with mirrored component (det < 0) ────────────────────────────

fn given_mirrored_nested_3mf_assembly(world: &mut BddWorld) -> Result<(), StepError> {
    let bx = world.rng.f64_step("tmf_mirror_bx_mm", 14.0, 22.0, 2.0);
    let by = world.rng.f64_step("tmf_mirror_by_mm", 12.0, 20.0, 2.0);
    let bz = world.rng.f64_step("tmf_mirror_bz_mm", 8.0, 16.0, 2.0);
    let gap = world.rng.f64_step("tmf_mirror_gap_mm", 6.0, 12.0, 2.0);
    let build_ty = world.rng.f64_step("tmf_mirror_build_ty_mm", 4.0, 10.0, 2.0);

    // Unmirrored box occupies X in [0..bx]; mirrored box (x' = -x + mirror_tx) occupies
    // X in [bx + gap .. 2*bx + gap], so mirror_tx = 2*bx + gap.
    let mirror_tx = 2.0 * bx + gap;
    let total_x = mirror_tx;

    let st = &mut world.cad_state.p45_m2;
    st.mirrored_3mf_bytes = encode_nested_mirrored_3mf_assembly([bx, by, bz], mirror_tx, build_ty);
    st.mirrored_3mf_expected_size_mm = [total_x, by, bz];
    st.mirrored_3mf_split_x_mm = bx + 0.5 * gap;
    st.mirrored_3mf_mirrored_center_mm =
        DVec3::new(bx + gap + 0.5 * bx, build_ty + 0.5 * by, 0.5 * bz);
    world.cam_2d.expected_model_bounds_check = Some(then_mirrored_3mf_bounds_match);
    Ok(())
}

fn then_mirrored_3mf_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let expected = world.cad_state.p45_m2.mirrored_3mf_expected_size_mm;
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("3MF query_cad_inspection failed: {e}")))?;
    verify_report_size_matches(
        &rep,
        expected,
        CAD_BOUND_TOL_MM,
        "mirrored nested 3MF assembly",
    )
}

/// Verifies every triangle on the mirrored (`x > split_x`) 3MF component has an outward-facing
/// normal pointing away from `mirrored_center` and positive closed signed volume.
#[cfg(test)]
pub fn verify_mirrored_3mf_outward_orientation(
    doc: &CadDocument,
    split_x_mm: f64,
    mirrored_center_mm: DVec3,
) -> Result<(), StepError> {
    let mesh = doc.meshes.first().ok_or_else(|| {
        StepError::Assertion("mirrored 3MF assembly produced zero mesh bodies".to_string())
    })?;
    if mesh.format != MeshFormat::ThreeMf || mesh.format.label() != "3MF (OPC Archive)" {
        return Err(StepError::Assertion(format!(
            "expected MeshFormat::ThreeMf ('3MF (OPC Archive)'), got {:?} ('{}')",
            mesh.format,
            mesh.format.label()
        )));
    }
    let mut mirrored_tri_count = 0usize;
    let mut signed_vol6 = 0.0f64;

    for tri in &mesh.triangles {
        let v0 = mesh.vertices_mm[tri.indices[0] as usize];
        let v1 = mesh.vertices_mm[tri.indices[1] as usize];
        let v2 = mesh.vertices_mm[tri.indices[2] as usize];
        let centroid = (v0 + v1 + v2) / 3.0;
        if centroid.x <= split_x_mm {
            continue;
        }
        mirrored_tri_count += 1;
        let geom_n = (v1 - v0).cross(v2 - v0);
        let outward = centroid - mirrored_center_mm;
        if geom_n.dot(outward) <= 0.0 || tri.normal.dot(outward) <= 0.0 {
            return Err(StepError::Assertion(format!(
                "mirrored 3MF component triangle at {centroid:?} has inward-facing normal {:?} (det < 0 winding flip failed)",
                tri.normal
            )));
        }
        let r0 = v0 - mirrored_center_mm;
        let r1 = v1 - mirrored_center_mm;
        let r2 = v2 - mirrored_center_mm;
        signed_vol6 += r0.dot(r1.cross(r2));
    }

    if mirrored_tri_count < 12 {
        return Err(StepError::Assertion(format!(
            "expected >= 12 triangles in mirrored 3MF component (x > {split_x_mm:.2}), found {mirrored_tri_count}"
        )));
    }
    if signed_vol6 <= 0.0 {
        return Err(StepError::Assertion(format!(
            "mirrored 3MF component has non-positive signed volume ({:.4} mm^3)",
            signed_vol6 / 6.0
        )));
    }
    Ok(())
}

fn then_mirrored_3mf_preserves_outward_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
        .map_err(|e| {
            StepError::Assertion(format!("mirrored 3MF query_cad_inspection failed: {e}"))
        })?;
    let ms = rep.mesh_summary.as_ref().ok_or_else(|| {
        StepError::Assertion("mirrored 3MF assembly produced zero mesh bodies".to_string())
    })?;
    world.record_observation(
        "mirrored_3mf.signed_volume_mm3",
        format!("{:.3}", ms.signed_volume_mm3),
    );
    world.record_observation(
        "mirrored_3mf.all_normals_outward",
        rep.all_face_normals_outward.to_string(),
    );
    if ms.triangle_count < 24 {
        return Err(StepError::Assertion(format!(
            "expected >= 24 triangles in mirrored 3MF assembly, found {}",
            ms.triangle_count
        )));
    }
    if ms.signed_volume_mm3 <= 0.0 || !ms.is_watertight || !rep.all_face_normals_outward {
        return Err(StepError::Assertion(format!(
            "mirrored 3MF assembly failed outward winding check: signed_volume={:.4} mm³, watertight={}, all_normals_outward={}",
            ms.signed_volume_mm3, ms.is_watertight, rep.all_face_normals_outward
        )));
    }
    Ok(())
}

// ── Scenario 5: Minimal 3MF without `_rels/.rels` or `<build>` declaring meter units ─────────────

fn given_minimal_3mf_meter_fallback_on_disk(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let lx_mm = args.var_num("w")?;
    let ly_mm = args.var_num("d")?;
    let lz_mm = args.var_num("h")?;

    let st = &mut world.cad_state.p45_m2;
    st.minimal_3mf_bytes =
        encode_minimal_meter_fallback_3mf([lx_mm / 1000.0, ly_mm / 1000.0, lz_mm / 1000.0]);
    st.minimal_3mf_expected_mm = [lx_mm, ly_mm, lz_mm];
    Ok(())
}

fn then_minimal_3mf_bounds_match(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = [args.var_num("w")?, args.var_num("d")?, args.var_num("h")?];
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| {
            StepError::Assertion(format!("minimal 3MF query_cad_inspection failed: {e}"))
        })?;
    let ms = rep.mesh_summary.as_ref().ok_or_else(|| {
        StepError::Assertion("minimal meter 3MF inspection missing mesh_summary".to_string())
    })?;
    if !ms.applied_unit.to_ascii_lowercase().contains("meter")
        || ms.applied_unit.to_ascii_lowercase().contains("milli")
    {
        return Err(StepError::Assertion(format!(
            "expected minimal 3MF `unit=\"meter\"` to apply Meter unit, got '{}'",
            ms.applied_unit
        )));
    }
    verify_report_size_matches(
        &rep,
        expected,
        CAD_BOUND_TOL_MM,
        "minimal meter fallback 3MF",
    )?;
    let sz = rep.size_mm;
    world.record_observation(
        "minimal_3mf_bounds_mm",
        format!("{:.3} x {:.3} x {:.3}", sz[0], sz[1], sz[2]),
    );
    Ok(())
}

// ── Scenarios 4, 6, 7, 8: Single-fault malformed/unsafe mesh file rejections ─────────────────────

fn wrap_3mf_model(model_xml: &str) -> Vec<u8> {
    build_stored_zip_bytes(&[("3D/3dmodel.model", model_xml.as_bytes())])
}

fn build_mesh_error_fixture_payload(fixture: MeshErrorFixture) -> (String, Vec<u8>) {
    match fixture {
        MeshErrorFixture::TruncatedBinaryStl => {
            // 80-byte header + tri_count=10 (requires 584 bytes) truncated to 100 bytes total.
            let mut bytes = vec![0u8; 100];
            bytes[..14].copy_from_slice(b"truncated_test");
            bytes[80..84].copy_from_slice(&10u32.to_le_bytes());
            ("truncated_binary.stl".to_string(), bytes)
        }
        MeshErrorFixture::UnsafePath3mf => {
            let bytes = build_stored_zip_bytes(&[
                ("../escape.model", b"<model/>"),
                ("3D/3dmodel.model", b"<model/>"),
            ]);
            ("unsafe_traversal.3mf".to_string(), bytes)
        }
        MeshErrorFixture::EmptyMeshFile => ("empty_mesh.stl".to_string(), Vec::new()),
        MeshErrorFixture::CorruptObjFaceIndex => (
            "corrupt_face_index.obj".to_string(),
            b"v 0 0 0\nv 10 0 0\nv 10 10 0\nf 1 2 99\n".to_vec(),
        ),
        MeshErrorFixture::NonFiniteBinaryStl => {
            let mut bytes = vec![0u8; 84 + 50];
            bytes[..12].copy_from_slice(b"nan_bin_test");
            bytes[80..84].copy_from_slice(&1u32.to_le_bytes());
            // Vertex 0 X = NaN at offset 84 + 12
            bytes[96..100].copy_from_slice(&f32::NAN.to_le_bytes());
            ("non_finite_binary.stl".to_string(), bytes)
        }
        MeshErrorFixture::MalformedAsciiStlVertex => (
            "malformed_ascii_vertex.stl".to_string(),
            b"solid bad\nfacet normal 0 0 1\nouter loop\nvertex 0.0 1.0\nendloop\nendfacet\nendsolid bad\n"
                .to_vec(),
        ),
        MeshErrorFixture::InvalidAsciiStlFloat => (
            "invalid_ascii_float.stl".to_string(),
            b"solid bad\nfacet normal 0 0 1\nouter loop\nvertex not_a_num 0.0 0.0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid bad\n"
                .to_vec(),
        ),
        MeshErrorFixture::NonFiniteAsciiStlVertex => (
            "non_finite_ascii.stl".to_string(),
            b"solid bad\nfacet normal 0 0 1\nouter loop\nvertex NaN 0.0 0.0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid bad\n"
                .to_vec(),
        ),
        MeshErrorFixture::EmptyAsciiStlFacets => (
            "zero_facets_ascii.stl".to_string(),
            b"solid zero_facets\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nendloop\nendfacet\nendsolid zero_facets\n"
                .to_vec(),
        ),
        MeshErrorFixture::MalformedObjVertex => (
            "malformed_obj_vertex.obj".to_string(),
            b"v 1.0 2.0\nf 1 1 1\n".to_vec(),
        ),
        MeshErrorFixture::NonFiniteObjVertex => (
            "non_finite_obj_vertex.obj".to_string(),
            b"v NaN 0.0 0.0\nv 10 0 0\nv 10 10 0\nf 1 2 3\n".to_vec(),
        ),
        MeshErrorFixture::UnsupportedMeshExtension => (
            "unsupported_mesh.ply".to_string(),
            b"ply\nformat ascii 1.0\nend_header\n".to_vec(),
        ),
        MeshErrorFixture::Corrupt3mfZip => (
            "corrupt_zip.3mf".to_string(),
            b"this is not a valid zip archive".to_vec(),
        ),
        MeshErrorFixture::MissingModel3mf => (
            "missing_model.3mf".to_string(),
            build_stored_zip_bytes(&[("readme.txt", b"no 3dmodel xml here")]),
        ),
        MeshErrorFixture::Invalid3mfTransform => (
            "invalid_transform.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build><item objectid="1" transform="1 0 0"/></build></model>"#,
            ),
        ),
        MeshErrorFixture::CyclicComponent3mf => (
            "cyclic_component.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><components><component objectid="2"/></components></object><object id="2"><components><component objectid="1"/></components></object></resources><build><item objectid="1"/></build></model>"#,
            ),
        ),
        MeshErrorFixture::Missing3mfObjectRef => (
            "missing_object_ref.3mf".to_string(),
            wrap_3mf_model(r#"<model><resources/><build><item objectid="999"/></build></model>"#),
        ),
        MeshErrorFixture::OutOfBounds3mfTriangle => (
            "oob_triangle.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="99"/></triangles></mesh></object></resources><build><item objectid="1"/></build></model>"#,
            ),
        ),
        MeshErrorFixture::EmptyTriangles3mf => (
            "zero_triangles.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/></vertices><triangles/></mesh></object></resources><build><item objectid="1"/></build></model>"#,
            ),
        ),
        MeshErrorFixture::Malformed3mfVertexXml => (
            "malformed_vertex.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0"/></vertices></mesh></object></resources></model>"#,
            ),
        ),
        MeshErrorFixture::Invalid3mfVertexFloat => (
            "invalid_vertex_float.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="bad" y="0" z="0"/></vertices></mesh></object></resources></model>"#,
            ),
        ),
        MeshErrorFixture::NonFinite3mfVertex => (
            "non_finite_vertex.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="NaN" y="0" z="0"/></vertices></mesh></object></resources></model>"#,
            ),
        ),
        MeshErrorFixture::Missing3mfTriangleAttr => (
            "missing_tri_attr.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="1"/></triangles></mesh></object></resources></model>"#,
            ),
        ),
        MeshErrorFixture::Invalid3mfTriangleIndex => (
            "invalid_tri_index.3mf".to_string(),
            wrap_3mf_model(
                r#"<model><resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices><triangles><triangle v1="0" v2="bad" v3="2"/></triangles></mesh></object></resources></model>"#,
            ),
        ),
        MeshErrorFixture::Missing3mfObjectId => (
            "missing_object_id.3mf".to_string(),
            wrap_3mf_model(r#"<model><resources><object type="model"/></resources></model>"#),
        ),
        MeshErrorFixture::Invalid3mfObjectId => (
            "invalid_object_id.3mf".to_string(),
            wrap_3mf_model(r#"<model><resources><object id="abc"/></resources></model>"#),
        ),
        MeshErrorFixture::NonUtf83mfModel => (
            "non_utf8_model.3mf".to_string(),
            build_stored_zip_bytes(&[("3D/3dmodel.model", &[0xFF, 0xFE, 0xFD, 0xFC])]),
        ),
        MeshErrorFixture::BackslashUnsafe3mf => (
            "backslash_unsafe.3mf".to_string(),
            build_stored_zip_bytes(&[(r"3D\3dmodel.model", b"<model/>")]),
        ),
    }
}

fn given_mesh_error_fixture_on_disk(
    world: &mut BddWorld,
    fixture: MeshErrorFixture,
) -> Result<(), StepError> {
    let payload = build_mesh_error_fixture_payload(fixture);
    world
        .cad_state
        .p45_m2
        .pending_error_fixtures
        .insert(fixture, payload);
    world.cad_state.p45_m2.error_results.remove(&fixture);
    world.cad_state.p45_m2.last_error_fixture = Some(fixture);
    Ok(())
}

fn when_attempt_import_single_invalid_mesh_file(
    world: &mut BddWorld,
    fixture: MeshErrorFixture,
) -> Result<(), StepError> {
    let (file_name, bytes) = world
        .cad_state
        .p45_m2
        .pending_error_fixtures
        .get(&fixture)
        .cloned()
        .ok_or_else(|| {
            StepError::MissingState(format!("pending invalid mesh fixture {fixture:?}"))
        })?;
    let outcome = world.driver.import_mesh(&file_name, &bytes, None)?;
    world.mark_driver_exercised();
    world
        .cad_state
        .p45_m2
        .error_results
        .insert(fixture, outcome.err());
    world.cad_state.p45_m2.last_error_fixture = Some(fixture);
    Ok(())
}

/// Verifies `err` matches the expected [`MeshImportErrorClass`] with a non-empty message.
pub fn verify_mesh_import_error_class(
    error_class: MeshImportErrorClass,
    err: Option<&CadError>,
) -> Result<(), StepError> {
    let err = err.ok_or_else(|| {
        StepError::Assertion(format!(
            "expected invalid mesh import to fail with {error_class:?}, but it succeeded"
        ))
    })?;
    let msg = err.to_string();
    if msg.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "invalid mesh error ({error_class:?}) returned an empty message"
        )));
    }
    let valid = match error_class {
        MeshImportErrorClass::UnsafeArchivePath => {
            matches!(err, CadError::UnsafeArchivePath { .. })
        }
        MeshImportErrorClass::EmptyInput => matches!(err, CadError::EmptyInput),
        MeshImportErrorClass::UnsupportedMeshFormat => {
            matches!(err, CadError::UnsupportedMeshFormat { .. })
                || (matches!(err, CadError::MeshParse { .. })
                    && msg.to_ascii_lowercase().contains("unsupported"))
        }
        MeshImportErrorClass::MeshParseError => matches!(err, CadError::MeshParse { .. }),
    };
    if !valid {
        return Err(StepError::Assertion(format!(
            "expected error class {error_class:?}, got {err:?}"
        )));
    }
    Ok(())
}

/// Verifies `err` matches the expected [`CadError`] rejection class for `fault` with a non-empty message.
#[cfg(test)]
pub fn verify_mesh_error_fixture_rejected(
    fault: MeshErrorFixture,
    err: Option<&CadError>,
) -> Result<(), StepError> {
    let class = match fault {
        MeshErrorFixture::UnsafePath3mf | MeshErrorFixture::BackslashUnsafe3mf => {
            MeshImportErrorClass::UnsafeArchivePath
        }
        MeshErrorFixture::EmptyMeshFile => MeshImportErrorClass::EmptyInput,
        MeshErrorFixture::UnsupportedMeshExtension => MeshImportErrorClass::UnsupportedMeshFormat,
        _ => MeshImportErrorClass::MeshParseError,
    };
    verify_mesh_import_error_class(class, err)
}

fn then_invalid_mesh_fails_with_class(
    world: &mut BddWorld,
    error_class: MeshImportErrorClass,
) -> Result<(), StepError> {
    let fixture = world
        .cad_state
        .p45_m2
        .last_error_fixture
        .ok_or_else(|| StepError::MissingState("last_error_fixture".to_string()))?;
    let err = world
        .cad_state
        .p45_m2
        .error_results
        .get(&fixture)
        .and_then(Option::as_ref);
    verify_mesh_import_error_class(error_class, err)
}
