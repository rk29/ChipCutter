//! Zero-dependency pure-Rust typed parameterized BDD step template engine.
//!
//! Supports strictly typed integer counts (`usize`, `u32`, `i32`), scenario-variable-backed
//! numeric placeholders (`VarNum`, `VarInt`), closed-set domain enums implementing [`StepParam`],
//! and lightweight inline optional plural `(s)` suffixes while mechanically rejecting
//! unconstrained string (`str`/`string`/`text`) and floating-point (`f32`/`f64`/`float`)
//! wildcards per the behavior testing rules (`behavior/RULES.md`).

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use thiserror::Error;

use crate::{registry::StepError, vars::find_matching_paren};

/// Placeholder type names explicitly banned by the behavior testing rules (no arbitrary string or
/// float wildcards in Gherkin).
const DISALLOWED_PARAM_TYPES: &[&str] = &["str", "string", "text", "f32", "f64", "float"];

/// Built-in integer placeholder type names.
const BUILTIN_INT_TYPES: &[&str] = &["usize", "u32", "i32"];

/// Built-in scenario-variable-backed numeric placeholder type names (case-insensitive check).
const BUILTIN_VAR_TYPES_LOWER: &[&str] = &["varnum", "varint"];

/// Upper bound on DFS states explored per direction during static template-vs-template witness
/// generation so adversarial templates can never cause combinatorial blowups.
const MAX_WITNESS_VISITS: usize = 4096;

/// Normalizes outer whitespace and collapses internal runs of ASCII whitespace to a single `' '`.
#[must_use]
pub fn normalize_step_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for ch in text.trim().chars() {
        if ch.is_ascii_whitespace() {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

/// Zero-allocation fast path for [`normalize_step_text`] when `text` is already normalized.
#[must_use]
pub fn normalize_step_text_cow(text: &str) -> Cow<'_, str> {
    let trimmed = text.trim();
    if trimmed.len() == text.len() && is_normalized_internal_ws(trimmed) {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(normalize_step_text(text))
    }
}

fn is_normalized_internal_ws(s: &str) -> bool {
    let mut prev_space = false;
    for ch in s.chars() {
        if ch == ' ' {
            if prev_space {
                return false;
            }
            prev_space = true;
        } else if ch.is_ascii_whitespace() {
            return false;
        } else {
            prev_space = false;
        }
    }
    true
}

/// Returns `true` iff `token` is a strict `kebab-case` identifier matching `^[a-z0-9]+(-[a-z0-9]+)*$`.
///
/// Rejects empty strings, whitespace, uppercase ASCII letters, underscores, punctuation,
/// leading/trailing hyphens, and consecutive `--` separators.
#[must_use]
pub fn is_valid_kebab_case(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let bytes = token.as_bytes();
    if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    let mut prev_hyphen = false;
    for &b in bytes {
        if b == b'-' {
            if prev_hyphen {
                return false;
            }
            prev_hyphen = true;
        } else if b.is_ascii_lowercase() || b.is_ascii_digit() {
            prev_hyphen = false;
        } else {
            return false;
        }
    }
    true
}

/// Closed-set domain enum usable as a typed `{name:TYPE_NAME}` placeholder in BDD step templates.
///
/// Value-discipline guardrail (per `behavior/RULES.md`): only finite, enumerated equivalence-class
/// tokens in strict `kebab-case` (`^[a-z0-9]+(-[a-z0-9]+)*$`) may implement `StepParam`;
/// unconstrained string and floating-point wildcards are deliberately forbidden.
pub trait StepParam: Sized + Copy + 'static {
    /// Canonical type name referenced in template placeholders (e.g. `"SimDiagnosticKind"`).
    const TYPE_NAME: &'static str;
    /// Complete finite set of exact lowercase ASCII `kebab-case` Gherkin tokens accepted by this
    /// parameter type.
    const VARIANTS: &'static [&'static str];
    /// Parses a matched Gherkin token into the strongly-typed enum variant.
    fn parse(token: &str) -> Option<Self>;
}

/// Registered metadata for a validated closed-set [`StepParam`] type.
#[derive(Debug, Clone)]
pub struct ParamTypeSpec {
    pub type_name: &'static str,
    pub variants: &'static [&'static str],
    /// Variants sorted longest-first (tie-broken lexicographically) for deterministic greedy
    /// matching of variants that share a prefix.
    pub(crate) variants_longest_first: Vec<&'static str>,
}

/// Error returned when parsing a parameterized step template or validating a [`StepParam`] type.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StepTemplateError {
    #[error("step template must not be empty")]
    EmptyTemplate,

    #[error("malformed braces in template `{template}`: {detail}")]
    MalformedBraces { template: String, detail: String },

    #[error(
        "malformed placeholder `{{{raw}}}` in template `{template}` (expected `{{name:type}}`)"
    )]
    MalformedPlaceholder { template: String, raw: String },

    #[error("placeholder name must not be empty in template `{template}`")]
    EmptyPlaceholderName { template: String },

    #[error(
        "invalid placeholder name `{name}` in template `{template}` (must match `[a-z][a-z0-9_]*`)"
    )]
    InvalidPlaceholderName { template: String, name: String },

    #[error("duplicate placeholder name `{name}` in template `{template}`")]
    DuplicatePlaceholderName { template: String, name: String },

    #[error(
        "disallowed placeholder type `{param_type}` in template `{template}` (behavior testing rules forbid unconstrained string/float wildcards; use `usize`/`u32`/`i32`, `VarNum`/`VarInt`, or a closed-set `StepParam` enum)"
    )]
    DisallowedParamType {
        template: String,
        param_type: String,
    },

    #[error(
        "invalid placeholder type name `{param_type}` in template `{template}` (must match `[A-Za-z][A-Za-z0-9_]*`)"
    )]
    InvalidParamTypeName {
        template: String,
        param_type: String,
    },

    #[error(
        "unknown placeholder type `{param_type}` in template `{template}` (register it via `StepRegistry::register_param::<E>()`)"
    )]
    UnknownParamType {
        template: String,
        param_type: String,
    },

    #[error(
        "adjacent unseparated placeholders `{{{first}}}` and `{{{second}}}` in template `{template}`"
    )]
    AdjacentPlaceholders {
        template: String,
        first: String,
        second: String,
    },

    #[error(
        "invalid optional plural suffix `(s)` at byte {position} in template `{template}` (must immediately follow an ASCII letter and end at a word boundary)"
    )]
    InvalidPluralSuffix { template: String, position: usize },

    #[error("invalid StepParam `{type_name}`: {detail}")]
    InvalidParamSpec { type_name: String, detail: String },

    #[error(
        "invalid kebab-case variant `{variant}` in StepParam `{type_name}` (expected `^[a-z0-9]+(-[a-z0-9]+)*$`)"
    )]
    InvalidKebabCaseVariant { type_name: String, variant: String },

    #[error("conflicting StepParam registration for type name `{type_name}`")]
    ConflictingParamType { type_name: String },

    #[error(
        "single-parameter template `{template}` does not match expected type `{expected_type}`: {detail}"
    )]
    SingleParamMismatch {
        template: String,
        expected_type: String,
        detail: String,
    },
}

/// Validates a [`StepParam`] implementation and builds its [`ParamTypeSpec`], unconditionally
/// enforcing strict `kebab-case` (`^[a-z0-9]+(-[a-z0-9]+)*$`) on every variant.
pub fn validate_param_type_spec<E: StepParam>() -> Result<ParamTypeSpec, StepTemplateError> {
    let type_name = E::TYPE_NAME;
    if !is_valid_type_ident(type_name) {
        return Err(StepTemplateError::InvalidParamSpec {
            type_name: type_name.to_string(),
            detail: "TYPE_NAME must match `[A-Za-z][A-Za-z0-9_]*`".to_string(),
        });
    }
    let lowered = type_name.to_ascii_lowercase();
    if DISALLOWED_PARAM_TYPES.contains(&lowered.as_str())
        || BUILTIN_INT_TYPES.contains(&lowered.as_str())
        || BUILTIN_VAR_TYPES_LOWER.contains(&lowered.as_str())
    {
        return Err(StepTemplateError::InvalidParamSpec {
            type_name: type_name.to_string(),
            detail: format!("TYPE_NAME `{type_name}` collides with a built-in or disallowed type"),
        });
    }
    if E::VARIANTS.is_empty() {
        return Err(StepTemplateError::InvalidParamSpec {
            type_name: type_name.to_string(),
            detail: "VARIANTS must not be empty".to_string(),
        });
    }

    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for &variant in E::VARIANTS {
        if variant.is_empty() {
            return Err(StepTemplateError::InvalidParamSpec {
                type_name: type_name.to_string(),
                detail: "VARIANTS contains an empty string".to_string(),
            });
        }
        if normalize_step_text(variant) != variant {
            return Err(StepTemplateError::InvalidParamSpec {
                type_name: type_name.to_string(),
                detail: format!(
                    "variant `{variant}` must be trimmed with single internal ASCII spaces"
                ),
            });
        }
        if !is_valid_kebab_case(variant) {
            return Err(StepTemplateError::InvalidKebabCaseVariant {
                type_name: type_name.to_string(),
                variant: variant.to_string(),
            });
        }
        if !seen.insert(variant) {
            return Err(StepTemplateError::InvalidParamSpec {
                type_name: type_name.to_string(),
                detail: format!("duplicate variant `{variant}`"),
            });
        }
        if E::parse(variant).is_none() {
            return Err(StepTemplateError::InvalidParamSpec {
                type_name: type_name.to_string(),
                detail: format!("`parse(\"{variant}\")` returned `None`"),
            });
        }
    }

    let mut variants_longest_first: Vec<&'static str> = E::VARIANTS.to_vec();
    variants_longest_first.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));

    Ok(ParamTypeSpec {
        type_name,
        variants: E::VARIANTS,
        variants_longest_first,
    })
}

/// Placeholder parameter type supported by [`CompiledTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamType {
    Usize,
    U32,
    I32,
    VarNum,
    VarInt,
    Enum(String),
}

impl ParamType {
    /// Returns the canonical type name as written in `{name:type}`.
    #[must_use]
    pub fn type_name(&self) -> &str {
        match self {
            Self::Usize => "usize",
            Self::U32 => "u32",
            Self::I32 => "i32",
            Self::VarNum => "VarNum",
            Self::VarInt => "VarInt",
            Self::Enum(name) => name.as_str(),
        }
    }
}

/// Parsed `{name:type}` placeholder inside a [`CompiledTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceholderSpec {
    pub name: String,
    pub param_type: ParamType,
}

/// Single compiled segment of a parameterized step template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateSegment {
    /// Exact literal text (always non-empty).
    Literal(String),
    /// Optional plural `'s'` suffix immediately following an ASCII alphabetic stem, matching `""`
    /// or `"s"` at a word boundary.
    OptionalPluralS,
    /// Typed `{name:type}` placeholder.
    Placeholder(PlaceholderSpec),
}

/// Parsed typed value stored inside [`StepArgs`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ParsedArg {
    Usize(usize),
    U32(u32),
    I32(i32),
    /// Concrete numeric value after variable interpolation (`Some(v)`), or uninterpolated
    /// symbolic `$var` / `$(expr)` token at static audit / step-stats time (`None`).
    VarNum(Option<f64>),
    /// Concrete integer value after variable interpolation (`Some(v)`), or uninterpolated
    /// symbolic `$var` / `$(expr)` token at static audit / step-stats time (`None`).
    VarInt(Option<i64>),
    Enum {
        type_name: String,
        variant: &'static str,
    },
}

/// Zero-panic typed arguments extracted when a [`CompiledTemplate`] matches a Gherkin step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepArgs {
    values: Vec<(String, ParsedArg)>,
}

impl StepArgs {
    /// Returns the number of extracted parameters.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns `true` if no parameters were extracted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Extracts a `usize` parameter by placeholder `name`.
    pub fn usize(&self, name: &str) -> Result<usize, StepError> {
        match self.lookup(name)? {
            ParsedArg::Usize(v) => Ok(*v),
            other => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` has type `{}`, expected `usize`",
                parsed_arg_type_name(other)
            ))),
        }
    }

    /// Extracts a `u32` parameter by placeholder `name`.
    pub fn u32(&self, name: &str) -> Result<u32, StepError> {
        match self.lookup(name)? {
            ParsedArg::U32(v) => Ok(*v),
            other => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` has type `{}`, expected `u32`",
                parsed_arg_type_name(other)
            ))),
        }
    }

    /// Extracts an `i32` parameter by placeholder `name`.
    pub fn i32(&self, name: &str) -> Result<i32, StepError> {
        match self.lookup(name)? {
            ParsedArg::I32(v) => Ok(*v),
            other => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` has type `{}`, expected `i32`",
                parsed_arg_type_name(other)
            ))),
        }
    }

    /// Extracts a resolved scenario-variable numeric (`f64`) parameter (`{name:VarNum}`).
    pub fn var_num(&self, name: &str) -> Result<f64, StepError> {
        match self.lookup(name)? {
            ParsedArg::VarNum(Some(v)) => Ok(*v),
            ParsedArg::VarNum(None) => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` is an uninterpolated symbolic variable expression"
            ))),
            other => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` has type `{}`, expected `VarNum`",
                parsed_arg_type_name(other)
            ))),
        }
    }

    /// Extracts a resolved scenario-variable integer (`i64`) parameter (`{name:VarInt}`).
    pub fn var_int(&self, name: &str) -> Result<i64, StepError> {
        match self.lookup(name)? {
            ParsedArg::VarInt(Some(v)) => Ok(*v),
            ParsedArg::VarInt(None) => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` is an uninterpolated symbolic variable expression"
            ))),
            other => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` has type `{}`, expected `VarInt`",
                parsed_arg_type_name(other)
            ))),
        }
    }

    /// Extracts a closed-set [`StepParam`] enum value by placeholder `name`.
    pub fn param<E: StepParam>(&self, name: &str) -> Result<E, StepError> {
        match self.lookup(name)? {
            ParsedArg::Enum { type_name, variant } => {
                if type_name != E::TYPE_NAME {
                    return Err(StepError::InvalidParameter(format!(
                        "parameter `{name}` has enum type `{type_name}`, expected `{}`",
                        E::TYPE_NAME
                    )));
                }
                E::parse(variant).ok_or_else(|| {
                    StepError::InvalidParameter(format!(
                        "failed to parse `{variant}` as `{}` for parameter `{name}`",
                        E::TYPE_NAME
                    ))
                })
            }
            other => Err(StepError::InvalidParameter(format!(
                "parameter `{name}` has type `{}`, expected `{}`",
                parsed_arg_type_name(other),
                E::TYPE_NAME
            ))),
        }
    }

    fn lookup(&self, name: &str) -> Result<&ParsedArg, StepError> {
        self.values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
            .ok_or_else(|| {
                StepError::InvalidParameter(format!("missing template parameter `{name}`"))
            })
    }

    /// Iterates over all matched closed-set enum `(type_name, variant)` pairs in this match.
    pub(crate) fn enum_matches(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.values.iter().filter_map(|(_, arg)| match arg {
            ParsedArg::Enum { type_name, variant } => Some((type_name.as_str(), *variant)),
            ParsedArg::Usize(_)
            | ParsedArg::U32(_)
            | ParsedArg::I32(_)
            | ParsedArg::VarNum(_)
            | ParsedArg::VarInt(_) => None,
        })
    }
}

fn parsed_arg_type_name(arg: &ParsedArg) -> &str {
    match arg {
        ParsedArg::Usize(_) => "usize",
        ParsedArg::U32(_) => "u32",
        ParsedArg::I32(_) => "i32",
        ParsedArg::VarNum(_) => "VarNum",
        ParsedArg::VarInt(_) => "VarInt",
        ParsedArg::Enum { type_name, .. } => type_name.as_str(),
    }
}

/// Compiled pure-Rust parameterized step template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledTemplate {
    raw: &'static str,
    segments: Vec<TemplateSegment>,
    placeholders: Vec<PlaceholderSpec>,
}

impl CompiledTemplate {
    /// Parses and compiles a parameterized step template string.
    pub fn parse(raw: &'static str) -> Result<Self, StepTemplateError> {
        let norm = normalize_step_text(raw);
        if norm.is_empty() {
            return Err(StepTemplateError::EmptyTemplate);
        }

        let bytes = norm.as_bytes();
        let mut segments: Vec<TemplateSegment> = Vec::new();
        let mut placeholders: Vec<PlaceholderSpec> = Vec::new();
        let mut seen_names: BTreeSet<String> = BTreeSet::new();
        let mut lit_buf = String::new();
        let mut i = 0;

        while i < bytes.len() {
            let b = bytes[i];
            if b == b'}' {
                return Err(StepTemplateError::MalformedBraces {
                    template: raw.to_string(),
                    detail: format!("unmatched `}}` at byte {i}"),
                });
            }
            if b == b'{' {
                flush_literal(&mut lit_buf, &mut segments);
                let close = find_closing_brace(&norm, i, raw)?;
                let inner = &norm[i + 1..close];
                let spec = parse_placeholder_spec(inner, raw, &mut seen_names)?;
                if let Some(TemplateSegment::Placeholder(prev)) = segments.last() {
                    return Err(StepTemplateError::AdjacentPlaceholders {
                        template: raw.to_string(),
                        first: format!("{}:{}", prev.name, prev.param_type.type_name()),
                        second: format!("{}:{}", spec.name, spec.param_type.type_name()),
                    });
                }
                placeholders.push(spec.clone());
                segments.push(TemplateSegment::Placeholder(spec));
                i = close + 1;
                continue;
            }
            if norm[i..].starts_with("(s)") {
                let preceded_by_ascii_letter = lit_buf
                    .chars()
                    .last()
                    .is_some_and(|ch| ch.is_ascii_alphabetic());
                let after = norm[i + 3..].chars().next();
                let followed_by_boundary =
                    after.is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '{');
                if !preceded_by_ascii_letter || !followed_by_boundary {
                    return Err(StepTemplateError::InvalidPluralSuffix {
                        template: raw.to_string(),
                        position: i,
                    });
                }
                flush_literal(&mut lit_buf, &mut segments);
                segments.push(TemplateSegment::OptionalPluralS);
                i += 3;
                continue;
            }

            let Some(ch) = norm[i..].chars().next() else {
                break;
            };
            lit_buf.push(ch);
            i += ch.len_utf8();
        }
        flush_literal(&mut lit_buf, &mut segments);

        Ok(Self {
            raw,
            segments,
            placeholders,
        })
    }

    /// Returns the original registered template string.
    #[must_use]
    pub const fn raw(&self) -> &'static str {
        self.raw
    }

    /// Returns the parsed placeholder specifications in left-to-right order.
    #[must_use]
    pub fn placeholders(&self) -> &[PlaceholderSpec] {
        &self.placeholders
    }

    /// Verifies that every closed-set enum placeholder in this template is registered in
    /// `param_types`.
    pub fn validate_types(
        &self,
        param_types: &BTreeMap<String, ParamTypeSpec>,
    ) -> Result<(), StepTemplateError> {
        for ph in &self.placeholders {
            if let ParamType::Enum(type_name) = &ph.param_type
                && !param_types.contains_key(type_name)
            {
                return Err(StepTemplateError::UnknownParamType {
                    template: self.raw.to_string(),
                    param_type: type_name.clone(),
                });
            }
        }
        Ok(())
    }

    /// Attempts to match `step_text` against this template, returning extracted [`StepArgs`] on
    /// match.
    #[must_use]
    pub fn match_text(
        &self,
        step_text: &str,
        param_types: &BTreeMap<String, ParamTypeSpec>,
    ) -> Option<StepArgs> {
        let norm = normalize_step_text_cow(step_text);
        let mut captures: Vec<(String, ParsedArg)> = Vec::with_capacity(self.placeholders.len());
        if self.match_from(0, 0, norm.as_ref(), param_types, &mut captures) {
            Some(StepArgs { values: captures })
        } else {
            None
        }
    }

    fn match_from(
        &self,
        seg_idx: usize,
        pos: usize,
        input: &str,
        param_types: &BTreeMap<String, ParamTypeSpec>,
        captures: &mut Vec<(String, ParsedArg)>,
    ) -> bool {
        let Some(seg) = self.segments.get(seg_idx) else {
            return pos == input.len();
        };
        let rest = &input[pos..];

        match seg {
            TemplateSegment::Literal(lit) => {
                if rest.starts_with(lit.as_str()) {
                    self.match_from(seg_idx + 1, pos + lit.len(), input, param_types, captures)
                } else {
                    false
                }
            }
            TemplateSegment::OptionalPluralS => {
                // Plural branch: match `'s'` only at a word boundary.
                if let Some(after_s_str) = rest.strip_prefix('s') {
                    let after_s = after_s_str.chars().next();
                    if after_s.is_none_or(|ch| !ch.is_ascii_alphanumeric())
                        && self.match_from(seg_idx + 1, pos + 1, input, param_types, captures)
                    {
                        return true;
                    }
                }
                // Singular branch: match `""` only at a word boundary.
                let next_ch = rest.chars().next();
                if next_ch.is_none_or(|ch| !ch.is_ascii_alphanumeric()) {
                    return self.match_from(seg_idx + 1, pos, input, param_types, captures);
                }
                false
            }
            TemplateSegment::Placeholder(spec) => match &spec.param_type {
                ParamType::Usize => {
                    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                    if digit_len == 0 {
                        return false;
                    }
                    let Ok(val) = rest[..digit_len].parse::<usize>() else {
                        return false;
                    };
                    captures.push((spec.name.clone(), ParsedArg::Usize(val)));
                    if self.match_from(seg_idx + 1, pos + digit_len, input, param_types, captures) {
                        true
                    } else {
                        captures.pop();
                        false
                    }
                }
                ParamType::U32 => {
                    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                    if digit_len == 0 {
                        return false;
                    }
                    let Ok(val) = rest[..digit_len].parse::<u32>() else {
                        return false;
                    };
                    captures.push((spec.name.clone(), ParsedArg::U32(val)));
                    if self.match_from(seg_idx + 1, pos + digit_len, input, param_types, captures) {
                        true
                    } else {
                        captures.pop();
                        false
                    }
                }
                ParamType::I32 => {
                    let sign_len = usize::from(rest.starts_with('-'));
                    let digit_len = rest[sign_len..]
                        .bytes()
                        .take_while(u8::is_ascii_digit)
                        .count();
                    if digit_len == 0 {
                        return false;
                    }
                    let tok_len = sign_len + digit_len;
                    let Ok(val) = rest[..tok_len].parse::<i32>() else {
                        return false;
                    };
                    captures.push((spec.name.clone(), ParsedArg::I32(val)));
                    if self.match_from(seg_idx + 1, pos + tok_len, input, param_types, captures) {
                        true
                    } else {
                        captures.pop();
                        false
                    }
                }
                ParamType::VarNum => {
                    let Some((tok_len, val)) = parse_var_num_token(rest) else {
                        return false;
                    };
                    captures.push((spec.name.clone(), ParsedArg::VarNum(val)));
                    if self.match_from(seg_idx + 1, pos + tok_len, input, param_types, captures) {
                        true
                    } else {
                        captures.pop();
                        false
                    }
                }
                ParamType::VarInt => {
                    let Some((tok_len, val)) = parse_var_int_token(rest) else {
                        return false;
                    };
                    captures.push((spec.name.clone(), ParsedArg::VarInt(val)));
                    if self.match_from(seg_idx + 1, pos + tok_len, input, param_types, captures) {
                        true
                    } else {
                        captures.pop();
                        false
                    }
                }
                ParamType::Enum(type_name) => {
                    let Some(param_spec) = param_types.get(type_name) else {
                        return false;
                    };
                    for &variant in &param_spec.variants_longest_first {
                        if rest.starts_with(variant) {
                            captures.push((
                                spec.name.clone(),
                                ParsedArg::Enum {
                                    type_name: type_name.clone(),
                                    variant,
                                },
                            ));
                            if self.match_from(
                                seg_idx + 1,
                                pos + variant.len(),
                                input,
                                param_types,
                                captures,
                            ) {
                                return true;
                            }
                            captures.pop();
                        }
                    }
                    false
                }
            },
        }
    }

    /// Returns `true` if `prefix` is a valid prefix of at least one string matched by `self`.
    /// Used to prune dead branches during static template-vs-template ambiguity detection.
    fn can_match_prefix(
        &self,
        prefix: &str,
        param_types: &BTreeMap<String, ParamTypeSpec>,
    ) -> bool {
        self.can_match_prefix_from(0, 0, prefix, param_types)
    }

    fn can_match_prefix_from(
        &self,
        seg_idx: usize,
        pos: usize,
        prefix: &str,
        param_types: &BTreeMap<String, ParamTypeSpec>,
    ) -> bool {
        if pos == prefix.len() {
            return true;
        }
        let Some(seg) = self.segments.get(seg_idx) else {
            return false;
        };
        let rest = &prefix[pos..];

        match seg {
            TemplateSegment::Literal(lit) => {
                if rest.len() <= lit.len() {
                    lit.starts_with(rest)
                } else if rest.starts_with(lit.as_str()) {
                    self.can_match_prefix_from(seg_idx + 1, pos + lit.len(), prefix, param_types)
                } else {
                    false
                }
            }
            TemplateSegment::OptionalPluralS => {
                if let Some(after_s_str) = rest.strip_prefix('s') {
                    if after_s_str.is_empty() {
                        return true;
                    }
                    if after_s_str
                        .chars()
                        .next()
                        .is_none_or(|ch| !ch.is_ascii_alphanumeric())
                        && self.can_match_prefix_from(seg_idx + 1, pos + 1, prefix, param_types)
                    {
                        return true;
                    }
                }
                if rest
                    .chars()
                    .next()
                    .is_none_or(|ch| !ch.is_ascii_alphanumeric())
                {
                    return self.can_match_prefix_from(seg_idx + 1, pos, prefix, param_types);
                }
                false
            }
            TemplateSegment::Placeholder(spec) => match &spec.param_type {
                ParamType::Usize => {
                    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                    if digit_len == 0 {
                        return false;
                    }
                    if digit_len == rest.len() {
                        return rest.parse::<usize>().is_ok();
                    }
                    rest[..digit_len].parse::<usize>().is_ok()
                        && self.can_match_prefix_from(
                            seg_idx + 1,
                            pos + digit_len,
                            prefix,
                            param_types,
                        )
                }
                ParamType::U32 => {
                    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                    if digit_len == 0 {
                        return false;
                    }
                    if digit_len == rest.len() {
                        return rest.parse::<u32>().is_ok();
                    }
                    rest[..digit_len].parse::<u32>().is_ok()
                        && self.can_match_prefix_from(
                            seg_idx + 1,
                            pos + digit_len,
                            prefix,
                            param_types,
                        )
                }
                ParamType::I32 => {
                    if rest == "-" {
                        return true;
                    }
                    let sign_len = usize::from(rest.starts_with('-'));
                    let digit_len = rest[sign_len..]
                        .bytes()
                        .take_while(u8::is_ascii_digit)
                        .count();
                    if digit_len == 0 {
                        return false;
                    }
                    let tok_len = sign_len + digit_len;
                    if tok_len == rest.len() {
                        return rest.parse::<i32>().is_ok();
                    }
                    rest[..tok_len].parse::<i32>().is_ok()
                        && self.can_match_prefix_from(
                            seg_idx + 1,
                            pos + tok_len,
                            prefix,
                            param_types,
                        )
                }
                ParamType::VarNum => {
                    if is_var_num_prefix_only(rest) {
                        return true;
                    }
                    let Some((tok_len, _)) = parse_var_num_token(rest) else {
                        return false;
                    };
                    if tok_len == rest.len() {
                        return true;
                    }
                    self.can_match_prefix_from(seg_idx + 1, pos + tok_len, prefix, param_types)
                }
                ParamType::VarInt => {
                    if is_var_int_prefix_only(rest) {
                        return true;
                    }
                    let Some((tok_len, _)) = parse_var_int_token(rest) else {
                        return false;
                    };
                    if tok_len == rest.len() {
                        return true;
                    }
                    self.can_match_prefix_from(seg_idx + 1, pos + tok_len, prefix, param_types)
                }
                ParamType::Enum(type_name) => {
                    let Some(param_spec) = param_types.get(type_name) else {
                        return false;
                    };
                    for &variant in &param_spec.variants_longest_first {
                        if rest.len() <= variant.len() {
                            if variant.starts_with(rest) {
                                return true;
                            }
                        } else if rest.starts_with(variant)
                            && self.can_match_prefix_from(
                                seg_idx + 1,
                                pos + variant.len(),
                                prefix,
                                param_types,
                            )
                        {
                            return true;
                        }
                    }
                    false
                }
            },
        }
    }

    fn leading_literal(&self) -> Option<&str> {
        match self.segments.first() {
            Some(TemplateSegment::Literal(lit)) => Some(lit.as_str()),
            _ => None,
        }
    }

    fn trailing_literal(&self) -> Option<&str> {
        match self.segments.last() {
            Some(TemplateSegment::Literal(lit)) => Some(lit.as_str()),
            _ => None,
        }
    }

    /// Harvests integer-like tokens embedded in this template's literal segments so cross-anchored
    /// numeric overlaps (e.g. `foo {a:usize} bar 42` vs `foo 99 bar {b:usize}`) are detected.
    fn embedded_int_tokens(&self) -> Vec<String> {
        let mut out: BTreeSet<String> = BTreeSet::new();
        for seg in &self.segments {
            let TemplateSegment::Literal(lit) = seg else {
                continue;
            };
            let bytes = lit.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i].is_ascii_digit()
                    || (bytes[i] == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
                {
                    let start = i;
                    if bytes[i] == b'-' {
                        i += 1;
                    }
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    out.insert(lit[start..i].to_string());
                } else {
                    i += 1;
                }
            }
        }
        out.into_iter().collect()
    }
}

/// Checks whether two [`CompiledTemplate`]s can match at least one common concrete Gherkin step
/// string, returning a deterministic colliding witness string if an overlap exists.
#[must_use]
pub fn find_template_overlap_witness(
    a: &CompiledTemplate,
    b: &CompiledTemplate,
    param_types: &BTreeMap<String, ParamTypeSpec>,
) -> Option<String> {
    // Fast O(1) prefix & suffix incompatibility pruning.
    if let (Some(pa), Some(pb)) = (a.leading_literal(), b.leading_literal())
        && !pa.starts_with(pb)
        && !pb.starts_with(pa)
    {
        return None;
    }
    if let (Some(sa), Some(sb)) = (a.trailing_literal(), b.trailing_literal())
        && !sa.ends_with(sb)
        && !sb.ends_with(sa)
    {
        return None;
    }

    if let Some(w) = find_directional_overlap(a, b, param_types) {
        return Some(w);
    }
    find_directional_overlap(b, a, param_types)
}

fn find_directional_overlap(
    src: &CompiledTemplate,
    dst: &CompiledTemplate,
    param_types: &BTreeMap<String, ParamTypeSpec>,
) -> Option<String> {
    let extra_ints = dst.embedded_int_tokens();
    let mut buf = String::new();
    let mut visits = 0usize;
    dfs_overlap(src, 0, dst, param_types, &extra_ints, &mut buf, &mut visits)
}

fn dfs_overlap(
    src: &CompiledTemplate,
    seg_idx: usize,
    dst: &CompiledTemplate,
    param_types: &BTreeMap<String, ParamTypeSpec>,
    extra_ints: &[String],
    buf: &mut String,
    visits: &mut usize,
) -> Option<String> {
    if *visits >= MAX_WITNESS_VISITS {
        return None;
    }
    *visits += 1;

    let Some(seg) = src.segments.get(seg_idx) else {
        if dst.match_text(buf, param_types).is_some() && src.match_text(buf, param_types).is_some()
        {
            return Some(buf.clone());
        }
        return None;
    };

    let saved_len = buf.len();
    match seg {
        TemplateSegment::Literal(lit) => {
            buf.push_str(lit);
            if dst.can_match_prefix(buf, param_types)
                && let Some(hit) =
                    dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
            {
                return Some(hit);
            }
            buf.truncate(saved_len);
        }
        TemplateSegment::OptionalPluralS => {
            for suffix in ["", "s"] {
                buf.push_str(suffix);
                if dst.can_match_prefix(buf, param_types)
                    && let Some(hit) =
                        dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
                {
                    return Some(hit);
                }
                buf.truncate(saved_len);
            }
        }
        TemplateSegment::Placeholder(spec) => match &spec.param_type {
            ParamType::Usize | ParamType::U32 => {
                let mut candidates: Vec<&str> = vec!["0", "1", "2"];
                for tok in extra_ints {
                    if !tok.starts_with('-') && !candidates.contains(&tok.as_str()) {
                        candidates.push(tok.as_str());
                    }
                }
                for cand in candidates {
                    buf.push_str(cand);
                    if dst.can_match_prefix(buf, param_types)
                        && let Some(hit) =
                            dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
                    {
                        return Some(hit);
                    }
                    buf.truncate(saved_len);
                }
            }
            ParamType::I32 => {
                let mut candidates: Vec<&str> = vec!["0", "1", "2", "-1"];
                for tok in extra_ints {
                    if tok.parse::<i32>().is_ok() && !candidates.contains(&tok.as_str()) {
                        candidates.push(tok.as_str());
                    }
                }
                for cand in candidates {
                    buf.push_str(cand);
                    if dst.can_match_prefix(buf, param_types)
                        && let Some(hit) =
                            dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
                    {
                        return Some(hit);
                    }
                    buf.truncate(saved_len);
                }
            }
            ParamType::VarNum => {
                let mut candidates: Vec<&str> = vec!["0", "1", "90", "-1", "1.5", "$v"];
                for tok in extra_ints {
                    if !candidates.contains(&tok.as_str()) {
                        candidates.push(tok.as_str());
                    }
                }
                for cand in candidates {
                    buf.push_str(cand);
                    if dst.can_match_prefix(buf, param_types)
                        && let Some(hit) =
                            dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
                    {
                        return Some(hit);
                    }
                    buf.truncate(saved_len);
                }
            }
            ParamType::VarInt => {
                let mut candidates: Vec<&str> = vec!["0", "1", "2", "-1", "$n"];
                for tok in extra_ints {
                    if tok.parse::<i64>().is_ok() && !candidates.contains(&tok.as_str()) {
                        candidates.push(tok.as_str());
                    }
                }
                for cand in candidates {
                    buf.push_str(cand);
                    if dst.can_match_prefix(buf, param_types)
                        && let Some(hit) =
                            dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
                    {
                        return Some(hit);
                    }
                    buf.truncate(saved_len);
                }
            }
            ParamType::Enum(type_name) => {
                let param_spec = param_types.get(type_name)?;
                for &variant in param_spec.variants {
                    buf.push_str(variant);
                    if dst.can_match_prefix(buf, param_types)
                        && let Some(hit) =
                            dfs_overlap(src, seg_idx + 1, dst, param_types, extra_ints, buf, visits)
                    {
                        return Some(hit);
                    }
                    buf.truncate(saved_len);
                }
            }
        },
    }
    None
}

fn flush_literal(lit_buf: &mut String, segments: &mut Vec<TemplateSegment>) {
    if !lit_buf.is_empty() {
        segments.push(TemplateSegment::Literal(std::mem::take(lit_buf)));
    }
}

fn find_closing_brace(norm: &str, open_idx: usize, raw: &str) -> Result<usize, StepTemplateError> {
    let bytes = norm.as_bytes();
    let mut j = open_idx + 1;
    while j < bytes.len() {
        if bytes[j] == b'{' {
            return Err(StepTemplateError::MalformedBraces {
                template: raw.to_string(),
                detail: format!("nested `{{` at byte {j}"),
            });
        }
        if bytes[j] == b'}' {
            return Ok(j);
        }
        j += 1;
    }
    Err(StepTemplateError::MalformedBraces {
        template: raw.to_string(),
        detail: format!("unclosed `{{` at byte {open_idx}"),
    })
}

fn parse_placeholder_spec(
    inner: &str,
    raw: &str,
    seen_names: &mut BTreeSet<String>,
) -> Result<PlaceholderSpec, StepTemplateError> {
    let Some((name, ty)) = inner.split_once(':') else {
        return Err(StepTemplateError::MalformedPlaceholder {
            template: raw.to_string(),
            raw: inner.to_string(),
        });
    };
    if ty.contains(':') {
        return Err(StepTemplateError::MalformedPlaceholder {
            template: raw.to_string(),
            raw: inner.to_string(),
        });
    }
    if name.is_empty() {
        return Err(StepTemplateError::EmptyPlaceholderName {
            template: raw.to_string(),
        });
    }
    if !is_valid_placeholder_name(name) {
        return Err(StepTemplateError::InvalidPlaceholderName {
            template: raw.to_string(),
            name: name.to_string(),
        });
    }
    if !seen_names.insert(name.to_string()) {
        return Err(StepTemplateError::DuplicatePlaceholderName {
            template: raw.to_string(),
            name: name.to_string(),
        });
    }

    let lowered = ty.to_ascii_lowercase();
    if DISALLOWED_PARAM_TYPES.contains(&lowered.as_str()) {
        return Err(StepTemplateError::DisallowedParamType {
            template: raw.to_string(),
            param_type: ty.to_string(),
        });
    }

    let param_type = match ty {
        "usize" => ParamType::Usize,
        "u32" => ParamType::U32,
        "i32" => ParamType::I32,
        "VarNum" => ParamType::VarNum,
        "VarInt" => ParamType::VarInt,
        other => {
            if !is_valid_type_ident(other) {
                return Err(StepTemplateError::InvalidParamTypeName {
                    template: raw.to_string(),
                    param_type: other.to_string(),
                });
            }
            ParamType::Enum(other.to_string())
        }
    };

    Ok(PlaceholderSpec {
        name: name.to_string(),
        param_type,
    })
}

fn is_valid_placeholder_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn is_valid_type_ident(ident: &str) -> bool {
    let mut chars = ident.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parses a symbolic `$var` or `$(expr)` token at the start of `rest`, returning its byte length.
fn parse_symbolic_var_token(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    if bytes.first() != Some(&b'$') {
        return None;
    }
    if bytes.get(1) == Some(&b'(') {
        let close = find_matching_paren(rest, 1)?;
        if close > 2 {
            return Some(close + 1);
        }
        return None;
    }
    if bytes.get(1).is_some_and(u8::is_ascii_lowercase) {
        let mut end = 2usize;
        while end < bytes.len()
            && (bytes[end].is_ascii_lowercase()
                || bytes[end].is_ascii_digit()
                || bytes[end] == b'_')
        {
            end += 1;
        }
        return Some(end);
    }
    None
}

/// Parses a `VarNum` token (symbolic `$var` / `$(expr)` or finite `-?[0-9]+(\.[0-9]+)?`) at the
/// start of `rest`.
fn parse_var_num_token(rest: &str) -> Option<(usize, Option<f64>)> {
    if let Some(len) = parse_symbolic_var_token(rest) {
        return Some((len, None));
    }
    let sign_len = usize::from(rest.starts_with('-'));
    let int_len = rest[sign_len..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if int_len == 0 {
        return None;
    }
    let mut tok_len = sign_len + int_len;
    if rest.as_bytes().get(tok_len) == Some(&b'.') {
        let frac_len = rest[tok_len + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        if frac_len > 0 {
            tok_len += 1 + frac_len;
        }
    }
    let val = rest[..tok_len].parse::<f64>().ok()?;
    if !val.is_finite() {
        return None;
    }
    Some((tok_len, Some(val)))
}

/// Parses a `VarInt` token (symbolic `$var` / `$(expr)` or `i64` literal) at the start of `rest`.
fn parse_var_int_token(rest: &str) -> Option<(usize, Option<i64>)> {
    if let Some(len) = parse_symbolic_var_token(rest) {
        return Some((len, None));
    }
    let sign_len = usize::from(rest.starts_with('-'));
    let digit_len = rest[sign_len..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if digit_len == 0 {
        return None;
    }
    let tok_len = sign_len + digit_len;
    let val = rest[..tok_len].parse::<i64>().ok()?;
    Some((tok_len, Some(val)))
}

fn is_var_num_prefix_only(rest: &str) -> bool {
    if rest == "-" || rest == "$" || rest == "$(" {
        return true;
    }
    if rest.starts_with("$(") && find_matching_paren(rest, 1).is_none() {
        return true;
    }
    if let Some(sign_stripped) = rest.strip_suffix('.') {
        let s = sign_stripped.strip_prefix('-').unwrap_or(sign_stripped);
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    false
}

fn is_var_int_prefix_only(rest: &str) -> bool {
    if rest == "-" || rest == "$" || rest == "$(" {
        return true;
    }
    if rest.starts_with("$(") && find_matching_paren(rest, 1).is_none() {
        return true;
    }
    false
}
