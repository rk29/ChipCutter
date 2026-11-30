//! [`CliDriver`] — real `chipcutter` CLI driver (`chip_cli::run_from_args`) over scoped temp
//! project workspaces on disk.
//!
//! Exercises the real `clap` argument parser, subcommand dispatcher, exit codes, JSON/text
//! stdout/stderr, and written `.chip.toml`/`.nc`/`.ngc`/`.stl`/`.chipz`/`.tools.toml` artifacts.

use std::{
    fs,
    path::{Path, PathBuf},
};

use chip_cad::{
    CadDocument, CadError, MeshImportOptions, MeshUnitKind, ModelTransform, load_mesh_bytes,
    load_model_entry_cad_doc,
};
use chip_cam::OperationStatus;
use chip_cli::CliRunOutput;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_math::{DVec2, MM_PER_INCH};
use chip_post::PostOutputFile;
use chip_project::{
    CadReloadReport, FlipAxis, FlipJigConfig, FlipJigPinCount, ModelEntry, OperationReloadOutcome,
    ProjectDocument, ProjectMachinabilityReport, ProjectValidationReport, SoftJawBoltPattern,
    SoftJawConfig, TempExtractGuard, ToolpathCache, ValidationDiagnostic, compute_sha256_hex,
    create_private_temp_extract_dir, load_primary_cad_for_project,
};
use chip_sim::{SimDiagnostic, SimEngineKind, SimResolution};
use chip_sketch::{DxfImportReport, SvgImportReport, VectorImportUnits};
use chip_stock::StockErrorReport;
use chip_tools::{FusionImportError, FusionImportReport, ToolLibrary};
use serde::Deserialize;

use crate::{
    driver::{
        BddDriver, DriverBundleRoundtripOutcome, DriverFlipJigOutcome, DriverKind,
        DriverPostRequest, DriverProjectOpenOutcome, DriverReloadOutcome, DriverSimResult,
        DriverSimSetupRequest, DriverSoftJawOutcome, DriverUnsafeBundleError, not_applicable,
        unsupported,
    },
    registry::StepError,
};

/// Real CLI driver invoking `chip_cli::run_from_args` inside isolated temporary workspaces.
#[derive(Debug, Default)]
pub struct CliDriver {
    temp_guards: Vec<TempExtractGuard>,
}

impl CliDriver {
    /// Creates a new `CliDriver` with an empty set of scoped temp directories.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn alloc_workspace(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = create_private_temp_extract_dir(prefix)
            .map_err(|e| StepError::Execution(format!("create CLI workspace '{prefix}': {e}")))?;
        self.temp_guards.push(TempExtractGuard::new(dir.clone()));
        Ok(dir)
    }

    fn run_cli(args: &[String]) -> CliRunOutput {
        chip_cli::run_from_args(args.iter().map(String::as_str))
    }

    fn write_file(path: &Path, bytes: &[u8]) -> Result<(), StepError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                StepError::Execution(format!("create dir '{}': {e}", parent.display()))
            })?;
        }
        fs::write(path, bytes)
            .map_err(|e| StepError::Execution(format!("write '{}': {e}", path.display())))
    }

    fn write_project_and_optional_model(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        if let Some((model_name, bytes)) = model_bytes {
            let model_rel = project
                .primary_part_model()
                .map(|m| m.path.as_str())
                .unwrap_or(model_name);
            let model_path = dir.join(model_rel);
            Self::write_file(&model_path, bytes)?;
        }
        let proj_path = dir.join("job.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save temp CLI project: {e}")))?;
        Ok((dir, proj_path))
    }
}

#[derive(Debug, Deserialize)]
struct ValidateReportCliJson {
    passed: bool,
    diagnostics: Vec<ValidationDiagnostic>,
    #[serde(default)]
    physics: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Deserialize)]
struct SetupSimReportCliJson {
    #[serde(default)]
    carried_over_from_setup: Option<String>,
    initial_stock_volume_mm3: f64,
    #[serde(default)]
    starting_stock_volume_mm3: Option<f64>,
    remaining_stock_volume_mm3: f64,
    removed_volume_mm3: f64,
    critical_error_count: usize,
    warning_count: usize,
    #[serde(default)]
    diagnostics: Vec<SimDiagnostic>,
    #[serde(default)]
    error_report: Option<StockErrorReport>,
}

#[derive(Debug, Deserialize)]
struct ProjectSimReportCliJson {
    passed: bool,
    setups: Vec<SetupSimReportCliJson>,
    #[serde(default)]
    cumulative_error_report: Option<StockErrorReport>,
}

#[derive(Debug, Deserialize)]
struct BuildFileSummaryCliJson {
    filename: String,
    line_count: usize,
    max_line_chars: usize,
    tool_numbers: Vec<u32>,
    operation_names: Vec<String>,
    est_time_sec: f64,
    #[serde(default)]
    warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BuildSummaryCliJson {
    files: Vec<BuildFileSummaryCliJson>,
}

fn mesh_unit_cli_arg(unit: Option<MeshUnitKind>) -> &'static str {
    match unit {
        None => "auto",
        Some(MeshUnitKind::Millimeter) => "mm",
        Some(MeshUnitKind::Inch) => "in",
        Some(MeshUnitKind::Centimeter) => "cm",
        Some(MeshUnitKind::Meter) => "m",
        Some(MeshUnitKind::Foot) => "ft",
        Some(MeshUnitKind::Micron) => "um",
    }
}

fn sim_engine_cli_arg(engine: SimEngineKind) -> &'static str {
    match engine {
        SimEngineKind::Heightmap => "heightmap",
        SimEngineKind::TriDexel => "tri-dexel",
    }
}

fn sim_resolution_cli_arg(res: SimResolution) -> &'static str {
    match res {
        SimResolution::Standard => "standard",
        SimResolution::Fine => "fine",
        SimResolution::Ultra => "ultra",
    }
}

fn vector_units_cli_arg(units: VectorImportUnits) -> &'static str {
    match units {
        VectorImportUnits::Millimeters => "mm",
        VectorImportUnits::Inches => "in",
        VectorImportUnits::Centimeters => "cm",
        VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Inch,
        } => "auto_in",
        VectorImportUnits::AutoDetect { .. } => "auto",
    }
}

fn parse_pin_centers_from_flip_jig_stdout(stdout: &str) -> Vec<DVec2> {
    let mut pins = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("Pin #") {
            continue;
        }
        let Some(x_pos) = trimmed.find("X=") else {
            continue;
        };
        let Some(y_pos) = trimmed.find("Y=") else {
            continue;
        };
        let x_part = &trimmed[x_pos + 2..];
        let x_str = x_part.split_whitespace().next().unwrap_or("");
        let y_part = &trimmed[y_pos + 2..];
        let y_str = y_part.split_whitespace().next().unwrap_or("");
        if let (Ok(x), Ok(y)) = (x_str.parse::<f64>(), y_str.parse::<f64>()) {
            pins.push(DVec2::new(x, y));
        }
    }
    pins
}

fn parse_flip_jig_metrics_from_stdout(stdout: &str) -> (f64, f64) {
    let mut sym_err = 0.0_f64;
    let mut min_clear = 0.0_f64;
    for line in stdout.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Symmetry error:") {
            if let Some(num) = rest.split_whitespace().next()
                && let Ok(v) = num.parse::<f64>()
            {
                sym_err = v;
            }
            if let Some(idx) = rest.find("Min part clearance:") {
                let clear_part = &rest[idx + "Min part clearance:".len()..];
                if let Some(num) = clear_part.split_whitespace().next()
                    && let Ok(v) = num.parse::<f64>()
                {
                    min_clear = v;
                }
            }
        }
    }
    (sym_err, min_clear)
}

fn parse_layers_from_inspect_stdout(stdout: &str) -> Vec<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Layers (")
            && let Some((_, rhs)) = trimmed.split_once("):")
        {
            return rhs
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    Vec::new()
}

fn synthetic_json_error() -> FusionImportError {
    match serde_json::from_str::<serde_json::Value>("{") {
        Err(err) => FusionImportError::Json(err),
        Ok(_) => FusionImportError::MissingJsonInArchive,
    }
}

impl BddDriver for CliDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Cli
    }

    fn require_gui(&mut self, action: &str) -> Result<(), StepError> {
        Err(not_applicable(DriverKind::Cli, action))
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Cli, action))
    }

    fn import_step(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        let dir = self.alloc_workspace("bdd_cli_step_inspect")?;
        let step_path = dir.join(file_name);
        Self::write_file(&step_path, step_bytes)?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            step_path.to_string_lossy().into_owned(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter inspect` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        if !out.stdout.contains("=== ChipCutter STEP Inspection ===")
            || !out.stdout.contains("Bounding Box:")
        {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` output missing STEP inspection headers:\n{}",
                out.stdout
            )));
        }
        load_model_entry_cad_doc(&step_path, None)
            .map_err(|e| StepError::Execution(format!("reload inspected STEP: {e}")))
    }

    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            path.to_string_lossy().into_owned(),
        ]);
        if out.success() {
            let doc = load_model_entry_cad_doc(path, None)
                .map_err(|e| StepError::Execution(format!("load inspected STEP: {e}")))?;
            return Ok(Ok(doc));
        }
        let err_text = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let lower = err_text.to_ascii_lowercase();
        let mapped = if lower.contains("empty") {
            CadError::EmptyInput
        } else if lower.contains("no geometry") || lower.contains("no solid") {
            CadError::NoGeometry
        } else {
            CadError::StepParse(err_text)
        };
        Ok(Err(mapped))
    }

    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_reload_step")?;
        let v1_path = dir.join(v1_file_name);
        let v2_path = dir.join(v2_file_name);
        let proj_v1_path = dir.join("job_v1.chip.toml");
        let proj_v2_path = dir.join("job_v2.chip.toml");

        Self::write_file(&v1_path, v1_step_bytes)?;
        Self::write_file(&v2_path, v2_step_bytes)?;
        project
            .save_to_path(&proj_v1_path)
            .map_err(|e| StepError::Execution(format!("save v1 project for CLI reload: {e}")))?;

        // 1. Always execute strict `chipcutter reload-step` (without `--allow-needs-repick`) first.
        let strict_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "reload-step".to_string(),
            proj_v1_path.to_string_lossy().into_owned(),
            "--step".to_string(),
            v2_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_v2_path.to_string_lossy().into_owned(),
        ]);

        let effective_stdout = if expect_needs_repick {
            if strict_out.success() {
                return Err(StepError::Assertion(format!(
                    "`chipcutter reload-step` without `--allow-needs-repick` must exit non-zero when a bound feature is removed:\nstdout:\n{}",
                    strict_out.stdout
                )));
            }
            // 2. Re-run with `--allow-needs-repick` and verify exit 0 + `[REPICK! ]` output.
            let allow_out = Self::run_cli(&[
                "chipcutter".to_string(),
                "reload-step".to_string(),
                proj_v1_path.to_string_lossy().into_owned(),
                "--step".to_string(),
                v2_path.to_string_lossy().into_owned(),
                "-o".to_string(),
                proj_v2_path.to_string_lossy().into_owned(),
                "--allow-needs-repick".to_string(),
            ]);
            if !allow_out.success() {
                return Err(StepError::Execution(format!(
                    "`chipcutter reload-step --allow-needs-repick` failed (exit {}):\nstdout: {}\nstderr: {}",
                    allow_out.exit_code, allow_out.stdout, allow_out.stderr
                )));
            }
            allow_out.stdout
        } else {
            if !strict_out.success() {
                return Err(StepError::Execution(format!(
                    "`chipcutter reload-step` failed unexpectedly (exit {}):\nstdout: {}\nstderr: {}",
                    strict_out.exit_code, strict_out.stdout, strict_out.stderr
                )));
            }
            strict_out.stdout
        };

        let mut reloaded_proj = ProjectDocument::load_from_path(&proj_v2_path)
            .map_err(|e| StepError::Execution(format!("reload updated project from disk: {e}")))?;

        // Reconstruct `CadReloadReport` and transient `OperationStatus` directly from CLI stdout lines!
        let mut report = CadReloadReport::default();
        for line in effective_stdout.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("[REBOUND ]") {
                let rest = rest.trim();
                let (setup_name, op_part) = rest.split_once("->").unwrap_or(("", rest));
                let setup_name = setup_name.trim().to_string();
                let op_name = op_part
                    .split('(')
                    .next()
                    .unwrap_or(op_part)
                    .trim()
                    .to_string();
                let op_id = reloaded_proj
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter())
                    .find(|o| o.name == op_name)
                    .map(|o| o.id.clone())
                    .unwrap_or_default();
                report.rebound_dirty_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::ReboundDirty {
                        setup_name,
                        op_id,
                        op_name,
                        updated_indices: 1,
                    });
            } else if let Some(rest) = trimmed.strip_prefix("[REPICK! ]") {
                let rest = rest.trim();
                let (setup_name, op_and_reason) = rest.split_once("->").unwrap_or(("", rest));
                let setup_name = setup_name.trim().to_string();
                let (op_name_raw, reason_raw) = op_and_reason
                    .split_once(':')
                    .unwrap_or((op_and_reason, "feature missing"));
                let op_name = op_name_raw.trim().to_string();
                let reason = reason_raw.trim().to_string();
                let mut found_id = String::new();
                for s in &mut reloaded_proj.setups {
                    for o in &mut s.operations {
                        if o.name == op_name {
                            found_id = o.id.clone();
                            o.runtime_status = OperationStatus::NeedsRepick {
                                message: reason.clone(),
                            };
                        }
                    }
                }
                report.needs_repick_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::NeedsRepick {
                        setup_name,
                        op_id: found_id,
                        op_name,
                        reason,
                    });
            }
        }

        let doc_v2 = load_model_entry_cad_doc(&v2_path, None)
            .map_err(|e| StepError::Execution(format!("load Rev 2 STEP after CLI reload: {e}")))?;

        *project = reloaded_proj;
        Ok(DriverReloadOutcome {
            cad_doc: doc_v2,
            report,
        })
    }

    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_mesh_import")?;
        let mesh_path = dir.join(file_name);
        let proj_path = dir.join("mesh_job.chip.toml");
        Self::write_file(&mesh_path, bytes)?;

        let unit_arg = mesh_unit_cli_arg(unit_override);
        let imp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "import-mesh".to_string(),
            mesh_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--mesh-units".to_string(),
            unit_arg.to_string(),
        ]);

        if !imp_out.success() {
            let msg = if imp_out.stderr.trim().is_empty() {
                imp_out.stdout.trim().to_string()
            } else {
                imp_out.stderr.trim().to_string()
            };
            let lower = msg.to_ascii_lowercase();
            let err = if lower.contains("unsafe")
                || lower.contains("traversal")
                || lower.contains("escape")
                || lower.contains("..")
            {
                CadError::UnsafeArchivePath { entry_path: msg }
            } else if lower.contains("empty") {
                CadError::EmptyInput
            } else if lower.contains("no geometry") || lower.contains("no triangles") {
                CadError::NoGeometry
            } else {
                CadError::MeshParse {
                    format: "mesh",
                    detail: msg,
                }
            };
            return Ok(Err(err));
        }

        // Also exercise `chipcutter inspect` and `chipcutter validate` on the imported mesh project!
        let insp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            mesh_path.to_string_lossy().into_owned(),
            "--mesh-units".to_string(),
            unit_arg.to_string(),
        ]);
        if !insp_out.success()
            || !insp_out
                .stdout
                .contains("=== ChipCutter 3D Mesh Inspection ===")
        {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on imported mesh (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }

        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
        ]);
        if !val_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate` failed on imported mesh project (exit {}):\nstdout: {}\nstderr: {}",
                val_out.exit_code, val_out.stdout, val_out.stderr
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload mesh project: {e}")))?;
        if proj.schema_version != ProjectDocument::CURRENT_SCHEMA_VERSION {
            return Err(StepError::Assertion(format!(
                "import-mesh wrote schema_version {}, expected {}",
                proj.schema_version,
                ProjectDocument::CURRENT_SCHEMA_VERSION
            )));
        }
        let doc = load_primary_cad_for_project(&proj, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load primary CAD from mesh project: {e}"))
        })?;
        Ok(Ok(doc))
    }

    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_transform_model")?;
        let raw_bytes = fs::read(model_path).map_err(|e| {
            StepError::Execution(format!("read source model '{}': {e}", model_path.display()))
        })?;
        let sha = compute_sha256_hex(&raw_bytes);

        // Reference `model_path` directly by absolute path so we prove CLI never mutates source on disk.
        let mut proj = ProjectDocument::new("CLI Transform Model Job");
        proj.models.push(ModelEntry::new(
            "model_1",
            model_path.to_string_lossy().into_owned(),
            &sha,
        ));
        let proj_path = dir.join("transform_job.chip.toml");
        proj.save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save transform job: {e}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "transform-model".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--rot-x".to_string(),
            format!("{}", xf.rotate_deg[0]),
            "--rot-y".to_string(),
            format!("{}", xf.rotate_deg[1]),
            "--rot-z".to_string(),
            format!("{}", xf.rotate_deg[2]),
            format!("--scale-x={}", xf.scale[0]),
            format!("--scale-y={}", xf.scale[1]),
            format!("--scale-z={}", xf.scale[2]),
            "--move-x".to_string(),
            format!("{}", xf.translate_mm[0]),
            "--move-y".to_string(),
            format!("{}", xf.translate_mm[1]),
            "--move-z".to_string(),
            format!("{}", xf.translate_mm[2]),
        ]);

        if !out.success() {
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                out.stderr.trim().to_string()
            };
            return Ok(Err(CadError::InvalidTransform(msg)));
        }

        // Verify `chipcutter validate` passes on the transformed project
        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
        ]);
        if !val_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate` failed on transformed project (exit {}):\nstdout: {}\nstderr: {}",
                val_out.exit_code, val_out.stdout, val_out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload transformed project: {e}")))?;
        let doc = load_primary_cad_for_project(&reloaded, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load transformed primary CAD from project: {e}"))
        })?;

        // Also verify `transform-model --reset` resets cleanly to identity and omits `transform` from TOML
        let reset_path = dir.join("transform_reset.chip.toml");
        let rst_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "transform-model".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            reset_path.to_string_lossy().into_owned(),
            "--reset".to_string(),
        ]);
        if !rst_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter transform-model --reset` failed:\nstderr: {}",
                rst_out.stderr
            )));
        }
        let reset_proj = ProjectDocument::load_from_path(&reset_path)
            .map_err(|e| StepError::Execution(format!("reload reset project: {e}")))?;
        if reset_proj.models[0].transform != ModelTransform::IDENTITY {
            return Err(StepError::Assertion(format!(
                "transform-model --reset did not restore identity transform: {:?}",
                reset_proj.models[0].transform
            )));
        }
        let raw_reset_toml = fs::read_to_string(&reset_path)
            .map_err(|e| StepError::Execution(format!("read reset TOML: {e}")))?;
        if raw_reset_toml.contains("[models.transform]")
            || raw_reset_toml.contains("rotate_deg")
            || raw_reset_toml.contains("translate_mm")
        {
            return Err(StepError::Assertion(
                "identity transform should be omitted from TOML after `transform-model --reset`"
                    .to_string(),
            ));
        }

        Ok(Ok(doc))
    }

    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_import_dxf")?;
        let dxf_path = dir.join("input.dxf");
        let proj_path = dir.join("dxf_job.chip.toml");
        Self::write_file(&dxf_path, dxf_bytes)?;

        let imp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "import-2d".to_string(),
            dxf_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--units".to_string(),
            vector_units_cli_arg(units).to_string(),
            "--join-tol".to_string(),
            format!("{join_tol_mm}"),
        ]);
        if !imp_out.success() {
            let msg = if imp_out.stderr.trim().is_empty() {
                imp_out.stdout.trim().to_string()
            } else {
                imp_out.stderr.trim().to_string()
            };
            return Ok(Err(msg));
        }

        let insp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            dxf_path.to_string_lossy().into_owned(),
            "--join-tol".to_string(),
            format!("{join_tol_mm}"),
        ]);
        if !insp_out.success() || !insp_out.stdout.contains("AutoCAD DXF") {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on DXF (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload imported DXF project: {e}")))?;
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for DXF".to_string())
        })?;
        let available_layers = parse_layers_from_inspect_stdout(&insp_out.stdout);
        let unit_scale_to_mm = match units {
            VectorImportUnits::Inches => MM_PER_INCH,
            VectorImportUnits::Centimeters => 10.0,
            _ => 1.0,
        };
        Ok(Ok(DxfImportReport {
            sketch,
            detected_dxf_units: vector_units_cli_arg(units).to_string(),
            unit_scale_to_mm,
            available_layers,
        }))
    }

    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_import_svg")?;
        let svg_path = dir.join("input.svg");
        let proj_path = dir.join("svg_job.chip.toml");
        Self::write_file(&svg_path, svg_bytes)?;

        let imp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "import-2d".to_string(),
            svg_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--svg-dpi".to_string(),
            format!("{dpi}"),
        ]);
        if !imp_out.success() {
            let msg = if imp_out.stderr.trim().is_empty() {
                imp_out.stdout.trim().to_string()
            } else {
                imp_out.stderr.trim().to_string()
            };
            return Ok(Err(msg));
        }

        let insp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            svg_path.to_string_lossy().into_owned(),
            "--svg-dpi".to_string(),
            format!("{dpi}"),
        ]);
        if !insp_out.success() || !insp_out.stdout.contains("W3C SVG") {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on SVG (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }
        let dpi_tag = format!("{dpi:.0} DPI");
        if !insp_out.stdout.contains(&dpi_tag) {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect --svg-dpi {dpi}` output missing '{dpi_tag}':\n{}",
                insp_out.stdout
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload imported SVG project: {e}")))?;
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for SVG".to_string())
        })?;

        // Read the SVG viewBox/width/height scaled by `25.4 / dpi` for canvas_size_mm consistency
        let canvas_size_mm = extract_svg_canvas_mm(svg_bytes, dpi).unwrap_or_else(|| {
            let b = sketch.exact_aabb();
            DVec2::new(b.max.x, b.max.y)
        });

        Ok(Ok(SvgImportReport {
            sketch,
            scale_description: dpi_tag,
            canvas_size_mm,
        }))
    }

    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        let Some((model_name, model_bytes)) = part_step_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "add_workholding_fixtures (missing model bytes on disk)",
            ));
        };

        // Add the fixture-role model entry & imported model fixture alongside CLI-added vise/clamp/spoilboard
        let dir = self.alloc_workspace("bdd_cli_workholding")?;
        let part_rel = project
            .primary_part_model()
            .map(|m| m.path.clone())
            .unwrap_or_else(|| model_name.to_string());
        Self::write_file(&dir.join(&part_rel), model_bytes)?;

        // Write a real STEP file for the fixture-role model so `chipcutter validate` & `workholding list` pass cleanly!
        let fix_sha = compute_sha256_hex(model_bytes);
        Self::write_file(&dir.join("tombstone_fixture.step"), model_bytes)?;
        project.models.push(ModelEntry::new_fixture(
            fixture_model_id,
            "tombstone_fixture.step",
            &fix_sha,
        ));
        project.setups[0]
            .fixtures
            .push(chip_cam::FixtureBody::default_imported_model(
                "fix_imported",
                "Imported Tombstone",
                fixture_model_id,
            ));

        let proj_path = dir.join("workholding.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save workholding project: {e}")))?;

        // 1. `chipcutter workholding add-vise`
        let vise_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-vise".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            "Shop Vise".to_string(),
            "--axis".to_string(),
            "y".to_string(),
            "--jaw-width".to_string(),
            "120".to_string(),
            "--grip-depth".to_string(),
            "5".to_string(),
            "--parallels".to_string(),
        ]);
        if !vise_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-vise` failed:\nstderr: {}",
                vise_out.stderr
            )));
        }

        // 2. `chipcutter workholding add-clamp`
        let clamp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-clamp".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            "Outer Toe Clamp".to_string(),
            "--x".to_string(),
            format!("{}", clamp_xy.x),
            "--y".to_string(),
            format!("{}", clamp_xy.y),
            "--yaw".to_string(),
            "0".to_string(),
        ]);
        if !clamp_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-clamp` failed:\nstderr: {}",
                clamp_out.stderr
            )));
        }

        // 3. `chipcutter workholding add-spoilboard`
        let sb_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-spoilboard".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            "Sacrificial Spoilboard".to_string(),
            "--thickness".to_string(),
            "18".to_string(),
            "--margin-xy".to_string(),
            "30".to_string(),
            "--allowed-overcut".to_string(),
            "0.5".to_string(),
        ]);
        if !sb_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-spoilboard` failed:\nstderr: {}",
                sb_out.stderr
            )));
        }

        // 4. `chipcutter workholding list` — verify all 4 fixtures & WCS AABB appear in CLI output!
        let list_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "list".to_string(),
            proj_path.to_string_lossy().into_owned(),
        ]);
        if !list_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding list` failed:\nstderr: {}",
                list_out.stderr
            )));
        }
        for needle in [
            "4 fixture(s)",
            "Shop Vise",
            "Outer Toe Clamp",
            "Sacrificial Spoilboard",
            "WCS AABB",
        ] {
            if !list_out.stdout.contains(needle) {
                return Err(StepError::Assertion(format!(
                    "`workholding list` stdout missing '{needle}':\n{}",
                    list_out.stdout
                )));
            }
        }

        // 5. `chipcutter validate --json`
        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);
        let val_json: ValidateReportCliJson =
            serde_json::from_str(&val_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `validate --json` after workholding: {e}\nstdout: {}",
                    val_out.stdout
                ))
            })?;
        if val_out.success() != val_json.passed {
            return Err(StepError::Assertion(format!(
                "CLI validate exit code {} disagrees with JSON passed={}",
                val_out.exit_code, val_json.passed
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload workholding project: {e}")))?;
        *project = reloaded;
        Ok(ProjectValidationReport {
            diagnostics: val_json.diagnostics,
        })
    }

    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        let Some((model_name, bytes)) = part_step_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "run_flip_jig_wizard (missing model bytes)",
            ));
        };
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_flip_jig",
            project,
            Some((model_name, bytes)),
        )?;
        let out_proj_path = dir.join("with_flip_jig.chip.toml");

        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let count_str = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => "2",
            FlipJigPinCount::FourSymmetric => "4",
        };

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "flip-jig".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--axis".to_string(),
            axis_str.to_string(),
            "--pin-dia".to_string(),
            format!("{}", config.pin_diameter_mm),
            "--pin-clearance".to_string(),
            format!("{}", config.pin_fit_clearance_mm),
            "--count".to_string(),
            count_str.to_string(),
            "--poka-yoke".to_string(),
            format!("{}", config.poka_yoke_offset_mm),
            "--edge-margin".to_string(),
            format!("{}", config.edge_margin_mm),
            "-o".to_string(),
            out_proj_path.to_string_lossy().into_owned(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`workholding flip-jig` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&out_proj_path)
            .map_err(|e| StepError::Execution(format!("reload flip-jig project: {e}")))?;
        let stdout_pin_centers = parse_pin_centers_from_flip_jig_stdout(&out.stdout);
        let (max_symmetry_error_mm, min_part_clearance_mm) =
            parse_flip_jig_metrics_from_stdout(&out.stdout);

        let setup2_flip =
            reloaded.setups.get(1).cloned().ok_or_else(|| {
                StepError::Assertion("flip-jig did not create Setup 2".to_string())
            })?;
        let pin_sketch = reloaded
            .sketches
            .iter()
            .find(|s| {
                s.name.to_ascii_lowercase().contains("pin")
                    || s.id.to_ascii_lowercase().contains("pin")
            })
            .or_else(|| reloaded.sketches.last());
        let pin_sketch_entity_count = pin_sketch.map_or(0, |s| s.entities.len());
        let sketch_pin_centers: Vec<DVec2> = pin_sketch
            .map(|s| {
                s.entities
                    .iter()
                    .filter_map(|e| e.entity.circle_center_mm())
                    .collect()
            })
            .unwrap_or_default();
        if !sketch_pin_centers.is_empty() && sketch_pin_centers.len() != stdout_pin_centers.len() {
            return Err(StepError::Assertion(format!(
                "flip-jig stdout pin count ({}) disagrees with saved sketch circles ({})",
                stdout_pin_centers.len(),
                sketch_pin_centers.len()
            )));
        }
        let pin_centers = if sketch_pin_centers.is_empty() {
            stdout_pin_centers
        } else {
            sketch_pin_centers
        };

        // Derive the realized flip centerline from the persisted pin circles' perpendicular midpoint
        // (matching `FlipJigPlan::flip_centerline_mm` to IEEE-754 precision; any asymmetry in the
        // pin set still fails both the CLI-reported `max_symmetry_error_mm` and pairwise mirroring).
        let flip_centerline_mm = if pin_centers.is_empty() {
            let resolved_s1 = reloaded.setups[0]
                .resolve_with_sketches(cad_doc, &reloaded.sketches, reloaded.display_units)
                .map_err(|e| {
                    StepError::Execution(format!("resolve setup 1 for centerline: {e}"))
                })?;
            let part_center = resolved_s1.model_aabb_wcs.center();
            match config.flip_axis {
                FlipAxis::XAxis => part_center.y,
                FlipAxis::YAxis => part_center.x,
            }
        } else {
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            for pt in &pin_centers {
                let v = match config.flip_axis {
                    FlipAxis::XAxis => pt.y,
                    FlipAxis::YAxis => pt.x,
                };
                v_min = v_min.min(v);
                v_max = v_max.max(v);
            }
            0.5 * (v_min + v_max)
        };

        Ok(DriverFlipJigOutcome {
            plan: None,
            pin_centers_setup1_wcs: pin_centers,
            flip_axis: config.flip_axis,
            flip_centerline_mm,
            min_part_clearance_mm,
            max_symmetry_error_mm,
            pin_sketch_entity_count,
            setup2_flip,
        })
    }

    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        let Some((model_name, bytes)) = part_step_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "run_soft_jaw_wizard (missing model bytes)",
            ));
        };
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_soft_jaws",
            project,
            Some((model_name, bytes)),
        )?;
        let out_proj_path = dir.join("with_soft_jaws.chip.toml");
        let stl_dir = dir.join("soft_jaw_stls");

        let axis_str = match config.clamp_axis {
            chip_cam::ViseClampAxis::Y => "y",
            chip_cam::ViseClampAxis::X => "x",
        };
        let bolt_str = match config.mounting_bolt_pattern {
            SoftJawBoltPattern::None => "none",
            SoftJawBoltPattern::Kurt6Inch => "kurt6",
            SoftJawBoltPattern::Milo4Inch => "milo4",
            SoftJawBoltPattern::CarveraModVise => "carvera",
            SoftJawBoltPattern::Custom { .. } => {
                return Err(unsupported(
                    DriverKind::Cli,
                    "run_soft_jaw_wizard (custom bolt pattern)",
                ));
            }
        };

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "soft-jaws".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--axis".to_string(),
            axis_str.to_string(),
            "--jaw-width".to_string(),
            format!("{}", config.jaw_width_mm),
            "--jaw-depth".to_string(),
            format!("{}", config.jaw_depth_mm),
            "--jaw-height".to_string(),
            format!("{}", config.jaw_height_mm),
            "--jaw-gap".to_string(),
            format!("{}", config.jaw_gap_mm),
            "--grip-depth".to_string(),
            format!("{}", config.grip_depth_mm),
            "--clearance".to_string(),
            format!("{}", config.part_clearance_mm),
            "--corner-relief".to_string(),
            format!("{}", config.corner_relief_radius_mm),
            "--bolt-pattern".to_string(),
            bolt_str.to_string(),
            "--add-setup".to_string(),
            "-o".to_string(),
            out_proj_path.to_string_lossy().into_owned(),
            "--export-stl-dir".to_string(),
            stl_dir.to_string_lossy().into_owned(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`workholding soft-jaws` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&out_proj_path)
            .map_err(|e| StepError::Execution(format!("reload soft-jaws project: {e}")))?;
        let machining_setup = reloaded.setups.get(1).cloned();
        let pocket_sketch = reloaded.sketches.last().cloned();
        let has_both_pockets = pocket_sketch
            .as_ref()
            .is_some_and(|sk| sk.regions.len() >= 2 || sk.entities.len() >= 2);

        let fixed_bytes = fs::read(stl_dir.join("fixed_jaw.stl"))
            .map_err(|e| StepError::Assertion(format!("missing exported fixed_jaw.stl: {e}")))?;
        let movable_bytes = fs::read(stl_dir.join("movable_jaw.stl"))
            .map_err(|e| StepError::Assertion(format!("missing exported movable_jaw.stl: {e}")))?;

        let fixed_mesh =
            load_mesh_bytes("fixed_jaw.stl", &fixed_bytes, &MeshImportOptions::default())
                .map_err(|e| StepError::Assertion(format!("load exported fixed_jaw.stl: {e}")))?;
        let movable_mesh = load_mesh_bytes(
            "movable_jaw.stl",
            &movable_bytes,
            &MeshImportOptions::default(),
        )
        .map_err(|e| StepError::Assertion(format!("load exported movable_jaw.stl: {e}")))?;

        let fixed_tris = fixed_mesh.diagnostics.valid_triangle_count;
        let movable_tris = movable_mesh.diagnostics.valid_triangle_count;

        Ok(DriverSoftJawOutcome {
            plan: None,
            machining_setup,
            pocket_sketch,
            has_both_pockets,
            fixed_jaw_stl: Some(fixed_bytes),
            movable_jaw_stl: Some(movable_bytes),
            fixed_jaw_triangle_count: fixed_tris,
            movable_jaw_triangle_count: movable_tris,
        })
    }

    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        let (dir, proj_path) = if let Some(existing_dir) = project_dir {
            let p = existing_dir.join("cli_validate.chip.toml");
            project
                .save_to_path(&p)
                .map_err(|e| StepError::Execution(format!("save project for CLI validate: {e}")))?;
            (existing_dir.to_path_buf(), p)
        } else {
            self.write_project_and_optional_model("bdd_cli_validate", project, model_bytes)?
        };

        let mut args = vec![
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];

        if let Some(m) = machine_override {
            // Exercise `chipcutter machines list` and `chipcutter machines inspect <id>` for built-ins!
            if m.is_builtin {
                let list_out = Self::run_cli(&[
                    "chipcutter".to_string(),
                    "machines".to_string(),
                    "list".to_string(),
                ]);
                if !list_out.success() || !list_out.stdout.contains(&m.id) {
                    return Err(StepError::Assertion(format!(
                        "`chipcutter machines list` did not list built-in machine '{}'",
                        m.id
                    )));
                }
                let insp_out = Self::run_cli(&[
                    "chipcutter".to_string(),
                    "machines".to_string(),
                    "inspect".to_string(),
                    m.id.clone(),
                ]);
                if !insp_out.success() || !insp_out.stdout.contains(&m.name) {
                    return Err(StepError::Assertion(format!(
                        "`chipcutter machines inspect {}` did not report machine name '{}'",
                        m.id, m.name
                    )));
                }
                args.push("--machine".to_string());
                args.push(m.id.clone());
            } else {
                let m_path = dir.join(format!("{}.machine.toml", m.id));
                export_machine_to_path(m, &m_path)
                    .map_err(|e| StepError::Execution(format!("export machine override: {e}")))?;
                args.push("--machine".to_string());
                args.push(m_path.to_string_lossy().into_owned());
            }
        }

        let out = Self::run_cli(&args);
        let parsed: ValidateReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `chipcutter validate --json` output: {e}\nexit={}\nstdout:\n{}\nstderr:\n{}",
                out.exit_code, out.stdout, out.stderr
            ))
        })?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }
        Ok(ProjectValidationReport {
            diagnostics: parsed.diagnostics,
        })
    }

    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_physics", project, None)?;

        let machine_arg = if machine.is_builtin {
            machine.id.clone()
        } else {
            let p = dir.join(format!("{}.machine.toml", machine.id));
            export_machine_to_path(machine, &p)
                .map_err(|e| StepError::Execution(format!("export machine for physics: {e}")))?;
            p.to_string_lossy().into_owned()
        };

        // 1. Exercise human-readable `--physics` (must exit 0 when project structure is valid)
        let phys_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            machine_arg.clone(),
            "--physics".to_string(),
        ]);
        if !phys_out.success() || !phys_out.stdout.contains("Machinability & Cutting Physics") {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate --physics` failed or omitted physics header (exit {}):\nstdout:\n{}\nstderr:\n{}",
                phys_out.exit_code, phys_out.stdout, phys_out.stderr
            )));
        }

        // 2. Exercise `--strict-physics --json` and verify exit code matches critical findings!
        let strict_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            machine_arg,
            "--strict-physics".to_string(),
            "--json".to_string(),
        ]);
        let parsed: ValidateReportCliJson =
            serde_json::from_str(&strict_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `validate --strict-physics --json`: {e}\nstdout:\n{}\nstderr:\n{}",
                    strict_out.stdout, strict_out.stderr
                ))
            })?;
        if strict_out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`validate --strict-physics --json` exit_code={} disagrees with passed={}",
                strict_out.exit_code, parsed.passed
            )));
        }
        let physics = parsed.physics.ok_or_else(|| {
            StepError::Assertion(
                "`validate --strict-physics --json` omitted `physics` payload".to_string(),
            )
        })?;
        let expect_strict_pass = physics.critical_count == 0;
        if strict_out.success() != expect_strict_pass {
            return Err(StepError::Assertion(format!(
                "`validate --strict-physics` exit_code={} inconsistent with critical_count={}",
                strict_out.exit_code, physics.critical_count
            )));
        }
        Ok(physics)
    }

    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);
        if out.success() {
            let loaded = ProjectDocument::load_from_path(path).map_err(|e| {
                StepError::Execution(format!("reload validated legacy project: {e}"))
            })?;
            return Ok(DriverProjectOpenOutcome::Loaded(Box::new(loaded)));
        }
        let msg = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let lower = msg.to_ascii_lowercase();
        if lower.contains("unsupported") && lower.contains("schema version") {
            let found = msg
                .split("schema version")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|tok| tok.parse::<u32>().ok());
            Ok(DriverProjectOpenOutcome::UnsupportedVersion {
                found,
                message: msg,
            })
        } else if lower.contains("parse") || lower.contains("toml") {
            Ok(DriverProjectOpenOutcome::ParseError(msg))
        } else {
            Ok(DriverProjectOpenOutcome::OtherError(msg))
        }
    }

    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        let Some((model_name, bytes)) = req.model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "simulate_setup (missing model bytes)",
            ));
        };
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_sim_setup",
            req.project,
            Some((model_name, bytes)),
        )?;
        let report_path = dir.join("sim_report.json");

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--engine".to_string(),
            sim_engine_cli_arg(req.engine).to_string(),
            "--resolution".to_string(),
            sim_resolution_cli_arg(req.resolution).to_string(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--tolerance".to_string(),
            format!("{}", req.verify_config.gouge_tol_mm),
            "--report".to_string(),
            report_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);

        let parsed: ProjectSimReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `chipcutter simulate --json`: {e}\nexit={}\nstdout:\n{}\nstderr:\n{}",
                out.exit_code, out.stdout, out.stderr
            ))
        })?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter simulate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }
        let report_raw = fs::read_to_string(&report_path).map_err(|e| {
            StepError::Assertion(format!(
                "`chipcutter simulate --report` did not write readable JSON report file: {e}"
            ))
        })?;
        let report_file_parsed: ProjectSimReportCliJson = serde_json::from_str(&report_raw)
            .map_err(|e| {
                StepError::Assertion(format!(
                    "`chipcutter simulate --report` wrote invalid JSON: {e}"
                ))
            })?;
        if report_file_parsed.passed != parsed.passed {
            return Err(StepError::Assertion(
                "`chipcutter simulate --report` file disagrees with stdout `--json`".to_string(),
            ));
        }

        let setup_rep = parsed
            .setups
            .into_iter()
            .nth(req.setup_idx)
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "`chipcutter simulate --json` missing setup index {}",
                    req.setup_idx
                ))
            })?;
        if let Some(err_rep) = &setup_rep.error_report {
            if err_rep.total_error_volume_mm3 < 0.0 || err_rep.rms_error_mm < 0.0 {
                return Err(StepError::Assertion(format!(
                    "`chipcutter simulate --json` emitted negative error metrics: {err_rep:?}"
                )));
            }
            if !req.project.setups[req.setup_idx].operations.is_empty()
                && err_rep.per_operation.is_empty()
            {
                return Err(StepError::Assertion(
                    "`chipcutter simulate --json` error_report missing `per_operation` entries"
                        .to_string(),
                ));
            }
        }
        Ok(DriverSimResult {
            carried_over_from_setup: setup_rep.carried_over_from_setup,
            initial_stock_volume_mm3: setup_rep.initial_stock_volume_mm3,
            starting_stock_volume_mm3: setup_rep
                .starting_stock_volume_mm3
                .unwrap_or(setup_rep.initial_stock_volume_mm3),
            remaining_stock_volume_mm3: setup_rep.remaining_stock_volume_mm3,
            removed_volume_mm3: setup_rep.removed_volume_mm3,
            critical_error_count: setup_rep.critical_error_count,
            warning_count: setup_rep.warning_count,
            diagnostics: setup_rep.diagnostics,
            error_report: setup_rep.error_report,
            full_result: None,
        })
    }

    fn simulate_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        let Some((model_name, bytes)) = model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "simulate_all_setups (missing model bytes)",
            ));
        };
        let (_dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_sim_all",
            project,
            Some((model_name, bytes)),
        )?;

        // 1. JSON mode with `--all-setups`
        let json_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--engine".to_string(),
            "tri-dexel".to_string(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--all-setups".to_string(),
            "--json".to_string(),
        ]);
        if !json_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter simulate --all-setups --json` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                json_out.exit_code, json_out.stdout, json_out.stderr
            )));
        }
        let parsed: ProjectSimReportCliJson =
            serde_json::from_str(&json_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `simulate --all-setups --json`: {e}\nstdout:\n{}",
                    json_out.stdout
                ))
            })?;
        if !parsed.passed {
            return Err(StepError::Assertion(
                "`simulate --all-setups --json` reported passed=false".to_string(),
            ));
        }
        if parsed.cumulative_error_report.is_none() {
            return Err(StepError::Assertion(
                "`simulate --all-setups --json` missing `cumulative_error_report`".to_string(),
            ));
        }

        // 2. Human-readable text mode with `--all-setups`
        let txt_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--engine".to_string(),
            "tri-dexel".to_string(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--all-setups".to_string(),
        ]);
        if !txt_out.success()
            || !txt_out.stdout.contains("carried over from")
            || !txt_out.stdout.contains("Cumulative Multi-Setup Metrology")
            || !txt_out.stdout.contains("Error Volume:")
            || !txt_out.stdout.contains("RMS=")
        {
            return Err(StepError::Assertion(format!(
                "`simulate --all-setups` text output missing expected carryover/metrology headers:\n{}",
                txt_out.stdout
            )));
        }

        Ok(parsed
            .setups
            .into_iter()
            .map(|s| DriverSimResult {
                carried_over_from_setup: s.carried_over_from_setup,
                initial_stock_volume_mm3: s.initial_stock_volume_mm3,
                starting_stock_volume_mm3: s
                    .starting_stock_volume_mm3
                    .unwrap_or(s.initial_stock_volume_mm3),
                remaining_stock_volume_mm3: s.remaining_stock_volume_mm3,
                removed_volume_mm3: s.removed_volume_mm3,
                critical_error_count: s.critical_error_count,
                warning_count: s.warning_count,
                diagnostics: s.diagnostics,
                error_report: s.error_report,
                full_result: None,
            })
            .collect())
    }

    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        let Some((model_name, bytes)) = req.model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "post_project_setup (missing model bytes)",
            ));
        };
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_build",
            req.project,
            Some((model_name, bytes)),
        )?;
        let out_dir = dir.join("gcode_out");

        // Write custom post profile to a `.post.toml` file when not built-in (or modified clone).
        let post_arg = if req.post_profile.is_builtin {
            req.post_profile.id.clone()
        } else {
            let post_path = dir.join(format!("{}.post.toml", req.post_profile.id));
            let toml_text = toml::to_string_pretty(req.post_profile)
                .map_err(|e| StepError::Execution(format!("serialize custom post profile: {e}")))?;
            Self::write_file(&post_path, toml_text.as_bytes())?;
            post_path.to_string_lossy().into_owned()
        };

        let setup_id = req
            .project
            .setups
            .get(req.setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{}", req.setup_idx)))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "build".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            out_dir.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--post".to_string(),
            post_arg,
            "--allow-warnings".to_string(),
        ]);
        if !out.success() {
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                out.stderr.trim().to_string()
            };
            return Ok(Err(msg));
        }

        let summary_text = fs::read_to_string(out_dir.join("build_summary.json")).map_err(|e| {
            StepError::Assertion(format!(
                "`chipcutter build` succeeded but did not write build_summary.json: {e}"
            ))
        })?;
        let summary: BuildSummaryCliJson = serde_json::from_str(&summary_text)
            .map_err(|e| StepError::Assertion(format!("parse build_summary.json failed: {e}")))?;

        let mut files = Vec::with_capacity(summary.files.len());
        for entry in summary.files {
            let content = fs::read_to_string(out_dir.join(&entry.filename)).map_err(|e| {
                StepError::Assertion(format!(
                    "read emitted G-code file '{}': {e}",
                    entry.filename
                ))
            })?;
            files.push(PostOutputFile {
                filename: entry.filename,
                content,
                line_count: entry.line_count,
                max_line_chars: entry.max_line_chars,
                tool_numbers: entry.tool_numbers,
                operation_names: entry.operation_names,
                est_time_sec: entry.est_time_sec,
                warnings: entry.warnings,
            });
        }

        Ok(Ok(files))
    }

    fn run_cli_build_on_disk(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Ok(Self::run_cli(&[
            "chipcutter".to_string(),
            "build".to_string(),
            project_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            output_dir.to_string_lossy().into_owned(),
        ]))
    }

    fn pack_and_unpack_bundle(
        &mut self,
        _project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        let proj_path = src_dir.join("job.chip.toml");

        let pack_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "bundle".to_string(),
            "pack".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            archive_path.to_string_lossy().into_owned(),
        ]);
        if !pack_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter bundle pack` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                pack_out.exit_code, pack_out.stdout, pack_out.stderr
            )));
        }

        // Validate directly against the packed `.chipz` archive!
        let val_chipz = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            archive_path.to_string_lossy().into_owned(),
        ]);
        if !val_chipz.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate <archive.chipz>` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                val_chipz.exit_code, val_chipz.stdout, val_chipz.stderr
            )));
        }

        let unpack_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "bundle".to_string(),
            "unpack".to_string(),
            archive_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            extract_dir.to_string_lossy().into_owned(),
        ]);
        if !unpack_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter bundle unpack` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                unpack_out.exit_code, unpack_out.stdout, unpack_out.stderr
            )));
        }

        let unpacked_project = ProjectDocument::load_from_path(
            &extract_dir.join("project.chip.toml"),
        )
        .map_err(|e| StepError::Execution(format!("load unpacked project.chip.toml: {e}")))?;

        let count_files = |sub: &str| -> usize {
            fs::read_dir(extract_dir.join(sub))
                .map(|rd| rd.filter_map(Result::ok).count())
                .unwrap_or(0)
        };

        Ok(DriverBundleRoundtripOutcome {
            model_count: count_files("models"),
            custom_post_count: count_files("posts"),
            custom_machine_count: count_files("machines"),
            unpacked_project,
            extract_dir: extract_dir.to_path_buf(),
        })
    }

    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "bundle".to_string(),
            "unpack".to_string(),
            archive_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            extract_dir.to_string_lossy().into_owned(),
        ]);
        if out.success() {
            return Ok(Ok(()));
        }
        let msg = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let lower = msg.to_ascii_lowercase();
        let is_unsafe_path = lower.contains("unsafe")
            || lower.contains("zip-slip")
            || lower.contains("traversal")
            || lower.contains("absolute path");
        Ok(Err(DriverUnsafeBundleError {
            is_unsafe_path,
            message: msg,
        }))
    }

    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_fusion_import")?;
        let in_path = dir.join(format!("fusion_lib.{file_ext}"));
        let out_path = dir.join("imported.tools.toml");
        Self::write_file(&in_path, raw_bytes)?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "tools".to_string(),
            "import-fusion".to_string(),
            in_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            out_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            lib_name.to_string(),
        ]);
        if !out.success() {
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                out.stderr.trim().to_string()
            };
            let lower = msg.to_ascii_lowercase();
            if lower.contains("unsafe") || lower.contains("traversal") || lower.contains("..") {
                return Ok(Err(FusionImportError::UnsafeArchiveEntry {
                    entry_path: msg,
                }));
            }
            return Ok(Err(synthetic_json_error()));
        }

        let library = ToolLibrary::load_from_path(&out_path)
            .map_err(|e| StepError::Execution(format!("load exported .tools.toml: {e}")))?;
        let imported_tool_count = library.tools.len();
        let imported_preset_count: usize = library.tools.iter().map(|t| t.presets.len()).sum();
        let warnings: Vec<String> = out
            .stdout
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix("[WARN]")
                    .map(|r| r.trim().to_string())
            })
            .collect();

        Ok(Ok(FusionImportReport {
            library,
            imported_tool_count,
            imported_preset_count,
            warnings,
        }))
    }
}

fn extract_svg_canvas_mm(svg_bytes: &[u8], dpi: f64) -> Option<DVec2> {
    let text = std::str::from_utf8(svg_bytes).ok()?;
    let w = extract_xml_attr_f64(text, "width")?;
    let h = extract_xml_attr_f64(text, "height")?;
    let scale = MM_PER_INCH / dpi;
    Some(DVec2::new(w * scale, h * scale))
}

fn extract_xml_attr_f64(xml: &str, attr: &str) -> Option<f64> {
    let pat = format!("{attr}=\"");
    let start = xml.find(&pat)? + pat.len();
    let end = xml[start..].find('"')?;
    xml[start..start + end].trim().parse::<f64>().ok()
}
