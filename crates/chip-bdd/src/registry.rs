//! Decoupled synchronous step registry (`StepRegistry`, per the behavior testing rules).
//!
//! Maps `(StepKind, canonical_text | alias)` exact-literal bindings, built-in scenario variable
//! declarations, and typed parameterized [`CompiledTemplate`] bindings (`{name:type}` + optional
//! plural `(s)`) to pure synchronous Rust handlers, detecting missing, ambiguous, invalid, or
//! orphaned bindings and unused enum variants.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Write as _},
    panic::Location,
    sync::Arc,
};

use serde::Serialize;
use thiserror::Error;

use crate::{
    driver::DriverKind,
    template::{
        CompiledTemplate, ParamType, ParamTypeSpec, StepArgs, StepParam, StepTemplateError,
        find_template_overlap_witness, is_valid_kebab_case, normalize_step_text,
        normalize_step_text_cow, validate_param_type_spec,
    },
    vars::{
        CANONICAL_DISTINCT_FLOAT_VAR_STEP, CANONICAL_DISTINCT_INT_VAR_STEP,
        CANONICAL_FLOAT_VAR_STEP, CANONICAL_INT_VAR_STEP, VarDecl, execute_var_decl,
        parse_var_decl_step,
    },
    world::BddWorld,
};

/// Fundamental Gherkin step kind (`And`/`But` inherit the preceding kind at parse time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepKind {
    Given,
    When,
    Then,
}

impl StepKind {
    /// Returns the canonical Gherkin keyword (`"Given"`, `"When"`, or `"Then"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Given => "Given",
            Self::When => "When",
            Self::Then => "Then",
        }
    }
}

impl fmt::Display for StepKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Static metadata for a single step discovered from a `.feature` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepSpec {
    pub kind: StepKind,
    pub text: &'static str,
}

/// Lifecycle execution mode for a discovered BDD scenario (`specs/12-behavior-testing.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutionMode {
    /// Default mode: runs during `cargo test` and fails the build on any step failure.
    Active,
    /// `@ignore` tag: runs every step normally during `cargo test`, logs `[BDD IGNORED]` on
    /// failure without failing the build, and logs `[BDD IGNORED -> NOW PASSING]` if it passes.
    Ignored,
    /// `@disabled` tag: emitted with Rust's `#[ignore]` so `cargo test` skips it unless invoked
    /// with `--ignored`.
    Disabled,
}

/// Resolves [`ExecutionMode`] from a slice of Gherkin tags, rejecting scenarios that carry both
/// `@ignore` and `@disabled` simultaneously.
pub fn resolve_execution_mode(tags: &[&str]) -> Result<ExecutionMode, String> {
    let mut has_ignore = false;
    let mut has_disabled = false;
    for &raw_tag in tags {
        let norm = raw_tag.trim().trim_start_matches('@').to_ascii_lowercase();
        if norm == "ignore" {
            has_ignore = true;
        } else if norm == "disabled" {
            has_disabled = true;
        }
    }
    if has_ignore && has_disabled {
        return Err(
            "scenario cannot carry both `@ignore` and `@disabled` tags simultaneously".to_string(),
        );
    }
    if has_disabled {
        Ok(ExecutionMode::Disabled)
    } else if has_ignore {
        Ok(ExecutionMode::Ignored)
    } else {
        Ok(ExecutionMode::Active)
    }
}

/// Static metadata for a single scenario discovered from a `.feature` file.
#[derive(Debug, Clone, Copy)]
pub struct ScenarioSpec {
    pub id: &'static str,
    pub file_path: &'static str,
    /// 1-based line number in `file_path` (`Scenario:` keyword line for standard scenarios, or
    /// exact `Examples:` data-row line for expanded `Scenario Outline:` rows).
    pub scenario_line: usize,
    pub feature_name: &'static str,
    pub feature_description: &'static str,
    pub tags: &'static [&'static str],
    pub execution_mode: ExecutionMode,
    pub scenario_name: &'static str,
    /// Original `Scenario Outline:` title when expanded from an `Examples:` table; `None` for
    /// standard `Scenario:` entries.
    pub outline_name: Option<&'static str>,
    /// 1-based row index across all `Examples:` tables of the outline; `None` for standard
    /// `Scenario:` entries.
    pub example_row: Option<usize>,
    pub steps: &'static [StepSpec],
}

impl ScenarioSpec {
    /// Derives and validates [`ExecutionMode`] directly from `self.tags`.
    pub fn execution_mode_from_tags(&self) -> Result<ExecutionMode, String> {
        resolve_execution_mode(self.tags)
    }
}

/// Error returned by step resolution, setup/action execution, or verification assertions.
#[derive(Debug, Error)]
pub enum StepError {
    #[error("no step handler bound for `{kind} {text}`")]
    MissingBinding { kind: StepKind, text: String },

    #[error("ambiguous step binding for `{kind} {text}`: matched {matched_canonicals:?}")]
    AmbiguousBinding {
        kind: StepKind,
        text: String,
        matched_canonicals: Vec<&'static str>,
    },

    #[error("invalid step parameter: {0}")]
    InvalidParameter(String),

    #[error("missing required scenario state: {0}")]
    MissingState(String),

    #[error("setup/action failed: {0}")]
    Execution(String),

    #[error("assertion failed: {0}")]
    Assertion(String),

    #[error("action `{action}` is not yet supported by driver `{driver}`")]
    UnsupportedByDriver { driver: DriverKind, action: String },

    #[error("action `{action}` is not applicable to driver `{driver}`")]
    NotApplicableToDriver { driver: DriverKind, action: String },
}

/// Pure synchronous exact-literal BDD step handler function pointer.
pub type StepHandler = fn(&mut BddWorld) -> Result<(), StepError>;

/// Pure synchronous parameterized BDD step handler function pointer.
pub type ParamStepHandler = fn(&mut BddWorld, &StepArgs) -> Result<(), StepError>;

type BoxedParamHandler =
    Arc<dyn Fn(&mut BddWorld, &StepArgs) -> Result<(), StepError> + Send + Sync>;

enum RegisteredHandler {
    Literal(StepHandler),
    Parameterized(BoxedParamHandler),
    VarDecl,
}

enum StepMatcher {
    Literal { aliases: &'static [&'static str] },
    Template(CompiledTemplate),
    VarDeclFloat,
    VarDeclInt,
    VarDeclFloatDistinct,
    VarDeclIntDistinct,
}

/// Normalizes a Rust compiler `Location::caller().file()` path into a deterministic
/// repository-relative POSIX path (e.g., `"crates/chip-bdd/src/steps/cam_2d/facing.rs"`).
///
/// Strips Windows backslashes, leading `./`, drive prefixes, and absolute or sibling
/// `git worktree` prefixes so Linux, macOS, and Windows produce identical catalog output.
#[must_use]
pub fn normalize_step_source_file(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let mut s = replaced.as_str();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    if let Some(idx) = s.rfind("/crates/chip-bdd/") {
        return s[idx + 1..].to_string();
    }
    if s.starts_with("crates/chip-bdd/") {
        return s.to_string();
    }
    if let Some(idx) = s.rfind("/crates/") {
        return s[idx + 1..].to_string();
    }
    if s.len() >= 3
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.as_bytes()[1] == b':'
        && s.as_bytes()[2] == b'/'
    {
        s = &s[3..];
    }
    s.trim_start_matches('/').to_string()
}

struct StepEntry {
    kind: StepKind,
    canonical: &'static str,
    builtin: bool,
    source_file: String,
    source_line: u32,
    matcher: StepMatcher,
    handler: RegisteredHandler,
}

impl StepEntry {
    const fn is_template(&self) -> bool {
        matches!(self.matcher, StepMatcher::Template(_))
    }

    fn match_with_args(
        &self,
        kind: StepKind,
        text: &str,
        param_types: &BTreeMap<String, ParamTypeSpec>,
    ) -> Option<(StepArgs, Option<VarDecl>)> {
        if self.kind != kind {
            return None;
        }
        match &self.matcher {
            StepMatcher::Literal { aliases } => {
                let norm = normalize_step_text_cow(text);
                if normalize_step_text_cow(self.canonical) == norm
                    || aliases
                        .iter()
                        .any(|alias| normalize_step_text_cow(alias) == norm)
                {
                    Some((StepArgs::default(), None))
                } else {
                    None
                }
            }
            StepMatcher::Template(compiled) => compiled
                .match_text(text, param_types)
                .map(|args| (args, None)),
            StepMatcher::VarDeclFloat => match parse_var_decl_step(text) {
                Some(
                    decl @ VarDecl::Float {
                        not_equal_to: None, ..
                    },
                ) => Some((StepArgs::default(), Some(decl))),
                _ => None,
            },
            StepMatcher::VarDeclInt => match parse_var_decl_step(text) {
                Some(
                    decl @ VarDecl::Int {
                        not_equal_to: None, ..
                    },
                ) => Some((StepArgs::default(), Some(decl))),
                _ => None,
            },
            StepMatcher::VarDeclFloatDistinct => match parse_var_decl_step(text) {
                Some(
                    decl @ VarDecl::Float {
                        not_equal_to: Some(_),
                        ..
                    },
                ) => Some((StepArgs::default(), Some(decl))),
                _ => None,
            },
            StepMatcher::VarDeclIntDistinct => match parse_var_decl_step(text) {
                Some(
                    decl @ VarDecl::Int {
                        not_equal_to: Some(_),
                        ..
                    },
                ) => Some((StepArgs::default(), Some(decl))),
                _ => None,
            },
        }
    }
}

/// Resolved step binding and extracted typed parameters ready for execution against [`BddWorld`].
pub struct ResolvedStep<'a> {
    pub canonical: &'static str,
    pub is_template: bool,
    pub source_file: &'a str,
    pub source_line: u32,
    pub args: StepArgs,
    var_decl: Option<VarDecl>,
    handler: &'a RegisteredHandler,
}

impl ResolvedStep<'_> {
    /// Invokes the resolved step handler against `world`.
    pub fn invoke(&self, world: &mut BddWorld) -> Result<(), StepError> {
        match self.handler {
            RegisteredHandler::Literal(h) => h(world),
            RegisteredHandler::Parameterized(h) => h(world, &self.args),
            RegisteredHandler::VarDecl => {
                let Some(decl) = &self.var_decl else {
                    return Err(StepError::InvalidParameter(
                        "missing parsed variable declaration payload".to_string(),
                    ));
                };
                execute_var_decl(world, decl)
            }
        }
    }
}

/// Invocation count entry for a single canonical step or parameterized template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepUsageEntry {
    pub kind: String,
    pub canonical: String,
    pub count: usize,
    pub is_template: bool,
}

/// Exact-string and template-aware BDD step reuse statistics for a scenario catalog.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepReuseStats {
    pub total_scenarios: usize,
    pub active_scenarios: usize,
    pub ignored_scenarios: usize,
    pub disabled_scenarios: usize,
    pub outline_expanded_scenarios: usize,
    pub total_invocations: usize,

    pub exact_unique_steps: usize,
    pub exact_reused_steps: usize,
    pub exact_reuse_pct: f64,
    pub exact_reuse_ratio: f64,

    pub template_unique_steps: usize,
    pub template_reused_steps: usize,
    pub template_reuse_pct: f64,
    pub template_reuse_ratio: f64,

    pub parameterized_template_count: usize,
    pub parameterized_invocations: usize,

    pub top_reused: Vec<StepUsageEntry>,
    pub single_use_steps: Vec<StepUsageEntry>,
    pub canonical_counts: Vec<StepUsageEntry>,
    pub unused_bindings: Vec<String>,
    pub unused_enum_variants: Vec<String>,
}

impl StepReuseStats {
    /// Formats a concise terminal summary table of step reuse statistics and audit health.
    #[must_use]
    pub fn format_terminal(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "\n========================================================================"
        );
        let _ = writeln!(out, "  ChipCutter BDD Step Reuse & Template Statistics");
        let _ = writeln!(
            out,
            "========================================================================"
        );
        let _ = writeln!(
            out,
            "  Scenarios:                {:>4} total ({} active, {} @ignore, {} @disabled, {} outline rows)",
            self.total_scenarios,
            self.active_scenarios,
            self.ignored_scenarios,
            self.disabled_scenarios,
            self.outline_expanded_scenarios
        );
        let _ = writeln!(
            out,
            "  Step invocations:         {:>4}",
            self.total_invocations
        );
        let _ = writeln!(
            out,
            "  Exact-string unique:      {:>4} ({} reused, {:.2}%, {:.2}x ratio)",
            self.exact_unique_steps,
            self.exact_reused_steps,
            self.exact_reuse_pct,
            self.exact_reuse_ratio
        );
        let _ = writeln!(
            out,
            "  Template-aware unique:    {:>4} ({} reused, {:.2}%, {:.2}x ratio)",
            self.template_unique_steps,
            self.template_reused_steps,
            self.template_reuse_pct,
            self.template_reuse_ratio
        );
        let _ = writeln!(
            out,
            "  Parameterized templates:  {:>4} registered ({} matched invocations)",
            self.parameterized_template_count, self.parameterized_invocations
        );
        let _ = writeln!(
            out,
            "  Single-use canonical:     {:>4}",
            self.single_use_steps.len()
        );
        let _ = writeln!(
            out,
            "  Audit health:             {} unused binding(s), {} unused enum variant(s)",
            self.unused_bindings.len(),
            self.unused_enum_variants.len()
        );
        let _ = writeln!(
            out,
            "========================================================================"
        );

        if !self.top_reused.is_empty() {
            let _ = writeln!(out, "\nTop Reused Canonical Steps / Templates:");
            for entry in &self.top_reused {
                let badge = if entry.is_template { "[T]" } else { "[L]" };
                let _ = writeln!(
                    out,
                    "  {:>4}x {badge} {} {}",
                    entry.count, entry.kind, entry.canonical
                );
            }
        }
        if !self.unused_bindings.is_empty() {
            let _ = writeln!(out, "\nUnused Bindings ({}):", self.unused_bindings.len());
            for item in &self.unused_bindings {
                let _ = writeln!(out, "  - {item}");
            }
        }
        if !self.unused_enum_variants.is_empty() {
            let _ = writeln!(
                out,
                "\nUnused StepParam Enum Variants ({}):",
                self.unused_enum_variants.len()
            );
            for item in &self.unused_enum_variants {
                let _ = writeln!(out, "  - {item}");
            }
        }
        out
    }
}

/// Registry mapping canonical Gherkin step strings (exact literals, optional aliases, and typed
/// parameterized templates) to synchronous Rust handlers.
#[derive(Default)]
pub struct StepRegistry {
    entries: Vec<StepEntry>,
    param_types: BTreeMap<String, ParamTypeSpec>,
    registration_errors: Vec<String>,
}

impl StepRegistry {
    /// Creates an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a closed-set [`StepParam`] domain enum so templates may reference
    /// `{name:TYPE_NAME}`. Re-registering the same `TYPE_NAME` with identical `VARIANTS` is
    /// idempotent; invalid specs (including any non-`kebab-case` variant) or conflicting variant
    /// tables are recorded for [`Self::validate_templates`].
    pub fn register_param<E: StepParam>(&mut self) {
        self.register_param_spec(validate_param_type_spec::<E>());
    }

    fn register_param_spec(&mut self, validated: Result<ParamTypeSpec, StepTemplateError>) {
        let spec = match validated {
            Ok(s) => s,
            Err(err) => {
                self.registration_errors.push(err.to_string());
                return;
            }
        };
        if let Some(existing) = self.param_types.get(spec.type_name) {
            if existing.variants != spec.variants {
                self.registration_errors.push(
                    StepTemplateError::ConflictingParamType {
                        type_name: spec.type_name.to_string(),
                    }
                    .to_string(),
                );
            }
            return;
        }
        self.param_types.insert(spec.type_name.to_string(), spec);
    }

    /// Returns the map of registered closed-set [`StepParam`] specifications.
    #[must_use]
    pub fn param_types(&self) -> &BTreeMap<String, ParamTypeSpec> {
        &self.param_types
    }

    /// Registers the built-in canonical scenario variable declaration steps (`Given a variable
    /// "<name>" with an arbitrary value|integer between <low> and <high>`).
    ///
    /// Built-in harness primitives are excluded from [`Self::unused_bindings`] so empty or
    /// non-variable catalogs never report false-positive orphaned bindings.
    #[track_caller]
    pub fn register_builtin_var_steps(&mut self) {
        let loc = Location::caller();
        let source_file = normalize_step_source_file(loc.file());
        let source_line = loc.line();
        self.entries.push(StepEntry {
            kind: StepKind::Given,
            canonical: CANONICAL_FLOAT_VAR_STEP,
            builtin: true,
            source_file: source_file.clone(),
            source_line,
            matcher: StepMatcher::VarDeclFloat,
            handler: RegisteredHandler::VarDecl,
        });
        self.entries.push(StepEntry {
            kind: StepKind::Given,
            canonical: CANONICAL_INT_VAR_STEP,
            builtin: true,
            source_file: source_file.clone(),
            source_line,
            matcher: StepMatcher::VarDeclInt,
            handler: RegisteredHandler::VarDecl,
        });
        self.entries.push(StepEntry {
            kind: StepKind::Given,
            canonical: CANONICAL_DISTINCT_FLOAT_VAR_STEP,
            builtin: true,
            source_file: source_file.clone(),
            source_line,
            matcher: StepMatcher::VarDeclFloatDistinct,
            handler: RegisteredHandler::VarDecl,
        });
        self.entries.push(StepEntry {
            kind: StepKind::Given,
            canonical: CANONICAL_DISTINCT_INT_VAR_STEP,
            builtin: true,
            source_file,
            source_line,
            matcher: StepMatcher::VarDeclIntDistinct,
            handler: RegisteredHandler::VarDecl,
        });
    }

    /// Registers an exact-literal handler for `(kind, canonical)` with optional `aliases`.
    #[track_caller]
    pub fn register(
        &mut self,
        kind: StepKind,
        canonical: &'static str,
        aliases: &'static [&'static str],
        handler: StepHandler,
    ) {
        let loc = Location::caller();
        self.entries.push(StepEntry {
            kind,
            canonical,
            builtin: false,
            source_file: normalize_step_source_file(loc.file()),
            source_line: loc.line(),
            matcher: StepMatcher::Literal { aliases },
            handler: RegisteredHandler::Literal(handler),
        });
    }

    /// Convenience registration for an exact-literal `Given` step without aliases.
    #[track_caller]
    pub fn given(&mut self, canonical: &'static str, handler: StepHandler) {
        self.register(StepKind::Given, canonical, &[], handler);
    }

    /// Convenience registration for an exact-literal `When` step without aliases.
    #[track_caller]
    pub fn when(&mut self, canonical: &'static str, handler: StepHandler) {
        self.register(StepKind::When, canonical, &[], handler);
    }

    /// Convenience registration for an exact-literal `Then` step without aliases.
    #[track_caller]
    pub fn then(&mut self, canonical: &'static str, handler: StepHandler) {
        self.register(StepKind::Then, canonical, &[], handler);
    }

    /// Registers a typed parameterized template handler for `(kind, template)`.
    ///
    /// Syntax or disallowed-wildcard violations are recorded and reported deterministically by
    /// [`Self::validate_templates`].
    #[track_caller]
    pub fn register_template(
        &mut self,
        kind: StepKind,
        template: &'static str,
        handler: ParamStepHandler,
    ) {
        let loc = Location::caller();
        let compiled = match CompiledTemplate::parse(template) {
            Ok(c) => c,
            Err(err) => {
                self.registration_errors.push(format!("{kind}: {err}"));
                return;
            }
        };
        let boxed: BoxedParamHandler = Arc::new(handler);
        self.entries.push(StepEntry {
            kind,
            canonical: template,
            builtin: false,
            source_file: normalize_step_source_file(loc.file()),
            source_line: loc.line(),
            matcher: StepMatcher::Template(compiled),
            handler: RegisteredHandler::Parameterized(boxed),
        });
    }

    /// Convenience registration for a parameterized `Given` template.
    #[track_caller]
    pub fn given_template(&mut self, template: &'static str, handler: ParamStepHandler) {
        self.register_template(StepKind::Given, template, handler);
    }

    /// Convenience registration for a parameterized `When` template.
    #[track_caller]
    pub fn when_template(&mut self, template: &'static str, handler: ParamStepHandler) {
        self.register_template(StepKind::When, template, handler);
    }

    /// Convenience registration for a parameterized `Then` template.
    #[track_caller]
    pub fn then_template(&mut self, template: &'static str, handler: ParamStepHandler) {
        self.register_template(StepKind::Then, template, handler);
    }

    /// Ergonomic helper registering a single-parameter closed-set [`StepParam`] template.
    ///
    /// Automatically registers `E` via [`Self::register_param`] (idempotently), verifies that
    /// `template` contains exactly one placeholder whose type matches `E::TYPE_NAME`, and invokes
    /// `handler(world, parsed_enum)` with zero boilerplate argument extraction.
    #[track_caller]
    pub fn register_param_step<E: StepParam>(
        &mut self,
        kind: StepKind,
        template: &'static str,
        handler: fn(&mut BddWorld, E) -> Result<(), StepError>,
    ) {
        let loc = Location::caller();
        self.register_param::<E>();
        let compiled = match CompiledTemplate::parse(template) {
            Ok(c) => c,
            Err(err) => {
                self.registration_errors.push(format!("{kind}: {err}"));
                return;
            }
        };
        let placeholders = compiled.placeholders();
        if placeholders.len() != 1 {
            self.registration_errors.push(
                StepTemplateError::SingleParamMismatch {
                    template: template.to_string(),
                    expected_type: E::TYPE_NAME.to_string(),
                    detail: format!(
                        "expected exactly 1 placeholder, found {}",
                        placeholders.len()
                    ),
                }
                .to_string(),
            );
            return;
        }
        let ph = &placeholders[0];
        if ph.param_type != ParamType::Enum(E::TYPE_NAME.to_string()) {
            self.registration_errors.push(
                StepTemplateError::SingleParamMismatch {
                    template: template.to_string(),
                    expected_type: E::TYPE_NAME.to_string(),
                    detail: format!(
                        "placeholder `{}` has type `{}`, expected `{}`",
                        ph.name,
                        ph.param_type.type_name(),
                        E::TYPE_NAME
                    ),
                }
                .to_string(),
            );
            return;
        }
        let param_name = ph.name.clone();
        let boxed: BoxedParamHandler = Arc::new(move |world: &mut BddWorld, args: &StepArgs| {
            let value = args.param::<E>(&param_name)?;
            handler(world, value)
        });
        self.entries.push(StepEntry {
            kind,
            canonical: template,
            builtin: false,
            source_file: normalize_step_source_file(loc.file()),
            source_line: loc.line(),
            matcher: StepMatcher::Template(compiled),
            handler: RegisteredHandler::Parameterized(boxed),
        });
    }

    /// Ergonomic single-parameter `Given` template registration for closed-set [`StepParam`] `E`.
    #[track_caller]
    pub fn given_param<E: StepParam>(
        &mut self,
        template: &'static str,
        handler: fn(&mut BddWorld, E) -> Result<(), StepError>,
    ) {
        self.register_param_step(StepKind::Given, template, handler);
    }

    /// Ergonomic single-parameter `When` template registration for closed-set [`StepParam`] `E`.
    #[track_caller]
    pub fn when_param<E: StepParam>(
        &mut self,
        template: &'static str,
        handler: fn(&mut BddWorld, E) -> Result<(), StepError>,
    ) {
        self.register_param_step(StepKind::When, template, handler);
    }

    /// Ergonomic single-parameter `Then` template registration for closed-set [`StepParam`] `E`.
    #[track_caller]
    pub fn then_param<E: StepParam>(
        &mut self,
        template: &'static str,
        handler: fn(&mut BddWorld, E) -> Result<(), StepError>,
    ) {
        self.register_param_step(StepKind::Then, template, handler);
    }

    /// Resolves `(kind, text)` to a unique handler and extracted [`StepArgs`], evaluating all
    /// entries of `kind` and returning [`StepError::MissingBinding`] or
    /// [`StepError::AmbiguousBinding`] when matches != 1.
    pub fn resolve(&self, kind: StepKind, text: &str) -> Result<ResolvedStep<'_>, StepError> {
        let mut matched: Vec<ResolvedStep<'_>> = Vec::new();
        for entry in &self.entries {
            if let Some((args, var_decl)) = entry.match_with_args(kind, text, &self.param_types) {
                matched.push(ResolvedStep {
                    canonical: entry.canonical,
                    is_template: entry.is_template(),
                    source_file: entry.source_file.as_str(),
                    source_line: entry.source_line,
                    args,
                    var_decl,
                    handler: &entry.handler,
                });
            }
        }
        if matched.is_empty() {
            return Err(StepError::MissingBinding {
                kind,
                text: normalize_step_text(text),
            });
        }
        if matched.len() == 1
            && let Some(only) = matched.pop()
        {
            return Ok(only);
        }
        Err(StepError::AmbiguousBinding {
            kind,
            text: normalize_step_text(text),
            matched_canonicals: matched.into_iter().map(|m| m.canonical).collect(),
        })
    }

    /// Returns total number of registered canonical step entries (literals + templates).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no steps are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the number of registered parameterized template entries.
    #[must_use]
    pub fn template_count(&self) -> usize {
        self.entries.iter().filter(|e| e.is_template()).count()
    }

    /// Statically validates all registered [`StepParam`] types and parameterized templates:
    /// 1. Syntax, disallowed-wildcard checks, and `StepParam` spec validity.
    /// 2. Completeness of all referenced enum placeholder types against `param_types`.
    /// 3. Literal-vs-template conflict detection (same `StepKind`).
    /// 4. Template-vs-template ambiguity detection via bidirectional prefix-pruned witness search.
    pub fn validate_templates(&self) -> Result<(), Vec<String>> {
        let mut errors = self.registration_errors.clone();

        // Enforce strict global kebab-case across every registered StepParam variant.
        for spec in self.param_types.values() {
            for &variant in spec.variants {
                if !is_valid_kebab_case(variant) {
                    errors.push(
                        StepTemplateError::InvalidKebabCaseVariant {
                            type_name: spec.type_name.to_string(),
                            variant: variant.to_string(),
                        }
                        .to_string(),
                    );
                }
            }
        }

        // Collect valid template entries (those whose enum placeholder types are all registered).
        let mut valid_templates: Vec<(usize, StepKind, &CompiledTemplate)> = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            if let StepMatcher::Template(compiled) = &entry.matcher {
                match compiled.validate_types(&self.param_types) {
                    Ok(()) => valid_templates.push((idx, entry.kind, compiled)),
                    Err(err) => errors.push(format!("{}: {err}", entry.kind)),
                }
            }
        }

        // Literal-vs-template conflicts.
        for entry in &self.entries {
            let StepMatcher::Literal { aliases } = &entry.matcher else {
                continue;
            };
            for &(_, tpl_kind, compiled) in &valid_templates {
                if tpl_kind != entry.kind {
                    continue;
                }
                for lit_text in std::iter::once(entry.canonical).chain(aliases.iter().copied()) {
                    if compiled.match_text(lit_text, &self.param_types).is_some() {
                        errors.push(format!(
                            "literal-vs-template conflict ({}): literal `{lit_text}` (canonical `{}`) is also matched by template `{}`",
                            entry.kind,
                            entry.canonical,
                            compiled.raw()
                        ));
                    }
                }
            }
        }

        // Template-vs-template ambiguities.
        for i in 0..valid_templates.len() {
            let (_, kind_a, tpl_a) = valid_templates[i];
            for &(_, kind_b, tpl_b) in &valid_templates[(i + 1)..] {
                if kind_a != kind_b {
                    continue;
                }
                if let Some(witness) =
                    find_template_overlap_witness(tpl_a, tpl_b, &self.param_types)
                {
                    errors.push(format!(
                        "template-vs-template ambiguity ({kind_a}): `{}` and `{}` both match `{witness}`",
                        tpl_a.raw(),
                        tpl_b.raw()
                    ));
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Verifies that every step across every discovered [`ScenarioSpec`] resolves unambiguously.
    ///
    /// - For [`ExecutionMode::Active`] scenarios, both [`StepError::MissingBinding`] and
    ///   [`StepError::AmbiguousBinding`] are reported as errors.
    /// - For [`ExecutionMode::Ignored`] and [`ExecutionMode::Disabled`] scenarios,
    ///   [`StepError::AmbiguousBinding`] is still rejected, while [`StepError::MissingBinding`] is
    ///   allowed so newly planned `@ignore` scenarios can be committed before their Rust step
    ///   bindings exist.
    pub fn audit_scenarios(&self, scenarios: &[ScenarioSpec]) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        for sc in scenarios {
            let mode = match sc.execution_mode_from_tags() {
                Ok(m) => m,
                Err(msg) => {
                    errors.push(format!("[{} :: {}] {msg}", sc.file_path, sc.scenario_name));
                    continue;
                }
            };
            for step in sc.steps {
                match self.resolve(step.kind, step.text) {
                    Ok(_) => {}
                    Err(StepError::MissingBinding { .. })
                        if matches!(mode, ExecutionMode::Ignored | ExecutionMode::Disabled) => {}
                    Err(err) => {
                        errors.push(format!("[{} :: {}] {err}", sc.file_path, sc.scenario_name));
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Returns every non-builtin registered `(StepKind, canonical)` entry (literal or parameterized
    /// template) that is never matched by any step across `scenarios`.
    #[must_use]
    pub fn unused_bindings(&self, scenarios: &[ScenarioSpec]) -> Vec<String> {
        self.entries
            .iter()
            .filter(|entry| {
                !entry.builtin
                    && !scenarios.iter().any(|sc| {
                        sc.steps.iter().any(|step| {
                            entry
                                .match_with_args(step.kind, step.text, &self.param_types)
                                .is_some()
                        })
                    })
            })
            .map(|entry| format!("{} {}", entry.kind, entry.canonical))
            .collect()
    }

    /// Returns every registered closed-set [`StepParam`] enum variant (`<TYPE_NAME>::"<variant>"`)
    /// that is never matched by any step across `scenarios`.
    #[must_use]
    pub fn unused_enum_variants(&self, scenarios: &[ScenarioSpec]) -> Vec<String> {
        let mut used: BTreeSet<(String, &'static str)> = BTreeSet::new();
        for sc in scenarios {
            for step in sc.steps {
                for entry in &self.entries {
                    if let StepMatcher::Template(compiled) = &entry.matcher
                        && entry.kind == step.kind
                        && let Some(args) = compiled.match_text(step.text, &self.param_types)
                    {
                        for (type_name, variant) in args.enum_matches() {
                            used.insert((type_name.to_string(), variant));
                        }
                    }
                }
            }
        }

        let mut unused = Vec::new();
        for (type_name, spec) in &self.param_types {
            for &variant in spec.variants {
                if !used.contains(&(type_name.clone(), variant)) {
                    unused.push(format!("{type_name}::\"{variant}\""));
                }
            }
        }
        unused
    }

    /// Audits closed-set [`StepParam`] enum hygiene across `scenarios` (per `behavior/RULES.md`
    /// reusable step-library and CI honesty guard rules):
    /// 1. Rejects any registered `StepParam` enum with fewer than `2` variants.
    /// 2. Flags any `StepParam` enum with `> 8` variants where strictly more than `50%` of its
    ///    variants are matched at most once across `scenarios` (`single_use * 2 > total_variants`),
    ///    unless explicitly listed on `single_use_heavy_allowlist`.
    pub fn audit_enum_hygiene(
        &self,
        scenarios: &[ScenarioSpec],
        single_use_heavy_allowlist: &[&str],
    ) -> Result<(), Vec<String>> {
        let mut usage: BTreeMap<(String, &'static str), usize> = BTreeMap::new();
        for sc in scenarios {
            for step in sc.steps {
                for entry in &self.entries {
                    if let StepMatcher::Template(compiled) = &entry.matcher
                        && entry.kind == step.kind
                        && let Some(args) = compiled.match_text(step.text, &self.param_types)
                    {
                        for (type_name, variant) in args.enum_matches() {
                            *usage.entry((type_name.to_string(), variant)).or_insert(0) += 1;
                        }
                    }
                }
            }
        }

        let allow: BTreeSet<&str> = single_use_heavy_allowlist.iter().copied().collect();
        let mut violations = Vec::new();
        for (type_name, spec) in &self.param_types {
            let total = spec.variants.len();
            if total < 2 {
                violations.push(format!(
                    "StepParam enum `{type_name}` has only {total} variant(s); enum cohesion requires >= 2 distinct variants"
                ));
                continue;
            }
            if total > 8 {
                let single_use = spec
                    .variants
                    .iter()
                    .filter(|&&v| usage.get(&(type_name.clone(), v)).copied().unwrap_or(0) <= 1)
                    .count();
                if single_use * 2 > total && !allow.contains(type_name.as_str()) {
                    violations.push(format!(
                        "StepParam enum `{type_name}` has {single_use}/{total} single-use variants (> 50% on > 8 variants) and is not on the legacy cleanup allowlist"
                    ));
                }
            }
        }
        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations)
        }
    }

    /// Computes deterministic exact-string and template-aware step reuse statistics across
    /// `scenarios`, matching `scripts/update_progression.py`'s canonicalization semantics.
    #[must_use]
    pub fn step_reuse_stats(&self, scenarios: &[ScenarioSpec]) -> StepReuseStats {
        let mut active_scenarios = 0usize;
        let mut ignored_scenarios = 0usize;
        let mut disabled_scenarios = 0usize;
        let mut outline_expanded_scenarios = 0usize;
        let mut total_invocations = 0usize;
        let mut parameterized_invocations = 0usize;

        let mut exact_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut template_counts: BTreeMap<(String, String), (usize, bool)> = BTreeMap::new();

        for sc in scenarios {
            if sc.outline_name.is_some() {
                outline_expanded_scenarios += 1;
            }
            match sc.execution_mode_from_tags().unwrap_or(sc.execution_mode) {
                ExecutionMode::Active => active_scenarios += 1,
                ExecutionMode::Ignored => ignored_scenarios += 1,
                ExecutionMode::Disabled => disabled_scenarios += 1,
            }
            for step in sc.steps {
                total_invocations += 1;
                let kind_str = step.kind.as_str().to_string();
                let norm_text = normalize_step_text(step.text);

                *exact_counts
                    .entry((kind_str.clone(), norm_text.clone()))
                    .or_insert(0) += 1;

                match self.resolve(step.kind, &norm_text) {
                    Ok(resolved) => {
                        if resolved.is_template {
                            parameterized_invocations += 1;
                        }
                        let slot = template_counts
                            .entry((kind_str, resolved.canonical.to_string()))
                            .or_insert((0, resolved.is_template));
                        slot.0 += 1;
                        slot.1 = slot.1 || resolved.is_template;
                    }
                    Err(_) => {
                        let slot = template_counts
                            .entry((kind_str, norm_text))
                            .or_insert((0, false));
                        slot.0 += 1;
                    }
                }
            }
        }

        let exact_unique_steps = exact_counts.len();
        let exact_reused_steps = exact_counts.values().filter(|&&c| c > 1).count();
        let exact_reuse_pct = round_2(pct(exact_reused_steps, exact_unique_steps));
        let exact_reuse_ratio = round_2(ratio(total_invocations, exact_unique_steps));

        let template_unique_steps = template_counts.len();
        let template_reused_steps = template_counts.values().filter(|&&(c, _)| c > 1).count();
        let template_reuse_pct = round_2(pct(template_reused_steps, template_unique_steps));
        let template_reuse_ratio = round_2(ratio(total_invocations, template_unique_steps));

        let mut canonical_counts: Vec<StepUsageEntry> = template_counts
            .into_iter()
            .map(|((kind, canonical), (count, is_template))| StepUsageEntry {
                kind,
                canonical,
                count,
                is_template,
            })
            .collect();
        canonical_counts.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.canonical.cmp(&b.canonical))
        });

        let top_reused: Vec<StepUsageEntry> = canonical_counts
            .iter()
            .filter(|e| e.count > 1)
            .take(15)
            .cloned()
            .collect();

        let mut single_use_steps: Vec<StepUsageEntry> = canonical_counts
            .iter()
            .filter(|e| e.count == 1)
            .cloned()
            .collect();
        single_use_steps.sort_by(|a, b| {
            a.kind
                .cmp(&b.kind)
                .then_with(|| a.canonical.cmp(&b.canonical))
        });

        StepReuseStats {
            total_scenarios: scenarios.len(),
            active_scenarios,
            ignored_scenarios,
            disabled_scenarios,
            outline_expanded_scenarios,
            total_invocations,
            exact_unique_steps,
            exact_reused_steps,
            exact_reuse_pct,
            exact_reuse_ratio,
            template_unique_steps,
            template_reused_steps,
            template_reuse_pct,
            template_reuse_ratio,
            parameterized_template_count: self.template_count(),
            parameterized_invocations,
            top_reused,
            single_use_steps,
            canonical_counts,
            unused_bindings: self.unused_bindings(scenarios),
            unused_enum_variants: self.unused_enum_variants(scenarios),
        }
    }
}

fn pct(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        100.0 * (part as f64) / (whole as f64)
    }
}

fn ratio(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        (num as f64) / (den as f64)
    }
}

fn round_2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Returns `true` when normalized `Given` step `text` represents a contextual operation-adding
/// step (e.g., `a 3d-adaptive operation`, `an adaptive-3d operation with a flat-endmill cutter`).
#[must_use]
pub fn is_operation_adding_step_text(text: &str) -> bool {
    let norm = normalize_step_text(text);
    let lower = norm.to_ascii_lowercase();
    if !(lower.starts_with("a ") || lower.starts_with("an ")) {
        return false;
    }
    lower
        .split_whitespace()
        .any(|tok| tok.trim_end_matches(|c: char| !c.is_ascii_alphanumeric()) == "operation")
}

/// Mechanical meta-audit verifying no scenario contains two consecutive identical
/// operation-adding `Given` steps without an intervening distinguishing modifier step.
///
/// Prevents implicit-default ambiguity in contextual BDD scenarios (e.g., two back-to-back
/// `And a 3d-edge-deburring operation` lines without an explicit `And a full-part boundary`
/// contrasting modifier between them).
pub fn audit_no_ambiguous_adjacent_contextual_ops(
    scenarios: &[ScenarioSpec],
) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    for sc in scenarios {
        let mut prev_op_step: Option<String> = None;
        for (idx, step) in sc.steps.iter().enumerate() {
            if step.kind != StepKind::Given {
                prev_op_step = None;
                continue;
            }
            let norm = normalize_step_text(step.text);
            if is_operation_adding_step_text(&norm) {
                if prev_op_step.as_deref() == Some(norm.as_str()) {
                    violations.push(format!(
                        "{} (Scenario '{}'): consecutive identical operation-adding step `Given {norm}` at steps #{} and #{}; add an explicit contrasting modifier step between them (e.g. `And a full-part boundary` vs. `And a selected-region boundary with half-part-region`)",
                        sc.file_path,
                        sc.scenario_name,
                        idx,
                        idx + 1,
                    ));
                }
                prev_op_step = Some(norm);
            } else {
                prev_op_step = None;
            }
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}
