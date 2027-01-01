//! Unified 4-kind [`WorkspaceTab`] document kinds (`CamProject`, `GCodeBackplot`,
//! `MachineDefinition`, `PostProfile`), per-tab Machine/Post editor states with copy-on-write
//! built-in auto-forking, per-tab Undo/Redo stacks, portable `.machine.toml`/`.post.toml` file
//! opening & saving, and `CentralPanel` rendering dispatch (`p64-m2`).

use std::{
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
};

use chip_machines::{
    MachineDefinition, MachineLibraryCommand, MachineLibraryOutcome, MachineLibrarySession,
    allocate_unique_custom_machine_id, user_machines_dir,
};
use chip_post::{
    PostProfile, PostProfileCommand, PostProfileOutcome, PostProfileSession, PostProfileSource,
    allocate_unique_custom_post_id, user_post_profiles_dir,
};
use chip_project::{
    ProjectCommand, detect_machine_post_preamble_divergence, resolve_post_profile_ref_in,
};
use chip_tools::{MACHINE_FILE_SUFFIX, POST_FILE_SUFFIX, PostProfileRef};

use crate::{
    app::{
        ChipCutterApp,
        tabs::{TabContent, TabId, TabManager, WorkspaceTab},
    },
    panels::{
        machine_manager::{
            MachineEditorPanelCtx, MachineEditorTab as MachineSubTab,
            apply_to_setups_modal::{
                AffectedProjectSetups, ForkedMachineApplyResolution, PendingForkedMachineApply,
                show_forked_machine_apply_modal_ui,
            },
            preamble_and_post::{
                PostSwitchDivergenceResolution, join_gcode_lines,
                show_post_switch_divergence_modal_ui,
            },
            show_machine_editor_tab_ui,
        },
        post_profile_inspector::{PostEditorPanelCtx, PostProfileTab, show_post_editor_tab_ui},
    },
    theme::ThemeTokens,
    widgets::InlineCloneState,
};

/// Metadata recorded whenever a profile Save As / Load File dialog is invoked (enabling headless
/// verification of default directory and filename without blocking on OS portals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogRecord {
    pub is_save: bool,
    pub default_dir: Option<PathBuf>,
    pub default_file_name: Option<String>,
}

/// Discriminant for the 5 first-class desktop workspace document tab kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabKind {
    CamProject,
    GCodeBackplot,
    MachineDefinition,
    PostProfile,
    ToolLibrary,
}

impl TabKind {
    /// Distinct ASCII document kind badge rendered on workspace tab pills (zero exotic glyphs).
    #[must_use]
    pub const fn badge_label(self) -> Option<&'static str> {
        match self {
            Self::CamProject => None,
            Self::GCodeBackplot => Some("[NC]"),
            Self::MachineDefinition => Some("[M]"),
            Self::PostProfile => Some("[P]"),
            Self::ToolLibrary => Some("[T]"),
        }
    }

    /// Human-readable document noun used in save/close prompts and logs.
    #[must_use]
    pub const fn document_noun(self) -> &'static str {
        match self {
            Self::CamProject => "project",
            Self::GCodeBackplot => "G-code backplot",
            Self::MachineDefinition => "machine definition",
            Self::PostProfile => "post-processor profile",
            Self::ToolLibrary => "tool library",
        }
    }
}

/// Explicit source mode selector for linking a post-processor (`PresetId` vs. external `.post.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostRefSourceMode {
    LibraryPreset,
    ExternalFile,
}

/// Pending confirmation dialog state when switching a machine's default post-processor while
/// custom preamble/postamble G-code diverges from the previous post-processor defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPostSwitchDivergence {
    pub tab_id: TabId,
    pub is_4axis: bool,
    pub new_post_ref: PostProfileRef,
    pub current_post_id: String,
    pub new_post_id: String,
    pub divergence: chip_machines::PostSwitchGCodeDivergence,
}

/// Returns `true` when `path` ends with `.machine.toml` (case-insensitive).
#[must_use]
pub fn is_machine_file_path(path: &Path) -> bool {
    path.to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(MACHINE_FILE_SUFFIX)
}

/// Returns `true` when `path` ends with `.post.toml` (case-insensitive).
#[must_use]
pub fn is_post_file_path(path: &Path) -> bool {
    path.to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(POST_FILE_SUFFIX)
}

fn fallback_grbl_profile() -> PostProfile {
    let mut profiles = chip_post::builtin_post_profiles();
    if let Some(pos) = profiles.iter().position(|p| p.id == "grbl") {
        profiles.swap_remove(pos)
    } else {
        profiles.swap_remove(0)
    }
}

/// First-class single-document **Machine Definition** document tab (`[M]`) editing a single
/// [`MachineDefinition`] with copy-on-write built-in auto-forking and per-tab Undo/Redo history.
pub struct MachineEditorTab {
    pub machine: MachineDefinition,
    pub clean_snapshot: MachineDefinition,
    pub is_builtin_readonly_view: bool,
    pub forked_from_builtin_id: Option<String>,
    pub file_path: Option<PathBuf>,
    pub canonical_source_path: Option<PathBuf>,
    pub dirty: bool,
    pub undo_stack: Vec<(String, MachineDefinition)>,
    pub redo_stack: Vec<(String, MachineDefinition)>,
    pub active_sub_tab: MachineSubTab,
    pub clone_state: InlineCloneState,
    pub copy_source_machine_idx: usize,
    pub new_shank_draft_mm: f64,
    pub status_banner: Option<(bool, String)>,
    pub preamble_draft: String,
    pub postamble_draft: String,
    pub gcode_draft_synced_sig: u64,
    pub external_post_path_draft: String,
    pub external_post_4axis_path_draft: String,
    pub post_source_mode: PostRefSourceMode,
    pub post_4axis_source_mode: PostRefSourceMode,
    pub custom_save_dir: Option<PathBuf>,
}

impl MachineEditorTab {
    #[must_use]
    pub fn from_machine(
        machine: MachineDefinition,
        file_path: Option<PathBuf>,
        canonical_source_path: Option<PathBuf>,
    ) -> Self {
        let is_builtin = machine.is_builtin;
        let post_source_mode = if machine.default_post_profile_file.is_some() {
            PostRefSourceMode::ExternalFile
        } else {
            PostRefSourceMode::LibraryPreset
        };
        let external_post_path_draft = machine
            .default_post_profile_file
            .clone()
            .unwrap_or_default();
        let (post_4axis_source_mode, external_post_4axis_path_draft) = match &machine.rotary {
            Some(rot) if rot.default_post_profile_4axis_file.is_some() => (
                PostRefSourceMode::ExternalFile,
                rot.default_post_profile_4axis_file
                    .clone()
                    .unwrap_or_default(),
            ),
            _ => (PostRefSourceMode::LibraryPreset, String::new()),
        };
        let clean_snapshot = machine.clone();
        Self {
            machine,
            clean_snapshot,
            is_builtin_readonly_view: is_builtin,
            forked_from_builtin_id: None,
            file_path,
            canonical_source_path,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            active_sub_tab: MachineSubTab::SpecsKinematics,
            clone_state: InlineCloneState::default(),
            copy_source_machine_idx: 0,
            new_shank_draft_mm: 6.0,
            status_banner: None,
            preamble_draft: String::new(),
            postamble_draft: String::new(),
            gcode_draft_synced_sig: 0,
            external_post_path_draft,
            external_post_4axis_path_draft,
            post_source_mode,
            post_4axis_source_mode,
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn display_title(&self) -> String {
        if self.machine.name.trim().is_empty() {
            self.machine.id.clone()
        } else {
            self.machine.name.clone()
        }
    }

    #[must_use]
    pub fn tooltip_text(&self) -> String {
        if let Some(p) = &self.file_path {
            format!("Machine Definition — {}", p.display())
        } else if self.is_builtin_readonly_view {
            format!(
                "Built-in Machine Preset (read-only) — {} ({})",
                self.machine.name, self.machine.id
            )
        } else {
            format!(
                "Machine Definition — {} ({})",
                self.machine.name, self.machine.id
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
    pub fn matches_library_id(&self, id: &str) -> bool {
        self.file_path.is_none() && self.machine.id.eq_ignore_ascii_case(id)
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

    /// Commits a user edit to `self.machine`, automatically copy-on-write forking a read-only
    /// built-in preset into a dirty custom copy on the first edit without mutating any built-in.
    pub fn commit_edit(
        &mut self,
        label: impl Into<String>,
        before: MachineDefinition,
        existing_ids: &[String],
    ) {
        let label_str = label.into();
        let was_builtin = self.is_builtin_readonly_view || before.is_builtin;
        let baseline_before = if was_builtin {
            let orig_id = before.id.clone();
            let orig_name = before.name.clone();
            let new_id = allocate_unique_custom_machine_id(&orig_id, existing_ids);
            let name_edited = self.machine.name != orig_name;
            self.machine.id = new_id.clone();
            self.machine.is_builtin = false;
            if !name_edited {
                self.machine.name = format!("{orig_name} (Custom)");
            }
            self.is_builtin_readonly_view = false;
            self.forked_from_builtin_id = Some(orig_id);
            self.file_path = None;
            self.canonical_source_path = None;
            let mut b = before;
            b.id = new_id;
            b.is_builtin = false;
            if !name_edited {
                b.name = self.machine.name.clone();
            }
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
        let current = std::mem::replace(&mut self.machine, prev);
        self.redo_stack.push((label.clone(), current));
        self.sync_post_mode_from_machine();
        self.gcode_draft_synced_sig = 0;
        self.dirty = (self.forked_from_builtin_id.is_some() && self.file_path.is_none())
            || self.machine != self.clean_snapshot;
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let (label, next) = self.redo_stack.pop()?;
        let current = std::mem::replace(&mut self.machine, next);
        self.undo_stack.push((label.clone(), current));
        self.sync_post_mode_from_machine();
        self.gcode_draft_synced_sig = 0;
        self.dirty = (self.forked_from_builtin_id.is_some() && self.file_path.is_none())
            || self.machine != self.clean_snapshot;
        Some(label)
    }

    pub fn sync_post_mode_from_machine(&mut self) {
        if let Some(ref rel) = self.machine.default_post_profile_file {
            self.post_source_mode = PostRefSourceMode::ExternalFile;
            self.external_post_path_draft = rel.clone();
        } else {
            self.post_source_mode = PostRefSourceMode::LibraryPreset;
        }
        if let Some(rot) = &self.machine.rotary {
            if let Some(ref rel) = rot.default_post_profile_4axis_file {
                self.post_4axis_source_mode = PostRefSourceMode::ExternalFile;
                self.external_post_4axis_path_draft = rel.clone();
            } else {
                self.post_4axis_source_mode = PostRefSourceMode::LibraryPreset;
            }
        }
    }

    pub fn sync_gcode_drafts_if_needed(
        &mut self,
        base_post_header: &[String],
        base_post_footer: &[String],
    ) {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.machine.id.hash(&mut h);
        self.machine.default_post_profile.hash(&mut h);
        self.machine.default_post_profile_file.hash(&mut h);
        self.machine.program_header_override.hash(&mut h);
        self.machine.program_footer_override.hash(&mut h);
        base_post_header.hash(&mut h);
        base_post_footer.hash(&mut h);
        let sig = h.finish().max(1);
        if self.gcode_draft_synced_sig != sig {
            let eff_hdr = self
                .machine
                .program_header_override
                .as_deref()
                .unwrap_or(base_post_header);
            let eff_ftr = self
                .machine
                .program_footer_override
                .as_deref()
                .unwrap_or(base_post_footer);
            self.preamble_draft = join_gcode_lines(eff_hdr);
            self.postamble_draft = join_gcode_lines(eff_ftr);
            self.gcode_draft_synced_sig = sig;
        }
    }
}

/// First-class single-document **Post-Processor Profile** document tab (`[P]`) editing a single
/// [`PostProfile`] with copy-on-write built-in auto-forking and per-tab Undo/Redo history.
pub struct PostEditorTab {
    pub profile: PostProfile,
    pub clean_snapshot: PostProfile,
    pub is_builtin_readonly_view: bool,
    pub forked_from_builtin_id: Option<String>,
    pub file_path: Option<PathBuf>,
    pub canonical_source_path: Option<PathBuf>,
    pub dirty: bool,
    pub undo_stack: Vec<(String, PostProfile)>,
    pub redo_stack: Vec<(String, PostProfile)>,
    pub active_sub_tab: PostProfileTab,
    pub clone_state: InlineCloneState,
    pub status_banner: Option<(bool, String)>,
    pub custom_save_dir: Option<PathBuf>,
}

impl PostEditorTab {
    #[must_use]
    pub fn from_profile(
        profile: PostProfile,
        file_path: Option<PathBuf>,
        canonical_source_path: Option<PathBuf>,
    ) -> Self {
        let is_builtin = profile.is_builtin;
        let clean_snapshot = profile.clone();
        Self {
            profile,
            clean_snapshot,
            is_builtin_readonly_view: is_builtin,
            forked_from_builtin_id: None,
            file_path,
            canonical_source_path,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            active_sub_tab: PostProfileTab::GeneralFormat,
            clone_state: InlineCloneState::default(),
            status_banner: None,
            custom_save_dir: None,
        }
    }

    #[must_use]
    pub fn display_title(&self) -> String {
        if self.profile.name.trim().is_empty() {
            self.profile.id.clone()
        } else {
            self.profile.name.clone()
        }
    }

    #[must_use]
    pub fn tooltip_text(&self) -> String {
        if let Some(p) = &self.file_path {
            format!("Post-Processor Profile — {}", p.display())
        } else if self.is_builtin_readonly_view {
            format!(
                "Built-in Post-Processor Preset (read-only) — {} ({})",
                self.profile.name, self.profile.id
            )
        } else {
            format!(
                "Post-Processor Profile — {} ({})",
                self.profile.name, self.profile.id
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
    pub fn matches_library_id(&self, id: &str) -> bool {
        self.file_path.is_none() && self.profile.id.eq_ignore_ascii_case(id)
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

    /// Commits a user edit to `self.profile`, automatically copy-on-write forking a read-only
    /// built-in preset into a dirty custom copy on the first edit without mutating any built-in.
    pub fn commit_edit(
        &mut self,
        label: impl Into<String>,
        before: PostProfile,
        existing_ids: &[String],
    ) {
        let label_str = label.into();
        let was_builtin = self.is_builtin_readonly_view || before.is_builtin;
        let baseline_before = if was_builtin {
            let orig_id = before.id.clone();
            let orig_name = before.name.clone();
            let new_id = allocate_unique_custom_post_id(&orig_id, existing_ids);
            let name_edited = self.profile.name != orig_name;
            self.profile.id = new_id.clone();
            self.profile.is_builtin = false;
            self.profile.source = PostProfileSource::UserConfig;
            if !name_edited {
                self.profile.name = format!("{orig_name} (Custom)");
            }
            self.is_builtin_readonly_view = false;
            self.forked_from_builtin_id = Some(orig_id);
            self.file_path = None;
            self.canonical_source_path = None;
            let mut b = before;
            b.id = new_id;
            b.is_builtin = false;
            b.source = PostProfileSource::UserConfig;
            if !name_edited {
                b.name = self.profile.name.clone();
            }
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
        let current = std::mem::replace(&mut self.profile, prev);
        self.redo_stack.push((label.clone(), current));
        self.dirty = (self.forked_from_builtin_id.is_some() && self.file_path.is_none())
            || self.profile != self.clean_snapshot;
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        let (label, next) = self.redo_stack.pop()?;
        let current = std::mem::replace(&mut self.profile, next);
        self.undo_stack.push((label.clone(), current));
        self.dirty = (self.forked_from_builtin_id.is_some() && self.file_path.is_none())
            || self.profile != self.clean_snapshot;
        Some(label)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// ChipCutterApp Tab Openers, Savers, & CentralPanel Dispatch for Machine/Post Tabs
// ─────────────────────────────────────────────────────────────────────────────

impl ChipCutterApp {
    /// Opens (or focuses an already-open) Machine Definition document tab (`[M]`) for `machine_id`
    /// (defaulting to the active project or preference machine when `None`).
    pub fn open_machine_editor_tab(&mut self, machine_id: Option<&str>) -> TabId {
        let target_id = machine_id
            .map(str::to_string)
            .unwrap_or_else(|| self.active_machine_id_string());
        if let Some(existing_id) = self.tab_manager.find_machine_tab_by_id(&target_id) {
            let _ = self.switch_to_tab(existing_id);
            return existing_id;
        }
        let machine = self
            .machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&target_id))
            .or_else(|| self.machines.first())
            .cloned()
            .unwrap_or_else(chip_machines::builtin_generic_machine);
        let id = self.tab_manager.alloc_tab_id();
        let tab = WorkspaceTab {
            id,
            content: TabContent::MachineDefinition(Box::new(MachineEditorTab::from_machine(
                machine, None, None,
            ))),
        };
        let activated = self.tab_manager.push_workspace_tab_and_activate(tab);
        self.invalidate_viewport_for_tab_change();
        self.egui_ctx.request_repaint();
        activated
    }

    /// Creates a brand-new unsaved custom Machine Definition document tab cloned from the generic
    /// machine template (`is_builtin = false`, `dirty = true`).
    pub fn open_new_machine_editor_tab(&mut self) -> TabId {
        let existing: Vec<String> = self.machines.iter().map(|m| m.id.clone()).collect();
        let new_id = allocate_unique_custom_machine_id("custom_machine", &existing);
        let mut machine = chip_machines::builtin_generic_machine();
        machine.id = new_id;
        machine.name = "New Custom Machine".to_string();
        machine.is_builtin = false;
        let mut editor = MachineEditorTab::from_machine(machine, None, None);
        editor.dirty = true;
        let id = self.tab_manager.alloc_tab_id();
        let tab = WorkspaceTab {
            id,
            content: TabContent::MachineDefinition(Box::new(editor)),
        };
        let activated = self.tab_manager.push_workspace_tab_and_activate(tab);
        self.invalidate_viewport_for_tab_change();
        self.egui_ctx.request_repaint();
        activated
    }

    /// Loads a portable `.machine.toml` file from disk into a clean Machine Definition document tab
    /// (or focuses its existing tab when the same canonical path is already open).
    pub fn open_machine_file_tab(&mut self, path: &Path) -> Result<TabId, String> {
        if let Some(existing_id) = self.tab_manager.find_by_canonical_path(path) {
            let _ = self.switch_to_tab(existing_id);
            return Ok(existing_id);
        }
        let mut machine = MachineDefinition::load_from_path(path).map_err(|e| format!("{e}"))?;
        machine.is_builtin = false;
        let canonical = TabManager::canonicalize_path(path);
        let editor =
            MachineEditorTab::from_machine(machine, Some(path.to_path_buf()), Some(canonical));
        let id = self.tab_manager.alloc_tab_id();
        let tab = WorkspaceTab {
            id,
            content: TabContent::MachineDefinition(Box::new(editor)),
        };
        let activated = self.tab_manager.push_workspace_tab_and_activate(tab);
        self.record_recent_file(path);
        self.invalidate_viewport_for_tab_change();
        self.egui_ctx.request_repaint();
        Ok(activated)
    }

    /// Opens (or focuses an already-open) Post-Processor Profile document tab (`[P]`) for `post_id`
    /// (defaulting to the active Setup's post profile or `"grbl"` when `None`).
    pub fn open_post_editor_tab(&mut self, post_id: Option<&str>) -> TabId {
        let target_id = post_id.map(str::to_string).unwrap_or_else(|| {
            self.tab_manager
                .active_tab()
                .and_then(|t| t.project().setups.get(t.selection.active_setup_idx))
                .map(|s| s.post_profile.clone())
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| "grbl".to_string())
        });
        if let Some(existing_id) = self.tab_manager.find_post_tab_by_id(&target_id) {
            let _ = self.switch_to_tab(existing_id);
            return existing_id;
        }
        let profiles = self.available_post_profiles_snapshot();
        let profile = profiles
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(&target_id))
            .or_else(|| profiles.first())
            .cloned()
            .unwrap_or_else(fallback_grbl_profile);
        let id = self.tab_manager.alloc_tab_id();
        let tab = WorkspaceTab {
            id,
            content: TabContent::PostProfile(Box::new(PostEditorTab::from_profile(
                profile, None, None,
            ))),
        };
        let activated = self.tab_manager.push_workspace_tab_and_activate(tab);
        self.invalidate_viewport_for_tab_change();
        self.egui_ctx.request_repaint();
        activated
    }

    /// Creates a brand-new unsaved custom Post-Processor Profile document tab (`is_builtin = false`,
    /// `dirty = true`).
    pub fn open_new_post_editor_tab(&mut self) -> TabId {
        let existing: Vec<String> = self
            .available_post_profiles_snapshot()
            .into_iter()
            .map(|p| p.id)
            .collect();
        let new_id = allocate_unique_custom_post_id("custom_post", &existing);
        let mut profile = fallback_grbl_profile();
        profile.id = new_id;
        profile.name = "New Custom Post-Processor".to_string();
        profile.is_builtin = false;
        profile.source = PostProfileSource::UserConfig;
        let mut editor = PostEditorTab::from_profile(profile, None, None);
        editor.dirty = true;
        let id = self.tab_manager.alloc_tab_id();
        let tab = WorkspaceTab {
            id,
            content: TabContent::PostProfile(Box::new(editor)),
        };
        let activated = self.tab_manager.push_workspace_tab_and_activate(tab);
        self.invalidate_viewport_for_tab_change();
        self.egui_ctx.request_repaint();
        activated
    }

    /// Loads a portable `.post.toml` file from disk into a clean Post-Processor document tab
    /// (or focuses its existing tab when the same canonical path is already open).
    pub fn open_post_file_tab(&mut self, path: &Path) -> Result<TabId, String> {
        if let Some(existing_id) = self.tab_manager.find_by_canonical_path(path) {
            let _ = self.switch_to_tab(existing_id);
            return Ok(existing_id);
        }
        let mut profile = PostProfile::load_from_path(path).map_err(|e| format!("{e}"))?;
        profile.is_builtin = false;
        profile.source = PostProfileSource::ExplicitFile;
        let canonical = TabManager::canonicalize_path(path);
        let editor =
            PostEditorTab::from_profile(profile, Some(path.to_path_buf()), Some(canonical));
        let id = self.tab_manager.alloc_tab_id();
        let tab = WorkspaceTab {
            id,
            content: TabContent::PostProfile(Box::new(editor)),
        };
        let activated = self.tab_manager.push_workspace_tab_and_activate(tab);
        self.record_recent_file(path);
        self.invalidate_viewport_for_tab_change();
        self.egui_ctx.request_repaint();
        Ok(activated)
    }

    /// Returns all currently discovered post profiles (from `post_profile_session` merged with any
    /// active project tab's directory profiles).
    #[must_use]
    pub(crate) fn available_post_profiles_snapshot(&self) -> Vec<PostProfile> {
        let mut profiles = self.post_profile_session.profiles().to_vec();
        if let Some(tab) = self.tab_manager.iter_project_tabs().next() {
            for p in tab.gcode_panel.available_profiles() {
                if !profiles.iter().any(|x| x.id.eq_ignore_ascii_case(&p.id)) {
                    profiles.push(p.clone());
                }
            }
        }
        if profiles.is_empty() {
            profiles = chip_post::load_available_post_profiles(None);
        }
        profiles
    }

    /// Refreshes open CAM project catalogs (`machines`, `post_profile_session`, tool catalogs, and
    /// G-code previews) after any Machine Definition or Post-Processor save/clone/delete.
    pub(crate) fn refresh_open_cam_project_catalogs(&mut self) {
        self.sync_active_machine_tools();
        let profiles_snap = self.post_profile_session.profiles().to_vec();
        for proj_tab in self.tab_manager.iter_project_tabs_mut() {
            let proj_dir = proj_tab.active_project_dir().map(Path::to_path_buf);
            proj_tab.gcode_panel.refresh_profiles(proj_dir.as_deref());
            // Ensure any in-memory/isolated custom profiles saved to `post_profile_session` remain
            // visible in the project tab's profile catalog as well.
            let dst = proj_tab.gcode_panel.available_profiles_mut();
            for p in &profiles_snap {
                if let Some(slot) = dst.iter_mut().find(|d| d.id.eq_ignore_ascii_case(&p.id)) {
                    if !slot.is_builtin {
                        *slot = p.clone();
                    }
                } else {
                    dst.push(p.clone());
                }
            }
            proj_tab.gcode_panel.invalidate_preview();
        }
    }

    /// Saves the active Machine Definition tab to `target_path` (if `Some`), its existing
    /// `file_path` (if set), or OS user configuration space (`SaveUserMachine`).
    pub fn save_active_machine_tab(
        &mut self,
        target_path: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let Some(tab) = self.tab_manager.active_machine_tab() else {
            return Err("No active Machine Definition document tab.".to_string());
        };
        let machine = tab.machine.clone();
        let forked_from_builtin_id = tab.forked_from_builtin_id.clone();
        let explicit_path = target_path
            .map(Path::to_path_buf)
            .or_else(|| tab.file_path.clone());
        let custom_save_dir = tab.custom_save_dir.clone();

        let (saved_machine, saved_path) = if let Some(dest) = explicit_path {
            let mut session = self.machine_session_for(custom_save_dir.as_deref());
            let out = session
                .execute(MachineLibraryCommand::SaveMachineToFile {
                    machine: Box::new(machine),
                    target_path: dest,
                })
                .map_err(|e| e.to_string())?;
            let MachineLibraryOutcome::MachineSavedToFile {
                machine: saved,
                target_path: saved_path,
            } = out
            else {
                return Err("Unexpected command outcome.".to_string());
            };
            let canonical = TabManager::canonicalize_path(&saved_path);
            if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                mt.machine = (*saved).clone();
                mt.clean_snapshot = (*saved).clone();
                mt.file_path = Some(saved_path.clone());
                mt.canonical_source_path = Some(canonical);
                mt.is_builtin_readonly_view = false;
                mt.forked_from_builtin_id = None;
                mt.dirty = false;
                mt.status_banner = Some((
                    false,
                    format!("Saved '{}' to {}.", saved.name, saved_path.display()),
                ));
            }
            self.record_recent_file(&saved_path);
            self.refresh_open_cam_project_catalogs();
            ((*saved).clone(), saved_path)
        } else {
            let mut session = self.machine_session_for(custom_save_dir.as_deref());
            let out = session
                .execute(MachineLibraryCommand::SaveUserMachine {
                    machine: Box::new(machine),
                })
                .map_err(|e| e.to_string())?;
            let MachineLibraryOutcome::MachineSaved {
                machine: saved,
                persisted_path,
                ..
            } = out
            else {
                return Err("Unexpected command outcome.".to_string());
            };
            self.machines = session.machines().to_vec();
            self.machine_library_session = session;
            let result_path = persisted_path.clone().unwrap_or_else(|| {
                custom_save_dir
                    .or_else(user_machines_dir)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(format!("{}{MACHINE_FILE_SUFFIX}", saved.id))
            });
            if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                mt.machine = (*saved).clone();
                mt.clean_snapshot = (*saved).clone();
                mt.file_path = Some(result_path.clone());
                mt.canonical_source_path = Some(TabManager::canonicalize_path(&result_path));
                mt.is_builtin_readonly_view = false;
                mt.forked_from_builtin_id = None;
                mt.dirty = false;
                mt.status_banner = Some((
                    false,
                    format!("Saved '{}' to {}.", saved.name, result_path.display()),
                ));
            }
            self.refresh_open_cam_project_catalogs();
            ((*saved).clone(), result_path)
        };

        if let Some(orig_builtin_id) = forked_from_builtin_id {
            self.maybe_prompt_apply_forked_machine_to_setups(
                &orig_builtin_id,
                saved_machine,
                saved_path.clone(),
            );
        }
        Ok(saved_path)
    }

    /// Saves the active Post-Processor tab to `target_path` (if `Some`), its existing `file_path`
    /// (if set), or OS user configuration space (`SaveUserPostProfile`).
    pub fn save_active_post_tab(&mut self, target_path: Option<&Path>) -> Result<PathBuf, String> {
        let Some(tab) = self.tab_manager.active_post_tab() else {
            return Err("No active Post-Processor document tab.".to_string());
        };
        let profile = tab.profile.clone();
        let explicit_path = target_path
            .map(Path::to_path_buf)
            .or_else(|| tab.file_path.clone());
        let custom_save_dir = tab.custom_save_dir.clone();

        if let Some(dest) = explicit_path {
            let mut session = self.post_session_for(custom_save_dir.as_deref());
            let out = session
                .execute(PostProfileCommand::SavePostProfileToFile {
                    profile: Box::new(profile),
                    target_path: dest,
                })
                .map_err(|e| e.to_string())?;
            let PostProfileOutcome::ProfileSavedToFile {
                profile: saved,
                target_path: saved_path,
            } = out
            else {
                return Err("Unexpected command outcome.".to_string());
            };
            let canonical = TabManager::canonicalize_path(&saved_path);
            if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                pt.profile = (*saved).clone();
                pt.clean_snapshot = (*saved).clone();
                pt.file_path = Some(saved_path.clone());
                pt.canonical_source_path = Some(canonical);
                pt.is_builtin_readonly_view = false;
                pt.forked_from_builtin_id = None;
                pt.dirty = false;
                pt.status_banner = Some((
                    false,
                    format!("Saved '{}' to {}.", saved.name, saved_path.display()),
                ));
            }
            self.record_recent_file(&saved_path);
            self.refresh_open_cam_project_catalogs();
            Ok(saved_path)
        } else {
            let mut session = self.post_session_for(custom_save_dir.as_deref());
            let out = session
                .execute(PostProfileCommand::SaveUserPostProfile {
                    profile: Box::new(profile),
                })
                .map_err(|e| e.to_string())?;
            let PostProfileOutcome::ProfileSaved {
                profile: saved,
                persisted_path,
                ..
            } = out
            else {
                return Err("Unexpected command outcome.".to_string());
            };
            self.post_profile_session = session;
            let result_path = persisted_path.clone().unwrap_or_else(|| {
                custom_save_dir
                    .or_else(user_post_profiles_dir)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(format!("{}{POST_FILE_SUFFIX}", saved.id))
            });
            if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                pt.profile = (*saved).clone();
                pt.clean_snapshot = (*saved).clone();
                pt.is_builtin_readonly_view = false;
                pt.forked_from_builtin_id = None;
                pt.dirty = false;
                pt.status_banner =
                    Some((false, format!("Saved '{}' to user library.", saved.name)));
            }
            self.refresh_open_cam_project_catalogs();
            Ok(result_path)
        }
    }

    /// Returns the default starting directory for `Save As...` / `Load ... File` dialogs on
    /// Machine or Post tabs: the active/most-recent open CAM project directory when saved on disk,
    /// falling back to the OS user configuration folder (`~/.config/chipcutter/{machines,posts}/`).
    #[must_use]
    pub(crate) fn default_profile_dialog_dir(&self, is_machine: bool) -> Option<PathBuf> {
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
        if is_machine {
            self.tab_manager
                .active_machine_tab()
                .and_then(|t| t.custom_save_dir.clone())
                .or_else(user_machines_dir)
        } else {
            self.tab_manager
                .active_post_tab()
                .and_then(|t| t.custom_save_dir.clone())
                .or_else(user_post_profiles_dir)
        }
    }

    pub(crate) fn run_save_profile_file_dialog(
        &mut self,
        default_dir: Option<PathBuf>,
        suggested_name: &str,
        filter_label: &str,
    ) -> Option<PathBuf> {
        self.modals.last_file_dialog_record = Some(FileDialogRecord {
            is_save: true,
            default_dir: default_dir.clone(),
            default_file_name: Some(suggested_name.to_string()),
        });
        if let Some(queued) = self.modals.headless_dialog_responses.pop_front() {
            return queued;
        }
        let mut dlg = rfd::FileDialog::new()
            .set_file_name(suggested_name)
            .add_filter(filter_label, &["toml"]);
        if let Some(dir) = default_dir.filter(|d| d.is_dir()) {
            dlg = dlg.set_directory(dir);
        }
        dlg.save_file()
    }

    pub(crate) fn run_open_profile_file_dialog(
        &mut self,
        default_dir: Option<PathBuf>,
        filter_label: &str,
    ) -> Option<PathBuf> {
        self.modals.last_file_dialog_record = Some(FileDialogRecord {
            is_save: false,
            default_dir: default_dir.clone(),
            default_file_name: None,
        });
        if let Some(queued) = self.modals.headless_dialog_responses.pop_front() {
            return queued;
        }
        let mut dlg = rfd::FileDialog::new().add_filter(filter_label, &["toml"]);
        if let Some(dir) = default_dir.filter(|d| d.is_dir()) {
            dlg = dlg.set_directory(dir);
        }
        dlg.pick_file()
    }

    /// Prompts for a `.machine.toml` file and opens it in a single-document `[M]` tab.
    pub(crate) fn open_machine_file_dialog(&mut self) {
        let dir = self.default_profile_dialog_dir(true);
        if let Some(path) = self.run_open_profile_file_dialog(dir, "ChipCutter Machine")
            && let Err(err) = self.open_machine_file_tab(&path)
        {
            self.push_log(format!(
                "[MACHINES] Failed to open '{}': {err}",
                path.display()
            ));
        }
    }

    /// Prompts for a `.post.toml` file and opens it in a single-document `[P]` tab.
    pub(crate) fn open_post_file_dialog(&mut self) {
        let dir = self.default_profile_dialog_dir(false);
        if let Some(path) = self.run_open_profile_file_dialog(dir, "ChipCutter Post Profile")
            && let Err(err) = self.open_post_file_tab(&path)
        {
            self.push_log(format!("[POST] Failed to open '{}': {err}", path.display()));
        }
    }

    /// Prompts for a `.machine.toml` file and links it to the CAM project tab `tab_id` via
    /// [`ProjectCommand::UpdateProjectProperties`].
    pub(crate) fn link_machine_file_dialog_for_tab(&mut self, tab_id: TabId) {
        let proj_dir = self
            .tab_manager
            .tab_by_id(tab_id)
            .and_then(|t| t.active_project_dir().map(Path::to_path_buf));
        let default_dir = proj_dir.clone().or_else(user_machines_dir);
        let Some(picked) = self.run_open_profile_file_dialog(default_dir, "ChipCutter Machine")
        else {
            return;
        };
        let rel = proj_dir
            .as_deref()
            .and_then(|dir| picked.strip_prefix(dir).ok())
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| {
                picked
                    .file_name()
                    .map(|n| format!("machines/{}", n.to_string_lossy()))
                    .unwrap_or_else(|| picked.to_string_lossy().replace('\\', "/"))
            });
        let loaded_def = MachineDefinition::load_from_path(&picked).ok();
        if let Some(tab) = self.tab_manager.tab_by_id_mut(tab_id) {
            let mut builder = ProjectCommand::update_project_properties()
                .with_machine_file(rel.clone())
                .with_undo_label("Link External Machine File");
            if let Some(def) = loaded_def {
                builder = builder.with_machine_definition(def);
            }
            if let Err(err) =
                tab.execute_command_with_context(builder.build(), Some(&self.global_tools))
            {
                tab.logs
                    .push(format!("[MACHINES] Failed to link '{rel}': {err}"));
            } else {
                tab.logs
                    .push(format!("[MACHINES] Linked external machine file '{rel}'."));
            }
        }
        self.sync_active_machine_tools();
    }

    /// Unified `Save (Ctrl+S)` handler across all workspace tab kinds.
    ///
    /// When an active Machine Definition (`[M]`) or Post-Processor (`[P]`) tab has no file path
    /// on disk yet (`file_path.is_none()`), first-time `Save` automatically opens `Save As...`
    /// so the user chooses the exact filename and location.
    pub(crate) fn save_active_document_dialog(&mut self) -> bool {
        match self.tab_manager.active_tab_kind() {
            Some(TabKind::CamProject) => self.save_project_dialog(),
            Some(TabKind::MachineDefinition) => {
                let has_path = self
                    .tab_manager
                    .active_machine_tab()
                    .is_some_and(|t| t.file_path.is_some());
                if !has_path {
                    return self.save_active_document_as_dialog();
                }
                if let Err(err) = self.save_active_machine_tab(None) {
                    if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                        mt.status_banner = Some((true, format!("Save failed: {err}")));
                    }
                    return false;
                }
                true
            }
            Some(TabKind::PostProfile) => {
                let has_path = self
                    .tab_manager
                    .active_post_tab()
                    .is_some_and(|t| t.file_path.is_some());
                if !has_path {
                    return self.save_active_document_as_dialog();
                }
                if let Err(err) = self.save_active_post_tab(None) {
                    if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                        pt.status_banner = Some((true, format!("Save failed: {err}")));
                    }
                    return false;
                }
                true
            }
            Some(TabKind::ToolLibrary) => {
                let needs_save_as = self.tab_manager.active_tool_library_tab().is_some_and(|t| {
                    t.file_path.is_none()
                        && t.source
                            != crate::app::tool_library_tab::ToolLibrarySourceKind::GlobalUserTools
                });
                if needs_save_as {
                    return self.save_active_document_as_dialog();
                }
                if let Err(err) = self.save_active_tool_library_tab(None) {
                    if let Some(tl) = self.tab_manager.active_tool_library_tab_mut() {
                        tl.editor.status_banner = Some(format!("Save failed: {err}"));
                    }
                    return false;
                }
                true
            }
            Some(TabKind::GCodeBackplot) | None => false,
        }
    }

    /// Unified `Save As... (Ctrl+Shift+S)` handler across all workspace tab kinds.
    pub(crate) fn save_active_document_as_dialog(&mut self) -> bool {
        match self.tab_manager.active_tab_kind() {
            Some(TabKind::CamProject) => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("job.chip.toml")
                    .save_file()
                {
                    self.save_project_to_disk(&path);
                    return !self.is_project_dirty();
                }
                false
            }
            Some(TabKind::MachineDefinition) => {
                let suggested = self.tab_manager.active_machine_tab().map_or_else(
                    || "custom.machine.toml".to_string(),
                    |t| format!("{}{MACHINE_FILE_SUFFIX}", t.machine.id),
                );
                let default_dir = self.default_profile_dialog_dir(true);
                if let Some(dest) =
                    self.run_save_profile_file_dialog(default_dir, &suggested, "ChipCutter Machine")
                {
                    match self.save_active_machine_tab(Some(&dest)) {
                        Ok(_) => return true,
                        Err(err) => {
                            if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                                mt.status_banner = Some((true, format!("Save failed: {err}")));
                            }
                            return false;
                        }
                    }
                }
                false
            }
            Some(TabKind::PostProfile) => {
                let suggested = self.tab_manager.active_post_tab().map_or_else(
                    || "custom.post.toml".to_string(),
                    |t| format!("{}{POST_FILE_SUFFIX}", t.profile.id),
                );
                let default_dir = self.default_profile_dialog_dir(false);
                if let Some(dest) = self.run_save_profile_file_dialog(
                    default_dir,
                    &suggested,
                    "ChipCutter Post Profile",
                ) {
                    match self.save_active_post_tab(Some(&dest)) {
                        Ok(_) => return true,
                        Err(err) => {
                            if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                                pt.status_banner = Some((true, format!("Save failed: {err}")));
                            }
                            return false;
                        }
                    }
                }
                false
            }
            Some(TabKind::ToolLibrary) => self.save_active_tool_library_as_dialog(),
            Some(TabKind::GCodeBackplot) | None => false,
        }
    }

    /// Inspects open CAM project tabs for setups currently assigned to `original_builtin_id` and
    /// opens the bounded Apply-to-Setups confirmation modal when one or more setups match.
    fn maybe_prompt_apply_forked_machine_to_setups(
        &mut self,
        original_builtin_id: &str,
        saved_machine: MachineDefinition,
        saved_path: PathBuf,
    ) {
        let mut affected_projects = Vec::new();
        for tab in &self.tab_manager.tabs {
            if let TabContent::CamProject(proj_tab) = &tab.content {
                let doc = proj_tab.project();
                if doc.machine_file.is_none()
                    && doc
                        .effective_machine_id()
                        .eq_ignore_ascii_case(original_builtin_id)
                    && !doc.setups.is_empty()
                {
                    affected_projects.push(AffectedProjectSetups {
                        tab_id: tab.id,
                        project_name: doc.project_name.clone(),
                        setup_names: doc.setups.iter().map(|s| s.name.clone()).collect(),
                    });
                }
            }
        }
        if affected_projects.is_empty() {
            return;
        }
        let original_builtin_name = self
            .machines
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(original_builtin_id))
            .map_or_else(|| original_builtin_id.to_string(), |m| m.name.clone());
        self.modals.pending_forked_machine_apply = Some(PendingForkedMachineApply {
            original_builtin_id: original_builtin_id.to_string(),
            original_builtin_name,
            saved_machine,
            saved_path,
            affected_projects,
        });
    }

    /// Renders and resolves the bounded Apply-to-Setups confirmation modal when a forked built-in
    /// machine was saved while open CAM setups still reference the original built-in machine.
    pub(crate) fn show_forked_machine_apply_modal(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.modals.pending_forked_machine_apply.clone() else {
            return;
        };
        let Some(resolution) = show_forked_machine_apply_modal_ui(ctx, &pending) else {
            return;
        };
        self.modals.pending_forked_machine_apply = None;

        match resolution {
            ForkedMachineApplyResolution::ApplyToListedSetups => {
                // Ensure the saved custom machine definition is also known to the workspace roster.
                if let Some(slot) = self
                    .machines
                    .iter_mut()
                    .find(|m| m.id.eq_ignore_ascii_case(&pending.saved_machine.id))
                {
                    if !slot.is_builtin {
                        *slot = pending.saved_machine.clone();
                    }
                } else {
                    self.machines.push(pending.saved_machine.clone());
                }

                for affected in &pending.affected_projects {
                    let Some(proj_tab) = self.tab_manager.tab_by_id_mut(affected.tab_id) else {
                        continue;
                    };
                    let rel_file = proj_tab
                        .active_project_dir()
                        .and_then(|dir| pending.saved_path.strip_prefix(dir).ok())
                        .map(|r| r.to_string_lossy().replace('\\', "/"));
                    let mut builder = ProjectCommand::update_project_properties()
                        .with_machine_definition(pending.saved_machine.clone())
                        .with_undo_label("Apply Custom Machine to Setups");
                    if let Some(rel) = rel_file {
                        builder = builder.with_machine_file(rel);
                    } else {
                        builder = builder.with_machine_id(pending.saved_machine.id.clone());
                    }
                    if let Err(err) = proj_tab
                        .execute_command_with_context(builder.build(), Some(&self.global_tools))
                    {
                        proj_tab.logs.push(format!(
                            "[MACHINES] Failed to apply custom machine '{}': {err}",
                            pending.saved_machine.name
                        ));
                    } else {
                        proj_tab.workers.cached_frame_geo = None;
                        proj_tab.logs.push(format!(
                            "[MACHINES] Applied custom machine '{}' to {} setup(s).",
                            pending.saved_machine.name,
                            affected.setup_names.len()
                        ));
                    }
                }
                self.refresh_open_cam_project_catalogs();
            }
            ForkedMachineApplyResolution::KeepCurrentMachine => {
                // Leave all affected setups on their current built-in machine assignment.
            }
        }
    }

    fn machine_session_for(&self, custom_dir: Option<&Path>) -> MachineLibrarySession {
        match custom_dir.map(Path::to_path_buf).or_else(|| {
            if self.session.suppress_prefs_save || cfg!(test) {
                None
            } else {
                user_machines_dir()
            }
        }) {
            Some(dir) => MachineLibrarySession::with_user_dir(self.machines.clone(), dir),
            None => MachineLibrarySession::in_memory(self.machines.clone()),
        }
    }

    fn post_session_for(&self, custom_dir: Option<&Path>) -> PostProfileSession {
        let profiles = self.available_post_profiles_snapshot();
        match custom_dir.map(Path::to_path_buf).or_else(|| {
            if self.session.suppress_prefs_save || cfg!(test) {
                None
            } else {
                user_post_profiles_dir()
            }
        }) {
            Some(dir) => PostProfileSession::with_user_dir(profiles, dir),
            None => PostProfileSession::in_memory(profiles),
        }
    }

    fn resolve_post_profile_for_machine(
        &self,
        post_ref: &PostProfileRef,
        machine_file_dir: Option<&Path>,
        available_posts: &[PostProfile],
    ) -> PostProfile {
        let user_posts = if self.session.suppress_prefs_save || cfg!(test) {
            None
        } else {
            user_post_profiles_dir()
        };
        if let Ok((prof, _)) = resolve_post_profile_ref_in(
            post_ref,
            machine_file_dir,
            machine_file_dir,
            user_posts.as_deref(),
            true,
            false,
        ) {
            return prof;
        }
        match post_ref {
            PostProfileRef::PresetId(id) => available_posts
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(id))
                .cloned()
                .unwrap_or_else(fallback_grbl_profile),
            PostProfileRef::File(_) => fallback_grbl_profile(),
        }
    }

    /// Renders the active Machine Definition document tab directly inside `CentralPanel`.
    pub(crate) fn draw_machine_editor_central_panel(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &egui::Context,
    ) {
        let tok = ThemeTokens::for_theme(self.theme);
        let active_mid = self
            .tab_manager
            .iter_project_tabs()
            .last()
            .map(|t| t.project().effective_machine_id().to_string())
            .unwrap_or_else(|| self.session.prefs.default_machine_id.clone());
        let default_pref_mid = self.session.prefs.default_machine_id.clone();
        let available_posts = self.available_post_profiles_snapshot();
        let machines_snap = self.machines.clone();
        let existing_ids: Vec<String> = machines_snap.iter().map(|m| m.id.clone()).collect();
        let active_tab_id = self.tab_manager.active_tab_id();

        // Resolve effective base post profile for preamble/postamble inheritance preview
        let (base_post_id, base_post_header, base_post_footer) = {
            let Some(mt) = self.tab_manager.active_machine_tab() else {
                return;
            };
            let machine_dir = mt.file_path.as_deref().and_then(Path::parent);
            let post_ref = mt
                .machine
                .default_post_profile_ref()
                .unwrap_or_else(|_| PostProfileRef::PresetId("grbl".to_string()));
            let base_post =
                self.resolve_post_profile_for_machine(&post_ref, machine_dir, &available_posts);
            (
                base_post.id.clone(),
                base_post.program_header.clone(),
                base_post.program_footer.clone(),
            )
        };

        let mut panel_actions = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(tok.app_bg)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ui, |ui| {
                if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                    mt.sync_gcode_drafts_if_needed(&base_post_header, &base_post_footer);
                    let before = mt.machine.clone();
                    let act = show_machine_editor_tab_ui(
                        ui,
                        mt,
                        MachineEditorPanelCtx {
                            library_machines: &machines_snap,
                            available_posts: &available_posts,
                            active_project_machine_id: &active_mid,
                            default_pref_machine_id: &default_pref_mid,
                            base_post_id: &base_post_id,
                            base_post_header: &base_post_header,
                            base_post_footer: &base_post_footer,
                        },
                    );
                    if act.edited && mt.machine != before {
                        mt.commit_edit("Edit Machine Definition", before, &existing_ids);
                    }
                    panel_actions = Some(act);
                }
            });

        let Some(actions) = panel_actions else {
            return;
        };

        if let Some(err) = actions.validation_error
            && let Some(mt) = self.tab_manager.active_machine_tab_mut()
        {
            mt.status_banner = Some((true, err));
        }

        if actions.reset_to_post_default
            && let Some(mt) = self.tab_manager.active_machine_tab_mut()
            && mt.machine.has_custom_program_gcode()
        {
            let before = mt.machine.clone();
            mt.machine.program_header_override = None;
            mt.machine.program_footer_override = None;
            mt.commit_edit(
                "Reset Preamble/Postamble to Post Default",
                before,
                &existing_ids,
            );
            mt.gcode_draft_synced_sig = 0;
            mt.sync_gcode_drafts_if_needed(&base_post_header, &base_post_footer);
            mt.status_banner = Some((
                false,
                format!("Reset preamble and postamble to inherit from '{base_post_id}'."),
            ));
        }

        if let Some(new_ref) = actions.request_switch_post_3axis
            && let Some(tab_id) = active_tab_id
        {
            self.handle_machine_tab_post_switch(tab_id, false, new_ref, &available_posts);
        }
        if let Some(new_ref) = actions.request_switch_post_4axis
            && let Some(tab_id) = active_tab_id
        {
            self.handle_machine_tab_post_switch(tab_id, true, new_ref, &available_posts);
        }

        if actions.save_clicked {
            let _ = self.save_active_document_dialog();
        }
        if actions.save_as_clicked {
            let _ = self.save_active_document_as_dialog();
        }
        if let Some((new_id, new_name)) = actions.clone_confirmed {
            let (source_id, custom_save_dir) = self.tab_manager.active_machine_tab().map_or_else(
                || (String::new(), None),
                |t| (t.machine.id.clone(), t.custom_save_dir.clone()),
            );
            let mut session = self.machine_session_for(custom_save_dir.as_deref());
            match session.execute(MachineLibraryCommand::CloneMachine {
                source_id,
                new_id: Some(new_id),
                new_name: Some(new_name),
            }) {
                Ok(MachineLibraryOutcome::MachineCloned { machine, .. }) => {
                    self.machines = session.machines().to_vec();
                    self.machine_library_session = session;
                    let cloned_id = machine.id.clone();
                    let new_tab_id = self.open_machine_editor_tab(Some(&cloned_id));
                    if let Some(WorkspaceTab {
                        content: TabContent::MachineDefinition(mt),
                        ..
                    }) = self.tab_manager.workspace_tab_by_id_mut(new_tab_id)
                    {
                        mt.custom_save_dir = custom_save_dir;
                        mt.status_banner = Some((
                            false,
                            format!(
                                "Created editable custom machine '{}' ({}).",
                                machine.name, machine.id
                            ),
                        ));
                    }
                    self.refresh_open_cam_project_catalogs();
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                        mt.status_banner = Some((true, format!("Clone failed: {err}")));
                    }
                }
            }
        }
        if let Some(import_path) = actions.import_file_path {
            let custom_save_dir = self
                .tab_manager
                .active_machine_tab()
                .and_then(|t| t.custom_save_dir.clone());
            let mut session = self.machine_session_for(custom_save_dir.as_deref());
            match session.execute(MachineLibraryCommand::ImportMachine {
                source_path: import_path,
                id_override: None,
            }) {
                Ok(MachineLibraryOutcome::MachineImported { machine, .. }) => {
                    self.machines = session.machines().to_vec();
                    self.machine_library_session = session;
                    let imp_id = machine.id.clone();
                    let _ = self.open_machine_editor_tab(Some(&imp_id));
                    self.refresh_open_cam_project_catalogs();
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                        mt.status_banner = Some((true, format!("Import failed: {err}")));
                    }
                }
            }
        }
        if actions.delete_custom_clicked {
            let (del_id, del_name, custom_save_dir) =
                self.tab_manager.active_machine_tab().map_or_else(
                    || (String::new(), String::new(), None),
                    |t| {
                        (
                            t.machine.id.clone(),
                            t.machine.name.clone(),
                            t.custom_save_dir.clone(),
                        )
                    },
                );
            let mut session = self.machine_session_for(custom_save_dir.as_deref());
            match session.execute(MachineLibraryCommand::DeleteUserMachine { id: del_id.clone() }) {
                Ok(_) => {
                    self.machines = session.machines().to_vec();
                    self.machine_library_session = session;
                    self.push_log(format!(
                        "[MACHINES] Deleted custom machine '{del_name}' ({del_id})."
                    ));
                    if let Some(tid) = active_tab_id {
                        let _ = self.tab_manager.remove_tab_by_id(tid);
                    }
                    self.refresh_open_cam_project_catalogs();
                }
                Err(err) => {
                    if let Some(mt) = self.tab_manager.active_machine_tab_mut() {
                        mt.status_banner = Some((true, format!("Delete failed: {err}")));
                    }
                }
            }
        }
        if let Some(mid) = actions.select_project_machine {
            // Apply to the most recent open CAM project tab if one exists.
            if let Some(proj_tab_id) = self
                .tab_manager
                .tabs
                .iter()
                .rev()
                .find(|t| t.kind() == TabKind::CamProject)
                .map(|t| t.id)
                && let Some(proj_tab) = self.tab_manager.tab_by_id_mut(proj_tab_id)
            {
                let target_def = self
                    .machines
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(&mid))
                    .cloned();
                let mut builder = ProjectCommand::update_project_properties()
                    .with_machine_id(mid.clone())
                    .with_undo_label("Change Target Machine");
                if let Some(def) = target_def {
                    builder = builder.with_machine_definition(def);
                }
                let _ = proj_tab
                    .execute_command_with_context(builder.build(), Some(&self.global_tools));
            } else {
                self.session.prefs.default_machine_id = mid;
            }
            self.sync_active_machine_tools();
        }
        if let Some(def_mid) = actions.set_default_machine_id {
            self.session.prefs.default_machine_id = def_mid;
        }
        if let Some(tl_mid) = actions.open_tool_library_for_machine {
            self.session.prefs.default_machine_id = tl_mid;
            self.sync_active_machine_tools();
            let _ = self.open_global_tool_library_tab(None);
        }
    }

    fn handle_machine_tab_post_switch(
        &mut self,
        tab_id: TabId,
        is_4axis: bool,
        new_ref: PostProfileRef,
        available_posts: &[PostProfile],
    ) {
        let Some(WorkspaceTab {
            content: TabContent::MachineDefinition(mt),
            ..
        }) = self.tab_manager.workspace_tab_by_id(tab_id)
        else {
            return;
        };
        let machine_dir = mt.file_path.as_deref().and_then(Path::parent);
        let cur_ref = if is_4axis {
            mt.machine
                .rotary
                .as_ref()
                .and_then(|r| r.default_post_profile_4axis_ref().ok().flatten())
                .unwrap_or_else(|| PostProfileRef::PresetId("linuxcnc_4axis".to_string()))
        } else {
            mt.machine
                .default_post_profile_ref()
                .unwrap_or_else(|_| PostProfileRef::PresetId("grbl".to_string()))
        };
        let current_post =
            self.resolve_post_profile_for_machine(&cur_ref, machine_dir, available_posts);
        let new_post =
            self.resolve_post_profile_for_machine(&new_ref, machine_dir, available_posts);
        let report = detect_machine_post_preamble_divergence(&mt.machine, &current_post, &new_post);
        if let Some(div) = report.divergence() {
            self.modals.pending_post_switch = Some(PendingPostSwitchDivergence {
                tab_id,
                is_4axis,
                new_post_ref: new_ref,
                current_post_id: report.current_post_id.clone(),
                new_post_id: report.new_post_id.clone(),
                divergence: div.clone(),
            });
            return;
        }
        self.apply_machine_post_ref_change(tab_id, is_4axis, new_ref, false);
    }

    fn apply_machine_post_ref_change(
        &mut self,
        tab_id: TabId,
        is_4axis: bool,
        new_ref: PostProfileRef,
        clear_custom_gcode: bool,
    ) {
        let existing_ids: Vec<String> = self.machines.iter().map(|m| m.id.clone()).collect();
        let Some(WorkspaceTab {
            content: TabContent::MachineDefinition(mt),
            ..
        }) = self.tab_manager.workspace_tab_by_id_mut(tab_id)
        else {
            return;
        };
        let before = mt.machine.clone();
        let res = if is_4axis {
            if let Some(rot) = &mut mt.machine.rotary {
                rot.set_default_post_profile_4axis_ref(Some(new_ref))
            } else {
                Ok(())
            }
        } else {
            mt.machine.set_default_post_profile_ref(new_ref)
        };
        if let Err(err) = res {
            mt.status_banner = Some((true, err.to_string()));
            return;
        }
        if clear_custom_gcode {
            mt.machine.program_header_override = None;
            mt.machine.program_footer_override = None;
        }
        mt.sync_post_mode_from_machine();
        mt.gcode_draft_synced_sig = 0;
        mt.commit_edit(
            "Change Machine Default Post-Processor",
            before,
            &existing_ids,
        );
    }

    /// Shows the bounded `ModalShell` confirmation dialog when a Machine Definition tab switches
    /// post-processor while custom preamble/postamble diverges from the previous post defaults.
    pub(crate) fn show_post_switch_divergence_modal(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.modals.pending_post_switch.clone() else {
            return;
        };
        let Some(resolution) = show_post_switch_divergence_modal_ui(ctx, &pending) else {
            return;
        };
        self.modals.pending_post_switch = None;
        match resolution {
            PostSwitchDivergenceResolution::OverwriteWithNewPost => {
                self.apply_machine_post_ref_change(
                    pending.tab_id,
                    pending.is_4axis,
                    pending.new_post_ref,
                    true,
                );
            }
            PostSwitchDivergenceResolution::KeepCustomGCode => {
                self.apply_machine_post_ref_change(
                    pending.tab_id,
                    pending.is_4axis,
                    pending.new_post_ref,
                    false,
                );
            }
            PostSwitchDivergenceResolution::Cancel => {
                if let Some(WorkspaceTab {
                    content: TabContent::MachineDefinition(mt),
                    ..
                }) = self.tab_manager.workspace_tab_by_id_mut(pending.tab_id)
                {
                    mt.sync_post_mode_from_machine();
                }
            }
        }
    }

    /// Renders the active Post-Processor Profile document tab directly inside `CentralPanel`.
    pub(crate) fn draw_post_editor_central_panel(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &egui::Context,
    ) {
        let tok = ThemeTokens::for_theme(self.theme);
        let available_posts = self.available_post_profiles_snapshot();
        let existing_ids: Vec<String> = available_posts.iter().map(|p| p.id.clone()).collect();
        let active_setup_post_id = self
            .tab_manager
            .iter_project_tabs()
            .next()
            .and_then(|t| t.project().setups.get(t.selection.active_setup_idx))
            .map_or_else(|| "grbl".to_string(), |s| s.post_profile.clone());
        let active_tab_id = self.tab_manager.active_tab_id();

        let mut panel_actions = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(tok.app_bg)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ui, |ui| {
                if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                    let before = pt.profile.clone();
                    let act = show_post_editor_tab_ui(
                        ui,
                        pt,
                        PostEditorPanelCtx {
                            library_profiles: &available_posts,
                            active_setup_post_id: &active_setup_post_id,
                        },
                    );
                    if act.edited && pt.profile != before {
                        pt.commit_edit("Edit Post-Processor Profile", before, &existing_ids);
                    }
                    panel_actions = Some(act);
                }
            });

        let Some(actions) = panel_actions else {
            return;
        };

        if actions.save_clicked {
            let _ = self.save_active_document_dialog();
        }
        if actions.save_as_clicked {
            let _ = self.save_active_document_as_dialog();
        }
        if let Some((new_id, new_name)) = actions.clone_confirmed {
            let (source_id, custom_save_dir) = self.tab_manager.active_post_tab().map_or_else(
                || (String::new(), None),
                |t| (t.profile.id.clone(), t.custom_save_dir.clone()),
            );
            let mut session = self.post_session_for(custom_save_dir.as_deref());
            match session.execute(PostProfileCommand::ClonePostProfile {
                source_id,
                new_id: Some(new_id),
                new_name: Some(new_name),
            }) {
                Ok(PostProfileOutcome::ProfileCloned { profile, .. }) => {
                    self.post_profile_session = session;
                    let cloned_id = profile.id.clone();
                    let new_tab_id = self.open_post_editor_tab(Some(&cloned_id));
                    if let Some(WorkspaceTab {
                        content: TabContent::PostProfile(pt),
                        ..
                    }) = self.tab_manager.workspace_tab_by_id_mut(new_tab_id)
                    {
                        pt.custom_save_dir = custom_save_dir;
                        pt.status_banner = Some((
                            false,
                            format!(
                                "Cloned custom post profile '{}' ({}).",
                                profile.name, profile.id
                            ),
                        ));
                    }
                    self.refresh_open_cam_project_catalogs();
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                        pt.status_banner = Some((true, format!("Clone failed: {err}")));
                    }
                }
            }
        }
        if let Some(import_path) = actions.import_file_path {
            let custom_save_dir = self
                .tab_manager
                .active_post_tab()
                .and_then(|t| t.custom_save_dir.clone());
            let mut session = self.post_session_for(custom_save_dir.as_deref());
            match session.execute(PostProfileCommand::ImportPostProfile {
                source_path: import_path,
            }) {
                Ok(PostProfileOutcome::ProfileImported { profile, .. }) => {
                    self.post_profile_session = session;
                    let imp_id = profile.id.clone();
                    let _ = self.open_post_editor_tab(Some(&imp_id));
                    self.refresh_open_cam_project_catalogs();
                }
                Ok(_) => {}
                Err(err) => {
                    if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                        pt.status_banner = Some((true, format!("Import failed: {err}")));
                    }
                }
            }
        }
        if actions.delete_custom_clicked {
            let (del_id, del_name, custom_save_dir) =
                self.tab_manager.active_post_tab().map_or_else(
                    || (String::new(), String::new(), None),
                    |t| {
                        (
                            t.profile.id.clone(),
                            t.profile.name.clone(),
                            t.custom_save_dir.clone(),
                        )
                    },
                );
            let mut session = self.post_session_for(custom_save_dir.as_deref());
            match session.execute(PostProfileCommand::DeleteUserPostProfile { id: del_id.clone() })
            {
                Ok(_) => {
                    self.post_profile_session = session;
                    self.push_log(format!(
                        "[POST] Deleted custom post profile '{del_name}' ({del_id})."
                    ));
                    if let Some(tid) = active_tab_id {
                        let _ = self.tab_manager.remove_tab_by_id(tid);
                    }
                    self.refresh_open_cam_project_catalogs();
                }
                Err(err) => {
                    if let Some(pt) = self.tab_manager.active_post_tab_mut() {
                        pt.status_banner = Some((true, format!("Delete failed: {err}")));
                    }
                }
            }
        }
        if let Some(pid) = actions.select_setup_post_id
            && let Some(proj_tab) = self.tab_manager.iter_project_tabs_mut().next()
            && proj_tab.selection.active_setup_idx < proj_tab.project().setups.len()
        {
            let s_idx = proj_tab.selection.active_setup_idx;
            if proj_tab
                .execute_command(ProjectCommand::SetSetupPostProfile {
                    setup_idx: s_idx,
                    post_profile: pid,
                    post_profile_file: None,
                })
                .is_ok()
            {
                proj_tab.gcode_panel.invalidate_preview();
            }
        }
    }
}
