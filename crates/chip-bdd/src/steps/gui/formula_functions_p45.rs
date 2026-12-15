//! Milestone `p45-m2` honest mathematical formula functions, imperial default unit evaluation,
//! math diagnostic safety, and imperial machining display formatting BDD steps
//! (`behavior/gui/formula_functions_and_imperial_units.feature`).
//!
//! Runs on `InProcess` and `Gui` drivers via `world.require_gui(...)` and the real
//! `chip_gui::ExpressionInput` widget; `Cli` and `Mcp` return `NotApplicableToDriver` cleanly.

use chip_gui::ExpressionInput;
use chip_math::{
    DisplayUnit, EvalContext, ExprError, MAX_EXPR_DEPTH, METERS_PER_FOOT, MM_PER_INCH, ParamLength,
    evaluate_length_mm, format_cycle_time_hms,
};

use super::browser_and_undo::drive_expr_input_submit;
use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Recorded evaluation pair `(label, formula, actual_mm, expected_mm)`.
#[derive(Debug, Clone)]
pub struct FormulaEvalRecord {
    pub label: String,
    pub formula: String,
    pub actual_mm: f64,
    pub expected_mm: f64,
}

/// Recorded invalid-formula diagnostic check verifying specific `ExprError` kind and value retention.
#[derive(Debug, Clone)]
pub struct FormulaDiagnosticRecord {
    pub label: String,
    pub formula: String,
    pub expected_kind: FormulaErrorKind,
    pub actual_error: Option<ExprError>,
    pub preserved_value_mm: f64,
    pub expected_preserved_mm: f64,
}

/// Expected [`ExprError`] classification checked for invalid math formulas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaErrorKind {
    DivisionByZero,
    UnknownFunction,
    WrongArity,
    TooComplex,
    UnmatchedCloseParen,
    MissingCloseParen,
    EmptyExpression,
    UnexpectedChar,
    NonFiniteResult,
}

impl FormulaErrorKind {
    /// Returns `true` iff `err` matches this expected error classification.
    #[must_use]
    pub fn matches_error(self, err: &ExprError) -> bool {
        match self {
            Self::DivisionByZero => matches!(err, ExprError::DivisionByZero),
            Self::UnknownFunction => matches!(err, ExprError::UnknownFunction { .. }),
            Self::WrongArity => matches!(err, ExprError::WrongArity { .. }),
            Self::TooComplex => matches!(err, ExprError::TooComplex { .. }),
            Self::UnmatchedCloseParen => matches!(err, ExprError::UnmatchedCloseParen),
            Self::MissingCloseParen => matches!(err, ExprError::MissingCloseParen),
            Self::EmptyExpression => matches!(err, ExprError::EmptyExpression),
            Self::UnexpectedChar => matches!(err, ExprError::UnexpectedChar { .. }),
            Self::NonFiniteResult => matches!(err, ExprError::NonFiniteResult),
        }
    }
}

/// Captured imperial display-unit conversion and formatted readouts.
#[derive(Debug, Clone)]
pub struct ImperialReadoutObservation {
    pub raw_feed_mm_min: f64,
    pub raw_surface_speed_m_min: f64,
    pub raw_chipload_mm_tooth: f64,
    pub raw_area_mm2: f64,
    pub raw_length_mm: f64,
    pub raw_cycle_sec: f64,

    pub feed_ipm: f64,
    pub feed_roundtrip_mm_min: f64,
    pub feed_label: String,

    pub surface_speed_sfm: f64,
    pub surface_speed_roundtrip_m_min: f64,
    pub surface_speed_label: String,

    pub chipload_in_tooth: f64,
    pub chipload_roundtrip_mm: f64,
    pub chipload_label: String,

    pub area_in2: f64,
    pub area_roundtrip_mm2: f64,
    pub area_label: String,

    pub length_label: String,
    pub bare_number_label: String,
    pub cycle_hms_label: String,
}

/// Scenario state carried on [`super::GuiState`] for `formula_functions_and_imperial_units.feature`.
#[derive(Debug, Default)]
pub struct FormulaFunctionsP45State {
    pub function_records: Vec<FormulaEvalRecord>,
    pub imperial_records: Vec<FormulaEvalRecord>,
    pub diagnostic_records: Vec<FormulaDiagnosticRecord>,
    pub imperial_readout: Option<ImperialReadoutObservation>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a formula expression input configured with imperial default units",
        given_expression_input_imperial_default,
    );
    reg.then(
        "the mathematical formula functions evaluate to exact lengths",
        then_math_formula_functions_exact,
    );
    reg.then(
        "the bare imperial expressions evaluate to exact millimeter lengths",
        then_bare_imperial_expressions_exact,
    );
    reg.then(
        "each invalid math formula reports its specific diagnostic without corrupting the stored value",
        then_invalid_math_diagnostics_reported_safely,
    );
    reg.when(
        "I format generated machining feedrate, surface speed, chipload, and area in imperial display units",
        when_format_machining_readouts_imperial,
    );
    reg.then(
        "the imperial display formatters produce exact inch-per-minute, surface-feet-per-minute, inch-per-tooth, and square-inch readouts",
        then_imperial_display_formatters_exact,
    );
}

// ── Given: Imperial default formula input ────────────────────────────────────────────────────────

fn given_expression_input_imperial_default(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_expression_input_imperial_default")?;
    let tool_d_in = world.rng.f64_step("imp_expr_tool_d_in", 0.125, 0.5, 0.125);
    let mut ctx = EvalContext::new(DisplayUnit::Inch);
    ctx.set_var("tool_d", tool_d_in * MM_PER_INCH);
    ctx.set_scalar_var("flutes", 3.0);

    world.gui_state.expr_eval_ctx = Some(ctx);
    world.gui_state.expr_egui_ctx = Some(egui::Context::default());
    world.gui_state.expr_widget = Some(ExpressionInput::new(6.35, None));
    world.gui_state.expr_time = 1.0;
    world.gui_state.formula_p45 = FormulaFunctionsP45State::default();
    Ok(())
}

// ── When handlers invoked from `FormulaInputKind` dispatch in `browser_and_undo.rs` ──────────────

pub(super) fn when_enter_trig_and_angle_formulas(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_enter_trig_and_angle_formulas")?;
    let mut eval_ctx = world
        .gui_state
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let flutes = f64::from(world.rng.u32_range("expr_flutes_scalar", 2, 4));
    eval_ctx.set_scalar_var("flutes", flutes);

    let tool_d = eval_ctx
        .get_var("tool_d")
        .ok_or_else(|| StepError::MissingState("tool_d variable".to_string()))?;
    let stock_z = eval_ctx
        .get_var("stock_z")
        .ok_or_else(|| StepError::MissingState("stock_z variable".to_string()))?;
    let deg_angle = world.rng.f64_step("expr_trig_deg", 30.0, 60.0, 15.0);

    let egui_ctx = world
        .gui_state
        .expr_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_egui_ctx".to_string()))?;
    let mut time = world.gui_state.expr_time;
    let widget = world
        .gui_state
        .expr_widget
        .as_mut()
        .ok_or_else(|| StepError::MissingState("expr_widget".to_string()))?;

    let cases: Vec<(&str, String, f64)> = vec![
        (
            "sin_cos_deg",
            format!("sin({deg_angle:.1} deg) * tool_d + cos({deg_angle:.1} deg) * stock_z"),
            deg_angle.to_radians().sin() * tool_d + deg_angle.to_radians().cos() * stock_z,
        ),
        (
            "tan_rad_pi_cm_um",
            "tan(pi / 4 rad) * 1cm + 250 um + +0.002 m".to_string(),
            (std::f64::consts::FRAC_PI_4).tan() * 10.0 + 0.25 + 2.0,
        ),
        (
            "scalar_var_and_scientific",
            "tool_d / flutes + 1.5e0 mm".to_string(),
            tool_d / flutes + 1.5,
        ),
    ];

    for (label, formula, expected_mm) in cases {
        drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &formula)?;
        let actual_mm = widget.value_mm();
        // Exercise `ParamLength::parse` & `reevaluate` with updated context too.
        let mut pl = ParamLength::parse(&formula, &eval_ctx)
            .map_err(|e| StepError::Execution(format!("ParamLength::parse('{formula}'): {e}")))?;
        pl.reevaluate(&eval_ctx).map_err(|e| {
            StepError::Execution(format!("ParamLength::reevaluate('{formula}'): {e}"))
        })?;
        if (pl.value_mm - actual_mm).abs() > 1e-6 {
            return Err(StepError::Assertion(format!(
                "ParamLength::reevaluate ({:.6}) diverged from ExpressionInput ({:.6}) for '{formula}'",
                pl.value_mm, actual_mm
            )));
        }
        world
            .gui_state
            .formula_p45
            .function_records
            .push(FormulaEvalRecord {
                label: label.to_string(),
                formula,
                actual_mm,
                expected_mm,
            });
    }

    world.gui_state.expr_eval_ctx = Some(eval_ctx);
    world.gui_state.expr_time = time;
    Ok(())
}

pub(super) fn when_enter_min_max_sqrt_abs_formulas(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_enter_min_max_sqrt_abs_formulas")?;
    let eval_ctx = world
        .gui_state
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let tool_d = eval_ctx
        .get_var("tool_d")
        .ok_or_else(|| StepError::MissingState("tool_d variable".to_string()))?;
    let stock_z = eval_ctx
        .get_var("stock_z")
        .ok_or_else(|| StepError::MissingState("stock_z variable".to_string()))?;

    let egui_ctx = world
        .gui_state
        .expr_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_egui_ctx".to_string()))?;
    let mut time = world.gui_state.expr_time;
    let widget = world
        .gui_state
        .expr_widget
        .as_mut()
        .ok_or_else(|| StepError::MissingState("expr_widget".to_string()))?;

    let cases: Vec<(&str, String, f64)> = vec![
        (
            "min_max_inch_quote",
            "min(tool_d, stock_z) + max(2 mm, 0.25\")".to_string(),
            tool_d.min(stock_z) + 2.0_f64.max(0.25 * MM_PER_INCH),
        ),
        (
            "sqrt_abs_unary_minus",
            "sqrt(tool_d * tool_d) + abs(-stock_z * 0.25)".to_string(),
            tool_d + (stock_z * 0.25).abs(),
        ),
        (
            "mixed_scalar_mm_min",
            "min(4, tool_d) + (stock_z - 2)".to_string(),
            4.0_f64.min(tool_d) + (stock_z - 2.0),
        ),
    ];

    for (label, formula, expected_mm) in cases {
        drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &formula)?;
        let actual_mm = widget.value_mm();
        world
            .gui_state
            .formula_p45
            .function_records
            .push(FormulaEvalRecord {
                label: label.to_string(),
                formula,
                actual_mm,
                expected_mm,
            });
    }

    world.gui_state.expr_time = time;
    Ok(())
}

pub(super) fn when_enter_imperial_default_formulas(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_enter_imperial_default_formulas")?;
    let eval_ctx = world
        .gui_state
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let egui_ctx = world
        .gui_state
        .expr_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_egui_ctx".to_string()))?;
    let mut time = world.gui_state.expr_time;
    let widget = world
        .gui_state
        .expr_widget
        .as_mut()
        .ok_or_else(|| StepError::MissingState("expr_widget".to_string()))?;

    let bare_in = world.rng.f64_step("imp_bare_val_in", 0.25, 1.5, 0.25);
    let frac_num = *world
        .rng
        .pick("imp_bare_frac_num", &[1u32, 3u32, 5u32, 7u32])
        .ok_or_else(|| StepError::Execution("pick bare fraction numerator".to_string()))?;
    let explicit_mm = world.rng.f64_step("imp_explicit_mm", 4.0, 12.0, 2.0);

    let cases: Vec<(&str, String, f64)> = vec![
        (
            "bare_decimal_in",
            format!("{bare_in:.3}"),
            bare_in * MM_PER_INCH,
        ),
        (
            "bare_fraction_in",
            format!("{frac_num}/8"),
            (f64::from(frac_num) / 8.0) * MM_PER_INCH,
        ),
        (
            "bare_plus_explicit_mm",
            format!("0.25 + {explicit_mm:.1} mm"),
            0.25 * MM_PER_INCH + explicit_mm,
        ),
        (
            "explicit_mm_overrides_imperial",
            format!("{explicit_mm:.1} mm"),
            explicit_mm,
        ),
    ];

    for (label, formula, expected_mm) in cases {
        drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &formula)?;
        let actual_mm = widget.value_mm();
        let parsed = ParamLength::parse(&formula, &eval_ctx)
            .map_err(|e| StepError::Execution(format!("imperial ParamLength::parse: {e}")))?;
        if (parsed.value_mm - actual_mm).abs() > 1e-6 {
            return Err(StepError::Assertion(format!(
                "imperial ParamLength::parse ({:.6}) diverged from widget ({:.6})",
                parsed.value_mm, actual_mm
            )));
        }
        world
            .gui_state
            .formula_p45
            .imperial_records
            .push(FormulaEvalRecord {
                label: label.to_string(),
                formula,
                actual_mm,
                expected_mm,
            });
    }

    world.gui_state.expr_time = time;
    Ok(())
}

pub(super) fn when_enter_invalid_math_diagnostic_formulas(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_enter_invalid_math_diagnostic_formulas")?;
    let eval_ctx = world
        .gui_state
        .expr_eval_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_eval_ctx".to_string()))?;
    let egui_ctx = world
        .gui_state
        .expr_egui_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("expr_egui_ctx".to_string()))?;
    let mut time = world.gui_state.expr_time;
    let widget = world
        .gui_state
        .expr_widget
        .as_mut()
        .ok_or_else(|| StepError::MissingState("expr_widget".to_string()))?;

    // First commit a known valid length so we can prove no invalid formula corrupts stored state.
    let sentinel_mm = world.rng.f64_step("expr_sentinel_mm", 8.0, 20.0, 2.0);
    let sentinel_str = format!("{sentinel_mm:.2} mm");
    drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &sentinel_str)?;
    let expected_preserved_mm = widget.value_mm();

    let deep_nesting = format!(
        "{}1{}",
        "(".repeat(MAX_EXPR_DEPTH + 4),
        ")".repeat(MAX_EXPR_DEPTH + 4)
    );
    let invalid_cases: Vec<(&str, String, FormulaErrorKind)> = vec![
        (
            "division_by_zero",
            "10 mm / 0".to_string(),
            FormulaErrorKind::DivisionByZero,
        ),
        (
            "unknown_function",
            "unknown_trig(45 deg)".to_string(),
            FormulaErrorKind::UnknownFunction,
        ),
        (
            "wrong_arity_binary",
            "min(10 mm)".to_string(),
            FormulaErrorKind::WrongArity,
        ),
        (
            "wrong_arity_unary",
            "sin(30 deg, 60 deg)".to_string(),
            FormulaErrorKind::WrongArity,
        ),
        (
            "too_complex_depth",
            deep_nesting,
            FormulaErrorKind::TooComplex,
        ),
        (
            "unmatched_close_paren",
            "10 mm + 2)".to_string(),
            FormulaErrorKind::UnmatchedCloseParen,
        ),
        (
            "missing_close_paren_fn",
            "max(5 mm, 8 mm".to_string(),
            FormulaErrorKind::MissingCloseParen,
        ),
        (
            "empty_whitespace",
            "   ".to_string(),
            FormulaErrorKind::EmptyExpression,
        ),
        (
            "unexpected_char",
            "10 mm $ 2".to_string(),
            FormulaErrorKind::UnexpectedChar,
        ),
        (
            "non_finite_sqrt",
            "sqrt(-9 mm)".to_string(),
            FormulaErrorKind::NonFiniteResult,
        ),
    ];

    world.gui_state.formula_p45.diagnostic_records.clear();
    for (label, formula, expected_kind) in invalid_cases {
        let actual_error = evaluate_length_mm(&formula, &eval_ctx).err();
        drive_expr_input_submit(&egui_ctx, widget, &eval_ctx, &mut time, &formula)?;
        let preserved_value_mm = widget.value_mm();
        world
            .gui_state
            .formula_p45
            .diagnostic_records
            .push(FormulaDiagnosticRecord {
                label: label.to_string(),
                formula,
                expected_kind,
                actual_error,
                preserved_value_mm,
                expected_preserved_mm,
            });
    }

    world.gui_state.expr_time = time;
    Ok(())
}

// ── Scenario 4: Imperial display unit formatters ─────────────────────────────────────────────────

fn when_format_machining_readouts_imperial(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_format_machining_readouts_imperial")?;

    let feed_mm_min = world
        .rng
        .f64_step("imp_fmt_feed_mm_min", 508.0, 2540.0, 254.0);
    let vc_m_min = world.rng.f64_step("imp_fmt_vc_m_min", 91.44, 304.8, 30.48);
    let fz_mm = world.rng.f64_step("imp_fmt_fz_mm", 0.0254, 0.127, 0.0254);
    let area_mm2 = world
        .rng
        .f64_step("imp_fmt_area_mm2", 645.16, 2580.64, 645.16);
    let len_mm = world.rng.f64_step("imp_fmt_len_mm", 6.35, 50.8, 6.35);
    let cycle_sec = world.rng.f64_step("imp_fmt_cycle_sec", 65.0, 3725.0, 60.0);

    let unit = DisplayUnit::Inch;
    let feed_ipm = unit.feed_from_mm_min(feed_mm_min);
    let feed_roundtrip_mm_min = unit.feed_to_mm_min(feed_ipm);
    let feed_label = format!("{feed_ipm:.2} {}", unit.feed_suffix());

    let surface_speed_sfm = unit.surface_speed_from_m_min(vc_m_min);
    let surface_speed_roundtrip_m_min = unit.surface_speed_to_m_min(surface_speed_sfm);
    let surface_speed_label = format!("{surface_speed_sfm:.1} {}", unit.surface_speed_suffix());

    let chipload_in_tooth = unit.chipload_from_mm(fz_mm);
    let chipload_roundtrip_mm = unit.chipload_to_mm(chipload_in_tooth);
    let chipload_label = format!("{chipload_in_tooth:.4} {}", unit.chipload_suffix());

    let area_in2 = unit.area_from_mm2(area_mm2);
    let area_roundtrip_mm2 = unit.area_to_mm2(area_in2);
    let area_label = format!("{area_in2:.3} in²");

    let length_label = unit.format_length(len_mm);
    let bare_number_label = unit.format_number(len_mm);
    let cycle_hms_label = format_cycle_time_hms(cycle_sec);

    world.gui_state.formula_p45.imperial_readout = Some(ImperialReadoutObservation {
        raw_feed_mm_min: feed_mm_min,
        raw_surface_speed_m_min: vc_m_min,
        raw_chipload_mm_tooth: fz_mm,
        raw_area_mm2: area_mm2,
        raw_length_mm: len_mm,
        raw_cycle_sec: cycle_sec,
        feed_ipm,
        feed_roundtrip_mm_min,
        feed_label,
        surface_speed_sfm,
        surface_speed_roundtrip_m_min,
        surface_speed_label,
        chipload_in_tooth,
        chipload_roundtrip_mm,
        chipload_label,
        area_in2,
        area_roundtrip_mm2,
        area_label,
        length_label,
        bare_number_label,
        cycle_hms_label,
    });
    Ok(())
}

// ── Pure verification helpers (public for Rule 4 negative assertion tests) ───────────────────────

/// Verifies every recorded formula evaluation matched its expected millimeter length within `tol_mm`.
pub fn verify_formula_eval_records(
    records: &[FormulaEvalRecord],
    min_count: usize,
    tol_mm: f64,
) -> Result<(), StepError> {
    if records.len() < min_count {
        return Err(StepError::Assertion(format!(
            "expected at least {min_count} evaluated formula records, got {}",
            records.len()
        )));
    }
    for rec in records {
        if !rec.actual_mm.is_finite() || (rec.actual_mm - rec.expected_mm).abs() > tol_mm {
            return Err(StepError::Assertion(format!(
                "formula '{}' ({}) evaluated to {:.6} mm, expected {:.6} mm (tol {tol_mm})",
                rec.formula, rec.label, rec.actual_mm, rec.expected_mm
            )));
        }
    }
    Ok(())
}

/// Verifies every invalid math formula produced its exact expected [`ExprError`] kind and left the
/// stored widget length uncorrupted.
pub fn verify_invalid_math_diagnostics(
    records: &[FormulaDiagnosticRecord],
    min_count: usize,
) -> Result<(), StepError> {
    if records.len() < min_count {
        return Err(StepError::Assertion(format!(
            "expected at least {min_count} invalid formula diagnostic records, got {}",
            records.len()
        )));
    }
    for rec in records {
        let Some(err) = &rec.actual_error else {
            return Err(StepError::Assertion(format!(
                "invalid formula '{}' ({}) unexpectedly succeeded instead of reporting {:?}",
                rec.formula, rec.label, rec.expected_kind
            )));
        };
        if !rec.expected_kind.matches_error(err) {
            return Err(StepError::Assertion(format!(
                "invalid formula '{}' ({}) reported {:?}, expected {:?}",
                rec.formula, rec.label, err, rec.expected_kind
            )));
        }
        if err.to_string().trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "invalid formula '{}' ({}) returned an empty diagnostic message",
                rec.formula, rec.label
            )));
        }
        if (rec.preserved_value_mm - rec.expected_preserved_mm).abs() > 1e-4 {
            return Err(StepError::Assertion(format!(
                "invalid formula '{}' corrupted stored value to {:.6} mm (expected {:.6} mm)",
                rec.formula, rec.preserved_value_mm, rec.expected_preserved_mm
            )));
        }
    }
    Ok(())
}

/// Verifies imperial feedrate (`ipm`), surface speed (`SFM`), chipload (`in/tooth`), area (`in²`),
/// and length (`in`) readouts and round-trip conversions without metric label leakage.
pub fn verify_imperial_display_readouts(obs: &ImperialReadoutObservation) -> Result<(), StepError> {
    let exp_ipm = obs.raw_feed_mm_min / MM_PER_INCH;
    if (obs.feed_ipm - exp_ipm).abs() > 1e-6
        || (obs.feed_roundtrip_mm_min - obs.raw_feed_mm_min).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "imperial feed conversion mismatch: got {:.6} ipm (expected {exp_ipm:.6})",
            obs.feed_ipm
        )));
    }
    if !obs.feed_label.ends_with("ipm") || obs.feed_label.contains("mm/min") {
        return Err(StepError::Assertion(format!(
            "imperial feed readout '{}' must use 'ipm' and omit 'mm/min'",
            obs.feed_label
        )));
    }

    let exp_sfm = obs.raw_surface_speed_m_min / METERS_PER_FOOT;
    if (obs.surface_speed_sfm - exp_sfm).abs() > 1e-6
        || (obs.surface_speed_roundtrip_m_min - obs.raw_surface_speed_m_min).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "imperial surface speed mismatch: got {:.6} SFM (expected {exp_sfm:.6})",
            obs.surface_speed_sfm
        )));
    }
    if !obs.surface_speed_label.ends_with("SFM") || obs.surface_speed_label.contains("m/min") {
        return Err(StepError::Assertion(format!(
            "imperial surface speed readout '{}' must use 'SFM' and omit 'm/min'",
            obs.surface_speed_label
        )));
    }

    let exp_cl = obs.raw_chipload_mm_tooth / MM_PER_INCH;
    if (obs.chipload_in_tooth - exp_cl).abs() > 1e-7
        || (obs.chipload_roundtrip_mm - obs.raw_chipload_mm_tooth).abs() > 1e-7
    {
        return Err(StepError::Assertion(format!(
            "imperial chipload mismatch: got {:.6} in/tooth (expected {exp_cl:.6})",
            obs.chipload_in_tooth
        )));
    }
    if !obs.chipload_label.ends_with("in/tooth") || obs.chipload_label.contains("mm/tooth") {
        return Err(StepError::Assertion(format!(
            "imperial chipload readout '{}' must use 'in/tooth' and omit 'mm/tooth'",
            obs.chipload_label
        )));
    }

    let exp_area = obs.raw_area_mm2 / (MM_PER_INCH * MM_PER_INCH);
    if (obs.area_in2 - exp_area).abs() > 1e-6
        || (obs.area_roundtrip_mm2 - obs.raw_area_mm2).abs() > 1e-4
    {
        return Err(StepError::Assertion(format!(
            "imperial area mismatch: got {:.6} in² (expected {exp_area:.6})",
            obs.area_in2
        )));
    }
    if !obs.area_label.ends_with("in²") || obs.area_label.contains("mm²") {
        return Err(StepError::Assertion(format!(
            "imperial area readout '{}' must use 'in²' and omit 'mm²'",
            obs.area_label
        )));
    }

    if !obs.length_label.ends_with(" in") || obs.bare_number_label.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "imperial length labels invalid: '{}' / '{}'",
            obs.length_label, obs.bare_number_label
        )));
    }
    if obs.cycle_hms_label.split(':').count() != 3 || !obs.raw_cycle_sec.is_finite() {
        return Err(StepError::Assertion(format!(
            "invalid cycle time formatting '{}'",
            obs.cycle_hms_label
        )));
    }
    Ok(())
}

// ── Then step bindings ───────────────────────────────────────────────────────────────────────────

fn then_math_formula_functions_exact(world: &mut BddWorld) -> Result<(), StepError> {
    verify_formula_eval_records(&world.gui_state.formula_p45.function_records, 6, 1e-4)
}

fn then_bare_imperial_expressions_exact(world: &mut BddWorld) -> Result<(), StepError> {
    verify_formula_eval_records(&world.gui_state.formula_p45.imperial_records, 4, 1e-4)
}

fn then_invalid_math_diagnostics_reported_safely(world: &mut BddWorld) -> Result<(), StepError> {
    verify_invalid_math_diagnostics(&world.gui_state.formula_p45.diagnostic_records, 5)
}

fn then_imperial_display_formatters_exact(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .gui_state
        .formula_p45
        .imperial_readout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("imperial_readout".to_string()))?;
    verify_imperial_display_readouts(obs)
}
