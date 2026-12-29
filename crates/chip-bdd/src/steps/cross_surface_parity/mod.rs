//! Phase 50 (`p50-m6`) 4-driver BDD steps for SSOT consolidation regression parity across:
//! - `behavior/simulation/tool_holder_envelope_parity.feature`
//! - `behavior/post/gcode_header_roundtrip_parity.feature`
//! - `behavior/setups/placement_and_rotary_bounds_parity.feature`
//! - `behavior/cam/cutter_defaults_and_parser_parity.feature`
//! - `behavior/project/catalog_limits_and_workholding_parity.feature`
//!
//! Routes 100% through `world.driver` (`BddDriver`) with zero direct GUI/crate bypasses and
//! records key observed values via `world.record_observation(...)` for failure diagnostics.

use chip_cad::load_model_bytes_cad_doc;
use chip_cl::WorkOffsetSlot;
use chip_fixtures::sample_machined_plate_step;
use chip_project::{ModelEntry, ModelRole, compute_sha256_hex};
use chip_tools::{CoolantMode, CuttingPreset, SurfaceSpeedPresetSpec, Tool};

use crate::{
    builders::tools::flat_endmill,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Feature 1: Tool Holder Envelope Parity (CPU/GPU 6-backend + oriented 3+1) ────────────────
    reg.given_template(
        "a tall-walled-pocket 3D model with surrounding wall height {wall_height:VarNum} mm above stickout",
        given_tall_walled_pocket_model,
    );
    reg.given_param(
        "a setup configured for {mode:HolderBaseSimMode} stock simulation with a flat-endmill cutter",
        given_setup_for_holder_sim_mode,
    );
    reg.given(
        "an operation whose upper holder cone encroaches into the tall surrounding wall",
        given_operation_encroaching_upper_holder_cone,
    );
    reg.then_param(
        "{mode:HolderSimMode} stock simulation reports a critical holder-collision diagnostic",
        then_holder_sim_reports_critical_holder_collision,
    );
    reg.given_template(
        "a 4th-axis indexed setup with an overhead obstruction {extra_height:VarNum} mm above cutter stickout",
        given_4th_axis_indexed_setup_with_overhead_obstruction,
    );
    reg.given(
        "an indexed-3plus1 operation whose upper holder body contacts the overhead obstruction",
        given_indexed_3plus1_holder_body_operation,
    );

    // ── Feature 2: G-Code Header Schema & Lossless Backplot Round-Trips ──────────────────────────
    reg.given_template(
        "a 3-axis setup with a {cutter:SpecialtyCutterKind} cutter of diameter {dia:VarNum} mm",
        given_3axis_setup_with_specialty_cutter,
    );
    reg.given(
        "a compatible cutting operation with generated toolpaths",
        given_compatible_specialty_op_generated,
    );
    reg.when(
        "I run standalone G-code backplot verification on the posted program",
        when_run_backplot_on_posted_program,
    );
    reg.then_param(
        "the resolved backplot cutter has kind {cutter:SpecialtyCutterKind}",
        then_backplot_cutter_has_kind,
    );
    reg.then_template(
        "the resolved backplot cutter has cutting diameter {dia:VarNum} mm within 0.01 mm",
        then_backplot_cutter_has_diameter,
    );
    reg.given_template(
        "a 3-axis setup with fixed rectangular stock of {stock_x_in:VarNum} inches by {stock_y_in:VarNum} inches",
        given_3axis_setup_with_inch_stock,
    );
    reg.given(
        "an inch-output post-processor profile with generated toolpaths",
        given_inch_post_profile_with_generated_toolpaths,
    );
    reg.then_template(
        "standalone backplot extracts stock width {stock_x_in:VarNum} inches and depth {stock_y_in:VarNum} inches within 0.01 mm",
        then_backplot_extracts_inch_stock_dims,
    );
    reg.then(
        "standalone backplot extracts safe clearance and retract Z heights matching the posted inch header within 0.01 mm",
        then_backplot_extracts_inch_safe_z,
    );
    reg.given(
        "a 3-axis setup with a modular fixture plate and an anchored dowel datum pin",
        given_3axis_setup_with_plate_and_datum_pin,
    );
    reg.given(
        "a 2d-pocket operation with generated toolpaths",
        given_2d_pocket_with_generated_toolpaths,
    );
    reg.then(
        "the posted G-code header contains exactly 1 WCS Zero comment line",
        then_posted_header_has_single_wcs_zero_line,
    );
    reg.then(
        "standalone backplot preserves the datum-pin WCS Zero header description",
        then_backplot_preserves_datum_pin_wcs_zero,
    );

    // ── Feature 3: Explicit Multi-Part Placements Exclusion Parity ───────────────────────────────
    reg.given(
        "a multi-model project whose active setup has explicit part placements for the first model",
        given_multimodel_project_with_explicit_first_placement,
    );
    reg.when(
        "I import a second part model into the project",
        when_import_second_part_model,
    );
    reg.then(
        "effective setup part resolution marks the second part model as excluded",
        then_effective_resolution_marks_second_excluded,
    );
    reg.then(
        "the setup part placement list shows the second part model as excluded",
        then_placement_list_shows_second_excluded,
    );

    // ── Feature 4: Cutter Defaults & Unified CLI/MCP Domain Parsers ──────────────────────────────
    reg.when_template(
        "I add a default {cutter:DefaultCutterKind} cutter of diameter {dia:VarNum} mm",
        when_add_default_cutter,
    );
    reg.then_param(
        "the added project tool has cutter kind {cutter:DefaultCutterKind}",
        then_added_tool_has_cutter_kind,
    );
    reg.then_template(
        "the added project tool has cutting diameter {dia:VarNum} mm within 0.01 mm",
        then_added_tool_has_diameter,
    );
    reg.then(
        "tool validation accepts the added project tool with zero errors",
        then_tool_validation_accepts_added_tool,
    );
    reg.then_template(
        "the added project tool corner radius is strictly less than half of {micro_dia:VarNum} mm",
        then_added_micro_bull_nose_corner_radius_valid,
    );
    reg.given_param(
        "a setup containing a {strategy:StepoverStrategyKind} operation",
        given_setup_containing_stepover_strategy,
    );
    reg.when_template(
        "I set the operation stepover to {stepover:VarNum} mm",
        when_set_operation_stepover,
    );
    reg.then_template(
        "the {strategy:StepoverStrategyKind} operation records effective stepover {stepover:VarNum} mm within 0.01 mm",
        then_operation_records_effective_stepover,
    );
    reg.given(
        "a setup with a 2d-pocket operation",
        given_setup_with_2d_pocket_op,
    );
    reg.when_param(
        "I submit an invalid {input_kind:InvalidCamParamKind} parameter value",
        when_submit_invalid_param,
    );
    reg.then_template(
        "parameter validation rejects the invalid {input_kind:InvalidCamParamKind} input with a {error_kind:InvalidCamParamKind} parse error",
        then_param_validation_rejects_parse_error,
    );

    // ── Feature 5: Sample Catalog Slugs, Machine Limits, & Workholding Parity ────────────────────
    reg.when(
        "I query all canonical built-in sample slugs and legacy aliases",
        when_query_sample_catalog_slugs,
    );
    reg.then(
        "every gallery sample resolves to a unique canonical catalog entry with zero slug drift",
        then_gallery_samples_resolve_with_zero_drift,
    );
    reg.given(
        "a 3-axis setup whose toolpath exceeds machine X travel and maximum spindle RPM",
        given_setup_exceeding_machine_travel_and_rpm,
    );
    reg.given(
        "toolpaths have been generated and posted for the setup",
        given_toolpaths_generated_and_posted,
    );
    reg.when(
        "I run standalone G-code backplot verification against the same machine profile",
        when_run_backplot_against_same_machine,
    );
    reg.then(
        "project validation reports machine travel-limit and spindle-rpm-limit warnings",
        then_project_validation_reports_travel_and_rpm_warnings,
    );
    reg.then(
        "standalone backplot reports matching machine travel-limit and spindle-rpm-limit warnings",
        then_backplot_reports_matching_travel_and_rpm_warnings,
    );
    reg.when(
        "I duplicate the 1-2-3 setup block fixture",
        when_duplicate_block123_fixture,
    );
    reg.then(
        "the setup contains 2 setup-blocks-1-2-3 fixtures",
        then_setup_contains_two_block123_fixtures,
    );
    reg.then(
        "the duplicated 1-2-3 setup block is offset along X clear of the original block by at least 10 mm",
        then_duplicated_block123_offset_clear_by_10mm,
    );
    reg.given(
        "a 3-axis setup with a modular fixture plate",
        given_3axis_setup_with_modular_plate,
    );
    reg.when(
        "I add a fixture-plate clamp with an out-of-range nose overhang",
        when_add_out_of_range_plate_clamp,
    );
    reg.then(
        "project validation reports a fixture-clamp-overhang-out-of-range setup error",
        then_validation_reports_clamp_overhang_error,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Helpers
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn sample_plate_bytes_and_doc() -> Result<(Vec<u8>, chip_cad::CadDocument), StepError> {
    let text = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("generate sample machined plate STEP: {e}")))?;
    let bytes = text.into_bytes();
    let doc = load_model_bytes_cad_doc("p50_plate.step", &bytes, None)
        .map_err(|e| StepError::Execution(format!("load sample plate STEP: {e}")))?;
    Ok((bytes, doc))
}

fn attach_pure_2d_project(world: &mut BddWorld, name: &str) {
    world.reset_contextual_project();
    let mut project = world.edit_contextual_project();
    project.project_name = name.to_string();
    let mut setup = chip_cam::Setup::new("p50_setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    project.setups.push(setup);
    drop(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.set_active_setup(0);
}

fn attach_plate_project(world: &mut BddWorld, name: &str) -> Result<String, StepError> {
    let (bytes, doc) = sample_plate_bytes_and_doc()?;
    let sha256 = compute_sha256_hex(&bytes);
    world.reset_contextual_project();
    let mut project = world.edit_contextual_project();
    project.project_name = name.to_string();
    let model_id = "p50_plate_model".to_string();
    project.models.push(ModelEntry {
        id: model_id.clone(),
        path: "p50_plate.step".to_string(),
        sha256,
        role: ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::default(),
    });
    let mut setup = chip_cam::Setup::new("p50_setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    project.setups.push(setup);
    drop(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("p50_plate.step", bytes);
    world.set_active_setup(0);
    Ok(model_id)
}

fn make_flat_tool_with_preset(id: &str, tool_number: u32, dia_mm: f64, stickout_mm: f64) -> Tool {
    flat_endmill(id, tool_number, dia_mm)
        .name(format!("T{tool_number} {dia_mm:.2}mm Flat Endmill"))
        .flutes(3)
        .flute_length(12.0)
        .stickout(stickout_mm)
        .overall_length(60.0)
        .shank_diameter(dia_mm)
        .coolant(CoolantMode::Flood)
        .with_preset(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "p50_al",
            name: "Aluminum",
            material: "Aluminum 6061",
            diameter_mm: dia_mm,
            flutes: 3,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: 2.0,
            default_stepover_mm: dia_mm * 0.45,
            coolant_override: Some(CoolantMode::Flood),
        }))
        .build()
}

mod backplot_parity;
mod catalog_machine_and_fixtures;
mod holder_collision;
mod placements_tools_and_params;

use backplot_parity::*;
use catalog_machine_and_fixtures::*;
use holder_collision::*;
use placements_tools_and_params::*;

#[cfg(test)]
pub use backplot_parity::{
    verify_backplot_cutter_diameter, verify_backplot_cutter_kind, verify_backplot_inch_safe_z,
    verify_backplot_inch_stock_dims, verify_backplot_preserves_datum_pin_wcs,
    verify_single_wcs_zero_header_line,
};
#[cfg(test)]
pub use catalog_machine_and_fixtures::{
    verify_backplot_travel_and_rpm_warnings, verify_block123_duplicate_offset_clear,
    verify_project_validation_travel_and_rpm_warnings, verify_sample_catalog_zero_slug_drift,
    verify_two_block123_fixtures, verify_validation_clamp_overhang_error,
};
#[cfg(test)]
pub use holder_collision::verify_sim_reports_critical_holder_collision;
#[cfg(test)]
pub use placements_tools_and_params::{
    verify_added_tool_cutter_kind, verify_added_tool_diameter, verify_effective_stepover_persisted,
    verify_invalid_param_rejected, verify_micro_bull_nose_corner_radius,
    verify_second_part_effective_excluded, verify_second_part_placement_list_excluded,
    verify_tool_validates_cleanly,
};
