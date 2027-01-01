//! First-class **Tool Library** document tab (`TabContent::ToolLibrary`, `[T]`) inside the
//! unified 5-kind [`WorkspaceTab`] desktop architecture (`p64-m7`).
//!
//! Supports four library sources (`ProjectTools`, `GlobalUserTools`, `BuiltInStarter`, and
//! `PortableFile`), copy-on-write built-in starter auto-forking on first edit, per-tab
//! `Ctrl+Z`/`Ctrl+Y` Undo/Redo, first-time `Save -> Save As (.tools.toml)` defaulting to the
//! active project directory, in-tab Fusion 360 `.json`/`.tools` import, and typed
//! [`ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}`] file I/O.

use std::path::{Path, PathBuf};

use chip_machines::{MachineLibraryCommand, MachineLibraryOutcome};
use chip_project::{ProjectCommand, ProjectDocument, ProjectSession, QueryContext};
use chip_tools::{
    FusionImportError, FusionImportReport, TOOLS_FILE_SUFFIX, Tool, ToolId, ToolLibrary,
    ToolLibraryCommand, ToolLibraryOutcome, default_global_tool_library_path,
    default_starter_tool_library, import_fusion_library_bytes, import_fusion_library_path,
};

use crate::{
    app::{
        ChipCutterApp,
        tabs::{TabContent, TabId, TabManager, WorkspaceTab},
    },
    panels::tool_library::{
        ToolLibraryEditorActions, ToolLibraryEditorState, ToolLibraryFilter,
        ToolLibraryMachineContext, ToolLibraryTabHeaderCtx,
    },
    theme::ThemeTokens,
};

/// Returns `true` when `path` ends with `.tools.toml` (case-insensitive).
#[must_use]
pub fn is_tools_file_path(path: &Path) -> bool {
    path.to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(TOOLS_FILE_SUFFIX)
}

/// Source provenance of a first-class `[T]` Tool Library document tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolLibrarySourceKind {
    /// Embedded tool list (and optional linked `tools_file`) of an open CAM project tab.
    ProjectTools { source_tab_id: Option<TabId> },
    /// Unified user global tool catalog (built-ins + custom user tools + active machine preferred).
    GlobalUserTools,
    /// Strictly read-only compiled-in starter tool catalog (auto-forks on first edit).
    BuiltInStarter,
    /// Standalone portable `.tools.toml` document (loaded from disk, new, or forked).
    PortableFile,
}

impl ToolLibrarySourceKind {
    /// Human-readable source badge label displayed in the `[T]` tab header strip.
    #[must_use]
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::ProjectTools { .. } => "Project Tools",
            Self::GlobalUserTools => "Global User Tools",
            Self::BuiltInStarter => "Built-In Starter Tools",
            Self::PortableFile => "Portable Tool Library",
        }
    }

    /// Machine-readable slug matching BDD scenario parameters.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ProjectTools { .. } => "project-tools",
            Self::GlobalUserTools => "global-user-tools",
            Self::BuiltInStarter => "builtin-starter",
            Self::PortableFile => "portable-tools-file",
        }
    }
}

/// First-class **Tool Library** document tab (`[T]`) with copy-on-write built-in auto-forking,
/// per-tab Undo/Redo history, and portable `.tools.toml` save/load lifecycle.
pub struct ToolLibraryTab {
    pub source: ToolLibrarySourceKind,
    pub library: ToolLibrary,
    pub clean_snapshot: ToolLibrary,
    pub is_builtin_readonly_view: bool,
    pub forked_from_builtin: bool,
    pub file_path: Option<PathBuf>,
    pub canonical_source_path: Option<PathBuf>,
    pub dirty: bool,
    pub undo_stack: Vec<(String, ToolLibrary)>,
    pub redo_stack: Vec<(String, ToolLibrary)>,
    pub editor: ToolLibraryEditorState,
    pub custom_save_dir: Option<PathBuf>,
}

impl ToolLibraryTab {
    #[must_use]
    pub fn from_project_tools(
        project_name: &str,
        source_tab_id: Option<TabId>,
        tools: Vec<Tool>,
        file_path: Option<PathBuf>,
    ) -> Self {
        let mut library = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: format!("{project_name} Tools"),
            tools,
        };
        library.sort_deterministically();
        let canonical = file_path.as_deref().map(TabManager::canonicalize_path);
        let clean_snapshot = library.clone();
        Self {
            source: ToolLibrarySourceKind::ProjectTools { source_tab_id },
            library,
            clean_snapshot,
            is_builtin_readonly_view: false,
            forked_from_builtin: false,
            file_path,
            canonical_source_path: canonical,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            editor: ToolLibraryEditorState::new(),
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn from_global_catalog(library: ToolLibrary, file_path: Option<PathBuf>) -> Self {
        let canonical = file_path.as_deref().map(TabManager::canonicalize_path);
        let clean_snapshot = library.clone();
        Self {
            source: ToolLibrarySourceKind::GlobalUserTools,
            library,
            clean_snapshot,
            is_builtin_readonly_view: false,
            forked_from_builtin: false,
            file_path,
            canonical_source_path: canonical,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            editor: ToolLibraryEditorState::new(),
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn from_builtin_starter(mut library: ToolLibrary) -> Self {
        library.sort_deterministically();
        let clean_snapshot = library.clone();
        Self {
            source: ToolLibrarySourceKind::BuiltInStarter,
            library,
            clean_snapshot,
            is_builtin_readonly_view: true,
            forked_from_builtin: false,
            file_path: None,
            canonical_source_path: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            editor: ToolLibraryEditorState::new(),
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn from_portable_file(
        mut library: ToolLibrary,
        file_path: PathBuf,
        canonical_source_path: Option<PathBuf>,
    ) -> Self {
        library.sort_deterministically();
        let clean_snapshot = library.clone();
        Self {
            source: ToolLibrarySourceKind::PortableFile,
            library,
            clean_snapshot,
            is_builtin_readonly_view: false,
            forked_from_builtin: false,
            file_path: Some(file_path),
            canonical_source_path,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            editor: ToolLibraryEditorState::new(),
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn new_empty_custom() -> Self {
        let library = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "Custom Tool Library".to_string(),
            tools: Vec::new(),
        };
        let clean_snapshot = library.clone();
        Self {
            source: ToolLibrarySourceKind::PortableFile,
            library,
            clean_snapshot,
            is_builtin_readonly_view: false,
            forked_from_builtin: false,
            file_path: None,
            canonical_source_path: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            editor: ToolLibraryEditorState::new(),
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn display_title(&self) -> String {
        if let Some(p) = &self.file_path
            && let Some(fname) = p.file_name().and_then(|s| s.to_str())
            && !fname.trim().is_empty()
            && self.source == ToolLibrarySourceKind::PortableFile
        {
            return fname
                .strip_suffix(TOOLS_FILE_SUFFIX)
                .unwrap_or(fname)
                .to_string();
        }
        if self.library.name.trim().is_empty() {
            self.source.display_label().to_string()
        } else {
            self.library.name.clone()
        }
    }

    #[must_use]
    pub fn tooltip_text(&self) -> String {
        if let Some(p) = &self.file_path {
            format!(
                "Tool Library ({}) — {}",
                self.source.display_label(),
                p.display()
            )
        } else if self.is_builtin_readonly_view {
            format!(
                "Built-In Starter Tool Library (read-only) — {}",
                self.library.name
            )
        } else {
            format!(
                "Tool Library ({}) — {}",
                self.source.display_label(),
                self.library.name
            )
        }
    }

    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    #[must_use]
    pub fn matches_canonical_path(&self, canonical: &Path) -> bool {
        self.canonical_source_path
            .as_deref()
            .is_some_and(|p| p == canonical)
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[must_use]
    pub fn peek_undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|(l, _)| l.as_str())
    }

    #[must_use]
    pub fn peek_redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|(l, _)| l.as_str())
    }

    /// Commits a user edit to `self.library`, automatically copy-on-write forking a read-only
    /// built-in starter library into an unsaved dirty custom library on the first edit without
    /// mutating any compiled-in starter tools.
    pub fn commit_edit(&mut self, label: impl Into<String>, before: ToolLibrary) {
        let label_str = label.into();
        let baseline_before = if self.is_builtin_readonly_view {
            let orig_name = before.name.clone();
            let custom_name = if orig_name.ends_with("(Custom)") {
                orig_name
            } else {
                format!("{orig_name} (Custom)")
            };
            self.library.name = custom_name.clone();
            self.is_builtin_readonly_view = false;
            self.forked_from_builtin = true;
            self.source = ToolLibrarySourceKind::PortableFile;
            self.file_path = None;
            self.canonical_source_path = None;
            let mut b = before;
            b.name = custom_name;
            b
        } else {
            before
        };

        self.undo_stack.push((label_str, baseline_before));
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> Option<String> {
        let (label, prev) = self.undo_stack.pop()?;
        let current = std::mem::replace(&mut self.library, prev);
        self.redo_stack.push((label.clone(), current));
        if !self.library.tools.is_empty()
            && self.editor.selected_tool_idx >= self.library.tools.len()
        {
            self.editor.selected_tool_idx = self.library.tools.len() - 1;
        }
        self.dirty = (self.forked_from_builtin && self.file_path.is_none())
            || self.library != self.clean_snapshot;
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let (label, next) = self.redo_stack.pop()?;
        let current = std::mem::replace(&mut self.library, next);
        self.undo_stack.push((label.clone(), current));
        if !self.library.tools.is_empty()
            && self.editor.selected_tool_idx >= self.library.tools.len()
        {
            self.editor.selected_tool_idx = self.library.tools.len() - 1;
        }
        self.dirty = (self.forked_from_builtin && self.file_path.is_none())
            || self.library != self.clean_snapshot;
        Some(label)
    }
}

fn suggest_tools_filename(lib: &ToolLibrary) -> String {
    let raw: String = lib
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = raw.trim_matches('_');
    let stem = if trimmed.is_empty() {
        "custom_tools"
    } else {
        trimmed
    };
    format!("{stem}{TOOLS_FILE_SUFFIX}")
}

impl ChipCutterApp {
    /// Opens or focuses a `[T]` Tool Library tab showing the active CAM project's tools.
    pub fn open_project_tools_tab(&mut self) -> TabId {
        let source_cam = self
            .tab_manager
            .active_tab()
            .or_else(|| self.tab_manager.iter_project_tabs().last());
        let (source_tab_id, proj_name, tools, tools_file_path) = match source_cam {
            Some(tab) => {
                let proj_dir = tab.active_project_dir();
                let resolved = chip_project::resolve_project_tools(tab.project(), proj_dir).ok();
                let tools = resolved
                    .as_ref()
                    .map(|r| r.effective_tools.clone())
                    .unwrap_or_else(|| tab.project().tools.clone());
                let file_path = resolved.and_then(|r| r.source_path);
                (
                    Some(tab.id),
                    tab.project().project_name.clone(),
                    tools,
                    file_path,
                )
            }
            None => (None, "Project".to_string(), Vec::new(), None),
        };

        if let Some(existing) = self.tab_manager.tabs.iter().find(|t| {
            matches!(
                t.as_tool_library().map(|tl| tl.source),
                Some(ToolLibrarySourceKind::ProjectTools {
                    source_tab_id: sid
                }) if sid == source_tab_id
            )
        }) {
            let id = existing.id;
            let _ = self.switch_to_tab(id);
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut()
                && !tl.dirty
            {
                tl.library.tools = tools;
                tl.library.sort_deterministically();
                tl.clean_snapshot = tl.library.clone();
            }
            return id;
        }

        let id = self.tab_manager.alloc_tab_id();
        let tab =
            ToolLibraryTab::from_project_tools(&proj_name, source_tab_id, tools, tools_file_path);
        self.tab_manager.tabs.push(WorkspaceTab {
            id,
            content: TabContent::ToolLibrary(Box::new(tab)),
        });
        self.tab_manager.active_tab_idx = Some(self.tab_manager.tabs.len() - 1);
        id
    }

    /// Opens or focuses the `[T]` Global User Tools tab, optionally focusing `select_tool_id`.
    pub fn open_global_tool_library_tab(&mut self, select_tool_id: Option<&ToolId>) -> TabId {
        if let Some(tid) = select_tool_id
            && !self.global_tools.tools.iter().any(|t| &t.id == tid)
            && let Some(pt) = self
                .tab_manager
                .active_tab()
                .or_else(|| self.tab_manager.iter_project_tabs().last())
                .and_then(|t| t.project().tool(tid).cloned())
        {
            let _ = self.execute_tool_library_command(ToolLibraryCommand::UpsertTool {
                tool: Box::new(pt),
            });
        }

        let existing_id = self
            .tab_manager
            .tabs
            .iter()
            .find(|t| {
                t.as_tool_library()
                    .is_some_and(|tl| tl.source == ToolLibrarySourceKind::GlobalUserTools)
            })
            .map(|t| t.id);

        let tab_id = if let Some(id) = existing_id {
            let _ = self.switch_to_tab(id);
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                tl.library = self.global_tools.clone();
            }
            id
        } else {
            let id = self.tab_manager.alloc_tab_id();
            let storage_path = self
                .tool_library_session
                .storage_path()
                .map(Path::to_path_buf);
            let tab = ToolLibraryTab::from_global_catalog(self.global_tools.clone(), storage_path);
            self.tab_manager.tabs.push(WorkspaceTab {
                id,
                content: TabContent::ToolLibrary(Box::new(tab)),
            });
            self.tab_manager.active_tab_idx = Some(self.tab_manager.tabs.len() - 1);
            id
        };

        if let Some(tid) = select_tool_id
            && let Some(tl) = self.tab_manager.active_tool_library_tab_mut()
            && let Some(idx) = tl.library.tools.iter().position(|t| &t.id == tid)
        {
            tl.editor.filter = ToolLibraryFilter::All;
            tl.editor.selected_tool_idx = idx;
            tl.editor.selected_preset_idx = 0;
            tl.editor.scroll_to_selected = true;
        }

        tab_id
    }

    /// Opens or focuses the read-only `[T]` Built-In Starter Tools tab (auto-forks on first edit).
    pub fn open_builtin_starter_tool_library_tab(&mut self) -> TabId {
        if let Some(existing) = self.tab_manager.tabs.iter().find(|t| {
            t.as_tool_library().is_some_and(|tl| {
                tl.source == ToolLibrarySourceKind::BuiltInStarter && tl.is_builtin_readonly_view
            })
        }) {
            let id = existing.id;
            let _ = self.switch_to_tab(id);
            return id;
        }

        let id = self.tab_manager.alloc_tab_id();
        let tab = ToolLibraryTab::from_builtin_starter(default_starter_tool_library());
        self.tab_manager.tabs.push(WorkspaceTab {
            id,
            content: TabContent::ToolLibrary(Box::new(tab)),
        });
        self.tab_manager.active_tab_idx = Some(self.tab_manager.tabs.len() - 1);
        id
    }

    /// Opens a fresh unsaved custom `[T]` Tool Library document tab.
    pub fn open_new_tool_library_tab(&mut self) -> TabId {
        let id = self.tab_manager.alloc_tab_id();
        let tab = ToolLibraryTab::new_empty_custom();
        self.tab_manager.tabs.push(WorkspaceTab {
            id,
            content: TabContent::ToolLibrary(Box::new(tab)),
        });
        self.tab_manager.active_tab_idx = Some(self.tab_manager.tabs.len() - 1);
        id
    }

    /// Opens a portable `.tools.toml` file from disk into a clean `[T]` document tab via
    /// [`ToolLibraryCommand::LoadToolLibraryFromFile`], focusing any already-open tab matching
    /// the canonical path.
    pub fn open_tool_library_file_tab(&mut self, path: &Path) -> Result<TabId, String> {
        let canonical = TabManager::canonicalize_path(path);
        if let Some(existing) = self.tab_manager.find_by_canonical_path(&canonical) {
            let _ = self.switch_to_tab(existing);
            return Ok(existing);
        }
        let outcome = self
            .tool_library_session
            .execute(ToolLibraryCommand::LoadToolLibraryFromFile {
                source_path: path.to_path_buf(),
            })
            .map_err(|e| e.to_string())?;
        let ToolLibraryOutcome::ToolLibraryLoadedFromFile {
            library,
            source_path,
        } = outcome
        else {
            return Err("Unexpected command outcome from LoadToolLibraryFromFile.".to_string());
        };
        let id = self.tab_manager.alloc_tab_id();
        let tab = ToolLibraryTab::from_portable_file(*library, source_path, Some(canonical));
        self.tab_manager.tabs.push(WorkspaceTab {
            id,
            content: TabContent::ToolLibrary(Box::new(tab)),
        });
        self.tab_manager.active_tab_idx = Some(self.tab_manager.tabs.len() - 1);
        self.record_recent_file(path);
        Ok(id)
    }

    /// Opens the Tool Library `[T]` tab, optionally focusing and scrolling to `select_tool_id`.
    pub(crate) fn open_tool_library_for_tool(&mut self, select_tool_id: Option<&ToolId>) {
        let _ = self.open_global_tool_library_tab(select_tool_id);
    }

    /// Default directory for `.tools.toml` Save As / Load File dialogs: active/most-recent saved
    /// CAM project directory, falling back to OS user configuration directory.
    #[must_use]
    pub(crate) fn default_tool_library_dialog_dir(&self) -> Option<PathBuf> {
        let project_dir = self
            .tab_manager
            .active_tab()
            .and_then(|t| t.active_project_dir().map(Path::to_path_buf))
            .or_else(|| {
                self.tab_manager
                    .tabs
                    .iter()
                    .rev()
                    .filter_map(WorkspaceTab::as_project)
                    .find_map(|t| t.active_project_dir().map(Path::to_path_buf))
            });
        if project_dir.is_some() {
            return project_dir;
        }
        self.tab_manager
            .active_tool_library_tab()
            .and_then(|t| t.custom_save_dir.clone())
            .or_else(|| {
                default_global_tool_library_path().and_then(|p| p.parent().map(Path::to_path_buf))
            })
    }

    /// Prompts for a `.tools.toml` file and opens it in a `[T]` document tab.
    pub(crate) fn open_tool_library_file_dialog(&mut self) {
        let dir = self.default_tool_library_dialog_dir();
        if let Some(path) = self.run_open_profile_file_dialog(dir, "ChipCutter Tool Library")
            && let Err(err) = self.open_tool_library_file_tab(&path)
        {
            self.push_log(format!(
                "[TOOLS] Failed to open '{}': {err}",
                path.display()
            ));
        }
    }

    /// Saves the active `[T]` Tool Library document tab to `target_path` (if `Some`) or its
    /// existing `file_path` via [`ToolLibraryCommand::SaveToolLibraryToFile`].
    pub fn save_active_tool_library_tab(
        &mut self,
        target_path: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let Some(tab) = self.tab_manager.active_tool_library_tab() else {
            return Err("No active Tool Library document tab.".to_string());
        };
        let source = tab.source;
        let library = tab.library.clone();
        let explicit_path = target_path
            .map(Path::to_path_buf)
            .or_else(|| tab.file_path.clone());

        if source == ToolLibrarySourceKind::GlobalUserTools && target_path.is_none() {
            self.sync_global_tools_from_active_tab();
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                tl.clean_snapshot = tl.library.clone();
                tl.dirty = false;
                tl.editor.status_banner =
                    Some("Saved custom tools to Global Tool Library.".to_string());
            }
            let out_path = self
                .tool_library_session
                .storage_path()
                .map(Path::to_path_buf)
                .or_else(default_global_tool_library_path)
                .unwrap_or_else(|| PathBuf::from("default.tools.toml"));
            return Ok(out_path);
        }

        let Some(dest) = explicit_path else {
            return Err("No file path assigned; use Save As (.tools.toml) first.".to_string());
        };

        let outcome = self
            .tool_library_session
            .execute(ToolLibraryCommand::SaveToolLibraryToFile {
                library: Box::new(library),
                target_path: dest,
            })
            .map_err(|e| e.to_string())?;
        let ToolLibraryOutcome::ToolLibrarySavedToFile {
            library: saved,
            target_path: saved_path,
        } = outcome
        else {
            return Err("Unexpected command outcome from SaveToolLibraryToFile.".to_string());
        };

        let canonical = TabManager::canonicalize_path(&saved_path);
        if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
            tl.library = (*saved).clone();
            tl.clean_snapshot = (*saved).clone();
            tl.file_path = Some(saved_path.clone());
            tl.canonical_source_path = Some(canonical);
            tl.is_builtin_readonly_view = false;
            tl.forked_from_builtin = false;
            tl.dirty = false;
            tl.editor.status_banner = Some(format!(
                "Saved '{}' to {}.",
                saved.name,
                saved_path.display()
            ));
        }
        self.record_recent_file(&saved_path);
        Ok(saved_path)
    }

    /// Prompts `Save As (.tools.toml)...` for the active `[T]` tab defaulting to the active
    /// project directory (else OS user config directory).
    pub(crate) fn save_active_tool_library_as_dialog(&mut self) -> bool {
        let suggested = self.tab_manager.active_tool_library_tab().map_or_else(
            || "custom_tools.tools.toml".to_string(),
            |t| suggest_tools_filename(&t.library),
        );
        let default_dir = self.default_tool_library_dialog_dir();
        if let Some(dest) =
            self.run_save_profile_file_dialog(default_dir, &suggested, "ChipCutter Tool Library")
        {
            match self.save_active_tool_library_tab(Some(&dest)) {
                Ok(_) => return true,
                Err(err) => {
                    if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                        tl.editor.status_banner = Some(format!("Save failed: {err}"));
                    }
                    return false;
                }
            }
        }
        false
    }

    /// Imports a Fusion 360 `.json` / `.tools` file from `path` directly into the active `[T]`
    /// Tool Library tab, committing an Undo snapshot and marking the tab dirty.
    pub fn import_fusion_into_active_tool_library_tab_path(
        &mut self,
        path: &Path,
    ) -> Result<FusionImportReport, FusionImportError> {
        let rep = import_fusion_library_path(path, None)?;
        self.merge_fusion_import_into_active_tab(rep.clone(), &path.display().to_string());
        Ok(rep)
    }

    /// Dialog-free Fusion 360 `.json` / `.tools` import into the active `[T]` tab (or global
    /// library when no `[T]` tab is active).
    pub fn import_fusion_into_active_tool_library_tab_bytes(
        &mut self,
        bytes: &[u8],
        lib_name: &str,
    ) -> Result<FusionImportReport, FusionImportError> {
        let rep = import_fusion_library_bytes(bytes, lib_name).inspect_err(|err| {
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                tl.editor.status_banner = Some(format!("Import error: {err}"));
            }
        })?;
        self.merge_fusion_import_into_active_tab(rep.clone(), lib_name);
        Ok(rep)
    }

    fn merge_fusion_import_into_active_tab(&mut self, rep: FusionImportReport, source_label: &str) {
        let is_global_tab = self
            .tab_manager
            .active_tool_library_tab()
            .is_some_and(|tl| tl.source == ToolLibrarySourceKind::GlobalUserTools);
        let msg = format!(
            "Imported {} tool(s) & {} preset(s) from '{source_label}' ({} warning(s)).",
            rep.imported_tool_count,
            rep.imported_preset_count,
            rep.warnings.len()
        );

        let mut prepared_tools = Vec::with_capacity(rep.library.tools.len());
        if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
            let before = tl.library.clone();
            for mut t in rep.library.tools.clone() {
                if is_global_tab && self.global_tool_catalog.builtin_tool_ids.contains(&t.id) {
                    let mut cand = ToolId(format!("user_{}", t.id.0));
                    let mut n = 2usize;
                    while tl.library.tools.iter().any(|x| x.id == cand)
                        || self.global_tool_catalog.builtin_tool_ids.contains(&cand)
                    {
                        cand = ToolId(format!("user_{}_{n}", t.id.0));
                        n += 1;
                    }
                    t.id = cand;
                }
                if is_global_tab {
                    self.global_tool_catalog.user_tool_ids.insert(t.id.clone());
                }
                prepared_tools.push(t);
            }
            let mut session = chip_tools::ToolLibrarySession::in_memory(
                tl.library.clone(),
                std::collections::BTreeSet::new(),
            );
            if session
                .execute(ToolLibraryCommand::ImportTools {
                    tools: prepared_tools.clone(),
                    overwrite_existing: true,
                })
                .is_ok()
            {
                tl.library = session.library().clone();
            }
            tl.commit_edit("Import Fusion 360 Tool Library", before);
            tl.editor.status_banner = Some(msg.clone());
        } else {
            prepared_tools = rep.library.tools;
        }

        if is_global_tab || self.tab_manager.active_tool_library_tab().is_none() {
            let _ = self.execute_tool_library_command(ToolLibraryCommand::ImportTools {
                tools: prepared_tools,
                overwrite_existing: true,
            });
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                tl.library = self.global_tools.clone();
                tl.clean_snapshot = tl.library.clone();
                tl.dirty = false;
                tl.editor.status_banner = Some(msg.clone());
            }
        }
        self.push_log(msg);
    }

    /// Synchronizes user-owned tool edits from the active `GlobalUserTools` tab through
    /// `self.tool_library_session` (`ToolLibraryCommand`), keeping compiled-in built-ins read-only.
    pub(crate) fn sync_global_tools_from_active_tab(&mut self) {
        let Some((tab_lib, selected_id)) = self.tab_manager.active_tool_library_tab().map(|tl| {
            let sel = tl
                .library
                .tools
                .get(tl.editor.selected_tool_idx)
                .map(|t| t.id.clone());
            (tl.library.clone(), sel)
        }) else {
            return;
        };

        self.global_tools = tab_lib;
        let desired_user_tools: Vec<Tool> = self
            .global_tools
            .tools
            .iter()
            .filter(|t| {
                self.global_tool_catalog.is_user_tool(&t.id)
                    && !self.global_tool_catalog.is_builtin(&t.id)
            })
            .cloned()
            .collect();
        let desired_ids: std::collections::BTreeSet<ToolId> =
            desired_user_tools.iter().map(|t| t.id.clone()).collect();
        let removed_ids: Vec<ToolId> = self
            .tool_library_session
            .library()
            .tools
            .iter()
            .filter(|t| !desired_ids.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();

        let mut last_err: Option<String> = None;
        for tool_id in removed_ids {
            if let Err(err) = self
                .tool_library_session
                .execute(ToolLibraryCommand::DeleteTool { tool_id })
            {
                last_err = Some(err.to_string());
            }
        }
        for tool in desired_user_tools {
            let changed = self
                .tool_library_session
                .library()
                .tool(&tool.id)
                .is_none_or(|existing| existing != &tool);
            if changed
                && let Err(err) =
                    self.tool_library_session
                        .execute(ToolLibraryCommand::UpsertTool {
                            tool: Box::new(tool),
                        })
            {
                last_err = Some(err.to_string());
            }
        }

        self.sync_active_machine_tools();
        if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
            tl.library = self.global_tools.clone();
            if let Some(err) = last_err {
                tl.editor.status_banner = Some(format!("Save global tool library failed: {err}"));
            }
            if let Some(sel_id) = selected_id
                && let Some(new_idx) = tl.library.tools.iter().position(|t| t.id == sel_id)
            {
                tl.editor.selected_tool_idx = new_idx;
            }
        }
    }

    /// Renders the active `[T]` Tool Library document tab directly inside `CentralPanel`.
    pub(crate) fn draw_tool_library_central_panel(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &egui::Context,
    ) {
        let tok = ThemeTokens::for_theme(self.theme);
        let active_tab_id = self.tab_manager.active_tab_id();

        // Find the target CAM project tab (if any) for "Sync / Embed into Active Project" and
        // active-operation in-use warnings.
        let target_cam_tab_id: Option<TabId> = self
            .tab_manager
            .active_tool_library_tab()
            .and_then(|tl| match tl.source {
                ToolLibrarySourceKind::ProjectTools { source_tab_id } => source_tab_id,
                _ => None,
            })
            .or_else(|| {
                self.tab_manager
                    .tabs
                    .iter()
                    .rev()
                    .find(|t| t.as_project().is_some())
                    .map(|t| t.id)
            });

        let active_mid = target_cam_tab_id
            .and_then(|id| self.tab_manager.tab_by_id(id))
            .map(|t| t.project().effective_machine_id().to_string())
            .unwrap_or_else(|| self.session.prefs.default_machine_id.clone());

        let machines_snap = self.machines.clone();
        let preferred_snap = self.global_tool_catalog.preferred_tool_ids.clone();
        let builtin_snap = self.global_tool_catalog.builtin_tool_ids.clone();
        let mut user_tool_ids = self.global_tool_catalog.user_tool_ids.clone();

        // Extract a temporary working ProjectSession clone only if no CAM tab exists, or operate
        // against the target CAM tab's session via a temporary borrow-free split.
        let mut scratch_session = ProjectSession::new(ProjectDocument::new("Untitled Job"));
        let mut scratch_logs = Vec::new();
        let has_open_project = target_cam_tab_id.is_some();

        // Snapshot target CAM doc for in-use reference checks & caliper queries.
        let cam_doc_snap = target_cam_tab_id
            .and_then(|id| self.tab_manager.tab_by_id(id))
            .map(|t| t.project().clone());
        if let Some(doc) = cam_doc_snap {
            scratch_session = ProjectSession::new(doc);
        }

        let mut panel_actions = ToolLibraryEditorActions::default();
        let mut synced_tools_to_embed: Vec<Tool> = Vec::new();
        let mut tab_source = ToolLibrarySourceKind::GlobalUserTools;
        let mut edited_in_frame = false;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(tok.app_bg)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ui, |ui| {
                if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                    tab_source = tl.source;
                    let before_lib = tl.library.clone();
                    let header = ToolLibraryTabHeaderCtx {
                        source_label: tl.source.display_label(),
                        file_path: tl.file_path.as_deref(),
                        is_builtin_readonly_view: tl.is_builtin_readonly_view,
                        is_dirty: tl.dirty,
                        allow_builtin_auto_fork: tl.is_builtin_readonly_view,
                        has_open_project,
                    };
                    let machine_ctx =
                        (tl.source == ToolLibrarySourceKind::GlobalUserTools).then(|| {
                            ToolLibraryMachineContext {
                                machines: &machines_snap,
                                active_machine_id: &active_mid,
                                preferred_tool_ids: &preferred_snap,
                                user_tool_ids: &mut user_tool_ids,
                                builtin_tool_ids: &builtin_snap,
                            }
                        });

                    panel_actions = tl.editor.show_tab_ui(
                        ui,
                        &mut tl.library,
                        &mut scratch_session,
                        &mut scratch_logs,
                        machine_ctx,
                        header,
                    );

                    if let Some(sync_tool) = panel_actions.sync_tool_to_project.take() {
                        synced_tools_to_embed.push(sync_tool);
                    }

                    if tl.library != before_lib {
                        edited_in_frame = true;
                        let lbl = panel_actions.mutated_label.unwrap_or("Edit Tool Library");
                        tl.commit_edit(lbl, before_lib);
                    }
                }
            });

        self.global_tool_catalog.user_tool_ids = user_tool_ids;
        for msg in scratch_logs {
            self.push_log(msg);
        }

        // Apply any requested "Sync / Embed into Active Project" directly on the real CAM tab
        // through ProjectCommand::SyncProjectTools (0/0/0/0 command encapsulation).
        if !synced_tools_to_embed.is_empty()
            && let Some(cam_id) = target_cam_tab_id
        {
            let lib_ctx = self
                .tab_manager
                .active_tool_library_tab()
                .map(|tl| tl.library.clone())
                .unwrap_or_else(|| self.global_tools.clone());
            if let Some(cam_tab) = self.tab_manager.tab_by_id_mut(cam_id) {
                let qctx = QueryContext::empty().with_tool_library(&lib_ctx);
                let res = cam_tab.doc_session.execute_with_context(
                    ProjectCommand::SyncProjectTools {
                        tools: synced_tools_to_embed.clone(),
                        overwrite_existing: true,
                        prune_unused: false,
                        undo_label: Some("Sync Tool into Project".to_string()),
                    },
                    &qctx,
                );
                if res.is_ok()
                    && let Some(first) = synced_tools_to_embed.first()
                    && let Some(tl) = self.tab_manager.active_tool_library_tab_mut()
                {
                    tl.editor.status_banner = Some(format!(
                        "Synced T{} ('{}') into project.",
                        first.tool_number, first.name
                    ));
                }
            }
        }

        // Persist GlobalUserTools mutations immediately through ToolLibraryCommand so global catalog
        // stays consistent across open CAM tabs and tests.
        if tab_source == ToolLibrarySourceKind::GlobalUserTools
            && (panel_actions.save_user_global_tools || edited_in_frame)
        {
            self.sync_global_tools_from_active_tab();
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                tl.clean_snapshot = tl.library.clone();
                tl.dirty = false;
            }
        } else if let ToolLibrarySourceKind::ProjectTools {
            source_tab_id: Some(cam_id),
        } = tab_source
            && edited_in_frame
            && let Some(updated_tools) = self
                .tab_manager
                .active_tool_library_tab()
                .map(|tl| tl.library.tools.clone())
            && let Some(cam_tab) = self.tab_manager.tab_by_id_mut(cam_id)
        {
            let _ = cam_tab.execute_command_with_context(
                ProjectCommand::SyncProjectTools {
                    tools: updated_tools,
                    overwrite_existing: true,
                    prune_unused: false,
                    undo_label: Some("Update Project Tool Library".to_string()),
                },
                Some(&self.global_tools),
            );
        }

        if panel_actions.save_clicked {
            let _ = self.save_active_document_dialog();
        }
        if panel_actions.save_as_clicked {
            let _ = self.save_active_document_as_dialog();
        }
        if panel_actions.load_file_clicked {
            self.open_tool_library_file_dialog();
        }
        if panel_actions.import_fusion_clicked {
            let dir = self.default_tool_library_dialog_dir();
            if let Some(path) = self.run_open_fusion_file_dialog(dir) {
                match import_fusion_library_path(&path, None) {
                    Ok(rep) => {
                        self.merge_fusion_import_into_active_tab(rep, &path.display().to_string());
                    }
                    Err(err) => {
                        if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                            tl.editor.status_banner = Some(format!("Import error: {err}"));
                        }
                    }
                }
            }
        }

        if let Some(new_mid) = panel_actions.switch_machine_id {
            // Switch active machine on the most recent open CAM project tab (or default pref).
            if let Some(cam_id) = target_cam_tab_id {
                let prev_active = active_tab_id;
                let _ = self.switch_to_tab(cam_id);
                self.request_machine_switch(new_mid, false);
                if let Some(prev) = prev_active {
                    let _ = self.switch_to_tab(prev);
                }
            } else {
                self.session.prefs.default_machine_id = new_mid;
                self.sync_active_machine_tools();
            }
            if let Some(tl) = self.tab_manager.active_tool_library_tab_mut()
                && tl.source == ToolLibrarySourceKind::GlobalUserTools
            {
                tl.library = self.global_tools.clone();
            }
        }

        if panel_actions.clone_active_machine {
            let src_id = self.active_machine_id_string();
            let src_name = self
                .machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(&src_id))
                .map_or_else(|| src_id.clone(), |m| m.name.clone());
            match self.execute_machine_library_command(MachineLibraryCommand::CloneMachine {
                source_id: src_id,
                new_id: None,
                new_name: None,
            }) {
                Ok(MachineLibraryOutcome::MachineCloned { machine, .. }) => {
                    let cloned = *machine;
                    let msg = format!(
                        "Cloned '{}' -> editable custom machine '{}' ({}).",
                        src_name, cloned.name, cloned.id
                    );
                    self.push_log(format!("[MACHINES] {msg}"));
                    if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                        tl.editor.status_banner = Some(msg);
                    }
                    if let Some(cam_id) = target_cam_tab_id
                        && let Some(cam_tab) = self.tab_manager.tab_by_id_mut(cam_id)
                    {
                        let _ = cam_tab.execute_command_with_context(
                            ProjectCommand::update_project_properties()
                                .with_machine_id(cloned.id.clone())
                                .with_machine_definition(cloned)
                                .with_undo_label("Change Target Machine")
                                .build(),
                            Some(&self.global_tools),
                        );
                    }
                    self.sync_active_machine_tools();
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                        tl.editor.status_banner = Some(format!("Clone error: {err}"));
                    }
                }
            }
        }

        if panel_actions.save_active_machine_tools {
            let cur_id = self.active_machine_id_string();
            let tools = self.global_tools.tools.clone();
            if let Err(err) =
                self.execute_machine_library_command(MachineLibraryCommand::UpdatePreferredTools {
                    machine_id: cur_id,
                    tools,
                })
                && let Some(tl) = self.tab_manager.active_tool_library_tab_mut()
            {
                tl.editor.status_banner = Some(format!("Save machine tools failed: {err}"));
            }
        }

        if panel_actions.open_machine_manager {
            let cur_id = self.active_machine_id_string();
            let _ = self.open_machine_editor_tab(Some(&cur_id));
        }
    }

    pub(crate) fn run_open_fusion_file_dialog(
        &mut self,
        default_dir: Option<PathBuf>,
    ) -> Option<PathBuf> {
        self.modals.last_file_dialog_record = Some(crate::app::FileDialogRecord {
            is_save: false,
            default_dir: default_dir.clone(),
            default_file_name: None,
        });
        if let Some(queued) = self.modals.headless_dialog_responses.pop_front() {
            return queued;
        }
        let mut dlg =
            rfd::FileDialog::new().add_filter("Fusion 360 Tool Library", &["json", "tools"]);
        if let Some(dir) = default_dir.filter(|d| d.is_dir()) {
            dlg = dlg.set_directory(dir);
        }
        dlg.pick_file()
    }
}
