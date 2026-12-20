//! Extended standalone G-code backplot dialects, M4-decomposed fault diagnostics,
//! `GCodeError::LimitExceeded` DoS boundary, and `p45-m2` radius-mode arcs, incremental/G93 rotary
//! motion, Fusion/cylindrical headers, G98/G99 canned cycles, and hazardous controller code BDD
//! steps (`behavior/simulation/backplot_dialects_and_faults.feature`,
//! `behavior/simulation/gcode_arcs_cycles_and_headers.feature`).

use std::f64::consts::PI;

use chip_gcode::{DEFAULT_MAX_INPUT_BYTES, ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_math::MM_PER_INCH;
use chip_project::BackplotStockSource;

use super::standalone_backplot::{
    BackplotRunObservation, PendingBackplotProgram, StandaloneBackplotBddState,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::TempDiskFile,
        params::{
            BackplotDialectFeature, BackplotModalSafetyFault, BackplotProgramKind,
            BackplotSyntaxFault, HazardousControllerCodeKind,
        },
    },
    template::StepArgs,
    world::BddWorld,
};

/// Registers all extended standalone G-code backplot BDD steps (`p44-m3`, `p45-m2`).
pub fn register(reg: &mut StepRegistry) {
    // ── backplot_dialects_and_faults.feature ─────────────────────────────────────────────────
    reg.given_param(
        "an external G-code file exercising {feature:BackplotDialectFeature}",
        given_dialect_feature_gcode,
    );
    reg.then_param(
        "standalone backplot resolves the {feature:BackplotDialectFeature} dialect geometry with zero parse diagnostics",
        then_dialect_feature_verified,
    );
    reg.given_template(
        "an external G-code file containing a {fault:BackplotSyntaxFault} parse fault on line {line:usize}",
        given_syntax_fault_on_line,
    );
    reg.then_template(
        "the G-code loader reports a {fault:BackplotSyntaxFault} parse diagnostic on line {line:usize}",
        then_syntax_fault_reported_on_line,
    );
    reg.given_template(
        "an external G-code file containing a {fault:BackplotModalSafetyFault} modal safety fault on line {line:usize}",
        given_modal_safety_fault_on_line,
    );
    reg.then_template(
        "the G-code loader reports a {fault:BackplotModalSafetyFault} modal safety diagnostic on line {line:usize}",
        then_modal_safety_fault_reported_on_line,
    );
    reg.given(
        "an oversized external G-code file exceeding the safety size ceiling on disk",
        given_gcode_oversized_file_on_disk,
    );
    reg.when(
        "I attempt to open the oversized external G-code file",
        when_attempt_open_invalid_gcode_file,
    );
    reg.then(
        "opening the oversized external G-code file fails with file-size-limit",
        then_rejects_gcode_oversized_file,
    );

    // ── gcode_arcs_cycles_and_headers.feature ────────────────────────────────────────────────
    reg.given_param(
        "an external G-code program with {program:BackplotProgramKind}",
        given_backplot_program_kind,
    );
    reg.then(
        "both minor and major radius-mode arcs match their analytical sweep distance with zero parse diagnostics",
        then_minor_and_major_r_arcs_swept_accurately,
    );
    reg.then(
        "standalone backplot reports line-numbered diagnostics for oversized-chord and full-circle radius-mode arcs",
        then_invalid_r_arc_diagnostics_reported,
    );
    reg.then(
        "incremental G91 positioning resolves to the expected cutting travel with zero parse diagnostics",
        then_incremental_g91_verified,
    );
    reg.then(
        "inverse-time G93 rotary motion resolves the A rotary axis and finite cycle time with zero parse diagnostics",
        then_inverse_time_g93_rotary_verified,
    );
    reg.then(
        "standalone backplot extracts the Fusion inch stock dimensions and cutter diameters from program headers",
        then_fusion_inch_headers_verified,
    );
    reg.then(
        "standalone backplot extracts the cylindrical rotary stock dimensions and rotary axis from program headers",
        then_cylindrical_rotary_headers_verified,
    );
    reg.then(
        "canned drilling cycles return to the initial plane or retract plane according to the active return mode",
        then_g98_and_g99_retract_planes_verified,
    );
    reg.then(
        "malformed canned drilling cycles surface explicit line-numbered diagnostics",
        then_malformed_canned_cycles_reported,
    );
    reg.given_param(
        "an external G-code file containing the {hazard:HazardousControllerCodeKind} hazardous controller code on line 2",
        given_single_hazardous_controller_code,
    );
    reg.then_param(
        "standalone backplot reports an unsupported-code warning for {hazard:HazardousControllerCodeKind} on line 2",
        then_single_hazardous_controller_code_reported,
    );
}

// ── Scenario Outline 1: Focused single-feature extended dialect programs ─────────────────────────

fn given_dialect_feature_gcode(
    world: &mut BddWorld,
    feature: BackplotDialectFeature,
) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();

    let (label, gcode) = match feature {
        BackplotDialectFeature::VerticalPlaneArcs => {
            let gcode = "\
( Stock:        X=80.000  Y=60.000  Z=20.000 mm )
( WCS Zero:     Stock Top Front-Left )
(T1 D=6.0 CR=0. - ZMIN=-2.0 - flat end mill)
G90 G21 G17 G91.1 G54
T1 M6
S12000 M3
G0 X15.0 Y15.0 Z15.0
G0 X15.0 Y15.0 Z2.0
G1 X25.0 Y15.0 Z-2.0 F400
G18 G2 X30.0 Z3.0 I5.0 K0.0 F600
G17
G0 X50.0 Y15.0 Z15.0
G0 X50.0 Y15.0 Z2.0
G1 X50.0 Y25.0 Z-1.5 F400
G19 G2 Y30.0 Z3.5 J5.0 K0.0 F600
G17
G0 Z15.0
M5
M30
"
            .to_string();
            ("dialect_vertical_plane_arcs", gcode)
        }
        BackplotDialectFeature::AbsoluteArcCenters => {
            let r = world.rng.f64_step("bp_g901_radius_mm", 8.0, 14.0, 2.0);
            let x_start = 20.0;
            let x_center = x_start + r;
            let x_end = x_center + r;
            let gcode = format!(
                "\
( Stock:        X=80.000  Y=60.000  Z=20.000 mm )
( WCS Zero:     Stock Top Front-Left )
(T1 D=6.0 CR=0. - ZMIN=-2.0 - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X{x_start:.3} Y25.0 Z15.0
G0 X{x_start:.3} Y25.0 Z2.0
G1 Z-2.0 F300
G90.1
G3 X{x_end:.3} Y25.0 I{x_center:.3} J25.0 F800
G91.1
G0 Z15.0
M5
M30
"
            );
            // Plunge 4.0 mm + semicircle arc PI * r.
            world.simulation.backplot.expected_arc_sweep_mm = Some(4.0 + PI * r);
            ("dialect_absolute_arc_centers", gcode)
        }
        BackplotDialectFeature::CannedCyclesWithToolChanges => {
            let gcode = "\
( Stock:        X=90.000  Y=60.000  Z=20.000 mm )
( WCS Zero:     Stock Top Front-Left )
(T1 D=6.0 CR=0. - ZMIN=-2.0 - flat end mill)
(T2 D=5.0 CR=0. - ZMIN=-8.0 - twist drill)
(T3 D=4.0 CR=0. - ZMIN=-3.0 - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X12.0 Y15.0 Z15.0
G1 Z-2.0 F300
G1 X30.0 Y15.0 F600
G0 Z15.0
T2 M6
S6000 M3
G0 X20.0 Y40.0 Z15.0
G98 G81 X20.0 Y40.0 Z-3.0 R2.0 F250
G99 G82 X35.0 Y40.0 Z-4.0 R2.0 P0.4 F250
G98 G83 X50.0 Y40.0 Z-8.0 R2.0 Q2.5 F250
G98 G73 X65.0 Y40.0 Z-8.0 R2.0 Q2.0 F250
G80
G0 Z15.0
T3 M6
S14000 M4
G0 X70.0 Y15.0 Z15.0
G1 Z-2.0 F300
G1 X70.0 Y30.0 F600
G0 Z15.0
M5
M30
"
            .to_string();
            world.simulation.backplot.expected_header_tool_numbers = vec![1, 2, 3];
            world.simulation.backplot.expected_section_count = 3;
            ("dialect_canned_cycles_multitool", gcode)
        }
        BackplotDialectFeature::HeaderStockToolHints => {
            let stock_x = world.rng.f64_step("bp_hdr_stock_x", 84.0, 96.0, 2.0);
            let stock_y = world.rng.f64_step("bp_hdr_stock_y", 54.0, 66.0, 2.0);
            let gcode = format!(
                "\
( Generated by ChipCutter )
( Stock:        X={stock_x:.3}  Y={stock_y:.3}  Z=20.000 mm )
( WCS Zero:     Stock Top Front-Left )
( Safe Z:       Clearance=15.000  Retract=5.000 mm )
( Tools Used: )
(   T1: 6mm 6mm Flat Endmill [Stickout: 25mm] )
(T2 D=5.0 CR=0. - ZMIN=-5.0 - twist drill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15.0 Y15.0 Z15.0
G1 Z-2.0 F300
G1 X45.0 Y15.0 F700
G0 Z15.0
T2 M6
S6000 M3
G0 X25.0 Y35.0 Z15.0
G98 G81 X25.0 Y35.0 Z-5.0 R2.0 F250
G80
G0 Z15.0
M5
M30
"
            );
            world.simulation.backplot.expected_header_tool_numbers = vec![1, 2];
            world.simulation.backplot.expected_section_count = 2;
            ("dialect_header_stock_tool_hints", gcode)
        }
    };

    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: label.to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

/// Verifies a single extended standalone backplot dialect feature parsed cleanly with zero
/// parse diagnostics and produced the expected geometry/section/header resolution.
pub fn verify_single_backplot_dialect_feature(
    obs: &BackplotRunObservation,
    feature: BackplotDialectFeature,
    expected_arc_sweep_mm: Option<f64>,
    expected_tools: &[u32],
    min_sections: usize,
) -> Result<(), StepError> {
    if !obs.parse_diagnostics.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected zero parse diagnostics for dialect feature {feature:?}, got {:?}",
            obs.parse_diagnostics
        )));
    }
    match feature {
        BackplotDialectFeature::VerticalPlaneArcs => {
            if obs.total_segments < 8 {
                return Err(StepError::Assertion(format!(
                    "vertical-plane-arcs expected >= 8 segments across G18/G19 arcs, got {}",
                    obs.total_segments
                )));
            }
        }
        BackplotDialectFeature::AbsoluteArcCenters => {
            let expected = expected_arc_sweep_mm.ok_or_else(|| {
                StepError::MissingState(
                    "expected_arc_sweep_mm for absolute-arc-centers".to_string(),
                )
            })?;
            if (obs.cutting_distance_mm - expected).abs() > 1.5 {
                return Err(StepError::Assertion(format!(
                    "G90.1 absolute-arc-centers cutting distance {:.3} mm differs from expected {:.3} mm",
                    obs.cutting_distance_mm, expected
                )));
            }
        }
        BackplotDialectFeature::CannedCyclesWithToolChanges => {
            for &t in expected_tools {
                if !obs.tool_numbers_used.contains(&t) {
                    return Err(StepError::Assertion(format!(
                        "canned-cycles-with-tool-changes missing tool T{t} in {:?}",
                        obs.tool_numbers_used
                    )));
                }
            }
            if obs.section_count < min_sections {
                return Err(StepError::Assertion(format!(
                    "canned-cycles-with-tool-changes expected >= {min_sections} tool sections, got {}",
                    obs.section_count
                )));
            }
            if obs.total_segments < 12 {
                return Err(StepError::Assertion(format!(
                    "canned-cycles-with-tool-changes expected >= 12 segments, got {}",
                    obs.total_segments
                )));
            }
        }
        BackplotDialectFeature::HeaderStockToolHints => {
            if obs.stock_source != BackplotStockSource::HeaderComment {
                return Err(StepError::Assertion(format!(
                    "header-stock-tool-hints expected stock_source=HeaderComment, got {:?}",
                    obs.stock_source
                )));
            }
            for &t in expected_tools {
                if !obs.header_tool_numbers.contains(&t) {
                    return Err(StepError::Assertion(format!(
                        "header-stock-tool-hints missing header tool T{t}; got {:?}",
                        obs.header_tool_numbers
                    )));
                }
            }
            if obs.section_count < min_sections {
                return Err(StepError::Assertion(format!(
                    "header-stock-tool-hints expected >= {min_sections} sections, got {}",
                    obs.section_count
                )));
            }
        }
    }
    Ok(())
}

fn then_dialect_feature_verified(
    world: &mut BddWorld,
    feature: BackplotDialectFeature,
) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    verify_single_backplot_dialect_feature(
        obs,
        feature,
        world.simulation.backplot.expected_arc_sweep_mm,
        &world.simulation.backplot.expected_header_tool_numbers,
        world.simulation.backplot.expected_section_count,
    )
}

/// Legacy multi-feature verifier kept exported for existing negative unit tests.
#[cfg(test)]
pub fn verify_extended_backplot_dialects(
    obs: &BackplotRunObservation,
    expected_tools: &[u32],
    min_sections: usize,
) -> Result<(), StepError> {
    if obs.stock_source != BackplotStockSource::HeaderComment {
        return Err(StepError::Assertion(format!(
            "expected stock resolved from HeaderComment, got {:?}",
            obs.stock_source
        )));
    }
    for &t in expected_tools {
        if !obs.header_tool_numbers.contains(&t) {
            return Err(StepError::Assertion(format!(
                "expected tool T{t} resolved from HeaderComment; header_tool_numbers={:?}",
                obs.header_tool_numbers
            )));
        }
        if !obs.tool_numbers_used.contains(&t) {
            return Err(StepError::Assertion(format!(
                "expected tool T{t} in tool_numbers_used; got {:?}",
                obs.tool_numbers_used
            )));
        }
    }
    if obs.section_count < min_sections {
        return Err(StepError::Assertion(format!(
            "expected at least {min_sections} tool sections across M6 switches, got {}",
            obs.section_count
        )));
    }
    if obs.total_segments < 20 {
        return Err(StepError::Assertion(format!(
            "expected >= 20 simulated segments across arcs/canned cycles/multi-tool changes, got {}",
            obs.total_segments
        )));
    }
    if !obs.parse_diagnostics.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected zero parse diagnostics for valid extended dialect program, got {:?}",
            obs.parse_diagnostics
        )));
    }
    Ok(())
}

// ── Single-Fault Syntax & Modal Safety Parse Diagnostic Outlines ───────────────────────────────

fn syntax_fault_spec(fault: BackplotSyntaxFault) -> (ParseDiagnosticKind, ParseSeverity) {
    match fault {
        BackplotSyntaxFault::SyntaxError => {
            (ParseDiagnosticKind::SyntaxError, ParseSeverity::Error)
        }
        BackplotSyntaxFault::UnclosedComment => {
            (ParseDiagnosticKind::UnclosedComment, ParseSeverity::Warning)
        }
        BackplotSyntaxFault::NonFiniteNumber => {
            (ParseDiagnosticKind::NonFiniteNumber, ParseSeverity::Error)
        }
        BackplotSyntaxFault::UnknownCode => {
            (ParseDiagnosticKind::UnknownCode, ParseSeverity::Warning)
        }
    }
}

fn given_syntax_fault_on_line(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: BackplotSyntaxFault = args.param("fault")?;
    let line = args.usize("line")?;
    if line < 2 {
        return Err(StepError::InvalidParameter(format!(
            "syntax fault line must be >= 2 (line 1 is preamble), got {line}"
        )));
    }
    world.simulation.backplot = StandaloneBackplotBddState::default();

    let mut lines = vec!["G90 G21 G17 G54".to_string()];
    while lines.len() + 1 < line {
        lines.push("G0 X0 Y0 Z10".to_string());
    }
    let fault_line = match fault {
        BackplotSyntaxFault::SyntaxError => "G0 X10 @ Y20",
        BackplotSyntaxFault::UnclosedComment => "(unclosed header comment",
        BackplotSyntaxFault::NonFiniteNumber => "G0 XNaN Y0",
        BackplotSyntaxFault::UnknownCode => "G999 M777",
    };
    lines.push(fault_line.to_string());
    lines.push("M30".to_string());
    let gcode = format!("{}\n", lines.join("\n"));

    let (kind, _) = syntax_fault_spec(fault);
    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_extended_faults = vec![(line, kind)];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: format!("syntax_fault_{fault:?}_line_{line}"),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn then_syntax_fault_reported_on_line(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault: BackplotSyntaxFault = args.param("fault")?;
    let line = args.usize("line")?;
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let (kind, severity) = syntax_fault_spec(fault);
    verify_single_backplot_parse_diagnostic(obs, line, kind, severity)
}

fn modal_safety_fault_spec(
    fault: BackplotModalSafetyFault,
) -> (ParseDiagnosticKind, ParseSeverity) {
    match fault {
        BackplotModalSafetyFault::ToolLengthOffset => {
            (ParseDiagnosticKind::ToolLengthOffset, ParseSeverity::Info)
        }
        BackplotModalSafetyFault::BlockDelete => {
            (ParseDiagnosticKind::BlockDelete, ParseSeverity::Warning)
        }
        BackplotModalSafetyFault::WcsSwitch => {
            (ParseDiagnosticKind::WcsSwitch, ParseSeverity::Warning)
        }
        BackplotModalSafetyFault::SpindleNotRunning => (
            ParseDiagnosticKind::SpindleNotRunning,
            ParseSeverity::Warning,
        ),
        BackplotModalSafetyFault::InvalidFeedrate => {
            (ParseDiagnosticKind::InvalidFeedrate, ParseSeverity::Error)
        }
        BackplotModalSafetyFault::AmbiguousDwell => {
            (ParseDiagnosticKind::AmbiguousDwell, ParseSeverity::Warning)
        }
        BackplotModalSafetyFault::MachineRetract => {
            (ParseDiagnosticKind::MachineRetract, ParseSeverity::Info)
        }
    }
}

fn given_modal_safety_fault_on_line(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault: BackplotModalSafetyFault = args.param("fault")?;
    let line = args.usize("line")?;
    if line < 2 {
        return Err(StepError::InvalidParameter(format!(
            "modal safety fault line must be >= 2, got {line}"
        )));
    }
    world.simulation.backplot = StandaloneBackplotBddState::default();

    let mut lines = vec!["G90 G21 G17 G54".to_string()];
    let needs_spindle = matches!(
        fault,
        BackplotModalSafetyFault::InvalidFeedrate | BackplotModalSafetyFault::AmbiguousDwell
    );
    if needs_spindle {
        if line < 3 {
            return Err(StepError::InvalidParameter(format!(
                "modal safety fault {fault:?} requires line >= 3 after spindle start, got {line}"
            )));
        }
        lines.push("S12000 M3".to_string());
    }
    while lines.len() + 1 < line {
        lines.push("G0 X0 Y0 Z10".to_string());
    }
    let fault_line = match fault {
        BackplotModalSafetyFault::ToolLengthOffset => "G43 H1 Z10",
        BackplotModalSafetyFault::BlockDelete => "/ G0 X5 Y5 Z10",
        BackplotModalSafetyFault::WcsSwitch => "G55",
        BackplotModalSafetyFault::SpindleNotRunning => "G1 X10 Y0 Z-1 F500",
        BackplotModalSafetyFault::InvalidFeedrate => "G1 X15 Y0 F0",
        BackplotModalSafetyFault::AmbiguousDwell => "G4 P500",
        BackplotModalSafetyFault::MachineRetract => "G53 G0 Z0",
    };
    lines.push(fault_line.to_string());
    if needs_spindle {
        lines.push("M5".to_string());
    }
    lines.push("M30".to_string());
    let gcode = format!("{}\n", lines.join("\n"));

    let (kind, _) = modal_safety_fault_spec(fault);
    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_extended_faults = vec![(line, kind)];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: format!("modal_safety_fault_{fault:?}_line_{line}"),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn then_modal_safety_fault_reported_on_line(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault: BackplotModalSafetyFault = args.param("fault")?;
    let line = args.usize("line")?;
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let (kind, severity) = modal_safety_fault_spec(fault);
    verify_single_backplot_parse_diagnostic(obs, line, kind, severity)
}

/// Verifies a single line-numbered parse diagnostic with its exact expected `kind` and `severity`.
/// Error-severity diagnostics must also prevent `obs.passed == true`.
pub fn verify_single_backplot_parse_diagnostic(
    obs: &BackplotRunObservation,
    expected_line: usize,
    expected_kind: ParseDiagnosticKind,
    expected_severity: ParseSeverity,
) -> Result<(), StepError> {
    if expected_severity == ParseSeverity::Error && obs.passed {
        return Err(StepError::Assertion(format!(
            "error-severity parse diagnostic {expected_kind:?} on line {expected_line} must not report passed=true"
        )));
    }
    let matched = obs.parse_diagnostics.iter().any(|d| {
        d.line == expected_line
            && d.kind == expected_kind
            && d.severity == expected_severity
            && !d.message.trim().is_empty()
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "missing expected parse diagnostic ({expected_line}, {expected_kind:?}, {expected_severity:?}); got {:?}",
            obs.parse_diagnostics
                .iter()
                .map(|d| (d.line, d.kind, d.severity))
                .collect::<Vec<_>>()
        )));
    }
    Ok(())
}

/// Verifies that every expected `(line, ParseDiagnosticKind)` pair appears with a non-empty
/// message and that the overall backplot run does not pass silently.
pub fn verify_extended_backplot_fault_diagnostics(
    obs: &BackplotRunObservation,
    expected: &[(usize, ParseDiagnosticKind)],
) -> Result<(), StepError> {
    if expected.is_empty() {
        return Err(StepError::Assertion(
            "expected fault list must not be empty".to_string(),
        ));
    }
    if obs.passed {
        return Err(StepError::Assertion(
            "faulty G-code program must not report passed=true".to_string(),
        ));
    }
    for &(line, kind) in expected {
        let matched = obs
            .parse_diagnostics
            .iter()
            .any(|d| d.line == line && d.kind == kind && !d.message.trim().is_empty());
        if !matched {
            return Err(StepError::Assertion(format!(
                "missing expected parse diagnostic {:?} on line {line}; got {:?}",
                kind,
                obs.parse_diagnostics
                    .iter()
                    .map(|d| (d.line, d.kind, d.severity))
                    .collect::<Vec<_>>()
            )));
        }
    }
    Ok(())
}

// ── Oversized G-code file DoS limit rejection across all 4 drivers ──────────────────────────────

pub(crate) fn given_gcode_oversized_file_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    let target_bytes = DEFAULT_MAX_INPUT_BYTES + 4096;
    let line = b"(oversized gcode payload padding line for dos limit verification)\n";
    let mut payload = Vec::with_capacity(target_bytes + line.len());
    while payload.len() <= target_bytes {
        payload.extend_from_slice(line);
    }
    let tmp = TempDiskFile::create("oversized_gcode", "nc", &payload)?;
    world.simulation.backplot.oversized_gcode_file = Some(tmp);
    world.simulation.backplot.oversized_open_err = None;
    Ok(())
}

pub(crate) fn when_attempt_open_invalid_gcode_file(world: &mut BddWorld) -> Result<(), StepError> {
    let path = world
        .simulation
        .backplot
        .oversized_gcode_file
        .as_ref()
        .ok_or_else(|| StepError::MissingState("oversized G-code temp file".to_string()))?
        .path
        .clone();

    let open_err = world.driver.attempt_open_invalid_gcode_file(&path)?;
    world.mark_driver_exercised();
    world.simulation.backplot.oversized_open_err = open_err;
    Ok(())
}

/// Verifies that opening an oversized G-code file was rejected with a clear safety-limit error.
pub fn verify_oversized_gcode_rejected(open_err: Option<&str>) -> Result<(), StepError> {
    let err = open_err.ok_or_else(|| {
        StepError::Assertion(
            "expected oversized G-code file to be rejected, but open succeeded".to_string(),
        )
    })?;
    let lower = err.to_ascii_lowercase();
    if !(lower.contains("limit")
        || lower.contains("exceed")
        || lower.contains("input_bytes")
        || lower.contains("too large"))
    {
        return Err(StepError::Assertion(format!(
            "oversized G-code rejection error is not clear: '{err}'"
        )));
    }
    Ok(())
}

pub(crate) fn then_rejects_gcode_oversized_file(world: &mut BddWorld) -> Result<(), StepError> {
    verify_oversized_gcode_rejected(world.simulation.backplot.oversized_open_err.as_deref())
}

// ── p45-m2: gcode_arcs_cycles_and_headers.feature (6 scenarios) ──────────────────────────────────

fn given_backplot_program_kind(
    world: &mut BddWorld,
    program: BackplotProgramKind,
) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    match program {
        BackplotProgramKind::RModeMinorAndMajorArcs => given_r_mode_minor_major_arcs(world),
        BackplotProgramKind::InvalidRArcFaults => given_invalid_r_arc_faults(world),
        BackplotProgramKind::IncrementalG91Positioning => given_incremental_g91_positioning(world),
        BackplotProgramKind::InverseTimeG93Rotary => given_inverse_time_g93_rotary(world),
        BackplotProgramKind::FusionInchHeaders => given_fusion_inch_headers(world),
        BackplotProgramKind::CylindricalRotaryHeaders => given_cylindrical_rotary_headers(world),
        BackplotProgramKind::CannedCycleRetractPlanes => given_canned_cycle_retract_planes(world),
        BackplotProgramKind::MalformedCannedCycles => given_malformed_canned_cycles(world),
    }
}

fn given_r_mode_minor_major_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    let r = world.rng.f64_step("bp_r_arc_radius_mm", 8.0, 12.0, 2.0);
    let x0 = 25.0;
    let x1 = x0 + r;
    let y0 = 25.0;

    // Chord == r -> exact 60 deg minor arc (+R) and 300 deg major arc (-R) across both CW & CCW!
    // Plunge Z=2.0 -> Z=-2.0 is 4.0 mm; four arcs sum to 2 * full circumference = 4 * PI * r.
    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - ZMIN=-2.0 - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X{x0:.3} Y{y0:.3} Z15.0
G0 X{x0:.3} Y{y0:.3} Z2.0
G1 Z-2.0 F300
G2 X{x1:.3} Y{y0:.3} R{r:.3} F600
G3 X{x0:.3} Y{y0:.3} R-{r:.3} F600
G3 X{x1:.3} Y{y0:.3} R{r:.3} F600
G2 X{x0:.3} Y{y0:.3} R-{r:.3} F600
G0 Z15.0
M5
M30
"
    );
    world.simulation.backplot.expected_arc_sweep_mm = Some(4.0 + 4.0 * PI * r);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "r_mode_minor_major_arcs".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

/// Verifies minor (`+R`) and major (`-R`) arcs swept their combined analytical path length cleanly.
pub fn verify_r_mode_minor_major_arc_sweep(
    obs: &BackplotRunObservation,
    expected_cut_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if !obs.parse_diagnostics.is_empty() {
        return Err(StepError::Assertion(format!(
            "valid minor/major R-mode arcs produced unexpected parse diagnostics: {:?}",
            obs.parse_diagnostics
        )));
    }
    if obs.total_segments < 6 {
        return Err(StepError::Assertion(format!(
            "expected >= 6 segments for minor/major R-mode arc program, got {}",
            obs.total_segments
        )));
    }
    if (obs.cutting_distance_mm - expected_cut_mm).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "R-mode minor/major arc cutting distance {:.3} mm differs from analytical sweep {:.3} mm (tol {tol_mm} mm)",
            obs.cutting_distance_mm, expected_cut_mm
        )));
    }
    Ok(())
}

fn then_minor_and_major_r_arcs_swept_accurately(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let expected = world
        .simulation
        .backplot
        .expected_arc_sweep_mm
        .ok_or_else(|| StepError::MissingState("expected_arc_sweep_mm".to_string()))?;
    verify_r_mode_minor_major_arc_sweep(obs, expected, 1.5)
}

fn given_invalid_r_arc_faults(world: &mut BddWorld) -> Result<(), StepError> {
    // Exact 1-based line numbers (modal position stays at (10, 0, -1) on arc error):
    //  6: G2 X100 Y0 R10         -> oversized chord (> 2R)
    //  7: G2 X10 Y0 R10          -> full-circle R-mode (start == end)
    //  8: G2 X20 Y0 R0           -> zero radius R-mode
    //  9: G2 X20 Y10             -> missing both R and IJK
    // 10: G2 X10 Y0 I5 J0 P0.5   -> non-integer helical P turns
    // 11: G2 X25 Y0 I5 J0        -> IJK radius mismatch > 0.5 mm
    // 12: G2 X10 Y0 I0 J0        -> degenerate zero-radius IJK arc
    let gcode = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
S12000 M3
G0 X10 Y0 Z10
G1 Z-1.0 F300
G2 X100 Y0 R10
G2 X10 Y0 R10
G2 X20 Y0 R0
G2 X20 Y10
G2 X10 Y0 I5 J0 P0.5
G2 X25 Y0 I5 J0
G2 X10 Y0 I0 J0
M5
M30
"
    .to_string();

    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_malformed_arc_lines = vec![6, 7, 8, 9, 10, 11, 12];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "invalid_r_arc_faults".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

/// Verifies oversized-chord (`line 6`) and full-circle (`line 7`) radius-mode arc diagnostics plus
/// every additional malformed-arc line in `expected_lines`.
pub fn verify_invalid_r_arc_diagnostics(
    obs: &BackplotRunObservation,
    oversized_chord_line: usize,
    full_circle_line: usize,
    expected_lines: &[usize],
) -> Result<(), StepError> {
    if obs.passed {
        return Err(StepError::Assertion(
            "invalid R-mode arc program must not report passed=true".to_string(),
        ));
    }
    let has_chord = obs.parse_diagnostics.iter().any(|d| {
        d.line == oversized_chord_line
            && d.kind == ParseDiagnosticKind::MalformedArc
            && d.message.to_ascii_lowercase().contains("chord")
    });
    if !has_chord {
        return Err(StepError::Assertion(format!(
            "missing oversized-chord MalformedArc diagnostic on line {oversized_chord_line}; got {:?}",
            obs.parse_diagnostics
        )));
    }
    let has_full = obs.parse_diagnostics.iter().any(|d| {
        d.line == full_circle_line
            && d.kind == ParseDiagnosticKind::MalformedArc
            && (d.message.to_ascii_lowercase().contains("full") || d.message.contains("360"))
    });
    if !has_full {
        return Err(StepError::Assertion(format!(
            "missing full-circle R-mode MalformedArc diagnostic on line {full_circle_line}; got {:?}",
            obs.parse_diagnostics
        )));
    }
    for &line in expected_lines {
        if !obs
            .parse_diagnostics
            .iter()
            .any(|d| d.line == line && d.kind == ParseDiagnosticKind::MalformedArc)
        {
            return Err(StepError::Assertion(format!(
                "missing MalformedArc diagnostic on line {line}; got {:?}",
                obs.parse_diagnostics
            )));
        }
    }
    Ok(())
}

fn then_invalid_r_arc_diagnostics_reported(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    verify_invalid_r_arc_diagnostics(
        obs,
        6,
        7,
        &world.simulation.backplot.expected_malformed_arc_lines,
    )
}

fn given_incremental_g91_positioning(world: &mut BddWorld) -> Result<(), StepError> {
    let dx1 = world.rng.f64_step("bp_g91_dx1_mm", 10.0, 18.0, 2.0);
    let dy1 = world.rng.f64_step("bp_g91_dy1_mm", 8.0, 16.0, 2.0);

    let gcode = format!(
        "\
( Stock:        X=60.000  Y=50.000  Z=20.000 mm )
( WCS Zero:     Stock Top Front-Left )
(T1 D=6.0 CR=0. - ZMIN=-2.0 - flat end mill)
G90 G94 G17 G21 G54
T1 M6
S12000 M3
G0 X10.0 Y10.0 Z15.0
G0 X10.0 Y10.0 Z2.0
G1 Z-2.0 F300
G91
G1 X{dx1:.3} F600
G1 Y{dy1:.3} F600
G90
G0 Z15.0
M5
M30
"
    );

    world.simulation.backplot.expected_inc_rotary_cut_mm = Some(4.0 + dx1 + dy1);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "incremental_g91_positioning".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

/// Verifies `G91` incremental linear positioning resolves to the expected cutting travel with
/// zero parse diagnostics.
pub fn verify_incremental_g91_positioning(
    obs: &BackplotRunObservation,
    expected_cut_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    if !obs.parse_diagnostics.is_empty() {
        return Err(StepError::Assertion(format!(
            "valid G91 incremental program produced unexpected parse diagnostics: {:?}",
            obs.parse_diagnostics
        )));
    }
    if (obs.cutting_distance_mm - expected_cut_mm).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "G91 incremental cutting distance {:.3} mm differs from expected {:.3} mm (tol {tol_mm} mm)",
            obs.cutting_distance_mm, expected_cut_mm
        )));
    }
    Ok(())
}

fn then_incremental_g91_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let expected = world
        .simulation
        .backplot
        .expected_inc_rotary_cut_mm
        .ok_or_else(|| StepError::MissingState("expected_inc_rotary_cut_mm".to_string()))?;
    verify_incremental_g91_positioning(obs, expected, 1.0)
}

fn given_inverse_time_g93_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let dx2 = world.rng.f64_step("bp_g93_dx2_mm", 10.0, 16.0, 2.0);
    let da_deg = world.rng.f64_step("bp_g93_da_deg", 60.0, 120.0, 30.0);

    let gcode = format!(
        "\
( Stock:        Cyl(X) D=40.000  L=80.000 mm )
( Rotary 4th:   A-Axis (X) | Continuous | Clearance R=25mm )
( Tools Used: )
(   T1: 6mm 6mm Flat Endmill [Stickout: 25mm] )
G90 G94 G17 G21 G54
T1 M6
S12000 M3
G0 X-20.0 Y0.0 Z25.0 A0.0
G0 X-20.0 Y0.0 Z22.0
G1 Z18.0 F300
G93
G1 X{x_end:.3} A{da_deg:.1} F12.0
G94
G0 Z25.0
M5
M30
",
        x_end = -20.0 + dx2,
    );

    world.simulation.backplot.expected_inc_rotary_cut_mm = Some(4.0 + dx2);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "inverse_time_g93_rotary".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: Some('A'),
        });
    Ok(())
}

/// Verifies `G93` inverse-time rotary integration produces finite cycle time and accurate cutting
/// travel along the detected rotary axis.
pub fn verify_incremental_and_g93_rotary(
    obs: &BackplotRunObservation,
    min_expected_cut_mm: f64,
    min_expected_time_sec: f64,
) -> Result<(), StepError> {
    if obs.detected_rotary_axis != Some('A') {
        return Err(StepError::Assertion(format!(
            "expected detected_rotary_axis == Some('A'), got {:?}",
            obs.detected_rotary_axis
        )));
    }
    if !obs.parse_diagnostics.is_empty() {
        return Err(StepError::Assertion(format!(
            "valid G91/G93 rotary program produced unexpected parse diagnostics: {:?}",
            obs.parse_diagnostics
        )));
    }
    if !obs.total_time_sec.is_finite() || obs.total_time_sec < min_expected_time_sec {
        return Err(StepError::Assertion(format!(
            "G93 inverse-time rotary cycle time {:.3} s must be finite and >= {min_expected_time_sec:.2} s",
            obs.total_time_sec
        )));
    }
    if obs.cutting_distance_mm < min_expected_cut_mm - 0.5 {
        return Err(StepError::Assertion(format!(
            "G91/G93 cutting distance {:.3} mm below expected >= {min_expected_cut_mm:.3} mm",
            obs.cutting_distance_mm
        )));
    }
    Ok(())
}

fn then_inverse_time_g93_rotary_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let min_cut = world
        .simulation
        .backplot
        .expected_inc_rotary_cut_mm
        .ok_or_else(|| StepError::MissingState("expected_inc_rotary_cut_mm".to_string()))?;
    // F12.0 in G93 alone contributes 60/12 = 5.0 sec.
    verify_incremental_and_g93_rotary(obs, min_cut, 4.5)
}

fn given_fusion_inch_headers(world: &mut BddWorld) -> Result<(), StepError> {
    let sx_in = world.rng.f64_step("bp_fus_sx_in", 3.0, 5.0, 0.5);
    let sy_in = world.rng.f64_step("bp_fus_sy_in", 2.0, 3.5, 0.5);
    let sz_in = world.rng.f64_step("bp_fus_sz_in", 0.5, 1.0, 0.25);

    let fusion_inch_gcode = format!(
        "\
(STOCK/BLOCK,{sx_in:.3},{sy_in:.3},{sz_in:.3},0.0,0.0,{sz_in:.3})
(T1 D=0.25 CR=0.03 - ZMIN=-0.20 - bull nose end mill)
(T2 D=0.50 TAPER=90deg - chamfer mill)
(T3 D=0.375 - ball end mill)
(T4 D=2.00 - face mill)
G90 G20 G17 G54
T1 M6
S10000 M3
G0 X0.5 Y0.5 Z0.5
G1 Z-0.1 F12.0
G1 X1.5 Y0.5 F30.0
G0 Z0.5
T2 M6
G0 X0.5 Y1.0 Z0.5
G1 Z-0.05 F10.0
G1 X1.5 Y1.0 F25.0
G0 Z0.5
T3 M6
G0 X0.5 Y1.2 Z0.5
G1 Z-0.05 F10.0
G1 X1.5 Y1.2 F25.0
G0 Z0.5
T4 M6
G0 X0.5 Y1.4 Z0.5
G1 Z-0.02 F15.0
G1 X1.5 Y1.4 F35.0
G0 Z0.5
M5
M30
"
    );

    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_fusion_stock_mm = Some([
        sx_in * MM_PER_INCH,
        sy_in * MM_PER_INCH,
        sz_in * MM_PER_INCH,
    ]);
    world.simulation.backplot.expected_fusion_tool_dias_mm = vec![
        (1, 0.25 * MM_PER_INCH),
        (2, 0.50 * MM_PER_INCH),
        (3, 0.375 * MM_PER_INCH),
        (4, 2.00 * MM_PER_INCH),
    ];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "fusion360_inch_headers".to_string(),
            gcode_text: fusion_inch_gcode,
            expected_units: Some(UnitsFallback::Inches),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_cylindrical_rotary_headers(world: &mut BddWorld) -> Result<(), StepError> {
    let cyl_d_mm = world.rng.f64_step("bp_cyl_d_mm", 36.0, 52.0, 4.0);
    let cyl_l_mm = world.rng.f64_step("bp_cyl_l_mm", 70.0, 100.0, 10.0);

    let cyl_rotary_gcode = format!(
        "\
( Generated by ChipCutter )
( Stock:        Cyl(X) D={cyl_d_mm:.3}  L={cyl_l_mm:.3} mm )
( Rotary 4th:   A-Axis (X) | Continuous | Clearance R=35mm )
( Safe Z:       Clearance=35.000  Retract=28.000 mm )
( Tools Used: )
(   T1: 6mm Ball Endmill [Stickout: 25mm] )
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X-10.0 Y0.0 Z35.0 A0.0
G1 Z24.0 F300
G1 X10.0 A45.0 F500
G0 Z35.0
M5
M30
"
    );

    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_cyl_stock_dims_mm = Some((cyl_d_mm, cyl_l_mm));
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "cylindrical_rotary_headers".to_string(),
            gcode_text: cyl_rotary_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: Some('A'),
        });
    Ok(())
}

/// Verifies Fusion 360 inch stock/tool headers were parsed into canonical millimeters.
pub fn verify_fusion_inch_headers(
    fusion_obs: &BackplotRunObservation,
    expected_fusion_stock_mm: [f64; 3],
    expected_fusion_tools_mm: &[(u32, f64)],
) -> Result<(), StepError> {
    if fusion_obs.initial_units != UnitsFallback::Inches {
        return Err(StepError::Assertion(format!(
            "Fusion inch header program expected Inches, got {:?}",
            fusion_obs.initial_units
        )));
    }
    if fusion_obs.stock_source != BackplotStockSource::HeaderComment
        || fusion_obs.stock_kind != "box"
    {
        return Err(StepError::Assertion(format!(
            "Fusion inch stock expected HeaderComment/box, got {:?}/{}",
            fusion_obs.stock_source, fusion_obs.stock_kind
        )));
    }
    for (idx, (&actual, &exp)) in fusion_obs
        .stock_size_mm
        .iter()
        .zip(expected_fusion_stock_mm.iter())
        .enumerate()
    {
        if (actual - exp).abs() > 0.1 {
            return Err(StepError::Assertion(format!(
                "Fusion inch stock axis {idx}: got {actual:.3} mm, expected {exp:.3} mm"
            )));
        }
    }
    for &(tn, exp_dia) in expected_fusion_tools_mm {
        let Some(&actual_dia) = fusion_obs.header_tool_diameters_mm.get(&tn) else {
            return Err(StepError::Assertion(format!(
                "missing Fusion header tool T{tn}; got {:?}",
                fusion_obs.header_tool_diameters_mm
            )));
        };
        if (actual_dia - exp_dia).abs() > 0.05 {
            return Err(StepError::Assertion(format!(
                "Fusion inch tool T{tn} diameter {actual_dia:.3} mm differs from expected {exp_dia:.3} mm"
            )));
        }
    }
    Ok(())
}

/// Verifies cylindrical rotary stock headers were parsed with exact length, diameter, and rotary axis.
pub fn verify_cylindrical_rotary_headers(
    cyl_obs: &BackplotRunObservation,
    expected_cyl_diameter_mm: f64,
    expected_cyl_length_mm: f64,
) -> Result<(), StepError> {
    if cyl_obs.stock_source != BackplotStockSource::HeaderComment
        || cyl_obs.stock_kind != "cylinder"
    {
        return Err(StepError::Assertion(format!(
            "cylindrical rotary header expected HeaderComment/cylinder, got {:?}/{}",
            cyl_obs.stock_source, cyl_obs.stock_kind
        )));
    }
    if cyl_obs.stock_rotary_axis != Some('A') {
        return Err(StepError::Assertion(format!(
            "cylindrical rotary header expected stock_rotary_axis == Some('A'), got {:?}",
            cyl_obs.stock_rotary_axis
        )));
    }
    let cyl_sz = cyl_obs.stock_size_mm;
    if (cyl_sz[0] - expected_cyl_length_mm).abs() > 0.1
        || (cyl_sz[1] - expected_cyl_diameter_mm).abs() > 0.1
        || (cyl_sz[2] - expected_cyl_diameter_mm).abs() > 0.1
    {
        return Err(StepError::Assertion(format!(
            "cylindrical stock size {cyl_sz:?} differs from expected L={expected_cyl_length_mm:.2}, D={expected_cyl_diameter_mm:.2}"
        )));
    }
    Ok(())
}

/// Legacy combined verifier kept exported for existing negative unit tests.
#[cfg(test)]
pub fn verify_fusion_inch_and_cylindrical_headers(
    fusion_obs: &BackplotRunObservation,
    expected_fusion_stock_mm: [f64; 3],
    expected_fusion_tools_mm: &[(u32, f64)],
    cyl_obs: &BackplotRunObservation,
    expected_cyl_diameter_mm: f64,
    expected_cyl_length_mm: f64,
) -> Result<(), StepError> {
    verify_fusion_inch_headers(
        fusion_obs,
        expected_fusion_stock_mm,
        expected_fusion_tools_mm,
    )?;
    verify_cylindrical_rotary_headers(cyl_obs, expected_cyl_diameter_mm, expected_cyl_length_mm)
}

fn then_fusion_inch_headers_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let exp_box = world
        .simulation
        .backplot
        .expected_fusion_stock_mm
        .ok_or_else(|| StepError::MissingState("expected_fusion_stock_mm".to_string()))?;
    verify_fusion_inch_headers(
        obs,
        exp_box,
        &world.simulation.backplot.expected_fusion_tool_dias_mm,
    )
}

fn then_cylindrical_rotary_headers_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let (exp_d, exp_l) = world
        .simulation
        .backplot
        .expected_cyl_stock_dims_mm
        .ok_or_else(|| StepError::MissingState("expected_cyl_stock_dims_mm".to_string()))?;
    verify_cylindrical_rotary_headers(obs, exp_d, exp_l)
}

fn given_canned_cycle_retract_planes(world: &mut BddWorld) -> Result<(), StepError> {
    let init_z = world.rng.f64_step("bp_canned_init_z_mm", 14.0, 20.0, 2.0);
    let r_plane = 2.0;

    let g98_gcode = format!(
        "\
(T1 D=5.0 - twist drill)
G90 G21 G17 G54
T1 M6
S6000 M3
G0 X0 Y0 Z{init_z:.2}
G98 G81 X10 Y10 Z-6.0 R{r_plane:.2} F200
X25 Y10
X40 Y10
G80
G0 Z{init_z:.2}
M5
M30
"
    );

    let g99_gcode = format!(
        "\
(T1 D=5.0 - twist drill)
G90 G21 G17 G54
T1 M6
S6000 M3
G0 X0 Y0 Z{init_z:.2}
G99 G81 X10 Y10 Z-6.0 R{r_plane:.2} F200
X25 Y10
X40 Y10
G80
G0 Z{init_z:.2}
M5
M30
"
    );

    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.pending_programs = vec![
        PendingBackplotProgram {
            label: "canned_g98_initial_plane".to_string(),
            gcode_text: g98_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        },
        PendingBackplotProgram {
            label: "canned_g99_r_plane".to_string(),
            gcode_text: g99_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        },
    ];
    Ok(())
}

fn given_malformed_canned_cycles(world: &mut BddWorld) -> Result<(), StepError> {
    //  6: G81 missing Z
    //  8: G81 missing R
    // 10: G81 Z above R
    // 12: G83 missing Q
    // 14: G83 Q <= 0
    // 16: G82 negative dwell P
    let faulty_canned_gcode = "\
(T1 D=5.0 - twist drill)
G90 G21 G17 G54
T1 M6
S6000 M3
G0 X0 Y0 Z15.0
G81 X10 Y10 R2.0 F200
G80
G81 X10 Y10 Z-5.0 F200
G80
G81 X10 Y10 Z5.0 R2.0 F200
G80
G83 X10 Y10 Z-8.0 R2.0 F200
G80
G83 X10 Y10 Z-8.0 R2.0 Q-1.0 F200
G80
G82 X10 Y10 Z-3.0 R2.0 P-0.5 F200
G80
M5
M30
"
    .to_string();

    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_canned_faults = vec![
        (6, ParseDiagnosticKind::InvalidCannedCycle),
        (8, ParseDiagnosticKind::InvalidCannedCycle),
        (10, ParseDiagnosticKind::InvalidCannedCycle),
        (12, ParseDiagnosticKind::InvalidCannedCycle),
        (14, ParseDiagnosticKind::InvalidCannedCycle),
        (16, ParseDiagnosticKind::InvalidCannedCycle),
    ];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "canned_cycle_faults".to_string(),
            gcode_text: faulty_canned_gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

/// Verifies `G98` initial-plane retract produces strictly more rapid Z travel than `G99` R-plane
/// retract on identical holes while both parse cleanly with zero errors.
pub fn verify_g98_vs_g99_retract_planes(
    g98_obs: &BackplotRunObservation,
    g99_obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    if !g98_obs.parse_diagnostics.is_empty() || !g99_obs.parse_diagnostics.is_empty() {
        return Err(StepError::Assertion(format!(
            "valid G98/G99 canned cycles produced parse diagnostics: g98={:?}, g99={:?}",
            g98_obs.parse_diagnostics, g99_obs.parse_diagnostics
        )));
    }
    if g98_obs.rapid_distance_mm <= g99_obs.rapid_distance_mm + 10.0 {
        return Err(StepError::Assertion(format!(
            "G98 initial-plane rapid travel ({:.2} mm) must exceed G99 R-plane rapid travel ({:.2} mm) by > 10 mm",
            g98_obs.rapid_distance_mm, g99_obs.rapid_distance_mm
        )));
    }
    if (g98_obs.cutting_distance_mm - g99_obs.cutting_distance_mm).abs() > 0.5 {
        return Err(StepError::Assertion(format!(
            "G98 ({:.2} mm) and G99 ({:.2} mm) should share identical cutting feed distance",
            g98_obs.cutting_distance_mm, g99_obs.cutting_distance_mm
        )));
    }
    Ok(())
}

fn then_g98_and_g99_retract_planes_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let batch = &world.simulation.backplot.batch_observations;
    if batch.len() < 2 {
        return Err(StepError::MissingState(
            "expected 2 canned-cycle backplot observations".to_string(),
        ));
    }
    verify_g98_vs_g99_retract_planes(&batch[0].1, &batch[1].1)
}

fn then_malformed_canned_cycles_reported(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("malformed canned-cycle observation".to_string()))?;
    verify_extended_backplot_fault_diagnostics(
        obs,
        &world.simulation.backplot.expected_canned_faults,
    )
}

fn hazardous_code_spec(hazard: HazardousControllerCodeKind) -> (&'static str, &'static str) {
    match hazard {
        HazardousControllerCodeKind::CoordinateRotationG68 => ("G68 X0 Y0 R45", "G68"),
        HazardousControllerCodeKind::CoordinateScalingG51 => ("G51 X0 Y0 P2.0", "G51"),
        HazardousControllerCodeKind::ProbingG38 => ("G38.2 Z-10 F100", "G38.2"),
        HazardousControllerCodeKind::ThreadingG33 => ("G33 Z-10 K1.5", "G33"),
        HazardousControllerCodeKind::RigidTappingG84 => ("G84 X10 Y10 Z-8 R2 F200", "G84"),
        HazardousControllerCodeKind::SmoothingG51 => ("G5.1 Q1", "G5.1"),
        HazardousControllerCodeKind::SubprogramReturnM99 => ("M99", "M99"),
    }
}

fn given_single_hazardous_controller_code(
    world: &mut BddWorld,
    hazard: HazardousControllerCodeKind,
) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let (line2, expected_code) = hazardous_code_spec(hazard);
    let gcode = format!("G90 G21 G17 G54\n{line2}\nM30\n");

    world.simulation.backplot.loader_only = true;
    world.simulation.backplot.expected_hazardous_codes = vec![(2, expected_code)];
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: format!("hazardous_{expected_code}"),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

/// Verifies every hazardous controller code appears on its exact line as `UnsupportedCode` with
/// matching normalized code label and non-empty diagnostic message.
pub fn verify_hazardous_controller_codes(
    obs: &BackplotRunObservation,
    expected_line_codes: &[(usize, &str)],
) -> Result<(), StepError> {
    if expected_line_codes.is_empty() {
        return Err(StepError::Assertion(
            "expected hazardous code list must not be empty".to_string(),
        ));
    }
    if obs.passed {
        return Err(StepError::Assertion(
            "program with hazardous controller codes must not report passed=true".to_string(),
        ));
    }
    for &(line, code) in expected_line_codes {
        let matched = obs.parse_diagnostics.iter().any(|d| {
            d.line == line
                && d.kind == ParseDiagnosticKind::UnsupportedCode
                && d.code.as_deref() == Some(code)
                && !d.message.trim().is_empty()
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "missing UnsupportedCode diagnostic for {code} on line {line}; got {:?}",
                obs.parse_diagnostics
                    .iter()
                    .map(|d| (d.line, d.kind, d.code.as_deref()))
                    .collect::<Vec<_>>()
            )));
        }
    }
    Ok(())
}

fn then_single_hazardous_controller_code_reported(
    world: &mut BddWorld,
    hazard: HazardousControllerCodeKind,
) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    let (_, expected_code) = hazardous_code_spec(hazard);
    verify_hazardous_controller_codes(obs, &[(2, expected_code)])
}
