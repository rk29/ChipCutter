//! Expanded workholding fixture BDD steps:
//! V-Blocks, Inception Machines Low Profile Vise, Matched Machinist Parallels,
//! and 1-2-3 Setup Blocks across `InProcessDriver`, `CliDriver`, and `GuiDriver`.

use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureKind, GeometrySelectionItem,
    HeightReference, HeightSpec, InceptionJawMode, Operation, OperationKind, ParallelsPreset,
    ParallelsSpec, PocketStrategyKind, SetupBlock123Spec, StrategyParams, VBlockAxis,
    VBlockSeatMode, VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset,
};
use chip_math::{DVec2, ParamLength};
use chip_project::ProjectDocument;
use chip_sim::{SimEngineKind, SimResolution};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{geometry::rect_ccw_polyline, tools::find_smallest_flat_endmill_with_preset},
    driver::DriverGenerateRequest,
    registry::{StepError, StepRegistry},
    steps::{
        fixture_plate::when_add_plate_with_grid_snapped_hardware,
        orientation_workholding::{
            when_add_default_metric_fixture_plate, when_add_rotary_module_fixture_to_setup,
        },
        params::{Block123OrientationChoice, WorkholdingFixturePreset},
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Consolidated workholding fixture preset additions (Given mounted or When added)
    reg.given_param(
        "{fixture:WorkholdingFixturePreset} mounted on the setup",
        when_add_workholding_fixture_preset,
    );
    reg.when_param(
        "I add {fixture:WorkholdingFixturePreset} to the setup",
        when_add_workholding_fixture_preset,
    );
    reg.given_param(
        "1-2-3 setup blocks mounted in {orientation:Block123OrientationChoice} orientation",
        given_block123_in_explicit_orientation,
    );

    // V-Block workholding
    reg.then(
        "the cylindrical stock seats tangent to the V-cradle walls at the expected seating height",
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
    reg.then_param(
        "the 1-2-3 setup blocks match the {orientation:Block123OrientationChoice} orientation height",
        then_block123_matches_explicit_orientation_height,
    );
    reg.then(
        "the reloaded project preserves the 1-2-3 setup blocks standard, orientation, and spacing",
        then_reloaded_project_preserves_block123,
    );
}

fn when_add_workholding_fixture_preset(
    world: &mut BddWorld,
    fixture: WorkholdingFixturePreset,
) -> Result<(), StepError> {
    match fixture {
        WorkholdingFixturePreset::VBlockWithOverheadClamp
        | WorkholdingFixturePreset::VBlockPair => when_add_vblock_with_overhead_clamp(world),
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

// ── Shared Setup Construction Helpers ────────────────────────────────────────────────────────────

pub(crate) fn add_two_pocket_sketch_and_op(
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

fn when_add_vblock_with_overhead_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .take_project_doc()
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

    world.install_project(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    world.setups_state.expanded_workholding.expected_vblock = Some(spec);
    Ok(())
}

fn then_cylindrical_stock_seats_in_v_cradle(world: &mut BddWorld) -> Result<(), StepError> {
    let (f_idx, expected_dia, v_angle_deg) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let f_idx = world
            .setups_state
            .expanded_workholding
            .added_fixture_idx
            .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;
        let expected_dia = world.setups_state.expanded_workholding.cyl_diameter_mm;
        let fix = project.setups[0]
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
        (f_idx, expected_dia, spec.v_angle_deg)
    };

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("V-block clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("V-block setup inspect failed: {e}")))?;

    let seating = clr.vblock_readouts.first().ok_or_else(|| {
        StepError::Assertion("missing V-block readout in clearance report".into())
    })?;
    let fix_summary = insp
        .fixtures
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing resolved V-block fixture summary".into()))?;
    let fix_max_z = fix_summary
        .aabb_max_wcs
        .ok_or_else(|| StepError::Assertion("missing V-block fixture AABB max".into()))?[2];

    let r = 0.5 * expected_dia;
    let half_angle = (0.5 * v_angle_deg).to_radians();
    let expected_hc = r / half_angle.sin();
    let stock_max_z = insp.stock_aabb_max_wcs[2];

    world.record_observation(
        "vblock.seating_height_mm",
        format!(
            "{:.4} (expected {:.4}), contacts_walls={}",
            seating.stock_center_above_vertex_mm, expected_hc, seating.contacts_v_walls
        ),
    );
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
    if fix_max_z <= stock_max_z + 5.0 {
        return Err(StepError::Assertion(format!(
            "V-block overhead bridge clamp must extend above stock top {stock_max_z:.2} mm (got max.z={fix_max_z:.2} mm)"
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

fn when_add_low_profile_vise_step_jaws(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .take_project_doc()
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

    world.install_project(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    Ok(())
}

fn then_low_profile_vise_clamps_on_step_jaws_with_body(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let f_idx = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let f_idx = world
            .setups_state
            .expanded_workholding
            .added_fixture_idx
            .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;

        let fix = project.setups[0]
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
        f_idx
    };

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("vise clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("vise setup inspect failed: {e}")))?;

    let vise_ro = clr
        .vise_readouts
        .first()
        .ok_or_else(|| StepError::Assertion("missing vise readout in clearance report".into()))?;
    let fix_summary = insp
        .fixtures
        .get(f_idx)
        .ok_or_else(|| StepError::Assertion("missing resolved vise fixture summary".into()))?;
    let fix_min_z = fix_summary
        .aabb_min_wcs
        .ok_or_else(|| StepError::Assertion("missing vise fixture AABB min".into()))?[2];
    let fix_max_z = fix_summary
        .aabb_max_wcs
        .ok_or_else(|| StepError::Assertion("missing vise fixture AABB max".into()))?[2];
    let stock_min_z = insp.stock_aabb_min_wcs[2];

    world.record_observation(
        "low_profile_vise.grip_and_z_mm",
        format!(
            "grip={:.2}, fix_z=[{fix_min_z:.2}, {fix_max_z:.2}], stock_min_z={stock_min_z:.2}",
            vise_ro.jaw_engagement_height_mm
        ),
    );
    if (vise_ro.jaw_engagement_height_mm - 3.0).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "expected vise jaw engagement height 3.0 mm, got {:.3} mm",
            vise_ro.jaw_engagement_height_mm
        )));
    }
    if fix_min_z >= stock_min_z - 10.0 {
        return Err(StepError::Assertion(format!(
            "low-profile vise base body must extend beneath stock bottom {stock_min_z:.2} mm (got min.z={fix_min_z:.2} mm)"
        )));
    }
    if (fix_max_z - (stock_min_z + 3.0)).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "reversible step jaw top Z expected at {:.2} mm, got {fix_max_z:.2} mm",
            stock_min_z + 3.0
        )));
    }
    Ok(())
}

// ── Low-Profile Vise Jaw Opening Capacity Error ──────────────────────────────────────────────────

fn when_add_low_profile_vise_serrated(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .take_project_doc()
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

    world.install_project(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    Ok(())
}

pub(crate) fn then_validation_reports_jaw_opening_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
        .take_project_doc()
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

    world.install_project(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    world.setups_state.expanded_workholding.expected_parallels = Some(spec);
    world.cursor.sim_plan.encroaching_fixture_target =
        crate::context::EncroachingFixtureTarget::Parallels;
    Ok(())
}

/// Replaces Setup 0's operation with an encroaching pocket pass into the parallels so the
/// subsequent standard `When I run setup stock simulation` step exercises the normal simulation path.
pub(crate) fn configure_encroaching_parallels_pass(world: &mut BddWorld) -> Result<(), StepError> {
    world.driver_sim_results.clear();
    let [_, sy, _] = world.setups_state.expanded_workholding.stock_dims_xyz_mm;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let setup_id = project.setups[0].id.clone();
    project.setups[0].auto_avoid_fixtures_on_rapids = false;
    project.setups[0].operations.clear();

    let (tool_id, preset_id) = find_smallest_flat_endmill_with_preset(&project)?;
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
    project.sketches.push(sk);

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
    project.setups[0].operations.push(op);

    world.toolpath_cache.clear();
    let gen_out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files: None,
        setup_filter: Some(&setup_id),
        op_filter: None,
    })?;
    if !gen_out.errors.is_empty() {
        world.install_project(project);
        return Err(StepError::Execution(format!(
            "encroaching pass generation failed: {:?}",
            gen_out.errors
        )));
    }
    world.mark_driver_exercised();
    world.install_project(project);
    world.cursor.sim_plan.preferred_resolution = Some(SimResolution::Standard);
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
    Ok(())
}

fn then_parallels_elevate_stock_with_open_channel(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_height_mm = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let f_idx = world
            .setups_state
            .expanded_workholding
            .added_fixture_idx
            .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;
        let FixtureKind::ParallelsPair(spec) = &project.setups[0].fixtures[f_idx].kind else {
            return Err(StepError::Assertion(
                "expected ParallelsPair fixture".to_string(),
            ));
        };
        spec.parallel_height.value_mm
    };

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("parallels clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("parallels setup inspect failed: {e}")))?;
    let elev = clr.parallels_readouts.first().ok_or_else(|| {
        StepError::Assertion("missing parallels readout in SetupClearanceReport".into())
    })?;
    let stock_min_z = insp.stock_aabb_min_wcs[2];

    world.record_observation(
        "parallels.elevation_and_channel_mm",
        format!(
            "stock_bot={:.3}, clr={:.2}, channel={:.2}",
            elev.stock_bottom_z_wcs_mm, elev.through_cut_clearance_mm, elev.clear_channel_width_mm
        ),
    );
    if (elev.stock_bottom_z_wcs_mm - stock_min_z).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "parallels top face Z ({:.3}) must support stock bottom Z ({stock_min_z:.3})",
            elev.stock_bottom_z_wcs_mm
        )));
    }
    if elev.through_cut_clearance_mm < expected_height_mm - 1e-4 {
        return Err(StepError::Assertion(format!(
            "parallels through-cut clearance ({:.2} mm) below parallel height ({expected_height_mm:.2} mm)",
            elev.through_cut_clearance_mm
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

pub(crate) fn verify_encroaching_parallels_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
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

fn add_block123_with_orientation(
    world: &mut BddWorld,
    orientation: Block123Orientation,
) -> Result<(), StepError> {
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

    let mut project = world
        .take_project_doc()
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
    world.record_observation("block123_height_mm", format!("{:.2}", spec.height_mm()));

    world.install_project(project);
    world.setups_state.expanded_workholding.added_fixture_idx = Some(f_idx);
    world.setups_state.expanded_workholding.expected_block123 = Some(spec);
    Ok(())
}

fn given_block123_in_explicit_orientation(
    world: &mut BddWorld,
    choice: Block123OrientationChoice,
) -> Result<(), StepError> {
    add_block123_with_orientation(world, choice.to_cam_orientation())
}

fn when_add_block123_in_selected_orientation(world: &mut BddWorld) -> Result<(), StepError> {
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
    add_block123_with_orientation(world, orientation)
}

fn then_block123_matches_explicit_orientation_height(
    world: &mut BddWorld,
    choice: Block123OrientationChoice,
) -> Result<(), StepError> {
    let expected = world
        .setups_state
        .expanded_workholding
        .expected_block123
        .as_ref()
        .ok_or_else(|| StepError::MissingState("expected_block123".to_string()))?;
    if expected.orientation != choice.to_cam_orientation() {
        return Err(StepError::Assertion(format!(
            "expected 1-2-3 orientation {:?}, got {:?}",
            choice.to_cam_orientation(),
            expected.orientation
        )));
    }
    then_block123_matches_orientation_height(world)
}

fn then_block123_matches_orientation_height(world: &mut BddWorld) -> Result<(), StepError> {
    let f_idx = world
        .setups_state
        .expanded_workholding
        .added_fixture_idx
        .ok_or_else(|| StepError::MissingState("added_fixture_idx".to_string()))?;
    let expected = world
        .setups_state
        .expanded_workholding
        .expected_block123
        .clone()
        .ok_or_else(|| StepError::MissingState("expected_block123".to_string()))?;

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("1-2-3 block clearances query failed: {e}")))?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("1-2-3 block setup inspect failed: {e}")))?;
    let b123_ro = clr.block123_readouts.first().ok_or_else(|| {
        StepError::Assertion("missing block123 readout in clearance report".into())
    })?;
    let fix_summary = insp.fixtures.get(f_idx).ok_or_else(|| {
        StepError::Assertion("missing resolved 1-2-3 block fixture summary".into())
    })?;
    let fix_min_z = fix_summary
        .aabb_min_wcs
        .ok_or_else(|| StepError::Assertion("missing 1-2-3 block AABB min".into()))?[2];
    let fix_max_z = fix_summary
        .aabb_max_wcs
        .ok_or_else(|| StepError::Assertion("missing 1-2-3 block AABB max".into()))?[2];
    let stock_min_z = insp.stock_aabb_min_wcs[2];

    let resolved_h = fix_max_z - fix_min_z;
    let expected_h = expected.height_mm();
    world.record_observation(
        "block123.resolved_height_mm",
        format!(
            "readout={:.3}, aabb_h={resolved_h:.3}, expected={expected_h:.3}",
            b123_ro.height_mm
        ),
    );
    if (b123_ro.height_mm - expected_h).abs() > 1e-3 || (resolved_h - expected_h).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "1-2-3 block Z height mismatch for {:?}/{:?}: readout={:.3} mm, aabb={resolved_h:.3} mm, expected={expected_h:.3} mm",
            expected.standard, expected.orientation, b123_ro.height_mm
        )));
    }
    if (fix_max_z - stock_min_z).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "1-2-3 riser top Z ({fix_max_z:.3} mm) must seat against stock bottom Z ({stock_min_z:.3} mm)"
        )));
    }
    Ok(())
}

pub(crate) fn then_reloaded_project_preserves_block123(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
