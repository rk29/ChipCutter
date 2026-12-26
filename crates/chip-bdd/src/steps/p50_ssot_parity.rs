//! Phase 50 (`p50-m6`) 4-driver BDD steps for SSOT consolidation regression parity across:
//! - `behavior/simulation/tool_holder_envelope_parity.feature`
//! - `behavior/post/gcode_header_roundtrip_parity.feature`
//! - `behavior/setups/placement_and_rotary_bounds_parity.feature`
//! - `behavior/cam/cutter_defaults_and_parser_parity.feature`
//! - `behavior/project/catalog_limits_and_workholding_parity.feature`
//!
//! Routes 100% through `world.driver` (`BddDriver`) with zero direct GUI/crate bypasses and
//! records key observed values via `world.record_observation(...)` for failure diagnostics.

use std::collections::BTreeMap;

use chip_cad::load_model_bytes_cad_doc;
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, Contour2DParams, ContourCompensation, Deburr3DParams,
    DovetailMode, DovetailParams, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind,
    FixturePlatePin, FixturePlatePreset, GeometrySelectionItem, GridCoord, HeightReference,
    HeightSpec, Operation, OperationKind, OperationRotaryMode, Pencil3DParams, PinWcsZDatum,
    Pocket2DParams, PocketStrategyKind, Rotary2LinearParams, Rotary4AxisSimParams, RotaryAxisKind,
    RotaryDriveMode, SetupPartPlacement, SlotUndercutMode, SlotUndercutParams, StockAxis,
    StockConfig, StrategyParams, ThreadCutDirection, ThreadFormKind, ThreadHandedness,
    ThreadMillParams, UndercutEntryMode, WcsOriginMode,
};
use chip_cl::{WorkOffsetSlot, header_schema::HEADER_KEY_WCS_ZERO};
use chip_fixtures::sample_machined_plate_step;
use chip_math::{DVec2, DisplayUnit, MM_PER_INCH, ParamLength};
use chip_post::{PostOutputFile, PostUnits, clone_post_profile, resolve_post_profile};
use chip_project::{
    BackplotStockSpec, DiagnosticSeverity, ModelEntry, ModelRole, ProjectValidationReport,
    compute_sha256_hex,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimResolution, SimSeverity};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    builders::{
        geometry::{open_polyline, rect_ccw_polyline},
        tools::flat_endmill,
    },
    driver::{
        BackplotRunObservation, DriverBackplotRequest, DriverPostRequest, DriverSimResult,
        p50_types::{
            P50Block123DupObs, P50CoreOutcome, P50CoreRequest, P50ParamRejectOutcome,
            P50SampleCatalogObs, P50SecondPartImportObs,
        },
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        P50DefaultCutter, P50HolderBaseSimMode, P50HolderSimMode, P50InvalidParamKind,
        P50SpecialtyCutter, P50StepoverStrategy,
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Feature 1: Tool Holder Envelope Parity (CPU/GPU 6-backend + oriented 3+1) ────────────────
    reg.given_template(
        "a tall-walled-pocket 3D model with surrounding wall height {wall_height:VarNum} mm above stickout",
        given_tall_walled_pocket_model,
    );
    reg.given_param(
        "a setup configured for {mode:P50HolderBaseSimMode} stock simulation with a flat-endmill cutter",
        given_setup_for_holder_sim_mode,
    );
    reg.given(
        "an operation whose upper holder cone encroaches into the tall surrounding wall",
        given_operation_encroaching_upper_holder_cone,
    );
    reg.then_param(
        "{mode:P50HolderSimMode} stock simulation reports a critical holder-collision diagnostic",
        then_holder_sim_reports_critical_holder_collision,
    );
    reg.given_template(
        "a 4th-axis indexed setup with an overhead obstruction {extra_height:VarNum} mm above cutter stickout",
        given_4th_axis_indexed_setup_with_overhead_obstruction,
    );
    reg.given(
        "an indexed-3plus1 operation whose upper holder body contacts the overhead obstruction",
        given_indexed_3plus1_holder_body_operation,
    );

    // ── Feature 2: G-Code Header Schema & Lossless Backplot Round-Trips ──────────────────────────
    reg.given_template(
        "a 3-axis setup with a {cutter:P50SpecialtyCutter} cutter of diameter {dia:VarNum} mm",
        given_3axis_setup_with_specialty_cutter,
    );
    reg.given(
        "a compatible cutting operation with generated toolpaths",
        given_compatible_specialty_op_generated,
    );
    reg.when(
        "I run standalone G-code backplot verification on the posted program",
        when_run_backplot_on_posted_program,
    );
    reg.then_param(
        "the resolved backplot cutter has kind {cutter:P50SpecialtyCutter}",
        then_backplot_cutter_has_kind,
    );
    reg.then_template(
        "the resolved backplot cutter has cutting diameter {dia:VarNum} mm within 0.01 mm",
        then_backplot_cutter_has_diameter,
    );
    reg.given_template(
        "a 3-axis setup with fixed rectangular stock of {stock_x_in:VarNum} inches by {stock_y_in:VarNum} inches",
        given_3axis_setup_with_inch_stock,
    );
    reg.given(
        "an inch-output post-processor profile with generated toolpaths",
        given_inch_post_profile_with_generated_toolpaths,
    );
    reg.then_template(
        "standalone backplot extracts stock width {stock_x_in:VarNum} inches and depth {stock_y_in:VarNum} inches within 0.01 mm",
        then_backplot_extracts_inch_stock_dims,
    );
    reg.then(
        "standalone backplot extracts safe clearance and retract Z heights matching the posted inch header within 0.01 mm",
        then_backplot_extracts_inch_safe_z,
    );
    reg.given(
        "a 3-axis setup with a modular fixture plate and an anchored dowel datum pin",
        given_3axis_setup_with_plate_and_datum_pin,
    );
    reg.given(
        "a 2d-pocket operation with generated toolpaths",
        given_2d_pocket_with_generated_toolpaths,
    );
    reg.then(
        "the posted G-code header contains exactly 1 WCS Zero comment line",
        then_posted_header_has_single_wcs_zero_line,
    );
    reg.then(
        "standalone backplot preserves the datum-pin WCS Zero header description",
        then_backplot_preserves_datum_pin_wcs_zero,
    );

    // ── Feature 3: Explicit Multi-Part Placements Exclusion Parity ───────────────────────────────
    reg.given(
        "a multi-model project whose active setup has explicit part placements for the first model",
        given_multimodel_project_with_explicit_first_placement,
    );
    reg.when(
        "I import a second part model into the project",
        when_import_second_part_model,
    );
    reg.then(
        "effective setup part resolution marks the second part model as excluded",
        then_effective_resolution_marks_second_excluded,
    );
    reg.then(
        "the setup part placement list shows the second part model as excluded",
        then_placement_list_shows_second_excluded,
    );

    // ── Feature 4: Cutter Defaults & Unified CLI/MCP Domain Parsers ──────────────────────────────
    reg.when_template(
        "I add a default {cutter:P50DefaultCutter} cutter of diameter {dia:VarNum} mm",
        when_add_default_cutter,
    );
    reg.then_param(
        "the added project tool has cutter kind {cutter:P50DefaultCutter}",
        then_added_tool_has_cutter_kind,
    );
    reg.then_template(
        "the added project tool has cutting diameter {dia:VarNum} mm within 0.01 mm",
        then_added_tool_has_diameter,
    );
    reg.then(
        "tool validation accepts the added project tool with zero errors",
        then_tool_validation_accepts_added_tool,
    );
    reg.then_template(
        "the added project tool corner radius is strictly less than half of {micro_dia:VarNum} mm",
        then_added_micro_bull_nose_corner_radius_valid,
    );
    reg.given_param(
        "a setup containing a {strategy:P50StepoverStrategy} operation",
        given_setup_containing_stepover_strategy,
    );
    reg.when_template(
        "I set the operation stepover to {stepover:VarNum} mm",
        when_set_operation_stepover,
    );
    reg.then_template(
        "the {strategy:P50StepoverStrategy} operation records effective stepover {stepover:VarNum} mm within 0.01 mm",
        then_operation_records_effective_stepover,
    );
    reg.given(
        "a setup with a 2d-pocket operation",
        given_setup_with_2d_pocket_op,
    );
    reg.when_param(
        "I submit an invalid {input_kind:P50InvalidParamKind} parameter value",
        when_submit_invalid_param,
    );
    reg.then_template(
        "parameter validation rejects the invalid {input_kind:P50InvalidParamKind} input with a {error_kind:P50InvalidParamKind} parse error",
        then_param_validation_rejects_parse_error,
    );

    // ── Feature 5: Sample Catalog Slugs, Machine Limits, & Workholding Parity ────────────────────
    reg.when(
        "I query all canonical built-in sample slugs and legacy aliases",
        when_query_sample_catalog_slugs,
    );
    reg.then(
        "every gallery sample resolves to a unique canonical catalog entry with zero slug drift",
        then_gallery_samples_resolve_with_zero_drift,
    );
    reg.given(
        "a 3-axis setup whose toolpath exceeds machine X travel and maximum spindle RPM",
        given_setup_exceeding_machine_travel_and_rpm,
    );
    reg.given(
        "toolpaths have been generated and posted for the setup",
        given_toolpaths_generated_and_posted,
    );
    reg.when(
        "I run standalone G-code backplot verification against the same machine profile",
        when_run_backplot_against_same_machine,
    );
    reg.then(
        "project validation reports machine travel-limit and spindle-rpm-limit warnings",
        then_project_validation_reports_travel_and_rpm_warnings,
    );
    reg.then(
        "standalone backplot reports matching machine travel-limit and spindle-rpm-limit warnings",
        then_backplot_reports_matching_travel_and_rpm_warnings,
    );
    reg.when(
        "I duplicate the 1-2-3 setup block fixture",
        when_duplicate_block123_fixture,
    );
    reg.then(
        "the setup contains 2 setup-blocks-1-2-3 fixtures",
        then_setup_contains_two_block123_fixtures,
    );
    reg.then(
        "the duplicated 1-2-3 setup block is offset along X clear of the original block by at least 10 mm",
        then_duplicated_block123_offset_clear_by_10mm,
    );
    reg.given(
        "a 3-axis setup with a modular fixture plate",
        given_3axis_setup_with_modular_plate,
    );
    reg.when(
        "I add a fixture-plate clamp with an out-of-range nose overhang",
        when_add_out_of_range_plate_clamp,
    );
    reg.then(
        "project validation reports a fixture-clamp-overhang-out-of-range setup error",
        then_validation_reports_clamp_overhang_error,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Helpers
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn sample_plate_bytes_and_doc() -> Result<(Vec<u8>, chip_cad::CadDocument), StepError> {
    let text = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("generate sample machined plate STEP: {e}")))?;
    let bytes = text.into_bytes();
    let doc = load_model_bytes_cad_doc("p50_plate.step", &bytes, None)
        .map_err(|e| StepError::Execution(format!("load sample plate STEP: {e}")))?;
    Ok((bytes, doc))
}

fn attach_pure_2d_project(world: &mut BddWorld, name: &str) {
    let project = world.reset_contextual_project();
    project.project_name = name.to_string();
    let mut setup = chip_cam::Setup::new("p50_setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    project.setups.push(setup);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.set_active_setup(0);
}

fn attach_plate_project(world: &mut BddWorld, name: &str) -> Result<String, StepError> {
    let (bytes, doc) = sample_plate_bytes_and_doc()?;
    let sha256 = compute_sha256_hex(&bytes);
    let project = world.reset_contextual_project();
    project.project_name = name.to_string();
    let model_id = "p50_plate_model".to_string();
    project.models.push(ModelEntry {
        id: model_id.clone(),
        path: "p50_plate.step".to_string(),
        sha256,
        role: ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::default(),
    });
    let mut setup = chip_cam::Setup::new("p50_setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    project.setups.push(setup);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("p50_plate.step", bytes);
    world.set_active_setup(0);
    Ok(model_id)
}

fn make_flat_tool_with_preset(id: &str, tool_number: u32, dia_mm: f64, stickout_mm: f64) -> Tool {
    flat_endmill(id, tool_number, dia_mm)
        .name(format!("T{tool_number} {dia_mm:.2}mm Flat Endmill"))
        .flutes(3)
        .flute_length(12.0)
        .stickout(stickout_mm)
        .overall_length(60.0)
        .shank_diameter(dia_mm)
        .coolant(CoolantMode::Flood)
        .with_preset(CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "p50_al",
            name: "Aluminum",
            material: "Aluminum 6061",
            diameter_mm: dia_mm,
            flutes: 3,
            surface_speed_m_min: 140.0,
            chipload_mm_tooth: 0.02,
            default_stepdown_mm: 2.0,
            default_stepover_mm: dia_mm * 0.45,
            coolant_override: Some(CoolantMode::Flood),
        }))
        .build()
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 1: Unified Tool Holder Envelope Parity
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_tall_walled_pocket_model(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let wall_height = args.var_num("wall_height")?;
    attach_pure_2d_project(world, "P50 Holder Cone Parity");
    world.p50.holder_wall_height_above_stickout_mm = Some(wall_height);
    world.p50.holder_stickout_mm = Some(20.0);
    world.record_observation(
        "holder_wall_height_above_stickout_mm",
        format!("{wall_height:.3}"),
    );
    Ok(())
}

fn given_setup_for_holder_sim_mode(
    world: &mut BddWorld,
    mode: P50HolderBaseSimMode,
) -> Result<(), StepError> {
    let wall_height = world
        .p50
        .holder_wall_height_above_stickout_mm
        .unwrap_or(24.0);
    let stickout = world.p50.holder_stickout_mm.unwrap_or(20.0);
    let total_wall_z = stickout + wall_height; // 42..46 mm above tool tip

    let tool = make_flat_tool_with_preset("p50_holder_flat6", 1, 6.0, stickout);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.ensure_tool_embedded(&tool);

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations.clear();

    match mode {
        P50HolderBaseSimMode::TopDown25d | P50HolderBaseSimMode::Volumetric3d => {
            // Tall rectangular stock wall spans X in [0..22.4], Y in [-15..15], Z in [-5..total_wall_z].
            // With WCS origin at StockBoxPoint TOP_FRONT_LEFT (Wait: TOP_CENTER places stock in
            // X in [-11.2, +11.2], Z in [-total_wall_z-5, 0]).
            // We place WCS at StockBoxPoint(MIN_X, CENTER_Y, MAX_Z) so stock occupies
            // X in [0.0, 22.4], Y in [-15.0, 15.0], Z in [-(total_wall_z + 5.0), 0.0]!
            // Then a cutting pass at X = -12.6 mm, Z = -total_wall_z sits strictly 12.6 mm outside
            // the stock wall (> nut_radius 12.0 mm!) while the upper holder cone (R >= 13.2 mm at
            // dz = total_wall_z = 42..46 mm) encroaches into the wall at X = 0.0!
            setup.rotary.mode = RotaryDriveMode::Disabled3Axis;
            setup.stock = StockConfig::FixedBox {
                width_x: ParamLength::from_mm(22.4),
                depth_y: ParamLength::from_mm(30.0),
                height_z: ParamLength::from_mm(total_wall_z + 5.0),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::CenterZ,
            };
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27 {
                    x: chip_cam::AxisAnchor::Min,
                    y: chip_cam::AxisAnchor::Center,
                    z: chip_cam::AxisAnchor::Max,
                },
            };
        }
        P50HolderBaseSimMode::RotaryCylindrical => {
            // Cylindrical stock along X with outer radius R = total_wall_z (42..46 mm) and length 30 mm.
            // With WCS at StockBoxPoint(MIN_X, CENTER_Y, CENTER_Z), cylinder spans X in [0, 30],
            // centered on Y=0, Z=0 with radius R = total_wall_z!
            // A pass at X = -12.6 mm, Y = 0, Z = 0 has radial distance 12.6 mm from the cylinder
            // end face (> nut_radius 12.0 mm) while the cylinder top at Z = +R = total_wall_z hits
            // the upper holder cone (R_cone >= 13.2 mm > 12.6 mm)!
            setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
            setup.rotary.axis = RotaryAxisKind::XAxis;
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(2.0 * total_wall_z),
                length: ParamLength::from_mm(30.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27 {
                    x: chip_cam::AxisAnchor::Min,
                    y: chip_cam::AxisAnchor::Center,
                    z: chip_cam::AxisAnchor::Center,
                },
            };
        }
    }
    Ok(())
}

fn given_operation_encroaching_upper_holder_cone(world: &mut BddWorld) -> Result<(), StepError> {
    let wall_height = world
        .p50
        .holder_wall_height_above_stickout_mm
        .unwrap_or(24.0);
    let stickout = world.p50.holder_stickout_mm.unwrap_or(20.0);
    let total_wall_z = stickout + wall_height;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_id = project.setups[world.active_setup_idx].id.clone();
    let is_rotary = project.setups[world.active_setup_idx].rotary.is_enabled();

    let (line_pts, cut_z_from_wcs) = if is_rotary {
        // Rotary cylindrical: cylinder sits at X in [0..30], center Y=0, Z=0, radius = total_wall_z.
        // Pass at X = -12.6 mm, Y in [-3..3], Z = 0.0 mm puts upper cone into the cylinder end face.
        (vec![DVec2::new(-12.6, -2.0), DVec2::new(-12.6, 2.0)], 0.0)
    } else {
        // 3-axis wall: stock sits at X in [0..22.4], Y in [-15..15], Z in [-(total_wall_z+5)..0].
        // Pass at X = -12.6 mm, Y in [-4..4], Z = -total_wall_z puts upper cone into the X=0 wall.
        (
            vec![DVec2::new(-12.6, -4.0), DVec2::new(-12.6, 4.0)],
            -total_wall_z,
        )
    };

    let mut sk = SketchLayer::new("sk_p50_holder_cone", "Holder Cone Path", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::WcsOrigin,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_holder_line".to_string(),
        name: "Cone Pass".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&line_pts)),
    });
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_p50_holder_cone",
        "Upper Holder Cone Pass",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(ToolId("p50_holder_flat6".to_string()));
    op.preset_id = Some("p50_al".to_string());
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p50_holder_cone".to_string(),
        entity_id: "ent_holder_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, 10.0);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.heights.feed = HeightSpec::new(HeightReference::WcsOrigin, cut_z_from_wcs + 2.0);
    op.heights.top = HeightSpec::new(HeightReference::WcsOrigin, cut_z_from_wcs + 0.5);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, cut_z_from_wcs);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
        compensation: ContourCompensation::CenterOff,
        ..Contour2DParams::default()
    }));
    project.setups[world.active_setup_idx].operations.push(op);
    Ok(())
}

fn given_4th_axis_indexed_setup_with_overhead_obstruction(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let extra_height = args.var_num("extra_height")?;
    let stickout = 20.0_f64;
    attach_pure_2d_project(world, "P50 Indexed 3+1 Unbounded Holder");
    world.p50.indexed_extra_height_mm = Some(extra_height);
    world.p50.holder_stickout_mm = Some(stickout);
    world.record_observation("indexed_extra_height_mm", format!("{extra_height:.3}"));

    let tool = make_flat_tool_with_preset("p50_idx_flat6", 1, 6.0, stickout);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.ensure_tool_embedded(&tool);

    // Indexed 4th-axis setup rotated A = 37 deg (non-cardinal -> exercises oriented Tri-Dexel!).
    // In workpiece WCS, the spindle axis points along rotate(+Z, -37 deg around X) = (0, sin 37°, cos 37°).
    // At axial distance `h = stickout + extra_height` (65..85 mm above tip), the spindle centerline
    // passes through `(0, h * sin 37°, h * cos 37°)`.
    // We place a FixedBox stock block covering X in [13.2, 26.0] (strictly > nut_r = 12.0 mm,
    // strictly < body_r = 15.0 mm!), Y in [cy - 6, cy + 6], Z in [cz - 6, cz + 6] by aligning
    // WCS origin relative to the stock center!
    let rot_rad = 37.0_f64.to_radians();
    let h = stickout + extra_height;
    let cy = h * rot_rad.sin();
    let cz = h * rot_rad.cos();

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    // Box stock spans X in [0..14], Y in [-8..8], Z in [-8..8] around stock center, then WCS origin
    // is offset so in WCS the stock box sits at X in [13.2..27.2], Y in [cy-8..cy+8], Z in [cz-8..cz+8].
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(14.0),
        depth_y: ParamLength::from_mm(16.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    // Shift WCS origin by (-20.2, -cy, -cz) relative to stock center -> stock center is at (+20.2, +cy, +cz) in WCS!
    // Thus stock X spans [20.2 - 7.0, 20.2 + 7.0] = [13.2, 27.2] mm!
    setup.wcs.additional_offset_wcs = [
        ParamLength::from_mm(-20.2),
        ParamLength::from_mm(-cy),
        ParamLength::from_mm(-cz),
    ];
    Ok(())
}

fn given_indexed_3plus1_holder_body_operation(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_id = project.setups[world.active_setup_idx].id.clone();

    let mut sk = SketchLayer::new("sk_p50_idx_body", "Indexed Body Pass", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::WcsOrigin,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_idx_line".to_string(),
        name: "Indexed Pass".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(0.0, -1.0),
            DVec2::new(0.0, 1.0),
        ])),
    });
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_p50_idx_holder",
        "Indexed 3+1 Holder Body Pass",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(ToolId("p50_idx_flat6".to_string()));
    op.preset_id = Some("p50_al".to_string());
    op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 37.0 };
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p50_idx_body".to_string(),
        entity_id: "ent_idx_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.clearance = HeightSpec::new(HeightReference::WcsOrigin, 15.0);
    op.heights.retract = HeightSpec::new(HeightReference::WcsOrigin, 8.0);
    op.heights.feed = HeightSpec::new(HeightReference::WcsOrigin, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::WcsOrigin, 0.5);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
        compensation: ContourCompensation::CenterOff,
        ..Contour2DParams::default()
    }));
    project.setups[world.active_setup_idx].operations.push(op);
    Ok(())
}

/// Verifies `sim` contains at least one `CriticalError` `HolderCollision` diagnostic with
/// positive finite excess penetration. Exposed publicly for negative unit testing.
pub fn verify_sim_reports_critical_holder_collision(
    sim: Option<&DriverSimResult>,
    mode: P50HolderSimMode,
) -> Result<(), StepError> {
    let sim =
        sim.ok_or_else(|| StepError::MissingState(format!("simulation result for {mode:?}")))?;
    let found = sim.diagnostics.iter().any(|d| {
        d.kind == SimIssueKind::HolderCollision
            && d.severity == SimSeverity::CriticalError
            && d.max_excess_mm.is_finite()
            && d.max_excess_mm > 0.0
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "{mode:?} stock simulation did not report a critical HolderCollision diagnostic (diagnostics: {:?})",
            sim.diagnostics
        )));
    }
    Ok(())
}

fn then_holder_sim_reports_critical_holder_collision(
    world: &mut BddWorld,
    mode: P50HolderSimMode,
) -> Result<(), StepError> {
    let sim = match mode {
        P50HolderSimMode::TopDown25d => world.simulation.p44_m4.last_heightmap_setup_sim.as_ref(),
        P50HolderSimMode::GpuTopDown25d => world.simulation.p44_m4.gpu_heightfield_sim.as_ref(),
        P50HolderSimMode::Volumetric3d => world.simulation.p44_m4.cpu_volumetric_sim.as_ref(),
        P50HolderSimMode::GpuVolumetric3d => world.simulation.p44_m4.gpu_volumetric_sim.as_ref(),
        P50HolderSimMode::RotaryCylindrical => world.simulation.p44_m4.cpu_rotary_sim.as_ref(),
        P50HolderSimMode::GpuRotaryCylindrical => world.simulation.p44_m4.gpu_rotary_sim.as_ref(),
    };
    verify_sim_reports_critical_holder_collision(sim, mode)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 2: Canonical G-Code Structured Header Schema & Lossless Backplot Round-Trips
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_3axis_setup_with_specialty_cutter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let cutter: P50SpecialtyCutter = args.param("cutter")?;
    let dia = args.var_num("dia")?;
    if matches!(cutter, P50SpecialtyCutter::LollipopCutter) {
        let _ = attach_plate_project(world, "P50 Header Roundtrip")?;
    } else {
        attach_pure_2d_project(world, "P50 Header Roundtrip");
    }

    let kind = cutter.to_cutter_kind();
    let geometry = CutterGeometry::default_for_kind(kind, dia);
    let stickout = geometry.default_stickout_length_mm();
    let mut tool = Tool {
        id: ToolId("p50_spec_tool".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: format!("T1 {:.2}mm {}", dia, kind.label()),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: stickout,
        geometry,
        presets: Vec::new(),
    };
    let preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
        id: "p50_spec_al",
        name: "Aluminum",
        material: "Aluminum 6061",
        diameter_mm: dia,
        flutes: 3,
        surface_speed_m_min: 120.0,
        chipload_mm_tooth: 0.02,
        default_stepdown_mm: 1.5,
        default_stepover_mm: dia * 0.35,
        coolant_override: Some(CoolantMode::Flood),
    });
    tool.presets.push(preset);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.ensure_tool_embedded(&tool);
    let setup = &mut project.setups[world.active_setup_idx];
    setup.stock = match cutter {
        P50SpecialtyCutter::ThreadMill => StockConfig::FixedCylinder {
            axis: StockAxis::Z,
            diameter: ParamLength::from_mm(dia + 8.0),
            length: ParamLength::from_mm(20.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        },
        P50SpecialtyCutter::SlotMill | P50SpecialtyCutter::DovetailCutter => {
            StockConfig::FixedBox {
                width_x: ParamLength::from_mm(40.0),
                depth_y: ParamLength::from_mm(40.0),
                height_z: ParamLength::from_mm(20.0),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::CenterZ,
            }
        }
        P50SpecialtyCutter::LollipopCutter => StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        },
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    world.p50.specialty_cutter = Some(cutter);
    world.record_observation("specialty_cutter_kind", kind.label());
    world.record_observation("specialty_cutter_dia_mm", format!("{dia:.4}"));
    Ok(())
}

fn given_compatible_specialty_op_generated(world: &mut BddWorld) -> Result<(), StepError> {
    let cutter = world
        .p50
        .specialty_cutter
        .ok_or_else(|| StepError::MissingState("p50.specialty_cutter".to_string()))?;

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let tool = project
            .tool(&ToolId("p50_spec_tool".to_string()))
            .cloned()
            .ok_or_else(|| StepError::MissingState("p50_spec_tool".to_string()))?;
        let dia = tool.geometry.cutting_diameter_mm();
        let setup_id = project.setups[world.active_setup_idx].id.clone();

        let op = match cutter {
            P50SpecialtyCutter::ThreadMill => {
                let mut sk = SketchLayer::new("sk_p50_tm", "Thread Boss", setup_id.clone());
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk.entities.push(SketchEntityEntry {
                    id: "ent_tm_circle".to_string(),
                    name: "Boss Circle".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(dia + 8.0),
                    ),
                });
                sk.rebuild_regions(None);
                let reg_id = sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
                    StepError::Execution("thread mill sketch region missing".into())
                })?;
                project.sketches.push(sk);

                let pitch = match tool.geometry {
                    CutterGeometry::ThreadMill { pitch_mm, .. } => pitch_mm,
                    _ => 1.5,
                };
                let mut op =
                    Operation::new("op_p50_tm", "Thread Mill Pass", OperationKind::ThreadMill);
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.selections = vec![GeometrySelectionItem::SketchRegion {
                    sketch_id: "sk_p50_tm".to_string(),
                    region_id: reg_id,
                }];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(pitch * 3.0));
                op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
                    form: ThreadFormKind::ExternalBoss,
                    handedness: ThreadHandedness::RightHand,
                    cut_direction: ThreadCutDirection::Climb,
                    major_diameter: ParamLength::from_mm(dia + 8.0),
                    pitch: ParamLength::from_mm(pitch),
                    ..ThreadMillParams::default()
                }));
                op
            }
            P50SpecialtyCutter::LollipopCutter => {
                let mut op = Operation::new(
                    "op_p50_lolli",
                    "3D Deburr Lollipop",
                    OperationKind::Deburr3D,
                );
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams::default()));
                op
            }
            P50SpecialtyCutter::SlotMill => {
                let (neck_d, cut_h) = match tool.geometry {
                    CutterGeometry::SlotMill {
                        neck_diameter_mm,
                        cutting_thickness_mm,
                        ..
                    } => (neck_diameter_mm, cutting_thickness_mm),
                    _ => (dia * 0.5, 2.0),
                };
                let throat_w = (neck_d + 3.0).max(5.0);
                let bottom_z = -(cut_h + 4.0);

                // Pre-clear the central throat channel with T2 flat endmill so CLI pre-post
                // stock verification confirms zero neck rubs while T1 remains the SlotMill.
                let clear_dia = (throat_w * 0.45).clamp(2.0, 4.0);
                let clear_tool = make_flat_tool_with_preset("p50_throat_clear", 2, clear_dia, 28.0);
                project.ensure_tool_embedded(&clear_tool);

                let mut sk_clr =
                    SketchLayer::new("sk_p50_slot_clr", "Throat Channel", setup_id.clone());
                sk_clr.anchor = SketchAnchor::SetupXy {
                    setup_id: setup_id.clone(),
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk_clr.entities.push(SketchEntityEntry {
                    id: "ent_slot_clr".to_string(),
                    name: "Throat Rect".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(rect_ccw_polyline(
                        -26.0,
                        -0.5 * throat_w,
                        26.0,
                        0.5 * throat_w,
                    )),
                });
                sk_clr.rebuild_regions(None);
                let clr_reg = sk_clr
                    .regions
                    .first()
                    .map(|r| r.id.clone())
                    .ok_or_else(|| StepError::Execution("slot throat region missing".into()))?;
                project.sketches.push(sk_clr);

                let mut clr_op =
                    Operation::new("op_p50_slot_clr", "Clear Throat", OperationKind::Pocket2D);
                clr_op.tool_id = Some(clear_tool.id);
                clr_op.preset_id = Some("p50_al".to_string());
                clr_op.selections = vec![GeometrySelectionItem::SketchRegion {
                    sketch_id: "sk_p50_slot_clr".to_string(),
                    region_id: clr_reg,
                }];
                clr_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                clr_op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.5);
                clr_op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
                project.setups[world.active_setup_idx]
                    .operations
                    .push(clr_op);

                let mut sk = SketchLayer::new("sk_p50_slot", "Slot Path", setup_id.clone());
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk.entities.push(SketchEntityEntry {
                    id: "ent_slot_axis".to_string(),
                    name: "Slot Axis".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(open_polyline(&[
                        DVec2::new(-36.0, 0.0),
                        DVec2::new(36.0, 0.0),
                    ])),
                });
                project.sketches.push(sk);

                let mut op =
                    Operation::new("op_p50_slot", "Slot Undercut", OperationKind::SlotUndercut);
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.selections = vec![GeometrySelectionItem::SketchEntity {
                    sketch_id: "sk_p50_slot".to_string(),
                    entity_id: "ent_slot_axis".to_string(),
                    reverse: false,
                    side_flip: false,
                }];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
                op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
                    mode: SlotUndercutMode::TSlot,
                    throat_width: ParamLength::from_mm(throat_w),
                    slot_width: ParamLength::from_mm(dia + 2.0),
                    slot_height: ParamLength::from_mm(cut_h + 1.0),
                    entry_mode: UndercutEntryMode::OpenEnd,
                    ..SlotUndercutParams::default()
                }));
                op
            }
            P50SpecialtyCutter::DovetailCutter => {
                let cut_h = match tool.geometry {
                    CutterGeometry::DovetailCutter {
                        cutting_height_mm, ..
                    } => cutting_height_mm,
                    _ => 4.0,
                };
                let target_depth = (cut_h * 0.75).max(1.0);
                let throat_w = dia + 4.0;
                let bottom_z = -(target_depth + 1.5);

                // Pre-clear the central throat channel with T2 flat endmill so CLI pre-post
                // stock verification confirms zero neck rubs while T1 remains the DovetailCutter.
                let clear_dia = (throat_w * 0.4).clamp(3.0, 6.0);
                let clear_tool = make_flat_tool_with_preset("p50_dove_clear", 2, clear_dia, 28.0);
                project.ensure_tool_embedded(&clear_tool);

                let mut sk_clr =
                    SketchLayer::new("sk_p50_dove_clr", "Dovetail Throat", setup_id.clone());
                sk_clr.anchor = SketchAnchor::SetupXy {
                    setup_id: setup_id.clone(),
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk_clr.entities.push(SketchEntityEntry {
                    id: "ent_dove_clr".to_string(),
                    name: "Dovetail Throat Rect".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(rect_ccw_polyline(
                        -26.0,
                        -0.5 * throat_w,
                        26.0,
                        0.5 * throat_w,
                    )),
                });
                sk_clr.rebuild_regions(None);
                let clr_reg = sk_clr
                    .regions
                    .first()
                    .map(|r| r.id.clone())
                    .ok_or_else(|| StepError::Execution("dovetail throat region missing".into()))?;
                project.sketches.push(sk_clr);

                let mut clr_op =
                    Operation::new("op_p50_dove_clr", "Clear Throat", OperationKind::Pocket2D);
                clr_op.tool_id = Some(clear_tool.id);
                clr_op.preset_id = Some("p50_al".to_string());
                clr_op.selections = vec![GeometrySelectionItem::SketchRegion {
                    sketch_id: "sk_p50_dove_clr".to_string(),
                    region_id: clr_reg,
                }];
                clr_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                clr_op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z - 0.5);
                clr_op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
                project.setups[world.active_setup_idx]
                    .operations
                    .push(clr_op);

                let mut sk = SketchLayer::new("sk_p50_dove", "Dovetail Path", setup_id.clone());
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                sk.entities.push(SketchEntityEntry {
                    id: "ent_dove_axis".to_string(),
                    name: "Dovetail Axis".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_polyline(open_polyline(&[
                        DVec2::new(-36.0, 0.0),
                        DVec2::new(36.0, 0.0),
                    ])),
                });
                project.sketches.push(sk);

                let mut op =
                    Operation::new("op_p50_dove", "Dovetail Slot", OperationKind::Dovetail);
                op.tool_id = Some(tool.id.clone());
                op.preset_id = Some("p50_spec_al".to_string());
                op.selections = vec![GeometrySelectionItem::SketchEntity {
                    sketch_id: "sk_p50_dove".to_string(),
                    entity_id: "ent_dove_axis".to_string(),
                    reverse: false,
                    side_flip: false,
                }];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, bottom_z);
                op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                    mode: DovetailMode::InternalSlot,
                    top_throat_width: ParamLength::from_mm(throat_w),
                    dovetail_depth: ParamLength::from_mm(target_depth),
                    entry_mode: UndercutEntryMode::OpenEnd,
                    ..DovetailParams::default()
                }));
                op
            }
        };
        project.setups[world.active_setup_idx].operations.push(op);
    }

    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "specialty cutter toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

fn when_run_backplot_on_posted_program(world: &mut BddWorld) -> Result<(), StepError> {
    let posted = world
        .posted_files
        .iter()
        .find(|f| f.tool_numbers.contains(&1))
        .or_else(|| world.posted_files.first())
        .ok_or_else(|| StepError::MissingState("posted G-code file".to_string()))?
        .clone();
    let empty_overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: &posted.filename,
            gcode_text: &posted.content,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: BackplotStockSpec::default(),
            machine_id: None,
            target_stl_bytes: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    if let Some(detail) = obs.resolved_tool_details.values().next() {
        world.record_observation("backplot_tool_kind", &detail.kind);
        world.record_observation("backplot_tool_dia_mm", format!("{:.4}", detail.diameter_mm));
    }
    world.record_observation(
        "backplot_stock_size_mm",
        format!(
            "{:.3}x{:.3}x{:.3}",
            obs.stock_size_mm[0], obs.stock_size_mm[1], obs.stock_size_mm[2]
        ),
    );
    world.record_observation(
        "backplot_wcs_origin_hint",
        format!("{:?}", obs.header_wcs_origin_hint),
    );
    world.p50.posted_backplot_obs = Some(obs);
    Ok(())
}

/// Verifies the primary resolved backplot tool has cutter kind matching `expected`.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_cutter_kind(
    obs: &BackplotRunObservation,
    expected: P50SpecialtyCutter,
) -> Result<(), StepError> {
    let detail = obs
        .resolved_tool_details
        .get(&1)
        .or_else(|| obs.resolved_tool_details.values().next())
        .ok_or_else(|| StepError::Assertion("backplot resolved zero tools".to_string()))?;
    let expected_label = expected.to_cutter_kind().label();
    if detail.kind != expected_label {
        return Err(StepError::Assertion(format!(
            "expected resolved backplot cutter kind '{expected_label}', got '{}'",
            detail.kind
        )));
    }
    Ok(())
}

/// Verifies the primary resolved backplot tool cutting diameter matches `expected_dia_mm` within 0.01 mm.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_cutter_diameter(
    obs: &BackplotRunObservation,
    expected_dia_mm: f64,
) -> Result<(), StepError> {
    let detail = obs
        .resolved_tool_details
        .get(&1)
        .or_else(|| obs.resolved_tool_details.values().next())
        .ok_or_else(|| StepError::Assertion("backplot resolved zero tools".to_string()))?;
    if !detail.diameter_mm.is_finite() || (detail.diameter_mm - expected_dia_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "resolved backplot cutter diameter {:.4} mm deviates from expected {expected_dia_mm:.4} mm (> 0.01 mm)",
            detail.diameter_mm
        )));
    }
    Ok(())
}

fn then_backplot_cutter_has_kind(
    world: &mut BddWorld,
    cutter: P50SpecialtyCutter,
) -> Result<(), StepError> {
    let obs = world
        .p50
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_cutter_kind(obs, cutter)
}

fn then_backplot_cutter_has_diameter(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let obs = world
        .p50
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_cutter_diameter(obs, dia)
}

fn given_3axis_setup_with_inch_stock(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stock_x_in = args.var_num("stock_x_in")?;
    let stock_y_in = args.var_num("stock_y_in")?;
    attach_pure_2d_project(world, "P50 Inch Header Roundtrip");

    let tool = make_flat_tool_with_preset("p50_inch_flat6", 1, 6.0, 24.0);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.display_units = DisplayUnit::Inch;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[world.active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x_in * MM_PER_INCH),
        depth_y: ParamLength::from_mm(stock_y_in * MM_PER_INCH),
        height_z: ParamLength::from_mm(0.75 * MM_PER_INCH),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    world.record_observation(
        "inch_stock_x_mm",
        format!("{:.4}", stock_x_in * MM_PER_INCH),
    );
    world.record_observation(
        "inch_stock_y_mm",
        format!("{:.4}", stock_y_in * MM_PER_INCH),
    );
    Ok(())
}

fn given_inch_post_profile_with_generated_toolpaths(world: &mut BddWorld) -> Result<(), StepError> {
    let base = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl post profile: {e}")))?;
    let mut inch_profile = clone_post_profile(&base, "p50_grbl_inch", "P50 GRBL Inch")
        .map_err(|e| StepError::Execution(format!("clone inch post profile: {e}")))?;
    inch_profile.units = PostUnits::Inch;
    inch_profile.coord_decimals = 4;

    // Setup default Safe Z planes resolve to StockTop + 10.0 mm (clearance) and StockTop + 5.0 mm
    // (retract), emitted in inches (`0.3937 in`, `0.1969 in`) in the posted header.
    let clearance_z_mm = 10.0;
    let retract_z_mm = 5.0;
    world.p50.inch_post_profile = Some(inch_profile);
    world.p50.expected_safe_clearance_z_mm = Some(clearance_z_mm);
    world.p50.expected_safe_retract_z_mm = Some(retract_z_mm);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup_id = project.setups[world.active_setup_idx].id.clone();
        let mut sk = SketchLayer::new("sk_p50_inch_pkt", "Inch Pocket", setup_id.clone());
        sk.anchor = SketchAnchor::SetupXy {
            setup_id,
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        sk.entities.push(SketchEntityEntry {
            id: "ent_inch_rect".to_string(),
            name: "Inch Pocket".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_polyline(rect_ccw_polyline(-12.0, -10.0, 12.0, 10.0)),
        });
        sk.rebuild_regions(None);
        let reg_id = sk
            .regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::Execution("inch pocket sketch region missing".into()))?;
        project.sketches.push(sk);

        let mut op = Operation::new("op_p50_inch_pkt", "Inch Pocket", OperationKind::Pocket2D);
        op.tool_id = Some(ToolId("p50_inch_flat6".to_string()));
        op.preset_id = Some("p50_al".to_string());
        op.selections = vec![GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_p50_inch_pkt".to_string(),
            region_id: reg_id,
        }];
        op.heights.clearance = HeightSpec::new(HeightReference::StockTop, clearance_z_mm);
        op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z_mm);
        op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
        project.setups[world.active_setup_idx].operations.push(op);
    }

    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "inch program toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

/// Verifies extracted stock width and depth match `stock_x_in` / `stock_y_in` (converted once to mm)
/// within `0.01 mm` (catching any 25.4x double-scaling defect). Exposed publicly for negative tests.
pub fn verify_backplot_inch_stock_dims(
    obs: &BackplotRunObservation,
    stock_x_in: f64,
    stock_y_in: f64,
) -> Result<(), StepError> {
    let exp_x_mm = stock_x_in * MM_PER_INCH;
    let exp_y_mm = stock_y_in * MM_PER_INCH;
    let act_x = obs.stock_size_mm[0];
    let act_y = obs.stock_size_mm[1];
    if !act_x.is_finite() || (act_x - exp_x_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot inch stock width {act_x:.4} mm deviates from expected {exp_x_mm:.4} mm ({stock_x_in:.4} in)"
        )));
    }
    if !act_y.is_finite() || (act_y - exp_y_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot inch stock depth {act_y:.4} mm deviates from expected {exp_y_mm:.4} mm ({stock_y_in:.4} in)"
        )));
    }
    Ok(())
}

/// Verifies extracted safe clearance & retract Z heights match expected canonical `mm` values
/// within `0.01 mm` (catching any inch double-scaling). Exposed publicly for negative tests.
pub fn verify_backplot_inch_safe_z(
    obs: &BackplotRunObservation,
    expected_clearance_mm: f64,
    expected_retract_mm: f64,
) -> Result<(), StepError> {
    let actual_clr = obs.header_safe_clearance_z_mm.ok_or_else(|| {
        StepError::Assertion(
            "backplot did not extract safe_clearance_z_mm from posted header".into(),
        )
    })?;
    let actual_ret = obs.header_safe_retract_z_mm.ok_or_else(|| {
        StepError::Assertion("backplot did not extract safe_retract_z_mm from posted header".into())
    })?;
    if !actual_clr.is_finite() || (actual_clr - expected_clearance_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot safe clearance Z {actual_clr:.4} mm deviates from expected {expected_clearance_mm:.4} mm"
        )));
    }
    if !actual_ret.is_finite() || (actual_ret - expected_retract_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "backplot safe retract Z {actual_ret:.4} mm deviates from expected {expected_retract_mm:.4} mm"
        )));
    }
    Ok(())
}

fn then_backplot_extracts_inch_stock_dims(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let stock_x_in = args.var_num("stock_x_in")?;
    let stock_y_in = args.var_num("stock_y_in")?;
    let obs = world
        .p50
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_inch_stock_dims(obs, stock_x_in, stock_y_in)
}

fn then_backplot_extracts_inch_safe_z(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p50
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    let exp_clr = world
        .p50
        .expected_safe_clearance_z_mm
        .ok_or_else(|| StepError::MissingState("p50.expected_safe_clearance_z_mm".to_string()))?;
    let exp_ret = world
        .p50
        .expected_safe_retract_z_mm
        .ok_or_else(|| StepError::MissingState("p50.expected_safe_retract_z_mm".to_string()))?;
    verify_backplot_inch_safe_z(obs, exp_clr, exp_ret)
}

fn given_3axis_setup_with_plate_and_datum_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Datum Pin Header")?;
    let tool = make_flat_tool_with_preset("p50_pin_flat6", 1, 6.0, 24.0);
    let pin_name = "Datum Dowel Pin A".to_string();

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[world.active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    let mut plate = FixtureBody::default_fixture_plate(
        "p50_plate_fix",
        "Modular Fixture Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    let pin_id = "p50_datum_pin_1".to_string();
    if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
        pins.push(FixturePlatePin {
            id: pin_id.clone(),
            name: pin_name.clone(),
            grid: GridCoord { col: 0, row: 0 },
            diameter: ParamLength::from_mm(6.0),
            protrusion: ParamLength::from_mm(12.0),
            is_reference_datum: true,
        });
    }
    setup.fixtures.push(plate);
    setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "p50_plate_fix".to_string(),
        pin_id,
        z_datum: PinWcsZDatum::StockTop,
    };
    world.p50.expected_datum_pin_name = Some(pin_name);
    Ok(())
}

fn given_2d_pocket_with_generated_toolpaths(world: &mut BddWorld) -> Result<(), StepError> {
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup_id = project.setups[world.active_setup_idx].id.clone();
        let mut sk = SketchLayer::new("sk_p50_pin_pkt", "Datum Pocket", setup_id.clone());
        sk.anchor = SketchAnchor::SetupXy {
            setup_id,
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        sk.entities.push(SketchEntityEntry {
            id: "ent_pin_rect".to_string(),
            name: "Datum Pocket Rect".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_polyline(rect_ccw_polyline(-12.0, -10.0, 12.0, 10.0)),
        });
        sk.rebuild_regions(None);
        let reg_id = sk
            .regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::Execution("datum pocket sketch region missing".into()))?;
        project.sketches.push(sk);

        let mut op = Operation::new("op_p50_pin_pkt", "Datum Pocket", OperationKind::Pocket2D);
        op.tool_id = Some(ToolId("p50_pin_flat6".to_string()));
        op.preset_id = Some("p50_al".to_string());
        op.selections = vec![GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_p50_pin_pkt".to_string(),
            region_id: reg_id,
        }];
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
        project.setups[world.active_setup_idx].operations.push(op);
    }

    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "datum-pin pocket toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

/// Verifies posted G-code contains exactly 1 `"WCS Zero:"` header comment line (catching duplicate
/// datum-pin WCS header emission). Exposed publicly for negative unit testing.
pub fn verify_single_wcs_zero_header_line(files: &[PostOutputFile]) -> Result<(), StepError> {
    let file = files
        .first()
        .ok_or_else(|| StepError::Assertion("no posted G-code file present".to_string()))?;
    let wcs_lines: Vec<&str> = file
        .content
        .lines()
        .filter(|l| l.contains(HEADER_KEY_WCS_ZERO))
        .collect();
    if wcs_lines.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected exactly 1 '{}' header line, found {}: {:?}",
            HEADER_KEY_WCS_ZERO,
            wcs_lines.len(),
            wcs_lines
        )));
    }
    Ok(())
}

/// Verifies standalone backplot preserved the datum-pin `"WCS Zero:"` header description.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_preserves_datum_pin_wcs(
    obs: &BackplotRunObservation,
    expected_pin_name: &str,
) -> Result<(), StepError> {
    let hint = obs.header_wcs_origin_hint.as_deref().ok_or_else(|| {
        StepError::Assertion("backplot did not preserve WCS Zero header description".to_string())
    })?;
    let low = hint.to_ascii_lowercase();
    if !hint.contains(expected_pin_name) && !low.contains("pin") && !low.contains("datum") {
        return Err(StepError::Assertion(format!(
            "backplot WCS Zero header '{hint}' did not preserve datum pin '{expected_pin_name}'"
        )));
    }
    Ok(())
}

fn then_posted_header_has_single_wcs_zero_line(world: &mut BddWorld) -> Result<(), StepError> {
    verify_single_wcs_zero_header_line(&world.posted_files)
}

fn then_backplot_preserves_datum_pin_wcs_zero(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p50
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    let pin_name = world
        .p50
        .expected_datum_pin_name
        .as_deref()
        .unwrap_or("Datum Dowel Pin");
    verify_backplot_preserves_datum_pin_wcs(obs, pin_name)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 3: Explicit Multi-Part Placements Exclusion Parity
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_multimodel_project_with_explicit_first_placement(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let first_id = attach_plate_project(world, "P50 Explicit Multi-Model")?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = &mut project.setups[world.active_setup_idx];
    setup.part_placements = vec![SetupPartPlacement::new(first_id)];
    world.p50.second_part_import = None;
    Ok(())
}

fn when_import_second_part_model(world: &mut BddWorld) -> Result<(), StepError> {
    let (step_bytes, _) = sample_plate_bytes_and_doc()?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::ImportSecondPartModel {
            file_name: "p50_second_part.step".to_string(),
            step_bytes: step_bytes.clone(),
        },
    )?;
    world.mark_driver_exercised();
    world.register_model_bytes("p50_second_part.step", step_bytes);
    match outcome {
        P50CoreOutcome::SecondPartImported(obs) => {
            world.record_observation("second_model_id", &obs.second_model_id);
            world.record_observation(
                "second_model_effective_included",
                format!("{:?}", obs.effective_included),
            );
            world.record_observation(
                "second_model_list_included",
                format!("{:?}", obs.placement_list_included),
            );
            world.p50.second_part_import = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for ImportSecondPartModel: {other:?}"
        ))),
    }
}

/// Verifies `effective_setup_part_placements` marks the newly imported second part model as excluded.
/// Exposed publicly for negative unit testing.
pub fn verify_second_part_effective_excluded(
    obs: &P50SecondPartImportObs,
) -> Result<(), StepError> {
    if obs.effective_included != Some(false) {
        return Err(StepError::Assertion(format!(
            "expected effective setup part resolution for '{}' to be Some(false) (excluded), got {:?}",
            obs.second_model_id, obs.effective_included
        )));
    }
    Ok(())
}

/// Verifies the setup part placement list shows the newly imported second part model as excluded.
/// Exposed publicly for negative unit testing.
pub fn verify_second_part_placement_list_excluded(
    obs: &P50SecondPartImportObs,
) -> Result<(), StepError> {
    if obs.placement_list_included != Some(false) {
        return Err(StepError::Assertion(format!(
            "expected setup part placement list for '{}' to show Some(false) (excluded), got {:?}",
            obs.second_model_id, obs.placement_list_included
        )));
    }
    Ok(())
}

fn then_effective_resolution_marks_second_excluded(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p50
        .second_part_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.second_part_import".to_string()))?;
    verify_second_part_effective_excluded(obs)
}

fn then_placement_list_shows_second_excluded(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p50
        .second_part_import
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.second_part_import".to_string()))?;
    verify_second_part_placement_list_excluded(obs)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 4: Canonical Cutter Defaults & Unified CLI/MCP Domain Parsers
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn when_add_default_cutter(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let cutter: P50DefaultCutter = args.param("cutter")?;
    let dia = args.var_num("dia")?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::AddDefaultCutter {
            cutter,
            diameter_mm: dia,
        },
    )?;
    world.mark_driver_exercised();
    match outcome {
        P50CoreOutcome::DefaultCutterAdded(tool) => {
            world.record_observation("added_default_tool_kind", tool.geometry.kind_label());
            world.record_observation(
                "added_default_tool_dia_mm",
                format!("{:.4}", tool.geometry.cutting_diameter_mm()),
            );
            world.p50.added_default_tool = Some(tool);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for AddDefaultCutter: {other:?}"
        ))),
    }
}

/// Verifies `tool` has cutter kind matching `expected`. Exposed publicly for negative unit testing.
#[allow(dead_code)]
pub fn verify_added_tool_cutter_kind(
    tool: &Tool,
    expected: P50DefaultCutter,
) -> Result<(), StepError> {
    let expected_label = expected.to_cutter_kind().label();
    let actual_label = tool.geometry.kind_label();
    if actual_label != expected_label {
        return Err(StepError::Assertion(format!(
            "expected added project tool cutter kind '{expected_label}', got '{actual_label}'"
        )));
    }
    Ok(())
}

/// Verifies `tool` cutting diameter matches `expected_dia_mm` within `0.01 mm`.
/// Exposed publicly for negative unit testing.
#[allow(dead_code)]
pub fn verify_added_tool_diameter(tool: &Tool, expected_dia_mm: f64) -> Result<(), StepError> {
    let actual = tool.geometry.cutting_diameter_mm();
    if !actual.is_finite() || (actual - expected_dia_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "added tool diameter {actual:.4} mm deviates from expected {expected_dia_mm:.4} mm (> 0.01 mm)"
        )));
    }
    Ok(())
}

/// Verifies `tool.validate()` passes with zero errors. Exposed publicly for negative unit testing.
pub fn verify_tool_validates_cleanly(tool: &Tool) -> Result<(), StepError> {
    tool.validate()
        .map_err(|e| StepError::Assertion(format!("tool validation rejected '{}': {e}", tool.name)))
}

/// Verifies `tool` is a `BullNoseEndmill` whose `corner_radius_mm` is strictly `< 0.5 * micro_dia_mm`.
/// Exposed publicly for negative unit testing.
#[allow(dead_code)]
pub fn verify_micro_bull_nose_corner_radius(
    tool: &Tool,
    micro_dia_mm: f64,
) -> Result<(), StepError> {
    let cr = match tool.geometry {
        CutterGeometry::BullNoseEndmill {
            corner_radius_mm, ..
        } => corner_radius_mm,
        ref other => {
            return Err(StepError::Assertion(format!(
                "expected BullNoseEndmill, got {}",
                other.kind_label()
            )));
        }
    };
    let half = 0.5 * micro_dia_mm;
    if !cr.is_finite() || cr <= 0.0 || cr >= half {
        return Err(StepError::Assertion(format!(
            "micro bull-nose corner radius {cr:.4} mm must be strictly in (0, {half:.4}) mm"
        )));
    }
    Ok(())
}

fn then_added_tool_has_cutter_kind(
    world: &mut BddWorld,
    cutter: P50DefaultCutter,
) -> Result<(), StepError> {
    let tid = world
        .p50
        .added_default_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".into()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tid, &[]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile('{tid}') failed: {e}")))?;
    world.record_observation("p50.tool_kind", rep.cutter_kind.label());
    if rep.cutter_kind != cutter.to_cutter_kind() {
        return Err(StepError::Assertion(format!(
            "expected cutter kind '{}', got '{}'",
            cutter.to_cutter_kind().label(),
            rep.cutter_kind.label()
        )));
    }
    Ok(())
}

fn then_added_tool_has_diameter(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let dia = args.var_num("dia")?;
    let tid = world
        .p50
        .added_default_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".into()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tid, &[]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile('{tid}') failed: {e}")))?;
    world.record_observation("p50.tool_dia_mm", format!("{:.4}", rep.cutting_diameter_mm));
    if !rep.cutting_diameter_mm.is_finite() || (rep.cutting_diameter_mm - dia).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "added tool diameter {:.4} mm deviates from expected {dia:.4} mm (> 0.01 mm)",
            rep.cutting_diameter_mm
        )));
    }
    Ok(())
}

fn then_tool_validation_accepts_added_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = world
        .p50
        .added_default_tool
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".to_string()))?;
    verify_tool_validates_cleanly(tool)
}

fn then_added_micro_bull_nose_corner_radius_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let micro_dia = args.var_num("micro_dia")?;
    let tid = world
        .p50
        .added_default_tool
        .as_ref()
        .map(|t| t.id.0.clone())
        .ok_or_else(|| StepError::MissingState("p50.added_default_tool".into()))?;
    let rep = world
        .query_with_driver(|drv, env| drv.query_tool_profile(env, &tid, &[]))?
        .map_err(|e| StepError::Assertion(format!("query_tool_profile('{tid}') failed: {e}")))?;
    let cr = rep.corner_radius_mm.ok_or_else(|| {
        StepError::Assertion(format!(
            "expected BullNoseEndmill corner_radius_mm, got {}",
            rep.cutter_kind.label()
        ))
    })?;
    world.record_observation("p50.micro_bull_corner_r_mm", format!("{cr:.4}"));
    if !cr.is_finite() || cr <= 0.0 || cr >= 0.5 * micro_dia {
        return Err(StepError::Assertion(format!(
            "micro bull-nose corner radius {cr:.4} mm must be strictly in (0, {:.4}) mm",
            0.5 * micro_dia
        )));
    }
    Ok(())
}

fn given_setup_containing_stepover_strategy(
    world: &mut BddWorld,
    strategy: P50StepoverStrategy,
) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Stepover Persistence")?;
    let tool = make_flat_tool_with_preset("p50_so_flat6", 1, 6.0, 24.0);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.ensure_tool_embedded(&tool);

    let setup = &mut project.setups[world.active_setup_idx];
    if matches!(
        strategy,
        P50StepoverStrategy::Rotary2Linear | P50StepoverStrategy::Rotary4AxisSim
    ) {
        setup.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
        setup.rotary.axis = RotaryAxisKind::XAxis;
    }

    let mut op = Operation::new("op_p50_so", "Stepover Target Op", strategy.operation_kind());
    op.tool_id = Some(tool.id.clone());
    op.strategy = Some(match strategy {
        P50StepoverStrategy::Adaptive2D => StrategyParams::Pocket2D(Pocket2DParams {
            strategy: PocketStrategyKind::Adaptive(AdaptiveClearingParams::default()),
            ..Pocket2DParams::default()
        }),
        P50StepoverStrategy::Contour2D => StrategyParams::Contour2D(Contour2DParams {
            roughing_passes: 2,
            ..Contour2DParams::default()
        }),
        P50StepoverStrategy::Pencil3D => StrategyParams::Pencil3D(Pencil3DParams {
            num_offset_passes: 2,
            ..Pencil3DParams::default()
        }),
        P50StepoverStrategy::Rotary2Linear => StrategyParams::Rotary2Linear(Rotary2LinearParams {
            use_cusp_height: false,
            ..Rotary2LinearParams::default()
        }),
        P50StepoverStrategy::Rotary4AxisSim => {
            StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
                use_cusp_height: false,
                ..Rotary4AxisSimParams::default()
            })
        }
        P50StepoverStrategy::SlotUndercut => {
            StrategyParams::SlotUndercut(SlotUndercutParams::default())
        }
        P50StepoverStrategy::Dovetail => StrategyParams::Dovetail(DovetailParams::default()),
    });
    setup.operations.push(op);
    world.p50.stepover_strategy = Some(strategy);
    world.p50.observed_stepover_mm = None;
    Ok(())
}

fn when_set_operation_stepover(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let stepover = args.var_num("stepover")?;
    let strategy = world
        .p50
        .stepover_strategy
        .ok_or_else(|| StepError::MissingState("p50.stepover_strategy".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::SetOperationStepover {
            setup_idx,
            op_idx: 0,
            strategy,
            stepover_mm: stepover,
        },
    )?;
    world.mark_driver_exercised();
    match outcome {
        P50CoreOutcome::OperationStepoverUpdated {
            effective_stepover_mm,
        } => {
            world.record_observation(
                "effective_stepover_mm",
                format!("{effective_stepover_mm:.4}"),
            );
            world.p50.observed_stepover_mm = Some(effective_stepover_mm);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for SetOperationStepover: {other:?}"
        ))),
    }
}

/// Verifies `observed_mm` matches `expected_mm` within `0.01 mm`. Exposed publicly for negative tests.
pub fn verify_effective_stepover_persisted(
    observed_mm: Option<f64>,
    expected_mm: f64,
    strategy: P50StepoverStrategy,
) -> Result<(), StepError> {
    let actual = observed_mm.ok_or_else(|| {
        StepError::Assertion(format!(
            "{strategy:?} operation did not record an effective stepover value"
        ))
    })?;
    if !actual.is_finite() || (actual - expected_mm).abs() > 0.01 {
        return Err(StepError::Assertion(format!(
            "{strategy:?} effective stepover {actual:.4} mm does not match requested {expected_mm:.4} mm"
        )));
    }
    Ok(())
}

fn then_operation_records_effective_stepover(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let strategy: P50StepoverStrategy = args.param("strategy")?;
    let stepover = args.var_num("stepover")?;
    verify_effective_stepover_persisted(world.p50.observed_stepover_mm, stepover, strategy)
}

fn given_setup_with_2d_pocket_op(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Invalid Param Rejection")?;
    let tool = make_flat_tool_with_preset("p50_badp_flat6", 1, 6.0, 24.0);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.ensure_tool_embedded(&tool);
    let mut op = Operation::new("op_p50_badp", "Pocket Target", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams::default()));
    project.setups[world.active_setup_idx].operations.push(op);
    world.p50.invalid_param_reject = None;
    Ok(())
}

fn when_submit_invalid_param(
    world: &mut BddWorld,
    kind: P50InvalidParamKind,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::SubmitInvalidParam { kind },
    )?;
    world.mark_driver_exercised();
    match outcome {
        P50CoreOutcome::InvalidParamRejected(rej) => {
            world.record_observation("invalid_param_rejected", rej.rejected.to_string());
            world.record_observation("invalid_param_error", &rej.error_message);
            world.p50.invalid_param_reject = Some(rej);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for SubmitInvalidParam: {other:?}"
        ))),
    }
}

/// Verifies invalid domain parameter input was rejected with a specific parse error matching `kind`.
/// Exposed publicly for negative unit testing.
pub fn verify_invalid_param_rejected(
    rej: &P50ParamRejectOutcome,
    expected_kind: P50InvalidParamKind,
) -> Result<(), StepError> {
    if !rej.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected_kind:?} parameter was unexpectedly accepted"
        )));
    }
    if rej.kind != expected_kind {
        return Err(StepError::Assertion(format!(
            "expected rejection for {expected_kind:?}, got {:?}",
            rej.kind
        )));
    }
    let low = rej.error_message.to_ascii_lowercase();
    let matches_reason = match expected_kind {
        P50InvalidParamKind::StockAnchor => {
            low.contains("anchor") || low.contains("box") || low.contains("invalid")
        }
        P50InvalidParamKind::HeightExpression => {
            low.contains("height") || low.contains("reference") || low.contains("invalid")
        }
        P50InvalidParamKind::CutterKind => {
            low.contains("cutter")
                || low.contains("type")
                || low.contains("tool")
                || low.contains("unknown")
        }
        P50InvalidParamKind::NonPositiveRpm => {
            low.contains("rpm") || low.contains("spindle") || low.contains("positive")
        }
    };
    if !matches_reason {
        return Err(StepError::Assertion(format!(
            "rejection error for {expected_kind:?} did not identify the parse error: '{}'",
            rej.error_message
        )));
    }
    Ok(())
}

fn then_param_validation_rejects_parse_error(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let input_kind: P50InvalidParamKind = args.param("input_kind")?;
    let error_kind: P50InvalidParamKind = args.param("error_kind")?;
    if input_kind != error_kind {
        return Err(StepError::InvalidParameter(format!(
            "mismatched input_kind ({input_kind:?}) vs error_kind ({error_kind:?})"
        )));
    }
    let rej = world
        .p50
        .invalid_param_reject
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.invalid_param_reject".to_string()))?;
    verify_invalid_param_rejected(rej, error_kind)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Feature 5: Sample Catalog Slugs, Machine Limits, & Workholding Parity
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn when_query_sample_catalog_slugs(world: &mut BddWorld) -> Result<(), StepError> {
    world.p50.sample_catalog_obs = None;
    let _ = world.ensure_contextual_project();
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::QuerySampleCatalogSlugs,
    )?;
    world.mark_driver_exercised();
    match outcome {
        P50CoreOutcome::SampleCatalogQueried(obs) => {
            world.record_observation("sample_gallery_count", obs.gallery_count.to_string());
            world.record_observation("sample_aliases_checked", obs.aliases_checked.to_string());
            world.p50.sample_catalog_obs = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for QuerySampleCatalogSlugs: {other:?}"
        ))),
    }
}

/// Verifies every gallery sample resolves to a unique canonical catalog entry with zero slug drift.
/// Exposed publicly for negative unit testing.
pub fn verify_sample_catalog_zero_slug_drift(obs: &P50SampleCatalogObs) -> Result<(), StepError> {
    if obs.gallery_count == 0 {
        return Err(StepError::Assertion(
            "sample gallery reported zero entries".to_string(),
        ));
    }
    if obs.unique_canonical_slugs != obs.gallery_count {
        return Err(StepError::Assertion(format!(
            "gallery has {} entries but only {} unique canonical slugs",
            obs.gallery_count, obs.unique_canonical_slugs
        )));
    }
    if !obs.all_aliases_resolved {
        return Err(StepError::Assertion(format!(
            "one or more legacy sample aliases failed resolution: {:?}",
            obs.drift_errors
        )));
    }
    if !obs.drift_errors.is_empty() {
        return Err(StepError::Assertion(format!(
            "sample catalog slug drift detected ({}): {}",
            obs.drift_errors.len(),
            obs.drift_errors.join("; ")
        )));
    }
    Ok(())
}

fn then_gallery_samples_resolve_with_zero_drift(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p50
        .sample_catalog_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.sample_catalog_obs".to_string()))?;
    verify_sample_catalog_zero_slug_drift(obs)
}

fn given_setup_exceeding_machine_travel_and_rpm(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = world
        .post_state
        .travel_target_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;
    attach_pure_2d_project(world, "P50 Machine Limits Parity");

    let overspeed_rpm = machine.spindle.max_rpm + 4_000.0;
    let exceed_x_mm = machine.travel_mm.x_mm + 40.0;

    let mut tool = make_flat_tool_with_preset("p50_lim_flat6", 1, 6.0, 24.0);
    if let Some(p) = tool.presets.first_mut() {
        p.spindle_rpm = overspeed_rpm;
    }

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.machine_id = Some(machine.id.clone());
    project.ensure_tool_embedded(&tool);

    let setup_id = project.setups[world.active_setup_idx].id.clone();
    let setup = &mut project.setups[world.active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(exceed_x_mm),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let half_span = 0.5 * exceed_x_mm - 4.0;
    let mut sk = SketchLayer::new("sk_p50_lim", "Oversized Travel Line", setup_id.clone());
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "ent_lim_line".to_string(),
        name: "Wide Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_span, 0.0),
            DVec2::new(half_span, 0.0),
        ])),
    });
    project.sketches.push(sk);

    let mut op = Operation::new(
        "op_p50_lim",
        "Overspeed Oversized Pass",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("p50_al".to_string());
    op.feed_overrides.spindle_rpm = Some(overspeed_rpm);
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_p50_lim".to_string(),
        entity_id: "ent_lim_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Contour2D(Contour2DParams {
        compensation: ContourCompensation::CenterOff,
        ..Contour2DParams::default()
    }));
    project.setups[world.active_setup_idx].operations.push(op);

    world.record_observation("machine_id", &machine.id);
    world.record_observation("exceed_x_mm", format!("{exceed_x_mm:.2}"));
    world.record_observation("overspeed_rpm", format!("{overspeed_rpm:.0}"));
    Ok(())
}

fn given_toolpaths_generated_and_posted(world: &mut BddWorld) -> Result<(), StepError> {
    let batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let setup = &project.setups[world.active_setup_idx];
    let profile = resolve_post_profile(&setup.post_profile, None)
        .map_err(|e| StepError::Execution(format!("resolve post profile: {e}")))?;

    let files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &profile,
            program_stem: "p50_limits_job",
        })?
        .map_err(|e| StepError::Execution(format!("post setup failed: {e}")))?;
    world.mark_driver_exercised();
    world.posted_files = files;
    Ok(())
}

fn when_run_backplot_against_same_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let posted = world
        .posted_files
        .first()
        .ok_or_else(|| StepError::MissingState("posted G-code file".to_string()))?
        .clone();
    let machine_id = world
        .post_state
        .travel_target_machine
        .as_ref()
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;
    let empty_overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: &posted.filename,
            gcode_text: &posted.content,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: BackplotStockSpec::default(),
            machine_id: Some(&machine_id),
            target_stl_bytes: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    world.record_observation(
        "backplot_machine_warnings",
        format!("{:?}", obs.machine_warnings),
    );
    world.p50.posted_backplot_obs = Some(obs);
    Ok(())
}

fn has_travel_and_rpm_messages<'a>(msgs: impl Iterator<Item = &'a str>) -> (bool, bool) {
    let mut has_travel = false;
    let mut has_rpm = false;
    for msg in msgs {
        let low = msg.to_ascii_lowercase();
        if low.contains("travel") && (low.contains("x") || low.contains("span")) {
            has_travel = true;
        }
        if low.contains("rpm") || low.contains("spindle") {
            has_rpm = true;
        }
    }
    (has_travel, has_rpm)
}

/// Verifies `report` contains both machine X-travel and spindle-RPM limit warnings.
/// Exposed publicly for negative unit testing.
pub fn verify_project_validation_travel_and_rpm_warnings(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let (has_travel, has_rpm) = has_travel_and_rpm_messages(
        report
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Warning)
            .map(|d| d.message.as_str()),
    );
    if !has_travel || !has_rpm {
        return Err(StepError::Assertion(format!(
            "project validation missing machine limit warnings (has_travel={has_travel}, has_rpm={has_rpm}; diagnostics: {:?})",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies standalone backplot reported matching machine X-travel and spindle-RPM limit warnings.
/// Exposed publicly for negative unit testing.
pub fn verify_backplot_travel_and_rpm_warnings(
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    let (has_travel, has_rpm) =
        has_travel_and_rpm_messages(obs.machine_warnings.iter().map(String::as_str));
    if !has_travel || !has_rpm {
        return Err(StepError::Assertion(format!(
            "standalone backplot missing machine limit warnings (has_travel={has_travel}, has_rpm={has_rpm}; warnings: {:?})",
            obs.machine_warnings
        )));
    }
    Ok(())
}

fn then_project_validation_reports_travel_and_rpm_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .post_state
        .travel_validation_report
        .as_ref()
        .or(world.cam_2d.validation_report.as_ref())
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_project_validation_travel_and_rpm_warnings(report)
}

fn then_backplot_reports_matching_travel_and_rpm_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .p50
        .posted_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p50.posted_backplot_obs".to_string()))?;
    verify_backplot_travel_and_rpm_warnings(obs)
}

fn when_duplicate_block123_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = project
        .setups
        .get(setup_idx)
        .and_then(|s| {
            s.fixtures
                .iter()
                .position(|f| matches!(f.kind, FixtureKind::SetupBlock123 { .. }))
        })
        .ok_or_else(|| StepError::MissingState("setup-blocks-1-2-3 fixture".to_string()))?;

    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::DuplicateBlock123Fixture {
            setup_idx,
            fixture_idx,
        },
    )?;
    world.mark_driver_exercised();
    match outcome {
        P50CoreOutcome::Block123Duplicated(obs) => {
            world.record_observation("block123_count", obs.block123_count.to_string());
            world.record_observation("block123_delta_x_mm", format!("{:.3}", obs.delta_x_mm));
            world.p50.block123_dup_obs = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for DuplicateBlock123Fixture: {other:?}"
        ))),
    }
}

/// Verifies the setup contains exactly 2 `SetupBlock123` fixtures. Exposed publicly for negative tests.
#[allow(dead_code)]
pub fn verify_two_block123_fixtures(obs: &P50Block123DupObs) -> Result<(), StepError> {
    if obs.block123_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 setup-blocks-1-2-3 fixtures, found {}",
            obs.block123_count
        )));
    }
    Ok(())
}

/// Verifies the duplicated 1-2-3 setup block is offset along X clear of the original by `>= 10 mm`.
/// Exposed publicly for negative unit testing.
pub fn verify_block123_duplicate_offset_clear(obs: &P50Block123DupObs) -> Result<(), StepError> {
    if !obs.delta_x_mm.is_finite() || obs.delta_x_mm < 10.0 {
        return Err(StepError::Assertion(format!(
            "duplicated 1-2-3 setup block X offset delta {:.3} mm is less than 10.0 mm (orig={:.3}, dup={:.3})",
            obs.delta_x_mm, obs.original_offset_x_mm, obs.duplicate_offset_x_mm
        )));
    }
    Ok(())
}

fn then_setup_contains_two_block123_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_clearances failed: {e}")))?;
    world.record_observation(
        "p50.block123_count",
        clr.block123_readouts.len().to_string(),
    );
    if clr.block123_readouts.len() != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 setup-blocks-1-2-3 fixtures, found {}",
            clr.block123_readouts.len()
        )));
    }
    Ok(())
}

fn then_duplicated_block123_offset_clear_by_10mm(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("query_setup_clearances failed: {e}")))?;
    let obs = world
        .p50
        .block123_dup_obs
        .clone()
        .ok_or_else(|| StepError::MissingState("p50.block123_dup_obs".into()))?;
    let fix_gap = clr.min_fixture_to_fixture_gap_mm.unwrap_or(0.0);
    world.record_observation("p50.block123_fixture_gap_mm", format!("{fix_gap:.3}"));
    if clr.block123_readouts.len() != 2 || fix_gap < 9.9 {
        return Err(StepError::Assertion(format!(
            "duplicated 1-2-3 block fixture gap {fix_gap:.3} mm < 10.0 mm (count={})",
            clr.block123_readouts.len()
        )));
    }
    verify_block123_duplicate_offset_clear(&obs)
}

fn given_3axis_setup_with_modular_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = attach_plate_project(world, "P50 Plate Clamp Overhang")?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = &mut project.setups[world.active_setup_idx];
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(16.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.fixtures.push(FixtureBody::default_fixture_plate(
        "p50_mod_plate",
        "Modular Fixture Plate",
        FixturePlatePreset::SmwMetric20mm,
    ));
    Ok(())
}

fn when_add_out_of_range_plate_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = project
        .setups
        .get(setup_idx)
        .and_then(|s| {
            s.fixtures
                .iter()
                .position(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
        })
        .ok_or_else(|| StepError::MissingState("modular fixture plate".to_string()))?;

    let outcome = world.driver.p50_execute(
        project,
        &world.model_files,
        P50CoreRequest::AddOutOfRangePlateClamp {
            setup_idx,
            fixture_idx,
            strap_length_mm: 30.0,
            nose_overhang_mm: 35.0, // strictly >= strap_length - margin -> out-of-range!
        },
    )?;
    world.mark_driver_exercised();
    match outcome {
        P50CoreOutcome::OutOfRangePlateClampAdded { clamp_count } => {
            world.record_observation("plate_clamp_count", clamp_count.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected P50CoreOutcome for AddOutOfRangePlateClamp: {other:?}"
        ))),
    }
}

/// Verifies `report` contains a `Severity::Error` diagnostic specifically reporting an out-of-range
/// fixture-plate clamp `nose_overhang`. Exposed publicly for negative unit testing.
pub fn verify_validation_clamp_overhang_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error && {
            let low = d.message.to_ascii_lowercase();
            low.contains("nose_overhang") || (low.contains("clamp") && low.contains("strap_length"))
        }
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected project validation to report a fixture-clamp-overhang-out-of-range setup error, got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn then_validation_reports_clamp_overhang_error(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_clamp_overhang_error(report)
}
