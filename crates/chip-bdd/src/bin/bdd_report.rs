//! CLI runner & multi-driver build-report publisher (`bdd-report`) for ChipCutter's BDD suite.
//!
//! Runs every discovered scenario in [`chip_bdd::catalog::ALL_SCENARIOS`] across one or all
//! UI drivers (`--driver in-process|cli|gui|all`, defaulting to `CHIP_BDD_DRIVER` or `in-process`),
//! prints a crisp multi-driver parity scoreboard table and per-driver failure/ignored details to
//! stdout, writes a GitHub-Flavored Markdown summary when `GITHUB_STEP_SUMMARY` or
//! `--markdown <path>` is set, and exits with status `0` iff all supported Active scenarios pass
//! across every selected driver (and, when `--fail-on-unsupported` is passed, zero applicable
//! scenarios report `Not Yet Supported`; and, when `--fail-on-ignored` is passed, zero `@ignore`
//! scenarios remain).

use std::{env, fs, io::Write as _, path::PathBuf, process::ExitCode, str::FromStr as _};

use chip_bdd::{DriverSelection, configured_driver_selection, run_default_multi_driver_report};

fn main() -> ExitCode {
    let mut markdown_out: Option<PathBuf> = None;
    let mut driver_override: Option<DriverSelection> = None;
    let mut fail_on_unsupported = false;
    let mut fail_on_ignored = false;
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
                        "error: --driver requires a value (`in-process`, `cli`, `gui`, or `all`)"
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
            "--fail-on-unsupported" => {
                fail_on_unsupported = true;
            }
            "--fail-on-ignored" => {
                fail_on_ignored = true;
            }
            "--help" | "-h" => {
                println!(
                    "Usage: bdd-report [--driver <in-process|cli|gui|all>] [--markdown <path>] [--fail-on-unsupported] [--fail-on-ignored]\n\n\
                     Flags:\n  \
                       --driver <sel>          Driver(s) to execute (`in-process`, `cli`, `gui`, or `all`)\n  \
                       --markdown <path>       Write GitHub-Flavored Markdown parity report to `<path>`\n  \
                       --fail-on-unsupported   Exit non-zero if any selected driver reports `Not Yet Supported > 0`\n  \
                                               (permanently out-of-surface `Not Applicable` scenarios remain allowed)\n  \
                       --fail-on-ignored       Exit non-zero if any selected driver reports `Ignored (@ignore) > 0`\n  \
                                               (enforces zero remaining `@ignore` scenarios at phase completion / release)\n\n\
                     Environment variables:\n  \
                       CHIP_BDD_DRIVER         Default driver (`in-process`, `cli`, `gui`, or `all`)\n  \
                       CHIP_BDD_SEED=<u64>     Pin deterministic base seed\n  \
                       CHIP_BDD_SEEDS=<usize>  Iterations per scenario (default: 1)\n  \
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
                } else {
                    eprintln!("error: unknown argument `{other}` (pass --help for usage)");
                    return ExitCode::from(2);
                }
            }
        }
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

    let report = run_default_multi_driver_report(selection);
    print!("{}", report.format_terminal());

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

    if !report.is_ok() {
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
