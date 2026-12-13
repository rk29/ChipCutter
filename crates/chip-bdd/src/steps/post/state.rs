//! Scenario state carried on [`crate::world::BddWorld`] for G-code post-processing,
//! machine/post profile guards, and helical thread-milling posting scenarios.

use std::{path::PathBuf, process::ExitCode};

use chip_machines::MachineDefinition;
use chip_post::{PostError, PostOutputFile, PostProfile, SwapAxisTarget};
use chip_project::{ProjectValidationReport, TempExtractGuard};
use chip_tools::Tool;

use super::extended_controls::ExtendedPostState;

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
}
