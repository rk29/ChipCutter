//! Expanded workholding fixture BDD steps:
//! V-Blocks, Inception Machines Low Profile Vise, Matched Machinist Parallels,
//! and 1-2-3 Setup Blocks across `InProcessDriver`, `CliDriver`, and `GuiDriver`.

use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, BoxAnchor27, FixedBoxXyAlign,
    FixedBoxZAlign, FixtureKind, GeometrySelectionItem, HeightReference, HeightSpec,
    InceptionJawMode, Operation, OperationKind, ParallelsPreset, ParallelsSpec, PocketStrategyKind,
    SetupBlock123Spec, StockAxis, StockConfig, StrategyParams, VBlockAxis, VBlockSeatMode,
    VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset, WcsOriginMode,
    resolve_setup_fixtures,
};
use chip_math::{DVec2, ParamLength};
use chip_project::{ProjectDocument, ToolpathCache};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::rect_ccw_polyline, project::build_plate_project_and_doc_named,
        tools::find_smallest_flat_endmill_with_preset,
    },
    driver::{DriverGenerateRequest, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::{
        fixture_plate::when_add_plate_with_grid_snapped_hardware,
        orientation_workholding::{
            when_add_default_metric_fixture_plate, when_add_rotary_module_fixture_to_setup,
        },
        params::{WorkholdingFixturePreset, WorkholdingStockCase},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Consolidated expanded workholding raw-stock setup cases
    reg.given_param(
        "a setup with {stock_case:WorkholdingStockCase}",
        given_workholding_stock_case,
    );
    // Consolidated workholding fixture preset additions
    reg.when_param(
        "I add {fixture:WorkholdingFixturePreset} to the setup",
        when_add_workholding_fixture_preset,
    );

    // V-Block workholding
    reg.then(
        "the cylindrical stock seats accurately inside the V-cradle",
        then_cylindrical_stock_seats_in_v_cradle,
    );
    reg.then(
        "rapid moves clear all setup fixtures with zero fixture collisions",
        then_rapids_clear_all_setup_fixtures,
    );

    // Low-profile vise preset within capacity + reversible step jaws
    reg.then(
        "the low-profile vise clamps the stock on the reversible step jaws with its base body seated beneath the stock",
        then_low_profile_vise_clamps_on_step_jaws_with_body,
    );

    // Matched machinist parallels
    reg.then(
        "the matched machinist parallels elevate the stock with an open central through-cut channel",
        then_parallels_elevate_stock_with_open_channel,
    );

    // 1-2-3 setup blocks
    reg.then(
        "the 1-2-3 setup blocks match the selected face-up orientation height",
        then_block123_matches_orientation_height,
    );
}

fn when_add_workholding_fixture_preset(
    world: &mut BddWorld,
    fixture: WorkholdingFixturePreset,
) -> Result<(), StepError> {
    match fixture {
        WorkholdingFixturePreset::VBlockWithOverheadClamp => {
            when_add_vblock_with_overhead_clamp(world)
        }
        WorkholdingFixturePreset::LowProfileViseStepJaws => {
            when_add_low_profile_vise_step_jaws(world)
        }
        WorkholdingFixturePreset::LowProfileVise => when_add_low_profile_vise_serrated(world),
        WorkholdingFixturePreset::MatchedParallels => when_add_matched_parallels(world),
        WorkholdingFixturePreset::SetupBlocks123 => {
            when_add_block123_in_selected_orientation(world)
        }
        WorkholdingFixturePreset::RotaryModuleWithChuckAndTailstock => {
            when_add_rotary_module_fixture_to_setup(world)
        }
        WorkholdingFixturePreset::DefaultMetricFixturePlate => {
            when_add_default_metric_fixture_plate(world)
        }
        WorkholdingFixturePreset::FixturePlateWithPinsAndClamps => {
            when_add_plate_with_grid_snapped_hardware(world)
        }
    }
}

fn given_workholding_stock_case(
    world: &mut BddWorld,
    stock_case: WorkholdingStockCase,
) -> Result<(), StepError> {
    match stock_case {
        WorkholdingStockCase::CylindricalStockAndOp => {
            given_setup_with_cylindrical_stock_and_op(world)
        }
        WorkholdingStockCase::WithinLowProfileViseCapacity => {
            given_setup_within_low_profile_vise_capacity(world)
        }
        WorkholdingStockCase::WiderThanLowProfileViseCapacity => {
            given_setup_wider_than_low_profile_vise_capacity(world)
        }
        WorkholdingStockCase::CentralThroughCutOp => given_setup_with_central_through_cut(world),
        WorkholdingStockCase::RawStockAndOpAcrossStock => {
            given_setup_with_stock_and_op_across_stock(world)
        }
    }
}

// ── Shared Setup Construction Helpers ────────────────────────────────────────────────────────────

fn add_two_pocket_sketch_and_op(
    project: &mut ProjectDocument,
    sketch_id: &str,
    left_center: DVec2,
    right_center: DVec2,
    pocket_w: f64,
    pocket_h: f64,
    cut_depth_mm: f64,
) -> Result<(), StepError> {
    let (tool_id, preset_id) = find_smallest_flat_endmill_with_preset(project)?;
    let setup_id = project.setups[0].id.clone();

    let mut sk = SketchLayer::new(sketch_id, "Workholding Ops Sketch", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    let hw = 0.5 * pocket_w;
    let hh = 0.5 * pocket_h;
    sk.entities.push(SketchEntityEntry {
        id: "ent_left".to_string(),
        name: "Left Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(
            left_center.x - hw,
            left_center.y - hh,
            left_center.x + hw,
            left_center.y + hh,
        )),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_right".to_string(),
        name: "Right Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(
            right_center.x - hw,
            right_center.y - hh,
            right_center.x + hw,
            right_center.y + hh,
        )),
    });
    sk.rebuild_regions(None);
    let reg_ids: Vec<String> = sk.regions.iter().map(|r| r.id.clone()).collect();
    if reg_ids.len() < 2 {
        return Err(StepError::Execution(
            "expected two closed regions in two-pocket sketch".to_string(),
        ));
    }
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_workholding_pockets",
        "Two-Zone Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = reg_ids
        .into_iter()
        .map(|region_id| GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.to_string(),
            region_id,
        })
        .collect();
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth_mm);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    project.setups[0].operations.push(op);
    Ok(())
}

// ── V-Block Workholding ──────────────────────────────────────────────────────────────────────────

fn given_setup_with_cylindrical_stock_and_op(world: &mut BddWorld) -> Result<(), StepError> {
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

    // Two shallow pockets outside the central overhead bridge clamp (bridge x in [-9, +9])
    let pocket_x = 0.5 * len - 14.0;
    add_two_pocket_sketch_and_op(
        &mut project,
        "sk_vblock_ops",
        DVec2::new(-pocket_x, 0.0),
        DVec2::new(pocket_x, 0.0),
        12.0,
        10.0,
        2.0,
    )?;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("vblock_bar.step", step_bytes);
    world.setups_state.expanded_workholding.cyl_diameter_mm = dia;
    world.setups_state.expanded_workholding.cyl_length_mm = len;
    Ok(())
}

fn when_add_vblock_with_overhead_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let spec = VBlockSpec {
        axis: VBlockAxis::X,
        v_angle_deg: 90.0,
        block_width: ParamLength::from_mm(50.0),
        block_length: ParamLength::from_mm(32.0),
        block_height: ParamLength::from_mm(40.0),
        groove_depth: ParamLength::from_mm(18.0),
        pair_count: 1,
        stock_profile: VBlockStockProfile::RoundBar,
        seat_mode: VBlockSeatMode::AutoSeatStock,
        include_bridge_clamp: true,
        ..VBlockSpec::default()
    };

    let f_idx = world
        .driver
        .add_vblock_fixture(&mut project, 0, doc, model_ref, &spec)?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    world.setups_state.expanded_workholding.expected_vblock = Some(spec);
    Ok(())
}

fn then_cylindrical_stock_seats_in_v_cradle(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let f_idx = world
        .setups_state
        .expanded_workholding
        .added_fixture_idx
        .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;
    let expected_dia = world.setups_state.expanded_workholding.cyl_diameter_mm;

    let setup = &project.setups[0];
    let fix = setup
        .fixtures
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing V-block fixture".to_string()))?;
    let FixtureKind::VBlock(spec) = &fix.kind else {
        return Err(StepError::Assertion(format!(
            "expected VBlock fixture, got {:?}",
            fix.kind
        )));
    };
    if !spec.include_bridge_clamp {
        return Err(StepError::Assertion(
            "expected V-block overhead bridge clamp to be enabled".to_string(),
        ));
    }

    let resolved = setup
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
    let solids = resolve_setup_fixtures(setup, &resolved, project.display_units, |_| None)
        .map_err(|e| StepError::Execution(format!("resolve V-block fixture: {e}")))?;
    let solid = solids
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing resolved V-block solid".to_string()))?;

    let seating = spec.resolve_seating(&resolved.stock);
    let r = 0.5 * expected_dia;
    let half_angle = (0.5 * spec.v_angle_deg).to_radians();
    let expected_hc = r / half_angle.sin();
    let stock_aabb = resolved.stock.aabb_wcs();

    if !seating.contacts_v_walls {
        return Err(StepError::Assertion(format!(
            "cylindrical stock (D={expected_dia} mm) must seat tangent to V-walls, got seating={seating:?}"
        )));
    }
    if (seating.stock_center_above_vertex_mm - expected_hc).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "V-cradle seating height mismatch: got {:.4} mm, expected R/sin(theta/2) = {:.4} mm",
            seating.stock_center_above_vertex_mm, expected_hc
        )));
    }
    if solid.mesh_wcs.is_empty() || solid.aabb_wcs.max.z <= stock_aabb.max.z + 5.0 {
        return Err(StepError::Assertion(format!(
            "V-block overhead bridge clamp must extend above stock top {:.2} mm (got max.z={:.2} mm, tris={})",
            stock_aabb.max.z,
            solid.aabb_wcs.max.z,
            solid.mesh_wcs.len()
        )));
    }
    Ok(())
}

fn then_rapids_clear_all_setup_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    let counts = sim.diagnostic_counts();
    if counts.fixture_collision != 0 || counts.rapid_into_stock != 0 {
        return Err(StepError::Assertion(format!(
            "expected zero fixture collisions and zero rapid crashes, got fixture_collision={}, rapid_into_stock={}, diagnostics={:?}",
            counts.fixture_collision, counts.rapid_into_stock, sim.diagnostics
        )));
    }
    Ok(())
}

// ── Low-Profile Vise Within Capacity + Reversible Step Jaws ──────────────────────────────────────

fn given_setup_within_low_profile_vise_capacity(world: &mut BddWorld) -> Result<(), StepError> {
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

    add_two_pocket_sketch_and_op(
        &mut project,
        "sk_lpv_ops",
        DVec2::new(-16.0, 0.0),
        DVec2::new(16.0, 0.0),
        14.0,
        14.0,
        2.0,
    )?;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("lpv_part.step", step_bytes);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn when_add_low_profile_vise_step_jaws(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let f_idx = world.driver.add_vise_preset(
        &mut project,
        0,
        doc,
        model_ref,
        VisePreset::InceptionLowProfile,
        InceptionJawMode::StepSmooth3mm,
    )?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    Ok(())
}

fn then_low_profile_vise_clamps_on_step_jaws_with_body(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let f_idx = world
        .setups_state
        .expanded_workholding
        .added_fixture_idx
        .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;

    let setup = &project.setups[0];
    let fix = setup
        .fixtures
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing vise fixture".to_string()))?;
    let FixtureKind::ViseJaws {
        preset,
        jaw_mode,
        include_vise_body,
        step_shelf_depth,
        step_shelf_height,
        grip_depth,
        max_jaw_opening,
        ..
    } = &fix.kind
    else {
        return Err(StepError::Assertion(format!(
            "expected ViseJaws fixture, got {:?}",
            fix.kind
        )));
    };
    if *preset != VisePreset::InceptionLowProfile
        || *jaw_mode != InceptionJawMode::StepSmooth3mm
        || !*include_vise_body
    {
        return Err(StepError::Assertion(format!(
            "expected InceptionLowProfile + StepSmooth3mm + include_vise_body=true, got ({preset:?}, {jaw_mode:?}, {include_vise_body})"
        )));
    }
    if (step_shelf_depth.value_mm - 3.0).abs() > 1e-4
        || (step_shelf_height.value_mm - 3.0).abs() > 1e-4
        || (grip_depth.value_mm - 3.0).abs() > 1e-4
        || (max_jaw_opening.value_mm - 128.0).abs() > 1e-4
    {
        return Err(StepError::Assertion(format!(
            "unexpected reversible 3 mm step jaw dims: step=({:.2}, {:.2}), grip={:.2}, max_opening={:.2}",
            step_shelf_depth.value_mm,
            step_shelf_height.value_mm,
            grip_depth.value_mm,
            max_jaw_opening.value_mm
        )));
    }

    let resolved = setup
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
    let solids = resolve_setup_fixtures(setup, &resolved, project.display_units, |_| None)
        .map_err(|e| StepError::Execution(format!("resolve low-profile vise: {e}")))?;
    let solid = solids
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing resolved vise solid".to_string()))?;
    let stock_aabb = resolved.stock.aabb_wcs();

    if solid.aabb_wcs.min.z >= stock_aabb.min.z - 10.0 {
        return Err(StepError::Assertion(format!(
            "low-profile vise base body must extend beneath stock bottom {:.2} mm (got min.z={:.2} mm)",
            stock_aabb.min.z, solid.aabb_wcs.min.z
        )));
    }
    if (solid.aabb_wcs.max.z - (stock_aabb.min.z + 3.0)).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "reversible step jaw top Z expected at {:.2} mm, got {:.2} mm",
            stock_aabb.min.z + 3.0,
            solid.aabb_wcs.max.z
        )));
    }
    Ok(())
}

// ── Low-Profile Vise Jaw Opening Capacity Error ──────────────────────────────────────────────────

fn given_setup_wider_than_low_profile_vise_capacity(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error = Some(then_validation_reports_jaw_opening_error);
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
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn when_add_low_profile_vise_serrated(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let f_idx = world.driver.add_vise_preset(
        &mut project,
        0,
        doc,
        model_ref,
        VisePreset::InceptionLowProfile,
        InceptionJawMode::Serrated,
    )?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    Ok(())
}

fn then_validation_reports_jaw_opening_error(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cam_2d.validation_report".to_string()))?;
    if report.error_count() == 0 {
        return Err(StepError::Assertion(
            "expected project validation to fail when stock exceeds 128 mm vise jaw capacity"
                .to_string(),
        ));
    }
    let has_jaw_err = report.diagnostics.iter().any(|issue| {
        issue.severity == chip_project::DiagnosticSeverity::Error && {
            let msg = issue.message.to_ascii_lowercase();
            msg.contains("jaw opening") && msg.contains("128")
        }
    });
    if !has_jaw_err {
        return Err(StepError::Assertion(format!(
            "expected a jaw opening capacity error referencing 128 mm, got diagnostics: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

// ── Matched Machinist Parallels ──────────────────────────────────────────────────────────────────

fn given_setup_with_central_through_cut(world: &mut BddWorld) -> Result<(), StepError> {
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

    let setup_id = project.setups[0].id.clone();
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

    let (tool_id, preset_id) = find_smallest_flat_endmill_with_preset(&project)?;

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

    let mut op = Operation::new(
        "op_central_thru",
        "Central Through Cut",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_par_through".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -1.5);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(4.5);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("parallels_part.step", step_bytes);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn when_add_matched_parallels(world: &mut BddWorld) -> Result<(), StepError> {
    let preset = *world
        .rng
        .pick(
            "parallels_preset",
            &[
                ParallelsPreset::Thin3mm,
                ParallelsPreset::ThinEighthInch,
                ParallelsPreset::Heavy6mm,
            ],
        )
        .ok_or_else(|| StepError::Execution("empty parallels preset choices".to_string()))?;

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut spec = ParallelsSpec::from_preset(preset);
    spec.clamp_axis = ViseClampAxis::Y;
    spec.auto_space_to_stock = true;

    let f_idx = world
        .driver
        .add_parallels_fixture(&mut project, 0, doc, model_ref, &spec)?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    world.setups_state.expanded_workholding.expected_parallels = Some(spec);
    Ok(())
}

pub(super) fn try_sim_encroaching_parallels(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world
        .setups_state
        .expanded_workholding
        .pending_encroaching_parallels
    {
        world
            .setups_state
            .expanded_workholding
            .pending_encroaching_parallels = false;
        return Some(when_simulate_encroaching_parallels_pass(world));
    }
    None
}

fn when_simulate_encroaching_parallels_pass(world: &mut BddWorld) -> Result<(), StepError> {
    let base_proj = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let [_, sy, _] = world.setups_state.expanded_workholding.stock_dims_xyz_mm;

    let mut encroach_proj = base_proj.clone();
    let setup_id = encroach_proj.setups[0].id.clone();
    encroach_proj.setups[0].auto_avoid_fixtures_on_rapids = false;
    encroach_proj.setups[0].operations.clear();

    let (tool_id, preset_id) = find_smallest_flat_endmill_with_preset(&encroach_proj)?;

    let mut sk = SketchLayer::new("sk_par_encroach", "Encroaching Pocket", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    let cy = 0.5 * sy - 2.0;
    sk.entities.push(SketchEntityEntry {
        id: "ent_encroach".to_string(),
        name: "Parallel Crash Cut".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(-10.0, cy - 7.0, 10.0, cy + 7.0)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("encroaching sketch produced no region".into()))?;
    encroach_proj.sketches.push(sk);

    let mut op = Operation::new(
        "op_encroach_par",
        "Encroaching Cut",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.avoid.avoid_all_fixtures = false;
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_par_encroach".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -4.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(5.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    encroach_proj.setups[0].operations.push(op);

    let mut scratch_cache = ToolpathCache::new(16);
    let gen_out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut encroach_proj,
        cad_doc: doc,
        cad_revision: world.cad_revision,
        cache: &mut scratch_cache,
        model_bytes: model_ref,
        extra_model_files: None,
        setup_filter: Some(&setup_id),
        op_filter: None,
    })?;
    if !gen_out.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "encroaching pass generation failed: {:?}",
            gen_out.errors
        )));
    }

    let sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &encroach_proj,
        0,
        doc,
        world.cad_revision,
        &scratch_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();

    world.setups_state.expanded_workholding.encroaching_sim = Some(sim);
    Ok(())
}

fn then_parallels_elevate_stock_with_open_channel(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let f_idx = world
        .setups_state
        .expanded_workholding
        .added_fixture_idx
        .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;

    let setup = &project.setups[0];
    let FixtureKind::ParallelsPair(spec) = &setup.fixtures[f_idx].kind else {
        return Err(StepError::Assertion(
            "expected ParallelsPair fixture".to_string(),
        ));
    };
    let resolved = setup
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
    let elev = spec.resolved_elevation_summary(&resolved.stock);
    let stock_aabb = resolved.stock.aabb_wcs();

    if (elev.stock_bottom_z_wcs_mm - stock_aabb.min.z).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "parallels top face Z ({:.3}) must support stock bottom Z ({:.3})",
            elev.stock_bottom_z_wcs_mm, stock_aabb.min.z
        )));
    }
    if elev.through_cut_clearance_mm < spec.parallel_height.value_mm - 1e-4 {
        return Err(StepError::Assertion(format!(
            "parallels through-cut clearance ({:.2} mm) below parallel height ({:.2} mm)",
            elev.through_cut_clearance_mm, spec.parallel_height.value_mm
        )));
    }
    if elev.clear_channel_width_mm <= 20.0 {
        return Err(StepError::Assertion(format!(
            "expected open central through-cut channel > 20 mm, got {:.2} mm",
            elev.clear_channel_width_mm
        )));
    }
    Ok(())
}

pub(super) fn try_verify_safe_parallels_zero_collisions(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world
        .setups_state
        .expanded_workholding
        .expected_parallels
        .is_some()
    {
        return Some(then_safe_through_cut_zero_fixture_collisions(world));
    }
    None
}

pub(super) fn try_verify_encroaching_parallels_collision(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world
        .setups_state
        .expanded_workholding
        .encroaching_sim
        .is_some()
    {
        return Some(then_encroaching_pass_reports_fixture_collision(world));
    }
    None
}

fn then_safe_through_cut_zero_fixture_collisions(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    let counts = sim.diagnostic_counts();
    if counts.fixture_collision != 0 {
        return Err(StepError::Assertion(format!(
            "safe central through-cut reported {} fixture collision(s): {:?}",
            counts.fixture_collision, sim.diagnostics
        )));
    }
    Ok(())
}

fn then_encroaching_pass_reports_fixture_collision(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .setups_state
        .expanded_workholding
        .encroaching_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("encroaching_sim".to_string()))?;
    let counts = sim.diagnostic_counts();
    if counts.fixture_collision == 0 || !sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "encroaching pass into parallels must report critical fixture collision, got counts={counts:?}, critical={}",
            sim.critical_error_count
        )));
    }
    Ok(())
}

// ── 1-2-3 Setup Blocks ───────────────────────────────────────────────────────────────────────────

fn given_setup_with_stock_and_op_across_stock(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_reload_check = Some(then_reloaded_project_preserves_block123);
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

    add_two_pocket_sketch_and_op(
        &mut project,
        "sk_b123_ops",
        DVec2::new(-20.0, 0.0),
        DVec2::new(20.0, 0.0),
        14.0,
        14.0,
        2.0,
    )?;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("block123_part.step", step_bytes);
    world.setups_state.expanded_workholding.stock_dims_xyz_mm = [sx, sy, sz];
    Ok(())
}

fn when_add_block123_in_selected_orientation(world: &mut BddWorld) -> Result<(), StepError> {
    let standard = *world
        .rng
        .pick(
            "b123_standard",
            &[
                Block123Standard::Imperial123,
                Block123Standard::Metric255075,
            ],
        )
        .ok_or_else(|| StepError::Execution("empty block123 standard choices".to_string()))?;
    let orientation = *world
        .rng
        .pick(
            "b123_orientation",
            &[
                Block123Orientation::Flat1Up,
                Block123Orientation::OnEdge2Up,
                Block123Orientation::Standing3Up,
            ],
        )
        .ok_or_else(|| StepError::Execution("empty block123 orientation choices".to_string()))?;

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let [_, sy, _] = world.setups_state.expanded_workholding.stock_dims_xyz_mm;

    let spec = SetupBlock123Spec {
        standard,
        orientation,
        layout: Block123Layout::RiserPair,
        pair_spacing: ParamLength::from_mm((sy - 10.0).max(52.0)),
        ..SetupBlock123Spec::default()
    };

    let f_idx = world
        .driver
        .add_block123_fixture(&mut project, 0, doc, model_ref, &spec)?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    world.setups_state.expanded_workholding.expected_block123 = Some(spec);
    Ok(())
}

fn then_block123_matches_orientation_height(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let f_idx = world
        .setups_state
        .expanded_workholding
        .added_fixture_idx
        .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;
    let expected = world
        .setups_state
        .expanded_workholding
        .expected_block123
        .as_ref()
        .ok_or_else(|| StepError::MissingState("expected_block123".to_string()))?;

    let setup = &project.setups[0];
    let resolved = setup
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
    let solids = resolve_setup_fixtures(setup, &resolved, project.display_units, |_| None)
        .map_err(|e| StepError::Execution(format!("resolve 1-2-3 blocks: {e}")))?;
    let solid = solids
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing resolved 1-2-3 block solid".to_string()))?;
    let stock_aabb = resolved.stock.aabb_wcs();

    let resolved_h = solid.aabb_wcs.max.z - solid.aabb_wcs.min.z;
    let expected_h = expected.height_mm();
    if (resolved_h - expected_h).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "1-2-3 block Z height mismatch for {:?}/{:?}: got {:.3} mm, expected {:.3} mm",
            expected.standard, expected.orientation, resolved_h, expected_h
        )));
    }
    if (solid.aabb_wcs.max.z - stock_aabb.min.z).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "1-2-3 riser top Z ({:.3} mm) must seat against stock bottom Z ({:.3} mm)",
            solid.aabb_wcs.max.z, stock_aabb.min.z
        )));
    }
    Ok(())
}

fn then_reloaded_project_preserves_block123(world: &mut BddWorld) -> Result<(), StepError> {
    let expected = world
        .setups_state
        .expanded_workholding
        .expected_block123
        .as_ref()
        .ok_or_else(|| StepError::MissingState("expected_block123".to_string()))?;
    let f_idx = world
        .setups_state
        .expanded_workholding
        .added_fixture_idx
        .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project_state.reloaded_project".to_string()))?;

    if world.project_state.saved_toml != world.project_state.resaved_toml {
        return Err(StepError::Assertion(
            "re-serialized TOML differed after reloading 1-2-3 block project".to_string(),
        ));
    }
    let fix = reloaded.setups[0]
        .fixtures
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("reloaded project missing 1-2-3 block".to_string()))?;
    let FixtureKind::SetupBlock123(actual) = &fix.kind else {
        return Err(StepError::Assertion(format!(
            "reloaded fixture is not SetupBlock123: {:?}",
            fix.kind
        )));
    };
    if actual.standard != expected.standard
        || actual.orientation != expected.orientation
        || actual.layout != expected.layout
        || (actual.pair_spacing.value_mm - expected.pair_spacing.value_mm).abs() > 1e-6
        || (actual.yaw_deg - expected.yaw_deg).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "reloaded 1-2-3 block spec mismatch:\n  expected={expected:?}\n  actual={actual:?}"
        )));
    }
    Ok(())
}
