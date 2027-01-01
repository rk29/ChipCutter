use std::{
    collections::BTreeMap,
    io::{Read as _, Write as _},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use chip_fixtures::{
    builtin_sample_asset_filename, is_builtin_asset_uri, is_valid_builtin_sample_uri,
    resolve_builtin_sample_asset_bytes,
};
use chip_machines::{MachineDefinition, is_builtin_machine_id, resolve_machine_definition};
use chip_post::{PostProfile, builtin_post_profiles, resolve_post_profile};
use chip_tools::{
    MACHINE_FILE_SUFFIX, MachineRef, POST_FILE_SUFFIX, PostProfileRef, TOOLS_FILE_SUFFIX,
    ToolLibrary, resolve_contained_profile_path,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zip::{CompressionMethod, DateTime, System, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    document::{
        ProjectDocument, compute_sha256_hex, load_model_entry_cad_doc_from_project,
        resolve_model_path,
    },
    toml_io::ProjectIoError,
};

/// Maximum allowed total uncompressed payload when unpacking a `.chipz` archive (`256 MiB`).
pub const MAX_CHIPZ_UNPACK_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum allowed ZIP entries inside a single `.chipz` archive.
pub const MAX_CHIPZ_ENTRIES: usize = 1_024;

static TEMP_EXTRACT_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors raised when packing or unpacking a portable `.chipz` bundle (`09-persistence-cli.md` §2).
#[derive(Debug, Error)]
pub enum BundleError {
    #[error("I/O error accessing '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    ProjectIo(#[from] ProjectIoError),
    #[error(
        "unsafe or invalid archive entry path '{entry_path}' (rejected zip-slip / absolute path)"
    )]
    UnsafeEntryPath { entry_path: String },
    #[error(
        "`.chipz` archive exceeds maximum allowed uncompressed size ({MAX_CHIPZ_UNPACK_BYTES} bytes) or entry limit ({MAX_CHIPZ_ENTRIES})"
    )]
    ArchiveTooLarge,
    #[error(
        "external or unexpected asset path '{path}' is outside the project directory (pass --allow-external-assets to override)"
    )]
    ExternalAssetBlocked { path: String },
    #[error("`.chipz` archive does not contain `project.chip.toml`")]
    MissingProjectToml,
    #[error("missing STEP model bytes for '{model_id}' ('{path}') while packing `.chipz`")]
    MissingModelBytes { model_id: String, path: String },
    #[error("SHA-256 mismatch on bundled model '{path}': expected {expected}, found {actual}")]
    ModelHashMismatch {
        path: String,
        expected: String,
        actual: String,
    },
}

/// Summary returned after exporting a `.chipz` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChipzExportSummary {
    pub archive_size_bytes: usize,
    pub model_files: Vec<String>,
    #[serde(default)]
    pub vector_files: Vec<String>,
    #[serde(default)]
    pub font_files: Vec<String>,
    pub custom_post_files: Vec<String>,
    #[serde(default)]
    pub custom_machine_files: Vec<String>,
    #[serde(default)]
    pub custom_tool_files: Vec<String>,
}

/// Input configuration for [`pack_chipz_bundle_with_options`] and [`export_chipz_bundle_with_options`].
pub struct ChipzPackOptions<'a> {
    pub project: &'a ProjectDocument,
    pub project_dir: Option<&'a Path>,
    pub fallback_model_bytes: &'a [(&'a str, &'a [u8])],
    pub fallback_vector_bytes: &'a [(&'a str, &'a [u8])],
    pub extra_custom_posts: &'a [PostProfile],
}

/// Extracted `.chipz` bundle metadata returned by [`unpack_chipz_bundle`].
#[derive(Debug, Clone)]
pub struct UnpackedChipzBundle {
    pub extract_dir: PathBuf,
    pub project_toml_path: PathBuf,
    pub project: ProjectDocument,
    pub extracted_files: Vec<PathBuf>,
}

/// Packs `project`, its referenced STEP models, and any non-builtin custom `.post.toml` profiles
/// into a deterministic, self-contained `.chipz` ZIP byte buffer (`09-persistence-cli.md` §2).
///
/// `fallback_model_bytes` allows unsaved in-memory GUI projects (e.g., built-in sample parts)
/// to supply `(model_id_or_name, raw_step_bytes)` without needing an external file on disk first.
pub fn pack_chipz_bundle_bytes(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
    fallback_model_bytes: &[(&str, &[u8])],
    extra_custom_posts: &[PostProfile],
) -> Result<(Vec<u8>, ChipzExportSummary), BundleError> {
    pack_chipz_bundle_with_options(&ChipzPackOptions {
        project,
        project_dir,
        fallback_model_bytes,
        fallback_vector_bytes: &[],
        extra_custom_posts,
    })
}

/// Packs `project`, STEP models (`models/*`), imported DXF/SVG vector assets (`vectors/*`),
/// and custom `.post.toml` files (`posts/*`) into a deterministic `.chipz` archive.
pub fn pack_chipz_bundle_with_options(
    opts_in: &ChipzPackOptions<'_>,
) -> Result<(Vec<u8>, ChipzExportSummary), BundleError> {
    let ChipzPackOptions {
        project,
        project_dir,
        fallback_model_bytes,
        fallback_vector_bytes,
        extra_custom_posts,
    } = *opts_in;
    let mut bundled_proj = project.clone();
    // Map archive entry path -> raw bytes in deterministic BTreeMap order
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut model_files = Vec::new();
    let mut used_model_names: Vec<String> = Vec::new();

    for model in &mut bundled_proj.models {
        let raw_bytes: Vec<u8> = if let Some((_, mem_bytes)) = fallback_model_bytes
            .iter()
            .find(|(key, _)| *key == model.id || *key == model.path)
        {
            mem_bytes.to_vec()
        } else if is_builtin_asset_uri(&model.path) {
            resolve_builtin_sample_asset_bytes(&model.path)
                .map_err(|_| BundleError::MissingModelBytes {
                    model_id: model.id.clone(),
                    path: model.path.clone(),
                })?
                .ok_or_else(|| BundleError::MissingModelBytes {
                    model_id: model.id.clone(),
                    path: model.path.clone(),
                })?
        } else {
            let disk_path = resolve_model_path(project_dir, &model.path);
            std::fs::read(&disk_path).map_err(|source| {
                if source.kind() == std::io::ErrorKind::NotFound {
                    BundleError::MissingModelBytes {
                        model_id: model.id.clone(),
                        path: disk_path.display().to_string(),
                    }
                } else {
                    BundleError::Io {
                        path: disk_path.display().to_string(),
                        source,
                    }
                }
            })?
        };

        let base_fname = builtin_sample_asset_filename(&model.path)
            .or_else(|| Path::new(&model.path).file_name().and_then(|s| s.to_str()))
            .map(sanitize_bundle_filename)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{}.step", sanitize_bundle_filename(&model.id)));

        let mut unique_fname = base_fname.clone();
        if used_model_names.contains(&unique_fname) {
            let prefixed = format!("{}_{base_fname}", sanitize_bundle_filename(&model.id));
            if !used_model_names.contains(&prefixed) {
                unique_fname = prefixed;
            } else {
                let mut suffix = 2usize;
                while used_model_names.contains(&unique_fname) {
                    unique_fname = format!("{suffix}_{base_fname}");
                    suffix += 1;
                }
            }
        }
        used_model_names.push(unique_fname.clone());

        let bundle_rel = format!("models/{unique_fname}");
        model.sha256 = compute_sha256_hex(&raw_bytes);
        model.path = bundle_rel.clone();
        model_files.push(bundle_rel.clone());
        entries.insert(bundle_rel, raw_bytes);
    }

    // Bundle any imported DXF / SVG vector source assets referenced by `SketchLayer`s under `vectors/*`!
    let mut vector_files = Vec::new();
    let mut used_vector_names: Vec<String> = Vec::new();
    for sk in &mut bundled_proj.sketches {
        let Some(asset) = sk.source_asset.as_mut() else {
            continue;
        };
        let raw_opt: Option<Vec<u8>> = if let Some((_, mem_bytes)) = fallback_vector_bytes
            .iter()
            .find(|(key, _)| *key == sk.id || *key == asset.path)
        {
            Some(mem_bytes.to_vec())
        } else if is_builtin_asset_uri(&asset.path) {
            let bytes = resolve_builtin_sample_asset_bytes(&asset.path)
                .map_err(|e| BundleError::Io {
                    path: asset.path.clone(),
                    source: std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()),
                })?
                .ok_or_else(|| BundleError::Io {
                    path: asset.path.clone(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "unregistered built-in vector URI",
                    ),
                })?;
            Some(bytes)
        } else {
            let disk_path = resolve_model_path(project_dir, &asset.path);
            match std::fs::read(&disk_path) {
                Ok(b) => Some(b),
                Err(source)
                    if source.kind() == std::io::ErrorKind::NotFound && project_dir.is_none() =>
                {
                    // Unsaved in-memory demo sketch already carries healed `entities` & `regions` inside `project.chip.toml`
                    None
                }
                Err(source) => {
                    return Err(BundleError::Io {
                        path: disk_path.display().to_string(),
                        source,
                    });
                }
            }
        };

        if let Some(raw_bytes) = raw_opt {
            let ext = match asset.format {
                chip_sketch::VectorAssetFormat::Dxf => "dxf",
                chip_sketch::VectorAssetFormat::Svg => "svg",
            };
            let base_fname = builtin_sample_asset_filename(&asset.path)
                .or_else(|| Path::new(&asset.path).file_name().and_then(|s| s.to_str()))
                .map(sanitize_bundle_filename)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{}.{ext}", sanitize_bundle_filename(&sk.id)));
            let mut unique_fname = base_fname.clone();
            let mut suffix = 2usize;
            while used_vector_names.contains(&unique_fname) {
                unique_fname = format!("{suffix}_{base_fname}");
                suffix += 1;
            }
            used_vector_names.push(unique_fname.clone());

            let bundle_rel = format!("vectors/{unique_fname}");
            asset.sha256 = compute_sha256_hex(&raw_bytes);
            asset.path = bundle_rel.clone();
            vector_files.push(bundle_rel.clone());
            entries.insert(bundle_rel, raw_bytes);
        } else {
            sk.source_asset = None;
        }
    }

    // Bundle any custom `.ttf`/`.otf` font files referenced by `SketchFontSource::CustomFile` under `fonts/*`!
    let mut font_files = Vec::new();
    let mut used_font_names: Vec<String> = Vec::new();
    let mut packed_fonts_by_src: BTreeMap<String, (String, String)> = BTreeMap::new();
    for sk in &mut bundled_proj.sketches {
        for ent in &mut sk.entities {
            if let chip_sketch::SketchEntity::Text(txt) = &mut ent.entity
                && let chip_sketch::SketchFontSource::CustomFile { path, sha256, .. } =
                    &mut txt.font
            {
                if let Some((bundle_rel, known_sha)) = packed_fonts_by_src.get(path).cloned() {
                    *path = bundle_rel;
                    *sha256 = known_sha;
                    continue;
                }
                let orig_key = path.clone();
                let disk_path = resolve_model_path(project_dir, path);
                let raw_bytes = std::fs::read(&disk_path).map_err(|source| BundleError::Io {
                    path: disk_path.display().to_string(),
                    source,
                })?;
                let base_fname = Path::new(path.as_str())
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(sanitize_bundle_filename)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "custom_font.ttf".to_string());
                let mut unique_fname = base_fname.clone();
                let mut suffix = 2usize;
                while used_font_names.contains(&unique_fname) {
                    unique_fname = format!("{suffix}_{base_fname}");
                    suffix += 1;
                }
                used_font_names.push(unique_fname.clone());

                let bundle_rel = format!("fonts/{unique_fname}");
                let actual_sha = compute_sha256_hex(&raw_bytes);
                *path = bundle_rel.clone();
                *sha256 = actual_sha.clone();
                packed_fonts_by_src.insert(orig_key, (bundle_rel.clone(), actual_sha));
                font_files.push(bundle_rel.clone());
                entries.insert(bundle_rel, raw_bytes);
            }
        }
    }

    // Bundle any non-builtin or file-referenced `.post.toml` profiles referenced by Setups!
    let builtins = builtin_post_profiles();
    let mut custom_post_files = Vec::new();
    let pack_post_profile = |prof: &PostProfile,
                             entries: &mut BTreeMap<String, Vec<u8>>,
                             custom_post_files: &mut Vec<String>|
     -> Result<String, BundleError> {
        let toml_text = prof.to_toml_string().map_err(|e| BundleError::Io {
            path: prof.id.clone(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()),
        })?;
        let fname = format!("posts/{}.post.toml", sanitize_bundle_filename(&prof.id));
        if let std::collections::btree_map::Entry::Vacant(vac) = entries.entry(fname.clone()) {
            custom_post_files.push(fname.clone());
            vac.insert(toml_text.into_bytes());
        }
        Ok(fname)
    };

    for setup in &mut bundled_proj.setups {
        let post_ref = setup
            .explicit_post_profile_ref()
            .map_err(ProjectIoError::ProfileRef)?;
        match post_ref {
            Some(PostProfileRef::File(rel)) => {
                let base = project_dir.unwrap_or_else(|| Path::new("."));
                let disk_path = resolve_contained_profile_path(
                    base,
                    &rel,
                    None,
                    POST_FILE_SUFFIX,
                    "post",
                    false,
                )
                .map_err(ProjectIoError::ProfileRef)?;
                let prof =
                    PostProfile::load_from_path(&disk_path).map_err(|e| BundleError::Io {
                        path: disk_path.display().to_string(),
                        source: std::io::Error::new(std::io::ErrorKind::NotFound, e.to_string()),
                    })?;
                let bundled_rel = pack_post_profile(&prof, &mut entries, &mut custom_post_files)?;
                setup.post_profile.clear();
                setup.post_profile_file = Some(bundled_rel);
            }
            Some(PostProfileRef::PresetId(pid)) => {
                if builtins.iter().any(|b| b.id.eq_ignore_ascii_case(&pid)) {
                    continue;
                }
                let custom_opt = extra_custom_posts
                    .iter()
                    .find(|p| p.id.eq_ignore_ascii_case(&pid))
                    .cloned()
                    .or_else(|| resolve_post_profile(&pid, project_dir).ok());
                if let Some(custom_prof) = custom_opt {
                    let _ = pack_post_profile(&custom_prof, &mut entries, &mut custom_post_files)?;
                }
            }
            None => {}
        }
    }

    // Bundle any custom or file-referenced `.machine.toml` referenced by the project, plus any
    // transitively linked 3-axis / 4-axis `.post.toml` files!
    let mut custom_machine_files = Vec::new();
    let machine_ref_opt = bundled_proj
        .machine_ref()
        .map_err(ProjectIoError::ProfileRef)?;
    let machine_to_pack: Option<(MachineDefinition, Option<PathBuf>, bool)> = match machine_ref_opt
    {
        Some(MachineRef::File(rel)) => {
            let base = project_dir.unwrap_or_else(|| Path::new("."));
            let disk_path = resolve_contained_profile_path(
                base,
                &rel,
                None,
                MACHINE_FILE_SUFFIX,
                "machine",
                false,
            )
            .map_err(ProjectIoError::ProfileRef)?;
            let loaded =
                MachineDefinition::load_from_path(&disk_path).map_err(|e| BundleError::Io {
                    path: disk_path.display().to_string(),
                    source: std::io::Error::new(std::io::ErrorKind::NotFound, e.to_string()),
                })?;
            Some((loaded, Some(disk_path), true))
        }
        Some(MachineRef::PresetId(mid)) if !is_builtin_machine_id(&mid) => {
            resolve_machine_definition(&mid, project_dir)
                .ok()
                .map(|m| (m, None, false))
        }
        _ => None,
    };

    if let Some((mut custom_machine, machine_disk_path, link_by_file)) = machine_to_pack {
        let machine_base_dir = machine_disk_path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .or(project_dir)
            .unwrap_or_else(|| Path::new("."));

        // Transitively pack 3-axis default post profile
        match custom_machine
            .default_post_profile_ref()
            .map_err(ProjectIoError::ProfileRef)?
        {
            PostProfileRef::File(post_rel) => {
                let post_disk = resolve_contained_profile_path(
                    machine_base_dir,
                    &post_rel,
                    None,
                    POST_FILE_SUFFIX,
                    "post",
                    true,
                )
                .map_err(ProjectIoError::ProfileRef)?;
                let post_prof =
                    PostProfile::load_from_path(&post_disk).map_err(|e| BundleError::Io {
                        path: post_disk.display().to_string(),
                        source: std::io::Error::new(std::io::ErrorKind::NotFound, e.to_string()),
                    })?;
                let packed_rel =
                    pack_post_profile(&post_prof, &mut entries, &mut custom_post_files)?;
                let archive_rel_from_machines = format!("../{packed_rel}");
                custom_machine
                    .set_default_post_profile_ref(PostProfileRef::File(archive_rel_from_machines))
                    .map_err(ProjectIoError::ProfileRef)?;
            }
            PostProfileRef::PresetId(pid) => {
                if !builtins.iter().any(|b| b.id.eq_ignore_ascii_case(&pid)) {
                    let custom_opt = extra_custom_posts
                        .iter()
                        .find(|p| p.id.eq_ignore_ascii_case(&pid))
                        .cloned()
                        .or_else(|| resolve_post_profile(&pid, project_dir).ok());
                    if let Some(custom_prof) = custom_opt {
                        let _ =
                            pack_post_profile(&custom_prof, &mut entries, &mut custom_post_files)?;
                    }
                }
            }
        }

        // Transitively pack 4-axis default post profile (when configured)
        if let Some(rot) = custom_machine.rotary.as_mut()
            && let Some(post4_ref) = rot
                .default_post_profile_4axis_ref()
                .map_err(ProjectIoError::ProfileRef)?
        {
            match post4_ref {
                PostProfileRef::File(post4_rel) => {
                    let post4_disk = resolve_contained_profile_path(
                        machine_base_dir,
                        &post4_rel,
                        None,
                        POST_FILE_SUFFIX,
                        "post",
                        true,
                    )
                    .map_err(ProjectIoError::ProfileRef)?;
                    let post4_prof =
                        PostProfile::load_from_path(&post4_disk).map_err(|e| BundleError::Io {
                            path: post4_disk.display().to_string(),
                            source: std::io::Error::new(
                                std::io::ErrorKind::NotFound,
                                e.to_string(),
                            ),
                        })?;
                    let packed_rel =
                        pack_post_profile(&post4_prof, &mut entries, &mut custom_post_files)?;
                    let archive_rel_from_machines = format!("../{packed_rel}");
                    rot.set_default_post_profile_4axis_ref(Some(PostProfileRef::File(
                        archive_rel_from_machines,
                    )))
                    .map_err(ProjectIoError::ProfileRef)?;
                }
                PostProfileRef::PresetId(pid4) => {
                    if !builtins.iter().any(|b| b.id.eq_ignore_ascii_case(&pid4)) {
                        let custom_opt = extra_custom_posts
                            .iter()
                            .find(|p| p.id.eq_ignore_ascii_case(&pid4))
                            .cloned()
                            .or_else(|| resolve_post_profile(&pid4, project_dir).ok());
                        if let Some(custom_prof) = custom_opt {
                            let _ = pack_post_profile(
                                &custom_prof,
                                &mut entries,
                                &mut custom_post_files,
                            )?;
                        }
                    }
                }
            }
        }

        let toml_text = custom_machine
            .to_toml_string()
            .map_err(|e| BundleError::Io {
                path: custom_machine.id.clone(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()),
            })?;
        let fname = format!(
            "machines/{}.machine.toml",
            sanitize_bundle_filename(&custom_machine.id)
        );
        if let std::collections::btree_map::Entry::Vacant(vac) = entries.entry(fname.clone()) {
            custom_machine_files.push(fname.clone());
            vac.insert(toml_text.into_bytes());
        }
        if link_by_file {
            bundled_proj.machine_id = None;
            bundled_proj.machine_file = Some(fname);
        }
    }

    // Bundle any linked external `.tools.toml` library under `tools/<name>.tools.toml`!
    let mut custom_tool_files = Vec::new();
    if let Some(tools_rel) = bundled_proj
        .validate_tools_file()
        .map_err(ProjectIoError::ProfileRef)?
    {
        let base = project_dir.unwrap_or_else(|| Path::new("."));
        let disk_path = resolve_contained_profile_path(
            base,
            &tools_rel,
            None,
            TOOLS_FILE_SUFFIX,
            "tools",
            false,
        )
        .map_err(ProjectIoError::ProfileRef)?;
        let loaded_lib = ToolLibrary::load_from_path(&disk_path).map_err(|e| BundleError::Io {
            path: disk_path.display().to_string(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, e.to_string()),
        })?;
        let toml_text = loaded_lib.to_toml_string().map_err(|e| BundleError::Io {
            path: disk_path.display().to_string(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()),
        })?;
        let stem = disk_path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix(TOOLS_FILE_SUFFIX))
            .map(sanitize_bundle_filename)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let n = sanitize_bundle_filename(&loaded_lib.name);
                if n.is_empty() {
                    "project_tools".to_string()
                } else {
                    n
                }
            });
        let bundle_rel = format!("tools/{stem}{TOOLS_FILE_SUFFIX}");
        if let std::collections::btree_map::Entry::Vacant(vac) = entries.entry(bundle_rel.clone()) {
            custom_tool_files.push(bundle_rel.clone());
            vac.insert(toml_text.into_bytes());
        }
        bundled_proj.tools_file = Some(bundle_rel);
    }

    let proj_toml = bundled_proj.to_toml_string()?;
    entries.insert("project.chip.toml".to_string(), proj_toml.into_bytes());

    let mut zip_buf = std::io::Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut zip_buf);
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(DateTime::default())
            .system(System::Unix)
            .unix_permissions(0o644);

        // Write `project.chip.toml` first for easy human inspection, followed by sorted `models/*` and `posts/*`
        if let Some(proj_bytes) = entries.remove("project.chip.toml") {
            writer.start_file("project.chip.toml", opts)?;
            writer
                .write_all(&proj_bytes)
                .map_err(|source| BundleError::Io {
                    path: "project.chip.toml".to_string(),
                    source,
                })?;
        }
        for (entry_path, data) in entries {
            writer.start_file(&entry_path, opts)?;
            writer.write_all(&data).map_err(|source| BundleError::Io {
                path: entry_path,
                source,
            })?;
        }
        writer.finish()?;
    }

    let archive_bytes = zip_buf.into_inner();
    let summary = ChipzExportSummary {
        archive_size_bytes: archive_bytes.len(),
        model_files,
        vector_files,
        font_files,
        custom_post_files,
        custom_machine_files,
        custom_tool_files,
    };
    Ok((archive_bytes, summary))
}

/// Exports a `.chipz` portable archive directly to `dest_chipz` on disk.
pub fn export_chipz_bundle(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
    fallback_model_bytes: &[(&str, &[u8])],
    extra_custom_posts: &[PostProfile],
    dest_chipz: &Path,
) -> Result<ChipzExportSummary, BundleError> {
    export_chipz_bundle_with_options(
        &ChipzPackOptions {
            project,
            project_dir,
            fallback_model_bytes,
            fallback_vector_bytes: &[],
            extra_custom_posts,
        },
        dest_chipz,
    )
}

/// Exports a `.chipz` archive (including optional in-memory fallback vector bytes) directly to `dest_chipz`.
pub fn export_chipz_bundle_with_options(
    opts: &ChipzPackOptions<'_>,
    dest_chipz: &Path,
) -> Result<ChipzExportSummary, BundleError> {
    let (bytes, summary) = pack_chipz_bundle_with_options(opts)?;
    if let Some(parent) = dest_chipz.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|source| BundleError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    std::fs::write(dest_chipz, bytes).map_err(|source| BundleError::Io {
        path: dest_chipz.display().to_string(),
        source,
    })?;
    Ok(summary)
}

/// Validates and unpacks a `.chipz` archive from `bytes` into `dest_dir`, rejecting path traversal
/// (`..` / absolute paths) and verifying every bundled model's SHA-256 hash.
pub fn unpack_chipz_bytes(
    bytes: &[u8],
    dest_dir: &Path,
) -> Result<UnpackedChipzBundle, BundleError> {
    std::fs::create_dir_all(dest_dir).map_err(|source| BundleError::Io {
        path: dest_dir.display().to_string(),
        source,
    })?;

    let cursor = std::io::Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;
    if archive.len() > MAX_CHIPZ_ENTRIES {
        return Err(BundleError::ArchiveTooLarge);
    }

    let mut actual_unpacked_bytes: u64 = 0;
    let mut extracted_files = Vec::new();
    let mut found_project_toml = false;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        let raw_name = entry.name()?.into_owned();
        if entry.is_dir() || raw_name.ends_with('/') {
            validate_safe_relative_entry_path(&raw_name)?;
            continue;
        }
        if entry.is_symlink() {
            return Err(BundleError::UnsafeEntryPath {
                entry_path: raw_name,
            });
        }

        let clean_rel = validate_safe_relative_entry_path(&raw_name)?;
        let remaining = MAX_CHIPZ_UNPACK_BYTES.saturating_sub(actual_unpacked_bytes);
        if entry.size() > remaining {
            return Err(BundleError::ArchiveTooLarge);
        }

        let mut buf =
            Vec::with_capacity((entry.size().min(remaining) as usize).min(16 * 1024 * 1024));
        entry
            .by_ref()
            .take(remaining.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|source| BundleError::Io {
                path: raw_name.clone(),
                source,
            })?;
        if buf.len() as u64 > remaining {
            return Err(BundleError::ArchiveTooLarge);
        }
        actual_unpacked_bytes = actual_unpacked_bytes.saturating_add(buf.len() as u64);

        let out_path = dest_dir.join(&clean_rel);
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| BundleError::Io {
                path: parent.display().to_string(),
                source,
            })?;
        }

        std::fs::write(&out_path, &buf).map_err(|source| BundleError::Io {
            path: out_path.display().to_string(),
            source,
        })?;

        if clean_rel == Path::new("project.chip.toml") {
            found_project_toml = true;
        }
        extracted_files.push(out_path);
    }

    if !found_project_toml {
        return Err(BundleError::MissingProjectToml);
    }

    let project_toml_path = dest_dir.join("project.chip.toml");
    // Pre-validate archive-internal profile references on raw TOML so any zip-slip / parent
    // traversal inside `machine_file` or `setups[*].post_profile_file` yields
    // `BundleError::UnsafeEntryPath` before ProjectDocument parsing.
    let raw_proj_text =
        std::fs::read_to_string(&project_toml_path).map_err(|source| BundleError::Io {
            path: project_toml_path.display().to_string(),
            source,
        })?;
    if let Ok(raw_val) = toml::from_str::<toml::Value>(&raw_proj_text) {
        if let Some(mfile) = raw_val.get("machine_file").and_then(toml::Value::as_str) {
            let _ = validate_safe_relative_entry_path(mfile)?;
        }
        if let Some(tfile) = raw_val.get("tools_file").and_then(toml::Value::as_str) {
            let _ = validate_safe_relative_entry_path(tfile)?;
        }
        if let Some(setups_arr) = raw_val.get("setups").and_then(toml::Value::as_array) {
            for s_val in setups_arr {
                if let Some(pfile) = s_val.get("post_profile_file").and_then(toml::Value::as_str) {
                    let _ = validate_safe_relative_entry_path(pfile)?;
                }
            }
        }
    }
    let project = ProjectDocument::from_toml_str(&raw_proj_text)?;

    // Validate transitive archive-root containment across `project.chip.toml -> machines/*.machine.toml -> ../posts/*.post.toml`
    // and `setup.post_profile_file`.
    if let Some(ref mfile) = project.machine_file {
        let mrel = validate_safe_relative_entry_path(mfile)?;
        let mpath = resolve_contained_profile_path(
            dest_dir,
            mfile,
            Some(dest_dir),
            MACHINE_FILE_SUFFIX,
            "machine",
            false,
        )
        .map_err(|_| BundleError::UnsafeEntryPath {
            entry_path: mfile.clone(),
        })?;
        let machine_text = std::fs::read_to_string(&mpath).map_err(|source| BundleError::Io {
            path: mpath.display().to_string(),
            source,
        })?;
        if let Ok(m_raw) = toml::from_str::<toml::Value>(&machine_text) {
            let m_parent = mpath.parent().unwrap_or(dest_dir);
            if let Some(pfile) = m_raw
                .get("default_post_profile_file")
                .and_then(toml::Value::as_str)
            {
                let _ = resolve_contained_profile_path(
                    m_parent,
                    pfile,
                    Some(dest_dir),
                    POST_FILE_SUFFIX,
                    "post",
                    true,
                )
                .map_err(|_| BundleError::UnsafeEntryPath {
                    entry_path: pfile.to_string(),
                })?;
            }
            if let Some(p4file) = m_raw
                .get("rotary")
                .and_then(|r| r.get("default_post_profile_4axis_file"))
                .and_then(toml::Value::as_str)
            {
                let _ = resolve_contained_profile_path(
                    m_parent,
                    p4file,
                    Some(dest_dir),
                    POST_FILE_SUFFIX,
                    "post",
                    true,
                )
                .map_err(|_| BundleError::UnsafeEntryPath {
                    entry_path: p4file.to_string(),
                })?;
            }
        }
        let _ = mrel;
    }
    for setup in &project.setups {
        if let Some(ref pfile) = setup.post_profile_file {
            let _ = validate_safe_relative_entry_path(pfile)?;
            let _ = resolve_contained_profile_path(
                dest_dir,
                pfile,
                Some(dest_dir),
                POST_FILE_SUFFIX,
                "post",
                false,
            )
            .map_err(|_| BundleError::UnsafeEntryPath {
                entry_path: pfile.clone(),
            })?;
        }
    }
    if let Some(ref tfile) = project.tools_file {
        let _ = validate_safe_relative_entry_path(tfile)?;
        let tpath = resolve_contained_profile_path(
            dest_dir,
            tfile,
            Some(dest_dir),
            TOOLS_FILE_SUFFIX,
            "tools",
            false,
        )
        .map_err(|_| BundleError::UnsafeEntryPath {
            entry_path: tfile.clone(),
        })?;
        let _ = ToolLibrary::load_from_path(&tpath).map_err(|e| BundleError::Io {
            path: tpath.display().to_string(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()),
        })?;
    }

    // Verify SHA-256 of every bundled STEP model and DXF/SVG vector asset
    for model in &project.models {
        let model_rel = validate_safe_relative_entry_path(&model.path)?;
        let model_path = dest_dir.join(model_rel);
        let model_bytes = std::fs::read(&model_path).map_err(|source| BundleError::Io {
            path: model_path.display().to_string(),
            source,
        })?;
        let actual_sha = compute_sha256_hex(&model_bytes);
        if !model.sha256.is_empty() && !actual_sha.eq_ignore_ascii_case(&model.sha256) {
            return Err(BundleError::ModelHashMismatch {
                path: model.path.clone(),
                expected: model.sha256.clone(),
                actual: actual_sha,
            });
        }
    }
    for sk in &project.sketches {
        if let Some(asset) = &sk.source_asset {
            let vec_rel = validate_safe_relative_entry_path(&asset.path)?;
            let vec_path = dest_dir.join(vec_rel);
            let vec_bytes = std::fs::read(&vec_path).map_err(|source| BundleError::Io {
                path: vec_path.display().to_string(),
                source,
            })?;
            let actual_sha = compute_sha256_hex(&vec_bytes);
            if !asset.sha256.is_empty() && !actual_sha.eq_ignore_ascii_case(&asset.sha256) {
                return Err(BundleError::ModelHashMismatch {
                    path: asset.path.clone(),
                    expected: asset.sha256.clone(),
                    actual: actual_sha,
                });
            }
        }
        for ent in &sk.entities {
            if let chip_sketch::SketchEntity::Text(txt) = &ent.entity
                && let chip_sketch::SketchFontSource::CustomFile { path, sha256, .. } = &txt.font
            {
                let font_rel = validate_safe_relative_entry_path(path)?;
                let font_path = dest_dir.join(font_rel);
                let font_bytes = std::fs::read(&font_path).map_err(|source| BundleError::Io {
                    path: font_path.display().to_string(),
                    source,
                })?;
                let actual_sha = compute_sha256_hex(&font_bytes);
                if !sha256.is_empty() && !actual_sha.eq_ignore_ascii_case(sha256) {
                    return Err(BundleError::ModelHashMismatch {
                        path: path.clone(),
                        expected: sha256.clone(),
                        actual: actual_sha,
                    });
                }
            }
        }
    }

    let mut unpacked_project = project;
    let font_map = unpacked_project.load_custom_fonts(Some(dest_dir));
    for sk in &mut unpacked_project.sketches {
        for ent in &mut sk.entities {
            if let chip_sketch::SketchEntity::Text(txt) = &mut ent.entity
                && let chip_sketch::SketchFontSource::CustomFile { path, .. } = &mut txt.font
            {
                let abs = dest_dir.join(path.as_str());
                *path = abs.display().to_string();
            }
        }
        if !font_map.is_empty() {
            sk.rebuild_regions(Some(&font_map));
        }
    }

    Ok(UnpackedChipzBundle {
        extract_dir: dest_dir.to_path_buf(),
        project_toml_path,
        project: unpacked_project,
        extracted_files,
    })
}

/// Unpacks a `.chipz` file on disk into `dest_dir`.
pub fn unpack_chipz_bundle(
    chipz_path: &Path,
    dest_dir: &Path,
) -> Result<UnpackedChipzBundle, BundleError> {
    let bytes = std::fs::read(chipz_path).map_err(|source| BundleError::Io {
        path: chipz_path.display().to_string(),
        source,
    })?;
    unpack_chipz_bytes(&bytes, dest_dir)
}

/// Returns `true` if `path` has a `.chipz` extension (case-insensitive).
pub fn is_chipz_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("chipz"))
}

/// Creates a new, non-predictable, private (`0o700` on Unix) temporary directory exclusively via
/// `std::fs::create_dir` (refusing pre-existing directories/symlinks to prevent CWE-377 races).
pub fn create_private_temp_extract_dir(prefix: &str) -> Result<PathBuf, BundleError> {
    let base = std::env::temp_dir();
    let clean_prefix = sanitize_bundle_filename(prefix);
    let pid = std::process::id();

    for attempt in 0..32u64 {
        let seq = TEMP_EXTRACT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        let stack_addr = (&attempt as *const u64) as usize;
        let entropy_seed = format!("{clean_prefix}:{pid}:{nanos}:{seq}:{attempt}:{stack_addr:x}");
        let tag = &compute_sha256_hex(entropy_seed.as_bytes())[..20];
        let candidate = base.join(format!("{clean_prefix}_{tag}"));
        match std::fs::create_dir(&candidate) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let perms = std::fs::Permissions::from_mode(0o700);
                    std::fs::set_permissions(&candidate, perms).map_err(|source| {
                        let _ = std::fs::remove_dir(&candidate);
                        BundleError::Io {
                            path: candidate.display().to_string(),
                            source,
                        }
                    })?;
                }
                return Ok(candidate);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(BundleError::Io {
                    path: candidate.display().to_string(),
                    source,
                });
            }
        }
    }

    Err(BundleError::Io {
        path: base.display().to_string(),
        source: std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to allocate unique private temp directory after 32 attempts",
        ),
    })
}

fn is_expected_asset_extension(path: &Path, allowed_exts: &[&str]) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| allowed_exts.iter().any(|a| ext.eq_ignore_ascii_case(a)))
}

fn is_path_outside_project_dir(
    project_dir: Option<&Path>,
    stored_path: &str,
    resolved: &Path,
) -> bool {
    let raw = Path::new(stored_path);
    let has_parent_hop = raw.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });
    let Some(dir) = project_dir else {
        return raw.is_absolute() || has_parent_hop;
    };
    if let (Ok(canon_dir), Ok(canon_file)) =
        (std::fs::canonicalize(dir), std::fs::canonicalize(resolved))
    {
        return !canon_file.starts_with(&canon_dir);
    }
    raw.is_absolute() || has_parent_hop
}

/// Inspects a [`ProjectDocument`] and returns any referenced model, vector, or custom font paths
/// that either resolve outside `project_dir` or carry an unexpected non-CAD/vector/font extension.
///
/// Callers packing untrusted `.chip.toml` files into `.chipz` should warn or block on a non-empty
/// result unless the operator explicitly approves bundling external local files.
pub fn external_or_suspicious_assets_referenced(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut flagged = Vec::new();
    const MODEL_EXTS: &[&str] = &["step", "stp", "stl", "obj", "3mf"];
    const VECTOR_EXTS: &[&str] = &["dxf", "svg"];
    const FONT_EXTS: &[&str] = &["ttf", "otf", "ttc"];

    for model in &project.models {
        if is_builtin_asset_uri(&model.path) {
            let allowed = is_valid_builtin_sample_uri(&model.path)
                && builtin_sample_asset_filename(&model.path)
                    .is_some_and(|fname| is_expected_asset_extension(Path::new(fname), MODEL_EXTS));
            if !allowed {
                flagged.push(PathBuf::from(&model.path));
            }
            continue;
        }
        let resolved = resolve_model_path(project_dir, &model.path);
        if is_path_outside_project_dir(project_dir, &model.path, &resolved)
            || !is_expected_asset_extension(&resolved, MODEL_EXTS)
        {
            flagged.push(resolved);
        }
    }
    for sk in &project.sketches {
        if let Some(asset) = &sk.source_asset {
            if is_builtin_asset_uri(&asset.path) {
                let allowed = is_valid_builtin_sample_uri(&asset.path)
                    && builtin_sample_asset_filename(&asset.path).is_some_and(|fname| {
                        is_expected_asset_extension(Path::new(fname), VECTOR_EXTS)
                    });
                if !allowed {
                    flagged.push(PathBuf::from(&asset.path));
                }
            } else {
                let resolved = resolve_model_path(project_dir, &asset.path);
                if is_path_outside_project_dir(project_dir, &asset.path, &resolved)
                    || !is_expected_asset_extension(&resolved, VECTOR_EXTS)
                {
                    flagged.push(resolved);
                }
            }
        }
        for ent in &sk.entities {
            if let chip_sketch::SketchEntity::Text(txt) = &ent.entity
                && let chip_sketch::SketchFontSource::CustomFile { path, .. } = &txt.font
            {
                let resolved = resolve_model_path(project_dir, path);
                if is_path_outside_project_dir(project_dir, path, &resolved)
                    || !is_expected_asset_extension(&resolved, FONT_EXTS)
                {
                    flagged.push(resolved);
                }
            }
        }
    }
    if let Some(ref mfile) = project.machine_file {
        let resolved = resolve_model_path(project_dir, mfile);
        let suffix_ok = mfile.to_ascii_lowercase().ends_with(MACHINE_FILE_SUFFIX);
        if is_path_outside_project_dir(project_dir, mfile, &resolved) || !suffix_ok {
            flagged.push(resolved);
        }
    }
    if let Some(ref tfile) = project.tools_file {
        let resolved = resolve_model_path(project_dir, tfile);
        let suffix_ok = tfile.to_ascii_lowercase().ends_with(TOOLS_FILE_SUFFIX);
        if is_path_outside_project_dir(project_dir, tfile, &resolved) || !suffix_ok {
            flagged.push(resolved);
        }
    }
    for setup in &project.setups {
        if let Some(ref pfile) = setup.post_profile_file {
            let resolved = resolve_model_path(project_dir, pfile);
            let suffix_ok = pfile.to_ascii_lowercase().ends_with(POST_FILE_SUFFIX);
            if is_path_outside_project_dir(project_dir, pfile, &resolved) || !suffix_ok {
                flagged.push(resolved);
            }
        }
    }
    flagged
}

fn validate_safe_relative_entry_path(raw: &str) -> Result<PathBuf, BundleError> {
    if raw.contains('\\') || raw.starts_with('/') || raw.trim().is_empty() {
        return Err(BundleError::UnsafeEntryPath {
            entry_path: raw.to_string(),
        });
    }
    let p = Path::new(raw);
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(BundleError::UnsafeEntryPath {
                        entry_path: raw.to_string(),
                    });
                }
                out.push(seg);
            }
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(BundleError::UnsafeEntryPath {
                    entry_path: raw.to_string(),
                });
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(BundleError::UnsafeEntryPath {
            entry_path: raw.to_string(),
        });
    }
    Ok(out)
}

fn sanitize_bundle_filename(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(['.', '_']);
    if trimmed.is_empty() {
        "file".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Lists all archive entry names inside a `.chipz` bundle sorted lexicographically.
pub fn list_chipz_entry_names(archive_path: &Path) -> Result<Vec<String>, BundleError> {
    let file = std::fs::File::open(archive_path).map_err(|source| BundleError::Io {
        path: archive_path.display().to_string(),
        source,
    })?;
    let mut zip = zip::ZipArchive::new(file).map_err(BundleError::Zip)?;
    let mut names = Vec::with_capacity(zip.len());
    for idx in 0..zip.len() {
        let entry = zip.by_index(idx).map_err(BundleError::Zip)?;
        names.push(entry.name().map_err(BundleError::Zip)?.into_owned());
    }
    names.sort();
    Ok(names)
}

/// RAII cleanup guard that deletes a temporary `.chipz` extraction directory on drop.
#[derive(Debug)]
pub struct TempExtractGuard(PathBuf);

impl TempExtractGuard {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempExtractGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Loaded `.chip.toml` project or unpacked `.chipz` bundle along with its base directory and
/// optional [`TempExtractGuard`] lifetime handle.
pub struct LoadedProjectInput {
    pub proj: ProjectDocument,
    pub dir: Option<PathBuf>,
    pub _guard: Option<TempExtractGuard>,
}

/// Loads either a plain `.chip.toml` project file or a portable `.chipz` bundle (unpacking the
/// bundle into a private temp directory cleaned up when the returned [`LoadedProjectInput`] drops).
pub fn load_project_or_chipz(path: &Path) -> Result<LoadedProjectInput, String> {
    if is_chipz_path(path) {
        let temp_dir = create_private_temp_extract_dir("chipcutter_chipz")
            .map_err(|e| format!("failed to create temp extraction dir: {e}"))?;
        let guard = TempExtractGuard(temp_dir.clone());
        let unpacked = unpack_chipz_bundle(path, &temp_dir)
            .map_err(|e| format!("failed to unpack '{}': {e}", path.display()))?;
        Ok(LoadedProjectInput {
            proj: unpacked.project,
            dir: Some(temp_dir),
            _guard: Some(guard),
        })
    } else {
        let proj = ProjectDocument::load_from_path(path)
            .map_err(|e| format!("failed to load '{}': {e}", path.display()))?;
        let dir = path.parent().map(Path::to_path_buf);
        Ok(LoadedProjectInput {
            proj,
            dir,
            _guard: None,
        })
    }
}

/// Loads and transforms the primary `ModelRole::Part` CAD/mesh document for `proj` relative to
/// `proj_dir` (or via allowlisted `builtin://sample/...` URIs), returning
/// [`chip_cad::CadDocument::empty`] for Pure-2D projects without 3D models.
pub fn load_primary_cad_for_project(
    proj: &ProjectDocument,
    proj_dir: Option<&Path>,
) -> Result<chip_cad::CadDocument, String> {
    let Some(first) = proj.primary_part_model() else {
        return Ok(chip_cad::CadDocument::empty());
    };
    load_model_entry_cad_doc_from_project(proj_dir, first)
}

/// Loads and transforms every `ModelRole::Part` CAD/mesh entry in `project` (supporting disk
/// paths, relative paths, unpacked `.chipz` assets, and `builtin://` URIs, applying each entry's
/// project-global `unit_override` and `ModelTransform`), keyed deterministically by `ModelEntry.id`.
pub fn load_project_part_cads(
    project: &ProjectDocument,
    project_dir: Option<&Path>,
) -> Result<BTreeMap<String, chip_cad::CadDocument>, String> {
    let mut out = BTreeMap::new();
    for entry in &project.models {
        if !entry.role.is_part() {
            continue;
        }
        let doc = load_model_entry_cad_doc_from_project(project_dir, entry)?;
        out.insert(entry.id.clone(), doc);
    }
    Ok(out)
}

/// Composes the effective Setup-space [`chip_cad::ComposedCadDocument`] for `project.setups[setup_idx]`
/// from the loaded project part models (`part_cads`).
///
/// - When `setup.part_placements` is non-empty, includes only entries with `included == true`,
///   extracting optional per-body STEP subsets (`body_index`) and applying each entry's rigid
///   `SetupModelTransform` directly into Setup-posed space.
/// - When `setup.part_placements` is empty and the project has a single `ModelRole::Part` entry,
///   preserves the exact zero-overhead single-model fast path (bit-identical with legacy
///   `setup.model_transform` + `setup.target_bodies`).
/// - When `setup.part_placements` is empty and the project has multiple `ModelRole::Part` entries,
///   composes all part models at identity relative pose so `setup.model_transform` applies
///   uniformly across all parts.
pub fn compose_setup_cad_document(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, chip_cad::CadDocument>,
) -> Result<chip_cad::ComposedCadDocument, String> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
    let primary_model_id = project.primary_part_model().map(|m| m.id.clone());

    if !setup.part_placements.is_empty() {
        let mut inputs: Vec<chip_cad::ComposedPartInput<'_>> =
            Vec::with_capacity(setup.part_placements.len());
        for placement in &setup.part_placements {
            if !placement.included {
                continue;
            }
            placement.validate().map_err(|e| e.to_string())?;
            let doc = part_cads.get(&placement.model_id).ok_or_else(|| {
                format!(
                    "Setup '{}' part placement references missing part model '{}'",
                    setup.name, placement.model_id
                )
            })?;
            let model_entry = project.models.iter().find(|m| m.id == placement.model_id);
            let base_display_name = resolve_placement_display_name(
                placement.body_name_hint.as_deref(),
                placement.body_index,
                doc,
                model_entry.map(|m| m.path.as_str()),
                &placement.model_id,
            );
            let display_name = match placement.instance_id.as_deref() {
                Some(inst) if !inst.is_empty() => format!("{base_display_name} #{inst}"),
                _ => base_display_name,
            };
            inputs.push(chip_cad::ComposedPartInput {
                key: placement.part_key(),
                display_name,
                doc,
                body_filter: placement.body_index.map(chip_cad::BodyId),
                transform: placement.transform.to_rigid_frame(),
                mirror_x: placement.mirror_x,
                mirror_y: placement.mirror_y,
            });
        }
        let mut composed = chip_cad::CadDocument::compose(&inputs);
        composed.set_primary_model_id(primary_model_id);
        return Ok(composed);
    }

    let part_models: Vec<&crate::document::ModelEntry> =
        project.models.iter().filter(|m| m.role.is_part()).collect();
    match part_models.as_slice() {
        [] => Ok(chip_cad::ComposedCadDocument::empty()),
        [single] => {
            let doc = part_cads.get(&single.id).ok_or_else(|| {
                format!(
                    "Project part model '{}' is missing from loaded part CAD map",
                    single.id
                )
            })?;
            Ok(chip_cad::ComposedCadDocument::from_single_model(
                single.id.clone(),
                doc.clone(),
            ))
        }
        many => {
            let mut inputs: Vec<chip_cad::ComposedPartInput<'_>> = Vec::with_capacity(many.len());
            for entry in many {
                let doc = part_cads.get(&entry.id).ok_or_else(|| {
                    format!(
                        "Project part model '{}' is missing from loaded part CAD map",
                        entry.id
                    )
                })?;
                let display_name = resolve_placement_display_name(
                    None,
                    None,
                    doc,
                    Some(entry.path.as_str()),
                    &entry.id,
                );
                inputs.push(chip_cad::ComposedPartInput {
                    key: chip_cad::PartKey::whole_model(entry.id.clone()),
                    display_name,
                    doc,
                    body_filter: None,
                    transform: chip_math::RigidFrame3::IDENTITY,
                    mirror_x: false,
                    mirror_y: false,
                });
            }
            let mut composed = chip_cad::CadDocument::compose(&inputs);
            composed.set_primary_model_id(primary_model_id);
            Ok(composed)
        }
    }
}

fn resolve_placement_display_name(
    hint: Option<&str>,
    body_index: Option<u32>,
    doc: &chip_cad::CadDocument,
    model_path: Option<&str>,
    model_id: &str,
) -> String {
    if let Some(h) = hint.map(str::trim).filter(|s| !s.is_empty()) {
        return h.to_string();
    }
    if let Some(bi) = body_index
        && let Some(name) = doc.body_display_name(chip_cad::BodyId(bi))
        && !name.is_empty()
    {
        return name.to_string();
    }
    if doc.bodies.len() == 1 && doc.meshes.is_empty() && !doc.bodies[0].name.is_empty() {
        return doc.bodies[0].name.clone();
    }
    if doc.meshes.len() == 1 && doc.bodies.is_empty() && !doc.meshes[0].name.is_empty() {
        return doc.meshes[0].name.clone();
    }
    if let Some(path) = model_path
        && let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str())
        && !stem.is_empty()
    {
        return stem.to_string();
    }
    model_id.to_string()
}
