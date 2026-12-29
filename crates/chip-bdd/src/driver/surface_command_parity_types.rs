//! Driver-neutral request, outcome, and observation DTOs for command-line completeness,
//! automation fixture/carryover parity, canonical report DTO parity, desktop safety gates,
//! and machine setup library commands / load-time drift re-sync.

use std::path::PathBuf;

use chip_project::{MachineLibraryDriftReport, ProjectDocument};

use crate::steps::params::{
    AdvisorFixScope, CanonicalDtoReportKind, CliCompletenessFault, CliKeepoutCompletenessAction,
    CliSketchCompletenessAction, CliWorkholdingCompletenessAction, MachineSetupCatalogKind,
};

/// Observation returned after executing a command-line completeness action.
#[derive(Debug, Clone)]
pub struct CliCompletenessObs {
    pub reloaded_project: ProjectDocument,
    pub json_output: serde_json::Value,
    pub detail_id: String,
    pub exit_code: i32,
    pub stderr: String,
}

/// Observation returned after executing an automation fixture update, default clearance,
/// carryover build, or filtered advisor check.
#[derive(Debug, Clone, Default)]
pub struct McpParityObs {
    pub fixture_clearance_mm: Option<f64>,
    pub carryover_setups_passed: usize,
    pub carryover_used_tridexel: bool,
    pub provenance_warnings: Vec<String>,
    pub filtered_op_count: Option<usize>,
    pub rejected: bool,
    pub error_message: String,
}

/// Observation returned after running cross-surface advisor auto-fix.
#[derive(Debug, Clone, Default)]
pub struct AdvisorFixScopeObs {
    pub applied_count: usize,
    pub remaining_warning_count: usize,
    pub remaining_critical_count: usize,
}

/// Observation returned after emitting a canonical JSON report DTO on any surface.
#[derive(Debug, Clone)]
pub struct CanonicalDtoObs {
    pub kind: CanonicalDtoReportKind,
    pub raw_json: String,
    pub adapter_name_present: bool,
}

/// Observation returned from desktop GUI safety gates (backplot tally, invariant validation,
/// batch export gate).
#[derive(Debug, Clone, Default)]
pub struct DesktopSafetyGateObs {
    pub backplot_sim_error_count: usize,
    pub validation_messages: Vec<String>,
    pub export_blocked: bool,
    pub export_unverified_warning_recorded: bool,
    pub exported_file_count: usize,
}

/// Observation returned from typed machine setup library commands and drift detection/re-sync.
#[derive(Debug, Clone, Default)]
pub struct MachineLibraryObs {
    pub catalog_kind: Option<MachineSetupCatalogKind>,
    pub entry_id: String,
    pub entry_present: bool,
    pub rejected_read_only: bool,
    pub error_message: String,
    pub observed_project_tool_dia_mm: Option<f64>,
    pub dependent_op_dirty: bool,
    pub pending_edit_history_len: usize,
    pub drift_report: Option<MachineLibraryDriftReport>,
    pub drift_prompt_shown: bool,
}

/// Cross-driver command request dispatched through [`crate::driver::BddDriver::surface_command_parity_execute`].
#[derive(Debug, Clone)]
pub enum SurfaceCommandParityRequest {
    // ── CLI Completeness ─────────────────────────────────────────────────────────────
    CliWorkholding {
        action: CliWorkholdingCompletenessAction,
    },
    CliOpSetTabs {
        tab_width_mm: f64,
    },
    CliOpMaterializePreset,
    CliKeepout {
        action: CliKeepoutCompletenessAction,
    },
    CliSketch {
        action: CliSketchCompletenessAction,
    },
    CliProjectEditModel,
    CliCompletenessFault {
        fault: CliCompletenessFault,
    },

    // ── MCP Parity ───────────────────────────────────────────────────────────────────
    McpUpdateViseClearance {
        new_clearance_mm: f64,
    },
    McpAttachImportedFixtureDefaultClearance,
    McpBuildCarryoverWithCustomPost,
    McpAdvisorCheckFilteredSecondOp,
    McpUpdateMissingFixture,

    // ── Cross-Surface Advisor, Canonical DTOs, & Desktop Safety Gates ────────────────
    RunAdvisorFixScope {
        scope: AdvisorFixScope,
    },
    EmitCanonicalDto {
        kind: CanonicalDtoReportKind,
    },
    DesktopBackplotPlungeCollision,
    DesktopValidateMultiPartTravel,
    DesktopBatchExportCriticalBlocked,
    DesktopBatchExportUnverifiedOverride,

    // ── Machine Setup Library Commands & Drift Re-Sync ───────────────────────────────
    LibraryCreateCustom {
        config_dir: PathBuf,
        catalog: MachineSetupCatalogKind,
    },
    LibraryMutateBuiltin {
        config_dir: PathBuf,
        catalog: MachineSetupCatalogKind,
    },
    LibraryDeleteCustom {
        config_dir: PathBuf,
        catalog: MachineSetupCatalogKind,
    },
    LibrarySeedDriftedProject {
        config_dir: PathBuf,
        project_path: PathBuf,
        orig_dia_mm: f64,
        updated_global_dia_mm: Option<f64>,
    },
    LibraryUpdateGlobalToolDia {
        config_dir: PathBuf,
        project_path: PathBuf,
        new_dia_mm: f64,
    },
    DesktopOpenDriftedAndResync {
        config_dir: PathBuf,
        project_path: PathBuf,
    },
    DesktopUndoAfterDriftResync,
    DesktopOpenDriftedAndKeep {
        config_dir: PathBuf,
        project_path: PathBuf,
    },
    InspectDriftedProjectNonDestructive {
        config_dir: PathBuf,
        project_path: PathBuf,
    },
}

/// Structured outcome returned by [`crate::driver::BddDriver::surface_command_parity_execute`].
#[derive(Debug, Clone)]
pub enum SurfaceCommandParityOutcome {
    CliCompleteness(Box<CliCompletenessObs>),
    McpParity(McpParityObs),
    AdvisorFixScope(AdvisorFixScopeObs),
    CanonicalDto(CanonicalDtoObs),
    DesktopSafetyGate(DesktopSafetyGateObs),
    MachineLibrary(MachineLibraryObs),
}

/// Scenario-scoped state stored on [`crate::world::BddWorld`] for command-completeness, DTO
/// parity, desktop safety gates, and machine setup library / drift scenarios.
#[derive(Debug, Default)]
pub struct SurfaceCommandParityState {
    pub cli_obs: Option<CliCompletenessObs>,
    pub mcp_obs: Option<McpParityObs>,
    pub advisor_obs: Option<AdvisorFixScopeObs>,
    pub dto_obs: Option<CanonicalDtoObs>,
    pub gui_gate_obs: Option<DesktopSafetyGateObs>,
    pub lib_obs: Option<MachineLibraryObs>,
    pub isolated_config_dir: Option<PathBuf>,
    pub isolated_project_path: Option<PathBuf>,
    pub temp_root: Option<PathBuf>,
    pub seeded_orig_dia_mm: Option<f64>,
}

impl Drop for SurfaceCommandParityState {
    fn drop(&mut self) {
        if let Some(dir) = self.temp_root.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub const CUSTOM_GLOBAL_TOOL_ID: &str = "user_shop_endmill_6";
pub const CUSTOM_USER_MACHINE_ID: &str = "shop-custom-mill";
pub const CUSTOM_USER_POST_ID: &str = "shop_custom_grbl";

/// Builds a valid user-owned flat endmill of `diameter_mm` with a default aluminum preset.
pub fn build_custom_shop_tool(id: &str, diameter_mm: f64) -> chip_tools::Tool {
    let mut t = chip_tools::Tool {
        id: chip_tools::ToolId(id.to_string()),
        tool_number: 41,
        length_offset_number: 41,
        diameter_offset_number: 41,
        name: format!("Shop Custom {diameter_mm:.2}mm Flat"),
        vendor: Some("Shop".to_string()),
        product_id: None,
        native_unit: chip_math::DisplayUnit::Millimeter,
        spindle_direction: chip_tools::SpindleDirection::Cw,
        default_coolant: chip_tools::CoolantMode::Flood,
        stickout_length_mm: 24.0,
        geometry: chip_tools::CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 16.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: Vec::new(),
    };
    t.presets
        .push(chip_tools::CuttingPreset::from_surface_speed(
            chip_tools::SurfaceSpeedPresetSpec {
                id: "alu_shop",
                name: "Aluminum Shop",
                material: "Aluminum 6061-T6",
                diameter_mm,
                flutes: 3,
                surface_speed_m_min: 180.0,
                chipload_mm_tooth: 0.04,
                default_stepdown_mm: 1.5,
                default_stepover_mm: diameter_mm * 0.4,
                coolant_override: Some(chip_tools::CoolantMode::Flood),
            },
        ));
    t
}

/// Seeds a standalone saved `.chip.toml` project referencing `CUSTOM_GLOBAL_TOOL_ID` at
/// `orig_dia_mm`, plus an isolated global tool library in `config_dir` (optionally updated to
/// `updated_global_dia_mm` so load-time drift exists immediately).
pub fn seed_isolated_drifted_project_on_disk(
    config_dir: &std::path::Path,
    project_path: &std::path::Path,
    orig_dia_mm: f64,
    updated_global_dia_mm: Option<f64>,
) -> Result<(), crate::registry::StepError> {
    std::fs::create_dir_all(config_dir)
        .map_err(|e| crate::registry::StepError::Execution(format!("mkdir config_dir: {e}")))?;
    if let Some(parent) = project_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            crate::registry::StepError::Execution(format!("mkdir project parent: {e}"))
        })?;
    }

    let orig_tool = build_custom_shop_tool(CUSTOM_GLOBAL_TOOL_ID, orig_dia_mm);
    let global_tool_path = config_dir.join("default.tools.toml");
    let mut lib_session = chip_tools::ToolLibrarySession::load_or_empty(
        global_tool_path,
        chip_machines::builtin_global_tool_ids(),
    )
    .map_err(|e| crate::registry::StepError::Execution(format!("init global tool lib: {e}")))?;
    lib_session
        .execute(chip_tools::ToolLibraryCommand::UpsertTool {
            tool: Box::new(orig_tool.clone()),
        })
        .map_err(|e| crate::registry::StepError::Execution(format!("seed global tool: {e}")))?;

    let mut doc = ProjectDocument::new("Drift Isolation Job");
    doc.machine_id = Some("generic".to_string());
    doc.tools.push(orig_tool);
    if let Some(setup) = doc.setups.first_mut() {
        setup.post_profile = "grbl".to_string();
        let mut op = chip_cam::Operation::new(
            "op_face_drift",
            "Face Drift Check",
            chip_cam::OperationKind::Facing,
        );
        op.tool_id = Some(chip_tools::ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()));
        op.runtime_status = chip_cam::OperationStatus::Clean;
        setup.operations.push(op);
    }
    doc.save_to_path(project_path)
        .map_err(|e| crate::registry::StepError::Execution(format!("save drift project: {e}")))?;

    if let Some(new_dia) = updated_global_dia_mm {
        let updated = build_custom_shop_tool(CUSTOM_GLOBAL_TOOL_ID, new_dia);
        lib_session
            .execute(chip_tools::ToolLibraryCommand::UpsertTool {
                tool: Box::new(updated),
            })
            .map_err(|e| {
                crate::registry::StepError::Execution(format!("update global tool: {e}"))
            })?;
    }
    Ok(())
}
