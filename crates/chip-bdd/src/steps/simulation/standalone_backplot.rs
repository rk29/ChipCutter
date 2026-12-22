//! 4-Driver BDD step bindings (`InProcess`, `CLI`, `GUI`, `MCP`) for
//! `behavior/simulation/standalone_gcode_backplot.feature` (`p42-m5`, `p44-m1`).

use std::{collections::BTreeMap, time::Duration};

use chip_cad::encode_binary_stl;
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_gui::{app::ChipCutterApp, panels::gcode_preview::show_backplot_gcode_preview_ui};
use chip_math::DVec3;
use chip_project::BackplotToolBinding;
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimResolution, SimSeverity};

#[cfg(test)]
pub use crate::driver::BackplotParseDiagObs;
pub use crate::driver::{BackplotRunObservation, BackplotSimDiagObs};
use crate::{
    driver::DriverBackplotRequest,
    registry::{StepError, StepRegistry},
    steps::params::{BackplotDialectProgram, BackplotHazardKind, BackplotParseRejectKind},
    world::BddWorld,
};

/// Single-action GUI synchronization observation for crash-diagnostic jump or line-pick scenarios.
#[derive(Debug, Clone)]
pub struct BackplotSingleGuiSyncObservation {
    pub expected_line: usize,
    pub active_line: Option<usize>,
    pub cutter_tip_wcs: Option<DVec3>,
    pub expected_tip_wcs: DVec3,
    pub preview_highlighted_line: bool,
    pub project_unmutated: bool,
}

/// Pending external G-code case prepared by `Given` steps.
#[derive(Debug, Clone)]
pub struct PendingBackplotProgram {
    pub label: String,
    pub gcode_text: String,
    pub expected_units: Option<UnitsFallback>,
    pub expected_rotary_axis: Option<char>,
}

/// Scenario state carried on [`crate::steps::simulation::SimulationState`] for standalone G-code backplot.
#[derive(Debug, Default)]
pub struct StandaloneBackplotBddState {
    pub pending_programs: Vec<PendingBackplotProgram>,
    pub tool_overrides: BTreeMap<u32, BackplotToolBinding>,
    pub cli_tool_specs: Vec<String>,
    pub target_stl_bytes: Option<Vec<u8>>,
    pub target_attached: bool,
    pub opened: bool,
    pub expected_rapid_crash_line: Option<usize>,
    pub expected_target_gouge_line: Option<usize>,
    pub expected_flute_reach_lines: Vec<usize>,
    pub expected_holder_collision_lines: Vec<usize>,
    pub expected_unsafe_plunge_lines: Vec<usize>,
    pub expected_unsupported_lines: Vec<usize>,
    pub expected_malformed_arc_lines: Vec<usize>,
    pub expected_extended_faults: Vec<(usize, ParseDiagnosticKind)>,
    pub expected_header_tool_numbers: Vec<u32>,
    pub expected_section_count: usize,
    pub loader_only: bool,
    pub expected_arc_sweep_mm: Option<f64>,
    pub expected_inc_rotary_cut_mm: Option<f64>,
    pub expected_fusion_stock_mm: Option<[f64; 3]>,
    pub expected_fusion_tool_dias_mm: Vec<(u32, f64)>,
    pub expected_cyl_stock_dims_mm: Option<(f64, f64)>,
    pub expected_canned_faults: Vec<(usize, ParseDiagnosticKind)>,
    pub expected_hazardous_codes: Vec<(usize, &'static str)>,
    pub oversized_gcode_file: Option<crate::steps::cad::TempDiskFile>,
    pub oversized_open_err: Option<String>,
    pub single_observation: Option<BackplotRunObservation>,
    pub batch_observations: Vec<(PendingBackplotProgram, BackplotRunObservation)>,
    pub gui_crash_line: Option<usize>,
    pub gui_other_line: Option<usize>,
    pub gui_initial_project_name: Option<String>,
    pub gui_initial_project_dirty: Option<bool>,
    pub gui_single_sync_obs: Option<BackplotSingleGuiSyncObservation>,
}

impl StandaloneBackplotBddState {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.oversized_gcode_file.is_some() {
            return None;
        }
        Some(Self {
            pending_programs: self.pending_programs.clone(),
            tool_overrides: self.tool_overrides.clone(),
            cli_tool_specs: self.cli_tool_specs.clone(),
            target_stl_bytes: self.target_stl_bytes.clone(),
            target_attached: self.target_attached,
            opened: self.opened,
            expected_rapid_crash_line: self.expected_rapid_crash_line,
            expected_target_gouge_line: self.expected_target_gouge_line,
            expected_flute_reach_lines: self.expected_flute_reach_lines.clone(),
            expected_holder_collision_lines: self.expected_holder_collision_lines.clone(),
            expected_unsafe_plunge_lines: self.expected_unsafe_plunge_lines.clone(),
            expected_unsupported_lines: self.expected_unsupported_lines.clone(),
            expected_malformed_arc_lines: self.expected_malformed_arc_lines.clone(),
            expected_extended_faults: self.expected_extended_faults.clone(),
            expected_header_tool_numbers: self.expected_header_tool_numbers.clone(),
            expected_section_count: self.expected_section_count,
            loader_only: self.loader_only,
            expected_arc_sweep_mm: self.expected_arc_sweep_mm,
            expected_inc_rotary_cut_mm: self.expected_inc_rotary_cut_mm,
            expected_fusion_stock_mm: self.expected_fusion_stock_mm,
            expected_fusion_tool_dias_mm: self.expected_fusion_tool_dias_mm.clone(),
            expected_cyl_stock_dims_mm: self.expected_cyl_stock_dims_mm,
            expected_canned_faults: self.expected_canned_faults.clone(),
            expected_hazardous_codes: self.expected_hazardous_codes.clone(),
            oversized_gcode_file: None,
            oversized_open_err: self.oversized_open_err.clone(),
            single_observation: self.single_observation.clone(),
            batch_observations: self.batch_observations.clone(),
            gui_crash_line: self.gui_crash_line,
            gui_other_line: self.gui_other_line,
            gui_initial_project_name: self.gui_initial_project_name.clone(),
            gui_initial_project_dirty: self.gui_initial_project_dirty,
            gui_single_sync_obs: self.gui_single_sync_obs.clone(),
        })
    }
}

/// Registers all standalone external G-code backplot steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "an external G-code file containing a valid multi-pass cutting program",
        given_valid_multipass_gcode,
    );
    reg.given(
        "an external G-code file containing a rapid traverse plunging into uncut stock",
        given_rapid_crash_gcode,
    );
    reg.given(
        "an external G-code file containing a cutting pass that encroaches into a reference 3D part model",
        given_target_gouge_gcode,
    );
    reg.given(
        "the reference 3D part model is attached for standalone verification",
        given_attach_reference_target_model,
    );
    reg.given_param(
        "an external G-code file containing a {hazard:BackplotHazardKind} hazard",
        given_single_hazard_gcode,
    );
    reg.given(
        "configured cutter geometry with finite flute length, stickout, and tool holder dimensions",
        given_finite_flute_stickout_cutter,
    );
    reg.given_param(
        "a valid {dialect:BackplotDialectProgram} external G-code program",
        given_single_dialect_gcode_program,
    );
    reg.given_param(
        "an external G-code file containing a {fault:BackplotParseRejectKind} fault",
        given_single_parse_reject_gcode,
    );
    reg.given(
        "standalone backplot mode has loaded an external G-code file with verification diagnostics",
        given_gui_backplot_loaded_with_diagnostics,
    );

    // When
    reg.when(
        "I open the external G-code file in standalone backplot mode",
        when_open_external_gcode_in_backplot_mode,
    );
    reg.when(
        "I run standalone volumetric stock simulation against auto-sized raw stock",
        when_run_standalone_volumetric_sim,
    );
    reg.when(
        "I select a crash diagnostic in standalone backplot mode",
        when_select_crash_diagnostic_in_gui_backplot,
    );
    reg.when(
        "I pick another G-code line in standalone backplot mode",
        when_pick_gcode_line_in_gui_backplot,
    );

    // Then
    reg.then(
        "standalone stock simulation removes material along the programmed cutting passes",
        then_removes_material_along_passes,
    );
    reg.then(
        "standalone G-code verification reports zero critical crashes or collisions",
        then_reports_zero_critical_crashes,
    );
    reg.then(
        "standalone G-code verification reports a critical rapid-crash diagnostic",
        then_reports_critical_rapid_crash,
    );
    reg.then(
        "the rapid-crash diagnostic reports the exact offending G-code line number",
        then_rapid_crash_has_exact_line,
    );
    reg.then(
        "standalone G-code verification reports a critical target-part-gouge diagnostic",
        then_reports_critical_target_gouge,
    );
    reg.then(
        "the target-part-gouge diagnostic reports the exact offending G-code line number",
        then_target_gouge_has_exact_line,
    );
    reg.then_param(
        "standalone G-code verification reports a {hazard:BackplotHazardKind} diagnostic on its exact offending G-code line",
        then_single_hazard_reported_on_exact_line,
    );
    reg.then_param(
        "the {dialect:BackplotDialectProgram} program resolves its expected unit and axis system with positive material removal",
        then_single_dialect_program_verified,
    );
    reg.then_param(
        "the G-code loader reports an error diagnostic for every {fault:BackplotParseRejectKind} line",
        then_single_parse_reject_fault_reported,
    );
    reg.then(
        "the 3D viewport simulation cutter position synchronizes to the selected diagnostic move",
        then_gui_cutter_synchronizes_to_single_move,
    );
    reg.then(
        "the active G-code line is highlighted to match the selected crash diagnostic",
        then_gui_active_line_highlighted_single,
    );
    reg.then(
        "the 3D viewport simulation cutter position synchronizes to the picked G-code line move",
        then_gui_cutter_synchronizes_to_single_move,
    );
    reg.then(
        "the active G-code line is highlighted to match the picked G-code line",
        then_gui_active_line_highlighted_single,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Helpers: STL generator & 3-driver backplot runner
// ─────────────────────────────────────────────────────────────────────────────

fn build_box_stl_bytes(min: [f64; 3], max: [f64; 3]) -> Vec<u8> {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(x0, y0, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        [p(x0, y1, z0), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z1), p(x0, y1, z0)],
        [p(x1, y0, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1)],
    ];
    encode_binary_stl("bdd_ref_target", &tris)
}

fn execute_backplot_through_driver(
    world: &mut BddWorld,
    prog: &PendingBackplotProgram,
    tool_overrides: &BTreeMap<u32, BackplotToolBinding>,
    cli_tool_specs: &[String],
    target_stl_bytes: Option<&[u8]>,
) -> Result<BackplotRunObservation, StepError> {
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: &prog.label,
            gcode_text: &prog.gcode_text,
            tool_overrides,
            cli_tool_specs,
            tool_library: None,
            stock: chip_project::BackplotStockSpec::default(),
            machine_id: None,
            target_stl_bytes,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    Ok(obs)
}

// ─────────────────────────────────────────────────────────────────────────────
// Given steps
// ─────────────────────────────────────────────────────────────────────────────

fn given_valid_multipass_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let len_x = world.rng.f64_step("bp_valid_len_x", 28.0, 48.0, 2.0);
    let len_y = world.rng.f64_step("bp_valid_len_y", 16.0, 28.0, 2.0);
    let depth1 = world.rng.f64_step("bp_valid_d1", 1.5, 2.5, 0.5);
    let depth2 = depth1 + world.rng.f64_step("bp_valid_d2_inc", 1.5, 2.5, 0.5);

    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - ZMIN=-{depth2:.2} - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-{depth1:.2} F300
G1 X{len_x:.2} Y0 F800
G1 X{len_x:.2} Y{len_y:.2}
G1 X0 Y{len_y:.2}
G1 X0 Y0
G1 Z-{depth2:.2} F300
G1 X{len_x:.2} Y0 F800
G1 X{len_x:.2} Y{len_y:.2}
G0 Z15
M5
M30
"
    );
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "valid_multipass".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_rapid_crash_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let crash_x = world.rng.f64_step("bp_crash_x", 24.0, 38.0, 2.0);
    let crash_y = world.rng.f64_step("bp_crash_y", 8.0, 18.0, 2.0);
    let crash_z = -world.rng.f64_step("bp_crash_z", 3.5, 6.0, 0.5);

    // Exact 1-based line 8 is the offending G0 rapid plunge into uncut stock.
    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2.0 F300
G1 X18.0 Y0 F800
G0 X{crash_x:.2} Y{crash_y:.2} Z{crash_z:.2}
G0 Z15
M5
M30
"
    );
    world.simulation.backplot.expected_rapid_crash_line = Some(8);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "rapid_crash".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_target_gouge_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let part_w = world.rng.f64_step("bp_target_w", 36.0, 44.0, 2.0);
    let part_h = world.rng.f64_step("bp_target_h", 36.0, 44.0, 2.0);
    // Reference 3D part spans [0..part_w] x [0..part_h] x [-12..-2].
    world.simulation.backplot.target_stl_bytes = Some(build_box_stl_bytes(
        [0.0, 0.0, -12.0],
        [part_w, part_h, -2.0],
    ));

    // Plunge cleanly OUTSIDE the part at X=-10, then line 8 cuts horizontally straight into the part at Z=-6!
    let mid_y = 0.5 * part_h;
    let gouge_end_x = 0.65 * part_w;
    let gcode = format!(
        "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X-10.0 Y{mid_y:.2} Z15
G0 X-10.0 Y{mid_y:.2} Z2
G1 Z-6.0 F300
G1 X{gouge_end_x:.2} Y{mid_y:.2} F600
G0 Z15
M5
M30
"
    );
    world.simulation.backplot.expected_target_gouge_line = Some(8);
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: "target_gouge".to_string(),
            gcode_text: gcode,
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_attach_reference_target_model(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.backplot.target_stl_bytes.is_none() {
        return Err(StepError::MissingState(
            "reference 3D target model bytes not prepared".to_string(),
        ));
    }
    world.simulation.backplot.target_attached = true;
    Ok(())
}

fn given_single_hazard_gcode(
    world: &mut BddWorld,
    hazard: BackplotHazardKind,
) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    // Configured T1 in follow-up step: dia=4, flute=6, stickout=10.
    let (label, gcode) = match hazard {
        BackplotHazardKind::UnsafePlunge => {
            // Line 7: vertical plunge straight into uncut stock to Z=-7.5 (> max_safe_plunge_depth 6.0).
            world.simulation.backplot.expected_unsafe_plunge_lines = vec![7];
            (
                "hazard_unsafe_plunge",
                "\
( Stock:        X=80.000  Y=60.000  Z=25.000 mm )
( WCS Zero:     Stock Top Front-Left )
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15 Y45 Z10
G1 Z-7.5 F200
G0 Z15
M5
M30
",
            )
        }
        BackplotHazardKind::FluteReach => {
            // Lines 7-8: ramped cut to Z=-8.0 (> flute 6mm, < stickout 10mm).
            world.simulation.backplot.expected_flute_reach_lines = vec![7, 8];
            (
                "hazard_flute_reach",
                "\
( Stock:        X=80.000  Y=60.000  Z=25.000 mm )
( WCS Zero:     Stock Top Front-Left )
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15 Y20 Z10
G1 X30 Y20 Z-8.0 F400
G1 X42 Y20 Z-8.0 F600
G0 Z15
M5
M30
",
            )
        }
        BackplotHazardKind::ToolHolderCollision => {
            // Lines 7-8: ramped cut to Z=-14.0 (> stickout 10mm).
            world.simulation.backplot.expected_holder_collision_lines = vec![7, 8];
            (
                "hazard_holder_collision",
                "\
( Stock:        X=80.000  Y=60.000  Z=25.000 mm )
( WCS Zero:     Stock Top Front-Left )
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X15 Y20 Z10
G1 X35 Y20 Z-14.0 F400
G1 X55 Y20 Z-14.0 F600
G0 Z15
M5
M30
",
            )
        }
    };

    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: label.to_string(),
            gcode_text: gcode.to_string(),
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_finite_flute_stickout_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.backplot.tool_overrides.insert(
        1,
        BackplotToolBinding::Spec {
            diameter_mm: 4.0,
            flute_length_mm: Some(6.0),
            stickout_length_mm: Some(10.0),
            shank_diameter_mm: Some(4.0),
            corner_radius_mm: None,
            is_ball: false,
            is_tapered_ball: false,
            is_drill: false,
            is_chamfer: false,
            tip_diameter_mm: None,
            included_angle_deg: None,
            taper_angle_deg: None,
            name: Some("T1 4mm Short-Flute Endmill".to_string()),
        },
    );
    world
        .simulation
        .backplot
        .cli_tool_specs
        .push("T1=flat:4:flute=6:stickout=10:shank=4".to_string());
    Ok(())
}

fn given_single_dialect_gcode_program(
    world: &mut BddWorld,
    dialect: BackplotDialectProgram,
) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    let prog = match dialect {
        BackplotDialectProgram::ImperialInch => PendingBackplotProgram {
            label: "imperial_inch".to_string(),
            gcode_text: "\
(T1 D=0.25 CR=0. - flat end mill)
G90 G20 G17 G54
T1 M6
S10000 M3
G0 X0 Y0 Z0.5
G0 X0 Y0 Z0.1
G1 Z-0.1 F10.0
G1 X1.5 Y0 F30.0
G1 X1.5 Y1.0
G1 X0 Y1.0
G1 X0 Y0
G0 Z0.5
M5
M30
"
            .to_string(),
            expected_units: Some(UnitsFallback::Inches),
            expected_rotary_axis: None,
        },
        BackplotDialectProgram::CircularArcs => PendingBackplotProgram {
            label: "circular_arcs".to_string(),
            gcode_text: "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G91.1 G54
T1 M6
S12000 M3
G0 X10 Y0 Z15
G0 X10 Y0 Z2
G1 Z-2.0 F300
G3 X0 Y10 I-10 J0 F800
G3 X-10 Y0 R10
G2 X0 Y-10 R10
G0 Z15
M5
M30
"
            .to_string(),
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        },
        BackplotDialectProgram::CannedDrilling => PendingBackplotProgram {
            label: "canned_drilling".to_string(),
            gcode_text: "\
(T1 D=5.0 - twist drill)
G90 G21 G17 G54
T1 M6
S6000 M3
G0 X0 Y0 Z15
G98 G83 X10 Y10 Z-8.0 R2.0 Q2.5 F200
X25 Y10
X40 Y10
G80
G0 Z15
M5
M30
"
            .to_string(),
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        },
        BackplotDialectProgram::Rotary4thAxis => PendingBackplotProgram {
            label: "rotary_4axis".to_string(),
            gcode_text: "\
( Stock:        Cyl(X) D=40.000  L=80.000 mm )
( Rotary 4th:   A-Axis (X) | Continuous | Clearance R=25mm )
( Tools Used: )
(   T1: 6mm 6mm Flat Endmill [Stickout: 25mm] )
G90 G94 G17 G21 G54
T1 M6
S12000 M3
G0 X-20 Y0 Z25 A0
G0 X-20 Y0 Z22
G1 Z18 F300
G93
G1 X20 A90 F10.0
G94
G0 Z25
M5
M30
"
            .to_string(),
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: Some('A'),
        },
    };
    world.simulation.backplot.pending_programs.push(prog);
    Ok(())
}

fn given_single_parse_reject_gcode(
    world: &mut BddWorld,
    fault: BackplotParseRejectKind,
) -> Result<(), StepError> {
    world.simulation.backplot = StandaloneBackplotBddState::default();
    world.simulation.backplot.loader_only = true;
    let (label, gcode) = match fault {
        BackplotParseRejectKind::UnsupportedControllerCode => {
            world.simulation.backplot.expected_unsupported_lines = vec![2, 3, 4];
            (
                "unsupported_controller_codes",
                "\
G90 G21 G17 G54
G41 D1
G92 X0 Y0
M98 P1000
S12000 M3
G0 X10 Y0 Z10
M5
M30
",
            )
        }
        BackplotParseRejectKind::MalformedArcGeometry => {
            world.simulation.backplot.expected_malformed_arc_lines = vec![5, 6];
            (
                "malformed_arc_geometry",
                "\
G90 G21 G17 G54
S12000 M3
G0 X10 Y0 Z10
G1 Z-1 F300
G2 X100 Y0 R10
G2 X20 Y0 I5 J0 R5
M5
M30
",
            )
        }
    };
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: label.to_string(),
            gcode_text: gcode.to_string(),
            expected_units: Some(UnitsFallback::Millimeters),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_gui_backplot_loaded_with_diagnostics(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("standalone_backplot_gui_sync")?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let init_name = app.project().project_name.clone();
    let init_dirty = app.is_project_dirty();

    // Line 7: clean cut to X20; Line 8: rapid crash into stock at X32 Y12 Z-4
    let gcode = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2.0 F300
G1 X20.0 Y0 F800
G0 X32.0 Y12.0 Z-4.0
G0 Z15
M5
M30
"
    .to_string();

    app.backplot_mut().engine = SimEngineKind::TriDexel;
    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_gcode_backplot_text("gui_sync_diag.nc".to_string(), None, gcode, &ctx);
    if !app.wait_for_backplot_idle(&ctx, Duration::from_secs(30)) {
        return Err(StepError::Execution(
            "GUI backplot worker timed out during setup".to_string(),
        ));
    }

    world.simulation.backplot = StandaloneBackplotBddState {
        gui_crash_line: Some(8),
        gui_other_line: Some(7),
        gui_initial_project_name: Some(init_name),
        gui_initial_project_dirty: Some(init_dirty),
        ..Default::default()
    };
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// When steps
// ─────────────────────────────────────────────────────────────────────────────

fn when_open_external_gcode_in_backplot_mode(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.backplot.pending_programs.is_empty() {
        return Err(StepError::MissingState(
            "no pending external G-code program to open".to_string(),
        ));
    }
    world.simulation.backplot.opened = true;

    // For loader-only scenarios (which do not have a separate simulation When step), execute
    // through the active driver immediately so parse diagnostics and resolved headers are populated.
    if world.simulation.backplot.loader_only
        || !world
            .simulation
            .backplot
            .expected_unsupported_lines
            .is_empty()
        || !world
            .simulation
            .backplot
            .expected_malformed_arc_lines
            .is_empty()
        || !world
            .simulation
            .backplot
            .expected_extended_faults
            .is_empty()
    {
        let programs = world.simulation.backplot.pending_programs.clone();
        let overrides = world.simulation.backplot.tool_overrides.clone();
        let cli_tools = world.simulation.backplot.cli_tool_specs.clone();
        if programs.len() == 1 {
            let obs =
                execute_backplot_through_driver(world, &programs[0], &overrides, &cli_tools, None)?;
            world.simulation.backplot.single_observation = Some(obs);
        } else {
            let mut results = Vec::with_capacity(programs.len());
            for prog in programs {
                let obs =
                    execute_backplot_through_driver(world, &prog, &overrides, &cli_tools, None)?;
                results.push((prog, obs));
            }
            world.simulation.backplot.batch_observations = results;
        }
    }
    Ok(())
}

fn when_run_standalone_volumetric_sim(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.simulation.backplot.opened {
        return Err(StepError::MissingState(
            "external G-code file must be opened in backplot mode first".to_string(),
        ));
    }
    let prog = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .cloned()
        .ok_or_else(|| StepError::MissingState("missing pending G-code program".to_string()))?;
    let overrides = world.simulation.backplot.tool_overrides.clone();
    let cli_tools = world.simulation.backplot.cli_tool_specs.clone();
    let target_bytes = if world.simulation.backplot.target_attached {
        world.simulation.backplot.target_stl_bytes.clone()
    } else {
        None
    };

    let obs = execute_backplot_through_driver(
        world,
        &prog,
        &overrides,
        &cli_tools,
        target_bytes.as_deref(),
    )?;
    world.simulation.backplot.single_observation = Some(obs);
    Ok(())
}

fn when_select_crash_diagnostic_in_gui_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("select_backplot_crash_diag")?;
    let expected_line = world
        .simulation
        .backplot
        .gui_crash_line
        .ok_or_else(|| StepError::MissingState("missing gui_crash_line".to_string()))?;
    let init_name = world
        .simulation
        .backplot
        .gui_initial_project_name
        .clone()
        .unwrap_or_default();
    let init_dirty = world
        .simulation
        .backplot
        .gui_initial_project_dirty
        .unwrap_or(false);

    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let rep = app
        .backplot()
        .last_report
        .clone()
        .ok_or_else(|| StepError::MissingState("missing backplot report in GUI".to_string()))?;
    let sim = rep
        .sim_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing sim_result in GUI backplot".to_string()))?;
    let crash_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::RapidIntoStock)
        .cloned()
        .ok_or_else(|| StepError::Assertion("expected RapidIntoStock diagnostic".to_string()))?;
    let expected_tip_wcs = sim
        .timeline
        .sample_at_time(crash_diag.timeline_time_sec)
        .map(|s| s.tip_pos_wcs)
        .ok_or_else(|| {
            StepError::Execution("failed to sample crash diagnostic time".to_string())
        })?;

    app.jump_to_backplot_diagnostic(&crash_diag);
    let active_line = app.backplot().active_line;
    let cutter_tip_wcs = app.backplot().active_cutter_tip_wcs();
    let preview_highlighted_line = render_preview_contains_active_line(&ctx, app, expected_line);
    let project_unmutated =
        app.project().project_name == init_name && app.is_project_dirty() == init_dirty;

    world.simulation.backplot.gui_single_sync_obs = Some(BackplotSingleGuiSyncObservation {
        expected_line,
        active_line,
        cutter_tip_wcs,
        expected_tip_wcs,
        preview_highlighted_line,
        project_unmutated,
    });
    Ok(())
}

fn when_pick_gcode_line_in_gui_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("pick_backplot_gcode_line")?;
    let expected_line = world
        .simulation
        .backplot
        .gui_other_line
        .ok_or_else(|| StepError::MissingState("missing gui_other_line".to_string()))?;
    let init_name = world
        .simulation
        .backplot
        .gui_initial_project_name
        .clone()
        .unwrap_or_default();
    let init_dirty = world
        .simulation
        .backplot
        .gui_initial_project_dirty
        .unwrap_or(false);

    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let rep = app
        .backplot()
        .last_report
        .clone()
        .ok_or_else(|| StepError::MissingState("missing backplot report in GUI".to_string()))?;
    let sim = rep
        .sim_result
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing sim_result in GUI backplot".to_string()))?;
    let picked_time = sim
        .timeline
        .first_time_for_source_line(expected_line)
        .ok_or_else(|| {
            StepError::Execution(format!("no timeline span for picked line {expected_line}"))
        })?;
    let expected_tip_wcs = sim
        .timeline
        .sample_at_time(picked_time)
        .map(|s| s.tip_pos_wcs)
        .ok_or_else(|| StepError::Execution("failed to sample picked line time".to_string()))?;

    app.jump_to_backplot_line(expected_line);
    let active_line = app.backplot().active_line;
    let cutter_tip_wcs = app.backplot().active_cutter_tip_wcs();
    let preview_highlighted_line = render_preview_contains_active_line(&ctx, app, expected_line);
    let project_unmutated =
        app.project().project_name == init_name && app.is_project_dirty() == init_dirty;

    world.simulation.backplot.gui_single_sync_obs = Some(BackplotSingleGuiSyncObservation {
        expected_line,
        active_line,
        cutter_tip_wcs,
        expected_tip_wcs,
        preview_highlighted_line,
        project_unmutated,
    });
    Ok(())
}

fn render_preview_contains_active_line(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    line: usize,
) -> bool {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_backplot_gcode_preview_ui(ui, app.backplot_mut());
            });
        },
    );
    out.textures_delta.clear();
    let expected_header = format!("Active: Line {line}");
    let mut found = false;
    fn scan(shape: &egui::Shape, needle: &str, found: &mut bool) {
        match shape {
            egui::Shape::Text(ts) => {
                if ts.galley.text().contains(needle) {
                    *found = true;
                }
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    scan(s, needle, found);
                }
            }
            _ => {}
        }
    }
    for cs in &out.shapes {
        scan(&cs.shape, &expected_header, &mut found);
    }
    found
}

// ─────────────────────────────────────────────────────────────────────────────
// Pure read-only verifiers (independently unit-tested with negative tests!)
// ─────────────────────────────────────────────────────────────────────────────

pub fn verify_backplot_material_removed(obs: &BackplotRunObservation) -> Result<(), StepError> {
    if obs.total_segments == 0 {
        return Err(StepError::Assertion(format!(
            "backplot '{}' produced 0 motion segments",
            obs.label
        )));
    }
    if obs.removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "backplot '{}' removed insufficient stock volume ({:.3} mm^3 <= 1.0 mm^3)",
            obs.label, obs.removed_volume_mm3
        )));
    }
    Ok(())
}

pub fn verify_backplot_zero_critical_crashes(
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    if !obs.passed || obs.critical_error_count > 0 {
        return Err(StepError::Assertion(format!(
            "backplot '{}' expected 0 critical crashes and passed=true, got passed={}, critical_error_count={}, sim_diags={:?}",
            obs.label, obs.passed, obs.critical_error_count, obs.sim_diagnostics
        )));
    }
    Ok(())
}

pub fn verify_backplot_critical_kind_present(
    obs: &BackplotRunObservation,
    kind: SimIssueKind,
) -> Result<(), StepError> {
    if obs.passed {
        return Err(StepError::Assertion(format!(
            "backplot '{}' must fail when {:?} occurs",
            obs.label, kind
        )));
    }
    let found = obs
        .sim_diagnostics
        .iter()
        .any(|d| d.kind == kind && d.severity == SimSeverity::CriticalError);
    if !found {
        return Err(StepError::Assertion(format!(
            "backplot '{}' missing critical {:?} diagnostic (got {:?})",
            obs.label, kind, obs.sim_diagnostics
        )));
    }
    Ok(())
}

pub fn verify_backplot_diagnostic_exact_line(
    obs: &BackplotRunObservation,
    kind: SimIssueKind,
    allowed_lines: &[usize],
) -> Result<(), StepError> {
    let matching: Vec<&BackplotSimDiagObs> = obs
        .sim_diagnostics
        .iter()
        .filter(|d| d.kind == kind)
        .collect();
    if matching.is_empty() {
        return Err(StepError::Assertion(format!(
            "backplot '{}' has no {:?} diagnostic to check line number",
            obs.label, kind
        )));
    }
    let hit = matching
        .iter()
        .any(|d| d.source_line.is_some_and(|ln| allowed_lines.contains(&ln)));
    if !hit {
        let got: Vec<Option<usize>> = matching.iter().map(|d| d.source_line).collect();
        return Err(StepError::Assertion(format!(
            "backplot '{}' {:?} expected source_line in {:?}, got {:?}",
            obs.label, kind, allowed_lines, got
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_backplot_flute_holder_plunge_present(
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    for required in [
        SimIssueKind::FluteLengthExceeded,
        SimIssueKind::HolderCollision,
        SimIssueKind::UnsafeVerticalPlunge,
    ] {
        if !obs.sim_diagnostics.iter().any(|d| d.kind == required) {
            return Err(StepError::Assertion(format!(
                "backplot '{}' missing {:?} diagnostic (got {:?})",
                obs.label, required, obs.sim_diagnostics
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_backplot_diverse_program_accuracy(
    batch: &[(PendingBackplotProgram, BackplotRunObservation)],
) -> Result<(), StepError> {
    if batch.len() < 4 {
        return Err(StepError::Assertion(format!(
            "expected at least 4 diverse programs, got {}",
            batch.len()
        )));
    }
    for (prog, obs) in batch {
        if let Some(exp_u) = prog.expected_units
            && obs.initial_units != exp_u
        {
            return Err(StepError::Assertion(format!(
                "program '{}' expected initial units {:?}, got {:?}",
                prog.label, exp_u, obs.initial_units
            )));
        }
        if prog.expected_rotary_axis != obs.detected_rotary_axis {
            return Err(StepError::Assertion(format!(
                "program '{}' expected rotary axis {:?}, got {:?}",
                prog.label, prog.expected_rotary_axis, obs.detected_rotary_axis
            )));
        }
        verify_backplot_material_removed(obs)?;
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_backplot_unsupported_and_malformed_diagnostics(
    obs: &BackplotRunObservation,
    expected_unsupported_lines: &[usize],
    expected_malformed_arc_lines: &[usize],
) -> Result<(), StepError> {
    if obs.passed {
        return Err(StepError::Assertion(
            "program with unsupported codes & malformed arcs must not pass".to_string(),
        ));
    }
    for &ln in expected_unsupported_lines {
        let found = obs.parse_diagnostics.iter().any(|d| {
            d.line == ln
                && d.severity == ParseSeverity::Error
                && d.kind == ParseDiagnosticKind::UnsupportedCode
        });
        if !found {
            return Err(StepError::Assertion(format!(
                "missing UnsupportedCode error diagnostic on line {ln} (got {:?})",
                obs.parse_diagnostics
            )));
        }
    }
    for &ln in expected_malformed_arc_lines {
        let found = obs.parse_diagnostics.iter().any(|d| {
            d.line == ln
                && d.severity == ParseSeverity::Error
                && d.kind == ParseDiagnosticKind::MalformedArc
        });
        if !found {
            return Err(StepError::Assertion(format!(
                "missing MalformedArc error diagnostic on line {ln} (got {:?})",
                obs.parse_diagnostics
            )));
        }
    }
    Ok(())
}

/// Captured GUI synchronization observation for legacy negative unit tests.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct BackplotGuiSyncObservation {
    pub expected_diag_line: usize,
    pub expected_picked_line: usize,
    pub diag_active_line: Option<usize>,
    pub picked_active_line: Option<usize>,
    pub diag_cutter_tip_wcs: Option<DVec3>,
    pub picked_cutter_tip_wcs: Option<DVec3>,
    pub expected_diag_tip_wcs: DVec3,
    pub expected_picked_tip_wcs: DVec3,
    pub preview_highlighted_diag_line: bool,
    pub preview_highlighted_picked_line: bool,
    pub project_unmutated: bool,
}

#[cfg(test)]
pub fn verify_backplot_gui_cutter_sync(obs: &BackplotGuiSyncObservation) -> Result<(), StepError> {
    if !obs.project_unmutated {
        return Err(StepError::Assertion(
            "standalone backplot mode must not mutate or dirty the open CAM project".to_string(),
        ));
    }
    let diag_tip = obs.diag_cutter_tip_wcs.ok_or_else(|| {
        StepError::Assertion("missing 3D cutter tip after selecting crash diagnostic".to_string())
    })?;
    let picked_tip = obs.picked_cutter_tip_wcs.ok_or_else(|| {
        StepError::Assertion("missing 3D cutter tip after picking G-code line".to_string())
    })?;
    if (diag_tip - obs.expected_diag_tip_wcs).length() > 0.25 {
        return Err(StepError::Assertion(format!(
            "cutter tip after selecting diagnostic ({diag_tip:?}) did not match expected ({:?})",
            obs.expected_diag_tip_wcs
        )));
    }
    if (picked_tip - obs.expected_picked_tip_wcs).length() > 0.25 {
        return Err(StepError::Assertion(format!(
            "cutter tip after picking line ({picked_tip:?}) did not match expected ({:?})",
            obs.expected_picked_tip_wcs
        )));
    }
    if (picked_tip - diag_tip).length() <= 1e-3 {
        return Err(StepError::Assertion(
            "3D cutter position did not change between distinct diagnostic and picked lines"
                .to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_backplot_gui_line_highlight(
    obs: &BackplotGuiSyncObservation,
) -> Result<(), StepError> {
    if obs.diag_active_line != Some(obs.expected_diag_line) {
        return Err(StepError::Assertion(format!(
            "active line after diagnostic jump expected {:?}, got {:?}",
            Some(obs.expected_diag_line),
            obs.diag_active_line
        )));
    }
    if obs.picked_active_line != Some(obs.expected_picked_line) {
        return Err(StepError::Assertion(format!(
            "active line after picking line expected {:?}, got {:?}",
            Some(obs.expected_picked_line),
            obs.picked_active_line
        )));
    }
    if !obs.preview_highlighted_diag_line || !obs.preview_highlighted_picked_line {
        return Err(StepError::Assertion(format!(
            "G-Code Preview did not highlight active lines (diag={}, picked={})",
            obs.preview_highlighted_diag_line, obs.preview_highlighted_picked_line
        )));
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Then steps
// ─────────────────────────────────────────────────────────────────────────────

fn require_single_obs(world: &BddWorld) -> Result<&BackplotRunObservation, StepError> {
    world
        .simulation
        .backplot
        .single_observation
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("missing standalone backplot observation".to_string())
        })
}

fn then_removes_material_along_passes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_material_removed(require_single_obs(world)?)
}

fn then_reports_zero_critical_crashes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_zero_critical_crashes(require_single_obs(world)?)
}

fn then_reports_critical_rapid_crash(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_critical_kind_present(require_single_obs(world)?, SimIssueKind::RapidIntoStock)
}

fn then_rapid_crash_has_exact_line(world: &mut BddWorld) -> Result<(), StepError> {
    let ln = world
        .simulation
        .backplot
        .expected_rapid_crash_line
        .ok_or_else(|| StepError::MissingState("expected_rapid_crash_line".to_string()))?;
    verify_backplot_diagnostic_exact_line(
        require_single_obs(world)?,
        SimIssueKind::RapidIntoStock,
        &[ln],
    )
}

fn then_reports_critical_target_gouge(world: &mut BddWorld) -> Result<(), StepError> {
    verify_backplot_critical_kind_present(
        require_single_obs(world)?,
        SimIssueKind::TargetModelGouge,
    )
}

fn then_target_gouge_has_exact_line(world: &mut BddWorld) -> Result<(), StepError> {
    let ln = world
        .simulation
        .backplot
        .expected_target_gouge_line
        .ok_or_else(|| StepError::MissingState("expected_target_gouge_line".to_string()))?;
    verify_backplot_diagnostic_exact_line(
        require_single_obs(world)?,
        SimIssueKind::TargetModelGouge,
        &[ln],
    )
}

/// Verifies a single standalone backplot dialect program resolved its expected units, rotary axis,
/// and removed positive material.
pub fn verify_backplot_single_dialect_program(
    prog: &PendingBackplotProgram,
    obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    if let Some(exp_u) = prog.expected_units
        && obs.initial_units != exp_u
    {
        return Err(StepError::Assertion(format!(
            "program '{}' expected initial units {:?}, got {:?}",
            prog.label, exp_u, obs.initial_units
        )));
    }
    if prog.expected_rotary_axis != obs.detected_rotary_axis {
        return Err(StepError::Assertion(format!(
            "program '{}' expected rotary axis {:?}, got {:?}",
            prog.label, prog.expected_rotary_axis, obs.detected_rotary_axis
        )));
    }
    verify_backplot_material_removed(obs)
}

/// Verifies a single error-severity parse diagnostic class (`UnsupportedCode` or `MalformedArc`)
/// was surfaced on every expected line without silently passing.
pub fn verify_backplot_single_parse_reject_kind(
    obs: &BackplotRunObservation,
    kind: ParseDiagnosticKind,
    expected_lines: &[usize],
) -> Result<(), StepError> {
    if expected_lines.is_empty() {
        return Err(StepError::Assertion(
            "expected parse reject line list must not be empty".to_string(),
        ));
    }
    if obs.passed {
        return Err(StepError::Assertion(format!(
            "program with {kind:?} errors must not report passed=true"
        )));
    }
    for &ln in expected_lines {
        let found = obs
            .parse_diagnostics
            .iter()
            .any(|d| d.line == ln && d.severity == ParseSeverity::Error && d.kind == kind);
        if !found {
            return Err(StepError::Assertion(format!(
                "missing {kind:?} error diagnostic on line {ln} (got {:?})",
                obs.parse_diagnostics
            )));
        }
    }
    Ok(())
}

/// Verifies a single GUI backplot action synchronized the 3D cutter tip without dirtying the project.
pub fn verify_backplot_single_gui_cutter_sync(
    obs: &BackplotSingleGuiSyncObservation,
) -> Result<(), StepError> {
    if !obs.project_unmutated {
        return Err(StepError::Assertion(
            "standalone backplot mode must not mutate or dirty the open CAM project".to_string(),
        ));
    }
    let tip = obs.cutter_tip_wcs.ok_or_else(|| {
        StepError::Assertion("missing 3D cutter tip after standalone backplot jump".to_string())
    })?;
    if (tip - obs.expected_tip_wcs).length() > 0.25 {
        return Err(StepError::Assertion(format!(
            "3D cutter tip ({tip:?}) did not match expected ({:?})",
            obs.expected_tip_wcs
        )));
    }
    Ok(())
}

/// Verifies a single GUI backplot action highlighted the expected G-code preview line.
pub fn verify_backplot_single_gui_line_highlight(
    obs: &BackplotSingleGuiSyncObservation,
) -> Result<(), StepError> {
    if obs.active_line != Some(obs.expected_line) {
        return Err(StepError::Assertion(format!(
            "active line expected {:?}, got {:?}",
            Some(obs.expected_line),
            obs.active_line
        )));
    }
    if !obs.preview_highlighted_line {
        return Err(StepError::Assertion(format!(
            "G-Code Preview did not highlight active line {}",
            obs.expected_line
        )));
    }
    Ok(())
}

fn then_single_hazard_reported_on_exact_line(
    world: &mut BddWorld,
    hazard: BackplotHazardKind,
) -> Result<(), StepError> {
    let obs = require_single_obs(world)?;
    let (kind, lines) = match hazard {
        BackplotHazardKind::FluteReach => (
            SimIssueKind::FluteLengthExceeded,
            &world.simulation.backplot.expected_flute_reach_lines,
        ),
        BackplotHazardKind::ToolHolderCollision => (
            SimIssueKind::HolderCollision,
            &world.simulation.backplot.expected_holder_collision_lines,
        ),
        BackplotHazardKind::UnsafePlunge => (
            SimIssueKind::UnsafeVerticalPlunge,
            &world.simulation.backplot.expected_unsafe_plunge_lines,
        ),
    };
    verify_backplot_diagnostic_exact_line(obs, kind, lines)
}

fn then_single_dialect_program_verified(
    world: &mut BddWorld,
    _dialect: BackplotDialectProgram,
) -> Result<(), StepError> {
    let prog = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .ok_or_else(|| StepError::MissingState("pending dialect program".to_string()))?;
    let obs = require_single_obs(world)?;
    verify_backplot_single_dialect_program(prog, obs)
}

fn then_single_parse_reject_fault_reported(
    world: &mut BddWorld,
    fault: BackplotParseRejectKind,
) -> Result<(), StepError> {
    let obs = require_single_obs(world)?;
    match fault {
        BackplotParseRejectKind::UnsupportedControllerCode => {
            verify_backplot_single_parse_reject_kind(
                obs,
                ParseDiagnosticKind::UnsupportedCode,
                &world.simulation.backplot.expected_unsupported_lines,
            )
        }
        BackplotParseRejectKind::MalformedArcGeometry => verify_backplot_single_parse_reject_kind(
            obs,
            ParseDiagnosticKind::MalformedArc,
            &world.simulation.backplot.expected_malformed_arc_lines,
        ),
    }
}

fn then_gui_cutter_synchronizes_to_single_move(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .gui_single_sync_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing gui_single_sync_obs".to_string()))?;
    verify_backplot_single_gui_cutter_sync(obs)
}

fn then_gui_active_line_highlighted_single(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .simulation
        .backplot
        .gui_single_sync_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("missing gui_single_sync_obs".to_string()))?;
    verify_backplot_single_gui_line_highlight(obs)
}
