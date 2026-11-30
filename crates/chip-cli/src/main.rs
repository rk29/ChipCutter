use std::process::ExitCode;

#[cfg(test)]
use chip_cli::{Cli, Commands};
#[cfg(test)]
use clap::Parser;

fn main() -> ExitCode {
    chip_cli::run_env()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    /// Windows binaries default to a 1 MiB main-thread stack. Building clap's
    /// subcommand graph in an unoptimized debug build must stay well below that
    /// threshold (checked here with a 768 KiB stack) so CLI invocations never
    /// overflow the stack on Windows.
    #[test]
    fn cli_parser_fits_inside_small_windows_stack() {
        let handle = std::thread::Builder::new()
            .name("cli-small-stack-check".to_string())
            .stack_size(768 * 1024)
            .spawn(|| {
                Cli::command().debug_assert();

                let parsed_import_2d = Cli::try_parse_from([
                    "chipcutter",
                    "import-2d",
                    "panel.dxf",
                    "-o",
                    "out.chip.toml",
                    "--project",
                    "base.chip.toml",
                    "--thickness",
                    "12.5",
                ])
                .expect("import-2d flags must parse");
                match parsed_import_2d.command {
                    Commands::Import2d(args) => {
                        assert_eq!(
                            args.existing_project.as_deref(),
                            Some(std::path::Path::new("base.chip.toml"))
                        );
                        assert!((args.sheet_thickness_mm - 12.5).abs() < 1e-9);
                    }
                    other => panic!("expected Import2d, got {other:?}"),
                }

                let parsed_build = Cli::try_parse_from([
                    "chipcutter",
                    "build",
                    "job.chip.toml",
                    "-o",
                    "gcode_out",
                    "--setup",
                    "Setup 1",
                    "--post",
                    "linuxcnc",
                    "--allow-warnings",
                ])
                .expect("build flags must parse");
                match parsed_build.command {
                    Commands::Build(args) => {
                        assert_eq!(args.setup_filter.as_deref(), Some("Setup 1"));
                        assert_eq!(args.post_override.as_deref(), Some("linuxcnc"));
                        assert!(args.allow_warnings);
                    }
                    other => panic!("expected Build, got {other:?}"),
                }

                for argv in [
                    vec![
                        "chipcutter",
                        "transform-model",
                        "job.chip.toml",
                        "--rot-x",
                        "-90",
                        "--center-xy",
                    ],
                    vec![
                        "chipcutter",
                        "workholding",
                        "add-vise",
                        "job.chip.toml",
                        "--parallels",
                    ],
                    vec![
                        "chipcutter",
                        "workholding",
                        "add-clamp",
                        "job.chip.toml",
                        "--x",
                        "-10",
                        "--y",
                        "20",
                    ],
                    vec![
                        "chipcutter",
                        "workholding",
                        "add-spoilboard",
                        "job.chip.toml",
                    ],
                    vec![
                        "chipcutter",
                        "workholding",
                        "flip-jig",
                        "job.chip.toml",
                        "--count",
                        "4",
                    ],
                    vec![
                        "chipcutter",
                        "workholding",
                        "soft-jaws",
                        "job.chip.toml",
                        "--add-setup",
                    ],
                    vec!["chipcutter", "list-posts"],
                    vec![
                        "chipcutter",
                        "validate",
                        "job.chip.toml",
                        "--physics",
                        "--strict-physics",
                        "--json",
                    ],
                ] {
                    Cli::try_parse_from(&argv)
                        .unwrap_or_else(|e| panic!("failed to parse {argv:?}: {e}"));
                }
            })
            .expect("spawn stack-check thread");
        handle.join().expect("stack-check thread panicked");
    }
}
