//! Milestone `p44-m4` project persistence, bundle security matrix, plain JSON Fusion 360 tool
//! library import, and built-in sample/tutorial catalog BDD steps:
//! - `behavior/project/persistence_security_and_migration.feature`
//! - `behavior/project/builtin_sample_catalog_coverage.feature`

use std::{fs, path::PathBuf};

use chip_demos::SampleId;
use chip_project::{
    ProjectDocument, ProjectValidationReport, TempExtractGuard, compute_sha256_hex,
    create_private_temp_extract_dir,
};
use chip_sketch::SketchEntity;
use chip_tools::FusionImportReport;

use crate::{
    builders::geometry::{build_parametric_plate_step, build_stored_zip_bytes},
    driver::{
        DriverBundleErrorKind, DriverGenerateRequest, DriverLoadedSample, DriverProjectOpenOutcome,
        DriverUnsafeBundleError,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ChipzPackFault, ChipzUnpackFault, SampleCategoryKind},
    world::BddWorld,
};

/// State for `persistence_security_and_migration.feature` & `builtin_sample_catalog_coverage.feature`.
#[derive(Default)]
pub struct ProjectP44State {
    pub temp_guards: Vec<TempExtractGuard>,

    // Authentic legacy schema v1 & v2 migration + plain .json Fusion 360 tool library
    pub legacy_v1_path: Option<PathBuf>,
    pub legacy_v2_path: Option<PathBuf>,
    pub legacy_v1_circle_center: [f64; 2],
    pub legacy_v1_loaded: Option<ProjectDocument>,
    pub legacy_v2_loaded: Option<ProjectDocument>,
    pub fusion_json_bytes: Vec<u8>,
    pub fusion_json_expected_dia_mm: f64,
    pub fusion_json_expected_stickout_mm: f64,
    pub fusion_json_expected_rpm: f64,
    pub fusion_json_report: Option<FusionImportReport>,

    // Single-fault `.chipz` unpack & pack security scenarios (`M2`)
    pub pending_unpack_fault: Option<(ChipzUnpackFault, PathBuf)>,
    pub unpack_fault_err: Option<DriverUnsafeBundleError>,
    pub pending_pack_fault: Option<(ChipzPackFault, PathBuf)>,
    pub pack_fault_err: Option<DriverUnsafeBundleError>,
    pub external_optin_loaded_project: Option<ProjectDocument>,

    // Built-in sample & tutorial catalog coverage (`H11`)
    pub catalog_active: bool,
    pub opened_samples: Vec<(SampleId, DriverLoadedSample)>,
    pub sample_validation_reports: Vec<(String, ProjectValidationReport)>,
    pub sample_generated_op_counts: Vec<(String, usize)>,
}

impl ProjectP44State {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if !self.temp_guards.is_empty() {
            return None;
        }
        Some(Self {
            temp_guards: Vec::new(),
            legacy_v1_path: self.legacy_v1_path.clone(),
            legacy_v2_path: self.legacy_v2_path.clone(),
            legacy_v1_circle_center: self.legacy_v1_circle_center,
            legacy_v1_loaded: self.legacy_v1_loaded.clone(),
            legacy_v2_loaded: self.legacy_v2_loaded.clone(),
            fusion_json_bytes: self.fusion_json_bytes.clone(),
            fusion_json_expected_dia_mm: self.fusion_json_expected_dia_mm,
            fusion_json_expected_stickout_mm: self.fusion_json_expected_stickout_mm,
            fusion_json_expected_rpm: self.fusion_json_expected_rpm,
            fusion_json_report: self.fusion_json_report.clone(),
            pending_unpack_fault: self.pending_unpack_fault.clone(),
            unpack_fault_err: self.unpack_fault_err.clone(),
            pending_pack_fault: self.pending_pack_fault.clone(),
            pack_fault_err: self.pack_fault_err.clone(),
            external_optin_loaded_project: self.external_optin_loaded_project.clone(),
            catalog_active: self.catalog_active,
            opened_samples: self.opened_samples.clone(),
            sample_validation_reports: self.sample_validation_reports.clone(),
            sample_generated_op_counts: self.sample_generated_op_counts.clone(),
        })
    }
}

pub(crate) fn register(reg: &mut StepRegistry) {
    // ── persistence_security_and_migration.feature ───────────────────────────────────────────
    reg.given(
        "authentic legacy project files across schema v1 and v2",
        given_authentic_legacy_projects,
    );
    reg.when(
        "I open the authentic legacy project files",
        when_open_authentic_legacy_projects,
    );
    reg.given(
        "a plain JSON Fusion 360 tool library with holder geometry on disk",
        given_fusion_json_tool_library,
    );
    reg.then(
        "every authentic legacy project version upgrades losslessly with all setups, operations, and tools intact",
        then_authentic_legacy_versions_upgrade_losslessly,
    );
    reg.then(
        "the imported plain JSON tool library preserves cutter dimensions, cutting presets, and holder geometry",
        then_fusion_json_preserves_dimensions_presets_holder,
    );
    reg.given_param(
        "an invalid {fault:ChipzUnpackFault} portable bundle on disk",
        given_invalid_chipz_unpack_bundle,
    );
    reg.when(
        "I attempt to unpack the portable bundle",
        when_attempt_unpack_single_portable_bundle,
    );
    reg.then_param(
        "unpacking reports a {fault:ChipzUnpackFault} bundle rejection",
        then_unpack_rejects_chipz_fault,
    );
    reg.given_param(
        "a project on disk with the {fault:ChipzPackFault} packing fault",
        given_invalid_chipz_pack_project,
    );
    reg.when(
        "I attempt to pack the project into a portable bundle",
        when_attempt_pack_single_portable_bundle,
    );
    reg.then_param(
        "packing reports a {fault:ChipzPackFault} bundle rejection",
        then_pack_rejects_chipz_fault,
    );
    reg.when(
        "I pack and unpack the external-asset project with explicit external-asset permission",
        when_pack_and_unpack_external_asset_with_permission,
    );
    reg.then(
        "the unpacked external-asset project preserves its project name and model count",
        then_external_asset_optin_loads_cleanly,
    );

    // ── builtin_sample_catalog_coverage.feature (`H11`) ──────────────────────────────────────
    reg.given(
        "the built-in sample project catalog is available",
        given_builtin_sample_catalog_available,
    );
    reg.when_param(
        "I open all {category:SampleCategoryKind} built-in sample projects",
        when_open_all_builtin_samples_in_category,
    );
    reg.when_param(
        "I open a representative {category:SampleCategoryKind} built-in sample project",
        when_open_representative_builtin_sample_in_category,
    );
    reg.when(
        "I open all built-in 2D and 3D tutorial projects",
        when_open_all_builtin_tutorials,
    );
    reg.when(
        "I validate the opened built-in sample projects",
        when_validate_opened_builtin_samples,
    );
    reg.when(
        "I generate toolpaths for the opened built-in sample projects",
        when_generate_opened_builtin_samples,
    );
    reg.then(
        "every opened built-in sample project validates with zero errors",
        then_every_opened_sample_validates_zero_errors,
    );
    reg.then(
        "every opened built-in sample project produces non-empty toolpaths with zero generation errors",
        then_every_opened_sample_generates_valid_toolpaths,
    );
    reg.then(
        "every opened built-in tutorial project preserves its configured setups, tools, and operations",
        then_every_opened_tutorial_preserves_config,
    );
}

fn alloc_p44_temp_dir(world: &mut BddWorld, prefix: &str) -> Result<PathBuf, StepError> {
    let dir = create_private_temp_extract_dir(prefix)
        .map_err(|e| StepError::Execution(format!("create temp dir '{prefix}': {e}")))?;
    world
        .project_state
        .p44_m4
        .temp_guards
        .push(TempExtractGuard::new(dir.clone()));
    Ok(dir)
}

// ── Authentic legacy schema v1 & v2 migration + plain JSON Fusion 360 library ──────

fn build_authentic_v1_project_toml(cx: f64, cy: f64) -> String {
    // Hand-authored schema_version = 1 project using legacy `center_xy = [cx, cy]` Circle fields
    // and omitting modern schema v3 fields (workpiece_material, part_placements, model.role, etc.).
    format!(
        r#"schema_version = 1
project_name = "Authentic Legacy V1 Bracket"
display_units = "mm"
active_setup_id = "setup_v1"

[[tools]]
id = "t_v1_flat6"
tool_number = 1
length_offset_number = 1
diameter_offset_number = 1
name = "6.0mm 3-Flute Flat Endmill"
stickout_length_mm = 26.0

[tools.geometry]
type = "flat_endmill"
diameter_mm = 6.0
flute_length_mm = 18.0
overall_length_mm = 57.0
shank_diameter_mm = 6.0
flutes = 3

[[sketches]]
id = "sk_v1"
name = "Legacy V1 Bore Sketch"

[sketches.anchor]
kind = "setup_xy"
setup_id = "setup_v1"
plane_ref = "stock_top"

[[sketches.entities]]
id = "ent_v1_circle"
name = "Legacy Circle"
is_construction = false

[sketches.entities.entity]
type = "circle"
center_xy = [{cx:.3}, {cy:.3}]
diameter = {{ expr = "14", value_mm = 14.0 }}

[[setups]]
id = "setup_v1"
name = "V1 Top Op"
wcs_slot = "G54"

[setups.stock]
type = "fixed_box"
width_x = {{ expr = "80", value_mm = 80.0 }}
depth_y = {{ expr = "60", value_mm = 60.0 }}
height_z = {{ expr = "12", value_mm = 12.0 }}

[[setups.operations]]
id = "op_v1_contour"
name = "V1 Contour"
kind = "contour_2d"
tool_id = "t_v1_flat6"
"#
    )
}

fn build_authentic_v2_project_toml() -> String {
    // Hand-authored schema_version = 2 project with explicit v2 tool + setup + pocket op, omitting
    // v3 additions (part_placements, workpiece_material, machine_id).
    r#"schema_version = 2
project_name = "Authentic Legacy V2 Plate"
display_units = "mm"
active_setup_id = "setup_v2"

[[tools]]
id = "t_v2_flat8"
tool_number = 2
length_offset_number = 2
diameter_offset_number = 2
name = "8.0mm 3-Flute Carbide Endmill"
stickout_length_mm = 30.0

[tools.geometry]
type = "flat_endmill"
diameter_mm = 8.0
flute_length_mm = 22.0
overall_length_mm = 64.0
shank_diameter_mm = 8.0
flutes = 3

[[setups]]
id = "setup_v2"
name = "V2 Pocket Setup"
wcs_slot = "G54"

[setups.stock]
type = "fixed_box"
width_x = { expr = "100", value_mm = 100.0 }
depth_y = { expr = "75", value_mm = 75.0 }
height_z = { expr = "16", value_mm = 16.0 }

[[setups.operations]]
id = "op_v2_pocket"
name = "V2 Pocket"
kind = "pocket_2d"
tool_id = "t_v2_flat8"
"#
    .to_string()
}

fn build_fusion_360_plain_json_library(dia_mm: f64, stickout_mm: f64, rpm: f64) -> Vec<u8> {
    let json = serde_json::json!({
        "data": [
            {
                "type": "flat end mill",
                "unit": "millimeters",
                "description": format!("{dia_mm:.1}mm Carbide Flat Endmill w/ ER20 Holder"),
                "vendor": "ChipShop",
                "product-id": "CS-FLAT-ER20",
                "guid": "p44-m4-fusion-json-tool-1",
                "geometry": {
                    "DC": dia_mm,
                    "LCF": (dia_mm * 2.0).max(12.0),
                    "LB": stickout_mm,
                    "OAL": stickout_mm + 30.0,
                    "SFDM": dia_mm,
                    "NOF": 3.0
                },
                "holder": {
                    "description": "ER20 Collet Chuck",
                    "vendor": "ChipShop",
                    "segments": [
                        { "height": 18.0, "lower-diameter": 22.0, "upper-diameter": 34.0 },
                        { "height": 24.0, "lower-diameter": 34.0, "upper-diameter": 34.0 }
                    ]
                },
                "post-process": {
                    "number": 7,
                    "length-offset": 7,
                    "diameter-offset": 7,
                    "clockwise": true,
                    "coolant": "flood"
                },
                "start-values": {
                    "presets": [
                        {
                            "guid": "p44-m4-preset-al6061",
                            "name": "Aluminum 6061 Slotting",
                            "n": rpm,
                            "v_f": 1200.0,
                            "v_f_plunge": 350.0,
                            "v_f_ramp": 450.0,
                            "stepdown": 2.0,
                            "stepover": dia_mm * 0.4
                        }
                    ]
                }
            }
        ]
    });
    serde_json::to_vec_pretty(&json).unwrap_or_default()
}

fn given_authentic_legacy_projects(world: &mut BddWorld) -> Result<(), StepError> {
    let dir = alloc_p44_temp_dir(world, "p44_legacy")?;
    let cx = world.rng.f64_step("legacy_v1_cx_mm", 20.0, 55.0, 5.0);
    let cy = world.rng.f64_step("legacy_v1_cy_mm", 18.0, 42.0, 4.0);

    let v1_path = dir.join("legacy_v1.chip.toml");
    let v2_path = dir.join("legacy_v2.chip.toml");
    fs::write(&v1_path, build_authentic_v1_project_toml(cx, cy))
        .map_err(|e| StepError::Execution(format!("write legacy v1 TOML: {e}")))?;
    fs::write(&v2_path, build_authentic_v2_project_toml())
        .map_err(|e| StepError::Execution(format!("write legacy v2 TOML: {e}")))?;

    let st = &mut world.project_state.p44_m4;
    st.legacy_v1_path = Some(v1_path);
    st.legacy_v2_path = Some(v2_path);
    st.legacy_v1_circle_center = [cx, cy];
    st.legacy_v1_loaded = None;
    st.legacy_v2_loaded = None;
    Ok(())
}

fn given_fusion_json_tool_library(world: &mut BddWorld) -> Result<(), StepError> {
    let dia = world.rng.f64_step("fusion_json_dia_mm", 6.0, 12.0, 2.0);
    let min_stickout = (dia * 2.0).max(12.0) + 4.0;
    let stickout = world.rng.f64_step(
        "fusion_json_stickout_mm",
        min_stickout,
        min_stickout + 10.0,
        2.0,
    );
    let rpm = world
        .rng
        .f64_step("fusion_json_rpm", 10_000.0, 18_000.0, 2_000.0);

    let st = &mut world.project_state.p44_m4;
    st.fusion_json_bytes = build_fusion_360_plain_json_library(dia, stickout, rpm);
    st.fusion_json_expected_dia_mm = dia;
    st.fusion_json_expected_stickout_mm = stickout;
    st.fusion_json_expected_rpm = rpm;
    st.fusion_json_report = None;
    Ok(())
}

fn when_open_authentic_legacy_projects(world: &mut BddWorld) -> Result<(), StepError> {
    let v1_path = world
        .project_state
        .p44_m4
        .legacy_v1_path
        .clone()
        .ok_or_else(|| StepError::MissingState("legacy_v1_path".to_string()))?;
    let v2_path = world
        .project_state
        .p44_m4
        .legacy_v2_path
        .clone()
        .ok_or_else(|| StepError::MissingState("legacy_v2_path".to_string()))?;
    let out_v1 = world.driver.open_project_file(&v1_path)?;
    let out_v2 = world.driver.open_project_file(&v2_path)?;
    world.mark_driver_exercised();

    let p1 = match out_v1 {
        DriverProjectOpenOutcome::Loaded(p) => p,
        other => {
            return Err(StepError::Assertion(format!(
                "opening authentic legacy v1 project failed: {other:?}"
            )));
        }
    };
    let p2 = match out_v2 {
        DriverProjectOpenOutcome::Loaded(p) => p,
        other => {
            return Err(StepError::Assertion(format!(
                "opening authentic legacy v2 project failed: {other:?}"
            )));
        }
    };
    world.project_state.p44_m4.legacy_v1_loaded = Some(*p1);
    world.project_state.p44_m4.legacy_v2_loaded = Some(*p2);
    Ok(())
}

pub(crate) fn when_import_fusion_json_library(world: &mut BddWorld) -> Result<(), StepError> {
    let raw = world.project_state.p44_m4.fusion_json_bytes.clone();
    if raw.is_empty() {
        return Err(StepError::MissingState("fusion_json_bytes".to_string()));
    }
    let report = world
        .driver
        .import_fusion_tools("json", &raw, "P44 Fusion JSON Library")?
        .map_err(|e| StepError::Execution(format!("plain JSON Fusion tool import failed: {e}")))?;
    world.mark_driver_exercised();
    world.project_state.p44_m4.fusion_json_report = Some(report);
    Ok(())
}

fn then_authentic_legacy_versions_upgrade_losslessly(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.project_state.p44_m4;
    let p1 = st
        .legacy_v1_loaded
        .as_ref()
        .ok_or_else(|| StepError::MissingState("legacy_v1_loaded".to_string()))?;
    let p2 = st
        .legacy_v2_loaded
        .as_ref()
        .ok_or_else(|| StepError::MissingState("legacy_v2_loaded".to_string()))?;

    for (label, proj, exp_setup_id, exp_op_id, exp_tool_id) in [
        ("schema v1", p1, "setup_v1", "op_v1_contour", "t_v1_flat6"),
        ("schema v2", p2, "setup_v2", "op_v2_pocket", "t_v2_flat8"),
    ] {
        if proj.schema_version != ProjectDocument::CURRENT_SCHEMA_VERSION {
            return Err(StepError::Assertion(format!(
                "{label} did not migrate to schema_version {}, got {}",
                ProjectDocument::CURRENT_SCHEMA_VERSION,
                proj.schema_version
            )));
        }
        if proj.setups.len() != 1 || proj.setups[0].id != exp_setup_id {
            return Err(StepError::Assertion(format!(
                "{label} lost setup '{exp_setup_id}': {:?}",
                proj.setups
            )));
        }
        if proj.setups[0].operations.len() != 1 || proj.setups[0].operations[0].id != exp_op_id {
            return Err(StepError::Assertion(format!(
                "{label} lost operation '{exp_op_id}'"
            )));
        }
        if !proj.tools.iter().any(|t| t.id.0 == exp_tool_id) {
            return Err(StepError::Assertion(format!(
                "{label} lost tool '{exp_tool_id}'"
            )));
        }
    }

    // Verify authentic v1 legacy `center_xy` circle geometry survived lossless migration!
    let sk = p1
        .sketches
        .first()
        .ok_or_else(|| StepError::Assertion("legacy v1 sketch missing".to_string()))?;
    let circle_ent = sk
        .entities
        .first()
        .ok_or_else(|| StepError::Assertion("legacy v1 circle entity missing".to_string()))?;
    match &circle_ent.entity {
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            let (actual_x, actual_y) = if let Some(v) = center_xy {
                (v.x, v.y)
            } else {
                (center_x.value_mm, center_y.value_mm)
            };
            if (actual_x - st.legacy_v1_circle_center[0]).abs() > 0.01
                || (actual_y - st.legacy_v1_circle_center[1]).abs() > 0.01
            {
                return Err(StepError::Assertion(format!(
                    "legacy v1 circle center ({actual_x:.2}, {actual_y:.2}) differs from expected {:?}",
                    st.legacy_v1_circle_center
                )));
            }
        }
        other => {
            return Err(StepError::Assertion(format!(
                "expected legacy v1 Circle entity, got {other:?}"
            )));
        }
    }
    Ok(())
}

fn then_fusion_json_preserves_dimensions_presets_holder(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (tool, exp_dia, exp_stickout, exp_rpm) = {
        let st = &world.project_state.p44_m4;
        let report = st
            .fusion_json_report
            .as_ref()
            .ok_or_else(|| StepError::MissingState("fusion_json_report".to_string()))?;
        let tool = report.library.tools.first().cloned().ok_or_else(|| {
            StepError::Assertion("plain JSON Fusion import produced 0 tools".into())
        })?;
        (
            tool,
            st.fusion_json_expected_dia_mm,
            st.fusion_json_expected_stickout_mm,
            st.fusion_json_expected_rpm,
        )
    };
    let mut proj = ProjectDocument::new("Fusion Tool Profile Caliper");
    proj.ensure_tool_embedded(&tool);
    let empty_files = std::collections::BTreeMap::new();
    let env = crate::driver::measurement_queries_types::DriverQueryEnv {
        project: Some(&proj),
        cad_doc: None,
        primary_model_bytes: None,
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &world.toolpath_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let prof = world
        .driver
        .query_tool_profile(&env, &tool.id.0, &[exp_stickout + 5.0])?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile failed: {e}")))?;
    world.mark_driver_exercised();
    world.record_observation(
        "fusion_json.dia_mm",
        format!("{:.3}", prof.cutting_diameter_mm),
    );
    world.record_observation(
        "fusion_json.stickout_mm",
        format!("{:.3}", prof.stickout_length_mm),
    );
    world.record_observation(
        "fusion_json.holder_steps",
        prof.holder_steps.len().to_string(),
    );

    if (prof.cutting_diameter_mm - exp_dia).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "imported JSON tool diameter {:.3} mm differs from expected {exp_dia:.3} mm",
            prof.cutting_diameter_mm
        )));
    }
    if (prof.stickout_length_mm - exp_stickout).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "imported JSON tool holder stickout {:.3} mm differs from expected {exp_stickout:.3} mm",
            prof.stickout_length_mm
        )));
    }
    if prof.holder_nut_diameter_mm <= prof.cutting_diameter_mm
        || prof.holder_body_diameter_mm <= prof.holder_nut_diameter_mm
        || prof.holder_steps.is_empty()
    {
        return Err(StepError::Assertion(format!(
            "imported JSON tool holder envelope invalid: nut_d={:.2}, body_d={:.2}, steps={}",
            prof.holder_nut_diameter_mm,
            prof.holder_body_diameter_mm,
            prof.holder_steps.len()
        )));
    }
    let preset = tool.presets.first().ok_or_else(|| {
        StepError::Assertion("imported JSON tool missing cutting preset".to_string())
    })?;
    if (preset.spindle_rpm - exp_rpm).abs() > 1.0 {
        return Err(StepError::Assertion(format!(
            "imported JSON preset RPM {:.1} differs from expected {exp_rpm:.1}",
            preset.spindle_rpm
        )));
    }
    Ok(())
}

// ── Single-fault `.chipz` pack & unpack security scenarios (`M2`) ───────────────────────────────

fn given_invalid_chipz_unpack_bundle(
    world: &mut BddWorld,
    fault: ChipzUnpackFault,
) -> Result<(), StepError> {
    let root = alloc_p44_temp_dir(world, "p45_chipz_unpack_fault")?;
    let bundle_path = match fault {
        ChipzUnpackFault::OversizedArchive => {
            let mut entries: Vec<(String, &'static [u8])> = Vec::with_capacity(1_030);
            for idx in 0..1_030 {
                entries.push((format!("pad/entry_{idx:04}.txt"), b"x"));
            }
            let refs: Vec<(&str, &[u8])> = entries.iter().map(|(n, b)| (n.as_str(), *b)).collect();
            let path = root.join("oversized.chipz");
            fs::write(&path, build_stored_zip_bytes(&refs))
                .map_err(|e| StepError::Execution(format!("write oversized.chipz: {e}")))?;
            path
        }
        ChipzUnpackFault::MissingManifest => {
            let path = root.join("missing_manifest.chipz");
            fs::write(
                &path,
                build_stored_zip_bytes(&[("README.txt", b"no manifest here")]),
            )
            .map_err(|e| StepError::Execution(format!("write missing_manifest.chipz: {e}")))?;
            path
        }
        ChipzUnpackFault::ChecksumMismatch => {
            let step_text =
                build_parametric_plate_step("part.step", [60.0, 40.0, 12.0], 0.0, &[], &[], false)?;
            let step_sha = compute_sha256_hex(step_text.as_bytes());
            let mut tampered_proj = ProjectDocument::new("Tampered Checksum Job");
            tampered_proj.models.push(chip_project::ModelEntry::new(
                "model_tampered",
                "assets/part.step",
                &step_sha,
            ));
            let manifest_toml = tampered_proj
                .to_toml_string()
                .map_err(|e| StepError::Execution(format!("serialize tampered manifest: {e}")))?;
            let path = root.join("tampered_checksum.chipz");
            fs::write(
                &path,
                build_stored_zip_bytes(&[
                    ("project.chip.toml", manifest_toml.as_bytes()),
                    ("assets/part.step", b"TAMPERED_STEP_BYTES_INVALID_SHA256"),
                ]),
            )
            .map_err(|e| StepError::Execution(format!("write tampered_checksum.chipz: {e}")))?;
            path
        }
    };

    let st = &mut world.project_state.p44_m4;
    st.pending_unpack_fault = Some((fault, bundle_path));
    st.unpack_fault_err = None;
    Ok(())
}

fn when_attempt_unpack_single_portable_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, bundle_path) = world
        .project_state
        .p44_m4
        .pending_unpack_fault
        .clone()
        .ok_or_else(|| StepError::MissingState("pending_unpack_fault".to_string()))?;
    let out_dir = alloc_p44_temp_dir(world, "p45_chipz_unpack_out")?;
    let res = world
        .driver
        .attempt_unpack_bundle(&bundle_path, &out_dir.join("extracted"))?;
    world.mark_driver_exercised();
    world.project_state.p44_m4.unpack_fault_err = res.err();
    Ok(())
}

fn then_unpack_rejects_chipz_fault(
    world: &mut BddWorld,
    fault: ChipzUnpackFault,
) -> Result<(), StepError> {
    let (expected_kind, label) = match fault {
        ChipzUnpackFault::OversizedArchive => (
            DriverBundleErrorKind::ArchiveTooLarge,
            "chipz-oversized-archive",
        ),
        ChipzUnpackFault::MissingManifest => (
            DriverBundleErrorKind::MissingProjectToml,
            "chipz-missing-manifest",
        ),
        ChipzUnpackFault::ChecksumMismatch => (
            DriverBundleErrorKind::ModelHashMismatch,
            "chipz-checksum-mismatch",
        ),
    };
    verify_bundle_security_rejection(
        world.project_state.p44_m4.unpack_fault_err.as_ref(),
        expected_kind,
        label,
    )
}

fn given_invalid_chipz_pack_project(
    world: &mut BddWorld,
    fault: ChipzPackFault,
) -> Result<(), StepError> {
    let root = alloc_p44_temp_dir(world, "p45_chipz_pack_fault")?;
    let step_text = build_parametric_plate_step(
        "outside_part.step",
        [60.0, 40.0, 12.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let step_bytes = step_text.as_bytes();
    let step_sha = compute_sha256_hex(step_bytes);

    let proj_path = match fault {
        ChipzPackFault::ExternalAsset => {
            fs::write(root.join("outside_part.step"), step_bytes)
                .map_err(|e| StepError::Execution(format!("write outside_part.step: {e}")))?;
            let proj_sub = root.join("proj_sub");
            fs::create_dir_all(&proj_sub)
                .map_err(|e| StepError::Execution(format!("mkdir proj_sub: {e}")))?;
            let mut ext_proj = ProjectDocument::new("External Asset Job");
            ext_proj.models.push(chip_project::ModelEntry::new(
                "model_ext",
                "../outside_part.step",
                &step_sha,
            ));
            let path = proj_sub.join("external_job.chip.toml");
            ext_proj
                .save_to_path(&path)
                .map_err(|e| StepError::Execution(format!("save external_job.chip.toml: {e}")))?;
            path
        }
        ChipzPackFault::MissingModel => {
            let missing_dir = root.join("missing_model_dir");
            fs::create_dir_all(&missing_dir)
                .map_err(|e| StepError::Execution(format!("mkdir missing_model_dir: {e}")))?;
            let mut miss_proj = ProjectDocument::new("Missing Model Job");
            miss_proj.models.push(chip_project::ModelEntry::new(
                "model_missing",
                "ghost_part.step",
                &step_sha,
            ));
            let path = missing_dir.join("missing_model.chip.toml");
            miss_proj
                .save_to_path(&path)
                .map_err(|e| StepError::Execution(format!("save missing_model.chip.toml: {e}")))?;
            path
        }
    };

    let st = &mut world.project_state.p44_m4;
    st.pending_pack_fault = Some((fault, proj_path));
    st.pack_fault_err = None;
    st.external_optin_loaded_project = None;
    Ok(())
}

fn when_attempt_pack_single_portable_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, proj_path) = world
        .project_state
        .p44_m4
        .pending_pack_fault
        .clone()
        .ok_or_else(|| StepError::MissingState("pending_pack_fault".to_string()))?;
    let out_dir = alloc_p44_temp_dir(world, "p45_chipz_pack_out")?;
    let res = world
        .driver
        .attempt_pack_bundle(&proj_path, &out_dir.join("packed.chipz"), false)?;
    world.mark_driver_exercised();
    world.project_state.p44_m4.pack_fault_err = res.err();
    Ok(())
}

fn then_pack_rejects_chipz_fault(
    world: &mut BddWorld,
    fault: ChipzPackFault,
) -> Result<(), StepError> {
    let (expected_kind, label) = match fault {
        ChipzPackFault::ExternalAsset => (
            DriverBundleErrorKind::ExternalAssetBlocked,
            "chipz-external-asset",
        ),
        ChipzPackFault::MissingModel => (
            DriverBundleErrorKind::MissingModelBytes,
            "chipz-missing-model",
        ),
    };
    verify_bundle_security_rejection(
        world.project_state.p44_m4.pack_fault_err.as_ref(),
        expected_kind,
        label,
    )
}

/// Verifies `err` is `Some` with the expected [`DriverBundleErrorKind`] and non-empty message.
pub fn verify_bundle_security_rejection(
    err: Option<&DriverUnsafeBundleError>,
    expected_kind: DriverBundleErrorKind,
    label: &str,
) -> Result<(), StepError> {
    let err = err.ok_or_else(|| {
        StepError::Assertion(format!(
            "expected {label} to fail with {expected_kind:?}, but it succeeded"
        ))
    })?;
    if err.kind != expected_kind {
        return Err(StepError::Assertion(format!(
            "expected {label} to reject with {expected_kind:?}, got {:?} ('{}')",
            err.kind, err.message
        )));
    }
    if err.message.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "{label} rejection returned an empty diagnostic message"
        )));
    }
    Ok(())
}

fn when_pack_and_unpack_external_asset_with_permission(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (fault, external_proj) = world
        .project_state
        .p44_m4
        .pending_pack_fault
        .clone()
        .ok_or_else(|| StepError::MissingState("pending_pack_fault".to_string()))?;
    if fault != ChipzPackFault::ExternalAsset {
        return Err(StepError::Assertion(format!(
            "expected ExternalAsset pack fault for opt-in test, got {fault:?}"
        )));
    }
    let dir = alloc_p44_temp_dir(world, "p45_chipz_optin")?;
    let archive_path = dir.join("allowed_external.chipz");
    let extract_dir = dir.join("unpacked");

    // Pack WITH explicit opt-in (`allow_external_assets = true`), then unpack & open cleanly.
    let pack_res = world
        .driver
        .attempt_pack_bundle(&external_proj, &archive_path, true)?;
    if let Err(err) = pack_res {
        return Err(StepError::Assertion(format!(
            "packing external-asset bundle with explicit opt-in failed: {}",
            err.message
        )));
    }
    let unpack_res = world
        .driver
        .attempt_unpack_bundle(&archive_path, &extract_dir)?;
    if let Err(err) = unpack_res {
        return Err(StepError::Assertion(format!(
            "unpacking external-asset bundle failed: {}",
            err.message
        )));
    }
    let manifest_path = extract_dir.join("project.chip.toml");
    let open_res = world.driver.open_project_file(&manifest_path)?;
    world.mark_driver_exercised();
    match open_res {
        DriverProjectOpenOutcome::Loaded(proj) => {
            world.project_state.p44_m4.external_optin_loaded_project = Some(*proj);
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "opening unpacked opt-in external-asset project failed: {other:?}"
        ))),
    }
}

fn then_external_asset_optin_loads_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_state
        .p44_m4
        .external_optin_loaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("external_optin_loaded_project".to_string()))?;
    if proj.project_name != "External Asset Job" || proj.models.len() != 1 {
        return Err(StepError::Assertion(format!(
            "unpacked opt-in project mismatch: name='{}' models={}",
            proj.project_name,
            proj.models.len()
        )));
    }
    Ok(())
}

// ── Built-in sample & tutorial catalog coverage (`H11` — 100% honest, zero silent skips) ─────────

fn sample_ids_for_category(category: SampleCategoryKind) -> &'static [SampleId] {
    match category {
        SampleCategoryKind::Milling2d => &[
            SampleId::Pure2dRouterPanel,
            SampleId::MachinedPlate,
            SampleId::MultiFeatureBracket,
            SampleId::CamTortureBlock,
            SampleId::AdaptiveRestDemo,
            SampleId::RevisionDemoV1,
            SampleId::ThreadMillManifold,
            SampleId::FeedOptPocket,
            SampleId::DovetailRailKeyway,
            SampleId::ReachMeasureBosses,
            SampleId::Aluminum6063DeepBore,
        ],
        SampleCategoryKind::Surfacing3d => &[
            SampleId::SculptedMeshDome,
            SampleId::ReliefWaveMesh,
            SampleId::UndercutAndDeburrBlock,
            SampleId::CurvedDeburr3D,
            SampleId::Mesh3mfBracket,
            SampleId::TripleHelixOverhang,
            SampleId::YupStlRescue,
        ],
        SampleCategoryKind::Rotary4Axis => &[
            SampleId::RotaryIndexedShaft,
            SampleId::RotaryHelicalFlute,
            SampleId::RotaryWrappedEngraving,
            SampleId::IndexedModelBounds,
            SampleId::RotaryCrankshaftFixture,
            SampleId::RotaryBAxisFixture,
        ],
        SampleCategoryKind::VcarveInlay => &[
            SampleId::VCarveSignAndInlay,
            SampleId::EngravedNameplate,
            SampleId::SvgBadgeSign,
        ],
        SampleCategoryKind::WorkholdingWizards => &[
            SampleId::TwoSidedViseWorkholding,
            SampleId::FlipJigSoftJaws,
            SampleId::KeepOutClamps,
            SampleId::FixturePlateDowelFlip,
            SampleId::MultiSetupOrientedStock,
        ],
    }
}

fn representative_sample_for_category(category: SampleCategoryKind) -> SampleId {
    match category {
        SampleCategoryKind::Milling2d => SampleId::Pure2dRouterPanel,
        SampleCategoryKind::Surfacing3d => SampleId::SculptedMeshDome,
        SampleCategoryKind::Rotary4Axis => SampleId::RotaryIndexedShaft,
        SampleCategoryKind::VcarveInlay => SampleId::VCarveSignAndInlay,
        SampleCategoryKind::WorkholdingWizards => SampleId::TwoSidedViseWorkholding,
    }
}

const ALL_TUTORIAL_SAMPLES: &[SampleId] = &[
    SampleId::TutorialVCarveMedial,
    SampleId::TutorialVCarveInlay,
    SampleId::TutorialFacing,
    SampleId::TutorialContour,
    SampleId::TutorialPocket,
    SampleId::TutorialDrillBore,
    SampleId::TutorialAdaptiveRest,
    SampleId::TutorialChamferTrace,
    SampleId::Tutorial3dAdaptiveWaterline,
    SampleId::Tutorial3dSurfaceFinishing,
    SampleId::TutorialRotaryAxialParallel,
    SampleId::TutorialIndexedStep,
    SampleId::TutorialRotary4AxisFlowline,
    SampleId::TutorialReloadV2,
    SampleId::TutorialOrientStl,
    SampleId::TutorialOrientStep,
    SampleId::TutorialDeburrBoss,
    SampleId::TutorialDeburrFlange,
];

fn given_builtin_sample_catalog_available(world: &mut BddWorld) -> Result<(), StepError> {
    if chip_demos::SAMPLE_CATALOG.is_empty() {
        return Err(StepError::Assertion(
            "built-in SAMPLE_CATALOG is empty".to_string(),
        ));
    }
    let st = &mut world.project_state.p44_m4;
    st.catalog_active = true;
    st.opened_samples.clear();
    st.sample_validation_reports.clear();
    st.sample_generated_op_counts.clear();
    world.nesting_patterns.sample_audit_records.clear();
    Ok(())
}

fn when_open_all_builtin_samples_in_category(
    world: &mut BddWorld,
    category: SampleCategoryKind,
) -> Result<(), StepError> {
    for &sample_id in sample_ids_for_category(category) {
        let loaded = world.driver.load_builtin_sample(sample_id)?;
        world.mark_driver_exercised();
        world
            .project_state
            .p44_m4
            .opened_samples
            .push((sample_id, loaded));
    }
    Ok(())
}

fn when_open_representative_builtin_sample_in_category(
    world: &mut BddWorld,
    category: SampleCategoryKind,
) -> Result<(), StepError> {
    let sample_id = representative_sample_for_category(category);
    let loaded = world.driver.load_builtin_sample(sample_id)?;
    world.mark_driver_exercised();
    world
        .project_state
        .p44_m4
        .opened_samples
        .push((sample_id, loaded));
    Ok(())
}

fn when_open_all_builtin_tutorials(world: &mut BddWorld) -> Result<(), StepError> {
    for &sample_id in ALL_TUTORIAL_SAMPLES {
        let loaded = world.driver.load_builtin_sample(sample_id)?;
        world.mark_driver_exercised();
        world
            .project_state
            .p44_m4
            .opened_samples
            .push((sample_id, loaded));
    }
    Ok(())
}

fn when_validate_opened_builtin_samples(world: &mut BddWorld) -> Result<(), StepError> {
    let count = world.project_state.p44_m4.opened_samples.len();
    if count == 0 {
        return Err(StepError::MissingState(
            "opened built-in sample projects".to_string(),
        ));
    }
    let mut combined = ProjectValidationReport::default();
    let mut per_sample = Vec::with_capacity(count);
    let mut audit_records = Vec::with_capacity(count);

    for idx in 0..count {
        let (slug, mut project, proj_dir, cad_doc, model_bytes, extra_files) = {
            let (sid, loaded) = &world.project_state.p44_m4.opened_samples[idx];
            (
                sid.spec().canonical_slug.to_string(),
                loaded.project.clone(),
                loaded.project_dir.clone(),
                loaded.cad_doc.clone(),
                loaded.model_bytes.clone(),
                loaded.extra_model_files.clone(),
            )
        };
        let model_ref = model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let cad_opt = cad_doc.has_3d_geometry().then_some(&cad_doc);
        let report = world.driver.validate_project(
            &project,
            proj_dir.as_deref(),
            cad_opt,
            model_ref,
            None,
        )?;
        world.mark_driver_exercised();
        for d in &report.diagnostics {
            combined.diagnostics.push(d.clone());
        }
        per_sample.push((slug.clone(), report));

        let mut audit_files = extra_files;
        if let Some((name, bytes)) = model_bytes {
            audit_files.insert(name, bytes);
        }
        let audit_out = world.driver.nesting_patterns_execute(
            &mut project,
            &audit_files,
            crate::driver::nesting_patterns_types::NestingPatternsRequest::AuditSample {
                slug,
                project_dir: proj_dir,
            },
        )?;
        if let crate::driver::nesting_patterns_types::NestingPatternsOutcome::SampleAudited(rec) =
            audit_out
        {
            audit_records.push(rec);
        }
    }

    world.project_state.p44_m4.sample_validation_reports = per_sample;
    world.nesting_patterns.sample_audit_records = audit_records;
    world.cam_2d.validation_report = Some(combined);
    Ok(())
}

fn when_generate_opened_builtin_samples(world: &mut BddWorld) -> Result<(), StepError> {
    let count = world.project_state.p44_m4.opened_samples.len();
    if count == 0 {
        return Err(StepError::MissingState(
            "opened built-in sample projects".to_string(),
        ));
    }
    let mut gen_counts = Vec::with_capacity(count);

    // Generate 100% of opened samples with ZERO silent skipping (`H11`).
    for idx in 0..count {
        let (slug, mut project, cad_doc, model_bytes, extra_files) = {
            let (sid, loaded) = &world.project_state.p44_m4.opened_samples[idx];
            (
                sid.spec().canonical_slug.to_string(),
                loaded.project.clone(),
                loaded.cad_doc.clone(),
                loaded.model_bytes.clone(),
                loaded.extra_model_files.clone(),
            )
        };
        let model_ref = model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let extra_ref = (!extra_files.is_empty()).then_some(&extra_files);
        let mut local_cache = chip_project::ToolpathCache::new(64);
        let outcome = world.driver.generate_project(DriverGenerateRequest {
            project: &mut project,
            cad_doc: &cad_doc,
            cad_revision: 1,
            cache: &mut local_cache,
            model_bytes: model_ref,
            extra_model_files: extra_ref,
            setup_filter: None,
            op_filter: None,
        })?;
        world.mark_driver_exercised();

        if !outcome.is_ok() {
            return Err(StepError::Assertion(format!(
                "built-in sample '{slug}' failed toolpath generation: {:?}",
                outcome.errors
            )));
        }
        let mut direct_tps = std::collections::BTreeMap::new();
        for (_, op_id, tp) in &outcome.generated {
            direct_tps.insert(op_id.clone(), std::sync::Arc::clone(tp));
        }
        let qctx = chip_project::QueryContext::empty()
            .with_primary_cad(&cad_doc)
            .with_toolpath_cache(&local_cache, 1)
            .with_direct_toolpaths(&direct_tps);
        let session = chip_project::ProjectSession::new(project.clone());
        let mut non_empty_count = 0usize;
        for setup_idx in 0..project.setups.len() {
            if let Ok(chip_project::QueryOutcome::ToolpathSummary(rep)) = session.query(
                chip_project::ProjectQuery::InspectToolpathSummary {
                    setup_idx,
                    op_idx: None,
                },
                &qctx,
            ) {
                non_empty_count += rep
                    .operations
                    .iter()
                    .filter(|o| o.segment_count > 0)
                    .count();
            }
        }
        if non_empty_count == 0 {
            return Err(StepError::Assertion(format!(
                "built-in sample '{slug}' generated 0 non-empty toolpaths"
            )));
        }
        gen_counts.push((slug, non_empty_count));
    }

    world.project_state.p44_m4.sample_generated_op_counts = gen_counts;
    Ok(())
}

/// Verifies every opened built-in sample project has a validation report with zero errors (`H11`).
pub fn verify_all_opened_samples_validated_zero_errors(
    opened_count: usize,
    reports: &[(String, ProjectValidationReport)],
) -> Result<(), StepError> {
    if opened_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 opened built-in sample project, got 0".to_string(),
        ));
    }
    if reports.len() != opened_count {
        return Err(StepError::Assertion(format!(
            "H11 integrity failure: opened {opened_count} built-in sample(s), but only {} were validated",
            reports.len()
        )));
    }
    for (slug, report) in reports {
        if !report.is_valid() {
            return Err(StepError::Assertion(format!(
                "built-in sample '{slug}' failed validation with {} error(s): {:?}",
                report.error_count(),
                report.diagnostics
            )));
        }
    }
    Ok(())
}

fn then_every_opened_sample_validates_zero_errors(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.project_state.p44_m4;
    verify_all_opened_samples_validated_zero_errors(
        st.opened_samples.len(),
        &st.sample_validation_reports,
    )
}

/// Verifies every single opened built-in sample project was generated (ZERO silent skips) and
/// produced `>= 1` non-empty toolpath (`H11`).
pub fn verify_all_opened_samples_generated(
    opened_count: usize,
    generated_counts: &[(String, usize)],
) -> Result<(), StepError> {
    if opened_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 opened built-in sample project, got 0".to_string(),
        ));
    }
    if generated_counts.len() != opened_count {
        return Err(StepError::Assertion(format!(
            "H11 integrity failure: opened {opened_count} built-in sample(s), but only {} were generated (silent skipping is forbidden)",
            generated_counts.len()
        )));
    }
    for (slug, op_cnt) in generated_counts {
        if *op_cnt == 0 {
            return Err(StepError::Assertion(format!(
                "built-in sample '{slug}' produced 0 valid toolpaths"
            )));
        }
    }
    Ok(())
}

fn then_every_opened_sample_generates_valid_toolpaths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.project_state.p44_m4;
    verify_all_opened_samples_generated(st.opened_samples.len(), &st.sample_generated_op_counts)
}

fn then_every_opened_tutorial_preserves_config(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.project_state.p44_m4;
    if st.opened_samples.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 tutorial projects (2D and 3D), got {}",
            st.opened_samples.len()
        )));
    }
    let mut saw_2d = false;
    let mut saw_3d = false;
    for (sid, loaded) in &st.opened_samples {
        let slug = sid.spec().canonical_slug;
        if loaded.project.setups.is_empty() {
            return Err(StepError::Assertion(format!(
                "tutorial '{slug}' has zero setups"
            )));
        }
        if loaded.project.tools.is_empty() {
            return Err(StepError::Assertion(format!(
                "tutorial '{slug}' has zero tools"
            )));
        }
        let op_count: usize = loaded
            .project
            .setups
            .iter()
            .map(|s| s.operations.len())
            .sum();
        let is_bare_cad_starter = matches!(
            sid,
            SampleId::TutorialDeburrBoss
                | SampleId::TutorialDeburrFlange
                | SampleId::TutorialOrientStl
                | SampleId::TutorialOrientStep
                | SampleId::TutorialReloadV2
        );
        if op_count == 0 && !is_bare_cad_starter {
            return Err(StepError::Assertion(format!(
                "tutorial '{slug}' has zero operations"
            )));
        }
        if loaded.cad_doc.has_3d_geometry() {
            saw_3d = true;
        } else {
            saw_2d = true;
        }
    }
    if !(saw_2d && saw_3d) {
        return Err(StepError::Assertion(format!(
            "expected both 2D and 3D tutorial projects covered (saw_2d={saw_2d}, saw_3d={saw_3d})"
        )));
    }
    Ok(())
}
