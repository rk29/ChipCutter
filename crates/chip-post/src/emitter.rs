use chip_cl::{
    ClEvent, CutterCompMode, HEADER_KEY_DATUM_PIN, HEADER_KEY_EST_CYCLE, HEADER_KEY_GENERATOR,
    HEADER_KEY_PART_CENTER_FROM_PIN, HEADER_KEY_PROJECT, HEADER_KEY_ROTARY_4TH, HEADER_KEY_SAFE_Z,
    HEADER_KEY_SETUP, HEADER_KEY_STOCK, HEADER_KEY_TOOLS_USED, HEADER_KEY_WCS_FROM_PIN,
    HEADER_KEY_WCS_ZERO, HeaderCutterKind, HeaderToolSpec, RotaryUnwindMode, WorkOffsetSlot,
    format_header_field, infer_cutter_kind_from_description,
};
use chip_math::{DVec3, DisplayUnit};
use chip_tools::{CoolantMode, SpindleDirection, Tool};

use crate::{
    cycles_arcs::{
        ArcEmitSpec, DrillEmitSpec, ToolChangeEmitSpec, emit_drill_cycle, emit_split_arc_move,
        handle_tool_change,
    },
    modal::{
        LineWriter, ModalState, collapse_spaces, emit_linear_or_rapid, format_decimal,
        format_finite_decimal, quantize_coord, sanitize_comment_ascii, validate_no_control_chars,
    },
    partition::{
        PostFixtureDatumSummary, PostOutputFile, PostPartition, PostRotarySetup, PostStockSummary,
        SetupPostInput, partition_operations,
    },
    profile::{ArcCenterMode, CommentStyle, PostError, PostProfile, PostUnits, SwapAxisTarget},
    rotary::{
        compute_inverse_time_feed_g93, compute_rotary_angular_feed_deg_min,
        resolve_rotary_target_deg,
    },
};

/// Converts a Setup's clean operations into one or more dialect-specific G-code files (`07-post-processor.md`).
pub fn post_process_setup(
    input: &SetupPostInput<'_>,
    profile: &PostProfile,
    stem: &str,
) -> Result<Vec<PostOutputFile>, PostError> {
    if input.operations.is_empty() {
        return Err(PostError::NoOperations {
            setup_name: input.setup_name.to_string(),
        });
    }
    validate_profile_templates(profile)?;

    let partitions = partition_operations(&input.operations, profile, stem);
    let mut outputs = Vec::with_capacity(partitions.len());

    for part in partitions {
        outputs.push(emit_partition(input, profile, &part)?);
    }

    Ok(outputs)
}

fn validate_profile_templates(profile: &PostProfile) -> Result<(), PostError> {
    for block in [
        &profile.program_header,
        &profile.operation_header,
        &profile.tool_change_block,
        &profile.spindle_start_block,
        &profile.operation_footer,
        &profile.program_footer,
    ] {
        for line in block {
            validate_no_control_chars(line)?;
        }
    }
    if profile.rotary.axis_letter.is_control() {
        return Err(PostError::UnsafeGCodeLine {
            reason: format!(
                "control character U+{:04X} in rotary axis_letter",
                profile.rotary.axis_letter as u32
            ),
        });
    }
    Ok(())
}

fn emit_partition(
    setup_in: &SetupPostInput<'_>,
    profile: &PostProfile,
    part: &PostPartition<'_>,
) -> Result<PostOutputFile, PostError> {
    let mut writer = LineWriter::new(profile);
    let mut warnings: Vec<String> = Vec::new();

    // Compute partition tool table & estimated cycle time
    let mut tools_used: Vec<&Tool> = Vec::new();
    let mut tool_numbers: Vec<u32> = Vec::new();
    let mut operation_names: Vec<String> = Vec::new();
    let mut est_time_sec = 0.0_f64;
    let mut prev_tnum: Option<u32> = None;

    for item in &part.ops {
        operation_names.push(item.op_name.to_string());
        est_time_sec += item.toolpath.stats.total_est_time_sec;
        if let Some(pt) = prev_tnum
            && pt != item.tool.tool_number
        {
            est_time_sec += profile.tool_change_time_sec.max(0.0);
        }
        prev_tnum = Some(item.tool.tool_number);

        if !tool_numbers.contains(&item.tool.tool_number) {
            tool_numbers.push(item.tool.tool_number);
            tools_used.push(item.tool);
        }
    }

    // 1. Emit structured operator Setup-Sheet G-Code Header (`07-post-processor.md` §Structured G-Code Header Summary)
    emit_structured_header(&mut writer, setup_in, profile, &tools_used, est_time_sec)?;

    // Resolve WCS work-offset code (`G54`..`G59.3`)
    let wcs_code = resolve_wcs_code(setup_in.wcs_slot, profile)?;

    // 1b. Optional opt-in controller-dialect-aware probing setup instructions (before spindle start!)
    if let Some(ref datum) = setup_in.fixture_datum
        && datum.emit_probe_macro
    {
        emit_probe_datum_macro_block(&mut writer, setup_in, datum, profile, &wcs_code)?;
    }
    let blend_code = match profile.path_blend_tol_mm {
        Some(tol_mm) if tol_mm > 0.0 => {
            let scaled = profile.units.scale_from_mm(tol_mm);
            format!(
                "G64 P{}",
                format_decimal(
                    scaled,
                    profile.coord_decimals.max(3),
                    profile.suppress_trailing_zeros
                )
            )
        }
        _ => String::new(),
    };

    // 2. Emit `program_header` template lines + optional dialect-aware `G91.1`/`G90.1` arc-center mode
    let arc_ijk_mode_code = if profile.emit_arc_ijk_mode_code {
        match profile.arc_center_mode {
            ArcCenterMode::IncrementalIjk => "G91.1",
            ArcCenterMode::AbsoluteIjk => "G90.1",
            ArcCenterMode::Radius => "",
        }
    } else {
        ""
    };
    let mut emitted_arc_ijk_mode = false;
    for tmpl in &profile.program_header {
        if !arc_ijk_mode_code.is_empty()
            && (tmpl.contains("{arc_ijk_mode_code}")
                || tmpl
                    .split_whitespace()
                    .any(|w| w == "G91.1" || w == "G90.1"))
        {
            emitted_arc_ijk_mode = true;
        }
        let expanded = tmpl
            .replace("{unit_code}", profile.units.g_code())
            .replace("{wcs_code}", &wcs_code)
            .replace("{blend_code}", &blend_code)
            .replace("{arc_ijk_mode_code}", arc_ijk_mode_code);
        validate_no_control_chars(&expanded)?;
        let collapsed = collapse_spaces(&expanded);
        if !collapsed.is_empty() {
            writer.push_code_line(&collapsed)?;
        }
    }
    if !arc_ijk_mode_code.is_empty() && !emitted_arc_ijk_mode {
        writer.push_code_line(arc_ijk_mode_code)?;
    }

    let mut modal = ModalState::default();
    let mut cur_wcs = DVec3::new(0.0, 0.0, setup_in.clearance_z_wcs);
    modal.set_initial_pos_mm(cur_wcs, profile.units);
    let mut cur_rotary_deg = 0.0_f64;
    let mut active_tool_num: Option<u32> = None;
    let unwind_mode = effective_unwind_mode(setup_in.rotary.as_ref(), profile);

    let effective_rotary_letter = setup_in
        .rotary
        .map(|r| r.axis_letter)
        .unwrap_or(profile.rotary.axis_letter)
        .to_ascii_uppercase();
    let default_wrap_radius_mm = setup_in
        .rotary
        .map_or(20.0, |r| r.stock_outer_radius_mm.max(1.0));
    if let Some(swap) = profile.rotary.swap_linear_axis
        && setup_in.rotary.is_some()
    {
        let target_lbl = match swap {
            SwapAxisTarget::ReplaceY => "Y",
            SwapAxisTarget::ReplaceX => "X",
        };
        warnings.push(format!(
            "Profile '{}' maps rotary angular commands onto linear axis {target_lbl} at wrap radius {:.3} mm.",
            profile.id, default_wrap_radius_mm
        ));
    }

    // 3. Process each operation's typed `ClEvent` stream in order
    for (local_op_idx, item) in part.ops.iter().enumerate() {
        modal.force_full_next_move();
        let mut active_diam_offset: u32 = item.tool.diameter_offset_number;
        let mut op_rotary_turn_offset_deg: Option<f64> = None;

        // Ensure tool change is emitted if `ClEvent::ToolChange` wasn't explicitly in `events` or handle inside stream
        let has_tc_event = item
            .toolpath
            .events
            .iter()
            .any(|e| matches!(e, ClEvent::ToolChange { .. }));
        if !has_tc_event {
            handle_tool_change(
                &mut writer,
                profile,
                &mut modal,
                &mut active_tool_num,
                &ToolChangeEmitSpec {
                    suppress_m6: part.suppress_m6,
                    tool_number: item.tool.tool_number,
                    length_offset: item.tool.length_offset_number,
                    tool_desc: &item.tool.name,
                    is_first_tool: local_op_idx == 0,
                },
            )?;
        }

        for ev in &item.toolpath.events {
            // Cancel active canned drill cycle (`G80`) before any non-DrillCycle motion/boundary
            if modal.canned_active
                && matches!(
                    ev,
                    ClEvent::RapidMove { .. }
                        | ClEvent::LinearMove { .. }
                        | ClEvent::ArcMove { .. }
                        | ClEvent::ToolChange { .. }
                        | ClEvent::OperationEnd
                        | ClEvent::ProgramEnd
                )
            {
                writer.push_code_line("G80")?;
                modal.canned_active = false;
                modal.force_full_next_move();
            }

            match ev {
                ClEvent::SetupStart { .. } => {}
                ClEvent::OperationStart {
                    op_name,
                    strategy_name,
                    ..
                } => {
                    let safe_op = sanitize_comment_ascii(op_name);
                    let safe_strat = sanitize_comment_ascii(strategy_name);
                    for tmpl in &profile.operation_header {
                        let line = tmpl
                            .replace("{op_name}", &safe_op)
                            .replace("{strategy_name}", &safe_strat);
                        writer.push_code_line(&line)?;
                    }
                    modal.force_full_next_move();
                }
                ClEvent::ToolChange {
                    tool_number,
                    length_offset,
                    diameter_offset,
                    tool_desc,
                    is_first_tool,
                } => {
                    active_diam_offset = *diameter_offset;
                    handle_tool_change(
                        &mut writer,
                        profile,
                        &mut modal,
                        &mut active_tool_num,
                        &ToolChangeEmitSpec {
                            suppress_m6: part.suppress_m6,
                            tool_number: *tool_number,
                            length_offset: *length_offset,
                            tool_desc,
                            is_first_tool: *is_first_tool && local_op_idx == 0,
                        },
                    )?;
                }
                ClEvent::SpindleStart { rpm, direction } => {
                    let m_dir = match direction {
                        SpindleDirection::Cw => "M3",
                        SpindleDirection::Ccw => "M4",
                    };
                    if !rpm.is_finite() {
                        return Err(PostError::NonFiniteValue { field: "S" });
                    }
                    let rpm_str = format_finite_decimal(
                        "S",
                        rpm.max(0.0),
                        profile.spindle_decimals,
                        profile.suppress_trailing_zeros,
                    )?;
                    if profile.spindle_start_block.is_empty() {
                        writer.push_code_line(&format!("S{rpm_str} {m_dir}"))?;
                    } else {
                        for tmpl in &profile.spindle_start_block {
                            let line = tmpl
                                .replace("{rpm}", &rpm_str)
                                .replace("{spindle_dir}", m_dir);
                            validate_no_control_chars(&line)?;
                            writer.push_code_line(&collapse_spaces(&line))?;
                        }
                    }
                }
                ClEvent::SpindleStop => {
                    writer.push_code_line("M5")?;
                }
                ClEvent::Coolant { mode } => match mode {
                    CoolantMode::Disabled => {
                        if modal.coolant_on {
                            writer.push_code_line("M9")?;
                            modal.coolant_on = false;
                        }
                    }
                    CoolantMode::Flood => {
                        writer.push_code_line("M8")?;
                        modal.coolant_on = true;
                    }
                    CoolantMode::Mist | CoolantMode::AirBlast => {
                        writer.push_code_line("M7")?;
                        modal.coolant_on = true;
                    }
                },
                ClEvent::CutterComp { mode } => {
                    if profile.use_cutter_comp_g41_g42 && *mode != modal.cutter_comp {
                        let code = match mode {
                            CutterCompMode::Off => "G40".to_string(),
                            CutterCompMode::WearLeft => format!("G41 D{active_diam_offset}"),
                            CutterCompMode::WearRight => format!("G42 D{active_diam_offset}"),
                        };
                        writer.push_code_line(&code)?;
                        modal.cutter_comp = *mode;
                    }
                }
                ClEvent::RapidMove { end_wcs } => {
                    ensure_g94_mode(&mut writer, &mut modal)?;
                    emit_linear_or_rapid(&mut writer, profile, &mut modal, *end_wcs, None)?;
                    cur_wcs = *end_wcs;
                }
                ClEvent::LinearMove {
                    end_wcs,
                    feed_mm_min,
                    ..
                } => {
                    ensure_g94_mode(&mut writer, &mut modal)?;
                    emit_linear_or_rapid(
                        &mut writer,
                        profile,
                        &mut modal,
                        *end_wcs,
                        Some(*feed_mm_min),
                    )?;
                    cur_wcs = *end_wcs;
                }
                ClEvent::ArcMove {
                    plane,
                    dir,
                    end_wcs,
                    center_offset_ijk,
                    radius_mm,
                    turns,
                    feed_mm_min,
                    ..
                } => {
                    ensure_g94_mode(&mut writer, &mut modal)?;
                    emit_split_arc_move(
                        &mut writer,
                        profile,
                        &mut modal,
                        &ArcEmitSpec {
                            start_wcs: cur_wcs,
                            plane: *plane,
                            dir: *dir,
                            end_wcs: *end_wcs,
                            center_offset_ijk: *center_offset_ijk,
                            radius_mm: *radius_mm,
                            turns: *turns,
                            feed_mm_min: *feed_mm_min,
                        },
                    )?;
                    cur_wcs = *end_wcs;
                }
                ClEvent::DrillCycle {
                    kind,
                    bottom_wcs,
                    r_plane_z_wcs,
                    clear_z_wcs,
                    peck_q_mm,
                    decreasing_factor,
                    min_peck_mm,
                    chip_break_retract_mm,
                    dwell_sec,
                    feed_mm_min,
                } => {
                    ensure_g94_mode(&mut writer, &mut modal)?;
                    cur_wcs = emit_drill_cycle(
                        &mut writer,
                        profile,
                        &mut modal,
                        &DrillEmitSpec {
                            cur_wcs,
                            kind: *kind,
                            bottom_wcs: *bottom_wcs,
                            r_plane_z_wcs: *r_plane_z_wcs,
                            clear_z_wcs: *clear_z_wcs,
                            peck_q_mm: *peck_q_mm,
                            decreasing_factor: *decreasing_factor,
                            min_peck_mm: *min_peck_mm,
                            chip_break_retract_mm: *chip_break_retract_mm,
                            dwell_sec: *dwell_sec,
                            feed_mm_min: *feed_mm_min,
                        },
                    )?;
                }
                ClEvent::RotaryIndex {
                    angle_deg,
                    rapid,
                    feed_deg_min,
                } => {
                    let aligned_deg = align_interop_rotary_target_deg(
                        cur_rotary_deg,
                        *angle_deg,
                        unwind_mode,
                        local_op_idx,
                        &mut op_rotary_turn_offset_deg,
                    );
                    let target_deg =
                        resolve_rotary_target_deg(cur_rotary_deg, aligned_deg, unwind_mode);
                    emit_rotary_index(
                        &mut writer,
                        profile,
                        &mut modal,
                        effective_rotary_letter,
                        cur_wcs,
                        target_deg,
                        *rapid,
                        *feed_deg_min,
                        default_wrap_radius_mm,
                    )?;
                    cur_rotary_deg = target_deg;
                }
                ClEvent::RotaryRapidMove {
                    end_wcs,
                    rotary_deg,
                } => {
                    let aligned_deg = align_interop_rotary_target_deg(
                        cur_rotary_deg,
                        *rotary_deg,
                        unwind_mode,
                        local_op_idx,
                        &mut op_rotary_turn_offset_deg,
                    );
                    let target_deg =
                        resolve_rotary_target_deg(cur_rotary_deg, aligned_deg, unwind_mode);
                    emit_rotary_motion(
                        &mut writer,
                        profile,
                        &mut modal,
                        effective_rotary_letter,
                        cur_wcs,
                        *end_wcs,
                        cur_rotary_deg,
                        target_deg,
                        None,
                        default_wrap_radius_mm,
                    )?;
                    cur_wcs = *end_wcs;
                    cur_rotary_deg = target_deg;
                }
                ClEvent::RotaryLinearMove {
                    end_wcs,
                    rotary_deg,
                    feed_mm_min,
                    effective_radius_mm,
                    ..
                } => {
                    let aligned_deg = align_interop_rotary_target_deg(
                        cur_rotary_deg,
                        *rotary_deg,
                        unwind_mode,
                        local_op_idx,
                        &mut op_rotary_turn_offset_deg,
                    );
                    let target_deg =
                        resolve_rotary_target_deg(cur_rotary_deg, aligned_deg, unwind_mode);
                    let eff_r = if *effective_radius_mm > 1e-4 {
                        *effective_radius_mm
                    } else {
                        default_wrap_radius_mm
                    };
                    emit_rotary_motion(
                        &mut writer,
                        profile,
                        &mut modal,
                        effective_rotary_letter,
                        cur_wcs,
                        *end_wcs,
                        cur_rotary_deg,
                        target_deg,
                        Some(*feed_mm_min),
                        eff_r,
                    )?;
                    cur_wcs = *end_wcs;
                    cur_rotary_deg = target_deg;
                }
                ClEvent::Dwell { seconds } => {
                    if !seconds.is_finite() {
                        return Err(PostError::NonFiniteValue { field: "P" });
                    }
                    if *seconds > 1e-4 {
                        writer.push_code_line(&format!(
                            "G4 P{}",
                            format_finite_decimal("P", *seconds, 2, true)?
                        ))?;
                    }
                }
                ClEvent::Comment(text) => {
                    writer.push_comment_text(text)?;
                }
                ClEvent::OperationEnd => {
                    if profile.use_cutter_comp_g41_g42 && modal.cutter_comp != CutterCompMode::Off {
                        writer.push_code_line("G40")?;
                        modal.cutter_comp = CutterCompMode::Off;
                    }
                    for line in &profile.operation_footer {
                        validate_no_control_chars(line)?;
                        if line.trim() == "G80" && !modal.canned_active {
                            continue;
                        }
                        writer.push_code_line(line)?;
                    }
                }
                ClEvent::ProgramEnd => {}
            }
        }
    }

    if modal.canned_active {
        writer.push_code_line("G80")?;
        modal.canned_active = false;
    }
    if modal.feed_mode_g93
        && !profile
            .program_footer
            .iter()
            .any(|l| l.split_whitespace().any(|w| w == "G94"))
    {
        writer.push_code_line("G94")?;
        modal.feed_mode_g93 = false;
    }
    if modal.coolant_on
        && !profile
            .program_footer
            .iter()
            .any(|l| l.split_whitespace().any(|w| w == "M9"))
    {
        writer.push_code_line("M9")?;
    }

    // 4. Emit `program_footer`
    for line in &profile.program_footer {
        validate_no_control_chars(line)?;
        if line.contains("G53") && !profile.safe_home_z_on_end {
            continue;
        }
        writer.push_code_line(line)?;
    }

    let (content, line_count, max_line_chars) = writer.finish();
    Ok(PostOutputFile {
        filename: part.filename.clone(),
        content,
        line_count,
        max_line_chars,
        tool_numbers,
        operation_names,
        est_time_sec,
        warnings,
    })
}

fn emit_structured_header(
    writer: &mut LineWriter<'_>,
    setup_in: &SetupPostInput<'_>,
    profile: &PostProfile,
    tools_used: &[&Tool],
    est_time_sec: f64,
) -> Result<(), PostError> {
    let u_lbl = profile.units.unit_suffix();
    let c_dec = profile.coord_decimals;

    let stock_desc = match setup_in.stock {
        PostStockSummary::Box { size_mm } => {
            format!(
                "X={}  Y={}  Z={} {u_lbl}",
                format_decimal(profile.units.scale_from_mm(size_mm.x), c_dec, false),
                format_decimal(profile.units.scale_from_mm(size_mm.y), c_dec, false),
                format_decimal(profile.units.scale_from_mm(size_mm.z), c_dec, false),
            )
        }
        PostStockSummary::Cylinder {
            axis_label,
            diameter_mm,
            length_mm,
        } => {
            format!(
                "Cyl({axis_label}) D={}  L={} {u_lbl}",
                format_decimal(profile.units.scale_from_mm(diameter_mm), c_dec, false),
                format_decimal(profile.units.scale_from_mm(length_mm), c_dec, false),
            )
        }
    };

    let safe_z_desc = format!(
        "Clearance={}  Retract={} {u_lbl}",
        format_decimal(
            profile.units.scale_from_mm(setup_in.clearance_z_wcs),
            c_dec,
            false
        ),
        format_decimal(
            profile.units.scale_from_mm(setup_in.retract_z_wcs),
            c_dec,
            false
        ),
    );

    let hms = chip_math::format_cycle_time_hms(est_time_sec);

    let sep = "==========================================================";
    writer.push_comment_text(sep)?;
    writer.push_comment_text(&format!(
        "{HEADER_KEY_GENERATOR} v{}",
        env!("CARGO_PKG_VERSION")
    ))?;
    writer.push_comment_text(&format_header_field(
        HEADER_KEY_PROJECT,
        setup_in.project_name,
    ))?;
    writer.push_comment_text(&format_header_field(
        HEADER_KEY_SETUP,
        &format!(
            "{} [WCS: {}]",
            setup_in.setup_name,
            setup_in.wcs_slot.short_code()
        ),
    ))?;
    let anchored_to_datum_pin = setup_in
        .fixture_datum
        .as_ref()
        .is_some_and(is_anchored_to_datum_pin);
    if let Some(ref datum) = setup_in.fixture_datum
        && anchored_to_datum_pin
    {
        validate_fixture_datum_strings(datum)?;
        writer.push_comment_text(&format_header_field(
            HEADER_KEY_WCS_ZERO,
            &format!("At Datum Pin | Z0: {}", datum.z_datum_label),
        ))?;
    } else {
        writer.push_comment_text(&format_header_field(
            HEADER_KEY_WCS_ZERO,
            &setup_in.wcs_origin_description,
        ))?;
    }
    writer.push_comment_text(&format_header_field(HEADER_KEY_STOCK, &stock_desc))?;
    if let Some(rot) = setup_in.rotary {
        let clr_r = format_decimal(
            profile.units.scale_from_mm(rot.clearance_radius_mm),
            c_dec,
            true,
        );
        writer.push_comment_text(&format_header_field(
            HEADER_KEY_ROTARY_4TH,
            &format!(
                "{}-Axis ({}) | {} | Clearance R={clr_r}{u_lbl}",
                rot.axis_letter, rot.axis_label, rot.mode_label
            ),
        ))?;
    }
    if let Some(ref datum) = setup_in.fixture_datum {
        emit_fixture_datum_header(writer, datum, anchored_to_datum_pin)?;
    }
    writer.push_comment_text(&format_header_field(HEADER_KEY_SAFE_Z, &safe_z_desc))?;
    writer.push_comment_text(HEADER_KEY_TOOLS_USED)?;

    let header_unit = match profile.units {
        PostUnits::Mm => DisplayUnit::Millimeter,
        PostUnits::Inch => DisplayUnit::Inch,
    };
    let max_comment_body = profile.max_line_length.map(|max_total| {
        let overhead = match profile.comment_style {
            CommentStyle::Parentheses => 4,
            CommentStyle::Semicolon => 2,
        };
        max_total.saturating_sub(overhead).max(8)
    });

    for tool in tools_used {
        let dia_mm = tool.geometry.cutting_diameter_mm();
        let stick_mm = tool.stickout_length_mm;
        let t_line = format!(
            "  T{}: {}{} {} [Stickout: {}{}]",
            tool.tool_number,
            format_decimal(profile.units.scale_from_mm(dia_mm), c_dec, true),
            u_lbl,
            tool.name,
            format_decimal(profile.units.scale_from_mm(stick_mm), 1, true),
            u_lbl
        );
        writer.push_comment_text(&t_line)?;
        let kind = HeaderCutterKind::from_geometry(&tool.geometry);
        let emit_spec = match kind {
            HeaderCutterKind::FlatEndmill => {
                let inferred = infer_cutter_kind_from_description(&tool.name);
                inferred.is_some() && inferred != Some(HeaderCutterKind::FlatEndmill)
            }
            HeaderCutterKind::BallEndmill => {
                infer_cutter_kind_from_description(&tool.name)
                    != Some(HeaderCutterKind::BallEndmill)
            }
            _ => true,
        };
        if emit_spec {
            let spec = HeaderToolSpec::from_tool_continuation(tool);
            for spec_line in spec.format_tool_spec_lines(header_unit, c_dec, max_comment_body) {
                writer.push_comment_text(&spec_line)?;
            }
        }
    }
    writer.push_comment_text(&format_header_field(HEADER_KEY_EST_CYCLE, &hms))?;
    writer.push_comment_text(sep)?;
    Ok(())
}

fn is_anchored_to_datum_pin(datum: &PostFixtureDatumSummary) -> bool {
    datum.wcs_anchored_to_pin
        && datum.wcs_offset_from_pin_xy_mm[0].abs() <= 1e-6
        && datum.wcs_offset_from_pin_xy_mm[1].abs() <= 1e-6
}

fn validate_fixture_datum_strings(datum: &PostFixtureDatumSummary) -> Result<(), PostError> {
    validate_no_control_chars(&datum.fixture_name)?;
    validate_no_control_chars(&datum.pin_name)?;
    validate_no_control_chars(&datum.z_datum_label)?;
    Ok(())
}

fn emit_fixture_datum_header(
    writer: &mut LineWriter<'_>,
    datum: &PostFixtureDatumSummary,
    anchored_to_datum_pin: bool,
) -> Result<(), PostError> {
    validate_fixture_datum_strings(datum)?;

    let du = datum.display_units;
    let du_lbl = du.suffix();
    let du_dec = match du {
        DisplayUnit::Millimeter => 3,
        DisplayUnit::Inch => 4,
    };

    let dia_str = format_finite_decimal(
        "pin_diameter",
        du.from_mm(datum.pin_diameter_mm),
        du_dec,
        true,
    )?;
    let dx_str = format_finite_decimal(
        "wcs_offset_x",
        du.from_mm(datum.wcs_offset_from_pin_xy_mm[0]),
        du_dec,
        false,
    )?;
    let dy_str = format_finite_decimal(
        "wcs_offset_y",
        du.from_mm(datum.wcs_offset_from_pin_xy_mm[1]),
        du_dec,
        false,
    )?;
    let px_str = format_finite_decimal(
        "part_center_x",
        du.from_mm(datum.part_center_from_pin_xy_mm[0]),
        du_dec,
        false,
    )?;
    let py_str = format_finite_decimal(
        "part_center_y",
        du.from_mm(datum.part_center_from_pin_xy_mm[1]),
        du_dec,
        false,
    )?;

    writer.push_comment_text(&format_header_field(
        HEADER_KEY_DATUM_PIN,
        &format!(
            "{} grid ({},{}) dia {dia_str}{du_lbl}",
            datum.pin_name, datum.grid_col, datum.grid_row
        ),
    ))?;
    if !anchored_to_datum_pin {
        writer.push_comment_text(&format_header_field(
            HEADER_KEY_WCS_FROM_PIN,
            &format!("X{dx_str} Y{dy_str} {du_lbl} | Z0: {}", datum.z_datum_label),
        ))?;
    }
    writer.push_comment_text(&format_header_field(
        HEADER_KEY_PART_CENTER_FROM_PIN,
        &format!("X{px_str} Y{py_str} {du_lbl}"),
    ))?;
    Ok(())
}

fn is_linuxcnc_dialect(profile: &PostProfile) -> bool {
    let id = profile.id.to_ascii_lowercase();
    let name = profile.name.to_ascii_lowercase();
    id.contains("linuxcnc")
        || name.contains("linuxcnc")
        || name.contains("rs274ngc")
        || profile.extension.eq_ignore_ascii_case("ngc")
}

fn g10_p_number(slot: WorkOffsetSlot, profile: &PostProfile) -> u32 {
    match slot {
        WorkOffsetSlot::Default => 0,
        WorkOffsetSlot::G54 => 1,
        WorkOffsetSlot::G55 => 2,
        WorkOffsetSlot::G56 => 3,
        WorkOffsetSlot::G57 => 4,
        WorkOffsetSlot::G58 => 5,
        WorkOffsetSlot::G59 => 6,
        WorkOffsetSlot::G59_1 => {
            if profile.allow_extended_wcs {
                7
            } else {
                6
            }
        }
        WorkOffsetSlot::G59_2 => {
            if profile.allow_extended_wcs {
                8
            } else {
                6
            }
        }
        WorkOffsetSlot::G59_3 => {
            if profile.allow_extended_wcs {
                9
            } else {
                6
            }
        }
    }
}

fn emit_probe_datum_macro_block(
    writer: &mut LineWriter<'_>,
    setup_in: &SetupPostInput<'_>,
    datum: &PostFixtureDatumSummary,
    profile: &PostProfile,
    wcs_code: &str,
) -> Result<(), PostError> {
    validate_fixture_datum_strings(datum)?;

    let c_dec = profile.coord_decimals;
    let strip = profile.suppress_trailing_zeros;
    let u_lbl = profile.units.unit_suffix();
    let pin_x = format_finite_decimal(
        "probe_pin_x",
        profile
            .units
            .scale_from_mm(-datum.wcs_offset_from_pin_xy_mm[0]),
        c_dec,
        strip,
    )?;
    let pin_y = format_finite_decimal(
        "probe_pin_y",
        profile
            .units
            .scale_from_mm(-datum.wcs_offset_from_pin_xy_mm[1]),
        c_dec,
        strip,
    )?;
    let dia = format_finite_decimal(
        "probe_pin_dia",
        profile.units.scale_from_mm(datum.pin_diameter_mm),
        c_dec,
        true,
    )?;
    let p_num = g10_p_number(setup_in.wcs_slot, profile);
    let wcs_lbl = if wcs_code.is_empty() {
        setup_in.wcs_slot.short_code()
    } else {
        wcs_code
    };

    if is_linuxcnc_dialect(profile) {
        writer.push_comment_text("--- PROBE DATUM SETUP [LinuxCNC RS274NGC] ---")?;
        writer.push_comment_text(&format!(
            "Target Pin: {} grid [{},{}] D={dia}{u_lbl}",
            datum.pin_name, datum.grid_col, datum.grid_row
        ))?;
        writer.push_comment_text("1. Load 3D probe; probe pin boss X/Y with G38.2 F100")?;
        writer.push_comment_text(&format!(
            "2. Center on pin & set {wcs_lbl}: G10 L20 P{p_num} X{pin_x} Y{pin_y}"
        ))?;
        writer.push_comment_text(&format!(
            "3. Set Z0 at {} [G10 L20 P{p_num} Z0]",
            datum.z_datum_label
        ))?;
        writer.push_comment_text("4. Remove probe before cycle start [M0 optional]")?;
    } else {
        writer.push_comment_text("--- PROBE DATUM SETUP [GRBL/grblHAL] ---")?;
        writer.push_comment_text(&format!(
            "Target Pin: {} grid [{},{}] D={dia}{u_lbl}",
            datum.pin_name, datum.grid_col, datum.grid_row
        ))?;
        writer.push_comment_text("1. Probe pin boss +/-X +/-Y via G38.2 F100")?;
        writer.push_comment_text(&format!(
            "2. At pin center run: G10 L20 P{p_num} X{pin_x} Y{pin_y}"
        ))?;
        writer.push_comment_text(&format!(
            "3. Set Z0 at {} [G10 L20 P{p_num} Z0]",
            datum.z_datum_label
        ))?;
        writer.push_comment_text("4. Remove probe & confirm before spindle start")?;
    }
    Ok(())
}

fn resolve_wcs_code(slot: WorkOffsetSlot, profile: &PostProfile) -> Result<String, PostError> {
    if !profile.emit_wcs_code || slot == WorkOffsetSlot::Default {
        return Ok(String::new());
    }
    match slot {
        WorkOffsetSlot::Default => Ok(String::new()),
        WorkOffsetSlot::G54
        | WorkOffsetSlot::G55
        | WorkOffsetSlot::G56
        | WorkOffsetSlot::G57
        | WorkOffsetSlot::G58
        | WorkOffsetSlot::G59 => Ok(slot.short_code().to_string()),
        WorkOffsetSlot::G59_1 | WorkOffsetSlot::G59_2 | WorkOffsetSlot::G59_3 => {
            if profile.allow_extended_wcs {
                Ok(slot.short_code().to_string())
            } else {
                Err(PostError::UnsupportedExtendedWcs {
                    profile_id: profile.id.clone(),
                    wcs_code: slot.short_code().to_string(),
                })
            }
        }
    }
}

fn effective_unwind_mode(
    setup_rotary: Option<&PostRotarySetup>,
    profile: &PostProfile,
) -> RotaryUnwindMode {
    setup_rotary
        .map(|r| r.unwind_mode)
        .unwrap_or(profile.rotary.unwind_mode)
}

/// Aligns a subsequent operation's raw rotary coordinates to the nearest whole `360°` turn
/// of `cur_rotary_deg` in `ContinuousMultiTurn` mode so inter-operation transitions never
/// unwind multiple revolutions while preserving the operation's exact relative progression.
fn align_interop_rotary_target_deg(
    cur_rotary_deg: f64,
    raw_target_deg: f64,
    unwind_mode: RotaryUnwindMode,
    local_op_idx: usize,
    op_rotary_turn_offset_deg: &mut Option<f64>,
) -> f64 {
    if unwind_mode == RotaryUnwindMode::ContinuousMultiTurn && local_op_idx > 0 {
        let offset = *op_rotary_turn_offset_deg.get_or_insert_with(|| {
            if cur_rotary_deg.is_finite() && raw_target_deg.is_finite() {
                ((cur_rotary_deg - raw_target_deg + 180.0) / 360.0).floor() * 360.0
            } else {
                0.0
            }
        });
        raw_target_deg + offset
    } else {
        raw_target_deg
    }
}

fn ensure_g94_mode(writer: &mut LineWriter<'_>, modal: &mut ModalState) -> Result<(), PostError> {
    if modal.feed_mode_g93 {
        writer.push_code_line("G94")?;
        modal.feed_mode_g93 = false;
        modal.motion_code = None;
        modal.f_word = None;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_rotary_index(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    axis_letter: char,
    cur_wcs: DVec3,
    target_deg: f64,
    rapid: bool,
    feed_deg_min: Option<f64>,
    wrap_radius_mm: f64,
) -> Result<(), PostError> {
    ensure_g94_mode(writer, modal)?;

    if let Some(swap) = profile.rotary.swap_linear_axis {
        let lin_mm = target_deg.to_radians() * wrap_radius_mm.max(1.0);
        let mapped_wcs = match swap {
            SwapAxisTarget::ReplaceY => DVec3::new(cur_wcs.x, lin_mm, cur_wcs.z),
            SwapAxisTarget::ReplaceX => DVec3::new(lin_mm, cur_wcs.y, cur_wcs.z),
        };
        let feed_mm = if rapid {
            None
        } else {
            let deg_m = feed_deg_min
                .unwrap_or(profile.rotary.max_rotary_feed_deg_min)
                .clamp(1.0, profile.rotary.max_rotary_feed_deg_min.max(1.0));
            Some(deg_m.to_radians() * wrap_radius_mm.max(1.0))
        };
        return emit_linear_or_rapid(writer, profile, modal, mapped_wcs, feed_mm);
    }

    let a_str = format_finite_decimal(
        "rotary_angle",
        target_deg,
        profile.rotary.angle_decimals,
        profile.suppress_trailing_zeros,
    )?;
    if modal.rotary_word.as_deref() == Some(a_str.as_str()) {
        return Ok(());
    }
    let g_code = if rapid { "G0" } else { "G1" };
    let mut words = Vec::with_capacity(4);
    if modal.motion_code != Some(g_code) {
        words.push(g_code.to_string());
        modal.motion_code = Some(g_code);
    }
    words.push(format!("{axis_letter}{a_str}"));
    modal.rotary_word = Some(a_str);
    if !rapid {
        let f_deg = feed_deg_min
            .unwrap_or(profile.rotary.max_rotary_feed_deg_min)
            .clamp(1.0, profile.rotary.max_rotary_feed_deg_min.max(1.0));
        let fs = format_finite_decimal(
            "F",
            f_deg,
            profile.feed_decimals,
            profile.suppress_trailing_zeros,
        )?;
        if modal.f_word.as_deref() != Some(fs.as_str()) {
            words.push(format!("F{fs}"));
            modal.f_word = Some(fs);
        }
    }
    writer.push_code_line(&words.join(" "))
}

#[allow(clippy::too_many_arguments)]
fn emit_rotary_motion(
    writer: &mut LineWriter<'_>,
    profile: &PostProfile,
    modal: &mut ModalState,
    axis_letter: char,
    start_wcs: DVec3,
    end_wcs: DVec3,
    start_deg: f64,
    end_deg: f64,
    feed_mm_min: Option<f64>,
    effective_radius_mm: f64,
) -> Result<(), PostError> {
    if let Some(swap) = profile.rotary.swap_linear_axis {
        ensure_g94_mode(writer, modal)?;
        let lin_mm = end_deg.to_radians() * effective_radius_mm.max(1.0);
        let mapped_wcs = match swap {
            SwapAxisTarget::ReplaceY => DVec3::new(end_wcs.x, lin_mm, end_wcs.z),
            SwapAxisTarget::ReplaceX => DVec3::new(lin_mm, end_wcs.y, end_wcs.z),
        };
        return emit_linear_or_rapid(writer, profile, modal, mapped_wcs, feed_mm_min);
    }

    let strip = profile.suppress_trailing_zeros;
    let (xs, qx_u, qx_mm) = quantize_coord("X", end_wcs.x, profile)?;
    let (ys, qy_u, qy_mm) = quantize_coord("Y", end_wcs.y, profile)?;
    let (zs, qz_u, qz_mm) = quantize_coord("Z", end_wcs.z, profile)?;
    let as_ = format_finite_decimal(
        "rotary_angle",
        end_deg,
        profile.rotary.angle_decimals,
        strip,
    )?;

    let x_changed = modal.x_word.as_deref() != Some(xs.as_str());
    let y_changed = modal.y_word.as_deref() != Some(ys.as_str());
    let z_changed = modal.z_word.as_deref() != Some(zs.as_str());
    let a_changed = modal.rotary_word.as_deref() != Some(as_.as_str());

    if !x_changed && !y_changed && !z_changed && !a_changed {
        return Ok(());
    }

    let has_rot_delta = (end_deg - start_deg).abs() > 1e-6;
    let use_g93 = feed_mm_min.is_some()
        && has_rot_delta
        && profile.rotary.supports_g93_inverse_time
        && profile.rotary.use_g93_for_simultaneous;

    let mut words: Vec<String> = Vec::with_capacity(7);
    if use_g93 {
        if !modal.feed_mode_g93 {
            words.push("G93".to_string());
            modal.feed_mode_g93 = true;
            modal.motion_code = None;
            modal.f_word = None;
        }
    } else {
        ensure_g94_mode(writer, modal)?;
    }

    let g_target = if feed_mm_min.is_some() { "G1" } else { "G0" };
    if modal.motion_code != Some(g_target) {
        words.push(g_target.to_string());
        modal.motion_code = Some(g_target);
    }
    if x_changed {
        words.push(format!("X{xs}"));
        modal.x_word = Some(xs);
        modal.last_emitted_pos_units[0] = qx_u;
        modal.last_emitted_pos_mm[0] = qx_mm;
    }
    if y_changed {
        words.push(format!("Y{ys}"));
        modal.y_word = Some(ys);
        modal.last_emitted_pos_units[1] = qy_u;
        modal.last_emitted_pos_mm[1] = qy_mm;
    }
    if z_changed {
        words.push(format!("Z{zs}"));
        modal.z_word = Some(zs);
        modal.last_emitted_pos_units[2] = qz_u;
        modal.last_emitted_pos_mm[2] = qz_mm;
    }
    if a_changed {
        words.push(format!("{axis_letter}{as_}"));
        modal.rotary_word = Some(as_);
    }

    if let Some(f_mm) = feed_mm_min {
        if use_g93 {
            let f_inv = compute_inverse_time_feed_g93(
                start_wcs,
                end_wcs,
                start_deg,
                end_deg,
                effective_radius_mm,
                f_mm,
                profile.rotary.max_rotary_feed_deg_min,
            )
            .unwrap_or(60.0);
            // RS274NGC mandates an explicit F word on EVERY G93 block
            let fs = format_decimal(f_inv, profile.feed_decimals.max(2), strip);
            words.push(format!("F{fs}"));
            modal.f_word = Some(fs);
        } else if !x_changed && !y_changed && !z_changed && has_rot_delta {
            let f_deg = compute_rotary_angular_feed_deg_min(
                f_mm,
                effective_radius_mm,
                profile.rotary.max_rotary_feed_deg_min,
            );
            let fs = format_decimal(f_deg, profile.feed_decimals, strip);
            if modal.f_word.as_deref() != Some(fs.as_str()) {
                words.push(format!("F{fs}"));
                modal.f_word = Some(fs);
            }
        } else {
            let f_scaled = profile.units.scale_from_mm(f_mm).max(0.1);
            let fs = format_decimal(f_scaled, profile.feed_decimals, strip);
            if modal.f_word.as_deref() != Some(fs.as_str()) {
                words.push(format!("F{fs}"));
                modal.f_word = Some(fs);
            }
        }
    }

    writer.push_code_line(&words.join(" "))
}
