//! Composable 4-driver BDD step bindings for `behavior/automation/cli_full_subcommand_parity.feature`
//! (`p44-m5`):
//! - Exercises all previously uncalled `chip-cli` leaf subcommands & flags end-to-end through real
//!   `chip_cli::run_from_args(...)` execution on `Cli` and `InProcess` drivers.
//! - Exercises equivalent domain workflows on `Mcp` and `Gui` drivers for shared project/setup/op/
//!   keepout/tool workflows, returning `StepError::NotApplicableToDriver` strictly for genuinely
//!   CLI-specific subcommands and flags (`0` `Not Yet Supported` across all 4 drivers).

mod op_keepout_crud;
mod project_setup_crud;
mod tools_crud;
mod workholding_verify_sim;

use std::path::{Path, PathBuf};

use chip_cli::CliRunOutput;
use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcId, JsonRpcRequest, McpDispatchOutcome, McpServer,
};
use chip_project::{
    ProjectDocument, TempExtractGuard, compute_sha256_hex, create_private_temp_extract_dir,
};
use serde_json::{Value, json};

use crate::{
    driver::DriverKind,
    registry::{StepError, StepRegistry},
    steps::params::CliWorkflowKind,
    world::BddWorld,
};

// ── Capture Structs (public for Rule 4 negative assertion unit tests) ────────────────────────────

/// Captured outcome of Scenario 1 (`project-and-setup-crud`).
#[derive(Debug, Clone, Default)]
pub struct ProjectSetupCrudCapture {
    pub machine_swapped_to: String,
    pub expected_machine_id: String,
    pub model_added_and_listed: bool,
    pub model_removed_cleanly: bool,
    pub setup_added_id: String,
    pub setup_duplicated_and_removed: bool,
    pub setup_reordered: bool,
    pub rotary_configured: bool,
    pub post_overridden_to: String,
    pub target_bodies_configured: bool,
    pub reloaded_machine_matches: bool,
    pub reloaded_setup_count: usize,
    pub expected_setup_count: usize,
}

/// Captured outcome of Scenario 2 (`op-and-keepout-crud`).
#[derive(Debug, Clone, Default)]
pub struct OpKeepoutCrudCapture {
    pub op_listed_and_inspected: bool,
    pub op_selection_updated: bool,
    pub op_suppress_unsuppress_roundtrip: bool,
    pub op_duplicated_reordered_removed: bool,
    pub keepout_added_and_listed: bool,
    pub keepout_edited_accurately: bool,
    pub keepout_linked_and_unlinked: bool,
    pub keepout_applied_to_setup: bool,
    pub temp_keepout_removed: bool,
}

/// Captured outcome of Scenario 3 (`tools-full-crud`).
#[derive(Debug, Clone, Default)]
pub struct ToolsFullCrudCapture {
    pub materials_listed_count: usize,
    pub tool_inspected: bool,
    pub tool_edited: bool,
    pub tool_duplicated: bool,
    pub preset_added_and_deleted: bool,
    pub in_use_remove_refused: bool,
    pub synced_from_machine: bool,
    pub unused_pruned_count: usize,
    pub forced_remove_succeeded: bool,
    pub forced_remove_detached_op: bool,
}

/// Captured outcome of Scenario 4 (`workholding-and-samples`).
#[derive(Debug, Clone, Default)]
pub struct WorkholdingSamplesCapture {
    pub custom_fixture_attached: bool,
    pub custom_fixture_listed: bool,
    pub custom_fixture_removed: bool,
    pub post_catalog_count: usize,
    pub post_inspected_grbl: bool,
    pub sample_step_generated: bool,
    pub sample_step_face_count: usize,
    pub sample_step_bounds_valid: bool,
}

/// Captured outcome of Scenario 5 (`verify-gcode-flags`).
#[derive(Debug, Clone, Default)]
pub struct VerifyGcodeFlagsCapture {
    pub valid_exit_zero: bool,
    pub valid_report_written: bool,
    pub valid_report_passed: bool,
    pub stock_stl_exported: bool,
    pub stock_stl_triangle_count: usize,
    pub tool_library_resolved: bool,
    pub target_comparison_ran: bool,
    pub units_fallback_inches_detected: bool,
    pub arc_ijk_absolute_passed: bool,
    pub strict_warning_exit_nonzero: bool,
    pub strict_crash_exit_nonzero: bool,
    pub strict_crash_critical_count: usize,
}

/// Captured outcome of Scenario 6 (`validate-sim-measure-flags`).
#[derive(Debug, Clone, Default)]
pub struct ValidateSimMeasureCapture {
    pub validate_generate_passed: bool,
    pub sim_benchmark_passed: bool,
    pub sim_benchmark_has_timing: bool,
    pub sim_stock_stl_exported: bool,
    pub sim_stock_stl_triangle_count: usize,
    pub measure_entities_hole_count: usize,
    pub measured_bore1_dia_mm: f64,
    pub expected_bore1_dia_mm: f64,
    pub measured_bore2_dia_mm: f64,
    pub expected_bore2_dia_mm: f64,
    pub measured_spacing_mm: f64,
    pub expected_spacing_mm: f64,
    pub sketch_cli_crud_passed: bool,
}

/// Mutable per-scenario state slot on [`BddWorld`] for `p44-m5`.
#[derive(Debug, Default)]
pub struct CliFullParityState {
    pub project_setup: Option<ProjectSetupCrudCapture>,
    pub op_keepout: Option<OpKeepoutCrudCapture>,
    pub tools_crud: Option<ToolsFullCrudCapture>,
    pub workholding_samples: Option<WorkholdingSamplesCapture>,
    pub verify_gcode: Option<VerifyGcodeFlagsCapture>,
    pub validate_sim_measure: Option<ValidateSimMeasureCapture>,
}

// ── Step Registration ────────────────────────────────────────────────────────────────────────────

/// Registers all `cli_full_subcommand_parity.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.when_param(
        "I run the {workflow:CliWorkflowKind} command-line workflow",
        when_run_cli_workflow,
    );

    reg.then(
        "the command-line project and setup management workflow persists every machine swap, model change, and setup edit cleanly",
        then_project_setup_workflow_persists_cleanly,
    );
    reg.then(
        "the command-line operation and keep-out management workflow updates operations and keep-out regions accurately",
        then_op_keepout_workflow_updates_accurately,
    );
    reg.then(
        "removing an in-use cutter is refused unless forced while tool edits, duplication, unused pruning, machine sync, preset management, and material listing succeed",
        then_tools_full_crud_succeeds,
    );
    reg.then(
        "the custom fixture model attaches and removes cleanly, available post-processors are listed, and the generated sample CAD part imports with valid bounds",
        then_workholding_and_samples_succeeds,
    );
    reg.then(
        "standalone command-line G-code verification writes the structured report and exported stock mesh for valid programs",
        then_verify_gcode_writes_report_and_mesh,
    );
    reg.then(
        "standalone command-line G-code verification exits with failure under strict mode when critical crashes are detected",
        then_verify_gcode_strict_crash_exits_failure,
    );
    reg.then(
        "command-line simulation benchmarking exports a valid stock mesh while entity measurement reports accurate dimensions",
        then_validate_sim_measure_succeeds,
    );
}

fn when_run_cli_workflow(world: &mut BddWorld, workflow: CliWorkflowKind) -> Result<(), StepError> {
    match workflow {
        CliWorkflowKind::ProjectAndSetupCrud => {
            project_setup_crud::run_project_and_setup_crud(world)
        }
        CliWorkflowKind::OpAndKeepoutCrud => op_keepout_crud::run_op_and_keepout_crud(world),
        CliWorkflowKind::ToolsFullCrud => tools_crud::run_tools_full_crud(world),
        CliWorkflowKind::WorkholdingAndSamples => {
            workholding_verify_sim::run_workholding_and_samples(world)
        }
        CliWorkflowKind::VerifyGcodeFlags => workholding_verify_sim::run_verify_gcode_flags(world),
        CliWorkflowKind::ValidateSimMeasureFlags => {
            workholding_verify_sim::run_validate_sim_measure_flags(world)
        }
    }
}

// ── Pure Verifiers (public for Rule 4 negative tests) ────────────────────────────────────────────

/// Verifies Scenario 1 (`project-and-setup-crud`) outcomes.
pub fn verify_project_setup_crud_capture(cap: &ProjectSetupCrudCapture) -> Result<(), StepError> {
    if cap.expected_machine_id.trim().is_empty()
        || cap.machine_swapped_to != cap.expected_machine_id
    {
        return Err(StepError::Assertion(format!(
            "machine swap mismatch: got '{}', expected '{}'",
            cap.machine_swapped_to, cap.expected_machine_id
        )));
    }
    if !cap.model_added_and_listed || !cap.model_removed_cleanly {
        return Err(StepError::Assertion(format!(
            "model add/list/remove lifecycle incomplete: added_listed={}, removed={}",
            cap.model_added_and_listed, cap.model_removed_cleanly
        )));
    }
    if cap.setup_added_id.trim().is_empty()
        || !cap.setup_duplicated_and_removed
        || !cap.setup_reordered
    {
        return Err(StepError::Assertion(format!(
            "setup CRUD lifecycle incomplete: added='{}', dup_removed={}, reordered={}",
            cap.setup_added_id, cap.setup_duplicated_and_removed, cap.setup_reordered
        )));
    }
    if !cap.rotary_configured
        || cap.post_overridden_to != "linuxcnc"
        || !cap.target_bodies_configured
    {
        return Err(StepError::Assertion(format!(
            "setup rotary/post/target-bodies config incomplete: rotary={}, post='{}', target_bodies={}",
            cap.rotary_configured, cap.post_overridden_to, cap.target_bodies_configured
        )));
    }
    if !cap.reloaded_machine_matches
        || cap.reloaded_setup_count == 0
        || cap.reloaded_setup_count != cap.expected_setup_count
    {
        return Err(StepError::Assertion(format!(
            "reloaded project state mismatch: machine_ok={}, setups={} vs expected={}",
            cap.reloaded_machine_matches, cap.reloaded_setup_count, cap.expected_setup_count
        )));
    }
    Ok(())
}

/// Verifies Scenario 2 (`op-and-keepout-crud`) outcomes.
pub fn verify_op_keepout_crud_capture(cap: &OpKeepoutCrudCapture) -> Result<(), StepError> {
    if !cap.op_listed_and_inspected
        || !cap.op_selection_updated
        || !cap.op_suppress_unsuppress_roundtrip
        || !cap.op_duplicated_reordered_removed
    {
        return Err(StepError::Assertion(format!(
            "operation CRUD workflow incomplete: list_inspect={}, select={}, suppress_roundtrip={}, dup_reorder_remove={}",
            cap.op_listed_and_inspected,
            cap.op_selection_updated,
            cap.op_suppress_unsuppress_roundtrip,
            cap.op_duplicated_reordered_removed
        )));
    }
    if !cap.keepout_added_and_listed
        || !cap.keepout_edited_accurately
        || !cap.keepout_linked_and_unlinked
        || !cap.keepout_applied_to_setup
        || !cap.temp_keepout_removed
    {
        return Err(StepError::Assertion(format!(
            "keep-out CRUD workflow incomplete: add_list={}, edit={}, link_unlink={}, apply_setup={}, remove={}",
            cap.keepout_added_and_listed,
            cap.keepout_edited_accurately,
            cap.keepout_linked_and_unlinked,
            cap.keepout_applied_to_setup,
            cap.temp_keepout_removed
        )));
    }
    Ok(())
}

/// Verifies Scenario 3 (`tools-full-crud`) outcomes.
pub fn verify_tools_full_crud_capture(cap: &ToolsFullCrudCapture) -> Result<(), StepError> {
    if cap.materials_listed_count == 0 {
        return Err(StepError::Assertion(
            "expected built-in workpiece material catalog listing to be non-empty".to_string(),
        ));
    }
    if !cap.tool_inspected || !cap.tool_edited || !cap.tool_duplicated {
        return Err(StepError::Assertion(format!(
            "tool inspect/edit/duplicate incomplete: inspect={}, edit={}, dup={}",
            cap.tool_inspected, cap.tool_edited, cap.tool_duplicated
        )));
    }
    if !cap.preset_added_and_deleted {
        return Err(StepError::Assertion(
            "tool cutting preset add/delete lifecycle did not succeed".to_string(),
        ));
    }
    if !cap.in_use_remove_refused {
        return Err(StepError::Assertion(
            "expected removing an in-use cutter without --force to be refused".to_string(),
        ));
    }
    if !cap.synced_from_machine || cap.unused_pruned_count == 0 {
        return Err(StepError::Assertion(format!(
            "tool machine-sync or unused pruning failed: synced={}, pruned={}",
            cap.synced_from_machine, cap.unused_pruned_count
        )));
    }
    if !cap.forced_remove_succeeded || !cap.forced_remove_detached_op {
        return Err(StepError::Assertion(format!(
            "forced in-use tool removal failed: removed={}, detached_op={}",
            cap.forced_remove_succeeded, cap.forced_remove_detached_op
        )));
    }
    Ok(())
}

/// Verifies Scenario 4 (`workholding-and-samples`) outcomes.
pub fn verify_workholding_samples_capture(
    cap: &WorkholdingSamplesCapture,
) -> Result<(), StepError> {
    if !cap.custom_fixture_attached || !cap.custom_fixture_listed || !cap.custom_fixture_removed {
        return Err(StepError::Assertion(format!(
            "custom fixture attach/list/remove failed: attached={}, listed={}, removed={}",
            cap.custom_fixture_attached, cap.custom_fixture_listed, cap.custom_fixture_removed
        )));
    }
    if cap.post_catalog_count == 0 || !cap.post_inspected_grbl {
        return Err(StepError::Assertion(format!(
            "post-processor catalog listing/inspect failed: count={}, grbl={}",
            cap.post_catalog_count, cap.post_inspected_grbl
        )));
    }
    if !cap.sample_step_generated
        || cap.sample_step_face_count == 0
        || !cap.sample_step_bounds_valid
    {
        return Err(StepError::Assertion(format!(
            "generated sample STEP invalid: generated={}, faces={}, bounds_valid={}",
            cap.sample_step_generated, cap.sample_step_face_count, cap.sample_step_bounds_valid
        )));
    }
    Ok(())
}

/// Verifies Scenario 5 valid program report, exported STL mesh, and CLI flags.
pub fn verify_gcode_valid_report_and_mesh_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.valid_exit_zero || !cap.valid_report_written || !cap.valid_report_passed {
        return Err(StepError::Assertion(format!(
            "valid G-code CLI verification failed: exit0={}, report_written={}, report_passed={}",
            cap.valid_exit_zero, cap.valid_report_written, cap.valid_report_passed
        )));
    }
    if !cap.stock_stl_exported || cap.stock_stl_triangle_count == 0 {
        return Err(StepError::Assertion(format!(
            "exported stock STL invalid: exported={}, triangles={}",
            cap.stock_stl_exported, cap.stock_stl_triangle_count
        )));
    }
    if !cap.tool_library_resolved
        || !cap.target_comparison_ran
        || !cap.units_fallback_inches_detected
        || !cap.arc_ijk_absolute_passed
    {
        return Err(StepError::Assertion(format!(
            "verify-gcode flag matrix incomplete: tool_lib={}, target={}, inch_fallback={}, arc_abs={}",
            cap.tool_library_resolved,
            cap.target_comparison_ran,
            cap.units_fallback_inches_detected,
            cap.arc_ijk_absolute_passed
        )));
    }
    Ok(())
}

/// Verifies Scenario 5 strict mode non-zero exits on warnings and critical crashes.
pub fn verify_gcode_strict_crash_failure_capture(
    cap: &VerifyGcodeFlagsCapture,
) -> Result<(), StepError> {
    if !cap.strict_warning_exit_nonzero {
        return Err(StepError::Assertion(
            "expected `verify-gcode --strict` to exit non-zero when warnings are present"
                .to_string(),
        ));
    }
    if !cap.strict_crash_exit_nonzero || cap.strict_crash_critical_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected `verify-gcode --strict` to exit non-zero on critical crash: nonzero={}, critical={}",
            cap.strict_crash_exit_nonzero, cap.strict_crash_critical_count
        )));
    }
    Ok(())
}

/// Verifies Scenario 6 (`validate-sim-measure-flags`) outcomes.
pub fn verify_validate_sim_measure_capture(
    cap: &ValidateSimMeasureCapture,
) -> Result<(), StepError> {
    const MEASURE_TOL_MM: f64 = 0.05;
    if !cap.validate_generate_passed {
        return Err(StepError::Assertion(
            "expected `validate --generate` to pass cleanly".to_string(),
        ));
    }
    if !cap.sim_benchmark_passed
        || !cap.sim_benchmark_has_timing
        || !cap.sim_stock_stl_exported
        || cap.sim_stock_stl_triangle_count == 0
    {
        return Err(StepError::Assertion(format!(
            "simulate --benchmark --export-stock-stl failed: passed={}, timing={}, stl={}, tris={}",
            cap.sim_benchmark_passed,
            cap.sim_benchmark_has_timing,
            cap.sim_stock_stl_exported,
            cap.sim_stock_stl_triangle_count
        )));
    }
    if cap.measure_entities_hole_count < 2 {
        return Err(StepError::Assertion(format!(
            "measure --entities expected >= 2 logical holes, got {}",
            cap.measure_entities_hole_count
        )));
    }
    let d1_err = (cap.measured_bore1_dia_mm - cap.expected_bore1_dia_mm).abs();
    let d2_err = (cap.measured_bore2_dia_mm - cap.expected_bore2_dia_mm).abs();
    let sp_err = (cap.measured_spacing_mm - cap.expected_spacing_mm).abs();
    if d1_err > MEASURE_TOL_MM || d2_err > MEASURE_TOL_MM || sp_err > MEASURE_TOL_MM {
        return Err(StepError::Assertion(format!(
            "CLI entity measurement drift exceeded {MEASURE_TOL_MM} mm: d1={:.4} vs {:.4}, d2={:.4} vs {:.4}, spacing={:.4} vs {:.4}",
            cap.measured_bore1_dia_mm,
            cap.expected_bore1_dia_mm,
            cap.measured_bore2_dia_mm,
            cap.expected_bore2_dia_mm,
            cap.measured_spacing_mm,
            cap.expected_spacing_mm
        )));
    }
    if !cap.sketch_cli_crud_passed {
        return Err(StepError::Assertion(
            "sketch CLI CRUD parity checks did not pass".to_string(),
        ));
    }
    Ok(())
}

// ── Then Step Handlers ───────────────────────────────────────────────────────────────────────────

fn then_project_setup_workflow_persists_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .project_setup
        .as_mut()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.project_setup".to_string()))?;
    if let Some(reloaded) = world.project_state.reloaded_project.as_ref() {
        cap.reloaded_machine_matches = reloaded.effective_machine_id() == cap.expected_machine_id;
        cap.reloaded_setup_count = reloaded.setups.len();
    }
    verify_project_setup_crud_capture(cap)
}

fn then_op_keepout_workflow_updates_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .op_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.op_keepout".to_string()))?;
    verify_op_keepout_crud_capture(cap)
}

fn then_tools_full_crud_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .tools_crud
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.tools_crud".to_string()))?;
    verify_tools_full_crud_capture(cap)
}

fn then_workholding_and_samples_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .workholding_samples
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.workholding_samples".to_string())
        })?;
    verify_workholding_samples_capture(cap)
}

fn then_verify_gcode_writes_report_and_mesh(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    verify_gcode_valid_report_and_mesh_capture(cap)
}

fn then_verify_gcode_strict_crash_exits_failure(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .verify_gcode
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_full_parity.verify_gcode".to_string()))?;
    verify_gcode_strict_crash_failure_capture(cap)
}

fn then_validate_sim_measure_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_full_parity
        .validate_sim_measure
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("cli_full_parity.validate_sim_measure".to_string())
        })?;
    verify_validate_sim_measure_capture(cap)
}

// ── Shared CLI & MCP Helpers ─────────────────────────────────────────────────────────────────────

pub(super) fn not_applicable_cli_only(driver: DriverKind, action: &str) -> StepError {
    StepError::NotApplicableToDriver {
        driver,
        action: action.to_string(),
    }
}

/// Executes `chipcutter <args...>` in-process via the real `clap` CLI parser & dispatcher.
pub(super) fn run_cli(args: &[&str]) -> CliRunOutput {
    chip_cli::run_from_args(std::iter::once("chipcutter").chain(args.iter().copied()))
}

/// Executes `chipcutter <args...>` and fails if exit code != 0.
pub(super) fn run_cli_ok(args: &[&str], label: &str) -> Result<CliRunOutput, StepError> {
    let out = run_cli(args);
    if !out.success() {
        return Err(StepError::Execution(format!(
            "`chipcutter {label}` failed (exit {}):\nstdout: {}\nstderr: {}",
            out.exit_code, out.stdout, out.stderr
        )));
    }
    Ok(out)
}

/// Executes `chipcutter <args...>`, requires exit code 0, and parses stdout as `serde_json::Value`.
pub(super) fn run_cli_json(args: &[&str], label: &str) -> Result<Value, StepError> {
    let out = run_cli_ok(args, label)?;
    serde_json::from_str(&out.stdout).map_err(|e| {
        StepError::Execution(format!(
            "parse `chipcutter {label}` JSON: {e}\nstdout:\n{}\nstderr:\n{}",
            out.stdout, out.stderr
        ))
    })
}

/// Scoped temporary workspace materializing a `BddWorld` project and its model files on disk.
pub(super) struct CliParityWorkspace {
    pub dir: PathBuf,
    pub proj_path: PathBuf,
    pub cfg_dir: PathBuf,
    _guard: TempExtractGuard,
}

impl CliParityWorkspace {
    pub(super) fn from_world(world: &BddWorld, prefix: &str) -> Result<Self, StepError> {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let dir = create_private_temp_extract_dir(prefix)
            .map_err(|e| StepError::Execution(format!("create CLI parity dir '{prefix}': {e}")))?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        for (rel, bytes) in &world.model_files {
            if !chip_project::is_builtin_asset_uri(rel) {
                write_rel_file(&dir, rel, bytes)?;
            }
        }
        let mut proj_copy = project.clone();
        if let Some((model_name, bytes)) = world.primary_model_bytes.as_ref() {
            let rel = proj_copy
                .primary_part_model()
                .map(|m| m.path.clone())
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| model_name.clone());
            if !chip_project::is_builtin_asset_uri(&rel) {
                write_rel_file(&dir, &rel, bytes)?;
                if let Some(m) = proj_copy.models.iter_mut().find(|m| m.role.is_part()) {
                    m.path = rel;
                    m.sha256 = compute_sha256_hex(bytes);
                }
            }
        }

        let proj_path = dir.join("job.chip.toml");
        proj_copy
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save CLI parity project: {e}")))?;

        Ok(Self {
            dir: dir.clone(),
            proj_path,
            cfg_dir,
            _guard: TempExtractGuard::new(dir),
        })
    }

    pub(super) fn empty(prefix: &str) -> Result<Self, StepError> {
        let dir = create_private_temp_extract_dir(prefix)
            .map_err(|e| StepError::Execution(format!("create CLI parity dir '{prefix}': {e}")))?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_path = dir.join("job.chip.toml");
        Ok(Self {
            dir: dir.clone(),
            proj_path,
            cfg_dir,
            _guard: TempExtractGuard::new(dir),
        })
    }

    pub(super) fn proj_str(&self) -> String {
        self.proj_path.to_string_lossy().into_owned()
    }

    pub(super) fn reload_project(&self, label: &str) -> Result<ProjectDocument, StepError> {
        ProjectDocument::load_from_path(&self.proj_path)
            .map_err(|e| StepError::Execution(format!("reload project ({label}): {e}")))
    }
}

pub(super) fn write_rel_file(dir: &Path, rel: &str, bytes: &[u8]) -> Result<PathBuf, StepError> {
    let full = dir.join(rel);
    if let Some(parent) = full.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| StepError::Execution(format!("create parent dir for '{rel}': {e}")))?;
    }
    std::fs::write(&full, bytes)
        .map_err(|e| StepError::Execution(format!("write file '{rel}': {e}")))?;
    Ok(full)
}

/// Scoped write-enabled `McpServer<HeadlessMcpBackend>` session for shared MCP parity workflows.
pub(super) struct McpParitySession {
    pub ws: CliParityWorkspace,
    server: McpServer<HeadlessMcpBackend>,
    next_id: i64,
}

impl McpParitySession {
    pub(super) fn start_from_world(world: &BddWorld, prefix: &str) -> Result<Self, StepError> {
        let ws = CliParityWorkspace::from_world(world, prefix)?;
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: Some(ws.proj_path.clone()),
            config_dir: Some(ws.cfg_dir.clone()),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init McpParitySession: {e}")))?;
        let mut server = McpServer::new(backend);
        let init_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(JsonRpcId::Number(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "chip-bdd-p44-m5", "version": "1.0.0" }
            })),
        };
        let _ = server.handle_request(init_req);
        Ok(Self {
            ws,
            server,
            next_id: 2,
        })
    }

    pub(super) fn call_tool(
        &mut self,
        name: &str,
        arguments: Value,
    ) -> Result<(bool, Value), StepError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(JsonRpcId::Number(id)),
            method: "tools/call".to_string(),
            params: Some(json!({ "name": name, "arguments": arguments })),
        };
        let resp = match self.server.handle_request(req) {
            McpDispatchOutcome::Response(r) => r,
            McpDispatchOutcome::NotificationAccepted => {
                return Err(StepError::Execution(format!(
                    "MCP tool '{name}' returned NotificationAccepted"
                )));
            }
        };
        if let Some(err) = resp.error {
            return Err(StepError::Execution(format!(
                "MCP JSON-RPC error on '{name}': {} ({})",
                err.message, err.code
            )));
        }
        let res = resp
            .result
            .ok_or_else(|| StepError::Execution(format!("MCP '{name}' missing result")))?;
        let is_err = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let parsed =
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
        Ok((is_err, parsed))
    }

    pub(super) fn call_tool_ok(
        &mut self,
        name: &str,
        arguments: Value,
    ) -> Result<Value, StepError> {
        let (is_err, payload) = self.call_tool(name, arguments)?;
        if is_err {
            return Err(StepError::Execution(format!(
                "MCP tool '{name}' failed unexpectedly: {payload}"
            )));
        }
        Ok(payload)
    }

    pub(super) fn save_and_reload(&mut self) -> Result<ProjectDocument, StepError> {
        let _ = self.call_tool_ok("project_save", json!({}))?;
        self.ws.reload_project("mcp parity save")
    }
}
