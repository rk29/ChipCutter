//! Single-fault project validation rules, pure-2D sketch & operation reordering, multi-setup
//! batch G-code export, and keep-out promotion/detachment & fixture-plate hardware BDD steps.

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset,
    GeometrySelectionItem, GridCoord, Operation, OperationKind, Setup, SetupPartPlacement,
    SharedAvoidRegion, StockConfig, WorkOffsetSlot,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, DiagnosticSeverity, ModelEntry, ProjectCommand, ProjectDocument,
    ProjectSession, ProjectValidationReport, TempExtractGuard, compute_sha256_hex,
    create_private_temp_extract_dir,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ToolId, default_starter_tool_library};

use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::{DriverBatchExportOutcome, DriverKeepoutPlateMutationOutcome},
    registry::{StepError, StepRegistry},
    steps::params::ProjectValidationFault,
    world::BddWorld,
};

/// Captured pure-2D sketch & operation reordering expectations.
#[derive(Debug, Clone)]
pub struct Pure2DReorderObservation {
    pub sheet_thickness_mm: f64,
    pub expected_sketch_ids: Vec<String>,
    pub expected_op_ids: Vec<String>,
}

/// Captured multi-setup batch export evidence.
#[derive(Debug, Clone)]
pub struct BatchExportObservation {
    pub expected_setup_count: usize,
    pub outcome: DriverBatchExportOutcome,
    pub file_contents: Vec<(String, String)>,
}

/// Captured keep-out promotion/detachment and fixture-plate hardware mutation evidence.
#[derive(Debug, Clone)]
pub struct KeepoutPlateMutationObservation {
    pub fixture_idx: usize,
    pub updated_pin_protrusion_mm: f64,
    pub updated_clamp_yaw_deg: f64,
    pub removed_hardware_id: String,
    pub outcome: Option<DriverKeepoutPlateMutationOutcome>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Individual single-fault project validation rules
    reg.given_param(
        "a project with the invalid {fault:ProjectValidationFault} configuration",
        given_single_invalid_project_validation_case,
    );
    reg.then_param(
        "project validation reports a {fault:ProjectValidationFault} error",
        then_validation_reports_fault_error,
    );

    // Pure-2D sheet project creation + sketch/op reordering
    reg.given(
        "a pure-2D sheet project populated with multiple sketches and operations",
        given_populated_pure_2d_sheet_project,
    );
    reg.when(
        "I reorder sketches and operations in the project",
        when_reorder_sketches_and_ops,
    );
    reg.then(
        "the reordered sketches and operations appear in the updated sequence",
        then_reordered_sketches_and_ops_match_sequence,
    );

    // Multi-setup batch G-code export
    reg.given(
        "a multi-setup project with generated part dimensions ready for batch export",
        given_multi_setup_project_for_batch_export,
    );
    reg.when(
        "I export G-code for every setup in the project to an output directory",
        when_export_all_setups_gcode,
    );
    reg.then(
        "every setup exports a non-empty G-code file containing G0 or G1 motion with file count at least setup count",
        then_every_setup_exports_valid_gcode,
    );

    // Keep-out promotion/detachment & fixture-plate hardware mutations (single-action, current-state)
    reg.given(
        "a 3-axis project with a local operation keep-out and a populated modular fixture plate",
        given_project_with_local_keepout_and_fixture_plate,
    );
    reg.given(
        "a 3-axis project with a shared keep-out linked to an operation",
        given_project_with_linked_shared_keepout,
    );
    reg.when(
        "I promote the local keep-out to a shared region",
        when_promote_local_keepout_to_shared,
    );
    reg.when(
        "I detach the shared keep-out back to local selections",
        when_detach_shared_keepout_to_local,
    );
    reg.when(
        "I update dowel pin protrusion and clamp yaw on the modular fixture plate",
        when_update_fixture_plate_hardware,
    );
    reg.when(
        "I remove the stop pin from the modular fixture plate",
        when_remove_fixture_plate_stop_pin,
    );
    reg.then(
        "the project contains the promoted shared keep-out region",
        then_project_contains_promoted_shared_keepout,
    );
    reg.then(
        "the operation links the promoted shared keep-out region",
        then_op_links_promoted_shared_keepout,
    );
    reg.then(
        "the operation restores independent local keep-out selections",
        then_op_restores_local_keepout_selections,
    );
    reg.then(
        "the detached shared keep-out ID is no longer linked on the operation",
        then_detached_shared_keepout_unlinked,
    );
    reg.then(
        "the modular fixture plate reflects the updated datum pin protrusion",
        then_plate_datum_pin_protrusion_updated,
    );
    reg.then(
        "the modular fixture plate reflects the rotated clamp yaw",
        then_plate_clamp_yaw_updated,
    );
    reg.then(
        "the removed stop pin is absent from the modular fixture plate",
        then_plate_stop_pin_absent,
    );
}

// ── Individual negative project validation rules ─────────────────────────────────────────────────

type BaseValidationFixture = (ProjectDocument, CadDocument, (String, Vec<u8>));

fn build_base_valid_plate_project(
    world: &mut BddWorld,
    label: &str,
) -> Result<BaseValidationFixture, StepError> {
    let lx = world
        .rng
        .f64_step(&format!("val_{label}_lx"), 60.0, 90.0, 5.0);
    let ly = world
        .rng
        .f64_step(&format!("val_{label}_ly"), 40.0, 60.0, 5.0);
    let lz = world
        .rng
        .f64_step(&format!("val_{label}_lz"), 12.0, 20.0, 2.0);
    let file_name = format!("bdd_val_{label}.step");
    let step_text = build_parametric_plate_step(&file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step_text.into_bytes();
    let doc = crate::steps::common::load_step_doc(&file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new(format!("Validation Case {label}"));
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", &file_name, &sha));
    let tool = flat_endmill("em_6", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);
    let mut op = Operation::new("op_1", "Facing", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    project.setups[0].operations.push(op);
    Ok((project, doc, (file_name, bytes)))
}

fn given_single_invalid_project_validation_case(
    world: &mut BddWorld,
    fault: ProjectValidationFault,
) -> Result<(), StepError> {
    let (mut proj, doc, (fname, bytes)) = match fault {
        ProjectValidationFault::MissingToolReference => {
            let (mut proj, doc, fb) = build_base_valid_plate_project(world, "missing_tool")?;
            proj.setups[0].operations[0].tool_id = Some(ToolId("nonexistent_tool_99".to_string()));
            (proj, doc, fb)
        }
        ProjectValidationFault::ZeroSpindleSpeed => {
            let (mut proj, doc, fb) = build_base_valid_plate_project(world, "zero_rpm")?;
            proj.setups[0].operations[0].feed_overrides.spindle_rpm = Some(0.0);
            (proj, doc, fb)
        }
        ProjectValidationFault::ExcludedTargetBody => {
            let (mut proj, doc, fb) = build_base_valid_plate_project(world, "excluded_body")?;
            let mut placement = SetupPartPlacement::new("model_1");
            placement.included = false;
            proj.setups[0].part_placements = vec![placement];
            (proj, doc, fb)
        }
        ProjectValidationFault::RotaryOpOn3AxisMachine => {
            let (mut proj, doc, fb) = build_base_valid_plate_project(world, "rotary_3axis")?;
            proj.machine_id = Some("generic".to_string());
            let mut rot_op =
                Operation::new("op_rot", "4-Axis Rotary Sim", OperationKind::Rotary4AxisSim);
            rot_op.tool_id = Some(ToolId("em_6".to_string()));
            proj.setups[0].operations = vec![rot_op];
            (proj, doc, fb)
        }
    };
    proj.setups[0].post_profile = "grbl".to_string();
    world.install_project(proj);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes(fname, bytes);
    world.active_setup_idx = 0;
    Ok(())
}

/// Verifies `report` contains at least one hard `Error` diagnostic specifically matching `fault`.
pub fn verify_validation_fault_reported(
    report: &ProjectValidationReport,
    fault: ProjectValidationFault,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();
    if errors.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected validation Error for {fault:?}, but report passed with 0 errors (diagnostics: {:?})",
            report.diagnostics
        )));
    }
    let matched = match fault {
        ProjectValidationFault::MissingToolReference => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("tool_id") && l.contains("not present")
        }),
        ProjectValidationFault::ZeroSpindleSpeed => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("spindle") && (l.contains("rpm") || l.contains("greater than 0"))
        }),
        ProjectValidationFault::ExcludedTargetBody => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("excluded") && (l.contains("target") || l.contains("part_placements"))
        }),
        ProjectValidationFault::RotaryOpOn3AxisMachine => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("rotary") && (l.contains("enabled") || l.contains("3-axis"))
        }),
    };
    if !matched {
        return Err(StepError::Assertion(format!(
            "validation errors did not match expected fault {fault:?}: {errors:?}"
        )));
    }
    Ok(())
}

fn then_validation_reports_fault_error(
    world: &mut BddWorld,
    fault: ProjectValidationFault,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_fault_reported(report, fault)
}

// ── Pure-2D sheet project creation + sketch/op reordering ────────────────────────────────────────

fn given_populated_pure_2d_sheet_project(world: &mut BddWorld) -> Result<(), StepError> {
    let thickness = world.rng.f64_step("pure2d_sheet_z_mm", 6.0, 18.0, 2.0);
    let board_w = world.rng.f64_step("pure2d_board_w_mm", 120.0, 180.0, 10.0);
    let board_h = world.rng.f64_step("pure2d_board_h_mm", 80.0, 120.0, 10.0);
    let starter = default_starter_tool_library();
    let mut project = ProjectDocument::new_pure_2d_sheet(
        "Pure-2D Sheet Reorder Project",
        thickness,
        DisplayUnit::Millimeter,
        &starter.tools,
    );

    let setup_idx = 0usize;
    let setup_id = project.setups[setup_idx].id.clone();
    let tool_id = project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::FlatEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("starter library missing flat endmill".to_string()))?;

    let sketch_specs = [
        ("sk_alpha", "Alpha Outline", 10.0, 10.0, board_w, board_h),
        ("sk_beta", "Beta Pocket", 25.0, 25.0, 30.0, 22.0),
        ("sk_gamma", "Gamma Slot", 68.0, 25.0, 28.0, 18.0),
    ];
    let mut region_refs = Vec::new();
    for (sid, sname, ax, ay, w, h) in sketch_specs {
        let mut sk = SketchLayer::new(sid, sname, &setup_id);
        sk.entities.push(SketchEntityEntry {
            id: format!("rect_{sid}"),
            name: format!("Rect {sname}"),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                x: ParamLength::from_mm(ax),
                y: ParamLength::from_mm(ay),
                width: ParamLength::from_mm(w),
                height: ParamLength::from_mm(h),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
                anchor: RectAnchorMode::FrontLeft,
            },
        });
        sk.rebuild_regions(None);
        let rid = sk
            .regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::Execution(format!("sketch '{sid}' had zero regions")))?;
        project.sketches.push(sk);
        region_refs.push((sid.to_string(), rid));
    }

    let op_specs = [
        ("op_alpha", "Alpha Contour", OperationKind::Contour2D, 0),
        ("op_beta", "Beta Pocket", OperationKind::Pocket2D, 1),
        ("op_gamma", "Gamma Pocket", OperationKind::Pocket2D, 2),
    ];
    for (oid, oname, kind, ridx) in op_specs {
        let mut op = Operation::new(oid, oname, kind);
        op.tool_id = Some(tool_id.clone());
        let (sid, rid) = &region_refs[ridx];
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sid.clone(),
            region_id: rid.clone(),
        });
        project.setups[setup_idx].operations.push(op);
    }

    world.install_project(project);
    world.cad_doc = Some(CadDocument::empty());
    world.active_setup_idx = setup_idx;
    world.project_state.p45_m3.pure_2d_reorder = Some(Pure2DReorderObservation {
        sheet_thickness_mm: thickness,
        expected_sketch_ids: Vec::new(),
        expected_op_ids: Vec::new(),
    });
    Ok(())
}

fn when_reorder_sketches_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_idx = world.active_setup_idx;

    world
        .driver
        .reorder_project_sketches_and_ops(&mut project, setup_idx, 2, 0, 0, 2)?;
    world.mark_driver_exercised();

    if let Some(obs) = world.project_state.p45_m3.pure_2d_reorder.as_mut() {
        obs.expected_sketch_ids = vec![
            "sk_gamma".to_string(),
            "sk_alpha".to_string(),
            "sk_beta".to_string(),
        ];
        obs.expected_op_ids = vec![
            "op_beta".to_string(),
            "op_gamma".to_string(),
            "op_alpha".to_string(),
        ];
    }

    world.install_project(project);
    Ok(())
}

/// Verifies pure-2D sheet project has zero 3D models, preserves generated sheet thickness,
/// and reflects the exact reordered sketch and operation sequences.
pub fn verify_pure_2d_reordered_sequence(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &Pure2DReorderObservation,
) -> Result<(), StepError> {
    if !project.models.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected pure-2D project to have 0 models, got {}",
            project.models.len()
        )));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    match &setup.stock {
        StockConfig::RelativeBox {
            sheet_thickness_z, ..
        } => {
            if (sheet_thickness_z.value_mm - obs.sheet_thickness_mm).abs() > 1e-3 {
                return Err(StepError::Assertion(format!(
                    "pure-2D sheet thickness {:.3} mm != expected {:.3} mm",
                    sheet_thickness_z.value_mm, obs.sheet_thickness_mm
                )));
            }
        }
        other => {
            return Err(StepError::Assertion(format!(
                "expected RelativeBox stock for pure-2D sheet, got {other:?}"
            )));
        }
    }
    let actual_sketches: Vec<String> = project.sketches.iter().map(|s| s.id.clone()).collect();
    if actual_sketches != obs.expected_sketch_ids {
        return Err(StepError::Assertion(format!(
            "reordered sketch IDs {actual_sketches:?} != expected {:?}",
            obs.expected_sketch_ids
        )));
    }
    let actual_ops: Vec<String> = setup.operations.iter().map(|o| o.id.clone()).collect();
    if actual_ops != obs.expected_op_ids {
        return Err(StepError::Assertion(format!(
            "reordered operation IDs {actual_ops:?} != expected {:?}",
            obs.expected_op_ids
        )));
    }
    Ok(())
}

fn then_reordered_sketches_and_ops_match_sequence(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let obs = world
        .project_state
        .p45_m3
        .pure_2d_reorder
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.pure_2d_reorder".to_string()))?;
    verify_pure_2d_reordered_sequence(project, world.active_setup_idx, obs)
}

// ── Multi-setup batch G-code export ──────────────────────────────────────────────────────────────

fn given_multi_setup_project_for_batch_export(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_batch_lx_mm", 64.0, 96.0, 4.0);
    let ly = world.rng.f64_step("p45_batch_ly_mm", 44.0, 68.0, 4.0);
    let lz = world.rng.f64_step("p45_batch_lz_mm", 12.0, 18.0, 2.0);

    let file_name = "p45_batch_plate.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc(file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new("Batch Export Multi-Setup Project");
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", file_name, &sha));
    let tool = flat_endmill("em_6_batch", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let mut op1 = Operation::new("op_top_face", "Top Face", OperationKind::Facing);
    op1.tool_id = Some(tool.id.clone());
    project.setups[0].name = "Setup 1 Top".to_string();
    project.setups[0].operations = vec![op1];

    let mut setup2 = Setup::new("setup_2", "Setup 2 Bottom", WorkOffsetSlot::G55);
    let mut op2 = Operation::new("op_bot_face", "Bottom Face", OperationKind::Facing);
    op2.tool_id = Some(tool.id.clone());
    setup2.operations.push(op2);
    project.setups.push(setup2);

    world.cad_doc = Some(doc);
    world.install_project(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.active_setup_idx = 0;
    world.project_state.p45_m3.batch_export = None;
    Ok(())
}

fn when_export_all_setups_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let expected_setup_count = project.setups.len();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let out_dir = create_private_temp_extract_dir("bdd_p45_batch_export")
        .map_err(|e| StepError::Execution(format!("create batch export temp dir: {e}")))?;
    let _guard = TempExtractGuard::new(out_dir.clone());

    let res = world.driver.export_all_setups_gcode(
        &mut project,
        cad_doc,
        world.cad_revision,
        &mut world.toolpath_cache,
        model_ref,
        &out_dir,
    );
    world.install_project(project);
    let outcome = res?;
    world.mark_driver_exercised();

    let mut file_contents = Vec::with_capacity(outcome.written_files.len());
    for path in &outcome.written_files {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown.nc")
            .to_string();
        let text = std::fs::read_to_string(path).map_err(|e| {
            StepError::Execution(format!(
                "read exported setup G-code '{}': {e}",
                path.display()
            ))
        })?;
        file_contents.push((name, text));
    }

    world.project_state.p45_m3.batch_export = Some(BatchExportObservation {
        expected_setup_count,
        outcome,
        file_contents,
    });
    Ok(())
}

/// Verifies every setup in the project exported a valid non-empty G-code file with zero failures.
pub fn verify_batch_export_all_setups(obs: &BatchExportObservation) -> Result<(), StepError> {
    if obs.outcome.setup_count != obs.expected_setup_count || obs.expected_setup_count < 2 {
        return Err(StepError::Assertion(format!(
            "batch export setup_count {} != expected {} (>= 2)",
            obs.outcome.setup_count, obs.expected_setup_count
        )));
    }
    if obs.outcome.succeeded_setups != obs.expected_setup_count || obs.outcome.failed_setups != 0 {
        return Err(StepError::Assertion(format!(
            "batch export had incomplete/failed setups: succeeded={}, failed={}",
            obs.outcome.succeeded_setups, obs.outcome.failed_setups
        )));
    }
    if obs.file_contents.len() < obs.expected_setup_count {
        return Err(StepError::Assertion(format!(
            "expected at least {} exported G-code files, got {}",
            obs.expected_setup_count,
            obs.file_contents.len()
        )));
    }
    for (name, text) in &obs.file_contents {
        if text.trim().is_empty() || (!text.contains("G0") && !text.contains("G1")) {
            return Err(StepError::Assertion(format!(
                "exported setup file '{name}' does not contain valid G0/G1 motion"
            )));
        }
    }
    Ok(())
}

fn then_every_setup_exports_valid_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3
        .batch_export
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.batch_export".to_string()))?;
    verify_batch_export_all_setups(obs)
}

// ── Keep-out promotion/detachment & fixture-plate hardware edits ─────────────────────────────────

fn given_project_with_local_keepout_and_fixture_plate(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_koplate_lx_mm", 72.0, 96.0, 4.0);
    let ly = world.rng.f64_step("p45_koplate_ly_mm", 52.0, 72.0, 4.0);
    let lz = world.rng.f64_step("p45_koplate_lz_mm", 12.0, 18.0, 2.0);

    let file_name = "p45_keepout_plate.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc(file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new("Keepout And Fixture Plate Project");
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", file_name, &sha));
    let tool = flat_endmill("em_6_plate", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let setup_id = project.setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_local_ko", "Local Keepout Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_local_ko".to_string(),
        name: "Local Clamp Zone".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(-30.0),
            y: ParamLength::from_mm(-20.0),
            width: ParamLength::from_mm(12.0),
            height: ParamLength::from_mm(10.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk.rebuild_regions(None);
    let region_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("local keep-out sketch had 0 regions".to_string())
        })?;
    project.sketches.push(sk);

    let mut op = Operation::new("op_plate_face", "Face Part", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    op.avoid
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_local_ko".to_string(),
            region_id,
        });
    project.setups[0].operations = vec![op];

    let mut session = ProjectSession::new(project);
    let fixture_idx = match session
        .execute(ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_fixture_plate(
                String::new(),
                FixturePlatePreset::SmwMetric20mm.short_name().to_string(),
                FixturePlatePreset::SmwMetric20mm,
            )),
            register_fixture_model: None,
            undo_label: None,
        })
        .map_err(|e| {
            StepError::Execution(format!("failed to add SmwMetric20mm fixture plate: {e}"))
        })? {
        CommandOutcome::FixtureAdded { fixture_idx, .. } => fixture_idx,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            )));
        }
    };

    let pin1 = FixturePlatePin::new(
        "pin_datum",
        "Datum Pin",
        GridCoord::new(0, 0),
        6.0,
        10.0,
        true,
    );
    let pin2 = FixturePlatePin::new(
        "pin_stop",
        "Stop Pin",
        GridCoord::new(2, 0),
        6.0,
        10.0,
        false,
    );
    let clamp1 =
        FixturePlateClamp::default_at("clamp_left", "Left Clamp", GridCoord::new(-1, 1), 0.0, 6.0);
    if session
        .execute(ProjectCommand::AddPlateDowelPin {
            setup_idx: 0,
            fixture_idx,
            pin: pin1,
            snap_to_nearest_valid: true,
        })
        .is_err()
        || session
            .execute(ProjectCommand::AddPlateDowelPin {
                setup_idx: 0,
                fixture_idx,
                pin: pin2,
                snap_to_nearest_valid: true,
            })
            .is_err()
        || session
            .execute(ProjectCommand::AddPlateClamp {
                setup_idx: 0,
                fixture_idx,
                clamp: clamp1,
                snap_to_nearest_valid: true,
            })
            .is_err()
    {
        return Err(StepError::Execution(
            "failed to populate fixture plate dowel pins and clamp".to_string(),
        ));
    }
    let project = session.into_document();

    world.cad_doc = Some(doc);
    world.install_project(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.active_setup_idx = 0;
    world.project_state.p45_m3.keepout_plate_mutation = Some(KeepoutPlateMutationObservation {
        fixture_idx,
        updated_pin_protrusion_mm: 14.0,
        updated_clamp_yaw_deg: 90.0,
        removed_hardware_id: "pin_stop".to_string(),
        outcome: None,
    });
    Ok(())
}

fn given_project_with_linked_shared_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    given_project_with_local_keepout_and_fixture_plate(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let local_sels = std::mem::take(&mut project.setups[0].operations[0].avoid.selections);
    let shared_id = "shared_ko_linked".to_string();
    project.avoid_regions.push(SharedAvoidRegion {
        id: shared_id.clone(),
        name: "Linked Shared Keepout".to_string(),
        suppressed: false,
        selections: local_sels,
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.5)),
    });
    project.setups[0].operations[0]
        .avoid
        .shared_region_ids
        .push(shared_id.clone());
    if let Some(st) = world.project_state.p45_m3.keepout_plate_mutation.as_mut() {
        st.outcome = Some(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id: shared_id,
            ..DriverKeepoutPlateMutationOutcome::default()
        });
    }
    Ok(())
}

fn when_promote_local_keepout_to_shared(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let res = world
        .driver
        .promote_local_keepout_to_shared(&mut project, world.active_setup_idx, 0);
    world.install_project(project);
    let promoted_shared_id = res?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.keepout_plate_mutation.as_mut() {
        st.outcome = Some(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id,
            ..DriverKeepoutPlateMutationOutcome::default()
        });
    }
    Ok(())
}

fn when_detach_shared_keepout_to_local(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let shared_id = world
        .project_state
        .p45_m3
        .keepout_plate_mutation
        .as_ref()
        .and_then(|st| st.outcome.as_ref())
        .map(|o| o.promoted_shared_id.clone())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| StepError::MissingState("seeded shared keep-out ID".to_string()))?;
    let res = world.driver.detach_shared_keepout_to_local(
        &mut project,
        world.active_setup_idx,
        0,
        &shared_id,
    );
    world.install_project(project);
    let detached_ok = res?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.keepout_plate_mutation.as_mut() {
        st.outcome = Some(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id: shared_id,
            detached_ok,
            ..DriverKeepoutPlateMutationOutcome::default()
        });
    }
    Ok(())
}

fn when_update_fixture_plate_hardware(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (fixture_idx, new_protrusion, new_yaw) = {
        let st = world
            .project_state
            .p45_m3
            .keepout_plate_mutation
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p45_m3.keepout_plate_mutation".to_string()))?;
        (
            st.fixture_idx,
            st.updated_pin_protrusion_mm,
            st.updated_clamp_yaw_deg,
        )
    };
    let updated_pin = FixturePlatePin::new(
        "pin_datum",
        "Datum Pin Updated",
        GridCoord::new(1, 0),
        6.0,
        new_protrusion,
        true,
    );
    let updated_clamp = FixturePlateClamp::default_at(
        "clamp_left",
        "Left Clamp Rotated",
        GridCoord::new(-2, 1),
        new_yaw,
        6.0,
    );
    let res = world.driver.update_fixture_plate_hardware(
        &mut project,
        world.active_setup_idx,
        fixture_idx,
        updated_pin,
        updated_clamp,
    );
    world.install_project(project);
    let (pin_updated, clamp_updated) = res?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.keepout_plate_mutation.as_mut() {
        st.outcome = Some(DriverKeepoutPlateMutationOutcome {
            pin_updated,
            clamp_updated,
            ..DriverKeepoutPlateMutationOutcome::default()
        });
    }
    Ok(())
}

fn when_remove_fixture_plate_stop_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (fixture_idx, remove_id) = {
        let st = world
            .project_state
            .p45_m3
            .keepout_plate_mutation
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p45_m3.keepout_plate_mutation".to_string()))?;
        (st.fixture_idx, st.removed_hardware_id.clone())
    };
    let res = world.driver.remove_fixture_plate_hardware(
        &mut project,
        world.active_setup_idx,
        fixture_idx,
        &remove_id,
    );
    world.install_project(project);
    let hardware_removed = res?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.keepout_plate_mutation.as_mut() {
        st.outcome = Some(DriverKeepoutPlateMutationOutcome {
            hardware_removed,
            ..DriverKeepoutPlateMutationOutcome::default()
        });
    }
    Ok(())
}

/// Verifies the project stores the promoted shared keep-out region.
pub fn verify_promoted_shared_keepout_present(
    project: &ProjectDocument,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if outcome.promoted_shared_id.is_empty()
        || !project
            .avoid_regions
            .iter()
            .any(|r| r.id == outcome.promoted_shared_id)
    {
        return Err(StepError::Assertion(format!(
            "project.avoid_regions missing promoted shared keep-out '{}'",
            outcome.promoted_shared_id
        )));
    }
    Ok(())
}

/// Verifies the operation links the promoted shared keep-out region ID.
pub fn verify_op_links_promoted_shared_keepout(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let op = setup
        .operations
        .first()
        .ok_or_else(|| StepError::MissingState("setup.operations[0]".to_string()))?;
    if !op
        .avoid
        .shared_region_ids
        .contains(&outcome.promoted_shared_id)
    {
        return Err(StepError::Assertion(format!(
            "operation does not link promoted shared keep-out '{}'",
            outcome.promoted_shared_id
        )));
    }
    Ok(())
}

/// Verifies detaching a shared keep-out restores independent local avoid selections.
pub fn verify_op_restores_local_keepout_selections(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if !outcome.detached_ok {
        return Err(StepError::Assertion(
            "detaching shared keep-out did not report success".to_string(),
        ));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let op = setup
        .operations
        .first()
        .ok_or_else(|| StepError::MissingState("setup.operations[0]".to_string()))?;
    if op.avoid.selections.is_empty() {
        return Err(StepError::Assertion(
            "detaching shared keep-out did not restore local avoid.selections".to_string(),
        ));
    }
    Ok(())
}

/// Verifies the detached shared keep-out ID is no longer linked on the operation.
pub fn verify_detached_shared_keepout_unlinked(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let op = setup
        .operations
        .first()
        .ok_or_else(|| StepError::MissingState("setup.operations[0]".to_string()))?;
    if op
        .avoid
        .shared_region_ids
        .contains(&outcome.promoted_shared_id)
    {
        return Err(StepError::Assertion(
            "detached shared keep-out ID is still linked on the operation".to_string(),
        ));
    }
    Ok(())
}

/// Verifies the updated datum pin protrusion on the modular fixture plate.
pub fn verify_plate_datum_pin_protrusion(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if !outcome.pin_updated {
        return Err(StepError::Assertion(
            "datum pin update did not succeed".to_string(),
        ));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let fixture = setup
        .fixtures
        .get(obs.fixture_idx)
        .ok_or_else(|| StepError::MissingState(format!("fixture #{}", obs.fixture_idx)))?;
    let FixtureKind::FixturePlate { pins, .. } = &fixture.kind else {
        return Err(StepError::Assertion(
            "expected FixturePlate fixture for pin assertions".to_string(),
        ));
    };
    let datum_pin = pins
        .first()
        .ok_or_else(|| StepError::Assertion("fixture plate missing updated datum pin".into()))?;
    if (datum_pin.protrusion.value_mm - obs.updated_pin_protrusion_mm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "updated pin protrusion {:.2} != expected {:.2}",
            datum_pin.protrusion.value_mm, obs.updated_pin_protrusion_mm
        )));
    }
    Ok(())
}

/// Verifies the rotated clamp yaw on the modular fixture plate.
pub fn verify_plate_clamp_yaw(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if !outcome.clamp_updated {
        return Err(StepError::Assertion(
            "clamp yaw update did not succeed".to_string(),
        ));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let fixture = setup
        .fixtures
        .get(obs.fixture_idx)
        .ok_or_else(|| StepError::MissingState(format!("fixture #{}", obs.fixture_idx)))?;
    let FixtureKind::FixturePlate { clamps, .. } = &fixture.kind else {
        return Err(StepError::Assertion(
            "expected FixturePlate fixture for clamp assertions".to_string(),
        ));
    };
    let clamp = clamps
        .first()
        .ok_or_else(|| StepError::Assertion("fixture plate missing updated clamp".into()))?;
    if (clamp.yaw_deg - obs.updated_clamp_yaw_deg).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "updated clamp yaw {:.2} != expected {:.2}",
            clamp.yaw_deg, obs.updated_clamp_yaw_deg
        )));
    }
    Ok(())
}

/// Verifies the removed stop pin is absent from the modular fixture plate.
pub fn verify_plate_stop_pin_absent(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if !outcome.hardware_removed {
        return Err(StepError::Assertion(
            "fixture-plate hardware removal did not succeed".to_string(),
        ));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let fixture = setup
        .fixtures
        .get(obs.fixture_idx)
        .ok_or_else(|| StepError::MissingState(format!("fixture #{}", obs.fixture_idx)))?;
    let FixtureKind::FixturePlate { pins, .. } = &fixture.kind else {
        return Err(StepError::Assertion(
            "expected FixturePlate fixture for pin removal assertions".to_string(),
        ));
    };
    if pins.iter().any(|p| p.id == obs.removed_hardware_id) {
        return Err(StepError::Assertion(format!(
            "removed pin '{}' is still present on fixture plate",
            obs.removed_hardware_id
        )));
    }
    Ok(())
}

/// Legacy aggregate keep-out promote/detach verifier (kept for existing negative tests).
#[cfg(test)]
pub fn verify_keepout_promote_and_detach(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if outcome.created_shared_id.is_empty()
        || !project
            .avoid_regions
            .iter()
            .any(|r| r.id == outcome.created_shared_id)
    {
        return Err(StepError::Assertion(
            "project.avoid_regions missing created shared keep-out region".to_string(),
        ));
    }
    verify_promoted_shared_keepout_present(project, obs)?;
    verify_op_restores_local_keepout_selections(project, setup_idx, obs)?;
    verify_detached_shared_keepout_unlinked(project, setup_idx, obs)
}

/// Legacy aggregate fixture-plate hardware verifier (kept for existing negative tests).
#[cfg(test)]
pub fn verify_fixture_plate_hardware_mutations(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    verify_plate_datum_pin_protrusion(project, setup_idx, obs)?;
    verify_plate_clamp_yaw(project, setup_idx, obs)?;
    verify_plate_stop_pin_absent(project, setup_idx, obs)
}

/// Combined keep-out & plate mutation verifier (kept for `p45_m3_negative_tests`).
#[cfg(test)]
pub fn verify_keepout_and_plate_mutations(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    verify_keepout_promote_and_detach(project, setup_idx, obs)?;
    verify_fixture_plate_hardware_mutations(project, setup_idx, obs)
}

fn keepout_plate_obs(
    world: &BddWorld,
) -> Result<(&ProjectDocument, &KeepoutPlateMutationObservation), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let obs = world
        .project_state
        .p45_m3
        .keepout_plate_mutation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.keepout_plate_mutation".to_string()))?;
    Ok((project, obs))
}

fn then_project_contains_promoted_shared_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_promoted_shared_keepout_present(project, obs)
}

fn then_op_links_promoted_shared_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_op_links_promoted_shared_keepout(project, world.active_setup_idx, obs)
}

fn then_op_restores_local_keepout_selections(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_op_restores_local_keepout_selections(project, world.active_setup_idx, obs)
}

fn then_detached_shared_keepout_unlinked(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_detached_shared_keepout_unlinked(project, world.active_setup_idx, obs)
}

fn then_plate_datum_pin_protrusion_updated(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_plate_datum_pin_protrusion(project, world.active_setup_idx, obs)
}

fn then_plate_clamp_yaw_updated(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_plate_clamp_yaw(project, world.active_setup_idx, obs)
}

fn then_plate_stop_pin_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, obs) = keepout_plate_obs(world)?;
    verify_plate_stop_pin_absent(project, world.active_setup_idx, obs)
}
