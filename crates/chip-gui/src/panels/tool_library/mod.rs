mod geometry_editor;
mod presets_editor;

use std::collections::BTreeSet;

use chip_machines::MachineDefinition;
use chip_math::DisplayUnit;
use chip_project::{ProjectCommand, ProjectSession, QueryContext};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CoolantMode, CutterGeometry, CuttingPreset, FusionImportError,
    FusionImportReport, SpindleDirection, SurfaceSpeedPresetSpec, Tool, ToolId, ToolLibrary,
    default_global_tool_library_path, import_fusion_library_bytes, import_fusion_library_path,
    starter_dovetail_60deg_12mm, starter_lollipop_6mm, starter_tslot_12mm,
};

use crate::widgets::{
    BadgeTone, BannerKind, ModalShell, StatusBadgeKind, badge_pill, callout_banner, danger_button,
    grid_row, inline_banner, inspector_grid, modal_footer, optional_text_edit,
    read_only_builtin_banner, search_input, section_card, status_row,
};

pub use self::geometry_editor::{
    CANONICAL_SCHEMATIC_ARC_SEGMENTS, build_schematic_zone_polygons,
    canonical_2d_schematic_stations_mm, query_tool_profile,
};
pub(crate) use self::geometry_editor::{draw_cutter_schematic, draw_cutter_schematic_with_caliper};
use self::{
    geometry_editor::{
        TOOL_COMBO_W, edit_offset_number_row, show_cutter_geometry_editor,
        show_tool_profile_caliper_body, show_tool_profile_caliper_controls,
    },
    presets_editor::show_presets_editor,
};

/// Scope filter pill for the Global Tool Library list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolLibraryFilter {
    #[default]
    All,
    Preferred,
    Custom,
}

/// Borrowed global-catalog & active-machine context for the Tool Library Manager.
pub struct ToolLibraryMachineContext<'a> {
    pub machines: &'a [MachineDefinition],
    pub active_machine_id: &'a str,
    pub preferred_tool_ids: &'a BTreeSet<ToolId>,
    pub user_tool_ids: &'a mut BTreeSet<ToolId>,
    pub builtin_tool_ids: &'a BTreeSet<ToolId>,
}

/// Actions emitted by [`ToolLibraryModalState::show_with_machine`] back to the app.
#[derive(Debug, Default)]
pub struct ToolLibraryMachineActions {
    pub switch_machine_id: Option<String>,
    pub clone_active_machine: bool,
    pub open_machine_manager: bool,
    pub save_active_machine_tools: bool,
    pub save_user_global_tools: bool,
}

const TOOL_NUMBER_LABEL: &str = "Tool Number (T)";
const TOOL_NUMBER_TOOLTIP: &str =
    "Tool slot / pocket number emitted in tool-change G-code (e.g., T1 M6).";

const LENGTH_OFFSET_LABEL: &str = "Length Offset (H)";
const LENGTH_OFFSET_TOOLTIP: &str = "Tool length offset register emitted with G43 H# (e.g., G43 H1) for Z height compensation. Typically matches Tool Number (T).";

const DIAMETER_OFFSET_LABEL: &str = "Diameter Offset (D)";
const DIAMETER_OFFSET_TOOLTIP: &str = "Cutter diameter/radius wear compensation register emitted with G41/G42 D# (e.g., G41 D1). Typically matches Tool Number (T).";

const NATIVE_UNIT_TOOLTIP: &str = "Preferred display unit for this cutter's dimensions and presets (stored internally in millimeters).";

/// Persistent UI state for the modal/floating **Tool Library Manager** window (`04-tool-library.md`).
#[derive(Debug, Default)]
pub struct ToolLibraryModalState {
    pub open: bool,
    pub selected_tool_idx: usize,
    pub selected_preset_idx: usize,
    pub lock_chipload: bool,
    pub status_banner: Option<String>,
    pub scroll_to_selected: bool,
    pub pending_delete_tool_id: Option<ToolId>,
    pub search_query: String,
    pub filter: ToolLibraryFilter,
    /// Interactive axial height `dZ` (mm above cutter tip) for the Tool B5 Profile Caliper.
    pub caliper_dz_mm: f64,
}

impl ToolLibraryModalState {
    pub fn new() -> Self {
        Self {
            open: false,
            selected_tool_idx: 0,
            selected_preset_idx: 0,
            lock_chipload: true,
            status_banner: None,
            scroll_to_selected: false,
            pending_delete_tool_id: None,
            search_query: String::new(),
            filter: ToolLibraryFilter::All,
            caliper_dz_mm: 0.0,
        }
    }

    /// Shows the floating **Tool Library Manager** window if `self.open == true`.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        global_lib: &mut ToolLibrary,
        doc_session: &mut ProjectSession,
        logs: &mut Vec<String>,
    ) {
        let _ = self.show_with_machine(ctx, global_lib, doc_session, logs, None);
    }

    /// Dialog-free headless Fusion 360 `.json` / `.tools` tool library import, merging imported
    /// tools into `global_lib` without opening an OS file picker or writing user config files.
    pub(crate) fn import_fusion_bytes_headless(
        &mut self,
        bytes: &[u8],
        lib_name: &str,
        global_lib: &mut ToolLibrary,
        logs: &mut Vec<String>,
    ) -> Result<FusionImportReport, FusionImportError> {
        let rep = import_fusion_library_bytes(bytes, lib_name).inspect_err(|err| {
            self.status_banner = Some(format!("Import error: {err}"));
        })?;
        for t in &rep.library.tools {
            if let Some(existing) = global_lib.tool_mut(&t.id) {
                *existing = t.clone();
            } else {
                global_lib.tools.push(t.clone());
            }
        }
        global_lib.sort_deterministically();
        let msg = format!(
            "Imported {} tool(s) & {} preset(s) from '{lib_name}' ({} warning(s)).",
            rep.imported_tool_count,
            rep.imported_preset_count,
            rep.warnings.len()
        );
        logs.push(msg.clone());
        self.status_banner = Some(msg);
        Ok(rep)
    }

    /// Shows the floating **Tool Library Manager** over the unified Global Tool Library, with
    /// active-machine preferred grouping and per-tool read-only built-in protection.
    pub fn show_with_machine(
        &mut self,
        ctx: &egui::Context,
        global_lib: &mut ToolLibrary,
        doc_session: &mut ProjectSession,
        logs: &mut Vec<String>,
        mut machine_ctx: Option<ToolLibraryMachineContext<'_>>,
    ) -> ToolLibraryMachineActions {
        let mut actions = ToolLibraryMachineActions::default();
        if !self.open {
            return actions;
        }
        let mut keep_open = self.open;
        let mut close_clicked = false;
        let active_machine_opt = machine_ctx.as_ref().and_then(|mc| {
            mc.machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(mc.active_machine_id))
                .or_else(|| mc.machines.first())
        });
        let active_machine_max_rpm = active_machine_opt.map(|m| m.spindle.max_rpm);
        let active_machine_label = machine_ctx
            .as_ref()
            .map(|mc| {
                active_machine_opt
                    .map_or(mc.active_machine_id, |m| m.name.as_str())
                    .to_string()
            })
            .unwrap_or_else(|| "Active Machine".to_string());

        let _ = ModalShell::new(
            "chipcutter_tool_library_modal",
            "ChipCutter Global Tool Library & Cutting Presets",
        )
        .default_size([940.0, 680.0])
        .min_size([760.0, 500.0])
        .resizable(true)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                ui.set_min_width(ui.available_width().max(740.0));

                // Top context bar: Active Machine selector + Global Scope Filter Pills
                ui.horizontal_wrapped(|ui| {
                    if let Some(mc) = machine_ctx.as_ref() {
                        ui.strong("Active Machine:");
                        egui::ComboBox::from_id_salt("tool_lib_machine_scope")
                            .width(210.0)
                            .truncate()
                            .selected_text(&active_machine_label)
                            .show_ui(ui, |ui| {
                                for m in mc.machines {
                                    let tag = if m.is_builtin {
                                        "[Built-In]"
                                    } else {
                                        "[Custom]"
                                    };
                                    if ui
                                        .selectable_label(
                                            m.id.eq_ignore_ascii_case(mc.active_machine_id),
                                            format!("{} {} ({} preferred)", m.name, tag, m.tools.len()),
                                        )
                                        .on_hover_text(
                                            "Switch active project machine (updates Preferred tools; all Global tools stay available)",
                                        )
                                        .clicked()
                                    {
                                        actions.switch_machine_id = Some(m.id.clone());
                                        self.pending_delete_tool_id = None;
                                    }
                                }
                            })
                            .response
                            .on_hover_text(
                                "Active CNC machine profile used for Preferred tool grouping and spindle RPM clamping",
                            );
                        if ui
                            .button("Manage Machines...")
                            .on_hover_text(
                                "Open Machine Manager to configure machine travels, spindle limits, and custom profiles",
                            )
                            .clicked()
                        {
                            actions.open_machine_manager = true;
                        }
                        ui.separator();
                    }

                    ui.selectable_value(&mut self.filter, ToolLibraryFilter::All, "All Tools")
                        .on_hover_text("Show all built-in catalog tools and user custom tools");
                    if machine_ctx.is_some() {
                        let pref_lbl = format!("Preferred ({active_machine_label})");
                        ui.selectable_value(
                            &mut self.filter,
                            ToolLibraryFilter::Preferred,
                            pref_lbl,
                        )
                        .on_hover_text(
                            "Show starter cutters preferred for the active CNC machine",
                        );
                    }
                    ui.selectable_value(
                        &mut self.filter,
                        ToolLibraryFilter::Custom,
                        "My Custom Tools",
                    )
                    .on_hover_text(
                        "Show editable custom cutters persisted in your user global tool library",
                    );
                });
                ui.separator();

                if !global_lib.tools.is_empty() && self.selected_tool_idx >= global_lib.tools.len()
                {
                    self.selected_tool_idx = global_lib.tools.len() - 1;
                }

                let is_selected_builtin = !global_lib.tools.is_empty()
                    && machine_ctx.as_ref().is_some_and(|mc| {
                        mc.builtin_tool_ids
                            .contains(&global_lib.tools[self.selected_tool_idx].id)
                    });

                let mut clone_selected_requested = false;

                // Top toolbar: Global user tool creation, cloning, import, and persistence
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("+ New Cutter")
                        .on_hover_text(
                            "Create a new editable cutting tool in My Custom Tools (Global Tool Library)",
                        )
                        .clicked()
                    {
                        let next_n = global_lib
                            .tools
                            .iter()
                            .map(|t| t.tool_number)
                            .max()
                            .unwrap_or(0)
                            + 1;
                        let new_id = allocate_unique_user_tool_id(
                            global_lib,
                            machine_ctx.as_ref().map(|mc| mc.builtin_tool_ids),
                            &format!("user_t{next_n}"),
                        );
                        let mut starter_preset =
                            CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                                id: "default_al",
                                name: "Aluminum 6061-T6",
                                material: "Aluminum 6061-T6",
                                diameter_mm: 6.0,
                                flutes: 3,
                                surface_speed_m_min: 240.0,
                                chipload_mm_tooth: 0.04,
                                default_stepdown_mm: 3.0,
                                default_stepover_mm: 2.4,
                                coolant_override: None,
                            });
                        starter_preset.material_id = Some(ALUMINUM_6061_T6_ID.to_string());
                        global_lib.tools.push(Tool {
                            id: new_id.clone(),
                            tool_number: next_n,
                            length_offset_number: next_n,
                            diameter_offset_number: next_n,
                            name: format!("T{next_n} 6mm Flat Endmill"),
                            vendor: None,
                            product_id: None,
                            native_unit: DisplayUnit::Millimeter,
                            spindle_direction: SpindleDirection::Cw,
                            default_coolant: CoolantMode::AirBlast,
                            stickout_length_mm: 24.0,
                            geometry: CutterGeometry::FlatEndmill {
                                diameter_mm: 6.0,
                                flute_length_mm: 18.0,
                                overall_length_mm: 50.0,
                                shank_diameter_mm: 6.0,
                                flutes: 3,
                            },
                            presets: vec![starter_preset],
                        });
                        if let Some(mc) = machine_ctx.as_mut() {
                            mc.user_tool_ids.insert(new_id);
                        }
                        if self.filter == ToolLibraryFilter::Preferred {
                            self.filter = ToolLibraryFilter::All;
                        }
                        self.selected_tool_idx = global_lib.tools.len() - 1;
                        self.selected_preset_idx = 0;
                        self.scroll_to_selected = true;
                        self.pending_delete_tool_id = None;
                        actions.save_user_global_tools = true;
                    }

                    ui.menu_button("+ New Undercut...", |ui| {
                        let mut picked: Option<(Tool, &'static str)> = None;
                        if ui
                            .button("Lollipop Endmill (D 6 mm)")
                            .on_hover_text(
                                "Create a relieved-neck spherical lollipop cutter for 3D underside deburring and concave undercuts",
                            )
                            .clicked()
                        {
                            picked = Some((starter_lollipop_6mm(), "lollipop"));
                        }
                        if ui
                            .button("Slot / T-Slot Mill (D 12 x 4 mm)")
                            .on_hover_text(
                                "Create a relieved-neck horizontal T-slot / keyway disc cutter",
                            )
                            .clicked()
                        {
                            picked = Some((starter_tslot_12mm(), "slot"));
                        }
                        if ui
                            .button("Dovetail Cutter (D 12 mm 60 deg)")
                            .on_hover_text(
                                "Create a relieved-neck 60 deg inverted-cone dovetail cutter",
                            )
                            .clicked()
                        {
                            picked = Some((starter_dovetail_60deg_12mm(), "dovetail"));
                        }
                        if let Some((mut tool, slug)) = picked {
                            let next_n = global_lib
                                .tools
                                .iter()
                                .map(|t| t.tool_number)
                                .max()
                                .unwrap_or(0)
                                + 1;
                            let new_id = allocate_unique_user_tool_id(
                                global_lib,
                                machine_ctx.as_ref().map(|mc| mc.builtin_tool_ids),
                                &format!("user_{slug}_t{next_n}"),
                            );
                            tool.id = new_id.clone();
                            tool.tool_number = next_n;
                            tool.length_offset_number = next_n;
                            tool.diameter_offset_number = next_n;
                            global_lib.tools.push(tool);
                            if let Some(mc) = machine_ctx.as_mut() {
                                mc.user_tool_ids.insert(new_id);
                            }
                            if self.filter == ToolLibraryFilter::Preferred {
                                self.filter = ToolLibraryFilter::All;
                            }
                            self.selected_tool_idx = global_lib.tools.len() - 1;
                            self.selected_preset_idx = 0;
                            self.scroll_to_selected = true;
                            self.pending_delete_tool_id = None;
                            actions.save_user_global_tools = true;
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text(
                        "Create a starter Lollipop, Slot/T-Slot, or Dovetail undercut cutter in My Custom Tools",
                    );

                    let has_selected_tool = !global_lib.tools.is_empty();
                    if is_selected_builtin {
                        if ui
                            .add_enabled(has_selected_tool, egui::Button::new("Clone to My Tools"))
                            .on_hover_text(
                                "Copy this read-only built-in cutter into My Custom Tools so you can customize its geometry and material presets",
                            )
                            .clicked()
                        {
                            clone_selected_requested = true;
                        }
                    } else if ui
                        .add_enabled(has_selected_tool, egui::Button::new("Duplicate Tool"))
                        .on_hover_text(
                            "Clone the selected custom cutter with a new unique tool number and ID",
                        )
                        .on_disabled_hover_text("Select a cutter first to duplicate it")
                        .clicked()
                    {
                        clone_selected_requested = true;
                    }

                    if ui
                        .add_enabled(
                            !is_selected_builtin && has_selected_tool,
                            egui::Button::new("Delete Tool"),
                        )
                        .on_hover_text("Remove the selected custom cutter from My Custom Tools")
                        .on_disabled_hover_text(if is_selected_builtin {
                            "Built-in catalog cutters are read-only; clone to My Custom Tools to customize"
                        } else {
                            "No cutter selected to delete"
                        })
                        .clicked()
                    {
                        let sel_idx = self.selected_tool_idx.min(global_lib.tools.len() - 1);
                        let target_id = global_lib.tools[sel_idx].id.clone();
                        let refs = doc_session
                            .doc()
                            .tool_usage_map()
                            .remove(&target_id)
                            .unwrap_or_default();
                        if refs.is_empty() {
                            let removed = global_lib.tools.remove(sel_idx);
                            if let Some(mc) = machine_ctx.as_mut() {
                                mc.user_tool_ids.remove(&removed.id);
                            }
                            if !global_lib.tools.is_empty() {
                                self.selected_tool_idx = sel_idx.min(global_lib.tools.len() - 1);
                            } else {
                                self.selected_tool_idx = 0;
                            }
                            self.selected_preset_idx = 0;
                            self.pending_delete_tool_id = None;
                            actions.save_user_global_tools = true;
                            self.status_banner = Some(format!(
                                "Deleted T{} ('{}') from library.",
                                removed.tool_number, removed.name
                            ));
                        } else {
                            self.pending_delete_tool_id = Some(target_id);
                        }
                    }

                    if ui
                        .button("Import Fusion 360 (.json / .tools)...")
                        .on_hover_text(
                            "Import cutters and cutting presets from an Autodesk Fusion 360 JSON or .tools archive into My Custom Tools",
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Fusion 360 Tool Library", &["json", "tools"])
                            .pick_file()
                    {
                        match import_fusion_library_path(&path, None) {
                            Ok(rep) => {
                                for mut t in rep.library.tools {
                                    if machine_ctx
                                        .as_ref()
                                        .is_some_and(|mc| mc.builtin_tool_ids.contains(&t.id))
                                    {
                                        t.id = allocate_unique_user_tool_id(
                                            global_lib,
                                            machine_ctx.as_ref().map(|mc| mc.builtin_tool_ids),
                                            &format!("user_{}", t.id.0),
                                        );
                                    }
                                    let tid = t.id.clone();
                                    if let Some(existing) = global_lib.tool_mut(&tid) {
                                        *existing = t;
                                    } else {
                                        global_lib.tools.push(t);
                                    }
                                    if let Some(mc) = machine_ctx.as_mut() {
                                        mc.user_tool_ids.insert(tid);
                                    }
                                }
                                global_lib.sort_deterministically();
                                actions.save_user_global_tools = true;
                                let msg = format!(
                                    "Imported {} tool(s) & {} preset(s) from '{}' ({} warning(s)).",
                                    rep.imported_tool_count,
                                    rep.imported_preset_count,
                                    path.display(),
                                    rep.warnings.len()
                                );
                                logs.push(msg.clone());
                                self.status_banner = Some(msg);
                            }
                            Err(err) => {
                                self.status_banner = Some(format!("Import error: {err}"));
                            }
                        }
                    }

                    if ui
                        .button("Load .tools.toml...")
                        .on_hover_text(
                            "Merge cutters from a .tools.toml file into My Custom Tools (Global Tool Library)",
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("ChipCutter Tool Library", &["toml"])
                            .pick_file()
                    {
                        match ToolLibrary::load_from_path(&path) {
                            Ok(loaded) => {
                                if machine_ctx.is_some() {
                                    let mut added = 0usize;
                                    for mut t in loaded.tools {
                                        if machine_ctx
                                            .as_ref()
                                            .is_some_and(|mc| mc.builtin_tool_ids.contains(&t.id))
                                        {
                                            continue;
                                        }
                                        let tid = t.id.clone();
                                        if let Some(existing) = global_lib.tool_mut(&tid) {
                                            *existing = t;
                                        } else {
                                            t.id = tid.clone();
                                            global_lib.tools.push(t);
                                        }
                                        if let Some(mc) = machine_ctx.as_mut() {
                                            mc.user_tool_ids.insert(tid);
                                        }
                                        added += 1;
                                    }
                                    global_lib.sort_deterministically();
                                    actions.save_user_global_tools = true;
                                    self.status_banner = Some(format!(
                                        "Merged {added} custom tool(s) from '{}'.",
                                        path.display()
                                    ));
                                } else {
                                    *global_lib = loaded;
                                    self.selected_tool_idx = 0;
                                    self.status_banner =
                                        Some(format!("Loaded library '{}'.", path.display()));
                                }
                            }
                            Err(e) => {
                                self.status_banner = Some(format!("Load failed: {e}"));
                            }
                        }
                    }

                    if machine_ctx.is_some() {
                        if ui
                            .button("Save My Tools")
                            .on_hover_text(
                                "Persist all editable tools in My Custom Tools to your OS user global tool library",
                            )
                            .clicked()
                        {
                            actions.save_user_global_tools = true;
                            self.status_banner = Some(
                                "Saved custom tools to Global Tool Library.".to_string(),
                            );
                        }
                    } else if ui
                        .button("Save Global Library")
                        .on_hover_text("Save edits to the user's default global tool library file")
                        .clicked()
                        && let Some(def_path) = default_global_tool_library_path()
                    {
                        match global_lib.save_to_path(&def_path) {
                            Ok(()) => {
                                self.status_banner = Some(format!(
                                    "Saved global tool library to '{}'.",
                                    def_path.display()
                                ));
                            }
                            Err(e) => {
                                self.status_banner = Some(format!("Save failed: {e}"));
                            }
                        }
                    }

                    if ui
                        .button("Export .tools.toml As...")
                        .on_hover_text(
                            "Export the current tool library to a portable .tools.toml file",
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name("shop_tools.tools.toml")
                            .save_file()
                    {
                        match global_lib.save_to_path(&path) {
                            Ok(()) => {
                                self.status_banner =
                                    Some(format!("Exported to '{}'.", path.display()));
                            }
                            Err(e) => {
                                self.status_banner = Some(format!("Export failed: {e}"));
                            }
                        }
                    }
                });

                if is_selected_builtin {
                    ui.add_space(4.0);
                    if read_only_builtin_banner(ui, "built-in catalog tool", "Clone to My Tools") {
                        clone_selected_requested = true;
                    }
                }

                if clone_selected_requested && !global_lib.tools.is_empty() {
                    let sel_idx = self.selected_tool_idx.min(global_lib.tools.len() - 1);
                    let mut dup = global_lib.tools[sel_idx].clone();
                    let next_n = global_lib
                        .tools
                        .iter()
                        .map(|t| t.tool_number)
                        .max()
                        .unwrap_or(0)
                        + 1;
                    let base_slug = format!("user_{}_copy_t{next_n}", dup.id.0);
                    let new_id = allocate_unique_user_tool_id(
                        global_lib,
                        machine_ctx.as_ref().map(|mc| mc.builtin_tool_ids),
                        &base_slug,
                    );
                    dup.id = new_id.clone();
                    dup.tool_number = next_n;
                    dup.length_offset_number = next_n;
                    dup.diameter_offset_number = next_n;
                    dup.name = if is_selected_builtin {
                        format!("{} (Custom)", dup.name)
                    } else {
                        format!("{} (Copy)", dup.name)
                    };
                    let dup_name = dup.name.clone();
                    global_lib.tools.push(dup);
                    if let Some(mc) = machine_ctx.as_mut() {
                        mc.user_tool_ids.insert(new_id);
                    }
                    if self.filter == ToolLibraryFilter::Preferred {
                        self.filter = ToolLibraryFilter::All;
                    }
                    self.selected_tool_idx = global_lib.tools.len() - 1;
                    self.selected_preset_idx = 0;
                    self.scroll_to_selected = true;
                    self.pending_delete_tool_id = None;
                    actions.save_user_global_tools = true;
                    self.status_banner = Some(if is_selected_builtin {
                        format!("Cloned built-in tool to My Custom Tools as T{next_n} ('{dup_name}').")
                    } else {
                        format!("Duplicated tool as T{next_n} ('{dup_name}').")
                    });
                }

                if let Some(banner) = &self.status_banner {
                    inline_banner(ui, BannerKind::Info, banner);
                }
                ui.separator();

                if global_lib.tools.is_empty() {
                    self.pending_delete_tool_id = None;
                    ui.weak("Library is empty. Click '+ New Cutter' or import a Fusion 360 library.");
                    return;
                }
                if self.selected_tool_idx >= global_lib.tools.len() {
                    self.selected_tool_idx = global_lib.tools.len() - 1;
                }

                let is_selected_builtin = machine_ctx.as_ref().is_some_and(|mc| {
                    mc.builtin_tool_ids
                        .contains(&global_lib.tools[self.selected_tool_idx].id)
                });

                // Active-operation usage warning & confirmation guard for in-use tool deletion.
                let selected_id = global_lib.tools[self.selected_tool_idx].id.clone();
                let active_refs: Vec<String> = {
                    let mut seen = std::collections::HashSet::new();
                    doc_session
                        .doc()
                        .tool_usage_map()
                        .remove(&selected_id)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|r| seen.insert((r.setup_idx, r.op_idx)))
                        .map(|r| format!("{} / {}", r.setup_name, r.op_name))
                        .collect()
                };
                if !active_refs.is_empty() {
                    let preview_refs = if active_refs.len() <= 3 {
                        active_refs.join(", ")
                    } else {
                        format!(
                            "{}, +{} more",
                            active_refs[..3].join(", "),
                            active_refs.len() - 3
                        )
                    };
                    let pending_this = self.pending_delete_tool_id.as_ref() == Some(&selected_id);
                    if pending_this && !is_selected_builtin {
                        callout_banner(
                            ui,
                            BannerKind::Warn,
                            Some("Confirm Removal of In-Use Cutter"),
                            |ui| {
                                ui.label(format!(
                                    "Referenced by {} active operation(s) ({preview_refs}). Removing deletes it from My Custom Tools only (project-embedded copy remains intact).",
                                    active_refs.len()
                                ));
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if danger_button(ui, "Confirm Delete Tool")
                                        .on_hover_text("Remove this cutter from My Custom Tools while keeping any project-embedded copy")
                                        .clicked()
                                    {
                                        let removed =
                                            global_lib.tools.remove(self.selected_tool_idx);
                                        if let Some(mc) = machine_ctx.as_mut() {
                                            mc.user_tool_ids.remove(&removed.id);
                                        }
                                        if !global_lib.tools.is_empty() {
                                            self.selected_tool_idx = self
                                                .selected_tool_idx
                                                .min(global_lib.tools.len() - 1);
                                        } else {
                                            self.selected_tool_idx = 0;
                                        }
                                        self.selected_preset_idx = 0;
                                        self.pending_delete_tool_id = None;
                                        actions.save_user_global_tools = true;
                                        self.status_banner = Some(format!(
                                            "Deleted in-use T{} ('{}') from library.",
                                            removed.tool_number, removed.name
                                        ));
                                    }
                                    if ui
                                        .button("Cancel")
                                        .on_hover_text("Keep this tool in the library")
                                        .clicked()
                                    {
                                        self.pending_delete_tool_id = None;
                                    }
                                });
                            },
                        );
                        if global_lib.tools.is_empty() {
                            return;
                        }
                    } else {
                        inline_banner(
                            ui,
                            BannerKind::Warn,
                            format!(
                                "Referenced by {} active operation(s): {preview_refs}",
                                active_refs.len()
                            ),
                        );
                    }
                } else if self.pending_delete_tool_id.is_some() {
                    self.pending_delete_tool_id = None;
                }

                let body_w = ui.available_width().max(720.0);
                let body_h = (ui.available_height() - 56.0).max(200.0);
                let left_w = (body_w * 0.36).clamp(276.0, 336.0);
                let gap_w = 10.0_f32;
                let right_w = (body_w - left_w - gap_w - 4.0).max(380.0);
                let list_h = (body_h - 332.0).clamp(90.0, 260.0);

                // Query Tool B5 Axial dZ Profile Caliper once per frame for both the left schematic
                // crosshair readout and the right Derived Dimensions & Holder Steps card.
                let caliper_tool_id = global_lib.tools[self.selected_tool_idx].id.0.clone();
                let caliper_max_z = global_lib.tools[self.selected_tool_idx]
                    .geometry
                    .overall_length_mm()
                    .max(global_lib.tools[self.selected_tool_idx].stickout_length_mm + 20.0);
                let caliper_report = query_tool_profile(
                    doc_session.doc(),
                    global_lib,
                    &caliper_tool_id,
                    &[self.caliper_dz_mm],
                );

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap_w;

                    // Left column: cutter list + 2D profile schematic
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(left_w);
                            let matches_scope = |t: &Tool| -> bool {
                                match self.filter {
                                    ToolLibraryFilter::All => true,
                                    ToolLibraryFilter::Preferred => machine_ctx
                                        .as_ref()
                                        .is_none_or(|mc| mc.preferred_tool_ids.contains(&t.id)),
                                    ToolLibraryFilter::Custom => machine_ctx
                                        .as_ref()
                                        .is_none_or(|mc| mc.user_tool_ids.contains(&t.id)),
                                }
                            };
                            let filtered_indices: Vec<usize> = global_lib
                                .tools
                                .iter()
                                .enumerate()
                                .filter_map(|(idx, t)| {
                                    (matches_scope(t) && tool_matches_search(t, &self.search_query))
                                        .then_some(idx)
                                })
                                .collect();
                            if self.search_query.trim().is_empty()
                                && self.filter == ToolLibraryFilter::All
                            {
                                ui.strong(format!(
                                    "{} ({} tools)",
                                    global_lib.name,
                                    global_lib.tools.len()
                                ));
                            } else {
                                ui.strong(format!(
                                    "{} ({} / {} tools)",
                                    global_lib.name,
                                    filtered_indices.len(),
                                    global_lib.tools.len()
                                ));
                            }
                            ui.add_space(2.0);
                            search_input(
                                ui,
                                &mut self.search_query,
                                "Filter tools...",
                                (left_w - 16.0).max(160.0),
                            );
                            ui.add_space(2.0);
                            egui::ScrollArea::vertical()
                                .id_salt("tool_lib_left_list")
                                .max_height(list_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width((left_w - 14.0).max(200.0));
                                    let scroll_now = std::mem::take(&mut self.scroll_to_selected);
                                    if filtered_indices.is_empty() {
                                        ui.add_space(6.0);
                                        if self.filter == ToolLibraryFilter::Custom
                                            && self.search_query.trim().is_empty()
                                        {
                                            ui.weak(
                                                "No custom tools yet. Click '+ New Cutter' or 'Clone to My Tools'.",
                                            );
                                        } else {
                                            ui.weak("No matching tools.");
                                        }
                                        ui.horizontal(|ui| {
                                            if !self.search_query.trim().is_empty()
                                                && ui
                                                    .small_button("Clear filter")
                                                    .on_hover_text(
                                                        "Reset the search query to show matching tools",
                                                    )
                                                    .clicked()
                                            {
                                                self.search_query.clear();
                                            }
                                            if self.filter != ToolLibraryFilter::All
                                                && ui
                                                    .small_button("Show All Tools")
                                                    .on_hover_text(
                                                        "Switch filter pill back to All Tools",
                                                    )
                                                    .clicked()
                                            {
                                                self.filter = ToolLibraryFilter::All;
                                            }
                                        });
                                    } else {
                                        for idx in filtered_indices {
                                            let t = &global_lib.tools[idx];
                                            let sel = idx == self.selected_tool_idx;
                                            let item_tip = if let Some(mc) = machine_ctx.as_ref() {
                                                let origin = if mc.builtin_tool_ids.contains(&t.id)
                                                {
                                                    "Built-In (Read-Only)"
                                                } else {
                                                    "My Custom Tool (Editable)"
                                                };
                                                if mc.preferred_tool_ids.contains(&t.id) {
                                                    format!(
                                                        "{origin} | Preferred for {active_machine_label}"
                                                    )
                                                } else {
                                                    origin.to_string()
                                                }
                                            } else {
                                                "Inspect or edit this cutting tool's geometry and material presets"
                                                    .to_string()
                                            };
                                            let resp = ui
                                                .selectable_label(sel, t.summary_label())
                                                .on_hover_text(item_tip);
                                            if sel && scroll_now {
                                                resp.scroll_to_me(Some(egui::Align::Center));
                                            }
                                            if resp.clicked() {
                                                self.selected_tool_idx = idx;
                                                self.selected_preset_idx = 0;
                                                self.pending_delete_tool_id = None;
                                            }
                                        }
                                    }
                                });

                            ui.separator();
                            let preview_tool = &global_lib.tools[self.selected_tool_idx];
                            let preview_unit = preview_tool.native_unit;
                            ui.strong("2D Cutter Profile Preview");
                            draw_cutter_schematic_with_caliper(
                                ui,
                                preview_tool,
                                Some(self.caliper_dz_mm),
                            );
                            show_tool_profile_caliper_controls(
                                ui,
                                &mut self.caliper_dz_mm,
                                caliper_max_z,
                                &caliper_report,
                                preview_unit,
                            );

                            ui.horizontal(|ui| {
                                if ui
                                    .button("Sync / Embed into Active Project")
                                    .on_hover_text(
                                        "Copy/update this tool inside `.chip.toml` and mark dependent operations Dirty",
                                    )
                                    .clicked()
                                {
                                    let qctx = QueryContext::empty().with_tool_library(global_lib);
                                    if doc_session
                                        .execute_with_context(
                                            ProjectCommand::SyncProjectTools {
                                                tools: vec![preview_tool.clone()],
                                                overwrite_existing: true,
                                                prune_unused: false,
                                                undo_label: Some(
                                                    "Sync Tool into Project".to_string(),
                                                ),
                                            },
                                            &qctx,
                                        )
                                        .is_ok()
                                    {
                                        self.status_banner = Some(format!(
                                            "Synced T{} ('{}') into project.",
                                            preview_tool.tool_number, preview_tool.name
                                        ));
                                    }
                                }
                            });
                        },
                    );

                    // Right column: Aligned two-column collapsible property cards
                    let tool = &mut global_lib.tools[self.selected_tool_idx];
                    let pre_tool_snapshot = (!is_selected_builtin).then(|| tool.clone());
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("tool_lib_right_editor")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width((right_w - 14.0).max(340.0));

                                    if machine_ctx.is_some() {
                                        ui.horizontal(|ui| {
                                            if is_selected_builtin {
                                                badge_pill(
                                                    ui,
                                                    "Built-In (Read-Only)",
                                                    BadgeTone::Warn,
                                                );
                                            } else {
                                                badge_pill(
                                                    ui,
                                                    "My Custom Tool (Editable)",
                                                    BadgeTone::Info,
                                                );
                                            }
                                        });
                                        ui.add_space(4.0);
                                    }

                                    // 1. Tool Identity (expanded by default)
                                    section_card(
                                        ui,
                                        "tool_lib_identity_card",
                                        "Tool Identity",
                                        true,
                                        |ui| {
                                            ui.add_enabled_ui(!is_selected_builtin, |ui| {
                                                inspector_grid(ui, "tool_identity_grid", |ui| {
                                                    let name_tip = "Descriptive name for this cutting tool (shown in Toolpath Browser and G-code comments)";
                                                    grid_row(ui, "Name", Some(name_tip), |ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(&mut tool.name)
                                                                .desired_width(TOOL_COMBO_W),
                                                        )
                                                        .on_hover_text(name_tip);
                                                    });

                                                    edit_offset_number_row(
                                                        ui,
                                                        TOOL_NUMBER_LABEL,
                                                        TOOL_NUMBER_TOOLTIP,
                                                        &mut tool.tool_number,
                                                    );

                                                    grid_row(
                                                        ui,
                                                        "Native Unit",
                                                        Some(NATIVE_UNIT_TOOLTIP),
                                                        |ui| {
                                                            ui.selectable_value(
                                                                &mut tool.native_unit,
                                                                DisplayUnit::Millimeter,
                                                                "mm",
                                                            )
                                                            .on_hover_text(NATIVE_UNIT_TOOLTIP);
                                                            ui.selectable_value(
                                                                &mut tool.native_unit,
                                                                DisplayUnit::Inch,
                                                                "in",
                                                            )
                                                            .on_hover_text(NATIVE_UNIT_TOOLTIP);
                                                        },
                                                    );

                                                    let spindle_tip = "Spindle rotation direction emitted in G-code (M3 clockwise or M4 counter-clockwise)";
                                                    grid_row(
                                                        ui,
                                                        "Spindle Direction",
                                                        Some(spindle_tip),
                                                        |ui| {
                                                            ui.selectable_value(
                                                                &mut tool.spindle_direction,
                                                                SpindleDirection::Cw,
                                                                SpindleDirection::Cw.label(),
                                                            )
                                                            .on_hover_text(spindle_tip);
                                                            ui.selectable_value(
                                                                &mut tool.spindle_direction,
                                                                SpindleDirection::Ccw,
                                                                SpindleDirection::Ccw.label(),
                                                            )
                                                            .on_hover_text(spindle_tip);
                                                        },
                                                    );

                                                    let coolant_tip = "Default coolant command used when a preset or operation does not override coolant";
                                                    grid_row(
                                                        ui,
                                                        "Default Coolant",
                                                        Some(coolant_tip),
                                                        |ui| {
                                                            egui::ComboBox::from_id_salt(
                                                                "tool_default_coolant_cb",
                                                            )
                                                            .width(TOOL_COMBO_W)
                                                            .selected_text(
                                                                tool.default_coolant.label(),
                                                            )
                                                            .show_ui(ui, |ui| {
                                                                for c in CoolantMode::ALL {
                                                                    ui.selectable_value(
                                                                        &mut tool.default_coolant,
                                                                        c,
                                                                        c.label(),
                                                                    )
                                                                    .on_hover_text(coolant_tip);
                                                                }
                                                            })
                                                            .response
                                                            .on_hover_text(coolant_tip);
                                                        },
                                                    );
                                                });
                                            });
                                        },
                                    );

                                    let unit = tool.native_unit;

                                    // 2. Physical Geometry (expanded by default)
                                    section_card(
                                        ui,
                                        "tool_lib_geometry_card",
                                        "Physical Geometry",
                                        true,
                                        |ui| {
                                            match tool.validate() {
                                                Ok(()) => status_row(
                                                    ui,
                                                    StatusBadgeKind::Clean,
                                                    "Geometry Valid",
                                                ),
                                                Err(err) => status_row(
                                                    ui,
                                                    StatusBadgeKind::Error,
                                                    &err.to_string(),
                                                ),
                                            }
                                            ui.add_space(4.0);
                                            ui.add_enabled_ui(!is_selected_builtin, |ui| {
                                                show_cutter_geometry_editor(ui, tool, unit);
                                            });
                                        },
                                    );

                                    // 3. Material Cutting Presets (expanded by default)
                                    section_card(
                                        ui,
                                        "tool_lib_presets_card",
                                        "Material Cutting Presets",
                                        true,
                                        |ui| {
                                            ui.add_enabled_ui(!is_selected_builtin, |ui| {
                                                if show_presets_editor(
                                                    ui,
                                                    tool,
                                                    unit,
                                                    &mut self.selected_preset_idx,
                                                    &mut self.lock_chipload,
                                                    active_machine_max_rpm,
                                                ) {
                                                    actions.save_user_global_tools = true;
                                                }
                                            });
                                        },
                                    );

                                    // 4. Axial dZ Profile Caliper & Holder Steps (Tool B5, collapsed by default)
                                    section_card(
                                        ui,
                                        "tool_lib_profile_caliper_card",
                                        "Axial dZ Profile Caliper & Holder Steps",
                                        false,
                                        |ui| {
                                            show_tool_profile_caliper_body(
                                                ui,
                                                &mut self.caliper_dz_mm,
                                                caliper_max_z,
                                                &caliper_report,
                                                unit,
                                            );
                                        },
                                    );

                                    // 4. Controller Offsets (H / D) (collapsed by default)
                                    section_card(
                                        ui,
                                        "tool_lib_offsets_card",
                                        "Controller Offsets (H / D)",
                                        false,
                                        |ui| {
                                            ui.add_enabled_ui(!is_selected_builtin, |ui| {
                                                inspector_grid(ui, "tool_offsets_grid", |ui| {
                                                    edit_offset_number_row(
                                                        ui,
                                                        LENGTH_OFFSET_LABEL,
                                                        LENGTH_OFFSET_TOOLTIP,
                                                        &mut tool.length_offset_number,
                                                    );
                                                    edit_offset_number_row(
                                                        ui,
                                                        DIAMETER_OFFSET_LABEL,
                                                        DIAMETER_OFFSET_TOOLTIP,
                                                        &mut tool.diameter_offset_number,
                                                    );
                                                });
                                            });
                                        },
                                    );

                                    // 5. Vendor & Catalog Info (collapsed by default)
                                    section_card(
                                        ui,
                                        "tool_lib_vendor_card",
                                        "Vendor & Catalog Info",
                                        false,
                                        |ui| {
                                            ui.add_enabled_ui(!is_selected_builtin, |ui| {
                                                inspector_grid(ui, "tool_vendor_grid", |ui| {
                                                    let vendor_tip = "Optional cutter manufacturer or supplier name (e.g., Harvey Tool, Datron, Lakeshore Carbide)";
                                                    grid_row(ui, "Vendor", Some(vendor_tip), |ui| {
                                                        optional_text_edit(
                                                            ui,
                                                            &mut tool.vendor,
                                                            "Manufacturer / supplier",
                                                            TOOL_COMBO_W,
                                                        );
                                                    });

                                                    let sku_tip = "Optional manufacturer catalog SKU or part number for reordering";
                                                    grid_row(ui, "Product ID", Some(sku_tip), |ui| {
                                                        optional_text_edit(
                                                            ui,
                                                            &mut tool.product_id,
                                                            "Catalog SKU / part #",
                                                            TOOL_COMBO_W,
                                                        );
                                                    });
                                                });
                                            });
                                        },
                                    );
                                });
                        },
                    );
                    if let Some(pre_snap) = pre_tool_snapshot
                        && *tool != pre_snap
                    {
                        actions.save_user_global_tools = true;
                    }
                });
            },
            |ui| {
                modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if ui
                            .button("Close")
                            .on_hover_text("Close the Tool Library Manager")
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    },
                );
            },
        );

        self.open = keep_open && !close_clicked;
        actions
    }
}

fn allocate_unique_user_tool_id(
    global_lib: &ToolLibrary,
    builtin_ids: Option<&BTreeSet<ToolId>>,
    base_slug: &str,
) -> ToolId {
    let mut cand = ToolId(base_slug.to_string());
    let mut suffix = 2usize;
    while global_lib.tools.iter().any(|t| t.id == cand)
        || builtin_ids.is_some_and(|b| b.contains(&cand))
    {
        cand = ToolId(format!("{base_slug}_{suffix}"));
        suffix += 1;
    }
    cand
}

fn tool_matches_search(tool: &Tool, query: &str) -> bool {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    if tokens.is_empty() {
        return true;
    }
    let t_num = format!("t{}", tool.tool_number);
    let num_str = tool.tool_number.to_string();
    let name_lc = tool.name.to_ascii_lowercase();
    let kind_lc = tool.geometry.kind_label().to_ascii_lowercase();
    let summary_lc = tool.summary_label().to_ascii_lowercase();
    let vendor_lc = tool
        .vendor
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let product_lc = tool
        .product_id
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    tokens.iter().all(|tok| {
        name_lc.contains(tok)
            || t_num.contains(tok)
            || num_str.contains(tok)
            || kind_lc.contains(tok)
            || summary_lc.contains(tok)
            || vendor_lc.contains(tok)
            || product_lc.contains(tok)
    })
}

#[cfg(test)]
mod project_tools_command_tests;
#[cfg(test)]
mod tapered_visuals_tests;
#[cfg(test)]
mod tests;
