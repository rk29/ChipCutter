//! Honest CLI human-readable terminal output, negative error-exit, and custom fixture
//! persistence BDD step bindings for `behavior/automation/cli_human_output_and_errors.feature`
//! (`p45-m5`).
//!
//! Routes 100% through `world.driver.cli_*` (`CliDriver` executes real `chip_cli::run_from_args`
//! without `--json`; `InProcess`, `Gui`, and `Mcp` return `StepError::NotApplicableToDriver`).

use std::path::PathBuf;

use chip_cad::encode_binary_stl;
use chip_math::DVec3;
use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

#[cfg(test)]
pub use crate::driver::CliErrorExitRecord;
pub use crate::driver::{
    CliCustomFixtureLifecycleCapture, CliErrorExitsCapture, CliHumanCatalogCapture,
    CliHumanInspectCapture, CliHumanOutputRecord, CliHumanPipelineCapture,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::{CliErrorCase, CliHumanCatalogCmd, CliHumanInspectCmd, CliHumanPipelineCmd},
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `cli_human_output_and_errors.feature`.
#[derive(Debug, Default)]
pub struct CliHumanErrorsState {
    pub inspect: CliHumanInspectCapture,
    pub catalog: CliHumanCatalogCapture,
    pub pipeline: CliHumanPipelineCapture,
    pub errors: CliErrorExitsCapture,
    pub fixture_disk_path: Option<PathBuf>,
    pub fixture_temp_guard: Option<TempExtractGuard>,
    pub fixture_lifecycle: Option<CliCustomFixtureLifecycleCapture>,
}

/// Registers all `cli_human_output_and_errors.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a custom fixture mesh file saved on disk",
        given_custom_fixture_mesh_file_on_disk,
    );

    reg.when_param(
        "I run the command-line {cmd:CliHumanInspectCmd} command in human-readable format",
        when_run_human_inspect_cmd,
    );
    reg.when_param(
        "I run the command-line {cmd:CliHumanCatalogCmd} command in human-readable format",
        when_run_human_catalog_cmd,
    );
    reg.when_param(
        "I run the command-line {cmd:CliHumanPipelineCmd} command in human-readable format",
        when_run_human_pipeline_cmd,
    );
    reg.when_param(
        "I run the command-line tool with {case:CliErrorCase}",
        when_run_cli_error_case,
    );
    reg.when(
        "I add the custom fixture model to the setup through the command-line",
        when_add_custom_fixture_via_cli,
    );
    reg.when(
        "I remove the workholding fixture from the setup through the command-line",
        when_remove_workholding_fixture_via_cli,
    );

    reg.then(
        "each human-readable command-line inspection output displays clear non-empty terminal summaries matching the project",
        then_human_inspection_outputs_valid,
    );
    reg.then(
        "each human-readable command-line catalog output displays formatted terminal tables listing available shop entries",
        then_human_catalog_outputs_valid,
    );
    reg.then(
        "each human-readable command-line execution output displays clear summaries of toolpaths, simulation, advisor findings, backplot status, and posted G-code",
        then_human_pipeline_outputs_valid,
    );
    reg.then(
        "each invalid command-line invocation exits with a non-zero status and an actionable error message",
        then_cli_error_exits_valid,
    );
    reg.then(
        "adding the custom fixture model registers it on the setup and removing it clears the fixture cleanly",
        then_custom_fixture_lifecycle_valid,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_custom_fixture_mesh_file_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let fx_x = world.rng.f64_step("cli_hum_fix_x", 18.0, 32.0, 2.0);
    let fx_y = world.rng.f64_step("cli_hum_fix_y", 14.0, 24.0, 2.0);
    let fx_z = world.rng.f64_step("cli_hum_fix_z", 6.0, 12.0, 1.0);
    let dir = create_private_temp_extract_dir("bdd_cli_custom_fixture_file")
        .map_err(|e| StepError::Execution(format!("create fixture temp dir: {e}")))?;
    let stl_bytes = build_fixture_box_stl([0.0, 0.0, 0.0], [fx_x, fx_y, fx_z]);
    let stl_path = dir.join("custom_shop_fixture.stl");
    std::fs::write(&stl_path, &stl_bytes)
        .map_err(|e| StepError::Execution(format!("write custom fixture STL: {e}")))?;
    world.cli_human_errors.fixture_disk_path = Some(stl_path);
    world.cli_human_errors.fixture_temp_guard = Some(TempExtractGuard::new(dir));
    Ok(())
}

fn build_fixture_box_stl(min: [f64; 3], max: [f64; 3]) -> Vec<u8> {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(x0, y0, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        [p(x0, y1, z0), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z1), p(x0, y1, z0)],
        [p(x1, y0, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1)],
    ];
    encode_binary_stl("custom_shop_fixture", &tris)
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_run_human_inspect_cmd(
    world: &mut BddWorld,
    cmd: CliHumanInspectCmd,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected_setup_id = project
        .setups
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let expected_op_id = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .unwrap_or_default();
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let record =
        world
            .driver
            .cli_run_human_inspect_cmd(cmd, project, model_bytes, &world.model_files)?;
    world.mark_driver_exercised();
    world.cli_human_errors.inspect.expected_setup_id = expected_setup_id;
    world.cli_human_errors.inspect.expected_op_id = expected_op_id;
    world.cli_human_errors.inspect.outputs.insert(cmd, record);
    Ok(())
}

fn when_run_human_catalog_cmd(
    world: &mut BddWorld,
    cmd: CliHumanCatalogCmd,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let record =
        world
            .driver
            .cli_run_human_catalog_cmd(cmd, project, model_bytes, &world.model_files)?;
    world.mark_driver_exercised();
    world.cli_human_errors.catalog.outputs.insert(cmd, record);
    Ok(())
}

fn when_run_human_pipeline_cmd(
    world: &mut BddWorld,
    cmd: CliHumanPipelineCmd,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let gcode_text = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .map(|p| p.gcode_text.as_str());
    let record = world.driver.cli_run_human_pipeline_cmd(
        cmd,
        project,
        model_bytes,
        &world.model_files,
        gcode_text,
    )?;
    world.mark_driver_exercised();
    world.cli_human_errors.pipeline.outputs.insert(cmd, record);
    Ok(())
}

fn when_run_cli_error_case(world: &mut BddWorld, case: CliErrorCase) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let record = world
        .driver
        .cli_run_error_case(case, project, model_bytes, &world.model_files)?;
    world.mark_driver_exercised();
    world.cli_human_errors.errors.records.insert(case, record);
    Ok(())
}

fn when_add_custom_fixture_via_cli(world: &mut BddWorld) -> Result<(), StepError> {
    let fixture_path = world
        .cli_human_errors
        .fixture_disk_path
        .clone()
        .ok_or_else(|| StepError::MissingState("custom fixture mesh file".to_string()))?;
    let mut project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world.driver.cli_add_custom_fixture_model(
        &mut project,
        model_bytes,
        &world.model_files,
        &fixture_path,
    )?;
    world.mark_driver_exercised();
    world.project = Some(project);
    world.cli_human_errors.fixture_lifecycle = Some(cap);
    Ok(())
}

fn when_remove_workholding_fixture_via_cli(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut cap = world
        .cli_human_errors
        .fixture_lifecycle
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_human_errors.fixture_lifecycle".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    world.driver.cli_remove_workholding_fixture(
        &mut project,
        model_bytes,
        &world.model_files,
        &mut cap,
    )?;
    world.mark_driver_exercised();
    world.project = Some(project);
    world.cli_human_errors.fixture_lifecycle = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for Rule 4 negative tests) ────────────────────────────────────────────

fn assert_human_non_json_stdout(label: &str, rec: &CliHumanOutputRecord) -> Result<(), StepError> {
    if rec.exit_code != 0 {
        return Err(StepError::Assertion(format!(
            "CLI human command '{label}' exited with non-zero status {}: {}",
            rec.exit_code, rec.stderr
        )));
    }
    let trimmed = rec.stdout.trim();
    if trimmed.is_empty() {
        return Err(StepError::Assertion(format!(
            "CLI human command '{label}' produced empty stdout"
        )));
    }
    if (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'))
    {
        return Err(StepError::Assertion(format!(
            "CLI human command '{label}' emitted JSON instead of human-readable terminal text: {trimmed}"
        )));
    }
    Ok(())
}

/// Verifies Scenario 1 human-readable inspection outputs (`inspect`, `setup-inspect`, `op-inspect`,
/// `measure`, `validate`).
pub fn verify_cli_human_inspect_capture(cap: &CliHumanInspectCapture) -> Result<(), StepError> {
    for cmd in CliHumanInspectCmd::ALL {
        let rec = cap.outputs.get(&cmd).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing human-readable inspection output for '{}'",
                cmd.as_str()
            ))
        })?;
        assert_human_non_json_stdout(cmd.as_str(), rec)?;
        let lower = rec.stdout.to_ascii_lowercase();
        let matched = match cmd {
            CliHumanInspectCmd::Inspect => {
                lower.contains("inspection") && (lower.contains("faces") || lower.contains("solid"))
            }
            CliHumanInspectCmd::SetupInspect => {
                (!cap.expected_setup_id.is_empty() && rec.stdout.contains(&cap.expected_setup_id))
                    || lower.contains("setup")
            }
            CliHumanInspectCmd::OpInspect => {
                (!cap.expected_op_id.is_empty() && rec.stdout.contains(&cap.expected_op_id))
                    || lower.contains("operation")
            }
            CliHumanInspectCmd::Measure => {
                lower.contains("measurement")
                    || lower.contains("hole")
                    || lower.contains("diameter")
            }
            CliHumanInspectCmd::Validate => {
                lower.contains("valid") || lower.contains("pass") || lower.contains("error")
            }
        };
        if !matched {
            return Err(StepError::Assertion(format!(
                "CLI human output for '{}' missing expected summary fields:\n{}",
                cmd.as_str(),
                rec.stdout
            )));
        }
    }
    Ok(())
}

/// Verifies Scenario 2 human-readable catalog outputs (`tools-list`, `machines-list`, `posts-list`,
/// `materials-list`, `samples-list`).
pub fn verify_cli_human_catalog_capture(cap: &CliHumanCatalogCapture) -> Result<(), StepError> {
    for cmd in CliHumanCatalogCmd::ALL {
        let rec = cap.outputs.get(&cmd).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing human-readable catalog output for '{}'",
                cmd.as_str()
            ))
        })?;
        assert_human_non_json_stdout(cmd.as_str(), rec)?;
        let lower = rec.stdout.to_ascii_lowercase();
        let matched = match cmd {
            CliHumanCatalogCmd::Tools => {
                lower.contains("tool") || lower.contains("mm") || lower.contains("endmill")
            }
            CliHumanCatalogCmd::Machines => {
                lower.contains("generic") && (lower.contains("carvera") || lower.contains("milo"))
            }
            CliHumanCatalogCmd::Posts => lower.contains("grbl") && lower.contains("linuxcnc"),
            CliHumanCatalogCmd::Materials => lower.contains("aluminum-6061-t6"),
            CliHumanCatalogCmd::Samples => lower.contains("01-facing") && lower.contains("wrote"),
        };
        if !matched {
            return Err(StepError::Assertion(format!(
                "CLI human catalog output for '{}' missing expected shop entries:\n{}",
                cmd.as_str(),
                rec.stdout
            )));
        }
    }
    Ok(())
}

/// Verifies Scenario 3 human-readable pipeline outputs (`generate`, `sim`, `advisor`,
/// `verify-gcode`, `post`).
pub fn verify_cli_human_pipeline_capture(cap: &CliHumanPipelineCapture) -> Result<(), StepError> {
    for cmd in CliHumanPipelineCmd::ALL {
        let rec = cap.outputs.get(&cmd).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing human-readable execution output for '{}'",
                cmd.as_str()
            ))
        })?;
        assert_human_non_json_stdout(cmd.as_str(), rec)?;
        let lower = rec.stdout.to_ascii_lowercase();
        let matched = match cmd {
            CliHumanPipelineCmd::Generate => {
                lower.contains("generat") || lower.contains("pass") || lower.contains("ok")
            }
            CliHumanPipelineCmd::Sim => {
                lower.contains("sim") || lower.contains("stock") || lower.contains("removed")
            }
            CliHumanPipelineCmd::Advisor => {
                lower.contains("advisor") || lower.contains("finding") || lower.contains("machine")
            }
            CliHumanPipelineCmd::VerifyGcode => {
                lower.contains("backplot") || lower.contains("pass") || lower.contains("g-code")
            }
            CliHumanPipelineCmd::Post => {
                lower.contains("wrote") || lower.contains("build") || lower.contains("gcode")
            }
        };
        if !matched {
            return Err(StepError::Assertion(format!(
                "CLI human execution output for '{}' missing expected summary details:\n{}",
                cmd.as_str(),
                rec.stdout
            )));
        }
    }
    Ok(())
}

/// Verifies Scenario 4 negative CLI error exits across all 6 `CliErrorCase` variants.
pub fn verify_cli_error_exits_capture(cap: &CliErrorExitsCapture) -> Result<(), StepError> {
    for case in CliErrorCase::ALL {
        let rec = cap.records.get(&case).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing CLI error exit record for '{}'",
                case.as_str()
            ))
        })?;
        if rec.exit_code == 0 {
            return Err(StepError::Assertion(format!(
                "expected non-zero exit code for CLI error case '{}', got 0",
                case.as_str()
            )));
        }
        let combined = format!("{} {}", rec.stderr, rec.stdout).to_ascii_lowercase();
        if combined.trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "CLI error case '{}' exited non-zero ({}) with empty diagnostic message",
                case.as_str(),
                rec.exit_code
            )));
        }
        let actionable = match case {
            CliErrorCase::MissingProjectFile => {
                combined.contains("no such file")
                    || combined.contains("not found")
                    || combined.contains("failed")
                    || combined.contains("cannot")
                    || combined.contains("error")
            }
            CliErrorCase::UnknownSetupId => {
                combined.contains("setup") || combined.contains("not found")
            }
            CliErrorCase::UnknownOperationId => {
                combined.contains("operation")
                    || combined.contains("op")
                    || combined.contains("not found")
            }
            CliErrorCase::UnknownToolId => {
                combined.contains("tool") || combined.contains("not found")
            }
            CliErrorCase::UnknownMachineId => {
                combined.contains("machine") || combined.contains("not found")
            }
            CliErrorCase::UnknownPostId => {
                combined.contains("post") || combined.contains("not found")
            }
        };
        if !actionable {
            return Err(StepError::Assertion(format!(
                "CLI error case '{}' diagnostic is not actionable: stderr='{}' stdout='{}'",
                case.as_str(),
                rec.stderr,
                rec.stdout
            )));
        }
    }
    Ok(())
}

/// Verifies Scenario 5 custom fixture model attach + remove persistence.
pub fn verify_cli_custom_fixture_lifecycle_capture(
    cap: &CliCustomFixtureLifecycleCapture,
) -> Result<(), StepError> {
    if !cap.add_exit_zero || cap.added_fixture_id.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "CLI workholding add-model failed: exit0={}, id='{}'",
            cap.add_exit_zero, cap.added_fixture_id
        )));
    }
    if cap.add_stdout_human.trim().is_empty() || cap.add_stdout_human.trim().starts_with('{') {
        return Err(StepError::Assertion(format!(
            "CLI workholding add-model must print non-JSON human summary, got: {}",
            cap.add_stdout_human
        )));
    }
    if !cap.persisted_after_add || !cap.listed_in_human_output {
        return Err(StepError::Assertion(format!(
            "custom fixture did not persist/list cleanly: persisted={}, listed={}",
            cap.persisted_after_add, cap.listed_in_human_output
        )));
    }
    if !cap.remove_exit_zero || !cap.cleared_after_remove {
        return Err(StepError::Assertion(format!(
            "CLI workholding remove did not clear fixture cleanly: exit0={}, cleared={}",
            cap.remove_exit_zero, cap.cleared_after_remove
        )));
    }
    if cap.remove_stdout_human.trim().is_empty() || cap.remove_stdout_human.trim().starts_with('{')
    {
        return Err(StepError::Assertion(format!(
            "CLI workholding remove must print non-JSON human summary, got: {}",
            cap.remove_stdout_human
        )));
    }
    Ok(())
}

// ── Then Steps (strictly read-only) ──────────────────────────────────────────────────────────────

fn then_human_inspection_outputs_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_cli_human_inspect_capture(&world.cli_human_errors.inspect)
}

fn then_human_catalog_outputs_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_cli_human_catalog_capture(&world.cli_human_errors.catalog)
}

fn then_human_pipeline_outputs_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_cli_human_pipeline_capture(&world.cli_human_errors.pipeline)
}

fn then_cli_error_exits_valid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_cli_error_exits_capture(&world.cli_human_errors.errors)
}

fn then_custom_fixture_lifecycle_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .cli_human_errors
        .fixture_lifecycle
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cli_human_errors.fixture_lifecycle".to_string()))?;
    verify_cli_custom_fixture_lifecycle_capture(cap)
}
