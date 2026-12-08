//! User-editable TOML post-processor profiles, ATC vs. split-by-tool partitioning,
//! modal state tracking, arc splitting, and G-code emission (`chip-post`).

#![deny(unsafe_code)]

mod cycles_arcs;
pub(crate) mod emitter;
mod modal;
pub(crate) mod partition;
pub(crate) mod profile;
pub(crate) mod rotary;

pub use emitter::post_process_setup;
pub use partition::{
    OperationPostInput, PostFixtureDatumSummary, PostOutputFile, PostRotarySetup, PostStockSummary,
    SetupPostInput, sanitize_file_extension, validate_safe_output_filename,
};
pub use profile::{
    ArcCenterMode, BUILTIN_CARVERA_4AXIS_TOML, BUILTIN_CARVERA_TOML, BUILTIN_GRBL_TOML,
    CommentStyle, LineNumberConfig, PostError, PostProfile, PostProfileSource, PostUnits,
    SwapAxisTarget, ToolChangeMode, allocate_unique_custom_post_id, builtin_post_profiles,
    clone_post_profile, delete_user_post_profile, delete_user_post_profile_in,
    export_post_profile_to_path, import_post_profile_from_path, import_post_profile_from_path_in,
    is_builtin_post_id, load_available_post_profiles, load_available_post_profiles_in,
    resolve_post_profile, resolve_post_profile_cli_override, save_user_post_profile,
    save_user_post_profile_in, user_post_profiles_dir,
};
