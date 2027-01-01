//! Cross-session persistent desktop user preferences (`~/.config/chipcutter/prefs.toml`).

use std::path::{Path, PathBuf};

use chip_math::DisplayUnit;
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use serde::{Deserialize, Serialize};

use crate::{
    camera::{MousePreset, OrbitMode},
    layout::WorkspaceLayoutShares,
    theme::AppTheme,
};

/// Maximum number of recent project / CAD / vector file paths retained in `prefs.toml`.
pub const MAX_RECENT_FILES: usize = 10;

fn default_schema_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_machine_id() -> String {
    chip_machines::DEFAULT_MACHINE_ID.to_string()
}

fn default_mcp_bind_host() -> String {
    chip_mcp::DEFAULT_HTTP_HOST.to_string()
}

fn default_mcp_port() -> u16 {
    chip_mcp::DEFAULT_GUI_HTTP_PORT
}

/// Persistent user preferences stored in `prefs.toml` (`08-ui-viewport.md` §Persistent User Preferences).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreferences {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub theme: AppTheme,
    pub default_units: DisplayUnit,
    #[serde(default = "default_machine_id")]
    pub default_machine_id: String,
    pub mouse_preset: MousePreset,
    pub orbit_mode: OrbitMode,
    #[serde(default = "default_true")]
    pub orthographic: bool,
    #[serde(default = "default_true")]
    pub show_toolpaths: bool,
    #[serde(default = "default_true")]
    pub show_rapids: bool,
    #[serde(default = "default_true")]
    pub show_stock: bool,
    #[serde(default = "default_true")]
    pub show_fixtures: bool,
    pub ghost_part: bool,
    /// Automatically rotate displayed 3D CAD model, raw setup stock, chuck jaws, Z planes, and
    /// cutting-area preview to match the selected `Indexed 3+1` operation's index angle.
    #[serde(default = "default_true")]
    pub auto_rotate_indexed_op: bool,
    #[serde(default)]
    pub sim_engine: SimEngineKind,
    #[serde(default)]
    pub sim_resolution: SimResolution,
    #[serde(default)]
    pub sim_backend: SimComputeBackendChoice,
    #[serde(default = "default_true")]
    pub sim_mesh_skinning: bool,
    pub layout_shares: WorkspaceLayoutShares,
    /// Legacy compatibility field retained for backward-compatible deserialization of older
    /// `prefs.toml` files; bare startup and zero-tab state always render the embedded Welcome View.
    #[serde(default = "default_true")]
    pub show_welcome_on_startup: bool,
    pub recent_files: Vec<PathBuf>,
    /// Bind host IP for the embedded MCP server (`"127.0.0.1"` by default).
    #[serde(default = "default_mcp_bind_host")]
    pub mcp_bind_host: String,
    /// Configurable TCP port for the embedded MCP server (`7843` by default).
    #[serde(default = "default_mcp_port")]
    pub mcp_port: u16,
    /// Optional bearer token for loopback binds; mandatory for non-loopback network binds.
    #[serde(default)]
    pub mcp_auth_token: Option<String>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            schema_version: 1,
            theme: AppTheme::Dark,
            default_units: DisplayUnit::Millimeter,
            default_machine_id: default_machine_id(),
            mouse_preset: MousePreset::Fusion360,
            orbit_mode: OrbitMode::TurntableZUp,
            orthographic: true,
            show_toolpaths: true,
            show_rapids: true,
            show_stock: true,
            show_fixtures: true,
            ghost_part: false,
            auto_rotate_indexed_op: true,
            sim_engine: SimEngineKind::Heightmap,
            sim_resolution: SimResolution::Standard,
            sim_backend: SimComputeBackendChoice::Auto,
            sim_mesh_skinning: true,
            layout_shares: WorkspaceLayoutShares::default(),
            show_welcome_on_startup: true,
            recent_files: Vec::new(),
            mcp_bind_host: default_mcp_bind_host(),
            mcp_port: default_mcp_port(),
            mcp_auth_token: None,
        }
    }
}

impl UserPreferences {
    pub fn from_toml_str(text: &str) -> Result<Self, String> {
        let mut parsed: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        parsed.layout_shares = parsed.layout_shares.clamped();
        if parsed.recent_files.len() > MAX_RECENT_FILES {
            parsed.recent_files.truncate(MAX_RECENT_FILES);
        }
        Ok(parsed)
    }

    pub fn to_toml_string(&self) -> Result<String, String> {
        let mut norm = self.clone();
        norm.layout_shares = norm.layout_shares.clamped();
        toml::to_string_pretty(&norm).map_err(|e| e.to_string())
    }

    /// Inserts `path` at index `0` of `recent_files`, deduplicating matching paths and capping at
    /// [`MAX_RECENT_FILES`].
    pub fn push_recent_file(&mut self, path: &Path) {
        let normalized = normalize_recent_path(path);
        self.recent_files.retain(|existing| {
            !recent_paths_match(existing, &normalized) && !recent_paths_match(existing, path)
        });
        self.recent_files.insert(0, normalized);
        if self.recent_files.len() > MAX_RECENT_FILES {
            self.recent_files.truncate(MAX_RECENT_FILES);
        }
    }

    /// Returns `true` when `recent_files` contains an entry referring to the same file as `path`,
    /// handling symlinks (e.g. macOS `/var` -> `/private/var`), Windows 8.3 short names, and
    /// Windows `\\?\` verbatim prefixes.
    #[must_use]
    pub fn contains_recent_file(&self, path: &Path) -> bool {
        self.recent_files
            .iter()
            .any(|existing| recent_paths_match(existing, path))
    }

    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
    }
}

/// Strips a Windows verbatim prefix (`\\?\C:\...` -> `C:\...`, `\\?\UNC\srv\share` ->
/// `\\srv\share`) while leaving non-verbatim and POSIX paths untouched.
#[must_use]
pub fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// Normalizes a file path for `Open Recent` storage and cross-platform comparison.
///
/// Canonicalizes existing paths on disk (resolving symlinks such as macOS `/var` -> `/private/var`
/// and Windows 8.3 short names such as `RUNNER~1` -> `runneradmin`) and strips any Windows `\\?\`
/// verbatim prefix so stored entries stay human-readable and consistent.
#[must_use]
pub fn normalize_recent_path(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    strip_windows_verbatim_prefix(&canonical)
}

fn is_windows_like_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || raw.starts_with(r"\\")
}

/// Returns `true` when `a` and `b` refer to the same file path across symlink aliases (e.g. macOS
/// `/var` vs `/private/var`), Windows 8.3 short paths (`RUNNER~1`), Windows `\\?\` verbatim
/// prefixes, separator direction (`\` vs `/`), and case-insensitive Windows paths.
#[must_use]
pub fn recent_paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let na = normalize_recent_path(a);
    let nb = normalize_recent_path(b);
    if na == nb {
        return true;
    }
    let sa = na.to_string_lossy();
    let sb = nb.to_string_lossy();
    if is_windows_like_path(&sa) && is_windows_like_path(&sb) {
        return sa
            .replace('/', "\\")
            .eq_ignore_ascii_case(&sb.replace('/', "\\"));
    }
    false
}

/// Returns the default OS user configuration path for `prefs.toml`
/// (e.g., `~/.config/chipcutter/prefs.toml` on Linux).
pub fn default_prefs_path() -> Option<PathBuf> {
    dirs::config_dir().map(|base| base.join("chipcutter").join("prefs.toml"))
}

/// Loads `prefs.toml` from [`default_prefs_path`], falling back cleanly to [`UserPreferences::default`]
/// if the file does not exist or cannot be parsed.
pub fn load_or_default_prefs() -> UserPreferences {
    if let Some(path) = default_prefs_path()
        && let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(prefs) = UserPreferences::from_toml_str(&text)
    {
        return prefs;
    }
    UserPreferences::default()
}

/// Persists `prefs` to [`default_prefs_path`].
pub fn save_prefs(prefs: &UserPreferences) -> Result<(), String> {
    let Some(path) = default_prefs_path() else {
        return Ok(());
    };
    save_prefs_to_path(prefs, &path)
}

/// Persists `prefs` to an explicit `path` (used by unit tests and [`save_prefs`]).
///
/// On Unix systems, whenever a non-empty `mcp_auth_token` is present, file permissions are
/// tightened to `0o600` (owner read/write only) to protect the bearer token on multi-user systems.
pub fn save_prefs_to_path(prefs: &UserPreferences, path: &Path) -> Result<(), String> {
    let text = prefs.to_toml_string()?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let has_token = prefs
        .mcp_auth_token
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty());

    #[cfg(unix)]
    if has_token {
        use std::{
            io::Write as _, os::unix::fs::OpenOptionsExt as _, os::unix::fs::PermissionsExt as _,
        };

        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        return Ok(());
    }

    let _ = has_token;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::layout::{create_workspace_tree_with_shares, extract_workspace_shares};

    #[test]
    fn preferences_roundtrip_toml_backward_compat_and_clamp_shares() {
        let mut prefs = UserPreferences {
            theme: AppTheme::Light,
            default_units: DisplayUnit::Inch,
            default_machine_id: "milo-1.5".to_string(),
            mouse_preset: MousePreset::SolidWorks,
            orbit_mode: OrbitMode::FreeTrackball,
            orthographic: false,
            show_rapids: false,
            ghost_part: true,
            auto_rotate_indexed_op: false,
            sim_engine: SimEngineKind::TriDexel,
            sim_backend: SimComputeBackendChoice::Cpu,
            layout_shares: WorkspaceLayoutShares {
                browser_share: 0.25,
                viewport_share: 0.50,
                inspector_share: 0.25,
                top_row_share: 0.70,
            },
            show_welcome_on_startup: false,
            ..UserPreferences::default()
        };
        prefs.push_recent_file(Path::new("/tmp/bracket_job.chip.toml"));

        let text = prefs.to_toml_string().unwrap();
        let decoded = UserPreferences::from_toml_str(&text).unwrap();
        assert_eq!(decoded, prefs);

        // Minimal partial TOML falls back cleanly via `#[serde(default)]` and clamps extreme shares
        let minimal = r#"
            theme = "light"
            [layout_shares]
            browser_share = 99.0
            viewport_share = -5.0
            inspector_share = 0.2
            top_row_share = 0.99
        "#;
        let partial = UserPreferences::from_toml_str(minimal).unwrap();
        assert_eq!(partial.theme, AppTheme::Light);
        assert_eq!(
            partial.default_machine_id,
            chip_machines::DEFAULT_MACHINE_ID
        );
        assert_eq!(partial.sim_engine, SimEngineKind::Heightmap);
        assert_eq!(partial.sim_backend, SimComputeBackendChoice::Auto);
        assert!(partial.show_toolpaths);
        assert!(partial.show_fixtures);
        assert!(partial.auto_rotate_indexed_op);
        assert!(partial.show_welcome_on_startup);
        assert!(partial.layout_shares.top_row_share <= 0.88 + 1e-6);
        let sum = partial.layout_shares.browser_share
            + partial.layout_shares.viewport_share
            + partial.layout_shares.inspector_share;
        assert!((sum - 1.0).abs() < 1e-5);

        // Workspace tree share round-trip
        let tree = create_workspace_tree_with_shares(prefs.layout_shares);
        let extracted = extract_workspace_shares(&tree);
        assert!(extracted.approx_eq(prefs.layout_shares));
    }

    #[test]
    fn recent_files_deduplicate_mru_and_cap_at_ten_entries() {
        let mut prefs = UserPreferences::default();
        for idx in 0..14 {
            prefs.push_recent_file(Path::new(&format!("/tmp/nonexistent_job_{idx}.chip.toml")));
        }
        assert_eq!(prefs.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(
            prefs.recent_files[0],
            PathBuf::from("/tmp/nonexistent_job_13.chip.toml")
        );

        // Re-opening an older item moves it to index 0 without duplicating
        prefs.push_recent_file(Path::new("/tmp/nonexistent_job_7.chip.toml"));
        assert_eq!(prefs.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(
            prefs.recent_files[0],
            PathBuf::from("/tmp/nonexistent_job_7.chip.toml")
        );
        assert_eq!(
            prefs
                .recent_files
                .iter()
                .filter(|p| p.as_path() == Path::new("/tmp/nonexistent_job_7.chip.toml"))
                .count(),
            1
        );
    }

    #[test]
    fn sim_backend_preferences_roundtrip_all_variants() {
        for choice in SimComputeBackendChoice::ALL {
            let prefs = UserPreferences {
                sim_backend: choice,
                ..UserPreferences::default()
            };
            let toml_text = prefs.to_toml_string().unwrap();
            let decoded = UserPreferences::from_toml_str(&toml_text).unwrap();
            assert_eq!(decoded.sim_backend, choice);
        }
        // Legacy prefs.toml without `sim_backend`, `sim_resolution`, or `sim_mesh_skinning`
        // defaults cleanly.
        let legacy = r#"
            schema_version = 1
            theme = "dark"
            sim_engine = "heightmap"
        "#;
        let decoded = UserPreferences::from_toml_str(legacy).unwrap();
        assert_eq!(decoded.sim_backend, SimComputeBackendChoice::Auto);
        assert_eq!(decoded.sim_resolution, SimResolution::Standard);
        assert!(decoded.sim_mesh_skinning);

        for res in SimResolution::ALL {
            for skin in [false, true] {
                let prefs = UserPreferences {
                    sim_resolution: res,
                    sim_mesh_skinning: skin,
                    ..UserPreferences::default()
                };
                let toml_text = prefs.to_toml_string().unwrap();
                let rt = UserPreferences::from_toml_str(&toml_text).unwrap();
                assert_eq!(rt.sim_resolution, res);
                assert_eq!(rt.sim_mesh_skinning, skin);
            }
        }
    }

    #[test]
    fn mcp_preferences_legacy_compat_roundtrip_and_unix_0600_permissions() {
        // Legacy prefs.toml without any MCP keys must default to 127.0.0.1:7843, no token.
        let legacy = r#"
            schema_version = 1
            theme = "dark"
            default_units = "mm"
        "#;
        let decoded = UserPreferences::from_toml_str(legacy).unwrap();
        assert_eq!(decoded.mcp_bind_host, "127.0.0.1");
        assert_eq!(decoded.mcp_port, 7843);
        assert_eq!(decoded.mcp_auth_token, None);

        // Legacy prefs.toml that still carries obsolete MCP flags must load cleanly without
        // error while preserving host/port/token and dropping retired keys on re-save.
        let legacy_ro_key = concat!("mcp_", "read", "_only");
        let legacy_with_enabled = format!(
            r#"
            schema_version = 1
            theme = "dark"
            mcp_enabled = true
            {legacy_ro_key} = true
            mcp_bind_host = "127.0.0.1"
            mcp_port = 7915
            mcp_auth_token = "legacy-token-abcdef"
        "#
        );
        let decoded_legacy = UserPreferences::from_toml_str(&legacy_with_enabled).unwrap();
        assert_eq!(decoded_legacy.mcp_bind_host, "127.0.0.1");
        assert_eq!(decoded_legacy.mcp_port, 7915);
        assert_eq!(
            decoded_legacy.mcp_auth_token.as_deref(),
            Some("legacy-token-abcdef")
        );
        let reserialized = decoded_legacy.to_toml_string().unwrap();
        assert!(
            !reserialized.contains("mcp_enabled"),
            "serialized prefs.toml must no longer emit obsolete mcp_enabled key:\n{reserialized}"
        );
        assert!(
            !reserialized.contains(legacy_ro_key),
            "serialized prefs.toml must no longer emit obsolete {legacy_ro_key} key:\n{reserialized}"
        );

        // Full MCP preferences round-trip cleanly.
        let custom = UserPreferences {
            mcp_bind_host: "0.0.0.0".to_string(),
            mcp_port: 7901,
            mcp_auth_token: Some("test-bearer-token-0123456789abcdef".to_string()),
            ..UserPreferences::default()
        };
        let toml_text = custom.to_toml_string().unwrap();
        let rt = UserPreferences::from_toml_str(&toml_text).unwrap();
        assert_eq!(rt, custom);

        // Saving prefs with a bearer token on Unix enforces 0o600 permissions even over an existing file.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let tmp_dir = std::env::temp_dir()
                .join(format!("chipcutter_prefs_mcp_test_{}", std::process::id()));
            let _ = std::fs::create_dir_all(&tmp_dir);
            let prefs_path = tmp_dir.join("prefs.toml");
            std::fs::write(&prefs_path, "schema_version = 1\n").unwrap();
            std::fs::set_permissions(&prefs_path, std::fs::Permissions::from_mode(0o644)).unwrap();

            save_prefs_to_path(&custom, &prefs_path).unwrap();
            let mode = std::fs::metadata(&prefs_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                mode, 0o600,
                "prefs.toml containing mcp_auth_token must have 0o600 permissions, got {mode:#o}"
            );

            let _ = std::fs::remove_dir_all(&tmp_dir);
        }
    }

    #[test]
    fn recent_files_strip_windows_verbatim_and_match_cross_platform_variants() {
        let verbatim = Path::new(r"\\?\C:\Users\runneradmin\AppData\Local\Temp\bracket_cut.nc");
        let plain = Path::new(r"C:\Users\runneradmin\AppData\Local\Temp\bracket_cut.nc");
        let forward_lower = Path::new(r"c:/users/runneradmin/appdata/local/temp/bracket_cut.nc");
        let other = Path::new(r"C:\Users\runneradmin\AppData\Local\Temp\other_part.nc");

        assert_eq!(strip_windows_verbatim_prefix(verbatim), plain);
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\filesrv\shop\job.nc")),
            Path::new(r"\\filesrv\shop\job.nc")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new("/tmp/part.nc")),
            Path::new("/tmp/part.nc")
        );

        assert!(recent_paths_match(verbatim, plain));
        assert!(recent_paths_match(verbatim, forward_lower));
        assert!(recent_paths_match(plain, forward_lower));
        assert!(!recent_paths_match(verbatim, other));
        assert!(!recent_paths_match(
            Path::new("/tmp/a.nc"),
            Path::new("/tmp/b.nc")
        ));

        let mut prefs = UserPreferences::default();
        prefs.recent_files.push(verbatim.to_path_buf());
        assert!(prefs.contains_recent_file(plain));
        assert!(prefs.contains_recent_file(forward_lower));
        assert!(!prefs.contains_recent_file(other));

        // Pushing the plain equivalent strips the verbatim prefix and deduplicates the legacy entry.
        prefs.push_recent_file(plain);
        assert_eq!(prefs.recent_files.len(), 1);
        assert_eq!(prefs.recent_files[0], plain);
    }

    #[cfg(unix)]
    #[test]
    fn recent_files_match_and_deduplicate_symlinked_directories() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!(
            "chipcutter_recent_symlink_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let real_dir = base.join("private_target");
        let link_dir = base.join("var_alias");
        std::fs::create_dir_all(&real_dir).unwrap();
        symlink(&real_dir, &link_dir).unwrap();

        let real_file = real_dir.join("bracket_cut.nc");
        let alias_file = link_dir.join("bracket_cut.nc");
        std::fs::write(&real_file, "G21\nM30\n").unwrap();

        let mut prefs = UserPreferences::default();
        prefs.push_recent_file(&alias_file);
        assert!(
            prefs.contains_recent_file(&alias_file),
            "symlinked path must match recorded canonical entry"
        );
        assert!(
            prefs.contains_recent_file(&real_file),
            "real target path must match recorded canonical entry"
        );

        // Re-pushing through the canonical target path must deduplicate cleanly.
        prefs.push_recent_file(&real_file);
        assert_eq!(prefs.recent_files.len(), 1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
