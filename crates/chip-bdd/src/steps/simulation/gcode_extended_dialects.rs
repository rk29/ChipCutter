//! Extended G-code dialects, multi-turn helical arcs, canned cycles, lexer faults, enriched
//! headers, and modal G/M diagnostics BDD steps
//! (`behavior/simulation/gcode_extended_dialects_and_diagnostics.feature`).

use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_project::BackplotStockSource;

use super::standalone_backplot::{
    BackplotRunObservation, PendingBackplotProgram, StandaloneBackplotBddState,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::{
        GcodeArcDiagnosticFault, GcodeCannedCycleFault, GcodeExtendedFault,
        GcodeExtendedProgramKind, GcodeHeaderAndPlaneProgram, GcodeLexerFault, GcodeModalFault,
        ValidationSeverityKind,
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "an external G-code program with a multi-turn helical arc of radius {radius:VarNum} mm and {turns:VarInt} turns",
        given_multiturn_helical_gcode,
    );
    reg.then(
        "standalone backplot reports zero parse diagnostics",
        then_slot!(simulation.backplot.single_observation => verify_zero_parse_diagnostics),
    );
    reg.then_template(
        "standalone backplot cutting travel exceeds {min_mm:VarNum} mm",
        then_cutting_travel_exceeds,
    );

    reg.given_template(
        "an external G-code file containing the {fault:GcodeArcDiagnosticFault} arc diagnostic fault on line {line:usize}",
        given_arc_diagnostic_fault,
    );
    reg.then_template(
        "standalone backplot reports a {severity:ValidationSeverityKind} malformed-arc diagnostic for {fault:GcodeArcDiagnosticFault} on line {line:usize}",
        then_arc_diagnostic_reported,
    );

    reg.given_param(
        "an external G-code program exercising {kind:GcodeExtendedProgramKind}",
        given_extended_gcode_program,
    );
    reg.then_param(
        "standalone backplot confirms {kind:GcodeExtendedProgramKind} geometry and metadata",
        then_extended_gcode_program_verified,
    );

    reg.given_template(
        "an external G-code file containing the {fault:GcodeCannedCycleFault} canned-cycle fault on line {line:usize}",
        given_canned_cycle_fault,
    );
    reg.then_template(
        "standalone backplot reports a canned-cycle error for {fault:GcodeCannedCycleFault} on line {line:usize}",
        then_canned_cycle_fault_reported,
    );

    reg.given_template(
        "an external G-code file containing the {fault:GcodeLexerFault} lexer fault on line {line:usize}",
        given_lexer_fault,
    );
    reg.then_template(
        "standalone backplot reports a lexer error for {fault:GcodeLexerFault} on line {line:usize}",
        then_lexer_fault_reported,
    );

    reg.given_template(
        "an external G-code file containing the {fault:GcodeModalFault} modal fault on line {line:usize}",
        given_modal_fault,
    );
    reg.then_template(
        "standalone backplot reports a modal diagnostic for {fault:GcodeModalFault} on line {line:usize}",
        then_modal_fault_reported,
    );

    reg.given_param(
        "an external G-code program exercising extended {program:GcodeHeaderAndPlaneProgram} syntax",
        given_header_and_plane_program,
    );
    reg.then_param(
        "standalone backplot confirms extended {program:GcodeHeaderAndPlaneProgram} syntax behavior",
        then_header_and_plane_program_verified,
    );

    reg.given_template(
        "an external G-code file containing the {fault:GcodeExtendedFault} extended fault on line {line:usize}",
        given_extended_gcode_fault,
    );
    reg.then_template(
        "standalone backplot reports a {severity:ValidationSeverityKind} extended diagnostic for {fault:GcodeExtendedFault} on line {line:usize}",
        then_extended_gcode_fault_reported,
    );
}

fn queue_backplot_program(world: &mut BddWorld, label: &str, gcode: String) {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    world.simulation.backplot.loader_only = true;
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: label.to_string(),
            gcode_text: gcode,
            expected_units: None,
            expected_rotary_axis: None,
        });
}

// ── Multi-turn helical P-word arc ────────────────────────────────────────────────────────────────

fn given_multiturn_helical_gcode(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let r = args.var_num("radius")?;
    let turns = args.var_int("turns")?;
    let start_x = 30.0 + r;
    let gcode = format!(
        "\
( Stock: X=90.0 Y=90.0 Z=20.0 mm )
(T1 D=6.0 CR=0. - ZMIN=-6.0 - flat end mill)
G90 G21 G17 G91.1 G54
T1 M6
S12000 M3
G0 X{start_x:.3} Y45.0 Z10.0
G1 Z0.0 F300
G2 X{start_x:.3} Y45.0 Z-6.0 I-{r:.3} J0.0 P{turns} F600
G0 Z15.0
M5
M30
"
    );
    queue_backplot_program(world, "multiturn_helical_arc", gcode);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies standalone backplot parsed with zero parse diagnostics and positive segments.
    pub fn verify_zero_parse_diagnostics(obs: &BackplotRunObservation) =>
        obs.parse_diagnostics.is_empty() && obs.total_segments > 0,
        "expected zero parse diagnostics with > 0 segments, got {} diagnostics and {} segments: {:?}",
        obs.parse_diagnostics.len(),
        obs.total_segments,
        obs.parse_diagnostics;

    /// Verifies standalone backplot total cutting travel exceeds `min_mm`.
    pub fn verify_cutting_travel_exceeds(obs: &BackplotRunObservation, min_mm: f64) =>
        obs.cutting_distance_mm.is_finite() && obs.cutting_distance_mm > min_mm,
        "expected cutting travel > {min_mm:.2} mm, got {:.2} mm",
        obs.cutting_distance_mm;
}

fn then_cutting_travel_exceeds(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min_mm = args.var_num("min_mm")?;
    let obs = require_state!(world.simulation.backplot.single_observation.clone());
    world.record_observation(
        "cutting_distance_mm",
        format!("{:.3}", obs.cutting_distance_mm),
    );
    verify_cutting_travel_exceeds(&obs, min_mm)
}

// ── Arc diagnostic faults ────────────────────────────────────────────────────────────────────────

fn given_arc_diagnostic_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeArcDiagnosticFault = args.param("fault")?;
    let _line = args.usize("line")?;
    // Lines 1..=5 establish preamble + start position; line 6 contains the fault!
    let (start_x, start_y, line6) = match fault {
        GcodeArcDiagnosticFault::ConflictingRAndIjk => {
            (10.0, 0.0, "G2 X20.0 Y0.0 R10.0 I5.0 J0.0 F600")
        }
        GcodeArcDiagnosticFault::MissingRAndIjk => (10.0, 0.0, "G2 X20.0 Y0.0 F600"),
        GcodeArcDiagnosticFault::ZeroArcRadius => (10.0, 0.0, "G2 X10.0 Y0.0 I0.0 J0.0 F600"),
        GcodeArcDiagnosticFault::RadiusMismatchError => (10.0, 0.0, "G2 X20.0 Y0.0 I2.0 J0.0 F600"),
        GcodeArcDiagnosticFault::RadiusMismatchWarning => {
            (10.0, 0.0, "G3 X0.0 Y10.01 I-10.0 J0.0 F600")
        }
        GcodeArcDiagnosticFault::HugeRWraparoundWarning => {
            (5000.0, 0.0, "G3 X5000.0 Y0.002 I-5000.0 J0.0 F600")
        }
        GcodeArcDiagnosticFault::ImplicitFullCircleWarn => {
            (10.0, 0.0, "G2 X10.0 Y0.0 I-5.0 J0.0 F600")
        }
        GcodeArcDiagnosticFault::InvalidPTurns => (10.0, 0.0, "G2 X10.0 Y0.0 I-5.0 J0.0 P0.5 F600"),
    };
    let gcode = format!(
        "G90 G21 G17 G91.1 G54\n\
         T1 M6\n\
         S12000 M3\n\
         G0 X{start_x:.3} Y{start_y:.3} Z5.0\n\
         G1 Z-1.0 F300\n\
         {line6}\n\
         G0 Z15.0\n\
         M5\n\
         M30\n"
    );
    queue_backplot_program(world, &format!("arc_fault_{}", fault.as_str()), gcode);
    Ok(())
}

/// Verifies a `MalformedArc` parse diagnostic with exact severity, line number, and keyword match.
pub fn verify_arc_diagnostic_fault(
    obs: &BackplotRunObservation,
    fault: GcodeArcDiagnosticFault,
    severity: ValidationSeverityKind,
    line: usize,
) -> Result<(), StepError> {
    let want_sev = match severity {
        ValidationSeverityKind::Error => ParseSeverity::Error,
        ValidationSeverityKind::Warning => ParseSeverity::Warning,
    };
    let expected_kw = match fault {
        GcodeArcDiagnosticFault::ConflictingRAndIjk => "both r",
        GcodeArcDiagnosticFault::MissingRAndIjk => "missing both r",
        GcodeArcDiagnosticFault::ZeroArcRadius => "zero-radius",
        GcodeArcDiagnosticFault::RadiusMismatchError => "radius mismatch exceeds",
        GcodeArcDiagnosticFault::RadiusMismatchWarning => "arc-radius-mismatch",
        GcodeArcDiagnosticFault::HugeRWraparoundWarning => "arc-wraparound-risk",
        GcodeArcDiagnosticFault::ImplicitFullCircleWarn => "implicit-full-circle-arc",
        GcodeArcDiagnosticFault::InvalidPTurns => "p turn count",
    };
    let found = obs.parse_diagnostics.iter().any(|d| {
        d.line == line
            && d.kind == ParseDiagnosticKind::MalformedArc
            && d.severity == want_sev
            && d.message.to_ascii_lowercase().contains(expected_kw)
    });
    ensure_step!(
        found,
        "expected {want_sev:?} MalformedArc diagnostic matching '{expected_kw}' on line {line}, got {:?}",
        obs.parse_diagnostics
    );
    Ok(())
}

fn then_arc_diagnostic_reported(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeArcDiagnosticFault = args.param("fault")?;
    let severity: ValidationSeverityKind = args.param("severity")?;
    let line = args.usize("line")?;
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_arc_diagnostic_fault(obs, fault, severity, line)
}

// ── Positive extended programs (canned cycles, lexer, headers, modal codes) ──────────────────────

fn given_extended_gcode_program(
    world: &mut BddWorld,
    kind: GcodeExtendedProgramKind,
) -> Result<(), StepError> {
    let gcode = match kind {
        GcodeExtendedProgramKind::ExtendedCannedCycles => "\
( Stock: X=90.0 Y=60.0 Z=20.0 mm )
(T1 D=5.0 CR=0. - ZMIN=-6.0 - twist drill)
G90 G21 G17 G54
T1 M6
S6000 M3
G0 X15.0 Y20.0 Z12.0
G98 G81 Z-5.0 R2.0 L0 F250
X20.0 Y20.0
G99 G82 X35.0 Y20.0 Z-3.0 R2.0 P0.5 F250
G91 G98 G81 X10.0 Y0.0 Z-6.0 R-10.0 L3 F250
G90 G80
G0 Z15.0
M5
M30
"
        .to_string(),
        GcodeExtendedProgramKind::TapeAndNestedComments => "\
%
O1234 (Program header (nested comment) end)
N10 G90 G21 G17 G54 ; semicolon comment
N20 T1 M6
N30 S12000 M3
N40 G61.1
N50 G64 P0.05
N60 G0X10.0Y10.0Z10.0
N70 G01Z-2.0F300
N80 G01X30.5Y20.25F700
N90 G0Z15.0
N100 M0
N110 M1
N120 M5
N130 M2
%
"
        .to_string(),
        GcodeExtendedProgramKind::StandaloneToolSpecHeader => "\
( Stock: X=80.0 Y=60.0 Z=20.0 mm )
( T1 Spec: TaperedBall Tip=1mm Taper=5deg LOC=15mm Shank=3.175mm )
( T2: 6mm V-Bit [Angle: 60deg Tip: 0.2mm LOC: 10mm Shank: 6mm Stickout: 25mm] )
( T3: 4mm 118deg Twist Drill [Stickout: 20mm] )
( T4: 10mm 45deg Dovetail [NeckDia: 5mm NeckLen: 8mm] )
( T5: 6mm 60deg Thread Mill [Pitch: 1mm Teeth: 3] )
G90 G21 G17 G54
T1 M6
S16000 M3
G0 X15.0 Y15.0 Z10.0
G1 Z-2.0 F300
G1 X40.0 Y15.0 F800
G0 Z15.0
T2 M6
S14000 M3
G0 X20.0 Y35.0 Z10.0
G1 Z-1.0 F300
G1 X45.0 Y35.0 F600
G0 Z15.0
M5
M30
"
        .to_string(),
        GcodeExtendedProgramKind::FusionStockAndTaper => "\
(STOCK/BLOCK,4.0,3.0,1.0,2.0,1.5,1.0)
(T1 D=0.25 CR=0.125 TAPER=5deg LOC=0.75 SHANK=0.25 - tapered mill)
(T2 D=0.25 CR=0. TAPER=10deg TIP=0.01 - tapered mill)
G90 G20 G17 G54
T1 M6
S14000 M3
G0 X0.5 Y0.5 Z0.5
G1 Z-0.1 F12
G1 X2.0 Y0.5 F24
G0 Z0.5
T2 M6
S14000 M3
G0 X0.5 Y1.5 Z0.5
G1 Z-0.05 F12
G1 X2.0 Y1.5 F20
G0 Z0.5
M5
M30
"
        .to_string(),
        GcodeExtendedProgramKind::BAxisRotaryHeader => "\
( Stock: Cyl(Y) D=30mm L=60mm )
( Rotary 4th: B-Axis (Y) | Clearance R=25mm )
(T1 D=6.0 CR=0. - ZMIN=12.0 - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0.0 Y10.0 Z25.0 B0.0
G0 B45.0
G1 Z13.0 F300
G1 Y40.0 B90.0 F600
G0 Z25.0
M5
M30
"
        .to_string(),
        GcodeExtendedProgramKind::CAxisRotaryHeader => "\
( Stock: Cyl(Z) D=30mm L=50mm )
( Rotary 4th: C-Axis (Z) | Clearance R=25mm )
(T1 D=6.0 CR=0. - ZMIN=12.0 - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15.0 Y0.0 Z25.0 C0.0
G0 C90.0
G1 Z13.0 F300
G1 X15.0 Y10.0 C180.0 F600
G0 Z25.0
M5
M30
"
        .to_string(),
        GcodeExtendedProgramKind::ExtendedModalCodes => "\
( Stock: X=80.0 Y=60.0 Z=20.0 mm )
(T1 D=6.0 CR=0. - ZMIN=-2.0 - flat end mill)
G90 G21 G17 G55
T1 M6
S10000 M4
M7
G0 X10.0 Y10.0 Z10.0
G4 P0.5
M8
S14000
G1 Z-2.0 F300
G1 X30.0 Y10.0 F700
G53 G0 Z0.0
G56
G57
G58
G59
G59.1
G59.2
G59.3
G43 H1
G49
G30
M9
M5
M30
"
        .to_string(),
    };
    queue_backplot_program(world, &format!("ext_{}", kind.as_str()), gcode);
    Ok(())
}

/// Verifies geometry, unit, header, and diagnostic invariants for each extended G-code program.
pub fn verify_extended_gcode_program(
    obs: &BackplotRunObservation,
    kind: GcodeExtendedProgramKind,
) -> Result<(), StepError> {
    match kind {
        GcodeExtendedProgramKind::ExtendedCannedCycles => {
            // L0 preload produces 0 holes; X20 Y20 + G82 + G91 L3 = 5 holes -> >= 15 segments.
            ensure_step!(
                obs.total_segments >= 15 && obs.cutting_distance_mm > 15.0,
                "extended canned cycles expected >= 15 segments and > 15 mm cut travel, got {} segs / {:.2} mm",
                obs.total_segments,
                obs.cutting_distance_mm
            );
        }
        GcodeExtendedProgramKind::TapeAndNestedComments => {
            ensure_step!(
                obs.total_segments >= 3 && obs.cutting_distance_mm > 20.0,
                "tape-and-nested-comments expected >= 3 segments and > 20 mm cut travel, got {} segs / {:.2} mm",
                obs.total_segments,
                obs.cutting_distance_mm
            );
        }
        GcodeExtendedProgramKind::StandaloneToolSpecHeader => {
            ensure_step!(
                obs.section_count == 2
                    && obs.resolved_tool_details.contains_key(&1)
                    && obs.resolved_tool_details.contains_key(&2),
                "standalone tool spec header expected 2 sections and T1/T2 details, got sections={} tools={:?}",
                obs.section_count,
                obs.resolved_tool_details.keys().collect::<Vec<_>>()
            );
            let t1 = &obs.resolved_tool_details[&1];
            ensure_step!(
                t1.taper_angle_deg.is_some_and(|a| (a - 5.0).abs() < 0.1),
                "expected T1 tapered ball taper_angle_deg ~5.0, got {t1:?}"
            );
            let t2 = &obs.resolved_tool_details[&2];
            ensure_step!(
                t2.included_angle_deg
                    .is_some_and(|a| (a - 60.0).abs() < 0.5),
                "expected T2 V-bit included_angle_deg ~60.0, got {t2:?}"
            );
        }
        GcodeExtendedProgramKind::FusionStockAndTaper => {
            ensure_step!(
                obs.initial_units == UnitsFallback::Inches
                    && obs.stock_source == BackplotStockSource::HeaderComment,
                "expected inch Fusion header stock, got units={:?} source={:?}",
                obs.initial_units,
                obs.stock_source
            );
            // 4.0 x 3.0 x 1.0 inches -> 101.6 x 76.2 x 25.4 mm
            ensure_approx_eq!(obs.stock_size_mm[0], 101.6, 0.2, "Fusion STOCK/BLOCK X");
            ensure_approx_eq!(obs.stock_size_mm[1], 76.2, 0.2, "Fusion STOCK/BLOCK Y");
            ensure_approx_eq!(obs.stock_size_mm[2], 25.4, 0.2, "Fusion STOCK/BLOCK Z");
            let t1 = require_step!(obs.resolved_tool_details.get(&1), "missing Fusion T1");
            ensure_step!(
                t1.taper_angle_deg.is_some_and(|a| (a - 5.0).abs() < 0.2),
                "expected Fusion T1 taper angle ~5 deg, got {t1:?}"
            );
            let t2 = require_step!(obs.resolved_tool_details.get(&2), "missing Fusion T2");
            ensure_step!(
                t2.kind.to_ascii_lowercase().contains("chamfer") || t2.included_angle_deg.is_some(),
                "expected Fusion flat-tip tapered T2 to resolve as chamfer mill, got {t2:?}"
            );
        }
        GcodeExtendedProgramKind::BAxisRotaryHeader => {
            ensure_step!(
                obs.detected_rotary_axis == Some('B') && obs.stock_rotary_axis == Some('B'),
                "expected B-axis rotary detection, got detected={:?} stock={:?}",
                obs.detected_rotary_axis,
                obs.stock_rotary_axis
            );
        }
        GcodeExtendedProgramKind::CAxisRotaryHeader => {
            ensure_step!(
                obs.detected_rotary_axis == Some('C') && obs.stock_rotary_axis == Some('C'),
                "expected C-axis rotary detection, got detected={:?} stock={:?}",
                obs.detected_rotary_axis,
                obs.stock_rotary_axis
            );
        }
        GcodeExtendedProgramKind::ExtendedModalCodes => {
            let has_wcs_switch = obs
                .parse_diagnostics
                .iter()
                .any(|d| d.kind == ParseDiagnosticKind::WcsSwitch);
            let has_retract = obs
                .parse_diagnostics
                .iter()
                .filter(|d| d.kind == ParseDiagnosticKind::MachineRetract)
                .count()
                >= 2;
            let has_g43 = obs
                .parse_diagnostics
                .iter()
                .any(|d| d.kind == ParseDiagnosticKind::ToolLengthOffset);
            ensure_step!(
                has_wcs_switch && has_retract && has_g43 && obs.total_segments >= 3,
                "expected WcsSwitch + >=2 MachineRetract (G53/G30) + G43 ToolLengthOffset, got {:?}",
                obs.parse_diagnostics
            );
        }
    }
    Ok(())
}

fn then_extended_gcode_program_verified(
    world: &mut BddWorld,
    kind: GcodeExtendedProgramKind,
) -> Result<(), StepError> {
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_extended_gcode_program(obs, kind)
}

// ── Canned cycle faults ──────────────────────────────────────────────────────────────────────────

fn given_canned_cycle_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeCannedCycleFault = args.param("fault")?;
    let _line = args.usize("line")?;
    let body = match fault {
        GcodeCannedCycleFault::MissingZDepth => "G81 X20.0 Y20.0 R2.0 F250",
        GcodeCannedCycleFault::MissingRPlane => "G81 X20.0 Y20.0 Z-5.0 F250",
        GcodeCannedCycleFault::InvalidLRepeat => "G81 X20.0 Y20.0 Z-5.0 R2.0 L-1 F250",
        GcodeCannedCycleFault::ExcessiveLRepeat => "G81 X20.0 Y20.0 Z-5.0 R2.0 L2500 F250",
        GcodeCannedCycleFault::ExcessivePeckCount => "G83 X20.0 Y20.0 Z-100.0 R2.0 Q0.01 F250",
        GcodeCannedCycleFault::NegativeG82Dwell => "G82 X20.0 Y20.0 Z-3.0 R2.0 P-1.0 F250",
        GcodeCannedCycleFault::CannedCycleInG93 => "G93\nG81 X20.0 Y20.0 Z-5.0 R2.0 F250",
        GcodeCannedCycleFault::CannedCycleZeroFeed => "G81 X20.0 Y20.0 Z-5.0 R2.0",
    };
    let gcode = format!(
        "G90 G21 G17 G54\n\
         T1 M6\n\
         S6000 M3\n\
         G0 X20.0 Y20.0 Z10.0\n\
         {body}\n\
         G80\n\
         M5\n\
         M30\n"
    );
    queue_backplot_program(world, &format!("canned_fault_{}", fault.as_str()), gcode);
    Ok(())
}

/// Verifies a canned-cycle error diagnostic on the expected line.
pub fn verify_canned_cycle_fault(
    obs: &BackplotRunObservation,
    fault: GcodeCannedCycleFault,
    line: usize,
) -> Result<(), StepError> {
    let want_kind = match fault {
        GcodeCannedCycleFault::CannedCycleInG93 | GcodeCannedCycleFault::CannedCycleZeroFeed => {
            ParseDiagnosticKind::InvalidFeedrate
        }
        _ => ParseDiagnosticKind::InvalidCannedCycle,
    };
    let found = obs
        .parse_diagnostics
        .iter()
        .any(|d| d.line == line && d.kind == want_kind && d.severity == ParseSeverity::Error);
    ensure_step!(
        found,
        "expected Error {want_kind:?} for {fault:?} on line {line}, got {:?}",
        obs.parse_diagnostics
    );
    Ok(())
}

fn then_canned_cycle_fault_reported(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault: GcodeCannedCycleFault = args.param("fault")?;
    let line = args.usize("line")?;
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_canned_cycle_fault(obs, fault, line)
}

// ── Lexer faults ─────────────────────────────────────────────────────────────────────────────────

fn given_lexer_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeLexerFault = args.param("fault")?;
    let _line = args.usize("line")?;
    let line4 = match fault {
        GcodeLexerFault::MacroVariable => "#100 = 5.0",
        GcodeLexerFault::BracketExpression => "G1 X[10+5] F400",
        GcodeLexerFault::NamedOsub => "O<pocket> call",
        GcodeLexerFault::NumericOsub => "O100 sub",
        GcodeLexerFault::UnexpectedChar => "G1 X10 @ Y10 F400",
        GcodeLexerFault::MissingWordValue => "G1 X Y10 F400",
        GcodeLexerFault::TrailingSignNoDigits => "G1 X- F400",
        GcodeLexerFault::SignedNonFinite => "G1 X-inf F400",
    };
    let gcode = format!(
        "G90 G21 G17 G54\n\
         T1 M6\n\
         S12000 M3\n\
         {line4}\n\
         G0 X10.0 Y10.0 Z10.0\n\
         M5\n\
         M30\n"
    );
    queue_backplot_program(world, &format!("lexer_fault_{}", fault.as_str()), gcode);
    Ok(())
}

/// Verifies a lexer error diagnostic on the expected line.
pub fn verify_lexer_fault(
    obs: &BackplotRunObservation,
    fault: GcodeLexerFault,
    line: usize,
) -> Result<(), StepError> {
    let want_kind = match fault {
        GcodeLexerFault::MacroVariable
        | GcodeLexerFault::BracketExpression
        | GcodeLexerFault::NamedOsub
        | GcodeLexerFault::NumericOsub => ParseDiagnosticKind::UnsupportedCode,
        GcodeLexerFault::UnexpectedChar
        | GcodeLexerFault::MissingWordValue
        | GcodeLexerFault::TrailingSignNoDigits => ParseDiagnosticKind::SyntaxError,
        GcodeLexerFault::SignedNonFinite => ParseDiagnosticKind::NonFiniteNumber,
    };
    let found = obs
        .parse_diagnostics
        .iter()
        .any(|d| d.line == line && d.kind == want_kind && d.severity == ParseSeverity::Error);
    ensure_step!(
        found,
        "expected Error {want_kind:?} for {fault:?} on line {line}, got {:?}",
        obs.parse_diagnostics
    );
    Ok(())
}

fn then_lexer_fault_reported(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeLexerFault = args.param("fault")?;
    let line = args.usize("line")?;
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_lexer_fault(obs, fault, line)
}

// ── Modal feedrate & unknown code faults ─────────────────────────────────────────────────────────

fn given_modal_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeModalFault = args.param("fault")?;
    let _line = args.usize("line")?;
    let gcode = match fault {
        GcodeModalFault::G93MissingF => {
            "G90 G21 G17 G54\nT1 M6\nS12000 M3\nG0 X0.0 Y0.0 Z5.0\nG93\nG1 X20.0 Y0.0\nG94\nM5\nM30\n"
        }
        GcodeModalFault::G93ZeroF => {
            "G90 G21 G17 G54\nT1 M6\nS12000 M3\nG0 X0.0 Y0.0 Z5.0\nG93\nG1 X20.0 Y0.0 F0\nG94\nM5\nM30\n"
        }
        GcodeModalFault::NegativeFeedrate => {
            "G90 G21 G17 G54\nT1 M6\nS12000 M3\nG0 X0.0 Y0.0 Z5.0\nG1 X20.0 F-100\nM5\nM30\n"
        }
        GcodeModalFault::StrayCloseParen => {
            "G90 G21 G17 G54\nT1 M6\nS12000 M3\nG0 X10.0 ) Y10.0 Z5.0\nM5\nM30\n"
        }
        GcodeModalFault::UnknownMCode => {
            "G90 G21 G17 G54\nT1 M6\nS12000 M3\nM250\nG0 X10.0 Y10.0 Z5.0\nM5\nM30\n"
        }
        GcodeModalFault::UnknownWordChar => {
            "G90 G21 G17 G54\nT1 M6\nS12000 M3\nG0 X10.0 Y10.0 Z5.0 E1.5\nM5\nM30\n"
        }
    }
    .to_string();
    queue_backplot_program(world, &format!("modal_fault_{}", fault.as_str()), gcode);
    Ok(())
}

/// Verifies a modal feedrate, comment, or unknown-code diagnostic on the expected line.
pub fn verify_modal_fault(
    obs: &BackplotRunObservation,
    fault: GcodeModalFault,
    line: usize,
) -> Result<(), StepError> {
    let (want_kind, want_sev) = match fault {
        GcodeModalFault::G93MissingF
        | GcodeModalFault::G93ZeroF
        | GcodeModalFault::NegativeFeedrate => {
            (ParseDiagnosticKind::InvalidFeedrate, ParseSeverity::Error)
        }
        GcodeModalFault::StrayCloseParen => {
            (ParseDiagnosticKind::SyntaxError, ParseSeverity::Warning)
        }
        GcodeModalFault::UnknownMCode | GcodeModalFault::UnknownWordChar => {
            (ParseDiagnosticKind::UnknownCode, ParseSeverity::Warning)
        }
    };
    let found = obs
        .parse_diagnostics
        .iter()
        .any(|d| d.line == line && d.kind == want_kind && d.severity == want_sev);
    ensure_step!(
        found,
        "expected {want_sev:?} {want_kind:?} for {fault:?} on line {line}, got {:?}",
        obs.parse_diagnostics
    );
    Ok(())
}

fn then_modal_fault_reported(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeModalFault = args.param("fault")?;
    let line = args.usize("line")?;
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_modal_fault(obs, fault, line)
}

// ── Extended headers, XZ/YZ planes, canned-cycle cancels, & block-delete syntax ──────────────────

fn given_header_and_plane_program(
    world: &mut BddWorld,
    program: GcodeHeaderAndPlaneProgram,
) -> Result<(), StepError> {
    let gcode = match program {
        GcodeHeaderAndPlaneProgram::ChipcutterFullHeader => {
            "\
( Generated by ChipCutter v0.62 )
(   )
( WCS Zero:   )
( WCS Zero: Stock Top Center )
( WCS Zero: Duplicate Ignored )
( Stock: Cyl(Q) D=30.0 L=80.0 mm )
( Stock: Cyl(X) D=bad L=bad mm )
( Stock: Cyl(X) D=0.0 L=0.0 mm )
( Stock: X=bad Y=bad Z=bad mm )
( Stock: X=0.0 Y=0.0 Z=0.0 mm )
( STOCK/BLOCK, bad )
( Rotary 4th: Q-Axis (X) )
( Safe Z: invalid )
( Tbad D=6.0 )
( T9 D=0.0 CR=-1.0 FLUTE=0.0 SHANK=0.0 ANGLE=bad TAPER=bad )
( T9 D=bad CR=bad FLUTE=bad SHANK=bad )
( T3 D=6.0 CR=1.0 - custom profile )
( T4 D=6.0 CR=0.0 ANGLE=90deg - chamfer tool )
( Stock: Cyl(X) D=30.0 L=80.0 mm )
( Rotary 4th: A-Axis (X) | Clearance R=25mm )
( Safe Z: Clearance=15.0 mm Retract=5.0 mm )
( T1: 6mm Flat Endmill [Stickout: 25mm] )
( T1 Spec: FlatEndMill D=6mm LOC=18mm Shank=6mm )
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X-15.0 Y0.0 Z25.0 A0.0
G1 Z13.0 F300
G1 X15.0 A90.0 F600
( T1: mid-program tool comment )
G0 Z25.0 A180.0
M5
M30
"
        }
        GcodeHeaderAndPlaneProgram::ChipcutterInchBoxHeader => {
            "\
( Stock: X=4.0 Y=3.0 Z=1.0 in )
( T1 Spec: BallEndMill D=0.25in CR=0.125in LOC=0.75in Shank=0.25in )
G90 G20 G17 G54
G54
T1 M6
S10000
M3
S12000
G64 P0.05
G4 P0
G0 X0.0 Y0.0 Z0.5
G1 Z-0.1 F10
G1 X1.0 F25
T1 M6
G21 G55
G1 X30.0 F500
G54
G53 G0 Z-5.0
G0 Z15.0
M5
M30
"
        }
        GcodeHeaderAndPlaneProgram::XzAndYzPlaneArcs => {
            "\
( Stock: X=80.0 Y=80.0 Z=20.0 mm )
G90 G21 G17 G91.1 G54
T1 M6
S10000 M3
G0 X10.0 Y10.0 Z10.0
G1 Z-2.0 F300
G18
G2 X30.0 Z-2.0 I10.0 K0.0 F600
G19
G3 Y30.0 Z-2.0 J10.0 K0.0 F600
G17
G2 X30.0 Y10.0 I0.0 J-10.0 F600
G0 Z12.0
M5
M30
"
        }
        GcodeHeaderAndPlaneProgram::CannedCycleMotionCancel => {
            "\
( Stock: X=80.0 Y=80.0 Z=20.0 mm )
G90 G21 G17 G54
T1 M6
S8000 M3
G80
G0 X10.0 Y10.0 Z10.0
G81 X10.0 Y10.0 Z-4.0 R2.0 F250
G0 X20.0 Y10.0 Z5.0
G81 X20.0 Y10.0 Z-4.0 R2.0 F250
G1 X30.0 Y10.0 Z-2.0 F500
G81 X30.0 Y10.0 Z-4.0 R2.0 F250
G2 X40.0 Y10.0 I5.0 J0.0 F500
G81 X40.0 Y10.0 Z-4.0 R2.0 F250
G3 X50.0 Y10.0 I5.0 J0.0 F500
G0 Z12.0
M5
M30
"
        }
        GcodeHeaderAndPlaneProgram::BlockDeleteAndLineNumbers => {
            "\
( Stock: X=80.0 Y=80.0 Z=20.0 mm )
   
;
N10 G90 G21 G17 G54 ; semicolon comment
N20 T1 M6   
N30 S10000 M3
/ G0 X120.0 Y120.0 Z50.0
N40 G0 X+5.0 Y.5 Z10.0   
N50 G1 Z-2.0 F300
N60 G1 X+25.5 Y10.5 F600
N70 G0 Z12.0
N80 T2 M6
N90 M5
N100 M30
"
        }
    }
    .to_string();
    queue_backplot_program(world, &format!("ext_hdr_plane_{}", program.as_str()), gcode);
    Ok(())
}

/// Verifies extended header, XZ/YZ plane arcs, canned-cycle motion cancel, or block-delete program.
pub fn verify_header_and_plane_program(
    obs: &BackplotRunObservation,
    program: GcodeHeaderAndPlaneProgram,
) -> Result<(), StepError> {
    match program {
        GcodeHeaderAndPlaneProgram::ChipcutterFullHeader => {
            ensure_step!(
                obs.parse_diagnostics.is_empty()
                    && obs.stock_source == BackplotStockSource::HeaderComment
                    && obs.detected_rotary_axis == Some('A')
                    && obs.resolved_tool_details.contains_key(&1),
                "expected clean full ChipCutter header with A-axis & T1, got diags={:?} src={:?} rot={:?}",
                obs.parse_diagnostics,
                obs.stock_source,
                obs.detected_rotary_axis
            );
        }
        GcodeHeaderAndPlaneProgram::ChipcutterInchBoxHeader => {
            ensure_step!(
                obs.initial_units == UnitsFallback::Inches
                    && obs.stock_source == BackplotStockSource::HeaderComment
                    && obs.total_segments >= 3,
                "expected inch box header with >=3 segs, got units={:?} src={:?} segs={}",
                obs.initial_units,
                obs.stock_source,
                obs.total_segments
            );
            ensure_approx_eq!(obs.stock_size_mm[0], 101.6, 0.2, "ChipCutter inch box X");
        }
        GcodeHeaderAndPlaneProgram::XzAndYzPlaneArcs => {
            ensure_step!(
                obs.parse_diagnostics.is_empty()
                    && obs.total_segments >= 5
                    && obs.cutting_distance_mm > 60.0,
                "expected clean G18/G19/G17 arcs with >60 mm cut travel, got diags={:?} segs={} dist={:.2}",
                obs.parse_diagnostics,
                obs.total_segments,
                obs.cutting_distance_mm
            );
        }
        GcodeHeaderAndPlaneProgram::CannedCycleMotionCancel => {
            ensure_step!(
                obs.parse_diagnostics.is_empty() && obs.total_segments >= 12,
                "expected clean canned-cycle G0/G1/G2/G3 implicit cancels with >=12 segs, got diags={:?} segs={}",
                obs.parse_diagnostics,
                obs.total_segments
            );
        }
        GcodeHeaderAndPlaneProgram::BlockDeleteAndLineNumbers => {
            let has_block_delete = obs
                .parse_diagnostics
                .iter()
                .any(|d| d.kind == ParseDiagnosticKind::BlockDelete);
            ensure_step!(
                has_block_delete && obs.total_segments >= 3 && obs.cutting_distance_mm > 20.0,
                "expected BlockDelete warning with >=3 segs & >20 mm travel, got diags={:?} segs={} dist={:.2}",
                obs.parse_diagnostics,
                obs.total_segments,
                obs.cutting_distance_mm
            );
        }
    }
    Ok(())
}

fn then_header_and_plane_program_verified(
    world: &mut BddWorld,
    program: GcodeHeaderAndPlaneProgram,
) -> Result<(), StepError> {
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_header_and_plane_program(obs, program)
}

// ── Extended arc clamp, P-word, and G/M code faults ──────────────────────────────────────────────

fn given_extended_gcode_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: GcodeExtendedFault = args.param("fault")?;
    let _line = args.usize("line")?;
    let gcode = match fault {
        GcodeExtendedFault::ZeroRRadius => {
            "G90 G21 G17 G54\nT1 M6\nS10000 M3\nG0 X0.0 Y0.0 Z5.0\nG1 Z-1.0 F300\nG2 X20.0 Y0.0 R0.0 F500\nM5\nM30\n"
        }
        GcodeExtendedFault::ShortRClampWarning => {
            "G90 G21 G17 G54\nT1 M6\nS10000 M3\nG0 X0.0 Y0.0 Z5.0\nG1 Z-1.0 F300\nG2 X20.0 Y0.0 R9.98 F500\nM5\nM30\n"
        }
        GcodeExtendedFault::FractionalPTurns => {
            "G90 G21 G17 G91.1 G54\nT1 M6\nS10000 M3\nG0 X20.0 Y0.0 Z5.0\nG1 Z-1.0 F300\nG2 X20.0 Y0.0 I-10.0 J0.0 P1.5 F500\nM5\nM30\n"
        }
        GcodeExtendedFault::ExcessivePTurns => {
            "G90 G21 G17 G91.1 G54\nT1 M6\nS10000 M3\nG0 X20.0 Y0.0 Z5.0\nG1 Z-1.0 F300\nG2 X20.0 Y0.0 I-10.0 J0.0 P20000 F500\nM5\nM30\n"
        }
        GcodeExtendedFault::InvalidGmDecimal => {
            "G90 G21 G17 G54\nT1 M6\nS10000 M3\nG1.25 X10.0 F500\nM5\nM30\n"
        }
        GcodeExtendedFault::OutOfRangeGmCode => {
            "G90 G21 G17 G54\nT1 M6\nS10000 M3\nG15000 X10.0 F500\nM5\nM30\n"
        }
    }
    .to_string();
    queue_backplot_program(world, &format!("ext_fault_{}", fault.as_str()), gcode);
    Ok(())
}

/// Verifies extended arc clamp, P-word, or G/M normalization diagnostic on the expected line.
pub fn verify_extended_gcode_fault(
    obs: &BackplotRunObservation,
    fault: GcodeExtendedFault,
    severity: ValidationSeverityKind,
    line: usize,
) -> Result<(), StepError> {
    let want_sev = match severity {
        ValidationSeverityKind::Error => ParseSeverity::Error,
        ValidationSeverityKind::Warning => ParseSeverity::Warning,
    };
    let want_kind = match fault {
        GcodeExtendedFault::ZeroRRadius
        | GcodeExtendedFault::ShortRClampWarning
        | GcodeExtendedFault::FractionalPTurns
        | GcodeExtendedFault::ExcessivePTurns => ParseDiagnosticKind::MalformedArc,
        GcodeExtendedFault::InvalidGmDecimal | GcodeExtendedFault::OutOfRangeGmCode => {
            ParseDiagnosticKind::UnknownCode
        }
    };
    let found = obs
        .parse_diagnostics
        .iter()
        .any(|d| d.line == line && d.kind == want_kind && d.severity == want_sev);
    ensure_step!(
        found,
        "expected {want_sev:?} {want_kind:?} for {fault:?} on line {line}, got {:?}",
        obs.parse_diagnostics
    );
    Ok(())
}

fn then_extended_gcode_fault_reported(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault: GcodeExtendedFault = args.param("fault")?;
    let severity: ValidationSeverityKind = args.param("severity")?;
    let line = args.usize("line")?;
    let obs = require_state!(world.simulation.backplot.single_observation.as_ref());
    verify_extended_gcode_fault(obs, fault, severity, line)
}
