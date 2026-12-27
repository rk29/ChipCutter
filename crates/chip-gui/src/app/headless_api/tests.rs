#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{path::PathBuf, time::Duration};

use chip_cad::{MeasureSnapTarget, MeshUnitKind, ModelTransform};
use chip_cam::{
    BoxAnchor27, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset,
    GridCoord, MachinabilityFix, Operation, OperationKind, OperationStatus, PinWcsZDatum,
    RestMachiningMode, RotaryConfig, SharedAvoidRegion, StockConfig, WcsConfig, WcsOriginMode,
};
use chip_demos::build_pure2d_router_panel_demo_project;
use chip_fixtures::{
    sample_badge_logo_svg, sample_machined_plate_step, sample_revised_part_pair_step,
    sample_router_panel_dxf, sample_sculpted_dome_stl_bytes,
};
use chip_machines::MachineStorageError;
use chip_math::{DVec3, ParamLength};
use chip_post::PostError;
use chip_project::{
    BundleError, FixturePlateWorkflowConfig, FlipJigConfig, ModelEntry, ProjectIoError,
    SoftJawConfig, create_private_temp_extract_dir,
};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{
    DxfImportOptions, HersheyFontKind, SketchAnchor, SketchFontSource, SketchLayer, SketchPlaneRef,
    SketchTextSpec, SvgImportOptions, TextHAlign, TextVAlign,
};
use chip_tools::{ALUMINUM_6061_T6_ID, default_starter_tool_library};

use crate::app::ChipCutterApp;

struct CleanupDir(PathBuf);

impl CleanupDir {
    fn new(prefix: &str) -> Self {
        Self(create_private_temp_extract_dir(prefix).expect("create private temp dir"))
    }
}

impl Drop for CleanupDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn headless_app_with_sample_step(prefix: &str) -> (ChipCutterApp, CleanupDir, PathBuf) {
    let tmp = CleanupDir::new(prefix);
    let step_path = tmp.0.join("plate.step");
    let step_src = sample_machined_plate_step().unwrap();
    std::fs::write(&step_path, step_src).unwrap();

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_for_test(&ctx);
    app.import_step_headless(&step_path).unwrap();
    (app, tmp, step_path)
}

#[test]
fn headless_generate_simulate_preview_mesh_and_post_pipeline() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let pure2d = build_pure2d_router_panel_demo_project(None, &app.global_tools.tools);
    app.active_tab_mut()
        .expect("active tab")
        .doc_session
        .replace_document(pure2d);

    // Resolve active setup via frame cache
    let resolved = app
        .resolve_active_setup_headless()
        .expect("pure-2D setup should resolve");
    assert!(resolved.stock.aabb_wcs().is_valid());

    // Generate through JobDispatcher & settle
    app.generate_and_wait_headless(&ctx, Duration::from_secs(30))
        .expect("headless toolpath generation should settle");
    assert!(
        app.toolpath_cache()
            .get_for_operation(app.project(), 0, 0, 0)
            .is_some(),
        "toolpath cache should contain generated operations"
    );

    // Simulate through SimulationPanelState & settle
    let sim = app
        .simulate_setup_and_wait_headless(
            &ctx,
            0,
            SimEngineKind::Heightmap,
            SimResolution::Standard,
            SimVerificationConfig::default(),
            Duration::from_secs(30),
        )
        .expect("headless simulation should succeed");
    assert!(sim.removed_volume_mm3 > 0.0);

    // Preview mesh extraction (smooth and flat)
    let (v_smooth, t_smooth) = app
        .extract_preview_mesh_headless(true)
        .expect("smooth preview mesh should extract");
    let (v_flat, t_flat) = app
        .extract_preview_mesh_headless(false)
        .expect("flat preview mesh should extract");
    assert!(v_smooth > 0 && t_smooth > 0);
    assert!(v_flat > 0 && t_flat > 0);

    // Post-process active setup via GCodePreviewPanelState
    let files = app
        .post_setup_headless(0, None, "headless_panel")
        .expect("post_setup_headless should emit G-code");
    assert!(!files.is_empty());
    assert!(files.iter().all(|f| f.line_count > 5));

    // Multi-setup settlement poller returns one result per setup
    let all_sims = app
        .simulate_all_setups_and_wait_headless(&ctx, Duration::from_secs(30))
        .expect("simulate_all_setups_and_wait_headless should succeed");
    assert_eq!(all_sims.len(), app.project().setups.len());
}

#[test]
fn headless_open_project_error_paths_save_and_chipz_roundtrip() {
    let tmp = CleanupDir::new("chipcutter_m104a_proj_io");
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);

    // Missing file -> ProjectIoError::Io
    let missing = tmp.0.join("does_not_exist.chip.toml");
    assert!(matches!(
        app.open_project_headless(&missing),
        Err(ProjectIoError::Io { .. })
    ));

    // Corrupt TOML -> ProjectIoError::TomlParse
    let corrupt = tmp.0.join("corrupt.chip.toml");
    std::fs::write(&corrupt, "schema_version = [not valid toml").unwrap();
    assert!(matches!(
        app.open_project_headless(&corrupt),
        Err(ProjectIoError::TomlParse(_))
    ));

    // Future schema version -> ProjectIoError::UnsupportedSchema
    let future = tmp.0.join("future.chip.toml");
    std::fs::write(&future, "schema_version = 999\nproject_name = \"Future\"\n").unwrap();
    assert!(matches!(
        app.open_project_headless(&future),
        Err(ProjectIoError::UnsupportedSchema { found: 999, .. })
    ));

    // Valid save + open + .chipz export & open roundtrip
    let step_path = tmp.0.join("plate.step");
    std::fs::write(&step_path, sample_machined_plate_step().unwrap()).unwrap();
    let doc = app
        .import_step_headless(&step_path)
        .expect("STEP import should succeed");
    assert!(!doc.faces.is_empty());

    let proj_path = tmp.0.join("job.chip.toml");
    app.save_project_headless(&proj_path)
        .expect("save_project_headless should succeed");
    assert!(!app.has_unsaved_changes());

    let reopened = app
        .open_project_headless(&proj_path)
        .expect("open_project_headless should succeed");
    assert_eq!(reopened.models.len(), 1);
    assert!(app.effective_cad_doc_and_rev().is_some());

    // Export & unpack .chipz bundle
    let bundle_path = tmp.0.join("job.chipz");
    app.export_chipz_headless(&bundle_path, false)
        .expect("export_chipz_headless should succeed");
    assert!(bundle_path.is_file());

    let extract_dir = tmp.0.join("unpacked");
    let unpacked = app
        .open_chipz_headless(&bundle_path, &extract_dir)
        .expect("open_chipz_headless should succeed");
    assert_eq!(unpacked.models.len(), 1);
    assert!(extract_dir.join("project.chip.toml").is_file());

    // External asset path blocked when allow_external_assets == false
    let mut external_model = app.project().models[0].clone();
    external_model.path = "../outside_asset.step".to_string();
    app.active_tab_mut()
        .expect("active tab")
        .execute_command(chip_project::ProjectCommand::ReplacePrimaryPartModel {
            entry: external_model,
            record_undo: false,
            undo_label: None,
        })
        .expect("replace primary model path");
    let blocked_out = tmp.0.join("blocked.chipz");
    assert!(matches!(
        app.export_chipz_headless(&blocked_out, false),
        Err(BundleError::ExternalAssetBlocked { .. })
    ));
}

#[test]
fn headless_dxf_svg_sketch_construction_keepouts_and_measure() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);

    // DXF import via VectorImportModalState
    let dxf_rep = app
        .import_dxf_headless(&sample_router_panel_dxf(), DxfImportOptions::default())
        .expect("DXF import should succeed");
    assert!(!dxf_rep.sketch.entities.is_empty());
    assert_eq!(app.project().sketches.len(), 1);

    // Toggle construction flag on first entity
    app.set_sketch_entity_construction_headless(0, 0, true)
        .expect("setting construction flag should succeed");
    assert!(app.project().sketches[0].entities[0].is_construction);

    // SVG import via VectorImportModalState
    let svg_rep = app
        .import_svg_headless(
            sample_badge_logo_svg().as_bytes(),
            SvgImportOptions::default(),
        )
        .expect("SVG import should succeed");
    assert!(!svg_rep.sketch.entities.is_empty());
    assert_eq!(app.project().sketches.len(), 2);
    assert_ne!(app.project().sketches[0].id, app.project().sketches[1].id);

    // Invalid SVG returns Err
    assert!(
        app.import_svg_headless(b"not svg at all", SvgImportOptions::default())
            .is_err()
    );

    // Shared keep-out & linking
    let keepout = SharedAvoidRegion::new("clamp_zone", "Front Clamp");
    app.add_shared_keepout_headless(keepout);
    app.add_operation(OperationKind::Contour2D);
    app.link_shared_keepout_headless(0, 0, "clamp_zone")
        .expect("linking shared keep-out should succeed");
    // Idempotent second link should not duplicate
    app.link_shared_keepout_headless(0, 0, "clamp_zone")
        .expect("idempotent link should succeed");
    assert_eq!(
        app.project().setups[0].operations[0]
            .avoid
            .shared_region_ids,
        vec!["clamp_zone".to_string()]
    );

    // Measurement single & pair
    let a = MeasureSnapTarget::BRepVertex {
        pos_wcs: DVec3::new(0.0, 0.0, 0.0),
    };
    let b = MeasureSnapTarget::BRepVertex {
        pos_wcs: DVec3::new(30.0, 40.0, 0.0),
    };
    assert!(app.measure_single_headless(a.clone()).is_some());
    let pair = app
        .measure_pair_headless(a, b)
        .expect("pair measurement should return result");
    match pair {
        chip_cad::MeasurementResult::PointToPoint { distance_3d_mm, .. } => {
            assert!((distance_3d_mm - 50.0).abs() < 1e-6);
        }
        other => panic!("expected PointToPoint measurement, got {other:?}"),
    }
}

#[test]
fn headless_step_rebind_mesh_transform_wizards_and_reach() {
    let tmp = CleanupDir::new("chipcutter_m104a_cad");
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let starter_tools = app.global_tools.tools.clone();
    app.active_tab_mut()
        .expect("active tab")
        .execute_command(chip_project::ProjectCommand::SyncProjectTools {
            tools: starter_tools,
            overwrite_existing: false,
            prune_unused: false,
            undo_label: None,
        })
        .expect("sync starter tools");

    // STEP v1 -> associative reload/rebind to v2
    let (v1_bytes, v2_bytes) = sample_revised_part_pair_step().unwrap();
    let v1_path = tmp.0.join("part_v1.step");
    let v2_path = tmp.0.join("part_v2.step");
    std::fs::write(&v1_path, &v1_bytes).unwrap();
    std::fs::write(&v2_path, &v2_bytes).unwrap();
    app.import_step_headless(&v1_path)
        .expect("import v1 STEP should succeed");
    let report = app
        .replace_step_with_rebind_headless(&v2_path)
        .expect("associative rebind to v2 should succeed");
    assert_eq!(report.needs_repick_count, 0);

    // Setup stock, WCS, rotary, fixture, and fixture model hooks
    app.set_setup_stock_headless(
        0,
        StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(5.0),
            side_neg_x: ParamLength::from_mm(5.0),
            side_pos_y: ParamLength::from_mm(5.0),
            side_neg_y: ParamLength::from_mm(5.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(1.0),
            bottom_offset_z: ParamLength::from_mm(2.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        },
    )
    .expect("set stock");
    app.set_setup_wcs_headless(
        0,
        WcsConfig {
            origin: WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            },
            ..WcsConfig::default()
        },
    )
    .expect("set wcs");
    app.set_setup_rotary_headless(0, RotaryConfig::default())
        .expect("set rotary");
    app.add_fixture_headless(0, FixtureBody::default_vise("vise_1", "Test Vise"))
        .expect("add fixture");

    // Flip-jig & soft-jaw wizards
    let flip_plan = app
        .run_flip_jig_wizard_headless(FlipJigConfig::default())
        .expect("flip-jig wizard should succeed");
    assert_eq!(flip_plan.pin_centers_setup1_wcs.len(), 2);

    let soft_jaw_plan = app
        .run_soft_jaw_wizard_headless(SoftJawConfig::default())
        .expect("soft-jaw wizard should succeed");
    assert!(soft_jaw_plan.fixed_jaw_triangle_count > 0);
    assert!(soft_jaw_plan.movable_jaw_triangle_count > 0);

    // Reach analysis
    let tool = app.global_tools.tools[0].clone();
    let reach = app
        .run_reach_analysis_headless(0, &tool)
        .expect("reach analysis should succeed");
    assert!(reach.tool_diameter_mm > 0.0);

    // Mesh import + non-destructive transform
    let stl_path = tmp.0.join("dome.stl");
    std::fs::write(&stl_path, sample_sculpted_dome_stl_bytes()).unwrap();
    let raw_mesh = app
        .import_mesh_headless(&stl_path, Some(MeshUnitKind::Millimeter))
        .expect("STL mesh import should succeed");
    let raw_sz = raw_mesh.aabb_mm.size();
    let transformed = app
        .apply_model_transform_headless(
            0,
            ModelTransform {
                translate_mm: [10.0, 0.0, 0.0],
                rotate_deg: [0.0, 0.0, 0.0],
                scale: [2.0, 2.0, 2.0],
                mirror_x: false,
            },
        )
        .expect("model transform should succeed");
    let xf_sz = transformed.aabb_mm.size();
    assert!((xf_sz.x - raw_sz.x * 2.0).abs() < 1e-3);

    // Register a fixture model entry
    let fix_entry = ModelEntry::new_fixture(
        "fixture_dome".to_string(),
        stl_path.display().to_string(),
        String::new(),
    );
    app.add_fixture_model_headless(fix_entry)
        .expect("add fixture model entry");
    assert!(
        app.tab_manager
            .active_tab()
            .expect("active tab")
            .assets
            .fixture_models
            .contains_key("fixture_dome")
    );
}

#[test]
fn headless_machine_and_post_cloning_enforces_builtin_readonly_and_isolates_config_dir() {
    let tmp = CleanupDir::new("chipcutter_m104a_profiles");
    let machines_dir = tmp.0.join("machines");
    let posts_dir = tmp.0.join("posts");
    std::fs::create_dir_all(&machines_dir).unwrap();
    std::fs::create_dir_all(&posts_dir).unwrap();

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    assert!(
        app.session.suppress_prefs_save,
        "new_headless must suppress writing prefs.toml to $HOME"
    );

    // Built-in machine protection: cannot clone onto reserved built-in ID or delete built-in
    assert!(matches!(
        app.clone_machine_headless("generic", "generic", "Overwrite", &machines_dir),
        Err(MachineStorageError::BuiltInReadOnly { .. })
    ));
    assert!(matches!(
        app.delete_machine_headless("generic", &machines_dir),
        Err(MachineStorageError::BuiltInReadOnly { .. })
    ));

    // Valid machine clone + delete strictly inside isolated `machines_dir`
    let cloned_m = app
        .clone_machine_headless("generic", "headless-mill", "Headless Mill", &machines_dir)
        .expect("clone_machine_headless should succeed");
    assert!(!cloned_m.is_builtin);
    assert!(machines_dir.join("headless-mill.machine.toml").is_file());
    app.delete_machine_headless("headless-mill", &machines_dir)
        .expect("delete_machine_headless should succeed");
    assert!(!machines_dir.join("headless-mill.machine.toml").exists());

    // Built-in post protection: cannot clone onto reserved built-in ID or delete built-in
    assert!(matches!(
        app.clone_post_profile_headless("grbl", "grbl", "Overwrite", &posts_dir),
        Err(PostError::BuiltInReadOnly { .. })
    ));
    assert!(matches!(
        app.delete_post_profile_headless("grbl", &posts_dir),
        Err(PostError::BuiltInReadOnly { .. })
    ));

    // Valid post clone + delete strictly inside isolated `posts_dir`
    let cloned_p = app
        .clone_post_profile_headless("grbl", "headless_grbl", "Headless GRBL", &posts_dir)
        .expect("clone_post_profile_headless should succeed");
    assert!(!cloned_p.is_builtin);
    assert!(posts_dir.join("headless_grbl.post.toml").is_file());
    app.delete_post_profile_headless("headless_grbl", &posts_dir)
        .expect("delete_post_profile_headless should succeed");
    assert!(!posts_dir.join("headless_grbl.post.toml").exists());
}

#[test]
fn headless_fusion_import_validation_machinability_and_zero_home_mutation() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    assert!(app.session.suppress_prefs_save);

    // Snapshot prefs.toml mtime/existence if present in $HOME before running headless ops
    let prefs_path = crate::prefs::default_prefs_path();
    let prefs_before = prefs_path
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());

    // Trigger preference sync & recent-file recording (must NOT mutate $HOME prefs.toml)
    app.theme = crate::theme::AppTheme::Light;
    app.record_recent_file(std::path::Path::new("/tmp/headless_probe.chip.toml"));
    app.sync_and_save_prefs_if_changed(false);

    // Import Fusion 360 JSON tool library headlessly
    let fusion_json = r#"{
        "data": [{
            "type": "flat end mill",
            "unit": "millimeters",
            "description": "6mm 3FL Alu",
            "geometry": { "DC": 6.0, "LCF": 18.0, "OAL": 50.0, "LB": 24.0, "NOF": 3 },
            "post-process": { "number": 11 },
            "start-values": {
                "presets": [{
                    "name": "6061 Rough",
                    "n": 18000,
                    "v_f": 1800,
                    "stepdown": 3.0,
                    "stepover": 1.5
                }]
            }
        }]
    }"#;
    let rep = app
        .import_fusion_tools_headless("json", fusion_json.as_bytes(), "Headless Fusion")
        .expect("Fusion tool import should succeed");
    assert_eq!(rep.imported_tool_count, 1);
    assert_eq!(rep.imported_preset_count, 1);

    // Validation & machinability advisor + one-click fix
    let tool = app.global_tools.tools[0].clone();
    {
        let tab = app.active_tab_mut().expect("active tab");
        tab.execute_command(chip_project::ProjectCommand::AddOperation {
            setup_idx: 0,
            kind: OperationKind::Facing,
            adaptive_2d: false,
            name: Some("Advisor Test Op".to_string()),
            tool_library: None,
            explicit_id: Some("op_adv".to_string()),
            tool_id: None,
        })
        .expect("add advisor test op");
        let mut op = Operation::new("op_adv", "Advisor Test Op", OperationKind::Facing);
        op.tool_id = Some(tool.id.clone());
        op.feed_overrides.spindle_rpm = Some(999_999.0);
        tab.execute_command(chip_project::ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 0,
            operation: Box::new(op),
            undo_label: None,
            embed_tools: vec![tool],
        })
        .expect("update advisor test op");
    }

    let val_report = app.validate_active_project_headless(None, None);
    assert!(val_report.error_count() + val_report.warning_count() > 0);

    let adv_report = app.analyze_machinability_headless(None);
    assert_eq!(adv_report.setups.len(), 1);

    app.apply_machinability_fix_headless(
        0,
        0,
        &MachinabilityFix::SetCuttingFeed { feed_mm_min: 600.0 },
    )
    .expect("applying safe machinability fix should succeed");
    assert_eq!(
        app.project().setups[0].operations[0]
            .feed_overrides
            .cutting_feed_mm_min,
        Some(600.0)
    );

    let prefs_after = prefs_path
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    assert_eq!(
        prefs_before, prefs_after,
        "headless operations must never create or modify $HOME prefs.toml"
    );
}

#[test]
fn headless_m104b_op_edit_suppress_feeds_typography_and_filtered_generate() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let pure2d = build_pure2d_router_panel_demo_project(None, &app.global_tools.tools);
    app.active_tab_mut()
        .expect("active tab")
        .doc_session
        .replace_document(pure2d);

    // Filtered generation of a single operation
    let first_op_id = app.project().setups[0].operations[0].id.clone();
    let gen_out = app
        .generate_filtered_and_wait_headless(
            &ctx,
            None,
            Some(&first_op_id),
            Duration::from_secs(30),
        )
        .expect("filtered headless generation should settle");
    assert!(gen_out.errors.is_empty());
    assert_eq!(gen_out.generated.len(), 1);
    assert_eq!(gen_out.generated[0].1, first_op_id);

    // Mark op Clean and link a downstream Rest op, then edit stepdown -> both become Dirty
    {
        let tab = app.active_tab_mut().expect("active tab");
        assert!(
            tab.doc_session
                .set_operation_runtime_status(0, 0, OperationStatus::Clean)
        );
        let outcome = tab
            .execute_command(chip_project::ProjectCommand::AddOperation {
                setup_idx: 0,
                kind: OperationKind::Pocket2D,
                adaptive_2d: false,
                name: Some("Rest Child".to_string()),
                tool_library: None,
                explicit_id: Some("op_rest_child".to_string()),
                tool_id: None,
            })
            .expect("add rest child op");
        let chip_project::CommandOutcome::OperationAdded { op_idx, .. } = outcome else {
            panic!("expected OperationAdded");
        };
        let mut rest_op = tab.project().setups[0].operations[op_idx].clone();
        rest_op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec![first_op_id.clone()],
        };
        tab.execute_command(chip_project::ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx,
            operation: Box::new(rest_op),
            undo_label: None,
            embed_tools: Vec::new(),
        })
        .expect("configure rest child op");
        assert!(
            tab.doc_session
                .set_operation_runtime_status(0, 0, OperationStatus::Clean)
        );
        assert!(
            tab.doc_session
                .set_operation_runtime_status(0, op_idx, OperationStatus::Clean)
        );
    }
    let dirty = app
        .edit_operation_stepdown_headless(0, &first_op_id, 1.5)
        .expect("edit_operation_stepdown_headless should succeed");
    assert!(dirty.contains(&first_op_id));
    assert!(dirty.contains(&"op_rest_child".to_string()));

    // Suppress op
    app.suppress_operation_headless(0, "op_rest_child")
        .expect("suppress_operation_headless should succeed");
    assert!(
        app.project().setups[0]
            .operations
            .iter()
            .find(|o| o.id == "op_rest_child")
            .is_some_and(|o| o.suppressed)
    );

    // Coupled feeds/speeds & material preset match
    let eval = app
        .evaluate_coupled_preset_headless(6.0, 3, 180.0, 0.04, 240.0, 12_000.0, 0.05, 1500.0, 0.6);
    assert!(eval.preset_after_vc_lock.spindle_rpm > 0.0);
    assert!(eval.thinning_hint.is_some());
    let starter = default_starter_tool_library();
    assert!(
        app.match_tool_preset_headless(&starter.tools[0], ALUMINUM_6061_T6_ID)
            .is_some()
    );

    // Typography sketch entity
    let setup_id = app.project().setups[0].id.clone();
    let mut text_sk = SketchLayer::new("sk_typo_test", "Typo Test", &setup_id);
    text_sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    app.add_sketch_headless(text_sk);
    let strokes = app
        .add_typography_to_sketch_headless(
            "sk_typo_test",
            SketchTextSpec {
                content: "M104B".to_string(),
                font: SketchFontSource::Hershey {
                    font: HersheyFontKind::SimplexSans,
                },
                cap_height: ParamLength::from_mm(8.0),
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
                h_align: TextHAlign::Center,
                v_align: TextVAlign::Middle,
                letter_spacing: ParamLength::from_mm(0.0),
                line_spacing_factor: 1.25,
                mirror_x: false,
                arc_fit_tolerance_mm: 0.05,
            },
        )
        .expect("add_typography_to_sketch_headless should succeed");
    assert!(!strokes.is_empty());
}

#[test]
fn m109_headless_fixture_plate_pins_clamps_probed_wcs_and_wizard() {
    let (mut app, _tmp, step_path) = headless_app_with_sample_step("chipcutter_m109_headless");

    // 1. Add SMW 1/2" alternating-checkerboard plate headlessly to verify odd/even slot snapping
    let f_idx = app
        .add_fixture_plate_headless(0, FixturePlatePreset::SmwImperialHalfInch)
        .unwrap();
    let plate_id = app.project().setups[0].fixtures[f_idx].id.clone();

    // 2. Add reference pin (with snap from threaded (2,0) -> valid reamed hole) + clamp
    let p_idx = app
        .add_plate_pin_headless(
            0,
            f_idx,
            FixturePlatePin::new("", "Datum Pin 1", GridCoord::new(2, 0), 6.0, 6.0, true),
            true,
        )
        .unwrap();
    let c_idx = app
        .add_plate_clamp_headless(
            0,
            f_idx,
            FixturePlateClamp::default_at("", "Clamp 1", GridCoord::new(-3, 0), 0.0, 6.0),
            true,
        )
        .unwrap();
    let pin_id = match &app.project().setups[0].fixtures[f_idx].kind {
        FixtureKind::FixturePlate { pins, clamps, .. } => {
            let p = &pins[p_idx];
            assert_eq!((p.grid.col + p.grid.row).rem_euclid(2), 1);
            let c = &clamps[c_idx];
            assert_eq!((c.bolt_grid.col + c.bolt_grid.row).rem_euclid(2), 0);
            p.id.clone()
        }
        _ => panic!("expected FixturePlate"),
    };

    // 3. Anchor WCS to probed datum pin + enable probe macro header
    app.set_probed_pin_wcs_headless(0, &plate_id, &pin_id, PinWcsZDatum::PlateTop, true)
        .unwrap();
    assert!(matches!(
        app.project().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin {
            z_datum: PinWcsZDatum::PlateTop,
            ..
        }
    ));
    assert!(app.project().setups[0].emit_probe_datum_macro);

    let resolved = app.resolve_active_setup_headless().unwrap();
    let datum = resolved
        .probed_pin_datum
        .as_ref()
        .expect("probed_pin_datum must resolve");
    assert!(datum.wcs_anchored_to_pin);
    assert!(datum.pin_xy_wcs_mm[0].abs() < 1e-9);
    assert!(datum.pin_xy_wcs_mm[1].abs() < 1e-9);

    // 4. Sync viewport scene state and verify plate grid overlay + probed datum visual populate
    app.sync_viewport_scene_state();
    assert_eq!(app.highlight().fixture_meshes.len(), 1);
    assert!(
        app.highlight().fixture_meshes[0]
            .plate_grid_overlay
            .is_some()
    );
    assert!(app.highlight().probed_pin_datum.is_some());

    // 5. Run Vise-to-Fixture-Plate Dowel Flip Wizard headlessly on a fresh app
    let ctx2 = egui::Context::default();
    let mut app2 = ChipCutterApp::new_headless_for_test(&ctx2);
    app2.import_step_headless(&step_path).unwrap();
    let report = app2
        .run_fixture_plate_wizard_headless(FixturePlateWorkflowConfig::for_preset(
            FixturePlatePreset::SmwMetric20mm,
        ))
        .unwrap();
    assert_eq!(report.vise_prep_setup_idx, Some(0));
    assert_eq!(report.setup1_idx, 1);
    assert_eq!(report.setup2_idx, 2);
    assert_eq!(app2.project().setups.len(), 3);
    assert_eq!(app2.active_setup_idx(), 1);

    // Atomic undo reverts wizard cleanly
    assert!(app2.undo_headless());
    assert_eq!(app2.project().setups.len(), 1);
}

#[test]
fn m128_headless_add_rotary_module_fixture_syncs_viewport_and_supports_undo() {
    use chip_cam::{RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation};

    let (mut app, _tmp, _step_path) = headless_app_with_sample_step("chipcutter_m128_rotary");
    let f_idx = app
        .add_rotary_module_fixture_headless(0, RotaryFixturePreset::MakeraZ14thAxis, true)
        .unwrap();
    assert_eq!(f_idx, 0);
    match &app.project().setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(rot) => {
            assert_eq!(rot.preset, RotaryFixturePreset::MakeraZ14thAxis);
            assert_eq!(rot.chuck_kind, RotaryChuckKind::FourJaw);
            assert_eq!(rot.jaw_orientation, RotaryJawOrientation::Reverse);
            assert!(rot.include_tailstock);
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    app.sync_viewport_scene_state();
    assert_eq!(app.highlight().fixture_meshes.len(), 1);
    assert!(app.highlight().fixture_meshes[0].mesh.vertices.len() > 20);

    assert!(app.undo_headless());
    assert!(app.project().setups[0].fixtures.is_empty());
}

#[test]
fn p45_m7_all_setup_stock_fixture_and_wcs_variants_render_cleanly_without_exotic_glyphs() {
    use chip_cam::{
        BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixturePlateClamp,
        FixturePlatePin, FixturePlatePreset, GridCoord, InceptionJawMode, PinWcsZDatum,
        RotaryFixturePreset, StockAxis, StockConfig, StockTransform, WcsOriginMode,
    };
    use chip_math::{DVec2, DVec3, ParamLength};

    use crate::{
        layout::WorkspacePane,
        panels::{InspectorFocus, SetupTab},
    };

    const BANNED: [char; 6] = ['☑', '☐', '▾', '▸', '↳', '✓'];
    fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }
    fn pump_inspector(ctx: &egui::Context, app: &mut ChipCutterApp, t: f64) -> Vec<String> {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 2200.0),
                )),
                time: Some(t),
                ..Default::default()
            },
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        );
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        assert!(!texts.is_empty(), "inspector rendered empty frame");
        for txt in &texts {
            for ch in BANNED {
                assert!(!txt.contains(ch), "banned glyph '{ch}' in {txt:?}");
            }
            assert!(!txt.contains('\u{FFFD}'), "tofu U+FFFD in {txt:?}");
        }
        texts
    }

    let ctx = egui::Context::default();
    let (mut app, _tmp, _step_path) = headless_app_with_sample_step("chipcutter_p45_m7_variants");
    let mut t = 1.0;

    // 1. All 4 StockConfig variants render their expected mode controls cleanly
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);
    let stocks = [
        StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(4.0),
            side_neg_x: ParamLength::from_mm(6.0),
            side_pos_y: ParamLength::from_mm(5.0),
            side_neg_y: ParamLength::from_mm(3.0),
            symmetric_xy: false,
            top_offset_z: ParamLength::from_mm(2.0),
            bottom_offset_z: ParamLength::from_mm(3.0),
            sheet_thickness_z: ParamLength::from_mm(15.0),
            round_increment_mm: Some(5.0),
        },
        StockConfig::FixedBox {
            width_x: ParamLength::from_mm(120.0),
            depth_y: ParamLength::from_mm(90.0),
            height_z: ParamLength::from_mm(25.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromTop {
                top_allowance: ParamLength::from_mm(1.5),
            },
        },
        StockConfig::RelativeCylinder {
            axis: StockAxis::X,
            radial_offset: ParamLength::from_mm(3.0),
            top_offset: ParamLength::from_mm(2.0),
            bottom_offset: ParamLength::from_mm(2.0),
        },
        StockConfig::FixedCylinder {
            axis: StockAxis::Z,
            diameter: ParamLength::from_mm(60.0),
            length: ParamLength::from_mm(40.0),
            axial_top_offset: ParamLength::from_mm(2.0),
        },
    ];
    for stock in stocks {
        app.set_setup_stock_headless(0, stock).unwrap();
        app.set_setup_stock_transform_headless(
            0,
            StockTransform {
                rotate_deg: [10.0, -5.0, 15.0],
                translate_mm: [1.0, -1.0, 0.0],
            },
        )
        .unwrap();
        t += 0.05;
        let texts = pump_inspector(&ctx, &mut app, t);
        assert!(texts.iter().any(|s| s.contains("Stock")));
    }

    // 2. All FixtureBody editor kinds render cleanly
    let mut plate = FixtureBody::default_fixture_plate(
        "cov_plate",
        "SMW Fixture Plate",
        FixturePlatePreset::default(),
    );
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "cov_pin_a",
            "Datum Pin A",
            GridCoord { col: 1, row: 1 },
            6.0,
            10.0,
            true,
        ));
        clamps.push(FixturePlateClamp::default_at(
            "cov_clamp_1",
            "Edge Clamp 1",
            GridCoord { col: 3, row: 1 },
            0.0,
            20.0,
        ));
    }
    app.set_setup_fixtures_headless(
        0,
        vec![
            FixtureBody::default_vise("cov_vise", "Generic Vise"),
            FixtureBody::default_inception_low_profile_vise(
                "cov_lp_vise",
                "Low Profile Vise",
                InceptionJawMode::default(),
            ),
            FixtureBody::default_toe_clamp("cov_toe", "Toe Clamp", DVec2::new(35.0, 0.0), 0.0),
            FixtureBody::default_spoilboard("cov_spoil", "MDF Spoilboard"),
            FixtureBody::default_box_keepout(
                "cov_box_ko",
                "Box KeepOut",
                DVec3::new(0.0, 40.0, 5.0),
            ),
            FixtureBody::default_cylinder_keepout(
                "cov_cyl_ko",
                "Bolt KeepOut",
                DVec2::new(-30.0, 0.0),
                0.0,
                18.0,
            ),
            plate,
            FixtureBody::default_rotary_module(
                "cov_rotary",
                "Carvera Air 4th Axis",
                RotaryFixturePreset::default(),
            ),
            FixtureBody::default_vblock("cov_vblock", "90 deg V-Block"),
            FixtureBody::default_parallels("cov_par", "Matched Parallels"),
            FixtureBody::default_block_123("cov_123", "1-2-3 Block"),
        ],
    )
    .unwrap();
    app.set_setup_tab(SetupTab::Fixtures);
    for idx in 0..app.project().setups[0].fixtures.len() {
        app.set_selected_fixture_idx(Some(idx));
        t += 0.05;
        let texts = pump_inspector(&ctx, &mut app, t);
        assert!(texts.iter().any(|s| s.contains("Fixture")));
    }

    // 3. WCS origin variants (StockBoxPoint, ModelBoxPoint, FixtureDatumPin)
    app.set_setup_tab(SetupTab::Wcs);
    for origin in [
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        },
        WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_FRONT_LEFT,
        },
        WcsOriginMode::FixtureDatumPin {
            fixture_id: "cov_plate".to_string(),
            pin_id: "cov_pin_a".to_string(),
            z_datum: PinWcsZDatum::StockTop,
        },
        WcsOriginMode::FixtureDatumPin {
            fixture_id: "cov_plate".to_string(),
            pin_id: "cov_pin_a".to_string(),
            z_datum: PinWcsZDatum::PlateTop,
        },
    ] {
        let mut wcs = app.project().setups[0].wcs.clone();
        wcs.origin = origin;
        app.set_setup_wcs_headless(0, wcs).unwrap();
        t += 0.05;
        let texts = pump_inspector(&ctx, &mut app, t);
        assert!(
            texts
                .iter()
                .any(|s| s.contains("Work Offset") || s.contains("WCS Origin")),
            "WCS tab did not render expected Work Offset / WCS Origin heading: {texts:?}"
        );
    }

    // 4. All SimStockDisplayMode transitions preserve clean enum state
    for mode in crate::panels::simulation::SimStockDisplayMode::ALL {
        app.set_sim_stock_display_mode_headless(mode);
        assert_eq!(app.sim_stock_display_mode(), mode);
    }
}

#[test]
fn p45_m7_all_cutter_geometry_variants_render_cleanly_in_tool_library() {
    use chip_math::DisplayUnit;
    use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};

    const BANNED: [char; 6] = ['☑', '☐', '▾', '▸', '↳', '✓'];
    fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let variants: &[(&str, CutterGeometry)] = &[
        (
            "Flat",
            CutterGeometry::FlatEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "Ball",
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        (
            "Bull",
            CutterGeometry::BullNoseEndmill {
                diameter_mm: 6.0,
                corner_radius_mm: 1.0,
                flute_length_mm: 18.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        (
            "Chamfer",
            CutterGeometry::ChamferMill {
                diameter_mm: 6.0,
                tip_diameter_mm: 0.4,
                included_angle_deg: 90.0,
                flute_length_mm: 10.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        (
            "Drill",
            CutterGeometry::TwistDrill {
                diameter_mm: 5.0,
                point_angle_deg: 118.0,
                flute_length_mm: 30.0,
                overall_length_mm: 70.0,
                shank_diameter_mm: 5.0,
                flutes: 2,
            },
        ),
        (
            "Thread",
            CutterGeometry::ThreadMill {
                diameter_mm: 4.8,
                neck_diameter_mm: 3.2,
                neck_length_mm: 14.0,
                pitch_mm: 1.0,
                teeth_count: 1,
                thread_angle_deg: 60.0,
                flute_length_mm: 12.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        (
            "Lollipop",
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 18.0,
                flute_length_mm: 6.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        (
            "Slot",
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 3.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 6.0,
                neck_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        (
            "Dovetail",
            CutterGeometry::DovetailCutter {
                diameter_mm: 12.0,
                side_angle_deg: 60.0,
                cutting_height_mm: 4.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 5.5,
                neck_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
    ];

    app.open_tool_library_modal();
    let mut t = 1.0;
    for (idx, (label, geom)) in variants.iter().enumerate() {
        let tid = format!("p45_m7_geom_{idx}");
        app.add_user_global_tool_headless(Tool {
            id: ToolId(tid.clone()),
            tool_number: 50 + idx as u32,
            length_offset_number: 50 + idx as u32,
            diameter_offset_number: 50 + idx as u32,
            name: format!("Smoke {label} Cutter"),
            vendor: Some("ChipCutter".to_string()),
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 35.0,
            geometry: geom.clone(),
            presets: Vec::new(),
        })
        .unwrap();
        let pos = app
            .global_tools()
            .tools
            .iter()
            .position(|tool| tool.id.0 == tid)
            .expect("inserted smoke tool must exist in global_tools");
        app.tool_library_modal_mut().selected_tool_idx = pos;
        let mut texts = Vec::new();
        for _ in 0..2 {
            t += 0.05;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 1400.0),
                    )),
                    time: Some(t),
                    ..Default::default()
                },
                |ui| app.render_headless_modals_frame(ui.ctx()),
            );
            out.textures_delta.clear();
            texts.clear();
            for cs in &out.shapes {
                collect_texts(&cs.shape, &mut texts);
            }
        }
        let expected_name = format!("Smoke {label} Cutter");
        assert!(
            texts.iter().any(|s| s.contains(&expected_name)),
            "Tool Library did not render selected cutter '{expected_name}'"
        );
        assert!(
            texts.iter().any(|s| s.contains("Physical Geometry"))
                && texts.iter().any(|s| s.contains("Geometry Valid")),
            "CutterGeometry::{label} did not render Physical Geometry / Geometry Valid"
        );
        for txt in &texts {
            for ch in BANNED {
                assert!(!txt.contains(ch), "banned glyph '{ch}' in {txt:?}");
            }
            assert!(!txt.contains('\u{FFFD}'), "tofu U+FFFD in {txt:?}");
        }
    }
}
