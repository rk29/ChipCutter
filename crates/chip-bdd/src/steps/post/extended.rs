//! Extended Domain 6A BDD steps: split-by-tool posting, inch/canned-drill & 4th-axis rotary
//! dialects, built-in profile read-only guards, unsafe input & CLI pre-post crash gates,
//! and machine definition travel-envelope validation.

use std::process::ExitCode;

use chip_cad::{CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, DrillCycleKind, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, Operation, OperationKind, RotaryAxisKind,
    RotaryDirection, RotaryDriveMode, RotaryPatternMode, Setup, StockAxis, StockConfig,
    StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_cl::ClEvent;
use chip_machines::builtin_machine_definitions;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, MM_PER_INCH, ParamLength};
use chip_post::{
    PostError, PostOutputFile, PostUnits, SwapAxisTarget, ToolChangeMode, builtin_post_profiles,
    clone_post_profile, resolve_post_profile,
};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    compute_sha256_hex, create_private_temp_extract_dir, generate_project_blocking,
};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library,
};

use crate::{
    driver::DriverPostRequest,
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // File 1: split_by_tool_and_dialects.feature
    reg.given(
        "a project targeting a split-by-tool post-processor profile",
        given_project_targeting_split_by_tool_post,
    );
    reg.then(
        "the posted output contains separate ordered G-code files per tool with setup header summaries and no automatic tool-change commands",
        then_split_by_tool_files_ordered_with_headers_and_no_m6,
    );

    reg.given(
        "a setup containing a generated peck-drilling operation across cylindrical holes",
        given_setup_with_generated_peck_drilling,
    );
    reg.when(
        "I post the drilling setup with an inch native canned-cycle post-processor and with a cycle-expanding post-processor",
        when_post_drilling_native_and_expanded_inch,
    );
    reg.then(
        "the native output emits inch mode with canned drill cycles at scaled hole coordinates while the expanded output emits linear peck moves without canned cycle commands",
        then_verify_inch_native_and_expanded_drilling,
    );

    reg.given(
        "a 4th-axis rotary setup containing a generated simultaneous rotary operation",
        given_rotary_4axis_setup_with_simultaneous_op,
    );
    reg.when(
        "I post the 4th-axis setup with a simultaneous 4th-axis post-processor and with a rotary-wrap post-processor",
        when_post_rotary_4axis_and_wrap,
    );
    reg.then(
        "the simultaneous 4th-axis G-code emits inverse-time feedrates with rotary axis motion and restores feed-per-minute mode while the rotary-wrap G-code maps rotary travel onto the configured linear axis",
        then_verify_rotary_4axis_and_wrap,
    );

    // File 2: post_safety_and_profile_guards.feature
    reg.given(
        "a built-in read-only post-processor profile",
        given_builtin_readonly_post_profile,
    );
    reg.when(
        "I attempt to modify, delete, or overwrite the built-in post-processor profile",
        when_attempt_modify_delete_or_overwrite_builtin_post_profile,
    );
    reg.when(
        "I clone the built-in post-processor profile to a custom profile and update its coordinate precision",
        when_clone_and_update_custom_post_profile,
    );
    reg.when(
        "I delete the custom post-processor profile",
        when_delete_custom_post_profile,
    );
    reg.then(
        "direct modification, deletion, and overwriting of the built-in post-processor profile are rejected",
        then_builtin_post_profile_guards_reject_mutations,
    );
    reg.then(
        "the cloned custom post-processor profile reloads with its updated coordinate precision",
        then_cloned_custom_post_profile_reloads_with_updates,
    );
    reg.then(
        "the deleted custom post-processor profile is no longer listed",
        then_deleted_custom_post_profile_no_longer_listed,
    );

    reg.given(
        "a setup with no enabled operations and a custom post-processor profile containing unsafe injected control characters",
        given_empty_setup_and_unsafe_control_char_post,
    );
    reg.when(
        "I attempt to post G-code for the empty setup",
        when_attempt_post_empty_setup,
    );
    reg.when(
        "I attempt to post G-code using the post-processor profile with unsafe injected control characters",
        when_attempt_post_with_unsafe_control_chars,
    );
    reg.then(
        "G-code posting rejects the empty setup with a clear error",
        then_post_rejects_empty_setup,
    );
    reg.then(
        "G-code posting rejects the unsafe injected control characters with a clear error",
        then_post_rejects_unsafe_control_chars,
    );

    reg.given(
        "a saved project on disk whose generated setup causes a critical crash in stock simulation",
        given_saved_project_with_critical_sim_crash,
    );
    reg.when(
        "I run command-line build for the project",
        when_run_cli_build_for_project,
    );
    reg.then(
        "the command-line build fails and writes no G-code files to the output directory",
        then_verify_cli_build_blocked_no_gcode,
    );

    // File 3: machine_definitions_and_limits.feature
    reg.given(
        "a built-in read-only machine profile",
        given_builtin_readonly_machine_profile,
    );
    reg.when(
        "I attempt to modify, delete, or overwrite the built-in machine profile",
        when_attempt_modify_delete_or_overwrite_builtin_machine_profile,
    );
    reg.when(
        "I clone the built-in machine profile to a custom machine and update its travel limits",
        when_clone_and_update_custom_machine_profile,
    );
    reg.then(
        "direct modification, deletion, and overwriting of the built-in machine profile are rejected",
        then_builtin_machine_profile_guards_reject_mutations,
    );
    reg.then(
        "the built-in machine profile remains read-only",
        then_builtin_machine_profile_remains_readonly,
    );
    reg.then(
        "the cloned custom machine persists its updated travel limits and tool library",
        then_cloned_custom_machine_persists_limits_and_tools,
    );

    reg.given(
        "a project whose setup raw stock exceeds the target machine's travel limits",
        given_project_with_stock_exceeding_machine_travel,
    );
    reg.when(
        "I validate the project against its target machine profile",
        when_validate_project_against_target_machine,
    );
    reg.then(
        "project validation emits a travel-limit warning identifying the oversized stock and target machine",
        then_verify_travel_limit_warning,
    );
}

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

// ── Scenario 1: Split-by-tool posting ───────────────────────────────────────────────────────────

fn given_project_targeting_split_by_tool_post(world: &mut BddWorld) -> Result<(), StepError> {
    let split_profiles: Vec<_> = builtin_post_profiles()
        .into_iter()
        .filter(|p| p.tool_change_mode == ToolChangeMode::SplitFilesByTool && !p.rotary.enabled)
        .collect();
    let profile = world
        .rng
        .pick("split_post_profile_id", &split_profiles)
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("no built-in SplitFilesByTool post profile found".to_string())
        })?;

    let lx = world.rng.f64_step("split_plate_x_mm", 50.0, 80.0, 5.0);
    let ly = world.rng.f64_step("split_plate_y_mm", 40.0, 65.0, 5.0);
    let lz = world.rng.f64_step("split_plate_z_mm", 10.0, 16.0, 2.0);
    let suffix = world.rng.u32_range("split_job_suffix", 100, 999);
    let step =
        build_parametric_plate_step("bdd_split_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_split_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load split part STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new(format!("Split Tool Job {suffix}"));
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_split_part.step", &sha));
    let mut setup = Setup::new(
        "setup_1",
        format!("Setup 1 Split {suffix}"),
        WorkOffsetSlot::G54,
    );
    setup.post_profile = profile.id;
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + 1.5),
        round_increment_mm: None,
    };
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_split_part.step", step.into_bytes());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

/// Verifies split-by-tool multi-file output: one ordered file per tool transition, complete setup
/// header summaries, and zero `M6`/`M06` commands. Exposed publicly for negative unit testing.
pub fn verify_split_by_tool_output(
    files: &[PostOutputFile],
    expected_tools: &[u32],
    project_name: &str,
    setup_name: &str,
) -> Result<(), StepError> {
    if expected_tools.len() < 2 {
        return Err(StepError::Assertion(format!(
            "split-by-tool test requires at least 2 distinct tools, got {expected_tools:?}"
        )));
    }
    if files.len() != expected_tools.len() {
        return Err(StepError::Assertion(format!(
            "expected {} split G-code files for tool sequence {:?}, got {}",
            expected_tools.len(),
            expected_tools,
            files.len()
        )));
    }
    for (idx, (file, &expected_t)) in files.iter().zip(expected_tools.iter()).enumerate() {
        let expected_tag = format!("_{:02}_T{expected_t}_", idx + 1);
        if !file.filename.contains(&expected_tag) {
            return Err(StepError::Assertion(format!(
                "split file #{idx} filename '{}' does not contain ordered tool tag '{expected_tag}'",
                file.filename
            )));
        }
        if file.tool_numbers != vec![expected_t] {
            return Err(StepError::Assertion(format!(
                "split file '{}' reported tool_numbers {:?}, expected [{}]",
                file.filename, file.tool_numbers, expected_t
            )));
        }
        for required_header in [
            "Project:",
            project_name,
            "Setup:",
            setup_name,
            "Stock:",
            "Safe Z:",
            "Tools Used:",
            &format!("T{expected_t}:"),
            "Est. Cycle:",
        ] {
            if !file.content.contains(required_header) {
                return Err(StepError::Assertion(format!(
                    "split file '{}' missing setup header field '{required_header}'",
                    file.filename
                )));
            }
        }
        for raw_line in file.content.lines() {
            let code = strip_gcode_comments(raw_line).trim().to_ascii_uppercase();
            for tok in code.split_whitespace() {
                if tok == "M6" || tok == "M06" {
                    return Err(StepError::Assertion(format!(
                        "split-by-tool file '{}' must not emit automatic tool-change command '{tok}' (line: `{raw_line}`)",
                        file.filename
                    )));
                }
            }
        }
    }
    Ok(())
}

fn then_split_by_tool_files_ordered_with_headers_and_no_m6(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    let mut expected_tools = Vec::new();
    for op in &setup.operations {
        if op.suppressed {
            continue;
        }
        let tid = op
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState(format!("tool_id on op '{}'", op.name)))?;
        let tool = project
            .tool(tid)
            .ok_or_else(|| StepError::MissingState(format!("embedded tool '{tid}'")))?;
        expected_tools.push(tool.tool_number);
    }

    verify_split_by_tool_output(
        &world.posted_files,
        &expected_tools,
        &project.project_name,
        &setup.name,
    )
}

// ── Scenario 2: Inch units & native vs expanded canned drill cycles ─────────────────────────────

fn make_twist_drill(tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(format!("bdd_drill_t{tool_number}")),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm Twist Drill T{tool_number}"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 32.0,
        geometry: CutterGeometry::TwistDrill {
            diameter_mm,
            flute_length_mm: 24.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: diameter_mm,
            point_angle_deg: 118.0,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "drill_al",
            name: "Aluminum Drill",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 60.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 3.0,
            default_stepover_mm: diameter_mm * 0.5,
            coolant_override: Some(CoolantMode::Flood),
        })],
    }
}

fn given_setup_with_generated_peck_drilling(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("drill_plate_x_mm", 70.0, 96.0, 4.0);
    let ly = world.rng.f64_step("drill_plate_y_mm", 52.0, 72.0, 4.0);
    let lz = world.rng.f64_step("drill_plate_z_mm", 12.0, 18.0, 2.0);
    let hole_count = world.rng.usize_range("drill_hole_count", 2, 4);
    let hole_radius = world.rng.f64_step("drill_hole_radius_mm", 2.0, 3.0, 0.5);
    let peck_q = world.rng.f64_step("drill_peck_q_mm", 2.0, 4.0, 0.5);
    let tool_num = world.rng.u32_range("drill_tool_num", 1, 10);

    let mut holes = Vec::with_capacity(hole_count);
    let spacing_x = (lx - 24.0) / (hole_count as f64);
    for i in 0..hole_count {
        let cx = 12.0 + spacing_x * (i as f64 + 0.5);
        let cy_off = if i % 2 == 0 { -6.0 } else { 6.0 };
        let cy = (ly * 0.5 + cy_off).clamp(12.0, ly - 12.0);
        holes.push((cx, cy, hole_radius));
    }

    let step = build_parametric_plate_step(
        "bdd_drill_plate.step",
        [lx, ly, lz],
        0.0,
        &holes,
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_drill_plate.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load drill plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Inch Canned Drill Job");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_drill_plate.step", &sha));
    let drill = make_twist_drill(tool_num, hole_radius * 2.0);
    project.ensure_tool_embedded(&drill);

    let mut setup = Setup::new("setup_1", "Setup 1 — Drilling", WorkOffsetSlot::G54);
    setup.post_profile = "linuxcnc".to_string();
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let mut op = Operation::new("op_peck_drill", "Deep Peck Drill", OperationKind::DrillBore);
    op.tool_id = Some(drill.id.clone());
    op.preset_id = drill.presets.first().map(|p| p.id.clone());
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::DeepPeck;
        p.peck_depth = ParamLength::from_mm(peck_q);
        p.decreasing_peck_factor = None;
        p.tip_breakthrough = false;
    }

    let mut seen_centers: Vec<(i64, i64)> = Vec::new();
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
            if !seen_centers.contains(&key)
                && let Some(binding) = doc.bind_face(face.id)
            {
                seen_centers.push(key);
                op.selections
                    .push(GeometrySelectionItem::CylindricalHole { binding });
            }
        }
    }
    if op.selections.len() != hole_count {
        return Err(StepError::Execution(format!(
            "expected {hole_count} unique internal cylindrical holes, bound {}",
            op.selections.len()
        )));
    }
    setup.operations.push(op);
    project.setups = vec![setup];

    let batch = generate_project_blocking(
        &mut project,
        &doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "peck drill generation errors: {:?}",
            batch.errors
        )));
    }

    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(&project, 0, 0, world.cad_revision)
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

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_drill_plate.step", step.into_bytes());
    world.active_setup_idx = 0;
    world.post_state.expected_drill_holes_wcs_mm = expected_holes;
    Ok(())
}

fn when_post_drilling_native_and_expanded_inch(world: &mut BddWorld) -> Result<(), StepError> {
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

    let base = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("resolve linuxcnc post: {e}")))?;

    let mut native_inch = clone_post_profile(&base, "bdd_inch_native", "BDD Inch Native")
        .map_err(|e| StepError::Execution(format!("clone inch native post: {e}")))?;
    native_inch.units = PostUnits::Inch;
    native_inch.coord_decimals = 4;
    native_inch.expand_drill_cycles = false;

    let mut expanded_inch = clone_post_profile(&base, "bdd_inch_expanded", "BDD Inch Expanded")
        .map_err(|e| StepError::Execution(format!("clone inch expanded post: {e}")))?;
    expanded_inch.units = PostUnits::Inch;
    expanded_inch.coord_decimals = 4;
    expanded_inch.expand_drill_cycles = true;

    let native_files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &native_inch,
            program_stem: "bdd_drill_native_in",
        })?
        .map_err(|e| StepError::Execution(format!("native inch drill post failed: {e}")))?;

    let expanded_files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &expanded_inch,
            program_stem: "bdd_drill_expanded_in",
        })?
        .map_err(|e| StepError::Execution(format!("expanded inch drill post failed: {e}")))?;
    world.mark_driver_exercised();

    world.post_state.drill_native_inch_files = native_files;
    world.post_state.drill_expanded_inch_files = expanded_files;
    Ok(())
}

/// Verifies inch (`G20`) native canned peck drill cycles (`G83`/`G80`) with inch-scaled coordinates
/// vs expanded linear peck moves with zero canned cycle codes. Exposed publicly for negative tests.
pub fn verify_inch_native_and_expanded_drill_gcode(
    native_files: &[PostOutputFile],
    expanded_files: &[PostOutputFile],
    expected_holes_mm: &[[f64; 3]],
) -> Result<(), StepError> {
    if native_files.len() != 1 || expanded_files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 native and 1 expanded G-code file, got {} and {}",
            native_files.len(),
            expanded_files.len()
        )));
    }
    let native_code = &native_files[0].content;
    let expanded_code = &expanded_files[0].content;

    // 1. Native output: G20 (not G21), G83 cycles matching every scaled hole, and G80 cancel.
    let mut native_has_g20 = false;
    let mut native_has_g80 = false;
    let mut g83_holes_in: Vec<[f64; 3]> = Vec::new();
    for raw_line in native_code.lines() {
        let code = strip_gcode_comments(raw_line).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens.contains(&"G20") {
            native_has_g20 = true;
        }
        if tokens.contains(&"G21") {
            return Err(StepError::Assertion(format!(
                "inch native output unexpectedly emitted metric G21 on line: `{raw_line}`"
            )));
        }
        if tokens.contains(&"G80") {
            native_has_g80 = true;
        }
        if tokens.contains(&"G83") {
            let x = parse_word_f64(&code, 'X').ok_or_else(|| {
                StepError::Assertion(format!("G83 line missing X coordinate: `{raw_line}`"))
            })?;
            let y = parse_word_f64(&code, 'Y').ok_or_else(|| {
                StepError::Assertion(format!("G83 line missing Y coordinate: `{raw_line}`"))
            })?;
            let z = parse_word_f64(&code, 'Z').ok_or_else(|| {
                StepError::Assertion(format!("G83 line missing Z coordinate: `{raw_line}`"))
            })?;
            let q = parse_word_f64(&code, 'Q').ok_or_else(|| {
                StepError::Assertion(format!("G83 line missing Q peck depth: `{raw_line}`"))
            })?;
            if q <= 0.0 {
                return Err(StepError::Assertion(format!(
                    "G83 peck depth Q must be positive, got {q} on `{raw_line}`"
                )));
            }
            g83_holes_in.push([x, y, z]);
        }
    }
    if !native_has_g20 {
        return Err(StepError::Assertion(
            "inch native canned-cycle output did not emit G20 inch mode".to_string(),
        ));
    }
    if !native_has_g80 {
        return Err(StepError::Assertion(
            "inch native canned-cycle output did not cancel canned cycle with G80".to_string(),
        ));
    }
    if g83_holes_in.len() != expected_holes_mm.len() {
        return Err(StepError::Assertion(format!(
            "expected {} G83 canned drill blocks, got {}",
            expected_holes_mm.len(),
            g83_holes_in.len()
        )));
    }
    for (idx, (&actual_in, &exp_mm)) in g83_holes_in
        .iter()
        .zip(expected_holes_mm.iter())
        .enumerate()
    {
        let exp_in = [
            exp_mm[0] / MM_PER_INCH,
            exp_mm[1] / MM_PER_INCH,
            exp_mm[2] / MM_PER_INCH,
        ];
        for axis in 0..3 {
            if (actual_in[axis] - exp_in[axis]).abs() > 1e-3 {
                return Err(StepError::Assertion(format!(
                    "G83 hole #{idx} axis {axis} inch coordinate {:.4} differs from expected {:.4}",
                    actual_in[axis], exp_in[axis]
                )));
            }
        }
    }

    // 2. Expanded output: G20, ZERO canned cycle commands (G73/G81/G82/G83), linear G1 plunges reaching bottom Z in inches.
    let mut exp_has_g20 = false;
    let mut g1_plunge_count = 0usize;
    let mut min_z_in = f64::INFINITY;
    let mut cur_motion: Option<&str> = None;
    for raw_line in expanded_code.lines() {
        let code = strip_gcode_comments(raw_line).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens.contains(&"G20") {
            exp_has_g20 = true;
        }
        for banned in ["G73", "G81", "G82", "G83"] {
            if tokens.contains(&banned) {
                return Err(StepError::Assertion(format!(
                    "expanded drill output must not emit canned cycle {banned} (line: `{raw_line}`)"
                )));
            }
        }
        if tokens.contains(&"G0") {
            cur_motion = Some("G0");
        } else if tokens.contains(&"G1") {
            cur_motion = Some("G1");
        }
        if cur_motion == Some("G1")
            && let Some(z) = parse_word_f64(&code, 'Z')
        {
            g1_plunge_count += 1;
            min_z_in = min_z_in.min(z);
        }
    }
    if !exp_has_g20 {
        return Err(StepError::Assertion(
            "expanded inch drill output did not emit G20 inch mode".to_string(),
        ));
    }
    if g1_plunge_count < expected_holes_mm.len() * 2 {
        return Err(StepError::Assertion(format!(
            "expanded peck drill output expected multiple G1 Z peck plunges (>= {}), got {g1_plunge_count}",
            expected_holes_mm.len() * 2
        )));
    }
    let exp_min_z_in = expected_holes_mm
        .iter()
        .map(|h| h[2] / MM_PER_INCH)
        .fold(f64::INFINITY, f64::min);
    if (min_z_in - exp_min_z_in).abs() > 2e-3 {
        return Err(StepError::Assertion(format!(
            "expanded drill minimum Z {min_z_in:.4} in does not reach expected hole bottom {exp_min_z_in:.4} in"
        )));
    }
    Ok(())
}

fn then_verify_inch_native_and_expanded_drilling(world: &mut BddWorld) -> Result<(), StepError> {
    verify_inch_native_and_expanded_drill_gcode(
        &world.post_state.drill_native_inch_files,
        &world.post_state.drill_expanded_inch_files,
        &world.post_state.expected_drill_holes_wcs_mm,
    )
}

// ── Scenario 3: Simultaneous 4th-axis G93 vs rotary-wrap linear-axis mapping ────────────────────

fn given_rotary_4axis_setup_with_simultaneous_op(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_dia = world.rng.f64_step("rotary_stock_dia_mm", 36.0, 48.0, 4.0);
    let stock_len = world.rng.f64_step("rotary_stock_len_mm", 64.0, 88.0, 8.0);
    let part_w = stock_dia * 0.52;
    let step = build_parametric_plate_step(
        "bdd_rotary_part.step",
        [stock_len * 0.7, part_w, part_w],
        0.0,
        &[],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_rotary_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load rotary STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("4th-Axis Simultaneous Rotary Job");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_rotary_part.step", &sha));
    let starter = default_starter_tool_library();
    let ball = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter BallEndmill".to_string()))?;
    project.ensure_tool_embedded(&ball);

    let mut setup = Setup::new("setup_1", "Setup 1 — 4th-Axis Rotary", WorkOffsetSlot::G54);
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

    let mut op = Operation::new(
        "op_rotary_spiral",
        "4-Axis Spiral Finish",
        OperationKind::Rotary2Linear,
    );
    op.tool_id = Some(ball.id.clone());
    op.preset_id = ball.presets.first().map(|p| p.id.clone());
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
    setup.operations.push(op);
    project.setups = vec![setup];

    let batch = generate_project_blocking(
        &mut project,
        &doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "4th-axis rotary generation errors: {:?}",
            batch.errors
        )));
    }

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_rotary_part.step", step.into_bytes());
    world.active_setup_idx = 0;
    Ok(())
}

fn when_post_rotary_4axis_and_wrap(world: &mut BddWorld) -> Result<(), StepError> {
    let sim_post_id = *world
        .rng
        .pick("rotary_4axis_post_id", &["linuxcnc_4axis", "grblhal_4axis"])
        .ok_or_else(|| StepError::Execution("failed to pick 4-axis post profile".to_string()))?;
    let swap_target = *world
        .rng
        .pick(
            "rotary_wrap_swap_axis",
            &[SwapAxisTarget::ReplaceY, SwapAxisTarget::ReplaceX],
        )
        .ok_or_else(|| StepError::Execution("failed to pick rotary wrap axis".to_string()))?;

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

    let sim_prof = resolve_post_profile(sim_post_id, None)
        .map_err(|e| StepError::Execution(format!("resolve '{sim_post_id}': {e}")))?;
    let wrap_base = resolve_post_profile("grbl_rotary_wrap", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl_rotary_wrap: {e}")))?;
    let mut wrap_prof = clone_post_profile(&wrap_base, "bdd_rotary_wrap", "BDD Rotary Wrap")
        .map_err(|e| StepError::Execution(format!("clone rotary wrap post: {e}")))?;
    wrap_prof.rotary.swap_linear_axis = Some(swap_target);

    let sim_files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &sim_prof,
            program_stem: "bdd_rotary_4axis",
        })?
        .map_err(|e| StepError::Execution(format!("4-axis G93 post failed: {e}")))?;

    let wrap_files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &wrap_prof,
            program_stem: "bdd_rotary_wrap",
        })?
        .map_err(|e| StepError::Execution(format!("rotary-wrap post failed: {e}")))?;
    world.mark_driver_exercised();

    world.post_state.rotary_4axis_files = sim_files;
    world.post_state.rotary_wrap_files = wrap_files;
    world.post_state.rotary_wrap_swap_target = Some(swap_target);
    Ok(())
}

/// Verifies simultaneous 4th-axis `G93` inverse-time feedrates + `A` words + `G94` restoration,
/// and rotary-wrap linear-axis substitution with zero `A` words. Exposed publicly for negative tests.
pub fn verify_rotary_4axis_and_wrap_gcode(
    sim_files: &[PostOutputFile],
    wrap_files: &[PostOutputFile],
    swap_target: SwapAxisTarget,
) -> Result<(), StepError> {
    if sim_files.is_empty() || wrap_files.is_empty() {
        return Err(StepError::Assertion(
            "both simultaneous 4th-axis and rotary-wrap outputs must contain at least one file"
                .to_string(),
        ));
    }

    // 1. Simultaneous 4th-axis G93 check
    let sim_content = &sim_files[0].content;
    let mut in_g93 = false;
    let mut saw_g93 = false;
    let mut g93_rotary_blocks = 0usize;
    let mut restored_g94_after_g93 = false;

    for raw_line in sim_content.lines() {
        let code = strip_gcode_comments(raw_line).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens.contains(&"G93") {
            in_g93 = true;
            saw_g93 = true;
        }
        if tokens.contains(&"G94") {
            if saw_g93 {
                restored_g94_after_g93 = true;
            }
            in_g93 = false;
        }
        if in_g93 {
            let has_a = parse_word_f64(&code, 'A').is_some();
            let has_f = parse_word_f64(&code, 'F').is_some();
            if has_a {
                if !has_f {
                    return Err(StepError::Assertion(format!(
                        "G93 inverse-time rotary block missing mandatory F word: `{raw_line}`"
                    )));
                }
                g93_rotary_blocks += 1;
            }
        }
    }
    if !saw_g93 || g93_rotary_blocks == 0 {
        return Err(StepError::Assertion(format!(
            "simultaneous 4th-axis output must emit G93 inverse-time blocks with rotary A moves (saw_g93={saw_g93}, blocks={g93_rotary_blocks})"
        )));
    }
    if !restored_g94_after_g93 {
        return Err(StepError::Assertion(
            "simultaneous 4th-axis output must restore G94 feed-per-minute mode after G93"
                .to_string(),
        ));
    }

    // 2. Rotary-wrap swapped linear axis check
    let target_axis = match swap_target {
        SwapAxisTarget::ReplaceY => 'Y',
        SwapAxisTarget::ReplaceX => 'X',
    };
    let wrap_file = &wrap_files[0];
    let mut min_mapped = f64::INFINITY;
    let mut max_mapped = f64::NEG_INFINITY;
    let mut mapped_word_count = 0usize;

    for raw_line in wrap_file.content.lines() {
        let code = strip_gcode_comments(raw_line).trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        if parse_word_f64(&code, 'A').is_some() {
            return Err(StepError::Assertion(format!(
                "rotary-wrap output must not emit raw rotary A word: `{raw_line}`"
            )));
        }
        if code.split_whitespace().any(|t| t == "G93") {
            return Err(StepError::Assertion(format!(
                "rotary-wrap output must not emit G93 inverse-time mode: `{raw_line}`"
            )));
        }
        if let Some(val) = parse_word_f64(&code, target_axis) {
            min_mapped = min_mapped.min(val);
            max_mapped = max_mapped.max(val);
            mapped_word_count += 1;
        }
    }
    if mapped_word_count < 3 || (max_mapped - min_mapped).abs() < 10.0 {
        return Err(StepError::Assertion(format!(
            "rotary-wrap output did not map rotary travel onto linear axis {target_axis} (count={mapped_word_count}, span={:.3})",
            max_mapped - min_mapped
        )));
    }
    let expected_warn_fragment = format!("onto linear axis {target_axis}");
    if !wrap_file
        .warnings
        .iter()
        .any(|w| w.contains(&expected_warn_fragment))
    {
        return Err(StepError::Assertion(format!(
            "rotary-wrap output missing expected warning '{expected_warn_fragment}'; got {:?}",
            wrap_file.warnings
        )));
    }
    Ok(())
}

fn then_verify_rotary_4axis_and_wrap(world: &mut BddWorld) -> Result<(), StepError> {
    let swap_target = world
        .post_state
        .rotary_wrap_swap_target
        .ok_or_else(|| StepError::MissingState("rotary_wrap_swap_target".to_string()))?;
    verify_rotary_4axis_and_wrap_gcode(
        &world.post_state.rotary_4axis_files,
        &world.post_state.rotary_wrap_files,
        swap_target,
    )
}

// ── Scenario 4: Built-in post-processor guards & custom cloning ─────────────────────────────────

fn given_builtin_readonly_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtins = builtin_post_profiles();
    let picked = world
        .rng
        .pick("guard_builtin_post_id", &builtins)
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in post profiles available".to_string()))?;
    let suffix = world.rng.u32_range("custom_post_suffix", 100, 999);
    let custom_decimals = world.rng.usize_range("custom_post_decimals", 2, 5);
    let cfg_dir = create_private_temp_extract_dir("bdd_post_guard")
        .map_err(|e| StepError::Execution(format!("create post guard temp dir: {e}")))?;

    world.post_state.builtin_post_profile = Some(picked);
    world.post_state.post_guard_temp_guard = Some(TempExtractGuard::new(cfg_dir.clone()));
    world.post_state.post_guard_cfg_dir = Some(cfg_dir);
    world.post_state.post_guard_custom_id = format!("shop_custom_post_{suffix}");
    world.post_state.post_guard_custom_name = format!("Shop Custom {suffix}");
    world.post_state.post_guard_expected_decimals = custom_decimals;
    Ok(())
}

fn when_attempt_modify_delete_or_overwrite_builtin_post_profile(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_post_profile
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_post_profile".to_string()))?;
    let cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_decimals = world.post_state.post_guard_expected_decimals;

    let errs = crate::workflows::profile_guards::probe_builtin_post_profile_guards(
        &mut *world.driver,
        &cfg_dir,
        &builtin,
        custom_decimals,
    )?;
    world.mark_driver_exercised();

    world.post_state.post_guard_save_err = errs.save_builtin_err;
    world.post_state.post_guard_delete_err = errs.delete_builtin_err;
    world.post_state.post_guard_shadow_clone_err = errs.shadow_clone_err;
    Ok(())
}

fn when_clone_and_update_custom_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_post_profile
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_post_profile".to_string()))?;
    let cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.post_guard_custom_id.clone();
    let custom_name = world.post_state.post_guard_custom_name.clone();
    let custom_decimals = world.post_state.post_guard_expected_decimals;

    let reloaded_custom = crate::workflows::profile_guards::clone_and_edit_custom_post_profile(
        &mut *world.driver,
        &cfg_dir,
        &builtin,
        &custom_id,
        &custom_name,
        custom_decimals,
    )?;
    world.mark_driver_exercised();

    world.post_state.post_guard_reloaded_custom = reloaded_custom;
    Ok(())
}

fn when_delete_custom_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.post_guard_custom_id.clone();

    let custom_deleted = crate::workflows::profile_guards::delete_custom_post_profile(
        &mut *world.driver,
        &cfg_dir,
        &custom_id,
    )?;
    world.mark_driver_exercised();

    world.post_state.post_guard_custom_deleted = custom_deleted;
    Ok(())
}

fn then_builtin_post_profile_guards_reject_mutations(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if !matches!(
        world.post_state.post_guard_save_err,
        Some(PostError::BuiltInReadOnly { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "saving built-in post profile must fail with BuiltInReadOnly, got {:?}",
            world.post_state.post_guard_save_err
        )));
    }
    if !matches!(
        world.post_state.post_guard_delete_err,
        Some(PostError::BuiltInReadOnly { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "deleting built-in post profile must fail with BuiltInReadOnly, got {:?}",
            world.post_state.post_guard_delete_err
        )));
    }
    if !matches!(
        world.post_state.post_guard_shadow_clone_err,
        Some(PostError::BuiltInReadOnly { .. })
    ) {
        return Err(StepError::Assertion(format!(
            "cloning onto built-in post ID must fail with BuiltInReadOnly, got {:?}",
            world.post_state.post_guard_shadow_clone_err
        )));
    }
    Ok(())
}

fn then_cloned_custom_post_profile_reloads_with_updates(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let reloaded = world
        .post_state
        .post_guard_reloaded_custom
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom post '{}' was not discovered after saving",
                world.post_state.post_guard_custom_id
            ))
        })?;
    if reloaded.is_builtin {
        return Err(StepError::Assertion(
            "cloned custom post profile must not be marked is_builtin".to_string(),
        ));
    }
    if reloaded.coord_decimals != world.post_state.post_guard_expected_decimals {
        return Err(StepError::Assertion(format!(
            "reloaded custom post coord_decimals {} != expected {}",
            reloaded.coord_decimals, world.post_state.post_guard_expected_decimals
        )));
    }
    Ok(())
}

fn then_deleted_custom_post_profile_no_longer_listed(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if !world.post_state.post_guard_custom_deleted {
        return Err(StepError::Assertion(
            "custom post profile still discovered after deletion".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 5: Empty setup & unsafe control characters ─────────────────────────────────────────

fn given_empty_setup_and_unsafe_control_char_post(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("unsafe_plate_x_mm", 40.0, 64.0, 4.0);
    let ly = world.rng.f64_step("unsafe_plate_y_mm", 36.0, 56.0, 4.0);
    let lz = world.rng.f64_step("unsafe_plate_z_mm", 10.0, 14.0, 2.0);
    let ctrl_char = *world
        .rng
        .pick("unsafe_ctrl_char", &['\n', '\r'])
        .ok_or_else(|| StepError::Execution("failed to pick control char".to_string()))?;

    let step =
        build_parametric_plate_step("bdd_unsafe_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_unsafe_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load unsafe test STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Unsafe Post Input Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_unsafe_part.step", &sha));
    let starter = default_starter_tool_library();
    let flat = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter FlatEndmill".to_string()))?;
    project.ensure_tool_embedded(&flat);

    // Setup 0: empty setup (no enabled operations)
    let setup_empty = Setup::new("setup_empty", "Empty Setup", WorkOffsetSlot::G54);

    // Setup 1: valid setup with a generated facing op (used to test control-char injection)
    let mut setup_valid = Setup::new("setup_valid", "Valid Setup", WorkOffsetSlot::G54);
    setup_valid.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + 1.0),
        round_increment_mm: None,
    };
    let mut op = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op.tool_id = Some(flat.id.clone());
    op.preset_id = flat.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.multiple_depths = false;
    setup_valid.operations.push(op);

    project.setups = vec![setup_empty, setup_valid];
    let batch = generate_project_blocking(
        &mut project,
        &doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "valid setup generation errors: {:?}",
            batch.errors
        )));
    }

    let base = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;
    let mut bad_profile = clone_post_profile(&base, "bdd_ctrl_inject", "BDD Injected Ctrl")
        .map_err(|e| StepError::Execution(format!("clone ctrl profile: {e}")))?;
    bad_profile
        .program_header
        .push(format!("G90 G17{ctrl_char}M30"));

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_unsafe_part.step", step.into_bytes());
    world.post_state.unsafe_ctrl_profile = Some(bad_profile);
    Ok(())
}

fn when_attempt_post_empty_setup(world: &mut BddWorld) -> Result<(), StepError> {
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
    let good_profile = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;

    world.post_state.empty_setup_post_err = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 0,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: &good_profile,
            program_stem: "empty_job",
        })?
        .err();
    world.mark_driver_exercised();
    Ok(())
}

fn when_attempt_post_with_unsafe_control_chars(world: &mut BddWorld) -> Result<(), StepError> {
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
    let bad_profile = world
        .post_state
        .unsafe_ctrl_profile
        .as_ref()
        .ok_or_else(|| StepError::MissingState("unsafe_ctrl_profile".to_string()))?;

    world.post_state.ctrl_char_post_err = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 1,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            post_profile: bad_profile,
            program_stem: "ctrl_inject_job",
        })?
        .err();
    world.mark_driver_exercised();
    Ok(())
}

fn verify_empty_setup_post_rejected(empty_err: Option<&str>) -> Result<(), StepError> {
    let empty_msg = empty_err.ok_or_else(|| {
        StepError::Assertion("posting an empty setup succeeded but must fail".to_string())
    })?;
    let empty_lower = empty_msg.to_ascii_lowercase();
    if !empty_lower.contains("no ") && !empty_lower.contains("toolpath") {
        return Err(StepError::Assertion(format!(
            "empty-setup error message lacks clear explanation: '{empty_msg}'"
        )));
    }
    Ok(())
}

fn verify_ctrl_char_post_rejected(ctrl_err: Option<&str>) -> Result<(), StepError> {
    let ctrl_msg = ctrl_err.ok_or_else(|| {
        StepError::Assertion(
            "posting with injected control characters succeeded but must fail".to_string(),
        )
    })?;
    if !ctrl_msg.to_ascii_lowercase().contains("control character")
        && !ctrl_msg.to_ascii_lowercase().contains("unsafe")
    {
        return Err(StepError::Assertion(format!(
            "control-character error message lacks clear safety explanation: '{ctrl_msg}'"
        )));
    }
    Ok(())
}

/// Verifies both empty-setup rejection and unsafe control-character rejection produced clear errors.
/// Exposed for negative unit testing.
#[cfg(test)]
pub fn verify_unsafe_post_rejections(
    empty_err: Option<&str>,
    ctrl_err: Option<&str>,
) -> Result<(), StepError> {
    verify_empty_setup_post_rejected(empty_err)?;
    verify_ctrl_char_post_rejected(ctrl_err)
}

fn then_post_rejects_empty_setup(world: &mut BddWorld) -> Result<(), StepError> {
    verify_empty_setup_post_rejected(world.post_state.empty_setup_post_err.as_deref())
}

fn then_post_rejects_unsafe_control_chars(world: &mut BddWorld) -> Result<(), StepError> {
    verify_ctrl_char_post_rejected(world.post_state.ctrl_char_post_err.as_deref())
}

// ── Scenario 6: CLI build blocks G-code export on critical crash ────────────────────────────────

fn given_saved_project_with_critical_sim_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cli_crash_x_mm", 48.0, 68.0, 4.0);
    let ly = world.rng.f64_step("cli_crash_y_mm", 36.0, 52.0, 4.0);
    let lz = world.rng.f64_step("cli_crash_z_mm", 12.0, 18.0, 2.0);
    let gouge_depth = world
        .rng
        .f64_step("cli_crash_gouge_depth_mm", 2.5, 4.5, 0.5);

    let step = build_parametric_plate_step("crash_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let sha = compute_sha256_hex(step.as_bytes());

    let temp_dir = create_private_temp_extract_dir("bdd_cli_crash")
        .map_err(|e| StepError::Execution(format!("create cli temp dir: {e}")))?;
    let step_path = temp_dir.join("crash_part.step");
    std::fs::write(&step_path, step.as_bytes())
        .map_err(|e| StepError::Execution(format!("write crash STEP: {e}")))?;

    let mut project = ProjectDocument::new("CLI Crash Gate Project");
    project
        .models
        .push(ModelEntry::new("model_1", "crash_part.step", &sha));
    let starter = default_starter_tool_library();
    let flat = starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| StepError::Execution("missing starter FlatEndmill".to_string()))?;
    project.ensure_tool_embedded(&flat);

    let mut setup = Setup::new("setup_1", "Setup 1 — Crash Gate", WorkOffsetSlot::G54);
    setup.post_profile = "grbl".to_string();
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    // Intentionally machine deep into the solid CAD part below ModelTop to trigger a CriticalError gouge.
    let mut op = Operation::new("op_crash_face", "Over-Deep Face", OperationKind::Facing);
    op.tool_id = Some(flat.id.clone());
    op.preset_id = flat.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.5);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -gouge_depth);
    op.passes.multiple_depths = false;
    setup.operations.push(op);
    project.setups = vec![setup];

    let proj_path = temp_dir.join("crash_job.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save crash project: {e}")))?;

    let out_dir = temp_dir.join("gcode_out");
    world.post_state.cli_temp_guard = Some(TempExtractGuard::new(temp_dir));
    world.post_state.cli_project_path = Some(proj_path);
    world.post_state.cli_output_dir = Some(out_dir);
    Ok(())
}

fn when_run_cli_build_for_project(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_path = world
        .post_state
        .cli_project_path
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_project_path".to_string()))?;
    let out_dir = world
        .post_state
        .cli_output_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("cli_output_dir".to_string()))?;

    let res = world.driver.run_cli_build_on_disk(&proj_path, &out_dir)?;
    world.mark_driver_exercised();
    if !res.success()
        && !res.stderr.contains("Build ABORTED")
        && !res.stderr.contains("Target Model Gouge")
    {
        return Err(StepError::Assertion(format!(
            "CLI build aborted without expected target-gouge diagnostic on stderr:\n{}",
            res.stderr
        )));
    }
    world.post_state.cli_build_exit = Some(ExitCode::from(res.exit_code));
    Ok(())
}

/// Verifies CLI build exited with `ExitCode::FAILURE` and emitted zero G-code or summary files.
/// Exposed publicly for negative unit testing.
pub fn verify_cli_build_blocked_no_gcode(
    exit: ExitCode,
    output_dir: &std::path::Path,
) -> Result<(), StepError> {
    if exit == ExitCode::SUCCESS {
        return Err(StepError::Assertion(
            "command-line build succeeded despite critical stock simulation crash".to_string(),
        ));
    }
    if output_dir.exists() {
        let entries = std::fs::read_dir(output_dir)
            .map_err(|e| StepError::Execution(format!("read cli output_dir: {e}")))?;
        let mut leaked = Vec::new();
        for entry in entries.flatten() {
            leaked.push(entry.file_name().to_string_lossy().into_owned());
        }
        if !leaked.is_empty() {
            return Err(StepError::Assertion(format!(
                "blocked command-line build leaked output file(s): {leaked:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_cli_build_blocked_no_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let exit = world
        .post_state
        .cli_build_exit
        .ok_or_else(|| StepError::MissingState("cli_build_exit".to_string()))?;
    let out_dir = world
        .post_state
        .cli_output_dir
        .as_deref()
        .ok_or_else(|| StepError::MissingState("cli_output_dir".to_string()))?;
    verify_cli_build_blocked_no_gcode(exit, out_dir)
}

// ── Scenario 7: Built-in machine profile guards & cloning ───────────────────────────────────────

fn given_builtin_readonly_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtins = builtin_machine_definitions();
    let picked = world
        .rng
        .pick("guard_builtin_machine_id", &builtins)
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in machines available".to_string()))?;
    let suffix = world.rng.u32_range("custom_machine_suffix", 100, 999);
    let extra_x = world
        .rng
        .f64_step("custom_machine_extra_x_mm", 25.0, 125.0, 25.0);
    let cfg_dir = create_private_temp_extract_dir("bdd_machine_guard")
        .map_err(|e| StepError::Execution(format!("create machine guard temp dir: {e}")))?;

    world.post_state.machine_guard_expected_x_travel_mm = picked.travel_mm.x_mm + extra_x;
    world.post_state.machine_guard_expected_tool_count = picked.tools.len();
    world.post_state.machine_guard_custom_id = format!("shop-mill-{suffix}");
    world.post_state.machine_guard_custom_name = format!("Shop Mill {suffix}");
    world.post_state.machine_guard_temp_guard = Some(TempExtractGuard::new(cfg_dir.clone()));
    world.post_state.machine_guard_cfg_dir = Some(cfg_dir);
    world.post_state.builtin_machine = Some(picked);
    Ok(())
}

fn when_attempt_modify_delete_or_overwrite_builtin_machine_profile(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_machine".to_string()))?;
    let cfg_dir = world
        .post_state
        .machine_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("machine_guard_cfg_dir".to_string()))?;
    let expected_x = world.post_state.machine_guard_expected_x_travel_mm;

    let errs = crate::workflows::profile_guards::probe_builtin_machine_profile_guards(
        &mut *world.driver,
        &cfg_dir,
        &builtin,
        expected_x,
    )?;
    world.mark_driver_exercised();

    world.post_state.machine_guard_save_err = errs.save_builtin_err;
    world.post_state.machine_guard_delete_err = errs.delete_builtin_err;
    world.post_state.machine_guard_shadow_clone_err = errs.shadow_clone_err;
    Ok(())
}

fn when_clone_and_update_custom_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_machine".to_string()))?;
    let cfg_dir = world
        .post_state
        .machine_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("machine_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.machine_guard_custom_id.clone();
    let custom_name = world.post_state.machine_guard_custom_name.clone();
    let expected_x = world.post_state.machine_guard_expected_x_travel_mm;

    let (builtin_still_readonly, reloaded_custom) =
        crate::workflows::profile_guards::clone_and_edit_custom_machine_profile(
            &mut *world.driver,
            &cfg_dir,
            &builtin,
            &custom_id,
            &custom_name,
            expected_x,
        )?;
    world.mark_driver_exercised();

    world.post_state.machine_guard_reloaded_custom = reloaded_custom;
    world.post_state.machine_guard_builtin_still_readonly = builtin_still_readonly;
    Ok(())
}

fn then_builtin_machine_profile_guards_reject_mutations(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    for (label, err_opt) in [
        ("save built-in", &world.post_state.machine_guard_save_err),
        (
            "delete built-in",
            &world.post_state.machine_guard_delete_err,
        ),
        (
            "clone onto built-in ID",
            &world.post_state.machine_guard_shadow_clone_err,
        ),
    ] {
        let Some(tag) = err_opt.as_deref() else {
            return Err(StepError::Assertion(format!(
                "{label} machine succeeded but must fail with BuiltInReadOnly"
            )));
        };
        if !tag.starts_with("BuiltInReadOnly:") {
            return Err(StepError::Assertion(format!(
                "{label} machine returned '{tag}', expected BuiltInReadOnly"
            )));
        }
    }
    Ok(())
}

fn then_builtin_machine_profile_remains_readonly(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.post_state.machine_guard_builtin_still_readonly {
        return Err(StepError::Assertion(
            "built-in machine profile lost its read-only flag after cloning".to_string(),
        ));
    }
    Ok(())
}

fn then_cloned_custom_machine_persists_limits_and_tools(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let custom = world
        .post_state
        .machine_guard_reloaded_custom
        .as_ref()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "cloned custom machine '{}' was not discovered",
                world.post_state.machine_guard_custom_id
            ))
        })?;
    if custom.is_builtin {
        return Err(StepError::Assertion(
            "cloned custom machine must not be marked is_builtin".to_string(),
        ));
    }
    if (custom.travel_mm.x_mm - world.post_state.machine_guard_expected_x_travel_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "custom machine X travel {:.2} mm != expected {:.2} mm",
            custom.travel_mm.x_mm, world.post_state.machine_guard_expected_x_travel_mm
        )));
    }
    if custom.tools.len() != world.post_state.machine_guard_expected_tool_count {
        return Err(StepError::Assertion(format!(
            "custom machine tool count {} != source tool count {}",
            custom.tools.len(),
            world.post_state.machine_guard_expected_tool_count
        )));
    }
    Ok(())
}

// ── Scenario 8: Travel-envelope warning ─────────────────────────────────────────────────────────

fn given_project_with_stock_exceeding_machine_travel(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let builtins = builtin_machine_definitions();
    let machine = world
        .rng
        .pick("travel_machine_id", &builtins)
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in machines available".to_string()))?;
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

    let mut project = ProjectDocument::new("Oversized Stock Validation Job");
    project.machine_id = Some(machine.id.clone());
    let mut setup = Setup::new("setup_1", "Setup 1 — Oversized", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x),
        depth_y: ParamLength::from_mm(stock_y),
        height_z: ParamLength::from_mm(stock_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.post_state.travel_target_machine = Some(machine);
    Ok(())
}

fn when_validate_project_against_target_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world.cad_doc.as_ref();
    let machine = world
        .post_state
        .travel_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;

    let report = world
        .driver
        .validate_project(project, None, cad_doc, None, Some(machine))?;
    world.mark_driver_exercised();
    world.post_state.travel_validation_report = Some(report);
    Ok(())
}

/// Verifies project validation emitted a warning referencing the target machine's travel envelope.
/// Exposed publicly for negative unit testing.
pub fn verify_travel_envelope_warning(
    report: &ProjectValidationReport,
    machine_name: &str,
) -> Result<(), StepError> {
    if !report.is_valid() {
        return Err(StepError::Assertion(format!(
            "oversized stock should emit a warning (not hard errors), got {} error(s): {:?}",
            report.error_count(),
            report.diagnostics
        )));
    }
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Warning
            && d.message.contains("travel envelope")
            && d.message.contains(machine_name)
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected travel-envelope warning for machine '{machine_name}', got {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn then_verify_travel_limit_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .post_state
        .travel_validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("travel_validation_report".to_string()))?;
    let machine = world
        .post_state
        .travel_target_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("travel_target_machine".to_string()))?;
    verify_travel_envelope_warning(report, &machine.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_post_file(
        filename: &str,
        content: &str,
        tools: Vec<u32>,
        warnings: Vec<String>,
    ) -> PostOutputFile {
        PostOutputFile {
            filename: filename.to_string(),
            content: content.to_string(),
            line_count: content.lines().count(),
            max_line_chars: content.lines().map(str::len).max().unwrap_or(0),
            tool_numbers: tools,
            operation_names: vec!["Op".to_string()],
            est_time_sec: 12.0,
            warnings,
        }
    }

    #[test]
    fn negative_split_by_tool_rejects_m6_or_missing_header_or_wrong_file_count() {
        let valid_hdr = "( Project: Demo )\n( Setup: S1 )\n( Stock: X=50 )\n( Safe Z: 5 )\n( Tools Used: )\n( T1: Endmill )\n( Est. Cycle: 00:00:12 )\n";
        let with_m6 = vec![
            mk_post_file(
                "job_01_T1_flat.nc",
                &format!("{valid_hdr}T1 M6\nG0 X0\n"),
                vec![1],
                vec![],
            ),
            mk_post_file(
                "job_02_T2_flat.nc",
                &format!("{valid_hdr}( T2: Endmill )\nG0 X0\n"),
                vec![2],
                vec![],
            ),
        ];
        assert!(matches!(
            verify_split_by_tool_output(&with_m6, &[1, 2], "Demo", "S1"),
            Err(StepError::Assertion(_))
        ));

        let missing_header = vec![
            mk_post_file("job_01_T1_flat.nc", "G0 X0\n", vec![1], vec![]),
            mk_post_file("job_02_T2_flat.nc", "G0 X0\n", vec![2], vec![]),
        ];
        assert!(matches!(
            verify_split_by_tool_output(&missing_header, &[1, 2], "Demo", "S1"),
            Err(StepError::Assertion(_))
        ));

        assert!(matches!(
            verify_split_by_tool_output(&missing_header[..1], &[1, 2], "Demo", "S1"),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_inch_drill_and_rotary_assertions_reject_wrong_dialect_codes() {
        let bad_native = vec![mk_post_file(
            "n.ngc",
            "G21\nG98 G83 X1.0 Y1.0 Z-0.5 R0.1 Q0.1 F10\nG80\n",
            vec![1],
            vec![],
        )];
        let good_expanded = vec![mk_post_file(
            "e.ngc",
            "G20\nG1 Z-0.25 F10\nG1 Z-0.5 F10\n",
            vec![1],
            vec![],
        )];
        assert!(matches!(
            verify_inch_native_and_expanded_drill_gcode(
                &bad_native,
                &good_expanded,
                &[[25.4, 25.4, -12.7]]
            ),
            Err(StepError::Assertion(_))
        ));

        let bad_expanded = vec![mk_post_file(
            "e.ngc",
            "G20\nG98 G83 X1.0 Y1.0 Z-0.5 R0.1 Q0.1 F10\n",
            vec![1],
            vec![],
        )];
        let good_native = vec![mk_post_file(
            "n.ngc",
            "G20\nG98 G83 X1.0 Y1.0 Z-0.5 R0.1 Q0.1 F10\nG80\n",
            vec![1],
            vec![],
        )];
        assert!(matches!(
            verify_inch_native_and_expanded_drill_gcode(
                &good_native,
                &bad_expanded,
                &[[25.4, 25.4, -12.7]]
            ),
            Err(StepError::Assertion(_))
        ));

        // Rotary: missing G94 restoration or raw A word in rotary-wrap must fail!
        let missing_g94 = vec![mk_post_file(
            "r.ngc",
            "G93 G1 X10 A90 F20\nM30\n",
            vec![1],
            vec![],
        )];
        let bad_wrap_a = vec![mk_post_file(
            "w.nc",
            "G1 X10 A90 F200\n",
            vec![1],
            vec!["maps rotary angular commands onto linear axis Y".to_string()],
        )];
        assert!(matches!(
            verify_rotary_4axis_and_wrap_gcode(&missing_g94, &bad_wrap_a, SwapAxisTarget::ReplaceY),
            Err(StepError::Assertion(_))
        ));

        let good_g93 = vec![mk_post_file(
            "r.ngc",
            "G93 G1 X10 A90 F20\nG94\nM30\n",
            vec![1],
            vec![],
        )];
        assert!(matches!(
            verify_rotary_4axis_and_wrap_gcode(&good_g93, &bad_wrap_a, SwapAxisTarget::ReplaceY),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_unsafe_post_cli_gate_and_travel_warning_assertions_reject_missing_guards() {
        assert!(matches!(
            verify_unsafe_post_rejections(None, Some("control character rejected")),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_unsafe_post_rejections(Some("setup has no operations"), None),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_cli_build_blocked_no_gcode(
                ExitCode::SUCCESS,
                std::path::Path::new("/nonexistent")
            ),
            Err(StepError::Assertion(_))
        ));
        let empty_report = ProjectValidationReport::default();
        assert!(matches!(
            verify_travel_envelope_warning(&empty_report, "Generic 3-Axis Mill"),
            Err(StepError::Assertion(_))
        ));
    }
}
