//! User-editable TOML post-processor profiles, ATC vs. split-by-tool partitioning,
//! modal state tracking, arc splitting, and G-code emission (`chip-post`).

#![deny(unsafe_code)]

pub mod commands;
mod cycles_arcs;
pub(crate) mod emitter;
mod modal;
pub(crate) mod partition;
pub(crate) mod profile;
pub(crate) mod rotary;

pub use chip_tools::{PostProfileRef, ProfileRefError};
pub use commands::{PostProfileCommand, PostProfileError, PostProfileOutcome, PostProfileSession};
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

#[cfg(test)]
mod dependency_boundary_tests {
    #[test]
    fn chip_post_manifest_respects_typed_cl_boundary() {
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let raw = std::fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest_path.display()));
        let parsed: toml::Value = toml::from_str(&raw)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", manifest_path.display()));
        let deps = parsed
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .unwrap_or_else(|| {
                panic!(
                    "missing [dependencies] table in {}",
                    manifest_path.display()
                )
            });

        let allowed_workspace: &[&str] = &["chip-cl", "chip-math", "chip-tools"];
        let allowed_external: &[&str] = &["serde", "thiserror", "toml"];

        for dep in deps.keys() {
            if dep.starts_with("chip-") {
                assert!(
                    allowed_workspace.contains(&dep.as_str()),
                    "chip-post must only depend on {allowed_workspace:?} among workspace crates, found `{dep}`"
                );
            } else {
                assert!(
                    allowed_external.contains(&dep.as_str()),
                    "unexpected external dependency `{dep}` in chip-post/Cargo.toml (allowed: {allowed_external:?})"
                );
            }
        }
    }
}
