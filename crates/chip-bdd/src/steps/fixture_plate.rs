//! Modular Fixture Plates, Vise-to-Fixture-Plate Dowel Flip Wizard, and Probed-Pin WCS BDD
//! step definitions (`behavior/setups/modular_fixture_plates.feature`, Milestone 110).

use std::collections::HashSet;

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, FixtureGridPattern, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, GridCoord, Operation, OperationKind, PinWcsZDatum, ProbedPinDatumSummary,
    Setup, StrategyParams, WcsOriginMode, WorkOffsetSlot, grid_coord_to_xy_mm, hole_kind_at,
};
#[cfg(test)]
use chip_cam::{GeneratedToolpath, ResolvedFixtureSolid, check_segment_fixture_collision};
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_post::{PostOutputFile, PostProfile, resolve_post_profile};
use chip_project::{FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount, ProjectDocument};
use chip_sim::SimIssueKind;
use chip_tools::{CutterGeometry, Tool, default_starter_tool_library};

use crate::{
    builders::{
        geometry::build_block_step_and_doc_named,
        project::{ProjectBuilder, relative_box_stock_with_sheet},
        tools::find_flat_endmill_id,
    },
    driver::{
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverPlateFlipOutcome,
        DriverPostRequest, DriverProbedPinDatum,
    },
    gen_ctx::GenCtx,
    registry::{StepError, StepRegistry},
    steps::params::{DowelPinZDatum, MisplacedPlateHardwareKind, PostDialect},
    world::BddWorld,
};

/// Scenario state for `behavior/setups/modular_fixture_plates.feature`.
#[derive(Debug, Clone, Default)]
pub struct FixturePlateBddState {
    pub selected_preset: Option<FixturePlatePreset>,
    pub invalid_pin_rejected: bool,
    pub invalid_clamp_rejected: bool,
    pub plate_summary: Option<DriverFixturePlateSummary>,
    pub flip_outcome: Option<DriverPlateFlipOutcome>,
    pub baseline_resolved: Option<chip_project::SetupInspectionReport>,
    pub ref_pin_grid: Option<GridCoord>,
    pub stock_top_datum: Option<DriverProbedPinDatum>,
    pub plate_top_datum: Option<DriverProbedPinDatum>,
    pub stock_top_gcode: Vec<PostOutputFile>,
    pub center_wcs_datum: Option<DriverProbedPinDatum>,
    pub grbl_macro_gcode: Vec<PostOutputFile>,
    pub linuxcnc_macro_gcode: Vec<PostOutputFile>,
}

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin",
        given_setup_with_plate_and_named_ref_pin,
    );
    reg.when_param(
        "I attempt to place a {hardware:MisplacedPlateHardwareKind} on the fixture plate",
        when_attempt_single_incompatible_plate_slot,
    );
    reg.given_param(
        "the setup WCS is anchored to the reference dowel pin with a {datum:DowelPinZDatum} top Z datum",
        when_anchor_wcs_to_pin_with_z_datum,
    );
    reg.given(
        "the setup WCS remains at stock center with the opt-in probe macro header enabled",
        when_keep_center_wcs_with_probe_macro,
    );
    reg.when_param(
        "I post {dialect:PostDialect} G-code for the setup",
        when_post_fixture_plate_gcode_dialect,
    );
    reg.then_param(
        "the misplaced {hardware:MisplacedPlateHardwareKind} placement is rejected",
        then_single_misplaced_plate_hardware_rejected,
    );
    reg.then(
        "valid grid-snapped pins and clamps pass fixture-plate slot validation",
        then_valid_plate_hardware_passes_slot_validation,
    );
    reg.then(
        "the wizard aligns grid-spaced dowel pins and clamps across the 180-degree flip",
        then_wizard_aligns_grid_spaced_pins_and_clamps,
    );
    reg.then(
        "the wizard prepares vise dowel pre-boring, localized Setup 1 facing, and perimeter holding tabs",
        then_wizard_prepares_vise_dowel_facing_and_tabs,
    );
    reg.then(
        "all three setups simulate with 180-degree stock carryover from Setup 1 to Setup 2",
        then_three_setups_simulate_with_carryover,
    );
    reg.then_param(
        "the resolved WCS places the reference dowel pin at XY zero with shifted part coordinates for {datum:DowelPinZDatum} top Z datum",
        then_probed_pin_wcs_places_pin_at_zero_for_datum,
    );
    reg.then_param(
        "the posted G-code includes GRBL-safe setup-sheet datum callouts for {datum:DowelPinZDatum} top Z datum",
        then_posted_gcode_has_grbl_safe_datum_callouts_for_datum,
    );
    reg.then(
        "the posted G-code emits shifted toolpath coordinates matching the probed pin datum",
        then_posted_gcode_emits_shifted_toolpath_coords,
    );
    reg.then(
        "setup inspection reports the exact XY offset from the probed reference pin to the work coordinate system origin and part center",
        then_setup_inspect_reports_exact_pin_to_origin_offset,
    );
    reg.then_param(
        "posted {dialect:PostDialect} G-code headers report the pin-to-origin XY offset and opt-in probe macro",
        then_dialect_headers_report_offset_and_probe_macro,
    );
}

fn then_dialect_headers_report_offset_and_probe_macro(
    world: &mut BddWorld,
    dialect: PostDialect,
) -> Result<(), StepError> {
    match dialect {
        PostDialect::Grbl => then_grbl_headers_report_offset_and_probe_macro(world),
        PostDialect::LinuxCnc => then_linuxcnc_headers_report_offset_and_probe_macro(world),
        other => Err(StepError::InvalidParameter(format!(
            "fixture-plate probe macro headers expect grbl or linuxcnc, got {other:?}"
        ))),
    }
}

// ── Shared Setup / Driver Helpers ────────────────────────────────────────────────────────────

fn ensure(ok: bool, msg: impl Into<String>) -> Result<(), StepError> {
    if ok {
        Ok(())
    } else {
        Err(StepError::Assertion(msg.into()))
    }
}

fn need<T>(opt: Option<T>, name: &str) -> Result<T, StepError> {
    opt.ok_or_else(|| StepError::MissingState(name.to_string()))
}

fn pick_one<T: Copy + std::fmt::Debug>(
    rng: &mut GenCtx,
    name: &str,
    items: &[T],
) -> Result<T, StepError> {
    rng.pick(name, items)
        .copied()
        .ok_or_else(|| StepError::Execution(format!("empty choice list '{name}'")))
}

fn starter_milling_tools() -> Vec<Tool> {
    default_starter_tool_library()
        .tools
        .into_iter()
        .filter(|t| {
            matches!(
                t.geometry,
                CutterGeometry::FlatEndmill { .. } | CutterGeometry::TwistDrill { .. }
            )
        })
        .collect()
}

fn take_project_and_cad(world: &mut BddWorld) -> Result<(ProjectDocument, CadDocument), StepError> {
    Ok((
        need(world.project.take(), "project")?,
        need(world.cad_doc.clone(), "cad_doc")?,
    ))
}

fn model_ref(mb: &Option<(String, Vec<u8>)>) -> Option<(&str, &[u8])> {
    mb.as_ref().map(|(n, b)| (n.as_str(), b.as_slice()))
}

fn post_setup0(
    world: &mut BddWorld,
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    profile: &PostProfile,
    stem: &str,
) -> Result<Vec<PostOutputFile>, StepError> {
    let mb = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 0,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: mb,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: profile,
            program_stem: stem,
        })?
        .map_err(StepError::Execution)
}

fn build_plate_part_project(
    world: &mut BddWorld,
    file: &str,
    part_xyz: [f64; 3],
    side_xy: f64,
    top_z: f64,
    bot_z: f64,
    with_facing: bool,
) -> Result<(), StepError> {
    let (step_text, cad_doc) =
        build_block_step_and_doc_named(file, part_xyz[0], part_xyz[1], part_xyz[2])?;
    let step_bytes = step_text.into_bytes();

    let mut project = ProjectBuilder::new("Fixture Plate BDD Job")
        .with_model_bytes("model_part", file, &step_bytes)
        .build();
    project.display_units = DisplayUnit::Millimeter;
    project.tools = starter_milling_tools();

    let mut setup = Setup::new("setup_1", "Setup 1 — Fixture Plate", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = relative_box_stock_with_sheet(side_xy, top_z, bot_z, part_xyz[2]);
    if with_facing {
        let mut face = Operation::new("op_face_top", "Face Stock Top", OperationKind::Facing);
        face.tool_id = Some(find_flat_endmill_id(&project)?);
        face.avoid.avoid_all_fixtures = true;
        face.avoid.radial_clearance = ParamLength::from_mm(2.0);
        setup.operations.push(face);
    }
    project.setups = vec![setup];
    world.install_project(project);
    world.cad_doc = Some(cad_doc);
    world.primary_model_bytes = Some((file.to_string(), step_bytes));
    world.active_setup_idx = 0;
    Ok(())
}

// ── Given Steps ──────────────────────────────────────────────────────────────────────────────

pub(crate) fn setup_fixture_plate_workholding(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("fp_s1_lx_mm", 48.0, 64.0, 2.0);
    let ly = world.rng.f64_step("fp_s1_ly_mm", 36.0, 48.0, 2.0);
    let lz = world.rng.f64_step("fp_s1_lz_mm", 10.0, 14.0, 1.0);
    let top = world.rng.f64_step("fp_s1_top_mm", 1.0, 2.0, 0.5);
    build_plate_part_project(
        world,
        "bdd_fixture_plate_part.step",
        [lx, ly, lz],
        3.0,
        top,
        2.0,
        true,
    )
}

fn given_setup_with_plate_and_named_ref_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("fp_wcs_lx_mm", 48.0, 62.0, 2.0);
    let ly = world.rng.f64_step("fp_wcs_ly_mm", 36.0, 48.0, 2.0);
    let lz = world.rng.f64_step("fp_wcs_lz_mm", 10.0, 14.0, 1.0);
    let top = world.rng.f64_step("fp_wcs_top_mm", 1.0, 2.0, 0.5);
    build_plate_part_project(
        world,
        "bdd_probed_pin_part.step",
        [lx, ly, lz],
        3.0,
        top,
        2.0,
        true,
    )?;

    let preset = pick_one(
        &mut world.rng,
        "fp_wcs_preset",
        &[
            FixturePlatePreset::SmwMetric20mm,
            FixturePlatePreset::SmwImperialHalfInch,
        ],
    )?;
    let (_, dowel_d) = preset.default_hole_diameters_mm();
    let pin_grid = pick_one(
        &mut world.rng,
        "fp_wcs_ref_pin_grid",
        &[
            GridCoord::new(-3, -2),
            GridCoord::new(-3, 2),
            GridCoord::new(-5, 0),
        ],
    )?;

    let baseline = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Execution(format!("baseline setup inspect: {e}")))?;
    let (mut project, cad_doc) = take_project_and_cad(world)?;
    let mb = model_ref(&world.primary_model_bytes);
    let req = DriverFixturePlateRequest {
        preset,
        pins: vec![
            FixturePlatePin::new("", "Datum Pin A", pin_grid, dowel_d, 6.0, true),
            FixturePlatePin::new(
                "",
                "Locating Pin B",
                GridCoord::new(5, 0),
                dowel_d,
                6.0,
                false,
            ),
        ],
        clamps: Vec::new(),
        snap_to_nearest_valid: false,
        invalid_pin_grid: None,
        invalid_clamp_grid: None,
    };
    let summary =
        world
            .driver
            .add_fixture_plate_with_hardware(&mut project, 0, &cad_doc, mb, &req)?;
    world.mark_driver_exercised();
    world.fixture_plate.baseline_resolved = Some(baseline);
    world.fixture_plate.ref_pin_grid = Some(pin_grid);
    world.fixture_plate.plate_summary = Some(summary);
    world.install_project(project);
    Ok(())
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────

pub(crate) fn when_add_plate_with_grid_snapped_hardware(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Select alternating-grid presets so invalid pin-on-threaded and clamp-on-reamed placements
    // are strictly rejected (`SmwMetric20mm` now defaults to `StaggeredCombined` where every slot
    // accepts both bolts and locating pin adapters).
    let preset = pick_one(
        &mut world.rng,
        "fp_s1_preset",
        &[
            FixturePlatePreset::SmwImperialHalfInch,
            FixturePlatePreset::SmwImperialOneInch,
        ],
    )?;
    let (_, dowel_d) = preset.default_hole_diameters_mm();
    let prot = world.rng.f64_step("fp_s1_pin_protrusion_mm", 5.0, 8.0, 1.0);

    let req = DriverFixturePlateRequest {
        preset,
        pins: vec![
            FixturePlatePin::new(
                "",
                "Datum Pin 1",
                GridCoord::new(-5, 0),
                dowel_d,
                prot,
                true,
            ),
            FixturePlatePin::new(
                "",
                "Snapped Pin 2",
                GridCoord::new(4, 0),
                dowel_d,
                prot,
                false,
            ),
        ],
        clamps: vec![
            FixturePlateClamp::default_at("", "Left Clamp", GridCoord::new(-4, -2), 180.0, 6.0),
            FixturePlateClamp::default_at("", "Right Clamp", GridCoord::new(4, 2), 0.0, 6.0),
        ],
        snap_to_nearest_valid: true,
        invalid_pin_grid: None,
        invalid_clamp_grid: None,
    };

    let (mut project, cad_doc) = take_project_and_cad(world)?;
    let mb = model_ref(&world.primary_model_bytes);
    let summary =
        world
            .driver
            .add_fixture_plate_with_hardware(&mut project, 0, &cad_doc, mb, &req)?;

    world.mark_driver_exercised();
    world.fixture_plate.selected_preset = Some(preset);
    world.fixture_plate.plate_summary = Some(summary);
    world.install_project(project);
    Ok(())
}

fn when_attempt_single_incompatible_plate_slot(
    world: &mut BddWorld,
    hardware: MisplacedPlateHardwareKind,
) -> Result<(), StepError> {
    let preset = need(world.fixture_plate.selected_preset, "selected_preset")?;
    let (invalid_pin_grid, invalid_clamp_grid) = match hardware {
        MisplacedPlateHardwareKind::DowelPinOnThreadedHole => (
            Some(pick_one(
                &mut world.rng,
                "fp_s1_bad_pin_grid",
                &[GridCoord::new(0, 0), GridCoord::new(2, 0)],
            )?),
            None,
        ),
        MisplacedPlateHardwareKind::ClampOnReamedHole => (
            None,
            Some(pick_one(
                &mut world.rng,
                "fp_s1_bad_clamp_grid",
                &[GridCoord::new(1, 0), GridCoord::new(-1, 0)],
            )?),
        ),
    };

    let project = need(world.project.as_ref(), "project")?;
    let cad_doc = need(world.cad_doc.clone(), "cad_doc")?;
    let mut probe_project = project.clone();
    probe_project.setups[0].fixtures.clear();

    let req = DriverFixturePlateRequest {
        preset,
        pins: Vec::new(),
        clamps: Vec::new(),
        snap_to_nearest_valid: false,
        invalid_pin_grid,
        invalid_clamp_grid,
    };
    let mb = model_ref(&world.primary_model_bytes);
    let probe_summary =
        world
            .driver
            .add_fixture_plate_with_hardware(&mut probe_project, 0, &cad_doc, mb, &req)?;

    world.mark_driver_exercised();
    world.fixture_plate.invalid_pin_rejected = probe_summary.invalid_pin_rejected;
    world.fixture_plate.invalid_clamp_rejected = probe_summary.invalid_clamp_rejected;
    Ok(())
}

pub(crate) fn when_run_plate_flip_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let preset = pick_one(
        &mut world.rng,
        "fp_s2_preset",
        &[
            FixturePlatePreset::SmwMetric20mm,
            FixturePlatePreset::SmwImperialHalfInch,
        ],
    )?;
    let mut cfg = FixturePlateWorkflowConfig::for_preset(preset);
    cfg.flip_axis = pick_one(&mut world.rng, "fp_s2_flip_axis", &FlipAxis::ALL)?;
    cfg.pin_count = pick_one(&mut world.rng, "fp_s2_pin_count", &FlipJigPinCount::ALL)?;
    cfg.clamp_count = pick_one(&mut world.rng, "fp_s2_clamp_count", &[2u8, 4u8])?;
    cfg.include_vise_prep_setup = true;
    cfg.anchor_wcs_to_reference_pin = true;
    cfg.z_datum = PinWcsZDatum::PlateTop;
    cfg.include_localized_facing = true;
    cfg.include_perimeter_tabs = true;
    cfg.include_setup2_hat_facing = true;
    cfg.emit_probe_datum_macro = false;

    let (mut project, cad_doc) = take_project_and_cad(world)?;
    let mb = model_ref(&world.primary_model_bytes);
    let outcome =
        world
            .driver
            .run_fixture_plate_flip_wizard(&mut project, 0, &cad_doc, mb, &cfg)?;

    world.mark_driver_exercised();
    world.fixture_plate.flip_outcome = Some(outcome);
    world.install_project(project);
    Ok(())
}

fn anchor_wcs_to_pin_with_z_datum(
    world: &mut BddWorld,
    z_datum: PinWcsZDatum,
) -> Result<DriverProbedPinDatum, StepError> {
    let summary = need(world.fixture_plate.plate_summary.clone(), "plate_summary")?;
    let plate_id = summary.fixture_id;
    let pin_id = need(summary.pin_ids.into_iter().next(), "reference pin_id")?;

    let (mut project, cad_doc) = take_project_and_cad(world)?;
    let mb = model_ref(&world.primary_model_bytes);
    let datum = world.driver.set_probed_pin_wcs(
        &mut project,
        0,
        &cad_doc,
        mb,
        Some((&plate_id, &pin_id, z_datum)),
        false,
    )?;

    world.mark_driver_exercised();
    world.install_project(project);
    Ok(datum)
}

fn when_anchor_wcs_to_pin_with_z_datum(
    world: &mut BddWorld,
    datum: DowelPinZDatum,
) -> Result<(), StepError> {
    match datum {
        DowelPinZDatum::Plate => when_anchor_wcs_to_pin_plate_top(world),
        DowelPinZDatum::Stock => when_anchor_wcs_to_pin_stock_top(world),
    }
}

fn when_anchor_wcs_to_pin_stock_top(world: &mut BddWorld) -> Result<(), StepError> {
    let datum = anchor_wcs_to_pin_with_z_datum(world, PinWcsZDatum::StockTop)?;
    world.fixture_plate.stock_top_datum = Some(datum);
    Ok(())
}

fn when_anchor_wcs_to_pin_plate_top(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.posted_files.is_empty() {
        world.fixture_plate.stock_top_gcode = world.posted_files.clone();
    }
    let datum = anchor_wcs_to_pin_with_z_datum(world, PinWcsZDatum::PlateTop)?;
    world.fixture_plate.plate_top_datum = Some(datum);
    Ok(())
}

fn when_keep_center_wcs_with_probe_macro(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, cad_doc) = take_project_and_cad(world)?;
    let mb = model_ref(&world.primary_model_bytes);
    let center = world
        .driver
        .set_probed_pin_wcs(&mut project, 0, &cad_doc, mb, None, true)?;
    world.fixture_plate.center_wcs_datum = Some(center);
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

fn when_post_fixture_plate_gcode_dialect(
    world: &mut BddWorld,
    dialect: PostDialect,
) -> Result<(), StepError> {
    match dialect {
        PostDialect::Grbl => when_post_fixture_plate_gcode_grbl(world),
        PostDialect::LinuxCnc => when_post_fixture_plate_gcode_linuxcnc(world),
        other => Err(StepError::InvalidParameter(format!(
            "fixture-plate probe macro headers expect grbl or linuxcnc, got {other:?}"
        ))),
    }
}

fn when_post_fixture_plate_gcode_grbl(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, cad_doc) = take_project_and_cad(world)?;
    let grbl = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("grbl: {e}")))?;
    world.fixture_plate.grbl_macro_gcode =
        post_setup0(world, &project, &cad_doc, &grbl, "center_wcs_grbl")?;
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

fn when_post_fixture_plate_gcode_linuxcnc(world: &mut BddWorld) -> Result<(), StepError> {
    let (project, cad_doc) = take_project_and_cad(world)?;
    let linuxcnc = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("linuxcnc: {e}")))?;
    world.fixture_plate.linuxcnc_macro_gcode =
        post_setup0(world, &project, &cad_doc, &linuxcnc, "center_wcs_linuxcnc")?;
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

// ── Assertion Helpers (unit-tested with negative assertions below) ───────────────────────────

fn assert_xy_near(
    label: &str,
    actual: [f64; 2],
    expected: [f64; 2],
    tol: f64,
) -> Result<(), StepError> {
    ensure(
        (actual[0] - expected[0]).abs() <= tol && (actual[1] - expected[1]).abs() <= tol,
        format!(
            "{label}: ({:.3}, {:.3}) != ({:.3}, {:.3})",
            actual[0], actual[1], expected[0], expected[1]
        ),
    )
}

pub(crate) fn verify_plate_grid_parity(
    pins: &[GridCoord],
    clamps: &[GridCoord],
) -> Result<(), String> {
    if pins.is_empty() || clamps.is_empty() {
        return Err("expected at least one pin and one clamp".to_string());
    }
    for &g in pins {
        if (g.col + g.row).rem_euclid(2) != 1 {
            return Err(format!(
                "pin ({}, {}) violates odd reamed-hole parity",
                g.col, g.row
            ));
        }
    }
    for &g in clamps {
        if (g.col + g.row).rem_euclid(2) != 0 {
            return Err(format!(
                "clamp ({}, {}) violates even threaded-hole parity",
                g.col, g.row
            ));
        }
    }
    Ok(())
}

pub(crate) fn verify_probed_pin_at_wcs_zero(datum: &ProbedPinDatumSummary) -> Result<(), String> {
    if !datum.wcs_anchored_to_pin {
        return Err("expected wcs_anchored_to_pin == true".to_string());
    }
    if datum.pin_xy_wcs_mm[0].abs() > 1e-6 || datum.pin_xy_wcs_mm[1].abs() > 1e-6 {
        return Err(format!(
            "pin drifted from WCS XY zero: {:?}",
            datum.pin_xy_wcs_mm
        ));
    }
    if datum.wcs_origin_from_pin_xy_mm[0].abs() > 1e-6
        || datum.wcs_origin_from_pin_xy_mm[1].abs() > 1e-6
    {
        return Err(format!(
            "non-zero pin-to-WCS offset: {:?}",
            datum.wcs_origin_from_pin_xy_mm
        ));
    }
    Ok(())
}

pub(crate) fn verify_datum_header_contract(
    file: &PostOutputFile,
    expect_anchored: bool,
    expect_probe_macro: bool,
    enforce_grbl_80: bool,
) -> Result<(), String> {
    if enforce_grbl_80 && file.max_line_chars > 80 {
        return Err(format!(
            "GRBL line {} > 80 chars in '{}'",
            file.max_line_chars, file.filename
        ));
    }
    if !file.content.contains("Datum Pin:") || !file.content.contains("Part Center from Pin:") {
        return Err(format!("missing datum callouts in '{}'", file.filename));
    }
    let anchor_ok = if expect_anchored {
        file.content.contains("WCS Zero:     At Datum Pin")
    } else {
        file.content.contains("WCS from Pin:")
    };
    if !anchor_ok {
        return Err(format!(
            "WCS anchor callout mismatch in '{}'",
            file.filename
        ));
    }
    let has_macro = file.content.contains("PROBE DATUM SETUP") && file.content.contains("G10 L20");
    if expect_probe_macro && !has_macro {
        return Err(format!("missing probe datum macro in '{}'", file.filename));
    }
    if !expect_probe_macro && file.content.contains("PROBE DATUM SETUP") {
        return Err(format!(
            "unexpected probe datum macro in '{}'",
            file.filename
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_toolpath_avoids_resolved_fixtures(
    toolpath: &GeneratedToolpath,
    tool: &Tool,
    fixtures: &[ResolvedFixtureSolid],
) -> Result<(), String> {
    for (idx, seg) in toolpath.segments_wcs.iter().enumerate() {
        if let Some(hit) = check_segment_fixture_collision(seg, tool, fixtures, true) {
            return Err(format!(
                "segment #{idx} hits '{}' ({:.3} mm)",
                hit.fixture_name, hit.penetration_mm
            ));
        }
    }
    Ok(())
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────

fn then_single_misplaced_plate_hardware_rejected(
    world: &mut BddWorld,
    hardware: MisplacedPlateHardwareKind,
) -> Result<(), StepError> {
    match hardware {
        MisplacedPlateHardwareKind::DowelPinOnThreadedHole => ensure(
            world.fixture_plate.invalid_pin_rejected,
            "dowel pin on threaded hole was not rejected",
        ),
        MisplacedPlateHardwareKind::ClampOnReamedHole => ensure(
            world.fixture_plate.invalid_clamp_rejected,
            "bolt-down clamp on reamed hole was not rejected",
        ),
    }
}

fn then_valid_plate_hardware_passes_slot_validation(world: &mut BddWorld) -> Result<(), StepError> {
    let s = need(world.fixture_plate.plate_summary.as_ref(), "plate_summary")?;
    ensure(
        s.slot_issues.is_empty() && s.validation_report.error_count() == 0,
        format!(
            "slot issues {:?} / validation {:?}",
            s.slot_issues, s.validation_report.diagnostics
        ),
    )?;
    verify_plate_grid_parity(&s.pin_grids, &s.clamp_grids).map_err(StepError::Assertion)
}

pub(crate) fn try_verify_toolpaths_clear_of_plate_hardware(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.fixture_plate.plate_summary.is_some() {
        return Some(then_toolpaths_stay_clear_of_plate_hardware(world));
    }
    None
}

fn then_toolpaths_stay_clear_of_plate_hardware(world: &mut BddWorld) -> Result<(), StepError> {
    let sim_metrics = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!(
                "plate hardware query_simulation_metrics failed: {e}"
            ))
        })?;
    let has_fix_collision = sim_metrics
        .diagnostics
        .iter()
        .any(|d| d.kind == SimIssueKind::FixtureCollision);
    ensure(
        !has_fix_collision,
        format!("unexpected FixtureCollision: {:?}", sim_metrics.diagnostics),
    )?;

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| {
            StepError::Assertion(format!("plate hardware query_setup_clearances failed: {e}"))
        })?;
    ensure(
        !clr.clamp_readouts.is_empty() || !clr.flip_jig_dowel_readouts.is_empty(),
        "expected resolved fixture plate pins/clamps in SetupClearanceReport",
    )?;

    let tp_rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, 0, 0, true))?
        .map_err(|e| {
            StepError::Assertion(format!("plate hardware toolpath inspect failed: {e}"))
        })?;
    world.record_observation(
        "fixture_plate.toolpath_clearance_mm",
        format!(
            "segments={}, min_3d={:?}, crit_errors={}",
            tp_rep.summary.segment_count,
            tp_rep.min_fixture_clearance_3d_mm,
            sim_metrics.critical_error_count
        ),
    );
    ensure(
        tp_rep.summary.segment_count > 0 && tp_rep.min_fixture_clearance_3d_mm.is_some(),
        "expected non-empty toolpath inspected against resolved fixture plate solid",
    )?;
    ensure(
        sim_metrics.critical_error_count == 0,
        format!(
            "unexpected critical simulation errors against fixture plate hardware: {:?}",
            sim_metrics.diagnostics
        ),
    )
}

fn active_plate_pattern(setup: &Setup) -> FixtureGridPattern {
    setup
        .fixtures
        .iter()
        .find_map(|f| match &f.kind {
            FixtureKind::FixturePlate { hole_pattern, .. } => Some(*hole_pattern),
            _ => None,
        })
        .unwrap_or(FixtureGridPattern::AlternatingCheckerboard)
}

fn verify_plate_holes_for_pattern(
    pattern: FixtureGridPattern,
    pins: &[GridCoord],
    clamps: &[GridCoord],
) -> Result<(), String> {
    if pins.is_empty() || clamps.is_empty() {
        return Err("expected at least one pin and one clamp".to_string());
    }
    for &g in pins {
        if !hole_kind_at(pattern, g).accepts_dowel_pin() {
            return Err(format!(
                "pin ({}, {}) is incompatible with pattern {:?}",
                g.col, g.row, pattern
            ));
        }
    }
    for &g in clamps {
        if !hole_kind_at(pattern, g).accepts_clamp_bolt() {
            return Err(format!(
                "clamp ({}, {}) is incompatible with pattern {:?}",
                g.col, g.row, pattern
            ));
        }
    }
    Ok(())
}

fn then_wizard_aligns_grid_spaced_pins_and_clamps(world: &mut BddWorld) -> Result<(), StepError> {
    let out = need(world.fixture_plate.flip_outcome.as_ref(), "flip_outcome")?;
    let project = need(world.project.as_ref(), "project")?;
    ensure(
        out.vise_prep_setup_idx == Some(0)
            && out.setup1_idx == 1
            && out.setup2_idx == 2
            && project.setups.len() == 3,
        format!(
            "expected 3 setups Vise(0)->Plate1(1)->Plate2(2), got len={}",
            project.setups.len()
        ),
    )?;
    let pattern = active_plate_pattern(&project.setups[1]);
    let min_pitches = if pattern.is_staggered() { 1.0 } else { 2.0 };
    let ratio = out.pin_spacing_mm / out.grid_pitch_mm;
    ensure(
        ratio.round() >= min_pitches && (ratio - ratio.round()).abs() <= 1e-6,
        format!(
            "pin spacing {:.4} not integer multiple of pitch {:.4}",
            out.pin_spacing_mm, out.grid_pitch_mm
        ),
    )?;
    ensure(
        out.max_flip_alignment_error_mm <= 1e-6,
        format!(
            "flip alignment error {:.3e}",
            out.max_flip_alignment_error_mm
        ),
    )?;
    let s1_set: HashSet<_> = out.pin_grid_coords.iter().copied().collect();
    let s2_set: HashSet<_> = out.setup2_pin_grid_coords.iter().copied().collect();
    ensure(
        s1_set == s2_set,
        format!("Setup 2 pins {s2_set:?} != Setup 1 pins {s1_set:?}"),
    )?;
    verify_plate_holes_for_pattern(pattern, &out.pin_grid_coords, &out.clamp_grid_coords)
        .map_err(StepError::Assertion)?;

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 1))?
        .map_err(|e| StepError::Assertion(format!("plate flip Setup 1 clearances failed: {e}")))?;
    let fj_ro = clr.flip_jig_dowel_readouts.first().ok_or_else(|| {
        StepError::Assertion(
            "plate flip Setup 1 SetupClearanceReport missing flip_jig_dowel_readouts".into(),
        )
    })?;
    world.record_observation(
        "fixture_plate_wizard.dowel_sym_and_clr_mm",
        format!(
            "pins={}, sym_err={:.6}, clr={:.3}, clamps={}",
            fj_ro.pin_count,
            fj_ro.symmetry_error_mm,
            fj_ro.min_dowel_to_part_clearance_mm,
            clr.clamp_readouts.len()
        ),
    );
    ensure(
        fj_ro.symmetry_error_mm <= 1e-3 && fj_ro.min_dowel_to_part_clearance_mm > 0.0,
        format!(
            "plate flip dowel readout invalid: sym_err={:.6}, clr={:.3}",
            fj_ro.symmetry_error_mm, fj_ro.min_dowel_to_part_clearance_mm
        ),
    )?;
    ensure(
        !clr.clamp_readouts.is_empty(),
        "plate flip Setup 1 SetupClearanceReport missing clamp_readouts",
    )
}

fn then_wizard_prepares_vise_dowel_facing_and_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let project = need(world.project.as_ref(), "project")?;
    let has_dowel = project.setups[0]
        .operations
        .iter()
        .any(|o| o.kind == OperationKind::DrillBore);
    let has_face = project.setups[1]
        .operations
        .iter()
        .any(|o| o.kind == OperationKind::Facing);
    let has_tabs = project.setups[1]
        .operations
        .iter()
        .any(|o| matches!(&o.strategy, Some(StrategyParams::Contour2D(c)) if c.tabs.enabled));
    ensure(
        has_dowel && has_face && has_tabs,
        format!("missing wizard ops: dowel={has_dowel} face={has_face} tabs={has_tabs}"),
    )
}

fn then_three_setups_simulate_with_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    ensure(
        world.driver_sim_results.len() == 3,
        format!(
            "expected 3 simulated setups, got {}",
            world.driver_sim_results.len()
        ),
    )?;
    let s1 = &need(world.project.as_ref(), "project")?.setups[1];
    let sim2 = &world.driver_sim_results[2];
    ensure(
        sim2.carried_over_from_setup.as_deref() == Some(s1.name.as_str())
            || sim2.carried_over_from_setup.as_deref() == Some(s1.id.as_str()),
        format!(
            "Setup 2 carryover {:?} != Setup 1",
            sim2.carried_over_from_setup
        ),
    )?;
    for (idx, sim) in world.driver_sim_results.iter().enumerate() {
        let counts = sim.diagnostic_counts();
        ensure(
            !counts.has_any_kind(&[SimIssueKind::FixtureCollision, SimIssueKind::RapidIntoStock]),
            format!(
                "Setup #{idx} reported collision/crash ({counts:?}): {:?}",
                sim.diagnostics
            ),
        )?;
        ensure(
            counts.passed(),
            format!("Setup #{idx} critical errors: {:?}", sim.diagnostics),
        )?;
    }
    Ok(())
}

fn then_probed_pin_wcs_places_pin_at_zero_for_datum(
    world: &mut BddWorld,
    datum: DowelPinZDatum,
) -> Result<(), StepError> {
    let base_insp = need(
        world.fixture_plate.baseline_resolved.as_ref(),
        "baseline_resolved",
    )?;
    let base_c = chip_math::DVec3::new(
        0.5 * (base_insp.model_aabb_min_wcs[0] + base_insp.model_aabb_max_wcs[0]),
        0.5 * (base_insp.model_aabb_min_wcs[1] + base_insp.model_aabb_max_wcs[1]),
        0.5 * (base_insp.model_aabb_min_wcs[2] + base_insp.model_aabb_max_wcs[2]),
    );
    let label = match datum {
        DowelPinZDatum::Stock => "StockTop",
        DowelPinZDatum::Plate => "PlateTop",
    };
    let grid = need(world.fixture_plate.ref_pin_grid, "ref_pin_grid")?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| {
            StepError::Assertion(format!("probed pin query_setup_inspection failed: {e}"))
        })?;
    let pin_datum = insp.probed_pin_datum.as_ref().ok_or_else(|| {
        StepError::Assertion("SetupInspectionReport.probed_pin_datum is None".to_string())
    })?;
    verify_probed_pin_at_wcs_zero(pin_datum).map_err(StepError::Assertion)?;

    let project = need(world.project.as_ref(), "project")?;
    let pattern = active_plate_pattern(&project.setups[0]);
    let pitch = pin_datum.grid_pitch_mm;
    let pin_xy = grid_coord_to_xy_mm(DVec2::ZERO, pitch, pattern, grid);
    let shift = -pin_xy;
    let exp_xy = [base_c.x + shift.x, base_c.y + shift.y];
    let cx = 0.5 * (insp.model_aabb_min_wcs[0] + insp.model_aabb_max_wcs[0]);
    let cy = 0.5 * (insp.model_aabb_min_wcs[1] + insp.model_aabb_max_wcs[1]);
    assert_xy_near(&format!("{label} model center"), [cx, cy], exp_xy, 1e-3)?;
    assert_xy_near(
        &format!("{label} part_center_from_pin"),
        pin_datum.part_center_from_pin_xy_mm,
        exp_xy,
        1e-3,
    )?;
    match datum {
        DowelPinZDatum::Stock => ensure(
            insp.stock_aabb_max_wcs[2].abs() <= 1e-3,
            "StockTop must place stock max Z at 0",
        ),
        DowelPinZDatum::Plate => ensure(
            insp.stock_aabb_min_wcs[2].abs() <= 1e-3,
            "PlateTop must place stock min Z at 0",
        ),
    }
}

fn then_posted_gcode_has_grbl_safe_datum_callouts_for_datum(
    world: &mut BddWorld,
    datum: DowelPinZDatum,
) -> Result<(), StepError> {
    let file = need(world.posted_files.first(), "posted G-code file")?;
    verify_datum_header_contract(file, true, false, true).map_err(StepError::Assertion)?;
    let expected_marker = match datum {
        DowelPinZDatum::Stock => "Stock Top",
        DowelPinZDatum::Plate => "Plate Top",
    };
    ensure(
        file.content.contains(expected_marker),
        format!(
            "missing '{expected_marker}' Z callout in '{}'",
            file.filename
        ),
    )
}

fn then_posted_gcode_emits_shifted_toolpath_coords(world: &mut BddWorld) -> Result<(), StepError> {
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("shifted gcode setup inspect failed: {e}")))?;
    let expected_cx = 0.5 * (insp.stock_aabb_min_wcs[0] + insp.stock_aabb_max_wcs[0]);
    let file = need(world.posted_files.first(), "posted G-code file")?;
    let xs = extract_gcode_axis_coords(&file.content, 'X');
    ensure(!xs.is_empty(), "no X coordinates in posted G-code")?;
    let avg_x = xs.iter().sum::<f64>() / (xs.len() as f64);
    world.record_observation(
        "probed_pin.gcode_avg_x_vs_stock_cx",
        format!("avg_x={avg_x:.2}, expected_cx={expected_cx:.2}"),
    );
    ensure(
        (avg_x - expected_cx).abs() <= 15.0,
        format!("average X ({avg_x:.2}) did not shift toward {expected_cx:.2}"),
    )
}

fn then_setup_inspect_reports_exact_pin_to_origin_offset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let emit_probe_datum_macro = need(
        world.fixture_plate.center_wcs_datum.as_ref(),
        "center_wcs_datum",
    )?
    .emit_probe_datum_macro;
    let grid = need(world.fixture_plate.ref_pin_grid, "ref_pin_grid")?;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("setup inspect query failed: {e}")))?;
    let pin_datum = insp.probed_pin_datum.as_ref().ok_or_else(|| {
        StepError::Assertion("SetupInspectionReport.probed_pin_datum is None".to_string())
    })?;
    ensure(
        !pin_datum.wcs_anchored_to_pin && emit_probe_datum_macro,
        "expected unanchored WCS with probe macro",
    )?;

    let project = need(world.project.as_ref(), "project")?;
    let pattern = active_plate_pattern(&project.setups[0]);
    let pitch = pin_datum.grid_pitch_mm;
    let pin_xy = grid_coord_to_xy_mm(DVec2::ZERO, pitch, pattern, grid);
    let exp_pin = [pin_xy.x, pin_xy.y];
    let part_cx = 0.5 * (insp.model_aabb_min_wcs[0] + insp.model_aabb_max_wcs[0]);
    let part_cy = 0.5 * (insp.model_aabb_min_wcs[1] + insp.model_aabb_max_wcs[1]);
    assert_xy_near("pin_xy_wcs_mm", pin_datum.pin_xy_wcs_mm, exp_pin, 1e-3)?;
    assert_xy_near(
        "wcs_origin_from_pin_xy_mm",
        pin_datum.wcs_origin_from_pin_xy_mm,
        [-exp_pin[0], -exp_pin[1]],
        1e-3,
    )?;
    assert_xy_near(
        "part_center_from_pin_xy_mm",
        pin_datum.part_center_from_pin_xy_mm,
        [part_cx - exp_pin[0], part_cy - exp_pin[1]],
        1e-3,
    )
}

fn then_grbl_headers_report_offset_and_probe_macro(world: &mut BddWorld) -> Result<(), StepError> {
    let grbl = need(
        world.fixture_plate.grbl_macro_gcode.first(),
        "grbl_macro_gcode",
    )?;
    verify_datum_header_contract(grbl, false, true, true).map_err(StepError::Assertion)?;
    ensure(grbl.content.contains("GRBL"), "missing GRBL dialect marker")
}

fn then_linuxcnc_headers_report_offset_and_probe_macro(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lcnc = need(
        world.fixture_plate.linuxcnc_macro_gcode.first(),
        "linuxcnc_macro_gcode",
    )?;
    verify_datum_header_contract(lcnc, false, true, false).map_err(StepError::Assertion)?;
    ensure(
        lcnc.content.contains("LinuxCNC"),
        "missing LinuxCNC dialect marker",
    )
}

fn extract_gcode_axis_coords(gcode: &str, axis: char) -> Vec<f64> {
    let mut vals = Vec::new();
    for line in gcode.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('(') || trimmed.starts_with(';') {
            continue;
        }
        let code = trimmed.split('(').next().unwrap_or(trimmed);
        if !(code.contains("G0") || code.contains("G1")) {
            continue;
        }
        for tok in code.split_whitespace() {
            if let Some(rest) = tok.strip_prefix(axis)
                && let Ok(v) = rest.parse::<f64>()
            {
                vals.push(v);
            }
        }
    }
    vals
}
