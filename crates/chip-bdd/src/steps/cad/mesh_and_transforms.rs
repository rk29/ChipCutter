//! Mesh import, non-destructive model transforms, coaxial hole grouping, and geometry measurement
//! BDD steps (`behavior/cad/*.feature`).

use std::{fmt::Write as _, fs, path::Path};

use chip_cad::{
    CadDocument, CadError, FaceId, MeasureSnapTarget, MeasurementResult, MeshUnitKind,
    ModelTransform, SurfaceKind, TopologyGraph, encode_binary_stl, group_coaxial_holes,
};
#[cfg(test)]
use chip_cam::OperationKind;
use chip_cam::{Operation, OperationStatus};
use chip_math::{Aabb3, DVec2, DVec3, MM_PER_INCH};
use chip_project::{CadReloadReport, OperationReloadOutcome, compute_sha256_hex};
#[cfg(test)]
use chip_tools::ToolId;

use super::state::{
    CAD_BOUND_TOL_MM, CAD_MEASURE_TOL_MM, CadMeasureScenarioState, MeshImportScenarioState,
    ModelTransformScenarioState, OperationParamSnapshot, StepErrorScenarioState, TempDiskFile,
};
use crate::{
    builders::geometry::{box_triangles, build_parametric_plate_step, build_stored_zip_bytes},
    registry::{StepError, StepRegistry},
    steps::params::{
        CadMeasurementMetric, FileLoadAction, InvalidAssetFault, InvalidAssetFixture,
        InvalidAssetTarget,
    },
    template::StepArgs,
    world::BddWorld,
};

#[derive(Debug, Clone, Copy)]
enum StepErrorKindChoice {
    MalformedSyntax,
    GeometryLessHeaderOnly,
}

#[derive(Debug, Clone, Copy)]
enum MeshFormatChoice {
    StlBinary,
    StlAscii,
    Obj,
    ThreeMf,
}

#[derive(Debug, Clone, Copy)]
enum BadMeshChoice {
    PathTraversal3mf,
    CorruptZip3mf,
    MalformedStl,
    EmptyObj,
}

#[derive(Debug, Clone, Copy)]
enum TransformSourceKind {
    Step,
    StlBinary,
}

/// Registers all extended Domain 1 CAD/mesh/transform/measurement BDD steps.
pub fn register(reg: &mut StepRegistry) {
    // Missing feature reload parameter preservation
    reg.then(
        "the hole operation preserves its configured tool, preset, and machining parameters",
        then_hole_op_preserves_machining_parameters,
    );

    // Unified invalid/malformed/path-traversal file & archive rejection
    reg.given_param(
        "{fixture:InvalidAssetFixture} on disk",
        given_invalid_asset_fixture_on_disk,
    );
    reg.when_template(
        "I attempt to {action:FileLoadAction} the invalid {target:InvalidAssetTarget}",
        when_attempt_load_invalid_asset,
    );
    reg.then_template(
        "attempting to {action:FileLoadAction} rejects the {fault:InvalidAssetFault} with a clear error",
        then_attempt_load_rejects_fault,
    );

    // Mesh import precondition
    reg.given(
        "a triangle mesh file with generated box dimensions in inches",
        given_triangle_mesh_box_in_inches,
    );

    // Non-destructive model transform & scale validation
    reg.given(
        "a CAD model file saved on disk with generated dimensions",
        given_cad_model_file_on_disk,
    );
    reg.when(
        "I load the model with a non-destructive orientation, uniform scale, and placement transform",
        when_load_model_with_transform,
    );
    reg.then(
        "the source CAD file on disk remains byte-for-byte unchanged",
        then_source_cad_file_unchanged_on_disk,
    );
    reg.when(
        "I attempt to apply a non-positive model scale factor",
        when_attempt_non_positive_scale,
    );

    // CAD bore, spacing, parallel gap, & dihedral measurement
    reg.given(
        "an imported STEP model containing parallel cylindrical bores with generated diameters and spacing",
        given_imported_step_with_parallel_bores,
    );
    reg.when(
        "I measure the target CAD geometry with the measurement tool",
        when_measure_target_cad_geometry,
    );
    reg.then_param(
        "the measurement tool reports the exact generated {metric:CadMeasurementMetric} within tolerance",
        then_measurement_tool_reports_metric,
    );
}

fn given_invalid_asset_fixture_on_disk(
    world: &mut BddWorld,
    fixture: InvalidAssetFixture,
) -> Result<(), StepError> {
    match fixture {
        InvalidAssetFixture::EmptyStepFile => given_empty_step_file_on_disk(world),
        InvalidAssetFixture::MalformedStepFile => {
            given_malformed_or_geometry_less_step_file_on_disk(world)
        }
        InvalidAssetFixture::InvalidMeshArchive => {
            given_malformed_or_path_traversal_mesh_archive(world)
        }
        InvalidAssetFixture::MalformedVectorFile => {
            crate::steps::sketches::given_malformed_dxf_or_svg_file(world)
        }
        InvalidAssetFixture::InvalidFusionArchives => {
            crate::steps::cam_2d::given_invalid_and_traversal_fusion_archives(world)
        }
        InvalidAssetFixture::InvalidProjectFiles => {
            crate::steps::project::given_corrupted_and_future_project_files(world)
        }
        InvalidAssetFixture::InvalidChipzBundles => {
            crate::steps::project::given_corrupted_and_path_traversal_chipz_bundles(world)
        }
        InvalidAssetFixture::GCodeOversizedFile => {
            crate::steps::simulation::backplot_extended::given_gcode_oversized_file_on_disk(world)
        }
        InvalidAssetFixture::ThreeMfOversizedArchive => {
            super::mesh_formats_p44::given_3mf_oversized_archive_on_disk(world)
        }
        InvalidAssetFixture::CorruptFontFile => {
            crate::steps::sketches_p44::given_corrupt_font_file_on_disk(world)
        }
        InvalidAssetFixture::ChipzSecurityMatrix => {
            crate::steps::project_p44::given_chipz_security_matrix_on_disk(world)
        }
    }
}

fn when_attempt_load_invalid_asset(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: FileLoadAction = args.param("action")?;
    let target: InvalidAssetTarget = args.param("target")?;
    match (action, target) {
        (FileLoadAction::Import, InvalidAssetTarget::File) => {
            when_attempt_import_invalid_file(world)
        }
        (FileLoadAction::Open, InvalidAssetTarget::File) => {
            crate::steps::simulation::backplot_extended::when_attempt_open_invalid_gcode_file(world)
        }
        (FileLoadAction::Open, InvalidAssetTarget::ProjectFiles) => {
            crate::steps::project::when_attempt_open_invalid_project_files(world)
        }
        (FileLoadAction::Unpack, InvalidAssetTarget::ChipzBundles) => {
            crate::steps::project::when_attempt_unpack_invalid_chipz_bundles(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported invalid asset load pair: {other:?}"
        ))),
    }
}

fn then_attempt_load_rejects_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: FileLoadAction = args.param("action")?;
    let fault: InvalidAssetFault = args.param("fault")?;
    match (action, fault) {
        (FileLoadAction::Import, InvalidAssetFault::InvalidFile) => {
            crate::steps::cam_2d::then_importing_invalid_file_fails(world)
        }
        (FileLoadAction::Import, InvalidAssetFault::MalformedFusionArchive) => {
            crate::steps::cam_2d::then_fusion_malformed_fails(world)
        }
        (FileLoadAction::Import, InvalidAssetFault::PathTraversalFusionArchive) => {
            crate::steps::cam_2d::then_fusion_traversal_rejected(world)
        }
        (FileLoadAction::Open, InvalidAssetFault::CorruptedProjectFile) => {
            crate::steps::project::then_corrupted_project_fails_with_parse_error(world)
        }
        (FileLoadAction::Open, InvalidAssetFault::UnsupportedFutureProjectVersion) => {
            crate::steps::project::then_future_project_fails_with_unsupported_version_error(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::CorruptedChipzBundle) => {
            crate::steps::project::then_corrupted_bundle_fails_with_archive_error(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::PathTraversalChipzBundle) => {
            crate::steps::project::then_traversal_bundle_rejected_without_escape(world)
        }
        (FileLoadAction::Open, InvalidAssetFault::GCodeOversizedFile) => {
            crate::steps::simulation::backplot_extended::then_rejects_gcode_oversized_file(world)
        }
        (FileLoadAction::Import, InvalidAssetFault::ThreeMfOversizedArchive) => {
            super::mesh_formats_p44::then_rejects_oversized_3mf_archive(world)
        }
        (FileLoadAction::Import, InvalidAssetFault::CorruptFontFile) => {
            crate::steps::sketches_p44::then_rejects_corrupt_font_file(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::ChipzOversizedArchive) => {
            crate::steps::project_p44::then_rejects_chipz_oversized(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::ChipzExternalAsset) => {
            crate::steps::project_p44::then_rejects_chipz_external_asset(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::ChipzMissingManifest) => {
            crate::steps::project_p44::then_rejects_chipz_missing_manifest(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::ChipzMissingModel) => {
            crate::steps::project_p44::then_rejects_chipz_missing_model(world)
        }
        (FileLoadAction::Unpack, InvalidAssetFault::ChipzChecksumMismatch) => {
            crate::steps::project_p44::then_rejects_chipz_checksum_mismatch(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported invalid asset fault pair: {other:?}"
        ))),
    }
}

fn then_measurement_tool_reports_metric(
    world: &mut BddWorld,
    metric: CadMeasurementMetric,
) -> Result<(), StepError> {
    match metric {
        CadMeasurementMetric::BoreDiameter => then_reported_bore_diameter_matches(world),
        CadMeasurementMetric::BoreCenterSpacing => then_reported_center_spacing_matches(world),
        CadMeasurementMetric::ParallelFaceGap => {
            super::units_measure::then_verify_parallel_planar_gap(world)
        }
        CadMeasurementMetric::DihedralAngle => {
            super::units_measure::then_verify_angled_planar_dihedral(world)
        }
        CadMeasurementMetric::EdgeLength => super::mesh_formats_p44::then_verify_edge_length(world),
        CadMeasurementMetric::BoreToFace => {
            super::mesh_formats_p44::then_verify_bore_to_face(world)
        }
        CadMeasurementMetric::MeshHitDistance => {
            super::mesh_formats_p44::then_verify_mesh_hit_distance(world)
        }
    }
}

// ── 1. Associative CAD reload with missing feature ───────────────────────────────────────────────

pub(super) fn when_reload_revised_step_with_removed_bore(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .reload_rebind
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_rebind".to_string()))?
        .clone();

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let snapshot = project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == st.op_id))
        .map(OperationParamSnapshot::from_operation)
        .ok_or_else(|| StepError::MissingState(format!("operation '{}'", st.op_id)))?;
    world.cad_state.missing_feature_snapshot = Some(snapshot);

    // Build Rev 2 plate containing ONLY the secondary mounting holes (target bore removed).
    let step_v2 = build_parametric_plate_step(
        "bdd_reload_missing_v2.step",
        [
            st.plate_length_x_mm,
            st.plate_width_y_mm,
            st.plate_height_z_mm,
        ],
        0.0,
        &st.other_holes_xyr,
        &[],
        true,
    )?;

    let (v1_name, v1_bytes) = world
        .primary_model_bytes
        .clone()
        .unwrap_or_else(|| ("bdd_reload_v1.step".to_string(), Vec::new()));

    let outcome = world.driver.reload_step(
        &mut project,
        &v1_name,
        &v1_bytes,
        "bdd_reload_missing_v2.step",
        step_v2.as_bytes(),
        true,
    )?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.cad_doc = Some(outcome.cad_doc);
    world.set_primary_model_bytes("bdd_reload_missing_v2.step", step_v2.into_bytes());
    world.cad_revision = world.cad_revision.saturating_add(1);
    if let Some(slot) = world.reload_rebind.as_mut() {
        slot.reload_report = Some(outcome.report);
    }
    Ok(())
}

/// Verifies that `op` and `report` flag the operation as `NeedsRepick` with a non-empty reason.
pub fn verify_operation_needs_reselection(
    op: &Operation,
    report: &CadReloadReport,
) -> Result<(), StepError> {
    if report.needs_repick_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected reload report needs_repick_count >= 1, got 0 ({:?})",
            report.operation_outcomes
        )));
    }
    let has_repick_outcome = report.operation_outcomes.iter().any(|o| {
        matches!(
            o,
            OperationReloadOutcome::NeedsRepick { op_id, reason, .. }
            if op_id == &op.id && !reason.trim().is_empty()
        )
    });
    if !has_repick_outcome {
        return Err(StepError::Assertion(format!(
            "reload report missing NeedsRepick outcome with reason for '{}': {:?}",
            op.id, report.operation_outcomes
        )));
    }
    match &op.runtime_status {
        OperationStatus::NeedsRepick { message } if !message.trim().is_empty() => Ok(()),
        other => Err(StepError::Assertion(format!(
            "expected operation '{}' runtime_status == NeedsRepick with message, got {other:?}",
            op.id
        ))),
    }
}

/// Verifies that `op` preserved its tool, preset, feed overrides, heights, passes, linking, and strategy.
pub fn verify_operation_parameters_preserved(
    op: &Operation,
    snap: &OperationParamSnapshot,
) -> Result<(), StepError> {
    if op.kind != snap.kind {
        return Err(StepError::Assertion(format!(
            "operation kind changed from {:?} to {:?}",
            snap.kind, op.kind
        )));
    }
    if op.tool_id != snap.tool_id {
        return Err(StepError::Assertion(format!(
            "operation tool_id changed from {:?} to {:?}",
            snap.tool_id, op.tool_id
        )));
    }
    if op.preset_id != snap.preset_id {
        return Err(StepError::Assertion(format!(
            "operation preset_id changed from {:?} to {:?}",
            snap.preset_id, op.preset_id
        )));
    }
    if op.feed_overrides != snap.feed_overrides
        || op.heights != snap.heights
        || op.passes != snap.passes
        || op.linking != snap.linking
        || op.strategy != snap.strategy
    {
        return Err(StepError::Assertion(format!(
            "operation '{}' machining parameters were modified during missing-feature reload",
            op.id
        )));
    }
    Ok(())
}

pub(super) fn then_hole_op_flagged_needs_reselection(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let st = world
        .reload_rebind
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_rebind".to_string()))?;
    let report = st
        .reload_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reload_report".to_string()))?;
    let op = project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == st.op_id))
        .ok_or_else(|| StepError::MissingState(format!("operation '{}'", st.op_id)))?;
    verify_operation_needs_reselection(op, report)
}

fn then_hole_op_preserves_machining_parameters(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let snap = world
        .cad_state
        .missing_feature_snapshot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing_feature_snapshot".to_string()))?;
    let op = project
        .setups
        .first()
        .and_then(|s| s.operations.iter().find(|o| o.id == snap.op_id))
        .ok_or_else(|| StepError::MissingState(format!("operation '{}'", snap.op_id)))?;
    verify_operation_parameters_preserved(op, snap)
}

// ── 2. STEP import errors ────────────────────────────────────────────────────────────────────────

fn given_empty_step_file_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let temp_file = TempDiskFile::create("empty_step", "step", b"")?;
    world.rng.record_param("step_error_case", "empty_file");
    world.cad_state.step_error = Some(StepErrorScenarioState {
        temp_file,
        import_error: None,
    });
    world.cam_2d.expected_import_error = Some(then_cad_import_fails_empty_file);
    Ok(())
}

fn given_malformed_or_geometry_less_step_file_on_disk(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let choice = world
        .rng
        .pick(
            "step_error_variant",
            &[
                StepErrorKindChoice::MalformedSyntax,
                StepErrorKindChoice::GeometryLessHeaderOnly,
            ],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick STEP error variant".to_string()))?;

    let payload: &[u8] = match choice {
        StepErrorKindChoice::MalformedSyntax => {
            b"ISO-10303-21;\nHEADER;\nTHIS IS NOT VALID STEP SYNTAX ###@@@\n"
        }
        StepErrorKindChoice::GeometryLessHeaderOnly => {
            b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('empty'),'2;1');\nFILE_NAME('empty.step','2026-11-30T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"
        }
    };

    let temp_file = TempDiskFile::create("bad_step", "step", payload)?;
    world.cad_state.step_error = Some(StepErrorScenarioState {
        temp_file,
        import_error: None,
    });
    world.cam_2d.expected_import_error = Some(then_cad_import_fails_malformed_or_no_geometry);
    Ok(())
}

fn when_attempt_import_invalid_file(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cad_state.step_error.is_some() {
        return when_attempt_import_step_file(world);
    }
    if world.cad_state.mesh_import.is_some() {
        return when_attempt_import_mesh_archive(world);
    }
    if let Some(res) = super::mesh_formats_p44::try_attempt_import_oversized_3mf(world) {
        return res;
    }
    if let Some(res) = crate::steps::sketches_p44::try_attempt_import_corrupt_font(world) {
        return res;
    }
    if let Some(res) = crate::steps::sketches::try_attempt_import_malformed_vector(world) {
        return res;
    }
    if let Some(res) = crate::steps::cam_2d::try_attempt_import_invalid_fusion(world) {
        return res;
    }
    Err(StepError::MissingState(
        "invalid file import scenario state".to_string(),
    ))
}

fn when_measure_target_cad_geometry(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cad_state.measurement.is_some() {
        when_measure_single_bore(world)?;
        when_measure_pair_of_parallel_bores(world)?;
        return Ok(());
    }
    if world.cad_state.parallel_faces.is_some() {
        return super::units_measure::when_measure_parallel_planar_faces(world);
    }
    if world.cad_state.angled_faces.is_some() {
        return super::units_measure::when_measure_angled_planar_faces(world);
    }
    if let Some(res) = super::mesh_formats_p44::try_measure_extended_entity_targets(world) {
        return res;
    }
    Err(StepError::MissingState(
        "CAD geometry measurement scenario state".to_string(),
    ))
}

fn when_attempt_import_step_file(world: &mut BddWorld) -> Result<(), StepError> {
    let path = world
        .cad_state
        .step_error
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.step_error".to_string()))?
        .temp_file
        .path
        .clone();

    let res = world.driver.attempt_import_step_file(&path)?;
    world.mark_driver_exercised();
    if let Some(st) = world.cad_state.step_error.as_mut() {
        match res {
            Ok(doc) => {
                world.cad_doc = Some(doc);
                st.import_error = None;
            }
            Err(err) => {
                st.import_error = Some(err);
            }
        }
    }
    Ok(())
}

fn then_cad_import_fails_empty_file(world: &mut BddWorld) -> Result<(), StepError> {
    let err = world
        .cad_state
        .step_error
        .as_ref()
        .and_then(|s| s.import_error.as_ref())
        .ok_or_else(|| {
            StepError::Assertion("expected empty STEP import to fail, but it succeeded".to_string())
        })?;

    if !matches!(err, CadError::EmptyInput) {
        return Err(StepError::Assertion(format!(
            "expected CadError::EmptyInput for empty STEP file, got {err:?}"
        )));
    }
    let msg = err.to_string();
    if msg.trim().is_empty() || !msg.to_ascii_lowercase().contains("empty") {
        return Err(StepError::Assertion(format!(
            "empty STEP error message is not clear: '{msg}'"
        )));
    }
    Ok(())
}

fn then_cad_import_fails_malformed_or_no_geometry(world: &mut BddWorld) -> Result<(), StepError> {
    let err = world
        .cad_state
        .step_error
        .as_ref()
        .and_then(|s| s.import_error.as_ref())
        .ok_or_else(|| {
            StepError::Assertion(
                "expected malformed/geometry-less STEP import to fail, but it succeeded"
                    .to_string(),
            )
        })?;

    if !matches!(err, CadError::StepParse(_) | CadError::NoGeometry) {
        return Err(StepError::Assertion(format!(
            "expected CadError::StepParse or CadError::NoGeometry, got {err:?}"
        )));
    }
    if err.to_string().trim().is_empty() {
        return Err(StepError::Assertion(
            "STEP load error returned an empty diagnostic message".to_string(),
        ));
    }
    Ok(())
}

// ── 3. Triangle mesh import, unit overrides, and archive safety ──────────────────────────────────

fn encode_ascii_stl(name: &str, tris: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = format!("solid {name}\n");
    for tri in tris {
        let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
        let _ = writeln!(out, "  facet normal {:.6} {:.6} {:.6}", n.x, n.y, n.z);
        out.push_str("    outer loop\n");
        for v in tri {
            let _ = writeln!(out, "      vertex {:.6} {:.6} {:.6}", v.x, v.y, v.z);
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    let _ = writeln!(out, "endsolid {name}");
    out.into_bytes()
}

fn encode_box_obj(size: [f64; 3]) -> Vec<u8> {
    let [sx, sy, sz] = size;
    let out = format!(
        "o bdd_box\n\
         v 0 0 0\n\
         v {sx:.6} 0 0\n\
         v {sx:.6} {sy:.6} 0\n\
         v 0 {sy:.6} 0\n\
         v 0 0 {sz:.6}\n\
         v {sx:.6} 0 {sz:.6}\n\
         v {sx:.6} {sy:.6} {sz:.6}\n\
         v 0 {sy:.6} {sz:.6}\n\
         f 1 4 3 2\n\
         f 5 6 7 8\n\
         f 1 2 6 5\n\
         f 4 8 7 3\n\
         f 1 5 8 4\n\
         f 2 3 7 6\n"
    );
    out.into_bytes()
}

fn encode_box_3mf(size: [f64; 3], declared_unit: &str) -> Vec<u8> {
    let [sx, sy, sz] = size;
    let model_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="{declared_unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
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
  <build>
    <item objectid="1"/>
  </build>
</model>"#
    );
    build_stored_zip_bytes(&[("3D/3dmodel.model", model_xml.as_bytes())])
}

fn given_triangle_mesh_box_in_inches(world: &mut BddWorld) -> Result<(), StepError> {
    let format = world
        .rng
        .pick(
            "mesh_format",
            &[
                MeshFormatChoice::StlBinary,
                MeshFormatChoice::StlAscii,
                MeshFormatChoice::Obj,
                MeshFormatChoice::ThreeMf,
            ],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick mesh format".to_string()))?;

    let wx = world.rng.f64_step("mesh_width_in", 1.0, 5.0, 0.25);
    let dy = world.rng.f64_step("mesh_depth_in", 1.0, 4.0, 0.25);
    let hz = world.rng.f64_step("mesh_height_in", 0.25, 2.0, 0.25);
    let size = [wx, dy, hz];

    let (file_name, raw_bytes) = match format {
        MeshFormatChoice::StlBinary => (
            "bdd_inch_box.stl".to_string(),
            encode_binary_stl("bdd_inch_box", &box_triangles(size)),
        ),
        MeshFormatChoice::StlAscii => (
            "bdd_inch_box_ascii.stl".to_string(),
            encode_ascii_stl("bdd_inch_box", &box_triangles(size)),
        ),
        MeshFormatChoice::Obj => ("bdd_inch_box.obj".to_string(), encode_box_obj(size)),
        MeshFormatChoice::ThreeMf => (
            "bdd_inch_box.3mf".to_string(),
            // Deliberately declare millimeter inside 3MF to prove explicit inch unit override wins!
            encode_box_3mf(size, "millimeter"),
        ),
    };

    world.cad_state.mesh_import = Some(MeshImportScenarioState {
        file_name,
        raw_bytes,
        size_inches: size,
        import_error: None,
    });
    world.cam_2d.expected_model_bounds_check = Some(then_mesh_bounds_match_converted_mm);
    Ok(())
}

pub(super) fn when_import_triangle_mesh_inch_override(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (file_name, bytes) = {
        let st = world
            .cad_state
            .mesh_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_state.mesh_import".to_string()))?;
        (st.file_name.clone(), st.raw_bytes.clone())
    };
    let doc = world
        .driver
        .import_mesh(&file_name, &bytes, Some(MeshUnitKind::Inch))?
        .map_err(|e| StepError::Execution(format!("triangle mesh import failed: {e}")))?;
    world.mark_driver_exercised();
    world.cad_doc = Some(doc);
    Ok(())
}

/// Verifies that `doc.aabb_mm` matches `[0..expected_size_mm]` within `tol_mm` and applied unit is Inch.
pub fn verify_mesh_inch_conversion_bounds(
    doc: &CadDocument,
    expected_size_mm: DVec3,
    tol_mm: f64,
) -> Result<(), StepError> {
    let mesh = doc.meshes.first().ok_or_else(|| {
        StepError::Assertion("imported CadDocument contains no triangle mesh body".to_string())
    })?;
    if mesh.applied_unit != MeshUnitKind::Inch {
        return Err(StepError::Assertion(format!(
            "expected applied_unit == Inch, got {:?}",
            mesh.applied_unit
        )));
    }
    if !doc.aabb_mm.is_valid() {
        return Err(StepError::Assertion(
            "imported triangle mesh has invalid bounding box".to_string(),
        ));
    }
    let sz = doc.aabb_mm.size();
    let min_err = doc.aabb_mm.min.length();
    let size_err = (sz - expected_size_mm).abs();
    if min_err > tol_mm || size_err.x > tol_mm || size_err.y > tol_mm || size_err.z > tol_mm {
        return Err(StepError::Assertion(format!(
            "imported mesh bounds min={:?} size={:?} mm differ from expected [0,0,0] size={:?} mm (tol={tol_mm})",
            doc.aabb_mm.min, sz, expected_size_mm
        )));
    }
    Ok(())
}

fn then_mesh_bounds_match_converted_mm(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let st = world
        .cad_state
        .mesh_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.mesh_import".to_string()))?;
    let expected = DVec3::new(
        st.size_inches[0] * MM_PER_INCH,
        st.size_inches[1] * MM_PER_INCH,
        st.size_inches[2] * MM_PER_INCH,
    );
    verify_mesh_inch_conversion_bounds(doc, expected, CAD_BOUND_TOL_MM)
}

fn given_malformed_or_path_traversal_mesh_archive(world: &mut BddWorld) -> Result<(), StepError> {
    let choice = world
        .rng
        .pick(
            "bad_mesh_variant",
            &[
                BadMeshChoice::PathTraversal3mf,
                BadMeshChoice::CorruptZip3mf,
                BadMeshChoice::MalformedStl,
                BadMeshChoice::EmptyObj,
            ],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick malformed mesh variant".to_string()))?;

    let (file_name, raw_bytes) = match choice {
        BadMeshChoice::PathTraversal3mf => (
            "unsafe_traversal.3mf".to_string(),
            build_stored_zip_bytes(&[("../escape.model", b"<model/>")]),
        ),
        BadMeshChoice::CorruptZip3mf => (
            "corrupt_archive.3mf".to_string(),
            b"NOT_A_VALID_ZIP_CONTAINER_BYTES".to_vec(),
        ),
        BadMeshChoice::MalformedStl => (
            "truncated_binary.stl".to_string(),
            // 80-byte header claiming 500 triangles with zero triangle records following!
            {
                let mut buf = vec![0_u8; 84];
                buf[80..84].copy_from_slice(&500_u32.to_le_bytes());
                buf
            },
        ),
        BadMeshChoice::EmptyObj => (
            "empty_faces.obj".to_string(),
            b"# obj with no triangles or faces\nv 0 0 0\nv 1 0 0\n".to_vec(),
        ),
    };

    world.cad_state.mesh_import = Some(MeshImportScenarioState {
        file_name,
        raw_bytes,
        size_inches: [0.0; 3],
        import_error: None,
    });
    world.cam_2d.expected_import_error = Some(then_mesh_import_fails_with_rejection_error);
    Ok(())
}

fn when_attempt_import_mesh_archive(world: &mut BddWorld) -> Result<(), StepError> {
    let (file_name, bytes) = {
        let st = world
            .cad_state
            .mesh_import
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_state.mesh_import".to_string()))?;
        (st.file_name.clone(), st.raw_bytes.clone())
    };
    let res = world.driver.import_mesh(&file_name, &bytes, None)?;
    world.mark_driver_exercised();
    if let Some(st) = world.cad_state.mesh_import.as_mut() {
        match res {
            Ok(doc) => {
                world.cad_doc = Some(doc);
                st.import_error = None;
            }
            Err(err) => {
                st.import_error = Some(err);
            }
        }
    }
    Ok(())
}

fn then_mesh_import_fails_with_rejection_error(world: &mut BddWorld) -> Result<(), StepError> {
    let err = world
        .cad_state
        .mesh_import
        .as_ref()
        .and_then(|s| s.import_error.as_ref())
        .ok_or_else(|| {
            StepError::Assertion(
                "expected malformed/unsafe triangle mesh import to fail, but it succeeded"
                    .to_string(),
            )
        })?;

    if !matches!(
        err,
        CadError::UnsafeArchivePath { .. }
            | CadError::MeshParse { .. }
            | CadError::NoGeometry
            | CadError::EmptyInput
            | CadError::EmptyTessellation
    ) {
        return Err(StepError::Assertion(format!(
            "unexpected CadError variant for malformed/unsafe mesh: {err:?}"
        )));
    }
    if err.to_string().trim().is_empty() {
        return Err(StepError::Assertion(
            "mesh rejection error returned an empty message".to_string(),
        ));
    }
    Ok(())
}

// ── 4. Non-destructive model transforms & scale validation ───────────────────────────────────────

fn given_cad_model_file_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let source_kind = world
        .rng
        .pick(
            "transform_source_kind",
            &[TransformSourceKind::Step, TransformSourceKind::StlBinary],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick transform source kind".to_string()))?;

    let lx = world.rng.f64_step("transform_part_x_mm", 40.0, 80.0, 2.0);
    let ly = world.rng.f64_step("transform_part_y_mm", 28.0, 60.0, 2.0);
    let lz = world.rng.f64_step("transform_part_z_mm", 10.0, 24.0, 1.0);
    let size = [lx, ly, lz];

    let (ext, bytes) = match source_kind {
        TransformSourceKind::Step => {
            let step_text = build_parametric_plate_step(
                "bdd_transform_block.step",
                size,
                0.0,
                &[],
                &[],
                false,
            )?;
            ("step", step_text.into_bytes())
        }
        TransformSourceKind::StlBinary => (
            "stl",
            encode_binary_stl("bdd_transform_box", &box_triangles(size)),
        ),
    };

    let original_sha256 = compute_sha256_hex(&bytes);
    let temp_file = TempDiskFile::create("transform_src", ext, &bytes)?;

    world.cad_state.model_transform = Some(ModelTransformScenarioState {
        temp_file,
        original_bytes: bytes,
        original_sha256,
        size_mm: size,
        applied_transform: None,
        validation_error: None,
    });
    world.cam_2d.expected_model_bounds_check = Some(then_model_bounds_reflect_transform);
    Ok(())
}

fn when_load_model_with_transform(world: &mut BddWorld) -> Result<(), StepError> {
    let rot = world
        .rng
        .pick(
            "transform_rotate_deg",
            &[
                [90.0_f64, 0.0, 0.0],
                [0.0, 90.0, 0.0],
                [0.0, 0.0, 90.0],
                [90.0, 0.0, 90.0],
                [0.0, 180.0, 45.0],
            ],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick rotation".to_string()))?;

    let scale = world
        .rng
        .pick("transform_uniform_scale", &[0.5_f64, 0.75, 1.25, 1.5, 2.0])
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick uniform scale".to_string()))?;

    let tx = world.rng.f64_step("transform_tx_mm", -30.0, 30.0, 2.5);
    let ty = world.rng.f64_step("transform_ty_mm", -30.0, 30.0, 2.5);
    let tz = world.rng.f64_step("transform_tz_mm", -15.0, 25.0, 2.5);

    let xf = ModelTransform {
        translate_mm: [tx, ty, tz],
        rotate_deg: rot,
        scale: [scale, scale, scale],
    };

    let path = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?
        .temp_file
        .path
        .clone();

    let doc = world
        .driver
        .transform_model(&path, &xf)?
        .map_err(|e| StepError::Execution(format!("transformed model load failed: {e}")))?;
    world.mark_driver_exercised();

    world.cad_doc = Some(doc);
    if let Some(st) = world.cad_state.model_transform.as_mut() {
        st.applied_transform = Some(xf);
    }
    Ok(())
}

/// Computes the exact expected AABB of box `[0..size_mm]` transformed by `xf`.
pub fn expected_transformed_box_aabb(size_mm: [f64; 3], xf: &ModelTransform) -> Aabb3 {
    let [lx, ly, lz] = size_mm;
    let mut aabb = Aabb3::EMPTY;
    for &x in &[0.0, lx] {
        for &y in &[0.0, ly] {
            for &z in &[0.0, lz] {
                aabb.extend_point(xf.transform_point(DVec3::new(x, y, z)));
            }
        }
    }
    aabb
}

/// Verifies that `actual` AABB matches `expected` AABB within `tol_mm` on every axis.
pub fn verify_transformed_aabb_matches(
    actual: Aabb3,
    expected: Aabb3,
    tol_mm: f64,
) -> Result<(), StepError> {
    if !actual.is_valid() {
        return Err(StepError::Assertion(
            "transformed model produced an invalid bounding box".to_string(),
        ));
    }
    let min_err = (actual.min - expected.min).abs();
    let max_err = (actual.max - expected.max).abs();
    if min_err.x > tol_mm
        || min_err.y > tol_mm
        || min_err.z > tol_mm
        || max_err.x > tol_mm
        || max_err.y > tol_mm
        || max_err.z > tol_mm
    {
        return Err(StepError::Assertion(format!(
            "transformed part bounds min={:?} max={:?} differ from expected min={:?} max={:?} (tol={tol_mm})",
            actual.min, actual.max, expected.min, expected.max
        )));
    }
    Ok(())
}

fn then_model_bounds_reflect_transform(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let st = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?;
    let xf = st
        .applied_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("applied_transform".to_string()))?;

    let expected = expected_transformed_box_aabb(st.size_mm, xf);
    verify_transformed_aabb_matches(doc.aabb_mm, expected, CAD_BOUND_TOL_MM)
}

/// Verifies that the source file at `path` still matches `expected_sha256` and `expected_bytes`.
pub fn verify_source_file_unchanged(
    path: &Path,
    expected_sha256: &str,
    expected_bytes: &[u8],
) -> Result<(), StepError> {
    let disk_bytes = fs::read(path).map_err(|e| {
        StepError::Assertion(format!(
            "source CAD file '{}' could not be read back: {e}",
            path.display()
        ))
    })?;
    let disk_sha = compute_sha256_hex(&disk_bytes);
    if disk_sha != expected_sha256 || disk_bytes != expected_bytes {
        return Err(StepError::Assertion(format!(
            "source CAD file '{}' was modified on disk (expected sha256={expected_sha256}, got {disk_sha})",
            path.display()
        )));
    }
    Ok(())
}

fn then_source_cad_file_unchanged_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?;
    verify_source_file_unchanged(&st.temp_file.path, &st.original_sha256, &st.original_bytes)
}

fn when_attempt_non_positive_scale(world: &mut BddWorld) -> Result<(), StepError> {
    let bad_scale = world
        .rng
        .pick("bad_scale_factor", &[0.0_f64, -0.01, -0.5, -1.0, -2.5])
        .copied()
        .ok_or_else(|| StepError::Execution("failed to pick bad scale".to_string()))?;
    let bad_axis = world.rng.usize_range("bad_scale_axis", 0, 3);

    let mut scale = [1.0, 1.0, 1.0];
    if bad_axis == 3 {
        scale = [bad_scale; 3];
    } else if let Some(slot) = scale.get_mut(bad_axis) {
        *slot = bad_scale;
    }

    let bad_xf = ModelTransform {
        translate_mm: [0.0; 3],
        rotate_deg: [0.0; 3],
        scale,
    };

    let path = world
        .cad_state
        .model_transform
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.model_transform".to_string()))?
        .temp_file
        .path
        .clone();

    let res = world.driver.transform_model(&path, &bad_xf)?;
    world.mark_driver_exercised();
    if let Some(st) = world.cad_state.model_transform.as_mut() {
        st.applied_transform = Some(bad_xf);
        match res {
            Ok(doc) => {
                world.cad_doc = Some(doc);
                st.validation_error = None;
            }
            Err(err) => {
                st.validation_error = Some(err);
            }
        }
    }
    world.cam_2d.expected_validation_error = Some(then_model_transform_validation_fails);
    Ok(())
}

fn then_model_transform_validation_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let err = world
        .cad_state
        .model_transform
        .as_ref()
        .and_then(|s| s.validation_error.as_ref())
        .ok_or_else(|| {
            StepError::Assertion(
                "expected non-positive scale transform to fail validation, but it succeeded"
                    .to_string(),
            )
        })?;

    match err {
        CadError::InvalidTransform(msg) if !msg.trim().is_empty() => Ok(()),
        other => Err(StepError::Assertion(format!(
            "expected CadError::InvalidTransform with clear message, got {other:?}"
        ))),
    }
}

// ── 5. CAD bore & pair spacing measurement ───────────────────────────────────────────────────────

fn given_imported_step_with_parallel_bores(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("meas_plate_x_mm", 96.0, 130.0, 2.0);
    let ly = world.rng.f64_step("meas_plate_y_mm", 66.0, 96.0, 2.0);
    let lz = world.rng.f64_step("meas_plate_z_mm", 12.0, 22.0, 1.0);

    let d1 = world.rng.f64_step("meas_bore1_dia_mm", 6.0, 14.0, 0.5);
    let d2 = world.rng.f64_step("meas_bore2_dia_mm", 6.0, 14.0, 0.5);
    let r1 = 0.5 * d1;
    let r2 = 0.5 * d2;

    let x1 = world.rng.f64_step("meas_bore1_x_mm", 20.0, 32.0, 1.0);
    let y1 = world.rng.f64_step("meas_bore1_y_mm", 22.0, 38.0, 1.0);
    let dx = world.rng.f64_step("meas_bore_dx_mm", 26.0, 48.0, 1.0);
    let dy = world.rng.f64_step("meas_bore_dy_mm", -10.0, 16.0, 1.0);
    let x2 = x1 + dx;
    let y2 = y1 + dy;
    let expected_spacing = dx.hypot(dy);
    world
        .rng
        .record_param("meas_expected_spacing_mm", format!("{expected_spacing:.4}"));

    let step_text = build_parametric_plate_step(
        "bdd_measure_plate.step",
        [lx, ly, lz],
        0.0,
        &[(x1, y1, r1), (x2, y2, r2)],
        &[],
        false,
    )?;
    let doc = crate::steps::common::load_step_doc("bdd_measure_plate.step", step_text.as_bytes())?;

    let topo = TopologyGraph::build(&doc);
    let cyl_ids: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .map(|f| f.id)
        .collect();
    let holes = group_coaxial_holes(&doc, &cyl_ids, DVec3::Z);

    let find_bore = |cx: f64, cy: f64, r: f64| -> Result<FaceId, StepError> {
        holes
            .iter()
            .find(|h| {
                DVec2::new(h.axis_origin_mm.x - cx, h.axis_origin_mm.y - cy).length() <= 0.15
                    && (h.radius_mm - r).abs() <= 0.05
            })
            .map(|h| h.primary_face)
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "could not locate generated cylindrical bore at ({cx:.2}, {cy:.2}) R={r:.2}"
                ))
            })
    };

    let bore1_face = find_bore(x1, y1, r1)?;
    let bore2_face = find_bore(x2, y2, r2)?;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_measure_plate.step", step_text.into_bytes());
    world.cad_state.measurement = Some(CadMeasureScenarioState {
        topo,
        bore1_face,
        bore1_diameter_mm: d1,
        bore2_face,
        bore2_diameter_mm: d2,
        expected_spacing_mm: expected_spacing,
        single_result: None,
        pair_result: None,
    });
    Ok(())
}

fn when_measure_single_bore(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let bore1_face = world
        .cad_state
        .measurement
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.measurement".to_string()))?
        .bore1_face;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let res = world
        .driver
        .measure_single_bore(doc, model_ref, bore1_face)?;
    world.mark_driver_exercised();
    if let Some(st) = world.cad_state.measurement.as_mut() {
        st.single_result = Some(res);
    }
    Ok(())
}

/// Verifies `result` is a single cylindrical face measurement matching `expected_dia_mm`.
pub fn verify_single_bore_diameter(
    result: &MeasurementResult,
    expected_dia_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match result {
        MeasurementResult::SingleEntity {
            target: MeasureSnapTarget::BRepCylindricalFace { diameter_mm, .. },
            primary_value_mm,
            ..
        } => {
            let err = (*diameter_mm - expected_dia_mm).abs();
            let primary_err = primary_value_mm
                .map(|v| (v - expected_dia_mm).abs())
                .unwrap_or(f64::INFINITY);
            if err > tol_mm || primary_err > tol_mm {
                return Err(StepError::Assertion(format!(
                    "measured bore diameter {diameter_mm:.5} mm (primary {primary_value_mm:?}) differs from expected {expected_dia_mm:.5} mm (tol={tol_mm})"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected SingleEntity(BRepCylindricalFace) measurement, got {other:?}"
        ))),
    }
}

fn then_reported_bore_diameter_matches(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cad_state
        .measurement
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.measurement".to_string()))?;
    let res = st
        .single_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("measurement.single_result".to_string()))?;
    verify_single_bore_diameter(res, st.bore1_diameter_mm, CAD_MEASURE_TOL_MM)
}

fn when_measure_pair_of_parallel_bores(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let (bore1_face, bore2_face) = {
        let st = world
            .cad_state
            .measurement
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_state.measurement".to_string()))?;
        (st.bore1_face, st.bore2_face)
    };
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let res = world
        .driver
        .measure_bore_pair(doc, model_ref, bore1_face, bore2_face)?;
    world.mark_driver_exercised();
    if let Some(st) = world.cad_state.measurement.as_mut() {
        st.pair_result = Some(res);
    }
    Ok(())
}

/// Verifies `result` is a parallel `CylinderToCylinder` measurement matching `expected_spacing_mm`
/// and both bore diameters.
pub fn verify_parallel_bore_spacing(
    result: &MeasurementResult,
    expected_spacing_mm: f64,
    expected_d1_mm: f64,
    expected_d2_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match result {
        MeasurementResult::CylinderToCylinder {
            diameter1_mm,
            diameter2_mm,
            center_distance_xy_mm,
            perpendicular_pitch_mm,
            min_wall_thickness_mm,
            parallel_axes,
            ..
        } => {
            if !*parallel_axes {
                return Err(StepError::Assertion(
                    "expected parallel_axes == true for parallel bores".to_string(),
                ));
            }
            let perp = perpendicular_pitch_mm.ok_or_else(|| {
                StepError::Assertion(
                    "expected perpendicular_pitch_mm to be Some for parallel bores".to_string(),
                )
            })?;
            let wall = min_wall_thickness_mm.ok_or_else(|| {
                StepError::Assertion(
                    "expected min_wall_thickness_mm to be Some for parallel bores".to_string(),
                )
            })?;
            let expected_wall = expected_spacing_mm - 0.5 * expected_d1_mm - 0.5 * expected_d2_mm;

            if (*center_distance_xy_mm - expected_spacing_mm).abs() > tol_mm
                || (perp - expected_spacing_mm).abs() > tol_mm
                || (*diameter1_mm - expected_d1_mm).abs() > tol_mm
                || (*diameter2_mm - expected_d2_mm).abs() > tol_mm
                || (wall - expected_wall).abs() > tol_mm
            {
                return Err(StepError::Assertion(format!(
                    "measured bore pair xy={center_distance_xy_mm:.5} perp={perp:.5} d1={diameter1_mm:.5} d2={diameter2_mm:.5} wall={wall:.5} differs from expected spacing={expected_spacing_mm:.5} d1={expected_d1_mm:.5} d2={expected_d2_mm:.5} wall={expected_wall:.5} (tol={tol_mm})"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected CylinderToCylinder measurement, got {other:?}"
        ))),
    }
}

fn then_reported_center_spacing_matches(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cad_state
        .measurement
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_state.measurement".to_string()))?;
    let res = st
        .pair_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("measurement.pair_result".to_string()))?;
    verify_parallel_bore_spacing(
        res,
        st.expected_spacing_mm,
        st.bore1_diameter_mm,
        st.bore2_diameter_mm,
        CAD_MEASURE_TOL_MM,
    )
}

// ── Unit & Negative Assertion Tests (Rule 4 — zero `.unwrap()` / `.expect()`) ────────────────────

#[cfg(test)]
mod tests {
    use chip_cad::load_model_bytes_cad_doc;

    use super::*;

    #[test]
    fn stored_zip_builder_produces_valid_3mf_and_rejectable_path_traversal_3mf() {
        let valid_3mf = encode_box_3mf([2.0, 1.0, 0.5], "millimeter");
        let doc =
            match load_model_bytes_cad_doc("unit_test.3mf", &valid_3mf, Some(MeshUnitKind::Inch)) {
                Ok(d) => d,
                Err(e) => panic!("expected valid 3MF to load, got {e}"),
            };
        let expected = DVec3::new(2.0 * MM_PER_INCH, 1.0 * MM_PER_INCH, 0.5 * MM_PER_INCH);
        if let Err(e) = verify_mesh_inch_conversion_bounds(&doc, expected, CAD_BOUND_TOL_MM) {
            panic!("expected 3MF inch override bounds to match, got {e}");
        }

        // Negative assertion: unscaled millimeter dimensions must fail the inch assertion!
        let unscaled_err =
            verify_mesh_inch_conversion_bounds(&doc, DVec3::new(2.0, 1.0, 0.5), CAD_BOUND_TOL_MM);
        assert!(
            matches!(unscaled_err, Err(StepError::Assertion(_))),
            "expected unscaled bounds check to fail, got {unscaled_err:?}"
        );

        let evil_3mf = build_stored_zip_bytes(&[("../escape.model", b"<model/>")]);
        let err = load_model_bytes_cad_doc("evil.3mf", &evil_3mf, None);
        assert!(
            matches!(err, Err(CadError::UnsafeArchivePath { .. })),
            "expected UnsafeArchivePath error for path-traversal 3MF, got {err:?}"
        );
    }

    #[test]
    fn negative_missing_feature_and_parameter_preservation_assertions_reject_defects() {
        let mut op = Operation::new("op_1", "Drill Bore", OperationKind::DrillBore);
        op.tool_id = Some(ToolId("drill_1".to_string()));
        op.preset_id = Some("preset_1".to_string());
        op.runtime_status = OperationStatus::Dirty;

        let empty_report = CadReloadReport::default();
        assert!(
            matches!(
                verify_operation_needs_reselection(&op, &empty_report),
                Err(StepError::Assertion(_))
            ),
            "Dirty op with zero needs_repick must fail needs-reselection assertion"
        );

        let snap = OperationParamSnapshot::from_operation(&op);
        op.tool_id = Some(ToolId("different_drill".to_string()));
        assert!(
            matches!(
                verify_operation_parameters_preserved(&op, &snap),
                Err(StepError::Assertion(_))
            ),
            "modified tool_id must fail parameter preservation assertion"
        );
    }

    #[test]
    fn negative_transform_and_measurement_assertions_reject_wrong_values() {
        let xf = ModelTransform {
            translate_mm: [10.0, -5.0, 2.0],
            rotate_deg: [0.0, 0.0, 90.0],
            scale: [2.0, 2.0, 2.0],
        };
        let expected = expected_transformed_box_aabb([20.0, 10.0, 5.0], &xf);
        let raw_untransformed = Aabb3::new(DVec3::ZERO, DVec3::new(20.0, 10.0, 5.0));
        assert!(
            matches!(
                verify_transformed_aabb_matches(raw_untransformed, expected, CAD_BOUND_TOL_MM),
                Err(StepError::Assertion(_))
            ),
            "untransformed bounds must fail transformed bounds assertion"
        );

        let single_res = MeasurementResult::SingleEntity {
            target: MeasureSnapTarget::BRepCylindricalFace {
                face_id: FaceId(1),
                axis_origin_wcs: DVec3::ZERO,
                axis_dir_wcs: DVec3::Z,
                diameter_mm: 10.0,
                depth_mm: 15.0,
                is_internal: true,
                top_z_wcs: 15.0,
                bottom_z_wcs: 0.0,
            },
            anchor_wcs: DVec3::ZERO,
            primary_value_mm: Some(10.0),
        };
        assert!(
            matches!(
                verify_single_bore_diameter(&single_res, 12.0, CAD_MEASURE_TOL_MM),
                Err(StepError::Assertion(_))
            ),
            "wrong diameter must fail bore diameter assertion"
        );

        let pair_res = MeasurementResult::CylinderToCylinder {
            c1_wcs: DVec3::ZERO,
            c2_wcs: DVec3::new(30.0, 0.0, 0.0),
            diameter1_mm: 8.0,
            diameter2_mm: 8.0,
            center_distance_3d_mm: 30.0,
            center_distance_xy_mm: 30.0,
            perpendicular_pitch_mm: Some(30.0),
            delta_wcs: DVec3::new(30.0, 0.0, 0.0),
            min_wall_thickness_mm: Some(22.0),
            parallel_axes: true,
        };
        assert!(
            matches!(
                verify_parallel_bore_spacing(&pair_res, 35.0, 8.0, 8.0, CAD_MEASURE_TOL_MM),
                Err(StepError::Assertion(_))
            ),
            "wrong center spacing must fail bore spacing assertion"
        );
    }
}
