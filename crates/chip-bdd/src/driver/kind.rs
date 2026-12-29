//! Driver selection types and uniform `UnsupportedByDriver` / `NotApplicableToDriver` helpers.

use std::{env, fmt, str::FromStr};

use crate::registry::StepError;

use super::{BddDriver, CliDriver, GuiDriver, InProcessDriver, McpDriver};

/// Supported user-interface drivers for executing `behavior/**/*.feature` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverKind {
    /// Direct in-process Rust crate API execution (default).
    InProcess,
    /// Real `chipcutter` CLI invocation (`chip_cli::run_from_args`) over scoped disk workspaces.
    Cli,
    /// Headless `egui` / `wgpu` GUI driver exercising interactive UI controls and viewport workflows.
    Gui,
    /// Real `chip-mcp` JSON-RPC 2.0 server (`McpServer<HeadlessMcpBackend>`) over scoped workspaces.
    Mcp,
}

impl DriverKind {
    /// Ordered list of all available drivers (used by `--driver all` parity reports).
    pub const ALL: [Self; 4] = [Self::InProcess, Self::Cli, Self::Gui, Self::Mcp];

    /// Canonical lowercase CLI/env identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in-process",
            Self::Cli => "cli",
            Self::Gui => "gui",
            Self::Mcp => "mcp",
        }
    }

    /// Instantiates a fresh boxed [`BddDriver`] for this driver kind.
    #[must_use]
    pub fn create_driver(self) -> Box<dyn BddDriver> {
        match self {
            Self::InProcess => Box::new(InProcessDriver::new()),
            Self::Cli => Box::new(CliDriver::new()),
            Self::Gui => Box::new(GuiDriver::new()),
            Self::Mcp => Box::new(McpDriver::new()),
        }
    }
}

impl fmt::Display for DriverKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DriverKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "in-process" | "in_process" | "inprocess" => Ok(Self::InProcess),
            "cli" => Ok(Self::Cli),
            "gui" => Ok(Self::Gui),
            "mcp" => Ok(Self::Mcp),
            other => Err(format!(
                "invalid BDD driver `{other}` (expected `in-process`, `cli`, `gui`, or `mcp`)"
            )),
        }
    }
}

/// Driver selection parsed from `CHIP_BDD_DRIVER` or `bdd-report --driver <...>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverSelection {
    Single(DriverKind),
    All,
}

impl DriverSelection {
    /// Expands this selection into the ordered list of [`DriverKind`]s to execute.
    #[must_use]
    pub fn drivers(self) -> Vec<DriverKind> {
        match self {
            Self::Single(d) => vec![d],
            Self::All => DriverKind::ALL.to_vec(),
        }
    }
}

impl fmt::Display for DriverSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Single(d) => d.fmt(f),
            Self::All => f.write_str("all"),
        }
    }
}

impl FromStr for DriverSelection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let norm = s.trim().to_ascii_lowercase();
        if norm == "all" {
            Ok(Self::All)
        } else {
            DriverKind::from_str(&norm).map(Self::Single)
        }
    }
}

/// Reads `CHIP_BDD_DRIVER` (defaulting to [`DriverSelection::Single(DriverKind::InProcess)`]).
pub fn configured_driver_selection() -> Result<DriverSelection, String> {
    match env::var("CHIP_BDD_DRIVER") {
        Ok(raw) if !raw.trim().is_empty() => DriverSelection::from_str(&raw),
        _ => Ok(DriverSelection::Single(DriverKind::InProcess)),
    }
}

/// Helper for returning a uniform [`StepError::UnsupportedByDriver`].
#[must_use]
pub fn unsupported(driver: DriverKind, action: impl Into<String>) -> StepError {
    StepError::UnsupportedByDriver {
        driver,
        action: action.into(),
    }
}

/// Helper for returning a uniform [`StepError::NotApplicableToDriver`] for behaviors that
/// permanently belong to a different interface surface (e.g., pointer/viewport GUI interactions
/// under [`DriverKind::Cli`], or CLI-only build flags under [`DriverKind::Gui`]).
#[must_use]
pub fn not_applicable(driver: DriverKind, action: impl Into<String>) -> StepError {
    StepError::NotApplicableToDriver {
        driver,
        action: action.into(),
    }
}
