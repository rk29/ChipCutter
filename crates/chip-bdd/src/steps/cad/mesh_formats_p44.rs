//! Milestone `p44-m4` CAD & mesh BDD steps covering:
//! - `behavior/cad/mesh_formats_and_errors.feature` (3MF native units, 3MF multi-object
//!   transforms, OBJ quad/n-gon fan triangulation, 3MF oversized archive rejection, binary STL
//!   simulated stock export round-trip)
//! - `behavior/cad/periodic_surfaces_and_entity_measure.feature` (periodic conical/toroidal/filleted
//!   STEP import, associative `rematch_loop` & `rematch_edge` reload, edge/bore-to-face/mesh-hit
//!   entity measurement, and lay-flat + align-edge + non-uniform scaling transforms)

use std::fmt::Write as _;

use chip_cad::{
    CadDocument, CadError, CadMeasureTargetSpec, CurveKind, EdgeId, FaceId, MeasureSnapTarget,
    MeasurementResult, ModelTransform, SurfaceKind,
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
    steps::params::{EntityMeasureMetric, ExtendedMeshAssetKind},
    template::StepArgs,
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
    pub periodic_housing_step_bytes: Vec<u8>,
    pub periodic_housing_expected_r_mm: f64,
    pub periodic_housing_expected_h_mm: f64,
    pub periodic_reload_report: Option<CadReloadReport>,
    pub periodic_v1_loop_idx: Option<u32>,
    pub periodic_v1_edge_idx: Option<u32>,
    pub periodic_v2_loop_idx: Option<u32>,
    pub periodic_v2_edge_idx: Option<u32>,
    pub periodic_v2_total_h_mm: Option<f64>,
    pub periodic_v2_r_base_mm: Option<f64>,

    // Scenario 5.2: Extended entity measurement + lay-flat/align-edge/non-uniform scale
    pub ext_measure_step_bytes: Vec<u8>,
    pub ext_measure_edge_id: Option<EdgeId>,
    pub ext_measure_bore_face_id: Option<FaceId>,
    pub ext_measure_x0_face_id: Option<FaceId>,
    pub ext_measure_mesh_p1: DVec3,
    pub ext_measure_mesh_p2: DVec3,
    pub ext_measure_expected_edge_mm: f64,
    pub ext_measure_expected_bore_to_face_mm: f64,
    pub ext_measure_expected_mesh_dist_mm: f64,
    pub ext_measurements: Option<DriverExtendedMeasurements>,
    pub advanced_xf_expected_size_mm: Option<[f64; 3]>,
    pub advanced_xf_doc: Option<CadDocument>,
}

impl MeshPeriodicP44State {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.oversized_3mf_error.is_some() {
            return None;
        }
        Some(Self {
            inch_3mf_bytes: self.inch_3mf_bytes.clone(),
            inch_3mf_expected_mm: self.inch_3mf_expected_mm,
            cm_3mf_bytes: self.cm_3mf_bytes.clone(),
            cm_3mf_expected_mm: self.cm_3mf_expected_mm,
            multi_3mf_bytes: self.multi_3mf_bytes.clone(),
            multi_3mf_expected_min: self.multi_3mf_expected_min,
            multi_3mf_expected_max: self.multi_3mf_expected_max,
            ngon_obj_bytes: self.ngon_obj_bytes.clone(),
            ngon_obj_expected_size: self.ngon_obj_expected_size,
            imported_inch_3mf: self.imported_inch_3mf.clone(),
            imported_cm_3mf: self.imported_cm_3mf.clone(),
            imported_multi_3mf: self.imported_multi_3mf.clone(),
            imported_ngon_obj: self.imported_ngon_obj.clone(),
            oversized_3mf_bytes: self.oversized_3mf_bytes.clone(),
            oversized_3mf_error: None,
            exported_stock_stl_bytes: self.exported_stock_stl_bytes.clone(),
            exported_stock_expected_aabb: self.exported_stock_expected_aabb,
            reimported_stock_stl_doc: self.reimported_stock_stl_doc.clone(),
            periodic_housing_step_bytes: self.periodic_housing_step_bytes.clone(),
            periodic_housing_expected_r_mm: self.periodic_housing_expected_r_mm,
            periodic_housing_expected_h_mm: self.periodic_housing_expected_h_mm,
            periodic_reload_report: self.periodic_reload_report.clone(),
            periodic_v1_loop_idx: self.periodic_v1_loop_idx,
            periodic_v1_edge_idx: self.periodic_v1_edge_idx,
            periodic_v2_loop_idx: self.periodic_v2_loop_idx,
            periodic_v2_edge_idx: self.periodic_v2_edge_idx,
            periodic_v2_total_h_mm: self.periodic_v2_total_h_mm,
            periodic_v2_r_base_mm: self.periodic_v2_r_base_mm,
            ext_measure_step_bytes: self.ext_measure_step_bytes.clone(),
            ext_measure_edge_id: self.ext_measure_edge_id,
            ext_measure_bore_face_id: self.ext_measure_bore_face_id,
            ext_measure_x0_face_id: self.ext_measure_x0_face_id,
            ext_measure_mesh_p1: self.ext_measure_mesh_p1,
            ext_measure_mesh_p2: self.ext_measure_mesh_p2,
            ext_measure_expected_edge_mm: self.ext_measure_expected_edge_mm,
            ext_measure_expected_bore_to_face_mm: self.ext_measure_expected_bore_to_face_mm,
            ext_measure_expected_mesh_dist_mm: self.ext_measure_expected_mesh_dist_mm,
            ext_measurements: self.ext_measurements.clone(),
            advanced_xf_expected_size_mm: self.advanced_xf_expected_size_mm,
            advanced_xf_doc: self.advanced_xf_doc.clone(),
        })
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── mesh_formats_and_errors.feature ──────────────────────────────────────────────────────
    reg.given_param(
        "a {kind:ExtendedMeshAssetKind} mesh file on disk",
        given_extended_mesh_asset_on_disk,
    );
    reg.then_param(
        "the imported {kind:ExtendedMeshAssetKind} mesh preserves its expected dimensions and placement within geometric tolerance",
        then_imported_extended_mesh_preserves_bounds,
    );
    reg.given(
        "an oversized 3MF archive exceeding the entry limit on disk",
        given_3mf_oversized_archive_on_disk,
    );
    reg.when(
        "I attempt to import the oversized 3MF archive",
        when_attempt_import_oversized_3mf,
    );
    reg.then(
        "importing the invalid 3MF archive fails with archive-size-limit",
        then_rejects_oversized_3mf_archive,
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
    reg.given(
        "a torus-cone-fillet-housing STEP file on disk",
        given_periodic_housing_step_on_disk,
    );
    reg.when(
        "I import the torus-cone-fillet-housing STEP file",
        when_import_periodic_housing_step,
    );
    reg.then(
        "the imported periodic housing contains conical, toroidal, cylindrical, and planar surfaces with matching bounds",
        then_periodic_surfaces_import_verified,
    );
    reg.then(
        "associative CAD reload re-matches the loop and edge selections without losing operation bindings",
        then_associative_loop_and_edge_rematch_clean,
    );
    reg.given(
        "an imported featured STEP block for extended entity measurement",
        given_imported_step_for_extended_entity_measure,
    );
    reg.when_param(
        "I measure the {metric:EntityMeasureMetric} entity target with the measurement tool",
        when_measure_single_entity_target,
    );
    reg.when_template(
        "I apply lay-flat with align-edge and non-uniform scale {sx:VarNum} by {sy:VarNum} by {sz:VarNum} to the model",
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

fn given_extended_mesh_asset_on_disk(
    world: &mut BddWorld,
    kind: ExtendedMeshAssetKind,
) -> Result<(), StepError> {
    match kind {
        ExtendedMeshAssetKind::ThreeMfNativeUnits => {
            let in_x = world.rng.f64_step("tmf_in_x", 1.25, 3.0, 0.25);
            let in_y = world.rng.f64_step("tmf_in_y", 1.0, 2.5, 0.25);
            let in_z = world.rng.f64_step("tmf_in_z", 0.5, 1.5, 0.25);
            let cm_x = world.rng.f64_step("tmf_cm_x", 4.0, 8.0, 0.5);
            let cm_y = world.rng.f64_step("tmf_cm_y", 3.0, 6.0, 0.5);
            let cm_z = world.rng.f64_step("tmf_cm_z", 1.5, 3.5, 0.5);
            let st = &mut world.cad_state.p44_m4;
            st.inch_3mf_bytes = encode_single_unit_3mf([in_x, in_y, in_z], "inch");
            st.inch_3mf_expected_mm = [in_x * MM_PER_INCH, in_y * MM_PER_INCH, in_z * MM_PER_INCH];
            st.cm_3mf_bytes = encode_single_unit_3mf([cm_x, cm_y, cm_z], "centimeter");
            st.cm_3mf_expected_mm = [cm_x * 10.0, cm_y * 10.0, cm_z * 10.0];
            st.imported_inch_3mf = None;
            st.imported_cm_3mf = None;
        }
        ExtendedMeshAssetKind::ThreeMfMultiObject => {
            let base_size = [40.0, 30.0, 10.0];
            let boss_size = [20.0, 18.0, 14.0];
            let tx = world.rng.f64_step("tmf_asm_tx_mm", 25.0, 45.0, 5.0);
            let ty = world.rng.f64_step("tmf_asm_ty_mm", 12.0, 24.0, 4.0);
            let tz = world.rng.f64_step("tmf_asm_tz_mm", 10.0, 16.0, 2.0);
            let st = &mut world.cad_state.p44_m4;
            st.multi_3mf_bytes =
                encode_multi_object_transform_3mf(base_size, boss_size, [tx, ty, tz]);
            st.multi_3mf_expected_min = DVec3::ZERO;
            st.multi_3mf_expected_max = DVec3::new(
                base_size[0].max(tx + boss_size[0]),
                base_size[1].max(ty + boss_size[1]),
                base_size[2].max(tz + boss_size[2]),
            );
            st.imported_multi_3mf = None;
        }
        ExtendedMeshAssetKind::ObjNgonMesh => {
            let obj_x = world.rng.f64_step("obj_ngon_x_mm", 36.0, 64.0, 4.0);
            let obj_y = world.rng.f64_step("obj_ngon_y_mm", 24.0, 48.0, 4.0);
            let obj_z = world.rng.f64_step("obj_ngon_z_mm", 10.0, 22.0, 2.0);
            let st = &mut world.cad_state.p44_m4;
            st.ngon_obj_bytes = encode_pentagon_ngon_obj(obj_x, obj_y, obj_z);
            st.ngon_obj_expected_size = [obj_x, obj_y, obj_z];
            st.imported_ngon_obj = None;
        }
    }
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
    world.mark_driver_exercised();
    world.cad_state.p44_m4.imported_ngon_obj = Some(doc);
    Ok(())
}

/// Verifies `doc.aabb_mm.size()` matches `expected_size` within `tol_mm`.
#[allow(dead_code)]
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

fn inspect_p44_mesh_via_driver(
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

fn verify_p44_report_bounds_size(
    rep: &crate::driver::p54_types::CadModelInspectionReport,
    expected_size: [f64; 3],
    tol_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    let sz = rep.size_mm;
    if (sz[0] - expected_size[0]).abs() > tol_mm
        || (sz[1] - expected_size[1]).abs() > tol_mm
        || (sz[2] - expected_size[2]).abs() > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "{label}: bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm (tol {tol_mm} mm)",
            sz[0], sz[1], sz[2], expected_size[0], expected_size[1], expected_size[2]
        )));
    }
    Ok(())
}

fn then_imported_extended_mesh_preserves_bounds(
    world: &mut BddWorld,
    kind: ExtendedMeshAssetKind,
) -> Result<(), StepError> {
    match kind {
        ExtendedMeshAssetKind::ThreeMfNativeUnits => {
            let inch_bytes = world.cad_state.p44_m4.inch_3mf_bytes.clone();
            let inch_exp = world.cad_state.p44_m4.inch_3mf_expected_mm;
            let inch_doc = world
                .cad_state
                .p44_m4
                .imported_inch_3mf
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_inch_3mf".to_string()))?;
            let inch_rep =
                inspect_p44_mesh_via_driver(world, "native_inch.3mf", &inch_bytes, &inch_doc)?;
            verify_p44_report_bounds_size(&inch_rep, inch_exp, CAD_BOUND_TOL_MM, "3MF inch")?;

            let cm_bytes = world.cad_state.p44_m4.cm_3mf_bytes.clone();
            let cm_exp = world.cad_state.p44_m4.cm_3mf_expected_mm;
            let cm_doc = world
                .cad_state
                .p44_m4
                .imported_cm_3mf
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_cm_3mf".to_string()))?;
            let cm_rep = inspect_p44_mesh_via_driver(world, "native_cm.3mf", &cm_bytes, &cm_doc)?;
            verify_p44_report_bounds_size(&cm_rep, cm_exp, CAD_BOUND_TOL_MM, "3MF cm")
        }
        ExtendedMeshAssetKind::ThreeMfMultiObject => {
            let bytes = world.cad_state.p44_m4.multi_3mf_bytes.clone();
            let exp_min = world.cad_state.p44_m4.multi_3mf_expected_min;
            let exp_max = world.cad_state.p44_m4.multi_3mf_expected_max;
            let multi_doc = world
                .cad_state
                .p44_m4
                .imported_multi_3mf
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_multi_3mf".to_string()))?;
            let rep =
                inspect_p44_mesh_via_driver(world, "multi_object_asm.3mf", &bytes, &multi_doc)?;
            let expected_asm_size = exp_max - exp_min;
            verify_p44_report_bounds_size(
                &rep,
                [
                    expected_asm_size.x,
                    expected_asm_size.y,
                    expected_asm_size.z,
                ],
                CAD_BOUND_TOL_MM,
                "3MF multi-object assembly",
            )?;
            let max_err = (DVec3::from_array(rep.aabb_max_mm) - exp_max).abs();
            if max_err.x > CAD_BOUND_TOL_MM
                || max_err.y > CAD_BOUND_TOL_MM
                || max_err.z > CAD_BOUND_TOL_MM
            {
                return Err(StepError::Assertion(format!(
                    "3MF multi-object assembly max corner {:?} differs from translated target {:?}",
                    rep.aabb_max_mm, exp_max
                )));
            }
            Ok(())
        }
        ExtendedMeshAssetKind::ObjNgonMesh => {
            let bytes = world.cad_state.p44_m4.ngon_obj_bytes.clone();
            let exp_sz = world.cad_state.p44_m4.ngon_obj_expected_size;
            let obj_doc = world
                .cad_state
                .p44_m4
                .imported_ngon_obj
                .clone()
                .ok_or_else(|| StepError::MissingState("imported_ngon_obj".to_string()))?;
            let rep = inspect_p44_mesh_via_driver(world, "pentagon_prism.obj", &bytes, &obj_doc)?;
            verify_p44_report_bounds_size(&rep, exp_sz, CAD_BOUND_TOL_MM, "OBJ n-gon mesh")?;
            let tri_count = rep.mesh_summary.as_ref().map_or(0, |ms| ms.triangle_count);
            if tri_count < 16 {
                return Err(StepError::Assertion(format!(
                    "OBJ n-gon fan triangulation expected >= 16 triangles for pentagonal prism, got {tri_count}"
                )));
            }
            Ok(())
        }
    }
}

// ── Scenario 1.2: Oversized 3MF rejection + binary STL simulated stock export round-trip ─────────

fn given_3mf_oversized_archive_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    world.cad_state.p44_m4.oversized_3mf_bytes = Some(build_oversized_3mf_archive_bytes());
    world.cad_state.p44_m4.oversized_3mf_error = None;
    Ok(())
}

fn when_attempt_import_oversized_3mf(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world
        .cad_state
        .p44_m4
        .oversized_3mf_bytes
        .clone()
        .ok_or_else(|| StepError::MissingState("oversized_3mf_bytes".to_string()))?;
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
        .clone()
        .ok_or_else(|| StepError::MissingState("reimported_stock_stl_doc".to_string()))?;
    let stl_bytes = world
        .cad_state
        .p44_m4
        .exported_stock_stl_bytes
        .clone()
        .ok_or_else(|| StepError::MissingState("exported_stock_stl_bytes".to_string()))?;
    let rep = inspect_p44_mesh_via_driver(world, "exported_stock.stl", &stl_bytes, &doc)?;
    let exp_sz = expected.size();
    // Allow small heightfield discretization tolerance (~0.4 mm) for simulated stock mesh bounds.
    verify_p44_report_bounds_size(
        &rep,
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

    if let Some(m) = project.models.first_mut() {
        m.path = v2_name.to_string();
    }
    world.cad_doc = Some(outcome.cad_doc);
    world.cad_revision += 1;
    world.model_files.clear();
    world.set_primary_model_bytes(v2_name, v2_bytes);
    world.install_project(project);

    let st = &mut world.cad_state.p44_m4;
    st.periodic_reload_report = Some(outcome.report);
    st.periodic_v1_loop_idx = v1_loop_idx;
    st.periodic_v1_edge_idx = v1_edge_idx;
    st.periodic_v2_loop_idx = v2_loop_idx;
    st.periodic_v2_edge_idx = v2_edge_idx;
    st.periodic_v2_total_h_mm = Some(h_cone + r_fillet + h_cyl_v2);
    st.periodic_v2_r_base_mm = Some(r_base);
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
#[allow(dead_code)]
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

fn given_periodic_housing_step_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let r_base = world.rng.f64_step("periodic_r_base_mm", 20.0, 28.0, 2.0);
    let h_cone = world.rng.f64_step("periodic_h_cone_mm", 8.0, 12.0, 1.0);
    let r_fillet = world.rng.f64_step("periodic_r_fillet_mm", 3.0, 4.5, 0.5);
    let h_cyl = world.rng.f64_step("periodic_h_cyl_mm", 6.0, 10.0, 1.0);
    let step = encode_torus_cone_fillet_housing_step(r_base, h_cone, r_fillet, h_cyl, false);
    let st = &mut world.cad_state.p44_m4;
    st.periodic_housing_step_bytes = step.into_bytes();
    st.periodic_housing_expected_r_mm = r_base;
    st.periodic_housing_expected_h_mm = h_cone + r_fillet + h_cyl;
    Ok(())
}

fn when_import_periodic_housing_step(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = world.cad_state.p44_m4.periodic_housing_step_bytes.clone();
    if bytes.is_empty() {
        return Err(StepError::MissingState(
            "periodic_housing_step_bytes".to_string(),
        ));
    }
    let doc = world
        .driver
        .import_step("torus_cone_fillet_housing.step", &bytes)?;
    world.mark_driver_exercised();
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("torus_cone_fillet_housing.step", bytes);
    Ok(())
}

fn then_periodic_surfaces_import_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let (expected_r_base, expected_total_h) = {
        let st = &world.cad_state.p44_m4;
        (
            st.periodic_housing_expected_r_mm,
            st.periodic_housing_expected_h_mm,
        )
    };
    let rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, true, None))?
        .map_err(|e| {
            StepError::Assertion(format!("periodic housing query_cad_inspection failed: {e}"))
        })?;
    let topo = rep.faces_topology.as_ref().ok_or_else(|| {
        StepError::Assertion("periodic housing inspection missing faces_topology".to_string())
    })?;
    let has_cone = topo
        .iter()
        .any(|f| f.surface_kind == "cone" && f.area_mm2 > 1.0);
    let has_torus = topo
        .iter()
        .any(|f| f.surface_kind == "torus" && f.area_mm2 > 1.0);
    let has_cyl = topo
        .iter()
        .any(|f| f.surface_kind == "cylinder" && f.area_mm2 > 1.0);
    let has_plane = topo
        .iter()
        .any(|f| f.surface_kind == "plane" && f.area_mm2 > 1.0);
    world.record_observation(
        "periodic_housing.surface_counts",
        format!(
            "plane={}, cyl={}, cone={}, torus={}",
            rep.planar_face_count,
            rep.cylindrical_face_count,
            rep.conical_face_count,
            rep.toroidal_face_count
        ),
    );
    if !(has_cone && has_torus && has_cyl && has_plane) {
        return Err(StepError::Assertion(format!(
            "periodic housing missing expected analytic surfaces (cone={has_cone}, torus={has_torus}, cyl={has_cyl}, plane={has_plane})"
        )));
    }
    let sz = rep.size_mm;
    let expected_d = 2.0 * expected_r_base;
    if (sz[0] - expected_d).abs() > 0.25
        || (sz[1] - expected_d).abs() > 0.25
        || (sz[2] - expected_total_h).abs() > 0.10
    {
        return Err(StepError::Assertion(format!(
            "periodic housing bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({expected_d:.3}, {expected_d:.3}, {expected_total_h:.3}) mm",
            sz[0], sz[1], sz[2]
        )));
    }
    Ok(())
}

fn then_associative_loop_and_edge_rematch_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let (v1_lp, v2_lp, v1_ed, v2_ed, expected_top_z_opt) = {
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
        (v1_lp, v2_lp, v1_ed, v2_ed, st.periodic_v2_total_h_mm)
    };
    if v1_lp == v2_lp {
        return Err(StepError::Assertion(format!(
            "expected reversed Rev 2 shell to permute LoopId (rematch_loop), but LoopId stayed #{v1_lp}"
        )));
    }
    let cad_rep = world
        .query_with_driver(|drv, env| drv.query_cad_inspection(env, None, false, None))?
        .map_err(|e| StepError::Assertion(format!("Rev 2 query_cad_inspection failed: {e}")))?;
    let expected_top_z = expected_top_z_opt.unwrap_or(cad_rep.aabb_max_mm[2]);
    let edge_meas = world
        .query_with_driver(|drv, env| {
            drv.query_cad_measure(
                env,
                None,
                CadMeasureTargetSpec::Edge { edge_id: v2_ed },
                None,
            )
        })?
        .map_err(|e| {
            StepError::Assertion(format!(
                "rebound EdgeId #{v2_ed} (was #{v1_ed}) query_cad_measure failed: {e}"
            ))
        })?;
    world.record_observation(
        "periodic_reload.rebound_edge_z_mm",
        format!("{:.3}", edge_meas.anchor_a_wcs[2]),
    );
    if (edge_meas.anchor_a_wcs[2] - expected_top_z).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "rebound edge #{v2_ed} (was #{v1_ed}) anchor Z {:.3} mm does not match shifted Rev 2 top Z {expected_top_z:.3} mm",
            edge_meas.anchor_a_wcs[2]
        )));
    }
    let tp_sum = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, 0, Some(0)))?
        .map_err(|e| {
            StepError::Assertion(format!("post-reload Deburr3D toolpath summary failed: {e}"))
        })?;
    let seg_count = tp_sum.operations.first().map_or(0, |o| o.segment_count);
    world.record_observation("periodic_reload.deburr_segments", seg_count.to_string());
    if seg_count == 0 {
        return Err(StepError::Assertion(
            "post-reload Deburr3D toolpath has zero segments".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 5.2: Extended entity measurement & lay-flat/align-edge/non-uniform scaling ──────────

fn given_imported_step_for_extended_entity_measure(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("entity_meas_lx_mm", 44.0, 80.0, 2.0);
    let ly = world.rng.f64_step("entity_meas_ly_mm", 32.0, 60.0, 2.0);
    let lz = world.rng.f64_step("entity_meas_lz_mm", 12.0, 24.0, 1.0);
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
    let doc = crate::steps::common::load_step_doc("bdd_entity_measure.step", &step_bytes)?;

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

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_entity_measure.step", step_bytes.clone());
    let st = &mut world.cad_state.p44_m4;
    st.ext_measure_step_bytes = step_bytes;
    st.ext_measure_edge_id = Some(edge_id);
    st.ext_measure_bore_face_id = Some(bore_face_id);
    st.ext_measure_x0_face_id = Some(x0_plane_face_id);
    st.ext_measure_mesh_p1 = mesh_p1;
    st.ext_measure_mesh_p2 = mesh_p2;
    st.ext_measure_expected_edge_mm = lx;
    st.ext_measure_expected_bore_to_face_mm = bore_x;
    st.ext_measure_expected_mesh_dist_mm = expected_mesh_dist;
    st.ext_measurements = None;
    Ok(())
}

fn when_measure_single_entity_target(
    world: &mut BddWorld,
    metric: EntityMeasureMetric,
) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let st = &world.cad_state.p44_m4;
    let edge_id = st
        .ext_measure_edge_id
        .ok_or_else(|| StepError::MissingState("ext_measure_edge_id".to_string()))?;
    let bore_face_id = st
        .ext_measure_bore_face_id
        .ok_or_else(|| StepError::MissingState("ext_measure_bore_face_id".to_string()))?;
    let x0_plane_face_id = st
        .ext_measure_x0_face_id
        .ok_or_else(|| StepError::MissingState("ext_measure_x0_face_id".to_string()))?;
    let p1 = st.ext_measure_mesh_p1;
    let p2 = st.ext_measure_mesh_p2;
    let step_bytes = st.ext_measure_step_bytes.clone();

    let ext = world.driver.measure_entity_targets(
        &doc,
        Some(("bdd_entity_measure.step", &step_bytes)),
        edge_id,
        bore_face_id,
        x0_plane_face_id,
        p1,
        p2,
    )?;
    world.mark_driver_exercised();
    world.record_observation("entity_measure_metric", format!("{metric:?}"));
    world.cad_state.p44_m4.ext_measurements = Some(ext);
    Ok(())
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

fn when_apply_lay_flat_align_edge_non_uniform_scale(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let (model_path, orig_size) = {
        let st = world
            .cad_state
            .model_transform
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?;
        (st.temp_file.path.clone(), st.size_mm)
    };

    let sx = args.var_num("sx")?;
    let sy = args.var_num("sy")?;
    let sz = args.var_num("sz")?;
    world.record_observation("non_uniform_scale", format!("[{sx:.3}, {sy:.3}, {sz:.3}]"));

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

/// Serializes a transformed [`CadDocument`]'s tessellated render triangles into binary STL bytes
/// preserving exact vertex coordinates and outward triangle winding so stateless CLI/MCP drivers
/// inspect the exact transformed geometry without double-applying `ModelEntry.transform` on GUI.
pub(super) fn cad_doc_to_binary_stl_bytes(doc: &CadDocument) -> Vec<u8> {
    let tris = &doc.render_mesh.pick_triangles;
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut hdr = [0u8; 80];
    let tag = b"ChipCutter transformed CAD snapshot";
    hdr[..tag.len()].copy_from_slice(tag);
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for tri in tris {
        let n = (tri.v1_mm - tri.v0_mm)
            .cross(tri.v2_mm - tri.v0_mm)
            .normalize_or_zero();
        for v in [n, tri.v0_mm, tri.v1_mm, tri.v2_mm] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn then_transformed_orientation_and_non_uniform_bounds_match(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (expected, doc) = {
        let expected = world
            .cad_state
            .p44_m4
            .advanced_xf_expected_size_mm
            .ok_or_else(|| StepError::MissingState("advanced_xf_expected_size_mm".to_string()))?;
        let doc = world
            .cad_state
            .p44_m4
            .advanced_xf_doc
            .clone()
            .ok_or_else(|| StepError::MissingState("advanced_xf_doc".to_string()))?;
        (expected, doc)
    };
    let stl_bytes = cad_doc_to_binary_stl_bytes(&doc);
    let files = std::collections::BTreeMap::new();
    let env = crate::driver::p54_types::P54QueryEnv {
        project: None,
        cad_doc: Some(&doc),
        primary_model_bytes: Some(("transformed_part.stl", &stl_bytes)),
        model_files: &files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep = world
        .driver
        .query_cad_inspection(&env, None, true, None)?
        .map_err(|e| {
            StepError::Assertion(format!(
                "transformed model query_cad_inspection failed: {e}"
            ))
        })?;
    world.mark_driver_exercised();
    world.record_observation(
        "transformed_model.size_mm",
        format!(
            "{:.3} x {:.3} x {:.3}",
            rep.size_mm[0], rep.size_mm[1], rep.size_mm[2]
        ),
    );
    if !rep.all_face_normals_outward
        || rep
            .mesh_summary
            .as_ref()
            .is_some_and(|ms| ms.signed_volume_mm3 <= 1.0)
    {
        return Err(StepError::Assertion(
            "transformed model reported inverted face normals or non-positive signed volume"
                .to_string(),
        ));
    }
    verify_p44_report_bounds_size(
        &rep,
        expected,
        CAD_BOUND_TOL_MM,
        "lay-flat + align-edge + non-uniform scale model",
    )
}
