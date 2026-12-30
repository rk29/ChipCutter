//! Extended post-processor fixture datum/probe headers, arc center & linearization modes,
//! semicolon/line-length/`M0` formatting, and rotary inter-op unwind & `ReplaceX` BDD steps:
//! - `behavior/post/fixture_datum_probe_headers.feature`
//! - `behavior/post/arc_modes_and_linearization.feature`
//! - `behavior/post/rotary_swap_and_interop_unwind.feature`

use chip_cam::{
    BoxAnchor27, Operation, OperationKind, OperationRotaryMode, PinWcsZDatum, RotaryAxisKind,
    RotaryDirection, RotaryDriveMode, RotaryPatternMode, StockAxis, StockConfig, StrategyParams,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_post::{
    ArcCenterMode, CommentStyle, PostOutputFile, PostProfile, SwapAxisTarget, ToolChangeMode,
    clone_post_profile, resolve_post_profile,
};

use crate::{
    builders::{
        tools::{ball_endmill, flat_endmill},
        world_context::{active_op_mut, active_setup_mut},
    },
    driver::DriverPostRequest,
    registry::{StepError, StepRegistry},
    steps::params::{EnableDisable, PostArcEmissionMode, PostDialect},
    world::BddWorld,
};

/// Scenario state for extended post-processor dialect, datum header, and rotary wrap steps.
#[derive(Debug, Clone, Default)]
pub struct PostDialectsDatumState {
    pub custom_dialect_profile: Option<PostProfile>,
    pub expected_max_line_length: Option<usize>,
    pub expected_bore_centers_xy: Vec<[f64; 2]>,
    pub replace_x_wrap_files: Vec<PostOutputFile>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── fixture_datum_probe_headers.feature ───────────────────────────────────────────────────
    reg.given_template(
        "the fixture-plate setup uses the {dialect:PostDialect} post-processor with WCS anchored to the datum pin and probe-datum comments {toggle:EnableDisable}",
        |world, args| {
            let dialect: PostDialect = args.param("dialect")?;
            let toggle: EnableDisable = args.param("toggle")?;
            given_fixture_plate_post_setup(
                world,
                dialect,
                WorkOffsetSlot::G54,
                [0.0, 0.0],
                toggle == EnableDisable::Enable,
            )
        },
    );
    reg.given_template(
        "the fixture-plate setup uses the {dialect:PostDialect} post-processor offset by {dx:VarNum} mm in X and {dy:VarNum} mm in Y from the datum pin with probe-datum comments {toggle:EnableDisable}",
        |world, args| {
            let dialect: PostDialect = args.param("dialect")?;
            let dx = args.var_num("dx")?;
            let dy = args.var_num("dy")?;
            let toggle: EnableDisable = args.param("toggle")?;
            given_fixture_plate_post_setup(
                world,
                dialect,
                WorkOffsetSlot::G54,
                [dx, dy],
                toggle == EnableDisable::Enable,
            )
        },
    );
    reg.given_template(
        "the fixture-plate setup uses the {dialect:PostDialect} post-processor with extended work offset G59.1 and probe-datum comments {toggle:EnableDisable}",
        |world, args| {
            let dialect: PostDialect = args.param("dialect")?;
            let toggle: EnableDisable = args.param("toggle")?;
            given_fixture_plate_post_setup(
                world,
                dialect,
                WorkOffsetSlot::G59_1,
                [0.0, 0.0],
                toggle == EnableDisable::Enable,
            )
        },
    );
    reg.then(
        "the posted G-code header reports WCS zero at the datum pin",
        |world| verify_header_wcs_zero_at_datum_pin(&world.posted_files),
    );
    reg.then_template(
        "the posted G-code header reports a datum-pin WCS offset of {dx:VarNum} mm in X and {dy:VarNum} mm in Y",
        |world, args| {
            let dx = args.var_num("dx")?;
            let dy = args.var_num("dy")?;
            verify_header_datum_pin_offset(&world.posted_files, dx, dy)
        },
    );
    reg.then_template(
        "the posted G-code emits a {dialect:PostDialect} probe-datum comment block with G38.2 and G10 L20 P{p_num:u32}",
        |world, args| {
            let dialect: PostDialect = args.param("dialect")?;
            let p_num = args.u32("p_num")?;
            verify_probe_datum_comment_block(&world.posted_files, dialect, p_num)
        },
    );
    reg.then(
        "the posted G-code selects extended work offset G59.1",
        |world| verify_emits_extended_wcs_g59_1(&world.posted_files),
    );
    reg.then(
        "the posted G-code omits the probe-datum comment block",
        |world| verify_omits_probe_datum_comment_block(&world.posted_files),
    );
    reg.then("the posted G-code emits linear cutting moves", |world| {
        verify_emits_linear_cutting_moves(&world.posted_files)
    });

    // ── arc_modes_and_linearization.feature ───────────────────────────────────────────────────
    reg.given_param(
        "a custom post-processor profile configured for {mode:PostArcEmissionMode} arc emission",
        given_custom_arc_post_profile,
    );
    reg.given(
        "a custom post-processor profile with semicolon comments, bounded line length, and M0 manual tool-change pause",
        given_semicolon_bounded_m0_post_profile,
    );
    reg.then("the posted G-code emits G90.1 absolute arc mode", |world| {
        verify_emits_g90_1_absolute_arc_mode(&world.posted_files)
    });
    reg.then(
        "the posted G-code emits G2 or G3 arcs with absolute I and J centers matching the bore",
        |world| {
            verify_arcs_have_absolute_ijk_centers(
                &world.posted_files,
                &world.post_state.dialects_datum.expected_bore_centers_xy,
            )
        },
    );
    reg.then(
        "the posted G-code emits G2 or G3 arcs using R radius words without I or J center words",
        |world| verify_arcs_use_radius_r_format(&world.posted_files),
    );
    reg.then(
        "the posted G-code emits zero G2 or G3 arc commands",
        |world| verify_zero_arc_commands(&world.posted_files),
    );
    reg.then(
        "the posted G-code emits zero helical G2 or G3 arcs with Z motion",
        |world| verify_zero_helical_arcs(&world.posted_files),
    );
    reg.then(
        "the posted G-code emits planar G2 or G3 arcs without Z motion",
        |world| verify_has_planar_arcs(&world.posted_files),
    );
    reg.then(
        "the posted G-code formats every comment with semicolon syntax",
        |world| verify_all_comments_use_semicolon(&world.posted_files),
    );
    reg.then(
        "every posted G-code line stays within the configured maximum line length",
        |world| {
            let max_len = require_state!(world.post_state.dialects_datum.expected_max_line_length);
            verify_max_line_length_bounded(&world.posted_files, max_len)
        },
    );
    reg.then(
        "the posted G-code emits M0 manual tool-change pauses between tools",
        |world| {
            let project = world.require_project()?;
            let setup = require_state!(project.setups.get(world.active_setup_idx), "active setup");
            let distinct_tools = setup
                .operations
                .iter()
                .filter(|o| !o.suppressed)
                .filter_map(|o| o.tool_id.as_ref())
                .count();
            verify_emits_m0_manual_tool_changes(&world.posted_files, distinct_tools)
        },
    );

    // ── rotary_swap_and_interop_unwind.feature ────────────────────────────────────────────────
    reg.given(
        "two consecutive continuous-spiral rotary operations with a ball-nose cutter",
        given_two_consecutive_continuous_spiral_rotary_ops,
    );
    reg.given(
        "an indexed 3-plus-1 rotary setup with operations at distinct angles",
        given_indexed_3plus1_rotary_ops_at_distinct_angles,
    );
    reg.when(
        "I post G-code using a replace-x rotary-wrap post-processor",
        when_post_replace_x_rotary_wrap,
    );
    reg.then(
        "the posted multi-operation continuous rotary G-code transitions between operations without a spurious full-revolution unwind",
        |world| verify_multi_op_continuous_rotary_no_spurious_unwind(&world.posted_files),
    );
    reg.then(
        "the posted ReplaceX rotary-wrap G-code maps circumferential motion onto the X axis without raw rotary axis commands",
        |world| {
            verify_replace_x_rotary_wrap_gcode(&world.post_state.dialects_datum.replace_x_wrap_files)
        },
    );
}

// ── Given / When Helpers ─────────────────────────────────────────────────────────────────────────

fn given_fixture_plate_post_setup(
    world: &mut BddWorld,
    dialect: PostDialect,
    wcs_slot: WorkOffsetSlot,
    offset_xy_mm: [f64; 2],
    emit_probe_macro: bool,
) -> Result<(), StepError> {
    let summary = require_state!(world.fixture_plate.plate_summary.clone(), "plate_summary");
    let plate_id = summary.fixture_id;
    let pin_id = require_state!(summary.pin_ids.into_iter().next(), "reference pin_id");

    let mut project = require_state!(world.take_project_doc(), "project");
    let cad_doc = require_state!(world.cad_doc.clone(), "cad_doc");
    let mb = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let _datum = world.driver.set_probed_pin_wcs(
        &mut project,
        0,
        &cad_doc,
        mb,
        Some((&plate_id, &pin_id, PinWcsZDatum::PlateTop)),
        emit_probe_macro,
    )?;
    world.mark_driver_exercised();

    project.setups[0].post_profile = dialect.profile_id().to_string();
    project.setups[0].wcs_slot = wcs_slot;
    project.setups[0].emit_probe_datum_macro = emit_probe_macro;
    if offset_xy_mm[0].abs() > 1e-6 || offset_xy_mm[1].abs() > 1e-6 {
        project.setups[0].wcs.additional_offset_wcs = [
            ParamLength::from_mm(offset_xy_mm[0]),
            ParamLength::from_mm(offset_xy_mm[1]),
            ParamLength::from_mm(0.0),
        ];
    }

    world.post_state.dialects_datum.custom_dialect_profile = None;
    world.install_project(project);
    Ok(())
}

fn given_custom_arc_post_profile(
    world: &mut BddWorld,
    mode: PostArcEmissionMode,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let min_hole_d = features
        .through_holes
        .iter()
        .map(|h| 2.0 * h.radius_mm)
        .fold(f64::INFINITY, f64::min);
    let bore_cutter_d = if min_hole_d.is_finite() {
        (min_hole_d * 0.5).clamp(2.0, 4.0)
    } else {
        3.0
    };
    let bore_tool = flat_endmill("bdd_arc_bore_flat", 1, bore_cutter_d)
        .flute_length(18.0)
        .stickout(26.0)
        .build();
    let bore_tool_id = bore_tool.id.clone();
    let bore_preset_id = bore_tool.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&bore_tool);
    }
    {
        let mut setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
    }
    {
        let mut op = active_op_mut(world)?;
        op.tool_id = Some(bore_tool_id);
        op.preset_id = bore_preset_id;
        if let StrategyParams::DrillBore(p) = op.strategy_mut() {
            p.bore_pitch_per_rev = Some(ParamLength::from_mm(2.0));
        }
    }

    // Compute expected bore centers in WCS for `BoxAnchor27::TOP_CENTER` origin.
    let wcs_ox = 0.5 * (features.min_mm.x + features.max_mm.x);
    let wcs_oy = 0.5 * (features.min_mm.y + features.max_mm.y);
    let centers: Vec<[f64; 2]> = features
        .through_holes
        .iter()
        .map(|h| [h.center_xy.x - wcs_ox, h.center_xy.y - wcs_oy])
        .collect();
    world.post_state.dialects_datum.expected_bore_centers_xy = centers;

    let base = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("resolve linuxcnc: {e}")))?;
    let mut prof = clone_post_profile(&base, "bdd_arc_mode", "BDD Arc Mode")
        .map_err(|e| StepError::Execution(format!("clone linuxcnc arc mode: {e}")))?;

    match mode {
        PostArcEmissionMode::AbsoluteIjkG901 => {
            prof.arc_center_mode = ArcCenterMode::AbsoluteIjk;
            prof.emit_arc_ijk_mode_code = true;
            prof.allow_arcs = true;
            prof.allow_helical_arcs = true;
            prof.max_arc_sweep_deg = 90.0;
        }
        PostArcEmissionMode::RadiusRFormat => {
            prof.arc_center_mode = ArcCenterMode::Radius;
            prof.emit_arc_ijk_mode_code = false;
            prof.allow_arcs = true;
            prof.allow_helical_arcs = true;
            prof.max_arc_sweep_deg = 90.0;
        }
        PostArcEmissionMode::LinearizedChordsNoArcs => {
            prof.allow_arcs = false;
            prof.allow_helical_arcs = false;
        }
        PostArcEmissionMode::PlanarArcsNoHelix => {
            prof.arc_center_mode = ArcCenterMode::IncrementalIjk;
            prof.allow_arcs = true;
            prof.allow_helical_arcs = false;
        }
    }

    world.post_state.dialects_datum.custom_dialect_profile = Some(prof);
    Ok(())
}

fn given_semicolon_bounded_m0_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let max_len = 52usize;
    let base = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("resolve linuxcnc: {e}")))?;
    let mut prof = clone_post_profile(&base, "bdd_semicolon_m0", "BDD Semicolon M0")
        .map_err(|e| StepError::Execution(format!("clone semicolon M0 post: {e}")))?;
    prof.comment_style = CommentStyle::Semicolon;
    prof.max_line_length = Some(max_len);
    prof.tool_change_mode = ToolChangeMode::IgnoreIfSingleTool;
    prof.tool_change_block = vec![
        "M0".to_string(),
        "; Manual pause tool T{tool_number}: {tool_desc}".to_string(),
    ];

    world.post_state.dialects_datum.expected_max_line_length = Some(max_len);
    world.post_state.dialects_datum.custom_dialect_profile = Some(prof);
    Ok(())
}

fn given_two_consecutive_continuous_spiral_rotary_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let stock_dia = world.rng.f64_step("rot_interop_dia_mm", 36.0, 44.0, 4.0);
    let stock_len = world.rng.f64_step("rot_interop_len_mm", 64.0, 80.0, 8.0);
    let ball = ball_endmill("bdd_rot_interop_ball", 1, 6.0)
        .flute_length(20.0)
        .stickout(30.0)
        .build();
    let ball_id = ball.id.clone();
    let ball_preset = ball.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&ball);
    }

    let make_spiral_op = |id: &str, name: &str, margin_start: f64, margin_end: f64| {
        let mut op = Operation::new(id, name, OperationKind::Rotary2Linear);
        op.tool_id = Some(ball_id.clone());
        op.preset_id = ball_preset.clone();
        op.passes.multiple_depths = false;
        if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
            p.pattern = RotaryPatternMode::ContinuousSpiral;
            p.stepover = ParamLength::from_mm(6.0);
            p.use_cusp_height = false;
            p.angular_sample_deg = 20.0;
            p.axial_sample_step = ParamLength::from_mm(2.0);
            p.axial_boundary.axial_margin_start = ParamLength::from_mm(margin_start);
            p.axial_boundary.axial_margin_end = ParamLength::from_mm(margin_end);
        }
        op
    };

    let op1 = make_spiral_op("op_rot_spiral_1", "Rotary Spiral Pass 1", 12.0, 12.0);
    let op2 = make_spiral_op("op_rot_spiral_2", "Rotary Spiral Pass 2", 16.0, 16.0);

    {
        let mut setup = active_setup_mut(world)?;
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
        setup.rotary.unwind_mode = chip_cl::RotaryUnwindMode::ContinuousMultiTurn;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        setup.rotary.chuck_length = ParamLength::from_mm(16.0);
        setup.rotary.chuck_diameter = ParamLength::from_mm(stock_dia + 16.0);
        setup.operations = vec![op1, op2];
    }

    world.post_state.dialects_datum.custom_dialect_profile = None;
    Ok(())
}

fn given_indexed_3plus1_rotary_ops_at_distinct_angles(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let stock_dia = world.rng.f64_step("rot_idx_swap_dia_mm", 44.0, 48.0, 2.0);
    let stock_len = world.rng.f64_step("rot_idx_swap_len_mm", 64.0, 80.0, 8.0);
    let flat = flat_endmill("bdd_rot_idx_flat", 1, 6.0)
        .flute_length(18.0)
        .stickout(28.0)
        .build();
    let flat_id = flat.id.clone();
    let flat_preset = flat.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&flat);
    }

    let make_idx_op = |id: &str, name: &str, angle_deg: f64| {
        let mut op = Operation::new(id, name, OperationKind::Facing);
        op.tool_id = Some(flat_id.clone());
        op.preset_id = flat_preset.clone();
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        op.heights.top = chip_cam::HeightSpec::new(chip_cam::HeightReference::StockTop, 0.0);
        op.heights.bottom = chip_cam::HeightSpec::new(chip_cam::HeightReference::ModelTop, 0.0);
        op.passes.multiple_depths = false;
        op
    };

    let op0 = make_idx_op("op_idx_0", "Indexed Face 0 deg", 0.0);
    let op90 = make_idx_op("op_idx_90", "Indexed Face 90 deg", 90.0);
    let op180 = make_idx_op("op_idx_180", "Indexed Face 180 deg", 180.0);

    {
        let mut setup = active_setup_mut(world)?;
        setup.post_profile = "grbl_rotary_wrap".to_string();
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(stock_dia),
            length: ParamLength::from_mm(stock_len),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.direction = RotaryDirection::RightHandCcw;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        setup.rotary.chuck_length = ParamLength::from_mm(0.0);
        setup.rotary.chuck_diameter = ParamLength::from_mm(0.0);
        setup.operations = vec![op0, op90, op180];
    }

    world.post_state.dialects_datum.custom_dialect_profile = None;
    Ok(())
}

fn when_post_replace_x_rotary_wrap(world: &mut BddWorld) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let cad_doc = require_state!(world.cad_doc.as_ref());
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let wrap_base = resolve_post_profile("grbl_rotary_wrap", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl_rotary_wrap: {e}")))?;
    let mut wrap_prof =
        clone_post_profile(&wrap_base, "bdd_replace_x_wrap", "BDD ReplaceX Wrap")
            .map_err(|e| StepError::Execution(format!("clone ReplaceX wrap post: {e}")))?;
    wrap_prof.rotary.swap_linear_axis = Some(SwapAxisTarget::ReplaceX);

    let files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &wrap_prof,
            program_stem: "bdd_replace_x_wrap",
        })?
        .map_err(|e| StepError::Execution(format!("ReplaceX rotary-wrap post failed: {e}")))?;
    world.mark_driver_exercised();
    world.post_state.dialects_datum.replace_x_wrap_files = files;
    Ok(())
}

// ── Shared G-Code Parsing Utilities ──────────────────────────────────────────────────────────────

fn strip_gcode_comments(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_paren = false;
    for ch in line.chars() {
        match ch {
            ';' if !in_paren => break,
            '(' => in_paren = true,
            ')' if in_paren => in_paren = false,
            _ if !in_paren => out.push(ch),
            _ => {}
        }
    }
    out
}

fn parse_word_f64(line: &str, prefix: char) -> Option<f64> {
    for tok in line.split_whitespace() {
        if let Some(rest) = tok.strip_prefix(prefix)
            && !rest.is_empty()
            && let Ok(v) = rest.parse::<f64>()
        {
            return Some(v);
        }
    }
    None
}

// ── Pure Read-Only Verifiers (backed by deterministic negative unit tests) ───────────────────────

/// Verifies the posted header reports `WCS Zero: At Datum Pin` and `Datum Pin:` callout.
pub fn verify_header_wcs_zero_at_datum_pin(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let nc = &files[0].content;
    ensure_step!(
        nc.contains("Datum Pin:"),
        "posted header missing 'Datum Pin:' callout"
    );
    ensure_step!(
        nc.contains("WCS Zero:     At Datum Pin"),
        "posted header missing 'WCS Zero:     At Datum Pin' callout"
    );
    Ok(())
}

/// Verifies the posted header reports `WCS from Pin:` matching `(dx_mm, dy_mm)` and probe target
/// `G10 L20` negated offsets `(-dx_mm, -dy_mm)`.
pub fn verify_header_datum_pin_offset(
    files: &[PostOutputFile],
    dx_mm: f64,
    dy_mm: f64,
) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let nc = &files[0].content;
    let wcs_line = require_step!(
        nc.lines().find(|l| l.contains("WCS from Pin:")),
        "posted header missing 'WCS from Pin:' offset line"
    );
    let actual_x = require_step!(
        parse_word_f64(wcs_line, 'X'),
        "missing X offset in '{wcs_line}'"
    );
    let actual_y = require_step!(
        parse_word_f64(wcs_line, 'Y'),
        "missing Y offset in '{wcs_line}'"
    );
    ensure_approx_eq!(
        actual_x,
        dx_mm,
        0.01,
        "WCS from Pin X offset mismatch in '{wcs_line}'"
    );
    ensure_approx_eq!(
        actual_y,
        dy_mm,
        0.01,
        "WCS from Pin Y offset mismatch in '{wcs_line}'"
    );
    let g10_line = require_step!(
        nc.lines()
            .find(|l| l.contains("G10 L20") && l.contains(" X") && l.contains(" Y")),
        "missing G10 L20 XY probe-datum comment line"
    );
    let probe_x = require_step!(
        parse_word_f64(g10_line, 'X'),
        "missing X in G10 L20 line '{g10_line}'"
    );
    let probe_y = require_step!(
        parse_word_f64(g10_line, 'Y'),
        "missing Y in G10 L20 line '{g10_line}'"
    );
    ensure_approx_eq!(
        probe_x,
        -dx_mm,
        0.01,
        "G10 L20 pin X coordinate mismatch in '{g10_line}'"
    );
    ensure_approx_eq!(
        probe_y,
        -dy_mm,
        0.01,
        "G10 L20 pin Y coordinate mismatch in '{g10_line}'"
    );
    Ok(())
}

/// Verifies the posted G-code emits the dialect-specific probe-datum comment block with `G38.2`
/// and `G10 L20 P<p_num>`.
pub fn verify_probe_datum_comment_block(
    files: &[PostOutputFile],
    dialect: PostDialect,
    p_num: u32,
) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let nc = &files[0].content;
    let expected_banner = match dialect {
        PostDialect::LinuxCnc => "PROBE DATUM SETUP [LinuxCNC RS274NGC]",
        PostDialect::Grbl | PostDialect::Carvera | PostDialect::Carvera4Axis => {
            "PROBE DATUM SETUP [GRBL/grblHAL]"
        }
    };
    ensure_step!(
        nc.contains(expected_banner),
        "missing probe datum banner '{expected_banner}'"
    );
    ensure_step!(
        nc.contains("G38.2 F100"),
        "probe datum comment block missing 'G38.2 F100'"
    );
    let g10_needle = format!("G10 L20 P{p_num}");
    ensure_step!(
        nc.contains(&g10_needle),
        "probe datum comment block missing '{g10_needle}'"
    );
    Ok(())
}

/// Verifies posted G-code selects extended work offset `G59.1` on an executable G-code line.
pub fn verify_emits_extended_wcs_g59_1(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let has_g59_1 = files[0].content.lines().any(|raw| {
        strip_gcode_comments(raw)
            .split_whitespace()
            .any(|t| t.eq_ignore_ascii_case("G59.1"))
    });
    ensure_step!(
        has_g59_1,
        "posted G-code missing executable extended WCS code 'G59.1'"
    );
    Ok(())
}

/// Verifies posted G-code omits the opt-in probe-datum comment block entirely.
pub fn verify_omits_probe_datum_comment_block(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let nc = &files[0].content;
    ensure_step!(
        !nc.contains("PROBE DATUM SETUP") && !nc.contains("G38.2") && !nc.contains("G10 L20"),
        "expected probe-datum comment block to be omitted when disabled"
    );
    Ok(())
}

/// Verifies posted G-code contains non-empty `G1` linear cutting motion blocks.
pub fn verify_emits_linear_cutting_moves(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(!files.is_empty(), "expected >= 1 posted G-code file, got 0");
    let mut g1_count = 0usize;
    let mut modal_g1 = false;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens.contains(&"G1") || tokens.contains(&"G01") {
            modal_g1 = true;
        } else if tokens
            .iter()
            .any(|t| matches!(*t, "G0" | "G00" | "G2" | "G02" | "G3" | "G03"))
        {
            modal_g1 = false;
        }
        if modal_g1
            && (parse_word_f64(&code, 'X').is_some()
                || parse_word_f64(&code, 'Y').is_some()
                || parse_word_f64(&code, 'Z').is_some())
        {
            g1_count += 1;
        }
    }
    ensure_step!(
        g1_count >= 2,
        "expected >= 2 linear cutting G1 moves, got {g1_count}"
    );
    Ok(())
}

/// Verifies posted G-code emits `G90.1` absolute arc-center mode and never emits `G91.1`.
pub fn verify_emits_g90_1_absolute_arc_mode(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let mut saw_g90_1 = false;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        for tok in code.split_whitespace() {
            ensure_step!(
                tok != "G91.1",
                "G90.1 absolute arc profile must not emit incremental G91.1 (line: `{raw}`)"
            );
            if tok == "G90.1" {
                saw_g90_1 = true;
            }
        }
    }
    ensure_step!(
        saw_g90_1,
        "posted G-code missing 'G90.1' absolute arc center mode word"
    );
    Ok(())
}

/// Verifies `G2`/`G3` arc commands emit absolute `(I, J)` centers localized at the expected bore
/// centers (and never relative offsets near `(0, 0)`).
pub fn verify_arcs_have_absolute_ijk_centers(
    files: &[PostOutputFile],
    expected_centers_xy: &[[f64; 2]],
) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1 && !expected_centers_xy.is_empty(),
        "expected 1 posted file and >= 1 bore center"
    );
    let mut exact_bore_center_arcs = 0usize;
    let mut modal_arc = false;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens
            .iter()
            .any(|t| matches!(*t, "G2" | "G02" | "G3" | "G03"))
        {
            modal_arc = true;
        } else if tokens
            .iter()
            .any(|t| matches!(*t, "G0" | "G00" | "G1" | "G01"))
        {
            modal_arc = false;
        }
        if modal_arc
            && (parse_word_f64(&code, 'I').is_some() || parse_word_f64(&code, 'J').is_some())
        {
            let i_val = require_step!(parse_word_f64(&code, 'I'), "arc missing I on `{raw}`");
            let j_val = require_step!(parse_word_f64(&code, 'J'), "arc missing J on `{raw}`");
            let near_any_bore = expected_centers_xy
                .iter()
                .any(|c| (i_val - c[0]).hypot(j_val - c[1]) <= 2.5);
            ensure_step!(
                near_any_bore,
                "absolute arc center ({i_val:.3}, {j_val:.3}) on `{raw}` is not localized near any bore center {expected_centers_xy:?}"
            );
            let exact_any_bore = expected_centers_xy
                .iter()
                .any(|c| (i_val - c[0]).abs() <= 0.05 && (j_val - c[1]).abs() <= 0.05);
            if exact_any_bore {
                exact_bore_center_arcs += 1;
            }
        }
    }
    ensure_step!(
        exact_bore_center_arcs >= 2,
        "expected >= 2 G2/G3 arcs centered exactly on a bore in absolute IJK mode, got {exact_bore_center_arcs}"
    );
    Ok(())
}

/// Verifies `G2`/`G3` arc commands use `R` radius words and emit zero `I`/`J`/`K` center words.
pub fn verify_arcs_use_radius_r_format(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let mut r_arc_count = 0usize;
    let mut modal_arc = false;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens
            .iter()
            .any(|t| matches!(*t, "G2" | "G02" | "G3" | "G03"))
        {
            modal_arc = true;
        } else if tokens
            .iter()
            .any(|t| matches!(*t, "G0" | "G00" | "G1" | "G01"))
        {
            modal_arc = false;
        }
        if modal_arc {
            ensure_step!(
                parse_word_f64(&code, 'I').is_none()
                    && parse_word_f64(&code, 'J').is_none()
                    && parse_word_f64(&code, 'K').is_none(),
                "R-format arc line must not emit I/J/K words: `{raw}`"
            );
            if let Some(r_val) = parse_word_f64(&code, 'R') {
                ensure_step!(r_val > 0.0, "R-format arc radius must be > 0, got {r_val}");
                r_arc_count += 1;
            }
        }
    }
    ensure_step!(
        r_arc_count >= 2,
        "expected >= 2 R-format G2/G3 arcs, got {r_arc_count}"
    );
    Ok(())
}

/// Verifies posted G-code contains zero `G2`/`G02`/`G3`/`G03` arc commands.
pub fn verify_zero_arc_commands(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        for tok in code.split_whitespace() {
            ensure_step!(
                !matches!(tok, "G2" | "G02" | "G3" | "G03"),
                "allow_arcs=false profile unexpectedly emitted arc command '{tok}' on `{raw}`"
            );
        }
    }
    Ok(())
}

/// Verifies posted G-code emits zero helical `G2`/`G3` arcs (no `Z` word on any arc block).
pub fn verify_zero_helical_arcs(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let mut modal_arc = false;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens
            .iter()
            .any(|t| matches!(*t, "G2" | "G02" | "G3" | "G03"))
        {
            modal_arc = true;
        } else if tokens
            .iter()
            .any(|t| matches!(*t, "G0" | "G00" | "G1" | "G01"))
        {
            modal_arc = false;
        }
        if modal_arc {
            ensure_step!(
                parse_word_f64(&code, 'Z').is_none(),
                "allow_helical_arcs=false profile unexpectedly emitted helical Z arc: `{raw}`"
            );
        }
    }
    Ok(())
}

/// Verifies posted G-code emits at least one planar `G2`/`G3` arc without a `Z` word.
pub fn verify_has_planar_arcs(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let mut planar_arcs = 0usize;
    let mut modal_arc = false;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens
            .iter()
            .any(|t| matches!(*t, "G2" | "G02" | "G3" | "G03"))
        {
            modal_arc = true;
        } else if tokens
            .iter()
            .any(|t| matches!(*t, "G0" | "G00" | "G1" | "G01"))
        {
            modal_arc = false;
        }
        if modal_arc
            && parse_word_f64(&code, 'Z').is_none()
            && (parse_word_f64(&code, 'I').is_some()
                || parse_word_f64(&code, 'J').is_some()
                || parse_word_f64(&code, 'R').is_some())
        {
            planar_arcs += 1;
        }
    }
    ensure_step!(
        planar_arcs >= 1,
        "expected >= 1 planar G2/G3 arc without Z motion, got 0"
    );
    Ok(())
}

/// Verifies every comment line uses semicolon (`;`) syntax and zero parenthesized `(` comments exist.
pub fn verify_all_comments_use_semicolon(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    let mut semi_comments = 0usize;
    for raw in files[0].content.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with(';') {
            semi_comments += 1;
        }
        ensure_step!(
            !trimmed.starts_with('('),
            "semicolon comment profile emitted parenthesized comment line: `{raw}`"
        );
    }
    ensure_step!(
        semi_comments >= 5,
        "expected >= 5 semicolon comment header lines, got {semi_comments}"
    );
    Ok(())
}

/// Verifies every line in posted output has length `<= max_line_length`.
pub fn verify_max_line_length_bounded(
    files: &[PostOutputFile],
    max_line_length: usize,
) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted file, got {}",
        files.len()
    );
    for (idx, raw) in files[0].content.lines().enumerate() {
        ensure_step!(
            raw.len() <= max_line_length,
            "line #{} length {} exceeds max_line_length {max_line_length}: `{raw}`",
            idx + 1,
            raw.len()
        );
    }
    ensure_step!(
        files[0].max_line_chars <= max_line_length,
        "PostOutputFile.max_line_chars ({}) exceeds {max_line_length}",
        files[0].max_line_chars
    );
    Ok(())
}

/// Verifies `M0` manual pause tool-change commands are emitted for each tool transition.
pub fn verify_emits_m0_manual_tool_changes(
    files: &[PostOutputFile],
    expected_tool_count: usize,
) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1 && expected_tool_count >= 2,
        "expected 1 posted file and >= 2 tools, got files={}, tools={expected_tool_count}",
        files.len()
    );
    let mut m0_count = 0usize;
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.split_whitespace().any(|t| t == "M0" || t == "M00") {
            m0_count += 1;
        }
    }
    ensure_step!(
        m0_count >= expected_tool_count,
        "expected >= {expected_tool_count} M0 manual pause commands, got {m0_count}"
    );
    Ok(())
}

/// Verifies consecutive continuous-spiral rotary operations advance past multiple revolutions
/// without a spurious multi-revolution unwind step (`|delta A| > 180°`) between adjacent moves.
pub fn verify_multi_op_continuous_rotary_no_spurious_unwind(
    files: &[PostOutputFile],
) -> Result<(), StepError> {
    ensure_step!(
        files.len() == 1,
        "expected 1 posted rotary file, got {}",
        files.len()
    );
    let mut a_angles: Vec<f64> = Vec::new();
    for raw in files[0].content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        if let Some(a_val) = parse_word_f64(&code, 'A') {
            a_angles.push(a_val);
        }
    }
    ensure_step!(
        a_angles.len() >= 10,
        "expected >= 10 rotary A moves across two spiral operations, got {}",
        a_angles.len()
    );
    let min_a = a_angles.iter().copied().fold(f64::INFINITY, f64::min);
    let max_a = a_angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    ensure_step!(
        (max_a - min_a) >= 720.0,
        "expected multi-turn continuous rotary span >= 720 deg across two ops, got {:.2} deg",
        max_a - min_a
    );
    for pair in a_angles.windows(2) {
        let step_deg = (pair[1] - pair[0]).abs();
        ensure_step!(
            step_deg <= 180.0 + 1e-3,
            "spurious rotary unwind jump detected: A{:.3} -> A{:.3} (delta={step_deg:.3} deg > 180 deg)",
            pair[0],
            pair[1]
        );
    }
    Ok(())
}

/// Verifies `ReplaceX` rotary-wrap output maps circumferential travel onto `X`, emits zero raw
/// `A`/`B`/`C` rotary axis words or `G93`, and reports the `ReplaceX` mapping warning.
pub fn verify_replace_x_rotary_wrap_gcode(files: &[PostOutputFile]) -> Result<(), StepError> {
    ensure_step!(
        !files.is_empty(),
        "ReplaceX rotary-wrap output must contain at least one file"
    );
    let file = &files[0];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut x_count = 0usize;
    for raw in file.content.lines() {
        let code = strip_gcode_comments(raw).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        ensure_step!(
            parse_word_f64(&code, 'A').is_none() && parse_word_f64(&code, 'B').is_none(),
            "ReplaceX rotary-wrap must not emit raw rotary axis word: `{raw}`"
        );
        ensure_step!(
            !code.split_whitespace().any(|t| t == "G93"),
            "ReplaceX rotary-wrap must not emit G93 inverse-time mode: `{raw}`"
        );
        if let Some(x_val) = parse_word_f64(&code, 'X') {
            min_x = min_x.min(x_val);
            max_x = max_x.max(x_val);
            x_count += 1;
        }
    }
    ensure_step!(
        x_count >= 2 && (max_x - min_x).abs() >= 10.0,
        "ReplaceX rotary-wrap did not map rotary travel onto X (count={x_count}, span={:.3})",
        max_x - min_x
    );
    ensure_step!(
        file.warnings
            .iter()
            .any(|w| w.contains("onto linear axis X")),
        "ReplaceX rotary-wrap missing warning 'onto linear axis X'; got {:?}",
        file.warnings
    );
    Ok(())
}
