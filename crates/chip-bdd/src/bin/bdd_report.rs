//! CLI runner & multi-driver build-report publisher (`bdd-report`) for ChipCutter's BDD suite.
//!
//! Runs every discovered scenario in [`chip_bdd::catalog::ALL_SCENARIOS`] across one or all
//! UI drivers (`--driver in-process|cli|gui|mcp|all`, defaulting to `CHIP_BDD_DRIVER` or `in-process`),
//! prints a crisp multi-driver parity scoreboard table and per-driver failure/ignored details to
//! stdout, writes a GitHub-Flavored Markdown summary when `GITHUB_STEP_SUMMARY` or
//! `--markdown <path>` is set, and exits with status `0` iff all supported Active scenarios pass
//! across every selected driver (and, when `--fail-on-unsupported` is passed, zero applicable
//! scenarios report `Not Yet Supported`; and, when `--fail-on-ignored` is passed, zero `@ignore`
//! scenarios remain).

use std::{env, fs, io::Write as _, path::PathBuf, process::ExitCode, str::FromStr as _};

use chip_bdd::{
    DriverSelection, PrefixCacheMode, RunOptions, ScenarioTraceRecord, build_default_registry,
    catalog::ALL_SCENARIOS, configured_base_seed, configured_driver_selection, configured_jobs,
    configured_prefix_cache_mode, configured_seed_iterations, configured_seed_offset,
    configured_trace_enabled, export_scenario_catalog, parse_jobs_str, parse_seed_offset_str,
    parse_seed_str, parse_seeds_str, run_default_multi_driver_report_with_seeds,
};

fn main() -> ExitCode {
    let mut markdown_out: Option<PathBuf> = None;
    let mut report_json_out: Option<PathBuf> = None;
    let mut trace_json_out: Option<PathBuf> = None;
    let mut trace_print = false;
    let mut driver_override: Option<DriverSelection> = None;
    let mut fail_on_unsupported = false;
    let mut fail_on_ignored = false;
    let mut no_prefix_cache = false;
    let mut jobs_override: Option<usize> = None;
    let mut cache_mode_override: Option<PrefixCacheMode> = None;
    let mut seed_override: Option<u64> = None;
    let mut seeds_override: Option<usize> = None;
    let mut seed_offset_override: Option<usize> = None;
    let mut step_stats = false;
    let mut catalog_json = false;
    let mut json_out = false;
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--driver" => {
                if let Some(raw) = args.next() {
                    match DriverSelection::from_str(&raw) {
                        Ok(sel) => driver_override = Some(sel),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    eprintln!(
                        "error: --driver requires a value (`in-process`, `cli`, `gui`, `mcp`, or `all`)"
                    );
                    return ExitCode::from(2);
                }
            }
            "--markdown" => {
                if let Some(p) = args.next() {
                    markdown_out = Some(PathBuf::from(p));
                } else {
                    eprintln!("error: --markdown requires a file path argument");
                    return ExitCode::from(2);
                }
            }
            "--report-json" => {
                if let Some(p) = args.next() {
                    report_json_out = Some(PathBuf::from(p));
                } else {
                    eprintln!("error: --report-json requires a file path argument");
                    return ExitCode::from(2);
                }
            }
            "--seed" => {
                if let Some(raw) = args.next() {
                    match parse_seed_str(&raw) {
                        Ok(s) => seed_override = Some(s),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    eprintln!("error: --seed requires an unsigned 64-bit integer argument");
                    return ExitCode::from(2);
                }
            }
            "--seeds" => {
                if let Some(raw) = args.next() {
                    match parse_seeds_str(&raw) {
                        Ok(n) => seeds_override = Some(n),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    eprintln!("error: --seeds requires a positive integer argument (>= 1)");
                    return ExitCode::from(2);
                }
            }
            "--seed-offset" => {
                if let Some(raw) = args.next() {
                    match parse_seed_offset_str(&raw) {
                        Ok(k) => seed_offset_override = Some(k),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    eprintln!("error: --seed-offset requires a non-negative integer argument");
                    return ExitCode::from(2);
                }
            }
            "--fail-on-unsupported" => {
                fail_on_unsupported = true;
            }
            "--fail-on-ignored" => {
                fail_on_ignored = true;
            }
            "--no-prefix-cache" => {
                no_prefix_cache = true;
            }
            "--jobs" => {
                if let Some(raw) = args.next() {
                    match parse_jobs_str(&raw) {
                        Ok(n) => jobs_override = Some(n),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    eprintln!("error: --jobs requires a positive integer argument (>= 1)");
                    return ExitCode::from(2);
                }
            }
            "--cache-mode" => {
                if let Some(raw) = args.next() {
                    match PrefixCacheMode::from_str(&raw) {
                        Ok(mode) => cache_mode_override = Some(mode),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    eprintln!(
                        "error: --cache-mode requires a value (`off`, `per-thread`, `prefix-partitioned`, or `shared-arc`)"
                    );
                    return ExitCode::from(2);
                }
            }
            "--step-stats" => {
                step_stats = true;
            }
            "--catalog-json" => {
                catalog_json = true;
            }
            "--json" => {
                json_out = true;
            }
            "--trace" => {
                trace_print = true;
            }
            "--trace-json" => {
                if let Some(p) = args.next() {
                    trace_json_out = Some(PathBuf::from(p));
                } else {
                    eprintln!("error: --trace-json requires a file path argument");
                    return ExitCode::from(2);
                }
            }
            "--help" | "-h" => {
                println!(
                    "Usage: bdd-report [--driver <in-process|cli|gui|mcp|all>] [--jobs <N>] [--cache-mode <off|per-thread|prefix-partitioned|shared-arc>] [--seed <u64>] [--seeds <N>] [--seed-offset <K>] [--report-json <path>] [--markdown <path>] [--fail-on-unsupported] [--fail-on-ignored] [--no-prefix-cache] [--trace] [--trace-json <path>] [--step-stats [--json]] [--catalog-json]\n\n\
                     Flags:\n  \
                       --driver <sel>          Driver(s) to execute (`in-process`, `cli`, `gui`, `mcp`, or `all`)\n  \
                       --jobs <N>              Worker thread count per driver (>= 1; overrides `CHIP_BDD_JOBS`)\n  \
                       --cache-mode <mode>     Prefix cache concurrency strategy (`off`, `per-thread`,\n                          \
                                               `prefix-partitioned`, or `shared-arc`; overrides `CHIP_BDD_CACHE_MODE`)\n  \
                       --seed <u64>            Pin deterministic base seed (overrides `CHIP_BDD_SEED`)\n  \
                       --seeds <N>             Iterations per scenario (>= 1; overrides `CHIP_BDD_SEEDS`)\n  \
                       --seed-offset <K>       Starting seed iteration index (>= 0; runs iterations `K .. K+N`;\n                          \
                                               overrides `CHIP_BDD_SEED_OFFSET`)\n  \
                       --report-json <path>    Write structured machine-readable multi-driver telemetry JSON to `<path>`\n  \
                       --markdown <path>       Write GitHub-Flavored Markdown parity report to `<path>`\n  \
                       --fail-on-unsupported   Exit non-zero if any selected driver reports `Not Yet Supported > 0`\n  \
                                               (permanently out-of-surface `Not Applicable` scenarios remain allowed)\n  \
                       --fail-on-ignored       Exit non-zero if any selected driver reports `Ignored (@ignore) > 0`\n  \
                                               (enforces zero remaining `@ignore` scenarios at phase completion / release)\n  \
                       --no-prefix-cache       Disable per-backend Given-prefix snapshot caching (alias for `--cache-mode off`)\n  \
                       --trace                 Print per-scenario variable & execution value logs for all runs\n  \
                       --trace-json <path>     Write structured JSON execution value logs to `<path>`\n  \
                       --step-stats            Validate templates and print instant catalog step reuse statistics\n  \
                                               without executing scenario bodies\n  \
                       --catalog-json          Validate templates and emit the canonical compiled scenario catalog\n  \
                                               with resolved Rust step templates as deterministic JSON\n  \
                       --json                  Emit deterministic JSON output (requires `--step-stats`)\n\n\
                     Environment variables:\n  \
                       CHIP_BDD_DRIVER         Default driver (`in-process`, `cli`, `gui`, `mcp`, or `all`)\n  \
                       CHIP_BDD_JOBS=<N>       Default worker thread count per driver (>= 1)\n  \
                       CHIP_BDD_CACHE_MODE     Default prefix cache mode (`off`, `per-thread`, `prefix-partitioned`, `shared-arc`)\n  \
                       CHIP_BDD_SEED=<u64>     Pin deterministic base seed\n  \
                       CHIP_BDD_SEEDS=<usize>  Iterations per scenario (default: 1)\n  \
                       CHIP_BDD_SEED_OFFSET=<K> Starting seed iteration index (default: 0)\n  \
                       CHIP_BDD_PREFIX_CACHE=0 Disable per-backend Given-prefix snapshot caching\n  \
                       CHIP_BDD_TRACE=1        Emit per-scenario execution value logs on passing runs\n  \
                       GITHUB_STEP_SUMMARY     Append Markdown report to GitHub Actions summary"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                if let Some(raw) = other.strip_prefix("--driver=") {
                    match DriverSelection::from_str(raw) {
                        Ok(sel) => driver_override = Some(sel),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else if let Some(raw) = other.strip_prefix("--jobs=") {
                    match parse_jobs_str(raw) {
                        Ok(n) => jobs_override = Some(n),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else if let Some(raw) = other.strip_prefix("--cache-mode=") {
                    match PrefixCacheMode::from_str(raw) {
                        Ok(mode) => cache_mode_override = Some(mode),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else if let Some(raw) = other.strip_prefix("--seed=") {
                    match parse_seed_str(raw) {
                        Ok(s) => seed_override = Some(s),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else if let Some(raw) = other.strip_prefix("--seeds=") {
                    match parse_seeds_str(raw) {
                        Ok(n) => seeds_override = Some(n),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else if let Some(raw) = other.strip_prefix("--seed-offset=") {
                    match parse_seed_offset_str(raw) {
                        Ok(k) => seed_offset_override = Some(k),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::from(2);
                        }
                    }
                } else if let Some(p) = other.strip_prefix("--report-json=") {
                    report_json_out = Some(PathBuf::from(p));
                } else if let Some(p) = other.strip_prefix("--markdown=") {
                    markdown_out = Some(PathBuf::from(p));
                } else if let Some(p) = other.strip_prefix("--trace-json=") {
                    trace_json_out = Some(PathBuf::from(p));
                } else {
                    eprintln!("error: unknown argument `{other}` (pass --help for usage)");
                    return ExitCode::from(2);
                }
            }
        }
    }

    if catalog_json && step_stats {
        eprintln!("error: --catalog-json and --step-stats are mutually exclusive");
        return ExitCode::from(2);
    }

    if json_out && !step_stats {
        eprintln!("error: --json requires --step-stats");
        return ExitCode::from(2);
    }

    if catalog_json {
        let registry = build_default_registry();
        if let Err(errors) = registry.validate_templates() {
            eprintln!(
                "error: BDD step template validation failed ({}):\n  - {}",
                errors.len(),
                errors.join("\n  - ")
            );
            return ExitCode::FAILURE;
        }
        let catalog = export_scenario_catalog(ALL_SCENARIOS, &registry);
        match serde_json::to_string_pretty(&catalog) {
            Ok(rendered) => {
                let mut stdout = std::io::stdout().lock();
                if let Err(e) = writeln!(stdout, "{rendered}")
                    && e.kind() != std::io::ErrorKind::BrokenPipe
                {
                    eprintln!("error: failed to write scenario catalog JSON: {e}");
                    return ExitCode::FAILURE;
                }
            }
            Err(e) => {
                eprintln!("error: failed to serialize scenario catalog as JSON: {e}");
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }

    if step_stats {
        let registry = build_default_registry();
        if let Err(errors) = registry.validate_templates() {
            eprintln!(
                "error: BDD step template validation failed ({}):\n  - {}",
                errors.len(),
                errors.join("\n  - ")
            );
            return ExitCode::FAILURE;
        }
        let stats = registry.step_reuse_stats(ALL_SCENARIOS);
        if json_out {
            match serde_json::to_string_pretty(&stats) {
                Ok(rendered) => {
                    let mut stdout = std::io::stdout().lock();
                    if let Err(e) = writeln!(stdout, "{rendered}")
                        && e.kind() != std::io::ErrorKind::BrokenPipe
                    {
                        eprintln!("error: failed to write step reuse stats JSON: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                Err(e) => {
                    eprintln!("error: failed to serialize step reuse stats as JSON: {e}");
                    return ExitCode::FAILURE;
                }
            }
        } else {
            print!("{}", stats.format_terminal());
        }
        return ExitCode::SUCCESS;
    }

    let selection = match driver_override {
        Some(sel) => sel,
        None => match configured_driver_selection() {
            Ok(sel) => sel,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        },
    };

    let jobs = match jobs_override {
        Some(n) => n,
        None => match configured_jobs() {
            Ok(n) => n,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        },
    };

    let cache_mode = if no_prefix_cache {
        PrefixCacheMode::Off
    } else if let Some(mode) = cache_mode_override {
        mode
    } else {
        match configured_prefix_cache_mode() {
            Ok(mode) => mode,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        }
    };

    let base_seed = seed_override.unwrap_or_else(configured_base_seed);
    let iterations = seeds_override.unwrap_or_else(configured_seed_iterations);
    let seed_offset = seed_offset_override.unwrap_or_else(configured_seed_offset);

    let capture_trace = trace_print || trace_json_out.is_some() || configured_trace_enabled();
    let report = run_default_multi_driver_report_with_seeds(
        selection,
        base_seed,
        iterations,
        RunOptions {
            capture_trace,
            jobs,
            cache_mode,
            seed_offset,
        },
    );
    print!("{}", report.format_terminal());

    let mut io_failed = false;
    if let Some(path) = report_json_out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(e) = fs::create_dir_all(parent)
        {
            eprintln!(
                "error: failed to create parent directory for report JSON '{}': {e}",
                path.display()
            );
            io_failed = true;
        }
        if !io_failed {
            let json_payload = report.to_json_report();
            match serde_json::to_string_pretty(&json_payload) {
                Ok(rendered) => {
                    if let Err(e) = fs::write(&path, format!("{rendered}\n")) {
                        eprintln!(
                            "error: failed to write report JSON to '{}': {e}",
                            path.display()
                        );
                        io_failed = true;
                    }
                }
                Err(e) => {
                    eprintln!("error: failed to serialize report JSON: {e}");
                    io_failed = true;
                }
            }
        }
    }

    if trace_print || configured_trace_enabled() {
        for r in &report.reports {
            for tr in &r.traces {
                print!("{}", tr.format_terminal());
            }
        }
    }

    if let Some(path) = trace_json_out {
        let all_traces: Vec<&ScenarioTraceRecord> = report
            .reports
            .iter()
            .flat_map(|r| r.traces.iter())
            .collect();
        match serde_json::to_string_pretty(&all_traces) {
            Ok(rendered) => {
                if let Err(e) = fs::write(&path, rendered) {
                    eprintln!(
                        "warning: failed to write trace JSON to '{}': {e}",
                        path.display()
                    );
                }
            }
            Err(e) => {
                eprintln!("warning: failed to serialize execution traces as JSON: {e}");
            }
        }
    }

    let md = report.format_markdown();
    if let Some(path) = markdown_out
        && let Err(e) = fs::write(&path, &md)
    {
        eprintln!(
            "warning: failed to write markdown report to '{}': {e}",
            path.display()
        );
    }

    if let Ok(summary_path) = env::var("GITHUB_STEP_SUMMARY")
        && !summary_path.trim().is_empty()
    {
        match fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&summary_path)
        {
            Ok(mut f) => {
                if let Err(e) = writeln!(f, "\n{md}") {
                    eprintln!("warning: failed to write GITHUB_STEP_SUMMARY '{summary_path}': {e}");
                }
            }
            Err(e) => {
                eprintln!("warning: failed to open GITHUB_STEP_SUMMARY '{summary_path}': {e}");
            }
        }
    }

    if io_failed || !report.is_ok() {
        return ExitCode::FAILURE;
    }

    let mut gate_failed = false;

    if fail_on_unsupported && report.has_unsupported() {
        let offending: Vec<String> = report
            .reports
            .iter()
            .filter(|r| r.has_unsupported())
            .map(|r| format!("{} ({})", r.driver, r.unsupported_by_driver))
            .collect();
        eprintln!(
            "error: --fail-on-unsupported parity gate failed: {} Not Yet Supported scenario(s) across driver(s): {}",
            report.total_unsupported(),
            offending.join(", ")
        );
        gate_failed = true;
    }

    if fail_on_ignored && report.has_ignored() {
        let offending: Vec<String> = report
            .reports
            .iter()
            .filter(|r| r.has_ignored())
            .map(|r| format!("{} ({})", r.driver, r.ignored_total))
            .collect();
        eprintln!(
            "error: --fail-on-ignored gate failed: {} ignored (@ignore) scenario(s) across driver(s): {}",
            report.total_ignored(),
            offending.join(", ")
        );
        gate_failed = true;
    }

    if gate_failed {
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
