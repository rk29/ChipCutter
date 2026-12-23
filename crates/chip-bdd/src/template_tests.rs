//! Comprehensive unit tests for the typed parameterized BDD step template engine, static
//! ambiguity audits, unused binding/variant audits, and `StepReuseStats` (`p39-m1`).

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicI32, AtomicUsize, Ordering},
};

use crate::{
    ScenarioOutcome, execute_scenario_with_registry,
    gen_ctx::DEFAULT_BASE_SEED,
    registry::{ExecutionMode, ScenarioSpec, StepError, StepKind, StepRegistry, StepSpec},
    template::{
        CompiledTemplate, ParamTypeSpec, StepArgs, StepParam, StepTemplateError,
        find_template_overlap_witness, normalize_step_text, validate_param_type_spec,
    },
    world::BddWorld,
};

// ── Test-only closed-set StepParam domain enums ──────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestSimMode {
    Volumetric3D,
    Rotary4Axis,
}

impl StepParam for TestSimMode {
    const TYPE_NAME: &'static str = "TestSimMode";
    const VARIANTS: &'static [&'static str] = &["volumetric-3d", "4th-axis-rotary"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "volumetric-3d" => Some(Self::Volumetric3D),
            "4th-axis-rotary" => Some(Self::Rotary4Axis),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestStockCase {
    Plain,
    WithThroughCut,
    AcrossStock,
}

impl StepParam for TestStockCase {
    const TYPE_NAME: &'static str = "TestStockCase";
    const VARIANTS: &'static [&'static str] = &[
        "raw-stock",
        "raw-stock-with-through-cut",
        "raw-stock-across-stock",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "raw-stock" => Some(Self::Plain),
            "raw-stock-with-through-cut" => Some(Self::WithThroughCut),
            "raw-stock-across-stock" => Some(Self::AcrossStock),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestSeverity {
    Error,
    Warning,
}

impl StepParam for TestSeverity {
    const TYPE_NAME: &'static str = "TestSeverity";
    const VARIANTS: &'static [&'static str] = &["error", "warning"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error" => Some(Self::Error),
            "warning" => Some(Self::Warning),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestConflictingSeverity {
    Error,
    Info,
}

impl StepParam for TestConflictingSeverity {
    const TYPE_NAME: &'static str = "TestSeverity";
    const VARIANTS: &'static [&'static str] = &["error", "info"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error" => Some(Self::Error),
            "info" => Some(Self::Info),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadEmptyEnum {
    Never,
}

impl StepParam for BadEmptyEnum {
    const TYPE_NAME: &'static str = "BadEmptyEnum";
    const VARIANTS: &'static [&'static str] = &[];

    fn parse(_token: &str) -> Option<Self> {
        let _ = Self::Never;
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadDuplicateVariantEnum {
    One,
}

impl StepParam for BadDuplicateVariantEnum {
    const TYPE_NAME: &'static str = "BadDuplicateVariantEnum";
    const VARIANTS: &'static [&'static str] = &["dup", "dup"];

    fn parse(token: &str) -> Option<Self> {
        (token == "dup").then_some(Self::One)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadUntrimmedVariantEnum {
    One,
}

impl StepParam for BadUntrimmedVariantEnum {
    const TYPE_NAME: &'static str = "BadUntrimmedVariantEnum";
    const VARIANTS: &'static [&'static str] = &[" leading space"];

    fn parse(_token: &str) -> Option<Self> {
        Some(Self::One)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadUnparseableVariantEnum {
    One,
}

impl StepParam for BadUnparseableVariantEnum {
    const TYPE_NAME: &'static str = "BadUnparseableVariantEnum";
    const VARIANTS: &'static [&'static str] = &["valid", "broken"];

    fn parse(token: &str) -> Option<Self> {
        (token == "valid").then_some(Self::One)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BadReservedNameEnum {
    One,
}

impl StepParam for BadReservedNameEnum {
    const TYPE_NAME: &'static str = "string";
    const VARIANTS: &'static [&'static str] = &["one"];

    fn parse(token: &str) -> Option<Self> {
        (token == "one").then_some(Self::One)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlapEnumA {
    Bar,
    Baz,
}

impl StepParam for OverlapEnumA {
    const TYPE_NAME: &'static str = "OverlapEnumA";
    const VARIANTS: &'static [&'static str] = &["bar", "baz"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "bar" => Some(Self::Bar),
            "baz" => Some(Self::Baz),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlapEnumB {
    Foo,
    Qux,
}

impl StepParam for OverlapEnumB {
    const TYPE_NAME: &'static str = "OverlapEnumB";
    const VARIANTS: &'static [&'static str] = &["foo", "qux"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "foo" => Some(Self::Foo),
            "qux" => Some(Self::Qux),
            _ => None,
        }
    }
}

fn noop_literal(_world: &mut BddWorld) -> Result<(), StepError> {
    Ok(())
}

fn noop_template(_world: &mut BddWorld, _args: &StepArgs) -> Result<(), StepError> {
    Ok(())
}

fn noop_sim_mode(_world: &mut BddWorld, _mode: TestSimMode) -> Result<(), StepError> {
    Ok(())
}

fn noop_severity(_world: &mut BddWorld, _sev: TestSeverity) -> Result<(), StepError> {
    Ok(())
}

fn param_map_with<E: StepParam>(map: &mut BTreeMap<String, ParamTypeSpec>) {
    match validate_param_type_spec::<E>() {
        Ok(spec) => {
            map.insert(spec.type_name.to_string(), spec);
        }
        Err(e) => panic!("expected valid StepParam `{}`: {e}", E::TYPE_NAME),
    }
}

// ── Syntax & disallowed-wildcard rejection tests ──────────────────────────────────────────────────────────────

#[test]
fn template_rejects_rule1_disallowed_wildcards() {
    for bad_type in [
        "str", "string", "text", "f32", "f64", "float", "String", "F64",
    ] {
        let raw: &'static str = Box::leak(format!("I enter {{val:{bad_type}}}").into_boxed_str());
        let err = CompiledTemplate::parse(raw);
        assert!(
            matches!(err, Err(StepTemplateError::DisallowedParamType { .. })),
            "expected DisallowedParamType for `{bad_type}`, got {err:?}"
        );
    }
}

#[test]
fn template_rejects_malformed_syntax_braces_names_and_adjacent_placeholders() {
    assert!(matches!(
        CompiledTemplate::parse("   "),
        Err(StepTemplateError::EmptyTemplate)
    ));
    assert!(matches!(
        CompiledTemplate::parse("unclosed {count:usize"),
        Err(StepTemplateError::MalformedBraces { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("stray closing } brace"),
        Err(StepTemplateError::MalformedBraces { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("nested {{count:usize}}"),
        Err(StepTemplateError::MalformedBraces { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("missing colon {count}"),
        Err(StepTemplateError::MalformedPlaceholder { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("extra colon {count:usize:extra}"),
        Err(StepTemplateError::MalformedPlaceholder { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("empty name {:usize}"),
        Err(StepTemplateError::EmptyPlaceholderName { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("uppercase {Count:usize}"),
        Err(StepTemplateError::InvalidPlaceholderName { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("leading digit {1count:usize}"),
        Err(StepTemplateError::InvalidPlaceholderName { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("dash {my-count:usize}"),
        Err(StepTemplateError::InvalidPlaceholderName { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("dup {n:usize} and {n:u32}"),
        Err(StepTemplateError::DuplicatePlaceholderName { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("adjacent {a:usize}{b:usize}"),
        Err(StepTemplateError::AdjacentPlaceholders { .. })
    ));
    assert!(matches!(
        CompiledTemplate::parse("bad type {a:123bad}"),
        Err(StepTemplateError::InvalidParamTypeName { .. })
    ));
}

#[test]
fn template_optional_plural_suffix_matching_and_validation() {
    let tpl = match CompiledTemplate::parse(
        "the bottom status bar displays {count:usize} active connection(s)",
    ) {
        Ok(t) => t,
        Err(e) => panic!("failed to parse valid plural template: {e}"),
    };
    let empty_params = BTreeMap::new();

    for (text, expected) in [
        ("the bottom status bar displays 0 active connections", 0),
        ("the bottom status bar displays 1 active connection", 1),
        ("the bottom status bar displays 2 active connections", 2),
        (
            "  the bottom   status bar displays 3 active connections  ",
            3,
        ),
    ] {
        let Some(args) = tpl.match_text(text, &empty_params) else {
            panic!("expected `{text}` to match plural template");
        };
        assert_eq!(args.usize("count").ok(), Some(expected));
    }

    // Must not match non-word-boundary suffixes or non-integers
    assert!(
        tpl.match_text(
            "the bottom status bar displays 1 active connectionship",
            &empty_params
        )
        .is_none()
    );
    assert!(
        tpl.match_text(
            "the bottom status bar displays 1.5 active connections",
            &empty_params
        )
        .is_none()
    );
    assert!(
        tpl.match_text(
            "the bottom status bar displays -1 active connections",
            &empty_params
        )
        .is_none()
    );

    // Mid-sentence optional plural `(s)` + ordinary parenthesized literals like `(2D)` remain intact
    let mid = match CompiledTemplate::parse(
        "I connect {count:usize} external automation agent(s) in (2D) mode",
    ) {
        Ok(t) => t,
        Err(e) => panic!("failed to parse mid-sentence plural template: {e}"),
    };
    assert!(
        mid.match_text(
            "I connect 1 external automation agent in (2D) mode",
            &empty_params
        )
        .is_some()
    );
    assert!(
        mid.match_text(
            "I connect 2 external automation agents in (2D) mode",
            &empty_params
        )
        .is_some()
    );

    // Invalid `(s)` placements must fail with InvalidPluralSuffix
    for bad in [
        "(s) leading plural",
        "space before (s) plural",
        "digit 123(s) plural",
        "placeholder {n:usize}(s) plural",
        "double tool(s)(s) plural",
        "non-boundary tool(s)bar",
    ] {
        let err = CompiledTemplate::parse(bad);
        assert!(
            matches!(err, Err(StepTemplateError::InvalidPluralSuffix { .. })),
            "expected InvalidPluralSuffix for `{bad}`, got {err:?}"
        );
    }
}

// ── Integer & StepParam typed extraction tests ───────────────────────────────────────────────────

#[test]
fn typed_integer_extraction_and_error_handling() {
    let tpl = match CompiledTemplate::parse("offset {u:usize} slot {s:u32} delta {d:i32}") {
        Ok(t) => t,
        Err(e) => panic!("parse failed: {e}"),
    };
    let empty_params = BTreeMap::new();

    let Some(args) = tpl.match_text("offset 42 slot 7 delta -12", &empty_params) else {
        panic!("expected integer template to match");
    };
    assert_eq!(args.len(), 3);
    assert!(!args.is_empty());
    assert_eq!(args.usize("u").ok(), Some(42));
    assert_eq!(args.u32("s").ok(), Some(7));
    assert_eq!(args.i32("d").ok(), Some(-12));

    // Type mismatch and missing name return StepError::InvalidParameter cleanly (zero panics)
    assert!(matches!(args.u32("u"), Err(StepError::InvalidParameter(_))));
    assert!(matches!(
        args.usize("missing"),
        Err(StepError::InvalidParameter(_))
    ));
    assert!(matches!(
        args.param::<TestSeverity>("u"),
        Err(StepError::InvalidParameter(_))
    ));

    // Overflow & float tokens must not match
    assert!(
        tpl.match_text("offset 1 slot 4294967296 delta 0", &empty_params)
            .is_none()
    );
    assert!(
        tpl.match_text("offset 1 slot 1 delta 3000000000", &empty_params)
            .is_none()
    );
    assert!(
        tpl.match_text("offset 1 slot 1 delta 1.5", &empty_params)
            .is_none()
    );
}

#[test]
fn kebab_closed_set_enum_matching_with_shared_prefixes() {
    let mut params = BTreeMap::new();
    param_map_with::<TestSimMode>(&mut params);
    param_map_with::<TestStockCase>(&mut params);

    let sim_tpl = match CompiledTemplate::parse("I run {mode:TestSimMode} stock simulation") {
        Ok(t) => t,
        Err(e) => panic!("parse failed: {e}"),
    };
    let Some(a1) = sim_tpl.match_text("I run volumetric-3d stock simulation", &params) else {
        panic!("expected volumetric-3d match");
    };
    assert_eq!(
        a1.param::<TestSimMode>("mode").ok(),
        Some(TestSimMode::Volumetric3D)
    );
    assert!(matches!(
        a1.param::<TestSeverity>("mode"),
        Err(StepError::InvalidParameter(_))
    ));

    let Some(a2) = sim_tpl.match_text("I run 4th-axis-rotary stock simulation", &params) else {
        panic!("expected 4th-axis-rotary match");
    };
    assert_eq!(
        a2.param::<TestSimMode>("mode").ok(),
        Some(TestSimMode::Rotary4Axis)
    );
    assert!(
        sim_tpl
            .match_text("I run arbitrary mode stock simulation", &params)
            .is_none()
    );

    // Prefix-overlapping kebab-case variants must all match unambiguously
    let stock_tpl = match CompiledTemplate::parse("a setup with {case:TestStockCase}") {
        Ok(t) => t,
        Err(e) => panic!("parse failed: {e}"),
    };
    for (text, expected) in [
        ("a setup with raw-stock", TestStockCase::Plain),
        (
            "a setup with raw-stock-with-through-cut",
            TestStockCase::WithThroughCut,
        ),
        (
            "a setup with raw-stock-across-stock",
            TestStockCase::AcrossStock,
        ),
    ] {
        let Some(args) = stock_tpl.match_text(text, &params) else {
            panic!("expected `{text}` to match");
        };
        assert_eq!(args.param::<TestStockCase>("case").ok(), Some(expected));
    }
}

#[test]
fn step_param_spec_validation_catches_invalid_and_conflicting_definitions() {
    assert!(matches!(
        validate_param_type_spec::<BadEmptyEnum>(),
        Err(StepTemplateError::InvalidParamSpec { .. })
    ));
    assert!(matches!(
        validate_param_type_spec::<BadDuplicateVariantEnum>(),
        Err(StepTemplateError::InvalidParamSpec { .. })
    ));
    assert!(matches!(
        validate_param_type_spec::<BadUntrimmedVariantEnum>(),
        Err(StepTemplateError::InvalidParamSpec { .. })
    ));
    assert!(matches!(
        validate_param_type_spec::<BadUnparseableVariantEnum>(),
        Err(StepTemplateError::InvalidParamSpec { .. })
    ));
    assert!(matches!(
        validate_param_type_spec::<BadReservedNameEnum>(),
        Err(StepTemplateError::InvalidParamSpec { .. })
    ));

    // Idempotent re-registration succeeds; conflicting variant table fails validate_templates
    let mut reg = StepRegistry::new();
    reg.register_param::<TestSeverity>();
    reg.register_param::<TestSeverity>();
    assert!(reg.validate_templates().is_ok());

    reg.register_param::<TestConflictingSeverity>();
    let Err(errs) = reg.validate_templates() else {
        panic!("expected conflicting StepParam registration error");
    };
    assert!(
        errs.iter()
            .any(|e| e.contains("conflicting StepParam registration")),
        "unexpected errors: {errs:?}"
    );
}

// ── Static validation & ambiguity detection tests ────────────────────────────────────────────────

#[test]
fn static_validation_rejects_unknown_enum_and_single_param_mismatches() {
    let mut reg = StepRegistry::new();
    reg.when_template("I run {mode:UnregisteredEnum} simulation", noop_template);
    let Err(errs) = reg.validate_templates() else {
        panic!("expected UnknownParamType validation failure");
    };
    assert!(
        errs.iter().any(|e| e.contains("unknown placeholder type")),
        "unexpected errors: {errs:?}"
    );

    let mut reg2 = StepRegistry::new();
    reg2.when_param::<TestSimMode>("no placeholder here", noop_sim_mode);
    reg2.then_param::<TestSeverity>("wrong type {mode:TestSimMode} placeholder", noop_severity);
    let Err(errs2) = reg2.validate_templates() else {
        panic!("expected SingleParamMismatch errors");
    };
    assert_eq!(errs2.len(), 2, "expected 2 mismatch errors, got {errs2:?}");
}

#[test]
fn static_validation_detects_literal_vs_template_conflicts_on_canonical_and_alias() {
    let mut reg = StepRegistry::new();
    reg.then_template(
        "the status bar displays {count:usize} active connection(s)",
        noop_template,
    );
    reg.then("the status bar displays 1 active connection", noop_literal);
    let Err(errs) = reg.validate_templates() else {
        panic!("expected literal-vs-template conflict");
    };
    assert!(
        errs.iter()
            .any(|e| e.contains("literal-vs-template conflict")),
        "unexpected errors: {errs:?}"
    );

    // Runtime resolve must also report AmbiguousBinding for the colliding step
    assert!(matches!(
        reg.resolve(
            StepKind::Then,
            "the status bar displays 1 active connection"
        ),
        Err(StepError::AmbiguousBinding { .. })
    ));

    // Alias collision must also be detected statically
    let mut reg_alias = StepRegistry::new();
    reg_alias.when_param::<TestSimMode>("I run {mode:TestSimMode} simulation", noop_sim_mode);
    reg_alias.register(
        StepKind::When,
        "a distinct canonical step",
        &["I run volumetric-3d simulation"],
        noop_literal,
    );
    let Err(alias_errs) = reg_alias.validate_templates() else {
        panic!("expected alias literal-vs-template conflict");
    };
    assert!(
        alias_errs
            .iter()
            .any(|e| e.contains("I run volumetric-3d simulation")),
        "unexpected alias errors: {alias_errs:?}"
    );

    // Different StepKinds do NOT conflict
    let mut reg_diff_kind = StepRegistry::new();
    reg_diff_kind.given_template(
        "server has {count:usize} active connection(s)",
        noop_template,
    );
    reg_diff_kind.then("server has 0 active connections", noop_literal);
    assert!(reg_diff_kind.validate_templates().is_ok());
}

#[test]
fn static_validation_detects_template_vs_template_ambiguities() {
    let mut params = BTreeMap::new();
    param_map_with::<OverlapEnumA>(&mut params);
    param_map_with::<OverlapEnumB>(&mut params);

    // 1. Overlapping usize vs i32
    let mut reg1 = StepRegistry::new();
    reg1.then_template("count equals {n:usize}", noop_template);
    reg1.then_template("count equals {n:i32}", noop_template);
    let Err(e1) = reg1.validate_templates() else {
        panic!("expected usize-vs-i32 template ambiguity");
    };
    assert!(
        e1.iter()
            .any(|m| m.contains("template-vs-template ambiguity"))
    );

    // 2. Optional plural `(s)` overlapping fixed plural literal
    let mut reg2 = StepRegistry::new();
    reg2.when_template("I connect {count:usize} agent(s)", noop_template);
    reg2.when_template("I connect {count:usize} agents", noop_template);
    assert!(reg2.validate_templates().is_err());

    // 3. Asymmetric enum overlap: `{a:OverlapEnumA} foo` vs `bar {b:OverlapEnumB}` collide on `"bar foo"`
    let mut reg3 = StepRegistry::new();
    reg3.register_param::<OverlapEnumA>();
    reg3.register_param::<OverlapEnumB>();
    reg3.given_template("{a:OverlapEnumA} foo", noop_template);
    reg3.given_template("bar {b:OverlapEnumB}", noop_template);
    let Err(e3) = reg3.validate_templates() else {
        panic!("expected asymmetric enum overlap");
    };
    assert!(
        e3.iter().any(|m| m.contains("bar foo")),
        "expected witness `bar foo`, got {e3:?}"
    );

    // 4. Cross-anchored numeric literals: `foo {a:usize} bar 42` vs `foo 99 bar {b:usize}` -> `"foo 99 bar 42"`
    let t_a = match CompiledTemplate::parse("foo {a:usize} bar 42") {
        Ok(t) => t,
        Err(e) => panic!("parse failed: {e}"),
    };
    let t_b = match CompiledTemplate::parse("foo 99 bar {b:usize}") {
        Ok(t) => t,
        Err(e) => panic!("parse failed: {e}"),
    };
    assert_eq!(
        find_template_overlap_witness(&t_a, &t_b, &params).as_deref(),
        Some("foo 99 bar 42")
    );

    // 5. Disjoint templates pass cleanly
    let mut reg_ok = StepRegistry::new();
    reg_ok.when_param::<TestSimMode>("I run {mode:TestSimMode} simulation", noop_sim_mode);
    reg_ok.when_template("I connect {count:usize} external agent(s)", noop_template);
    reg_ok.then_param::<TestSeverity>("validation reports {sev:TestSeverity}", noop_severity);
    assert!(reg_ok.validate_templates().is_ok());
}

// ── End-to-end execution, unused audits, & StepReuseStats tests ──────────────────────────────────

static OBSERVED_COUNT: AtomicUsize = AtomicUsize::new(0);
static OBSERVED_DELTA: AtomicI32 = AtomicI32::new(0);
static OBSERVED_MODE_CODE: AtomicUsize = AtomicUsize::new(0);

fn exec_record_count(_world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let count = args.usize("count")?;
    let delta = args.i32("delta")?;
    OBSERVED_COUNT.store(count, Ordering::SeqCst);
    OBSERVED_DELTA.store(delta, Ordering::SeqCst);
    Ok(())
}

fn exec_record_sim_mode(_world: &mut BddWorld, mode: TestSimMode) -> Result<(), StepError> {
    let code = match mode {
        TestSimMode::Volumetric3D => 1,
        TestSimMode::Rotary4Axis => 2,
    };
    OBSERVED_MODE_CODE.store(code, Ordering::SeqCst);
    Ok(())
}

#[test]
fn execute_scenario_invokes_parameterized_and_single_param_handlers() {
    OBSERVED_COUNT.store(0, Ordering::SeqCst);
    OBSERVED_DELTA.store(0, Ordering::SeqCst);
    OBSERVED_MODE_CODE.store(0, Ordering::SeqCst);

    let mut reg = StepRegistry::new();
    reg.given_template(
        "the server tracks {count:usize} agent(s) with delta {delta:i32}",
        exec_record_count,
    );
    reg.when_param::<TestSimMode>("I run {mode:TestSimMode} simulation", exec_record_sim_mode);
    reg.then("everything matches", noop_literal);
    assert!(reg.validate_templates().is_ok());

    const STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "the server tracks 3 agents with delta -2",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I run 4th-axis-rotary simulation",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "everything matches",
        },
    ];
    let spec = ScenarioSpec {
        id: "template_exec::basic",
        file_path: "behavior/test/template_exec.feature",
        scenario_line: 1,
        feature_name: "Template Execution",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Runs parameterized steps end-to-end",
        outline_name: None,
        example_row: None,
        steps: STEPS,
    };

    let outcome = execute_scenario_with_registry(&spec, &reg, DEFAULT_BASE_SEED, 1);
    assert!(matches!(outcome, Ok(ScenarioOutcome::Passed)));
    assert_eq!(OBSERVED_COUNT.load(Ordering::SeqCst), 3);
    assert_eq!(OBSERVED_DELTA.load(Ordering::SeqCst), -2);
    assert_eq!(OBSERVED_MODE_CODE.load(Ordering::SeqCst), 2);
}

#[test]
fn unused_bindings_unused_enum_variants_and_step_reuse_stats() {
    let mut reg = StepRegistry::new();
    reg.given("an open workspace", noop_literal);
    reg.when_param::<TestSimMode>("I run {mode:TestSimMode} simulation", noop_sim_mode);
    reg.then_template(
        "the status bar displays {count:usize} active connection(s)",
        noop_template,
    );
    reg.then_param::<TestSeverity>("validation reports a {sev:TestSeverity}", noop_severity);
    reg.then("an orphaned literal step", noop_literal);
    assert!(reg.validate_templates().is_ok());

    const SC1_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "an open workspace",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I run volumetric-3d simulation",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "the status bar displays 0 active connections",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "validation reports a error",
        },
    ];
    const SC2_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "an open workspace",
        },
        StepSpec {
            kind: StepKind::When,
            text: "I run 4th-axis-rotary simulation",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "the status bar displays 1 active connection",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "the status bar displays 2 active connections",
        },
    ];
    const SC3_IGNORED_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: "an open workspace",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "an unbound future ignored step",
        },
    ];

    let scenarios = [
        ScenarioSpec {
            id: "stats::sc1",
            file_path: "behavior/test/stats.feature",
            scenario_line: 1,
            feature_name: "Stats",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "Scenario 1",
            outline_name: None,
            example_row: None,
            steps: SC1_STEPS,
        },
        ScenarioSpec {
            id: "stats::sc2",
            file_path: "behavior/test/stats.feature",
            scenario_line: 1,
            feature_name: "Stats",
            feature_description: "As a CNC Machinist",
            tags: &[],
            execution_mode: ExecutionMode::Active,
            scenario_name: "Scenario 2",
            outline_name: None,
            example_row: None,
            steps: SC2_STEPS,
        },
        ScenarioSpec {
            id: "stats::sc3",
            file_path: "behavior/test/stats.feature",
            scenario_line: 1,
            feature_name: "Stats",
            feature_description: "As a CNC Machinist",
            tags: &["@ignore"],
            execution_mode: ExecutionMode::Ignored,
            scenario_name: "Scenario 3",
            outline_name: None,
            example_row: None,
            steps: SC3_IGNORED_STEPS,
        },
    ];

    assert_eq!(
        reg.unused_bindings(&scenarios),
        vec!["Then an orphaned literal step".to_string()]
    );
    // `TestSeverity::"warning"` was never matched; both `TestSimMode` variants were matched.
    assert_eq!(
        reg.unused_enum_variants(&scenarios),
        vec!["TestSeverity::\"warning\"".to_string()]
    );

    let stats = reg.step_reuse_stats(&scenarios);
    assert_eq!(stats.total_scenarios, 3);
    assert_eq!(stats.active_scenarios, 2);
    assert_eq!(stats.ignored_scenarios, 1);
    assert_eq!(stats.disabled_scenarios, 0);
    assert_eq!(stats.total_invocations, 10);

    // Exact unique steps:
    //   1. Given an open workspace (3x)
    //   2. When I run volumetric 3D simulation (1x)
    //   3. When I run 4th-axis rotary simulation (1x)
    //   4. Then the status bar displays 0 active connections (1x)
    //   5. Then the status bar displays 1 active connection (1x)
    //   6. Then the status bar displays 2 active connections (1x)
    //   7. Then validation reports a error (1x)
    //   8. Then an unbound future ignored step (1x)
    assert_eq!(stats.exact_unique_steps, 8);
    assert_eq!(stats.exact_reused_steps, 1);
    assert_eq!(stats.exact_reuse_pct, 12.5);
    assert_eq!(stats.exact_reuse_ratio, 1.25);

    // Template-aware unique steps:
    //   1. Given an open workspace (3x, literal)
    //   2. Then the status bar displays {count:usize} active connection(s) (3x, template)
    //   3. When I run {mode:TestSimMode} simulation (2x, template)
    //   4. Then validation reports a {sev:TestSeverity} (1x, template)
    //   5. Then an unbound future ignored step (1x, unbound literal fallback)
    assert_eq!(stats.template_unique_steps, 5);
    assert_eq!(stats.template_reused_steps, 3);
    assert_eq!(stats.template_reuse_pct, 60.0);
    assert_eq!(stats.template_reuse_ratio, 2.0);
    assert_eq!(stats.parameterized_template_count, 3);
    assert_eq!(stats.parameterized_invocations, 6);
    assert_eq!(stats.canonical_counts.len(), 5);
    assert_eq!(stats.top_reused.len(), 3);
    assert_eq!(stats.single_use_steps.len(), 2);

    // Verify deterministic JSON serialization & human-readable formatter
    let json = match serde_json::to_string_pretty(&stats) {
        Ok(s) => s,
        Err(e) => panic!("JSON serialization failed: {e}"),
    };
    assert!(json.contains("\"template_unique_steps\": 5"));
    assert!(json.contains("\"parameterized_template_count\": 3"));
    assert!(json.contains("\"canonical_counts\""));

    let term = stats.format_terminal();
    assert!(term.contains("ChipCutter BDD Step Reuse & Template Statistics"));
    assert!(term.contains("[T]"));
    assert!(term.contains("[L]"));
}

#[test]
fn normalize_step_text_collapses_internal_whitespace() {
    assert_eq!(
        normalize_step_text("  hello   world\t\nfoo  "),
        "hello world foo"
    );
}

#[test]
fn audit_enum_hygiene_rejects_single_variant_and_unallowlisted_single_use_heavy_enums() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum SingleVariantParam {
        OnlyOne,
    }
    impl StepParam for SingleVariantParam {
        const TYPE_NAME: &'static str = "SingleVariantParam";
        const VARIANTS: &'static [&'static str] = &["only-one"];
        fn parse(token: &str) -> Option<Self> {
            (token == "only-one").then_some(Self::OnlyOne)
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum NineVariantHeavyParam {
        V1,
    }
    impl StepParam for NineVariantHeavyParam {
        const TYPE_NAME: &'static str = "NineVariantHeavyParam";
        const VARIANTS: &'static [&'static str] = &[
            "v-1", "v-2", "v-3", "v-4", "v-5", "v-6", "v-7", "v-8", "v-9",
        ];
        fn parse(token: &str) -> Option<Self> {
            Self::VARIANTS.contains(&token).then_some(Self::V1)
        }
    }

    // 1. Single-variant enum must always be rejected (L1).
    let mut reg_single = StepRegistry::new();
    reg_single.register_param::<SingleVariantParam>();
    let Err(err_single) = reg_single.audit_enum_hygiene(&[], &[]) else {
        panic!("1-variant StepParam must be rejected");
    };
    assert!(
        err_single
            .iter()
            .any(|m| m.contains("SingleVariantParam") && m.contains("only 1 variant")),
        "unexpected error: {err_single:?}"
    );

    // 2. >8-variant enum with >50% single-use variants must be rejected unless allowlisted.
    let mut reg_heavy = StepRegistry::new();
    reg_heavy.register_param::<NineVariantHeavyParam>();
    reg_heavy.given_template("use {v:NineVariantHeavyParam}", |_, _| Ok(()));

    let scenarios = [ScenarioSpec {
        id: "t::heavy",
        file_path: "behavior/t.feature",
        scenario_line: 1,
        feature_name: "T",
        feature_description: "As a CNC Machinist",
        scenario_name: "Heavy",
        outline_name: None,
        example_row: None,
        tags: &[],
        execution_mode: ExecutionMode::Active,
        steps: &[
            StepSpec {
                kind: StepKind::Given,
                text: "use v-1",
            },
            StepSpec {
                kind: StepKind::Given,
                text: "use v-2",
            },
        ],
    }];
    let Err(err_heavy) = reg_heavy.audit_enum_hygiene(&scenarios, &[]) else {
        panic!("unallowlisted >8-variant >50%-single-use enum must fail");
    };
    assert!(
        err_heavy
            .iter()
            .any(|m| m.contains("NineVariantHeavyParam") && m.contains("9/9")),
        "unexpected error: {err_heavy:?}"
    );
    assert!(
        reg_heavy
            .audit_enum_hygiene(&scenarios, &["NineVariantHeavyParam"])
            .is_ok(),
        "explicitly allowlisted legacy enum should pass"
    );
}
