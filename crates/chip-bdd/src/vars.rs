//! First-class deterministic randomized scenario variables (`ScenarioVars`), `$<name>` /
//! `$(<expr>)` step interpolation, safe arithmetic evaluation, and canonical `Given a variable ...`
//! step definitions.

use std::{collections::BTreeMap, fmt};

use crate::{
    gen_ctx::GenCtx,
    registry::{StepError, StepRegistry},
    template::normalize_step_text,
    world::BddWorld,
};

/// Canonical step text used in statistics/diagnostics for continuous-range scenario variables.
pub const CANONICAL_FLOAT_VAR_STEP: &str =
    r#"a variable "<name>" with an arbitrary value between <low> and <high>"#;

/// Canonical step text used in statistics/diagnostics for integer-range scenario variables.
pub const CANONICAL_INT_VAR_STEP: &str =
    r#"a variable "<name>" with an arbitrary integer between <low> and <high>"#;

/// Canonical step text used in statistics/diagnostics for continuous-range distinct scenario variables.
pub const CANONICAL_DISTINCT_FLOAT_VAR_STEP: &str = r#"a variable "<name>" with an arbitrary value between <low> and <high> that is not equal to $<other>"#;

/// Canonical step text used in statistics/diagnostics for integer-range distinct scenario variables.
pub const CANONICAL_DISTINCT_INT_VAR_STEP: &str = r#"a variable "<name>" with an arbitrary integer between <low> and <high> that is not equal to $<other>"#;

/// Typed value bound to a named scenario variable in [`ScenarioVars`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VarValue {
    Float(f64),
    Int(i64),
}

impl VarValue {
    /// Returns the numeric value as `f64`.
    #[must_use]
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Float(v) => v,
            Self::Int(v) => v as f64,
        }
    }

    /// Returns the exact integer value if this variable holds [`VarValue::Int`].
    #[must_use]
    pub const fn as_i64(self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(v),
            Self::Float(_) => None,
        }
    }
}

/// Formats a finite `f64` cleanly without trailing floating-point noise (e.g., `74.25`, `61.8`, `10`, `0`).
#[must_use]
pub fn format_clean_f64(v: f64) -> String {
    let rounded = (v * 10_000.0).round() / 10_000.0;
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    let mut s = format!("{clean:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_string() } else { s }
}

impl fmt::Display for VarValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Float(v) => f.write_str(&format_clean_f64(v)),
            Self::Int(v) => write!(f, "{v}"),
        }
    }
}

/// Returns `true` iff `name` matches `^[a-z][a-z0-9_]*$`.
#[must_use]
pub fn is_valid_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Deterministic ordered table of named scenario variables (`BTreeMap`) stored on [`BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct ScenarioVars {
    values: BTreeMap<String, VarValue>,
    bounds: BTreeMap<String, String>,
}

impl ScenarioVars {
    /// Creates an empty variable scope.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares a floating-point variable drawn deterministically in `[low, high]` via `rng`.
    ///
    /// Uses human-friendly quantization (`0.01` for spans `>= 1.0`, `0.001` for spans `>= 0.01`,
    /// `0.0001` otherwise) so every drawn value can be entered cleanly in the GUI or CLI.
    /// Rejects invalid names, non-finite or inverted bounds, and duplicate declarations.
    pub fn declare_float(
        &mut self,
        name: &str,
        low: f64,
        high: f64,
        rng: &mut GenCtx,
    ) -> Result<(f64, String), StepError> {
        if !is_valid_var_name(name) {
            return Err(StepError::InvalidParameter(format!(
                "invalid scenario variable name `{name}` (must match `^[a-z][a-z0-9_]*$`)"
            )));
        }
        if self.values.contains_key(name) {
            return Err(StepError::InvalidParameter(format!(
                "duplicate scenario variable declaration `${name}` (variable shadowing is forbidden)"
            )));
        }
        if !low.is_finite() || !high.is_finite() || low >= high {
            return Err(StepError::InvalidParameter(format!(
                "invalid float variable range for `${name}`: expected finite low < high, got [{low}..{high}]"
            )));
        }

        let span = high - low;
        let step = if span >= 1.0 {
            0.01
        } else if span >= 0.01 {
            0.001
        } else {
            0.0001
        };
        let raw = rng.f64_step(&format!("var.{name}"), low, high, step);
        let scale = 1.0 / step;
        let val = ((raw * scale).round() / scale).clamp(low, high);
        let range = format!("[{}..{}]", format_clean_f64(low), format_clean_f64(high));
        self.values.insert(name.to_string(), VarValue::Float(val));
        self.bounds.insert(name.to_string(), range.clone());
        Ok((val, range))
    }

    /// Declares an integer variable drawn deterministically in `[low, high]` (inclusive) via `rng`.
    pub fn declare_int(
        &mut self,
        name: &str,
        low: i64,
        high: i64,
        rng: &mut GenCtx,
    ) -> Result<(i64, String), StepError> {
        if !is_valid_var_name(name) {
            return Err(StepError::InvalidParameter(format!(
                "invalid scenario variable name `{name}` (must match `^[a-z][a-z0-9_]*$`)"
            )));
        }
        if self.values.contains_key(name) {
            return Err(StepError::InvalidParameter(format!(
                "duplicate scenario variable declaration `${name}` (variable shadowing is forbidden)"
            )));
        }
        if low > high {
            return Err(StepError::InvalidParameter(format!(
                "invalid integer variable range for `${name}`: expected low <= high, got [{low}..{high}]"
            )));
        }

        let val = rng.i64_range(&format!("var.{name}"), low, high);
        let range = format!("[{low}..{high}]");
        self.values.insert(name.to_string(), VarValue::Int(val));
        self.bounds.insert(name.to_string(), range.clone());
        Ok((val, range))
    }

    /// Declares a floating-point variable drawn deterministically in `[low, high]` via `rng` that
    /// is guaranteed not equal to an already-declared variable `$exclude_var`.
    ///
    /// Retries via `rng` and falls back to a deterministic shift within `[low, high]` if needed.
    /// Fails with [`StepError::MissingState`] if `$exclude_var` is undeclared and
    /// [`StepError::InvalidParameter`] if `[low, high]` contains no quantized value distinct from
    /// `$exclude_var`.
    pub fn declare_float_distinct(
        &mut self,
        name: &str,
        low: f64,
        high: f64,
        exclude_var: &str,
        rng: &mut GenCtx,
    ) -> Result<(f64, String), StepError> {
        if !is_valid_var_name(name) {
            return Err(StepError::InvalidParameter(format!(
                "invalid scenario variable name `{name}` (must match `^[a-z][a-z0-9_]*$`)"
            )));
        }
        if self.values.contains_key(name) {
            return Err(StepError::InvalidParameter(format!(
                "duplicate scenario variable declaration `${name}` (variable shadowing is forbidden)"
            )));
        }
        if !low.is_finite() || !high.is_finite() || low >= high {
            return Err(StepError::InvalidParameter(format!(
                "invalid float variable range for `${name}`: expected finite low < high, got [{low}..{high}]"
            )));
        }
        let other_val = self
            .get(exclude_var)
            .ok_or_else(|| undeclared_var_err(exclude_var))?;
        let other_f64 = other_val.as_f64();
        let other_formatted = format_clean_f64(other_f64);

        let span = high - low;
        let step = if span >= 1.0 {
            0.01
        } else if span >= 0.01 {
            0.001
        } else {
            0.0001
        };
        let scale = 1.0 / step;
        let quantize = |raw: f64| ((raw * scale).round() / scale).clamp(low, high);
        let is_distinct = |cand: f64| {
            (low..=high).contains(&cand)
                && (cand - other_f64).abs() > 1e-9
                && format_clean_f64(cand) != other_formatted
        };

        let steps = ((high - low) / step).floor() as u64;
        let mut chosen = None;
        for _ in 0..32 {
            let idx = if steps == 0 {
                0
            } else {
                rng.next_u64() % (steps + 1)
            };
            let cand = quantize(low + (idx as f64) * step);
            if is_distinct(cand) {
                chosen = Some(cand);
                break;
            }
        }

        if chosen.is_none() {
            for cand in [
                quantize(other_f64 + step),
                quantize(other_f64 - step),
                quantize(low),
                quantize(high),
                quantize(0.5 * (low + high)),
                low,
                high,
            ] {
                if is_distinct(cand) {
                    chosen = Some(cand);
                    break;
                }
            }
        }

        let Some(val) = chosen else {
            return Err(StepError::InvalidParameter(format!(
                "impossible distinct float variable range for `${name}`: [{}..{}] contains no value distinct from `${exclude_var}` ({other_val})",
                format_clean_f64(low),
                format_clean_f64(high),
            )));
        };

        rng.record_param(format!("var.{name}"), format!("{val:.4}"));
        let range = format!(
            "[{}..{}, != ${exclude_var} ({other_val})]",
            format_clean_f64(low),
            format_clean_f64(high)
        );
        self.values.insert(name.to_string(), VarValue::Float(val));
        self.bounds.insert(name.to_string(), range.clone());
        Ok((val, range))
    }

    /// Declares an integer variable drawn deterministically in `[low, high]` (inclusive) via `rng`
    /// that is guaranteed not equal to an already-declared variable `$exclude_var`.
    ///
    /// Retries via `rng` and falls back to a deterministic shift within `[low, high]` if needed.
    /// Fails with [`StepError::MissingState`] if `$exclude_var` is undeclared and
    /// [`StepError::InvalidParameter`] if `[low, high]` contains no integer distinct from
    /// `$exclude_var`.
    pub fn declare_int_distinct(
        &mut self,
        name: &str,
        low: i64,
        high: i64,
        exclude_var: &str,
        rng: &mut GenCtx,
    ) -> Result<(i64, String), StepError> {
        if !is_valid_var_name(name) {
            return Err(StepError::InvalidParameter(format!(
                "invalid scenario variable name `{name}` (must match `^[a-z][a-z0-9_]*$`)"
            )));
        }
        if self.values.contains_key(name) {
            return Err(StepError::InvalidParameter(format!(
                "duplicate scenario variable declaration `${name}` (variable shadowing is forbidden)"
            )));
        }
        if low > high {
            return Err(StepError::InvalidParameter(format!(
                "invalid integer variable range for `${name}`: expected low <= high, got [{low}..{high}]"
            )));
        }
        let other_val = self
            .get(exclude_var)
            .ok_or_else(|| undeclared_var_err(exclude_var))?;
        let excluded_int: Option<i64> = match other_val {
            VarValue::Int(v) => Some(v),
            VarValue::Float(v) => {
                if v.fract() == 0.0 && v >= (low as f64) && v <= (high as f64) {
                    Some(v as i64)
                } else {
                    None
                }
            }
        };

        if let Some(ex) = excluded_int
            && low == high
            && low == ex
        {
            return Err(StepError::InvalidParameter(format!(
                "impossible distinct integer variable range for `${name}`: [{low}..{high}] contains no integer distinct from `${exclude_var}` ({other_val})"
            )));
        }

        let span = high.abs_diff(low);
        let mut chosen = None;
        for _ in 0..32 {
            let cand = if span == u64::MAX {
                rng.next_u64() as i64
            } else {
                let offset = rng.next_u64() % (span + 1);
                low.wrapping_add_unsigned(offset)
            };
            if excluded_int != Some(cand) {
                chosen = Some(cand);
                break;
            }
        }

        let val = match chosen {
            Some(v) => v,
            None => match excluded_int {
                Some(ex) if ex < high => ex + 1,
                Some(ex) if ex > low => ex - 1,
                _ => low,
            },
        };

        rng.record_param(format!("var.{name}"), val.to_string());
        let range = format!("[{low}..{high}, != ${exclude_var} ({other_val})]");
        self.values.insert(name.to_string(), VarValue::Int(val));
        self.bounds.insert(name.to_string(), range.clone());
        Ok((val, range))
    }

    /// Directly inserts a variable value (intended for unit tests and snapshot restoration).
    pub fn insert_fixed(
        &mut self,
        name: impl Into<String>,
        value: VarValue,
        range: impl Into<String>,
    ) -> Result<(), StepError> {
        let name = name.into();
        if !is_valid_var_name(&name) {
            return Err(StepError::InvalidParameter(format!(
                "invalid scenario variable name `{name}`"
            )));
        }
        if self.values.contains_key(&name) {
            return Err(StepError::InvalidParameter(format!(
                "duplicate scenario variable declaration `${name}`"
            )));
        }
        self.values.insert(name.clone(), value);
        self.bounds.insert(name, range.into());
        Ok(())
    }

    /// Looks up a declared scenario variable by name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<VarValue> {
        self.values.get(name).copied()
    }

    /// Returns the numeric `f64` value of `name`, or [`StepError::MissingState`] if undeclared.
    pub fn get_f64(&self, name: &str) -> Result<f64, StepError> {
        self.get(name)
            .map(VarValue::as_f64)
            .ok_or_else(|| undeclared_var_err(name))
    }

    /// Returns the exact `i64` value of `name`, failing if undeclared or non-integer.
    pub fn get_i64(&self, name: &str) -> Result<i64, StepError> {
        match self.get(name) {
            Some(VarValue::Int(v)) => Ok(v),
            Some(VarValue::Float(v)) => Err(StepError::InvalidParameter(format!(
                "scenario variable `${name}` is a float ({}), expected an integer",
                format_clean_f64(v)
            ))),
            None => Err(undeclared_var_err(name)),
        }
    }

    /// Returns the declared range string for `name`, if present.
    #[must_use]
    pub fn range_of(&self, name: &str) -> Option<&str> {
        self.bounds.get(name).map(String::as_str)
    }

    /// Returns the number of declared variables.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns `true` if no variables have been declared.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Iterates over all declared `(name, value, range)` tuples in deterministic sorted order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, VarValue, Option<&str>)> {
        self.values
            .iter()
            .map(|(k, &v)| (k.as_str(), v, self.bounds.get(k).map(String::as_str)))
    }
}

fn undeclared_var_err(name: &str) -> StepError {
    StepError::MissingState(format!(
        "undeclared scenario variable `${name}`; declare it first with `Given a variable \"{name}\" with an arbitrary value|integer between <low> and <high>`"
    ))
}

/// Parsed form of a canonical `Given a variable "..." ...` declaration step.
#[derive(Debug, Clone, PartialEq)]
pub enum VarDecl {
    Float {
        name: String,
        low: f64,
        high: f64,
        not_equal_to: Option<String>,
    },
    Int {
        name: String,
        low: i64,
        high: i64,
        not_equal_to: Option<String>,
    },
}

impl VarDecl {
    /// Returns the declared variable name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Float { name, .. } | Self::Int { name, .. } => name.as_str(),
        }
    }

    /// Returns the excluded variable name if declared with `that is not equal to $<other>`.
    #[must_use]
    pub fn not_equal_to(&self) -> Option<&str> {
        match self {
            Self::Float { not_equal_to, .. } | Self::Int { not_equal_to, .. } => {
                not_equal_to.as_deref()
            }
        }
    }
}

fn split_distinct_suffix(s: &str) -> Option<(&str, Option<String>)> {
    if let Some((range_part, other_part)) = s.split_once(" that is not equal to ") {
        let other_name = other_part.trim().strip_prefix('$')?;
        if !is_valid_var_name(other_name) {
            return None;
        }
        Some((range_part, Some(other_name.to_string())))
    } else {
        Some((s, None))
    }
}

/// Parses a normalized or raw `Given` step matching any canonical variable declaration syntax:
/// - `a variable "<name>" with an arbitrary value between <low> and <high>`
/// - `a variable "<name>" with an arbitrary value between <low> and <high> that is not equal to $<other>`
/// - `a variable "<name>" with an arbitrary integer between <low> and <high>`
/// - `a variable "<name>" with an arbitrary integer between <low> and <high> that is not equal to $<other>`
#[must_use]
pub fn parse_var_decl_step(text: &str) -> Option<VarDecl> {
    let norm = normalize_step_text(text);
    let rest = norm.strip_prefix("a variable \"")?;
    let end_quote = rest.find('"')?;
    let name = &rest[..end_quote];
    if !is_valid_var_name(name) {
        return None;
    }
    let after_name = &rest[end_quote + 1..];

    if let Some(tail) = after_name.strip_prefix(" with an arbitrary value between ") {
        let (range_part, not_equal_to) = split_distinct_suffix(tail)?;
        let (low_s, high_s) = range_part.split_once(" and ")?;
        let low = low_s.trim().parse::<f64>().ok()?;
        let high = high_s.trim().parse::<f64>().ok()?;
        if !low.is_finite() || !high.is_finite() {
            return None;
        }
        return Some(VarDecl::Float {
            name: name.to_string(),
            low,
            high,
            not_equal_to,
        });
    }

    if let Some(tail) = after_name.strip_prefix(" with an arbitrary integer between ") {
        let (range_part, not_equal_to) = split_distinct_suffix(tail)?;
        let (low_s, high_s) = range_part.split_once(" and ")?;
        let low = low_s.trim().parse::<i64>().ok()?;
        let high = high_s.trim().parse::<i64>().ok()?;
        return Some(VarDecl::Int {
            name: name.to_string(),
            low,
            high,
            not_equal_to,
        });
    }

    None
}

/// Executes a parsed [`VarDecl`] against `world`, drawing via `world.rng`, storing in
/// `world.vars`, and recording a [`crate::trace::ValueLogEntry::VarAssigned`] entry.
pub fn execute_var_decl(world: &mut BddWorld, decl: &VarDecl) -> Result<(), StepError> {
    match decl {
        VarDecl::Float {
            name,
            low,
            high,
            not_equal_to: None,
        } => {
            let (val, range) = world
                .vars
                .declare_float(name, *low, *high, &mut world.rng)?;
            world.record_var(name.clone(), format_clean_f64(val), range);
            Ok(())
        }
        VarDecl::Float {
            name,
            low,
            high,
            not_equal_to: Some(other),
        } => {
            let (val, range) =
                world
                    .vars
                    .declare_float_distinct(name, *low, *high, other, &mut world.rng)?;
            world.record_var(name.clone(), format_clean_f64(val), range);
            Ok(())
        }
        VarDecl::Int {
            name,
            low,
            high,
            not_equal_to: None,
        } => {
            let (val, range) = world.vars.declare_int(name, *low, *high, &mut world.rng)?;
            world.record_var(name.clone(), val.to_string(), range);
            Ok(())
        }
        VarDecl::Int {
            name,
            low,
            high,
            not_equal_to: Some(other),
        } => {
            let (val, range) =
                world
                    .vars
                    .declare_int_distinct(name, *low, *high, other, &mut world.rng)?;
            world.record_var(name.clone(), val.to_string(), range);
            Ok(())
        }
    }
}

/// Registers the built-in `Given a variable ...` handlers in `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.register_builtin_var_steps();
}

/// Interpolates `$<name>` references and safe `$(<expr>)` arithmetic expressions in `raw_text`
/// against `vars`.
///
/// Leaves literal `$` characters that are not followed by `(` or an ASCII lowercase variable name
/// untouched. Fails with [`StepError::MissingState`] on any undeclared variable and
/// [`StepError::InvalidParameter`] on malformed arithmetic, division by zero, or non-finite values.
pub fn interpolate_step_text(raw_text: &str, vars: &ScenarioVars) -> Result<String, StepError> {
    if !raw_text.contains('$') {
        return Ok(raw_text.to_string());
    }

    let bytes = raw_text.as_bytes();
    let mut out = String::with_capacity(raw_text.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'$' {
            if bytes.get(i + 1) == Some(&b'(') {
                let close = find_matching_paren(raw_text, i + 1).ok_or_else(|| {
                    StepError::InvalidParameter(format!(
                        "unclosed `$(` arithmetic expression in step `{raw_text}`"
                    ))
                })?;
                let expr_src = &raw_text[i + 2..close];
                let val = eval_var_expr(expr_src, vars)?;
                out.push_str(&val.to_string());
                i = close + 1;
                continue;
            }
            if bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase) {
                let start = i + 1;
                let mut end = start + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_lowercase()
                        || bytes[end].is_ascii_digit()
                        || bytes[end] == b'_')
                {
                    end += 1;
                }
                let name = &raw_text[start..end];
                let val = vars.get(name).ok_or_else(|| undeclared_var_err(name))?;
                out.push_str(&val.to_string());
                i = end;
                continue;
            }
        }
        let Some(ch) = raw_text[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    Ok(out)
}

/// Statically extracts every scenario variable name referenced via `$<name>` or inside `$(<expr>)`
/// in `step_text`. Used by compile-time/static honesty guards (`all_scenario_variables_declared`).
pub fn extract_var_references(step_text: &str) -> Result<Vec<String>, String> {
    let mut refs = Vec::new();
    let bytes = step_text.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'$' {
            if bytes.get(i + 1) == Some(&b'(') {
                let close = find_matching_paren(step_text, i + 1)
                    .ok_or_else(|| format!("unclosed `$(` expression in step `{step_text}`"))?;
                let expr_src = &step_text[i + 2..close];
                extract_expr_var_refs(expr_src, &mut refs)?;
                i = close + 1;
                continue;
            }
            if bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase) {
                let start = i + 1;
                let mut end = start + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_lowercase()
                        || bytes[end].is_ascii_digit()
                        || bytes[end] == b'_')
                {
                    end += 1;
                }
                refs.push(step_text[start..end].to_string());
                i = end;
                continue;
            }
        }
        let Some(ch) = step_text[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();
    }

    Ok(refs)
}

/// Finds the matching `')'` for `'('` at `open_idx` (supporting nested parentheses).
pub(crate) fn find_matching_paren(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// ── Safe Recursive-Descent Arithmetic Evaluator ──────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum ExprTok {
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
    IntLit(i64),
    FloatLit(f64),
    Var(String),
}

fn tokenize_expr(expr: &str) -> Result<Vec<ExprTok>, StepError> {
    let bytes = expr.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                toks.push(ExprTok::Plus);
                i += 1;
            }
            b'-' => {
                toks.push(ExprTok::Minus);
                i += 1;
            }
            b'*' => {
                toks.push(ExprTok::Star);
                i += 1;
            }
            b'/' => {
                toks.push(ExprTok::Slash);
                i += 1;
            }
            b'(' => {
                toks.push(ExprTok::LParen);
                i += 1;
            }
            b')' => {
                toks.push(ExprTok::RParen);
                i += 1;
            }
            b'0'..=b'9' => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let mut is_float = false;
                if i < bytes.len() && bytes[i] == b'.' {
                    is_float = true;
                    i += 1;
                    let frac_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == frac_start {
                        return Err(StepError::InvalidParameter(format!(
                            "malformed numeric literal in `$( {expr} )`"
                        )));
                    }
                }
                let raw = &expr[start..i];
                if is_float {
                    let v = raw.parse::<f64>().map_err(|_| {
                        StepError::InvalidParameter(format!(
                            "invalid float literal `{raw}` in `$( {expr} )`"
                        ))
                    })?;
                    if !v.is_finite() {
                        return Err(StepError::InvalidParameter(format!(
                            "non-finite literal `{raw}` in `$( {expr} )`"
                        )));
                    }
                    toks.push(ExprTok::FloatLit(v));
                } else {
                    let v = raw.parse::<i64>().map_err(|_| {
                        StepError::InvalidParameter(format!(
                            "invalid integer literal `{raw}` in `$( {expr} )`"
                        ))
                    })?;
                    toks.push(ExprTok::IntLit(v));
                }
            }
            b'$' | b'a'..=b'z' => {
                if b == b'$' {
                    i += 1;
                }
                if i >= bytes.len() || !bytes[i].is_ascii_lowercase() {
                    return Err(StepError::InvalidParameter(format!(
                        "expected variable name after `$` in `$( {expr} )`"
                    )));
                }
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_lowercase()
                        || bytes[i].is_ascii_digit()
                        || bytes[i] == b'_')
                {
                    i += 1;
                }
                toks.push(ExprTok::Var(expr[start..i].to_string()));
            }
            _ => {
                return Err(StepError::InvalidParameter(format!(
                    "unexpected character `{}` in arithmetic expression `$( {expr} )`",
                    expr[i..].chars().next().unwrap_or('?')
                )));
            }
        }
    }

    if toks.is_empty() {
        return Err(StepError::InvalidParameter(
            "empty `$( )` arithmetic expression".to_string(),
        ));
    }
    Ok(toks)
}

fn extract_expr_var_refs(expr: &str, out: &mut Vec<String>) -> Result<(), String> {
    let toks = tokenize_expr(expr).map_err(|e| e.to_string())?;
    for tok in &toks {
        if let ExprTok::Var(name) = tok {
            out.push(name.clone());
        }
    }
    // Also validate grammar structure statically using dummy 1.0 values.
    let mut dummy = ScenarioVars::new();
    for tok in &toks {
        if let ExprTok::Var(name) = tok
            && dummy.get(name).is_none()
        {
            let _ = dummy.insert_fixed(name.clone(), VarValue::Float(1.0), "[static]");
        }
    }
    let mut parser = ExprParser {
        toks: &toks,
        pos: 0,
        vars: &dummy,
        raw: expr,
    };
    let _ = parser.parse_expr().map_err(|e| e.to_string())?;
    if parser.pos != toks.len() {
        return Err(format!(
            "unexpected trailing token in arithmetic expression `$( {expr} )`"
        ));
    }
    Ok(())
}

/// Evaluates a safe arithmetic expression (`+`, `-`, `*`, `/`, unary `-`/`+`, parentheses, numeric
/// literals, and declared variable names with optional leading `$`) against `vars`.
pub fn eval_var_expr(expr: &str, vars: &ScenarioVars) -> Result<VarValue, StepError> {
    let toks = tokenize_expr(expr)?;
    let mut parser = ExprParser {
        toks: &toks,
        pos: 0,
        vars,
        raw: expr,
    };
    let val = parser.parse_expr()?;
    if parser.pos != toks.len() {
        return Err(StepError::InvalidParameter(format!(
            "unexpected trailing tokens in arithmetic expression `$( {expr} )`"
        )));
    }
    match val {
        VarValue::Float(v) if !v.is_finite() => Err(StepError::InvalidParameter(format!(
            "arithmetic expression `$( {expr} )` produced non-finite value"
        ))),
        other => Ok(other),
    }
}

struct ExprParser<'a> {
    toks: &'a [ExprTok],
    pos: usize,
    vars: &'a ScenarioVars,
    raw: &'a str,
}

impl ExprParser<'_> {
    fn peek(&self) -> Option<&ExprTok> {
        self.toks.get(self.pos)
    }

    fn parse_expr(&mut self) -> Result<VarValue, StepError> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek().cloned() {
            match op {
                ExprTok::Plus => {
                    self.pos += 1;
                    let rhs = self.parse_term()?;
                    lhs = match (lhs, rhs) {
                        (VarValue::Int(a), VarValue::Int(b)) => match a.checked_add(b) {
                            Some(s) => VarValue::Int(s),
                            None => VarValue::Float((a as f64) + (b as f64)),
                        },
                        (a, b) => VarValue::Float(a.as_f64() + b.as_f64()),
                    };
                }
                ExprTok::Minus => {
                    self.pos += 1;
                    let rhs = self.parse_term()?;
                    lhs = match (lhs, rhs) {
                        (VarValue::Int(a), VarValue::Int(b)) => match a.checked_sub(b) {
                            Some(d) => VarValue::Int(d),
                            None => VarValue::Float((a as f64) - (b as f64)),
                        },
                        (a, b) => VarValue::Float(a.as_f64() - b.as_f64()),
                    };
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<VarValue, StepError> {
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek().cloned() {
            match op {
                ExprTok::Star => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    lhs = match (lhs, rhs) {
                        (VarValue::Int(a), VarValue::Int(b)) => match a.checked_mul(b) {
                            Some(p) => VarValue::Int(p),
                            None => VarValue::Float((a as f64) * (b as f64)),
                        },
                        (a, b) => VarValue::Float(a.as_f64() * b.as_f64()),
                    };
                }
                ExprTok::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    let denom = rhs.as_f64();
                    if denom == 0.0 || !denom.is_finite() {
                        return Err(StepError::InvalidParameter(format!(
                            "division by zero in arithmetic expression `$( {} )`",
                            self.raw
                        )));
                    }
                    let q = lhs.as_f64() / denom;
                    if !q.is_finite() {
                        return Err(StepError::InvalidParameter(format!(
                            "non-finite division result in `$( {} )`",
                            self.raw
                        )));
                    }
                    lhs = VarValue::Float(q);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<VarValue, StepError> {
        match self.peek() {
            Some(ExprTok::Minus) => {
                self.pos += 1;
                let inner = self.parse_unary()?;
                Ok(match inner {
                    VarValue::Int(v) => match v.checked_neg() {
                        Some(neg) => VarValue::Int(neg),
                        None => VarValue::Float(-(v as f64)),
                    },
                    VarValue::Float(v) => VarValue::Float(-v),
                })
            }
            Some(ExprTok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<VarValue, StepError> {
        let Some(tok) = self.peek().cloned() else {
            return Err(StepError::InvalidParameter(format!(
                "unexpected end of arithmetic expression `$( {} )`",
                self.raw
            )));
        };
        self.pos += 1;
        match tok {
            ExprTok::IntLit(v) => Ok(VarValue::Int(v)),
            ExprTok::FloatLit(v) => Ok(VarValue::Float(v)),
            ExprTok::Var(name) => self
                .vars
                .get(&name)
                .ok_or_else(|| undeclared_var_err(&name)),
            ExprTok::LParen => {
                let inner = self.parse_expr()?;
                match self.peek() {
                    Some(ExprTok::RParen) => {
                        self.pos += 1;
                        Ok(inner)
                    }
                    _ => Err(StepError::InvalidParameter(format!(
                        "missing closing `)` in arithmetic expression `$( {} )`",
                        self.raw
                    ))),
                }
            }
            other => Err(StepError::InvalidParameter(format!(
                "unexpected token `{other:?}` in arithmetic expression `$( {} )`",
                self.raw
            ))),
        }
    }
}
