//! Unit tests for `Scenario Outline:` expansion helpers (`outline.rs`), first-class randomized
//! scenario variables (`vars.rs`), `VarNum`/`VarInt` template matching and wildcard rejection
//! (`template.rs`), and structured execution value logging + failure dumps (`trace.rs`, `lib.rs`).

use std::collections::BTreeMap;

use crate::{
    ExecutionMode, ExecutionValueLog, ScenarioOutcome, ScenarioSpec, ScenarioVars, StepArgs,
    StepError, StepKind, StepRegistry, StepSpec, StepTemplateError, ValueLogEntry, VarDecl,
    VarValue,
    driver::DriverKind,
    execute_scenario_with_driver,
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    outline::{
        find_unresolved_outline_placeholders, format_outline_fn_slug, format_outline_scenario_name,
        substitute_outline_text, validate_examples_headers,
    },
    run_scenario_once_with_driver_traced,
    template::CompiledTemplate,
    vars::{
        CANONICAL_DISTINCT_FLOAT_VAR_STEP, CANONICAL_DISTINCT_INT_VAR_STEP,
        CANONICAL_FLOAT_VAR_STEP, CANONICAL_INT_VAR_STEP, eval_var_expr, extract_var_references,
        format_clean_f64, interpolate_step_text, parse_var_decl_step,
    },
    world::BddWorld,
};

#[test]
fn outline_helpers_validate_headers_substitute_rows_and_detect_unresolved_tokens() {
    let headers = validate_examples_headers(
        &[" fault ".to_string(), "format".to_string()],
        "behavior/cad/demo.feature",
        "Rejects malformed mesh",
    );
    assert_eq!(headers, Ok(vec!["fault".to_string(), "format".to_string()]));

    assert!(validate_examples_headers(&[], "demo.feature", "Empty").is_err());
    assert!(
        validate_examples_headers(
            &["fault".to_string(), "fault".to_string()],
            "demo.feature",
            "Dup"
        )
        .is_err()
    );
    assert!(validate_examples_headers(&["  ".to_string()], "demo.feature", "BlankCell").is_err());

    let row_pairs = vec![
        ("fault".to_string(), "truncated-header".to_string()),
        ("format".to_string(), "binary-stl".to_string()),
    ];
    let step = substitute_outline_text("I import a <fault> <format> mesh file", &row_pairs);
    assert_eq!(step, "I import a truncated-header binary-stl mesh file");
    assert!(find_unresolved_outline_placeholders(&step).is_empty());

    let missing = substitute_outline_text("I import <fault> with <unknown_col>", &row_pairs);
    assert_eq!(
        find_unresolved_outline_placeholders(&missing),
        vec!["<unknown_col>".to_string()]
    );

    assert_eq!(
        format_outline_scenario_name("Rejects <format> mesh", 2, &row_pairs),
        "Rejects <format> mesh [Example #2: fault=truncated-header, format=binary-stl]"
    );
    assert_eq!(
        format_outline_fn_slug("Rejects mesh", 2, &row_pairs),
        "Rejects mesh_ex2_truncated-header_binary-stl"
    );
}

#[test]
fn scenario_vars_deterministic_randomization_quantization_and_shadowing_rejection() {
    let mut rng_a = GenCtx::for_scenario("demo::vars", DEFAULT_BASE_SEED, 0);
    let mut rng_b = GenCtx::for_scenario("demo::vars", DEFAULT_BASE_SEED, 0);
    let mut rng_iter1 = GenCtx::for_scenario("demo::vars", DEFAULT_BASE_SEED, 1);

    let mut vars_a = ScenarioVars::new();
    let mut vars_b = ScenarioVars::new();
    let mut vars_iter1 = ScenarioVars::new();

    let (dx_a, range_a) = vars_a
        .declare_float("dx", 55.0, 95.0, &mut rng_a)
        .unwrap_or_else(|e| panic!("float var failed: {e}"));
    let (dx_b, _) = vars_b
        .declare_float("dx", 55.0, 95.0, &mut rng_b)
        .unwrap_or_else(|e| panic!("float var failed: {e}"));
    let (dx_iter1, _) = vars_iter1
        .declare_float("dx", 55.0, 95.0, &mut rng_iter1)
        .unwrap_or_else(|e| panic!("float var failed: {e}"));

    assert_eq!(
        dx_a, dx_b,
        "same seed+iteration must produce identical draw"
    );
    assert_eq!(range_a, "[55..95]");
    assert!((55.0..=95.0).contains(&dx_a));
    // Verify 0.01 quantization for span >= 1.0
    assert!(((dx_a * 100.0).round() - dx_a * 100.0).abs() < 1e-9);
    assert_ne!(dx_a, dx_iter1, "different iterations should vary values");

    let (rows, int_range) = vars_a
        .declare_int("rows", 2, 5, &mut rng_a)
        .unwrap_or_else(|e| panic!("int var failed: {e}"));
    assert_eq!(int_range, "[2..5]");
    assert!((2..=5).contains(&rows));

    // Reject duplicate variable declaration (no silent shadowing).
    assert!(matches!(
        vars_a.declare_float("dx", 10.0, 20.0, &mut rng_a),
        Err(StepError::InvalidParameter(_))
    ));
    assert!(matches!(
        vars_a.declare_int("rows", 1, 3, &mut rng_a),
        Err(StepError::InvalidParameter(_))
    ));
    // Reject invalid ranges and invalid names.
    assert!(matches!(
        vars_a.declare_float("bad_range", 20.0, 10.0, &mut rng_a),
        Err(StepError::InvalidParameter(_))
    ));
    assert!(matches!(
        vars_a.declare_float("BadName", 1.0, 5.0, &mut rng_a),
        Err(StepError::InvalidParameter(_))
    ));
    assert!(matches!(
        vars_a.declare_int("bad_int", 5, 2, &mut rng_a),
        Err(StepError::InvalidParameter(_))
    ));
    assert!(matches!(
        vars_a.get_f64("undeclared"),
        Err(StepError::MissingState(_))
    ));
    assert_eq!(format_clean_f64(74.25), "74.25");
    assert_eq!(format_clean_f64(61.8000), "61.8");
    assert_eq!(format_clean_f64(10.0), "10");
    assert_eq!(format_clean_f64(-0.0), "0");
}

#[test]
fn interpolation_and_safe_arithmetic_evaluate_and_reject_errors() {
    let mut vars = ScenarioVars::new();
    let _ = vars.insert_fixed("dx", VarValue::Float(74.25), "[55..95]");
    let _ = vars.insert_fixed("rows", VarValue::Int(3), "[2..5]");
    let _ = vars.insert_fixed("cols", VarValue::Int(2), "[2..4]");
    let _ = vars.insert_fixed("zero", VarValue::Int(0), "[0..0]");

    let rendered = interpolate_step_text(
        "I apply a $rows by $cols array with X spacing $dx mm, span $(dx * (rows - 1)) mm, and $(rows * cols) parts",
        &vars,
    )
    .unwrap_or_else(|e| panic!("interpolation failed: {e}"));
    assert_eq!(
        rendered,
        "I apply a 3 by 2 array with X spacing 74.25 mm, span 148.5 mm, and 6 parts"
    );

    // `$dx` syntax inside `$(...)` is also accepted.
    assert_eq!(
        eval_var_expr("-$dx / 2 + 10", &vars)
            .unwrap_or_else(|e| panic!("expr failed: {e}"))
            .to_string(),
        "-27.125"
    );

    // Undeclared variable produces StepError::MissingState.
    assert!(matches!(
        interpolate_step_text("spacing is $missing_var mm", &vars),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        interpolate_step_text("span is $(dx + missing_var) mm", &vars),
        Err(StepError::MissingState(_))
    ));

    // Division by zero and malformed syntax produce StepError::InvalidParameter.
    assert!(matches!(
        eval_var_expr("dx / zero", &vars),
        Err(StepError::InvalidParameter(_))
    ));
    assert!(matches!(
        interpolate_step_text("broken $(dx + 1", &vars),
        Err(StepError::InvalidParameter(_))
    ));

    // Static variable reference extractor finds both `$name` and `$(expr)` references.
    let refs = extract_var_references("measure $dx and $(rows * cols + offset) and $dx")
        .unwrap_or_else(|e| panic!("extract failed: {e}"));
    assert_eq!(refs, vec!["dx", "rows", "cols", "offset", "dx"]);

    // Canonical variable declaration step parser.
    assert_eq!(
        parse_var_decl_step(r#"a variable "dx" with an arbitrary value between 55 and 95"#),
        Some(VarDecl::Float {
            name: "dx".to_string(),
            low: 55.0,
            high: 95.0,
            not_equal_to: None,
        })
    );
    assert_eq!(
        parse_var_decl_step(
            r#"a variable "dy" with an arbitrary value between 45 and 85 that is not equal to $dx"#
        ),
        Some(VarDecl::Float {
            name: "dy".to_string(),
            low: 45.0,
            high: 85.0,
            not_equal_to: Some("dx".to_string()),
        })
    );
    assert_eq!(
        parse_var_decl_step(r#"a variable "rows" with an arbitrary integer between 2 and 5"#),
        Some(VarDecl::Int {
            name: "rows".to_string(),
            low: 2,
            high: 5,
            not_equal_to: None,
        })
    );
    assert_eq!(
        parse_var_decl_step(
            r#"a variable "cols" with an arbitrary integer between 2 and 5 that is not equal to $rows"#
        ),
        Some(VarDecl::Int {
            name: "cols".to_string(),
            low: 2,
            high: 5,
            not_equal_to: Some("rows".to_string()),
        })
    );
    assert!(
        parse_var_decl_step(r#"a variable "Bad" with an arbitrary value between 1 and 2"#)
            .is_none()
    );
    assert!(
        parse_var_decl_step(
            r#"a variable "dy" with an arbitrary value between 1 and 2 that is not equal to $Bad"#
        )
        .is_none()
    );
    assert!(
        parse_var_decl_step(
            r#"a variable "dy" with an arbitrary value between 1 and 2 that is not equal to 1.5"#
        )
        .is_none()
    );
}

#[test]
fn template_supports_var_num_and_var_int_while_still_rejecting_wildcards() {
    for bad in [
        "spacing {x:f64} mm",
        "spacing {x:f32} mm",
        "spacing {x:float} mm",
        "label {s:str}",
        "label {s:string}",
        "label {s:text}",
    ] {
        let res = CompiledTemplate::parse(bad);
        assert!(
            matches!(res, Err(StepTemplateError::DisallowedParamType { .. })),
            "template `{bad}` must remain rejected, got {res:?}"
        );
    }

    let tpl = CompiledTemplate::parse(
        "I apply a {rows:VarInt} by {cols:VarInt} pattern with X spacing {dx:VarNum} mm",
    )
    .unwrap_or_else(|e| panic!("VarNum/VarInt template parse failed: {e}"));
    let empty = BTreeMap::new();

    // Matches symbolic `$var` / `$(expr)` at static audit / step-stats time.
    let static_match = tpl.match_text(
        "I apply a $rows by $(cols + 1) pattern with X spacing $dx mm",
        &empty,
    );
    assert!(static_match.is_some());

    // Matches concrete interpolated numbers at runtime and extracts exact typed values.
    let runtime_args = tpl
        .match_text("I apply a 3 by 2 pattern with X spacing 74.25 mm", &empty)
        .unwrap_or_else(|| panic!("runtime match failed"));
    assert_eq!(runtime_args.var_int("rows").ok(), Some(3));
    assert_eq!(runtime_args.var_int("cols").ok(), Some(2));
    assert_eq!(runtime_args.var_num("dx").ok(), Some(74.25));

    // Rejects arbitrary non-numeric strings in VarNum / VarInt slots.
    assert!(
        tpl.match_text("I apply a foo by 2 pattern with X spacing 74.25 mm", &empty)
            .is_none()
    );
    assert!(
        tpl.match_text("I apply a 3 by 2 pattern with X spacing hello mm", &empty)
            .is_none()
    );
}

#[test]
fn end_to_end_variable_execution_logs_values_and_dumps_on_failure() {
    fn when_measure(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
        let dx = args.var_num("dx")?;
        let count = args.var_int("count")?;
        let total = dx * (count as f64);
        world.record_observation("measured_total_mm", format_clean_f64(total));
        Ok(())
    }

    fn then_expect_total(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
        let expected = args.var_num("expected")?;
        let actual = world
            .value_log
            .entries()
            .iter()
            .rev()
            .find_map(|e| match e {
                ValueLogEntry::Observed { label, value, .. } if label == "measured_total_mm" => {
                    value.parse::<f64>().ok()
                }
                _ => None,
            })
            .ok_or_else(|| StepError::MissingState("missing measured_total_mm".to_string()))?;
        if (actual - expected).abs() > 1e-3 {
            return Err(StepError::Assertion(format!(
                "expected total {expected} mm, measured {actual} mm"
            )));
        }
        Ok(())
    }

    let mut reg = StepRegistry::new();
    reg.register_builtin_var_steps();
    reg.when_template(
        "I space {count:VarInt} copies by {dx:VarNum} mm",
        when_measure,
    );
    reg.then_template(
        "the measured span equals {expected:VarNum} mm",
        then_expect_total,
    );
    assert!(reg.validate_templates().is_ok());

    const PASS_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "dx" with an arbitrary value between 20 and 50"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "n" with an arbitrary integer between 2 and 4"#,
        },
        StepSpec {
            kind: StepKind::When,
            text: "I space $n copies by $dx mm",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "the measured span equals $(dx * n) mm",
        },
    ];
    let pass_spec = ScenarioSpec {
        id: "vars_tests::pass",
        file_path: "behavior/test/vars.feature",
        scenario_line: 1,
        feature_name: "Variables",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Measures exact randomized variable span",
        outline_name: None,
        example_row: None,
        steps: PASS_STEPS,
    };

    // Static audit & step_reuse_stats succeed cleanly on raw `$var` / `$(expr)` Gherkin steps!
    assert!(reg.audit_scenarios(&[pass_spec]).is_ok());
    assert!(reg.unused_bindings(&[pass_spec]).is_empty());
    let stats = reg.step_reuse_stats(&[pass_spec]);
    assert!(
        stats
            .canonical_counts
            .iter()
            .any(|e| e.canonical == CANONICAL_FLOAT_VAR_STEP && e.count == 1)
    );
    assert!(
        stats
            .canonical_counts
            .iter()
            .any(|e| e.canonical == CANONICAL_INT_VAR_STEP && e.count == 1)
    );

    let (_, log) = run_scenario_once_with_driver_traced(
        &pass_spec,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
    )
    .unwrap_or_else(|f| panic!("expected passing run, got:\n{f}"));
    let formatted_log = log.format_block();
    assert!(formatted_log.contains("[var]   $dx = "));
    assert!(formatted_log.contains("[20..50]"));
    assert!(formatted_log.contains("[var]   $n = "));
    assert!(formatted_log.contains("[2..4]"));
    assert!(formatted_log.contains("[obs  #3] measured_total_mm = "));
    assert!(formatted_log.contains("(template: I space $n copies by $dx mm)"));

    // Failing scenario MUST unconditionally dump the full value_log + CHIP_BDD_SEED in Display.
    const FAIL_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "dx" with an arbitrary value between 20 and 50"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "n" with an arbitrary integer between 2 and 4"#,
        },
        StepSpec {
            kind: StepKind::When,
            text: "I space $n copies by $dx mm",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "the measured span equals $(dx * n + 10) mm",
        },
    ];
    let fail_spec = ScenarioSpec {
        id: "vars_tests::fail",
        scenario_name: "Fails with exact variable value log dump",
        steps: FAIL_STEPS,
        ..pass_spec
    };
    let err = execute_scenario_with_driver(
        &fail_spec,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        1,
    );
    let Err(failure) = err else {
        panic!("expected failing scenario to return Err");
    };
    let rendered = failure.to_string();
    assert!(rendered.contains("CHIP_BDD_SEED="));
    assert!(rendered.contains("Scenario Variables & Execution Value Log:"));
    assert!(rendered.contains("[var]   $dx = "));
    assert!(rendered.contains("[obs  #3] measured_total_mm = "));

    // CacheRestored entry renders clearly for manual traceability.
    let mut cache_log = ExecutionValueLog::new();
    cache_log.record_cache_restored(3, "prefix_hash_abc");
    assert!(
        cache_log
            .format_block()
            .contains("[cache] restored prefix (3 steps, key=prefix_hash_abc)")
    );
    assert!(matches!(
        execute_scenario_with_driver(
            &pass_spec,
            &reg,
            DriverKind::InProcess,
            DEFAULT_BASE_SEED,
            3
        ),
        Ok(ScenarioOutcome::Passed)
    ));
}

#[test]
fn distinct_scenario_variables_guarantee_inequality_log_exclusion_and_reject_errors() {
    // 1. Float and integer distinct draws across many seeds & narrow ranges must always differ.
    for iter in 0..40 {
        let mut rng = GenCtx::for_scenario("demo::distinct", DEFAULT_BASE_SEED, iter);
        let mut vars = ScenarioVars::new();
        let (gx, _) = vars
            .declare_float("gap_x", 10.0, 10.01, &mut rng)
            .unwrap_or_else(|e| panic!("gap_x failed: {e}"));
        let (gy, gy_range) = vars
            .declare_float_distinct("gap_y", 10.0, 10.01, "gap_x", &mut rng)
            .unwrap_or_else(|e| panic!("gap_y failed: {e}"));
        assert_ne!(
            format_clean_f64(gx),
            format_clean_f64(gy),
            "float distinct draw collided at iter={iter}"
        );
        assert!(gy_range.contains("!= $gap_x"));

        let (rows, _) = vars
            .declare_int("rows", 2, 3, &mut rng)
            .unwrap_or_else(|e| panic!("rows failed: {e}"));
        let (cols, cols_range) = vars
            .declare_int_distinct("cols", 2, 3, "rows", &mut rng)
            .unwrap_or_else(|e| panic!("cols failed: {e}"));
        assert_ne!(rows, cols, "int distinct draw collided at iter={iter}");
        assert!(cols_range.contains("!= $rows"));
    }

    // 2. Undeclared `$<other>` fails with StepError::MissingState.
    let mut rng = GenCtx::for_scenario("demo::distinct_err", DEFAULT_BASE_SEED, 0);
    let mut vars = ScenarioVars::new();
    assert!(matches!(
        vars.declare_float_distinct("gap_y", 10.0, 16.0, "missing_x", &mut rng),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        vars.declare_int_distinct("cols", 2, 5, "missing_rows", &mut rng),
        Err(StepError::MissingState(_))
    ));

    // 3. Impossible range fails cleanly with StepError::InvalidParameter.
    let _ = vars.insert_fixed("fixed_int", VarValue::Int(5), "[5..5]");
    assert!(matches!(
        vars.declare_int_distinct("other_int", 5, 5, "fixed_int", &mut rng),
        Err(StepError::InvalidParameter(_))
    ));
    let _ = vars.insert_fixed("fixed_f", VarValue::Float(10.0), "[10..10]");
    assert!(matches!(
        vars.declare_float_distinct("other_f", 10.0, 10.00001, "fixed_f", &mut rng),
        Err(StepError::InvalidParameter(_))
    ));

    // 4. End-to-end execution logs exclusion range and maps to distinct canonical steps.
    fn then_check_distinct(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
        let gx = args.var_num("gx")?;
        let gy = args.var_num("gy")?;
        let r = args.var_int("r")?;
        let c = args.var_int("c")?;
        if (gx - gy).abs() <= 1e-9 || r == c {
            return Err(StepError::Assertion("expected distinct values".into()));
        }
        world.record_observation("distinct_ok", format!("{gx} != {gy}, {r} != {c}"));
        Ok(())
    }

    let mut reg = StepRegistry::new();
    reg.register_builtin_var_steps();
    reg.when("I trigger distinct check", |_| Ok(()));
    reg.then_template(
        "values {gx:VarNum} and {gy:VarNum} and counts {r:VarInt} and {c:VarInt} are distinct",
        then_check_distinct,
    );

    const DISTINCT_STEPS: &[StepSpec] = &[
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "gap_x" with an arbitrary value between 10 and 16"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "gap_y" with an arbitrary value between 10 and 16 that is not equal to $gap_x"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "rows" with an arbitrary integer between 2 and 4"#,
        },
        StepSpec {
            kind: StepKind::Given,
            text: r#"a variable "cols" with an arbitrary integer between 2 and 4 that is not equal to $rows"#,
        },
        StepSpec {
            kind: StepKind::When,
            text: "I trigger distinct check",
        },
        StepSpec {
            kind: StepKind::Then,
            text: "values $gap_x and $gap_y and counts $rows and $cols are distinct",
        },
    ];
    let spec = ScenarioSpec {
        id: "vars_tests::distinct_e2e",
        file_path: "behavior/test/distinct.feature",
        scenario_line: 1,
        feature_name: "Distinct Variables",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Draws distinct float and integer pairs",
        outline_name: None,
        example_row: None,
        steps: DISTINCT_STEPS,
    };

    assert!(reg.audit_scenarios(&[spec]).is_ok());
    let stats = reg.step_reuse_stats(&[spec]);
    assert!(
        stats
            .canonical_counts
            .iter()
            .any(|e| e.canonical == CANONICAL_DISTINCT_FLOAT_VAR_STEP && e.count == 1)
    );
    assert!(
        stats
            .canonical_counts
            .iter()
            .any(|e| e.canonical == CANONICAL_DISTINCT_INT_VAR_STEP && e.count == 1)
    );

    let (_, log) = run_scenario_once_with_driver_traced(
        &spec,
        &reg,
        DriverKind::InProcess,
        DEFAULT_BASE_SEED,
        0,
    )
    .unwrap_or_else(|f| panic!("distinct scenario failed:\n{f}"));
    let block = log.format_block();
    assert!(block.contains("[var]   $gap_y = "));
    assert!(block.contains("[10..16, != $gap_x ("));
    assert!(block.contains("[var]   $cols = "));
    assert!(block.contains("[2..4, != $rows ("));
}
