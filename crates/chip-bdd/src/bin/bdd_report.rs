//! CLI runner & build-report publisher (`bdd-report`) for ChipCutter's BDD scenario suite.
//!
//! Runs every discovered scenario in [`chip_bdd::catalog::ALL_SCENARIOS`], reports exact Active
//! pass/fail, Ignored (`@ignore`) known-fail/now-passing, and Disabled (`@disabled`) counts to
//! stdout, writes a GitHub-Flavored Markdown summary when `GITHUB_STEP_SUMMARY` or
//! `--markdown <path>` is set, and exits with status `0` iff all Active scenarios pass.

use std::{env, fs, io::Write as _, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let mut markdown_out: Option<PathBuf> = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--markdown" => {
                if let Some(p) = args.next() {
                    markdown_out = Some(PathBuf::from(p));
                } else {
                    eprintln!("error: --markdown requires a file path argument");
                    return ExitCode::from(2);
                }
            }
            "--help" | "-h" => {
                println!(
                    "Usage: bdd-report [--markdown <path>]\n\n\
                     Environment variables:\n  \
                       CHIP_BDD_SEED=<u64>     Pin deterministic base seed\n  \
                       CHIP_BDD_SEEDS=<usize>  Iterations per scenario (default: 1)\n  \
                       GITHUB_STEP_SUMMARY     Append Markdown report to GitHub Actions summary"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown argument `{other}` (pass --help for usage)");
                return ExitCode::from(2);
            }
        }
    }

    let report = chip_bdd::run_default_suite_report();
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

    if report.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
