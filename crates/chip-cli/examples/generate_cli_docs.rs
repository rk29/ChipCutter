//! Pure-Rust deterministic generator for `docs/cli-reference.html` and `docs/cli-reference.md`.
//!
//! Usage:
//! - Regenerate in place:
//!   `cargo run --locked -p chip-cli --example generate_cli_docs`
//! - Verify byte-exact sync without modifying disk:
//!   `cargo run --locked -p chip-cli --example generate_cli_docs -- --check`

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use chip_cli::docgen::{
    cli_docs_paths, extract_cli_schema, render_cli_reference_html, render_cli_reference_markdown,
};

fn repo_root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    Ok(manifest_dir.join("..").join("..").canonicalize()?)
}

fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let mut check_only = false;
    let mut out_root: Option<PathBuf> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check_only = true,
            "--repo-root" => {
                let value = args
                    .next()
                    .ok_or("--repo-root requires a directory path argument")?;
                out_root = Some(PathBuf::from(value));
            }
            "-h" | "--help" => {
                println!(
                    "Usage: cargo run --locked -p chip-cli --example generate_cli_docs [-- --check] [--repo-root <DIR>]"
                );
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(format!(
                    "unknown argument '{other}' (expected --check or --repo-root)"
                )
                .into());
            }
        }
    }

    let root = match out_root {
        Some(path) => path,
        None => repo_root()?,
    };
    let (html_path, md_path) = cli_docs_paths(&root);

    let schema = extract_cli_schema();
    let html = render_cli_reference_html(&schema);
    let md = render_cli_reference_markdown(&schema);

    if check_only {
        let mut stale = Vec::new();
        match fs::read_to_string(&html_path) {
            Ok(existing) if existing == html => {}
            Ok(_) => stale.push(html_path.display().to_string()),
            Err(_) => stale.push(format!("{} (missing)", html_path.display())),
        }
        match fs::read_to_string(&md_path) {
            Ok(existing) if existing == md => {}
            Ok(_) => stale.push(md_path.display().to_string()),
            Err(_) => stale.push(format!("{} (missing)", md_path.display())),
        }
        if !stale.is_empty() {
            eprintln!("CLI reference documentation is out of sync:");
            for path in &stale {
                eprintln!("  - {path}");
            }
            eprintln!(
                "Regenerate with: cargo run --locked -p chip-cli --example generate_cli_docs"
            );
            return Ok(ExitCode::FAILURE);
        }
        println!(
            "CLI reference docs are up to date ({} top-level, {} total commands, {} flags).",
            schema.total_top_level_commands, schema.total_command_nodes, schema.total_options
        );
        return Ok(ExitCode::SUCCESS);
    }

    if let Some(parent) = html_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&html_path, html.as_bytes())?;
    fs::write(&md_path, md.as_bytes())?;

    println!(
        "Generated CLI reference ({} top-level commands, {} total nodes, {} leaf commands, {} args/flags):",
        schema.total_top_level_commands,
        schema.total_command_nodes,
        schema.total_leaf_commands,
        schema.total_options
    );
    println!("  - {} ({} bytes)", html_path.display(), html.len());
    println!("  - {} ({} bytes)", md_path.display(), md.len());

    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
