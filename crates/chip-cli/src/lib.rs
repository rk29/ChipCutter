//! Library entry exposing ChipCutter CLI parser, command dispatcher, captured runner
//! (`run_from_args`), and command handlers for in-process and BDD CLI driver execution.

pub(crate) mod cli;
pub mod commands;
pub mod docgen;
pub(crate) mod io;

pub use cli::{Cli, Commands, run_env, run_from_args};
pub use io::CliRunOutput;
