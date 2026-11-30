//! Library entry exposing ChipCutter CLI parser, command dispatcher, captured runner
//! (`run_from_args`), and command handlers for in-process and BDD CLI driver execution.

pub mod cli;
pub mod commands;
pub mod io;

pub use cli::{
    AdvisorCommands, BundleCommands, BundlePackArgs, BundleUnpackArgs, Cli, Commands, GenerateArgs,
    KeepoutCommands, MachineCommands, MeasureArgs, OpCommands, PostCommands, ProjectCommands,
    ReachArgs, ReloadStepArgs, SetupCommands, SketchCommands, ToolCommands, ToolPresetCommands,
    ValidateArgs, WorkholdingCommands, WorkholdingListArgs, dispatch_cli, run_env, run_from_args,
};
pub use io::{CliExitCode, CliRunOutput};
