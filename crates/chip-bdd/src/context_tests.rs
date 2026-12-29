//! Unit tests for `WorldCursor`, `ModelFeatures`, `ModelArchetype` determinism & auto-sizing,
//! multi-model `CliDriver` materialization, opt-in `kebab-case` `StepParam` validation, and
//! `audit_no_ambiguous_adjacent_contextual_ops` (`p40-m1`).

use std::{collections::BTreeMap, fs};

use chip_cam::{MachiningBoundaryMode, OperationKind, StockConfig, ToolContainmentMode};
use chip_math::DVec2;
use chip_project::{ModelEntry, ProjectDocument};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        geometry::box_stl_bytes,
        model_archetypes::build_model_archetype,
        world_context::{
            ContextBoundarySpec, ContextCutterClass, ContextFaultSpec, ContextFixtureSpec,
            ContextSetupKind, ContextStockPreset, add_contextual_setup,
            add_fixture_to_active_setup, append_contextual_operation, apply_boundary_to_active_op,
            apply_fault_to_active_op, apply_sim_plan_to_request, attach_model_archetype,
            attach_secondary_model_bytes,
        },
    },
    context::{ModelArchetype, OpTag, SetupTag, SimFaultKind},
    driver::{CliDriver, DriverSimSetupRequest},
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    registry::{
        ExecutionMode, ScenarioSpec, StepError, StepKind, StepRegistry, StepSpec,
        audit_no_ambiguous_adjacent_contextual_ops, is_operation_adding_step_text,
    },
    template::{StepParam, StepTemplateError, is_valid_kebab_case, validate_param_type_spec},
    world::BddWorld,
};

fn test_world(tag: &str, iter: usize) -> BddWorld {
    BddWorld::new(GenCtx::for_scenario(tag, DEFAULT_BASE_SEED, iter))
}

// ── 1. WorldCursor Transitions, Implicit Init, & Missing-State Diagnostics ─────────────────────────

#[test]
fn world_cursor_missing_state_diagnostics_and_lifecycle_transitions() {
    let mut world = test_world("ctx::cursor_lifecycle", 0);

    // Before any setup/op/model exists, cursor guards must emit MissingState cleanly.
    assert!(matches!(
        world.cursor.require_setup_idx(),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        world.cursor.require_op_coords(),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        world.cursor.require_model_features(),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        apply_boundary_to_active_op(&mut world, ContextBoundarySpec::default(), None),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        add_fixture_to_active_setup(
            &mut world,
            ContextFixtureSpec::WorkholdingClampOverlappingCut
        ),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        apply_fault_to_active_op(&mut world, ContextFaultSpec::RapidBelowStockTop),
        Err(StepError::MissingState(_))
    ));

    // Attach archetype -> implicit project init + model_files sync + ModelFeatures populated.
    let features = match attach_model_archetype(&mut world, ModelArchetype::CircularDome) {
        Ok(f) => f,
        Err(e) => panic!("attach CircularDome failed: {e}"),
    };
    assert!(world.project_doc().is_some());
    assert!(world.cad_doc.is_some());
    assert!(world.primary_model_bytes.is_some());
    assert!(world.model_files.contains_key(&features.file_name));
    assert_eq!(
        world.cursor.active_model_id.as_deref(),
        Some("model_circular_dome")
    );
    assert!(world.cursor.active_setup_idx.is_none());

    // Add Setup 0 (BoxStock) and verify active_setup_idx sync.
    let s0 = match add_contextual_setup(
        &mut world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::RectangularBox,
        Some(SetupTag::BoxStock),
    ) {
        Ok(idx) => idx,
        Err(e) => panic!("add BoxStock setup failed: {e}"),
    };
    assert_eq!(s0, 0);
    assert_eq!(world.active_setup_idx, 0);
    assert_eq!(world.cursor.active_setup_idx, Some(0));
    assert_eq!(world.cursor.active_op_idx, None);
    assert_eq!(world.cursor.setup_by_tag(SetupTag::BoxStock).ok(), Some(0));
    assert!(matches!(
        world.cursor.setup_by_tag(SetupTag::CylindricalStock),
        Err(StepError::MissingState(_))
    ));

    // Append two contrasted operations on Setup 0 and apply boundaries + tags.
    let op0 = match append_contextual_operation(
        &mut world,
        OperationKind::Adaptive3D,
        "Adaptive Inside",
        Some(ContextCutterClass::FlatEndmill),
        Some(OpTag::ToolInside),
    ) {
        Ok(c) => c,
        Err(e) => panic!("append op0 failed: {e}"),
    };
    assert_eq!(op0, (0, 0));
    assert_eq!(world.cursor.active_op_idx, Some(0));
    if let Err(e) = apply_boundary_to_active_op(
        &mut world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::ModelSilhouette,
            containment: ToolContainmentMode::ToolInsideBoundary,
            offset_mm: 0.0,
            ..ContextBoundarySpec::default()
        },
        None,
    ) {
        panic!("apply boundary on op0 failed: {e}");
    }

    let op1 = match append_contextual_operation(
        &mut world,
        OperationKind::Adaptive3D,
        "Adaptive Outside",
        None,
        None,
    ) {
        Ok(c) => c,
        Err(e) => panic!("append op1 failed: {e}"),
    };
    assert_eq!(op1, (0, 1));
    if let Err(e) = apply_boundary_to_active_op(
        &mut world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::ModelBoundingBox,
            containment: ToolContainmentMode::ToolOutsideBoundary,
            offset_mm: 1.5,
            per_side_offsets_mm: Some([2.0, -2.0, 1.0, -1.5]),
            selected_rect_xy: Some((DVec2::new(1.0, 2.0), DVec2::new(20.0, 14.0))),
            ..ContextBoundarySpec::default()
        },
        Some(OpTag::ToolOutside),
    ) {
        panic!("apply boundary on op1 failed: {e}");
    }

    assert_eq!(world.cursor.op_by_tag(OpTag::ToolInside).ok(), Some((0, 0)));
    assert_eq!(
        world.cursor.op_by_tag(OpTag::ToolOutside).ok(),
        Some((0, 1))
    );
    assert!(matches!(
        world.cursor.op_by_tag(OpTag::RestFinish),
        Err(StepError::MissingState(_))
    ));
    let outside_params = match world.cursor.op_params_by_tag(OpTag::ToolOutside) {
        Ok(p) => p,
        Err(e) => panic!("missing OpContextParams for ToolOutside: {e}"),
    };
    assert_eq!(outside_params.boundary_offset_mm, Some(1.5));
    assert_eq!(
        outside_params.per_side_offsets_mm,
        Some([2.0, -2.0, 1.0, -1.5])
    );
    assert_eq!(outside_params.tool_radius_mm, Some(3.0));

    // Adding Setup 1 (Cylindrical) must advance active_setup_idx and clear active_op_idx.
    let s1 = match add_contextual_setup(
        &mut world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::Cylindrical,
        Some(SetupTag::CylindricalStock),
    ) {
        Ok(idx) => idx,
        Err(e) => panic!("add Cylindrical setup failed: {e}"),
    };
    assert_eq!(s1, 1);
    assert_eq!(world.active_setup_idx, 1);
    assert_eq!(world.cursor.active_setup_idx, Some(1));
    assert_eq!(world.cursor.active_op_idx, None);
    assert_eq!(
        world.cursor.setup_by_tag(SetupTag::CylindricalStock).ok(),
        Some(1)
    );

    // Cylindrical stock diameter must auto-size strictly larger than 2 * dome_radius.
    let cyl_stock = world
        .project_doc()
        .and_then(|p| p.setups.get(1))
        .map(|s| &s.stock);
    let dome_r = match features.outer_radius_mm {
        Some(r) => r,
        None => panic!("CircularDome missing outer_radius_mm"),
    };
    match cyl_stock {
        Some(StockConfig::FixedCylinder { diameter, .. }) => {
            assert!(
                diameter.value_mm > 2.0 * dome_r,
                "cylindrical stock diameter {:.2} must exceed 2*R={:.2}",
                diameter.value_mm,
                2.0 * dome_r
            );
        }
        other => panic!("expected FixedCylinder stock on Setup 1, got {other:?}"),
    }

    // Resetting contextual project clears all cursor slots, tags, and model files.
    world.reset_contextual_project();
    assert!(world.model_files.is_empty());
    assert!(world.primary_model_bytes.is_none());
    assert!(world.cursor.active_setup_idx.is_none());
    assert!(world.cursor.setup_tags.is_empty());
    assert!(world.cursor.op_tags.is_empty());
    assert_eq!(world.active_setup_idx, 0);
}

#[test]
fn contextual_fixtures_faults_and_sim_plan_application() {
    let mut world = test_world("ctx::fixtures_and_faults", 0);
    if let Err(e) = add_contextual_setup(
        &mut world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::DeepRectangularBox,
        None,
    ) {
        panic!("root 3-axis setup failed: {e}");
    }
    // Root 3-axis setup without prior model step must implicitly build a PrismaticBlock.
    assert!(world.cad_doc.is_some());
    assert!(world.cursor.model_features.is_some());
    assert_eq!(world.cursor.setup_by_tag(SetupTag::Primary).ok(), Some(0));

    // Attach clamp + spoilboard fixtures.
    let f0 = match add_fixture_to_active_setup(
        &mut world,
        ContextFixtureSpec::WorkholdingClampOverlappingCut,
    ) {
        Ok(i) => i,
        Err(e) => panic!("add clamp failed: {e}"),
    };
    let f1 = match add_fixture_to_active_setup(
        &mut world,
        ContextFixtureSpec::SpoilboardWithAllowedOvercut,
    ) {
        Ok(i) => i,
        Err(e) => panic!("add spoilboard failed: {e}"),
    };
    assert_eq!((f0, f1), (0, 1));
    assert_eq!(world.cursor.active_fixture_idx, Some(1));
    assert!(
        world
            .cursor
            .sim_plan
            .spoilboard_allowed_overcut_mm
            .is_some()
    );
    assert!(
        world
            .cursor
            .sim_plan
            .spoilboard_shallow_overcut_mm
            .is_some()
    );

    // Exercise all 4 fault specs on appended ops.
    for (fault_spec, expected_kind) in [
        (
            ContextFaultSpec::RapidBelowStockTop,
            SimFaultKind::RapidBelowStockTop,
        ),
        (
            ContextFaultSpec::OverTolerancePartGouge,
            SimFaultKind::OverTolerancePartGouge,
        ),
        (
            ContextFaultSpec::ShortStickoutDeepPocket,
            SimFaultKind::ShortStickoutHolderCollision,
        ),
        (
            ContextFaultSpec::ExceedingFluteDepth,
            SimFaultKind::ExceedingFluteDepth,
        ),
    ] {
        let coords = match append_contextual_operation(
            &mut world,
            OperationKind::Facing,
            "Fault Op",
            None,
            None,
        ) {
            Ok(c) => c,
            Err(e) => panic!("append op failed: {e}"),
        };
        if let Err(e) = apply_fault_to_active_op(&mut world, fault_spec) {
            panic!("apply fault {fault_spec:?} failed: {e}");
        }
        assert_eq!(world.cursor.op_by_tag(OpTag::FaultOp).ok(), Some(coords));
        let params = match world.cursor.op_params(coords) {
            Some(p) => p,
            None => panic!("missing op_params after fault"),
        };
        assert_eq!(params.fault_kind, Some(expected_kind));
        assert!(params.fault_depth_mm.is_some_and(|d| d > 0.0));
    }

    // Verify ContextSimPlan transfers cleanly onto DriverSimSetupRequest.
    world.cursor.sim_plan.gouge_tolerance_override_mm = Some(0.025);
    world.cursor.sim_plan.smooth_preview = true;
    world.cursor.sim_plan.surface_finish = true;
    world.cursor.sim_plan.initial_stock_from_part = true;
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::TriDexel);
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Fine);

    let Some(project) = world.project_doc() else {
        panic!("expected project");
    };
    let Some(cad_doc) = world.cad_doc.as_ref() else {
        panic!("expected cad_doc");
    };
    let mut req = DriverSimSetupRequest::new(
        project,
        0,
        cad_doc,
        1,
        &world.toolpath_cache,
        None,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);
    assert_eq!(req.tolerance_mm, Some(0.025));
    assert!((req.verify_config.gouge_tol_mm - 0.025).abs() < 1e-9);
    assert!(req.smooth_preview);
    assert!(req.surface_finish);
    assert!(req.initial_stock_from_part);
    assert_eq!(req.engine, Some(SimEngineKind::TriDexel));
    assert_eq!(req.resolution, Some(SimResolution::Fine));
}

// ── 2. ModelFeatures & ModelArchetype Determinism Across GenCtx Seeds ────────────────────────────

#[test]
fn model_archetypes_produce_deterministic_valid_geometry_and_model_features() {
    for &archetype in ModelArchetype::ALL {
        let token = archetype.as_kebab_str();
        assert!(
            is_valid_kebab_case(token),
            "ModelArchetype token `{token}` must be strict kebab-case"
        );
        assert_eq!(ModelArchetype::from_kebab_str(token), Some(archetype));

        for iter in 0..3 {
            let mut rng_a = GenCtx::for_scenario(token, DEFAULT_BASE_SEED, iter);
            let mut rng_b = GenCtx::for_scenario(token, DEFAULT_BASE_SEED, iter);
            let gen_a = match build_model_archetype(&mut rng_a, archetype) {
                Ok(g) => g,
                Err(e) => panic!("build {token} iter {iter} failed: {e}"),
            };
            let gen_b = match build_model_archetype(&mut rng_b, archetype) {
                Ok(g) => g,
                Err(e) => panic!("build {token} repeat iter {iter} failed: {e}"),
            };
            assert_eq!(gen_a.bytes, gen_b.bytes, "{token} must be deterministic");
            assert!(!gen_a.bytes.is_empty());

            let f = &gen_a.features;
            assert_eq!(f.archetype, Some(archetype));
            assert_eq!(f.format, archetype.format());
            assert!(f.size_mm.x > 0.0 && f.size_mm.y > 0.0 && f.size_mm.z > 0.0);
            assert!(
                (f.min_mm - gen_a.doc.aabb_mm.min).length() < 0.25,
                "{token}: features.min_mm {:?} vs doc.aabb_mm.min {:?}",
                f.min_mm,
                gen_a.doc.aabb_mm.min
            );
            assert!(
                (f.max_mm - gen_a.doc.aabb_mm.max).length() < 0.25,
                "{token}: features.max_mm {:?} vs doc.aabb_mm.max {:?}",
                f.max_mm,
                gen_a.doc.aabb_mm.max
            );

            match archetype {
                ModelArchetype::CircularDome => {
                    assert!(f.outer_radius_mm.is_some_and(|r| r >= 16.0));
                    assert!(f.base_height_mm.is_some_and(|h| h >= 5.0));
                }
                ModelArchetype::HollowRing => {
                    let ro = f.outer_radius_mm.unwrap_or(0.0);
                    let ri = f.inner_hole_radius_mm.unwrap_or(0.0);
                    assert!(ri > 0.0 && ri < ro);
                    assert_eq!(f.through_holes.len(), 1);
                }
                ModelArchetype::ConcaveWaisted => {
                    let y_end = f.y_end_mm.unwrap_or(0.0);
                    let bay = f.bay_depth_mm.unwrap_or(0.0);
                    assert!(bay > 0.0 && bay < y_end);
                }
                ModelArchetype::OverhangingWall => {
                    assert!(f.overhang_z_mm.is_some_and(|z| z > 0.0));
                    assert!(f.overhang_reach_mm.is_some_and(|r| r > 0.0));
                }
                ModelArchetype::LShapedRaisedBoss => {
                    let arm = f.l_arm_mm.unwrap_or(0.0);
                    let deck = f.deck_z_mm.unwrap_or(0.0);
                    let boss_top = f.boss_top_z_mm.unwrap_or(0.0);
                    assert!(arm > 0.0 && boss_top > deck);
                    assert!(f.boss_bounds_xy.is_some());
                }
                ModelArchetype::PocketedPlateWithIsland => {
                    assert_eq!(f.island_radius_mm, Some(8.0));
                    assert_eq!(f.pocket_floor_z_mm, Some(10.0));
                    assert!(f.island_center_xy.is_some());
                }
                ModelArchetype::PocketedPlate => {
                    assert!(f.pocket_floor_z_mm.is_some());
                    assert!(f.pocket_bounds_xy.is_some());
                }
                ModelArchetype::ThroughHolePlate => {
                    assert!(!f.through_holes.is_empty());
                }
                ModelArchetype::DeepBorePlate => {
                    assert!(f.bore_tool_d_mm.is_some());
                    assert!(!f.through_holes.is_empty());
                }
                ModelArchetype::ThreadedBorePlate => {
                    assert!(f.thread_spec_mm.is_some());
                    assert!(!f.through_holes.is_empty());
                }
                ModelArchetype::SteppedBossPlate => {
                    assert!(f.boss_top_z_mm.is_some());
                    assert!(f.boss_bounds_xy.is_some());
                }
                ModelArchetype::OverhangingRoof => {
                    assert!(f.overhang_roof_spec.is_some());
                }
                ModelArchetype::SteppedShelfWall => {
                    assert!(f.stepped_wall_spec.is_some());
                }
                ModelArchetype::OverhangingBridge => {
                    assert!(f.bridge_half_y_mm.is_some());
                }
                ModelArchetype::FilletedPocketPlate | ModelArchetype::DeepFilletedPocketPlate => {
                    assert!(f.fillet_radius_mm.is_some());
                    assert!(f.fillet_face_id.is_some());
                    assert!(f.pocket_depth_mm.is_some());
                }
                ModelArchetype::LobedRotaryShaft => {
                    assert!(f.outer_radius_mm.is_some());
                }
                ModelArchetype::EccentricVoidShaft => {
                    assert!(f.eccentric_pin_y_mm.is_some());
                }
                ModelArchetype::UChannelBracket => {
                    assert!(f.u_channel_spec.is_some());
                    assert!(f.pocket_floor_z_mm.is_some());
                }
                ModelArchetype::StubbedRotaryFlatBar => {
                    assert!(f.rotary_stub_bar_spec.is_some());
                }
                ModelArchetype::SteppedSlopedDome => {
                    assert!(f.stepped_dome_spec.is_some());
                    assert!(f.outer_radius_mm.is_some());
                    assert!(f.deck_z_mm.is_some());
                }
                ModelArchetype::ClosedCavityMold => {
                    assert!(f.closed_cavity_spec.is_some());
                    assert!(f.pocket_floor_z_mm.is_some());
                    assert!(f.pocket_depth_mm.is_some());
                }
                ModelArchetype::DualBossPlate => {
                    assert!(f.dual_boss_spec.is_some());
                    assert!(f.deck_z_mm.is_some());
                    assert!(f.boss_top_z_mm.is_some());
                }
                ModelArchetype::MachinedPlate
                | ModelArchetype::PrismaticBlock
                | ModelArchetype::CurvedDome
                | ModelArchetype::BossedCurvedPlate
                | ModelArchetype::OverhangingTFlange
                | ModelArchetype::TallOverhangingTFlange
                | ModelArchetype::PrismaticBracket
                | ModelArchetype::OverhangFlange
                | ModelArchetype::SlopedOverhangingWall
                | ModelArchetype::RotaryShaft
                | ModelArchetype::HelicalFluteShaft
                | ModelArchetype::RotarySquareBar
                | ModelArchetype::BoxCrankshaft
                | ModelArchetype::EccentricCrankshaft
                | ModelArchetype::CylindricalBoss => {}
                ModelArchetype::TorusConeFilletHousing => {
                    assert!(f.outer_radius_mm.is_some());
                    assert!(f.base_height_mm.is_some());
                    assert!(f.fillet_radius_mm.is_some());
                }
            }
        }
    }
}

// ── 3. Multi-Model CliDriver Materialization ─────────────────────────────────────────────────────

#[test]
fn cli_driver_materializes_single_and_multi_model_workspaces_skipping_builtins() {
    let mut world = test_world("ctx::multi_model_cli", 0);
    let primary_features = match attach_model_archetype(&mut world, ModelArchetype::CircularDome) {
        Ok(f) => f,
        Err(e) => panic!("attach primary model failed: {e}"),
    };
    let fixture_bytes = box_stl_bytes(0.0, 0.0, 0.0, 20.0, 12.0, 8.0);
    if let Err(e) = attach_secondary_model_bytes(
        &mut world,
        "fix_clamp_mesh",
        "fixtures/clamp_mesh.stl",
        fixture_bytes.clone(),
        true,
    ) {
        panic!("attach secondary fixture model failed: {e}");
    }
    // Also register a builtin:// entry to confirm CliDriver never attempts to create a `builtin:` path on disk.
    world.model_files.insert(
        "builtin://samples/demo.step".to_string(),
        b"ignored".to_vec(),
    );

    let Some(project) = world.project_doc() else {
        panic!("expected project");
    };
    let primary_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut cli = CliDriver::new();

    // 1. Multi-model workspace materializes both primary and nested fixture STL + job.chip.toml.
    let (multi_dir, proj_path) = match cli.write_project_and_models(
        "bdd_unit_multi_model",
        project,
        primary_ref,
        Some(&world.model_files),
    ) {
        Ok(v) => v,
        Err(e) => panic!("write_project_and_models failed: {e}"),
    };
    assert!(proj_path.is_file());
    let materialized_primary = match fs::read(multi_dir.join(&primary_features.file_name)) {
        Ok(b) => b,
        Err(e) => panic!("primary model missing on disk: {e}"),
    };
    let materialized_fixture = match fs::read(multi_dir.join("fixtures/clamp_mesh.stl")) {
        Ok(b) => b,
        Err(e) => panic!("secondary fixture model missing on disk: {e}"),
    };
    assert_eq!(
        primary_ref.map(|(_, b)| b),
        Some(materialized_primary.as_slice())
    );
    assert_eq!(materialized_fixture, fixture_bytes);
    assert!(!multi_dir.join("builtin://samples/demo.step").exists());

    // 2. Legacy single-model call remains 100% backward compatible.
    let (single_dir, single_proj) =
        match cli.write_project_and_optional_model("bdd_unit_single_model", project, primary_ref) {
            Ok(v) => v,
            Err(e) => panic!("write_project_and_optional_model failed: {e}"),
        };
    assert!(single_proj.is_file());
    assert!(single_dir.join(&primary_features.file_name).is_file());
    assert!(!single_dir.join("fixtures/clamp_mesh.stl").exists());

    // 3. require_project_model_bytes honors extra_model_files even when primary_model is None.
    let mut extra_only = BTreeMap::new();
    extra_only.insert("fixtures/clamp_mesh.stl".to_string(), fixture_bytes);
    let mut disk_proj = ProjectDocument::new("Disk Models");
    disk_proj
        .models
        .push(ModelEntry::new("m1", "fixtures/clamp_mesh.stl", "deadbeef"));
    assert!(
        crate::driver::cli::require_project_model_bytes(
            &disk_proj,
            None,
            Some(&extra_only),
            "test_multi",
        )
        .is_ok()
    );
    assert!(
        crate::driver::cli::require_project_model_bytes(&disk_proj, None, None, "test_missing")
            .is_err()
    );
}

// ── 4. Strict Global kebab-case Validation ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GoodKebabEnum {
    ThreeAxis,
    CircularDome,
}

impl StepParam for GoodKebabEnum {
    const TYPE_NAME: &'static str = "GoodKebabEnum";
    const VARIANTS: &'static [&'static str] = &["3-axis", "circular-dome"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3-axis" => Some(Self::ThreeAxis),
            "circular-dome" => Some(Self::CircularDome),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadSpacedEnum {
    HasSpace,
}

impl StepParam for BadSpacedEnum {
    const TYPE_NAME: &'static str = "BadSpacedEnum";
    const VARIANTS: &'static [&'static str] = &["circular dome"];

    fn parse(token: &str) -> Option<Self> {
        (token == "circular dome").then_some(Self::HasSpace)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadUppercaseEnum {
    Volumetric3D,
}

impl StepParam for BadUppercaseEnum {
    const TYPE_NAME: &'static str = "BadUppercaseEnum";
    const VARIANTS: &'static [&'static str] = &["volumetric-3D"];

    fn parse(token: &str) -> Option<Self> {
        (token == "volumetric-3D").then_some(Self::Volumetric3D)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadUnderscoreEnum {
    WithUnderscore,
}

impl StepParam for BadUnderscoreEnum {
    const TYPE_NAME: &'static str = "BadUnderscoreEnum";
    const VARIANTS: &'static [&'static str] = &["circular_dome"];

    fn parse(token: &str) -> Option<Self> {
        (token == "circular_dome").then_some(Self::WithUnderscore)
    }
}

#[test]
fn is_valid_kebab_case_accepts_and_rejects_expected_tokens() {
    for valid in [
        "a",
        "0",
        "3-axis",
        "pure-2d",
        "circular-dome",
        "l-shaped-raised-boss",
        "pocketed-plate-with-island",
        "step-1-ok",
    ] {
        assert!(
            is_valid_kebab_case(valid),
            "expected `{valid}` to be valid kebab-case"
        );
    }

    for invalid in [
        "",
        " ",
        "CircularDome",
        "circular dome",
        "circular_dome",
        "-leading",
        "trailing-",
        "double--hyphen",
        "volumetric 3D",
        "dot.token",
        "slash/token",
        "percent%",
    ] {
        assert!(
            !is_valid_kebab_case(invalid),
            "expected `{invalid}` to be rejected as non-kebab-case"
        );
    }
}

#[test]
fn global_kebab_validation_rejects_any_non_kebab_step_param_variant() {
    // 1. Valid kebab enum passes validate_param_type_spec and register_param.
    assert!(validate_param_type_spec::<GoodKebabEnum>().is_ok());

    let mut reg_ok = StepRegistry::new();
    reg_ok.register_param::<GoodKebabEnum>();
    assert!(reg_ok.validate_templates().is_ok());

    // 2. Spaced, uppercase, and underscored StepParam variants are rejected globally.
    assert!(matches!(
        validate_param_type_spec::<BadSpacedEnum>(),
        Err(StepTemplateError::InvalidKebabCaseVariant { .. })
    ));
    assert!(matches!(
        validate_param_type_spec::<BadUppercaseEnum>(),
        Err(StepTemplateError::InvalidKebabCaseVariant { .. })
    ));
    assert!(matches!(
        validate_param_type_spec::<BadUnderscoreEnum>(),
        Err(StepTemplateError::InvalidKebabCaseVariant { .. })
    ));

    let mut reg_bad = StepRegistry::new();
    reg_bad.register_param::<BadSpacedEnum>();
    reg_bad.register_param::<BadUppercaseEnum>();
    reg_bad.register_param::<BadUnderscoreEnum>();
    let Err(errs) = reg_bad.validate_templates() else {
        panic!("expected InvalidKebabCaseVariant errors from validate_templates()");
    };
    assert_eq!(errs.len(), 3, "expected 3 kebab violations, got: {errs:?}");
    assert!(errs.iter().any(|e| e.contains("circular dome")));
    assert!(errs.iter().any(|e| e.contains("volumetric-3D")));
    assert!(errs.iter().any(|e| e.contains("circular_dome")));
}

// ── 5. Adjacent-Op Contrast Meta-Audit ───────────────────────────────────────────────────────────

fn dummy_scenario(name: &'static str, steps: &'static [StepSpec]) -> ScenarioSpec {
    ScenarioSpec {
        id: name,
        file_path: "behavior/cam/demo_contextual.feature",
        scenario_line: 1,
        feature_name: "Demo Contextual",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: name,
        outline_name: None,
        example_row: None,
        steps,
    }
}

#[test]
fn adjacent_contextual_op_audit_detects_bare_duplicates_and_accepts_contrasted_pairs() {
    assert!(is_operation_adding_step_text("a 3d-adaptive operation"));
    assert!(is_operation_adding_step_text(
        "an adaptive-3d operation with a flat-endmill cutter"
    ));
    assert!(!is_operation_adding_step_text("a full-part boundary"));
    assert!(!is_operation_adding_step_text(
        "a setup with 3D Adaptive roughing operations"
    ));

    // Negative case 1: two bare consecutive identical operation steps -> rejected.
    const BAD_DUP_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "a machined-plate 3D model",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3-axis setup with rectangular-box stock",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-edge-deburring operation",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a  3d-edge-deburring   operation",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a selected-region boundary with half-part-region",
        },
    ];
    let bad = [dummy_scenario("Bare duplicate op", BAD_DUP_STEPS)];
    let Err(violations) = audit_no_ambiguous_adjacent_contextual_ops(&bad) else {
        panic!("expected adjacent duplicate operation step to be flagged");
    };
    assert_eq!(violations.len(), 1);
    assert!(violations[0].contains("Bare duplicate op"));
    assert!(violations[0].contains("a 3d-edge-deburring operation"));

    // Positive case 1: identical op steps separated by an explicit contrasting modifier -> accepted.
    const GOOD_CONTRASTED_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "a machined-plate 3D model",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3-axis setup with rectangular-box stock",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-edge-deburring operation",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a full-part boundary",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-edge-deburring operation",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a selected-region boundary with half-part-region",
        },
    ];

    // Positive case 2: distinct adjacent operations -> accepted.
    const GOOD_DISTINCT_OPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "a circular-dome 3D model",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-parallel operation",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-scallop operation",
        },
    ];

    // Positive case 3: identical op steps separated by a When step -> accepted.
    const GOOD_SPLIT_BY_WHEN: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-adaptive operation",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I generate toolpaths for the setup",
        },
        StepSpec {
            kind: StepKind::Given,
            text: "a 3d-adaptive operation",
        },
    ];

    let good = [
        dummy_scenario("Explicitly contrasted ops", GOOD_CONTRASTED_STEPS),
        dummy_scenario("Distinct consecutive ops", GOOD_DISTINCT_OPS),
        dummy_scenario("Split by When", GOOD_SPLIT_BY_WHEN),
    ];
    assert!(audit_no_ambiguous_adjacent_contextual_ops(&good).is_ok());
}

// ── 6. Pilot Contextual Step Registry, Kebab-Case Enforcement, & Cursor-Driven Then Guards ───────

#[test]
fn pilot_contextual_params_enforce_kebab_case_and_resolve_with_implicit_init() {
    let reg = crate::build_default_registry();
    assert!(
        reg.validate_templates().is_ok(),
        "default StepRegistry must pass strict global kebab-case template validation"
    );
    // Every single registered StepParam across the entire default registry must be strict kebab-case.
    assert!(!reg.param_types().is_empty());
    for (type_name, spec) in reg.param_types() {
        for &variant in spec.variants {
            assert!(
                is_valid_kebab_case(variant),
                "StepParam variant `{type_name}::\"{variant}\"` must be strict kebab-case"
            );
        }
    }
    let contextual_types = [
        "ModelArchetype",
        "SetupKind",
        "StockPreset",
        "CutterClass",
        "CamOpKind",
        "BoundaryMode",
        "BoundaryContainmentModifier",
        "BoundaryRegionModifier",
        "Adaptive3DRoughingModifier",
        "WaterlinePassModifier",
        "FinishingPassModifier",
        "PocketBoundaryModifier",
        "PocketStrategyModifier",
        "PocketFinishAndRestModifier",
        "ContourAndAllowanceModifier",
        "VCarveAndSetupRegionModifier",
        "DrillingThreadingModifier",
        "UndercutDeburrModifier",
        "GrooveAndDovetailModifier",
        "RotaryIndexedModifier",
        "RotaryWrappedModifier",
        "FixturePreset",
        "KeepoutPreset",
        "MachineClass",
        "SimFaultMode",
    ];
    for type_name in contextual_types {
        assert!(
            reg.param_types().contains_key(type_name),
            "missing contextual StepParam `{type_name}` in default registry"
        );
    }

    // Verify implicit project initialization via root contextual steps (3D model, 3-axis setup, pure-2d setup).
    let mut world_3d = test_world("ctx::pilot_implicit_3d", 0);
    for text in [
        "a circular-dome 3D model",
        "a 3-axis setup with cylindrical stock",
        "a 3d-adaptive operation with tool-outside stock-box boundary",
    ] {
        let resolved = match reg.resolve(StepKind::Given, text) {
            Ok(r) => r,
            Err(e) => panic!("failed to resolve contextual Given `{text}`: {e}"),
        };
        if let Err(e) = resolved.invoke(&mut world_3d) {
            panic!("failed to invoke contextual Given `{text}`: {e}");
        }
    }
    assert!(world_3d.project_doc().is_some());
    assert!(world_3d.cad_doc.is_some());
    assert_eq!(
        world_3d
            .cursor
            .setup_by_tag(SetupTag::CylindricalStock)
            .ok(),
        Some(0)
    );
    assert_eq!(
        world_3d.cursor.op_by_tag(OpTag::ToolOutside).ok(),
        Some((0, 0))
    );
    assert!(
        world_3d
            .cursor
            .op_params_by_tag(OpTag::ToolOutside)
            .ok()
            .and_then(|p| p.cyl_stock_radius_mm)
            .is_some_and(|r| r > 16.0)
    );

    let mut world_2d = test_world("ctx::pilot_implicit_2d", 0);
    for text in [
        "a pure-2d setup with rectangular-box stock",
        "a 2d-pocket operation",
        "the operation uses closed-outer-boundary",
        "a 2d-adaptive operation",
        "the operation uses open-outer-boundary",
    ] {
        let resolved = match reg.resolve(StepKind::Given, text) {
            Ok(r) => r,
            Err(e) => panic!("failed to resolve pure-2d Given `{text}`: {e}"),
        };
        if let Err(e) = resolved.invoke(&mut world_2d) {
            panic!("failed to invoke pure-2d Given `{text}`: {e}");
        }
    }
    assert_eq!(
        world_2d.cursor.op_by_tag(OpTag::ClosedPocket).ok(),
        Some((0, 0))
    );
    assert_eq!(
        world_2d.cursor.op_by_tag(OpTag::OpenPocketAdaptive).ok(),
        Some((0, 1))
    );

    // Negative cursor guard (reusable step library): migrated Then steps fail cleanly with MissingState on an empty world.
    let mut empty_world = test_world("ctx::pilot_missing_state", 0);
    for then_text in [
        "the model silhouette matches the circular part outline without corner air-cuts",
        "3D Adaptive roughing honors the tool-inside stock-box containment margin",
        "3D Adaptive roughing stays within the circular cylindrical raw stock footprint",
        "the model bounding-box boundary applies signed per-side offsets",
        "the model bounding-box boundary preserves sharp corners",
        "3D undercut passes stay strictly within the tool-inside containment boundary",
        "the restricted 3D edge deburring toolpath chamfers only sharp edges inside the selected boundary",
        "the closed 2D pocket stays strictly inside the pocket boundary",
        "the clipped 2D contour cutting pass trims to the raw stock footprint without overtravel",
    ] {
        let resolved = match reg.resolve(StepKind::Then, then_text) {
            Ok(r) => r,
            Err(e) => panic!("failed to resolve Then `{then_text}`: {e}"),
        };
        assert!(
            matches!(
                resolved.invoke(&mut empty_world),
                Err(StepError::MissingState(_))
            ),
            "Then `{then_text}` must return MissingState on an uninitialized WorldCursor"
        );
    }

    // Verify p40-m3 retired shadow-state Then steps (`holding_tabs`, `finishing_3d`, `vcarve`)
    // also return clean MissingState when WorldCursor / ContextSimPlan are uninitialized.
    for then_text in [
        "the maximum simulated gouge depth into the target surface does not exceed the configured gouge tolerance",
        "uncut bridge material remains at every generated tab location connecting the part to the surrounding stock",
        "the toolpath ramps over every generated tab location on every pass below the generated tab top height",
        "the toolpath ramps upward into each acute corner matching the generated V-bit angle",
    ] {
        let resolved = match reg.resolve(StepKind::Then, then_text) {
            Ok(r) => r,
            Err(e) => panic!("failed to resolve p40-m3 Then `{then_text}`: {e}"),
        };
        assert!(
            matches!(
                resolved.invoke(&mut empty_world),
                Err(StepError::MissingState(_))
            ),
            "Then `{then_text}` must return MissingState without WorldCursor / ContextSimPlan"
        );
    }

    // Verify rotary contextual composition + declarative ContextSimPlan surface_finish.
    let mut world_rot = test_world("ctx::p40_m3_rotary_and_sim_plan", 0);
    for text in [
        "a lobed-rotary-shaft 3D model",
        "a 4-axis-rotary setup with cylindrical stock",
        "a rotary-chuck-keepout fixture",
        "a rotary-2-linear operation with a ball-nose cutter",
        "the operation uses explicit-axial-sector-toward-chuck",
    ] {
        let resolved = match reg.resolve(StepKind::Given, text) {
            Ok(r) => r,
            Err(e) => panic!("failed to resolve rotary Given `{text}`: {e}"),
        };
        if let Err(e) = resolved.invoke(&mut world_rot) {
            panic!("failed to invoke rotary Given `{text}`: {e}");
        }
    }
    let rotary_chuck_len = world_rot
        .project_doc()
        .and_then(|p| p.setups.first())
        .map_or(0.0, |s| s.rotary.chuck_length.value_mm);
    assert!(
        rotary_chuck_len >= 14.0,
        "rotary-chuck-keepout fixture must configure positive chuck length, got {rotary_chuck_len}"
    );
    assert!(world_rot.cam_3d.rotary_bounds.is_some());

    // Verify `When I enable surface cutting-speed and finish analysis for stock simulation` writes
    // directly into `world.cursor.sim_plan.surface_finish`.
    let sf_step = match reg.resolve(
        StepKind::When,
        "I enable surface cutting-speed and finish analysis for stock simulation",
    ) {
        Ok(r) => r,
        Err(e) => panic!("failed to resolve surface finish When step: {e}"),
    };
    if let Err(e) = sf_step.invoke(&mut world_rot) {
        panic!("surface finish When step failed: {e}");
    }
    assert!(world_rot.cursor.sim_plan.surface_finish);

    // Verify overhanging-roof-tslot-undercut populates undercut geometry state cleanly.
    let mut world_tslot = test_world("ctx::p40_m3_tslot_undercut", 0);
    for text in [
        "a pure-2d setup with deep-rectangular-box stock",
        "a slot-undercut operation with a slot-mill cutter",
        "the operation uses overhanging-roof-tslot-undercut",
    ] {
        let resolved = match reg.resolve(StepKind::Given, text) {
            Ok(r) => r,
            Err(e) => panic!("failed to resolve tslot Given `{text}`: {e}"),
        };
        if let Err(e) = resolved.invoke(&mut world_tslot) {
            panic!("failed to invoke tslot Given `{text}`: {e}");
        }
    }
    assert!(
        world_tslot.simulation.undercut_slot_width_mm
            > world_tslot.simulation.undercut_throat_width_mm
    );
}
