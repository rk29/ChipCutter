//! Dialog-free programmatic headless action hooks on [`ChipCutterApp`].
//!
//! Every entry point in this module mirrors real interactive GUI state transitions and worker
//! pipelines while bypassing OS `rfd` dialogs and respecting `suppress_prefs_save == true` so
//! headless BDD / integration runs never mutate `$HOME/.config/chipcutter`.

mod analysis;
mod fixture_plate;
mod io;
mod loader_viewport_obs;
mod measurement;
mod pipeline;
mod profiles_tools;
mod setup_sketch;
mod sketch_transform;
#[cfg(test)]
mod tests;
mod ui_actions;
mod ui_drive;
mod workholding;

use std::time::{Duration, Instant};

use chip_cad::CadDocument;
use chip_cam::{Operation, Setup};
use chip_project::{CommandOutcome, ProjectCommand, ProjectSession};

pub use pipeline::{
    HeadlessBackgroundCancelObservation, HeadlessBackgroundGenObservation, HeadlessGenerateOutcome,
};
pub use profiles_tools::HeadlessFeedsEval;

use crate::app::{ChipCutterApp, modals::ModalStates, tabs::ProjectTab};

pub(super) fn unexpected_outcome_err(cmd: &str, other: &CommandOutcome) -> String {
    format!("unexpected {cmd} outcome: {other:?}")
}

macro_rules! extract_outcome {
    ($outcome:expr, $pat:pat $(if $guard:expr)? => $val:expr, $cmd:expr) => {
        match $outcome {
            $pat $(if $guard)? => Ok($val),
            other => Err(crate::app::headless_api::unexpected_outcome_err(
                $cmd, &other,
            )),
        }
    };
}
pub(super) use extract_outcome;

impl ChipCutterApp {
    /// Returns a shared reference to the active project tab or `"no active project tab"`.
    pub(super) fn active_tab_checked(&self) -> Result<&ProjectTab, String> {
        self.tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())
    }

    /// Returns a mutable reference to the active project tab or `"no active project tab"`.
    pub(super) fn active_tab_mut_checked(&mut self) -> Result<&mut ProjectTab, String> {
        self.tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())
    }

    /// Returns the active project tab index or `"no active project tab"`.
    pub(super) fn active_tab_idx_checked(&self) -> Result<usize, String> {
        self.tab_manager
            .active_tab_idx
            .ok_or_else(|| "no active project tab".to_string())
    }

    /// Executes `cmd` on the active tab and invalidates scene & G-code preview caches.
    pub(super) fn run_tab_cmd(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, String> {
        let out = self
            .active_tab_mut_checked()?
            .execute_command(cmd)
            .map_err(|e| e.to_string())?;
        self.invalidate_headless_preview_caches();
        Ok(out)
    }

    /// Clears cached frame geometry and 2D/3D selection boundary previews after scene edits.
    pub(super) fn invalidate_headless_scene_caches(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.workers.cached_frame_geo = None;
            tab.workers.boundary_preview_cache.clear();
        }
    }

    /// Clears scene caches plus the cached G-code preview panel output.
    pub(super) fn invalidate_headless_preview_caches(&mut self) {
        self.invalidate_headless_scene_caches();
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.gcode_panel.invalidate_preview();
        }
    }

    /// Validates that `setup_idx` refers to an existing setup in the active tab's project.
    pub(super) fn validate_setup_idx(&self, setup_idx: usize) -> Result<(), String> {
        if setup_idx >= self.active_tab_checked()?.project().setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        Ok(())
    }

    /// Returns a shared reference to the active tab's `project.setups[setup_idx]` or an indexed error.
    pub(super) fn setup_checked(&self, setup_idx: usize) -> Result<&Setup, String> {
        self.active_tab_checked()?
            .project()
            .setups
            .get(setup_idx)
            .ok_or_else(|| format!("invalid setup index {setup_idx}"))
    }

    /// Resolves `(setup, operation)` references by index or returns a formatted bounds error.
    pub(super) fn setup_op_checked(
        &self,
        setup_idx: usize,
        op_idx: usize,
    ) -> Result<(&Setup, &Operation), String> {
        let setup = self.setup_checked(setup_idx)?;
        let op = setup
            .operations
            .get(op_idx)
            .ok_or_else(|| format!("invalid operation index {op_idx} for setup {setup_idx}"))?;
        Ok((setup, op))
    }

    /// Shared harness for headless workholding wizards: validates that a CAD model or sketch is
    /// loaded, clamps `active_setup_idx`, invokes `run` against `&mut ProjectSession`, and
    /// invalidates scene caches.
    pub(super) fn run_workholding_wizard_harness<R>(
        &mut self,
        run: impl FnOnce(
            &mut ModalStates,
            &mut ProjectSession,
            &CadDocument,
            usize,
        ) -> Result<R, String>,
    ) -> Result<R, String> {
        let (cad_doc, _) = self
            .effective_cad_arc()
            .ok_or_else(|| "Load a STEP/mesh model or 2D Sketch first.".to_string())?;
        let tab_idx = self.active_tab_idx_checked()?;
        let tab = self
            .tab_manager
            .project_tab_at_mut(tab_idx)
            .ok_or_else(|| "Active tab is not a CAM project tab.".to_string())?;
        let setup_idx = tab
            .selection
            .active_setup_idx
            .min(tab.project().setups.len().saturating_sub(1));
        let result = run(
            &mut self.modals,
            &mut tab.doc_session,
            cad_doc.as_ref(),
            setup_idx,
        )?;
        self.invalidate_headless_scene_caches();
        Ok(result)
    }

    /// Polls background jobs until `is_busy(self)` becomes `false` or `timeout` elapses.
    pub(super) fn poll_until_settled(
        &mut self,
        ctx: &egui::Context,
        timeout: Duration,
        is_busy: impl Fn(&Self) -> bool,
        what: &str,
    ) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        while is_busy(self) && Instant::now() < deadline {
            self.poll_background_jobs(ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.poll_background_jobs(ctx);
        if is_busy(self) {
            return Err(format!("{what} timed out after {} ms", timeout.as_millis()));
        }
        Ok(())
    }
}
