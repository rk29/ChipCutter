//! Transactional [`ProjectCommand`] dispatch router (`chip-project`).
//!
//! Extracted from `commands/mod.rs` so the command catalog and dispatch table each stay compact
//! and easy to review as the command set grows.

use crate::{
    commands::{
        CommandError, CommandOutcome, ProjectCommand, keepout, models, op_config, op_lifecycle,
        placement, project_tools, setup_config, setup_lifecycle, sketches, workholding,
    },
    document::ProjectDocument,
    history::UndoHistory,
    query::QueryContext,
};

/// Validates and dispatches `cmd` transactionally against `doc`, `history`, and `ctx`.
#[allow(clippy::too_many_lines)]
pub(crate) fn execute_project_command(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    cmd: ProjectCommand,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    match cmd {
        // Setup Lifecycle
        ProjectCommand::AddSetup {
            name,
            work_offset,
            explicit_id,
            post_profile,
            post_profile_file,
        } => setup_lifecycle::handle_add_setup(
            doc,
            history,
            name,
            work_offset,
            explicit_id,
            post_profile,
            post_profile_file,
        ),
        ProjectCommand::DuplicateSetup { setup_idx, name } => {
            setup_lifecycle::handle_duplicate_setup(doc, history, setup_idx, name)
        }
        ProjectCommand::RemoveSetup { setup_idx } => {
            setup_lifecycle::handle_remove_setup(doc, history, setup_idx)
        }
        ProjectCommand::ReorderSetup { from_idx, to_slot } => {
            setup_lifecycle::handle_reorder_setup(doc, history, from_idx, to_slot)
        }
        ProjectCommand::RenameSetup { setup_idx, name } => {
            setup_lifecycle::handle_rename_setup(doc, history, setup_idx, name)
        }

        // Operation Lifecycle
        ProjectCommand::AddOperation {
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library,
            explicit_id,
            tool_id,
        } => op_lifecycle::handle_add_operation(
            doc,
            history,
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library,
            explicit_id,
            tool_id,
        ),
        ProjectCommand::DuplicateOperation {
            setup_idx,
            op_idx,
            name,
        } => op_lifecycle::handle_duplicate_operation(doc, history, setup_idx, op_idx, name),
        ProjectCommand::RemoveOperation { setup_idx, op_idx } => {
            op_lifecycle::handle_remove_operation(doc, history, setup_idx, op_idx)
        }
        ProjectCommand::ReorderOperation {
            setup_idx,
            from_idx,
            to_slot,
        } => op_lifecycle::handle_reorder_operation(doc, history, setup_idx, from_idx, to_slot),
        ProjectCommand::SetOperationSuppressed {
            setup_idx,
            op_idx,
            suppressed,
        } => op_lifecycle::handle_set_operation_suppressed(
            doc, history, setup_idx, op_idx, suppressed,
        ),
        ProjectCommand::SetOperationBottomHeightWcs {
            setup_idx,
            op_idx,
            z_wcs,
        } => op_lifecycle::handle_set_operation_bottom_height_wcs(
            doc, history, setup_idx, op_idx, z_wcs,
        ),

        // D1: Setup Configuration
        ProjectCommand::ConfigureSetupStock {
            setup_idx,
            stock,
            stock_transform,
        } => setup_config::handle_configure_setup_stock(
            doc,
            history,
            setup_idx,
            stock,
            stock_transform,
        ),
        ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot,
            wcs,
            heights,
            emit_probe_datum_macro,
        } => setup_config::handle_configure_setup_wcs(
            doc,
            history,
            setup_idx,
            wcs_slot,
            wcs.map(|b| *b),
            heights,
            emit_probe_datum_macro,
        ),
        ProjectCommand::ConfigureSetupRotary { setup_idx, rotary } => {
            setup_config::handle_configure_setup_rotary(doc, history, setup_idx, rotary)
        }
        ProjectCommand::SetSetupPostProfile {
            setup_idx,
            post_profile,
            post_profile_file,
        } => setup_config::handle_set_setup_post_profile(
            doc,
            history,
            setup_idx,
            post_profile,
            post_profile_file,
        ),
        ProjectCommand::SetSetupTargetBodies {
            setup_idx,
            target_bodies,
        } => setup_config::handle_set_setup_target_bodies(doc, history, setup_idx, target_bodies),
        ProjectCommand::SetSetupCarryover {
            setup_idx,
            carryover_from_setup_id,
        } => setup_config::handle_set_setup_carryover(
            doc,
            history,
            setup_idx,
            carryover_from_setup_id,
        ),

        // D3: Keep-Out / Shared Avoid Regions
        ProjectCommand::AddSharedKeepOut {
            id,
            name,
            selections,
            fixture_ids,
            radial_clearance,
            axial_clearance,
            suppressed,
            insert_at,
            link_to_op,
        } => keepout::handle_add_shared_keepout(
            doc,
            history,
            keepout::AddKeepOutArgs {
                id,
                name,
                selections,
                fixture_ids,
                radial_clearance,
                axial_clearance,
                suppressed,
                insert_at,
                link_to_op,
            },
        ),
        ProjectCommand::UpdateSharedKeepOut {
            region_id,
            name,
            selections,
            fixture_ids,
            radial_clearance,
            axial_clearance,
            suppressed,
        } => keepout::handle_update_shared_keepout(
            doc,
            history,
            keepout::UpdateKeepOutArgs {
                region_id,
                name,
                selections,
                fixture_ids,
                radial_clearance,
                axial_clearance,
                suppressed,
            },
        ),
        ProjectCommand::RemoveSharedKeepOut { region_id } => {
            keepout::handle_remove_shared_keepout(doc, history, region_id)
        }
        ProjectCommand::ReorderSharedKeepOut { from_idx, to_slot } => {
            keepout::handle_reorder_shared_keepout(doc, history, from_idx, to_slot)
        }
        ProjectCommand::SetOperationKeepOutLink {
            setup_idx,
            op_idx,
            region_id,
            linked,
        } => keepout::handle_set_operation_keepout_link(
            doc, history, setup_idx, op_idx, region_id, linked,
        ),
        ProjectCommand::SetSetupKeepOutForAllOps {
            setup_idx,
            region_id,
            linked,
            avoid_all_fixtures,
        } => keepout::handle_set_setup_keepout_for_all_ops(
            doc,
            history,
            setup_idx,
            region_id,
            linked,
            avoid_all_fixtures,
        ),
        ProjectCommand::PromoteLocalKeepOutToShared {
            setup_idx,
            op_idx,
            name,
        } => keepout::handle_promote_local_keepout_to_shared(doc, history, setup_idx, op_idx, name),
        ProjectCommand::DetachSharedKeepOutToLocal {
            setup_idx,
            op_idx,
            region_id,
        } => keepout::handle_detach_shared_keepout_to_local(
            doc, history, setup_idx, op_idx, region_id,
        ),

        // D2: Operation Configuration, Selections, Holding Tabs, & Advisor Fixes
        ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation,
            undo_label,
            embed_tools,
        } => op_config::handle_update_operation_config(
            doc,
            history,
            setup_idx,
            op_idx,
            *operation,
            undo_label,
            embed_tools,
        ),
        ProjectCommand::AssignOperationTool {
            setup_idx,
            op_idx,
            tool,
            preset_id,
            clear_feed_overrides,
        } => op_config::handle_assign_operation_tool(
            doc,
            history,
            setup_idx,
            op_idx,
            tool,
            preset_id,
            clear_feed_overrides,
        ),
        ProjectCommand::SetOperationSelections {
            setup_idx,
            op_idx,
            target,
            mode,
            items,
        } => op_config::handle_set_operation_selections(
            doc, history, setup_idx, op_idx, target, mode, items,
        ),
        ProjectCommand::SetOperationHoldingTabs {
            setup_idx,
            op_idx,
            enabled,
            placement,
            manual_anchors,
            undo_label,
        } => op_config::handle_set_operation_holding_tabs(
            doc,
            history,
            setup_idx,
            op_idx,
            enabled,
            placement,
            manual_anchors,
            undo_label,
        ),
        ProjectCommand::ApplyMachinabilityFix {
            setup_idx,
            op_idx,
            fix,
        } => op_config::handle_apply_machinability_fix(doc, history, setup_idx, op_idx, fix),
        ProjectCommand::MaterializeOperationDerivedPreset {
            setup_idx,
            op_idx,
            tool_fallback,
            max_spindle_rpm,
        } => op_config::handle_materialize_operation_derived_preset(
            doc,
            history,
            setup_idx,
            op_idx,
            tool_fallback,
            max_spindle_rpm,
        ),

        // D4: Workholding Fixtures, Modular Fixture-Plate Hardware, & Wizards
        ProjectCommand::AddFixture {
            setup_idx,
            fixture,
            register_fixture_model,
            undo_label,
        } => workholding::handle_add_fixture(
            doc,
            history,
            setup_idx,
            *fixture,
            register_fixture_model,
            undo_label,
        ),
        ProjectCommand::UpdateFixture {
            setup_idx,
            fixture_idx,
            fixture,
            undo_label,
        } => workholding::handle_update_fixture(
            doc,
            history,
            setup_idx,
            fixture_idx,
            *fixture,
            undo_label,
        ),
        ProjectCommand::ReplaceSetupFixtures {
            setup_idx,
            fixtures,
            undo_label,
        } => workholding::handle_replace_setup_fixtures(
            doc, history, setup_idx, fixtures, undo_label,
        ),
        ProjectCommand::RemoveFixture {
            setup_idx,
            fixture_idx,
        } => workholding::handle_remove_fixture(doc, history, setup_idx, fixture_idx),
        ProjectCommand::DuplicateFixture {
            setup_idx,
            fixture_idx,
        } => workholding::handle_duplicate_fixture(doc, history, setup_idx, fixture_idx),
        ProjectCommand::ReorderFixture {
            setup_idx,
            from_idx,
            to_slot,
        } => workholding::handle_reorder_fixture(doc, history, setup_idx, from_idx, to_slot),
        ProjectCommand::SetSetupAutoAvoidFixtures { setup_idx, enabled } => {
            workholding::handle_set_setup_auto_avoid_fixtures(doc, history, setup_idx, enabled)
        }
        ProjectCommand::AddPlateDowelPin {
            setup_idx,
            fixture_idx,
            pin,
            snap_to_nearest_valid,
        } => workholding::handle_add_plate_dowel_pin(
            doc,
            history,
            setup_idx,
            fixture_idx,
            pin,
            snap_to_nearest_valid,
        ),
        ProjectCommand::UpdatePlateDowelPin {
            setup_idx,
            fixture_idx,
            pin_idx,
            pin,
            snap_to_nearest_valid,
        } => workholding::handle_update_plate_dowel_pin(
            doc,
            history,
            setup_idx,
            fixture_idx,
            pin_idx,
            pin,
            snap_to_nearest_valid,
        ),
        ProjectCommand::AddPlateClamp {
            setup_idx,
            fixture_idx,
            clamp,
            snap_to_nearest_valid,
        } => workholding::handle_add_plate_clamp(
            doc,
            history,
            setup_idx,
            fixture_idx,
            clamp,
            snap_to_nearest_valid,
        ),
        ProjectCommand::UpdatePlateClamp {
            setup_idx,
            fixture_idx,
            clamp_idx,
            clamp,
            snap_to_nearest_valid,
        } => workholding::handle_update_plate_clamp(
            doc,
            history,
            setup_idx,
            fixture_idx,
            clamp_idx,
            clamp,
            snap_to_nearest_valid,
        ),
        ProjectCommand::RemovePlateHardware {
            setup_idx,
            fixture_idx,
            hardware_id,
        } => workholding::handle_remove_plate_hardware(
            doc,
            history,
            setup_idx,
            fixture_idx,
            hardware_id,
        ),
        ProjectCommand::ApplyFlipJigWizard { setup_idx, config } => {
            workholding::handle_apply_flip_jig_wizard(doc, history, setup_idx, *config, ctx)
        }
        ProjectCommand::ApplySoftJawWizard { setup_idx, config } => {
            workholding::handle_apply_soft_jaw_wizard(doc, history, setup_idx, *config, ctx)
        }
        ProjectCommand::ApplyFixturePlateWizard { setup_idx, config } => {
            workholding::handle_apply_fixture_plate_wizard(doc, history, setup_idx, *config, ctx)
        }

        // D5: Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting
        ProjectCommand::SetSetupModelPose {
            setup_idx,
            transform,
            patch,
            undo_label,
        } => placement::handle_set_setup_model_pose(
            doc, history, setup_idx, transform, patch, undo_label, ctx,
        ),
        ProjectCommand::SetSetupPartPlacement {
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
            undo_label,
        } => placement::handle_set_setup_part_placement(
            doc,
            history,
            placement::SetPartPlacementArgs {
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
                undo_label,
            },
            ctx,
        ),
        ProjectCommand::ReplaceSetupPartPlacements {
            setup_idx,
            placements,
            undo_label,
        } => placement::handle_replace_setup_part_placements(
            doc, history, setup_idx, placements, undo_label,
        ),
        ProjectCommand::ArrangeSetupParts { setup_idx, options } => {
            placement::handle_arrange_setup_parts(doc, history, setup_idx, options, ctx)
        }
        ProjectCommand::AlignSetupParts {
            setup_idx,
            mode,
            part_keys,
            reference_part,
        } => placement::handle_align_setup_parts(
            doc,
            history,
            setup_idx,
            mode,
            part_keys,
            reference_part,
            ctx,
        ),
        ProjectCommand::ApplyPartPattern {
            setup_idx,
            specs,
            undo_label,
        } => placement::handle_apply_part_pattern(doc, history, setup_idx, specs, undo_label, ctx),
        ProjectCommand::RemovePartPattern {
            setup_idx,
            pattern_id,
            clear_sheet_nest,
        } => placement::handle_remove_part_pattern(
            doc,
            history,
            setup_idx,
            pattern_id,
            clear_sheet_nest,
        ),
        ProjectCommand::NestSetupSheet { setup_idx, spec } => {
            placement::handle_nest_setup_sheet(doc, history, setup_idx, *spec, ctx)
        }
        ProjectCommand::MigrateLegacyModelPose {
            setup_idx,
            clear_only,
        } => placement::handle_migrate_legacy_model_pose(doc, history, setup_idx, clear_only),

        // D7: Project Properties, Tool Library, Material Presets, & Machine Swap
        ProjectCommand::UpdateProjectProperties {
            name,
            display_units,
            workpiece_material,
            machine_id,
            machine_file,
            machine_definition,
            sync_setups,
            apply_matching_presets,
            undo_label,
            undo_coalesce_key,
        } => project_tools::handle_update_project_properties(
            doc,
            history,
            project_tools::UpdateProjectPropertiesArgs {
                name,
                display_units,
                workpiece_material,
                machine_id,
                machine_file,
                machine_definition,
                sync_setups,
                apply_matching_presets,
                undo_label,
                undo_coalesce_key,
            },
            ctx,
        ),
        ProjectCommand::ApplyMatchingMaterialPresets {
            workpiece_material,
            undo_label,
        } => project_tools::handle_apply_matching_material_presets(
            doc,
            history,
            workpiece_material,
            undo_label,
        ),
        ProjectCommand::SwapProjectMachine {
            target_machine_id,
            target_machine_file,
            target_machine_definition,
            sync_setups,
            choices,
            prune_unused,
            undo_label,
        } => project_tools::handle_swap_project_machine(
            doc,
            history,
            project_tools::SwapProjectMachineArgs {
                target_machine_id,
                target_machine_file,
                target_machine_definition,
                sync_setups,
                choices,
                prune_unused,
                undo_label,
            },
            ctx,
        ),
        ProjectCommand::AddProjectTool { tool, undo_label } => {
            project_tools::handle_add_project_tool(doc, history, *tool, undo_label)
        }
        ProjectCommand::UpdateProjectTool {
            tool_id,
            tool,
            undo_label,
            undo_coalesce_key,
        } => project_tools::handle_update_project_tool(
            doc,
            history,
            tool_id,
            *tool,
            undo_label,
            undo_coalesce_key,
        ),
        ProjectCommand::DuplicateProjectTool {
            tool_id,
            new_id,
            new_name,
            new_tool_number,
        } => project_tools::handle_duplicate_project_tool(
            doc,
            history,
            tool_id,
            new_id,
            new_name,
            new_tool_number,
        ),
        ProjectCommand::RemoveProjectTool { tool_id, force } => {
            project_tools::handle_remove_project_tool(doc, history, tool_id, force)
        }
        ProjectCommand::PruneUnusedProjectTools { undo_label } => {
            project_tools::handle_prune_unused_project_tools(doc, history, undo_label)
        }
        ProjectCommand::SyncProjectTools {
            tools,
            overwrite_existing,
            prune_unused,
            undo_label,
        } => project_tools::handle_sync_project_tools(
            doc,
            history,
            tools,
            overwrite_existing,
            prune_unused,
            undo_label,
        ),
        ProjectCommand::UpsertProjectToolPreset {
            tool_id,
            preset,
            undo_label,
        } => project_tools::handle_upsert_project_tool_preset(
            doc, history, tool_id, *preset, undo_label,
        ),
        ProjectCommand::RemoveProjectToolPreset { tool_id, preset_id } => {
            project_tools::handle_remove_project_tool_preset(doc, history, tool_id, preset_id)
        }
        ProjectCommand::SetProjectToolsFile {
            tools_file,
            undo_label,
        } => project_tools::handle_set_project_tools_file(doc, history, tools_file, undo_label),

        // D6: 2D Sketches, Typography, Vector Import, & Sketch Transforms
        ProjectCommand::AddSketch {
            sketch,
            initial_transform,
            undo_label,
        } => sketches::handle_add_sketch(doc, history, *sketch, initial_transform, undo_label, ctx),
        ProjectCommand::UpdateSketchMetadata {
            sketch_idx,
            name,
            visible,
            cut_depth_default,
            anchor,
            undo_label,
            undo_coalesce_key,
        } => sketches::handle_update_sketch_metadata(
            doc,
            history,
            sketches::UpdateSketchMetadataArgs {
                sketch_idx,
                name,
                visible,
                cut_depth_default,
                anchor,
                undo_label,
                undo_coalesce_key,
            },
            ctx,
        ),
        ProjectCommand::DuplicateSketch { sketch_idx } => {
            sketches::handle_duplicate_sketch(doc, history, sketch_idx, ctx)
        }
        ProjectCommand::RemoveSketch { sketch_idx } => {
            sketches::handle_remove_sketch(doc, history, sketch_idx)
        }
        ProjectCommand::ReorderSketch { from_idx, to_slot } => {
            sketches::handle_reorder_sketch(doc, history, from_idx, to_slot)
        }
        ProjectCommand::AddSketchEntity {
            sketch_idx,
            entity,
            undo_label,
        } => sketches::handle_add_sketch_entity(doc, history, sketch_idx, entity, undo_label, ctx),
        ProjectCommand::UpdateSketchEntity {
            sketch_idx,
            entity_idx,
            id,
            name,
            sub_layer,
            is_construction,
            entity,
            undo_label,
            undo_coalesce_key,
        } => sketches::handle_update_sketch_entity(
            doc,
            history,
            sketches::UpdateSketchEntityArgs {
                sketch_idx,
                entity_idx,
                id,
                name,
                sub_layer,
                is_construction,
                entity,
                undo_label,
                undo_coalesce_key,
            },
            ctx,
        ),
        ProjectCommand::MoveSketchEntity {
            sketch_idx,
            entity_idx,
            dx,
            dy,
            undo_label,
            undo_coalesce_key,
        } => sketches::handle_move_sketch_entity(
            doc,
            history,
            sketches::MoveSketchEntityArgs {
                sketch_idx,
                entity_idx,
                dx,
                dy,
                undo_label,
                undo_coalesce_key,
            },
            ctx,
        ),
        ProjectCommand::DuplicateSketchEntity {
            sketch_idx,
            entity_idx,
        } => sketches::handle_duplicate_sketch_entity(doc, history, sketch_idx, entity_idx, ctx),
        ProjectCommand::RemoveSketchEntity {
            sketch_idx,
            entity_idx,
        } => sketches::handle_remove_sketch_entity(doc, history, sketch_idx, entity_idx, ctx),
        ProjectCommand::ReorderSketchEntity {
            sketch_idx,
            from_idx,
            to_slot,
        } => {
            sketches::handle_reorder_sketch_entity(doc, history, sketch_idx, from_idx, to_slot, ctx)
        }
        ProjectCommand::TransformSketchLayer {
            sketch_idx,
            transform,
            undo_label,
        } => sketches::handle_transform_sketch_layer(
            doc, history, sketch_idx, transform, undo_label, ctx,
        ),
        ProjectCommand::RebuildSketches {
            sketch_idx,
            undo_label,
        } => sketches::handle_rebuild_sketches(doc, history, sketch_idx, undo_label, ctx),

        // D8: CAD Models, Model Transforms, Metadata, & Associative CAD Reload
        ProjectCommand::AddModel {
            entry,
            explicit_id,
            insert_at,
            upsert,
            record_undo,
            undo_label,
        } => models::handle_add_model(
            doc,
            history,
            models::AddModelArgs {
                entry,
                explicit_id,
                insert_at,
                upsert,
                record_undo,
                undo_label,
            },
        ),
        ProjectCommand::ReplacePrimaryPartModel {
            entry,
            record_undo,
            undo_label,
        } => {
            models::handle_replace_primary_part_model(doc, history, entry, record_undo, undo_label)
        }
        ProjectCommand::RemoveModel { model_id } => {
            models::handle_remove_model(doc, history, model_id)
        }
        ProjectCommand::UpdateModelMetadata {
            model_idx,
            role,
            unit_override,
            undo_label,
        } => models::handle_update_model_metadata(
            doc,
            history,
            model_idx,
            role,
            unit_override,
            undo_label,
        ),
        ProjectCommand::TransformModel {
            model_idx,
            transform,
            undo_label,
        } => models::handle_transform_model(doc, history, model_idx, transform, undo_label),
        ProjectCommand::ReloadModelCad {
            model_idx,
            new_sha256,
            new_stored_path,
            allow_needs_repick,
            undo_label,
        } => models::handle_reload_model_cad(
            doc,
            history,
            models::ReloadModelCadArgs {
                model_idx,
                new_sha256,
                new_stored_path,
                allow_needs_repick,
                undo_label,
            },
            ctx,
        ),
    }
}
