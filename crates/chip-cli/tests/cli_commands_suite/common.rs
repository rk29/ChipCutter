#![allow(dead_code)]

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::{CliRunOutput, run_from_args};
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TempDirGuard(pub PathBuf);

impl TempDirGuard {
    pub fn new(label: &str) -> Self {
        let dir = fresh_temp_dir(label);
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn fresh_temp_dir(label: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_cli_suite_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

pub fn cli_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_chipcutter"))
}

pub fn run_raw(args: &[&str]) -> CliRunOutput {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("chipcutter");
    full.extend_from_slice(args);
    run_from_args(full)
}

pub fn run_ok(args: &[&str]) -> String {
    let out = run_raw(args);
    assert_eq!(
        out.exit_code,
        0,
        "command `chipcutter {}` failed (exit={}):\nSTDOUT:\n{}\nSTDERR:\n{}",
        args.join(" "),
        out.exit_code,
        out.stdout,
        out.stderr
    );
    out.stdout
}

pub fn run_fail(args: &[&str]) -> String {
    let out = run_raw(args);
    assert_ne!(
        out.exit_code,
        0,
        "command `chipcutter {}` unexpectedly succeeded:\nSTDOUT:\n{}\nSTDERR:\n{}",
        args.join(" "),
        out.stdout,
        out.stderr
    );
    format!("{}\n{}", out.stdout, out.stderr)
}

pub fn run_json(args: &[&str]) -> Value {
    let stdout = run_ok(args);
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON from `chipcutter {}`: {e}\nRAW:\n{stdout}",
            args.join(" ")
        )
    })
}

pub fn run_fail_json(args: &[&str]) -> Value {
    let out = run_raw(args);
    assert!(
        !out.success(),
        "expected non-zero exit for `chipcutter {}`, got 0\nstdout:\n{}",
        args.join(" "),
        out.stdout
    );
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "expected structured JSON error from `chipcutter {}`: {e}\nstdout:\n{}\nstderr:\n{}",
            args.join(" "),
            out.stdout,
            out.stderr
        )
    })
}

pub fn generate_tutorial_project(dir: &Path, slug: &str) -> (PathBuf, PathBuf) {
    let step_path = dir.join(format!("{slug}.step"));
    let proj_path = dir.join(format!("{slug}.chip.toml"));
    run_ok(&[
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--tutorial",
        slug,
        "--project-out",
        proj_path.to_str().unwrap(),
    ]);
    (step_path, proj_path)
}

pub fn seed_sample_3d_project(dir: &Path) -> PathBuf {
    let step_path = dir.join("plate.step");
    let proj_path = dir.join("job.chip.toml");
    run_ok(&[
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--project-out",
        proj_path.to_str().unwrap(),
    ]);
    proj_path
}

pub fn create_pure2d_project(dir: &Path, cfg_dir: &Path, name: &str) -> PathBuf {
    let proj_path = dir.join(format!("{name}.chip.toml"));
    let p = proj_path.to_str().unwrap();
    let cfg = cfg_dir.to_str().unwrap();
    run_json(&[
        "project",
        "new",
        p,
        "--name",
        name,
        "--machine",
        "generic",
        "--config-dir",
        cfg,
        "--material",
        "aluminum-6061-t6",
        "--pure-2d",
        "--stock-x",
        "120",
        "--stock-y",
        "80",
        "--stock-z",
        "10",
        "--json",
    ]);
    proj_path
}
