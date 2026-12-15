//! Milestone `p45-m3` extended `chip-project` BDD steps (Scenarios 10, 11, 12 of
//! `behavior/project/background_dispatch_cache_and_validation.feature`):
//! - Scenario 10: Background `JobDispatcher` wave resolution for Rest Machining + multi-setup
//!   stock carryover (`dispatcher.rs` + `pipeline.rs`)
//! - Scenario 11: Comprehensive workholding fixture (`VBlock`, `ParallelsPair`, `SetupBlock123`,
//!   `ImportedModel`), negative `SharedAvoidRegion`, and sketch `VectorSourceAsset` validation
//!   diagnostics (`validation.rs`)
//! - Scenario 12: Mesh project creation (`new_from_mesh`) + fixture model (`ModelEntry::new_fixture`)
//!   + model transform + SVG sketch asset `.chipz` bundle round-trip (`document.rs` + `bundle.rs`)

use std::collections::BTreeMap;

use chip_cad::{CadDocument, ModelTransform, encode_binary_stl};
use chip_cam::{
    Block123Layout, FixtureBody, FixtureKind, GeometrySelectionItem, Operation, OperationKind,
    OperationRotaryMode, OperationStatus, ParallelsSpec, RestMachiningMode, RotaryAxisKind,
    RotaryDriveMode, Setup, SetupBlock123Spec, SharedAvoidRegion, StockAxis, StockConfig,
    VBlockSpec, WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{
    AllSetupsSimRequest, ChipzPackOptions, DiagnosticSeverity, ModelEntry, ModelRole,
    ProjectDocument, ProjectValidationReport, SetupSimRequest, TempExtractGuard,
    compose_setup_cad_document, compute_setup_carryover_stock_with_parts, compute_sha256_hex,
    create_private_temp_extract_dir, pack_chipz_bundle_bytes, pack_chipz_bundle_with_options,
    portable_model_path, simulate_all_setups, simulate_all_setups_with_parts, validate_project,
    validate_project_with_parts,
};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, RectAnchorMode, SketchEntity, SketchEntityEntry,
    SketchFontSource, SketchLayer, SketchTextSpec, SvgImportOptions, TextHAlign, TextVAlign,
    import_svg_bytes,
};
use chip_tools::default_starter_tool_library;

use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::{DriverBackgroundGenOutcome, DriverBundleRoundtripOutcome},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Captured mesh + fixture + SVG bundle round-trip expectations for Scenario 12.
#[derive(Debug)]
pub struct MeshFixtureBundleObservation {
    pub expected_model_id: String,
    pub expected_fixture_model_id: String,
    pub expected_svg_sketch_id: String,
    pub portable_rel_path: String,
    pub placement_count_before: usize,
    pub roundtrip: Option<DriverBundleRoundtripOutcome>,
}

/// Scenario state for Scenarios 10, 11, 12 of `background_dispatch_cache_and_validation.feature`.
#[derive(Debug, Default)]
pub struct ProjectCoverageP45State {
    pub bg_carryover_outcome: Option<DriverBackgroundGenOutcome>,
    pub mesh_bundle_src_dir: Option<std::path::PathBuf>,
    pub mesh_bundle_obs: Option<MeshFixtureBundleObservation>,
}

pub fn register(reg: &mut StepRegistry) {
    // Scenario 10: Background rest-machining wave + multi-setup carryover
    reg.given(
        "a two-setup pocketed plate project with an upstream roughing op, a rest-machining op, and a carryover second setup",
        given_two_setup_rest_and_carryover_project,
    );
    reg.when(
        "I start background toolpath generation for all setups in the project",
        when_start_background_generation_all_setups,
    );
    reg.then(
        "background toolpath generation completes both setups including rest machining and stock carryover cleanly",
        then_background_carryover_and_rest_completed,
    );

    // Scenario 11: Comprehensive workholding fixture & asset validation diagnostics
    reg.given(
        "a project with invalid V-block, parallels, 1-2-3 setup block, imported fixture, shared keep-out, and sketch source asset configurations",
        given_invalid_fixtures_and_assets_project,
    );
    reg.then(
        "project validation reports clear errors and warnings for every invalid fixture and asset configuration",
        then_validation_reports_all_fixture_and_asset_diagnostics,
    );

    // Scenario 12: Mesh project + fixture model + SVG sketch asset bundle round-trip
    reg.given(
        "a mesh-backed project with an imported fixture model and an imported SVG sketch asset on disk",
        given_mesh_project_with_fixture_and_svg_asset,
    );
    reg.when(
        "I pack and unpack the self-contained project bundle",
        when_pack_and_unpack_mesh_fixture_svg_bundle,
    );
    reg.then(
        "the unpacked mesh project preserves its transformed model, fixture model, and SVG sketch asset cleanly",
        then_unpacked_mesh_fixture_svg_project_intact,
    );
}

// ── Scenario 10: Background rest-machining wave + multi-setup carryover ────────────────────────

fn given_two_setup_rest_and_carryover_project(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_carry_lx_mm", 76.0, 96.0, 4.0);
    let ly = world.rng.f64_step("p45_carry_ly_mm", 56.0, 72.0, 4.0);
    let lz = world.rng.f64_step("p45_carry_lz_mm", 14.0, 18.0, 2.0);

    let file_name = "p45_carryover_plate.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc(file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new("Background Rest And Carryover Project");
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", file_name, &sha));

    let rough_tool = flat_endmill("em_8_rough", 1, 8.0).build();
    let rest_tool = flat_endmill("em_4_rest", 2, 4.0).build();
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&rest_tool);

    let setup_id = project.setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_carry_pocket", "Carryover Pocket Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_carry_pocket".to_string(),
        name: "Pocket Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(-20.0),
            y: ParamLength::from_mm(-14.0),
            width: ParamLength::from_mm(40.0),
            height: ParamLength::from_mm(28.0),
            corner_radius: ParamLength::from_mm(2.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk.rebuild_regions(None);
    let region_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("carryover pocket sketch had 0 regions".to_string())
        })?;
    project.sketches.push(sk);

    let sel = GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_carry_pocket".to_string(),
        region_id,
    };

    let mut op_rough = Operation::new("op_s1_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.selections.push(sel.clone());
    op_rough.heights.bottom.offset = ParamLength::from_mm(-4.0);

    let mut op_rest = Operation::new("op_s1_rest", "Rest Pocket", OperationKind::Pocket2D);
    op_rest.tool_id = Some(rest_tool.id.clone());
    op_rest.selections.push(sel);
    op_rest.heights.bottom.offset = ParamLength::from_mm(-4.0);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec!["op_s1_rough".to_string()],
    };

    project.setups[0].stock = StockConfig::default();
    project.setups[0].operations = vec![op_rough, op_rest];

    let mut setup2 = Setup::new("setup_2", "Setup 2 Carryover", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some(setup_id);
    setup2.stock = project.setups[0].stock.clone();
    let mut op_s2 = Operation::new("op_s2_face", "Carryover Face", OperationKind::Facing);
    op_s2.tool_id = Some(rough_tool.id.clone());
    setup2.operations.push(op_s2);
    project.setups.push(setup2);

    // Setup 3: 4th-axis indexed rotary setup with 0° roughing + 90° rest machining to exercise
    // `JobDispatcher::spawn_in_setup_carryover_compute` and `op_needs_in_setup_rotary_carryover`.
    let mut setup3 = Setup::new("setup_3", "Setup 3 Indexed Rotary", WorkOffsetSlot::G56);
    setup3.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup3.rotary.axis = RotaryAxisKind::XAxis;
    setup3.rotary.chuck_length = ParamLength::from_mm(0.0);
    setup3.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(60.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    let mut sk_rot = SketchLayer::new("sk_rot_idx", "Indexed Rotary Flat", "setup_3");
    sk_rot.entities.push(SketchEntityEntry {
        id: "ent_rot_flat".to_string(),
        name: "Indexed Flat".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(12.0),
            y: ParamLength::from_mm(-8.0),
            width: ParamLength::from_mm(32.0),
            height: ParamLength::from_mm(16.0),
            corner_radius: ParamLength::from_mm(2.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk_rot.rebuild_regions(None);
    let rot_region_id = sk_rot
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("indexed rotary sketch had 0 regions".to_string()))?;
    project.sketches.push(sk_rot);
    let rot_sel = GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_rot_idx".to_string(),
        region_id: rot_region_id,
    };

    let mut op_rot_0 = Operation::new("op_s3_idx0", "Indexed 0 Pocket", OperationKind::Pocket2D);
    op_rot_0.tool_id = Some(rough_tool.id.clone());
    op_rot_0.selections.push(rot_sel.clone());
    op_rot_0.heights.bottom.offset = ParamLength::from_mm(-3.0);
    op_rot_0.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };

    let mut op_rot_90 = Operation::new("op_s3_idx90", "Indexed 90 Rest", OperationKind::Pocket2D);
    op_rot_90.tool_id = Some(rest_tool.id.clone());
    op_rot_90.selections.push(rot_sel);
    op_rot_90.heights.bottom.offset = ParamLength::from_mm(-3.0);
    op_rot_90.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 90.0 };
    op_rot_90.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec!["op_s3_idx0".to_string()],
    };
    setup3.operations = vec![op_rot_0, op_rot_90];
    project.setups.push(setup3);

    world.cad_doc = Some(doc);
    world.project = Some(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.active_setup_idx = 0;
    world.project_state.p45_m3_extra.bg_carryover_outcome = None;
    Ok(())
}

fn when_start_background_generation_all_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let res = world.driver.run_background_generation(
        &mut project,
        cad_doc,
        world.cad_revision,
        &mut world.toolpath_cache,
        None,
    );
    world.project = Some(project);
    let outcome = res?;
    world.mark_driver_exercised();
    // Also exercise `AllSetupsSimRequest::new` + `run_all_setups_simulation` on Setups 1-2.
    if let (Some(proj), Some(doc)) = (world.project.as_ref(), world.cad_doc.as_ref()) {
        let mut two_setup_proj = proj.clone();
        two_setup_proj.setups.truncate(2);
        let sim_req = AllSetupsSimRequest::new(
            &two_setup_proj,
            doc,
            world.cad_revision,
            &world.toolpath_cache,
        );
        let sim_res = simulate_all_setups(&sim_req)
            .map_err(|e| StepError::Execution(format!("simulate_all_setups failed: {e}")))?;
        if sim_res.len() != 2 {
            return Err(StepError::Execution(format!(
                "expected 2 simulated setups from simulate_all_setups, got {}",
                sim_res.len()
            )));
        }
        let mut part_cads = BTreeMap::new();
        part_cads.insert("model_1".to_string(), doc.clone());
        let carry_req = SetupSimRequest::new(
            &two_setup_proj,
            1,
            doc,
            world.cad_revision,
            &world.toolpath_cache,
        );
        let carry_with_parts = compute_setup_carryover_stock_with_parts(&carry_req, &part_cads)
            .map_err(|e| {
                StepError::Execution(format!("compute_setup_carryover_stock_with_parts: {e}"))
            })?;
        if carry_with_parts.is_none() {
            return Err(StepError::Execution(
                "expected Some carryover stock from compute_setup_carryover_stock_with_parts"
                    .to_string(),
            ));
        }
        let sim_parts = simulate_all_setups_with_parts(&sim_req, &part_cads)
            .map_err(|e| StepError::Execution(format!("simulate_all_setups_with_parts: {e}")))?;
        if sim_parts.len() != 2 {
            return Err(StepError::Execution(format!(
                "expected 2 simulated setups from simulate_all_setups_with_parts, got {}",
                sim_parts.len()
            )));
        }
    }
    world.project_state.p45_m3_extra.bg_carryover_outcome = Some(outcome);
    Ok(())
}

/// Verifies multi-setup background generation resolved rest-machining dependencies and carryover
/// stock so every operation across both setups finished `Clean` with cached toolpaths.
pub fn verify_background_carryover_and_rest_completed(
    outcome: &DriverBackgroundGenOutcome,
    project: &ProjectDocument,
    cache: &chip_project::ToolpathCache,
    cad_revision: u64,
) -> Result<(), StepError> {
    if !outcome.idle_at_end || outcome.queued_count < 3 {
        return Err(StepError::Assertion(format!(
            "expected >= 3 queued ops and idle_at_end=true, got queued={}, idle={}",
            outcome.queued_count, outcome.idle_at_end
        )));
    }
    if project.setups.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 setups in carryover background project".to_string(),
        ));
    }
    for (s_idx, setup) in project.setups.iter().enumerate() {
        for (o_idx, op) in setup.operations.iter().enumerate() {
            if op.runtime_status != OperationStatus::Clean {
                return Err(StepError::Assertion(format!(
                    "setup #{s_idx} op '{}' status {:?} != Clean",
                    op.id, op.runtime_status
                )));
            }
            let Some((_, tp)) = cache.get_for_operation(project, s_idx, o_idx, cad_revision) else {
                return Err(StepError::Assertion(format!(
                    "setup #{s_idx} op '{}' missing cached toolpath",
                    op.id
                )));
            };
            if tp.segments_wcs.is_empty() {
                return Err(StepError::Assertion(format!(
                    "setup #{s_idx} op '{}' generated 0 segments",
                    op.id
                )));
            }
        }
    }
    Ok(())
}

fn then_background_carryover_and_rest_completed(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .project_state
        .p45_m3_extra
        .bg_carryover_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bg_carryover_outcome".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_background_carryover_and_rest_completed(
        outcome,
        project,
        &world.toolpath_cache,
        world.cad_revision,
    )
}

// ── Scenario 11: Comprehensive workholding fixture & asset validation diagnostics ──────────────

fn given_invalid_fixtures_and_assets_project(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_valfix_lx_mm", 64.0, 84.0, 4.0);
    let ly = world.rng.f64_step("p45_valfix_ly_mm", 48.0, 64.0, 4.0);
    let lz = world.rng.f64_step("p45_valfix_lz_mm", 12.0, 18.0, 2.0);
    let file_name = "p45_val_fixtures.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc(file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new("Invalid Fixtures And Assets Project");
    project.machine_id = Some("unknown_machine_xyz".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", file_name, &sha));
    let tool = flat_endmill("em_6_val", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    // 1. Sketch with unregistered built-in source asset (warning)
    let setup_id = project.setups[0].id.clone();
    let minimal_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><rect x="2" y="2" width="16" height="16" fill="none" stroke="black"/></svg>"#;
    let svg_opts = SvgImportOptions {
        sketch_id: "sk_unreg_asset".to_string(),
        sketch_name: "Unregistered Asset Sketch".to_string(),
        setup_id: setup_id.clone(),
        source_path: Some("builtin://nonexistent_vector_asset.svg".to_string()),
        ..SvgImportOptions::default()
    };
    let mut sk = import_svg_bytes(minimal_svg, &svg_opts)
        .map_err(|e| StepError::Execution(format!("import_svg_bytes for validation case: {e}")))?
        .sketch;
    if let Some(asset) = sk.source_asset.as_mut() {
        asset.sha256 = "deadbeef".to_string();
    }
    project.sketches.push(sk);

    // 2. SharedAvoidRegion with negative radial clearance (error)
    let mut bad_avoid = SharedAvoidRegion::new("avoid_neg_rad", "Negative Clearance Keepout");
    bad_avoid.radial_clearance = Some(ParamLength::from_mm(-2.5));
    project.avoid_regions.push(bad_avoid);

    // 3. Invalid V-block (bad angle, zero dimensions, pair_count = 0) + overlapping twin V-block warning
    let vb_err = VBlockSpec {
        v_angle_deg: 200.0,
        block_width: ParamLength::from_mm(0.0),
        pair_count: 0,
        ..VBlockSpec::default()
    };

    let vb_deep = VBlockSpec {
        groove_depth: ParamLength::from_mm(39.5), // >= block_height(40) - 1.0
        block_width: ParamLength::from_mm(20.0),  // mouth > block_width
        ..VBlockSpec::default()
    };

    let vb_overlap = VBlockSpec {
        pair_count: 2,
        pair_spacing: ParamLength::from_mm(10.0), // < block_length(60) -> warning
        ..VBlockSpec::default()
    };

    // 4. Invalid ParallelsPair (zero width, bad explicit spacing, overlapping wide parallels warning)
    let par_zero = ParallelsSpec {
        parallel_width: ParamLength::from_mm(0.0),
        ..ParallelsSpec::default()
    };

    let par_explicit = ParallelsSpec {
        auto_space_to_stock: false,
        explicit_spacing: ParamLength::from_mm(0.0),
        ..ParallelsSpec::default()
    };

    let par_overlap = ParallelsSpec {
        parallel_width: ParamLength::from_mm(40.0), // 2 * 40 >= ly -> warning
        ..ParallelsSpec::default()
    };

    // 5. Invalid 1-2-3 SetupBlock (RiserPair spacing 0 error + overlapping RiserPair warning)
    let blk_err = SetupBlock123Spec {
        layout: Block123Layout::RiserPair,
        pair_spacing: ParamLength::from_mm(0.0),
        ..SetupBlock123Spec::default()
    };

    let blk_overlap = SetupBlock123Spec {
        layout: Block123Layout::RiserPair,
        pair_spacing: ParamLength::from_mm(5.0),
        ..SetupBlock123Spec::default()
    };

    // 6. ImportedModel fixture referencing missing model_id + invalid ViseJaws body_height < jaw_height
    let mut bad_vise = FixtureBody::default_vise("fix_bad_vise", "Invalid Vise Body");
    if let FixtureKind::ViseJaws {
        jaw_height,
        body_height,
        ..
    } = &mut bad_vise.kind
    {
        *jaw_height = ParamLength::from_mm(30.0);
        *body_height = ParamLength::from_mm(20.0);
    }
    let imported_missing = FixtureBody {
        id: "fix_missing_model".to_string(),
        name: "Missing Fixture Model".to_string(),
        enabled: true,
        clearance_margin: ParamLength::from_mm(1.0),
        allowed_overcut: ParamLength::from_mm(0.0),
        kind: FixtureKind::ImportedModel {
            model_id: "no_such_fixture_model".to_string(),
            offset_wcs: std::array::from_fn(|_| ParamLength::from_mm(0.0)),
            rotate_deg: [0.0; 3],
        },
        color_rgba: None,
    };

    project.setups[0].fixtures = vec![
        FixtureBody {
            id: "fix_vb_err".to_string(),
            name: "Bad VBlock".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::VBlock(Box::new(vb_err)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_vb_deep".to_string(),
            name: "Deep VBlock".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::VBlock(Box::new(vb_deep)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_vb_overlap".to_string(),
            name: "Overlapping VBlocks".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::VBlock(Box::new(vb_overlap)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_par_zero".to_string(),
            name: "Zero Parallels".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::ParallelsPair(Box::new(par_zero)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_par_exp".to_string(),
            name: "Bad Explicit Parallels".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::ParallelsPair(Box::new(par_explicit)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_par_overlap".to_string(),
            name: "Overlapping Parallels".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::ParallelsPair(Box::new(par_overlap)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_blk_err".to_string(),
            name: "Zero Spacing 123".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::SetupBlock123(Box::new(blk_err)),
            color_rgba: None,
        },
        FixtureBody {
            id: "fix_blk_overlap".to_string(),
            name: "Overlapping 123".to_string(),
            enabled: true,
            clearance_margin: ParamLength::from_mm(1.0),
            allowed_overcut: ParamLength::from_mm(0.0),
            kind: FixtureKind::SetupBlock123(Box::new(blk_overlap)),
            color_rgba: None,
        },
        imported_missing,
        bad_vise,
    ];

    let mut op = Operation::new("op_face", "Facing", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    project.setups[0].operations = vec![op];

    // Also run on-disk sketch asset drift / missing file + oversized machine travel validation
    // against `"carvera-air"` with a real `project_dir` so on-disk asset & machine checks execute.
    let val_dir = create_private_temp_extract_dir("bdd_p45_val_disk")
        .map_err(|e| StepError::Execution(format!("create val temp dir: {e}")))?;
    let _val_guard = TempExtractGuard::new(val_dir.clone());
    let disk_svg_path = val_dir.join("changed.svg");
    std::fs::write(&disk_svg_path, b"<svg xmlns='http://www.w3.org/2000/svg'/>")
        .map_err(|e| StepError::Execution(format!("write changed.svg: {e}")))?;
    let mut disk_proj = project.clone();
    disk_proj.machine_id = Some("carvera-air".to_string());
    disk_proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(420.0),
        depth_y: ParamLength::from_mm(260.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: Default::default(),
        z_align: Default::default(),
    };
    let mut sk_changed = disk_proj.sketches[0].clone();
    sk_changed.id = "sk_changed_disk".to_string();
    if let Some(a) = sk_changed.source_asset.as_mut() {
        a.path = "changed.svg".to_string();
        a.sha256 = "000000000000".to_string();
    }
    let mut sk_missing = disk_proj.sketches[0].clone();
    sk_missing.id = "sk_missing_disk".to_string();
    if let Some(a) = sk_missing.source_asset.as_mut() {
        a.path = "does_not_exist.svg".to_string();
    }
    disk_proj.sketches.push(sk_changed);
    disk_proj.sketches.push(sk_missing);
    // Add an invalid zero-diameter tool to `disk_proj` so tool validation errors also execute.
    let mut bad_tool = flat_endmill("em_zero_bad", 99, 6.0).build();
    bad_tool.geometry = chip_tools::CutterGeometry::FlatEndmill {
        diameter_mm: 0.0,
        flute_length_mm: 10.0,
        overall_length_mm: 40.0,
        shank_diameter_mm: 6.0,
        flutes: 2,
    };
    disk_proj.setups[0]
        .part_placements
        .push(chip_cam::SetupPartPlacement::new("nonexistent_part_model"));
    disk_proj.setups[0].wcs.origin = chip_cam::WcsOriginMode::FixtureDatumPin {
        fixture_id: "nonexistent_fixture_plate".to_string(),
        pin_id: "nonexistent_pin".to_string(),
        z_datum: Default::default(),
    };
    disk_proj.tools.push(bad_tool);
    let disk_rep = validate_project(&disk_proj, Some(&val_dir), Some(&doc));
    if disk_rep.warning_count() < 2 {
        return Err(StepError::Execution(format!(
            "expected on-disk asset/machine validation warnings, got {:?}",
            disk_rep.diagnostics
        )));
    }

    world.cad_doc = Some(doc);
    world.project = Some(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.active_setup_idx = 0;
    Ok(())
}

/// Verifies `report` caught V-block, parallels, 1-2-3 block, imported fixture, shared keep-out,
/// and sketch source asset validation diagnostics.
pub fn verify_fixture_and_asset_validation_diagnostics(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let errors: Vec<String> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.to_ascii_lowercase())
        .collect();
    let warnings: Vec<String> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Warning)
        .map(|d| d.message.to_ascii_lowercase())
        .collect();

    let required_errors = [
        ("v-block", "v-block"),
        ("parallels", "parallels"),
        ("1-2-3 setup block", "1-2-3"),
        ("shared avoid clearance", "radial_clearance"),
        ("missing imported fixture model", "no_such_fixture_model"),
    ];
    for (label, needle) in required_errors {
        if !errors.iter().any(|m| m.contains(needle)) {
            return Err(StepError::Assertion(format!(
                "validation missing expected {label} error (needle '{needle}') in {errors:?}"
            )));
        }
    }
    let required_warnings = [
        ("overlapping V-blocks", "twin v-blocks overlap"),
        ("overlapping parallels", "parallel bars overlap"),
        ("overlapping 1-2-3 risers", "riser blocks overlap"),
        ("unregistered built-in sketch asset", "unregistered"),
    ];
    for (label, needle) in required_warnings {
        if !warnings.iter().any(|m| m.contains(needle)) {
            return Err(StepError::Assertion(format!(
                "validation missing expected {label} warning (needle '{needle}') in {warnings:?}"
            )));
        }
    }
    Ok(())
}

fn then_validation_reports_all_fixture_and_asset_diagnostics(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_fixture_and_asset_validation_diagnostics(report)
}

// ── Scenario 12: Mesh project + fixture model + SVG sketch asset bundle round-trip ─────────────

fn make_box_stl_bytes(lx: f64, ly: f64, lz: f64) -> Vec<u8> {
    encode_binary_stl(
        "bdd_mesh_box",
        &[
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(lx, ly, 0.0),
                DVec3::new(lx, 0.0, 0.0),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(0.0, ly, 0.0),
                DVec3::new(lx, ly, 0.0),
            ],
            [
                DVec3::new(0.0, 0.0, lz),
                DVec3::new(lx, 0.0, lz),
                DVec3::new(lx, ly, lz),
            ],
            [
                DVec3::new(0.0, 0.0, lz),
                DVec3::new(lx, ly, lz),
                DVec3::new(0.0, ly, lz),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(lx, 0.0, 0.0),
                DVec3::new(lx, 0.0, lz),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(lx, 0.0, lz),
                DVec3::new(0.0, 0.0, lz),
            ],
            [
                DVec3::new(0.0, ly, 0.0),
                DVec3::new(lx, ly, lz),
                DVec3::new(lx, ly, 0.0),
            ],
            [
                DVec3::new(0.0, ly, 0.0),
                DVec3::new(0.0, ly, lz),
                DVec3::new(lx, ly, lz),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(0.0, 0.0, lz),
                DVec3::new(0.0, ly, lz),
            ],
            [
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(0.0, ly, lz),
                DVec3::new(0.0, ly, 0.0),
            ],
            [
                DVec3::new(lx, 0.0, 0.0),
                DVec3::new(lx, ly, lz),
                DVec3::new(lx, 0.0, lz),
            ],
            [
                DVec3::new(lx, 0.0, 0.0),
                DVec3::new(lx, ly, 0.0),
                DVec3::new(lx, ly, lz),
            ],
        ],
    )
}

fn given_mesh_project_with_fixture_and_svg_asset(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_meshb_lx_mm", 40.0, 64.0, 4.0);
    let ly = world.rng.f64_step("p45_meshb_ly_mm", 32.0, 48.0, 4.0);
    let lz = world.rng.f64_step("p45_meshb_lz_mm", 10.0, 18.0, 2.0);

    let src_dir = create_private_temp_extract_dir("bdd_p45_mesh_bundle_src")
        .map_err(|e| StepError::Execution(format!("create mesh bundle src dir: {e}")))?;

    let part_stl = make_box_stl_bytes(lx, ly, lz);
    let part_path = src_dir.join("part_mesh.stl");
    std::fs::write(&part_path, &part_stl)
        .map_err(|e| StepError::Execution(format!("write part_mesh.stl: {e}")))?;

    let part2_stl = make_box_stl_bytes(24.0, 20.0, 8.0);
    let part2_path = src_dir.join("part_mesh_2.stl");
    std::fs::write(&part2_path, &part2_stl)
        .map_err(|e| StepError::Execution(format!("write part_mesh_2.stl: {e}")))?;

    let fix_stl = make_box_stl_bytes(20.0, 20.0, 10.0);
    let fix_path = src_dir.join("clamp_fixture.stl");
    std::fs::write(&fix_path, &fix_stl)
        .map_err(|e| StepError::Execution(format!("write clamp_fixture.stl: {e}")))?;

    let font_path = src_dir.join("custom_font.ttf");
    std::fs::write(&font_path, BUILTIN_DEJAVU_SANS_BOLD_TTF)
        .map_err(|e| StepError::Execution(format!("write custom_font.ttf: {e}")))?;
    let font_sha = compute_sha256_hex(BUILTIN_DEJAVU_SANS_BOLD_TTF);

    let svg_bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="24mm" viewBox="0 0 40 24"><rect x="2" y="2" width="36" height="20" fill="none" stroke="black"/></svg>"#;
    let svg_path = src_dir.join("inlay.svg");
    std::fs::write(&svg_path, svg_bytes)
        .map_err(|e| StepError::Execution(format!("write inlay.svg: {e}")))?;

    let proj_file_path = src_dir.join("project.chip.toml");
    let rel_part = portable_model_path(Some(&proj_file_path), &part_path);
    let rel_part2 = portable_model_path(Some(&proj_file_path), &part2_path);
    let rel_fix = portable_model_path(Some(&proj_file_path), &fix_path);

    let starter = default_starter_tool_library();
    let part_entry = ModelEntry::new("mesh_part_1", &rel_part, compute_sha256_hex(&part_stl));
    let mut project = ProjectDocument::new_from_mesh(
        "Mesh Fixture SVG Bundle Project",
        part_entry,
        &starter.tools,
    );
    project.models.push(ModelEntry::new(
        "mesh_part_2",
        &rel_part2,
        compute_sha256_hex(&part2_stl),
    ));
    project.models.push(ModelEntry::new_fixture(
        "fix_model_1",
        &rel_fix,
        compute_sha256_hex(&fix_stl),
    ));
    project.apply_model_transform(0, ModelTransform::y_up_to_z_up());
    let empty_parts = BTreeMap::new();
    let placement_count_before = project
        .effective_setup_part_placements(0, &empty_parts)
        .len();

    // Exercise multi-part `compose_setup_cad_document` (2+ part models branch in `bundle.rs`)
    // and in-memory `pack_chipz_bundle_bytes`.
    let mut part_cads = BTreeMap::new();
    let doc1 = chip_cad::load_mesh_cad_document(
        "part_mesh.stl",
        &part_stl,
        &chip_cad::MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load part_mesh.stl: {e}")))?;
    let doc2 = chip_cad::load_mesh_cad_document(
        "part_mesh_2.stl",
        &part2_stl,
        &chip_cad::MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load part_mesh_2.stl: {e}")))?;
    part_cads.insert("mesh_part_1".to_string(), doc1);
    part_cads.insert("mesh_part_2".to_string(), doc2);
    let composed =
        compose_setup_cad_document(&project, 0, &part_cads).map_err(StepError::Execution)?;
    if composed.doc.meshes.len() < 2 {
        return Err(StepError::Execution(format!(
            "expected >= 2 composed part meshes, got {}",
            composed.doc.meshes.len()
        )));
    }

    let setup_id = project.setups[0].id.clone();
    let svg_opts = SvgImportOptions {
        sketch_id: "sk_svg_inlay".to_string(),
        sketch_name: "SVG Inlay Sketch".to_string(),
        setup_id: setup_id.clone(),
        source_path: Some("inlay.svg".to_string()),
        ..SvgImportOptions::default()
    };
    let mut sk = import_svg_bytes(svg_bytes, &svg_opts)
        .map_err(|e| StepError::Execution(format!("import_svg_bytes inlay.svg: {e}")))?
        .sketch;
    sk.entities.push(SketchEntityEntry {
        id: "ent_custom_font_text".to_string(),
        name: "Custom Font Label".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "OK".to_string(),
            font: SketchFontSource::CustomFile {
                path: "custom_font.ttf".to_string(),
                sha256: font_sha,
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(8.0),
            x: ParamLength::from_mm(4.0),
            y: ParamLength::from_mm(4.0),
            h_align: TextHAlign::Left,
            v_align: TextVAlign::Baseline,
            letter_spacing: ParamLength::from_mm(0.0),
            line_spacing_factor: 1.2,
            rotation_deg: 0.0,
            arc_fit_tolerance_mm: 0.05,
            mirror_x: false,
        }),
    });
    project.sketches.push(sk);

    let (mem_zip, _) = pack_chipz_bundle_bytes(&project, Some(&src_dir), &[], &[])
        .map_err(|e| StepError::Execution(format!("pack_chipz_bundle_bytes failed: {e}")))?;
    if mem_zip.is_empty() {
        return Err(StepError::Execution(
            "pack_chipz_bundle_bytes produced empty archive".to_string(),
        ));
    }
    let (opt_zip, _) = pack_chipz_bundle_with_options(&ChipzPackOptions {
        project: &project,
        project_dir: Some(&src_dir),
        fallback_model_bytes: &[],
        fallback_vector_bytes: &[("inlay.svg", svg_bytes.as_slice())],
        extra_custom_posts: &[],
    })
    .map_err(|e| StepError::Execution(format!("pack_chipz_bundle_with_options failed: {e}")))?;
    if opt_zip.is_empty() {
        return Err(StepError::Execution(
            "pack_chipz_bundle_with_options produced empty archive".to_string(),
        ));
    }
    // Also verify `ProjectDocument::save_to_path` / `load_from_path` TOML file I/O round-trip.
    let saved_toml_path = src_dir.join("saved_roundtrip.chip.toml");
    project
        .save_to_path(&saved_toml_path)
        .map_err(|e| StepError::Execution(format!("save_to_path failed: {e}")))?;
    let loaded_file_proj = ProjectDocument::load_from_path(&saved_toml_path)
        .map_err(|e| StepError::Execution(format!("load_from_path failed: {e}")))?;
    if loaded_file_proj.models.len() != project.models.len() {
        return Err(StepError::Execution(
            "load_from_path model count mismatch".to_string(),
        ));
    }

    let val_parts = validate_project_with_parts(&project, Some(&src_dir), Some(&part_cads));
    if !val_parts.is_valid() {
        return Err(StepError::Execution(format!(
            "validate_project_with_parts reported unexpected errors: {:?}",
            val_parts.diagnostics
        )));
    }

    let toml_text = project
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("serialize mesh bundle project: {e}")))?;
    std::fs::write(src_dir.join("job.chip.toml"), toml_text)
        .map_err(|e| StepError::Execution(format!("write job.chip.toml for bundle pack: {e}")))?;

    let doc = CadDocument::empty();
    world.cad_doc = Some(doc);
    world.project = Some(project);
    world.active_setup_idx = 0;
    world.project_state.p45_m3_extra.mesh_bundle_src_dir = Some(src_dir);
    world.project_state.p45_m3_extra.mesh_bundle_obs = Some(MeshFixtureBundleObservation {
        expected_model_id: "mesh_part_1".to_string(),
        expected_fixture_model_id: "fix_model_1".to_string(),
        expected_svg_sketch_id: "sk_svg_inlay".to_string(),
        portable_rel_path: rel_part,
        placement_count_before,
        roundtrip: None,
    });
    Ok(())
}

fn when_pack_and_unpack_mesh_fixture_svg_bundle(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?
        .clone();
    let src_dir = world
        .project_state
        .p45_m3_extra
        .mesh_bundle_src_dir
        .take()
        .ok_or_else(|| StepError::MissingState("mesh_bundle_src_dir".to_string()))?;
    let _src_guard = TempExtractGuard::new(src_dir.clone());

    let work_dir = create_private_temp_extract_dir("bdd_p45_mesh_bundle_out")
        .map_err(|e| StepError::Execution(format!("create mesh bundle work dir: {e}")))?;
    let _work_guard = TempExtractGuard::new(work_dir.clone());
    let archive_path = work_dir.join("mesh_fixture_svg.chipz");
    let extract_dir = work_dir.join("extracted");

    let roundtrip =
        world
            .driver
            .pack_and_unpack_bundle(&project, &src_dir, &archive_path, &extract_dir)?;
    world.mark_driver_exercised();

    if let Some(obs) = world.project_state.p45_m3_extra.mesh_bundle_obs.as_mut() {
        obs.roundtrip = Some(roundtrip);
    }
    Ok(())
}

/// Verifies the unpacked mesh project preserves its transformed mesh model, fixture model role,
/// portable relative path, and SVG vector source asset cleanly.
pub fn verify_mesh_fixture_svg_bundle_roundtrip(
    obs: &MeshFixtureBundleObservation,
) -> Result<(), StepError> {
    let rt = obs
        .roundtrip
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mesh_bundle_obs.roundtrip".to_string()))?;
    if obs.portable_rel_path != "part_mesh.stl" || obs.placement_count_before < 1 {
        return Err(StepError::Assertion(format!(
            "unexpected portable_rel_path '{}' or placement_count {}",
            obs.portable_rel_path, obs.placement_count_before
        )));
    }
    let part = rt
        .unpacked_project
        .model_by_id(&obs.expected_model_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "unpacked project missing mesh model '{}'",
                obs.expected_model_id
            ))
        })?;
    if part.transform != ModelTransform::y_up_to_z_up() {
        return Err(StepError::Assertion(format!(
            "unpacked mesh model transform {:?} != Y-up->Z-up",
            part.transform
        )));
    }
    let fix = rt
        .unpacked_project
        .model_by_id(&obs.expected_fixture_model_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "unpacked project missing fixture model '{}'",
                obs.expected_fixture_model_id
            ))
        })?;
    if fix.role != ModelRole::Fixture {
        return Err(StepError::Assertion(format!(
            "unpacked fixture model '{}' role {:?} != Fixture",
            fix.id, fix.role
        )));
    }
    let sk = rt
        .unpacked_project
        .sketches
        .iter()
        .find(|s| s.id == obs.expected_svg_sketch_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "unpacked project missing SVG sketch '{}'",
                obs.expected_svg_sketch_id
            ))
        })?;
    if sk.source_asset.is_none() {
        return Err(StepError::Assertion(format!(
            "unpacked SVG sketch '{}' lost its VectorSourceAsset metadata",
            sk.id
        )));
    }
    Ok(())
}

fn then_unpacked_mesh_fixture_svg_project_intact(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3_extra
        .mesh_bundle_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mesh_bundle_obs".to_string()))?;
    verify_mesh_fixture_svg_bundle_roundtrip(obs)
}
