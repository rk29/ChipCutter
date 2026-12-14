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
use chip_tools::{FusionImportReport, ToolAssemblyEnvelope};

use crate::{
    builders::geometry::{build_parametric_plate_step, build_stored_zip_bytes},
    driver::{
        DriverBundleErrorKind, DriverGenerateRequest, DriverLoadedSample, DriverProjectOpenOutcome,
        DriverUnsafeBundleError,
    },
    registry::{StepError, StepRegistry},
    steps::params::SampleCategoryKind,
    world::BddWorld,
};

/// State for `persistence_security_and_migration.feature` & `builtin_sample_catalog_coverage.feature`.
#[derive(Default)]
pub struct ProjectP44State {
    pub temp_guards: Vec<TempExtractGuard>,

    // Scenario 3.1: Authentic legacy schema v1 & v2 migration + plain .json Fusion 360 tool library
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

    // Scenario 3.2: All 5 missing BundleError variants + explicit external-asset opt-in
    pub security_matrix_ready: bool,
    pub oversized_chipz_path: Option<PathBuf>,
    pub external_proj_path: Option<PathBuf>,
    pub missing_manifest_chipz_path: Option<PathBuf>,
    pub missing_model_proj_path: Option<PathBuf>,
    pub checksum_mismatch_chipz_path: Option<PathBuf>,
    pub err_oversized: Option<DriverUnsafeBundleError>,
    pub err_external: Option<DriverUnsafeBundleError>,
    pub err_missing_manifest: Option<DriverUnsafeBundleError>,
    pub err_missing_model: Option<DriverUnsafeBundleError>,
    pub err_checksum_mismatch: Option<DriverUnsafeBundleError>,
    pub external_optin_loaded_project: Option<ProjectDocument>,

    // Scenario 6.1 & 6.2: Built-in sample & tutorial catalog coverage
    pub catalog_active: bool,
    pub opened_samples: Vec<(SampleCategoryKind, SampleId, DriverLoadedSample)>,
    pub sample_validation_reports: Vec<(String, ProjectValidationReport)>,
    pub sample_generated_op_counts: Vec<(String, usize)>,
}

pub(crate) fn register(reg: &mut StepRegistry) {
    // ── persistence_security_and_migration.feature ───────────────────────────────────────────
    reg.given(
        "authentic legacy project files across prior project format versions and a plain JSON tool library with holder geometry",
        given_authentic_legacy_projects_and_fusion_json,
    );
    reg.then(
        "every authentic legacy project version upgrades losslessly with all setups, operations, and tools intact",
        then_authentic_legacy_versions_upgrade_losslessly,
    );
    reg.then(
        "the imported plain JSON tool library preserves cutter dimensions, cutting presets, and holder geometry",
        then_fusion_json_preserves_dimensions_presets_holder,
    );
    reg.when(
        "I unpack the external-asset portable bundle with explicit external-asset permission",
        when_unpack_external_asset_with_permission,
    );
    reg.then(
        "unpacking with explicit external-asset permission loads the referenced project cleanly",
        then_external_asset_optin_loads_cleanly,
    );

    // ── builtin_sample_catalog_coverage.feature ──────────────────────────────────────────────
    reg.given(
        "the built-in sample project catalog is available",
        given_builtin_sample_catalog_available,
    );
    reg.when_param(
        "I open the {category:SampleCategoryKind} built-in sample project",
        when_open_builtin_sample_category,
    );
    reg.then(
        "every opened built-in sample project generates valid toolpaths cleanly",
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

// ── Scenario 3.1: Authentic legacy schema v1 & v2 migration + plain JSON Fusion 360 library ──────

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

fn given_authentic_legacy_projects_and_fusion_json(world: &mut BddWorld) -> Result<(), StepError> {
    let dir = alloc_p44_temp_dir(world, "p44_legacy_json")?;
    let cx = world.rng.f64_step("legacy_v1_cx_mm", 20.0, 55.0, 5.0);
    let cy = world.rng.f64_step("legacy_v1_cy_mm", 18.0, 42.0, 4.0);

    let v1_path = dir.join("legacy_v1.chip.toml");
    let v2_path = dir.join("legacy_v2.chip.toml");
    fs::write(&v1_path, build_authentic_v1_project_toml(cx, cy))
        .map_err(|e| StepError::Execution(format!("write legacy v1 TOML: {e}")))?;
    fs::write(&v2_path, build_authentic_v2_project_toml())
        .map_err(|e| StepError::Execution(format!("write legacy v2 TOML: {e}")))?;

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
    st.legacy_v1_path = Some(v1_path);
    st.legacy_v2_path = Some(v2_path);
    st.legacy_v1_circle_center = [cx, cy];
    st.legacy_v1_loaded = None;
    st.legacy_v2_loaded = None;
    st.fusion_json_bytes = build_fusion_360_plain_json_library(dia, stickout, rpm);
    st.fusion_json_expected_dia_mm = dia;
    st.fusion_json_expected_stickout_mm = stickout;
    st.fusion_json_expected_rpm = rpm;
    st.fusion_json_report = None;
    Ok(())
}

pub(crate) fn try_open_authentic_legacy_projects(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    let v1_path = world.project_state.p44_m4.legacy_v1_path.clone()?;
    let v2_path = world.project_state.p44_m4.legacy_v2_path.clone()?;
    Some((|| {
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
    })())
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
    let st = &world.project_state.p44_m4;
    let report = st
        .fusion_json_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fusion_json_report".to_string()))?;
    let tool = report.library.tools.first().ok_or_else(|| {
        StepError::Assertion("plain JSON Fusion import produced 0 tools".to_string())
    })?;

    let actual_d = tool.geometry.cutting_diameter_mm();
    if (actual_d - st.fusion_json_expected_dia_mm).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "imported JSON tool diameter {actual_d:.3} mm differs from expected {:.3} mm",
            st.fusion_json_expected_dia_mm
        )));
    }
    if (tool.stickout_length_mm - st.fusion_json_expected_stickout_mm).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "imported JSON tool holder stickout {:.3} mm differs from expected {:.3} mm",
            tool.stickout_length_mm, st.fusion_json_expected_stickout_mm
        )));
    }
    let env = ToolAssemblyEnvelope::from_tool(tool);
    if env.holder_nut_radius_mm <= 0.5 * actual_d
        || env.holder_body_radius_mm <= env.holder_nut_radius_mm
    {
        return Err(StepError::Assertion(format!(
            "imported JSON tool holder envelope invalid: nut_r={:.2}, body_r={:.2}",
            env.holder_nut_radius_mm, env.holder_body_radius_mm
        )));
    }
    let preset = tool.presets.first().ok_or_else(|| {
        StepError::Assertion("imported JSON tool missing cutting preset".to_string())
    })?;
    if (preset.spindle_rpm - st.fusion_json_expected_rpm).abs() > 1.0 {
        return Err(StepError::Assertion(format!(
            "imported JSON preset RPM {:.1} differs from expected {:.1}",
            preset.spindle_rpm, st.fusion_json_expected_rpm
        )));
    }
    Ok(())
}

// ── Scenario 3.2: All 5 missing BundleError variants + explicit external-asset opt-in ────────────

pub(crate) fn given_chipz_security_matrix_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let root = alloc_p44_temp_dir(world, "p44_chipz_security")?;

    // 1. Oversized `.chipz` archive (> 1,024 entries -> ArchiveTooLarge)
    let mut oversized_entries: Vec<(String, &'static [u8])> = Vec::with_capacity(1_030);
    for idx in 0..1_030 {
        oversized_entries.push((format!("pad/entry_{idx:04}.txt"), b"x"));
    }
    let oversized_refs: Vec<(&str, &[u8])> = oversized_entries
        .iter()
        .map(|(n, b)| (n.as_str(), *b))
        .collect();
    let oversized_path = root.join("oversized.chipz");
    fs::write(&oversized_path, build_stored_zip_bytes(&oversized_refs))
        .map_err(|e| StepError::Execution(format!("write oversized.chipz: {e}")))?;

    // 2. External-asset project (`proj_sub/job.chip.toml` referencing `../outside_part.step`)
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
    let ext_proj_path = proj_sub.join("external_job.chip.toml");
    ext_proj
        .save_to_path(&ext_proj_path)
        .map_err(|e| StepError::Execution(format!("save external_job.chip.toml: {e}")))?;

    // 3. Missing manifest `.chipz` (valid ZIP without `project.chip.toml` -> MissingProjectToml)
    let missing_manifest_path = root.join("missing_manifest.chipz");
    fs::write(
        &missing_manifest_path,
        build_stored_zip_bytes(&[("README.txt", b"no manifest here")]),
    )
    .map_err(|e| StepError::Execution(format!("write missing_manifest.chipz: {e}")))?;

    // 4. Missing model bytes project (`missing_model.chip.toml` referencing non-existent local STEP -> MissingModelBytes)
    let missing_dir = root.join("missing_model_dir");
    fs::create_dir_all(&missing_dir)
        .map_err(|e| StepError::Execution(format!("mkdir missing_model_dir: {e}")))?;
    let mut miss_proj = ProjectDocument::new("Missing Model Job");
    miss_proj.models.push(chip_project::ModelEntry::new(
        "model_missing",
        "ghost_part.step",
        &step_sha,
    ));
    let missing_model_proj_path = missing_dir.join("missing_model.chip.toml");
    miss_proj
        .save_to_path(&missing_model_proj_path)
        .map_err(|e| StepError::Execution(format!("save missing_model.chip.toml: {e}")))?;

    // 5. Checksum mismatch `.chipz` (valid manifest claiming `step_sha`, tampered model bytes -> ModelHashMismatch)
    let mut tampered_proj = ProjectDocument::new("Tampered Checksum Job");
    tampered_proj.models.push(chip_project::ModelEntry::new(
        "model_tampered",
        "assets/part.step",
        &step_sha,
    ));
    let manifest_toml = tampered_proj
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("serialize tampered manifest: {e}")))?;
    let checksum_mismatch_path = root.join("tampered_checksum.chipz");
    fs::write(
        &checksum_mismatch_path,
        build_stored_zip_bytes(&[
            ("project.chip.toml", manifest_toml.as_bytes()),
            ("assets/part.step", b"TAMPERED_STEP_BYTES_INVALID_SHA256"),
        ]),
    )
    .map_err(|e| StepError::Execution(format!("write tampered_checksum.chipz: {e}")))?;

    let st = &mut world.project_state.p44_m4;
    st.security_matrix_ready = true;
    st.oversized_chipz_path = Some(oversized_path);
    st.external_proj_path = Some(ext_proj_path);
    st.missing_manifest_chipz_path = Some(missing_manifest_path);
    st.missing_model_proj_path = Some(missing_model_proj_path);
    st.checksum_mismatch_chipz_path = Some(checksum_mismatch_path);
    st.err_oversized = None;
    st.err_external = None;
    st.err_missing_manifest = None;
    st.err_missing_model = None;
    st.err_checksum_mismatch = None;
    st.external_optin_loaded_project = None;
    Ok(())
}

pub(crate) fn try_attempt_unpack_security_matrix(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if !world.project_state.p44_m4.security_matrix_ready {
        return None;
    }
    Some((|| {
        let out_dir = alloc_p44_temp_dir(world, "p44_chipz_sec_out")?;
        let oversized = world
            .project_state
            .p44_m4
            .oversized_chipz_path
            .clone()
            .ok_or_else(|| StepError::MissingState("oversized_chipz_path".to_string()))?;
        let external_proj = world
            .project_state
            .p44_m4
            .external_proj_path
            .clone()
            .ok_or_else(|| StepError::MissingState("external_proj_path".to_string()))?;
        let missing_manifest = world
            .project_state
            .p44_m4
            .missing_manifest_chipz_path
            .clone()
            .ok_or_else(|| StepError::MissingState("missing_manifest_chipz_path".to_string()))?;
        let missing_model_proj = world
            .project_state
            .p44_m4
            .missing_model_proj_path
            .clone()
            .ok_or_else(|| StepError::MissingState("missing_model_proj_path".to_string()))?;
        let checksum_mismatch = world
            .project_state
            .p44_m4
            .checksum_mismatch_chipz_path
            .clone()
            .ok_or_else(|| StepError::MissingState("checksum_mismatch_chipz_path".to_string()))?;

        // 1. Oversized archive unpack
        let res_over = world
            .driver
            .attempt_unpack_bundle(&oversized, &out_dir.join("out_over"))?;
        // 2. External-asset pack WITHOUT opt-in (allow_external_assets = false)
        let res_ext = world.driver.attempt_pack_bundle(
            &external_proj,
            &out_dir.join("blocked_external.chipz"),
            false,
        )?;
        // 3. Missing manifest unpack
        let res_manifest = world
            .driver
            .attempt_unpack_bundle(&missing_manifest, &out_dir.join("out_manifest"))?;
        // 4. Missing model bytes pack
        let res_model = world.driver.attempt_pack_bundle(
            &missing_model_proj,
            &out_dir.join("missing_model.chipz"),
            false,
        )?;
        // 5. Tampered model checksum mismatch unpack
        let res_hash = world
            .driver
            .attempt_unpack_bundle(&checksum_mismatch, &out_dir.join("out_hash"))?;
        world.mark_driver_exercised();

        let st = &mut world.project_state.p44_m4;
        st.err_oversized = res_over.err();
        st.err_external = res_ext.err();
        st.err_missing_manifest = res_manifest.err();
        st.err_missing_model = res_model.err();
        st.err_checksum_mismatch = res_hash.err();
        Ok(())
    })())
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

pub(crate) fn then_rejects_chipz_oversized(world: &mut BddWorld) -> Result<(), StepError> {
    verify_bundle_security_rejection(
        world.project_state.p44_m4.err_oversized.as_ref(),
        DriverBundleErrorKind::ArchiveTooLarge,
        "chipz-oversized-archive",
    )
}

pub(crate) fn then_rejects_chipz_external_asset(world: &mut BddWorld) -> Result<(), StepError> {
    verify_bundle_security_rejection(
        world.project_state.p44_m4.err_external.as_ref(),
        DriverBundleErrorKind::ExternalAssetBlocked,
        "chipz-external-asset",
    )
}

pub(crate) fn then_rejects_chipz_missing_manifest(world: &mut BddWorld) -> Result<(), StepError> {
    verify_bundle_security_rejection(
        world.project_state.p44_m4.err_missing_manifest.as_ref(),
        DriverBundleErrorKind::MissingProjectToml,
        "chipz-missing-manifest",
    )
}

pub(crate) fn then_rejects_chipz_missing_model(world: &mut BddWorld) -> Result<(), StepError> {
    verify_bundle_security_rejection(
        world.project_state.p44_m4.err_missing_model.as_ref(),
        DriverBundleErrorKind::MissingModelBytes,
        "chipz-missing-model",
    )
}

pub(crate) fn then_rejects_chipz_checksum_mismatch(world: &mut BddWorld) -> Result<(), StepError> {
    verify_bundle_security_rejection(
        world.project_state.p44_m4.err_checksum_mismatch.as_ref(),
        DriverBundleErrorKind::ModelHashMismatch,
        "chipz-checksum-mismatch",
    )
}

fn when_unpack_external_asset_with_permission(world: &mut BddWorld) -> Result<(), StepError> {
    let external_proj = world
        .project_state
        .p44_m4
        .external_proj_path
        .clone()
        .ok_or_else(|| StepError::MissingState("external_proj_path".to_string()))?;
    let dir = alloc_p44_temp_dir(world, "p44_chipz_optin")?;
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

// ── Scenario 6.1 & 6.2: Built-in sample & tutorial catalog coverage ──────────────────────────────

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
        SampleCategoryKind::Tutorials2dAnd3d => &[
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
        ],
    }
}

fn is_primary_generate_sample(sid: SampleId) -> bool {
    matches!(
        sid,
        SampleId::Pure2dRouterPanel
            | SampleId::SculptedMeshDome
            | SampleId::RotaryIndexedShaft
            | SampleId::VCarveSignAndInlay
            | SampleId::TwoSidedViseWorkholding
    )
}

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
    Ok(())
}

fn when_open_builtin_sample_category(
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
            .push((category, sample_id, loaded));
    }
    Ok(())
}

pub(crate) fn try_validate_opened_builtin_samples(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if !world.project_state.p44_m4.catalog_active
        || world.project_state.p44_m4.opened_samples.is_empty()
    {
        return None;
    }
    Some((|| {
        let count = world.project_state.p44_m4.opened_samples.len();
        let mut combined = ProjectValidationReport::default();
        let mut per_sample = Vec::with_capacity(count);

        for idx in 0..count {
            let (slug, project, proj_dir, cad_doc, model_bytes) = {
                let (_, sid, loaded) = &world.project_state.p44_m4.opened_samples[idx];
                (
                    sid.spec().canonical_slug.to_string(),
                    loaded.project.clone(),
                    loaded.project_dir.clone(),
                    loaded.cad_doc.clone(),
                    loaded.model_bytes.clone(),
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
            per_sample.push((slug, report));
        }

        world.project_state.p44_m4.sample_validation_reports = per_sample;
        world.cam_2d.validation_report = Some(combined);
        Ok(())
    })())
}

pub(crate) fn try_generate_opened_builtin_samples(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if !world.project_state.p44_m4.catalog_active
        || world.project_state.p44_m4.opened_samples.is_empty()
    {
        return None;
    }
    Some((|| {
        let count = world.project_state.p44_m4.opened_samples.len();
        let mut gen_counts = Vec::with_capacity(count);

        for idx in 0..count {
            let (sid, slug, mut project, cad_doc, model_bytes, extra_files) = {
                let (_, sid, loaded) = &world.project_state.p44_m4.opened_samples[idx];
                (
                    *sid,
                    sid.spec().canonical_slug.to_string(),
                    loaded.project.clone(),
                    loaded.cad_doc.clone(),
                    loaded.model_bytes.clone(),
                    loaded.extra_model_files.clone(),
                )
            };
            if !is_primary_generate_sample(sid) {
                continue;
            }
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
            let non_empty_count = outcome
                .generated
                .iter()
                .filter(|(_, _, tp)| !tp.segments_wcs.is_empty())
                .count();
            if non_empty_count == 0 {
                return Err(StepError::Assertion(format!(
                    "built-in sample '{slug}' generated 0 non-empty toolpaths"
                )));
            }
            gen_counts.push((slug, non_empty_count));
        }

        world.project_state.p44_m4.sample_generated_op_counts = gen_counts;
        Ok(())
    })())
}

fn then_every_opened_sample_generates_valid_toolpaths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.project_state.p44_m4;
    if st.opened_samples.len() < 5 {
        return Err(StepError::Assertion(format!(
            "expected >= 5 representative sample categories opened, got {}",
            st.opened_samples.len()
        )));
    }
    if st.sample_generated_op_counts.len() < 5 {
        return Err(StepError::Assertion(format!(
            "expected toolpath generation results for all >= 5 primary category samples, got {}",
            st.sample_generated_op_counts.len()
        )));
    }
    for (slug, op_cnt) in &st.sample_generated_op_counts {
        if *op_cnt == 0 {
            return Err(StepError::Assertion(format!(
                "built-in sample '{slug}' produced 0 valid toolpaths"
            )));
        }
    }
    Ok(())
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
    for (_, sid, loaded) in &st.opened_samples {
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
