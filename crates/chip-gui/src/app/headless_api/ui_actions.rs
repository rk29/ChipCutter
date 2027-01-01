//! Headless UI-panel & modal interaction hooks on [`ChipCutterApp`].
//!
//! Each entry point focuses the exact live UI panel, inspector tab, browser section, or modal,
//! pumps a real headless `egui` frame so the rendered widgets synchronize with live app state,
//! applies the UI action with atomic Undo and cache/viewport invalidation, and pumps a post-edit
//! frame to confirm widget stability.

use std::collections::BTreeMap;

use chip_cad::{BodyId, MeshUnitKind, ModelTransform};
use chip_cam::{
    FixtureBody, FixturePlatePin, GeometrySelectionItem, ManualTabAnchor, Operation, OperationKind,
    PartPatternSpec, SetupModelTransform, SetupPartPlacement, TabPlacementMode,
};
use chip_machines::MachineDefinition;
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, ModelEntry, ModelPosePatch, ModelRole, PartPosePatch, ProjectCommand,
    SelectionEditMode, SelectionTarget, SketchEntityInsert, SwapToolChoice, ZGroundMode,
};
use chip_sketch::{SketchAnchor, SketchEntityEntry, SketchLayer, SketchTransform2D};
use chip_tools::{CuttingPreset, ProjectMaterialSelection, Tool, ToolId};

use crate::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{InspectorFocus, OperationTab, SetupTab},
};

use super::extract_outcome;

impl ChipCutterApp {
    fn pump_ui(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
        mut render: impl FnMut(&mut Self, &mut egui::Ui),
    ) {
        let next_time = ctx.input(|i| i.time).max(1.0) + 0.032;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(next_time),
                ..Default::default()
            },
            |ui| render(self, ui),
        );
        out.textures_delta.clear();
    }

    fn pump_pane(&mut self, ctx: &egui::Context, pane: WorkspacePane) {
        self.pump_ui(ctx, egui::vec2(520.0, 2200.0), |app, ui| {
            app.render_headless_single_pane(ui, pane);
        });
    }

    fn exec_ui_cmd(
        &mut self,
        ctx_aware: bool,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, String> {
        if ctx_aware {
            self.execute_project_command_with_context_headless(cmd)
        } else {
            self.execute_project_command_headless(cmd)
        }
        .map_err(|e| e.to_string())
    }

    fn run_pane_cmd(
        &mut self,
        ctx: &egui::Context,
        pane: WorkspacePane,
        ctx_aware: bool,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, String> {
        self.pump_pane(ctx, pane);
        let out = self.exec_ui_cmd(ctx_aware, cmd)?;
        self.pump_pane(ctx, pane);
        Ok(out)
    }

    fn focus_and_run_cmd(
        &mut self,
        ctx: &egui::Context,
        focus: Option<InspectorFocus>,
        ctx_aware: bool,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, String> {
        if let Some(f) = focus {
            self.set_inspector_focus(f);
        }
        self.run_pane_cmd(ctx, WorkspacePane::Inspector, ctx_aware, cmd)
    }

    fn run_setup_tab_cmd(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        tab: SetupTab,
        ctx_aware: bool,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, String> {
        if setup_idx < self.project().setups.len() {
            self.set_active_setup_idx(setup_idx);
            self.set_inspector_focus(InspectorFocus::Setup { setup_idx });
            self.set_setup_tab(tab);
        }
        self.run_pane_cmd(ctx, WorkspacePane::Inspector, ctx_aware, cmd)
    }

    fn run_op_tab_cmd(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        tab: OperationTab,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, String> {
        if let Some(setup) = self.project().setups.get(setup_idx)
            && op_idx < setup.operations.len()
        {
            self.set_active_setup_idx(setup_idx);
            self.set_inspector_focus(InspectorFocus::Operation { setup_idx, op_idx });
            self.set_operation_tab(tab);
        }
        self.run_pane_cmd(ctx, WorkspacePane::Inspector, false, cmd)
    }

    fn run_modal_cmd(
        &mut self,
        ctx: &egui::Context,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, String> {
        let prev_cam_id = self.tab_manager.active_tab().map(|t| t.id);
        let tl_id = self.open_global_tool_library_tab(None);
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 820.0),
                )),
                ..Default::default()
            },
            |ui| {
                let c = ui.ctx().clone();
                self.draw_central_workspace(ui, &c);
            },
        );
        if let Some(cam_id) = prev_cam_id {
            let _ = self.switch_to_tab(cam_id);
        }
        let res = self.exec_ui_cmd(true, cmd);
        let _ = self.tab_manager.remove_tab_by_id(tl_id);
        if let Some(cam_id) = prev_cam_id {
            let _ = self.switch_to_tab(cam_id);
        }
        self.close_all_modals();
        res
    }

    fn run_sketch_cmd(
        &mut self,
        ctx: &egui::Context,
        sketch_idx: Option<usize>,
        cmd: ProjectCommand,
    ) -> Result<(), String> {
        let focus = sketch_idx
            .filter(|&i| i < self.project().sketches.len())
            .map(|sketch_idx| InspectorFocus::Sketch { sketch_idx });
        self.focus_and_run_cmd(ctx, focus, true, cmd).map(|_| ())
    }

    // ── Lifecycle UI Actions (CamBrowser & Setup Inspector) ──────────────────────────────────────

    /// Reorders an operation inside `setup_idx` via the CAM Browser and pumps a post-edit frame.
    pub fn reorder_operation_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::ReorderOperation {
            setup_idx,
            from_idx,
            to_slot,
        };
        self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, false, cmd)
            .map(|_| ())
    }

    /// Renames `setup_idx` via the Setup Inspector and pumps a post-edit frame.
    pub fn rename_setup_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        name: String,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::RenameSetup { setup_idx, name };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Wcs, false, cmd)
            .map(|_| ())
    }

    /// Attempts to delete `setup_idx` via the CAM Browser delete action.
    pub fn remove_setup_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::RemoveSetup { setup_idx };
        self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, false, cmd)
            .map(|_| ())
    }

    /// Adds a new operation in `setup_idx` via the CAM Browser / toolbar action and returns its index.
    #[allow(clippy::too_many_arguments)]
    pub fn add_operation_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        kind: OperationKind,
        adaptive_2d: bool,
        name: Option<String>,
        explicit_id: Option<String>,
        tool_id: Option<ToolId>,
    ) -> Result<usize, String> {
        let cmd = ProjectCommand::AddOperation {
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library: None,
            explicit_id,
            tool_id,
        };
        match self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, false, cmd)? {
            CommandOutcome::OperationAdded { op_idx, .. } => Ok(op_idx),
            _ => Ok(self
                .project()
                .setups
                .get(setup_idx)
                .map_or(0, |s| s.operations.len().saturating_sub(1))),
        }
    }

    // ── Setup Config, Keep-Outs, & Operation Inspector UI Actions ────────────────────────────────

    /// Sets setup target solid bodies via the Setup Inspector WCS/Model tab.
    pub fn set_setup_target_bodies_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        target_bodies: Vec<BodyId>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetSetupTargetBodies {
            setup_idx,
            target_bodies,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Wcs, false, cmd)
            .map(|_| ())
    }

    /// Sets a setup's active post-processor profile via the Setup Inspector / Post selector.
    pub fn set_setup_post_profile_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        post_profile: String,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetSetupPostProfile {
            setup_idx,
            post_profile,
            post_profile_file: None,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Wcs, false, cmd)
            .map(|_| ())
    }

    /// Sets a setup's stock carryover source via the Setup Inspector Stock tab.
    pub fn set_setup_carryover_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        carryover_from_setup_id: Option<String>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetSetupCarryover {
            setup_idx,
            carryover_from_setup_id,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Stock, false, cmd)
            .map(|_| ())
    }

    /// Adds a shared keep-out region via the Project Browser / Keep-Out Inspector and returns its ID.
    #[allow(clippy::too_many_arguments)]
    pub fn add_shared_keepout_ui_headless(
        &mut self,
        ctx: &egui::Context,
        id: Option<String>,
        name: Option<String>,
        selections: Vec<GeometrySelectionItem>,
        radial_clearance_mm: Option<f64>,
        axial_clearance_mm: Option<f64>,
    ) -> Result<String, String> {
        let cmd = ProjectCommand::AddSharedKeepOut {
            id,
            name,
            selections,
            fixture_ids: Vec::new(),
            radial_clearance: radial_clearance_mm.map(ParamLength::from_mm),
            axial_clearance: axial_clearance_mm.map(ParamLength::from_mm),
            suppressed: false,
            insert_at: None,
            link_to_op: None,
        };
        let out = self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, false, cmd)?;
        extract_outcome!(out, CommandOutcome::SharedKeepOutAdded { region_id, .. } => region_id, "AddSharedKeepOut")
    }

    /// Updates a shared keep-out region's clearance or suppression via the Keep-Out Inspector.
    pub fn update_shared_keepout_ui_headless(
        &mut self,
        ctx: &egui::Context,
        region_id: String,
        radial_clearance_mm: Option<f64>,
        suppressed: Option<bool>,
    ) -> Result<(), String> {
        let focus = self
            .project()
            .avoid_regions
            .iter()
            .position(|r| r.id == region_id)
            .map(|region_idx| InspectorFocus::KeepOutRegion { region_idx });
        let cmd = ProjectCommand::UpdateSharedKeepOut {
            region_id,
            name: None,
            selections: None,
            fixture_ids: None,
            radial_clearance: radial_clearance_mm.map(|v| Some(ParamLength::from_mm(v))),
            axial_clearance: None,
            suppressed,
        };
        self.focus_and_run_cmd(ctx, focus, false, cmd).map(|_| ())
    }

    /// Links or unlinks a shared keep-out region on an operation via the Operation Geometry Inspector.
    pub fn set_operation_keepout_link_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
        linked: bool,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetOperationKeepOutLink {
            setup_idx,
            op_idx,
            region_id,
            linked,
        };
        self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Geometry, cmd)
            .map(|_| ())
    }

    /// Removes a shared keep-out region via the CAM Browser / Keep-Out Inspector.
    pub fn remove_shared_keepout_ui_headless(
        &mut self,
        ctx: &egui::Context,
        region_id: String,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::RemoveSharedKeepOut { region_id };
        self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, false, cmd)
            .map(|_| ())
    }

    /// Applies a shared keep-out region across all operations in `setup_idx` via the Setup Inspector.
    pub fn set_setup_keepout_all_ops_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        region_id: String,
        linked: bool,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetSetupKeepOutForAllOps {
            setup_idx,
            region_id: Some(region_id),
            linked,
            avoid_all_fixtures: None,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)
            .map(|_| ())
    }

    /// Promotes an operation's local keep-out selections into a shared keep-out via the Operation
    /// Geometry Inspector, returning the new region ID.
    pub fn promote_local_keepout_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        name: Option<String>,
    ) -> Result<String, String> {
        let cmd = ProjectCommand::PromoteLocalKeepOutToShared {
            setup_idx,
            op_idx,
            name,
        };
        let out = self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Geometry, cmd)?;
        extract_outcome!(out, CommandOutcome::LocalKeepOutPromotedToShared { region_id, .. } => region_id, "PromoteLocalKeepOutToShared")
    }

    /// Detaches a linked shared keep-out back to local selections via the Operation Geometry Inspector.
    pub fn detach_shared_keepout_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::DetachSharedKeepOutToLocal {
            setup_idx,
            op_idx,
            region_id,
        };
        self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Geometry, cmd)
            .map(|_| ())
    }

    /// Applies an operation configuration edit via the Operation Passes Inspector.
    pub fn update_operation_config_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        operation: Operation,
        undo_label: Option<String>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(operation),
            undo_label,
            embed_tools: Vec::new(),
        };
        self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Passes, cmd)
            .map(|_| ())
    }

    /// Assigns a cutter to an operation via the Operation Tool Inspector.
    pub fn assign_operation_tool_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        tool: Tool,
    ) -> Result<(ToolId, String), String> {
        let cmd = ProjectCommand::AssignOperationTool {
            setup_idx,
            op_idx,
            tool,
            preset_id: None,
            clear_feed_overrides: false,
        };
        let out = self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Tool, cmd)?;
        extract_outcome!(out, CommandOutcome::OperationToolAssigned { tool_id, preset_id, .. } => (tool_id, preset_id), "AssignOperationTool")
    }

    /// Replaces/edits an operation's machining geometry selections via the Operation Geometry Inspector.
    pub fn set_operation_selections_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        target: SelectionTarget,
        mode: SelectionEditMode,
        items: Vec<GeometrySelectionItem>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetOperationSelections {
            setup_idx,
            op_idx,
            target,
            mode,
            items,
        };
        self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Geometry, cmd)
            .map(|_| ())
    }

    /// Configures holding tabs (including manual anchors) via the Operation Passes Inspector.
    pub fn set_operation_holding_tabs_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        op_idx: usize,
        enabled: Option<bool>,
        placement: Option<TabPlacementMode>,
        manual_anchors: Option<Vec<ManualTabAnchor>>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetOperationHoldingTabs {
            setup_idx,
            op_idx,
            enabled,
            placement,
            manual_anchors,
            undo_label: Some("Place Manual Holding Tab".to_string()),
        };
        self.run_op_tab_cmd(ctx, setup_idx, op_idx, OperationTab::Passes, cmd)
            .map(|_| ())
    }

    // ── Workholding & Placement UI Actions (Setup Fixtures / WCS / Placement Inspector) ──────────

    /// Updates a workholding fixture via the Setup Fixtures Inspector.
    pub fn update_fixture_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        fixture_idx: usize,
        fixture: FixtureBody,
    ) -> Result<(), String> {
        self.set_selected_fixture_idx(Some(fixture_idx));
        let cmd = ProjectCommand::UpdateFixture {
            setup_idx,
            fixture_idx,
            fixture: Box::new(fixture),
            undo_label: None,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)
            .map(|_| ())
    }

    /// Removes a workholding fixture via the Setup Fixtures Inspector.
    pub fn remove_fixture_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        fixture_idx: usize,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::RemoveFixture {
            setup_idx,
            fixture_idx,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)
            .map(|_| ())
    }

    /// Duplicates a workholding fixture via the Setup Fixtures Inspector.
    pub fn duplicate_fixture_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        fixture_idx: usize,
    ) -> Result<(usize, String), String> {
        let cmd = ProjectCommand::DuplicateFixture {
            setup_idx,
            fixture_idx,
        };
        let out = self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)?;
        extract_outcome!(out, CommandOutcome::FixtureDuplicated { new_idx, new_fixture_id, .. } => (new_idx, new_fixture_id), "DuplicateFixture")
    }

    /// Reorders a workholding fixture via the Setup Fixtures Inspector.
    pub fn reorder_fixture_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::ReorderFixture {
            setup_idx,
            from_idx,
            to_slot,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)
            .map(|_| ())
    }

    /// Updates a dowel pin on a modular fixture plate via the Setup Fixtures Inspector.
    pub fn update_plate_pin_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        fixture_idx: usize,
        pin_idx: usize,
        pin: FixturePlatePin,
        snap_to_nearest_valid: bool,
    ) -> Result<(), String> {
        self.set_selected_fixture_idx(Some(fixture_idx));
        let cmd = ProjectCommand::UpdatePlateDowelPin {
            setup_idx,
            fixture_idx,
            pin_idx,
            pin,
            snap_to_nearest_valid,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)
            .map(|_| ())
    }

    /// Removes hardware (pin or clamp) from a modular fixture plate via the Setup Fixtures Inspector.
    pub fn remove_plate_hardware_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        fixture_idx: usize,
        hardware_id: String,
    ) -> Result<(), String> {
        self.set_selected_fixture_idx(Some(fixture_idx));
        let cmd = ProjectCommand::RemovePlateHardware {
            setup_idx,
            fixture_idx,
            hardware_id,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Fixtures, false, cmd)
            .map(|_| ())
    }

    /// Updates a setup part placement (including mirror/patch/grounding) via the Setup WCS Inspector.
    #[allow(clippy::too_many_arguments)]
    pub fn set_setup_part_placement_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        model_id: String,
        body_index: Option<u32>,
        instance_id: Option<String>,
        transform: Option<SetupModelTransform>,
        patch: Option<PartPosePatch>,
        mirror_x: Option<bool>,
        mirror_y: Option<bool>,
        included: Option<bool>,
        z_ground: Option<ZGroundMode>,
    ) -> Result<SetupPartPlacement, String> {
        let cmd = ProjectCommand::SetSetupPartPlacement {
            setup_idx,
            model_id,
            body_index,
            instance_id,
            transform,
            patch,
            mirror_x,
            mirror_y,
            included,
            z_ground,
            undo_label: None,
        };
        let out = self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Wcs, true, cmd)?;
        extract_outcome!(out, CommandOutcome::SetupPartPlacementUpdated { placement, .. } => placement, "SetSetupPartPlacement")
    }

    /// Applies a setup model pose patch via the Setup WCS Inspector.
    pub fn set_setup_model_pose_patch_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        patch: ModelPosePatch,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SetSetupModelPose {
            setup_idx,
            transform: None,
            patch: Some(patch),
            undo_label: None,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Wcs, true, cmd)
            .map(|_| ())
    }

    /// Applies one or more part pattern specs via the Setup WCS/Placement Inspector.
    pub fn apply_part_patterns_ui_headless(
        &mut self,
        ctx: &egui::Context,
        setup_idx: usize,
        specs: Vec<PartPatternSpec>,
        undo_label: Option<String>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::ApplyPartPattern {
            setup_idx,
            specs,
            undo_label,
        };
        self.run_setup_tab_cmd(ctx, setup_idx, SetupTab::Wcs, true, cmd)
            .map(|_| ())
    }

    // ── Project Properties, Tool Library, & 2D Sketch UI Actions ─────────────────────────────────

    /// Updates project properties via the Project Properties Inspector/Modal.
    #[allow(clippy::too_many_arguments)]
    pub fn update_project_properties_ui_headless(
        &mut self,
        ctx: &egui::Context,
        name: Option<String>,
        display_units: Option<DisplayUnit>,
        workpiece_material: Option<ProjectMaterialSelection>,
        machine_id: Option<String>,
        machine_definition: Option<Box<MachineDefinition>>,
        sync_setups: bool,
        apply_matching_presets: bool,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::UpdateProjectProperties {
            name,
            display_units,
            workpiece_material,
            machine_id,
            machine_file: None,
            machine_definition,
            sync_setups,
            apply_matching_presets,
            undo_label: Some("Update Project Properties".to_string()),
            undo_coalesce_key: None,
        };
        self.focus_and_run_cmd(ctx, Some(InspectorFocus::Project), true, cmd)
            .map(|_| ())
    }

    /// Switches workpiece material and applies matching cutting presets via the Project Properties panel.
    pub fn apply_matching_material_presets_ui_headless(
        &mut self,
        ctx: &egui::Context,
        workpiece_material: Option<ProjectMaterialSelection>,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::ApplyMatchingMaterialPresets {
            workpiece_material,
            undo_label: Some("Apply Matching Material Presets".to_string()),
        };
        self.focus_and_run_cmd(ctx, Some(InspectorFocus::Project), true, cmd)
            .map(|_| ())
    }

    /// Swaps the active project machine and reconciles tool assignments via the Project Properties panel.
    pub fn swap_project_machine_ui_headless(
        &mut self,
        ctx: &egui::Context,
        target_machine_id: String,
        target_machine_definition: Option<Box<MachineDefinition>>,
        sync_setups: bool,
        choices: BTreeMap<ToolId, SwapToolChoice>,
        prune_unused: bool,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SwapProjectMachine {
            target_machine_id,
            target_machine_file: None,
            target_machine_definition,
            sync_setups,
            choices,
            prune_unused,
            undo_label: Some("Swap Project Machine".to_string()),
        };
        self.focus_and_run_cmd(ctx, Some(InspectorFocus::Project), true, cmd)
            .map(|_| ())
    }

    /// Adds a tool to the project tool library via the Tool Library modal.
    pub fn add_project_tool_ui_headless(
        &mut self,
        ctx: &egui::Context,
        tool: Tool,
    ) -> Result<ToolId, String> {
        let out = self.run_modal_cmd(
            ctx,
            ProjectCommand::AddProjectTool {
                tool: Box::new(tool),
                undo_label: Some("Add Project Tool".to_string()),
            },
        )?;
        extract_outcome!(out, CommandOutcome::ProjectToolAdded { tool_id, .. } => tool_id, "AddProjectTool")
    }

    /// Updates a project tool via the Project Tool Inspector / Tool Library modal.
    pub fn update_project_tool_ui_headless(
        &mut self,
        ctx: &egui::Context,
        tool_id: ToolId,
        tool: Tool,
    ) -> Result<(), String> {
        let focus = self
            .project()
            .tools
            .iter()
            .position(|t| t.id == tool_id)
            .map(|tool_idx| InspectorFocus::ProjectTool { tool_idx });
        let cmd = ProjectCommand::UpdateProjectTool {
            tool_id,
            tool: Box::new(tool),
            undo_label: Some("Update Project Tool".to_string()),
            undo_coalesce_key: None,
        };
        self.focus_and_run_cmd(ctx, focus, true, cmd).map(|_| ())
    }

    /// Synchronizes global tools into the project tool library via the Tool Library modal.
    pub fn sync_project_tools_ui_headless(
        &mut self,
        ctx: &egui::Context,
        tools: Vec<Tool>,
        overwrite_existing: bool,
        prune_unused: bool,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::SyncProjectTools {
            tools,
            overwrite_existing,
            prune_unused,
            undo_label: Some("Sync Project Tools".to_string()),
        };
        self.run_modal_cmd(ctx, cmd).map(|_| ())
    }

    /// Removes a tool from the project tool library via the Tool Library modal.
    pub fn remove_project_tool_ui_headless(
        &mut self,
        ctx: &egui::Context,
        tool_id: ToolId,
        force: bool,
    ) -> Result<(), String> {
        self.run_modal_cmd(ctx, ProjectCommand::RemoveProjectTool { tool_id, force })
            .map(|_| ())
    }

    /// Prunes unused tools from the project tool library via the Tool Library modal.
    pub fn prune_unused_project_tools_ui_headless(
        &mut self,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.run_modal_cmd(
            ctx,
            ProjectCommand::PruneUnusedProjectTools {
                undo_label: Some("Prune Unused Tools".to_string()),
            },
        )
        .map(|_| ())
    }

    /// Upserts a cutting preset on a project tool via the Tool Library modal.
    pub fn upsert_project_tool_preset_ui_headless(
        &mut self,
        ctx: &egui::Context,
        tool_id: ToolId,
        preset: CuttingPreset,
    ) -> Result<(), String> {
        let cmd = ProjectCommand::UpsertProjectToolPreset {
            tool_id,
            preset: Box::new(preset),
            undo_label: Some("Upsert Cutting Preset".to_string()),
        };
        self.run_modal_cmd(ctx, cmd).map(|_| ())
    }

    /// Adds a 2D sketch layer (optionally with an initial 2D transform) via the CAM Browser /
    /// Vector Import UI and returns `(sketch_idx, sketch_id)`.
    pub fn add_sketch_ui_headless(
        &mut self,
        ctx: &egui::Context,
        sketch: SketchLayer,
        initial_transform: Option<SketchTransform2D>,
    ) -> Result<(usize, String), String> {
        let cmd = ProjectCommand::AddSketch {
            sketch: Box::new(sketch),
            initial_transform,
            undo_label: Some("Add Sketch".to_string()),
        };
        let out = self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, true, cmd)?;
        extract_outcome!(out, CommandOutcome::SketchAdded { sketch_idx, sketch_id, .. } => (sketch_idx, sketch_id), "AddSketch")
    }

    /// Appends a typed sketch entity entry to `sketch_idx` via the Sketch Inspector.
    pub fn add_sketch_entity_entry_ui_headless(
        &mut self,
        ctx: &egui::Context,
        sketch_idx: usize,
        entry: SketchEntityEntry,
    ) -> Result<(), String> {
        self.run_sketch_cmd(
            ctx,
            Some(sketch_idx),
            ProjectCommand::AddSketchEntity {
                sketch_idx,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(entry),
                },
                undo_label: Some("Add Sketch Entity".to_string()),
            },
        )
    }

    /// Translates `entity_idx` inside `sketch_idx` via the Sketch Inspector.
    pub fn move_sketch_entity_idx_ui_headless(
        &mut self,
        ctx: &egui::Context,
        sketch_idx: usize,
        entity_idx: usize,
        dx: f64,
        dy: f64,
    ) -> Result<(), String> {
        self.run_sketch_cmd(
            ctx,
            Some(sketch_idx),
            ProjectCommand::MoveSketchEntity {
                sketch_idx,
                entity_idx,
                dx,
                dy,
                undo_label: Some("Move Sketch Entity".to_string()),
                undo_coalesce_key: None,
            },
        )
    }

    /// Updates sketch metadata (name, visibility, cut depth, or planar anchor) via the Sketch Inspector.
    #[allow(clippy::too_many_arguments)]
    pub fn update_sketch_metadata_ui_headless(
        &mut self,
        ctx: &egui::Context,
        sketch_idx: usize,
        name: Option<String>,
        visible: Option<bool>,
        cut_depth_default: Option<ParamLength>,
        anchor: Option<SketchAnchor>,
    ) -> Result<(), String> {
        self.run_sketch_cmd(
            ctx,
            Some(sketch_idx),
            ProjectCommand::UpdateSketchMetadata {
                sketch_idx,
                name,
                visible,
                cut_depth_default,
                anchor,
                undo_label: Some("Update Sketch Metadata".to_string()),
                undo_coalesce_key: None,
            },
        )
    }

    /// Transforms an entire sketch layer via the Sketch Inspector Transform card.
    pub fn transform_sketch_layer_ui_headless(
        &mut self,
        ctx: &egui::Context,
        sketch_idx: usize,
        transform: SketchTransform2D,
    ) -> Result<(), String> {
        self.run_sketch_cmd(
            ctx,
            Some(sketch_idx),
            ProjectCommand::TransformSketchLayer {
                sketch_idx,
                transform,
                undo_label: Some("Transform Sketch Layer".to_string()),
            },
        )
    }

    /// Rebuilds sketch regions via the Sketch Inspector Rebuild action.
    pub fn rebuild_sketches_ui_headless(
        &mut self,
        ctx: &egui::Context,
        sketch_idx: Option<usize>,
    ) -> Result<(), String> {
        self.run_sketch_cmd(
            ctx,
            sketch_idx,
            ProjectCommand::RebuildSketches {
                sketch_idx,
                undo_label: Some("Rebuild Sketches".to_string()),
            },
        )
    }

    // ── CAD Model Management UI Actions (CamBrowser & Model Inspector) ───────────────────────────

    /// Adds a model entry via the CAM Browser Models section and returns `(model_id, model_count)`.
    pub fn add_model_entry_ui_headless(
        &mut self,
        ctx: &egui::Context,
        entry: ModelEntry,
        explicit_id: Option<String>,
        upsert: bool,
    ) -> Result<(String, usize), String> {
        let cmd = ProjectCommand::AddModel {
            entry,
            explicit_id,
            insert_at: None,
            upsert,
            record_undo: true,
            undo_label: Some("Add Model".to_string()),
        };
        let out = self.run_pane_cmd(ctx, WorkspacePane::CamBrowser, false, cmd)?;
        extract_outcome!(out, CommandOutcome::ModelAdded { model_id, model_count, .. } => (model_id, model_count), "AddModel")
    }

    /// Removes a model entry by ID via the CAM Browser Models section.
    pub fn remove_model_ui_headless(
        &mut self,
        ctx: &egui::Context,
        model_id: String,
    ) -> Result<(String, usize), String> {
        let out = self.run_pane_cmd(
            ctx,
            WorkspacePane::CamBrowser,
            false,
            ProjectCommand::RemoveModel { model_id },
        )?;
        extract_outcome!(out, CommandOutcome::ModelRemoved { model_id, remaining_models, .. } => (model_id, remaining_models), "RemoveModel")
    }

    /// Transforms a model entry via the Model Inspector.
    pub fn transform_model_ui_headless(
        &mut self,
        ctx: &egui::Context,
        model_idx: usize,
        transform: ModelTransform,
    ) -> Result<(), String> {
        let focus = (model_idx < self.project().models.len())
            .then_some(InspectorFocus::Model { model_idx });
        let cmd = ProjectCommand::TransformModel {
            model_idx,
            transform,
            undo_label: Some("Transform Model".to_string()),
        };
        self.focus_and_run_cmd(ctx, focus, false, cmd).map(|_| ())
    }

    /// Updates a model entry's role or unit override via the Model Inspector.
    pub fn update_model_metadata_ui_headless(
        &mut self,
        ctx: &egui::Context,
        model_idx: usize,
        role: Option<ModelRole>,
        unit_override: Option<Option<MeshUnitKind>>,
    ) -> Result<bool, String> {
        let focus = (model_idx < self.project().models.len())
            .then_some(InspectorFocus::Model { model_idx });
        let cmd = ProjectCommand::UpdateModelMetadata {
            model_idx,
            role,
            unit_override,
            undo_label: Some("Update Model Metadata".to_string()),
        };
        let out = self.focus_and_run_cmd(ctx, focus, false, cmd)?;
        extract_outcome!(out, CommandOutcome::ModelMetadataUpdated { changed, .. } => changed, "UpdateModelMetadata")
    }
}
