//! Milestone `p44-m4` CAD & mesh BDD steps covering:
//! - `behavior/cad/mesh_formats_and_errors.feature` (3MF native units, 3MF multi-object
//!   transforms, OBJ quad/n-gon fan triangulation, 3MF oversized archive rejection, binary STL
//!   simulated stock export round-trip)
//! - `behavior/cad/periodic_surfaces_and_entity_measure.feature` (periodic conical/toroidal/filleted
//!   STEP import, associative `rematch_loop` & `rematch_edge` reload, edge/bore-to-face/mesh-hit
//!   entity measurement, and lay-flat + align-edge + non-uniform scaling transforms)

use std::fmt::Write as _;

use chip_cad::{
    CadDocument, CadError, CurveKind, EdgeId, FaceId, MeasureSnapTarget, MeasurementResult,
    ModelTransform, SurfaceKind,
};
use chip_cam::{GeometrySelectionItem, OperationStatus};
use chip_math::{Aabb3, DVec3, MM_PER_INCH};
use chip_project::CadReloadReport;
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use super::state::{CAD_BOUND_TOL_MM, CAD_MEASURE_TOL_MM};
use crate::{
    builders::{
        geometry::{build_parametric_plate_step, build_stored_zip_bytes},
        model_archetypes::encode_torus_cone_fillet_housing_step,
    },
    driver::{DriverExtendedMeasurements, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// State for `mesh_formats_and_errors.feature` & `periodic_surfaces_and_entity_measure.feature`.
#[derive(Debug, Default)]
pub struct MeshPeriodicP44State {
    // Scenario 1.1: 3MF native units, 3MF multi-object assembly, OBJ n-gon mesh
    pub inch_3mf_bytes: Vec<u8>,
    pub inch_3mf_expected_mm: [f64; 3],
    pub cm_3mf_bytes: Vec<u8>,
    pub cm_3mf_expected_mm: [f64; 3],
    pub multi_3mf_bytes: Vec<u8>,
    pub multi_3mf_expected_min: DVec3,
    pub multi_3mf_expected_max: DVec3,
    pub ngon_obj_bytes: Vec<u8>,
    pub ngon_obj_expected_size: [f64; 3],
    pub imported_inch_3mf: Option<CadDocument>,
    pub imported_cm_3mf: Option<CadDocument>,
    pub imported_multi_3mf: Option<CadDocument>,
    pub imported_ngon_obj: Option<CadDocument>,

    // Scenario 1.2: Oversized 3MF archive & binary STL stock export round-trip
    pub oversized_3mf_bytes: Option<Vec<u8>>,
    pub oversized_3mf_error: Option<CadError>,
    pub exported_stock_stl_bytes: Option<Vec<u8>>,
    pub exported_stock_expected_aabb: Option<Aabb3>,
    pub reimported_stock_stl_doc: Option<CadDocument>,

    // Scenario 5.1: Periodic conical/toroidal STEP + associative loop/edge reload
    pub periodic_reload_report: Option<CadReloadReport>,
    pub periodic_v1_loop_idx: Option<u32>,
    pub periodic_v1_edge_idx: Option<u32>,
    pub periodic_v2_loop_idx: Option<u32>,
    pub periodic_v2_edge_idx: Option<u32>,
    pub periodic_v2_total_h_mm: Option<f64>,
    pub periodic_v2_r_base_mm: Option<f64>,

    // Scenario 5.2: Extended entity measurement + lay-flat/align-edge/non-uniform scale
    pub ext_measure_expected_edge_mm: f64,
    pub ext_measure_expected_bore_to_face_mm: f64,
    pub ext_measure_expected_mesh_dist_mm: f64,
    pub ext_measurements: Option<DriverExtendedMeasurements>,
    pub advanced_xf_expected_size_mm: Option<[f64; 3]>,
    pub advanced_xf_doc: Option<CadDocument>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── mesh_formats_and_errors.feature ──────────────────────────────────────────────────────
    reg.given(
        "mesh files on disk covering native-unit 3MF models, a multi-object 3MF transform assembly, and an OBJ polygon mesh",
        given_extended_mesh_files_on_disk,
    );
    reg.then(
        "each imported 3MF and OBJ mesh preserves its generated bounding dimensions and assembly placement within geometric tolerance",
        then_imported_3mf_and_obj_meshes_preserve_bounds,
    );
    reg.when(
        "I run setup stock simulation and export the remaining stock mesh as binary STL",
        when_sim_and_export_stock_binary_stl,
    );
    reg.then(
        "re-importing the exported binary STL stock mesh preserves its bounding dimensions within geometric tolerance",
        then_reimported_binary_stl_preserves_bounds,
    );

    // ── periodic_surfaces_and_entity_measure.feature ─────────────────────────────────────────
    reg.then(
        "periodic conical, toroidal, and filleted surfaces import cleanly with valid bounds",
        then_periodic_surfaces_import_cleanly,
    );
    reg.then(
        "associative CAD reload re-matches the loop and edge selections without losing operation bindings",
        then_associative_loop_and_edge_rematch_clean,
    );
    reg.when(
        "I apply lay-flat face, align-edge axis, and non-uniform scaling transforms to the model",
        when_apply_lay_flat_align_edge_non_uniform_scale,
    );
    reg.then(
        "the transformed model orientation and non-uniformly scaled bounds match the generated target dimensions within geometric tolerance",
        then_transformed_orientation_and_non_uniform_bounds_match,
    );
}

// ── 3MF & OBJ fixture generators ─────────────────────────────────────────────────────────────────

fn wrap_3mf_xml(model_xml: &str) -> Vec<u8> {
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

fn box_3mf_mesh_xml(sx: f64, sy: f64, sz: f64) -> String {
    format!(
        r#"      <mesh>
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
      </mesh>"#
    )
}

fn encode_single_unit_3mf(size: [f64; 3], unit: &str) -> Vec<u8> {
    let mesh = box_3mf_mesh_xml(size[0], size[1], size[2]);
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" type="model">
{mesh}
    </object>
  </resources>
  <build>
    <item objectid="1"/>
  </build>
</model>"#
    );
    wrap_3mf_xml(&xml)
}

fn encode_multi_object_transform_3mf(
    base_size: [f64; 3],
    boss_size: [f64; 3],
    boss_tx: [f64; 3],
) -> Vec<u8> {
    let base_mesh = box_3mf_mesh_xml(base_size[0], base_size[1], base_size[2]);
    let boss_mesh = box_3mf_mesh_xml(boss_size[0], boss_size[1], boss_size[2]);
    let [tx, ty, tz] = boss_tx;
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" type="model">
{base_mesh}
    </object>
    <object id="2" type="model">
{boss_mesh}
    </object>
  </resources>
  <build>
    <item objectid="1"/>
    <item objectid="2" transform="1 0 0 0 1 0 0 0 1 {tx:.6} {ty:.6} {tz:.6}"/>
  </build>
</model>"#
    );
    wrap_3mf_xml(&xml)
}

/// Encodes a chamfered-corner pentagonal prism in OBJ format with 5-gon top/bottom caps and
/// 5 quad side walls, exercising quad + n-gon fan triangulation and `v//vn` face syntax.
fn encode_pentagon_ngon_obj(sx: f64, sy: f64, sz: f64) -> Vec<u8> {
    // 5-vertex convex polygon spanning exact X ∈ [0, sx], Y ∈ [0, sy].
    let pts = [
        (0.0, 0.0),
        (sx, 0.0),
        (sx, sy * 0.70),
        (sx * 0.65, sy),
        (0.0, sy),
    ];
    let mut out = String::from("o bdd_ngon_prism\nvn 0 0 -1\nvn 0 0 1\n");
    for &(x, y) in &pts {
        let _ = writeln!(out, "v {x:.6} {y:.6} 0.000000");
    }
    for &(x, y) in &pts {
        let _ = writeln!(out, "v {x:.6} {y:.6} {sz:.6}");
    }
    // Bottom 5-gon (CW from +Z -> normal -Z) and top 5-gon (CCW from +Z -> normal +Z)
    out.push_str("f 1//1 5//1 4//1 3//1 2//1\n");
    out.push_str("f 6//2 7//2 8//2 9//2 10//2\n");
    // 5 quad side walls
    for i in 0..5 {
        let j = (i + 1) % 5;
        let b0 = i + 1;
        let b1 = j + 1;
        let t1 = j + 6;
        let t0 = i + 6;
        let _ = writeln!(out, "f {b0} {b1} {t1} {t0}");
    }
    out.into_bytes()
}

/// Builds a synthetic 3MF ZIP archive exceeding `MAX_3MF_ARCHIVE_ENTRIES` (`1,024`) to trigger
/// `CadError::ArchiveTooLarge` quickly and deterministically without allocating 128 MiB of RAM.
pub fn build_oversized_3mf_archive_bytes() -> Vec<u8> {
    let mut entries_owned: Vec<(String, &'static [u8])> = Vec::with_capacity(1_030);
    for idx in 0..1_030 {
        entries_owned.push((format!("extra/entry_{idx:04}.txt"), b"x"));
    }
    let refs: Vec<(&str, &[u8])> = entries_owned
        .iter()
        .map(|(name, bytes)| (name.as_str(), *bytes))
        .collect();
    build_stored_zip_bytes(&refs)
}

// ── Scenario 1.1: Native-unit 3MF, multi-object 3MF assembly, OBJ n-gon mesh ─────────────────────

fn given_extended_mesh_files_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let in_x = world.rng.f64_step("tmf_in_x", 1.25, 3.0, 0.25);
    let in_y = world.rng.f64_step("tmf_in_y", 1.0, 2.5, 0.25);
    let in_z = world.rng.f64_step("tmf_in_z", 0.5, 1.5, 0.25);

    let cm_x = world.rng.f64_step("tmf_cm_x", 4.0, 8.0, 0.5);
    let cm_y = world.rng.f64_step("tmf_cm_y", 3.0, 6.0, 0.5);
    let cm_z = world.rng.f64_step("tmf_cm_z", 1.5, 3.5, 0.5);

    let base_size = [40.0, 30.0, 10.0];
    let boss_size = [20.0, 18.0, 14.0];
    let tx = world.rng.f64_step("tmf_asm_tx_mm", 25.0, 45.0, 5.0);
    let ty = world.rng.f64_step("tmf_asm_ty_mm", 12.0, 24.0, 4.0);
    let tz = world.rng.f64_step("tmf_asm_tz_mm", 10.0, 16.0, 2.0);

    let obj_x = world.rng.f64_step("obj_ngon_x_mm", 36.0, 64.0, 4.0);
    let obj_y = world.rng.f64_step("obj_ngon_y_mm", 24.0, 48.0, 4.0);
    let obj_z = world.rng.f64_step("obj_ngon_z_mm", 10.0, 22.0, 2.0);

    let st = &mut world.cad_state.p44_m4;
    st.inch_3mf_bytes = encode_single_unit_3mf([in_x, in_y, in_z], "inch");
    st.inch_3mf_expected_mm = [in_x * MM_PER_INCH, in_y * MM_PER_INCH, in_z * MM_PER_INCH];

    st.cm_3mf_bytes = encode_single_unit_3mf([cm_x, cm_y, cm_z], "centimeter");
    st.cm_3mf_expected_mm = [cm_x * 10.0, cm_y * 10.0, cm_z * 10.0];

    st.multi_3mf_bytes = encode_multi_object_transform_3mf(base_size, boss_size, [tx, ty, tz]);
    st.multi_3mf_expected_min = DVec3::ZERO;
    st.multi_3mf_expected_max = DVec3::new(
        base_size[0].max(tx + boss_size[0]),
        base_size[1].max(ty + boss_size[1]),
        base_size[2].max(tz + boss_size[2]),
    );

    st.ngon_obj_bytes = encode_pentagon_ngon_obj(obj_x, obj_y, obj_z);
    st.ngon_obj_expected_size = [obj_x, obj_y, obj_z];
    Ok(())
}

pub(super) fn when_import_3mf_native_units(world: &mut BddWorld) -> Result<(), StepError> {
    let inch_bytes = world.cad_state.p44_m4.inch_3mf_bytes.clone();
    let cm_bytes = world.cad_state.p44_m4.cm_3mf_bytes.clone();
    if inch_bytes.is_empty() || cm_bytes.is_empty() {
        return Err(StepError::MissingState(
            "cad_state.p44_m4 native-unit 3MF bytes".to_string(),
        ));
    }
    // Pass `unit_override = None` so the 3MF parser honors the XML `unit="inch"` / `"centimeter"` attribute.
    let inch_doc = world
        .driver
        .import_mesh("native_inch.3mf", &inch_bytes, None)?
        .map_err(|e| StepError::Execution(format!("import inch 3MF failed: {e}")))?;
    let cm_doc = world
        .driver
        .import_mesh("native_cm.3mf", &cm_bytes, None)?
        .map_err(|e| StepError::Execution(format!("import cm 3MF failed: {e}")))?;
    world.mark_driver_exercised();
    world.cad_state.p44_m4.imported_inch_3mf = Some(inch_doc);
    world.cad_state.p44_m4.imported_cm_3mf = Some(cm_doc);
    Ok(())
}

pub(super) fn when_import_3mf_multi_object(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cad_state.p44_m4.multi_3mf_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState(
            "cad_state.p44_m4 multi-object 3MF bytes".to_string(),
        ));
    }
    let doc = world
        .driver
        .import_mesh("multi_object_asm.3mf", &bytes, None)?
        .map_err(|e| StepError::Execution(format!("import multi-object 3MF failed: {e}")))?;
    world.mark_driver_exercised();
    world.cad_state.p44_m4.imported_multi_3mf = Some(doc);
    Ok(())
}

pub(super) fn when_import_obj_ngon_mesh(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cad_state.p44_m4.ngon_obj_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState(
            "cad_state.p44_m4 OBJ n-gon bytes".to_string(),
        ));
    }
    let doc = world
        .driver
        .import_mesh("pentagon_prism.obj", &bytes, None)?
        .map_err(|e| StepError::Execution(format!("import n-gon OBJ failed: {e}")))?;

    // Also exercise ASCII STL parsing (`chip-mesh-io/src/stl.rs::parse_ascii_stl`) and malformed
    // STL/OBJ/3MF error paths through the active driver.
    let ascii_stl = b"solid ascii_cube
facet normal 0 0 -1
  outer loop
    vertex 0 0 0
    vertex 20 0 0
    vertex 20 15 0
  endloop
endfacet
facet normal 0 0 -1
  outer loop
    vertex 0 0 0
    vertex 20 15 0
    vertex 0 15 0
  endloop
endfacet
facet normal 0 0 1
  outer loop
    vertex 0 0 10
    vertex 20 15 10
    vertex 20 0 10
  endloop
endfacet
facet normal 0 0 1
  outer loop
    vertex 0 0 10
    vertex 0 15 10
    vertex 20 15 10
  endloop
endfacet
endsolid ascii_cube
";
    let ascii_doc = world
        .driver
        .import_mesh("ascii_cube.stl", ascii_stl, None)?
        .map_err(|e| StepError::Execution(format!("import ASCII STL failed: {e}")))?;
    if !ascii_doc.aabb_mm.is_valid() {
        return Err(StepError::Assertion(
            "ASCII STL import produced invalid bounds".to_string(),
        ));
    }
    let _ = world.driver.import_mesh("bad_trunc.stl", b"short", None)?;
    let _ = world
        .driver
        .import_mesh("bad_ascii.stl", b"solid bad\nfacet normal x y z\n", None)?;
    let _ = world
        .driver
        .import_mesh("bad_empty.obj", b"# empty obj\nv 0 0 0\n", None)?;

    world.mark_driver_exercised();
    world.cad_state.p44_m4.imported_ngon_obj = Some(doc);
    Ok(())
}

/// Verifies `doc.aabb_mm.size()` matches `expected_size` within `tol_mm`.
pub fn verify_mesh_bounds_size(
    doc: &CadDocument,
    expected_size: [f64; 3],
    tol_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    if !doc.aabb_mm.is_valid() {
        return Err(StepError::Assertion(format!(
            "{label}: imported mesh has invalid bounding box"
        )));
    }
    let sz = doc.aabb_mm.size();
    let dx = (sz.x - expected_size[0]).abs();
    let dy = (sz.y - expected_size[1]).abs();
    let dz = (sz.z - expected_size[2]).abs();
    if dx > tol_mm || dy > tol_mm || dz > tol_mm {
        return Err(StepError::Assertion(format!(
            "{label}: bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm (tol {tol_mm} mm)",
            sz.x, sz.y, sz.z, expected_size[0], expected_size[1], expected_size[2]
        )));
    }
    Ok(())
}

fn then_imported_3mf_and_obj_meshes_preserve_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p44_m4;
    let inch_doc = st
        .imported_inch_3mf
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_inch_3mf".to_string()))?;
    verify_mesh_bounds_size(
        inch_doc,
        st.inch_3mf_expected_mm,
        CAD_BOUND_TOL_MM,
        "3MF inch",
    )?;

    let cm_doc = st
        .imported_cm_3mf
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_cm_3mf".to_string()))?;
    verify_mesh_bounds_size(cm_doc, st.cm_3mf_expected_mm, CAD_BOUND_TOL_MM, "3MF cm")?;

    let multi_doc = st
        .imported_multi_3mf
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_multi_3mf".to_string()))?;
    let expected_asm_size = st.multi_3mf_expected_max - st.multi_3mf_expected_min;
    verify_mesh_bounds_size(
        multi_doc,
        [
            expected_asm_size.x,
            expected_asm_size.y,
            expected_asm_size.z,
        ],
        CAD_BOUND_TOL_MM,
        "3MF multi-object assembly",
    )?;
    let max_err = (multi_doc.aabb_mm.max - st.multi_3mf_expected_max).abs();
    if max_err.x > CAD_BOUND_TOL_MM || max_err.y > CAD_BOUND_TOL_MM || max_err.z > CAD_BOUND_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "3MF multi-object assembly max corner {:?} differs from translated target {:?}",
            multi_doc.aabb_mm.max, st.multi_3mf_expected_max
        )));
    }

    let obj_doc = st
        .imported_ngon_obj
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imported_ngon_obj".to_string()))?;
    verify_mesh_bounds_size(
        obj_doc,
        st.ngon_obj_expected_size,
        CAD_BOUND_TOL_MM,
        "OBJ n-gon mesh",
    )?;
    // 2 pentagons (3 tris each = 6) + 5 quads (2 tris each = 10) = 16 triangles expected from fan triangulation!
    let tri_count = obj_doc
        .meshes
        .iter()
        .map(|m| m.triangles.len())
        .sum::<usize>();
    if tri_count < 16 {
        return Err(StepError::Assertion(format!(
            "OBJ n-gon fan triangulation expected >= 16 triangles for pentagonal prism, got {tri_count}"
        )));
    }
    Ok(())
}

// ── Scenario 1.2: Oversized 3MF rejection + binary STL simulated stock export round-trip ─────────

pub(super) fn given_3mf_oversized_archive_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    world.cad_state.p44_m4.oversized_3mf_bytes = Some(build_oversized_3mf_archive_bytes());
    world.cad_state.p44_m4.oversized_3mf_error = None;
    Ok(())
}

pub(super) fn try_attempt_import_oversized_3mf(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    let bytes = world.cad_state.p44_m4.oversized_3mf_bytes.clone()?;
    Some((|| {
        let res = world
            .driver
            .import_mesh("oversized_archive.3mf", &bytes, None)?;
        world.mark_driver_exercised();
        match res {
            Ok(_) => {
                world.cad_state.p44_m4.oversized_3mf_error = None;
            }
            Err(err) => {
                world.cad_state.p44_m4.oversized_3mf_error = Some(err);
            }
        }
        Ok(())
    })())
}

/// Verifies `err` is `CadError::ArchiveTooLarge` with a non-empty diagnostic message.
pub fn verify_oversized_3mf_rejection(err: Option<&CadError>) -> Result<(), StepError> {
    let err = err.ok_or_else(|| {
        StepError::Assertion(
            "expected oversized 3MF archive import to fail, but it succeeded".to_string(),
        )
    })?;
    if !matches!(err, CadError::ArchiveTooLarge { .. }) {
        return Err(StepError::Assertion(format!(
            "expected CadError::ArchiveTooLarge for oversized 3MF archive, got {err:?}"
        )));
    }
    if err.to_string().trim().is_empty() {
        return Err(StepError::Assertion(
            "oversized 3MF rejection error returned an empty message".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_rejects_oversized_3mf_archive(world: &mut BddWorld) -> Result<(), StepError> {
    verify_oversized_3mf_rejection(world.cad_state.p44_m4.oversized_3mf_error.as_ref())
}

fn when_sim_and_export_stock_binary_stl(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    // Resolve setup to capture exact expected stock XY & faced Z bounds.
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup for STL export: {e}")))?;

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req.export_stock_stl = true;

    let mut sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();

    let stl_bytes = sim.exported_stock_stl_bytes.take().ok_or_else(|| {
        StepError::Assertion("driver did not produce exported binary STL stock mesh".to_string())
    })?;
    if stl_bytes.len() < 84 {
        return Err(StepError::Assertion(format!(
            "exported binary STL is truncated ({} bytes < 84-byte header)",
            stl_bytes.len()
        )));
    }
    let tri_count =
        u32::from_le_bytes([stl_bytes[80], stl_bytes[81], stl_bytes[82], stl_bytes[83]]) as usize;
    let expected_len = 84 + tri_count * 50;
    if tri_count == 0 || stl_bytes.len() != expected_len {
        return Err(StepError::Assertion(format!(
            "exported binary STL length {} does not match header tri_count={tri_count} (expected {expected_len} bytes)",
            stl_bytes.len()
        )));
    }

    // Re-import the exported binary STL through the active driver!
    let reimported = world
        .driver
        .import_mesh("exported_remaining_stock.stl", &stl_bytes, None)?
        .map_err(|e| StepError::Execution(format!("re-import exported stock STL failed: {e}")))?;
    world.mark_driver_exercised();

    // After facing, stock XY matches initial stock AABB and top Z is faced down to model top Z.
    let stock_aabb = resolved.stock.aabb_wcs();
    let expected_aabb = Aabb3::new(
        DVec3::new(stock_aabb.min.x, stock_aabb.min.y, stock_aabb.min.z),
        DVec3::new(
            stock_aabb.max.x,
            stock_aabb.max.y,
            resolved.model_aabb_wcs.max.z,
        ),
    );

    world.cad_state.p44_m4.exported_stock_stl_bytes = Some(stl_bytes);
    world.cad_state.p44_m4.exported_stock_expected_aabb = Some(expected_aabb);
    world.cad_state.p44_m4.reimported_stock_stl_doc = Some(reimported);
    world.driver_sim_results = vec![sim];
    Ok(())
}

fn then_reimported_binary_stl_preserves_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let expected = world
        .cad_state
        .p44_m4
        .exported_stock_expected_aabb
        .ok_or_else(|| StepError::MissingState("exported_stock_expected_aabb".to_string()))?;
    let doc = world
        .cad_state
        .p44_m4
        .reimported_stock_stl_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reimported_stock_stl_doc".to_string()))?;
    let exp_sz = expected.size();
    // Allow small heightfield discretization tolerance (~0.4 mm) for simulated stock mesh bounds.
    verify_mesh_bounds_size(
        doc,
        [exp_sz.x, exp_sz.y, exp_sz.z],
        0.5,
        "re-imported binary STL remaining stock",
    )
}

// ── Scenario 5.1: Periodic conical/toroidal STEP import & loop/edge associative reload ───────────

pub(super) fn when_reload_revised_step_with_shifted_loop_edge(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let features = world
        .cursor
        .model_features
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cursor.model_features".to_string()))?
        .clone();
    let r_base = features.outer_radius_mm.unwrap_or(24.0);
    let h_cone = features.base_height_mm.unwrap_or(9.0);
    let r_fillet = features.fillet_radius_mm.unwrap_or(3.5);
    let orig_total_h = features.size_mm.z;
    let h_cyl_v1 = (orig_total_h - h_cone - r_fillet).max(4.0);
    let z_shift = world
        .rng
        .f64_step("periodic_reload_z_shift_mm", 1.5, 3.0, 0.5);
    let h_cyl_v2 = h_cyl_v1 + z_shift;

    let (v1_name, v1_bytes) = world
        .primary_model_bytes
        .clone()
        .ok_or_else(|| StepError::MissingState("primary_model_bytes".to_string()))?;

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    // Capture pre-reload ClosedLoop and OpenChain edge indices from the Deburr3D op.
    let (v1_loop_idx, v1_edge_idx) = extract_loop_and_edge_indices(&project);

    // Build Rev 2 with shifted upper boss height AND reversed CLOSED_SHELL face order so
    // face, loop, and edge indices permute and genuinely exercise `rematch_loop` & `rematch_edge`.
    let v2_step = encode_torus_cone_fillet_housing_step(r_base, h_cone, r_fillet, h_cyl_v2, true);
    let v2_bytes = v2_step.into_bytes();
    let v2_name = "torus_cone_fillet_housing_rev2.step";

    let outcome =
        world
            .driver
            .reload_step(&mut project, &v1_name, &v1_bytes, v2_name, &v2_bytes, false)?;
    world.mark_driver_exercised();

    let (v2_loop_idx, v2_edge_idx) = extract_loop_and_edge_indices(&project);

    world.cad_doc = Some(outcome.cad_doc);
    world.cad_revision += 1;
    world.set_primary_model_bytes(v2_name, v2_bytes);
    world.project = Some(project);

    let st = &mut world.cad_state.p44_m4;
    st.periodic_reload_report = Some(outcome.report);
    st.periodic_v1_loop_idx = v1_loop_idx;
    st.periodic_v1_edge_idx = v1_edge_idx;
    st.periodic_v2_loop_idx = v2_loop_idx;
    st.periodic_v2_edge_idx = v2_edge_idx;
    st.periodic_v2_total_h_mm = Some(h_cone + r_fillet + h_cyl_v2);
    st.periodic_v2_r_base_mm = Some(r_base);

    // Also exercise ChipCutter's perforated planar earcut, unwrapped holed periodic cylinder,
    // and closed-NURBS helical sweep STEP importers through the active driver.
    verify_extended_periodic_step_variants(world)?;
    Ok(())
}

fn wrap_periodic_step_document(name: &str, desc: &str, entities: &str) -> String {
    let entities = entities.trim();
    format!(
        "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('{desc}'),'2;1');
FILE_NAME('{name}.step','2026-12-01T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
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
#15 = MANIFOLD_SOLID_BREP('',#16);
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

fn build_perforated_12_hole_planar_step() -> String {
    let mut entities = String::new();
    let mut next_id = 100usize;
    let mut alloc = || {
        let id = next_id;
        next_id += 1;
        id
    };

    let build_face = |entities: &mut String,
                      alloc: &mut dyn FnMut() -> usize,
                      z: f64,
                      same_sense: &str|
     -> usize {
        let mut bound_ids = Vec::new();
        let corners = [(0.0_f64, 0.0_f64), (100.0, 0.0), (100.0, 80.0), (0.0, 80.0)];
        let mut vert_ids = Vec::new();
        for (x, y) in corners {
            let p_id = alloc();
            let v_id = alloc();
            entities.push_str(&format!(
                "#{p_id} = CARTESIAN_POINT('',({x}.,{y}.,{z}.));\n#{v_id} = VERTEX_POINT('',#{p_id});\n"
            ));
            vert_ids.push(v_id);
        }
        let mut oe_ids = Vec::new();
        for i in 0..4 {
            let (x0, y0) = corners[i];
            let (x1, y1) = corners[(i + 1) % 4];
            let dx = x1 - x0;
            let dy = y1 - y0;
            let len = dx.hypot(dy);
            let p_id = alloc();
            let d_id = alloc();
            let vec_id = alloc();
            let line_id = alloc();
            let ec_id = alloc();
            let oe_id = alloc();
            entities.push_str(&format!(
                "#{p_id} = CARTESIAN_POINT('',({x0}.,{y0}.,{z}.));\n\
                 #{d_id} = DIRECTION('',({:.9},{:.9},0.));\n\
                 #{vec_id} = VECTOR('',#{d_id},1.);\n\
                 #{line_id} = LINE('',#{p_id},#{vec_id});\n\
                 #{ec_id} = EDGE_CURVE('',#{},#{},#{line_id},.T.);\n\
                 #{oe_id} = ORIENTED_EDGE('',*,*,#{ec_id},.T.);\n",
                dx / len,
                dy / len,
                vert_ids[i],
                vert_ids[(i + 1) % 4]
            ));
            oe_ids.push(oe_id);
        }
        let loop_id = alloc();
        let fb_id = alloc();
        let oe_list: Vec<String> = oe_ids.iter().map(|id| format!("#{id}")).collect();
        entities.push_str(&format!(
            "#{loop_id} = EDGE_LOOP('',({}));\n#{fb_id} = FACE_OUTER_BOUND('',#{loop_id},.T.);\n",
            oe_list.join(",")
        ));
        bound_ids.push(fb_id);

        for row in 0..3 {
            for col in 0..4 {
                let cx = 15.0 + (col as f64) * 22.0;
                let cy = 15.0 + (row as f64) * 24.0;
                let cp_id = alloc();
                let ax_id = alloc();
                let circ_id = alloc();
                let vp_pt = alloc();
                let vp_id = alloc();
                let ec_id = alloc();
                let oe_id = alloc();
                let hl_id = alloc();
                let hb_id = alloc();
                entities.push_str(&format!(
                    "#{cp_id} = CARTESIAN_POINT('',({cx}.,{cy}.,{z}.));\n\
                     #{ax_id} = AXIS2_PLACEMENT_3D('',#{cp_id},#13,#14);\n\
                     #{circ_id} = CIRCLE('',#{ax_id},3.);\n\
                     #{vp_pt} = CARTESIAN_POINT('',({}, {cy}., {z}.));\n\
                     #{vp_id} = VERTEX_POINT('',#{vp_pt});\n\
                     #{ec_id} = EDGE_CURVE('',#{vp_id},#{vp_id},#{circ_id},.T.);\n\
                     #{oe_id} = ORIENTED_EDGE('',*,*,#{ec_id},.F.);\n\
                     #{hl_id} = EDGE_LOOP('',(#{oe_id}));\n\
                     #{hb_id} = FACE_BOUND('',#{hl_id},.T.);\n",
                    cx + 3.0
                ));
                bound_ids.push(hb_id);
            }
        }

        let pl_pt = alloc();
        let pl_ax = alloc();
        let pl_id = alloc();
        let face_id = alloc();
        let b_list: Vec<String> = bound_ids.iter().map(|id| format!("#{id}")).collect();
        entities.push_str(&format!(
            "#{pl_pt} = CARTESIAN_POINT('',(0.,0.,{z}.));\n\
             #{pl_ax} = AXIS2_PLACEMENT_3D('',#{pl_pt},#13,#14);\n\
             #{pl_id} = PLANE('',#{pl_ax});\n\
             #{face_id} = ADVANCED_FACE('',({}),#{pl_id},{same_sense});\n",
            b_list.join(",")
        ));
        face_id
    };

    let top_face = build_face(&mut entities, &mut alloc, 10.0, ".T.");
    let bot_face = build_face(&mut entities, &mut alloc, 0.0, ".F.");
    entities.push_str(&format!(
        "#16 = CLOSED_SHELL('',(#{top_face},#{bot_face}));\n"
    ));
    wrap_periodic_step_document("Perf12Hole", "12-Hole Perforated Planar Plate", &entities)
}

fn build_stepped_holed_periodic_cylinder_step() -> String {
    wrap_periodic_step_document(
        "SteppedHoledCyl",
        "Non-Planar Periodic Cylinder With Cutout Hole",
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
#40 = CYLINDRICAL_SURFACE('',#41,10.);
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
#200 = CARTESIAN_POINT('',(10.,0.,0.));
#201 = CARTESIAN_POINT('',(10.,0.,10.));
#202 = CARTESIAN_POINT('',(-10.,0.,10.));
#203 = CARTESIAN_POINT('',(-10.,0.,6.));
#204 = CARTESIAN_POINT('',(10.,0.,6.));
#205 = CARTESIAN_POINT('',(5.,8.660254037844387,2.));
#206 = CARTESIAN_POINT('',(-5.,8.660254037844387,2.));
#207 = CARTESIAN_POINT('',(-5.,8.660254037844387,5.));
#208 = CARTESIAN_POINT('',(5.,8.660254037844387,5.));
#60 = CIRCLE('',#210,10.);
#210 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#61 = CIRCLE('',#211,10.);
#211 = AXIS2_PLACEMENT_3D('',#212,#13,#14);
#212 = CARTESIAN_POINT('',(0.,0.,10.));
#62 = LINE('',#202,#213);
#213 = VECTOR('',#214,1.);
#214 = DIRECTION('',(0.,0.,-1.));
#63 = CIRCLE('',#215,10.);
#215 = AXIS2_PLACEMENT_3D('',#216,#13,#14);
#216 = CARTESIAN_POINT('',(0.,0.,6.));
#64 = LINE('',#204,#217);
#217 = VECTOR('',#13,1.);
#65 = CIRCLE('',#218,10.);
#218 = AXIS2_PLACEMENT_3D('',#219,#13,#14);
#219 = CARTESIAN_POINT('',(0.,0.,2.));
#66 = LINE('',#206,#217);
#67 = CIRCLE('',#220,10.);
#220 = AXIS2_PLACEMENT_3D('',#221,#13,#14);
#221 = CARTESIAN_POINT('',(0.,0.,5.));
#68 = LINE('',#205,#217);
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.T.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#30,.T.);
#84 = PLANE('',#210);",
    )
}

fn verify_extended_periodic_step_variants(world: &mut BddWorld) -> Result<(), StepError> {
    let perf_step = build_perforated_12_hole_planar_step();
    let perf_doc = world
        .driver
        .import_step("perforated_12_hole_plate.step", perf_step.as_bytes())?;
    if !perf_doc.aabb_mm.is_valid() || perf_doc.faces.len() < 2 {
        return Err(StepError::Assertion(
            "12-hole perforated planar STEP did not tessellate cleanly".to_string(),
        ));
    }

    let holed_cyl_step = build_stepped_holed_periodic_cylinder_step();
    let holed_cyl_doc = world
        .driver
        .import_step("stepped_holed_cyl.step", holed_cyl_step.as_bytes())?;
    if !holed_cyl_doc.aabb_mm.is_valid()
        || !holed_cyl_doc
            .faces
            .iter()
            .any(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }) && f.area_mm2 > 200.0)
    {
        return Err(StepError::Assertion(
            "stepped holed periodic cylinder STEP did not unwrap cleanly".to_string(),
        ));
    }

    let helix_step = chip_fixtures::sample_periodic_helical_sweep_step();
    let helix_doc = world
        .driver
        .import_step("periodic_helical_sweep.step", helix_step.as_bytes())?;
    if !helix_doc.aabb_mm.is_valid() || helix_doc.faces.len() < 3 {
        return Err(StepError::Assertion(
            "periodic helical sweep STEP did not trim/tessellate cleanly".to_string(),
        ));
    }
    Ok(())
}

fn extract_loop_and_edge_indices(
    project: &chip_project::ProjectDocument,
) -> (Option<u32>, Option<u32>) {
    let mut lp_idx = None;
    let mut edge_idx = None;
    for setup in &project.setups {
        for op in &setup.operations {
            for sel in &op.selections {
                match sel {
                    GeometrySelectionItem::ClosedLoop { binding, .. } => {
                        lp_idx = Some(binding.last_index);
                    }
                    GeometrySelectionItem::OpenChain { start_edge, .. } => {
                        edge_idx = Some(start_edge.last_index);
                    }
                    _ => {}
                }
            }
        }
    }
    (lp_idx, edge_idx)
}

/// Verifies `doc` contains planar, conical, toroidal, and cylindrical faces with positive surface
/// areas and bounding box matching `[-r_base..r_base] × [-r_base..r_base] × [0..total_h]`.
pub fn verify_periodic_housing_surfaces_and_bounds(
    doc: &CadDocument,
    expected_r_base: f64,
    expected_total_h: f64,
) -> Result<(), StepError> {
    if !doc.aabb_mm.is_valid() {
        return Err(StepError::Assertion(
            "periodic STEP document has invalid bounding box".to_string(),
        ));
    }
    let has_cone = doc
        .faces
        .iter()
        .any(|f| matches!(f.surface, SurfaceKind::Cone { .. }) && f.area_mm2 > 1.0);
    let has_torus = doc
        .faces
        .iter()
        .any(|f| matches!(f.surface, SurfaceKind::Torus { .. }) && f.area_mm2 > 1.0);
    let has_cyl = doc
        .faces
        .iter()
        .any(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }) && f.area_mm2 > 1.0);
    let has_plane = doc
        .faces
        .iter()
        .any(|f| matches!(f.surface, SurfaceKind::Plane { .. }) && f.area_mm2 > 1.0);
    if !(has_cone && has_torus && has_cyl && has_plane) {
        return Err(StepError::Assertion(format!(
            "periodic housing missing expected analytic surfaces (cone={has_cone}, torus={has_torus}, cyl={has_cyl}, plane={has_plane})"
        )));
    }
    let sz = doc.aabb_mm.size();
    let expected_d = 2.0 * expected_r_base;
    if (sz.x - expected_d).abs() > 0.25
        || (sz.y - expected_d).abs() > 0.25
        || (sz.z - expected_total_h).abs() > 0.10
    {
        return Err(StepError::Assertion(format!(
            "periodic housing bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({expected_d:.3}, {expected_d:.3}, {expected_total_h:.3}) mm",
            sz.x, sz.y, sz.z
        )));
    }
    Ok(())
}

fn then_periodic_surfaces_import_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let r_base = world
        .cad_state
        .p44_m4
        .periodic_v2_r_base_mm
        .or_else(|| {
            world
                .cursor
                .model_features
                .as_ref()
                .and_then(|f| f.outer_radius_mm)
        })
        .unwrap_or(24.0);
    let total_h = world
        .cad_state
        .p44_m4
        .periodic_v2_total_h_mm
        .or_else(|| world.cursor.model_features.as_ref().map(|f| f.size_mm.z))
        .unwrap_or(18.0);
    verify_periodic_housing_surfaces_and_bounds(doc, r_base, total_h)
}

fn then_associative_loop_and_edge_rematch_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p44_m4;
    let report = st
        .periodic_reload_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("periodic_reload_report".to_string()))?;
    if report.needs_repick_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 NeedsRepick operations after shifted-loop-edge reload, got {} ({:?})",
            report.needs_repick_count, report.operation_outcomes
        )));
    }
    if report.rebound_dirty_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 rebound operation after shifted-loop-edge reload, got 0".to_string(),
        ));
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let expected_top_z = st.periodic_v2_total_h_mm.unwrap_or(doc.aabb_mm.max.z);

    let (Some(v1_lp), Some(v2_lp)) = (st.periodic_v1_loop_idx, st.periodic_v2_loop_idx) else {
        return Err(StepError::Assertion(
            "missing ClosedLoop binding before/after reload".to_string(),
        ));
    };
    let (Some(v1_ed), Some(v2_ed)) = (st.periodic_v1_edge_idx, st.periodic_v2_edge_idx) else {
        return Err(StepError::Assertion(
            "missing OpenChain edge binding before/after reload".to_string(),
        ));
    };
    if v1_lp == v2_lp {
        return Err(StepError::Assertion(format!(
            "expected reversed Rev 2 shell to permute LoopId (rematch_loop), but LoopId stayed #{v1_lp}"
        )));
    }
    // Verify the rebound loop & edge point to the shifted top Z plane in Rev 2 and operation regenerated cleanly!
    let op = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::MissingState("rebound Deburr3D operation".to_string()))?;
    if !matches!(op.runtime_status, OperationStatus::Clean) {
        return Err(StepError::Assertion(format!(
            "expected rebound Deburr3D op to regenerate cleanly, got {:?}",
            op.runtime_status
        )));
    }
    let rebound_lp = doc
        .brep_loop(chip_cad::LoopId(v2_lp))
        .ok_or_else(|| StepError::Assertion(format!("rebound LoopId #{v2_lp} not in Rev 2 doc")))?;
    if (rebound_lp.signature.centroid_mm.z - expected_top_z).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "rebound loop centroid Z {:.3} mm does not match shifted Rev 2 top Z {:.3} mm",
            rebound_lp.signature.centroid_mm.z, expected_top_z
        )));
    }
    let rebound_edge = doc
        .edge(EdgeId(v2_ed))
        .ok_or_else(|| StepError::Assertion(format!("rebound EdgeId #{v2_ed} not in Rev 2 doc")))?;
    if (rebound_edge.signature.centroid_mm.z - expected_top_z).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "rebound edge #{v2_ed} (was #{v1_ed}) centroid Z {:.3} mm does not match shifted Rev 2 top Z {:.3} mm",
            rebound_edge.signature.centroid_mm.z, expected_top_z
        )));
    }
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .ok_or_else(|| {
            StepError::Assertion("post-reload Deburr3D toolpath missing from cache".to_string())
        })?;
    if tp.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "post-reload Deburr3D toolpath has zero segments".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 5.2: Extended entity measurement & lay-flat/align-edge/non-uniform scaling ──────────

pub(super) fn try_measure_extended_entity_targets(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    let size = world.cad_state.model_transform.as_ref()?.size_mm;
    Some((|| {
        let [lx, ly, lz] = size;
        let bore_x = (lx * 0.42).round().max(12.0);
        let bore_y = (ly * 0.50).round().max(10.0);
        let bore_r = 4.0;
        let step_text = build_parametric_plate_step(
            "bdd_entity_measure.step",
            [lx, ly, lz],
            0.0,
            &[(bore_x, bore_y, bore_r)],
            &[],
            false,
        )?;
        let step_bytes = step_text.into_bytes();
        let doc = world
            .driver
            .import_step("bdd_entity_measure.step", &step_bytes)?;
        world.mark_driver_exercised();

        // Find a straight X-aligned line edge of exact length `lx`
        let edge_id: EdgeId = doc
            .edges
            .iter()
            .find(|e| {
                matches!(e.curve, CurveKind::Line { .. })
                    && (e.length_mm - lx).abs() < 0.05
                    && (e.aabb_mm.max.x - e.aabb_mm.min.x - lx).abs() < 0.05
            })
            .ok_or_else(|| {
                StepError::Execution(format!("no X-aligned straight edge of length {lx:.2} mm"))
            })?
            .id;

        // Find the cylindrical bore face and the X=0 planar side face
        let bore_face_id: FaceId = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
            .ok_or_else(|| StepError::Execution("missing cylindrical bore face".to_string()))?
            .id;
        let x0_plane_face_id: FaceId = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.x.abs() > 0.99 && origin_mm.x.abs() < 0.05
                )
            })
            .ok_or_else(|| StepError::Execution("missing X=0 planar side face".to_string()))?
            .id;

        let mesh_p1 = DVec3::new(0.0, 0.0, lz);
        let mesh_p2 = DVec3::new(lx, ly, lz);
        let expected_mesh_dist = mesh_p1.distance(mesh_p2);

        let ext = world.driver.measure_entity_targets(
            &doc,
            Some(("bdd_entity_measure.step", &step_bytes)),
            edge_id,
            bore_face_id,
            x0_plane_face_id,
            mesh_p1,
            mesh_p2,
        )?;
        world.mark_driver_exercised();

        world.cad_doc = Some(doc);
        world.set_primary_model_bytes("bdd_entity_measure.step", step_bytes);
        let st = &mut world.cad_state.p44_m4;
        st.ext_measure_expected_edge_mm = lx;
        st.ext_measure_expected_bore_to_face_mm = bore_x;
        st.ext_measure_expected_mesh_dist_mm = expected_mesh_dist;
        st.ext_measurements = Some(ext);
        Ok(())
    })())
}

/// Verifies `edge_result` is a `BRepEdge` matching `expected_len_mm` within `tol_mm`.
pub fn verify_edge_length_measurement(
    res: &MeasurementResult,
    expected_len_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match res {
        MeasurementResult::SingleEntity {
            target: MeasureSnapTarget::BRepEdge { length_mm, .. },
            ..
        } => {
            if (*length_mm - expected_len_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "measured edge length {length_mm:.4} mm differs from expected {expected_len_mm:.4} mm (tol {tol_mm} mm)"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected SingleEntity(BRepEdge) measurement, got {other:?}"
        ))),
    }
}

/// Verifies `bore_to_face_result` reports exact distance from cylinder axis to planar face.
pub fn verify_bore_to_face_measurement(
    res: &MeasurementResult,
    expected_dist_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match res {
        MeasurementResult::PointToPlane {
            abs_distance_mm, ..
        } => {
            if (*abs_distance_mm - expected_dist_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "measured bore-to-face distance {abs_distance_mm:.4} mm differs from expected {expected_dist_mm:.4} mm (tol {tol_mm} mm)"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected PointToPlane for bore-to-face measurement, got {other:?}"
        ))),
    }
}

/// Verifies `mesh_hit_result` reports exact 3D distance between snapped mesh hit points.
pub fn verify_mesh_hit_distance_measurement(
    res: &MeasurementResult,
    expected_dist_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match res {
        MeasurementResult::PointToPoint { distance_3d_mm, .. } => {
            if (*distance_3d_mm - expected_dist_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "measured mesh-hit distance {distance_3d_mm:.4} mm differs from expected {expected_dist_mm:.4} mm (tol {tol_mm} mm)"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected PointToPoint for mesh-hit measurement, got {other:?}"
        ))),
    }
}

pub(super) fn then_verify_edge_length(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p44_m4;
    let ext = st
        .ext_measurements
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_measurements".to_string()))?;
    verify_edge_length_measurement(
        &ext.edge_result,
        st.ext_measure_expected_edge_mm,
        CAD_MEASURE_TOL_MM,
    )
}

pub(super) fn then_verify_bore_to_face(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p44_m4;
    let ext = st
        .ext_measurements
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_measurements".to_string()))?;
    verify_bore_to_face_measurement(
        &ext.bore_to_face_result,
        st.ext_measure_expected_bore_to_face_mm,
        CAD_MEASURE_TOL_MM,
    )
}

pub(super) fn then_verify_mesh_hit_distance(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cad_state.p44_m4;
    let ext = st
        .ext_measurements
        .as_ref()
        .ok_or_else(|| StepError::MissingState("ext_measurements".to_string()))?;
    verify_mesh_hit_distance_measurement(
        &ext.mesh_hit_result,
        st.ext_measure_expected_mesh_dist_mm,
        CAD_MEASURE_TOL_MM,
    )
}

fn when_apply_lay_flat_align_edge_non_uniform_scale(world: &mut BddWorld) -> Result<(), StepError> {
    let (model_path, orig_size) = {
        let st = world
            .cad_state
            .model_transform
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?;
        (st.temp_file.path.clone(), st.size_mm)
    };

    // Scale factors (all distinct, strictly non-uniform!)
    let sx = world.rng.f64_step("non_unif_sx", 1.15, 1.35, 0.05);
    let sy = world.rng.f64_step("non_unif_sy", 0.70, 0.90, 0.05);
    let sz = world.rng.f64_step("non_unif_sz", 1.40, 1.70, 0.10);

    // 1. Start with non-uniform local scaling `[sx, sy, sz]`, then
    // 2. Lay the `+X` face normal `(1, 0, 0)` flat onto `-Z` (maps local +X -> world -Z, local +Z -> world +X), then
    // 3. Align the local `+Y` edge (still along world `+Y`) onto world `+X` (rotates -90° around Z:
    //    local +Y -> world +X, local +Z -> world -Y, local +X -> world -Z).
    let base = ModelTransform {
        scale: [sx, sy, sz],
        ..ModelTransform::IDENTITY
    };
    let pivot = DVec3::ZERO;
    let laid = base.laid_flat_normal_to_neg_z(DVec3::X, pivot);
    let aligned = laid
        .aligned_edge_to_axis(DVec3::Y, DVec3::X, pivot)
        .map_err(|e| StepError::Execution(format!("aligned_edge_to_axis failed: {e}")))?;

    // Compute exact expected world bounding box size by transforming the 8 local box corners.
    let [lx, ly, lz] = orig_size;
    let mut expected_aabb = Aabb3::EMPTY;
    for &x in &[0.0, lx] {
        for &y in &[0.0, ly] {
            for &z in &[0.0, lz] {
                let pt = aligned.transform_point(DVec3::new(x, y, z));
                expected_aabb = expected_aabb.union(&Aabb3::new(pt, pt));
            }
        }
    }
    let exp_sz = expected_aabb.size();

    let doc = world
        .driver
        .transform_model(&model_path, &aligned)?
        .map_err(|e| StepError::Execution(format!("transform_model failed: {e}")))?;
    world.mark_driver_exercised();

    world.cad_state.p44_m4.advanced_xf_expected_size_mm = Some([exp_sz.x, exp_sz.y, exp_sz.z]);
    world.cad_state.p44_m4.advanced_xf_doc = Some(doc);
    Ok(())
}

fn then_transformed_orientation_and_non_uniform_bounds_match(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let expected = world
        .cad_state
        .p44_m4
        .advanced_xf_expected_size_mm
        .ok_or_else(|| StepError::MissingState("advanced_xf_expected_size_mm".to_string()))?;
    let doc = world
        .cad_state
        .p44_m4
        .advanced_xf_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advanced_xf_doc".to_string()))?;
    verify_mesh_bounds_size(
        doc,
        expected,
        CAD_BOUND_TOL_MM,
        "lay-flat + align-edge + non-uniform scale model",
    )
}
