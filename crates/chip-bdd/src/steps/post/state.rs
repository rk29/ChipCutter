//! Scenario state carried on [`crate::world::BddWorld`] for G-code post-processing,
//! machine/post profile guards, and helical thread-milling posting scenarios.

use std::{path::PathBuf, process::ExitCode};

use chip_machines::MachineDefinition;
use chip_post::{PostError, PostOutputFile, PostProfile, SwapAxisTarget};
use chip_project::{ProjectValidationReport, TempExtractGuard};
use chip_tools::Tool;

use super::{
    dialects_and_datum::PostDialectsDatumState, extended_controls::ExtendedPostState,
    portable_profiles::PortableProfilesState,
};

/// G-code post-processing and machine definition BDD state carried on [`crate::world::BddWorld`].
#[derive(Default)]
pub struct PostState {
    // Inch native canned drill vs expanded drill cycles
    pub expected_drill_holes_wcs_mm: Vec<[f64; 3]>,
    pub drill_native_inch_files: Vec<PostOutputFile>,
    pub drill_expanded_inch_files: Vec<PostOutputFile>,

    // Simultaneous 4th-axis G93 vs rotary-wrap linear-axis mapping
    pub rotary_4axis_files: Vec<PostOutputFile>,
    pub rotary_wrap_files: Vec<PostOutputFile>,
    pub rotary_wrap_swap_target: Option<SwapAxisTarget>,

    // Built-in post-processor profile guards & cloning
    pub builtin_post_profile: Option<PostProfile>,
    pub post_guard_temp_guard: Option<TempExtractGuard>,
    pub post_guard_cfg_dir: Option<PathBuf>,
    pub post_guard_save_err: Option<PostError>,
    pub post_guard_delete_err: Option<PostError>,
    pub post_guard_shadow_clone_err: Option<PostError>,
    pub post_guard_custom_id: String,
    pub post_guard_custom_name: String,
    pub post_guard_expected_decimals: usize,
    pub post_guard_reloaded_custom: Option<PostProfile>,
    pub post_guard_custom_deleted: bool,

    // Empty setup & unsafe injected control characters
    pub unsafe_ctrl_profile: Option<PostProfile>,
    pub empty_setup_post_err: Option<String>,
    pub ctrl_char_post_err: Option<String>,

    // CLI build pre-post simulation crash gate
    pub cli_temp_guard: Option<TempExtractGuard>,
    pub cli_project_path: Option<PathBuf>,
    pub cli_output_dir: Option<PathBuf>,
    pub cli_build_exit: Option<ExitCode>,

    // Built-in machine profile guards & cloning
    pub builtin_machine: Option<MachineDefinition>,
    pub machine_guard_temp_guard: Option<TempExtractGuard>,
    pub machine_guard_cfg_dir: Option<PathBuf>,
    pub machine_guard_save_err: Option<String>,
    pub machine_guard_delete_err: Option<String>,
    pub machine_guard_shadow_clone_err: Option<String>,
    pub machine_guard_custom_id: String,
    pub machine_guard_custom_name: String,
    pub machine_guard_expected_x_travel_mm: f64,
    pub machine_guard_expected_tool_count: usize,
    pub machine_guard_reloaded_custom: Option<MachineDefinition>,
    pub machine_guard_builtin_still_readonly: bool,

    // Travel-envelope validation warning
    pub travel_target_machine: Option<MachineDefinition>,
    pub travel_validation_report: Option<ProjectValidationReport>,

    // Helical thread-milling post-processing
    pub thread_tool: Option<Tool>,
    pub thread_pitch_mm: f64,
    pub thread_revs: usize,
    pub thread_posted_split: Vec<(String, PostProfile, Vec<PostOutputFile>)>,
    pub thread_posted_native: Option<(String, PostProfile, Vec<PostOutputFile>)>,

    // Extended Carvera, formatting controls, profile portability, & machine limit checks (p44-m3)
    pub extended: ExtendedPostState,

    // Fixture datum/probe headers, arc center/linearization modes, & ReplaceX rotary wrap
    pub dialects_datum: PostDialectsDatumState,

    // Machine preamble overrides, divergence policy, & unambiguous portable profile refs
    pub portable: PortableProfilesState,
}

impl PostState {
    /// Clones pure-data post-processing state for [`crate::prefix_cache::PrefixSnapshot`],
    /// returning `None` if any RAII [`TempExtractGuard`] handle is currently held.
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.post_guard_temp_guard.is_some()
            || self.cli_temp_guard.is_some()
            || self.machine_guard_temp_guard.is_some()
        {
            return None;
        }
        Some(Self {
            expected_drill_holes_wcs_mm: self.expected_drill_holes_wcs_mm.clone(),
            drill_native_inch_files: self.drill_native_inch_files.clone(),
            drill_expanded_inch_files: self.drill_expanded_inch_files.clone(),
            rotary_4axis_files: self.rotary_4axis_files.clone(),
            rotary_wrap_files: self.rotary_wrap_files.clone(),
            rotary_wrap_swap_target: self.rotary_wrap_swap_target,
            builtin_post_profile: self.builtin_post_profile.clone(),
            post_guard_temp_guard: None,
            post_guard_cfg_dir: self.post_guard_cfg_dir.clone(),
            post_guard_save_err: self.post_guard_save_err.clone(),
            post_guard_delete_err: self.post_guard_delete_err.clone(),
            post_guard_shadow_clone_err: self.post_guard_shadow_clone_err.clone(),
            post_guard_custom_id: self.post_guard_custom_id.clone(),
            post_guard_custom_name: self.post_guard_custom_name.clone(),
            post_guard_expected_decimals: self.post_guard_expected_decimals,
            post_guard_reloaded_custom: self.post_guard_reloaded_custom.clone(),
            post_guard_custom_deleted: self.post_guard_custom_deleted,
            unsafe_ctrl_profile: self.unsafe_ctrl_profile.clone(),
            empty_setup_post_err: self.empty_setup_post_err.clone(),
            ctrl_char_post_err: self.ctrl_char_post_err.clone(),
            cli_temp_guard: None,
            cli_project_path: self.cli_project_path.clone(),
            cli_output_dir: self.cli_output_dir.clone(),
            cli_build_exit: self.cli_build_exit,
            builtin_machine: self.builtin_machine.clone(),
            machine_guard_temp_guard: None,
            machine_guard_cfg_dir: self.machine_guard_cfg_dir.clone(),
            machine_guard_save_err: self.machine_guard_save_err.clone(),
            machine_guard_delete_err: self.machine_guard_delete_err.clone(),
            machine_guard_shadow_clone_err: self.machine_guard_shadow_clone_err.clone(),
            machine_guard_custom_id: self.machine_guard_custom_id.clone(),
            machine_guard_custom_name: self.machine_guard_custom_name.clone(),
            machine_guard_expected_x_travel_mm: self.machine_guard_expected_x_travel_mm,
            machine_guard_expected_tool_count: self.machine_guard_expected_tool_count,
            machine_guard_reloaded_custom: self.machine_guard_reloaded_custom.clone(),
            machine_guard_builtin_still_readonly: self.machine_guard_builtin_still_readonly,
            travel_target_machine: self.travel_target_machine.clone(),
            travel_validation_report: self.travel_validation_report.clone(),
            thread_tool: self.thread_tool.clone(),
            thread_pitch_mm: self.thread_pitch_mm,
            thread_revs: self.thread_revs,
            thread_posted_split: self.thread_posted_split.clone(),
            thread_posted_native: self.thread_posted_native.clone(),
            extended: self.extended.clone_pure_snapshot()?,
            dialects_datum: self.dialects_datum.clone(),
            portable: self.portable.clone_pure_snapshot()?,
        })
    }
}
