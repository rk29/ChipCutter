//! Cross-surface advisor severity scope parity, canonical JSON report DTO parity, and desktop
//! GUI safety gate steps (`behavior/project/cross_surface_report_dto_and_advisor_parity.feature`).

use chip_cam::{OperationKind, SetupPartPlacement};
use chip_math::ParamLength;
use chip_project::{
    ProjectCommand,
    reports::{
        AdvisorFixReportJson, BuildSummaryJson, ClExportBundle, GenerateReportJson,
        ProjectSimReportJson, VerifyGcodeReportJson,
    },
};

use crate::{
    builders::geometry::build_block_step_and_doc_named,
    driver::surface_command_parity_types::{
        AdvisorFixScopeObs, CanonicalDtoObs, DesktopSafetyGateObs, SurfaceCommandParityOutcome,
        SurfaceCommandParityRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::{AdvisorFixScope, CanonicalDtoReportKind},
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a pocket operation with warning-only machinability findings",
        given_pocket_op_with_warning_only_findings,
    );
    reg.when_template(
        "I run machinability auto-fix with {scope:AdvisorFixScope} scope",
        when_run_advisor_fix_scope,
    );
    reg.then(
        "the advisor auto-fix report applies 0 fixes",
        then_advisor_fix_applied_zero,
    );
    reg.then(
        "the advisor auto-fix report records remaining warning findings",
        then_advisor_fix_has_remaining_warnings,
    );
    reg.then(
        "the advisor auto-fix report applies at least 1 fix",
        then_advisor_fix_applied_at_least_one,
    );

    reg.when_template(
        "I emit canonical {report:CanonicalDtoReportKind} JSON output on the active surface",
        when_emit_canonical_dto,
    );
    reg.then_template(
        "the emitted {report:CanonicalDtoReportKind} JSON deserializes into the canonical report schema",
        then_canonical_dto_deserializes,
    );

    reg.given(
        "a standalone G-code program containing a rapid plunge into stock",
        given_standalone_gcode_plunge,
    );
    reg.when(
        "I run desktop G-code backplot simulation",
        when_desktop_backplot_sim,
    );
    reg.then(
        "the desktop backplot report tallies at least 1 simulation error diagnostic",
        then_desktop_backplot_has_sim_error,
    );

    reg.given(
        "a multi-part desktop project exceeding the active machine travel envelope",
        given_multipart_exceeding_machine_travel,
    );
    reg.when(
        "I trigger desktop Validate Project Invariants",
        when_desktop_validate_invariants,
    );
    reg.then(
        "desktop project validation reports a machine travel limit diagnostic",
        then_desktop_validation_reports_travel_limit,
    );

    reg.given(
        "a desktop project with a critical simulation collision diagnostic",
        given_desktop_project_critical_collision,
    );
    reg.when(
        "I attempt desktop Export All Setups without safety override",
        when_desktop_batch_export_without_override,
    );
    reg.then(
        "desktop batch export is blocked by the simulation safety gate",
        then_desktop_batch_export_blocked,
    );

    reg.given(
        "a desktop project with generated toolpaths and no completed simulation",
        given_desktop_project_unverified_generated,
    );
    reg.when(
        "I request desktop Export All Setups with unverified-export override confirmed",
        when_desktop_batch_export_unverified_override,
    );
    reg.then(
        "desktop batch export emits G-code files after recording the unverified warning",
        then_desktop_batch_export_emitted_with_warning,
    );
}

fn given_pocket_op_with_warning_only_findings(world: &mut BddWorld) -> Result<(), StepError> {
    // Ensure a clean tool with both Aluminum 6061 and Machinable Wax presets so switching
    // workpiece material without `--apply-presets` yields a deterministic Warning-only
    // preset-mismatch finding (0 Critical, >= 1 fixable Warning).
    let starter = chip_tools::default_starter_tool_library();
    let mut tool = starter.tools[0].clone();
    tool.id = chip_tools::ToolId("t_warn_preset".to_string());
    tool.tool_number = 1;
    let al_preset_id = tool
        .presets
        .iter()
        .find(|p| p.material_id.as_deref() == Some("aluminum-6061"))
        .map(|p| p.id.clone())
        .unwrap_or_else(|| {
            let mut p = tool.presets[0].clone();
            p.id = "al_6061_warn".to_string();
            p.name = "Al 6061".to_string();
            p.material_id = Some("aluminum-6061".to_string());
            tool.presets.push(p);
            "al_6061_warn".to_string()
        });
    if !tool
        .presets
        .iter()
        .any(|p| p.material_id.as_deref() == Some("machinable-wax"))
    {
        let mut wax = tool.presets[0].clone();
        wax.id = "wax_warn".to_string();
        wax.name = "Machinable Wax".to_string();
        wax.material_id = Some("machinable-wax".to_string());
        tool.presets.push(wax);
    }
    let setup_id = world
        .project_doc()
        .and_then(|d| d.setups.first())
        .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
    let mut sk = chip_sketch::SketchLayer::new("sk_adv_warn", "Advisor Warn Sketch", setup_id);
    sk.entities.push(chip_sketch::SketchEntityEntry {
        id: "r_warn".to_string(),
        name: "Pocket Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: chip_sketch::SketchEntity::Rectangle {
            anchor: chip_sketch::RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(24.0),
            height: ParamLength::from_mm(16.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    world.execute_project_command(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx: 0,
        kind: OperationKind::Pocket2D,
        adaptive_2d: false,
        name: Some("Preset Mismatch Warning Pocket".to_string()),
        tool_id: None,
        tool_library: None,
        explicit_id: Some("op_warn".to_string()),
    })?;
    world.execute_project_command(ProjectCommand::AssignOperationTool {
        setup_idx: 0,
        op_idx: 0,
        tool,
        preset_id: Some(al_preset_id),
        clear_feed_overrides: true,
    })?;
    let mut op = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".into()))?
        .setups[0]
        .operations[0]
        .clone();
    op.selections = vec![chip_cam::GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_adv_warn".to_string(),
        entity_id: "r_warn".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, 0.0);
    op.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, -2.0);
    op.passes.max_stepdown = ParamLength::from_mm(1.0);
    world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx: 0,
        op_idx: 0,
        operation: Box::new(op),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;
    // Switch workpiece material without `--apply-presets` so the op holds a Warning-only mismatch.
    world.execute_project_command(
        ProjectCommand::update_project_properties()
            .with_workpiece_material(chip_tools::ProjectMaterialSelection::builtin(
                "machinable-wax",
            ))
            .with_apply_matching_presets(false)
            .build(),
    )?;
    Ok(())
}

fn when_run_advisor_fix_scope(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let scope: AdvisorFixScope = args.param("scope")?;
    let out =
        world.dispatch_surface_command_parity(SurfaceCommandParityRequest::RunAdvisorFixScope {
            scope,
        })?;
    if let SurfaceCommandParityOutcome::AdvisorFixScope(obs) = out {
        world.surface_command_parity.advisor_obs = Some(obs);
    }
    Ok(())
}

fn then_advisor_fix_applied_zero(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .advisor_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 advisor_obs".into()))?;
    verify_advisor_fix_applied_zero(obs)
}

pub(crate) fn verify_advisor_fix_applied_zero(obs: &AdvisorFixScopeObs) -> Result<(), StepError> {
    if obs.applied_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 applied fixes in critical-only mode, got {}",
            obs.applied_count
        )));
    }
    Ok(())
}

fn then_advisor_fix_has_remaining_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .advisor_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 advisor_obs".into()))?;
    verify_advisor_fix_has_remaining_warnings(obs)
}

pub(crate) fn verify_advisor_fix_has_remaining_warnings(
    obs: &AdvisorFixScopeObs,
) -> Result<(), StepError> {
    if obs.remaining_warning_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 remaining warning finding after critical-only auto-fix".into(),
        ));
    }
    Ok(())
}

fn then_advisor_fix_applied_at_least_one(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .advisor_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 advisor_obs".into()))?;
    verify_advisor_fix_applied_at_least_one(obs)
}

pub(crate) fn verify_advisor_fix_applied_at_least_one(
    obs: &AdvisorFixScopeObs,
) -> Result<(), StepError> {
    if obs.applied_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 applied fix in all-severities mode, got 0".into(),
        ));
    }
    Ok(())
}

fn when_emit_canonical_dto(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let kind: CanonicalDtoReportKind = args.param("report")?;
    let out = world
        .dispatch_surface_command_parity(SurfaceCommandParityRequest::EmitCanonicalDto { kind })?;
    if let SurfaceCommandParityOutcome::CanonicalDto(obs) = out {
        world.surface_command_parity.dto_obs = Some(obs);
    }
    Ok(())
}

fn then_canonical_dto_deserializes(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let kind: CanonicalDtoReportKind = args.param("report")?;
    let obs = world
        .surface_command_parity
        .dto_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 dto_obs".into()))?;
    verify_canonical_dto_deserializes(obs, kind)
}

pub(crate) fn verify_canonical_dto_deserializes(
    obs: &CanonicalDtoObs,
    expected_kind: CanonicalDtoReportKind,
) -> Result<(), StepError> {
    if obs.kind != expected_kind {
        return Err(StepError::Assertion(format!(
            "DTO kind mismatch: expected {expected_kind:?}, got {:?}",
            obs.kind
        )));
    }
    match expected_kind {
        CanonicalDtoReportKind::GenerateReport => {
            let dto: GenerateReportJson = serde_json::from_str(&obs.raw_json)
                .map_err(|e| StepError::Assertion(format!("invalid GenerateReportJson: {e}")))?;
            if dto.project_name.trim().is_empty() {
                return Err(StepError::Assertion(
                    "empty GenerateReportJson.project_name".into(),
                ));
            }
        }
        CanonicalDtoReportKind::ClExportBundle => {
            let dto: ClExportBundle = serde_json::from_str(&obs.raw_json)
                .map_err(|e| StepError::Assertion(format!("invalid ClExportBundle: {e}")))?;
            if dto.schema_version == 0 || dto.setups.is_empty() {
                return Err(StepError::Assertion("empty ClExportBundle setups".into()));
            }
        }
        CanonicalDtoReportKind::BuildSummary => {
            let dto: BuildSummaryJson = serde_json::from_str(&obs.raw_json)
                .map_err(|e| StepError::Assertion(format!("invalid BuildSummaryJson: {e}")))?;
            if dto.files.is_empty() {
                return Err(StepError::Assertion(
                    "BuildSummaryJson emitted 0 files".into(),
                ));
            }
        }
        CanonicalDtoReportKind::AdvisorFixReport => {
            let dto: AdvisorFixReportJson = serde_json::from_str(&obs.raw_json)
                .map_err(|e| StepError::Assertion(format!("invalid AdvisorFixReportJson: {e}")))?;
            if dto.project_name.trim().is_empty() {
                return Err(StepError::Assertion(
                    "empty AdvisorFixReportJson.project_name".into(),
                ));
            }
        }
        CanonicalDtoReportKind::VerifyGcodeReport => {
            let dto: VerifyGcodeReportJson = serde_json::from_str(&obs.raw_json)
                .map_err(|e| StepError::Assertion(format!("invalid VerifyGcodeReportJson: {e}")))?;
            if dto
                .backend
                .as_ref()
                .is_none_or(|b| b.adapter_name.trim().is_empty())
            {
                return Err(StepError::Assertion(
                    "empty VerifyGcodeReportJson.backend.adapter_name".into(),
                ));
            }
        }
        CanonicalDtoReportKind::ProjectSimReport => {
            let dto: ProjectSimReportJson = serde_json::from_str(&obs.raw_json)
                .map_err(|e| StepError::Assertion(format!("invalid ProjectSimReportJson: {e}")))?;
            let first = dto
                .setups
                .first()
                .ok_or_else(|| StepError::Assertion("ProjectSimReportJson has 0 setups".into()))?;
            if first.backend.adapter_name.trim().is_empty()
                || !first.initial_stock_volume_mm3.is_finite()
            {
                return Err(StepError::Assertion(
                    "ProjectSimReportJson missing backend.adapter_name or finite metrics".into(),
                ));
            }
        }
    }
    Ok(())
}

fn given_standalone_gcode_plunge(world: &mut BddWorld) -> Result<(), StepError> {
    world.install_project(chip_project::ProjectDocument::new("Standalone Backplot"));
    Ok(())
}

fn when_desktop_backplot_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopBackplotPlungeCollision,
    )?;
    if let SurfaceCommandParityOutcome::DesktopSafetyGate(obs) = out {
        world.surface_command_parity.gui_gate_obs = Some(obs);
    }
    Ok(())
}

fn then_desktop_backplot_has_sim_error(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .gui_gate_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 gui_gate_obs".into()))?;
    verify_desktop_backplot_has_sim_error(obs)
}

pub(crate) fn verify_desktop_backplot_has_sim_error(
    obs: &DesktopSafetyGateObs,
) -> Result<(), StepError> {
    if obs.backplot_sim_error_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 desktop backplot sim_error diagnostic, got 0".into(),
        ));
    }
    Ok(())
}

fn given_multipart_exceeding_machine_travel(world: &mut BddWorld) -> Result<(), StepError> {
    let (step_a, doc_a) = build_block_step_and_doc_named("part_a.step", 40.0, 30.0, 10.0)?;
    let (step_b, _doc_b) = build_block_step_and_doc_named("part_b.step", 40.0, 30.0, 10.0)?;
    let mut proj = chip_project::ProjectDocument::new("Multi-Part Travel Overflow");
    proj.machine_id = Some("carvera-z1".to_string());
    proj.models.push(chip_project::ModelEntry::new(
        "m_a",
        "part_a.step",
        chip_project::compute_sha256_hex(step_a.as_bytes()),
    ));
    proj.models.push(chip_project::ModelEntry::new(
        "m_b",
        "part_b.step",
        chip_project::compute_sha256_hex(step_b.as_bytes()),
    ));
    world.install_project(proj);
    world.cad_doc = Some(doc_a);
    world.set_primary_model_bytes("part_a.step", step_a.into_bytes());
    world.register_model_bytes("part_b.step", step_b.into_bytes());
    world.execute_project_command(ProjectCommand::ReplaceSetupPartPlacements {
        setup_idx: 0,
        placements: vec![
            SetupPartPlacement {
                model_id: "m_a".to_string(),
                body_index: Some(0),
                body_name_hint: None,
                instance_id: None,
                pattern_id: None,
                included: true,
                transform: chip_cam::SetupModelTransform::IDENTITY,
                mirror_x: false,
                mirror_y: false,
            },
            SetupPartPlacement {
                model_id: "m_b".to_string(),
                body_index: Some(0),
                body_name_hint: None,
                instance_id: None,
                pattern_id: None,
                included: true,
                transform: chip_cam::SetupModelTransform {
                    rotate_deg: [0.0, 0.0, 0.0],
                    translate_mm: [600.0, 0.0, 0.0],
                },
                mirror_x: false,
                mirror_y: false,
            },
        ],
        undo_label: None,
    })?;
    Ok(())
}

fn when_desktop_validate_invariants(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopValidateMultiPartTravel,
    )?;
    if let SurfaceCommandParityOutcome::DesktopSafetyGate(obs) = out {
        world.surface_command_parity.gui_gate_obs = Some(obs);
    }
    Ok(())
}

fn then_desktop_validation_reports_travel_limit(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .gui_gate_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 gui_gate_obs".into()))?;
    verify_desktop_validation_reports_travel_limit(obs)
}

pub(crate) fn verify_desktop_validation_reports_travel_limit(
    obs: &DesktopSafetyGateObs,
) -> Result<(), StepError> {
    let has_travel = obs.validation_messages.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("travel") || low.contains("envelope") || low.contains("exceeds machine")
    });
    if !has_travel {
        return Err(StepError::Assertion(format!(
            "expected machine travel limit diagnostic, got {:?}",
            obs.validation_messages
        )));
    }
    Ok(())
}

fn given_desktop_project_critical_collision(world: &mut BddWorld) -> Result<(), StepError> {
    let (step_text, doc) = build_block_step_and_doc_named("block.step", 40.0, 30.0, 12.0)?;
    let mut proj = chip_project::ProjectDocument::new("Critical Collision Gate");
    proj.tools = chip_tools::default_starter_tool_library().tools;
    proj.models.push(chip_project::ModelEntry::new(
        "m_part",
        "block.step",
        chip_project::compute_sha256_hex(step_text.as_bytes()),
    ));
    world.install_project(proj);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("block.step", step_text.into_bytes());
    let tool_id = world
        .project_doc()
        .and_then(|d| d.tools.first())
        .map(|t| t.id.clone());
    // Place a toe clamp directly across the stock top with auto-avoid disabled so the facing
    // operation generates cleanly and Heightmap simulation records a Critical Fixture Collision.
    let clamp = chip_cam::FixtureBody::default_toe_clamp(
        "crash_clamp",
        "Blocking Center Clamp",
        chip_math::DVec2::new(0.0, 0.0),
        0.0,
    );
    world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx: 0,
        fixture: Box::new(clamp),
        register_fixture_model: None,
        undo_label: None,
    })?;
    world.execute_project_command(ProjectCommand::SetSetupAutoAvoidFixtures {
        setup_idx: 0,
        enabled: false,
    })?;
    world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx: 0,
        kind: OperationKind::Facing,
        adaptive_2d: false,
        name: Some("Fixture Crash Facing".to_string()),
        tool_id,
        tool_library: None,
        explicit_id: None,
    })?;
    Ok(())
}

fn when_desktop_batch_export_without_override(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopBatchExportCriticalBlocked,
    )?;
    if let SurfaceCommandParityOutcome::DesktopSafetyGate(obs) = out {
        world.surface_command_parity.gui_gate_obs = Some(obs);
    }
    Ok(())
}

fn then_desktop_batch_export_blocked(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .gui_gate_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 gui_gate_obs".into()))?;
    verify_desktop_batch_export_blocked(obs)
}

pub(crate) fn verify_desktop_batch_export_blocked(
    obs: &DesktopSafetyGateObs,
) -> Result<(), StepError> {
    if !obs.export_blocked {
        return Err(StepError::Assertion(
            "expected desktop Export All Setups to be blocked by critical simulation error".into(),
        ));
    }
    Ok(())
}

fn given_desktop_project_unverified_generated(world: &mut BddWorld) -> Result<(), StepError> {
    let (step_text, doc) = build_block_step_and_doc_named("block_ok.step", 40.0, 30.0, 12.0)?;
    let mut proj = chip_project::ProjectDocument::new("Unverified Batch Export");
    proj.tools = chip_tools::default_starter_tool_library().tools;
    proj.models.push(chip_project::ModelEntry::new(
        "m_part",
        "block_ok.step",
        chip_project::compute_sha256_hex(step_text.as_bytes()),
    ));
    world.install_project(proj);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("block_ok.step", step_text.into_bytes());
    let tool_id = world
        .project_doc()
        .and_then(|d| d.tools.first())
        .map(|t| t.id.clone());
    world.execute_project_command(ProjectCommand::AddOperation {
        setup_idx: 0,
        kind: OperationKind::Facing,
        adaptive_2d: false,
        name: Some("Unverified Face".to_string()),
        tool_id,
        tool_library: None,
        explicit_id: None,
    })?;
    Ok(())
}

fn when_desktop_batch_export_unverified_override(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::DesktopBatchExportUnverifiedOverride,
    )?;
    if let SurfaceCommandParityOutcome::DesktopSafetyGate(obs) = out {
        world.surface_command_parity.gui_gate_obs = Some(obs);
    }
    Ok(())
}

fn then_desktop_batch_export_emitted_with_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .gui_gate_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 gui_gate_obs".into()))?;
    verify_desktop_batch_export_emitted_with_warning(obs)
}

pub(crate) fn verify_desktop_batch_export_emitted_with_warning(
    obs: &DesktopSafetyGateObs,
) -> Result<(), StepError> {
    if !obs.export_unverified_warning_recorded || obs.exported_file_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected unverified warning recorded and >= 1 exported file, got warned={} files={}",
            obs.export_unverified_warning_recorded, obs.exported_file_count
        )));
    }
    Ok(())
}
