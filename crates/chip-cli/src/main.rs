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
        assert!(
            std::mem::size_of::<Cli>() <= 64,
            "Cli struct grew to {} bytes (> 64 bytes); box large clap payloads!",
            std::mem::size_of::<Cli>()
        );
        assert!(
            std::mem::size_of::<Commands>() <= 32,
            "Commands enum grew to {} bytes (> 32 bytes); box large subcommands!",
            std::mem::size_of::<Commands>()
        );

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
                    // M101 subcommands & extensions
                    vec![
                        "chipcutter",
                        "generate",
                        "job.chip.toml",
                        "--setup",
                        "setup_1",
                        "--op",
                        "op_1",
                        "--emit-cl",
                        "cl.json",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "measure",
                        "part.step",
                        "--bore",
                        "4",
                        "--units",
                        "mm",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "measure",
                        "part.step",
                        "--bores",
                        "4,5",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "measure",
                        "part.step",
                        "--faces",
                        "0,1",
                        "--json",
                    ],
                    vec!["chipcutter", "measure", "part.step", "--entities", "--json"],
                    vec![
                        "chipcutter",
                        "reach",
                        "job.chip.toml",
                        "--setup",
                        "setup_1",
                        "--tool",
                        "T1",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "reach",
                        "job.chip.toml",
                        "--op",
                        "op_1",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "advisor",
                        "check",
                        "job.chip.toml",
                        "--machine",
                        "milo-1.5",
                        "--setup",
                        "setup_1",
                        "--op",
                        "op_1",
                        "--strict",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "advisor",
                        "fix",
                        "job.chip.toml",
                        "--setup",
                        "setup_1",
                        "--all",
                        "-o",
                        "fixed.chip.toml",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "posts",
                        "list",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec!["chipcutter", "posts", "inspect", "grbl", "--json"],
                    vec![
                        "chipcutter",
                        "posts",
                        "clone",
                        "grbl",
                        "my_grbl",
                        "--name",
                        "My GRBL",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "posts",
                        "edit",
                        "my_grbl",
                        "--extension",
                        "gcode",
                        "--units",
                        "in",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "posts",
                        "delete",
                        "my_grbl",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "posts",
                        "export",
                        "grbl",
                        "-o",
                        "grbl.post.toml",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "posts",
                        "import",
                        "grbl.post.toml",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "machines",
                        "list",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "machines",
                        "edit",
                        "my-milo",
                        "--max-rpm",
                        "24000",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "machines",
                        "delete",
                        "my-milo",
                        "--config-dir",
                        "/tmp/c",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "tools",
                        "calc",
                        "--diameter",
                        "6.0",
                        "--flutes",
                        "3",
                        "--sfm",
                        "200",
                        "--chipload",
                        "0.04",
                        "--ae",
                        "0.6",
                        "--max-thinning-mult",
                        "2.5",
                        "--json",
                    ],
                    vec![
                        "chipcutter",
                        "tools",
                        "match-preset",
                        "--project",
                        "job.chip.toml",
                        "--tool",
                        "T1",
                        "--material",
                        "aluminum-6063-t5",
                        "--json",
                    ],
                    vec!["chipcutter", "tools", "materials", "--json"],
                    vec![
                        "chipcutter",
                        "simulate",
                        "job.chip.toml",
                        "--setup",
                        "setup_1",
                        "--engine",
                        "tri-dexel",
                        "--smooth-preview",
                        "--export-stock-stl",
                        "stock.stl",
                        "--probe-ray",
                        "0,0,-50,0,0,1",
                        "--probe-ray",
                        "5,5,-50,0,0,1",
                        "--verify-tabs",
                        "--initial-stock-from-part",
                        "--json",
                    ],
                    vec!["chipcutter", "inspect", "part.step", "--json"],
                    vec!["chipcutter", "reload-step", "job.chip.toml", "--json"],
                ] {
                    Cli::try_parse_from(&argv)
                        .unwrap_or_else(|e| panic!("failed to parse {argv:?}: {e}"));
                }
            })
            .expect("spawn stack-check thread");
        handle.join().expect("stack-check thread panicked");
    }
}
