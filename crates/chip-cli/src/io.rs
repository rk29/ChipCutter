//! Thread-local stdout/stderr capture and typed exit codes for in-process CLI invocation.

use std::{cell::RefCell, fmt, process::ExitCode};

/// Numeric exit code returned by ChipCutter CLI command handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CliExitCode(pub u8);

impl CliExitCode {
    pub const SUCCESS: Self = Self(0);
    pub const FAILURE: Self = Self(1);

    /// Returns `true` iff the exit code is `0`.
    #[must_use]
    pub const fn is_success(self) -> bool {
        self.0 == 0
    }
}

impl From<CliExitCode> for ExitCode {
    fn from(code: CliExitCode) -> Self {
        Self::from(code.0)
    }
}

/// Captured result of running the real `chipcutter` CLI parser and command dispatcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliRunOutput {
    pub exit_code: u8,
    pub stdout: String,
    pub stderr: String,
}

impl CliRunOutput {
    /// Returns `true` iff `exit_code == 0`.
    #[must_use]
    pub const fn success(&self) -> bool {
        self.exit_code == 0
    }
}

#[derive(Default)]
struct CapturedStreams {
    stdout: String,
    stderr: String,
}

thread_local! {
    static CAPTURE: RefCell<Option<CapturedStreams>> = const { RefCell::new(None) };
}

/// RAII guard that captures `cli_println!` / `cli_eprintln!` on the current thread and restores
/// direct stdout/stderr forwarding even if a command unwinds.
pub(crate) struct CaptureGuard {
    prev: Option<CapturedStreams>,
    finished: bool,
}

impl CaptureGuard {
    pub(crate) fn install() -> Self {
        let prev = CAPTURE.with(|cell| cell.borrow_mut().replace(CapturedStreams::default()));
        Self {
            prev,
            finished: false,
        }
    }

    pub(crate) fn finish(mut self) -> (String, String) {
        self.finished = true;
        let current = CAPTURE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let cur = slot.take();
            *slot = self.prev.take();
            cur
        });
        match current {
            Some(s) => (s.stdout, s.stderr),
            None => (String::new(), String::new()),
        }
    }
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        if !self.finished {
            CAPTURE.with(|cell| {
                *cell.borrow_mut() = self.prev.take();
            });
        }
    }
}

/// Writes a formatted line to captured stdout when inside [`crate::run_from_args`], or real stdout.
pub(crate) fn write_stdout_line(args: fmt::Arguments<'_>) {
    let captured = CAPTURE.with(|cell| {
        if let Some(streams) = cell.borrow_mut().as_mut() {
            let _ = fmt::Write::write_fmt(&mut streams.stdout, args);
            streams.stdout.push('\n');
            true
        } else {
            false
        }
    });
    if !captured {
        println!("{args}");
    }
}

/// Writes a formatted line to captured stderr when inside [`crate::run_from_args`], or real stderr.
pub(crate) fn write_stderr_line(args: fmt::Arguments<'_>) {
    let captured = CAPTURE.with(|cell| {
        if let Some(streams) = cell.borrow_mut().as_mut() {
            let _ = fmt::Write::write_fmt(&mut streams.stderr, args);
            streams.stderr.push('\n');
            true
        } else {
            false
        }
    });
    if !captured {
        eprintln!("{args}");
    }
}

#[macro_export]
#[doc(hidden)]
macro_rules! cli_println {
    () => {
        $crate::io::write_stdout_line(format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::io::write_stdout_line(format_args!($($arg)*))
    };
}

#[macro_export]
#[doc(hidden)]
macro_rules! cli_eprintln {
    () => {
        $crate::io::write_stderr_line(format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::io::write_stderr_line(format_args!($($arg)*))
    };
}
