//! Canonical machine and post-processor profile resolvers, machine preamble/postamble G-code
//! override composition, and post-switch divergence detection (`chip-project`).
//!
//! Bridges `chip-machines` and `chip-post` strictly inside `chip-project` so those two core
//! crates remain 100% decoupled (`AGENTS.md` §2.7).

use std::path::{Path, PathBuf};

use chip_machines::{
    DEFAULT_MACHINE_ID, MachineDefinition, MachineStorageError, PostSwitchGCodeDivergence,
    check_post_switch_gcode_divergence, resolve_machine_definition_in, user_machines_dir,
};
use chip_post::{
    PostError, PostProfile, PostProfileSource, load_available_post_profiles_in,
    user_post_profiles_dir,
};
use chip_tools::{
    MACHINE_FILE_SUFFIX, MachineRef, POST_FILE_SUFFIX, PostProfileRef, ProfileRefError,
    TOOLS_FILE_SUFFIX, Tool, ToolLibrary, ToolStorageError, resolve_contained_profile_path,
    validate_explicit_profile_file_arg, validate_preset_id_not_path,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::document::ProjectDocument;

/// Errors raised while resolving project/setup machine or post-processor profiles.
#[derive(Debug, Error)]
pub enum ProfileResolutionError {
    #[error(transparent)]
    ProfileRef(#[from] ProfileRefError),
    #[error("missing external {kind} '{path}' (resolved to '{resolved_path}')", resolved_path = resolved_path.display())]
    MissingExternalProfileFile {
        kind: &'static str,
        path: String,
        resolved_path: PathBuf,
    },
    #[error(transparent)]
    MachineStorage(#[from] MachineStorageError),
    #[error(transparent)]
    Post(#[from] PostError),
    #[error(transparent)]
    ToolStorage(#[from] ToolStorageError),
    #[error("setup index {setup_idx} out of range (project has {setup_count} setup(s))")]
    SetupOutOfRange {
        setup_idx: usize,
        setup_count: usize,
    },
}

/// Discovery tier of a resolved [`MachineDefinition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineOrigin {
    BuiltIn,
    UserConfig,
    ProjectOrBundle,
    ExplicitFile,
}

/// Resolved machine definition paired with its discovery origin and optional disk path.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMachine {
    pub machine: MachineDefinition,
    pub origin: MachineOrigin,
    pub source_path: Option<PathBuf>,
}

/// Resolved portable `.tools.toml` library linked by [`ProjectDocument::tools_file`] paired with
/// the effective merged tool list (keeping embedded `project.tools` intact for backward
/// compatibility).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedProjectTools {
    pub linked_library: Option<ToolLibrary>,
    pub source_path: Option<PathBuf>,
    pub effective_tools: Vec<Tool>,
}

/// Resolves and loads [`ProjectDocument::tools_file`] relative to `project_dir`, enforcing strict
/// relative-path containment and `.tools.toml` suffix rules. Returns `Ok(None)` when `tools_file`
/// is `None`.
pub fn resolve_project_tools_file(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
) -> Result<Option<(ToolLibrary, PathBuf)>, ProfileResolutionError> {
    let Some(ref raw) = project.tools_file else {
        return Ok(None);
    };
    let base = project_dir.unwrap_or_else(|| Path::new("."));
    let resolved_path =
        resolve_contained_profile_path(base, raw, project_dir, TOOLS_FILE_SUFFIX, "tools", false)?;
    if !resolved_path.is_file() {
        return Err(ProfileResolutionError::MissingExternalProfileFile {
            kind: "tools-file",
            path: raw.clone(),
            resolved_path,
        });
    }
    let mut lib = ToolLibrary::load_from_path(&resolved_path)?;
    lib.sort_deterministically();
    Ok(Some((lib, resolved_path)))
}

/// Resolves a project's linked external `.tools.toml` library (if configured) and returns both
/// the loaded external library and the merged effective tool list alongside embedded
/// `project.tools`.
pub fn resolve_project_tools(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
) -> Result<ResolvedProjectTools, ProfileResolutionError> {
    let (linked_library, source_path) = match resolve_project_tools_file(project, project_dir)? {
        Some((lib, path)) => (Some(lib), Some(path)),
        None => (None, None),
    };
    let mut effective_tools: Vec<Tool> = Vec::new();
    if let Some(ref lib) = linked_library {
        effective_tools.extend(lib.tools.iter().cloned());
    }
    for embedded in &project.tools {
        if !effective_tools.iter().any(|t| t.id == embedded.id) {
            effective_tools.push(embedded.clone());
        }
    }
    effective_tools.sort_by(|a, b| {
        a.tool_number
            .cmp(&b.tool_number)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(ResolvedProjectTools {
        linked_library,
        source_path,
        effective_tools,
    })
}

/// Provenance of a machine's effective program preamble/postamble G-code lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreambleSource {
    InheritedFromPost,
    CustomOverride,
}

impl PreambleSource {
    /// Machine-readable slug used in CLI/MCP JSON outputs.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::InheritedFromPost => "inherited_from_post",
            Self::CustomOverride => "custom_override",
        }
    }

    /// Concise human-readable badge displayed by `chipcutter machines inspect`.
    #[must_use]
    pub const fn display_badge(self) -> &'static str {
        match self {
            Self::InheritedFromPost => "[inherited]",
            Self::CustomOverride => "[custom override]",
        }
    }
}

/// Effective preamble/postamble G-code lines for a machine definition combined with its linked
/// default post-processor profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveMachineGCode {
    pub program_header: Vec<String>,
    pub program_footer: Vec<String>,
    pub source: PreambleSource,
    pub header_customized: bool,
    pub footer_customized: bool,
    pub base_post_id: String,
    pub base_post_name: String,
}

/// Effective [`PostProfile`] ready for G-code emission (with any custom machine preamble/postamble
/// overrides composed onto `profile.program_header` / `profile.program_footer`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPostProfile {
    pub profile: PostProfile,
    pub source_path: Option<PathBuf>,
    pub preamble_source: PreambleSource,
    pub machine_override_applied: bool,
}

/// Classification of whether switching a machine's default post-processor requires confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DivergenceStatus {
    Uncustomized,
    Divergent(Box<PostSwitchGCodeDivergence>),
}

/// Structured divergence report returned by [`detect_machine_post_preamble_divergence`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreambleDivergenceReport {
    pub status: DivergenceStatus,
    pub current_post_id: String,
    pub new_post_id: String,
}

impl PreambleDivergenceReport {
    /// Returns `true` when custom machine G-code diverges from the previous post-processor.
    #[must_use]
    pub fn is_divergent(&self) -> bool {
        matches!(self.status, DivergenceStatus::Divergent(_))
    }

    /// Returns the detailed [`PostSwitchGCodeDivergence`] payload when divergent.
    #[must_use]
    pub fn divergence(&self) -> Option<&PostSwitchGCodeDivergence> {
        match &self.status {
            DivergenceStatus::Uncustomized => None,
            DivergenceStatus::Divergent(div) => Some(div),
        }
    }
}

fn find_project_machine_file(project_dir: &Path, id: &str) -> Option<PathBuf> {
    let fname = format!("{id}{MACHINE_FILE_SUFFIX}");
    for dir in [project_dir.join("machines"), project_dir.to_path_buf()] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|de| de.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.ends_with(MACHINE_FILE_SUFFIX))
            })
            .collect();
        paths.sort();
        for p in paths {
            if p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&fname))
                || MachineDefinition::load_from_path(&p)
                    .ok()
                    .is_some_and(|m| m.id.eq_ignore_ascii_case(id))
            {
                return Some(p);
            }
        }
    }
    None
}

/// Resolves a [`MachineRef`] using explicit `user_machines_dir` and `project_dir`.
///
/// Missing explicit `.machine.toml` file references always return
/// [`ProfileResolutionError::MissingExternalProfileFile`] (never silently falling back).
pub fn resolve_machine_ref_in(
    machine_ref: &MachineRef,
    project_dir: Option<&Path>,
    user_dir: Option<&Path>,
    allow_explicit_abs: bool,
) -> Result<ResolvedMachine, ProfileResolutionError> {
    match machine_ref {
        MachineRef::PresetId(id) => {
            let clean = validate_preset_id_not_path(id, "machine")?;
            let machine = resolve_machine_definition_in(&clean, user_dir, project_dir)?;
            let (origin, source_path) = if machine.is_builtin {
                (MachineOrigin::BuiltIn, None)
            } else if let Some(pdir) = project_dir
                && let Some(pfile) = find_project_machine_file(pdir, &machine.id)
            {
                (MachineOrigin::ProjectOrBundle, Some(pfile))
            } else {
                let upath =
                    user_dir.map(|d| d.join(format!("{}{MACHINE_FILE_SUFFIX}", machine.id)));
                (MachineOrigin::UserConfig, upath)
            };
            Ok(ResolvedMachine {
                machine,
                origin,
                source_path,
            })
        }
        MachineRef::File(raw) => {
            let resolved_path = if allow_explicit_abs && Path::new(raw).is_absolute() {
                let validated =
                    validate_explicit_profile_file_arg(raw, MACHINE_FILE_SUFFIX, "machine")?;
                PathBuf::from(validated)
            } else {
                let base = project_dir.unwrap_or_else(|| Path::new("."));
                resolve_contained_profile_path(
                    base,
                    raw,
                    project_dir,
                    MACHINE_FILE_SUFFIX,
                    "machine",
                    false,
                )?
            };
            if !resolved_path.is_file() {
                return Err(ProfileResolutionError::MissingExternalProfileFile {
                    kind: "machine-file",
                    path: raw.clone(),
                    resolved_path,
                });
            }
            let machine = MachineDefinition::load_from_path(&resolved_path)?;
            Ok(ResolvedMachine {
                machine,
                origin: MachineOrigin::ExplicitFile,
                source_path: Some(resolved_path),
            })
        }
    }
}

/// Resolves the CNC [`MachineDefinition`] referenced by `project` (honoring `machine_file` or
/// `machine_id`, defaulting to `"generic"` when neither is set) with an explicit `user_machines_dir`.
pub fn resolve_project_machine_in(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
    user_dir: Option<&Path>,
) -> Result<ResolvedMachine, ProfileResolutionError> {
    let mref = project
        .machine_ref()?
        .unwrap_or_else(|| MachineRef::PresetId(DEFAULT_MACHINE_ID.to_string()));
    resolve_machine_ref_in(&mref, project_dir, user_dir, false)
}

/// Resolves the CNC [`MachineDefinition`] referenced by `project` using the OS user config dir.
pub fn resolve_project_machine(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
) -> Result<ResolvedMachine, ProfileResolutionError> {
    let udir = user_machines_dir();
    resolve_project_machine_in(project, project_dir, udir.as_deref())
}

/// Resolves a typed [`PostProfileRef`] with explicit `base_dir`, optional `containment_root`, and
/// `user_posts_dir`.
///
/// Precedence for [`PostProfileRef::PresetId`]: `ProjectOrBundle > UserConfig > BuiltIn`
/// (built-ins are strictly unshadowable). Missing explicit [`PostProfileRef::File`] targets
/// always return [`ProfileResolutionError::MissingExternalProfileFile`].
pub fn resolve_post_profile_ref_in(
    post_ref: &PostProfileRef,
    base_dir: Option<&Path>,
    containment_root: Option<&Path>,
    user_dir: Option<&Path>,
    allow_machine_parent_hop: bool,
    allow_explicit_abs: bool,
) -> Result<(PostProfile, Option<PathBuf>), ProfileResolutionError> {
    match post_ref {
        PostProfileRef::PresetId(id) => {
            let clean = validate_preset_id_not_path(id, "post")?;
            let search_extra = containment_root.or(base_dir);
            let available = load_available_post_profiles_in(user_dir, search_extra);
            let found = available
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(&clean))
                .ok_or(PostError::UnknownProfile { id_or_path: clean })?;
            Ok((found, None))
        }
        PostProfileRef::File(raw) => {
            let resolved_path = if allow_explicit_abs && Path::new(raw).is_absolute() {
                let validated = validate_explicit_profile_file_arg(raw, POST_FILE_SUFFIX, "post")?;
                PathBuf::from(validated)
            } else {
                let base = base_dir.unwrap_or_else(|| Path::new("."));
                resolve_contained_profile_path(
                    base,
                    raw,
                    containment_root,
                    POST_FILE_SUFFIX,
                    "post",
                    allow_machine_parent_hop,
                )?
            };
            if !resolved_path.is_file() {
                return Err(ProfileResolutionError::MissingExternalProfileFile {
                    kind: "post-file",
                    path: raw.clone(),
                    resolved_path,
                });
            }
            let mut prof = PostProfile::load_from_path(&resolved_path)?;
            prof.is_builtin = false;
            prof.source = PostProfileSource::ExplicitFile;
            Ok((prof, Some(resolved_path)))
        }
    }
}

/// Resolves the default 3-axis or 4-axis [`PostProfile`] linked by `machine`.
///
/// Relative `default_post_profile_file` / `default_post_profile_4axis_file` paths resolve relative
/// to `machine_file_path.parent()` (falling back to `project_dir`) while staying contained inside
/// `project_dir` when provided.
pub fn resolve_machine_default_post_profile_in(
    machine: &MachineDefinition,
    machine_file_path: Option<&Path>,
    project_dir: Option<&Path>,
    user_posts_dir_opt: Option<&Path>,
    is_4axis: bool,
) -> Result<(PostProfile, Option<PathBuf>), ProfileResolutionError> {
    let post_ref = if is_4axis
        && let Some(rot) = &machine.rotary
        && let Some(rot_ref) = rot.default_post_profile_4axis_ref()?
    {
        rot_ref
    } else {
        machine.default_post_profile_ref()?
    };
    let base_dir = machine_file_path
        .and_then(Path::parent)
        .filter(|p| !p.as_os_str().is_empty())
        .or(project_dir);
    resolve_post_profile_ref_in(
        &post_ref,
        base_dir,
        project_dir,
        user_posts_dir_opt,
        true,
        false,
    )
}

/// Computes the effective preamble and postamble G-code lines and provenance badge for `machine`.
pub fn resolve_effective_machine_gcode_in(
    machine: &MachineDefinition,
    machine_file_path: Option<&Path>,
    project_dir: Option<&Path>,
    user_posts_dir_opt: Option<&Path>,
) -> Result<EffectiveMachineGCode, ProfileResolutionError> {
    let (base_post, _) = resolve_machine_default_post_profile_in(
        machine,
        machine_file_path,
        project_dir,
        user_posts_dir_opt,
        false,
    )?;
    let header_customized = machine.program_header_override.is_some();
    let footer_customized = machine.program_footer_override.is_some();
    let program_header = machine
        .program_header_override
        .clone()
        .unwrap_or_else(|| base_post.program_header.clone());
    let program_footer = machine
        .program_footer_override
        .clone()
        .unwrap_or_else(|| base_post.program_footer.clone());
    let source = if header_customized || footer_customized {
        PreambleSource::CustomOverride
    } else {
        PreambleSource::InheritedFromPost
    };
    Ok(EffectiveMachineGCode {
        program_header,
        program_footer,
        source,
        header_customized,
        footer_customized,
        base_post_id: base_post.id,
        base_post_name: base_post.name,
    })
}

/// Computes the effective preamble and postamble G-code lines using the OS user config directory.
pub fn resolve_effective_machine_gcode(
    machine: &MachineDefinition,
    machine_file_path: Option<&Path>,
    project_dir: Option<&Path>,
) -> Result<EffectiveMachineGCode, ProfileResolutionError> {
    let udir = user_post_profiles_dir();
    resolve_effective_machine_gcode_in(machine, machine_file_path, project_dir, udir.as_deref())
}

/// Resolves the effective [`PostProfile`] for `project.setups[setup_idx]` using explicit user
/// config directories.
///
/// - When `explicit_post_override` is `Some(post_ref)` (e.g. CLI `--post` / `--post-file` or MCP
///   `post` / `post_profile_file`), resolves that override directly and **bypasses** custom
///   machine preamble/postamble overrides.
/// - Otherwise resolves the project's machine (strictly failing on missing/invalid `machine_file`)
///   and the setup's target post-processor (or machine default 3-axis/4-axis post when the setup
///   leaves its post unspecified), then composes `machine.program_header_override` /
///   `machine.program_footer_override` onto the resulting [`PostProfile`].
pub fn resolve_setup_post_profile_in(
    project: &ProjectDocument,
    setup_idx: usize,
    project_dir: Option<&Path>,
    user_machines_dir_opt: Option<&Path>,
    user_posts_dir_opt: Option<&Path>,
    explicit_post_override: Option<&PostProfileRef>,
) -> Result<ResolvedPostProfile, ProfileResolutionError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or(ProfileResolutionError::SetupOutOfRange {
            setup_idx,
            setup_count: project.setups.len(),
        })?;

    if let Some(override_ref) = explicit_post_override {
        let (profile, source_path) = resolve_post_profile_ref_in(
            override_ref,
            project_dir,
            None,
            user_posts_dir_opt,
            false,
            true,
        )?;
        return Ok(ResolvedPostProfile {
            profile,
            source_path,
            preamble_source: PreambleSource::InheritedFromPost,
            machine_override_applied: false,
        });
    }

    // Validate project machine reference strictly (ambiguous or path-in-id always errors).
    let machine_ref_opt = project.machine_ref()?;
    let resolved_machine: Option<ResolvedMachine> = match machine_ref_opt {
        Some(ref mref @ MachineRef::File(_)) => Some(resolve_machine_ref_in(
            mref,
            project_dir,
            user_machines_dir_opt,
            false,
        )?),
        Some(ref mref @ MachineRef::PresetId(_)) => {
            resolve_machine_ref_in(mref, project_dir, user_machines_dir_opt, false).ok()
        }
        None => None,
    };

    let explicit_setup_post = setup.explicit_post_profile_ref()?;
    let (mut profile, source_path) = match explicit_setup_post {
        Some(post_ref) => resolve_post_profile_ref_in(
            &post_ref,
            project_dir,
            project_dir,
            user_posts_dir_opt,
            false,
            false,
        )?,
        None => {
            if let Some(ref rm) = resolved_machine {
                let is_4axis = !setup.rotary.is_disabled();
                resolve_machine_default_post_profile_in(
                    &rm.machine,
                    rm.source_path.as_deref(),
                    project_dir,
                    user_posts_dir_opt,
                    is_4axis,
                )?
            } else {
                resolve_post_profile_ref_in(
                    &PostProfileRef::PresetId("grbl".to_string()),
                    project_dir,
                    project_dir,
                    user_posts_dir_opt,
                    false,
                    false,
                )?
            }
        }
    };

    let mut machine_override_applied = false;
    if let Some(ref rm) = resolved_machine {
        if let Some(ref hdr) = rm.machine.program_header_override {
            profile.program_header = hdr.clone();
            machine_override_applied = true;
        }
        if let Some(ref ftr) = rm.machine.program_footer_override {
            profile.program_footer = ftr.clone();
            machine_override_applied = true;
        }
    }

    let preamble_source = if machine_override_applied {
        PreambleSource::CustomOverride
    } else {
        PreambleSource::InheritedFromPost
    };

    Ok(ResolvedPostProfile {
        profile,
        source_path,
        preamble_source,
        machine_override_applied,
    })
}

/// Resolves the effective [`PostProfile`] for `project.setups[setup_idx]` using the OS user
/// configuration directories.
pub fn resolve_setup_post_profile(
    project: &ProjectDocument,
    setup_idx: usize,
    project_dir: Option<&Path>,
    explicit_post_override: Option<&PostProfileRef>,
) -> Result<ResolvedPostProfile, ProfileResolutionError> {
    let mdir = user_machines_dir();
    let pdir = user_post_profiles_dir();
    resolve_setup_post_profile_in(
        project,
        setup_idx,
        project_dir,
        mdir.as_deref(),
        pdir.as_deref(),
        explicit_post_override,
    )
}

/// Canonical alias for [`resolve_setup_post_profile`] returning the effective post-processor profile
/// ready for G-code emission.
pub fn resolve_effective_post_profile(
    project: &ProjectDocument,
    setup_idx: usize,
    project_dir: Option<&Path>,
    explicit_post_override: Option<&PostProfileRef>,
) -> Result<ResolvedPostProfile, ProfileResolutionError> {
    resolve_setup_post_profile(project, setup_idx, project_dir, explicit_post_override)
}

/// Compares `machine`'s effective preamble/postamble against `current_post` when switching to
/// `new_post`, reporting whether an explicit confirmation policy (`keep` vs `overwrite`) is needed.
#[must_use]
pub fn detect_machine_post_preamble_divergence(
    machine: &MachineDefinition,
    current_post: &PostProfile,
    new_post: &PostProfile,
) -> PreambleDivergenceReport {
    let status = match check_post_switch_gcode_divergence(
        machine,
        &current_post.program_header,
        &current_post.program_footer,
        &new_post.program_header,
        &new_post.program_footer,
    ) {
        Some(div) => DivergenceStatus::Divergent(Box::new(div)),
        None => DivergenceStatus::Uncustomized,
    };
    PreambleDivergenceReport {
        status,
        current_post_id: current_post.id.clone(),
        new_post_id: new_post.id.clone(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        BundleError, ProjectDocument, export_chipz_bundle,
        toml_io::normalize_project_paths_for_save, unpack_chipz_bundle,
    };
    use chip_machines::{clone_machine_definition, resolve_machine_definition};
    use chip_post::{clone_post_profile, export_post_profile_to_path, resolve_post_profile};
    use std::io::Write;

    #[test]
    fn setup_post_applies_machine_preamble_override_and_bypasses_on_explicit_override() {
        let tmp =
            std::env::temp_dir().join(format!("chip_proj_profile_res_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("machines")).unwrap();
        std::fs::create_dir_all(tmp.join("posts")).unwrap();

        let grbl = resolve_post_profile("grbl", None).unwrap();
        let mut custom_post =
            clone_post_profile(&grbl, "shop_portable_post", "Shop Portable Post").unwrap();
        custom_post.program_header = vec!["G90 G94 G17".to_string(), "(POST BASE)".to_string()];
        custom_post.program_footer = vec!["M5".to_string(), "M30".to_string()];
        let post_path = tmp.join("posts/shop_portable.post.toml");
        export_post_profile_to_path(&custom_post, &post_path).unwrap();

        let base_mach = resolve_machine_definition("generic", None).unwrap();
        let mut custom_mach =
            clone_machine_definition(&base_mach, "shop-portable-mill", "Shop Portable Mill")
                .unwrap();
        custom_mach
            .set_default_post_profile_ref(PostProfileRef::File(
                "../posts/shop_portable.post.toml".to_string(),
            ))
            .unwrap();
        custom_mach.program_header_override = Some(vec!["G90 G17".to_string(), "M7".to_string()]);
        custom_mach.program_footer_override = Some(vec!["M9".to_string(), "M30".to_string()]);
        let mach_path = tmp.join("machines/shop_portable.machine.toml");
        custom_mach.save_to_path(&mach_path).unwrap();

        let mut proj = ProjectDocument::new("Portable Test");
        proj.set_machine_ref(Some(MachineRef::File(
            "machines/shop_portable.machine.toml".to_string(),
        )))
        .unwrap();
        proj.setups[0].post_profile.clear();
        proj.setups[0].post_profile_file = None;

        // Effective resolution picks up external machine + transitive post + custom preamble
        let resolved =
            resolve_setup_post_profile_in(&proj, 0, Some(&tmp), None, None, None).unwrap();
        assert_eq!(resolved.profile.id, "shop_portable_post");
        assert_eq!(resolved.preamble_source, PreambleSource::CustomOverride);
        assert!(resolved.machine_override_applied);
        assert_eq!(
            resolved.profile.program_header,
            vec!["G90 G17".to_string(), "M7".to_string()]
        );
        assert_eq!(
            resolved.profile.program_footer,
            vec!["M9".to_string(), "M30".to_string()]
        );

        // Explicit override bypasses machine preamble/postamble overrides
        let override_ref = PostProfileRef::PresetId("linuxcnc".to_string());
        let overridden =
            resolve_setup_post_profile_in(&proj, 0, Some(&tmp), None, None, Some(&override_ref))
                .unwrap();
        assert_eq!(overridden.profile.id, "linuxcnc");
        assert_eq!(
            overridden.preamble_source,
            PreambleSource::InheritedFromPost
        );
        assert!(!overridden.machine_override_applied);
        assert!(!overridden.profile.program_header.iter().any(|l| l == "M7"));

        // Save-As normalization re-relativizes machine_file & post_profile_file
        let proj_path = tmp.join("job.chip.toml");
        proj.save_to_path(&proj_path).unwrap();
        let nested_dir = tmp.join("sub");
        let mut proj_copy = proj.clone();
        proj_copy.setups[0]
            .set_post_profile_ref(PostProfileRef::File(
                "posts/shop_portable.post.toml".to_string(),
            ))
            .unwrap();
        normalize_project_paths_for_save(&mut proj_copy, Some(&tmp), Some(&nested_dir));
        assert_eq!(
            proj_copy.machine_file.as_deref(),
            Some("../machines/shop_portable.machine.toml")
        );
        assert_eq!(
            proj_copy.setups[0].post_profile_file.as_deref(),
            Some("../posts/shop_portable.post.toml")
        );

        // Transitive .chipz pack + isolated unpack resolves both machine & post
        let archive_path = tmp.join("portable.chipz");
        let export_rep = export_chipz_bundle(&proj, Some(&tmp), &[], &[], &archive_path).unwrap();
        assert!(
            export_rep
                .custom_machine_files
                .iter()
                .any(|f| f.starts_with("machines/") && f.ends_with(".machine.toml"))
        );
        assert!(
            export_rep
                .custom_post_files
                .iter()
                .any(|f| f.starts_with("posts/") && f.ends_with(".post.toml"))
        );

        let isolated = tmp.join("isolated_extract");
        let unpacked = unpack_chipz_bundle(&archive_path, &isolated).unwrap();
        let unpacked_resolved =
            resolve_setup_post_profile_in(&unpacked.project, 0, Some(&isolated), None, None, None)
                .unwrap();
        assert_eq!(unpacked_resolved.profile.id, "shop_portable_post");
        assert!(unpacked_resolved.machine_override_applied);

        // Tampered .chipz with zip-slip machine_file rejected with UnsafeEntryPath
        let bad_zip = tmp.join("tampered.chipz");
        {
            let file = std::fs::File::create(&bad_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("project.chip.toml", opts).unwrap();
            zip.write_all(
                b"schema_version = 3\nproject_name = \"Bad\"\nmachine_file = \"../../escape.machine.toml\"\n",
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let unpack_err = unpack_chipz_bundle(&bad_zip, &tmp.join("bad_out")).unwrap_err();
        assert!(matches!(unpack_err, BundleError::UnsafeEntryPath { .. }));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn portable_tools_file_resolution_validation_save_as_and_chipz_roundtrip() {
        use crate::{
            bundle::{
                BundleError, export_chipz_bundle, list_chipz_entry_names, unpack_chipz_bundle,
            },
            toml_io::normalize_project_paths_for_save,
        };
        use chip_tools::{ToolId, ToolLibrary, default_starter_tool_library};
        use std::io::Write as _;

        let tmp = std::env::temp_dir().join(format!(
            "chip_project_portable_tools_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("tools")).unwrap();

        let starter = default_starter_tool_library();
        let mut ext_tool = starter.tools[0].clone();
        ext_tool.id = ToolId("portable_shop_flat_6mm".to_string());
        ext_tool.name = "Portable Shop 6mm Flat".to_string();
        ext_tool.tool_number = 77;
        let ext_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "Shop Portable Tools".to_string(),
            tools: vec![ext_tool.clone()],
        };
        ext_lib
            .save_to_path(&tmp.join("tools/shop.tools.toml"))
            .unwrap();

        let mut proj = ProjectDocument::new("Portable Tools Job");
        proj.tools.push(starter.tools[0].clone());
        proj.set_tools_file(Some("tools/shop.tools.toml".to_string()))
            .unwrap();

        let resolved = resolve_project_tools(&proj, Some(&tmp)).unwrap();
        assert!(resolved.linked_library.is_some());
        assert!(
            resolved
                .effective_tools
                .iter()
                .any(|t| t.id.0 == "portable_shop_flat_6mm")
        );
        // Embedded project tools remain intact
        assert_eq!(proj.tools.len(), 1);
        assert_eq!(proj.tools[0].id, starter.tools[0].id);

        // Parent traversal rejected
        assert!(matches!(
            proj.set_tools_file(Some("../escape.tools.toml".to_string())),
            Err(ProfileRefError::UnsafeProfilePath { .. })
        ));
        assert!(
            ProjectDocument::from_toml_str(
                "schema_version = 3\nproject_name = \"Bad\"\ntools_file = \"../escape.tools.toml\"\n"
            )
            .is_err()
        );

        // Save-As re-relativizes tools_file
        let mut copy = proj.clone();
        normalize_project_paths_for_save(&mut copy, Some(&tmp), Some(&tmp.join("sub")));
        assert_eq!(copy.tools_file.as_deref(), Some("../tools/shop.tools.toml"));

        // .chipz pack embeds under tools/ and isolated unpack resolves cleanly
        let archive_path = tmp.join("portable_tools.chipz");
        let summary = export_chipz_bundle(&proj, Some(&tmp), &[], &[], &archive_path).unwrap();
        assert!(
            summary
                .custom_tool_files
                .iter()
                .any(|f| f == "tools/shop.tools.toml")
        );
        let entry_names = list_chipz_entry_names(&archive_path).unwrap();
        assert!(entry_names.iter().any(|e| e == "tools/shop.tools.toml"));

        let isolated = tmp.join("isolated_tools");
        let unpacked = unpack_chipz_bundle(&archive_path, &isolated).unwrap();
        assert_eq!(
            unpacked.project.tools_file.as_deref(),
            Some("tools/shop.tools.toml")
        );
        let unpacked_tools = resolve_project_tools(&unpacked.project, Some(&isolated)).unwrap();
        assert!(
            unpacked_tools
                .effective_tools
                .iter()
                .any(|t| t.id.0 == "portable_shop_flat_6mm")
        );

        // Tampered .chipz with zip-slip tools_file rejected with UnsafeEntryPath
        let bad_zip = tmp.join("tampered_tools.chipz");
        {
            let file = std::fs::File::create(&bad_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("project.chip.toml", opts).unwrap();
            zip.write_all(
                b"schema_version = 3\nproject_name = \"Bad\"\ntools_file = \"../../escape.tools.toml\"\n",
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let unpack_err = unpack_chipz_bundle(&bad_zip, &tmp.join("bad_tools_out")).unwrap_err();
        assert!(matches!(unpack_err, BundleError::UnsafeEntryPath { .. }));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
