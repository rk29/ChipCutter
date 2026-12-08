//! Contextual `Given` helpers for `setups/` and `post/` scenarios:
//! machine class targeting, keep-out presets, specialized workholding/carryover stock presets,
//! and setup/post operation pass modifiers.

use chip_cad::{MeshImportOptions, SurfaceKind, load_mesh_cad_document};
use chip_cam::{
    AdaptiveClearingParams, AvoidRegionConfig, BoxAnchor27, DrillCycleKind, FacingParams,
    FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryMode, OperationRotaryMode,
    PocketStrategyKind, Rotary4AxisPattern, RotaryAxisKind, RotaryDirection, RotaryDriveMode,
    RotaryPatternMode, SegmentMotion3D, Setup, SharedAvoidRegion, StockAxis, StockConfig,
    StrategyParams, ToolContainmentMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_cl::ClEvent;
use chip_machines::{MachineToolChangeKind, builtin_machine_definitions};
use chip_math::{Aabb2, DVec2, DVec3, ParamLength};
use chip_post::{ToolChangeMode, builtin_post_profiles, clone_post_profile, resolve_post_profile};
use chip_project::{ToolpathCache, generate_project_blocking};
use chip_sim::{SimEngineKind, SimResolution};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::{box_stl_bytes, rect_ccw_polyline},
        project::{build_plate_project_and_doc_named, relative_box_stock_with_sheet},
        tools::find_smallest_flat_endmill_with_preset,
        world_context::{
            ContextFixtureSpec, ContextKeepoutSpec, ContextMachineClass, ContextSetupKind,
            ContextStockPreset, active_op_mut, active_setup_mut, add_contextual_setup,
        },
    },
    context::{ModelArchetype, SetupTag},
    registry::StepError,
    steps::{
        common::{make_rect_sketch, sketch_layer_all},
        keepout_reach::{IndexedFixtureAvoidState, RapidAvoidState, RotaryAxialKeepoutState},
        params::{OpPassModifier, SetupKind, StockPreset},
    },
    world::BddWorld,
};

// ── 1. Specialized Setup / Stock Presets ─────────────────────────────────────────────────────────

/// Handles `setups/` and `post/` domain stock presets on top of [`add_contextual_setup`].
/// Returns `Ok(true)` if `stock` was handled here, or `Ok(false)` to fall through to default
/// contextual setup construction.
pub(super) fn try_apply_special_setup_preset(
    world: &mut BddWorld,
    kind: SetupKind,
    stock: StockPreset,
) -> Result<bool, StepError> {
    match stock {
        StockPreset::TwoSidedAllowanceBox => {
            let idx = add_contextual_setup(
                world,
                kind.to_context(),
                ContextStockPreset::TwoSidedAllowanceBox,
                Some(SetupTag::Op1Top),
            )?;
            if let Some(setup) = world.project.as_mut().and_then(|p| p.setups.get_mut(idx)) {
                setup.name = "Setup 1 — Top Side".to_string();
            }
            Ok(true)
        }
        StockPreset::Flipped180CarryoverBox => {
            let idx = add_contextual_setup(
                world,
                kind.to_context(),
                ContextStockPreset::Flipped180CarryoverBox,
                Some(SetupTag::Op2Flipped),
            )?;
            if let Some(setup) = world.project.as_mut().and_then(|p| p.setups.get_mut(idx)) {
                setup.name = "Setup 2 — Flipped 180°".to_string();
            }
            Ok(true)
        }
        StockPreset::CarryoverBox => {
            crate::steps::orientation_workholding::setup_two_setup_shared_model_carryover(world)?;
            world.cursor.active_setup_idx = Some(0);
            world.cursor.tag_setup(SetupTag::Primary, 0);
            world.cursor.tag_setup(SetupTag::Secondary, 1);
            Ok(true)
        }
        StockPreset::ArbitraryOrientationBox => {
            crate::steps::orientation_workholding::setup_ready_for_oriented_stock(world)?;
            world.cursor.active_setup_idx = Some(0);
            world.cursor.tag_setup(SetupTag::Primary, 0);
            Ok(true)
        }
        StockPreset::FixturePlateBox => {
            crate::steps::fixture_plate::setup_fixture_plate_workholding(world)?;
            world.cursor.active_setup_idx = Some(0);
            world.cursor.tag_setup(SetupTag::Primary, 0);
            Ok(true)
        }
        StockPreset::FixturePlateFlipBox => {
            crate::steps::orientation_workholding::setup_part_for_metric_plate_flip(world)?;
            world.cursor.active_setup_idx = Some(0);
            world.cursor.tag_setup(SetupTag::Primary, 0);
            Ok(true)
        }
        StockPreset::OversizedForMachineTravel => {
            setup_oversized_stock_for_target_machine(world)?;
            Ok(true)
        }
        StockPreset::CylindricalBarX => {
            setup_vblock_cylindrical_bar(world)?;
            Ok(true)
        }
        StockPreset::ViseCapacityBox => {
            setup_vise_capacity_box(world)?;
            Ok(true)
        }
        StockPreset::OversizedViseBox => {
            setup_oversized_vise_box(world)?;
            Ok(true)
        }
        StockPreset::ThroughCutBox => {
            setup_through_cut_box(world)?;
            Ok(true)
        }
        StockPreset::RiserBlockBox => {
            setup_riser_block_box(world)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn setup_oversized_stock_for_target_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = world
        .post_state
        .travel_target_machine
        .clone()
        .ok_or_else(|| {
            StepError::MissingState(
                "travel_target_machine (add `a target machine of class compact-travel-limit` first)"
                    .to_string(),
            )
        })?;
    let axis = world.rng.usize_range("travel_exceed_axis", 0, 2);
    let excess_mm = world.rng.f64_step("travel_excess_mm", 20.0, 60.0, 10.0);

    let mut stock_x = (machine.travel_mm.x_mm * 0.5).clamp(40.0, 120.0);
    let mut stock_y = (machine.travel_mm.y_mm * 0.5).clamp(40.0, 120.0);
    let mut stock_z = (machine.travel_mm.z_mm * 0.4).clamp(12.0, 40.0);
    match axis {
        0 => stock_x = machine.travel_mm.x_mm + excess_mm,
        1 => stock_y = machine.travel_mm.y_mm + excess_mm,
        _ => stock_z = machine.travel_mm.z_mm + excess_mm,
    }

    let setup_idx = add_contextual_setup(
        world,
        ContextSetupKind::Pure2D,
        ContextStockPreset::RectangularBox,
        Some(SetupTag::Primary),
    )?;
    if let Some(proj) = world.project.as_mut() {
        proj.machine_id = Some(machine.id.clone());
        if let Some(setup) = proj.setups.get_mut(setup_idx) {
            setup.name = "Setup 1 — Oversized".to_string();
            setup.stock = crate::steps::common::fixed_box_stock(stock_x, stock_y, stock_z);
        }
    }
    world.cam_2d.expected_validation_warning =
        Some(crate::steps::post::then_verify_travel_limit_warning);
    Ok(())
}

fn setup_vblock_cylindrical_bar(world: &mut BddWorld) -> Result<(), StepError> {
    let dia = world.rng.f64_step("vblock_cyl_dia_mm", 24.0, 32.0, 2.0);
    let len = world.rng.f64_step("vblock_cyl_len_mm", 92.0, 112.0, 4.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "V-Block Round Bar Project",
        "vblock_bar.step",
        16.0,
        10.0,
        10.0,
    )?;
    let setup = &mut project.setups[0];
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(dia),
        length: ParamLength::from_mm(len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("vblock_bar.step", step_bytes);
    world.set_active_setup(0);
    world.cursor.tag_setup(SetupTag::Primary, 0);
    world.setups_state.expanded_workholding.cyl_diameter_mm = dia;
    world.setups_state.expanded_workholding.cyl_length_mm = len;
    Ok(())
}

fn setup_vise_capacity_box(world: &mut BddWorld) -> Result<(), StepError> {
    let sx = world.rng.f64_step("lpv_ok_stock_x_mm", 64.0, 92.0, 4.0);
    let sy = world.rng.f64_step("lpv_ok_stock_y_mm", 44.0, 88.0, 4.0);
    let sz = world.rng.f64_step("lpv_ok_stock_z_mm", 16.0, 24.0, 2.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "Low-Profile Vise Capacity Project",
        "lpv_part.step",
        sx - 6.0,
        sy - 6.0,
        sz - 2.0,
    )?;
    let setup = &mut project.setups[0];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(sx),
        depth_y: ParamLength::from_mm(sy),
        height_z: ParamLength::from_mm(sz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("lpv_part.step", step_bytes);
    world.set_active_setup(0);
    world.cursor.tag_setup(SetupTag::Primary, 0);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn setup_oversized_vise_box(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error =
        Some(crate::steps::setups::then_validation_reports_jaw_opening_error);
    let sx = world.rng.f64_step("lpv_over_stock_x_mm", 70.0, 96.0, 4.0);
    let sy = world.rng.f64_step("lpv_over_stock_y_mm", 136.0, 168.0, 4.0);
    let sz = world.rng.f64_step("lpv_over_stock_z_mm", 16.0, 24.0, 2.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "Low-Profile Vise Oversize Project",
        "lpv_oversize.step",
        sx - 6.0,
        sy - 6.0,
        sz - 2.0,
    )?;
    let setup = &mut project.setups[0];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(sx),
        depth_y: ParamLength::from_mm(sy),
        height_z: ParamLength::from_mm(sz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("lpv_oversize.step", step_bytes);
    world.set_active_setup(0);
    world.cursor.tag_setup(SetupTag::Primary, 0);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn setup_through_cut_box(world: &mut BddWorld) -> Result<(), StepError> {
    let sx = world.rng.f64_step("par_stock_x_mm", 84.0, 108.0, 4.0);
    let sy = world.rng.f64_step("par_stock_y_mm", 52.0, 68.0, 4.0);
    let sz = world.rng.f64_step("par_stock_z_mm", 12.0, 16.0, 2.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "Parallels Through-Cut Project",
        "parallels_part.step",
        sx - 6.0,
        sy - 6.0,
        sz - 1.0,
    )?;
    let setup = &mut project.setups[0];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(sx),
        depth_y: ParamLength::from_mm(sy),
        height_z: ParamLength::from_mm(sz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("parallels_part.step", step_bytes);
    world.set_active_setup(0);
    world.cursor.tag_setup(SetupTag::Primary, 0);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn setup_riser_block_box(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_reload_check =
        Some(crate::steps::setups::then_reloaded_project_preserves_block123);
    let sx = world.rng.f64_step("b123_stock_x_mm", 84.0, 112.0, 4.0);
    let sy = world.rng.f64_step("b123_stock_y_mm", 76.0, 100.0, 4.0);
    let sz = world.rng.f64_step("b123_stock_z_mm", 16.0, 24.0, 2.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "1-2-3 Setup Blocks Project",
        "block123_part.step",
        sx - 6.0,
        sy - 6.0,
        sz - 2.0,
    )?;
    let setup = &mut project.setups[0];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(sx),
        depth_y: ParamLength::from_mm(sy),
        height_z: ParamLength::from_mm(sz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("block123_part.step", step_bytes);
    world.set_active_setup(0);
    world.cursor.tag_setup(SetupTag::Primary, 0);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

// ── 2. Machine Class Targeting ───────────────────────────────────────────────────────────────────

/// Applies a [`ContextMachineClass`] target machine / post profile onto the active contextual
/// project and setup.
pub(super) fn apply_machine_class(
    world: &mut BddWorld,
    class: ContextMachineClass,
) -> Result<(), StepError> {
    match class {
        ContextMachineClass::AtcCapable => {
            let atc_machines: Vec<_> = builtin_machine_definitions()
                .into_iter()
                .filter(|m| m.tool_change == MachineToolChangeKind::AutomaticAtc)
                .collect();
            let machine = world
                .rng
                .pick("atc_machine_id", &atc_machines)
                .cloned()
                .ok_or_else(|| {
                    StepError::Execution("no built-in AutomaticAtc machine profile found".into())
                })?;
            let post_profile =
                resolve_post_profile(&machine.default_post_profile, None).map_err(|e| {
                    StepError::Execution(format!(
                        "failed to resolve ATC post profile '{}': {e}",
                        machine.default_post_profile
                    ))
                })?;
            if post_profile.tool_change_mode != ToolChangeMode::M6 {
                return Err(StepError::Execution(format!(
                    "machine '{}' default post profile '{}' is not ToolChangeMode::M6 ({:?})",
                    machine.id, post_profile.id, post_profile.tool_change_mode
                )));
            }
            let part_z = world
                .cursor
                .model_features
                .as_ref()
                .map_or(14.0, |f| f.size_mm.z);
            let setup_idx = world.active_setup_idx;
            let project = world.ensure_contextual_project();
            project.project_name = "ATC Multi-Tool Project".to_string();
            project.machine_id = Some(machine.id.clone());
            if let Some(setup) = project.setups.get_mut(setup_idx) {
                setup.name = "Setup 1 — ATC Multi-Tool".to_string();
                setup.post_profile = post_profile.id.clone();
                setup.stock = relative_box_stock_with_sheet(2.0, 1.5, 0.0, part_z + 1.5);
            }
            world.cursor.target_machine_id = Some(machine.id);
            world.cursor.target_post_profile_id = Some(post_profile.id);
            Ok(())
        }
        ContextMachineClass::SplitByTool => {
            let split_profiles: Vec<_> = builtin_post_profiles()
                .into_iter()
                .filter(|p| {
                    p.tool_change_mode == ToolChangeMode::SplitFilesByTool && !p.rotary.enabled
                })
                .collect();
            let profile = world
                .rng
                .pick("split_post_profile_id", &split_profiles)
                .cloned()
                .ok_or_else(|| {
                    StepError::Execution("no built-in SplitFilesByTool post profile found".into())
                })?;
            let suffix = world.rng.u32_range("split_job_suffix", 100, 999);
            let part_z = world
                .cursor
                .model_features
                .as_ref()
                .map_or(14.0, |f| f.size_mm.z);
            let setup_idx = world.active_setup_idx;
            let project = world.ensure_contextual_project();
            project.project_name = format!("Split Tool Job {suffix}");
            if let Some(setup) = project.setups.get_mut(setup_idx) {
                setup.name = format!("Setup 1 Split {suffix}");
                setup.post_profile = profile.id.clone();
                setup.stock = relative_box_stock_with_sheet(2.0, 1.5, 0.0, part_z + 1.5);
            }
            world.cursor.target_post_profile_id = Some(profile.id);
            Ok(())
        }
        ContextMachineClass::FourAxisRotary => {
            crate::steps::orientation_workholding::setup_rotary_module_fixture_project(world)?;
            world.cursor.active_setup_idx = Some(0);
            world.cursor.tag_setup(SetupTag::Primary, 0);
            Ok(())
        }
        ContextMachineClass::CompactTravelLimit => {
            let builtins = builtin_machine_definitions();
            let machine = world
                .rng
                .pick("travel_machine_id", &builtins)
                .cloned()
                .ok_or_else(|| StepError::Execution("no built-in machines available".into()))?;
            world.cursor.target_machine_id = Some(machine.id.clone());
            world.post_state.travel_target_machine = Some(machine);
            Ok(())
        }
    }
}

// ── 3. Extended Fixture & Keep-Out Presets ───────────────────────────────────────────────────────

/// Handles extended [`ContextFixtureSpec`] presets (`BridgeToeClampAcrossRapids`,
/// `TopSideIndexedClamp`). Returns `Ok(true)` if handled here.
pub(super) fn try_apply_extended_fixture(
    world: &mut BddWorld,
    spec: ContextFixtureSpec,
) -> Result<bool, StepError> {
    match spec {
        ContextFixtureSpec::BridgeToeClampAcrossRapids => {
            attach_bridge_toe_clamp_across_rapids(world)?;
            Ok(true)
        }
        ContextFixtureSpec::TopSideIndexedClamp => {
            attach_top_side_indexed_clamp(world)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn attach_bridge_toe_clamp_across_rapids(world: &mut BddWorld) -> Result<(), StepError> {
    let retract_z = world.rng.f64_step("retract_z_mm", 3.5, 4.5, 0.5);
    let strap_h = world.rng.f64_step("strap_height_mm", 7.0, 10.0, 1.0);
    let stud_h = world.rng.f64_step("stud_height_mm", 8.0, 12.0, 1.0);

    {
        let op = active_op_mut(world)?;
        op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z);
        op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -5.0);
    }

    let longest_rapid = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let mut base_cache = ToolpathCache::new(16);
        let base_batch = generate_project_blocking(project, cad_doc, &mut base_cache, 1);
        if !base_batch.is_ok() || base_batch.generated.is_empty() {
            return Err(StepError::Execution(format!(
                "baseline drill generation failed: {:?}",
                base_batch.errors
            )));
        }
        base_batch
            .generated
            .iter()
            .flat_map(|(_, _, tp)| tp.segments_wcs.iter())
            .filter(|seg| matches!(seg.motion, SegmentMotion3D::Rapid))
            .max_by(|a, b| {
                let la = (a.end_wcs.x - a.start_wcs.x).hypot(a.end_wcs.y - a.start_wcs.y);
                let lb = (b.end_wcs.x - b.start_wcs.x).hypot(b.end_wcs.y - b.start_wcs.y);
                la.total_cmp(&lb)
            })
            .cloned()
            .ok_or_else(|| {
                StepError::Execution("no horizontal rapid found between holes".to_string())
            })?
    };

    let dxy = DVec2::new(
        longest_rapid.end_wcs.x - longest_rapid.start_wcs.x,
        longest_rapid.end_wcs.y - longest_rapid.start_wcs.y,
    );
    let mid = longest_rapid.start_wcs.lerp(longest_rapid.end_wcs, 0.5);
    let perp_yaw_deg = dxy.y.atan2(dxy.x).to_degrees() + 90.0;
    let clamp_id = "bridge_clamp".to_string();
    let mut clamp = FixtureBody::default_toe_clamp(
        clamp_id.clone(),
        "Bridge Toe Clamp",
        DVec2::new(mid.x, mid.y),
        perp_yaw_deg,
    );
    if let FixtureKind::ToeClamp {
        strap_length,
        strap_width,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *strap_length = ParamLength::from_mm(22.0);
        *strap_width = ParamLength::from_mm(8.0);
        *strap_height = ParamLength::from_mm(strap_h);
        *stud_height_above_strap = ParamLength::from_mm(stud_h);
    }

    let setup = active_setup_mut(world)?;
    setup.fixtures.push(clamp);
    world.cursor.active_fixture_idx = Some(setup.fixtures.len().saturating_sub(1));
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
    world.keepout_reach.rapid_avoid = Some(RapidAvoidState {
        clamp_id,
        rapid_avoid_enabled: false,
        lifts_off: 0,
        lifts_on: 0,
        collision_off: false,
        collision_on: false,
    });
    Ok(())
}

fn attach_top_side_indexed_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let box_bytes = box_stl_bytes(-20.0, -15.0, -15.0, 20.0, 15.0, 15.0);
    let cad_doc = load_mesh_cad_document(
        "indexed_block.stl",
        &box_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load indexed block STL: {e}")))?;

    let clamp_w = world.rng.f64_step("clamp_box_width_mm", 8.0, 11.0, 1.0);
    let sha = chip_project::compute_sha256_hex(&box_bytes);
    world.set_primary_model_bytes("indexed_block.stl", box_bytes);
    world.cad_doc = Some(cad_doc);
    if let Some(proj) = world.project.as_mut() {
        proj.models = vec![chip_project::ModelEntry::new(
            "model_1",
            "indexed_block.stl",
            &sha,
        )];
    }

    let mut top_fix =
        FixtureBody::default_box_keepout("top_blk", "Top Clamp Block", DVec3::new(0.0, 0.0, 15.0));
    if let FixtureKind::BoxKeepOut { size_wcs, .. } = &mut top_fix.kind {
        *size_wcs = [
            ParamLength::from_mm(clamp_w),
            ParamLength::from_mm(clamp_w),
            ParamLength::from_mm(10.0),
        ];
    }

    let setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(34.0),
        length: ParamLength::from_mm(40.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(9.0);
    setup.fixtures.push(top_fix);
    world.cursor.active_fixture_idx = Some(setup.fixtures.len().saturating_sub(1));
    world.keepout_reach.indexed_fixture_avoid = Some(IndexedFixtureAvoidState {
        clamp_half_xy_mm: 0.5 * clamp_w,
        min_clearance_mm: 3.0,
    });
    Ok(())
}

/// Attaches a [`ContextKeepoutSpec`] preset to the active contextual setup/operation.
pub(super) fn apply_keepout_preset(
    world: &mut BddWorld,
    spec: ContextKeepoutSpec,
) -> Result<(), StepError> {
    match spec {
        ContextKeepoutSpec::PositiveClearanceReusable => {
            let keep_w = world.rng.f64_step("keepout_width_mm", 12.0, 18.0, 1.0);
            let keep_h = world.rng.f64_step("keepout_height_mm", 10.0, 16.0, 1.0);
            let cx = world.rng.f64_step("keepout_cx_mm", -5.0, 5.0, 1.0);
            let cy = world.rng.f64_step("keepout_cy_mm", -4.0, 4.0, 1.0);
            let clearance = world.rng.f64_step("keepout_clearance_mm", 1.0, 3.0, 0.5);

            let min_x = cx - 0.5 * keep_w;
            let max_x = cx + 0.5 * keep_w;
            let min_y = cy - 0.5 * keep_h;
            let max_y = cy + 0.5 * keep_h;

            let setup_idx = world.cursor.require_setup_idx()?;
            let setup_id = world
                .project
                .as_ref()
                .and_then(|p| p.setups.get(setup_idx))
                .map(|s| s.id.clone())
                .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

            let mut keep_sk =
                SketchLayer::new("sk_keepout", "Keep-Out Footprint", setup_id.clone());
            keep_sk.anchor = SketchAnchor::SetupXy {
                setup_id,
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            keep_sk.entities.push(SketchEntityEntry {
                id: "e_keepout_rect".to_string(),
                name: "Clamp Keep-Out".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_polyline(min_x, min_y, max_x, max_y)),
            });
            keep_sk.rebuild_regions(None);
            let keep_region_id = keep_sk
                .regions
                .first()
                .ok_or_else(|| {
                    StepError::Execution("keep-out sketch produced no closed region".to_string())
                })?
                .id
                .clone();

            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            project.sketches.push(keep_sk);

            let mut shared = SharedAvoidRegion::new("shared_keepout_1", "Reusable Clamp Keep-Out");
            shared.selections.push(GeometrySelectionItem::SketchRegion {
                sketch_id: "sk_keepout".to_string(),
                region_id: keep_region_id,
            });
            shared.radial_clearance = Some(ParamLength::from_mm(clearance));
            project.avoid_regions.push(shared);

            world.setups_state.keepout_box_aabb_wcs = Some(Aabb2 {
                min: DVec2::new(min_x, min_y),
                max: DVec2::new(max_x, max_y),
            });
            world.setups_state.keepout_clearance_mm = clearance;
            Ok(())
        }
        ContextKeepoutSpec::BareReusable => {
            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            let shared = SharedAvoidRegion::new("shared_keepout_neg", "Keep-Out Negative Test");
            project.avoid_regions.push(shared);
            Ok(())
        }
        ContextKeepoutSpec::FullMachiningArea => {
            let (setup_idx, _) = world.cursor.require_op_coords()?;
            let features = world.cursor.require_model_features()?.clone();
            let margin = world.rng.f64_step("cover_margin_mm", 5.0, 15.0, 2.5);
            let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.5, 1.5, 0.25);

            let span_x = features.size_mm.x.max(70.0) + 2.0 * margin;
            let span_y = features.size_mm.y.max(70.0) + 2.0 * margin;
            let setup_id = world
                .project
                .as_ref()
                .and_then(|p| p.setups.get(setup_idx))
                .map(|s| s.id.clone())
                .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

            let sk_full = make_rect_sketch(
                "sk_full",
                "Full Avoid",
                &setup_id,
                -0.5 * span_x,
                -0.5 * span_y,
                span_x,
                span_y,
            );
            {
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                project.sketches.push(sk_full);
            }
            let op = active_op_mut(world)?;
            op.avoid.selections.push(sketch_layer_all("sk_full"));
            op.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
            world.cam_2d.expected_gen_error =
                Some(crate::steps::keepout_reach::then_fully_blocked_empty_toolpath);
            Ok(())
        }
        ContextKeepoutSpec::RotaryAxialCenterBand => {
            let setup_idx = world.cursor.require_setup_idx()?;
            let band_half_x = world.rng.f64_step("band_half_x_mm", 3.5, 4.5, 0.5);
            let axial_clr = world.rng.f64_step("axial_clearance_mm", 0.8, 1.4, 0.2);
            let clr_offset = world
                .rng
                .f64_step("clearance_radial_offset_mm", 8.5, 11.0, 0.5);
            let (stock_r, stock_len) =
                world
                    .cursor
                    .model_features
                    .as_ref()
                    .map_or((17.0, 60.0), |f| {
                        let r = (f.outer_radius_mm.unwrap_or(15.0) + 2.0).max(17.0);
                        let len = f.size_mm.x.max(60.0);
                        (r, len)
                    });

            let setup_id = {
                let setup = active_setup_mut(world)?;
                setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
                    anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                };
                setup.stock = StockConfig::FixedCylinder {
                    axis: StockAxis::X,
                    diameter: ParamLength::from_mm(2.0 * stock_r),
                    length: ParamLength::from_mm(stock_len),
                    axial_top_offset: ParamLength::from_mm(0.0),
                };
                setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
                setup.rotary.axis = RotaryAxisKind::XAxis;
                setup.rotary.chuck_length = ParamLength::from_mm(25.0);
                setup.rotary.chuck_diameter = ParamLength::from_mm(60.0);
                setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
                setup.id.clone()
            };

            let sk_band = make_rect_sketch(
                "sk_band",
                "Steady Rest Band",
                &setup_id,
                -band_half_x,
                -15.0,
                2.0 * band_half_x,
                30.0,
            );
            {
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                project.sketches.push(sk_band);
                if let Some(setup) = project.setups.get_mut(setup_idx) {
                    for op in &mut setup.operations {
                        op.passes.multiple_depths = false;
                        match op.strategy_mut() {
                            StrategyParams::Rotary2Linear(p) => {
                                p.pattern = RotaryPatternMode::ContinuousSpiral;
                                p.stepover = ParamLength::from_mm(2.5);
                                p.use_cusp_height = false;
                                p.axial_boundary = Default::default();
                            }
                            StrategyParams::Rotary4AxisSim(p) => {
                                p.pattern = Rotary4AxisPattern::HelicalFlowline;
                                p.stepover = ParamLength::from_mm(3.0);
                                p.use_cusp_height = false;
                                p.axial_boundary = Default::default();
                            }
                            _ => {}
                        }
                        op.avoid.selections.push(sketch_layer_all("sk_band"));
                        op.avoid.axial_clearance = ParamLength::from_mm(axial_clr);
                    }
                }
            }
            world.cam_rotary.sim_both_engines = true;
            world.keepout_reach.rotary_axial_keepout = Some(RotaryAxialKeepoutState {
                excluded_half_x_mm: band_half_x + 3.0 + axial_clr,
                safe_retract_z_min_mm: stock_r + clr_offset - 1.0,
            });
            Ok(())
        }
    }
}

// ── 4. Setups & Post Operation Pass Modifiers ────────────────────────────────────────────────────

/// Dispatches `setups/` and `post/` [`OpPassModifier`] variants onto the active contextual setup
/// and operation.
pub(super) fn apply_setups_post_pass_modifier(
    world: &mut BddWorld,
    modifier: OpPassModifier,
) -> Result<(), StepError> {
    match modifier {
        OpPassModifier::AvoidAllSetupFixtures => {
            crate::steps::keepout_reach::setup_fixture_trimmed_25d_and_3d(world)
        }
        OpPassModifier::MultiOpSketchedKeepouts => {
            crate::steps::keepout_reach::setup_multi_op_keepout_scenarios(world)
        }
        OpPassModifier::IndexedOppositeAngleFixtureAvoidance => {
            apply_indexed_opposite_angle_fixture_avoidance(world)
        }
        OpPassModifier::SharedFacePocketRegion => apply_shared_face_pocket_region(world),
        OpPassModifier::TwoZoneAcrossStockPockets => apply_two_zone_across_stock_pockets(world),
        OpPassModifier::CentralThroughCutPocket => apply_central_through_cut_pocket(world),
        OpPassModifier::GeneratedInchPeckDrilling => apply_generated_inch_peck_drilling(world),
        OpPassModifier::GeneratedRotaryPostSpiral => apply_generated_rotary_post_spiral(world),
        OpPassModifier::InternalAndExternalThreadPost => {
            crate::steps::post::setup_internal_and_external_thread_mill_ops(world)
        }
        OpPassModifier::EmptySetupAndUnsafePostPair => {
            apply_empty_setup_and_unsafe_post_pair(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unexpected setups/post pass modifier: {other:?}"
        ))),
    }
}

fn apply_indexed_opposite_angle_fixture_avoidance(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.4, 0.8, 0.2);
    let cut_depth = world.rng.f64_step("face_cut_depth_mm", 1.5, 2.5, 0.5);

    let mut face_p = FacingParams::default();
    face_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    face_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    face_p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-2.0);

    let op_180 = {
        let op_0 = active_op_mut(world)?;
        op_0.id = "op_a0".to_string();
        op_0.name = "Face A0".to_string();
        op_0.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };
        op_0.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_0.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op_0.strategy = Some(StrategyParams::Facing(face_p));
        op_0.avoid = AvoidRegionConfig {
            avoid_all_fixtures: true,
            radial_clearance: ParamLength::from_mm(radial_clr),
            axial_clearance: ParamLength::from_mm(0.5),
            ..AvoidRegionConfig::default()
        };
        let mut op_180 = op_0.clone();
        op_180.id = "op_a180".to_string();
        op_180.name = "Face A180".to_string();
        op_180.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 180.0 };
        op_180
    };

    let setup = active_setup_mut(world)?;
    setup.operations.push(op_180);
    if let Some(st) = world.keepout_reach.indexed_fixture_avoid.as_mut() {
        st.min_clearance_mm = 3.0 + radial_clr - 0.15;
    }
    Ok(())
}

fn apply_shared_face_pocket_region(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let lx = features.size_mm.x;
    let ly = features.size_mm.y;
    let lz = features.size_mm.z;

    let (setup_id, region_id, tool_r) = {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup_id = project.setups[setup_idx].id.clone();

        let existing_reg = project
            .sketches
            .iter()
            .find(|s| s.id == "sk_mach_area")
            .and_then(|s| s.regions.first().map(|r| r.id.clone()));
        let region_id = if let Some(rid) = existing_reg {
            rid
        } else {
            let half_px = 0.42 * lx;
            let half_py = 0.42 * ly;
            let mut mach_sk = SketchLayer::new("sk_mach_area", "Machining Area", setup_id.clone());
            mach_sk.anchor = SketchAnchor::SetupXy {
                setup_id: setup_id.clone(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            mach_sk.entities.push(SketchEntityEntry {
                id: "e_mach_rect".to_string(),
                name: "Pocket Boundary".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_polyline(
                    -half_px, -half_py, half_px, half_py,
                )),
            });
            mach_sk.rebuild_regions(None);
            let rid = mach_sk
                .regions
                .first()
                .ok_or_else(|| {
                    StepError::Execution("machining sketch produced no closed region".to_string())
                })?
                .id
                .clone();
            project.sketches.push(mach_sk);
            rid
        };

        let tool_r = project.setups[setup_idx].operations[op_idx]
            .tool_id
            .as_ref()
            .and_then(|tid| project.tool(tid))
            .map_or(3.0, |t| 0.5 * t.geometry.cutting_diameter_mm());
        (setup_id, region_id, tool_r)
    };
    let _ = setup_id;

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_mach_area".to_string(),
        region_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut()
        && matches!(p.strategy, PocketStrategyKind::Adaptive(_))
    {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams::default());
    }

    world.setups_state.part_size_xyz_mm = [lx, ly, lz];
    world.setups_state.keepout_tool_radius_mm = tool_r;
    Ok(())
}

fn apply_two_zone_across_stock_pockets(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (sketch_id, left_c, right_c, pkt_w, pkt_h) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        match &project.setups[setup_idx].stock {
            StockConfig::FixedCylinder { length, .. } => {
                let px = 0.5 * length.value_mm - 14.0;
                (
                    "sk_vblock_ops",
                    DVec2::new(-px, 0.0),
                    DVec2::new(px, 0.0),
                    12.0,
                    10.0,
                )
            }
            _ if world.setups_state.expanded_workholding.stock_dims_xyz_mm[0] >= 84.0
                && world.cam_2d.expected_reload_check.is_some() =>
            {
                (
                    "sk_b123_ops",
                    DVec2::new(-20.0, 0.0),
                    DVec2::new(20.0, 0.0),
                    14.0,
                    14.0,
                )
            }
            _ => (
                "sk_lpv_ops",
                DVec2::new(-16.0, 0.0),
                DVec2::new(16.0, 0.0),
                14.0,
                14.0,
            ),
        }
    };

    // Replace the placeholder op appended by `a 2d-pocket operation` with the two-zone pocket op.
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.setups[setup_idx].operations.remove(op_idx);
    crate::steps::setups::add_two_pocket_sketch_and_op(
        project, sketch_id, left_c, right_c, pkt_w, pkt_h, 2.0,
    )?;
    world.cursor.active_op_idx = Some(project.setups[setup_idx].operations.len().saturating_sub(1));
    Ok(())
}

fn apply_central_through_cut_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_id = project.setups[setup_idx].id.clone();
    let (tool_id, preset_id) = find_smallest_flat_endmill_with_preset(project)?;

    let mut sk = SketchLayer::new("sk_par_through", "Central Through Pocket", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_center_thru".to_string(),
        name: "Central Through Cut".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(-10.0, -8.0, 10.0, 8.0)),
    });
    sk.rebuild_regions(None);
    let reg_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("central pocket sketch produced no region".into())
        })?;
    project.sketches.push(sk);

    let op = &mut project.setups[setup_idx].operations[op_idx];
    op.id = "op_central_thru".to_string();
    op.name = "Central Through Cut".to_string();
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_par_through".to_string(),
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -1.5);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(4.5);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    Ok(())
}

fn apply_generated_inch_peck_drilling(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let peck_q = world.rng.f64_step("drill_peck_q_mm", 2.0, 4.0, 0.5);

    // Deduplicate cylindrical holes by XY center so each hole generates exactly one drill cycle.
    let unique_holes: Vec<GeometrySelectionItem> = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let mut seen: Vec<(i64, i64)> = Vec::new();
        let mut items = Vec::new();
        for face in &doc.faces {
            if let SurfaceKind::Cylinder {
                axis_origin_mm,
                is_internal: true,
                ..
            } = face.surface
            {
                let key = (
                    (axis_origin_mm.x * 10.0).round() as i64,
                    (axis_origin_mm.y * 10.0).round() as i64,
                );
                if !seen.contains(&key)
                    && let Some(binding) = doc.bind_face(face.id)
                {
                    seen.push(key);
                    items.push(GeometrySelectionItem::CylindricalHole { binding });
                }
            }
        }
        items
    };
    let hole_count = unique_holes.len();

    {
        let setup = active_setup_mut(world)?;
        setup.post_profile = "linuxcnc".to_string();
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
    }
    {
        let op = active_op_mut(world)?;
        op.selections = unique_holes;
        if let StrategyParams::DrillBore(p) = op.strategy_mut() {
            p.mode = HoleMachiningMode::Drill;
            p.cycle_kind = DrillCycleKind::DeepPeck;
            p.peck_depth = ParamLength::from_mm(peck_q);
            p.decreasing_peck_factor = None;
            p.tip_breakthrough = false;
        }
    }

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let batch =
        generate_project_blocking(project, doc, &mut world.toolpath_cache, world.cad_revision);
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "peck drill generation errors: {:?}",
            batch.errors
        )));
    }
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, setup_idx, op_idx, world.cad_revision)
        .ok_or_else(|| StepError::Execution("missing generated drill toolpath".to_string()))?;
    let expected_holes: Vec<[f64; 3]> = tp
        .events
        .iter()
        .filter_map(|ev| match ev {
            ClEvent::DrillCycle { bottom_wcs, .. } => {
                Some([bottom_wcs.x, bottom_wcs.y, bottom_wcs.z])
            }
            _ => None,
        })
        .collect();
    if expected_holes.len() != hole_count {
        return Err(StepError::Execution(format!(
            "expected {hole_count} ClEvent::DrillCycle events, got {}",
            expected_holes.len()
        )));
    }
    world.post_state.expected_drill_holes_wcs_mm = expected_holes;
    Ok(())
}

fn apply_generated_rotary_post_spiral(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_dia = world.rng.f64_step("rotary_stock_dia_mm", 36.0, 48.0, 4.0);
    let stock_len = world.rng.f64_step("rotary_stock_len_mm", 64.0, 88.0, 8.0);
    let _ = ModelArchetype::PrismaticBlock;
    {
        let setup = active_setup_mut(world)?;
        setup.post_profile = "linuxcnc_4axis".to_string();
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(stock_dia),
            length: ParamLength::from_mm(stock_len),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.direction = RotaryDirection::RightHandCcw;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        setup.rotary.chuck_length = ParamLength::from_mm(18.0);
        setup.rotary.chuck_diameter = ParamLength::from_mm(stock_dia + 16.0);
    }
    {
        let op = active_op_mut(world)?;
        op.passes.multiple_depths = false;
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::ContinuousSpiral;
            p.stepover = ParamLength::from_mm(6.0);
            p.use_cusp_height = false;
            p.angular_sample_deg = 20.0;
            p.axial_sample_step = ParamLength::from_mm(2.0);
            p.axial_boundary.axial_margin_start = ParamLength::from_mm(14.0);
            p.axial_boundary.axial_margin_end = ParamLength::from_mm(14.0);
        }
    }

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let batch =
        generate_project_blocking(project, doc, &mut world.toolpath_cache, world.cad_revision);
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "4-axis rotary generation errors: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

fn apply_empty_setup_and_unsafe_post_pair(world: &mut BddWorld) -> Result<(), StepError> {
    let ctrl_char = *world
        .rng
        .pick("unsafe_ctrl_char", &['\n', '\r'])
        .ok_or_else(|| StepError::Execution("failed to pick control char".to_string()))?;

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        // Insert an empty Setup 0 before the valid facing Setup 1 so Setup 0 tests empty-setup
        // rejection and Setup 1 tests control-character injection.
        let setup_empty = Setup::new("setup_empty", "Empty Setup", WorkOffsetSlot::G54);
        project.setups.insert(0, setup_empty);
        let batch =
            generate_project_blocking(project, doc, &mut world.toolpath_cache, world.cad_revision);
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "valid setup generation errors: {:?}",
                batch.errors
            )));
        }
    }

    let base = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;
    let mut bad_profile = clone_post_profile(&base, "bdd_ctrl_inject", "BDD Injected Ctrl")
        .map_err(|e| StepError::Execution(format!("clone ctrl profile: {e}")))?;
    bad_profile
        .program_header
        .push(format!("G90 G17{ctrl_char}M30"));
    world.post_state.unsafe_ctrl_profile = Some(bad_profile);
    Ok(())
}
